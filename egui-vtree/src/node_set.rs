//! Множество узлов по слотам арены: выделение дерева.
//!
//! `BTreeSet<NodeId>` на миллионе узлов — миллион вставок по ~70 нс и
//! 7 мс на сброс. Здесь поколение узла лежит в массиве по индексу слота
//! (`0` — слот не выбран, у `NodeId` поколение всегда ненулевое), так что
//! `contains` / `insert` / `remove` — O(1), `len` — O(1), а Ctrl+A на
//! миллионе строк — линейная запись без дерева. Порядок обхода тот же, что
//! у `BTreeSet<NodeId>` (по возрастанию слота). Цена — 4 байта на слот до
//! старшего выбранного индекса; `clear` и обход ограничены этой отметкой.

use crate::arena::NodeId;
use std::num::NonZeroU32;

#[derive(Clone, Debug, Default)]
pub(crate) struct NodeSet {
    /// Поколение выбранного узла по индексу слота; `0` — не выбран.
    gens: Vec<u32>,
    len: usize,
    /// 1 + старший индекс, записанный с последнего `clear`: слоты выше
    /// заведомо пусты.
    hi: usize,
}

impl NodeSet {
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(crate) fn contains(&self, id: NodeId) -> bool {
        self.gens.get(id.index as usize) == Some(&id.generation.get())
    }

    /// `true` — состав изменился. Узел с тем же слотом и другим (мёртвым)
    /// поколением вытесняется.
    pub(crate) fn insert(&mut self, id: NodeId) -> bool {
        let i = id.index as usize;
        if i >= self.gens.len() {
            self.gens.resize(i + 1, 0);
        }
        let old = std::mem::replace(&mut self.gens[i], id.generation.get());
        self.hi = self.hi.max(i + 1);
        if old == 0 {
            self.len += 1;
        }
        old != id.generation.get()
    }

    pub(crate) fn remove(&mut self, id: NodeId) -> bool {
        let found = self.contains(id);
        if found {
            self.gens[id.index as usize] = 0;
            self.len -= 1;
        }
        found
    }

    pub(crate) fn clear(&mut self) {
        if self.len != 0 {
            self.gens[..self.hi].fill(0);
        }
        self.len = 0;
        self.hi = 0;
    }

    /// Выбранные узлы по возрастанию слота. O(старший индекс), но не
    /// дальше последнего найденного.
    pub(crate) fn iter(&self) -> impl Iterator<Item = NodeId> + '_ {
        let gens = &self.gens[..self.hi];
        let mut left = self.len;
        let mut i = 0;
        std::iter::from_fn(move || {
            while left > 0 && i < gens.len() {
                let g = gens[i];
                i += 1;
                if let Some(generation) = NonZeroU32::new(g) {
                    left -= 1;
                    return Some(NodeId {
                        index: (i - 1) as u32,
                        generation,
                    });
                }
            }
            None
        })
    }

    pub(crate) fn first(&self) -> Option<NodeId> {
        self.iter().next()
    }

    pub(crate) fn retain(&mut self, mut keep: impl FnMut(NodeId) -> bool) {
        let mut left = self.len;
        for i in 0..self.hi {
            if left == 0 {
                break;
            }
            let Some(generation) = NonZeroU32::new(self.gens[i]) else {
                continue;
            };
            left -= 1;
            let id = NodeId {
                index: i as u32,
                generation,
            };
            if !keep(id) {
                self.gens[i] = 0;
                self.len -= 1;
            }
        }
    }

    pub(crate) fn extend(&mut self, ids: impl IntoIterator<Item = NodeId>) {
        for id in ids {
            self.insert(id);
        }
    }

    /// Отдать неиспользуемый хвост массива (холодный путь).
    pub(crate) fn shrink(&mut self) {
        self.gens.truncate(self.hi);
        self.gens.shrink_to_fit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn id(index: u32, generation: u32) -> NodeId {
        NodeId {
            index,
            generation: NonZeroU32::new(generation).unwrap(),
        }
    }

    #[test]
    fn matches_btreeset_on_random_operations() {
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = move |n: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for _ in 0..50 {
            let mut set = NodeSet::default();
            let mut model: BTreeSet<NodeId> = BTreeSet::new();
            for _ in 0..400 {
                // Одно поколение на слот: так у модели нет «двойников».
                let x = id(next(64) as u32, 1);
                match next(6) {
                    0 | 1 => assert_eq!(set.insert(x), model.insert(x)),
                    2 => assert_eq!(set.remove(x), model.remove(&x)),
                    3 if next(8) == 0 => {
                        set.clear();
                        model.clear();
                    }
                    4 => {
                        let cut = next(64) as u32;
                        set.retain(|n| n.index >= cut);
                        model.retain(|n| n.index >= cut);
                    }
                    _ => assert_eq!(set.contains(x), model.contains(&x)),
                }
                assert_eq!(set.len(), model.len());
                assert_eq!(set.is_empty(), model.is_empty());
                assert!(set.iter().eq(model.iter().copied()));
                assert_eq!(set.first(), model.first().copied());
            }
        }
    }

    #[test]
    fn a_stale_generation_is_replaced_not_confused() {
        let mut set = NodeSet::default();
        assert!(set.insert(id(5, 1)));
        assert!(!set.contains(id(5, 2)));
        assert!(!set.remove(id(5, 2)));
        assert!(set.insert(id(5, 2)), "новое поколение слота — изменение");
        assert_eq!(set.len(), 1);
        assert!(!set.contains(id(5, 1)));
        assert!(!set.insert(id(5, 2)));
    }

    #[test]
    fn clear_and_iteration_are_bounded_by_the_highest_slot() {
        let mut set = NodeSet::default();
        set.insert(id(2, 1));
        set.insert(id(1_000_000, 1));
        assert_eq!(set.iter().count(), 2);
        set.clear();
        assert!(set.is_empty());
        assert_eq!(set.iter().count(), 0);
        set.insert(id(3, 1));
        assert_eq!(set.iter().collect::<Vec<_>>(), vec![id(3, 1)]);
        set.shrink();
        assert!(set.contains(id(3, 1)));
    }
}
