//! Модель выделения строк.
//!
//! `Selection` — режим (нет / одна / много). `MultiSelection` — состояние
//! мультивыделения с якорем: одно множество индексов и одна опорная точка
//! для Shift-протяжки. Работаем в терминах индексов *исходного* списка, а не
//! отфильтрованного/отсортированного порядка — эту трансляцию делает
//! потребитель через свой кэш индексов.

use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Included};
use std::ops::Range;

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
/// Множество хранится **интервалами** (сплошными отрезками индексов) в
/// `BTreeMap`, плюс якорь — индекс, от которого начинается диапазон при
/// Shift+click / Shift+↓. Память и время большинства операций — от числа
/// отрезков `k`, а не от числа выделенных строк: Shift+click на 1 млн строк
/// или «выбрать всё» ([`Self::replace_range`]) — O(1) памяти.
///
/// Сложность: `contains` / `toggle` / `single` / `range_to` / `range_add` —
/// O(log k) (+ O(k) на освобождение прежних отрезков у `single`/`range_to`),
/// `len` — O(1), `retain_below` — O(log k), если ничего не выходит за
/// границу, `retain_below_shift` / `apply_eviction` — O(k) / O(k log v).
#[derive(Clone, Debug, Default)]
pub struct MultiSelection {
    /// `start → last` (включительно). Инварианты: отрезки не пересекаются
    /// и не соприкасаются (`next.start > prev.last + 1`), упорядочены.
    runs: BTreeMap<usize, usize>,
    /// Суммарное число индексов во всех отрезках (насыщающее — полный
    /// диапазон `0..=usize::MAX` не представим в `usize`).
    count: usize,
    anchor: Option<usize>,
    /// Поколение состава: растёт при каждом изменении множества. Дешёвый
    /// способ для потребителя понять «выделение менялось с прошлого
    /// кадра» без сравнения множеств (листингу нужно снимать адреса
    /// выделенных строк только при изменении).
    generation: u64,
}

/// Число индексов в отрезке `[start, last]` (насыщающее).
#[inline]
fn run_len(start: usize, last: usize) -> usize {
    (last - start).saturating_add(1)
}

impl MultiSelection {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Количество выделенных. O(1).
    #[must_use]
    pub fn len(&self) -> usize {
        self.count
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    /// Проверка вхождения. O(log k).
    #[must_use]
    pub fn contains(&self, idx: usize) -> bool {
        self.run_containing(idx).is_some()
    }

    /// Итератор по выделенным индексам в возрастающем порядке.
    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.runs.iter().flat_map(|(&s, &l)| s..=l)
    }

    /// Итератор по сплошным отрезкам выделения (полуоткрытые диапазоны,
    /// по возрастанию, не пересекаются и не соприкасаются). Удобно для
    /// экспорта больших выделений без поштучного обхода.
    ///
    /// Индекс `usize::MAX` в полуоткрытый диапазон не помещается — отрезок,
    /// заканчивающийся на нём, обрезается до `..usize::MAX`.
    pub fn ranges(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        self.runs.iter().map(|(&s, &l)| s..l.saturating_add(1))
    }

    /// Поколение состава — см. поле. Смена множества увеличивает поколение;
    /// методы `replace*` увеличивают его всегда, даже при том же результате.
    /// Изменение только якоря не увеличивает поколение.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn bump(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }

    /// Полностью очистить.
    pub fn clear(&mut self) {
        if !self.runs.is_empty() {
            self.bump();
        }
        self.runs.clear();
        self.count = 0;
        self.anchor = None;
    }

    /// Заменить выделение одной строкой (обычный клик).
    ///
    /// Возвращает `true`, если состав выделенных изменился.
    pub fn single(&mut self, idx: usize) -> bool {
        let changed = self.count != 1 || !self.contains(idx);
        if changed {
            self.set_single_run(idx, idx);
            self.bump();
        }
        self.anchor = Some(idx);
        changed
    }

    /// Переключить строку (Ctrl+click). Якорь двигается на неё.
    ///
    /// Возвращает `true`, если состав изменился (всегда `true`).
    pub fn toggle(&mut self, idx: usize) -> bool {
        let changed = if self.contains(idx) {
            self.remove_one(idx)
        } else {
            self.insert_run(idx, idx) > 0
        };
        self.anchor = Some(idx);
        if changed {
            self.bump();
        }
        changed
    }

    /// Растянуть от якоря до `idx` (Shift+click). Если якоря нет — назначает
    /// им `idx`. Прежнее выделение стирается, якорь остаётся прежним.
    /// O(log k) + освобождение прежних отрезков, O(1) памяти.
    ///
    /// Возвращает `true`, если состав изменился.
    pub fn range_to(&mut self, idx: usize) -> bool {
        let Some(anchor) = self.anchor else {
            return self.single(idx);
        };
        let (lo, hi) = if anchor <= idx {
            (anchor, idx)
        } else {
            (idx, anchor)
        };
        let unchanged = self.runs.len() == 1 && self.runs.get(&lo) == Some(&hi);
        if unchanged {
            return false;
        }
        self.set_single_run(lo, hi);
        self.bump();
        true
    }

    /// Добавить диапазон от якоря до `idx` без сброса прежнего выделения
    /// (Ctrl+Shift+click). Якорь переезжает на `idx`.
    pub fn range_add(&mut self, idx: usize) -> bool {
        let anchor = self.anchor.unwrap_or(idx);
        let (lo, hi) = if anchor <= idx {
            (anchor, idx)
        } else {
            (idx, anchor)
        };
        let changed = self.insert_run(lo, hi) > 0;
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
    ///
    /// Идущие подряд индексы склеиваются в отрезки на лету, так что
    /// `replace(0..n)` занимает O(1) памяти (но O(n) времени на обход
    /// итератора — для «выбрать всё» быстрее [`Self::replace_range`]).
    /// Поколение растёт всегда.
    pub fn replace<I: IntoIterator<Item = usize>>(&mut self, indices: I) {
        self.runs.clear();
        self.count = 0;
        for i in indices {
            self.insert_run(i, i);
        }
        self.fix_anchor_after_replace();
        self.bump();
    }

    /// Заменить выделение сплошным диапазоном `range` — O(1) по времени и
    /// памяти (плюс освобождение прежних отрезков). Семантика та же, что у
    /// `replace(range)`: якорь сохраняется, если попал в диапазон, иначе —
    /// первый индекс диапазона (или `None` для пустого). Поколение растёт
    /// всегда.
    pub fn replace_range(&mut self, range: Range<usize>) {
        if range.is_empty() {
            self.runs.clear();
            self.count = 0;
        } else {
            self.set_single_run(range.start, range.end - 1);
        }
        self.fix_anchor_after_replace();
        self.bump();
    }

    /// Заменить выделение объединением полуоткрытых диапазонов без обхода
    /// отдельных индексов. Пустые диапазоны игнорируются; порядок произвольный,
    /// пересечения и соседние отрезки склеиваются. O(k log k) по числу диапазонов,
    /// O(k) памяти, независимо от числа выделенных индексов.
    ///
    /// Якорь сохраняется, если входит в результат, иначе становится первым
    /// индексом (или `None`). Как у [`Self::replace`], поколение растёт всегда.
    /// Возвращает `true`, если состав множества действительно изменился.
    pub fn replace_ranges<I: IntoIterator<Item = Range<usize>>>(&mut self, ranges: I) -> bool {
        let old = std::mem::take(&mut self.runs);
        self.count = 0;
        for range in ranges {
            if !range.is_empty() {
                self.insert_run(range.start, range.end - 1);
            }
        }
        let changed = self.runs != old;
        self.fix_anchor_after_replace();
        self.bump();
        changed
    }

    /// Убрать индексы, которые вышли за границу списка (например, после
    /// удаления строк). Возвращает `true`, если что-то реально удалилось.
    ///
    /// O(log k), если все индексы уже `< total` (обычный случай — вызов
    /// каждый кадр), иначе O(log k + удалённые отрезки).
    pub fn retain_below(&mut self, total: usize) -> bool {
        let changed = match self.runs.last_key_value() {
            Some((_, &last)) if last >= total => {
                // Отрезки, начинающиеся на/за границей, — целиком.
                let tail = self.runs.split_off(&total);
                for (s, l) in tail {
                    self.count -= run_len(s, l);
                }
                // Последний оставшийся может торчать за границу — подрезаем.
                if let Some(mut e) = self.runs.last_entry() {
                    let (s, l) = (*e.key(), *e.get());
                    if l >= total {
                        // s < total (иначе ушёл бы в split_off) → total ≥ 1.
                        self.count -= run_len(s, l) - run_len(s, total - 1);
                        *e.get_mut() = total - 1;
                    }
                }
                true
            }
            _ => false,
        };
        if let Some(a) = self.anchor
            && a >= total
        {
            self.anchor = self.max();
        }
        if changed {
            self.bump();
        }
        changed
    }

    /// Сдвинуть все индексы **на 1 вниз** после FIFO-eviction row 0.
    /// Row 0 удаляется. Использовать в связке с [`RingBuffer::push`](crate::RingBuffer::push),
    /// возвращающим флаг eviction. O(k).
    ///
    /// Возвращает `true`, если состав set-а поменялся (для непустого
    /// выделения — всегда: индексы сдвинулись, даже если row 0 не был
    /// выделен).
    pub fn retain_below_shift(&mut self) -> bool {
        self.retain_prefix_shift(1)
    }

    /// Удалить prefix строк и сдвинуть оставшиеся индексы одним batch.
    /// O(числа интервалов), без поштучного обхода большого Ctrl+A.
    pub fn retain_prefix_shift(&mut self, prefix: usize) -> bool {
        if prefix == 0 {
            return false;
        }
        if self.runs.is_empty() {
            self.anchor = None;
            return false;
        }
        self.runs = std::mem::take(&mut self.runs)
            .into_iter()
            .filter_map(|(start, last)| {
                let last = last.checked_sub(prefix)?;
                Some((start.saturating_sub(prefix), last))
            })
            .collect();
        self.count = self.runs.iter().fold(0usize, |count, (&start, &last)| {
            count.saturating_add(run_len(start, last))
        });
        self.anchor = self.anchor.and_then(|a| a.checked_sub(prefix));
        self.bump();
        true
    }

    /// Пере-map всех индексов после **batch-eviction** через
    /// [`crate::EvictionReport`]. Выкинутые индексы уходят из set, остальные
    /// сдвигаются на число выкинутых-до-них жертв. Возвращает `true`, если
    /// состав set-а поменялся. O(k log v).
    pub fn apply_eviction(&mut self, report: &crate::EvictionReport) -> bool {
        if report.is_empty() {
            return false;
        }
        let old = std::mem::take(&mut self.runs);
        self.count = 0;
        // Выживший «хвост» сплошного отрезка после сжатия остаётся сплошным:
        // выкинутые внутри него просто «схлопывают» дырки.
        for (&s, &l) in &old {
            let below_start = report.count_below(s);
            let inside = report.count_at_or_below(l) - below_start;
            let survivors = run_len(s, l) - inside;
            if survivors > 0 {
                let new_s = s - below_start;
                self.insert_run(new_s, new_s + (survivors - 1));
            }
        }
        self.anchor = self.anchor.and_then(|a| report.remap_index(a));
        let changed = old != self.runs;
        if changed {
            self.bump();
        }
        changed
    }

    // ─── Внутренности интервального хранилища ─────────────────────────

    /// Наибольший выделенный индекс.
    fn max(&self) -> Option<usize> {
        self.runs.last_key_value().map(|(_, &l)| l)
    }

    /// Отрезок, содержащий `idx`.
    fn run_containing(&self, idx: usize) -> Option<(usize, usize)> {
        self.runs
            .range(..=idx)
            .next_back()
            .filter(|&(_, &l)| idx <= l)
            .map(|(&s, &l)| (s, l))
    }

    /// Сделать множество ровно одним отрезком `[lo, hi]`.
    fn set_single_run(&mut self, lo: usize, hi: usize) {
        debug_assert!(lo <= hi);
        self.runs.clear();
        self.runs.insert(lo, hi);
        self.count = run_len(lo, hi);
    }

    /// Якорь после `replace*`: сохраняется, если остался внутри множества,
    /// иначе — наименьший индекс (или `None`).
    fn fix_anchor_after_replace(&mut self) {
        // `unwrap_or(usize::MAX)` — поведение исходной реализации: при
        // `anchor == None` и выделенном `usize::MAX` якорь остаётся `None`.
        if !self.contains(self.anchor.unwrap_or(usize::MAX)) {
            self.anchor = self.runs.first_key_value().map(|(&s, _)| s);
        }
    }

    /// Объединить множество с отрезком `[lo, hi]`. Возвращает число реально
    /// добавленных индексов (0 — состав не изменился). O(log k + поглощённые).
    fn insert_run(&mut self, lo: usize, hi: usize) -> usize {
        debug_assert!(lo <= hi);
        // Быстрый путь: дописывание к последнему отрезку (стриминг, `replace`
        // возрастающей последовательностью) — правка значения на месте.
        if let Some(mut e) = self.runs.last_entry() {
            let (s, l) = (*e.key(), *e.get());
            if s <= lo && lo <= l.saturating_add(1) {
                if hi <= l {
                    return 0;
                }
                *e.get_mut() = hi;
                let added = hi - l;
                self.count = self.count.saturating_add(added);
                return added;
            }
        }
        let mut new_lo = lo;
        let mut new_hi = hi;
        let mut absorbed = 0usize;
        // Левый сосед: начинается не правее lo и касается/перекрывает.
        if let Some((&s, &l)) = self.runs.range(..=lo).next_back()
            && l.saturating_add(1) >= lo
        {
            if l >= hi {
                return 0; // целиком внутри
            }
            new_lo = s;
            absorbed = absorbed.saturating_add(run_len(s, l));
            self.runs.remove(&s);
        }
        // Правые: начинаются в (lo, hi + 1]. Поглощённый может вытянуть
        // new_hi, но следующий за ним по инварианту не касается его.
        let upper = hi.saturating_add(1);
        while let Some((&s, &l)) = self.runs.range((Excluded(lo), Included(upper))).next() {
            new_hi = new_hi.max(l);
            absorbed = absorbed.saturating_add(run_len(s, l));
            self.runs.remove(&s);
        }
        self.runs.insert(new_lo, new_hi);
        let added = run_len(new_lo, new_hi).saturating_sub(absorbed);
        self.count = self.count.saturating_add(added);
        added
    }

    /// Убрать один индекс. `false` — его не было. O(log k).
    fn remove_one(&mut self, idx: usize) -> bool {
        let Some((s, l)) = self.run_containing(idx) else {
            return false;
        };
        self.runs.remove(&s);
        if s < idx {
            self.runs.insert(s, idx - 1);
        }
        if idx < l {
            self.runs.insert(idx + 1, l);
        }
        self.count -= 1;
        true
    }

    /// Проверка инвариантов (только тесты).
    #[cfg(test)]
    fn check_invariants(&self) {
        let mut prev: Option<usize> = None;
        let mut total = 0usize;
        for (&s, &l) in &self.runs {
            assert!(s <= l, "пустой/перевёрнутый отрезок {s}..={l}");
            if let Some(p) = prev {
                assert!(s > p + 1, "отрезки касаются/пересекаются: …{p}, {s}…");
            }
            prev = Some(l);
            total = total.saturating_add(run_len(s, l));
        }
        assert_eq!(total, self.count, "count разошёлся с отрезками");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EvictionReport;
    use std::collections::BTreeSet;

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
        assert!(!s.range_to(1), "тот же диапазон — без изменений");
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
    fn retain_below_splits_run() {
        let mut s = MultiSelection::new();
        s.single(3);
        s.range_to(10);
        let g = s.generation();
        assert!(!s.retain_below(11), "всё уже ниже границы");
        assert_eq!(s.generation(), g);
        assert!(s.retain_below(6));
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![3, 4, 5]);
        assert_eq!(s.len(), 3);
        assert!(s.retain_below(0));
        assert!(s.is_empty());
        assert_eq!(s.anchor(), None);
        s.check_invariants();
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

    #[test]
    fn huge_range_is_constant_memory() {
        let mut s = MultiSelection::new();
        s.single(0);
        s.range_to(999_999);
        assert_eq!(s.len(), 1_000_000);
        assert_eq!(s.runs.len(), 1);
        s.replace(0..1_000_000);
        assert_eq!(s.runs.len(), 1);
        s.replace_range(0..2_000_000);
        assert_eq!(s.len(), 2_000_000);
        assert!(s.contains(1_999_999) && !s.contains(2_000_000));
        s.toggle(500);
        assert_eq!(s.runs.len(), 2);
        assert_eq!(s.len(), 1_999_999);
        assert_eq!(s.ranges().collect::<Vec<_>>(), vec![0..500, 501..2_000_000]);
    }

    #[test]
    fn usize_max_edges() {
        let mut s = MultiSelection::new();
        assert!(s.single(usize::MAX));
        assert!(s.contains(usize::MAX));
        assert!(s.range_add(usize::MAX - 2));
        assert_eq!(s.len(), 3);
        assert!(s.retain_below(usize::MAX));
        assert_eq!(s.len(), 2);
        assert_eq!(s.anchor(), Some(usize::MAX - 2));
        s.check_invariants();
        assert!(s.toggle(usize::MAX));
        assert!(s.toggle(usize::MAX));
        s.check_invariants();
    }

    #[test]
    fn replace_range_semantics_match_replace() {
        let mut a = MultiSelection::new();
        let mut b = MultiSelection::new();
        for s in [&mut a, &mut b] {
            s.single(7);
        }
        a.replace(5..10);
        b.replace_range(5..10);
        assert_eq!(a.iter().collect::<Vec<_>>(), b.iter().collect::<Vec<_>>());
        assert_eq!(a.anchor(), Some(7));
        assert_eq!(b.anchor(), Some(7));
        a.replace(20..30);
        b.replace_range(20..30);
        assert_eq!(a.anchor(), Some(20));
        assert_eq!(b.anchor(), Some(20));
        a.replace(std::iter::empty());
        b.replace_range(0..0);
        assert!(a.is_empty() && b.is_empty());
        assert_eq!(a.anchor(), None);
        assert_eq!(b.anchor(), None);
    }

    #[test]
    fn apply_eviction_compacts_and_merges_runs() {
        let mut s = MultiSelection::new();
        s.replace([1, 2, 3, 5, 6, 9]);
        s.set_anchor(Some(6));
        // Жертвы 3 и 4 → отрезки [1..=3] и [5..=6] после сжатия склеиваются.
        let r = EvictionReport::from_list(vec![3, 4], 10);
        assert!(s.apply_eviction(&r));
        assert_eq!(s.iter().collect::<Vec<_>>(), vec![1, 2, 3, 4, 7]);
        assert_eq!(s.runs.len(), 2);
        assert_eq!(s.anchor(), Some(4));
        s.check_invariants();
        // Жертвы выше выделения — состав не меняется.
        let g = s.generation();
        assert!(!s.apply_eviction(&EvictionReport::from_range(8..10, 10)));
        assert_eq!(s.generation(), g);
    }

    // ─── Сверка с эталонной реализацией на BTreeSet ───────────────────

    /// Прежняя реализация `MultiSelection` один-в-один (эталон семантики).
    #[derive(Default)]
    struct Model {
        set: BTreeSet<usize>,
        anchor: Option<usize>,
        generation: u64,
    }

    impl Model {
        fn bump(&mut self) {
            self.generation = self.generation.wrapping_add(1);
        }
        fn clear(&mut self) {
            if !self.set.is_empty() {
                self.bump();
            }
            self.set.clear();
            self.anchor = None;
        }
        fn single(&mut self, idx: usize) -> bool {
            let changed = self.set.len() != 1 || !self.set.contains(&idx);
            self.set.clear();
            self.set.insert(idx);
            self.anchor = Some(idx);
            if changed {
                self.bump();
            }
            changed
        }
        fn toggle(&mut self, idx: usize) -> bool {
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
        fn range_to(&mut self, idx: usize) -> bool {
            let Some(anchor) = self.anchor else {
                return self.single(idx);
            };
            let (lo, hi) = (anchor.min(idx), anchor.max(idx));
            let old = std::mem::take(&mut self.set);
            self.set.extend(lo..=hi);
            let changed = self.set != old;
            if changed {
                self.bump();
            }
            changed
        }
        fn range_add(&mut self, idx: usize) -> bool {
            let anchor = self.anchor.unwrap_or(idx);
            let (lo, hi) = (anchor.min(idx), anchor.max(idx));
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
        fn replace(&mut self, indices: impl IntoIterator<Item = usize>) {
            self.set = indices.into_iter().collect();
            if !self.set.contains(&self.anchor.unwrap_or(usize::MAX)) {
                self.anchor = self.set.iter().next().copied();
            }
            self.bump();
        }
        fn retain_below(&mut self, total: usize) -> bool {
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
        fn retain_below_shift(&mut self) -> bool {
            if self.set.is_empty() {
                self.anchor = None;
                return false;
            }
            let old = std::mem::take(&mut self.set);
            self.set
                .extend(old.into_iter().filter(|&r| r > 0).map(|r| r - 1));
            self.anchor = match self.anchor {
                Some(0) | None => None,
                Some(a) => Some(a - 1),
            };
            self.bump();
            true
        }
        fn apply_eviction(&mut self, report: &EvictionReport) -> bool {
            if report.is_empty() {
                return false;
            }
            let before = self.set.clone();
            let old = std::mem::take(&mut self.set);
            self.set
                .extend(old.into_iter().filter_map(|r| report.remap_index(r)));
            self.anchor = self.anchor.and_then(|a| report.remap_index(a));
            let changed = before != self.set;
            if changed {
                self.bump();
            }
            changed
        }
    }

    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.0 >> 33
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    #[test]
    fn randomized_against_btreeset_model() {
        let mut rng = Lcg(0xDEC0_DE5E_1EC7);
        for round in 0..300 {
            let span = 4 + rng.below(60);
            let mut s = MultiSelection::new();
            let mut m = Model::default();
            for step in 0..200 {
                let op = rng.below(100);
                let i = rng.below(span);
                let tag = format!("round {round}, step {step}, op {op}, i {i}");
                match op {
                    0..=14 => assert_eq!(s.single(i), m.single(i), "{tag}"),
                    15..=39 => assert_eq!(s.toggle(i), m.toggle(i), "{tag}"),
                    40..=51 => assert_eq!(s.range_to(i), m.range_to(i), "{tag}"),
                    52..=61 => assert_eq!(s.range_add(i), m.range_add(i), "{tag}"),
                    62..=65 => {
                        let v: Vec<usize> = (0..rng.below(8)).map(|_| rng.below(span)).collect();
                        s.replace(v.iter().copied());
                        m.replace(v);
                    }
                    66..=67 => {
                        let hi = rng.below(span);
                        let lo = rng.below(hi + 1);
                        s.replace_range(lo..hi);
                        m.replace(lo..hi);
                    }
                    68..=75 => assert_eq!(s.retain_below(i), m.retain_below(i), "{tag}"),
                    76..=83 => {
                        assert_eq!(s.retain_below_shift(), m.retain_below_shift(), "{tag}");
                    }
                    84..=93 => {
                        let len = span;
                        let report = if rng.below(3) == 0 {
                            let hi = rng.below(len + 1);
                            let lo = rng.below(hi + 1);
                            EvictionReport::from_range(lo..hi, len)
                        } else {
                            let mut v: Vec<usize> =
                                (0..rng.below(10)).map(|_| rng.below(len)).collect();
                            v.sort_unstable();
                            v.dedup();
                            EvictionReport::from_list(v, len)
                        };
                        assert_eq!(
                            s.apply_eviction(&report),
                            m.apply_eviction(&report),
                            "{tag}"
                        );
                    }
                    94..=95 => {
                        s.clear();
                        m.clear();
                    }
                    _ => {
                        let a = if rng.below(4) == 0 { None } else { Some(i) };
                        s.set_anchor(a);
                        m.anchor = a;
                    }
                }
                s.check_invariants();
                assert!(s.iter().eq(m.set.iter().copied()), "{tag}: состав");
                assert_eq!(s.len(), m.set.len(), "{tag}: len");
                assert_eq!(s.is_empty(), m.set.is_empty(), "{tag}: is_empty");
                assert_eq!(s.anchor(), m.anchor, "{tag}: якорь");
                assert_eq!(s.generation(), m.generation, "{tag}: поколение");
                for j in 0..span + 2 {
                    assert_eq!(s.contains(j), m.set.contains(&j), "{tag}: contains({j})");
                }
                let from_ranges: Vec<usize> = s.ranges().flatten().collect();
                assert!(
                    from_ranges.iter().copied().eq(m.set.iter().copied()),
                    "{tag}"
                );
            }
        }
    }

    #[test]
    fn replace_ranges_matches_randomized_union_and_anchor_model() {
        let mut rng = Lcg(0x0A05_1A7E_2A15);
        let mut selection = MultiSelection::new();
        let mut model = Model::default();
        for round in 0..1000 {
            let anchor = if rng.below(4) == 0 {
                None
            } else {
                Some(rng.below(70))
            };
            selection.set_anchor(anchor);
            model.anchor = anchor;
            let ranges: Vec<Range<usize>> = (0..rng.below(20))
                .map(|_| rng.below(70)..rng.below(70))
                .collect();
            let old = model.set.clone();
            model.replace(ranges.iter().cloned().flatten());
            assert_eq!(
                selection.replace_ranges(ranges),
                old != model.set,
                "round {round}"
            );
            selection.check_invariants();
            assert!(
                selection.iter().eq(model.set.iter().copied()),
                "round {round}"
            );
            assert_eq!(selection.len(), model.set.len());
            assert_eq!(selection.anchor(), model.anchor);
            assert_eq!(selection.generation(), model.generation);
        }
    }

    #[test]
    fn replace_ranges_large_and_max_boundaries_without_expansion() {
        let mut selection = MultiSelection::new();
        selection.set_anchor(Some(400_000));
        assert!(selection.replace_ranges([300_000..600_000, 0..300_000, 700_000..1_000_000]));
        assert_eq!(selection.len(), 900_000);
        assert_eq!(
            selection.ranges().collect::<Vec<_>>(),
            vec![0..600_000, 700_000..1_000_000]
        );
        assert_eq!(selection.anchor(), Some(400_000));
        let generation = selection.generation();
        assert!(!selection.replace_ranges([700_000..1_000_000, 0..600_000]));
        assert_eq!(selection.generation(), generation.wrapping_add(1));
        selection.check_invariants();

        assert!(selection.replace_ranges([usize::MAX - 2..usize::MAX, 0..1]));
        assert_eq!(selection.len(), 3);
        assert!(selection.contains(usize::MAX - 1));
        assert!(!selection.contains(usize::MAX));
        assert_eq!(selection.anchor(), Some(0));
        selection.check_invariants();

        assert!(selection.replace_ranges(std::iter::once(0..usize::MAX)));
        assert_eq!(selection.len(), usize::MAX);
        assert!(selection.contains(usize::MAX - 1));
        selection.check_invariants();
        assert!(selection.replace_ranges(std::iter::once(usize::MAX..usize::MAX)));
        assert!(selection.is_empty());
        assert_eq!(selection.anchor(), None);
    }
}

#[cfg(test)]
mod fifo_batch_tests {
    use super::*;
    #[test]
    fn prefix_batch_matches_point_model_and_preserves_max_index() {
        for prefix in 0..40 {
            let mut selection = MultiSelection::new();
            selection.replace((0..30).filter(|i| i % 3 != 0));
            let expected: Vec<_> = selection
                .iter()
                .filter_map(|i| i.checked_sub(prefix))
                .collect();
            selection.retain_prefix_shift(prefix);
            assert_eq!(selection.iter().collect::<Vec<_>>(), expected);
            assert_eq!(selection.len(), expected.len());
        }
        let mut selection = MultiSelection::new();
        selection.toggle(usize::MAX);
        assert!(selection.retain_prefix_shift(usize::MAX));
        assert_eq!(selection.iter().collect::<Vec<_>>(), [0]);
        assert_eq!(selection.len(), 1);
    }
}
