//! Встроенный запуск IDE по [`crate::ProfEvents::source_jump`]: шаблон
//! команды (`code -g {file}:{line}:{column}`) → argv → `Command::spawn`.
//!
//! Оболочка не участвует: шаблон режется на слова (кавычки `"…"`
//! группируют), подстановки `{file}`, `{line}`, `{column}` делаются за
//! один проход слева направо внутри слов, значения копируются как есть
//! (имя файла `/src/{line}/a.rs` не искажается) и не могут стать
//! отдельными аргументами или командами.
//!
//! Проверка пути (`metadata` может надолго зависнуть, например на
//! недоступном сетевом диске: `\\host\…` отвергается сразу по виду, а
//! подмонтированный сетевой диск `Z:\…` обходит эту проверку) и запуск
//! выполняет фоновый поток [`IdeLauncher`]: кадр не ждёт, дочерний процесс
//! там же `wait()`-ится (без зомби). Итог приходит каналом, поток заказывает
//! кадр у вьюпорта — ни опроса, ни таймеров. Включается явно:
//! [`crate::ProfPanel::with_ide_command`].
//!
//! Windows: VS Code ставит `code.cmd`, а `Command` дописывает к имени
//! только `.exe`; если программа без расширения и без разделителей пути не
//! найдена, запуск повторяется с `<имя>.cmd` (Rust ≥ 1.77 экранирует
//! аргументы пакетных файлов). Консольное окно не создаётся
//! (`CREATE_NO_WINDOW`).

use std::io::Error;
use std::path::PathBuf;
use std::process::Child;
use std::sync::mpsc::{Receiver, Sender, channel};

/// Почему место нельзя открыть в IDE. Текст для пользователя панель берёт
/// из [`crate::ProfStrings`]; [`std::fmt::Display`] — английский, для логов.
#[derive(Debug)]
#[non_exhaustive]
pub enum IdeError {
    /// Шаблон команды пуст.
    EmptyCommand,
    /// Путь начинается с `-`: IDE прочла бы его как опцию.
    OptionLikePath(String),
    /// Сетевой путь (UNC) или устройство.
    NetworkPath(String),
    /// Путь не абсолютный.
    NotAbsolute(String),
    /// Не обычный файл (каталог и т. п.).
    NotRegularFile(String),
    /// Ошибка ОС (нет файла, процесс не запустился…).
    Io(Error),
}

impl std::fmt::Display for IdeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyCommand => f.write_str("IDE command is empty"),
            Self::OptionLikePath(p) => write!(f, "path looks like an option: {p}"),
            Self::NetworkPath(p) => write!(f, "network path or device: {p}"),
            Self::NotAbsolute(p) => write!(f, "path is not absolute: {p}"),
            Self::NotRegularFile(p) => write!(f, "not a regular file: {p}"),
            Self::Io(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for IdeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<Error> for IdeError {
    fn from(e: Error) -> Self {
        Self::Io(e)
    }
}

/// Место, которое можно отдать внешней программе: абсолютный локальный
/// путь существующего обычного файла; не опция (`-…`), не сетевой путь
/// (UNC) и не устройство. Обращается к файловой системе (`metadata`) —
/// не из кадра UI (см. [`IdeLauncher`]).
///
/// # Errors
///
/// Почему путь не годится.
pub fn check_jump_target(file: &str) -> Result<PathBuf, IdeError> {
    if file.starts_with('-') {
        return Err(IdeError::OptionLikePath(file.to_owned()));
    }
    let b = file.as_bytes();
    let sep = |c: u8| c == b'\\' || c == b'/';
    if b.len() >= 2 && sep(b[0]) && sep(b[1]) {
        return Err(IdeError::NetworkPath(file.to_owned()));
    }
    let path = PathBuf::from(file);
    if !path.is_absolute() {
        return Err(IdeError::NotAbsolute(file.to_owned()));
    }
    if !std::fs::metadata(&path)?.is_file() {
        return Err(IdeError::NotRegularFile(file.to_owned()));
    }
    Ok(path)
}

/// Подстановка `{file}`, `{line}`, `{column}` за один проход: значения
/// копируются как есть и повторно не разбираются.
fn substitute(word: &str, file: &str, line: &str, column: &str) -> String {
    let mut out = String::with_capacity(word.len() + file.len());
    let mut rest = word;
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let (value, len) = if tail.starts_with("{file}") {
            (file, 6)
        } else if tail.starts_with("{line}") {
            (line, 6)
        } else if tail.starts_with("{column}") {
            (column, 8)
        } else {
            ("{", 1)
        };
        out.push_str(value);
        rest = &tail[len..];
    }
    out.push_str(rest);
    out
}

/// Аргументы команды IDE: шаблон разбит на слова, подстановки `{file}`,
/// `{line}`, `{column}` (столбца нет — 1). Пустой шаблон — `None`. Путь,
/// начинающийся с `-`, не подставляется (`Some(Err)`): в начале слова IDE
/// прочла бы его как опцию.
#[must_use]
pub fn ide_args(
    template: &str,
    file: &str,
    line: u32,
    column: Option<u32>,
) -> Option<Result<Vec<String>, IdeError>> {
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
    if words.first().is_none_or(String::is_empty) {
        return None;
    }
    if file.starts_with('-') {
        return Some(Err(IdeError::OptionLikePath(file.to_owned())));
    }
    let line = line.max(1).to_string();
    let column = column.unwrap_or(1).max(1).to_string();
    Some(Ok(words
        .iter()
        .map(|w| substitute(w, file, &line, &column))
        .collect()))
}

fn command(program: &str, args: &[String]) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// Имя программы без расширения и без разделителей пути.
fn bare_name(program: &str) -> bool {
    !program.contains(['/', '\\']) && std::path::Path::new(program).extension().is_none()
}

/// Запустить программу без оболочки и без консольного окна. На Windows
/// имя без расширения и без разделителей пути, не найденное как `.exe`,
/// повторяется как `<имя>.cmd` (`code` → `code.cmd`). Процесс отдан
/// вызывающему: его нужно `wait()`, иначе на Unix останется зомби.
///
/// # Errors
///
/// Процесс не запустился.
pub fn spawn_detached(program: &str, args: &[String]) -> std::io::Result<Child> {
    match command(program, args).spawn() {
        Err(e)
            if cfg!(windows) && e.kind() == std::io::ErrorKind::NotFound && bare_name(program) =>
        {
            command(&format!("{program}.cmd"), args).spawn()
        }
        other => other,
    }
}

/// Проверить место и запустить команду IDE по шаблону; процесс не ждёт
/// (его `wait()` — дело вызывающего, [`IdeLauncher`] делает это сам).
/// Блокирует на `metadata` и `spawn` — звать из [`IdeLauncher`], не из
/// кадра UI.
///
/// # Errors
///
/// Шаблон пуст, путь не годится ([`check_jump_target`]), процесс не
/// запустился.
pub fn open_in_ide(
    template: &str,
    file: &str,
    line: u32,
    column: Option<u32>,
) -> Result<Child, IdeError> {
    check_jump_target(file)?;
    let args = match ide_args(template, file, line, column) {
        Some(args) => args?,
        None => return Err(IdeError::EmptyCommand),
    };
    Ok(spawn_detached(&args[0], &args[1..])?)
}

/// Фоновый запуск IDE: работа (проверка пути, `spawn`) и `wait()` дочернего
/// процесса — в отдельном потоке, итог запуска — в канал, после чего поток
/// заказывает кадр вьюпорту. Кадр забирает итоги [`IdeLauncher::take_done`]
/// — опроса нет. `E` — тип ошибки приложения (у панели — [`IdeError`]).
#[derive(Debug)]
pub struct IdeLauncher<E = IdeError> {
    tx: Sender<Result<(), E>>,
    rx: Receiver<Result<(), E>>,
}

impl<E> Default for IdeLauncher<E> {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self { tx, rx }
    }
}

impl<E: Send + 'static> IdeLauncher<E> {
    /// Пустой запускатель.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Выполнить `job` (даёт запущенный процесс) в фоне. Итог запуска
    /// приходит в [`IdeLauncher::take_done`] по кадру, заказанному потоком
    /// у текущего вьюпорта `ctx`; дальше поток ждёт процесс.
    ///
    /// # Errors
    ///
    /// Поток не создан.
    pub fn launch(
        &self,
        ctx: &egui::Context,
        job: impl FnOnce() -> Result<Child, E> + Send + 'static,
    ) -> std::io::Result<()> {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let viewport = ctx.viewport_id();
        prof_core::mem::spawn_internal(
            std::thread::Builder::new().name("prof-ide".into()),
            move || {
                let child = match job() {
                    Ok(child) => {
                        let _ = tx.send(Ok(()));
                        Some(child)
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        None
                    }
                };
                ctx.request_repaint_of(viewport);
                if let Some(mut child) = child {
                    let _ = child.wait();
                }
            },
        )
        .map(drop)
    }

    /// Итоги запусков, пришедшие с прошлого вызова.
    pub fn take_done(&self) -> Vec<Result<(), E>> {
        self.rx.try_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::ErrorKind;
    use std::time::{Duration, Instant};

    #[test]
    fn template_is_split_then_substituted_without_shell() {
        assert!(ide_args("  ", "f.rs", 3, None).is_none());
        assert!(ide_args(r#""""#, "f.rs", 3, None).is_none());
        let ok = |t: &str, f: &str, l, c| ide_args(t, f, l, c).unwrap().unwrap();
        assert_eq!(
            ok("code -g {file}:{line}:{column}", "a b.rs", 7, Some(2)),
            ["code", "-g", "a b.rs:7:2"]
        );
        assert_eq!(
            ok(
                r#""C:\Program Files\IDE\ide.exe" --line {line} "{file}""#,
                "x.rs",
                0,
                None
            ),
            [r"C:\Program Files\IDE\ide.exe", "--line", "1", "x.rs"]
        );
        assert_eq!(
            ok("ide {file}", "a; rm -rf x & b.rs", 1, None),
            ["ide", "a; rm -rf x & b.rs"]
        );
        assert!(matches!(
            ide_args("ide {file}", "-x", 1, None),
            Some(Err(IdeError::OptionLikePath(_)))
        ));
    }

    #[test]
    fn substitution_is_one_pass_and_values_are_verbatim() {
        // Значение с плейсхолдером не разбирается повторно.
        assert_eq!(
            ok_args("ide {file}:{line}", "/src/{line}/a.rs", 5),
            ["ide", "/src/{line}/a.rs:5"]
        );
        assert_eq!(
            ok_args("ide {line}:{file}", "/{column}/{file}.rs", 5),
            ["ide", "5:/{column}/{file}.rs"]
        );
        // Неизвестные и незакрытые скобки остаются как есть.
        assert_eq!(ok_args("ide {x} {file", "f.rs", 5), ["ide", "{x}", "{file"]);
        assert_eq!(substitute("{{file}}", "F", "1", "2"), "{F}");
    }

    fn ok_args(t: &str, f: &str, line: u32) -> Vec<String> {
        ide_args(t, f, line, None).unwrap().unwrap()
    }

    #[test]
    fn targets_are_validated() {
        assert!(matches!(
            check_jump_target("-x"),
            Err(IdeError::OptionLikePath(_))
        ));
        assert!(matches!(
            check_jump_target(r"\\host\share\a.rs"),
            Err(IdeError::NetworkPath(_))
        ));
        assert!(matches!(
            check_jump_target("relative.rs"),
            Err(IdeError::NotAbsolute(_))
        ));
        let missing = std::env::temp_dir().join("egui-prof-ide-missing-file.rs");
        assert!(matches!(
            check_jump_target(&missing.display().to_string()),
            Err(IdeError::Io(e)) if e.kind() == ErrorKind::NotFound
        ));
        let dir = std::env::temp_dir();
        assert!(matches!(
            check_jump_target(&dir.display().to_string()),
            Err(IdeError::NotRegularFile(_))
        ));
        let file = std::env::temp_dir().join(format!("egui-prof-ide-{}.rs", std::process::id()));
        std::fs::write(&file, "fn main() {}").unwrap();
        let path = file.display().to_string();
        assert!(matches!(
            open_in_ide("  ", &path, 1, None),
            Err(IdeError::EmptyCommand)
        ));
        assert!(matches!(
            open_in_ide("egui-prof-no-such-ide {file}", &path, 1, None),
            Err(IdeError::Io(e)) if e.kind() == ErrorKind::NotFound
        ));
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn bare_names_get_the_cmd_retry() {
        assert!(bare_name("code"));
        assert!(!bare_name("code.cmd"));
        assert!(!bare_name(r"C:\x\code"));
        assert!(!bare_name("./code"));
    }

    #[test]
    fn launcher_reports_from_a_worker_and_requests_a_repaint() {
        let ctx = egui::Context::default();
        let launcher: IdeLauncher<String> = IdeLauncher::new();
        let (go_tx, go_rx) = channel::<()>();
        launcher
            .launch(&ctx, move || {
                go_rx.recv().unwrap();
                Err("boom".to_owned())
            })
            .unwrap();
        // Работа ещё не закончена — итога нет, и вызов не блокировал.
        assert!(launcher.take_done().is_empty());
        go_tx.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut done = Vec::new();
        while done.is_empty() {
            assert!(Instant::now() < deadline, "итог не пришёл");
            std::thread::sleep(Duration::from_millis(2));
            done = launcher.take_done();
        }
        assert_eq!(done, [Err("boom".to_owned())]);
        assert!(ctx.has_requested_repaint());
    }
}
