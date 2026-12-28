//! Снимок ключей выделенных строк — для переноса выделения при смене
//! `rows_version`.
//!
//! Обновляется по разнице отрезков выделения: у строк, которые остались
//! выделенными, ключ берётся из прежнего снимка, источник спрашивается
//! только о новых. Shift+↓ на миллионном выделении — один запрос ключа, а не
//! миллион.

use egui_mods_core::MultiSelection;
use std::ops::Range;

#[derive(Clone, Debug, Default)]
pub(crate) struct SelectionKeys {
    /// `(строка, ключ)` по возрастанию строк; строк без ключа здесь нет.
    entries: Vec<(usize, u64)>,
    /// Отрезки, о строках которых источник уже спрошен.
    ranges: Vec<Range<usize>>,
    /// Поколение выделения, которому соответствует снимок.
    generation: Option<u64>,
    /// Версия строк сменилась, и снимок ей не подтверждён: переносить по нему
    /// можно, переиспользовать ключи при изменении выделения — нет.
    stale: bool,
}

impl SelectionKeys {
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.ranges.clear();
        self.generation = None;
        self.stale = false;
    }

    /// См. поле `stale`.
    pub(crate) fn mark_stale(&mut self) {
        self.stale = true;
    }

    pub(crate) fn entries(&self) -> &[(usize, u64)] {
        &self.entries
    }

    /// Описывает ли снимок текущее выделение.
    pub(crate) fn is_fresh(&self, selection: &MultiSelection) -> bool {
        self.generation == Some(selection.generation())
    }

    /// У каждой спрошенной строки есть ключ.
    pub(crate) fn is_complete(&self) -> bool {
        self.ranges
            .iter()
            .map(ExactSizeIterator::len)
            .sum::<usize>()
            == self.entries.len()
    }

    /// Привести снимок к `selection`. `key` вызывается только для строк,
    /// которых в снимке не было.
    pub(crate) fn sync(
        &mut self,
        selection: &MultiSelection,
        mut key: impl FnMut(usize) -> Option<u64>,
    ) {
        if self.is_fresh(selection) {
            return;
        }
        if self.stale {
            self.clear();
        }
        self.generation = Some(selection.generation());
        // Совпавшие отрезки в начале не трогаем.
        let same = self
            .ranges
            .iter()
            .zip(selection.ranges())
            .take_while(|(a, b)| **a == *b)
            .count();
        let old = self.ranges.split_off(same);
        self.ranges.extend(selection.ranges().skip(same));
        // Первая строка, с которой составы расходятся.
        let from = match (old.first(), self.ranges.get(same)) {
            (Some(o), Some(n)) if o.start == n.start => o.end.min(n.end),
            (Some(o), Some(n)) => o.start.min(n.start),
            (Some(r), None) | (None, Some(r)) => r.start,
            (None, None) => return,
        };
        let cut = self.entries.partition_point(|&(i, _)| i < from);
        let tail = self.entries.split_off(cut);
        let mut known = old.into_iter().peekable();
        for range in &self.ranges[same..] {
            let mut at = range.start.max(from);
            while at < range.end {
                while known.peek().is_some_and(|k| k.end <= at) {
                    known.next();
                }
                let next = known.peek().filter(|k| k.start < range.end);
                if let Some(k) = next.filter(|k| k.start <= at) {
                    let end = k.end.min(range.end);
                    let a = tail.partition_point(|&(i, _)| i < at);
                    let b = tail.partition_point(|&(i, _)| i < end);
                    self.entries.extend_from_slice(&tail[a..b]);
                    at = end;
                } else {
                    let end = next.map_or(range.end, |k| k.start);
                    self.entries
                        .extend((at..end).filter_map(|i| key(i).map(|k| (i, k))));
                    at = end;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Синхронизация с подсчётом запросов; сверяет снимок с полным обходом.
    fn sync(keys: &mut SelectionKeys, sel: &MultiSelection) -> usize {
        // У каждой седьмой строки ключа нет.
        let key = |i: usize| (i % 7 != 3).then_some(i as u64 * 10);
        let mut asked = 0;
        keys.sync(sel, |i| {
            asked += 1;
            key(i)
        });
        let full: Vec<_> = sel.iter().filter_map(|i| key(i).map(|k| (i, k))).collect();
        assert_eq!(keys.entries(), full);
        asked
    }

    #[test]
    fn only_newly_selected_rows_are_asked() {
        let mut keys = SelectionKeys::default();
        let mut sel = MultiSelection::new();
        sel.replace_range(100..10_100);
        assert_eq!(sync(&mut keys, &sel), 10_000);
        assert_eq!(sync(&mut keys, &sel), 0);
        // Хвост, голова, дырка в середине, склейка обратно.
        sel.set_anchor(Some(100));
        sel.range_to(10_100);
        assert_eq!(sync(&mut keys, &sel), 1);
        sel.replace_range(98..10_101);
        assert_eq!(sync(&mut keys, &sel), 2);
        sel.toggle(5_000);
        assert_eq!(sync(&mut keys, &sel), 0);
        sel.toggle(5_000);
        assert_eq!(sync(&mut keys, &sel), 1);
        sel.replace_ranges([0..50, 90..200, 300..400, 20_000..20_010]);
        assert_eq!(sync(&mut keys, &sel), 50 + 8 + 10);
        sel.clear();
        assert_eq!(sync(&mut keys, &sel), 0);
    }

    #[test]
    fn random_edits_match_a_full_walk() {
        let mut keys = SelectionKeys::default();
        let mut sel = MultiSelection::new();
        let mut x = 0x9E37_79B9_7F4A_7C15_u64;
        for _ in 0..3_000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let i = (x >> 20) as usize % 200;
            match x % 7 {
                0 => {
                    sel.single(i);
                }
                1 => {
                    sel.range_to(i);
                }
                2 => {
                    sel.range_add(i);
                }
                3 => {
                    sel.retain_below(i.max(100));
                }
                _ => {
                    sel.toggle(i);
                }
            }
            sync(&mut keys, &sel);
        }
    }

    #[test]
    fn a_stale_snapshot_is_not_reused() {
        let mut keys = SelectionKeys::default();
        let mut sel = MultiSelection::new();
        sel.replace_range(0..10);
        sync(&mut keys, &sel);
        keys.mark_stale();
        assert!(keys.is_fresh(&sel), "для переноса снимок ещё годен");
        sel.replace_range(0..11);
        assert_eq!(sync(&mut keys, &sel), 11);
    }
}
