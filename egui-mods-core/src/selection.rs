//! Модель выделения строк.
//!
//! `Selection` — режим (нет / одна / много). `MultiSelection` — состояние
//! мультивыделения с якорем: одно множество индексов и одна опорная точка
//! для Shift-протяжки. Работаем в терминах индексов *исходного* списка, а не
//! отфильтрованного/отсортированного порядка — эту трансляцию делает
//! потребитель через свой кэш индексов.

use std::collections::BTreeSet;

/// Режим выделения строк.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Selection {
    #[default]
    None,
    Single,
    Multi,
}

/// Состояние мультивыделения.
///
/// Держит `BTreeSet` (упорядоченный, стабильный обход), плюс якорь — индекс,
/// от которого начинается диапазон при Shift+click / Shift+↓.
#[derive(Clone, Debug, Default)]
pub struct MultiSelection {
    set: BTreeSet<usize>,
    anchor: Option<usize>,
}

impl MultiSelection {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Количество выделенных.
    #[must_use]
    pub fn len(&self) -> usize {
        self.set.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.set.is_empty()
    }

    /// Проверка вхождения.
    #[must_use]
    pub fn contains(&self, idx: usize) -> bool {
        self.set.contains(&idx)
    }

    /// Итератор по выделенным индексам в возрастающем порядке.
    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.set.iter().copied()
    }

    /// Полностью очистить.
    pub fn clear(&mut self) {
        self.set.clear();
        self.anchor = None;
    }

    /// Заменить выделение одной строкой (обычный клик).
    ///
    /// Возвращает `true`, если состав выделенных изменился.
    pub fn single(&mut self, idx: usize) -> bool {
        let changed = self.set.len() != 1 || !self.set.contains(&idx);
        self.set.clear();
        self.set.insert(idx);
        self.anchor = Some(idx);
        changed
    }

    /// Переключить строку (Ctrl+click). Якорь двигается на неё.
    ///
    /// Возвращает `true`, если состав изменился.
    pub fn toggle(&mut self, idx: usize) -> bool {
        let changed = if self.set.contains(&idx) {
            self.set.remove(&idx)
        } else {
            self.set.insert(idx)
        };
        self.anchor = Some(idx);
        changed
    }

    /// Растянуть от якоря до `idx` (Shift+click). Если якоря нет — назначает
    /// им `idx`. Прежнее выделение стирается, якорь остаётся прежним.
    ///
    /// Возвращает `true`, если состав изменился.
    pub fn range_to(&mut self, idx: usize) -> bool {
        let anchor = match self.anchor {
            Some(a) => a,
            None => {
                return self.single(idx);
            }
        };
        let (lo, hi) = if anchor <= idx {
            (anchor, idx)
        } else {
            (idx, anchor)
        };
        let old: BTreeSet<usize> = std::mem::take(&mut self.set);
        for i in lo..=hi {
            self.set.insert(i);
        }
        self.set != old
    }

    /// Добавить диапазон от якоря до `idx` без сброса прежнего выделения
    /// (Ctrl+Shift+click).
    pub fn range_add(&mut self, idx: usize) -> bool {
        let anchor = self.anchor.unwrap_or(idx);
        let (lo, hi) = if anchor <= idx {
            (anchor, idx)
        } else {
            (idx, anchor)
        };
        let mut changed = false;
        for i in lo..=hi {
            changed |= self.set.insert(i);
        }
        self.anchor = Some(idx);
        changed
    }

    /// Якорь текущего выделения (для Shift-протяжки от последней клавиатурной/
    /// мышиной точки).
    #[must_use]
    pub fn anchor(&self) -> Option<usize> {
        self.anchor
    }

    /// Принудительно задать якорь (например, при инициализации фокуса).
    pub fn set_anchor(&mut self, idx: Option<usize>) {
        self.anchor = idx;
    }

    /// Заменить выделение переданным множеством. Полезно для «выбрать всё».
    pub fn replace<I: IntoIterator<Item = usize>>(&mut self, indices: I) {
        self.set = indices.into_iter().collect();
        if !self.set.contains(&self.anchor.unwrap_or(usize::MAX)) {
            self.anchor = self.set.iter().next().copied();
        }
    }

    /// Убрать индексы, которые вышли за границу списка (например, после
    /// удаления строк). Возвращает `true`, если что-то реально удалилось.
    pub fn retain_below(&mut self, total: usize) -> bool {
        let before = self.set.len();
        self.set.retain(|&i| i < total);
        if let Some(a) = self.anchor
            && a >= total
        {
            self.anchor = self.set.iter().next_back().copied();
        }
        before != self.set.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_replaces() {
        let mut s = MultiSelection::new();
        assert!(s.single(3));
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![3]);
        assert!(s.single(7));
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![7]);
        assert_eq!(s.anchor(), Some(7));
    }

    #[test]
    fn single_same_row_unchanged() {
        let mut s = MultiSelection::new();
        s.single(3);
        assert!(!s.single(3), "тот же индекс — состав не менялся");
    }

    #[test]
    fn toggle_adds_and_removes() {
        let mut s = MultiSelection::new();
        s.single(2);
        assert!(s.toggle(5));
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![2, 5]);
        assert!(s.toggle(2));
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![5]);
    }

    #[test]
    fn range_from_anchor() {
        let mut s = MultiSelection::new();
        s.single(2);
        assert!(s.range_to(5));
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![2, 3, 4, 5]);
        // Якорь на месте — снова протянем к 1.
        assert!(s.range_to(1));
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn range_add_keeps_previous() {
        let mut s = MultiSelection::new();
        s.single(0);
        s.toggle(10);
        // Якорь сейчас на 10. Ctrl+Shift+click 12 расширяет от 10 до 12.
        assert!(s.range_add(12));
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![0, 10, 11, 12]);
    }

    #[test]
    fn retain_below_trims() {
        let mut s = MultiSelection::new();
        s.single(2);
        s.toggle(5);
        s.toggle(9);
        assert!(s.retain_below(6));
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![2, 5]);
        assert!(s.anchor().is_some_and(|a| a < 6));
    }
}
