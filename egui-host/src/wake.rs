//! Примитивы пробуждения цикла хоста из любых потоков.
//!
//! Правило: **слияние у отправителя**. В очередь событий цикла кладётся не
//! больше одного сообщения, пока цикл его не забрал (`WakeState::take`):
//! миллион вызовов `wake()` подряд — один `post`. Транспорт (`Transport`)
//! внедряется снаружи и не зависит от winit — это замыкание, которое
//! отправляет ровно одно сообщение в цикл событий.
//!
//! Потерянных пробуждений нет: `take()` сбрасывает `posted` через `swap(AcqRel)`,
//! и только потом забирает `now`/срок. Простого `store` недостаточно (шаблон
//! store-buffering: отправитель мог бы прочитать устаревшее `true`, а `take` —
//! устаревшее `now == false`). Когда обе стороны — RMW над `posted`, они
//! упорядочены в его порядке модификаций. Случай 1: `swap(true)` отправителя
//! стоит ДО сброса в `take` — он синхронизируется со сбросом (release-
//! последовательность), и записи `now`/срока этим отправителем видны `take`.
//! Случай 2: `swap(true)` стоит ПОСЛЕ сброса — он прочитает `false` и отправит
//! новое сообщение. Если отправитель прочитал `true`, записанное другим
//! отправителем уже после сброса, это тоже безопасно: тот отправитель
//! отправил сообщение, и цикл сделает ещё один `take`.

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering, fence};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Отправка одного сообщения в цикл событий (внедряется хостом).
pub(crate) type Transport = Arc<dyn Fn() + Send + Sync>;

/// Источник текущего времени для `wake_after` (подмена в тестах).
#[cfg(feature = "testing")]
pub(crate) type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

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
    /// Поток цикла сейчас внутри прохода egui (`run_ui` / `run_logic`).
    in_pass: AtomicBool,
    transport: Transport,
    /// Подменяемые часы (виртуальное время `Harness`); `None` — `Instant::now`.
    #[cfg(feature = "testing")]
    clock: Option<Clock>,
    /// Тестовый перехват между сбросом `posted` и чтением `now`/срока в `take`.
    #[cfg(test)]
    between: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

/// Что накопилось с прошлого `take`.
///
/// Пустой результат (`now == false`, `after == None`) возможен (например,
/// сообщение отправлено, а накопленное уже забрал предыдущий `take`) и для
/// потребителя — no-op. `after` может оказаться в прошлом. `take` сбрасывает
/// срок, поэтому потребитель хранит собственный минимальный срок.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Taken {
    /// Требуется немедленный проход.
    pub now: bool,
    /// Ближайший запрошенный срок.
    pub after: Option<Instant>,
}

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
            in_pass: AtomicBool::new(false),
            transport,
            #[cfg(feature = "testing")]
            clock: None,
            #[cfg(test)]
            between: Mutex::new(None),
        })
    }

    /// Состояние с подменёнными часами: `wake_after` отсчитывает срок от них,
    /// а не от системного времени (виртуальные часы `Harness`).
    #[cfg(feature = "testing")]
    pub(crate) fn with_clock(transport: Transport, clock: Clock) -> Arc<Self> {
        Arc::new(Self {
            posted: AtomicBool::new(false),
            now: AtomicBool::new(false),
            after_ns: AtomicU64::new(NO_DEADLINE),
            base: clock(),
            closed: AtomicBool::new(false),
            posts: AtomicU64::new(0),
            in_pass: AtomicBool::new(false),
            transport,
            clock: Some(clock),
            #[cfg(test)]
            between: Mutex::new(None),
        })
    }

    /// Текущее время по часам состояния.
    fn now_instant(&self) -> Instant {
        #[cfg(feature = "testing")]
        if let Some(clock) = &self.clock {
            return clock();
        }
        Instant::now()
    }

    /// Забирает накопленное. Порядок важен: СНАЧАЛА `posted = false`, потом
    /// чтение `now`/срока — иначе `wake` между чтением и сбросом потерялся бы.
    /// Результат может быть пустым и `after` — в прошлом, см. [`Taken`].
    pub(crate) fn take(&self) -> Taken {
        // AcqRel RMW (не простой store): сброс и `post` отправителя — оба RMW
        // над `posted`, поэтому синхронизируются; см. модульную документацию.
        // Свапы ниже с AcqRel забирают записи, сделанные до `post`.
        self.posted.swap(false, Ordering::AcqRel);
        #[cfg(test)]
        if let Some(hook) = lock(&self.between).take() {
            hook();
        }
        let now = self.now.swap(false, Ordering::AcqRel);
        let ns = self.after_ns.swap(NO_DEADLINE, Ordering::AcqRel);
        let after = if ns == NO_DEADLINE {
            None
        } else {
            self.base.checked_add(Duration::from_nanos(ns))
        };
        Taken { now, after }
    }

    /// Поток цикла входит в проход egui (`true`) или выходит из него.
    pub(crate) fn set_in_pass(&self, v: bool) {
        self.in_pass.store(v, Ordering::Release);
    }

    fn in_pass(&self) -> bool {
        self.in_pass.load(Ordering::Acquire)
    }

    /// Решение о выходе: дальнейшие `send` возвращают `Err(Closed)`.
    pub(crate) fn close(&self) {
        // Release: отправитель с Acquire увидит закрытие.
        self.closed.store(true, Ordering::Release);
    }

    /// Тест: однократный перехват между сбросом `posted` и чтением в `take`.
    #[cfg(test)]
    fn set_between(&self, hook: impl FnOnce() + Send + 'static) {
        *lock(&self.between) = Some(Box::new(hook));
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
    /// остаётся ближайший. Видимое окно получает кадр в этот срок, но не чаще
    /// пола темпа; для скрытого окна срок запускает `HostApp::background`
    /// без ограничения пола — частоту выбирает приложение.
    pub fn wake_after(&self, d: Duration) {
        let st = &self.state;
        let since_base = st.now_instant().saturating_duration_since(st.base);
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
pub(crate) fn waker(state: &Arc<WakeState>) -> Waker {
    Waker {
        state: Arc::clone(state),
    }
}

/// Что делать с запросом перерисовки, пришедшим от egui.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RepaintWake {
    /// Ничего: запрос чужого окна или из потока цикла внутри прохода egui
    /// (срок перерисовки после прохода хост и так читает из `FullOutput`).
    Ignore,
    /// Разбудить цикл сейчас (`Waker::wake`).
    Now,
    /// Разбудить цикл не позже чем через срок (`Waker::wake_after`).
    After(Duration),
}

/// Решение по `RequestRepaintInfo` egui. Игнорируются запросы окон, кроме
/// корневого, и запросы потока цикла ВНУТРИ прохода egui. Остальные (из других
/// потоков и из потока цикла вне прохода — `on_message`, `animation`,
/// `on_exit`): нулевая задержка — это `wake`, ненулевая — `wake_after` (а
/// продолжение планирует `repaint_delay` следующего прохода).
pub(crate) fn repaint_wake(
    on_loop_thread: bool,
    in_pass: bool,
    viewport: egui::ViewportId,
    delay: Duration,
) -> RepaintWake {
    if (on_loop_thread && in_pass) || viewport != egui::ViewportId::ROOT {
        RepaintWake::Ignore
    } else if delay.is_zero() {
        RepaintWake::Now
    } else {
        RepaintWake::After(delay)
    }
}

/// Ставит наблюдатель egui: каждый `ctx.request_repaint*()` (рабочие потоки,
/// код приложения вне прохода, обратные вызовы снимков) будит цикл через
/// `waker` (с тем же слиянием, что и у `Waker::wake`; более поздний срок
/// сливается с ранним). Именно наблюдатель (egui 0.37), а не
/// `set_request_repaint_callback`: тот зовётся, только если задержка меньше
/// накопленной `repaint_delay`, а она сбрасывается лишь проходом — у
/// скрытого окна запрос рабочего потока после кадра с вводом терялся, и
/// приходилось гонять пустые проходы `run_logic`.
/// Вызывать в потоке цикла до создания приложения: он и считается потоком
/// цикла. Наблюдатель исполняется под замком контекста egui, но `wake`
/// трогает только атомики и прокси цикла.
pub(crate) fn install_repaint_observer(ctx: &egui::Context, state: &Arc<WakeState>) {
    let loop_thread = std::thread::current().id();
    let state = Arc::clone(state);
    let waker = waker(&state);
    ctx.set_repaint_observer(move |info| {
        let here = std::thread::current().id() == loop_thread;
        match repaint_wake(here, state.in_pass(), info.viewport_id, info.delay) {
            RepaintWake::Ignore => {}
            RepaintWake::Now => waker.wake(),
            RepaintWake::After(d) => waker.wake_after(d),
        }
    });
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
/// в `Err(Closed)`. Закрытие/уничтожение приёмника освобождает недоставленное,
/// даже если отправитель живёт дольше хоста. У очереди нет лимита payload:
/// прикладной producer отвечает за backpressure до завершения хоста.
pub struct Sender<M> {
    state: Arc<WakeState>,
    queue: Arc<Mutex<MessageQueue<M>>>,
}

struct MessageQueue<M> {
    messages: VecDeque<M>,
    closed: bool,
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
    ///
    /// После `close()` конкурентный `send` всё ещё может вернуть `Ok`, а
    /// сообщение останется недоставленным и будет освобождено; гарантированная доставка требует
    /// прикладного подтверждения. Транспорт может вызываться и после `close`:
    /// хост обязан игнорировать закрытый цикл.
    pub fn send(&self, msg: M) -> Result<(), Closed<M>> {
        // Acquire: парно к Release в `close`.
        if self.state.closed.load(Ordering::Acquire) {
            return Err(Closed(msg));
        }
        {
            let mut queue = lock(&self.queue);
            // Проверяем снова под тем же lock, что закрывает приёмник:
            // отправитель, прошедший первый Acquire, не добавит orphan позже.
            if queue.closed || self.state.closed.load(Ordering::Acquire) {
                return Err(Closed(msg));
            }
            queue.messages.push_back(msg);
        }
        // Release: `now` записан до `post`, `take` его увидит.
        self.state.now.store(true, Ordering::Release);
        self.state.post();
        Ok(())
    }
}

/// Приёмная сторона очереди сообщений; живёт в цикле хоста.
pub(crate) struct Inbox<M> {
    queue: Arc<Mutex<MessageQueue<M>>>,
}

/// Создаёт пару отправитель/приёмник над общим состоянием.
pub(crate) fn channel<M>(state: &Arc<WakeState>) -> (Sender<M>, Inbox<M>) {
    let queue = Arc::new(Mutex::new(MessageQueue {
        messages: VecDeque::new(),
        closed: false,
    }));
    (
        Sender {
            state: Arc::clone(state),
            queue: Arc::clone(&queue),
        },
        Inbox { queue },
    )
}

impl<M> Inbox<M> {
    /// Забирает все накопленные сообщения в порядке отправки.
    #[cfg(test)]
    pub(crate) fn drain(&self) -> VecDeque<M> {
        self.take_up_to(usize::MAX)
    }

    /// Короткая пачка: обычный малый поток сохраняет O(1) mem::take,
    /// storm перемещает только limit элементов, а не весь большой хвост.
    pub(crate) fn take_up_to(&self, limit: usize) -> VecDeque<M> {
        let mut queue = lock(&self.queue);
        if queue.messages.len() <= limit {
            std::mem::take(&mut queue.messages)
        } else {
            queue.messages.drain(..limit).collect()
        }
    }

    /// Возвращает невыданный префикс перед сообщениями, пришедшими из callback.
    /// При закрытом admission возвращает владение вызывающему: drop вне mutex.
    pub(crate) fn restore_front(&self, mut messages: VecDeque<M>) -> VecDeque<M> {
        if messages.is_empty() {
            return messages;
        }
        let mut queue = lock(&self.queue);
        if queue.closed {
            return messages;
        }
        while let Some(message) = messages.pop_back() {
            queue.messages.push_front(message);
        }
        messages
    }

    pub(crate) fn has_pending(&self) -> bool {
        !lock(&self.queue).messages.is_empty()
    }

    /// Закрывает admission и возвращает недоставленное. Пользовательские
    /// деструкторы выполняются вызывающим кодом уже вне mutex очереди.
    pub(crate) fn close(&self) -> VecDeque<M> {
        let mut queue = lock(&self.queue);
        queue.closed = true;
        std::mem::take(&mut queue.messages)
    }
}

impl<M> Drop for Inbox<M> {
    fn drop(&mut self) {
        drop(self.close());
    }
}

#[cfg(test)]
#[path = "wake_queue_tests.rs"]
mod wake_queue_tests;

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
    ///
    /// Повторный вход (вызов `set`/`update` внутри замыкания `peek`/`read`)
    /// приводит к взаимной блокировке.
    pub fn set(&self, value: T) {
        *lock(&self.inner.value) = value;
        self.announce();
    }

    /// Изменяет значение на месте и будит цикл, если нужно.
    ///
    /// Повторный вход (`peek`/`set`/`update` внутри `f`) — взаимная блокировка.
    pub fn update(&self, f: impl FnOnce(&mut T)) {
        f(&mut lock(&self.inner.value));
        self.announce();
    }

    /// Читает значение, не снимая `pending` (не «потребляет» пробуждение).
    ///
    /// Повторный вход (`set`/`update` внутри `f`, `peek` внутри `update`) —
    /// взаимная блокировка.
    pub fn peek<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        f(&lock(&self.inner.value))
    }

    /// Снимает `pending` — шаг 1 чтения.
    pub(crate) fn clear_pending(&self) {
        // AcqRel: `pending` снимается ДО чтения значения; запись после этого
        // снова взведёт его и разбудит цикл.
        self.inner.pending.swap(false, Ordering::AcqRel);
    }

    /// Чтение из UI: снимает флаг «ждёт чтения» ДО чтения — запись между
    /// ними снова разбудит цикл. Аргумент `frame` (`Frame`) заставляет читать
    /// внутри кадра UI, чтобы флаг «ждёт чтения» снимал только UI, а не другие
    /// потоки (там используйте `peek`).
    pub fn read<R>(&self, _frame: &crate::Frame, f: impl FnOnce(&T) -> R) -> R {
        self.read_unchecked(f)
    }

    /// Чтение без проверки кадра: `clear_pending`, затем `peek`.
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
///
/// Контракт производителя: СНАЧАЛА записать данные, ПОТОМ вызвать `notify()`.
/// Забор `SeqCst` в `observe` (между взведением и чтением) и в `notify` (между
/// записью данных и проверкой `armed`) исключает шаблон store-buffering:
/// либо `notify` увидит взведение, либо `observe` прочитает уже новые данные.
/// `disarm` снимает взведение без чтения (см. его порядок): наблюдатель ушёл.
/// Клонируется (общее состояние): UI и производитель делят один интерес.
#[derive(Clone)]
pub struct Interest {
    inner: Arc<InterestInner>,
}

struct InterestInner {
    armed: AtomicBool,
    waker: Waker,
    coalesce: Duration,
}

impl Interest {
    /// Создаёт интерес со сроком коалесценции `coalesce`.
    pub fn new(waker: Waker, coalesce: Duration) -> Self {
        Self {
            inner: Arc::new(InterestInner {
                armed: AtomicBool::new(false),
                waker,
                coalesce,
            }),
        }
    }

    /// Взводит интерес и выполняет `f` (чтение значения в кадре).
    pub fn observe<R>(&self, f: impl FnOnce() -> R) -> R {
        self.inner.armed.store(true, Ordering::Release);
        // SeqCst-забор: взведение не переупорядочивается с чтением в `f`.
        fence(Ordering::SeqCst);
        f()
    }

    /// Снимает взведение: следующий `notify` не будит цикл, пока не будет
    /// нового `observe` (консоль закрыта — наблюдателя больше нет).
    ///
    /// Порядок: `disarm` ничего не читает и ничего не защищает, поэтому ему
    /// не нужен `SeqCst`-забор, хватает `Release`-записи. Протокол
    /// «взвёл, затем прочитал» относится только к `observe`; здесь читать
    /// нечего. Гонка с `notify` безвредна: `notify`, уже увидевший взведение,
    /// разбудит цикл один раз зря (пустой проход), а `notify`, который
    /// начался после возврата `disarm` в happens-before (через канал, мьютекс),
    /// увидит `false` (когерентность одной переменной). Одновременный
    /// `observe` из другого потока исхода не определяет: побеждает последняя
    /// запись, как у любых двух взводов подряд.
    pub fn disarm(&self) {
        self.inner.armed.store(false, Ordering::Release);
    }

    /// Сообщает об изменении; будит цикл, если интерес взведён. Данные должны
    /// быть записаны ДО вызова (см. контракт на [`Interest`]).
    pub fn notify(&self) {
        // SeqCst-забор: запись данных не переупорядочивается с чтением `armed`.
        fence(Ordering::SeqCst);
        // Быстрый Acquire-путь без записи; swap гарантирует один пробуждающий.
        if self.inner.armed.load(Ordering::Acquire)
            && self.inner.armed.swap(false, Ordering::AcqRel)
        {
            self.inner.waker.wake_after(self.inner.coalesce);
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
    fn repaint_requests_are_filtered_by_thread_and_viewport() {
        use egui::ViewportId;
        let z = Duration::ZERO;
        let d = Duration::from_millis(40);
        let root = ViewportId::ROOT;
        // Поток цикла внутри прохода — игнор.
        assert_eq!(repaint_wake(true, true, root, z), RepaintWake::Ignore);
        assert_eq!(repaint_wake(true, true, root, d), RepaintWake::Ignore);
        // Поток цикла вне прохода — обычный путь.
        assert_eq!(repaint_wake(true, false, root, z), RepaintWake::Now);
        assert_eq!(repaint_wake(true, false, root, d), RepaintWake::After(d));
        let other = ViewportId::from_hash_of("other");
        assert_eq!(repaint_wake(false, false, other, z), RepaintWake::Ignore);
        assert_eq!(repaint_wake(false, true, root, z), RepaintWake::Now);
        assert_eq!(repaint_wake(false, false, root, z), RepaintWake::Now);
        assert_eq!(repaint_wake(false, false, root, d), RepaintWake::After(d));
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
    fn read_via_frame_clears_pending() {
        let (s, posts) = state();
        let p = Published::new(0u32, waker(&s));
        let frame = crate::Frame::new(crate::ctl::WindowState::default());
        p.set(1);
        s.take();
        assert_eq!(p.read(&frame, |v| *v), 1);
        p.set(2);
        assert_eq!(posts.load(Ordering::Relaxed), 2);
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

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn primitives_are_send_sync() {
        assert_send_sync::<Waker>();
        assert_send_sync::<Sender<u32>>();
        assert_send_sync::<Published<u32>>();
        assert_send_sync::<Interest>();
    }

    #[test]
    fn published_update_mutates_and_wakes() {
        let (s, posts) = state();
        let p = Published::new(1u32, waker(&s));
        p.update(|v| *v += 10);
        p.update(|v| *v += 100);
        assert_eq!(p.peek(|v| *v), 111);
        assert_eq!(posts.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn interest_rearms_after_observe() {
        let (s, posts) = state();
        let i = Interest::new(waker(&s), Duration::from_millis(10));
        i.observe(|| ());
        i.notify();
        s.take();
        i.notify(); // не взведён — тишина
        assert_eq!(posts.load(Ordering::Relaxed), 1);
        i.observe(|| ());
        i.notify();
        assert_eq!(posts.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn interest_disarm_stops_the_next_notify() {
        let (s, posts) = state();
        let i = Interest::new(waker(&s), Duration::from_millis(10));
        i.observe(|| ());
        i.disarm();
        i.notify();
        assert_eq!(
            posts.load(Ordering::Relaxed),
            0,
            "после disarm notify молчит"
        );
        assert!(!s.take().now);
        // Повторный observe взводит заново.
        i.observe(|| ());
        i.notify();
        assert_eq!(posts.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn interest_disarm_without_observe_is_a_noop() {
        let (s, posts) = state();
        let i = Interest::new(waker(&s), Duration::from_millis(10));
        i.disarm();
        i.disarm();
        i.notify();
        assert_eq!(posts.load(Ordering::Relaxed), 0);
        i.observe(|| ());
        i.notify();
        assert_eq!(posts.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn interest_disarm_is_shared_between_clones() {
        let (s, posts) = state();
        let ui = Interest::new(waker(&s), Duration::from_millis(10));
        let producer = ui.clone();
        ui.observe(|| ());
        ui.disarm();
        producer.notify();
        assert_eq!(posts.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn interest_contract_write_then_notify() {
        let (s, posts) = state();
        let data = AtomicU64::new(1);
        let i = Interest::new(waker(&s), Duration::from_millis(10));
        assert_eq!(i.observe(|| data.load(Ordering::Acquire)), 1);
        data.store(2, Ordering::Release); // сначала данные
        i.notify(); // потом notify
        assert_eq!(posts.load(Ordering::Relaxed), 1);
        s.take();
        assert_eq!(i.observe(|| data.load(Ordering::Acquire)), 2);
    }

    #[test]
    fn all_primitives_share_one_post() {
        let (s, posts) = state();
        let w = waker(&s);
        let (tx, _rx) = channel::<u32>(&s);
        let p = Published::new(0u32, w.clone());
        tx.send(1).unwrap();
        w.wake();
        p.set(1);
        assert_eq!(posts.load(Ordering::Relaxed), 1);
        assert_eq!(s.posted_count(), 1);
    }

    #[test]
    fn wake_between_reset_and_read_is_not_lost() {
        let (s, posts) = state();
        let w = waker(&s);
        w.wake(); // posted == true, now == true
        let w2 = w.clone();
        s.set_between(move || w2.wake());
        let t = s.take();
        let mut observed = t.now;
        if !observed {
            // Пробуждение не попало в этот take — обязан быть новый пост.
            assert_eq!(posts.load(Ordering::Relaxed), 2, "пробуждение потеряно");
            observed = s.take().now;
        }
        assert!(observed, "пробуждение между сбросом и чтением потеряно");
        let last = s.take();
        assert!(
            !last.now && last.after.is_none(),
            "в состоянии остался мусор"
        );
    }

    #[test]
    fn wake_after_between_reset_and_read_is_not_lost() {
        let (s, posts) = state();
        let w = waker(&s);
        w.wake();
        let w2 = w.clone();
        s.set_between(move || w2.wake_after(Duration::from_secs(5)));
        let mut observed = s.take().after.is_some();
        if !observed {
            assert_eq!(posts.load(Ordering::Relaxed), 2, "срок потерян");
            observed = s.take().after.is_some();
        }
        assert!(observed, "срок между сбросом и чтением потерян");
        let last = s.take();
        assert!(
            !last.now && last.after.is_none(),
            "в состоянии остался мусор"
        );
    }

    /// Дымовой тест: гонку детерминированно НЕ ловит (окно слишком узкое);
    /// порядок `take` проверяют `wake_between_reset_and_read_is_not_lost` и
    /// `wake_after_between_reset_and_read_is_not_lost`.
    #[test]
    fn concurrent_wakes_smoke() {
        use std::sync::atomic::AtomicUsize;
        use std::time::Instant;

        /// Увеличивает счётчик завершения при выходе, даже при панике.
        struct Done<'a>(&'a AtomicUsize);
        impl Drop for Done<'_> {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }

        let (s, posts) = state();
        let done = AtomicUsize::new(0);
        let deadline = Instant::now() + Duration::from_secs(20);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                let w = waker(&s);
                let done = &done;
                scope.spawn(move || {
                    let _guard = Done(done);
                    for _ in 0..10_000 {
                        w.wake();
                    }
                });
            }
            // Событийный потребитель: `take` только когда транспорт отправил
            // новое сообщение. Потерянное пробуждение здесь не маскируется
            // опросом: оно осталось бы в `now` без нового поста.
            let mut handled = 0;
            loop {
                let finished = done.load(Ordering::SeqCst) == 4;
                let p = posts.load(Ordering::SeqCst);
                if p > handled {
                    s.take();
                    handled = p;
                    continue;
                }
                if finished {
                    break;
                }
                assert!(Instant::now() < deadline, "потребитель завис");
                std::hint::spin_loop();
                std::thread::yield_now();
            }
        });
        // Каждый `wake` доставлен каким-то постом: накопленного не осталось.
        let last = s.take();
        assert!(!last.now, "потерянное пробуждение: now остался взведён");
        assert!(last.after.is_none());
    }
}
