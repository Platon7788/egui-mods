//! `prof-viewer` — внешний вьюер профайлера.
//!
//! - **Живые сессии**: лобби `prof-shm` (`--lobby`, `PROF_SHM_LOBBY` или
//!   `prof.lobby`); приложение с `prof_shm::ShmProducer` появляется
//!   вкладкой само, с историей до подключения. Точка вкладки: зелёная —
//!   поток идёт, серая — приложение вышло, красная — процесс умер.
//!   История завершившейся сессии остаётся для анализа и сохранения.
//! - **Файлы** `.prof`: «Открыть…» или аргументы командной строки;
//!   загрузка — в фоне.
//! - В каждой вкладке — панель `egui-prof` (таймлайн, флейм-граф,
//!   статистика, дерево, сообщения, выводы, «найти зону», сравнение,
//!   блокировки, память). Управление записью колсайта из меню зоны уходит
//!   в приложение по shm. Учёт памяти приложения (`prof-alloc`) приходит
//!   теми же блоками, стеки и модули — определениями `DEFS`.
//!
//! Вид новых вкладок — `PROF_VIEWER_VIEW` (`timeline`, `flame`, `stats`,
//! `tree`, `messages`, `insights`, `find`, `compare`, `locks`, `memory`);
//! раздел вида «Память» — `PROF_VIEWER_MEMORY_TAB` (`callsites`, `leaks`,
//! `stacks`, `allocations`, `frames`, `sizes`, `pools`).
//!
//! Всё по событиям: кадр рисуется, когда появилась сессия, опубликован
//! снимок, закончилась фоновая загрузка или пришёл ввод; в простое — ни
//! одного кадра.
//!
//! Проверка без человека: `PROF_VIEWER_SCREENSHOT=out.png` (и
//! `PROF_VIEWER_SCREENSHOT_AFTER_MS`, по умолчанию 3000) — снимок своего
//! окна средствами egui в PNG и выход.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use eframe::egui;
use egui::{Id, RichText};
use egui_prof::{MemoryTab, ProfConfig, ProfEvents, ProfState, ProfTheme, ProfView, prof_view};
use egui_tabs::{TabControl, TabControlConfig, TabItem, TabStatus};
use egui_theme_kit::ThemePack;
use prof_core::Capture;

/// Кадр по событию «опубликован снимок» — не чаще 30 раз в секунду.
const LIVE_REPAINT: Duration = Duration::from_millis(33);

/// Откуда вкладка берёт историю.
enum Source {
    #[cfg(windows)]
    Session(Arc<prof_shm::Session>),
    File(Arc<Capture>),
}

/// Вкладка: источник и состояние панели.
struct Tab {
    title: String,
    tooltip: String,
    source: Source,
    state: ProfState,
    config: ProfConfig,
    /// Вкладка на экране: только её публикации заказывают кадр — фоновые
    /// сессии принимают данные без перерисовок.
    shown: Arc<AtomicBool>,
}

impl TabItem for Tab {
    fn title(&self) -> &str {
        &self.title
    }

    fn status(&self) -> TabStatus {
        match &self.source {
            #[cfg(windows)]
            Source::Session(s) => match s.status() {
                prof_shm::SessionStatus::Streaming => TabStatus::Active,
                prof_shm::SessionStatus::Exited => TabStatus::Inactive,
                prof_shm::SessionStatus::Crashed => TabStatus::Error,
            },
            Source::File(_) => TabStatus::Inactive,
        }
    }

    fn tooltip(&self) -> Option<&str> {
        Some(&self.tooltip)
    }
}

/// Вид новых вкладок по имени (`PROF_VIEWER_VIEW`).
fn view_by_name(name: &str) -> Option<ProfView> {
    Some(match name.trim().to_ascii_lowercase().as_str() {
        "timeline" => ProfView::Timeline,
        "flame" => ProfView::Flame,
        "stats" => ProfView::Stats,
        "tree" => ProfView::CallTree,
        "messages" => ProfView::Messages,
        "insights" => ProfView::Insights,
        "find" => ProfView::FindZone,
        "compare" => ProfView::Compare,
        "locks" => ProfView::Locks,
        "memory" => ProfView::Memory,
        _ => return None,
    })
}

/// Раздел вида «Память» по имени (`PROF_VIEWER_MEMORY_TAB`).
fn memory_tab_by_name(name: &str) -> Option<MemoryTab> {
    Some(match name.trim().to_ascii_lowercase().as_str() {
        "callsites" | "zones" => MemoryTab::Callsites,
        "leaks" => MemoryTab::Leaks,
        "stacks" => MemoryTab::Stacks,
        "allocations" | "allocs" => MemoryTab::Allocations,
        "frames" => MemoryTab::Frames,
        "sizes" => MemoryTab::Sizes,
        "pools" => MemoryTab::Pools,
        _ => return None,
    })
}

/// Состояние панели новой вкладки: вид — из `PROF_VIEWER_VIEW`, раздел
/// «Памяти» — из `PROF_VIEWER_MEMORY_TAB`.
fn new_state() -> ProfState {
    let mut state = ProfState::new();
    if let Some(view) = std::env::var("PROF_VIEWER_VIEW")
        .ok()
        .and_then(|v| view_by_name(&v))
    {
        state.set_view(view);
    }
    if let Some(tab) = std::env::var("PROF_VIEWER_MEMORY_TAB")
        .ok()
        .and_then(|v| memory_tab_by_name(&v))
    {
        state.set_memory_tab(tab);
    }
    state
}

impl Tab {
    /// Вкладка файла (на экране: открытая вкладка становится активной).
    fn file(title: String, tooltip: String, capture: Arc<Capture>) -> Self {
        Self {
            title,
            tooltip,
            source: Source::File(capture),
            state: new_state(),
            config: ProfConfig {
                live: false,
                ..ProfConfig::default()
            },
            shown: Arc::new(AtomicBool::new(true)),
        }
    }
}

/// Обработчик публикации снимков сессии: кадр (не чаще [`LIVE_REPAINT`])
/// — только пока вкладка на экране; фоновая сессия принимает данные без
/// перерисовок.
#[cfg_attr(not(windows), allow(dead_code))]
fn publish_repaint(ctx: egui::Context, shown: Arc<AtomicBool>) -> impl Fn() + Send + Sync {
    move || {
        if shown.load(Ordering::Relaxed) {
            ctx.request_repaint_after(LIVE_REPAINT);
        }
    }
}

/// Отметить, какая вкладка на экране (её публикации заказывают кадры).
fn mark_shown(tabs: &mut TabControl<Tab>) {
    let active = tabs.active();
    for (id, tab) in tabs.iter_mut() {
        tab.shown.store(Some(id) == active, Ordering::Relaxed);
    }
}

/// Итог фоновой операции.
enum Done {
    Loaded(PathBuf, Result<Box<Capture>, String>, Purpose),
    Saved(PathBuf, Result<(), String>),
}

/// Зачем загружали файл.
#[derive(Copy, Clone, PartialEq, Eq)]
enum Purpose {
    /// Новая вкладка.
    Open,
    /// База сравнения для вкладки.
    Baseline(egui_tabs::TabId),
}

struct Viewer {
    #[cfg(windows)]
    server: Option<prof_shm::ShmServer>,
    lobby: String,
    lobby_error: Option<String>,
    tabs: TabControl<Tab>,
    #[cfg(windows)]
    known: std::collections::HashSet<u32>,
    pack: &'static ThemePack,
    theme: ProfTheme,
    done_tx: Sender<Done>,
    done_rx: Receiver<Done>,
    busy: usize,
    status: String,
    /// Проверочный снимок окна: путь и момент (`ctx` time).
    screenshot: Option<(PathBuf, f64)>,
    screenshot_requested: bool,
}

impl Viewer {
    fn new(ctx: &egui::Context, lobby: String, files: Vec<PathBuf>) -> Self {
        install_fonts(ctx);
        let pack = egui_theme_kit::default_pack();
        pack.apply(ctx);
        let (done_tx, done_rx) = channel();
        let mut tabs = TabControl::with_config("prof-viewer-tabs", TabControlConfig::default());
        tabs.theme = egui_theme_kit::widgets::tab_theme(&pack.palette);
        let mut v = Self {
            #[cfg(windows)]
            server: None,
            lobby,
            lobby_error: None,
            tabs,
            #[cfg(windows)]
            known: std::collections::HashSet::new(),
            pack,
            theme: egui_theme_kit::widgets::prof_theme(&pack.palette),
            done_tx,
            done_rx,
            busy: 0,
            status: String::new(),
            screenshot: std::env::var_os("PROF_VIEWER_SCREENSHOT").map(|p| {
                let after = std::env::var("PROF_VIEWER_SCREENSHOT_AFTER_MS")
                    .ok()
                    .and_then(|v| v.parse::<f64>().ok())
                    .unwrap_or(3000.0);
                (PathBuf::from(p), after / 1000.0)
            }),
            screenshot_requested: false,
        };
        v.start_server(ctx);
        for f in files {
            v.load(ctx, f, Purpose::Open);
        }
        v
    }

    #[cfg(windows)]
    fn start_server(&mut self, ctx: &egui::Context) {
        match prof_shm::ShmServer::start(&self.lobby) {
            Ok(server) => {
                // Новая сессия / смена состояния — кадр.
                let ctx = ctx.clone();
                server.set_on_change(Some(Arc::new(move || ctx.request_repaint())));
                self.server = Some(server);
            }
            Err(e) => self.lobby_error = Some(e.to_string()),
        }
    }

    #[cfg(not(windows))]
    fn start_server(&mut self, _ctx: &egui::Context) {
        self.lobby_error = Some("живые сессии — только Windows (xshm)".into());
    }

    fn set_pack(&mut self, ctx: &egui::Context, pack: &'static ThemePack) {
        self.pack = pack;
        pack.apply(ctx);
        self.tabs.theme = egui_theme_kit::widgets::tab_theme(&pack.palette);
        self.theme = egui_theme_kit::widgets::prof_theme(&pack.palette);
    }

    /// Новые сессии лобби — вкладками (подписка на публикацию снимков).
    #[cfg(windows)]
    fn sync_sessions(&mut self, ctx: &egui::Context) {
        let Some(server) = &self.server else { return };
        let mut fresh = Vec::new();
        for s in server.sessions() {
            if self.known.insert(s.id()) {
                fresh.push(s);
            }
        }
        for s in fresh {
            // Новая вкладка становится активной ниже.
            let shown = Arc::new(AtomicBool::new(true));
            s.live().set_on_change(Some(Arc::new(publish_repaint(
                ctx.clone(),
                Arc::clone(&shown),
            ))));
            let config = ProfConfig {
                live: true,
                poll_repaint: false,
                ..ProfConfig::default()
            };
            let title = format!("{} · {}", s.name(), s.pid());
            let tooltip = format!("{}\nPID {} · лобби {}", s.name(), s.pid(), self.lobby);
            let id = self.tabs.add(Tab {
                title,
                tooltip,
                source: Source::Session(s),
                state: new_state(),
                config,
                shown,
            });
            self.tabs.set_active(id);
        }
    }

    /// Загрузить файл в фоне.
    fn load(&mut self, ctx: &egui::Context, path: PathBuf, purpose: Purpose) {
        self.busy += 1;
        self.status = format!("загрузка {}…", path.display());
        let (tx, ctx) = (self.done_tx.clone(), ctx.clone());
        let shown = path.display().to_string();
        // Поток вьюера — внутренний для учёта памяти (вьюер, собранный с
        // `prof-alloc`, не пишет себя в свой учёт — как и его кадр).
        let spawned = prof_core::mem::spawn_internal(
            std::thread::Builder::new().name("prof-viewer-load".into()),
            move || {
                let res = std::fs::read(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|b| {
                        prof_core::export::load_capture(&b)
                            .map(Box::new)
                            .map_err(|e| e.to_string())
                    });
                let _ = tx.send(Done::Loaded(path, res, purpose));
                ctx.request_repaint();
            },
        );
        if let Err(e) = spawned {
            self.busy -= 1;
            self.status = format!("загрузка {shown}: {e}");
        }
    }

    /// Сохранить снимок в фоне (`.prof` или Chrome Trace).
    fn save(&mut self, ctx: &egui::Context, capture: Arc<Capture>, chrome: bool) {
        let dialog = rfd::FileDialog::new();
        let dialog = if chrome {
            dialog
                .add_filter("Chrome Trace", &["json"])
                .set_file_name("trace.json")
        } else {
            dialog
                .add_filter("prof", &["prof"])
                .set_file_name("capture.prof")
        };
        let Some(path) = dialog.save_file() else {
            return;
        };
        self.busy += 1;
        self.status = format!("сохранение {}…", path.display());
        let (tx, ctx) = (self.done_tx.clone(), ctx.clone());
        let shown = path.display().to_string();
        let spawned = prof_core::mem::spawn_internal(
            std::thread::Builder::new().name("prof-viewer-save".into()),
            move || {
                let res = std::fs::File::create(&path)
                    .and_then(|f| {
                        let mut w = std::io::BufWriter::new(f);
                        if chrome {
                            prof_core::export::write_chrome_trace(&capture, &mut w)
                        } else {
                            prof_core::export::save_capture(&capture, &mut w)
                        }
                    })
                    .map_err(|e| e.to_string());
                let _ = tx.send(Done::Saved(path, res));
                ctx.request_repaint();
            },
        );
        if let Err(e) = spawned {
            self.busy -= 1;
            self.status = format!("сохранение {shown}: {e}");
        }
    }

    fn poll_done(&mut self) {
        while let Ok(done) = self.done_rx.try_recv() {
            self.busy = self.busy.saturating_sub(1);
            match done {
                Done::Loaded(path, Ok(capture), Purpose::Open) => {
                    self.status = format!("открыт {}", path.display());
                    let title = path.file_name().map_or_else(
                        || path.display().to_string(),
                        |n| n.to_string_lossy().into_owned(),
                    );
                    let id = self.tabs.add(Tab::file(
                        title,
                        path.display().to_string(),
                        Arc::from(capture),
                    ));
                    self.tabs.set_active(id);
                }
                Done::Loaded(path, Ok(capture), Purpose::Baseline(tab)) => {
                    let label = path.display().to_string();
                    self.status = match self.tabs.get_mut(tab) {
                        Some(tab) => {
                            tab.state.set_baseline(Some((Arc::from(capture), label)));
                            format!("база сравнения: {}", path.display())
                        }
                        None => format!("база не применена — вкладка закрыта: {}", path.display()),
                    };
                }
                Done::Loaded(path, Err(e), _) => {
                    self.status = format!("{}: {e}", path.display());
                }
                Done::Saved(path, res) => {
                    self.status = match res {
                        Ok(()) => format!("сохранён {}", path.display()),
                        Err(e) => format!("{}: {e}", path.display()),
                    };
                }
            }
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            if ui.button("Открыть…").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("prof", &["prof"])
                    .pick_file()
            {
                self.load(&ctx, path, Purpose::Open);
            }
            let active = self.active_capture();
            ui.add_enabled_ui(active.is_some(), |ui| {
                if ui.button("Сохранить…").clicked()
                    && let Some(c) = active.clone()
                {
                    self.save(&ctx, c, false);
                }
                if ui.button("Chrome Trace…").clicked()
                    && let Some(c) = active
                {
                    self.save(&ctx, c, true);
                }
            });
            ui.separator();
            let current = self.pack;
            egui::ComboBox::from_id_salt("prof-viewer-pack")
                .selected_text(current.name)
                .show_ui(ui, |ui| {
                    for &pack in egui_theme_kit::packs() {
                        if ui
                            .selectable_label(pack.id == current.id, pack.name)
                            .clicked()
                        {
                            self.set_pack(&ctx, pack);
                        }
                    }
                });
            ui.separator();
            ui.label(RichText::new(self.lobby_line()).color(self.theme.text_weak));
            if self.busy > 0 {
                ui.spinner();
            }
            ui.label(RichText::new(&self.status).color(self.theme.text_weak));
        });
    }

    fn lobby_line(&self) -> String {
        if let Some(e) = &self.lobby_error {
            return format!("лобби {}: {e}", self.lobby);
        }
        #[cfg(windows)]
        if let Some(s) = &self.server {
            let live = s
                .sessions()
                .iter()
                .filter(|x| x.status() == prof_shm::SessionStatus::Streaming)
                .count();
            return format!("лобби {} · приложений {live}", self.lobby);
        }
        String::new()
    }

    /// Снимок истории активной вкладки.
    fn active_capture(&self) -> Option<Arc<Capture>> {
        let tab = self.tabs.get(self.tabs.active()?)?;
        Some(match &tab.source {
            #[cfg(windows)]
            Source::Session(s) => s.live().read(),
            Source::File(c) => Arc::clone(c),
        })
    }

    fn body(&mut self, ui: &mut egui::Ui) {
        let strip = ui.scope(|ui| self.tabs.show(ui)).inner;
        let closed: Vec<_> = strip.closed().collect();
        for id in closed {
            if let Some(tab) = self.tabs.remove(id) {
                #[cfg(windows)]
                if let (Source::Session(s), Some(server)) = (&tab.source, &self.server) {
                    s.live().set_on_change(None);
                    let _ = server.disconnect_session(s.id());
                }
                drop(tab);
            }
        }
        mark_shown(&mut self.tabs);
        let Some(active) = self.tabs.active() else {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Нет вкладок.\nПриложение с prof_shm::ShmProducer (лобби «{}») появится здесь само;\nили «Открыть…» файл .prof.",
                        self.lobby
                    ))
                    .color(self.theme.text_weak),
                );
            });
            return;
        };
        let ctx = ui.ctx().clone();
        let theme = &self.theme;
        let Some(tab) = self.tabs.get_mut(active) else {
            return;
        };
        let (capture, ev) = {
            let capture = match &tab.source {
                #[cfg(windows)]
                Source::Session(s) => {
                    tab.config.live = s.status() == prof_shm::SessionStatus::Streaming;
                    s.live().read()
                }
                Source::File(c) => Arc::clone(c),
            };
            let ev = prof_view(
                ui,
                Id::new(("prof-viewer-panel", active)),
                &capture,
                &tab.config,
                theme,
                &mut tab.state,
            );
            (capture, ev)
        };
        self.handle(&ctx, active, capture, &ev);
    }

    fn handle(
        &mut self,
        ctx: &egui::Context,
        active: egui_tabs::TabId,
        capture: Arc<Capture>,
        ev: &ProfEvents,
    ) {
        #[cfg(windows)]
        if let Some(Source::Session(s)) = self.tabs.get(active).map(|t| &t.source) {
            let s = Arc::clone(s);
            if let Some(p) = ev.pause_requested {
                s.live().set_paused(p);
            }
            if ev.clear_requested {
                s.live().clear();
            }
            if let Some((id, state)) = ev.callsite_state
                && let Err(e) = s.send_control(prof_shm::Control::CallsiteState(id, state))
            {
                self.status = format!("команда не отправлена: {e}");
            }
        }
        if ev.save_requested {
            self.save(ctx, Arc::clone(&capture), false);
        }
        if ev.export_requested {
            self.save(ctx, capture, true);
        }
        if ev.baseline_requested
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("prof", &["prof"])
                .pick_file()
        {
            self.load(ctx, path, Purpose::Baseline(active));
        }
    }
}

impl Viewer {
    /// Проверочный снимок: в свой срок — команда вьюпорту, по событию —
    /// PNG и выход.
    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some((path, at)) = self.screenshot.clone() else {
            return;
        };
        let image = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(Arc::clone(image)),
                _ => None,
            })
        });
        if let Some(image) = image {
            let [w, h] = image.size;
            let rgba: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
            let res = image::save_buffer(
                &path,
                &rgba,
                u32::try_from(w).unwrap_or(0),
                u32::try_from(h).unwrap_or(0),
                image::ColorType::Rgba8,
            );
            if let Err(e) = res {
                eprintln!("{}: {e}", path.display());
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let now = ctx.input(|i| i.time);
        if !self.screenshot_requested && now >= at {
            self.screenshot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        } else if !self.screenshot_requested {
            ctx.request_repaint_after(Duration::from_secs_f64(at - now));
        }
    }
}

impl eframe::App for Viewer {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Вьюер, собранный с `prof-alloc` (например, чтобы профилировать
        // его самого), не пишет свой кадр в учёт памяти.
        let _quiet = prof_core::mem::quiet();
        self.screenshot(&ui.ctx().clone());
        self.poll_done();
        #[cfg(windows)]
        self.sync_sessions(&ui.ctx().clone());
        egui::Frame::new()
            .fill(self.theme.strip_bg)
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| self.top_bar(ui));
        self.body(ui);
    }
}

/// Segoe UI (Windows) для пропорционального шрифта, если есть.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, path) in [
        ("segoe_var", "C:/Windows/Fonts/SegoeUIVar.ttf"),
        ("segoe_ui", "C:/Windows/Fonts/segoeui.ttf"),
    ] {
        if let Ok(data) = std::fs::read(Path::new(path)) {
            fonts
                .font_data
                .insert(name.to_owned(), Arc::new(egui::FontData::from_owned(data)));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, name.to_owned());
            break;
        }
    }
    ctx.set_fonts(fonts);
}

/// `prof-viewer [--lobby NAME] [FILE.prof …]`.
fn args() -> (String, Vec<PathBuf>) {
    let mut lobby = std::env::var("PROF_SHM_LOBBY").unwrap_or_else(|_| "prof.lobby".to_owned());
    let mut files = Vec::new();
    let mut it = std::env::args_os().skip(1);
    while let Some(a) = it.next() {
        if a == "--lobby" {
            if let Some(v) = it.next() {
                lobby = v.to_string_lossy().into_owned();
            }
        } else {
            files.push(PathBuf::from(a));
        }
    }
    (lobby, files)
}

fn main() -> eframe::Result<()> {
    let (lobby, files) = args();
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("prof-viewer")
            .with_inner_size([1440.0, 900.0]),
        ..Default::default()
    };
    eframe::run_native(
        "prof-viewer",
        opts,
        Box::new(move |cc| Ok(Box::new(Viewer::new(&cc.egui_ctx, lobby, files)))),
    )
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    /// Контекст, считающий заказанные кадры.
    fn counting_ctx() -> (egui::Context, Arc<AtomicUsize>) {
        let ctx = egui::Context::default();
        let n = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&n);
        ctx.set_request_repaint_callback(move |_| {
            count.fetch_add(1, Ordering::Relaxed);
        });
        (ctx, n)
    }

    #[test]
    fn view_names_map_to_views() {
        assert_eq!(view_by_name("memory"), Some(ProfView::Memory));
        assert_eq!(view_by_name(" Locks "), Some(ProfView::Locks));
        assert_eq!(view_by_name("tree"), Some(ProfView::CallTree));
        assert_eq!(view_by_name("nope"), None);
        assert_eq!(memory_tab_by_name("Stacks"), Some(MemoryTab::Stacks));
        assert_eq!(memory_tab_by_name("allocs"), Some(MemoryTab::Allocations));
        assert_eq!(memory_tab_by_name("nope"), None);
    }

    #[test]
    fn background_tab_publication_requests_no_repaint() {
        let (ctx, repaints) = counting_ctx();
        let shown = Arc::new(AtomicBool::new(false));
        let on_publish = publish_repaint(ctx, Arc::clone(&shown));
        for _ in 0..100 {
            on_publish();
        }
        assert_eq!(repaints.load(Ordering::Relaxed), 0, "фоновая вкладка");
        shown.store(true, Ordering::Relaxed);
        on_publish();
        assert!(repaints.load(Ordering::Relaxed) >= 1, "вкладка на экране");
    }

    #[test]
    fn only_the_active_tab_is_marked_shown() {
        let mut tabs = TabControl::new("t");
        let a = tabs.add(Tab::file(
            "a".into(),
            String::new(),
            Arc::new(Capture::new()),
        ));
        let b = tabs.add(Tab::file(
            "b".into(),
            String::new(),
            Arc::new(Capture::new()),
        ));
        tabs.set_active(b);
        mark_shown(&mut tabs);
        let shown =
            |tabs: &TabControl<Tab>, id| tabs.get(id).unwrap().shown.load(Ordering::Relaxed);
        assert!(!shown(&tabs, a) && shown(&tabs, b));
        tabs.set_active(a);
        mark_shown(&mut tabs);
        assert!(shown(&tabs, a) && !shown(&tabs, b));
        // Подписка фоновой вкладки молчит.
        let (ctx, repaints) = counting_ctx();
        let on_publish = publish_repaint(ctx, Arc::clone(&tabs.get(b).unwrap().shown));
        on_publish();
        assert_eq!(repaints.load(Ordering::Relaxed), 0);
    }
}
