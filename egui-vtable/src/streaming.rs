//! Safe FIFO источник: последовательные identity, атомарность admission отказа.
use egui_mods_core::RingBuffer;
use std::sync::atomic::{AtomicU64, Ordering};
static NEXT_SOURCE: AtomicU64 = AtomicU64::new(1);
fn source_id() -> u64 {
    NEXT_SOURCE
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .expect("исчерпаны identity потоковых источников")
}
/// Свидетельство законченного FIFO batch. Вытеснение включает новые строки,
/// если burst превысил capacity; сохранённые строки — финальное окно.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamBatch {
    pub source_id: u64,
    pub from_revision: u64,
    pub to_revision: u64,
    pub before_first: u64,
    pub before_next: u64,
    pub after_first: u64,
    pub after_next: u64,
    pub appended: usize,
    pub evicted: usize,
}
/// Admission отказа не меняет источник и возвращает входные данные.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamRefusal {
    BatchLimit,
    SequenceExhausted,
    RevisionExhausted,
}
/// Потоковый ring владеет только retained строками, без второй копии источника.
pub struct StreamSource<T> {
    rows: RingBuffer<T>,
    id: u64,
    first: u64,
    next: u64,
    revision: u64,
    content_revision: u64,
    max_batch: usize,
}
impl<T> StreamSource<T> {
    /// Capacity использует ограничение RingBuffer, max_batch=0 запрещает batch
    /// (одиночный `push` остаётся разрешён).
    #[must_use]
    pub fn new(capacity: usize, max_batch: usize) -> Self {
        Self {
            rows: RingBuffer::new(capacity),
            id: source_id(),
            first: 0,
            next: 0,
            revision: 0,
            content_revision: 0,
            max_batch,
        }
    }
    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.rows.capacity()
    }
    #[must_use]
    pub fn source_id(&self) -> u64 {
        self.id
    }
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }
    #[must_use]
    pub fn content_revision(&self) -> u64 {
        self.content_revision
    }
    #[must_use]
    pub fn first_sequence(&self) -> u64 {
        self.first
    }
    #[must_use]
    pub fn next_sequence(&self) -> u64 {
        self.next
    }
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&T> {
        self.rows.get(index)
    }
    #[must_use]
    pub fn key(&self, index: usize) -> Option<u64> {
        (index < self.len())
            .then(|| {
                u64::try_from(index)
                    .ok()
                    .and_then(|i| self.first.checked_add(i))
            })
            .flatten()
    }
    /// Мутабельный доступ меняет semantic revision даже без фактической записи.
    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        if index >= self.len() {
            return None;
        }
        let content = self
            .content_revision
            .checked_add(1)
            .expect("исчерпана semantic revision");
        let revision = self
            .revision
            .checked_add(1)
            .expect("исчерпана snapshot revision");
        self.content_revision = content;
        self.revision = revision;
        self.rows.get_mut(index)
    }
    fn check(&self, count: usize, batch: bool) -> Result<(), StreamRefusal> {
        if batch && count > self.max_batch {
            return Err(StreamRefusal::BatchLimit);
        }
        let count = u64::try_from(count).map_err(|_| StreamRefusal::SequenceExhausted)?;
        self.next
            .checked_add(count)
            .ok_or(StreamRefusal::SequenceExhausted)?;
        self.revision
            .checked_add(count)
            .ok_or(StreamRefusal::RevisionExhausted)?;
        Ok(())
    }
    fn begin(&self, count: usize) -> StreamBatch {
        StreamBatch {
            source_id: self.id,
            from_revision: self.revision,
            to_revision: self.revision,
            before_first: self.first,
            before_next: self.next,
            after_first: self.first,
            after_next: self.next,
            appended: count,
            evicted: 0,
        }
    }
    fn admitted_push(&mut self, value: T) {
        // RingBuffer сначала завершает изменение, затем Drop вытесненного T.
        // Метаданные описывают завершённый push даже при панике этого Drop.
        if self.rows.len() == self.rows.capacity() {
            self.first += 1;
        }
        self.next += 1;
        self.revision += 1;
        self.rows.push(value);
    }
    fn finish(&self, mut batch: StreamBatch) -> StreamBatch {
        batch.to_revision = self.revision;
        batch.after_first = self.first;
        batch.after_next = self.next;
        batch.evicted = usize::try_from(self.first - batch.before_first)
            .expect("batch eviction помещается в usize");
        batch
    }
    /// Один push не создаёт промежуточного Vec и не клонирует строку; от
    /// `max_batch` освобождён (лимит относится только к пакетам).
    pub fn push(&mut self, value: T) -> Result<StreamBatch, (StreamRefusal, T)> {
        if let Err(reason) = self.check(1, false) {
            return Err((reason, value));
        }
        let batch = self.begin(1);
        self.admitted_push(value);
        Ok(self.finish(batch))
    }
    /// Проверка finite batch до первой мутации; incoming принадлежит caller.
    /// При панике Drop возможен частичный batch с целостным опубликованным окном.
    pub fn push_batch(
        &mut self,
        mut values: Vec<T>,
    ) -> Result<StreamBatch, (StreamRefusal, Vec<T>)> {
        match self.push_batch_from(&mut values) {
            Ok(batch) => Ok(batch),
            Err(reason) => Err((reason, values)),
        }
    }
    /// Переиспользовать ingress Vec: отказ оставляет элементы, успех сохраняет capacity.
    pub fn push_batch_from(&mut self, values: &mut Vec<T>) -> Result<StreamBatch, StreamRefusal> {
        self.check(values.len(), true)?;
        let batch = self.begin(values.len());
        for value in values.drain(..) {
            self.admitted_push(value);
        }
        Ok(self.finish(batch))
    }
    /// Очистка начинает новый документ: старые sequence не идентифицируют новые.
    /// Новый ring выделяется до Drop старого: временно две slot allocations.
    pub fn clear(&mut self) {
        let id = source_id();
        let capacity = self.rows.capacity();
        let old = std::mem::replace(&mut self.rows, RingBuffer::new(capacity));
        self.id = id;
        self.first = 0;
        self.next = 0;
        self.revision = 0;
        self.content_revision = 0;
        // Непустой старый буфер дропается после публикации целостного empty epoch.
        drop(old);
    }
}

impl<T> crate::TableSource for StreamSource<T> {
    type Row = T;
    fn len(&self) -> usize {
        self.len()
    }
    fn get(&self, index: usize) -> Option<&T> {
        self.get(index)
    }
    fn key(&self, index: usize) -> Option<u64> {
        self.key(index)
    }
    fn source_id(&self) -> Option<u64> {
        Some(self.id)
    }
    fn fifo_window(&self) -> Option<crate::FifoWindow> {
        Some(crate::FifoWindow {
            source_id: self.id,
            content_revision: self.content_revision,
            first_sequence: self.first,
            next_sequence: self.next,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn push_is_exempt_from_zero_max_batch_but_batches_are_refused() {
        let mut src = StreamSource::new(4, 0);
        src.push(1).expect("push не ограничен max_batch");
        src.push(2).expect("второй push тоже");
        assert_eq!(src.len(), 2);
        assert_eq!(
            src.push_batch(vec![3]),
            Err((StreamRefusal::BatchLimit, vec![3]))
        );
        assert!(src.push_batch(Vec::new()).is_ok());
        assert_eq!(src.len(), 2);
    }

    #[test]
    fn exhaustion_refuses_before_mutation_and_empty_batch_is_noop() {
        let mut src = StreamSource::new(3, 4);
        src.push(1).unwrap();
        src.first = u64::MAX - 1;
        src.next = u64::MAX;
        assert_eq!(src.push(2), Err((StreamRefusal::SequenceExhausted, 2)));
        assert_eq!(src.get(0), Some(&1));
        let batch = src.push_batch(Vec::<i32>::new()).unwrap();
        assert_eq!(batch.from_revision, batch.to_revision);
        src.clear();
        src.revision = u64::MAX;
        assert_eq!(src.push(2), Err((StreamRefusal::RevisionExhausted, 2)));
        assert!(src.is_empty());
    }
}

#[cfg(test)]
mod mutation_exhaustion_tests {
    use super::*;
    #[test]
    fn mutable_admission_checks_both_revisions_before_assigning() {
        let mut src = StreamSource::new(1, 2);
        src.push(10).unwrap();
        src.revision = u64::MAX;
        let content = src.content_revision;
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _ = src.get_mut(0);
            }))
            .is_err()
        );
        assert_eq!(src.content_revision, content);
        assert_eq!(src.get(0), Some(&10));
    }
}
