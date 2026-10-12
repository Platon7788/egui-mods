#![allow(deprecated)] // тесты прежнего ручного выселения (`shift_indices_for_eviction`)
//! Регрессии модернизации: identity редактора, свежесть view и display-диапазоны.
use egui::{Id, Key, Modifiers};
use egui_test_rig::{Rig, ev};
use egui_vtable::{
    ColumnDef, TableConfig, TableEvents, TableRow, TableState, TableTheme, virtual_table,
};
use std::cmp::Ordering;
#[derive(Clone)]
struct Row(u64, &'static str);
impl TableRow for Row {
    fn cell(&self, _: usize, out: &mut String) {
        out.clear();
        out.push_str(self.1);
    }
    fn compare(&self, other: &Self, _: usize) -> Ordering {
        self.1.cmp(other.1)
    }
    fn matches(&self, needle: &str) -> bool {
        self.1.contains(needle)
    }
    fn key(&self) -> Option<u64> {
        Some(self.0)
    }
    fn cell_editable(&self, _: usize) -> bool {
        true
    }
}
fn frame(
    rig: &Rig,
    rows: &[Row],
    version: u64,
    state: &mut TableState,
    cfg: &TableConfig,
    input: Vec<egui::Event>,
) -> TableEvents {
    let mut result = TableEvents::default();
    rig.frame(input, |ui| {
        result = virtual_table(
            ui,
            Id::new("modern-table"),
            rows,
            version,
            &[ColumnDef::new("name").fixed(220.)],
            cfg,
            &TableTheme::default(),
            state,
        );
    });
    result
}
#[test]
fn editor_keeps_focus_and_draft_across_accesskit_scope_switches() {
    let rig = Rig::new([500., 300.]).warmed_up();
    let rows = [Row(10, "original")];
    let mut state = TableState::new();
    let cfg = TableConfig {
        text_editable: true,
        ..Default::default()
    };
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    assert!(state.start_editing(0, 0, String::new()));
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    frame(
        &rig,
        &rows,
        1,
        &mut state,
        &cfg,
        vec![egui::Event::Text("A".into())],
    );
    rig.ctx().enable_accesskit();
    frame(
        &rig,
        &rows,
        1,
        &mut state,
        &cfg,
        vec![egui::Event::Text("B".into())],
    );
    rig.ctx().disable_accesskit();
    frame(
        &rig,
        &rows,
        1,
        &mut state,
        &cfg,
        vec![egui::Event::Text("C".into())],
    );
    let event = frame(
        &rig,
        &rows,
        1,
        &mut state,
        &cfg,
        ev::key(Key::Enter, Modifiers::NONE),
    );
    assert_eq!(event.cell_edit_committed, Some((0, 0, "ABC".into())));
}
#[test]
fn editor_tracks_unique_key_after_source_reorder() {
    let rig = Rig::new([500., 300.])
        .sync_modifiers(egui_test_rig::ModifierSync::FromKeysAndPointer)
        .warmed_up();
    let mut state = TableState::new();
    let cfg = TableConfig {
        text_editable: true,
        ..Default::default()
    };
    let mut rows = vec![Row(10, "A"), Row(20, "B")];
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    let _ = state.start_editing(0, 0, "draft-A".into());
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    rows.swap(0, 1);
    frame(&rig, &rows, 2, &mut state, &cfg, vec![]);
    let e = frame(
        &rig,
        &rows,
        2,
        &mut state,
        &cfg,
        ev::key(Key::Enter, Modifiers::NONE),
    );
    assert_eq!(
        e.cell_edit_committed,
        Some((1, 0, "draft-A".into())),
        "draft must stay on A"
    );
}
#[test]
fn fifo_eviction_same_length_refreshes_filtered_view_without_version_bump() {
    let rig = Rig::new([500., 300.])
        .sync_modifiers(egui_test_rig::ModifierSync::FromKeysAndPointer)
        .warmed_up();
    let mut state = TableState::new();
    state.set_filter("yes");
    let cfg = TableConfig::default();
    let mut rows = vec![Row(10, "yes-A"), Row(20, "no-B"), Row(30, "yes-C")];
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    assert_eq!(state.view(), &[0, 2]);
    rows.remove(0);
    rows.push(Row(40, "yes-D"));
    state.shift_indices_for_eviction();
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    assert_eq!(state.view(), &[1, 2]);
}
#[test]
fn shift_navigation_selects_display_interval_only() {
    let rig = Rig::new([500., 300.])
        .sync_modifiers(egui_test_rig::ModifierSync::FromKeysAndPointer)
        .warmed_up();
    let mut state = TableState::new();
    state.set_filter("yes");
    state.select(0);
    let rows = vec![Row(10, "yes-A"), Row(20, "no-B"), Row(30, "yes-C")];
    let cfg = TableConfig::default();
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    rig.ctx()
        .memory_mut(|m| m.request_focus(Id::new("modern-table")));
    frame(
        &rig,
        &rows,
        1,
        &mut state,
        &cfg,
        ev::key(Key::ArrowDown, Modifiers::SHIFT),
    );
    assert_eq!(state.selected().collect::<Vec<_>>(), vec![0, 2]);
}
#[test]
fn home_before_append_disables_follow_newest() {
    let rig = Rig::new([500., 180.])
        .sync_modifiers(egui_test_rig::ModifierSync::FromKeysAndPointer)
        .warmed_up();
    let mut state = TableState::new();
    let mut rows = (0..100).map(|i| Row(i, "same")).collect::<Vec<_>>();
    let cfg = TableConfig {
        auto_scroll_on_append: true,
        ..Default::default()
    };
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    rig.ctx()
        .memory_mut(|m| m.request_focus(Id::new("modern-table")));
    frame(
        &rig,
        &rows,
        1,
        &mut state,
        &cfg,
        ev::key(Key::End, Modifiers::NONE),
    );
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    frame(
        &rig,
        &rows,
        1,
        &mut state,
        &cfg,
        ev::key(Key::Home, Modifiers::NONE),
    );
    assert_eq!(state.scroll_row(), 0.);
    rows.push(Row(100, "new"));
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    assert_eq!(state.scroll_row(), 0., "append must respect Home");
}

#[test]
fn drag_membership_is_frozen_when_selection_changes() {
    let rig = Rig::new([500., 300.])
        .sync_modifiers(egui_test_rig::ModifierSync::FromKeysAndPointer)
        .warmed_up();
    let mut state = TableState::new();
    state.replace_selection([0, 1]);
    let rows = (0..5).map(|i| Row(i, "item")).collect::<Vec<_>>();
    let cfg = TableConfig {
        drag_rows: true,
        accept_drops: true,
        ..Default::default()
    };
    for _ in 0..3 {
        frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    }
    frame(
        &rig,
        &rows,
        1,
        &mut state,
        &cfg,
        ev::press(egui::pos2(50., 38.), Modifiers::NONE),
    );
    let started = frame(
        &rig,
        &rows,
        1,
        &mut state,
        &cfg,
        vec![egui::Event::PointerMoved(egui::pos2(50., 78.))],
    );
    assert_eq!(started.drag_started, Some(0));
    let payload = egui::DragAndDrop::payload::<egui_vtable::RowDragPayload>(rig.ctx())
        .expect("actual drag payload");
    assert_eq!(payload.rows(), Some(&[0, 1][..]));
    state.replace_selection([2]);
    let original = frame(
        &rig,
        &rows,
        1,
        &mut state,
        &cfg,
        vec![egui::Event::PointerMoved(egui::pos2(50., 38.))],
    );
    assert!(!original.drop_over, "original member remains forbidden");
    let new_selection = frame(
        &rig,
        &rows,
        1,
        &mut state,
        &cfg,
        vec![egui::Event::PointerMoved(egui::pos2(50., 78.))],
    );
    assert_eq!(
        new_selection.drop_hover.map(|p| p.0),
        Some(2),
        "new selection is not a drag member"
    );
}

#[test]
fn external_source_change_preserves_draft_without_commit() {
    let rig = Rig::new([500., 300.])
        .sync_modifiers(egui_test_rig::ModifierSync::FromKeysAndPointer)
        .warmed_up();
    let mut state = TableState::new();
    let cfg = TableConfig {
        text_editable: true,
        ..Default::default()
    };
    let mut rows = vec![Row(10, "A")];
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    let _ = state.start_editing(0, 0, "typed draft".into());
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    rows[0].1 = "external";
    let e = frame(
        &rig,
        &rows,
        2,
        &mut state,
        &cfg,
        ev::key(Key::Enter, Modifiers::NONE),
    );
    assert!(e.cell_edit_committed.is_none());
    let lost = e.cell_edit_interrupted.expect("lossless interruption");
    assert_eq!(
        lost.reason,
        egui_vtable::CellEditInterruptionReason::SourceChanged
    );
    assert_eq!(
        (lost.key, lost.original.as_str(), lost.draft.as_str()),
        (Some(10), "A", "typed draft")
    );
    assert!(
        frame(&rig, &rows, 2, &mut state, &cfg, vec![])
            .cell_edit_interrupted
            .is_none()
    );
}
#[test]
fn ambiguous_editor_key_refuses_commit_losslessly() {
    let rig = Rig::new([500., 300.])
        .sync_modifiers(egui_test_rig::ModifierSync::FromKeysAndPointer)
        .warmed_up();
    let mut state = TableState::new();
    let cfg = TableConfig {
        text_editable: true,
        ..Default::default()
    };
    let mut rows = vec![Row(10, "A")];
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    let _ = state.start_editing(0, 0, "draft".into());
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    rows.push(Row(10, "A"));
    let e = frame(
        &rig,
        &rows,
        2,
        &mut state,
        &cfg,
        ev::key(Key::Enter, Modifiers::NONE),
    );
    assert!(e.cell_edit_committed.is_none());
    let lost = e.cell_edit_interrupted.expect("ambiguous key must refuse");
    assert_eq!(
        lost.reason,
        egui_vtable::CellEditInterruptionReason::AmbiguousIdentity
    );
    assert_eq!(lost.draft, "draft");
}
#[test]
fn disabled_permission_returns_draft_once() {
    let rig = Rig::new([500., 300.])
        .sync_modifiers(egui_test_rig::ModifierSync::FromKeysAndPointer)
        .warmed_up();
    let mut state = TableState::new();
    let mut cfg = TableConfig {
        text_editable: true,
        ..Default::default()
    };
    let rows = [Row(10, "A")];
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    let _ = state.start_editing(0, 0, "draft".into());
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    cfg.text_editable = false;
    let e = frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    assert!(e.cell_edit_committed.is_none());
    let lost = e
        .cell_edit_interrupted
        .expect("permission cancellation retains draft");
    assert_eq!(
        lost.reason,
        egui_vtable::CellEditInterruptionReason::PermissionChanged
    );
    assert_eq!(lost.draft, "draft");
    assert!(
        frame(&rig, &rows, 1, &mut state, &cfg, vec![])
            .cell_edit_interrupted
            .is_none()
    );
}

#[test]
fn interrupted_slot_survives_ignored_event_until_explicit_take() {
    let rig = Rig::new([500., 300.]).warmed_up();
    let mut state = TableState::new();
    let mut cfg = TableConfig {
        text_editable: true,
        ..Default::default()
    };
    let rows = [Row(10, "A")];
    assert!(state.start_editing(0, 0, "draft".into()));
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    cfg.text_editable = false;
    let lost = frame(&rig, &rows, 1, &mut state, &cfg, vec![])
        .cell_edit_interrupted
        .unwrap();
    assert!(!state.start_editing(0, 0, "replacement".into()));
    state.stop_editing();
    assert!(
        frame(&rig, &rows, 1, &mut state, &cfg, vec![])
            .cell_edit_interrupted
            .is_none()
    );
    assert_eq!(state.take_edit_draft(), Some(lost));
    assert!(state.take_edit_draft().is_none());
    assert!(state.start_editing(0, 0, "replacement".into()));
}
#[test]
fn explicit_view_invalidation_rechecks_same_version_data_once() {
    let rig = Rig::new([500., 300.]).warmed_up();
    let mut state = TableState::new();
    state.set_filter("yes");
    let cfg = TableConfig::default();
    let mut rows = [Row(10, "yes"), Row(20, "no")];
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    assert_eq!(state.view(), &[0]);
    rows[0].1 = "no";
    rows[1].1 = "yes";
    state.invalidate_view();
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    assert_eq!(state.view(), &[1]);
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    assert_eq!(state.view(), &[1]);
}
#[test]
fn release_cached_memory_preserves_editor_and_preferences() {
    let rig = Rig::new([500., 300.]).warmed_up();
    let mut state = TableState::new();
    state.set_filter("yes");
    state.select(1);
    let _ = state.set_column_width(0, 180.);
    let rows = [Row(10, "yes-A"), Row(20, "yes-B")];
    let cfg = TableConfig {
        text_editable: true,
        ..Default::default()
    };
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    assert!(state.start_editing(1, 0, "draft".into()));
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    state.release_cached_memory();
    assert_eq!(state.selected().collect::<Vec<_>>(), vec![1]);
    assert_eq!(state.filter(), "yes");
    assert_eq!(state.column_width_override(0), Some(180.));
    assert_eq!(state.editing_cell(), Some((1, 0)));
    frame(&rig, &rows, 1, &mut state, &cfg, vec![]);
    let draft = state.take_edit_draft().unwrap();
    assert_eq!((draft.row, draft.key), (1, Some(20)));
    assert_eq!(
        (draft.original.as_str(), draft.draft.as_str()),
        ("yes-B", "draft")
    );
}
