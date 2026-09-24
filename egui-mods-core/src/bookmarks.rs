//! Закладки — по адресам, с необязательными слотами 0–9.

use smol_str::SmolStr;
use std::collections::BTreeMap;

/// Одна закладка.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookmarkEntry {
    /// Быстрый слот `Ctrl+0..9` — уникален среди закладок.
    pub slot: Option<u8>,
    /// Подпись для списка — обычно код-часть строки на момент установки.
    pub label: SmolStr,
}

/// Набор закладок, упорядоченный по адресу.
#[derive(Clone, Debug, Default)]
pub struct Bookmarks {
    map: BTreeMap<u64, BookmarkEntry>,
}

impl Bookmarks {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Переключить закладку. Возвращает `true`, если закладка добавлена.
    pub fn toggle(&mut self, addr: u64, label: &str) -> bool {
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
        self.map.remove(&addr).is_some()
    }

    pub fn clear(&mut self) {
        self.map.clear();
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
