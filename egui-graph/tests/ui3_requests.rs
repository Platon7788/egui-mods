//! Заявки VectRE UI-3 №3–4: `copy_text` / `request_copy` и
//! `GraphState::layout_budget_fallback`.
use egui::{Color32, Event, Id};
use egui_graph::{
    CopyRejection, EdgeKind, Graph, GraphConfig, GraphCopyLimits, GraphEvents, GraphState,
    GraphTheme, copy_text, graph_view,
};
use egui_test_rig::Rig;

fn config() -> GraphConfig {
    let mut cfg = GraphConfig::default();
    cfg.input.auto_focus = false;
    cfg.minimap.show = false;
    cfg.animate_layout = false;
    cfg
}

fn show(
    rig: &Rig,
    graph: &Graph<()>,
    cfg: &GraphConfig,
    state: &mut GraphState,
    events: Vec<Event>,
) -> (egui_test_rig::FrameOutput, GraphEvents) {
    let mut result = GraphEvents::default();
    let out = rig.frame(events, |ui| {
        result = graph_view(
            ui,
            Id::unique("ui3"),
            graph,
            cfg,
            &GraphTheme::dark(),
            state,
        );
    });
    (out, result)
}

/// Граф `a → b`; тела из одной-двух строк.
fn small_graph() -> (Graph<()>, egui_graph::NodeId, egui_graph::NodeId) {
    let mut g = Graph::<()>::new();
    let a = g
        .node_builder(())
        .title("α")
        .subtitle("σ")
        .body(|b| {
            b.line(0).mono("λ", Color32::WHITE);
            b.line(1).mono("x", Color32::WHITE);
        })
        .finish();
    let b = g.node_builder(()).title("Б").finish();
    g.connect(a, b, EdgeKind::Flow);
    (g, a, b)
}

#[test]
fn copy_text_is_the_ctrl_c_path() {
    let rig = Rig::new([800.0, 600.0]).warmed_up();
    let (graph, a, b) = small_graph();
    let mut cfg = config();
    let mut state = GraphState::new();
    // До первого кадра порядка раскладки нет — порядок по id, а не пустая
    // строка, неотличимая от «нечего копировать».
    state.select(a);
    assert_eq!(
        copy_text(&graph, &state, &cfg).as_deref(),
        Ok("α  ; σ
λ
x
")
    );
    show(&rig, &graph, &cfg, &mut state, vec![]);
    state.select(b);
    let want = "α  ; σ\nλ\nx\n\nБ\n\n";
    let text = copy_text(&graph, &state, &cfg).unwrap();
    assert_eq!(text, want);
    // Ровно то же, что кладёт в буфер Ctrl+C.
    rig.ctx().memory_mut(|m| m.request_focus(Id::unique("ui3")));
    let (out, _) = show(&rig, &graph, &cfg, &mut state, vec![Event::Copy]);
    assert_eq!(out.copied_text().as_deref(), Some(want));
    // Пустое выделение — пустой текст.
    state.clear_selection();
    assert_eq!(copy_text(&graph, &state, &cfg), Ok(String::new()));
    // Бюджет: те же отказы, что у Ctrl+C.
    state.select(a);
    state.select(b);
    cfg.copy_limits = GraphCopyLimits {
        max_nodes: 2,
        max_bytes: want.len() - 1,
    };
    assert_eq!(
        copy_text(&graph, &state, &cfg),
        Err(CopyRejection::ByteLimit)
    );
    cfg.copy_limits = GraphCopyLimits {
        max_nodes: 1,
        max_bytes: usize::MAX,
    };
    assert_eq!(
        copy_text(&graph, &state, &cfg),
        Err(CopyRejection::NodeLimit)
    );
    cfg.copy_limits = GraphCopyLimits {
        max_nodes: 2,
        max_bytes: want.len(),
    };
    assert_eq!(copy_text(&graph, &state, &cfg).as_deref(), Ok(want));
}

#[test]
fn request_copy_writes_clipboard_once_without_focus() {
    let rig = Rig::new([800.0, 600.0]).warmed_up();
    let (graph, a, b) = small_graph();
    let mut cfg = config();
    // Не зависит ни от фокуса, ни от флага Ctrl+C.
    cfg.input.copy_to_clipboard = false;
    let mut state = GraphState::new();
    show(&rig, &graph, &cfg, &mut state, vec![]);
    state.select(a);
    state.select(b);
    state.request_copy();
    let (out, ev) = show(&rig, &graph, &cfg, &mut state, vec![]);
    assert_eq!(out.copied_text().as_deref(), Some("α  ; σ\nλ\nx\n\nБ\n\n"));
    assert_eq!(ev.copy_rejected, None);
    // Одноразовый запрос.
    let (out, _) = show(&rig, &graph, &cfg, &mut state, vec![]);
    assert!(out.copied_text().is_none());
    // Отказ по бюджету — событие, буфер не тронут.
    cfg.copy_limits.max_nodes = 1;
    state.request_copy();
    let (out, ev) = show(&rig, &graph, &cfg, &mut state, vec![]);
    assert!(out.copied_text().is_none());
    assert_eq!(ev.copy_rejected, Some(CopyRejection::NodeLimit));
    assert!(state.is_selected(a) && state.is_selected(b));
    // Без выделения ничего не копируется.
    state.clear_selection();
    state.request_copy();
    let (out, ev) = show(&rig, &graph, &cfg, &mut state, vec![]);
    assert!(out.copied_text().is_none() && ev.copy_rejected.is_none());
}

/// Цепочка с рёбрами из первого узла во все: у каждой цели свой внешний канал,
/// и суммарная длина каналов превышает предел.
fn heavy_graph() -> Graph<()> {
    let n = 12_000;
    let mut g = Graph::<()>::new();
    let ids: Vec<_> = (0..n)
        .map(|i| g.node_builder(()).title(format!("n{i}")).finish())
        .collect();
    for i in 0..n - 1 {
        g.connect(ids[i], ids[i + 1], EdgeKind::Flow);
    }
    for i in 2..n {
        g.connect(ids[0], ids[i], EdgeKind::Flow);
    }
    g
}

#[test]
fn layout_budget_fallback_persists_until_next_layout() {
    let rig = Rig::new([800.0, 600.0]).warmed_up();
    let mut cfg = config();
    cfg.background_layout = None;
    let mut state = GraphState::new();
    assert!(!state.layout_budget_fallback(), "до первой раскладки");
    let mut graph = heavy_graph();
    let (_, ev) = show(&rig, &graph, &cfg, &mut state, vec![]);
    assert!(ev.layout_rebuilt && ev.layout_budget_exceeded);
    assert!(state.layout_budget_fallback());
    // Событие — одного кадра, состояние — держится.
    for _ in 0..3 {
        let (_, ev) = show(&rig, &graph, &cfg, &mut state, vec![]);
        assert!(!ev.layout_budget_exceeded && !ev.layout_rebuilt);
        assert!(state.layout_budget_fallback());
    }
    // Новая раскладка без превышения снимает флаг.
    graph.clear();
    let a = graph.node_builder(()).title("a").finish();
    let b = graph.node_builder(()).title("b").finish();
    graph.connect(a, b, EdgeKind::Flow);
    let (_, ev) = show(&rig, &graph, &cfg, &mut state, vec![]);
    assert!(ev.layout_rebuilt && !ev.layout_budget_exceeded);
    assert!(!state.layout_budget_fallback());
}

// ─── Ревью: пустой результат неотличим от «нечего копировать» ────────────

#[test]
fn copy_text_before_first_frame_falls_back_to_id_order() {
    let (graph, a, b) = small_graph();
    let cfg = config();
    let mut state = GraphState::new();
    // Выбор в обратном порядке: результат по id, а не по порядку выбора.
    state.select(b);
    state.select(a);
    let text = copy_text(&graph, &state, &cfg).unwrap();
    assert_eq!(text, "α  ; σ\nλ\nx\n\nБ\n\n");
    assert!(!text.is_empty());
}

#[test]
fn copy_text_appends_nodes_missing_from_layout_order() {
    let rig = Rig::new([800.0, 600.0]).warmed_up();
    let (mut graph, a, b) = small_graph();
    let cfg = config();
    let mut state = GraphState::new();
    show(&rig, &graph, &cfg, &mut state, vec![]);
    // Узел появился после последнего кадра: в раскладке его ещё нет.
    let c = graph.node_builder(()).title("В").finish();
    state.select(a);
    state.select(b);
    state.select(c);
    let text = copy_text(&graph, &state, &cfg).unwrap();
    assert_eq!(text, "α  ; σ\nλ\nx\n\nБ\n\n\nВ\n\n");
}

#[test]
fn request_copy_never_writes_an_empty_string_to_the_clipboard() {
    let rig = Rig::new([800.0, 600.0]).warmed_up();
    let (graph, _a, _b) = small_graph();
    // Узел чужого графа: в `graph` его нет — копировать нечего.
    let mut other = Graph::<()>::new();
    let ids: Vec<_> = (0..5)
        .map(|i| other.node_builder(()).title(format!("n{i}")).finish())
        .collect();
    let cfg = config();
    let mut state = GraphState::new();
    show(&rig, &graph, &cfg, &mut state, vec![]);
    state.select(ids[4]);
    let text = copy_text(&graph, &state, &cfg).unwrap();
    assert!(text.is_empty(), "{text:?}");
    state.request_copy();
    let (out, ev) = show(&rig, &graph, &cfg, &mut state, vec![]);
    assert!(
        out.copied_text().is_none(),
        "пустая строка затёрла бы буфер"
    );
    assert_eq!(ev.copy_rejected, None);
}
