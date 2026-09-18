//! Retention buffer с настраиваемой политикой вытеснения.
//!
//! Для стриминговых сценариев (сетевые пакеты, логи, тики метрик):
//! - жёсткий верхний потолок `capacity` (по умолчанию **1 000 000**);
//! - при достижении потолка — **batch drop** пачкой `batch_size`
//!   (по умолчанию **10 000**), а не по одной строке за push (амортизация
//!   стоимости remap индексов в UI-state);
//! - выбор жертв — [`EvictionPolicy`]. Готовые:
//!   - [`FifoOldest`] — самые старые (порядок вставки);
//!   - [`BucketedFifo`] — квоты на группы (например: направление трафика,
//!     severity лога) — переполненный bucket отдаёт свои старые записи
//!     первым;
//!   - `Custom` — любая ваша замыкание-фабрика.
//!
//! После push виджет получает [`EvictionReport`]; передайте его в
//! `TableState::apply_eviction` — виджет сам пере-map'ит selection, cursor,
//! editing, scroll_to, чтобы они «прилипли к своей строке данных», а не
//! к позиции.
//!
//! # Производительность
//!
//! - `push` в свободный слот — O(1) `Vec::push`.
//! - `push` в момент eviction — O(len − batch_size) `Vec::drain(..batch)`
//!   для contiguous FIFO (сдвиг остатка на batch слотов, один memmove).
//! - Для non-contiguous policy — O(batch × log n) поиск + O(len) сжатие
//!   в `retain`.
//! - `remap_index` — O(log |victims|) через `partition_point`.

use std::collections::HashMap;

// ─── Report ───────────────────────────────────────────────────────────

/// Что было выкинуто за одну операцию `push`.
///
/// Индексы отсортированы по возрастанию. Пустой = eviction не срабатывал.
#[derive(Clone, Debug, Default)]
pub struct EvictionReport {
    victims: Vec<usize>,
    /// Сколько строк было ДО этой операции (для правильного расчёта shift'ов).
    len_before: usize,
}

impl EvictionReport {
    #[must_use]
    pub fn empty() -> Self {
        Self {
            victims: Vec::new(),
            len_before: 0,
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.victims.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.victims.len()
    }

    /// Сортированные по возрастанию индексы выкинутых строк.
    #[must_use]
    pub fn victims(&self) -> &[usize] {
        &self.victims
    }

    /// Пере-map старого индекса в новый после этой eviction.
    /// `None` — строку выкинули, привязка мертва.
    #[must_use]
    pub fn remap_index(&self, old: usize) -> Option<usize> {
        if self.victims.is_empty() {
            return Some(old);
        }
        // Строка была выкинута.
        if self.victims.binary_search(&old).is_ok() {
            return None;
        }
        // Иначе — сколько выкинутых лежит ДО old? Столько на них и сдвинемся.
        let shift = self.victims.partition_point(|&v| v < old);
        Some(old - shift)
    }
}

// ─── Policy trait + бандл готовых ─────────────────────────────────────

/// Стратегия выбора жертв при переполнении буфера.
///
/// Виджет НЕ вызывает policy напрямую — этим занимается [`RetentionBuffer`].
pub trait EvictionPolicy<T> {
    /// Выбрать `target` жертв (или меньше, если политика хочет). Возвращает
    /// **сортированный по возрастанию** список индексов в `items`. Если
    /// вернули пустой Vec — eviction не будет, buffer превысит capacity
    /// (в этом крае policy сама берёт на себя ответственность).
    fn choose_victims(&mut self, items: &[T], target: usize) -> Vec<usize>;
}

/// **Default policy**: выкинуть `target` самых старых (индексы `0..target`).
#[derive(Clone, Copy, Debug, Default)]
pub struct FifoOldest;

impl<T> EvictionPolicy<T> for FifoOldest {
    fn choose_victims(&mut self, items: &[T], target: usize) -> Vec<usize> {
        (0..target.min(items.len())).collect()
    }
}

/// **Bucketed FIFO** — квоты на группы. Пример: сетевой трафик хочет
/// оставить последние 500k пакетов IN + 500k пакетов OUT, при переполнении
/// сжимает переполненную группу первой.
///
/// `key_fn` — как получить ключ группы из строки.
/// `bucket_capacity` — потолок на группу.
///
/// Логика выбора жертв: сортируем группы по `current_count - capacity`,
/// начинаем с самой переполненной, дропаем её самые старые записи, пока не
/// набралось `target`; переходим к следующей.
pub struct BucketedFifo<T, K, F>
where
    K: Eq + std::hash::Hash + Clone,
    F: FnMut(&T) -> K,
{
    key_fn: F,
    bucket_capacity: usize,
    _marker: std::marker::PhantomData<T>,
    _keymarker: std::marker::PhantomData<K>,
}

impl<T, K, F> BucketedFifo<T, K, F>
where
    K: Eq + std::hash::Hash + Clone,
    F: FnMut(&T) -> K,
{
    pub fn new(bucket_capacity: usize, key_fn: F) -> Self {
        Self {
            key_fn,
            bucket_capacity,
            _marker: std::marker::PhantomData,
            _keymarker: std::marker::PhantomData,
        }
    }
}

impl<T, K, F> EvictionPolicy<T> for BucketedFifo<T, K, F>
where
    K: Eq + std::hash::Hash + Clone,
    F: FnMut(&T) -> K,
{
    fn choose_victims(&mut self, items: &[T], target: usize) -> Vec<usize> {
        let mut buckets: HashMap<K, Vec<usize>> = HashMap::new();
        for (i, item) in items.iter().enumerate() {
            let k = (self.key_fn)(item);
            buckets.entry(k).or_default().push(i);
        }
        // Сортируем группы: сначала самые «пере-cap'нутые», при равенстве —
        // самые большие по абсолютному размеру. Так `target` жертв идёт из
        // группы, которая накопилась быстрее остальных (сетевое направление
        // «съело» больше своей квоты — жертвы оттуда).
        let mut ranked: Vec<Vec<usize>> = buckets.into_values().collect();
        ranked.sort_by(|a, b| {
            let ea = a.len().saturating_sub(self.bucket_capacity);
            let eb = b.len().saturating_sub(self.bucket_capacity);
            eb.cmp(&ea).then(b.len().cmp(&a.len()))
        });
        let mut victims: Vec<usize> = Vec::with_capacity(target);
        for bucket in ranked {
            if victims.len() >= target {
                break;
            }
            let want = target - victims.len();
            // Внутри группы индексы уже возрастают → берём самые старые.
            for &idx in bucket.iter().take(want) {
                victims.push(idx);
            }
        }
        victims.sort_unstable();
        victims
    }
}

/// Инлайн-политика через замыкание. Удобно для one-off сценариев.
pub struct Custom<T, F: FnMut(&[T], usize) -> Vec<usize>>(pub F, std::marker::PhantomData<T>);

impl<T, F: FnMut(&[T], usize) -> Vec<usize>> Custom<T, F> {
    pub fn new(f: F) -> Self {
        Self(f, std::marker::PhantomData)
    }
}

impl<T, F: FnMut(&[T], usize) -> Vec<usize>> EvictionPolicy<T> for Custom<T, F> {
    fn choose_victims(&mut self, items: &[T], target: usize) -> Vec<usize> {
        (self.0)(items, target)
    }
}

// ─── Буфер ────────────────────────────────────────────────────────────

/// Хранилище со скользящим потолком и batch-eviction.
pub struct RetentionBuffer<T, P: EvictionPolicy<T> = FifoOldest> {
    data: Vec<T>,
    capacity: usize,
    batch_size: usize,
    policy: P,
}

impl<T> RetentionBuffer<T, FifoOldest> {
    /// Default: 1 000 000 строк, batch 10 000, FIFO.
    pub const DEFAULT_CAPACITY: usize = 1_000_000;
    pub const DEFAULT_BATCH: usize = 10_000;

    #[must_use]
    pub fn new() -> Self {
        Self::with_capacity(Self::DEFAULT_CAPACITY)
    }

    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self::builder(capacity, Self::DEFAULT_BATCH, FifoOldest)
    }
}

impl<T> Default for RetentionBuffer<T, FifoOldest> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T, P: EvictionPolicy<T>> RetentionBuffer<T, P> {
    /// Полный конструктор.
    pub fn builder(capacity: usize, batch_size: usize, policy: P) -> Self {
        let capacity = capacity.max(1);
        let batch_size = batch_size.clamp(1, capacity);
        Self {
            data: Vec::with_capacity(capacity),
            capacity,
            batch_size,
            policy,
        }
    }

    /// Добавить строку. При достижении `capacity` — сначала запустит policy,
    /// удалит выбранные жертвы (batch), затем добавит новую.
    pub fn push(&mut self, item: T) -> EvictionReport {
        let mut report = EvictionReport::empty();
        if self.data.len() >= self.capacity {
            let target = self.batch_size;
            let mut victims = self.policy.choose_victims(&self.data, target);
            victims.sort_unstable();
            victims.dedup();
            report.len_before = self.data.len();
            if !victims.is_empty() {
                self.remove_victims(&victims);
                report.victims = victims;
            }
        }
        self.data.push(item);
        report
    }

    /// Удалить строки по отсортированному списку индексов. Оптимизировано
    /// под contiguous run в начале (FIFO): один `drain`. Иначе `retain`.
    fn remove_victims(&mut self, sorted_asc: &[usize]) {
        if sorted_asc.is_empty() {
            return;
        }
        // Быстрый путь: contiguous от 0 до N-1 → drain.
        let contiguous_prefix = sorted_asc.iter().enumerate().all(|(i, &v)| v == i);
        if contiguous_prefix {
            self.data.drain(..sorted_asc.len());
            return;
        }
        // Общий путь: retain со сверкой по set.
        let victims: std::collections::HashSet<usize> = sorted_asc.iter().copied().collect();
        let mut i = 0;
        self.data.retain(|_| {
            let keep = !victims.contains(&i);
            i += 1;
            keep
        });
    }

    #[must_use]
    #[inline]
    pub fn len(&self) -> usize {
        self.data.len()
    }

    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    #[must_use]
    #[inline]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    #[must_use]
    #[inline]
    pub fn batch_size(&self) -> usize {
        self.batch_size
    }

    #[must_use]
    pub fn get(&self, i: usize) -> Option<&T> {
        self.data.get(i)
    }

    pub fn get_mut(&mut self, i: usize) -> Option<&mut T> {
        self.data.get_mut(i)
    }

    pub fn iter(&self) -> std::slice::Iter<'_, T> {
        self.data.iter()
    }

    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.data.iter_mut()
    }

    #[must_use]
    #[inline]
    pub fn as_slice(&self) -> &[T] {
        &self.data
    }

    /// Полностью очистить. Возвращает eviction-репорт с ВСЕМИ индексами
    /// как victims — потребитель может пере-map'ить UI-state.
    pub fn clear(&mut self) -> EvictionReport {
        let len = self.data.len();
        self.data.clear();
        EvictionReport {
            victims: (0..len).collect(),
            len_before: len,
        }
    }

    /// Заменить capacity (перекроит буфер по новому потолку). Возвращает
    /// eviction-репорт, если пришлось сжаться.
    pub fn set_capacity(&mut self, new_capacity: usize) -> EvictionReport {
        let new_capacity = new_capacity.max(1);
        self.capacity = new_capacity;
        self.batch_size = self.batch_size.clamp(1, new_capacity);
        if self.data.len() > new_capacity {
            let excess = self.data.len() - new_capacity;
            let victims: Vec<usize> = (0..excess).collect();
            let report = EvictionReport {
                len_before: self.data.len(),
                victims,
            };
            self.data.drain(..excess);
            report
        } else {
            EvictionReport::empty()
        }
    }

    /// Заменить batch_size (клампится в `[1, capacity]`).
    pub fn set_batch_size(&mut self, new_batch: usize) {
        self.batch_size = new_batch.clamp(1, self.capacity);
    }
}

// ─── Тесты ────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifo_pushes_below_cap_no_eviction() {
        let mut buf: RetentionBuffer<i32> = RetentionBuffer::builder(10, 3, FifoOldest);
        for v in 0..7 {
            let r = buf.push(v);
            assert!(r.is_empty());
        }
        assert_eq!(buf.len(), 7);
    }

    #[test]
    fn fifo_batch_drops_when_full() {
        // cap=5, batch=2. Первые 5 push'ей — no-op. 6-й — вытесняет 2 старых.
        let mut buf: RetentionBuffer<i32> = RetentionBuffer::builder(5, 2, FifoOldest);
        for v in 0..5 {
            assert!(buf.push(v).is_empty());
        }
        let r = buf.push(5);
        assert_eq!(r.victims(), &[0, 1]);
        assert_eq!(buf.as_slice(), &[2, 3, 4, 5]);
        // Ещё push — пока в пределах cap (len=4 < 5).
        assert!(buf.push(6).is_empty());
        assert_eq!(buf.as_slice(), &[2, 3, 4, 5, 6]);
    }

    #[test]
    fn remap_index_shifts_correctly() {
        let r = EvictionReport {
            victims: vec![1, 3, 5],
            len_before: 10,
        };
        assert_eq!(r.remap_index(0), Some(0));
        assert_eq!(r.remap_index(1), None); // выкинут
        assert_eq!(r.remap_index(2), Some(1)); // −1 (за индекс 1)
        assert_eq!(r.remap_index(3), None); // выкинут
        assert_eq!(r.remap_index(4), Some(2)); // −2 (за 1 и 3)
        assert_eq!(r.remap_index(5), None); // выкинут
        assert_eq!(r.remap_index(6), Some(3)); // −3
        assert_eq!(r.remap_index(9), Some(6)); // −3
    }

    #[test]
    fn remap_empty_report_is_identity() {
        let r = EvictionReport::empty();
        assert_eq!(r.remap_index(0), Some(0));
        assert_eq!(r.remap_index(9999), Some(9999));
    }

    #[test]
    fn bucketed_evicts_overflowing_bucket_first() {
        #[derive(Clone, Debug, PartialEq, Eq)]
        struct Pkt {
            dir: &'static str,
        }
        // Cap на группу: 3 записи каждой стороны. Batch 2.
        let mut buf: RetentionBuffer<Pkt, _> =
            RetentionBuffer::builder(6, 2, BucketedFifo::new(3, |p: &Pkt| p.dir));
        // 4 IN + 2 OUT = 6, cap достигнут.
        for _ in 0..4 {
            buf.push(Pkt { dir: "in" });
        }
        for _ in 0..2 {
            buf.push(Pkt { dir: "out" });
        }
        assert_eq!(buf.len(), 6);
        // Следующий push переполнит → policy найдёт «in» с превышением на 1
        // и «out» без превышения; выкинет 2 самых старых «in».
        let r = buf.push(Pkt { dir: "in" });
        assert_eq!(r.victims(), &[0, 1]);
        // Осталось: 2 IN (индексы 2,3), 2 OUT (4,5), 1 IN (новый).
        let dirs: Vec<&str> = buf.iter().map(|p| p.dir).collect();
        assert_eq!(dirs, vec!["in", "in", "out", "out", "in"]);
    }

    #[test]
    fn set_capacity_shrinks_and_reports_victims() {
        let mut buf: RetentionBuffer<i32> = RetentionBuffer::builder(10, 2, FifoOldest);
        for v in 0..10 {
            buf.push(v);
        }
        let r = buf.set_capacity(4);
        assert_eq!(r.victims(), &[0, 1, 2, 3, 4, 5]);
        assert_eq!(buf.as_slice(), &[6, 7, 8, 9]);
    }

    #[test]
    fn clear_reports_all_as_victims() {
        let mut buf: RetentionBuffer<i32> = RetentionBuffer::with_capacity(5);
        for v in 0..3 {
            buf.push(v);
        }
        let r = buf.clear();
        assert_eq!(r.victims(), &[0, 1, 2]);
        assert!(buf.is_empty());
    }

    #[test]
    fn custom_policy_via_closure() {
        // Выкидываем чётные индексы.
        let mut buf: RetentionBuffer<i32, _> = RetentionBuffer::builder(
            5,
            2,
            Custom::new(|_items: &[i32], target: usize| (0..).step_by(2).take(target).collect()),
        );
        for v in 0..5 {
            buf.push(v);
        }
        let r = buf.push(5);
        assert_eq!(r.victims(), &[0, 2]);
        assert_eq!(buf.as_slice(), &[1, 3, 4, 5]);
    }

    #[test]
    fn default_capacity_and_batch() {
        let buf: RetentionBuffer<i32> = RetentionBuffer::new();
        assert_eq!(buf.capacity(), 1_000_000);
        assert_eq!(buf.batch_size(), 10_000);
    }
}
