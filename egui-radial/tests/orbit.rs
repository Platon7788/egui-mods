//! Орбита (Task 9, спека §7.1–7.5, §7.10, §9.1): раскладка, рисование, чипы,
//! подписи, строка состояния, хаб, комета, анимация и простой.
//!
//! Проверки — по фигурам кадра (`FrameOutput::flat`): узлы — круги радиуса
//! 25 на расстоянии 124 от центра, хаб — круг 30 в центре, комета — круг 5
//! цвета акцента, чипы — скруглённые прямоугольники высотой не больше 26,
//! подписи и строка состояния — тексты. Экран 600 × 600, панель `show_in` в
//! квадрате 480 с центром (300, 300): стиль не масштабируется.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::time::Duration;

use egui::epaint::{CircleShape, RectShape};
use egui::{
    Color32, Event, FontId, Id, Modifiers, Pos2, Rect, Shape, Ui, Vec2, Visuals, pos2, vec2,
};
use egui_radial::{
    Badge, Child, Glyph, Hub, Labels, Node, Orbit, Radial, RadialId, RadialOutput, RadialState,
    RadialStyle, Size,
};
use egui_test_rig::{FrameOutput, Rig, ev};

const M: Modifiers = Modifiers::NONE;
const C: Pos2 = Pos2::new(300.0, 300.0);
const RING: f32 = 124.0;
/// Радиус `CircleShape` узла: штрих 1 px в epaint 0.37 — снаружи радиуса,
/// и полпикселя растушёвки — внешний край ровно край области попадания 25.
const NODE_R: f32 = 23.5;
/// Радиус `CircleShape` хаба (область попадания 30).
const HUB_R: f32 = 28.5;
/// Точка вне квадрата панели: указатель «ушёл».
const AWAY: Pos2 = Pos2::new(595.0, 595.0);
/// Строка состояния — ниже этой линии (подписи нижнего узла выше).
const STATUS_Y: f32 = 485.0;

fn style() -> RadialStyle {
    RadialStyle::from_visuals(&Visuals::dark())
}

fn square() -> Rect {
    Rect::from_center_size(C, Vec2::splat(480.0))
}

fn collapsed_state() -> RadialState {
    let mut s = RadialState::default();
    s.collapsed = true;
    s
}

fn rig() -> Rig {
    Rig::new([600.0, 600.0]).warmed_up()
}

/// Центр узла `i` из `n` вокруг центра `c`.
fn node_at(c: Pos2, i: usize, n: usize) -> Pos2 {
    let a = (-90.0 + 360.0 * i as f32 / n as f32).to_radians();
    c + RING * vec2(a.cos(), a.sin())
}

fn node(i: usize, n: usize) -> Pos2 {
    node_at(C, i, n)
}

/// Настройки панели теста.
#[derive(Clone)]
struct Cfg {
    style: RadialStyle,
    labels: Labels,
    filter: String,
    animate: bool,
    hub: Hub<'static>,
    backdrop: bool,
}

impl Default for Cfg {
    fn default() -> Self {
        Self {
            style: style(),
            labels: Labels::Auto,
            filter: String::new(),
            animate: true,
            hub: Hub::new(),
            backdrop: false,
        }
    }
}

fn show(
    ui: &mut Ui,
    cfg: &Cfg,
    radial: &Radial<'_, u32>,
    state: &mut RadialState,
) -> RadialOutput<u32> {
    Orbit::new("orbit")
        .style(cfg.style.clone())
        .size(Size::Fixed(480.0))
        .labels(cfg.labels)
        .filter(&cfg.filter)
        .animate(cfg.animate)
        .hub(cfg.hub.clone())
        .backdrop(cfg.backdrop)
        .show_in(ui, square(), radial, state)
}

fn actions(n: usize) -> Radial<'static, u32> {
    let mut r = Radial::new();
    for i in 0..n {
        r.push(Node::new(format!("Пункт {i}"), i as u32));
    }
    r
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

/// Узлы кольца вокруг `c`: круги радиуса 25 на расстоянии 124.
fn node_circles_at(out: &FrameOutput, c: Pos2) -> Vec<CircleShape> {
    circles(out)
        .into_iter()
        .filter(|s| {
            (s.radius - NODE_R).abs() < 0.01 && ((s.center - c).length() - RING).abs() < 0.01
        })
        .collect()
}

fn node_circles(out: &FrameOutput) -> Vec<CircleShape> {
    node_circles_at(out, C)
}

/// Угол точки от центра в `[0, 360)` (−90 — верх → 270).
fn angle_of(p: Pos2) -> f32 {
    let v = p - C;
    v.y.atan2(v.x).to_degrees().rem_euclid(360.0)
}

/// Подписи узлов (тексты из `names` выше строки состояния).
fn labels(out: &FrameOutput, names: &[&str]) -> BTreeSet<String> {
    out.text_hits()
        .into_iter()
        .filter(|t| t.pos.y < STATUS_Y && names.contains(&t.text.as_str()))
        .map(|t| t.text)
        .collect()
}

fn set(v: &[&str]) -> BTreeSet<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

fn chip_rects(out: &FrameOutput) -> Vec<RectShape> {
    out.rects()
        .into_iter()
        .filter(|r| r.rect.height() <= 26.5 && r.fill.a() > 0)
        .collect()
}

#[test]
fn ring_nodes_equal_angles_from_top_clockwise() {
    let rig = rig();
    let glyphs = ["1", "2", "3", "4", "5"];
    let mut state = RadialState::default();
    let cfg = Cfg {
        labels: Labels::None,
        ..Cfg::default()
    };
    let out = rig.settle(3, |ui| {
        let mut r = Radial::new();
        for (i, g) in glyphs.iter().enumerate() {
            r.push(Node::new(format!("N{i}"), i as u32).glyph(Glyph::new(*g)));
        }
        let _ = show(ui, &cfg, &r, &mut state);
    });
    let nodes = node_circles(&out);
    assert_eq!(nodes.len(), 5, "{nodes:?}");
    for (i, g) in glyphs.iter().enumerate() {
        // Значок узла `i` стоит в центре круга под углом −90 + 72·i.
        let hit = out.find_text(g).expect("значок узла");
        let c = Rect::from_min_size(hit.pos, hit.galley.size()).center();
        let want = node(i, 5);
        assert!(
            (c - want).length() < 3.0,
            "узел {i}: значок в {c:?}, ждали {want:?}"
        );
        assert!(
            nodes.iter().any(|s| (s.center - want).length() < 0.01),
            "нет круга узла {i} в {want:?}"
        );
        let a = angle_of(want);
        let expect = (270.0 + 72.0 * i as f32).rem_euclid(360.0);
        assert!((a - expect).abs() < 0.01, "узел {i}: угол {a}");
    }
}

#[test]
fn chips_open_on_enter_and_stay_inside_bounds_at_every_angle() {
    const N: usize = 8;
    let make = || {
        let mut r = Radial::new();
        for i in 0..N {
            r.push(
                Node::container(format!("Узел {i}"))
                    .child(Child::new("Первый длинный пункт", 100 + i as u32))
                    .child(Child::new("Второй", 200 + i as u32))
                    .child(Child::new("Третий", 300 + i as u32)),
            );
        }
        r
    };
    for i in 0..N {
        let rig = rig();
        let state = RefCell::new(RadialState::default());
        let cfg = Cfg::default();
        let mut f = |ui: &mut Ui| {
            let _ = show(ui, &cfg, &make(), &mut state.borrow_mut());
        };
        let out = rig.frame(vec![], &mut f);
        assert!(chip_rects(&out).is_empty(), "до раскрытия чипов нет");

        let mut widths = Vec::new();
        let mut out = rig.frame(ev::click(node(i, N), M), &mut f);
        for frame in 0..90 {
            let chips = chip_rects(&out);
            for c in &chips {
                assert!(
                    square().expand(0.01).contains_rect(c.rect),
                    "узел {i}, кадр {frame}: чип {:?} вне квадрата",
                    c.rect
                );
            }
            if frame == 8 {
                // Ступенька: первый чип уже больше последнего.
                assert_eq!(chips.len(), 3, "узел {i}: чипы вылетают с первых кадров");
                assert!(
                    chips[0].rect.width() > chips[2].rect.width() + 0.5,
                    "узел {i}: нет ступеньки {chips:?}"
                );
            }
            widths.push(chips.iter().map(|c| c.rect.width()).fold(0.0, f32::max));
            let ev = if frame == 0 {
                vec![Event::PointerMoved(AWAY)]
            } else {
                vec![]
            };
            out = rig.frame(ev, &mut f);
        }
        let chips = chip_rects(&out);
        assert_eq!(chips.len(), 3, "узел {i}");
        for c in &chips {
            assert!((c.rect.width() - 78.0).abs() < 0.01 && (c.rect.height() - 26.0).abs() < 0.01);
            assert!(square().contains_rect(c.rect));
        }
        assert!(
            widths[0] < 70.0,
            "узел {i}: чипы не анимировались: {widths:?}"
        );
        assert_eq!(
            out.repaint_delay(),
            Duration::MAX,
            "узел {i}: анимация не кончилась"
        );
    }
}

#[test]
fn labels_auto_show_hover_selected_match_only() {
    let names = ["Альфа", "Бета", "Гамма", "Дельта"];
    let make = || {
        let mut r = Radial::new();
        for (i, n) in names.iter().enumerate() {
            r.push(Node::new(*n, i as u32));
        }
        r
    };
    let rig = rig();
    let state = RefCell::new(RadialState::default());
    let cfg = RefCell::new(Cfg::default());
    let mut f = |ui: &mut Ui| {
        let _ = show(ui, &cfg.borrow(), &make(), &mut state.borrow_mut());
    };
    let out = rig.frame(vec![], &mut f);
    assert!(labels(&out, &names).is_empty(), "в покое подписей нет");

    let out = rig.frame(vec![Event::PointerMoved(node(1, 4))], &mut f);
    assert_eq!(labels(&out, &names), set(&["Бета"]), "наведённый");

    let _ = rig.frame(ev::click(node(2, 4), M), &mut f);
    let out = rig.frame(vec![Event::PointerMoved(AWAY)], &mut f);
    assert_eq!(labels(&out, &names), set(&["Гамма"]), "выбранный");

    cfg.borrow_mut().filter = "аль".to_owned();
    let out = rig.frame(vec![], &mut f);
    assert_eq!(
        labels(&out, &names),
        set(&["Альфа", "Гамма"]),
        "совпавший + выбранный"
    );

    cfg.borrow_mut().filter.clear();
    cfg.borrow_mut().labels = Labels::Always;
    let out = rig.frame(vec![], &mut f);
    assert_eq!(labels(&out, &names), set(&names), "Always");

    cfg.borrow_mut().labels = Labels::None;
    let out = rig.frame(vec![Event::PointerMoved(node(0, 4))], &mut f);
    assert!(
        labels(&out, &names).is_empty(),
        "None: даже наведённый без подписи"
    );
}

#[test]
fn status_line_always_shows_title_and_live_text() {
    let make = || {
        Radial::new()
            .node(Node::toggle("Свет", true))
            .node(Node::gauge("Заряд", 0.5))
            .node(Node::new("Карта", 1).hint("Открыть карту"))
            .node(Node::stepper("Порог", 0.25, 0.0..=1.0, 0.05))
    };
    let rig = rig();
    let state = RefCell::new(RadialState::default());
    let cfg = RefCell::new(Cfg::default());
    let mut f = |ui: &mut Ui| {
        let _ = show(ui, &cfg.borrow(), &make(), &mut state.borrow_mut());
    };
    let status = |out: &FrameOutput| -> Vec<String> {
        let mut v: Vec<_> = out
            .text_hits()
            .into_iter()
            .filter(|t| t.pos.y >= STATUS_Y)
            .collect();
        v.sort_by(|a, b| a.pos.y.total_cmp(&b.pos.y));
        v.into_iter().map(|t| t.text).collect()
    };
    let out = rig.frame(vec![], &mut f);
    assert_eq!(status(&out), ["Выберите пункт", "наведите или нажмите"]);

    for (i, want) in [
        (0, ["Свет", "Вкл"]),
        (1, ["Заряд", "50 %"]),
        (2, ["Карта", "Открыть карту"]),
        (3, ["Порог", "0.25"]),
    ] {
        let out = rig.frame(vec![Event::PointerMoved(node(i, 4))], &mut f);
        assert_eq!(status(&out), want, "узел {i}");
    }

    cfg.borrow_mut().filter = "нет такого".to_owned();
    let out = rig.frame(vec![Event::PointerMoved(AWAY)], &mut f);
    assert_eq!(status(&out), ["Выберите пункт", "Ничего не найдено"]);
}

/// Чипы нижнего узла закрыли бы строку состояния — она уходит наверх
/// квадрата; чипы верхнего узла её не трогают (скриншот демо, Task 15).
#[test]
fn status_moves_to_top_when_bottom_chips_cover_it() {
    // 4 узла: 0 — верх, 2 — низ; у обоих по три ребёнка.
    let make = || {
        let kids = |n: Node<'static, u32>| {
            n.child(Child::new("Раз", 10))
                .child(Child::new("Два", 11))
                .child(Child::new("Три", 12))
        };
        Radial::new()
            .node(kids(Node::new("Верх", 0).id("top")))
            .node(Node::new("Право", 1))
            .node(kids(Node::new("Низ", 2).id("bottom")))
            .node(Node::new("Лево", 3))
    };
    let rig = rig();
    let state = RefCell::new(RadialState::default());
    let cfg = Cfg {
        animate: false,
        ..Cfg::default()
    };
    let mut f = |ui: &mut Ui| {
        let _ = show(ui, &cfg, &make(), &mut state.borrow_mut());
    };
    // Заголовок строки: без выбора — раскрытый узел (у него подписи нет).
    let title_y = |out: &FrameOutput| {
        out.text_hits()
            .into_iter()
            .find(|t| ["Выберите пункт", "Верх", "Низ"].contains(&t.text.as_str()))
            .map(|t| t.pos.y)
    };
    let out = rig.frame(vec![], &mut f);
    assert!(
        title_y(&out).is_some_and(|y| y >= STATUS_Y),
        "в покое — внизу"
    );

    state
        .borrow_mut()
        .set_open(Some(egui_radial::RadialId::new("top")));
    let out = rig.frame(vec![Event::PointerMoved(AWAY)], &mut f);
    assert!(
        title_y(&out).is_some_and(|y| y >= STATUS_Y),
        "чипы сверху — внизу"
    );

    state
        .borrow_mut()
        .set_open(Some(egui_radial::RadialId::new("bottom")));
    let out = rig.frame(vec![Event::PointerMoved(AWAY)], &mut f);
    let y = title_y(&out).expect("строка состояния есть");
    assert!(
        y < square().top() + 40.0,
        "чипы снизу — строка наверху: y = {y}"
    );
}

#[test]
fn collapsed_draws_only_hub_and_keeps_square() {
    let rig = rig();
    let state = RefCell::new(collapsed_state());
    let used = RefCell::new((Rect::NOTHING, 0.0_f32));
    let mut f = |ui: &mut Ui| {
        let top = ui.cursor().top();
        let out = Orbit::new("c")
            .style(style())
            .size(Size::Fixed(480.0))
            .show(ui, &actions(4), &mut state.borrow_mut());
        *used.borrow_mut() = (out.used_rect, ui.cursor().top() - top);
    };
    let check = |out: &FrameOutput, what: &str| {
        let (rect, advance) = *used.borrow();
        assert_eq!(rect.size(), Vec2::splat(480.0), "{what}: квадрат тот же");
        assert!(
            advance >= 480.0,
            "{what}: место в потоке выделено ({advance})"
        );
        let cs = circles(out);
        assert_eq!(cs.len(), 1, "{what}: только хаб: {cs:?}");
        assert!((cs[0].radius - HUB_R).abs() < 0.01 && cs[0].center == rect.center());
        assert!(
            out.texts().is_empty(),
            "{what}: ни подписей, ни строки состояния"
        );
        assert!(chip_rects(out).is_empty());
    };
    let out = rig.settle(2, &mut f);
    check(&out, "свёрнута с начала");

    // Развернуть и свернуть хабом: после анимации — снова только хаб.
    let hub = used.borrow().0.center();
    let _ = rig.frame(ev::click(hub, M), &mut f);
    let out = rig.settle(90, &mut f);
    assert_eq!(node_circles_at(&out, hub).len(), 4, "развёрнута");
    let _ = rig.frame(ev::click(hub, M), &mut f);
    assert!(state.borrow().collapsed);
    let out = rig.settle(90, &mut f);
    let out2 = rig.frame(vec![Event::PointerMoved(AWAY)], &mut f);
    check(&out2, "свёрнута хабом");
    let _ = out;
}

#[test]
fn hub_shows_status_when_collapsed() {
    let rig = rig();
    let state = RefCell::new(collapsed_state());
    let cfg = Cfg {
        hub: Hub::new()
            .glyph(Glyph::new("Ж"))
            .badge(Badge::count(3))
            .progress(0.5),
        ..Cfg::default()
    };
    let mut f = |ui: &mut Ui| {
        let _ = show(ui, &cfg, &actions(4), &mut state.borrow_mut());
    };
    let segments = |out: &FrameOutput| {
        out.flat()
            .into_iter()
            .filter(|s| matches!(s, Shape::LineSegment { .. }))
            .count()
    };
    let out = rig.settle(2, &mut f);
    let texts = out.texts();
    assert!(texts.contains(&"Ж".to_owned()), "значок-статус: {texts:?}");
    assert!(texts.contains(&"3".to_owned()), "бейдж хаба: {texts:?}");
    // Дуга — меш (B4): все вершины у оси 30 − 1,75 − 1 (контур и фокус 1 px
    // у края отдельно от кольца, B1) в полосе штриха с растушёвкой.
    let arc = out
        .flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::Mesh(m) => Some(m),
            _ => None,
        })
        .find(|m| {
            !m.vertices.is_empty()
                && m.vertices
                    .iter()
                    .all(|v| ((v.pos - C).length() - 27.25).abs() < 1.6)
        })
        .expect("кольцо прогресса хаба");
    // Половина круга: от верха по часовой до низа (правая половина).
    let ang = |q: Pos2| {
        let d = q - C;
        (d.y.atan2(d.x).to_degrees() + 90.0).rem_euclid(360.0)
    };
    // Сплошные вершины (растушёвка конца уходит за ось на доли градуса).
    let angs: Vec<f32> = arc
        .vertices
        .iter()
        .filter(|v| v.color.a() == 255)
        .map(|v| ang(v.pos))
        .map(|a| if a > 359.0 { a - 360.0 } else { a })
        .collect();
    let (lo, hi) = angs
        .iter()
        .fold((f32::MAX, f32::MIN), |(l, h), &a| (l.min(a), h.max(a)));
    assert!(lo.abs() < 0.1 && (hi - 180.0).abs() < 0.1, "{lo}..{hi}");
    assert!(
        arc.vertices
            .iter()
            .filter(|v| v.color.a() == 255)
            .all(|v| v.pos.x >= C.x - 1.0)
    );
    assert_eq!(segments(&out), 0, "свёрнутая со значком — без плюса");

    // Развёрнута: плюс (×) вместо значка; бейдж и прогресс остаются.
    state.borrow_mut().collapsed = false;
    let out = rig.settle(90, &mut f);
    let texts = out.texts();
    assert!(!texts.contains(&"Ж".to_owned()), "{texts:?}");
    assert!(texts.contains(&"3".to_owned()));
    assert_eq!(segments(&out), 2, "плюс, повёрнутый в ×");
}

#[test]
fn comet_goes_shortest_way_and_accumulates() {
    const N: usize = 8;
    let rig = rig();
    let state = RefCell::new(RadialState::default());
    let cfg = Cfg {
        labels: Labels::None,
        ..Cfg::default()
    };
    let accent = style().accent;
    let mut f = |ui: &mut Ui| {
        let _ = show(ui, &cfg, &actions(N), &mut state.borrow_mut());
    };
    let comet = |out: &FrameOutput| -> f32 {
        let c = circles(out)
            .into_iter()
            .find(|c| c.fill == accent && (c.radius - 5.0).abs() < 0.01)
            .expect("комета");
        assert!(((c.center - C).length() - RING).abs() < 0.05);
        angle_of(c.center)
    };
    let node_angle = |i: usize| (270.0 + 45.0 * i as f32).rem_euclid(360.0);

    let _ = rig.frame(vec![], &mut f);
    let _ = rig.frame(ev::click(node(7, N), M), &mut f);
    let out = rig.settle(80, &mut f);
    assert!((comet(&out) - node_angle(7)).abs() < 0.05);

    // 225° → 315°: кратчайшая дорога через верх (270°), не через низ.
    let mut out = rig.frame(ev::click(node(1, N), M), &mut f);
    let mut prev = comet(&out);
    for _ in 0..80 {
        let a = comet(&out);
        assert!(
            (224.9..=315.1).contains(&a),
            "комета ушла длинной дорогой: {a}"
        );
        assert!(a >= prev - 0.01, "немонотонно: {prev} → {a}");
        prev = a;
        out = rig.frame(vec![], &mut f);
    }
    assert!((comet(&out) - node_angle(1)).abs() < 0.05);

    // Полный оборот по часовой шагами по 90°: накопление без скачков через 0/360.
    let mut total = 0.0;
    for i in [3, 5, 7, 1] {
        let mut out = rig.frame(ev::click(node(i, N), M), &mut f);
        let mut prev = comet(&out);
        for _ in 0..80 {
            out = rig.frame(vec![], &mut f);
            let a = comet(&out);
            let d = (a - prev + 540.0).rem_euclid(360.0) - 180.0;
            assert!(d >= -0.01, "шаг против часовой: {prev} → {a}");
            total += d;
            prev = a;
        }
        assert!((comet(&out) - node_angle(i)).abs() < 0.05, "узел {i}");
        assert_eq!(
            out.repaint_delay(),
            Duration::MAX,
            "комета стоит — кадров нет"
        );
    }
    // Первый кадр каждого шага уже чуть сдвинут: оборот ≈ 360 минус четыре первых шага.
    assert!(total > 300.0 && total <= 360.05, "оборот: {total}");
}

#[test]
fn fill_opacity_scales_background_only() {
    let render = |opacity: f32| {
        let rig = rig();
        let mut st = style();
        st.fill_opacity = opacity;
        let cfg = Cfg {
            style: st,
            labels: Labels::Always,
            animate: false,
            hub: Hub::new().badge(Badge::count(7)),
            backdrop: true,
            ..Cfg::default()
        };
        let mut state = RadialState::default();
        rig.settle(2, |ui| {
            let r = Radial::new()
                .node(
                    Node::new("Один", 1)
                        .badge(Badge::count(2))
                        .glyph(Glyph::new("A")),
                )
                .node(Node::new("Два", 2))
                .node(Node::new("Три", 3));
            let _ = show(ui, &cfg, &r, &mut state);
        })
    };
    let full = render(1.0);
    let half = render(0.5);
    let st = style();

    let fills =
        |out: &FrameOutput| -> Vec<Color32> { node_circles(out).iter().map(|c| c.fill).collect() };
    assert_eq!(fills(&full), vec![st.node_bg; 3]);
    assert_eq!(fills(&half), vec![st.node_bg.gamma_multiply(0.5); 3]);

    let hub = |out: &FrameOutput| {
        circles(out)
            .into_iter()
            .find(|c| (c.radius - HUB_R).abs() < 0.01 && c.center == C)
            .expect("хаб")
            .fill
    };
    assert_eq!(hub(&full), st.node_bg);
    assert_eq!(hub(&half), st.node_bg.gamma_multiply(0.5));

    // Подложка площади: самый большой залитый круг в центре.
    let backdrop = |out: &FrameOutput| {
        circles(out)
            .into_iter()
            .filter(|c| c.center == C && c.fill.a() > 0)
            .max_by(|a, b| a.radius.total_cmp(&b.radius))
            .expect("подложка")
            .fill
    };
    assert_eq!(backdrop(&full), st.bg);
    assert_eq!(backdrop(&half), st.bg.gamma_multiply(0.5));
    // Диск подложки — вписанный круг квадрата: подписи (`Always`) и строка
    // состояния лежат на нём.
    let disc = circles(&full)
        .into_iter()
        .filter(|c| c.center == C && c.fill.a() > 0)
        .map(|c| c.radius)
        .fold(0.0_f32, f32::max);
    assert!((disc - 239.0).abs() < 0.5, "радиус подложки {disc}");
    for t in full.text_hits() {
        assert!(
            (t.pos - C).length() < disc,
            "текст «{}» вне подложки",
            t.text
        );
    }

    // Значки, текст, контуры и бейджи не меняются.
    let texts = |out: &FrameOutput| -> Vec<(String, Color32)> {
        let mut v: Vec<_> = out
            .text_hits()
            .into_iter()
            .map(|t| (t.text, t.color))
            .collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    };
    assert_eq!(texts(&full), texts(&half));
    assert!(!texts(&full).is_empty());
    let strokes = |out: &FrameOutput| -> Vec<Color32> {
        node_circles(out).iter().map(|c| c.stroke.color).collect()
    };
    assert_eq!(strokes(&full), strokes(&half));
    let badges = |out: &FrameOutput| -> Vec<Color32> {
        out.rects()
            .into_iter()
            .filter(|r| r.rect.height() <= 16.5)
            .map(|r| r.fill)
            .collect()
    };
    assert_eq!(badges(&full), vec![st.warn; 2]);
    assert_eq!(badges(&half), vec![st.warn; 2]);
}

#[test]
fn two_orbits_two_sessions_independent_state() {
    let rig = Rig::new([1000.0, 500.0]).warmed_up();
    let (ca, cb) = (pos2(250.0, 250.0), pos2(750.0, 250.0));
    let a = RefCell::new(RadialState::default());
    let b = RefCell::new(RadialState::default());
    let mut f = |ui: &mut Ui| {
        let r = actions(4);
        for (session, c, state) in [(1, ca, &a), (2, cb, &b)] {
            let _ = Orbit::new(("tab", session))
                .style(style())
                .size(Size::Fixed(480.0))
                .show_in(
                    ui,
                    Rect::from_center_size(c, Vec2::splat(480.0)),
                    &r,
                    &mut state.borrow_mut(),
                );
        }
    };
    let _ = rig.frame(vec![], &mut f);
    let _ = rig.frame(ev::click(node_at(ca, 0, 4), M), &mut f);
    assert_eq!(a.borrow().selected_id().map(|_| ()), Some(()), "A выбрал");
    assert_eq!(b.borrow().selected, None, "B не тронут");

    // Свернуть B: пока B анимируется, A стоит на месте целиком.
    let _ = rig.frame(ev::click(cb, M), &mut f);
    assert!(b.borrow().collapsed && !a.borrow().collapsed);
    let mut saw_b_moving = false;
    let mut out = rig.frame(vec![Event::PointerMoved(pos2(500.0, 490.0))], &mut f);
    for _ in 0..90 {
        assert_eq!(
            node_circles_at(&out, ca).len(),
            4,
            "A не анимируется вместе с B"
        );
        saw_b_moving |= circles(&out)
            .iter()
            .any(|c| c.center.x > 500.0 && c.radius < NODE_R - 0.5 && c.radius > 1.0);
        out = rig.frame(vec![], &mut f);
    }
    assert!(saw_b_moving, "B сворачивался анимацией");
    assert_eq!(node_circles_at(&out, cb).len(), 0, "B свёрнута");
    assert!(
        circles(&out).iter().filter(|c| c.center.x > 500.0).count() == 1,
        "у B только хаб"
    );
    assert_eq!(out.repaint_delay(), Duration::MAX);
}

#[test]
fn idle_after_expand_animation_finishes() {
    let rig = rig();
    let state = RefCell::new(collapsed_state());
    let cfg = Cfg::default();
    let r = || {
        Radial::new()
            .node(Node::container("Режим").child(Child::new("Атака", 9)))
            .node(Node::new("Два", 2).badge(Badge::count(1)).progress(0.3))
            .node(Node::new("Три", 3))
    };
    let mut f = |ui: &mut Ui| {
        let _ = show(ui, &cfg, &r(), &mut state.borrow_mut());
    };
    let out = rig.settle(2, &mut f);
    assert_eq!(out.repaint_delay(), Duration::MAX, "свёрнутая в покое");

    let out = rig.frame(ev::click(C, M), &mut f);
    assert_eq!(out.repaint_delay(), Duration::ZERO, "раскрытие началось");
    let mut busy = 0;
    loop {
        let out = rig.frame(vec![], &mut f);
        if out.repaint_delay() == Duration::MAX {
            break;
        }
        busy += 1;
        assert!(busy < 200, "анимация раскрытия не кончается");
    }
    assert!(busy > 10, "анимации не было: {busy} кадров");
    for _ in 0..3 {
        assert_eq!(rig.frame(vec![], &mut f).repaint_delay(), Duration::MAX);
    }
}

#[test]
fn animate_false_draws_final_state_in_one_frame() {
    let mut zero = style();
    zero.anim_secs = 0.0;
    for (what, cfg) in [
        (
            "animate(false)",
            Cfg {
                animate: false,
                ..Cfg::default()
            },
        ),
        (
            "anim_secs = 0",
            Cfg {
                style: zero.clone(),
                ..Cfg::default()
            },
        ),
    ] {
        let rig = rig();
        let state = RefCell::new(collapsed_state());
        let r = || {
            let mut r = Radial::new().node(
                Node::container("Режим")
                    .child(Child::new("Атака", 9))
                    .child(Child::new("Защита", 8)),
            );
            for i in 1..4 {
                r.push(Node::new(format!("Пункт {i}"), i));
            }
            r
        };
        let mut f = |ui: &mut Ui| {
            let _ = show(ui, &cfg, &r(), &mut state.borrow_mut());
        };
        let _ = rig.settle(2, &mut f);
        let out = rig.frame(ev::click(C, M), &mut f);
        let nodes = node_circles(&out);
        assert_eq!(nodes.len(), 4, "{what}: все узлы на местах в кадре клика");
        for i in 0..4 {
            assert!(
                nodes
                    .iter()
                    .any(|c| (c.center - node(i, 4)).length() < 0.01),
                "{what}: {i}"
            );
        }
        // Кадр после запроса egui перерисовывает сам (`outstanding`), дальше — простой.
        let out = rig.settle(2, &mut f);
        assert_eq!(
            out.repaint_delay(),
            Duration::MAX,
            "{what}: кадров больше не просит"
        );

        let out = rig.frame(ev::click(node(0, 4), M), &mut f);
        let chips = chip_rects(&out);
        assert_eq!(chips.len(), 2, "{what}: чипы в кадре клика");
        for c in &chips {
            assert!(
                (c.rect.width() - 78.0).abs() < 0.01,
                "{what}: чип полного размера"
            );
        }
        let _ = rig.frame(vec![Event::PointerMoved(AWAY)], &mut f);
        let out = rig.settle(2, &mut f);
        assert_eq!(out.repaint_delay(), Duration::MAX, "{what}");
    }
}

/// Наведение — только цвет внутри формы: радиус тот же, фон и значок светлее.
/// Подложки по умолчанию нет.
#[test]
fn hover_changes_colour_only_and_no_backdrop_by_default() {
    let rig = rig();
    let st = style();
    let cfg = Cfg {
        labels: Labels::None,
        ..Cfg::default()
    };
    let mut state = RadialState::default();
    let mut f = |ui: &mut Ui| {
        let _ = show(ui, &cfg, &actions(4), &mut state);
    };
    let calm = rig.frame(vec![], &mut f);
    let hot = rig.frame(vec![Event::PointerMoved(node(0, 4))], &mut f);
    let at = |out: &FrameOutput| {
        node_circles(out)
            .into_iter()
            .find(|c| (c.center - node(0, 4)).length() < 0.01)
            .expect("узел 0")
    };
    let (a, b) = (at(&calm), at(&hot));
    assert_eq!(a.radius, b.radius, "форма не растёт");
    assert!(
        // Штрих круга в epaint 0.37 — снаружи радиуса, и полпикселя
        // растушёвки: внешний край — ровно край формы.
        (b.radius + b.stroke.width + 0.5 - 25.0).abs() < 1e-4,
        "контур внутри"
    );
    assert_eq!((a.fill, b.fill), (st.node_bg, st.node_bg_hover));
    let fg = |out: &FrameOutput| out.find_text("П").expect("значок").color;
    assert_eq!((fg(&calm), fg(&hot)), (st.fg, st.fg_hover));
    let biggest = circles(&calm)
        .into_iter()
        .filter(|c| c.center == C && c.fill.a() > 0)
        .map(|c| c.radius)
        .fold(0.0, f32::max);
    assert!(biggest <= HUB_R + 0.01, "подложки нет: {biggest}");
}

/// Пока нажатие держится на узле 0, сосед под указателем не подсвечивается.
#[test]
fn held_press_does_not_highlight_other_nodes() {
    let rig = rig();
    let st = style();
    let cfg = Cfg::default();
    let mut state = RadialState::default();
    let mut f = |ui: &mut Ui| {
        let _ = show(ui, &cfg, &actions(4), &mut state);
    };
    let _ = rig.frame(vec![], &mut f);
    let _ = rig.frame(ev::press(node(0, 4), M), &mut f);
    let out = rig.frame(vec![Event::PointerMoved(node(1, 4))], &mut f);
    let n1 = node_circles(&out)
        .into_iter()
        .find(|c| (c.center - node(1, 4)).length() < 0.01)
        .expect("узел 1");
    assert_eq!(
        n1.fill, st.node_bg,
        "сосед во время чужой тяги не подсвечен"
    );
    let out = rig.frame(ev::release(node(1, 4), M), &mut f);
    let _ = out;
    let out = rig.frame(
        vec![Event::PointerMoved(node(1, 4) + vec2(1.0, 0.0))],
        &mut f,
    );
    let n1 = node_circles(&out)
        .into_iter()
        .find(|c| (c.center - node(1, 4)).length() < 0.01)
        .expect("узел 1");
    assert_eq!(
        n1.fill, st.node_bg_hover,
        "после отпускания — снова наведение"
    );
}

/// Выключенный родительский `Ui`: панель приглушена и команд не исполняет.
#[test]
fn disabled_parent_ui_dims_and_ignores_clicks() {
    let rig = rig();
    let st = style();
    let state = RefCell::new(RadialState::default());
    let events = RefCell::new(Vec::new());
    let mut f = |ui: &mut Ui| {
        ui.add_enabled_ui(false, |ui| {
            let out = show(ui, &Cfg::default(), &actions(4), &mut state.borrow_mut());
            events.borrow_mut().extend(out.events);
        });
    };
    let _ = rig.frame(vec![], &mut f);
    let out = rig.frame(ev::click(node(0, 4), M), &mut f);
    assert!(events.borrow().is_empty(), "{:?}", events.borrow());
    assert_eq!(state.borrow().selected, None);
    let _ = rig.frame(ev::click(C, M), &mut f);
    assert!(!state.borrow().collapsed, "хаб тоже не нажимается");
    let fills: Vec<_> = node_circles(&out).iter().map(|c| c.fill).collect();
    assert!(!fills.is_empty());
    for fill in fills {
        assert_ne!(fill, st.node_bg, "приглушено");
    }
}

// ---------------------------------------------------------------------------
// Ревью T17: чипы, строка состояния при фильтре, враждебные шрифты глифов

/// Узел с детьми всех видов данных: индикатор, бейдж с прогрессом, значок.
fn rich_box() -> Radial<'static, u32> {
    Radial::new()
        .node(
            Node::container("Ящик")
                .id("box")
                .child(Child::gauge("Заряд", 0.42).id("g"))
                .child(
                    Child::new("Почта", 7)
                        .id("mail")
                        .badge(Badge::count(5))
                        .progress(0.5),
                )
                .child(Child::new("Звезда", 8).id("star").glyph(Glyph::new("★"))),
        )
        .node(Node::new("Карта", 1))
        .node(Node::new("Склад", 2))
}

#[test]
fn chips_draw_child_gauge_value_badge_progress_and_glyph() {
    let rig = rig();
    let mut state = RadialState::default();
    state.set_open(Some(RadialId::new("box")));
    let st = style();
    let out = rig.settle(90, |ui| {
        let _ = show(ui, &Cfg::default(), &rich_box(), &mut state);
    });
    let texts = out.texts();
    assert!(
        texts.contains(&"42 %".to_owned()),
        "значение индикатора: {texts:?}"
    );
    assert!(texts.contains(&"5".to_owned()), "бейдж ребёнка: {texts:?}");
    assert!(texts.contains(&"★".to_owned()), "значок ребёнка: {texts:?}");
    assert!(texts.contains(&"Почта".to_owned()), "{texts:?}");
    // Полосы доли по нижнему краю (индикатор и прогресс) — цветом акцента,
    // внутри своих пилюль.
    // Пилюли чипов (бейдж — тоже скруглённый прямоугольник, но узкий).
    let chips: Vec<_> = chip_rects(&out)
        .into_iter()
        .filter(|c| c.rect.width() > 40.0)
        .collect();
    assert_eq!(chips.len(), 3, "{chips:?}");
    let bars: Vec<_> = out
        .flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::LineSegment { points, stroke } if stroke.color == st.accent => Some(points),
            _ => None,
        })
        .collect();
    assert_eq!(bars.len(), 2, "две полосы: {bars:?}");
    for [a, b] in &bars {
        assert!(
            chips
                .iter()
                .any(|c| c.rect.contains(*a) && c.rect.contains(*b)),
            "полоса внутри чипа: {a:?}–{b:?}"
        );
    }
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "живые значения не будят"
    );
}

#[test]
fn status_with_filter_prefers_first_match_over_selected_on_other_page() {
    let names = ["Альфа", "Бета", "Гамма", "Дельта", "Эпсилон", "Цель"];
    let make = || {
        let mut r = Radial::new();
        for (i, n) in names.iter().enumerate() {
            r.push(Node::new(*n, i as u32));
        }
        r
    };
    let rig = rig();
    let state = RefCell::new(RadialState::default());
    let filter = RefCell::new(String::new());
    let mut f = |ui: &mut Ui| {
        let q = filter.borrow().clone();
        let _ = Orbit::new("orbit")
            .style(style())
            .size(Size::Fixed(480.0))
            .capacity(3)
            .filter(&q)
            .show_in(ui, square(), &make(), &mut state.borrow_mut());
    };
    let status = |out: &FrameOutput| -> Vec<String> {
        let mut v: Vec<_> = out
            .text_hits()
            .into_iter()
            .filter(|t| t.pos.y >= STATUS_Y)
            .collect();
        v.sort_by(|a, b| a.pos.y.total_cmp(&b.pos.y));
        v.into_iter().map(|t| t.text).collect()
    };
    let _ = rig.frame(vec![], &mut f);
    let _ = rig.frame(ev::click(node(0, 3), M), &mut f);
    let out = rig.frame(vec![Event::PointerMoved(AWAY)], &mut f);
    assert_eq!(status(&out).first().map(String::as_str), Some("Альфа"));

    // Фильтр нашёл «Цель» на последней странице: строка — о ней, а не о
    // выбранной «Альфе» со страницы 0.
    *filter.borrow_mut() = "цел".to_owned();
    let _ = rig.frame(vec![], &mut f);
    let out = rig.frame(vec![], &mut f);
    assert_eq!(state.borrow().page, 2, "автопереход к совпадению");
    assert_eq!(status(&out).first().map(String::as_str), Some("Цель"));

    // Фильтр совпал и с выбранной на текущей странице — она главнее.
    *filter.borrow_mut() = "а".to_owned();
    state.borrow_mut().set_page(0);
    let _ = rig.frame(vec![], &mut f);
    let out = rig.frame(vec![], &mut f);
    assert_eq!(status(&out).first().map(String::as_str), Some("Альфа"));
}

/// Чипы закрываются нажатием вне панели — `show_in` и `show_hud`; нажатие
/// по чипу их не закрывает; выключатель `close_chips_on_click_outside`.
#[test]
fn chips_close_on_click_outside_inline_and_hud() {
    for hud in [false, true] {
        for on in [true, false] {
            let rig = rig();
            let state = RefCell::new(RadialState::default());
            let mut f = |ui: &mut Ui| {
                let o = Orbit::new("orbit")
                    .style(style())
                    .size(Size::Fixed(480.0))
                    .close_chips_on_click_outside(on);
                if hud {
                    let ctx = ui.ctx().clone();
                    let _ = o.anchor(C).show_hud(
                        &ctx,
                        Id::unique("chips-hud"),
                        &rich_box(),
                        &mut state.borrow_mut(),
                    );
                } else {
                    let _ = o.show_in(ui, square(), &rich_box(), &mut state.borrow_mut());
                }
            };
            let what = format!("hud={hud} on={on}");
            let _ = rig.frame(vec![], &mut f);
            let _ = rig.frame(ev::click(node(0, 3), M), &mut f);
            let out = rig.settle(60, &mut f);
            assert!(state.borrow().open.is_some(), "{what}: чипы открыты");
            // Нажатие по чипу-индикатору (поглощается без действия).
            let gauge = chip_rects(&out)
                .into_iter()
                .find(|c| {
                    out.text_hits()
                        .iter()
                        .any(|t| t.text == "42 %" && c.rect.contains(t.pos + vec2(1.0, 1.0)))
                })
                .expect("чип индикатора");
            let _ = rig.frame(vec![Event::PointerMoved(gauge.rect.center())], &mut f);
            let _ = rig.frame(ev::click(gauge.rect.center(), M), &mut f);
            assert!(state.borrow().open.is_some(), "{what}: чип не закрывает");
            // Нажатие вне панели.
            let _ = rig.frame(vec![Event::PointerMoved(AWAY)], &mut f);
            let _ = rig.frame(ev::click(AWAY, M), &mut f);
            assert_eq!(state.borrow().open.is_none(), on, "{what}: нажатие вне");
            let out = rig.settle(60, &mut f);
            assert_eq!(out.repaint_delay(), Duration::MAX, "{what}: простой");
        }
    }
}

#[test]
fn hostile_glyph_font_sizes_do_not_panic() {
    let rig = rig();
    let mut state = RadialState::default();
    for v in [0.0, -5.0, f32::INFINITY, f32::NEG_INFINITY, f32::NAN, 1e30] {
        let _ = rig.settle(3, |ui| {
            let r =
                Radial::new()
                    .node(Node::new("А", 1).glyph(Glyph::new("X").font(FontId::proportional(v))))
                    .node(Node::container("Б").child(
                        Child::new("В", 2).glyph(Glyph::new("Y").font(FontId::monospace(v))),
                    ));
            let _ = show(ui, &Cfg::default(), &r, &mut state);
        });
    }
}

/// Касание (NEXT.md, п. 2): тап по узлу орбиты — нажатие и конец касания
/// (отпускание + `PointerGone`) в разных кадрах и в одном — выбирает узел,
/// как щелчок мыши.
#[test]
fn touch_tap_selects_node_like_click() {
    for same_frame in [false, true] {
        let rig = rig();
        let state = RefCell::new(RadialState::default());
        let cfg = Cfg::default();
        let got = RefCell::new(Vec::new());
        let mut f = |ui: &mut Ui| {
            let out = show(ui, &cfg, &actions(4), &mut state.borrow_mut());
            got.borrow_mut().extend(out.events);
        };
        rig.settle(2, &mut f);
        let p = node(2, 4);
        rig.frame(vec![Event::PointerMoved(p)], &mut f);
        got.borrow_mut().clear();
        if same_frame {
            rig.frame(ev::tap(p, M), &mut f);
        } else {
            rig.frame(ev::touch_start(p, M), &mut f);
            rig.frame(ev::touch_end(p, M), &mut f);
        }
        rig.frame(vec![], &mut f);
        let evs = got.borrow();
        assert!(
            evs.iter()
                .any(|e| matches!(e, egui_radial::RadialEvent::Action(2))),
            "same_frame={same_frame}: {evs:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Панель вне видимой области (аудит A3)

/// Панель с детьми у узла 0 (чипы раскрываются).
fn with_kids() -> Radial<'static, u32> {
    let mut r = Radial::new();
    r.push(
        Node::new("Пункт 0", 0)
            .id("p0")
            .child(Child::new("Дитя А", 10))
            .child(Child::new("Дитя Б", 11)),
    );
    for i in 1..6 {
        r.push(Node::new(format!("Пункт {i}"), i).progress(0.1 * i as f32));
    }
    r
}

/// Кадр прокрутки: панель `show` ниже 1200 pt пустого места; `off` —
/// смещение прокрутки (0 — панель за краем, 1200 — видна).
fn scrolled(
    rig: &Rig,
    off: f32,
    events: Vec<Event>,
    radial: &Radial<'_, u32>,
    state: &mut RadialState,
) -> (FrameOutput, RadialOutput<u32>) {
    let mut out = None;
    let frame = rig.frame(events, |ui| {
        egui::ScrollArea::vertical()
            .vertical_scroll_offset(off)
            .show(ui, |ui| {
                ui.add_space(1200.0);
                out = Some(
                    Orbit::new("far")
                        .size(Size::Fixed(480.0))
                        .show(ui, radial, state),
                );
                ui.add_space(600.0);
            });
    });
    (frame, out.expect("панель показана"))
}

/// Кадр просила сама панель (а не `ScrollArea` с заданным смещением — та
/// просит кадр каждый проход).
fn panel_asked_repaint(rig: &Rig) -> bool {
    rig.ctx()
        .repaint_causes()
        .iter()
        .any(|c| c.file.contains("egui-radial"))
}

/// Видимые фигуры (не `Noop`, не прозрачные — у прозрачных egui
/// `visual_bounding_rect` пуст), целиком вне своей обрезки.
fn shapes_outside_clip(out: &FrameOutput) -> usize {
    out.flat_clipped()
        .iter()
        .filter(|(clip, s)| {
            let b = s.visual_bounding_rect();
            !matches!(s, Shape::Noop) && b.is_positive() && !clip.intersects(b)
        })
        .count()
}

/// Панель за краем прокрутки ничего не рисует (раньше — все фигуры кадра,
/// обрезанные тесселятором), а виджеты и вывод — как у видимой.
#[test]
fn scrolled_out_panel_paints_nothing_but_keeps_widgets() {
    let a11y = Rig::new([600.0, 600.0]).warmed_up().with_accesskit();
    let radial = with_kids();
    let mut st = RadialState::default();
    let mut last = None;
    for _ in 0..5 {
        last = Some(scrolled(&a11y, 0.0, vec![], &radial, &mut st));
    }
    let (frame, out) = last.expect("кадр");
    assert_eq!(shapes_outside_clip(&frame), 0, "фигуры вне обрезки");
    assert!(
        frame.texts().iter().all(|t| !t.starts_with("Пункт")),
        "{:?}",
        frame.texts()
    );
    assert_eq!(out.class, egui_radial::Class::Full);
    // Дерево AccessKit — со всеми узлами панели.
    let update = frame.accesskit_update().expect("AccessKit");
    for i in 0..6 {
        let label = format!("Пункт {i}");
        assert!(
            update
                .nodes
                .iter()
                .any(|(_, n)| n.label() == Some(label.as_str())),
            "узел «{label}» в дереве"
        );
    }
    // Без AccessKit (регистрируется только хаб) — тоже ничего и простой.
    let plain = Rig::new([600.0, 600.0]).warmed_up();
    let mut st = RadialState::default();
    let mut last = None;
    for _ in 0..5 {
        last = Some(scrolled(&plain, 0.0, vec![], &radial, &mut st).0);
    }
    let frame = last.expect("кадр");
    assert_eq!(shapes_outside_clip(&frame), 0, "фигуры вне обрезки");
    assert!(
        !panel_asked_repaint(&plain),
        "простой: {:?}",
        plain.ctx().repaint_causes()
    );
}

/// Фокус с клавиатуры доходит до панели за краем: Tab ставит фокус на хаб,
/// стрелка ведёт по узлам, Enter раскрывает — как у видимой.
#[test]
fn scrolled_out_panel_takes_keyboard_focus() {
    let rig = rig();
    let radial = with_kids();
    let mut st = RadialState::default();
    for _ in 0..3 {
        let _ = scrolled(&rig, 0.0, vec![], &radial, &mut st);
    }
    let (_, out) = scrolled(&rig, 0.0, ev::key(egui::Key::Tab, M), &radial, &mut st);
    let (_, out2) = scrolled(&rig, 0.0, vec![], &radial, &mut st);
    assert!(out.focused || out2.focused, "фокус на панели за краем");
    let _ = scrolled(
        &rig,
        0.0,
        ev::key(egui::Key::ArrowRight, M),
        &radial,
        &mut st,
    );
    let _ = scrolled(&rig, 0.0, ev::key(egui::Key::Enter, M), &radial, &mut st);
    let _ = scrolled(&rig, 0.0, vec![], &radial, &mut st);
    assert!(
        st.open.is_some() || st.selected.is_some(),
        "клавиши исполнены: {st:?}"
    );
}

/// Изменения и анимации, прошедшие за краем, при возврате в видимую область
/// дают тот же кадр, что у панели, видимой всё время.
#[test]
fn scrolled_back_panel_matches_always_visible() {
    let radial = with_kids();
    let run = |hidden: bool| {
        let rig = rig();
        let mut st = RadialState::default();
        let off = if hidden { 0.0 } else { 1200.0 };
        for _ in 0..5 {
            let _ = scrolled(&rig, off, vec![], &radial, &mut st);
        }
        // Пока панель (возможно) за краем: раскрыть узел и выбрать, прогнать
        // анимацию раскрытия — кадры просит и скрытая панель.
        st.set_open(Some(RadialId::new("p0")));
        st.select(RadialId::new("p0"));
        let mut asked = false;
        for _ in 0..90 {
            let _ = scrolled(&rig, off, vec![], &radial, &mut st);
            asked |= panel_asked_repaint(&rig);
        }
        assert!(asked, "анимация раскрытия просит кадры (скрыта: {hidden})");
        // Обе — в видимой области.
        let mut last = None;
        for _ in 0..60 {
            last = Some(scrolled(&rig, 1200.0, vec![], &radial, &mut st).0);
        }
        let f = last.expect("кадр");
        assert!(!panel_asked_repaint(&rig), "покой (скрыта: {hidden})");
        (f.texts(), f.flat().len(), st)
    };
    let (texts_h, n_h, st_h) = run(true);
    let (texts_v, n_v, st_v) = run(false);
    assert_eq!(st_h, st_v);
    assert_eq!(texts_h, texts_v, "тексты после возврата");
    assert_eq!(n_h, n_v, "фигуры после возврата");
    assert!(texts_h.iter().any(|t| t == "Дитя А"), "{texts_h:?}");
}

/// Хаб орбиты растёт по `hub_size`, но не заходит на кольцо узлов: при
/// `hub_size` 400 круг хаба кончается за 10 pt до узлов (радиус
/// 124 − 25 − 10 = 89; бейдж хаба на диагонали не ложится на узел), нажатие
/// у внутреннего края узла — действие узла, у края хаба — свёртка; малый
/// `hub_size` — не меньше цели попадания 28. Умолчание (60) и средние
/// значения — как заданы.
#[test]
fn hub_size_grows_up_to_ring_and_never_covers_nodes() {
    for (hub_size, want_r) in [(60.0, 30.0), (120.0, 60.0), (400.0, 89.0), (1.0, 14.0)] {
        let rig = rig();
        let mut cfg = Cfg {
            animate: false,
            hub: Hub::new().badge(Badge::Count(7)).progress(0.5),
            ..Cfg::default()
        };
        cfg.style.hub_size = hub_size;
        let r = actions(8);
        let st = RefCell::new(RadialState::default());
        let ev = RefCell::new(Vec::new());
        let mut draw = |ui: &mut Ui| {
            let out = show(ui, &cfg, &r, &mut st.borrow_mut());
            ev.borrow_mut().extend(out.events);
        };
        let out = rig.settle(3, &mut draw);
        let hub = circles(&out)
            .into_iter()
            .any(|c| (c.center - C).length() < 0.01 && (c.radius - (want_r - 1.5)).abs() < 0.05);
        assert!(hub, "hub_size {hub_size}: круг хаба радиуса {want_r}");
        let mut click = |p: Pos2| {
            ev.borrow_mut().clear();
            rig.frame(vec![Event::PointerMoved(p)], &mut draw);
            rig.frame(ev::click(p, M), &mut draw);
            rig.frame(vec![], &mut draw);
            std::mem::take(&mut *ev.borrow_mut())
        };
        let inner = C + (node(1, 8) - C).normalized() * (RING - 23.0);
        let evs = click(inner);
        assert!(
            evs.contains(&egui_radial::RadialEvent::Action(1)),
            "hub_size {hub_size}: край узла — узел, {evs:?}"
        );
        let edge = C + vec2(0.0, want_r - 2.0);
        let evs = click(edge);
        assert!(
            evs.contains(&egui_radial::RadialEvent::Collapsed(true)),
            "hub_size {hub_size}: край хаба — хаб, {evs:?}"
        );
    }
}
