//! Настройки вьюера, которые переживают перезапуск: пути символов, кэш,
//! symbol server (выключен по умолчанию), переотображение путей
//! исходников, команда IDE. Файл — простой текст `ключ = значение`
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
//! ```
//!
//! Где лежит — [`settings_path`]: `PROF_VIEWER_SETTINGS`, иначе каталог
//! настроек пользователя (`%APPDATA%\prof-viewer\settings.txt`,
//! `$XDG_CONFIG_HOME/prof-viewer/settings.txt`, `~/.config/…`).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use egui_prof::prof_symbols::SymbolConfig;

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
        let mut out = String::from("# prof-viewer: символы, исходники, IDE\n");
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
        out
    }

    /// Прочитать настройки; нет файла или ошибка — по умолчанию.
    #[must_use]
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).map_or_else(|_| Self::default(), |t| Self::parse(&t))
    }

    /// Сохранить (каталог создаётся).
    ///
    /// # Errors
    ///
    /// Ошибка записи.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, self.to_text())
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

/// Кэш символов по умолчанию (для symbol server без своего кэша).
#[must_use]
pub fn default_cache_dir(settings: &Path) -> PathBuf {
    settings
        .parent()
        .map_or_else(std::env::temp_dir, Path::to_path_buf)
        .join("symcache")
}

/// Аргументы команды IDE: шаблон разбит на слова (кавычки `"…"`
/// группируют), подстановки `{file}`, `{line}`, `{column}` (столбца нет —
/// 1). Пустой шаблон — `None` (системная ассоциация).
#[must_use]
pub fn ide_args(template: &str, file: &str, line: u32, column: Option<u32>) -> Option<Vec<String>> {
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
    let line = line.max(1).to_string();
    let column = column.unwrap_or(1).max(1).to_string();
    Some(
        words
            .into_iter()
            .map(|w| {
                w.replace("{file}", file)
                    .replace("{line}", &line)
                    .replace("{column}", &column)
            })
            .collect(),
    )
}

/// Открыть место в IDE (команда настроек) или файл системной
/// ассоциацией. Процесс не ждём.
///
/// # Errors
///
/// Процесс не запустился.
pub fn open_in_ide(
    template: &str,
    file: &str,
    line: u32,
    column: Option<u32>,
) -> std::io::Result<()> {
    let mut cmd = match ide_args(template, file, line, column) {
        Some(args) => {
            let mut c = std::process::Command::new(&args[0]);
            c.args(&args[1..]);
            c
        }
        None => system_open(file),
    };
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.spawn().map(drop)
}

/// Открыть файл программой по умолчанию.
fn system_open(file: &str) -> std::process::Command {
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
        assert_eq!(ide_args("  ", "f.rs", 3, None), None, "пусто — ассоциация");
        assert_eq!(
            ide_args(
                "code -g {file}:{line}:{column}",
                r"C:\a b\f.rs",
                12,
                Some(5)
            )
            .unwrap(),
            vec!["code", "-g", r"C:\a b\f.rs:12:5"]
        );
        assert_eq!(
            ide_args(
                r#""C:\Program Files\IDE\ide.exe" --line {line} "{file}""#,
                "x.rs",
                0,
                None
            )
            .unwrap(),
            vec![r"C:\Program Files\IDE\ide.exe", "--line", "1", "x.rs"]
        );
        assert_eq!(
            ide_args(r#"ide "" {file}"#, "x.rs", 1, None).unwrap(),
            vec!["ide", "", "x.rs"],
            "пустой аргумент в кавычках сохраняется"
        );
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
        assert_eq!(Settings::load(&path), s);
        assert_eq!(
            Settings::load(&dir.join("missing.txt")),
            Settings::default()
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert!(default_cache_dir(&path).ends_with("symcache"));
    }
}
