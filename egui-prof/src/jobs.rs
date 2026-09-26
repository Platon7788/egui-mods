//! Фоновые расчёты тяжёлых видов (insights, «найти зону», сравнение,
//! блокировки, память, горячие стеки) и чтение исходников с диска.
//!
//! На 10 млн зон такой расчёт — сотни миллисекунд; в кадре UI он
//! заморозил бы панель. Задача получает **снимок** истории
//! (`Capture::clone` разделяет неизменные куски зон — микросекунды) и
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

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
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
    /// Файл исходника с диска.
    Source = 6,
}

/// Имя потока фоновых расчётов.
const THREAD_NAME: &str = "egui-prof-jobs";

/// Видов задач (слотов «последней»).
pub(crate) const KINDS: usize = 7;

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
}

/// Задача чтения исходника: первый существующий путь из кандидатов.
#[derive(Clone, Debug)]
pub(crate) struct SourceJob {
    /// Файл, как записан в символах (ключ).
    pub file: Arc<str>,
    /// Версия переотображения путей, по которой построены кандидаты.
    pub map_version: u64,
    pub candidates: Vec<std::path::PathBuf>,
}

/// Результат чтения исходника.
#[derive(Debug)]
pub(crate) struct SourceOut {
    pub file: Arc<str>,
    pub map_version: u64,
    pub result: Result<Arc<crate::source_view::SourceFile>, crate::source_view::SourceError>,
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
    Source(Box<SourceJob>),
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
            Self::Source(_) => Kind::Source,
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
    Source(Box<SourceOut>),
    /// Расчёт упал (паника анализа) — текст паники.
    Failed(Kind, String),
}

impl Output {
    fn kind(&self) -> Kind {
        match self {
            Self::Insights(_) => Kind::Insights,
            Self::Find(_) => Kind::Find,
            Self::Compare(_) => Kind::Compare,
            Self::Locks(_) => Kind::Locks,
            Self::Memory(_) => Kind::Memory,
            Self::Hot(_) => Kind::Hot,
            Self::Source(_) => Kind::Source,
            Self::Failed(k, _) => *k,
        }
    }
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

/// Фоновые задачи панели.
#[derive(Debug, Default)]
pub(crate) struct Jobs {
    tx: Option<Sender<Job>>,
    rx: Option<Receiver<Done>>,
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
        self.busy[kind] = true;
        let job = Job {
            id,
            viewport,
            capture: capture.clone(),
            request,
        };
        let job = match &self.tx {
            Some(tx) => match tx.send(job) {
                Ok(()) => {
                    self.sent += 1;
                    return;
                }
                Err(e) => e.0,
            },
            None => job,
        };
        // Первая задача или поток умер — (пере)создать.
        let (tx, rx) = channel();
        let (dtx, drx) = channel();
        let ctx = ctx.clone();
        // Счётчики — заново: задачи прежнего потока не вернутся.
        self.finished = Arc::new(AtomicU64::new(0));
        self.sent = 0;
        let finished = Arc::clone(&self.finished);
        // Поток — внутренний для учёта памяти с первого выделения:
        // служебные блоки `std` на его запуск (в этом потоке) и всё, что он
        // выделит сам (снимки, отчёты), — не память программы
        // (`spawn_internal`: запуск под `quiet`, поток — `quiet_thread`).
        let spawned = prof_core::mem::spawn_internal(
            std::thread::Builder::new().name(THREAD_NAME.into()),
            move || worker(&rx, &dtx, &ctx, &finished),
        );
        // Задачи прежнего потока (если он был) не вернутся.
        self.busy = [false; KINDS];
        if spawned.is_ok() && tx.send(job).is_ok() {
            self.tx = Some(tx);
            self.rx = Some(drx);
            self.busy[kind] = true;
            self.sent = 1;
        }
    }

    /// Отменить задачу вида: её результат (по прежним параметрам) не будет
    /// принят.
    pub fn cancel(&mut self, kind: Kind) {
        self.next_id += 1;
        self.latest[kind as usize] = self.next_id;
        self.busy[kind as usize] = false;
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
        self.tx.is_none() || self.finished.load(Ordering::Acquire) >= self.sent
    }

    /// Готовые актуальные результаты (устаревшие отброшены).
    pub fn poll(&mut self, mut accept: impl FnMut(Done)) {
        let Some(rx) = &self.rx else { return };
        loop {
            match rx.try_recv() {
                Ok(done) => {
                    let kind = done.output.kind() as usize;
                    if done.id == self.latest[kind] {
                        self.busy[kind] = false;
                        accept(done);
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // Поток не запустился или умер — следующая задача
                    // создаст новый.
                    self.tx = None;
                    self.rx = None;
                    self.busy = [false; KINDS];
                    break;
                }
            }
        }
    }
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
    // Меньше миллисекунды — уже пора: будильник на остаток округлился бы
    // до нуля (немедленная перерисовка вместо пересчёта).
    if left < 1e-3 {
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
        Some(e) if !busy => format!("{}: {e}", theme.s_job_failed),
        _ => theme.s_computing.to_string(),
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
        return Some((theme.s_computing.to_string(), theme.text_weak));
    }
    let e = error?;
    let mut s = format!("{}: {e}", theme.s_job_failed);
    if has_result {
        s.push_str(" · ");
        s.push_str(&theme.s_result_stale);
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

fn worker(rx: &Receiver<Job>, tx: &Sender<Done>, ctx: &egui::Context, finished: &AtomicU64) {
    // Поток «тихий» с первой строки (`spawn_internal`): выделения анализа
    // в учёт памяти программы не попадают.
    // Досчёт отчёта по памяти между задачами (см. модуль).
    let mut mem_cache = MemoryReportCache::new();
    while let Ok(first) = rx.recv() {
        // Только последняя задача каждого вида.
        let mut slots: [Option<Job>; KINDS] = std::array::from_fn(|_| None);
        let mut put = |job: Job| {
            let k = job.request.kind() as usize;
            if slots[k].replace(job).is_some() {
                // Вытеснена более новой: считать не будем.
                finished.fetch_add(1, Ordering::Release);
            }
        };
        put(first);
        while let Ok(job) = rx.try_recv() {
            put(job);
        }
        for job in slots.into_iter().flatten() {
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
                Request::Locks { range, by_name } => Output::Locks(
                    prof_core::analysis::lock_report(&job.capture, range, by_name),
                ),
                Request::Memory(m) => {
                    Output::Memory(Box::new(memory_job(&mut mem_cache, &job.capture, &m)))
                }
                Request::Hot(h) => {
                    Output::Hot(Box::new(crate::source_view::hot_job(&job.capture, &h)))
                }
                Request::Source(s) => Output::Source(Box::new(SourceOut {
                    result: crate::source_view::load_source(&s.candidates),
                    file: s.file,
                    map_version: s.map_version,
                })),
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
            if tx.send(done).is_err() {
                return;
            }
            ctx.request_repaint_of(viewport);
            finished.fetch_add(1, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            theme.s_computing.as_ref()
        );
        assert!(pending_text(&theme, Some("x"), false).contains(theme.s_job_failed.as_ref()));
        let (s, _) = job_status(&theme, false, Some("x"), true).unwrap();
        assert!(s.contains(theme.s_result_stale.as_ref()), "{s}");
        let (s, _) = job_status(&theme, false, Some("x"), false).unwrap();
        assert!(!s.contains(theme.s_result_stale.as_ref()), "{s}");
        assert!(job_status(&theme, false, None, true).is_none());
        let (s, _) = job_status(&theme, true, Some("x"), true).unwrap();
        assert_eq!(s, theme.s_computing.as_ref());
    }
}
