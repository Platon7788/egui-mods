//! Колесо (этап 4, спека §9.4, утверждённый вид v7): сектора-четырёхугольники
//! по `45°` от верха по часовой, центр-восьмиугольник с названием цели, дети —
//! плитки или выноски, жест «нажал — смахнул — отпустил».
//!
//! Сцена: экран 1000 × 640, мир — холст `CLICK | DRAG` во весь экран, колесо —
//! `show_popup` с центром в `C` (квадрат 364 при `k = 1`, апофемы секторов
//! 58 и 132, плитки на 140..178). Узел 2 — с тремя детьми, узел 5 — с
//! семью, узел 6 — с прогрессом, узел 3 — с бейджем.

use std::cell::{Cell, RefCell};

use egui::epaint::Mesh;
use egui::{
    Color32, Event, Id, Key, Modifiers, PointerButton, Pos2, Rect, Sense, Shape, TextureId, Ui,
    Vec2, Visuals, pos2, vec2,
};
use egui_radial::{
    Badge, Child, ChildrenStyle, Class, FocusLoss, Labels, Node, Radial, RadialEvent, RadialState,
    RadialStyle, Size, Wheel,
};
use egui_test_rig::{FrameOutput, Rig, ev};

const M: Modifiers = Modifiers::NONE;
const C: Pos2 = Pos2::new(500.0, 320.0);
const R0: f32 = 58.0;
const R1: f32 = 132.0;
/// Внутренняя хорда плиток — в зазоре 4 от внешней хорды сектора (v7).
const K0: f32 = 136.0;
const K1: f32 = 178.0;
const K_MID: f32 = 0.5 * (K0 + K1);
const SCREEN: Vec2 = Vec2::new(1000.0, 640.0);
const AWAY: Pos2 = Pos2::new(40.0, 40.0);

fn u(deg: f32) -> Vec2 {
    Vec2::angled(deg.to_radians())
}

/// Ось сектора `k`: позиция `0` — сверху, дальше по часовой.
fn axis(k: usize) -> f32 {
    -90.0 + 45.0 * k as f32
}

/// Точка в середине сектора `k` (колесо с центром `c`, `k = 1`).
fn sector_at(c: Pos2, k: usize) -> Pos2 {
    c + u(axis(k)) * (0.5 * (R0 + R1))
}

/// Клин плиток `n` детей (R-W4), градусы.
fn wedge(n: usize) -> f32 {
    (n as f32 * 34.0 / K_MID).to_degrees().clamp(41.8, 86.8)
}

/// Точка в середине плитки `j` из `n` у сектора `k`.
fn tile_at(c: Pos2, k: usize, j: usize, n: usize) -> Pos2 {
    let w = wedge(n);
    let step = w / n as f32;
    let a = axis(k) - 0.5 * w + step * (j as f32 + 0.5);
    c + u(a) * K_MID
}

fn style() -> RadialStyle {
    let mut s = RadialStyle::from_visuals(&Visuals::dark());
    s.fg_dim = Color32::from_rgb(160, 161, 162);
    s
}

/// 8 узлов: 2 — три ребёнка, 5 — семь, 6 — прогресс, 3 — бейдж.
fn model(progress: Option<f32>) -> Radial<'static, u32> {
    model_with(progress, 7, false)
}

/// То же с `kids5` детьми у узла 5 и удержанием у узла 4.
fn model_with(progress: Option<f32>, kids5: usize, hold4: bool) -> Radial<'static, u32> {
    model_full(progress, kids5, hold4, false)
}

/// То же; `disabled7` — узел 7 выключен.
fn model_full(
    progress: Option<f32>,
    kids5: usize,
    hold4: bool,
    disabled7: bool,
) -> Radial<'static, u32> {
    model_labels(progress, kids5, hold4, disabled7, None, false)
}

/// То же; `label3` — своя подпись узла 3 (диагональный сектор).
fn model_labels(
    progress: Option<f32>,
    kids5: usize,
    hold4: bool,
    disabled7: bool,
    label3: Option<&'static str>,
    badge1: bool,
) -> Radial<'static, u32> {
    let mut r = Radial::new();
    for i in 0..8u32 {
        let label = match (i, label3) {
            (3, Some(l)) => l.to_owned(),
            _ => format!("Узел {i}"),
        };
        let mut node = Node::new(label, i).id(("w", i));
        match i {
            4 if hold4 => {
                node = node.hold_to_confirm(std::time::Duration::from_millis(600));
            }
            0 => node = node.hint("Подсказка нуля"),
            1 if badge1 => node = node.badge(Badge::Count(7)),
            2 => {
                for j in 0..3 {
                    node = node.child(Child::new(format!("Дитя {j}"), 100 + j).id(("k", i, j)));
                }
            }
            3 => node = node.badge(Badge::Count(3)),
            5 => {
                for j in 0..kids5 as u32 {
                    node = node.child(Child::new(format!("Ребёнок {j}"), 500 + j).id(("k", i, j)));
                }
            }
            6 => {
                if let Some(p) = progress {
                    node = node.progress(p);
                }
            }
            7 if disabled7 => node = node.enabled(false),
            _ => {}
        }
        r.push(node);
    }
    r
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Popup,
    Hud,
    In,
}

#[derive(Clone)]
struct Cfg {
    mode: Mode,
    at: Pos2,
    children: ChildrenStyle,
    labels: Labels,
    size: Size,
    nodes: u32,
    progress: Option<f32>,
    animate: bool,
    kids5: usize,
    hold4: bool,
    scroll_world: bool,
    /// Масштаб преобразования слоя HUD (`set_transform_layer`, точка `at`
    /// остаётся на месте); `1` — без преобразования.
    layer_scale: f32,
    /// Узел 7 выключен.
    disabled7: bool,
    /// Своя подпись узла 3.
    label3: Option<&'static str>,
    /// Бейдж «7» у узла 1 (диагональный сектор).
    badge1: bool,
    /// Размер окна сцены.
    screen: Vec2,
    /// Popup при потере фокуса окна.
    focus_loss: FocusLoss,
    /// Подложка колеса (`Wheel::plate`).
    plate: bool,
    /// HUD: перенос центра (`movable`) и магнит к якорям рамки (`Pinning::snap`).
    movable: bool,
    snap: bool,
    /// Пропорции колеса (`None` — билдер не вызывается).
    hub_radius: Option<f32>,
    tile_depth: Option<f32>,
}

impl Default for Cfg {
    fn default() -> Self {
        Self {
            mode: Mode::Popup,
            at: C,
            children: ChildrenStyle::Tiles,
            labels: Labels::Auto,
            size: Size::Fixed(480.0),
            nodes: 8,
            progress: None,
            animate: false,
            kids5: 7,
            hold4: false,
            scroll_world: false,
            layer_scale: 1.0,
            disabled7: false,
            label3: None,
            badge1: false,
            screen: SCREEN,
            focus_loss: FocusLoss::KeepOpen,
            plate: true,
            movable: false,
            snap: false,
            hub_radius: None,
            tile_depth: None,
        }
    }
}

#[derive(Default)]
struct Seen {
    events: Vec<RadialEvent<u32>>,
    canvas_clicked: bool,
    canvas_dragged: bool,
    class: Option<Class>,
    used: Option<Rect>,
    over: bool,
    /// Итоги последнего кадра: клик холста, тяга холста, `pointer_over`,
    /// дельта колеса мыши, которую увидел виджет после колеса.
    last_clicked: bool,
    last_dragged: bool,
    last_over: bool,
    last_scroll: Vec2,
    scroll_offset: Vec2,
    button_hovered: bool,
}

struct Scene {
    rig: Rig,
    cfg: RefCell<Cfg>,
    state: RefCell<RadialState>,
    seen: RefCell<Seen>,
    open: Cell<bool>,
    /// Приложение открывает колесо нажатием на мире (кадр нажатия) в точке
    /// нажатия.
    open_on_press: Cell<bool>,
    at: Cell<Option<Pos2>>,
    filter: RefCell<String>,
}

impl Scene {
    fn new(cfg: Cfg) -> Self {
        let open = cfg.mode != Mode::Popup;
        Self {
            rig: Rig::new(cfg.screen).warmed_up(),
            cfg: RefCell::new(cfg),
            state: RefCell::default(),
            seen: RefCell::default(),
            open: Cell::new(open),
            open_on_press: Cell::new(false),
            at: Cell::new(None),
            filter: RefCell::default(),
        }
    }

    fn draw(&self, ui: &mut Ui) {
        let cfg = self.cfg.borrow().clone();
        let canvas = if cfg.scroll_world {
            let out = egui::ScrollArea::both()
                .scroll_source(egui::scroll_area::ScrollSource::ALL)
                .id_salt("world-scroll")
                .show(ui, |ui| {
                    ui.allocate_exact_size(Vec2::splat(4000.0), Sense::click_and_drag())
                        .1
                });
            self.seen.borrow_mut().scroll_offset = out.state.clamped_offset();
            out.inner
        } else {
            ui.interact(ui.max_rect(), Id::unique("world"), Sense::click_and_drag())
        };
        let button = ui.put(
            Rect::from_center_size(pos2(60.0, 600.0), Vec2::new(60.0, 24.0)),
            egui::Button::new("мир"),
        );
        let ctx0 = ui.ctx().clone();
        if self.open_on_press.get()
            && !self.open.get()
            && let Some(p) =
                ctx0.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()))
            && let Some(p) = p
        {
            self.at.set(Some(p));
            self.open.set(true);
        }
        let cfg = Cfg {
            at: self.at.get().unwrap_or(cfg.at),
            ..cfg
        };
        let r = {
            let mut m = model_labels(
                cfg.progress,
                cfg.kids5,
                cfg.hold4,
                cfg.disabled7,
                cfg.label3,
                cfg.badge1,
            );
            if cfg.nodes < 8 {
                let mut out = Radial::new();
                for (i, n) in m.nodes().enumerate().take(cfg.nodes as usize) {
                    let mut node =
                        Node::new(n.data().label().to_owned(), i as u32).id(("w", i as u32));
                    for (j, c) in n.children().iter().enumerate() {
                        node = node.child(
                            Child::new(c.data().label().to_owned(), 100 + j as u32)
                                .id(("k", i as u32, j as u32)),
                        );
                    }
                    out.push(node);
                }
                m = out;
            }
            m
        };
        let ctx = ui.ctx().clone();
        let filter = self.filter.borrow().clone();
        let mut w = Wheel::new("wheel");
        if let Some(h) = cfg.hub_radius {
            w = w.hub_radius(h);
        }
        if let Some(t) = cfg.tile_depth {
            w = w.tile_depth(t);
        }
        let w = w
            .style(style())
            .size(cfg.size)
            .labels(cfg.labels)
            .children(cfg.children)
            .filter(&filter)
            .on_focus_loss(cfg.focus_loss)
            .plate(cfg.plate)
            .animate(cfg.animate);
        let st = &mut self.state.borrow_mut();
        let out = match cfg.mode {
            Mode::Popup => w.show_popup(&ctx, cfg.at, self.open.get(), &r, st),
            Mode::Hud => {
                let hud = Id::unique("wheel-hud");
                if cfg.layer_scale != 1.0 {
                    let t = egui::emath::TSTransform::new(
                        (1.0 - cfg.layer_scale) * cfg.at.to_vec2(),
                        cfg.layer_scale,
                    );
                    ctx.set_transform_layer(egui::LayerId::new(egui::Order::Foreground, hud), t);
                }
                let pinning = if cfg.snap {
                    egui_radial::Pinning::snap()
                } else {
                    egui_radial::Pinning::Off
                };
                w.anchor(cfg.at)
                    .movable(cfg.movable)
                    .pinning(pinning)
                    .show_hud(&ctx, hud, &r, st)
            }
            Mode::In => {
                let rect = Rect::from_center_size(cfg.at, Vec2::splat(480.0));
                w.show_in(ui, rect, &r, st)
            }
        };
        if out.events.iter().any(|e| matches!(e, RadialEvent::Closed)) {
            self.open.set(false);
        }
        let mut s = self.seen.borrow_mut();
        let clicked = canvas.clicked() || canvas.secondary_clicked();
        s.canvas_clicked |= clicked;
        s.canvas_dragged |= canvas.dragged();
        s.last_clicked = clicked;
        s.last_dragged = canvas.dragged() || canvas.drag_started();
        s.events.extend(out.events);
        s.class = Some(out.class);
        s.used = Some(out.used_rect);
        s.over = out.pointer_over;
        s.last_over = out.pointer_over;
        s.button_hovered = button.hovered();
        // Колесо мыши, которое осталось после панели.
        s.last_scroll = ctx.input(|i| i.smooth_scroll_delta);
    }

    fn frame(&self, events: Vec<Event>) -> FrameOutput {
        self.rig.frame(events, |ui| self.draw(ui))
    }

    /// Несколько пустых кадров (анимации выключены — один-два хватает).
    fn settle(&self) {
        for _ in 0..4 {
            self.frame(vec![]);
        }
        self.take();
    }

    fn hover(&self, p: Pos2) -> FrameOutput {
        self.frame(vec![Event::PointerMoved(p)]);
        self.frame(vec![])
    }

    fn click(&self, p: Pos2) -> Vec<RadialEvent<u32>> {
        self.hover(p);
        self.take();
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

fn closed(events: &[RadialEvent<u32>]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, RadialEvent::Closed))
        .count()
}

fn meshes(out: &FrameOutput) -> Vec<Mesh> {
    out.flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::Mesh(m) if m.texture_id == TextureId::default() => Some((*m).clone()),
            _ => None,
        })
        .collect()
}

fn text_rects(out: &FrameOutput, text: &str) -> Vec<Rect> {
    out.text_hits()
        .into_iter()
        .filter(|t| t.text == text)
        .map(|t| t.galley.rect.translate(t.pos.to_vec2()))
        .collect()
}

fn hub_rect(c: Pos2) -> Rect {
    Rect::from_center_size(c, Vec2::splat(2.0 * (R0 - 4.0)))
}

/// W2: `show_popup` без зажатой кнопки — режим «щелчком»: клик по сектору 2
/// — `Action`, у popup ещё и `Closed`.
#[test]
fn wheel_popup_click_mode_selects_sector() {
    let s = Scene::new(Cfg::default());
    s.open.set(true);
    s.settle();
    // Квадрат колеса — по центру точки открытия (364 при k = 1).
    let used = s.seen.borrow().used.expect("кадр");
    assert!((used.width() - 364.0).abs() < 1.0, "{used:?}");
    assert!((used.center() - C).length() < 0.5, "{used:?}");
    let evs = s.click(sector_at(C, 2));
    assert_eq!(actions(&evs), [2], "{evs:?}");
    assert_eq!(closed(&evs), 1, "{evs:?}");
    // Пустые позиции не принимают ввод: узлов 5 — клик на позиции 6.
    let s = Scene::new(Cfg {
        nodes: 5,
        ..Cfg::default()
    });
    s.open.set(true);
    s.settle();
    s.seen.borrow_mut().canvas_clicked = false;
    let evs = s.click(sector_at(C, 6));
    assert!(actions(&evs).is_empty(), "{evs:?}");
    assert!(
        s.seen.borrow().canvas_clicked,
        "пустая позиция пропускает ввод"
    );
}

/// Клик в центр: popup — `Closed`; встроенное колесо — сворачивание.
#[test]
fn wheel_center_closes() {
    let s = Scene::new(Cfg::default());
    s.open.set(true);
    s.settle();
    let evs = s.click(C);
    assert_eq!(closed(&evs), 1, "{evs:?}");
    assert!(actions(&evs).is_empty());

    let s = Scene::new(Cfg {
        mode: Mode::In,
        ..Cfg::default()
    });
    s.settle();
    let evs = s.click(C);
    assert!(
        evs.iter()
            .any(|e| matches!(e, RadialEvent::Collapsed(true))),
        "{evs:?}"
    );
}

/// Наведение на сектор с детьми — плитки; наведение на плитку — полное имя
/// ребёнка в центре колеса.
#[test]
fn wheel_hover_shows_tiles_and_center_names_child() {
    let s = Scene::new(Cfg::default());
    s.open.set(true);
    s.settle();
    let out = s.hover(sector_at(C, 2));
    assert!(
        text_rects(&out, "Узел 2")
            .iter()
            .any(|r| hub_rect(C).contains_rect(*r)),
        "название сектора — в центре: {:?}",
        out.texts()
    );
    let out = s.hover(tile_at(C, 2, 1, 3));
    let names = text_rects(&out, "Дитя 1");
    assert!(
        names.iter().any(|r| hub_rect(C).contains_rect(*r)),
        "имя плитки — в центре: {:?}",
        out.texts()
    );
    // Клик по плитке — событие ребёнка; колесо остаётся открытым (popup
    // закрывается по действию, ребёнок — действие).
    s.take();
    let evs = s.click(tile_at(C, 2, 1, 3));
    assert_eq!(actions(&evs), [101], "{evs:?}");
}

/// W4: у каждого угла окна колесо и плитки целиком в окне; выноски — сбоку,
/// тоже в окне.
#[test]
fn wheel_tiles_inside_frame_after_clamp() {
    let screen = Rect::from_min_size(Pos2::ZERO, SCREEN);
    for children in [ChildrenStyle::Tiles, ChildrenStyle::Callouts] {
        for at in [
            pos2(4.0, 4.0),
            pos2(996.0, 4.0),
            pos2(4.0, 636.0),
            pos2(996.0, 636.0),
        ] {
            for k in [2usize, 5] {
                let s = Scene::new(Cfg {
                    at,
                    children,
                    ..Cfg::default()
                });
                s.open.set(true);
                s.settle();
                let used = s.seen.borrow().used.expect("кадр");
                // Квадрат вида: у плиток — вся полоса, у выносок — колесо без
                // полосы плиток (R-W3: 2·(R1 + 12 + 84)).
                let c = used.center();
                let own = match children {
                    ChildrenStyle::Tiles => used,
                    _ => Rect::from_center_size(c, Vec2::splat(2.0 * (R1 + 12.0 + 84.0))),
                };
                assert!(screen.contains_rect(own), "{children:?} {at:?}: {used:?}");
                let out = s.hover(sector_at(c, k));
                for m in meshes(&out) {
                    for v in &m.vertices {
                        assert!(
                            screen.expand(0.01).contains(v.pos),
                            "{children:?} {at:?} сектор {k}: вершина {:?}",
                            v.pos
                        );
                    }
                }
                for t in out.text_hits() {
                    let r = t.galley.rect.translate(t.pos.to_vec2());
                    assert!(
                        screen.expand(0.5).contains_rect(r),
                        "{children:?} {at:?} {k}: текст {:?} {r:?}",
                        t.text
                    );
                }
            }
        }
    }
}

/// Выноски: плашки сбоку с полными подписями, клик — событие ребёнка.
#[test]
fn wheel_callouts_style() {
    let s = Scene::new(Cfg {
        children: ChildrenStyle::Callouts,
        ..Cfg::default()
    });
    s.open.set(true);
    s.settle();
    let out = s.hover(sector_at(C, 2));
    for j in 0..3 {
        assert!(
            out.has_text(&format!("Дитя {j}")),
            "полная подпись {j}: {:?}",
            out.texts()
        );
    }
    // Сектор 2 смотрит вправо — столбец справа от колеса.
    let r = text_rects(&out, "Дитя 0")[0];
    assert!(r.left() > C.x + R1, "{r:?}");
    s.take();
    let evs = s.click(r.center());
    assert_eq!(actions(&evs), [100], "{evs:?}");
}

/// Состояния плоские, формы прямые: ни одного круга, заливки секторов только
/// `node_bg`/`node_bg_hover`, акцент — только полоса прогресса по периметру
/// своего сектора; все вершины мешей внутри квадрата колеса.
#[test]
fn wheel_states_flat_and_straight() {
    let st = style();
    let s = Scene::new(Cfg {
        progress: Some(0.5),
        ..Cfg::default()
    });
    s.open.set(true);
    s.settle();
    let out = s.hover(sector_at(C, 1));
    let flat = out.flat();
    assert!(
        flat.iter().all(|sh| !matches!(sh, Shape::Circle(_))),
        "кругов нет"
    );
    let square = Rect::from_center_size(C, Vec2::splat(364.0)).expand(0.5);
    let mut accent_seen = false;
    for m in meshes(&out) {
        for v in &m.vertices {
            assert!(square.contains(v.pos), "вершина {:?} вне квадрата", v.pos);
            let c = v.color;
            if c.a() == 0 {
                continue;
            }
            if (c.r(), c.g(), c.b()) == (st.accent.r(), st.accent.g(), st.accent.b()) {
                // Акцент — вокруг сектора 6 (с прогрессом), не в других.
                accent_seen = true;
                let d = v.pos - C;
                let ang = d.y.atan2(d.x).to_degrees();
                let want = axis(6);
                let diff = ((ang - want + 180.0).rem_euclid(360.0) - 180.0).abs();
                assert!(diff <= 24.0, "акцент вне сектора 6: {:?}", v.pos);
            }
        }
    }
    assert!(accent_seen, "полоса прогресса нарисована");
}

/// Выключенный сектор — плоский непрозрачный тон (приёмка в окне: popup над
/// боковой панелью просвечивал её текст сквозь выключенный сектор при
/// заливке с альфой 0,6). Все вершины заливки и контура внутри сектора 7 —
/// либо непрозрачны, либо полоса растушёвки (альфа 0).
#[test]
fn wheel_disabled_sector_fill_opaque() {
    let s = Scene::new(Cfg {
        disabled7: true,
        ..Cfg::default()
    });
    s.open.set(true);
    s.settle();
    let out = s.hover(AWAY);
    let mut seen = 0;
    for m in meshes(&out) {
        for v in &m.vertices {
            let d = v.pos - C;
            let (r, ang) = (d.length(), d.y.atan2(d.x).to_degrees());
            let diff = ((ang - axis(7) + 180.0).rem_euclid(360.0) - 180.0).abs();
            // Вершины формы — на её контуре: углы на апофемах R0 и R1
            // (радиус до R1 / cos 22,5°), углы до ±(22,5° − полузазор).
            if diff >= 22.5 || r < R0 - 1.0 || r > R1 / 22.5_f32.to_radians().cos() + 1.0 {
                continue;
            }
            if v.color.a() == 0 {
                continue;
            }
            seen += 1;
            assert_eq!(v.color.a(), 255, "вершина {:?}: {:?}", v.pos, v.color);
        }
    }
    assert!(seen > 0, "сектор 7 нарисован");
}

/// Подпись диагонального сектора длиной «Профайлер» у центроида не
/// помещается — столбец сдвигается наружу по оси, подпись без многоточия
/// (приёмка в окне: было «Профай…»), и столбец целиком в секторе.
#[test]
fn wheel_diagonal_sector_label_not_elided() {
    let s = Scene::new(Cfg {
        label3: Some("Профайлер"),
        ..Cfg::default()
    });
    s.open.set(true);
    s.settle();
    let out = s.hover(AWAY);
    let hit = out
        .text_hits()
        .into_iter()
        .find(|t| t.text == "Профайлер")
        .expect("подпись сектора 3");
    let shown: String = hit
        .galley
        .rows
        .iter()
        .flat_map(|r| r.row.glyphs.iter().map(|g| g.chr))
        .collect();
    assert_eq!(shown, "Профайлер", "подпись без сокращения");
    // Рамка подписи — внутри сектора 3 (между лучами ±22,5° и апофемами).
    let r = hit.galley.rect.translate(hit.pos.to_vec2());
    for p in [
        r.left_top(),
        r.right_top(),
        r.left_bottom(),
        r.right_bottom(),
    ] {
        let d = p - C;
        let ang = d.y.atan2(d.x).to_degrees();
        let diff = ((ang - axis(3) + 180.0).rem_euclid(360.0) - 180.0).abs();
        assert!(diff < 22.5, "угол рамки {p:?}: {diff}");
        let along = d.dot(u(axis(3)));
        assert!(along > R0 && along < R1, "радиус рамки {p:?}: {along}");
    }
}

/// Бейдж диагонального сектора — у одной и той же вершины, где бы колесо ни
/// открылось: у сектора 1 обе внешние вершины одинаково близки к верхнему
/// правому углу экрана, и выбор по сырым экранным координатам прыгал от
/// точки открытия (приёмка в окне: бейдж «Загрузок» у края окна уходил в
/// другой угол сектора).
#[test]
fn wheel_badge_corner_stable_across_positions() {
    let mut first: Option<Vec2> = None;
    for at in [
        C,
        pos2(333.3, 271.7),
        pos2(611.9, 402.35),
        pos2(450.45, 300.15),
        pos2(700.7, 333.9),
    ] {
        let s = Scene::new(Cfg {
            at,
            badge1: true,
            ..Cfg::default()
        });
        s.open.set(true);
        s.settle();
        let out = s.hover(AWAY);
        let c = s.seen.borrow().used.expect("кадр").center();
        let r = text_rects(&out, "7");
        assert_eq!(r.len(), 1, "бейдж один: {:?}", out.texts());
        let off = r[0].center() - c;
        match first {
            None => first = Some(off),
            Some(f) => assert!(
                (off - f).length() < 0.75,
                "у {at:?} бейдж в {off:?}, у первого — {f:?}"
            ),
        }
    }
}

/// Класс `Hub` (`Size::Fixed(120)`): только центр, клик — `HubClicked`.
#[test]
fn wheel_class_hub_small() {
    let s = Scene::new(Cfg {
        mode: Mode::In,
        size: Size::Fixed(120.0),
        ..Cfg::default()
    });
    s.settle();
    assert_eq!(s.seen.borrow().class, Some(Class::Hub));
    let used = s.seen.borrow().used.expect("кадр");
    let evs = s.click(used.center());
    assert!(
        evs.iter().any(|e| matches!(e, RadialEvent::HubClicked)),
        "{evs:?}"
    );
    // Сектора не регистрируются: клик на месте сектора 2 — не действие.
    let at = used.center() + vec2(40.0, 0.0);
    assert!(actions(&s.click(at)).is_empty());
}

/// Два колеса (popup и HUD): свои состояния и фокус.
#[test]
fn two_wheels_independent() {
    let rig = Rig::new(SCREEN).warmed_up();
    let (sa, sb) = (
        RefCell::<RadialState>::default(),
        RefCell::<RadialState>::default(),
    );
    let (ea, eb) = (
        RefCell::<Vec<RadialEvent<u32>>>::default(),
        RefCell::<Vec<RadialEvent<u32>>>::default(),
    );
    let (at_a, at_b) = (pos2(250.0, 320.0), pos2(750.0, 320.0));
    let mut f = |ui: &mut Ui| {
        let ctx = ui.ctx().clone();
        let a = Wheel::new("a").style(style()).animate(false).show_popup(
            &ctx,
            at_a,
            true,
            &model(None),
            &mut sa.borrow_mut(),
        );
        ea.borrow_mut().extend(a.events);
        let b = Wheel::new("b")
            .style(style())
            .animate(false)
            .anchor(at_b)
            .show_hud(
                &ctx,
                Id::unique("hud-b"),
                &model(None),
                &mut sb.borrow_mut(),
            );
        eb.borrow_mut().extend(b.events);
    };
    for _ in 0..4 {
        rig.frame(vec![], &mut f);
    }
    ea.borrow_mut().clear();
    eb.borrow_mut().clear();
    rig.frame(vec![Event::PointerMoved(sector_at(at_b, 1))], &mut f);
    rig.frame(ev::click(sector_at(at_b, 1), M), &mut f);
    rig.frame(vec![], &mut f);
    assert_eq!(actions(&eb.borrow()), [1], "HUD: свой клик");
    assert!(actions(&ea.borrow()).is_empty(), "popup не затронут");
    eb.borrow_mut().clear();
    // Выбор в HUD не трогает состояние popup, и наоборот.
    let sel_b = sb.borrow().selected;
    rig.frame(vec![Event::PointerMoved(sector_at(at_a, 3))], &mut f);
    rig.frame(ev::click(sector_at(at_a, 3), M), &mut f);
    rig.frame(vec![], &mut f);
    assert_eq!(actions(&ea.borrow()), [3]);
    assert_eq!(sb.borrow().selected, sel_b);
    assert!(actions(&eb.borrow()).is_empty());
    let _ = (AWAY, Key::Escape, PointerButton::Primary);
}

// ---------------------------------------------------------------------------
// Жест «нажал — смахнул — отпустил» (Task 17, R-W7–R-W9).

const RIGHT: PointerButton = PointerButton::Secondary;

fn button(p: Pos2, b: PointerButton, pressed: bool) -> Vec<Event> {
    vec![Event::PointerMoved(p), ev::pointer_button(p, b, pressed, M)]
}

/// Угол оси плитки `j` из `n` у сектора `k`.
fn tile_angle(k: usize, j: usize, n: usize) -> f32 {
    let w = wedge(n);
    axis(k) - 0.5 * w + w / n as f32 * (j as f32 + 0.5)
}

impl Scene {
    /// Сцена-popup: приложение открывает колесо нажатием правой кнопки на мире
    /// (в кадре нажатия), центр — точка нажатия.
    fn gesture_scene(cfg: Cfg) -> Self {
        let s = Self::new(cfg);
        s.open_on_press.set(true);
        s.settle();
        s
    }

    /// Нажатие правой кнопкой в `p`: колесо открывается этим кадром.
    fn press(&self, p: Pos2) -> FrameOutput {
        self.frame(vec![Event::PointerMoved(p)]);
        self.take();
        self.frame(button(p, RIGHT, true))
    }

    fn mv(&self, p: Pos2) -> FrameOutput {
        self.frame(vec![Event::PointerMoved(p)])
    }

    /// Движение по прямой к `to` за `steps` кадров; вывод последнего.
    fn swipe(&self, from: Pos2, to: Pos2, steps: usize) -> FrameOutput {
        let mut out = self.mv(from);
        for i in 1..=steps {
            out = self.mv(from + (to - from) * (i as f32 / steps as f32));
        }
        out
    }

    fn release(&self, p: Pos2) -> Vec<RadialEvent<u32>> {
        self.frame(button(p, RIGHT, false));
        self.frame(vec![]);
        self.take()
    }

    /// Контроль: тот же смах к сектору 4 без отмен выбирает узел 4 (иначе
    /// тест отмены проходил бы и без жеста).
    fn baseline_selects(cfg: Cfg) {
        let s = Scene::gesture_scene(cfg);
        s.press(C);
        s.swipe(C, sector_at(C, 4), 5);
        let evs = s.release(sector_at(C, 4));
        assert_eq!(actions(&evs), [4], "контроль без отмены: {evs:?}");
    }

    fn named_in_hub(out: &FrameOutput, text: &str) -> bool {
        text_rects(out, text)
            .iter()
            .any(|r| hub_rect(C).contains_rect(*r))
    }
}

/// W1: нажатие правой кнопкой по миру, приложение в том же кадре открывает
/// колесо, смах к сектору 4, отпускание — `Action` узла 4 и `Closed`, мир
/// клика не получил.
#[test]
fn gesture_press_swipe_release_selects_without_second_click() {
    let s = Scene::gesture_scene(Cfg::default());
    s.press(C);
    assert!(s.open.get(), "кадр нажатия открыл колесо");
    s.swipe(C, sector_at(C, 4), 6);
    let evs = s.release(sector_at(C, 4));
    assert_eq!(actions(&evs), [4], "{evs:?}");
    assert_eq!(closed(&evs), 1, "{evs:?}");
    assert!(!s.seen.borrow().canvas_clicked, "второго клика нет");
}

/// Колесо скрыли посреди жеста (вкладка ушла, док-панель закрыта), кнопку
/// отпустили без него, затем колесо показали снова: отпускание, которого
/// колесо не видело, ничего не выбирает (раньше — `Action` и `Closed` в
/// первом кадре возврата; нашёл прогон жизни вкладок `tests/stress.rs`).
#[test]
fn gesture_hidden_mid_swipe_does_not_select_on_return() {
    Scene::baseline_selects(Cfg::default());
    let s = Scene::gesture_scene(Cfg::default());
    s.press(C);
    s.swipe(C, sector_at(C, 4), 5);
    // Скрыто: кадры без колеса, отпускание — в них.
    let to = sector_at(C, 4);
    let _ = s.rig.frame(vec![], |_| {});
    let _ = s.rig.frame(button(to, RIGHT, false), |_| {});
    let _ = s.rig.frame(vec![], |_| {});
    s.take();
    for _ in 0..3 {
        s.frame(vec![]);
    }
    let evs = s.take();
    assert!(actions(&evs).is_empty() && closed(&evs) == 0, "{evs:?}");
    assert!(s.open.get(), "колесо осталось открытым");
}

/// W1, W3: смах через сектор 2 к его плитке 1 — событие ребёнка; смах дальше
/// за `K1` в клине — тот же ребёнок.
#[test]
fn gesture_swipe_into_tile_selects_child() {
    for far in [false, true] {
        let s = Scene::gesture_scene(Cfg::default());
        s.press(C);
        s.mv(sector_at(C, 2));
        let a = tile_angle(2, 1, 3);
        let to = if far {
            C + u(a) * (K1 + 60.0)
        } else {
            tile_at(C, 2, 1, 3)
        };
        s.swipe(sector_at(C, 2), to, 5);
        let evs = s.release(to);
        assert_eq!(actions(&evs), [101], "far={far}: {evs:?}");
    }
}

/// R-W7: отпускание на секторе с детьми без выбранного ребёнка (плитки
/// открыты, указатель на самом секторе) — без действия: событий нет, popup
/// открыт; следующий смах в плитку выбирает ребёнка.
#[test]
fn gesture_release_on_parent_sector_keeps_open() {
    let s = Scene::gesture_scene(Cfg::default());
    s.press(C);
    s.swipe(C, sector_at(C, 2), 6);
    let evs = s.release(sector_at(C, 2));
    assert!(actions(&evs).is_empty(), "{evs:?}");
    assert_eq!(closed(&evs), 0, "popup остался открытым: {evs:?}");
    assert!(s.open.get(), "колесо открыто");
    let evs = s.click(tile_at(C, 2, 1, 3));
    assert_eq!(actions(&evs), [101], "дальше — щелчком: {evs:?}");
}

/// W2: отпускание без сдвига — колесо открыто, событий нет; следующий клик по
/// сектору — выбор.
#[test]
fn release_without_move_stays_open_click_mode() {
    let s = Scene::gesture_scene(Cfg::default());
    s.press(C);
    let evs = s.release(C);
    assert!(evs.is_empty(), "{evs:?}");
    assert!(s.open.get(), "колесо осталось открытым");
    let evs = s.click(sector_at(C, 4));
    assert_eq!(actions(&evs), [4], "{evs:?}");
}

/// W2 + W5: колесо открыто нажатием, отпущено без сдвига (режим «щелчком»)
/// — клавиатура работает: egui снимает фокус с хаба «кликом мимо» в кадре
/// отпускания (`SurrenderFocusOn::Clicks`, egui-0.37.0 `context.rs:1844`,
/// хаб не наведён, пока тягу держит площадь жеста) — колесо возвращает его.
/// Найдено приёмкой в окне: цифры и стрелки после открытия не действовали.
#[test]
fn keyboard_works_after_still_release() {
    let s = Scene::gesture_scene(Cfg::default());
    s.press(C);
    let evs = s.release(C);
    assert!(evs.is_empty(), "{evs:?}");
    s.frame(ev::key(Key::Num4, M));
    s.frame(vec![]);
    let evs = s.take();
    assert_eq!(actions(&evs), [3], "цифра 4 — место 3 (R-W8): {evs:?}");
}

/// Q2: отпускание в центре после смаха — отмена и закрытие popup, без
/// действия; отпускание в центре без смаха (выше) — не закрывает.
#[test]
fn release_at_centre_after_swipe_cancels_and_closes() {
    let s = Scene::gesture_scene(Cfg::default());
    s.press(C);
    s.swipe(C, sector_at(C, 4), 5);
    s.swipe(sector_at(C, 4), C + vec2(4.0, 0.0), 5);
    let evs = s.release(C + vec2(4.0, 0.0));
    assert!(actions(&evs).is_empty(), "{evs:?}");
    assert_eq!(closed(&evs), 1, "popup закрыт: {evs:?}");
}

/// W3: уход за обод между секторами 2 и 3 в пределах `R1 + 90` — горячий
/// остаётся 2; дальше гистерезиса — нет.
#[test]
fn gesture_hysteresis_beyond_rim() {
    let s = Scene::gesture_scene(Cfg::default());
    s.press(C);
    s.swipe(C, sector_at(C, 2), 4);
    let near = C + u(axis(2) + 30.0) * 200.0;
    let out = s.swipe(sector_at(C, 2), near, 4);
    assert!(
        Scene::named_in_hub(&out, "Узел 2"),
        "горячий 2 держится за ободом: {:?}",
        out.texts()
    );
    let far = C + u(axis(2) + 30.0) * 240.0;
    let out = s.swipe(near, far, 3);
    assert!(
        !Scene::named_in_hub(&out, "Узел 2"),
        "дальше R1 + 90 горячего нет: {:?}",
        out.texts()
    );
}

/// W6: Esc во время жеста — без действия (и `Closed` у popup).
#[test]
fn escape_cancels_gesture() {
    Scene::baseline_selects(Cfg::default());
    let s = Scene::gesture_scene(Cfg::default());
    s.press(C);
    s.swipe(C, sector_at(C, 4), 5);
    s.take();
    s.frame(ev::key(Key::Escape, M));
    let evs = s.take();
    assert_eq!(closed(&evs), 1, "Esc закрыл popup: {evs:?}");
    let evs = s.release(sector_at(C, 4));
    assert!(actions(&evs).is_empty(), "{evs:?}");
}

/// Потеря фокуса окна и уход указателя отменяют жест без действия.
#[test]
fn focus_lost_cancels_gesture() {
    Scene::baseline_selects(Cfg::default());
    let s = Scene::gesture_scene(Cfg::default());
    s.press(C);
    s.swipe(C, sector_at(C, 4), 5);
    s.rig.set_focused(false);
    s.frame(vec![]);
    s.rig.set_focused(true);
    let evs = s.release(sector_at(C, 4));
    assert!(actions(&evs).is_empty(), "{evs:?}");
    assert!(s.open.get(), "потеря фокуса не закрывает");
}

const FOCUS_LOSSES: [FocusLoss; 3] = [
    FocusLoss::KeepOpen,
    FocusLoss::CloseMidGesture,
    FocusLoss::Close,
];

/// `FocusLoss`, жест popup: при любом значении жест отменён без действия
/// (ни в кадре потери, ни при отпускании после возврата фокуса); закрывают
/// `CloseMidGesture` и `Close` — ровно одним `Closed`.
#[test]
fn focus_loss_mid_gesture_per_variant() {
    for fl in FOCUS_LOSSES {
        let cfg = Cfg {
            focus_loss: fl,
            ..Cfg::default()
        };
        Scene::baseline_selects(cfg.clone());
        let s = Scene::gesture_scene(cfg);
        s.press(C);
        s.swipe(C, sector_at(C, 4), 5);
        s.take();
        s.rig.set_focused(false);
        s.frame(vec![]);
        s.frame(vec![]);
        let evs = s.take();
        assert!(actions(&evs).is_empty(), "{fl:?}: {evs:?}");
        let close = fl != FocusLoss::KeepOpen;
        assert_eq!(closed(&evs), usize::from(close), "{fl:?}: {evs:?}");
        assert_eq!(s.open.get(), !close, "{fl:?}");
        s.rig.set_focused(true);
        let evs = s.release(sector_at(C, 4));
        assert!(actions(&evs).is_empty(), "{fl:?}: {evs:?}");
        assert_eq!(closed(&evs), 0, "{fl:?}: повторного Closed нет: {evs:?}");
        if !close {
            // Колесо ждёт в режиме «щелчком».
            let evs = s.click(sector_at(C, 4));
            assert_eq!(actions(&evs), [4], "{fl:?}: {evs:?}");
        }
    }
}

/// `FocusLoss`, режим «щелчком» (жеста нет, дети сектора раскрыты
/// наведением): закрывает только `Close`, без команды; возврат фокуса и
/// новые кадры повторного `Closed` не дают.
#[test]
fn focus_loss_click_mode_per_variant() {
    for fl in FOCUS_LOSSES {
        let s = Scene::new(Cfg {
            focus_loss: fl,
            ..Cfg::default()
        });
        s.open.set(true);
        s.settle();
        s.hover(sector_at(C, 2));
        s.take();
        s.rig.set_focused(false);
        s.frame(vec![]);
        s.frame(vec![]);
        let evs = s.take();
        assert!(actions(&evs).is_empty(), "{fl:?}: {evs:?}");
        let close = fl == FocusLoss::Close;
        assert_eq!(closed(&evs), usize::from(close), "{fl:?}: {evs:?}");
        assert_eq!(s.open.get(), !close, "{fl:?}");
        s.rig.set_focused(true);
        s.settle();
        let evs = s.take();
        assert_eq!(closed(&evs), 0, "{fl:?}: {evs:?}");
    }
}

/// `FocusLoss::Close`: событие `WindowFocused(false)` закрывает и без смены
/// `RawInput::focused` (порядок событий `egui-winit` не гарантирован);
/// popup, открытый в окне **без** фокуса, перехода не видел — не
/// закрывается, а закроется при следующей потере после возврата фокуса.
#[test]
fn focus_loss_close_event_and_unfocused_open() {
    let cfg = Cfg {
        focus_loss: FocusLoss::Close,
        ..Cfg::default()
    };
    let s = Scene::new(cfg.clone());
    s.open.set(true);
    s.settle();
    s.frame(vec![Event::WindowFocused(false)]);
    let evs = s.take();
    assert_eq!(closed(&evs), 1, "{evs:?}");

    let s = Scene::new(cfg);
    s.rig.set_focused(false);
    s.settle();
    s.open.set(true);
    s.settle();
    let evs = s.take();
    assert_eq!(closed(&evs), 0, "открыт без фокуса: {evs:?}");
    assert!(s.open.get());
    s.rig.set_focused(true);
    s.frame(vec![]);
    s.rig.set_focused(false);
    s.frame(vec![]);
    let evs = s.take();
    assert_eq!(closed(&evs), 1, "{evs:?}");
}

/// `FocusLoss` у `show_hud` и `show_in`: закрывать нечего — `Closed` нет
/// при любом значении, жест с собственного сектора отменён без действия,
/// после возврата фокуса новый жест выбирает (колесо не «залипло»).
#[test]
fn focus_loss_hud_and_inline_cancel_gesture_only() {
    for mode in [Mode::Hud, Mode::In] {
        for fl in FOCUS_LOSSES {
            let s = Scene::new(Cfg {
                mode,
                focus_loss: fl,
                ..Cfg::default()
            });
            s.settle();
            let p0 = sector_at(C, 2);
            let to = tile_at(C, 2, 1, 3);
            let gesture = |s: &Scene| {
                s.mv(p0);
                s.mv(p0);
                s.take();
                s.frame(ev::press(p0, M));
                for i in 1..=6 {
                    s.mv(p0 + (to - p0) * (i as f32 / 6.0));
                }
            };
            gesture(&s);
            s.rig.set_focused(false);
            s.frame(vec![]);
            s.rig.set_focused(true);
            s.frame(ev::release(to, M));
            s.frame(vec![]);
            let evs = s.take();
            assert!(actions(&evs).is_empty(), "{fl:?}: {evs:?}");
            assert_eq!(closed(&evs), 0, "{fl:?}: {evs:?}");
            gesture(&s);
            s.frame(ev::release(to, M));
            s.frame(vec![]);
            let evs = s.take();
            assert_eq!(actions(&evs), [101], "{fl:?}: после возврата: {evs:?}");
        }
    }
}

#[test]
fn pointer_gone_cancels_gesture() {
    Scene::baseline_selects(Cfg::default());
    let s = Scene::gesture_scene(Cfg::default());
    s.press(C);
    s.swipe(C, sector_at(C, 4), 5);
    s.frame(vec![Event::PointerGone]);
    let evs = s.release(sector_at(C, 4));
    assert!(actions(&evs).is_empty(), "{evs:?}");
    assert!(s.open.get());
}

// Касание (NEXT.md, п. 2): `egui-winit` на тап шлёт `Event::Touch`,
// `PointerMoved` + нажатие основной кнопки, а на конец — отпускание и
// `PointerGone` (часто одним кадром). Те же последовательности — `ev::touch_*`.

/// Смах пальцем из `from` в `to` за `steps` кадров (после начала касания).
fn touch_swipe(s: &Scene, from: Pos2, to: Pos2, steps: usize) {
    for i in 1..=steps {
        s.frame(ev::touch_move(
            from + (to - from) * (i as f32 / steps as f32),
        ));
    }
}

/// Жест пальцем: касание по миру открывает колесо, смах к сектору 4,
/// конец касания (отпускание + `PointerGone` в одном кадре) выбирает узел 4.
#[test]
fn touch_gesture_press_swipe_release_selects() {
    let s = Scene::gesture_scene(Cfg::default());
    s.frame(ev::touch_start(C, M));
    assert!(s.open.get(), "касание открыло колесо");
    touch_swipe(&s, C, sector_at(C, 4), 6);
    s.frame(ev::touch_end(sector_at(C, 4), M));
    s.frame(vec![]);
    let evs = s.take();
    assert_eq!(actions(&evs), [4], "{evs:?}");
    assert_eq!(closed(&evs), 1, "{evs:?}");
    assert!(!s.seen.borrow().canvas_clicked, "второго клика мира нет");
}

/// Жест пальцем в плитку ребёнка: событие ребёнка при конце касания.
#[test]
fn touch_gesture_into_tile_selects_child() {
    let s = Scene::gesture_scene(Cfg::default());
    s.frame(ev::touch_start(C, M));
    touch_swipe(&s, C, sector_at(C, 2), 5);
    let to = tile_at(C, 2, 1, 3);
    touch_swipe(&s, sector_at(C, 2), to, 5);
    s.frame(ev::touch_end(to, M));
    s.frame(vec![]);
    let evs = s.take();
    assert_eq!(actions(&evs), [101], "{evs:?}");
}

/// Касание-отмена (`TouchPhase::Cancel`: только `PointerGone`, без
/// отпускания) посреди жеста не выбирает узел.
#[test]
fn touch_cancel_mid_gesture_does_not_select() {
    let s = Scene::gesture_scene(Cfg::default());
    s.frame(ev::touch_start(C, M));
    touch_swipe(&s, C, sector_at(C, 4), 5);
    s.frame(vec![Event::PointerGone]);
    s.frame(vec![]);
    let evs = s.take();
    assert!(actions(&evs).is_empty(), "{evs:?}");
}

/// Тап по открытому колесу (режим «щелчком»): нажатие и конец касания в
/// разных кадрах и в одном — выбор сектора, один раз.
#[test]
fn touch_tap_in_click_mode_selects_sector() {
    for same_frame in [false, true] {
        let s = Scene::new(Cfg {
            mode: Mode::Popup,
            ..Cfg::default()
        });
        s.open.set(true);
        s.settle();
        let p = sector_at(C, 4);
        s.frame(vec![Event::PointerMoved(p)]);
        s.take();
        if same_frame {
            s.frame(ev::tap(p, M));
        } else {
            s.frame(ev::touch_start(p, M));
            s.frame(ev::touch_end(p, M));
        }
        s.frame(vec![]);
        let evs = s.take();
        assert_eq!(actions(&evs), [4], "same_frame={same_frame}: {evs:?}");
    }
}

/// Тап по миру открывает колесо, палец убран без смаха — колесо открыто
/// (режим «щелчком»), следующий тап по сектору выбирает его.
#[test]
fn touch_tap_opens_then_second_tap_selects() {
    let s = Scene::gesture_scene(Cfg::default());
    s.frame(ev::touch_start(C, M));
    s.frame(ev::touch_end(C, M));
    s.frame(vec![]);
    let evs = s.take();
    assert!(evs.is_empty(), "{evs:?}");
    assert!(s.open.get(), "колесо осталось открытым");
    let p = sector_at(C, 4);
    s.frame(ev::touch_start(p, M));
    s.frame(ev::touch_end(p, M));
    s.frame(vec![]);
    let evs = s.take();
    assert_eq!(actions(&evs), [4], "{evs:?}");
}

/// W8: холст `CLICK | DRAG` и `ScrollArea` под колесом не тянутся весь жест;
/// после жеста со сдвигом клика мира нет.
#[test]
fn world_not_panned_during_gesture() {
    for scroll in [false, true] {
        let s = Scene::gesture_scene(Cfg {
            scroll_world: scroll,
            ..Cfg::default()
        });
        s.press(C);
        let mut frames = vec![s.mv(sector_at(C, 4))];
        for i in 1..=8 {
            frames.push(s.mv(C + vec2(0.0, 10.0 * i as f32)));
            let seen = s.seen.borrow();
            assert!(!seen.last_dragged, "scroll={scroll} кадр {i}: мир тянется");
            assert_eq!(seen.scroll_offset, Vec2::ZERO, "scroll={scroll} кадр {i}");
        }
        let _ = frames;
        s.release(sector_at(C, 4));
        let seen = s.seen.borrow();
        assert!(!seen.canvas_dragged, "scroll={scroll}");
        assert!(!seen.canvas_clicked, "scroll={scroll}: клика мира нет");
        assert_eq!(seen.scroll_offset, Vec2::ZERO, "scroll={scroll}");
    }
}

/// R-W9: отпускание без сдвига — холст получает клик (egui решил его до
/// колеса), но в этом кадре `pointer_over` истинен — мир обязан его
/// игнорировать.
#[test]
fn world_click_after_still_release_is_flagged() {
    let s = Scene::gesture_scene(Cfg::default());
    s.press(C);
    s.frame(button(C, RIGHT, false));
    let seen = s.seen.borrow();
    assert!(seen.last_over, "в кадре отпускания pointer_over истинен");
    // Если холст получил клик — он помечен; иначе утверждение «клика нет».
    assert!(
        !seen.last_clicked || seen.last_over,
        "клик мира без пометки pointer_over"
    );
}

/// Review Focus 2: колесо открыто без зажатой кнопки (горячая клавиша):
/// режим «щелчком», без жеста и без действия.
#[test]
fn open_without_button_is_click_mode() {
    let s = Scene::new(Cfg::default());
    s.open.set(true);
    s.settle();
    s.mv(AWAY);
    assert!(s.take().is_empty());
    assert!(
        !s.seen.borrow().last_over,
        "жеста нет: pointer_over ложен вне колеса"
    );
    let evs = s.click(sector_at(C, 4));
    assert_eq!(actions(&evs), [4], "{evs:?}");
}

/// Review Focus 2: нажатие и отпускание в одном кадре — кнопки уже нет,
/// режим «щелчком»; мир получил свой клик этого кадра.
#[test]
fn press_release_same_frame_is_click_mode() {
    let s = Scene::gesture_scene(Cfg::default());
    s.mv(C);
    s.take();
    s.frame(ev::right_click(C, M));
    assert!(s.open.get(), "колесо открылось кадром нажатия");
    assert!(s.take().is_empty(), "действия нет");
    s.frame(vec![]);
    assert!(s.open.get());
    let evs = s.click(sector_at(C, 4));
    assert_eq!(actions(&evs), [4], "{evs:?}");
}

/// Review Focus 5: модель изменилась посреди жеста (узлов стало меньше) —
/// отпускание без действия; приложение закрыло popup — тоже; затем простой.
#[test]
fn model_change_mid_gesture_cancels() {
    Scene::baseline_selects(Cfg::default());
    let s = Scene::gesture_scene(Cfg::default());
    s.press(C);
    s.swipe(C, sector_at(C, 4), 5);
    s.cfg.borrow_mut().nodes = 5;
    s.frame(vec![]);
    let evs = s.release(sector_at(C, 4));
    assert!(actions(&evs).is_empty(), "модель сменилась: {evs:?}");
    assert!(s.open.get(), "popup остался открытым");

    let s = Scene::gesture_scene(Cfg::default());
    s.press(C);
    s.swipe(C, sector_at(C, 4), 5);
    s.open.set(false);
    s.frame(vec![]);
    let evs = s.release(sector_at(C, 4));
    assert!(actions(&evs).is_empty(), "popup закрыт: {evs:?}");
    for _ in 0..3 {
        s.frame(vec![]);
    }
    assert_eq!(
        s.frame(vec![]).repaint_delay(),
        std::time::Duration::MAX,
        "после жеста — простой"
    );
}

/// Review Focus 4: смена фильтра посреди жеста — цель по геометрии кадра,
/// страница детей не переходит до отпускания.
#[test]
fn filter_in_wheel_does_not_retarget_gesture() {
    let s = Scene::gesture_scene(Cfg {
        kids5: 10,
        ..Cfg::default()
    });
    s.press(C);
    s.swipe(C, sector_at(C, 5), 4);
    // Совпадение у ребёнка 8 (вторая страница детей): без заморозки страница
    // детей перешла бы, и первая плитка стала бы ребёнком 6.
    *s.filter.borrow_mut() = "Ребёнок 8".to_owned();
    s.frame(vec![]);
    let to = tile_at(C, 5, 0, 7);
    s.swipe(sector_at(C, 5), to, 4);
    let evs = s.release(to);
    assert_eq!(
        actions(&evs),
        [500],
        "первая плитка первой страницы: {evs:?}"
    );
}

/// Узел с `hold_to_confirm`: отпускание жеста над ним — без действия,
/// колесо открыто.
#[test]
fn hold_node_not_fired_by_gesture() {
    Scene::baseline_selects(Cfg::default());
    let s = Scene::gesture_scene(Cfg {
        hold4: true,
        ..Cfg::default()
    });
    s.press(C);
    s.swipe(C, sector_at(C, 4), 5);
    let evs = s.release(sector_at(C, 4));
    assert!(actions(&evs).is_empty(), "{evs:?}");
    assert_eq!(closed(&evs), 0, "{evs:?}");
    assert!(s.open.get());
}

/// HUD: нажатие на своём секторе и смах к плитке — выбор; мир не тянется.
#[test]
fn hud_wheel_gesture_from_own_sector() {
    let s = Scene::new(Cfg {
        mode: Mode::Hud,
        ..Cfg::default()
    });
    s.settle();
    let p0 = sector_at(C, 2);
    s.mv(p0);
    s.mv(p0);
    s.take();
    s.frame(ev::press(p0, M));
    let to = tile_at(C, 2, 1, 3);
    for i in 1..=6 {
        s.mv(p0 + (to - p0) * (i as f32 / 6.0));
        assert!(!s.seen.borrow().last_dragged, "мир не тянется, шаг {i}");
        assert!(s.seen.borrow().last_over, "pointer_over в жесте, шаг {i}");
    }
    s.frame(ev::release(to, M));
    s.frame(vec![]);
    let evs = s.take();
    assert_eq!(actions(&evs), [101], "{evs:?}");
    assert!(!s.seen.borrow().canvas_clicked);
}

/// HUD, палец: касание своего сектора, смах к плитке, конец касания
/// (отпускание + `PointerGone`) — выбор ребёнка; мир не тянется.
#[test]
fn touch_hud_wheel_gesture_from_own_sector() {
    let s = Scene::new(Cfg {
        mode: Mode::Hud,
        ..Cfg::default()
    });
    s.settle();
    let p0 = sector_at(C, 2);
    s.mv(p0);
    s.mv(p0);
    s.take();
    s.frame(ev::touch_start(p0, M));
    let to = tile_at(C, 2, 1, 3);
    touch_swipe(&s, p0, to, 6);
    assert!(!s.seen.borrow().last_dragged, "мир не тянется");
    s.frame(ev::touch_end(to, M));
    s.frame(vec![]);
    let evs = s.take();
    assert_eq!(actions(&evs), [101], "{evs:?}");
    assert!(!s.seen.borrow().canvas_clicked);
}

/// Порог жеста — в pt панели: под слоем HUD с масштабом 2 смах на 30 pt
/// панели (60 экранных) короче `WHEEL_GESTURE_MIN = 50` — отпускание без
/// выбора; смах на 60 pt панели — выбор (контроль).
#[test]
fn gesture_threshold_in_panel_points_under_scaled_layer() {
    let s_k = 2.0;
    for (moved, want) in [(60.0, vec![4]), (30.0, vec![])] {
        let s = Scene::new(Cfg {
            mode: Mode::Hud,
            layer_scale: s_k,
            ..Cfg::default()
        });
        s.settle();
        // Экранная точка панельного смещения `r` вниз от центра (сектор 4).
        let at = |r: f32| C + vec2(0.0, s_k * r);
        let p0 = at(70.0);
        s.mv(p0);
        s.mv(p0);
        s.take();
        s.frame(ev::press(p0, M));
        let to = at(70.0 + moved);
        for i in 1..=6 {
            s.mv(p0 + (to - p0) * (i as f32 / 6.0));
        }
        s.frame(ev::release(to, M));
        s.frame(vec![]);
        let evs = s.take();
        assert_eq!(actions(&evs), want, "смах {moved} pt панели: {evs:?}");
    }
}

/// Колесо открыто горячей клавишей, когда кнопка уже зажата (нажата раньше
/// и далеко): жест начинается от точки указателя в кадре открытия, а не от
/// старого `press_origin` egui. Отпускание на месте — режим «щелчком» без
/// действия; смах от точки открытия — выбор (контроль).
#[test]
fn hotkey_open_with_held_button_starts_gesture_at_open_point() {
    for swipe in [false, true] {
        let s = Scene::new(Cfg::default());
        s.settle();
        s.mv(AWAY);
        s.frame(button(AWAY, RIGHT, true));
        let open_at = C + vec2(0.0, 20.0);
        s.swipe(AWAY, open_at, 4);
        s.take();
        // Горячая клавиша: приложение открывает колесо при зажатой кнопке.
        s.open.set(true);
        s.mv(open_at);
        assert!(s.open.get());
        let end = if swipe { sector_at(C, 4) } else { open_at };
        if swipe {
            s.swipe(open_at, end, 5);
        }
        let evs = s.release(end);
        if swipe {
            assert_eq!(actions(&evs), [4], "смах от точки открытия: {evs:?}");
        } else {
            assert!(
                actions(&evs).is_empty(),
                "без сдвига — без действия: {evs:?}"
            );
            assert!(s.open.get(), "колесо осталось открытым (режим «щелчком»)");
            let evs = s.click(sector_at(C, 4));
            assert_eq!(actions(&evs), [4], "затем щелчок: {evs:?}");
        }
    }
}

/// Пассивный ввод: наведение egui другого виджета (кнопка мира) во время
/// жеста не меняется, `pointer_over` истинен, колесо мыши миру не уходит.
#[test]
fn passive_input_during_gesture() {
    let s = Scene::gesture_scene(Cfg::default());
    s.press(C);
    // Кнопка мира — в (60, 600); ведём указатель на неё.
    s.swipe(C, pos2(60.0, 600.0), 6);
    {
        let seen = s.seen.borrow();
        assert!(!seen.button_hovered, "наведения на другой виджет нет");
        assert!(seen.last_over, "pointer_over истинен");
    }
    s.frame(vec![ev::wheel(vec2(0.0, 30.0), M)]);
    let seen = s.seen.borrow();
    assert_eq!(seen.last_scroll, Vec2::ZERO, "колесо миру не ушло");
}

// ---------------------------------------------------------------------------
// Выгрузка кадров для просмотра (без окна): `RADIAL_DUMP=<каталог>` пишет
// треугольники, отрезки, прямоугольники и рамки текстов каждого сценария в
// текстовый файл (растеризатор — вне репозитория). Без переменной — ничего.

fn dump(dir: &str, name: &str, out: &FrameOutput) {
    use std::fmt::Write as _;
    let mut s = String::new();
    for sh in out.flat() {
        match sh {
            Shape::Mesh(m) if m.texture_id == TextureId::default() => {
                for t in m.indices.as_chunks::<3>().0 {
                    let v = |i: u32| m.vertices[i as usize];
                    let (a, b, c) = (v(t[0]), v(t[1]), v(t[2]));
                    let col = |v: egui::epaint::Vertex| {
                        let [r, g, bl, al] = v.color.to_array();
                        format!("{r} {g} {bl} {al}")
                    };
                    let _ = writeln!(
                        s,
                        "T {} {} {} {} {} {} | {} | {} | {}",
                        a.pos.x,
                        a.pos.y,
                        b.pos.x,
                        b.pos.y,
                        c.pos.x,
                        c.pos.y,
                        col(a),
                        col(b),
                        col(c)
                    );
                }
            }
            Shape::LineSegment { points, stroke } => {
                let [r, g, b, a] = stroke.color.to_array();
                let _ = writeln!(
                    s,
                    "L {} {} {} {} {} {r} {g} {b} {a}",
                    points[0].x, points[0].y, points[1].x, points[1].y, stroke.width
                );
            }
            Shape::Rect(r) => {
                let [cr, cg, cb, ca] = r.fill.to_array();
                let [sr, sg, sb, sa] = r.stroke.color.to_array();
                let _ = writeln!(
                    s,
                    "R {} {} {} {} {cr} {cg} {cb} {ca} {sr} {sg} {sb} {sa} {}",
                    r.rect.min.x, r.rect.min.y, r.rect.max.x, r.rect.max.y, r.stroke.width
                );
            }
            _ => {}
        }
    }
    for t in out.text_hits() {
        let r = t.galley.rect.translate(t.pos.to_vec2());
        let [cr, cg, cb, _] = t.color.to_array();
        let _ = writeln!(
            s,
            "X {} {} {} {} {cr} {cg} {cb} {}",
            r.min.x,
            r.min.y,
            r.max.x,
            r.max.y,
            t.text.replace('\n', " ")
        );
    }
    std::fs::create_dir_all(dir).expect("каталог выгрузки");
    std::fs::write(format!("{dir}/{name}.txt"), s).expect("запись выгрузки");
}

type DumpScene = (&'static str, Cfg, Vec<Pos2>, Option<Pos2>);

#[test]
fn dump_scenes() {
    let Ok(dir) = std::env::var("RADIAL_DUMP") else {
        return;
    };
    let call = |at| Cfg {
        children: ChildrenStyle::Callouts,
        at,
        ..Cfg::default()
    };
    let scenes: Vec<DumpScene> = vec![
        ("rest", Cfg::default(), vec![], None),
        (
            "hover_s2_tiles3",
            Cfg::default(),
            vec![sector_at(C, 2)],
            None,
        ),
        (
            "hover_s5_tiles7",
            Cfg::default(),
            vec![sector_at(C, 5)],
            None,
        ),
        (
            "hover_tile",
            Cfg::default(),
            vec![sector_at(C, 2), tile_at(C, 2, 1, 3)],
            None,
        ),
        ("callouts_right", call(C), vec![sector_at(C, 2)], None),
        ("callouts_left", call(C), vec![sector_at(C, 5)], None),
        (
            "corner",
            Cfg {
                at: pos2(10.0, 10.0),
                ..Cfg::default()
            },
            vec![],
            Some(sector_at(pos2(182.0, 182.0), 2)),
        ),
        (
            "progress_badge",
            Cfg {
                progress: Some(0.6),
                labels: Labels::Always,
                ..Cfg::default()
            },
            vec![sector_at(C, 3)],
            None,
        ),
        (
            "hud",
            Cfg {
                mode: Mode::Hud,
                ..Cfg::default()
            },
            vec![sector_at(C, 5)],
            None,
        ),
    ];
    for (name, cfg, hovers, last) in scenes {
        let s = Scene::new(cfg);
        s.open.set(true);
        s.settle();
        let mut out = s.frame(vec![]);
        for h in hovers {
            out = s.hover(h);
        }
        if let Some(p) = last {
            out = s.hover(p);
        }
        dump(&dir, name, &out);
    }
}

/// Выгрузка середины жеста (см. `dump_scenes`): на секторе, на плитке, за
/// ободом (гистерезис) и после выбора (колесо закрыто).
#[test]
fn dump_gesture_scenes() {
    let Ok(dir) = std::env::var("RADIAL_DUMP") else {
        return;
    };
    let s = Scene::gesture_scene(Cfg::default());
    s.press(C);
    let out = s.swipe(C, sector_at(C, 2), 4);
    dump(&dir, "g_sector", &out);
    let out = s.swipe(sector_at(C, 2), tile_at(C, 2, 1, 3), 4);
    dump(&dir, "g_tile", &out);
    let out = s.swipe(tile_at(C, 2, 1, 3), C + u(axis(2) + 30.0) * 200.0, 4);
    dump(&dir, "g_rim", &out);
    let out = s.swipe(C + u(axis(2) + 30.0) * 200.0, tile_at(C, 2, 1, 3), 4);
    s.release(tile_at(C, 2, 1, 3));
    let out2 = s.frame(vec![]);
    dump(&dir, "g_after", &out2);
    let _ = out;
}

/// Колесо открыто тем же кадром, в котором указатель встал на сектор (у
/// движка ещё нет кадра): указатель не «съеден», плитки сектора открываются
/// без нового движения, клик по плитке — действие ребёнка, а не «снаружи».
#[test]
fn open_and_pointer_in_same_frame_opens_tiles() {
    for settle_after in [false, true] {
        let s = Scene::new(Cfg::default());
        s.settle();
        s.open.set(true);
        s.frame(vec![Event::PointerMoved(sector_at(C, 2))]);
        s.frame(vec![]);
        if settle_after {
            s.settle();
        }
        s.take();
        let t = tile_at(C, 2, 1, 3);
        s.frame(vec![Event::PointerMoved(t)]);
        s.frame(vec![]);
        s.frame(ev::click(t, M));
        s.frame(vec![]);
        let evs = s.take();
        assert_eq!(actions(&evs), [101], "settle_after={settle_after}: {evs:?}");
    }
}

/// Review Focus 3: окно меньше колеса — колесо сжимается (или центрируется),
/// ни одна вершина, ни один текст (плитки, выноски, центр) не выходит из
/// окна, чисел не конечных нет.
#[test]
fn wheel_in_tiny_host_stays_inside_without_nan() {
    for screen in [vec2(300.0, 260.0), vec2(200.0, 150.0), vec2(120.0, 90.0)] {
        let frame = Rect::from_min_size(Pos2::ZERO, screen).expand(0.5);
        for children in [ChildrenStyle::Tiles, ChildrenStyle::Callouts] {
            for at in [Pos2::ZERO, screen.to_pos2() * 0.5, screen.to_pos2()] {
                let s = Scene::new(Cfg {
                    screen,
                    at,
                    children,
                    kids5: 3,
                    size: Size::default(),
                    ..Cfg::default()
                });
                s.open.set(true);
                s.settle();
                let used = s.seen.borrow().used.expect("кадр");
                assert!(used.is_finite(), "{screen:?} {children:?}: {used:?}");
                let c = used.center();
                for k in 0..8 {
                    for scale in [1.0_f32, 0.75, 0.5, 0.3] {
                        let p = c + u(axis(k)) * (0.5 * (R0 + R1)) * scale;
                        let out = s.hover(p);
                        for m in meshes(&out) {
                            for v in &m.vertices {
                                assert!(
                                    v.pos.x.is_finite() && v.pos.y.is_finite(),
                                    "{screen:?} {children:?} {at:?}: не число"
                                );
                                assert!(
                                    frame.contains(v.pos),
                                    "{screen:?} {children:?} {at:?} сектор {k}: вершина {:?}",
                                    v.pos
                                );
                            }
                        }
                        for t in out.text_hits() {
                            let r = t.galley.rect.translate(t.pos.to_vec2());
                            assert!(
                                frame.contains_rect(r),
                                "{screen:?} {children:?} {at:?} сектор {k}: текст {:?} {r:?}",
                                t.text
                            );
                        }
                    }
                }
            }
        }
    }
}

/// Дети на второй странице: плиток меньше семи — жест целится по числу
/// плиток страницы (4 ребёнка и «ещё…» — 5), а не по первой странице
/// (плитка 0 из 5 — ребёнок 506).
#[test]
fn gesture_on_second_kids_page_targets_by_page_count() {
    let s = Scene::new(Cfg {
        kids5: 10,
        ..Cfg::default()
    });
    s.open.set(true);
    s.settle();
    s.hover(sector_at(C, 5));
    // «Ещё…» — седьмая плитка из семи.
    let evs = s.click(tile_at(C, 5, 6, 7));
    assert!(actions(&evs).is_empty(), "{evs:?}");
    let p0 = sector_at(C, 5);
    let out = s.hover(p0);
    // Плитки подписаны одним значком («Р»): на второй странице их четыре.
    assert_eq!(
        out.texts().iter().filter(|t| t.as_str() == "Р").count(),
        4,
        "вторая страница: {:?}",
        out.texts()
    );
    s.mv(p0);
    s.take();
    s.frame(ev::press(p0, M));
    let to = tile_at(C, 5, 0, 5);
    for i in 1..=6 {
        s.mv(p0 + (to - p0) * (i as f32 / 6.0));
    }
    s.frame(ev::release(to, M));
    s.frame(vec![]);
    let evs = s.take();
    assert_eq!(actions(&evs), [506], "{evs:?}");
}

/// Кадр без кругов, кривых и скруглённых прямоугольников (только прямые;
/// круглые концы прогресса в меше ловит модульный тест `paint::chip`).
fn assert_straight(out: &FrameOutput, case: &str) {
    for s in out.flat() {
        match s {
            Shape::Circle(_)
            | Shape::Ellipse(_)
            | Shape::QuadraticBezier(_)
            | Shape::CubicBezier(_) => panic!("{case}: кривая или круг: {s:?}"),
            Shape::Rect(r) => assert_eq!(
                r.corner_radius,
                egui::CornerRadius::ZERO,
                "{case}: скруглённый прямоугольник {r:?}"
            ),
            _ => {}
        }
    }
}

/// Колесо только прямыми: плитки и выноски детей с прогрессом, бейджами,
/// переключателем и шагом, сектор с прогрессом; в `Tiny` — список строк.
#[test]
fn wheel_draws_no_circles_or_arcs() {
    let model = || {
        let mut r = Radial::new();
        for i in 0..6u32 {
            let mut node = Node::new(format!("Узел {i}"), i).id(("w", i));
            if i == 1 {
                node = node.progress(0.3).badge(Badge::Dot);
            }
            if i == 2 {
                node = node
                    .child(
                        Child::new("Загрузка", 20)
                            .progress(0.6)
                            .badge(Badge::Count(5))
                            .id(("k", 0u32)),
                    )
                    .child(Child::toggle("Флажок", true).id(("k", 1u32)))
                    .child(Child::stepper("Шаг", 2.0, 0.0..=10.0, 1.0).id(("k", 2u32)))
                    .child(
                        Child::gauge("Доля", 0.4)
                            .badge(Badge::Warning)
                            .id(("k", 3u32)),
                    )
                    .child(Child::new("Точка", 24).badge(Badge::Dot).id(("k", 4u32)));
            }
            r.push(node);
        }
        r
    };
    for children in [ChildrenStyle::Tiles, ChildrenStyle::Callouts] {
        // 480 — полный вид; 145 (`k ≈ 0,4`) — `Tiny`, дети списком.
        for side in [480.0, 145.0] {
            let rig = Rig::new(SCREEN).warmed_up();
            let state = RefCell::new(RadialState::default());
            let r = model();
            let rect = Rect::from_center_size(C, Vec2::splat(side));
            let draw = |ui: &mut Ui| {
                Wheel::new("w")
                    .style(style())
                    .children(children)
                    .animate(false)
                    .show_in(ui, rect, &r, &mut state.borrow_mut());
            };
            rig.frame(vec![], draw);
            let k = (side / 364.0).min(1.0);
            let s2 = C + u(axis(2)) * (0.5 * (R0 + R1) * k);
            let mut last = None;
            for p in [C + vec2(0.0, 30.0), s2, s2] {
                let out = rig.frame(vec![Event::PointerMoved(p)], draw);
                let case = format!("{children:?} {side} {p:?}");
                assert_straight(&out, &case);
                last = Some(out);
            }
            let out = last.expect("кадр");
            if side < 200.0 {
                // `Tiny`: дети горячего сектора — списком.
                assert!(out.has_text("Загрузка"), "{children:?}: {:?}", out.texts());
            }
        }
    }
}

/// Отпускание кнопки жеста при зажатой второй кнопке — выбор: жест ждёт
/// только свою кнопку (`any_down` держал его до отпускания обеих).
#[test]
fn gesture_releases_on_own_button_while_other_held() {
    let s = Scene::gesture_scene(Cfg::default());
    s.press(C);
    s.swipe(C, sector_at(C, 4), 3);
    let p = sector_at(C, 4);
    // Посреди жеста зажата и левая кнопка.
    s.frame(button(p, PointerButton::Primary, true));
    s.mv(p);
    s.take();
    s.frame(button(p, RIGHT, false));
    s.frame(vec![]);
    let evs = s.take();
    assert_eq!(
        actions(&evs),
        [4],
        "выбор при отпускании своей кнопки: {evs:?}"
    );
    s.frame(button(p, PointerButton::Primary, false));
    s.frame(vec![]);
    assert!(
        actions(&s.take()).is_empty(),
        "второй кнопкой — не второй выбор"
    );
}

/// AccessKit у колеса (R-W6): раскрытие — горячий сектор, а не
/// `RadialState::open`. `Expand` на секторе с детьми делает его горячим (дети
/// в дереве), `Collapse` снимает горячий (детей нет); `RadialState::open` не
/// меняется.
#[test]
fn wheel_accesskit_expand_collapse_sets_hot_sector() {
    use egui::accesskit::{self, Action, NodeId};
    let rig = Rig::new(SCREEN).with_accesskit().warmed_up();
    let state = RefCell::new(RadialState::default());
    let r = model(None);
    let draw = |ui: &mut Ui| {
        let rect = Rect::from_center_size(C, Vec2::splat(480.0));
        Wheel::new("w").style(style()).animate(false).show_in(
            ui,
            rect,
            &r,
            &mut state.borrow_mut(),
        );
    };
    let node = |out: &FrameOutput, label: &str| -> Option<(NodeId, accesskit::Node)> {
        let update = out.accesskit_update().expect("AccessKit включён");
        update
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .cloned()
    };
    let ak = |target: NodeId, action: Action| {
        Event::AccessKitActionRequest(accesskit::ActionRequest {
            action,
            target_tree: accesskit::TreeId::ROOT,
            target_node: target,
            data: None,
        })
    };
    rig.frame(vec![Event::PointerMoved(AWAY)], draw);
    let out = rig.frame(vec![], draw);
    let (id, n) = node(&out, "Узел 2").expect("сектор 2");
    assert!(n.supports_action(Action::Expand), "Expand объявлен");
    assert!(node(&out, "Дитя 0").is_none(), "дети закрыты");
    rig.frame(vec![ak(id, Action::Expand)], draw);
    rig.frame(vec![], draw);
    let out = rig.frame(vec![], draw);
    assert!(
        node(&out, "Дитя 0").is_some(),
        "Expand: дети горячего сектора"
    );
    let (id, n) = node(&out, "Узел 2").expect("сектор 2");
    assert!(n.supports_action(Action::Collapse), "Collapse объявлен");
    assert_eq!(state.borrow().open, None, "не `RadialState::open`");
    rig.frame(vec![ak(id, Action::Collapse)], draw);
    rig.frame(vec![], draw);
    let out = rig.frame(vec![], draw);
    assert!(node(&out, "Дитя 0").is_none(), "Collapse: горячего нет");
}

/// Колесо с переключателем (сектор 0) и шагом (сектор 1, `wheel_step`):
/// приложение применяет события к своей модели (`on`, `value`).
struct Kinds {
    rig: Rig,
    state: RefCell<RadialState>,
    on: Cell<bool>,
    value: Cell<f32>,
    events: RefCell<Vec<RadialEvent<u32>>>,
}

impl Kinds {
    fn new() -> Self {
        Self {
            rig: Rig::new(SCREEN).warmed_up(),
            state: RefCell::default(),
            on: Cell::new(false),
            value: Cell::new(5.0),
            events: RefCell::default(),
        }
    }

    fn model(&self) -> Radial<'static, u32> {
        Radial::new()
            .node(Node::toggle("Флаг", self.on.get()).id(("t", 0u32)))
            .node(
                Node::stepper("Шаг", self.value.get(), 0.0..=10.0, 1.0)
                    .wheel_step(true)
                    .id(("t", 1u32)),
            )
            .node(Node::new("Три", 2).id(("t", 2u32)))
            .node(Node::new("Четыре", 3).id(("t", 3u32)))
    }

    fn frame(&self, events: Vec<Event>) -> FrameOutput {
        let r = self.model();
        let out = self.rig.frame(events, |ui: &mut Ui| {
            let rect = Rect::from_center_size(C, Vec2::splat(480.0));
            let out = Wheel::new("kinds").style(style()).animate(false).show_in(
                ui,
                rect,
                &r,
                &mut self.state.borrow_mut(),
            );
            self.events.borrow_mut().extend(out.events);
        });
        // Приложение применяет события к модели.
        for e in self.events.borrow().iter() {
            match *e {
                RadialEvent::Toggled { on, .. } => self.on.set(on),
                RadialEvent::Stepped { value, .. } => self.value.set(value),
                _ => {}
            }
        }
        out
    }

    fn take(&self) -> Vec<RadialEvent<u32>> {
        std::mem::take(&mut self.events.borrow_mut())
    }

    fn click(&self, p: Pos2) -> Vec<RadialEvent<u32>> {
        self.frame(vec![Event::PointerMoved(p)]);
        self.take();
        self.frame(ev::click(p, M));
        self.frame(vec![]);
        self.take()
    }
}

fn toggled(evs: &[RadialEvent<u32>]) -> Vec<bool> {
    evs.iter()
        .filter_map(|e| match e {
            RadialEvent::Toggled { on, .. } => Some(*on),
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

/// Переключатель и шаг в колесе: клик по переключателю — `Toggled`, клик по
/// левой/правой половине шага — `−1`/`+1`, колесо мыши над шагом (с
/// `wheel_step`) — шаг; клавиатура: Enter на переключателе, →/← на шаге в
/// фокусе — шаг, а не соседний сектор. Действий (`Action`) нет.
#[test]
fn wheel_toggle_and_stepper_nodes() {
    let s = Kinds::new();
    for _ in 0..3 {
        s.frame(vec![]);
    }
    s.take();
    // Мышь.
    let evs = s.click(sector_at(C, 0));
    assert_eq!(toggled(&evs), [true], "{evs:?}");
    assert!(actions(&evs).is_empty());
    let mid = sector_at(C, 1);
    let evs = s.click(mid + vec2(10.0, 0.0));
    assert_eq!(stepped(&evs), [6.0], "правая половина: {evs:?}");
    let evs = s.click(mid - vec2(10.0, 0.0));
    assert_eq!(stepped(&evs), [5.0], "левая половина: {evs:?}");
    assert!(actions(&evs).is_empty());
    s.frame(vec![Event::PointerMoved(mid)]);
    s.take();
    s.frame(vec![ev::wheel(vec2(0.0, 120.0), M)]);
    let evs = s.take();
    assert_eq!(stepped(&evs), [6.0], "колесо мыши над шагом: {evs:?}");
    // Клавиатура: Tab — в панель, → — сектор 0, Enter — переключить.
    s.frame(vec![Event::PointerMoved(AWAY)]);
    for _ in 0..3 {
        s.frame(vec![]);
    }
    s.take();
    s.frame(ev::key(Key::Tab, M));
    s.frame(ev::key(Key::ArrowRight, M));
    s.frame(vec![]);
    s.take();
    s.frame(ev::key(Key::Enter, M));
    s.frame(vec![]);
    let evs = s.take();
    assert_eq!(toggled(&evs), [false], "Enter на переключателе: {evs:?}");
    // → на переключателе — к шагу; → на шаге — шаг значения.
    s.frame(ev::key(Key::ArrowRight, M));
    s.frame(vec![]);
    s.take();
    s.frame(ev::key(Key::ArrowRight, M));
    s.frame(vec![]);
    let evs = s.take();
    assert_eq!(stepped(&evs), [7.0], "→ на шаге: {evs:?}");
    s.frame(ev::key(Key::ArrowLeft, M));
    s.frame(vec![]);
    let evs = s.take();
    assert_eq!(stepped(&evs), [6.0], "← на шаге: {evs:?}");
}

/// Колесо с переключателем и шагом в покое: после первых кадров — ни одного
/// запроса кадра (простой), и после щелчка по шагу — тоже.
#[test]
fn wheel_toggle_stepper_idle() {
    let s = Kinds::new();
    for _ in 0..3 {
        s.frame(vec![]);
    }
    let out = s.frame(vec![]);
    assert_eq!(out.repaint_delay(), std::time::Duration::MAX, "покой");
    s.click(sector_at(C, 1) + vec2(10.0, 0.0));
    s.frame(vec![Event::PointerMoved(AWAY)]);
    let mut out = s.frame(vec![]);
    for _ in 0..4 {
        out = s.frame(vec![]);
    }
    assert_eq!(
        out.repaint_delay(),
        std::time::Duration::MAX,
        "покой после шага"
    );
}

/// Рамка значка-буквы `letter` (узел без `glyph`) — по чернилам галлея.
fn letter_rect(out: &FrameOutput, letter: &str) -> Option<Rect> {
    out.text_hits()
        .into_iter()
        .find(|t| t.text == letter)
        .map(|t| t.galley.mesh_bounds.translate(t.pos.to_vec2()))
}

/// Отметка переключателя сектора не задевает ни подпись, ни значок
/// (приёмка демо: у «Звука» квадрат лежал на строке подписи).
#[test]
fn wheel_toggle_mark_clear_of_label_and_icon() {
    let s = Kinds::new();
    for on in [true, false] {
        s.on.set(on);
        for _ in 0..3 {
            s.frame(vec![]);
        }
        let out = s.frame(vec![]);
        let marks: Vec<Rect> = out
            .rects()
            .into_iter()
            .filter(|r| r.rect.width() < 8.0 && r.rect.height() < 8.0)
            .filter(|r| r.fill == style().accent || r.stroke.width > 0.0)
            .map(|r| r.rect)
            .collect();
        assert_eq!(marks.len(), 1, "on={on}: одна отметка: {marks:?}");
        let mark = marks[0];
        let label = text_rects(&out, "Флаг");
        assert_eq!(label.len(), 1, "on={on}: подпись видна");
        assert!(
            !mark.intersects(label[0]),
            "on={on}: отметка {mark:?} на подписи {:?}",
            label[0]
        );
        let icon = letter_rect(&out, "Ф").expect("значок-буква");
        assert!(
            !mark.intersects(icon),
            "on={on}: отметка {mark:?} на значке {icon:?}"
        );
    }
}

/// Плитки — сверка с макетом v7: доля индикатора ребёнка — шкала по
/// внутренней хорде (акцентные вершины только у хорды `K0` = `R1 + 4`), а
/// прогресс ребёнка — по периметру (акцент и у внешней хорды). Постоянный
/// зазор плиток до сектора — `arrange::wheel::tests::tiles_keep_gap_to_sectors`.
#[test]
fn wheel_tile_gauge_on_inner_chord() {
    let st = style();
    let accent = |c: Color32| {
        c.a() > 0 && (c.r(), c.g(), c.b()) == (st.accent.r(), st.accent.g(), st.accent.b())
    };
    for (gauge, label) in [(true, "индикатор"), (false, "прогресс")] {
        let rig = Rig::new(SCREEN).warmed_up();
        let state = RefCell::new(RadialState::default());
        let kid = if gauge {
            Child::gauge("Доля", 0.6).id(("k", 1u32))
        } else {
            Child::new("Доля", 21).progress(0.6).id(("k", 1u32))
        };
        let r = Radial::new()
            .node(Node::new("Ноль", 0).id(("w", 0u32)))
            .node(Node::new("Один", 1).id(("w", 1u32)))
            .node(
                Node::new("Два", 2)
                    .id(("w", 2u32))
                    .child(Child::new("Лево", 20).id(("k", 0u32)))
                    .child(kid)
                    .child(Child::new("Право", 22).id(("k", 2u32))),
            );
        let draw = |ui: &mut Ui| {
            let rect = Rect::from_center_size(C, Vec2::splat(480.0));
            Wheel::new("tiles").style(style()).animate(false).show_in(
                ui,
                rect,
                &r,
                &mut state.borrow_mut(),
            );
        };
        rig.frame(vec![Event::PointerMoved(sector_at(C, 2))], draw);
        rig.frame(vec![], draw);
        let out = rig.frame(vec![], draw);
        // Сектор 2 — вправо (ось 0°): по оси x от центра.
        let mut xs = Vec::new();
        for m in meshes(&out) {
            for v in &m.vertices {
                let d = v.pos - C;
                if d.x > K0 - 1.0 && d.x < K1 + 1.0 && d.y.abs() < 12.0 && accent(v.color) {
                    xs.push(d.x);
                }
            }
        }
        assert!(!xs.is_empty(), "{label}: акцент на средней плитке");
        let far = xs.iter().copied().fold(f32::MIN, f32::max);
        let near = xs.iter().copied().fold(f32::MAX, f32::min);
        assert!(near >= K0 - 0.01, "{label}: {near}");
        if gauge {
            // Средняя линия на 2,75 внутри, полуширина 1, растушёвка 1.
            assert!(far <= K0 + 2.75 + 1.0 + 1.0 + 0.01, "{label}: {far}");
        } else {
            assert!(far > K1 - 6.0, "{label}: {far} — периметр до внешней хорды");
        }
    }
}

/// Индикатор в секторе колеса показывает значение (как карточка веера и
/// плитки): «42 %» в пределах сектора, не на подписи и не на значке; при
/// меньшем колесе — тоже.
#[test]
fn wheel_gauge_sector_shows_value() {
    for side in [480.0_f32, 300.0, 230.0] {
        let rig = Rig::new(SCREEN).warmed_up();
        let state = RefCell::new(RadialState::default());
        let r = Radial::new()
            .node(Node::gauge("Заряд", 0.42).id(("g", 0u32)))
            .node(Node::new("Два", 1).id(("g", 1u32)))
            .node(Node::new("Три", 2).id(("g", 2u32)))
            .node(Node::gauge("Пусто", f32::NAN).id(("g", 3u32)));
        let draw = |ui: &mut Ui| {
            let rect = Rect::from_center_size(C, Vec2::splat(side));
            Wheel::new("gauge").style(style()).animate(false).show_in(
                ui,
                rect,
                &r,
                &mut state.borrow_mut(),
            );
        };
        rig.frame(vec![Event::PointerMoved(AWAY)], draw);
        rig.frame(vec![], draw);
        let out = rig.frame(vec![], draw);
        let k = (side / 364.0).min(1.0);
        let value = text_rects(&out, "42 %");
        assert_eq!(value.len(), 1, "side {side}: значение видно");
        let v = value[0];
        for p in [
            v.left_top(),
            v.right_top(),
            v.left_bottom(),
            v.right_bottom(),
        ] {
            let d = (p - C).length();
            assert!(
                d > R0 * k && d < R1 * k / std::f32::consts::FRAC_1_SQRT_2.min(1.0) && p.y < C.y,
                "side {side}: значение {v:?} вне сектора 0"
            );
        }
        if let Some(label) = text_rects(&out, "Заряд").first() {
            assert!(!v.intersects(*label), "side {side}: на подписи {label:?}");
        }
        if let Some(icon) = letter_rect(&out, "З") {
            assert!(!v.intersects(icon), "side {side}: на значке {icon:?}");
        }
        // Значения нет — прочерк.
        assert!(
            out.has_text("—"),
            "side {side}: прочерк у индикатора без значения"
        );
    }
}

// Подложка (§9.5, п. 11): поле 6 pt вокруг секторов и ступень над плитками
// поглощают ввод без команды; за краем подложки ввод уходит миру.

/// Точка на оси сектора `k` на расстоянии `r` от центра `C`.
fn on_axis(k: usize, r: f32) -> Pos2 {
    C + u(axis(k)) * r
}

/// HUD: нажатие на поле подложки у сектора (`R1 + 3`), в зазоре сектор —
/// плитки (`R1 + gap/2`) и на ступени над плиткой (`K1 + 3`) поглощено: мир
/// клика не получил, событий нет, `pointer_over` истинен; за краем
/// подложки (`R1 + 10`, `K1 + 10`) клик достаётся миру. Без подложки поле
/// у сектора пропускает ввод, как раньше.
#[test]
fn plate_absorbs_in_hud_world_beyond_passes() {
    let s = Scene::new(Cfg {
        mode: Mode::Hud,
        ..Cfg::default()
    });
    s.settle();
    for p in [on_axis(4, R1 + 3.0), on_axis(6, R1 + 5.5)] {
        s.seen.borrow_mut().canvas_clicked = false;
        let evs = s.click(p);
        assert!(evs.is_empty(), "{p:?}: {evs:?}");
        assert!(
            !s.seen.borrow().canvas_clicked,
            "{p:?}: мир не получил клик"
        );
        s.hover(p);
        assert!(
            s.seen.borrow().last_over,
            "{p:?}: pointer_over над подложкой"
        );
    }
    for p in [on_axis(4, R1 + 10.0), on_axis(0, R1 + 10.0)] {
        s.seen.borrow_mut().canvas_clicked = false;
        let evs = s.click(p);
        assert!(evs.is_empty(), "{p:?}: {evs:?}");
        assert!(s.seen.borrow().canvas_clicked, "{p:?}: за подложкой — мир");
    }
    // Плитки сектора 2 (ось — вправо): зазор и ступень поглощают.
    for p in [on_axis(2, R1 + 2.0), on_axis(2, K1 + 3.0)] {
        s.hover(sector_at(C, 2));
        s.take();
        s.seen.borrow_mut().canvas_clicked = false;
        s.hover(p);
        assert!(
            s.seen.borrow().last_over,
            "{p:?}: pointer_over над ступенью"
        );
        s.frame(ev::click(p, M));
        s.frame(vec![]);
        let evs = s.take();
        assert!(actions(&evs).is_empty(), "{p:?}: не команда: {evs:?}");
        assert!(
            !s.seen.borrow().canvas_clicked,
            "{p:?}: мир не получил клик"
        );
    }
    s.hover(sector_at(C, 2));
    s.take();
    s.seen.borrow_mut().canvas_clicked = false;
    let p = on_axis(2, K1 + 10.0);
    s.hover(p);
    s.frame(ev::click(p, M));
    s.frame(vec![]);
    assert!(actions(&s.take()).is_empty());
    assert!(s.seen.borrow().canvas_clicked, "за ступенью — мир");
    // Попадание по формам прежнее: сектор и плитка выбираются.
    let evs = s.click(sector_at(C, 4));
    assert_eq!(actions(&evs), [4], "{evs:?}");
    s.hover(sector_at(C, 2));
    let evs = s.click(tile_at(C, 2, 1, 3));
    assert_eq!(actions(&evs), [101], "{evs:?}");

    let s = Scene::new(Cfg {
        mode: Mode::Hud,
        plate: false,
        ..Cfg::default()
    });
    s.settle();
    s.seen.borrow_mut().canvas_clicked = false;
    let evs = s.click(on_axis(4, R1 + 3.0));
    assert!(evs.is_empty(), "{evs:?}");
    assert!(s.seen.borrow().canvas_clicked, "без подложки поле — мир");
}

/// Popup: нажатие на подложку — не «нажатие вне» (popup открыт, событий
/// нет), за её краем — закрытие; пустая позиция (узлов 5, позиция 6) за
/// оффсетом центра по-прежнему пропускает клик миру.
#[test]
fn plate_press_in_popup_is_not_outside() {
    let s = Scene::new(Cfg::default());
    s.open.set(true);
    s.settle();
    let evs = s.click(on_axis(4, R1 + 3.0));
    assert!(evs.is_empty(), "{evs:?}");
    assert!(s.open.get(), "подложка — часть колеса");
    let evs = s.click(on_axis(4, R1 + 10.0));
    assert_eq!(closed(&evs), 1, "за подложкой — нажатие вне: {evs:?}");

    let s = Scene::new(Cfg {
        nodes: 5,
        ..Cfg::default()
    });
    s.open.set(true);
    s.settle();
    s.seen.borrow_mut().canvas_clicked = false;
    let evs = s.click(sector_at(C, 6));
    assert!(actions(&evs).is_empty(), "{evs:?}");
    assert!(s.seen.borrow().canvas_clicked, "пустая позиция — мир");
}

/// Подложка нарисована под секторами: заливка тоном между `bg` и `node_bg`
/// заполняет зазор между соседними секторами (точка на луче между 0 и 1 на
/// середине полосы) и поле за внешней хордой; без подложки там пусто.
#[test]
fn plate_fills_gaps_between_sectors() {
    let gap_pt = C + u(axis(0) + 22.5) * (0.5 * (R0 + R1) / 22.5_f32.to_radians().cos());
    let margin_pt = on_axis(4, R1 + 3.0);
    for plate in [true, false] {
        let s = Scene::new(Cfg {
            plate,
            ..Cfg::default()
        });
        s.open.set(true);
        s.settle();
        let out = s.frame(vec![]);
        let covered = |p: Pos2| {
            meshes(&out).iter().any(|m| {
                m.indices.chunks(3).any(|t| {
                    let v = [0, 1, 2].map(|i| m.vertices[t[i] as usize]);
                    v.iter().all(|x| x.color.a() > 0) && tri_has(&v.map(|x| x.pos), p)
                })
            })
        };
        assert_eq!(
            covered(gap_pt),
            plate,
            "зазор между секторами, подложка {plate}"
        );
        assert_eq!(
            covered(margin_pt),
            plate,
            "поле за хордой, подложка {plate}"
        );
    }
}

fn tri_has(t: &[Pos2; 3], p: Pos2) -> bool {
    let c = |a: Pos2, b: Pos2, q: Pos2| (b.x - a.x) * (q.y - a.y) - (b.y - a.y) * (q.x - a.x);
    let s = c(t[0], t[1], t[2]).signum();
    (0..3).all(|i| s * c(t[i], t[(i + 1) % 3], p) >= -1e-4)
}

/// Колесо, у каждого узла `kids[i]` детей (`kids[i] = 0` — без детей).
fn model_kids(kids: [usize; 8]) -> Radial<'static, u32> {
    let mut r = Radial::new();
    for (i, &n) in kids.iter().enumerate() {
        let i = i as u32;
        let mut node = Node::new(format!("Узел {i}"), i).id(("w", i));
        for j in 0..n as u32 {
            node = node.child(Child::new(format!("Ребёнок {j}"), 100 * i + j).id(("k", i, j)));
        }
        r.push(node);
    }
    r
}

/// `show_in`/`show`: всё нарисованное колесом — подложка со
/// ступенью под плитками и сами плитки — лежит в прямоугольнике размещения
/// при любой его стороне, у осевого (0) и диагонального (1) сектора с 1–7
/// детьми, с подложкой и без. Раньше масштаб брался по квадрату без
/// подложки: ступень выходила за квадрат до `6 + 11·k` pt, и поглощала
/// ввод соседних виджетов. Попадание — та же проверка: нажатие за
/// прямоугольником остаётся у мира.
#[test]
fn show_in_plate_and_tiles_stay_inside_rect() {
    for plate in [true, false] {
        for side in [140.0_f32, 200.0, 300.0, 364.0, 375.0, 386.0, 480.0] {
            for k in 0..2 {
                for n in 1..=7 {
                    let mut kids = [0; 8];
                    kids[k] = n;
                    let r = model_kids(kids);
                    let rig = Rig::new(SCREEN).warmed_up();
                    let rect = Rect::from_center_size(C, Vec2::splat(side));
                    let mut st = RadialState::default();
                    let mut draw = |ui: &mut Ui| {
                        Wheel::new("w-in")
                            .style(style())
                            .size(Size::default())
                            .plate(plate)
                            .animate(false)
                            .show_in(ui, rect, &r, &mut st)
                    };
                    let mut used = Rect::NOTHING;
                    let mut class = Class::Full;
                    let mut rest = 0;
                    for _ in 0..3 {
                        let o = rig.frame(vec![], |ui| {
                            let o = draw(ui);
                            used = o.used_rect;
                            class = o.class;
                        });
                        rest = meshes(&o).iter().map(|m| m.vertices.len()).sum::<usize>();
                    }
                    let est = (side / 390.0).min(1.0);
                    let p = used.center() + u(axis(k)) * (0.5 * (R0 + R1)) * est;
                    rig.frame(vec![Event::PointerMoved(p)], |ui| {
                        draw(ui);
                    });
                    let out = rig.frame(vec![], |ui| {
                        draw(ui);
                    });
                    let shown = meshes(&out).iter().map(|m| m.vertices.len()).sum::<usize>();
                    assert!(
                        matches!(class, Class::Hub | Class::Tiny) || shown > rest,
                        "подложка {plate}, сторона {side}, сектор {k}: плитки не показаны ({class:?}, {used:?}, {shown} / {rest})"
                    );
                    let frame = rect.expand(0.5);
                    for m in meshes(&out) {
                        for v in &m.vertices {
                            assert!(
                                frame.contains(v.pos),
                                "подложка {plate}, сторона {side}, сектор {k}, детей {n}: \
                                 вершина {:?} вне {rect:?}",
                                v.pos
                            );
                        }
                    }
                }
            }
        }
    }
}

/// Дальняя точка на лучах осей секторов (`axis(k)` от `c`), покрытая
/// видимым треугольником мешей кадра (без текста): пересечение луча с
/// рёбрами треугольников, все три вершины которых видимы.
fn axis_reach(out: &FrameOutput, c: Pos2) -> [f32; 8] {
    let mut r = [0.0_f32; 8];
    let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
    for m in meshes(out) {
        for t in m.indices.chunks(3) {
            let v = [0, 1, 2].map(|i| m.vertices[t[i] as usize]);
            if v.iter().any(|x| x.color.a() == 0) {
                continue;
            }
            for (k, rk) in r.iter_mut().enumerate() {
                let d = u(axis(k));
                for i in 0..3 {
                    let (a, b) = (v[i].pos - c, v[(i + 1) % 3].pos - c);
                    let e = b - a;
                    let den = cross(d, e);
                    if den.abs() < 1e-9 {
                        continue;
                    }
                    // Луч `s·d` и ребро `a + w·e`: `s·d = a + w·e`.
                    let s = cross(a, e) / den;
                    let w = cross(a, d) / den;
                    if s >= 0.0 && (0.0..=1.0).contains(&w) {
                        *rk = rk.max(s);
                    }
                }
            }
        }
    }
    r
}

/// Раскрытие колеса: подложка идёт за самым отстающим сектором и на каждом
/// кадре пружины (открытие и закрытие popup; HUD и `show_in`) ни на одной
/// оси сектора не выходит за нарисованные формы дальше своего отступа
/// (`p = 6`, растёт с перелётом секторов до ≈ 10 %). Раньше подложка росла
/// от 0,55 по общей доле раскрытия и в первом кадре была ≈ 90 pt при
/// секторах ≈ 58 pt. В покое — та же подложка, что без анимации.
#[test]
fn plate_follows_sectors_while_opening() {
    for mode in [Mode::Popup, Mode::Hud, Mode::In] {
        let name = match mode {
            Mode::Popup => "popup",
            Mode::Hud => "HUD",
            Mode::In => "show_in",
        };
        let mk = |plate| {
            Scene::new(Cfg {
                mode,
                plate,
                animate: true,
                ..Cfg::default()
            })
        };
        let (with, without) = (mk(true), mk(false));
        let mut moving = 0;
        for step in 0..120 {
            // Popup: открыть на кадре 0, закрыть на кадре 60; HUD и
            // `show_in` раскрыты всегда.
            let open = mode != Mode::Popup || step < 60;
            for s in [&with, &without] {
                s.open.set(open);
            }
            let a = axis_reach(&with.frame(vec![]), C);
            let b = axis_reach(&without.frame(vec![]), C);
            if b.iter().any(|&r| r > 0.0 && (r - R1).abs() > 1.0) {
                moving += 1;
            }
            for k in 0..8 {
                let allow = b[k] + 6.5 * (b[k] / R1).max(1.0);
                assert!(
                    a[k] <= allow.max(R0),
                    "{name}: кадр {step}, ось {k}: подложка {} при формах {}",
                    a[k],
                    b[k]
                );
            }
            if step == if mode == Mode::Popup { 59 } else { 119 } {
                // Покой: подложка на `R1 + 6` по оси.
                for (k, r) in a.iter().enumerate() {
                    assert!((r - (R1 + 6.0)).abs() < 1.0, "{name}: ось {k}: {r}");
                }
            }
        }
        if mode == Mode::Popup {
            assert!(moving > 10, "{name}: кадров анимации {moving}");
        }
    }
}

/// Состав меняется под открытыми плитками (оракул — свежее колесо с тем же
/// составом и тем же указателем): у горячего сектора 5 детей не стало, затем
/// пропал и сам сектор (узлов 4), затем дети вернулись — плитки и надписи
/// кадра совпадают со свежим экземпляром, «горячий» сектор не залипает на
/// пропавшем месте. Прежде горячий пересчитывался только при движении
/// указателя: подгруженные под неподвижной мышью дети не показывались.
#[test]
fn hot_sector_follows_model_changes() {
    let p = sector_at(C, 5);
    let texts = |s: &Scene| {
        let out = s.hover(p);
        let mut t = out.texts();
        t.sort();
        t
    };
    let s = Scene::new(Cfg::default());
    s.open.set(true);
    s.settle();
    let tiles = texts(&s);
    assert!(
        tiles.iter().filter(|t| t.as_str() == "Р").count() == 7,
        "плитки сектора 5: {tiles:?}"
    );
    for (kids5, nodes) in [(0, 8), (7, 8), (0, 8), (7, 4), (7, 8), (3, 8)] {
        {
            let mut c = s.cfg.borrow_mut();
            c.kids5 = kids5;
            c.nodes = nodes;
        }
        let got = texts(&s);
        let fresh = Scene::new(Cfg {
            kids5,
            nodes,
            ..Cfg::default()
        });
        fresh.open.set(true);
        fresh.settle();
        let want = texts(&fresh);
        assert_eq!(got, want, "детей {kids5}, узлов {nodes}");
        // Пересчёт просит ровно один кадр сверх: дальше — покой.
        s.frame(vec![]);
        let out = s.frame(vec![]);
        assert_eq!(
            out.repaint_delay(),
            std::time::Duration::MAX,
            "покой после смены состава: детей {kids5}, узлов {nodes}"
        );
    }
}

/// Атлас глифов (C5): колесо по размеру области (`Size::Fit`) проходит 1000
/// шагов размера с анимациями (открытие узла с плитками, наведение, бейдж
/// растёт); после прогрева (один проход всего диапазона) атлас растёт меньше
/// чем на 1 % — кегли приведены к полупунктам (`paint::text::font_size`).
#[test]
fn wheel_resize_does_not_grow_glyph_atlas() {
    let rig = Rig::new(SCREEN).warmed_up();
    let mut st = RadialState::default();
    let fill = |rig: &Rig| rig.ctx().fonts(|f| f.font_atlas_fill_ratio());
    let side = |i: usize| {
        // Пила 160..620 с некратным шагом: размеры не повторяются точно.
        let t = (i as f32 * 0.6180339).fract();
        160.0 + 460.0 * t
    };
    let step = |i: usize, st: &mut RadialState| {
        let s = side(i);
        let rect = Rect::from_center_size(pos2(500.0, 320.0), vec2(s, s));
        let r = model_with(Some((i % 50) as f32 / 50.0), 1 + i % 7, false);
        let ptr = rect.center() + u(axis(i % 8)) * 0.3 * s;
        let _ = rig.frame(vec![Event::PointerMoved(ptr)], |ui| {
            let _ = Wheel::new("atlas")
                .style(style())
                .size(Size::default())
                .children(if i.is_multiple_of(2) {
                    ChildrenStyle::Tiles
                } else {
                    ChildrenStyle::Callouts
                })
                .show_in(ui, rect, &r, st);
        });
    };
    for i in 0..400 {
        step(i, &mut st);
    }
    let warm = fill(&rig);
    for i in 400..1400 {
        step(i, &mut st);
    }
    let after = fill(&rig);
    eprintln!("атлас: после прогрева {warm:.4}, после 1000 шагов {after:.4}");
    assert!(after - warm < 0.01, "атлас вырос: {warm:.4} → {after:.4}");
}

// ---------------------------------------------------------------------------
// HUD-колесо: сворачивание, перенос, закрепление (как у орбиты)
// ---------------------------------------------------------------------------

/// HUD-колесо сворачивается и разворачивается коротким нажатием центра, как
/// орбита: `Collapsed(true)`, свёрнутое не принимает ввод секторов (клик по
/// месту сектора уходит миру), второе нажатие — `Collapsed(false)`.
#[test]
fn hud_wheel_hub_click_collapses_and_expands() {
    let s = Scene::new(Cfg {
        mode: Mode::Hud,
        ..Cfg::default()
    });
    s.settle();
    let evs = s.click(C);
    assert!(evs.contains(&RadialEvent::Collapsed(true)), "{evs:?}");
    assert!(actions(&evs).is_empty(), "{evs:?}");
    assert!(s.state.borrow().collapsed);
    s.settle();
    let evs = s.click(sector_at(C, 4));
    assert!(actions(&evs).is_empty(), "свёрнутое: сектора нет, {evs:?}");
    assert!(
        s.seen.borrow().canvas_clicked,
        "клик по месту сектора — миру"
    );
    let evs = s.click(C);
    assert!(evs.contains(&RadialEvent::Collapsed(false)), "{evs:?}");
    assert!(!s.state.borrow().collapsed);
}

/// Тяга центра HUD-колеса левой кнопкой по `steps` кадрам до `to`; события.
fn drag_hub(s: &Scene, from: Pos2, to: Pos2, steps: usize) -> Vec<RadialEvent<u32>> {
    s.mv(from);
    s.mv(from);
    s.take();
    s.frame(ev::press(from, M));
    for i in 1..=steps {
        s.mv(from + (to - from) * (i as f32 / steps as f32));
    }
    s.frame(ev::release(to, M));
    s.frame(vec![]);
    s.take()
}

/// `movable(true)`: тяга, начатая на центре HUD-колеса, переносит колесо
/// (`Moved`, `RadialState::placement`), а не запускает жест: ни действия, ни
/// раскрытия сектора под указателем по пути, мир не тянется.
#[test]
fn hud_wheel_movable_drag_moves_without_gesture() {
    let s = Scene::new(Cfg {
        mode: Mode::Hud,
        movable: true,
        ..Cfg::default()
    });
    s.settle();
    let to = C + vec2(-120.0, 40.0);
    let evs = drag_hub(&s, C, to, 8);
    assert!(
        evs.iter().any(|e| matches!(e, RadialEvent::Moved(_))),
        "{evs:?}"
    );
    assert!(actions(&evs).is_empty(), "тяга — не жест: {evs:?}");
    assert!(
        !evs.iter().any(|e| matches!(e, RadialEvent::Collapsed(_))),
        "{evs:?}"
    );
    assert!(s.state.borrow().placement.is_some());
    assert!(!s.seen.borrow().canvas_dragged, "мир не тянется");
    // Колесо теперь с центром в `to`: клик по его сектору 4 — действие 4.
    s.settle();
    let evs = s.click(sector_at(to, 4));
    assert_eq!(actions(&evs), [4], "{evs:?}");
}

/// Без `movable` тяга центра — по-прежнему жест колеса (контроль: перенос
/// включается только билдером).
#[test]
fn hud_wheel_not_movable_drag_is_gesture() {
    let s = Scene::new(Cfg {
        mode: Mode::Hud,
        ..Cfg::default()
    });
    s.settle();
    let evs = drag_hub(&s, C, sector_at(C, 4), 6);
    assert!(
        !evs.iter().any(|e| matches!(e, RadialEvent::Moved(_))),
        "{evs:?}"
    );
    assert_eq!(actions(&evs), [4], "{evs:?}");
}

/// `Pinning::snap()`: тяга центра к углу рамки — `Pinned(TopLeft)` и
/// `Placement::Pinned`.
#[test]
fn hud_wheel_snaps_to_anchor() {
    let s = Scene::new(Cfg {
        mode: Mode::Hud,
        movable: true,
        snap: true,
        ..Cfg::default()
    });
    s.settle();
    let evs = drag_hub(&s, C, pos2(150.0, 150.0), 10);
    assert!(
        evs.contains(&RadialEvent::Pinned(egui_radial::Anchor::TopLeft)),
        "{evs:?}"
    );
    assert!(matches!(
        s.state.borrow().placement,
        Some(egui_radial::Placement::Pinned {
            anchor: egui_radial::Anchor::TopLeft,
            ..
        })
    ));
}

// ---------------------------------------------------------------------------
// Пропорции колеса: `Wheel::hub_radius`, `Wheel::tile_depth` (R-W12)
// ---------------------------------------------------------------------------

/// Видимый (не текстовый) треугольник кадра накрывает точку `p`.
fn covered(out: &FrameOutput, p: Pos2) -> bool {
    meshes(out).iter().any(|m| {
        m.indices.chunks(3).any(|t| {
            let v = [0, 1, 2].map(|i| m.vertices[t[i] as usize]);
            v.iter().all(|x| x.color.a() > 0) && tri_has(&v.map(|x| x.pos), p)
        })
    })
}

/// Сцена HUD-колеса с пропорциями `hub`, `tile` (без подложки — зазоры
/// прозрачны и видны в мешах).
fn geom_scene(hub: Option<f32>, tile: Option<f32>) -> Scene {
    let s = Scene::new(Cfg {
        mode: Mode::Hud,
        plate: false,
        hub_radius: hub,
        tile_depth: tile,
        ..Cfg::default()
    });
    s.settle();
    s
}

/// Ожидаемые хорды (pt при `k = 1`) по приведённым пропорциям: апофема
/// центра, внутренняя и внешняя хорды секторов, хорды плиток.
fn chords(hub: f32, tile: f32) -> (f32, f32, f32, f32, f32) {
    let r1 = K1 - 4.0 - tile;
    (hub, hub + 4.0, r1, r1 + 4.0, K1)
}

/// Центр и сектора идут за `hub_radius`, плитки — за `tile_depth`: то, что
/// нарисовано, и то, что нажимается, совпадают по каждой хорде (центр — до
/// своей апофемы, зазор 4 pt прозрачен, сектор — от `R0` до `R1`, плитки — от
/// `R1 + 4` до `K1 = 178`). Нажатие у внутреннего края сектора — действие
/// сектора, у края центра — свёртка HUD. Набор: умолчание, крупный и
/// наименьший центр, глубокие и мелкие плитки.
#[test]
fn wheel_proportions_drawn_equals_hit() {
    for (hub, tile) in [
        (54.0, 42.0),
        (72.0, 42.0),
        (40.0, 30.0),
        (46.0, 70.0),
        (60.0, 56.0),
    ] {
        let (a, r0, r1, k0, k1) = chords(hub, tile);
        let case = format!("центр {hub}, плитки {tile}");
        let s = geom_scene(Some(hub), Some(tile));
        // Ось сектора 4 (вниз): у него детей нет.
        let at = |r: f32| C + u(axis(4)) * r;
        let out = s.frame(vec![]);
        assert!(covered(&out, at(a - 2.0)), "{case}: центр до апофемы");
        assert!(!covered(&out, at(a + 2.0)), "{case}: зазор центр — сектор");
        assert!(covered(&out, at(r0 + 2.0)), "{case}: сектор от R0");
        assert!(covered(&out, at(r1 - 2.0)), "{case}: сектор до R1");
        assert!(!covered(&out, at(r1 + 2.0)), "{case}: за R1 пусто");
        // Плитки сектора 2 (вправо, три ребёнка): наведение сектора, затем
        // середина полосы — средняя плитка.
        s.hover(sector_at_r(C, 2, r0, r1));
        let out = s.hover(sector_at_r(C, 2, r0, r1));
        let tile_at = |r: f32| C + u(axis(2)) * r;
        assert!(covered(&out, tile_at(k0 + 2.0)), "{case}: плитка от K0");
        assert!(covered(&out, tile_at(k1 - 2.0)), "{case}: плитка до K1");
        assert!(
            !covered(&out, tile_at(r1 + 2.0)),
            "{case}: зазор сектор — плитка"
        );
        s.take();
        let evs = s.click(tile_at(0.5 * (k0 + k1)));
        assert_eq!(actions(&evs), [101], "{case}: средняя плитка, {evs:?}");
        let evs = s.click(at(r0 + 2.0));
        assert_eq!(actions(&evs), [4], "{case}: край сектора, {evs:?}");
        let evs = s.click(at(a - 2.0));
        assert!(
            evs.contains(&RadialEvent::Collapsed(true)),
            "{case}: край центра — центр, {evs:?}"
        );
    }
}

/// Середина сектора `k` с хордами `r0`, `r1`.
fn sector_at_r(c: Pos2, k: usize, r0: f32, r1: f32) -> Pos2 {
    c + u(axis(k)) * (0.5 * (r0 + r1))
}

/// Крупный центр забирает точку, которая при умолчании — сектор: нажатие на
/// апофеме 66 при `hub_radius(72)` сворачивает HUD, при умолчании — действие
/// сектора 0 (контроль). Глубокие плитки забирают точку внешней части
/// сектора: при `tile_depth(70)` нажатие на 120 у раскрытого сектора 2 —
/// ребёнок, при умолчании — сам сектор.
#[test]
fn wheel_proportions_move_targets() {
    let p = C + u(axis(0)) * 66.0;
    let s = geom_scene(None, None);
    assert_eq!(actions(&s.click(p)), [0], "умолчание: сектор");
    let s = geom_scene(Some(72.0), None);
    let evs = s.click(p);
    assert!(evs.contains(&RadialEvent::Collapsed(true)), "{evs:?}");
    assert!(actions(&evs).is_empty(), "{evs:?}");

    let q = C + u(axis(2)) * 120.0;
    for (tile, want) in [(None, 2), (Some(70.0), 101)] {
        let s = geom_scene(None, tile);
        s.hover(sector_at(C, 2));
        s.take();
        assert_eq!(actions(&s.click(q)), [want], "плитки {tile:?}");
    }
}

/// Жест идёт за пропорциями (выбор по углу и апофеме, `wheel_pick`): смах
/// от апофемы 66 сектора 2 до апофемы 128 (смещение 62 — больше порога 50)
/// и отпускание при `tile_depth(70)` (плитки от 108) — средний ребёнок; при
/// умолчании (плитки от 136) точка ещё сектор с детьми — отпускание на
/// родителе ничего не выбирает (R-W7).
#[test]
fn wheel_proportions_gesture_follows_tiles() {
    let to = C + u(axis(2)) * 128.0;
    for (tile, want) in [(None, vec![]), (Some(70.0), vec![101])] {
        let s = geom_scene(None, tile);
        let from = C + u(axis(2)) * 66.0;
        let evs = drag_hub(&s, from, to, 6);
        assert_eq!(actions(&evs), want, "плитки {tile:?}: {evs:?}");
    }
}

/// Мусор и края: `NaN`, `±∞`, отрицательные, ноль и огромные значения в
/// обоих билдерах, во всех размещениях и размерах — без паники, без не
/// конечных вершин, нарисованное — в окне; сектор не мельче наименьшего
/// (центр уступает плиткам).
#[test]
fn wheel_proportions_hostile_values() {
    let junk = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -5.0,
        0.0,
        1.0e9,
        40.0,
        82.0,
    ];
    for &hub in &junk {
        for &tile in &junk {
            for mode in [Mode::Popup, Mode::Hud, Mode::In] {
                for size in [Size::Fixed(480.0), Size::Fixed(150.0), Size::Fixed(20.0)] {
                    let s = Scene::new(Cfg {
                        mode,
                        size,
                        hub_radius: Some(hub),
                        tile_depth: Some(tile),
                        at: pos2(60.0, 60.0),
                        ..Cfg::default()
                    });
                    s.open.set(true);
                    s.settle();
                    s.hover(pos2(60.0, 60.0) + u(axis(2)) * 60.0);
                    let out = s.frame(vec![]);
                    // `show_in` — в своём прямоугольнике (он сам за краем окна),
                    // popup и HUD — в окне.
                    let screen = match mode {
                        Mode::In => Rect::from_center_size(pos2(60.0, 60.0), Vec2::splat(480.0)),
                        _ => Rect::from_min_size(Pos2::ZERO, SCREEN),
                    }
                    .expand(0.5);
                    for m in meshes(&out) {
                        for v in &m.vertices {
                            assert!(
                                v.pos.is_finite() && screen.contains(v.pos),
                                "центр {hub}, плитки {tile}, {size:?}: вершина {:?}",
                                v.pos
                            );
                        }
                    }
                }
            }
        }
    }
}

/// HUD-колесо с крупным центром: свёрнутое занимает центр по
/// `hub_radius` (`used_rect` — его квадрат 2·a), узел AccessKit центра — тех
/// же размеров; разворот — обратно квадрат колеса.
#[test]
fn wheel_hud_collapsed_footprint_follows_hub_radius() {
    use egui::accesskit::Role;
    let rig = Rig::new(SCREEN).with_accesskit().warmed_up();
    let state = RefCell::new(RadialState::default());
    let r = model(None);
    let hub = 70.0;
    let used = Cell::new(Rect::NOTHING);
    let draw = |ui: &mut Ui| {
        let out = Wheel::new("w")
            .style(style())
            .size(Size::Fixed(480.0))
            .hub_radius(hub)
            .animate(false)
            .anchor(C)
            .show_hud(
                ui.ctx(),
                Id::unique("geom-hud"),
                &r,
                &mut state.borrow_mut(),
            );
        used.set(out.used_rect);
    };
    rig.settle(3, draw);
    state.borrow_mut().collapsed = true;
    let out = rig.settle(3, draw);
    let want = Rect::from_center_size(C, Vec2::splat(2.0 * hub));
    let got = used.get();
    assert!(
        (got.size() - want.size()).length() < 1.0 && (got.center() - C).length() < 1.0,
        "свёрнутое занимает центр: {got:?}, ждали {want:?}"
    );
    let update = out.accesskit_update().expect("AccessKit включён");
    let found = update.nodes.iter().any(|(_, n)| {
        n.role() == Role::Button
            && n.bounds().is_some_and(|b| {
                ((b.x1 - b.x0) as f32 - 2.0 * hub).abs() < 1.5
                    && ((b.y1 - b.y0) as f32 - 2.0 * hub).abs() < 1.5
            })
    });
    assert!(found, "узел AccessKit центра — по hub_radius");
}

/// Простой: колесо с любыми пропорциями в покое кадров не просит.
#[test]
fn wheel_proportions_idle_no_repaint() {
    for (hub, tile) in [(40.0, 30.0), (80.0, 42.0), (40.0, 82.0)] {
        let s = geom_scene(Some(hub), Some(tile));
        s.hover(sector_at(C, 2));
        for _ in 0..4 {
            s.frame(vec![]);
        }
        let out = s.frame(vec![]);
        assert!(
            out.repaint_delay() > std::time::Duration::from_secs(60),
            "центр {hub}, плитки {tile}: {:?}",
            out.repaint_delay()
        );
    }
}
