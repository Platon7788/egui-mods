//! Headless-тесты виджета: culling, LOD, ввод, выделение, камера, миникарта,
//! анимации, tooltip, экспорт.

mod common;

use common::gen_cfg;
use egui::{Event, Id, Key, Modifiers, PointerButton, Pos2, Rect, Shape, Vec2};
use egui_graph::config::{InputPreset, LayoutKind};
use egui_graph::{
    EdgeKind, Graph, GraphConfig, GraphEvents, GraphState, GraphTheme, GraphView, Hint, NoView,
    NodeId, graph_view_with,
};

/// Стенд: контекст + кадры с событиями и часами.
struct Rig {
    ctx: egui::Context,
    size: Vec2,
    cfg: GraphConfig,
    theme: GraphTheme,
    time: std::cell::Cell<f64>,
    /// Имитация тулбара над холстом (px).
    toolbar_h: f32,
}

struct Frame {
    ev: GraphEvents,
    shapes: Vec<egui::epaint::ClippedShape>,
    cmds: Vec<egui::OutputCommand>,
}

impl Frame {
    fn flat(&self) -> Vec<Shape> {
        let mut out = Vec::new();
        for cs in &self.shapes {
            flatten(&cs.shape, &mut out);
        }
        out
    }
    fn texts(&self) -> Vec<String> {
        self.flat()
            .into_iter()
            .filter_map(|s| match s {
                Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }
    fn rects(&self) -> Vec<egui::epaint::RectShape> {
        self.flat()
            .into_iter()
            .filter_map(|s| match s {
                Shape::Rect(r) => Some(r),
                _ => None,
            })
            .collect()
    }
    fn paths(&self) -> Vec<egui::epaint::PathShape> {
        self.flat()
            .into_iter()
            .filter_map(|s| match s {
                Shape::Path(p) => Some(p),
                _ => None,
            })
            .collect()
    }
}

fn flatten(shape: &Shape, out: &mut Vec<Shape>) {
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| flatten(s, out)),
        s => out.push(s.clone()),
    }
}

impl Rig {
    fn new(size: Vec2) -> Self {
        let mut cfg = GraphConfig::default();
        cfg.animate_layout = false;
        cfg.zoom_smoothing = 0.0;
        cfg.anim_duration = 0.0;
        Self {
            ctx: egui::Context::default(),
            size,
            cfg,
            theme: GraphTheme::dark(),
            time: std::cell::Cell::new(0.0),
            toolbar_h: 0.0,
        }
    }

    fn canvas(&self) -> Rect {
        Rect::from_min_max(Pos2::new(0.0, self.toolbar_h), Pos2::ZERO + self.size)
    }

    fn frame<N>(&self, graph: &Graph<N>, state: &mut GraphState, events: Vec<Event>) -> Frame {
        self.frame_with(graph, &NoView, state, events)
    }

    fn frame_with<N>(
        &self,
        graph: &Graph<N>,
        view: &dyn GraphView<N>,
        state: &mut GraphState,
        events: Vec<Event>,
    ) -> Frame {
        let modifiers = events
            .iter()
            .find_map(|e| match e {
                Event::Key { modifiers, .. } | Event::PointerButton { modifiers, .. } => {
                    Some(*modifiers)
                }
                _ => None,
            })
            .unwrap_or_default();
        let mut all = vec![Event::ModifiersChanged(modifiers)];
        all.extend(events);
        self.time.set(self.time.get() + 1.0 / 60.0);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events: all,
            time: Some(self.time.get()),
            ..Default::default()
        };
        let mut ev = GraphEvents::default();
        let mut out = self.ctx.run_ui(input, |ui| {
            if self.toolbar_h > 0.0 {
                ui.allocate_space(Vec2::new(self.size.x, self.toolbar_h));
            }
            ev = graph_view_with(ui, Id::new("g"), graph, view, &self.cfg, &self.theme, state);
        });
        let cmds = std::mem::take(&mut out.platform_output.commands);
        let shapes = std::mem::take(&mut out.shapes);
        out.drop_without_applying_deltas();
        Frame { ev, shapes, cmds }
    }
}

fn click_at(pos: Pos2, m: Modifiers) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: m,
        },
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: m,
        },
    ]
}

fn press(pos: Pos2, m: Modifiers) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: m,
        },
    ]
}

fn release(pos: Pos2, m: Modifiers) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: m,
        },
    ]
}

fn key(k: Key, m: Modifiers) -> Vec<Event> {
    vec![
        Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: m,
        },
        Event::Key {
            key: k,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: m,
        },
    ]
}

fn drag<N>(rig: &Rig, g: &Graph<N>, st: &mut GraphState, from: Pos2, to: Pos2, m: Modifiers) {
    rig.frame(g, st, press(from, m));
    let steps = 6;
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let p = from + (to - from) * t;
        rig.frame(
            g,
            st,
            vec![Event::ModifiersChanged(m), Event::PointerMoved(p)],
        );
    }
    rig.frame(g, st, release(to, m));
}

/// Маленький граф: ромб + хвост.
fn small() -> (Graph<u64>, [NodeId; 5]) {
    let mut g: Graph<u64> = Graph::new();
    let mut mk = |t: &str, lines: usize| {
        g.node_builder(0)
            .title(t)
            .body(|b| {
                for i in 0..lines {
                    b.line(0x1000 + i as u64 * 4)
                        .mono("mov", egui::Color32::YELLOW)
                        .mono(" rax", egui::Color32::LIGHT_BLUE)
                        .key(42)
                        .mono(", rbx", egui::Color32::GRAY);
                }
            })
            .finish()
    };
    let a = mk("a", 3);
    let b = mk("b", 2);
    let c = mk("c", 2);
    let d = mk("d", 1);
    let e = mk("e", 4);
    g.connect(a, b, EdgeKind::True);
    g.connect(a, c, EdgeKind::False);
    g.connect(b, d, EdgeKind::Flow);
    g.connect(c, d, EdgeKind::Flow);
    g.connect(d, e, EdgeKind::Flow);
    g.connect(e, a, EdgeKind::Flow);
    (g, [a, b, c, d, e])
}

fn center_of(st: &GraphState, id: NodeId) -> Pos2 {
    st.graph_to_screen(st.position(id).unwrap().center())
}

// ─── Отрисовка / LOD / кэш ─────────────────────────────────────────────

#[test]
fn culling_draws_only_visible_nodes() {
    let g = gen_cfg(3000, 5);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    // Zoom 1 в левом-верхнем углу раскладки.
    let b = st.layout_bounds().unwrap();
    st.camera_mut()
        .set(-b.min.to_vec2() + Vec2::splat(20.0), 1.0);
    let f = rig.frame(&g, &mut st, vec![]);
    assert!(
        f.ev.shown > 0 && f.ev.shown <= 120,
        "shown = {}",
        f.ev.shown
    );
    assert!(f.flat().len() < 6000, "фигур: {}", f.flat().len());
    assert!(st.stats().nodes_visible == f.ev.shown);
}

#[test]
fn nothing_painted_outside_canvas() {
    let g = gen_cfg(200, 9);
    let mut rig = Rig::new(Vec2::new(700.0, 500.0));
    rig.toolbar_h = 40.0;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    st.camera_mut().set(Vec2::new(-300.0, -200.0), 1.2);
    let f = rig.frame(&g, &mut st, vec![]);
    let canvas = rig.canvas();
    for cs in &f.shapes {
        if matches!(cs.shape, Shape::Noop) {
            continue;
        }
        assert!(
            canvas.contains_rect(cs.clip_rect.intersect(canvas))
                && cs.clip_rect.min.y >= canvas.min.y - 0.5,
            "clip вне холста: {:?}",
            cs.clip_rect
        );
    }
}

#[test]
fn empty_graph_shows_placeholder() {
    let g: Graph<u64> = Graph::new();
    let rig = Rig::new(Vec2::new(400.0, 300.0));
    let mut st = GraphState::new();
    let f = rig.frame(&g, &mut st, vec![]);
    assert!(f.texts().iter().any(|t| t == rig.cfg.empty_text));
    assert_eq!(f.ev.shown, 0);
}

#[test]
fn lod_hides_text_at_low_zoom() {
    let (g, _) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    st.camera_mut()
        .set_zoom_immediate(0.1, Pos2::new(400.0, 300.0), 0.05, 4.0);
    let f = rig.frame(&g, &mut st, vec![]);
    assert!(
        f.texts().is_empty(),
        "при zoom 0.1 текста нет: {:?}",
        f.texts()
    );
    st.camera_mut()
        .set_zoom_immediate(0.25, Pos2::new(400.0, 300.0), 0.05, 4.0);
    let f = rig.frame(&g, &mut st, vec![]);
    let texts = f.texts();
    assert!(
        !texts.is_empty() && texts.iter().all(|t| t.len() == 1),
        "при 0.25 только заголовки: {texts:?}"
    );
    st.camera_mut()
        .set_zoom_immediate(1.0, Pos2::new(400.0, 300.0), 0.05, 4.0);
    let f = rig.frame(&g, &mut st, vec![]);
    assert!(f.texts().iter().any(|t| t.contains("mov rax")));
}

#[test]
fn layout_and_galleys_are_cached() {
    let (mut g, ids) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    for _ in 0..5 {
        rig.frame(&g, &mut st, vec![]);
    }
    assert_eq!(st.stats().layouts, 1);
    let built = st.stats().galleys_built;
    assert!(built > 0);
    rig.frame(&g, &mut st, vec![]);
    assert_eq!(
        st.stats().galleys_built,
        built,
        "без смены bucket галлеи не строятся"
    );
    g.node_mut(ids[0]).unwrap().title = "renamed".into();
    let f = rig.frame(&g, &mut st, vec![]);
    assert_eq!(st.stats().layouts, 2);
    assert!(f.ev.layout_rebuilt);
    assert!(f.texts().iter().any(|t| t == "renamed"));
}

#[test]
fn removed_node_is_dropped_from_selection() {
    let (mut g, ids) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    st.select(ids[1]);
    st.select(ids[2]);
    g.remove_node(ids[1]);
    rig.frame(&g, &mut st, vec![]);
    assert_eq!(st.selected().collect::<Vec<_>>(), vec![ids[2]]);
}

// ─── Ввод ──────────────────────────────────────────────────────────────

#[test]
fn click_selects_ctrl_toggles_shift_adds() {
    let (g, ids) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let pb = center_of(&st, ids[1]);
    let f = rig.frame(&g, &mut st, click_at(pb, Modifiers::NONE));
    assert_eq!(f.ev.clicked, Some(ids[1]));
    assert!(f.ev.selection_changed);
    assert!(st.is_selected(ids[1]));
    let pc = center_of(&st, ids[2]);
    rig.frame(&g, &mut st, click_at(pc, Modifiers::COMMAND));
    assert!(st.is_selected(ids[1]) && st.is_selected(ids[2]));
    rig.frame(&g, &mut st, click_at(pc, Modifiers::COMMAND));
    assert!(!st.is_selected(ids[2]), "Ctrl+клик снимает");
    rig.frame(&g, &mut st, click_at(pc, Modifiers::SHIFT));
    assert_eq!(st.selection_len(), 2);
    // Клик по пустому месту — сброс.
    let empty = Pos2::new(5.0, 5.0);
    let f = rig.frame(&g, &mut st, click_at(empty, Modifiers::NONE));
    assert_eq!(st.selection_len(), 0);
    assert!(f.ev.selection_changed);
    assert_eq!(f.ev.clicked, None);
}

#[test]
fn line_click_reports_data_and_hover_line() {
    let (g, ids) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let r = st.position(ids[0]).unwrap();
    // Вторая строка тела: header + pad + 1.5 строки.
    let y =
        r.min.y + rig.cfg.header_height() + rig.cfg.node_padding.y + rig.cfg.line_height() * 1.5;
    let p = st.graph_to_screen(Pos2::new(r.min.x + 30.0, y));
    let f = rig.frame(&g, &mut st, vec![Event::PointerMoved(p)]);
    assert_eq!(f.ev.hovered, Some(ids[0]));
    assert_eq!(f.ev.hovered_line, Some((ids[0], 1, 0x1004)));
    let f = rig.frame(&g, &mut st, click_at(p, Modifiers::NONE));
    assert_eq!(f.ev.line_clicked, Some((ids[0], 1, 0x1004)));
}

#[test]
fn drag_on_canvas_pans_and_marquee_with_shift() {
    let (g, ids) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let before = st.camera().offset;
    // Пустое место: правый-верхний угол.
    drag(
        &rig,
        &g,
        &mut st,
        Pos2::new(790.0, 10.0),
        Pos2::new(700.0, 60.0),
        Modifiers::NONE,
    );
    let d = st.camera().offset - before;
    assert!((d - Vec2::new(-90.0, 50.0)).length() < 1.0, "pan: {d:?}");
    // Рамка с Shift: тонкая горизонтальная полоса через b и c (старт —
    // у левого края холста, где узлов нет).
    let pb = center_of(&st, ids[1]);
    let min = Pos2::new(4.0, pb.y - 4.0);
    let max = Pos2::new(796.0, pb.y + 4.0);
    drag(&rig, &g, &mut st, min, max, Modifiers::SHIFT);
    assert!(
        st.is_selected(ids[1]) && st.is_selected(ids[2]),
        "{:?}",
        st.selected().collect::<Vec<_>>()
    );
    assert!(!st.is_selected(ids[0]));
}

#[test]
fn zoom_keeps_point_under_cursor() {
    let (g, _) = small();
    let mut rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.cfg.zoom_smoothing = 0.08;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let cursor = Pos2::new(300.0, 200.0);
    rig.frame(&g, &mut st, vec![Event::PointerMoved(cursor)]);
    let before = st.screen_to_graph(cursor);
    rig.frame(&g, &mut st, vec![Event::Zoom(1.5)]);
    for _ in 0..60 {
        rig.frame(&g, &mut st, vec![]);
    }
    let after = st.screen_to_graph(cursor);
    assert!((after - before).length() < 0.5, "{before:?} → {after:?}");
    assert!(st.camera().zoom > 1.0);
}

#[test]
fn keyboard_tab_fit_enter_delete_copy() {
    let (g, ids) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    // Фокус — кликом по холсту.
    rig.frame(&g, &mut st, click_at(Pos2::new(5.0, 5.0), Modifiers::NONE));
    rig.frame(&g, &mut st, key(Key::Tab, Modifiers::NONE));
    rig.frame(&g, &mut st, vec![]);
    let order = st.layout_order().to_vec();
    assert_eq!(st.anchor().map(|a| a.slot()), Some(order[0]));
    rig.frame(&g, &mut st, key(Key::Tab, Modifiers::NONE));
    rig.frame(&g, &mut st, vec![]);
    assert_eq!(st.anchor().map(|a| a.slot()), Some(order[1]));
    let f = rig.frame(&g, &mut st, key(Key::Enter, Modifiers::NONE));
    assert_eq!(f.ev.activated, st.anchor());
    let f = rig.frame(&g, &mut st, key(Key::Delete, Modifiers::NONE));
    assert!(f.ev.delete_requested);
    // Ctrl+C — заголовок и строки в буфер.
    let f = rig.frame(&g, &mut st, key(Key::C, Modifiers::COMMAND));
    let copied = f.cmds.iter().find_map(|c| match c {
        egui::OutputCommand::CopyText(t) => Some(t.clone()),
        _ => None,
    });
    let copied = copied.expect("CopyText");
    let title = g.node(st.anchor().unwrap()).unwrap().title.to_string();
    assert!(copied.starts_with(&title), "{copied}");
    assert!(copied.contains("mov rax, rbx"));
    // F — fit: все узлы внутри холста.
    st.camera_mut().set(Vec2::new(5000.0, 5000.0), 3.0);
    rig.frame(&g, &mut st, key(Key::F, Modifiers::NONE));
    rig.frame(&g, &mut st, vec![]);
    let canvas = rig.canvas();
    for id in ids {
        let r = st.position(id).unwrap();
        let sr = Rect::from_min_max(st.graph_to_screen(r.min), st.graph_to_screen(r.max));
        assert!(canvas.contains_rect(sr), "{sr:?} вне {canvas:?}");
    }
    // Esc снимает выделение.
    assert!(st.selection_len() > 0);
    let f = rig.frame(&g, &mut st, key(Key::Escape, Modifiers::NONE));
    assert_eq!(st.selection_len(), 0);
    assert!(f.ev.selection_changed);
}

#[test]
fn node_drag_moves_and_reports() {
    let (mut g, ids) = small();
    g.node_mut(ids[0]).unwrap().pos = Some(Pos2::new(50.0, 50.0));
    g.node_mut(ids[1]).unwrap().pos = Some(Pos2::new(300.0, 50.0));
    let mut rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.cfg.layout.kind = LayoutKind::Manual;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    st.camera_mut().set(Vec2::ZERO, 1.0);
    rig.frame(&g, &mut st, vec![]);
    let r0 = st.position(ids[0]).unwrap();
    let from = st.graph_to_screen(Pos2::new(r0.min.x + 20.0, r0.min.y + 8.0));
    let to = from + Vec2::new(100.0, 60.0);
    rig.frame(&g, &mut st, press(from, Modifiers::NONE));
    for i in 1..=5 {
        rig.frame(
            &g,
            &mut st,
            vec![Event::PointerMoved(from + (to - from) * (i as f32 / 5.0))],
        );
    }
    let f = rig.frame(&g, &mut st, release(to, Modifiers::NONE));
    assert_eq!(f.ev.node_moved.len(), 1);
    let (id, p) = f.ev.node_moved[0];
    assert_eq!(id, ids[0]);
    assert!((p - Pos2::new(150.0, 110.0)).length() < 1.0, "{p:?}");
    assert!((st.position(ids[0]).unwrap().min - p).length() < 1e-3);
}

#[test]
fn context_menu_and_double_click() {
    let (g, ids) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let p = center_of(&st, ids[3]);
    let f = rig.frame(
        &g,
        &mut st,
        vec![
            Event::PointerMoved(p),
            Event::PointerButton {
                pos: p,
                button: PointerButton::Secondary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerButton {
                pos: p,
                button: PointerButton::Secondary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    assert!(matches!(
        f.ev.context,
        Some((egui_graph::ContextTarget::Node(n), _)) if n == ids[3]
    ));
    // Пауза > 2×double_click_delay, чтобы ПКМ не участвовал в счёте кликов.
    for _ in 0..60 {
        rig.frame(&g, &mut st, vec![]);
    }
    rig.frame(&g, &mut st, click_at(p, Modifiers::NONE));
    let f = rig.frame(&g, &mut st, click_at(p, Modifiers::NONE));
    assert_eq!(f.ev.double_clicked, Some(ids[3]));
}

// ─── Подсветка / анимации / tooltip ────────────────────────────────────

#[test]
fn hover_highlights_incident_edges() {
    let (g, ids) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let f0 = rig.frame(&g, &mut st, vec![]);
    let max_w0 = f0
        .paths()
        .iter()
        .map(|p| p.stroke.width)
        .fold(0.0, f32::max);
    let p = center_of(&st, ids[0]);
    let f1 = rig.frame(&g, &mut st, vec![Event::PointerMoved(p)]);
    assert_eq!(f1.ev.hovered, Some(ids[0]));
    let max_w1 = f1
        .paths()
        .iter()
        .map(|p| p.stroke.width)
        .fold(0.0, f32::max);
    assert!(
        max_w1 > max_w0 * 1.3,
        "подсвеченные рёбра толще: {max_w0} → {max_w1}"
    );
}

#[test]
fn key_highlight_spans_across_nodes() {
    let (g, ids) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    // Наводим на «rax» в первой строке узла a (ключ 42).
    let r = st.position(ids[0]).unwrap();
    let y =
        r.min.y + rig.cfg.header_height() + rig.cfg.node_padding.y + rig.cfg.line_height() * 0.5;
    let f0 = rig.frame(&g, &mut st, vec![]);
    let hl = rig.theme.highlight;
    let count = |f: &Frame| f.rects().iter().filter(|r| r.fill == hl).count();
    assert_eq!(count(&f0), 0);
    // «mov » = 4 символа, «rax» — символы 4..7; x ≈ text_x + 5.5 символов.
    let adv = 7.0;
    let p = st.graph_to_screen(Pos2::new(
        r.min.x + 3.0 + rig.cfg.node_padding.x + 5.5 * adv,
        y,
    ));
    let f1 = rig.frame(&g, &mut st, vec![Event::PointerMoved(p)]);
    let n = count(&f1);
    assert!(n >= 5, "подсветка ключа во всех узлах: {n}");
}

#[test]
fn layout_animation_moves_nodes_over_time() {
    let (mut g, ids) = small();
    let mut rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.cfg.animate_layout = true;
    rig.cfg.anim_duration = 0.25;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    rig.frame(&g, &mut st, vec![]);
    // Меняем граф так, чтобы узел e переехал: добавляем ветку.
    let f = g
        .node_builder(0)
        .title("f")
        .body(|b| {
            b.line(1).mono("nop", egui::Color32::WHITE);
        })
        .finish();
    g.connect(ids[1], f, EdgeKind::True);
    g.connect(f, ids[3], EdgeKind::Flow);
    let f1 = rig.frame(&g, &mut st, vec![]);
    assert!(f1.ev.layout_rebuilt);
    let final_rect = st.position(ids[3]).unwrap();
    // На первом кадре после перестроения узел d ещё не на месте.
    let drawn_now = {
        let f = rig.frame(&g, &mut st, vec![]);
        // Заголовок «d» — берём его позицию среди текстов.
        f.flat().into_iter().find_map(|s| match s {
            Shape::Text(t) if t.galley.text() == "d" => Some(t.pos),
            _ => None,
        })
    };
    for _ in 0..20 {
        rig.frame(&g, &mut st, vec![]);
    }
    let f = rig.frame(&g, &mut st, vec![]);
    let drawn_end = f.flat().into_iter().find_map(|s| match s {
        Shape::Text(t) if t.galley.text() == "d" => Some(t.pos),
        _ => None,
    });
    let target = st.graph_to_screen(final_rect.min);
    assert!(drawn_now.is_some() && drawn_end.is_some());
    assert!((drawn_end.unwrap() - target).length() < 40.0);
    assert!(
        drawn_now != drawn_end,
        "узел ехал: {drawn_now:?} → {drawn_end:?}"
    );
}

struct Hints;
impl GraphView<u64> for Hints {
    fn hint(&self, node: &egui_graph::Node<u64>, line: Option<usize>, out: &mut Hint) -> bool {
        out.title(format!("узел {}", node.title));
        if let Some(l) = line {
            out.text(format!("строка {l}"));
        }
        true
    }
}

#[test]
fn tooltip_appears_after_delay() {
    let (g, ids) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame_with(&g, &Hints, &mut st, vec![]);
    let p = center_of(&st, ids[2]);
    rig.frame_with(&g, &Hints, &mut st, vec![Event::PointerMoved(p)]);
    let mut seen = false;
    for _ in 0..60 {
        let f = rig.frame_with(&g, &Hints, &mut st, vec![]);
        if f.texts().iter().any(|t| t == "узел c") {
            seen = true;
            break;
        }
    }
    assert!(seen, "tooltip показан");
}

// ─── Миникарта ─────────────────────────────────────────────────────────

#[test]
fn minimap_click_centers_camera() {
    let g = gen_cfg(400, 21);
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    st.camera_mut().set(Vec2::ZERO, 1.0);
    let f = rig.frame(&g, &mut st, vec![]);
    // Миникарта — в правом-нижнем углу.
    let mm = Rect::from_min_size(
        Pos2::new(800.0 - 8.0 - 220.0, 600.0 - 8.0 - 150.0),
        Vec2::new(220.0, 150.0),
    );
    assert!(
        f.rects()
            .iter()
            .any(|r| (r.rect.min - mm.min).length() < 1.0),
        "миникарта нарисована"
    );
    let target = mm.center() + Vec2::new(40.0, 20.0);
    rig.frame(&g, &mut st, click_at(target, Modifiers::NONE));
    // Точка миникарты → графовая → должна оказаться в центре холста.
    let center_graph = st.screen_to_graph(rig.canvas().center());
    let b = st.layout_bounds().unwrap();
    // Обратная проекция миникарты: пропорция внутри bounds.
    let inner = mm.shrink(6.0);
    let scale = (inner.width() / b.width()).min(inner.height() / b.height());
    let origin = inner.min + (inner.size() - b.size() * scale) * 0.5;
    let expected = b.min + (target - origin) / scale;
    assert!(
        (center_graph - expected).length() < 2.0,
        "{center_graph:?} vs {expected:?}"
    );
    // Маленький граф помещается целиком — миникарта скрыта.
    let (small_g, _) = small();
    let mut st2 = GraphState::new();
    rig.frame(&small_g, &mut st2, vec![]);
    let f = rig.frame(&small_g, &mut st2, vec![]);
    assert!(
        !f.rects()
            .iter()
            .any(|r| (r.rect.min - mm.min).length() < 1.0)
    );
}

// ─── Пресет редактора ──────────────────────────────────────────────────

#[test]
fn editor_preset_wheel_zooms_and_lmb_marquee() {
    let (g, ids) = small();
    let mut rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.cfg.input = egui_graph::InputConfig::preset(InputPreset::Editor);
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let z0 = st.camera().zoom;
    rig.frame(
        &g,
        &mut st,
        vec![
            Event::PointerMoved(Pos2::new(400.0, 300.0)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, 60.0),
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    // egui размазывает колесо на несколько кадров — ждём.
    for _ in 0..20 {
        rig.frame(&g, &mut st, vec![]);
    }
    assert!(st.camera().zoom > z0, "колесо — zoom");
    let before = st.camera().offset;
    let pb = center_of(&st, ids[1]);
    drag(
        &rig,
        &g,
        &mut st,
        Pos2::new(pb.x - 80.0, pb.y - 40.0),
        Pos2::new(pb.x + 80.0, pb.y + 40.0),
        Modifiers::NONE,
    );
    assert_eq!(st.camera().offset, before, "LMB-drag не панорамирует");
    assert!(st.is_selected(ids[1]));
}

// ─── Экспорт ───────────────────────────────────────────────────────────

#[test]
fn export_after_frame_has_positions_and_paths() {
    let (g, _) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let dot = egui_graph::export_dot(
        &g,
        Some(&st),
        &rig.cfg,
        &rig.theme,
        &egui_graph::DotOptions::default(),
    );
    assert_eq!(dot.matches("pos=\"").count(), 5);
    assert_eq!(dot.matches(" -> ").count(), 6);
    assert!(dot.contains("mov rax, rbx"));
    let svg = egui_graph::export_svg(&g, &st, &rig.cfg, &rig.theme);
    assert!(svg.starts_with("<svg"));
    assert_eq!(svg.matches("<path ").count(), 6);
    assert!(
        svg.matches("<text ").count() >= 5 + 12,
        "заголовки и строки"
    );
    assert!(svg.contains("<tspan"));
}

#[test]
fn focus_node_centers_and_selects() {
    let g = gen_cfg(80, 3);
    let mut rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.cfg.anim_duration = 0.25;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let id = g.nodes().nth(5).unwrap().0;
    st.focus_node(id);
    st.camera_mut()
        .set_zoom_immediate(0.8, Pos2::new(400.0, 300.0), 0.05, 4.0);
    for _ in 0..40 {
        rig.frame(&g, &mut st, vec![]);
    }
    assert!(st.is_selected(id));
    let c = center_of(&st, id);
    assert!(
        (c - rig.canvas().center()).length() < 1.0,
        "узел в центре: {c:?}"
    );
    assert!((st.camera().zoom - 0.8).abs() < 1e-3);
}
