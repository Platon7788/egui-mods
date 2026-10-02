//! Демо хоста и скриптуемый стенд для профилирования.
//!
//! ```text
//! cargo run -p egui-host --release --all-features --example demo -- [опции]
//!   --scenario <idle|anim|anim-every|data|table|interactive>  (по умолчанию interactive)
//!   --seconds <N>         выйти само через N секунд
//!   --transparent         прозрачное окно со скруглённой подложкой
//!   --tray                трей (TrayMode::OnHide)
//!   --minimize-after <S>  свернуть окно на S-й секунде
//!   --tray-after <S>      спрятать в трей на S-й секунде
//!   --restore-after <S>   восстановить окно на S-й секунде
//! ```
//!
//! Строки на stdout (разбираются машиной): `DEMO ...` при старте и
//! `STATS ...` при выходе.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use egui::{Color32, Stroke};
use egui_host::chrome::{self, ChromeStyle, TitleBar};
use egui_host::{
    ChromeConfig, Frame, Host, HostApp, HostConfig, HostStats, Published, TrayConfig, TrayMode,
    Waker, WindowCtl,
};

/// Предел «кольца» строк таблицы.
const RING: usize = 10_000;
/// Цвет подложки в прозрачном режиме.
const GROUND: Color32 = Color32::from_rgb(24, 26, 32);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scenario {
    Idle,
    Anim,
    AnimEvery,
    Data,
    Table,
    Interactive,
}

impl Scenario {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "idle" => Self::Idle,
            "anim" => Self::Anim,
            "anim-every" => Self::AnimEvery,
            "data" => Self::Data,
            "table" => Self::Table,
            "interactive" => Self::Interactive,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Anim => "anim",
            Self::AnimEvery => "anim-every",
            Self::Data => "data",
            Self::Table => "table",
            Self::Interactive => "interactive",
        }
    }
}

struct Cli {
    scenario: Scenario,
    seconds: Option<f64>,
    transparent: bool,
    tray: bool,
    minimize_after: Option<f64>,
    tray_after: Option<f64>,
    restore_after: Option<f64>,
}

fn usage(msg: &str) -> ! {
    eprintln!("demo: {msg}");
    eprintln!(
        "использование: demo [--scenario idle|anim|anim-every|data|table|interactive] \
         [--seconds N] [--transparent] [--tray] [--minimize-after S] [--tray-after S] \
         [--restore-after S]"
    );
    std::process::exit(2);
}

fn parse_num(v: Option<String>, name: &str) -> f64 {
    v.and_then(|v| v.parse::<f64>().ok())
        .filter(|v| *v >= 0.0 && v.is_finite())
        .unwrap_or_else(|| usage(&format!("{name} ждёт неотрицательное число")))
}

fn parse_cli() -> Cli {
    let mut cli = Cli {
        scenario: Scenario::Interactive,
        seconds: None,
        transparent: false,
        tray: false,
        minimize_after: None,
        tray_after: None,
        restore_after: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--scenario" => {
                let v = args
                    .next()
                    .unwrap_or_else(|| usage("--scenario ждёт имя сценария"));
                cli.scenario = Scenario::parse(&v)
                    .unwrap_or_else(|| usage(&format!("сценарий «{v}» неизвестен")));
            }
            "--seconds" => cli.seconds = Some(parse_num(args.next(), "--seconds")),
            "--minimize-after" => {
                cli.minimize_after = Some(parse_num(args.next(), "--minimize-after"));
            }
            "--tray-after" => cli.tray_after = Some(parse_num(args.next(), "--tray-after")),
            "--restore-after" => {
                cli.restore_after = Some(parse_num(args.next(), "--restore-after"));
            }
            "--transparent" => cli.transparent = true,
            "--tray" => cli.tray = true,
            other => usage(&format!("неизвестный аргумент «{other}»")),
        }
    }
    cli
}

/// Строка таблицы живых данных.
#[derive(Clone)]
struct Row {
    id: u64,
    ts_ms: u64,
    value: f64,
}

/// Действие сценария по времени.
#[derive(Clone, Copy, Debug)]
enum Action {
    Minimize,
    HideToTray,
    Restore,
    Exit,
}

/// Фоновый поток с включателем: выключенный спит в `park` (без опроса).
struct Worker {
    enabled: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Worker {
    /// `period` — желаемый период; `tick` вызывается на каждый тик с номером.
    fn spawn(enabled: bool, period: Duration, mut tick: impl FnMut(u64) + Send + 'static) -> Self {
        let enabled = Arc::new(AtomicBool::new(enabled));
        let stop = Arc::new(AtomicBool::new(false));
        let (e, s) = (enabled.clone(), stop.clone());
        let handle = thread::spawn(move || {
            let start = Instant::now();
            let ticks_now =
                |start: Instant| (start.elapsed().as_nanos() / period.as_nanos().max(1)) as u64;
            let mut n: u64 = 0;
            while !s.load(Ordering::Acquire) {
                if !e.load(Ordering::Acquire) {
                    thread::park();
                    // После паузы отсчёт ведётся от текущего момента.
                    n = ticks_now(start);
                    continue;
                }
                n += 1;
                tick(n);
                let due = start + period * u32::try_from(n).unwrap_or(u32::MAX);
                let now = Instant::now();
                if due > now {
                    thread::sleep(due - now);
                } else {
                    // Отстали: долг не копим, берём текущий номер тика.
                    n = ticks_now(start);
                }
            }
        });
        Self {
            enabled,
            stop,
            handle: Some(handle),
        }
    }

    fn set_enabled(&self, v: bool) {
        self.enabled.store(v, Ordering::Release);
        if v {
            if let Some(h) = &self.handle {
                h.thread().unpark();
            }
        }
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            h.thread().unpark();
            let _ = h.join();
        }
    }
}

/// Суммы по фазам кадров, наблюдённым из UI.
#[derive(Default)]
struct PhaseSums {
    frames: u64,
    last_frames: u64,
    acquire: Duration,
    ui: Duration,
    tess: Duration,
    gpu: Duration,
}

impl PhaseSums {
    /// Фазы в `HostStats` — значения предыдущего кадра; учитываем каждый
    /// кадр один раз, когда счётчик вырос.
    fn observe(&mut self, s: &HostStats) {
        if s.frames > self.last_frames {
            self.last_frames = s.frames;
            self.frames += 1;
            self.acquire += s.acquire;
            self.ui += s.ui;
            self.tess += s.tessellate;
            self.gpu += s.gpu;
        }
    }

    fn avg_us(&self, d: Duration) -> u128 {
        d.as_micros() / u128::from(self.frames.max(1))
    }
}

struct Demo {
    scenario: Scenario,
    transparent: bool,
    // Переключатели (в `interactive` — чекбоксы, в остальных — по сценарию).
    spin: bool,
    spinner: bool,
    anim_every: bool,
    data_on: bool,
    table_on: bool,
    counter: Published<u64>,
    rows: Published<VecDeque<Row>>,
    counter_worker: Worker,
    table_worker: Worker,
    waker: Waker,
    // Сценарий по времени.
    t0: Option<Instant>,
    script: Vec<(Duration, Action)>,
    next: usize,
    // Статистика.
    last_stats: HostStats,
    sums: PhaseSums,
    gpu_line: String,
}

impl Demo {
    /// Ведёт сценарий по времени: с первого кадра (или первого `background`).
    fn tick(&mut self, win: &mut WindowCtl) {
        let t0 = match self.t0 {
            Some(t) => t,
            None => {
                let now = Instant::now();
                self.t0 = Some(now);
                self.arm(Duration::ZERO);
                now
            }
        };
        let el = t0.elapsed();
        let mut fired = false;
        while let Some((at, act)) = self.script.get(self.next).copied() {
            if el < at {
                break;
            }
            self.next += 1;
            fired = true;
            match act {
                Action::Minimize => win.minimize(),
                Action::HideToTray => win.hide_to_tray(),
                Action::Restore => win.restore(),
                Action::Exit => win.exit(),
            }
        }
        if fired {
            self.arm(el);
        }
    }

    /// Просит проснуться к ближайшему несработавшему сроку сценария.
    fn arm(&self, el: Duration) {
        if let Some((at, _)) = self.script.get(self.next) {
            self.waker.wake_after(at.saturating_sub(el));
        }
    }

    fn apply_workers(&self) {
        self.counter_worker.set_enabled(self.data_on);
        self.table_worker.set_enabled(self.table_on);
    }

    fn stats_panel(&self, ui: &mut egui::Ui, s: &HostStats) {
        ui.label(format!(
            "кадров: {}   пробуждений: {}   сообщений: {}   по сроку вхолостую: {}",
            s.frames, s.wakes, s.posted, s.timer_wakes
        ));
        ui.label(format!(
            "пропущено: {}   фоновых запусков: {}   событий окна: {}   присутствие: {:?}",
            s.skipped, s.background_runs, s.events, s.presence
        ));
        ui.label(format!(
            "фазы последнего кадра, мкс: захват {} / UI {} / тесселяция {} / GPU {}",
            s.acquire.as_micros(),
            s.ui.as_micros(),
            s.tessellate.as_micros(),
            s.gpu.as_micros()
        ));
        ui.label(format!("причины кадров: {:?}", s.frames_by_cause));
        ui.label(format!(
            "GPU: {}   частота: {:.1} Гц",
            self.gpu_line,
            1.0 / s.refresh.as_secs_f64().max(1e-6)
        ));
    }

    fn pulse(ui: &mut egui::Ui) {
        let t = ui.input(|i| i.time) as f32;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(64.0, 64.0), egui::Sense::hover());
        let c = rect.center();
        let r = 20.0 + 10.0 * (t * 3.0).sin();
        let a = t * 2.0;
        ui.painter()
            .circle_stroke(c, r, Stroke::new(3.0, Color32::LIGHT_BLUE));
        ui.painter().line_segment(
            [c, c + egui::vec2(a.cos(), a.sin()) * 28.0],
            Stroke::new(2.0, Color32::GOLD),
        );
    }

    fn table(&self, ui: &mut egui::Ui, frame: &Frame) {
        let row_h = ui.text_style_height(&egui::TextStyle::Monospace);
        self.rows.read(frame, |rows| {
            ui.label(format!("строк в кольце: {}", rows.len()));
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show_rows(ui, row_h, rows.len(), |ui, range| {
                    for i in range {
                        let r = &rows[i];
                        ui.monospace(format!("{:>8}  {:>9} мс  {:>10.4}", r.id, r.ts_ms, r.value));
                    }
                });
        });
    }
}

impl HostApp for Demo {
    type Msg = ();

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        self.tick(frame);
        let stats = frame.stats().clone();
        self.sums.observe(&stats);
        self.last_stats = stats.clone();

        let window_rect = ui.max_rect();
        if self.transparent {
            ui.painter().rect_filled(window_rect, 10, GROUND);
        }
        let mut style = ChromeStyle::from_visuals(ui.visuals());
        if self.transparent {
            style.bg = Color32::TRANSPARENT;
        }
        let title = format!("egui-host demo — {}", self.scenario.name());

        egui::Panel::top("title")
            .frame(egui::Frame::NONE)
            .show_separator_line(false)
            .show(ui, |ui| {
                chrome::title_bar(
                    ui,
                    frame,
                    &TitleBar {
                        title: &title,
                        icon: None,
                        style: &style,
                    },
                );
            });

        egui::Panel::bottom("stats")
            .frame(egui::Frame::NONE.inner_margin(8))
            .show(ui, |ui| self.stats_panel(ui, &stats));

        let fill = if self.transparent {
            Color32::TRANSPARENT
        } else {
            ui.visuals().panel_fill
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(fill).inner_margin(8))
            .show(ui, |ui| {
                if self.scenario == Scenario::Interactive {
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut self.spin, "Анимация (request_repaint)");
                        ui.checkbox(&mut self.spinner, "Spinner");
                        ui.checkbox(&mut self.anim_every, "Анимация 10 Гц (animation())");
                        let d = ui.checkbox(&mut self.data_on, "Счётчик 1 кГц").changed();
                        let t = ui.checkbox(&mut self.table_on, "Таблица 200 Гц").changed();
                        if d || t {
                            self.apply_workers();
                        }
                    });
                    if ui.button("В трей").clicked() {
                        frame.hide_to_tray();
                    }
                    ui.separator();
                } else {
                    ui.label(format!("Сценарий: {}", self.scenario.name()));
                }
                if self.spin || self.anim_every {
                    Self::pulse(ui);
                }
                if self.spin {
                    ui.ctx().request_repaint();
                }
                if self.spinner {
                    ui.add(egui::Spinner::new());
                }
                if self.data_on {
                    let v = self.counter.read(frame, |v| *v);
                    ui.label(format!("Счётчик: {v}"));
                }
                if self.table_on {
                    self.table(ui, frame);
                }
                if self.scenario == Scenario::Idle {
                    ui.label("Статичный интерфейс: ничего не анимируется.");
                    ui.label("Простой должен обходиться без кадров.");
                }
            });

        chrome::resize_zones(ui, frame, window_rect, &style);
    }

    fn background(&mut self, _ctx: &egui::Context, win: &mut WindowCtl) {
        self.tick(win);
        self.last_stats = win.stats().clone();
    }

    fn animation(&self) -> Option<Duration> {
        self.anim_every.then_some(Duration::from_millis(100))
    }

    fn on_exit(&mut self) {
        self.counter_worker.shutdown();
        self.table_worker.shutdown();
    }
}

fn main() {
    let main_start = Instant::now();
    let cli = parse_cli();
    let sc = cli.scenario;
    let host = Host::<()>::new().expect("Host::new");

    let mut config = HostConfig::new("egui-host demo")
        .size(egui::vec2(760.0, 520.0))
        .min_size(egui::vec2(420.0, 320.0));
    if cli.transparent {
        config = config
            .transparent(true)
            .clear_color(Color32::TRANSPARENT)
            .chrome(ChromeConfig {
                shadow: false,
                ..ChromeConfig::default()
            });
    }
    if cli.tray || sc == Scenario::Interactive || cli.tray_after.is_some() {
        config = config.tray(TrayConfig::new(TrayMode::OnHide, "egui-host demo"));
    }

    let mut script: Vec<(Duration, Action)> = Vec::new();
    let mut add = |s: Option<f64>, a: Action| {
        if let Some(s) = s {
            script.push((Duration::from_secs_f64(s), a));
        }
    };
    add(cli.minimize_after, Action::Minimize);
    add(cli.tray_after, Action::HideToTray);
    add(cli.restore_after, Action::Restore);
    add(cli.seconds, Action::Exit);
    // Сортировка стабильная: при равных сроках выход остаётся последним.
    script.sort_by_key(|(d, _)| *d);

    let transparent = cli.transparent;
    let result = host.run(config, move |cc| {
        let data_on = sc == Scenario::Data;
        let table_on = sc == Scenario::Table;
        let counter = Published::new(0u64, cc.waker.clone());
        let rows = Published::new(VecDeque::<Row>::new(), cc.waker.clone());

        let c = counter.clone();
        let counter_worker = Worker::spawn(data_on, Duration::from_millis(1), move |n| c.set(n));
        let r = rows.clone();
        let table_worker = Worker::spawn(table_on, Duration::from_millis(5), move |n| {
            let row = Row {
                id: n,
                ts_ms: n * 5,
                value: (n as f64 * 0.01).sin() * 100.0,
            };
            r.update(|v| {
                if v.len() >= RING {
                    v.pop_front();
                }
                v.push_back(row);
            });
        });

        let gpu_line = format!("{}/{:?}/{}", cc.gpu.backend, cc.gpu.tier, cc.gpu.adapter);
        println!(
            "DEMO pid={} scenario={} gpu={} init_ms={}",
            std::process::id(),
            sc.name(),
            gpu_line,
            cc.gpu.init.as_millis()
        );
        Demo {
            scenario: sc,
            transparent,
            spin: sc == Scenario::Anim,
            spinner: sc == Scenario::Anim,
            anim_every: sc == Scenario::AnimEvery,
            data_on,
            table_on,
            counter,
            rows,
            counter_worker,
            table_worker,
            waker: cc.waker.clone(),
            t0: None,
            script,
            next: 0,
            last_stats: HostStats::default(),
            sums: PhaseSums::default(),
            gpu_line,
        }
    });
    let seconds = main_start.elapsed().as_secs_f64();

    match result {
        Ok(app) => {
            let s = &app.last_stats;
            let p = &app.sums;
            println!(
                "STATS frames={} wakes={} posted={} timer_wakes={} skipped={} background_runs={} \
                 events={} causes={:?} acquire_us={} ui_us={} tess_us={} gpu_us={} \
                 avg_acquire_us={} avg_ui_us={} avg_tess_us={} avg_gpu_us={} seconds={:.2}",
                s.frames,
                s.wakes,
                s.posted,
                s.timer_wakes,
                s.skipped,
                s.background_runs,
                s.events,
                s.frames_by_cause,
                s.acquire.as_micros(),
                s.ui.as_micros(),
                s.tessellate.as_micros(),
                s.gpu.as_micros(),
                p.avg_us(p.acquire),
                p.avg_us(p.ui),
                p.avg_us(p.tess),
                p.avg_us(p.gpu),
                seconds
            );
        }
        Err(_) => {
            eprintln!("demo: хост завершился с ошибкой");
            std::process::exit(1);
        }
    }
}
