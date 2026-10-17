use egui::{Id, Pos2, Vec2};
use egui_graph::config::{LayoutConfig, LayoutKind};
use egui_graph::layout::{LayoutInput, layout};
use egui_graph::{Graph, GraphConfig, GraphState, GraphTheme, GraphView, Node, graph_view_with};
use egui_test_rig::Rig;

#[test]
fn damaged_neighbor_does_not_change_valid_subpoint_size_or_lose_edges() {
    let sizes = [Vec2::new(0.5, 0.25), Vec2::new(f32::NAN, f32::INFINITY)];
    let original = sizes[1].x.to_bits();
    let alive = [true; 2];
    let positions = [None; 2];
    let edges = [egui_graph::LayoutEdge {
        id: 99,
        from: 0,
        to: 1,
        from_port: 0,
        to_port: 0,
        order: 2,
    }];
    let cfg = LayoutConfig {
        kind: LayoutKind::Manual,
        edge_style: egui_graph::EdgeStyle::Straight,
        ..Default::default()
    };
    let result = layout(&LayoutInput {
        sizes: &sizes,
        alive: &alive,
        edges: &edges,
        entry: None,
        cfg: &cfg,
        manual_pos: &positions,
    });
    assert_eq!(sizes[1].x.to_bits(), original);
    assert_eq!(result.rects[0].size(), sizes[0]);
    assert!(result.rects[1].is_finite() && result.rects[1].is_positive());
    assert_eq!(result.order.len(), 2);
    assert_eq!(result.paths.len(), 1);
    assert_eq!(result.paths[0].edge, 99);
}

#[test]
fn normal_raw_manual_geometry_preserves_grid_and_explicit_positions() {
    let sizes = [Vec2::new(10.0, 20.0); 3];
    let alive = [true; 3];
    let positions = [None, None, Some(Pos2::new(200.0, 300.0))];
    let cfg = LayoutConfig {
        kind: LayoutKind::Manual,
        ..Default::default()
    };
    let result = layout(&LayoutInput {
        sizes: &sizes,
        alive: &alive,
        edges: &[],
        entry: None,
        cfg: &cfg,
        manual_pos: &positions,
    });
    assert_eq!(result.rects[0].min, Pos2::ZERO);
    assert_eq!(result.rects[1].min, Pos2::new(58.0, 0.0));
    assert_eq!(result.rects[2].min, Pos2::new(200.0, 300.0));
    assert!(result.rects.iter().all(|r| r.size() == sizes[0]));
    assert!(!result.budget_fallback);
}

#[test]
fn raw_layout_config_is_normalized_without_modifying_caller() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, f32::MAX] {
        let sizes = [Vec2::new(10.0, 20.0); 2];
        let alive = [true; 2];
        let positions = [None; 2];
        let cfg = LayoutConfig {
            kind: LayoutKind::Manual,
            node_gap: bad,
            layer_gap: bad,
            edge_radius: bad,
            ..Default::default()
        };
        let before = cfg.node_gap.to_bits();
        let input = LayoutInput {
            sizes: &sizes,
            alive: &alive,
            edges: &[],
            entry: None,
            cfg: &cfg,
            manual_pos: &positions,
        };
        let result = layout(&input);
        assert_eq!(cfg.node_gap.to_bits(), before);
        assert!(
            result
                .rects
                .iter()
                .all(|r| r.is_finite() && r.is_positive())
        );
        assert!(result.rects[1].left() >= result.rects[0].right());
        assert!(result.rects[1].left() <= 131_082.0);
    }
}

struct BadHint(f32);
impl GraphView<()> for BadHint {
    fn node_size_hint(&self, _: &Node<()>) -> Option<Vec2> {
        Some(Vec2::splat(self.0))
    }
}
#[test]
fn invalid_model_position_and_size_hint_cannot_poison_widget_bounds() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let rig = Rig::new([600.0, 400.0]).warmed_up();
        let mut graph = Graph::<()>::new();
        let node = graph.node_builder(()).title("safe").finish();
        graph.node_mut(node).unwrap().pos = Some(Pos2::new(bad, bad));
        let mut cfg = GraphConfig::default();
        cfg.layout.kind = LayoutKind::Manual;
        cfg.animate_layout = false;
        cfg.minimap.show = false;
        let mut state = GraphState::new();
        state.select_only(node);
        let out = rig.frame(vec![], |ui| {
            let _ = graph_view_with(
                ui,
                Id::unique("source-numeric"),
                &graph,
                &BadHint(bad),
                &cfg,
                &GraphTheme::dark(),
                &mut state,
            );
        });
        assert!(state.position(node).unwrap().is_finite());
        assert!(state.layout_bounds().unwrap().is_finite());
        assert!(state.is_selected(node));
        assert!(!out.galleys().is_empty());
    }
}
