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
//!   - [`Custom`] — любая ваша замыкание-фабрика.
//!
//! После push виджет получает [`EvictionReport`]; передайте его в
//! `TableState::apply_eviction` (egui-vtable) или
//! [`MultiSelection::apply_eviction`](crate::MultiSelection::apply_eviction) —
//! selection, cursor, editing, scroll_to «прилипнут к своей строке данных»,
//! а не к позиции.
//!
//! # Производительность
//!
//! - `push` в свободный слот — O(1) `Vec::push`.
//! - `push` в момент eviction — O(len − batch_size) `Vec::drain(..batch)`
//!   для contiguous FIFO (сдвиг остатка на batch слотов, один memmove).
//! - Для non-contiguous policy — O(len) один проход `retain` со слиянием
//!   по сортированному списку жертв (без хэш-сетов).
//! - `clear` / `set_capacity` — отчёт хранит диапазон, O(1) памяти.
//! - `remap_index` — O(log |victims|) через бинарный поиск.

use std::collections::HashMap;
use std::iter::FusedIterator;
use std::ops::Range;
use std::sync::OnceLock;

// ─── Report ───────────────────────────────────────────────────────────

/// Что было выкинуто за одну операцию `push` / `clear` / `set_capacity`.
///
/// Индексы отсортированы по возрастанию, без повторов, все `< len_before`.
/// Пустой = eviction не срабатывал.
///
/// Внутри жертвы хранятся либо списком, либо (для сплошного префикса —
/// `clear`, `set_capacity`) полуоткрытым диапазоном: отчёт о полной
/// очистке 1 млн строк не выделяет 8 МБ. [`Self::victims`] материализует
/// диапазон в срез лениво, при первом обращении; для обхода без аллокаций
/// есть [`Self::iter`], для пере-map'а — [`Self::remap_index`].
#[derive(Clone, Debug, Default)]
pub struct EvictionReport {
    victims: Victims,
    /// Сколько строк было ДО этой операции (для правильного расчёта shift'ов).
    len_before: usize,
    /// Лениво материализованный срез для [`Victims::Range`] (см. `victims()`).
    /// `OnceLock`, а не `OnceCell`, — чтобы отчёт оставался `Sync`.
    materialized: OnceLock<Vec<usize>>,
}

/// Представление набора жертв.
#[derive(Clone, Debug)]
enum Victims {
    /// Произвольный набор: отсортирован по возрастанию, без повторов.
    List(Vec<usize>),
    /// Сплошной диапазон `start..end`.
    Range(Range<usize>),
}

impl Default for Victims {
    fn default() -> Self {
        Self::List(Vec::new())
    }
}

impl EvictionReport {
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Отчёт по сортированному (возрастание, без повторов) списку жертв.
    pub(crate) fn from_list(victims: Vec<usize>, len_before: usize) -> Self {
        debug_assert!(victims.windows(2).all(|w| w[0] < w[1]));
        debug_assert!(victims.last().is_none_or(|&v| v < len_before));
        Self {
            victims: Victims::List(victims),
            len_before,
            materialized: OnceLock::new(),
        }
    }

    /// Отчёт по сплошному диапазону жертв — O(1) памяти.
    pub(crate) fn from_range(victims: Range<usize>, len_before: usize) -> Self {
        debug_assert!(victims.start <= victims.end && victims.end <= len_before);
        Self {
            victims: Victims::Range(victims),
            len_before,
            materialized: OnceLock::new(),
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Число выкинутых строк.
    #[must_use]
    pub fn len(&self) -> usize {
        match &self.victims {
            Victims::List(v) => v.len(),
            Victims::Range(r) => r.len(),
        }
    }

    /// Сколько строк было в буфере до операции (для пустого отчёта — 0).
    #[must_use]
    pub fn len_before(&self) -> usize {
        self.len_before
    }

    /// Сортированные по возрастанию индексы выкинутых строк.
    ///
    /// Для отчётов `clear` / `set_capacity` срез строится лениво при первом
    /// вызове (O(n) памяти, один раз на отчёт); если нужен только обход —
    /// берите [`Self::iter`], он не аллоцирует.
    #[must_use]
    pub fn victims(&self) -> &[usize] {
        match &self.victims {
            Victims::List(v) => v,
            Victims::Range(r) => self.materialized.get_or_init(|| r.clone().collect()),
        }
    }

    /// Обход выкинутых индексов по возрастанию — без аллокаций.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = usize> + ExactSizeIterator + '_ {
        match &self.victims {
            Victims::List(v) => VictimsIter::List(v.iter()),
            Victims::Range(r) => VictimsIter::Range(r.clone()),
        }
    }

    /// Выкинута ли строка `old`. O(log |victims|).
    #[must_use]
    pub fn contains(&self, old: usize) -> bool {
        match &self.victims {
            Victims::List(v) => v.binary_search(&old).is_ok(),
            Victims::Range(r) => r.contains(&old),
        }
    }

    /// Сколько жертв строго меньше `x`. O(log |victims|) / O(1).
    #[must_use]
    pub(crate) fn count_below(&self, x: usize) -> usize {
        match &self.victims {
            Victims::List(v) => v.partition_point(|&i| i < x),
            Victims::Range(r) => x.clamp(r.start, r.end.max(r.start)) - r.start,
        }
    }

    /// Сколько жертв `<= x`. O(log |victims|) / O(1).
    #[must_use]
    pub(crate) fn count_at_or_below(&self, x: usize) -> usize {
        match x.checked_add(1) {
            Some(next) => self.count_below(next),
            // x == usize::MAX — все жертвы `<= x`.
            None => self.len(),
        }
    }

    /// Пере-map старого индекса в новый после этой eviction.
    /// `None` — строку выкинули, привязка мертва. O(log |victims|).
    #[must_use]
    pub fn remap_index(&self, old: usize) -> Option<usize> {
        match &self.victims {
            Victims::List(v) => match v.binary_search(&old) {
                // Строка была выкинута.
                Ok(_) => None,
                // Иначе — сколько выкинутых лежит ДО old? Столько на них и
                // сдвинемся (позиция вставки = число меньших элементов).
                Err(shift) => Some(old - shift),
            },
            Victims::Range(r) => {
                if r.contains(&old) {
                    None
                } else if old >= r.end {
                    Some(old - r.len())
                } else {
                    Some(old)
                }
            }
        }
    }
}

/// Итератор жертв [`EvictionReport::iter`].
enum VictimsIter<'a> {
    List(std::slice::Iter<'a, usize>),
    Range(Range<usize>),
}

impl Iterator for VictimsIter<'_> {
    type Item = usize;
    #[inline]
    fn next(&mut self) -> Option<usize> {
        match self {
            Self::List(it) => it.next().copied(),
            Self::Range(r) => r.next(),
        }
    }
    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Self::List(it) => it.size_hint(),
            Self::Range(r) => r.size_hint(),
        }
    }
}
impl DoubleEndedIterator for VictimsIter<'_> {
    #[inline]
    fn next_back(&mut self) -> Option<usize> {
        match self {
            Self::List(it) => it.next_back().copied(),
            Self::Range(r) => r.next_back(),
        }
    }
}
impl ExactSizeIterator for VictimsIter<'_> {}
impl FusedIterator for VictimsIter<'_> {}

// ─── Policy trait + бандл готовых ─────────────────────────────────────

/// Стратегия выбора жертв при переполнении буфера.
///
/// Виджет НЕ вызывает policy напрямую — этим занимается [`RetentionBuffer`].
pub trait EvictionPolicy<T> {
    /// Выбрать `target` жертв (или меньше, если политика хочет). Возвращает
    /// список индексов в `items`, желательно сортированный по возрастанию.
    /// [`RetentionBuffer`] всё равно сортирует его, убирает повторы и
    /// **отбрасывает индексы `>= items.len()`** — некорректная политика не
    /// сломает ни буфер, ни [`EvictionReport`]. Если в итоге жертв нет —
    /// eviction не будет, buffer превысит capacity (в этом крае policy сама
    /// берёт на себя ответственность).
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
        let mut victims: Vec<usize> = Vec::with_capacity(target.min(items.len()));
        for bucket in ranked {
            if victims.len() >= target {
                break;
            }
            let want = target - victims.len();
            // Внутри группы индексы уже возрастают → берём самые старые.
            victims.extend(bucket.iter().take(want).copied());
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
            let len = self.data.len();
            let mut victims = self.policy.choose_victims(&self.data, self.batch_size);
            victims.sort_unstable();
            victims.dedup();
            // Некорректная политика (индексы за границей) не должна ни
            // паниковать в `drain`, ни портить отчёт/`remap_index`.
            // Список отсортирован → выход за границу только в хвосте.
            let in_range = victims.partition_point(|&v| v < len);
            victims.truncate(in_range);
            if !victims.is_empty() {
                self.remove_victims(&victims);
                report = EvictionReport::from_list(victims, len);
            }
        }
        self.data.push(item);
        report
    }

    /// Удалить строки по отсортированному (возрастание, без повторов, все
    /// `< len`) списку индексов. Оптимизировано под contiguous run в начале
    /// (FIFO): один `drain`. Иначе — один проход `retain` со слиянием.
    fn remove_victims(&mut self, sorted_asc: &[usize]) {
        let (Some(&first), Some(&last)) = (sorted_asc.first(), sorted_asc.last()) else {
            return;
        };
        // Строго возрастающий список от 0 до n−1 ⇔ contiguous префикс.
        if first == 0 && last == sorted_asc.len() - 1 {
            self.data.drain(..sorted_asc.len());
            return;
        }
        // Общий путь: retain со сверкой по сортированному списку.
        let mut next = sorted_asc.iter().copied().peekable();
        let mut i = 0usize;
        self.data.retain(|_| {
            let kill = next.next_if_eq(&i).is_some();
            i += 1;
            !kill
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
    /// как victims — потребитель может пере-map'ить UI-state. Отчёт хранит
    /// диапазон — O(1) памяти при любом размере буфера.
    pub fn clear(&mut self) -> EvictionReport {
        let len = self.data.len();
        self.data.clear();
        EvictionReport::from_range(0..len, len)
    }

    /// Заменить capacity (перекроит буфер по новому потолку). Возвращает
    /// eviction-репорт, если пришлось сжаться.
    pub fn set_capacity(&mut self, new_capacity: usize) -> EvictionReport {
        let new_capacity = new_capacity.max(1);
        self.capacity = new_capacity;
        self.batch_size = self.batch_size.clamp(1, new_capacity);
        let len = self.data.len();
        if len > new_capacity {
            let excess = len - new_capacity;
            self.data.drain(..excess);
            EvictionReport::from_range(0..excess, len)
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
        assert_eq!(r.len_before(), 5);
        assert_eq!(buf.as_slice(), &[2, 3, 4, 5]);
        // Ещё push — пока в пределах cap (len=4 < 5).
        assert!(buf.push(6).is_empty());
        assert_eq!(buf.as_slice(), &[2, 3, 4, 5, 6]);
    }

    #[test]
    fn remap_index_shifts_correctly() {
        let r = EvictionReport::from_list(vec![1, 3, 5], 10);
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
    fn range_report_matches_list_report() {
        let ranged = EvictionReport::from_range(2..6, 10);
        let listed = EvictionReport::from_list(vec![2, 3, 4, 5], 10);
        assert_eq!(ranged.len(), listed.len());
        assert_eq!(ranged.victims(), listed.victims());
        assert!(ranged.iter().eq(listed.iter()));
        assert_eq!(ranged.iter().len(), 4);
        for i in 0..=12 {
            assert_eq!(ranged.remap_index(i), listed.remap_index(i), "remap {i}");
            assert_eq!(ranged.contains(i), listed.contains(i), "contains {i}");
            assert_eq!(ranged.count_below(i), listed.count_below(i), "below {i}");
            assert_eq!(
                ranged.count_at_or_below(i),
                listed.count_at_or_below(i),
                "at_or_below {i}"
            );
        }
        assert_eq!(ranged.count_at_or_below(usize::MAX), 4);
        assert_eq!(listed.count_at_or_below(usize::MAX), 4);
    }

    #[test]
    fn remap_empty_report_is_identity() {
        let r = EvictionReport::empty();
        assert!(r.is_empty());
        assert_eq!(r.len_before(), 0);
        assert_eq!(r.iter().count(), 0);
        assert_eq!(r.remap_index(0), Some(0));
        assert_eq!(r.remap_index(9999), Some(9999));
        let empty_range = EvictionReport::from_range(0..0, 0);
        assert!(empty_range.is_empty());
        assert_eq!(empty_range.remap_index(7), Some(7));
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
        assert_eq!(r.len_before(), 10);
        assert_eq!(r.remap_index(6), Some(0));
        assert_eq!(buf.as_slice(), &[6, 7, 8, 9]);
        assert!(buf.set_capacity(100).is_empty());
    }

    #[test]
    fn clear_reports_all_as_victims() {
        let mut buf: RetentionBuffer<i32> = RetentionBuffer::with_capacity(5);
        for v in 0..3 {
            buf.push(v);
        }
        let r = buf.clear();
        assert_eq!(r.len(), 3);
        assert!(r.iter().eq(0..3));
        assert_eq!(r.victims(), &[0, 1, 2]);
        assert_eq!(r.remap_index(2), None);
        assert!(buf.is_empty());
    }

    #[test]
    fn clear_of_huge_buffer_reports_without_materializing() {
        let mut buf: RetentionBuffer<u8> = RetentionBuffer::builder(1_000_000, 10, FifoOldest);
        for _ in 0..1_000_000 {
            buf.push(0);
        }
        let r = buf.clear();
        assert_eq!(r.len(), 1_000_000);
        assert!(matches!(r.victims, Victims::Range(_)));
        assert!(
            r.materialized.get().is_none(),
            "срез не строится без запроса"
        );
        assert_eq!(r.remap_index(999_999), None);
        assert_eq!(r.remap_index(1_000_000), Some(0));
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
    fn custom_policy_out_of_range_indices_are_dropped() {
        // Политика возвращает `0..k` с k > len — раньше это паниковало в
        // `drain(..k)` и портило отчёт.
        let mut buf: RetentionBuffer<i32, _> = RetentionBuffer::builder(
            3,
            3,
            Custom::new(|items: &[i32], _target: usize| (0..items.len() + 5).collect()),
        );
        for v in 0..3 {
            buf.push(v);
        }
        let r = buf.push(3);
        assert_eq!(r.victims(), &[0, 1, 2]);
        assert_eq!(r.len_before(), 3);
        assert_eq!(buf.as_slice(), &[3]);
        assert_eq!(r.remap_index(3), Some(0));
    }

    #[test]
    fn custom_policy_only_garbage_means_no_eviction() {
        let mut buf: RetentionBuffer<i32, _> = RetentionBuffer::builder(
            2,
            1,
            Custom::new(|_items: &[i32], _target: usize| vec![usize::MAX, 99, 99]),
        );
        buf.push(0);
        buf.push(1);
        let r = buf.push(2);
        assert!(r.is_empty());
        assert_eq!(
            buf.as_slice(),
            &[0, 1, 2],
            "политика без жертв — cap превышен"
        );
    }

    #[test]
    fn custom_policy_unsorted_with_duplicates() {
        let mut buf: RetentionBuffer<i32, _> = RetentionBuffer::builder(
            6,
            3,
            Custom::new(|_items: &[i32], _target: usize| vec![4, 1, 4, 10, 1, 2]),
        );
        for v in 0..6 {
            buf.push(v);
        }
        let r = buf.push(6);
        assert_eq!(r.victims(), &[1, 2, 4]);
        assert_eq!(buf.as_slice(), &[0, 3, 5, 6]);
        assert_eq!(r.remap_index(5), Some(2));
    }

    #[test]
    fn default_capacity_and_batch() {
        let buf: RetentionBuffer<i32> = RetentionBuffer::new();
        assert_eq!(buf.capacity(), 1_000_000);
        assert_eq!(buf.batch_size(), 10_000);
    }

    #[test]
    fn report_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<EvictionReport>();
    }
}
