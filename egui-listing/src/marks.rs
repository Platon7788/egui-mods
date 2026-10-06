//! Пользовательские маркеры строк (`M`): цвет + подпись, по адресам.
//!
//! Отличие от закладок: закладка — позиция для быстрого перехода, маркер —
//! визуальная аннотация (тонированная строка + «пилюля» с подписью),
//! которую можно повесить сразу на выделенный диапазон строк. Хранится
//! по адресам — переживает переанализ.

use crate::types::Mark;
use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Unbounded};

#[derive(Clone, Debug, Default)]
pub struct Marks {
    map: BTreeMap<u64, Mark>,
}

impl Marks {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Поставить/заменить маркер.
    pub fn set(&mut self, addr: u64, mark: Mark) {
        self.map.insert(addr, mark);
    }

    /// Снять. Возвращает `true`, если маркер был.
    pub fn remove(&mut self, addr: u64) -> bool {
        self.map.remove(&addr).is_some()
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
        self.map.clear();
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
