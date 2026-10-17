//! G03: cache cohort, текущие границы и semantic Copy.
use egui::{Color32, Event, Id, Pos2, Vec2};
use egui_graph::config::{GridStyle, LayoutKind};
use egui_graph::{
    Graph, GraphConfig, GraphState, GraphTheme, GraphView, Hint, Node, NodeId, graph_view_with,
};
use egui_test_rig::{FrameOutput, Rig};
use std::cell::Cell;

struct Hints {
    calls: Cell<usize>,
}
impl GraphView<()> for Hints {
    fn hint(&self, node: &Node<()>, _: Option<usize>, out: &mut Hint) -> bool {
        self.calls.set(self.calls.get() + 1);
        let mut text = node.title.to_string();
        node.body.plain_text(&mut text);
        out.text(text);
        true
    }
}
fn config() -> GraphConfig {
    let mut c = GraphConfig::default();
    c.layout.kind = LayoutKind::Manual;
    c.grid = GridStyle::None;
    c.minimap.show = false;
    c.animate_layout = false;
    c.anim_duration = 0.0;
    c.tooltip_delay = 0.0;
    c.input.auto_focus = false;
    c
}
fn frame(
    rig: &Rig,
    graph: &Graph<()>,
    view: &Hints,
    cfg: &GraphConfig,
    state: &mut GraphState,
    events: Vec<Event>,
) -> FrameOutput {
    rig.frame(events, |ui| {
        let _ = graph_view_with(
            ui,
            Id::unique("g03"),
            graph,
            view,
            cfg,
            &GraphTheme::dark(),
            state,
        );
    })
}
fn seed() -> (Rig, Graph<()>, NodeId, Hints, GraphConfig, GraphState) {
    let rig = Rig::new([800.0, 600.0]).warmed_up();
    let mut graph = Graph::new();
    let id = graph.node_builder(()).title("old-hint").finish();
    graph.node_mut(id).unwrap().pos = Some(Pos2::new(40.0, 40.0));
    let view = Hints {
        calls: Cell::new(0),
    };
    let cfg = config();
    let mut state = GraphState::new();
    frame(&rig, &graph, &view, &cfg, &mut state, vec![]);
    state.camera_mut().set(Vec2::ZERO, 1.0);
    frame(&rig, &graph, &view, &cfg, &mut state, vec![]);
    (rig, graph, id, view, cfg, state)
}
fn hover(
    rig: &Rig,
    graph: &Graph<()>,
    id: NodeId,
    view: &Hints,
    cfg: &GraphConfig,
    state: &mut GraphState,
) {
    let p = state.graph_to_screen(state.position(id).unwrap().min + Vec2::new(20.0, 8.0));
    assert!(state.canvas().contains(p));
    frame(rig, graph, view, cfg, state, vec![Event::PointerMoved(p)]);
    assert_eq!(state.hovered(), Some(id));
    assert!(view.calls.get() > 0);
}

#[test]
fn hint_refreshes_on_content_revision_without_pointer_motion() {
    let (rig, mut graph, id, view, cfg, mut state) = seed();
    hover(&rig, &graph, id, &view, &cfg, &mut state);
    let before = view.calls.get();
    frame(&rig, &graph, &view, &cfg, &mut state, vec![]);
    assert_eq!(view.calls.get(), before, "idle does not refetch");
    let version = graph.version();
    graph
        .node_body_mut(id)
        .unwrap()
        .line(0)
        .mono("fresh-body", Color32::WHITE);
    assert_eq!(graph.version(), version);
    frame(&rig, &graph, &view, &cfg, &mut state, vec![]);
    assert_eq!(state.hovered(), Some(id));
    assert_eq!(view.calls.get(), before + 1);
}

#[test]
fn hint_refreshes_on_graph_instance_with_aliased_node_id() {
    let (rig, graph, id, view, cfg, mut state) = seed();
    hover(&rig, &graph, id, &view, &cfg, &mut state);
    let before = view.calls.get();
    let mut replacement = Graph::new();
    let new_id = replacement.node_builder(()).title("new-hint").finish();
    replacement.node_mut(new_id).unwrap().pos = Some(Pos2::new(40.0, 40.0));
    assert_eq!(new_id, id);
    frame(&rig, &replacement, &view, &cfg, &mut state, vec![]);
    assert_eq!(state.hovered(), Some(id));
    assert_eq!(view.calls.get(), before + 1);
}

#[test]
fn manual_position_updates_bounds_before_fit() {
    let (rig, graph, id, view, cfg, mut state) = seed();
    state.set_position(id, Pos2::new(2000.0, 1800.0));
    let actual = state.position(id).unwrap();
    assert!(state.layout_bounds().unwrap().contains_rect(actual));
    state.fit_all();
    frame(&rig, &graph, &view, &cfg, &mut state, vec![]);
    let center = state.graph_to_screen(actual.center());
    assert!(state.canvas().contains(center), "fit uses relocated node");
}

#[test]
fn manual_content_growth_preserves_position_but_structural_position_change_wins() {
    let (rig, mut graph, id, view, cfg, mut state) = seed();
    let requested = Pos2::new(2000.0, 1800.0);
    state.set_position(id, requested);
    let height = state.position(id).unwrap().height();
    let version = graph.version();
    graph
        .node_body_mut(id)
        .unwrap()
        .line(0)
        .mono("growth", Color32::WHITE);
    assert_eq!(graph.version(), version);
    frame(&rig, &graph, &view, &cfg, &mut state, vec![]);
    assert!(
        state.position(id).unwrap().height() > height,
        "content really remeasured"
    );
    assert_eq!(
        state.position(id).unwrap().min,
        requested,
        "same-cohort content growth preserves owned position"
    );
    let fresh = Pos2::new(90.0, 110.0);
    graph.node_mut(id).unwrap().pos = Some(fresh);
    assert_ne!(graph.version(), version);
    frame(&rig, &graph, &view, &cfg, &mut state, vec![]);
    assert_eq!(
        state.position(id).unwrap().min,
        fresh,
        "structural source revision owns new geometry"
    );
}

#[test]
fn native_copy_is_one_command_for_focused_selection() {
    let (rig, graph, id, view, cfg, mut state) = seed();
    state.select_only(id);
    rig.ctx()
        .memory_mut(|memory| memory.request_focus(Id::unique("g03")));
    let out = frame(
        &rig,
        &graph,
        &view,
        &cfg,
        &mut state,
        vec![Event::Copy, Event::Copy],
    );
    assert_eq!(out.copied_text().as_deref(), Some("old-hint\n\n"));
    assert!(
        frame(&rig, &graph, &view, &cfg, &mut state, vec![])
            .copied_text()
            .is_none()
    );
}
