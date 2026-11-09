//! Стресс случайными событиями (ревью T17, п. 4; план, Task 18 шаг 5).
//!
//! Детерминированный генератор xorshift64* каждый кадр подаёт случайный ввод
//! (движение, нажатия и отпускания обеих кнопок, клики, тяги, колесо,
//! стрелки, Enter, Space, Esc, Tab, Home/End, сочетания, `WindowFocused`,
//! `PointerGone`, запросы AccessKit к узлам прошлого дерева, скачки часов) и
//! меняет данные приложения: состав (вставка, удаление, повтор подписей без
//! явных id — авто-id с номером повтора, переезд id к другому виду, пусто,
//! один узел, 130 узлов), значения, бейджи, прогресс, видимость и
//! доступность, строку фильтра, вместимость, размер (в том числе NaN, 0,
//! 1e9), скорость анимации (в том числе мусор), рамку HUD (в том числе
//! вырожденную), размер окна, сохранённое состояние (мусорное положение,
//! страница, выбор). Все четыре размещения в каждом кадре: `show`, `show_in`,
//! `show_hud`, `show_popup`, и пятая панель — `show_in` класса `Tiny` у
//! угла окна (список детей в своём слое; раскрытие — случайно, детей до 40);
//! прогон обязан показать список хотя бы в 0,5 % кадров. Шестая и седьмая
//! панели (этап 2) — соты: `HexOrbit::show_hud` и `HexField::show_in` в
//! центре окна со случайными `pan`/`slots`/`lens`/`parallax`, случайным
//! `RadialState::pan` и `RadialState::slots` (в том числе мусорными: NaN,
//! бесконечности, 1e30, чужие и несуществующие id, длинный вектор); прогон
//! обязан показать лупу (указатель над клеткой поля с включённой лупой) и
//! тягу (сдвиг поля при зажатой кнопке) хотя бы в 0,5 % кадров. Восьмая
//! панель (этап 3) — `Fan::show_hud` в рамке окна со случайными `corner`,
//! `children`, `movable`, закреплением, размером, рамкой и мусорным
//! `placement` (в билдере и в сохранённом состоянии); генератор ввода умеет
//! брать хаб веера и тянуть его; прогон обязан показать веер с рядом детей,
//! с плашками и тягу хаба (событие `Moved`) хотя бы в 0,5 % кадров каждого.
//! Девятая панель (этап 4) — `Wheel::show_popup` со случайными открытием,
//! точкой (в том числе NaN, ∞, за экраном), стилем детей (`Tiles`/`Callouts`),
//! размером и ёмкостью; генератор ввода ведёт жесты колеса: нажатие правой
//! кнопкой с открытием, несколько кадров смаха по кругу, затем отпускание,
//! Esc, потеря фокуса, уход указателя или ничего (кнопка остаётся зажатой);
//! кадры сценария идут без случайного ввода (иначе почти каждый жест
//! отменялся бы), состав на их время меняется редко; прогон обязан показать
//! жест в ходу хотя бы в 0,5 % кадров и выбор по отпусканию — хотя бы в
//! 0,025 %.
//!
//! Проверки каждого кадра: нет паники; у каждой нарисованной фигуры все
//! координаты, радиусы и толщины конечны; границы узлов AccessKit конечны;
//! `used_rect` конечен. Рост памяти: глобальный аллокатор ведёт число живых
//! байт; после разогрева среднее последней четверти прогона не больше
//! среднего второй четверти плюс [`GROWTH_LIMIT`] — буферы `Memory` (движок,
//! живые значения, ввод, чипы) и всё, что держит egui, ограничены. Картинка
//! атласа шрифтов (egui растит её ступенями, пока не упрётся в потолок
//! текстуры) из счёта вычитается.
//!
//! Кадров по умолчанию — [`FRAMES`] (≈ минута в debug);
//! `RADIAL_STRESS_FRAMES` меняет число, `RADIAL_STRESS_TRACE=1` печатает время
//! и живые байты 20 раз за прогон (с `-- --nocapture`). Вариант на 10⁶ кадров —
//! `cargo test -p egui-radial --test stress -- --ignored`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, RefCell};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
use std::time::Duration;

use egui::accesskit::{self, Action, NodeId};
use egui::epaint::{Stroke, TextShape};
use egui::{
    Event, Id, Key, KeyboardShortcut, Modifiers, PointerButton, Pos2, Rect, Shape, Ui, UiBuilder,
    pos2, vec2,
};
use egui_radial::{
    Anchor, Badge, Child, ChildrenStyle, Class, Corner, Fan, FanChildren, Focus, Glyph, HexField,
    HexOrbit, Host, Hub, Labels, Node, Orbit, Pinning, Placement, Radial, RadialEvent, RadialState,
    Selection, Size, Wheel,
};
use egui_test_rig::{Rig, ev};

// ---------------------------------------------------------------------------
// Живые байты

static LIVE: AtomicI64 = AtomicI64::new(0);

struct Counter;

#[global_allocator]
static GLOBAL: Counter = Counter;

// SAFETY: аргументы, владение и выравнивание без изменений передаются
// System; счётчик — атомик, сам память не выделяет.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: `layout` от вызывающего, контракт `GlobalAlloc::alloc` тот же.
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            LIVE.fetch_add(layout.size() as i64, Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size() as i64, Relaxed);
        // SAFETY: `ptr` выделен этим же аллокатором (то есть System) с `layout`.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: `ptr`/`layout` — от System через этот аллокатор, `new_size`
        // проверен вызывающим по контракту `GlobalAlloc::realloc`.
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            LIVE.fetch_add(new_size as i64 - layout.size() as i64, Relaxed);
        }
        p
    }
}

/// Один прогон за раз: живые байты — общие на процесс.
static SERIAL: Mutex<()> = Mutex::new(());

/// Кадров по умолчанию (debug укладывается примерно в минуту).
const FRAMES: usize = 100_000;
/// Допустимый прирост среднего числа живых байт между второй и последней
/// четвертью прогона. Утечка в 100 байт за кадр на 10⁵ кадров — 2,5 МБ за
/// четверть — превышает его.
const GROWTH_LIMIT: i64 = 2 * 1024 * 1024;

// ---------------------------------------------------------------------------
// Генератор

/// xorshift64* — детерминированный, без зависимостей.
struct Rng(Cell<u64>);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(Cell::new(seed | 1))
    }
    fn next(&self) -> u64 {
        let mut x = self.0.get();
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0.set(x);
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
    /// Истина с вероятностью `p`.
    fn chance(&self, p: f64) -> bool {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64 <= p
    }
    fn f32_in(&self, lo: f32, hi: f32) -> f32 {
        let u = (self.next() >> 40) as f32 / (1u32 << 24) as f32;
        lo + (hi - lo) * u
    }
    fn pick<T: Copy>(&self, v: &[T]) -> T {
        v[self.below(v.len())]
    }
}

/// Враждебные и обычные числа.
const HOSTILE: [f32; 9] = [
    f32::NAN,
    f32::INFINITY,
    f32::NEG_INFINITY,
    0.0,
    -5.0,
    1e9,
    0.5,
    1.0,
    3.0,
];
const LABELS: [&str; 10] = [
    "Обзор",
    "Карта",
    "Бой",
    "Обзор",
    "",
    "Склад",
    "Почта",
    "Очень длинная подпись узла",
    "Ё",
    "Бой",
];
const FILTERS: [&str; 8] = ["", "", "", "о", "ст", "zz", "Пункт", " "];
const KEYS: [Key; 11] = [
    Key::ArrowLeft,
    Key::ArrowRight,
    Key::ArrowUp,
    Key::ArrowDown,
    Key::Enter,
    Key::Space,
    Key::Escape,
    Key::Tab,
    Key::Home,
    Key::End,
    Key::F2,
];
const SIZES: [[f32; 2]; 5] = [
    [1000.0, 700.0],
    [600.0, 400.0],
    [200.0, 150.0],
    [1.0, 1.0],
    [1600.0, 900.0],
];

// ---------------------------------------------------------------------------
// Данные приложения

#[derive(Clone, Copy)]
enum Kind {
    Action,
    Toggle(bool),
    Stepper(f32),
    Gauge(f32),
    Container,
}

#[derive(Clone)]
struct ChildSpec {
    label: &'static str,
    id: Option<u32>,
    kind: Kind,
    badge: Option<Badge>,
    progress: Option<f32>,
    enabled: bool,
    visible: bool,
}

#[derive(Clone)]
struct NodeSpec {
    label: &'static str,
    /// Явный id из пула (уникален в кадре) или авто-id по подписи.
    id: Option<u32>,
    kind: Kind,
    badge: Option<Badge>,
    progress: Option<f32>,
    glyph: bool,
    enabled: bool,
    visible: bool,
    hold: bool,
    shortcut: bool,
    children: Vec<ChildSpec>,
}

fn kind(r: &Rng) -> Kind {
    match r.below(6) {
        0 => Kind::Toggle(r.chance(0.5)),
        1 => Kind::Stepper(r.pick(&HOSTILE)),
        2 => Kind::Gauge(r.pick(&HOSTILE)),
        3 => Kind::Container,
        _ => Kind::Action,
    }
}

fn badge(r: &Rng) -> Option<Badge> {
    match r.below(8) {
        0 => Some(Badge::count(r.below(200) as u32)),
        1 => Some(Badge::Dot),
        2 => Some(Badge::Warning),
        3 => Some(Badge::Critical),
        _ => None,
    }
}

fn progress(r: &Rng) -> Option<f32> {
    r.chance(0.25).then(|| r.pick(&HOSTILE))
}

/// Новый состав: `n` узлов, явные id — без повторов в кадре (повтор явного
/// id — документированная ошибка приложения, debug паникует).
fn membership(r: &Rng) -> Vec<NodeSpec> {
    // Большие составы редки: в debug кадр со 130 узлами в четырёх
    // размещениях дорог, а их пути те же, что у малых.
    let n = match r.below(50) {
        0..=2 => 0,
        3..=5 => 1,
        6 => 130,
        7..=8 => 40,
        _ => 2 + r.below(11),
    };
    let mut ids: Vec<u32> = (0..200).collect();
    // Перемешать пул: id переезжают между подписями и видами.
    for i in (1..ids.len()).rev() {
        ids.swap(i, r.below(i + 1));
    }
    let mut next = ids.into_iter();
    let mut child_id = 1000;
    (0..n)
        .map(|_| {
            let k = kind(r);
            let nc = if matches!(k, Kind::Container) || r.chance(0.3) {
                // Изредка длинный список детей (класс `Tiny` — прокрутка).
                if r.chance(0.08) { 40 } else { r.below(6) }
            } else {
                0
            };
            NodeSpec {
                label: r.pick(&LABELS),
                id: if r.chance(0.6) { next.next() } else { None },
                kind: k,
                badge: badge(r),
                progress: progress(r),
                glyph: r.chance(0.3),
                enabled: r.chance(0.9),
                visible: r.chance(0.92),
                hold: r.chance(0.15),
                shortcut: r.chance(0.05),
                children: (0..nc)
                    .map(|_| {
                        child_id += 1;
                        ChildSpec {
                            label: r.pick(&LABELS),
                            id: r.chance(0.5).then_some(child_id),
                            kind: match kind(r) {
                                Kind::Container => Kind::Action,
                                k => k,
                            },
                            badge: badge(r),
                            progress: progress(r),
                            enabled: r.chance(0.9),
                            visible: r.chance(0.9),
                        }
                    })
                    .collect(),
            }
        })
        .collect()
}

fn build(specs: &[NodeSpec]) -> Radial<'static, u32> {
    let mut rad = Radial::new();
    for (i, s) in specs.iter().enumerate() {
        let a = i as u32;
        let mut n = match s.kind {
            Kind::Action => Node::new(s.label, a),
            Kind::Toggle(on) => Node::toggle(s.label, on),
            Kind::Stepper(v) => Node::stepper(s.label, v, 0.0..=1.0, 0.1),
            Kind::Gauge(v) => Node::gauge(s.label, v),
            Kind::Container => Node::container(s.label),
        };
        if let Some(id) = s.id {
            n = n.id(("n", id));
        }
        if let Some(b) = s.badge {
            n = n.badge(b);
        }
        if let Some(p) = s.progress {
            n = n.progress(p);
        }
        if s.glyph {
            n = n.glyph(Glyph::new("★"));
        }
        if s.hold {
            n = n.hold_to_confirm(Duration::from_millis(300));
        }
        if s.shortcut {
            n = n.shortcut(KeyboardShortcut::new(Modifiers::NONE, Key::F2));
        }
        n = n.enabled(s.enabled).visible(s.visible).wheel_step(true);
        for c in &s.children {
            let mut ch = match c.kind {
                Kind::Toggle(on) => Child::toggle(c.label, on),
                Kind::Stepper(v) => Child::stepper(c.label, v, 0.0..=1.0, 0.25),
                Kind::Gauge(v) => Child::gauge(c.label, v),
                Kind::Action | Kind::Container => Child::new(c.label, 1000 + a),
            };
            if let Some(id) = c.id {
                ch = ch.id(("c", id));
            }
            if let Some(b) = c.badge {
                ch = ch.badge(b);
            }
            if let Some(p) = c.progress {
                ch = ch.progress(p);
            }
            n = n.child(ch.enabled(c.enabled).visible(c.visible));
        }
        rad.push(n);
    }
    rad
}

/// Настройки одного размещения (меняются редко).
#[derive(Clone, Copy)]
struct Cfg {
    size: Size,
    capacity: usize,
    labels: Labels,
    selection: Selection,
    focus: Option<Focus>,
    speed: Option<f32>,
    enabled: bool,
    animate: bool,
    backdrop: bool,
    shortcuts: bool,
    filter: &'static str,
}

fn cfg(r: &Rng) -> Cfg {
    Cfg {
        size: if r.chance(0.5) {
            // 180 и 200 — класс `Tiny` (дети списком в своём слое).
            Size::Fixed(r.pick(&[480.0, 240.0, 180.0, 200.0, 120.0, f32::NAN, 0.0, 1e9, 64.0]))
        } else {
            Size::Fit {
                min: r.pick(&[160.0, 0.0, f32::NAN, 1e9]),
                max: r.pick(&[640.0, 300.0, f32::INFINITY, -1.0]),
            }
        },
        capacity: r.below(21),
        labels: r.pick(&[Labels::Auto, Labels::Always, Labels::None]),
        selection: r.pick(&[Selection::Persistent, Selection::Momentary, Selection::None]),
        focus: r.pick(&[
            None,
            Some(Focus::Tab),
            Some(Focus::Manual),
            Some(Focus::Off),
        ]),
        speed: r
            .chance(0.5)
            .then(|| r.pick(&[f32::NAN, 0.0, -1.0, 0.1, 1.0, 5.0, 100.0])),
        enabled: r.chance(0.9),
        animate: r.chance(0.8),
        backdrop: r.chance(0.2),
        shortcuts: r.chance(0.3),
        filter: r.pick(&FILTERS),
    }
}

fn orbit(salt: &'static str, c: &Cfg) -> Orbit<'static> {
    let mut o = Orbit::new(salt)
        .size(c.size)
        .capacity(c.capacity)
        .labels(c.labels)
        .selection(c.selection)
        .enabled(c.enabled)
        .animate(c.animate)
        .backdrop(c.backdrop)
        .shortcuts(c.shortcuts)
        .filter(c.filter)
        .hub(Hub::new().badge(Badge::count(7)).progress(0.3));
    if let Some(f) = c.focus {
        o = o.focus(f);
    }
    if let Some(s) = c.speed {
        o = o.animation_speed(s);
    }
    o
}

/// Общие настройки ядра для вида сот (те же билдеры, что у `Orbit`).
macro_rules! common {
    ($view:expr, $c:expr) => {{
        let c: &Cfg = $c;
        let mut o = $view
            .size(c.size)
            .capacity(c.capacity)
            .labels(c.labels)
            .selection(c.selection)
            .enabled(c.enabled)
            .animate(c.animate)
            .backdrop(c.backdrop)
            .shortcuts(c.shortcuts)
            .filter(c.filter)
            .hub(Hub::new().badge(Badge::count(7)).progress(0.3));
        if let Some(f) = c.focus {
            o = o.focus(f);
        }
        if let Some(s) = c.speed {
            o = o.animation_speed(s);
        }
        o
    }};
}

/// Настройки видов сот (меняются редко).
#[derive(Clone, Copy)]
struct HexCfg {
    pan: bool,
    slots: bool,
    lens: bool,
    parallax: bool,
}

/// Настройки веера (меняются редко).
#[derive(Clone, Copy)]
struct FanCfg {
    corner: Corner,
    children: FanChildren,
    /// Мусорное или обычное начальное положение в билдере.
    placement: Option<Placement>,
    anchor: Option<Pos2>,
    /// Обычные размер и ёмкость (иначе — враждебные из настроек HUD).
    sane: Option<(f32, usize)>,
}

fn fan_cfg(r: &Rng) -> FanCfg {
    FanCfg {
        corner: r.pick(&[
            Corner::Auto,
            Corner::TopLeft,
            Corner::TopRight,
            Corner::BottomLeft,
            Corner::BottomRight,
        ]),
        children: r.pick(&[FanChildren::Plates, FanChildren::Row, FanChildren::Auto]),
        placement: match r.below(5) {
            0 => Some(Placement::Floating {
                frac: vec2(f32::NAN, 1e30),
                offset: vec2(f32::INFINITY, -1e9),
            }),
            1 => Some(Placement::Pinned {
                anchor: Anchor::TopLeft,
                margin: f32::NAN,
            }),
            2 => Some(Placement::Floating {
                frac: vec2(r.f32_in(0.0, 1.0), r.f32_in(0.0, 1.0)),
                offset: vec2(0.0, 0.0),
            }),
            _ => None,
        },
        sane: r
            .chance(0.7)
            .then(|| (r.pick(&[480.0, 360.0, 304.0, 240.0]), 3 + r.below(5))),
        anchor: r.chance(0.5).then(|| {
            pos2(
                r.pick(&[150.0, f32::NAN, 800.0, -1e9]),
                r.pick(&[150.0, 400.0]),
            )
        }),
    }
}

/// Мусор в сохранённом положении, странице и свёрнутости (как из старого
/// файла настроек).
fn garbage_state(st: &mut RadialState, r: &Rng) {
    match r.below(4) {
        0 => {
            st.placement = Some(Placement::Floating {
                frac: vec2(f32::NAN, 1e30),
                offset: vec2(f32::INFINITY, 0.0),
            });
        }
        1 => {
            st.placement = Some(Placement::Pinned {
                anchor: Anchor::BottomRight,
                margin: f32::NAN,
            });
        }
        2 => st.set_page(usize::MAX),
        _ => st.collapsed = !st.collapsed,
    }
}

fn hex_cfg(r: &Rng) -> HexCfg {
    HexCfg {
        pan: r.chance(0.7),
        slots: r.chance(0.5),
        lens: r.chance(0.8),
        parallax: r.chance(0.7),
    }
}

// ---------------------------------------------------------------------------
// Проверка фигур

fn fin(p: Pos2) -> bool {
    p.x.is_finite() && p.y.is_finite()
}

fn stroke_ok(s: Stroke) -> bool {
    s.width.is_finite()
}

fn rect_ok(r: Rect) -> bool {
    fin(r.min) && fin(r.max)
}

/// Все числа фигуры конечны; `Err` — описание первой плохой.
fn shape_ok(s: &Shape) -> Result<(), String> {
    let ok = match s {
        Shape::Noop => true,
        Shape::Vec(v) => return v.iter().try_for_each(shape_ok),
        Shape::Circle(c) => fin(c.center) && c.radius.is_finite() && stroke_ok(c.stroke),
        Shape::Ellipse(e) => fin(e.center) && e.radius.is_finite() && stroke_ok(e.stroke),
        Shape::LineSegment { points, stroke } => {
            points.iter().all(|p| fin(*p)) && stroke_ok(*stroke)
        }
        Shape::Path(p) => p.points.iter().all(|q| fin(*q)) && p.stroke.width.is_finite(),
        Shape::Rect(r) => rect_ok(r.rect) && stroke_ok(r.stroke) && r.blur_width.is_finite(),
        Shape::Text(TextShape { pos, galley, .. }) => fin(*pos) && rect_ok(galley.rect),
        Shape::Mesh(m) => m.vertices.iter().all(|v| fin(v.pos)),
        Shape::QuadraticBezier(b) => b.points.iter().all(|p| fin(*p)),
        Shape::CubicBezier(b) => b.points.iter().all(|p| fin(*p)),
        Shape::Callback(c) => rect_ok(c.rect),
        // Прочие виды панель не рисует; их числа проверяет сам epaint.
        _ => true,
    };
    if ok { Ok(()) } else { Err(format!("{s:?}")) }
}

// ---------------------------------------------------------------------------
// Прогон

struct App {
    rng: Rng,
    specs: RefCell<Vec<NodeSpec>>,
    cfgs: RefCell<[Cfg; 4]>,
    states: [RefCell<RadialState>; 4],
    pop_open: Cell<bool>,
    pop_at: Cell<Pos2>,
    host: Cell<Host>,
    movable: Cell<bool>,
    pinning: Cell<u8>,
    used: RefCell<Vec<Rect>>,
    /// Кадров, где хоть одно размещение показывало список класса `Tiny`
    /// (раскрытый узел при классе `Tiny`): режим покрыт генератором.
    tiny_open: Cell<usize>,
    /// Пятая панель — `show_in` класса `Tiny` (190 pt): список детей в своём
    /// слое при любых настройках второй.
    tiny_state: RefCell<RadialState>,
    /// Шестая (`HexOrbit` HUD) и седьмая (`HexField`) панели: состояния и
    /// настройки видов.
    hex_states: [RefCell<RadialState>; 2],
    hex_cfgs: RefCell<[HexCfg; 2]>,
    /// Главная кнопка зажата в этом кадре.
    primary_down: Cell<bool>,
    /// Кадров с лупой (указатель над клеткой поля, лупа включена, класс
    /// `Full`) и с тягой (сдвиг поля при зажатой кнопке).
    lens_frames: Cell<usize>,
    pan_frames: Cell<usize>,
    /// Восьмая панель — `Fan::show_hud`: состояние, настройки, хаб по
    /// прошлому кадру (куда целить нажатие) и счётчики покрытия.
    fan_state: RefCell<RadialState>,
    fan_cfg: Cell<FanCfg>,
    fan_hub: Cell<Pos2>,
    fan_row_frames: Cell<usize>,
    fan_plate_frames: Cell<usize>,
    fan_moved_frames: Cell<usize>,
    /// Девятая панель — `Wheel::show_popup`: состояние, открытие, точка, стиль
    /// детей, обычные размер и ёмкость (иначе — враждебные из настроек).
    wheel_state: RefCell<RadialState>,
    wheel_open: Cell<bool>,
    wheel_at: Cell<Pos2>,
    wheel_children: Cell<ChildrenStyle>,
    wheel_sane: Cell<Option<(f32, usize)>>,
    /// Правая кнопка зажата сценарием жеста в этом кадре.
    wheel_btn: Cell<bool>,
    /// Кадры жеста в ходу (кнопка сценария зажата, колесо открыто, указатель
    /// «над панелью») и кадры с выбором (`Action`) по отпусканию.
    wheel_gesture_frames: Cell<usize>,
    wheel_pick_frames: Cell<usize>,
}

const SALTS: [&str; 4] = ["stress-show", "stress-in", "stress-hud", "stress-pop"];

impl App {
    fn new(seed: u64) -> Self {
        let rng = Rng::new(seed);
        let specs = membership(&rng);
        let cfgs = [cfg(&rng), cfg(&rng), cfg(&rng), cfg(&rng)];
        Self {
            rng,
            specs: RefCell::new(specs),
            cfgs: RefCell::new(cfgs),
            states: Default::default(),
            pop_open: Cell::new(false),
            pop_at: Cell::new(pos2(500.0, 300.0)),
            host: Cell::new(Host::Screen),
            movable: Cell::new(true),
            pinning: Cell::new(0),
            used: RefCell::new(Vec::new()),
            tiny_open: Cell::new(0),
            tiny_state: RefCell::default(),
            hex_states: Default::default(),
            hex_cfgs: RefCell::new([hex_cfg(&Rng::new(seed ^ 7)), hex_cfg(&Rng::new(seed ^ 9))]),
            primary_down: Cell::new(false),
            lens_frames: Cell::new(0),
            pan_frames: Cell::new(0),
            fan_state: RefCell::default(),
            fan_cfg: Cell::new(fan_cfg(&Rng::new(seed ^ 11))),
            fan_hub: Cell::new(pos2(150.0, 150.0)),
            fan_row_frames: Cell::new(0),
            fan_plate_frames: Cell::new(0),
            fan_moved_frames: Cell::new(0),
            wheel_state: RefCell::default(),
            wheel_open: Cell::new(false),
            wheel_at: Cell::new(pos2(500.0, 300.0)),
            wheel_children: Cell::new(ChildrenStyle::Tiles),
            wheel_sane: Cell::new(Some((480.0, 8))),
            wheel_btn: Cell::new(false),
            wheel_gesture_frames: Cell::new(0),
            wheel_pick_frames: Cell::new(0),
        }
    }

    /// Мусор в `pan` и `slots` сот (как из старого или чужого файла настроек).
    fn garbage_hex(&self) {
        let r = &self.rng;
        let mut st = self.hex_states[r.below(2)].borrow_mut();
        match r.below(5) {
            0 => st.pan = vec2(r.pick(&HOSTILE), r.pick(&HOSTILE)),
            1 => st.pan = vec2(r.f32_in(-300.0, 300.0), r.f32_in(-300.0, 300.0)),
            2 => {
                // Слоты: чужие, существующие и граничные id, разной длины.
                let n = r.pick(&[0usize, 1, 5, 37, 38, 400]);
                st.slots = (0..n)
                    .map(|_| match r.below(5) {
                        0 => None,
                        1 => Some(u64::MAX),
                        2 => Some(0),
                        3 => Some(egui_radial::RadialId::new(("n", r.below(200) as u32)).value()),
                        _ => Some(r.next()),
                    })
                    .collect();
            }
            3 => st.slots.clear(),
            _ => st.pan = vec2(0.0, 0.0),
        }
    }

    /// Изменения данных приложения до кадра.
    fn mutate(&self) {
        let r = &self.rng;
        // Пока идёт сценарий жеста колеса, состав меняется редко (смена состава
        // отменяет жест); вне его — как прежде.
        let calm = self.wheel_btn.get() && !r.chance(0.1);
        if !calm && r.chance(0.02) {
            *self.specs.borrow_mut() = membership(r);
        }
        if !calm && r.chance(0.2) {
            let mut specs = self.specs.borrow_mut();
            let n = specs.len();
            if n > 0 {
                let s = &mut specs[r.below(n)];
                match r.below(7) {
                    0 => s.badge = badge(r),
                    1 => s.progress = progress(r),
                    2 => s.enabled = !s.enabled,
                    3 => s.visible = !s.visible,
                    4 => s.kind = kind(r),
                    5 => {
                        if let Some(c) = s.children.first_mut() {
                            c.badge = badge(r);
                            c.progress = progress(r);
                            c.visible = r.chance(0.8);
                        }
                    }
                    _ => {
                        // Вставка/удаление одного узла (повтор подписи — авто-id
                        // с номером повтора).
                        if r.chance(0.5) && n < 200 {
                            let mut extra = membership(r);
                            if let Some(mut e) = extra.pop() {
                                // Без явных id (у вставленного и его детей):
                                // повтор явного id — ошибка приложения.
                                e.id = None;
                                for c in &mut e.children {
                                    c.id = None;
                                }
                                specs.insert(r.below(n + 1), e);
                            }
                        } else {
                            specs.remove(r.below(n));
                        }
                    }
                }
            }
        }
        if r.chance(0.01) {
            let i = r.below(4);
            self.cfgs.borrow_mut()[i] = cfg(r);
        }
        if r.chance(0.01) {
            let i = r.below(4);
            let mut c = self.cfgs.borrow_mut();
            c[i].filter = r.pick(&FILTERS);
            c[i].speed = r.chance(0.5).then(|| r.pick(&HOSTILE));
        }
        if r.chance(0.02) {
            self.pop_open.set(!self.pop_open.get());
            self.pop_at.set(match r.below(5) {
                0 => pos2(f32::NAN, 10.0),
                1 => pos2(1e9, -1e9),
                _ => pos2(r.f32_in(-50.0, 1100.0), r.f32_in(-50.0, 800.0)),
            });
        }
        if r.chance(0.01) {
            self.host.set(match r.below(6) {
                0 => Host::Screen,
                1 => Host::Rect(Rect::from_min_max(pos2(f32::NAN, 0.0), pos2(10.0, 10.0))),
                2 => Host::Rect(Rect::from_min_max(pos2(300.0, 300.0), pos2(100.0, 100.0))),
                3 => Host::Rect(Rect::from_min_max(pos2(-1e9, -1e9), pos2(1e9, 1e9))),
                4 => Host::Rect(Rect::from_min_max(
                    pos2(5000.0, 5000.0),
                    pos2(6000.0, 6000.0),
                )),
                _ => Host::Rect(Rect::from_min_max(pos2(100.0, 80.0), pos2(700.0, 560.0))),
            });
            self.movable.set(r.chance(0.7));
            self.pinning.set(r.below(3) as u8);
        }
        if r.chance(0.05) {
            // Раскрыть узел с детьми у панели `Tiny` (или закрыть).
            let specs = self.specs.borrow();
            let open = specs
                .iter()
                .filter(|s| !s.children.is_empty())
                .nth(r.below(2))
                .and_then(|s| s.id)
                .map(|id| egui_radial::RadialId::new(("n", id)));
            self.tiny_state.borrow_mut().set_open(open);
        }
        if r.chance(0.04) {
            // Раскрыть узел с детьми (у `Tiny` — список) или закрыть.
            let specs = self.specs.borrow();
            let open = specs
                .iter()
                .filter(|s| !s.children.is_empty())
                .nth(r.below(3))
                .and_then(|s| s.id)
                .map(|id| egui_radial::RadialId::new(("n", id)));
            self.states[r.below(4)].borrow_mut().set_open(open);
        }
        if r.chance(0.01) {
            let i = r.below(2);
            self.hex_cfgs.borrow_mut()[i] = hex_cfg(r);
        }
        if r.chance(0.01) {
            self.garbage_hex();
        }
        if r.chance(0.02) {
            // Раскрыть узел с детьми на сотах или закрыть.
            let specs = self.specs.borrow();
            let open = specs
                .iter()
                .filter(|s| !s.children.is_empty())
                .nth(r.below(3))
                .and_then(|s| s.id)
                .map(|id| egui_radial::RadialId::new(("n", id)));
            self.hex_states[r.below(2)].borrow_mut().set_open(open);
        }
        if r.chance(0.005) {
            // Мусор в сохранённом состоянии (как из старого файла настроек).
            garbage_state(&mut self.states[r.below(4)].borrow_mut(), r);
        }
        if r.chance(0.01) {
            self.fan_cfg.set(fan_cfg(r));
        }
        if r.chance(0.003) {
            garbage_state(&mut self.fan_state.borrow_mut(), r);
        }
        if r.chance(0.2) {
            // Раскрыть у веера узел с детьми (ряд или плашки) или закрыть.
            let specs = self.specs.borrow();
            let open = specs
                .iter()
                .filter(|s| {
                    !s.children.is_empty()
                        && s.visible
                        && s.enabled
                        && s.id.is_some()
                        && s.children.iter().any(|c| c.visible)
                })
                .nth(r.below(3))
                .and_then(|s| s.id)
                .map(|id| egui_radial::RadialId::new(("n", id)));
            self.fan_state.borrow_mut().set_open(open);
        }
        if !self.wheel_btn.get() && r.chance(0.01) {
            // Колесо: открыть или закрыть приложением, точка (враждебная
            // тоже), стиль детей, размер и ёмкость.
            self.wheel_open.set(!self.wheel_open.get());
            self.wheel_at.set(match r.below(6) {
                0 => pos2(f32::NAN, 10.0),
                1 => pos2(1e9, -1e9),
                2 => pos2(r.f32_in(-50.0, 1100.0), r.f32_in(-50.0, 800.0)),
                _ => pos2(r.f32_in(250.0, 750.0), r.f32_in(200.0, 450.0)),
            });
            self.wheel_children
                .set(r.pick(&[ChildrenStyle::Tiles, ChildrenStyle::Callouts]));
            self.wheel_sane.set(r.chance(0.8).then(|| {
                (
                    r.pick(&[480.0, 364.0, 300.0, 240.0]),
                    r.pick(&[8, 8, 8, 5, 3, 1]),
                )
            }));
        }
        if r.chance(0.003) {
            garbage_state(&mut self.wheel_state.borrow_mut(), r);
        }
        if r.chance(0.05) {
            // Раскрыть у колеса сектор с детьми (плитки или выноски) или закрыть.
            let specs = self.specs.borrow();
            let open = specs
                .iter()
                .filter(|s| !s.children.is_empty() && s.visible && s.enabled && s.id.is_some())
                .nth(r.below(3))
                .and_then(|s| s.id)
                .map(|id| egui_radial::RadialId::new(("n", id)));
            self.wheel_state.borrow_mut().set_open(open);
        }
    }

    fn draw(&self, ui: &mut Ui) {
        let radial = build(&self.specs.borrow());
        let cfgs = *self.cfgs.borrow();
        let screen = ui.max_rect();
        let mut used = self.used.borrow_mut();
        used.clear();
        let mut tiny = false;
        let mut handle = |evs: Vec<RadialEvent<u32>>, rect: Rect, pop: bool| {
            used.push(rect);
            if pop && evs.contains(&RadialEvent::Closed) {
                self.pop_open.set(false);
            }
        };

        // `show` — в левой половине (выделяет квадрат).
        let left = Rect::from_min_max(screen.min, pos2(screen.center().x, screen.max.y));
        let out = ui
            .scope_builder(UiBuilder::new().max_rect(left), |ui| {
                orbit(SALTS[0], &cfgs[0]).show(ui, &radial, &mut self.states[0].borrow_mut())
            })
            .inner;
        tiny |= out.class == Class::Tiny && self.states[0].borrow().open.is_some();
        handle(out.events, out.used_rect, false);

        // `show_in` — в правой половине.
        let right = Rect::from_min_max(pos2(screen.center().x, screen.min.y), screen.max);
        let out =
            orbit(SALTS[1], &cfgs[1]).show_in(ui, right, &radial, &mut self.states[1].borrow_mut());
        tiny |= out.class == Class::Tiny && self.states[1].borrow().open.is_some();
        handle(out.events, out.used_rect, false);

        let ctx = ui.ctx().clone();
        let pinning = match self.pinning.get() {
            0 => Pinning::Off,
            1 => Pinning::snap(),
            _ => Pinning::Grid { step: 25.0 },
        };
        let out = orbit(SALTS[2], &cfgs[2])
            .host(self.host.get())
            .movable(self.movable.get())
            .pinning(pinning)
            .dock_request_key(Some(KeyboardShortcut::new(Modifiers::NONE, Key::F9)))
            .show_hud(
                &ctx,
                Id::unique("stress-hud-layer"),
                &radial,
                &mut self.states[2].borrow_mut(),
            );
        tiny |= out.class == Class::Tiny && self.states[2].borrow().open.is_some();
        handle(out.events, out.used_rect, false);

        let out = orbit(SALTS[3], &cfgs[3]).show_popup(
            &ctx,
            self.pop_at.get(),
            self.pop_open.get(),
            &radial,
            &mut self.states[3].borrow_mut(),
        );
        tiny |= out.class == Class::Tiny && self.states[3].borrow().open.is_some();
        handle(out.events, out.used_rect, true);
        // Пятая: `Tiny` у нижнего левого угла (список уходит в окно).
        let at = Rect::from_min_size(pos2(screen.min.x, screen.max.y - 190.0), vec2(190.0, 190.0));
        let out = orbit("stress-tiny", &cfgs[1])
            .size(Size::Fixed(190.0))
            .show_in(ui, at, &radial, &mut self.tiny_state.borrow_mut());
        tiny |= out.class == Class::Tiny && self.tiny_state.borrow().open.is_some();
        handle(out.events, out.used_rect, false);
        if tiny {
            self.tiny_open.set(self.tiny_open.get() + 1);
        }

        // Шестая: `HexOrbit` HUD (рамка, перенос и прижим — как у третьей).
        let hc = *self.hex_cfgs.borrow();
        let out = common!(
            HexOrbit::new("stress-hexorbit").slots(hc[0].slots),
            &cfgs[2]
        )
        .host(self.host.get())
        .movable(self.movable.get())
        .show_hud(
            &ctx,
            Id::unique("stress-hexorbit-hud"),
            &radial,
            &mut self.hex_states[0].borrow_mut(),
        );
        handle(out.events, out.used_rect, false);

        // Седьмая: `HexField` в центре окна (тяга, лупа, параллакс).
        let at = Rect::from_center_size(screen.center(), vec2(480.0, 480.0));
        let mut st = self.hex_states[1].borrow_mut();
        let before = st.pan;
        let sane = before.is_finite() && before.length() <= 92.0;
        let out = common!(
            HexField::new("stress-hexfield")
                .slots(hc[1].slots)
                .pan(hc[1].pan)
                .lens(hc[1].lens)
                .parallax(hc[1].parallax),
            &cfgs[1]
        )
        .show_in(ui, at, &radial, &mut st);
        if out.class == Class::Full && hc[1].lens && out.pointer_over {
            self.lens_frames.set(self.lens_frames.get() + 1);
        }
        if hc[1].pan && sane && self.primary_down.get() && st.pan != before && st.pan.is_finite() {
            self.pan_frames.set(self.pan_frames.get() + 1);
        }
        drop(st);
        handle(out.events, out.used_rect, false);

        // Восьмая: `Fan::show_hud` (рамка, перенос, закрепление, мусорное
        // положение — в билдере и в состоянии).
        let fc = self.fan_cfg.get();
        let pinning = match self.pinning.get() {
            0 => Pinning::Off,
            1 => Pinning::snap(),
            _ => Pinning::Grid { step: 25.0 },
        };
        let mut view = common!(
            Fan::new("stress-fan")
                .corner(fc.corner)
                .children(fc.children),
            &cfgs[2]
        )
        .host(self.host.get())
        .movable(self.movable.get())
        .pinning(pinning);
        if let Some((side, cap)) = fc.sane {
            view = view.size(Size::Fixed(side)).capacity(cap);
        }
        if let Some(p) = fc.placement {
            view = view.placement(p);
        }
        if let Some(a) = fc.anchor {
            view = view.anchor(a);
        }
        let mut st = self.fan_state.borrow_mut();
        let out = view.show_hud(&ctx, Id::unique("stress-fan-hud"), &radial, &mut st);
        // Покрытие: раскрыта ячейка с видимыми детьми при ряде или плашках
        // (Auto засчитывается в оба: вид выбирает раскладка по месту).
        let open = st.open;
        // Куда целить нажатие на хаб: свёрнутый — центр его рамки, раскрытый
        // — угол квадрата в 38·k от вершины, ближайший к прошлому хабу
        // (при тяге хаб идёт за указателем, ориентацию выбирает веер).
        let u = out.used_rect;
        if u.is_finite() && u != Rect::NOTHING {
            if st.collapsed || out.class == Class::Hub {
                self.fan_hub.set(u.center());
            } else {
                let k = u.width() / 303.961_3;
                let (dx, dy) = (38.0 * k, 38.0 * k);
                let prev = self.fan_hub.get();
                let best = [
                    pos2(u.min.x + dx, u.min.y + dy),
                    pos2(u.max.x - dx, u.min.y + dy),
                    pos2(u.min.x + dx, u.max.y - dy),
                    pos2(u.max.x - dx, u.max.y - dy),
                ]
                .into_iter()
                .min_by(|a, b| a.distance(prev).total_cmp(&b.distance(prev)));
                if let Some(b) = best.filter(|b| fin(*b)) {
                    self.fan_hub.set(b);
                }
            }
        }
        let kids = out.class == Class::Full
            && open.is_some()
            && self.specs.borrow().iter().any(|s| {
                s.visible
                    && s.enabled
                    && s.id.is_some_and(|id| {
                        open == Some(egui_radial::RadialId::new(("n", id)).value())
                    })
                    && s.children.iter().any(|c| c.visible)
            });
        drop(st);
        if kids {
            if matches!(fc.children, FanChildren::Row | FanChildren::Auto) {
                self.fan_row_frames.set(self.fan_row_frames.get() + 1);
            }
            if matches!(fc.children, FanChildren::Plates | FanChildren::Auto) {
                self.fan_plate_frames.set(self.fan_plate_frames.get() + 1);
            }
        }
        for e in &out.events {
            if let RadialEvent::Moved(p) = e {
                if fin(*p) {
                    self.fan_hub.set(*p);
                }
                self.fan_moved_frames.set(self.fan_moved_frames.get() + 1);
                break;
            }
        }
        handle(out.events, out.used_rect, false);

        // Девятая: `Wheel::show_popup` (жест правой кнопкой, смах, отпускание).
        // При обычных размере и ёмкости — без фильтра и с включённой панелью
        // (иначе почти все узлы заглушены и выбирать нечего); враждебные
        // настройки — как у остальных панелей.
        let mut wcfg = cfgs[3];
        if self.wheel_sane.get().is_some() {
            wcfg.filter = "";
            wcfg.enabled = true;
        }
        let mut view = common!(
            Wheel::new("stress-wheel").children(self.wheel_children.get()),
            &wcfg
        );
        if let Some((side, cap)) = self.wheel_sane.get() {
            view = view.size(Size::Fixed(side)).capacity(cap);
        }
        let out = view.show_popup(
            &ctx,
            self.wheel_at.get(),
            self.wheel_open.get(),
            &radial,
            &mut self.wheel_state.borrow_mut(),
        );
        if self.wheel_btn.get() && self.wheel_open.get() && out.pointer_over {
            self.wheel_gesture_frames
                .set(self.wheel_gesture_frames.get() + 1);
        }
        if out.events.iter().any(|e| {
            matches!(
                e,
                RadialEvent::Action(_) | RadialEvent::Toggled { .. } | RadialEvent::Stepped { .. }
            )
        }) {
            self.wheel_pick_frames.set(self.wheel_pick_frames.get() + 1);
        }
        if out.events.contains(&RadialEvent::Closed) {
            self.wheel_open.set(false);
        }
        handle(out.events, out.used_rect, false);
    }
}

/// Случайные события кадра. `pos` — где указатель; `down` — зажатые кнопки;
/// `ak` — узлы AccessKit прошлого кадра.
fn events(r: &Rng, pos: &Cell<Pos2>, down: &Cell<[bool; 2]>, ak: &[NodeId]) -> Vec<Event> {
    let mut out = Vec::new();
    for _ in 0..r.below(4) {
        match r.below(18) {
            0..=4 => {
                // Движение: случайная точка или рядом с прошлой (тяга).
                let p = if r.chance(0.5) {
                    pos.get() + vec2(r.f32_in(-40.0, 40.0), r.f32_in(-40.0, 40.0))
                } else {
                    pos2(r.f32_in(-60.0, 1700.0), r.f32_in(-60.0, 960.0))
                };
                pos.set(p);
                out.push(Event::PointerMoved(p));
            }
            5..=7 => {
                let b = r.below(2);
                let button = [PointerButton::Primary, PointerButton::Secondary][b];
                let mut d = down.get();
                d[b] = !d[b];
                down.set(d);
                out.push(ev::pointer_button(pos.get(), button, d[b], Modifiers::NONE));
            }
            8 => out.extend(ev::click(pos.get(), Modifiers::NONE)),
            // Колесо конечное: NaN в дельте роняет сам egui 0.37
            // (`WheelState::after_events`, debug-сравнение векторов), а
            // бэкенды его не шлют.
            9 => out.push(ev::wheel(
                vec2(
                    r.f32_in(-3.0, 3.0),
                    r.pick(&[-120.0, -1.0, 0.0, 1.0, 40.0, 1e6]),
                ),
                Modifiers::NONE,
            )),
            10 | 11 => {
                let k = r.pick(&KEYS);
                let m = if r.chance(0.1) {
                    Modifiers::SHIFT
                } else {
                    Modifiers::NONE
                };
                if r.chance(0.7) {
                    out.extend(ev::key(k, m));
                } else {
                    // Нажатие без отпускания (удержание Enter/Space) или
                    // отпускание без нажатия.
                    out.push(ev::key_event(k, r.chance(0.5), m));
                }
            }
            12 => out.push(Event::WindowFocused(r.chance(0.5))),
            13 => out.push(Event::PointerGone),
            14 if !ak.is_empty() => {
                let action = r.pick(&[
                    Action::Click,
                    Action::Focus,
                    Action::Expand,
                    Action::Collapse,
                    Action::Increment,
                    Action::Decrement,
                ]);
                out.push(Event::AccessKitActionRequest(accesskit::ActionRequest {
                    action,
                    target_tree: accesskit::TreeId::ROOT,
                    target_node: r.pick(ak),
                    data: None,
                }));
            }
            // Начало тяги: нажатие в центре окна, где стоит поле сот (дальше
            // тянут случайные близкие движения при зажатой кнопке).
            16 | 17 => {
                let p = pos2(500.0, 350.0) + vec2(r.f32_in(-180.0, 180.0), r.f32_in(-180.0, 180.0));
                pos.set(p);
                out.push(Event::PointerMoved(p));
                let mut d = down.get();
                d[0] = true;
                down.set(d);
                out.push(ev::pointer_button(
                    p,
                    PointerButton::Primary,
                    true,
                    Modifiers::NONE,
                ));
            }
            _ => out.push(Event::Text(r.pick(&["а", "1", " "]).to_owned())),
        }
    }
    out
}

fn run(seed: u64, frames: usize) {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let rig = Rig::new(SIZES[0]).with_accesskit().warmed_up();
    let app = App::new(seed);
    let r = Rng::new(seed ^ 0x9E37_79B9_7F4A_7C15);
    let pos = Cell::new(pos2(300.0, 300.0));
    let down = Cell::new([false; 2]);
    let mut ak: Vec<NodeId> = Vec::new();
    let mut grab = 0u8;
    // Сценарий жеста колеса: кадров до конца смаха и точка, вокруг которой он идёт.
    let mut wgrab = 0u8;
    let mut wstarts = 0usize;
    let mut wcenter = pos2(500.0, 300.0);
    let warm = frames / 5;
    let sample_every = (frames / 200).max(1);
    let mut samples: Vec<(usize, i64)> = Vec::new();
    let t0 = std::time::Instant::now();

    for frame in 0..frames {
        app.mutate();
        if r.chance(0.005) {
            rig.set_size(r.pick(&SIZES));
        }
        if r.chance(0.003) {
            rig.set_focused(r.chance(0.5));
        }
        // Кадры сценария жеста колеса идут без случайного ввода (иначе первая же
        // случайная кнопка, Esc или потеря фокуса отменила бы почти каждый
        // жест); вне сценария ввод — как прежде и отменяет жест в ходу.
        let wstart = wgrab == 0 && !app.wheel_open.get() && r.chance(0.04);
        let mut evs = if wgrab > 0 || wstart {
            Vec::new()
        } else {
            events(&r, &pos, &down, &ak)
        };
        // Жест тяги хаба веера: нажатие на хабе прошлого кадра, три кадра
        // движения рядом, отпускание (даёт `Moved`, когда хаб удалось взять).
        if grab == 0 && wgrab == 0 && r.chance(0.08) {
            grab = 5;
            let hub = app.fan_hub.get();
            let hub = if hub.x.is_finite() && hub.y.is_finite() {
                hub
            } else {
                pos2(150.0, 150.0)
            };
            pos.set(hub);
            evs.push(Event::PointerMoved(hub));
            let mut d = down.get();
            d[0] = true;
            down.set(d);
            evs.push(ev::pointer_button(
                hub,
                PointerButton::Primary,
                true,
                Modifiers::NONE,
            ));
        } else if grab > 0 {
            grab -= 1;
            let p = pos.get() + vec2(r.f32_in(-80.0, 80.0), r.f32_in(-60.0, 60.0));
            pos.set(p);
            evs.push(Event::PointerMoved(p));
            if grab == 0 {
                let mut d = down.get();
                d[0] = false;
                down.set(d);
                evs.push(ev::pointer_button(
                    p,
                    PointerButton::Primary,
                    false,
                    Modifiers::NONE,
                ));
            }
        }
        // Жест колеса: нажатие правой кнопкой с открытием popup тем же кадром,
        // шесть кадров смаха по кругу, затем конец (отпускание, Esc, потеря
        // фокуса, уход указателя или ничего: кнопка остаётся зажатой).
        if wgrab == 0 && app.wheel_open.get() && r.chance(0.04) {
            // Колесо уже открыто (прошлый жест без выбора): приложение закрывает его.
            app.wheel_open.set(false);
        } else if wstart {
            wgrab = 7;
            wstarts += 1;
            wcenter = pos2(r.f32_in(250.0, 750.0), r.f32_in(200.0, 450.0));
            app.wheel_at.set(wcenter);
            app.wheel_open.set(true);
            pos.set(wcenter);
            evs.push(Event::PointerMoved(wcenter));
            let mut d = down.get();
            d[1] = true;
            down.set(d);
            app.wheel_btn.set(true);
            evs.push(ev::pointer_button(
                wcenter,
                PointerButton::Secondary,
                true,
                Modifiers::NONE,
            ));
        } else if wgrab > 1 {
            wgrab -= 1;
            let a = r.f32_in(0.0, std::f32::consts::TAU);
            // Последний шаг чаще на кольце секторов (апофемы 58 и 132 при k = 1).
            let rad = if wgrab == 1 && r.chance(0.8) {
                r.f32_in(70.0, 120.0)
            } else {
                r.f32_in(40.0, 200.0)
            };
            let p = wcenter + vec2(a.cos(), a.sin()) * rad;
            pos.set(p);
            evs.push(Event::PointerMoved(p));
        } else if wgrab == 1 {
            wgrab = 0;
            let p = pos.get();
            match r.below(15) {
                0..=9 => {
                    let mut d = down.get();
                    d[1] = false;
                    down.set(d);
                    app.wheel_btn.set(false);
                    evs.push(ev::pointer_button(
                        p,
                        PointerButton::Secondary,
                        false,
                        Modifiers::NONE,
                    ));
                }
                10 => evs.extend(ev::key(Key::Escape, Modifiers::NONE)),
                11 => evs.push(Event::WindowFocused(false)),
                12 => evs.push(Event::PointerGone),
                _ => {}
            }
        }
        if !down.get()[1] {
            app.wheel_btn.set(false);
        }
        app.primary_down.set(down.get()[0]);
        let dt = if r.chance(0.01) {
            r.pick(&[0.0, 1.0, 5.0])
        } else {
            1.0 / 60.0
        };
        let out = rig.frame_dt(dt, evs, |ui| app.draw(ui));

        for (clip, s) in out.flat_clipped() {
            if let Err(bad) = shape_ok(&s) {
                panic!("кадр {frame}: не конечная фигура (клип {clip:?}): {bad}");
            }
        }
        for u in app.used.borrow().iter() {
            assert!(
                rect_ok(*u) || *u == Rect::NOTHING,
                "кадр {frame}: used_rect {u:?}"
            );
        }
        ak.clear();
        if let Some(update) = out.accesskit_update() {
            for (id, n) in &update.nodes {
                if let Some(b) = n.bounds() {
                    assert!(
                        [b.x0, b.y0, b.x1, b.y1].iter().all(|v| v.is_finite()),
                        "кадр {frame}: границы AccessKit {b:?}"
                    );
                }
                if ak.len() < 256 {
                    ak.push(*id);
                }
            }
        }
        drop(out);
        if std::env::var_os("RADIAL_STRESS_TRACE").is_some() && frame % (frames / 20).max(1) == 0 {
            eprintln!(
                "T17TRACE {frame} {:?} live={} n={} атлас={:?}",
                t0.elapsed(),
                LIVE.load(Relaxed),
                app.specs.borrow().len(),
                rig.ctx().fonts_mut(|f| f.font_image_size())
            );
        }
        if frame >= warm && frame % sample_every == 0 {
            // Без картинки атласа шрифтов: egui удваивает её высоту, когда
            // кончается место под новые размеры глифов (лупа и масштабы
            // сот дают их много), — ступени по 4 МБ до потолка текстуры,
            // дальше плато; на коротком прогоне ступень попадает в последнюю
            // четверть и выглядит ростом.
            let [aw, ah] = rig.ctx().fonts_mut(|f| f.font_image_size());
            let atlas = (aw * ah * std::mem::size_of::<egui::Color32>()) as i64;
            samples.push((frame, LIVE.load(Relaxed) - atlas));
        }
    }

    // Рост: среднее последней четверти против второй четверти прогона.
    let mean = |lo: usize, hi: usize| {
        let v: Vec<i64> = samples
            .iter()
            .filter(|(f, _)| (lo..hi).contains(f))
            .map(|(_, b)| *b)
            .collect();
        v.iter().sum::<i64>() / (v.len().max(1) as i64)
    };
    if frames >= 2000 {
        assert!(
            app.tiny_open.get() >= frames / 200,
            "список класса Tiny почти не встречался: {} кадров из {frames}",
            app.tiny_open.get()
        );
    }
    if frames >= 2000 {
        assert!(
            app.lens_frames.get() >= frames / 200,
            "лупа сот почти не встречалась: {} кадров из {frames}",
            app.lens_frames.get()
        );
        assert!(
            app.pan_frames.get() >= frames / 200,
            "тяга сот почти не встречалась: {} кадров из {frames}",
            app.pan_frames.get()
        );
    }
    if frames >= 2000 {
        for (name, n) in [
            ("ряд детей", app.fan_row_frames.get()),
            ("плашки", app.fan_plate_frames.get()),
            ("тяга хаба", app.fan_moved_frames.get()),
        ] {
            assert!(
                n >= frames / 200,
                "веер: «{name}» почти не встречался: {n} кадров из {frames}"
            );
        }
    }
    if std::env::var_os("RADIAL_STRESS_TRACE").is_some() {
        eprintln!(
            "T19WHEEL начато={wstarts} жест={} выбор={} из {frames}",
            app.wheel_gesture_frames.get(),
            app.wheel_pick_frames.get()
        );
    }
    if frames >= 2000 {
        // Жест в ходу — не реже 0,5 % кадров; выбор по отпусканию (одно
        // событие на жест, `Action` только у узлов-действий под указателем) —
        // не реже 0,025 %.
        assert!(
            app.wheel_gesture_frames.get() >= frames / 200,
            "колесо: жест в ходу почти не встречался: {} кадров из {frames}",
            app.wheel_gesture_frames.get()
        );
        assert!(
            app.wheel_pick_frames.get() >= (frames / 4000).max(1),
            "колесо: выбор по отпусканию почти не встречался: {} кадров из {frames}",
            app.wheel_pick_frames.get()
        );
    }
    if std::env::var_os("RADIAL_STRESS_TRACE").is_some() {
        eprintln!(
            "T8FAN ряд={} плашки={} тяга={} из {frames}",
            app.fan_row_frames.get(),
            app.fan_plate_frames.get(),
            app.fan_moved_frames.get()
        );
        eprintln!(
            "T11HEX lens={} pan={} tiny={} из {frames}",
            app.lens_frames.get(),
            app.pan_frames.get(),
            app.tiny_open.get()
        );
    }
    let q = frames / 4;
    let (second, last) = (mean(q, 2 * q), mean(3 * q, frames));
    assert!(
        last - second <= GROWTH_LIMIT,
        "живые байты растут: вторая четверть {second}, последняя {last} (+{} КБ)",
        (last - second) / 1024
    );
}

fn frames() -> usize {
    std::env::var("RADIAL_STRESS_FRAMES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(FRAMES)
}

#[test]
fn random_events_all_placements_no_panic_finite_bounded() {
    run(0x5EED_0001, frames());
}

#[test]
#[ignore = "10⁶ кадров — долго (запуск: -- --ignored)"]
fn random_events_million_frames() {
    run(0x5EED_0002, 1_000_000);
}

// ---------------------------------------------------------------------------
// Враждебная тема, подписи, масштаб и возврат к покою (аудит надёжности,
// 09.11.2026)
//
// Каждый из пяти видов в каждом из четырёх размещений (у `show_in` —
// прямоугольник обычный, нулевой, отрицательный, NaN, 1e9, 3 × 3) под
// случайным вводом, с враждебной темой (`RadialStyle`: числа — из `HOSTILE`,
// цвета — прозрачные и случайные), экзотическими подписями (пусто, пробелы,
// переводы строк, RTL, эмодзи с ZWJ, комбинируемые знаки, NUL, RLO, до 420
// знаков), составом 0/1/2/5/8/13/40 узлов с детьми, удержанием и
// выключенными узлами, сменой состава посреди раскрытия и жеста, масштабом
// `ppp` 0,25…4. Проверки кадра — как у главного прогона (конечные фигуры,
// AccessKit, `used_rect`). Каждые `RECOVER_EVERY` кадров — возврат к покою:
// кнопки и клавиши отпущены, указатель ушёл, popup закрыт приложением; панель
// обязана за ≤ 10 с перестать просить кадры (`repaint_delay == MAX`: ни
// жеста, ни удержания, ни анимации, которые не кончаются) и не слать событий,
// кроме `Closed`/`HoldCancelled`/`Collapsed` первых кадров. Затем popup
// открывается заново без кнопки и обязан закрыться нажатием в углу окна или
// Esc — «не закрываемого» popup нет.

const EXOTIC: [&str; 12] = [
    "",
    " ",
    "\n\n",
    "\t\t",
    "مرحبا بالعالم",
    "שלום עולם",
    "👍🏽🚀🔥👨\u{200D}👩\u{200D}👧",
    "e\u{301}\u{301}\u{301}\u{301}",
    "a\u{0}b",
    "\u{202E}gnol",
    "Ж",
    "W",
];

/// Кадров между возвратами к покою.
const RECOVER_EVERY: usize = 240;

fn exotic_label(r: &Rng) -> String {
    if r.chance(0.08) {
        "Подпись".repeat(1 + r.below(60))
    } else {
        r.pick(&EXOTIC).to_owned()
    }
}

fn hostile_style(r: &Rng) -> egui_radial::RadialStyle {
    let mut s = egui_radial::RadialStyle::from_visuals(&egui::Visuals::dark());
    for f in [
        &mut s.node_size,
        &mut s.ring_radius,
        &mut s.hex_size,
        &mut s.hub_size,
        &mut s.chip_w,
        &mut s.chip_h,
        &mut s.chip_radius,
        &mut s.chip_spread_deg,
        &mut s.icon_size,
        &mut s.anim_secs,
        &mut s.stagger_ms,
        &mut s.anim_speed,
        &mut s.fill_opacity,
        &mut s.track_opacity,
    ] {
        if r.chance(0.35) {
            *f = r.pick(&HOSTILE);
        }
    }
    for c in [
        &mut s.fg,
        &mut s.node_bg,
        &mut s.line,
        &mut s.bg,
        &mut s.focus_ring,
        &mut s.accent,
    ] {
        if r.chance(0.2) {
            *c = if r.chance(0.5) {
                egui::Color32::TRANSPARENT
            } else {
                let v = r.next().to_le_bytes();
                egui::Color32::from_rgba_premultiplied(v[0], v[1], v[2], v[3])
            };
        }
    }
    s
}

fn exotic_model(r: &Rng) -> Radial<'static, u32> {
    let n = r.pick(&[0usize, 1, 2, 5, 8, 8, 13, 40]);
    let mut rad = Radial::new();
    for i in 0..n as u32 {
        let mut node = match r.below(5) {
            0 => Node::toggle(exotic_label(r), r.chance(0.5)),
            1 => Node::stepper(exotic_label(r), r.pick(&HOSTILE), 0.0..=1.0, 0.1),
            2 => Node::gauge(exotic_label(r), r.pick(&HOSTILE)),
            _ => Node::new(exotic_label(r), i),
        };
        // Явные id — без повторов (повтор — документированная ошибка
        // приложения); без id — авто-id по подписи (повторы подписей).
        if r.chance(0.5) {
            node = node.id(("adv", i));
        }
        if r.chance(0.15) {
            node = node.hold_to_confirm(Duration::from_millis(r.pick(&[0, 1, 300, 5000])));
        }
        if r.chance(0.2) {
            node = node.badge(Badge::count(r.below(100_000) as u32));
        }
        if r.chance(0.2) {
            node = node.progress(r.pick(&HOSTILE));
        }
        node = node.enabled(r.chance(0.85)).visible(r.chance(0.95));
        let kids = if r.chance(0.4) {
            r.pick(&[1usize, 3, 7, 10])
        } else {
            0
        };
        for j in 0..kids as u32 {
            let ch = Child::new(exotic_label(r), 1000 + 10 * i + j)
                .enabled(r.chance(0.85))
                .visible(r.chance(0.95));
            node = node.child(ch);
        }
        rad.push(node);
    }
    rad
}

#[derive(Clone, Copy, Debug)]
enum Place {
    Show,
    In(Rect),
    Hud,
    Popup,
}

const IN_RECTS: [Rect; 6] = [
    Rect::from_min_max(pos2(100.0, 80.0), pos2(500.0, 480.0)),
    Rect::from_min_max(pos2(200.0, 200.0), pos2(200.0, 200.0)),
    Rect::from_min_max(pos2(400.0, 400.0), pos2(100.0, 100.0)),
    Rect::from_min_max(pos2(f32::NAN, 0.0), pos2(300.0, f32::NAN)),
    Rect::from_min_max(pos2(-1e9, -1e9), pos2(1e9, 1e9)),
    Rect::from_min_max(pos2(50.0, 50.0), pos2(53.0, 53.0)),
];

/// Настройки кадра враждебного прогона.
struct Adv<'s> {
    view: usize,
    place: Place,
    style: &'s egui_radial::RadialStyle,
    animate: bool,
    at: Pos2,
}

/// Один вид в одном размещении.
fn adv_show(
    ui: &mut Ui,
    a: &Adv<'_>,
    radial: &Radial<'static, u32>,
    st: &mut RadialState,
    open: bool,
) -> egui_radial::RadialOutput<u32> {
    let ctx = ui.ctx().clone();
    macro_rules! go {
        ($v:expr) => {{
            let v = $v
                .style(a.style.clone())
                .animate(a.animate)
                .size(Size::default());
            match a.place {
                Place::Show => v.show(ui, radial, st),
                Place::In(rect) => v.show_in(ui, rect, radial, st),
                Place::Hud => v.show_hud(&ctx, Id::unique("adv-hud"), radial, st),
                Place::Popup => v.show_popup(&ctx, a.at, open, radial, st),
            }
        }};
    }
    match a.view {
        0 => go!(Orbit::new("adv")),
        1 => go!(HexOrbit::new("adv")),
        2 => go!(HexField::new("adv").pan(true).slots(true)),
        3 => go!(Fan::new("adv")),
        _ => go!(Wheel::new("adv")),
    }
}

fn check_frame(out: &egui_test_rig::FrameOutput, what: &str) {
    for (clip, s) in out.flat_clipped() {
        if let Err(bad) = shape_ok(&s) {
            panic!("{what}: не конечная фигура (клип {clip:?}): {bad}");
        }
    }
    if let Some(update) = out.accesskit_update() {
        for (_, n) in &update.nodes {
            // `GenericContainer` — узлы самого egui (у `Scene` в первом кадре
            // границы `Rect::NOTHING` и без панели); панель такой роли не ставит.
            if n.role() == accesskit::Role::GenericContainer {
                continue;
            }
            if let Some(b) = n.bounds() {
                assert!(
                    [b.x0, b.y0, b.x1, b.y1].iter().all(|v| v.is_finite()),
                    "{what}: границы AccessKit {b:?} у {:?} {:?}",
                    n.role(),
                    n.label()
                );
            }
        }
    }
}

fn adversarial_run(seed: u64, frames: usize) {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let r = Rng::new(seed);
    let pos = Cell::new(pos2(300.0, 300.0));
    let down = Cell::new([false; 2]);
    let mut frame = 0;
    while frame < frames {
        for view in 0..5 {
            for pi in 0..4 {
                let place = match pi {
                    0 => Place::Show,
                    1 => Place::In(r.pick(&IN_RECTS)),
                    2 => Place::Hud,
                    _ => Place::Popup,
                };
                let what0 = format!("вид {view}, {place:?}");
                let rig = Rig::new(r.pick(&SIZES)).with_accesskit().warmed_up();
                let ppp = r.pick(&[1.0_f32, 1.0, 1.25, 1.5, 2.0, 0.25, 4.0]);
                rig.ctx().set_pixels_per_point(ppp);
                let mut st = RadialState::default();
                let mut style = hostile_style(&r);
                let mut radial = exotic_model(&r);
                let mut animate = r.chance(0.7);
                let mut open = true;
                let at = r.pick(&[
                    pos2(400.0, 300.0),
                    pos2(f32::NAN, 1.0),
                    pos2(-1e9, 1e9),
                    pos2(0.0, 0.0),
                ]);
                let mut ak: Vec<NodeId> = Vec::new();
                for i in 0..RECOVER_EVERY {
                    if r.chance(0.02) {
                        style = hostile_style(&r);
                    }
                    if r.chance(0.02) {
                        // Состав меняется посреди раскрытия, жеста и удержания.
                        radial = exotic_model(&r);
                    }
                    if r.chance(0.01) {
                        animate = !animate;
                    }
                    if r.chance(0.01) {
                        garbage_state(&mut st, &r);
                    }
                    if r.chance(0.02) {
                        open = !open;
                    }
                    let evs = events(&r, &pos, &down, &ak);
                    let what = format!("{what0}, кадр {i}");
                    let a = Adv {
                        view,
                        place,
                        style: &style,
                        animate,
                        at,
                    };
                    let out = rig.frame(evs, |ui| {
                        let o = adv_show(ui, &a, &radial, &mut st, open);
                        assert!(
                            rect_ok(o.used_rect) || o.used_rect == Rect::NOTHING,
                            "{what}: used_rect {:?}",
                            o.used_rect
                        );
                        if o.events.contains(&RadialEvent::Closed) {
                            open = false;
                        }
                    });
                    check_frame(&out, &what);
                    ak.clear();
                    if let Some(u) = out.accesskit_update() {
                        ak.extend(u.nodes.iter().map(|(id, _)| *id).take(64));
                    }
                    frame += 1;
                }
                let a = Adv {
                    view,
                    place,
                    style: &style,
                    animate,
                    at,
                };
                adv_recover(
                    &rig,
                    &pos,
                    &down,
                    &what0,
                    matches!(place, Place::Popup),
                    |ui, open| adv_show(ui, &a, &radial, &mut st, open),
                );
            }
        }
    }
}

/// Возврат к покою и проверка, что popup закрывается (см. заголовок блока).
fn adv_recover(
    rig: &Rig,
    pos: &Cell<Pos2>,
    down: &Cell<[bool; 2]>,
    what: &str,
    popup: bool,
    mut show: impl FnMut(&mut Ui, bool) -> egui_radial::RadialOutput<u32>,
) {
    let mut evs = Vec::new();
    for (b, button) in [PointerButton::Primary, PointerButton::Secondary]
        .into_iter()
        .enumerate()
    {
        if down.get()[b] {
            evs.push(ev::pointer_button(
                pos.get(),
                button,
                false,
                Modifiers::NONE,
            ));
        }
    }
    down.set([false; 2]);
    for k in KEYS {
        evs.push(ev::key_event(k, false, Modifiers::NONE));
    }
    evs.push(Event::WindowFocused(true));
    evs.push(Event::PointerGone);
    rig.set_focused(true);
    let mut quiet = false;
    for i in 0..600 {
        let mut stray = Vec::new();
        let out = rig.frame(std::mem::take(&mut evs), |ui| {
            let o = show(ui, false);
            stray.extend(o.events.into_iter().filter(|e| {
                !matches!(
                    e,
                    RadialEvent::Closed
                        | RadialEvent::HoldCancelled { .. }
                        | RadialEvent::Collapsed(_)
                )
            }));
        });
        assert!(
            i < 3 || stray.is_empty(),
            "{what}: события в покое (кадр {i}): {stray:?}"
        );
        if i >= 3 && out.repaint_delay() == Duration::MAX {
            quiet = true;
            break;
        }
    }
    assert!(quiet, "{what}: панель не затихла за 10 с без ввода");
    // Popup открывается заново (без кнопки — режим «щелчком») и обязан
    // закрыться нажатием в углу окна или Esc.
    if !popup {
        return;
    }
    let corner = pos2(1.0, 1.0);
    for i in 0..12 {
        let evs = match i {
            4 => ev::click(corner, Modifiers::NONE),
            8 => ev::key(Key::Escape, Modifiers::NONE),
            _ => Vec::new(),
        };
        let mut closed = false;
        rig.frame(evs, |ui| {
            let o = show(ui, true);
            closed = o.events.contains(&RadialEvent::Closed);
        });
        if closed {
            return;
        }
    }
    panic!("{what}: popup не закрылся ни нажатием вне, ни Esc");
}

#[test]
fn adversarial_style_labels_ppp_recover() {
    let frames = std::env::var("RADIAL_ADV_FRAMES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(40 * RECOVER_EVERY);
    adversarial_run(0xAD7E_0001, frames);
}

/// Один `Id` у разных видов: приложение меняет вид панели на том же месте
/// (та же соль, тот же `hud_id`) каждые несколько кадров — память экземпляра
/// прошлого вида (раскрытие, страницы, сдвиг поля, жест колеса, ориентация
/// веера) не должна ронять, давать не конечные фигуры или не затихать.
#[test]
fn id_reuse_across_views_no_panic_and_quiet() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let r = Rng::new(0x1D_2E05);
    let style = egui_radial::RadialStyle::from_visuals(&egui::Visuals::dark());
    let pos = Cell::new(pos2(400.0, 300.0));
    let down = Cell::new([false; 2]);
    for pi in 0..4 {
        let rig = Rig::new(SIZES[0]).with_accesskit().warmed_up();
        let mut st = RadialState::default();
        let radial = {
            let mut m = Radial::new();
            for i in 0..9u32 {
                let mut n = Node::new(format!("Узел {i}"), i).id(("reuse", i));
                if i % 3 == 0 {
                    for j in 0..4 {
                        n = n.child(Child::new(format!("Дитя {j}"), 100 + j).id(("rk", i, j)));
                    }
                }
                m.push(n);
            }
            m
        };
        let place = match pi {
            0 => Place::Show,
            1 => Place::In(IN_RECTS[0]),
            2 => Place::Hud,
            _ => Place::Popup,
        };
        let mut view = 0;
        let mut ak = Vec::new();
        for i in 0..1500 {
            if i % 7 == 0 {
                view = r.below(5);
            }
            let a = Adv {
                view,
                place,
                style: &style,
                animate: true,
                at: pos2(400.0, 300.0),
            };
            let evs = events(&r, &pos, &down, &ak);
            let out = rig.frame(evs, |ui| {
                adv_show(ui, &a, &radial, &mut st, true);
            });
            check_frame(&out, &format!("{place:?}, кадр {i}, вид {view}"));
            ak.clear();
            if let Some(u) = out.accesskit_update() {
                ak.extend(u.nodes.iter().map(|(id, _)| *id).take(64));
            }
        }
        let a = Adv {
            view,
            place,
            style: &style,
            animate: true,
            at: pos2(400.0, 300.0),
        };
        adv_recover(
            &rig,
            &pos,
            &down,
            &format!("смена вида, {place:?}"),
            matches!(place, Place::Popup),
            |ui, open| adv_show(ui, &a, &radial, &mut st, open),
        );
    }
}

/// Поток клавиш: сотни нажатий стрелок, Home/End, Tab, Enter, Space и Esc
/// (с повтором) в одном кадре у каждого вида с фокусом — без паники, кадр
/// конечен, после потока панель затихает, а popup закрывается.
#[test]
fn key_repeat_flood_all_views() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let r = Rng::new(0xF100D);
    let style = egui_radial::RadialStyle::from_visuals(&egui::Visuals::dark());
    for view in 0..5 {
        for place in [Place::Show, Place::Popup] {
            let rig = Rig::new(SIZES[0]).with_accesskit().warmed_up();
            let mut st = RadialState::default();
            let radial = exotic_model(&r);
            let a = Adv {
                view,
                place,
                style: &style,
                animate: true,
                at: pos2(400.0, 300.0),
            };
            // Фокус: Tab до хаба (встроенные), popup берёт его сам.
            for _ in 0..3 {
                rig.frame(ev::key(Key::Tab, Modifiers::NONE), |ui| {
                    adv_show(ui, &a, &radial, &mut st, true);
                });
            }
            for i in 0..20 {
                let mut evs = Vec::new();
                for _ in 0..300 {
                    let k = r.pick(&KEYS);
                    // Esc закрыл бы popup в первом же кадре — реже.
                    if k == Key::Escape && r.chance(0.95) {
                        continue;
                    }
                    evs.push(Event::Key {
                        key: k,
                        physical_key: None,
                        pressed: true,
                        repeat: r.chance(0.8),
                        modifiers: Modifiers::NONE,
                    });
                }
                let out = rig.frame(evs, |ui| {
                    adv_show(ui, &a, &radial, &mut st, true);
                });
                check_frame(&out, &format!("вид {view}, {place:?}, поток {i}"));
            }
            let pos = Cell::new(pos2(400.0, 300.0));
            let down = Cell::new([false; 2]);
            adv_recover(
                &rig,
                &pos,
                &down,
                &format!("поток клавиш, вид {view}, {place:?}"),
                matches!(place, Place::Popup),
                |ui, open| adv_show(ui, &a, &radial, &mut st, open),
            );
        }
    }
}

/// Быстрые открытие и закрытие popup: `open` переключается каждый кадр
/// (и с зажатой правой кнопкой — жест колеса начинается в кадре открытия),
/// затем остаётся закрытым — панель затихает, событий действий нет; затем
/// открывается при указателе, уже стоящем над местом, и закрывается.
#[test]
fn popup_rapid_toggle_then_quiet() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let style = egui_radial::RadialStyle::from_visuals(&egui::Visuals::dark());
    let r = Rng::new(0x7066);
    for view in 0..5 {
        for held in [false, true] {
            let rig = Rig::new(SIZES[0]).with_accesskit().warmed_up();
            let mut st = RadialState::default();
            let radial = exotic_model(&r);
            let a = Adv {
                view,
                place: Place::Popup,
                style: &style,
                animate: true,
                at: pos2(500.0, 350.0),
            };
            let p = pos2(560.0, 300.0);
            rig.frame(vec![Event::PointerMoved(p)], |_| {});
            for i in 0..40 {
                let open = i % 2 == 0;
                let evs = if held && open {
                    vec![ev::pointer_button(
                        p,
                        PointerButton::Secondary,
                        true,
                        Modifiers::NONE,
                    )]
                } else if held {
                    vec![ev::pointer_button(
                        p,
                        PointerButton::Secondary,
                        false,
                        Modifiers::NONE,
                    )]
                } else {
                    Vec::new()
                };
                let mut acts = 0;
                let out = rig.frame(evs, |ui| {
                    let o = adv_show(ui, &a, &radial, &mut st, open);
                    acts += o
                        .events
                        .iter()
                        .filter(|e| matches!(e, RadialEvent::Action(_)))
                        .count();
                });
                check_frame(&out, &format!("вид {view}, удержание {held}, кадр {i}"));
                assert_eq!(acts, 0, "вид {view}, кадр {i}: действие без выбора");
            }
            let pos = Cell::new(p);
            let down = Cell::new([false; 2]);
            adv_recover(
                &rig,
                &pos,
                &down,
                &format!("быстрое переключение, вид {view}, удержание {held}"),
                true,
                |ui, open| adv_show(ui, &a, &radial, &mut st, open),
            );
        }
    }
}

/// Панель внутри `egui::Scene` (зум 0,05…20, тяга и колесо сцены) и
/// внутри `ScrollArea` со сдвигом: кадр конечен, ввод не роняет, панель
/// затихает.
#[test]
fn nested_in_scene_and_scroll_area() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let style = egui_radial::RadialStyle::from_visuals(&egui::Visuals::dark());
    let r = Rng::new(0x5CE7E);
    for view in 0..5 {
        for scene in [true, false] {
            let rig = Rig::new(SIZES[0]).with_accesskit().warmed_up();
            let mut st = RadialState::default();
            let radial = exotic_model(&r);
            let mut scene_rect = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
            let pos = Cell::new(pos2(400.0, 300.0));
            let down = Cell::new([false; 2]);
            let mut ak = Vec::new();
            let mut frame_fn = |rig: &Rig, evs: Vec<Event>, zoom: Option<f32>| {
                if let Some(z) = zoom {
                    scene_rect = Rect::from_center_size(pos2(400.0, 300.0), vec2(800.0, 600.0) / z);
                }
                rig.frame(evs, |ui| {
                    let a = Adv {
                        view,
                        place: Place::Show,
                        style: &style,
                        animate: true,
                        at: Pos2::ZERO,
                    };
                    if scene {
                        egui::Scene::new().zoom_range(0.01..=50.0).show(
                            ui,
                            &mut scene_rect,
                            |ui| {
                                adv_show(ui, &a, &radial, &mut st, true);
                            },
                        );
                    } else {
                        egui::ScrollArea::both()
                            .id_salt("adv-scroll")
                            .scroll_offset(vec2(37.0, 123.0))
                            .show(ui, |ui| {
                                ui.add_space(300.0);
                                adv_show(ui, &a, &radial, &mut st, true);
                                ui.add_space(900.0);
                            });
                    }
                })
            };
            for i in 0..600 {
                let zoom = (i % 100 == 0).then(|| r.pick(&[0.05_f32, 0.5, 1.0, 3.0, 20.0]));
                let evs = events(&r, &pos, &down, &ak);
                let out = frame_fn(&rig, evs, zoom);
                check_frame(&out, &format!("вид {view}, сцена {scene}, кадр {i}"));
                ak.clear();
                if let Some(u) = out.accesskit_update() {
                    ak.extend(u.nodes.iter().map(|(id, _)| *id).take(64));
                }
            }
            let mut evs = vec![
                ev::pointer_button(pos.get(), PointerButton::Primary, false, Modifiers::NONE),
                ev::pointer_button(pos.get(), PointerButton::Secondary, false, Modifiers::NONE),
                Event::PointerGone,
            ];
            for k in KEYS {
                evs.push(ev::key_event(k, false, Modifiers::NONE));
            }
            let mut quiet = false;
            for _ in 0..600 {
                let out = frame_fn(&rig, std::mem::take(&mut evs), None);
                if out.repaint_delay() == Duration::MAX {
                    quiet = true;
                    break;
                }
            }
            assert!(quiet, "вид {view}, сцена {scene}: не затихла");
        }
    }
}

// ---------------------------------------------------------------------------
// Жизнь вкладок: 100–150 вкладок × три панели, создание, закрытие, повторное
// создание и переключение тысячи раз. Видна одна вкладка; места панелей —
// постоянные `Id` ролей, ключ вкладки — `session(..)`.

/// Документ-вкладка приложения: её данные.
#[derive(Clone, Debug, PartialEq)]
struct TabDoc {
    id: u64,
    wheel_open: bool,
    wheel: RadialState,
    fan: RadialState,
    inline: RadialState,
}

impl TabDoc {
    fn new(id: u64) -> Self {
        Self {
            id,
            wheel_open: false,
            wheel: RadialState::default(),
            fan: RadialState::default(),
            inline: RadialState::default(),
        }
    }
}

/// Модель панелей вкладки: восемь узлов, у второго — три ребёнка, у
/// третьего — удержание.
fn tab_model() -> Radial<'static, u32> {
    let mut r = Radial::new();
    for i in 0..8u32 {
        let mut n = Node::new(LABELS[i as usize % LABELS.len()], i).id(("tab", i));
        if i == 1 {
            for j in 0..3u32 {
                n = n.child(Child::new(LABELS[j as usize + 1], 10 + j).id(("tab.kid", j)));
            }
        }
        if i == 2 {
            n = n.hold_to_confirm(Duration::from_millis(300));
        }
        r.push(n);
    }
    r
}

/// Центр колеса, хаб веера и центр встроенной панели (экран 1000 × 700).
const TAB_WHEEL: Pos2 = Pos2::new(500.0, 350.0);
const TAB_FAN: Pos2 = Pos2::new(150.0, 560.0);
const TAB_INLINE: Pos2 = Pos2::new(850.0, 150.0);

/// Кадр видимой вкладки: колесо (popup), веер (HUD) и встроенная орбита.
/// `session` — места ролей постоянны, ключ — вкладка; иначе антишаблон —
/// свои `Id` у каждой вкладки.
fn tab_frame(
    rig: &Rig,
    model: &Radial<'static, u32>,
    tab: &mut TabDoc,
    session: bool,
    evs: Vec<Event>,
) -> (egui_test_rig::FrameOutput, Vec<RadialEvent<u32>>) {
    let mut events: Vec<RadialEvent<u32>> = Vec::new();
    let out = rig.frame(evs, |ui| {
        let ctx = ui.ctx().clone();
        let (w, f, fan_id) = if session {
            (
                Wheel::new("tabs.wheel").session(tab.id),
                Fan::new("tabs.fan").session(tab.id),
                Id::NULL.with("tabs.fan"),
            )
        } else {
            (
                Wheel::new(("tabs.wheel", tab.id)),
                Fan::new("tabs.fan"),
                Id::NULL.with(("tabs.fan", tab.id)),
            )
        };
        let o = w.show_popup(&ctx, TAB_WHEEL, tab.wheel_open, model, &mut tab.wheel);
        if o.events.iter().any(|e| matches!(e, RadialEvent::Closed)) {
            tab.wheel_open = false;
        }
        events.extend(o.events);
        let o = f
            .movable(true)
            .anchor(TAB_FAN)
            .size(Size::Fixed(260.0))
            .show_hud(&ctx, fan_id, model, &mut tab.fan);
        events.extend(o.events);
        let mut inline = Orbit::new("tabs.inline").size(Size::Fixed(240.0));
        if session {
            inline = inline.session(tab.id);
        }
        let o = ui
            .push_id(if session { 0 } else { tab.id }, |ui| {
                inline.show_in(
                    ui,
                    Rect::from_center_size(TAB_INLINE, vec2(240.0, 240.0)),
                    model,
                    &mut tab.inline,
                )
            })
            .inner;
        events.extend(o.events);
    });
    (out, events)
}

/// Итоги прогона жизни вкладок.
#[derive(Debug, Default)]
struct TabsReport {
    /// Слоёв egui после разогрева и в конце; наибольшее за прогон.
    layers_warm: usize,
    layers_end: usize,
    layers_max: usize,
    /// Наибольшее число записей экземпляров крейта.
    instances_max: usize,
    /// Смен вкладки и смен с открытым колесом у новой.
    switches: usize,
    switches_open_new: usize,
    created: u64,
    /// Проверенных смен без ввода (тишина и простой).
    quiet_checked: usize,
    /// Живых байт: среднее второй и последней четверти.
    live_q2: i64,
    live_q4: i64,
}

/// Прогон жизни вкладок: `session` — рекомендованный шаблон (постоянные
/// `Id` ролей + ключ вкладки), иначе антишаблон (свой `Id` у каждой вкладки).
fn tabs_run(seed: u64, steps: usize, session: bool) -> TabsReport {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let rig = Rig::new([1000.0, 700.0]).warmed_up();
    let r = Rng::new(seed);
    let model = tab_model();
    let mut next_id = 1u64;
    let mut tabs: Vec<TabDoc> = (0..120)
        .map(|_| {
            next_id += 1;
            TabDoc::new(next_id)
        })
        .collect();
    let mut active = 0usize;
    let mut down = false;
    let mut rep = TabsReport::default();
    let mut samples: Vec<i64> = Vec::new();
    for step in 0..steps {
        // Операции приложения над вкладками.
        let mut switched = false;
        let roll = r.below(100);
        if roll < 12 && tabs.len() < 150 {
            next_id += 1;
            rep.created += 1;
            tabs.push(TabDoc::new(next_id));
            if r.chance(0.5) {
                active = tabs.len() - 1;
                switched = true;
            }
        } else if roll < 22 && tabs.len() > 100 {
            let k = r.below(tabs.len());
            let _ = tabs.swap_remove(k);
            if k == active || active >= tabs.len() {
                active = r.below(tabs.len());
                switched = true;
            } else if active == tabs.len() {
                active = k;
            }
        } else if roll < 47 {
            let k = r.below(tabs.len());
            switched = k != active;
            active = k;
        } else if roll < 57 {
            tabs[active].wheel_open = !tabs[active].wheel_open;
        }
        // Ввод: на кадрах смены — половина без ввода (проверка тишины),
        // половина — с вводом в тот же кадр (смена посреди жеста).
        let quiet = switched && r.chance(0.5);
        let mut evs = Vec::new();
        if !quiet && r.chance(0.6) {
            let targets = [TAB_WHEEL, TAB_FAN, TAB_INLINE];
            let c = r.pick(&targets);
            let pos = c + vec2(r.f32_in(-120.0, 120.0), r.f32_in(-120.0, 120.0));
            evs.push(Event::PointerMoved(pos));
            match r.below(6) {
                0 if !down => {
                    down = true;
                    evs.push(ev::pointer_button(
                        pos,
                        PointerButton::Primary,
                        true,
                        Modifiers::NONE,
                    ));
                }
                1 if down => {
                    down = false;
                    evs.push(ev::pointer_button(
                        pos,
                        PointerButton::Primary,
                        false,
                        Modifiers::NONE,
                    ));
                }
                2 => evs.push(ev::key_event(r.pick(&KEYS), true, Modifiers::NONE)),
                3 => evs.push(ev::pointer_button(
                    pos,
                    PointerButton::Secondary,
                    true,
                    Modifiers::NONE,
                )),
                _ => {}
            }
        }
        if switched {
            rep.switches += 1;
            rep.switches_open_new += usize::from(tabs[active].wheel_open);
        }
        let before = tabs[active].clone();
        let tab = &mut tabs[active];
        let (out, events) = tab_frame(&rig, &model, tab, session, evs);
        // Антишаблон проверяется только на слои: у своего `Id` вкладки
        // память её прошлого показа жива (HUD, скрытый посреди тяги, при
        // возврате сообщает `Moved` — положение уже записано тягой).
        if quiet && session {
            assert!(
                events.is_empty(),
                "шаг {step}: смена без ввода — без событий: {events:?}"
            );
            {
                assert_eq!(*tab, before, "шаг {step}: данные вкладки не тронуты сменой");
                // Кадр смены сам кадров не просит. Его итог может быть «ещё
                // кадр» — это эхо egui (запрос прошлого кадра даёт два кадра,
                // `context.rs` `outstanding`); причины кадра смены видны после
                // следующего кадра (`repaint_causes` — прошлого прохода).
                let (next, ev2) = tab_frame(&rig, &model, tab, session, vec![]);
                let ours: Vec<_> = rig
                    .ctx()
                    .repaint_causes()
                    .into_iter()
                    .filter(|c| c.file.contains("egui-radial"))
                    .collect();
                assert!(
                    ours.is_empty(),
                    "шаг {step}: кадр смены просил кадр: {ours:?}"
                );
                assert!(ev2.is_empty(), "шаг {step}: {ev2:?}");
                if next.repaint_delay() != Duration::MAX {
                    let _ = tab_frame(&rig, &model, tab, session, vec![]);
                    panic!(
                        "шаг {step}: после смены — простой (было {:?}); причины: {:?}; {before:?}",
                        out.repaint_delay(),
                        rig.ctx().repaint_causes()
                    );
                }
                rep.quiet_checked += 1;
            }
        }
        let s = egui_radial::stats(rig.ctx());
        rep.instances_max = rep.instances_max.max(s.instances);
        rep.layers_max = rep.layers_max.max(s.egui_layers);
        if step == steps / 10 {
            rep.layers_warm = s.egui_layers;
        }
        rep.layers_end = s.egui_layers;
        if step % 10 == 0 {
            // Без картинки атласа шрифтов (ступени роста — дело egui, см. `run`).
            let [aw, ah] = rig.ctx().fonts_mut(|f| f.font_image_size());
            let atlas = (aw * ah * std::mem::size_of::<egui::Color32>()) as i64;
            samples.push(LIVE.load(Relaxed) - atlas);
        }
    }
    let q = samples.len() / 4;
    let avg = |v: &[i64]| v.iter().sum::<i64>() / v.len().max(1) as i64;
    rep.live_q2 = avg(&samples[q..2 * q]);
    rep.live_q4 = avg(&samples[3 * q..]);
    rep
}

/// 6000 шагов жизни 100–150 вкладок (≈ 900 созданных за прогон): слоёв egui
/// не прибавляется после разогрева, записей крейта — по числу ролей, смены
/// без ввода — без событий, без правки данных вкладки и без кадров сверх;
/// живые байты на плато. Смена посреди нажатия, удержания, тяги, жеста и
/// с открытым колесом — без паник (половина смен идёт с вводом в том же
/// кадре).
#[test]
fn tabs_lifecycle_constant_role_ids_with_session() {
    let rep = tabs_run(0x7AB5_0001, 6000, true);
    eprintln!("жизнь вкладок, session: {rep:?}");
    assert!(rep.switches > 1000 && rep.created > 300, "{rep:?}");
    assert_eq!(
        rep.layers_end, rep.layers_warm,
        "слоёв не прибавляется: {rep:?}"
    );
    assert!(rep.layers_max <= rep.layers_warm, "{rep:?}");
    assert!(rep.instances_max <= 3, "по экземпляру на роль: {rep:?}");
    // Плато: прирост между второй и последней четвертью — в пределах шума.
    // В debug egui хранит строку-источник каждого нового `Id` навсегда
    // (`egui-0.37.0/src/id.rs`, `id_source::SOURCE_MAP`, только
    // `debug_assertions`): у каждой новой вкладки свои `Id` виджетов
    // (≈ 9 КБ строк на вкладку, ≈ 3 МБ за прогон) — это не крейт; release
    // (без карты) — плато.
    let limit = if cfg!(debug_assertions) {
        16 * 1024 * 1024
    } else {
        64 * 1024
    };
    assert!(
        rep.live_q4 - rep.live_q2 < limit,
        "живые байты растут: {rep:?}"
    );
}

/// Контроль (антишаблон): свой `Id` у каждой вкладки — слои egui копятся с
/// каждой показанной вкладкой (их egui не освобождает).
#[test]
fn tabs_lifecycle_fresh_id_per_tab_grows_layers() {
    let good = tabs_run(0x7AB5_0001, 3000, true);
    let bad = tabs_run(0x7AB5_0001, 3000, false);
    eprintln!("антишаблон: {bad:?}; шаблон: {good:?}");
    assert!(
        bad.layers_end > good.layers_end + 300,
        "слоёв: {} против {}",
        bad.layers_end,
        good.layers_end
    );
    assert!(bad.layers_end > bad.layers_warm + 200, "{bad:?}");
}
