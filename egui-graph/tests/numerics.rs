//! G02: публичные числовые границы до atlas/layout и Duration.
use egui::{Event, Id, Pos2, Rect, Vec2};
use egui_graph::camera::Camera;
use egui_graph::config::{GridStyle, LayoutKind};
use egui_graph::{Graph, GraphConfig, GraphState, GraphTheme, graph_view};
use egui_test_rig::Rig;

#[test]
fn positive_subpoint_font_survives_low_zoom_raster_size() {
    let rig = Rig::new([600.0, 400.0]).warmed_up();
    let mut graph = Graph::<()>::new();
    graph.node_builder(()).title("tiny title").finish();
    let mut cfg = GraphConfig::default();
    cfg.animate_layout = false;
    cfg.lod.header_min_px = 0.0;
    cfg.minimap.show = false;
    cfg.grid = GridStyle::None;
    let mut state = GraphState::new();
    rig.frame(vec![], |ui| {
        let _ = graph_view(
            ui,
            Id::unique("tiny"),
            &graph,
            &cfg,
            &GraphTheme::dark(),
            &mut state,
        );
    });
    state.camera_mut().set(Vec2::new(100.0, 100.0), 0.05);
    let out = rig.frame(vec![], |ui| {
        let _ = graph_view(
            ui,
            Id::unique("tiny"),
            &graph,
            &cfg,
            &GraphTheme::dark(),
            &mut state,
        );
    });
    let fonts: Vec<_> = out
        .galleys()
        .iter()
        .filter(|(_, galley)| galley.job.text == "tiny title")
        .flat_map(|(_, g)| g.job.sections.iter().map(|s| s.format.font_id.size))
        .collect();
    assert!(!fonts.is_empty());
    assert!(fonts.iter().all(|size| *size > 0.0 && *size <= 1.0));
}

#[test]
fn extreme_config_is_bounded_without_mutating_caller() {
    let mut cfg = GraphConfig::default();
    cfg.font_size = f32::MAX;
    cfg.line_h = Some(f32::MAX);
    cfg.zoom_min = 4.0;
    cfg.zoom_max = 0.05;
    cfg.node_padding = Vec2::splat(f32::INFINITY);
    cfg.layout.track_gap = f32::NAN;
    cfg.lod.max_text_px = f32::MAX;
    cfg.lod.text_min_px = f32::NAN;
    cfg.tooltip_delay = f32::INFINITY;
    let normalized = cfg.normalized();
    assert_eq!(cfg.font_size, f32::MAX);
    assert_eq!(normalized.font_size, 128.0);
    assert_eq!(normalized.line_height(), 1024.0);
    assert_eq!(normalized.zoom_min, normalized.zoom_max);
    assert!(normalized.node_padding.is_finite());
    assert!(normalized.layout.track_gap > 0.0);
    assert_eq!(normalized.lod.max_text_px, 512.0);
    assert_eq!(
        normalized.lod.text_min_px,
        GraphConfig::default().lod.text_min_px
    );
    assert!(normalized.tooltip_delay.is_finite());
    let rig = Rig::new([600.0, 400.0]).warmed_up();
    let mut graph = Graph::<()>::new();
    let node = graph.node_builder(()).title("X").finish();
    let mut state = GraphState::new();
    let out = rig.frame(vec![], |ui| {
        let _ = graph_view(
            ui,
            Id::unique("extreme"),
            &graph,
            &cfg,
            &GraphTheme::dark(),
            &mut state,
        );
    });
    assert!(state.position(node).unwrap().is_finite());
    assert!(!out.galleys().is_empty());
    assert!(
        out.galleys()
            .iter()
            .all(|(pos, g)| pos.is_finite() && g.rect.is_finite())
    );
}

#[test]
fn invalid_font_is_normalized_before_atlas_probe() {
    let rig = Rig::new([600.0, 400.0]).warmed_up();
    let mut graph = Graph::<()>::new();
    let node = graph.node_builder(()).title("finite title").finish();
    let cfg = GraphConfig {
        font_size: f32::NAN,
        ..GraphConfig::default()
    };
    let mut state = GraphState::new();
    let out = rig.frame(vec![], |ui| {
        let _ = graph_view(
            ui,
            Id::unique("numeric"),
            &graph,
            &cfg,
            &GraphTheme::dark(),
            &mut state,
        );
    });
    assert!(state.position(node).unwrap().is_finite());
    assert!(!out.galleys().is_empty());
    for (pos, galley) in out.galleys() {
        assert!(pos.is_finite() && galley.rect.is_finite());
    }
}

#[test]
fn line_height_public_helper_rejects_negative_and_nonfinite() {
    for value in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -1.0,
        0.0,
        f32::MAX,
    ] {
        let cfg = GraphConfig {
            line_h: Some(value),
            ..GraphConfig::default()
        };
        assert!(cfg.line_height().is_finite() && cfg.line_height() > 0.0);
        assert!(cfg.line_height() <= 1024.0);
    }
}

#[test]
fn camera_public_zoom_limits_are_ordered_and_finite() {
    for (min, max) in [(4.0, 0.05), (f32::NAN, 4.0), (0.05, f32::NAN), (-1.0, -2.0)] {
        let mut camera = Camera::new();
        camera.zoom_by(2.0, Pos2::new(10.0, 10.0), min, max);
        camera.tick(0.1, 0.0);
        assert!(camera.zoom.is_finite() && camera.zoom > 0.0);
        camera.set_zoom_immediate(1.0, Pos2::ZERO, min, max);
        camera.fit(
            Rect::from_min_size(Pos2::ZERO, Vec2::splat(100.0)),
            Vec2::splat(500.0),
            20.0,
            min,
            max,
            false,
            0.0,
        );
        assert!(camera.zoom.is_finite() && camera.offset.is_finite());
    }
}

#[test]
fn infinite_tooltip_delay_cannot_panic_on_actual_hover() {
    let rig = Rig::new([600.0, 400.0]).warmed_up();
    let mut graph = Graph::<()>::new();
    let node = graph.node_builder(()).title("hover target").finish();
    graph.node_mut(node).unwrap().pos = Some(Pos2::new(40.0, 40.0));
    let mut cfg = GraphConfig::default();
    cfg.layout.kind = LayoutKind::Manual;
    cfg.grid = GridStyle::None;
    cfg.minimap.show = false;
    cfg.animate_layout = false;
    cfg.anim_duration = 0.0;
    let mut state = GraphState::new();
    rig.frame(vec![], |ui| {
        let _ = graph_view(
            ui,
            Id::unique("hover"),
            &graph,
            &cfg,
            &GraphTheme::dark(),
            &mut state,
        );
    });
    state.camera_mut().set(Vec2::ZERO, 1.0);
    rig.frame(vec![], |ui| {
        let _ = graph_view(
            ui,
            Id::unique("hover"),
            &graph,
            &cfg,
            &GraphTheme::dark(),
            &mut state,
        );
    });
    let point = state.graph_to_screen(state.position(node).unwrap().center());
    assert!(state.canvas().contains(point));
    cfg.tooltip_delay = f32::INFINITY;
    rig.frame(vec![Event::PointerMoved(point)], |ui| {
        let _ = graph_view(
            ui,
            Id::unique("hover"),
            &graph,
            &cfg,
            &GraphTheme::dark(),
            &mut state,
        );
    });
    assert_eq!(state.hovered(), Some(node));
}
