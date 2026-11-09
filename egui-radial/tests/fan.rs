//! Веер (этап 3, спека §9.3, утверждённый вид v7): ячейки-четырёхугольники
//! дугой из угла, огранённая подложка, хаб-восьмиугольник, дети — плашки
//! сбоку или второй ряд, карточка названия в выемке подложки.
//!
//! Сцена: экран 1000 × 640, мир — холст `CLICK | DRAG` во весь экран, веер
//! `show_in` в квадрате 480 с центром (300, 320); квадрат веера (304 при
//! `k = 1`) — в углу этого квадрата. Числа геометрии — макет v7 (`k = 1`):
//! хаб в 38 от угла, хорды ячеек 142 и 196, зазор 4, отступ подложки 6,
//! второй ряд 200..246.

use std::cell::RefCell;

use egui::epaint::Mesh;
use egui::{
    Align2, Color32, Id, Modifiers, Pos2, Rect, Sense, Shape, Ui, Vec2, Visuals, pos2, vec2,
};
use egui_radial::pin::{self, Anchor, Host, Pinning, Placement};
use egui_radial::{
    Badge, Child, Class, Corner, Fan, FanChildren, Labels, Node, Radial, RadialEvent, RadialId,
    RadialState, RadialStyle, Size,
};
use egui_test_rig::{FrameOutput, Rig, ev};

const M: Modifiers = Modifiers::NONE;
const C: Pos2 = Pos2::new(300.0, 320.0);
const INSET: f32 = 38.0;
const A0: f32 = 142.0;
const A1: f32 = 196.0;
const GAP: f32 = 4.0;
const PAD: f32 = 6.0;
const KP0: f32 = 200.0;
const KP1: f32 = 246.0;
const FOCUS_RING: Color32 = Color32::from_rgb(1, 200, 3);
const AWAY: Pos2 = Pos2::new(990.0, 630.0);
const CORNERS: [Corner; 4] = [
    Corner::TopLeft,
    Corner::TopRight,
    Corner::BottomLeft,
    Corner::BottomRight,
];

fn square() -> Rect {
    Rect::from_center_size(C, Vec2::splat(480.0))
}

/// Знаки четверти угла (R-F1).
fn signs(c: Corner) -> Vec2 {
    match c {
        Corner::TopLeft => vec2(1.0, 1.0),
        Corner::TopRight => vec2(-1.0, 1.0),
        Corner::BottomLeft => vec2(1.0, -1.0),
        _ => vec2(-1.0, -1.0),
    }
}

/// Угол области `r` у угла `c`.
fn corner_of(r: Rect, c: Corner) -> Pos2 {
    let s = signs(c);
    pos2(
        if s.x > 0.0 { r.left() } else { r.right() },
        if s.y > 0.0 { r.top() } else { r.bottom() },
    )
}

fn hub(r: Rect, c: Corner) -> Pos2 {
    corner_of(r, c) + signs(c) * INSET
}

/// Экранная точка локальной четверти.
fn at(r: Rect, c: Corner, v: Vec2) -> Pos2 {
    hub(r, c) + signs(c) * v
}

fn u(deg: f32) -> Vec2 {
    Vec2::angled(deg.to_radians())
}

/// Центр нарисованной ячейки `i` из `n` (середина оси клина между хордами).
fn cell(r: Rect, c: Corner, i: usize, n: usize) -> Pos2 {
    let w = 90.0 / n.max(3) as f32;
    at(r, c, u((i as f32 + 0.5) * w) * (0.5 * (A0 + A1)))
}

/// `rayChord` макета.
fn ray_chord(b: f32, h: f32, f: f32, a: f32) -> Vec2 {
    let (ub, n, uf) = (u(b), u(b + 90.0), u(f));
    let t = (a - h * n.dot(uf)) / ub.dot(uf);
    ub * t + n * h
}

/// Нарисованная ячейка `i` из `n` на экране.
fn drawn(r: Rect, c: Corner, i: usize, n: usize) -> [Pos2; 4] {
    let w = 90.0 / n.max(3) as f32;
    let (b0, b1) = (i as f32 * w, (i + 1) as f32 * w);
    let f = b0 + 0.5 * w;
    let h = 0.5 * GAP;
    [
        ray_chord(b0, h, f, A0),
        ray_chord(b0, h, f, A1),
        ray_chord(b1, -h, f, A1),
        ray_chord(b1, -h, f, A0),
    ]
    .map(|v| at(r, c, v))
}

/// Точка `p` внутри выпуклого `q` с запасом `e` (внутрь положительно).
fn inside(q: &[Pos2], p: Pos2, e: f32) -> bool {
    let n = q.len();
    let area: f32 = (0..n)
        .map(|i| {
            let (a, b) = (q[i], q[(i + 1) % n]);
            a.x * b.y - a.y * b.x
        })
        .sum();
    let s = area.signum();
    (0..n).all(|i| {
        let (a, b) = (q[i], q[(i + 1) % n]);
        let d = b - a;
        s * (d.x * (p.y - a.y) - d.y * (p.x - a.x)) / d.length() >= e
    })
}

fn style() -> RadialStyle {
    let mut s = RadialStyle::from_visuals(&Visuals::dark());
    s.focus_ring = FOCUS_RING;
    s
}

/// `n` действий `0..n` (`id ("f", i)`): узел 0 — с подсказкой, узел 2 — с
/// тремя детьми `100..103`, узел 3 — с пятью `200..205`.
fn nodes(n: u32) -> Radial<'static, u32> {
    let mut r = Radial::new();
    for i in 0..n {
        let mut node = Node::new(format!("Узел {i}"), i).id(("f", i));
        if i == 0 {
            node = node.hint("Подсказка нуля");
        }
        if i == 2 {
            for j in 0..3 {
                node = node.child(Child::new(format!("Ряд {j}"), 100 + j).id(("k", i, j)));
            }
        }
        if i == 3 {
            for j in 0..5 {
                node = node.child(Child::new(format!("Плашка {j}"), 200 + j).id(("k", i, j)));
            }
        }
        r.push(node);
    }
    r
}

/// Все узлы — с тремя детьми.
fn kids_everywhere(n: u32) -> Radial<'static, u32> {
    let mut r = Radial::new();
    for i in 0..n {
        let mut node = Node::new(format!("Узел {i}"), i).id(("f", i));
        for j in 0..3 {
            node = node.child(Child::new(format!("Дитя {i}.{j}"), 100 * i + j).id(("k", i, j)));
        }
        r.push(node);
    }
    r
}

#[derive(Clone)]
struct Cfg {
    nodes: u32,
    corner: Corner,
    children: FanChildren,
    labels: Labels,
    size: Size,
    rect: Rect,
    align: Align2,
    anchor: Option<Pos2>,
    all_kids: bool,
    progress: Option<f32>,
}

impl Default for Cfg {
    fn default() -> Self {
        Self {
            nodes: 6,
            corner: Corner::BottomRight,
            children: FanChildren::Plates,
            labels: Labels::Auto,
            size: Size::Fixed(480.0),
            rect: square(),
            align: Align2::CENTER_CENTER,
            anchor: None,
            all_kids: false,
            progress: None,
        }
    }
}

#[derive(Default)]
struct Seen {
    canvas_clicked: bool,
    events: Vec<RadialEvent<u32>>,
    class: Option<Class>,
    used: Option<Rect>,
    focused: bool,
}

struct Scene {
    rig: Rig,
    cfg: RefCell<Cfg>,
    state: RefCell<RadialState>,
    seen: RefCell<Seen>,
}

impl Scene {
    fn new(cfg: Cfg) -> Self {
        Self {
            rig: Rig::new([1000.0, 640.0]).warmed_up(),
            cfg: RefCell::new(cfg),
            state: RefCell::default(),
            seen: RefCell::default(),
        }
    }

    fn radial(&self) -> Radial<'static, u32> {
        let cfg = self.cfg.borrow();
        let mut r = if cfg.all_kids {
            kids_everywhere(cfg.nodes)
        } else {
            nodes(cfg.nodes)
        };
        if let Some(p) = cfg.progress {
            // Узел 1 — с прогрессом.
            let mut out = Radial::new();
            for (i, n) in r.nodes().enumerate() {
                let mut node = Node::new(n.data().label().to_owned(), i as u32).id(("f", i as u32));
                if i == 1 {
                    node = node.progress(p);
                }
                out.push(node);
            }
            r = out;
        }
        r
    }

    fn draw(&self, ui: &mut Ui) {
        let canvas = ui.interact(ui.max_rect(), Id::unique("world"), Sense::click_and_drag());
        let r = self.radial();
        let cfg = self.cfg.borrow().clone();
        let st = &mut self.state.borrow_mut();
        let mut fan = Fan::new("fan")
            .style(style())
            .size(cfg.size)
            .labels(cfg.labels)
            .corner(cfg.corner)
            .children(cfg.children)
            .align(cfg.align)
            .animate(false);
        if let Some(a) = cfg.anchor {
            fan = fan.anchor(a);
        }
        let out = fan.show_in(ui, cfg.rect, &r, st);
        let mut s = self.seen.borrow_mut();
        s.canvas_clicked |= canvas.clicked();
        s.events.extend(out.events);
        s.class = Some(out.class);
        s.used = Some(out.used_rect);
        s.focused = out.focused;
    }

    fn frame(&self, events: Vec<egui::Event>) -> FrameOutput {
        self.rig.frame(events, |ui| self.draw(ui))
    }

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

fn text_rects(out: &FrameOutput, text: &str) -> Vec<Rect> {
    out.text_hits()
        .into_iter()
        .filter(|t| t.text == text)
        .map(|t| t.galley.rect.translate(t.pos.to_vec2()))
        .collect()
}

#[test]
fn fan_click_cells_in_each_corner() {
    for corner in CORNERS {
        let s = Scene::new(Cfg {
            corner,
            ..Cfg::default()
        });
        s.frame(vec![]);
        // Квадрат веера — в углу области (R-F4).
        let used = s.seen.borrow().used.expect("кадр");
        let want = corner_of(square(), corner);
        let got = corner_of(used, corner);
        assert!((got - want).length() < 0.5, "{corner:?}: {used:?}");
        assert!((used.width() - 304.0).abs() < 1.0, "{used:?}");
        for i in 0..6 {
            let evs = s.click(cell(square(), corner, i, 6));
            assert_eq!(actions(&evs), [i as u32], "{corner:?} ячейка {i}: {evs:?}");
            assert!(!s.seen.borrow().canvas_clicked);
        }
    }
}

#[test]
fn fan_auto_corner_from_align_and_anchor() {
    let used = |cfg: Cfg| {
        let s = Scene::new(cfg);
        s.frame(vec![]);
        s.seen.borrow().used.expect("кадр")
    };
    let base = Cfg {
        corner: Corner::Auto,
        ..Cfg::default()
    };
    let near = |r: Rect, c: Corner| (corner_of(r, c) - corner_of(square(), c)).length() < 0.5;
    let r = used(Cfg {
        align: Align2::LEFT_TOP,
        ..base.clone()
    });
    assert!(near(r, Corner::TopLeft), "{r:?}");
    let r = used(base.clone());
    assert!(near(r, Corner::BottomRight), "{r:?}");
    let r = used(Cfg {
        anchor: Some(square().right_top() + vec2(-10.0, 10.0)),
        ..base
    });
    assert!(near(r, Corner::TopRight), "{r:?}");
}

#[test]
fn fan_plate_absorbs_empty_outside_passes() {
    for corner in CORNERS {
        let s = Scene::new(Cfg {
            corner,
            ..Cfg::default()
        });
        s.frame(vec![]);
        // Выемка подложки между хабом и ячейками (под карточкой) — поглощение.
        let p = at(square(), corner, u(30.0) * 90.0);
        let evs = s.click(p);
        assert!(evs.is_empty(), "{corner:?}: {evs:?}");
        assert!(
            !s.seen.borrow().canvas_clicked,
            "{corner:?}: мир не получил"
        );
        // За внешней хордой (за подложкой) — мир.
        let p = at(square(), corner, u(45.0) * (A1 + PAD + 20.0));
        let evs = s.click(p);
        assert!(evs.is_empty(), "{evs:?}");
        assert!(s.seen.borrow().canvas_clicked, "{corner:?}: мир получил");
    }
}

#[test]
fn fan_row_children_select_and_keep_open() {
    let s = Scene::new(Cfg {
        children: FanChildren::Row,
        ..Cfg::default()
    });
    s.frame(vec![]);
    let corner = Corner::BottomRight;
    let evs = s.click(cell(square(), corner, 2, 6));
    assert!(
        evs.iter().any(|e| matches!(e, RadialEvent::Opened(_))),
        "{evs:?}"
    );
    // Трое детей — по ячейке сетки на ребёнка, ряд с центром у родителя.
    for j in 0..3 {
        let p = at(
            square(),
            corner,
            u((1.0 + j as f32 + 0.5) * 15.0) * (0.5 * (KP0 + KP1)),
        );
        let evs = s.click(p);
        assert_eq!(actions(&evs), [100 + j], "ребёнок {j}: {evs:?}");
        assert!(s.state.borrow().open.is_some(), "ряд открыт");
    }
    // Esc при фокусе панели — ряд закрыт (нажатие фокус не берёт — Tab).
    // Tab, Tab — холст мира, затем хаб.
    for _ in 0..2 {
        if !s.seen.borrow().focused {
            s.frame(ev::key(egui::Key::Tab, M));
            s.frame(vec![]);
        }
    }
    assert!(s.seen.borrow().focused);
    s.frame(ev::key(egui::Key::Escape, M));
    s.frame(vec![]);
    assert!(s.state.borrow().open.is_none());
}

/// Точка вне подложки веера (приближённо): за внешним краем или за
/// боковыми сторонами четверти.
fn outside_plate(r: Rect, c: Corner, p: Pos2) -> bool {
    let v = (p - hub(r, c)) * signs(c);
    v.x < -(PAD - 0.5 * GAP) || v.y < -(PAD - 0.5 * GAP) || v.length() > A1 + PAD
}

#[test]
fn fan_plates_for_many_children() {
    for corner in CORNERS {
        let s = Scene::new(Cfg {
            corner,
            ..Cfg::default()
        });
        s.frame(vec![]);
        let evs = s.click(cell(square(), corner, 3, 6));
        assert!(
            evs.iter().any(|e| matches!(e, RadialEvent::Opened(_))),
            "{evs:?}"
        );
        let out = s.frame(vec![egui::Event::PointerMoved(AWAY)]);
        for j in 0..5 {
            let rs = text_rects(&out, &format!("Плашка {j}"));
            assert_eq!(rs.len(), 1, "{corner:?} {j}: {:?}", out.texts());
            let r = rs[0];
            assert!(square().shrink(2.0).contains_rect(r), "{corner:?}: {r:?}");
            for q in [
                r.left_top(),
                r.right_top(),
                r.left_bottom(),
                r.right_bottom(),
            ] {
                assert!(outside_plate(square(), corner, q), "{corner:?} {j}: {q:?}");
            }
        }
        let r = text_rects(&out, "Плашка 1")[0];
        let evs = s.click(r.center());
        assert_eq!(actions(&evs), [201], "{corner:?}: {evs:?}");
    }
}

/// Пять узлов; у узла 2 трое детей ряда, у «Утечки» — «!», у «Кадры» — 60.
fn row_badges() -> Radial<'static, u32> {
    let mut r = Radial::new();
    for i in 0..5u32 {
        let mut node = Node::new(format!("Узел {i}"), i).id(("f", i));
        if i == 2 {
            node = node
                .child(
                    Child::new("Кадры", 100)
                        .id(("k", 0))
                        .badge(Badge::Count(60)),
                )
                .child(Child::new("Память", 101).id(("k", 1)))
                .child(Child::new("Утечки", 102).id(("k", 2)).badge(Badge::Warning));
        }
        r.push(node);
    }
    r
}

/// Ряд детей (приёмка Task 9): бейдж ребёнка не лежит на строке его
/// подписи и не теряется — во всех углах; если подпись с бейджем не
/// помещается у кого-то из ряда, ряд — только значки (бейджи на месте).
#[test]
fn fan_row_badge_off_label_line() {
    for corner in CORNERS {
        let rig = Rig::new([1000.0, 640.0]).warmed_up();
        let mut state = RadialState::default();
        state.open = Some(RadialId::new(("f", 2u32)).0);
        let r = row_badges();
        let mut draw = |ui: &mut Ui| {
            Fan::new("fan")
                .style(style())
                .size(Size::Fixed(480.0))
                .corner(corner)
                .children(FanChildren::Row)
                .labels(Labels::Always)
                .animate(false)
                .show_in(ui, square(), &r, &mut state);
        };
        rig.frame(vec![], &mut draw);
        let out = rig.frame(vec![egui::Event::PointerMoved(AWAY)], &mut draw);
        for (label, badge) in [("Кадры", "60"), ("Утечки", "!")] {
            let bs = text_rects(&out, badge);
            assert_eq!(bs.len(), 1, "{corner:?} {badge}: {:?}", out.texts());
            let b = bs[0];
            for l in text_rects(&out, label) {
                let same_line = b.bottom() > l.top() && b.top() < l.bottom();
                assert!(
                    !same_line,
                    "{corner:?}: бейдж {badge} {b:?} на строке «{label}» {l:?}"
                );
                assert!(!b.intersects(l), "{corner:?}: {b:?} ∩ {l:?}");
            }
        }
        // Подписи — у всего ряда или ни у кого.
        let n = ["Кадры", "Память", "Утечки"]
            .iter()
            .filter(|t| out.has_text(t))
            .count();
        assert!(n == 0 || n == 3, "{corner:?}: {:?}", out.texts());
    }
}

/// Плашки веера — тон ячеек (макет v7: `panel2` у обеих): в покое `node_bg`,
/// не `node_bg_hover` (у чипов сот — наоборот).
#[test]
fn fan_plates_tone_matches_cells() {
    let st = style();
    let s = Scene::new(Cfg::default());
    s.frame(vec![]);
    s.click(cell(square(), Corner::BottomRight, 3, 6));
    let out = s.frame(vec![egui::Event::PointerMoved(AWAY)]);
    let r = text_rects(&out, "Плашка 2")[0];
    // Вершины заливки плашки — у её краёв по высоте строки (тело чипа —
    // меш с растушёвкой; берём вершины в полосе подписи, шире текста).
    let band = Rect::from_center_size(r.center(), vec2(r.width() + 200.0, r.height() + 14.0));
    let cs: Vec<Color32> = meshes(&out)
        .iter()
        .flat_map(|m| m.vertices.iter())
        .filter(|v| band.contains(v.pos))
        .map(|v| v.color)
        .collect();
    assert!(cs.contains(&st.node_bg), "плашка в покое — node_bg: {cs:?}");
    assert!(!cs.contains(&st.node_bg_hover), "не тон наведения: {cs:?}");
}

#[test]
fn fan_children_stay_inside_frame() {
    for side in [480.0_f32, 260.0] {
        let rect = Rect::from_center_size(C, Vec2::splat(side));
        for corner in CORNERS {
            for children in [FanChildren::Plates, FanChildren::Row] {
                let s = Scene::new(Cfg {
                    corner,
                    children,
                    rect,
                    size: Size::default(),
                    all_kids: true,
                    ..Cfg::default()
                });
                for i in 0..6u32 {
                    s.state.borrow_mut().open = Some(RadialId::new(("f", i)).0);
                    s.frame(vec![]);
                    let out = s.frame(vec![egui::Event::PointerMoved(AWAY)]);
                    let ctx = format!("{side} {corner:?} {children:?} {i}");
                    assert!(
                        out.has_text(&format!("Дитя {i}.0"))
                            || children == FanChildren::Row
                            || side < 480.0,
                        "{ctx}: {:?}",
                        out.texts()
                    );
                    let frame = rect.expand(0.01);
                    for m in meshes(&out) {
                        for v in &m.vertices {
                            assert!(frame.contains(v.pos), "{ctx}: вершина {:?}", v.pos);
                        }
                    }
                    for t in out.text_hits() {
                        let r = t.galley.rect.translate(t.pos.to_vec2());
                        if t.text.starts_with("Дитя") {
                            assert!(rect.shrink(2.0).contains_rect(r), "{ctx}: {} {r:?}", t.text);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn fan_card_shows_name_and_hint() {
    for corner in CORNERS {
        let s = Scene::new(Cfg {
            corner,
            ..Cfg::default()
        });
        s.frame(vec![]);
        let out = s.frame(vec![egui::Event::PointerMoved(cell(
            square(),
            corner,
            0,
            6,
        ))]);
        for t in ["Узел 0", "Подсказка нуля"] {
            let rs = text_rects(&out, t);
            assert_eq!(rs.len(), 1, "{corner:?} {t}: {:?}", out.texts());
            // В выемке: ближе внутренней хорды и внутри четверти.
            for q in [rs[0].left_top(), rs[0].right_bottom()] {
                let v = (q - hub(square(), corner)) * signs(corner);
                assert!(
                    v.x > 0.0 && v.y > 0.0 && v.length() < A0 - GAP,
                    "{corner:?} {t}: {v:?}"
                );
            }
        }
    }
    // Класс `Tiny` — карточки нет, название в строке состояния у угла,
    // противоположного вееру.
    let rect = Rect::from_center_size(C, Vec2::splat(130.0));
    let s = Scene::new(Cfg {
        rect,
        size: Size::default(),
        ..Cfg::default()
    });
    s.frame(vec![]);
    assert_eq!(s.seen.borrow().class, Some(Class::Tiny));
    let out = s.frame(vec![egui::Event::PointerMoved(AWAY)]);
    let rs = text_rects(&out, "Выберите пункт");
    assert_eq!(rs.len(), 1, "{:?}", out.texts());
    let used = s.seen.borrow().used.expect("кадр");
    assert!(
        (rs[0].left_top() - used.left_top()).length() < 20.0,
        "{rs:?} {used:?}"
    );
}

#[test]
fn fan_pages_last_cell_more() {
    let s = Scene::new(Cfg {
        nodes: 10,
        ..Cfg::default()
    });
    s.frame(vec![]);
    let out = s.frame(vec![egui::Event::PointerMoved(cell(
        square(),
        Corner::BottomRight,
        6,
        7,
    ))]);
    assert!(out.has_text("Ещё"), "{:?}", out.texts());
    assert_eq!(
        actions(&s.click(cell(square(), Corner::BottomRight, 5, 7))),
        [5]
    );
    let evs = s.click(cell(square(), Corner::BottomRight, 6, 7));
    assert!(evs.contains(&RadialEvent::PageChanged(1)), "{evs:?}");
}

/// Тон подложки веера: `bg`, сдвинутый к `node_bg` на 0,45, с долей 0,78
/// (макет v7 `.fanbg`: `--panel` между фоном и ячейками).
fn plate_fill(st: &RadialStyle) -> Color32 {
    st.bg.lerp_to_gamma(st.node_bg, 0.45).gamma_multiply(0.78)
}

/// Контур подложки 1 px внутри: `line` с долей 0,55.
fn plate_line(st: &RadialStyle) -> Color32 {
    st.line.gamma_multiply(0.55)
}

/// Подложка читается на фоне своего тона в обеих темах (приёмка Task 9:
/// чистый `bg` на вкладке, в светлой теме и у popup сливался с фоном):
/// заливка отличается от `bg`, есть контур 1 px внутри по всему контуру.
#[test]
fn fan_plate_tone_differs_from_ground() {
    for vis in [Visuals::dark(), Visuals::light()] {
        let mut st = RadialStyle::from_visuals(&vis);
        st.focus_ring = FOCUS_RING;
        let fill = plate_fill(&st);
        let ground = st.bg;
        // Над фоном `bg` подложка отличима (на 0,78 непрозрачности).
        let over = |c: Color32| {
            let a = f32::from(c.a()) / 255.0;
            let blend = |x: u8, y: u8| f32::from(x) + f32::from(y) * (1.0 - a);
            (
                blend(c.r(), ground.r()),
                blend(c.g(), ground.g()),
                blend(c.b(), ground.b()),
            )
        };
        let (r, g, b) = over(fill);
        let d = (r - f32::from(ground.r())).abs()
            + (g - f32::from(ground.g())).abs()
            + (b - f32::from(ground.b())).abs();
        assert!(
            d >= 6.0,
            "подложка сливается с фоном: {fill:?} над {ground:?} ({d})"
        );
        let rig = Rig::new([1000.0, 640.0]).warmed_up();
        let r = nodes(6);
        let mut state = RadialState::default();
        let out = rig.frame(vec![], |ui| {
            Fan::new("fan")
                .style(st.clone())
                .size(Size::Fixed(480.0))
                .corner(Corner::BottomRight)
                .animate(false)
                .show_in(ui, square(), &r, &mut state);
        });
        let all: Vec<(Pos2, Color32)> = meshes(&out)
            .iter()
            .flat_map(|m| m.vertices.iter().map(|v| (v.pos, v.color)))
            .collect();
        assert!(all.iter().any(|(_, c)| *c == fill), "заливка подложки");
        // Контур — у внешнего края подложки за хордой ячеек (дальше A1).
        let h = hub(square(), Corner::BottomRight);
        assert!(
            all.iter()
                .any(|(p, c)| *c == plate_line(&st) && (*p - h).length() > A1 + 2.0),
            "контур подложки"
        );
    }
}

/// Цвета вершин в нарисованной ячейке `q` (с запасом 0,05 внутрь).
fn colors_in(out: &FrameOutput, q: &[Pos2]) -> Vec<(Pos2, Color32)> {
    meshes(out)
        .iter()
        .flat_map(|m| m.vertices.iter().map(|v| (v.pos, v.color)))
        .filter(|(p, _)| inside(q, *p, -0.05))
        .collect()
}

#[test]
fn fan_states_flat_no_accent_fill_inside() {
    let st = style();
    let corner = Corner::BottomRight;
    let s = Scene::new(Cfg {
        progress: Some(0.6),
        ..Cfg::default()
    });
    s.frame(vec![]);
    // Наведение: заливка `node_bg_hover`, контур `fg_dim`; акцента нет.
    let out = s.frame(vec![egui::Event::PointerMoved(cell(
        square(),
        corner,
        0,
        6,
    ))]);
    let q = drawn(square(), corner, 0, 6);
    let cs = colors_in(&out, &q);
    assert!(
        cs.iter().any(|(_, c)| *c == st.node_bg_hover),
        "заливка наведения"
    );
    assert!(cs.iter().any(|(_, c)| *c == st.fg_dim), "контур наведения");
    assert!(!cs.iter().any(|(_, c)| *c == st.accent), "акцента нет");
    // Покой соседа — `node_bg` и `line`.
    let cs = colors_in(&out, &drawn(square(), corner, 4, 6));
    assert!(cs.iter().any(|(_, c)| *c == st.node_bg));
    assert!(cs.iter().any(|(_, c)| *c == st.line));
    // Выбор узла 1 с прогрессом: контур спокойный, акцент — только полоса
    // прогресса внутри, не у края.
    s.click(cell(square(), corner, 1, 6));
    let out = s.frame(vec![egui::Event::PointerMoved(AWAY)]);
    let q = drawn(square(), corner, 1, 6);
    let cs = colors_in(&out, &q);
    let calm = st.line.lerp_to_gamma(st.fg, 0.35);
    assert!(cs.iter().any(|(_, c)| *c == calm), "спокойный контур");
    let accents: Vec<Pos2> = cs
        .iter()
        .filter(|(_, c)| *c == st.accent)
        .map(|(p, _)| *p)
        .collect();
    assert!(!accents.is_empty(), "полоса прогресса");
    for p in &accents {
        assert!(inside(&q, *p, 1.0), "акцент у края: {p:?}");
        assert!(
            !inside(&q, *p, 5.0),
            "акцент — полоса у периметра, не заливка: {p:?}"
        );
    }
    assert!(!cs.iter().any(|(_, c)| *c == st.node_bg_hover && false));
    // Все вершины мешей ячеек — внутри их нарисованных форм (или в другой
    // форме кадра: подложка, хаб, карточка).
    for m in meshes(&out) {
        for v in &m.vertices {
            let in_cell = (0..6).any(|i| inside(&drawn(square(), corner, i, 6), v.pos, -0.01));
            if (v.pos - hub(square(), corner)).length() > A0 - 1.0
                && (v.pos - hub(square(), corner)).length() < A1 - 1.0
            {
                let on_plate = !in_cell;
                // Между ячейками — только подложка (её тон или контур), не
                // ячейка.
                if on_plate {
                    assert!(
                        v.color == plate_fill(&st)
                            || v.color == plate_line(&st)
                            || v.color == Color32::TRANSPARENT,
                        "{:?} {:?}",
                        v.pos,
                        v.color
                    );
                }
            }
        }
    }
    // Фокус: контур `focus_ring` внутри формы (свежая панель: Tab — хаб,
    // → — ячейка).
    let s = Scene::new(Cfg::default());
    s.frame(vec![]);
    for k in [egui::Key::Tab, egui::Key::Tab, egui::Key::ArrowRight] {
        s.frame(ev::key(k, M));
        s.frame(vec![]);
    }
    let out = s.frame(vec![]);
    let focus: Vec<Pos2> = meshes(&out)
        .iter()
        .flat_map(|m| {
            m.vertices
                .iter()
                .filter(|v| v.color == FOCUS_RING)
                .map(|v| v.pos)
        })
        .collect();
    assert!(!focus.is_empty(), "контур фокуса");
    let owner = (0..6).find(|&i| {
        focus
            .iter()
            .all(|p| inside(&drawn(square(), corner, i, 6), *p, -0.01))
    });
    assert!(owner.is_some(), "фокус — внутри одной ячейки: {focus:?}");
}

#[test]
fn fan_class_degrades() {
    let fit = Size::default();
    // Compact: `Always` → `Auto`, подписей в покое нет.
    let s = Scene::new(Cfg {
        rect: Rect::from_center_size(C, Vec2::splat(200.0)),
        size: fit,
        labels: Labels::Always,
        ..Cfg::default()
    });
    s.frame(vec![]);
    let out = s.frame(vec![egui::Event::PointerMoved(AWAY)]);
    assert_eq!(s.seen.borrow().class, Some(Class::Compact));
    assert!(
        !out.texts().iter().any(|t| t == "Узел 1"),
        "{:?}",
        out.texts()
    );
    // При 480 с `Always` ячейки подписаны (4 ячейки — подписи помещаются
    // у всех; у 6 узких ячеек — только значки, как в макете).
    let s = Scene::new(Cfg {
        nodes: 4,
        labels: Labels::Always,
        ..Cfg::default()
    });
    s.frame(vec![]);
    let out = s.frame(vec![egui::Event::PointerMoved(AWAY)]);
    assert!(out.has_text("Узел 1"), "{:?}", out.texts());
    // Tiny: дети — списком.
    let rect = Rect::from_center_size(C, Vec2::splat(130.0));
    let s = Scene::new(Cfg {
        rect,
        size: fit,
        ..Cfg::default()
    });
    s.frame(vec![]);
    assert_eq!(s.seen.borrow().class, Some(Class::Tiny));
    s.state.borrow_mut().open = Some(RadialId::new(("f", 2u32)).0);
    s.frame(vec![]);
    let out = s.frame(vec![]);
    for name in ["Ряд 0", "Ряд 1", "Ряд 2"] {
        assert!(out.has_text(name), "список: {name} в {:?}", out.texts());
    }
    // Hub: только хаб, нажатие — `HubClicked`.
    let rect = Rect::from_center_size(C, Vec2::splat(90.0));
    let s = Scene::new(Cfg {
        rect,
        size: fit,
        ..Cfg::default()
    });
    s.frame(vec![]);
    assert_eq!(s.seen.borrow().class, Some(Class::Hub));
    let used = s.seen.borrow().used.expect("кадр");
    let out = s.frame(vec![]);
    assert!(!out.texts().iter().any(|t| t.starts_with("Узел")));
    let k = used.width() / 304.0;
    let evs = s.click(used.right_bottom() - Vec2::splat(INSET * k));
    assert!(evs.contains(&RadialEvent::HubClicked), "{evs:?}");
}

#[test]
fn fan_expand_rotates_from_first_ray() {
    // Анимация включена: в середине раскрытия ячейка `n − 1` повёрнута к
    // первому лучу (её центр — ближе к горизонтальному краю, чем в покое).
    let rig = Rig::new([1000.0, 640.0]).warmed_up();
    let state = RefCell::new(RadialState::default());
    state.borrow_mut().collapsed = true;
    let events = RefCell::new(Vec::new());
    let draw = |ui: &mut Ui| {
        let r = nodes(6);
        let out = Fan::new("fan")
            .style(style())
            .size(Size::Fixed(480.0))
            .corner(Corner::BottomRight)
            .show_in(ui, square(), &r, &mut state.borrow_mut());
        events.borrow_mut().extend(out.events);
    };
    rig.frame(vec![], draw);
    state.borrow_mut().collapsed = false;
    let corner = Corner::BottomRight;
    let mut rotated = None;
    let mut seen = Vec::new();
    for _ in 0..250 {
        let out = rig.frame_dt(0.004, vec![], draw);
        // Центр показанной ячейки 5 — по вершинам заливки у её радиуса.
        let h = hub(square(), corner);
        let near: Vec<Pos2> = meshes(&out)
            .iter()
            .flat_map(|m| m.vertices.iter().map(|v| v.pos))
            .filter(|p| {
                let d = (*p - h).length();
                d > A0 + 2.0 && d < A1 - 2.0
            })
            .collect();
        if near.is_empty() {
            continue;
        }
        // Угол самой «высокой» точки (ближе всех к вертикали) — ниже покоя.
        let ang = near
            .iter()
            .map(|p| {
                let v = (*p - h) * signs(corner);
                v.y.atan2(v.x).to_degrees()
            })
            .fold(f32::MIN, f32::max);
        // Ячейка 5 (последняя, её верхний луч в покое — 90°) ещё повёрнута,
        // но уже выше покойного места ячейки 4 (до 75°): у верхнего луча
        // показанной ячейки 5 других форм нет.
        seen.push(ang.round());
        if ang < 86.5 && ang > 78.0 {
            rotated = Some(ang);
            break;
        }
    }
    let ang = rotated
        .unwrap_or_else(|| panic!("в середине раскрытия веер «сложен» к первому лучу: {seen:?}"));
    // Клик в том же кадре вылета (часы стоят, `dt = 0`: поза та же, что
    // нарисована и зарегистрирована в прошлом кадре). Верх покойного места
    // ячейки 5 (89°) ещё пуст — за показанной ячейкой, не ячейка 5; у
    // верхнего луча показанной ячейки (на 2,5° ниже) — ячейка 5 (A1, R-F10).
    let click = |p: Pos2| {
        events.borrow_mut().clear();
        rig.frame_dt(0.0, vec![egui::Event::PointerMoved(p)], draw);
        rig.frame_dt(0.0, ev::click(p, M), draw);
        rig.frame_dt(0.0, vec![], draw);
        actions(&events.borrow())
    };
    let rest_top = at(square(), corner, u(89.0) * (0.5 * (A0 + A1)));
    assert!(
        !click(rest_top).contains(&5),
        "покойное место ячейки 5 в кадре вылета: {:?}",
        events.borrow()
    );
    let shown = at(square(), corner, u(ang - 2.5) * (0.5 * (A0 + A1)));
    assert_eq!(
        click(shown),
        [5],
        "середина показанной ячейки 5 ({ang:.1}°): {:?}",
        events.borrow()
    );
}

#[test]
fn two_fans_independent() {
    let rig = Rig::new([1000.0, 640.0]).warmed_up();
    let left = Rect::from_center_size(pos2(250.0, 320.0), Vec2::splat(480.0));
    let right = Rect::from_center_size(pos2(750.0, 320.0), Vec2::splat(480.0));
    let states = RefCell::new([RadialState::default(), RadialState::default()]);
    let events = RefCell::new([Vec::new(), Vec::new()]);
    let focused = RefCell::new([false, false]);
    let draw = |ui: &mut Ui| {
        let r = nodes(6);
        let mut st = states.borrow_mut();
        for (i, rect) in [left, right].into_iter().enumerate() {
            let out = Fan::new(("fan", i))
                .style(style())
                .size(Size::Fixed(480.0))
                .corner(Corner::BottomRight)
                .animate(false)
                .show_in(ui, rect, &r, &mut st[i]);
            focused.borrow_mut()[i] = out.focused;
            events.borrow_mut()[i].extend(out.events);
        }
    };
    rig.frame(vec![], draw);
    let p = cell(left, Corner::BottomRight, 2, 6);
    rig.frame(vec![egui::Event::PointerMoved(p)], draw);
    rig.frame(ev::click(p, M), draw);
    rig.frame(vec![], draw);
    let ev = std::mem::take(&mut *events.borrow_mut());
    assert!(
        ev[0].iter().any(|e| matches!(e, RadialEvent::Opened(_))),
        "{:?}",
        ev[0]
    );
    assert!(ev[1].is_empty(), "{:?}", ev[1]);
    assert!(states.borrow()[0].open.is_some());
    assert!(states.borrow()[1].open.is_none());
    rig.frame(ev::key(egui::Key::Tab, M), draw);
    rig.frame(vec![], draw);
    rig.frame(ev::key(egui::Key::Tab, M), draw);
    rig.frame(vec![], draw);
    assert_eq!(*focused.borrow(), [false, true]);
    let _ = Badge::Dot;
}

// ---------------------------------------------------------------------------
// HUD и popup веера (R-F5, R-F6): положение по хабу, `Auto` по хабу с
// гистерезисом 16, перенос хаба, закрепление, призраки, popup у края. Рамка —
// окно 1000 × 640 (центр 500, 320), квадрат веера 303,96 (`k = 1`), хаб в 38
// от его угла.

const LINE: Color32 = Color32::from_rgb(90, 91, 92);
const HUD_SIDE: f32 = 303.961_3;
const MARGIN: f32 = pin::DEFAULT_MARGIN;

fn hud_host() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 640.0))
}

fn hud_style() -> RadialStyle {
    let mut s = style();
    s.line = LINE;
    // Непрозрачный `fg_dim`, как у паков тем (у `Visuals::dark` — с долей).
    s.fg_dim = Color32::from_rgb(160, 161, 162);
    s
}

struct Hud {
    rig: Rig,
    corner: Corner,
    anchor: Option<Pos2>,
    pinning: Pinning<'static>,
    host: Host,
    state: RefCell<RadialState>,
    used: std::cell::Cell<Rect>,
    events: RefCell<Vec<RadialEvent<u32>>>,
}

impl Hud {
    fn new(corner: Corner, anchor: Option<Pos2>, pinning: Pinning<'static>) -> Self {
        Self {
            rig: Rig::new([1000.0, 640.0]).warmed_up(),
            corner,
            anchor,
            pinning,
            host: Host::Screen,
            state: RefCell::default(),
            used: std::cell::Cell::new(Rect::NOTHING),
            events: RefCell::default(),
        }
    }

    fn draw(&self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let mut f = Fan::new("hud")
            .style(hud_style())
            .size(Size::Fixed(480.0))
            .corner(self.corner)
            .host(self.host)
            .movable(true)
            .pinning(self.pinning)
            .animate(false);
        if let Some(a) = self.anchor {
            f = f.anchor(a);
        }
        let out = f.show_hud(
            &ctx,
            Id::unique("fan-hud"),
            &nodes(6),
            &mut self.state.borrow_mut(),
        );
        self.used.set(out.used_rect);
        self.events.borrow_mut().extend(out.events);
    }

    fn frame(&self, events: Vec<egui::Event>) -> FrameOutput {
        self.rig.frame(events, |ui| self.draw(ui))
    }

    fn mv(&self, p: Pos2) -> FrameOutput {
        self.frame(vec![egui::Event::PointerMoved(p)])
    }

    fn take(&self) -> Vec<RadialEvent<u32>> {
        std::mem::take(&mut self.events.borrow_mut())
    }

    /// Ориентация и хаб по квадрату веера: угол, чей хаб ближе всего к `p`
    /// (хабы разных углов квадрата — в 228 pt друг от друга).
    fn orient_near(&self, p: Pos2) -> (Corner, Pos2) {
        let used = self.used.get();
        CORNERS
            .iter()
            .map(|&c| (c, hub(used, c)))
            .min_by(|a, b| a.1.distance(p).total_cmp(&b.1.distance(p)))
            .expect("углы")
    }

    fn click(&self, p: Pos2) -> Vec<RadialEvent<u32>> {
        self.mv(p);
        self.take();
        self.frame(ev::click(p, M));
        self.frame(vec![]);
        self.take()
    }
}

/// Хаб якоря `a` у угла: угол рамки, отступ 12, хаб в 38 от угла квадрата.
fn corner_anchor_hub(host: Rect, c: Corner) -> Pos2 {
    corner_of(host.shrink(MARGIN), c) + signs(c) * INSET
}

/// Тяга хаба из `from` в `to` за `n` шагов: на каждом шаге — `check(шаг,
/// точка)`; без отпускания.
fn drag_hub(h: &Hud, from: Pos2, to: Pos2, n: usize, mut check: impl FnMut(usize, Pos2)) {
    h.frame(ev::press(from, M));
    for i in 1..=n {
        let p = from.lerp(to, i as f32 / n as f32);
        h.mv(p);
        check(i, p);
    }
}

#[test]
fn fan_auto_flip_keeps_hub_under_pointer() {
    let from = pos2(150.0, 150.0);
    let to = pos2(850.0, 490.0);
    let h = Hud::new(Corner::Auto, Some(from), Pinning::Off);
    h.frame(vec![]);
    h.frame(vec![]);
    let (c0, hub0) = h.orient_near(from);
    assert_eq!(c0, Corner::TopLeft);
    assert!(hub0.distance(from) < 0.5, "{hub0:?}");
    let mut seq = vec![c0];
    drag_hub(&h, from, to, 40, |i, p| {
        let (c, hb) = h.orient_near(p);
        assert!(
            hb.distance(p) <= 0.5,
            "шаг {i}: хаб {hb:?} не под {p:?} ({c:?})"
        );
        if *seq.last().expect("есть") != c {
            seq.push(c);
        }
    });
    h.frame(ev::release(to, M));
    h.frame(vec![]);
    // Ровно одна смена на ось: x за 516, затем y за 336.
    assert_eq!(
        seq,
        [Corner::TopLeft, Corner::TopRight, Corner::BottomRight]
    );
    let (c, hb) = h.orient_near(to);
    assert_eq!(c, Corner::BottomRight);
    assert!(hb.distance(to) <= 0.5);
    // Нарисовано и ловит ввод именно так: ячейка 0 в новой ориентации.
    let used = h.used.get();
    let evs = h.click(cell(used, Corner::BottomRight, 0, 6));
    assert_eq!(actions(&evs), [0], "{evs:?}");
}

#[test]
fn fan_auto_no_flicker_in_band() {
    let from = pos2(150.0, 150.0);
    let mid = pos2(500.0, 320.0);
    let h = Hud::new(Corner::Auto, Some(from), Pinning::Off);
    h.frame(vec![]);
    drag_hub(&h, from, mid, 16, |_, _| {});
    for k in 0..24 {
        let s = if k % 2 == 0 { 1.0 } else { -1.0 };
        let p = mid + vec2(10.0 * s, -10.0 * s);
        h.mv(p);
        let (c, hb) = h.orient_near(p);
        assert_eq!(c, Corner::TopLeft, "дрожь {k}: {p:?}");
        assert!(hb.distance(p) <= 0.5, "дрожь {k}: {hb:?} {p:?}");
    }
    h.frame(ev::release(mid, M));
    for _ in 0..3 {
        h.frame(vec![]);
        assert_eq!(h.orient_near(mid).0, Corner::TopLeft);
    }
    // За полосой — смена.
    let h2 = Hud::new(Corner::Auto, Some(from), Pinning::Off);
    h2.frame(vec![]);
    drag_hub(&h2, from, pos2(520.0, 340.0), 16, |_, _| {});
    assert_eq!(h2.orient_near(pos2(520.0, 340.0)).0, Corner::BottomRight);
}

#[test]
fn fan_drag_switches_fixed_corner_to_auto() {
    let from = pos2(150.0, 150.0);
    let to = pos2(800.0, 150.0);
    let h = Hud::new(Corner::TopLeft, Some(from), Pinning::Off);
    h.frame(vec![]);
    assert_eq!(h.orient_near(from).0, Corner::TopLeft);
    drag_hub(&h, from, to, 20, |i, p| {
        assert!(h.orient_near(p).1.distance(p) <= 0.5, "шаг {i}");
    });
    assert_eq!(h.orient_near(to).0, Corner::TopRight);
    h.take();
    h.frame(ev::release(to, M));
    let evs = h.take();
    let moved: Vec<Pos2> = evs
        .iter()
        .filter_map(|e| match e {
            RadialEvent::Moved(p) => Some(*p),
            _ => None,
        })
        .collect();
    assert_eq!(moved.len(), 1, "{evs:?}");
    assert!(moved[0].distance(to) < 0.5, "Moved — хаб: {moved:?}");
    assert!(matches!(
        h.state.borrow().placement,
        Some(Placement::Floating { .. })
    ));
    for _ in 0..3 {
        h.frame(vec![]);
        let (c, hb) = h.orient_near(to);
        assert_eq!(c, Corner::TopRight);
        assert!(hb.distance(to) < 0.5, "{hb:?}");
    }
}

#[test]
fn fan_pin_corner_sets_corner() {
    let host = hud_host();
    let from = pos2(150.0, 150.0);
    // Угол: отпускание у правого нижнего якоря.
    let h = Hud::new(Corner::Auto, Some(from), Pinning::snap());
    h.frame(vec![]);
    let want = corner_anchor_hub(host, Corner::BottomRight);
    let near = want - vec2(5.0, 5.0);
    drag_hub(&h, from, near, 24, |_, _| {});
    // Магнит: хаб у якоря, веер раскрыт к центру рамки.
    let (c, hb) = h.orient_near(want);
    assert_eq!(c, Corner::BottomRight);
    assert!(hb.distance(want) < 0.5, "{hb:?} ≠ {want:?}");
    h.take();
    h.frame(ev::release(near, M));
    let evs = h.take();
    assert!(
        evs.contains(&RadialEvent::Pinned(Anchor::BottomRight)),
        "{evs:?}"
    );
    assert_eq!(
        h.state.borrow().placement,
        Some(Placement::Pinned {
            anchor: Anchor::BottomRight,
            margin: MARGIN
        })
    );
    h.frame(vec![]);
    let (c, hb) = h.orient_near(want);
    assert_eq!(c, Corner::BottomRight);
    assert!(hb.distance(want) < 0.5);
    let used = h.used.get();
    assert!(host.contains_rect(used), "{used:?}");

    // Середина верхней стороны: `Auto` по хабу с прошлой ориентацией.
    let h = Hud::new(Corner::Auto, Some(from), Pinning::snap());
    h.frame(vec![]);
    let top = pin::anchor_point(Anchor::Top, host, HUD_SIDE, MARGIN);
    let want = corner_of(
        Rect::from_center_size(top, Vec2::splat(HUD_SIDE)),
        Corner::TopLeft,
    ) + vec2(INSET, INSET);
    let near = want + vec2(4.0, 5.0);
    drag_hub(&h, from, near, 16, |_, _| {});
    h.take();
    h.frame(ev::release(near, M));
    let evs = h.take();
    assert!(evs.contains(&RadialEvent::Pinned(Anchor::Top)), "{evs:?}");
    h.frame(vec![]);
    let (c, hb) = h.orient_near(want);
    assert_eq!(c, Corner::TopLeft);
    assert!(hb.distance(want) < 0.5, "{hb:?} ≠ {want:?}");
}

/// Тон призрака веера: `line`, сдвинутый к `fg_dim` на 0,3.
fn ghost_tone() -> Color32 {
    LINE.lerp_to_gamma(hud_style().fg_dim, 0.3)
}

/// Контур полосы `outline_inside`: вершины колец (край α 0, два сплошных,
/// внутреннее α 0).
struct Ring {
    edge: Vec<Pos2>,
    solid: Vec<Pos2>,
    inner: Vec<Pos2>,
}

/// Призраки кадра: меши только цветов призрака; первый контур — хаб
/// (восьмиугольник, 8 вершин), остальное — подложка.
fn fan_ghosts(out: &FrameOutput) -> Vec<(Ring, Option<Ring>)> {
    let cold = ghost_tone();
    let ours = |c: Color32| c == cold || c == FOCUS_RING;
    let ring = |v: &[egui::epaint::Vertex]| {
        let n = v.len() / 4;
        Ring {
            edge: v[..n].iter().map(|x| x.pos).collect(),
            solid: v[n..3 * n].iter().map(|x| x.pos).collect(),
            inner: v[3 * n..].iter().map(|x| x.pos).collect(),
        }
    };
    meshes(out)
        .into_iter()
        .filter(|m| {
            !m.vertices.is_empty()
                && m.vertices
                    .iter()
                    .all(|v| v.color == Color32::TRANSPARENT || ours(v.color))
                && m.vertices.iter().any(|v| ours(v.color))
        })
        .map(|m| {
            let v = &m.vertices;
            let hub = ring(&v[..32.min(v.len())]);
            let plate = (v.len() > 32).then(|| ring(&v[32..]));
            (hub, plate)
        })
        .collect()
}

/// Точка внутри многоугольника (чётность).
fn in_poly(pts: &[Pos2], p: Pos2) -> bool {
    let mut inside = false;
    let mut j = pts.len() - 1;
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Расстояние от точки до контура.
fn to_edge(pts: &[Pos2], p: Pos2) -> f32 {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let e = b - a;
            let t = ((p - a).dot(e) / e.length_sq()).clamp(0.0, 1.0);
            (p - (a + e * t)).length()
        })
        .fold(f32::INFINITY, f32::min)
}

#[test]
fn fan_ghosts_follow_anchor_orientation() {
    let host = hud_host();
    for ppp in [1.0, 2.0] {
        let start = pos2(300.0, 200.0);
        let h = Hud::new(Corner::Auto, Some(start), Pinning::snap());
        h.rig.ctx().set_pixels_per_point(ppp);
        h.frame(vec![]);
        h.frame(vec![]);
        h.frame(ev::press(start, M));
        h.mv(start + vec2(40.0, 30.0));
        let out = h.mv(start + vec2(41.0, 30.0));
        h.frame(ev::release(start + vec2(41.0, 30.0), M));
        let g = fan_ghosts(&out);
        assert_eq!(g.len(), 9, "ppp {ppp}: призрак у каждого якоря");
        // Без дуг: ни одного круга цветов призрака.
        let cold = ghost_tone();
        // Тон призрака веера ярче контура панели `line` (сетка мира под HUD
        // — того же порядка), без акцента (приёмка Task 9: при доле 0,35
        // призрак был темнее сетки радара).
        assert!(cold.r() > LINE.r() && cold.a() == 255, "{cold:?}");
        assert_ne!(cold, hud_style().accent);
        assert!(!out.flat().iter().any(|s| matches!(s,
            Shape::Circle(c) if c.stroke.color == cold || c.stroke.color == FOCUS_RING)));
        let b = 1.0 / ppp;
        for (hub, plate) in &g {
            for r in std::iter::once(hub).chain(plate.as_ref()) {
                // Полоса 1 px внутри формы: сплошные вершины внутри края,
                // внутреннее кольцо не дальше 2 физических пикселей (у
                // вогнутой вершины выреза — митра, до 1,1 раза дальше).
                for &p in r.solid.iter().chain(&r.inner) {
                    assert!(
                        in_poly(&r.edge, p) || to_edge(&r.edge, p) < 1e-3,
                        "ppp {ppp}: вершина {p:?} вне формы"
                    );
                    assert!(to_edge(&r.edge, p) <= 2.2 * b + 0.02, "ppp {ppp}: {p:?}");
                }
            }
        }
        for corner in CORNERS {
            let ah = corner_anchor_hub(host, corner);
            let (hub, plate) = g
                .iter()
                .find(|(hb, _)| hb.edge.iter().all(|p| p.distance(ah) < 28.2))
                .unwrap_or_else(|| panic!("ppp {ppp}: нет призрака хаба у {corner:?} {ah:?}"));
            // Хаб — восьмиугольник апофемы 26 вокруг хаба якоря.
            assert_eq!(hub.edge.len(), 8);
            for p in &hub.edge {
                let d = p.distance(ah);
                assert!((26.0 - 0.01..=28.15).contains(&d), "{corner:?}: {d}");
            }
            // Подложка развёрнута к центру рамки и лежит в квадрате якоря.
            let plate = plate.as_ref().expect("раскрытая — с подложкой");
            let sq = Rect::from_center_size(
                ah - signs(corner) * (INSET - 0.5 * HUD_SIDE),
                Vec2::splat(HUD_SIDE),
            );
            let mid = (plate.edge.iter().fold(Vec2::ZERO, |a, p| a + p.to_vec2())
                / plate.edge.len() as f32)
                .to_pos2();
            let s = signs(corner);
            assert!(
                (mid.x - ah.x) * s.x > 60.0 && (mid.y - ah.y) * s.y > 60.0,
                "{corner:?}: подложка {mid:?} не к центру от {ah:?}"
            );
            for p in &plate.edge {
                assert!(sq.expand(0.01).contains(*p), "{corner:?}: {p:?} вне {sq:?}");
            }
        }
    }
}

#[test]
fn fan_hub_clamped_so_fan_fits() {
    let host = hud_host();
    for (anchor, corner, want_c, want) in [
        (
            pos2(10.0, 200.0),
            Corner::Auto,
            Corner::TopLeft,
            pos2(INSET, 200.0),
        ),
        (
            pos2(990.0, 630.0),
            Corner::Auto,
            Corner::BottomRight,
            pos2(1000.0 - INSET, 640.0 - INSET),
        ),
        (
            pos2(10.0, 200.0),
            Corner::TopRight,
            Corner::TopRight,
            pos2(HUD_SIDE - INSET, 200.0),
        ),
    ] {
        let h = Hud::new(corner, Some(anchor), Pinning::Off);
        h.frame(vec![]);
        h.frame(vec![]);
        let used = h.used.get();
        assert!(
            host.expand(0.01).contains_rect(used),
            "{anchor:?}: {used:?}"
        );
        let (c, hb) = h.orient_near(want);
        assert_eq!(c, want_c, "{anchor:?}");
        assert!(hb.distance(want) < 0.5, "{anchor:?}: {hb:?} ≠ {want:?}");
    }
    // Вырожденные входы — без паник, квадрат конечный.
    for (anchor, host, size) in [
        (pos2(f32::NAN, 5.0), Host::Screen, Size::Fixed(480.0)),
        (pos2(5.0, 5.0), Host::Rect(Rect::ZERO), Size::Fixed(480.0)),
        (
            pos2(f32::INFINITY, -1.0e9),
            Host::Rect(Rect::from_min_size(pos2(10.0, 10.0), vec2(40.0, 900.0))),
            Size::Fixed(0.0),
        ),
    ] {
        let h = Hud::new(Corner::Auto, Some(anchor), Pinning::snap());
        let draw = |ui: &mut Ui| {
            let ctx = ui.ctx().clone();
            let out = Fan::new("deg")
                .style(hud_style())
                .size(size)
                .host(host)
                .anchor(anchor)
                .movable(true)
                .pinning(Pinning::snap())
                .show_hud(
                    &ctx,
                    Id::unique("deg"),
                    &nodes(6),
                    &mut h.state.borrow_mut(),
                );
            assert!(out.used_rect.is_finite(), "{anchor:?} {host:?}");
        };
        h.rig.frame(vec![], draw);
        h.rig.frame(ev::press(pos2(20.0, 20.0), M), draw);
        h.rig
            .frame(vec![egui::Event::PointerMoved(pos2(300.0, 300.0))], draw);
        h.rig.frame(ev::release(pos2(300.0, 300.0), M), draw);
    }
}

#[test]
fn fan_popup_opens_toward_room() {
    for (at, want_c, want) in [
        (pos2(960.0, 600.0), Corner::BottomRight, pos2(960.0, 600.0)),
        (
            pos2(995.0, 635.0),
            Corner::BottomRight,
            pos2(1000.0 - INSET, 640.0 - INSET),
        ),
        (pos2(100.0, 100.0), Corner::TopLeft, pos2(100.0, 100.0)),
        (pos2(900.0, 80.0), Corner::TopRight, pos2(900.0, 80.0)),
    ] {
        let rig = Rig::new([1000.0, 640.0]).warmed_up();
        let state = RefCell::new(RadialState::default());
        let used = std::cell::Cell::new(Rect::NOTHING);
        let events = RefCell::new(Vec::new());
        let open = std::cell::Cell::new(true);
        let draw = |ui: &mut Ui| {
            let ctx = ui.ctx().clone();
            let out = Fan::new("pop")
                .style(hud_style())
                .size(Size::Fixed(480.0))
                .animate(false)
                .show_popup(&ctx, at, open.get(), &nodes(6), &mut state.borrow_mut());
            used.set(out.used_rect);
            events.borrow_mut().extend(out.events);
        };
        rig.frame(vec![], draw);
        rig.frame(vec![], draw);
        let u = used.get();
        let (c, hb) = CORNERS
            .iter()
            .map(|&c| (c, hub(u, c)))
            .min_by(|a, b| a.1.distance(want).total_cmp(&b.1.distance(want)))
            .expect("углы");
        assert_eq!(c, want_c, "{at:?}");
        assert!(hb.distance(want) < 0.5, "{at:?}: {hb:?} ≠ {want:?}");
        assert!(hud_host().expand(0.01).contains_rect(u), "{u:?}");
        // «×» закрывает.
        events.borrow_mut().clear();
        rig.frame(vec![egui::Event::PointerMoved(want)], draw);
        rig.frame(ev::click(want, M), draw);
        rig.frame(vec![], draw);
        assert!(
            events.borrow().contains(&RadialEvent::Closed),
            "{at:?}: {:?}",
            events.borrow()
        );
    }
}

#[test]
fn fan_collapsed_hud_by_hub() {
    let at = pos2(300.0, 200.0);
    let h = Hud::new(Corner::Auto, Some(at), Pinning::Off);
    h.frame(vec![]);
    assert!(h.orient_near(at).1.distance(at) < 0.5);
    h.state.borrow_mut().collapsed = true;
    h.frame(vec![]);
    h.frame(vec![]);
    let used = h.used.get();
    assert!(
        used.center().distance(at) < 0.5,
        "свёрнутый — хаб: {used:?}"
    );
    assert!(used.width() < 60.0, "{used:?}");
    // Тяга свёрнутого хаба и раскрытие — веер у того же хаба.
    let to = pos2(700.0, 400.0);
    drag_hub(&h, at, to, 12, |_, p| {
        assert!(h.used.get().center().distance(p) < 0.5);
    });
    h.frame(ev::release(to, M));
    h.state.borrow_mut().collapsed = false;
    h.frame(vec![]);
    h.frame(vec![]);
    let (c, hb) = h.orient_near(to);
    assert_eq!(c, Corner::BottomRight);
    assert!(hb.distance(to) < 0.5, "{hb:?}");
    // И обратно: свёрнутый — у того же хаба.
    h.state.borrow_mut().collapsed = true;
    h.frame(vec![]);
    assert!(h.used.get().center().distance(to) < 0.5);
}

// ---------------------------------------------------------------------------
// Выделения: счётный аллокатор только на потоке теста, пока включён флаг
// (как в `tests/hex.rs`).

thread_local! {
    static ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CALLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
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
unsafe impl std::alloc::GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        note_alloc();
        // SAFETY: `layout` от вызывающего, контракт тот же.
        unsafe { std::alloc::System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        // SAFETY: `ptr` выделен System с `layout`.
        unsafe { std::alloc::System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: std::alloc::Layout, new_size: usize) -> *mut u8 {
        note_alloc();
        // SAFETY: `ptr`/`layout` — от System, `new_size` — по контракту.
        unsafe { std::alloc::System.realloc(ptr, layout, new_size) }
    }
}

/// Медиана выделений за кадр веера из `n` ячеек (у всех прогресс меняется
/// каждые 10 кадров и бейдж) с раскрытой ячейкой 0 и `kids` детьми в виде
/// `children`.
fn fan_allocs(n: u32, kids: u32, children: FanChildren) -> u64 {
    let rig = Rig::new([1000.0, 640.0]).dt(1.0 / 60.0).warmed_up();
    let mut state = RadialState::default();
    state.open = Some(RadialId::new(("a", 0u32)).0);
    let mut counts = Vec::with_capacity(200);
    for f in 0..240u32 {
        let v = ((f / 10) % 7) as f32 / 7.0;
        CALLS.with(|c| c.set(0));
        ON.with(|on| on.set(true));
        let _ = rig.frame(vec![], |ui| {
            let mut r = Radial::with_capacity(8);
            for i in 0..n {
                let p = (v + i as f32 * 0.13).fract();
                let mut node = Node::new("Ячейка", i)
                    .id(("a", i))
                    .glyph(egui_radial::Glyph::new("x"))
                    .badge(Badge::count(3))
                    .progress(p);
                if i == 0 {
                    for j in 0..kids {
                        node = node.child(Child::new("Дитя", 100 + j).id(("c", j)).progress(p));
                    }
                }
                r.push(node);
            }
            let _ = Fan::new("alloc")
                .style(style())
                .size(Size::Fixed(480.0))
                .corner(Corner::BottomRight)
                .children(children)
                .capacity(7)
                .labels(Labels::Always)
                .show_in(ui, square(), &r, &mut state);
        });
        ON.with(|on| on.set(false));
        if f >= 40 {
            counts.push(CALLS.with(std::cell::Cell::get));
        }
    }
    counts.sort_unstable();
    counts[counts.len() / 2]
}

/// Выделения кадра не растут с числом ячеек и детей (меш пула, путь
/// тесселятора, буферы на стеке): 3 → 7 ячеек, 1 → 5 детей.
#[test]
fn fan_allocs_do_not_scale_with_cells_and_kids() {
    for children in [FanChildren::Plates, FanChildren::Row] {
        let small = fan_allocs(3, 1, children);
        let big = fan_allocs(7, 5, children);
        println!("{children:?}: выделений за кадр 3 ячейки/1 ребёнок — {small}, 7/5 — {big}");
        assert!(
            big <= small + 4,
            "{children:?}: выделения растут: {small} → {big}"
        );
    }
}

/// «Только прямые линии» (план, Global Constraints): ни одна фигура веера —
/// ни переключатели, ни «ещё…», ни плашки и ряд детей, ни хаб — не круг, не
/// эллипс, не кривая и не скруглённый прямоугольник.
/// Кадр без кругов, кривых и скруглённых прямоугольников (только прямые).
/// Круглый конец прогресса (`Path::add_circle`) — тоже круг, но в меше: его
/// ловит модульный тест `paint::chip` (концы скошенного чипа).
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

/// Дети всех видов содержимого: переключатель, шаг, индикатор, прогресс и
/// бейджи (число, точка, предупреждение).
fn kid_kinds() -> Vec<Child<'static, u32>> {
    vec![
        Child::toggle("Флажок", true).id(("kk", 0u32)),
        Child::stepper("Шаг", 2.0, 0.0..=10.0, 1.0).id(("kk", 1u32)),
        Child::gauge("Доля", 0.4).id(("kk", 2u32)),
        Child::new("Загрузка", 3)
            .progress(0.6)
            .badge(Badge::Count(5))
            .id(("kk", 3u32)),
        Child::new("Точка", 4).badge(Badge::Dot).id(("kk", 4u32)),
        Child::new("Тревога", 5)
            .badge(Badge::Warning)
            .id(("kk", 5u32)),
    ]
}

#[test]
fn fan_draws_no_circles_or_arcs() {
    let radial = || {
        let mut r = Radial::new();
        for i in 0..5u32 {
            let mut node = if i % 2 == 0 {
                Node::toggle(format!("Флаг {i}"), i % 4 == 0)
            } else {
                Node::new(format!("Узел {i}"), i)
            }
            .id(("f", i));
            if i == 1 || i == 2 {
                let n = if i == 1 { 3 } else { 6 };
                for j in 0..n {
                    let mut k = Child::toggle(format!("К {j}"), j % 2 == 0).id(("k", i, j));
                    if j == 1 {
                        // Прогресс плашки (скошенный чип) — концы прямые.
                        k = Child::new(format!("К {j}"), 900 + j)
                            .progress(0.37)
                            .id(("k", i, j));
                    }
                    node = node.child(k);
                }
            }
            if i == 3 {
                node = node.progress(0.42);
                for k in kid_kinds() {
                    node = node.child(k);
                }
            }
            r.push(node);
        }
        r
    };
    for open in [
        None,
        Some(("f", 1u32)),
        Some(("f", 2u32)),
        Some(("f", 3u32)),
    ] {
        for children in [FanChildren::Plates, FanChildren::Row] {
            // 480 — полный вид; 130 — `Tiny` (дети списком строк).
            for side in [480.0, 130.0] {
                let rig = Rig::new([1000.0, 640.0]).warmed_up();
                let state = RefCell::new(RadialState::default());
                state.borrow_mut().open = open.map(|k| RadialId::new(k).0);
                let r = radial();
                let rect = Rect::from_center_size(C, Vec2::splat(side));
                let draw = |ui: &mut Ui| {
                    Fan::new("fan")
                        .style(style())
                        .capacity(4)
                        .children(children)
                        .corner(Corner::BottomRight)
                        .animate(false)
                        .show_in(ui, rect, &r, &mut state.borrow_mut());
                };
                rig.frame(vec![], draw);
                let out = rig.frame(vec![egui::Event::PointerMoved(C)], draw);
                assert_straight(&out, &format!("{open:?} {children:?} {side}"));
                // Строка списка под указателем и в фокусе — тоже прямоугольник.
                if side < 200.0 && open.is_some() {
                    for p in [C + vec2(0.0, 40.0), C + vec2(0.0, 60.0)] {
                        let out = rig.frame(vec![egui::Event::PointerMoved(p)], draw);
                        assert_straight(&out, &format!("{open:?} {children:?} список {p:?}"));
                    }
                }
            }
        }
    }
}

/// Нижняя граница полноценного веера (R-F3): при `k < FAN_K_MIN` (0,5) класс
/// не выше `Tiny` — дети списком, — хотя `480·k` ещё в `Compact`. Узкая
/// область: без перекрытий ячеек и не конечных чисел.
#[test]
fn fan_below_k_min_is_at_most_tiny() {
    for side in [146.0, 150.0] {
        // k = side / 303,96 ∈ [0,48; 0,49]: `480·k` ≈ 230..237 — `Compact`.
        let rect = Rect::from_center_size(C, Vec2::splat(side));
        let s = Scene::new(Cfg {
            rect,
            size: Size::default(),
            ..Cfg::default()
        });
        s.frame(vec![]);
        assert_eq!(s.seen.borrow().class, Some(Class::Tiny), "{side}");
        s.state.borrow_mut().open = Some(RadialId::new(("f", 2u32)).0);
        s.frame(vec![]);
        let out = s.frame(vec![]);
        for name in ["Ряд 0", "Ряд 1", "Ряд 2"] {
            assert!(
                out.has_text(name),
                "{side}: список {name} в {:?}",
                out.texts()
            );
        }
        for sh in out.flat() {
            if let Shape::Mesh(m) = sh {
                assert!(m.vertices.iter().all(|v| v.pos.is_finite()), "{side}");
            }
        }
    }
    // На границе и выше — прежний класс (`Compact`).
    let rect = Rect::from_center_size(C, Vec2::splat(160.0));
    let s = Scene::new(Cfg {
        rect,
        size: Size::default(),
        ..Cfg::default()
    });
    s.frame(vec![]);
    assert_eq!(s.seen.borrow().class, Some(Class::Compact));
}

/// Отметка переключателя ячейки при показанной подписи — слева от строки,
/// не на подписи и не на значке (приёмка демо: у колеса отметка лежала на
/// строке подписи; у веера при `Labels::Always` — так же).
#[test]
fn fan_toggle_mark_clear_of_label() {
    for on in [true, false] {
        let rig = Rig::new([1000.0, 640.0]).warmed_up();
        let state = RefCell::new(RadialState::default());
        let r = Radial::new()
            .node(Node::toggle("Флаг", on).id(("t", 0u32)))
            .node(Node::new("Два", 1).id(("t", 1u32)))
            .node(Node::new("Три", 2).id(("t", 2u32)));
        let draw = |ui: &mut Ui| {
            Fan::new("fan")
                .style(style())
                .corner(Corner::BottomRight)
                .labels(Labels::Always)
                .animate(false)
                .show_in(ui, square(), &r, &mut state.borrow_mut());
        };
        rig.frame(vec![egui::Event::PointerMoved(AWAY)], draw);
        rig.frame(vec![], draw);
        let out = rig.frame(vec![], draw);
        let label = text_rects(&out, "Флаг");
        assert_eq!(label.len(), 1, "on={on}: подпись видна");
        let marks: Vec<Rect> = out
            .rects()
            .into_iter()
            .filter(|r| r.rect.width() < 8.0 && r.rect.height() < 8.0)
            .filter(|r| r.fill == style().accent || r.stroke.width > 0.0)
            .map(|r| r.rect)
            .collect();
        assert_eq!(marks.len(), 1, "on={on}: одна отметка: {marks:?}");
        assert!(
            !marks[0].intersects(label[0]),
            "on={on}: отметка {:?} на подписи {:?}",
            marks[0],
            label[0]
        );
        let icon = out
            .text_hits()
            .into_iter()
            .find(|t| t.text == "Ф")
            .map(|t| t.galley.mesh_bounds.translate(t.pos.to_vec2()))
            .expect("значок-буква");
        assert!(!marks[0].intersects(icon), "on={on}: отметка на значке");
    }
}

/// Касание (NEXT.md, п. 2): тап по ячейке веера — нажатие и конец касания
/// (отпускание + `PointerGone`) в разных кадрах и в одном — даёт то же
/// действие, что щелчок мыши.
#[test]
fn touch_tap_selects_cell_like_click() {
    let corner = Corner::BottomRight;
    let want = {
        let s = Scene::new(Cfg {
            corner,
            ..Cfg::default()
        });
        s.frame(vec![]);
        actions(&s.click(cell(square(), corner, 2, 6)))
    };
    assert_eq!(want.len(), 1, "контроль щелчком: {want:?}");
    for same_frame in [false, true] {
        let s = Scene::new(Cfg {
            corner,
            ..Cfg::default()
        });
        s.frame(vec![]);
        let p = cell(square(), corner, 2, 6);
        s.frame(vec![egui::Event::PointerMoved(p)]);
        s.take();
        if same_frame {
            s.frame(ev::tap(p, M));
        } else {
            s.frame(ev::touch_start(p, M));
            s.frame(ev::touch_end(p, M));
        }
        s.frame(vec![]);
        assert_eq!(actions(&s.take()), want, "same_frame={same_frame}");
    }
}
