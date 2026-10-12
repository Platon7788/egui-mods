use egui_vtree::{ColumnDef, TreeArena, TreeNode, TreeState};
struct N;
impl TreeNode for N {
    fn cell(&self, _: usize, out: &mut String) {
        out.clear();
    }
    fn compare(&self, _: &Self, col: usize) -> std::cmp::Ordering {
        assert_eq!(col, 0);
        std::cmp::Ordering::Equal
    }
}
#[test]
fn enormous_column_indices_do_not_allocate_or_panic() {
    let mut state = TreeState::new();
    let _ = state.set_column_width(usize::MAX, f32::INFINITY);
    let _ = state.set_column_hidden(usize::MAX, true);
    assert_eq!(state.column_width_override(usize::MAX), None);
    assert!(!state.is_column_hidden(usize::MAX));
}
#[test]
fn removed_sort_column_is_cleared_from_public_state() {
    let mut arena = TreeArena::new();
    arena.add_root(N);
    arena.add_root(N);
    let mut state = TreeState::new();
    state.set_sort(Some((1, false)));
    assert_eq!(state.filtered_len(&arena, &[ColumnDef::new("only")]), 2);
    assert_eq!(state.sort(), None);
}
