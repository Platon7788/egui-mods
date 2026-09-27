//! Фоновые расчёты по диапазону времени: статистика, флейм-граф и дерево
//! вызовов по выделению ([`crate::ViewScope::Selection`]) и счётчики
//! поиска («k/N» совпадений).
//!
//! Выделение может накрывать миллионы зон — в кадре UI такой проход
//! (`O(зон в диапазоне)`) заморозил бы панель на десятки миллисекунд.
//! Задача получает **снимок** истории (`Capture::clone` разделяет
//! неизменные куски — микросекунды) и считается в потоке
//! `egui-prof-range`; из очереди берётся только последняя задача каждого
//! слота, готовый результат будит вьюпорт, из которого задачу отправили.
//! Поток «тихий» для учёта памяти (`prof_core::mem::spawn_internal`),
//! создаётся при первой задаче и завершается вместе с панелью; паника
//! расчёта поток не убивает — слот освобождается без результата.
//!
//! Устроено как [`crate::jobs`], но отдельно: те задачи — виды анализа
//! со своими ключами и ошибками, эти — лёгкие запросы видов по диапазону.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use prof_core::{
    CallTree, Capture, ScopeStats, StatsOrder, StatsQuery, StatsScratch, TimeRange, TreeQuery,
};

/// Имя потока.
const THREAD_NAME: &str = "egui-prof-range";

/// Слот задачи (из очереди считается последняя задача слота).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    Stats = 0,
    Flame = 1,
    Tree = 2,
    Search = 3,
}

const SLOTS: usize = 4;

/// Ключ совпадения поиска: порядок обхода совпадений — по началу, затем
/// потоку и глубине.
pub(crate) type MatchKey = (u64, u32, u16);

/// Задача.
#[derive(Clone, Debug)]
pub(crate) enum Task {
    /// Статистика диапазона.
    Stats {
        range: TimeRange,
        thread: Option<u32>,
    },
    /// Дерево вызовов диапазона сверху вниз.
    Tree {
        range: TimeRange,
        thread: Option<u32>,
    },
    /// Совпадения поиска: всего и строго до `before` (номер текущего —
    /// «до» + 1). `mask` — по индексу колсайта; `lanes` — потоки, по
    /// которым ходит поиск.
    Search {
        mask: Arc<Vec<bool>>,
        lanes: Arc<Vec<u32>>,
        before: Option<MatchKey>,
    },
}

/// Результат.
#[derive(Debug)]
pub(crate) enum Output {
    Stats(Vec<ScopeStats>),
    Tree(CallTree),
    Search { total: u64, before: u64 },
}

struct Job {
    id: u64,
    slot: usize,
    cap: Capture,
    task: Task,
    viewport: egui::ViewportId,
}

struct Done {
    id: u64,
    slot: usize,
    /// `None` — расчёт упал (паника).
    out: Option<Output>,
}

/// Очередь задач по диапазону панели.
#[derive(Default)]
pub(crate) struct RangeJobs {
    tx: Option<Sender<Job>>,
    rx: Option<Receiver<Done>>,
    next_id: u64,
    /// Id последней задачи слота (устаревшие результаты отбрасываются).
    latest: [u64; SLOTS],
    busy: [bool; SLOTS],
    /// Готовые результаты: `(id задачи, результат)`.
    ready: [Option<(u64, Output)>; SLOTS],
    sent: u64,
    finished: Arc<AtomicU64>,
}

impl std::fmt::Debug for RangeJobs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RangeJobs")
            .field("busy", &self.busy)
            .field("sent", &self.sent)
            .finish_non_exhaustive()
    }
}

impl RangeJobs {
    /// Отправить задачу слота; возвращает её id (результат забирается
    /// [`Self::take`] с этим id).
    pub fn submit(&mut self, ctx: &egui::Context, cap: &Capture, slot: Slot, task: Task) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        let s = slot as usize;
        self.latest[s] = id;
        self.busy[s] = true;
        self.ready[s] = None;
        let job = Job {
            id,
            slot: s,
            cap: cap.clone(),
            task,
            viewport: ctx.viewport_id(),
        };
        let job = match &self.tx {
            Some(tx) => match tx.send(job) {
                Ok(()) => {
                    self.sent += 1;
                    return id;
                }
                Err(e) => e.0,
            },
            None => job,
        };
        // Первый запрос (или поток завершился) — новый поток.
        let (tx, rx) = channel::<Job>();
        let (dtx, drx) = channel::<Done>();
        let ctx = ctx.clone();
        let finished = Arc::new(AtomicU64::new(0));
        let fin = Arc::clone(&finished);
        let spawned = prof_core::mem::spawn_internal(
            std::thread::Builder::new().name(THREAD_NAME.into()),
            move || worker(&rx, &dtx, &ctx, &fin),
        );
        self.sent = 0;
        self.finished = finished;
        self.busy = [false; SLOTS];
        if spawned.is_ok() && tx.send(job).is_ok() {
            self.busy[s] = true;
            self.sent = 1;
            self.tx = Some(tx);
            self.rx = Some(drx);
        } else {
            self.tx = None;
            self.rx = None;
        }
        id
    }

    /// Забыть задачи прежнего захвата: поток завершится, результаты
    /// отброшены; нумерация задач продолжается (id, запомненные видами,
    /// не совпадут с новыми).
    pub fn reset(&mut self) {
        self.tx = None;
        self.rx = None;
        self.busy = [false; SLOTS];
        self.ready = Default::default();
        self.latest = [0; SLOTS];
    }

    /// Принять готовые результаты (в начале кадра).
    pub fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        loop {
            match rx.try_recv() {
                Ok(done) => {
                    if done.id == self.latest[done.slot] {
                        self.busy[done.slot] = false;
                        self.ready[done.slot] = done.out.map(|o| (done.id, o));
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.tx = None;
                    self.rx = None;
                    self.busy = [false; SLOTS];
                    break;
                }
            }
        }
    }

    /// Забрать результат задачи `id` слота (другой id — результат
    /// устарел и остаётся лежать до новой задачи).
    pub fn take(&mut self, slot: Slot, id: u64) -> Option<Output> {
        let s = slot as usize;
        match &self.ready[s] {
            Some((done, _)) if *done == id => self.ready[s].take().map(|r| r.1),
            _ => None,
        }
    }

    /// Задача слота ещё считается.
    pub fn busy(&self, slot: Slot) -> bool {
        self.busy[slot as usize]
    }

    /// Какая-нибудь задача считается.
    pub fn any_busy(&self) -> bool {
        self.busy.iter().any(|&b| b)
    }

    /// Поток всё досчитал, включая пробуждения UI (для тестов простоя).
    pub fn quiescent(&self) -> bool {
        self.tx.is_none() || self.finished.load(Ordering::Acquire) >= self.sent
    }
}

fn worker(rx: &Receiver<Job>, tx: &Sender<Done>, ctx: &egui::Context, finished: &AtomicU64) {
    let mut scratch = StatsScratch::new();
    while let Ok(first) = rx.recv() {
        // Только последняя задача каждого слота.
        let mut slots: [Option<Job>; SLOTS] = std::array::from_fn(|_| None);
        let mut taken = 0u64;
        let mut put = |j: Job| {
            taken += 1;
            let s = j.slot;
            slots[s] = Some(j);
        };
        put(first);
        while let Ok(j) = rx.try_recv() {
            put(j);
        }
        let mut viewports = Vec::new();
        for job in slots.into_iter().flatten() {
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run(&job.cap, &job.task, &mut scratch)
            }))
            .ok();
            if out.is_none() {
                // Буфер мог остаться в середине расчёта.
                scratch = StatsScratch::new();
            }
            let _ = tx.send(Done {
                id: job.id,
                slot: job.slot,
                out,
            });
            if !viewports.contains(&job.viewport) {
                viewports.push(job.viewport);
            }
        }
        for v in viewports {
            ctx.request_repaint_of(v);
        }
        finished.fetch_add(taken, Ordering::Release);
    }
}

fn run(cap: &Capture, task: &Task, scratch: &mut StatsScratch) -> Output {
    match task {
        Task::Stats { range, thread } => {
            let q = StatsQuery {
                range: *range,
                thread: *thread,
                include_open: true,
                now_ns: cap.end_ns(),
                order: StatsOrder::SelfDesc,
            };
            let mut out = Vec::new();
            cap.stats_into(&q, scratch, &mut out);
            Output::Stats(out)
        }
        Task::Tree { range, thread } => {
            let q = TreeQuery {
                range: *range,
                thread: *thread,
                include_open: true,
                now_ns: cap.end_ns(),
            };
            let mut tree = CallTree::default();
            cap.call_tree_into(&q, &mut tree);
            Output::Tree(tree)
        }
        Task::Search {
            mask,
            lanes,
            before,
        } => {
            let (total, before) = count_matches(cap, mask, lanes, *before);
            Output::Search { total, before }
        }
    }
}

/// Совпадения поиска по потокам `lanes`: всего и с ключом строго меньше
/// `before`. `O(зон)` — только в фоне.
fn count_matches(
    cap: &Capture,
    mask: &[bool],
    lanes: &[u32],
    before: Option<MatchKey>,
) -> (u64, u64) {
    let hit = |z: &prof_core::Zone| {
        z.location
            .index()
            .and_then(|i| mask.get(i).copied())
            .unwrap_or(false)
    };
    let (mut total, mut less) = (0u64, 0u64);
    for &tid in lanes {
        let Some(lane) = cap.lane(tid) else { continue };
        for depth in 0..lane.depth_count() {
            let d16 = u16::try_from(depth).unwrap_or(u16::MAX);
            for z in lane.zones(depth).iter() {
                if hit(z) {
                    total += 1;
                    if before.is_some_and(|b| (z.start_ns, tid, d16) < b) {
                        less += 1;
                    }
                }
            }
        }
    }
    (total, less)
}
