//! Сохранение, экспорт и загрузка истории в фоне: [`ProfIo`].
//!
//! У каждого приложения с панелью один и тот же код: поток записи
//! `save_capture` / `write_chrome_trace`, поток чтения `load_capture` →
//! `ProfState::set_baseline`, событие «готово» в кадр UI. Здесь он один:
//! приложению остаётся выбрать путь.
//!
//! Всё по событиям: операция идёт в своём потоке (`prof-io`, «тихом» для
//! учёта памяти — сохранение истории не пишется в неё же), по завершении
//! итог кладётся в очередь и зовётся обработчик
//! ([`ProfIo::set_repaint`] — кадр вьюпорту панели,
//! [`ProfIo::set_on_done`] — любой). Кадр забирает итоги
//! ([`ProfIo::take_done`]) — без ожидания и без опроса по таймеру.
//! [`crate::ProfPanel`] делает всё это сам ([`crate::ProfPanel::save_to`],
//! [`crate::ProfPanel::export_chrome_trace`],
//! [`crate::ProfPanel::load_baseline`], итоги — [`crate::ProfEvents::io`]).
//!
//! Запись — во временный файл рядом (`<путь>.part`) и переименованием:
//! прерванное сохранение не портит прежний файл.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use egui::{Context, ViewportId};
use prof_core::Capture;

/// Номер операции [`ProfIo`] (растёт с каждой): связать итог с запросом.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct IoTicket(pub u64);

/// Операция [`ProfIo`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum IoOp {
    /// Сохранение `.prof` (`prof_core::export::save_capture`).
    Save,
    /// Экспорт Chrome Trace JSON (`prof_core::export::write_chrome_trace`).
    ExportChromeTrace,
    /// Загрузка `.prof` (`prof_core::export::load_capture`).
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

/// Итог операции [`ProfIo`].
#[derive(Clone, Debug, PartialEq)]
pub struct IoDone<T = ()> {
    /// Номер операции (вернула запускавшая функция).
    pub ticket: IoTicket,
    /// Что делали.
    pub op: IoOp,
    /// Файл.
    pub path: PathBuf,
    /// Метка вызывающего (зачем загружали и т. п.).
    pub tag: T,
    /// Итог: записано / загруженная история, или текст ошибки.
    pub result: Result<IoOutput, String>,
}

impl<T> IoDone<T> {
    /// Загруженная история (успешная [`IoOp::Load`]).
    #[must_use]
    pub fn capture(&self) -> Option<&Arc<Capture>> {
        match &self.result {
            Ok(IoOutput::Loaded(c)) => Some(c),
            _ => None,
        }
    }

    /// Текст ошибки (операция не удалась).
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.result.as_ref().err().map(String::as_str)
    }
}

/// Обработчик «операция завершена» (из потока `prof-io`).
type Hook = Arc<dyn Fn() + Send + Sync>;

/// Фоновые сохранение, экспорт и загрузка истории с событием готовности
/// (см. модуль). `T` — метка вызывающего, возвращается в итоге
/// ([`IoDone::tag`]).
pub struct ProfIo<T = ()> {
    tx: Sender<IoDone<T>>,
    rx: Receiver<IoDone<T>>,
    next: u64,
    busy: usize,
    hook: Arc<Mutex<Option<Hook>>>,
}

impl<T> std::fmt::Debug for ProfIo<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProfIo")
            .field("next", &self.next)
            .field("busy", &self.busy)
            .finish_non_exhaustive()
    }
}

impl<T: Send + 'static> Default for ProfIo<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Send + 'static> ProfIo<T> {
    /// Без операций и без обработчика.
    #[must_use]
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            next: 0,
            busy: 0,
            hook: Arc::new(Mutex::new(None)),
        }
    }

    /// Обработчик «операция завершена» (зовётся из потока операции после
    /// того, как итог готов к [`ProfIo::take_done`]). `None` — снять.
    pub fn set_on_done(&self, hook: Option<Arc<dyn Fn() + Send + Sync>>) {
        *self.hook.lock().unwrap_or_else(PoisonError::into_inner) = hook;
    }

    /// Событие готовности — кадр вьюпорту `viewport` (панель может жить в
    /// дочернем окне: корневой вьюпорт будить незачем).
    pub fn set_repaint(&self, ctx: &Context, viewport: ViewportId) {
        let ctx = ctx.clone();
        self.set_on_done(Some(Arc::new(move || ctx.request_repaint_of(viewport))));
    }

    /// Сохранить историю в `.prof` в фоне.
    ///
    /// # Errors
    ///
    /// Поток не создан.
    pub fn save(
        &mut self,
        capture: Arc<Capture>,
        path: impl Into<PathBuf>,
        tag: T,
    ) -> std::io::Result<IoTicket> {
        self.write(IoOp::Save, capture, path.into(), tag)
    }

    /// Экспортировать историю в Chrome Trace JSON в фоне.
    ///
    /// # Errors
    ///
    /// Поток не создан.
    pub fn export_chrome_trace(
        &mut self,
        capture: Arc<Capture>,
        path: impl Into<PathBuf>,
        tag: T,
    ) -> std::io::Result<IoTicket> {
        self.write(IoOp::ExportChromeTrace, capture, path.into(), tag)
    }

    /// Загрузить `.prof` в фоне (итог — [`IoOutput::Loaded`]).
    ///
    /// # Errors
    ///
    /// Поток не создан.
    pub fn load(&mut self, path: impl Into<PathBuf>, tag: T) -> std::io::Result<IoTicket> {
        let path = path.into();
        self.spawn(IoOp::Load, path, tag, |p| {
            let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
            let capture = prof_core::export::load_capture(&bytes).map_err(|e| e.to_string())?;
            Ok(IoOutput::Loaded(Arc::new(capture)))
        })
    }

    /// Готовые итоги (в порядке завершения). Не ждёт: зовите в кадре,
    /// заказанном обработчиком готовности.
    pub fn take_done(&mut self) -> Vec<IoDone<T>> {
        let done: Vec<IoDone<T>> = self.rx.try_iter().collect();
        self.busy = self.busy.saturating_sub(done.len());
        done
    }

    /// Операций в работе (запущено, итог ещё не забран).
    #[must_use]
    pub fn busy(&self) -> usize {
        self.busy
    }

    fn write(
        &mut self,
        op: IoOp,
        capture: Arc<Capture>,
        path: PathBuf,
        tag: T,
    ) -> std::io::Result<IoTicket> {
        self.spawn(op, path, tag, move |p| {
            write_atomically(p, |w| match op {
                IoOp::ExportChromeTrace => prof_core::export::write_chrome_trace(&capture, w),
                _ => prof_core::export::save_capture(&capture, w),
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
        work: impl FnOnce(&Path) -> Result<IoOutput, String> + Send + 'static,
    ) -> std::io::Result<IoTicket> {
        self.next += 1;
        let ticket = IoTicket(self.next);
        let (tx, hook) = (self.tx.clone(), Arc::clone(&self.hook));
        // Поток — внутренний для учёта памяти: сохранение истории не
        // пишется в неё же.
        prof_core::mem::spawn_internal(
            std::thread::Builder::new().name("prof-io".into()),
            move || {
                let result = work(&path);
                let _ = tx.send(IoDone {
                    ticket,
                    op,
                    path,
                    tag,
                    result,
                });
                let hook = hook.lock().unwrap_or_else(PoisonError::into_inner).clone();
                if let Some(hook) = hook {
                    hook();
                }
            },
        )?;
        self.busy += 1;
        Ok(ticket)
    }
}

/// Записать файл через временный `<путь>.part` и переименование: при
/// ошибке прежний файл цел, временный удалён.
fn write_atomically(
    path: &Path,
    body: impl FnOnce(&mut std::io::BufWriter<std::fs::File>) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let res = (|| {
        let mut w = std::io::BufWriter::new(std::fs::File::create(&part)?);
        body(&mut w)?;
        w.flush()?;
        w.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        std::fs::rename(&part, path)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    res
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
}
