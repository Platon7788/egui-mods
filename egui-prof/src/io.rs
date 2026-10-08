//! Ограниченные фоновые файловые операции с событием готовности.
//! Admission включает очередь, работу и ещё не забранные итоги; в простое
//! worker спит на Condvar. Запись использует уникальный соседний tempfile,
//! ошибочная операция не уничтожает прежний файл или temp другого запроса.
//! Отмена кооперативна: чтение — между кусками, разбор — между wire-блоками,
//! запись — до необратимой стадии sync/rename. Drop не ждёт I/O в UI.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};

use egui::{Context, ViewportId};
use prof_core::Capture;

/// Номер операции, позволяющий связать итог с запросом и отменить его.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct IoTicket(pub u64);

/// Операция файлового сервиса.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum IoOp {
    /// Сохранение .prof.
    Save,
    /// Экспорт Chrome Trace JSON.
    ExportChromeTrace,
    /// Загрузка .prof.
    Load,
}

/// Итог успешной операции.
#[derive(Clone, Debug)]
pub enum IoOutput {
    /// Файл записан.
    Written,
    /// Файл загружен.
    Loaded(Arc<Capture>),
}

impl PartialEq for IoOutput {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Written, Self::Written) => true,
            (Self::Loaded(a), Self::Loaded(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// Итог файловой операции. Отмена тоже даёт терминальный итог.
#[derive(Clone, Debug, PartialEq)]
pub struct IoDone<T = ()> {
    /// Номер запроса.
    pub ticket: IoTicket,
    /// Операция.
    pub op: IoOp,
    /// Назначение или источник.
    pub path: PathBuf,
    /// Метка вызывающего.
    pub tag: T,
    /// Итог или объяснение ошибки.
    pub result: Result<IoOutput, String>,
}

impl<T> IoDone<T> {
    /// Загруженный захват при успехе.
    #[must_use]
    pub fn capture(&self) -> Option<&Arc<Capture>> {
        match &self.result {
            Ok(IoOutput::Loaded(c)) => Some(c),
            _ => None,
        }
    }
    /// Объяснение ошибки.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.result.as_ref().err().map(String::as_str)
    }
    /// Операция закончилась отменой, а не ошибкой источника/диска.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.error() == Some(CANCELLED)
    }
}

/// Ограничения сервиса. Лимит модели — оценка памяти Capture на границах
/// блоков; может превышаться на стоимость блока/finalization, это не RSS cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfIoConfig {
    /// Worker-потоков: нормализуется в 1..=8 и не выше max_operations.
    pub workers: usize,
    /// Принятых запросов, включая ready-результаты: нормализуется в 1..=64.
    pub max_operations: usize,
    /// Максимум входного файла до и во время чтения.
    pub max_input_bytes: usize,
    /// Максимум оценки декодированной модели.
    pub max_model_bytes: usize,
}
impl Default for ProfIoConfig {
    fn default() -> Self {
        let limits = prof_core::export::LoadLimits::default();
        Self {
            workers: 2,
            max_operations: 8,
            max_input_bytes: limits.max_input_bytes,
            max_model_bytes: limits.max_model_bytes,
        }
    }
}

const CANCELLED: &str = "file operation cancelled";
const WORKING: u8 = 0;
const CANCELLED_STAGE: u8 = 1;
const COMMITTING: u8 = 2;
const FINISHED: u8 = 3;

#[derive(Default)]
struct Token(AtomicU8);
impl Token {
    fn check(&self) -> std::io::Result<()> {
        if self.0.load(Ordering::Acquire) == CANCELLED_STAGE {
            // Write::write_all повторяет Interrupted; отмена должна
            // быть терминальной ошибкой, иначе worker зациклится.
            Err(std::io::Error::other(CANCELLED))
        } else {
            Ok(())
        }
    }
    fn begin_commit(&self) -> std::io::Result<()> {
        self.0
            .compare_exchange(WORKING, COMMITTING, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|_| std::io::Error::other(CANCELLED))
    }
    fn cancel(&self) -> bool {
        self.0
            .compare_exchange(
                WORKING,
                CANCELLED_STAGE,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }
    fn finish(&self, result: Result<IoOutput, String>) -> Result<IoOutput, String> {
        match self.0.swap(FINISHED, Ordering::AcqRel) {
            CANCELLED_STAGE => Err(CANCELLED.into()),
            _ => result,
        }
    }
}

type Hook = Arc<dyn Fn() + Send + Sync>;
type Work = Box<dyn FnOnce(&Path, &Token) -> Result<IoOutput, String> + Send>;

static DESTINATIONS: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
struct Destination(PathBuf);
impl Destination {
    fn reserve(path: &Path) -> std::io::Result<Self> {
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()?.join(path)
        };
        let mut key = PathBuf::new();
        for component in absolute.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir => {
                    key.pop();
                }
                _ => key.push(component.as_os_str()),
            }
        }
        // На Windows обычные имена регистронезависимы. Файловых обращений
        // в admission нет; symlink/HardLink aliases всё равно защищены
        // отдельными tempfile и атомарным rename.
        #[cfg(windows)]
        let key = PathBuf::from(key.to_string_lossy().to_uppercase());
        let mut destinations = DESTINATIONS
            .get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !destinations.insert(key.clone()) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                "a save to this destination is already in progress",
            ));
        }
        Ok(Self(key))
    }
}
impl Drop for Destination {
    fn drop(&mut self) {
        if let Some(destinations) = DESTINATIONS.get() {
            destinations
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&self.0);
        }
    }
}

struct Job<T> {
    ticket: IoTicket,
    op: IoOp,
    path: PathBuf,
    tag: T,
    token: Arc<Token>,
    work: Work,
    destination: Option<Destination>,
}
struct Queue<T> {
    jobs: VecDeque<Job<T>>,
    closing: bool,
    retired_receiver: Option<Receiver<IoDone<T>>>,
}
struct Shared<T> {
    queue: Mutex<Queue<T>>,
    ready: Condvar,
    tx: Sender<IoDone<T>>,
    hook: Mutex<Option<Hook>>,
    shutdown: Arc<Shutdown>,
}

#[derive(Default)]
struct ShutdownState {
    workers: usize,
    closed: bool,
}
#[derive(Default)]
struct Shutdown {
    state: Mutex<ShutdownState>,
    done: Condvar,
}

/// Ожидание обычного завершения приложения после закрытия event loop.
/// Сам handle не удерживает captures и не блокирует при Drop.
#[derive(Clone)]
pub struct ProfIoShutdown(Arc<Shutdown>);
impl ProfIoShutdown {
    /// Дождаться Drop сервиса и окончания всех его worker.
    /// Вызывать только после удаления ProfIo, вне интерактивного UI.
    /// Нельзя вызывать из worker этого сервиса или on_done callback:
    /// такой вызов ожидал бы завершения собственного потока.
    /// Не даёт гарантий при принудительном завершении процесса.
    pub fn wait(self) {
        let mut state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
        while !state.closed || state.workers > 0 {
            state = self
                .0
                .done
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

struct WorkerExit(Arc<Shutdown>);
impl Drop for WorkerExit {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.workers -= 1;
        drop(state);
        self.0.done.notify_all();
    }
}

/// Ограниченный файловый сервис. Существующие методы сохранены; busy
/// включает готовые незабранные итоги. Ошибка admission — WouldBlock.
pub struct ProfIo<T = ()> {
    shared: Arc<Shared<T>>,
    rx: Receiver<IoDone<T>>,
    next: u64,
    active: HashMap<IoTicket, Arc<Token>>,
    workers: usize,
    config: ProfIoConfig,
    write_tickets: HashSet<IoTicket>,
    finish_writes_on_drop: bool,
}
impl<T> std::fmt::Debug for ProfIo<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProfIo")
            .field("next", &self.next)
            .field("busy", &self.active.len())
            .field("workers", &self.workers)
            .finish_non_exhaustive()
    }
}
impl<T: Send + 'static> Default for ProfIo<T> {
    fn default() -> Self {
        Self::new()
    }
}
impl<T: Send + 'static> ProfIo<T> {
    /// С ограничениями по умолчанию; потоки создаются при первом запросе.
    #[must_use]
    pub fn new() -> Self {
        Self::with_config(ProfIoConfig::default())
    }
    /// Настроить admission и пределы загрузки до начала операций.
    #[must_use]
    pub fn with_config(mut config: ProfIoConfig) -> Self {
        config.max_operations = config.max_operations.clamp(1, 64);
        config.workers = config.workers.clamp(1, 8).min(config.max_operations);
        let (tx, rx) = channel();
        Self {
            shared: Arc::new(Shared {
                queue: Mutex::new(Queue {
                    jobs: VecDeque::new(),
                    closing: false,
                    retired_receiver: None,
                }),
                ready: Condvar::new(),
                tx,
                hook: Mutex::new(None),
                shutdown: Arc::new(Shutdown::default()),
            }),
            rx,
            next: 0,
            active: HashMap::new(),
            workers: 0,
            config,
            write_tickets: HashSet::new(),
            finish_writes_on_drop: false,
        }
    }
    /// Фактические нормализованные ограничения.
    #[must_use]
    pub fn config(&self) -> ProfIoConfig {
        self.config
    }
    /// Зарегистрировать сервис у владельца shutdown после закрытия окна.
    #[must_use]
    pub fn shutdown_handle(&self) -> ProfIoShutdown {
        ProfIoShutdown(Arc::clone(&self.shared.shutdown))
    }
    /// При Drop отменить загрузки, но дописать принятые save/export.
    /// UI не ждёт; владелец должен ждать shutdown_handle вне event loop.
    pub fn finish_writes_on_drop(&mut self) {
        self.finish_writes_on_drop = true;
    }
    /// Обработчик готовности вызывается вне замков сервиса из worker.
    pub fn set_on_done(&self, hook: Option<Arc<dyn Fn() + Send + Sync>>) {
        *self
            .shared
            .hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = hook;
    }
    /// Заказать кадр нужного вьюпорта по готовности.
    pub fn set_repaint(&self, ctx: &Context, viewport: ViewportId) {
        let ctx = ctx.clone();
        self.set_on_done(Some(Arc::new(move || ctx.request_repaint_of(viewport))));
    }
    /// Сохранить снимок в фоне.
    /// # Errors
    /// Admission заполнен, назначение уже занято, worker не создался.
    pub fn save(
        &mut self,
        capture: Arc<Capture>,
        path: impl Into<PathBuf>,
        tag: T,
    ) -> std::io::Result<IoTicket> {
        self.write(IoOp::Save, capture, path.into(), tag)
    }
    /// Экспортировать Chrome Trace в фоне.
    /// # Errors
    /// Как у [`Self::save`].
    pub fn export_chrome_trace(
        &mut self,
        capture: Arc<Capture>,
        path: impl Into<PathBuf>,
        tag: T,
    ) -> std::io::Result<IoTicket> {
        self.write(IoOp::ExportChromeTrace, capture, path.into(), tag)
    }
    /// Загрузить файл с ограничениями и отменой на границах блоков.
    /// # Errors
    /// Admission заполнен, worker не создался. Ошибки чтения/разбора
    /// возвращаются готовым результатом, не блокируя UI.
    pub fn load(&mut self, path: impl Into<PathBuf>, tag: T) -> std::io::Result<IoTicket> {
        let limits = prof_core::export::LoadLimits {
            max_input_bytes: self.config.max_input_bytes,
            max_model_bytes: self.config.max_model_bytes,
        };
        self.spawn(IoOp::Load, path.into(), tag, move |path, token| {
            let bytes =
                read_limited(path, limits.max_input_bytes, token).map_err(|e| e.to_string())?;
            let mut capture =
                prof_core::export::load_capture_with(&bytes, limits, |_| token.check().is_ok())
                    .map_err(|e| e.to_string())?;
            token.check().map_err(|e| e.to_string())?;
            // Публикация immutable файла: share дорожки и накопители здесь,
            // чтобы будущий Capture::clone в UI не копировал owned гистограммы.
            // Snapshot всё ещё O(дорожки + колсайты); подготовка идёт в worker.
            let published = capture.snapshot();
            drop(capture);
            token.check().map_err(|e| e.to_string())?;
            Ok(IoOutput::Loaded(Arc::new(published)))
        })
    }
    /// Запросить отмену. false — неизвестный ticket или операция уже
    /// достигла необратимого commit/terminal результата; UI никогда не ждёт.
    pub fn cancel(&mut self, ticket: IoTicket) -> bool {
        self.active.get(&ticket).is_some_and(|token| token.cancel())
    }
    /// Забрать готовые терминальные результаты, освободив admission.
    pub fn take_done(&mut self) -> Vec<IoDone<T>> {
        let done: Vec<_> = self.rx.try_iter().collect();
        for result in &done {
            self.active.remove(&result.ticket);
            self.write_tickets.remove(&result.ticket);
        }
        done
    }
    /// Принято, но итог ещё не забран.
    #[must_use]
    pub fn busy(&self) -> usize {
        self.active.len()
    }
    fn write(
        &mut self,
        op: IoOp,
        capture: Arc<Capture>,
        path: PathBuf,
        tag: T,
    ) -> std::io::Result<IoTicket> {
        self.spawn(op, path, tag, move |path, token| {
            prof_core::export::write_atomic(path, |file| {
                let mut writer = std::io::BufWriter::new(CancellableWriter { file, token });
                match op {
                    IoOp::ExportChromeTrace => {
                        prof_core::export::write_chrome_trace(&capture, &mut writer)?
                    }
                    _ => prof_core::export::save_capture(&capture, &mut writer)?,
                }
                writer.flush()?;
                token.begin_commit()
            })
            .map(|()| IoOutput::Written)
            .map_err(|e| e.to_string())
        })
    }
    fn spawn(
        &mut self,
        op: IoOp,
        path: PathBuf,
        tag: T,
        work: impl FnOnce(&Path, &Token) -> Result<IoOutput, String> + Send + 'static,
    ) -> std::io::Result<IoTicket> {
        if self.active.len() >= self.config.max_operations {
            return Err(std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                "file operation queue is full; consume results and retry",
            ));
        }
        let destination = if op == IoOp::Load {
            None
        } else {
            Some(Destination::reserve(&path)?)
        };
        while self.workers < self.config.workers {
            let shared = Arc::clone(&self.shared);
            shared
                .shutdown
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .workers += 1;
            let exit = WorkerExit(Arc::clone(&shared.shutdown));
            prof_core::mem::spawn_internal(
                std::thread::Builder::new().name("prof-io".into()),
                move || {
                    let _exit = exit;
                    worker(shared);
                },
            )?;
            self.workers += 1;
        }
        let next = self
            .next
            .checked_add(1)
            .ok_or_else(|| std::io::Error::other("file operation ticket space exhausted"))?;
        self.next = next;
        let ticket = IoTicket(next);
        let token = Arc::new(Token::default());
        self.active.insert(ticket, Arc::clone(&token));
        if op != IoOp::Load {
            self.write_tickets.insert(ticket);
        }
        self.shared
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .jobs
            .push_back(Job {
                ticket,
                op,
                path,
                tag,
                token,
                work: Box::new(work),
                destination,
            });
        self.shared.ready.notify_one();
        Ok(ticket)
    }
}

impl<T> Drop for ProfIo<T> {
    fn drop(&mut self) {
        for (ticket, token) in &self.active {
            if !self.finish_writes_on_drop || !self.write_tickets.contains(ticket) {
                token.cancel();
            }
        }
        let (_, replacement) = channel();
        let receiver = std::mem::replace(&mut self.rx, replacement);
        let mut queue = self
            .shared
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // Последние ссылки готовых captures также отпускает worker.
        queue.retired_receiver = Some(receiver);
        queue.closing = true;
        drop(queue);
        self.shared.ready.notify_all();
        self.shared
            .shutdown
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .closed = true;
        self.shared.shutdown.done.notify_all();
    }
}

fn worker<T: Send + 'static>(shared: Arc<Shared<T>>) {
    loop {
        let (job, retired_receiver) = {
            let mut queue = shared.queue.lock().unwrap_or_else(PoisonError::into_inner);
            while queue.jobs.is_empty() && !queue.closing {
                queue = shared
                    .ready
                    .wait(queue)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            let job = queue.jobs.pop_front();
            let retired = if job.is_none() {
                queue.retired_receiver.take()
            } else {
                None
            };
            (job, retired)
        };
        let Some(job) = job else {
            if let Some(receiver) = retired_receiver {
                for result in receiver.try_iter() {
                    report_shutdown_error(&result);
                }
            }
            break;
        };
        let Job {
            ticket,
            op,
            path,
            tag,
            token,
            work,
            destination,
        } = job;
        let result = if token.check().is_err() {
            Err(CANCELLED.into())
        } else {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&path, &token)))
                .unwrap_or_else(|_| Err("background file operation panicked".into()))
        };
        let result = token.finish(result);
        drop(destination);
        if let Err(error) = shared.tx.send(IoDone {
            ticket,
            op,
            path,
            tag,
            result,
        }) {
            report_shutdown_error(&error.0);
        }
        let hook = shared
            .hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(hook) = hook {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| hook()));
        }
    }
}

fn report_shutdown_error<T>(result: &IoDone<T>) {
    if let Err(error) = &result.result {
        let _ = writeln!(
            std::io::stderr(),
            "prof-io shutdown: {}: {error}",
            result.path.display()
        );
    }
}

struct CancellableWriter<'a> {
    file: &'a mut std::fs::File,
    token: &'a Token,
}
impl Write for CancellableWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.token.check()?;
        self.file.write(bytes)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.token.check()?;
        self.file.flush()
    }
}

fn read_limited(path: &Path, limit: usize, token: &Token) -> std::io::Result<Vec<u8>> {
    token.check()?;
    let mut file = std::fs::File::open(path)?;
    let oversized = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("file exceeds input limit of {limit} bytes"),
        )
    };
    if file.metadata()?.len() > limit as u64 {
        return Err(oversized());
    }
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 64 << 10];
    loop {
        token.check()?;
        let remaining = limit.saturating_sub(bytes.len());
        let length = chunk.len().min(remaining.saturating_add(1));
        let read = file.read(&mut chunk[..length])?;
        if read == 0 {
            return Ok(bytes);
        }
        if read > remaining {
            return Err(oversized());
        }
        bytes.try_reserve(read).map_err(std::io::Error::other)?;
        bytes.extend_from_slice(&chunk[..read]);
    }
}

/// Атомарно записать файл с уникальным tempfile. Это синхронный helper
/// для worker-потока, его нельзя вызывать из кадра UI с большим файлом.
/// Последний успешный commit побеждает; filesystem/power-loss ограничения
/// совпадают с [`prof_core::export::write_atomic`].
/// # Errors
/// Ошибка создания, записи, sync или rename; прежний файл сохраняется.
pub fn write_atomically(
    path: &Path,
    body: impl FnOnce(&mut dyn Write) -> std::io::Result<()>,
) -> std::io::Result<()> {
    prof_core::export::write_atomic(path, |file| body(file))
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    fn capture() -> Capture {
        let p = prof_core::Profiler::manual();
        p.set_enabled(true);
        let slot = prof_core::LocationSlot::new();
        for _ in 0..3 {
            let _z = p.zone(
                &slot,
                prof_core::Location::new("io.zone", file!(), line!(), "io"),
            );
            p.advance(10);
        }
        let mut c = Capture::new();
        c.ingest(&p.sync());
        c
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("egui-prof-io-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Ждать итогов по событию готовности (не опросом).
    fn wait(io: &mut ProfIo<u32>, ready: &mpsc::Receiver<()>, n: usize) -> Vec<IoDone<u32>> {
        let mut out = Vec::new();
        while out.len() < n {
            ready
                .recv_timeout(Duration::from_secs(10))
                .expect("событие готовности");
            out.extend(io.take_done());
        }
        out
    }

    #[test]
    fn save_export_and_load_report_by_event() {
        let d = dir("roundtrip");
        let mut io: ProfIo<u32> = ProfIo::new();
        let (tx, ready) = mpsc::channel();
        let calls = Arc::new(AtomicUsize::new(0));
        {
            let (tx, calls) = (Mutex::new(tx), Arc::clone(&calls));
            io.set_on_done(Some(Arc::new(move || {
                calls.fetch_add(1, Ordering::SeqCst);
                let _ = tx.lock().unwrap().send(());
            })));
        }
        let cap = Arc::new(capture());
        let prof = d.join("a.prof");
        let json = d.join("a.json");
        let t1 = io.save(Arc::clone(&cap), &prof, 1).unwrap();
        let t2 = io.export_chrome_trace(Arc::clone(&cap), &json, 2).unwrap();
        assert_eq!(io.busy(), 2);
        let done = wait(&mut io, &ready, 2);
        assert_eq!(io.busy(), 0);
        for d in &done {
            assert_eq!(d.result, Ok(IoOutput::Written), "{d:?}");
        }
        let mut tickets: Vec<_> = done.iter().map(|d| (d.ticket, d.op, d.tag)).collect();
        tickets.sort_by_key(|t| t.0);
        assert_eq!(
            tickets,
            vec![(t1, IoOp::Save, 1), (t2, IoOp::ExportChromeTrace, 2)]
        );
        assert!(std::fs::read_to_string(&json).unwrap().contains("io.zone"));
        assert!(!d.join("a.prof.part").exists(), "временный файл убран");

        let t3 = io.load(&prof, 3).unwrap();
        let done = wait(&mut io, &ready, 1);
        assert_eq!(
            (done[0].ticket, done[0].op, done[0].tag),
            (t3, IoOp::Load, 3)
        );
        let loaded = done[0].capture().expect("загружено");
        assert_eq!(loaded.zone_count(), 3);
        assert_eq!(calls.load(Ordering::SeqCst), 3, "одно событие на операцию");

        let _ = io.load(d.join("нет-такого.prof"), 4).unwrap();
        let done = wait(&mut io, &ready, 1);
        assert!(done[0].error().is_some(), "ошибка — итогом, не паникой");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn load_publishes_shared_snapshot_without_changing_native_or_text_semantics() {
        use prof_core::format::{BlockWriter, Level, SavedIntegrity, TextStatus};
        use prof_core::{Location, LocationId};
        let d = dir("shared-publication");
        let path = d.join("fixture.prof");
        let mut cap = Capture::new();
        let mut writer = BlockWriter::new();
        writer.begin(Vec::new(), 0, 0, 0);
        let zone = LocationId::from_raw(1);
        let message = LocationId::from_raw(2);
        writer.def_callsite(
            zone,
            &Location::new("publication.zone", "file", 1, "worker"),
        );
        writer.def_callsite(
            message,
            &Location::new("publication.message", "file", 2, "worker"),
        );
        writer.def_thread(1, 1, "publication worker");
        cap.ingest_block(&writer.finish());
        writer.begin(Vec::new(), 1, 0, 0);
        for (i, (text, status)) in [
            (None, TextStatus::Available),
            (Some(""), TextStatus::Available),
            (None, TextStatus::Unavailable),
            (Some("kept prefix"), TextStatus::Incomplete),
        ]
        .into_iter()
        .enumerate()
        {
            let tick = 1 + i as u64 * 2;
            writer
                .zone_begin_stacked_status(tick, zone, text, None, Some(0x123456), 0, status)
                .unwrap();
            writer.zone_end(tick + 1, false);
        }
        writer
            .message_stacked_status(10, Level::Info, None, message, "", 0, TextStatus::Available)
            .unwrap();
        writer
            .message_stacked_status(
                11,
                Level::Warn,
                Some(0x123456),
                message,
                "",
                0,
                TextStatus::Unavailable,
            )
            .unwrap();
        writer.capture_integrity(SavedIntegrity {
            dropped_events: 3,
            text_storage_losses: 2,
            ..Default::default()
        });
        cap.ingest_block(&writer.finish());
        let mut native = Vec::new();
        prof_core::export::save_capture(&cap, &mut native).unwrap();
        std::fs::write(&path, &native).unwrap();
        let decoded = prof_core::export::load_capture(&native).unwrap();
        let (tx, ready) = mpsc::channel();
        let mut io = ProfIo::<u32>::new();
        io.set_on_done(Some(Arc::new(move || {
            let _ = tx.send(());
        })));
        io.load(&path, 1).unwrap();
        let done = wait(&mut io, &ready, 1);
        let published = done[0].capture().expect("loaded snapshot");
        assert_eq!(published.zone_count(), decoded.zone_count());
        assert_eq!(published.integrity(), decoded.integrity());
        let serialize = |capture: &Capture| {
            let mut bytes = Vec::new();
            prof_core::export::save_capture(capture, &mut bytes).unwrap();
            bytes
        };
        let expected = serialize(&decoded);
        assert_eq!(serialize(published), expected);
        for _ in 0..3 {
            let clone = published.as_ref().clone();
            // Public lane pointer доказывает Shared публикацию, не только равные байты.
            assert!(std::ptr::eq(
                published.lane(1).unwrap(),
                clone.lane(1).unwrap()
            ));
            assert_eq!(serialize(&clone), expected);
            assert_eq!(clone.integrity(), published.integrity());
        }
        let reload = prof_core::export::load_capture(&serialize(published)).unwrap();
        assert_eq!(serialize(&reload), expected);
        let lane = reload.lane(1).unwrap();
        let zones = lane.zones(0);
        assert_eq!(lane.arg_status(&zones[0]), None);
        assert_eq!(lane.arg_status(&zones[1]), Some(TextStatus::Available));
        assert_eq!(lane.arg(&zones[1]), Some(""));
        assert_eq!(lane.arg_status(&zones[2]), Some(TextStatus::Unavailable));
        assert_eq!(lane.arg_status(&zones[3]), Some(TextStatus::Incomplete));
        assert_eq!(lane.arg(&zones[3]), Some("kept prefix"));
        assert_eq!(
            lane.message_text_status(&lane.messages()[0]),
            TextStatus::Available
        );
        assert_eq!(
            lane.message_text_status(&lane.messages()[1]),
            TextStatus::Unavailable
        );
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn failed_write_keeps_the_previous_file() {
        let d = dir("keep");
        let path = d.join("b.prof");
        std::fs::write(&path, b"old").unwrap();
        let res = write_atomically(&path, |w| {
            w.write_all(b"new-partial")?;
            Err(std::io::Error::other("сбой"))
        });
        assert!(res.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        assert!(!d.join("b.prof.part").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Два производителя временных файлов не разделяют inode/handle:
    /// завершение первого публикует только его байты, второй ещё ждёт.
    #[test]
    fn concurrent_atomic_writers_never_share_the_temporary_file() {
        let d = dir("atomic-concurrent");
        let path = d.join("same.prof");
        std::fs::write(&path, b"old").unwrap();
        let (entered_a, a_entered) = mpsc::channel();
        let (release_a, a_release) = mpsc::channel();
        let first_path = path.clone();
        let first = std::thread::spawn(move || {
            write_atomically(&first_path, |writer| {
                writer.write_all(b"capture-A")?;
                writer.flush()?;
                entered_a.send(()).unwrap();
                a_release.recv().unwrap();
                Ok(())
            })
        });
        a_entered.recv_timeout(Duration::from_secs(10)).unwrap();
        let (entered_b, b_entered) = mpsc::channel();
        let (release_b, b_release) = mpsc::channel();
        let second_path = path.clone();
        let second = std::thread::spawn(move || {
            write_atomically(&second_path, |writer| {
                writer.write_all(b"capture-B")?;
                writer.flush()?;
                entered_b.send(()).unwrap();
                b_release.recv().unwrap();
                Ok(())
            })
        });
        b_entered.recv_timeout(Duration::from_secs(10)).unwrap();
        release_a.send(()).unwrap();
        let first_result = first.join().unwrap();
        let first_bytes = std::fs::read(&path).unwrap();
        // Всегда отпустить второй поток до assertions: RED не оставляет
        // заблокированный worker или открытый файл после паники теста.
        release_b.send(()).unwrap();
        let second_result = second.join().unwrap();
        assert!(first_result.is_ok(), "первая запись: {first_result:?}");
        assert_eq!(first_bytes, b"capture-A", "первая запись атомарна");
        assert!(second_result.is_ok(), "вторая запись: {second_result:?}");
        assert_eq!(std::fs::read(&path).unwrap(), b"capture-B");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn admission_includes_ready_results_and_cancelled_jobs_never_run() {
        let mut io = ProfIo::with_config(ProfIoConfig {
            workers: 1,
            max_operations: 2,
            ..Default::default()
        });
        let (ready_tx, ready) = mpsc::channel();
        io.set_on_done(Some(Arc::new(move || {
            let _ = ready_tx.send(());
        })));
        let (entered_tx, entered) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        io.spawn(IoOp::Load, "blocked".into(), 1, move |_, _| {
            entered_tx.send(()).unwrap();
            blocked.recv().unwrap();
            Ok(IoOutput::Written)
        })
        .unwrap();
        entered.recv_timeout(Duration::from_secs(10)).unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&calls);
        let cancelled = io
            .spawn(IoOp::Load, "queued".into(), 2, move |_, _| {
                count.fetch_add(1, Ordering::Relaxed);
                Ok(IoOutput::Written)
            })
            .unwrap();
        assert_eq!(io.workers, 1);
        assert_eq!(
            io.load("excess", 3).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        assert!(io.cancel(cancelled));
        release.send(()).unwrap();
        ready.recv_timeout(Duration::from_secs(10)).unwrap();
        ready.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(io.busy(), 2, "ready также удерживает admission");
        assert_eq!(
            io.load("still-excess", 3).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        let done = io.take_done();
        assert_eq!(done.len(), 2);
        assert_eq!(
            calls.load(Ordering::Relaxed),
            0,
            "отменённый queued work не исполнялся"
        );
        assert!(
            done.iter()
                .find(|d| d.ticket == cancelled)
                .unwrap()
                .is_cancelled()
        );
        assert_eq!(io.busy(), 0);
    }

    #[test]
    fn duplicate_destination_is_rejected_and_cancel_keeps_a_readable_old_capture() {
        let d = dir("cancel-write");
        let path = d.join("capture.prof");
        let old = capture();
        write_atomically(&path, |mut writer| {
            prof_core::export::save_capture(&old, &mut writer)
        })
        .unwrap();
        let old_bytes = std::fs::read(&path).unwrap();
        let mut io: ProfIo<u32> = ProfIo::new();
        let (ready_tx, ready) = mpsc::channel();
        io.set_on_done(Some(Arc::new(move || {
            let _ = ready_tx.send(());
        })));
        let (entered_tx, entered) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        let ticket = io
            .spawn(IoOp::Save, path.clone(), 1, move |path, token| {
                write_atomically(path, |writer| {
                    writer.write_all(b"unfinished replacement")?;
                    entered_tx.send(()).unwrap();
                    blocked.recv().unwrap();
                    token.begin_commit()
                })
                .map(|()| IoOutput::Written)
                .map_err(|e| e.to_string())
            })
            .unwrap();
        entered.recv_timeout(Duration::from_secs(10)).unwrap();
        let duplicate = io.save(Arc::new(capture()), &path, 2).unwrap_err();
        assert_eq!(duplicate.kind(), std::io::ErrorKind::WouldBlock);
        assert!(io.cancel(ticket));
        release.send(()).unwrap();
        let done = wait(&mut io, &ready, 1);
        assert!(done[0].is_cancelled());
        assert_eq!(std::fs::read(&path).unwrap(), old_bytes);
        assert_eq!(
            prof_core::export::load_capture(&old_bytes)
                .unwrap()
                .zone_count(),
            old.zone_count()
        );
        assert!(
            std::fs::read_dir(&d)
                .unwrap()
                .all(|e| e.unwrap().path() == path),
            "свои temp удалены"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn oversized_load_and_worker_panic_have_terminal_results() {
        let d = dir("bounded-load");
        let path = d.join("too-large.prof");
        std::fs::write(&path, [1; 32]).unwrap();
        let mut io = ProfIo::with_config(ProfIoConfig {
            workers: 1,
            max_input_bytes: 8,
            ..Default::default()
        });
        let (ready_tx, ready) = mpsc::channel();
        io.set_on_done(Some(Arc::new(move || {
            let _ = ready_tx.send(());
        })));
        io.load(&path, 1).unwrap();
        let done = wait(&mut io, &ready, 1);
        assert!(done[0].error().unwrap().contains("input limit"));
        io.spawn(IoOp::Load, "panic".into(), 2, |_, _| {
            panic!("контролируемый сбой")
        })
        .unwrap();
        let done = wait(&mut io, &ready, 1);
        assert!(done[0].error().unwrap().contains("panicked"));
        io.spawn(IoOp::Load, "after-panic".into(), 3, |_, _| {
            Ok(IoOutput::Written)
        })
        .unwrap();
        assert_eq!(wait(&mut io, &ready, 1)[0].result, Ok(IoOutput::Written));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn normal_shutdown_finishes_an_accepted_write_outside_the_caller() {
        let d = dir("normal-shutdown");
        let path = d.join("capture.prof");
        let mut io = ProfIo::<()>::new();
        io.finish_writes_on_drop();
        let shutdown = io.shutdown_handle();
        let (entered_tx, entered) = channel();
        let (release, blocked) = channel();
        io.spawn(IoOp::Save, path.clone(), (), move |path, token| {
            entered_tx.send(()).unwrap();
            blocked.recv_timeout(Duration::from_secs(10)).unwrap();
            prof_core::export::write_atomic(path, |file| {
                prof_core::export::save_capture(&Capture::new(), file)?;
                token.begin_commit()
            })
            .map_err(|e| e.to_string())?;
            Ok(IoOutput::Written)
        })
        .unwrap();
        entered.recv_timeout(Duration::from_secs(10)).unwrap();
        drop(io);
        let (done_tx, done) = channel();
        let waiter = std::thread::spawn(move || {
            shutdown.wait();
            done_tx.send(()).unwrap();
        });
        let finished_too_early = done.recv_timeout(Duration::from_millis(100)).is_ok();
        release.send(()).unwrap();
        if !finished_too_early {
            done.recv_timeout(Duration::from_secs(10)).unwrap();
        }
        waiter.join().unwrap();
        assert!(!finished_too_early, "shutdown waits for the accepted save");
        assert!(prof_core::export::load_capture(&std::fs::read(&path).unwrap()).is_ok());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn dropping_io_releases_ready_payloads_off_the_calling_thread() {
        struct Slow {
            release: mpsc::Receiver<()>,
            entered: mpsc::Sender<()>,
        }
        impl Drop for Slow {
            fn drop(&mut self) {
                self.entered.send(()).unwrap();
                self.release.recv().unwrap();
            }
        }
        let mut io = ProfIo::new();
        let (ready_tx, ready) = mpsc::channel();
        io.set_on_done(Some(Arc::new(move || {
            let _ = ready_tx.send(());
        })));
        let (release, blocked) = mpsc::channel();
        let (entered_tx, entered) = mpsc::channel();
        io.spawn(
            IoOp::Load,
            "ready".into(),
            Slow {
                release: blocked,
                entered: entered_tx,
            },
            |_, _| Ok(IoOutput::Written),
        )
        .unwrap();
        ready.recv_timeout(Duration::from_secs(10)).unwrap();
        let (returned_tx, returned) = mpsc::channel();
        let caller = std::thread::spawn(move || {
            drop(io);
            returned_tx.send(()).unwrap();
        });
        entered.recv_timeout(Duration::from_secs(10)).unwrap();
        let caller_returned = returned.recv_timeout(Duration::from_secs(2)).is_ok();
        release.send(()).unwrap();
        caller.join().unwrap();
        assert!(caller_returned, "Drop не ждёт деструктор ready payload");
    }
}
