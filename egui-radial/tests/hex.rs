//! Соты (этап 2, спека §9.2): вид `HexOrbit` — 12 клеток `ring(2)` вокруг
//! шестигранной карточки хаба; вид `HexField` — до 37 клеток `ring(0..=3)`
//! от центра (поле без лупы и тяги: Task 7).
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
    Badge, Child, Class, Glyph, HexField, HexOrbit, Hub, Labels, Node, Radial, RadialEvent,
    RadialState, RadialStyle, Size,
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

/// Клетки позиций `HexField`: `ring(0)`, `ring(1)`, `ring(2)`, `ring(3)`.
const FIELD: [(i32, i32); 37] = [
    (0, 0),
    (1, -1),
    (1, 0),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (0, -1),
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
    (2, -3),
    (3, -3),
    (3, -2),
    (3, -1),
    (3, 0),
    (2, 1),
    (1, 2),
    (0, 3),
    (-1, 3),
    (-2, 3),
    (-3, 3),
    (-3, 2),
    (-3, 1),
    (-3, 0),
    (-2, -1),
    (-1, -2),
    (0, -3),
    (1, -3),
];

/// Центр клетки поля позиции `pos` (центр поля `c`, сторона `s`).
fn fcell_at(c: Pos2, pos: usize, s: f32) -> Pos2 {
    let (q, r) = FIELD[pos];
    let (q, r) = (q as f32, r as f32);
    c + vec2(s * SQRT_3 * (q + r * 0.5), 1.5 * s * r)
}

fn fcell(pos: usize) -> Pos2 {
    fcell_at(C, pos, S)
}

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
    /// Вид `HexField` вместо `HexOrbit`.
    field: bool,
    /// Состав [`rich_nodes`] (у узла 2 — чипы всех видов содержимого).
    rich: bool,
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
            field: false,
            rich: false,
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
        let r = if self.cfg.rich {
            rich_nodes(self.cfg.nodes)
        } else {
            nodes(self.cfg.nodes)
        };
        let st = &mut self.state.borrow_mut();
        let out = if self.cfg.field {
            HexField::new("hex")
                .style(style())
                .size(self.cfg.size)
                .labels(self.cfg.labels)
                .slots(self.cfg.slots)
                .animate(false)
                .hub(self.cfg.hub.clone())
                .show_in(ui, self.cfg.rect, &r, st)
        } else {
            HexOrbit::new("hex")
                .style(style())
                .size(self.cfg.size)
                .labels(self.cfg.labels)
                .slots(self.cfg.slots)
                .animate(false)
                .hub(self.cfg.hub.clone())
                .show_in(ui, self.cfg.rect, &r, st)
        };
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
    // Заливка — в меше пула (B4), цвета вершин.
    let fills: Vec<Color32> = meshes(&out)
        .iter()
        .flat_map(|m| m.vertices.iter().map(|v| v.color))
        .chain(out.paths().into_iter().map(|p| p.fill))
        .collect();
    assert!(fills.contains(&want), "заливка наведённого слота");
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
    let chips = chip_bodies(&out);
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

/// Приёмка Task 12 (узкая док-панель): у `HexField` класса `Tiny` дети
/// раскрытого узла — тем же списком, что у `HexOrbit` и `Orbit`.
#[test]
fn hexfield_tiny_shows_children_list() {
    let s = Scene::new(Cfg {
        size: Size::Fit {
            min: 160.0,
            max: 640.0,
        },
        rect: Rect::from_center_size(C, Vec2::splat(200.0)),
        field: true,
        ..Cfg::default()
    });
    s.frame(vec![]);
    assert_eq!(s.seen.borrow().class, Some(Class::Tiny));
    let side = (S * 200.0 / 480.0).max(28.0 / SQRT_3);
    let evs = s.click(C + vec2(SQRT_3 * side, 0.0));
    assert!(
        evs.iter().any(|e| matches!(e, RadialEvent::Opened(_))),
        "{evs:?}"
    );
    let out = s.frame(vec![]);
    for name in ["Первый", "Второй", "Третий"] {
        assert!(out.has_text(name), "список: {name} в {:?}", out.texts());
    }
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
// `HexField` (Task 7): поле без лупы и тяги.

fn field_cfg(n: u32) -> Cfg {
    Cfg {
        nodes: n,
        field: true,
        ..Cfg::default()
    }
}

/// H1: узлы — от центра по кольцам, кольцо — от верха по часовой.
#[test]
fn hexfield_nodes_from_center_in_ring_order() {
    let s = Scene::new(field_cfg(10));
    s.frame(vec![]);
    for pos in 0..10 {
        assert_eq!(
            actions(&s.click(fcell(pos))),
            [pos as u32],
            "позиция {pos} — узел {pos}"
        );
    }
    // Узел 1 — строго над центром (верх кольца 1 правее: острием вверх
    // клетка (1, −1) — справа сверху), узлы 1..6 идут по часовой.
    let a = |p: usize| {
        let v = fcell(p) - C;
        (v.y.atan2(v.x).to_degrees() + 90.0).rem_euclid(360.0)
    };
    for p in 1..6 {
        assert!(a(p + 1) > a(p), "по часовой: {p}");
    }
}

#[test]
fn hexfield_capacity_37_and_pages() {
    let s = Scene::new(field_cfg(40));
    s.frame(vec![]);
    let out = s.frame(vec![egui::Event::PointerMoved(fcell(36))]);
    assert!(
        text_rects(&out, "Ещё")
            .into_iter()
            .any(|r| r.bottom() > C.y + 200.0),
        "строка состояния называет циклический узел: {:?}",
        out.texts()
    );
    assert_eq!(actions(&s.click(fcell(35))), [35]);
    let evs = s.click(fcell(36));
    assert!(evs.contains(&RadialEvent::PageChanged(1)), "{evs:?}");
}

#[test]
fn hexfield_has_no_hub_and_ignores_collapsed() {
    let s = Scene::new(field_cfg(10));
    s.state.borrow_mut().collapsed = true;
    let out = s.frame(vec![]);
    assert!(
        out.texts().iter().any(|t| t == "Выберите пункт"),
        "поле развёрнуто: {:?}",
        out.texts()
    );
    let evs = s.click(C);
    assert_eq!(actions(&evs), [0], "центр — узел 0, не хаб");
    let evs = s.click(fcell(4));
    assert_eq!(actions(&evs), [4]);
    assert!(
        !evs.iter().any(|e| matches!(e, RadialEvent::Collapsed(_))),
        "{evs:?}"
    );

    // Класс `Hub`: одна кнопка-хаб, нажатие — `HubClicked`.
    let s = Scene::new(Cfg {
        size: Size::Fixed(120.0),
        rect: Rect::from_center_size(C, Vec2::splat(120.0)),
        hub: Hub::new().glyph(Glyph::new("H")),
        ..field_cfg(10)
    });
    let out = s.frame(vec![]);
    assert_eq!(s.seen.borrow().class, Some(Class::Hub));
    assert!(out.has_text("H"), "{:?}", out.texts());
    assert!(!out.texts().iter().any(|t| t.starts_with("Сота")));
    assert_eq!(s.click(C), [RadialEvent::HubClicked]);
}

/// R14: дальние клетки — бледнее значком, фон тот же.
#[test]
fn hexfield_far_cells_dimmed_by_color() {
    let s = Scene::new(Cfg {
        labels: Labels::None,
        ..field_cfg(37)
    });
    s.frame(vec![]);
    let out = s.frame(vec![egui::Event::PointerMoved(AWAY)]);
    // Значок узла без глифа — первая буква подписи «С».
    let icon_alpha = |pos: usize| {
        let c = fcell(pos);
        out.text_hits()
            .into_iter()
            .filter(|t| t.text == "С")
            .find(|t| (t.galley.rect.translate(t.pos.to_vec2()).center() - c).length() < S * 0.5)
            .map(|t| t.color.a())
            .unwrap_or_else(|| panic!("значок позиции {pos}"))
    };
    let center = f32::from(icon_alpha(0));
    for pos in [19, 26, 33] {
        let far = f32::from(icon_alpha(pos));
        assert!(
            far <= center * 0.55 + 1.0,
            "позиция {pos}: {far} от {center}"
        );
    }
    let mid = f32::from(icon_alpha(9));
    assert!(
        mid <= center * 0.8 + 1.0 && mid > center * 0.55 + 1.0,
        "кольцо 2: {mid}"
    );
    // Фон дальней клетки — тот же `node_bg` (вершины меша у клетки 26).
    let bg = style().node_bg;
    let c = fcell(26);
    let near_bg = meshes(&out)
        .iter()
        .flat_map(|m| m.vertices.iter())
        .any(|v| v.color == bg && (v.pos - c).length() <= S);
    assert!(near_bg, "фон дальней клетки — node_bg");
}

#[test]
fn hexfield_free_cells_pass_through_without_slots() {
    let s = Scene::new(field_cfg(10));
    s.frame(vec![]);
    let evs = s.click(fcell(15));
    assert!(evs.is_empty(), "{evs:?}");
    assert!(s.seen.borrow().canvas_clicked, "клик ушёл миру");
    let s = Scene::new(Cfg {
        slots: true,
        ..field_cfg(10)
    });
    s.frame(vec![]);
    assert_eq!(s.click(fcell(15)), [RadialEvent::SlotRequested(15)]);
    assert!(!s.seen.borrow().canvas_clicked, "мир клика не получил");
}

#[test]
fn hexfield_status_line_names_hovered() {
    let s = Scene::new(field_cfg(10));
    s.frame(vec![]);
    let out = s.frame(vec![egui::Event::PointerMoved(fcell(3))]);
    let rs = text_rects(&out, "Сота 3");
    assert!(
        rs.iter()
            .any(|r| r.bottom() > C.y + 200.0 && square().contains_rect(*r)),
        "строка состояния внизу квадрата: {rs:?} в {:?}",
        out.texts()
    );
}

/// R12: поле, сдвинутое за край, обрезано квадратом — и картинка, и хит.
#[test]
fn hexfield_clip_and_hit_inside_square() {
    let s = Scene::new(field_cfg(37));
    s.state.borrow_mut().pan = vec2(0.0, 92.0);
    s.frame(vec![]);
    // Клетка позиции 26 — (0, 3): центр ниже края квадрата.
    let c = fcell(26) + vec2(0.0, 92.0);
    assert!(c.y > square().bottom());
    let outside = egui::pos2(c.x, square().bottom() + 3.0);
    let evs = s.click(outside);
    assert!(evs.is_empty(), "за краем квадрата — не клетка: {evs:?}");
    assert!(s.seen.borrow().canvas_clicked, "клик за краем — миру");
    let inside = egui::pos2(c.x, square().bottom() - 8.0);
    assert_eq!(actions(&s.click(inside)), [26], "внутри квадрата — клетка");
    let out = s.frame(vec![egui::Event::PointerMoved(AWAY)]);
    let sq = square().expand(0.01);
    for (clip, shape) in out.flat_clipped() {
        let b = shape.visual_bounding_rect();
        if b.is_positive() && !sq.contains_rect(b) {
            assert!(
                sq.contains_rect(clip),
                "форма {b:?} за квадратом с клипом {clip:?}"
            );
        }
    }
}

#[test]
fn two_hexfields_independent() {
    let rig = rig();
    let left = Rect::from_center_size(egui::pos2(250.0, 320.0), Vec2::splat(480.0));
    let right = Rect::from_center_size(egui::pos2(750.0, 320.0), Vec2::splat(480.0));
    let states = RefCell::new([RadialState::default(), RadialState::default()]);
    let focused = Cell::new([false, false]);
    let events = RefCell::new([Vec::new(), Vec::new()]);
    let draw = |ui: &mut Ui| {
        let r = nodes(10);
        let mut st = states.borrow_mut();
        let mut f = [false; 2];
        for (i, rect) in [left, right].into_iter().enumerate() {
            let out = HexField::new(("field", i))
                .style(style())
                .size(Size::Fixed(480.0))
                .animate(false)
                .show_in(ui, rect, &r, &mut st[i]);
            f[i] = out.focused;
            events.borrow_mut()[i].extend(out.events);
        }
        focused.set(f);
    };
    rig.frame(vec![], draw);
    // Клик по клетке 2 левого поля — выбор только у левого.
    let p = fcell_at(left.center(), 2, S);
    rig.frame(vec![egui::Event::PointerMoved(p)], draw);
    rig.frame(ev::click(p, M), draw);
    rig.frame(vec![], draw);
    let ev = std::mem::take(&mut *events.borrow_mut());
    assert_eq!(actions(&ev[0]), [2]);
    assert!(ev[1].is_empty(), "{:?}", ev[1]);
    assert!(states.borrow()[0].selected.is_some());
    assert!(states.borrow()[1].selected.is_none());
    // Tab — фокус левого поля (roving — центр), → и Enter — его клетка 2.
    for k in [egui::Key::Tab, egui::Key::ArrowRight, egui::Key::Enter] {
        rig.frame(ev::key(k, M), draw);
        rig.frame(vec![], draw);
    }
    assert_eq!(focused.get(), [true, false]);
    let ev = std::mem::take(&mut *events.borrow_mut());
    assert_eq!(actions(&ev[0]), [2], "{:?}", ev[0]);
    assert!(ev[1].is_empty());
    // Tab — фокус правого; его roving — свой центр.
    rig.frame(ev::key(egui::Key::Tab, M), draw);
    rig.frame(vec![], draw);
    assert_eq!(focused.get(), [false, true]);
    rig.frame(ev::key(egui::Key::Enter, M), draw);
    rig.frame(vec![], draw);
    let ev = std::mem::take(&mut *events.borrow_mut());
    assert!(ev[0].is_empty(), "{:?}", ev[0]);
    assert_eq!(actions(&ev[1]), [0], "{:?}", ev[1]);
}

/// Апофема-расстояние точки `p` до края шестигранника `c, s` (внутри —
/// положительное).
fn inset_of(c: Pos2, s: f32, p: Pos2) -> f32 {
    let a = s * SQRT_3 * 0.5;
    (0..6)
        .map(|i| {
            let ang = (-60.0 + 60.0 * i as f32).to_radians();
            a - (p - c).dot(vec2(ang.cos(), ang.sin()))
        })
        .fold(f32::INFINITY, f32::min)
}

/// Подписи сот (R2) — внутри нарисованной соты с запасом: чернила подписи
/// не ближе 1,5 pt к контуру (1 pt), у соты с прогрессом — к полосе
/// прогресса (контур + зазор 0,75 + полоса 2). Длинные подписи — с
/// многоточием, но не касаются формы (замечание контролёра Task 6).
#[test]
fn hex_labels_keep_clear_of_contour_and_progress() {
    for field in [false, true] {
        let rig = rig();
        let mut state = RadialState::default();
        let out = (0..3)
            .map(|_| {
                rig.frame(vec![egui::Event::PointerMoved(AWAY)], |ui| {
                    let mut r = Radial::new();
                    for i in 0..12u32 {
                        let label =
                            ["Профайлер", "Карта", "Длинная подпись соты", "Дом"][i as usize % 4];
                        let mut n = Node::new(label, i).id(("l", i)).glyph(Glyph::new("x"));
                        if i % 2 == 0 {
                            n = n.progress(0.6);
                        }
                        r.push(n);
                    }
                    if field {
                        let _ = HexField::new("lbl")
                            .style(style())
                            .size(Size::Fixed(480.0))
                            .labels(Labels::Always)
                            .animate(false)
                            .show_in(ui, square(), &r, &mut state);
                    } else {
                        let _ = HexOrbit::new("lbl")
                            .style(style())
                            .size(Size::Fixed(480.0))
                            .labels(Labels::Always)
                            .animate(false)
                            .show_in(ui, square(), &r, &mut state);
                    }
                })
            })
            .last()
            .expect("кадр");
        let mut seen = 0;
        for i in 0..12usize {
            let c = if field { fcell(i) } else { cell(i) };
            // У поля дальние соты мельче (R14): сторона — по кольцу.
            let k = if !field || i < 7 { 1.0 } else { 0.95 };
            let sd = S * DRAW * k;
            let need = if i % 2 == 0 {
                1.0 + 0.75 + 2.0 + 1.5
            } else {
                1.0 + 1.5
            };
            for t in out.text_hits() {
                if t.text.chars().count() < 2 {
                    continue;
                }
                let ink = t.galley.mesh_bounds.translate(t.pos.to_vec2());
                if (ink.center() - c).length() > S * 0.9 {
                    continue;
                }
                seen += 1;
                for p in [
                    ink.left_top(),
                    ink.right_top(),
                    ink.left_bottom(),
                    ink.right_bottom(),
                ] {
                    let d = inset_of(c, sd, p);
                    assert!(
                        d >= need - 0.25,
                        "вид {}: позиция {i}, «{}»: угол {p:?} в {d:.2} pt от края (нужно {need})",
                        if field { "поле" } else { "орбита" },
                        t.text
                    );
                }
            }
        }
        assert!(seen >= 10, "подписи нарисованы: {seen}");
    }
}

/// Бейдж соты — внутри своей клетки (на соседнюю соту не заходит) и не
/// задевает чернила значка; карточка хаба `HexOrbit` здесь не участвует.
#[test]
fn hex_cell_badges_stay_in_cell_and_clear_of_icon() {
    for field in [false, true] {
        let rig = rig();
        let mut state = RadialState::default();
        let out = (0..3)
            .map(|_| {
                rig.frame(vec![egui::Event::PointerMoved(AWAY)], |ui| {
                    let mut r = Radial::new();
                    for i in 0..7u32 {
                        r.push(
                            Node::new("Сота", i)
                                .id(("b", i))
                                .glyph(Glyph::new("H"))
                                .badge(Badge::count(3 + i)),
                        );
                    }
                    if field {
                        let _ = HexField::new("bdg")
                            .style(style())
                            .size(Size::Fixed(480.0))
                            .animate(false)
                            .show_in(ui, square(), &r, &mut state);
                    } else {
                        let _ = HexOrbit::new("bdg")
                            .style(style())
                            .size(Size::Fixed(480.0))
                            .animate(false)
                            .show_in(ui, square(), &r, &mut state);
                    }
                })
            })
            .last()
            .expect("кадр");
        let warn = style().warn;
        let badges: Vec<Rect> = out
            .rects()
            .into_iter()
            .filter(|r| r.fill == warn)
            .map(|r| r.rect.expand(r.stroke.width))
            .collect();
        assert_eq!(badges.len(), 7, "бейджи — числом: {badges:?}");
        let icons: Vec<Rect> = out
            .text_hits()
            .into_iter()
            .filter(|t| t.text == "H")
            .map(|t| t.galley.mesh_bounds.translate(t.pos.to_vec2()))
            .collect();
        for i in 0..7usize {
            let c = if field { fcell(i) } else { cell(i) };
            let b = badges
                .iter()
                .find(|b| (b.center() - c).length() < S)
                .unwrap_or_else(|| panic!("бейдж позиции {i}"));
            for p in [
                b.left_top(),
                b.right_top(),
                b.left_bottom(),
                b.right_bottom(),
            ] {
                // Углы прямоугольника пилюли — с запасом: сама пилюля
                // скруглена, угол прямоугольника дальше её края.
                assert!(
                    inset_of(c, S, p) >= -3.0,
                    "позиция {i}: угол бейджа {p:?} за клеткой"
                );
            }
            let r = b.height() * 0.5;
            let icon = icons
                .iter()
                .find(|ic| (ic.center() - c).length() < S * 0.5)
                .unwrap_or_else(|| panic!("значок позиции {i}"));
            // Расстояние от оси пилюли до чернил значка — не меньше радиуса.
            let seg = (b.width() * 0.5 - r).max(0.0);
            let dx = (icon.min.x - (b.center().x + seg))
                .max((b.center().x - seg) - icon.max.x)
                .max(0.0);
            let dy = (icon.min.y - b.center().y)
                .max(b.center().y - icon.max.y)
                .max(0.0);
            assert!(
                dx.hypot(dy) >= r + 0.5,
                "вид {}: позиция {i}: бейдж {b:?} задевает значок {icon:?}",
                if field { "поле" } else { "орбита" }
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Лупа и параллакс `HexField` (Task 8, R3, R4, R15, H3, H8).

/// Ширина лупы `σ` при 480.
const SIGMA: f32 = 68.0;
/// Кадров без событий, которые egui делает сам после ввода (см. `idle.rs`).
const EGUI_SLACK: usize = 2;
/// Время включения и гашения лупы, с.
const LENS_SECS: f32 = 0.2;

/// Поле для проверок лупы: `show_in` в квадрате 480, 37 узлов, свои билдеры.
struct LensScene {
    rig: Rig,
    n: u32,
    lens: bool,
    parallax: bool,
    animate: bool,
    labels: Labels,
    /// У каждого узла — бейдж-число.
    badges: bool,
    state: RefCell<RadialState>,
    events: RefCell<Vec<RadialEvent<u32>>>,
    instance: Cell<Id>,
}

impl LensScene {
    fn new(lens: bool, parallax: bool, animate: bool) -> Self {
        Self {
            rig: Rig::new([1000.0, 640.0]).dt(1.0 / 60.0).warmed_up(),
            n: 37,
            lens,
            parallax,
            animate,
            labels: Labels::None,
            badges: false,
            state: RefCell::default(),
            events: RefCell::default(),
            instance: Cell::new(Id::NULL),
        }
    }

    fn draw(&self, ui: &mut Ui) {
        let _ = ui.interact(
            ui.max_rect(),
            Id::unique("lens-world"),
            Sense::click_and_drag(),
        );
        let mut r = nodes(self.n);
        if self.badges {
            let mut b = Radial::new();
            for i in 0..self.n {
                b.push(
                    Node::new(format!("Сота {i}"), i)
                        .id(("h", i))
                        .badge(Badge::count(3)),
                );
            }
            r = b;
        }
        let out = HexField::new("lens")
            .style(style())
            .size(Size::Fixed(480.0))
            .labels(self.labels)
            .lens(self.lens)
            .parallax(self.parallax)
            .animate(self.animate)
            .show_in(ui, square(), &r, &mut self.state.borrow_mut());
        self.instance.set(out.instance);
        self.events.borrow_mut().extend(out.events);
    }

    fn frame(&self, events: Vec<egui::Event>) -> FrameOutput {
        self.rig.frame(events, |ui| self.draw(ui))
    }

    /// Указатель в `p` и кадры до покоя (лупа на полной силе).
    fn hover(&self, p: Pos2) -> FrameOutput {
        let _ = self.frame(vec![egui::Event::PointerMoved(p)]);
        self.calm()
    }

    /// Кадры без событий до покоя; последний кадр.
    fn calm(&self) -> FrameOutput {
        for _ in 0..240 {
            let out = self.frame(vec![]);
            if out.repaint_delay() == Duration::MAX {
                return out;
            }
        }
        panic!("поле не успокоилось");
    }

    /// Прямоугольник виджета узла `i` (регистрация прошлого прохода).
    fn hit_rect(&self, i: u32) -> Option<Rect> {
        let id = egui_radial::RadialId::new(("h", i)).egui_id(self.instance.get());
        self.rig.ctx().read_response(id).map(|r| r.rect)
    }

    fn take(&self) -> Vec<RadialEvent<u32>> {
        std::mem::take(&mut self.events.borrow_mut())
    }
}

/// Вершины мешей кадра цвета `color`.
fn verts_of(out: &FrameOutput, color: Color32) -> Vec<Pos2> {
    meshes(out)
        .iter()
        .flat_map(|m| m.vertices.iter())
        .filter(|v| v.color == color)
        .map(|v| v.pos)
        .collect()
}

/// Наибольшее расстояние точек от `c`.
fn reach(pts: &[Pos2], c: Pos2) -> f32 {
    pts.iter().map(|p| (*p - c).length()).fold(0.0, f32::max)
}

/// Центр масс точек.
fn centroid(pts: &[Pos2]) -> Pos2 {
    let n = pts.len().max(1) as f32;
    let s = pts.iter().fold(Vec2::ZERO, |a, p| a + p.to_vec2());
    (s / n).to_pos2()
}

/// Вершины мешей в круге `r` около `c`, отсортированные.
fn verts_near(out: &FrameOutput, c: Pos2, r: f32) -> Vec<Pos2> {
    let mut v: Vec<Pos2> = meshes(out)
        .iter()
        .flat_map(|m| m.vertices.iter())
        .filter(|v| (v.pos - c).length() < r)
        .map(|v| v.pos)
        .collect();
    v.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    v
}

fn same_points(a: &[Pos2], b: &[Pos2], tol: f32) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(p, q)| (*p - *q).length() <= tol)
}

/// 20 положений указателя по полю: центры клеток, рёбра и точки между.
fn field_points() -> Vec<Pos2> {
    let mut v = Vec::new();
    for pos in [0, 1, 3, 5, 8, 11, 14, 17, 20, 23, 27, 31, 34] {
        v.push(fcell(pos));
    }
    for (a, b) in [
        (0, 1),
        (2, 3),
        (9, 10),
        (14, 15),
        (21, 22),
        (28, 29),
        (33, 34),
    ] {
        v.push(fcell(a) + (fcell(b) - fcell(a)) * 0.5);
    }
    assert_eq!(v.len(), 20);
    v
}

/// H3: лупа не меняет хит — прямоугольники виджетов сот те же при любом
/// положении указателя; клик в точку, где видна увеличенная соседняя
/// картинка, — действие клетки под точкой по хиту.
#[test]
fn lens_never_changes_hit_rects() {
    for animate in [false, true] {
        let s = LensScene::new(true, true, animate);
        let _ = s.hover(AWAY);
        let rest: Vec<Option<Rect>> = (0..37).map(|i| s.hit_rect(i)).collect();
        assert!(
            rest.iter().all(Option::is_some),
            "все соты зарегистрированы"
        );
        for p in field_points() {
            // Сразу после входа (сила лупы растёт) и в покое.
            let _ = s.frame(vec![egui::Event::PointerMoved(p)]);
            for (i, r) in rest.iter().enumerate() {
                assert_eq!(
                    s.hit_rect(i as u32),
                    *r,
                    "анимация {animate}: {p:?}, сота {i}"
                );
            }
            let _ = s.calm();
            for (i, r) in rest.iter().enumerate() {
                assert_eq!(s.hit_rect(i as u32), *r, "покой: {p:?}, сота {i}");
            }
        }
    }
    // Над центральной клеткой увеличенная картинка (1,55·S) заходит на
    // хит клетки 1 (правая верхняя): клик туда — клетка 1, не центр.
    let s = LensScene::new(true, true, false);
    let _ = s.hover(C);
    let p = C + vec2(5.0, -36.0);
    let _ = s.hover(p);
    let _ = s.take();
    let _ = s.frame(ev::click(p, M));
    let _ = s.frame(vec![]);
    assert_eq!(actions(&s.take()), [1], "клик — по хиту");
}

/// R3: картинка клетки под указателем — в 1,55 раза (`1 + 0,55·g`, `g = 1`
/// в центре клетки), у клетки дальше 3σ — без изменения.
#[test]
fn lens_enlarges_picture_near_pointer() {
    let hover_bg = style().node_bg_hover;
    // Покой для сравнения: та же наведённая клетка без лупы (`lens(false)`,
    // указатель в центре поля — параллакс ноль).
    let flat = LensScene::new(false, false, false);
    let r0 = reach(&verts_of(&flat.hover(C), hover_bg), C);
    let s = LensScene::new(true, false, false);
    let r1 = reach(&verts_of(&s.hover(C), hover_bg), C);
    // Вершины заливки стоят внутри края на постоянную (контур, растушёвка):
    // её даёт покой — край нарисованной соты `S·0,93`.
    let inset = S * DRAW - r0;
    assert!((0.0..3.0).contains(&inset), "запас {inset}");
    let k = (r1 + inset) / (r0 + inset);
    assert!((k - 1.5).abs() <= 0.06, "увеличение {k}");

    // Клетка дальше 3σ от указателя — те же вершины, что в покое.
    let p = fcell(23);
    let far = fcell(32);
    assert!((far - p).length() > 3.0 * SIGMA);
    let s = LensScene::new(true, false, false);
    let rest = verts_near(&s.hover(AWAY), far, S);
    let lensed = verts_near(&s.hover(p), far, S);
    assert!(!rest.is_empty());
    assert!(
        same_points(&rest, &lensed, 0.05),
        "дальняя клетка изменилась"
    );
}

/// H8: лупа включается и гаснет за 0,2 с и затихает; движение указателя без
/// смены соты — только кадры самого egui.
#[test]
fn lens_fades_and_then_idles() {
    let s = LensScene::new(true, true, true);
    let _ = s.hover(AWAY);
    let limit = (LENS_SECS * 60.0).ceil() as usize + EGUI_SLACK;
    let frames_to_idle = |s: &LensScene| {
        (1..=limit + 30)
            .find(|_| s.frame(vec![]).repaint_delay() == Duration::MAX)
            .expect("покой")
    };
    let hover_bg = style().node_bg_hover;
    // Вход: лупа растёт, кадры — пока растёт.
    let first = s.frame(vec![egui::Event::PointerMoved(fcell(9))]);
    let grow = frames_to_idle(&s);
    assert!(grow <= limit, "вход: {grow} кадров > {limit}");
    assert!(grow > EGUI_SLACK, "вход анимируется: {grow}");
    let full = s.frame(vec![]);
    assert_eq!(full.repaint_delay(), Duration::MAX);
    // Картинка в первом кадре меньше, чем в покое (лупа растёт плавно).
    let a = reach(&verts_of(&first, hover_bg), fcell(9));
    let b = reach(&verts_of(&full, hover_bg), fcell(9));
    assert!(a < b - 3.0, "плавно: {a} → {b}");
    // Движение в пределах соты: кадры только от ввода.
    for dx in [2.0, 4.0, 6.0, -3.0] {
        let _ = s.frame(vec![egui::Event::PointerMoved(fcell(9) + vec2(dx, 1.0))]);
        let n = frames_to_idle(&s);
        assert!(n <= EGUI_SLACK, "движение {dx}: {n} кадров");
    }
    // Смена соты при полной лупе — тоже без своей анимации.
    let _ = s.frame(vec![egui::Event::PointerMoved(fcell(10))]);
    let n = frames_to_idle(&s);
    assert!(n <= EGUI_SLACK, "смена соты: {n} кадров");
    // Уход: гаснет за 0,2 с, потом покой.
    let _ = s.frame(vec![egui::Event::PointerMoved(AWAY)]);
    let fade = frames_to_idle(&s);
    assert!(fade <= limit && fade > EGUI_SLACK, "уход: {fade}");
    for _ in 0..3 {
        assert_eq!(s.frame(vec![]).repaint_delay(), Duration::MAX);
    }
    // Угасание — у последнего положения указателя: после него — покой.
    let rest = s.frame(vec![]);
    assert!(verts_of(&rest, hover_bg).is_empty(), "наведения нет");
}

/// Review Focus 1: поле в HUD, над ним — `Area` слоем выше (и popup
/// другой панели): указатель над перекрытием — лупы нет, сота не наведена.
#[test]
fn lens_off_when_field_is_covered_by_popup() {
    for cover in ["area", "popup"] {
        let rig = Rig::new([1000.0, 640.0]).warmed_up();
        let mut state = RadialState::default();
        let mut pop = RadialState::default();
        let mut draw = |ui: &mut Ui, show_cover: bool| {
            let ctx = ui.ctx().clone();
            let _ = HexField::new("covered")
                .style(style())
                .size(Size::Fixed(480.0))
                .anchor(C)
                .animate(false)
                .show_hud(&ctx, Id::unique("covered-hud"), &nodes(37), &mut state);
            if !show_cover {
                return;
            }
            if cover == "area" {
                egui::Area::new(Id::unique("cover-area"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(C - vec2(60.0, 60.0))
                    .show(&ctx, |ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(120.0, 120.0), Sense::click());
                        ui.painter().rect_filled(r, 0.0, Color32::from_rgb(9, 9, 9));
                    });
            } else {
                let _ = egui_radial::Orbit::new("cover-pop")
                    .style(style())
                    .size(Size::Fixed(240.0))
                    .animate(false)
                    .show_popup(&ctx, C, true, &nodes(5), &mut pop);
            }
        };
        let frame = |ev: Vec<egui::Event>, show: bool, draw: &mut dyn FnMut(&mut Ui, bool)| {
            let mut out = None;
            for e in [ev, vec![], vec![]] {
                out = Some(rig.frame(e, |ui| draw(ui, show)));
            }
            out.expect("кадр")
        };
        // Без перекрытия указатель у центра — лупа и наведение есть.
        let hover_bg = style().node_bg_hover;
        let p = C + vec2(2.0, 3.0);
        let open = frame(vec![egui::Event::PointerMoved(p)], false, &mut draw);
        assert!(
            !verts_of(&open, hover_bg).is_empty(),
            "{cover}: без перекрытия наведена"
        );
        let rest = frame(vec![egui::Event::PointerMoved(AWAY)], true, &mut draw);
        let covered = frame(vec![egui::Event::PointerMoved(p)], true, &mut draw);
        assert!(
            verts_of(&covered, hover_bg).is_empty(),
            "{cover}: сота под перекрытием не наведена"
        );
        let field_verts = |o: &FrameOutput| verts_near(o, C, 60.0);
        assert!(
            same_points(&field_verts(&rest), &field_verts(&covered), 0.01),
            "{cover}: лупы нет"
        );
    }
}

/// `lens(false)` — картинка под указателем как в покое; `parallax(false)` —
/// дальние клетки не сдвинуты.
#[test]
fn lens_off_and_parallax_off_builders() {
    let hover_bg = style().node_bg_hover;
    let idle = |lens: bool, parallax: bool, p: Pos2, c: Pos2| {
        let s = LensScene::new(lens, parallax, true);
        let _ = s.hover(AWAY);
        let rest = verts_near(&s.calm(), c, S);
        let out = s.hover(p);
        (
            rest,
            verts_near(&out, c, S),
            reach(&verts_of(&out, hover_bg), p),
        )
    };
    // lens(false): клетка под указателем (центр — параллакса нет) — та же.
    let (rest, now, r) = idle(false, true, C, C);
    assert!(
        same_points(&rest, &now, 0.01),
        "lens(false): картинка как в покое"
    );
    assert!((r - S * DRAW).abs() < 3.0, "lens(false): размер {r}");
    // parallax(false): клетка дальше 3σ от указателя — на месте.
    let (rest, now, _) = idle(true, false, fcell(23), fcell(32));
    assert!(
        same_points(&rest, &now, 0.05),
        "parallax(false): дальняя на месте"
    );
    // С параллаксом та же клетка сдвинута.
    let (rest, now, _) = idle(true, true, fcell(23), fcell(32));
    assert!(!same_points(&rest, &now, 0.5), "параллакс сдвигает дальнюю");
}

/// R4: указатель у правого края поля — картинка центральной клетки сдвинута
/// вправо не больше `0,07·|указатель − центр|`, хит тот же.
#[test]
fn parallax_shifts_picture_toward_pointer_not_hit() {
    let s = LensScene::new(true, true, false);
    s.state.borrow_mut().selected = Some(egui_radial::RadialId::new(("h", 0u32)).0);
    let accent = style().accent;
    let rest = s.hover(AWAY);
    let c0 = centroid(&verts_near_color(&rest, accent, C, S * 1.6));
    assert!((c0 - C).length() < 0.5, "в покое — на месте: {c0:?}");
    let hit0 = s.hit_rect(0);
    let p = fcell(23);
    let out = s.hover(p);
    let c1 = centroid(&verts_near_color(&out, accent, C, S * 1.6));
    let d = c1 - c0;
    let limit = 0.07 * (p - C).length();
    assert!(d.x > 1.0, "сдвиг вправо: {d:?}");
    assert!(d.length() <= limit + 0.05, "сдвиг {d:?} > {limit}");
    // Потолок параллакса — 3 pt при 480 (B2).
    assert!(d.length() <= 3.0 + 0.05, "потолок 3k: {d:?}");
    assert!(d.y.abs() < 0.5, "по горизонтали: {d:?}");
    assert_eq!(s.hit_rect(0), hit0, "хит тот же");
}

/// Наведение — по точной форме и в углах ограничивающих прямоугольников:
/// у сот прямоугольник соседа, зарегистрированного позже, накрывает верхний
/// и нижний углы клетки — egui называет наведённым его виджет, а клетка под
/// указателем — своя. Наведена должна быть клетка под указателем (и лупа
/// не гаснет на этих углах).
#[test]
fn hex_hover_follows_shape_in_contested_corners() {
    for field in [true, false] {
        let s = Scene::new(Cfg {
            labels: Labels::None,
            nodes: 12,
            field,
            ..Cfg::default()
        });
        s.frame(vec![]);
        let cells: Vec<Pos2> = (0..12)
            .map(|i| if field { fcell(i) } else { cell(i) })
            .collect();
        for (i, &c) in cells.iter().enumerate() {
            // Углы у верхней и нижней вершин — внутри клетки (хит — вся
            // клетка), но в прямоугольниках соседей сверху и снизу.
            for d in [
                vec2(5.0, -(S - 7.0)),
                vec2(-5.0, -(S - 7.0)),
                vec2(5.0, S - 7.0),
                vec2(-5.0, S - 7.0),
            ] {
                let p = c + d;
                let _ = s.frame(vec![egui::Event::PointerMoved(p)]);
                let out = s.frame(vec![]);
                let want = format!("Сота {i}");
                assert!(
                    out.texts().contains(&want),
                    "вид {}: {p:?} у {want}: {:?}",
                    if field { "поле" } else { "орбита" },
                    out.texts().last()
                );
            }
        }
    }
}

/// R4 при `lens(false)` с параллаксом: параллакс гаснет к указателю по
/// профилю лупы — клетка под указателем у внутреннего края дальней клетки
/// почти не едет (без этого — на `0,07·|указатель − центр|` ≈ 10 pt, и
/// указатель оказывался на картинке соседа).
#[test]
fn lens_off_parallax_keeps_target_under_pointer() {
    let s = LensScene::new(false, true, false);
    let hover_bg = style().node_bg_hover;
    for (pos, d) in [
        (23, vec2(-24.0, 0.0)),
        (26, vec2(0.0, -26.0)),
        (32, vec2(22.0, 0.0)),
    ] {
        let c = fcell(pos);
        let _ = s.hover(AWAY);
        let out = s.hover(c + d);
        let fill = verts_of(&out, hover_bg);
        assert!(!fill.is_empty(), "позиция {pos} наведена");
        let shift = centroid(&fill) - c;
        assert!(
            shift.length() <= 4.0,
            "позиция {pos}: картинка уехала на {shift:?}"
        );
    }
}

/// Бейдж соседа, уходящий под поднятую соту, гаснет целиком (обрезанного
/// края из-под неё не видно); бейджи вне перекрытия — на месте.
#[test]
fn lens_hides_badges_going_under_lifted_cell() {
    let mut s = LensScene::new(true, false, false);
    s.badges = true;
    let warn = style().warn;
    let badge_near = |out: &FrameOutput, pos: usize| {
        out.rects().iter().any(|r| {
            r.fill.a() > 0
                && r.fill.to_opaque() == warn
                && (r.rect.center() - fcell(pos)).length() < S
        })
    };
    let rest = s.hover(AWAY);
    // Позиция 4 — (−1, 1), слева снизу от центра: её правое верхнее ребро
    // (место бейджа) смотрит на центральную клетку.
    assert!(
        badge_near(&rest, 4) && badge_near(&rest, 1),
        "в покое бейджи есть"
    );
    let out = s.hover(C);
    assert!(!badge_near(&out, 4), "бейдж под поднятой сотой погашен");
    assert!(badge_near(&out, 1), "бейдж вне перекрытия на месте");
}

/// Между поднятой сотой и ниже лежащим соседом — вырез цвета подложки
/// (обычный зазор), а не стык двух контуров.
#[test]
fn lens_keeps_gap_between_lifted_and_lower() {
    let s = LensScene::new(true, false, false);
    let bg = style().bg;
    let out = s.hover(C);
    // Ребро центральной клетки к соседу справа (позиция 2): поднятая
    // картинка — 1,55·S·0,93, вырез — сразу за её краем.
    let edge = C.x + 1.55 * S * DRAW * SQRT_3 * 0.5;
    let cut = verts_of(&out, bg)
        .into_iter()
        .filter(|p| (p.y - C.y).abs() < 30.0 && p.x > edge - 1.0 && p.x < edge + 6.0)
        .count();
    assert!(cut >= 2, "вырез у ребра: {cut}");
}

/// Вершины цвета `color` в круге `r` около `c`.
fn verts_near_color(out: &FrameOutput, color: Color32, c: Pos2, r: f32) -> Vec<Pos2> {
    verts_of(out, color)
        .into_iter()
        .filter(|p| (*p - c).length() < r)
        .collect()
}

/// Подпись «рядом»: при `Labels::Auto` у сот с `g > 0,5` подпись есть, у
/// дальних — нет; поднятая сота рисуется поверх соседей (её заливка — позже
/// значков соседей).
#[test]
fn lens_shows_near_labels_and_draws_lifted_on_top() {
    let mut s = LensScene::new(true, false, false);
    s.labels = Labels::Auto;
    // Подпись соты `pos` — текст «Сота pos» у её клетки (не строка
    // состояния внизу).
    let label_at = |out: &FrameOutput, pos: usize| {
        text_rects(out, &format!("Сота {pos}"))
            .iter()
            .any(|r| (r.center() - fcell(pos)).length() < S)
    };
    let out = s.hover(fcell(0));
    assert!(label_at(&out, 0), "под указателем: {:?}", out.texts());
    // Соседи кольца 1 при указателе в центре: g = e^(−(58,9/68)²) ≈ 0,47 —
    // меньше 0,5: подписи нет; дальние — тоже.
    for pos in [2, 5, 20] {
        assert!(!label_at(&out, pos), "позиция {pos}: {:?}", out.texts());
    }
    // Указатель на трети пути к соседу справа: у обеих g > 0,5, подпись
    // соседа не под картинкой центра — подписи у обеих.
    let near = s.hover(fcell(0) + (fcell(2) - fcell(0)) * 0.3);
    for pos in [0, 2] {
        assert!(label_at(&near, pos), "позиция {pos}: {:?}", near.texts());
    }
    // Указатель у ребра между 0 и 1: у обеих g > 0,8, картинки сильно
    // перекрыты. Подпись верхней (наведённой) есть; подпись нижней — только
    // целиком вне картинки верхней (сужена или скрыта, не обрезана).
    let mid = s.hover(fcell(0) + (fcell(1) - fcell(0)) * 0.45);
    assert!(label_at(&mid, 0), "{:?}", mid.texts());
    let top = verts_of(&mid, style().node_bg_hover);
    let (tc, tr) = (centroid(&top), reach(&top, centroid(&top)));
    let inks = mid
        .text_hits()
        .into_iter()
        .filter(|t| t.text == "Сота 1")
        .map(|t| t.galley.mesh_bounds.translate(t.pos.to_vec2()));
    for r in inks {
        for p in [
            r.left_top(),
            r.right_top(),
            r.left_bottom(),
            r.right_bottom(),
        ] {
            // Край верхней с вырезом-зазором (≈ 4 pt за вершинами заливки).
            assert!(
                inset_of(tc, tr + 5.0, p) < 0.0,
                "подпись 1 под верхней: {r:?}"
            );
        }
    }
    // Порядок: заливка наведённой соты — после всех значков соседей.
    let flat = out.flat();
    let hover_bg = style().node_bg_hover;
    let top = flat
        .iter()
        .rposition(|sh| match sh {
            Shape::Mesh(m) => m.vertices.iter().any(|v| v.color == hover_bg),
            _ => false,
        })
        .expect("меш наведённой соты");
    let neighbor_icon = flat.iter().rposition(|sh| match sh {
        Shape::Text(t) => {
            let c = t.visual_bounding_rect().center();
            t.galley.job.text == "С" && (c - fcell(2)).length() < S
        }
        _ => false,
    });
    let icon = neighbor_icon.expect("значок соседа");
    assert!(
        icon < top,
        "значок соседа {icon} поверх поднятой соты {top}"
    );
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

/// Медиана выделений за кадр поля из `n` узлов, пока указатель ходит по
/// кругу у центра (лупа ведётся; круг повторяется — кэш галлей прогрет);
/// `lens = false` — указатель вне поля (покой).
fn field_allocs(n: u32, lens: bool) -> u64 {
    let rig = Rig::new([1000.0, 640.0]).dt(1.0 / 60.0).warmed_up();
    let mut state = RadialState::default();
    let mut counts = Vec::with_capacity(400);
    let r = nodes(n);
    for f in 0..480u32 {
        let a = (f % 24) as f32 / 24.0 * std::f32::consts::TAU;
        let p = if lens {
            C + vec2(a.cos(), a.sin()) * 40.0
        } else {
            AWAY
        };
        CALLS.with(|c| c.set(0));
        ON.with(|on| on.set(true));
        let _ = rig.frame(vec![egui::Event::PointerMoved(p)], |ui| {
            let _ = HexField::new("field-alloc")
                .style(style())
                .size(Size::Fixed(480.0))
                .labels(Labels::Auto)
                .show_in(ui, square(), &r, &mut state);
        });
        ON.with(|on| on.set(false));
        if f >= 240 {
            counts.push(CALLS.with(Cell::get));
        }
    }
    counts.sort_unstable();
    counts[counts.len() / 2]
}

/// R15 с лупой: выделения кадра не растут с числом сот (поднятых сот —
/// столько, сколько накрывает лупа, а не всё поле) и с лупой не больше, чем
/// в покое, плюс постоянная на слои поднятых.
#[test]
fn hexfield_lens_allocs_do_not_scale_with_cells() {
    let rest = field_allocs(37, false);
    let small = field_allocs(7, true);
    let big = field_allocs(37, true);
    println!("выделений за кадр поля: покой 37 — {rest}, лупа 7 — {small}, лупа 37 — {big}");
    assert!(big <= small + 4, "растут с сотами: 7 → {small}, 37 → {big}");
    // Поднятые соты — меши из пула (без выделений): лупа добавляет только
    // смену подписей и строки состояния; потолок — кадр `HexOrbit` Task 6.
    assert!(big <= rest + 8, "лупа: {rest} → {big}");
    assert!(big <= 31, "лупа 37: {big} > 31");
}

/// Время кадра egui целиком с полем 37 сот: покой и лупа, ведомая по полю
/// (release: `cargo test --release --test hex -- --ignored --nocapture`).
/// Бюджет плана — p95 ≤ 1 мс; строки в `docs/RADIAL-PERF.md` — Task 11.
#[test]
#[ignore = "замер, release"]
fn hexfield_lens_frame_time() {
    let run = |lens: bool| {
        let rig = Rig::new([1000.0, 640.0]).dt(1.0 / 60.0).warmed_up();
        let mut state = RadialState::default();
        let r = nodes(37);
        let mut us = Vec::with_capacity(600);
        for f in 0..1200u32 {
            let a = (f % 90) as f32 / 90.0 * std::f32::consts::TAU;
            let p = if lens {
                C + vec2(a.cos() * 150.0, (2.0 * a).sin() * 120.0)
            } else {
                AWAY
            };
            let t0 = std::time::Instant::now();
            let _ = rig.frame(vec![egui::Event::PointerMoved(p)], |ui| {
                let _ = HexField::new("field-time")
                    .style(style())
                    .size(Size::Fixed(480.0))
                    .labels(Labels::Auto)
                    .show_in(ui, square(), &r, &mut state);
            });
            if f >= 600 {
                us.push(t0.elapsed().as_secs_f64() * 1e6);
            }
        }
        us.sort_by(f64::total_cmp);
        let q = |k: f64| us[((us.len() - 1) as f64 * k) as usize];
        (q(0.5), q(0.95), q(0.99))
    };
    let rest = run(false);
    let lens = run(true);
    println!("кадр поля, мкс p50/p95/p99: покой {rest:.0?}, лупа {lens:.0?}");
    assert!(lens.1 <= 1000.0, "p95 с лупой {:.0} мкс", lens.1);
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

// ---------------------------------------------------------------------------
// Тяга поля `HexField` (Task 9, R5–R8, спайк С1–С9).

/// Пустое место поля: угол квадрата, вдали от клеток при любом сдвиге.
const AREA: Pos2 = Pos2::new(C.x - 200.0, C.y - 200.0);
/// Порог тяги egui (`InputOptions::max_click_dist`).
const CLICK_DIST: f32 = 6.0;
/// Время возврата сдвига поля (R7), с.
const PAN_SECS: f32 = 0.5;
/// Наибольшая длина сдвига, pt при 480.
const PAN_LIMIT: f32 = 92.0;

/// Где показано поле.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PanHost {
    /// `show_in` поверх холста мира.
    Inline,
    /// `show_in` внутри вертикальной `ScrollArea`.
    Scroll,
    /// `show_hud` над `ScrollArea` мира с холстом.
    Hud,
}

/// 22 узла: 2 — с детьми, 3 — с удержанием 1 с, 4 — шаг с колесом, 20 —
/// «Квант» (единственное совпадение фильтра «Квант», клетка кольца 3).
fn pan_nodes() -> Radial<'static, u32> {
    let mut r = Radial::new();
    for i in 0..22u32 {
        let mut node = match i {
            4 => Node::stepper("Шаг", 5.0, 0.0..=10.0, 1.0).wheel_step(true),
            20 => Node::new("Квант", i),
            _ => Node::new(format!("Сота {i}"), i),
        }
        .id(("h", i));
        if i == 2 {
            node = node
                .child(Child::new("Первый", 100).id("c1"))
                .child(Child::new("Второй", 101).id("c2"));
        }
        if i == 3 {
            node = node.hold_to_confirm(Duration::from_secs(1));
        }
        r.push(node);
    }
    r
}

struct PanScene {
    rig: Rig,
    host: PanHost,
    pan: bool,
    lens: bool,
    animate: bool,
    size: Cell<f32>,
    filter: RefCell<String>,
    /// Преобразование слоя HUD (`ctx.set_transform_layer`).
    transform: Cell<Option<egui::emath::TSTransform>>,
    state: RefCell<RadialState>,
    events: RefCell<Vec<RadialEvent<u32>>>,
    world_dragged: Cell<bool>,
    world_clicked: Cell<bool>,
    /// Сумма |колеса| (`smooth_scroll_delta`), что досталась миру после поля.
    world_wheel: Cell<f32>,
    /// Прокрутка `ScrollArea` мира.
    offset: Cell<f32>,
    pointer_over: Cell<bool>,
}

impl PanScene {
    fn new(pan: bool) -> Self {
        Self {
            rig: Rig::new([1000.0, 640.0]).dt(1.0 / 60.0).warmed_up(),
            host: PanHost::Inline,
            pan,
            lens: false,
            animate: false,
            size: Cell::new(480.0),
            filter: RefCell::default(),
            transform: Cell::new(None),
            state: RefCell::default(),
            events: RefCell::default(),
            world_dragged: Cell::new(false),
            world_clicked: Cell::new(false),
            world_wheel: Cell::new(0.0),
            offset: Cell::new(0.0),
            pointer_over: Cell::new(false),
        }
    }

    fn field(&self) -> HexField<'static> {
        HexField::new("pan")
            .style(style())
            .size(Size::Fixed(self.size.get()))
            .labels(Labels::None)
            .pan(self.pan)
            .lens(self.lens)
            .parallax(self.lens)
            .animate(self.animate)
    }

    fn draw(&self, ui: &mut Ui) {
        let r = pan_nodes();
        let filter = self.filter.borrow().clone();
        let d = self.size.get();
        let out = match self.host {
            PanHost::Inline => {
                // Без FOCUSABLE: Tab — сразу полю.
                let canvas = ui.interact(
                    ui.max_rect(),
                    Id::unique("pan-world"),
                    Sense::CLICK | Sense::DRAG,
                );
                let rect = Rect::from_center_size(C, Vec2::splat(d));
                let out = self.field().filter(&filter).show_in(
                    ui,
                    rect,
                    &r,
                    &mut self.state.borrow_mut(),
                );
                self.world_dragged
                    .set(self.world_dragged.get() | canvas.dragged());
                self.world_clicked
                    .set(self.world_clicked.get() | canvas.clicked());
                let wheel = ui.input(|i| i.smooth_scroll_delta.length());
                self.world_wheel.set(self.world_wheel.get() + wheel);
                out
            }
            PanHost::Scroll => {
                let mut out = None;
                let so = egui::ScrollArea::vertical()
                    .id_salt("pan-scroll")
                    .max_height(640.0)
                    .show(ui, |ui| {
                        let top = ui.max_rect().min;
                        let rect = Rect::from_center_size(top + C.to_vec2(), Vec2::splat(d));
                        out = Some(self.field().filter(&filter).show_in(
                            ui,
                            rect,
                            &r,
                            &mut self.state.borrow_mut(),
                        ));
                        ui.allocate_space(vec2(900.0, 3000.0));
                    });
                self.offset.set(so.state.clamped_offset().y);
                out.expect("поле")
            }
            PanHost::Hud => {
                let so = egui::ScrollArea::vertical()
                    .id_salt("pan-hud-world")
                    .max_height(640.0)
                    .show(ui, |ui| {
                        let (_, canvas) =
                            ui.allocate_exact_size(vec2(990.0, 3000.0), Sense::click());
                        self.world_clicked
                            .set(self.world_clicked.get() | canvas.clicked());
                    });
                self.offset.set(so.state.clamped_offset().y);
                let ctx = ui.ctx().clone();
                let hud = Id::unique("pan-hud");
                if let Some(t) = self.transform.get() {
                    ctx.set_transform_layer(egui::LayerId::new(egui::Order::Foreground, hud), t);
                }
                self.field().filter(&filter).anchor(C).show_hud(
                    &ctx,
                    hud,
                    &r,
                    &mut self.state.borrow_mut(),
                )
            }
        };
        self.pointer_over.set(out.pointer_over);
        self.events.borrow_mut().extend(out.events);
    }

    fn frame(&self, events: Vec<egui::Event>) -> FrameOutput {
        self.rig.frame(events, |ui| self.draw(ui))
    }

    fn calm(&self) -> FrameOutput {
        for _ in 0..240 {
            let out = self.frame(vec![]);
            if out.repaint_delay() == Duration::MAX {
                return out;
            }
        }
        panic!("поле не успокоилось");
    }

    fn to(&self, p: Pos2) -> FrameOutput {
        self.frame(vec![egui::Event::PointerMoved(p)])
    }

    fn press(&self, p: Pos2) -> FrameOutput {
        self.frame(ev::press(p, M))
    }

    fn release(&self, p: Pos2) -> FrameOutput {
        self.frame(ev::release(p, M))
    }

    /// Нажатие в `from`, `steps` равных шагов до `to`, отпускание.
    fn drag(&self, from: Pos2, to: Pos2, steps: usize) -> FrameOutput {
        let _ = self.to(from);
        let _ = self.press(from);
        for i in 1..=steps {
            let _ = self.to(from + (to - from) * (i as f32 / steps as f32));
        }
        self.release(to)
    }

    fn click(&self, p: Pos2) -> Vec<RadialEvent<u32>> {
        let _ = self.to(p);
        let _ = self.take();
        let _ = self.frame(ev::click(p, M));
        let _ = self.frame(vec![]);
        self.take()
    }

    fn take(&self) -> Vec<RadialEvent<u32>> {
        std::mem::take(&mut self.events.borrow_mut())
    }

    fn pan(&self) -> Vec2 {
        self.state.borrow().pan
    }
}

/// Центр значка-буквы `ch`, ближайшего к `near` (значок узла без глифа —
/// первая буква подписи).
fn glyph_at(out: &FrameOutput, ch: &str, near: Pos2) -> Pos2 {
    out.text_hits()
        .into_iter()
        .filter(|t| t.text == ch)
        .map(|t| t.galley.rect.translate(t.pos.to_vec2()).center())
        .min_by(|a, b| (*a - near).length().total_cmp(&(*b - near).length()))
        .unwrap_or_else(|| panic!("нет значка «{ch}» у {near:?}"))
}

fn near(a: Vec2, b: Vec2, tol: f32) -> bool {
    (a - b).length() <= tol
}

/// Сдвиг фильтром к клетке с центром `cell` (R8, `k = 1`).
fn filter_shift_of(cell: Pos2) -> Vec2 {
    let c = cell - C;
    -c * (PAN_LIMIT / c.length()).min(1.0) * 0.6
}

#[test]
fn pan_off_by_default_free_space_passes_to_world() {
    let s = PanScene::new(false);
    let _ = s.calm();
    let _ = s.drag(AREA, AREA + vec2(40.0, 0.0), 8);
    assert!(s.world_dragged.get(), "без pan тяга с пустого места — миру");
    assert_eq!(s.pan(), Vec2::ZERO);
}

/// H4: тяга с площади двигает поле в том же кадре; мир не тянется.
#[test]
fn drag_on_area_pans_field_same_frame() {
    for animate in [false, true] {
        drag_on_area_pans_field(animate);
    }
}

fn drag_on_area_pans_field(animate: bool) {
    let s = PanScene {
        animate,
        ..PanScene::new(true)
    };
    let rest = s.calm();
    let p0 = glyph_at(&rest, "С", C);
    let _ = s.to(AREA);
    let _ = s.press(AREA);
    let _ = s.to(AREA + vec2(20.0, 0.0));
    let out = s.to(AREA + vec2(40.0, 0.0));
    assert!(near(s.pan(), vec2(40.0, 0.0), 0.01), "{:?}", s.pan());
    let p1 = glyph_at(&out, "С", C + vec2(40.0, 0.0));
    assert!(
        near(p1 - p0, vec2(40.0, 0.0), 0.05),
        "в кадре тяги: {:?}",
        p1 - p0
    );
    assert!(s.pointer_over.get(), "во время тяги указатель над полем");
    // Дальше предела — зажат длиной 92.
    let _ = s.to(AREA + vec2(150.0, 0.0));
    assert!(near(s.pan(), vec2(PAN_LIMIT, 0.0), 0.01), "{:?}", s.pan());
    let _ = s.release(AREA + vec2(150.0, 0.0));
    assert!(
        near(s.pan(), vec2(PAN_LIMIT, 0.0), 0.01),
        "отпускание не трогает"
    );
    assert!(!s.world_dragged.get(), "мир не тянется");
    assert!(s.take().is_empty(), "событий нет");
}

/// Приёмка Task 12 (реальное окно): с лупой и параллаксом поле идёт за рукой
/// 1 : 1 — параллакс не гаснет при начале тяги и не возвращается при
/// отпускании (поле не «проскальзывает» под рукой), а наведение на пустой
/// угол площади сдвигает поле не дальше, чем наведение на крайнюю соту.
#[test]
fn pan_with_parallax_keeps_field_under_hand() {
    let s = PanScene {
        lens: true,
        animate: true,
        ..PanScene::new(true)
    };
    let rest = s.calm();
    let c0 = glyph_at(&rest, "С", C);
    let _ = s.to(AREA);
    let hover = s.calm();
    let p0 = glyph_at(&hover, "С", c0);
    // Дальше крайней клетки (кольцо 3: центр 3·√3·S, вершина ещё S, S = 34
    // при 480) параллакс не растёт.
    let reach = 3.0 * 3.0_f32.sqrt() * 34.0 + 34.0;
    assert!(
        (p0 - c0).length() <= 0.07 * reach + 0.5,
        "пустой угол площади: сдвиг {:?}",
        p0 - c0
    );
    let _ = s.press(AREA);
    let _ = s.to(AREA + vec2(20.0, 0.0));
    let out = s.to(AREA + vec2(40.0, 0.0));
    let p1 = glyph_at(&out, "С", p0 + vec2(40.0, 0.0));
    assert!(
        near(p1 - p0, vec2(40.0, 0.0), 1.0),
        "в кадре тяги: {:?}",
        p1 - p0
    );
    let held = s.calm();
    let p2 = glyph_at(&held, "С", p1);
    assert!(
        near(p2 - p0, vec2(40.0, 0.0), 1.0),
        "рука стоит: {:?}",
        p2 - p0
    );
    let _ = s.release(AREA + vec2(40.0, 0.0));
    let after = s.calm();
    let p3 = glyph_at(&after, "С", p2);
    assert!(
        near(p3 - p2, Vec2::ZERO, 1.0),
        "после отпускания: {:?}",
        p3 - p2
    );
}

/// B2: над пустым местом площади тяги дальше `12·k` от содержимого поле
/// не плывёт — ни лупа, ни параллакс (картинка та же, что без указателя), и
/// панель стоит без кадров; у края содержимого эффект есть.
#[test]
fn field_does_not_float_over_void() {
    let s = PanScene {
        lens: true,
        ..PanScene::new(true)
    };
    let rest = s.to(AWAY);
    let rest = if rest.repaint_delay() == Duration::MAX {
        rest
    } else {
        s.calm()
    };
    // Пустые позиции кольца 3 (занято 22 места: 0..=21): их центры дальше
    // 12 pt от любой занятой клетки (`|центр − центр| − S`).
    let mut far_void = Vec::new();
    for pos in 22..37 {
        let v = fcell(pos);
        let gap = (0..22)
            .map(|i| (fcell(i) - v).length() - S)
            .fold(f32::INFINITY, f32::min);
        if gap > 13.0 {
            far_void.push(v);
        }
    }
    assert!(!far_void.is_empty(), "есть дальняя пустота");
    let field = |o: &FrameOutput| verts_near(o, C, 240.0);
    for v in far_void {
        let _ = s.to(v);
        let out = s.calm();
        assert!(
            same_points(&field(&rest), &field(&out), 0.01),
            "над пустотой {v:?} поле сдвинулось"
        );
        assert_eq!(s.frame(vec![]).repaint_delay(), Duration::MAX, "покой");
    }
    // Над содержимым (клетка 20 кольца 3) — эффект есть.
    let _ = s.to(fcell(20));
    let out = s.calm();
    assert!(
        !same_points(&field(&rest), &field(&out), 0.5),
        "над сотой лупа есть"
    );
}

/// H4, С1: сдвиг в пределах `max_click_dist` — клик; дальше — тяга.
#[test]
fn press_on_cell_move_below_threshold_clicks_beyond_pans() {
    let s = PanScene::new(true);
    let _ = s.calm();
    let p = fcell(1);
    let _ = s.drag(p, p + vec2(CLICK_DIST - 1.0, 0.0), 5);
    let _ = s.frame(vec![]);
    assert_eq!(actions(&s.take()), [1], "в пределах порога — клик");
    assert_eq!(s.pan(), Vec2::ZERO);
    for over in [1.0, 3.0, 20.0] {
        let s = PanScene::new(true);
        let _ = s.calm();
        let d = CLICK_DIST + over;
        let _ = s.drag(p, p + vec2(d, 0.0), 8);
        let _ = s.frame(vec![]);
        let evs = s.take();
        assert!(
            !evs.iter()
                .any(|e| matches!(e, RadialEvent::Action(_) | RadialEvent::Selected(_))),
            "{d}: тяга — не клик: {evs:?}"
        );
        assert!(near(s.pan(), vec2(d, 0.0), 0.01), "{d}: {:?}", s.pan());
        assert!(s.state.borrow().selected.is_none());
    }
}

/// С4/R5: неподвижное удержание — не тяга (и клика нет — так решает egui).
#[test]
fn long_still_press_is_not_pan() {
    for p in [fcell(1), AREA] {
        let s = PanScene::new(true);
        let _ = s.calm();
        let _ = s.to(p);
        let _ = s.press(p);
        for _ in 0..90 {
            let _ = s.frame(vec![]);
        }
        // egui уже решил тягу «по времени»; сдвиг в пределах порога — всё
        // ещё не тяга поля.
        let q = p + vec2(CLICK_DIST - 2.0, 0.0);
        let _ = s.to(q);
        let _ = s.release(q);
        let _ = s.frame(vec![]);
        assert_eq!(s.pan(), Vec2::ZERO, "{p:?}");
        assert!(actions(&s.take()).is_empty(), "{p:?}: клика нет");
    }
}

/// Review Focus 2: тяга с узла с удержанием отменяет удержание без действия
/// (поле едет за рукой, и указатель остаётся над узлом — отмена явная).
#[test]
fn pan_from_hold_node_cancels_hold() {
    let s = PanScene::new(true);
    let _ = s.calm();
    let p = fcell(3);
    let _ = s.to(p);
    let _ = s.press(p);
    let _ = s.frame(vec![]);
    for i in 1..=10 {
        let _ = s.to(p + vec2(3.0 * i as f32, 0.0));
    }
    for _ in 0..80 {
        let _ = s.frame(vec![]);
    }
    let _ = s.release(p + vec2(30.0, 0.0));
    let _ = s.frame(vec![]);
    let evs = s.take();
    let id = egui_radial::RadialId::new(("h", 3u32));
    assert!(evs.contains(&RadialEvent::HoldCancelled { id }), "{evs:?}");
    assert!(actions(&evs).is_empty(), "{evs:?}");
    assert!(near(s.pan(), vec2(30.0, 0.0), 0.01));
}

/// Review Focus 2, R5: колесо над шагом шагает и при `pan(true)`; над
/// пустым местом поля миру не уходит.
#[test]
fn wheel_step_still_works_with_pan_on() {
    let s = PanScene::new(true);
    let _ = s.calm();
    let _ = s.to(fcell(4));
    let _ = s.take();
    let _ = s.frame(vec![ev::wheel(vec2(0.0, 50.0), M)]);
    let evs = s.take();
    assert!(
        evs.iter().any(|e| matches!(e, RadialEvent::Stepped { .. })),
        "колесо над шагом: {evs:?}"
    );
    let _ = s.to(AREA);
    s.world_wheel.set(0.0);
    let _ = s.frame(vec![ev::wheel(vec2(0.0, 50.0), M)]);
    let _ = s.calm();
    assert_eq!(s.world_wheel.get(), 0.0, "колесо над площадью — не миру");
    assert_eq!(s.pan(), Vec2::ZERO, "колесо поле не двигает");
    // Контроль: вне квадрата колесо доходит до мира.
    let _ = s.to(AWAY);
    let _ = s.frame(vec![ev::wheel(vec2(0.0, 50.0), M)]);
    let _ = s.calm();
    assert!(s.world_wheel.get() > 1.0, "вне квадрата — миру");
}

/// R7: двойной клик по площади — `pan = 0` сразу, показанный сдвиг идёт
/// 0,5 с, затем простой; двойной клик по соте — два действия.
#[test]
fn double_click_on_area_returns_field_home_animated() {
    let s = PanScene {
        animate: true,
        ..PanScene::new(true)
    };
    s.state.borrow_mut().pan = vec2(60.0, 0.0);
    let rest = s.calm();
    let p60 = glyph_at(&rest, "С", C + vec2(60.0, 0.0));
    let _ = s.to(AREA);
    let _ = s.frame(ev::click(AREA, M));
    let first = s.frame(ev::click(AREA, M));
    assert_eq!(s.pan(), Vec2::ZERO, "состояние — сразу");
    let x0 = glyph_at(&first, "С", p60).x;
    assert!(
        x0 > p60.x - 20.0,
        "показанный сдвиг ещё у 60: {x0} от {}",
        p60.x
    );
    let limit = (PAN_SECS * 60.0).ceil() as usize + EGUI_SLACK;
    let mut xs = vec![x0];
    let mut n = 0;
    loop {
        n += 1;
        let out = s.frame(vec![]);
        // Значок центра — ближайший к прошлому положению (соседи — на 59 pt).
        let last = egui::pos2(xs[xs.len() - 1], p60.y);
        xs.push(glyph_at(&out, "С", last).x);
        if out.repaint_delay() == Duration::MAX {
            break;
        }
        assert!(n <= limit, "возврат дольше {limit} кадров");
    }
    assert!(n > limit / 2, "возврат анимирован: {n} кадров");
    assert!(
        xs.windows(2).all(|w| w[1] <= w[0] + 1e-3),
        "монотонно: {xs:?}"
    );
    assert!(
        (xs[xs.len() - 1] - (p60.x - 60.0)).abs() < 0.05,
        "дошёл до 0"
    );
    for _ in 0..3 {
        assert_eq!(s.frame(vec![]).repaint_delay(), Duration::MAX);
    }
    // Двойной клик по соте — два действия, сдвиг не тронут.
    s.state.borrow_mut().pan = vec2(60.0, 0.0);
    let _ = s.calm();
    let p = fcell(1) + vec2(60.0, 0.0);
    let _ = s.to(p);
    let _ = s.calm();
    let _ = s.take();
    let _ = s.frame(ev::click(p, M));
    let _ = s.frame(ev::click(p, M));
    let _ = s.frame(vec![]);
    assert_eq!(actions(&s.take()), [1, 1]);
    assert_eq!(s.pan(), vec2(60.0, 0.0));
}

/// Home в фокусе поля — roving центр и `pan = 0`.
#[test]
fn home_key_returns_home() {
    let s = PanScene::new(true);
    s.state.borrow_mut().pan = vec2(60.0, 0.0);
    let _ = s.calm();
    for k in [egui::Key::Tab, egui::Key::ArrowRight, egui::Key::ArrowRight] {
        let _ = s.frame(ev::key(k, M));
        let _ = s.frame(vec![]);
    }
    assert_eq!(s.pan(), vec2(60.0, 0.0), "стрелки сдвиг не трогают");
    let _ = s.frame(ev::key(egui::Key::Home, M));
    let _ = s.calm();
    assert_eq!(s.pan(), Vec2::ZERO, "Home — сдвиг к нулю");
    let _ = s.take();
    let _ = s.frame(ev::key(egui::Key::Enter, M));
    let _ = s.frame(vec![]);
    assert_eq!(actions(&s.take()), [0], "roving — центр");
}

/// H7, R8: фильтр сдвигает поле к первому совпадению и обратно; сдвиг
/// пользователя после фильтра очистка не трогает.
#[test]
fn filter_shifts_field_to_first_match_and_back() {
    for pan in [false, true] {
        let s = PanScene::new(pan);
        let _ = s.calm();
        *s.filter.borrow_mut() = "Квант".into();
        let _ = s.calm();
        let want = filter_shift_of(fcell(20));
        assert!(
            near(s.pan(), want, 0.01),
            "pan({pan}): {:?} ≠ {want:?}",
            s.pan()
        );
        s.filter.borrow_mut().clear();
        let _ = s.calm();
        assert_eq!(s.pan(), Vec2::ZERO, "pan({pan}): очистка — назад");
    }
    let s = PanScene::new(true);
    let _ = s.calm();
    *s.filter.borrow_mut() = "Квант".into();
    let _ = s.calm();
    let shifted = s.pan();
    let _ = s.drag(AREA, AREA + vec2(10.0, 0.0), 4);
    let moved = s.pan();
    assert!(near(moved - shifted, vec2(10.0, 0.0), 0.01), "{moved:?}");
    s.filter.borrow_mut().clear();
    let _ = s.calm();
    assert_eq!(s.pan(), moved, "сдвинутое пользователем очистка не трогает");
}

/// Review Focus 4: смена фильтра во время тяги — поле за рукой; после
/// отпускания сдвиг фильтра — только при следующей смене совпадения.
#[test]
fn filter_does_not_shift_field_during_drag() {
    let s = PanScene::new(true);
    let _ = s.calm();
    let _ = s.to(AREA);
    let _ = s.press(AREA);
    let _ = s.to(AREA + vec2(20.0, 0.0));
    *s.filter.borrow_mut() = "Квант".into();
    let _ = s.to(AREA + vec2(25.0, 0.0));
    assert!(
        near(s.pan(), vec2(25.0, 0.0), 0.01),
        "за рукой: {:?}",
        s.pan()
    );
    let _ = s.to(AREA + vec2(30.0, 5.0));
    assert!(near(s.pan(), vec2(30.0, 5.0), 0.01), "{:?}", s.pan());
    let _ = s.release(AREA + vec2(30.0, 5.0));
    let _ = s.calm();
    assert!(
        near(s.pan(), vec2(30.0, 5.0), 0.01),
        "не задним числом: {:?}",
        s.pan()
    );
    // Новое первое совпадение — сдвиг фильтра.
    *s.filter.borrow_mut() = "Сота 1".into();
    let _ = s.calm();
    let want = filter_shift_of(fcell(1));
    assert!(near(s.pan(), want, 0.01), "{:?} ≠ {want:?}", s.pan());
}

/// R6, С9: во время тяги лупы нет, наведения нет, указатель над полем.
#[test]
fn passive_input_while_panning() {
    let s = PanScene {
        lens: true,
        ..PanScene::new(true)
    };
    let hover_bg = style().node_bg_hover;
    let bg = style().node_bg;
    let p = fcell(1);
    // Вершины фона `node_bg` у точки `c`: сота и края соседей.
    let around = |out: &FrameOutput, c: Pos2| {
        reach(
            &verts_of(out, bg)
                .into_iter()
                .filter(|v| (*v - c).length() < S * 1.2)
                .collect::<Vec<_>>(),
            c,
        )
    };
    // Только своя сота (её вершины — 0,93 клетки; края соседей, сдвинутые
    // параллаксом, который на тяге держится, — дальше 1,0 клетки).
    let own = |out: &FrameOutput, c: Pos2| {
        reach(
            &verts_of(out, bg)
                .into_iter()
                .filter(|v| (*v - c).length() < S * 0.97)
                .collect::<Vec<_>>(),
            c,
        )
    };
    let rest_out = s.calm();
    let rest = own(&rest_out, p);
    let _ = s.to(p);
    let lensed = s.calm();
    assert!(
        !verts_of(&lensed, hover_bg).is_empty(),
        "до тяги — наведена"
    );
    let big = reach(&verts_of(&lensed, hover_bg), p);
    let _ = s.press(p);
    for i in 1..=10 {
        let out = s.to(p + vec2(2.0 * i as f32, 0.0));
        if 2.0 * i as f32 > CLICK_DIST {
            assert!(
                verts_of(&out, hover_bg).is_empty(),
                "шаг {i}: подсветки нет"
            );
            assert!(s.pointer_over.get(), "шаг {i}: указатель над полем");
        }
    }
    // Лупа погасла (кадры, пока держат неподвижно): сота под рукой — в
    // размер покоя (фон `node_bg`, вершины в пределах 93 % клетки).
    let held = s.calm();
    let c = p + vec2(20.0, 0.0);
    assert!(
        around(&held, c) < big - 5.0,
        "лупа гаснет: {} против {big}",
        around(&held, c)
    );
    let flat = own(&held, c);
    assert!(
        (flat - rest).abs() < 0.5,
        "в размер покоя: {flat} против {rest}"
    );
    assert!(verts_of(&held, hover_bg).is_empty());
    // После отпускания всё возвращается.
    let _ = s.release(c);
    let back = s.calm();
    assert!(
        !verts_of(&back, hover_bg).is_empty(),
        "после — снова наведена"
    );
}

/// Review Focus 3: сдвиг в масштабе 480 переживает смену размера и класса.
#[test]
fn pan_survives_resize_and_class_change() {
    let s = PanScene::new(true);
    s.state.borrow_mut().pan = vec2(60.0, 30.0);
    let big = s.calm();
    let p480 = glyph_at(&big, "С", C + vec2(60.0, 30.0));
    s.size.set(300.0);
    let small = s.calm();
    assert_eq!(s.pan(), vec2(60.0, 30.0), "состояние — в масштабе 480");
    let k = 0.625;
    let p300 = glyph_at(&small, "С", C + vec2(60.0, 30.0) * k);
    assert!(
        near(p300 - C, (p480 - C) * k, 1.5),
        "на экране ×0,625: {:?} против {:?}",
        p300 - C,
        (p480 - C) * k
    );
    // Компактный класс: центр достижим и кликается.
    s.size.set(220.0);
    let _ = s.calm();
    let at = C + vec2(60.0, 30.0) * (220.0 / 480.0);
    assert_eq!(actions(&s.click(at)), [0], "центр со сдвигом кликается");
    assert_eq!(s.pan(), vec2(60.0, 30.0));
}

/// Review Focus 3: мусор в `pan` — к нулю/зажат, фигуры конечны.
#[test]
fn garbage_pan_is_zeroed() {
    for bad in [
        vec2(f32::NAN, 1e9),
        vec2(f32::INFINITY, 0.0),
        vec2(1e9, -1e9),
    ] {
        let s = PanScene::new(true);
        s.state.borrow_mut().pan = bad;
        let out = s.calm();
        let p = s.pan();
        assert!(p.x.is_finite() && p.y.is_finite(), "{bad:?} → {p:?}");
        assert!(p.length() <= PAN_LIMIT + 1e-3, "{bad:?} → {p:?}");
        for shape in out.flat() {
            let b = shape.visual_bounding_rect();
            assert!(!b.is_positive() || b.is_finite(), "{bad:?}: {b:?}");
        }
    }
}

/// С5: HUD с `pan(true)` поглощает только квадрат: клик вне — миру, внутри
/// — нет; колесо над пустым местом площади мир не крутит.
#[test]
fn hud_hexfield_pan_blocks_world_only_inside_square() {
    let s = PanScene {
        host: PanHost::Hud,
        ..PanScene::new(true)
    };
    let _ = s.calm();
    let _ = s.click(egui::pos2(850.0, 320.0));
    assert!(s.world_clicked.get(), "вне квадрата — миру");
    s.world_clicked.set(false);
    let _ = s.click(AREA);
    assert!(!s.world_clicked.get(), "пустое место квадрата поглощено");
    let _ = s.to(AREA);
    let _ = s.calm();
    let _ = s.frame(vec![ev::wheel(vec2(0.0, -80.0), M)]);
    let _ = s.calm();
    assert_eq!(s.offset.get(), 0.0, "колесо над площадью мир не крутит");
    let _ = s.to(egui::pos2(850.0, 320.0));
    let _ = s.calm();
    let _ = s.frame(vec![ev::wheel(vec2(0.0, -80.0), M)]);
    let _ = s.calm();
    assert!(s.offset.get() > 1.0, "вне квадрата мир крутится");
}

/// С5: тяга с площади в HUD двигает поле, мир клика не получает.
#[test]
fn hud_hexfield_pan_drag_moves_field_not_world() {
    let s = PanScene {
        host: PanHost::Hud,
        ..PanScene::new(true)
    };
    let _ = s.calm();
    let _ = s.drag(AREA, AREA + vec2(30.0, 0.0), 6);
    assert!(near(s.pan(), vec2(30.0, 0.0), 0.01), "{:?}", s.pan());
    assert!(!s.world_clicked.get());
    assert_eq!(s.offset.get(), 0.0);
}

/// С7: нажатие в кадре, где показанный сдвиг изменился, — по клетке,
/// которую пользователь видел (прошлый проход), не по свежей раскладке.
#[test]
fn press_during_pan_animation_hits_shown_cell() {
    let s = PanScene {
        animate: true,
        ..PanScene::new(true)
    };
    s.state.borrow_mut().pan = vec2(60.0, 0.0);
    let _ = s.calm();
    let _ = s.to(AREA);
    let _ = s.frame(ev::click(AREA, M));
    let _ = s.frame(ev::click(AREA, M));
    assert_eq!(s.pan(), Vec2::ZERO);
    // Несколько кадров возврата: поле едет влево.
    let mut out = s.frame(vec![]);
    for _ in 0..2 {
        out = s.frame(vec![]);
    }
    let seen = glyph_at(&out, "С", C + vec2(50.0, 0.0));
    let _ = s.take();
    // У правого края центральной клетки, какой её видели.
    let p = seen + vec2(26.0, 0.0);
    let fresh = s.frame(ev::click(p, M));
    let now = glyph_at(&fresh, "С", seen);
    assert!(
        seen.x - now.x > 4.0,
        "в кадре нажатия поле сдвинулось: {seen:?} → {now:?}"
    );
    let _ = s.frame(vec![]);
    assert_eq!(actions(&s.take()), [0], "клетка, которую видели");
}

/// С3: уход из прямоугольника соты в пределах порога — клик, не тяга.
#[test]
fn drag_and_click_in_one_gesture_is_click() {
    let s = PanScene::new(true);
    let _ = s.calm();
    let half = S * SQRT_3 * 0.5;
    let p = fcell(2) + vec2(half - 1.5, 0.0);
    let _ = s.drag(p, p + vec2(3.0, 0.0), 3);
    let _ = s.frame(vec![]);
    assert_eq!(actions(&s.take()), [2]);
    assert_eq!(s.pan(), Vec2::ZERO);
}

/// С2: поле идёт за рукой от точки нажатия (путь до решения тяги не теряется).
#[test]
fn pan_follows_hand_from_press_origin() {
    let s = PanScene::new(true);
    let _ = s.calm();
    let _ = s.to(AREA);
    let _ = s.press(AREA);
    for i in 1..=7 {
        let _ = s.to(AREA + vec2(i as f32, 0.0));
    }
    assert!(near(s.pan(), vec2(7.0, 0.0), 0.01), "{:?}", s.pan());
    let _ = s.release(AREA + vec2(7.0, 0.0));
}

/// С6: `show_in` внутри `ScrollArea` с `pan(true)` — колесо над квадратом её
/// не крутит, вне квадрата — крутит.
#[test]
fn show_in_pan_wheel_does_not_scroll_parent() {
    let s = PanScene {
        host: PanHost::Scroll,
        ..PanScene::new(true)
    };
    let _ = s.calm();
    let _ = s.to(AREA);
    let _ = s.calm();
    let _ = s.frame(vec![ev::wheel(vec2(0.0, -80.0), M)]);
    let _ = s.calm();
    assert_eq!(s.offset.get(), 0.0, "над квадратом — не крутит");
    let _ = s.to(egui::pos2(850.0, 320.0));
    let _ = s.calm();
    let _ = s.frame(vec![ev::wheel(vec2(0.0, -80.0), M)]);
    let _ = s.calm();
    assert!(s.offset.get() > 1.0, "вне квадрата — крутит");
}

/// С8: HUD со слоем под `TSTransform` — наведение, клик и тяга по экранной
/// точке переводятся в координаты слоя.
#[test]
fn hud_with_layer_transform_hits_and_pans_in_layer_space() {
    let scale = 1.25;
    let t = egui::emath::TSTransform::new(C.to_vec2() * (1.0 - scale), scale);
    let screen = |p: Pos2| C + (p - C) * scale;
    let s = PanScene {
        host: PanHost::Hud,
        ..PanScene::new(true)
    };
    s.transform.set(Some(t));
    let _ = s.calm();
    for pos in [1usize, 9, 15] {
        let evs = s.click(screen(fcell(pos)));
        assert_eq!(actions(&evs), [pos as u32], "клетка {pos}");
    }
    // Наведение — та же клетка (подсветка у её картинки на экране).
    let hover_bg = style().node_bg_hover;
    // Клетка далеко от центра преобразования: экранная точка без перевода в
    // слой попала бы мимо неё.
    let _ = s.to(screen(fcell(21)));
    let out = s.calm();
    let v = verts_of(&out, hover_bg);
    assert!(!v.is_empty(), "наведена");
    let c = centroid(&v);
    assert!(
        (c - screen(fcell(21))).length() < 3.0 * scale,
        "подсвечена клетка под указателем: {c:?}"
    );
    // Тяга 30 pt экрана — 30/1,25 = 24 pt слоя.
    let a = screen(AREA);
    let _ = s.drag(a, a + vec2(30.0, 0.0), 6);
    assert!(near(s.pan(), vec2(24.0, 0.0), 0.05), "{:?}", s.pan());
}

/// Строка состояния не ложится на соты: поле сдвинуто вниз — она вверху
/// квадрата; сдвиг вверх и покой — внизу; у границы не дрожит.
#[test]
fn status_line_moves_up_when_field_shifted_down() {
    let s = PanScene::new(true);
    let status_y = |out: &FrameOutput| {
        text_rects(out, "Выберите пункт")
            .first()
            .map(|r| r.center().y)
            .expect("строка состояния")
    };
    let mid = C.y;
    for (pan, up) in [
        (vec2(0.0, 0.0), false),
        (vec2(0.0, -92.0), false),
        (vec2(60.0, 0.0), false),
        (vec2(0.0, 92.0), true),
        (vec2(-40.0, 60.0), true),
    ] {
        s.state.borrow_mut().pan = pan;
        let _ = s.to(AWAY);
        let out = s.calm();
        let y = status_y(&out);
        assert_eq!(y < mid, up, "{pan:?}: строка на y = {y}");
        // Ни одна сота не накрывает строку (вершины фона — вне её полосы).
        let r = text_rects(&out, "Выберите пункт")[0];
        let band = Rect::from_center_size(r.center(), vec2(r.width(), r.height()));
        let bg = style().node_bg;
        assert!(
            !verts_of(&out, bg).iter().any(|v| band.contains(*v)),
            "{pan:?}: сота под строкой"
        );
    }
    // Триггер Шмитта (B3): тяга вниз-вверх около границы — одно
    // переключение; вниз — только с зазором 2 pt (при 480), без залипания.
    s.state.borrow_mut().pan = Vec2::ZERO;
    let _ = s.calm();
    let _ = s.to(AREA);
    let _ = s.press(AREA);
    let mut ys = Vec::new();
    // Граница — около сдвига 7,6 вниз (низ сот 153 + 31,6 у полосы 192,2);
    // вниз-вверх около неё в пределах зазора (шум ±1 pt).
    for dy in [0.0, 9.0, 6.6, 8.6, 6.0, 9.0, 6.4, 10.0, 6.0] {
        let out = s.to(AREA + vec2(CLICK_DIST + 4.0, dy));
        ys.push(status_y(&out) < mid);
    }
    let flips = ys.windows(2).filter(|w| w[0] != w[1]).count();
    assert!(ys[1], "сдвиг 9 вниз — наверх: {ys:?}");
    assert!(flips <= 1, "строка дрожит: {ys:?}");
    // Отошли дальше зазора — строка вернулась вниз (раньше держалась до 6·k).
    let out = s.to(AREA + vec2(CLICK_DIST + 4.0, 5.0));
    assert!(status_y(&out) > mid, "зазор 2,6 — вниз");
    let _ = s.release(AREA + vec2(CLICK_DIST + 4.0, 5.0));
}

/// Клавиатура увела roving на клетку за краем квадрата — поле подвинулось
/// ровно так, чтобы клетка была видна целиком.
#[test]
fn keyboard_roving_reveals_cell_beyond_square() {
    let s = PanScene::new(true);
    s.state.borrow_mut().pan = vec2(0.0, -92.0);
    let _ = s.calm();
    for k in [egui::Key::Tab, egui::Key::ArrowUp, egui::Key::ArrowUp] {
        let _ = s.frame(ev::key(k, M));
        let _ = s.frame(vec![]);
    }
    assert_eq!(s.pan(), vec2(0.0, -92.0), "видимые клетки сдвиг не трогают");
    // Третья ↑ — клетка (2, −3) (позиция 19): верх клетки −153 − 34 − 92 за
    // краем −240; поле — до −53.
    let _ = s.frame(ev::key(egui::Key::ArrowUp, M));
    let _ = s.calm();
    assert!(near(s.pan(), vec2(0.0, -53.0), 0.05), "{:?}", s.pan());
    let _ = s.take();
    let _ = s.frame(ev::key(egui::Key::Enter, M));
    let _ = s.frame(vec![]);
    assert_eq!(actions(&s.take()), [19]);
}

// ---------------------------------------------------------------------------
// Ревью этапа 2 (Task 13): регрессии.

/// R9: невидимый хаб поля указателю не цель и над **пустой** центральной
/// позицией (узлов нет; узел закреплён в другой позиции, без `slots`):
/// клик уходит миру, фокус панель не берёт. Tab и Enter работают как прежде.
#[test]
fn hexfield_hidden_hub_never_takes_pointer() {
    // Узлов нет: центр — заглушка без слотов.
    let s = Scene::new(field_cfg(0));
    s.frame(vec![]);
    let evs = s.click(C);
    assert!(evs.is_empty(), "{evs:?}");
    assert!(s.seen.borrow().canvas_clicked, "пустой центр — миру");
    assert!(!s.seen.borrow().focused, "клик фокус не берёт");
    // Узел 0 закреплён в позиции 3: центр пуст.
    let s = Scene::new(field_cfg(1));
    s.state.borrow_mut().slots = vec![
        None,
        None,
        None,
        Some(egui_radial::RadialId::new(("h", 0u32)).value()),
    ];
    s.frame(vec![]);
    assert_eq!(actions(&s.click(fcell(3))), [0], "узел — в позиции 3");
    let evs = s.click(C);
    assert!(evs.is_empty(), "{evs:?}");
    assert!(s.seen.borrow().canvas_clicked, "пустой центр — миру");
    assert!(!s.seen.borrow().focused, "клик фокус не берёт");
    // Клавиатура: Tab — невидимый хаб, Enter — roving-цель (позиция 3).
    // Холст мира тоже Tab-остановка: до поля — не больше двух нажатий.
    for _ in 0..2 {
        if !s.seen.borrow().focused {
            s.frame(ev::key(egui::Key::Tab, M));
            s.frame(vec![]);
        }
    }
    assert!(s.seen.borrow().focused, "Tab — полю");
    s.take();
    s.frame(ev::key(egui::Key::Enter, M));
    s.frame(vec![]);
    assert_eq!(actions(&s.take()), [0], "Enter — roving-цель");
}

/// Совместимость невидимого хаба поля с egui (A10): хаб — только якорь фокуса
/// клавиатуры (`Sense::focusable_noninteractive`), без клика и тяги. Tab —
/// одна остановка; Enter/Space — roving-цель ровно один раз (без fake-click
/// egui); удержание Enter идёт обычным конвейером; указатель хаб не
/// захватывает и в фокусе; AccessKit: роль `Group`, `Focus` без `Click`,
/// `focus` дерева — хаб, `active_descendant` — roving-цель, запрос `Focus`
/// фокусирует. При обновлении egui этот тест — первый сигнал.
#[test]
fn hexfield_focus_anchor_compat() {
    use egui::accesskit::{Action, NodeId, Role};
    // Модель: 0 — три узла от центра (второй — с удержанием); 1 — один
    // узел, закреплённый в позиции 3 (центр пуст).
    let model = Cell::new(0u8);
    let rig = Rig::new([1000.0, 640.0]).with_accesskit().warmed_up();
    let state = RefCell::new(RadialState::default());
    let seen = RefCell::new(Seen::default());
    let dragged = Cell::new(false);
    let draw = |ui: &mut Ui| {
        let canvas = ui.interact(ui.max_rect(), Id::unique("world"), Sense::click_and_drag());
        let r = if model.get() == 0 {
            Radial::new()
                .node(Node::new("Центр", 0u32).id("a0"))
                .node(
                    Node::new("Держать", 1u32)
                        .id("a1")
                        .hold_to_confirm(Duration::from_millis(200)),
                )
                .node(Node::new("Два", 2u32).id("a2"))
        } else {
            Radial::new().node(Node::new("Один", 7u32).id("p0"))
        };
        let out = HexField::new("anchor")
            .style(style())
            .size(Size::Fixed(480.0))
            .animate(false)
            .show_in(ui, square(), &r, &mut state.borrow_mut());
        let mut s = seen.borrow_mut();
        s.canvas_clicked |= canvas.clicked();
        dragged.set(dragged.get() | canvas.dragged());
        s.events.extend(out.events);
        s.focused = out.focused;
    };
    let frame = |e: Vec<egui::Event>| rig.frame(e, &draw);
    let take = || std::mem::take(&mut seen.borrow_mut().events);
    let focused = || seen.borrow().focused;
    let tab_in = || {
        for _ in 0..3 {
            if !focused() {
                let _ = frame(ev::key(egui::Key::Tab, M));
                let _ = frame(vec![]);
            }
        }
        assert!(focused(), "Tab — полю");
    };
    let ak = |out: &FrameOutput, label: &str| -> NodeId {
        out.accesskit_update()
            .expect("AccessKit")
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .map(|(id, _)| *id)
            .unwrap_or_else(|| panic!("узел «{label}»"))
    };

    let _ = frame(vec![]);
    tab_in();
    // Одна остановка: следующий Tab уходит с панели.
    let _ = frame(ev::key(egui::Key::Tab, M));
    let _ = frame(vec![]);
    assert!(!focused(), "у поля одна остановка Tab");
    tab_in();

    // AccessKit: хаб — группа «Поле сот» с `Focus`, без `Click`; фокус дерева
    // на нём; конечные границы.
    let out = frame(vec![]);
    let upd = out.accesskit_update().expect("AccessKit");
    let hub = ak(&out, "Поле сот");
    let node = &upd.nodes.iter().find(|(id, _)| *id == hub).expect("хаб").1;
    assert_eq!(node.role(), Role::Group);
    assert!(node.supports_action(Action::Focus), "Focus");
    assert!(!node.supports_action(Action::Click), "Click у якоря нет");
    let b = node.bounds().expect("границы якоря");
    assert!(b.x0.is_finite() && b.x1 > b.x0 && b.y1 > b.y0, "{b:?}");
    assert_eq!(upd.focus, hub, "фокус дерева — хаб");
    // Roving без цели встал на центр: `active_descendant` — «Центр».
    assert_eq!(node.active_descendant(), Some(ak(&out, "Центр")));

    // Enter и Space — roving-цель, ровно один раз.
    let _ = take();
    let _ = frame(ev::key(egui::Key::Enter, M));
    let _ = frame(vec![]);
    assert_eq!(actions(&take()), [0], "Enter — центр, один раз");
    let _ = frame(ev::key(egui::Key::Space, M));
    let _ = frame(vec![]);
    assert_eq!(actions(&take()), [0], "Space — центр, один раз");

    // AccessKit `Focus` на «Держать» — roving туда; удержание Enter —
    // обычным конвейером (событие нажатия не съедено раньше него).
    let out = frame(vec![]);
    let target = ak(&out, "Держать");
    let _ = frame(vec![egui::Event::AccessKitActionRequest(
        egui::accesskit::ActionRequest {
            action: Action::Focus,
            target_tree: egui::accesskit::TreeId::ROOT,
            target_node: target,
            data: None,
        },
    )]);
    let out = frame(vec![]);
    assert!(focused());
    let upd = out.accesskit_update().expect("AccessKit");
    let hubn = &upd.nodes.iter().find(|(id, _)| *id == hub).expect("хаб").1;
    assert_eq!(hubn.active_descendant(), Some(target));
    let _ = take();
    let _ = frame(vec![ev::key_event(egui::Key::Enter, true, M)]);
    assert!(
        take()
            .iter()
            .any(|e| matches!(e, RadialEvent::HoldProgress { t, .. } if *t == 0.0)),
        "Enter начал удержание"
    );
    for _ in 0..30 {
        let _ = frame(vec![]);
    }
    let _ = frame(vec![ev::key_event(egui::Key::Enter, false, M)]);
    let _ = frame(vec![]);
    assert_eq!(actions(&take()), [1], "удержание — одно действие");

    // AccessKit `Focus` на сам хаб возвращает фокус после ухода. Roving —
    // на «Два» (без удержания): Enter без фокуса его бы и выбрал.
    let out = frame(vec![]);
    let two = ak(&out, "Два");
    let _ = frame(vec![egui::Event::AccessKitActionRequest(
        egui::accesskit::ActionRequest {
            action: Action::Focus,
            target_tree: egui::accesskit::TreeId::ROOT,
            target_node: two,
            data: None,
        },
    )]);
    let _ = frame(vec![]);
    let _ = frame(ev::key(egui::Key::Tab, M));
    let _ = frame(vec![]);
    assert!(!focused());
    // Без фокуса Enter якорю не принадлежит.
    let _ = take();
    let _ = frame(ev::key(egui::Key::Enter, M));
    let _ = frame(vec![]);
    assert!(actions(&take()).is_empty(), "Enter без фокуса — не полю");
    let _ = frame(vec![egui::Event::AccessKitActionRequest(
        egui::accesskit::ActionRequest {
            action: Action::Focus,
            target_tree: egui::accesskit::TreeId::ROOT,
            target_node: hub,
            data: None,
        },
    )]);
    let _ = frame(vec![]);
    assert!(focused(), "AccessKit Focus — хабу");

    // Указатель: центр пуст (узел в позиции 3), хаб в фокусе — клик и тяга
    // над центром достаются миру.
    model.set(1);
    state.borrow_mut().slots = vec![
        None,
        None,
        None,
        Some(egui_radial::RadialId::new("p0").value()),
    ];
    let _ = frame(vec![]);
    tab_in();
    let _ = frame(vec![egui::Event::PointerMoved(C)]);
    seen.borrow_mut().canvas_clicked = false;
    let _ = frame(ev::click(C, M));
    let _ = frame(vec![]);
    assert!(seen.borrow().canvas_clicked, "клик над якорем — миру");
    assert!(actions(&take()).is_empty());
    let _ = rig.drag(C, C + vec2(40.0, 0.0), 4, M, &draw);
    assert!(dragged.get(), "тяга над якорем — миру");
}

/// §7.5 при `pan(true)`: клик по пустому месту площади тяги закрывает чипы,
/// тяга с него — нет.
#[test]
fn pan_area_click_closes_chips_drag_does_not() {
    let s = PanScene::new(true);
    let _ = s.calm();
    let _ = s.click(fcell(2));
    assert!(s.state.borrow().open.is_some(), "чипы узла 2 открыты");
    let _ = s.click(AREA);
    assert!(s.state.borrow().open.is_none(), "клик по площади — закрыты");
    let _ = s.click(fcell(2));
    assert!(s.state.borrow().open.is_some());
    let _ = s.drag(AREA, AREA + vec2(20.0, 0.0), 4);
    let _ = s.calm();
    assert!(s.state.borrow().open.is_some(), "тяга чипы не закрывает");
    assert!(near(s.pan(), vec2(20.0, 0.0), 0.01), "{:?}", s.pan());
}

/// HUD: занятое свёрнутой панели — хаб раскладки вида. Карточка `HexOrbit`
/// у угла рамки целиком внутри; поле сот `collapsed` не читает и кладётся
/// квадратом.
#[test]
fn hud_hex_footprint_follows_view() {
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 640.0));
    let rig = rig();
    let used = Cell::new(Rect::NOTHING);
    let st = RefCell::new(RadialState::default());
    st.borrow_mut().collapsed = true;
    for _ in 0..3 {
        rig.frame(vec![], |ui| {
            let out = HexOrbit::new("c")
                .style(style())
                .size(Size::Fixed(480.0))
                .align(egui::Align2::RIGHT_BOTTOM)
                .animate(false)
                .show_hud(
                    ui.ctx(),
                    Id::unique("hud-hexorbit"),
                    &nodes(5),
                    &mut st.borrow_mut(),
                );
            used.set(out.used_rect);
        });
    }
    let card = hub_rect();
    let u = used.get();
    assert!(screen.contains_rect(u), "карточка в рамке: {u:?}");
    assert!(
        (u.width() - card.width()).abs() < 0.5 && (u.height() - card.height()).abs() < 0.5,
        "занятое — карточка: {u:?}"
    );
    assert!(
        (u.right() - screen.right()).abs() < 1.0 || (u.bottom() - screen.bottom()).abs() < 1.0,
        "у угла: {u:?}"
    );

    let st = RefCell::new(RadialState::default());
    st.borrow_mut().collapsed = true;
    for _ in 0..3 {
        rig.frame(vec![], |ui| {
            let out = HexField::new("f")
                .style(style())
                .size(Size::Fixed(480.0))
                .align(egui::Align2::RIGHT_BOTTOM)
                .animate(false)
                .show_hud(
                    ui.ctx(),
                    Id::unique("hud-hexfield"),
                    &nodes(5),
                    &mut st.borrow_mut(),
                );
            used.set(out.used_rect);
        });
    }
    let u = used.get();
    assert!(screen.contains_rect(u), "квадрат поля в рамке: {u:?}");
    assert!((u.width() - 480.0).abs() < 0.5, "занятое — квадрат: {u:?}");
}

/// R9: перенос у поля сот игнорируется и у кнопки-хаба класса `Hub`.
#[test]
fn hud_hexfield_hub_class_is_not_movable() {
    let rig = rig();
    let st = RefCell::new(RadialState::default());
    let events = RefCell::new(Vec::new());
    let center = Pos2::new(500.0, 320.0);
    let draw = |ui: &mut Ui| {
        let out = HexField::new("f")
            .style(style())
            .size(Size::Fixed(120.0))
            .movable(true)
            .animate(false)
            .show_hud(
                ui.ctx(),
                Id::unique("hud-hub"),
                &nodes(5),
                &mut st.borrow_mut(),
            );
        assert_eq!(out.class, Class::Hub);
        events.borrow_mut().extend(out.events);
    };
    rig.frame(vec![egui::Event::PointerMoved(center)], draw);
    rig.frame(ev::press(center, M), draw);
    for i in 1..=8 {
        rig.frame(
            vec![egui::Event::PointerMoved(
                center + vec2(10.0 * i as f32, 0.0),
            )],
            draw,
        );
    }
    rig.frame(ev::release(center + vec2(80.0, 0.0), M), draw);
    rig.frame(vec![], draw);
    assert!(
        st.borrow().placement.is_none(),
        "{:?}",
        st.borrow().placement
    );
    let evs = events.borrow();
    assert!(
        !evs.iter().any(|e| matches!(e, RadialEvent::Moved(_))),
        "{evs:?}"
    );
}

// ---------------------------------------------------------------------------
// Скошенные чипы сот (волна 5, спека §9.2): форма, попадание, содержимое
// внутри срезов, прогресс по периметру, фокус внутри.

/// `n` узлов `Сота i`; у узла 2 — дети всех видов содержимого: короткая и
/// длинная подписи, значок с бейджем, шаг, индикатор, прогресс,
/// переключатель, выключенный.
fn rich_nodes(n: u32) -> Radial<'static, u32> {
    let mut r = Radial::new();
    for i in 0..n {
        let mut node = Node::new(format!("Сота {i}"), i).id(("h", i));
        if i == 2 {
            node = node
                .child(Child::new("Да", 100).id("r.short"))
                .child(Child::new("Очень длинная подпись действия", 101).id("r.long"))
                .child(
                    Child::new("Почта", 102)
                        .id("r.mail")
                        .glyph(Glyph::new("M"))
                        .badge(Badge::count(12)),
                )
                .child(Child::stepper("Шаг", 1.0, 0.0..=5.0, 0.5).id("r.step"))
                .child(Child::gauge("Заряд", 0.42).id("r.gauge"))
                .child(Child::new("Загрузка", 103).id("r.prog").progress(0.6))
                .child(Child::toggle("Звук", true).id("r.toggle"))
                .child(Child::new("Нельзя", 104).id("r.off").enabled(false));
        }
        r.push(node);
    }
    r
}

/// Тела скошенных чипов: меши высотой с чип (20–30 pt) шире 40 pt.
fn chip_bodies(out: &FrameOutput) -> Vec<Rect> {
    meshes(out)
        .iter()
        .map(Mesh::calc_bounds)
        .filter(|b| (20.0..30.0).contains(&b.height()) && b.width() > 40.0)
        .collect()
}

/// Меш тела чипа, накрывающий точку `c`.
fn chip_mesh_at(out: &FrameOutput, c: Pos2) -> Mesh {
    meshes(out)
        .into_iter()
        .filter(|m| {
            let b = m.calc_bounds();
            b.contains(c) && (20.0..30.0).contains(&b.height())
        })
        .min_by(|a, b| a.calc_bounds().area().total_cmp(&b.calc_bounds().area()))
        .expect("меш тела чипа")
}

/// Ограничивающий прямоугольник тела чипа под точкой `c` и катеты среза —
/// по вершинам меша, независимо от кода формы: горизонтальный — от левого
/// края до ближайшей вершины верхней стороны, вертикальный — от верха до
/// ближайшей вершины левой стороны (внешний край растушёвки — край формы).
fn chip_geom_at(out: &FrameOutput, c: Pos2) -> (Rect, Vec2) {
    let m = chip_mesh_at(out, c);
    let b = m.calc_bounds();
    let min = |it: &mut dyn Iterator<Item = f32>| it.fold(f32::INFINITY, f32::min);
    let cx = min(&mut m
        .vertices
        .iter()
        .filter(|v| (v.pos.y - b.top()).abs() < 0.3)
        .map(|v| v.pos.x - b.left()));
    let cy = min(&mut m
        .vertices
        .iter()
        .filter(|v| (v.pos.x - b.left()).abs() < 0.3)
        .map(|v| v.pos.y - b.top()));
    (b, vec2(cx, cy))
}

fn chip_geom(out: &FrameOutput, label: &str) -> (Rect, Vec2) {
    // Карточка хаба называет наведённый или фокусный чип — не он.
    let hub = hub_rect();
    let t: Vec<Rect> = text_rects(out, label)
        .into_iter()
        .filter(|r| !hub.contains(r.center()))
        .collect();
    assert_eq!(t.len(), 1, "{label}: {:?}", out.texts());
    chip_geom_at(out, t[0].center())
}

/// Независимый оракул скошенной пилюли: знаковое расстояние до контура
/// (внутри > 0) по восьми рёбрам из прямоугольника и катетов.
fn chamfer_dist(r: Rect, cut: Vec2, p: Pos2) -> f32 {
    let (l, t, rr, b) = (r.left(), r.top(), r.right(), r.bottom());
    let v = [
        Pos2::new(l, t + cut.y),
        Pos2::new(l + cut.x, t),
        Pos2::new(rr - cut.x, t),
        Pos2::new(rr, t + cut.y),
        Pos2::new(rr, b - cut.y),
        Pos2::new(rr - cut.x, b),
        Pos2::new(l + cut.x, b),
        Pos2::new(l, b - cut.y),
    ];
    let mut inside = false;
    let mut dist = f32::INFINITY;
    for i in 0..8 {
        let (a, c) = (v[i], v[(i + 1) % 8]);
        if (a.y > p.y) != (c.y > p.y) {
            let x = a.x + (p.y - a.y) / (c.y - a.y) * (c.x - a.x);
            if p.x < x {
                inside = !inside;
            }
        }
        let e = c - a;
        let len2 = e.length_sq();
        let tt = if len2 > 0.0 {
            ((p - a).dot(e) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        dist = dist.min((p - (a + e * tt)).length());
    }
    if inside { dist } else { -dist }
}

/// Открыть узел 2 и вернуть кадр без указателя над панелью.
fn open_node2(s: &Scene) -> FrameOutput {
    s.state
        .borrow_mut()
        .set_open(Some(egui_radial::RadialId::new(("h", 2u32))));
    s.frame(vec![]);
    s.frame(vec![egui::Event::PointerMoved(AWAY)])
}

/// Клик в точке `p` при раскрытом узле 2: действия клика.
fn click_open(s: &Scene, p: Pos2) -> Vec<u32> {
    open_node2(s);
    actions(&s.click(p))
}

/// Попадание по форме, а не по прямоугольнику: центр, у вертикальной
/// стороны, у верхней стороны и на 1,5 pt внутри середины среза — чип;
/// угол прямоугольника и 1,5 pt снаружи среза — не чип (у `HexOrbit` там
/// пусто: нажатие поглощается без действия, как угол квадрата круга).
#[test]
fn chamfer_chips_hit_by_shape_not_bbox() {
    for field in [false, true] {
        let s = Scene::new(Cfg {
            field,
            ..Cfg::default()
        });
        s.frame(vec![]);
        let out = open_node2(&s);
        let (r, cut) = chip_geom(&out, "Второй");
        assert!(
            (r.height() - 26.0).abs() < 0.6,
            "высота как у пилюли: {r:?}"
        );
        assert!(cut.x > 3.0 && cut.y > 3.0, "срез есть: {cut:?}");
        let cy = r.center().y;
        // Середина левого верхнего среза и внутренняя нормаль к нему.
        let m = Pos2::new(r.left() + cut.x * 0.5, r.top() + cut.y * 0.5);
        let n = vec2(cut.y, cut.x).normalized();
        let inside = [
            r.center(),
            Pos2::new(r.left() + 1.5, cy),
            Pos2::new(r.right() - 1.5, cy),
            Pos2::new(r.center().x, r.top() + 1.5),
            Pos2::new(r.center().x, r.bottom() - 1.5),
            m + n * 1.5,
        ];
        for p in inside {
            assert!(chamfer_dist(r, cut, p) > 0.5, "оракул: {p:?} внутри");
            assert_eq!(click_open(&s, p), [101], "поле {field}: {p:?} — чип");
        }
        let outside = [
            r.left_top() + vec2(0.75, 0.75),
            r.right_top() + vec2(-0.75, 0.75),
            r.left_bottom() + vec2(0.75, -0.75),
            r.right_bottom() + vec2(-0.75, -0.75),
            m - n * 1.5,
        ];
        for p in outside {
            assert!(chamfer_dist(r, cut, p) < -0.5, "оракул: {p:?} снаружи");
            let got = click_open(&s, p);
            assert!(!got.contains(&101), "поле {field}: угол {p:?} поймал чип");
            if !field {
                assert!(got.is_empty(), "угол над пустотой — без действия: {got:?}");
            }
        }
    }
}

/// Ширина — по тексту, высота — как у пилюли, срез постоянный; соседние
/// чипы не перекрываются; подписи, значок, знаки и «NN %» — внутри срезов
/// (чернила не ближе 1,5 pt к контуру), бейдж — внутри формы у верхнего
/// правого угла.
#[test]
fn chamfer_chip_contents_inside_cuts_and_width_by_text() {
    for field in [false, true] {
        let s = Scene::new(Cfg {
            field,
            rich: true,
            ..Cfg::default()
        });
        s.frame(vec![]);
        let out = open_node2(&s);
        let bodies = chip_bodies(&out);
        assert_eq!(bodies.len(), 8, "поле {field}: {bodies:?}");
        for (i, a) in bodies.iter().enumerate() {
            for b in &bodies[i + 1..] {
                assert!(!a.intersects(*b), "поле {field}: {a:?} и {b:?} перекрыты");
            }
        }
        let (short, cut_s) = chip_geom(&out, "Да");
        let (long, cut_l) = chip_geom(&out, "Очень длинная подпись действия");
        assert!(long.width() > short.width() + 40.0, "ширина по тексту");
        assert!(short.width() >= 2.5 * 26.0 - 0.5, "не обрубок: {short:?}");
        assert!((cut_s - cut_l).length() < 0.6, "срез постоянный");
        for label in ["Да", "Почта", "Загрузка", "Звук", "Нельзя", "42 %", "1.0"]
        {
            let t = text_rects(&out, label);
            assert_eq!(t.len(), 1, "поле {field}: «{label}» {:?}", out.texts());
            let t = t[0];
            let (r, cut) = chip_geom_at(&out, t.center());
            // Чернила — полоса ±0,5 кегля (11,5) по высоте строки.
            let cy = t.center().y;
            for p in [
                Pos2::new(t.left(), cy - 5.75),
                Pos2::new(t.left(), cy + 5.75),
                Pos2::new(t.right(), cy - 5.75),
                Pos2::new(t.right(), cy + 5.75),
            ] {
                let d = chamfer_dist(r, cut, p);
                assert!(d >= 1.5, "поле {field}: «{label}» {p:?} у контура ({d:.2})");
            }
        }
        // Знаки «−» и «+» шага — отрезки внутри срезов (концы не ближе 1,5 pt
        // к контуру).
        let (step, cut) = chip_geom(&out, "1.0");
        let signs: Vec<[Pos2; 2]> = out
            .flat()
            .into_iter()
            .filter_map(|sh| match sh {
                Shape::LineSegment { points, stroke }
                    if step.contains(points[0]) && stroke.color == style().fg_dim =>
                {
                    Some(points)
                }
                _ => None,
            })
            .collect();
        assert_eq!(signs.len(), 3, "«−» и «+»: {signs:?}");
        for p in signs.iter().flatten() {
            let d = chamfer_dist(step, cut, *p);
            assert!(d >= 1.5, "поле {field}: знак {p:?} у контура ({d:.2})");
        }
        // Длинная подпись — с многоточием внутри своего чипа.
        let t = text_rects(&out, "Очень длинная подпись действия")[0];
        assert!(
            long.contains_rect(t.shrink2(vec2(0.0, 2.0))),
            "{t:?} в {long:?}"
        );
        // Бейдж «12» — прямоугольник цвета `warn` внутри формы чипа «Почта».
        let (mail, cut) = chip_geom(&out, "Почта");
        let warn = style().warn;
        let badge: Vec<Rect> = out
            .rects()
            .into_iter()
            .filter(|r| r.fill == warn && mail.intersects(r.rect))
            .map(|r| r.rect)
            .collect();
        assert_eq!(badge.len(), 1, "бейдж: {badge:?}");
        let b = badge[0];
        for p in [
            b.left_top(),
            b.right_top(),
            b.left_bottom(),
            b.right_bottom(),
        ] {
            assert!(
                chamfer_dist(mail, cut, p) >= 0.5,
                "угол бейджа {p:?} за формой"
            );
        }
        assert!(b.center().x > mail.center().x && b.center().y < mail.center().y + 1.0);
    }
}

/// Прогресс — по периметру внутри формы: вершины полосы цвета акцента не
/// ближе 1,25 pt к краю (контур 1 pt и зазор), старт у середины верхней
/// стороны, по часовой; 60 % не доходят до левой верхней четверти.
#[test]
fn chamfer_progress_runs_along_perimeter_inside() {
    let s = Scene::new(Cfg {
        rich: true,
        ..Cfg::default()
    });
    s.frame(vec![]);
    let out = open_node2(&s);
    let (r, cut) = chip_geom(&out, "Загрузка");
    let m = chip_mesh_at(&out, r.center());
    let acc = style().accent;
    let fill: Vec<Pos2> = m
        .vertices
        .iter()
        .filter(|v| v.color == acc)
        .map(|v| v.pos)
        .collect();
    assert!(fill.len() > 10, "полоса прогресса в меше тела");
    for p in &fill {
        let d = chamfer_dist(r, cut, *p);
        assert!(d >= 1.2, "{p:?} у края ({d:.2})");
    }
    let top_mid = Pos2::new(r.center().x, r.top() + 2.75);
    assert!(
        fill.iter().any(|p| (*p - top_mid).length() < 2.0),
        "старт — середина верха"
    );
    assert!(
        fill.iter().any(|p| p.x > r.right() - 4.0),
        "идёт по правой стороне"
    );
    let late = fill
        .iter()
        .filter(|p| p.x < r.center().x - 4.0 && p.y < r.center().y - 4.0)
        .count();
    assert_eq!(late, 0, "левый верх — последние 40 %: не заполнен");
}

/// Фокус чипа — контур 1 px внутри формы: Tab, Tab, → → → (узел 2), Enter
/// (roving — первый чип).
#[test]
fn chamfer_chip_focus_ring_inside() {
    let s = Scene::new(Cfg::default());
    s.frame(vec![]);
    for k in [
        egui::Key::Tab,
        egui::Key::Tab,
        egui::Key::ArrowRight,
        egui::Key::ArrowRight,
        egui::Key::ArrowRight,
        egui::Key::Enter,
    ] {
        s.frame(ev::key(k, M));
        s.frame(vec![]);
    }
    let out = s.frame(vec![egui::Event::PointerMoved(AWAY)]);
    assert!(s.seen.borrow().focused, "панель в фокусе");
    let (r, cut) = chip_geom(&out, "Первый");
    let m = chip_mesh_at(&out, r.center());
    let ring: Vec<Pos2> = m
        .vertices
        .iter()
        .filter(|v| v.color == FOCUS_RING)
        .map(|v| v.pos)
        .collect();
    assert!(!ring.is_empty(), "контур фокуса у первого чипа");
    for p in &ring {
        let d = chamfer_dist(r, cut, *p);
        assert!((-0.01..=1.6).contains(&d), "{p:?}: {d:.2} от края");
    }
}
