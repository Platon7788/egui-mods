//! Соты (этап 2, спека §9.2): вид `HexOrbit` — 12 клеток `ring(2)` вокруг
//! шестигранной карточки хаба.
//!
//! Сцена: экран 1000 × 640, мир — холст `CLICK | DRAG` во весь экран, панель
//! `show_in` в квадрате 480 с центром (300, 320): стиль не масштабируется
//! (сторона клетки `S = 34`, ширина `√3·S`). Клетки позиций — `ring(2)` от
//! верха по часовой стрелке.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, RefCell};
use std::time::Duration;

use egui::epaint::Mesh;
use egui::{Color32, Id, Modifiers, Pos2, Rect, Sense, Shape, Ui, Vec2, Visuals, vec2};
use egui_radial::{
    Child, Class, Glyph, HexOrbit, Hub, Labels, Node, Radial, RadialEvent, RadialState,
    RadialStyle, Size,
};
use egui_test_rig::{FrameOutput, Rig, ev};

const M: Modifiers = Modifiers::NONE;
const C: Pos2 = Pos2::new(300.0, 320.0);
/// Сторона клетки при 480.
const S: f32 = 34.0;
const SQRT_3: f32 = 1.732_050_8;
/// Нарисованная сота — доля клетки.
const DRAW: f32 = 0.93;
/// Клетки позиций `HexOrbit` (осевые координаты, `ring(2)` от верха).
const CELLS: [(i32, i32); 12] = [
    (1, -2),
    (2, -2),
    (2, -1),
    (2, 0),
    (1, 1),
    (0, 2),
    (-1, 2),
    (-2, 2),
    (-2, 1),
    (-2, 0),
    (-1, -1),
    (0, -2),
];
/// Точка вне квадрата панели: указатель «ушёл».
const AWAY: Pos2 = Pos2::new(990.0, 630.0);
/// Свой цвет контура фокуса — тест видит именно его.
const FOCUS_RING: Color32 = Color32::from_rgb(1, 200, 3);

/// Центр клетки позиции `pos` при квадрате `d` с центром `c`.
fn cell_at(c: Pos2, pos: usize, s: f32) -> Pos2 {
    let (q, r) = CELLS[pos];
    let (q, r) = (q as f32, r as f32);
    c + vec2(s * SQRT_3 * (q + r * 0.5), 1.5 * s * r)
}

fn cell(pos: usize) -> Pos2 {
    cell_at(C, pos, S)
}

fn square() -> Rect {
    Rect::from_center_size(C, Vec2::splat(480.0))
}

fn style() -> RadialStyle {
    let mut s = RadialStyle::from_visuals(&Visuals::dark());
    s.focus_ring = FOCUS_RING;
    s
}

fn rig() -> Rig {
    Rig::new([1000.0, 640.0]).warmed_up()
}

/// `n` действий `0..n`; узел 0 — с подсказкой, узел 2 — с детьми.
fn nodes(n: u32) -> Radial<'static, u32> {
    let mut r = Radial::new();
    for i in 0..n {
        let mut node = Node::new(format!("Сота {i}"), i).id(("h", i));
        if i == 0 {
            node = node.hint("Подсказка соты");
        }
        if i == 2 {
            node = node
                .child(Child::new("Первый", 100).id("c1"))
                .child(Child::new("Второй", 101).id("c2"))
                .child(Child::new("Третий", 102).id("c3"));
        }
        r.push(node);
    }
    r
}

/// Настройки панели.
#[derive(Clone)]
struct Cfg {
    nodes: u32,
    slots: bool,
    labels: Labels,
    size: Size,
    rect: Rect,
    hub: Hub<'static>,
}

impl Default for Cfg {
    fn default() -> Self {
        Self {
            nodes: 5,
            slots: false,
            labels: Labels::Auto,
            size: Size::Fixed(480.0),
            rect: square(),
            hub: Hub::new(),
        }
    }
}

#[derive(Default)]
struct Seen {
    canvas_clicked: bool,
    events: Vec<RadialEvent<u32>>,
    class: Option<Class>,
    focused: bool,
}

struct Scene {
    rig: Rig,
    cfg: Cfg,
    state: RefCell<RadialState>,
    seen: RefCell<Seen>,
}

impl Scene {
    fn new(cfg: Cfg) -> Self {
        Self {
            rig: rig(),
            cfg,
            state: RefCell::default(),
            seen: RefCell::default(),
        }
    }

    fn draw(&self, ui: &mut Ui) {
        let canvas = ui.interact(ui.max_rect(), Id::unique("world"), Sense::click_and_drag());
        let r = nodes(self.cfg.nodes);
        let out = HexOrbit::new("hex")
            .style(style())
            .size(self.cfg.size)
            .labels(self.cfg.labels)
            .slots(self.cfg.slots)
            .animate(false)
            .hub(self.cfg.hub.clone())
            .show_in(ui, self.cfg.rect, &r, &mut self.state.borrow_mut());
        let mut s = self.seen.borrow_mut();
        s.canvas_clicked |= canvas.clicked();
        s.events.extend(out.events);
        s.class = Some(out.class);
        s.focused = out.focused;
    }

    fn frame(&self, events: Vec<egui::Event>) -> FrameOutput {
        self.rig.frame(events, |ui| self.draw(ui))
    }

    /// Клик в точке: наведение, клик, кадр после. События клика.
    fn click(&self, p: Pos2) -> Vec<RadialEvent<u32>> {
        self.frame(vec![egui::Event::PointerMoved(p)]);
        self.take();
        self.seen.borrow_mut().canvas_clicked = false;
        self.frame(ev::click(p, M));
        self.frame(vec![]);
        self.take()
    }

    fn take(&self) -> Vec<RadialEvent<u32>> {
        std::mem::take(&mut self.seen.borrow_mut().events)
    }
}

fn actions(events: &[RadialEvent<u32>]) -> Vec<u32> {
    events
        .iter()
        .filter_map(|e| match e {
            RadialEvent::Action(a) => Some(*a),
            _ => None,
        })
        .collect()
}

fn meshes(out: &FrameOutput) -> Vec<Mesh> {
    out.flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::Mesh(m) => Some((*m).clone()),
            _ => None,
        })
        .collect()
}

/// Прямоугольники галлей текста `text`.
fn text_rects(out: &FrameOutput, text: &str) -> Vec<Rect> {
    out.text_hits()
        .into_iter()
        .filter(|t| t.text == text)
        .map(|t| t.galley.rect.translate(t.pos.to_vec2()))
        .collect()
}

/// Ограничивающий прямоугольник карточки хаба (шестигранник 1,75·S).
fn hub_rect() -> Rect {
    let s = 1.75 * S;
    Rect::from_center_size(C, vec2(SQRT_3 * s, 2.0 * s))
}

#[test]
fn hexorbit_twelve_positions_and_dashed_free() {
    let s = Scene::new(Cfg::default());
    s.frame(vec![]);
    for pos in 0..5 {
        assert_eq!(
            actions(&s.click(cell(pos))),
            [pos as u32],
            "позиция {pos} — узел {pos}"
        );
    }
    // Позиция 7 свободна: без `slots` заглушка прозрачна для ввода.
    let evs = s.click(cell(7));
    assert!(evs.is_empty(), "{evs:?}");
    assert!(s.seen.borrow().canvas_clicked, "клик ушёл миру");
    // Заглушки нарисованы пунктиром у всех 7 свободных позиций: короткие
    // отрезки по контуру шестигранника 0,93·S.
    let out = s.frame(vec![egui::Event::PointerMoved(AWAY)]);
    let segs: Vec<[Pos2; 2]> = out
        .flat()
        .into_iter()
        .filter_map(|sh| match sh {
            Shape::LineSegment { points, .. } => Some(points),
            _ => None,
        })
        .collect();
    for pos in 5..12 {
        let c = cell(pos);
        let n = segs
            .iter()
            .filter(|p| p.iter().all(|q| (*q - c).length() <= S * DRAW + 0.01))
            .filter(|p| p.iter().all(|q| (*q - c).length() >= S * DRAW * 0.8))
            .count();
        assert!(n >= 12, "позиция {pos}: отрезков пунктира {n}");
    }
}

#[test]
fn hexorbit_slots_request_position() {
    let s = Scene::new(Cfg {
        slots: true,
        ..Cfg::default()
    });
    s.frame(vec![]);
    let evs = s.click(cell(7));
    assert_eq!(evs, [RadialEvent::SlotRequested(7)]);
    assert!(!s.seen.borrow().canvas_clicked, "мир клика не получил");
    // Наведение на слот: заливка внутри — `node_bg_hover × 0,5`, не акцент.
    let out = s.frame(vec![egui::Event::PointerMoved(cell(7))]);
    let want = style().node_bg_hover.gamma_multiply(0.5);
    let fills: Vec<Color32> = out.paths().into_iter().map(|p| p.fill).collect();
    assert!(
        fills.contains(&want),
        "заливка наведённого слота: {fills:?}"
    );
    assert!(!fills.contains(&style().accent));
}

#[test]
fn hexorbit_hub_card_shows_title_and_hint_of_hovered() {
    let s = Scene::new(Cfg::default());
    s.frame(vec![]);
    let out = s.frame(vec![egui::Event::PointerMoved(cell(0))]);
    let hub = hub_rect();
    let inside = |rs: Vec<Rect>| rs.into_iter().any(|r| hub.contains_rect(r));
    assert!(
        inside(text_rects(&out, "Сота 0")),
        "название наведённого — в карточке: {:?}",
        out.texts()
    );
    assert!(
        inside(text_rects(&out, "Подсказка соты")),
        "подсказка — в карточке: {:?}",
        out.texts()
    );
    // Строки состояния у `HexOrbit` нет: ниже кольца текстов нет.
    let bottom = cell(5).y + S;
    assert!(
        out.text_hits().iter().all(|t| t.pos.y < bottom),
        "строки состояния нет"
    );
    // Без наведения и выбора — в карточке приглашение, не название узла.
    let out = s.frame(vec![egui::Event::PointerMoved(AWAY)]);
    assert!(!inside(text_rects(&out, "Сота 0")));
    assert!(
        inside(text_rects(&out, "Выберите пункт")),
        "{:?}",
        out.texts()
    );
    // Свёрнутая: только хаб (значок `Hub`), сот нет.
    let s = Scene::new(Cfg {
        hub: Hub::new().glyph(Glyph::new("H")),
        ..Cfg::default()
    });
    s.state.borrow_mut().collapsed = true;
    let out = s.frame(vec![]);
    let out2 = s.frame(vec![egui::Event::PointerMoved(cell(0))]);
    for o in [&out, &out2] {
        assert!(o.has_text("H"), "значок хаба: {:?}", o.texts());
        assert!(
            !o.texts().iter().any(|t| t.starts_with("Сота")),
            "сот нет: {:?}",
            o.texts()
        );
    }
    assert!(s.click(cell(0)).is_empty(), "свёрнутая — клетки не цели");
}

#[test]
fn hexorbit_pages_put_nav_on_last_position() {
    let s = Scene::new(Cfg {
        nodes: 15,
        ..Cfg::default()
    });
    s.frame(vec![]);
    let out = s.frame(vec![egui::Event::PointerMoved(cell(11))]);
    let hub = hub_rect();
    assert!(
        text_rects(&out, "Ещё")
            .into_iter()
            .any(|r| hub.contains_rect(r)),
        "карточка называет циклический узел: {:?}",
        out.texts()
    );
    assert_eq!(actions(&s.click(cell(10))), [10]);
    let evs = s.click(cell(11));
    assert!(evs.contains(&RadialEvent::PageChanged(1)), "{evs:?}");
}

#[test]
fn hexorbit_chips_on_radius_194_stay_inside() {
    // Узел 2 (позиция 2, справа сверху) — с детьми.
    let s = Scene::new(Cfg::default());
    s.frame(vec![]);
    let evs = s.click(cell(2));
    assert!(
        evs.iter().any(|e| matches!(e, RadialEvent::Opened(_))),
        "{evs:?}"
    );
    let out = s.frame(vec![egui::Event::PointerMoved(AWAY)]);
    let chips: Vec<Rect> = out
        .rects()
        .into_iter()
        .filter(|r| r.rect.height() <= 26.5 && r.rect.width() > 40.0 && r.fill.a() > 0)
        .map(|r| r.rect)
        .collect();
    assert_eq!(chips.len(), 3, "{chips:?}");
    for r in &chips {
        let d = (r.center() - C).length();
        assert!((d - 194.0).abs() <= 1.0, "чип {r:?}: радиус {d}");
        assert!(square().contains_rect(*r), "чип {r:?} в квадрате");
    }
    for name in ["Первый", "Второй", "Третий"] {
        assert!(out.has_text(name), "{name}");
    }
}

#[test]
fn hexorbit_hit_is_full_tile_drawn_is_93_percent() {
    let s = Scene::new(Cfg::default());
    s.frame(vec![]);
    // Точка на линии центров позиций 0 и 1, в 28,5 pt от центра 0: внутри
    // клетки 0 (апофема √3/2·S ≈ 29,4), вне нарисованной соты (≈ 27,4).
    let (a, b) = (cell(0), cell(1));
    let p = a + (b - a).normalized() * 28.5;
    assert!((p - a).length() > SQRT_3 * 0.5 * S * DRAW);
    assert_eq!(actions(&s.click(p)), [0], "зазор — действие клетки");
    assert!(!s.seen.borrow().canvas_clicked);
}

#[test]
fn hexorbit_class_degrades() {
    // `Size::Fit`: прямоугольник 300 → Compact: подписи только `Auto`.
    let rect = |d: f32| Rect::from_center_size(C, Vec2::splat(d));
    let fit = Size::Fit {
        min: 160.0,
        max: 640.0,
    };
    let s = Scene::new(Cfg {
        size: fit,
        rect: rect(300.0),
        labels: Labels::Always,
        ..Cfg::default()
    });
    s.frame(vec![]);
    let out2 = s.frame(vec![egui::Event::PointerMoved(AWAY)]);
    assert_eq!(s.seen.borrow().class, Some(Class::Compact));
    assert!(
        !out2.texts().iter().any(|t| t == "Сота 1"),
        "Compact: Always → Auto, в покое подписей нет: {:?}",
        out2.texts()
    );
    // Та же панель при 480 с `Always` подписывает все соты.
    let full = Scene::new(Cfg {
        labels: Labels::Always,
        ..Cfg::default()
    });
    let out = full.frame(vec![egui::Event::PointerMoved(AWAY)]);
    for i in 0..5 {
        assert!(out.has_text(&format!("Сота {i}")), "{:?}", out.texts());
    }

    // 200 → Tiny: дети раскрытого узла — списком у узла.
    let s = Scene::new(Cfg {
        size: fit,
        rect: rect(200.0),
        ..Cfg::default()
    });
    s.frame(vec![]);
    assert_eq!(s.seen.borrow().class, Some(Class::Tiny));
    let k = 200.0 / 480.0;
    let side = (S * k).max(28.0 / SQRT_3);
    let evs = s.click(cell_at(C, 2, side));
    assert!(
        evs.iter().any(|e| matches!(e, RadialEvent::Opened(_))),
        "{evs:?}"
    );
    let out = s.frame(vec![]);
    for name in ["Первый", "Второй", "Третий"] {
        assert!(out.has_text(name), "список: {name} в {:?}", out.texts());
    }

    // 120 → Hub: только хаб, нажатие — `HubClicked`.
    let s = Scene::new(Cfg {
        size: fit,
        rect: rect(120.0),
        hub: Hub::new().glyph(Glyph::new("H")),
        ..Cfg::default()
    });
    let out = s.frame(vec![]);
    assert_eq!(s.seen.borrow().class, Some(Class::Hub));
    assert!(out.has_text("H"));
    assert!(!out.texts().iter().any(|t| t.starts_with("Сота")));
    assert_eq!(s.click(C), [RadialEvent::HubClicked]);
}

#[test]
fn hexorbit_focus_outline_inside_and_no_accent_fill() {
    let s = Scene::new(Cfg::default());
    let st = style();
    s.frame(vec![]);
    // Tab, Tab — холст мира, затем хаб; → → — roving на позицию 1; указатель
    // над позицией 0.
    for k in [
        egui::Key::Tab,
        egui::Key::Tab,
        egui::Key::ArrowRight,
        egui::Key::ArrowRight,
    ] {
        s.frame(ev::key(k, M));
        s.frame(vec![]);
    }
    assert!(s.seen.borrow().focused, "панель в фокусе");
    let out = s.frame(vec![egui::Event::PointerMoved(cell(0))]);
    assert!(s.seen.borrow().focused, "панель в фокусе после наведения");
    let ms = meshes(&out);
    assert!(!ms.is_empty(), "соты — меш");
    let verts: Vec<_> = ms.iter().flat_map(|m| m.vertices.iter().copied()).collect();
    assert!(
        verts.iter().all(|v| v.color != st.accent),
        "акцентных заливок и контуров нет (выбора и фильтра нет)"
    );
    assert!(
        verts.iter().any(|v| v.color == st.node_bg_hover),
        "наведённая сота — node_bg_hover"
    );
    assert!(
        verts.iter().any(|v| v.color == st.node_bg),
        "остальные — node_bg"
    );
    // Контур фокуса — у позиции 1, целиком внутри нарисованной соты.
    let ring: Vec<Pos2> = verts
        .iter()
        .filter(|v| v.color == FOCUS_RING)
        .map(|v| v.pos)
        .collect();
    assert!(!ring.is_empty(), "контур фокуса есть");
    let c1 = cell(1);
    for p in &ring {
        let d = (*p - c1).length();
        assert!(d <= S * DRAW + 1e-3, "вершина контура {p:?} вне соты: {d}");
    }
    // Ни одна вершина меша сот не выходит за свою нарисованную соту.
    for v in &verts {
        let near = (0..12)
            .map(|i| (v.pos - cell(i)).length())
            .fold(f32::INFINITY, f32::min);
        let hub = (v.pos - C).length();
        assert!(
            near <= S * DRAW + 1e-3 || hub <= 1.75 * S * DRAW + 1e-3,
            "вершина {:?} за границей соты ({near})",
            v.pos
        );
    }
}

// ---------------------------------------------------------------------------
// Выделения: счётный аллокатор только на потоке теста, пока включён флаг
// (как в `tests/stress.rs`, `tests/budget.rs`).

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static CALLS: Cell<u64> = const { Cell::new(0) };
}

struct Counter;

#[global_allocator]
static GLOBAL: Counter = Counter;

fn note_alloc() {
    let _ = ON.try_with(|on| {
        if on.get() {
            let _ = CALLS.try_with(|c| c.set(c.get() + 1));
        }
    });
}

// SAFETY: аргументы, владение и выравнивание без изменений передаются
// System; счётчики — `const`-локальные потока, сами память не выделяют.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_alloc();
        // SAFETY: `layout` от вызывающего, контракт тот же.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` выделен System с `layout`.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note_alloc();
        // SAFETY: `ptr`/`layout` — от System, `new_size` — по контракту.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

/// Медиана выделений за кадр, пока у `n` сот прогресс меняется каждые 10
/// кадров (развёртки идут у всех сразу, каждая по своему Δ).
fn live_allocs(n: u32) -> u64 {
    let rig = Rig::new([1000.0, 640.0]).dt(1.0 / 60.0).warmed_up();
    let mut state = RadialState::default();
    let mut counts = Vec::with_capacity(200);
    for f in 0..240u32 {
        let v = ((f / 10) % 7) as f32 / 7.0;
        CALLS.with(|c| c.set(0));
        ON.with(|on| on.set(true));
        let _ = rig.frame(vec![], |ui| {
            let mut r = Radial::with_capacity(12);
            for i in 0..n {
                let p = (v + i as f32 * 0.13).fract();
                r.push(
                    Node::new("Сота", i)
                        .id(("p", i))
                        .glyph(Glyph::new("x"))
                        .progress(p),
                );
            }
            let _ = HexOrbit::new("alloc")
                .style(style())
                .size(Size::Fixed(480.0))
                .labels(Labels::None)
                .show_in(ui, square(), &r, &mut state);
        });
        ON.with(|on| on.set(false));
        if f >= 40 {
            counts.push(CALLS.with(Cell::get));
        }
    }
    counts.sort_unstable();
    counts[counts.len() / 2]
}

/// Прогресс по контуру: выделения кадра не растут с числом сот, у которых
/// одновременно идёт развёртка (общий меш, путь тесселятора, запись живых
/// значений — без выделений на узел).
#[test]
fn hexorbit_progress_allocs_do_not_scale_with_cells() {
    let small = live_allocs(2);
    let big = live_allocs(11);
    println!("выделений за кадр: 2 соты — {small}, 11 сот — {big}");
    assert!(
        big <= small + 4,
        "выделения растут с сотами: 2 → {small}, 11 → {big}"
    );
}

/// Развёртка прогресса по контуру просит кадры, только пока идёт: смена
/// данных — кадры, после конца — простой; длительность растёт с |Δ|.
#[test]
fn hexorbit_progress_sweep_idles_and_scales_with_delta() {
    let run = |from: f32, to: f32| -> usize {
        let rig = Rig::new([1000.0, 640.0]).dt(1.0 / 60.0).warmed_up();
        let mut state = RadialState::default();
        let value = Cell::new(from);
        let mut frame = || {
            rig.frame(vec![], |ui| {
                let r = Radial::new().node(
                    Node::new("Сота", 0u32)
                        .id("p")
                        .glyph(Glyph::new("x"))
                        .progress(value.get()),
                );
                let _ = HexOrbit::new("sweep")
                    .style(style())
                    .size(Size::Fixed(480.0))
                    .show_in(ui, square(), &r, &mut state);
            })
        };
        for _ in 0..120 {
            if frame().repaint_delay() == Duration::MAX {
                break;
            }
        }
        assert_eq!(frame().repaint_delay(), Duration::MAX, "покой до смены");
        value.set(to);
        (0..200usize)
            .find(|_| frame().repaint_delay() == Duration::MAX)
            .unwrap_or_else(|| panic!("развёртка {from} → {to} не кончилась"))
    };
    let small = run(0.30, 0.35);
    let big = run(0.0, 0.70);
    let back = run(0.70, 0.0);
    // Закон: |Δ| · 1,2 с, не короче 0,12 с: 0,05 → ~7 кадров, 0,7 → ~50.
    assert!((5..=12).contains(&small), "малый шаг: {small} кадров");
    assert!((45..=56).contains(&big), "большой скачок: {big} кадров");
    assert!(back.abs_diff(big) <= 2, "откат — так же: {back} vs {big}");
}
