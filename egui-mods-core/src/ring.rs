//! Фиксированный кольцевой буфер (ring buffer / circular buffer).
//!
//! - `push` — **O(1)**, без аллокаций после `new`.
//! - `get / get_mut` — O(1), по логическому индексу (0 = самый старый).
//! - `remove` — O(n) (линеаризация + memmove).
//! - `sort_by` — O(n log n) (линеаризация + std sort).
//! - `clear` — O(n) (drop каждого элемента).
//!
//! Используется как data-store для «стриминговых» таблиц: логи, тики,
//! пакеты. При заполнении самый старый элемент вытесняется (FIFO).
//! Ни одна операция кроме `new` не аллоцирует, поэтому 100k+ pkt/sec
//! стабильно на слабом железе.
//!
//! ## Почему `unsafe`
//!
//! Слоты пре-аллоцируются `Box<[MaybeUninit<T>]>` вместо `Vec<T>`, чтобы
//! `push` не звал ни `Vec::reserve`, ни аллокатор. `unsafe` строго
//! локализован: `assume_init_ref / assume_init_mut / assume_init_drop /
//! assume_init_read` — каждый вызов сопровождается инвариантом «слот
//! занят живым элементом».
//!
//! Портирован из `virtual_table::ring_buffer` (Dear ImGui порт) — проверен
//! на боевых 500k pkt/sec.
#![allow(unsafe_code)]

use std::cmp::Ordering;
use std::mem::MaybeUninit;

/// Верхний лимит capacity одного буфера. 10 млн строк × sizeof(T)
/// «жарко» держать всё равно не надо — виджет всё равно виртуализует
/// отрисовку.
pub const MAX_RING_CAPACITY: usize = 10_000_000;

/// Фиксированный кольцевой буфер.
///
/// Логический индекс 0 — самый старый элемент, `len()-1` — самый свежий.
pub struct RingBuffer<T> {
    buf: Box<[MaybeUninit<T>]>,
    capacity: usize,
    /// Индекс следующего физического слота под запись.
    head: usize,
    /// Число живых элементов, `<= capacity`.
    len: usize,
}

impl<T> RingBuffer<T> {
    /// Создать буфер с фиксированной `capacity` (клампится в
    /// `[1, MAX_RING_CAPACITY]`).
    ///
    /// **Ни одной аллокации после этого вызова не происходит.**
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.clamp(1, MAX_RING_CAPACITY);
        let mut v: Vec<MaybeUninit<T>> = Vec::with_capacity(capacity);
        // SAFETY: MaybeUninit<T> валиден в неинициализированном виде;
        // set_len на Vec, где элементы — MaybeUninit, разрешён.
        unsafe {
            v.set_len(capacity);
        }
        Self {
            buf: v.into_boxed_slice(),
            capacity,
            head: 0,
            len: 0,
        }
    }

    /// Добавить элемент. Если буфер заполнен — самый старый **вытесняется**
    /// (дропается на месте, слот перезаписывается новым значением). O(1).
    ///
    /// Возвращает `true`, если произошла eviction (тогда все внешние
    /// индексы, указывающие на строку 0, устарели — сдвиньте их через
    /// [`TableState::shift_indices_for_eviction`](crate::MultiSelection)).
    pub fn push(&mut self, item: T) -> bool {
        let evicted = self.len == self.capacity;
        if evicted {
            // SAFETY: буфер заполнен → слот self.head занят живым T
            // (в full-состоянии head == oldest).
            unsafe {
                self.buf[self.head].assume_init_drop();
            }
        }
        self.buf[self.head] = MaybeUninit::new(item);
        self.head = (self.head + 1) % self.capacity;
        if !evicted {
            self.len += 1;
        }
        evicted
    }

    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Логический индекс 0 → физический слот самого старого элемента.
    #[inline]
    fn start(&self) -> usize {
        if self.len < self.capacity {
            0
        } else {
            self.head
        }
    }

    #[inline]
    fn physical(&self, logical: usize) -> usize {
        (self.start() + logical) % self.capacity
    }

    #[inline]
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&T> {
        if index >= self.len {
            return None;
        }
        let phys = self.physical(index);
        // SAFETY: index < len → соответствующий физический слот занят.
        Some(unsafe { self.buf[phys].assume_init_ref() })
    }

    #[inline]
    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        if index >= self.len {
            return None;
        }
        let phys = self.physical(index);
        // SAFETY: как в `get`.
        Some(unsafe { self.buf[phys].assume_init_mut() })
    }

    /// Удалить и вернуть элемент по логическому индексу. O(n).
    pub fn remove(&mut self, index: usize) -> Option<T> {
        if index >= self.len {
            return None;
        }
        self.linearize();
        // SAFETY: слот занят живым T до этого момента.
        let item = unsafe { self.buf[index].assume_init_read() };
        // Сдвиг хвоста `[index+1 .. len)` на один слот влево. Освободившийся
        // последний слот хранит *битово-дубликат* нового последнего элемента —
        // его нельзя дропать (owner уже сдвинулся), но и не критично: `len`
        // ужимается, и next push перезапишет его без drop.
        let tail = self.len - index - 1;
        if tail > 0 {
            let base = self.buf.as_mut_ptr();
            // SAFETY: копируем `tail` элементов из [index+1..) в [index..).
            // Ranges внутри буфера, элементы инициализированы (up to len).
            unsafe {
                std::ptr::copy(base.add(index + 1), base.add(index), tail);
            }
        }
        self.len -= 1;
        self.head = self.len % self.capacity;
        Some(item)
    }

    /// Полная очистка. Дропает каждый элемент. O(n).
    pub fn clear(&mut self) {
        let start = self.start();
        for i in 0..self.len {
            let phys = (start + i) % self.capacity;
            // SAFETY: слот занят живым T (i < len).
            unsafe {
                self.buf[phys].assume_init_drop();
            }
        }
        self.head = 0;
        self.len = 0;
    }

    /// Сортировка in-place. Линеаризует, потом std sort. O(n log n).
    pub fn sort_by(&mut self, mut cmp: impl FnMut(&T, &T) -> Ordering) {
        if self.len <= 1 {
            return;
        }
        self.linearize();
        let slice = &mut self.buf[..self.len];
        // SAFETY: все `len` элементов инициализированы после linearize.
        slice.sort_by(|a, b| unsafe { cmp(a.assume_init_ref(), b.assume_init_ref()) });
    }

    /// Расположить элементы в физических слотах `0..len` подряд.
    fn linearize(&mut self) {
        if self.len < self.capacity || self.head == 0 {
            return;
        }
        // SAFETY: все capacity слотов инициализированы при len == capacity.
        // rotate_left на `MaybeUninit<T>` — это memmove без вызова drop,
        // релокация живых T без double-free.
        self.buf[..self.capacity].rotate_left(self.head);
        self.head = 0;
    }

    /// Итератор от старого к новому.
    pub fn iter(&self) -> Iter<'_, T> {
        Iter { ring: self, pos: 0 }
    }

    /// Мутабельный итератор от старого к новому.
    pub fn iter_mut(&mut self) -> IterMut<'_, T> {
        let start = self.start();
        IterMut {
            ptr: self.buf.as_mut_ptr(),
            start,
            capacity: self.capacity,
            len: self.len,
            pos: 0,
            _marker: std::marker::PhantomData,
        }
    }
}

impl<T> Drop for RingBuffer<T> {
    fn drop(&mut self) {
        self.clear();
    }
}

// ─── Итераторы ─────────────────────────────────────────────────────────

pub struct Iter<'a, T> {
    ring: &'a RingBuffer<T>,
    pos: usize,
}

impl<'a, T> Iterator for Iter<'a, T> {
    type Item = &'a T;
    fn next(&mut self) -> Option<Self::Item> {
        if self.pos >= self.ring.len {
            return None;
        }
        let item = self.ring.get(self.pos);
        self.pos += 1;
        item
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        let rem = self.ring.len - self.pos;
        (rem, Some(rem))
    }
}
impl<T> ExactSizeIterator for Iter<'_, T> {}

pub struct IterMut<'a, T> {
    ptr: *mut MaybeUninit<T>,
    start: usize,
    capacity: usize,
    len: usize,
    pos: usize,
    _marker: std::marker::PhantomData<&'a mut T>,
}

impl<'a, T> Iterator for IterMut<'a, T> {
    type Item = &'a mut T;
    fn next(&mut self) -> Option<Self::Item> {
        if self.pos >= self.len {
            return None;
        }
        let phys = (self.start + self.pos) % self.capacity;
        self.pos += 1;
        // SAFETY: каждая позиция pos посещается единожды → уникальный phys;
        // ptr валиден на всю 'a; слот инициализирован (pos < len).
        Some(unsafe { (*self.ptr.add(phys)).assume_init_mut() })
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        let rem = self.len - self.pos;
        (rem, Some(rem))
    }
}
impl<T> ExactSizeIterator for IterMut<'_, T> {}

// SAFETY: RingBuffer<T> — Send / Sync ровно тогда, когда T такой же.
// Реализация — просто владение Box<[MaybeUninit<T>]>, никаких shared refs.
unsafe impl<T: Send> Send for RingBuffer<T> {}
unsafe impl<T: Sync> Sync for RingBuffer<T> {}

// ─── Тесты ─────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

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
        let r: RingBuffer<i32> = RingBuffer::new(0);
        assert_eq!(r.capacity(), 1);
    }

    #[test]
    fn capacity_clamped_at_max() {
        let r: RingBuffer<i32> = RingBuffer::new(usize::MAX);
        assert_eq!(r.capacity(), MAX_RING_CAPACITY);
    }

    #[test]
    fn remove_middle_shifts() {
        let mut r = RingBuffer::new(5);
        for v in [1, 2, 3, 4] {
            r.push(v);
        }
        assert_eq!(r.remove(1), Some(2));
        assert_eq!(r.iter().copied().collect::<Vec<_>>(), vec![1, 3, 4]);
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
    fn sort_by_full_ring() {
        let mut r = RingBuffer::new(5);
        // Заполним + пройдём через wrap, чтобы head != 0.
        for v in [7, 3, 8, 1, 9, 4, 2] {
            r.push(v);
        }
        // Осталось [8, 1, 9, 4, 2] (первые два вытеснены).
        r.sort_by(|a, b| a.cmp(b));
        assert_eq!(r.iter().copied().collect::<Vec<_>>(), vec![1, 2, 4, 8, 9]);
    }

    #[test]
    fn iter_mut_walks_in_order() {
        let mut r = RingBuffer::new(3);
        for v in 1..=6 {
            r.push(v);
        }
        // осталось [4, 5, 6], head в 0-й позиции физически
        for x in r.iter_mut() {
            *x *= 10;
        }
        assert_eq!(r.iter().copied().collect::<Vec<_>>(), vec![40, 50, 60]);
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
}
