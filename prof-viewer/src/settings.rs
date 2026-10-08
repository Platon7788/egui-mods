//! Настройки вьюера, которые переживают перезапуск: пути символов, кэш,
//! symbol server (выключен по умолчанию), переотображение путей
//! исходников, команда IDE, язык интерфейса (`language = ru|en`, по
//! умолчанию `ru`; неизвестное значение — `ru`), пак темы (`theme = <id>`
//! из `egui_theme_kit::packs()`; нет или неизвестен — пак по
//! умолчанию). Файл — простой текст
//! `ключ = значение`
//! (списки — повтором ключа), без сторонних форматов:
//!
//! ```text
//! symbol_path = D:\symbols
//! cache_dir = D:\symcache
//! use_env = true
//! symbol_server = false
//! server = https://msdl.microsoft.com/download/symbols
//! source_map = C:\agent\build => D:\src
//! ide_command = code -g {file}:{line}:{column}
//! language = en
//! theme = slate-rider
//! ```
//!
//! Где лежит — [`settings_path`]: `PROF_VIEWER_SETTINGS`, иначе каталог
//! настроек пользователя (`%APPDATA%\prof-viewer\settings.txt`,
//! `$XDG_CONFIG_HOME/prof-viewer/settings.txt`, `~/.config/…`).
//!
//! Запись атомарна: временный файл рядом, `sync`, переименование поверх.
//! Файл, который есть, но не читается (нет доступа, не UTF-8), не
//! подменяется молча умолчаниями: [`Settings::load`] возвращает ошибку,
//! вьюер показывает её, а перезапись по «Применить» сперва сохраняет
//! прежний файл рядом (`settings.txt.bak`, [`Settings::save_replacing`]).
//!
//! Переход в IDE ([`open_in_ide`]) — только к существующему обычному файлу
//! с абсолютным локальным путём; системная ассоциация — только для
//! расширений исходников из белого списка ([`SOURCE_EXTENSIONS`]): двойной
//! клик по кадру не должен запускать программу из чужих символов.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

/// Настройки не являются захватом: ограничиваем и чтение битого файла.
const MAX_SETTINGS_BYTES: u64 = 1 << 20;

use egui_prof::prof_symbols::SymbolConfig;

use crate::lang::Lang;
use crate::tr;

/// Разделитель пары переотображения путей.
const MAP_ARROW: &str = "=>";

/// Настройки вьюера.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Каталоги символов (PDB, symbol store, модули с другой машины).
    pub symbol_paths: Vec<String>,
    /// Локальный кэш символов (пусто — нет; с symbol server — каталог по
    /// умолчанию рядом с настройками).
    pub cache_dir: String,
    /// Локальные каталоги из `_NT_SYMBOL_PATH`.
    pub use_env: bool,
    /// Загружать PDB с symbol server (сеть). Выключено по умолчанию;
    /// работает только в сборке с фичей `symbol-server`.
    pub symbol_server: bool,
    /// Адреса symbol server.
    pub servers: Vec<String>,
    /// Переотображение префиксов путей исходников: `(с, на)`.
    pub source_map: Vec<(String, String)>,
    /// Команда IDE: `{file}`, `{line}`, `{column}`; пусто — открыть файл
    /// системной ассоциацией.
    pub ide_command: String,
    /// Язык интерфейса (вьюер и панель).
    pub language: Lang,
    /// Id пака темы (`egui_theme_kit::ThemePack::id`); пусто — по
    /// умолчанию.
    pub theme: String,
}

/// Файл настроек есть, но не прочитан ([`Settings::load`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// Не UTF-8.
    NotUtf8(PathBuf),
    /// Ошибка чтения (текст ОС).
    Io(PathBuf, String),
}

impl LoadError {
    /// Текст ошибки на языке `lang`.
    #[must_use]
    pub fn message(&self, lang: Lang) -> String {
        match self {
            Self::NotUtf8(p) => format!("{}: {}", p.display(), tr!(lang, "не UTF-8", "not UTF-8")),
            Self::Io(p, e) => format!("{}: {e}", p.display()),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            symbol_paths: Vec::new(),
            cache_dir: String::new(),
            use_env: true,
            symbol_server: false,
            servers: vec!["https://msdl.microsoft.com/download/symbols".to_owned()],
            source_map: Vec::new(),
            ide_command: String::new(),
            language: Lang::Ru,
            theme: String::new(),
        }
    }
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

impl Settings {
    /// Разобрать текст файла настроек (неизвестные ключи и пустые строки
    /// пропускаются; `#` — комментарий).
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut s = Self {
            servers: Vec::new(),
            ..Self::default()
        };
        let mut servers_seen = false;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            match key {
                "symbol_path" if !value.is_empty() => s.symbol_paths.push(value.to_owned()),
                "cache_dir" => value.clone_into(&mut s.cache_dir),
                "use_env" => s.use_env = parse_bool(value).unwrap_or(s.use_env),
                "symbol_server" => s.symbol_server = parse_bool(value).unwrap_or(false),
                "server" => {
                    servers_seen = true;
                    if !value.is_empty() {
                        s.servers.push(value.to_owned());
                    }
                }
                "source_map" => {
                    // Значение после первого `=` — «с => на».
                    if let Some((from, to)) = value.split_once(MAP_ARROW) {
                        let (from, to) = (from.trim(), to.trim());
                        if !from.is_empty() && !to.is_empty() {
                            s.source_map.push((from.to_owned(), to.to_owned()));
                        }
                    }
                }
                "ide_command" => value.clone_into(&mut s.ide_command),
                "language" => s.language = Lang::from_code(value).unwrap_or_default(),
                "theme" => value.clone_into(&mut s.theme),
                _ => {}
            }
        }
        if !servers_seen {
            s.servers = Self::default().servers;
        }
        s
    }

    /// Текст файла настроек.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = String::from("# prof-viewer: symbols, sources, IDE, language\n");
        for p in &self.symbol_paths {
            let _ = writeln!(out, "symbol_path = {p}");
        }
        let _ = writeln!(out, "cache_dir = {}", self.cache_dir);
        let _ = writeln!(out, "use_env = {}", self.use_env);
        let _ = writeln!(out, "symbol_server = {}", self.symbol_server);
        if self.servers.is_empty() {
            out.push_str("server =\n");
        }
        for s in &self.servers {
            let _ = writeln!(out, "server = {s}");
        }
        for (from, to) in &self.source_map {
            let _ = writeln!(out, "source_map = {from} {MAP_ARROW} {to}");
        }
        let _ = writeln!(out, "ide_command = {}", self.ide_command);
        let _ = writeln!(out, "language = {}", self.language.code());
        if !self.theme.is_empty() {
            let _ = writeln!(out, "theme = {}", self.theme);
        }
        out
    }

    /// Прочитать настройки: нет файла — по умолчанию.
    ///
    /// # Errors
    ///
    /// Файл есть, но не читается (доступ, не UTF-8) — текст ошибки. Такой
    /// файл нельзя молча затирать: см. [`Settings::save_replacing`].
    pub fn load(path: &Path) -> Result<Self, LoadError> {
        match read_settings(path) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(t) => Ok(Self::parse(&t)),
                Err(_) => Err(LoadError::NotUtf8(path.to_path_buf())),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(LoadError::Io(path.to_path_buf(), e.to_string())),
        }
    }

    /// Сохранить атомарно (каталог создаётся): временный файл рядом,
    /// `sync_all`, переименование поверх — оборванная запись не оставит
    /// полфайла.
    ///
    /// # Errors
    ///
    /// Ошибка записи.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        let text = self.to_text();
        if text.len() as u64 > MAX_SETTINGS_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "файл настроек превышает 1 МиБ",
            ));
        }
        egui_prof::write_atomically(path, |writer| writer.write_all(text.as_bytes()))
    }

    /// Сохранить поверх файла, который не прочитался ([`Settings::load`]
    /// вернул ошибку): прежний файл сперва копируется в `<файл>.bak`.
    /// Возвращает путь копии (`None` — прежнего файла нет).
    ///
    /// # Errors
    ///
    /// Копия или запись не удались (тогда прежний файл не тронут).
    pub fn save_replacing(&self, path: &Path) -> std::io::Result<Option<PathBuf>> {
        let bytes = match read_settings(path) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        let backed = if let Some(bytes) = bytes {
            let mut index = 0u64;
            let (bak, mut file) = loop {
                let suffix = if index == 0 {
                    ".bak".to_owned()
                } else {
                    format!(".bak.{index}")
                };
                let bak = sibling(path, &suffix);
                match std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&bak)
                {
                    Ok(file) => break (bak, file),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && index < 1_000 => {
                        index += 1;
                    }
                    Err(e) => return Err(e),
                }
            };
            if let Err(e) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
                drop(file);
                let _ = std::fs::remove_file(&bak);
                return Err(e);
            }
            Some(bak)
        } else {
            None
        };
        self.save(path)?;
        Ok(backed)
    }

    /// Убрать пустые записи списков (после правки в диалоге).
    #[must_use]
    pub fn cleaned(mut self) -> Self {
        self.symbol_paths.retain(|p| !p.trim().is_empty());
        for p in &mut self.symbol_paths {
            *p = p.trim().to_owned();
        }
        self.servers.retain(|p| !p.trim().is_empty());
        self.source_map
            .retain(|(a, b)| !a.trim().is_empty() && !b.trim().is_empty());
        self.cache_dir = self.cache_dir.trim().to_owned();
        self.ide_command = self.ide_command.trim().to_owned();
        self
    }

    /// Настройки символизатора. Сеть — только если включён symbol server
    /// (и собрано с фичей `symbol-server`); кэш тогда обязателен —
    /// `default_cache`, если свой не задан.
    #[must_use]
    pub fn symbol_config(&self, default_cache: &Path) -> SymbolConfig {
        let mut c = SymbolConfig::new();
        for p in &self.symbol_paths {
            c = c.with_search_path(p.trim());
        }
        if !self.cache_dir.trim().is_empty() {
            c = c.with_cache_dir(self.cache_dir.trim());
        }
        if self.use_env {
            c = c.with_env();
        }
        if self.symbol_server {
            if c.cache_dir.is_none() {
                c = c.with_cache_dir(default_cache);
            }
            for s in self.servers.iter().filter(|s| !s.trim().is_empty()) {
                c = c.with_server(s.trim());
            }
        }
        c
    }
}

fn read_settings(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read as _;
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() > MAX_SETTINGS_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "файл настроек превышает 1 МиБ",
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_SETTINGS_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_SETTINGS_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "файл настроек вырос сверх 1 МиБ",
        ));
    }
    Ok(bytes)
}

/// Результат записи конкретной ревизии настроек.
#[derive(Debug)]
pub struct Saved {
    pub revision: u64,
    pub path: PathBuf,
    pub result: Result<Option<PathBuf>, String>,
}

struct SaveRequest {
    revision: u64,
    path: PathBuf,
    settings: Settings,
    preserve_previous: bool,
}

#[derive(Default)]
struct SaveState {
    pending: Option<SaveRequest>,
    running: bool,
    done: std::collections::VecDeque<Saved>,
    closing: bool,
}

#[derive(Default)]
struct SaveShared {
    state: Mutex<SaveState>,
    changed: Condvar,
}

/// Один фоновый поток записи. Pending содержит только последнюю
/// ревизию; старый законченный результат не считается успехом новой.
/// Drop не ждёт fsync: поток дописывает последний принятый запрос.
pub struct SettingsWriter {
    shared: Arc<SaveShared>,
    revision: u64,
}

/// Main ждёт принятые записи после закрытия event loop; Drop handle не ждёт.
#[derive(Clone)]
pub struct SettingsShutdown(Arc<SaveShared>);
impl SettingsShutdown {
    pub fn wait(self) {
        let mut state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
        while !state.closing || state.running || state.pending.is_some() {
            state = self
                .0
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        for saved in state.done.drain(..) {
            if let Err(error) = saved.result {
                let _ = writeln!(
                    std::io::stderr(),
                    "prof-viewer settings shutdown: {}: {error}",
                    saved.path.display()
                );
            }
        }
    }
}

impl SettingsWriter {
    pub fn new(ctx: &egui::Context) -> std::io::Result<Self> {
        Self::with_write(ctx, |request| {
            if request.preserve_previous {
                request.settings.save_replacing(&request.path)
            } else {
                request.settings.save(&request.path).map(|()| None)
            }
            .map_err(|e| e.to_string())
        })
    }

    fn with_write(
        ctx: &egui::Context,
        write: impl Fn(&SaveRequest) -> Result<Option<PathBuf>, String> + Send + 'static,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(SaveShared::default());
        let worker = Arc::clone(&shared);
        let ctx = ctx.clone();
        prof_core::mem::spawn_internal(
            std::thread::Builder::new().name("prof-viewer-settings".into()),
            move || {
                loop {
                    let request = {
                        let mut state = worker.state.lock().unwrap_or_else(PoisonError::into_inner);
                        while state.pending.is_none() && !state.closing {
                            state = worker
                                .changed
                                .wait(state)
                                .unwrap_or_else(PoisonError::into_inner);
                        }
                        let Some(request) = state.pending.take() else {
                            break;
                        };
                        state.running = true;
                        request
                    };
                    let result =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| write(&request)))
                            .unwrap_or_else(|_| Err("паника фоновой записи настроек".into()));
                    let repaint = {
                        let mut state = worker.state.lock().unwrap_or_else(PoisonError::into_inner);
                        state.running = false;
                        // Только небольшие сообщения; огромные captures
                        // в этом журнале не удерживаются.
                        if state.done.len() == 32 {
                            state.done.pop_front();
                        }
                        state.done.push_back(Saved {
                            revision: request.revision,
                            path: request.path,
                            result,
                        });
                        !state.closing
                    };
                    if repaint {
                        ctx.request_repaint();
                    }
                    worker.changed.notify_all();
                }
            },
        )?;
        Ok(Self {
            shared,
            revision: 0,
        })
    }

    pub fn submit(&mut self, settings: Settings, path: PathBuf, preserve_previous: bool) -> u64 {
        self.revision = self.revision.saturating_add(1);
        let mut state = self
            .shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.pending = Some(SaveRequest {
            revision: self.revision,
            path,
            settings,
            preserve_previous,
        });
        drop(state);
        self.shared.changed.notify_one();
        self.revision
    }

    pub fn shutdown_handle(&self) -> SettingsShutdown {
        SettingsShutdown(Arc::clone(&self.shared))
    }

    pub fn take_done(&self) -> Vec<Saved> {
        self.shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .done
            .drain(..)
            .collect()
    }

    #[cfg(test)]
    pub fn busy(&self) -> bool {
        let state = self
            .shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.running || state.pending.is_some()
    }
}

impl Drop for SettingsWriter {
    fn drop(&mut self) {
        self.shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .closing = true;
        self.shared.changed.notify_all();
    }
}

/// Файл настроек (см. модуль).
#[must_use]
pub fn settings_path() -> PathBuf {
    if let Some(p) = std::env::var_os("PROF_VIEWER_SETTINGS") {
        return PathBuf::from(p);
    }
    config_dir().join("prof-viewer").join("settings.txt")
}

/// Каталог настроек пользователя.
fn config_dir() -> PathBuf {
    let var = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if cfg!(windows) {
        var("APPDATA").unwrap_or_else(std::env::temp_dir)
    } else {
        var("XDG_CONFIG_HOME")
            .or_else(|| var("HOME").map(|h| h.join(".config")))
            .unwrap_or_else(std::env::temp_dir)
    }
}

/// `path` с добавленным суффиксом имени (`settings.txt` → `settings.txt.bak`).
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path
        .file_name()
        .map(std::ffi::OsStr::to_os_string)
        .unwrap_or_default();
    name.push(suffix);
    path.with_file_name(name)
}

/// Кэш символов по умолчанию (для symbol server без своего кэша).
#[must_use]
pub fn default_cache_dir(settings: &Path) -> PathBuf {
    settings
        .parent()
        .map_or_else(std::env::temp_dir, Path::to_path_buf)
        .join("symcache")
}

/// Расширения исходников, которые можно открыть системной ассоциацией
/// (команда IDE не задана). Только то, что по умолчанию открывается
/// редактором: скрипты, которые ассоциация **исполняет** (`.py` — Python
/// launcher, `.js`/`.vbs`/`.wsf` — Windows Script Host, `.bat`/`.cmd`/
/// `.ps1`), `.exe`/`.lnk`/`.url` и прочее — нет: для них задайте команду
/// IDE.
pub const SOURCE_EXTENSIONS: &[&str] = &[
    "rs", "c", "cc", "cpp", "cxx", "c++", "h", "hh", "hpp", "hxx", "h++", "inl", "ipp", "tpp",
    "cs", "go", "zig", "d", "m", "mm", "swift", "java", "kt", "f", "f90", "asm", "s", "hlsl",
    "glsl", "wgsl",
];

/// Место, которое можно отдать внешней программе: абсолютный локальный
/// путь существующего обычного файла; не опция (`-…`), не сетевой путь
/// (UNC) и не устройство.
///
/// # Errors
///
/// Почему путь не годится.
pub fn check_jump_target(file: &str, lang: Lang) -> std::io::Result<PathBuf> {
    use std::io::{Error, ErrorKind};
    let bad = |m: &str| Error::new(ErrorKind::InvalidInput, format!("{m}: {file}"));
    if file.starts_with('-') {
        return Err(bad(tr!(
            lang,
            "путь похож на опцию",
            "path looks like an option"
        )));
    }
    let b = file.as_bytes();
    let sep = |c: u8| c == b'\\' || c == b'/';
    if b.len() >= 2 && sep(b[0]) && sep(b[1]) {
        return Err(bad(tr!(
            lang,
            "сетевой путь или устройство",
            "network path or device"
        )));
    }
    let path = PathBuf::from(file);
    if !path.is_absolute() {
        return Err(bad(tr!(lang, "путь не абсолютный", "path is not absolute")));
    }
    let meta = std::fs::metadata(&path)?;
    if !meta.is_file() {
        return Err(bad(tr!(lang, "не обычный файл", "not a regular file")));
    }
    Ok(path)
}

/// Аргументы команды IDE: шаблон разбит на слова (кавычки `"…"`
/// группируют), подстановки `{file}`, `{line}`, `{column}` (столбца нет —
/// 1). Пустой шаблон — `None` (системная ассоциация). Путь, начинающийся
/// с `-`, не подставляется (`Some(Err)`): в начале слова IDE прочла бы его
/// как опцию (VS Code `--extensionDevelopmentPath` исполняет код).
#[must_use]
pub fn ide_args(
    template: &str,
    file: &str,
    line: u32,
    column: Option<u32>,
    lang: Lang,
) -> Option<Result<Vec<String>, String>> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut any = false;
    for c in template.trim().chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    words.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        words.push(cur);
    }
    if words.is_empty() {
        return None;
    }
    if file.starts_with('-') {
        return Some(Err(format!(
            "{}: {file}",
            tr!(lang, "путь похож на опцию", "path looks like an option")
        )));
    }
    let line = line.max(1).to_string();
    let column = column.unwrap_or(1).max(1).to_string();
    Some(Ok(words
        .into_iter()
        .map(|w| {
            w.replace("{file}", file)
                .replace("{line}", &line)
                .replace("{column}", &column)
        })
        .collect()))
}

/// Открыть место в IDE (команда настроек) или файл системной
/// ассоциацией — только существующий локальный обычный файл
/// ([`check_jump_target`]); ассоциация — только для
/// [`SOURCE_EXTENSIONS`]. Процесс не ждём.
///
/// # Errors
///
/// Путь не годится, расширение не из списка, процесс не запустился.
pub fn open_in_ide(
    template: &str,
    file: &str,
    line: u32,
    column: Option<u32>,
    lang: Lang,
) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    let path = check_jump_target(file, lang)?;
    let mut cmd = match ide_args(template, file, line, column, lang) {
        Some(Ok(args)) => {
            let mut c = std::process::Command::new(&args[0]);
            c.args(&args[1..]);
            c
        }
        Some(Err(e)) => return Err(Error::new(ErrorKind::InvalidInput, e)),
        None => {
            if !is_source_file(&path) {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    format!(
                        "{} ({}); {}: {file}",
                        tr!(
                            lang,
                            "системная ассоциация — только для исходников",
                            "system association is for source files only"
                        ),
                        SOURCE_EXTENSIONS.join(", "),
                        tr!(lang, "задайте команду IDE", "set an IDE command")
                    ),
                ));
            }
            system_open(&path)
        }
    };
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.spawn().map(drop)
}

/// Расширение файла — из [`SOURCE_EXTENSIONS`] (без регистра).
#[must_use]
pub fn is_source_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| SOURCE_EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Открыть файл программой по умолчанию.
fn system_open(file: &Path) -> std::process::Command {
    let tool = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut c = std::process::Command::new(tool);
    c.arg(file);
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_every_field() {
        let s = Settings {
            symbol_paths: vec![r"D:\syms".into(), "/opt/syms".into()],
            cache_dir: r"D:\cache".into(),
            use_env: false,
            symbol_server: true,
            servers: vec!["https://a/s".into(), "https://b/s".into()],
            source_map: vec![(r"C:\agent\build".into(), r"D:\src".into())],
            ide_command: r#"code -g "{file}:{line}:{column}""#.into(),
            language: Lang::En,
            theme: "slate-rider".into(),
        };
        assert_eq!(Settings::parse(&s.to_text()), s);
        // Пустой список серверов тоже переживает сохранение.
        let s = Settings {
            servers: Vec::new(),
            ..Settings::default()
        };
        assert_eq!(Settings::parse(&s.to_text()), s);
    }

    #[test]
    fn language_defaults_to_russian_and_survives_saving() {
        assert_eq!(Settings::default().language, Lang::Ru);
        assert_eq!(Settings::parse("language = EN\n").language, Lang::En);
        assert_eq!(
            Settings::parse("language = de\n").language,
            Lang::Ru,
            "неизвестный — ru"
        );
        let s = Settings {
            language: Lang::En,
            ..Settings::default()
        };
        assert!(s.to_text().contains("language = en\n"));
        assert_eq!(Settings::parse(&s.to_text()), s);
    }

    #[test]
    fn defaults_are_local_only() {
        let s = Settings::parse("");
        assert_eq!(s, Settings::default());
        assert!(!s.symbol_server, "сеть выключена по умолчанию");
        let c = s.symbol_config(Path::new("C:/cache"));
        assert!(c.servers.is_empty() && c.cache_dir.is_none());
        // Мусор и комментарии не мешают.
        let s = Settings::parse("# x\nnonsense\nuse_env = maybe\nsource_map = a\nsymbol_path =\n");
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn symbol_server_needs_the_switch_and_gets_a_cache() {
        let mut s = Settings {
            symbol_paths: vec![" D:\\syms ".into()],
            use_env: false,
            ..Settings::default()
        };
        let c = s.symbol_config(Path::new("C:/def-cache"));
        assert_eq!(c.search_paths, vec![PathBuf::from("D:\\syms")]);
        assert!(c.servers.is_empty(), "без переключателя — без сети");
        s.symbol_server = true;
        let c = s.symbol_config(Path::new("C:/def-cache"));
        assert_eq!(
            c.servers,
            vec!["https://msdl.microsoft.com/download/symbols"]
        );
        assert_eq!(
            c.cache_dir,
            Some(PathBuf::from("C:/def-cache")),
            "кэш по умолчанию"
        );
        s.cache_dir = "E:/own".into();
        let c = s.symbol_config(Path::new("C:/def-cache"));
        assert_eq!(c.cache_dir, Some(PathBuf::from("E:/own")));
    }

    #[test]
    fn cleaned_drops_empty_rows_from_the_dialog() {
        let s = Settings {
            symbol_paths: vec![String::new(), " a ".into()],
            servers: vec![" ".into()],
            source_map: vec![("x".into(), String::new()), ("p".into(), "q".into())],
            ..Settings::default()
        }
        .cleaned();
        assert_eq!(s.symbol_paths, vec!["a"]);
        assert!(s.servers.is_empty());
        assert_eq!(s.source_map, vec![("p".into(), "q".into())]);
    }

    #[test]
    fn ide_template_substitutes_and_respects_quotes() {
        assert_eq!(
            ide_args("  ", "f.rs", 3, None, Lang::Ru),
            None,
            "пусто — ассоциация"
        );
        assert_eq!(
            ide_args(
                "code -g {file}:{line}:{column}",
                r"C:\a b\f.rs",
                12,
                Some(5),
                Lang::Ru
            )
            .unwrap()
            .unwrap(),
            vec!["code", "-g", r"C:\a b\f.rs:12:5"]
        );
        assert_eq!(
            ide_args(
                r#""C:\Program Files\IDE\ide.exe" --line {line} "{file}""#,
                "x.rs",
                0,
                None,
                Lang::Ru
            )
            .unwrap()
            .unwrap(),
            vec![r"C:\Program Files\IDE\ide.exe", "--line", "1", "x.rs"]
        );
        assert_eq!(
            ide_args(r#"ide "" {file}"#, "x.rs", 1, None, Lang::Ru)
                .unwrap()
                .unwrap(),
            vec!["ide", "", "x.rs"],
            "пустой аргумент в кавычках сохраняется"
        );
    }

    #[test]
    fn option_like_path_is_never_substituted() {
        let r = ide_args(
            "code -g {file}",
            "--extensionDevelopmentPath=C:/evil",
            1,
            None,
            Lang::Ru,
        )
        .unwrap();
        assert!(r.is_err(), "{r:?}");
        let e = open_in_ide("code -g {file}", "-x", 1, None, Lang::Ru).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput);
    }

    #[test]
    fn jump_target_must_be_an_existing_local_regular_file() {
        let dir = std::env::temp_dir().join(format!("prof-viewer-ide-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("tool.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        let src = dir.join("main.rs");
        std::fs::write(&src, b"fn main() {}").unwrap();
        // Отвергаются до запуска чего-либо.
        for bad in [
            r"\\server\share\a.rs".to_owned(),
            "//server/share/a.rs".to_owned(),
            "relative/a.rs".to_owned(),
            "-flag".to_owned(),
            dir.join("missing.rs").display().to_string(),
            dir.display().to_string(),
        ] {
            assert!(check_jump_target(&bad, Lang::Ru).is_err(), "{bad}");
        }
        let e = check_jump_target("relative/a.rs", Lang::En).unwrap_err();
        assert!(e.to_string().starts_with("path is not absolute"), "{e}");
        assert_eq!(
            check_jump_target(&src.display().to_string(), Lang::Ru).unwrap(),
            src
        );
        // Без команды IDE — ассоциация только для исходников: `.exe` не
        // запускается (ошибка до `spawn`).
        let e = open_in_ide("", &exe.display().to_string(), 1, None, Lang::Ru).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput, "{e}");
        for (f, ok) in [
            ("a.rs", true),
            ("a.CPP", true),
            ("a.hpp", true),
            ("a.py", false),
            ("a.js", false),
            ("a.bat", false),
            ("a.lnk", false),
            ("a.url", false),
            ("a", false),
        ] {
            assert_eq!(is_source_file(Path::new(f)), ok, "{f}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unreadable_settings_are_reported_and_backed_up_before_overwrite() {
        let dir = std::env::temp_dir().join(format!("prof-viewer-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.txt");
        // Не UTF-8: ошибка, а не молчаливые умолчания.
        std::fs::write(&path, b"symbol_path = D:/x\n\xFF\xFE").unwrap();
        let e = Settings::load(&path).unwrap_err();
        assert_eq!(e, LoadError::NotUtf8(path.clone()));
        assert!(e.message(Lang::Ru).contains("не UTF-8"));
        assert!(e.message(Lang::En).contains("not UTF-8"));
        // Перезапись сохраняет прежний файл рядом.
        let s = Settings::default();
        let bak = s.save_replacing(&path).unwrap().expect("копия");
        assert_eq!(bak, dir.join("settings.txt.bak"));
        assert_eq!(
            std::fs::read(&bak).unwrap(),
            b"symbol_path = D:/x\n\xFF\xFE"
        );
        assert_eq!(Settings::load(&path).unwrap(), s);
        // Временного файла не осталось.
        assert!(!dir.join("settings.txt.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_and_load_through_a_file() {
        let dir = std::env::temp_dir().join(format!("prof-viewer-settings-{}", std::process::id()));
        let path = dir.join("nested").join("settings.txt");
        let s = Settings {
            symbol_paths: vec!["D:/x".into()],
            ..Settings::default()
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), s);
        // Перезапись — атомарная, поверх существующего.
        let t = Settings {
            ide_command: "code -g {file}".into(),
            ..s.clone()
        };
        t.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), t);
        assert_eq!(
            Settings::load(&dir.join("missing.txt")).unwrap(),
            Settings::default()
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert!(default_cache_dir(&path).ends_with("symcache"));
    }

    #[test]
    fn asynchronous_writer_coalesces_pending_revisions_without_waiting_for_disk() {
        let ctx = egui::Context::default();
        let (entered_tx, entered) = std::sync::mpsc::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let blocked = Mutex::new(blocked);
        let revisions = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&revisions);
        let ui_thread = std::thread::current().id();
        let mut writer = SettingsWriter::with_write(&ctx, move |request| {
            assert_ne!(std::thread::current().id(), ui_thread);
            let first = {
                let mut revisions = captured.lock().unwrap();
                revisions.push(request.revision);
                revisions.len() == 1
            };
            if first {
                entered_tx.send(()).unwrap();
                blocked.lock().unwrap().recv().unwrap();
            }
            Ok(None)
        })
        .unwrap();
        writer.submit(Settings::default(), "test-settings.txt".into(), false);
        entered
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        let mut latest = 0;
        for _ in 0..100 {
            latest = writer.submit(Settings::default(), "test-settings.txt".into(), false);
        }
        assert_eq!(
            writer
                .shared
                .state
                .lock()
                .unwrap()
                .pending
                .as_ref()
                .unwrap()
                .revision,
            latest
        );
        release.send(()).unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while writer.busy() {
            assert!(std::time::Instant::now() < until);
            std::thread::yield_now();
        }
        assert_eq!(*revisions.lock().unwrap(), vec![1, latest]);
        let done = writer.take_done();
        assert_eq!(done.len(), 2);
        assert_eq!(done[1].revision, latest);
    }

    #[test]
    fn shutdown_waits_for_the_last_accepted_settings_after_nonblocking_drop() {
        let (entered_tx, entered) = std::sync::mpsc::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let blocked = Mutex::new(blocked);
        let revisions = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&revisions);
        let mut writer = SettingsWriter::with_write(&egui::Context::default(), move |request| {
            recorded.lock().unwrap().push(request.revision);
            if request.revision == 1 {
                entered_tx.send(()).unwrap();
                blocked
                    .lock()
                    .unwrap()
                    .recv_timeout(std::time::Duration::from_secs(10))
                    .unwrap();
            }
            Ok(None)
        })
        .unwrap();
        let shutdown = writer.shutdown_handle();
        writer.submit(Settings::default(), "unused-settings.txt".into(), false);
        entered
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        let latest = writer.submit(Settings::default(), "unused-settings.txt".into(), false);
        drop(writer);
        let (finished_tx, finished) = std::sync::mpsc::channel();
        let waiter = std::thread::spawn(move || {
            shutdown.wait();
            finished_tx.send(()).unwrap();
        });
        let finished_too_early = finished
            .recv_timeout(std::time::Duration::from_millis(100))
            .is_ok();
        release.send(()).unwrap();
        if !finished_too_early {
            finished
                .recv_timeout(std::time::Duration::from_secs(10))
                .unwrap();
        }
        waiter.join().unwrap();
        assert!(!finished_too_early);
        assert_eq!(*revisions.lock().unwrap(), vec![1, latest]);
    }

    #[test]
    fn replacing_unreadable_settings_never_overwrites_a_previous_backup() {
        let dir = std::env::temp_dir().join(format!("prof-settings-bak-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.txt");
        let backup = dir.join("settings.txt.bak");
        std::fs::write(&path, b"\xff unreadable settings").unwrap();
        std::fs::write(&backup, b"older preserved settings").unwrap();
        let created = Settings::default().save_replacing(&path).unwrap().unwrap();
        assert_ne!(created, backup);
        assert_eq!(std::fs::read(backup).unwrap(), b"older preserved settings");
        assert_eq!(std::fs::read(created).unwrap(), b"\xff unreadable settings");
        let _ = std::fs::remove_dir_all(dir);
    }
}
