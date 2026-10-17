//! Ручной headless probe: whole-frame стоимость, без утверждений native latency/RSS.
use egui::{Color32, Id, Pos2};
use egui_graph::config::LayoutKind;
use egui_graph::{Graph, GraphConfig, GraphState, GraphTheme, graph_view};
use egui_test_rig::{ModifierSync, Rig};
use std::hint::black_box;
use std::time::Instant;

#[test]
#[ignore = "Парный release probe: запускать отдельно без других сборок"]
fn idle_cost_probe() {
    println!(
        "scene,nodes,native_focused,widget_focused,cold_ns,p50_ns,p95_ns,p99_ns,shown,layouts,galleys"
    );
    for nodes in [1, 100] {
        for focused in [false, true] {
            let rig = Rig::new([1000.0, 700.0])
                .sync_modifiers(ModifierSync::Off)
                .warmed_up();
            rig.set_focused(focused);
            let id = Id::unique("graph-idle-cost");
            let mut graph = Graph::new();
            for i in 0..nodes {
                let node = graph
                    .node_builder(i)
                    .title(format!("Block {i}"))
                    .body(|body| {
                        for line in 0..8 {
                            body.line(line).mono("mov rax, [rsp+28h]", Color32::WHITE);
                        }
                    })
                    .finish();
                graph.node_mut(node).unwrap().pos = Some(Pos2::new(
                    10.0 + (i % 10) as f32 * 220.0,
                    10.0 + (i / 10) as f32 * 190.0,
                ));
            }
            let cfg = GraphConfig {
                animate_layout: false,
                anim_duration: 0.0,
                zoom_smoothing: 0.0,
                ..Default::default()
            };
            let mut cfg = cfg;
            cfg.layout.kind = LayoutKind::Manual;
            cfg.minimap.show = false;
            cfg.input.auto_focus = false;
            let theme = GraphTheme::dark();
            let mut state = GraphState::new();
            state.camera_mut().set(egui::Vec2::ZERO, 1.0);
            if focused {
                rig.ctx().memory_mut(|memory| memory.request_focus(id));
            }
            let start = Instant::now();
            let cold = rig.frame(vec![], |ui| {
                black_box(graph_view(ui, id, &graph, &cfg, &theme, &mut state));
            });
            let cold_ns = start.elapsed().as_nanos();
            assert!(!cold.flat().is_empty());
            drop(cold);
            for _ in 0..20 {
                rig.frame(vec![], |ui| {
                    black_box(graph_view(ui, id, &graph, &cfg, &theme, &mut state));
                });
            }
            let expected = (state.stats().layouts, state.stats().galleys_built);
            let mut samples = Vec::with_capacity(1000);
            let mut shown = 0;
            for _ in 0..1000 {
                let start = Instant::now();
                let output = rig.frame(vec![], |ui| {
                    shown = black_box(graph_view(ui, id, &graph, &cfg, &theme, &mut state)).shown;
                });
                black_box(&output);
                drop(output);
                samples.push(start.elapsed().as_nanos());
            }
            assert!(shown > 0);
            assert_eq!(
                (state.stats().layouts, state.stats().galleys_built),
                expected,
                "Idle probe не должен скрывать relayout/galley rebuild"
            );
            let widget_focused = rig.ctx().memory(|memory| memory.has_focus(id));
            assert_eq!(widget_focused, focused);
            samples.sort_unstable();
            println!(
                "idle,{nodes},{focused},{widget_focused},{cold_ns},{},{},{},{shown},{},{}",
                samples[500], samples[950], samples[990], expected.0, expected.1
            );
        }
    }
}
