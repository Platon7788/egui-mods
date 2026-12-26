//! `prof-viewer` — внешний вьюер профайлера.
//!
//! - **Живые сессии**: лобби `prof-shm` (`--lobby`, `PROF_SHM_LOBBY` или
//!   `prof.lobby`); приложение с `prof_shm::ShmProducer` появляется
//!   вкладкой само, с историей до подключения. Точка вкладки: зелёная —
//!   поток идёт, серая — приложение вышло, красная — процесс умер.
//!   История завершившейся сессии остаётся для анализа и сохранения.
//!   Лобби поднимается в фоне: после гибели прежнего вьюера это до 6,3 с.
//!   Верхняя полоса говорит, запускается оно, работает или нет и почему.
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

#![deny(unsafe_code)]

mod lang;
mod settings;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use egui::{Id, RichText};
use egui_host::chrome::{ChromeLabels, ChromeStyle, TitleBar};
use egui_icons::icons::{ICON_ARROW_FORWARD, ICON_CLOSE};
use egui_prof::prof_symbols::{ErrorKind, ModuleState, SymbolError, SymbolSource};
use egui_prof::{
    HotStacksQuery, MemoryTab, ProfConfig, ProfEvents, ProfState, ProfSymbols, ProfTheme, ProfView,
    ProfWorkspace, SourceInfo, SourceKind, StackSubject, prof_workspace,
};
use egui_prof::{IoTicket, ProfIo, ProfIoConfig};
use egui_tabs::{TabControl, TabControlConfig, TabItem, TabStatus};
use egui_theme_kit::{ActiveTheme, ThemePack};
use lang::Lang;
use prof_core::Capture;
use settings::Settings;

/// Кадр по событию «опубликован снимок» — не чаще 30 раз в секунду.
const LIVE_REPAINT: Duration = Duration::from_millis(33);

fn mib_limit(raw: Option<&str>, default: usize) -> usize {
    raw.and_then(|text| text.trim().parse::<usize>().ok())
        .and_then(|mib| mib.checked_mul(1 << 20))
        .filter(|bytes| *bytes > 0)
        .unwrap_or(default)
}

fn viewer_io() -> ProfIo<Purpose> {
    let default = ProfIoConfig::default();
    ProfIo::with_config(ProfIoConfig {
        max_input_bytes: mib_limit(
            std::env::var("PROF_VIEWER_MAX_INPUT_MIB").ok().as_deref(),
            default.max_input_bytes,
        ),
        max_model_bytes: mib_limit(
            std::env::var("PROF_VIEWER_MAX_MODEL_MIB").ok().as_deref(),
            default.max_model_bytes,
        ),
        ..default
    })
}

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
    workspace: ProfWorkspace,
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
            Source::Session(s) => session_tab_status(s.status()),
            Source::File(_) => TabStatus::Inactive,
        }
    }

    fn tooltip(&self) -> Option<&str> {
        Some(&self.tooltip)
    }
}

#[cfg(windows)]
fn session_tab_status(status: prof_shm::SessionStatus) -> TabStatus {
    match status {
        prof_shm::SessionStatus::Streaming => TabStatus::Active,
        prof_shm::SessionStatus::Exited => TabStatus::Inactive,
        prof_shm::SessionStatus::Crashed => TabStatus::Error,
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
            workspace: ProfWorkspace::default(),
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
fn symbol_error_head(e: &SymbolError, l: Lang) -> &'static str {
    match e.kind() {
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
    }
}

fn symbol_error_text(e: &SymbolError, l: Lang) -> String {
    let head = symbol_error_head(e, l);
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

/// Итог `ShmServer::start` из фонового потока.
#[cfg(windows)]
type LobbyStarted = Result<prof_shm::ShmServer, prof_shm::ShmError>;

/// Кадр при любом выходе из потока, в том числе по панике.
#[cfg(windows)]
struct RepaintOnExit(egui::Context);

#[cfg(windows)]
impl Drop for RepaintOnExit {
    fn drop(&mut self) {
        self.0.request_repaint();
    }
}

/// Поднять лобби в фоне: после гибели прежнего вьюера `start` ждёт до 6,3 с
/// и не отменяется. Итог — в канал, затем кадр.
#[cfg(windows)]
fn spawn_lobby(
    ctx: &egui::Context,
    start: impl FnOnce() -> LobbyStarted + Send + 'static,
) -> std::io::Result<Receiver<LobbyStarted>> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    prof_core::mem::spawn_internal(
        std::thread::Builder::new().name("prof-viewer-lobby".into()),
        move || {
            // Порядок важен: сначала закрывается канал, потом кадр. Иначе
            // кадр после паники застал бы канал открытым, а следующего нет.
            let _wake = RepaintOnExit(ctx);
            let tx = tx;
            // Окно закрыли раньше — сервер освобождается здесь же.
            let _ = tx.send(start());
        },
    )
    .map(|_| rx)
}

/// Почему лобби не поднялось.
enum LobbyError {
    #[cfg(windows)]
    Shm(prof_shm::ShmError),
    /// Готовый текст: нет потока запуска или другая ОС.
    Text(String),
}

/// Состояние лобби для пользователя.
enum LobbyState<'a> {
    #[cfg(windows)]
    Starting,
    NotStarted(&'a LobbyError),
    /// Транспорт отказал, этот сервер больше никого не примет.
    #[cfg(windows)]
    Failed(Arc<prof_shm::ShmError>),
    /// `fault` — последний отказ, который лобби пережило.
    #[cfg(windows)]
    Running {
        live: usize,
        fault: Option<Arc<prof_shm::ShmError>>,
    },
}

/// Что говорит о себе поднятый сервер.
#[cfg(windows)]
struct ServerHealth {
    live: usize,
    failure: Option<Arc<prof_shm::ShmError>>,
    fault: Option<Arc<prof_shm::ShmError>>,
}

/// Что показать. Остановка важнее пережитого отказа: он в прошлом.
#[cfg(windows)]
fn choose_lobby_state(
    starting: bool,
    error: Option<&LobbyError>,
    server: Option<ServerHealth>,
) -> Option<LobbyState<'_>> {
    if starting {
        return Some(LobbyState::Starting);
    }
    if let Some(error) = error {
        return Some(LobbyState::NotStarted(error));
    }
    let server = server?;
    Some(match server.failure {
        Some(error) => LobbyState::Failed(error),
        None => LobbyState::Running {
            live: server.live,
            fault: server.fault,
        },
    })
}

impl LobbyState<'_> {
    fn color(&self, theme: &ProfTheme) -> egui::Color32 {
        match self {
            #[cfg(windows)]
            Self::Starting | Self::Running { fault: None, .. } => theme.text_weak,
            #[cfg(windows)]
            Self::Running { fault: Some(_), .. } => theme.msg_warn,
            #[cfg(windows)]
            Self::Failed(_) => theme.msg_error,
            Self::NotStarted(_) => theme.msg_error,
        }
    }

    /// Строка состояния; имя и готовый текст — не длиннее `limit` байт.
    fn text(&self, lobby: &str, l: Lang, limit: usize) -> String {
        let head = format!(
            "{} {}",
            tr!(l, "лобби", "lobby"),
            bounded_prefix(lobby, limit)
        );
        match self {
            #[cfg(windows)]
            Self::Starting => format!("{head} {}", tr!(l, "запускается…", "is starting…")),
            Self::NotStarted(error) => {
                let why = match error {
                    #[cfg(windows)]
                    LobbyError::Shm(error) => shm_error_text(error, l),
                    LobbyError::Text(text) => bounded_prefix(text, limit).to_owned(),
                };
                format!("{head} {}: {why}", tr!(l, "не запущено", "did not start"))
            }
            #[cfg(windows)]
            Self::Failed(error) => format!(
                "{head} {}: {}. {}",
                tr!(l, "остановилось", "has stopped"),
                shm_error_text(error, l),
                tr!(
                    l,
                    "Новые приложения не подключатся: перезапустите вьюер",
                    "New apps cannot connect: restart the viewer"
                )
            ),
            #[cfg(windows)]
            Self::Running { live, fault } => {
                let mut text = format!("{head} · {} {live}", tr!(l, "приложений", "apps"));
                if let Some(error) = fault {
                    text.push_str(tr!(l, " · был сбой: ", " · there was a fault: "));
                    text.push_str(&shm_error_text(error, l));
                    text.push_str(tr!(
                        l,
                        "; лобби работает, новые приложения могли подключиться не сразу",
                        "; the lobby works, new apps may have connected late"
                    ));
                }
                text
            }
        }
    }
}

/// Ошибка `prof-shm` для пользователя: что случилось и что делать. Прочие —
/// как есть: `Display` у них только русский, поэтому по-английски — `Debug`.
#[cfg(windows)]
fn shm_error_text(error: &prof_shm::ShmError, l: Lang) -> String {
    use prof_shm::ShmError as E;
    match error {
        E::WorkerFailed(cause) => return shm_error_text(cause, l),
        E::KernelCall { status } => {
            return format!(
                "{} (NTSTATUS {status:#010x})",
                tr!(l, "отказ Windows", "Windows refused")
            );
        }
        E::NameCollision => tr!(
            l,
            "имя занято: закройте другой вьюер или повторите чуть позже",
            "the name is taken: close the other viewer or retry a little later"
        ),
        E::SecurityMismatch => tr!(
            l,
            "имя ещё держит программа с другими правами доступа: закройте её",
            "a program with other access rights still holds the name: close it"
        ),
        E::VersionMismatch => tr!(
            l,
            "имя держит программа на прежней версии xshm: закройте и обновите её",
            "a program with an older xshm holds the name: close and update it"
        ),
        E::AccessDenied | E::Untrusted => tr!(
            l,
            "нет доступа: имя держит программа другого пользователя либо не хватает прав на «Global\\»; выберите другое имя (--lobby)",
            "no access: a program of another user holds the name, or rights for “Global\\” are missing; choose a different name (--lobby)"
        ),
        E::ObjectTypeMismatch => tr!(
            l,
            "имя занято посторонней программой: выберите другое (--lobby)",
            "another program uses the name: choose a different one (--lobby)"
        ),
        E::InvalidArgument | E::NameTooLong | E::NameContainsNul(_) => tr!(
            l,
            "недопустимое имя: выберите другое (--lobby)",
            "invalid name: choose a different one (--lobby)"
        ),
        E::Allocation => tr!(l, "не хватило памяти", "out of memory"),
        other if l == Lang::En => return format!("{other:?}"),
        other => return other.to_string(),
    }
    .to_owned()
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
        let _ = writeln!(std::io::stderr(), "prof-viewer: поток освобождения: {e}");
    }
}

type Retired = Box<dyn std::any::Any + Send>;

#[derive(Default)]
struct ReleaseState {
    values: std::collections::VecDeque<Retired>,
    final_value: Option<Retired>,
    closing: bool,
    running: bool,
}

#[derive(Default)]
struct ReleaseShared {
    state: Mutex<ReleaseState>,
    ready: Condvar,
}

/// Один поток освобождения: до 64 ожидающих объектов и один финальный
/// пакет на выход. Drop/Session::join никогда не исполняются под замком.
struct ReleaseQueue(Arc<ReleaseShared>);

struct ReleaseShutdown(Arc<ReleaseShared>);
impl ReleaseShutdown {
    fn wait(self) {
        let mut state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
        while !state.closing
            || state.running
            || !state.values.is_empty()
            || state.final_value.is_some()
        {
            state = self
                .0
                .ready
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl ReleaseQueue {
    fn new(ctx: &egui::Context) -> std::io::Result<Self> {
        let shared = Arc::new(ReleaseShared::default());
        let worker = Arc::clone(&shared);
        let ctx = ctx.clone();
        prof_core::mem::spawn_internal(
            std::thread::Builder::new().name("prof-viewer-release-queue".into()),
            move || loop {
                let value = {
                    let mut state = worker.state.lock().unwrap_or_else(PoisonError::into_inner);
                    while state.values.is_empty() && state.final_value.is_none() && !state.closing {
                        state = worker
                            .ready
                            .wait(state)
                            .unwrap_or_else(PoisonError::into_inner);
                    }
                    let Some(value) = state
                        .values
                        .pop_front()
                        .or_else(|| state.final_value.take())
                    else {
                        break;
                    };
                    state.running = true;
                    value
                };
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(value))).is_err() {
                    let _ = writeln!(
                        std::io::stderr(),
                        "prof-viewer: паника освобождения фонового объекта"
                    );
                }
                let repaint = {
                    let mut state = worker.state.lock().unwrap_or_else(PoisonError::into_inner);
                    state.running = false;
                    !state.closing
                };
                worker.ready.notify_all();
                if repaint {
                    ctx.request_repaint();
                }
            },
        )?;
        Ok(Self(shared))
    }

    fn can_accept(&self) -> bool {
        let state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
        !state.closing && state.values.len() < 64
    }

    fn shutdown_handle(&self) -> ReleaseShutdown {
        ReleaseShutdown(Arc::clone(&self.0))
    }

    fn available(&self) -> usize {
        let state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.closing {
            0
        } else {
            64 - state.values.len()
        }
    }

    fn submit<T: Send + 'static>(&self, value: T) -> Result<(), T> {
        let mut state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.closing || state.values.len() >= 64 {
            return Err(value);
        }
        state.values.push_back(Box::new(value));
        drop(state);
        self.0.ready.notify_one();
        Ok(())
    }

    fn close_with<T: Send + 'static>(&self, value: T) {
        let mut state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.final_value = Some(Box::new(value));
        state.closing = true;
        drop(state);
        self.0.ready.notify_all();
    }
}

impl Drop for ReleaseQueue {
    fn drop(&mut self) {
        self.0
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .closing = true;
        self.0.ready.notify_all();
    }
}

/// Протокольное отключение и последняя ссылка на LiveCapture уходят
/// вместе в release-worker: и очистка inbox, и join находятся вне кадра.
struct RetiredTab {
    // Вне Windows поле нужно ради автоматического Drop file-capture.
    #[cfg_attr(not(windows), allow(dead_code))]
    tab: Tab,
    #[cfg(windows)]
    server: Option<Arc<prof_shm::ShmServer>>,
}

impl Drop for RetiredTab {
    fn drop(&mut self) {
        #[cfg(windows)]
        if let (Source::Session(session), Some(server)) = (&self.tab.source, &self.server) {
            let _ = server.disconnect_session(session.id());
        }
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

/// Только main владеет ожиданием: после возврата хоста, когда окно уже
/// закрыто. Сервисы регистрируют handles без глобального реестра потоков.
#[derive(Clone, Default)]
struct ViewerShutdown(Arc<Mutex<ViewerShutdownState>>);

#[derive(Default)]
struct ViewerShutdownState {
    io: Option<egui_prof::ProfIoShutdown>,
    settings: Option<settings::SettingsShutdown>,
    releases: Option<ReleaseShutdown>,
}

const HEADER_TEXT_BYTES: usize = 512;
const TOOLTIP_TEXT_BYTES: usize = 2_048;

/// Срез без разрыва UTF-8 и без прохода по всему сообщению/новой строки.
/// Полный исходный текст остаётся у владельца для копирования по запросу.
fn bounded_prefix(text: &str, max_bytes: usize) -> &str {
    let mut end = text.len().min(max_bytes);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn message_label(
    ui: &mut egui::Ui,
    text: &str,
    color: egui::Color32,
    lang: Lang,
    copy: impl Fn() -> String,
) {
    let response = ui.add(
        egui::Label::new(RichText::new(bounded_prefix(text, HEADER_TEXT_BYTES)).color(color))
            .truncate(),
    );
    response.clone().on_hover_ui(|ui| {
        ui.set_max_width(520.0);
        egui::ScrollArea::vertical()
            .max_height(240.0)
            .show(ui, |ui| {
                ui.label(bounded_prefix(text, TOOLTIP_TEXT_BYTES));
                if text.len() > HEADER_TEXT_BYTES {
                    ui.small(tr!(
                        lang,
                        "Показан фрагмент; полный текст можно скопировать через контекстное меню",
                        "Preview only; copy the full text from the context menu"
                    ));
                }
            });
    });
    response.context_menu(|ui| {
        if ui
            .button(tr!(lang, "Копировать полный текст", "Copy full text"))
            .clicked()
        {
            // Полное клонирование допустимо только по явному действию.
            ui.ctx().copy_text(copy());
            ui.close();
        }
    });
}

impl ViewerShutdown {
    fn wait(&self) {
        let state = std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner));
        if let Some(io) = state.io {
            io.wait();
        }
        if let Some(settings) = state.settings {
            settings.wait();
        }
        if let Some(releases) = state.releases {
            releases.wait();
        }
    }
}

struct Viewer {
    shutdown: Option<ViewerShutdown>,
    #[cfg(windows)]
    server: Option<Arc<prof_shm::ShmServer>>,
    /// Лобби запускается в фоне.
    #[cfg(windows)]
    starting: Option<Receiver<LobbyStarted>>,
    /// Настройки (символы, исходники, IDE) и их файл.
    settings: Settings,
    settings_path: PathBuf,
    /// Файл настроек есть, но не прочитан: текст ошибки. «Применить» тогда
    /// сперва сохраняет прежний файл в `.bak`.
    settings_error: Option<String>,
    settings_writer: Option<settings::SettingsWriter>,
    settings_revision: u64,
    ctx: egui::Context,
    releases: Option<ReleaseQueue>,
    pending_release: Option<RetiredTab>,
    pending_symbols: Option<Arc<ProfSymbols>>,
    baseline_tickets: std::collections::HashMap<egui_tabs::TabId, IoTicket>,
    /// Ограниченный журнал: ошибка не исчезает после следующего успеха.
    notifications: std::collections::VecDeque<String>,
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
    lobby_error: Option<LobbyError>,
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
    /// Фоновый запуск IDE (проверка пути, `spawn`, `wait`); итог — текст
    /// ошибки на языке интерфейса.
    ide: egui_prof::IdeLauncher<String>,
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
        // Порядок вкладок сессий меняют перетаскиванием (в egui-tabs это opt-in).
        let mut tabs = TabControl::with_config(
            "prof-viewer-tabs",
            TabControlConfig {
                drag_reorder: true,
                ..TabControlConfig::default()
            },
        );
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
        let io = viewer_io();
        io.set_repaint(ctx, egui::ViewportId::ROOT);
        let mut v = Self {
            shutdown: None,
            #[cfg(windows)]
            server: None,
            #[cfg(windows)]
            starting: None,
            settings,
            settings_path,
            settings_error,
            settings_writer: settings::SettingsWriter::new(ctx).ok(),
            settings_revision: 0,
            ctx: ctx.clone(),
            ide: egui_prof::IdeLauncher::new(),
            releases: ReleaseQueue::new(ctx).ok(),
            pending_release: None,
            pending_symbols: None,
            baseline_tickets: std::collections::HashMap::new(),
            notifications: std::collections::VecDeque::new(),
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

    fn register_shutdown(&mut self, shutdown: ViewerShutdown) {
        self.io.finish_writes_on_drop();
        let mut handles = shutdown.0.lock().unwrap_or_else(PoisonError::into_inner);
        handles.io = Some(self.io.shutdown_handle());
        handles.settings = self
            .settings_writer
            .as_ref()
            .map(|writer| writer.shutdown_handle());
        handles.releases = self.releases.as_ref().map(|queue| queue.shutdown_handle());
        drop(handles);
        self.shutdown = Some(shutdown);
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
    fn notify(&mut self, message: String) {
        self.status = message.clone();
        if self.notifications.len() == 32 {
            self.notifications.pop_front();
        }
        self.notifications.push_back(message);
    }

    fn persist_settings(&mut self) {
        if self.settings_writer.is_none() {
            match settings::SettingsWriter::new(&self.ctx) {
                Ok(writer) => {
                    if let Some(shutdown) = &self.shutdown {
                        shutdown
                            .0
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .settings = Some(writer.shutdown_handle());
                    }
                    self.settings_writer = Some(writer);
                }
                Err(e) => {
                    self.notify(format!(
                        "{}: {e}",
                        tr!(
                            self.lang(),
                            "поток записи настроек не создан",
                            "settings writer unavailable"
                        )
                    ));
                    return;
                }
            }
        }
        if let Some(writer) = &mut self.settings_writer {
            self.settings_revision = writer.submit(
                self.settings.clone(),
                self.settings_path.clone(),
                self.settings_error.is_some(),
            );
            self.status = tr!(
                self.lang(),
                "Настройки применены; сохраняем в фоне…",
                "Settings applied; saving in background…"
            )
            .into();
        }
    }

    fn poll_settings(&mut self) {
        let completed = self
            .settings_writer
            .as_ref()
            .map(|w| w.take_done())
            .unwrap_or_default();
        let l = self.lang();
        for saved in completed {
            let message = match saved.result {
                Ok(backup) => {
                    if saved.revision != self.settings_revision || saved.path != self.settings_path
                    {
                        continue;
                    }
                    self.settings_error = None;
                    match backup {
                        Some(path) => format!(
                            "{}: {} ({}: {})",
                            tr!(l, "настройки сохранены", "settings saved"),
                            saved.path.display(),
                            tr!(l, "прежний файл", "previous file"),
                            path.display()
                        ),
                        None => format!(
                            "{}: {}",
                            tr!(l, "настройки сохранены", "settings saved"),
                            saved.path.display()
                        ),
                    }
                }
                Err(e) => format!(
                    "{}: {}: {e}",
                    tr!(l, "настройки не сохранены", "settings not saved"),
                    saved.path.display()
                ),
            };
            self.notify(message);
        }
    }

    fn retry_release(&mut self) {
        if self.releases.is_none() {
            if let Ok(queue) = ReleaseQueue::new(&self.ctx) {
                if let Some(shutdown) = &self.shutdown {
                    shutdown
                        .0
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .releases = Some(queue.shutdown_handle());
                }
                self.releases = Some(queue);
            }
        }
        let Some(queue) = &self.releases else { return };
        if let Some(value) = self.pending_release.take() {
            self.pending_release = queue.submit(value).err();
        }
        if let Some(value) = self.pending_symbols.take() {
            self.pending_symbols = queue.submit(value).err();
        }
    }

    /// Символизация по настройкам — всем вкладкам. Прежняя освобождается в
    /// ограниченной release-очереди: её последний `Arc` останавливает
    /// поток символизации — кадр UI этого не ждёт.
    fn rebuild_symbols(&mut self) {
        if self.pending_symbols.is_some() {
            self.symbols_error = Some(
                tr!(
                    self.lang(),
                    "освобождение прежней символизации ещё идёт; повторите применение",
                    "previous symbol service is still retiring; apply again"
                )
                .into(),
            );
            return;
        }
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
            self.pending_symbols = match &self.releases {
                Some(queue) => queue.submit(old).err(),
                None => Some(old),
            };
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

    /// Поднять лобби: при открытии окна и по «Повторить». Пока одно
    /// запускается или работает, второго не будет.
    #[cfg(windows)]
    fn start_server(&mut self, ctx: &egui::Context) {
        if self.starting.is_some() || self.server.is_some() {
            return;
        }
        self.lobby_error = None;
        let lobby = self.lobby.clone();
        match spawn_lobby(ctx, move || prof_shm::ShmServer::start(&lobby)) {
            Ok(started) => self.starting = Some(started),
            Err(e) => {
                self.lobby_error = Some(LobbyError::Text(format!(
                    "{}: {e}",
                    tr!(self.lang(), "нет потока запуска", "no thread to start it")
                )));
            }
        }
    }

    /// Принять запущенное лобби или причину, почему его нет. Сессии и
    /// `failure()` читаются после этого в том же кадре: случившееся до
    /// `set_on_change` событием уже не придёт.
    #[cfg(windows)]
    fn poll_lobby(&mut self) {
        use std::sync::mpsc::TryRecvError;
        let Some(started) = &self.starting else {
            return;
        };
        let started = match started.try_recv() {
            Ok(started) => started.map_err(LobbyError::Shm),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(LobbyError::Text(
                tr!(self.lang(), "запуск оборвался", "the start was cut short").into(),
            )),
        };
        self.starting = None;
        match started {
            Ok(server) => {
                // Новая сессия, смена состояния, отказ — кадр.
                let ctx = self.ctx.clone();
                server.set_on_change(Some(Arc::new(move || ctx.request_repaint())));
                self.server = Some(Arc::new(server));
            }
            Err(e) => self.lobby_error = Some(e),
        }
    }

    #[cfg(not(windows))]
    fn start_server(&mut self, _ctx: &egui::Context) {
        self.lobby_error = Some(LobbyError::Text(
            tr!(
                self.lang(),
                "живые сессии — только Windows (xshm)",
                "live sessions — Windows only (xshm)"
            )
            .into(),
        ));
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
                workspace: ProfWorkspace::default(),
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
        match self.io.load(path.clone(), purpose) {
            Ok(ticket) => {
                if let Purpose::Baseline(tab) = purpose {
                    if let Some(previous) = self.baseline_tickets.insert(tab, ticket) {
                        self.io.cancel(previous);
                    }
                }
            }
            Err(e) => {
                self.notify(format!(
                    "{} {}: {e}",
                    tr!(l, "загрузка", "loading"),
                    path.display()
                ));
            }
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
            self.notify(format!(
                "{} {}: {e}",
                tr!(l, "сохранение", "saving"),
                path.display()
            ));
        }
    }

    /// Итоги в кадре, заказанном событием: закрытые диалоги выбора файла
    /// и завершённые загрузки / сохранения (`ProfIo::take_done`).
    fn poll_done(&mut self) {
        // Итог запуска IDE приходит кадром, который заказал фоновый поток.
        for result in self.ide.take_done() {
            if let Err(e) = result {
                self.status = format!("IDE: {e}");
            }
        }
        self.poll_settings();
        self.retry_release();
        while let Ok(Done::Picked(pick, path)) = self.done_rx.try_recv() {
            self.picking = false;
            self.picked(pick, path);
        }
        let l = self.lang();
        // До take_done нужны места для освобождения всех потенциально
        // готовых моделей. Иначе ready остаются внутри bounded ProfIo.
        if !self
            .releases
            .as_ref()
            .is_some_and(|queue| queue.available() >= self.io.busy())
        {
            return;
        }
        for done in self.io.take_done() {
            if let Purpose::Baseline(tab) = done.tag {
                if self.baseline_tickets.get(&tab) != Some(&done.ticket) {
                    self.retire_io_result(done);
                    continue;
                }
                self.baseline_tickets.remove(&tab);
            }
            let shown = done.path.display().to_string();
            if let Some(e) = done.error() {
                if !done.is_cancelled() {
                    self.notify(format!("{shown}: {e}"));
                }
                self.retire_io_result(done);
                continue;
            }
            let mut previous_baseline = None;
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
                            previous_baseline = tab
                                .state
                                .replace_baseline(Some((Arc::clone(capture), shown.clone())));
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
            self.notify(self.status.clone());
            self.retire_io_result_with_baseline(done, previous_baseline);
        }
    }

    fn retire_io_result(&self, result: egui_prof::IoDone<Purpose>) {
        self.retire_io_result_with_baseline(result, None);
    }

    fn retire_io_result_with_baseline(
        &self,
        result: egui_prof::IoDone<Purpose>,
        previous_baseline: Option<(Arc<Capture>, String)>,
    ) {
        // У очереди один producer — этот UI-поток; после available()
        // места могут только освобождаться worker, а не исчезать.
        if let Some(queue) = &self.releases {
            queue
                .submit((result, previous_baseline))
                .expect("ёмкость release-очереди проверена перед take_done");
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
        ui.horizontal_wrapped(|ui| {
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
            resp.on_hover_ui(|ui| {
                ui.set_max_width(520.0);
                if let Some(tip) = self.modules_tooltip() {
                    egui::ScrollArea::vertical()
                        .max_height(240.0)
                        .show(ui, |ui| ui.label(tip));
                    ui.small(tr!(
                        l,
                        "Предпросмотр; копирование содержит все модули и полные сведения",
                        "Preview; copying includes all modules and full details"
                    ));
                    if ui
                        .button(tr!(l, "Копировать полные сведения", "Copy full details"))
                        .clicked()
                        && let Some(full) = self.modules_full_text()
                    {
                        ui.ctx().copy_text(full);
                    }
                }
            });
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
            #[cfg(windows)]
            let mut retry = false;
            if let Some(state) = self.lobby_state() {
                #[cfg(windows)]
                if matches!(state, LobbyState::Starting) {
                    ui.spinner();
                }
                let line = state.text(&self.lobby, l, HEADER_TEXT_BYTES);
                message_label(ui, &line, state.color(&self.theme), l, || {
                    state.text(&self.lobby, l, usize::MAX)
                });
                // Не после `Failed`: новый сервер считает сессии заново, и
                // прежние вкладки приняли бы чужие номера за свои.
                #[cfg(windows)]
                if matches!(state, LobbyState::NotStarted(_)) {
                    retry = ui.button(tr!(l, "Повторить", "Retry")).clicked();
                }
            }
            #[cfg(windows)]
            if retry {
                self.start_server(&ctx);
            }
            if self.io.busy() > 0 {
                ui.spinner();
            }
            message_label(ui, &self.status, self.theme.text_weak, l, || {
                self.status.clone()
            });
            ui.menu_button(tr!(l, "Операции", "Operations"), |ui| {
                if self.notifications.is_empty() {
                    ui.label(tr!(l, "Операций пока нет", "No operations yet"));
                }
                ui.set_max_width(620.0);
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for (index, message) in self.notifications.iter().rev().enumerate() {
                            ui.push_id(index, |ui| {
                                message_label(ui, message, self.theme.text_weak, l, || {
                                    message.clone()
                                })
                            });
                        }
                    });
                ui.small(tr!(
                    l,
                    "Последние 32 сообщения; ошибки сохраняются после следующего успеха",
                    "Last 32 messages; errors remain after later successes"
                ));
            });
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
        let mut text = String::new();
        for m in modules.iter().take(40) {
            let state = match &m.state {
                ModuleState::Pending => tr!(l, "загружается", "loading"),
                ModuleState::Loaded {
                    note: Some(error), ..
                }
                | ModuleState::Failed(error) => symbol_error_head(error, l),
                ModuleState::Loaded { .. } => tr!(l, "загружен", "loaded"),
                _ => tr!(l, "состояние неизвестно", "state unknown"),
            };
            let identity = match &m.module.identity {
                prof_core::ModuleIdentity::BuildId(bytes) if bytes.len() > 32 => {
                    let short = prof_core::ModuleIdentity::BuildId(Arc::from(&bytes[..32]));
                    format!("{}…", identity_text(&short, l))
                }
                other => identity_text(other, l),
            };
            let row = format!(
                "{} — {state} · {identity}\n",
                bounded_prefix(m.module.file_name(), 128)
            );
            let remaining = TOOLTIP_TEXT_BYTES.saturating_sub(text.len());
            text.push_str(bounded_prefix(&row, remaining));
            if remaining < row.len() {
                break;
            }
        }
        Some(text)
    }

    /// Полные сведения форматируются только по явному копированию.
    fn modules_full_text(&self) -> Option<String> {
        let s = self.symbols.as_ref()?;
        let modules = s.modules();
        if modules.is_empty() {
            return None;
        }
        let l = self.lang();
        let mut t = String::new();
        for m in &modules {
            let (state, _) = module_state_text(&m.state, l);
            t.push_str(&format!(
                "{} — {state} · {}\n",
                m.module.file_name(),
                identity_text(&m.module.identity, l)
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
            .id(egui::Id::unique("prof-viewer-symbol-paths"))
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

    #[cfg(windows)]
    fn lobby_state(&self) -> Option<LobbyState<'_>> {
        let server = self.server.as_ref().map(|server| ServerHealth {
            live: server
                .sessions()
                .iter()
                .filter(|s| s.status() == prof_shm::SessionStatus::Streaming)
                .count(),
            failure: server.failure(),
            fault: server.last_fault(),
        });
        choose_lobby_state(self.starting.is_some(), self.lobby_error.as_ref(), server)
    }

    #[cfg(not(windows))]
    fn lobby_state(&self) -> Option<LobbyState<'_>> {
        self.lobby_error.as_ref().map(LobbyState::NotStarted)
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
            if self.pending_release.is_some()
                || !self.releases.as_ref().is_some_and(ReleaseQueue::can_accept)
            {
                self.notify(
                    tr!(
                        self.lang(),
                        "Освобождаем предыдущие вкладки; повторите закрытие позже",
                        "Previous tabs are retiring; retry closing shortly"
                    )
                    .into(),
                );
                continue;
            }
            if let Some(tab) = self.tabs.remove(id) {
                tab.shown.store(false, Ordering::Relaxed);
                #[cfg(windows)]
                if let Source::Session(s) = &tab.source {
                    s.live().set_on_change(None);
                }
                if let Some(ticket) = self.baseline_tickets.remove(&id) {
                    self.io.cancel(ticket);
                }
                let retired = RetiredTab {
                    tab,
                    #[cfg(windows)]
                    server: self.server.clone(),
                };
                if let Some(queue) = &self.releases {
                    self.pending_release = queue.submit(retired).err();
                } else {
                    self.pending_release = Some(retired);
                }
            }
        }
        mark_shown(&mut self.tabs);
        let Some(active) = self.tabs.active() else {
            let l = self.lang();
            // Без лобби приложение само не появится: сказать почему.
            let down = match self.lobby_state() {
                #[cfg(windows)]
                Some(LobbyState::Running { .. }) => None,
                state => state.map(|state| state.text(&self.lobby, l, HEADER_TEXT_BYTES)),
            };
            let hint = match down {
                Some(down) => format!(
                    "{}\n{down}\n{}",
                    tr!(l, "Нет вкладок.", "No tabs."),
                    tr!(
                        l,
                        "Файл .prof можно открыть и сейчас: «Открыть…».",
                        "A .prof file can be opened now: “Open…”."
                    )
                ),
                None => format!(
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
                ),
            };
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new(hint).color(self.theme.text_weak));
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
                    tab.state.set_paused(s.live().is_paused());
                    let stats = s.stats();
                    let l = self.settings.language;
                    ui.horizontal_wrapped(|ui| {
                        let delivery = if s.status() != prof_shm::SessionStatus::Streaming {
                            tr!(
                                l,
                                "Сессия завершена; история сохранена",
                                "Session ended; history retained"
                            )
                        } else if stats.backlog_done {
                            tr!(
                                l,
                                "История догружена; идёт живой поток",
                                "Backlog delivered; live streaming"
                            )
                        } else {
                            tr!(
                                l,
                                "Догружаем историю до подключения…",
                                "Receiving pre-connection history…"
                            )
                        };
                        ui.label(delivery);
                        if stats.lost_messages > 0 || stats.dropped_blocks > 0 {
                            ui.label(
                                RichText::new(format!(
                                    "{}: {} / {} · {} {}",
                                    tr!(l, "Потери сообщений / блоков", "Lost messages / blocks"),
                                    stats.lost_messages,
                                    stats.dropped_blocks,
                                    stats.dropped_bytes,
                                    tr!(l, "байт", "bytes")
                                ))
                                .color(theme.msg_warn),
                            );
                        }
                    });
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
                tab.workspace.open_view(ProfView::Source, &mut tab.state);
            }
            let source_kind = match &tab.source {
                Source::File(_) => SourceKind::File,
                #[cfg(windows)]
                Source::Session(session)
                    if session.status() == prof_shm::SessionStatus::Streaming =>
                {
                    SourceKind::Live
                }
                #[cfg(windows)]
                Source::Session(_) => SourceKind::External,
            };
            let description = tab.workspace.source();
            if description.id != Id::unique(active)
                || description.kind != source_kind
                || description.label != tab.title
            {
                tab.workspace
                    .set_source(SourceInfo::new(active, tab.title.clone(), source_kind));
            }
            let ev = prof_workspace(
                ui,
                Id::unique(("prof-viewer-panel", active)),
                &capture,
                &tab.config,
                theme,
                &mut tab.state,
                &mut tab.workspace,
                None,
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
                let l = self.lang();
                self.status = format!(
                    "{}: {}",
                    tr!(l, "команда не отправлена", "command not sent"),
                    shm_error_text(&e, l)
                );
            }
        }
        if let Some(jump) = &ev.source_jump {
            let (template, jump, lang) =
                (self.settings.ide_command.clone(), jump.clone(), self.lang());
            let job =
                move || settings::open_in_ide(&template, &jump.file, jump.line, jump.column, lang);
            if let Err(e) = self.ide.launch(ctx, job) {
                self.status = format!("IDE: {e}");
            }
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
    /// Проверочный снимок: в свой срок — запрос вьюпорту; PNG и выход —
    /// в обратном вызове снимка.
    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some((path, at)) = self.screenshot.clone() else {
            return;
        };
        let now = ctx.input(|i| i.time);
        if !self.screenshot_requested && now >= at {
            self.screenshot_requested = true;
            let done = ctx.clone();
            ctx.request_screenshot(move |image| {
                let [w, h] = image.resolution();
                let rgba: Vec<u8> = image.pixels().iter().flat_map(|c| c.to_array()).collect();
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
                done.send_viewport_cmd(egui::ViewportCommand::Close);
                done.request_repaint();
            });
        } else if !self.screenshot_requested {
            ctx.request_repaint_after(Duration::from_secs_f64(at - now));
        }
    }
}

// Последние владельцы тяжёлых объектов не освобождаются в кадре
// закрытия окна. Финальный пакет имеет отдельное место в очереди.
impl Drop for Viewer {
    fn drop(&mut self) {
        self.io.set_on_done(None);
        for (_, tab) in self.tabs.iter_mut() {
            tab.shown.store(false, Ordering::Relaxed);
            #[cfg(windows)]
            if let Source::Session(session) = &tab.source {
                session.live().set_on_change(None);
            }
        }
        #[cfg(windows)]
        let server = self.server.take();
        // Запуск лобби не ждём. Готовый, но не принятый сервер освободится
        // вместе с каналом, тоже в фоне.
        #[cfg(windows)]
        let starting = self.starting.take();
        #[cfg(windows)]
        if let Some(server) = &server {
            server.set_on_change(None);
        }
        let tabs = std::mem::replace(&mut self.tabs, TabControl::new("retired-viewer-tabs"));
        #[cfg(windows)]
        let values = (
            server,
            starting,
            tabs,
            self.symbols.take(),
            self.pending_symbols.take(),
            self.pending_release.take(),
        );
        #[cfg(not(windows))]
        let values = (
            tabs,
            self.symbols.take(),
            self.pending_symbols.take(),
            self.pending_release.take(),
        );
        if let Some(queue) = &self.releases {
            queue.close_with(values);
        } else {
            drop_in_background(values);
        }
    }
}

impl egui_host::HostApp for Viewer {
    type Msg = ();

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut egui_host::Frame) {
        // Вьюер, собранный с `prof-alloc` (например, чтобы профилировать
        // его самого), не пишет свой кадр в учёт памяти.
        let _quiet = prof_core::mem::quiet();
        // Окно без системных декораций: заголовок и края — `egui_host::chrome`.
        let window_rect = ui.max_rect();
        let style = ChromeStyle::from_visuals(ui.visuals());
        let l = self.lang();
        egui::Panel::top("titlebar")
            .frame(egui::Frame::NONE)
            .show_separator_line(false)
            .show(ui, |ui| {
                let bar = TitleBar {
                    labels: ChromeLabels {
                        minimize: tr!(l, "Свернуть", "Minimize"),
                        maximize: tr!(l, "Развернуть", "Maximize"),
                        restore: tr!(l, "Восстановить", "Restore"),
                        close: tr!(l, "Закрыть", "Close"),
                    },
                    ..TitleBar::new("prof-viewer", &style)
                };
                egui_host::chrome::title_bar(ui, frame, &bar);
            });
        self.frame_ui(ui);
        egui_host::chrome::resize_zones(ui, frame, window_rect, &style);
    }
}

impl Viewer {
    /// Содержимое окна под заголовком.
    fn frame_ui(&mut self, ui: &mut egui::Ui) {
        self.screenshot(&ui.ctx().clone());
        self.poll_done();
        #[cfg(windows)]
        self.poll_lobby();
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
    // Значки «удалить» и стрелки правила путей — из egui-icons.
    egui_icons::install(ui.ctx());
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
                    "сборка с другой машины: префикс пути в символах заменяется каталогом здесь",
                    "a build from another machine: a path prefix in the symbols maps to a directory here"
                ))
                .weak(),
            );
            let mut remove = None;
            for (i, (from, to)) in draft.source_map.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(from).desired_width(280.0).hint_text("C:\\agent\\build"));
                    ui.label(ICON_ARROW_FORWARD.rich_text());
                    ui.add(egui::TextEdit::singleline(to).desired_width(280.0).hint_text("D:\\src"));
                    if remove_button(ui, l).clicked() {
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

/// Кнопка «удалить строку»: значок egui-icons, имя для экранного диктора и
/// подсказка — словом.
fn remove_button(ui: &mut egui::Ui, l: Lang) -> egui::Response {
    let label = tr!(l, "Удалить", "Remove");
    let r = ui.small_button(ICON_CLOSE.rich_text());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    r.on_hover_text(label)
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
                if remove_button(ui, l).clicked() {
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

fn main() -> Result<(), String> {
    let (lobby, files) = args();
    // egui-host: wgpu (DX12 → WARP), событийный темп кадров. `run`
    // возвращается в main — нужно для drain принятых записей и BYE сессий.
    let host = egui_host::Host::<()>::new().map_err(|e| e.to_string())?;
    let config = egui_host::HostConfig::new("prof-viewer")
        .size(egui::vec2(1440.0, 900.0))
        .min_size(egui::vec2(640.0, 400.0));
    let shutdown = ViewerShutdown::default();
    let services = shutdown.clone();
    // `run` возвращает приложение: освободить Viewer до `shutdown.wait()` —
    // его сервисы (I/O, запись настроек, сессии) завершаются по его Drop.
    let result = host
        .run(config, move |cc| {
            let mut viewer = Viewer::new(cc.egui_ctx, lobby, files);
            viewer.register_shutdown(services);
            viewer
        })
        .map(drop)
        .map_err(|e| e.to_string());
    // К этому моменту event loop закрыт: fsync/commit не задерживают кадр.
    // Принудительное завершение процесса этой гарантии не предоставляет.
    shutdown.wait();
    result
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

    fn wait_settings(viewer: &mut Viewer) {
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while viewer
            .settings_writer
            .as_ref()
            .is_some_and(|writer| writer.busy())
        {
            viewer.poll_settings();
            assert!(
                std::time::Instant::now() < until,
                "запись настроек не завершилась"
            );
            // Сон, а не yield: под полной загрузкой yield-цикл отнимает
            // процессор у фонового потока, которого ждёт.
            std::thread::sleep(Duration::from_millis(1));
        }
        viewer.poll_settings();
    }

    fn wait_io(viewer: &mut Viewer) {
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while viewer.io.busy() > 0 {
            viewer.poll_done();
            assert!(std::time::Instant::now() < until, "I/O не завершился");
            // Сон, а не yield: под полной загрузкой yield-цикл отнимает
            // процессор у фонового потока, которого ждёт.
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[cfg(windows)]
    fn wait_lobby(viewer: &mut Viewer) {
        let until = std::time::Instant::now() + Duration::from_secs(20);
        while viewer.starting.is_some() {
            viewer.poll_lobby();
            assert!(std::time::Instant::now() < until, "лобби не запустилось");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[cfg(windows)]
    #[test]
    fn session_end_is_told_from_a_crash() {
        use prof_shm::SessionStatus;
        assert_eq!(
            session_tab_status(SessionStatus::Streaming),
            TabStatus::Active
        );
        assert_eq!(
            session_tab_status(SessionStatus::Exited),
            TabStatus::Inactive
        );
        assert_eq!(session_tab_status(SessionStatus::Crashed), TabStatus::Error);
    }

    #[cfg(windows)]
    #[test]
    fn lobby_errors_are_explained_in_both_languages() {
        use prof_shm::ShmError as E;
        const NO_RESOURCES: i32 = -1_073_741_670; // 0xC000009A
        let errors = [
            E::NameCollision,
            E::SecurityMismatch,
            E::VersionMismatch,
            E::Untrusted,
            E::ObjectTypeMismatch,
            E::NameTooLong,
            E::Allocation,
            E::KernelCall {
                status: NO_RESOURCES,
            },
            E::InvalidConfig,
        ];
        for l in [Lang::Ru, Lang::En] {
            let texts: std::collections::HashSet<_> =
                errors.iter().map(|e| shm_error_text(e, l)).collect();
            assert_eq!(texts.len(), errors.len(), "у каждой ошибки своя строка");
            for text in &texts {
                assert_eq!(lang::no_cyrillic(text), l == Lang::En, "{text}");
            }
        }
        // Причина отказа рабочего потока, а не «отказал рабочий поток».
        let failed = E::WorkerFailed(Arc::new(E::KernelCall {
            status: NO_RESOURCES,
        }));
        assert!(shm_error_text(&failed, Lang::En).contains("0xc000009a"));
    }

    #[cfg(windows)]
    #[test]
    fn a_bad_lobby_name_is_explained() {
        let bad = tr!(Lang::En, "недопустимое имя", "invalid name");
        for name in ["", "prof-viewer-bad\\", "prof-viewer\0bad"] {
            let error = prof_shm::ShmServer::start(name).unwrap_err();
            let text = shm_error_text(&error, Lang::En);
            assert!(text.contains(bad), "{name:?}: {text}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_worst_lobby_state_is_shown() {
        use prof_shm::ShmError as E;
        let health = |failed: bool, faulted: bool| {
            Some(ServerHealth {
                live: 2,
                failure: failed.then(|| Arc::new(E::Allocation)),
                fault: faulted.then(|| Arc::new(E::InvalidConfig)),
            })
        };
        let error = LobbyError::Shm(E::NameCollision);
        assert!(choose_lobby_state(false, None, None).is_none());
        assert!(matches!(
            choose_lobby_state(true, Some(&error), None),
            Some(LobbyState::Starting)
        ));
        assert!(matches!(
            choose_lobby_state(false, Some(&error), None),
            Some(LobbyState::NotStarted(_))
        ));
        assert!(matches!(
            choose_lobby_state(false, None, health(false, false)),
            Some(LobbyState::Running {
                live: 2,
                fault: None
            })
        ));
        assert!(matches!(
            choose_lobby_state(false, None, health(false, true)),
            Some(LobbyState::Running { fault: Some(_), .. })
        ));
        let dead = choose_lobby_state(false, None, health(true, true));
        assert!(
            matches!(dead, Some(LobbyState::Failed(e)) if matches!(*e, E::Allocation)),
            "остановка важнее пережитого отказа"
        );
    }

    /// Кадр после запуска обязан застать итог в канале: другого не будет.
    #[cfg(windows)]
    #[test]
    fn the_window_wakes_after_a_start_and_after_a_panic() {
        use std::sync::mpsc::TryRecvError;
        let start = |panics: bool| {
            // Поток запуска стоит в обработчике кадра, пока тест смотрит в канал.
            let (woken_tx, woken) = channel::<()>();
            let (seen, gate) = channel::<()>();
            let gate = Mutex::new(gate);
            let ctx = egui::Context::default();
            ctx.set_request_repaint_callback(move |_| {
                let _ = woken_tx.send(());
                let _ = gate.lock().unwrap().recv_timeout(Duration::from_secs(10));
            });
            let lobby = format!("prof-viewer-wake-{}", std::process::id());
            let started = spawn_lobby(&ctx, move || {
                assert!(!panics, "проверка: запуск оборвался");
                prof_shm::ShmServer::start(&lobby)
            })
            .unwrap();
            woken
                .recv_timeout(Duration::from_secs(20))
                .expect("окно разбужено");
            let result = started.try_recv();
            seen.send(()).unwrap();
            (started, result)
        };
        let (_, started) = start(false);
        assert!(matches!(started, Ok(Ok(_))), "сервер уже в канале");
        drop(started);

        let (started, result) = start(true);
        assert!(matches!(result, Err(TryRecvError::Disconnected)));
        let mut viewer = Viewer::new(
            &egui::Context::default(),
            format!("prof-viewer-panic-{}", std::process::id()),
            Vec::new(),
        );
        viewer.starting = Some(started);
        viewer.poll_lobby();
        assert!(matches!(viewer.lobby_error, Some(LobbyError::Text(_))));
    }

    #[cfg(windows)]
    #[test]
    fn a_dead_lobby_is_told_from_one_that_survived_a_fault() {
        use prof_shm::ShmError as E;
        let theme = ProfTheme::dark();
        let works = LobbyState::Running {
            live: 0,
            fault: None,
        };
        let survived = LobbyState::Running {
            live: 3,
            fault: Some(Arc::new(E::Allocation)),
        };
        let dead = LobbyState::Failed(Arc::new(E::Allocation));
        for l in [Lang::Ru, Lang::En] {
            let why = shm_error_text(&E::Allocation, l);
            let restart = tr!(l, "перезапустите вьюер", "restart the viewer");
            let text = |state: &LobbyState<'_>| state.text("lobby", l, usize::MAX);
            assert!(!text(&works).contains(&why));
            assert!(text(&survived).contains(&why) && text(&survived).contains(" 3 "));
            assert!(!text(&survived).contains(restart));
            assert!(text(&dead).contains(&why) && text(&dead).contains(restart));
        }
        assert_eq!(works.color(&theme), theme.text_weak);
        assert_eq!(survived.color(&theme), theme.msg_warn);
        assert_eq!(dead.color(&theme), theme.msg_error);
    }

    #[cfg(windows)]
    #[test]
    fn a_taken_lobby_is_shown_in_the_window() {
        use egui_test_rig::Rig;
        let lobby = format!("prof-viewer-taken-{}", std::process::id());
        let _other = prof_shm::ShmServer::start(&lobby).unwrap();
        let rig = Rig::new([1200.0, 480.0]).warmed_up();
        let mut viewer = Viewer::new(rig.ctx(), lobby, Vec::new());
        wait_lobby(&mut viewer);
        assert!(viewer.server.is_none());
        for l in [Lang::Ru, Lang::En] {
            viewer.settings.language = l;
            let why = shm_error_text(&prof_shm::ShmError::NameCollision, l);
            let top = rig.frame(vec![], |ui| viewer.top_bar(ui));
            assert!(top.texts().iter().any(|t| t.contains(&why)));
            let body = rig.frame(vec![], |ui| viewer.body(ui));
            assert!(body.texts().iter().any(|t| t.contains(&why)));
        }
    }

    #[cfg(windows)]
    #[test]
    fn retry_starts_the_lobby_once_the_name_is_free() {
        use egui_test_rig::{Rig, ev};
        let lobby = format!("prof-viewer-retry-{}", std::process::id());
        let other = prof_shm::ShmServer::start(&lobby).unwrap();
        let rig = Rig::new([1200.0, 480.0]).warmed_up();
        let mut viewer = Viewer::new(rig.ctx(), lobby, Vec::new());
        viewer.settings.language = Lang::En;
        wait_lobby(&mut viewer);
        assert!(viewer.server.is_none());

        drop(other);
        let button = rig
            .frame(vec![], |ui| viewer.top_bar(ui))
            .find_text("Retry")
            .expect("кнопка есть после неудачного запуска");
        rig.frame(
            ev::click(button.pos + egui::vec2(4.0, 4.0), egui::Modifiers::NONE),
            |ui| viewer.top_bar(ui),
        );
        assert!(viewer.starting.is_some(), "щелчок запускает лобби");
        wait_lobby(&mut viewer);
        assert!(viewer.lobby_error.is_none());
        assert!(matches!(
            viewer.lobby_state(),
            Some(LobbyState::Running { .. })
        ));
        let bar = rig.frame(vec![], |ui| viewer.top_bar(ui));
        assert!(bar.find_text("Retry").is_none(), "повторять больше нечего");
    }

    #[cfg(windows)]
    #[test]
    fn a_second_click_does_not_start_a_second_lobby() {
        let ctx = egui::Context::default();
        let lobby = format!("prof-viewer-double-{}", std::process::id());
        let mut viewer = Viewer::new(&ctx, lobby, Vec::new());
        wait_lobby(&mut viewer);
        viewer.server = None;
        // Первый запуск узнаётся по ошибке, которой настоящий не вернёт.
        let (go, gate) = channel::<()>();
        viewer.starting = Some(
            spawn_lobby(&ctx, move || {
                let _ = gate.recv_timeout(Duration::from_secs(10));
                Err(prof_shm::ShmError::Cancelled)
            })
            .unwrap(),
        );
        viewer.start_server(&ctx);
        go.send(()).unwrap();
        wait_lobby(&mut viewer);
        assert!(viewer.server.is_none(), "запустился второй сервер");
        assert!(matches!(
            viewer.lobby_error,
            Some(LobbyError::Shm(prof_shm::ShmError::Cancelled))
        ));
    }

    #[cfg(windows)]
    #[test]
    fn closing_during_the_start_does_not_wait_and_leaves_no_lobby() {
        let ctx = egui::Context::default();
        let lobby = format!("prof-viewer-closing-{}", std::process::id());
        let mut viewer = Viewer::new(&ctx, format!("{lobby}-own"), Vec::new());
        let (go, gate) = channel::<()>();
        let (started_tx, started) = channel();
        let name = lobby.clone();
        viewer.starting = Some(
            spawn_lobby(&ctx, move || {
                // Срок — чтобы ждущее закрытие провалило тест, а не повисло.
                let _ = gate.recv_timeout(Duration::from_secs(10));
                let server = prof_shm::ShmServer::start(&name);
                started_tx.send(server.is_ok()).unwrap();
                server
            })
            .unwrap(),
        );
        viewer.poll_lobby();
        assert!(matches!(viewer.lobby_state(), Some(LobbyState::Starting)));

        let shutdown = ViewerShutdown::default();
        viewer.register_shutdown(shutdown.clone());
        drop(viewer);
        shutdown.wait();
        assert!(started.try_recv().is_err(), "закрытие ждало запуска");

        // Опоздавший сервер никому не нужен: имя снова свободно.
        go.send(()).unwrap();
        assert!(started.recv_timeout(Duration::from_secs(20)).unwrap());
        let until = std::time::Instant::now() + Duration::from_secs(20);
        while let Err(e) = prof_shm::ShmServer::start(&lobby) {
            assert!(matches!(e, prof_shm::ShmError::NameCollision), "{e}");
            assert!(std::time::Instant::now() < until, "сервер остался");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn large_unicode_header_is_bounded_and_full_text_remains_copyable() {
        use egui_test_rig::{Rig, ev};
        let rig = Rig::new([620.0, 480.0]).warmed_up();
        let message = "🦀Ж".repeat(50_000);
        let mut viewer = Viewer::new(
            rig.ctx(),
            format!("header-{}", std::process::id()),
            Vec::new(),
        );
        viewer.settings.language = Lang::En;
        viewer.status = message.clone();
        viewer.lobby = message.clone();
        #[cfg(windows)]
        {
            viewer.starting = None;
        }
        viewer.lobby_error = Some(LobbyError::Text(message.clone()));
        viewer.notifications.push_back(message.clone());
        let mut height = 0.0;
        let header = rig.frame(vec![], |ui| {
            let start = ui.cursor().top();
            viewer.top_bar(ui);
            height = ui.cursor().top() - start;
        });
        assert!(
            height.is_finite() && height < 160.0,
            "header height {height}"
        );
        assert!(
            header
                .texts()
                .iter()
                .all(|text| text.len() <= TOOLTIP_TEXT_BYTES)
        );
        assert_eq!(viewer.status, message);
        assert_eq!(viewer.notifications.back(), Some(&message));
        drop(viewer);

        // Проверяется реальная команда UI, а не только helper среза.
        let rig = Rig::new([620.0, 480.0]).warmed_up();
        let draw = |ui: &mut egui::Ui| {
            message_label(ui, &message, egui::Color32::WHITE, Lang::En, || {
                message.clone()
            });
        };
        let output = rig.frame(vec![], draw);
        let hit = output
            .find_text(bounded_prefix(&message, HEADER_TEXT_BYTES))
            .unwrap();
        let point = hit.pos + egui::vec2(8.0, 5.0);
        let opened = rig.frame(ev::right_click(point, egui::Modifiers::NONE), draw);
        let menu = opened
            .find_text("Copy full text")
            .unwrap_or_else(|| rig.frame(vec![], draw).find_text("Copy full text").unwrap());
        let copied = rig.frame(
            ev::click(menu.pos + egui::vec2(8.0, 5.0), egui::Modifiers::NONE),
            draw,
        );
        assert!(
            copied.platform_output.commands.iter().any(|command| {
                matches!(command, egui::OutputCommand::CopyText(text) if text == &message)
            }),
            "полный текст сохранён для явного копирования"
        );
    }

    #[test]
    fn shutdown_drains_the_final_release_batch_after_the_window_closes() {
        struct Slow(std::sync::mpsc::Receiver<()>, Sender<()>);
        impl Drop for Slow {
            fn drop(&mut self) {
                self.1.send(()).unwrap();
                self.0.recv_timeout(Duration::from_secs(10)).unwrap();
            }
        }
        let queue = ReleaseQueue::new(&egui::Context::default()).unwrap();
        let shutdown = queue.shutdown_handle();
        let (release, blocked) = channel();
        let (entered_tx, entered) = channel();
        queue.close_with(Slow(blocked, entered_tx));
        drop(queue);
        entered.recv_timeout(Duration::from_secs(10)).unwrap();
        let (finished_tx, finished) = channel();
        let waiter = std::thread::spawn(move || {
            shutdown.wait();
            finished_tx.send(()).unwrap();
        });
        let finished_too_early = finished
            .recv_timeout(std::time::Duration::from_millis(100))
            .is_ok();
        release.send(()).unwrap();
        if !finished_too_early {
            finished.recv_timeout(Duration::from_secs(10)).unwrap();
        }
        waiter.join().unwrap();
        assert!(!finished_too_early);
    }

    #[test]
    fn release_queue_is_bounded_and_slow_drop_does_not_hold_the_caller() {
        struct Slow(std::sync::mpsc::Receiver<()>, Sender<()>);
        impl Drop for Slow {
            fn drop(&mut self) {
                self.1.send(()).unwrap();
                self.0.recv().unwrap();
            }
        }
        struct Finished(Sender<()>);
        impl Drop for Finished {
            fn drop(&mut self) {
                self.0.send(()).unwrap();
            }
        }
        let queue = ReleaseQueue::new(&egui::Context::default()).unwrap();
        let (release, blocked) = channel();
        let (entered_tx, entered) = channel();
        assert!(queue.submit(Slow(blocked, entered_tx)).is_ok());
        entered.recv_timeout(Duration::from_secs(10)).unwrap();
        for value in 0..63 {
            assert!(queue.submit(value).is_ok());
        }
        let (finished_tx, finished) = channel();
        assert!(queue.submit(Finished(finished_tx)).is_ok());
        assert!(!queue.can_accept());
        assert_eq!(
            queue.submit(999),
            Err(999),
            "нет потери владельца при saturation"
        );
        release.send(()).unwrap();
        finished.recv_timeout(Duration::from_secs(10)).unwrap();
    }

    #[test]
    fn replaced_baseline_is_retired_by_the_bounded_background_queue() {
        struct Slow(std::sync::mpsc::Receiver<()>, Sender<()>);
        impl Drop for Slow {
            fn drop(&mut self) {
                self.1.send(()).unwrap();
                self.0.recv().unwrap();
            }
        }
        struct Finished(Sender<()>);
        impl Drop for Finished {
            fn drop(&mut self) {
                self.0.send(()).unwrap();
            }
        }
        let dir = std::env::temp_dir().join(format!(
            "prof-viewer-retired-baseline-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("new.prof");
        let mut file = std::fs::File::create(&path).unwrap();
        prof_core::export::save_capture(&Capture::new(), &mut file).unwrap();
        drop(file);
        let mut viewer = Viewer::new(
            &egui::Context::default(),
            format!("retired-baseline-{}", std::process::id()),
            Vec::new(),
        );
        let old = Arc::new(Capture::new());
        let old_weak = Arc::downgrade(&old);
        let mut state = viewer.tab_state();
        let _ = state.replace_baseline(Some((old, "old".into())));
        let id = viewer.tabs.add(Tab::file(
            "target".into(),
            String::new(),
            Arc::new(Capture::new()),
            state,
        ));
        let (release, blocked) = channel();
        let (entered_tx, entered) = channel();
        let queue = viewer.releases.as_ref().unwrap();
        assert!(queue.submit(Slow(blocked, entered_tx)).is_ok());
        entered.recv_timeout(Duration::from_secs(10)).unwrap();
        viewer.load(path, Purpose::Baseline(id));
        wait_io(&mut viewer);
        assert!(
            old_weak.upgrade().is_some(),
            "UI не отпускает последний Arc старой базы"
        );
        let (finished_tx, finished) = channel();
        assert!(
            viewer
                .releases
                .as_ref()
                .unwrap()
                .submit(Finished(finished_tx))
                .is_ok()
        );
        release.send(()).unwrap();
        finished.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(
            old_weak.upgrade().is_none(),
            "база освобождена после фонового результата"
        );
        drop(viewer);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn newest_failed_baseline_keeps_the_previous_capture_and_stale_load_is_ignored() {
        let dir = std::env::temp_dir().join(format!("prof-viewer-baseline-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let valid = dir.join("valid.prof");
        let invalid = dir.join("invalid.prof");
        let mut file = std::fs::File::create(&valid).unwrap();
        prof_core::export::save_capture(&Capture::new(), &mut file).unwrap();
        drop(file);
        std::fs::write(&invalid, b"not a capture").unwrap();
        let mut viewer = Viewer::new(
            &egui::Context::default(),
            format!("baseline-{}", std::process::id()),
            Vec::new(),
        );
        let previous = Arc::new(Capture::new());
        let mut state = viewer.tab_state();
        let _ = state.replace_baseline(Some((Arc::clone(&previous), "previous".into())));
        let id = viewer.tabs.add(Tab::file(
            "target".into(),
            String::new(),
            Arc::new(Capture::new()),
            state,
        ));
        viewer.load(valid, Purpose::Baseline(id));
        viewer.load(invalid, Purpose::Baseline(id));
        wait_io(&mut viewer);
        let current = viewer.tabs.get(id).unwrap().state.baseline().unwrap();
        assert!(
            std::ptr::eq(current, previous.as_ref()),
            "ошибка latest не заменяет старую базу ранним результатом"
        );
        assert!(
            viewer
                .notifications
                .iter()
                .any(|text| text.contains("invalid.prof"))
        );
        drop(viewer);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn operation_journal_keeps_an_error_after_a_success_in_the_same_delivery() {
        let dir = std::env::temp_dir().join(format!("prof-viewer-journal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let valid = dir.join("valid.prof");
        let missing = dir.join("missing.prof");
        let mut file = std::fs::File::create(&valid).unwrap();
        prof_core::export::save_capture(&Capture::new(), &mut file).unwrap();
        drop(file);
        let mut viewer = Viewer::new(
            &egui::Context::default(),
            format!("journal-{}", std::process::id()),
            Vec::new(),
        );
        let (ready_tx, ready) = channel();
        viewer.io.set_on_done(Some(Arc::new(move || {
            let _ = ready_tx.send(());
        })));
        viewer.load(missing, Purpose::Open);
        viewer.load(valid, Purpose::Open);
        ready.recv_timeout(Duration::from_secs(10)).unwrap();
        ready.recv_timeout(Duration::from_secs(10)).unwrap();
        viewer.poll_done();
        assert_eq!(viewer.io.busy(), 0);
        assert_eq!(viewer.tabs.iter().count(), 1);
        assert!(
            viewer
                .notifications
                .iter()
                .any(|text| text.contains("missing.prof"))
        );
        assert!(
            viewer
                .notifications
                .iter()
                .any(|text| text.contains("valid.prof"))
        );
        drop(viewer);
        let _ = std::fs::remove_dir_all(dir);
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
        let mut v = Viewer::new(
            &ctx,
            format!("prof-viewer-test-lobby-{}", std::process::id()),
            Vec::new(),
        );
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
            // Сон, а не yield: под полной загрузкой yield-цикл отнимает
            // процессор у фонового потока, которого ждёт.
            std::thread::sleep(Duration::from_millis(1));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Диалог «Пути символов»: «+» добавляет каталог, «Удалить» (значок) убирает правило,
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
        // «Удалить» у правила путей (первый — у каталога, второй — у правила).
        let x: Vec<_> = out
            .text_hits()
            .into_iter()
            .filter(|h| h.text == ICON_CLOSE.codepoint)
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
        let mut v = Viewer::new(
            &ctx,
            format!("prof-viewer-test-lobby-lang-{}", std::process::id()),
            Vec::new(),
        );
        v.settings_path = dir.join("settings.txt");
        v.settings_error = None;
        // Язык из настроек пользователя может быть любым: сперва — русский.
        v.set_lang(Lang::Ru);
        assert_eq!(v.theme.strings, egui_prof::ProfStrings::ru());
        v.set_lang(Lang::En);
        assert_eq!(v.theme.strings, egui_prof::ProfStrings::en());
        wait_settings(&mut v);
        assert_eq!(Settings::load(&v.settings_path).unwrap().language, Lang::En);
        // Смена пакета тем язык не сбрасывает (мост строки не трогает).
        let pack = *egui_theme_kit::packs()
            .iter()
            .find(|p| p.id != v.active.id())
            .expect("в сборке больше одного пака");
        v.set_pack(&ctx, pack);
        assert_eq!(v.theme.strings, egui_prof::ProfStrings::en());
        wait_settings(&mut v);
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
        let mut v = Viewer::new(
            &ctx,
            format!("prof-viewer-test-lobby-io-{}", std::process::id()),
            Vec::new(),
        );
        let before = repaints.load(Ordering::Relaxed);
        v.load(file.clone(), Purpose::Open);
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while v.io.busy() > 0 {
            if repaints.load(Ordering::Relaxed) > before {
                v.poll_done();
            }
            assert!(std::time::Instant::now() < deadline, "итог не пришёл");
            // Сон, а не yield: под полной загрузкой yield-цикл отнимает
            // процессор у фонового потока, которого ждёт.
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(repaints.load(Ordering::Relaxed) > before, "кадр по событию");
        assert_eq!(v.tabs.iter().count(), 1, "{}", v.status);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
