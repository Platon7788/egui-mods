//! Регрессии организации C: реальные инструменты, сохранность контекста и
//! устойчивость к некорректным публичным размерам шрифтов.

use egui::Id;
use egui_prof::{
    InvestigationQuestion, InvestigationStep, LiveView, ProfConfig, ProfState, ProfTheme, ProfView,
    ProfWorkspace, SourceInfo, SourceKind, ViewScope, prof_workspace,
};
use egui_test_rig::{Rig, ev};
use prof_core::analysis::synth::{SynthConfig, synth_capture};
use prof_core::format::{BlockWriter, SavedIntegrity};
use prof_core::{Capture, TimeRange};

fn show(
    rig: &Rig,
    cap: &Capture,
    theme: &ProfTheme,
    state: &mut ProfState,
    workspace: &mut ProfWorkspace,
) -> egui_test_rig::FrameOutput {
    rig.frame(vec![], |ui| {
        let _ = prof_workspace(
            ui,
            Id::unique("guided"),
            cap,
            &ProfConfig {
                live: false,
                ..ProfConfig::default()
            },
            theme,
            state,
            workspace,
            None,
        );
    })
}

#[test]
fn long_unicode_source_is_readable_without_discarding_original_label() {
    let cap = Capture::new();
    let rig = Rig::new([1100.0, 800.0]);
    let theme = ProfTheme::dark().english();
    let mut state = ProfState::new();
    let mut workspace = ProfWorkspace::default();
    let label = format!("{} / last-capture.prof", "Длинный🦀".repeat(2000));
    workspace.set_source(SourceInfo::new(
        "long-source",
        label.clone(),
        SourceKind::File,
    ));
    workspace.set_question(InvestigationQuestion::Memory, &mut state);
    let output = show(&rig, &cap, &theme, &mut state, &mut workspace);
    assert_eq!(workspace.source().label, label, "исходный путь сохранён");
    let texts = output.texts();
    let header = texts
        .iter()
        .find(|text| text.starts_with("Source: "))
        .unwrap();
    assert!(header.ends_with("last-capture.prof"), "имя файла различимо");
    assert!(
        header.chars().count() < 600,
        "подпись не форматирует весь путь"
    );
    assert!(state.detail_rect().is_finite());
}

#[test]
fn expert_tool_uses_remaining_viewport_height() {
    let cap = Capture::new();
    let theme = ProfTheme::dark().english();
    let mut heights = Vec::new();
    for height in [650.0, 1050.0] {
        let rig = Rig::new([1100.0, height]);
        let mut state = ProfState::new();
        let mut workspace = ProfWorkspace::default();
        workspace.set_question(InvestigationQuestion::Memory, &mut state);
        show(&rig, &cap, &theme, &mut state, &mut workspace);
        heights.push(state.detail_rect().height());
    }
    assert!(
        heights[1] > heights[0] + 300.0,
        "дополнительная высота отдана инструменту: {heights:?}"
    );
}

#[test]
fn preselected_expert_view_has_matching_initial_question_and_step() {
    let cap = Capture::new();
    let theme = ProfTheme::dark().english();
    for (view, question) in [
        (ProfView::Memory, InvestigationQuestion::Memory),
        (ProfView::Locks, InvestigationQuestion::Waits),
        (ProfView::Compare, InvestigationQuestion::Changes),
    ] {
        let rig = Rig::new([1100.0, 800.0]);
        let mut state = ProfState::new();
        state.set_view(view);
        let mut workspace = ProfWorkspace::default();
        show(&rig, &cap, &theme, &mut state, &mut workspace);
        assert_eq!(state.view(), view);
        assert_eq!(workspace.question(), question);
        assert_eq!(workspace.step(), InvestigationStep::Evidence);
    }
}

#[test]
fn ctrl_f_opens_collapsed_navigation_and_focuses_search() {
    let cap = Capture::new();
    let theme = ProfTheme::dark().english();
    let rig = Rig::new([1100.0, 800.0]);
    let mut state = ProfState::new();
    let mut workspace = ProfWorkspace::default();
    workspace.set_question(InvestigationQuestion::Memory, &mut state);
    show(&rig, &cap, &theme, &mut state, &mut workspace);
    let mut events = vec![egui::Event::PointerMoved(state.detail_rect().center())];
    events.extend(egui_test_rig::ev::key(
        egui::Key::F,
        egui::Modifiers::COMMAND,
    ));
    rig.frame(events, |ui| {
        let _ = prof_workspace(
            ui,
            Id::unique("guided"),
            &cap,
            &ProfConfig {
                live: false,
                ..Default::default()
            },
            &theme,
            &mut state,
            &mut workspace,
            None,
        );
    });
    assert_eq!(
        rig.ctx().memory(|m| m.focused()),
        Some(Id::unique("guided").with("tool").with("search"))
    );
}

#[test]
fn empty_file_does_not_offer_to_enable_recording_in_snapshot() {
    let cap = Capture::new();
    let theme = ProfTheme::dark().english();
    let rig = Rig::new([1100.0, 800.0]);
    let mut state = ProfState::new();
    let mut workspace = ProfWorkspace::default();
    workspace.set_source(SourceInfo::new(
        "empty-file",
        "empty.prof",
        SourceKind::File,
    ));
    let output = show(&rig, &cap, &theme, &mut state, &mut workspace);
    assert!(output.has_text("This source contains no recorded events."));
    assert!(
        !output
            .texts()
            .iter()
            .any(|text| text.contains("Enable recording"))
    );
}

#[test]
fn routes_preserve_explicit_range_and_expert_choice() {
    let mut state = ProfState::new();
    let mut workspace = ProfWorkspace::default();
    let range = TimeRange {
        start_ns: 10,
        end_ns: 20,
    };
    state.set_selection(Some(range));
    workspace.set_scope(ViewScope::Selection, &mut state);
    workspace.set_question(InvestigationQuestion::Memory, &mut state);
    assert_eq!(state.view(), ProfView::Memory);
    workspace.set_step(InvestigationStep::Check, &mut state);
    assert_eq!(state.selection(), Some(range));
    assert_eq!(state.stats_scope(), ViewScope::Selection);
    assert!(workspace.back(&mut state));
    assert_eq!(workspace.step(), InvestigationStep::Evidence);
    assert_eq!(state.selection(), Some(range));
}

#[test]
fn external_drilldown_is_preserved_by_object_step_and_back() {
    let mut state = ProfState::new();
    let mut workspace = ProfWorkspace::default();
    workspace.set_question(InvestigationQuestion::Execution, &mut state);
    state.set_view(ProfView::Source);
    workspace.set_step(InvestigationStep::Object, &mut state);
    assert_eq!(state.view(), ProfView::Source);
    assert_eq!(workspace.step(), InvestigationStep::Object);
    assert!(workspace.back(&mut state));
    assert_eq!(state.view(), ProfView::Stats);
    assert_eq!(workspace.step(), InvestigationStep::Evidence);
}

#[test]
fn hot_source_inspector_uses_query_object_instead_of_previous_selection() {
    let cap = prof_core::analysis::synth::synth_capture(&prof_core::analysis::synth::SynthConfig {
        frames: 1,
        workers: 1,
        draws_per_frame: 2,
        tiny_per_frame: 0,
        ..Default::default()
    });
    let first = prof_core::LocationId::from_raw(1);
    let second = prof_core::LocationId::from_raw(2);
    let rig = Rig::new([1100.0, 800.0]);
    let theme = ProfTheme::dark().english();
    let mut state = ProfState::new();
    let mut workspace = ProfWorkspace::default();
    show(&rig, &cap, &theme, &mut state, &mut workspace);
    state.select_location(Some(first));
    state.show_hot_stacks(egui_prof::HotStacksQuery::Zone(second));
    let output = show(&rig, &cap, &theme, &mut state, &mut workspace);
    assert_eq!(workspace.step(), InvestigationStep::Object);
    assert!(output.has_text(&format!("Callsite: {}", cap.location(second).unwrap().name)));
    assert!(!output.has_text(&format!("Callsite: {}", cap.location(first).unwrap().name)));
    assert_eq!(
        state.selected_location(),
        Some(first),
        "глобальный выбор сохранён"
    );
}

#[test]
fn panel_rebinding_source_does_not_reuse_selection_or_baseline() {
    let cap = Capture::new();
    let rig = Rig::new([1100.0, 800.0]);
    let mut panel = egui_prof::ProfPanel::new(Id::unique("legacy-source"));
    panel
        .workspace
        .set_source(SourceInfo::new("a", "A", SourceKind::File));
    rig.frame(vec![], |ui| {
        let _ = panel.show_capture(ui, &cap);
    });
    panel.state.set_selection(Some(TimeRange {
        start_ns: 1,
        end_ns: 2,
    }));
    let _ = panel
        .state
        .replace_baseline(Some((std::sync::Arc::new(cap.clone()), "A base".into())));
    panel.state.set_view(ProfView::Memory);
    panel
        .workspace
        .set_source(SourceInfo::new("b", "B", SourceKind::File));
    rig.frame(vec![], |ui| {
        let _ = panel.show_capture(ui, &cap);
    });
    assert!(
        panel.state.selection().is_none(),
        "смена сессии действует и на панель"
    );
    assert!(panel.state.baseline().is_none());
    assert_eq!(
        panel.state.view(),
        ProfView::Memory,
        "экспертный выбор сохранён"
    );
}

#[test]
fn new_source_cannot_reuse_previous_selection_at_same_generation() {
    let cap = Capture::new();
    let theme = ProfTheme::dark().english();
    let rig = Rig::new([960.0, 720.0]);
    let mut state = ProfState::new();
    let mut workspace = ProfWorkspace::default();
    workspace.set_source(SourceInfo::new("a", "A", SourceKind::File));
    show(&rig, &cap, &theme, &mut state, &mut workspace);
    state.set_selection(Some(TimeRange {
        start_ns: 10,
        end_ns: 20,
    }));
    workspace.set_source(SourceInfo::new("b", "B", SourceKind::File));
    let output = show(&rig, &cap, &theme, &mut state, &mut workspace);
    assert_eq!(state.selection(), None);
    assert!(output.has_text("Source: File B"));
    assert!(!output.has_text("Pause receiving"));
}

#[test]
fn invalid_fonts_and_narrow_panel_keep_requested_tool() {
    let cap = Capture::new();
    let rig = Rig::new([340.0, 480.0]);
    for size in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        0.0,
        -10.0,
        100_000.0,
    ] {
        let mut theme = ProfTheme::dark().english();
        theme.font_ui.size = size;
        theme.font_label.size = size;
        theme.font_small.size = size;
        let mut state = ProfState::new();
        let mut workspace = ProfWorkspace::default();
        show(&rig, &cap, &theme, &mut state, &mut workspace);
        workspace.set_question(InvestigationQuestion::Memory, &mut state);
        show(&rig, &cap, &theme, &mut state, &mut workspace);
        assert_eq!(state.view(), ProfView::Memory);
        assert!(state.detail_rect().height() >= 200.0);
        assert!(!state.timeline_rect().is_positive());
    }
}

#[test]
fn all_expert_tools_remain_available_in_english() {
    let cap = prof_core::analysis::synth::synth_capture(&prof_core::analysis::synth::SynthConfig {
        frames: 3,
        workers: 1,
        draws_per_frame: 2,
        tiny_per_frame: 1,
        memory: true,
        ..Default::default()
    });
    let theme = ProfTheme::dark().english();
    let rig = Rig::new([1100.0, 800.0]);
    let mut state = ProfState::new();
    let mut workspace = ProfWorkspace::default();
    for view in ProfView::ALL {
        workspace.open_view(view, &mut state);
        let output = show(&rig, &cap, &theme, &mut state, &mut workspace);
        assert_eq!(state.view(), view);
        assert!(output.has_text("Performance investigation"));
        for text in output.texts() {
            assert!(
                !text
                    .chars()
                    .any(|ch| ('\u{0400}'..='\u{04ff}').contains(&ch)),
                "{text}"
            );
        }
    }
}

#[test]
fn read_only_source_cannot_enable_recording_controls_by_config() {
    let cap = Capture::new();
    let theme = ProfTheme::dark().english();
    let rig = Rig::new([1100.0, 800.0]);
    let mut state = ProfState::new();
    let mut workspace = ProfWorkspace::default();
    workspace.set_source(SourceInfo::new("external", "shared", SourceKind::External));
    let output = rig.frame(vec![], |ui| {
        let events = prof_workspace(
            ui,
            Id::unique("readonly"),
            &cap,
            &ProfConfig::default(),
            &theme,
            &mut state,
            &mut workspace,
            None,
        );
        assert_eq!(events.pause_requested, None);
        assert!(!events.clear_requested);
    });
    assert!(!output.has_text("Pause receiving"));
    assert!(!output.has_text("Clear history…"));
}

#[test]
fn file_workspace_does_not_poll_in_idle() {
    let cap = Capture::new();
    let theme = ProfTheme::dark().english();
    let rig = Rig::new([1100.0, 800.0]);
    let mut state = ProfState::new();
    let mut workspace = ProfWorkspace::default();
    workspace.set_source(SourceInfo::new("file", "capture.prof", SourceKind::File));
    for _ in 0..8 {
        show(&rig, &cap, &theme, &mut state, &mut workspace);
    }
    let output = show(&rig, &cap, &theme, &mut state, &mut workspace);
    assert_eq!(output.repaint_delay(), std::time::Duration::MAX);
}

#[test]
fn clear_requires_second_click_and_revoked_capability_cancels_confirmation() {
    let cap = Capture::new();
    let theme = ProfTheme::dark().english();
    let rig = Rig::new([1100.0, 800.0]);
    let mut state = ProfState::new();
    let mut workspace = ProfWorkspace::default();
    workspace.set_source(SourceInfo::new("live", "test", SourceKind::Live));
    let output = show(&rig, &cap, &theme, &mut state, &mut workspace);
    let hit = output
        .text_hits()
        .into_iter()
        .find(|hit| hit.text == "Clear history…")
        .unwrap();
    let at = hit.pos + hit.galley.rect.center().to_vec2();
    let mut requested = false;
    let output = rig.frame(egui_test_rig::ev::click(at, egui::Modifiers::NONE), |ui| {
        requested = prof_workspace(
            ui,
            Id::unique("guided"),
            &cap,
            &ProfConfig {
                live: false,
                ..Default::default()
            },
            &theme,
            &mut state,
            &mut workspace,
            None,
        )
        .clear_requested;
    });
    assert!(!requested);
    assert!(output.has_text("Delete retained history?"));
    let mut source = workspace.source().clone();
    source.capabilities.clear = false;
    workspace.set_source(source);
    let output = show(&rig, &cap, &theme, &mut state, &mut workspace);
    assert!(!output.has_text("Delete retained history?"));
    assert!(!output.has_text("Clear history…"));
}

#[test]
fn late_baseline_from_previous_source_is_not_applied() {
    let cap = Capture::new();
    let baseline =
        prof_core::analysis::synth::synth_capture(&prof_core::analysis::synth::SynthConfig {
            frames: 1,
            workers: 1,
            draws_per_frame: 2,
            tiny_per_frame: 0,
            ..Default::default()
        });
    let directory = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("guided-baseline-source-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let file = directory.join("baseline.prof");
    let mut bytes = Vec::new();
    prof_core::export::save_capture(&baseline, &mut bytes).unwrap();
    std::fs::write(&file, bytes).unwrap();
    let rig = Rig::new([1100.0, 800.0]);
    let mut panel = egui_prof::ProfPanel::new(Id::unique("source-bound-baseline"));
    panel.theme = ProfTheme::dark().english();
    panel
        .workspace
        .set_source(SourceInfo::new("a", "A", SourceKind::File));
    rig.frame(vec![], |ui| {
        let _ = panel.show_capture(ui, &cap);
    });
    let ticket = panel.load_baseline(&file).unwrap();
    panel
        .workspace
        .set_source(SourceInfo::new("b", "B", SourceKind::File));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut completed = false;
    while !completed && std::time::Instant::now() < deadline {
        rig.frame(vec![], |ui| {
            let events = panel.show_capture(ui, &cap);
            for done in events.io {
                if done.ticket == ticket {
                    assert!(done.error().is_none(), "{done:?}");
                    completed = true;
                }
            }
        });
        if !completed {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    std::fs::remove_dir_all(directory).unwrap();
    assert!(completed, "загрузка завершилась");
    assert!(
        panel.state.baseline().is_none(),
        "база предыдущей сессии не применена"
    );
}

/// Карточка источника: сводка потерь (потерянные события, отказы сохранения
/// текста) со счётчиками и подсказкой при наведении. Ограничения и фильтры
/// записи — `tests/recording.rs`.
#[test]
fn source_card_shows_loss_counts_with_a_hover_explanation() {
    let mut cap = synth_capture(&SynthConfig {
        frames: 3,
        ..SynthConfig::default()
    });
    let mut writer = BlockWriter::new();
    writer.begin(Vec::new(), 0, 0, 0);
    writer.capture_integrity(SavedIntegrity {
        dropped_events: 5,
        text_storage_losses: 7,
        ..Default::default()
    });
    cap.ingest_block(&writer.finish());
    let theme = ProfTheme::dark().english();
    let rig = Rig::new([1300.0, 800.0]);
    let mut state = ProfState::new();
    let mut workspace = ProfWorkspace::default();
    let out = show(&rig, &cap, &theme, &mut state, &mut workspace);
    let summary = out
        .text_hits()
        .into_iter()
        .find(|h| h.text == "dropped 5 · Text storage refusals 7")
        .unwrap_or_else(|| panic!("сводка потерь: {:?}", out.texts()));
    // Подсказка — по наведению, без таймера в простое.
    let at = summary.pos + summary.galley.rect.center().to_vec2();
    let _ = rig.frame(vec![egui::Event::PointerMoved(at)], |ui| {
        let _ = prof_workspace(
            ui,
            Id::unique("guided"),
            &cap,
            &ProfConfig {
                live: false,
                ..ProfConfig::default()
            },
            &theme,
            &mut state,
            &mut workspace,
            None,
        );
    });
    rig.set_dt(0.6);
    let _ = show(&rig, &cap, &theme, &mut state, &mut workspace);
    let out = show(&rig, &cap, &theme, &mut state, &mut workspace);
    assert!(
        out.has_text(theme.strings.text_storage_losses_hint.as_ref()),
        "{:?}",
        out.texts()
    );
    // Целостность без потерь — сводки нет.
    let clean = synth_capture(&SynthConfig {
        frames: 3,
        ..SynthConfig::default()
    });
    let mut state = ProfState::new();
    let mut workspace = ProfWorkspace::default();
    let out = show(&rig, &clean, &theme, &mut state, &mut workspace);
    assert!(!out.texts().iter().any(|t| t.starts_with("dropped")));
}

/// Выбранный колсайт подписан в карточке источника.
#[test]
fn source_card_names_the_selected_callsite() {
    let cap = synth_capture(&SynthConfig {
        frames: 3,
        ..SynthConfig::default()
    });
    let first = prof_core::LocationId::from_raw(1);
    let name = cap.location(first).unwrap().name.to_string();
    let theme = ProfTheme::dark().english();
    let rig = Rig::new([1300.0, 800.0]);
    let mut state = ProfState::new();
    let mut workspace = ProfWorkspace::default();
    let out = show(&rig, &cap, &theme, &mut state, &mut workspace);
    let before = out.texts().iter().filter(|t| **t == name).count();
    state.select_location(Some(first));
    let out = show(&rig, &cap, &theme, &mut state, &mut workspace);
    let after = out.texts().iter().filter(|t| **t == name).count();
    assert!(
        after > before,
        "подпись выбранного колсайта: {:?}",
        out.texts()
    );
}

/// «Заморозить вид» в карточке живого источника отцепляет окно (запись
/// идёт), «К последним данным» возвращает его к хвосту.
#[test]
fn freeze_view_and_follow_buttons_drive_the_live_view() {
    let cap = synth_capture(&SynthConfig {
        frames: 30,
        ..SynthConfig::default()
    });
    let theme = ProfTheme::dark().english();
    let rig = Rig::new([1300.0, 800.0]);
    let mut state = ProfState::new();
    let mut workspace = ProfWorkspace::default();
    workspace.set_source(SourceInfo::new("live", "live", SourceKind::Live));
    let cfg = ProfConfig::default();
    let frame = |events: Vec<egui::Event>, state: &mut ProfState, workspace: &mut ProfWorkspace| {
        rig.frame(events, |ui| {
            let _ = prof_workspace(
                ui,
                Id::unique("guided"),
                &cap,
                &cfg,
                &theme,
                state,
                workspace,
                None,
            );
        })
    };
    let click = |text: &str, state: &mut ProfState, workspace: &mut ProfWorkspace| {
        let out = frame(vec![], state, workspace);
        let hit = out
            .find_text(text)
            .unwrap_or_else(|| panic!("нет «{text}»: {:?}", out.texts()));
        let at = hit.pos + hit.galley.size() / 2.0;
        let _ = frame(vec![egui::Event::PointerMoved(at)], state, workspace);
        let _ = frame(ev::click(at, egui::Modifiers::NONE), state, workspace);
    };
    let _ = frame(vec![], &mut state, &mut workspace);
    assert_eq!(state.live_view(), LiveView::Following);
    click("Freeze view", &mut state, &mut workspace);
    assert_eq!(state.live_view(), LiveView::Detached, "вид заморожен");
    let out = frame(vec![egui::Event::PointerGone], &mut state, &mut workspace);
    assert!(!out.has_text("Freeze view"), "кнопка нужна, пока вид едет");
    click("Go to latest data", &mut state, &mut workspace);
    assert_ne!(state.live_view(), LiveView::Detached, "снова к хвосту");
}
