//! Счёт совпадений, обход под фильтром и позиции узлов (VectRE UI-4 №5, UI-6 №5).
use egui_vtree::{ColumnDef, NodeId, TreeArena, TreeNode, TreeState};

struct N(&'static str);
impl TreeNode for N {
    fn cell(&self, _col: usize, out: &mut String) {
        out.clear();
        out.push_str(self.0);
    }
    fn compare(&self, other: &Self, _col: usize) -> std::cmp::Ordering {
        self.0.cmp(other.0)
    }
    fn matches(&self, needle: &str) -> bool {
        self.0.contains(needle)
    }
}

/// `a { a1, a2 { a2x } }`, `b { b1 }`, `c`.
fn tree() -> (TreeArena<N>, Vec<NodeId>) {
    let mut t = TreeArena::new();
    let a = t.add_root(N("a"));
    let a1 = t.add_child(a, N("a1")).unwrap();
    let a2 = t.add_child(a, N("a2")).unwrap();
    let a2x = t.add_child(a2, N("a2x")).unwrap();
    let b = t.add_root(N("b"));
    let b1 = t.add_child(b, N("b1")).unwrap();
    let c = t.add_root(N("c"));
    (t, vec![a, a1, a2, a2x, b, b1, c])
}

fn names(t: &TreeArena<N>, it: impl Iterator<Item = NodeId>) -> Vec<&'static str> {
    it.map(|id| t.get(id).unwrap().data().0).collect()
}

#[test]
fn matched_len_counts_matches_independent_of_expansion() {
    let (mut t, ids) = tree();
    let cols = [ColumnDef::new("n")];
    let mut s = TreeState::new();
    assert_eq!(s.matched_len(&t), 7, "без фильтра — все узлы");
    // Всё свёрнуто: в виде только корни, совпадений — по-прежнему все.
    assert_eq!(s.filtered_len(&t, &cols), 3);
    s.set_filter("a2");
    assert_eq!(s.matched_len(&t), 2, "a2 и a2x");
    assert_eq!(
        s.filtered_len(&t, &cols),
        3,
        "строки вида: a, a2, a2x с предками (a раскрыт автоматически)"
    );
    let _ = t.set_expanded(ids[0], false);
    assert_eq!(s.matched_len(&t), 2, "раскрытие не влияет");
    s.set_filter("zzz");
    assert_eq!(s.matched_len(&t), 0);
    assert_eq!(s.filtered_len(&t, &cols), 0);
}

#[test]
fn matched_len_cache_follows_arena_and_mask() {
    let (mut t, ids) = tree();
    let mut s = TreeState::new();
    s.set_filter("b");
    assert_eq!(s.matched_len(&t), 2);
    let _ = t.add_child(ids[6], N("b-new")).unwrap();
    assert_eq!(s.matched_len(&t), 3, "структура сменилась — пересчёт");
    t.update_data(ids[4], |n| n.0 = "x");
    assert_eq!(s.matched_len(&t), 2, "данные сменились — пересчёт");
    s.set_filter("");
    s.set_node_mask(Some(t.mask_where(|id, _| id == ids[0] || id == ids[6])));
    assert_eq!(s.matched_len(&t), 2, "маска");
}

#[test]
fn filtered_preorder_includes_collapsed_descendants_in_display_order() {
    let (mut t, ids) = tree();
    let cols = [ColumnDef::new("n")];
    let mut s = TreeState::new();
    // Без фильтра: все узлы в прямом порядке, свёрнутость не мешает.
    assert_eq!(
        names(&t, s.filtered_preorder(&t, &cols)),
        ["a", "a1", "a2", "a2x", "b", "b1", "c"]
    );
    // Фильтр: совпавшие и их предки.
    s.set_filter("2x");
    assert_eq!(
        names(&t, s.filtered_preorder(&t, &cols)),
        ["a", "a2", "a2x"]
    );
    s.set_filter("1");
    assert_eq!(
        names(&t, s.filtered_preorder(&t, &cols)),
        ["a", "a1", "b", "b1"]
    );
    assert_eq!(s.matched_len(&t), 2, "совпавших без предков");
    // Сортировка по убыванию меняет порядок братьев; чужая колонка игнорируется.
    s.set_filter("");
    s.set_sort(Some((0, false)));
    let _ = t.set_expanded(ids[0], false);
    let order = names(&t, s.filtered_preorder(&t, &cols));
    assert_eq!(order, ["c", "b", "b1", "a", "a2", "a2x", "a1"]);
    s.set_sort(Some((5, true)));
    assert_eq!(s.filtered_preorder(&t, &cols).len(), 7);
}

#[test]
fn path_is_root_child_position_and_roundtrips() {
    let (mut t, ids) = tree();
    assert_eq!(t.path(ids[0]), Some(vec![0]));
    assert_eq!(t.path(ids[3]), Some(vec![0, 1, 0]));
    assert_eq!(t.path(ids[5]), Some(vec![1, 0]));
    assert_eq!(t.path(ids[6]), Some(vec![2]));
    for &id in &ids {
        let p = t.path(id).unwrap();
        assert_eq!(t.node_at_path(&p), Some(id));
    }
    assert_eq!(t.node_at_path(&[]), None);
    assert_eq!(t.node_at_path(&[0, 9]), None);
    assert_eq!(t.node_at_path(&[7]), None);
    // Слот переиспользуется, путь устаревшего id — None.
    assert!(t.remove(ids[1]));
    assert_eq!(t.path(ids[1]), None);
    assert_eq!(t.path(ids[2]), Some(vec![0, 0]), "брат сдвинулся");
}

#[test]
fn preorder_items_paths_match_arena_path_under_filter_sort_and_collapse() {
    let (mut t, ids) = tree();
    let _ = t.set_expanded(ids[0], false);
    let cols = [ColumnDef::new("n")];
    let mut s = TreeState::new();
    for (filter, sort) in [
        ("", None),
        ("", Some((0, false))),
        ("2", None),
        ("1", Some((0, false))),
        ("zzz", None),
    ] {
        s.set_filter(filter);
        s.set_sort(sort);
        let items: Vec<_> = s.filtered_preorder_items(&t, &cols).collect();
        let ids_only: Vec<_> = s.filtered_preorder(&t, &cols).collect();
        assert_eq!(items.iter().map(|i| i.node).collect::<Vec<_>>(), ids_only);
        let mut path = Vec::new();
        for item in &items {
            item.apply(&mut path);
            assert_eq!(
                Some(path.clone()),
                t.path(item.node),
                "filter {filter:?} sort {sort:?}"
            );
            assert_eq!(item.depth + 1, path.len());
        }
    }
}

#[test]
fn matched_len_without_filter_and_mask_does_not_touch_nodes() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    struct Counted;
    impl TreeNode for Counted {
        fn cell(&self, _: usize, _: &mut String) {}
        fn compare(&self, _: &Self, _: usize) -> std::cmp::Ordering {
            std::cmp::Ordering::Equal
        }
        fn matches(&self, _: &str) -> bool {
            CALLS.fetch_add(1, Ordering::Relaxed);
            true
        }
    }
    let mut t = TreeArena::new();
    let r = t.add_root(Counted);
    t.add_child(r, Counted).unwrap();
    let mut s = TreeState::new();
    assert_eq!(s.matched_len(&t), 2);
    assert_eq!(CALLS.load(Ordering::Relaxed), 0);
    s.set_filter("x");
    assert_eq!(s.matched_len(&t), 2);
    assert_eq!(CALLS.load(Ordering::Relaxed), 2);
}
