//! Внешняя worker-сортировка: команды не используют старый порядок после header.
use egui::{Id, Key, Modifiers, pos2, vec2};
use egui_test_rig::{Rig, ev};
use egui_vtable::{ColumnDef, Selection, TableConfig, TableRow, TableState, TableTheme};
struct Row(usize);
impl TableRow for Row {
    fn cell(&self, _: usize, out: &mut String) {
        *out = self.0.to_string();
    }
    fn compare(&self, other: &Self, _: usize) -> std::cmp::Ordering {
        self.0.cmp(&other.0)
    }
    fn matches(&self, needle: &str) -> bool {
        self.0.to_string().contains(needle)
    }
    fn cell_editable(&self, _: usize) -> bool {
        true
    }
}
#[test]
fn header_sort_same_frame_blocks_external_selection_copy_but_keeps_legacy() {
    for guarded in [false, true] {
        let rows = (0..100).map(Row).collect::<Vec<_>>();
        let cols = [ColumnDef::new("name").fixed(200.0).sort_external(true)];
        let cfg = TableConfig {
            selection: Selection::Multi,
            ..Default::default()
        };
        let theme = TableTheme::default();
        let mut state = TableState::new();
        if guarded {
            state.set_accepted_external_sort(None);
        }
        state.select(0);
        let rig = Rig::new([400.0, 300.0])
            .sync_modifiers(egui_test_rig::ModifierSync::FromKeys)
            .warmed_up();
        let id = Id::new(("external-header", guarded));
        let run = |input, state: &mut TableState| {
            let mut events = None;
            let output = rig.frame(input, |ui| {
                events = Some(egui_vtable::virtual_table(
                    ui, id, &rows, 0, &cols, &cfg, &theme, state,
                ))
            });
            (events.unwrap(), output)
        };
        run(vec![], &mut state);
        rig.ctx().memory_mut(|m| m.request_focus(id));
        let mut input = ev::click(pos2(100.0, 10.0), Modifiers::NONE);
        input.extend(ev::key(Key::A, Modifiers::CTRL));
        input.push(egui::Event::Copy);
        let (events, output) = run(input, &mut state);
        assert!(events.sort_changed);
        if guarded {
            assert!(!events.selection_changed);
            assert_eq!(state.selection_len(), 1);
            assert!(output.copied_text().is_none());
            state.set_accepted_external_sort(state.sort());
            let (_, output) = run(vec![egui::Event::Copy], &mut state);
            assert!(output.copied_text().is_some());
        } else {
            assert_eq!(state.selection_len(), 100);
            assert!(output.copied_text().is_some());
        }
    }
}
#[test]
fn pending_external_guard_keeps_wheel_and_editor_draft_then_restores_rows() {
    let rows = (0..100).map(Row).collect::<Vec<_>>();
    let cols = [ColumnDef::new("name").fixed(200.0).sort_external(true)];
    let cfg = TableConfig {
        selection: Selection::Multi,
        text_editable: true,
        ..Default::default()
    };
    let theme = TableTheme::default();
    let mut state = TableState::new();
    state.set_accepted_external_sort(None);
    state.select(0);
    let rig = Rig::new([400.0, 300.0])
        .sync_modifiers(egui_test_rig::ModifierSync::FromKeys)
        .warmed_up();
    let id = Id::new("external-pending");
    let run = |input, state: &mut TableState| {
        let mut events = None;
        let output = rig.frame(input, |ui| {
            events = Some(egui_vtable::virtual_table(
                ui, id, &rows, 0, &cols, &cfg, &theme, state,
            ))
        });
        (events.unwrap(), output)
    };
    run(vec![], &mut state);
    rig.ctx().memory_mut(|m| m.request_focus(id));
    state.set_prepared_interactions_ready(false);
    let (events, _) = run(ev::click(pos2(100.0, 70.0), Modifiers::NONE), &mut state);
    assert!(events.clicked.is_none());
    assert_eq!(state.selected().collect::<Vec<_>>(), vec![0]);
    let (_, output) = run(vec![egui::Event::Copy], &mut state);
    assert!(output.copied_text().is_none());
    let (events, _) = run(ev::key(Key::A, Modifiers::CTRL), &mut state);
    assert!(!events.selection_changed);
    assert_eq!(state.selection_len(), 1);
    assert!(state.start_editing(0, 0, "draft".into()));
    let (events, _) = run(ev::key(Key::Enter, Modifiers::NONE), &mut state);
    assert!(events.cell_edit_committed.is_none());
    assert!(state.is_editing());
    let scroll = state.scroll_row_debug();
    run(
        vec![
            egui::Event::PointerMoved(pos2(100.0, 90.0)),
            ev::wheel(vec2(0.0, -60.0), Modifiers::NONE),
        ],
        &mut state,
    );
    assert!(state.scroll_row_debug() > scroll);
    state.stop_editing();
    state.set_prepared_interactions_ready(true);
    state.set_scroll_row_debug(0.0);
    // Публикуем обновлённый Sense hit-map после снятия guard до нового press.
    run(vec![], &mut state);
    // Предыдущий pending click был <0.3 s назад: это был бы double-click,
    // а не проверяемый одиночный выбор после снятия guard.
    rig.set_dt(0.5);
    let (events, _) = run(ev::click(pos2(100.0, 70.0), Modifiers::NONE), &mut state);
    assert!(events.clicked.is_some());
    state.set_prepared_interactions_ready(false);
    state.clear_accepted_external_sort();
    let (_, output) = run(vec![egui::Event::Copy], &mut state);
    assert!(
        output.copied_text().is_some(),
        "legacy ignores caller guard"
    );
}
