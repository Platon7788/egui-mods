//! Фоновые расчёты тяжёлых видов (insights, «найти зону», сравнение).
//!
//! На 10 млн зон такой расчёт — сотни миллисекунд; в кадре UI он
//! заморозил бы панель. Задача получает **снимок** истории
//! (`Capture::clone` разделяет неизменные куски зон — микросекунды) и
//! считается в потоке `egui-prof-jobs`, пока UI и приём работают с живой
//! историей. Поток создаётся при первой задаче и завершается вместе с
//! панелью. Из очереди берётся только последняя задача каждого вида
//! (устаревшие запросы не считаются), готовый результат будит UI
//! (`Context::request_repaint`).

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use prof_core::Capture;
use prof_core::analysis::{
    CaptureDiff, CompareOptions, FindQuery, FindResult, compare, find_zones,
};
use prof_core::insights::{self, Budgets, Report};

/// Вид задачи (слот «последней»).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Insights = 0,
    Find = 1,
    Compare = 2,
    Locks = 3,
}

const KINDS: usize = 4;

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
}

impl Request {
    fn kind(&self) -> Kind {
        match self {
            Self::Insights(_) => Kind::Insights,
            Self::Find(_) => Kind::Find,
            Self::Compare(..) => Kind::Compare,
            Self::Locks { .. } => Kind::Locks,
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
    /// становится устаревшей: её результат не будет принят.
    pub fn submit(&mut self, ctx: &egui::Context, capture: &Capture, request: Request) {
        let kind = request.kind() as usize;
        self.next_id += 1;
        let id = self.next_id;
        self.latest[kind] = id;
        self.busy[kind] = true;
        let job = Job {
            id,
            capture: capture.clone(),
            request,
        };
        let job = match &self.tx {
            Some(tx) => match tx.send(job) {
                Ok(()) => return,
                Err(e) => e.0,
            },
            None => job,
        };
        // Первая задача или поток умер — (пере)создать.
        let (tx, rx) = channel();
        let (dtx, drx) = channel();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("egui-prof-jobs".into())
            .spawn(move || worker(&rx, &dtx, &ctx));
        if spawned.is_ok() && tx.send(job).is_ok() {
            self.tx = Some(tx);
            self.rx = Some(drx);
        } else {
            self.busy[kind] = false;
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

    /// Готовые актуальные результаты (устаревшие отброшены).
    pub fn poll(&mut self, mut accept: impl FnMut(Done)) {
        let Some(rx) = &self.rx else { return };
        loop {
            match rx.try_recv() {
                Ok(done) => {
                    let kind = match done.output {
                        Output::Insights(_) => Kind::Insights,
                        Output::Find(_) => Kind::Find,
                        Output::Compare(_) => Kind::Compare,
                        Output::Locks(_) => Kind::Locks,
                    } as usize;
                    if done.id == self.latest[kind] {
                        self.busy[kind] = false;
                        accept(done);
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // Поток упал (паника в анализе) — следующая задача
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

fn worker(rx: &Receiver<Job>, tx: &Sender<Done>, ctx: &egui::Context) {
    while let Ok(first) = rx.recv() {
        // Только последняя задача каждого вида.
        let mut slots: [Option<Job>; KINDS] = [None, None, None, None];
        let mut put = |job: Job| {
            let k = job.request.kind() as usize;
            slots[k] = Some(job);
        };
        put(first);
        while let Ok(job) = rx.try_recv() {
            put(job);
        }
        for job in slots.into_iter().flatten() {
            let started = Instant::now();
            let generation = job.capture.generation();
            let output = match job.request {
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
            };
            let done = Done {
                id: job.id,
                generation,
                took: started.elapsed(),
                output,
            };
            if tx.send(done).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    }
}
