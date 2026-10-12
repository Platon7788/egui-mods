//! Невалидный публичный индекс не должен переполняться или выделять огромный Vec.
use egui_vtable::{ColumnDef, TableRow, TableState};
struct R;
impl TableRow for R {
    fn cell(&self, _: usize, out: &mut String) {
        out.clear();
    }
    fn compare(&self, _: &Self, col: usize) -> std::cmp::Ordering {
        assert_eq!(col, 0);
        std::cmp::Ordering::Equal
    }
    fn matches(&self, _: &str) -> bool {
        true
    }
}
#[test]
fn enormous_column_indices_do_not_allocate_or_panic() {
    let mut state = TableState::new();
    let _ = state.set_column_width(usize::MAX, f32::INFINITY);
    let _ = state.set_column_hidden(usize::MAX, true);
    assert_eq!(state.column_width_override(usize::MAX), None);
    assert!(!state.is_column_hidden(usize::MAX));
}
#[test]
fn removed_sort_column_does_not_call_consumer_with_stale_index() {
    let mut state = TableState::new();
    state.set_sort(Some((1, false)));
    assert_eq!(state.filtered_len(&[R, R], 1, &[ColumnDef::new("only")]), 2);
    assert_eq!(state.sort(), None);
}
