//! Выделение дерева на плотном множестве слотов: сверка с `BTreeSet` на
//! случайных операциях (аудит 2026-10-12, P6).

use crate::arena::{NodeId, TreeArena, TreeNode};
use crate::state::TreeState;
use egui_vtable::ColumnDef;
use std::collections::BTreeSet;

struct Item;
impl TreeNode for Item {
    fn cell(&self, _col: usize, out: &mut String) {
        out.clear();
    }
}

struct Lcg(u64);
impl Lcg {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n.max(1) as u64) as usize
    }
}

fn check(st: &TreeState, model: &BTreeSet<NodeId>, ids: &[NodeId]) {
    assert_eq!(st.selection_len(), model.len());
    assert_eq!(st.has_selection(), !model.is_empty());
    assert!(st.selected().eq(model.iter().copied()), "порядок и состав");
    for &id in ids {
        assert_eq!(st.is_selected(id), model.contains(&id));
    }
}

#[test]
fn selection_matches_a_btreeset_model() {
    let cols = vec![ColumnDef::new("n")];
    for seed in 1..30u64 {
        let mut rng = Lcg(seed);
        let mut a = TreeArena::<Item>::new();
        let mut ids: Vec<NodeId> = (0..40).map(|_| a.add_root(Item)).collect();
        for &r in ids.clone().iter().step_by(4) {
            for _ in 0..3 {
                ids.push(a.add_child(r, Item).unwrap());
            }
            let _ = a.set_expanded(r, true);
        }
        let mut st = TreeState::new();
        st.ensure_flat(&a, &(), &cols);
        let mut model: BTreeSet<NodeId> = BTreeSet::new();
        let mut anchor: Option<NodeId> = None;
        for _ in 0..120 {
            let id = ids[rng.below(ids.len())];
            let visible = st.view().collect::<Vec<_>>();
            match rng.below(7) {
                0 => {
                    st.select(id);
                    model.clear();
                    model.insert(id);
                    anchor = Some(id);
                }
                1 => {
                    let _ = st.toggle_selection(id);
                    if !model.remove(&id) {
                        model.insert(id);
                    }
                    anchor = Some(id);
                }
                2 => {
                    let to = visible.iter().position(|&n| n == id);
                    let changed = st.range_select_to(id);
                    if let Some(to) = to {
                        let from = anchor
                            .and_then(|x| visible.iter().position(|&n| n == x))
                            .unwrap_or(to);
                        let (lo, hi) = (from.min(to), from.max(to));
                        let new: BTreeSet<NodeId> = visible[lo..=hi].iter().copied().collect();
                        assert_eq!(changed, new != model);
                        model = new;
                        anchor = Some(visible[from]);
                    } else {
                        assert!(!changed);
                    }
                }
                3 => {
                    let sub: Vec<NodeId> = (0..rng.below(10))
                        .map(|_| ids[rng.below(ids.len())])
                        .collect();
                    st.replace_selection(sub.iter().copied());
                    model = sub.iter().copied().collect();
                    // Якорь пользователя переживает замену, если входит в набор.
                    anchor = anchor
                        .filter(|a| model.contains(a))
                        .or_else(|| sub.first().copied());
                }
                4 => {
                    st.clear_selection();
                    model.clear();
                    anchor = None;
                }
                5 => {
                    let changed = st.select_all_in(&st.flat.rows.clone());
                    let new: BTreeSet<NodeId> = visible.iter().copied().collect();
                    assert_eq!(changed, new != model);
                    model = new;
                    anchor = visible.first().copied();
                }
                _ => {
                    let gone = ids[rng.below(ids.len())];
                    let changed = st.remap_selection(&a, |n| (n != gone).then_some(n));
                    assert_eq!(changed, model.remove(&gone));
                    anchor = st.selection_anchor();
                }
            }
            check(&st, &model, &ids);
        }
    }
}

#[test]
fn shift_click_reuses_the_cached_anchor_position() {
    let cols = vec![ColumnDef::new("n")];
    let mut a = TreeArena::<Item>::new();
    let ids: Vec<NodeId> = (0..100).map(|_| a.add_root(Item)).collect();
    let mut st = TreeState::new();
    st.ensure_flat(&a, &(), &cols);
    let flat = st.flat.rows.clone();
    st.select(ids[10]);
    st.remember_anchor_position(ids[10], 10);
    // Кэш верен: поиск по виду не вызывается (find паниковал бы).
    let found = egui_mods_core::nav::cached_position(
        &mut st.anchor_disp,
        ids[10],
        st.flat.generation,
        |d| flat.get(d).is_some_and(|r| r.node == ids[10]),
        || panic!("кэш якоря не использован"),
    );
    assert_eq!(found, Some(10));
    // Пересборка вида меняет поколение: кэш не доверяется.
    let _ = a.add_root(Item);
    let _ = a.remove(ids[0]);
    st.ensure_flat(&a, &(), &cols);
    let pos = st.anchor_position(&st.flat.rows.clone(), ids[10]);
    assert_eq!(pos, Some(9));
}

#[test]
fn removal_epoch_moves_only_on_removals() {
    let mut a = TreeArena::<Item>::new();
    let r = a.add_root(Item);
    let e = a.removal_epoch();
    let c = a.add_child(r, Item).unwrap();
    let _ = a.set_expanded(r, true);
    assert_eq!(a.removal_epoch(), e, "дописывание и раскрытие не чистят");
    assert!(a.remove(c));
    assert_ne!(a.removal_epoch(), e);
}

#[test]
fn remap_selection_into_a_new_arena_binds_without_reset() {
    let mut a = TreeArena::<Item>::new();
    let x = a.add_root(Item);
    let mut b = TreeArena::<Item>::new();
    // Другой слот: иначе id `y` совпал бы с `x` и состав не изменился бы.
    let _ = b.add_root(Item);
    let y = b.add_root(Item);
    assert_ne!(x, y);
    let mut st = TreeState::new();
    assert!(!st.bind_instance(a.instance_id()));
    st.select(x);
    assert!(st.remap_selection(&b, |n| (n == x).then_some(y)));
    assert!(
        !st.bind_instance(b.instance_id()),
        "remap уже привязал состояние к новой арене"
    );
    assert_eq!(st.selected().collect::<Vec<_>>(), [y]);
    assert_eq!(st.selection_anchor(), Some(y));
}

#[test]
fn a_new_arena_without_remap_resets_the_selection() {
    let mut a = TreeArena::<Item>::new();
    let x = a.add_root(Item);
    let b = TreeArena::<Item>::new();
    let mut st = TreeState::new();
    assert!(!st.bind_instance(a.instance_id()));
    st.select(x);
    assert!(st.bind_instance(b.instance_id()));
    assert!(!st.has_selection());
}
