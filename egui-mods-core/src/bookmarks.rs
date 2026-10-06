//! Закладки — по адресам, с необязательными слотами 0–9.

use smol_str::SmolStr;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Одна закладка.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookmarkEntry {
    /// Быстрый слот `Ctrl+0..9` — уникален среди закладок.
    pub slot: Option<u8>,
    /// Подпись для списка — обычно код-часть строки на момент установки.
    pub label: SmolStr,
}

/// Набор закладок, упорядоченный по адресу.
#[derive(Clone, Default)]
pub struct Bookmarks {
    map: BTreeMap<u64, BookmarkEntry>,
    indexed: Option<Arc<[u64]>>,
}

impl std::fmt::Debug for Bookmarks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bookmarks").field("map", &self.map).finish()
    }
}

impl Bookmarks {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Переключить закладку. Возвращает `true`, если закладка добавлена.
    pub fn toggle(&mut self, addr: u64, label: &str) -> bool {
        self.indexed = None;
        if self.map.remove(&addr).is_some() {
            false
        } else {
            self.map.insert(
                addr,
                BookmarkEntry {
                    slot: None,
                    label: SmolStr::new(label),
                },
            );
            true
        }
    }

    #[must_use]
    pub fn contains(&self, addr: u64) -> bool {
        self.map.contains_key(&addr)
    }

    #[must_use]
    pub fn get(&self, addr: u64) -> Option<&BookmarkEntry> {
        self.map.get(&addr)
    }

    /// Назначить слот адресу (создавая закладку при необходимости).
    /// Слот снимается с другого адреса, если был занят.
    pub fn set_slot(&mut self, slot: u8, addr: u64, label: &str) {
        if !self.map.contains_key(&addr) {
            self.indexed = None;
        }
        for e in self.map.values_mut() {
            if e.slot == Some(slot) {
                e.slot = None;
            }
        }
        let e = self.map.entry(addr).or_insert_with(|| BookmarkEntry {
            slot: None,
            label: SmolStr::new(label),
        });
        e.slot = Some(slot);
    }

    /// Адрес по слоту.
    #[must_use]
    pub fn slot(&self, slot: u8) -> Option<u64> {
        self.map
            .iter()
            .find(|(_, e)| e.slot == Some(slot))
            .map(|(a, _)| *a)
    }

    pub fn remove(&mut self, addr: u64) -> bool {
        let removed = self.map.remove(&addr).is_some();
        if removed {
            self.indexed = None;
        }
        removed
    }

    pub fn clear(&mut self) {
        if !self.map.is_empty() {
            self.map.clear();
            self.indexed = None;
        }
    }

    /// Индексированный снимок адресов по возрастанию для виртуальных списков.
    ///
    /// После изменения состава первый запрос собирает O(N) адресов;
    /// последующие разделяют тот же снимок через Arc. Значения записей
    /// читайте через [`Self::get`]: смена слота не меняет адресный индекс.
    /// Старый снимок остается неизменным после последующих мутаций.
    #[must_use]
    pub fn indexed_addresses(&mut self) -> Arc<[u64]> {
        Arc::clone(
            self.indexed
                .get_or_insert_with(|| self.map.keys().copied().collect::<Vec<_>>().into()),
        )
    }

    /// Итератор по возрастанию адреса.
    pub fn iter(&self) -> impl Iterator<Item = (u64, &BookmarkEntry)> + '_ {
        self.map.iter().map(|(a, e)| (*a, e))
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Следующая закладка после адреса (циклически) — для «перейти к
    /// следующей».
    #[must_use]
    pub fn next_after(&self, addr: u64) -> Option<u64> {
        // `addr == u64::MAX` — правее нет ничего, сразу циклический переход.
        addr.checked_add(1)
            .and_then(|from| self.map.range(from..).next())
            .or_else(|| self.map.iter().next())
            .map(|(a, _)| *a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_snapshot_tracks_keys_and_reuses_slot_only_changes() {
        let mut b = Bookmarks::new();
        for addr in [30, 10, 20] {
            b.toggle(addr, "label");
        }
        let debug = format!("{b:?}");
        let first = b.indexed_addresses();
        assert_eq!(&*first, &[10, 20, 30]);
        assert_eq!(format!("{b:?}"), debug, "чтение индекса не меняет Debug");
        assert!(Arc::ptr_eq(&first, &b.indexed_addresses()));
        b.set_slot(1, 10, "ignored for existing");
        b.set_slot(1, 20, "ignored for existing");
        assert_eq!(b.slot(1), Some(20));
        assert_eq!(b.get(10).unwrap().slot, None);
        assert!(Arc::ptr_eq(&first, &b.indexed_addresses()));
        assert!(!b.remove(99));
        assert!(Arc::ptr_eq(&first, &b.indexed_addresses()));
        b.set_slot(2, 40, "new");
        assert_eq!(&*b.indexed_addresses(), &[10, 20, 30, 40]);
        assert_eq!(&*first, &[10, 20, 30], "выданный снимок неизменен");
        b.toggle(20, "remove");
        assert_eq!(&*b.indexed_addresses(), &[10, 30, 40]);
        assert!(b.remove(30));
        assert_eq!(&*b.indexed_addresses(), &[10, 40]);
        b.clear();
        let empty = b.indexed_addresses();
        assert!(empty.is_empty());
        b.clear();
        assert!(Arc::ptr_eq(&empty, &b.indexed_addresses()));
    }

    #[test]
    fn indexed_snapshot_survives_clone_and_same_size_store_replacement() {
        let mut original = Bookmarks::new();
        original.toggle(1, "one");
        original.toggle(3, "three");
        let old = original.indexed_addresses();
        let mut cloned = original.clone();
        assert!(Arc::ptr_eq(&old, &cloned.indexed_addresses()));
        cloned.toggle(1, "remove");
        cloned.toggle(2, "two");
        assert_eq!(&*cloned.indexed_addresses(), &[2, 3]);
        assert_eq!(&*original.indexed_addresses(), &[1, 3]);
        original = cloned;
        assert_eq!(&*original.indexed_addresses(), &[2, 3]);
        assert_eq!(&*old, &[1, 3]);
    }

    #[test]
    fn indexed_snapshot_matches_sorted_map_after_mixed_operations() {
        let mut b = Bookmarks::new();
        for index in 0..80u64 {
            let addr = index.wrapping_mul(37) % 53;
            match index % 4 {
                0 => {
                    b.toggle(addr, "toggle");
                }
                1 => b.set_slot((index % 10) as u8, addr, "slot"),
                2 => {
                    b.remove(addr);
                }
                _ if index % 19 == 0 => b.clear(),
                _ => {}
            }
            let oracle: Vec<_> = b.iter().map(|(addr, _)| addr).collect();
            assert_eq!(&*b.indexed_addresses(), oracle.as_slice());
        }
    }

    #[test]
    fn toggle_twice_removes() {
        let mut b = Bookmarks::new();
        assert!(b.toggle(0x10, "x"));
        assert!(b.contains(0x10));
        assert!(!b.toggle(0x10, "x"));
        assert!(!b.contains(0x10));
    }

    #[test]
    fn set_slot_moves_between_addresses() {
        let mut b = Bookmarks::new();
        b.set_slot(1, 0x10, "a");
        b.set_slot(1, 0x20, "b");
        assert_eq!(b.slot(1), Some(0x20));
        assert_eq!(b.get(0x10).unwrap().slot, None);
        assert!(b.contains(0x10), "закладка остаётся, уходит только слот");
    }

    #[test]
    fn iter_sorted_by_address() {
        let mut b = Bookmarks::new();
        b.toggle(0x30, "");
        b.toggle(0x10, "");
        b.toggle(0x20, "");
        let v: Vec<u64> = b.iter().map(|(a, _)| a).collect();
        assert_eq!(v, vec![0x10, 0x20, 0x30]);
        assert_eq!(b.next_after(0x20), Some(0x30));
        assert_eq!(b.next_after(0x30), Some(0x10), "циклически");
    }

    #[test]
    fn next_after_u64_max_does_not_overflow() {
        let mut b = Bookmarks::new();
        assert_eq!(b.next_after(u64::MAX), None);
        b.toggle(u64::MAX, "top");
        assert_eq!(
            b.next_after(u64::MAX),
            Some(u64::MAX),
            "единственная — сама"
        );
        assert_eq!(b.next_after(u64::MAX - 1), Some(u64::MAX));
        b.toggle(0x10, "low");
        assert_eq!(b.next_after(u64::MAX), Some(0x10), "циклически к началу");
    }
}
