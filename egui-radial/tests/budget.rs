//! Бюджет кадра и выделений (план, Task 18; спека §10 «производительность»).
//!
//! Все тесты — `#[ignore]`: цифры имеют смысл только в release и на
//! свободной машине. Запуск:
//!
//! ```text
//! cargo test --release -p egui-radial --test budget -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Что меряется (таблицы печатаются в stdout, методика — `docs/RADIAL-PERF.md`):
//! - **модель** — сборка `Radial` из 8/32/64/128 узлов на буфере прошлого
//!   кадра (`with_buffer`), с явными id и без них: время и выделения;
//! - **панель** — время вызова `Orbit::show_in` (движок, ввод, рисование до
//!   фигур egui) и выделения внутри него по сценариям: покой при
//!   перерисовке хостом, наведение по узлам, раскрытие/сворачивание,
//!   набор фильтра, удержание, чипы, HUD над холстом; узлы все на кольце
//!   (`capacity = n`, худший случай рисования) и страницами по 8;
//! - **кадр целиком** — `ctx.run_ui` + `ctx.tessellate` с панелью минус тот
//!   же кадр без неё (цена панели в кадре egui);
//! - **утечки** — ускоренные циклы открытия/закрытия/фильтра/страниц: живые
//!   байты по четвертям прогона;
//! - **соты** (этап 2) — `hex_frame_budget`: `HexField` 7/19/37 узлов (покой,
//!   лупа, тяга, фильтр со сдвигом) и `HexOrbit` (покой, наведение, раскрытие):
//!   вызов панели и кадр egui целиком; выделения панели — не растут с сотами.
//! - **веер** (этап 3) — `fan_frame_budget`: `Fan` 3/5/7 ячеек с 1/3/5 детьми
//!   (покой, наведение, ряд детей, плашки, плашки при неподвижном указателе,
//!   тяга хаба в HUD): вызов панели и кадр egui целиком;
//!   `fan_allocations_do_not_scale` — выделения не растут с ячейками и детьми.
//! - **колесо** (этап 4) — `wheel_frame_budget`: `Wheel` с восемью секторами
//!   (покой, наведение по секторам, семь плиток, выноски, жест в ходу с
//!   зажатой кнопкой): вызов панели и кадр egui целиком;
//!   `wheel_allocations_do_not_scale` — выделения не растут с плитками (1/4/7).
//!   `RADIAL_BENCH_NO_PLATE=1` — колесо без подложки (сравнение «с / без»
//!   поочерёдными прогонами, `docs/RADIAL-PERF.md` §14).
//!
//! Выделения считает глобальный аллокатор только на потоке теста, пока
//! включён флаг (потоки каркаса libtest не мешают).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use egui::{Event, Modifiers, Pos2, Rect, Sense, Ui, vec2};
use egui_radial::{
    Badge, Child, ChildrenStyle, Fan, FanChildren, Glyph, HexField, HexOrbit, Host, Hub, Labels,
    Node, Orbit, Radial, RadialBuffer, RadialState, RadialStyle, Size, Wheel,
};
use egui_test_rig::{Rig, ev};

// ---------------------------------------------------------------------------
// Счётный аллокатор

thread_local! {
    /// Счёт включён на этом потоке.
    static ON: Cell<bool> = const { Cell::new(false) };
    /// Выделения (alloc + realloc) на этом потоке, пока счёт включён.
    static CALLS: Cell<u64> = const { Cell::new(0) };
}

/// Живые байты процесса (все потоки).
static LIVE: AtomicI64 = AtomicI64::new(0);

struct Counter;

#[global_allocator]
static GLOBAL: Counter = Counter;

fn note_alloc() {
    // `try_with`: при разрушении потока локальные уже недоступны.
    let _ = ON.try_with(|on| {
        if on.get() {
            let _ = CALLS.try_with(|c| c.set(c.get() + 1));
        }
    });
}

// SAFETY: аргументы, владение и выравнивание без изменений передаются
// System; счётчики — атомик и `const`-локальные потока, сами память не
// выделяют.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_alloc();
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
        note_alloc();
        // SAFETY: `ptr`/`layout` — от System через этот аллокатор, `new_size`
        // проверен вызывающим по контракту `GlobalAlloc::realloc`.
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            LIVE.fetch_add(new_size as i64 - layout.size() as i64, Relaxed);
        }
        p
    }
}

/// Время и число выделений внутри `f` (на этом потоке).
fn measure<R>(f: impl FnOnce() -> R) -> (R, Duration, u64) {
    CALLS.with(|c| c.set(0));
    ON.with(|on| on.set(true));
    let t0 = Instant::now();
    let r = f();
    let dt = t0.elapsed();
    ON.with(|on| on.set(false));
    (r, dt, CALLS.with(Cell::get))
}

// ---------------------------------------------------------------------------
// Статистика

#[derive(Default)]
struct Stats {
    us: Vec<f64>,
    allocs: Vec<u64>,
}

impl Stats {
    fn push(&mut self, dt: Duration, allocs: u64) {
        self.us.push(dt.as_secs_f64() * 1e6);
        self.allocs.push(allocs);
    }
    fn pct(v: &[f64], p: f64) -> f64 {
        let mut s = v.to_vec();
        s.sort_by(f64::total_cmp);
        if s.is_empty() {
            return 0.0;
        }
        let i = ((s.len() - 1) as f64 * p).round() as usize;
        s[i]
    }
    fn p50(&self) -> f64 {
        Self::pct(&self.us, 0.5)
    }
    fn p95(&self) -> f64 {
        Self::pct(&self.us, 0.95)
    }
    fn p99(&self) -> f64 {
        Self::pct(&self.us, 0.99)
    }
    /// Кадров не меньше двух медиан (подвисания).
    fn spikes(&self) -> usize {
        let m = self.p50();
        self.us.iter().filter(|&&u| u >= 2.0 * m).count()
    }
    fn allocs_median(&self) -> u64 {
        let mut s = self.allocs.clone();
        s.sort_unstable();
        s.get(s.len() / 2).copied().unwrap_or(0)
    }
    fn allocs_max(&self) -> u64 {
        self.allocs.iter().copied().max().unwrap_or(0)
    }
    fn row(&self, name: &str) {
        println!(
            "| {name:<34} | {:>8.1} | {:>8.1} | {:>8.1} | {:>4} | {:>6} | {:>6} |",
            self.p50(),
            self.p95(),
            self.p99(),
            self.spikes(),
            self.allocs_median(),
            self.allocs_max(),
        );
    }
}

fn header(title: &str) {
    println!("\n### {title}\n");
    println!(
        "| {:<34} | {:>8} | {:>8} | {:>8} | {:>4} | {:>6} | {:>6} |",
        "сценарий", "p50 мкс", "p95 мкс", "p99 мкс", "≥2×", "выд.50", "выд.max"
    );
    println!(
        "|{:-<36}|{:->10}|{:->10}|{:->10}|{:->6}|{:->8}|{:->8}|",
        "", "", "", "", "", "", ""
    );
}

// ---------------------------------------------------------------------------
// Данные

const M: Modifiers = Modifiers::NONE;
const SIZES: [usize; 4] = [8, 32, 64, 128];
/// Площадь панели: квадрат 480 с центром `C` (масштаб 1).
const C: Pos2 = Pos2::new(300.0, 300.0);
const D: f32 = 480.0;
/// Кадров замера на сценарий (после разогрева).
const FRAMES: usize = 600;
const WARMUP: usize = 120;

#[derive(Clone, Copy, Debug)]
struct Act(#[allow(dead_code, reason = "действие приложения, бенчу не нужно")] usize);

/// Подписи узлов (владеет приложение; модель их занимает).
fn labels(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("Узел {i}")).collect()
}

/// Кадр приложения: `n` узлов разных видов, бейджи, прогресс, значки; у
/// каждого четвёртого два ребёнка (`INLINE_CHILDREN`, без выделения).
/// `ids` — явные id у всех (иначе авто-id по подписям).
fn build<'a>(mut r: Radial<'a, Act>, names: &'a [String], v: f32, ids: bool) -> Radial<'a, Act> {
    for (i, name) in names.iter().enumerate() {
        let mut n = match i % 4 {
            0 => Node::new(name.as_str(), Act(i)).progress(v),
            1 => Node::toggle(name.as_str(), i % 2 == 0),
            2 => Node::stepper(name.as_str(), v, 0.0..=1.0, 0.05),
            _ => Node::gauge(name.as_str(), v),
        }
        .glyph(Glyph::new("\u{2605}"))
        .hint("подсказка")
        .badge(Badge::count(i as u32 % 120));
        if ids {
            n = n.id(("n", i));
        }
        if i % 4 == 0 {
            n = n
                .child(Child::new("Пункт", Act(1000 + i)))
                .child(Child::gauge("Уровень", v));
        }
        r.push(n);
    }
    r
}

/// Точка на кольце узлов под углом `deg` (−90 — верх).
fn ring_point(deg: f32) -> Pos2 {
    let r = RadialStyle::from_visuals(&egui::Visuals::dark()).ring_radius;
    let a = deg.to_radians();
    C + r * vec2(a.cos(), a.sin())
}

// ---------------------------------------------------------------------------
// Модель

#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn model_build_budget() {
    header("Модель: сборка Radial на буфере прошлого кадра");
    for ids in [true, false] {
        for &n in &SIZES {
            let names = labels(n);
            let mut buf: RadialBuffer<Act> = build(Radial::new(), &names, 0.5, ids).into_buffer();
            let mut st = Stats::default();
            for f in 0..(WARMUP + FRAMES * 4) {
                let v = (f % 100) as f32 * 0.01;
                let (b, dt, a) = measure(|| {
                    let r = build(Radial::with_buffer(buf), &names, v, ids);
                    assert_eq!(r.len(), n);
                    r.into_buffer()
                });
                buf = b;
                if f >= WARMUP {
                    st.push(dt, a);
                }
            }
            let name = format!("{n} узлов, {}", if ids { "явные id" } else { "авто-id" });
            st.row(&name);
            if !cfg!(debug_assertions) && n == 64 {
                assert!(st.p50() <= 300.0, "модель 64: {} мкс", st.p50());
            }
            assert_eq!(st.allocs_max(), 0, "модель {n}: выделения на буфере");
        }
    }
}

// ---------------------------------------------------------------------------
// Панель

/// Сценарий кадра панели.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Scenario {
    /// Раскрыта, ничего не меняется, хост перерисовывает каждый кадр.
    Steady,
    /// Указатель обходит кольцо (наведение меняется).
    Hover,
    /// Клик по хабу каждые 70 кадров (раскрытие/сворачивание с анимацией).
    Expand,
    /// Строка фильтра меняется каждые 3 кадра.
    Filter,
    /// Чипы узла открываются и закрываются каждые 40 кадров.
    Chips,
    /// Удержание узла идёт (кнопка зажата).
    Hold,
    /// Живые значения меняются каждый кадр (прогресс, бейджи).
    Live,
}

impl Scenario {
    fn name(self) -> &'static str {
        match self {
            Self::Steady => "покой (хост рисует)",
            Self::Hover => "наведение по кольцу",
            Self::Expand => "раскрытие/сворачивание",
            Self::Filter => "набор фильтра",
            Self::Chips => "чипы открыть/закрыть",
            Self::Hold => "удержание идёт",
            Self::Live => "живые значения",
        }
    }
}

const FILTERS: [&str; 6] = ["", "у", "уз", "узе", "узел 1", "узел 12"];

/// Прогнать сценарий: `n` узлов, `cap` мест, подписи `labels`. Возвращает
/// статистику вызова `show_in`.
fn run_panel(sc: Scenario, n: usize, cap: usize, labels_mode: Labels) -> Stats {
    let rig = Rig::new([1000.0, 640.0]).dt(1.0 / 60.0).warmed_up();
    let names = labels(n);
    let state = RefCell::new(RadialState::default());
    state
        .borrow_mut()
        .select(egui_radial::RadialId::new(("n", 0usize)));
    let buf: RefCell<Option<RadialBuffer<Act>>> = RefCell::new(Some(RadialBuffer::default()));
    let filter: RefCell<&str> = RefCell::new("");
    let value = Cell::new(0.5f32);
    let st = RefCell::new(Stats::default());
    let recording = Cell::new(false);
    let hold_node = Node::new("Огонь", Act(9999))
        .id("hold")
        .hold_to_confirm(Duration::from_secs(36_000));
    let rect = Rect::from_center_size(C, vec2(D, D));

    let frame = |rig: &Rig, events: Vec<Event>| {
        rig.frame(events, |ui: &mut Ui| {
            // Холст мира под панелью (как у приложения).
            let _ = ui.interact(
                ui.max_rect(),
                ui.scope_id().with("world"),
                Sense::click_and_drag(),
            );
            let b = buf.borrow_mut().take().unwrap_or_default();
            let mut r = Radial::with_buffer(b);
            if sc == Scenario::Hold {
                // Узел удержания — первым (верх кольца на любой странице 0).
                r.push(hold_node.clone());
            }
            let r = build(r, &names, value.get(), true);
            let q = *filter.borrow();
            let mut s = state.borrow_mut();
            let (_, dt, a) = measure(|| {
                Orbit::new("bench")
                    .size(Size::Fixed(D))
                    .capacity(cap)
                    .labels(labels_mode)
                    .filter(q)
                    .show_in(ui, rect, &r, &mut s)
            });
            if recording.get() {
                st.borrow_mut().push(dt, a);
            }
            *buf.borrow_mut() = Some(r.into_buffer());
        });
    };

    let total = WARMUP + FRAMES;
    for f in 0..total {
        recording.set(f >= WARMUP);
        let mut events = Vec::new();
        match sc {
            Scenario::Steady => {}
            Scenario::Hover => {
                let deg = -90.0 + (f as f32 * 7.0) % 360.0;
                events.push(Event::PointerMoved(ring_point(deg)));
            }
            Scenario::Expand => {
                if f % 70 == 0 {
                    events.extend(ev::click(C, M));
                }
            }
            Scenario::Filter => {
                if f % 3 == 0 {
                    *filter.borrow_mut() = FILTERS[(f / 3) % FILTERS.len()];
                }
            }
            Scenario::Chips => {
                if f % 40 == 0 {
                    let mut s = state.borrow_mut();
                    let open = s
                        .open_id()
                        .is_none()
                        .then(|| egui_radial::RadialId::new(("n", 0usize)));
                    s.set_open(open);
                }
            }
            Scenario::Hold => {
                // Нажать на узел удержания (верх кольца) и держать.
                if f == 0 {
                    let p = ring_point(-90.0);
                    events.push(Event::PointerMoved(p));
                    events.push(ev::pointer_button(p, egui::PointerButton::Primary, true, M));
                }
            }
            Scenario::Live => {
                value.set((f % 100) as f32 * 0.01);
            }
        }
        frame(&rig, events);
    }
    st.into_inner()
}

#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn panel_frame_budget() {
    let scenarios = [
        Scenario::Steady,
        Scenario::Hover,
        Scenario::Expand,
        Scenario::Filter,
        Scenario::Chips,
        Scenario::Hold,
        Scenario::Live,
    ];
    for (title, all_on_ring) in [
        (
            "Панель show_in: capacity = n + 1 (раскладка зажимает до вместимости кольца)",
            true,
        ),
        ("Панель show_in: страницы по 8", false),
    ] {
        header(title);
        for &n in &SIZES {
            let cap = if all_on_ring { n + 1 } else { 8 };
            for sc in scenarios {
                let s = run_panel(sc, n, cap, Labels::Auto);
                s.row(&format!("{n:>3}: {}", sc.name()));
                if !cfg!(debug_assertions) && n == 64 {
                    assert!(s.p50() <= 1000.0, "{n} {sc:?}: p50 {} мкс", s.p50());
                }
            }
        }
    }
    header("Панель show_in: Labels::Always, страницы по 8");
    for &n in &SIZES {
        for sc in [Scenario::Steady, Scenario::Hover, Scenario::Expand] {
            run_panel(sc, n, 8, Labels::Always).row(&format!("{n:>3}: {}", sc.name()));
        }
    }
}

/// Выделения в покое не растут с числом узлов модели (0 на узел): видимых
/// мест одинаково (страница 8), узлов в модели 8 и 128.
#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn steady_allocations_do_not_scale_with_nodes() {
    let small = run_panel(Scenario::Steady, 8, 8, Labels::Always).allocs_median();
    let big = run_panel(Scenario::Steady, 128, 8, Labels::Always).allocs_median();
    println!("выделений в покое: 8 узлов — {small}, 128 узлов — {big}");
    assert!(
        big <= small + 8,
        "выделения растут с узлами: 8 → {small}, 128 → {big}"
    );
    // То же у сотового поля: 7, 19 и 37 узлов на 37 клетках.
    let field: Vec<u64> = [7usize, 19, 37]
        .iter()
        .map(|&n| run_hex(true, HexSc::Rest, n, false).allocs_median())
        .collect();
    println!("выделений в покое HexField: 7 / 19 / 37 узлов — {field:?}");
    assert!(
        field[2] <= field[0] + 8,
        "выделения HexField растут с сотами: {field:?}"
    );
    // Веер: 3, 5 и 7 ячеек (покой) и 1 против 6 детей (плашки раскрыты).
    let fan: Vec<u64> = [3usize, 5, 7]
        .iter()
        .map(|&n| run_fan(FanSc::Rest, n, 1, false).allocs_median())
        .collect();
    let kids: Vec<u64> = [1usize, 6]
        .iter()
        .map(|&k| run_fan(FanSc::Plates, 7, k, false).allocs_median())
        .collect();
    println!("выделений Fan: ячеек 3 / 5 / 7 — {fan:?}, детей 1 / 6 — {kids:?}");
    assert!(
        fan[2] <= fan[0] + 4 && kids[1] <= kids[0] + 4,
        "выделения Fan растут: ячейки {fan:?}, дети {kids:?}"
    );
    // Колесо: 1, 4 и 7 детей узла 5 (плитки), покой хоста, плитки и жест.
    for sc in [WheelSc::Rest, WheelSc::Tiles, WheelSc::Gesture] {
        let tiles: Vec<u64> = [1usize, 4, 7]
            .iter()
            .map(|&k| run_wheel(sc, ChildrenStyle::Tiles, k, false).allocs_median())
            .collect();
        println!("выделений Wheel {sc:?}: плиток 1 / 4 / 7 — {tiles:?}");
        assert!(
            tiles[2] <= tiles[0] + 4,
            "выделения Wheel {sc:?} растут с плитками: {tiles:?}"
        );
    }
}

/// B4: дуги (кольца прогресса узлов и хаба) после прогрева не выделяют: у
/// панели с 1, 8 и 64 дугами (все узлы с прогрессом, все на кольце — диаметр
/// 2400) выделений в покое и при живых значениях столько же, сколько у
/// одной дуги.
#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn arcs_allocate_nothing_after_warmup() {
    let run = |n: usize, live: bool| {
        let rig = Rig::new([2600.0, 2600.0]).dt(1.0 / 60.0).warmed_up();
        let names = labels(n);
        let mut state = RadialState::default();
        let mut buf = Some(RadialBuffer::<Act>::default());
        let mut st = Stats::default();
        let d = 2400.0;
        let rect = Rect::from_center_size(Pos2::new(1300.0, 1300.0), vec2(d, d));
        for f in 0..(WARMUP + FRAMES) {
            let v = if live {
                0.2 + (f % 50) as f32 * 0.01
            } else {
                0.5
            };
            let _ = rig.frame(vec![], |ui: &mut Ui| {
                let mut r = Radial::with_buffer(buf.take().unwrap_or_default());
                for (i, name) in names.iter().enumerate() {
                    r.push(Node::new(name.as_str(), Act(i)).id(("a", i)).progress(v));
                }
                let hub = Hub::new().progress(v);
                let (_, dt, a) = measure(|| {
                    Orbit::new("arcs")
                        .size(Size::Fixed(d))
                        .capacity(n)
                        .labels(Labels::None)
                        .hub(hub)
                        .show_in(ui, rect, &r, &mut state)
                });
                if f >= WARMUP {
                    st.push(dt, a);
                }
                buf = Some(r.into_buffer());
            });
        }
        st.allocs_median()
    };
    for live in [false, true] {
        let counts: Vec<u64> = [1usize, 8, 64].iter().map(|&n| run(n, live)).collect();
        println!(
            "выделений за кадр с дугами 1 / 8 / 64 ({}): {counts:?}",
            if live {
                "живые значения"
            } else {
                "покой"
            }
        );
        assert_eq!(counts[0], counts[2], "дуги выделяют: {counts:?}");
    }
}

// ---------------------------------------------------------------------------
// Кадр целиком

#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn full_frame_budget() {
    header("Кадр egui целиком (run_ui + tessellate), с панелью и без");
    for &n in &[8usize, 64, 128] {
        for with_panel in [false, true] {
            for anim in [false, true] {
                if !with_panel && anim {
                    continue;
                }
                let rig = Rig::new([1000.0, 640.0]).dt(1.0 / 60.0).warmed_up();
                let names = labels(n);
                let mut state = RadialState::default();
                let mut buf = Some(RadialBuffer::<Act>::default());
                let mut st = Stats::default();
                let rect = Rect::from_center_size(C, vec2(D, D));
                for f in 0..(WARMUP + FRAMES) {
                    let mut events = Vec::new();
                    if anim && f % 70 == 0 {
                        events.extend(ev::click(C, M));
                    }
                    let input = rig.input_at(Some(f as f64 / 60.0), events);
                    let (_, dt, a) = measure(|| {
                        let out = rig.ctx().run_ui(input, |ui| {
                            let _ = ui.interact(
                                ui.max_rect(),
                                ui.scope_id().with("world"),
                                Sense::click_and_drag(),
                            );
                            if with_panel {
                                let b = buf.take().unwrap_or_default();
                                let r = build(Radial::with_buffer(b), &names, 0.5, true);
                                let _ = Orbit::new("bench")
                                    .size(Size::Fixed(D))
                                    .capacity(n + 1)
                                    .show_in(ui, rect, &r, &mut state);
                                buf = Some(r.into_buffer());
                            }
                        });
                        let ppp = out.pixels_per_point;
                        rig.ctx().tessellate(out.shapes, ppp)
                    });
                    if f >= WARMUP {
                        st.push(dt, a);
                    }
                }
                let name = match (with_panel, anim) {
                    (false, _) => format!("{n:>3}: без панели"),
                    (true, false) => format!("{n:>3}: панель, покой"),
                    (true, true) => format!("{n:>3}: панель, анимация"),
                };
                st.row(&name);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Утечки

#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn open_close_filter_cycles_do_not_leak() {
    // Ускоренные «10 минут»: 36 000 кадров (10 мин при 60 Гц) циклов
    // раскрытия, чипов, фильтра и страниц.
    let frames: usize = std::env::var("RADIAL_BUDGET_LEAK_FRAMES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(36_000);
    let rig = Rig::new([1000.0, 640.0]).dt(1.0 / 60.0).warmed_up();
    let names = labels(64);
    let mut state = RadialState::default();
    let mut buf = Some(RadialBuffer::<Act>::default());
    let rect = Rect::from_center_size(C, vec2(D, D));
    let mut quarters = [0i64; 4];
    let mut counts = [0i64; 4];
    for f in 0..frames {
        let mut events = Vec::new();
        match f % 240 {
            0 | 120 => events.extend(ev::click(C, M)),
            40 => state.set_open(Some(egui_radial::RadialId::new(("n", 0usize)))),
            80 => state.set_open(None),
            160 => state.set_page(1),
            200 => state.set_page(0),
            _ => {}
        }
        events.push(Event::PointerMoved(ring_point(f as f32 * 3.0)));
        let q = FILTERS[(f / 5) % FILTERS.len()];
        rig.frame(events, |ui| {
            let b = buf.take().unwrap_or_default();
            let r = build(
                Radial::with_buffer(b),
                &names,
                (f % 100) as f32 * 0.01,
                true,
            );
            let _ = Orbit::new("bench")
                .size(Size::Fixed(D))
                .filter(q)
                .show_in(ui, rect, &r, &mut state);
            buf = Some(r.into_buffer());
        });
        let qi = f * 4 / frames;
        quarters[qi] += LIVE.load(Relaxed);
        counts[qi] += 1;
    }
    let avg: Vec<i64> = quarters
        .iter()
        .zip(&counts)
        .map(|(s, c)| s / (*c).max(1))
        .collect();
    println!(
        "живые байты по четвертям ({frames} кадров): {:?} КБ",
        avg.iter().map(|b| b / 1024).collect::<Vec<_>>()
    );
    assert!(
        avg[3] <= avg[1] + 256 * 1024,
        "рост живых байт: {} → {} КБ",
        avg[1] / 1024,
        avg[3] / 1024
    );
}

// ---------------------------------------------------------------------------
// Список детей класса `Tiny` (Task 21 B)

/// Кадр `show_in` класса `Tiny` (док-полоса 170 pt) с открытым списком
/// `children` детей: покой, наведение по строкам, прокрутка колесом. Кадр
/// целиком (`run_ui` + `tessellate`) — отдельной строкой.
fn run_tiny(children: usize, scenario: &str) -> Stats {
    let rig = Rig::new([1000.0, 640.0]).dt(1.0 / 60.0).warmed_up();
    let names = labels(children);
    let mut state = RadialState::default();
    state.set_open(Some(egui_radial::RadialId::new("list")));
    let mut st = Stats::default();
    let dock = Rect::from_min_size(Pos2::ZERO, vec2(170.0, 640.0));
    for f in 0..(WARMUP + FRAMES) {
        let mut events = Vec::new();
        match scenario {
            "hover" => {
                let y = 100.0 + (f % 300) as f32;
                events.push(Event::PointerMoved(Pos2::new(250.0, y)));
            }
            "wheel" => {
                if f == 0 {
                    events.push(Event::PointerMoved(Pos2::new(250.0, 300.0)));
                }
                let d = if (f / 60) % 2 == 0 { -40.0 } else { 40.0 };
                events.push(ev::wheel(vec2(0.0, d), M));
            }
            _ => {}
        }
        let whole = scenario == "frame";
        let input = rig.input_at(Some(f as f64 / 60.0), events);
        let (dt, a) = if whole {
            let (_, dt, a) = measure(|| {
                let out = rig.ctx().run_ui(input, |ui| {
                    let mut list = Node::container("Список").id("list");
                    for (j, n) in names.iter().enumerate() {
                        list.push_child(Child::new(n.as_str(), Act(j)).id(("c", j)));
                    }
                    let r = Radial::new().node(list).node(Node::new("А", Act(1)));
                    let _ = Orbit::new("tiny").show_in(ui, dock, &r, &mut state);
                });
                let ppp = out.pixels_per_point;
                rig.ctx().tessellate(out.shapes, ppp)
            });
            (dt, a)
        } else {
            let mut res = (Duration::ZERO, 0);
            let out = rig.ctx().run_ui(input, |ui| {
                let mut list = Node::container("Список").id("list");
                for (j, n) in names.iter().enumerate() {
                    list.push_child(Child::new(n.as_str(), Act(j)).id(("c", j)));
                }
                let r = Radial::new().node(list).node(Node::new("А", Act(1)));
                let (_, dt, a) = measure(|| Orbit::new("tiny").show_in(ui, dock, &r, &mut state));
                res = (dt, a);
            });
            drop(out);
            res
        };
        if f >= WARMUP {
            st.push(dt, a);
        }
    }
    st
}

#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn tiny_list_budget() {
    header("Список детей класса Tiny (show_in 170 pt, список открыт)");
    for &n in &[8usize, 32, 1000] {
        for sc in ["покой", "hover", "wheel", "frame"] {
            let s = run_tiny(n, sc);
            let name = match sc {
                "hover" => format!("{n:>4} детей: наведение по строкам"),
                "wheel" => format!("{n:>4} детей: прокрутка колесом"),
                "frame" => format!("{n:>4} детей: кадр egui целиком"),
                _ => format!("{n:>4} детей: покой"),
            };
            s.row(&name);
            if !cfg!(debug_assertions) && n == 32 && sc == "frame" {
                assert!(s.p50() <= 1000.0, "кадр со списком 32: {} мкс", s.p50());
            }
        }
    }
    // Выделения на строку: покой со списком 8 и 32 строк — одинаково.
    let small = run_tiny(8, "покой").allocs_median();
    let big = run_tiny(32, "покой").allocs_median();
    println!("выделений в покое: 8 строк — {small}, 32 строки — {big}");
    assert!(
        big <= small,
        "выделения растут со строками: 8 → {small}, 32 → {big}"
    );
}

// ---------------------------------------------------------------------------
// Соты (этап 2, Task 11)

/// Сценарий сот.
#[derive(Clone, Copy, Debug, PartialEq)]
enum HexSc {
    /// Указатель вне панели, хост рисует каждый кадр.
    Rest,
    /// `HexField`: указатель ведёт лупу по полю (фигура Лиссажу).
    Lens,
    /// `HexField` с `pan(true)`: кнопка зажата, указатель кружит — сдвиг
    /// меняется каждый кадр (раскладка заново каждый кадр).
    Pan,
    /// `HexField`: строка фильтра меняется каждые 40 кадров, поле ездит к
    /// первому совпадению (анимация 0,5 с).
    Filter,
    /// `HexOrbit`: указатель обходит клетки кольца.
    Hover,
    /// `HexOrbit`: клик по хабу каждые 70 кадров (раскрытие/сворачивание).
    Expand,
    /// Раскрыт узел 0 со скошенными чипами (волна 5: все виды содержимого),
    /// указатель кружит по чипам.
    Chips,
}

impl HexSc {
    fn name(self) -> &'static str {
        match self {
            Self::Rest => "покой (хост рисует)",
            Self::Lens => "лупа ведётся по полю",
            Self::Pan => "тяга (кнопка зажата)",
            Self::Filter => "фильтр со сдвигом",
            Self::Hover => "наведение по клеткам",
            Self::Expand => "раскрытие хаба",
            Self::Chips => "чипы раскрыты, наведение",
        }
    }
}

const HEX_FILTERS: [&str; 4] = ["", "узел 3", "", "узел 31"];
/// Указатель вне панели.
const AWAY: Pos2 = Pos2::new(900.0, 620.0);

/// Прогнать сценарий сот на `n` узлах. `whole = false` — статистика вызова
/// панели (время и выделения), `true` — кадра egui целиком (`run_ui` +
/// `tessellate` с построением модели).
fn run_hex(field: bool, sc: HexSc, n: usize, whole: bool) -> Stats {
    run_hex_chips(field, sc, n, whole, 8)
}

/// Дети узла 0 в сценарии [`HexSc::Chips`]: `k` чипов по кругу видов
/// содержимого (подпись, значок с бейджем, шаг, индикатор, прогресс,
/// переключатель, выключенный, длинная подпись).
fn chip_children<'a>(mut node: Node<'a, Act>, k: usize, v: f32) -> Node<'a, Act> {
    for j in 0..k {
        let c = match j % 8 {
            0 => Child::new("Пункт", Act(2000 + j)),
            1 => Child::new("Почта", Act(2000 + j))
                .glyph(Glyph::new("★"))
                .badge(Badge::count(12)),
            2 => Child::stepper("Шаг", v, 0.0..=1.0, 0.05),
            3 => Child::gauge("Уровень", v),
            4 => Child::new("Загрузка", Act(2000 + j)).progress(v),
            5 => Child::toggle("Звук", true),
            6 => Child::new("Нельзя", Act(2000 + j)).enabled(false),
            _ => Child::new("Очень длинная подпись", Act(2000 + j)),
        };
        node = node.child(c.id(("chip", j)));
    }
    node
}

/// Как [`run_hex`], у узла 0 в сценарии [`HexSc::Chips`] — `chips` детей.
fn run_hex_chips(field: bool, sc: HexSc, n: usize, whole: bool, chips: usize) -> Stats {
    let rig = Rig::new([1000.0, 640.0]).dt(1.0 / 60.0).warmed_up();
    let names = labels(n);
    let mut state = RadialState::default();
    if sc == HexSc::Chips {
        state.set_open(Some(egui_radial::RadialId::new(("n", 0usize))));
    }
    let mut buf = Some(RadialBuffer::<Act>::default());
    let mut st = Stats::default();
    let rect = Rect::from_center_size(C, vec2(D, D));
    for f in 0..(WARMUP + FRAMES) {
        let mut events = Vec::new();
        let mut filter = "";
        let ff = f as f32;
        match sc {
            HexSc::Rest => events.push(Event::PointerMoved(AWAY)),
            HexSc::Lens => {
                let a = (f % 90) as f32 / 90.0 * std::f32::consts::TAU;
                events.push(Event::PointerMoved(
                    C + vec2(a.cos() * 150.0, (2.0 * a).sin() * 120.0),
                ));
            }
            HexSc::Pan => {
                let origin = C + vec2(30.0, 0.0);
                if f == 0 {
                    events.push(Event::PointerMoved(origin));
                    events.push(ev::pointer_button(
                        origin,
                        egui::PointerButton::Primary,
                        true,
                        M,
                    ));
                }
                let a = ff * 0.15;
                events.push(Event::PointerMoved(origin + 70.0 * vec2(a.cos(), a.sin())));
            }
            HexSc::Filter => {
                events.push(Event::PointerMoved(AWAY));
                filter = HEX_FILTERS[(f / 40) % HEX_FILTERS.len()];
            }
            HexSc::Hover => {
                let a = (ff * 7.0).to_radians();
                events.push(Event::PointerMoved(C + 140.0 * vec2(a.cos(), a.sin())));
            }
            HexSc::Expand => {
                if f % 70 == 0 {
                    events.extend(ev::click(C, M));
                }
            }
            HexSc::Chips => {
                // Дуга чипов `HexOrbit` (194 pt) и поля: кольцо 150–200 pt.
                let a = (ff * 5.0).to_radians();
                let r = 175.0 + 25.0 * (ff * 0.05).sin();
                events.push(Event::PointerMoved(C + r * vec2(a.cos(), a.sin())));
            }
        }
        let input = rig.input_at(Some(f as f64 / 60.0), events);
        let mut panel = (Duration::ZERO, 0u64);
        let mut body = |ui: &mut Ui, timed: bool| {
            let _ = ui.interact(
                ui.max_rect(),
                ui.scope_id().with("world"),
                Sense::click_and_drag(),
            );
            let b = buf.take().unwrap_or_default();
            let r = if sc == HexSc::Chips {
                // Узел 0 — с `chips` детьми, остальные — как в `build`.
                let mut r = Radial::with_buffer(b);
                let first = Node::new(names[0].as_str(), Act(0))
                    .id(("n", 0usize))
                    .glyph(Glyph::new("★"));
                r.push(chip_children(first, chips, 0.5));
                build(r, &names[1..], 0.5, false)
            } else {
                build(Radial::with_buffer(b), &names, 0.5, true)
            };
            let show = |ui: &mut Ui, state: &mut RadialState| {
                if field {
                    let _ = HexField::new("hex-bench")
                        .size(Size::Fixed(D))
                        .filter(filter)
                        .pan(sc == HexSc::Pan)
                        // Чипы — без лупы: указатель ходит между чипами и сотами,
                        // лупа то растёт, то гаснет, и подписи сот промежуточных
                        // кеглей не попадают в кэш галлей (предел лупы, не чипов;
                        // RADIAL-PERF §12) — здесь меряется цена самих чипов.
                        .lens(sc != HexSc::Chips)
                        .show_in(ui, rect, &r, state);
                } else {
                    let _ = HexOrbit::new("hex-bench")
                        .size(Size::Fixed(D))
                        .filter(filter)
                        .show_in(ui, rect, &r, state);
                }
            };
            if timed {
                let ((), dt, a) = measure(|| show(ui, &mut state));
                panel = (dt, a);
            } else {
                show(ui, &mut state);
            }
            buf = Some(r.into_buffer());
        };
        let (dt, a) = if whole {
            let (_, dt, a) = measure(|| {
                let out = rig.ctx().run_ui(input, |ui| body(ui, false));
                let ppp = out.pixels_per_point;
                rig.ctx().tessellate(out.shapes, ppp)
            });
            (dt, a)
        } else {
            let _ = rig.ctx().run_ui(input, |ui| body(ui, true));
            panel
        };
        if f >= WARMUP {
            st.push(dt, a);
        }
    }
    st
}

/// Сочетания «вид, сценарии, числа узлов» стенда сот.
fn hex_cases() -> [(bool, Vec<HexSc>, Vec<usize>); 2] {
    [
        (
            true,
            vec![
                HexSc::Rest,
                HexSc::Lens,
                HexSc::Pan,
                HexSc::Filter,
                HexSc::Chips,
            ],
            vec![7, 19, 37],
        ),
        (
            false,
            vec![HexSc::Rest, HexSc::Hover, HexSc::Expand, HexSc::Chips],
            vec![7, 12],
        ),
    ]
}

/// Сценарии сот: вызов панели и кадр egui целиком; бюджет — кадр p50, p95 и
/// p99 ≤ 1 мс (выделения панели — в `hex_allocations_do_not_scale_with_cells`).
#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn hex_frame_budget() {
    for (title, whole) in [
        ("Соты: вызов панели show_in", false),
        ("Соты: кадр egui целиком (run_ui + tessellate)", true),
    ] {
        header(title);
        for (field, scs, counts) in hex_cases() {
            let view = if field { "HexField" } else { "HexOrbit" };
            for &n in &counts {
                for &sc in &scs {
                    let s = run_hex(field, sc, n, whole);
                    s.row(&format!("{view} {n:>2}: {}", sc.name()));
                    if whole && !cfg!(debug_assertions) {
                        assert!(
                            s.p50() <= 1000.0 && s.p95() <= 1000.0 && s.p99() <= 1000.0,
                            "{view} {n} {sc:?}: p50/p95/p99 {:.0}/{:.0}/{:.0} мкс",
                            s.p50(),
                            s.p95(),
                            s.p99()
                        );
                    }
                }
            }
        }
    }
}

/// Выделения панели сот не растут с числом узлов: 7 → 19 → 37 для каждого
/// сценария поля (покой, лупа, тяга, фильтр) и 7 → 12 для `HexOrbit`.
#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn hex_allocations_do_not_scale_with_cells() {
    for (field, scs, counts) in hex_cases() {
        let view = if field { "HexField" } else { "HexOrbit" };
        for &sc in &scs {
            let a: Vec<u64> = counts
                .iter()
                .map(|&n| run_hex(field, sc, n, false).allocs_median())
                .collect();
            println!("выделений за кадр, {view} {sc:?} по {counts:?} узлов: {a:?}");
            assert!(
                a.last().copied().unwrap_or(0) <= a[0] + 4,
                "выделения растут с сотами: {view} {sc:?} {a:?}"
            );
        }
    }
}

/// Скошенные чипы сот (волна 5) не выделяют памяти на чип: раскрыт узел с
/// 2 и с 8 детьми всех видов содержимого — выделений панели за кадр поровну
/// (меши тел — из пула, галлеи — из кэша, ширины — без буферов).
#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn hex_chip_allocations_do_not_scale_with_chips() {
    for field in [true, false] {
        let a: Vec<u64> = [2usize, 8]
            .iter()
            .map(|&k| run_hex_chips(field, HexSc::Chips, 19, false, k).allocs_median())
            .collect();
        let view = if field { "HexField" } else { "HexOrbit" };
        println!("выделений за кадр, {view}, чипов 2 → 8: {a:?}");
        assert!(a[1] <= a[0], "выделения растут с чипами: {view} {a:?}");
    }
}

// ---------------------------------------------------------------------------
// Веер (этап 3, Task 8)

/// Сценарий веера.
#[derive(Clone, Copy, Debug, PartialEq)]
enum FanSc {
    /// Указатель вне панели, хост рисует каждый кадр.
    Rest,
    /// Указатель обходит ячейки дуги.
    Hover,
    /// Раскрыт узел 0, дети — ряд; указатель кружит по ячейкам и ряду.
    Row,
    /// Раскрыт узел 0, дети — плашки; указатель кружит по ячейкам и плашкам.
    Plates,
    /// Раскрыт узел 0 с плашками, указатель стоит на ячейке: поиск места
    /// плашек и бейджей без движения указателя.
    Badges,
    /// HUD: кнопка зажата на хабе, указатель кружит (хаб идёт за ним, веер
    /// считает ориентацию каждый кадр).
    Drag,
}

impl FanSc {
    fn name(self) -> &'static str {
        match self {
            Self::Rest => "покой (хост рисует)",
            Self::Hover => "наведение по ячейкам",
            Self::Row => "ряд детей раскрыт",
            Self::Plates => "плашки раскрыты",
            Self::Badges => "плашки, указатель на ячейке",
            Self::Drag => "HUD: тяга хаба",
        }
    }
}

/// Хаб веера `show_in` в квадрате `D` при `Auto` (правый нижний угол): в 38 pt
/// от вершины квадрата по диагонали внутрь; лучи ячеек (радиусы 142–196) идут
/// от него.
const FAN_V: Pos2 = Pos2::new(C.x + D / 2.0 - 38.0, C.y + D / 2.0 - 38.0);
/// Сторона квадрата веера при масштабе 1.
const FAN_SIDE: f32 = 304.0;

/// Указатель, кружащий по дуге квадранта правого нижнего угла между
/// радиусами `r0` и `r1` от хаба `v`.
fn fan_ptr(v: Pos2, f: usize, r0: f32, r1: f32) -> Pos2 {
    let ff = f as f32;
    let a = (225.0 + 40.0 * (ff * 0.07).sin()).to_radians();
    let r = r0 + (r1 - r0) * 0.5 * (1.0 + (ff * 0.045).sin());
    v + r * vec2(a.cos(), a.sin())
}

/// Модель веера: `n` узлов с бейджами, у узла 0 — `kids` детей.
fn fan_model<'a>(names: &'a [String], kids: usize) -> Radial<'a, Act> {
    let mut r = Radial::new();
    for (i, name) in names.iter().enumerate() {
        let mut n = Node::new(name.as_str(), Act(i))
            .id(("n", i))
            .glyph(Glyph::new("\u{2605}"))
            .hint("подсказка")
            .badge(Badge::count(i as u32 % 120));
        if i == 0 {
            for j in 0..kids {
                n = n.child(Child::new("Пункт", Act(1000 + j)).id(("c", j)));
            }
        }
        r.push(n);
    }
    r
}

/// Прогнать сценарий веера на `n` ячейках и `kids` детях узла 0. `whole =
/// false` — вызов панели (время и выделения), `true` — кадр egui целиком.
fn run_fan(sc: FanSc, n: usize, kids: usize, whole: bool) -> Stats {
    let rig = Rig::new([1000.0, 640.0]).dt(1.0 / 60.0).warmed_up();
    let names = labels(n);
    let mut state = RadialState::default();
    if matches!(sc, FanSc::Row | FanSc::Plates | FanSc::Badges) {
        state.set_open(Some(egui_radial::RadialId::new(("n", 0usize))));
    }
    let mut st = Stats::default();
    let rect = Rect::from_center_size(C, vec2(D, D));
    let hub0 = Pos2::new(420.0, 300.0);
    let host = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 640.0));
    for f in 0..(WARMUP + FRAMES) {
        let mut events = Vec::new();
        match sc {
            FanSc::Rest => events.push(Event::PointerMoved(AWAY)),
            FanSc::Hover => events.push(Event::PointerMoved(fan_ptr(FAN_V, f, 145.0, 195.0))),
            FanSc::Row | FanSc::Plates => {
                events.push(Event::PointerMoved(fan_ptr(FAN_V, f, 145.0, 290.0)));
            }
            FanSc::Badges => events.push(Event::PointerMoved(fan_ptr(FAN_V, 0, 170.0, 170.0))),
            FanSc::Drag => {
                if f == 0 {
                    events.push(Event::PointerMoved(hub0));
                    events.push(ev::pointer_button(
                        hub0,
                        egui::PointerButton::Primary,
                        true,
                        M,
                    ));
                }
                let a = f as f32 * 0.15;
                events.push(Event::PointerMoved(hub0 + 60.0 * vec2(a.cos(), a.sin())));
            }
        }
        let input = rig.input_at(Some(f as f64 / 60.0), events);
        let mut panel = (Duration::ZERO, 0u64);
        let mut body = |ui: &mut Ui, timed: bool| {
            let _ = ui.interact(
                ui.max_rect(),
                ui.scope_id().with("world"),
                Sense::click_and_drag(),
            );
            let r = fan_model(&names, kids);
            let show = |ui: &mut Ui, state: &mut RadialState| {
                let kids_mode = if sc == FanSc::Row {
                    FanChildren::Row
                } else {
                    FanChildren::Plates
                };
                let view = Fan::new("fan-bench")
                    .size(Size::Fixed(if sc == FanSc::Drag { D } else { FAN_SIDE }))
                    .capacity(n)
                    .children(kids_mode);
                if sc == FanSc::Drag {
                    let _ = view
                        .movable(true)
                        .host(Host::Rect(host))
                        .anchor(hub0)
                        .show_hud(ui.ctx(), egui::Id::unique("fan-bench-hud"), &r, state);
                } else {
                    let _ = view.show_in(ui, rect, &r, state);
                }
            };
            if timed {
                let ((), dt, a) = measure(|| show(ui, &mut state));
                panel = (dt, a);
            } else {
                show(ui, &mut state);
            }
        };
        let (dt, a) = if whole {
            let (_, dt, a) = measure(|| {
                let out = rig.ctx().run_ui(input, |ui| body(ui, false));
                let ppp = out.pixels_per_point;
                rig.ctx().tessellate(out.shapes, ppp)
            });
            (dt, a)
        } else {
            let _ = rig.ctx().run_ui(input, |ui| body(ui, true));
            panel
        };
        if f >= WARMUP {
            st.push(dt, a);
        }
    }
    st
}

const FAN_SCS: [FanSc; 6] = [
    FanSc::Rest,
    FanSc::Hover,
    FanSc::Row,
    FanSc::Plates,
    FanSc::Badges,
    FanSc::Drag,
];
/// Ячейки и дети узла 0 стенда веера.
const FAN_CASES: [(usize, usize); 3] = [(3, 1), (5, 3), (7, 5)];

/// Сценарии веера: вызов панели и кадр egui целиком; бюджет — кадр p50, p95
/// и p99 ≤ 1 мс.
#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn fan_frame_budget() {
    for (title, whole) in [
        ("Веер: вызов панели", false),
        ("Веер: кадр egui целиком (run_ui + tessellate)", true),
    ] {
        header(title);
        for (n, k) in FAN_CASES {
            for sc in FAN_SCS {
                let s = run_fan(sc, n, k, whole);
                s.row(&format!("Fan {n}/{k}: {}", sc.name()));
                if whole && !cfg!(debug_assertions) {
                    assert!(
                        s.p50() <= 1000.0 && s.p95() <= 1000.0 && s.p99() <= 1000.0,
                        "Fan {n}/{k} {sc:?}: p50/p95/p99 {:.0}/{:.0}/{:.0} мкс",
                        s.p50(),
                        s.p95(),
                        s.p99()
                    );
                }
            }
        }
    }
}

/// Выделения панели веера не растут с числом ячеек (3 → 5 → 7) и детей (1 →
/// 6 при 7 ячейках) ни в одном сценарии.
#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn fan_allocations_do_not_scale() {
    for sc in FAN_SCS {
        let cells: Vec<u64> = [3usize, 5, 7]
            .iter()
            .map(|&n| run_fan(sc, n, 1, false).allocs_median())
            .collect();
        let kids: Vec<u64> = [1usize, 6]
            .iter()
            .map(|&k| run_fan(sc, 7, k, false).allocs_median())
            .collect();
        println!("выделений за кадр, Fan {sc:?}: ячеек 3/5/7 — {cells:?}, детей 1/6 — {kids:?}");
        assert!(
            cells[2] <= cells[0] + 4,
            "выделения растут с ячейками: Fan {sc:?} {cells:?}"
        );
        assert!(
            kids[1] <= kids[0] + 4,
            "выделения растут с детьми: Fan {sc:?} {kids:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Колесо (этап 4, Task 19)

/// Сценарий колеса.
#[derive(Clone, Copy, Debug, PartialEq)]
enum WheelSc {
    /// Popup открыт, указатель вне колеса, хост рисует каждый кадр.
    Rest,
    /// Указатель обходит сектора по кольцу (детей нет).
    Hover,
    /// Указатель кружит по сектору 5 и его полосе плиток (`kids` детей).
    Tiles,
    /// Жест в ходу: правая кнопка зажата с кадра открытия, указатель
    /// обходит сектора и выходит на плитки.
    Gesture,
}

impl WheelSc {
    fn name(self) -> &'static str {
        match self {
            Self::Rest => "покой (хост рисует)",
            Self::Hover => "наведение по секторам",
            Self::Tiles => "плитки / выноски раскрыты",
            Self::Gesture => "жест в ходу",
        }
    }
}

/// Модель колеса: восемь узлов с бейджами; у узла 5 — `kids` детей, у узла 2 —
/// три (`with_kids`).
fn wheel_model<'a>(names: &'a [String], kids: usize, with_kids: bool) -> Radial<'a, Act> {
    let mut r = Radial::new();
    for (i, name) in names.iter().enumerate() {
        let mut n = Node::new(name.as_str(), Act(i))
            .id(("n", i))
            .glyph(Glyph::new("\u{2605}"))
            .hint("подсказка")
            .badge(Badge::count(i as u32 % 120));
        if with_kids && (i == 5 || i == 2) {
            for j in 0..(if i == 5 { kids } else { 3 }) {
                n = n.child(Child::new("Пункт", Act(1000 + j)).id(("c", i, j)));
            }
        }
        r.push(n);
    }
    r
}

/// Указатель сценария в кадре `f` (колесо с центром `C`, масштаб 1).
fn wheel_ptr(sc: WheelSc, f: usize) -> Pos2 {
    let ff = f as f32;
    match sc {
        WheelSc::Rest => AWAY,
        WheelSc::Hover => {
            let a = ff * 0.05;
            C + vec2(a.cos(), a.sin()) * 95.0
        }
        WheelSc::Tiles => {
            // Сектор 5 (ось 135°) ± 20°, радиус 70..165: кольцо и полоса плиток.
            let a = (135.0 + 20.0 * (ff * 0.07).sin()).to_radians();
            let r = 70.0 + 95.0 * 0.5 * (1.0 + (ff * 0.045).sin());
            C + vec2(a.cos(), a.sin()) * r
        }
        WheelSc::Gesture => {
            let a = ff * 0.06;
            let r = 70.0 + 95.0 * 0.5 * (1.0 + (ff * 0.045).sin());
            C + vec2(a.cos(), a.sin()) * r
        }
    }
}

/// Прогнать сценарий колеса: `kids` детей узла 5. `whole = false` — вызов
/// панели (время и выделения), `true` — кадр egui целиком.
fn run_wheel(sc: WheelSc, children: ChildrenStyle, kids: usize, whole: bool) -> Stats {
    let rig = Rig::new([1000.0, 640.0]).dt(1.0 / 60.0).warmed_up();
    let names = labels(8);
    let mut state = RadialState::default();
    let mut st = Stats::default();
    // Переменная окружения — до замера: `var_os` выделяет ключ (UTF-16 на
    // Windows) и зовёт ОС, внутри замера это было третье «выделение панели».
    let plate = std::env::var_os("RADIAL_BENCH_NO_PLATE").is_none();
    for f in 0..(WARMUP + FRAMES) {
        let mut events = vec![Event::PointerMoved(wheel_ptr(sc, f))];
        if sc == WheelSc::Gesture && f == 0 {
            // Жест начинается кадром открытия: указатель в центре и нажатие.
            events = vec![
                Event::PointerMoved(C),
                ev::pointer_button(C, egui::PointerButton::Secondary, true, M),
            ];
        }
        let input = rig.input_at(Some(f as f64 / 60.0), events);
        let mut panel = (Duration::ZERO, 0u64);
        let mut body = |ui: &mut Ui, timed: bool| {
            let _ = ui.interact(
                ui.max_rect(),
                ui.scope_id().with("world"),
                Sense::click_and_drag(),
            );
            let r = wheel_model(&names, kids, sc != WheelSc::Hover);
            let show = |ui: &mut Ui, state: &mut RadialState| {
                let _ = Wheel::new("wheel-bench")
                    .size(Size::Fixed(D))
                    .children(children)
                    .plate(plate)
                    .show_popup(ui.ctx(), C, true, &r, state);
            };
            if timed {
                let ((), dt, a) = measure(|| show(ui, &mut state));
                panel = (dt, a);
            } else {
                show(ui, &mut state);
            }
        };
        let (dt, a) = if whole {
            let (_, dt, a) = measure(|| {
                let out = rig.ctx().run_ui(input, |ui| body(ui, false));
                let ppp = out.pixels_per_point;
                rig.ctx().tessellate(out.shapes, ppp)
            });
            (dt, a)
        } else {
            let _ = rig.ctx().run_ui(input, |ui| body(ui, true));
            panel
        };
        if f >= WARMUP {
            st.push(dt, a);
        }
    }
    st
}

const WHEEL_SCS: [WheelSc; 4] = [
    WheelSc::Rest,
    WheelSc::Hover,
    WheelSc::Tiles,
    WheelSc::Gesture,
];

/// Сценарии колеса (восемь секторов; у узла 5 десять детей — шесть плиток и
/// «ещё…»): вызов панели и кадр egui целиком; бюджет — кадр p50, p95 и p99
/// ≤ 1 мс.
#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn wheel_frame_budget() {
    for (title, whole) in [
        ("Колесо: вызов панели", false),
        ("Колесо: кадр egui целиком (run_ui + tessellate)", true),
    ] {
        header(title);
        for children in [ChildrenStyle::Tiles, ChildrenStyle::Callouts] {
            for sc in WHEEL_SCS {
                let s = run_wheel(sc, children, 10, whole);
                s.row(&format!("Wheel {children:?}: {}", sc.name()));
                if whole && !cfg!(debug_assertions) {
                    assert!(
                        s.p50() <= 1000.0 && s.p95() <= 1000.0 && s.p99() <= 1000.0,
                        "Wheel {children:?} {sc:?}: p50/p95/p99 {:.0}/{:.0}/{:.0} мкс",
                        s.p50(),
                        s.p95(),
                        s.p99()
                    );
                }
            }
        }
    }
}

/// Выделения панели колеса не растут с числом детей узла 5 (1 → 4 → 7) ни в
/// одном сценарии, ни у плиток, ни у выносок.
#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn wheel_allocations_do_not_scale() {
    for children in [ChildrenStyle::Tiles, ChildrenStyle::Callouts] {
        for sc in WHEEL_SCS {
            let tiles: Vec<u64> = [1usize, 4, 7]
                .iter()
                .map(|&k| run_wheel(sc, children, k, false).allocs_median())
                .collect();
            println!("выделений за кадр, Wheel {children:?} {sc:?}: детей 1/4/7 — {tiles:?}");
            assert!(
                tiles[2] <= tiles[0] + 4,
                "выделения растут с плитками: Wheel {children:?} {sc:?} {tiles:?}"
            );
            // Слой popup и его `Ui` (`Arc<UiStack>`), больше ничего (§14.9).
            assert!(
                tiles[0] <= 2,
                "выделений панели колеса за кадр больше двух: Wheel {children:?} {sc:?} {tiles:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Панели вне видимой области (аудит A3)

/// Кадр с `n` панелями `show_in` в столбец: первая видна, остальные ниже
/// экрана (как в прокрученной `ScrollArea`). Время всех вызовов панелей за
/// кадр.
fn run_clipped(wheel: bool, n: usize) -> Stats {
    let rig = Rig::new([1000.0, 640.0]).dt(1.0 / 60.0).warmed_up();
    let names = labels(8);
    let mut states: Vec<RadialState> = (0..n).map(|_| RadialState::default()).collect();
    let mut st = Stats::default();
    for f in 0..(WARMUP + FRAMES) {
        let input = rig.input_at(Some(f as f64 / 60.0), vec![Event::PointerMoved(AWAY)]);
        let mut total = (Duration::ZERO, 0u64);
        let _ = rig.ctx().run_ui(input, |ui| {
            let r = if wheel {
                wheel_model(&names, 3, true)
            } else {
                build(Radial::new(), &names, 0.5, true)
            };
            for (i, s) in states.iter_mut().enumerate() {
                let rect = Rect::from_min_size(
                    egui::pos2(20.0, 20.0 + 700.0 * i as f32),
                    vec2(480.0, 480.0),
                );
                let ((), dt, a) = measure(|| {
                    let _ = if wheel {
                        Wheel::new(("clip", i))
                            .size(Size::Fixed(D))
                            .show_in(ui, rect, &r, s)
                    } else {
                        Orbit::new(("clip", i))
                            .size(Size::Fixed(D))
                            .show_in(ui, rect, &r, s)
                    };
                });
                total.0 += dt;
                total.1 += a;
            }
        });
        if f >= WARMUP {
            st.push(total.0, total.1);
        }
    }
    st
}

/// 50 панелей `show_in`, из них 49 за краем видимой области: цена кадра —
/// не 50 видимых. Печатает отношение к одной видимой.
#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn clipped_panels_budget() {
    header("50 панелей show_in, 49 вне видимой области (вызовы панелей за кадр)");
    for wheel in [false, true] {
        let one = run_clipped(wheel, 1);
        let fifty = run_clipped(wheel, 50);
        let name = if wheel { "Wheel" } else { "Orbit" };
        one.row(&format!("{name}: 1 видимая"));
        fifty.row(&format!("{name}: 1 видимая + 49 вне"));
        let ratio = fifty.p50() / one.p50();
        println!("{name}: отношение p50 50 / 1 = {ratio:.1}");
        if !cfg!(debug_assertions) {
            // До правки A3 — 54×: невидимая панель рисовала всё. Остаток —
            // движок, клавиатура и регистрация хаба (фокус Tab, AccessKit).
            assert!(
                ratio <= 20.0,
                "{name}: 50 панелей стоят {ratio:.1}× одной видимой"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Слои egui от разных `Id` HUD (аудит A1, замер C1)

/// Кадр egui целиком (`run_ui` + `tessellate`) с одним HUD после того, как
/// показаны `n` HUD с разными `Id` (по 10 за кадр; egui 0.37 их слоёв не
/// освобождает). Печатает p50 и число слоёв окна.
#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn hud_layers_frame_cost() {
    header("Кадр egui целиком с одним HUD после n разных Id HUD (C1)");
    let names = labels(8);
    for n in [0usize, 1000, 10_000] {
        let rig = Rig::new([1000.0, 640.0]).dt(1.0 / 60.0).warmed_up();
        let r = build(Radial::new(), &names, 0.5, true);
        let mut t = 0.0;
        for f in 0..n / 10 {
            t += 1.0 / 60.0;
            let input = rig.input_at(Some(t), vec![]);
            let _ = rig.ctx().run_ui(input, |ui| {
                let ctx = ui.ctx().clone();
                for k in 0..10 {
                    let id = egui::Id::unique(("session", f * 10 + k));
                    let _ = Orbit::new("hud").size(Size::Fixed(240.0)).show_hud(
                        &ctx,
                        id,
                        &r,
                        &mut RadialState::default(),
                    );
                }
            });
        }
        let mut st = Stats::default();
        let mut state = RadialState::default();
        for f in 0..(WARMUP + FRAMES) {
            t += 1.0 / 60.0;
            let input = rig.input_at(Some(t), vec![Event::PointerMoved(AWAY)]);
            let (_, dt, a) = measure(|| {
                let out = rig.ctx().run_ui(input, |ui| {
                    let ctx = ui.ctx().clone();
                    let _ = Orbit::new("hud").size(Size::Fixed(240.0)).show_hud(
                        &ctx,
                        egui::Id::unique("постоянный"),
                        &r,
                        &mut state,
                    );
                });
                let ppp = out.pixels_per_point;
                rig.ctx().tessellate(out.shapes, ppp)
            });
            if f >= WARMUP {
                st.push(dt, a);
            }
        }
        let layers = rig.ctx().memory(|m| m.layer_ids().len());
        st.row(&format!("после {n} Id: слоёв {layers}"));
    }
}

// ---------------------------------------------------------------------------
// Несколько колёс с подложкой (аудит A2, замер C2)

/// Вызов панели на колесо (p50): `many = false` — одно HUD-колесо с
/// подложкой; `true` — три HUD-колеса двух масштабов и четвёртое, которое
/// едет (якорь сдвигается каждый кадр, как при тяге или скольжении HUD).
fn run_wheels(many: bool) -> Stats {
    let rig = Rig::new([1400.0, 900.0]).dt(1.0 / 60.0).warmed_up();
    let names = labels(8);
    let r = wheel_model(&names, 5, true);
    let n = if many { 4 } else { 1 };
    let mut states: Vec<RadialState> = (0..n).map(|_| RadialState::default()).collect();
    for s in &mut states {
        s.set_open(Some(egui_radial::RadialId::new(("n", 5))));
    }
    let mut st = Stats::default();
    for f in 0..(WARMUP + FRAMES) {
        let input = rig.input_at(
            Some(f as f64 / 60.0),
            vec![Event::PointerMoved(Pos2::new(5.0, 5.0))],
        );
        let mut total = Duration::ZERO;
        let _ = rig.ctx().run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            for (i, s) in states.iter_mut().enumerate() {
                let (at, d) = match i {
                    0 => (Pos2::new(300.0, 300.0), 480.0),
                    1 => (Pos2::new(900.0, 300.0), 360.0),
                    2 => (Pos2::new(300.0, 700.0), 360.0),
                    _ => {
                        let ff = f as f32;
                        (
                            Pos2::new(
                                900.0 + 120.0 * (ff * 0.03).sin(),
                                650.0 + 60.0 * (ff * 0.05).cos(),
                            ),
                            480.0,
                        )
                    }
                };
                let ((), dt, _) = measure(|| {
                    let _ = Wheel::new(("hudw", i))
                        .size(Size::Fixed(d))
                        .children(ChildrenStyle::Tiles)
                        .anchor(at)
                        .show_hud(&ctx, egui::Id::unique(("hudw", i)), &r, s);
                });
                total += dt;
            }
        });
        if f >= WARMUP {
            st.push(total / n as u32, 0);
        }
    }
    st
}

/// Три HUD-колеса с подложкой и четвёртое в движении: вызов панели на
/// колесо не дороже одного колеса больше чем в 1,2 раза (подложка —
/// из памяти потока со сдвигом, A2).
#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn several_plated_wheels_budget() {
    header("HUD-колёса с подложкой: вызов панели на колесо (C2)");
    let one = run_wheels(false);
    let many = run_wheels(true);
    one.row("1 колесо");
    many.row("3 колеса + 1 едет (на колесо)");
    let ratio = many.p50() / one.p50();
    println!("отношение p50 на колесо: {ratio:.2}");
    if !cfg!(debug_assertions) {
        assert!(
            ratio <= 1.2,
            "колесо среди четырёх дороже одного в {ratio:.2} раза"
        );
    }
}

// ---------------------------------------------------------------------------
// Вкладки: места ролей + `session` (§16 замеров)

/// Кадр egui целиком (`run_ui` + `tessellate`) приложения с вкладками:
/// колесо-popup (открыто у каждой третьей вкладки) и HUD-орбита видимой
/// вкладки. `processed` вкладок показаны заранее (каждая — свой ключ
/// `session`, или свой `Id` при `anti`); затем замер: видимая вкладка
/// постоянна (`churn = false`, вкладка 0 — колесо открыто) или меняется
/// каждый кадр по кругу `processed` вкладок (колесо открыто у каждой
/// третьей). Печатает p50 и число слоёв окна.
fn run_tabs(processed: usize, churn: bool, anti: bool) -> (Stats, usize) {
    let rig = Rig::new([1000.0, 640.0]).dt(1.0 / 60.0).warmed_up();
    let names = labels(8);
    let hud = build(Radial::new(), &names, 0.5, true);
    let wheel = wheel_model(&names, 3, true);
    let n = processed.max(1);
    let mut states: Vec<(RadialState, RadialState)> = vec![Default::default(); n];
    let mut t = 0.0;
    let frame = |rig: &Rig, tab: usize, st: &mut (RadialState, RadialState), t: f64| {
        let input = rig.input_at(Some(t), vec![Event::PointerMoved(AWAY)]);
        let out = rig.ctx().run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            let key = tab as u64;
            let (hud_id, wheel_salt) = if anti {
                (
                    egui::Id::unique(("tabs.hud", key)),
                    egui::Id::unique(("tabs.wheel", key)),
                )
            } else {
                (egui::Id::unique("tabs.hud"), egui::Id::unique("tabs.wheel"))
            };
            let mut o = Orbit::new("hud").size(Size::Fixed(240.0));
            let mut w = Wheel::new(wheel_salt);
            if !anti {
                o = o.session(key);
                w = w.session(key);
            }
            let _ = o.show_hud(&ctx, hud_id, &hud, &mut st.0);
            let _ = w.show_popup(
                &ctx,
                Pos2::new(500.0, 320.0),
                tab.is_multiple_of(3),
                &wheel,
                &mut st.1,
            );
        });
        let ppp = out.pixels_per_point;
        rig.ctx().tessellate(out.shapes, ppp)
    };
    for (k, st) in states.iter_mut().enumerate().take(processed) {
        t += 1.0 / 60.0;
        let _ = frame(&rig, k, st, t);
    }
    let mut stats = Stats::default();
    for f in 0..(WARMUP + FRAMES) {
        t += 1.0 / 60.0;
        let tab = if churn { f % n } else { 0 };
        let st = &mut states[tab];
        let (_, dt, a) = measure(|| frame(&rig, tab, st, t));
        if f >= WARMUP {
            stats.push(dt, a);
        }
    }
    let layers = egui_radial::stats(rig.ctx()).egui_layers;
    (stats, layers)
}

/// Цена кадра приложения с вкладками (замер §16): 0 и 200 показанных
/// вкладок, видимая постоянна или меняется каждый кадр; антишаблон (свой
/// `Id` у вкладки) — для сравнения.
#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn tabs_session_frame_cost() {
    header("Кадр egui целиком: вкладки на местах ролей с session (§16)");
    // Первый прогон в процессе медленнее (прогрев процессора и кэшей) —
    // выбрасывается, иначе первая строка выглядит дороже остальных.
    let _ = run_tabs(0, false, false);
    for (processed, churn, anti) in [
        (0, false, false),
        (200, false, false),
        (200, true, false),
        (200, false, true),
        (200, true, true),
    ] {
        let (st, layers) = run_tabs(processed, churn, anti);
        let what = match (churn, anti) {
            (false, false) => "session, видимая постоянна",
            (true, false) => "session, смена каждый кадр",
            (false, true) => "свой Id, видимая постоянна",
            (true, true) => "свой Id, смена каждый кадр",
        };
        st.row(&format!("{processed} вкл., {what}: слоёв {layers}"));
    }
}
