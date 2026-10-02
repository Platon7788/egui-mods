//! Примитивы пробуждения цикла хоста из любых потоков.
//!
//! Правило: **слияние у отправителя**. В очередь событий цикла кладётся не
//! больше одного сообщения, пока цикл его не забрал (`WakeState::take`):
//! миллион вызовов `wake()` подряд — один `post`. Транспорт (`Transport`)
//! внедряется снаружи и не зависит от winit — это замыкание, которое
//! отправляет ровно одно сообщение в цикл событий.
//!
//! Потерянных пробуждений нет: `take()` сначала сбрасывает `posted`, и только
//! потом забирает `now`/срок. Любой `wake` после сброса увидит `posted == false`
//! и отправит новое сообщение; любой `wake` до сброса успел записать `now`/срок
//! раньше, чем `take` их прочитал.

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Отправка одного сообщения в цикл событий (внедряется хостом).
pub(crate) type Transport = Arc<dyn Fn() + Send + Sync>;

/// Значение `after_ns`, означающее «срока нет».
const NO_DEADLINE: u64 = u64::MAX;

/// Захват мьютекса с игнорированием отравления: данные остаются пригодными.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Общее состояние пробуждения хоста.
pub(crate) struct WakeState {
    /// В очереди цикла уже лежит сообщение, которое он не забрал.
    posted: AtomicBool,
    /// Нужен немедленный проход цикла.
    now: AtomicBool,
    /// Ближайший срок в наносекундах от `base`; `NO_DEADLINE` — нет.
    after_ns: AtomicU64,
    /// Точка отсчёта для `after_ns`.
    base: Instant,
    /// Хост решил выйти: `Sender::send` отказывает.
    closed: AtomicBool,
    /// Сколько сообщений реально отправлено транспортом (для статистики).
    posts: AtomicU64,
    transport: Transport,
}

/// Что накопилось с прошлого `take`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "используется Driver/Host в задачах 5/10")
)]
pub(crate) struct Taken {
    /// Требуется немедленный проход.
    pub now: bool,
    /// Ближайший запрошенный срок.
    pub after: Option<Instant>,
}

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "используется Driver/Host в задачах 5/10")
)]
impl WakeState {
    /// Создаёт состояние с заданным транспортом.
    pub(crate) fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self {
            posted: AtomicBool::new(false),
            now: AtomicBool::new(false),
            after_ns: AtomicU64::new(NO_DEADLINE),
            base: Instant::now(),
            closed: AtomicBool::new(false),
            posts: AtomicU64::new(0),
            transport,
        })
    }

    /// Забирает накопленное. Порядок важен: СНАЧАЛА `posted = false`, потом
    /// чтение `now`/срока — иначе `wake` между чтением и сбросом потерялся бы.
    pub(crate) fn take(&self) -> Taken {
        // Release: сброс виден отправителям не позже последующих чтений;
        // swap'ы ниже с AcqRel забирают записи, сделанные до их `post`.
        self.posted.store(false, Ordering::Release);
        let now = self.now.swap(false, Ordering::AcqRel);
        let ns = self.after_ns.swap(NO_DEADLINE, Ordering::AcqRel);
        let after = if ns == NO_DEADLINE {
            None
        } else {
            self.base.checked_add(Duration::from_nanos(ns))
        };
        Taken { now, after }
    }

    /// Решение о выходе: дальнейшие `send` возвращают `Err(Closed)`.
    pub(crate) fn close(&self) {
        // Release: отправитель с Acquire увидит закрытие.
        self.closed.store(true, Ordering::Release);
    }

    /// Сколько сообщений отправлено транспортом.
    pub(crate) fn posted_count(&self) -> u64 {
        // Relaxed: чисто статистический счётчик.
        self.posts.load(Ordering::Relaxed)
    }

    /// Отправляет сообщение, если предыдущее ещё не забрано.
    fn post(&self) {
        // AcqRel: только первый из конкурентных отправителей видит `false`
        // и вызывает транспорт; остальные сливаются с ним.
        if !self.posted.swap(true, Ordering::AcqRel) {
            self.posts.fetch_add(1, Ordering::Relaxed);
            (self.transport)();
        }
    }
}

/// Ручка пробуждения цикла хоста; дёшево клонируется, `Send + Sync`.
///
/// Правило слияния: сколько бы раз ни вызвали `wake`/`wake_after`, пока цикл
/// не обработал предыдущее пробуждение, в очередь цикла попадает одно
/// сообщение. Сроки сливаются в ближайший.
#[derive(Clone)]
pub struct Waker {
    state: Arc<WakeState>,
}

impl Waker {
    /// Просит цикл провести кадр как можно скорее.
    pub fn wake(&self) {
        // Release: запись `now` видна `take`, который увидит наш `post`.
        self.state.now.store(true, Ordering::Release);
        self.state.post();
    }

    /// Просит цикл проснуться не позже чем через `d`. Из нескольких сроков
    /// остаётся ближайший.
    pub fn wake_after(&self, d: Duration) {
        let st = &self.state;
        let since_base = Instant::now().saturating_duration_since(st.base);
        let ns = since_base
            .as_nanos()
            .saturating_add(d.as_nanos())
            .min(u128::from(NO_DEADLINE - 1));
        // AcqRel: ближайший срок выигрывает независимо от порядка потоков.
        st.after_ns.fetch_min(ns as u64, Ordering::AcqRel);
        st.post();
    }
}

/// Создаёт `Waker` над общим состоянием.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "используется Driver/Host в задачах 5/10")
)]
pub(crate) fn waker(state: &Arc<WakeState>) -> Waker {
    Waker {
        state: Arc::clone(state),
    }
}

/// Сообщение не доставлено: цикл хоста закрыт. Возвращает сообщение обратно.
pub struct Closed<M>(pub M);

impl<M> fmt::Debug for Closed<M> {
    // Без `M: Debug`: содержимое сообщения не печатается.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Closed(..)")
    }
}

impl<M> fmt::Display for Closed<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("цикл хоста закрыт")
    }
}

impl<M> std::error::Error for Closed<M> {}

/// Отправитель сообщений в цикл хоста из любых потоков.
///
/// Несколько `send` подряд дают один `post` (слияние у отправителя); порядок
/// сообщений сохраняется. После закрытия хоста `send` возвращает сообщение
/// в `Err(Closed)`.
pub struct Sender<M> {
    state: Arc<WakeState>,
    queue: Arc<Mutex<VecDeque<M>>>,
}

impl<M> Clone for Sender<M> {
    // Вручную: derive потребовал бы `M: Clone`.
    fn clone(&self) -> Self {
        Self {
            state: Arc::clone(&self.state),
            queue: Arc::clone(&self.queue),
        }
    }
}

impl<M: Send> Sender<M> {
    /// Кладёт сообщение в очередь и будит цикл.
    pub fn send(&self, msg: M) -> Result<(), Closed<M>> {
        // Acquire: парно к Release в `close`.
        if self.state.closed.load(Ordering::Acquire) {
            return Err(Closed(msg));
        }
        lock(&self.queue).push_back(msg);
        // Release: `now` записан до `post`, `take` его увидит.
        self.state.now.store(true, Ordering::Release);
        self.state.post();
        Ok(())
    }
}

/// Приёмная сторона очереди сообщений; живёт в цикле хоста.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "используется Driver/Host в задачах 5/10")
)]
pub(crate) struct Inbox<M> {
    queue: Arc<Mutex<VecDeque<M>>>,
}

/// Создаёт пару отправитель/приёмник над общим состоянием.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "используется Driver/Host в задачах 5/10")
)]
pub(crate) fn channel<M>(state: &Arc<WakeState>) -> (Sender<M>, Inbox<M>) {
    let queue = Arc::new(Mutex::new(VecDeque::new()));
    (
        Sender {
            state: Arc::clone(state),
            queue: Arc::clone(&queue),
        },
        Inbox { queue },
    )
}

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "используется Driver/Host в задачах 5/10")
)]
impl<M> Inbox<M> {
    /// Забирает все накопленные сообщения в порядке отправки.
    pub(crate) fn drain(&self) -> VecDeque<M> {
        std::mem::take(&mut *lock(&self.queue))
    }
}

struct PubInner<T> {
    value: Mutex<T>,
    /// Новое значение уже объявлено, но ещё не прочитано.
    pending: AtomicBool,
    waker: Waker,
}

/// Значение, которое фоновый поток публикует для UI.
///
/// Правило пробуждения: `set`/`update` будят цикл, только если с прошлого
/// чтения значение ещё не было объявлено (`pending`). Чтение в кадре снимает
/// `pending`; запись, пришедшая во время чтения, снова будит цикл.
pub struct Published<T> {
    inner: Arc<PubInner<T>>,
}

impl<T> Clone for Published<T> {
    // Вручную: derive потребовал бы `T: Clone`.
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<T> Published<T> {
    /// Создаёт значение; `waker` будит цикл при изменениях.
    pub fn new(value: T, waker: Waker) -> Self {
        Self {
            inner: Arc::new(PubInner {
                value: Mutex::new(value),
                pending: AtomicBool::new(false),
                waker,
            }),
        }
    }

    /// Заменяет значение и будит цикл, если нужно.
    pub fn set(&self, value: T) {
        *lock(&self.inner.value) = value;
        self.announce();
    }

    /// Изменяет значение на месте и будит цикл, если нужно.
    pub fn update(&self, f: impl FnOnce(&mut T)) {
        f(&mut lock(&self.inner.value));
        self.announce();
    }

    /// Читает значение, не снимая `pending` (не «потребляет» пробуждение).
    pub fn peek<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        f(&lock(&self.inner.value))
    }

    /// Снимает `pending` — шаг 1 чтения.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "используется Published::read в задаче 4")
    )]
    pub(crate) fn clear_pending(&self) {
        // AcqRel: `pending` снимается ДО чтения значения; запись после этого
        // снова взведёт его и разбудит цикл.
        self.inner.pending.swap(false, Ordering::AcqRel);
    }

    /// Чтение без проверки кадра: `clear_pending`, затем `peek`.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "используется Published::read в задаче 4")
    )]
    pub(crate) fn read_unchecked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.clear_pending();
        self.peek(f)
    }

    /// Блокировка уже отпущена; будим, только если `pending` был снят.
    fn announce(&self) {
        // AcqRel: запись значения (под мьютексом) предшествует взведению.
        if !self.inner.pending.swap(true, Ordering::AcqRel) {
            self.inner.waker.wake();
        }
    }
}

/// «Интерес» к данным, меняющимся часто: будит цикл, только пока кто-то
/// наблюдает значение в кадре, и не чаще раза за срок коалесценции.
///
/// Правило: `observe` взводит интерес; первый `notify` после этого будит
/// цикл через `coalesce` (`wake_after`), последующие — нет, пока не будет
/// нового `observe`. Без наблюдателя `notify` ничего не делает.
pub struct Interest {
    armed: AtomicBool,
    waker: Waker,
    coalesce: Duration,
}

impl Interest {
    /// Создаёт интерес со сроком коалесценции `coalesce`.
    pub fn new(waker: Waker, coalesce: Duration) -> Self {
        Self {
            armed: AtomicBool::new(false),
            waker,
            coalesce,
        }
    }

    /// Выполняет `f` (чтение значения в кадре) и взводит интерес.
    pub fn observe<R>(&self, f: impl FnOnce() -> R) -> R {
        // Release: взведение предшествует чтению, которое делает `f`.
        self.armed.store(true, Ordering::Release);
        f()
    }

    /// Сообщает об изменении; будит цикл, если интерес взведён.
    pub fn notify(&self) {
        // Быстрый Acquire-путь без записи; swap гарантирует один пробуждающий.
        if self.armed.load(Ordering::Acquire) && self.armed.swap(false, Ordering::AcqRel) {
            self.waker.wake_after(self.coalesce);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn state() -> (Arc<WakeState>, Arc<AtomicU64>) {
        let posts = Arc::new(AtomicU64::new(0));
        let p = posts.clone();
        (
            WakeState::new(Arc::new(move || {
                p.fetch_add(1, Ordering::Relaxed);
            })),
            posts,
        )
    }

    #[test]
    fn million_wakes_post_once_until_taken() {
        let (s, posts) = state();
        let w = waker(&s);
        for _ in 0..1_000_000 {
            w.wake();
        }
        assert_eq!(posts.load(Ordering::Relaxed), 1);
        assert_eq!(s.posted_count(), 1);
        let t = s.take();
        assert!(t.now);
        w.wake();
        assert_eq!(posts.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn wake_after_keeps_earliest_deadline() {
        let (s, _) = state();
        let w = waker(&s);
        w.wake_after(Duration::from_millis(500));
        w.wake_after(Duration::from_millis(200));
        let t = s.take();
        assert!(!t.now);
        let d = t.after.unwrap().saturating_duration_since(Instant::now());
        assert!(d <= Duration::from_millis(200));
        assert!(s.take().after.is_none());
    }

    #[test]
    fn sender_delivers_in_order_and_refuses_after_close() {
        let (s, posts) = state();
        let (tx, rx) = channel::<u32>(&s);
        tx.send(1).unwrap();
        tx.send(2).unwrap();
        assert_eq!(posts.load(Ordering::Relaxed), 1);
        assert_eq!(rx.drain().into_iter().collect::<Vec<_>>(), vec![1, 2]);
        s.close();
        assert!(matches!(tx.send(3), Err(Closed(3))));
    }

    #[test]
    fn published_coalesces_until_read() {
        let (s, posts) = state();
        let p = Published::new(0u32, waker(&s));
        for i in 0..1000 {
            p.set(i);
        }
        assert_eq!(posts.load(Ordering::Relaxed), 1);
        s.take();
        assert_eq!(p.read_unchecked(|v| *v), 999);
        p.set(5);
        assert_eq!(posts.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn set_during_read_wakes_again() {
        let (s, posts) = state();
        let p = Published::new(0u32, waker(&s));
        p.set(1);
        s.take();
        p.clear_pending(); // шаг 1 read: swap(false)
        p.set(2); // параллельная запись между шагами
        assert_eq!(p.peek(|v| *v), 2); // шаг 2 read: читаем уже новое
        assert_eq!(
            posts.load(Ordering::Relaxed),
            2,
            "новое значение обязано разбудить"
        );
    }

    #[test]
    fn peek_does_not_clear_pending() {
        let (s, posts) = state();
        let p = Published::new(0u32, waker(&s));
        p.set(1);
        s.take();
        p.peek(|_| ());
        p.set(2);
        assert_eq!(
            posts.load(Ordering::Relaxed),
            1,
            "pending ещё взведён — второй пост не нужен"
        );
    }

    #[test]
    fn interest_wakes_once_only_while_observed() {
        let (s, posts) = state();
        let i = Interest::new(waker(&s), Duration::from_millis(100));
        i.notify();
        assert_eq!(posts.load(Ordering::Relaxed), 0);
        i.observe(|| ());
        i.notify();
        i.notify();
        assert_eq!(posts.load(Ordering::Relaxed), 1);
        assert!(
            s.take().after.is_some(),
            "Interest будит со сроком коалесценции"
        );
    }
}
