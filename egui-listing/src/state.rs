//! [`ListingState`] — всё, что живёт между кадрами. Принадлежит
//! приложению (как `TableState` в `egui-vtable`): что персистить и как —
//! решает потребитель.
//!
//! Два слоя: публичный (курсор, выделение, история, закладки, шрифт,
//! скрытые колонки) и `pub(crate)` рабочие буферы кадра (`LineCache`,
//! стрелки, дорожки) — они переиспользуются, чтобы не аллоцировать
//! на каждый кадр.

use crate::compose::{
    CodeText, TokenRef, compose_code, format_address, format_bytes, wrap_comment_in_place,
};
use crate::config::ListingConfig;
use crate::marks::Marks;
use crate::source::ListingSource;
use crate::types::{EditableRole, Hint, JumpArrow, Line, LineTag, SymbolId, Xref};
use egui::epaint::Galley;
use egui_mods_core::MultiSelection;
use egui_mods_core::bookmarks::Bookmarks;
use egui_mods_core::history::NavigationHistory;
use smol_str::SmolStr;
use std::ops::Range;
use std::sync::Arc;

/// Курсор: строка + её адрес (для восстановления после `version` bump).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub line: usize,
    pub address: Option<u64>,
}

/// Выделение символов внутри одной строки (char-индексы в код-тексте).
/// `start` — где начали drag, `end` — где сейчас; `start > end` допустимо.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CharSelection {
    pub line: usize,
    pub start: usize,
    pub end: usize,
}

impl CharSelection {
    /// `(lo, hi)`.
    #[must_use]
    pub fn normalized(&self) -> (usize, usize) {
        if self.start <= self.end {
            (self.start, self.end)
        } else {
            (self.end, self.start)
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }
}

/// Symbol-highlight: hover-ключ и «залипший» ключ (`Shift+H`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SymbolHighlight {
    pub hover: Option<u32>,
    pub locked: Option<u32>,
}

impl SymbolHighlight {
    /// Активный ключ: залипший приоритетнее.
    #[must_use]
    pub fn active(&self) -> Option<u32> {
        self.locked.or(self.hover)
    }
}

/// Текущее инлайн-редактирование.
#[derive(Clone, Debug)]
pub struct EditContext {
    pub line: usize,
    pub address: Option<u64>,
    pub role: EditableRole,
    pub symbol: Option<SymbolId>,
    /// Токен, на котором открыт редактор (`None` — новый комментарий).
    pub token: Option<TokenRef>,
    pub old: SmolStr,
    pub buffer: String,
    pub focus_pending: bool,
}

/// Что было под курсором мыши при правом клике.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ContextTarget {
    Token { line: usize, token: TokenRef },
    Line(usize),
    Empty,
}

/// Popup `Ctrl+G`.
#[derive(Clone, Debug, Default)]
pub struct GotoPopup {
    pub buffer: String,
    pub error: Option<String>,
    pub focus_pending: bool,
}

/// Popup xref-ов: две секции — «на адрес» (кто ссылается) и «из строки»
/// (куда ведёт). Остаётся открытым при переходах по элементам; закрывается
/// ×, Esc или повторным `X`.
#[derive(Clone, Debug)]
pub struct XrefPopup {
    pub addr: u64,
    /// Подпись строки-владельца (имя метки/функции или код).
    pub title: String,
    pub to: Vec<Xref>,
    pub from: Vec<Xref>,
}

/// Popup маркера (`M`): цвет + подпись для набора адресов.
#[derive(Clone, Debug)]
pub struct MarkPopup {
    pub addresses: Vec<u64>,
    pub color_idx: usize,
    pub label: String,
    pub focus_pending: bool,
}

/// Отложенный переход — выполняется в начале следующего `listing()`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PendingGoto {
    Line(usize),
    Address(u64),
}

/// Ключи галлей слота: `[code, addr, bytes]` — хэш текста + шрифт + тема.
/// `0` — «нет галлеи».
pub type GalleyKeys = [u64; 3];

/// Строки текущего кадра — переиспользуемые буферы.
///
/// Галлеи переживают прокрутку: при пересборке на новый диапазон слоты
/// сдвигаются так, чтобы галлея строки `i` осталась на слоте строки `i`,
/// и пересобираются только те, у которых сменился ключ (текст/шрифт/тема).
#[derive(Default)]
pub struct LineCache {
    pub first: usize,
    pub lines: Vec<Line>,
    pub codes: Vec<CodeText>,
    pub addrs: Vec<String>,
    pub bytes: Vec<String>,
    /// Галлеи код-части — заполняются в `widget.rs` до обработки ввода.
    pub galleys: Vec<Option<Arc<Galley>>>,
    pub addr_galleys: Vec<Option<Arc<Galley>>>,
    pub bytes_galleys: Vec<Option<Arc<Galley>>>,
    pub keys: Vec<GalleyKeys>,
    /// Слот содержит актуальную строку. Сбрасывается при смене версии
    /// источника/конфига и у слотов, въехавших в окно при прокрутке.
    filled: Vec<bool>,
    /// Сколько визуальных строк базовой высоты занимает слот (для
    /// `wrap_comments`: `LineKind::Comment` с переносом → ≥ 2). Для
    /// всех прочих строк — 1. При `wrap_comments = false` всегда 1.
    /// Заполняется в `rebuild` после `compose_code`.
    pub row_spans: Vec<u32>,
    /// Ширина code-области в символах, под которую посчитан `row_spans`.
    /// Смена этой ширины (ресайз панели, разный шрифт) требует
    /// пересборки код-части — иначе перенос был бы под старую ширину.
    code_width_chars: usize,
    /// Версия источника и отпечаток конфига, на которых построен кэш.
    version: Option<u64>,
    cfg_key: u64,
    /// Inlay-теги (источник / `knowledge`) — по ключу трёх соседних строк.
    pub tags: Vec<Option<LineTag>>,
    pub tag_keys: Vec<u64>,
    /// Галлеи inlay-тегов: пересобираются только при смене текста/цвета
    /// тега или отпечатка шрифта. Без кэша `layout_job` строил новую
    /// `Galley` каждый кадр (60 fps × N видимых тегов).
    pub tag_galleys: Vec<Option<Arc<Galley>>>,
    /// Отпечатки, по которым инвалидируется `tag_galleys`.
    pub tag_galley_keys: Vec<u64>,
}

impl std::fmt::Debug for LineCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LineCache")
            .field("first", &self.first)
            .field("len", &self.lines.len())
            .finish()
    }
}

impl LineCache {
    /// Пересобрать для диапазона.
    ///
    /// [`ListingSource::build_line`] вызывается только для строк, которых
    /// в кэше ещё нет: при прокрутке на строку это одна строка, а не всё
    /// видимое окно. Всё сбрасывается, когда меняется `version` источника
    /// или раскладка (`cfg`). `SmallVec`/`String` внутри сохраняют ёмкость
    /// между кадрами — слоты переставляются вращением, а не пересозданием.
    pub fn rebuild(
        &mut self,
        src: &dyn ListingSource,
        range: Range<usize>,
        cfg: &ListingConfig,
        version: u64,
        code_width_chars: usize,
    ) {
        let n = range.len();
        // Переставить галлеи под новый диапазон: слот k нового кэша — это
        // строка `range.start + k`, в старом кэше она лежала на
        // `k + (range.start - old_first)`.
        let shift = range.start as isize - self.first as isize;
        realign(&mut self.galleys, shift, n);
        realign(&mut self.addr_galleys, shift, n);
        realign(&mut self.bytes_galleys, shift, n);
        realign(&mut self.keys, shift, n);
        realign(&mut self.tags, shift, n);
        realign(&mut self.tag_keys, shift, n);
        realign(&mut self.tag_galleys, shift, n);
        realign(&mut self.tag_galley_keys, shift, n);
        realign(&mut self.filled, shift, n);
        realign(&mut self.row_spans, shift, n);
        rotate_keep(&mut self.lines, shift, n);
        rotate_keep(&mut self.codes, shift, n);
        rotate_keep(&mut self.addrs, shift, n);
        rotate_keep(&mut self.bytes, shift, n);
        self.first = range.start;

        let cfg_key = layout_key(cfg);
        // Смена ширины code-области при `wrap_comments` меняет число
        // визуальных строк комментария — надо пересобрать код-часть.
        let width_changed = cfg.wrap_comments && self.code_width_chars != code_width_chars;
        if self.version != Some(version) || self.cfg_key != cfg_key || width_changed {
            self.version = Some(version);
            self.cfg_key = cfg_key;
            self.code_width_chars = code_width_chars;
            self.filled.fill(false);
        }

        for (k, idx) in range.enumerate() {
            if self.filled[k] {
                continue;
            }
            let line = &mut self.lines[k];
            {
                let mut b = crate::builder::LineBuilder::new(line);
                src.build_line(idx, &mut b);
            }
            compose_code(line, cfg, &mut self.codes[k]);
            let mut span: u32 = 1;
            if cfg.wrap_comments
                && matches!(line.kind, crate::types::LineKind::Comment)
                && code_width_chars >= 4
            {
                span = wrap_comment_in_place(&mut self.codes[k], code_width_chars);
            }
            self.row_spans[k] = span;
            match line.address {
                Some(a) => format_address(&line.segment, a, cfg.addr_format, &mut self.addrs[k]),
                None => self.addrs[k].clear(),
            }
            format_bytes(&line.bytes, cfg.bytes_max, &mut self.bytes[k]);
            self.filled[k] = true;
        }
    }

    /// Число визуальных строк базовой высоты, занимаемых слотом `k`
    /// (`1` для не-wrap строк). Индекс — слот, не индекс строки.
    #[must_use]
    pub fn row_span(&self, k: usize) -> u32 {
        self.row_spans.get(k).copied().unwrap_or(1).max(1)
    }

    /// Число визуальных строк слота для индекса строки источника
    /// (`1` если слот не в кэше или строка не wrapped).
    #[must_use]
    pub fn row_span_of(&self, line: usize) -> u32 {
        self.slot(line).map_or(1, |k| self.row_span(k))
    }

    /// Сколько строк построено заново в последнем `rebuild` — для тестов.
    #[must_use]
    pub fn filled_count(&self) -> usize {
        self.filled.iter().filter(|f| **f).count()
    }

    /// Сбросить галлеи (смена темы/шрифта учитывается ключами, но при
    /// смене источника или версии честнее перестроить всё).
    pub fn invalidate_galleys(&mut self) {
        self.keys.fill([0; 3]);
        self.tag_keys.fill(0);
        self.tag_galley_keys.fill(0);
    }

    /// Забыть построенные строки — следующий `rebuild` спросит источник
    /// заново.
    pub fn invalidate_lines(&mut self) {
        self.filled.fill(false);
        self.version = None;
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    #[must_use]
    pub fn range(&self) -> Range<usize> {
        self.first..self.first + self.lines.len()
    }

    /// Слот кэша по индексу строки источника.
    #[must_use]
    pub fn slot(&self, line: usize) -> Option<usize> {
        line.checked_sub(self.first)
            .filter(|&k| k < self.lines.len())
    }

    #[must_use]
    pub fn get(&self, line: usize) -> Option<(&Line, &CodeText, &str, &str)> {
        let k = self.slot(line)?;
        Some((
            &self.lines[k],
            &self.codes[k],
            &self.addrs[k],
            &self.bytes[k],
        ))
    }
}

/// Сдвинуть слоты на `shift` (положительный — диапазон ушёл вниз) и
/// привести длину к `n`; выпавшие слоты получают `T::default()`.
/// Отпечаток полей конфига, влияющих на текст строк: при их смене
/// построенные строки нужно собрать заново.
fn layout_key(cfg: &ListingConfig) -> u64 {
    use std::hash::{BuildHasher, Hash, Hasher};
    let mut h = foldhash::fast::FixedState::with_seed(0x1A70).build_hasher();
    cfg.addr_format.hash(&mut h);
    cfg.bytes_max.hash(&mut h);
    cfg.mnemonic_width.hash(&mut h);
    cfg.comment_column.hash(&mut h);
    cfg.wrap_comments.hash(&mut h);
    h.finish()
}

/// Как [`realign`], но значения не выбрасываются, а переезжают на новое
/// место вращением: `Line`/`CodeText`/`String` сохраняют ёмкость своих
/// буферов. Актуальность слотов отслеживается отдельной маской.
fn rotate_keep<T: Default>(v: &mut Vec<T>, shift: isize, n: usize) {
    let d = shift.unsigned_abs();
    if d >= v.len() {
        // Полностью новый диапазон — вращать нечего.
    } else if shift > 0 {
        v.rotate_left(d);
    } else if shift < 0 {
        v.rotate_right(d);
    }
    v.resize_with(n, T::default);
}

fn realign<T: Default>(v: &mut Vec<T>, shift: isize, n: usize) {
    if shift > 0 {
        let d = (shift as usize).min(v.len());
        v.drain(..d);
    } else if shift < 0 {
        let d = (-shift) as usize;
        v.splice(0..0, std::iter::repeat_with(T::default).take(d));
    }
    v.resize_with(n, T::default);
}

/// Скретч sticky header: строка-заголовок вне видимого диапазона.
#[derive(Default)]
pub(crate) struct StickyScratch {
    pub line: Line,
    pub code: CodeText,
    pub addr: String,
    pub bytes: String,
    pub galley: Option<Arc<Galley>>,
    pub addr_galley: Option<Arc<Galley>>,
    pub bytes_galley: Option<Arc<Galley>>,
    pub keys: GalleyKeys,
}

impl std::fmt::Debug for StickyScratch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StickyScratch")
            .field("address", &self.line.address)
            .finish()
    }
}

/// Состояние листинга между кадрами.
#[derive(Debug)]
pub struct ListingState {
    pub cursor: Option<Cursor>,
    pub selection: MultiSelection,
    pub char_sel: Option<CharSelection>,
    pub highlight: SymbolHighlight,
    pub history: NavigationHistory,
    pub bookmarks: Bookmarks,
    pub marks: Marks,
    pub editing: Option<EditContext>,
    /// Прокрутка в строках (дробная — плавный wheel).
    pub scroll_row: f32,
    /// Отпечаток атласа глифов прошлого кадра (сброс галлей при пересоздании).
    pub(crate) atlas_fp: u64,
    /// Горизонтальная прокрутка код-части, px (Shift+wheel).
    pub scroll_x: f32,
    /// Адрес верхней видимой строки — якорь для восстановления прокрутки
    /// при `version` bump.
    pub top_address: Option<u64>,
    /// Пользовательский размер шрифта (Ctrl+wheel); `None` — из конфига.
    pub font_size: Option<f32>,
    pub hide_addr: bool,
    pub hide_bytes: bool,
    pub goto: Option<GotoPopup>,
    pub xref_popup: Option<XrefPopup>,
    pub bookmark_popup: bool,
    pub mark_popup: Option<MarkPopup>,
    pub mark_list_popup: bool,
    pub copy_as_menu: bool,

    pub(crate) pending: Option<PendingGoto>,
    pub(crate) pending_push_history: bool,
    pub(crate) seen_version: Option<u64>,
    pub(crate) at_bottom: bool,
    pub(crate) last_line_count: usize,
    pub(crate) ctx_target: Option<ContextTarget>,
    pub(crate) cache: LineCache,
    pub(crate) arrows: Vec<JumpArrow>,
    pub(crate) lanes: Vec<u8>,
    /// Drag в процессе: строка и char-позиция старта.
    pub(crate) drag_anchor: Option<(usize, usize)>,
    /// Drag перерос в выделение строк (пересёк границу строки).
    pub(crate) drag_lines: bool,
    /// Sticky header: строка-заголовок текущего кадра (для клика).
    pub(crate) sticky_line: Option<usize>,
    pub(crate) sticky_scratch: Option<Box<StickyScratch>>,
    pub(crate) copy_buf: String,
    pub(crate) xref_scratch: Vec<Xref>,
    /// Скретч для точечных `build_line` вне кэша (адрес строки по индексу,
    /// копирование невидимого выделения).
    pub(crate) probe_line: Line,
    pub(crate) probe_code: CodeText,
    pub(crate) probe_addr: String,
    pub(crate) probe_bytes: String,
    /// High-water mark ширины адреса в символах — колонка не «дышит».
    pub(crate) addr_chars_hwm: usize,
    /// Базовая чётность striping (см. `widget::update_stripe_base`).
    pub(crate) stripe_base: bool,
    /// Сколько строк добавилось сверху при прокрутке вверх — учесть в
    /// чётности после пересборки кэша.
    pub(crate) stripe_pending_up: usize,
    /// Чётность полосы на слот кэша — считается один раз за кадр.
    pub(crate) stripes: Vec<bool>,
    /// Адреса выделенных строк — снимок для переноса выделения при смене
    /// `version()` источника. Обновляется, когда меняется
    /// `selection.generation()`.
    pub(crate) selection_addrs: Vec<u64>,
    pub(crate) sel_snapshot_gen: Option<u64>,
    /// Формат адреса, под который посчитан `addr_chars_hwm`.
    pub(crate) addr_fmt_seen: Option<crate::types::AddrFormat>,
    /// Скретч lane-packing стрелок.
    pub(crate) lane_scratch: crate::xref::LaneScratch,
    /// Ширина самой длинной код-части в кадре — предел `scroll_x`.
    pub(crate) max_code_w: f32,
    /// Наведение для подсказки: (строка, токен, время начала).
    pub(crate) hover_track: Option<(usize, TokenRef, f64)>,
    /// Для какой пары (строка, токен) собран `hint_buf`.
    pub(crate) hint_for: Option<(usize, TokenRef)>,
    pub(crate) hint_buf: Hint,
}

impl Default for ListingState {
    fn default() -> Self {
        Self::new()
    }
}

impl ListingState {
    #[must_use]
    pub fn new() -> Self {
        Self {
            cursor: None,
            selection: MultiSelection::new(),
            char_sel: None,
            highlight: SymbolHighlight::default(),
            history: NavigationHistory::default(),
            bookmarks: Bookmarks::new(),
            marks: Marks::new(),
            editing: None,
            scroll_row: 0.0,
            atlas_fp: 0,
            scroll_x: 0.0,
            top_address: None,
            font_size: None,
            hide_addr: false,
            hide_bytes: false,
            goto: None,
            xref_popup: None,
            bookmark_popup: false,
            mark_popup: None,
            mark_list_popup: false,
            copy_as_menu: false,
            pending: None,
            pending_push_history: false,
            seen_version: None,
            at_bottom: false,
            last_line_count: 0,
            ctx_target: None,
            cache: LineCache::default(),
            arrows: Vec::new(),
            lanes: Vec::new(),
            drag_anchor: None,
            drag_lines: false,
            sticky_line: None,
            sticky_scratch: None,
            copy_buf: String::new(),
            xref_scratch: Vec::new(),
            probe_line: Line::default(),
            probe_code: CodeText::default(),
            probe_addr: String::new(),
            probe_bytes: String::new(),
            addr_chars_hwm: 0,
            stripe_base: false,
            stripe_pending_up: 0,
            stripes: Vec::new(),
            selection_addrs: Vec::new(),
            sel_snapshot_gen: None,
            addr_fmt_seen: None,
            lane_scratch: crate::xref::LaneScratch::default(),
            max_code_w: 0.0,
            hover_track: None,
            hint_for: None,
            hint_buf: Hint::default(),
        }
    }

    /// Индекс строки курсора.
    #[must_use]
    pub fn cursor_line(&self) -> Option<usize> {
        self.cursor.map(|c| c.line)
    }

    /// Диапазон строк, находящихся в кэше кадра.
    #[must_use]
    pub fn cached_lines(&self) -> Range<usize> {
        self.cache.range()
    }

    /// Сколько визуальных строк (базовой высоты) занимает строка `line`
    /// при [`ListingConfig::wrap_comments`]. Для строк без переноса и
    /// строк вне кэша — `1`. Полезно для расчёта высот в приложении
    /// (миникарта, экспорт скриншотов).
    #[must_use]
    pub fn visual_rows_of(&self, line: usize) -> u32 {
        self.cache.row_span_of(line)
    }

    /// Адрес строки курсора.
    #[must_use]
    pub fn cursor_address(&self) -> Option<u64> {
        self.cursor.and_then(|c| c.address)
    }

    #[must_use]
    pub fn is_selected(&self, line: usize) -> bool {
        self.selection.contains(line)
    }

    /// Прокрутить к строке и поставить на неё курсор на следующем кадре.
    pub fn scroll_to_line(&mut self, line: usize) {
        self.pending = Some(PendingGoto::Line(line));
        self.pending_push_history = false;
    }

    /// Перейти по адресу (с записью в историю) на следующем кадре.
    pub fn goto_address(&mut self, addr: u64) {
        self.pending = Some(PendingGoto::Address(addr));
        self.pending_push_history = true;
    }

    /// Открыть popup `Ctrl+G`.
    pub fn open_goto(&mut self) {
        self.goto = Some(GotoPopup {
            buffer: String::new(),
            error: None,
            focus_pending: true,
        });
    }

    /// Закрыть все всплывающие элементы и редактор.
    pub fn close_overlays(&mut self) {
        self.goto = None;
        self.xref_popup = None;
        self.bookmark_popup = false;
        self.mark_popup = None;
        self.mark_list_popup = false;
        self.copy_as_menu = false;
        self.editing = None;
    }

    /// Есть ли overlay, который **перехватывает клавиатуру** (текстовое
    /// поле или меню). Списки xref-ов/закладок/маркеров — панели: они
    /// открыты рядом, листинг под ними живёт обычной жизнью.
    #[must_use]
    pub fn overlay_open(&self) -> bool {
        self.goto.is_some()
            || self.copy_as_menu
            || self.mark_popup.is_some()
            || self.editing.is_some()
    }

    /// Открыта ли хоть одна панель-список.
    #[must_use]
    pub fn panel_open(&self) -> bool {
        self.xref_popup.is_some() || self.bookmark_popup || self.mark_list_popup
    }

    /// Overlay, который должен блокировать прокрутку колесом под собой
    /// (меню). Панели-списки прокручиваются сами, если курсор над ними —
    /// egui сам разрулит по слоям.
    #[must_use]
    pub(crate) fn overlay_open_blocking_scroll(&self) -> bool {
        self.copy_as_menu
    }

    /// Строки текущего кадра (только чтение) — для приложений, которым
    /// нужно узнать, что видно.
    #[must_use]
    pub fn visible_range(&self) -> Range<usize> {
        self.cache.range()
    }

    /// Inlay-тег видимой строки (источник / `knowledge`).
    #[must_use]
    pub fn visible_tag(&self, line: usize) -> Option<&LineTag> {
        let k = self.cache.slot(line)?;
        self.cache.tags.get(k).and_then(|t| t.as_ref())
    }

    /// Строка текущего кадра по индексу (только видимые) — например,
    /// чтобы по `ListingEvents::hovered_token` достать сам токен:
    /// `state.visible_line(l).and_then(|(line, code)| code.token(line, r))`.
    #[must_use]
    pub fn visible_line(&self, line: usize) -> Option<(&Line, &CodeText)> {
        self.cache.get(line).map(|(l, c, _, _)| (l, c))
    }

    /// Построить строку `idx` в probe-скретчи (для строк вне кэша).
    pub(crate) fn probe(&mut self, source: &dyn ListingSource, idx: usize, cfg: &ListingConfig) {
        {
            let mut b = crate::builder::LineBuilder::new(&mut self.probe_line);
            source.build_line(idx, &mut b);
        }
        compose_code(&self.probe_line, cfg, &mut self.probe_code);
        match self.probe_line.address {
            Some(a) => format_address(
                &self.probe_line.segment,
                a,
                cfg.addr_format,
                &mut self.probe_addr,
            ),
            None => self.probe_addr.clear(),
        }
        format_bytes(&self.probe_line.bytes, cfg.bytes_max, &mut self.probe_bytes);
    }

    /// Поставить курсор без прокрутки и без истории (внутреннее).
    pub(crate) fn set_cursor(&mut self, line: usize, address: Option<u64>) -> bool {
        let new = Cursor { line, address };
        let changed = self.cursor != Some(new);
        self.cursor = Some(new);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_selection_normalizes() {
        let s = CharSelection {
            line: 0,
            start: 10,
            end: 3,
        };
        assert_eq!(s.normalized(), (3, 10));
        assert!(!s.is_empty());
    }

    #[test]
    fn highlight_locked_wins() {
        let h = SymbolHighlight {
            hover: Some(1),
            locked: Some(2),
        };
        assert_eq!(h.active(), Some(2));
        let h = SymbolHighlight {
            hover: Some(1),
            locked: None,
        };
        assert_eq!(h.active(), Some(1));
    }

    #[test]
    fn realign_shifts_slots() {
        let mut v: Vec<Option<u32>> = vec![Some(0), Some(1), Some(2), Some(3)];
        realign(&mut v, 2, 4); // диапазон ушёл на 2 вниз
        assert_eq!(v, vec![Some(2), Some(3), None, None]);
        realign(&mut v, -1, 4); // на 1 вверх
        assert_eq!(v, vec![None, Some(2), Some(3), None]);
        realign(&mut v, 10, 2); // далеко — всё сброшено
        assert_eq!(v, vec![None, None]);
    }

    #[test]
    fn cache_slot_math() {
        let mut c = LineCache::default();
        c.first = 100;
        c.lines.resize_with(5, Line::default);
        assert_eq!(c.slot(100), Some(0));
        assert_eq!(c.slot(104), Some(4));
        assert_eq!(c.slot(105), None);
        assert_eq!(c.slot(99), None);
        assert_eq!(c.range(), 100..105);
    }
}
