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
//!   --maximized           развернуть окно на первом кадре
//!   --menu <N>            открыть N-е меню (с 0) с клавиатуры: F10, →, ↓
//!   --no-panel            без панели статистики (STATS показывает panel=0)
//!   --prof <FILE>         записать профиль prof-core в FILE (только с `--features prof`)
//! ```
//!
//! Строки на stdout (разбираются машиной): `DEMO ...` при старте и
//! `STATS ...` при выходе.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use egui::{Color32, Stroke};
use egui_host::chrome::{self, ChromeStyle, IconButton, TitleBar, TitleLayout};
use egui_host::{
    ChromeConfig, Frame, Host, HostApp, HostConfig, HostStats, Presence, Published, TrayConfig,
    TrayMode, Waker, WindowCtl,
};

/// Действия меню демо.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Tray,
    Quit,
    Spin,
    Spinner,
    Panel,
}

/// Меню строится каждый кадр: отметки показывают текущее состояние демо.
fn demo_menus(spin: bool, spinner: bool, panel: bool) -> Vec<egui_menu::Menu<Act>> {
    use egui::{Key, KeyboardShortcut, Modifiers, RichText};
    use egui_menu::{Badge, Item, Menu};
    let icon =
        |icon: egui_icons::Icon| RichText::new(icon.codepoint).family(egui_icons::Icon::family());
    vec![
        Menu::new("Файл")
            .item(
                Item::new("В трей", Act::Tray)
                    .icon(icon(egui_icons::icons::ICON_VISIBILITY_OFF))
                    .hint("Окно скроется, вернуть его можно из трея")
                    .shortcut(KeyboardShortcut::new(Modifiers::CTRL, Key::T)),
            )
            .separator()
            .item(
                Item::new("Выход", Act::Quit)
                    .shortcut(KeyboardShortcut::new(Modifiers::CTRL, Key::Q)),
            ),
        Menu::new("Вид")
            .item(Item::new("Анимация", Act::Spin).checked(spin))
            .item(
                Item::new("Панель статистики", Act::Panel)
                    .checked(panel)
                    .shortcut(KeyboardShortcut::new(Modifiers::CTRL, Key::Comma)),
            )
            .separator()
            .item(Item::new("Обычный режим", Act::Panel).radio(true))
            .item(Item::new("Сообщения", Act::Panel).badge(3u32))
            .item(Item::new("Ошибки", Act::Panel).badge(Badge::count(120).critical()))
            .item(Item::new("Недоступно", Act::Panel).enabled(false))
            .submenu(
                Menu::new("Индикаторы").item(Item::new("Spinner", Act::Spinner).checked(spinner)),
            ),
        Menu::new("Справка").item(Item::new("О программе", Act::Quit).enabled(false)),
    ]
}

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
    no_panel: bool,
    maximized: bool,
    /// Номер меню, которое демо откроет само (`--menu`).
    menu: Option<usize>,
    /// Файл записи профиля (`--prof`).
    prof: Option<String>,
    /// Снимок окна в PPM (`--shot`): `Context::request_screenshot` на 60-м
    /// кадре, затем выход.
    shot: Option<String>,
    /// `--shot-hidden`: снимок делается уже свёрнутым окном (кадр скрытого
    /// окна, захват без поверхности).
    shot_hidden: bool,
    /// Системные шрифты и строка-проверка (`--fonts`, фича `system-fonts`).
    fonts: bool,
}

fn usage(msg: &str) -> ! {
    eprintln!("demo: {msg}");
    eprintln!(
        "использование: demo [--scenario idle|anim|anim-every|data|table|interactive] \
         [--seconds N] [--transparent] [--tray] [--minimize-after S] [--tray-after S] \
         [--restore-after S] [--no-panel] [--maximized] [--menu N] [--prof FILE] [--shot FILE.ppm] [--shot-hidden FILE.ppm] [--fonts]"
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
        no_panel: false,
        maximized: false,
        menu: None,
        prof: None,
        shot: None,
        shot_hidden: false,
        fonts: false,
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
            "--no-panel" => cli.no_panel = true,
            "--maximized" => cli.maximized = true,
            "--menu" => cli.menu = Some(parse_num(args.next(), "--menu") as usize),
            "--fonts" => {
                if cfg!(feature = "system-fonts") {
                    cli.fonts = true;
                } else {
                    usage("--fonts требует сборку с `--features system-fonts`");
                }
            }
            "--shot-hidden" => {
                cli.shot = Some(
                    args.next()
                        .unwrap_or_else(|| usage("--shot-hidden ждёт путь к файлу")),
                );
                cli.shot_hidden = true;
            }
            "--shot" => {
                cli.shot = Some(
                    args.next()
                        .unwrap_or_else(|| usage("--shot ждёт путь к файлу")),
                );
            }
            "--prof" => {
                let v = args
                    .next()
                    .unwrap_or_else(|| usage("--prof ждёт путь к файлу"));
                if cfg!(feature = "prof") {
                    cli.prof = Some(v);
                } else {
                    usage("--prof требует сборку с `--features prof`");
                }
            }
            other => usage(&format!("неизвестный аргумент «{other}»")),
        }
    }
    cli
}

/// Снимок окна в PPM (`--shot`, `--shot-hidden`), затем выход.
fn save_shot(ctx: &egui::Context, path: &str, image: &egui::ColorImage) {
    use std::io::Write;
    let [w, h] = image.resolution();
    let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
    ppm.extend(image.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b()]));
    match std::fs::File::create(path).and_then(|mut f| f.write_all(&ppm)) {
        Ok(()) => println!("DEMO shot={path} size={w}x{h}"),
        Err(e) => eprintln!("demo: снимок {path}: {e}"),
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    ctx.request_repaint();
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

impl Action {
    fn name(self) -> &'static str {
        match self {
            Self::Minimize => "minimize",
            Self::HideToTray => "tray",
            Self::Restore => "restore",
            Self::Exit => "exit",
        }
    }
}

/// Фоновый поток с включателем: выключенный спит в `park` (без опроса).
struct Worker {
    enabled: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    /// Сколько раз поток опубликовал значение.
    published: Arc<AtomicU64>,
    /// Время во включённом состоянии, нс (итог готов после `shutdown`).
    active_ns: Arc<AtomicU64>,
    handle: Option<JoinHandle<()>>,
}

impl Worker {
    /// `period` — желаемый период; `tick` вызывается на каждый тик с номером.
    fn spawn(enabled: bool, period: Duration, mut tick: impl FnMut(u64) + Send + 'static) -> Self {
        let enabled = Arc::new(AtomicBool::new(enabled));
        let stop = Arc::new(AtomicBool::new(false));
        let published = Arc::new(AtomicU64::new(0));
        let active_ns = Arc::new(AtomicU64::new(0));
        let (e, s, pubs, act) = (
            enabled.clone(),
            stop.clone(),
            published.clone(),
            active_ns.clone(),
        );
        let handle = thread::spawn(move || {
            let start = Instant::now();
            let mut active_since: Option<Instant> = None;
            let close_active = |since: &mut Option<Instant>| {
                if let Some(a) = since.take() {
                    act.fetch_add(a.elapsed().as_nanos() as u64, Ordering::Relaxed);
                }
            };
            let ticks_now =
                |start: Instant| (start.elapsed().as_nanos() / period.as_nanos().max(1)) as u64;
            let mut n: u64 = 0;
            while !s.load(Ordering::Acquire) {
                if !e.load(Ordering::Acquire) {
                    close_active(&mut active_since);
                    thread::park();
                    // После паузы отсчёт ведётся от текущего момента.
                    n = ticks_now(start);
                    continue;
                }
                active_since.get_or_insert_with(Instant::now);
                n += 1;
                tick(n);
                pubs.fetch_add(1, Ordering::Relaxed);
                let due = start + period * u32::try_from(n).unwrap_or(u32::MAX);
                let now = Instant::now();
                if due > now {
                    thread::sleep(due - now);
                } else {
                    // Отстали: долг не копим, берём текущий номер тика.
                    n = ticks_now(start);
                }
            }
            close_active(&mut active_since);
        });
        Self {
            enabled,
            stop,
            published,
            active_ns,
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

    /// (публикаций, герц за время во включённом состоянии).
    fn rate(&self) -> (u64, f64) {
        let n = self.published.load(Ordering::Relaxed);
        let secs = self.active_ns.load(Ordering::Relaxed) as f64 / 1e9;
        (n, if secs > 0.0 { n as f64 / secs } else { 0.0 })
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
    /// Проходы, дошедшие до GPU (у неизменных кадров нет фаз захвата,
    /// тесселяции и GPU).
    drawn: u64,
    last_frames: u64,
    acquire: Duration,
    ui: Duration,
    tess: Duration,
    gpu: Duration,
    max_acquire: Duration,
    max_ui: Duration,
    max_tess: Duration,
    max_gpu: Duration,
}

impl PhaseSums {
    /// Фазы в `HostStats` — значения предыдущего кадра; учитываем каждый
    /// кадр один раз, когда счётчик вырос.
    ///
    /// Первый кадр (атлас шрифтов) и первый после пересоздания устройства
    /// (`HostStats::phases_outlier`) в среднее и максимум не входят; фазы
    /// первого лежат в `HostStats::first_frame`.
    fn observe(&mut self, s: &HostStats) {
        if s.frames > self.last_frames {
            self.last_frames = s.frames;
            if s.phases_outlier {
                return;
            }
            self.frames += 1;
            self.ui += s.ui;
            self.max_ui = self.max_ui.max(s.ui);
            if s.drawn {
                self.drawn += 1;
                self.acquire += s.acquire;
                self.tess += s.tessellate;
                self.gpu += s.gpu;
                self.max_acquire = self.max_acquire.max(s.acquire);
                self.max_tess = self.max_tess.max(s.tessellate);
                self.max_gpu = self.max_gpu.max(s.gpu);
            }
        }
    }

    /// Среднее по проходам (для UI) или по нарисованным (для остальных фаз).
    fn avg_us(&self, d: Duration, per_drawn: bool) -> u128 {
        let n = if per_drawn { self.drawn } else { self.frames };
        d.as_micros() / u128::from(n.max(1))
    }
}

struct Demo {
    maximized: bool,
    menu: Option<usize>,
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
    panel: bool,
    // Доказательства скрытых состояний.
    ui_calls: u64,
    last_el: Duration,
    exit_el: Option<Duration>,
    /// Начало скрытия и число кадров на момент, когда скрытие впервые увидели.
    hidden_since: Option<(Instant, Option<u64>)>,
    hidden: Duration,
    frames_while_hidden: u64,
    shot: Option<String>,
    shot_hidden: bool,
    fonts: bool,
}

impl std::fmt::Debug for Demo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Demo")
            .field("scenario", &self.scenario.name())
            .finish_non_exhaustive()
    }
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
        self.last_el = el;
        self.track_hidden(win);
        let mut fired = false;
        while let Some((at, act)) = self.script.get(self.next).copied() {
            if el < at {
                break;
            }
            self.next += 1;
            fired = true;
            println!(
                "ACTION t_ms={} act={} presence={:?}",
                el.as_millis(),
                act.name(),
                win.presence()
            );
            if matches!(act, Action::Exit) {
                self.exit_el = Some(el);
            }
            match act {
                Action::Minimize | Action::HideToTray => {
                    if self.hidden_since.is_none() {
                        self.hidden_since = Some((Instant::now(), None));
                    }
                    if matches!(act, Action::Minimize) {
                        win.minimize();
                    } else {
                        win.hide_to_tray();
                    }
                }
                Action::Restore => win.restore(),
                Action::Exit => win.exit(),
            }
        }
        if fired {
            self.arm(el);
        }
    }

    /// Учёт скрытого состояния: время и кадры, нарисованные пока окно скрыто.
    fn track_hidden(&mut self, win: &WindowCtl) {
        let hidden = win.presence() == Presence::Hidden;
        let frames = win.stats().frames;
        match (hidden, self.hidden_since.as_mut()) {
            (true, None) => self.hidden_since = Some((Instant::now(), Some(frames))),
            (true, Some((_, f0 @ None))) => *f0 = Some(frames),
            (false, Some(&mut (since, Some(f0)))) => {
                self.hidden += since.elapsed();
                self.frames_while_hidden += frames.saturating_sub(f0);
                self.hidden_since = None;
            }
            _ => {}
        }
    }

    /// Просит проснуться к ближайшему несработавшему сроку сценария.
    fn arm(&self, el: Duration) {
        if let Some((at, _)) = self.script.get(self.next) {
            self.waker.wake_after(at.saturating_sub(el));
        }
    }

    /// `--menu N`: те же нажатия, что сделал бы пользователь, по одному раз в
    /// несколько кадров.
    fn press_menu_keys(&self, ctx: &egui::Context) {
        let Some(menu) = self.menu else { return };
        let Some(step) = self.ui_calls.checked_sub(10).filter(|n| n % 4 == 0) else {
            return;
        };
        let key = match (step / 4) as usize {
            0 => egui::Key::F10,
            n if n <= menu => egui::Key::ArrowRight,
            n if n == menu + 1 => egui::Key::ArrowDown,
            n if n <= menu + 4 => {
                // Направление фокуса egui читает до `ui`: событие отсюда опоздало бы.
                ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::Down));
                return;
            }
            _ => return,
        };
        ctx.input_mut(|i| {
            i.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
        });
    }

    fn apply_workers(&self) {
        self.counter_worker.set_enabled(self.data_on);
        self.table_worker.set_enabled(self.table_on);
    }

    fn stats_panel(&self, ui: &mut egui::Ui, s: &HostStats) {
        ui.label(format!(
            "кадров: {} (показано {}, неизменных {})   пробуждений: {}   сообщений: {}   по сроку вхолостую: {}",
            s.frames, s.presents, s.unchanged, s.wakes, s.posted, s.timer_wakes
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
        // Замок держим только на короткие снимки, не на время раскладки.
        let len = self.rows.read(frame, |rows| rows.len());
        ui.label(format!("строк в кольце: {len}"));
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show_rows(ui, row_h, len, |ui, range| {
                let visible: Vec<Row> = self.rows.peek(|rows| {
                    rows.iter()
                        .skip(range.start)
                        .take(range.len())
                        .cloned()
                        .collect()
                });
                for r in visible {
                    ui.monospace(format!("{:>8}  {:>9} мс  {:>10.4}", r.id, r.ts_ms, r.value));
                }
            });
    }
}

impl HostApp for Demo {
    type Msg = ();

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        self.ui_calls += 1;
        self.tick(frame);
        self.press_menu_keys(ui.ctx());
        if self.maximized && self.ui_calls == 1 {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        if self.shot.is_some() {
            // Снимок ждёт заданного кадра, а не события.
            ui.ctx().request_repaint();
        }
        // Обычный снимок — на 60-м кадре; снимок скрытого окна — свернуть на
        // первом и попросить из другого потока.
        let shot_frame = if self.shot_hidden { 1 } else { 60 };
        if self.ui_calls == shot_frame
            && let Some(path) = self.shot.take()
        {
            let ctx = ui.ctx().clone();
            if self.shot_hidden {
                frame.minimize();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(500));
                    let done = ctx.clone();
                    ctx.request_screenshot(move |image| save_shot(&done, &path, &image));
                });
            } else {
                let done = ctx.clone();
                ctx.request_screenshot(move |image| save_shot(&done, &path, &image));
            }
        }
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
                let mut chosen = None;
                let mut icon_act = None;
                let menus = &demo_menus(self.spin, self.spinner, self.panel);
                let panel_on = self.panel;
                chrome::title_bar_with(
                    ui,
                    frame,
                    &TitleBar::new(&title, &style),
                    TitleLayout::default(),
                    |slots| {
                        slots.menu(|ui| {
                            let menu_style = egui_menu::MenuStyle {
                                fg: style.fg.gamma_multiply(0.8),
                                fg_hover: style.hover,
                                ..egui_menu::MenuStyle::from_visuals(ui.visuals())
                            };
                            chosen = egui_menu::MenuBar::new("demo")
                                .style(menu_style)
                                .alt_activation(true)
                                .show(ui, menus)
                                .action;
                        });
                        // Справа налево: первый — крайний правый.
                        slots.trailing(|ui| {
                            let font = egui::FontId::new(16.0, egui_icons::Icon::family());
                            let settings = egui_icons::icons::ICON_SETTINGS.codepoint;
                            let label = if panel_on {
                                "Скрыть панель статистики"
                            } else {
                                "Показать панель статистики"
                            };
                            if IconButton::new(settings, label)
                                .font(font.clone())
                                .show(ui, &style)
                                .clicked()
                            {
                                icon_act = Some(Act::Panel);
                            }
                            let tray = egui_icons::icons::ICON_VISIBILITY_OFF.codepoint;
                            if IconButton::new(tray, "В трей")
                                .font(font)
                                .show(ui, &style)
                                .clicked()
                            {
                                icon_act = Some(Act::Tray);
                            }
                        });
                    },
                );
                let chosen = chosen.or(icon_act);
                match chosen {
                    Some(Act::Tray) => frame.hide_to_tray(),
                    Some(Act::Quit) => frame.close(),
                    Some(Act::Spin) => self.spin = !self.spin,
                    Some(Act::Spinner) => self.spinner = !self.spinner,
                    Some(Act::Panel) => self.panel = !self.panel,
                    None => {}
                }
            });

        if self.panel {
            egui::Panel::bottom("stats")
                .frame(egui::Frame::NONE.inner_margin(8))
                .show(ui, |ui| self.stats_panel(ui, &stats));
        }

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
                if self.fonts {
                    // Оракул системных шрифтов: формы CJK (Common), рамки,
                    // Kana/Han, emoji Unicode 9+.
                    const PROBE: &str = "︻┻┳══━一 Pl∀tonシ 日本語 한국어 😀🦀🫠🚀🧠🪐";
                    ui.label(egui::RichText::new(PROBE).monospace().size(18.0));
                    ui.label(egui::RichText::new(PROBE).size(18.0));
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

/// Аллокатор с учётом памяти prof-core: счётчики аллокаций по кадрам в записи.
/// Пока профайлер не установлен и не включён, стоит одной загрузки флага.
#[cfg(feature = "prof")]
#[global_allocator]
static ALLOC: prof_alloc::ProfAlloc<std::alloc::System> =
    prof_alloc::ProfAlloc::new(std::alloc::System, prof_alloc::Config::DEFAULT);

/// Сторож профайлера: `Drop` вызывает `shutdown`, поэтому футер файла пишется и
/// при панике после старта записи.
#[cfg(feature = "prof")]
struct ProfGuard(prof_core::Profiler);

#[cfg(feature = "prof")]
impl Drop for ProfGuard {
    fn drop(&mut self) {
        self.0.shutdown();
    }
}

/// Профайлер, пишущий в `path` (`--prof`).
#[cfg(feature = "prof")]
fn start_profiler(path: &str) -> ProfGuard {
    let profiler = prof_core::Profiler::builder()
        .app_info("egui-host demo")
        .background_collector()
        .enabled(true)
        .build();
    let profiler =
        prof_core::install(profiler).unwrap_or_else(|_| usage("профайлер уже установлен"));
    if let Err(e) = profiler.record_to_file(path) {
        usage(&format!("не удалось создать {path}: {e}"));
    }
    ProfGuard(profiler)
}

fn main() {
    let main_start = Instant::now();
    let cli = parse_cli();
    #[cfg(feature = "prof")]
    let profiler = cli.prof.as_deref().map(start_profiler);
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
    validate_script(&cli);

    let transparent = cli.transparent;
    let panel = !cli.no_panel;
    let shot = cli.shot.clone();
    let shot_hidden = cli.shot_hidden;
    let fonts = cli.fonts;
    let (maximized, menu) = (cli.maximized, cli.menu);
    let result = host.run(config, move |cc| {
        #[cfg(feature = "system-fonts")]
        if fonts {
            egui_host::fonts::install(cc.egui_ctx);
        }
        egui_icons::install(cc.egui_ctx);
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
            "DEMO pid={} scenario={} backend={} tier={:?} adapter={} init_ms={}",
            std::process::id(),
            sc.name(),
            cc.gpu.backend,
            cc.gpu.tier,
            underscored(&cc.gpu.adapter),
            cc.gpu.init.as_millis()
        );
        Demo {
            maximized,
            menu,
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
            panel,
            ui_calls: 0,
            last_el: Duration::ZERO,
            exit_el: None,
            hidden_since: None,
            hidden: Duration::ZERO,
            frames_while_hidden: 0,
            shot: shot.clone(),
            shot_hidden,
            fonts,
        }
    });
    let total_s = main_start.elapsed().as_secs_f64();

    match result {
        Ok(app) => print_stats(&app, total_s),
        Err(e) => {
            println!("STATS status=error error={}", underscored(&e.to_string()));
            // `exit` не запускает деструкторы: закрываем файл явно.
            #[cfg(feature = "prof")]
            drop(profiler);
            std::process::exit(1);
        }
    }
    // Футер файла пишет `Drop` сторожа (в конце `main` и при панике).
    #[cfg(feature = "prof")]
    drop(profiler);
}

/// Пробелы в значениях ключ=значение заменяются на `_`.
fn underscored(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join("_")
}

/// Предупреждения о бессмысленном порядке сценария (в stderr).
fn validate_script(cli: &Cli) {
    let first_hide = match (cli.minimize_after, cli.tray_after) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    if let Some(r) = cli.restore_after {
        match first_hide {
            None => eprintln!("demo: предупреждение: --restore-after без сворачивания"),
            Some(h) if r < h => {
                eprintln!("demo: предупреждение: restore ({r} с) раньше сворачивания ({h} с)");
            }
            _ => {}
        }
    }
    if let Some(end) = cli.seconds {
        for (name, t) in [
            ("minimize-after", cli.minimize_after),
            ("tray-after", cli.tray_after),
            ("restore-after", cli.restore_after),
        ] {
            if t.is_some_and(|t| t > end) {
                eprintln!("demo: предупреждение: --{name} позже --seconds, не сработает");
            }
        }
    } else if cli.minimize_after.is_some() || cli.tray_after.is_some() {
        if cli.restore_after.is_none() {
            eprintln!("demo: предупреждение: окно скрыто без --restore-after и --seconds");
        }
    }
}

fn print_stats(app: &Demo, total_s: f64) {
    let s = &app.last_stats;
    let p = &app.sums;
    let c = &s.frames_by_cause;
    let (data_pub, data_hz) = app.counter_worker.rate();
    let (table_pub, table_hz) = app.table_worker.rate();
    let hidden = app.hidden
        + app
            .hidden_since
            .map_or(Duration::ZERO, |(since, _)| since.elapsed());
    let run_s = app.exit_el.unwrap_or(app.last_el).as_secs_f64();
    println!(
        "STATS status=ok scenario={} pid={} panel={} presence={:?} refresh_us={} \
         frames={} presents={} unchanged={} frames_seen={} wakes={} posted={} timer_wakes={} skipped={} \
         background_runs={} events={} \
         cause_input={} cause_wake={} cause_egui_repaint={} cause_animation={} \
         cause_os_redraw={} cause_resize={} cause_focus={} cause_show={} cause_retry={} \
         cause_other={} \
         acquire_us={} ui_us={} tess_us={} gpu_us={} \
         avg_acquire_us={} avg_ui_us={} avg_tess_us={} avg_gpu_us={} \
         max_acquire_us={} max_ui_us={} max_tess_us={} max_gpu_us={} \
         first_ui_us={} first_tess_us={} first_gpu_us={} \
         data_pub={} data_hz={:.1} table_pub={} table_hz={:.1} \
         hidden_ms={} frames_while_hidden={} run_s={:.2} total_s={:.2}",
        app.scenario.name(),
        std::process::id(),
        u8::from(app.panel),
        s.presence,
        s.refresh.as_micros(),
        s.frames,
        s.presents,
        s.unchanged,
        app.ui_calls,
        s.wakes,
        s.posted,
        s.timer_wakes,
        s.skipped,
        s.background_runs,
        s.events,
        c.input,
        c.wake,
        c.egui_repaint,
        c.animation,
        c.os_redraw,
        c.resize,
        c.focus,
        c.show,
        c.retry,
        c.other,
        s.acquire.as_micros(),
        s.ui.as_micros(),
        s.tessellate.as_micros(),
        s.gpu.as_micros(),
        p.avg_us(p.acquire, true),
        p.avg_us(p.ui, false),
        p.avg_us(p.tess, true),
        p.avg_us(p.gpu, true),
        p.max_acquire.as_micros(),
        p.max_ui.as_micros(),
        p.max_tess.as_micros(),
        p.max_gpu.as_micros(),
        s.first_frame.ui.as_micros(),
        s.first_frame.tessellate.as_micros(),
        s.first_frame.gpu.as_micros(),
        data_pub,
        data_hz,
        table_pub,
        table_hz,
        hidden.as_millis(),
        app.frames_while_hidden,
        run_s,
        total_s
    );
}
