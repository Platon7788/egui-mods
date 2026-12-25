//! Фоновые расчёты по диапазону времени: статистика, флейм-граф и дерево
//! вызовов по выделению ([`crate::ViewScope::Selection`]) и счётчики
//! поиска («k/N» совпадений).
//!
//! Выделение может накрывать миллионы зон — в кадре UI такой проход
//! (`O(зон в диапазоне)`) заморозил бы панель на десятки миллисекунд.
//! Задача получает **снимок** истории: Shared-хранилища разделяют владельцев,
//! Own-хранилища копируются при `Capture::clone`. Mask/Flat/Messages получают
//! собственные узкие входы без полного Capture. Расчёт выполняется в потоке
//! `egui-prof-range`; из очереди берётся только последняя задача каждого
//! слота, готовый результат будит вьюпорт, из которого задачу отправили.
//! Поток «тихий» для учёта памяти (`prof_core::mem::spawn_internal`),
//! создаётся при первой задаче и завершается вместе с панелью; паника
//! расчёта поток не убивает — слот получает терминальную ошибку для UI.
//! Не более одной задачи выполняется и по одной ожидает/готова на слот.
//! Свои линейные обходы проверяют замену запроса порциями; запросы core
//! статистики/дерева и сортировка сообщений не имеют прерывания внутри.
//!
//! Устроено как [`crate::jobs`], но отдельно: те задачи — виды анализа
//! со своими ключами и ошибками, эти — лёгкие запросы видов по диапазону.

#[path = "search_mask.rs"]
pub(crate) mod search_mask;

use crate::jobs::Mailbox;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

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
    Navigate = 4,
    Messages = 5,
    RetireTree = 6,
    Mask = 7,
    Flat = 8,
    /// Освобождение произвольного значения (прежняя база сравнения).
    RetireAny = 9,
}

const SLOTS: usize = 10;

/// Ключ совпадения поиска: порядок обхода совпадений — по началу, затем
/// потоку и глубине.
pub(crate) type MatchKey = (u64, u32, u16);

/// Задача.
#[derive(Debug)]
pub(crate) enum Task {
    Mask(search_mask::Request),
    Flat {
        snapshot: egui_vtree::PreparedTree<crate::calltree::CallRow>,
        request: egui_vtree::FlatRequest,
        ctx: crate::calltree::WorkerCtx,
    },
    /// Инкрементальная сводка всей истории без ограничения потока.
    HistoryStats,
    RetireTree(Box<crate::calltree::TreeGarbage>),
    /// Значение, которое уничтожает рабочий поток, а не поток UI.
    Retire(Box<dyn std::any::Any + Send>),
    /// Индекс сообщений и снимок, по которому записаны позиции.
    Messages(crate::messages::MessageRequest),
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
    /// Полная подготовка арены выбранного направления, включая текущую маску.
    PreparedTree {
        range: TimeRange,
        thread: Option<u32>,
        bottom_up: bool,
        toggled: Arc<std::collections::HashSet<u64>>,
        mask: Option<(u64, Arc<Vec<bool>>)>,
    },
    /// Следующее совпадение без обхода зон в кадре UI.
    Navigate {
        mask: Arc<Vec<bool>>,
        lanes: Arc<Vec<u32>>,
        pivot: MatchKey,
        inclusive: bool,
        forward: bool,
    },
    #[cfg(test)]
    Panic,
    #[cfg(test)]
    Block {
        entered: Arc<std::sync::Barrier>,
        release: Arc<std::sync::Barrier>,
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
    Mask(search_mask::Result),
    Flat(Result<Box<egui_vtree::PreparedFlat>, egui_vtree::PrepareFlatError>),
    Stats(Vec<ScopeStats>),
    RetiredTree,
    Tree(CallTree),
    PreparedTree(Box<crate::calltree::PreparedTree>),
    Search {
        total: u64,
        before: u64,
    },
    /// Расчёт завершён ошибкой; повтор возможен явным запросом.
    Failed(String),
    Navigate(Option<MatchKey>),
    Messages(Box<crate::messages::MessageIndex>),
}

struct Job {
    cap: Capture,
    task: Task,
    viewport: egui::ViewportId,
}

/// Состояние расчёта и контекст принятого результата.
pub(crate) type AnalysisStatus<'a> = (bool, Option<&'a str>, Option<(u64, Option<TimeRange>)>);

/// Очередь задач по диапазону панели.
#[derive(Default)]
pub(crate) struct RangeJobs {
    #[cfg(test)]
    fail_spawn: bool,
    mailbox: Option<Arc<Mailbox<Job, Output, SLOTS>>>,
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
    #[cfg(test)]
    fn set_spawn_failure(&mut self, fail: bool) {
        self.fail_spawn = fail;
    }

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
            cap: if matches!(task, Task::Mask(_) | Task::Flat { .. } | Task::Messages(_)) {
                Capture::new()
            } else {
                cap.clone()
            },
            task,
            viewport: ctx.viewport_id(),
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
                self.busy[s] = false;
                self.ready[s] = Some((id, Output::Failed(error.to_string())));
                ctx.request_repaint();
                return id;
            }
            self.mailbox = Some(mailbox);
        }
        self.sent += 1;
        self.mailbox
            .as_ref()
            .expect("почтовый ящик создан")
            .submit(s, id, job);
        id
    }

    /// Gate действует на producer, отмену и принятие Tree: пока garbage
    /// занимает слот, новые готовые payload не накапливаются в UI disposal.
    pub(crate) fn can_update_tree(&self) -> bool {
        !self.busy(Slot::RetireTree)
    }

    /// Не более двух готовых Tree payload: один local и один mailbox.
    /// После cancel_take_ready старый running не публикуется; producer gate
    /// запрещает следующий Tree submit до освобождения этого bundle.
    pub(crate) fn cancel_tree_take_ready(&mut self) -> Option<Box<crate::calltree::TreeGarbage>> {
        assert!(self.can_update_tree(), "tree disposal slot must be free");
        let slot = Slot::Tree as usize;
        self.next_id += 1;
        self.latest[slot] = self.next_id;
        self.busy[slot] = false;
        let local = self.ready[slot].take();
        let mailbox = self
            .mailbox
            .as_ref()
            .and_then(|q| q.cancel_take_ready(slot, self.next_id));
        let tree = |ready: Option<(u64, Output)>| {
            ready.and_then(|(_, output)| match output {
                Output::PreparedTree(tree) => Some(tree),
                _ => None,
            })
        };
        let pair = [tree(local), tree(mailbox)];
        pair.iter()
            .any(Option::is_some)
            .then(|| Box::new(crate::calltree::TreeGarbage::Obsolete(pair)))
    }

    /// Тот же publication fence, что для Tree. Caller отменяет queued
    /// snapshot, пока прежняя принятая topology ещё у него/retirement worker.
    pub(crate) fn cancel_flat_take_ready(&mut self) -> Option<Box<crate::calltree::TreeGarbage>> {
        assert!(self.can_update_tree(), "flat disposal slot must be free");
        let slot = Slot::Flat as usize;
        self.next_id += 1;
        self.latest[slot] = self.next_id;
        self.busy[slot] = false;
        let local = self.ready[slot].take();
        let mailbox = self
            .mailbox
            .as_ref()
            .and_then(|q| q.cancel_take_ready(slot, self.next_id));
        let flat = |ready: Option<(u64, Output)>| {
            ready.and_then(|(_, output)| match output {
                Output::Flat(Ok(flat)) => Some(flat),
                _ => None,
            })
        };
        let pair = [flat(local), flat(mailbox)];
        pair.iter()
            .any(Option::is_some)
            .then(|| Box::new(crate::calltree::TreeGarbage::ObsoleteFlat(pair)))
    }

    /// Не вытеснять прежнее освобождение и не уничтожать его на вызывающем
    /// потоке: при занятом слоте владение остаётся у caller (один отложенный payload).
    pub(crate) fn retire_tree(
        &mut self,
        ctx: &egui::Context,
        retired: Box<crate::calltree::TreeGarbage>,
    ) -> Result<(), Box<crate::calltree::TreeGarbage>> {
        if self.mailbox.is_none() || self.busy(Slot::RetireTree) {
            return Err(retired);
        }
        self.submit(
            ctx,
            &Capture::new(),
            Slot::RetireTree,
            Task::RetireTree(retired),
        );
        Ok(())
    }

    /// Отдать значение на уничтожение рабочему потоку (прежняя база
    /// сравнения). Правила те же, что у [`Self::retire_tree`]: один
    /// ограниченный слот, при занятом слоте владение остаётся у caller.
    /// Рабочий поток создаётся при необходимости; если он не стартует,
    /// значение уничтожается здесь — как и у `retire_tree`.
    pub(crate) fn retire_any(
        &mut self,
        ctx: &egui::Context,
        retired: Box<dyn std::any::Any + Send>,
    ) -> Result<(), Box<dyn std::any::Any + Send>> {
        if self.busy(Slot::RetireAny) {
            return Err(retired);
        }
        self.submit(ctx, &Capture::new(), Slot::RetireAny, Task::Retire(retired));
        Ok(())
    }

    /// Снять запрос слота без ожидания рабочего потока.
    pub fn cancel(&mut self, slot: Slot) {
        self.next_id += 1;
        let s = slot as usize;
        self.latest[s] = self.next_id;
        self.busy[s] = false;
        self.ready[s] = None;
        if let Some(q) = &self.mailbox {
            q.cancel(s, self.next_id);
        }
    }

    /// Забыть задачи прежнего захвата: поток завершится, результаты
    /// отброшены; нумерация задач продолжается (id, запомненные видами,
    /// не совпадут с новыми).
    pub fn reset(&mut self) {
        if let Some(q) = self.mailbox.take() {
            q.close();
        }
        self.busy = [false; SLOTS];
        self.ready = Default::default();
        self.latest = [0; SLOTS];
        self.sent = 0;
        self.finished = Arc::new(AtomicU64::new(0));
    }

    /// Принять готовые результаты (в начале кадра).
    pub fn poll(&mut self) {
        let Some(q) = &self.mailbox else { return };
        for slot in 0..SLOTS {
            if let Some((id, out)) = q.take(slot)
                && id == self.latest[slot]
            {
                self.busy[slot] = false;
                self.ready[slot] = Some((id, out));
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

    /// Готов ли именно этот результат после poll, без передачи владения.
    pub(crate) fn has_ready(&self, slot: Slot, id: u64) -> bool {
        self.ready[slot as usize]
            .as_ref()
            .is_some_and(|(done, _)| *done == id)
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
        self.mailbox.is_none() || self.finished.load(Ordering::Acquire) >= self.sent
    }
}

impl Drop for RangeJobs {
    fn drop(&mut self) {
        if let Some(q) = &self.mailbox {
            q.close();
        }
    }
}
fn worker(q: &Mailbox<Job, Output, SLOTS>, ctx: &egui::Context) {
    let mut scratch = StatsScratch::new();
    let mut search_scratch = search_mask::Scratch::default();
    while let Some((id, slot, job)) = q.recv() {
        if !q.current(slot, id) {
            q.finished.fetch_add(1, Ordering::Release);
            continue;
        }
        if matches!(&job.task, Task::RetireTree(_) | Task::Retire(_)) {
            let viewport = job.viewport;
            match job.task {
                Task::RetireTree(retired) => (*retired).dispose(),
                Task::Retire(retired) => drop(retired),
                _ => unreachable!("retirement variants checked"),
            }
            if q.publish(slot, id, Output::RetiredTree) {
                ctx.request_repaint_of(viewport);
            }
            q.finished.fetch_add(1, Ordering::Release);
            continue;
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run(
                &job.cap,
                &job.task,
                &mut scratch,
                &mut search_scratch,
                &|| q.current(slot, id),
            )
        }));
        let out = match result {
            Ok(out) => out,
            Err(panic) => {
                scratch = StatsScratch::new();
                if matches!(job.task, Task::Mask(_)) {
                    search_scratch = search_mask::Scratch::default();
                }
                let text = panic
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_owned())
                    .or_else(|| panic.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "analysis panicked".to_owned());
                Output::Failed(text)
            }
        };
        if q.publish(slot, id, out) {
            ctx.request_repaint_of(job.viewport);
        }
        q.finished.fetch_add(1, Ordering::Release);
    }
}

fn run(
    cap: &Capture,
    task: &Task,
    scratch: &mut StatsScratch,
    search_scratch: &mut search_mask::Scratch,
    current: &dyn Fn() -> bool,
) -> Output {
    match task {
        Task::Flat {
            snapshot,
            request,
            ctx,
        } => Output::Flat(snapshot.prepare_flat(request, ctx, current).map(Box::new)),
        Task::Mask(request) => match search_scratch.run(request, current) {
            Ok(result) => Output::Mask(result),
            Err(error) => Output::Failed(error),
        },
        Task::RetireTree(_) | Task::Retire(_) => {
            unreachable!("retirement is handled before analysis")
        }
        #[cfg(test)]
        Task::Panic => panic!("сбой диапазонного анализа"),
        #[cfg(test)]
        Task::Block { entered, release } => {
            entered.wait();
            release.wait();
            Output::Stats(Vec::new())
        }
        Task::Navigate {
            mask,
            lanes,
            pivot,
            inclusive,
            forward,
        } => Output::Navigate(crate::search_nav::find_wrapped(
            cap, mask, lanes, *pivot, *inclusive, *forward, current,
        )),
        Task::Messages(snapshot) => {
            match crate::messages::build_snapshot_index(snapshot, current) {
                Some(index) => Output::Messages(Box::new(index)),
                None => Output::Failed("request superseded".to_owned()),
            }
        }
        Task::HistoryStats => Output::Stats(cap.history_stats(StatsOrder::SelfDesc)),
        Task::Stats { range, thread } => {
            let q = StatsQuery {
                range: *range,
                thread: *thread,
                include_open: true,
                now_ns: cap.last_event_ns(),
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
                now_ns: cap.last_event_ns(),
            };
            let mut tree = CallTree::default();
            cap.call_tree_into(&q, &mut tree);
            Output::Tree(tree)
        }
        Task::PreparedTree {
            range,
            thread,
            bottom_up,
            toggled,
            mask,
        } => {
            let query = TreeQuery {
                range: *range,
                thread: *thread,
                include_open: true,
                now_ns: cap.last_event_ns(),
            };
            let mut tree = CallTree::default();
            cap.call_tree_into(&query, &mut tree);
            match crate::calltree::prepare_tree(
                tree,
                *bottom_up,
                (**toggled).clone(),
                mask.clone(),
                current,
            ) {
                Some(prepared) => Output::PreparedTree(Box::new(prepared)),
                None => Output::Failed("request superseded".to_owned()),
            }
        }
        Task::Search {
            mask,
            lanes,
            before,
        } => {
            let (total, before) = count_matches(cap, mask, lanes, *before, current);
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
    current: &dyn Fn() -> bool,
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
            for (i, z) in lane.zones(depth).iter().enumerate() {
                if i.is_multiple_of(256) && !current() {
                    return (total, less);
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tree_disposal_collects_both_ready_owners_and_fences_late_publish() {
        use std::sync::{Barrier, Mutex};
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        let ctx = egui::Context::default();
        let mut jobs = RangeJobs::default();
        jobs.submit(
            &ctx,
            &Capture::new(),
            Slot::Stats,
            Task::Block {
                entered: entered.clone(),
                release: release.clone(),
            },
        );
        entered.wait();
        let local_probe = Arc::new(Mutex::new(None));
        let mailbox_probe = Arc::new(Mutex::new(None));
        let late_probe = Arc::new(Mutex::new(None));
        let slot = Slot::Tree as usize;
        jobs.ready[slot] = Some((
            1,
            Output::PreparedTree(crate::calltree::prepared_probe_fixture(local_probe.clone())),
        ));
        let mailbox = jobs.mailbox.as_ref().unwrap().clone();
        let old_id = 2;
        mailbox.submit(
            slot,
            old_id,
            Job {
                cap: Capture::new(),
                task: Task::Panic,
                viewport: ctx.viewport_id(),
            },
        );
        jobs.next_id = old_id;
        jobs.latest[slot] = old_id;
        assert!(mailbox.publish(
            slot,
            old_id,
            Output::PreparedTree(crate::calltree::prepared_probe_fixture(
                mailbox_probe.clone()
            ))
        ));
        let garbage = jobs.cancel_tree_take_ready().unwrap();
        assert!(local_probe.lock().unwrap().is_none());
        assert!(
            mailbox_probe.lock().unwrap().is_none(),
            "collect не уничтожает ready на UI"
        );
        jobs.retire_tree(&ctx, garbage).unwrap();
        assert!(
            !jobs.can_update_tree(),
            "producer/adoption ждут bounded retirement"
        );
        let late = {
            let probe = late_probe.clone();
            std::thread::spawn(move || {
                assert!(!mailbox.publish(
                    slot,
                    old_id,
                    Output::PreparedTree(crate::calltree::prepared_probe_fixture(probe))
                ));
            })
        };
        late.join().unwrap();
        release.wait();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while jobs.any_busy() {
            jobs.poll();
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert!(
            jobs.can_update_tree(),
            "completion освобождает gate для последнего desired запроса"
        );
        for probe in [local_probe, mailbox_probe, late_probe] {
            assert_ne!(probe.lock().unwrap().unwrap(), std::thread::current().id());
        }
        assert!(jobs.ready[slot].is_none());
    }

    #[test]
    fn retirement_is_bounded_and_drops_on_existing_worker() {
        use std::sync::{Barrier, Mutex};
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        let ctx = egui::Context::default();
        let mut jobs = RangeJobs::default();
        jobs.submit(
            &ctx,
            &Capture::new(),
            Slot::Stats,
            Task::Block {
                entered: entered.clone(),
                release: release.clone(),
            },
        );
        entered.wait();
        let probe = Arc::new(Mutex::new(None));
        jobs.retire_tree(
            &ctx,
            crate::calltree::TreeGarbage::arena(*crate::calltree::retirement_probe_fixture(
                probe.clone(),
            )),
        )
        .unwrap();
        let next_probe = Arc::new(Mutex::new(None));
        let rejected = jobs.retire_tree(
            &ctx,
            crate::calltree::TreeGarbage::arena(*crate::calltree::retirement_probe_fixture(
                next_probe.clone(),
            )),
        );
        assert!(
            rejected.is_err(),
            "не вытесняем занятое освобождение большим UI Drop"
        );
        assert!(
            next_probe.lock().unwrap().is_none(),
            "caller сохраняет владение"
        );
        assert!(
            probe.lock().unwrap().is_none(),
            "ожидает заблокированный общий worker"
        );
        release.wait();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while jobs.any_busy() {
            jobs.poll();
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert_ne!(probe.lock().unwrap().unwrap(), std::thread::current().id());
        drop(rejected);
    }

    #[test]
    fn spawn_failure_is_terminal_and_explicit_retry_starts_worker() {
        let ctx = egui::Context::default();
        let cap = Capture::new();
        let mut jobs = RangeJobs::default();
        jobs.set_spawn_failure(true);
        let id = jobs.submit(&ctx, &cap, Slot::Stats, Task::HistoryStats);
        assert!(!jobs.any_busy());
        assert!(matches!(
            jobs.take(Slot::Stats, id),
            Some(Output::Failed(_))
        ));
        assert!(jobs.mailbox.is_none());
        jobs.set_spawn_failure(false);
        let id = jobs.submit(&ctx, &cap, Slot::Stats, Task::HistoryStats);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while jobs.any_busy() {
            jobs.poll();
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert!(matches!(jobs.take(Slot::Stats, id), Some(Output::Stats(_))));
    }

    #[test]
    fn source_reset_does_not_join_running_analysis_or_accept_its_result() {
        use std::sync::{Barrier, mpsc};
        use std::time::Duration;
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        let cap = Capture::new();
        let ctx = egui::Context::default();
        let mut jobs = RangeJobs::default();
        let old = jobs.submit(
            &ctx,
            &cap,
            Slot::Stats,
            Task::Block {
                entered: entered.clone(),
                release: release.clone(),
            },
        );
        entered.wait();
        let (tx, rx) = mpsc::channel();
        let resetter = std::thread::spawn(move || {
            jobs.reset();
            tx.send(jobs).unwrap();
        });
        let reset = rx.recv_timeout(Duration::from_secs(2));
        // Освобождаем поток и при ошибке, чтобы тест не оставил зависшую работу.
        release.wait();
        resetter.join().unwrap();
        let mut jobs = reset.expect("reset не должен ждать заблокированный расчёт");
        jobs.poll();
        assert!(jobs.take(Slot::Stats, old).is_none());
        assert!(!jobs.any_busy());
        assert!(jobs.quiescent(), "старый worker не относится к новой эпохе");
    }

    #[test]
    fn panic_is_terminal_and_worker_accepts_a_retry() {
        let ctx = egui::Context::default();
        let cap = Capture::new();
        let mut jobs = RangeJobs::default();
        let id = jobs.submit(&ctx, &cap, Slot::Stats, Task::Panic);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while jobs.busy(Slot::Stats) {
            assert!(std::time::Instant::now() < deadline);
            jobs.poll();
            std::thread::yield_now();
        }
        assert!(
            matches!(jobs.take(Slot::Stats, id), Some(Output::Failed(e)) if e.contains("сбой"))
        );
        let id = jobs.submit(
            &ctx,
            &cap,
            Slot::Stats,
            Task::Stats {
                range: TimeRange::all(),
                thread: None,
            },
        );
        while jobs.busy(Slot::Stats) {
            assert!(std::time::Instant::now() < deadline);
            jobs.poll();
            std::thread::yield_now();
        }
        assert!(matches!(jobs.take(Slot::Stats, id), Some(Output::Stats(rows)) if rows.is_empty()));
    }

    /// Аннотация программы кончается через час: открытая зона в статистике
    /// и обоих деревьях тянется до последнего события, а не до неё.
    #[test]
    fn future_annotation_does_not_stretch_an_open_zone() {
        use prof_core::LocationId;
        const MS: u64 = 1_000_000;
        let (open, tick) = (LocationId::from_raw(1), LocationId::from_raw(2));
        let mut w = prof_core::format::BlockWriter::new();
        w.begin(Vec::new(), 1, 0, 0);
        w.zone_begin(0, open);
        w.zone_begin(499 * MS, tick);
        w.zone_end(500 * MS, false);
        w.annotation(500 * MS, 3_600_500 * MS, None, "план");
        let mut cap = Capture::new();
        cap.ingest_block(&w.finish());
        assert_eq!(cap.last_event_ns(), 500 * MS);
        assert_eq!(cap.end_ns(), 3_600_500 * MS);

        let run = |task: &Task| {
            run(
                &cap,
                task,
                &mut StatsScratch::new(),
                &mut search_mask::Scratch::default(),
                &|| true,
            )
        };
        let (range, thread) = (cap.time_range(), None);
        let Output::Stats(rows) = run(&Task::Stats { range, thread }) else {
            panic!("статистика");
        };
        let row = rows.iter().find(|r| r.location == open).expect("open");
        assert_eq!((row.total_ns, row.self_ns), (500 * MS, 499 * MS));
        let Output::Tree(tree) = run(&Task::Tree { range, thread }) else {
            panic!("дерево");
        };
        assert_eq!(tree.total_ns(), 500 * MS, "дерево флейм-графа");
        let prepared = run(&Task::PreparedTree {
            range,
            thread,
            bottom_up: false,
            toggled: Arc::default(),
            mask: None,
        });
        let Output::PreparedTree(tree) = prepared else {
            panic!("подготовленное дерево");
        };
        assert_eq!(tree.total_ns(), 500 * MS, "дерево вызовов");
    }
}
