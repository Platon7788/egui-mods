//! G01: настоящие кадры общего Rig; без локального RawInput-loop.
use egui::{Event, Id, Modifiers, PointerButton, Pos2, Rect, Sense, Vec2};
use egui_graph::config::{GridStyle, LayoutKind};
use egui_graph::{
    Graph, GraphConfig, GraphEvents, GraphState, GraphTheme, GraphView, Node, NodeId,
    graph_view_with,
};
use egui_test_rig::{Rig, ev};
use std::cell::Cell;

struct Policy {
    forbidden: Cell<Option<u64>>,
}
impl GraphView<u64> for Policy {
    fn can_move(&self, node: &Node<u64>) -> bool {
        self.forbidden.get() != Some(node.payload)
    }
}

fn config() -> GraphConfig {
    let mut cfg = GraphConfig::default();
    cfg.layout.kind = LayoutKind::Manual;
    cfg.animate_layout = false;
    cfg.anim_duration = 0.0;
    cfg.zoom_smoothing = 0.0;
    cfg.input.auto_focus = false;
    cfg.input.node_drag = true;
    cfg.minimap.show = false;
    cfg.grid = GridStyle::None;
    cfg
}

fn frame(
    rig: &Rig,
    graph: &Graph<u64>,
    policy: &Policy,
    cfg: &GraphConfig,
    state: &mut GraphState,
    events: Vec<Event>,
) -> GraphEvents {
    let mut result = GraphEvents::default();
    rig.frame(events, |ui| {
        result = graph_view_with(
            ui,
            Id::unique("g01"),
            graph,
            policy,
            cfg,
            &GraphTheme::dark(),
            state,
        )
    });
    result
}

fn seed() -> (
    Rig,
    Graph<u64>,
    [NodeId; 2],
    Policy,
    GraphConfig,
    GraphState,
) {
    let rig = Rig::new([800.0, 600.0]).warmed_up();
    let mut graph = Graph::new();
    let a = graph.node_builder(1).title("first").finish();
    let b = graph.node_builder(2).title("second").finish();
    graph.node_mut(a).unwrap().pos = Some(Pos2::new(40.0, 40.0));
    graph.node_mut(b).unwrap().pos = Some(Pos2::new(240.0, 40.0));
    let policy = Policy {
        forbidden: Cell::new(None),
    };
    let cfg = config();
    let mut state = GraphState::new();
    frame(&rig, &graph, &policy, &cfg, &mut state, vec![]);
    state.camera_mut().set(Vec2::ZERO, 1.0);
    for _ in 0..3 {
        frame(&rig, &graph, &policy, &cfg, &mut state, vec![]);
    }
    (rig, graph, [a, b], policy, cfg, state)
}

fn begin(
    rig: &Rig,
    graph: &Graph<u64>,
    policy: &Policy,
    cfg: &GraphConfig,
    state: &mut GraphState,
    node: NodeId,
) -> (Pos2, Pos2) {
    let original = state.position(node).unwrap().min;
    let press = state.graph_to_screen(original + Vec2::new(20.0, 8.0));
    assert!(state.canvas().contains(press));
    frame(
        rig,
        graph,
        policy,
        cfg,
        state,
        ev::press(press, Modifiers::NONE),
    );
    frame(
        rig,
        graph,
        policy,
        cfg,
        state,
        vec![Event::PointerMoved(press + Vec2::new(20.0, 0.0))],
    );
    assert!(
        state.position(node).unwrap().min.x > original.x,
        "жест действительно начат"
    );
    (original, press)
}

#[test]
fn node_release_uses_release_position_before_later_hover() {
    let (rig, graph, [a, _], policy, cfg, mut state) = seed();
    let (original, press) = begin(&rig, &graph, &policy, &cfg, &mut state, a);
    let mut events = ev::release(press + Vec2::new(90.0, 25.0), Modifiers::NONE);
    events.push(Event::PointerMoved(press + Vec2::new(250.0, 100.0)));
    let out = frame(&rig, &graph, &policy, &cfg, &mut state, events);
    assert_eq!(
        state.position(a).unwrap().min,
        original + Vec2::new(90.0, 25.0)
    );
    assert_eq!(
        out.node_moved.as_slice(),
        &[(a, original + Vec2::new(90.0, 25.0))]
    );
    assert!(
        frame(&rig, &graph, &policy, &cfg, &mut state, vec![])
            .node_moved
            .is_empty()
    );
}

#[test]
fn selected_readonly_member_never_moves_with_editable_node() {
    let (rig, graph, [a, b], policy, cfg, mut state) = seed();
    state.select(a);
    state.select(b);
    policy.forbidden.set(Some(2));
    let other = state.position(b).unwrap();
    let (_, press) = begin(&rig, &graph, &policy, &cfg, &mut state, a);
    let out = frame(
        &rig,
        &graph,
        &policy,
        &cfg,
        &mut state,
        ev::release(press + Vec2::new(80.0, 0.0), Modifiers::NONE),
    );
    assert_eq!(state.position(b), Some(other));
    assert_eq!(out.node_moved.len(), 1);
    assert_eq!(out.node_moved[0].0, a);
    assert!(state.is_selected(b));
}

#[test]
fn deleted_drag_member_cannot_write_recycled_slot() {
    let (rig, mut graph, [a, _], policy, cfg, mut state) = seed();
    let (_, press) = begin(&rig, &graph, &policy, &cfg, &mut state, a);
    graph.remove_node(a).unwrap();
    let replacement = graph.node_builder(3).title("replacement").finish();
    graph.node_mut(replacement).unwrap().pos = Some(Pos2::new(340.0, 140.0));
    assert_eq!(a.slot(), replacement.slot());
    assert_ne!(a, replacement);
    frame(
        &rig,
        &graph,
        &policy,
        &cfg,
        &mut state,
        vec![Event::PointerMoved(press + Vec2::new(70.0, 0.0))],
    );
    assert_eq!(
        state.position(replacement).unwrap().min,
        Pos2::new(340.0, 140.0)
    );
    let out = frame(
        &rig,
        &graph,
        &policy,
        &cfg,
        &mut state,
        ev::release(press + Vec2::new(90.0, 0.0), Modifiers::NONE),
    );
    assert!(out.node_moved.is_empty());
}

#[test]
fn graph_instance_replacement_cancels_old_drag() {
    let (rig, graph, [a, _], policy, cfg, mut state) = seed();
    let (_, press) = begin(&rig, &graph, &policy, &cfg, &mut state, a);
    let mut replacement = Graph::new();
    let fresh = replacement.node_builder(3).title("fresh graph").finish();
    replacement.node_mut(fresh).unwrap().pos = Some(Pos2::new(340.0, 140.0));
    assert_eq!(
        a, fresh,
        "разные экземпляры могут иметь одинаковые generational IDs"
    );
    assert_ne!(graph.instance_id(), replacement.instance_id());
    frame(
        &rig,
        &replacement,
        &policy,
        &cfg,
        &mut state,
        vec![Event::PointerMoved(press + Vec2::new(70.0, 0.0))],
    );
    assert_eq!(state.position(fresh).unwrap().min, Pos2::new(340.0, 140.0));
    assert!(
        frame(
            &rig,
            &replacement,
            &policy,
            &cfg,
            &mut state,
            ev::release(press + Vec2::new(90.0, 0.0), Modifiers::NONE)
        )
        .node_moved
        .is_empty()
    );
}

#[test]
fn revoked_move_permission_cancels_without_success() {
    let (rig, graph, [a, _], policy, cfg, mut state) = seed();
    let (original, press) = begin(&rig, &graph, &policy, &cfg, &mut state, a);
    policy.forbidden.set(Some(1));
    frame(
        &rig,
        &graph,
        &policy,
        &cfg,
        &mut state,
        vec![Event::PointerMoved(press + Vec2::new(70.0, 0.0))],
    );
    assert_eq!(state.position(a).unwrap().min, original);
    assert!(
        frame(
            &rig,
            &graph,
            &policy,
            &cfg,
            &mut state,
            ev::release(press + Vec2::new(90.0, 0.0), Modifiers::NONE)
        )
        .node_moved
        .is_empty()
    );
}

#[test]
fn native_focus_loss_cancels_owned_drag_without_completion() {
    let (rig, graph, [a, _], policy, cfg, mut state) = seed();
    let (original, press) = begin(&rig, &graph, &policy, &cfg, &mut state, a);
    rig.set_focused(false);
    let out = frame(
        &rig,
        &graph,
        &policy,
        &cfg,
        &mut state,
        vec![Event::PointerMoved(press + Vec2::new(70.0, 0.0))],
    );
    assert!(out.node_moved.is_empty());
    assert_eq!(state.position(a).unwrap().min, original);
    rig.set_focused(true);
    assert!(
        frame(
            &rig,
            &graph,
            &policy,
            &cfg,
            &mut state,
            ev::release(press + Vec2::new(90.0, 0.0), Modifiers::NONE)
        )
        .node_moved
        .is_empty()
    );
}

#[test]
fn ui_focus_handoff_cancels_drag_without_stealing_focus() {
    let (rig, graph, [a, _], policy, cfg, mut state) = seed();
    let (original, press) = begin(&rig, &graph, &policy, &cfg, &mut state, a);
    let foreign = Id::unique("foreign-focus");
    rig.ctx().memory_mut(|m| m.request_focus(foreign));
    rig.frame(
        vec![Event::PointerMoved(press + Vec2::new(70.0, 0.0))],
        |ui| {
            ui.interact(
                Rect::from_min_size(Pos2::ZERO, Vec2::splat(10.0)),
                foreign,
                Sense::click(),
            );
            let _ = graph_view_with(
                ui,
                Id::unique("g01"),
                &graph,
                &policy,
                &cfg,
                &GraphTheme::dark(),
                &mut state,
            );
        },
    );
    assert!(rig.ctx().memory(|m| m.has_focus(foreign)));
    assert_eq!(state.position(a).unwrap().min, original);
    assert!(
        frame(
            &rig,
            &graph,
            &policy,
            &cfg,
            &mut state,
            ev::release(press + Vec2::new(90.0, 0.0), Modifiers::NONE)
        )
        .node_moved
        .is_empty()
    );
}

#[test]
fn secondary_release_does_not_complete_primary_node_drag() {
    let (rig, graph, [a, _], policy, cfg, mut state) = seed();
    let (_, press) = begin(&rig, &graph, &policy, &cfg, &mut state, a);
    let out = frame(
        &rig,
        &graph,
        &policy,
        &cfg,
        &mut state,
        vec![Event::PointerButton {
            pos: press + Vec2::new(35.0, 0.0),
            button: PointerButton::Secondary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(out.node_moved.is_empty());
    let out = frame(
        &rig,
        &graph,
        &policy,
        &cfg,
        &mut state,
        ev::release(press + Vec2::new(90.0, 0.0), Modifiers::NONE),
    );
    assert_eq!(out.node_moved.len(), 1);
    assert_eq!(out.node_moved[0].0, a);
}

#[test]
fn body_content_revision_preserves_same_identity_gesture() {
    let (rig, mut graph, [a, _], policy, cfg, mut state) = seed();
    let (original, press) = begin(&rig, &graph, &policy, &cfg, &mut state, a);
    let layout_version = graph.version();
    graph
        .node_body_mut(a)
        .unwrap()
        .line(0)
        .mono("content", egui::Color32::WHITE);
    assert_eq!(graph.version(), layout_version);
    let out = frame(
        &rig,
        &graph,
        &policy,
        &cfg,
        &mut state,
        ev::release(press + Vec2::new(90.0, 0.0), Modifiers::NONE),
    );
    assert_eq!(
        state.position(a).unwrap().min,
        original + Vec2::new(90.0, 0.0)
    );
    assert_eq!(
        out.node_moved.as_slice(),
        &[(a, original + Vec2::new(90.0, 0.0))]
    );
}

#[test]
fn disabling_node_drag_cancels_without_later_completion() {
    let (rig, graph, [a, _], policy, mut cfg, mut state) = seed();
    let (original, press) = begin(&rig, &graph, &policy, &cfg, &mut state, a);
    cfg.input.node_drag = false;
    frame(
        &rig,
        &graph,
        &policy,
        &cfg,
        &mut state,
        vec![Event::PointerMoved(press + Vec2::new(70.0, 0.0))],
    );
    assert_eq!(state.position(a).unwrap().min, original);
    assert!(
        frame(
            &rig,
            &graph,
            &policy,
            &cfg,
            &mut state,
            ev::release(press + Vec2::new(90.0, 0.0), Modifiers::NONE)
        )
        .node_moved
        .is_empty()
    );
}

#[test]
fn changing_selection_does_not_add_new_drag_members() {
    let (rig, graph, [a, b], policy, cfg, mut state) = seed();
    let other = state.position(b).unwrap();
    let (original, press) = begin(&rig, &graph, &policy, &cfg, &mut state, a);
    state.select(b);
    let out = frame(
        &rig,
        &graph,
        &policy,
        &cfg,
        &mut state,
        ev::release(press + Vec2::new(90.0, 0.0), Modifiers::NONE),
    );
    assert_eq!(state.position(b), Some(other));
    assert_eq!(
        out.node_moved.as_slice(),
        &[(a, original + Vec2::new(90.0, 0.0))]
    );
}

#[test]
fn release_then_pointer_gone_finishes_at_release_position() {
    let (rig, graph, [a, _], policy, cfg, mut state) = seed();
    let (original, press) = begin(&rig, &graph, &policy, &cfg, &mut state, a);
    let mut input = ev::release(press + Vec2::new(90.0, 0.0), Modifiers::NONE);
    input.push(Event::PointerGone);
    let out = frame(&rig, &graph, &policy, &cfg, &mut state, input);
    assert_eq!(
        state.position(a).unwrap().min,
        original + Vec2::new(90.0, 0.0)
    );
    assert_eq!(
        out.node_moved.as_slice(),
        &[(a, original + Vec2::new(90.0, 0.0))]
    );
    assert!(
        frame(&rig, &graph, &policy, &cfg, &mut state, vec![])
            .node_moved
            .is_empty()
    );
}

#[test]
fn explicit_egui_drag_ownership_loss_cancels_without_completion() {
    let (rig, graph, [a, _], policy, cfg, mut state) = seed();
    let (original, press) = begin(&rig, &graph, &policy, &cfg, &mut state, a);
    assert_eq!(rig.ctx().dragged_id(), Some(Id::unique("g01")));
    rig.ctx().stop_dragging();
    frame(
        &rig,
        &graph,
        &policy,
        &cfg,
        &mut state,
        vec![Event::PointerMoved(press + Vec2::new(70.0, 0.0))],
    );
    assert_eq!(state.position(a).unwrap().min, original);
    let held = frame(
        &rig,
        &graph,
        &policy,
        &cfg,
        &mut state,
        vec![Event::PointerMoved(press + Vec2::new(80.0, 0.0))],
    );
    assert_eq!(state.position(a).unwrap().min, original);
    assert!(held.node_moved.is_empty());
    assert!(
        frame(
            &rig,
            &graph,
            &policy,
            &cfg,
            &mut state,
            ev::release(press + Vec2::new(90.0, 0.0), Modifiers::NONE)
        )
        .node_moved
        .is_empty()
    );
}
#[test]
fn explicit_stop_immediately_before_release_rolls_back_without_completion() {
    let (
        reference_rig,
        reference_graph,
        [reference_node, _],
        reference_policy,
        reference_cfg,
        mut reference_state,
    ) = seed();
    let (reference_original, reference_press) = begin(
        &reference_rig,
        &reference_graph,
        &reference_policy,
        &reference_cfg,
        &mut reference_state,
        reference_node,
    );
    let ordinary = frame(
        &reference_rig,
        &reference_graph,
        &reference_policy,
        &reference_cfg,
        &mut reference_state,
        ev::release(reference_press + Vec2::new(90.0, 0.0), Modifiers::NONE),
    );
    assert_eq!(
        ordinary.node_moved.as_slice(),
        &[(reference_node, reference_original + Vec2::new(90.0, 0.0))]
    );
    let (rig, graph, [node, _], policy, cfg, mut state) = seed();
    let (original, press) = begin(&rig, &graph, &policy, &cfg, &mut state, node);
    assert_eq!(rig.ctx().dragged_id(), Some(Id::unique("g01")));
    rig.ctx().stop_dragging();
    let cancelled = frame(
        &rig,
        &graph,
        &policy,
        &cfg,
        &mut state,
        ev::release(press + Vec2::new(90.0, 0.0), Modifiers::NONE),
    );
    assert!(cancelled.node_moved.is_empty());
    assert_eq!(state.position(node).unwrap().min, original);
    assert!(
        frame(&rig, &graph, &policy, &cfg, &mut state, vec![])
            .node_moved
            .is_empty()
    );
    assert_eq!(state.position(node).unwrap().min, original);
}

/// Внутри сдвинутого и увеличенного слоя (`egui::Scene`) наведение, перенос
/// узла и прокрутка идут за указателем, как в обычном окне.
#[test]
fn pointer_follows_the_transform_of_the_layer() {
    let mut g: Graph<u64> = Graph::new();
    let a = g.node_builder(1).title("a").finish();
    g.node_mut(a).unwrap().pos = Some(Pos2::new(40.0, 40.0));
    let mut cfg = GraphConfig::default();
    cfg.layout.kind = egui_graph::config::LayoutKind::Manual;
    cfg.input.node_drag = true;
    cfg.input.pan_inertia = false;
    cfg.animate_layout = false;
    cfg.minimap.show = false;
    let theme = egui_graph::GraphTheme::dark();
    let mut st = egui_graph::GraphState::new();
    let rig = egui_test_rig::Rig::new([900.0, 700.0]).warmed_up();
    let to_global = egui::emath::TSTransform::new(egui::vec2(120.0, 60.0), 2.0);
    let layer = egui::LayerId::new(egui::Order::Middle, Id::unique("scaled"));
    let frame = |st: &mut egui_graph::GraphState, events: Vec<Event>| {
        rig.frame(events, |ui| {
            ui.ctx().set_transform_layer(layer, to_global);
            egui::Area::new(Id::unique("scaled"))
                .order(egui::Order::Middle)
                .fixed_pos(Pos2::ZERO)
                .constrain(false)
                .show(ui.ctx(), |ui| {
                    ui.set_min_size(egui::vec2(380.0, 300.0));
                    ui.allocate_ui(egui::vec2(380.0, 300.0), |ui| {
                        let _ = egui_graph::graph_view(ui, Id::unique("g"), &g, &cfg, &theme, st);
                    });
                });
        });
    };
    for _ in 0..3 {
        frame(&mut st, vec![]);
    }
    st.camera_mut().set(egui::Vec2::ZERO, 1.0);
    frame(&mut st, vec![]);
    let node = st.position(a).unwrap();
    let screen = |st: &egui_graph::GraphState, p: Pos2| {
        to_global
            * (st
                .camera()
                .to_screen(Rect::from_min_size(Pos2::ZERO, egui::Vec2::ZERO), p))
    };
    let at = screen(&st, node.center());
    frame(&mut st, vec![Event::PointerMoved(at)]);
    frame(&mut st, vec![]);
    assert_eq!(st.hovered(), Some(a), "указатель над узлом");

    frame(&mut st, ev::press(at, Modifiers::NONE));
    for step in 1..=5 {
        let to = at + egui::vec2(20.0, 8.0) * step as f32;
        frame(&mut st, vec![Event::PointerMoved(to)]);
    }
    let to = at + egui::vec2(100.0, 40.0);
    frame(&mut st, ev::release(to, Modifiers::NONE));
    let moved = st.position(a).unwrap().min - node.min;
    assert!((moved - egui::vec2(50.0, 20.0)).length() < 0.1, "{moved:?}");

    let before = st.camera().offset;
    frame(
        &mut st,
        vec![ev::wheel(egui::vec2(0.0, -40.0), Modifiers::NONE)],
    );
    for _ in 0..40 {
        frame(&mut st, vec![]);
    }
    let panned = st.camera().offset - before;
    assert!((panned.y + 20.0).abs() < 0.5, "{panned:?}");
}
