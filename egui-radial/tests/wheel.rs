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
    Badge, Child, ChildrenStyle, Class, Labels, Node, Radial, RadialEvent, RadialState,
    RadialStyle, Size, Wheel,
};
use egui_test_rig::{FrameOutput, Rig, ev};

const M: Modifiers = Modifiers::NONE;
const C: Pos2 = Pos2::new(500.0, 320.0);
const R0: f32 = 58.0;
const R1: f32 = 132.0;
const K0: f32 = 140.0;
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
    let mut r = Radial::new();
    for i in 0..8u32 {
        let mut node = Node::new(format!("Узел {i}"), i).id(("w", i));
        match i {
            0 => node = node.hint("Подсказка нуля"),
            2 => {
                for j in 0..3 {
                    node = node.child(Child::new(format!("Дитя {j}"), 100 + j).id(("k", i, j)));
                }
            }
            3 => node = node.badge(Badge::Count(3)),
            5 => {
                for j in 0..7 {
                    node = node.child(Child::new(format!("Ребёнок {j}"), 500 + j).id(("k", i, j)));
                }
            }
            6 => {
                if let Some(p) = progress {
                    node = node.progress(p);
                }
            }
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
}

struct Scene {
    rig: Rig,
    cfg: RefCell<Cfg>,
    state: RefCell<RadialState>,
    seen: RefCell<Seen>,
    open: Cell<bool>,
}

impl Scene {
    fn new(cfg: Cfg) -> Self {
        let open = cfg.mode != Mode::Popup;
        Self {
            rig: Rig::new(SCREEN).warmed_up(),
            cfg: RefCell::new(cfg),
            state: RefCell::default(),
            seen: RefCell::default(),
            open: Cell::new(open),
        }
    }

    fn draw(&self, ui: &mut Ui) {
        let canvas = ui.interact(ui.max_rect(), Id::unique("world"), Sense::click_and_drag());
        let cfg = self.cfg.borrow().clone();
        let r = {
            let mut m = model(cfg.progress);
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
        let w = Wheel::new("wheel")
            .style(style())
            .size(cfg.size)
            .labels(cfg.labels)
            .children(cfg.children)
            .animate(cfg.animate);
        let st = &mut self.state.borrow_mut();
        let out = match cfg.mode {
            Mode::Popup => w.show_popup(&ctx, cfg.at, self.open.get(), &r, st),
            Mode::Hud => w
                .anchor(cfg.at)
                .show_hud(&ctx, Id::unique("wheel-hud"), &r, st),
            Mode::In => {
                let rect = Rect::from_center_size(cfg.at, Vec2::splat(480.0));
                w.show_in(ui, rect, &r, st)
            }
        };
        if out.events.iter().any(|e| matches!(e, RadialEvent::Closed)) {
            self.open.set(false);
        }
        let mut s = self.seen.borrow_mut();
        s.canvas_clicked |= canvas.clicked() || canvas.secondary_clicked();
        s.canvas_dragged |= canvas.dragged();
        s.events.extend(out.events);
        s.class = Some(out.class);
        s.used = Some(out.used_rect);
        s.over = out.pointer_over;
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
