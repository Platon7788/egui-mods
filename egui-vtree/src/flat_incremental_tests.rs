//! Инкрементальный плоский вид: счётчики обхода и сверка с полной пересборкой
//! на случайных последовательностях правок (аудит 2026-10-12, P3).

use crate::arena::{NodeId, TreeArena, TreeNode};
use crate::state::{FlatRow, TreeState};
use egui_vtable::ColumnDef;
use std::cmp::Ordering;

struct Item(u32);
impl TreeNode for Item {
    fn cell(&self, _col: usize, out: &mut String) {
        out.clear();
        out.push_str(&self.0.to_string());
    }
    fn compare(&self, other: &Self, _col: usize) -> Ordering {
        self.0.cmp(&other.0)
    }
    fn matches(&self, _needle: &str) -> bool {
        self.0.is_multiple_of(2)
    }
}

fn cols() -> Vec<ColumnDef> {
    vec![ColumnDef::new("n")]
}

fn rows(st: &TreeState) -> Vec<FlatRow> {
    st.flat.rows.clone()
}

/// Эталон: свежее состояние с теми же настройками, полная пересборка.
fn oracle(st: &TreeState, arena: &TreeArena<Item>) -> Vec<FlatRow> {
    let mut fresh = TreeState::new();
    fresh.sort = st.sort;
    fresh.filter = st.filter.clone();
    fresh.node_mask = st.node_mask.clone();
    fresh.filter_collapsed = st.filter_collapsed.clone();
    fresh.filter_collapsed_gen = st.filter_collapsed_gen;
    fresh.ensure_flat(arena, &(), &cols());
    rows(&fresh)
}

/// 1000 корней, у каждого 10-го по 5 детей (свёрнуты).
fn wide(n: u32) -> (TreeArena<Item>, Vec<NodeId>) {
    let mut a = TreeArena::new();
    let ids: Vec<NodeId> = (0..n).map(|i| a.add_root(Item(i))).collect();
    for &r in ids.iter().step_by(10) {
        for k in 0..5 {
            let _ = a.add_child(r, Item(k)).unwrap();
        }
    }
    (a, ids)
}

#[test]
fn expand_collapse_visit_only_the_subtree() {
    let (mut a, ids) = wide(1000);
    let c = cols();
    let mut st = TreeState::new();
    st.ensure_flat(&a, &(), &c);
    let full0 = st.flat.stats;
    assert_eq!(full0.full_rebuilds, 1);
    assert!(full0.visited >= 1000, "первая сборка обходит все узлы");

    let _ = a.toggle_expand(ids[500]);
    st.ensure_flat(&a, &(), &c);
    let s = st.flat.stats;
    assert_eq!(s.full_rebuilds, 1, "раскрытие не пересобирает вид");
    assert_eq!(s.incremental, 1);
    assert_eq!(s.visited - full0.visited, 5, "обойдены только 5 детей");
    assert_eq!(rows(&st), oracle(&st, &a));
    assert_eq!(st.flat.rows.len(), 1005);

    let _ = a.toggle_expand(ids[500]);
    st.ensure_flat(&a, &(), &c);
    let s2 = st.flat.stats;
    assert_eq!(s2.full_rebuilds, 1);
    assert_eq!(s2.incremental, 2);
    assert_eq!(s2.visited, s.visited, "свёртка узлы не обходит");
    assert_eq!(rows(&st), oracle(&st, &a));
}

#[test]
fn append_roots_and_children_are_o_delta() {
    let (mut a, ids) = wide(1000);
    let c = cols();
    let mut st = TreeState::new();
    let _ = a.toggle_expand(ids[0]);
    st.ensure_flat(&a, &(), &c);
    let base = st.flat.stats;

    let _ = a.add_root(Item(7000));
    let _ = a.add_root(Item(7001));
    st.ensure_flat(&a, &(), &c);
    let s = st.flat.stats;
    assert_eq!(s.full_rebuilds, base.full_rebuilds);
    assert_eq!(s.visited - base.visited, 2, "два новых корня, не 1000");
    assert_eq!(rows(&st), oracle(&st, &a));

    // Ребёнок раскрытого узла — в конец его блока; свёрнутого — ничего.
    let _ = a.add_child(ids[0], Item(900)).unwrap();
    let _ = a.add_child(ids[10], Item(901)).unwrap();
    st.ensure_flat(&a, &(), &c);
    let s2 = st.flat.stats;
    assert_eq!(s2.full_rebuilds, base.full_rebuilds);
    assert_eq!(s2.visited - s.visited, 1, "виден один новый ребёнок");
    assert_eq!(rows(&st), oracle(&st, &a));
    // Родитель без детей стал раскрываемым.
    let leaf = ids[1];
    let _ = a.add_child(leaf, Item(5)).unwrap();
    st.ensure_flat(&a, &(), &c);
    assert!(
        st.flat
            .rows
            .iter()
            .find(|r| r.node == leaf)
            .unwrap()
            .expandable
    );
    assert_eq!(rows(&st), oracle(&st, &a));
    assert_eq!(st.flat.stats.full_rebuilds, base.full_rebuilds);
}

#[test]
fn lazy_load_pattern_expand_then_append_children() {
    // Ленивая загрузка: раскрыли узел и в том же кадре дописали детей.
    let (mut a, ids) = wide(100);
    let c = cols();
    let mut st = TreeState::new();
    st.ensure_flat(&a, &(), &c);
    let p = ids[3];
    let _ = a.set_expandable(p, true);
    st.ensure_flat(&a, &(), &c); // set_expandable — полная пересборка
    let base = st.flat.stats.full_rebuilds;
    let _ = a.toggle_expand(p);
    for k in 0..4 {
        let _ = a.add_child(p, Item(100 + k)).unwrap();
    }
    st.ensure_flat(&a, &(), &c);
    assert_eq!(st.flat.stats.full_rebuilds, base);
    assert_eq!(rows(&st), oracle(&st, &a));
}

#[test]
fn everything_else_falls_back_to_full_rebuild() {
    let (mut a, ids) = wide(200);
    let c = cols();
    let mut st = TreeState::new();
    st.ensure_flat(&a, &(), &c);
    let mut full = st.flat.stats.full_rebuilds;
    let mut step = |a: &TreeArena<Item>, st: &mut TreeState, what: &str| {
        st.ensure_flat(a, &(), &c);
        full += 1;
        assert_eq!(st.flat.stats.full_rebuilds, full, "{what}");
        assert_eq!(rows(st), oracle(st, a), "{what}");
    };
    assert!(a.remove(ids[7]));
    step(&a, &mut st, "remove");
    let _ = a.insert_at(None, 3, Item(1));
    step(&a, &mut st, "insert в середину");
    let _ = a.sort_children(None, |x, y| y.0.cmp(&x.0));
    step(&a, &mut st, "sort_children");
    st.set_filter("1");
    step(&a, &mut st, "фильтр");
    st.set_filter("");
    step(&a, &mut st, "снятие фильтра");
    st.set_sort(Some((0, false)));
    step(&a, &mut st, "сортировка");
}

#[test]
fn append_under_internal_sort_rebuilds_but_expand_splices() {
    let (mut a, ids) = wide(100);
    let c = cols();
    let mut st = TreeState::new();
    st.set_sort(Some((0, false)));
    st.ensure_flat(&a, &(), &c);
    let base = st.flat.stats;
    let target = ids[10]; // у него есть дети
    let _ = a.toggle_expand(target);
    st.ensure_flat(&a, &(), &c);
    assert_eq!(st.flat.stats.full_rebuilds, base.full_rebuilds);
    assert_eq!(rows(&st), oracle(&st, &a));
    let _ = a.add_root(Item(5000));
    st.ensure_flat(&a, &(), &c);
    assert_eq!(st.flat.stats.full_rebuilds, base.full_rebuilds + 1);
    assert_eq!(rows(&st), oracle(&st, &a));
}

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

#[test]
fn random_sequences_match_the_full_rebuild() {
    let c = cols();
    let mut incremental_total = 0;
    for seed in 0..40u64 {
        let mut rng = Lcg(seed * 7919 + 1);
        let mut a = TreeArena::<Item>::new();
        let mut live: Vec<NodeId> = Vec::new();
        let mut st = TreeState::new();
        for step in 0..160 {
            for _ in 0..=rng.below(4) {
                match rng.below(14) {
                    0..=2 => live.push(a.add_root(Item(rng.below(50) as u32))),
                    3..=5 if !live.is_empty() => {
                        let p = live[rng.below(live.len())];
                        if let Some(id) = a.add_child(p, Item(rng.below(50) as u32)) {
                            live.push(id);
                        }
                    }
                    6..=8 if !live.is_empty() => {
                        let _ = a.toggle_expand(live[rng.below(live.len())]);
                    }
                    9 if !live.is_empty() => {
                        let id = live[rng.below(live.len())];
                        let _ = a.set_expanded(id, rng.below(2) == 0);
                    }
                    10 if !live.is_empty() => {
                        let id = live[rng.below(live.len())];
                        let _ = a.update_data(id, |d| d.0 = rng.below(50) as u32);
                    }
                    11 if live.len() > 5 && rng.below(3) == 0 => {
                        let i = rng.below(live.len());
                        let id = live.swap_remove(i);
                        let _ = a.remove(id);
                        live.retain(|&x| a.contains(x));
                    }
                    12 if rng.below(4) == 0 => {
                        let _ = a.insert_at(None, rng.below(4), Item(3));
                    }
                    13 => match rng.below(6) {
                        0 => st.set_filter(if st.filter().is_empty() { "x" } else { "" }),
                        1 => st.set_sort(if st.sort().is_some() {
                            None
                        } else {
                            Some((0, rng.below(2) == 0))
                        }),
                        _ => {}
                    },
                    _ => {}
                }
            }
            if rng.below(3) != 0 {
                st.ensure_flat(&a, &(), &c);
                assert_eq!(rows(&st), oracle(&st, &a), "seed {seed} step {step}");
            }
        }
        st.ensure_flat(&a, &(), &c);
        assert_eq!(rows(&st), oracle(&st, &a), "seed {seed} final");
        incremental_total += st.flat.stats.incremental;
    }
    assert!(incremental_total > 100, "инкрементальный путь не работал");
}

#[test]
fn lazy_load_of_many_children_under_one_parent_stays_incremental() {
    // Ревью L2: каждый `AppendChild` считался отдельным поиском, и подгрузка
    // больше 8 детей одного узла пересобирала весь вид. Дети одного родителя
    // ищутся одним поиском.
    let (mut a, ids) = wide(1000);
    let c = cols();
    let mut st = TreeState::new();
    let _ = a.toggle_expand(ids[20]);
    st.ensure_flat(&a, &(), &c);
    let base = st.flat.stats;
    for k in 0..100 {
        let _ = a.add_child(ids[20], Item(10_000 + k)).unwrap();
    }
    st.ensure_flat(&a, &(), &c);
    let s = st.flat.stats;
    assert_eq!(s.full_rebuilds, base.full_rebuilds, "без полной пересборки");
    assert_eq!(s.visited - base.visited, 100, "обойдены только новые дети");
    assert_eq!(rows(&st), oracle(&st, &a));
}
