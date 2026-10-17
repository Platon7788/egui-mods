//! G05 RED через существующий API: atomic default byte refusal.
use egui::{Color32, Event, Id};
use egui_graph::{
    CopyRejection, Graph, GraphConfig, GraphCopyLimits, GraphEvents, GraphState, GraphTheme,
    graph_view,
};
use egui_test_rig::Rig;

#[test]
fn selected_body_above_default_copy_budget_does_not_replace_host_clipboard() {
    let rig = Rig::new([800.0, 600.0]).warmed_up();
    let mut graph = Graph::<()>::new();
    let huge = "x".repeat(8 * 1024 * 1024 + 1);
    let node = graph
        .node_builder(())
        .title("selected")
        .body(|body| {
            body.line(0).mono(&huge, Color32::WHITE);
        })
        .finish();
    drop(huge);
    let mut cfg = GraphConfig::default();
    cfg.input.auto_focus = false;
    cfg.minimap.show = false;
    cfg.animate_layout = false;
    let mut state = GraphState::new();
    rig.frame(vec![], |ui| {
        let _ = graph_view(
            ui,
            Id::unique("copy-budget"),
            &graph,
            &cfg,
            &GraphTheme::dark(),
            &mut state,
        );
    });
    state.select_only(node);
    rig.ctx()
        .memory_mut(|m| m.request_focus(Id::unique("copy-budget")));
    let mut host_clipboard = "existing host clipboard".to_owned();
    let out = rig.frame(vec![Event::Copy], |ui| {
        let _ = graph_view(
            ui,
            Id::unique("copy-budget"),
            &graph,
            &cfg,
            &GraphTheme::dark(),
            &mut state,
        );
    });
    assert!(rig.ctx().memory(|m| m.has_focus(Id::unique("copy-budget"))));
    let copied = out.copied_text();
    if let Some(text) = copied.as_ref() {
        host_clipboard.clone_from(text);
    }
    assert!(
        copied.is_none(),
        "default bound refuses atomically rather than sending partial text"
    );
    assert_eq!(host_clipboard, "existing host clipboard");
    assert!(state.is_selected(node));
}

#[test]
fn unicode_copy_exact_threshold_and_node_limit_are_atomic_one_shot() {
    let rig = Rig::new([800.0, 600.0]).warmed_up();
    let mut graph = Graph::<()>::new();
    let a = graph
        .node_builder(())
        .title("α")
        .subtitle("σ")
        .body(|b| {
            b.line(0).mono("λ", Color32::WHITE);
            b.line(1).mono("x", Color32::WHITE);
        })
        .finish();
    let b = graph.node_builder(()).title("Б").finish();
    let expected = "α  ; σ\nλ\nx\n\nБ\n\n";
    let mut cfg = GraphConfig::default();
    cfg.copy_limits = GraphCopyLimits {
        max_nodes: 2,
        max_bytes: expected.len(),
    };
    cfg.input.auto_focus = false;
    cfg.animate_layout = false;
    let mut state = GraphState::new();
    let frame = |events, cfg: &GraphConfig, state: &mut GraphState| {
        let mut result = GraphEvents::default();
        let out = rig.frame(events, |ui| {
            result = graph_view(
                ui,
                Id::unique("small-copy"),
                &graph,
                cfg,
                &GraphTheme::dark(),
                state,
            );
        });
        (out, result)
    };
    frame(vec![], &cfg, &mut state);
    state.select(a);
    state.select(b);
    rig.ctx()
        .memory_mut(|m| m.request_focus(Id::unique("small-copy")));
    let chord = Event::Key {
        key: egui::Key::C,
        physical_key: Some(egui::Key::C),
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::CTRL,
    };
    let (out, events) = frame(vec![Event::Copy, Event::Copy, chord], &cfg, &mut state);
    assert_eq!(out.copied_text().as_deref(), Some(expected));
    assert_eq!(
        out.commands()
            .iter()
            .filter(|c| matches!(c, egui::OutputCommand::CopyText(_)))
            .count(),
        1
    );
    assert_eq!(events.copy_rejected, None);
    cfg.copy_limits.max_bytes -= 1;
    let (out, events) = frame(vec![Event::Copy], &cfg, &mut state);
    assert!(out.copied_text().is_none());
    assert_eq!(events.copy_rejected, Some(CopyRejection::ByteLimit));
    cfg.copy_limits = GraphCopyLimits {
        max_nodes: 1,
        max_bytes: usize::MAX,
    };
    let (out, events) = frame(vec![Event::Copy], &cfg, &mut state);
    assert!(out.copied_text().is_none());
    assert_eq!(events.copy_rejected, Some(CopyRejection::NodeLimit));
    assert!(state.is_selected(a) && state.is_selected(b));
    let (out, events) = frame(vec![], &cfg, &mut state);
    assert!(out.copied_text().is_none());
    assert_eq!(events.copy_rejected, None);
    cfg.copy_limits = GraphCopyLimits {
        max_nodes: 2,
        max_bytes: expected.len(),
    };
    cfg.input.copy_to_clipboard = false;
    assert!(
        frame(vec![Event::Copy], &cfg, &mut state)
            .0
            .copied_text()
            .is_none()
    );
    cfg.input.copy_to_clipboard = true;
    rig.set_focused(false);
    assert!(
        frame(vec![Event::Copy], &cfg, &mut state)
            .0
            .copied_text()
            .is_none()
    );
}
