//! Символы стеков для панели.
//!
//! [`ProfSymbols`] — фоновая символизация (`prof_symbols::SymbolService`:
//! поток `prof-symbols`, внутренний для учёта памяти) с событием «символы
//! готовы»: каждая готовая пачка адресов увеличивает поколение символов и
//! будит вьюпорты, где панель рисовалась (`Context::request_repaint_of`), —
//! без таймеров и опроса; в простое кадров нет.
//!
//! [`Names`] — имена кадров в кадре UI: только кэш символизатора или
//! постановка в очередь с приоритетом «видимые» (`Lookup::Pending`) — кадр
//! никогда не ждёт PDB. Пока символа нет, кадр подписан
//! `модуль+0xсмещение`; по событию панель перерисовывается и видит имя.
//! Адреса стеков — адреса возврата (`AddressKind::Return`).

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use egui::{Context, ViewportId};
use prof_core::Capture;
use prof_core::analysis::FrameNames;
use prof_symbols::{
    AddressKind, ErrorKind, Frame, InlineLabel, LabelStyle, Lookup, ModuleInfo, ModuleStatus,
    Precision, Priority, SymbolConfig, SymbolError, SymbolService, Symbolizer,
};

use crate::theme::ProfTheme;

/// Номера экземпляров [`ProfSymbols`] (ключ кэшей видов: другой
/// символизатор — другие имена).
static NEXT_UID: AtomicU64 = AtomicU64::new(1);

/// Кого будить событием «символы готовы».
#[derive(Default)]
struct Wake {
    /// Готовых пачек (поколение имён): смена — кэши подписей устарели.
    generation: AtomicU64,
    /// Вьюпорты, где рисовалась панель с этими символами.
    targets: Mutex<Vec<(Context, ViewportId)>>,
}

impl Wake {
    /// Событие сервиса (поток `prof-symbols`): новое поколение и кадр
    /// каждому вьюпорту.
    fn ready(&self) {
        self.generation.fetch_add(1, Ordering::Release);
        // Копия списка — контексты будятся без своего замка (egui берёт
        // замок контекста внутри `request_repaint_of`).
        let targets = self
            .targets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        for (ctx, viewport) in targets {
            ctx.request_repaint_of(viewport);
        }
    }
}

/// Символизация стеков для панели (см. модуль): общий
/// [`prof_symbols::Symbolizer`] (кэш кадров, модули) и фоновый
/// [`prof_symbols::SymbolService`]. Один экземпляр (`Arc`) можно отдать
/// сколько угодно панелям — вкладкам вьюера, окнам приложения.
///
/// По умолчанию символизации в панели нет (кадры — `модуль+смещение`):
/// её включает приложение — [`crate::ProfState::set_symbols`] или
/// [`crate::ProfPanel::with_symbols`]. Поиск — только локальные файлы
/// ([`SymbolConfig`]: путь PDB из модуля, каталог модуля, каталоги
/// символов, кэш); сеть — только фичей `symbol-server` и явным
/// `SymbolConfig::servers`.
///
/// ```no_run
/// # fn demo(state: &mut egui_prof::ProfState) -> std::io::Result<()> {
/// use std::sync::Arc;
/// use egui_prof::ProfSymbols;
/// use egui_prof::prof_symbols::SymbolConfig;
///
/// let symbols = ProfSymbols::new(SymbolConfig::new().with_env())?;
/// state.set_symbols(Some(Arc::new(symbols)));
/// # Ok(()) }
/// ```
pub struct ProfSymbols {
    service: SymbolService,
    wake: Arc<Wake>,
    uid: u64,
}

impl std::fmt::Debug for ProfSymbols {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProfSymbols")
            .field("uid", &self.uid)
            .field("generation", &self.generation())
            .field("service", &self.service)
            .finish_non_exhaustive()
    }
}

impl ProfSymbols {
    /// Символизатор с настройками поиска и фоновый поток символизации.
    ///
    /// # Errors
    ///
    /// Поток `prof-symbols` не создан.
    pub fn new(config: SymbolConfig) -> std::io::Result<Self> {
        Self::with_symbolizer(Arc::new(Symbolizer::new(config)))
    }

    /// Локальные символы: [`SymbolConfig::default`] и локальные каталоги
    /// `_NT_SYMBOL_PATH` (URL серверов из переменной отбрасываются).
    ///
    /// # Errors
    ///
    /// Поток `prof-symbols` не создан.
    pub fn local() -> std::io::Result<Self> {
        Self::new(SymbolConfig::new().with_env())
    }

    /// Поверх готового (общего) символизатора.
    ///
    /// # Errors
    ///
    /// Поток `prof-symbols` не создан.
    pub fn with_symbolizer(symbolizer: Arc<Symbolizer>) -> std::io::Result<Self> {
        let wake = Arc::new(Wake::default());
        let w = Arc::clone(&wake);
        let service = SymbolService::new(symbolizer, move |_| w.ready())?;
        Ok(Self {
            service,
            wake,
            uid: NEXT_UID.fetch_add(1, Ordering::Relaxed),
        })
    }

    /// Символизатор (синхронные запросы, статистика, модули).
    #[must_use]
    pub fn symbolizer(&self) -> &Arc<Symbolizer> {
        self.service.symbolizer()
    }

    /// Фоновый сервис.
    #[must_use]
    pub fn service(&self) -> &SymbolService {
        &self.service
    }

    /// Настройки поиска.
    #[must_use]
    pub fn config(&self) -> &SymbolConfig {
        self.symbolizer().config()
    }

    /// Поколение имён: растёт с каждой готовой пачкой (и
    /// [`ProfSymbols::clear_cache`]). Кэши подписей сверяются с ним.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.wake.generation.load(Ordering::Acquire)
    }

    /// Адресов в очереди и в работе.
    #[must_use]
    pub fn pending(&self) -> usize {
        self.service.pending()
    }

    /// Модули и состояние их символов (загружен, источник, причина).
    #[must_use]
    pub fn modules(&self) -> Vec<ModuleStatus> {
        self.symbolizer().modules()
    }

    /// Дождаться пустой очереди (тесты, CLI). Ждёт событие, не опрашивает.
    pub fn wait_idle(&self) {
        self.service.wait_idle();
    }

    /// Забыть символизированные кадры (модули остаются открытыми) и
    /// перерисовать панели: имена запросятся заново. Чтобы применить новые
    /// каталоги символов, создайте новый [`ProfSymbols`] — настройки
    /// символизатора неизменны.
    pub fn clear_cache(&self) {
        let _ = self.service.cancel_all();
        self.symbolizer().clear_cache();
        self.wake.ready();
    }

    /// Будить вьюпорт `ctx` событием «символы готовы». Панель зовёт сама
    /// каждый кадр (повтор ничего не делает); вручную — для своих окон,
    /// показывающих имена через эти символы.
    pub fn watch(&self, ctx: &Context) {
        let viewport = ctx.viewport_id();
        let mut t = self
            .wake
            .targets
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !t.iter().any(|(c, v)| *v == viewport && c == ctx) {
            t.push((ctx.clone(), viewport));
        }
    }

    /// Ключ имён для кэшей видов: экземпляр и поколение.
    pub(crate) fn key(&self) -> (u64, u64) {
        (self.uid, self.generation())
    }
}

/// Ключ имён для кэшей видов (`(0, 0)` — символов нет).
pub(crate) fn names_key(symbols: Option<&ProfSymbols>) -> (u64, u64) {
    symbols.map_or((0, 0), ProfSymbols::key)
}

/// Символ кадра в кадре UI.
#[derive(Clone, Debug)]
pub(crate) enum Sym {
    /// Символизирован.
    Ready(Arc<Frame>),
    /// В очереди: имя придёт событием.
    Pending,
    /// Символа нет (причина).
    Failed(SymbolError),
    /// Символизация не подключена.
    Off,
    /// Адрес вне модулей записи.
    Outside,
}

impl Sym {
    pub(crate) fn frame(&self) -> Option<&Arc<Frame>> {
        match self {
            Self::Ready(f) => Some(f),
            _ => None,
        }
    }
}

/// Однострочная подпись кадра: физическая функция и её строка — в
/// встроенном кадре это место вызова встроенной цепочки в коде
/// программы (сама цепочка — строками вида «Стек / Исходник» и в
/// подсказках).
const COMPACT: LabelStyle = LabelStyle {
    inline: InlineLabel::Physical,
    full_paths: false,
    hide_internal: true,
};

/// Все функции кадра (физическая и встроенные) — служебные функции
/// профайлера ([`prof_symbols::is_internal_function`]): такой кадр в начале
/// стека срезается при показе (как `prof_symbols::trim_internal`).
pub(crate) fn frame_is_internal(f: &Frame) -> bool {
    prof_symbols::is_internal_function(&f.function)
        && f.inlined
            .iter()
            .all(|i| prof_symbols::is_internal_function(&i.function))
}

/// Имена кадров в кадре UI (см. модуль).
///
/// Служебные кадры профайлера (зона, захват стека, аллокатор учёта памяти —
/// [`prof_symbols::is_internal_function`]) по умолчанию спрятаны: ведущие
/// служебные физические кадры срезаются ([`Names::frames`]), ведущие
/// служебные встроенные — в подписях и развёрнутом стеке. Срез — при
/// показе, по уже известным символам: переключение мгновенное, без
/// пересимволизации ([`crate::ProfState::set_show_internal_frames`]).
#[derive(Clone, Copy)]
pub(crate) struct Names<'a> {
    cap: &'a Capture,
    symbols: Option<&'a ProfSymbols>,
    style: LabelStyle,
}

impl<'a> Names<'a> {
    /// Имена по модулям захвата `cap` (служебные кадры спрятаны).
    pub(crate) fn new(cap: &'a Capture, symbols: Option<&'a ProfSymbols>) -> Self {
        Self {
            cap,
            symbols,
            style: COMPACT,
        }
    }

    /// Показывать служебные кадры (`true`) или прятать (по умолчанию).
    #[must_use]
    pub(crate) fn show_internal(mut self, show: bool) -> Self {
        self.style.hide_internal = !show;
        self
    }

    /// Ключ имён для кэшей видов ([`names_key`]).
    pub(crate) fn key(&self) -> (u64, u64) {
        names_key(self.symbols)
    }

    /// Служебные кадры спрятаны.
    pub(crate) fn hides_internal(&self) -> bool {
        self.style.hide_internal
    }

    /// Сколько ведущих встроенных функций кадра прятать.
    pub(crate) fn inline_skip(&self, f: &Frame) -> usize {
        if self.style.hide_internal {
            prof_symbols::internal_inline_prefix(f)
        } else {
            0
        }
    }

    /// Захват, чьи модули и стеки.
    pub(crate) fn cap(&self) -> &'a Capture {
        self.cap
    }

    /// Символ адреса возврата без ожидания.
    pub(crate) fn lookup(&self, addr: u64) -> Sym {
        let Some((m, _)) = self.cap.module_of(addr) else {
            return Sym::Outside;
        };
        let Some(s) = self.symbols else {
            return Sym::Off;
        };
        match s.service.lookup(
            &ModuleInfo::from(m),
            addr,
            AddressKind::Return,
            Priority::Visible,
        ) {
            Lookup::Ready(f) => Sym::Ready(f),
            Lookup::Failed(e) => Sym::Failed(e),
            Lookup::Pending => Sym::Pending,
        }
    }

    /// `модуль+0xсмещение` (вне модулей — `0xадрес`).
    pub(crate) fn write_module(&self, out: &mut String, addr: u64) {
        let _ = match self.cap.module_of(addr) {
            Some((m, off)) => write!(out, "{}+0x{off:X}", m.file_name()),
            None => write!(out, "0x{addr:X}"),
        };
    }

    /// Подпись кадра: `функция (файл:строка)` (физическая функция),
    /// иначе `модуль+0xсмещение`.
    pub(crate) fn write_label(&self, out: &mut String, addr: u64) {
        match self.lookup(addr) {
            Sym::Ready(f) => f.write_label(out, self.style),
            _ => self.write_module(out, addr),
        }
    }

    /// Адреса стека `id` как записаны (пусто — стека нет).
    pub(crate) fn raw_frames(&self, stack: u32) -> &'a [u64] {
        self.cap.mem().callstack(stack).unwrap_or(&[])
    }

    /// Адреса стека `id` для показа: без ведущих служебных кадров, если они
    /// спрятаны (кадр без символа — ещё не известен или ошибка —
    /// останавливает срез; служебные все — стек как есть).
    pub(crate) fn frames(&self, stack: u32) -> &'a [u64] {
        self.trim(self.raw_frames(stack))
    }

    /// [`Self::frames`] для готового среза адресов.
    pub(crate) fn trim(&self, raw: &'a [u64]) -> &'a [u64] {
        if !self.style.hide_internal {
            return raw;
        }
        let n = raw.iter().take_while(|&&a| self.is_internal(a)).count();
        if n == raw.len() { raw } else { &raw[n..] }
    }

    /// Служебный ли кадр (символ уже известен).
    pub(crate) fn is_internal(&self, addr: u64) -> bool {
        matches!(self.lookup(addr), Sym::Ready(f) if frame_is_internal(&f))
    }

    /// Цепочка подписей `кадр ‹ кадр ‹ …` (не больше `max`, остаток —
    /// `… +N`) — как `prof_core::analysis::callstack_text_with`, но по
    /// кадрам для показа ([`Self::frames`]).
    pub(crate) fn chain_text(&self, stack: u32, max: usize) -> String {
        let frames = self.frames(stack);
        let mut out = String::new();
        for (i, &a) in frames.iter().take(max).enumerate() {
            if i > 0 {
                out.push_str(" ‹ ");
            }
            self.write_label(&mut out, a);
        }
        if frames.len() > max {
            if !out.is_empty() {
                out.push_str(" ‹ ");
            }
            let _ = write!(out, "… +{}", frames.len() - max);
        }
        out
    }

    /// Строка «верхний кадр · ещё N» для подсказок.
    pub(crate) fn top_text(&self, theme: &ProfTheme, stack: u32) -> Option<String> {
        let frames = self.frames(stack);
        let &top = frames.first()?;
        let mut s = String::new();
        self.write_label(&mut s, top);
        if frames.len() > 1 {
            let _ = write!(s, " · {} {}", theme.strings.stack_more, frames.len() - 1);
        }
        Some(s)
    }
}

impl FrameNames for Names<'_> {
    fn name(&self, addr: u64) -> Option<Arc<str>> {
        let f = self.lookup(addr);
        let f = f.frame()?;
        let mut s = String::new();
        f.write_label(&mut s, self.style);
        Some(s.into())
    }
}

/// Почему у кадра нет имени (или чем имя неточно) — для подсказки.
pub(crate) fn reason(theme: &ProfTheme, sym: &Sym) -> Option<String> {
    Some(match sym {
        Sym::Ready(f) if f.precision == Precision::Export => theme.strings.sym_export.to_string(),
        Sym::Ready(_) => return None,
        Sym::Pending => theme.strings.sym_resolving.to_string(),
        Sym::Off => theme.strings.sym_off.to_string(),
        Sym::Outside => theme.strings.sym_outside.to_string(),
        Sym::Failed(e) => error_text(theme, e),
    })
}

/// Причина неудачи символизации — строка темы и подробность (путь).
pub(crate) fn error_text(theme: &ProfTheme, e: &SymbolError) -> String {
    let head = match e.kind() {
        ErrorKind::ModuleNotFound => &theme.strings.sym_module_not_found,
        ErrorKind::ModuleMismatch => &theme.strings.sym_module_mismatch,
        ErrorKind::PdbNotFound => &theme.strings.sym_pdb_not_found,
        ErrorKind::PdbMismatch => &theme.strings.sym_pdb_mismatch,
        ErrorKind::BuildMismatch => &theme.strings.sym_build_mismatch,
        ErrorKind::PathRejected => &theme.strings.sym_path_rejected,
        ErrorKind::NoDebugInfo => &theme.strings.sym_no_debug_info,
        ErrorKind::NoSymbol => &theme.strings.sym_no_symbol,
        ErrorKind::OutsideModule => &theme.strings.sym_outside,
        _ => &theme.strings.sym_error,
    };
    let detail = match e {
        SymbolError::ModuleNotFound { path }
        | SymbolError::PdbMismatch { path }
        | SymbolError::BuildMismatch { path }
        | SymbolError::PathRejected { path } => Some(path.to_string()),
        SymbolError::PdbNotFound { name } => Some(name.to_string()),
        SymbolError::NoDebugInfo | SymbolError::NoSymbol | SymbolError::OutsideModule => None,
        other => Some(other.to_string()),
    };
    match detail {
        Some(d) => format!("{head}: {d}"),
        None => head.to_string(),
    }
}

// ── Развёрнутый стек ───────────────────────────────────────────────────

/// Строка развёрнутого стека: физический кадр или встроенная в него
/// функция (встроенные — от самой внутренней к физической, перед ней).
#[derive(Clone, Debug)]
pub(crate) struct StackLine {
    /// Номер кадра в стеке (0 — место события).
    pub depth: usize,
    /// Адрес кадра (адрес возврата).
    pub addr: u64,
    /// Индекс встроенной функции в `Frame::inlined`; `None` — физическая.
    pub inline: Option<usize>,
    /// Символ кадра.
    pub sym: Sym,
}

/// Место в исходнике: файл, строка, столбец.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct SourcePos {
    pub file: Arc<str>,
    pub line: u32,
    pub column: Option<u32>,
}

impl StackLine {
    /// Функция строки; без символа — `модуль+0xсмещение`.
    pub(crate) fn write_function(&self, names: &Names<'_>, out: &mut String) {
        match (&self.sym, self.inline) {
            (Sym::Ready(f), Some(i)) => {
                if let Some(x) = f.inlined.get(i) {
                    out.push_str(&x.function);
                }
            }
            (Sym::Ready(f), None) => {
                out.push_str(&f.function);
                if f.file.is_none()
                    && let Some(off) = f.symbol_offset.filter(|&o| o > 0)
                {
                    let _ = write!(out, "+0x{off:X}");
                }
            }
            _ => names.write_module(out, self.addr),
        }
    }

    /// Файл, строка и столбец строки стека.
    pub(crate) fn pos(&self) -> Option<SourcePos> {
        let f = self.sym.frame()?;
        let (file, line, column) = match self.inline {
            Some(i) => {
                let x = f.inlined.get(i)?;
                (x.file.clone()?, x.line?, x.column)
            }
            None => (f.file.clone()?, f.line?, f.column),
        };
        Some(SourcePos { file, line, column })
    }

    /// `файл:строка` (имя файла; `full` — полный путь).
    pub(crate) fn write_location(&self, out: &mut String, full: bool) {
        let Some(f) = self.sym.frame() else { return };
        let (file, line) = match self.inline {
            Some(i) => match f.inlined.get(i) {
                Some(x) => (x.file.as_deref(), x.line),
                None => return,
            },
            None => (f.file.as_deref(), f.line),
        };
        let Some(file) = file else { return };
        out.push_str(if full {
            file
        } else {
            prof_symbols::file_name(file)
        });
        if let Some(line) = line {
            let _ = write!(out, ":{line}");
        }
    }

    /// Модуль и смещение.
    pub(crate) fn write_module(&self, names: &Names<'_>, out: &mut String) {
        names.write_module(out, self.addr);
    }

    /// Строка без символа (ждёт, ошибка, выключено).
    pub(crate) fn unresolved(&self) -> bool {
        self.sym.frame().is_none()
    }
}

/// Развернуть стек: кадр → встроенные функции (от самой внутренней), затем
/// физическая. Символы — без ожидания ([`Names::lookup`]).
pub(crate) fn expand(names: &Names<'_>, frames: &[u64], out: &mut Vec<StackLine>) {
    out.clear();
    for (depth, &addr) in frames.iter().enumerate() {
        let sym = names.lookup(addr);
        let inlined = sym.frame().map_or(0, |f| f.inlined.len());
        // Ведущие служебные встроенные (зона, захват стека) — спрятаны.
        let skip = sym.frame().map_or(0, |f| names.inline_skip(f));
        for i in skip..inlined {
            out.push(StackLine {
                depth,
                addr,
                inline: Some(i),
                sym: sym.clone(),
            });
        }
        out.push(StackLine {
            depth,
            addr,
            inline: None,
            sym,
        });
    }
}

/// Стек текстом для копирования: строка на функцию — `функция (полный
/// путь:строка)  модуль+0xсмещение`, встроенные — с пометкой и отступом;
/// кадр без символа — `модуль+0xсмещение`.
pub(crate) fn stack_text(names: &Names<'_>, theme: &ProfTheme, stack: u32) -> String {
    let mut lines = Vec::new();
    expand(names, names.frames(stack), &mut lines);
    let mut s = String::new();
    for l in &lines {
        if !s.is_empty() {
            s.push('\n');
        }
        if l.inline.is_some() {
            let _ = write!(s, "    [{}] ", theme.strings.inline);
        }
        l.write_function(names, &mut s);
        let mut loc = String::new();
        l.write_location(&mut loc, true);
        if !loc.is_empty() {
            let _ = write!(s, " ({loc})");
        }
        if l.inline.is_none() && !l.unresolved() {
            s.push_str("  ");
            l.write_module(names, &mut s);
        }
    }
    s
}

/// Стек списком строк (детали утечки, выделения, сообщения, ожидания):
/// кадр — `номер  функция  файл:строка`, встроенные — с пометкой и своим
/// цветом, без символов — `модуль+смещение` (причина — в подсказке).
/// Возвращает строку, по которой кликнули.
pub(crate) fn stack_lines_ui(
    ui: &mut egui::Ui,
    names: &Names<'_>,
    theme: &ProfTheme,
    stack: u32,
    max_lines: usize,
) -> Option<StackLine> {
    let mut lines = Vec::new();
    expand(names, names.frames(stack), &mut lines);
    let mut clicked = None;
    let mut text = String::new();
    let shown = lines.len().min(max_lines.max(1));
    for l in &lines[..shown] {
        text.clear();
        match l.inline {
            Some(_) => {
                let _ = write!(text, "    [{}] ", theme.strings.inline);
            }
            None => {
                let _ = write!(text, "{:>2}  ", l.depth);
            }
        }
        l.write_function(names, &mut text);
        let mut loc = String::new();
        l.write_location(&mut loc, false);
        if !loc.is_empty() {
            let _ = write!(text, "  ({loc})");
        }
        let color = if l.unresolved() {
            theme.stack_unresolved
        } else if l.inline.is_some() {
            theme.stack_inline
        } else {
            theme.text
        };
        let resp = ui.add(
            egui::Label::new(egui::RichText::new(text.as_str()).monospace().color(color))
                .sense(egui::Sense::click()),
        );
        let hint = hover_hint(names, theme, l);
        let resp = if hint.is_empty() {
            resp
        } else {
            resp.on_hover_text(hint)
        };
        if resp.clicked() {
            clicked = Some(l.clone());
        }
    }
    if lines.len() > shown {
        ui.label(
            egui::RichText::new(format!(
                "… {} {}",
                theme.strings.stack_more,
                lines.len() - shown
            ))
            .color(theme.text_weak),
        );
    }
    clicked
}

/// Подсказка строки стека: полный путь, модуль и смещение, причина без
/// символа.
pub(crate) fn hover_hint(names: &Names<'_>, theme: &ProfTheme, l: &StackLine) -> String {
    let mut s = String::new();
    l.write_location(&mut s, true);
    if !s.is_empty() {
        s.push('\n');
    }
    l.write_module(names, &mut s);
    if l.inline.is_some() {
        let _ = write!(s, " · {}", theme.strings.inline);
    }
    if let Some(r) = reason(theme, &l.sym) {
        s.push('\n');
        s.push_str(&r);
    }
    s
}
