//! Состояние виджета: курсор/выделение, прокрутка, патчи и undo, история,
//! закладки, поиск, overview, кэши кадра, overlays. Публичные методы —
//! программное управление (goto, select, find, undo…).

use std::ops::Range;
use std::time::Instant;

use egui_mods_core::bookmarks::Bookmarks;
use egui_mods_core::history::{Anchor, NavigationHistory};

use crate::config::{Endian, HexConfig, TextEncoding};
use crate::detect::Detected;
use crate::events::Column;
use crate::glyphs::GlyphCache;
use crate::layout::Hit;
use crate::overview::OverviewCache;
use crate::patches::Patches;
use crate::scroll::ScrollPos;
use crate::search::{SearchQuery, SearchScope, SearchState};
use crate::source::HexSource;
use crate::style::CellStyle;
use crate::theme::Palette;
use crate::undo::{Edit, EditKind, UndoStack};
use crate::window::FrameWindow;

/// Куда ставить строку при `scroll_to`.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub enum ScrollAlign {
    Top,
    #[default]
    Center,
    /// Минимальный сдвиг, чтобы строка стала видимой.
    Nearest,
}

/// Отложенное действие на следующий кадр (нужна геометрия).
#[derive(Clone, Debug)]
pub(crate) enum Pending {
    Goto {
        offset: u64,
        push_history: bool,
        /// Выделить `len` байт от цели (совпадение поиска).
        select_len: Option<u64>,
        flash: bool,
        align: ScrollAlign,
    },
    Scroll {
        offset: u64,
        align: ScrollAlign,
    },
}

/// Активная правка.
#[derive(Copy, Clone, Debug, Default)]
pub(crate) struct EditState {
    /// Введённый верхний нибл (колонка данных).
    pub nibble: Option<crate::events::HexEditDraft>,
}

/// Плавная прокрутка.
#[derive(Copy, Clone, Debug)]
pub(crate) struct ScrollAnim {
    pub from: ScrollPos,
    pub to: ScrollPos,
    pub t0: f64,
    pub dur: f32,
}

/// Вспышка цели перехода.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Flash {
    pub lo: u64,
    pub hi: u64,
    pub t0: f64,
}

/// Что тянем мышью.
#[derive(Copy, Clone, PartialEq, Debug)]
pub(crate) enum Drag {
    Select,
    /// Смещение точки захвата от верха ползунка (px).
    Scrollbar(f32),
    Overview,
}

/// Режим поиска в overlay.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub enum SearchMode {
    #[default]
    Hex,
    Text,
    Int,
}

/// Overlay goto.
#[derive(Clone, Debug, Default)]
pub struct GotoPopup {
    pub buf: String,
    pub error: Option<String>,
    pub(crate) focus: bool,
}

/// Overlay поиска.
#[derive(Clone, Debug)]
pub struct SearchPopup {
    pub buf: String,
    pub mode: SearchMode,
    pub encoding: TextEncoding,
    pub ignore_case: bool,
    pub width: u8,
    pub endian: Endian,
    /// Искать только в диапазоне, выделенном в момент включения флажка.
    pub in_selection: Option<Range<u64>>,
    /// Enter и автопереход идут к предыдущему совпадению.
    pub backward: bool,
    pub(crate) focus: bool,
}

impl Default for SearchPopup {
    fn default() -> Self {
        Self {
            buf: String::new(),
            mode: SearchMode::Hex,
            encoding: TextEncoding::Ascii,
            ignore_case: true,
            width: 4,
            endian: Endian::Little,
            in_selection: None,
            backward: false,
            focus: true,
        }
    }
}

/// Ошибка [`HexState::fill_offsets`].
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum FillError {
    /// Пустой образец.
    EmptyPattern,
    /// Диапазон пуст или вне источника.
    OutOfSource,
    /// Диапазон длиннее [`HexState::MAX_FILL`] — undo хранил бы его целиком.
    TooLarge { len: u64, limit: u64 },
}

impl std::fmt::Display for FillError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyPattern => f.write_str("пустой образец"),
            Self::OutOfSource => f.write_str("диапазон вне источника"),
            Self::TooLarge { len, limit } => {
                write!(f, "диапазон {len} байт больше предела {limit}")
            }
        }
    }
}

impl FillError {
    /// Текст ошибки по подписям интерфейса.
    #[must_use]
    pub fn message(&self, t: &crate::config::HexLabels) -> String {
        use crate::config::fill;
        match self {
            Self::EmptyPattern => t.fill_err_empty.to_string(),
            Self::OutOfSource => t.fill_err_out_of_source.to_string(),
            Self::TooLarge { len, limit } => fill(
                &t.fill_err_too_large,
                &[("len", &len.to_string()), ("limit", &limit.to_string())],
            ),
        }
    }
}

impl std::error::Error for FillError {}

/// Длительность анимации прокрутки, с.
pub(crate) const SCROLL_ANIM_DUR: f32 = 0.22;
/// Длительность вспышки, с.
pub(crate) const FLASH_DUR: f64 = 0.6;
/// Максимальная длина выделения для подсветки вхождений.
pub(crate) const SEL_OCC_MAX: u64 = 64;

/// Ключ кэша подсказки: всё, от чего зависят её строки.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) struct TooltipKey {
    pub offset: u64,
    pub window: u64,
    pub regions: u64,
    pub view: u64,
    pub detect: u64,
    pub digits: usize,
    /// `HexLabels::revision` — смена языка сбрасывает подсказку.
    pub labels: u64,
}

/// Состояние виджета.
pub struct HexState {
    // ── Курсор и выделение (смещения) ─────────────────────────────────
    pub(crate) cursor: u64,
    /// Якорь выделения (Shift-расширение).
    pub(crate) anchor: u64,
    /// `[lo, hi)`.
    pub(crate) sel: Option<(u64, u64)>,
    pub(crate) column: Column,
    pub(crate) editing: Option<EditState>,
    /// Связанный диапазон `[lo, hi)` — подсветка синхронизации.
    pub(crate) linked: Option<(u64, u64)>,
    // ── Прокрутка ────────────────────────────────────────────────────
    pub(crate) scroll: ScrollPos,
    pub(crate) scroll_anim: Option<ScrollAnim>,
    /// `(first, frac)`, от которых нарисован прошлый кадр.
    pub(crate) drawn: (u64, f32),
    pub(crate) font_size: Option<f32>,
    pub(crate) font_zoom: egui_mods_core::text::FontZoom,
    // ── Модель ───────────────────────────────────────────────────────
    pub(crate) patches: Patches,
    pub(crate) undo: UndoStack,
    pub(crate) history: NavigationHistory<Anchor>,
    pub(crate) bookmarks: Bookmarks,
    pub(crate) search: SearchState,
    pub(crate) overview: OverviewCache,
    // ── Кэши кадра ───────────────────────────────────────────────────
    pub(crate) window: FrameWindow,
    pub(crate) detected: Detected,
    pub(crate) styles: Vec<CellStyle>,
    pub(crate) glyphs: GlyphCache,
    pub(crate) palette: Palette,
    /// Вхождения выделения в окне и ключ их актуальности.
    pub(crate) sel_occ: Vec<u64>,
    pub(crate) sel_occ_key: Option<(u64, u64, u64, u64)>,
    pub(crate) fmt: String,
    /// Scratch символов текстовой колонки: `(ячейка, символ, печатный, продолжение)`.
    pub(crate) text_scratch: Vec<(usize, char, bool, bool)>,
    /// Подсказка при наведении — строится при смене ключа, а не каждый кадр.
    pub(crate) tooltip: egui_hint::HintCache<TooltipKey>,
    /// Задержка подсказки по наведённой ячейке.
    pub(crate) hover_delay: egui_hint::HoverDelay<u64>,
    // ── Кадр ─────────────────────────────────────────────────────────
    pub(crate) pending: Option<Pending>,
    /// Запрошенное из кода копирование: исполняется виджетом в следующем кадре.
    pub(crate) pending_copy: Option<crate::config::CopyFormat>,
    /// Карта строк режима `collapse_holes` (`None` — обычная сетка) и ключ,
    /// по которому она построена: `((len, base, holes_version), bpr)`.
    pub(crate) rowmap: Option<std::sync::Arc<crate::rowmap::RowMap>>,
    pub(crate) rowmap_key: Option<(crate::rowmap::ScanKey, usize)>,
    /// Читаемые отрезки источника под ключом `(len, base, holes_version)`.
    pub(crate) rowmap_scan: Option<crate::rowmap::RegionScan>,
    /// Подписи строк-разделителей: `(эпоха карты, отпечаток подписи, база)` и
    /// готовые тексты по номеру серии — без аллокаций каждый кадр.
    pub(crate) gap_texts: GapTexts,
    /// Куски строк данных последнего кадра (смещения источника).
    pub(crate) pieces: Vec<Range<u64>>,
    /// Растёт, когда карта (или сам режим) поменялась, — повод заново
    /// привязать прокрутку к адресу верхней строки.
    pub(crate) rowmap_epoch: u64,
    /// Окна/детект/вхождения для второго и следующих видимых кусков кадра
    /// при сжатии дырок: у каждого куска свой кэш, иначе соседние куски
    /// перечитывали бы друг друга каждый кадр.
    pub(crate) slots: Vec<PieceSlot>,
    pub(crate) flash: Option<Flash>,
    pub(crate) hover: Option<Hit>,
    pub(crate) drag: Option<Drag>,
    pub(crate) has_focus: bool,
    /// `(len, version, base)` источника в прошлом кадре.
    pub(crate) seen_source: Option<(u64, u64, u64)>,
    pub(crate) last_bpr: usize,
    /// Смещение верхней видимой строки — для сохранения при смене bpr.
    pub(crate) top_offset: u64,
    /// `(first_row, last_row, bpr)` прошлого кадра — для `viewport_changed`.
    pub(crate) last_viewport: Option<(u64, u64, usize)>,
    /// Геометрия прошлого кадра.
    pub(crate) geometry: Option<crate::layout::Geometry>,
    pub(crate) viewport: Option<Range<u64>>,
    pub(crate) rows_fitting: f32,
    /// Время последней правки — для мигания курсора.
    pub(crate) last_edit_time: f64,
    // ── Overlays ─────────────────────────────────────────────────────
    pub(crate) goto_popup: Option<GotoPopup>,
    pub(crate) search_popup: Option<SearchPopup>,
    pub(crate) copy_popup: bool,
    pub(crate) bookmarks_popup: bool,
    /// Порядок байтов инспектора (`None` — из конфига).
    pub(crate) inspector_endian: Option<Endian>,
    /// Кэш сводки по выделению (сумма/CRC/энтропия) — считается не чаще,
    /// чем меняются выделение, источник или патчи.
    pub(crate) summary: Option<crate::inspector::Summary>,
}

/// Кэш подписей разделителей: ключ и тексты по номеру серии.
pub(crate) type GapTexts = (Option<(u64, u64, u64)>, Vec<Option<String>>);

/// Кэши одного видимого куска (см. [`HexState::slots`]).
#[derive(Default)]
pub(crate) struct PieceSlot {
    pub window: FrameWindow,
    pub detected: Detected,
    pub sel_occ: Vec<u64>,
    pub sel_occ_key: Option<(u64, u64, u64, u64)>,
}

impl Default for HexState {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for HexState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HexState")
            .field("cursor", &self.cursor)
            .field("sel", &self.sel)
            .field("column", &self.column)
            .field("editing", &self.editing.is_some())
            .field("scroll", &self.scroll)
            .field("patches", &self.patches.len())
            .field("search_results", &self.search.results.len())
            .finish_non_exhaustive()
    }
}

impl HexState {
    /// Предел [`HexState::fill_offsets`] (байт): undo хранит значения
    /// до и после.
    pub const MAX_FILL: u64 = 64 * 1024 * 1024;

    #[must_use]
    pub fn new() -> Self {
        Self {
            cursor: 0,
            anchor: 0,
            sel: None,
            column: Column::Data,
            editing: None,
            linked: None,
            scroll: ScrollPos::ZERO,
            scroll_anim: None,
            drawn: (0, 0.0),
            font_size: None,
            font_zoom: Default::default(),
            patches: Patches::new(),
            undo: UndoStack::default(),
            history: NavigationHistory::new(100),
            bookmarks: Bookmarks::new(),
            search: SearchState::default(),
            overview: OverviewCache::default(),
            window: FrameWindow::default(),
            detected: Detected::default(),
            styles: Vec::new(),
            glyphs: GlyphCache::default(),
            palette: Palette::empty(),
            sel_occ: Vec::new(),
            sel_occ_key: None,
            fmt: String::with_capacity(64),
            text_scratch: Vec::new(),
            tooltip: egui_hint::HintCache::new(),
            hover_delay: egui_hint::HoverDelay::new(),
            pending: None,
            pending_copy: None,
            rowmap: None,
            rowmap_key: None,
            rowmap_scan: None,
            gap_texts: (None, Vec::new()),
            pieces: Vec::new(),
            rowmap_epoch: 0,
            slots: Vec::new(),
            flash: None,
            hover: None,
            drag: None,
            has_focus: false,
            seen_source: None,
            last_bpr: 0,
            top_offset: 0,
            last_viewport: None,
            geometry: None,
            viewport: None,
            rows_fitting: 0.0,
            last_edit_time: f64::NEG_INFINITY,
            goto_popup: None,
            search_popup: None,
            copy_popup: false,
            bookmarks_popup: false,
            inspector_endian: None,
            summary: None,
        }
    }

    // ── Курсор / выделение ────────────────────────────────────────────

    /// Текст копирования выделения (или байта/юнита под курсором) в формате
    /// `fmt` — тот же путь, что у Ctrl+C: правки патчей учтены, предел
    /// [`HexConfig::copy_limit`] обрезает хвост (`truncated`). Недоступные
    /// байты (дырки без патча): hex-форматы пишут `??` (`had_holes`),
    /// прочие форматы отказывают ([`CopyRejection::Holes`](crate::clipboard::CopyRejection::Holes)); пустой источник
    /// или выделение — [`CopyRejection::Nothing`](crate::clipboard::CopyRejection::Nothing). В буфер обмена и в
    /// события ничего не пишется — это делает вызывающий (меню хоста).
    /// Для строки `HexDump` берётся ширина строки последнего кадра
    /// (до первого кадра — фиксированная из конфига или 16).
    pub fn copy_as(
        &self,
        source: &dyn HexSource,
        cfg: &HexConfig,
        fmt: crate::config::CopyFormat,
    ) -> Result<crate::clipboard::CopyOutcome, crate::clipboard::CopyRejection> {
        let bpr = if self.last_bpr != 0 {
            self.last_bpr
        } else if let crate::config::BytesPerRow::Fixed(n) = cfg.bytes_per_row {
            crate::config::BytesPerRow::normalize(usize::from(n), cfg.unit)
        } else {
            16
        };
        crate::input::copy_payload(source, cfg, self, fmt, bpr)
    }

    /// Запросить копирование в формате `fmt`: виджет исполнит его в
    /// следующем кадре тем же путём, что Ctrl+C, — запишет в буфер обмена
    /// и выставит `HexEvents::copied` / `copy_truncated`. Работает без
    /// фокуса виджета. Вызов обычно идёт из обработчика клика (кадр
    /// перерисуется сам); из фонового кода — `ctx.request_repaint()`.
    pub fn request_copy(&mut self, fmt: crate::config::CopyFormat) {
        self.pending_copy = Some(fmt);
    }

    /// Смещение курсора.
    #[must_use]
    pub fn cursor_offset(&self) -> u64 {
        self.cursor
    }

    /// Активная колонка.
    #[must_use]
    pub fn column(&self) -> Column {
        self.column
    }

    /// Идёт правка.
    #[must_use]
    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// Неподтверждённый draft до явного программного изменения курсора/патчей.
    /// Такие изменения принадлежат приложению; сохраните draft при необходимости.
    #[must_use]
    pub fn edit_draft(&self) -> Option<crate::events::HexEditDraft> {
        self.editing.and_then(|e| e.nibble)
    }

    /// Поставить курсор (смещение) без прокрутки и истории.
    pub fn set_cursor_offset(&mut self, offset: u64) {
        self.cursor = offset;
        self.anchor = offset;
        self.sel = None;
        self.editing = None;
        self.undo.break_coalescing();
    }

    /// Выделение `[lo, hi)` в смещениях.
    #[must_use]
    pub fn selection_offsets(&self) -> Option<Range<u64>> {
        self.sel.map(|(lo, hi)| lo..hi)
    }

    /// Выделить диапазон смещений (курсор — в начало).
    pub fn select_offsets(&mut self, range: Range<u64>) {
        if range.end <= range.start {
            self.sel = None;
            return;
        }
        self.sel = Some((range.start, range.end));
        self.anchor = range.start;
        self.cursor = range.start;
        self.editing = None;
    }

    /// Снять выделение.
    pub fn clear_selection(&mut self) {
        self.sel = None;
        self.anchor = self.cursor;
    }

    /// Связанный диапазон смещений — лёгкая подсветка «это место открыто
    /// в листинге/графе». Меняется каждый кадр без перестройки индекса
    /// регионов; `None` — снять.
    pub fn set_linked_offsets(&mut self, range: Option<Range<u64>>) {
        self.linked = range.filter(|r| r.end > r.start).map(|r| (r.start, r.end));
    }

    /// Текущий связанный диапазон.
    #[must_use]
    pub fn linked_offsets(&self) -> Option<Range<u64>> {
        self.linked.map(|(lo, hi)| lo..hi)
    }

    // ── Переходы ──────────────────────────────────────────────────────

    /// Перейти к смещению: курсор, история, прокрутка, вспышка.
    pub fn goto_offset(&mut self, offset: u64) {
        self.pending = Some(Pending::Goto {
            offset,
            push_history: true,
            select_len: None,
            flash: true,
            align: ScrollAlign::Center,
        });
    }

    /// Прокрутить к смещению без смены курсора.
    pub fn scroll_to_offset(&mut self, offset: u64, align: ScrollAlign) {
        self.pending = Some(Pending::Scroll { offset, align });
    }

    /// Открыть overlay goto.
    pub fn request_goto(&mut self) {
        self.goto_popup = Some(GotoPopup {
            focus: true,
            ..GotoPopup::default()
        });
        self.search_popup = None;
    }

    /// Открыть overlay поиска (с начальным текстом).
    pub fn request_search(&mut self, query: Option<&str>) {
        let mut p = self.search_popup.take().unwrap_or_default();
        if let Some(q) = query {
            p.buf = q.to_owned();
        }
        p.focus = true;
        self.search_popup = Some(p);
        self.goto_popup = None;
    }

    /// Запустить поиск по всему источнику (задача выполняется в кадрах
    /// виджета).
    pub fn find(&mut self, query: SearchQuery, source_len: u64, cfg: &HexConfig) {
        self.find_scoped(query, SearchScope::default(), source_len, cfg);
    }

    /// Запустить поиск в области: диапазон, направление, «только первое».
    /// Например, «найти предыдущее от курсора» —
    /// `SearchScope::prev_before(cursor, pattern_len, len)`.
    pub fn find_scoped(
        &mut self,
        query: SearchQuery,
        scope: SearchScope,
        source_len: u64,
        cfg: &HexConfig,
    ) {
        self.search.start(
            query,
            scope,
            source_len,
            cfg.search.max_results,
            cfg.search.chunk,
        );
    }

    #[must_use]
    pub fn search(&self) -> &SearchState {
        &self.search
    }

    /// Сбросить результаты поиска.
    pub fn clear_search(&mut self) {
        self.search.clear();
    }

    /// Видимые строки как диапазон смещений `[first_row_off, last_row_end)`.
    ///
    /// При `HexConfig::collapse_holes` диапазон **накрывает скрытые
    /// пропуски** между видимыми кусками: это охват от первой до последней
    /// видимой строки данных, а не набор показанных байт. Для точных
    /// границ — [`HexState::visible_pieces`].
    #[must_use]
    pub fn viewport_offsets(&self) -> Option<Range<u64>> {
        self.viewport.clone()
    }

    /// Показанные в последнем кадре куски строк данных — смещения источника
    /// `[начало первой строки, конец последней)` по сериям, сверху вниз.
    /// Без сжатия дырок — один кусок, равный [`HexState::viewport_offsets`];
    /// со сжатием — по куску на серию, строки-разделители и скрытые
    /// пропуски в них не входят. До первого кадра пусто.
    #[must_use]
    pub fn visible_pieces(&self) -> &[Range<u64>] {
        &self.pieces
    }

    /// Геометрия колонок прошлого кадра (позиции ячеек на экране, логические
    /// точки). `None` до первого кадра. Вместе с [`HexState::drawn_scroll`]
    /// даёт прямоугольник ячейки байта — см. [`crate::layout::Geometry`].
    #[must_use]
    pub fn geometry(&self) -> Option<&crate::layout::Geometry> {
        self.geometry.as_ref()
    }

    /// `(первая строка, доля)`, от которых нарисован прошлый кадр (с
    /// учётом `snap_scroll`). Это именно те `(first, frac)`, которые нужно
    /// передавать в `Geometry::row_y` / `row_at_y` / `hit`.
    #[must_use]
    pub fn drawn_scroll(&self) -> (u64, f32) {
        self.drawn
    }

    /// Прокрутка в строках (дробная). Приблизительна за 2⁵³ строк — для
    /// точной позиции см. [`HexState::scroll_position`].
    #[must_use]
    pub fn scroll_row(&self) -> f64 {
        self.scroll.as_f64()
    }

    /// Точная позиция прокрутки: `(строка, доля 0..1)`.
    #[must_use]
    pub fn scroll_position(&self) -> (u64, f32) {
        (self.scroll.row, self.scroll.frac as f32)
    }

    /// Счётчик раскладок текста за всё время — диагностика «стабильного
    /// кадра»: в простое не растёт.
    #[must_use]
    pub fn glyph_layouts(&self) -> u64 {
        self.glyphs.layouts
    }

    /// Счётчик чтений окна источника за всё время — диагностика: в простое
    /// (без смены окна/версии) не растёт.
    #[must_use]
    pub fn window_reads(&self) -> u64 {
        self.window.reads + self.slots.iter().map(|s| s.window.reads).sum::<u64>()
    }

    /// Прогресс расчёта энтропии overview `0..=1`.
    #[must_use]
    pub fn overview_progress(&self) -> f32 {
        self.overview.progress()
    }

    /// Масштаб шрифта (`None` — из конфига). Не число/бесконечность —
    /// сброс к конфигу.
    pub fn set_font_size(&mut self, px: Option<f32>) {
        self.font_size = px
            .filter(|p| p.is_finite())
            .map(|p| p.clamp(crate::layout::FONT_MIN, crate::layout::FONT_MAX));
    }

    #[must_use]
    pub fn font_size(&self) -> Option<f32> {
        self.font_size
    }

    // ── Патчи / undo ──────────────────────────────────────────────────

    #[must_use]
    pub fn patches(&self) -> &Patches {
        &self.patches
    }

    /// Забрать патчи (оверлей очищается, undo сбрасывается).
    pub fn take_patches(&mut self) -> Patches {
        self.replace_patches(Patches::new())
    }

    /// Сбросить патчи и undo.
    pub fn clear_patches(&mut self) {
        let _ = self.take_patches();
    }

    /// Подменить оверлей (например, загруженный из проекта). Undo
    /// сбрасывается, кэши видят новую версию. Возвращает прежний оверлей.
    pub fn replace_patches(&mut self, mut patches: Patches) -> Patches {
        patches.continue_versions_after(self.patches.version());
        self.undo.clear();
        self.window.invalidate();
        self.slots.clear();
        std::mem::replace(&mut self.patches, patches)
    }

    /// Обновить оригиналы патчей по текущему содержимому источника
    /// (живая память поменялась): совпавшие с новым значением байты
    /// перестают быть патчами. `true` — оверлей изменился.
    pub fn refresh_originals(&mut self, source: &dyn HexSource) -> bool {
        self.patches.refresh_originals(source)
    }

    #[must_use]
    pub fn undo_stack(&self) -> &UndoStack {
        &self.undo
    }

    /// Начать группу undo: правки до парного [`HexState::end_undo_group`]
    /// откатываются одним `Ctrl+Z`.
    pub fn begin_undo_group(&mut self) {
        self.undo.begin_group();
    }

    /// Закончить группу undo.
    pub fn end_undo_group(&mut self) {
        self.undo.end_group();
    }

    /// Выполнить правки одной группой undo.
    /// При unwind группа закрывается, а уже применённые правки сохраняются.
    pub fn with_undo_group<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        // Guard владеет reborrow состояния, поэтому callback получает обычный
        // &mut без unsafe. Drop завершает только свой уровень вложенности.
        struct GroupScope<'a>(&'a mut HexState);
        impl Drop for GroupScope<'_> {
            fn drop(&mut self) {
                self.0.undo.end_group();
            }
        }
        self.undo.begin_group();
        let scope = GroupScope(self);
        f(&mut *scope.0)
    }

    /// Прочитать байты с наложенными патчами. Возвращает число прочитанных
    /// из источника (дырки — нули, но данные за дыркой не теряются и патчи
    /// в дырках видны).
    pub fn read_patched(&self, source: &dyn HexSource, offset: u64, out: &mut [u8]) -> usize {
        let n = crate::source::read_holes(source, offset, out, None, None).got;
        self.patches.apply_to(out, offset);
        n
    }

    /// Как [`HexState::read_patched`], плюс маска достоверности: `valid[i]` —
    /// байт прочитан из источника или закрыт патчем (иначе дырка, в `out` — 0).
    pub(crate) fn read_patched_valid(
        &self,
        source: &dyn HexSource,
        offset: u64,
        out: &mut [u8],
        valid: &mut [bool],
    ) {
        crate::source::read_holes(source, offset, out, Some(valid), None);
        self.patches.apply_to(out, offset);
        for (p, _, new) in self.patches.segments(offset..offset + out.len() as u64) {
            let i = (p - offset) as usize;
            let end = (i + new.len()).min(valid.len());
            valid[i..end].fill(true);
        }
    }

    /// Сырые байты источника (без патчей): из окна кадра, если оно
    /// покрывает диапазон и актуально, иначе одним чтением с обходом
    /// дырок. Дырки — нули с `valid = false`.
    pub(crate) fn read_raw(
        &self,
        source: &dyn HexSource,
        offset: u64,
        out: &mut [u8],
        valid: &mut [bool],
    ) {
        if !self.window.raw_block(source, offset, out, valid) {
            crate::source::read_holes(source, offset, out, Some(valid), None);
        }
    }

    /// Байт с учётом патчей: `None` — дырка/за концом и не патчен.
    ///
    /// Не патченный байт берётся из **сырого** слоя окна (или источника):
    /// вид окна собран под версию патчей прошлого кадра и после
    /// undo/отката/правки в этом кадре мог бы вернуть уже снятый патч.
    #[must_use]
    pub fn byte_at(&self, source: &dyn HexSource, offset: u64) -> Option<u8> {
        if let Some(b) = self.patches.get(offset) {
            return Some(b);
        }
        if let Some(raw) = self.window.raw_byte(source, offset) {
            return raw;
        }
        let mut buf = [0u8; 1];
        (source.read(offset, &mut buf) == 1).then_some(buf[0])
    }

    /// Записать байт в оверлей (`true` — значение изменилось).
    #[must_use = "false означает, что правка не применилась"]
    pub fn write_byte(&mut self, source: &dyn HexSource, offset: u64, value: u8, now: f64) -> bool {
        self.write_bytes_kind(source, offset, &[value], EditKind::Api, now)
    }

    /// Записать блок в оверлей.
    #[must_use = "false означает, что правка не применилась"]
    pub fn write_bytes(
        &mut self,
        source: &dyn HexSource,
        offset: u64,
        bytes: &[u8],
        now: f64,
    ) -> bool {
        self.write_bytes_kind(source, offset, bytes, EditKind::Api, now)
    }

    /// Заполнить диапазон смещений повтором `pattern` — одна запись undo.
    /// `Ok(false)` — значения уже такие.
    pub fn fill_offsets(
        &mut self,
        source: &dyn HexSource,
        range: Range<u64>,
        pattern: &[u8],
        now: f64,
    ) -> Result<bool, FillError> {
        if pattern.is_empty() {
            return Err(FillError::EmptyPattern);
        }
        let end = range.end.min(source.len());
        if range.start >= end {
            return Err(FillError::OutOfSource);
        }
        let len = end - range.start;
        if len > Self::MAX_FILL {
            return Err(FillError::TooLarge {
                len,
                limit: Self::MAX_FILL,
            });
        }
        let bytes: Vec<u8> = pattern.iter().copied().cycle().take(len as usize).collect();
        Ok(self.write_bytes_kind(source, range.start, &bytes, EditKind::Fill, now))
    }

    /// Заполнить выделение повтором `pattern` (без выделения —
    /// [`FillError::OutOfSource`]).
    pub fn fill_selection(
        &mut self,
        source: &dyn HexSource,
        pattern: &[u8],
        now: f64,
    ) -> Result<bool, FillError> {
        let Some((lo, hi)) = self.sel else {
            return Err(FillError::OutOfSource);
        };
        self.fill_offsets(source, lo..hi, pattern, now)
    }

    pub(crate) fn write_bytes_kind(
        &mut self,
        source: &dyn HexSource,
        offset: u64,
        bytes: &[u8],
        kind: EditKind,
        now: f64,
    ) -> bool {
        self.write_bytes_kind_checked(source, offset, bytes, kind, now, None)
            .unwrap_or(false)
    }

    /// До мутации overlay/undo сверяем origin после всех чтений originals.
    /// `Err` — optimistic race, никаких частичных правок не применено.
    pub(crate) fn write_bytes_kind_checked(
        &mut self,
        source: &dyn HexSource,
        offset: u64,
        bytes: &[u8],
        kind: EditKind,
        now: f64,
        origin: Option<(u64, u64, u64)>,
    ) -> Result<bool, ()> {
        let matches = || {
            origin.is_none_or(|origin| origin == (source.len(), source.base(), source.version()))
        };
        if !matches() {
            return Err(());
        }
        if bytes.is_empty() || offset >= source.len() {
            return Ok(false);
        }
        // Минимум — в `u64`: на 32-битном таргете каст `len - offset` до
        // `min` беззвучно усекал бы длину.
        let n = (bytes.len() as u64).min(source.len() - offset) as usize;
        // Один блочный чтение вместо двух одиночных `read` на байт.
        let mut raw = vec![0u8; n];
        let mut valid = vec![false; n];
        self.read_raw(source, offset, &mut raw, &mut valid);
        if !matches() {
            return Err(());
        }
        // Текущее значение: патч или источник; для дырки оригинал
        // неизвестен — считаем 0x00, тогда откат снимет патч и байт снова
        // станет `??`.
        let mut old = raw.clone();
        self.patches.apply_to(&mut old, offset);
        if !self.patches.splice(offset, &raw, &bytes[..n]) {
            return Ok(false);
        }
        self.undo
            .push(Edit::block(offset, &old, &bytes[..n], kind), now);
        self.last_edit_time = now;
        Ok(true)
    }

    /// Откатить патчи в `[lo, hi)` к оригиналам — одна запись undo на все
    /// разбросанные отрезки, итерация только по патчам диапазона.
    pub(crate) fn revert_range(&mut self, lo: u64, hi: u64, now: f64) -> bool {
        let edits: Vec<Edit> = self
            .patches
            .segments(lo..hi)
            .map(|(off, orig, new)| Edit::block(off, new, orig, EditKind::Revert))
            .collect();
        if edits.is_empty() {
            return false;
        }
        self.undo.begin_group();
        for e in edits {
            self.undo.push(e, now);
        }
        self.patches.revert_range(lo..hi);
        self.undo.end_group();
        self.last_edit_time = now;
        true
    }

    /// Применить значения правки: `values` — `old` (undo) или `new` (redo).
    fn apply_values(&mut self, source: &dyn HexSource, offset: u64, values: &[u8]) {
        let range = offset..offset.saturating_add(values.len() as u64);
        let n = (range.end - range.start) as usize;
        // Оригиналы нужны только непатченным байтам: если весь отрезок
        // патчен (откат вставки), источник не читается.
        let mut raw = vec![0u8; n];
        if !self.patches.covers(range.clone()) {
            let mut valid = vec![false; n];
            self.read_raw(source, offset, &mut raw, &mut valid);
        }
        let _ = self.patches.splice(offset, &raw, &values[..n]);
    }

    /// Отменить последнюю запись undo. Курсор — на начало её первой правки.
    #[must_use = "false означает, что правка не применилась"]
    pub fn undo(&mut self, source: &dyn HexSource) -> bool {
        let Some(edits) = self.undo.undo() else {
            return false;
        };
        let edits: Vec<(u64, Vec<u8>)> = edits.iter().map(|e| (e.offset, e.old.to_vec())).collect();
        // В обратном порядке: правки группы могут перекрываться.
        for (off, old) in edits.iter().rev() {
            self.apply_values(source, *off, old);
        }
        let offset = edits.first().map_or(self.cursor, |e| e.0);
        self.cursor = offset;
        self.anchor = offset;
        self.sel = None;
        self.editing = None;
        true
    }

    /// Повторить отменённую запись.
    #[must_use = "false означает, что правка не применилась"]
    pub fn redo(&mut self, source: &dyn HexSource) -> bool {
        let Some(edits) = self.undo.redo() else {
            return false;
        };
        let edits: Vec<(u64, Vec<u8>)> = edits.iter().map(|e| (e.offset, e.new.to_vec())).collect();
        for (off, new) in &edits {
            self.apply_values(source, *off, new);
        }
        if let Some((off, new)) = edits.last() {
            self.cursor = off.saturating_add(new.len().saturating_sub(1) as u64);
        }
        self.anchor = self.cursor;
        self.sel = None;
        self.editing = None;
        true
    }

    // ── История / закладки ────────────────────────────────────────────

    #[must_use]
    pub fn history(&self) -> &NavigationHistory<Anchor> {
        &self.history
    }

    /// История для изменения: убрать точки (`retain`), очистить, задать общий
    /// предел.
    pub fn history_mut(&mut self) -> &mut NavigationHistory<Anchor> {
        &mut self.history
    }

    /// Закладки (только чтение).
    #[must_use]
    pub fn bookmarks(&self) -> &Bookmarks {
        &self.bookmarks
    }

    /// Закладки для изменения.
    pub fn bookmarks_mut(&mut self) -> &mut Bookmarks {
        &mut self.bookmarks
    }

    /// Сделать активными кэши куска `k` (`0` — основные, остальные лежат в
    /// `slots[k - 1]`); парный вызов возвращает всё назад.
    pub(crate) fn swap_slot(&mut self, k: usize) {
        if k == 0 {
            return;
        }
        if self.slots.len() < k {
            self.slots.resize_with(k, PieceSlot::default);
        }
        let slot = &mut self.slots[k - 1];
        std::mem::swap(&mut self.window, &mut slot.window);
        std::mem::swap(&mut self.detected, &mut slot.detected);
        std::mem::swap(&mut self.sel_occ, &mut slot.sel_occ);
        std::mem::swap(&mut self.sel_occ_key, &mut slot.sel_occ_key);
    }

    /// Указатель, начинающийся в `off`, — по детекту любого видимого куска.
    pub(crate) fn pointer_at(&self, off: u64) -> Option<crate::detect::DetSpan> {
        std::iter::once(&self.detected)
            .chain(self.slots.iter().map(|s| &s.detected))
            .find_map(|d| d.pointer_at(off).copied())
    }

    /// Поколение окна и число прогонов детекта куска, в который попал `off`
    /// (ключ кэша подсказки: у каждого куска сжатия свои окно и детект).
    pub(crate) fn piece_stamp(&self, off: u64) -> (u64, u64) {
        std::iter::once((&self.window, &self.detected))
            .chain(self.slots.iter().map(|s| (&s.window, &s.detected)))
            .find(|(w, _)| w.index(off).is_some())
            .map_or((self.window.generation, self.detected.runs), |(w, d)| {
                (w.generation, d.runs)
            })
    }

    /// Детектированные фрагменты, содержащие `off`, — по всем видимым кускам.
    pub(crate) fn detected_at(&self, off: u64) -> Vec<crate::detect::DetSpan> {
        std::iter::once(&self.detected)
            .chain(self.slots.iter().map(|s| &s.detected))
            .flat_map(|d| d.at(off).copied())
            .collect()
    }

    /// Дисплейная строка для строки сетки (без сжатия дырок — она же).
    #[inline]
    pub(crate) fn display_row(&self, grow: u64) -> u64 {
        self.rowmap.as_ref().map_or(grow, |m| m.display_of(grow))
    }

    /// Обновить карту строк под конфиг, источник и `bpr`.
    ///
    /// Два слоя: читаемые отрезки ([`RegionScan`]) обходятся порциями по
    /// бюджету кадра и живут под ключом `(len, base, holes_version)`; карта
    /// строк из них (чистый CPU) — под `bpr`. Смена `version()` данных и
    /// `bpr` источник заново не обходят. Пока обход идёт, прежняя карта
    /// (если ключ `(len, base)` тот же) остаётся, а кадр просит перерисовку;
    /// сдавшийся обход сбрасывает сжатие и выставляет
    /// `HexEvents::collapse_incomplete`.
    pub(crate) fn update_rowmap(
        &mut self,
        enabled: bool,
        source: &dyn HexSource,
        bpr: usize,
        ctx: &egui::Context,
        events: &mut crate::events::HexEvents,
    ) {
        use crate::rowmap::{RegionScan, STEP_CALLS, STEP_TIME, ScanState};
        let drop_map = |s: &mut Self| {
            if s.rowmap.take().is_some() {
                s.rowmap_epoch += 1;
            }
            s.rowmap_key = None;
        };
        if !enabled || source.is_empty() {
            drop_map(self);
            self.rowmap_scan = None;
            return;
        }
        let skey = (source.len(), source.base(), source.holes_version());
        if self.rowmap_scan.as_ref().map(|s| s.key) != Some(skey) {
            // Поменялись длина/база — прежняя карта не годится совсем;
            // поменялась только версия регионов — покажем её до готовности.
            if self
                .rowmap_scan
                .as_ref()
                .is_none_or(|s| (s.key.0, s.key.1) != (skey.0, skey.1))
            {
                drop_map(self);
            }
            self.rowmap_scan = Some(RegionScan::new(skey));
        }
        let Some(scan) = self.rowmap_scan.as_mut() else {
            return;
        };
        if scan.state() == ScanState::Building {
            scan.step(source, STEP_CALLS, Some(Instant::now() + STEP_TIME));
        }
        match scan.state() {
            ScanState::Building => {
                // Событийно: перерисовка только пока строим.
                ctx.request_repaint();
                return;
            }
            ScanState::GaveUp => {
                if !scan.reported {
                    scan.reported = true;
                    events.collapse_incomplete = true;
                }
                drop_map(self);
                return;
            }
            ScanState::Done => {}
        }
        let key = (skey, bpr);
        if self.rowmap_key == Some(key) {
            return;
        }
        self.rowmap_key = Some(key);
        let built = crate::rowmap::RowMap::from_ranges(scan.ranges(), bpr);
        let same = match (&self.rowmap, &built) {
            (None, None) => true,
            (Some(a), Some(b)) => **a == *b,
            _ => false,
        };
        if !same {
            self.rowmap = built.map(std::sync::Arc::new);
            self.rowmap_epoch += 1;
        }
    }

    /// Текущая точка истории (курсор + сдвиг от верха окна).
    pub(crate) fn anchor_now(&self, base: u64, bpr: usize) -> Anchor {
        let row = self.display_row(self.cursor / bpr.max(1) as u64);
        Anchor {
            address: base.wrapping_add(self.cursor),
            viewport_offset: usize::try_from(row.saturating_sub(self.scroll.row))
                .unwrap_or(usize::MAX),
        }
    }

    // ── Overlays ──────────────────────────────────────────────────────

    /// Открыт ли какой-либо overlay.
    #[must_use]
    pub fn overlay_open(&self) -> bool {
        self.goto_popup.is_some()
            || self.search_popup.is_some()
            || self.copy_popup
            || self.bookmarks_popup
    }

    /// Закрыть все overlays.
    pub fn close_overlays(&mut self) {
        self.goto_popup = None;
        self.search_popup = None;
        self.copy_popup = false;
        self.bookmarks_popup = false;
    }

    /// Порядок байтов инспектора.
    #[must_use]
    pub fn inspector_endian(&self, cfg: &HexConfig) -> Endian {
        self.inspector_endian.unwrap_or(cfg.endian)
    }

    pub fn set_inspector_endian(&mut self, endian: Option<Endian>) {
        self.inspector_endian = endian;
    }

    // ── Внутреннее ────────────────────────────────────────────────────

    /// Сбросить все кэши кадра (смена источника).
    ///
    /// Включает результаты поиска: их оффсеты валидны только на прошлой
    /// версии источника, а виджет использует их для подчёркивания
    /// совпадений и тиков на overview-полосе. Без сброса подсветка
    /// оказывается там, где искомого больше нет.
    pub(crate) fn invalidate_caches(&mut self) {
        self.window.invalidate();
        self.slots.clear();
        self.detected.invalidate();
        self.overview.invalidate();
        self.sel_occ_key = None;
        self.tooltip.clear();
        self.search.clear();
    }
}

/// Значение анимации в момент `now` (ease-out cubic).
pub(crate) fn current_anim_value(a: &ScrollAnim, now: f64) -> ScrollPos {
    let t = ((now - a.t0) / f64::from(a.dur.max(1e-3))).clamp(0.0, 1.0);
    let e = 1.0 - (1.0 - t).powi(3);
    if t >= 1.0 {
        return a.to;
    }
    a.from.add_rows(a.to.rows_since(a.from) * e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checked_hex_write_read_race_preserves_committed_overlay_and_history() {
        use std::cell::Cell;
        struct Publishing {
            version: Cell<u64>,
            armed: Cell<bool>,
        }
        impl HexSource for Publishing {
            fn len(&self) -> u64 {
                128
            }
            fn version(&self) -> u64 {
                self.version.get()
            }
            fn read(&self, offset: u64, out: &mut [u8]) -> usize {
                if self.armed.replace(false) {
                    self.version.set(self.version.get() + 1);
                }
                let n = out.len().min((128 - offset) as usize);
                out[..n].fill(0x12);
                n
            }
        }
        let source = Publishing {
            version: Cell::new(1),
            armed: Cell::new(false),
        };
        let mut state = HexState::new();
        assert!(state.write_byte(&source, 1, 0xAB, 0.0));
        let undo = state.undo.undo_count();
        let redo = state.undo.redo_count();
        source.armed.set(true);
        assert_eq!(
            state.write_bytes_kind_checked(
                &source,
                0,
                &[0xA2],
                EditKind::Hex,
                1.0,
                Some((128, 0, 1))
            ),
            Err(())
        );
        assert_eq!(source.version.get(), 2);
        assert_eq!(state.patches.get(0), None);
        assert_eq!(state.patches.get(1), Some(0xAB));
        assert_eq!(state.undo.undo_count(), undo);
        assert_eq!(state.undo.redo_count(), redo);
    }

    /// Регрессия H1: после undo в том же кадре вид окна ещё содержит
    /// снятый патч; повторная правка брала «старое» значение из него, и
    /// второй undo возвращал снятый патч.
    #[test]
    fn undo_then_rewrite_then_undo_restores_source_not_stale_patch() {
        let src = vec![0u8; 256];
        let mut st = HexState::new();
        let p = Patches::new();
        st.window.ensure(&src, &p, 0, 256);
        assert!(st.write_byte(&src, 5, 0xAA, 0.0));
        // Кадр: вид окна собран с патчем 0xAA.
        st.window.ensure(&src, &st.patches.clone(), 0, 256);
        assert!(st.undo(&src));
        assert_eq!(st.byte_at(&src, 5), Some(0), "сырой слой, не вид кадра");
        assert!(st.write_byte(&src, 5, 0xBB, 10.0));
        assert!(st.undo(&src));
        assert_eq!(st.patches().get(5), None, "патч 0xAA не воскрес");
        assert!(st.patches().is_empty());
    }

    #[test]
    fn redo_inside_a_hole_reapplies_the_patch() {
        struct Hole;
        impl HexSource for Hole {
            fn len(&self) -> u64 {
                64
            }
            fn read(&self, _: u64, _: &mut [u8]) -> usize {
                0
            }
        }
        let mut st = HexState::new();
        assert!(st.write_byte(&Hole, 10, 0xAB, 0.0));
        assert!(st.undo(&Hole));
        assert!(st.patches().is_empty());
        assert!(st.redo(&Hole));
        assert_eq!(st.patches().get(10), Some(0xAB), "redo в дырке работает");
    }

    #[test]
    fn revert_range_is_one_undo_record_for_scattered_patches() {
        let src = vec![0u8; 1 << 16];
        let mut st = HexState::new();
        st.undo.set_cap(8);
        for i in 0..1000u64 {
            assert!(st.write_byte(&src, i * 50, 0xEE, i as f64 * 10.0));
        }
        let before = st.patches().len();
        assert_eq!(before, 1000);
        assert!(st.revert_range(0, 1 << 16, 1e6));
        assert!(st.patches().is_empty());
        // Одна запись — и она полностью возвращает все 1000 патчей.
        assert!(st.undo(&src));
        assert_eq!(st.patches().len(), before);
        assert!(st.redo(&src));
        assert!(st.patches().is_empty());
    }

    #[test]
    fn fill_selection_is_one_record_and_validates_input() {
        let src = vec![0u8; 100];
        let mut st = HexState::new();
        st.select_offsets(10..17);
        assert_eq!(st.fill_selection(&src, &[1, 2, 3], 0.0), Ok(true));
        let mut buf = [0u8; 8];
        st.read_patched(&src, 10, &mut buf);
        assert_eq!(buf, [1, 2, 3, 1, 2, 3, 1, 0]);
        assert_eq!(st.undo_stack().undo_count(), 1);
        assert_eq!(st.fill_selection(&src, &[1, 2, 3], 1.0), Ok(false));
        assert_eq!(
            st.fill_offsets(&src, 0..10, &[], 0.0),
            Err(FillError::EmptyPattern)
        );
        assert_eq!(
            st.fill_offsets(&src, 200..300, &[1], 0.0),
            Err(FillError::OutOfSource)
        );
        struct Big;
        impl HexSource for Big {
            fn len(&self) -> u64 {
                u64::MAX
            }
            fn read(&self, _: u64, _: &mut [u8]) -> usize {
                0
            }
        }
        assert!(matches!(
            st.fill_offsets(&Big, 0..u64::MAX, &[1], 0.0),
            Err(FillError::TooLarge { .. })
        ));
        // Группа из API: две правки — одна запись.
        st.clear_patches();
        st.with_undo_group(|s| {
            assert!(s.write_byte(&src, 0, 1, 0.0));
            assert!(s.write_byte(&src, 90, 1, 0.0));
        });
        assert_eq!(st.undo_stack().undo_count(), 1);
        assert!(st.undo(&src));
        assert!(st.patches().is_empty());
    }

    #[test]
    fn replacing_patches_keeps_versions_monotonic() {
        let src = vec![0u8; 16];
        let mut st = HexState::new();
        assert!(st.write_byte(&src, 1, 1, 0.0));
        let v = st.patches().version();
        let taken = st.take_patches();
        assert_eq!(taken.len(), 1);
        assert!(
            st.patches().version() > v,
            "кэши с ключом по версии увидят смену"
        );
        assert!(!st.undo_stack().can_undo());
    }

    #[test]
    fn non_finite_font_size_resets_to_config() {
        let mut st = HexState::new();
        st.set_font_size(Some(f32::NAN));
        assert_eq!(st.font_size(), None);
        st.set_font_size(Some(f32::INFINITY));
        assert_eq!(st.font_size(), None);
        st.set_font_size(Some(100.0));
        assert_eq!(st.font_size(), Some(crate::layout::FONT_MAX));
    }
}
