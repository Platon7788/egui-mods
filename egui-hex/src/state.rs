//! Состояние виджета: курсор/выделение, прокрутка, патчи и undo, история,
//! закладки, поиск, overview, кэши кадра, overlays. Публичные методы —
//! программное управление (goto, select, find, undo…).

use std::ops::Range;

use egui_mods_core::bookmarks::Bookmarks;
use egui_mods_core::history::{Anchor, NavigationHistory};

use crate::config::{Endian, HexConfig, TextEncoding};
use crate::detect::Detected;
use crate::events::Column;
use crate::glyphs::GlyphCache;
use crate::layout::Hit;
use crate::overview::OverviewCache;
use crate::patches::Patches;
use crate::search::{SearchQuery, SearchState};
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
    pub nibble: Option<u8>,
}

/// Плавная прокрутка.
#[derive(Copy, Clone, Debug)]
pub(crate) struct ScrollAnim {
    pub from: f64,
    pub to: f64,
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
            focus: true,
        }
    }
}

/// Длительность анимации прокрутки, с.
pub(crate) const SCROLL_ANIM_DUR: f32 = 0.22;
/// Длительность вспышки, с.
pub(crate) const FLASH_DUR: f64 = 0.6;
/// Предел копирования, байт.
pub(crate) const COPY_CAP: u64 = 64 * 1024 * 1024;
/// Максимальная длина выделения для подсветки вхождений.
pub(crate) const SEL_OCC_MAX: u64 = 64;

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
    // ── Прокрутка ────────────────────────────────────────────────────
    pub(crate) scroll_row: f64,
    pub(crate) scroll_anim: Option<ScrollAnim>,
    pub(crate) font_size: Option<f32>,
    // ── Модель ───────────────────────────────────────────────────────
    pub(crate) patches: Patches,
    pub(crate) undo: UndoStack,
    pub(crate) history: NavigationHistory,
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
    pub(crate) sel_occ_key: Option<(u64, u64, u64, u64, u64)>,
    pub(crate) fmt: String,
    /// Scratch символов текстовой колонки: `(ячейка, символ, печатный, продолжение)`.
    pub(crate) text_scratch: Vec<(usize, char, bool, bool)>,
    // ── Кадр ─────────────────────────────────────────────────────────
    pub(crate) pending: Option<Pending>,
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
            .field("scroll_row", &self.scroll_row)
            .field("patches", &self.patches.len())
            .field("search_results", &self.search.results.len())
            .finish_non_exhaustive()
    }
}

impl HexState {
    #[must_use]
    pub fn new() -> Self {
        Self {
            cursor: 0,
            anchor: 0,
            sel: None,
            column: Column::Data,
            editing: None,
            scroll_row: 0.0,
            scroll_anim: None,
            font_size: None,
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
            pending: None,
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

    /// Запустить поиск программно (задача выполняется в кадрах виджета).
    pub fn find(&mut self, query: SearchQuery, source_len: u64, cfg: &HexConfig) {
        self.search
            .start(query, source_len, cfg.search.max_results, cfg.search.chunk);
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
    #[must_use]
    pub fn viewport_offsets(&self) -> Option<Range<u64>> {
        self.viewport.clone()
    }

    /// Геометрия колонок прошлого кадра (позиции ячеек на экране).
    #[doc(hidden)]
    #[must_use]
    pub fn geometry(&self) -> Option<&crate::layout::Geometry> {
        self.geometry.as_ref()
    }

    /// Прокрутка в строках (дробная).
    #[must_use]
    pub fn scroll_row(&self) -> f64 {
        self.scroll_row
    }

    /// Счётчик раскладок текста за всё время — метрика «стабильный кадр».
    #[doc(hidden)]
    #[must_use]
    pub fn glyph_layouts(&self) -> u64 {
        self.glyphs.layouts
    }

    /// Счётчик чтений окна за всё время.
    #[doc(hidden)]
    #[must_use]
    pub fn window_reads(&self) -> u64 {
        self.window.reads
    }

    /// Прогресс расчёта энтропии overview `0..=1`.
    #[must_use]
    pub fn overview_progress(&self) -> f32 {
        let n = self.overview.entropy.len();
        if n == 0 {
            1.0
        } else {
            self.overview.entropy_done as f32 / n as f32
        }
    }

    /// Масштаб шрифта (`None` — из конфига).
    pub fn set_font_size(&mut self, px: Option<f32>) {
        self.font_size = px.map(|p| p.clamp(crate::layout::FONT_MIN, crate::layout::FONT_MAX));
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
        self.undo.clear();
        self.window.invalidate();
        std::mem::take(&mut self.patches)
    }

    /// Сбросить патчи и undo.
    pub fn clear_patches(&mut self) {
        self.patches.clear();
        self.undo.clear();
        self.window.invalidate();
    }

    #[must_use]
    pub fn undo_stack(&self) -> &UndoStack {
        &self.undo
    }

    /// Прочитать байты с наложенными патчами. Возвращает число прочитанных
    /// из источника (дырки — нули, но данные за дыркой не теряются и патчи
    /// в дырках видны).
    pub fn read_patched(&self, source: &dyn HexSource, offset: u64, out: &mut [u8]) -> usize {
        let n = crate::source::read_filling_holes(source, offset, out);
        self.patches.apply_to(out, offset);
        n
    }

    /// Байт с учётом патчей: `None` — дырка/за концом и не патчен.
    #[must_use]
    pub fn byte_at(&self, source: &dyn HexSource, offset: u64) -> Option<u8> {
        if let Some(b) = self.patches.get(offset) {
            return Some(b);
        }
        if let Some(b) = self.window.byte(offset) {
            return Some(b);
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

    pub(crate) fn write_bytes_kind(
        &mut self,
        source: &dyn HexSource,
        offset: u64,
        bytes: &[u8],
        kind: EditKind,
        now: f64,
    ) -> bool {
        if bytes.is_empty() || offset >= source.len() {
            return false;
        }
        // `source.len() - offset` — u64; на 32-битном таргете и источниках
        // > 4 ГиБ каст `as usize` беззвучно усекал бы длину. `try_from` с
        // fallback на `usize::MAX` — верно и на 64-битном, и на 32-битном.
        let remaining = usize::try_from(source.len() - offset).unwrap_or(usize::MAX);
        let n = bytes.len().min(remaining);
        // Текущее значение байта; для дырки оригинал неизвестен — считаем
        // 0x00, тогда откат снимет патч и байт снова станет `??`.
        let mut old = Vec::with_capacity(n);
        for i in 0..n {
            let off = offset.saturating_add(i as u64);
            match self.byte_at(source, off) {
                Some(cur) => old.push(cur),
                // Для дырки оригинал неизвестен — считаем 0x00: тогда undo
                // снова превратит байт в `??` через `patches.set(off, 0, new)`.
                None => old.push(0),
            }
        }
        let mut applied = false;
        for (i, &b) in bytes[..n].iter().enumerate() {
            let off = offset.saturating_add(i as u64);
            let orig = self.source_original(source, off).unwrap_or(old[i]);
            applied |= self.patches.set(off, orig, b);
        }
        if !applied {
            return false;
        }
        self.undo
            .push(Edit::block(offset, &old, &bytes[..n], kind), now);
        self.last_edit_time = now;
        true
    }

    /// Откатить байт к оригиналу источника.
    pub(crate) fn revert_byte(&mut self, source: &dyn HexSource, offset: u64, now: f64) -> bool {
        let Some(cur) = self.patches.get(offset) else {
            return false;
        };
        let Some(orig) = self.patches.revert(offset) else {
            return false;
        };
        self.undo
            .push(Edit::byte(offset, cur, orig, EditKind::Revert), now);
        let _ = source;
        self.last_edit_time = now;
        true
    }

    /// Оригинал байта в источнике (без патчей).
    fn source_original(&self, source: &dyn HexSource, offset: u64) -> Option<u8> {
        if let Some(o) = self.patches.original(offset) {
            return Some(o);
        }
        let mut buf = [0u8; 1];
        (source.read(offset, &mut buf) == 1).then_some(buf[0])
    }

    /// Отменить последнюю правку. Курсор — на её начало.
    #[must_use = "false означает, что правка не применилась"]
    pub fn undo(&mut self, source: &dyn HexSource) -> bool {
        let Some(e) = self.undo.undo() else {
            return false;
        };
        let (offset, old) = (e.offset, e.old.clone());
        for (i, &b) in old.iter().enumerate() {
            let off = offset.saturating_add(i as u64);
            let orig = self.source_original(source, off).unwrap_or(b);
            let _ = self.patches.set(off, orig, b);
        }
        self.cursor = offset;
        self.anchor = offset;
        self.sel = None;
        self.editing = None;
        true
    }

    /// Повторить отменённую правку.
    #[must_use = "false означает, что правка не применилась"]
    pub fn redo(&mut self, source: &dyn HexSource) -> bool {
        let Some(e) = self.undo.redo() else {
            return false;
        };
        let (offset, new) = (e.offset, e.new.clone());
        for (i, &b) in new.iter().enumerate() {
            let off = offset.saturating_add(i as u64);
            let orig = self.source_original(source, off).unwrap_or(b);
            let _ = self.patches.set(off, orig, b);
        }
        self.cursor = offset.saturating_add(new.len().saturating_sub(1) as u64);
        self.anchor = self.cursor;
        self.sel = None;
        self.editing = None;
        true
    }

    // ── История / закладки ────────────────────────────────────────────

    #[must_use]
    pub fn history(&self) -> &NavigationHistory {
        &self.history
    }

    pub fn bookmarks(&mut self) -> &mut Bookmarks {
        &mut self.bookmarks
    }

    #[must_use]
    pub fn bookmarks_ref(&self) -> &Bookmarks {
        &self.bookmarks
    }

    /// Текущая точка истории (курсор + сдвиг от верха окна).
    pub(crate) fn anchor_now(&self, base: u64, bpr: usize) -> Anchor {
        let first = (self.scroll_row.max(0.0)) as u64;
        let row = self.cursor / bpr.max(1) as u64;
        Anchor {
            address: base.wrapping_add(self.cursor),
            viewport_offset: row.saturating_sub(first) as usize,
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
        self.detected.invalidate();
        self.overview.invalidate();
        self.sel_occ_key = None;
        self.search.clear();
    }
}

/// Значение анимации в момент `now` (ease-out cubic).
pub(crate) fn current_anim_value(a: &ScrollAnim, now: f64) -> f64 {
    let t = ((now - a.t0) / f64::from(a.dur.max(1e-3))).clamp(0.0, 1.0);
    let e = 1.0 - (1.0 - t).powi(3);
    a.from + (a.to - a.from) * e
}
