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
//!   блокировки, память, стек / исходник). Управление записью колсайта из
//!   меню зоны уходит в приложение по shm. Учёт памяти приложения
//!   (`prof-alloc`) приходит теми же блоками, стеки и модули —
//!   определениями `DEFS`.
//! - **Символы** стеков — одна фоновая символизация на все вкладки
//!   (`egui_prof::ProfSymbols`), включена по умолчанию: PDB по пути из
//!   модуля и рядом с ним (живая сессия — процесс на этой машине, пути
//!   модулей из `DefModule`), каталоги символов и кэш из настроек,
//!   `_NT_SYMBOL_PATH` (локальные каталоги). Symbol server — выключен;
//!   только сборка с фичей `symbol-server` и переключатель в «Пути
//!   символов…». Строка статуса — модули и причины (PDB не найден / не
//!   совпадает); «Пути символов…» применяются без перезапуска.
//! - **Исходник в IDE**: двойной клик по кадру или «Открыть в IDE» —
//!   команда из настроек (`code -g {file}:{line}:{column}`), пусто —
//!   системная ассоциация (только расширения исходников); только файл,
//!   найденный на диске. Настройки — [`settings::settings_path`].
//! - Диалоги выбора файлов (`rfd`) — в фоновом потоке: кадр UI их не
//!   ждёт; старая символизация после «Применить» освобождается тоже в
//!   фоне.
//!
//! - **Язык** интерфейса — RU/EN (переключатель в верхней полосе, ключ
//!   `language` в настройках): строки вьюера ([`lang`], `tr!`) и панели
//!   (`egui_prof::ProfStrings`).
//! - Загрузка, сохранение и экспорт — в фоне через `egui_prof::ProfIo`
//!   (итог — событием готовности).
//!
//! Вид новых вкладок — `PROF_VIEWER_VIEW` (`timeline`, `flame`, `stats`,
//! `tree`, `messages`, `insights`, `find`, `compare`, `locks`, `memory`,
//! `source`); раздел вида «Память» — `PROF_VIEWER_MEMORY_TAB`
//! (`callsites`, `leaks`, `stacks`, `allocations`, `frames`, `sizes`,
//! `pools`); `PROF_VIEWER_HOT_ZONE=имя` — открыть «Стек / Исходник» с
//! горячими стеками колсайта, как только у него появится зона со стеком.
//!
//! Всё по событиям: кадр рисуется, когда появилась сессия, опубликован
//! снимок, закончилась фоновая загрузка или пришёл ввод; в простое — ни
//! одного кадра.
//!
//! Проверка без человека: `PROF_VIEWER_SCREENSHOT=out.png` (и
//! `PROF_VIEWER_SCREENSHOT_AFTER_MS`, по умолчанию 3000) — снимок своего
//! окна средствами egui в PNG и выход.

#![forbid(unsafe_code)]

mod lang;
mod settings;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use eframe::egui;
use egui::{Id, RichText};
use egui_prof::ProfIo;
use egui_prof::prof_symbols::{ErrorKind, ModuleState, SymbolError, SymbolSource};
use egui_prof::{
    HotStacksQuery, MemoryTab, ProfConfig, ProfEvents, ProfState, ProfSymbols, ProfTheme, ProfView,
    StackSubject, prof_view,
};
use egui_tabs::{TabControl, TabControlConfig, TabItem, TabStatus};
use egui_theme_kit::{ActiveTheme, ThemePack};
use lang::Lang;
use prof_core::Capture;
use settings::Settings;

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
    /// `PROF_VIEWER_HOT_ZONE` уже применён к вкладке.
    auto_hot: bool,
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
        "source" | "stack" => ProfView::Source,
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
/// «Памяти» — из `PROF_VIEWER_MEMORY_TAB`; символы и переотображение путей
/// исходников — общие вьюера.
fn new_state(symbols: Option<&Arc<ProfSymbols>>, source_map: &[(String, String)]) -> ProfState {
    let mut state = ProfState::new();
    state.set_symbols(symbols.cloned());
    state.set_source_path_map(source_map.to_vec());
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
    fn file(title: String, tooltip: String, capture: Arc<Capture>, state: ProfState) -> Self {
        Self {
            title,
            tooltip,
            source: Source::File(capture),
            state,
            config: ProfConfig {
                live: false,
                // Панель — всё окно вьюера: хвост кадра — не память
                // программы.
                own_viewport: true,
                ..ProfConfig::default()
            },
            shown: Arc::new(AtomicBool::new(true)),
            auto_hot: false,
        }
    }
}

/// Символы и переотображение путей — во все вкладки (после «Применить»
/// в «Пути символов…»: без перезапуска, имена запросятся заново).
fn apply_to_tabs(
    tabs: &mut TabControl<Tab>,
    symbols: Option<&Arc<ProfSymbols>>,
    source_map: &[(String, String)],
) {
    for (_, tab) in tabs.iter_mut() {
        tab.state.set_symbols(symbols.cloned());
        tab.state.set_source_path_map(source_map.to_vec());
    }
}

/// Зона колсайта `name` со стеком (последняя по времени) — для
/// `PROF_VIEWER_HOT_ZONE`.
fn stacked_zone(cap: &Capture, name: &str) -> Option<(prof_core::ZoneRef, prof_core::LocationId)> {
    let i = cap.locations().iter().position(|l| l.name == name)?;
    let loc = prof_core::LocationId::from_raw(u32::try_from(i + 1).ok()?);
    let mut best: Option<prof_core::ZoneRef> = None;
    for lane in cap.lanes() {
        for depth in 0..lane.depth_count() {
            let zones = lane.zones_in(depth, cap.time_range());
            if let Some(z) = zones
                .iter()
                .rev()
                .find(|z| z.location == loc && lane.zone_callstack(z).is_some())
                && best.is_none_or(|b| b.start_ns < z.start_ns)
            {
                best = Some(prof_core::ZoneRef {
                    thread_id: lane.thread_id(),
                    depth: u16::try_from(depth).unwrap_or(u16::MAX),
                    start_ns: z.start_ns,
                });
            }
        }
    }
    best.map(|z| (z, loc))
}

/// Состояние символов модуля (строка статуса и диалог).
fn module_state_text(state: &ModuleState, l: Lang) -> (String, bool) {
    match state {
        ModuleState::Pending => (tr!(l, "загружается", "loading").to_owned(), true),
        ModuleState::Loaded { source, note } => {
            let mut s = match source {
                SymbolSource::Pdb(p) => format!("PDB {p}"),
                SymbolSource::Dwarf(p) => format!("DWARF {p}"),
                SymbolSource::Exports => tr!(l, "только экспорт", "exports only").to_owned(),
                SymbolSource::SymbolTable(p) => {
                    format!("{} {p}", tr!(l, "таблица символов", "symbol table"))
                }
                other => format!("{other:?}"),
            };
            if let Some(n) = note {
                s.push_str(" · ");
                s.push_str(&symbol_error_text(n, l));
            }
            (s, note.is_none())
        }
        ModuleState::Failed(e) => (symbol_error_text(e, l), false),
        other => (format!("{other:?}"), false),
    }
}

/// Идентичность сборки модуля из записи (`DefModule`): `pdb:<GUID+age>`,
/// `build-id:<hex>` — по ней ищутся символы именно этой сборки.
fn identity_text(id: &prof_core::ModuleIdentity, l: Lang) -> String {
    if id.is_known() {
        format!("{} {id}", tr!(l, "сборка", "build"))
    } else {
        tr!(l, "сборка неизвестна", "build unknown").to_owned()
    }
}

/// Причина без символов, с путём.
fn symbol_error_text(e: &SymbolError, l: Lang) -> String {
    let head = match e.kind() {
        ErrorKind::ModuleNotFound => tr!(l, "файл модуля не найден", "module file not found"),
        ErrorKind::ModuleMismatch => {
            tr!(
                l,
                "файл модуля — другая сборка",
                "module file is a different build"
            )
        }
        ErrorKind::PdbNotFound => tr!(l, "PDB не найден", "PDB not found"),
        ErrorKind::PdbMismatch => tr!(l, "PDB не совпадает (GUID/age)", "PDB mismatch (GUID/age)"),
        ErrorKind::BuildMismatch => tr!(
            l,
            "файл символов — другая сборка",
            "symbol file is a different build"
        ),
        ErrorKind::PathRejected => tr!(
            l,
            "путь из записи отвергнут (сеть/устройство)",
            "path from the recording rejected (network/device)"
        ),
        ErrorKind::NoDebugInfo => tr!(l, "нет отладочной информации", "no debug info"),
        ErrorKind::NoSymbol => tr!(l, "нет символа", "no symbol"),
        _ => tr!(l, "ошибка символов", "symbol error"),
    };
    let detail = match e {
        SymbolError::ModuleNotFound { path }
        | SymbolError::PdbMismatch { path }
        | SymbolError::BuildMismatch { path }
        | SymbolError::PathRejected { path }
        | SymbolError::ModuleMismatch { path, .. } => Some(path.to_string()),
        SymbolError::PdbNotFound { name } => Some(name.to_string()),
        SymbolError::NoDebugInfo | SymbolError::NoSymbol => None,
        other => Some(other.to_string()),
    };
    match detail {
        Some(d) => format!("{head}: {d}"),
        None => head.to_owned(),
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

/// Итог диалога выбора файла (загрузки и сохранения — `ProfIo`).
enum Done {
    /// Диалог выбора файла закрыт (`None` — отмена).
    Picked(Pick, Option<PathBuf>),
}

/// Зачем открыт диалог выбора файла.
enum Pick {
    /// Открыть `.prof` новой вкладкой.
    Open,
    /// База сравнения вкладки.
    Baseline(egui_tabs::TabId),
    /// Сохранить снимок (`.prof` или Chrome Trace).
    Save(Arc<Capture>, bool),
    /// Каталог кэша символов (диалог «Пути символов»).
    CacheDir,
    /// Каталог символов (диалог «Пути символов»).
    SymbolDir,
}

/// Диалог выбора файла в фоновом потоке: `rfd` модален и блокирует поток,
/// который его показал, — кадр UI его не ждёт. Итог — `Done::Picked` и
/// кадр.
fn spawn_picker(ctx: &egui::Context, tx: Sender<Done>, pick: Pick) -> std::io::Result<()> {
    let ctx = ctx.clone();
    prof_core::mem::spawn_internal(
        std::thread::Builder::new().name("prof-viewer-dialog".into()),
        move || {
            let d = rfd::FileDialog::new();
            let path = match &pick {
                Pick::Open | Pick::Baseline(_) => d.add_filter("prof", &["prof"]).pick_file(),
                Pick::Save(_, true) => d
                    .add_filter("Chrome Trace", &["json"])
                    .set_file_name("trace.json")
                    .save_file(),
                Pick::Save(_, false) => d
                    .add_filter("prof", &["prof"])
                    .set_file_name("capture.prof")
                    .save_file(),
                Pick::CacheDir | Pick::SymbolDir => d.pick_folder(),
            };
            let _ = tx.send(Done::Picked(pick, path));
            ctx.request_repaint();
        },
    )
    .map(drop)
}

/// Освободить значение в фоновом потоке: последний `Arc` старой
/// символизации останавливает её поток — кадр UI этого не ждёт (поток не
/// создался — освобождение здесь же).
fn drop_in_background<T: Send + 'static>(value: T) {
    let spawned = prof_core::mem::spawn_internal(
        std::thread::Builder::new().name("prof-viewer-release".into()),
        move || drop(value),
    );
    if let Err(e) = spawned {
        eprintln!("prof-viewer: поток освобождения: {e}");
    }
}

/// Зачем фоновая операция `ProfIo` (метка итога).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Purpose {
    /// Загрузка: новая вкладка.
    Open,
    /// Загрузка: база сравнения для вкладки.
    Baseline(egui_tabs::TabId),
    /// Сохранение или экспорт.
    Save,
}

/// Действие диалога «Пути символов».
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum DialogAction {
    None,
    Apply,
    ClearCache,
    Close,
    /// Выбрать каталог кэша (диалог в фоне).
    PickCacheDir,
    /// Добавить каталог символов (диалог в фоне).
    PickSymbolDir,
}

struct Viewer {
    #[cfg(windows)]
    server: Option<prof_shm::ShmServer>,
    /// Настройки (символы, исходники, IDE) и их файл.
    settings: Settings,
    settings_path: PathBuf,
    /// Файл настроек есть, но не прочитан: текст ошибки. «Применить» тогда
    /// сперва сохраняет прежний файл в `.bak`.
    settings_error: Option<String>,
    /// Диалог выбора файла открыт (в фоне): второй не открываем.
    picking: bool,
    /// Общая символизация вкладок.
    symbols: Option<Arc<ProfSymbols>>,
    symbols_error: Option<String>,
    /// Открытый диалог «Пути символов»: черновик настроек.
    dialog: Option<Settings>,
    /// `PROF_VIEWER_HOT_ZONE`.
    hot_zone: Option<String>,
    lobby: String,
    lobby_error: Option<String>,
    tabs: TabControl<Tab>,
    #[cfg(windows)]
    known: std::collections::HashSet<u32>,
    /// Активный пак темы (выбор сохраняется в настройках, `theme`).
    active: ActiveTheme,
    theme: ProfTheme,
    done_tx: Sender<Done>,
    done_rx: Receiver<Done>,
    /// Фоновые загрузка, сохранение и экспорт; метка — зачем.
    io: ProfIo<Purpose>,
    status: String,
    /// Проверочный снимок окна: путь и момент (`ctx` time).
    screenshot: Option<(PathBuf, f64)>,
    screenshot_requested: bool,
}

impl Viewer {
    fn new(ctx: &egui::Context, lobby: String, files: Vec<PathBuf>) -> Self {
        install_fonts(ctx);
        let settings_path = settings::settings_path();
        let (settings, settings_error) = match Settings::load(&settings_path) {
            Ok(s) => (s, None),
            Err(e) => (Settings::default(), Some(e)),
        };
        // Пак из настроек; нет или неизвестен (пак убран из сборки) — по
        // умолчанию.
        let active = ActiveTheme::restore(ctx, Some(settings.theme.as_str()));
        let (done_tx, done_rx) = channel();
        let mut tabs = TabControl::with_config("prof-viewer-tabs", TabControlConfig::default());
        tabs.theme = active.widgets().tabs.clone();
        let l = settings.language;
        let status = settings_error
            .as_ref()
            .map(|e| {
                format!(
                    "{}: {}",
                    tr!(
                        l,
                        "настройки не прочитаны (по умолчанию)",
                        "settings not read (defaults)"
                    ),
                    e.message(l)
                )
            })
            .unwrap_or_default();
        let settings_error = settings_error.map(|e| e.message(l));
        // Итоги загрузок и сохранений — кадр корневого вьюпорта (вкладки
        // рисуются в нём).
        let io = ProfIo::new();
        io.set_repaint(ctx, egui::ViewportId::ROOT);
        let mut v = Self {
            #[cfg(windows)]
            server: None,
            settings,
            settings_path,
            settings_error,
            picking: false,
            symbols: None,
            symbols_error: None,
            dialog: None,
            hot_zone: std::env::var("PROF_VIEWER_HOT_ZONE")
                .ok()
                .filter(|s| !s.trim().is_empty()),
            lobby,
            lobby_error: None,
            tabs,
            #[cfg(windows)]
            known: std::collections::HashSet::new(),
            theme: active.widgets().prof.clone().with_strings(l.prof_strings()),
            active,
            done_tx,
            done_rx,
            io,
            status,
            screenshot: std::env::var_os("PROF_VIEWER_SCREENSHOT").map(|p| {
                let after = std::env::var("PROF_VIEWER_SCREENSHOT_AFTER_MS")
                    .ok()
                    .and_then(|v| v.parse::<f64>().ok())
                    .unwrap_or(3000.0);
                (PathBuf::from(p), after / 1000.0)
            }),
            screenshot_requested: false,
        };
        v.rebuild_symbols();
        v.start_server(ctx);
        for f in files {
            v.load(f, Purpose::Open);
        }
        v
    }

    /// Язык интерфейса.
    fn lang(&self) -> Lang {
        self.settings.language
    }

    /// Сменить язык: вьюер и строки панели сразу, в файл настроек — тоже
    /// сразу (атомарно; ошибка — в статус).
    fn set_lang(&mut self, lang: Lang) {
        if lang == self.settings.language {
            return;
        }
        self.settings.language = lang;
        if let Some(d) = &mut self.dialog {
            d.language = lang;
        }
        self.theme = self
            .active
            .widgets()
            .prof
            .clone()
            .with_strings(lang.prof_strings());
        self.persist_settings();
    }

    /// Записать настройки в файл (непрочитанный прежний — сперва в
    /// `.bak`); итог — в статус.
    fn persist_settings(&mut self) {
        let l = self.lang();
        let saved = if self.settings_error.is_some() {
            self.settings.save_replacing(&self.settings_path)
        } else {
            self.settings.save(&self.settings_path).map(|()| None)
        };
        self.status = match saved {
            Ok(bak) => {
                self.settings_error = None;
                match bak {
                    Some(b) => format!(
                        "{}: {} ({} — {})",
                        tr!(l, "настройки", "settings"),
                        self.settings_path.display(),
                        tr!(l, "прежний файл", "previous file"),
                        b.display()
                    ),
                    None => format!(
                        "{}: {}",
                        tr!(l, "настройки", "settings"),
                        self.settings_path.display()
                    ),
                }
            }
            Err(e) => format!(
                "{}: {e}",
                tr!(l, "настройки не сохранены", "settings not saved")
            ),
        };
    }

    /// Символизация по настройкам — всем вкладкам. Прежняя освобождается в
    /// фоне ([`drop_in_background`]): её последний `Arc` останавливает
    /// поток символизации — кадр UI этого не ждёт.
    fn rebuild_symbols(&mut self) {
        let config = self
            .settings
            .symbol_config(&settings::default_cache_dir(&self.settings_path));
        let old = match ProfSymbols::new(config) {
            Ok(s) => {
                self.symbols_error = None;
                self.symbols.replace(Arc::new(s))
            }
            Err(e) => {
                self.symbols_error = Some(e.to_string());
                self.symbols.take()
            }
        };
        apply_to_tabs(
            &mut self.tabs,
            self.symbols.as_ref(),
            &self.settings.source_map,
        );
        if let Some(old) = old {
            drop_in_background(old);
        }
    }

    /// Открыть диалог выбора файла в фоне (второй — не открывается).
    fn pick(&mut self, ctx: &egui::Context, pick: Pick) {
        if self.picking {
            return;
        }
        match spawn_picker(ctx, self.done_tx.clone(), pick) {
            Ok(()) => self.picking = true,
            Err(e) => {
                self.status = format!("{}: {e}", tr!(self.lang(), "диалог", "dialog"));
            }
        }
    }

    /// Состояние новой вкладки.
    fn tab_state(&self) -> ProfState {
        new_state(self.symbols.as_ref(), &self.settings.source_map)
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
        self.lobby_error = Some(
            tr!(
                self.lang(),
                "живые сессии — только Windows (xshm)",
                "live sessions — Windows only (xshm)"
            )
            .into(),
        );
    }

    /// Сменить пак: палитра, темы вкладок и панели — сразу, выбор — в
    /// файл настроек. Тот же пак — ничего (ни перерисовки, ни записи).
    fn set_pack(&mut self, ctx: &egui::Context, pack: &'static ThemePack) {
        if !self.active.switch(ctx, pack) {
            return;
        }
        self.tabs.theme = self.active.widgets().tabs.clone();
        // Мост палитры строки не трогает: язык ставит вьюер.
        self.theme = self
            .active
            .widgets()
            .prof
            .clone()
            .with_strings(self.lang().prof_strings());
        self.settings.theme = self.active.id().to_owned();
        self.persist_settings();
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
                own_viewport: true,
                ..ProfConfig::default()
            };
            let title = format!("{} · {}", s.name(), s.pid());
            let tooltip = format!(
                "{}\nPID {} · {} {}",
                s.name(),
                s.pid(),
                tr!(self.lang(), "лобби", "lobby"),
                self.lobby
            );
            let state = self.tab_state();
            let id = self.tabs.add(Tab {
                title,
                tooltip,
                source: Source::Session(s),
                state,
                config,
                shown,
                auto_hot: false,
            });
            self.tabs.set_active(id);
        }
    }

    /// Загрузить файл в фоне (`egui_prof::ProfIo`; итог — событием
    /// готовности, [`Viewer::poll_done`]).
    fn load(&mut self, path: PathBuf, purpose: Purpose) {
        let l = self.lang();
        self.status = format!("{} {}…", tr!(l, "загрузка", "loading"), path.display());
        if let Err(e) = self.io.load(path.clone(), purpose) {
            self.status = format!("{} {}: {e}", tr!(l, "загрузка", "loading"), path.display());
        }
    }

    /// Сохранить снимок: диалог в фоне, затем запись в фоне.
    fn save(&mut self, ctx: &egui::Context, capture: Arc<Capture>, chrome: bool) {
        self.pick(ctx, Pick::Save(capture, chrome));
    }

    /// Записать снимок в `path` в фоне (`.prof` или Chrome Trace).
    fn save_to(&mut self, path: PathBuf, capture: Arc<Capture>, chrome: bool) {
        let l = self.lang();
        self.status = format!("{} {}…", tr!(l, "сохранение", "saving"), path.display());
        let started = if chrome {
            self.io
                .export_chrome_trace(capture, path.clone(), Purpose::Save)
        } else {
            self.io.save(capture, path.clone(), Purpose::Save)
        };
        if let Err(e) = started {
            self.status = format!("{} {}: {e}", tr!(l, "сохранение", "saving"), path.display());
        }
    }

    /// Итоги в кадре, заказанном событием: закрытые диалоги выбора файла
    /// и завершённые загрузки / сохранения (`ProfIo::take_done`).
    fn poll_done(&mut self) {
        while let Ok(Done::Picked(pick, path)) = self.done_rx.try_recv() {
            self.picking = false;
            self.picked(pick, path);
        }
        let l = self.lang();
        for done in self.io.take_done() {
            let shown = done.path.display().to_string();
            if let Some(e) = done.error() {
                self.status = format!("{shown}: {e}");
                continue;
            }
            match (done.tag, done.capture()) {
                (Purpose::Open, Some(capture)) => {
                    self.status = format!("{} {shown}", tr!(l, "открыт", "opened"));
                    let title = done
                        .path
                        .file_name()
                        .map_or_else(|| shown.clone(), |n| n.to_string_lossy().into_owned());
                    let state = self.tab_state();
                    let id = self
                        .tabs
                        .add(Tab::file(title, shown, Arc::clone(capture), state));
                    self.tabs.set_active(id);
                }
                (Purpose::Baseline(tab), Some(capture)) => {
                    self.status = match self.tabs.get_mut(tab) {
                        Some(tab) => {
                            tab.state
                                .set_baseline(Some((Arc::clone(capture), shown.clone())));
                            format!("{}: {shown}", tr!(l, "база сравнения", "baseline"))
                        }
                        None => format!(
                            "{}: {shown}",
                            tr!(
                                l,
                                "база не применена — вкладка закрыта",
                                "baseline not applied — the tab is closed"
                            )
                        ),
                    };
                }
                _ => {
                    self.status = format!("{} {shown}", tr!(l, "сохранён", "saved"));
                }
            }
        }
    }

    /// Итог диалога выбора файла.
    fn picked(&mut self, pick: Pick, path: Option<PathBuf>) {
        let Some(path) = path else { return };
        match pick {
            Pick::Open => self.load(path, Purpose::Open),
            Pick::Baseline(tab) => self.load(path, Purpose::Baseline(tab)),
            Pick::Save(capture, chrome) => self.save_to(path, capture, chrome),
            Pick::CacheDir => {
                if let Some(d) = &mut self.dialog {
                    d.cache_dir = path.display().to_string();
                }
            }
            Pick::SymbolDir => {
                if let Some(d) = &mut self.dialog {
                    d.symbol_paths.push(path.display().to_string());
                }
            }
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let l = self.lang();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !self.picking,
                    egui::Button::new(tr!(l, "Открыть…", "Open…")),
                )
                .clicked()
            {
                self.pick(&ctx, Pick::Open);
            }
            let active = self.active_capture();
            ui.add_enabled_ui(active.is_some() && !self.picking, |ui| {
                if ui.button(tr!(l, "Сохранить…", "Save…")).clicked()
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
            let current = self.active.pack();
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
            let (sym, ok) = self.symbols_line();
            let color = if ok {
                self.theme.text_weak
            } else {
                self.theme.msg_warn
            };
            let resp = ui.label(RichText::new(sym).color(color));
            if let Some(tip) = self.modules_tooltip() {
                resp.on_hover_text(tip);
            }
            if ui
                .button(tr!(l, "Пути символов…", "Symbol paths…"))
                .clicked()
            {
                self.dialog = Some(self.settings.clone());
            }
            ui.separator();
            // Язык: вьюер и панель; сохраняется в настройки сразу.
            let mut lang = l;
            ui.selectable_value(&mut lang, Lang::Ru, "RU");
            ui.selectable_value(&mut lang, Lang::En, "EN");
            self.set_lang(lang);
            ui.separator();
            ui.label(RichText::new(self.lobby_line()).color(self.theme.text_weak));
            if self.io.busy() > 0 {
                ui.spinner();
            }
            ui.label(RichText::new(&self.status).color(self.theme.text_weak));
        });
    }

    /// Строка статуса символов: модули, ошибки, очередь; `false` — есть
    /// модули без символов.
    fn symbols_line(&self) -> (String, bool) {
        let l = self.lang();
        let Some(s) = &self.symbols else {
            let e = self
                .symbols_error
                .as_deref()
                .unwrap_or(tr!(l, "выключены", "off"));
            return (format!("{}: {e}", tr!(l, "символы", "symbols")), false);
        };
        let modules = s.modules();
        let loaded = modules
            .iter()
            .filter(|m| matches!(m.state, ModuleState::Loaded { .. }))
            .count();
        let failed = modules
            .iter()
            .filter(|m| matches!(m.state, ModuleState::Failed(_)))
            .count();
        let mut line = format!(
            "{}: {loaded}/{} {}",
            tr!(l, "символы", "symbols"),
            modules.len(),
            tr!(l, "модулей", "modules")
        );
        if failed > 0 {
            line.push_str(&format!(
                " · {} {failed}",
                tr!(l, "без символов", "without symbols")
            ));
        }
        if s.pending() > 0 {
            line.push_str(&format!(
                " · {} {}",
                tr!(l, "в очереди", "queued"),
                s.pending()
            ));
        }
        (line, failed == 0)
    }

    /// Подсказка строки символов: модуль → состояние.
    fn modules_tooltip(&self) -> Option<String> {
        let s = self.symbols.as_ref()?;
        let modules = s.modules();
        if modules.is_empty() {
            return None;
        }
        let l = self.lang();
        let mut t = String::new();
        for m in modules.iter().take(40) {
            let (state, _) = module_state_text(&m.state, l);
            t.push_str(&format!(
                "{} — {state} · {}\n",
                m.module.file_name(),
                identity_text(&m.module.identity, l)
            ));
        }
        if modules.len() > 40 {
            t.push_str(&format!(
                "… {} {}",
                tr!(l, "ещё", "more"),
                modules.len() - 40
            ));
        }
        Some(t)
    }

    /// Диалог «Пути символов»: черновик настроек, модули, применение без
    /// перезапуска.
    fn symbols_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.dialog.take() else {
            return;
        };
        let mut open = true;
        let mut action = DialogAction::None;
        let modules = self
            .symbols
            .as_ref()
            .map(|s| s.modules())
            .unwrap_or_default();
        let l = self.lang();
        egui::Window::new(tr!(l, "Пути символов", "Symbol paths"))
            .id(egui::Id::new("prof-viewer-symbol-paths"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([720.0, 560.0])
            .show(ctx, |ui| {
                action = settings_ui(
                    ui,
                    &mut draft,
                    &modules,
                    &self.settings_path,
                    self.settings_error.as_deref(),
                    self.picking,
                    l,
                );
            });
        match action {
            DialogAction::Apply => {
                // Язык — текущий (переключатель полосы), не черновика.
                self.settings = Settings {
                    language: self.settings.language,
                    ..draft.clone().cleaned()
                };
                // Непрочитанный файл не затирается молча: сперва копия.
                self.persist_settings();
                self.rebuild_symbols();
                self.dialog = Some(self.settings.clone());
            }
            DialogAction::PickCacheDir => {
                self.dialog = Some(draft);
                self.pick(ctx, Pick::CacheDir);
            }
            DialogAction::PickSymbolDir => {
                self.dialog = Some(draft);
                self.pick(ctx, Pick::SymbolDir);
            }
            DialogAction::ClearCache => {
                if let Some(s) = &self.symbols {
                    s.clear_cache();
                }
                self.dialog = Some(draft);
            }
            DialogAction::Close => {}
            DialogAction::None if open => self.dialog = Some(draft),
            DialogAction::None => {}
        }
    }

    fn lobby_line(&self) -> String {
        if let Some(e) = &self.lobby_error {
            return format!("{} {}: {e}", tr!(self.lang(), "лобби", "lobby"), self.lobby);
        }
        #[cfg(windows)]
        if let Some(s) = &self.server {
            let live = s
                .sessions()
                .iter()
                .filter(|x| x.status() == prof_shm::SessionStatus::Streaming)
                .count();
            let l = self.lang();
            return format!(
                "{} {} · {} {live}",
                tr!(l, "лобби", "lobby"),
                self.lobby,
                tr!(l, "приложений", "apps")
            );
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
                let l = self.lang();
                ui.label(
                    RichText::new(format!(
                        "{}{}{}",
                        tr!(
                            l,
                            "Нет вкладок.\nПриложение с prof_shm::ShmProducer (лобби «",
                            "No tabs.\nAn app with prof_shm::ShmProducer (lobby “"
                        ),
                        self.lobby,
                        tr!(
                            l,
                            "») появится здесь само;\nили «Открыть…» файл .prof.",
                            "”) appears here by itself;\nor “Open…” a .prof file."
                        )
                    ))
                    .color(self.theme.text_weak),
                );
            });
            return;
        };
        let ctx = ui.ctx().clone();
        let theme = &self.theme;
        let hot_zone = self.hot_zone.as_deref();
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
            if let Some(name) = hot_zone
                && !tab.auto_hot
                && let Some((zone, loc)) = stacked_zone(&capture, name)
            {
                tab.auto_hot = true;
                tab.state.show_stack(StackSubject::Zone(zone));
                tab.state.show_hot_stacks(HotStacksQuery::Zone(loc));
            }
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
                self.status = format!(
                    "{}: {e}",
                    tr!(self.lang(), "команда не отправлена", "command not sent")
                );
            }
        }
        if let Some(jump) = &ev.source_jump
            && let Err(e) = settings::open_in_ide(
                &self.settings.ide_command,
                &jump.file,
                jump.line,
                jump.column,
                self.lang(),
            )
        {
            self.status = format!("IDE: {e}");
        }
        if ev.save_requested {
            self.save(ctx, Arc::clone(&capture), false);
        }
        if ev.export_requested {
            self.save(ctx, capture, true);
        }
        if ev.baseline_requested {
            self.pick(ctx, Pick::Baseline(active));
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
        self.symbols_dialog(&ui.ctx().clone());
    }
}

/// Содержимое диалога «Пути символов» (черновик правится на месте).
fn settings_ui(
    ui: &mut egui::Ui,
    draft: &mut Settings,
    modules: &[egui_prof::prof_symbols::ModuleStatus],
    settings_path: &Path,
    load_error: Option<&str>,
    picking: bool,
    l: Lang,
) -> DialogAction {
    let mut action = DialogAction::None;
    if let Some(e) = load_error {
        ui.label(
            RichText::new(format!(
                "{}: {e}. {}",
                tr!(l, "Файл настроек не прочитан", "Settings file not read"),
                tr!(
                    l,
                    "Показаны умолчания; «Применить» сохранит прежний файл рядом (.bak) и перезапишет его.",
                    "Showing defaults; “Apply” keeps the previous file alongside (.bak) and overwrites it."
                )
            ))
            .color(ui.visuals().warn_fg_color),
        );
        ui.separator();
    }
    egui::ScrollArea::vertical()
        .auto_shrink([false, true])
        .max_height(ui.available_height() - 36.0)
        .show(ui, |ui| {
            ui.strong(tr!(l, "Каталоги символов", "Symbol directories"));
            ui.label(
                RichText::new(tr!(
                    l,
                    "PDB ищется по пути из модуля, рядом с модулем, затем здесь (плоско и symbol store) и в кэше",
                    "A PDB is looked up at the path from the module, next to the module, then here (flat and symbol store) and in the cache"
                ))
                .weak(),
            );
            if edit_list(ui, "sym-path", &mut draft.symbol_paths, Some(picking), l) {
                action = DialogAction::PickSymbolDir;
            }
            ui.horizontal(|ui| {
                ui.label(tr!(l, "Кэш символов", "Symbol cache"));
                ui.add(egui::TextEdit::singleline(&mut draft.cache_dir).desired_width(420.0));
                if ui
                    .add_enabled(!picking, egui::Button::new(tr!(l, "Выбрать…", "Choose…")))
                    .clicked()
                {
                    action = DialogAction::PickCacheDir;
                }
            });
            ui.checkbox(
                &mut draft.use_env,
                tr!(
                    l,
                    "_NT_SYMBOL_PATH (только локальные каталоги)",
                    "_NT_SYMBOL_PATH (local directories only)"
                ),
            );
            ui.separator();
            let available = cfg!(feature = "symbol-server");
            ui.add_enabled_ui(available, |ui| {
                ui.checkbox(
                    &mut draft.symbol_server,
                    tr!(
                        l,
                        "Symbol server (сеть, загрузка PDB в кэш)",
                        "Symbol server (network, downloads PDBs to the cache)"
                    ),
                );
                if draft.symbol_server {
                    let _ = edit_list(ui, "sym-server", &mut draft.servers, None, l);
                }
            });
            if !available {
                ui.label(
                    RichText::new(tr!(
                        l,
                        "собрано без фичи symbol-server — сеть недоступна",
                        "built without the symbol-server feature — no network"
                    ))
                    .weak(),
                );
            }
            ui.separator();
            ui.strong(tr!(l, "Переотображение путей исходников", "Source path remapping"));
            ui.label(
                RichText::new(tr!(
                    l,
                    "сборка с другой машины: префикс пути в символах → каталог здесь",
                    "a build from another machine: path prefix in the symbols → directory here"
                ))
                .weak(),
            );
            let mut remove = None;
            for (i, (from, to)) in draft.source_map.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(from).desired_width(280.0).hint_text("C:\\agent\\build"));
                    ui.label("→");
                    ui.add(egui::TextEdit::singleline(to).desired_width(280.0).hint_text("D:\\src"));
                    if ui.small_button("✕").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                draft.source_map.remove(i);
            }
            if ui.button(tr!(l, "+ правило", "+ rule")).clicked() {
                draft.source_map.push((String::new(), String::new()));
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(tr!(l, "Команда IDE", "IDE command"));
                ui.add(
                    egui::TextEdit::singleline(&mut draft.ide_command)
                        .desired_width(420.0)
                        .hint_text(tr!(
                            l,
                            "code -g {file}:{line}:{column} — пусто: системная ассоциация",
                            "code -g {file}:{line}:{column} — empty: system association"
                        )),
                );
            });
            ui.separator();
            ui.strong(format!("{} ({})", tr!(l, "Модули", "Modules"), modules.len()));
            egui::Grid::new("sym-modules").striped(true).show(ui, |ui| {
                for m in modules {
                    let (state, ok) = module_state_text(&m.state, l);
                    ui.label(m.module.file_name());
                    let text = RichText::new(state);
                    ui.label(if ok { text } else { text.color(ui.visuals().warn_fg_color) })
                        .on_hover_text(m.module.path.as_ref());
                    ui.label(RichText::new(identity_text(&m.module.identity, l)).weak());
                    ui.end_row();
                }
            });
        });
    ui.separator();
    ui.horizontal(|ui| {
        if ui.button(tr!(l, "Применить", "Apply")).clicked() {
            action = DialogAction::Apply;
        }
        if ui
            .button(tr!(l, "Сбросить кэш символов", "Clear symbol cache"))
            .clicked()
        {
            action = DialogAction::ClearCache;
        }
        if ui.button(tr!(l, "Закрыть", "Close")).clicked() {
            action = DialogAction::Close;
        }
        ui.label(RichText::new(settings_path.display().to_string()).weak());
    });
    action
}

/// Список строк с удалением и добавлением (`folders` — ещё «Добавить
/// каталог…», `Some(диалог уже открыт)`). `true` — просят выбрать каталог.
fn edit_list(
    ui: &mut egui::Ui,
    salt: &str,
    items: &mut Vec<String>,
    folders: Option<bool>,
    l: Lang,
) -> bool {
    let mut pick = false;
    let mut remove = None;
    for (i, item) in items.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.push_id((salt, i), |ui| {
                ui.add(egui::TextEdit::singleline(item).desired_width(560.0));
                if ui.small_button("✕").clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        items.remove(i);
    }
    ui.horizontal(|ui| {
        if ui.button("+").clicked() {
            items.push(String::new());
        }
        if let Some(picking) = folders
            && ui
                .add_enabled(
                    !picking,
                    egui::Button::new(tr!(l, "Добавить каталог…", "Add directory…")),
                )
                .clicked()
        {
            pick = true;
        }
    });
    pick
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
    fn module_identity_is_shown_in_status() {
        assert_eq!(
            identity_text(&prof_core::ModuleIdentity::Unknown, Lang::Ru),
            "сборка неизвестна"
        );
        assert_eq!(
            identity_text(&prof_core::ModuleIdentity::Unknown, Lang::En),
            "build unknown"
        );
        let id = prof_core::ModuleIdentity::Pdb {
            guid: [0x11; 16],
            age: 3,
        };
        let t = identity_text(&id, Lang::Ru);
        assert!(t.starts_with("сборка pdb:") && t.ends_with('3'), "{t}");
        let e = SymbolError::BuildMismatch {
            path: r"C:\app\app.pdb".into(),
        };
        assert_eq!(
            symbol_error_text(&e, Lang::Ru),
            r"файл символов — другая сборка: C:\app\app.pdb"
        );
        assert_eq!(
            symbol_error_text(&e, Lang::En),
            r"symbol file is a different build: C:\app\app.pdb"
        );
    }

    #[test]
    fn view_names_map_to_views() {
        assert_eq!(view_by_name("memory"), Some(ProfView::Memory));
        assert_eq!(view_by_name(" Locks "), Some(ProfView::Locks));
        assert_eq!(view_by_name("tree"), Some(ProfView::CallTree));
        assert_eq!(view_by_name("source"), Some(ProfView::Source));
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
            ProfState::new(),
        ));
        let b = tabs.add(Tab::file(
            "b".into(),
            String::new(),
            Arc::new(Capture::new()),
            ProfState::new(),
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

    #[test]
    fn applied_symbols_and_source_map_reach_every_tab_without_restart() {
        let mut tabs = TabControl::new("t");
        let old = Arc::new(ProfSymbols::new(Default::default()).unwrap());
        let a = tabs.add(Tab::file(
            "a".into(),
            String::new(),
            Arc::new(Capture::new()),
            new_state(Some(&old), &[]),
        ));
        let b = tabs.add(Tab::file(
            "b".into(),
            String::new(),
            Arc::new(Capture::new()),
            new_state(None, &[]),
        ));
        let new = Arc::new(ProfSymbols::new(Default::default()).unwrap());
        let map = vec![("C:/agent".to_owned(), "D:/src".to_owned())];
        apply_to_tabs(&mut tabs, Some(&new), &map);
        for id in [a, b] {
            let st = &tabs.get(id).unwrap().state;
            assert!(Arc::ptr_eq(st.symbols().unwrap(), &new), "новые символы");
            assert_eq!(st.source_path_map(), &map[..]);
        }
        apply_to_tabs(&mut tabs, None, &[]);
        assert!(tabs.get(a).unwrap().state.symbols().is_none());
    }

    /// Старая символизация освобождается не в кадре: `drop_in_background`
    /// возвращается сразу, даже когда освобождение (последний `Arc`,
    /// остановка потока) держит свой поток.
    #[test]
    fn releasing_old_symbols_does_not_block_the_frame() {
        struct Slow(std::sync::mpsc::Receiver<()>, Sender<()>);
        impl Drop for Slow {
            fn drop(&mut self) {
                // Ждёт, пока тест не отпустит, — как join потока.
                let _ = self.0.recv();
                let _ = self.1.send(());
            }
        }
        let (release, rx) = channel();
        let (done_tx, done) = channel();
        drop_in_background(Slow(rx, done_tx));
        // Вернулись, пока освобождение ещё ждёт: кадр не блокирован.
        assert!(done.try_recv().is_err(), "освобождение ещё идёт");
        release.send(()).unwrap();
        done.recv_timeout(Duration::from_secs(10))
            .expect("освобождено в фоне");
    }

    /// «Применить» в «Путях символов» не держит кадр: прежняя символизация
    /// уходит в фон (вкладки уже на новой), UI-поток не последний
    /// владелец.
    #[test]
    fn applying_symbol_settings_releases_the_old_service_off_thread() {
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("prof-viewer-apply-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut v = Viewer::new(&ctx, "prof-viewer-test-lobby".into(), Vec::new());
        v.settings_path = dir.join("settings.txt");
        let old = Arc::downgrade(v.symbols.as_ref().expect("символы"));
        let t = std::time::Instant::now();
        v.rebuild_symbols();
        assert!(
            t.elapsed() < Duration::from_secs(2),
            "применение держало кадр: {:?}",
            t.elapsed()
        );
        assert!(v.symbols.is_some());
        // Прежняя символизация освобождается (в фоне), не утекает.
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while old.strong_count() > 0 {
            assert!(
                std::time::Instant::now() < deadline,
                "старый сервис не освобождён"
            );
            std::thread::yield_now();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Диалог «Пути символов»: «+» добавляет каталог, «✕» удаляет правило,
    /// «Применить» / «Закрыть» — действия; модули — строками с причиной.
    #[test]
    fn symbols_dialog_edits_the_draft() {
        use egui_prof::prof_symbols::{ModuleInfo, ModuleStatus};
        use egui_test_rig::{Rig, ev};

        let rig = Rig::new([900.0, 900.0]);
        let mut draft = Settings {
            source_map: vec![("C:/a".into(), "D:/b".into())],
            ..Settings::default()
        };
        let modules = vec![ModuleStatus {
            module: ModuleInfo::new(r"C:\app\app.exe", 0x1000, 0x100),
            state: ModuleState::Failed(SymbolError::PdbNotFound {
                name: "app.pdb".into(),
            }),
        }];
        let path = PathBuf::from("settings.txt");
        let mut action = DialogAction::None;
        let mut frame = |rig: &Rig, draft: &mut Settings, events| {
            rig.frame(events, |ui| {
                action = settings_ui(ui, draft, &modules, &path, None, false, Lang::Ru);
            })
        };
        let out = frame(&rig, &mut draft, vec![]);
        assert!(out.has_text("app.exe"), "{:?}", out.texts());
        assert!(
            out.texts().iter().any(|t| t == "PDB не найден: app.pdb"),
            "причина модуля: {:?}",
            out.texts()
        );
        let click = |out: &egui_test_rig::FrameOutput, text: &str| {
            let h = out
                .find_text(text)
                .unwrap_or_else(|| panic!("{text}: {:?}", out.texts()));
            ev::click(
                h.pos + h.galley.rect.center().to_vec2(),
                egui::Modifiers::NONE,
            )
        };
        // «+» у каталогов символов — пустая строка в черновике.
        let events = click(&out, "+");
        let _ = frame(&rig, &mut draft, events);
        assert_eq!(draft.symbol_paths, vec![String::new()]);
        let out = frame(&rig, &mut draft, vec![]);
        // «✕» у правила путей (первый ✕ — у каталога, второй — у правила).
        let x: Vec<_> = out
            .text_hits()
            .into_iter()
            .filter(|h| h.text == "✕")
            .collect();
        assert_eq!(x.len(), 2, "{:?}", out.texts());
        let at = x[1].pos + x[1].galley.rect.center().to_vec2();
        let out = frame(&rig, &mut draft, ev::click(at, egui::Modifiers::NONE));
        assert!(draft.source_map.is_empty(), "правило удалено");
        let events = click(&out, "Применить");
        let _ = frame(&rig, &mut draft, events);
        assert_eq!(action, DialogAction::Apply);
        // Пустой каталог уходит при применении.
        assert!(draft.clone().cleaned().symbol_paths.is_empty());
    }

    /// Английский диалог «Пути символов»: ни одной кириллической подписи.
    #[test]
    fn english_symbols_dialog_has_no_cyrillic() {
        use egui_prof::prof_symbols::{ModuleInfo, ModuleStatus};
        use egui_test_rig::Rig;

        let rig = Rig::new([900.0, 900.0]);
        let mut draft = Settings {
            source_map: vec![("C:/a".into(), "D:/b".into())],
            ..Settings::default()
        };
        let modules = vec![ModuleStatus {
            module: ModuleInfo::new(r"C:\app\app.exe", 0x1000, 0x100),
            state: ModuleState::Failed(SymbolError::PdbNotFound {
                name: "app.pdb".into(),
            }),
        }];
        let path = PathBuf::from("settings.txt");
        let out = rig.frame(vec![], |ui| {
            let _ = settings_ui(ui, &mut draft, &modules, &path, Some("x"), false, Lang::En);
        });
        assert!(out.has_text("Apply"), "{:?}", out.texts());
        assert!(out.has_text("PDB not found: app.pdb"), "{:?}", out.texts());
        for t in out.texts() {
            assert!(lang::no_cyrillic(&t), "{t}");
        }
    }

    /// Смена языка: строки панели сразу, настройка — в файл.
    #[test]
    fn language_switch_updates_panel_strings_and_persists() {
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("prof-viewer-lang-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut v = Viewer::new(&ctx, "prof-viewer-test-lobby-lang".into(), Vec::new());
        v.settings_path = dir.join("settings.txt");
        v.settings_error = None;
        // Язык из настроек пользователя может быть любым: сперва — русский.
        v.set_lang(Lang::Ru);
        assert_eq!(v.theme.strings, egui_prof::ProfStrings::ru());
        v.set_lang(Lang::En);
        assert_eq!(v.theme.strings, egui_prof::ProfStrings::en());
        assert_eq!(Settings::load(&v.settings_path).unwrap().language, Lang::En);
        // Смена пакета тем язык не сбрасывает (мост строки не трогает).
        let pack = *egui_theme_kit::packs()
            .iter()
            .find(|p| p.id != v.active.id())
            .expect("в сборке больше одного пака");
        v.set_pack(&ctx, pack);
        assert_eq!(v.theme.strings, egui_prof::ProfStrings::en());
        // Выбор пака — в файл; при следующем запуске восстанавливается.
        let saved = Settings::load(&v.settings_path).unwrap();
        assert_eq!(saved.theme, pack.id);
        assert_eq!(saved.language, Lang::En, "язык не потерян");
        assert_eq!(
            ActiveTheme::restore(&ctx, Some(saved.theme.as_str())).id(),
            pack.id
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Загрузка файла — через `ProfIo`: событие готовности заказывает
    /// кадр, кадр забирает итог и открывает вкладку.
    #[test]
    fn file_load_arrives_by_event_and_opens_a_tab() {
        let (ctx, repaints) = counting_ctx();
        let dir = std::env::temp_dir().join(format!("prof-viewer-io-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("a.prof");
        {
            let mut f = std::fs::File::create(&file).unwrap();
            prof_core::export::save_capture(&Capture::new(), &mut f).unwrap();
        }
        let mut v = Viewer::new(&ctx, "prof-viewer-test-lobby-io".into(), Vec::new());
        let before = repaints.load(Ordering::Relaxed);
        v.load(file.clone(), Purpose::Open);
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while v.io.busy() > 0 {
            if repaints.load(Ordering::Relaxed) > before {
                v.poll_done();
            }
            assert!(std::time::Instant::now() < deadline, "итог не пришёл");
            std::thread::yield_now();
        }
        assert!(repaints.load(Ordering::Relaxed) > before, "кадр по событию");
        assert_eq!(v.tabs.iter().count(), 1, "{}", v.status);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
