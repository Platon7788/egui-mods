//! Whole-root FIFO сравнивается с простой Vec-моделью групп.
use egui_test_rig::Rig;
use egui_vtree::{
    ColumnDef, TableTheme, TreeArena, TreeConfig, TreeNode, TreeRetention, TreeRetentionError,
    TreeState, TreeSubtree,
};
use std::{cell::Cell, rc::Rc};
#[derive(Clone, Debug)]
struct Data(usize);
impl TreeNode for Data {
    fn cell(&self, _: usize, out: &mut String) {
        out.clear();
        out.push_str(&self.0.to_string());
    }
    fn cell_editable(&self, _: usize) -> bool {
        true
    }
    fn matches(&self, text: &str) -> bool {
        self.0.to_string().contains(text)
    }
}
fn subtree(start: usize, count: usize) -> TreeSubtree<Data> {
    let mut tree = TreeSubtree::new(Data(start));
    tree.set_expanded(0, true);
    for n in 1..count {
        tree.add_child(0, Data(start + n)).unwrap();
    }
    tree
}

#[test]
fn repeated_admission_matches_naive_whole_root_fifo_and_keeps_links() {
    let mut arena = TreeArena::new();
    let policy = TreeRetention::with_capacity(17);
    let mut expected: Vec<Vec<usize>> = Vec::new();
    let mut retired = Vec::new();
    for n in 0..100 {
        let count = n % 5 + 1;
        while expected.iter().map(Vec::len).sum::<usize>() + count > 17 {
            expected.remove(0);
        }
        let group: Vec<_> = (0..count).map(|i| n * 10 + i).collect();
        expected.push(group);
        let result = policy
            .admit_root(&mut arena, subtree(n * 10, count), &[])
            .unwrap();
        retired.extend(result.retention.removed().iter().copied());
        let actual: Vec<Vec<_>> = arena
            .roots()
            .iter()
            .map(|&root| {
                let node = arena.get(root).unwrap();
                let mut values = vec![node.data().0];
                for &child in node.children() {
                    let child_node = arena.get(child).unwrap();
                    assert_eq!(child_node.parent(), Some(root));
                    values.push(child_node.data().0);
                }
                values
            })
            .collect();
        assert_eq!(actual, expected);
        assert_eq!(arena.len(), expected.iter().map(Vec::len).sum::<usize>());
        assert!(
            retired.iter().all(|id| !arena.contains(*id)),
            "slot reuse never revives retired IDs"
        );
    }
}

#[test]
fn refusals_preserve_arena_and_staged_data_protection_and_zero_are_explicit() {
    let mut arena = TreeArena::new();
    let old = arena.add_root(Data(1));
    let policy = TreeRetention::with_capacity(2);
    let version = arena.version();
    let error = policy
        .admit_root(&mut arena, subtree(10, 3), &[])
        .unwrap_err();
    assert_eq!(error.reason, TreeRetentionError::IncomingTooLarge);
    assert_eq!(error.incoming.len(), 3);
    assert_eq!(arena.version(), version);
    assert_eq!(arena.roots(), [old]);
    let error = policy
        .admit_root(&mut arena, subtree(10, 2), &[old])
        .unwrap_err();
    assert_eq!(error.reason, TreeRetentionError::ProtectedRoots);
    assert_eq!(arena.version(), version);
    assert!(arena.contains(old));
    let mut policy = policy;
    policy.set_capacity(Some(0));
    assert_eq!(
        policy.enforce_capacity(&mut arena, &[old]).unwrap_err(),
        TreeRetentionError::ProtectedRoots
    );
    let report = policy.enforce_capacity(&mut arena, &[]).unwrap();
    assert_eq!(report.removed(), [old]);
    assert!(arena.is_empty());
    assert_eq!(
        policy
            .admit_root(&mut arena, subtree(20, 1), &[])
            .unwrap_err()
            .reason,
        TreeRetentionError::IncomingTooLarge
    );
    policy.set_capacity(None);
    policy.admit_root(&mut arena, subtree(30, 3), &[]).unwrap();
    assert_eq!(arena.len(), 3);
}

#[test]
fn staging_retains_lazy_flags_and_default_controller_does_not_evict() {
    let mut arena = TreeArena::new();
    let old = arena.add_root(Data(1));
    let mut incoming = TreeSubtree::new(Data(2));
    incoming.set_expandable(0, true);
    assert!(incoming.add_child(99, Data(3)).is_err());
    assert_eq!(incoming.len(), 1);
    let result = TreeRetention::default()
        .admit_root(&mut arena, incoming, &[])
        .unwrap();
    assert!(result.retention.is_empty());
    assert!(arena.contains(old));
    let node = arena.get(result.nodes[0]).unwrap();
    assert!(node.expandable());
    assert!(!node.expanded());
    assert!(node.children().is_empty());
}

#[test]
fn root_fifo_uses_arrival_age_after_sort_clone_and_child_promotion() {
    let mut arena = TreeArena::new();
    let old = arena.add_root(Data(9));
    let newer = arena.add_root(Data(1));
    assert!(arena.sort_children(None, |a, b| a.0.cmp(&b.0)));
    assert_eq!(arena.roots(), [newer, old]);
    let mut clone = arena.clone();
    let result = TreeRetention::with_capacity(2)
        .admit_root(&mut clone, subtree(20, 1), &[])
        .unwrap();
    assert_eq!(result.retention.removed_roots(), [old]);
    assert!(clone.contains(newer));
    assert!(arena.contains(old));
    let child = arena.add_child(old, Data(3)).unwrap();
    assert!(arena.reparent(child, None));
    let result = TreeRetention::with_capacity(3)
        .admit_root(&mut arena, subtree(21, 1), &[])
        .unwrap();
    assert_eq!(result.retention.removed_roots(), [old]);
    assert!(arena.contains(child) && arena.contains(newer));
}

#[test]
fn protected_old_root_is_skipped_and_preview_does_not_mutate() {
    let mut arena = TreeArena::new();
    let old = arena.add_root(Data(1));
    let next = arena.add_root(Data(2));
    let policy = TreeRetention::with_capacity(2);
    let version = arena.version();
    let preview = policy.preview(&arena, 1, &[old]).unwrap();
    assert_eq!(preview.removed(), [next]);
    assert_eq!(arena.version(), version);
    let result = policy
        .admit_root(&mut arena, subtree(3, 1), &[old])
        .unwrap();
    assert_eq!(result.retention.removed(), preview.removed());
    assert!(arena.contains(old));
}

#[test]
fn deep_staging_and_removal_are_iterative() {
    let mut staged = TreeSubtree::new(Data(0));
    let mut parent = 0;
    for i in 1..20_000 {
        parent = staged.add_child(parent, Data(i)).unwrap();
    }
    let mut arena = TreeArena::new();
    let mut policy = TreeRetention::with_capacity(20_000);
    policy.admit_root(&mut arena, staged, &[]).unwrap();
    policy.set_capacity(Some(0));
    let report = policy.enforce_capacity(&mut arena, &[]).unwrap();
    assert_eq!(report.removed().len(), 20_000);
    assert!(arena.is_empty());
}

#[test]
fn removed_editor_is_recoverable_once_and_report_is_scope_checked_and_idempotent() {
    let rig = Rig::new([400., 200.]).warmed_up();
    let mut arena = TreeArena::new();
    let policy = TreeRetention::with_capacity(2);
    let admitted = policy.admit_root(&mut arena, subtree(1, 2), &[]).unwrap();
    let root = admitted.nodes[0];
    let child = admitted.nodes[1];
    let mut state = TreeState::new();
    let cfg = TreeConfig {
        text_editable: true,
        ..Default::default()
    };
    let frame = |arena: &mut TreeArena<Data>, state: &mut TreeState| {
        let mut event = egui_vtree::TreeEvents::default();
        rig.frame(vec![], |ui| {
            event = egui_vtree::virtual_tree(
                ui,
                egui::Id::new("retention-editor"),
                arena,
                &[ColumnDef::new("name")],
                &cfg,
                &TableTheme::default(),
                state,
            );
        });
        event
    };
    frame(&mut arena, &mut state);
    state.set_filter("2");
    state.select(child);
    state.scroll_to(root);
    assert!(state.start_editing(child, 0, "draft".into()));
    frame(&mut arena, &mut state);
    let next = policy.admit_root(&mut arena, subtree(3, 2), &[]).unwrap();
    assert!(state.apply_retention(&next.retention));
    assert_eq!(state.selection_len(), 0);
    assert_eq!(state.filter(), "2", "retention preserves user preferences");
    assert_eq!(state.cursor(), None);
    assert!(!state.is_editing());
    assert!(state.apply_retention(&next.retention));
    let event = frame(&mut arena, &mut state);
    let draft = event.cell_edit_interrupted.unwrap();
    assert_eq!(draft.row, child);
    assert_eq!(draft.original, "2");
    assert_eq!(draft.draft, "draft");
    assert!(
        frame(&mut arena, &mut state)
            .cell_edit_interrupted
            .is_none()
    );
    assert_eq!(state.take_edit_draft().unwrap().draft, "draft");
    let other = TreeArena::<Data>::new();
    state.bind_arena(&other);
    assert!(!state.apply_retention(&next.retention));
}

#[test]
fn destructor_panic_happens_after_coherent_arena_publication_and_each_value_drops_once() {
    #[derive(Debug)]
    struct D {
        id: usize,
        counts: Rc<[Cell<usize>; 3]>,
        panic: Rc<Cell<bool>>,
    }
    impl Drop for D {
        fn drop(&mut self) {
            self.counts[self.id].set(self.counts[self.id].get() + 1);
            if self.id == 0 && self.panic.replace(false) {
                panic!("destructor oracle");
            }
        }
    }
    let counts = Rc::new([Cell::new(0), Cell::new(0), Cell::new(0)]);
    let panic = Rc::new(Cell::new(true));
    let data = |id| D {
        id,
        counts: counts.clone(),
        panic: panic.clone(),
    };
    let mut arena = TreeArena::new();
    let old = arena.add_root(data(0));
    arena.add_child(old, data(1)).unwrap();
    let policy = TreeRetention::with_capacity(2);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = policy.admit_root(&mut arena, TreeSubtree::new(data(2)), &[]);
    }));
    assert!(result.is_err());
    assert_eq!(arena.len(), 1);
    assert_eq!(arena.roots().len(), 1);
    assert!(!arena.contains(old));
    assert_eq!(arena.get(arena.roots()[0]).unwrap().data().id, 2);
    assert_eq!(counts[0].get(), 1);
    assert_eq!(counts[1].get(), 1);
    assert_eq!(counts[2].get(), 0);
    drop(arena);
    assert_eq!(counts[2].get(), 1);
}

#[test]
fn bounded_oldest_candidates_match_whole_root_fifo_for_every_protection_subset() {
    // Независимая birth-ordered модель: размеры различны, UI roots перемешаны,
    // deficit пересекает большие поддеревья и количество доступных корней.
    for protected_mask in 0_u16..256 {
        for incoming in 1..=20 {
            let mut arena = TreeArena::new();
            let mut groups = Vec::new();
            for age in 0..8 {
                let count = age % 4 + 1;
                let root = arena.add_root(Data(age * 10));
                for child in 1..count {
                    arena.add_child(root, Data(age * 10 + child)).unwrap();
                }
                groups.push((root, count));
            }
            assert_eq!(arena.len(), 20);
            assert!(arena.sort_children(None, |a, b| ((a.0 * 7) % 13).cmp(&((b.0 * 7) % 13))));
            let original_roots = arena.roots().to_vec();
            let version = arena.version();
            let protected: Vec<_> = groups
                .iter()
                .enumerate()
                .filter_map(|(age, &(root, _))| {
                    ((protected_mask & (1 << age)) != 0).then_some(root)
                })
                .collect();
            let mut expected = Vec::new();
            let mut freed = 0;
            for &(root, count) in &groups {
                if protected.contains(&root) {
                    continue;
                }
                expected.push(root);
                freed += count;
                if freed >= incoming {
                    break;
                }
            }
            let policy = TreeRetention::with_capacity(20);
            let actual = policy.preview(&arena, incoming, &protected);
            if freed < incoming {
                assert_eq!(actual.unwrap_err(), TreeRetentionError::ProtectedRoots);
                let refused = policy
                    .admit_root(&mut arena, subtree(1000, incoming), &protected)
                    .unwrap_err();
                assert_eq!(refused.reason, TreeRetentionError::ProtectedRoots);
                assert_eq!(refused.incoming.len(), incoming);
            } else {
                let actual = actual.unwrap();
                assert_eq!(actual.removed_roots(), expected);
                assert_eq!(actual.removed().len(), freed);
            }
            assert_eq!(arena.version(), version);
            assert_eq!(arena.roots(), original_roots);
            assert_eq!(arena.len(), 20);
        }
    }
}

#[test]
fn retention_single_pass_compensates_old_scroll_positions_exactly_once() {
    let rig = Rig::new([400.0, 120.0]).warmed_up();
    let mut arena = TreeArena::new();
    let roots: Vec<_> = (0..30).map(|value| arena.add_root(Data(value))).collect();
    let mut state = TreeState::new();
    let render = |arena: &mut TreeArena<Data>, state: &mut TreeState| {
        rig.frame(vec![], |ui| {
            egui_vtree::virtual_tree(
                ui,
                egui::Id::new("retention-scroll"),
                arena,
                &[ColumnDef::new("name")],
                &TreeConfig::default(),
                &TableTheme::default(),
                state,
            );
        });
    };
    render(&mut arena, &mut state);
    state.scroll_to(roots[20]);
    render(&mut arena, &mut state);
    let before = state.debug_scroll_row();
    assert!(before > 3.0);
    let admission = TreeRetention::with_capacity(30)
        .admit_root(&mut arena, subtree(1000, 3), &[])
        .unwrap();
    assert!(state.apply_retention(&admission.retention));
    assert_eq!(state.debug_scroll_row(), before - 3.0);
    assert!(state.apply_retention(&admission.retention));
    assert_eq!(state.debug_scroll_row(), before - 3.0);
}
