//! Ограниченный ingress с coalesced wake; mutex не удерживается при paint/callback.
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
/// Отказ оставляет item у producer.
#[derive(Debug)]
pub enum StreamSendError<T> {
    Full(T),
    Poisoned(T),
}
/// Ошибка drain наблюдаема; нельзя выдавать poison за пустую очередь.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamDrainError {
    Poisoned,
    ZeroBudget,
}
struct Inner<T> {
    items: VecDeque<T>,
    scheduled: bool,
}
/// UI и producer разделяют конечную очередь. Поступление данных вызывает wake,
/// оставшийся после drain хвост планирует следующий кадр без mouse events.
pub struct StreamQueue<T> {
    inner: Arc<Mutex<Inner<T>>>,
    ctx: egui::Context,
    viewport: egui::ViewportId,
    capacity: usize,
}
impl<T> Clone for StreamQueue<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            ctx: self.ctx.clone(),
            viewport: self.viewport,
            capacity: self.capacity,
        }
    }
}
impl<T> StreamQueue<T> {
    /// Capacity клампится как RingBuffer; память очереди выделяется один раз.
    #[must_use]
    pub fn new(ctx: egui::Context, capacity: usize) -> Self {
        let capacity = capacity.clamp(1, egui_mods_core::MAX_RING_CAPACITY);
        Self {
            inner: Arc::new(Mutex::new(Inner {
                items: VecDeque::with_capacity(capacity),
                scheduled: false,
            })),
            viewport: ctx.viewport_id(),
            ctx,
            capacity,
        }
    }
    /// Окно, которое разбирает очередь: его и будит `send`. По умолчанию —
    /// окно, где очередь создана (вне кадра — главное).
    #[must_use]
    pub fn for_viewport(mut self, viewport: egui::ViewportId) -> Self {
        self.viewport = viewport;
        self
    }
    /// Непрерываемый callback producer не запускается под mutex.
    pub fn send(&self, item: T) -> Result<(), StreamSendError<T>> {
        let mut inner = match self.inner.lock() {
            Ok(inner) => inner,
            Err(_) => return Err(StreamSendError::Poisoned(item)),
        };
        if inner.items.len() == self.capacity {
            return Err(StreamSendError::Full(item));
        }
        inner.items.push_back(item);
        let wake = !inner.scheduled;
        inner.scheduled = true;
        drop(inner);
        if wake {
            self.ctx.request_repaint_of(self.viewport);
        }
        Ok(())
    }
    /// Перенести не более max_items в повторно используемый out без row clone.
    /// Возвращает transferred count; out допускает существующие элементы.
    /// Count budget ограничивает очередь, а время дальнейших callbacks — caller.
    pub fn drain_into(
        &self,
        max_items: usize,
        out: &mut Vec<T>,
    ) -> Result<usize, StreamDrainError> {
        if max_items == 0 {
            return Err(StreamDrainError::ZeroBudget);
        }
        let mut inner = self.inner.lock().map_err(|_| StreamDrainError::Poisoned)?;
        let count = max_items.min(inner.items.len());
        // reserve перед изъятием: allocation failure не теряет поступившие строки.
        out.reserve(count);
        for _ in 0..count {
            out.push(inner.items.pop_front().expect("count ограничен длиной"));
        }
        let more = !inner.items.is_empty();
        inner.scheduled = more;
        drop(inner);
        if more {
            self.ctx.request_repaint_of(self.viewport);
        }
        Ok(count)
    }
    /// Наблюдать длину; poison остаётся явным отказом.
    pub fn pending(&self) -> Result<usize, StreamDrainError> {
        self.inner
            .lock()
            .map(|inner| inner.items.len())
            .map_err(|_| StreamDrainError::Poisoned)
    }
}
