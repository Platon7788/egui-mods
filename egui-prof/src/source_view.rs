//! Вид «Стек / Исходник» (SPEC §8.2 «Callstack / Source»).
//!
//! - **Объект** ([`StackSubject`]): зона, сообщение, ожидание блокировки,
//!   стек по id (выделение, группа утечек, узел дерева стеков). Ссылки
//!   устойчивые (поток и момент), стек находится заново каждый кадр —
//!   переживает удержание истории.
//! - **Кадры** — таблица `egui-vtable`: номер, функция, `файл:строка`,
//!   модуль; встроенные функции (inline) — отдельными строками перед своим
//!   физическим кадром и своим цветом; кадр без символов — `модуль+смещение`
//!   (причина — в подсказке). Имена — только из кэша или очереди символов
//!   ([`crate::symbols::Names`]): плейсхолдер подменяется по событию
//!   «символы готовы».
//! - **Горячие стеки** ([`HotStacksQuery`]): откуда вызывается колсайт зоны,
//!   откуда пишутся сообщения, где ждут блокировку — группы по стеку
//!   (событий, всего, макс, потоков, доля) считаются в фоне
//!   ([`crate::jobs`], `Kind::Hot`); клик — стек группы в списке кадров.
//! - **Исходник**: файл кадра читается с диска своим потоком на файл
//!   ([`SourceReader`], не очередью анализа: недоступный диск не держит
//!   другие виды) — с переотображением префикса путей
//!   ([`crate::ProfState::set_source_path_map`], сборки с другой машины) и
//!   как записан в символах. Путь из данных записи — сетевой (UNC) или
//!   устройство — не читается (SMB/NTLM по щелчку в чужом стеке), если
//!   приложение не разрешило ([`crate::ProfState::set_allow_remote_sources`]).
//!   Размер проверяется по открытому дескриптору и ограничен при чтении;
//!   разметка строк — потоком по смещениям; кэш прочитанных — по байтам.
//!   Таблица строк виртуальная (`O(видимых строк)`), моноширинный шрифт,
//!   номера строк, строка кадра подсвечена и прокручена в центр; очень
//!   длинная строка обрезается при показе. Счётчики на строках — в скольких
//!   событиях горячих стеков выбора встречается `файл:строка` (рекурсия
//!   считается один раз на стек), иначе — в показанном стеке. Файл не
//!   найден — заглушка с путями поиска.
//! - **IDE**: двойной клик по кадру или строке, кнопка «Открыть в IDE» —
//!   событие [`crate::ProfEvents::source_jump`] — только для файла,
//!   найденного на диске (канонический путь обычного файла).

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use egui::{Id, Rect, RichText, Ui, UiBuilder, pos2, vec2};
use egui_vtable::{
    Align, CellStyle, ColumnDef, RowStyle, Selection, TableConfig, TableRowCtx, TableState,
    virtual_table_with,
};
use prof_core::analysis::{HotStack, HotStacks, lock_wait_stacks, message_stacks, zone_stacks};
use prof_core::{
    CallstackId, Capture, Level, LocationId, LockKey, LockWaitSpan, MessageEvent, TimeRange,
    ZoneRef,
};

use crate::config::ProfConfig;
use crate::events::{ProfEvents, SourceJump};
use crate::fmt::write_duration;
use crate::insights_view::placeholder;
use crate::jobs::{HotJob, HotOut, Kind, Request};
use crate::state::ProfState;
use crate::symbols::{Names, SourcePos, StackLine, expand, hover_hint, names_key, stack_text};
use crate::theme::ProfTheme;

/// Счётчики строк исходника по файлам (файл — как записан в символах):
/// строка → событий.
pub(crate) type LineCounts = HashMap<Arc<str>, HashMap<u32, u64>>;

/// Файл исходника больше — не показывается.
const MAX_SOURCE_BYTES: u64 = 64 << 20;
/// Горячих стеков для счётчиков строк не больше (группы с наибольшим
/// числом событий — счётчики тоже по событиям).
const MAX_COUNTED_STACKS: usize = 4096;
/// Прочитанные исходники в памяти вида — не больше стольких байт текста
/// (текущий файл остаётся всегда).
const SOURCE_CACHE_BYTES: usize = 96 << 20;
/// Потоков чтения исходников одновременно (зависший на медленном диске
/// поток не множит новые без предела).
const MAX_READERS: usize = 4;
/// Строка исходника длиннее — обрезается при показе (байт; раскладка
/// каждого кадра — `O(показанного)`).
pub(crate) const MAX_SHOWN_LINE: usize = 2048;
/// Кадров в подписи группы горячих стеков.
const HOT_LABEL_FRAMES: usize = 3;
/// Ширина табуляции при показе.
const TAB: usize = 4;

/// Чей стек показывает вид «Стек / Исходник».
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum StackSubject {
    /// Стек по id (`DefCallstack`): выделение, группа утечек, узел дерева
    /// стеков.
    Stack(u32),
    /// Стек зоны (колсайт со стеком).
    Zone(ZoneRef),
    /// Стек сообщения: поток и момент.
    Message {
        /// Поток.
        thread_id: u32,
        /// Момент сообщения, нс.
        time_ns: u64,
    },
    /// Точный экземпляр сообщения; устойчивая ссылка не смешивает одинаковые ticks.
    MessageInstance(prof_core::MessageRef),
    /// Стек места ожидания блокировки.
    LockWait {
        /// Экземпляр блокировки.
        key: LockKey,
        /// Ждавший поток.
        thread_id: u32,
        /// Начало ожидания, нс.
        start_ns: u64,
    },
}

/// Горячие стеки: группы событий по стеку.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HotStacksQuery {
    /// Откуда вызывается колсайт зоны (`analysis::zone_stacks`).
    Zone(LocationId),
    /// Откуда пишутся сообщения (`analysis::message_stacks`).
    Messages {
        /// Уровень не ниже.
        min_level: Level,
        /// Только колсайт сообщения.
        callsite: Option<LocationId>,
    },
    /// Где ждут блокировку (`analysis::lock_wait_stacks`): экземпляр,
    /// все экземпляры колсайта создания (`instance == 0` — по имени) или
    /// все блокировки (`None`).
    LockWaits {
        /// Блокировка.
        lock: Option<LockKey>,
    },
}

// ── Исходник ───────────────────────────────────────────────────────────

/// Прочитанный файл исходника: текст (табуляции развёрнуты) и строки.
#[derive(Debug)]
pub(crate) struct SourceFile {
    /// Найденный путь (кандидат, как искали).
    pub path: PathBuf,
    /// Канонический путь найденного файла для IDE (`None` — не получен или
    /// сетевой/устройство без разрешения: переход в IDE недоступен).
    pub canonical: Option<PathBuf>,
    text: String,
    /// Строки: `[начало, конец)` в `text`.
    lines: Vec<(u32, u32)>,
}

impl SourceFile {
    /// Разобрать байты файла: UTF-8 (с заменой ошибок), без BOM, `\r\n` и
    /// `\n`, табуляции — пробелами до ширины [`TAB`]. Строки размечаются
    /// потоком (смещения в тексте), без промежуточного списка срезов.
    pub(crate) fn parse(path: PathBuf, bytes: &[u8]) -> Self {
        let raw = String::from_utf8_lossy(bytes);
        let raw = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
        let mut text = String::with_capacity(raw.len());
        let mut lines = Vec::new();
        let mut parts = raw.split('\n').peekable();
        while let Some(part) = parts.next() {
            // Завершающий `\n` не начинает пустую строку.
            if part.is_empty() && parts.peek().is_none() && !lines.is_empty() {
                break;
            }
            let line = part.strip_suffix('\r').unwrap_or(part);
            let start = text.len();
            let mut col = 0usize;
            for c in line.chars() {
                if c == '\t' {
                    let n = TAB - col % TAB;
                    text.extend(std::iter::repeat_n(' ', n));
                    col += n;
                } else {
                    text.push(c);
                    col += 1;
                }
            }
            let at = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
            lines.push((at(start), at(text.len())));
        }
        Self {
            path,
            canonical: None,
            text,
            lines,
        }
    }

    /// Байт текста в памяти (кэш видов считает по ним).
    pub(crate) fn bytes(&self) -> usize {
        self.text.len() + self.lines.len() * std::mem::size_of::<(u32, u32)>()
    }

    /// Строк.
    pub(crate) fn len(&self) -> usize {
        self.lines.len()
    }

    /// Строка `i` (с 0).
    pub(crate) fn line(&self, i: usize) -> &str {
        self.lines
            .get(i)
            .and_then(|&(a, b)| self.text.get(a as usize..b as usize))
            .unwrap_or("")
    }

    /// Строка `i` для показа: не длиннее [`MAX_SHOWN_LINE`] байт (по
    /// границе символа) и признак обрезки.
    pub(crate) fn shown_line(&self, i: usize) -> (&str, bool) {
        let l = self.line(i);
        if l.len() <= MAX_SHOWN_LINE {
            return (l, false);
        }
        let mut cut = MAX_SHOWN_LINE;
        while !l.is_char_boundary(cut) {
            cut -= 1;
        }
        (&l[..cut], true)
    }
}

/// Почему исходник не показан.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SourceError {
    /// Ни один путь не существует.
    NotFound(Vec<PathBuf>),
    /// Путь из данных — сетевой или устройство; не читался.
    Remote(PathBuf),
    /// Файл больше [`MAX_SOURCE_BYTES`].
    TooBig(PathBuf, u64),
    /// Путь — не обычный файл (каталог, FIFO, устройство).
    NotAFile(PathBuf),
    /// Ошибка чтения.
    Io(PathBuf, String),
}

/// Кандидат пути исходника.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub path: PathBuf,
    /// Путь пришёл из данных записи (как записан в символах), а не из
    /// переотображения пользователя: сетевой путь или устройство без
    /// разрешения не открывается.
    pub from_data: bool,
}

/// Зарезервированные имена устройств Windows (`CON`, `NUL.txt`, …).
fn is_dos_device_name(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy();
    let stem = name.split('.').next().unwrap_or("").trim_end();
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || ((upper.starts_with("COM") || upper.starts_with("LPT"))
        && upper.len() == 4
        && upper.as_bytes()[3].is_ascii_digit())
}

/// Путь сетевой (UNC `\\сервер\share`, `\\?\UNC\…`) или устройство
/// (`\\.\…`, `\\?\GLOBALROOT…`, имя устройства DOS): открытие такого
/// пути из чужих данных — сетевой запрос (SMB, NTLM) или обращение к
/// устройству. Проверка — только по тексту пути, без обращения к диску.
pub(crate) fn is_remote_or_device(path: &Path) -> bool {
    let s = path.as_os_str().to_string_lossy();
    if cfg!(windows) || s.contains('\\') {
        let b = s.as_bytes();
        // `\\`, `//`, `\/`… — UNC и пространства имён NT.
        let sep = |c: u8| c == b'\\' || c == b'/';
        if b.len() >= 2 && sep(b[0]) && sep(b[1]) {
            // Единственное исключение — локальный диск `\\?\C:\`.
            let local_verbatim = b.len() >= 6
                && b[2] == b'?'
                && sep(b[3])
                && b[4].is_ascii_alphabetic()
                && b[5] == b':';
            return !local_verbatim;
        }
    }
    for c in path.components() {
        match c {
            Component::Prefix(p) => match p.kind() {
                Prefix::Disk(_) | Prefix::VerbatimDisk(_) => {}
                _ => return true,
            },
            Component::Normal(n) if cfg!(windows) && is_dos_device_name(n) => return true,
            _ => {}
        }
    }
    false
}

/// Канонический путь для внешних программ (IDE): без `\\?\` у локального
/// диска; сетевой — `None`, если не разрешено.
pub(crate) fn canonical_for_ide(path: &Path, allow_remote: bool) -> Option<PathBuf> {
    let c = std::fs::canonicalize(path).ok()?;
    let s = c.to_string_lossy();
    let plain = match s.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        Some(rest) if rest.starts_with("UNC\\") => PathBuf::from(format!(r"\\{}", &rest[4..])),
        _ => c.clone(),
    };
    if !allow_remote && is_remote_or_device(&plain) {
        return None;
    }
    Some(plain)
}

/// Прочитать первый существующий обычный файл из кандидатов (поток
/// чтения). Размер проверяется по открытому дескриптору, чтение ограничено
/// пределом (файл, растущий между проверкой и чтением, не обходит его).
pub(crate) fn load_source(
    candidates: &[Candidate],
    allow_remote: bool,
) -> Result<Arc<SourceFile>, SourceError> {
    let mut remote = None;
    for c in candidates {
        let p = &c.path;
        if c.from_data && !allow_remote && is_remote_or_device(p) {
            remote.get_or_insert_with(|| p.clone());
            continue;
        }
        // Не обычный файл (каталог, FIFO, устройство) — не открывать:
        // открытие FIFO на чтение ждало бы писателя.
        if !std::fs::metadata(p).is_ok_and(|m| m.is_file()) {
            continue;
        }
        let read = || -> std::io::Result<Result<Vec<u8>, Option<u64>>> {
            let f = std::fs::File::open(p)?;
            let meta = f.metadata()?;
            if !meta.is_file() {
                return Ok(Err(None));
            }
            if meta.len() > MAX_SOURCE_BYTES {
                return Ok(Err(Some(meta.len())));
            }
            let mut bytes = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
            f.take(MAX_SOURCE_BYTES + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > MAX_SOURCE_BYTES {
                return Ok(Err(Some(bytes.len() as u64)));
            }
            Ok(Ok(bytes))
        };
        return match read() {
            Ok(Ok(bytes)) => {
                let mut f = SourceFile::parse(p.clone(), &bytes);
                drop(bytes);
                f.canonical = canonical_for_ide(p, allow_remote || !c.from_data);
                Ok(Arc::new(f))
            }
            Ok(Err(Some(n))) => Err(SourceError::TooBig(p.clone(), n)),
            Ok(Err(None)) => Err(SourceError::NotAFile(p.clone())),
            Err(e) => Err(SourceError::Io(p.clone(), e.to_string())),
        };
    }
    match remote {
        Some(p) => Err(SourceError::Remote(p)),
        None => Err(SourceError::NotFound(
            candidates.iter().map(|c| c.path.clone()).collect(),
        )),
    }
}

/// Задача чтения исходника.
#[derive(Clone, Debug)]
pub(crate) struct SourceJob {
    /// Файл, как записан в символах (ключ).
    pub file: Arc<str>,
    /// Версия переотображения путей, по которой построены кандидаты.
    pub map_version: u64,
    pub candidates: Vec<Candidate>,
    /// Разрешены сетевые пути и устройства из данных.
    pub allow_remote: bool,
}

/// Результат чтения исходника.
#[derive(Debug)]
pub(crate) struct SourceOut {
    pub file: Arc<str>,
    pub map_version: u64,
    pub result: Result<Arc<SourceFile>, SourceError>,
}

/// Чтение исходников: свой внутренний поток (`prof_core::mem`) на файл,
/// не очередь анализа — файл на недоступном диске или медленной сети
/// держит только свой поток, другие виды и следующие файлы считаются.
/// Готовый файл будит вьюпорт, откуда его просили. Одновременно — не
/// больше [`MAX_READERS`] потоков: остальные запросы ждут, пока освободится
/// место (по событию «файл прочитан»).
#[derive(Debug)]
pub(crate) struct SourceReader {
    tx: Sender<SourceOut>,
    rx: Receiver<SourceOut>,
    /// Потоков чтения, ещё не отдавших результат (и пробуждение).
    in_flight: Arc<AtomicUsize>,
}

impl Default for SourceReader {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            in_flight: Arc::new(AtomicUsize::new(0)),
        }
    }
}

impl SourceReader {
    /// Начать чтение; `false` — потоков уже [`MAX_READERS`], позже.
    pub(crate) fn start(&self, ctx: &egui::Context, job: SourceJob) -> bool {
        if self.in_flight.load(Ordering::Acquire) >= MAX_READERS {
            return false;
        }
        self.in_flight.fetch_add(1, Ordering::AcqRel);
        let (tx, n) = (self.tx.clone(), Arc::clone(&self.in_flight));
        let (ctx, viewport) = (ctx.clone(), ctx.viewport_id());
        let (file, map_version) = (job.file.clone(), job.map_version);
        let spawned = prof_core::mem::spawn_internal(
            std::thread::Builder::new().name("egui-prof-source".into()),
            move || {
                let run =
                    std::panic::AssertUnwindSafe(|| load_source(&job.candidates, job.allow_remote));
                let result = std::panic::catch_unwind(run)
                    .unwrap_or_else(|_| Err(SourceError::Io(PathBuf::new(), "panic".to_owned())));
                let _ = tx.send(SourceOut {
                    file: job.file,
                    map_version: job.map_version,
                    result,
                });
                ctx.request_repaint_of(viewport);
                // Последним: «нет потоков» значит «результат отдан и
                // пробуждение заказано».
                n.fetch_sub(1, Ordering::AcqRel);
            },
        );
        if let Err(e) = spawned {
            self.in_flight.fetch_sub(1, Ordering::AcqRel);
            let _ = self.tx.send(SourceOut {
                file,
                map_version,
                result: Err(SourceError::Io(PathBuf::new(), e.to_string())),
            });
        }
        true
    }

    /// Потоков чтения ещё работает.
    pub(crate) fn in_flight(&self) -> usize {
        self.in_flight.load(Ordering::Acquire)
    }

    /// Готовые результаты.
    fn poll(&self) -> impl Iterator<Item = SourceOut> + '_ {
        self.rx.try_iter()
    }
}

/// Путь в сравнимом виде: `/` вместо `\`, на Windows — без регистра.
fn norm(s: &str) -> String {
    let s = s.replace('\\', "/");
    if cfg!(windows) { s.to_lowercase() } else { s }
}

/// Остаток `path` после префикса каталога `prefix` (по границе компонента).
fn strip_dir_prefix<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    let p = norm(prefix);
    let p = p.trim_end_matches('/');
    if p.is_empty() {
        return None;
    }
    let n = norm(path);
    if !n.starts_with(p) {
        return None;
    }
    // Нормализация сохраняет длину в байтах только для ASCII-префикса;
    // иначе — сравнение по символам.
    let cut = if prefix.is_ascii() {
        p.len()
    } else {
        let chars = p.chars().count();
        path.char_indices()
            .nth(chars)
            .map_or(path.len(), |(i, _)| i)
    };
    let rest = path.get(cut..)?;
    if rest.is_empty() {
        return Some(rest);
    }
    let rest = rest.strip_prefix(['/', '\\'])?;
    Some(rest)
}

/// Кандидаты пути исходника: переотображения префикса (по порядку), затем
/// путь как записан. Дубликаты убраны. Остаток пути после префикса — из
/// данных: компонент `..`, `.` или с `:` (диск, поток NTFS) делает
/// переотображение недействительным — выйти из каталога пользователя им
/// нельзя.
pub(crate) fn source_candidates(file: &str, map: &[(String, String)]) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    for (from, to) in map {
        if to.trim().is_empty() {
            continue;
        }
        if let Some(rest) = strip_dir_prefix(file, from.trim()) {
            let parts: Vec<&str> = rest.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
            if parts
                .iter()
                .any(|s| *s == ".." || *s == "." || s.contains(':'))
            {
                continue;
            }
            let mut p = PathBuf::from(to.trim());
            for part in parts {
                p.push(part);
            }
            if !out.iter().any(|c| c.path == p) {
                out.push(Candidate {
                    path: p,
                    from_data: false,
                });
            }
        }
    }
    let p = PathBuf::from(file);
    if !out.iter().any(|c| c.path == p) {
        out.push(Candidate {
            path: p,
            from_data: true,
        });
    }
    out
}

// ── Горячие стеки (поток задач) ────────────────────────────────────────

/// Горячие стеки запроса за окно.
pub(crate) fn hot_stacks(cap: &Capture, query: HotStacksQuery, range: TimeRange) -> HotStacks {
    match query {
        HotStacksQuery::Zone(loc) => zone_stacks(cap, loc, range),
        HotStacksQuery::Messages {
            min_level,
            callsite,
        } => message_stacks(cap, range, min_level, callsite),
        HotStacksQuery::LockWaits { lock: Some(k) } if k.instance == 0 => {
            lock_name_stacks(cap, k.lock, range)
        }
        HotStacksQuery::LockWaits { lock } => lock_wait_stacks(cap, lock, range),
    }
}

/// Стеки ожиданий всех экземпляров блокировки, созданных в колсайте
/// `lock` (сводка «по имени»), — как `lock_wait_stacks`, но по нескольким
/// экземплярам.
fn lock_name_stacks(cap: &Capture, lock: LocationId, range: TimeRange) -> HotStacks {
    let now = cap.end_ns();
    let mut groups: HashMap<u32, (HotStack, Vec<u32>)> = HashMap::new();
    let mut out = HotStacks::default();
    for track in cap.locks().iter().filter(|t| t.key().lock == lock) {
        let waits = track.waits_in(range);
        for w in waits.iter().chain(track.ongoing_waits().iter()) {
            if !range.contains(w.start_ns) {
                continue;
            }
            let ns = w.duration_or(now);
            out.total += 1;
            out.total_ns = out.total_ns.saturating_add(ns);
            if w.callstack == CallstackId::NONE {
                out.without_stack += 1;
                continue;
            }
            let (row, threads) = groups.entry(w.callstack.raw()).or_insert_with(|| {
                (
                    HotStack {
                        stack: w.callstack,
                        ..HotStack::default()
                    },
                    Vec::new(),
                )
            });
            row.count += 1;
            row.total_ns = row.total_ns.saturating_add(ns);
            row.max_ns = row.max_ns.max(ns);
            if !threads.contains(&w.thread_id) {
                threads.push(w.thread_id);
            }
        }
    }
    out.rows = groups
        .into_values()
        .map(|(mut row, threads)| {
            row.threads = u32::try_from(threads.len()).unwrap_or(u32::MAX);
            row
        })
        .collect();
    out.rows.sort_by(|a, b| {
        b.total_ns
            .cmp(&a.total_ns)
            .then(b.count.cmp(&a.count))
            .then(a.stack.cmp(&b.stack))
    });
    out
}

/// Сколько горячих стеков учтено в счётчиках строк.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counted {
    /// Групп учтено.
    pub groups: usize,
    /// Групп всего.
    pub of_groups: usize,
    /// Событий в учтённых группах.
    pub events: u64,
    /// Событий со стеком всего.
    pub of_events: u64,
}

impl Counted {
    /// Учтены не все группы.
    pub(crate) fn partial(&self) -> bool {
        self.groups < self.of_groups
    }
}

/// Счётчики строк: `файл:строка` получает число событий группы, если
/// встречается в её стеке (кадр или встроенная функция) — **один раз на
/// группу**: рекурсия (строка на нескольких кадрах) не умножает события.
/// Учитываются [`MAX_COUNTED_STACKS`] групп с наибольшим числом событий
/// (счётчик — тоже по событиям). Символы — синхронно (поток задач), по
/// адресу один раз.
fn line_counts(
    cap: &Capture,
    sym: &prof_symbols::Symbolizer,
    hot: &HotStacks,
) -> (LineCounts, Counted) {
    let names = prof_symbols::CaptureSymbols::new(cap, sym);
    let mut memo: HashMap<u64, Option<Arc<prof_symbols::Frame>>> = HashMap::new();
    let mut out = LineCounts::new();
    // Самые частые группы: счётчики — по событиям.
    let mut order: Vec<usize> = (0..hot.rows.len()).collect();
    order.sort_by(|&a, &b| {
        let (x, y) = (&hot.rows[a], &hot.rows[b]);
        y.count.cmp(&x.count).then(x.stack.cmp(&y.stack))
    });
    order.truncate(MAX_COUNTED_STACKS);
    let mut counted = Counted {
        groups: order.len(),
        of_groups: hot.rows.len(),
        events: 0,
        of_events: hot.rows.iter().map(|r| r.count).sum(),
    };
    let mut seen: HashSet<(Arc<str>, u32)> = HashSet::new();
    for i in order {
        let row = &hot.rows[i];
        counted.events += row.count;
        seen.clear();
        for &a in cap.callstack(row.stack).unwrap_or(&[]) {
            let f = memo
                .entry(a)
                .or_insert_with(|| names.resolve(a).and_then(|(_, r)| r.ok()));
            let Some(f) = f else { continue };
            let places = std::iter::once((&f.file, f.line))
                .chain(f.inlined.iter().map(|i| (&i.file, i.line)));
            for (file, line) in places {
                if let (Some(file), Some(line)) = (file, line)
                    && seen.insert((file.clone(), line))
                {
                    *out.entry(file.clone())
                        .or_default()
                        .entry(line)
                        .or_default() += row.count;
                }
            }
        }
    }
    (out, counted)
}

/// Задача горячих стеков (поток задач).
pub(crate) fn hot_job(cap: &Capture, job: &HotJob) -> HotOut {
    let hot = hot_stacks(cap, job.query, job.range);
    let (lines, counted) = job
        .symbolizer
        .as_deref()
        .map(|s| line_counts(cap, s, &hot))
        .unwrap_or_default();
    HotOut {
        query: job.query,
        hot,
        lines,
        counted,
    }
}

// ── Поиск объектов ─────────────────────────────────────────────────────

/// Сообщение потока `thread` в момент `t`.
pub(crate) fn find_message(cap: &Capture, thread: u32, t: u64) -> Option<&MessageEvent> {
    let ms = cap.lane(thread)?.messages();
    let i = ms.partition_point(|m| m.time_ns < t);
    ms.get(i).filter(|m| m.time_ns == t)
}

/// Ожидание блокировки `key` потоком `thread`, начатое в `start` (и
/// идущее).
pub(crate) fn find_wait(
    cap: &Capture,
    key: LockKey,
    thread: u32,
    start: u64,
) -> Option<&LockWaitSpan> {
    let t = cap.lock_track(key)?;
    t.find_wait(thread, start)
        .and_then(|i| t.waits().get(i))
        .or_else(|| t.find_ongoing(thread).filter(|w| w.start_ns == start))
}

/// Стек объекта.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Resolved {
    Stack(u32),
    NoStack,
    Gone,
}

fn of_id(id: CallstackId) -> Resolved {
    if id == CallstackId::NONE {
        Resolved::NoStack
    } else {
        Resolved::Stack(id.raw())
    }
}

fn resolve_subject(cap: &Capture, s: StackSubject) -> Resolved {
    match s {
        StackSubject::Stack(id) => {
            if cap.mem().callstack(id).is_some() {
                Resolved::Stack(id)
            } else {
                Resolved::NoStack
            }
        }
        StackSubject::Zone(z) => match cap.find(z) {
            None => Resolved::Gone,
            Some(_) => cap.zone_callstack(z).map_or(Resolved::NoStack, of_id),
        },
        StackSubject::Message { thread_id, time_ns } => {
            find_message(cap, thread_id, time_ns).map_or(Resolved::Gone, |m| of_id(m.callstack))
        }
        StackSubject::MessageInstance(reference) => cap
            .find_message_ref(reference)
            .map_or(Resolved::Gone, |(_, message)| of_id(message.callstack)),
        StackSubject::LockWait {
            key,
            thread_id,
            start_ns,
        } => {
            find_wait(cap, key, thread_id, start_ns).map_or(Resolved::Gone, |w| of_id(w.callstack))
        }
    }
}

fn lane_name(cap: &Capture, tid: u32) -> String {
    cap.lane(tid)
        .map_or_else(|| format!("#{tid}"), |l| l.name().to_owned())
}

fn loc_name(cap: &Capture, id: LocationId) -> &str {
    cap.location(id).map_or("?", |l| l.name.as_ref())
}

/// Заголовок объекта.
fn subject_title(cap: &Capture, theme: &ProfTheme, s: StackSubject) -> String {
    match s {
        StackSubject::Stack(id) => format!("{} #{id}", theme.strings.src_subject_stack),
        StackSubject::Zone(z) => {
            let name = cap
                .find(z)
                .map_or("?", |(_, zone)| loc_name(cap, zone.location));
            format!(
                "{} {} · {} {}",
                theme.strings.src_subject_zone,
                theme.strings.quoted(name),
                theme.strings.thread,
                lane_name(cap, z.thread_id)
            )
        }
        StackSubject::Message { thread_id, time_ns } => {
            let mut s = format!(
                "{} · {} {}",
                theme.strings.src_subject_message,
                theme.strings.thread,
                lane_name(cap, thread_id)
            );
            if let (Some(lane), Some(m)) =
                (cap.lane(thread_id), find_message(cap, thread_id, time_ns))
            {
                let text = lane.message_text(m);
                let short: String = text.chars().take(60).collect();
                let _ = write!(s, " · {short}");
                if short.len() < text.len() {
                    s.push('…');
                }
                if let Some(hint) =
                    crate::messages::text_display_hint(lane.message_text_status(m), text, theme)
                {
                    let _ = write!(s, " · {hint}");
                }
            }
            s
        }
        StackSubject::MessageInstance(reference) => {
            let mut title = format!(
                "{} · {} {}",
                theme.strings.src_subject_message,
                theme.strings.thread,
                lane_name(cap, reference.thread_id())
            );
            if let Some((lane, message)) = cap.find_message_ref(reference) {
                let text = lane.message_text(message);
                let short: String = text.chars().take(60).collect();
                let _ = write!(title, " · {short}");
                if short.len() < text.len() {
                    title.push('…');
                }
                if let Some(hint) = crate::messages::text_display_hint(
                    lane.message_text_status(message),
                    text,
                    theme,
                ) {
                    let _ = write!(title, " · {hint}");
                }
            } else {
                let _ = write!(title, " · {}", theme.strings.message_expired);
            }
            title
        }
        StackSubject::LockWait { key, thread_id, .. } => format!(
            "{} {} #{} · {} {}",
            theme.strings.src_subject_wait,
            theme.strings.quoted(loc_name(cap, key.lock)),
            key.instance,
            theme.strings.thread,
            lane_name(cap, thread_id)
        ),
    }
}

/// Заголовок горячих стеков.
fn hot_title(cap: &Capture, theme: &ProfTheme, q: HotStacksQuery) -> String {
    match q {
        HotStacksQuery::Zone(loc) => format!(
            "{} {}",
            theme.strings.hot_stacks,
            theme.strings.quoted(loc_name(cap, loc))
        ),
        HotStacksQuery::Messages { callsite, .. } => match callsite {
            Some(c) => format!(
                "{} {}",
                theme.strings.hot_messages,
                theme.strings.quoted(loc_name(cap, c))
            ),
            None => theme.strings.hot_messages.to_string(),
        },
        HotStacksQuery::LockWaits { lock } => match lock {
            Some(k) if k.instance == 0 => {
                format!(
                    "{} {}",
                    theme.strings.hot_waits,
                    theme.strings.quoted(loc_name(cap, k.lock))
                )
            }
            Some(k) => format!(
                "{} {} #{}",
                theme.strings.hot_waits,
                theme.strings.quoted(loc_name(cap, k.lock)),
                k.instance
            ),
            None => theme.strings.hot_waits.to_string(),
        },
    }
}

// ── Состояние ──────────────────────────────────────────────────────────

/// Ключ запроса горячих стеков.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct HotKey {
    generation: u64,
    window: Option<TimeRange>,
    query: HotStacksQuery,
    /// Экземпляр символов (счётчики строк).
    symbols: u64,
}

/// Прочитанный (или не найденный) исходник.
#[derive(Debug)]
struct Loaded {
    file: Arc<str>,
    map_version: u64,
    result: Result<Arc<SourceFile>, SourceError>,
}

/// Состояние вида «Стек / Исходник».
#[derive(Debug, Default)]
pub(crate) struct SourceView {
    subject: Option<StackSubject>,
    /// Только файл и строка (без стека): [`crate::ProfState::show_source`].
    manual: Option<SourcePos>,
    hot_query: Option<HotStacksQuery>,
    /// Горячие стеки по окну (иначе — вся история).
    pub(crate) hot_window_only: bool,
    hot: Option<Box<HotOut>>,
    hot_took: Duration,
    hot_requested: Option<HotKey>,
    hot_requested_at: f64,
    hot_rows: Vec<usize>,
    hot_version: u64,
    hot_table: TableState,
    hot_cols: Vec<ColumnDef>,
    /// Выбранная группа горячих стеков (стек).
    selected_hot: Option<u32>,
    /// Выделить группу со стеком объекта, когда результат придёт.
    focus_subject: bool,

    /// Показанный стек последнего кадра (0 — нет).
    shown_stack: u32,
    /// Строки показанного стека.
    lines: Vec<StackLine>,
    /// Ключ строк: стек, имена, служебные спрятаны.
    lines_key: Option<(u32, (u64, u64), bool)>,
    lines_rows: Vec<usize>,
    lines_version: u64,
    frame_table: TableState,
    frame_cols: Vec<ColumnDef>,
    /// Выбранная строка стека: (кадр, встроенная).
    selected_line: Option<(usize, Option<usize>)>,
    /// Выбрать первую строку с файлом, когда символы придут.
    auto_pick: bool,

    /// Место, которое показывает исходник.
    target: Option<SourcePos>,
    /// Прочитанные исходники (последние — первыми), не больше
    /// [`SOURCE_CACHE_BYTES`] текста.
    files: Vec<Loaded>,
    /// Файл цели читается (ключ запроса).
    source_requested: Option<(Arc<str>, u64)>,
    /// Потоки чтения исходников.
    reader: SourceReader,
    src_rows: Vec<u32>,
    /// Файл, для которого собраны `src_rows` (путь найденного).
    src_rows_for: Option<PathBuf>,
    src_version: u64,
    src_table: TableState,
    src_cols: Vec<ColumnDef>,
    /// Прокрутить к строке цели на ближайшем кадре с файлом.
    scroll_pending: bool,
    counts: HashMap<u32, u64>,
    counts_key: Option<(Arc<str>, u64, u64, bool)>,
    counts_from_hot: bool,
}

impl SourceView {
    /// Показать стек объекта (горячие стеки остаются, если заданы тем же
    /// переходом — [`Self::set_hot`] после).
    pub(crate) fn set_subject(&mut self, subject: Option<StackSubject>) {
        self.subject = subject;
        self.manual = None;
        self.hot_query = None;
        self.hot = None;
        self.hot_requested = None;
        self.selected_hot = None;
        self.focus_subject = false;
        self.new_stack();
    }

    /// Горячие стеки; выделится группа со стеком объекта (если есть).
    pub(crate) fn set_hot(&mut self, query: Option<HotStacksQuery>) {
        if self.hot_query != query {
            self.hot = None;
            self.hot_requested = None;
            self.hot_rows.clear();
            self.hot_version += 1;
            self.hot_table.clear_selection();
        }
        self.hot_query = query;
        self.selected_hot = None;
        self.focus_subject = true;
        self.new_stack();
    }

    /// Только файл и строка.
    pub(crate) fn set_manual(&mut self, pos: SourcePos) {
        self.set_subject(None);
        self.target = Some(pos.clone());
        self.manual = Some(pos);
        self.scroll_pending = true;
    }

    fn new_stack(&mut self) {
        self.lines_key = None;
        self.selected_line = None;
        self.auto_pick = true;
        self.frame_table.clear_selection();
        if self.manual.is_none() {
            self.target = None;
        }
    }

    /// Забыть объект и результаты (другой захват); область остаётся.
    /// Идущее чтение исходника забывается: его результат (если придёт)
    /// ляжет в кэш, но вид не ждёт его вечно.
    pub(crate) fn reset(&mut self) {
        self.set_subject(None);
        self.lines.clear();
        self.lines_rows.clear();
        self.lines_version += 1;
        self.shown_stack = 0;
        self.counts_key = None;
        self.source_requested = None;
    }

    /// Исходник цели ещё читается.
    pub(crate) fn source_busy(&self) -> bool {
        self.source_requested.is_some()
    }

    /// Потоки чтения всё отдали (и заказали пробуждение).
    pub(crate) fn source_quiescent(&self) -> bool {
        self.reader.in_flight() == 0
    }

    /// Принять прочитанные исходники (начало кадра).
    pub(crate) fn poll_sources(&mut self) {
        let done: Vec<SourceOut> = self.reader.poll().collect();
        for out in done {
            self.accept_source(out);
        }
    }

    pub(crate) fn subject(&self) -> Option<StackSubject> {
        self.subject
    }

    pub(crate) fn hot_query(&self) -> Option<HotStacksQuery> {
        self.hot_query
    }

    pub(crate) fn hot(&self) -> Option<&HotStacks> {
        self.hot.as_ref().map(|h| &h.hot)
    }

    pub(crate) fn selected_hot(&self) -> Option<u32> {
        self.selected_hot
    }

    pub(crate) fn shown_stack(&self) -> Option<u32> {
        (self.shown_stack != 0).then_some(self.shown_stack)
    }

    pub(crate) fn line_hits(&self, line: u32) -> Option<u64> {
        self.counts.get(&line).copied()
    }

    pub(crate) fn target(&self) -> Option<&SourcePos> {
        self.target.as_ref()
    }

    /// Прочитанный файл цели.
    pub(crate) fn source_path(&self, map_version: u64) -> Option<&Path> {
        let t = self.target.as_ref()?;
        match &self.loaded(&t.file, map_version)?.result {
            Ok(f) => Some(&f.path),
            Err(_) => None,
        }
    }

    /// Канонический путь прочитанного файла для IDE.
    fn ide_path(&self, file: &Arc<str>, map_version: u64) -> Option<&Path> {
        let f = self.loaded(file, map_version)?.result.as_ref().ok()?;
        f.canonical.as_deref()
    }

    fn loaded(&self, file: &Arc<str>, map_version: u64) -> Option<&Loaded> {
        self.files
            .iter()
            .find(|l| l.file == *file && l.map_version == map_version)
    }

    pub(crate) fn accept_hot(&mut self, out: Box<HotOut>, took: Duration) {
        if Some(out.query) != self.hot_query {
            return;
        }
        self.hot_rows = (0..out.hot.rows.len()).collect();
        self.hot_version += 1;
        self.hot_took = took;
        if let Some(stack) = self.selected_hot {
            // Группа пережила пересчёт — выделение по стеку.
            self.hot_table.clear_selection();
            if let Some(i) = out.hot.rows.iter().position(|r| r.stack.raw() == stack) {
                self.hot_table.select(i);
            } else {
                self.selected_hot = None;
            }
        }
        self.hot = Some(out);
        self.counts_key = None;
    }

    pub(crate) fn accept_source(&mut self, out: SourceOut) {
        if self.source_requested.as_ref() == Some(&(out.file.clone(), out.map_version)) {
            self.source_requested = None;
        }
        self.files
            .retain(|l| !(l.file == out.file && l.map_version == out.map_version));
        self.files.insert(
            0,
            Loaded {
                file: out.file,
                map_version: out.map_version,
                result: out.result,
            },
        );
        // Кэш — по байтам: первый (только что прочитанный) остаётся всегда.
        let mut total = 0usize;
        let mut keep = 0usize;
        for (i, l) in self.files.iter().enumerate() {
            total += l.result.as_ref().map_or(0, |f| f.bytes());
            if i > 0 && total > SOURCE_CACHE_BYTES {
                break;
            }
            keep = i + 1;
        }
        self.files.truncate(keep);
        self.scroll_pending = true;
    }

    /// Выбрать строку стека: цель исходника — её место.
    fn pick_line(&mut self, i: usize) {
        let Some(l) = self.lines.get(i) else { return };
        self.selected_line = Some((l.depth, l.inline));
        self.auto_pick = false;
        if let Some(pos) = l.pos() {
            self.set_target(pos);
        } else {
            self.target = None;
        }
    }

    fn set_target(&mut self, pos: SourcePos) {
        if self.target.as_ref() != Some(&pos) {
            self.target = Some(pos);
            self.scroll_pending = true;
        }
    }
}

// ── Таблицы ────────────────────────────────────────────────────────────

struct FrameCtx<'a> {
    names: &'a Names<'a>,
    theme: &'a ProfTheme,
    lines: &'a [StackLine],
}

impl TableRowCtx<FrameCtx<'_>> for usize {
    fn cell(&self, ctx: &FrameCtx<'_>, col: usize, out: &mut String) {
        out.clear();
        let Some(l) = ctx.lines.get(*self) else {
            return;
        };
        match col {
            0 => match l.inline {
                Some(_) => out.push_str(&ctx.theme.strings.inline),
                None => {
                    let _ = write!(out, "{}", l.depth);
                }
            },
            1 => l.write_function(ctx.names, out),
            2 => l.write_location(out, false),
            3 => l.write_module(ctx.names, out),
            _ => {}
        }
    }

    fn cell_style(&self, ctx: &FrameCtx<'_>, col: usize) -> Option<CellStyle> {
        let l = ctx.lines.get(*self)?;
        let fg = if l.unresolved() {
            ctx.theme.stack_unresolved
        } else if l.inline.is_some() && col <= 2 {
            ctx.theme.stack_inline
        } else {
            return None;
        };
        Some(CellStyle {
            fg: Some(fg),
            bg: None,
        })
    }

    fn compare(&self, _ctx: &FrameCtx<'_>, other: &Self, _col: usize) -> std::cmp::Ordering {
        // Порядок кадров — порядок стека.
        self.cmp(other)
    }

    fn matches(&self, ctx: &FrameCtx<'_>, needle: &str) -> bool {
        let mut s = String::new();
        if let Some(l) = ctx.lines.get(*self) {
            l.write_function(ctx.names, &mut s);
        }
        crate::fmt::contains_ci(&s, needle)
    }

    fn hover_text(&self, ctx: &FrameCtx<'_>, _col: usize) -> Option<String> {
        let l = ctx.lines.get(*self)?;
        let mut s = hover_hint(ctx.names, ctx.theme, l);
        if l.pos().is_some() {
            s.push('\n');
            s.push_str(&ctx.theme.strings.ide_hint);
        }
        Some(s)
    }
}

fn frame_columns(theme: &ProfTheme) -> Vec<ColumnDef> {
    vec![
        ColumnDef::new("#")
            .fixed(56.0)
            .align(Align::Right)
            .mono(true)
            .sortable(false),
        ColumnDef::new(theme.strings.col_function.as_ref())
            .stretch(1.0)
            .min(160.0)
            .sortable(false),
        ColumnDef::new(theme.strings.col_location.as_ref())
            .fixed(150.0)
            .sortable(false),
        ColumnDef::new(theme.strings.col_module.as_ref())
            .fixed(150.0)
            .mono(true)
            .sortable(false),
    ]
}

struct HotCtx<'a> {
    names: &'a Names<'a>,
    hot: &'a HotStacks,
    theme: &'a ProfTheme,
}

impl HotCtx<'_> {
    fn share(&self, r: &HotStack) -> f64 {
        if self.hot.total_ns > 0 {
            r.total_ns as f64 / self.hot.total_ns as f64
        } else {
            r.count as f64 / self.hot.total.max(1) as f64
        }
    }
}

impl TableRowCtx<HotCtx<'_>> for usize {
    fn cell(&self, ctx: &HotCtx<'_>, col: usize, out: &mut String) {
        out.clear();
        let Some(r) = ctx.hot.rows.get(*self) else {
            return;
        };
        match col {
            0 => {
                // Место и ближайшие вызывающие: группы одного колсайта
                // различаются именно ими.
                let frames = ctx.names.frames(r.stack.raw());
                for (i, &a) in frames.iter().take(HOT_LABEL_FRAMES).enumerate() {
                    if i > 0 {
                        out.push_str(" ← ");
                    }
                    ctx.names.write_label(out, a);
                }
                if frames.len() > HOT_LABEL_FRAMES {
                    out.push_str(" ← …");
                }
            }
            1 => {
                let _ = write!(out, "{}", r.count);
            }
            2 if ctx.hot.total_ns > 0 => write_duration(out, r.total_ns),
            3 if ctx.hot.total_ns > 0 => write_duration(out, r.max_ns),
            2 | 3 => out.push('—'),
            4 => {
                let _ = write!(out, "{}", r.threads);
            }
            5 => {
                let _ = write!(out, "{:.1}%", ctx.share(r) * 100.0);
            }
            _ => {}
        }
    }

    fn compare(&self, ctx: &HotCtx<'_>, other: &Self, col: usize) -> std::cmp::Ordering {
        let (Some(a), Some(b)) = (ctx.hot.rows.get(*self), ctx.hot.rows.get(*other)) else {
            return std::cmp::Ordering::Equal;
        };
        match col {
            1 => a.count.cmp(&b.count),
            2 | 5 => a.total_ns.cmp(&b.total_ns).then(a.count.cmp(&b.count)),
            3 => a.max_ns.cmp(&b.max_ns),
            4 => a.threads.cmp(&b.threads),
            _ => std::cmp::Ordering::Equal,
        }
        .then(self.cmp(other))
    }

    fn matches(&self, ctx: &HotCtx<'_>, needle: &str) -> bool {
        let mut s = String::new();
        self.cell(ctx, 0, &mut s);
        crate::fmt::contains_ci(&s, needle)
    }

    fn key(&self, ctx: &HotCtx<'_>) -> Option<u64> {
        ctx.hot.rows.get(*self).map(|r| u64::from(r.stack.raw()))
    }

    fn hover_text(&self, ctx: &HotCtx<'_>, col: usize) -> Option<String> {
        (col == 0).then(|| {
            let r = ctx.hot.rows.get(*self)?;
            Some(stack_text(ctx.names, ctx.theme, r.stack.raw()))
        })?
    }
}

fn hot_columns(theme: &ProfTheme) -> Vec<ColumnDef> {
    let num = |s: &str| ColumnDef::new(s).fixed(84.0).align(Align::Right).mono(true);
    vec![
        ColumnDef::new(theme.strings.col_stack.as_ref())
            .stretch(1.0)
            .min(160.0),
        num(&theme.strings.col_events).fixed(86.0),
        num(&theme.strings.col_total),
        num(&theme.strings.col_max),
        num(&theme.strings.col_threads).fixed(80.0),
        num(&theme.strings.col_share).fixed(70.0),
    ]
}

struct SrcCtx<'a> {
    file: &'a SourceFile,
    counts: &'a HashMap<u32, u64>,
    target: Option<u32>,
    theme: &'a ProfTheme,
}

impl TableRowCtx<SrcCtx<'_>> for u32 {
    fn cell(&self, ctx: &SrcCtx<'_>, col: usize, out: &mut String) {
        out.clear();
        let line = *self + 1;
        match col {
            0 => {
                if let Some(n) = ctx.counts.get(&line) {
                    let _ = write!(out, "{n}");
                }
            }
            1 => {
                let _ = write!(out, "{line}");
            }
            2 => {
                let (line, cut) = ctx.file.shown_line(*self as usize);
                out.push_str(line);
                if cut {
                    out.push('…');
                }
            }
            _ => {}
        }
    }

    fn hover_text(&self, ctx: &SrcCtx<'_>, col: usize) -> Option<String> {
        let full = ctx.file.line(*self as usize);
        (col == 2 && full.len() > MAX_SHOWN_LINE).then(|| {
            format!(
                "{} {}",
                ctx.theme.strings.src_line_cut,
                full.chars().count()
            )
        })
    }

    fn row_style(&self, ctx: &SrcCtx<'_>) -> Option<RowStyle> {
        (ctx.target == Some(*self + 1)).then_some(RowStyle {
            bg: Some(ctx.theme.source_line_bg),
            fg: None,
            weak: false,
        })
    }

    fn cell_style(&self, ctx: &SrcCtx<'_>, col: usize) -> Option<CellStyle> {
        match col {
            0 => Some(CellStyle {
                fg: Some(ctx.theme.source_count),
                bg: None,
            }),
            1 => Some(CellStyle {
                fg: Some(ctx.theme.table.fg_dim),
                bg: None,
            }),
            _ => None,
        }
    }

    fn compare(&self, _ctx: &SrcCtx<'_>, other: &Self, _col: usize) -> std::cmp::Ordering {
        self.cmp(other)
    }

    fn matches(&self, ctx: &SrcCtx<'_>, needle: &str) -> bool {
        crate::fmt::contains_ci(ctx.file.line(*self as usize), needle)
    }
}

fn source_columns(theme: &ProfTheme) -> Vec<ColumnDef> {
    vec![
        ColumnDef::new(theme.strings.col_hits.as_ref())
            .fixed(56.0)
            .align(Align::Right)
            .mono(true)
            .sortable(false),
        ColumnDef::new(theme.strings.col_line.as_ref())
            .fixed(72.0)
            .align(Align::Right)
            .mono(true)
            .sortable(false),
        ColumnDef::new(theme.strings.view_source.as_ref())
            .stretch(1.0)
            .min(200.0)
            .mono(true)
            .sortable(false),
    ]
}

fn table_config(selection: Selection) -> TableConfig {
    TableConfig {
        selection,
        row_h: 18.0,
        ..TableConfig::default()
    }
}

// ── Вид ────────────────────────────────────────────────────────────────

/// Что сделать после отрисовки.
enum Act {
    Jump(SourcePos),
    Copy(u32),
}

pub(crate) fn show(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
    ev: &mut ProfEvents,
) {
    let symbols = st.symbols.clone();
    let names = Names::new(cap, symbols.as_deref()).show_internal(st.show_internal);
    let nkey = names_key(symbols.as_deref());
    let now = st.now_time;
    let window = st.window();
    let follow = st.follow;
    let map_version = st.source_map_version;
    let allow_remote = st.allow_remote_sources;
    let hide = names.hides_internal();
    let dragging = ui.ctx().input(|i| i.pointer.any_down()) || st.cam.is_animating();

    // Горячие стеки: запрос — смена запроса/области/символов сразу, новые
    // данные — с троттлингом (как у других видов анализа).
    let hot_busy = st.jobs.busy(Kind::Hot);
    if let Some(query) = st.source.hot_query {
        let data_gen = st.data_gen(cap, st.source.hot_window_only);
        let v = &mut st.source;
        let key = HotKey {
            generation: data_gen,
            window: v.hot_window_only.then_some(window),
            query,
            symbols: nkey.0,
        };
        let changed = v.hot_requested.is_none_or(|k| {
            k.query != key.query
                || k.symbols != key.symbols
                || k.window.is_some() != key.window.is_some()
                || (k.window != key.window && !follow && !dragging)
        });
        let stale = crate::jobs::throttle(
            ui.ctx(),
            cfg.analysis_refresh_ms,
            now,
            v.hot_requested_at,
            v.hot_requested != Some(key) && !hot_busy && !dragging,
        );
        if changed || stale {
            v.hot_requested = Some(key);
            v.hot_requested_at = now;
            let range = key.window.unwrap_or_else(|| cap.time_range());
            let job = HotJob {
                query,
                range,
                symbolizer: symbols.as_ref().map(|s| Arc::clone(s.symbolizer())),
            };
            st.submit_job(ui.ctx(), cap, Request::Hot(Box::new(job)));
        }
    }

    // Стек: выбранная группа горячих стеков, иначе — объект.
    let v = &mut st.source;
    let subject = v.subject.map(|s| (s, resolve_subject(cap, s)));
    let stack = v
        .selected_hot
        .or(match subject {
            Some((_, Resolved::Stack(id))) => Some(id),
            _ => None,
        })
        .unwrap_or(0);
    // Горячие стеки без стека объекта — показать самую тяжёлую группу.
    let stack = if stack == 0
        && v.selected_hot.is_none()
        && let Some(first) = v.hot.as_deref().and_then(|h| h.hot.rows.first())
    {
        v.selected_hot = Some(first.stack.raw());
        v.hot_table.clear_selection();
        v.hot_table.select(0);
        first.stack.raw()
    } else {
        stack
    };
    if stack != v.shown_stack {
        v.shown_stack = stack;
        v.new_stack();
    }
    // Горячие стеки открыты переходом от объекта — выделить его группу.
    if v.focus_subject
        && let Some(h) = v.hot.as_deref()
    {
        v.focus_subject = false;
        if let Some(i) = h.hot.rows.iter().position(|r| r.stack.raw() == stack) {
            v.hot_table.clear_selection();
            v.hot_table.select(i);
            v.hot_table.scroll_to_row(i);
        }
    }
    if v.lines_key != Some((stack, nkey, hide)) {
        v.lines_key = Some((stack, nkey, hide));
        expand(&names, names.frames(stack), &mut v.lines);
        v.lines_rows = (0..v.lines.len()).collect();
        v.lines_version += 1;
        // Выбор строки — по (кадр, встроенная): развёртка встроенных
        // меняет индексы, когда символы приходят.
        v.frame_table.clear_selection();
        if let Some(sel) = v.selected_line
            && let Some(i) = v.lines.iter().position(|l| (l.depth, l.inline) == sel)
        {
            v.frame_table.select(i);
            if let Some(pos) = v.lines[i].pos() {
                v.set_target(pos);
            }
        } else if v.auto_pick
            && let Some(i) = v
                .lines
                .iter()
                .position(|l| l.inline.is_none() && l.pos().is_some())
                .or_else(|| v.lines.iter().position(|l| l.pos().is_some()))
        {
            // Первая физическая функция с файлом — код программы (у
            // встроенной цепочки её строка — место вызова цепочки).
            v.pick_line(i);
            v.frame_table.select(i);
            v.frame_table.scroll_to_row(i);
        }
    }

    // Исходник цели: прочитать своим потоком, если ещё нет (потоков
    // чтения заняты все — повтор по событию «файл прочитан»).
    if let Some(pos) = v.target.clone()
        && v.loaded(&pos.file, map_version).is_none()
        && v.source_requested.as_ref() != Some(&(pos.file.clone(), map_version))
    {
        let job = SourceJob {
            candidates: source_candidates(&pos.file, &st.source_map),
            file: pos.file.clone(),
            map_version,
            allow_remote,
        };
        if v.reader.start(ui.ctx(), job) {
            v.source_requested = Some((pos.file, map_version));
        }
    }

    let mut act: Option<Act> = None;
    let hot_failed = st.job_error(Kind::Hot).map(str::to_owned);
    let show_internal = &mut st.show_internal;
    let v = &mut st.source;

    // ── Шапка ──
    let head_h = 26.0;
    let head = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + head_h));
    ui.painter().rect_filled(head, 0.0, theme.strip_bg);
    ui.scope_builder(
        UiBuilder::new().max_rect(head.shrink2(vec2(6.0, 2.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                let title = match (v.subject, &v.manual) {
                    (Some(s), _) => subject_title(cap, theme, s),
                    (None, Some(_)) => theme.strings.src_subject_file.to_string(),
                    (None, None) => String::new(),
                };
                if !title.is_empty() {
                    ui.label(RichText::new(title).strong().color(theme.text));
                }
                if stack != 0 {
                    ui.label(
                        RichText::new(format!(
                            "{} {}",
                            names.frames(stack).len(),
                            theme.strings.frames
                        ))
                        .color(theme.text_weak),
                    );
                    if ui.button(theme.strings.copy_stack.as_ref()).clicked() {
                        act = Some(Act::Copy(stack));
                    }
                }
                if let Some(pos) = v.target.clone() {
                    let found = v.ide_path(&pos.file, map_version).is_some();
                    let b = ui
                        .add_enabled(found, egui::Button::new(theme.strings.open_in_ide.as_ref()))
                        .on_disabled_hover_text(theme.strings.ide_needs_file.as_ref());
                    if b.clicked() {
                        act = Some(Act::Jump(pos));
                    }
                }
                if ui
                    .checkbox(show_internal, theme.strings.show_internal.as_ref())
                    .changed()
                {
                    ui.ctx().request_repaint();
                }
                if v.hot_query.is_some() {
                    ui.separator();
                    ui.selectable_value(
                        &mut v.hot_window_only,
                        true,
                        theme.strings.scope_window.as_ref(),
                    );
                    ui.selectable_value(
                        &mut v.hot_window_only,
                        false,
                        theme.strings.scope_history.as_ref(),
                    );
                }
                ui.separator();
                let sym = match symbols.as_deref() {
                    None => Some(theme.strings.sym_off.to_string()),
                    Some(s) if s.pending() > 0 => {
                        Some(format!("{} {}", theme.strings.sym_pending, s.pending()))
                    }
                    Some(_) => None,
                };
                if let Some(s) = sym {
                    ui.label(RichText::new(s).color(theme.text_weak));
                }
            });
        },
    );
    let body = Rect::from_min_max(pos2(rect.left(), head.bottom()), rect.max);
    if v.subject.is_none() && v.manual.is_none() && v.hot_query.is_none() {
        placeholder(ui, body, theme, &theme.strings.src_no_subject);
        return;
    }

    // ── Левая колонка: горячие стеки и кадры; правая — исходник ──
    let has_left = v.manual.is_none();
    let split_x = if has_left {
        body.left()
            + (body.width() * 0.46)
                .clamp(240.0, 900.0)
                .min(body.width() - 120.0)
    } else {
        body.left()
    };
    let left = Rect::from_min_max(body.min, pos2(split_x, body.bottom()));
    let right = Rect::from_min_max(
        pos2(split_x + if has_left { 4.0 } else { 0.0 }, body.top()),
        body.max,
    );
    if has_left {
        ui.painter().vline(
            split_x + 2.0,
            body.y_range(),
            egui::Stroke::new(1.0, theme.separator),
        );
        let frames_rect = if let Some(query) = v.hot_query {
            let hot_h = (left.height() * 0.42).clamp(80.0, 360.0);
            let hot_rect = Rect::from_min_max(left.min, pos2(left.right(), left.top() + hot_h));
            hot_ui(
                ui,
                id,
                hot_rect,
                cap,
                theme,
                &names,
                query,
                hot_busy,
                hot_failed.as_deref(),
                v,
            );
            Rect::from_min_max(pos2(left.left(), hot_rect.bottom() + 2.0), left.max)
        } else {
            left
        };
        frames_ui(
            ui,
            id,
            frames_rect,
            theme,
            &names,
            subject,
            stack,
            v,
            &mut act,
        );
    }
    let busy = v.source_busy();
    source_ui(ui, id, right, theme, &names, map_version, busy, v, &mut act);

    match act {
        Some(Act::Jump(pos)) => {
            ev.source_jump = jump_of(&st.source, &pos, map_version);
        }
        Some(Act::Copy(stack)) => ui.ctx().copy_text(stack_text(&names, theme, stack)),
        None => {}
    }
}

/// Событие «открыть в IDE» — только для файла, найденного на диске:
/// канонический путь обычного файла (не сетевой без разрешения). Путь,
/// как записан в символах, наружу не уходит: по двойному клику внешняя
/// программа открыла бы что угодно из чужих данных.
fn jump_of(v: &SourceView, pos: &SourcePos, map_version: u64) -> Option<SourceJump> {
    let file = v.ide_path(&pos.file, map_version)?;
    Some(SourceJump {
        file: file.display().to_string(),
        line: pos.line,
        column: pos.column,
    })
}

#[allow(clippy::too_many_arguments)]
fn hot_ui(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    cap: &Capture,
    theme: &ProfTheme,
    names: &Names<'_>,
    query: HotStacksQuery,
    busy: bool,
    failed: Option<&str>,
    v: &mut SourceView,
) {
    let bar_h = 22.0;
    let bar = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + bar_h));
    ui.scope_builder(
        UiBuilder::new().max_rect(bar.shrink2(vec2(6.0, 1.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(
                    RichText::new(hot_title(cap, theme, query))
                        .strong()
                        .color(theme.text),
                );
                if let Some((s, color)) =
                    crate::jobs::job_status(theme, busy, failed, v.hot.is_some())
                {
                    ui.label(RichText::new(s).color(color));
                } else if let Some(h) = v.hot.as_deref() {
                    let mut s = format!(
                        "{} · {:.0}% {} · {} {}",
                        h.hot.rows.len(),
                        h.hot.coverage() * 100.0,
                        theme.strings.hot_coverage,
                        h.hot.without_stack,
                        theme.strings.hot_without
                    );
                    let _ = write!(s, " · {} ", theme.strings.took);
                    write_duration(&mut s, u64::try_from(v.hot_took.as_nanos()).unwrap_or(0));
                    ui.label(RichText::new(s).color(theme.text_weak));
                    if h.counted.partial() {
                        ui.label(
                            RichText::new(counted_text(theme, &h.counted)).color(theme.msg_warn),
                        );
                    }
                }
            });
        },
    );
    let rect = Rect::from_min_max(pos2(rect.left(), bar.bottom()), rect.max);
    let Some(out) = v.hot.as_deref() else {
        placeholder(
            ui,
            rect,
            theme,
            &crate::jobs::pending_text(theme, failed, busy),
        );
        return;
    };
    if out.hot.rows.is_empty() {
        placeholder(ui, rect, theme, &theme.strings.hot_none);
        return;
    }
    if v.hot_cols.len() != 6 || v.hot_cols[0].name != theme.strings.col_stack.as_ref() {
        v.hot_cols = hot_columns(theme);
    }
    let ctx = HotCtx {
        names,
        hot: &out.hot,
        theme,
    };
    let events = ui
        .scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            virtual_table_with(
                ui,
                id.with("src-hot"),
                &v.hot_rows,
                &ctx,
                v.hot_version,
                &v.hot_cols,
                &table_config(Selection::Single),
                &theme.table,
                &mut v.hot_table,
            )
        })
        .inner;
    if let Some(i) = events.clicked.or(events.activated)
        && let Some(r) = out.hot.rows.get(i)
    {
        v.selected_hot = Some(r.stack.raw());
    }
}

/// «счётчики строк: учтено N из M групп · X % событий».
pub(crate) fn counted_text(theme: &ProfTheme, c: &Counted) -> String {
    let share = if c.of_events > 0 {
        c.events as f64 / c.of_events as f64 * 100.0
    } else {
        100.0
    };
    format!(
        "{} {} / {} {} · {share:.1}% {}",
        theme.strings.hot_counted,
        c.groups,
        c.of_groups,
        theme.strings.hot_groups,
        theme.strings.hot_events
    )
}

#[allow(clippy::too_many_arguments)]
fn frames_ui(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    theme: &ProfTheme,
    names: &Names<'_>,
    subject: Option<(StackSubject, Resolved)>,
    stack: u32,
    v: &mut SourceView,
    act: &mut Option<Act>,
) {
    if stack == 0 {
        let text = match subject {
            Some((_, Resolved::Gone)) => theme.strings.src_gone.as_ref(),
            Some((StackSubject::Message { .. } | StackSubject::MessageInstance(_), _)) => {
                theme.strings.msg_no_stack.as_ref()
            }
            Some((StackSubject::LockWait { .. }, _)) => theme.strings.wait_no_stack.as_ref(),
            Some(_) => theme.strings.src_no_stack.as_ref(),
            None => theme.strings.src_no_subject.as_ref(),
        };
        placeholder(ui, rect, theme, text);
        return;
    }
    if v.frame_cols.len() != 4 || v.frame_cols[1].name != theme.strings.col_function.as_ref() {
        v.frame_cols = frame_columns(theme);
    }
    let ctx = FrameCtx {
        names,
        theme,
        lines: &v.lines,
    };
    let events = ui
        .scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            virtual_table_with(
                ui,
                id.with("src-frames"),
                &v.lines_rows,
                &ctx,
                v.lines_version,
                &v.frame_cols,
                &table_config(Selection::Single),
                &theme.table,
                &mut v.frame_table,
            )
        })
        .inner;
    if let Some(i) = events.clicked {
        v.pick_line(i);
    }
    if let Some(i) = events.double_clicked.or(events.activated)
        && let Some(pos) = v.lines.get(i).and_then(StackLine::pos)
    {
        v.pick_line(i);
        // Файл ещё не прочитан — событие уйдёт, когда он найдётся (иначе
        // — никогда: путь из символов наружу не отдаётся).
        *act = Some(Act::Jump(pos));
    }
}

/// Счётчики строк файла цели: горячие стеки (если посчитаны с символами),
/// иначе — строки показанного стека.
fn sync_counts(v: &mut SourceView, file: &Arc<str>) {
    let from_hot = v.hot.as_deref().is_some_and(|h| !h.lines.is_empty());
    let key = (file.clone(), v.lines_version, v.hot_version, from_hot);
    if v.counts_key.as_ref() == Some(&key) {
        return;
    }
    v.counts_key = Some(key);
    v.counts.clear();
    v.counts_from_hot = from_hot;
    if from_hot {
        if let Some(c) = v.hot.as_deref().and_then(|h| h.lines.get(file)) {
            v.counts.clone_from(c);
        }
        return;
    }
    for l in &v.lines {
        if let Some(p) = l.pos()
            && p.file == *file
        {
            *v.counts.entry(p.line).or_default() += 1;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn source_ui(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    theme: &ProfTheme,
    _names: &Names<'_>,
    map_version: u64,
    busy: bool,
    v: &mut SourceView,
    act: &mut Option<Act>,
) {
    let Some(pos) = v.target.clone() else {
        let text = if v.shown_stack != 0 {
            theme.strings.src_no_file.as_ref()
        } else {
            ""
        };
        placeholder(ui, rect, theme, text);
        return;
    };
    sync_counts(v, &pos.file);
    let bar_h = 22.0;
    let bar = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + bar_h));
    ui.painter().rect_filled(bar, 0.0, theme.strip_bg);
    let loaded = v
        .files
        .iter()
        .position(|l| l.file == pos.file && l.map_version == map_version);
    ui.scope_builder(
        UiBuilder::new().max_rect(bar.shrink2(vec2(6.0, 1.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                let path = loaded
                    .and_then(|i| v.files[i].result.as_ref().ok())
                    .map_or_else(|| pos.file.to_string(), |f| f.path.display().to_string());
                let mut s = format!("{path} · {} {}", theme.strings.src_line, pos.line);
                if let Some(c) = pos.column {
                    let _ = write!(s, ":{c}");
                }
                if !v.counts.is_empty() {
                    s.push_str(" · ");
                    s.push_str(if v.counts_from_hot {
                        &theme.strings.src_counts_hot
                    } else {
                        &theme.strings.src_counts_stack
                    });
                }
                ui.add(egui::Label::new(RichText::new(s).color(theme.text_weak)).truncate());
            });
        },
    );
    let rect = Rect::from_min_max(pos2(rect.left(), bar.bottom()), rect.max);
    let Some(i) = loaded else {
        let text = if busy {
            theme.strings.src_loading.to_string()
        } else {
            theme.strings.computing.to_string()
        };
        placeholder(ui, rect, theme, &text);
        return;
    };
    let file = match &v.files[i].result {
        Ok(f) => Arc::clone(f),
        Err(e) => {
            not_found_ui(ui, rect, theme, &pos.file, e);
            return;
        }
    };
    if v.src_rows_for.as_deref() != Some(file.path.as_path()) || v.src_rows.len() != file.len() {
        v.src_rows_for = Some(file.path.clone());
        v.src_rows = (0..u32::try_from(file.len()).unwrap_or(u32::MAX)).collect();
        v.src_version += 1;
        v.src_table.clear_selection();
        v.scroll_pending = true;
    }
    if std::mem::take(&mut v.scroll_pending) && pos.line > 0 {
        v.src_table.scroll_to_row(pos.line as usize - 1);
    }
    if v.src_cols.len() != 3 || v.src_cols[1].name != theme.strings.col_line.as_ref() {
        v.src_cols = source_columns(theme);
    }
    let ctx = SrcCtx {
        file: &file,
        counts: &v.counts,
        target: Some(pos.line),
        theme,
    };
    let events = ui
        .scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            virtual_table_with(
                ui,
                id.with("src-lines"),
                &v.src_rows,
                &ctx,
                v.src_version,
                &v.src_cols,
                &table_config(Selection::Single),
                &theme.table,
                &mut v.src_table,
            )
        })
        .inner;
    if let Some(row) = events.double_clicked.or(events.activated) {
        *act = Some(Act::Jump(SourcePos {
            file: pos.file.clone(),
            line: u32::try_from(row + 1).unwrap_or(u32::MAX),
            column: None,
        }));
    }
}

fn not_found_ui(ui: &mut Ui, rect: Rect, theme: &ProfTheme, file: &str, e: &SourceError) {
    let mut s = String::new();
    match e {
        SourceError::NotFound(tried) => {
            let _ = writeln!(s, "{}: {file}", theme.strings.src_not_found);
            let _ = writeln!(s, "{}:", theme.strings.src_tried);
            for p in tried {
                let _ = writeln!(s, "  {}", p.display());
            }
            s.push_str(&theme.strings.src_map_hint);
        }
        SourceError::Remote(p) => {
            let _ = writeln!(s, "{}: {}", theme.strings.src_remote, p.display());
            s.push_str(&theme.strings.src_map_hint);
        }
        SourceError::TooBig(p, n) => {
            let _ = write!(
                s,
                "{}: {} ({} B)",
                theme.strings.src_too_big,
                p.display(),
                n
            );
        }
        SourceError::NotAFile(p) => {
            let _ = write!(s, "{}: {}", p.display(), theme.strings.not_a_file);
        }
        SourceError::Io(p, m) => {
            let _ = write!(s, "{}: {m}", p.display());
        }
    }
    ui.scope_builder(UiBuilder::new().max_rect(rect.shrink(10.0)), |ui| {
        ui.label(RichText::new(s).color(theme.text_weak));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_message_subject_keeps_second_same_tick_stack_without_legacy_fallback() {
        use prof_core::{Level, LocationId, format::BlockWriter};
        let mut cap = Capture::new();
        let mut writer = BlockWriter::new();
        writer.begin(Vec::new(), 1, 0, 0);
        writer.message_stacked(10, Level::Info, None, LocationId::from_raw(1), "first", 1);
        writer.message_stacked(10, Level::Info, None, LocationId::from_raw(1), "second", 2);
        cap.ingest_block(&writer.finish());
        let exact = cap.lane(1).unwrap().message_ref(1).unwrap();
        assert_eq!(
            resolve_subject(&cap, StackSubject::MessageInstance(exact)),
            Resolved::Stack(2)
        );
        assert_eq!(
            resolve_subject(
                &cap,
                StackSubject::Message {
                    thread_id: 1,
                    time_ns: 10
                }
            ),
            Resolved::Stack(1),
            "legacy API сохраняет семантику первого tick"
        );
        let theme = ProfTheme::dark().english();
        assert!(
            subject_title(&cap, &theme, StackSubject::MessageInstance(exact)).contains("second")
        );
        cap.retain_since(11);
        assert_eq!(
            resolve_subject(&cap, StackSubject::MessageInstance(exact)),
            Resolved::Gone
        );
        assert!(
            subject_title(&cap, &theme, StackSubject::MessageInstance(exact))
                .contains(theme.strings.message_expired.as_ref())
        );
    }

    #[test]
    fn parse_expands_tabs_and_handles_crlf_and_bom() {
        let f = SourceFile::parse(
            PathBuf::from("a.rs"),
            b"\xEF\xBB\xBFfn a() {\r\n\tlet x = 1;\r\n}\n",
        );
        assert_eq!(f.len(), 3);
        assert_eq!(f.line(0), "fn a() {");
        assert_eq!(f.line(1), "    let x = 1;");
        assert_eq!(f.line(2), "}");
        assert_eq!(f.line(3), "");
        let f = SourceFile::parse(PathBuf::from("b.rs"), b"a\tb\n\n");
        assert_eq!((f.len(), f.line(0), f.line(1)), (2, "a   b", ""));
        let f = SourceFile::parse(PathBuf::from("c.rs"), b"");
        assert_eq!(f.len(), 1);
    }

    #[test]
    fn path_map_rewrites_prefix_on_component_boundary() {
        let map = vec![
            (r"C:\build\agent".to_owned(), r"D:\src".to_owned()),
            ("/rustc/abc".to_owned(), "/opt/rust".to_owned()),
        ];
        let c: Vec<PathBuf> = source_candidates(r"C:\build\agent\app\src\main.rs", &map)
            .into_iter()
            .map(|c| c.path)
            .collect();
        assert_eq!(
            c,
            vec![
                PathBuf::from(r"D:\src")
                    .join("app")
                    .join("src")
                    .join("main.rs"),
                PathBuf::from(r"C:\build\agent\app\src\main.rs"),
            ]
        );
        // Граница компонента: `agent2` — не префикс `agent`.
        let c = source_candidates(r"C:\build\agent2\x.rs", &map);
        assert_eq!(c, vec![data(r"C:\build\agent2\x.rs")]);
        let c = source_candidates("/rustc/abc/library/core/src/ops.rs", &map);
        assert!(!c[0].from_data, "переотображение — путь пользователя");
        assert_eq!(
            c[0].path,
            PathBuf::from("/opt/rust")
                .join("library")
                .join("core")
                .join("src")
                .join("ops.rs")
        );
        // Пустые записи пропускаются.
        let c = source_candidates(
            "x.rs",
            &[(String::new(), "y".into()), ("x".into(), " ".into())],
        );
        assert_eq!(c, vec![data("x.rs")]);
    }

    #[cfg(windows)]
    #[test]
    fn path_map_is_case_and_separator_insensitive_on_windows() {
        let map = vec![("c:/BUILD/".to_owned(), r"D:\src".to_owned())];
        let c = source_candidates(r"C:\build\m.rs", &map);
        assert_eq!(c[0].path, PathBuf::from(r"D:\src").join("m.rs"));
    }

    fn data(p: &str) -> Candidate {
        Candidate {
            path: PathBuf::from(p),
            from_data: true,
        }
    }

    #[test]
    fn missing_file_lists_the_candidates() {
        let tried = vec![data("Z:/nope/a.rs"), data("nope/a.rs")];
        assert_eq!(
            load_source(&tried, false).unwrap_err(),
            SourceError::NotFound(tried.iter().map(|c| c.path.clone()).collect())
        );
    }

    #[test]
    fn remote_and_device_paths_are_recognized_by_text() {
        for p in [
            r"\\server\share\a.rs",
            "//server/share/a.rs",
            r"\\?\UNC\server\share\a.rs",
            r"\\.\PhysicalDrive0",
            r"\\?\GLOBALROOT\Device\x",
            r"\/server/share/a.rs",
        ] {
            assert!(is_remote_or_device(Path::new(p)), "{p}");
        }
        for p in [
            r"C:\src\a.rs",
            r"\\?\C:\src\a.rs",
            "src/a.rs",
            "/home/u/a.rs",
        ] {
            assert!(!is_remote_or_device(Path::new(p)), "{p}");
        }
        #[cfg(windows)]
        for p in [
            r"C:\src\con.rs",
            r"C:\src\NUL",
            r"C:\src\com1.txt",
            r"C:\x\LPT9",
        ] {
            assert!(is_remote_or_device(Path::new(p)), "{p}");
        }
        #[cfg(windows)]
        assert!(!is_remote_or_device(Path::new(r"C:\src\console.rs")));
    }

    /// Путь UNC из данных не открывается вовсе (ни `metadata`, ни чтение):
    /// сразу «сетевой путь», даже если хост доступен.
    #[test]
    fn remote_path_from_data_is_not_opened() {
        let c = vec![data(r"\\127.0.0.1\c$\Windows\win.ini")];
        assert!(matches!(
            load_source(&c, false),
            Err(SourceError::Remote(_))
        ));
    }

    #[test]
    fn mapped_rest_cannot_escape_the_target_dir() {
        let map = vec![(r"C:\build".to_owned(), r"D:\src".to_owned())];
        for f in [
            r"C:\build\..\..\Windows\a.rs",
            r"C:\build\x\C:\Windows\a.rs",
            r"C:\build\.\a.rs",
        ] {
            let c = source_candidates(f, &map);
            assert_eq!(c.len(), 1, "{f}: только путь как записан");
            assert!(c[0].from_data);
        }
    }

    #[test]
    fn size_limit_is_checked_on_the_open_handle_and_while_reading() {
        let dir = std::env::temp_dir().join(format!("egui-prof-src-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let big = dir.join("big.rs");
        let f = std::fs::File::create(&big).unwrap();
        f.set_len(MAX_SOURCE_BYTES + 1).unwrap();
        drop(f);
        let c = vec![Candidate {
            path: big.clone(),
            from_data: true,
        }];
        assert!(matches!(
            load_source(&c, false),
            Err(SourceError::TooBig(_, n)) if n == MAX_SOURCE_BYTES + 1
        ));
        let small = dir.join("small.rs");
        std::fs::write(&small, "fn main() {}\n").unwrap();
        let c = vec![Candidate {
            path: small.clone(),
            from_data: true,
        }];
        let f = load_source(&c, false).unwrap();
        assert_eq!(f.line(0), "fn main() {}");
        let canon = f.canonical.clone().expect("канонический путь");
        assert!(canon.is_absolute() && !canon.to_string_lossy().starts_with(r"\\"));
        // Каталог — не файл.
        let c = vec![Candidate {
            path: dir.clone(),
            from_data: true,
        }];
        assert!(matches!(
            load_source(&c, false),
            Err(SourceError::NotFound(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Чтение, которое так и не вернулось (или вернулось ошибкой), не
    /// оставляет вид навсегда «вычисляется»: ошибка снимает запрос, смена
    /// захвата (`reset`) — тоже.
    #[test]
    fn source_request_is_cleared_by_error_and_reset() {
        let mut v = SourceView::default();
        let file: Arc<str> = "a.rs".into();
        v.source_requested = Some((file.clone(), 0));
        assert!(v.source_busy());
        v.accept_source(SourceOut {
            file: file.clone(),
            map_version: 0,
            result: Err(SourceError::Io(PathBuf::from("a.rs"), "x".into())),
        });
        assert!(!v.source_busy(), "ошибка — не вечное «вычисляется»");
        v.source_requested = Some((file, 0));
        v.reset();
        assert!(!v.source_busy(), "reset забывает запрос");
    }

    /// Кэш прочитанных исходников — по байтам текста: большой файл
    /// вытесняет прежние, текущий остаётся всегда.
    #[test]
    fn source_cache_is_bounded_by_bytes() {
        let mut v = SourceView::default();
        let big = "x".repeat(SOURCE_CACHE_BYTES / 2 + 1);
        for i in 0..4 {
            v.accept_source(SourceOut {
                file: format!("f{i}.rs").into(),
                map_version: 0,
                result: Ok(Arc::new(SourceFile::parse(
                    PathBuf::from("f.rs"),
                    big.as_bytes(),
                ))),
            });
        }
        assert_eq!(v.files.len(), 1, "два больших не помещаются");
        assert_eq!(&*v.files[0].file, "f3.rs", "текущий остаётся");
        for i in 0..20 {
            v.accept_source(SourceOut {
                file: format!("s{i}.rs").into(),
                map_version: 0,
                result: Ok(Arc::new(SourceFile::parse(
                    PathBuf::from("s.rs"),
                    b"fn a() {}",
                ))),
            });
        }
        assert!(v.files.len() >= 20, "маленьких — много");
    }

    /// Чтение идёт своим потоком, не очередью анализа: результат приходит
    /// в вид, поток затихает.
    #[test]
    fn reader_threads_deliver_and_quiesce() {
        let ctx = egui::Context::default();
        let mut v = SourceView::default();
        let job = SourceJob {
            file: "nope.rs".into(),
            map_version: 0,
            candidates: vec![Candidate {
                path: std::env::temp_dir()
                    .join("egui-prof-no-such-dir")
                    .join("nope.rs"),
                from_data: true,
            }],
            allow_remote: false,
        };
        assert!(v.reader.start(&ctx, job));
        v.source_requested = Some(("nope.rs".into(), 0));
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while v.source_busy() {
            assert!(std::time::Instant::now() < deadline, "чтение зависло");
            std::thread::sleep(Duration::from_millis(1));
            v.poll_sources();
        }
        assert!(matches!(v.files[0].result, Err(SourceError::NotFound(_))));
        while !v.source_quiescent() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
    }

    #[test]
    fn long_lines_are_cut_for_display_on_a_char_boundary() {
        let line = "й".repeat(MAX_SHOWN_LINE);
        let f = SourceFile::parse(PathBuf::from("a.rs"), line.as_bytes());
        let (shown, cut) = f.shown_line(0);
        assert!(cut && shown.len() <= MAX_SHOWN_LINE && shown.len() >= MAX_SHOWN_LINE - 1);
        assert_eq!(f.line(0).len(), line.len(), "полная строка — для поиска");
        let f = SourceFile::parse(PathBuf::from("b.rs"), b"short");
        assert_eq!(f.shown_line(0), ("short", false));
    }
}
