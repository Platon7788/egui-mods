//! Пользовательские маркеры строк (`M`): цвет + подпись, по адресам.
//!
//! Отличие от закладок: закладка — позиция для быстрого перехода, маркер —
//! визуальная аннотация (тонированная строка + «пилюля» с подписью),
//! которую можно повесить сразу на выделенный диапазон строк. Хранится
//! по адресам — переживает переанализ.

use crate::types::Mark;
use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Unbounded};
use std::sync::Arc;

#[derive(Clone, Default)]
pub struct Marks {
    map: BTreeMap<u64, Mark>,
    indexed: Option<Arc<[u64]>>,
}

impl std::fmt::Debug for Marks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Marks").field("map", &self.map).finish()
    }
}

impl Marks {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Поставить/заменить маркер.
    pub fn set(&mut self, addr: u64, mark: Mark) {
        if self.map.insert(addr, mark).is_none() {
            self.indexed = None;
        }
    }

    /// Снять. Возвращает `true`, если маркер был.
    pub fn remove(&mut self, addr: u64) -> bool {
        let removed = self.map.remove(&addr).is_some();
        if removed {
            self.indexed = None;
        }
        removed
    }

    #[must_use]
    pub fn get(&self, addr: u64) -> Option<&Mark> {
        self.map.get(&addr)
    }

    #[must_use]
    pub fn contains(&self, addr: u64) -> bool {
        self.map.contains_key(&addr)
    }

    /// По возрастанию адреса.
    pub fn iter(&self) -> impl Iterator<Item = (u64, &Mark)> + '_ {
        self.map.iter().map(|(a, m)| (*a, m))
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn clear(&mut self) {
        if !self.map.is_empty() {
            self.map.clear();
            self.indexed = None;
        }
    }

    /// Индексированный снимок адресов по возрастанию для виртуальных списков.
    ///
    /// Первый запрос после изменения состава собирает O(N) адресов;
    /// последующие разделяют тот же снимок через Arc. Подпись и цвет
    /// берутся через [`Self::get`], их замена не меняет адресный индекс.
    /// Старый снимок остается неизменным после последующих мутаций.
    #[must_use]
    pub fn indexed_addresses(&mut self) -> Arc<[u64]> {
        Arc::clone(
            self.indexed
                .get_or_insert_with(|| self.map.keys().copied().collect::<Vec<_>>().into()),
        )
    }

    /// Следующий маркер после адреса (циклически).
    #[must_use]
    pub fn next_after(&self, addr: u64) -> Option<u64> {
        self.map
            .range((Excluded(addr), Unbounded))
            .next()
            .or_else(|| self.map.iter().next())
            .map(|(a, _)| *a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::MARK_PALETTE;
    use smol_str::SmolStr;

    fn m(i: usize, label: &str) -> Mark {
        Mark {
            color: MARK_PALETTE[i].1,
            label: SmolStr::new(label),
        }
    }

    #[test]
    fn indexed_snapshot_tracks_keys_and_reuses_value_only_changes() {
        let mut marks = Marks::new();
        for addr in [30, 10, 20] {
            marks.set(addr, m(0, "old"));
        }
        let debug = format!("{marks:?}");
        let first = marks.indexed_addresses();
        assert_eq!(&*first, &[10, 20, 30]);
        assert_eq!(format!("{marks:?}"), debug);
        marks.set(20, m(1, "changed"));
        assert_eq!(marks.get(20), Some(&m(1, "changed")));
        assert!(Arc::ptr_eq(&first, &marks.indexed_addresses()));
        assert!(!marks.remove(99));
        assert!(Arc::ptr_eq(&first, &marks.indexed_addresses()));
        marks.set(40, m(0, "new"));
        assert_eq!(&*marks.indexed_addresses(), &[10, 20, 30, 40]);
        assert_eq!(&*first, &[10, 20, 30]);
        assert!(marks.remove(20));
        assert_eq!(&*marks.indexed_addresses(), &[10, 30, 40]);
        marks.clear();
        let empty = marks.indexed_addresses();
        assert!(empty.is_empty());
        marks.clear();
        assert!(Arc::ptr_eq(&empty, &marks.indexed_addresses()));
    }

    #[test]
    fn indexed_snapshot_survives_clone_and_same_size_store_replacement() {
        let mut original = Marks::new();
        original.set(1, m(0, "one"));
        original.set(3, m(0, "three"));
        let old = original.indexed_addresses();
        let mut cloned = original.clone();
        assert!(Arc::ptr_eq(&old, &cloned.indexed_addresses()));
        cloned.remove(1);
        cloned.set(2, m(1, "two"));
        assert_eq!(&*cloned.indexed_addresses(), &[2, 3]);
        assert_eq!(&*original.indexed_addresses(), &[1, 3]);
        original = cloned;
        assert_eq!(&*original.indexed_addresses(), &[2, 3]);
        assert_eq!(&*old, &[1, 3]);
    }

    #[test]
    fn indexed_snapshot_matches_sorted_map_after_mixed_operations() {
        let mut marks = Marks::new();
        for index in 0..80u64 {
            let addr = index.wrapping_mul(37) % 53;
            match index % 3 {
                0 => marks.set(addr, m(0, "set")),
                1 => {
                    marks.remove(addr);
                }
                _ if index % 19 == 0 => marks.clear(),
                _ => {}
            }
            let oracle: Vec<_> = marks.iter().map(|(addr, _)| addr).collect();
            assert_eq!(&*marks.indexed_addresses(), oracle.as_slice());
        }
    }

    #[test]
    fn set_replace_remove() {
        let mut ms = Marks::new();
        ms.set(0x10, m(0, "a"));
        ms.set(0x10, m(1, "b"));
        assert_eq!(ms.len(), 1);
        assert_eq!(ms.get(0x10).unwrap().label, "b");
        assert!(ms.remove(0x10));
        assert!(!ms.remove(0x10));
    }

    #[test]
    fn iter_sorted_and_cyclic_next() {
        let mut ms = Marks::new();
        ms.set(0x30, m(0, ""));
        ms.set(0x10, m(0, ""));
        let v: Vec<u64> = ms.iter().map(|(a, _)| a).collect();
        assert_eq!(v, vec![0x10, 0x30]);
        assert_eq!(ms.next_after(0x10), Some(0x30));
        assert_eq!(ms.next_after(0x30), Some(0x10));
    }

    #[test]
    fn cyclic_next_matches_sorted_oracle_at_boundaries() {
        let cases: &[&[u64]] = &[
            &[],
            &[0],
            &[u64::MAX],
            &[0, u64::MAX],
            &[0, 1, 42, u64::MAX],
        ];
        let queries = [0, 1, 2, 41, 42, 43, u64::MAX - 1, u64::MAX];

        for &addresses in cases {
            let mut ms = Marks::new();
            for &address in addresses.iter().rev() {
                ms.set(address, m(0, ""));
            }
            for addr in queries {
                let expected = addresses
                    .iter()
                    .copied()
                    .find(|&address| address > addr)
                    .or_else(|| addresses.first().copied());
                assert_eq!(ms.next_after(addr), expected, "{addresses:?}, addr={addr}");
            }
        }
    }
}
