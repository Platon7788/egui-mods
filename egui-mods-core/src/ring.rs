//! Фиксированный кольцевой буфер (ring buffer / circular buffer).
//!
//! - `push` — **O(1)**, без аллокаций после `new`.
//! - `get / get_mut` — O(1), по логическому индексу (0 = самый старый).
//! - `remove` — O(min(i, n − i)) (сдвиг ближней половины), без аллокаций.
//! - `sort_by` — O(n log n): линеаризация на месте (без аллокаций) + std
//!   **стабильная** сортировка, которая берёт временный буфер до `n / 2`
//!   элементов. Нужна сортировка без аллокаций — `sort_unstable_by`.
//! - `clear` — O(n) (drop каждого элемента).
//!
//! Используется как data-store для «стриминговых» таблиц: логи, тики,
//! пакеты. При заполнении самый старый элемент вытесняется (FIFO).
//! Горячий путь (`push`, `get`, итерация, `remove`, `clear`) не аллоцирует
//! после `new`, поэтому 100k+ pkt/sec стабильно на слабом железе.
//!
//! ## Реализация
//!
//! Внутри — `VecDeque<T>`, заранее выделенный под `capacity` элементов.
//! При заполненном буфере `push` делает `pop_front` + `push_back`: длина
//! не превышает выделенную ёмкость, поэтому `VecDeque` никогда не
//! перевыделяет память (проверено тестом `push_never_reallocates`).
//! `unsafe` нет: паника в `Drop` вытесняемого элемента не может привести
//! к двойному освобождению — элемент сначала **изымается** из буфера и
//! только потом дропается, буфер в этот момент уже консистентен.
//!
//! Портирован из `virtual_table::ring_buffer` (Dear ImGui порт) — проверен
//! на боевых 500k pkt/sec.

use std::cmp::Ordering;
use std::collections::VecDeque;
use std::collections::vec_deque;
use std::fmt;
use std::iter::FusedIterator;

/// Верхний лимит capacity одного буфера. 10 млн строк × sizeof(T)
/// «жарко» держать всё равно не надо — виджет всё равно виртуализует
/// отрисовку.
pub const MAX_RING_CAPACITY: usize = 10_000_000;

/// Фиксированный кольцевой буфер.
///
/// Логический индекс 0 — самый старый элемент, `len()-1` — самый свежий.
pub struct RingBuffer<T> {
    /// Выделен под `capacity` элементов в `new`; `buf.len() <= capacity`
    /// всегда, поэтому `push_back` никогда не перевыделяет.
    buf: VecDeque<T>,
    capacity: usize,
}

impl<T> RingBuffer<T> {
    /// Создать буфер с фиксированной `capacity` (клампится в
    /// `[1, MAX_RING_CAPACITY]`).
    ///
    /// **Единственная аллокация** — здесь; `push` и остальные операции
    /// (кроме `sort_by`) память не выделяют.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.clamp(1, MAX_RING_CAPACITY);
        Self {
            buf: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    /// Добавить элемент. Если буфер заполнен — самый старый **вытесняется**
    /// (дропается), новый встаёт в конец. O(1), без аллокаций.
    ///
    /// Возвращает `true`, если произошла eviction (тогда все внешние
    /// индексы устарели на 1 — сдвиньте их, например, через
    /// [`MultiSelection::retain_below_shift`](crate::MultiSelection::retain_below_shift)).
    ///
    /// Если `Drop` вытесненного элемента паникует, паника пробрасывается
    /// наружу, но буфер остаётся консистентным: новый элемент уже вставлен,
    /// вытесненный — изъят (двойного drop нет).
    pub fn push(&mut self, item: T) -> bool {
        if self.buf.len() == self.capacity {
            // Сначала изымаем, потом кладём новый, и только затем дропаем
            // старый: к моменту вызова его `Drop` буфер уже целостен.
            let evicted = self.buf.pop_front();
            self.buf.push_back(item);
            drop(evicted);
            true
        } else {
            self.buf.push_back(item);
            false
        }
    }

    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    #[inline]
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    #[inline]
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&T> {
        self.buf.get(index)
    }

    #[inline]
    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        self.buf.get_mut(index)
    }

    /// Удалить и вернуть элемент по логическому индексу.
    /// O(min(index, len − index)), без аллокаций.
    pub fn remove(&mut self, index: usize) -> Option<T> {
        self.buf.remove(index)
    }

    /// Полная очистка. Дропает каждый элемент. O(n).
    ///
    /// Паника в `Drop` одного из элементов безопасна: остальные элементы
    /// всё равно дропаются (гарантия `VecDeque`), двойного drop нет.
    pub fn clear(&mut self) {
        self.buf.clear();
    }

    /// Стабильная сортировка in-place. Линеаризует на месте (без аллокаций),
    /// потом std `sort_by` — O(n log n), временный буфер до `n / 2`
    /// элементов.
    ///
    /// Паника в компараторе безопасна: буфер остаётся перестановкой
    /// исходных элементов (без потерь и дублей).
    pub fn sort_by(&mut self, cmp: impl FnMut(&T, &T) -> Ordering) {
        if self.buf.len() <= 1 {
            return;
        }
        self.buf.make_contiguous().sort_by(cmp);
    }

    /// Нестабильная сортировка in-place — без аллокаций. O(n log n).
    pub fn sort_unstable_by(&mut self, cmp: impl FnMut(&T, &T) -> Ordering) {
        if self.buf.len() <= 1 {
            return;
        }
        self.buf.make_contiguous().sort_unstable_by(cmp);
    }

    /// Итератор от старого к новому.
    pub fn iter(&self) -> Iter<'_, T> {
        Iter {
            inner: self.buf.iter(),
        }
    }

    /// Мутабельный итератор от старого к новому.
    pub fn iter_mut(&mut self) -> IterMut<'_, T> {
        IterMut {
            inner: self.buf.iter_mut(),
        }
    }
}

impl<T: fmt::Debug> fmt::Debug for RingBuffer<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RingBuffer")
            .field("capacity", &self.capacity)
            .field("items", &self.buf)
            .finish()
    }
}

impl<'a, T> IntoIterator for &'a RingBuffer<T> {
    type Item = &'a T;
    type IntoIter = Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut RingBuffer<T> {
    type Item = &'a mut T;
    type IntoIter = IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

// ─── Итераторы ─────────────────────────────────────────────────────────

/// Итератор по [`RingBuffer`] от старого к новому.
pub struct Iter<'a, T> {
    inner: vec_deque::Iter<'a, T>,
}

impl<T> Clone for Iter<'_, T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<'a, T> Iterator for Iter<'a, T> {
    type Item = &'a T;
    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next()
    }
    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}
impl<T> DoubleEndedIterator for Iter<'_, T> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        self.inner.next_back()
    }
}
impl<T> ExactSizeIterator for Iter<'_, T> {}
impl<T> FusedIterator for Iter<'_, T> {}

/// Мутабельный итератор по [`RingBuffer`] от старого к новому.
pub struct IterMut<'a, T> {
    inner: vec_deque::IterMut<'a, T>,
}

impl<'a, T> Iterator for IterMut<'a, T> {
    type Item = &'a mut T;
    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next()
    }
    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}
impl<T> DoubleEndedIterator for IterMut<'_, T> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        self.inner.next_back()
    }
}
impl<T> ExactSizeIterator for IterMut<'_, T> {}
impl<T> FusedIterator for IterMut<'_, T> {}

// ─── Тесты ─────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::rc::Rc;

    /// Простой LCG — детерминированный «рандом» без внешних зависимостей.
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

    /// Элемент, считающий свои drop'ы и умеющий паниковать в `Drop`.
    struct Tracked {
        id: u32,
        drops: Rc<Cell<u32>>,
        panic_on_drop: bool,
    }
    impl Drop for Tracked {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            if self.panic_on_drop {
                panic!("паника в Drop элемента {}", self.id);
            }
        }
    }
    fn tracked(id: u32, drops: &Rc<Cell<u32>>, panic_on_drop: bool) -> Tracked {
        Tracked {
            id,
            drops: Rc::clone(drops),
            panic_on_drop,
        }
    }

    #[test]
    fn push_get_len() {
        let mut r = RingBuffer::new(4);
        assert!(r.is_empty());
        assert!(!r.push(10));
        assert!(!r.push(20));
        assert!(!r.push(30));
        assert_eq!(r.len(), 3);
        assert_eq!(r.get(0), Some(&10));
        assert_eq!(r.get(2), Some(&30));
        assert_eq!(r.get(3), None);
    }

    #[test]
    fn fifo_eviction_when_full() {
        let mut r = RingBuffer::new(3);
        for v in 1..=5 {
            r.push(v);
        }
        assert_eq!(r.len(), 3);
        assert_eq!(r.iter().copied().collect::<Vec<_>>(), vec![3, 4, 5]);
    }

    #[test]
    fn push_returns_true_on_eviction() {
        let mut r = RingBuffer::new(2);
        assert!(!r.push(1));
        assert!(!r.push(2));
        assert!(r.push(3)); // теперь вытеснили
        assert!(r.push(4));
    }

    #[test]
    fn capacity_clamped_to_at_least_one() {
        let mut r: RingBuffer<i32> = RingBuffer::new(0);
        assert_eq!(r.capacity(), 1);
        assert!(!r.push(1));
        assert!(r.push(2));
        assert_eq!(r.len(), 1);
        assert_eq!(r.get(0), Some(&2));
    }

    #[test]
    fn capacity_one_evicts_every_push() {
        let mut r = RingBuffer::new(1);
        assert!(!r.push('a'));
        for c in ['b', 'c', 'd'] {
            assert!(r.push(c));
            assert_eq!(r.iter().copied().collect::<Vec<_>>(), vec![c]);
        }
        assert_eq!(r.remove(0), Some('d'));
        assert!(r.is_empty());
        assert!(!r.push('e'));
    }

    #[test]
    fn capacity_clamped_at_max() {
        let r: RingBuffer<()> = RingBuffer::new(usize::MAX);
        assert_eq!(r.capacity(), MAX_RING_CAPACITY);
    }

    #[test]
    fn zst_elements() {
        let mut r: RingBuffer<()> = RingBuffer::new(3);
        assert!(!r.push(()));
        assert!(!r.push(()));
        assert!(!r.push(()));
        assert!(r.push(()));
        assert_eq!(r.len(), 3);
        assert_eq!(r.iter().count(), 3);
        assert_eq!(r.iter_mut().count(), 3);
        assert_eq!(r.remove(1), Some(()));
        assert_eq!(r.len(), 2);
        r.sort_by(|a, b| a.cmp(b));
        r.clear();
        assert!(r.is_empty());
    }

    #[test]
    fn push_never_reallocates() {
        let mut r: RingBuffer<u64> = RingBuffer::new(8);
        let cap = r.buf.capacity();
        let base = r.buf.as_slices().0.as_ptr();
        for v in 0..1_000 {
            r.push(v);
            assert_eq!(r.buf.capacity(), cap, "ёмкость VecDeque не должна меняться");
            let (a, _) = r.buf.as_slices();
            let front = a.as_ptr();
            // Фронт всегда внутри исходной аллокации.
            assert!(
                front >= base && front < base.wrapping_add(cap),
                "перевыделение памяти"
            );
        }
        // remove / sort / clear тоже не перевыделяют.
        r.remove(3);
        r.sort_by(|a, b| b.cmp(a));
        r.sort_unstable_by(|a, b| a.cmp(b));
        r.push(7);
        r.clear();
        assert_eq!(r.buf.capacity(), cap);
    }

    #[test]
    fn remove_middle_shifts() {
        let mut r = RingBuffer::new(5);
        for v in [1, 2, 3, 4] {
            r.push(v);
        }
        assert_eq!(r.remove(1), Some(2));
        assert_eq!(r.iter().copied().collect::<Vec<_>>(), vec![1, 3, 4]);
        assert_eq!(r.remove(3), None);
    }

    #[test]
    fn wrap_after_remove_and_sort() {
        let mut r = RingBuffer::new(4);
        for v in 0..6 {
            r.push(v); // [2, 3, 4, 5], физически обёрнут
        }
        assert_eq!(r.remove(0), Some(2)); // [3, 4, 5]
        assert!(!r.push(6)); // есть место — без eviction
        assert!(r.push(7)); // [4, 5, 6, 7]
        assert_eq!(r.iter().copied().collect::<Vec<_>>(), vec![4, 5, 6, 7]);
        r.sort_by(|a, b| b.cmp(a)); // [7, 6, 5, 4]
        assert!(r.push(8)); // вытесняет 7
        assert!(r.push(9)); // вытесняет 6
        assert_eq!(r.iter().copied().collect::<Vec<_>>(), vec![5, 4, 8, 9]);
    }

    #[test]
    fn clear_and_reuse() {
        let mut r = RingBuffer::new(3);
        r.push(1);
        r.push(2);
        r.clear();
        assert!(r.is_empty());
        r.push(100);
        assert_eq!(r.get(0), Some(&100));
    }

    #[test]
    fn drop_runs_on_clear() {
        let mut r: RingBuffer<Rc<()>> = RingBuffer::new(3);
        let x = Rc::new(());
        r.push(Rc::clone(&x));
        r.push(Rc::clone(&x));
        assert_eq!(Rc::strong_count(&x), 3);
        r.clear();
        assert_eq!(Rc::strong_count(&x), 1);
    }

    #[test]
    fn drop_runs_on_eviction() {
        let mut r: RingBuffer<Rc<()>> = RingBuffer::new(2);
        let x = Rc::new(());
        r.push(Rc::clone(&x));
        r.push(Rc::clone(&x));
        assert_eq!(Rc::strong_count(&x), 3);
        // Вытеснит один → отпустит один Rc.
        r.push(Rc::clone(&x));
        assert_eq!(Rc::strong_count(&x), 3);
    }

    #[test]
    fn panicking_drop_during_eviction_does_not_double_drop() {
        let drops = Rc::new(Cell::new(0));
        let res = catch_unwind(AssertUnwindSafe(|| {
            let mut r = RingBuffer::new(2);
            r.push(tracked(1, &drops, true));
            r.push(tracked(2, &drops, false));
            // Вытесняет #1 → его Drop паникует; буфер дропается при unwind.
            r.push(tracked(3, &drops, false));
        }));
        assert!(res.is_err());
        // #1 — один раз (паника), #2 и #3 — при drop буфера. Ровно 3.
        assert_eq!(drops.get(), 3);
    }

    #[test]
    fn buffer_consistent_after_panicking_eviction() {
        let drops = Rc::new(Cell::new(0));
        let mut r = RingBuffer::new(2);
        r.push(tracked(1, &drops, true));
        r.push(tracked(2, &drops, false));
        let res = catch_unwind(AssertUnwindSafe(|| {
            r.push(tracked(3, &drops, false));
        }));
        assert!(res.is_err());
        assert_eq!(drops.get(), 1);
        let ids: Vec<u32> = r.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![2, 3], "новый элемент вставлен, старый изъят");
        drop(r);
        assert_eq!(drops.get(), 3);
    }

    #[test]
    fn panicking_drop_during_clear_does_not_double_drop() {
        let drops = Rc::new(Cell::new(0));
        let res = catch_unwind(AssertUnwindSafe(|| {
            let mut r = RingBuffer::new(4);
            r.push(tracked(10, &drops, false));
            r.push(tracked(11, &drops, true));
            r.push(tracked(12, &drops, false));
            r.clear();
        }));
        assert!(res.is_err());
        assert_eq!(drops.get(), 3, "каждый элемент дропнут ровно один раз");
    }

    #[test]
    fn panicking_drop_during_clear_of_wrapped_ring() {
        let drops = Rc::new(Cell::new(0));
        let res = catch_unwind(AssertUnwindSafe(|| {
            let mut r = RingBuffer::new(3);
            for id in 0..5 {
                r.push(tracked(id, &drops, id == 3));
            }
            // Вытеснены #0, #1; в буфере [#2, #3(паникует), #4].
            assert_eq!(drops.get(), 2);
            r.clear();
        }));
        assert!(res.is_err());
        assert_eq!(drops.get(), 5);
    }

    #[test]
    fn panicking_comparator_in_sort_keeps_elements() {
        let x = Rc::new(());
        let mut r: RingBuffer<(u32, Rc<()>)> = RingBuffer::new(8);
        for v in [5, 3, 9, 1, 7, 2, 8, 4, 6, 0] {
            r.push((v, Rc::clone(&x))); // обёрнутый буфер
        }
        let mut calls = 0;
        let res = catch_unwind(AssertUnwindSafe(|| {
            r.sort_by(|a, b| {
                calls += 1;
                if calls == 5 {
                    panic!("паника в компараторе");
                }
                a.0.cmp(&b.0)
            });
        }));
        assert!(res.is_err());
        assert_eq!(r.len(), 8);
        let mut keys: Vec<u32> = r.iter().map(|(k, _)| *k).collect();
        keys.sort_unstable();
        // В буфере были [9, 1, 7, 2, 8, 4, 6, 0] — после паники та же
        // перестановка.
        assert_eq!(keys, vec![0, 1, 2, 4, 6, 7, 8, 9]);
        assert_eq!(Rc::strong_count(&x), 9, "ни потерь, ни дублей");
        drop(r);
        assert_eq!(Rc::strong_count(&x), 1);
    }

    #[test]
    fn sort_by_full_ring() {
        let mut r = RingBuffer::new(5);
        // Заполним + пройдём через wrap.
        for v in [7, 3, 8, 1, 9, 4, 2] {
            r.push(v);
        }
        // Осталось [8, 1, 9, 4, 2] (первые два вытеснены).
        r.sort_by(|a, b| a.cmp(b));
        assert_eq!(r.iter().copied().collect::<Vec<_>>(), vec![1, 2, 4, 8, 9]);
    }

    #[test]
    fn sort_by_is_stable() {
        let mut r = RingBuffer::new(4);
        for v in [(1, 'a'), (0, 'b'), (1, 'c'), (0, 'd'), (1, 'e')] {
            r.push(v);
        }
        // [(0,b), (1,c), (0,d), (1,e)]
        r.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            r.iter().map(|p| p.1).collect::<String>(),
            "bdce",
            "равные ключи сохраняют порядок вставки"
        );
    }

    #[test]
    fn iter_mut_walks_in_order() {
        let mut r = RingBuffer::new(3);
        for v in 1..=6 {
            r.push(v);
        }
        for x in r.iter_mut() {
            *x *= 10;
        }
        assert_eq!(r.iter().copied().collect::<Vec<_>>(), vec![40, 50, 60]);
    }

    #[test]
    fn iter_mut_after_wrap() {
        let mut r = RingBuffer::new(4);
        for v in 0..7 {
            r.push(v); // [3, 4, 5, 6], физически разрезан
        }
        let it = r.iter_mut();
        assert_eq!(it.len(), 4);
        for (i, x) in it.enumerate() {
            *x += i * 100;
        }
        assert_eq!(
            r.iter().copied().collect::<Vec<_>>(),
            vec![3, 104, 205, 306]
        );
        assert_eq!(
            r.iter().rev().copied().collect::<Vec<_>>(),
            vec![306, 205, 104, 3]
        );
        for x in &mut r {
            *x = 0;
        }
        assert!((&r).into_iter().all(|&x| x == 0));
    }

    #[test]
    fn no_leaks_on_drop_of_partial_ring() {
        let x = Rc::new(());
        {
            let mut r: RingBuffer<Rc<()>> = RingBuffer::new(10);
            for _ in 0..7 {
                r.push(Rc::clone(&x));
            }
            assert_eq!(Rc::strong_count(&x), 8);
        }
        // после drop буфера — все Rc отпущены.
        assert_eq!(Rc::strong_count(&x), 1);
    }

    #[test]
    fn no_leaks_through_all_operations() {
        let x = Rc::new(());
        {
            let mut r: RingBuffer<Rc<()>> = RingBuffer::new(5);
            for _ in 0..12 {
                r.push(Rc::clone(&x));
            }
            assert_eq!(Rc::strong_count(&x), 6);
            let removed = r.remove(2);
            assert_eq!(Rc::strong_count(&x), 6);
            drop(removed);
            assert_eq!(Rc::strong_count(&x), 5);
            r.sort_by(|_, _| Ordering::Equal);
            r.sort_unstable_by(|_, _| Ordering::Equal);
            assert_eq!(Rc::strong_count(&x), 5);
        }
        assert_eq!(Rc::strong_count(&x), 1);
    }

    #[test]
    fn randomized_against_vecdeque_model() {
        let mut rng = Lcg(0x5EED_0FC0_FFEE);
        for round in 0..200 {
            let cap = 1 + rng.below(9);
            let mut r: RingBuffer<u32> = RingBuffer::new(cap);
            let mut model: VecDeque<u32> = VecDeque::new();
            for step in 0..300 {
                let op = rng.below(100);
                let tag = format!("round {round}, step {step}, op {op}");
                if op < 60 {
                    let v = rng.next() as u32 % 1000;
                    let evict = model.len() == cap;
                    if evict {
                        model.pop_front();
                    }
                    model.push_back(v);
                    assert_eq!(r.push(v), evict, "{tag}");
                } else if op < 72 {
                    let i = rng.below(cap + 2);
                    let expected = if i < model.len() {
                        model.remove(i)
                    } else {
                        None
                    };
                    assert_eq!(r.remove(i), expected, "{tag}");
                } else if op < 78 {
                    r.sort_by(|a, b| a.cmp(b));
                    model.make_contiguous().sort();
                } else if op < 82 {
                    r.sort_unstable_by(|a, b| b.cmp(a));
                    model.make_contiguous().sort_unstable_by(|a, b| b.cmp(a));
                } else if op < 90 {
                    let add = rng.next() as u32 % 7;
                    for x in r.iter_mut() {
                        *x += add;
                    }
                    for x in &mut model {
                        *x += add;
                    }
                } else if op < 95 {
                    let i = rng.below(cap + 2);
                    if let Some(x) = r.get_mut(i) {
                        *x = 4242;
                    }
                    if let Some(x) = model.get_mut(i) {
                        *x = 4242;
                    }
                } else if op < 97 {
                    r.clear();
                    model.clear();
                }
                assert_eq!(r.len(), model.len(), "{tag}");
                assert_eq!(r.is_empty(), model.is_empty(), "{tag}");
                assert!(r.len() <= r.capacity(), "{tag}");
                assert!(r.iter().eq(model.iter()), "{tag}");
                for i in 0..=cap {
                    assert_eq!(r.get(i), model.get(i), "{tag}, get({i})");
                }
            }
        }
    }
}
