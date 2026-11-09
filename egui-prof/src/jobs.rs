//! Фоновые расчёты тяжёлых видов (insights, «найти зону», сравнение,
//! блокировки, память, горячие стеки). Исходники с диска читает не этот
//! поток, а свои ([`crate::source_view::SourceReader`]): недоступный диск
//! не должен держать анализ других видов.
//!
//! На 10 млн зон такой расчёт — сотни миллисекунд; в кадре UI он
//! заморозил бы панель. Задача получает **снимок** истории
//! (`Capture::clone` разделяет Shared-хранилища, но копирует Own-хранилища) и
//! считается в потоке `egui-prof-jobs`, пока UI и приём работают с живой
//! историей. Поток создаётся при первой задаче и завершается вместе с
//! панелью. Из очереди берётся только последняя задача каждого вида
//! (устаревшие запросы не считаются), готовый результат будит вьюпорт,
//! из которого задачу отправили (`Context::request_repaint_of`), — а не
//! корневой: панель может жить в отдельном окне. Паника анализа не убивает поток: задача
//! завершается [`Output::Failed`] — вид показывает ошибку, а не вечное
//! «вычисление». Поток «тихий» для учёта памяти (`prof_core::mem`,
//! создаётся `mem::spawn_internal`): выделения анализа и служебные блоки
//! его запуска — не память программы, которую профилируют.
//!
//! Отчёт по памяти поток считает досчётом: он держит
//! `prof_core::analysis::MemoryReportCache` между задачами, и при живой
//! записи каждый пересчёт проходит только новые события (плюс срезанное
//! удержанием), а не всю историю.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use prof_core::Capture;
use prof_core::analysis::{
    AllocList, AllocListQuery, CaptureDiff, CompareOptions, FindQuery, FindResult,
    MemoryCacheStats, MemoryQuery, MemoryReport, MemoryReportCache, StackTree, StackTreeOptions,
    alloc_list, compare, find_zones,
};
use prof_core::insights::{self, Budgets, Report};

/// Вид задачи (слот «последней»).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    // Порядок — индексы слотов `KINDS`.
    Insights = 0,
    Find = 1,
    Compare = 2,
    Locks = 3,
    Memory = 4,
    /// Горячие стеки колсайта / сообщений / ожиданий (вид «Стек /
    /// Исходник»).
    Hot = 5,
}

/// Имя потока фоновых расчётов.
const THREAD_NAME: &str = "egui-prof-jobs";

/// Видов задач (слотов «последней»).
pub(crate) const KINDS: usize = 6;

/// Задача вида «Память»: отчёт и, для открытых разделов, дерево стеков и
/// список выделений.
#[derive(Clone, Debug)]
pub(crate) struct MemoryJob {
    pub query: MemoryQuery,
    /// Дерево стеков (раздел «Стеки» открыт).
    pub tree: Option<StackTreeOptions>,
    /// Список выделений (раздел «Выделения» открыт).
    pub list: Option<AllocListQuery>,
}

/// Результат вида «Память».
#[derive(Debug)]
pub(crate) struct MemoryOut {
    pub report: MemoryReport,
    pub tree: Option<(StackTreeOptions, StackTree)>,
    /// Список и снимок, индексами событий которого он записан.
    pub list: Option<(AllocListQuery, AllocList, Capture)>,
    /// Счётчики досчёта отчёта (после этой задачи).
    pub cache: MemoryCacheStats,
}

/// Задача горячих стеков: группы и, если есть символизатор, счётчики
/// строк исходника (сколько раз `файл:строка` в горячих стеках, по числу
/// событий).
#[derive(Clone, Debug)]
pub(crate) struct HotJob {
    pub query: crate::source_view::HotStacksQuery,
    pub range: prof_core::TimeRange,
    /// Символы для счётчиков строк (синхронно, в этом потоке).
    pub symbolizer: Option<Arc<prof_symbols::Symbolizer>>,
}

/// Результат горячих стеков.
#[derive(Debug)]
pub(crate) struct HotOut {
    pub query: crate::source_view::HotStacksQuery,
    pub hot: prof_core::analysis::HotStacks,
    /// Счётчики строк по файлам (как записаны в символах).
    pub lines: crate::source_view::LineCounts,
    /// Сколько групп учтено в счётчиках строк.
    pub counted: crate::source_view::Counted,
}

/// Запрос.
#[derive(Debug)]
pub(crate) enum Request {
    Insights(Box<Budgets>),
    Find(Box<FindQuery>),
    Compare(Arc<Capture>, Box<CompareOptions>),
    Locks {
        range: prof_core::TimeRange,
        by_name: bool,
    },
    Memory(Box<MemoryJob>),
    Hot(Box<HotJob>),
    /// Тест: паника внутри расчёта вида.
    #[cfg(test)]
    Panic(Kind),
}

impl Request {
    pub(crate) fn kind(&self) -> Kind {
        match self {
            Self::Insights(_) => Kind::Insights,
            Self::Find(_) => Kind::Find,
            Self::Compare(..) => Kind::Compare,
            Self::Locks { .. } => Kind::Locks,
            Self::Memory(_) => Kind::Memory,
            Self::Hot(_) => Kind::Hot,
            #[cfg(test)]
            Self::Panic(k) => *k,
        }
    }
}

/// Результат.
#[derive(Debug)]
pub(crate) enum Output {
    Insights(Report),
    Find(FindResult),
    Compare(CaptureDiff),
    Locks(Vec<prof_core::analysis::LockSummary>),
    Memory(Box<MemoryOut>),
    Hot(Box<HotOut>),
    /// Расчёт упал (паника анализа) — текст паники.
    Failed(Kind, String),
}

/// Готовая задача.
#[derive(Debug)]
pub(crate) struct Done {
    pub id: u64,
    /// Поколение истории, по снимку которой считали.
    pub generation: u64,
    /// Время расчёта.
    pub took: Duration,
    pub output: Output,
}

struct Job {
    id: u64,
    /// Вьюпорт, который будить готовым результатом.
    viewport: egui::ViewportId,
    capture: Capture,
    request: Request,
}

/// Один ожидающий запрос и один результат на слот; тяжёлые значения
/// освобождаются после выхода из короткой критической секции.
pub(crate) struct Mailbox<J, R, const N: usize> {
    inner: Mutex<MailState<J, R, N>>,
    wake: Condvar,
    pub(crate) finished: Arc<AtomicU64>,
}
struct MailState<J, R, const N: usize> {
    pending: [Option<(u64, J)>; N],
    ready: [Option<(u64, R)>; N],
    latest: [u64; N],
    cursor: usize,
    closed: bool,
}
impl<J, R, const N: usize> std::fmt::Debug for Mailbox<J, R, N> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mailbox")
            .field("slots", &N)
            .finish_non_exhaustive()
    }
}
impl<J, R, const N: usize> Mailbox<J, R, N> {
    pub(crate) fn new(finished: Arc<AtomicU64>) -> Self {
        Self {
            inner: Mutex::new(MailState {
                pending: std::array::from_fn(|_| None),
                ready: std::array::from_fn(|_| None),
                latest: [0; N],
                cursor: 0,
                closed: false,
            }),
            wake: Condvar::new(),
            finished,
        }
    }
    pub(crate) fn submit(&self, slot: usize, id: u64, job: J) {
        let (old, result) = {
            let mut q = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            q.latest[slot] = id;
            (q.pending[slot].replace((id, job)), q.ready[slot].take())
        };
        if old.is_some() {
            self.finished.fetch_add(1, Ordering::Release);
        }
        drop((old, result));
        self.wake.notify_one();
    }
    pub(crate) fn recv(&self) -> Option<(u64, usize, J)> {
        let mut q = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if q.closed {
                return None;
            }
            for offset in 0..N {
                let slot = (q.cursor + offset) % N;
                if let Some((id, job)) = q.pending[slot].take() {
                    q.cursor = (slot + 1) % N;
                    return Some((id, slot, job));
                }
            }
            q = self.wake.wait(q).unwrap_or_else(PoisonError::into_inner);
        }
    }
    /// Дешёвая проверка между порциями работы; устаревший запрос не удерживает
    /// поток до конца собственного линейного обхода.
    pub(crate) fn current(&self, slot: usize, id: u64) -> bool {
        let state = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        !state.closed && state.latest[slot] == id
    }

    pub(crate) fn publish(&self, slot: usize, id: u64, result: R) -> bool {
        let (old, refused, current) = {
            let mut q = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            if q.closed || q.latest[slot] != id {
                (None, Some(result), false)
            } else {
                (q.ready[slot].replace((id, result)), None, true)
            }
        };
        drop((old, refused));
        current
    }
    pub(crate) fn take(&self, slot: usize) -> Option<(u64, R)> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .ready[slot]
            .take()
    }
    pub(crate) fn cancel(&self, slot: usize, id: u64) {
        drop(self.cancel_take_ready(slot, id));
    }

    /// Отмена и передача готового результата одним замком: после обновления
    /// latest прежний running уже не может опубликовать ещё один результат.
    pub(crate) fn cancel_take_ready(&self, slot: usize, id: u64) -> Option<(u64, R)> {
        let (pending, ready) = {
            let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            state.latest[slot] = id;
            (state.pending[slot].take(), state.ready[slot].take())
        };
        if pending.is_some() {
            self.finished.fetch_add(1, Ordering::Release);
        }
        drop(pending);
        ready
    }

    pub(crate) fn close(&self) {
        let discarded = {
            let mut q = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            q.closed = true;
            (
                std::mem::replace(&mut q.pending, std::array::from_fn(|_| None)),
                std::mem::replace(&mut q.ready, std::array::from_fn(|_| None)),
            )
        };
        drop(discarded);
        self.wake.notify_all();
    }
}

/// Фоновые задачи панели.
#[derive(Debug, Default)]
pub(crate) struct Jobs {
    #[cfg(test)]
    fail_spawn: bool,
    mailbox: Option<Arc<Mailbox<Job, Done, KINDS>>>,
    failed: [Option<Done>; KINDS],
    next_id: u64,
    /// Последняя отправленная задача каждого вида.
    latest: [u64; KINDS],
    /// Задача вида ещё считается.
    busy: [bool; KINDS],
    /// Задач, отданных текущему потоку.
    sent: u64,
    /// Задач, завершённых потоком: результат в канале **и** пробуждение
    /// UI уже заказано (или задача вытеснена более новой того же вида).
    /// Тесты ждут по нему реального завершения, а не по времени.
    finished: Arc<AtomicU64>,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Job")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl Jobs {
    #[cfg(test)]
    fn set_spawn_failure(&mut self, fail: bool) {
        self.fail_spawn = fail;
    }

    /// Отправить задачу на снимке `capture`. Прежняя задача того же вида
    /// становится устаревшей: её результат не будет принят. Готовый
    /// результат разбудит текущий вьюпорт `ctx`.
    pub fn submit(&mut self, ctx: &egui::Context, capture: &Capture, request: Request) {
        self.submit_to(ctx, ctx.viewport_id(), capture, request);
    }

    /// [`Self::submit`] с явным вьюпортом для пробуждения.
    pub fn submit_to(
        &mut self,
        ctx: &egui::Context,
        viewport: egui::ViewportId,
        capture: &Capture,
        request: Request,
    ) {
        let kind = request.kind() as usize;
        self.next_id += 1;
        let id = self.next_id;
        self.latest[kind] = id;
        self.failed[kind] = None;
        self.busy[kind] = true;
        let job = Job {
            id,
            viewport,
            capture: capture.clone(),
            request,
        };
        if self.mailbox.is_none() {
            let mailbox = Arc::new(Mailbox::new(Arc::clone(&self.finished)));
            let worker_mailbox = Arc::clone(&mailbox);
            let worker_ctx = ctx.clone();
            #[cfg(test)]
            let fail_spawn = self.fail_spawn;
            #[cfg(not(test))]
            let fail_spawn = false;
            let spawned = if fail_spawn {
                Err(std::io::Error::other("injected worker spawn failure"))
            } else {
                prof_core::mem::spawn_internal(
                    std::thread::Builder::new().name(THREAD_NAME.into()),
                    move || worker(&worker_mailbox, &worker_ctx),
                )
            };
            if let Err(error) = spawned {
                self.busy[kind] = false;
                drop(job);
                self.failed[kind] = Some(Done {
                    id,
                    generation: capture.generation(),
                    took: Duration::ZERO,
                    output: Output::Failed(request_kind(kind), error.to_string()),
                });
                ctx.request_repaint_of(viewport);
                return;
            }
            self.mailbox = Some(mailbox);
        }
        self.sent += 1;
        self.mailbox
            .as_ref()
            .expect("почтовый ящик создан")
            .submit(kind, id, job);
    }

    /// Отменить задачу вида: её результат (по прежним параметрам) не будет
    /// принят.
    pub fn cancel(&mut self, kind: Kind) {
        self.next_id += 1;
        self.latest[kind as usize] = self.next_id;
        self.busy[kind as usize] = false;
        self.failed[kind as usize] = None;
        if let Some(q) = &self.mailbox {
            q.cancel(kind as usize, self.next_id);
        }
    }

    /// Задача вида ещё считается.
    pub fn busy(&self, kind: Kind) -> bool {
        self.busy[kind as usize]
    }

    /// Какие-то задачи ещё считаются.
    pub fn any_busy(&self) -> bool {
        self.busy.iter().any(|&b| b)
    }

    /// Задач, досчитанных фоновым потоком (включая отменённые).
    #[cfg(test)]
    pub fn finished(&self) -> u64 {
        self.finished.load(Ordering::Acquire)
    }

    /// Поток всё сделал: каждая отданная задача досчитана (или вытеснена),
    /// и пробуждение UI по ней уже заказано — после ещё одного кадра
    /// панель не получит запоздалого пробуждения.
    pub fn quiescent(&self) -> bool {
        self.mailbox.is_none() || self.finished.load(Ordering::Acquire) >= self.sent
    }

    /// Готовые актуальные результаты (устаревшие отброшены).
    pub fn poll(&mut self, mut accept: impl FnMut(Done)) {
        for slot in 0..KINDS {
            if let Some(done) = self.failed[slot].take()
                && done.id == self.latest[slot]
            {
                accept(done);
            }
        }
        let Some(q) = &self.mailbox else { return };
        for slot in 0..KINDS {
            if let Some((id, done)) = q.take(slot)
                && id == self.latest[slot]
            {
                self.busy[slot] = false;
                accept(done);
            }
        }
    }
}
impl Drop for Jobs {
    fn drop(&mut self) {
        if let Some(q) = &self.mailbox {
            q.close();
        }
    }
}
fn request_kind(index: usize) -> Kind {
    [
        Kind::Insights,
        Kind::Find,
        Kind::Compare,
        Kind::Locks,
        Kind::Memory,
        Kind::Hot,
    ][index]
}

/// Троттлинг перезапроса по новым данным: `true` — пора считать. Иначе,
/// если перезапрос нужен (`pending`), — разовая перерисовка к моменту,
/// когда станет пора: без неё событийная панель осталась бы с устаревшим
/// результатом, если новых событий больше нет.
pub(crate) fn throttle(
    ctx: &egui::Context,
    refresh_ms: f32,
    now: f64,
    requested_at: f64,
    pending: bool,
) -> bool {
    if !pending {
        return false;
    }
    let left = f64::from(refresh_ms) / 1000.0 - (now - requested_at);
    // Остаток в пределах дрожания таймера — уже пора.
    if left < crate::state::WAKE_SLACK {
        return true;
    }
    ctx.request_repaint_after(Duration::from_secs_f64(left));
    false
}

/// Текст заглушки, пока результата нет: ошибка расчёта — только если
/// новый расчёт не идёт (иначе «вычисление»).
pub(crate) fn pending_text(
    theme: &crate::theme::ProfTheme,
    error: Option<&str>,
    busy: bool,
) -> String {
    match error {
        Some(e) if !busy => format!("{}: {e}", theme.strings.job_failed),
        _ => theme.strings.computing.to_string(),
    }
}

/// Состояние расчёта для шапки вида: «вычисление», ошибка (поверх
/// прежнего результата — с пометкой «результат устарел») или `None` —
/// шапка показывает сводку результата.
pub(crate) fn job_status(
    theme: &crate::theme::ProfTheme,
    busy: bool,
    error: Option<&str>,
    has_result: bool,
) -> Option<(String, egui::Color32)> {
    if busy {
        return Some((theme.strings.computing.to_string(), theme.text_weak));
    }
    let e = error?;
    let mut s = format!("{}: {e}", theme.strings.job_failed);
    if has_result {
        s.push_str(" · ");
        s.push_str(&theme.strings.result_stale);
    }
    Some((s, theme.msg_error))
}

/// Отчёт по памяти досчётом, дерево стеков и список выделений.
fn memory_job(cache: &mut MemoryReportCache, capture: &Capture, job: &MemoryJob) -> MemoryOut {
    let report = cache.report(capture, &job.query);
    let tree = job
        .tree
        .map(|o| (o, StackTree::build(capture, &report.stacks, o)));
    let list = job
        .list
        .map(|q| (q, alloc_list(capture, &q), capture.clone()));
    MemoryOut {
        report,
        tree,
        list,
        cache: cache.stats(),
    }
}

fn worker(q: &Mailbox<Job, Done, KINDS>, ctx: &egui::Context) {
    let mut mem_cache = MemoryReportCache::new();
    while let Some((id, slot, job)) = q.recv() {
        if !q.current(slot, id) {
            q.finished.fetch_add(1, Ordering::Release);
            continue;
        }
        let started = Instant::now();
        let generation = job.capture.generation();
        let kind = job.request.kind();
        let viewport = job.viewport;
        let run = std::panic::AssertUnwindSafe(|| match job.request {
            Request::Insights(budgets) => {
                Output::Insights(insights::run(&job.capture, &budgets, None))
            }
            Request::Find(query) => Output::Find(find_zones(&job.capture, &query)),
            Request::Compare(base, options) => {
                Output::Compare(compare(&base, &job.capture, &options))
            }
            Request::Locks { range, by_name } => Output::Locks(prof_core::analysis::lock_report(
                &job.capture,
                range,
                by_name,
            )),
            Request::Memory(m) => {
                Output::Memory(Box::new(memory_job(&mut mem_cache, &job.capture, &m)))
            }
            Request::Hot(h) => Output::Hot(Box::new(crate::source_view::hot_job(&job.capture, &h))),
            #[cfg(test)]
            Request::Panic(_) => panic!("сбой анализа"),
        });
        let output = std::panic::catch_unwind(run).unwrap_or_else(|p| {
            // Паника посреди досчёта могла оставить кэш в середине.
            mem_cache.clear();
            let msg = p
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic".to_owned());
            Output::Failed(kind, msg)
        });
        let done = Done {
            id: job.id,
            generation,
            took: started.elapsed(),
            output,
        };
        if q.publish(slot, id, done) {
            ctx.request_repaint_of(viewport);
        }
        q.finished.fetch_add(1, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spawn_failure_is_terminal_and_explicit_retry_starts_worker() {
        let ctx = egui::Context::default();
        let cap = Capture::new();
        let mut jobs = Jobs::default();
        jobs.set_spawn_failure(true);
        jobs.submit(&ctx, &cap, Request::Panic(Kind::Locks));
        assert!(!jobs.busy(Kind::Locks));
        assert!(jobs.mailbox.is_none());
        let mut got = Vec::new();
        jobs.poll(|done| got.push(done));
        assert!(matches!(
            &got[..],
            [Done {
                output: Output::Failed(Kind::Locks, _),
                ..
            }]
        ));
        jobs.set_spawn_failure(false);
        jobs.submit(
            &ctx,
            &cap,
            Request::Locks {
                range: prof_core::TimeRange::all(),
                by_name: true,
            },
        );
        assert!(matches!(
            &wait(&mut jobs, Kind::Locks)[..],
            [Done {
                output: Output::Locks(_),
                ..
            }]
        ));
    }

    #[test]
    fn mailbox_replaces_pending_and_ready_before_worker_consumption() {
        let finished = Arc::new(AtomicU64::new(0));
        let q: Mailbox<Arc<()>, Arc<()>, 2> = Mailbox::new(Arc::clone(&finished));
        let first = Arc::new(());
        let pinned = Arc::downgrade(&first);
        q.submit(0, 1, first);
        for id in 2..=1000 {
            q.submit(0, id, Arc::new(()));
        }
        assert!(
            pinned.upgrade().is_none(),
            "вытесненный снимок освобождён до работы потока"
        );
        assert_eq!(finished.load(Ordering::Acquire), 999);
        q.submit(1, 2000, Arc::new(()));
        let (id, slot, _) = q.recv().unwrap();
        assert_eq!((id, slot), (1000, 0));
        assert!(
            !q.publish(0, 999, Arc::new(())),
            "устаревший результат не держится"
        );
        let old_result = Arc::new(());
        let old_pin = Arc::downgrade(&old_result);
        assert!(q.publish(0, id, old_result));
        q.submit(0, 1001, Arc::new(()));
        assert!(old_pin.upgrade().is_none());
        let (id, slot, _) = q.recv().unwrap();
        assert_eq!((id, slot), (2000, 1), "горячий слот не вытесняет другие");
        q.close();
        assert!(q.recv().is_none());
    }

    #[test]
    fn mailbox_cancel_releases_pending_and_rejects_running_result() {
        let q: Mailbox<Arc<()>, (), 1> = Mailbox::new(Arc::new(AtomicU64::new(0)));
        let payload = Arc::new(());
        let pin = Arc::downgrade(&payload);
        q.submit(0, 1, payload);
        q.cancel(0, 2);
        assert!(pin.upgrade().is_none());
        assert!(!q.publish(0, 1, ()));
        assert!(q.take(0).is_none());
        q.close();
    }

    fn wait(jobs: &mut Jobs, kind: Kind) -> Vec<Done> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut got = Vec::new();
        while jobs.busy(kind) {
            assert!(Instant::now() < deadline, "задача зависла");
            std::thread::sleep(Duration::from_millis(2));
            jobs.poll(|d| got.push(d));
        }
        got
    }

    #[test]
    fn panic_in_analysis_reports_failure_and_keeps_the_worker() {
        let ctx = egui::Context::default();
        let cap = Capture::new();
        let mut jobs = Jobs::default();
        jobs.submit(&ctx, &cap, Request::Panic(Kind::Locks));
        let got = wait(&mut jobs, Kind::Locks);
        assert!(
            matches!(&got[..], [Done { output: Output::Failed(Kind::Locks, m), .. }] if m.contains("сбой")),
            "{got:?}"
        );
        // Поток жив: следующая задача считается им же.
        jobs.submit(
            &ctx,
            &cap,
            Request::Locks {
                range: prof_core::TimeRange::all(),
                by_name: true,
            },
        );
        let got = wait(&mut jobs, Kind::Locks);
        assert!(
            matches!(
                &got[..],
                [Done {
                    output: Output::Locks(_),
                    ..
                }]
            ),
            "{got:?}"
        );
    }

    #[test]
    fn cancelled_job_result_is_dropped() {
        let ctx = egui::Context::default();
        let cap = Capture::new();
        let mut jobs = Jobs::default();
        jobs.submit(
            &ctx,
            &cap,
            Request::Locks {
                range: prof_core::TimeRange::all(),
                by_name: true,
            },
        );
        jobs.cancel(Kind::Locks);
        assert!(!jobs.busy(Kind::Locks));
        // Дождаться, что задача действительно досчитана и её результат
        // лежит в канале, — иначе проверка прошла бы и без отбраковки.
        let deadline = Instant::now() + Duration::from_secs(10);
        while jobs.finished() < 1 {
            assert!(Instant::now() < deadline, "задача зависла");
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut got = 0;
        jobs.poll(|_| got += 1);
        assert_eq!(got, 0, "результат отменённой задачи не принят");
        assert!(!jobs.busy(Kind::Locks));
    }

    #[test]
    fn result_wakes_the_submitting_viewport() {
        let ctx = egui::Context::default();
        let woken = Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = Arc::clone(&woken);
        ctx.set_request_repaint_callback(move |info| {
            log.lock().unwrap().push(info.viewport_id);
        });
        let child = egui::ViewportId::from_hash_of("egui-prof-window");
        let mut jobs = Jobs::default();
        jobs.submit_to(
            &ctx,
            child,
            &Capture::new(),
            Request::Locks {
                range: prof_core::TimeRange::all(),
                by_name: true,
            },
        );
        let got = wait(&mut jobs, Kind::Locks);
        assert_eq!(got.len(), 1);
        // Рабочий поток сначала публикует результат, затем будит вьюпорт:
        // результат уже виден, а пробуждение может ещё не дойти — ждём его.
        let deadline = Instant::now() + Duration::from_secs(10);
        while !woken.lock().unwrap().contains(&child) {
            assert!(Instant::now() < deadline, "вьюпорт не разбужен");
            std::thread::sleep(Duration::from_millis(1));
        }
        let woken = woken.lock().unwrap();
        assert!(woken.contains(&child), "{woken:?}");
        assert!(
            !woken.contains(&egui::ViewportId::ROOT),
            "корневой вьюпорт не будим: {woken:?}"
        );
    }

    #[test]
    fn pending_text_hides_old_error_while_computing() {
        let theme = crate::theme::ProfTheme::dark();
        assert_eq!(
            pending_text(&theme, Some("x"), true),
            theme.strings.computing.as_ref()
        );
        assert!(pending_text(&theme, Some("x"), false).contains(theme.strings.job_failed.as_ref()));
        let (s, _) = job_status(&theme, false, Some("x"), true).unwrap();
        assert!(s.contains(theme.strings.result_stale.as_ref()), "{s}");
        let (s, _) = job_status(&theme, false, Some("x"), false).unwrap();
        assert!(!s.contains(theme.strings.result_stale.as_ref()), "{s}");
        assert!(job_status(&theme, false, None, true).is_none());
        let (s, _) = job_status(&theme, true, Some("x"), true).unwrap();
        assert_eq!(s, theme.strings.computing.as_ref());
    }
}
