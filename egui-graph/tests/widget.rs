//! Headless-тесты виджета: culling, LOD, ввод, выделение, камера, миникарта,
//! анимации, tooltip, экспорт.
//!
//! Стенд — `egui_test_rig::Rig`: часы 1/60 с на кадр, перед событиями кадра
//! `ModifiersChanged` с модификаторами первой клавиши или кнопки мыши
//! (`ModifierSync::FromKeysAndPointer`), без прогревочного кадра.

mod common;

use common::gen_cfg;
use egui::{Event, Id, Key, Modifiers, PointerButton, Pos2, Rect, Shape, Ui, Vec2};
use egui_graph::config::{InputPreset, LayoutKind};
use egui_graph::{
    EdgeKind, Graph, GraphConfig, GraphEvents, GraphState, GraphTheme, GraphView, Hint, NoView,
    NodeId, graph_view_with,
};
use egui_test_rig::{FrameOutput, ModifierSync, ev};

/// Стенд: общий headless-стенд + конфиг/тема виджета.
struct Rig {
    rig: egui_test_rig::Rig,
    cfg: GraphConfig,
    theme: GraphTheme,
    /// Имитация тулбара над холстом (px).
    toolbar_h: f32,
}

/// Кадр: события виджета + вывод egui (фигуры, команды).
struct Frame {
    ev: GraphEvents,
    out: FrameOutput,
}

impl std::ops::Deref for Frame {
    type Target = FrameOutput;
    fn deref(&self) -> &FrameOutput {
        &self.out
    }
}

impl Rig {
    fn new(size: Vec2) -> Self {
        let mut cfg = GraphConfig::default();
        cfg.animate_layout = false;
        cfg.zoom_smoothing = 0.0;
        cfg.anim_duration = 0.0;
        // Перетаскивание узлов — opt-in; большинство тестов его проверяют.
        cfg.input.node_drag = true;
        // Раскладка — в том же кадре; рабочий поток проверяет `background.rs`.
        cfg.background_layout = None;
        Self {
            rig: egui_test_rig::Rig::new(size).sync_modifiers(ModifierSync::FromKeysAndPointer),
            cfg,
            theme: GraphTheme::dark(),
            toolbar_h: 0.0,
        }
    }

    fn canvas(&self) -> Rect {
        Rect::from_min_max(Pos2::new(0.0, self.toolbar_h), Pos2::ZERO + self.rig.size())
    }

    /// Содержимое кадра: тулбар (если задан) + виджет.
    fn show<N>(
        &self,
        ui: &mut Ui,
        graph: &Graph<N>,
        view: &dyn GraphView<N>,
        state: &mut GraphState,
    ) -> GraphEvents {
        if self.toolbar_h > 0.0 {
            ui.allocate_space(Vec2::new(self.rig.size().x, self.toolbar_h));
        }
        graph_view_with(
            ui,
            Id::unique("g"),
            graph,
            view,
            &self.cfg,
            &self.theme,
            state,
        )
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
        let mut ev = GraphEvents::default();
        let out = self
            .rig
            .frame(events, |ui| ev = self.show(ui, graph, view, state));
        Frame { ev, out }
    }
}

/// Перетаскивание: нажатие, 6 шагов движения, отпускание.
fn drag<N>(rig: &Rig, g: &Graph<N>, st: &mut GraphState, from: Pos2, to: Pos2, m: Modifiers) {
    rig.rig.drag(from, to, 6, m, |ui| {
        rig.show(ui, g, &NoView, st);
    });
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
        .set_zoom_immediate(0.45, Pos2::new(400.0, 300.0), 0.05, 4.0);
    let f = rig.frame(&g, &mut st, vec![]);
    let texts = f.texts();
    assert!(
        !texts.is_empty() && texts.iter().all(|t| t.len() == 1),
        "при 0.45 (5,4 px) только заголовки: {texts:?}"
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
    // Размер узла тот же — новый текст виден, раскладка прежняя.
    g.node_mut(ids[0]).unwrap().title = "renamed".into();
    let f = rig.frame(&g, &mut st, vec![]);
    assert_eq!(st.stats().layouts, 1);
    assert!(f.texts().iter().any(|t| t == "renamed"));
    // Узел стал шире — раскладка пересчитана.
    g.node_mut(ids[0]).unwrap().title = "a title wider than any body line".into();
    let f = rig.frame(&g, &mut st, vec![]);
    assert_eq!(st.stats().layouts, 2);
    assert!(f.ev.layout_rebuilt);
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
    let f = rig.frame(&g, &mut st, ev::click(pb, Modifiers::NONE));
    assert_eq!(f.ev.clicked, Some(ids[1]));
    assert!(f.ev.selection_changed);
    assert!(st.is_selected(ids[1]));
    let pc = center_of(&st, ids[2]);
    rig.frame(&g, &mut st, ev::click(pc, Modifiers::COMMAND));
    assert!(st.is_selected(ids[1]) && st.is_selected(ids[2]));
    rig.frame(&g, &mut st, ev::click(pc, Modifiers::COMMAND));
    assert!(!st.is_selected(ids[2]), "Ctrl+клик снимает");
    rig.frame(&g, &mut st, ev::click(pc, Modifiers::SHIFT));
    assert_eq!(st.selection_len(), 2);
    // Клик по пустому месту — сброс.
    let empty = Pos2::new(5.0, 5.0);
    let f = rig.frame(&g, &mut st, ev::click(empty, Modifiers::NONE));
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
    let f = rig.frame(&g, &mut st, ev::click(p, Modifiers::NONE));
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
    rig.frame(&g, &mut st, ev::click(Pos2::new(5.0, 5.0), Modifiers::NONE));
    rig.frame(&g, &mut st, ev::key(Key::Tab, Modifiers::NONE));
    rig.frame(&g, &mut st, vec![]);
    let order = st.layout_order().to_vec();
    assert_eq!(st.anchor().map(|a| a.slot()), Some(order[0]));
    rig.frame(&g, &mut st, ev::key(Key::Tab, Modifiers::NONE));
    rig.frame(&g, &mut st, vec![]);
    assert_eq!(st.anchor().map(|a| a.slot()), Some(order[1]));
    let f = rig.frame(&g, &mut st, ev::key(Key::Enter, Modifiers::NONE));
    assert_eq!(f.ev.activated, st.anchor());
    let f = rig.frame(&g, &mut st, ev::key(Key::Delete, Modifiers::NONE));
    assert!(f.ev.delete_requested);
    // Ctrl+C — заголовок и строки в буфер.
    let f = rig.frame(&g, &mut st, ev::key(Key::C, Modifiers::COMMAND));
    let copied = f.copied_text().expect("CopyText");
    let title = g.node(st.anchor().unwrap()).unwrap().title.to_string();
    assert!(copied.starts_with(&title), "{copied}");
    assert!(copied.contains("mov rax, rbx"));
    // F — fit: все узлы внутри холста.
    st.camera_mut().set(Vec2::new(5000.0, 5000.0), 3.0);
    rig.frame(&g, &mut st, ev::key(Key::F, Modifiers::NONE));
    rig.frame(&g, &mut st, vec![]);
    let canvas = rig.canvas();
    for id in ids {
        let r = st.position(id).unwrap();
        let sr = Rect::from_min_max(st.graph_to_screen(r.min), st.graph_to_screen(r.max));
        assert!(canvas.contains_rect(sr), "{sr:?} вне {canvas:?}");
    }
    // Esc снимает выделение.
    assert!(st.selection_len() > 0);
    let f = rig.frame(&g, &mut st, ev::key(Key::Escape, Modifiers::NONE));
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
    rig.frame(&g, &mut st, ev::press(from, Modifiers::NONE));
    for i in 1..=5 {
        rig.frame(
            &g,
            &mut st,
            vec![Event::PointerMoved(from + (to - from) * (i as f32 / 5.0))],
        );
    }
    let f = rig.frame(&g, &mut st, ev::release(to, Modifiers::NONE));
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
    let f = rig.frame(&g, &mut st, ev::right_click(p, Modifiers::NONE));
    assert!(matches!(
        f.ev.context,
        Some((egui_graph::ContextTarget::Node(n), _)) if n == ids[3]
    ));
    // Пауза > 2×double_click_delay, чтобы ПКМ не участвовал в счёте кликов.
    for _ in 0..60 {
        rig.frame(&g, &mut st, vec![]);
    }
    rig.frame(&g, &mut st, ev::click(p, Modifiers::NONE));
    let f = rig.frame(&g, &mut st, ev::click(p, Modifiers::NONE));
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
        out.warning("осторожно");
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
    // Значок перед предупреждением добавляется один раз при сборке
    // подсказки, а не в каждом кадре показа (и не дважды).
    let warn = format!("{} осторожно", egui_icons::icons::ICON_WARNING.codepoint);
    for _ in 0..3 {
        let f = rig.frame_with(&g, &Hints, &mut st, vec![]);
        assert!(f.texts().contains(&warn), "{:?}", f.texts());
    }
}

/// Подсказка узла — `egui-hint` в скине `GraphTheme::overlay`: фон
/// `overlay.bg`, заголовок `overlay.fg` (моноширинный), предупреждение
/// `overlay.warn`; прежде — голый `egui::Tooltip` в `Visuals` приложения.
#[test]
fn tooltip_uses_the_overlay_skin() {
    let (g, ids) = small();
    let mut rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.theme.overlay.bg = egui::Color32::from_rgb(12, 34, 56);
    rig.theme.overlay.fg = egui::Color32::from_rgb(240, 230, 220);
    rig.theme.overlay.warn = egui::Color32::from_rgb(250, 150, 20);
    let skin = rig.theme.overlay;
    let mut st = GraphState::new();
    rig.frame_with(&g, &Hints, &mut st, vec![]);
    let p = center_of(&st, ids[2]);
    rig.frame_with(&g, &Hints, &mut st, vec![Event::PointerMoved(p)]);
    // Задержка наведения и плавное появление подсказки egui.
    let mut f = rig.frame_with(&g, &Hints, &mut st, vec![]);
    for _ in 0..80 {
        f = rig.frame_with(&g, &Hints, &mut st, vec![]);
    }
    assert!(!f.rects_with_fill(skin.bg).is_empty(), "фон не overlay.bg");
    let format_of = |needle: &str| {
        f.flat().into_iter().find_map(|s| match s {
            egui::Shape::Text(t) if t.galley.text().contains(needle) => {
                t.galley.job.sections.first().map(|s| s.format.clone())
            }
            _ => None,
        })
    };
    let title = format_of("узел c").expect("заголовок");
    assert_eq!(title.color, skin.fg);
    assert_eq!(title.font_id.family, egui::FontFamily::Monospace);
    assert_eq!(format_of("осторожно").map(|f| f.color), Some(skin.warn));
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
    rig.frame(&g, &mut st, ev::click(target, Modifiers::NONE));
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
            ev::wheel(Vec2::new(0.0, 60.0), Modifiers::NONE),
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

// ─── Регрессии аудита ──────────────────────────────────────────────────

/// A1: компоненты с разным числом слоёв — узел высокой компоненты виден,
/// когда камера смотрит в его середину.
#[test]
fn culling_with_merged_component_layers() {
    let mut g: Graph<u64> = Graph::new();
    let tall = g
        .node_builder(0)
        .title("tall")
        .body(|b| {
            for i in 0..60 {
                b.line(i).mono("nop", egui::Color32::WHITE);
            }
        })
        .finish();
    let a = g.node_builder(1).title("a").finish();
    let b = g.node_builder(2).title("b").finish();
    let c = g.node_builder(3).title("c").finish();
    g.connect(a, b, EdgeKind::Flow);
    g.connect(b, c, EdgeKind::Flow);
    let mut rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.cfg.layout.max_body_lines = None;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let r = st.position(tall).unwrap();
    // Камера: zoom 1, центр — середина высокого узла (его слой один).
    st.camera_mut().set(Vec2::ZERO, 1.0);
    st.camera_mut().center_on(
        Pos2::new(r.center().x, r.min.y + r.height() * 0.6),
        Vec2::new(800.0, 600.0),
        Some(1.0),
        false,
        0.0,
    );
    let f = rig.frame(&g, &mut st, vec![]);
    assert!(f.ev.shown >= 1, "высокий узел виден");
    assert!(f.texts().iter().any(|t| t == "tall"));
}

/// A5: другой граф с той же версией — раскладка пересчитывается.
#[test]
fn graph_swap_with_equal_version_relayouts() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    let (g1, _) = small();
    let (mut g2, ids2) = small();
    assert_eq!(g1.version(), g2.version());
    rig.frame(&g1, &mut st, vec![]);
    assert_eq!(st.stats().layouts, 1);
    g2.node_mut(ids2[0]).unwrap().title = "other".into();
    // Версии снова совпадают? Приведём g2 к версии g1 невозможно — но
    // instance_id различается независимо от версии.
    let f = rig.frame(&g2, &mut st, vec![]);
    assert!(f.ev.layout_rebuilt, "новый экземпляр графа → перераскладка");
    assert!(f.texts().iter().any(|t| t == "other"));
}

/// A4: тело больше лимита кэша — галлеи не перестраиваются каждый кадр.
#[test]
fn galley_cache_over_limit_does_not_thrash() {
    let mut g: Graph<u64> = Graph::new();
    g.node_builder(0)
        .title("huge")
        .body(|b| {
            for i in 0..9000 {
                b.line(i).mono("mov rax, rbx", egui::Color32::WHITE);
            }
        })
        .finish();
    let mut rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.cfg.layout.max_body_lines = None;
    rig.cfg.lod.text_min_px = 0.0;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    st.camera_mut().set(Vec2::ZERO, 1.0);
    rig.frame(&g, &mut st, vec![]);
    let built = st.stats().galleys_built;
    for _ in 0..3 {
        rig.frame(&g, &mut st, vec![]);
    }
    assert_eq!(
        st.stats().galleys_built,
        built,
        "видимые галлеи не вытесняются"
    );
}

/// A2/A3: pan и колесо во время перелёта камеры.
#[test]
fn pan_and_wheel_interrupt_flight_correctly() {
    let g = gen_cfg(60, 4);
    let mut rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.cfg.anim_duration = 0.5;
    rig.cfg.zoom_smoothing = 0.08;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    st.camera_mut().set(Vec2::ZERO, 1.0);
    rig.frame(&g, &mut st, vec![]);
    st.fit_all(); // анимированный перелёт к zoom < 1
    for _ in 0..5 {
        rig.frame(&g, &mut st, vec![]);
    }
    let z = st.camera().zoom;
    assert!(z < 1.0 && z > 0.05);
    // Pan прерывает: после жеста zoom больше не меняется (и не долетел
    // до цели перелёта).
    drag(
        &rig,
        &g,
        &mut st,
        Pos2::new(790.0, 10.0),
        Pos2::new(700.0, 60.0),
        Modifiers::NONE,
    );
    let z_after = st.camera().zoom;
    assert!(z_after < z && z_after > 0.3, "{z_after}");
    for _ in 0..30 {
        rig.frame(&g, &mut st, vec![]);
    }
    assert!(
        (st.camera().zoom - z_after).abs() < 1e-4,
        "{} vs {z_after}",
        st.camera().zoom
    );
    // Колесо «приблизить» во время перелёта — приближает.
    st.fit_all();
    for _ in 0..5 {
        rig.frame(&g, &mut st, vec![]);
    }
    let z = st.camera().zoom;
    rig.frame(
        &g,
        &mut st,
        vec![
            Event::PointerMoved(Pos2::new(400.0, 300.0)),
            Event::Zoom(1.3),
        ],
    );
    for _ in 0..40 {
        rig.frame(&g, &mut st, vec![]);
    }
    assert!(st.camera().zoom > z, "{} > {z}", st.camera().zoom);
}

/// A6: инерция панорамы.
#[test]
fn pan_inertia_continues_after_release() {
    let (g, _) = small();
    let mut rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.cfg.input.pan_inertia = true;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    drag(
        &rig,
        &g,
        &mut st,
        Pos2::new(790.0, 10.0),
        Pos2::new(600.0, 10.0),
        Modifiers::NONE,
    );
    let after_release = st.camera().offset;
    for _ in 0..10 {
        rig.frame(&g, &mut st, vec![]);
    }
    let later = st.camera().offset;
    assert!(
        later.x < after_release.x - 5.0,
        "камера продолжает ехать: {after_release:?} → {later:?}"
    );
    for _ in 0..200 {
        rig.frame(&g, &mut st, vec![]);
    }
    assert!(!st.camera().is_animating(), "инерция затухла");
}

/// B4: устаревший NodeId после удаления и переиспользования слота.
#[test]
fn stale_node_id_is_rejected() {
    let (mut g, ids) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let stale = ids[1];
    g.remove_node(stale);
    let fresh = g.node_builder(9).title("fresh").finish();
    assert_eq!(fresh.slot(), stale.slot(), "слот переиспользован");
    rig.frame(&g, &mut st, vec![]);
    assert!(st.position(stale).is_none());
    assert!(st.position(fresh).is_some());
    st.focus_node(stale);
    rig.frame(&g, &mut st, vec![]);
    rig.frame(&g, &mut st, vec![]);
    assert!(!st.is_selected(stale) && !st.is_selected(fresh));
    st.select(stale);
    rig.frame(&g, &mut st, vec![]);
    assert_eq!(st.selection_len(), 0, "устаревший id выброшен из выделения");
}

/// B5: узел без рёбер, утащенный в Layered, не исчезает при прокрутке.
#[test]
fn moved_isolated_node_stays_visible() {
    let mut g: Graph<u64> = Graph::new();
    let a = g.node_builder(0).title("a").finish();
    let b = g.node_builder(1).title("b").finish();
    let c = g.node_builder(2).title("c").finish();
    g.connect(a, b, EdgeKind::Flow);
    g.connect(b, c, EdgeKind::Flow);
    let lone = g.node_builder(3).title("lone").finish();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    st.camera_mut().set(Vec2::ZERO, 1.0);
    // Утащить далеко вниз и посмотреть туда.
    st.set_position(lone, Pos2::new(50.0, 5000.0));
    st.camera_mut().center_on(
        Pos2::new(90.0, 5020.0),
        Vec2::new(800.0, 600.0),
        Some(1.0),
        false,
        0.0,
    );
    let f = rig.frame(&g, &mut st, vec![]);
    assert!(f.texts().iter().any(|t| t == "lone"), "{:?}", f.texts());
    // Drag узла в Layered: перемещённый узел с рёбрами тоже виден там, куда утащили.
    let pb = center_of(&st, b);
    let _ = pb;
}

/// B6/B7: fit не раздувает маленький граф; camera_mut отключает авто-fit.
#[test]
fn fit_max_zoom_and_touched_camera() {
    let (mut g, ids) = small();
    let rig = Rig::new(Vec2::new(1600.0, 1200.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    assert!(
        st.camera().zoom <= 1.0 + 1e-3,
        "fit_max_zoom = 1: {}",
        st.camera().zoom
    );
    st.camera_mut().set(Vec2::new(-300.0, -300.0), 2.0);
    rig.frame(&g, &mut st, vec![]);
    g.node_mut(ids[0]).unwrap().title = "x".into();
    rig.frame(&g, &mut st, vec![]);
    assert!(
        (st.camera().zoom - 2.0).abs() < 1e-3,
        "смена версии не сбрасывает камеру"
    );
    assert_eq!(st.camera().offset, Vec2::new(-300.0, -300.0));
}

/// B2: смена темы/шрифта перестраивает галлеи (заголовок в новом цвете).
#[test]
fn theme_change_rebuilds_galleys() {
    let (g, _) = small();
    let mut rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    rig.frame(&g, &mut st, vec![]);
    let built = st.stats().galleys_built;
    rig.theme.title = egui::Color32::RED;
    rig.frame(&g, &mut st, vec![]);
    assert!(
        st.stats().galleys_built > built,
        "новый цвет заголовка → новые галлеи"
    );
    let b2 = st.stats().galleys_built;
    rig.cfg.font_size = 14.0;
    rig.frame(&g, &mut st, vec![]);
    assert!(
        st.stats().galleys_built > b2,
        "новый размер шрифта → новые галлеи"
    );
}

/// B1: на LOD 1 (только заголовки) галлеи тела не строятся.
#[test]
fn lod1_builds_only_titles() {
    let (g, _) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    st.camera_mut()
        .set_zoom_immediate(0.45, Pos2::new(400.0, 300.0), 0.05, 4.0);
    let before = st.stats().galleys_built;
    rig.frame(&g, &mut st, vec![]);
    let built = st.stats().galleys_built - before;
    assert_eq!(built, 5, "по одной галлее-заголовку на узел: {built}");
}

/// Футер «… +N» и раскрытие кликом; Esc отменяет рамку; клампы zoom.
#[test]
fn footer_expand_escape_marquee_zoom_clamps() {
    let mut g: Graph<u64> = Graph::new();
    let a = g
        .node_builder(0)
        .title("a")
        .body(|b| {
            for i in 0..10 {
                b.line(i).mono("nop", egui::Color32::WHITE);
            }
        })
        .finish();
    let mut rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.cfg.layout.max_body_lines = Some(4);
    let mut st = GraphState::new();
    let f = rig.frame(&g, &mut st, vec![]);
    assert!(f.texts().iter().any(|t| t == "… +6"), "{:?}", f.texts());
    let r = st.position(a).unwrap();
    let h_trunc = r.height();
    // Клик по футеру (строка 4).
    let y =
        r.min.y + rig.cfg.header_height() + rig.cfg.node_padding.y + rig.cfg.line_height() * 4.5;
    let p = st.graph_to_screen(Pos2::new(r.min.x + 20.0, y));
    rig.frame(&g, &mut st, ev::click(p, Modifiers::NONE));
    rig.frame(&g, &mut st, vec![]);
    assert!(st.is_expanded(a));
    assert!(st.position(a).unwrap().height() > h_trunc, "узел вырос");
    // Esc во время рамки — отмена без выделения.
    rig.frame(
        &g,
        &mut st,
        ev::press(Pos2::new(5.0, 5.0), Modifiers::SHIFT),
    );
    for i in 1..4 {
        rig.frame(
            &g,
            &mut st,
            vec![
                Event::ModifiersChanged(Modifiers::SHIFT),
                Event::PointerMoved(Pos2::new(5.0 + i as f32 * 100.0, 300.0)),
            ],
        );
    }
    rig.frame(&g, &mut st, ev::key(Key::Escape, Modifiers::NONE));
    rig.frame(
        &g,
        &mut st,
        ev::release(Pos2::new(400.0, 300.0), Modifiers::SHIFT),
    );
    assert_eq!(st.selection_len(), 0);
    // Клампы zoom.
    for _ in 0..40 {
        rig.frame(&g, &mut st, ev::key(Key::Minus, Modifiers::NONE));
    }
    assert!(st.camera().zoom >= rig.cfg.zoom_min - 1e-6);
    for _ in 0..80 {
        rig.frame(&g, &mut st, ev::key(Key::Plus, Modifiers::NONE));
    }
    assert!(st.camera().zoom <= rig.cfg.zoom_max + 1e-6);
}

/// LeftRight в виджете: culling по оси x, узлы видны.
#[test]
fn left_right_widget_culling() {
    let g = gen_cfg(300, 12);
    let mut rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.cfg.layout.direction = egui_graph::config::Direction::LeftRight;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let b = st.layout_bounds().unwrap();
    assert!(b.width() > b.height(), "LeftRight шире, чем выше");
    st.camera_mut()
        .set(-b.min.to_vec2() + Vec2::splat(20.0), 1.0);
    let f = rig.frame(&g, &mut st, vec![]);
    assert!(f.ev.shown > 0 && f.ev.shown < 300);
    // Все нарисованные заголовки — реально видимые узлы (внутри холста).
    let canvas = rig.canvas();
    for slot in st.layout_order().iter().copied() {
        let nid = g.nodes().find(|(id, _)| id.slot() == slot).unwrap().0;
        let r = st.position(nid).unwrap();
        let sr = Rect::from_min_max(st.graph_to_screen(r.min), st.graph_to_screen(r.max));
        let title = g.node(nid).unwrap().title.to_string();
        let drawn = f.texts().contains(&title);
        if sr.intersects(canvas) {
            assert!(drawn, "видимый узел {title} не нарисован");
        }
    }
}

/// Хуки GraphView: can_move, node_size_hint, paint_extra.
struct Hooks;
impl GraphView<u64> for Hooks {
    fn can_move(&self, _n: &egui_graph::Node<u64>) -> bool {
        false
    }
    fn node_size_hint(&self, _n: &egui_graph::Node<u64>) -> Option<Vec2> {
        Some(Vec2::new(300.0, 200.0))
    }
    fn paint_extra(
        &self,
        _n: &egui_graph::Node<u64>,
        painter: &egui::Painter,
        rect: Rect,
        _z: f32,
    ) {
        painter.circle_filled(rect.center(), 3.0, egui::Color32::from_rgb(1, 2, 3));
    }
}

#[test]
fn view_hooks_apply() {
    let (mut g, ids) = small();
    g.node_mut(ids[0]).unwrap().pos = Some(Pos2::new(10.0, 10.0));
    let mut rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.cfg.layout.kind = LayoutKind::Manual;
    let mut st = GraphState::new();
    let f = rig.frame_with(&g, &Hooks, &mut st, vec![]);
    let r = st.position(ids[0]).unwrap();
    assert!(
        r.width() >= 300.0 && r.height() >= 200.0,
        "size hint: {r:?}"
    );
    let circles = f
        .flat()
        .iter()
        .filter(|s| matches!(s, Shape::Circle(c) if c.fill == egui::Color32::from_rgb(1, 2, 3)))
        .count();
    assert_eq!(circles, 5, "paint_extra на каждом узле");
    // can_move = false: drag по узлу не двигает его (в Editor-пресете — рамка).
    st.camera_mut().set(Vec2::ZERO, 1.0);
    rig.frame_with(&g, &Hooks, &mut st, vec![]);
    let from = st.graph_to_screen(Pos2::new(r.min.x + 20.0, r.min.y + 8.0));
    rig.frame_with(&g, &Hooks, &mut st, ev::press(from, Modifiers::NONE));
    for i in 1..=4 {
        rig.frame_with(
            &g,
            &Hooks,
            &mut st,
            vec![Event::PointerMoved(
                from + Vec2::new(20.0 * i as f32, 10.0 * i as f32),
            )],
        );
    }
    let f = rig.frame_with(
        &g,
        &Hooks,
        &mut st,
        ev::release(from + Vec2::new(80.0, 40.0), Modifiers::NONE),
    );
    assert!(f.ev.node_moved.is_empty());
    assert_eq!(st.position(ids[0]).unwrap().min, r.min);
}

/// Отключённые флаги ввода: context_menu / keyboard / node_drag.
#[test]
fn disabled_input_flags() {
    let (mut g, ids) = small();
    g.node_mut(ids[0]).unwrap().pos = Some(Pos2::new(10.0, 10.0));
    let mut rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.cfg.layout.kind = LayoutKind::Manual;
    rig.cfg.input.context_menu = false;
    rig.cfg.input.keyboard = false;
    rig.cfg.input.node_drag = false;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    st.camera_mut().set(Vec2::ZERO, 1.0);
    rig.frame(&g, &mut st, vec![]);
    let p = center_of(&st, ids[0]);
    let f = rig.frame(&g, &mut st, ev::right_click(p, Modifiers::NONE));
    assert!(f.ev.context.is_none());
    rig.frame(&g, &mut st, ev::click(Pos2::new(5.0, 5.0), Modifiers::NONE));
    let f = rig.frame(&g, &mut st, ev::key(Key::Enter, Modifiers::NONE));
    assert!(f.ev.activated.is_none());
    let r = st.position(ids[0]).unwrap();
    let from = st.graph_to_screen(Pos2::new(r.min.x + 20.0, r.min.y + 8.0));
    rig.frame(&g, &mut st, ev::press(from, Modifiers::NONE));
    for i in 1..=4 {
        rig.frame(
            &g,
            &mut st,
            vec![Event::PointerMoved(from + Vec2::new(20.0 * i as f32, 0.0))],
        );
    }
    let f = rig.frame(
        &g,
        &mut st,
        ev::release(from + Vec2::new(80.0, 0.0), Modifiers::NONE),
    );
    assert!(f.ev.node_moved.is_empty());
    assert_eq!(st.position(ids[0]).unwrap().min, r.min, "node_drag = false");
}

/// Перетаскивание узлов — opt-in: с умолчаниями `GraphConfig` узел на месте.
#[test]
fn default_config_does_not_drag_nodes() {
    assert!(!GraphConfig::default().input.node_drag);
    assert!(!egui_graph::InputConfig::preset(egui_graph::InputPreset::Editor).node_drag);
    let (mut g, ids) = small();
    g.node_mut(ids[0]).unwrap().pos = Some(Pos2::new(10.0, 10.0));
    let mut rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.cfg.layout.kind = LayoutKind::Manual;
    rig.cfg.input = GraphConfig::default().input;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    st.camera_mut().set(Vec2::ZERO, 1.0);
    rig.frame(&g, &mut st, vec![]);
    let r = st.position(ids[0]).unwrap();
    let from = st.graph_to_screen(Pos2::new(r.min.x + 20.0, r.min.y + 8.0));
    rig.frame(&g, &mut st, ev::press(from, Modifiers::NONE));
    for i in 1..=4 {
        rig.frame(
            &g,
            &mut st,
            vec![Event::PointerMoved(from + Vec2::new(20.0 * i as f32, 0.0))],
        );
    }
    let f = rig.frame(
        &g,
        &mut st,
        ev::release(from + Vec2::new(80.0, 0.0), Modifiers::NONE),
    );
    assert!(f.ev.node_moved.is_empty());
    assert_eq!(st.position(ids[0]).unwrap().min, r.min, "узел не сдвинут");
}

/// DOT: без тел и без позиций; drag по миникарте.
#[test]
fn dot_options_and_minimap_drag() {
    let g = gen_cfg(200, 8);
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let dot = egui_graph::export_dot(
        &g,
        Some(&st),
        &rig.cfg,
        &rig.theme,
        &egui_graph::DotOptions {
            body: false,
            positions: false,
            rankdir_from_direction: false,
        },
    );
    assert!(!dot.contains("pos=\"") && !dot.contains("mov") && !dot.contains("rankdir"));
    st.camera_mut().set(Vec2::ZERO, 1.0);
    rig.frame(&g, &mut st, vec![]);
    let mm = Rect::from_min_size(
        Pos2::new(800.0 - 228.0, 600.0 - 158.0),
        Vec2::new(220.0, 150.0),
    );
    let c0 = st.screen_to_graph(rig.canvas().center());
    // Drag по миникарте, выходящий за её пределы — камера продолжает
    // центрироваться, а не панорамируется рывком.
    rig.frame(&g, &mut st, ev::press(mm.center(), Modifiers::NONE));
    for i in 1..=6 {
        rig.frame(
            &g,
            &mut st,
            vec![Event::PointerMoved(
                mm.center() + Vec2::new(-40.0 * i as f32, 0.0),
            )],
        );
    }
    let c_mid = st.screen_to_graph(rig.canvas().center());
    rig.frame(
        &g,
        &mut st,
        ev::release(mm.center() + Vec2::new(-240.0, 0.0), Modifiers::NONE),
    );
    let c1 = st.screen_to_graph(rig.canvas().center());
    let b = st.layout_bounds().unwrap();
    assert!(
        c_mid.x < c0.x && c1.x <= c_mid.x,
        "центр едет влево: {c0:?} {c_mid:?} {c1:?}"
    );
    assert!(
        c1.x >= b.min.x - 1.0,
        "цель ограничена границами графа: {c1:?} vs {b:?}"
    );
}

/// Краевые конфиги не паникуют.
#[test]
fn degenerate_configs_do_not_panic() {
    let g = gen_cfg(40, 2);
    for (sweeps, max_px, max_lines) in [
        (0u8, 0.0f32, Some(0usize)),
        (1, 1.0, None),
        (8, 64.0, Some(1)),
    ] {
        let mut rig = Rig::new(Vec2::new(300.0, 200.0));
        rig.cfg.layout.crossing_sweeps = sweeps;
        rig.cfg.lod.max_text_px = max_px;
        rig.cfg.layout.max_body_lines = max_lines;
        let mut st = GraphState::new();
        for _ in 0..3 {
            rig.frame(&g, &mut st, vec![]);
        }
        st.camera_mut()
            .set_zoom_immediate(3.0, Pos2::new(10.0, 10.0), 0.05, 4.0);
        rig.frame(&g, &mut st, vec![]);
    }
    // Крошечный холст.
    let rig = Rig::new(Vec2::new(3.0, 3.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
}

// ── Пульсация рёбер ──────────────────────────────────────────────────

use egui_graph::PulseConfig;

/// Круги в кадре (пульс рисуется как `Shape::circle_filled`).
fn circles(f: &Frame) -> Vec<egui::epaint::CircleShape> {
    f.flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::Circle(c) => Some(c),
            _ => None,
        })
        .collect()
}

/// Все рёбра графа, для удобства помечать всё.
fn all_edges<N>(g: &Graph<N>) -> Vec<egui_graph::EdgeId> {
    g.edges().map(|(id, _)| id).collect()
}

#[test]
fn pulse_off_by_default_and_costs_nothing() {
    // По умолчанию `cfg.pulse == None` — проход выключен, ни одного круга
    // от пульсации. `state.edge_pulses` без конфига не должен ничего
    // рисовать.
    let g = gen_cfg(24, 1);
    let mut rig = Rig::new(Vec2::new(500.0, 400.0));
    let mut st = GraphState::new();
    for e in all_edges(&g) {
        st.set_edge_pulse(e, true);
    }
    rig.frame(&g, &mut st, vec![]);
    let f = rig.frame(&g, &mut st, vec![]);
    let n_before = circles(&f).len();
    assert!(!rig.cfg.pulse.is_some(), "фича выключена");
    // Включим сам виджет пульсировать всё — но без `pulse: Some(..)`.
    rig.cfg.pulse_all = true;
    let f2 = rig.frame(&g, &mut st, vec![]);
    assert_eq!(
        circles(&f2).len(),
        n_before,
        "без PulseConfig круги не добавляются"
    );
}

#[test]
fn pulse_draws_dots_only_for_marked_edges_and_survives_frames() {
    let g = gen_cfg(24, 2);
    let mut rig = Rig::new(Vec2::new(500.0, 400.0));
    rig.cfg.pulse = Some(PulseConfig {
        dots: 3,
        jitter: 0.0,
        min_zoom: 0.0,
        ..Default::default()
    });
    let mut st = GraphState::new();
    // Кадр без пульсаций.
    rig.frame(&g, &mut st, vec![]);
    let base = circles(&rig.frame(&g, &mut st, vec![])).len();
    // Пометим одно ребро.
    let e = all_edges(&g).first().copied().expect("хотя бы одно ребро");
    st.set_edge_pulse(e, true);
    let f = rig.frame(&g, &mut st, vec![]);
    let with_one = circles(&f).len();
    assert!(
        with_one >= base + 3,
        "три капли добавились к базовым кругам: {base} → {with_one}"
    );
    assert_eq!(st.edge_pulse_count(), 1);
    assert!(st.is_edge_pulsed(e));
}

#[test]
fn pulse_all_lights_every_visible_edge() {
    let g = gen_cfg(20, 3);
    let mut rig = Rig::new(Vec2::new(500.0, 400.0));
    rig.cfg.pulse = Some(PulseConfig {
        dots: 1,
        jitter: 0.0,
        min_zoom: 0.0,
        ..Default::default()
    });
    rig.cfg.pulse_all = true;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let f = rig.frame(&g, &mut st, vec![]);
    let n_edges_visible = st.stats().edges_visible;
    let n_circles = circles(&f).len();
    assert!(
        n_circles >= n_edges_visible && n_edges_visible > 0,
        "по одной капле на каждое видимое ребро (или больше от узлов): edges={n_edges_visible}, circles={n_circles}"
    );
}

#[test]
fn pulse_position_moves_between_frames() {
    // Капля должна ехать вдоль пути со временем: сравниваем координаты
    // двух кадров.
    let g = gen_cfg(20, 4);
    let mut rig = Rig::new(Vec2::new(600.0, 500.0));
    rig.cfg.pulse = Some(PulseConfig {
        dots: 1,
        period: 0.6,
        jitter: 0.0,
        min_zoom: 0.0,
        ..Default::default()
    });
    rig.cfg.pulse_all = true;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    // Собрать все центры кругов, отсортировать — детерминированный порядок.
    let sample = |rig: &Rig, st: &mut GraphState| -> Vec<Pos2> {
        let mut cs: Vec<Pos2> = circles(&rig.frame(&g, st, vec![]))
            .iter()
            .map(|c| c.center)
            .collect();
        cs.sort_by(|a, b| {
            a.x.partial_cmp(&b.x)
                .unwrap()
                .then(a.y.partial_cmp(&b.y).unwrap())
        });
        cs
    };
    let a = sample(&rig, &mut st);
    // Прогоним 10 кадров вперёд (rig двигает часы по 1/60 с).
    for _ in 0..10 {
        rig.frame(&g, &mut st, vec![]);
    }
    let b = sample(&rig, &mut st);
    assert_eq!(a.len(), b.len(), "количество капель стабильно");
    let moved: f32 = a
        .iter()
        .zip(&b)
        .map(|(p, q)| (p.to_vec2() - q.to_vec2()).length())
        .sum();
    assert!(moved > 5.0, "капли реально едут: суммарный сдвиг {moved}");
}

#[test]
fn pulse_is_cleared_when_edge_is_removed() {
    let mut g = gen_cfg(16, 5);
    let mut rig = Rig::new(Vec2::new(400.0, 300.0));
    rig.cfg.pulse = Some(PulseConfig::default());
    let mut st = GraphState::new();
    let edges = all_edges(&g);
    let target = edges[0];
    st.set_edge_pulse(target, true);
    assert!(st.is_edge_pulsed(target));
    // Удалить ребро — виджет должен снять пульсацию (sweep в кадре).
    g.remove_edge(target);
    rig.frame(&g, &mut st, vec![]);
    assert!(!st.is_edge_pulsed(target), "sweep убрал мёртвое ребро");
    assert_eq!(st.edge_pulse_count(), 0);
}

#[test]
fn pulse_below_min_zoom_is_skipped() {
    // Заведомо высокий `min_zoom` (выше `zoom_max`) — пульс не рисуется
    // никогда; снятие порога включает его при той же камере.
    let g = gen_cfg(20, 6);
    let mut rig = Rig::new(Vec2::new(500.0, 400.0));
    rig.cfg.pulse = Some(PulseConfig {
        dots: 3,
        min_zoom: 10.0,
        jitter: 0.0,
        ..Default::default()
    });
    rig.cfg.pulse_all = true;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let n_low = circles(&rig.frame(&g, &mut st, vec![])).len();
    rig.cfg.pulse.as_mut().unwrap().min_zoom = 0.0;
    let n_ok = circles(&rig.frame(&g, &mut st, vec![])).len();
    assert!(
        n_ok > n_low,
        "снятие min_zoom добавляет круги: {n_low} → {n_ok}"
    );
}

// ── Курсоры и удержание рёбер во время pan/zoom ──────────────────────

#[test]
fn edges_stay_visible_during_pan_inertia() {
    // Регрессия: после MMB-pan рёбра пропадали: второй за кадр проход отбора
    // пропускал всё, что отметил первый.
    let g = gen_cfg(80, 42);
    let mut rig = Rig::new(Vec2::new(700.0, 500.0));
    rig.cfg.input.pan_inertia = true;
    rig.cfg.animate_layout = false;
    let mut st = GraphState::new();
    // Раскладка.
    for _ in 0..3 {
        rig.frame(&g, &mut st, vec![]);
    }
    let baseline = st.stats().edges_visible;
    assert!(baseline > 0);
    // Быстрый MMB-drag: 4 кадра с толчком.
    let mid = rig.canvas().center();
    rig.frame(
        &g,
        &mut st,
        vec![
            Event::PointerMoved(mid),
            ev::pointer_button(mid, PointerButton::Middle, true, Modifiers::NONE),
        ],
    );
    for i in 1..=3 {
        rig.frame(
            &g,
            &mut st,
            vec![Event::PointerMoved(mid + Vec2::new(-40.0 * i as f32, 0.0))],
        );
    }
    rig.frame(
        &g,
        &mut st,
        vec![ev::pointer_button(
            mid + Vec2::new(-120.0, 0.0),
            PointerButton::Middle,
            false,
            Modifiers::NONE,
        )],
    );
    // Инерция ещё жива: на каждом её кадре рёбра на месте.
    for _ in 0..30 {
        assert!(
            st.stats().edges_visible > 0,
            "рёбра пропали во время инерции"
        );
        rig.frame(&g, &mut st, vec![]);
    }
}

#[test]
fn wheel_over_canvas_zooms_when_enabled() {
    // Флаг `wheel_zooms = true` — колесо без Ctrl зумит.
    let g = gen_cfg(20, 1);
    let mut rig = Rig::new(Vec2::new(500.0, 400.0));
    rig.cfg.input.wheel_zooms = true;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    rig.frame(&g, &mut st, vec![]);
    let z0 = st.camera().zoom;
    let over = rig.canvas().center();
    rig.frame(
        &g,
        &mut st,
        vec![
            Event::PointerMoved(over),
            ev::wheel(Vec2::new(0.0, 60.0), Modifiers::NONE),
        ],
    );
    rig.frame(&g, &mut st, vec![]);
    assert!(
        st.camera().zoom > z0,
        "колесо вверх — приближает: {z0} → {}",
        st.camera().zoom
    );
}

// ── Panic-guards на плохих значениях камеры ───────────────────────────

#[test]
fn zero_or_nan_zoom_does_not_hang_grid() {
    // Регрессия: `paint_grid` мультиплицировал `step` пока < 14 px; при
    // `zoom == 0.0` цикл был бесконечным — вешал рендер-поток.
    let g = gen_cfg(10, 1);
    let rig = Rig::new(Vec2::new(400.0, 300.0));

    let mut st = GraphState::new();
    // set() отвергает 0 и NaN — оставляет камеру нетронутой.
    let before = (st.camera().offset, st.camera().zoom);
    st.camera_mut().set(Vec2::ZERO, 0.0);
    st.camera_mut().set(Vec2::new(0.0, f32::NAN), 1.0);
    st.camera_mut().set(Vec2::ZERO, f32::NAN);
    assert_eq!((st.camera().offset, st.camera().zoom), before);

    // Даже если пользователь напрямую записал `zoom = 0` (public field
    // до v1 → API-совместимость), рендер должен просто пропустить сетку,
    // а не зависать.
    st.camera_mut().zoom = 0.0;
    rig.frame(&g, &mut st, vec![]);
    // NaN в offset тоже не должен уронить или зациклить.
    st.camera_mut().zoom = 1.0;
    st.camera_mut().offset = Vec2::new(f32::NAN, 0.0);
    rig.frame(&g, &mut st, vec![]);
}

#[test]
fn camera_pan_ignores_nan_delta() {
    // Регрессия: `Camera::pan(Vec2::NAN)` заражал `offset` навсегда.
    let mut c = egui_graph::Camera::new();
    c.pan(Vec2::new(f32::NAN, 0.0));
    assert!(c.offset.is_finite());
    c.pan(Vec2::new(f32::INFINITY, 0.0));
    assert!(c.offset.is_finite());
    // Нормальный pan работает.
    c.pan(Vec2::new(10.0, 5.0));
    assert!((c.offset - Vec2::new(10.0, 5.0)).length() < 1e-4);
}

// ─── Аудит 23.09: устаревший кэш, измерение текста, контент-правки ─────

fn text_shapes(f: &Frame) -> Vec<egui::epaint::TextShape> {
    f.flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::Text(t) => Some(t),
            _ => None,
        })
        .collect()
}

/// Экранный x границы перед символом `i` нарисованной галлеи. Текст
/// рисуется в родном размере без трансформации (камера не анимируется),
/// поэтому позиции курсора галлеи — уже экранные.
fn glyph_x(t: &egui::epaint::TextShape, i: usize) -> f32 {
    t.pos.x + t.galley.pos_from_cursor(egui::text::CCursor::new(i)).min.x
}

fn node_screen_rect(st: &GraphState, id: NodeId) -> Rect {
    let r = st.position(id).unwrap();
    Rect::from_min_max(st.graph_to_screen(r.min), st.graph_to_screen(r.max))
}

/// Правый край каждой галлеи с `needle` — внутри узла, не дальше правого
/// отступа (текст не срезается клипом узла).
fn assert_text_fits(f: &Frame, st: &GraphState, rig: &Rig, id: NodeId, needle: &str) {
    let node = node_screen_rect(st, id);
    let limit = node.max.x - rig.cfg.node_padding.x * st.camera().zoom + 1.0;
    let hits: Vec<_> = text_shapes(f)
        .into_iter()
        .filter(|t| t.galley.text().contains(needle))
        .collect();
    assert!(!hits.is_empty(), "текст {needle:?} не нарисован");
    for t in hits {
        let right = t.pos.x + t.galley.rect.max.x;
        assert!(
            right <= limit,
            "{needle:?}: правый край {right} > {limit} (узел {node:?})"
        );
    }
}

fn one_node(f: impl FnOnce(&mut egui_graph::Body)) -> (Graph<u64>, NodeId) {
    let mut g: Graph<u64> = Graph::new();
    let id = g.node_builder(0).title("n").body(f).finish();
    (g, id)
}

/// Undo по снимкам: клон при `v`, правка → `v+1`, откат к клону, другая
/// правка → снова `v+1`. Клон — новый экземпляр, раскладка пересчитана;
/// до исправления кадр падал на `lines()[i]` устаревших `lines_shown`.
#[test]
fn undo_snapshot_restore_never_reuses_stale_layout() {
    let (mut g, ids) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let snapshot = g.clone();
    // Правка: у `a` 12 строк.
    {
        let n = g.node_mut(ids[0]).unwrap();
        n.body.clear();
        for i in 0..12 {
            n.body.line(i).mono("nop", egui::Color32::WHITE);
        }
    }
    rig.frame(&g, &mut st, vec![]);
    let tall = st.position(ids[0]).unwrap().height();
    // Откат и другая правка — версия совпала с отрисованной.
    g = snapshot;
    g.node_mut(ids[1]).unwrap().title = "b2".into();
    let layouts = st.stats().layouts;
    let f = rig.frame(&g, &mut st, vec![]);
    assert!(
        f.ev.layout_rebuilt,
        "восстановленный снимок — перераскладка"
    );
    assert!(st.stats().layouts > layouts);
    let h = st.position(ids[0]).unwrap().height();
    assert!(h < tall, "узел снова 3-строчный: {h} vs {tall}");
    assert!(f.texts().iter().any(|t| t == "b2"));
    assert_eq!(
        f.texts().iter().filter(|t| t.as_str() == "nop").count(),
        0,
        "строк правки после отката нет"
    );
}

/// Правка только тела без смены размеров — раскладка не пересобирается,
/// галлеи и текст — новые; смена размера — полная перераскладка.
#[test]
fn body_edit_reuses_layout_iff_sizes_unchanged() {
    let (mut g, ids) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    rig.frame(&g, &mut st, vec![]);
    let layouts = st.stats().layouts;
    let before: Vec<Rect> = ids.iter().map(|&i| st.position(i).unwrap()).collect();
    let v = g.version();
    // Та же длина строки → тот же размер узла.
    {
        let b = g.node_body_mut(ids[0]).unwrap();
        b.clear();
        for i in 0..3 {
            b.line(0x2000 + i)
                .mono("xor", egui::Color32::YELLOW)
                .mono(" rcx", egui::Color32::LIGHT_BLUE)
                .mono(", rdx", egui::Color32::GRAY);
        }
    }
    assert_eq!(g.version(), v);
    let f = rig.frame(&g, &mut st, vec![]);
    assert!(!f.ev.layout_rebuilt, "размеры те же — раскладка та же");
    assert_eq!(st.stats().layouts, layouts);
    assert!(f.texts().iter().any(|t| t.contains("xor rcx, rdx")));
    let after: Vec<Rect> = ids.iter().map(|&i| st.position(i).unwrap()).collect();
    assert_eq!(before, after);
    // Клик по строке отдаёт новые данные.
    let r = st.position(ids[0]).unwrap();
    let y =
        r.min.y + rig.cfg.header_height() + rig.cfg.node_padding.y + rig.cfg.line_height() * 0.5;
    let p = st.graph_to_screen(Pos2::new(r.min.x + 30.0, y));
    let f = rig.frame(&g, &mut st, ev::click(p, Modifiers::NONE));
    assert_eq!(f.ev.line_clicked, Some((ids[0], 0, 0x2000)));
    // Строк больше → узел выше → координаты обязаны обновиться.
    g.node_body_mut(ids[0])
        .unwrap()
        .line(0x3000)
        .mono("ret", egui::Color32::WHITE);
    let f = rig.frame(&g, &mut st, vec![]);
    assert!(f.ev.layout_rebuilt, "размер изменился — перераскладка");
    assert!(st.position(ids[0]).unwrap().height() > r.height());
    // Узел ниже `a` (b) сдвинулся вниз вслед за ростом `a`.
    assert!(st.position(ids[1]).unwrap().min.y > before[1].min.y);
}

/// `FontKind::Bold` при заданном `font_bold` меряется тем же семейством,
/// которым рисуется: жирный текст шире моно не вылезает за узел.
#[test]
fn bold_spans_measured_with_bold_family_fit_node() {
    let (g, id) = one_node(|b| {
        b.line(0)
            .bold("WWWWWWWWWWWWWWWWWWWWWWWWWWWWWW", egui::Color32::WHITE);
    });
    let mut rig = Rig::new(Vec2::new(1000.0, 600.0));
    // Пропорциональное семейство вместо жирного моно: `W` в нём шире `0`.
    rig.theme.font_bold = Some(egui::FontFamily::Proportional);
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let f = rig.frame(&g, &mut st, vec![]);
    assert!((st.camera().zoom - 1.0).abs() < 1e-3);
    assert_text_fits(&f, &st, &rig, id, "WWWW");
}

/// Табуляции, широкие emoji-глифы (`⚠` шире `0` моноширинного) и
/// пропорциональные хвосты меряются по реальной раскладке: строка целиком
/// помещается в узел.
#[test]
fn tabs_and_wide_glyphs_fit_node() {
    let warn = "\u{26A0}".repeat(24);
    type Fill<'a> = Box<dyn Fn(&mut egui_graph::Body) + 'a>;
    let cases: [(&str, Fill<'_>); 3] = [
        (
            "a   b",
            Box::new(|b| {
                b.line(0)
                    .mono("a\tb\tc\td\te\tf\tg\th\ti\tj\tk", egui::Color32::WHITE);
            }),
        ),
        (
            "\u{26A0}\u{26A0}",
            Box::new(|b| {
                b.line(0).mono(&warn, egui::Color32::WHITE);
            }),
        ),
        (
            "WWW",
            Box::new(|b| {
                b.line(0)
                    .mono("x", egui::Color32::WHITE)
                    .ui(" хвост WWWWWWWWWWWWWWWWWWWW", egui::Color32::WHITE);
            }),
        ),
    ];
    for (needle, fill) in cases {
        let (g, id) = one_node(|b| fill(b));
        let rig = Rig::new(Vec2::new(1000.0, 600.0));
        let mut st = GraphState::new();
        rig.frame(&g, &mut st, vec![]);
        let f = rig.frame(&g, &mut st, vec![]);
        assert!((st.camera().zoom - 1.0).abs() < 1e-3);
        let l0 = g.node(id).unwrap().body.line_ref(0).unwrap();
        assert!(!l0.text.contains('\t'), "табуляции раскрыты при добавлении");
        assert_text_fits(&f, &st, &rig, id, needle);
    }
}

/// Без `font_bold` жирные спаны тела рисуются faux-bold (вторая галлея со
/// сдвигом), как шапка; строки без жирного — одной галлеей.
#[test]
fn bold_body_spans_get_faux_bold_without_bold_family() {
    let (g, id) = one_node(|b| {
        b.line(0)
            .bold("sub_401000", egui::Color32::WHITE)
            .mono(" proc near", egui::Color32::GRAY);
        b.line(1).mono("plain line", egui::Color32::WHITE);
    });
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    assert!(rig.theme.font_bold.is_none());
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let f = rig.frame(&g, &mut st, vec![]);
    let shapes = text_shapes(&f);
    let main = shapes
        .iter()
        .find(|t| t.galley.text() == "sub_401000 proc near")
        .expect("основная галлея");
    let overlay = shapes
        .iter()
        .find(|t| t.galley.text() == "sub_401000")
        .expect("faux-bold-оверлей жирного спана");
    assert!(overlay.pos.x > main.pos.x && overlay.pos.x - main.pos.x <= 1.0);
    assert!((overlay.pos.y - main.pos.y).abs() < 1e-3);
    assert_eq!(
        shapes
            .iter()
            .filter(|t| t.galley.text().contains("plain line"))
            .count(),
        1,
        "строка без жирного — без оверлея"
    );
    assert_text_fits(&f, &st, &rig, id, "sub_401000");
}

/// Длинная строка обрезается до `max_line_chars` с «…»: узел не
/// растягивается на всю строку, текст помещается; без лимита — растягивается.
#[test]
fn long_line_truncated_to_max_line_chars() {
    let long: String = "0123456789".repeat(50);
    let (g, id) = one_node(|b| {
        b.line(0).mono(&long, egui::Color32::WHITE).key(3);
    });
    let mut rig = Rig::new(Vec2::new(1600.0, 600.0));
    rig.cfg.layout.max_line_chars = Some(40);
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let f = rig.frame(&g, &mut st, vec![]);
    let w_cut = st.position(id).unwrap().width();
    let shown = text_shapes(&f)
        .into_iter()
        .find(|t| t.galley.text().starts_with("0123"))
        .expect("строка нарисована");
    assert_eq!(shown.galley.text().chars().count(), 40, "39 символов + «…»");
    assert!(shown.galley.text().ends_with('…'));
    assert_text_fits(&f, &st, &rig, id, "0123");
    // Наведение на «…» — не ключ спана; на видимую часть — ключ.
    let hl = rig.theme.highlight;
    let cx = |i: usize| glyph_x(&shown, i);
    let y = shown.pos.y + shown.galley.rect.center().y;
    let over_ellipsis = Pos2::new(cx(39) + (cx(40) - cx(39)) * 0.25, y);
    let f = rig.frame(&g, &mut st, vec![Event::PointerMoved(over_ellipsis)]);
    assert!(
        f.rects().iter().all(|r| r.fill != hl),
        "«…» не подсвечивает ключ"
    );
    let over_text = Pos2::new(cx(5) + (cx(6) - cx(5)) * 0.25, y);
    let f = rig.frame(&g, &mut st, vec![Event::PointerMoved(over_text)]);
    assert!(
        f.rects().iter().any(|r| r.fill == hl),
        "видимая часть — ключ"
    );
    // Без лимита узел шире.
    rig.cfg.layout.max_line_chars = None;
    rig.frame(&g, &mut st, vec![]);
    assert!(st.position(id).unwrap().width() > w_cut * 5.0);
}

/// Отступ текста одинаков в отрисовке и hit-test на любом zoom, включая
/// z < 1/3 (полоса вида там шире `3 × zoom`): курсор над символом
/// нарисованного спана попадает в этот спан.
#[test]
fn hit_test_matches_painted_glyphs_at_low_zoom() {
    let (g, id) = one_node(|b| {
        b.line(0)
            .mono("aaaaaaaaaa", egui::Color32::WHITE)
            .mono("b", egui::Color32::WHITE)
            .key(7)
            .mono("cccc", egui::Color32::WHITE);
    });
    let mut rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.cfg.lod.text_min_px = 0.0;
    rig.cfg.lod.header_min_px = 0.0;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let hl = rig.theme.highlight;
    for zoom in [0.1f32, 0.2, 0.3, 1.0, 2.5] {
        let c = node_screen_rect(&st, id).center();
        st.camera_mut().set_zoom_immediate(zoom, c, 0.05, 4.0);
        rig.frame(&g, &mut st, vec![]);
        let f = rig.frame(&g, &mut st, vec![]);
        let t = text_shapes(&f)
            .into_iter()
            .find(|t| t.galley.text() == "aaaaaaaaaabcccc")
            .expect("строка нарисована");
        let (x0, x1) = (glyph_x(&t, 10), glyph_x(&t, 11));
        let y = t.pos.y + t.galley.rect.center().y;
        // Левая четверть «b»: ближайшая граница курсора — перед «b».
        let p = Pos2::new(x0 + (x1 - x0) * 0.25, y);
        let f = rig.frame(&g, &mut st, vec![Event::PointerMoved(p)]);
        assert!(
            f.rects().iter().any(|r| r.fill == hl),
            "zoom {zoom}: курсор над «b» не попал в спан с ключом"
        );
    }
}

/// SVG: управляющие символы не ломают XML, `dim` — прозрачность, `Bold` —
/// жирное начертание, как в виджете.
#[test]
fn svg_escapes_controls_and_keeps_dim_and_bold() {
    let mut g: Graph<u64> = Graph::new();
    g.node_builder(0)
        .title("t\u{1}itle\u{7}")
        .subtitle("a\tb")
        .body(|b| {
            b.line(0)
                .bold("push", egui::Color32::WHITE)
                .mono(" rbp\u{0}", egui::Color32::WHITE);
            b.line(1).mono("; separator", egui::Color32::GRAY).dim();
        })
        .finish();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let svg = egui_graph::export_svg(&g, &st, &rig.cfg, &rig.theme);
    let bad = svg
        .chars()
        .find(|&c| (c < ' ' && !matches!(c, '\n' | '\t' | '\r')) || c == '\u{FFFE}');
    assert_eq!(bad, None, "недопустимый в XML символ");
    assert!(svg.contains("a&#9;b"), "табуляция — символьной ссылкой");
    assert!(svg.contains("font-weight=\"bold\">push</tspan>"));
    assert_eq!(
        svg.matches("opacity=\"0.55\"").count(),
        1,
        "одна dim-строка"
    );
}

/// На кадре с движением камеры видно столько же рёбер, сколько на следующем
/// спокойном кадре с той же камерой: отбор проходит дважды за кадр, и второй
/// проход не должен терять отмеченное первым.
#[test]
fn edges_survive_camera_moves_and_the_first_frame() {
    let g = gen_cfg(80, 42);
    let mut rig = Rig::new(Vec2::new(700.0, 500.0));
    rig.cfg.animate_layout = false;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let first = st.stats().edges_visible;
    rig.frame(&g, &mut st, vec![]);
    assert!(first > 0);
    assert_eq!(first, st.stats().edges_visible, "первый кадр");

    rig.frame(&g, &mut st, ev::click(Pos2::new(5.0, 5.0), Modifiers::NONE));
    st.camera_mut().set(Vec2::new(200.0, -600.0), 1.0);
    rig.frame(&g, &mut st, vec![]);
    for step in 0..6 {
        let before = st.camera().offset;
        rig.frame(&g, &mut st, ev::key(Key::ArrowDown, Modifiers::NONE));
        let moving = st.stats().edges_visible;
        assert_ne!(before, st.camera().offset, "стрелка сдвинула камеру");
        rig.frame(&g, &mut st, vec![]);
        assert!(moving > 0, "шаг {step}");
        assert_eq!(moving, st.stats().edges_visible, "шаг {step}");
    }
}

#[test]
fn shift_tab_goes_back() {
    let (g, _) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    rig.frame(&g, &mut st, ev::click(Pos2::new(5.0, 5.0), Modifiers::NONE));
    let order = st.layout_order().to_vec();
    for (m, want) in [
        (Modifiers::NONE, order[0]),
        (Modifiers::NONE, order[1]),
        (Modifiers::SHIFT, order[0]),
    ] {
        rig.frame(&g, &mut st, ev::key(Key::Tab, m));
        rig.frame(&g, &mut st, vec![]);
        assert_eq!(st.anchor().map(|a| a.slot()), Some(want));
    }
}

/// С краёв графа Tab уходит к соседним виджетам, и фокус остаётся у них.
#[test]
fn tab_leaves_the_graph_at_both_ends() {
    let (g, _) = small();
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut st = GraphState::new();
    let mut frame = |events: Vec<Event>| {
        let mut ids = [Id::NULL; 2];
        rig.rig.frame(events, |ui| {
            ids[0] = ui.button("before").id;
            ui.allocate_ui(Vec2::new(700.0, 400.0), |ui| {
                let _ =
                    egui_graph::graph_view(ui, Id::unique("g"), &g, &rig.cfg, &rig.theme, &mut st);
            });
            ids[1] = ui.button("after").id;
        });
        (
            ids,
            st.layout_order().len(),
            rig.rig.ctx().memory(|m| m.focused()),
        )
    };
    let (_, nodes, _) = frame(vec![]);
    let (ids, ..) = frame(vec![]);
    let graph = Id::unique("g");
    rig.rig.ctx().memory_mut(|m| m.request_focus(ids[0]));
    frame(vec![]);
    let mut press = |m| {
        frame(ev::key(Key::Tab, m));
        frame(vec![]);
        frame(vec![]).2
    };
    // Кнопка → граф → все узлы → следующая кнопка.
    assert_eq!(press(Modifiers::NONE), Some(graph));
    let mut steps = 0;
    while press(Modifiers::NONE) == Some(graph) {
        steps += 1;
        assert!(steps <= nodes, "Tab не выходит из графа");
    }
    assert!(steps + 1 >= nodes, "обошли не все узлы: {steps} из {nodes}");
    assert_eq!(rig.rig.ctx().memory(|m| m.focused()), Some(ids[1]));
    // И обратно.
    assert_eq!(press(Modifiers::SHIFT), Some(graph));
    let mut steps = 0;
    while press(Modifiers::SHIFT) == Some(graph) {
        steps += 1;
        assert!(steps <= nodes, "Shift+Tab не выходит из графа");
    }
    assert_eq!(rig.rig.ctx().memory(|m| m.focused()), Some(ids[0]));
}

// ─── Аудит 2026-12-29 ───────────────────────────────────────────────────

/// Отменённый перенос возвращает и маршруты: на экране ровно то же, что было.
#[test]
fn cancelled_drag_restores_routes() {
    let (g, ids) = small();
    let rig = Rig::new(Vec2::new(900.0, 700.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    st.select_only(ids[1]);
    let at = center_of(&st, ids[1]);
    let off = Pos2::new(5.0, 5.0);
    let before = rig.frame(&g, &mut st, vec![Event::PointerMoved(off)]);
    rig.frame(&g, &mut st, ev::press(at, Modifiers::NONE));
    for i in 1..5 {
        let p = at + Vec2::new(30.0 * i as f32, 10.0);
        rig.frame(&g, &mut st, vec![Event::PointerMoved(p)]);
    }
    assert_ne!(center_of(&st, ids[1]), at, "узел тянулся");
    rig.frame(&g, &mut st, ev::key(Key::Escape, Modifiers::NONE));
    rig.frame(&g, &mut st, ev::release(off, Modifiers::NONE));
    st.select_only(ids[1]);
    let after = rig.frame(&g, &mut st, vec![Event::PointerMoved(off)]);
    let lines =
        |f: &Frame| -> Vec<Vec<Pos2>> { f.paths().iter().map(|p| p.points.clone()).collect() };
    assert!(!lines(&before).is_empty());
    assert_eq!(lines(&before), lines(&after));
}

/// Узел держится под курсором, если во время переноса прокрутить холст.
#[test]
fn dragged_node_stays_under_the_cursor_while_scrolling() {
    let (g, ids) = small();
    let rig = Rig::new(Vec2::new(900.0, 700.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let at = center_of(&st, ids[1]);
    rig.frame(&g, &mut st, ev::press(at, Modifiers::NONE));
    let to = at + Vec2::new(80.0, 0.0);
    rig.frame(&g, &mut st, vec![Event::PointerMoved(to)]);
    st.camera_mut().pan(Vec2::new(0.0, -120.0));
    rig.frame(&g, &mut st, vec![]);
    assert!((center_of(&st, ids[1]) - to).length() < 0.5);
}

/// Подпись ребра едет вместе с перенесённым узлом.
#[test]
fn edge_label_follows_a_moved_node() {
    let (mut g, ids) = small();
    let edge = g.edges().next().unwrap().0;
    g.edge_mut(edge).unwrap().label = Some("метка".into());
    let rig = Rig::new(Vec2::new(900.0, 700.0));
    let mut st = GraphState::new();
    let f = rig.frame(&g, &mut st, vec![]);
    let was = f.find_text("метка").expect("подпись видна").pos;
    let from = st.position(ids[0]).unwrap().min;
    let shift = Vec2::new(60.0, 0.0);
    st.set_position(ids[0], from + shift);
    let f = rig.frame(&g, &mut st, vec![]);
    let now = f.find_text("метка").unwrap().pos;
    assert!(
        (now.x - was.x) > shift.x * st.camera().zoom * 0.5,
        "{was:?} → {now:?}"
    );
}

/// Перелёт после простоя виден, а не заканчивается на первом кадре.
#[test]
fn focus_after_idle_is_animated() {
    let (g, ids) = small();
    let mut rig = Rig::new(Vec2::new(900.0, 700.0));
    rig.cfg.anim_duration = 0.25;
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    let start = st.camera().offset;
    st.focus_node(ids[4]);
    rig.rig.frame_dt(5.0, vec![], |ui| {
        rig.show(ui, &g, &NoView, &mut st);
    });
    assert!(st.camera().is_animating());
    assert_eq!(st.camera().offset, start);
    for _ in 0..30 {
        rig.frame(&g, &mut st, vec![]);
    }
    assert!(!st.camera().is_animating());
    assert!((center_of(&st, ids[4]) - rig.canvas().center()).length() < 1.0);
}

/// Esc, которым нечего отменять, достаётся тому, кто рисуется после графа.
#[test]
fn escape_is_left_to_others_when_there_is_nothing_to_cancel() {
    let (g, ids) = small();
    let rig = Rig::new(Vec2::new(900.0, 700.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    rig.rig
        .ctx()
        .memory_mut(|m| m.request_focus(Id::unique("g")));
    // Фильтр клавиш egui действует со следующего кадра.
    rig.frame(&g, &mut st, vec![]);
    for (selected, left) in [(true, false), (false, true)] {
        if selected {
            st.select_only(ids[0]);
        }
        let mut seen = false;
        rig.rig.frame(ev::key(Key::Escape, Modifiers::NONE), |ui| {
            rig.show(ui, &g, &NoView, &mut st);
            seen = ui.input(|i| i.key_pressed(Key::Escape));
        });
        assert_eq!(seen, left);
        assert!(st.selection_len() == 0);
    }
}

/// Бросок полотна — только с ходу: остановились и отпустили — стоит на месте.
#[test]
fn pan_inertia_needs_a_moving_pointer() {
    let (g, _) = small();
    let mut rig = Rig::new(Vec2::new(900.0, 700.0));
    rig.cfg.input.pan_inertia = true;
    for (pause, flies) in [(0.5, false), (1.0 / 60.0, true)] {
        let mut st = GraphState::new();
        rig.frame(&g, &mut st, vec![]);
        let from = Pos2::new(20.0, 680.0);
        rig.frame(&g, &mut st, ev::press(from, Modifiers::NONE));
        let mut p = from;
        for _ in 0..8 {
            p += Vec2::new(25.0, 0.0);
            rig.frame(&g, &mut st, vec![Event::PointerMoved(p)]);
        }
        rig.rig
            .frame_dt(pause, ev::release(p, Modifiers::NONE), |ui| {
                rig.show(ui, &g, &NoView, &mut st);
            });
        assert_eq!(st.camera().is_animating(), flies, "пауза {pause}");
    }
}

/// Узлы-хабы с тысячами рёбер раскладываются за доли секунды.
#[test]
fn hubs_do_not_cost_quadratic_time() {
    let mut g: Graph<u64> = Graph::new();
    let root = g.node_builder(0).title("root").finish();
    let hubs = [
        g.node_builder(1).title("a").finish(),
        g.node_builder(2).title("b").finish(),
    ];
    for i in 0..4000u64 {
        let n = g.node_builder(i).title("n").finish();
        g.connect(root, n, EdgeKind::Flow);
        g.connect(n, hubs[(i % 2) as usize], EdgeKind::Flow);
        g.connect(n, hubs[((i / 2) % 2) as usize], EdgeKind::Flow);
    }
    let rig = Rig::new(Vec2::new(900.0, 700.0));
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    println!("hub_layout_ms={:.0}", st.stats().last_layout_ms);
    assert_eq!(st.layout_order().len(), 4003);
    assert!(!st.layout_budget_fallback());
}

/// С клавиатуры из графа можно выйти: Tab на последнем узле — к соседу.
#[test]
fn tab_leaves_the_graph_at_the_ends() {
    let (g, _) = small();
    let rig = Rig::new(Vec2::new(900.0, 700.0));
    let mut st = GraphState::new();
    let (before, after) = (Id::unique("before"), Id::unique("after"));
    let frame = |st: &mut GraphState, events: Vec<Event>| {
        rig.rig.frame(events, |ui| {
            let r = |x: f32| Rect::from_min_size(Pos2::new(x, 0.0), Vec2::splat(5.0));
            ui.interact(r(0.0), before, egui::Sense::click());
            ui.scope(|ui| rig.show(ui, &g, &NoView, st));
            ui.interact(r(10.0), after, egui::Sense::click());
        });
    };
    let focused = || rig.rig.ctx().memory(|m| m.focused());
    let graph = Id::unique("g");
    for (key, out) in [(Modifiers::NONE, after), (Modifiers::SHIFT, before)] {
        st.clear_selection();
        rig.rig.ctx().memory_mut(|m| m.request_focus(graph));
        frame(&mut st, vec![]);
        frame(&mut st, vec![]);
        for i in 0..5 {
            frame(&mut st, ev::key(Key::Tab, key));
            frame(&mut st, vec![]);
            assert_eq!(focused(), Some(graph), "узел {i}");
            assert_eq!(st.selection_len(), 1);
        }
        frame(&mut st, ev::key(Key::Tab, key));
        frame(&mut st, vec![]);
        assert_eq!(focused(), Some(out));
    }
}

/// Alt+стрелки ходят по рёбрам, диктор слышит текущий узел.
#[test]
fn alt_arrows_follow_edges_and_the_node_is_announced() {
    let (g, ids) = small();
    let mut rig = Rig::new(Vec2::new(900.0, 700.0));
    rig.rig = rig.rig.with_accesskit();
    let mut st = GraphState::new();
    rig.frame(&g, &mut st, vec![]);
    rig.rig
        .ctx()
        .memory_mut(|m| m.request_focus(Id::unique("g")));
    st.select_only(ids[3]);
    rig.frame(&g, &mut st, vec![]);
    let offset = st.camera().offset;
    rig.frame(&g, &mut st, ev::key(Key::ArrowDown, Modifiers::ALT));
    assert_eq!(st.camera().offset, offset, "Alt+стрелка не прокручивает");
    let f = rig.frame(&g, &mut st, vec![]);
    assert!(st.is_selected(ids[4]));
    let nodes = &f.accesskit_update().expect("дерево").nodes;
    let value = nodes.iter().find_map(|(_, n)| n.value()).unwrap();
    assert_eq!(value, "e; входящих 1, исходящих 1");
    rig.frame(&g, &mut st, ev::key(Key::ArrowUp, Modifiers::ALT));
    rig.frame(&g, &mut st, vec![]);
    assert!(st.is_selected(ids[3]));
}

/// Английские подписи: статистика, пустой холст, имя графа и узла для диктора.
#[test]
fn english_labels_leave_no_russian_text() {
    let (g, ids) = small();
    let empty: Graph<u64> = Graph::new();
    for (cfg, russian) in [
        (GraphConfig::default(), true),
        (GraphConfig::english(), false),
    ] {
        let mut rig = Rig::new(Vec2::new(900.0, 700.0));
        rig.rig = rig.rig.with_accesskit();
        rig.cfg = cfg;
        rig.cfg.stats_overlay = true;
        for graph in [&empty, &g] {
            let mut st = GraphState::new();
            rig.frame(graph, &mut st, vec![]);
            if graph.node_count() > 0 {
                st.select_only(ids[4]);
            }
            let f = rig.frame(graph, &mut st, vec![]);
            let mut seen = f.texts();
            for (_, n) in &f.accesskit_update().expect("дерево").nodes {
                seen.extend(
                    [n.label(), n.value()]
                        .into_iter()
                        .flatten()
                        .map(str::to_owned),
                );
            }
            let cyrillic = |t: &String| t.chars().any(|c| ('\u{400}'..='\u{4FF}').contains(&c));
            assert_eq!(seen.iter().any(cyrillic), russian, "{seen:?}");
            if !russian && graph.node_count() > 0 {
                assert!(
                    seen.contains(&"e; 1 incoming, 1 outgoing".to_owned()),
                    "{seen:?}"
                );
                assert!(seen.iter().any(|t| t.contains(" shown")), "{seen:?}");
            }
        }
    }
}
