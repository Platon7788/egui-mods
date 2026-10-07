//! Потоковый producer не держит mutex при UI и паркуется при Pause.
use eframe::egui;
use egui_vtable::{
    CellEditInterrupted, CellEditInterruptionReason, CellKind, ColumnDef, MeterValue, StreamQueue,
    StreamSendError, StreamSource, TableConfig, TableRow, TableState, TableTheme,
    virtual_table_source,
};
use std::{
    cmp::Ordering,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering as AtomicOrdering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const RETAINED: usize = 100_000;
const INGRESS: usize = 8192;
const DRAIN: usize = 8192;
const OFFERED_BATCH: u64 = 2000;
const PERIOD: Duration = Duration::from_millis(50);

struct Row {
    offered_id: u64,
    label: String,
    load: f64,
}
impl TableRow for Row {
    fn cell(&self, col: usize, out: &mut String) {
        use std::fmt::Write;
        out.clear();
        match col {
            0 => {
                let _ = write!(out, "{}", self.offered_id);
            }
            1 => out.push_str(&self.label),
            2 => {
                let _ = write!(out, "{:.1}%", self.load * 100.);
            }
            _ => {}
        }
    }
    fn cell_kind(&self, col: usize) -> CellKind {
        if col == 2 {
            CellKind::Meter {
                value: MeterValue::Fraction(self.load),
                glyph: None,
                colors: None,
            }
        } else {
            CellKind::Text
        }
    }
    fn cell_editable(&self, col: usize) -> bool {
        col == 1
    }
    fn matches(&self, needle: &str) -> bool {
        self.label.contains(needle)
    }
    fn compare(&self, other: &Self, col: usize) -> Ordering {
        match col {
            1 => self.label.cmp(&other.label),
            2 => self.load.total_cmp(&other.load),
            _ => self.offered_id.cmp(&other.offered_id),
        }
    }
    // Stable sequence key даёт StreamSource, Row не клонируется.
}

struct Control {
    paused: bool,
    stop: bool,
}
#[derive(Default)]
struct Stats {
    offered: AtomicU64,
    dropped: AtomicU64,
    failed: AtomicBool,
}
type Signal = Arc<(Mutex<Control>, Condvar)>;

fn producer(queue: StreamQueue<Row>, signal: Signal, stats: Arc<Stats>, ctx: egui::Context) {
    let mut next = 0_u64;
    loop {
        let (mutex, changed) = &*signal;
        let control = mutex.lock().unwrap_or_else(|e| e.into_inner());
        let control = changed
            .wait_while(control, |c| c.paused && !c.stop)
            .unwrap_or_else(|e| e.into_inner());
        if control.stop {
            return;
        }
        drop(control);
        let Some(end) = next.checked_add(OFFERED_BATCH) else {
            stats.failed.store(true, AtomicOrdering::Relaxed);
            ctx.request_repaint();
            return;
        };
        // Ограниченная порция вне mutex; Pause допускает завершение её хвоста.
        for id in next..end {
            let row = Row {
                offered_id: id,
                label: format!("Packet {id}"),
                load: (id % 1000) as f64 / 999.,
            };
            stats.offered.fetch_add(1, AtomicOrdering::Relaxed);
            match queue.send(row) {
                Ok(()) => {}
                Err(StreamSendError::Full(_)) => {
                    stats.dropped.fetch_add(1, AtomicOrdering::Relaxed);
                }
                Err(StreamSendError::Poisoned(_)) => {
                    stats.failed.store(true, AtomicOrdering::Relaxed);
                    ctx.request_repaint();
                    return;
                }
            }
        }
        // Итоговые counters (включая последний Full) опубликованы до wake.
        ctx.request_repaint();
        next = end;
        let control = mutex.lock().unwrap_or_else(|e| e.into_inner());
        let (control, _) = changed
            .wait_timeout_while(control, PERIOD, |c| !c.paused && !c.stop)
            .unwrap_or_else(|e| e.into_inner());
        if control.stop {
            return;
        }
        // При paused следующая итерация паркуется без периодического polling.
    }
}

struct App {
    queue: StreamQueue<Row>,
    source: StreamSource<Row>,
    scratch: Vec<Row>,
    state: TableState,
    signal: Signal,
    stats: Arc<Stats>,
    worker: Option<JoinHandle<()>>,
    paused: bool,
    filter: String,
    recovery: Option<CellEditInterrupted<usize>>,
    error: Option<String>,
}
impl App {
    fn new(ctx: &egui::Context) -> Self {
        let queue = StreamQueue::new(ctx.clone(), INGRESS);
        let signal = Arc::new((
            Mutex::new(Control {
                paused: true,
                stop: false,
            }),
            Condvar::new(),
        ));
        let stats = Arc::new(Stats::default());
        let worker = {
            let queue = queue.clone();
            let signal = signal.clone();
            let stats = stats.clone();
            let ctx = ctx.clone();
            thread::spawn(move || producer(queue, signal, stats, ctx))
        };
        Self {
            queue,
            source: StreamSource::new(RETAINED, DRAIN),
            scratch: Vec::with_capacity(DRAIN),
            state: TableState::new(),
            signal,
            stats,
            worker: Some(worker),
            paused: true,
            filter: String::new(),
            recovery: None,
            error: None,
        }
    }
    fn pause(&mut self) {
        let (control, changed) = &*self.signal;
        control.lock().unwrap_or_else(|e| e.into_inner()).paused = self.paused;
        changed.notify_all();
    }
    fn drain(&mut self) {
        // Admission failure сохраняет scratch; повторный drain не расширяет её.
        if self.scratch.is_empty() {
            if let Err(error) = self.queue.drain_into(DRAIN, &mut self.scratch) {
                self.error = Some(format!("Queue drain refused: {error:?}"));
                return;
            }
        }
        if !self.scratch.is_empty()
            && let Err(error) = self.source.push_batch_from(&mut self.scratch)
        {
            self.error = Some(format!(
                "Source batch refused: {error:?}; items retained for retry"
            ));
            self.paused = true;
            self.pause();
        }
    }
    fn recovery_window(&mut self, ctx: &egui::Context) {
        let mut discard = false;
        if let Some(draft) = self.recovery.as_mut() {
            egui::Window::new("Interrupted edit")
                .default_width(420.)
                .show(ctx, |ui| {
                    let reason = match draft.reason {
                        CellEditInterruptionReason::MissingCell => "The row was evicted.",
                        CellEditInterruptionReason::IdentityChanged => {
                            "The source was replaced or cleared."
                        }
                        CellEditInterruptionReason::SourceChanged => "The original text changed.",
                        CellEditInterruptionReason::PermissionChanged => {
                            "Editing is no longer permitted."
                        }
                        _ => "The edit could not be applied safely.",
                    };
                    ui.label(reason);
                    ui.label(
                        "Your full draft is retained. New editing is paused until you discard it.",
                    );
                    ui.add(
                        egui::TextEdit::multiline(&mut draft.draft)
                            .interactive(false)
                            .desired_rows(6),
                    );
                    ui.horizontal(|ui| {
                        if ui.button("Copy full draft").clicked() {
                            if draft.draft.len() <= egui_vtable::CopyLimits::default().max_bytes {
                                ctx.copy_text(draft.draft.clone());
                            } else {
                                self.error = Some("Draft copy refused: clipboard byte budget exceeded; the full draft remains retained.".into());
                            }
                        }
                        if ui.button("Discard draft").clicked() {
                            discard = true;
                        }
                    });
                });
        }
        if discard {
            self.recovery = None;
        }
    }
}
impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.drain();
        ui.horizontal(|ui| {
            if ui
                .button(if self.paused { "Resume" } else { "Pause" })
                .clicked()
            {
                self.paused = !self.paused;
                self.pause();
            }
            if ui.button("Clear retained").clicked() {
                self.source.clear();
            }
            ui.label("Offered target: 2,000 / 50 ms (40,000 items/s); not measured throughput");
        });
        ui.horizontal(|ui| {
            ui.label(format!("Retained: {} / {RETAINED}", self.source.len()));
            match self.queue.pending() {
                Ok(pending) => {
                    ui.label(format!("Pending: {pending} / {INGRESS}"));
                }
                Err(error) => {
                    self.error = Some(format!("Queue status failed: {error:?}"));
                }
            }
            ui.label(format!(
                "Offered: {}",
                self.stats.offered.load(AtomicOrdering::Relaxed)
            ));
            ui.label(format!(
                "Dropped at ingress: {}",
                self.stats.dropped.load(AtomicOrdering::Relaxed)
            ));
        });
        ui.horizontal(|ui| {
            ui.label("Filter:");
            ui.text_edit_singleline(&mut self.filter);
        });
        self.state.set_filter(&self.filter);
        if self.stats.failed.load(AtomicOrdering::Relaxed) {
            ui.colored_label(
                egui::Color32::RED,
                "Producer stopped after a queue/sequence failure.",
            );
        }
        if let Some(error) = &self.error {
            ui.colored_label(egui::Color32::RED, error);
        }
        let events = virtual_table_source(
            ui,
            egui::Id::new("streaming-table"),
            &self.source,
            0,
            &[
                ColumnDef::new("Offered ID").fixed(110.),
                ColumnDef::new("Label").fixed(260.),
                ColumnDef::new("Load").fixed(160.),
            ],
            &TableConfig {
                corner_radius: 8.,
                text_editable: self.recovery.is_none(),
                auto_scroll_on_append: true,
                ..Default::default()
            },
            &TableTheme::default(),
            &mut self.state,
        );
        if let Some((row, 1, label)) = events.cell_edit_committed
            && let Some(target) = self.source.get_mut(row)
        {
            target.label = label;
        }
        if let Some(rejected) = events.copy_rejected {
            self.error = Some(format!(
                "Copy refused: {:?}; limit {}, requires at least {}",
                rejected.reason, rejected.limit, rejected.required_at_least
            ));
        }
        if events.cell_edit_interrupted.is_some() && self.recovery.is_none() {
            self.recovery = self.state.take_edit_draft();
        }
        self.recovery_window(ui.ctx());
        // Нет request_repaint в idle: ingress и оставшийся drain хвост будят UI.
    }
}
impl Drop for App {
    fn drop(&mut self) {
        let (control, changed) = &*self.signal;
        control.lock().unwrap_or_else(|e| e.into_inner()).stop = true;
        changed.notify_all();
        // wait_timeout прерывается notify; остаётся только текущая порция 2000.
        if let Some(worker) = self.worker.take()
            && worker.join().is_err()
        {
            eprintln!("streaming producer panicked");
        }
    }
}
fn main() -> eframe::Result {
    eframe::run_native(
        "egui-vtable bounded streaming",
        eframe::NativeOptions {
            renderer: eframe::Renderer::Glow,
            viewport: egui::ViewportBuilder::default().with_inner_size([1100., 700.]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    )
}
