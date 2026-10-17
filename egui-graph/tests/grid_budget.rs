//! G05 числовой paint-work oracle; переносится в regular suite после lease.
use egui::{Id, Shape, Vec2};
use egui_graph::{Graph, GraphConfig, GraphState, GraphTheme, graph_view};
use egui_test_rig::Rig;

#[test]
fn large_finite_camera_offset_does_not_expand_grid_work_outside_canvas() {
    let rig = Rig::new([800.0, 600.0]).warmed_up();
    let graph = Graph::<()>::new();
    let cfg = GraphConfig::default();
    let mut state = GraphState::new();
    state.camera_mut().set(Vec2::splat(6_848_960_000.0), 1.0);
    let out = rig.frame(vec![], |ui| {
        let _ = graph_view(
            ui,
            Id::unique("bounded-grid"),
            &graph,
            &cfg,
            &GraphTheme::dark(),
            &mut state,
        );
    });
    let vertices: usize = out
        .shapes
        .iter()
        .map(|clipped| match &clipped.shape {
            Shape::Mesh(mesh) => mesh.vertices.len(),
            _ => 0,
        })
        .sum();
    assert!(vertices > 0, "real grid must be painted");
    let canvas = state.canvas();
    let columns = (canvas.width() / 24.0).ceil() as usize + 2;
    let rows = (canvas.height() / 24.0).ceil() as usize + 2;
    assert!(
        vertices <= columns * rows * 4,
        "grid work must depend on viewport: {vertices}"
    );
}
