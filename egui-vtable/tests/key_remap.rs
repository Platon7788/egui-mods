//! Перенос selection/cursor запрашивает только нужные уникальные ключи.
use egui::Id;
use egui_test_rig::Rig;
use egui_vtable::{ColumnDef, TableConfig, TableRow, TableState, TableTheme};

#[derive(Clone)]
struct Row(u64);
impl TableRow for Row {
    fn matches(&self, needle: &str) -> bool {
        "item".contains(needle)
    }
    fn cell(&self, _: usize, out: &mut String) {
        out.clear();
        out.push_str("item");
    }
    fn key(&self) -> Option<u64> {
        Some(self.0)
    }
    fn compare(&self, other: &Self, _: usize) -> std::cmp::Ordering {
        self.0.cmp(&other.0)
    }
}
fn frame(rig: &Rig, rows: &[Row], version: u64, state: &mut TableState) {
    rig.frame(vec![], |ui| {
        egui_vtable::virtual_table(
            ui,
            Id::unique("sparse-key-remap"),
            rows,
            version,
            &[ColumnDef::new("name").fixed(220.)],
            &TableConfig::default(),
            &TableTheme::default(),
            state,
        );
    });
}

#[test]
fn sparse_unique_selection_and_cursor_follow_reordered_objects() {
    let rig = Rig::new([400., 200.]).warmed_up();
    let mut rows: Vec<_> = (0..1000).map(Row).collect();
    let mut state = TableState::new();
    state.replace_selection([1, 998]);
    frame(&rig, &rows, 1, &mut state);
    assert_eq!(state.cursor(), Some(998));
    rows.swap(1, 401);
    rows.swap(998, 5);
    frame(&rig, &rows, 2, &mut state);
    assert_eq!(state.selected().collect::<Vec<_>>(), [5, 401]);
    assert_eq!(state.cursor(), Some(5));
    assert_eq!(state.selection_anchor(), Some(5));
    frame(&rig, &rows, 2, &mut state);
    assert_eq!(state.selected().collect::<Vec<_>>(), [5, 401]);
}

#[test]
fn ambiguous_requested_key_is_removed_and_never_resurrected_on_later_revision() {
    let rig = Rig::new([400., 200.]).warmed_up();
    let mut rows = vec![Row(10), Row(20), Row(30), Row(40)];
    let mut state = TableState::new();
    state.replace_selection([0, 1]);
    frame(&rig, &rows, 1, &mut state);
    rows = vec![Row(20), Row(10), Row(20), Row(40)];
    frame(&rig, &rows, 2, &mut state);
    assert_eq!(state.selected().collect::<Vec<_>>(), [1]);
    assert_eq!(
        state.cursor(),
        None,
        "не выбирать произвольный экземпляр key=20"
    );
    rows[2] = Row(30);
    frame(&rig, &rows, 3, &mut state);
    assert_eq!(state.selected().collect::<Vec<_>>(), [1]);
    assert_eq!(state.cursor(), None);
}

#[test]
fn unrelated_duplicate_keys_do_not_damage_unique_requested_key() {
    let rig = Rig::new([400., 200.]).warmed_up();
    let mut rows = vec![Row(10), Row(20), Row(30)];
    let mut state = TableState::new();
    state.select(0);
    frame(&rig, &rows, 1, &mut state);
    rows = vec![Row(20), Row(20), Row(10)];
    frame(&rig, &rows, 2, &mut state);
    assert_eq!(state.selected().collect::<Vec<_>>(), [2]);
    assert_eq!(state.cursor(), Some(2));
    assert_eq!(state.selection_anchor(), Some(2));
}
