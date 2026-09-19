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
    /// Поколение состава: растёт при каждом изменении множества. Дешёвый
    /// способ для потребителя понять «выделение менялось с прошлого
    /// кадра» без сравнения множеств (листингу нужно снимать адреса
    /// выделенных строк только при изменении).
    generation: u64,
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

    /// Поколение состава — см. поле. Меняется только вместе с составом
    /// (якорь не в счёт).
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn bump(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }

    /// Полностью очистить.
    pub fn clear(&mut self) {
        if !self.set.is_empty() {
            self.bump();
        }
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
        if changed {
            self.bump();
        }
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
        if changed {
            self.bump();
        }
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
        let changed = self.set != old;
        if changed {
            self.bump();
        }
        changed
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
        if changed {
            self.bump();
        }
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
        self.bump();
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
        let changed = before != self.set.len();
        if changed {
            self.bump();
        }
        changed
    }

    /// Сдвинуть все индексы **на 1 вниз** после FIFO-eviction row 0.
    /// Row 0 удаляется. Использовать в связке с [`RingBuffer::push`](crate::RingBuffer::push),
    /// возвращающим флаг eviction.
    ///
    /// Возвращает `true`, если состав set-а поменялся (в том числе если
    /// row 0 был выделен и его теперь нет).
    pub fn retain_below_shift(&mut self) -> bool {
        if self.set.is_empty() {
            self.anchor = None;
            return false;
        }
        let old: std::collections::BTreeSet<usize> = std::mem::take(&mut self.set);
        for r in old {
            if r > 0 {
                self.set.insert(r - 1);
            }
        }
        self.anchor = match self.anchor {
            Some(0) | None => None,
            Some(a) => Some(a - 1),
        };
        self.bump();
        true
    }

    /// Пере-map всех индексов после **batch-eviction** через
    /// [`crate::EvictionReport`]. Выкинутые индексы уходят из set, остальные
    /// сдвигаются на число выкинутых-до-них жертв. Возвращает `true`, если
    /// состав set-а или якоря поменялся.
    pub fn apply_eviction(&mut self, report: &crate::EvictionReport) -> bool {
        if report.is_empty() {
            return false;
        }
        let before = self.set.clone();
        let old: std::collections::BTreeSet<usize> = std::mem::take(&mut self.set);
        for r in old {
            if let Some(new_r) = report.remap_index(r) {
                self.set.insert(new_r);
            }
        }
        self.anchor = self.anchor.and_then(|a| report.remap_index(a));
        let changed = before != self.set;
        if changed {
            self.bump();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_tracks_content_changes() {
        let mut s = MultiSelection::new();
        let g0 = s.generation();
        s.single(1);
        assert_ne!(s.generation(), g0);
        let g1 = s.generation();
        s.single(1); // состав тот же — поколение не двигается
        assert_eq!(s.generation(), g1);
        s.set_anchor(Some(0)); // якорь — не состав
        assert_eq!(s.generation(), g1);
        s.toggle(2);
        assert_ne!(s.generation(), g1);
    }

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

    #[test]
    fn retain_below_shift_drops_zero_and_shifts_rest() {
        let mut s = MultiSelection::new();
        s.single(0); // Row 0 — вытеснится
        s.toggle(3);
        s.toggle(5);
        assert!(s.retain_below_shift());
        // Row 0 удалён, остальные −1.
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![2, 4]);
    }

    #[test]
    fn retain_below_shift_updates_anchor() {
        let mut s = MultiSelection::new();
        s.single(0);
        s.retain_below_shift();
        // Row 0 был anchor'ом → должен обнулиться.
        assert_eq!(s.anchor(), None);

        let mut s2 = MultiSelection::new();
        s2.single(3);
        s2.retain_below_shift();
        assert_eq!(s2.anchor(), Some(2));
    }

    #[test]
    fn retain_below_shift_fast_path_when_empty() {
        let mut s = MultiSelection::new();
        assert!(
            !s.retain_below_shift(),
            "пустое множество — ничего не меняется"
        );
    }
}
