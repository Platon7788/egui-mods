//! Элементы управления (Task 12, спека §5.3, §7.6, §7.7, §7.9): переключатель,
//! шаг, индикатор и подтверждение удержанием.
//!
//! Сцена: экран 600 × 600, холст мира `CLICK | DRAG` на весь экран (ниже в
//! том же слое; читает колесо, пока указатель над ним), поверх —
//! `Orbit::show_in` в квадрате 480 с центром (300, 300). При 480 pt стиль не
//! масштабируется: кольцо 124, узел 50. Узлы: «Огонь» (действие 1,
//! удержание 600 мс) сверху, «Свет» (переключатель) справа, «Порог» (шаг
//! 0..=1 по 0,1) снизу, «Заряд» (индикатор 0,5) слева.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use egui::accesskit::{self, Action, NodeId, Role, Toggled};
use egui::epaint::CircleShape;
use egui::{
    Color32, Event, Id, Key, Modifiers, Pos2, Rect, ScrollArea, Sense, Shape, Ui, Vec2, Visuals,
    vec2,
};
use egui_radial::{
    Child, Node, Orbit, Radial, RadialEvent, RadialId, RadialState, RadialStyle, Selection, Size,
};
use egui_test_rig::{FrameOutput, Rig, ev};

const M: Modifiers = Modifiers::NONE;
const C: Pos2 = Pos2::new(300.0, 300.0);
const RING: f32 = 124.0;
const NODE_R: f32 = 25.0;
/// Пустое место панели: между хабом (r 30) и кольцом.
const EMPTY: Pos2 = Pos2::new(300.0, 240.0);
/// Цвет кольца удержания (`fg_hover`) — свой, чтобы тесты видели именно его.
const HOLD_RING: Color32 = Color32::from_rgb(1, 2, 250);
const ACCENT: Color32 = Color32::from_rgb(250, 3, 4);
const HOLD: Duration = Duration::from_millis(600);

fn node(i: usize, n: usize) -> Pos2 {
    let a = (-90.0 + 360.0 * i as f32 / n as f32).to_radians();
    C + RING * vec2(a.cos(), a.sin())
}

const FIRE: usize = 0;
const LIGHT: usize = 1;
const THR: usize = 2;
const GAUGE: usize = 3;

fn at(i: usize) -> Pos2 {
    node(i, 4)
}

fn square() -> Rect {
    Rect::from_center_size(C, Vec2::splat(480.0))
}

fn style() -> RadialStyle {
    let mut s = RadialStyle::from_visuals(&Visuals::dark());
    s.fg_hover = HOLD_RING;
    s.accent = ACCENT;
    s
}

/// Значения модели (ведёт «приложение»).
struct Vals {
    light: Cell<bool>,
    thr: Cell<f32>,
    range: Cell<(f32, f32)>,
    step: Cell<f32>,
    hold: Cell<Option<Duration>>,
    light_hold: Cell<bool>,
    /// Узлов-действий после четырёх основных (страницы при малой вместимости).
    extra: Cell<u32>,
}

impl Default for Vals {
    fn default() -> Self {
        Self {
            light: Cell::new(false),
            thr: Cell::new(0.5),
            range: Cell::new((0.0, 1.0)),
            step: Cell::new(0.1),
            hold: Cell::new(Some(HOLD)),
            light_hold: Cell::new(false),
            extra: Cell::new(0),
        }
    }
}

fn radial(v: &Vals) -> Radial<'static, u32> {
    let mut fire = Node::new("Огонь", 1).id("fire");
    if let Some(d) = v.hold.get() {
        fire = fire.hold_to_confirm(d);
    }
    let mut light = Node::toggle("Свет", v.light.get()).id("light");
    if v.light_hold.get() {
        light = light.hold_to_confirm(HOLD);
    }
    let (lo, hi) = v.range.get();
    let mut r = Radial::new()
        .node(fire)
        .node(light)
        .node(Node::stepper("Порог", v.thr.get(), lo..=hi, v.step.get()).id("thr"))
        .node(Node::gauge("Заряд", 0.5).id("g"));
    for k in 0..v.extra.get() {
        r.push(Node::new(format!("Ещё {k}"), 100 + k).id(("x", k)));
    }
    r
}

/// Сцена с настраиваемой панелью.
struct Scene {
    rig: Rig,
    v: Vals,
    state: RefCell<RadialState>,
    events: RefCell<Vec<RadialEvent<u32>>>,
    selection: Cell<Selection>,
    wheel: Cell<bool>,
    enabled: Cell<bool>,
    capacity: Cell<usize>,
    canvas_clicked: Cell<bool>,
    /// Колесо, прочитанное кем-то после панели без проверки указателя.
    late_wheel: Cell<f32>,
    focused: Cell<bool>,
    /// Запросы перерисовки кода крейта, замеченные в последнем кадре (это
    /// запросы прошлого прохода, `Context::repaint_causes`).
    ours: Cell<usize>,
    /// Панель не показывается (вкладка скрыта, HUD спрятан): приложение не
    /// вызывает `show_in`, холст мира — как обычно.
    hidden: Cell<bool>,
}

impl Scene {
    fn new() -> Self {
        Self::with_rig(rig())
    }

    fn with_rig(rig: Rig) -> Self {
        Self {
            rig,
            v: Vals::default(),
            state: RefCell::default(),
            events: RefCell::default(),
            selection: Cell::new(Selection::Persistent),
            wheel: Cell::new(false),
            enabled: Cell::new(true),
            capacity: Cell::new(8),
            canvas_clicked: Cell::new(false),
            late_wheel: Cell::new(0.0),
            focused: Cell::new(false),
            ours: Cell::new(0),
            hidden: Cell::new(false),
        }
    }

    fn draw(&self, ui: &mut Ui) {
        let ours = ui
            .ctx()
            .repaint_causes()
            .iter()
            .filter(|c| c.file.contains("egui-radial"))
            .count();
        self.ours.set(ours);
        let canvas = ui.interact(
            ui.max_rect(),
            Id::unique("canvas"),
            Sense::CLICK | Sense::DRAG,
        );
        self.canvas_clicked
            .set(self.canvas_clicked.get() | canvas.clicked());
        if self.hidden.get() {
            return;
        }
        let out = Orbit::new("ctl")
            .style(style())
            .size(Size::Fixed(480.0))
            .selection(self.selection.get())
            .wheel_step(self.wheel.get())
            .enabled(self.enabled.get())
            .capacity(self.capacity.get())
            .show_in(ui, square(), &radial(&self.v), &mut self.state.borrow_mut());
        let late = ui.input(|i| i.smooth_scroll_delta.y.abs());
        self.late_wheel.set(self.late_wheel.get() + late);
        self.focused.set(out.focused);
        self.events.borrow_mut().extend(out.events);
    }

    fn frame(&self, events: Vec<Event>) -> FrameOutput {
        self.rig.frame(events, |ui| self.draw(ui))
    }

    fn idle(&self, n: usize) -> FrameOutput {
        let mut out = self.frame(vec![]);
        for _ in 1..n {
            out = self.frame(vec![]);
        }
        out
    }

    fn key(&self, k: Key) -> FrameOutput {
        self.frame(ev::key(k, M))
    }

    fn take(&self) -> Vec<RadialEvent<u32>> {
        std::mem::take(&mut self.events.borrow_mut())
    }

    /// Применить события как приложение: переключатель и шаг.
    fn apply(&self, evs: &[RadialEvent<u32>]) {
        for e in evs {
            match *e {
                RadialEvent::Toggled { id, on } if id == RadialId::new("light") => {
                    self.v.light.set(on);
                }
                RadialEvent::Stepped { id, value } if id == RadialId::new("thr") => {
                    self.v.thr.set(value);
                }
                _ => {}
            }
        }
    }

    /// Tab до хаба и кадр, который хаб просит.
    fn tab_to_hub(&self) {
        self.frame(vec![]);
        self.key(Key::Tab);
        self.frame(vec![]);
        assert!(self.focused.get(), "хаб получил фокус по Tab");
        self.take();
    }
}

fn rig() -> Rig {
    Rig::new([600.0, 600.0]).warmed_up()
}

/// Стенд с шагом часов 50 мс (удержание 600 мс — 12 кадров).
fn slow_rig() -> Rig {
    Rig::new([600.0, 600.0]).dt(0.05).warmed_up()
}

fn actions(evs: &[RadialEvent<u32>]) -> Vec<u32> {
    evs.iter()
        .filter_map(|e| match e {
            RadialEvent::Action(a) => Some(*a),
            _ => None,
        })
        .collect()
}

fn stepped(evs: &[RadialEvent<u32>]) -> Vec<f32> {
    evs.iter()
        .filter_map(|e| match e {
            RadialEvent::Stepped { value, .. } => Some(*value),
            _ => None,
        })
        .collect()
}

fn toggled(evs: &[RadialEvent<u32>]) -> Vec<bool> {
    evs.iter()
        .filter_map(|e| match e {
            RadialEvent::Toggled { on, .. } => Some(*on),
            _ => None,
        })
        .collect()
}

fn progress(evs: &[RadialEvent<u32>]) -> Vec<f32> {
    evs.iter()
        .filter_map(|e| match e {
            RadialEvent::HoldProgress { t, .. } => Some(*t),
            _ => None,
        })
        .collect()
}

fn cancelled(evs: &[RadialEvent<u32>]) -> usize {
    evs.iter()
        .filter(|e| matches!(e, RadialEvent::HoldCancelled { .. }))
        .count()
}

fn selected(evs: &[RadialEvent<u32>]) -> usize {
    evs.iter()
        .filter(|e| matches!(e, RadialEvent::Selected(_)))
        .count()
}

fn near1(got: &[f32], want: f32) -> bool {
    got.len() == 1 && (got[0] - want).abs() < 1e-5
}

fn circles(out: &FrameOutput) -> Vec<CircleShape> {
    out.flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::Circle(c) => Some(c),
            _ => None,
        })
        .collect()
}

/// Кольцо удержания: вершины мешей дуг (B4) цветом `HOLD_RING` (сплошная
/// часть штриха, без растушёвки).
fn hold_arcs(out: &FrameOutput) -> Vec<Pos2> {
    out.flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::Mesh(m) => Some(m),
            _ => None,
        })
        .flat_map(|m| {
            m.vertices
                .iter()
                .filter(|v| v.color == HOLD_RING)
                .map(|v| v.pos)
                .collect::<Vec<_>>()
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Переключатель

#[test]
fn toggle_returns_toggled_with_new_value_and_does_not_set_selected() {
    let s = Scene::new();
    s.frame(vec![]);
    s.frame(ev::click(at(LIGHT), M));
    let evs = s.take();
    assert_eq!(
        evs,
        [RadialEvent::Toggled {
            id: RadialId::new("light"),
            on: true
        }]
    );
    assert_eq!(
        s.state.borrow().selected,
        None,
        "переключатель не выбирается"
    );
    assert!(!s.canvas_clicked.get(), "клик поглощён");
    s.apply(&evs);
    s.frame(ev::click(at(LIGHT), M));
    let evs = s.take();
    assert_eq!(toggled(&evs), [false], "новое значение — от модели");
    assert_eq!(selected(&evs), 0);
    assert_eq!(s.state.borrow().selected, None);

    // Без применения приложением состояние не меняется: снова «выключить».
    s.frame(ev::click(at(LIGHT), M));
    s.frame(ev::click(at(LIGHT), M));
    assert_eq!(toggled(&s.take()), [false, false]);

    // Чип-переключатель: то же, родитель остаётся раскрыт.
    let st = RefCell::new(RadialState::default());
    st.borrow_mut().set_open(Some(RadialId::new("mode")));
    let evs = RefCell::new(Vec::<RadialEvent<u32>>::new());
    let rig = rig();
    let mut f = |ui: &mut Ui| {
        let r = Radial::new().node(
            Node::container("Режим")
                .id("mode")
                .child(Child::toggle("Атака", false).id("atk")),
        );
        let out = Orbit::new("chip")
            .style(style())
            .size(Size::Fixed(480.0))
            .animate(false)
            .show_in(ui, square(), &r, &mut st.borrow_mut());
        evs.borrow_mut().extend(out.events);
    };
    let out = rig.frame(vec![], &mut f);
    let chip = out
        .rects()
        .into_iter()
        .find(|r| (r.rect.height() - 26.0).abs() < 0.5)
        .expect("чип")
        .rect;
    rig.frame(ev::click(chip.center(), M), &mut f);
    assert_eq!(
        *evs.borrow(),
        [RadialEvent::Toggled {
            id: RadialId::new("atk"),
            on: true
        }]
    );
    assert_eq!(st.borrow().open, Some(RadialId::new("mode").value()));
    assert_eq!(st.borrow().selected, None);
}

#[test]
fn toggle_draws_checked_state_inside_shape() {
    let s = Scene::new();
    let st = style();
    let marks = |out: &FrameOutput| -> Vec<CircleShape> {
        circles(out)
            .into_iter()
            .filter(|c| c.radius < 5.0 && (c.center - at(LIGHT)).length() < NODE_R)
            .collect()
    };
    let out = s.idle(2);
    let off = marks(&out);
    assert_eq!(off.len(), 1, "отметка выключенного: {off:?}");
    assert_eq!(
        off[0].fill,
        Color32::TRANSPARENT,
        "выключен — пустой кружок"
    );
    assert_eq!(off[0].stroke.color, st.fg_dim);

    s.v.light.set(true);
    let out = s.idle(2);
    let on = marks(&out);
    assert_eq!(on.len(), 1, "отметка включённого: {on:?}");
    assert_eq!(on[0].fill, ACCENT, "включён — точка акцентом");
    for m in on.iter().chain(&off) {
        let edge = (m.center - at(LIGHT)).length() + m.radius + m.stroke.width * 0.5;
        assert!(edge < NODE_R - 1.0, "отметка внутри формы: {edge}");
    }
    // Форма и фон узла не меняются (только цвет внутри формы).
    let body = |out: &FrameOutput| {
        circles(out)
            .into_iter()
            .find(|c| (c.center - at(LIGHT)).length() < 0.01 && (c.radius - 23.5).abs() < 0.01)
            .expect("узел")
    };
    let b = body(&out);
    assert_ne!(b.fill, ACCENT, "заливки акцентом нет");
}

// ---------------------------------------------------------------------------
// Шаг

#[test]
fn stepper_clicks_halves_arrows_and_wheel_when_enabled_only() {
    let s = Scene::new();
    s.frame(vec![]);
    // Левая половина — меньше, правая — больше; одно событие на клик.
    s.frame(ev::click(at(THR) - vec2(12.0, 0.0), M));
    let evs = s.take();
    assert!(near1(&stepped(&evs), 0.4), "{evs:?}");
    s.apply(&evs);
    s.frame(ev::click(at(THR) + vec2(12.0, 0.0), M));
    let evs = s.take();
    assert!(near1(&stepped(&evs), 0.5), "{evs:?}");
    s.apply(&evs);
    assert_eq!(s.state.borrow().selected, None, "шаг не выбирается");
    assert!(!s.canvas_clicked.get());

    // Колесо без `wheel_step` — ничего.
    s.frame(vec![Event::PointerMoved(at(THR))]);
    s.frame(vec![ev::wheel(vec2(0.0, 120.0), M)]);
    s.idle(3);
    assert!(stepped(&s.take()).is_empty(), "колесо выключено");

    // С `wheel_step`: вверх — больше, вниз — меньше, по одному шагу.
    s.wheel.set(true);
    s.frame(vec![]);
    s.frame(vec![ev::wheel(vec2(0.0, 120.0), M)]);
    let evs = s.take();
    assert!(near1(&stepped(&evs), 0.6), "{evs:?}");
    s.apply(&evs);
    s.idle(3);
    s.frame(vec![ev::wheel(vec2(0.0, -120.0), M)]);
    let evs = s.take();
    assert!(near1(&stepped(&evs), 0.5), "{evs:?}");
    s.apply(&evs);
    // Колесо над другим узлом шаг не трогает.
    s.frame(vec![Event::PointerMoved(at(FIRE))]);
    s.frame(vec![ev::wheel(vec2(0.0, 120.0), M)]);
    s.idle(3);
    assert!(stepped(&s.take()).is_empty());

    // ←/→ при фокусе на шаге; ↓ уводит roving дальше, затем → — переход.
    s.tab_to_hub();
    for _ in 0..3 {
        s.key(Key::ArrowRight);
    }
    assert!(s.take().is_empty(), "до шага — только переходы");
    s.key(Key::ArrowRight);
    let evs = s.take();
    assert!(near1(&stepped(&evs), 0.6), "→ на шаге: {evs:?}");
    s.apply(&evs);
    s.key(Key::ArrowLeft);
    let evs = s.take();
    assert!(near1(&stepped(&evs), 0.5), "← на шаге: {evs:?}");
    s.apply(&evs);
    assert!(s.focused.get(), "фокус остался у панели");
    s.key(Key::ArrowDown);
    s.key(Key::ArrowRight);
    assert!(
        stepped(&s.take()).is_empty(),
        "после ухода с шага стрелки ходят"
    );

    // Выключенная панель шаг не меняет ни кликом, ни колесом.
    s.enabled.set(false);
    s.frame(vec![]);
    s.frame(ev::click(at(THR) + vec2(12.0, 0.0), M));
    s.frame(vec![ev::wheel(vec2(0.0, 120.0), M)]);
    assert!(stepped(&s.take()).is_empty(), "выключено");
}

#[test]
fn stepper_clamps_range_and_ignores_nan_and_zero_range() {
    let left = at(THR) - vec2(12.0, 0.0);
    let right = at(THR) + vec2(12.0, 0.0);
    let s = Scene::new();
    s.frame(vec![]);
    // У края диапазона шаг наружу — без события, внутрь — зажатый.
    s.v.thr.set(1.0);
    s.frame(ev::click(right, M));
    assert!(stepped(&s.take()).is_empty(), "выше max — без события");
    s.frame(ev::click(left, M));
    assert!(near1(&stepped(&s.take()), 0.9));
    s.v.thr.set(0.0);
    s.frame(ev::click(left, M));
    assert!(stepped(&s.take()).is_empty(), "ниже min — без события");
    s.v.thr.set(0.95);
    s.frame(ev::click(right, M));
    assert!(near1(&stepped(&s.take()), 1.0), "зажато в max");

    // Нулевой диапазон: шагать некуда.
    s.v.range.set((0.5, 0.5));
    s.v.thr.set(0.5);
    s.frame(ev::click(left, M));
    s.frame(ev::click(right, M));
    assert!(stepped(&s.take()).is_empty(), "нулевой диапазон");

    // Мусор в модели: события только с конечным значением в диапазоне.
    let check = |what: &str, range: (f32, f32), step: f32, value: f32| {
        s.v.range.set(range);
        s.v.step.set(step);
        s.v.thr.set(value);
        for p in [left, right, right, left] {
            s.frame(ev::click(p, M));
        }
        let got = stepped(&s.take());
        for v in &got {
            assert!(v.is_finite(), "{what}: {got:?}");
        }
        got
    };
    let got = check("NaN-границы и шаг", (f32::NAN, f32::NAN), f32::NAN, 0.3);
    assert!(!got.is_empty(), "очищенный шаг работает");
    assert!(got.iter().all(|v| (0.0..=1.0).contains(v)), "{got:?}");
    let got = check(
        "бесконечности",
        (f32::NEG_INFINITY, f32::INFINITY),
        0.1,
        0.5,
    );
    assert!(got.iter().all(|v| (0.0..=1.0).contains(v)), "{got:?}");
    let got = check("перевёрнутый", (1.0, 0.0), 0.25, 0.5);
    assert!(near1(&got[..1], 0.25), "{got:?}");
    let got = check("нулевой шаг", (0.0, 1.0), 0.0, 0.5);
    assert!(got.iter().all(|v| (0.0..=1.0).contains(v)), "{got:?}");
    // Неизвестное значение (NaN): шаг от min, никогда не NaN.
    let got = check("NaN-значение", (0.0, 1.0), 0.1, f32::NAN);
    assert!(!got.is_empty() && got.iter().all(|v| (0.0..=1.0).contains(v)));
}

#[test]
fn stepper_wheel_not_leaked_to_world_either_way() {
    // 1) Кто читает колесо после панели (без проверки указателя): над узлом —
    //    ничего, над пустым местом — всё.
    for on in [false, true] {
        let s = Scene::new();
        s.wheel.set(on);
        s.frame(vec![]);
        for (i, want) in [(THR, usize::from(on)), (FIRE, 0), (GAUGE, 0)] {
            s.frame(vec![Event::PointerMoved(at(i))]);
            s.late_wheel.set(0.0);
            s.frame(vec![ev::wheel(vec2(0.0, -120.0), M)]);
            s.idle(20);
            assert_eq!(s.late_wheel.get(), 0.0, "wheel_step {on}, узел {i}");
            assert_eq!(stepped(&s.take()).len(), want, "wheel_step {on}, узел {i}");
        }
        s.frame(vec![Event::PointerMoved(EMPTY)]);
        s.frame(vec![ev::wheel(vec2(0.0, -120.0), M)]);
        s.idle(20);
        assert!(s.late_wheel.get() > 0.0, "wheel_step {on}: пустое место");
        assert!(stepped(&s.take()).is_empty());
    }

    // 2) Панель `show` внутри прокручиваемой страницы (`ScrollArea` читает
    //    колесо после содержимого): над шагом страница стоит, над пустым
    //    местом — едет.
    for on in [false, true] {
        let rig = rig();
        let (st, offset) = (RefCell::new(RadialState::default()), Cell::new(0.0));
        let evs = RefCell::new(Vec::<RadialEvent<u32>>::new());
        let v = Vals::default();
        let mut f = |ui: &mut Ui| {
            let out = ScrollArea::vertical()
                .id_salt("page")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let out = Orbit::new("page")
                        .style(style())
                        .size(Size::Fixed(480.0))
                        .wheel_step(on)
                        .show(ui, &radial(&v), &mut st.borrow_mut());
                    ui.allocate_space(vec2(10.0, 2000.0));
                    out
                });
            offset.set(out.state.clamped_offset().y);
            evs.borrow_mut().extend(out.inner.events);
        };
        // Квадрат `show` — по центру видимой области: центр (300, 300).
        let c = C;
        let thr = c + vec2(0.0, RING);
        rig.frame(vec![], &mut f);
        rig.frame(vec![Event::PointerMoved(thr)], &mut f);
        rig.frame(vec![ev::wheel(vec2(0.0, -120.0), M)], &mut f);
        for _ in 0..20 {
            rig.frame(vec![], &mut f);
        }
        assert_eq!(
            offset.get(),
            0.0,
            "wheel_step {on}: страница не прокрутилась"
        );
        assert_eq!(stepped(&evs.borrow()).len(), usize::from(on));
        rig.frame(vec![Event::PointerMoved(c - vec2(0.0, 60.0))], &mut f);
        rig.frame(vec![ev::wheel(vec2(0.0, -120.0), M)], &mut f);
        for _ in 0..20 {
            rig.frame(vec![], &mut f);
        }
        assert!(
            offset.get() > 0.0,
            "wheel_step {on}: пустое место — странице"
        );
    }
}

// ---------------------------------------------------------------------------
// Индикатор

#[test]
fn gauge_absorbs_click_and_returns_no_event() {
    let s = Scene::with_rig(slow_rig());
    s.frame(vec![]);
    s.frame(ev::click(at(GAUGE), M));
    assert!(s.take().is_empty(), "индикатор событий не шлёт");
    assert!(!s.canvas_clicked.get(), "клик поглощён");
    assert_eq!(s.state.borrow().selected, None);
    // Долгое нажатие — тоже ничего (удержания у индикатора нет).
    s.frame(ev::press(at(GAUGE), M));
    let out = s.idle(20);
    s.frame(ev::release(at(GAUGE), M));
    assert!(s.take().is_empty());
    assert!(!s.canvas_clicked.get());
    assert!(hold_arcs(&out).is_empty());
}

// ---------------------------------------------------------------------------
// Удержание

#[test]
fn hold_fires_after_duration_and_shows_ring() {
    let s = Scene::with_rig(slow_rig());
    s.frame(vec![]);
    // Клик (нажатие и отпускание) удержание не заменяет.
    s.frame(ev::click(at(FIRE), M));
    assert!(actions(&s.take()).is_empty(), "клик не выполняет");

    s.frame(ev::press(at(FIRE), M));
    let t0 = s.rig.time();
    let mut all = s.take();
    assert_eq!(progress(&all), [0.0], "старт удержания");
    let mut saw_ring = false;
    let fired_at = loop {
        let out = s.frame(vec![]);
        let evs = s.take();
        let done = !actions(&evs).is_empty();
        all.extend(evs);
        if done {
            break s.rig.time();
        }
        assert!(s.rig.time() - t0 < 0.7, "удержание не кончилось");
        let arcs = hold_arcs(&out);
        assert!(!arcs.is_empty(), "кольцо удержания");
        for p in &arcs {
            let d = (*p - at(FIRE)).length();
            assert!(d <= NODE_R + 1e-3, "кольцо внутри формы: {d}");
        }
        saw_ring = true;
    };
    assert!(saw_ring);
    assert!(fired_at - t0 >= 0.6 - 1e-6, "не раньше срока");
    let p = progress(&all);
    assert!(p.windows(2).all(|w| w[0] < w[1]), "доля растёт: {p:?}");
    assert_eq!(*p.last().unwrap(), 1.0);
    assert!(p.len() <= 21, "события только при смене шага: {p:?}");
    assert_eq!(actions(&all), [1]);
    assert_eq!(selected(&all), 1);
    // HoldProgress(1) — до действия.
    let i1 = all
        .iter()
        .position(|e| matches!(e, RadialEvent::HoldProgress { t, .. } if *t == 1.0))
        .unwrap();
    let ia = all
        .iter()
        .position(|e| matches!(e, RadialEvent::Action(_)))
        .unwrap();
    assert!(i1 < ia);

    // После срока кольца нет, отпускание второго действия не даёт.
    let out = s.frame(vec![]);
    assert!(hold_arcs(&out).is_empty());
    s.frame(ev::release(at(FIRE), M));
    assert!(actions(&s.take()).is_empty());
    assert!(!s.canvas_clicked.get());

    // Переключатель с удержанием — `Toggled` только по окончании.
    s.v.light_hold.set(true);
    s.frame(ev::click(at(LIGHT), M));
    assert!(toggled(&s.take()).is_empty());
    s.frame(ev::press(at(LIGHT), M));
    s.idle(14);
    assert_eq!(toggled(&s.take()), [true]);
    s.frame(ev::release(at(LIGHT), M));
    assert!(toggled(&s.take()).is_empty());
}

/// Нажать на «Огонь», подержать два кадра и выполнить `cancel`.
fn hold_then(cancel: impl FnOnce(&Scene)) -> Scene {
    let s = Scene::with_rig(slow_rig());
    s.frame(vec![]);
    s.frame(ev::press(at(FIRE), M));
    s.idle(2);
    assert_eq!(cancelled(&s.take()), 0);
    cancel(&s);
    s
}

#[test]
fn hold_cancels_on_release_window_focus_lost_pointer_gone_leave_shape_escape() {
    type Case = (&'static str, fn(&Scene));
    let cases: [Case; 6] = [
        ("отпускание", |s| {
            s.frame(ev::release(at(FIRE), M));
        }),
        ("WindowFocused(false)", |s| {
            s.frame(vec![Event::WindowFocused(false)]);
        }),
        ("RawInput::focused", |s| {
            s.rig.set_focused(false);
            s.frame(vec![]);
        }),
        ("PointerGone", |s| {
            s.frame(vec![Event::PointerGone]);
        }),
        ("уход с формы", |s| {
            s.frame(vec![Event::PointerMoved(at(FIRE) + vec2(0.0, 30.0))]);
        }),
        ("Esc", |s| {
            s.key(Key::Escape);
        }),
    ];
    for (what, cancel) in cases {
        let s = hold_then(cancel);
        let evs = s.take();
        assert_eq!(cancelled(&evs), 1, "{what}: {evs:?}");
        assert!(actions(&evs).is_empty(), "{what}");
        // Время выходит, кнопка у egui может считаться нажатой (после потери
        // фокуса окна egui её не сбрасывает) — действия нет, нового удержания
        // тоже.
        s.rig.set_focused(true);
        if what == "WindowFocused(false)" {
            s.frame(vec![Event::WindowFocused(true)]);
        }
        let out = s.idle(20);
        assert!(hold_arcs(&out).is_empty(), "{what}: кольца нет");
        assert_eq!(out.repaint_delay(), Duration::MAX, "{what}: кадров нет");
        s.frame(ev::release(at(FIRE), M));
        let evs = s.take();
        assert!(actions(&evs).is_empty(), "{what}: отпускание не выполняет");
        assert_eq!(cancelled(&evs), 0, "{what}: отмена одна");
        assert!(!s.canvas_clicked.get(), "{what}");
    }

    // Возврат на форму после ухода удержание не возобновляет.
    let s = hold_then(|s| {
        s.frame(vec![Event::PointerMoved(at(FIRE) + vec2(0.0, 30.0))]);
        s.frame(vec![Event::PointerMoved(at(FIRE))]);
    });
    s.idle(20);
    assert!(actions(&s.take()).is_empty());
}

#[test]
fn hold_cancels_when_popup_closes_or_page_changes() {
    // Смена страницы, сворачивание, выключение панели и узла.
    type Case = (&'static str, fn(&Scene));
    let cases: [Case; 4] = [
        ("страница", |s| s.state.borrow_mut().page = 1),
        ("сворачивание", |s| {
            s.state.borrow_mut().collapsed = true
        }),
        ("выключение панели", |s| {
            s.enabled.set(false)
        }),
        ("узел пропал", |s| s.v.hold.set(None)),
    ];
    for (what, change) in cases {
        let s = Scene::with_rig(slow_rig());
        // Вместимость 4 при 6 узлах — две страницы; «Огонь» — на первой.
        s.capacity.set(4);
        s.v.extra.set(2);
        s.frame(vec![]);
        s.frame(ev::press(at(FIRE), M));
        s.idle(2);
        change(&s);
        s.frame(vec![]);
        let evs = s.take();
        assert_eq!(cancelled(&evs), 1, "{what}: {evs:?}");
        s.idle(20);
        s.frame(ev::release(at(FIRE), M));
        assert!(actions(&s.take()).is_empty(), "{what}");
    }

    // Popup закрывается во время удержания.
    let rig = slow_rig();
    let open = Cell::new(true);
    let st = RefCell::new(RadialState::default());
    let evs = RefCell::new(Vec::<RadialEvent<u32>>::new());
    let v = Vals::default();
    let mut f = |ui: &mut Ui| {
        let ctx = ui.ctx().clone();
        let out = Orbit::new("pop")
            .style(style())
            .size(Size::Fixed(480.0))
            .show_popup(&ctx, C, open.get(), &radial(&v), &mut st.borrow_mut());
        evs.borrow_mut().extend(out.events);
    };
    for _ in 0..40 {
        rig.frame(vec![], &mut f);
    }
    rig.frame(ev::press(at(FIRE), M), &mut f);
    rig.frame(vec![], &mut f);
    assert_eq!(progress(&evs.borrow())[..1], [0.0], "удержание в popup");
    open.set(false);
    rig.frame(vec![], &mut f);
    for _ in 0..20 {
        rig.frame(vec![], &mut f);
    }
    let all = evs.borrow();
    assert_eq!(cancelled(&all), 1, "{all:?}");
    assert!(actions(&all).is_empty());
}

#[test]
fn hold_with_keyboard_uses_key_down() {
    let s = Scene::with_rig(slow_rig());
    s.tab_to_hub();
    s.key(Key::ArrowRight);
    assert!(s.take().is_empty(), "roving на «Огонь»");

    // Нажатие и отпускание в одном кадре — не удержание.
    s.key(Key::Enter);
    s.idle(3);
    let evs = s.take();
    assert!(
        actions(&evs).is_empty() && progress(&evs).is_empty(),
        "{evs:?}"
    );

    // Отпустили раньше — отмена.
    s.frame(vec![ev::key_event(Key::Enter, true, M)]);
    assert_eq!(progress(&s.take()), [0.0]);
    s.idle(3);
    s.frame(vec![ev::key_event(Key::Enter, false, M)]);
    let evs = s.take();
    assert_eq!(cancelled(&evs), 1, "{evs:?}");
    assert!(actions(&evs).is_empty());

    // Держим Space до конца (с автоповтором) — действие один раз.
    s.frame(vec![ev::key_event(Key::Space, true, M)]);
    let mut all = s.take();
    for k in 0..14 {
        let repeat = Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed: true,
            repeat: true,
            modifiers: M,
        };
        s.frame(if k % 3 == 0 { vec![repeat] } else { vec![] });
        all.extend(s.take());
    }
    assert_eq!(actions(&all), [1], "{all:?}");
    assert_eq!(*progress(&all).last().unwrap(), 1.0);
    s.frame(vec![ev::key_event(Key::Space, false, M)]);
    assert!(actions(&s.take()).is_empty());

    // Стрелка во время удержания уводит roving — отмена.
    s.frame(vec![ev::key_event(Key::Enter, true, M)]);
    s.idle(2);
    s.key(Key::ArrowRight);
    let evs = s.take();
    assert_eq!(cancelled(&evs), 1, "{evs:?}");
    s.idle(14);
    s.frame(vec![ev::key_event(Key::Enter, false, M)]);
    assert!(actions(&s.take()).is_empty());
}

// ---------------------------------------------------------------------------
// AccessKit

fn a11y_rig(dt: f64) -> Rig {
    Rig::new([600.0, 600.0]).dt(dt).with_accesskit().warmed_up()
}

fn ak(target: NodeId, action: Action) -> Event {
    Event::AccessKitActionRequest(accesskit::ActionRequest {
        action,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: None,
    })
}

/// Узел AccessKit с подписью `label` в обновлении кадра.
fn ak_node(out: &FrameOutput, label: &str) -> (NodeId, accesskit::Node) {
    let update = out.accesskit_update().expect("AccessKit включён");
    let found: Vec<_> = update
        .nodes
        .iter()
        .filter(|(_, n)| n.label() == Some(label))
        .collect();
    assert_eq!(found.len(), 1, "узел «{label}»");
    found[0].clone()
}

#[test]
fn hold_accesskit_click_requires_confirmation() {
    let s = Scene::with_rig(a11y_rig(0.25));
    s.frame(vec![]);
    let out = s.frame(vec![]);
    let (fire, n) = ak_node(&out, "Огонь");
    assert_eq!(n.description(), Some("Требует подтверждения"));

    // Первый Click взводит: действия нет, описание просит подтвердить.
    s.frame(vec![ak(fire, Action::Click)]);
    assert!(actions(&s.take()).is_empty(), "один Click не выполняет");
    let out = s.frame(vec![]);
    let (_, n) = ak_node(&out, "Огонь");
    assert_eq!(n.description(), Some("Нажмите ещё раз для подтверждения"));
    // Взвод кадров не просит.
    let out = s.idle(2);
    assert_eq!(out.repaint_delay(), Duration::MAX, "взвод — без кадров");
    // Второй в окне — действие.
    s.frame(vec![ak(fire, Action::Click)]);
    assert_eq!(actions(&s.take()), [1]);

    // Окно истекло (3 с) — второй Click снова только взводит.
    s.frame(vec![ak(fire, Action::Click)]);
    s.rig.frame_dt(3.5, vec![], |ui| s.draw(ui));
    s.frame(vec![ak(fire, Action::Click)]);
    assert!(actions(&s.take()).is_empty(), "окно истекло");
    s.frame(vec![ak(fire, Action::Click)]);
    assert_eq!(actions(&s.take()), [1], "подтверждение в новом окне");

    // Click по другому узлу взвод не снимает: взвод — по цели.
    let (light, _) = ak_node(&s.frame(vec![]), "Свет");
    s.frame(vec![ak(fire, Action::Click)]);
    s.frame(vec![ak(light, Action::Click)]);
    s.frame(vec![ak(fire, Action::Click)]);
    let evs = s.take();
    assert_eq!(toggled(&evs), [true], "переключатель без удержания");
    assert_eq!(actions(&evs), [1]);
}

#[test]
fn repaint_requested_only_while_holding() {
    let s = Scene::with_rig(slow_rig());
    // Наведение на узел с удержанием — кадров от крейта нет.
    s.frame(vec![Event::PointerMoved(at(FIRE))]);
    let out = s.idle(3);
    assert_eq!(out.repaint_delay(), Duration::MAX, "простой");
    assert_eq!(s.ours.get(), 0);

    s.frame(ev::press(at(FIRE), M));
    s.frame(vec![]);
    let mut busy = 0;
    loop {
        let out = s.frame(vec![]);
        let done = !actions(&s.take()).is_empty();
        if done {
            break;
        }
        assert_eq!(out.repaint_delay(), Duration::ZERO, "идёт удержание — кадр");
        assert!(s.ours.get() > 0, "кадр просит крейт");
        busy += 1;
        assert!(busy < 20);
    }
    // Кадр с действием просит один кадр (сменился выбор), потом простой.
    let out = s.idle(3);
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "после удержания простой"
    );
    assert_eq!(s.ours.get(), 0);

    // Отмена — тоже простой.
    s.frame(ev::release(at(FIRE), M));
    s.frame(ev::press(at(FIRE), M));
    s.idle(2);
    s.frame(ev::release(at(FIRE), M));
    let out = s.idle(3);
    assert_eq!(out.repaint_delay(), Duration::MAX);
    assert_eq!(s.ours.get(), 0);
    assert_eq!(cancelled(&s.take()), 1);
}

#[test]
fn selection_none_never_writes_selected() {
    for sel in [Selection::None, Selection::Momentary, Selection::Persistent] {
        let s = Scene::new();
        s.v.hold.set(None);
        s.selection.set(sel);
        s.frame(vec![]);
        for i in [LIGHT, THR, GAUGE] {
            s.frame(ev::click(at(i) + vec2(8.0, 0.0), M));
        }
        let evs = s.take();
        assert_eq!(toggled(&evs).len(), 1, "{sel:?}");
        assert_eq!(stepped(&evs).len(), 1, "{sel:?}");
        assert_eq!(selected(&evs), 0, "{sel:?}: управляющие не выбираются");
        assert_eq!(s.state.borrow().selected, None, "{sel:?}");

        s.frame(ev::click(at(FIRE), M));
        let evs = s.take();
        assert_eq!(actions(&evs), [1]);
        let want = usize::from(sel != Selection::None);
        assert_eq!(selected(&evs), want, "{sel:?}");
        assert_eq!(
            s.state.borrow().selected.is_some(),
            sel == Selection::Persistent,
            "{sel:?}: в selected пишет только Persistent"
        );
    }
}

#[test]
fn a11y_toggle_and_stepper_roles_and_actions() {
    let s = Scene::with_rig(a11y_rig(1.0 / 60.0));
    s.frame(vec![]);
    let out = s.frame(vec![]);
    let (light, n) = ak_node(&out, "Свет");
    assert_eq!(
        (n.role(), n.toggled()),
        (Role::CheckBox, Some(Toggled::False))
    );
    assert!(n.supports_action(Action::Click));
    let (thr, n) = ak_node(&out, "Порог");
    assert_eq!(n.role(), Role::SpinButton);
    assert_eq!(n.value(), Some("0.5"), "значение текстом по шагу");
    assert!(n.supports_action(Action::Increment) && n.supports_action(Action::Decrement));
    assert!(!n.supports_action(Action::Click));
    let (_, g) = ak_node(&out, "Заряд");
    assert_eq!(g.role(), Role::ProgressIndicator);
    assert!(!g.supports_action(Action::Click));

    s.frame(vec![ak(light, Action::Click)]);
    let evs = s.take();
    assert_eq!(toggled(&evs), [true]);
    assert_eq!(selected(&evs), 0);
    s.apply(&evs);
    let out = s.frame(vec![]);
    assert_eq!(ak_node(&out, "Свет").1.toggled(), Some(Toggled::True));

    s.frame(vec![ak(thr, Action::Increment)]);
    let evs = s.take();
    assert!(near1(&stepped(&evs), 0.6), "{evs:?}");
    s.apply(&evs);
    s.frame(vec![ak(thr, Action::Decrement)]);
    assert!(near1(&stepped(&s.take()), 0.5));
    let out = s.frame(vec![]);
    assert_eq!(ak_node(&out, "Порог").1.value(), Some("0.6"));
}

// ---------------------------------------------------------------------------
// Безопасность удержания (ревью T17, п. 1)

#[test]
fn hold_cancelled_when_panel_skipped_frames_and_released_meanwhile() {
    // Два варианта пропуска: кнопку отпустили, пока панели не было, и
    // кнопку держат дальше — в обоих при возвращении панели действия нет,
    // одна отмена.
    for released_while_hidden in [true, false] {
        let s = Scene::with_rig(slow_rig());
        s.frame(vec![]);
        s.frame(ev::press(at(FIRE), M));
        s.idle(2);
        assert_eq!(cancelled(&s.take()), 0, "удержание идёт");

        // «Вкладка скрыта» дольше срока удержания (20 кадров по 50 мс).
        s.hidden.set(true);
        s.idle(4);
        if released_while_hidden {
            let away = at(FIRE) + vec2(150.0, 0.0);
            s.frame(ev::release(away, M));
        }
        s.idle(16);
        // Указатель снова над узлом — и панель показана.
        s.frame(vec![Event::PointerMoved(at(FIRE))]);
        s.hidden.set(false);
        s.frame(vec![]);
        let out = s.idle(20);
        let evs = s.take();
        assert!(
            actions(&evs).is_empty(),
            "отпущено скрытым={released_while_hidden}: без действия {evs:?}"
        );
        assert_eq!(cancelled(&evs), 1, "одна отмена: {evs:?}");
        assert!(hold_arcs(&out).is_empty());
        assert_eq!(out.repaint_delay(), Duration::MAX, "кадров нет");
    }
}

#[test]
fn hold_release_in_the_frame_time_runs_out_cancels() {
    // Кадр, в котором время вышло, несёт и отпускание (долгий кадр после
    // подвисания): отпущенная кнопка действие не выполняет.
    let s = Scene::with_rig(slow_rig());
    s.frame(vec![]);
    s.frame(ev::press(at(FIRE), M));
    s.idle(2);
    let _ = s
        .rig
        .frame_dt(1.0, ev::release(at(FIRE), M), |ui| s.draw(ui));
    let evs = s.take();
    assert!(actions(&evs).is_empty(), "{evs:?}");
    assert_eq!(cancelled(&evs), 1, "{evs:?}");
}

#[test]
fn hold_completed_on_toggle_requests_one_followup_frame() {
    // Переключатель под `Selection::Momentary`: состояние панели не
    // меняется, ввода в кадре окончания нет — один кадр просит удержание.
    let s = Scene::with_rig(slow_rig());
    s.selection.set(Selection::Momentary);
    s.v.light_hold.set(true);
    s.frame(vec![]);
    s.frame(ev::press(at(LIGHT), M));
    let mut done = None;
    for _ in 0..20 {
        let out = s.frame(vec![]);
        if !toggled(&s.take()).is_empty() {
            done = Some(out);
            break;
        }
    }
    let out = done.expect("удержание кончилось переключением");
    assert_eq!(
        out.repaint_delay(),
        Duration::ZERO,
        "кадр следом: приложение показывает новое состояние"
    );
    s.frame(ev::release(at(LIGHT), M));
    let out = s.idle(3);
    assert_eq!(out.repaint_delay(), Duration::MAX, "потом простой");
}
