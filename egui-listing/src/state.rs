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
use egui_mods_core::history::{Anchor, NavigationHistory};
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

/// Исходная идентичность штатно открытой сессии, без расширения public EditContext.
#[derive(Clone, Debug)]
pub(crate) struct EditOrigin {
    pub session: u64,
    pub kind: crate::types::LineKind,
    pub line_id: Option<crate::types::LineId>,
    pub had_comment: bool,
}

/// Что было под курсором мыши при правом клике.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ContextTarget {
    Token { line: usize, token: TokenRef },
    Line(usize),
    Empty,
}

/// Описание места правого клика для пунктов хоста во встроенном контекстном
/// меню (`listing_with_menu`) и для `ListingEvents::context_action`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextInfo {
    /// Что было под указателем.
    pub target: ContextTarget,
    /// Строка источника (`None` — клик по пустой области).
    pub line: Option<usize>,
    /// Адрес строки, если он есть.
    pub address: Option<u64>,
    /// Токен под указателем (если клик пришёлся на токен).
    pub token: Option<TokenRef>,
    /// Текст токена под указателем.
    pub text: Option<SmolStr>,
    /// Символ, который представляет токен.
    pub symbol: Option<SymbolId>,
    /// Ссылка токена.
    pub link: Option<crate::types::LinkTarget>,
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
    pub(crate) span_rows: Vec<crate::span_rects::GalleyRows>,
    pub addr_galleys: Vec<Option<Arc<Galley>>>,
    pub bytes_galleys: Vec<Option<Arc<Galley>>>,
    pub keys: Vec<GalleyKeys>,
    /// Содержимое хэшируется при сборке; стиль комбинируется отдельно.
    pub(crate) content_keys: Vec<GalleyKeys>,
    pub(crate) addr_chars: Vec<usize>,
    /// Ревизия данных строки для LineContext: не зависит от раскраски.
    pub(crate) line_revisions: Vec<u64>,
    next_line_revision: u64,
    source_row_revisions: Vec<Option<u64>>,
    source_line_ids: Vec<Option<crate::LineId>>,
    /// Слот содержит актуальную строку. Сбрасывается при смене версии
    /// источника/конфига и у слотов, въехавших в окно при прокрутке.
    filled: Vec<bool>,
    /// Сколько визуальных строк базовой высоты занимает слот (для
    /// `wrap_comments`: `LineKind::Comment` с переносом → ≥ 2). Для
    /// всех прочих строк — 1. При `wrap_comments = false` всегда 1.
    /// Заполняется в `rebuild` после `compose_code`.
    pub row_spans: Vec<u32>,
    /// Префиксные суммы «лишних» визуальных строк: `row_extra[k]` —
    /// `Σ (row_spans[j] - 1)` по слотам `j < k`, длина `len + 1`. Даёт
    /// Y строки за O(1) и строку под Y за O(log k) — без них
    /// `Geometry::row_y` был O(k), а отрисовка окна и стрелок — O(k²).
    pub(crate) row_extra: Vec<u32>,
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
    pub(crate) tag_content_keys: Vec<u64>,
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
    /// Публичные поля можно менять напрямую: этот публичный вызов заново
    /// вычисляет отпечатки всех слотов. Виджет использует внутренний путь
    /// с контролируемыми изменениями и вычислением только при сборке.
    pub fn rebuild(
        &mut self,
        src: &dyn ListingSource,
        range: Range<usize>,
        cfg: &ListingConfig,
        version: u64,
        code_width_chars: usize,
    ) {
        self.rebuild_trusted(src, range, cfg, version, code_width_chars);
        // Поля LineCache публичны: внешний пользователь мог изменить их
        // напрямую. Публичный путь обновляет отпечатки без доверия к filled.
        for k in 0..self.len() {
            self.refresh_content(k);
            self.bump_line_revision(k);
            self.tag_content_keys[k] = crate::widget::tag_content_key(self.tags[k].as_ref());
        }
        self.tag_keys.fill(0);
    }

    /// Внутренний кэш ListingState недоступен потребителю; его содержимое
    /// меняется только здесь. На этом пути idle не хэширует тексты заново.
    pub(crate) fn rebuild_trusted(
        &mut self,
        src: &dyn ListingSource,
        range: Range<usize>,
        cfg: &ListingConfig,
        version: u64,
        code_width_chars: usize,
    ) {
        let normalized_cfg = cfg.normalized();
        let cfg = &normalized_cfg;
        let n = range.len();
        // Переставить галлеи под новый диапазон: слот k нового кэша — это
        // строка `range.start + k`, в старом кэше она лежала на
        // `k + (range.start - old_first)`.
        // Большое расстояние означает непересекающиеся окна. Signed cast
        // допустим только после ограничения: unsigned индексы не переполняются.
        let distance = range.start.abs_diff(self.first).min(isize::MAX as usize) as isize;
        let shift = if range.start >= self.first {
            distance
        } else {
            -distance
        };
        realign(&mut self.galleys, shift, n);
        realign(&mut self.span_rows, shift, n);
        realign(&mut self.addr_galleys, shift, n);
        realign(&mut self.bytes_galleys, shift, n);
        realign(&mut self.keys, shift, n);
        realign(&mut self.content_keys, shift, n);
        realign(&mut self.addr_chars, shift, n);
        realign(&mut self.line_revisions, shift, n);
        realign(&mut self.source_row_revisions, shift, n);
        realign(&mut self.source_line_ids, shift, n);
        realign(&mut self.tags, shift, n);
        realign(&mut self.tag_keys, shift, n);
        realign(&mut self.tag_galleys, shift, n);
        realign(&mut self.tag_galley_keys, shift, n);
        realign(&mut self.tag_content_keys, shift, n);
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
        if self.version != Some(version) || self.cfg_key != cfg_key {
            self.version = Some(version);
            self.cfg_key = cfg_key;
            self.code_width_chars = code_width_chars;
            self.filled.fill(false);
        }
        if width_changed {
            self.code_width_chars = code_width_chars;
            // Ширина меняет только раскладку: исходные строки остаются актуальны.
            for k in 0..n {
                if self.filled[k] {
                    compose_code(&self.lines[k], cfg, &mut self.codes[k]);
                    self.row_spans[k] =
                        wrap_for_layout(&self.lines[k], cfg, code_width_chars, &mut self.codes[k]);
                    self.content_keys[k][0] =
                        crate::widget::code_content_key(&self.codes[k], &self.lines[k]);
                }
            }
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
            self.row_spans[k] = wrap_for_layout(line, cfg, code_width_chars, &mut self.codes[k]);
            match line.address {
                Some(a) => format_address(&line.segment, a, cfg.addr_format, &mut self.addrs[k]),
                None => self.addrs[k].clear(),
            }
            format_bytes(&line.bytes, cfg.bytes_max, &mut self.bytes[k]);
            self.filled[k] = true;
            let revision = if src.version() == version {
                src.row_revision(idx)
            } else {
                None
            };
            let identity = if src.version() == version && revision.is_some() {
                src.line_id(idx)
            } else {
                None
            };
            if src.version() == version {
                self.source_row_revisions[k] = revision;
                self.source_line_ids[k] = identity;
            } else {
                self.source_row_revisions[k] = None;
                self.source_line_ids[k] = None;
            }
            self.refresh_content(k);
            self.bump_line_revision(k);
        }

        self.row_extra.clear();
        self.row_extra.reserve(n + 1);
        let mut extra = 0u32;
        self.row_extra.push(0);
        for &s in &self.row_spans {
            extra = extra.saturating_add(s.saturating_sub(1));
            self.row_extra.push(extra);
        }
    }

    fn refresh_content(&mut self, k: usize) {
        self.content_keys[k] = [
            crate::widget::code_content_key(&self.codes[k], &self.lines[k]),
            crate::widget::text_content_key(&self.addrs[k]),
            crate::widget::text_content_key(&self.bytes[k]),
        ];
        self.addr_chars[k] = self.addrs[k].chars().count();
        // Ключи могли быть сброшены до сборки новой пустой строки.
        // Sentinel 0 не должен оставлять старую ненулевую галлею.
        if self.content_keys[k][0] == 0 {
            self.galleys[k] = None;
        }
        if self.content_keys[k][1] == 0 {
            self.addr_galleys[k] = None;
        }
        if self.content_keys[k][2] == 0 {
            self.bytes_galleys[k] = None;
        }
    }

    fn bump_line_revision(&mut self, k: usize) {
        self.next_line_revision = self.next_line_revision.wrapping_add(1).max(1);
        self.line_revisions[k] = self.next_line_revision;
    }

    /// Проверка идет по прежним индексам, до любой геометрии/probe новой
    /// версии. При дрейфе источника частичный результат проверки отбрасывается.
    pub(crate) fn advance_version(
        &mut self,
        src: &dyn ListingSource,
        cfg: &ListingConfig,
        version: u64,
        count: usize,
    ) {
        if self.version == Some(version) {
            return;
        }
        if self.version.is_none() || self.cfg_key != layout_key(cfg) {
            self.invalidate_lines();
            return;
        }
        for k in 0..self.len() {
            if !self.filled[k] {
                continue;
            }
            if src.version() != version {
                self.invalidate_lines();
                return;
            }
            let index = self.first + k;
            let unchanged = if index < count {
                let revision = src.row_revision(index);
                if src.version() != version {
                    self.invalidate_lines();
                    return;
                }
                let identity = src.line_id(index);
                self.source_row_revisions[k].is_some()
                    && revision == self.source_row_revisions[k]
                    && identity == self.source_line_ids[k]
            } else {
                false
            };
            if src.version() != version {
                self.invalidate_lines();
                return;
            }
            if !unchanged {
                self.filled[k] = false;
                self.keys[k] = [0; 3];
                self.galleys[k] = None;
                self.addr_galleys[k] = None;
                self.bytes_galleys[k] = None;
            }
        }
        if src.version() != version {
            self.invalidate_lines();
            return;
        }
        self.version = Some(version);
        self.tag_keys.fill(0);
    }

    /// Сколько «лишних» визуальных строк (сверх одной на строку) лежит
    /// между началом кэша и строкой `line`. Для `line` за концом кэша —
    /// все лишние строки кэша, для `line` выше кэша — `0`. O(1).
    #[must_use]
    pub(crate) fn extra_rows_before(&self, line: usize) -> u32 {
        let Some(k) = line.checked_sub(self.first) else {
            return 0;
        };
        let k = k.min(self.row_spans.len());
        self.row_extra.get(k).copied().unwrap_or(0)
    }

    /// Посчитаны ли `row_spans` под эту раскладку и ширину — иначе число
    /// визуальных строк надо брать не из кэша.
    #[must_use]
    pub(crate) fn spans_match(&self, cfg: &ListingConfig, code_width_chars: usize) -> bool {
        self.cfg_key == layout_key(cfg) && self.code_width_chars == code_width_chars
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

    /// Число заполненных валидных слотов, включая переиспользованные строки.
    /// Не является числом вызовов build_line в последнем rebuild/кадре.
    #[must_use]
    pub fn filled_count(&self) -> usize {
        self.filled.iter().filter(|f| **f).count()
    }

    pub(crate) fn content_matches(&self, version: u64, cfg: &ListingConfig) -> bool {
        self.version == Some(version) && self.cfg_key == layout_key(cfg)
    }

    /// Сбросить галлеи при изменении отображения.
    pub fn invalidate_galleys(&mut self) {
        self.keys.fill([0; 3]);
        self.tag_galley_keys.fill(0);
    }

    /// Забыть построенные строки — следующий `rebuild` спросит источник
    /// заново.
    pub fn invalidate_lines(&mut self) {
        self.filled.fill(false);
        self.version = None;
        self.tag_keys.fill(0);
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

    /// Слот кэша по индексу строки источника. Только **актуальные**
    /// слоты: после смены версии (`invalidate_lines`) и до следующего
    /// `rebuild` кэш хранит строки прежней версии — отдавать их как
    /// текущие нельзя (адрес строки, текст для копирования).
    #[must_use]
    pub fn slot(&self, line: usize) -> Option<usize> {
        line.checked_sub(self.first)
            .filter(|&k| k < self.lines.len() && self.filled.get(k).copied().unwrap_or(false))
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

/// Перенести комментарий собранной строки под ширину code-области, если
/// это строка [`crate::LineKind::Comment`] и `wrap_comments` включён.
/// Возвращает число визуальных строк (`1` — без переноса). Единая точка
/// для кэша окна и для строк вне его (предел прокрутки, курсор).
fn wrap_for_layout(
    line: &Line,
    cfg: &ListingConfig,
    code_width_chars: usize,
    code: &mut CodeText,
) -> u32 {
    if cfg.wrap_comments
        && matches!(line.kind, crate::types::LineKind::Comment)
        && code_width_chars >= 4
    {
        wrap_comment_in_place(code, code_width_chars)
    } else {
        1
    }
}

/// Отпечаток полей конфига, влияющих на текст строк: при их смене
/// построенные строки нужно собрать заново.
pub(crate) fn layout_key(cfg: &ListingConfig) -> u64 {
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
///
/// Раскладка обязана совпадать с [`realign`] слот в слот: маска `filled`
/// сдвигается им, и слот, помеченный актуальным, должен держать ту же
/// строку. Раньше при прокрутке вверх с ростом окна (у конца документа)
/// `realign` оставлял старые строки на `[len, len + d)`, а здесь их не
/// было — слот считался построенным, но был пуст (строка пропадала).
fn rotate_keep<T: Default>(v: &mut Vec<T>, shift: isize, n: usize) {
    let d = shift.unsigned_abs();
    if shift > 0 {
        if d < v.len() {
            v.rotate_left(d);
        }
    } else if shift < 0 && d < n {
        // Старые [0, keep) переезжают на [d, d + keep); в [0, d) —
        // выпавшие значения (их ёмкость переиспользуется) или пустые.
        let keep = v.len().min(n - d);
        if v.len() < keep + d {
            v.resize_with(keep + d, T::default);
        }
        v[..keep + d].rotate_right(d);
    }
    v.resize_with(n, T::default);
}

/// Сдвинуть слоты на `shift` (положительный — диапазон ушёл вниз) и
/// привести длину к `n`; выпавшие слоты получают `T::default()`.
///
/// Прыжок дальше длины кэша или окна (Ctrl+Home со строки 5M) ничего не
/// сохраняет — вектор просто очищается. Раньше при `shift < 0` сначала
/// вставлялось `|shift|` пустых слотов и лишь потом всё обрезалось до
/// `n`: сотни мегабайт на прыжок по каждому из десятка векторов кэша.
fn realign<T: Default>(v: &mut Vec<T>, shift: isize, n: usize) {
    let d = shift.unsigned_abs();
    if shift > 0 {
        if d >= v.len() {
            v.clear();
        } else {
            v.drain(..d);
        }
    } else if shift < 0 {
        if d >= v.len() || d >= n {
            v.clear();
        } else {
            // Слот k нового окна — старый k - d: переживают старые
            // [0, n - d), остальное выпадает ещё до вставки пустых.
            v.truncate(n - d);
            v.splice(0..0, std::iter::repeat_with(T::default).take(d));
        }
    }
    v.resize_with(n, T::default);
}

/// Якорь строки для переноса через смену версии: адрес (самой строки
/// или ближайшей к ней строки с адресом) и смещение от строки, которую
/// источник возвращает по этому адресу.
///
/// Смещение нужно, когда адрес делят несколько строк (заголовок функции
/// и её первая инструкция — `find_by_address` вернёт одну из них) или у
/// самой строки адреса нет (разделитель, пустая строка): без него курсор
/// на заголовке «сползал» на инструкцию, а прокрутка прыгала.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct LineAnchor {
    pub addr: u64,
    pub offset: isize,
}

impl LineAnchor {
    /// Строка якоря в текущей версии источника (клампится в `[0, n)`);
    /// `None` — адрес исчез.
    pub(crate) fn resolve(self, source: &dyn ListingSource, n: usize) -> Option<usize> {
        let base = source.find_by_address(self.addr)?;
        let last = n.checked_sub(1)?;
        let l = base.saturating_add_signed(self.offset);
        Some(l.min(last))
    }
}

/// Непрерывный отрезок выделения `[lo, hi]` и якоря его концов — снимок
/// для переноса выделения при смене версии.
#[derive(Copy, Clone, Debug)]
pub(crate) struct SelRun {
    pub lo: usize,
    pub hi: usize,
    pub lo_anchor: Option<LineAnchor>,
    pub hi_anchor: Option<LineAnchor>,
}

/// Якоря позиции, снятые в конце кадра (источник ещё в той версии, в
/// которой построены индексы) — для переноса при смене версии.
#[derive(Copy, Clone, Debug, Default)]
pub(crate) struct Anchors {
    /// Версия источника, в которой сняты якоря.
    pub version: Option<u64>,
    /// Курсор на момент снятия + якорь его строки.
    pub cursor: Option<(Cursor, LineAnchor)>,
    /// `(сессия редактора, строка, якорь)`.
    pub editor: Option<(u64, usize, LineAnchor)>,
    /// `(верхняя строка окна, якорь)`.
    pub top: Option<(usize, LineAnchor)>,
    /// `scroll_row` минус верхняя строка окна (дробная часть, при
    /// `snap_scroll` может быть отрицательной).
    pub top_delta: f64,
}

/// Кэш мелких галлей, которые раньше собирались заново каждый кадр:
/// подписи пилюль маркеров и глифы гаттера. Галлеи — с цветом
/// `PLACEHOLDER` (цвет задаётся при отрисовке), ключ — текст. Сбрасывается
/// при смене шрифта/темы/атласа (`key`).
#[derive(Default)]
pub(crate) struct AuxGalleys {
    pub key: u64,
    pub pills: Vec<(SmolStr, u32, Arc<Galley>)>,
    pub glyphs: Vec<(char, Arc<Galley>)>,
}

impl std::fmt::Debug for AuxGalleys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuxGalleys")
            .field("pills", &self.pills.len())
            .field("glyphs", &self.glyphs.len())
            .finish()
    }
}

/// Скретч sticky header: строка-заголовок вне видимого диапазона.
#[derive(Default)]
pub(crate) struct StickyScratch {
    /// None отличает новый скретч от настоящей версии источника 0.
    pub source_key: Option<(u64, usize)>,
    /// Сборка текста независима от темы, шрифта, DPI и атласа галлей.
    pub compose_key: Option<u64>,
    pub content_keys: GalleyKeys,
    pub addr_chars: usize,
    pub line: Line,
    pub code: CodeText,
    pub addr: String,
    pub bytes: String,
    pub galley: Option<Arc<Galley>>,
    pub span_rows: crate::span_rects::GalleyRows,
    pub addr_galley: Option<Arc<Galley>>,
    pub bytes_galley: Option<Arc<Galley>>,
    pub keys: GalleyKeys,
}

/// Только скалярный результат probe: чужая невидимая Line не удерживается.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SpanMemo {
    version: u64,
    index: usize,
    layout: u64,
    width: usize,
    span: u32,
}

impl std::fmt::Debug for StickyScratch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StickyScratch")
            .field("address", &self.line.address)
            .finish()
    }
}

/// Неизменные логические границы char-selection; отображаемые индексы
/// могут меняться при rewrap. Ошибка сохраняется до нового выделения.
#[derive(Debug)]
pub(crate) struct CharSelectionOrigin {
    pub presentation: Option<(usize, u64)>,
    pub range: Range<usize>,
    pub backward: bool,
    pub version: u64,
    pub count: usize,
    pub columns: (usize, usize),
    pub address: Option<u64>,
    pub kind: crate::LineKind,
    pub line_id: Option<crate::LineId>,
    pub failure: Option<crate::bulk::BulkFailure>,
}

/// Состояние листинга между кадрами.
#[derive(Debug)]
pub struct ListingState {
    /// Текущий прогресс либо последний явный исход массового действия.
    pub bulk_status: Option<crate::bulk::BulkStatus>,
    pub(crate) bulk_job: Option<crate::bulk::Job>,
    pub(crate) bulk_events: Vec<crate::bulk::BulkStatus>,
    pub(crate) bulk_frame_seen: Option<u64>,
    pub(crate) mark_popup_source: Option<(u64, usize, u64)>,
    pub cursor: Option<Cursor>,
    pub selection: MultiSelection,
    pub(crate) char_sel: Option<CharSelection>,
    pub(crate) char_selection_origin: Option<CharSelectionOrigin>,
    pub highlight: SymbolHighlight,
    pub history: NavigationHistory<Anchor>,
    pub bookmarks: Bookmarks,
    pub marks: Marks,
    /// Активный черновик. Хост читает его через [`Self::edit_context`],
    /// меняет только текст ([`Self::edit_buffer_mut`]), закрывает через
    /// [`Self::cancel_edit`] / [`Self::take_edit`]; открывает — [`Self::begin_edit`].
    pub(crate) editing: Option<EditContext>,
    pub(crate) edit_origin: Option<EditOrigin>,
    /// Прокрутка: целая часть — логическая строка; при wrap дробь — доля
    /// её visual-высоты, без wrap — доля одной строки. `f64`: у `f32` на
    /// десятках миллионов строк шаг значения — несколько строк, и малые
    /// шаги колеса и переходы терялись (строки 2^24+ не представимы).
    pub scroll_row: f64,
    /// Отпечаток атласа глифов прошлого кадра (сброс галлей при пересоздании).
    pub(crate) atlas_fp: u64,
    /// Горизонтальная прокрутка код-части, px (Shift+wheel).
    pub scroll_x: f32,
    /// Адрес-якорь верхней видимой строки (её собственный или ближайшей
    /// строки с адресом) — по нему восстанавливается прокрутка при
    /// `version` bump. Только для чтения: виджет обновляет его каждый кадр.
    pub top_address: Option<u64>,
    /// Пользовательский размер шрифта (Ctrl+wheel); `None` — из конфига.
    pub font_size: Option<f32>,
    pub(crate) font_zoom: egui_mods_core::text::FontZoom,
    pub hide_addr: bool,
    pub hide_bytes: bool,
    pub goto: Option<GotoPopup>,
    /// Панель xref-ов с её состоянием и токеном запроса; хост читает через
    /// [`ListingState::xrefs_popup`] / [`ListingState::xrefs_status`].
    xref_panel: Option<crate::xref_status::XrefPanel>,
    xref_scope: Arc<()>,
    xref_generation: u64,
    pub bookmark_popup: bool,
    pub(crate) mark_popup: Option<MarkPopup>,
    /// Палитра текущего кадра: picker и массовое применение используют
    /// одинаковые цвета. Уже сохраненные Mark не перекрашиваются.
    pub(crate) mark_palette: [egui::Color32; 6],
    /// Исходный цвет штатно открытого маркера. Выбор swatch
    /// снимает его; label-only edit сохраняет пользовательский цвет.
    pub(crate) mark_popup_original_color: Option<egui::Color32>,
    pub mark_list_popup: bool,
    pub copy_as_menu: bool,

    pub(crate) pending: Option<PendingGoto>,
    pub(crate) pending_push_history: bool,
    /// `reveal_line`: показать строку без смены курсора (исполняется в конце кадра).
    pub(crate) pending_reveal: Option<usize>,
    /// `select_addresses`: ждёт строк источника.
    pub(crate) pending_select: Option<crate::addr_select::PendingSelect>,
    /// `open_xrefs`: исполняется после построения кэша кадра.
    pub(crate) pending_open_xrefs: Option<u64>,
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
    pub(crate) xref_scratch: Vec<Xref>,
    /// Скретч для точечных `build_line` вне кэша (адрес строки по индексу,
    /// копирование невидимого выделения).
    pub(crate) probe_line: Line,
    pub(crate) probe_code: CodeText,
    pub(crate) probe_addr: String,
    pub(crate) probe_bytes: String,
    pub(crate) span_memo: Option<SpanMemo>,
    /// High-water mark ширины адреса в символах — колонка не «дышит».
    pub(crate) addr_chars_hwm: usize,
    /// Фактическая ширина адресных галлей; учитывает Unicode/fallback шрифт.
    pub(crate) addr_width_hwm: f32,
    /// Ключ метрик шрифта для пиксельного максимума.
    pub(crate) addr_metrics_seen: Option<u64>,
    /// Базовая чётность striping (см. `widget::update_stripe_base`).
    pub(crate) stripe_base: bool,
    /// Сколько строк добавилось сверху при прокрутке вверх — учесть в
    /// чётности после пересборки кэша.
    pub(crate) stripe_pending_up: usize,
    /// Чётность полосы на слот кэша — считается один раз за кадр.
    pub(crate) stripes: Vec<bool>,
    /// Отрезки выделения с якорями концов — снимок для переноса выделения
    /// при смене `version()` источника. Обновляется, когда меняется
    /// `selection.generation()`; стоит O(число отрезков) построений строк,
    /// а не O(размер выделения).
    pub(crate) sel_runs: Vec<SelRun>,
    pub(crate) sel_remap_ranges: Vec<(usize, usize)>,
    pub(crate) sel_snapshot_gen: Option<u64>,
    /// Якоря курсора/редактора/прокрутки на конец прошлого кадра.
    pub(crate) anchors: Anchors,
    /// Номер сессии инлайн-редактора: стабильный `Id` для `TextEdit`,
    /// который не меняется, когда строка редактора переезжает при смене
    /// версии (иначе фокус терялся, а редактор оставался открытым).
    pub(crate) edit_session: u64,
    /// Поколение «семантического» конфига (`knowledge`: язык, ABI,
    /// подробность): входит в ключи тегов и сбрасывает кэш подсказки.
    pub(crate) semantic_gen: u64,
    #[cfg(feature = "knowledge")]
    pub(crate) knowledge_seen: Option<Option<crate::knowledge::Knowledge>>,
    /// Метрики моно-шрифта `(ключ, ширина символа, text_dy)` — зонд
    /// раскладывается только при смене шрифта/DPI/атласа.
    pub(crate) metrics: Option<(u64, f32, f32)>,
    /// Галлеи пилюль маркеров и глифов гаттера.
    pub(crate) aux: AuxGalleys,
    /// Адреса уже нарисованных пилюль текущего viewport, с reuse capacity.
    pub(crate) pill_addresses: std::collections::HashSet<u64>,
    /// `(ключ, строка)`: минимальная верхняя строка, при которой хвост
    /// документа целиком помещается в окно с учётом перенесённых
    /// комментариев (`wrap_comments`) — предел прокрутки.
    pub(crate) tail_fit: Option<(u64, f64)>,
    /// Цель перехода и желаемое смещение её первой visual-строки от верха окна.
    /// Применяется после окончательного расчёта колонок/wrap.
    pub(crate) navigation_viewport: Option<(usize, f64)>,
    /// Формат адреса, под который посчитан `addr_chars_hwm`.
    pub(crate) addr_fmt_seen: Option<crate::types::AddrFormat>,
    /// Скретч lane-packing стрелок.
    pub(crate) lane_scratch: crate::xref::LaneScratch,
    /// Packing зависит только от упорядоченных интервалов и лимита дорожек.
    pub(crate) packed_intervals: Vec<(usize, usize)>,
    pub(crate) packed_lane_limit: Option<usize>,
    /// Ширина самой длинной код-части в кадре — предел `scroll_x`.
    pub(crate) max_code_w: f32,
    /// Наведение для подсказки: (строка, токен, время начала).
    /// Задержка подсказки токена: ключ — (строка, токен).
    pub(crate) hover_track: egui_hint::HoverDelay<(usize, TokenRef)>,
    /// Задержка подсказки аннотации: ключ — (строка, тег ли).
    pub(crate) annotation_hover_track: egui_hint::HoverDelay<(usize, bool)>,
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
            bulk_status: None,
            bulk_job: None,
            bulk_events: Vec::new(),
            bulk_frame_seen: None,
            mark_popup_source: None,
            cursor: None,
            selection: MultiSelection::new(),
            char_sel: None,
            char_selection_origin: None,
            highlight: SymbolHighlight::default(),
            history: NavigationHistory::default(),
            bookmarks: Bookmarks::new(),
            marks: Marks::new(),
            editing: None,
            edit_origin: None,
            scroll_row: 0.0,
            atlas_fp: 0,
            scroll_x: 0.0,
            top_address: None,
            font_size: None,
            font_zoom: Default::default(),
            hide_addr: false,
            hide_bytes: false,
            goto: None,
            xref_panel: None,
            xref_scope: Arc::new(()),
            xref_generation: 0,
            bookmark_popup: false,
            mark_popup: None,
            mark_palette: crate::types::MARK_PALETTE.map(|(_, color)| color),
            mark_popup_original_color: None,
            mark_list_popup: false,
            copy_as_menu: false,
            pending: None,
            pending_push_history: false,
            pending_reveal: None,
            pending_select: None,
            pending_open_xrefs: None,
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
            xref_scratch: Vec::new(),
            probe_line: Line::default(),
            probe_code: CodeText::default(),
            probe_addr: String::new(),
            probe_bytes: String::new(),
            span_memo: None,
            addr_chars_hwm: 0,
            addr_width_hwm: 0.0,
            addr_metrics_seen: None,
            stripe_base: false,
            stripe_pending_up: 0,
            stripes: Vec::new(),
            sel_runs: Vec::new(),
            sel_remap_ranges: Vec::new(),
            sel_snapshot_gen: None,
            anchors: Anchors::default(),
            edit_session: 0,
            semantic_gen: 0,
            #[cfg(feature = "knowledge")]
            knowledge_seen: None,
            metrics: None,
            aux: AuxGalleys::default(),
            pill_addresses: Default::default(),
            tail_fit: None,
            navigation_viewport: None,
            addr_fmt_seen: None,
            lane_scratch: crate::xref::LaneScratch::default(),
            packed_intervals: Vec::new(),
            packed_lane_limit: None,
            max_code_w: 0.0,
            hover_track: egui_hint::HoverDelay::new(),
            annotation_hover_track: egui_hint::HoverDelay::new(),
            hint_for: None,
            hint_buf: Hint::default(),
        }
    }

    /// Подготовить состояние к другому документу, даже если его `version()`
    /// совпадает с версией прежнего. Вызывайте до первого кадра нового
    /// документа; пересоздание адаптера того же документа сброса не требует.
    ///
    /// Сохраняются только пользовательский размер шрифта и скрытие колонок
    /// адреса/байтов. Курсор, выделение, прокрутка, подсветка, история,
    /// закладки, маркеры, панели, отложенные переходы, якоря и все кэши
    /// очищаются. Емкость истории следующий кадр возьмет из конфига.
    ///
    /// Открытый черновик возвращается приложению для сохранения или явной
    /// отмены; метод не коммитит его в новый документ. Сессия редактора
    /// меняется, чтобы новый TextEdit не получил курсор/undo старого.
    /// Метод не управляет глобальным фокусом или памятью окон egui.
    #[must_use]
    pub fn reset_document(&mut self) -> Option<EditContext> {
        self.cancel_bulk();
        let bulk_events = std::mem::take(&mut self.bulk_events);
        let draft = self.editing.take();
        let mut fresh = Self::new();
        fresh.font_size = self.font_size;
        fresh.hide_addr = self.hide_addr;
        fresh.hide_bytes = self.hide_bytes;
        fresh.edit_session = self.edit_session.wrapping_add(1);
        fresh.bulk_events = bulk_events;
        *self = fresh;
        draft
    }

    /// Отменить массовое действие. Измененные маркеры не откатываются;
    /// исход Partial и число примененных адресов сообщаются явно.
    /// Копирование при отмене не меняет буфер обмена. Событие будет отдано
    /// следующим вызовом listing, в том числе после reset_document.
    pub fn cancel_bulk(&mut self) {
        crate::bulk::cancel(self, crate::bulk::BulkFailure::Cancelled);
    }

    /// Задать новое символьное выделение в свежей видимой строке. Следующий
    /// кадр связывает отображаемые индексы с логическим текстом без его копии.
    /// Неизвестное выделение вне кэша при Copy явно отказывает. Метод всегда
    /// сообщает новое намерение, даже при тех же значениях после изменения
    /// источника.
    pub fn set_char_selection(&mut self, selection: Option<CharSelection>) {
        self.char_selection_origin = None;
        self.char_sel = selection;
    }

    /// Открытый popup маркера (`M`): адреса, цвет, подпись (только чтение).
    #[must_use]
    pub fn mark_popup(&self) -> Option<&MarkPopup> {
        self.mark_popup.as_ref()
    }

    /// Открыть popup маркера для собранного хостом набора адресов. Цвет
    /// `color_idx` зажимается по палитре при отрисовке; сохранённый цвет
    /// существующего маркера не подставляется (палитра текущей темы).
    pub fn open_mark_popup_for(
        &mut self,
        addresses: Vec<u64>,
        label: impl Into<String>,
        color_idx: usize,
    ) {
        self.mark_popup = Some(MarkPopup {
            addresses,
            color_idx,
            label: label.into(),
            focus_pending: true,
        });
        self.mark_popup_source = None;
        self.mark_popup_original_color = None;
    }

    /// Заменить подпись в открытом popup маркера (нет popup — ничего).
    pub fn set_mark_popup_label(&mut self, label: impl Into<String>) {
        if let Some(popup) = self.mark_popup.as_mut() {
            popup.label = label.into();
        }
    }

    /// Явный выбор цвета палитры в открытом popup, как клик по swatch:
    /// индекс зажимается по палитре при отрисовке, сохранённый цвет
    /// существующего маркера больше не удерживается.
    pub fn select_mark_popup_color(&mut self, idx: usize) {
        if let Some(popup) = self.mark_popup.as_mut() {
            popup.color_idx = idx;
            self.mark_popup_original_color = None;
        }
    }

    /// Текущее символьное выделение (внутри одной строки).
    #[must_use]
    pub fn char_selection(&self) -> Option<CharSelection> {
        self.char_sel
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

    /// Показать строку `line` на следующем кадре, **только если она вне
    /// окна**: курсор, выделение и история не меняются, события
    /// `navigated`/`cursor_moved` не поднимаются (в отличие от
    /// [`Self::scroll_to_line`]). Рядом с окном — минимальная прокрутка, далеко
    /// — строка в верхней трети. Индекс за концом источника игнорируется.
    pub fn reveal_line(&mut self, line: usize) {
        self.pending_reveal = Some(line);
    }

    /// Открыть панель xref-ов для `addr` на следующем кадре — как клавиша `X`
    /// на этой строке, но без переключения: уже открытая панель пересоздаётся.
    /// Заголовок берётся по строке адреса (даже если её нет в окне кэша),
    /// секции — из `xrefs_to`/`xrefs_from` (`Ready`) либо управляемым
    /// запросом (`Pending`, событие `xrefs_requested`); открытие — `xrefs_shown`. Для своего заголовка и
    /// собственной сборки панели есть [`Self::begin_xrefs_request`].
    pub fn open_xrefs(&mut self, addr: u64) {
        self.pending_open_xrefs = Some(addr);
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
        self.close_xrefs();
        self.bookmark_popup = false;
        self.mark_popup = None;
        self.mark_popup_source = None;
        self.mark_popup_original_color = None;
        self.mark_list_popup = false;
        self.copy_as_menu = false;
        self.editing = None;
        self.edit_origin = None;
    }

    /// Открыть Loading-панель и выдать токен, принадлежащий только этому
    /// состоянию/документу. source_version берется из актуального источника.
    /// Прежний запрос отменяется только после успешной проверки счетчика.
    pub fn begin_xrefs_request(
        &mut self,
        address: u64,
        title: String,
        source_version: u64,
    ) -> Result<crate::XrefRequestToken, crate::XrefRequestError> {
        let generation = self
            .xref_generation
            .checked_add(1)
            .ok_or(crate::XrefRequestError::GenerationExhausted)?;
        self.close_xrefs();
        self.xref_generation = generation;
        let token = crate::XrefRequestToken::new(
            self.xref_scope.clone(),
            address,
            source_version,
            generation,
        );
        let mut to = std::mem::take(&mut self.xref_scratch);
        to.clear();
        self.xref_panel = Some(crate::xref_status::XrefPanel {
            popup: XrefPopup {
                addr: address,
                title,
                to,
                from: Vec::new(),
            },
            source_version,
            status: crate::XrefStatus::Loading,
            request: Some(token.clone()),
        });
        Ok(token)
    }

    /// Повторить запрос открытой панели с новым поколением и текущей версией.
    /// Название и обе секции сохраняются в Loading, чтобы обновление не
    /// сбрасывало прокрутку. Ответ Ready заменяет секции, Error сохраняет их.
    pub fn refresh_xrefs_request(
        &mut self,
        source_version: u64,
    ) -> Result<crate::XrefRequestToken, crate::XrefRequestError> {
        let address = self
            .xref_panel
            .as_ref()
            .ok_or(crate::XrefRequestError::NoPopup)?
            .popup
            .addr;
        let generation = self
            .xref_generation
            .checked_add(1)
            .ok_or(crate::XrefRequestError::GenerationExhausted)?;
        self.xref_generation = generation;
        let token = crate::XrefRequestToken::new(
            self.xref_scope.clone(),
            address,
            source_version,
            generation,
        );
        let panel = self.xref_panel.as_mut().expect("проверено выше");
        panel.source_version = source_version;
        panel.status = crate::XrefStatus::Loading;
        panel.request = Some(token.clone());
        Ok(token)
    }

    /// Открытая панель xref-ов (только чтение): адрес, заголовок, секции.
    /// Открывается клавишей `X`, [`Self::open_xrefs`],
    /// [`Self::begin_xrefs_request`] или [`Self::set_xrefs_ready`].
    #[must_use]
    pub fn xrefs_popup(&self) -> Option<&XrefPopup> {
        self.xref_panel.as_ref().map(|p| &p.popup)
    }

    /// Текущий токен активного Loading-запроса.
    #[must_use]
    pub fn xrefs_request(&self) -> Option<&crate::XrefRequestToken> {
        let panel = self.xref_panel.as_ref()?;
        (panel.status == crate::XrefStatus::Loading)
            .then_some(panel.request.as_ref())
            .flatten()
    }

    /// Состояние панели xref-ов: `None`, пока она закрыта.
    #[must_use]
    pub fn xrefs_status(&self) -> Option<&crate::XrefStatus> {
        self.xref_panel.as_ref().map(|p| &p.status)
    }

    /// Применить обе секции либо ошибку только к текущему запросу. Версия
    /// должна быть прочитана из источника непосредственно перед вызовом.
    /// При отказе чужой/старый ответ не меняет панель; смена актуальной версии
    /// делает текущую панель Stale. Повторный ответ после завершения отклоняется.
    pub fn apply_xrefs_reply(
        &mut self,
        token: &crate::XrefRequestToken,
        current_source_version: u64,
        reply: Result<crate::XrefReply, String>,
    ) -> Result<(), crate::XrefReplyError> {
        use crate::XrefReplyError;
        if !token.belongs_to(&self.xref_scope) {
            return Err(XrefReplyError::ScopeMismatch);
        }
        let panel = self
            .xref_panel
            .as_ref()
            .ok_or(XrefReplyError::NoActiveRequest)?;
        if token.address() != panel.popup.addr {
            return Err(XrefReplyError::AddressMismatch);
        }
        let active = panel
            .request
            .as_ref()
            .ok_or(XrefReplyError::NoActiveRequest)?;
        if panel.status != crate::XrefStatus::Loading {
            return Err(XrefReplyError::NoActiveRequest);
        }
        if token.generation() != active.generation() {
            return Err(XrefReplyError::GenerationMismatch);
        }
        if token.source_version() != panel.source_version
            || token.source_version() != active.source_version()
        {
            return Err(XrefReplyError::SourceChanged);
        }
        if current_source_version != token.source_version() {
            self.invalidate_xrefs(current_source_version);
            return Err(XrefReplyError::SourceChanged);
        }
        // Все проверки завершены: движем готовые векторы без промежуточных копий.
        let panel = self.xref_panel.as_mut().expect("проверено выше");
        panel.request = None;
        panel.status = match reply {
            Ok(reply) => {
                panel.popup.to = reply.to;
                panel.popup.from = reply.from;
                crate::XrefStatus::Ready
            }
            Err(error) => crate::XrefStatus::Error(error),
        };
        Ok(())
    }

    /// Открыть подтвержденные синхронные данные. Пустые секции также Ready.
    /// Прежний асинхронный токен немедленно перестает быть активным.
    pub fn set_xrefs_ready(&mut self, popup: XrefPopup, source_version: u64) {
        self.close_xrefs();
        self.xref_panel = Some(crate::xref_status::XrefPanel {
            popup,
            source_version,
            status: crate::XrefStatus::Ready,
            request: None,
        });
    }

    /// Смена версии сохраняет видимые результаты как Stale и снимает токен.
    pub fn invalidate_xrefs(&mut self, current_source_version: u64) {
        if let Some(panel) = self.xref_panel.as_mut()
            && panel.source_version != current_source_version
        {
            panel.status = crate::XrefStatus::Stale;
            panel.request = None;
        }
    }

    /// Версия источника изменилась — открытая панель становится Stale.
    pub(crate) fn validate_xrefs_source(&mut self, source: &dyn ListingSource) {
        if self.xref_panel.is_some() {
            self.invalidate_xrefs(source.version());
        }
    }

    /// Закрыть панель xref-ов, снять токен, сохранить scratch.
    pub fn close_xrefs(&mut self) {
        if let Some(panel) = self.xref_panel.take() {
            self.xref_scratch = panel.popup.to;
        }
    }

    /// Программно открыть редактор для актуальной строки в видимом кэше.
    /// Проверяет конфиг и разрешения источника/токена; невидимую строку не строит.
    /// Возвращает `true`, если открыта новая сессия. Уже открытый черновик
    /// сохраняется, повторный вызов возвращает `false`.
    pub fn begin_edit(
        &mut self,
        source: &dyn ListingSource,
        cfg: &ListingConfig,
        line: usize,
        role: EditableRole,
        token: Option<TokenRef>,
    ) -> bool {
        if self.editing.is_some() || self.seen_version != Some(source.version()) {
            return false;
        }
        let session = self.edit_session;
        crate::edit::begin_edit(source, cfg, self, line, role, token);
        self.edit_session != session
    }

    /// Открытая сессия редактирования (только чтение): цель, исходный текст
    /// и текущий черновик. Открывается через [`ListingState::begin_edit`]
    /// или хоткей при `ListingConfig::editable`.
    #[must_use]
    pub fn edit_context(&self) -> Option<&EditContext> {
        self.editing.as_ref()
    }

    /// Текст черновика открытой сессии — единственное, что хост может
    /// менять в редакторе (например, подставить восстановленный черновик).
    /// Цель и исходный текст сессии недоступны для записи.
    pub fn edit_buffer_mut(&mut self) -> Option<&mut String> {
        self.editing.as_mut().map(|e| &mut e.buffer)
    }

    /// Закрыть сессию без применения и забыть её исходную идентичность.
    /// Возвращает закрытый контекст (черновик) или `None`, если редактор
    /// не был открыт. События `comment_edited`/`symbol_renamed` не генерируются.
    pub fn take_edit(&mut self) -> Option<EditContext> {
        self.edit_origin = None;
        self.editing.take()
    }

    /// Отменить открытую сессию без события (как `Esc`).
    pub fn cancel_edit(&mut self) {
        crate::edit::cancel_edit(self);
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
        self.xref_panel.is_some() || self.bookmark_popup || self.mark_list_popup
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

    /// Число визуальных строк строки `line` при текущей раскладке: из
    /// кэша, если он посчитан под эту ширину, иначе — построением строки
    /// в probe-скретч. Без `wrap_comments` — всегда `1` без обращений к
    /// источнику.
    pub(crate) fn line_span(
        &mut self,
        source: &dyn ListingSource,
        cfg: &ListingConfig,
        code_width_chars: usize,
        line: usize,
    ) -> u32 {
        if !cfg.wrap_comments {
            return 1;
        }
        let version = source.version();
        let layout = layout_key(cfg);
        if self.cache.version == Some(version)
            && self.cache.spans_match(cfg, code_width_chars)
            && let Some(k) = self.cache.slot(line)
        {
            return self.cache.row_span(k);
        }
        if let Some(memo) = self.span_memo
            && (memo.version, memo.index, memo.layout, memo.width)
                == (version, line, layout, code_width_chars)
        {
            return memo.span;
        }
        let span = if self.cache.version == Some(version)
            && self.cache.cfg_key == layout
            && let Some((cached_line, _, _, _)) = self.cache.get(line)
        {
            compose_code(cached_line, cfg, &mut self.probe_code);
            wrap_for_layout(cached_line, cfg, code_width_chars, &mut self.probe_code)
        } else {
            {
                let mut builder = crate::builder::LineBuilder::new(&mut self.probe_line);
                source.build_line(line, &mut builder);
            }
            if matches!(self.probe_line.kind, crate::types::LineKind::Comment) {
                compose_code(&self.probe_line, cfg, &mut self.probe_code);
                wrap_for_layout(
                    &self.probe_line,
                    cfg,
                    code_width_chars,
                    &mut self.probe_code,
                )
            } else {
                1
            }
        };
        if source.version() == version {
            self.span_memo = Some(SpanMemo {
                version,
                index: line,
                layout,
                width: code_width_chars,
                span,
            });
        } else {
            self.span_memo = None;
        }
        span
    }

    /// Локальный шаг по visual-строкам. Один запрос ограничен 256 строками,
    /// чтобы огромная дельта ввода не запускала обход всего документа.
    /// В wrap-режиме дробь координаты означает долю высоты верхней строки.
    pub(crate) fn scroll_by_visual(
        &mut self,
        source: &dyn ListingSource,
        cfg: &ListingConfig,
        width: usize,
        n: usize,
        delta: f64,
        limit: f64,
    ) {
        let position = egui_mods_core::sanitize::finite_or(self.scroll_row, 0.0).clamp(0.0, limit);
        let delta = egui_mods_core::sanitize::finite_or(delta, 0.0).clamp(-256.0, 256.0);
        if n == 0 {
            self.scroll_row = 0.0;
            return;
        }
        if !cfg.wrap_comments {
            self.scroll_row = (position + delta).clamp(0.0, limit);
            return;
        }
        let mut line = (position.floor() as usize).min(n - 1);
        let mut span = f64::from(self.line_span(source, cfg, width, line));
        let mut offset = (position - line as f64) * span;
        let mut left = delta.abs();
        if delta >= 0.0 {
            while left > 0.0 {
                let step = (span - offset).max(0.0);
                if left < step || line == n - 1 {
                    offset = (offset + left).min(span);
                    break;
                }
                left -= step;
                line += 1;
                span = f64::from(self.line_span(source, cfg, width, line));
                offset = 0.0;
            }
        } else {
            while left > 0.0 {
                if left <= offset || line == 0 {
                    offset = (offset - left).max(0.0);
                    break;
                }
                left -= offset;
                line -= 1;
                span = f64::from(self.line_span(source, cfg, width, line));
                offset = span;
            }
        }
        self.scroll_row = (line as f64 + offset / span).clamp(0.0, limit);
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
    fn address_anchor_preserves_unsigned_base_and_clamps_signed_offset() {
        struct Source;
        impl ListingSource for Source {
            fn line_count(&self) -> usize {
                usize::MAX
            }
            fn version(&self) -> u64 {
                1
            }
            fn find_by_address(&self, address: u64) -> Option<usize> {
                usize::try_from(address).ok()
            }
            fn build_line(&self, _: usize, _: &mut crate::LineBuilder<'_>) {}
        }
        for base in [
            0,
            4,
            isize::MAX as usize,
            isize::MAX as usize + 2,
            usize::MAX - 2,
        ] {
            for offset in [isize::MIN, -3, 0, 3, isize::MAX] {
                let expected =
                    ((base as i128) + (offset as i128)).clamp(0, (usize::MAX - 1) as i128) as usize;
                let anchor = LineAnchor {
                    addr: base as u64,
                    offset,
                };
                assert_eq!(
                    anchor.resolve(&Source, usize::MAX),
                    Some(expected),
                    "base={base}, offset={offset}"
                );
                assert_eq!(anchor.resolve(&Source, 0), None);
            }
        }
    }

    #[test]
    fn xref_generation_exhaustion_never_wraps_or_replaces_active_popup() {
        let mut state = ListingState::new();
        state.xref_generation = u64::MAX - 1;
        let token = state.begin_xrefs_request(7, "last".into(), 0).unwrap();
        assert_eq!(token.generation(), u64::MAX);
        assert_eq!(
            state.begin_xrefs_request(8, "other".into(), 0),
            Err(crate::XrefRequestError::GenerationExhausted)
        );
        assert_eq!(
            state.refresh_xrefs_request(1),
            Err(crate::XrefRequestError::GenerationExhausted)
        );
        assert_eq!(state.xrefs_request(), Some(&token));
        assert_eq!(state.xrefs_popup().unwrap().title, "last");
        state
            .apply_xrefs_reply(&token, 0, Ok(crate::XrefReply::default()))
            .unwrap();
        assert!(state.reset_document().is_none());
        let reset = state.begin_xrefs_request(7, "new".into(), 0).unwrap();
        assert_eq!(reset.generation(), 1);
        assert_ne!(reset, token);
    }

    struct RevisionFixture {
        version: std::cell::Cell<u64>,
        builds: std::cell::Cell<usize>,
        drift: std::cell::Cell<bool>,
        revisions: Vec<Option<u64>>,
        ids: Vec<Option<crate::LineId>>,
        lines: Vec<Line>,
    }
    impl RevisionFixture {
        fn new(count: usize, revisions: bool) -> Self {
            Self {
                version: std::cell::Cell::new(0),
                builds: std::cell::Cell::new(0),
                drift: std::cell::Cell::new(false),
                revisions: vec![revisions.then_some(1); count],
                ids: (0..count)
                    .map(|index| Some(crate::LineId(index as u64 + 1000)))
                    .collect(),
                lines: (0..count)
                    .map(|index| {
                        let mut line = Line::default();
                        crate::LineBuilder::new(&mut line)
                            .address(index as u64)
                            .mnemonic("ret");
                        line
                    })
                    .collect(),
            }
        }
    }
    impl ListingSource for RevisionFixture {
        fn version(&self) -> u64 {
            self.version.get()
        }
        fn line_count(&self) -> usize {
            self.lines.len()
        }
        fn find_by_address(&self, address: u64) -> Option<usize> {
            self.lines
                .iter()
                .position(|line| line.address == Some(address))
        }
        fn row_revision(&self, index: usize) -> Option<u64> {
            if self.drift.replace(false) {
                self.version.set(self.version.get() + 1);
            }
            self.revisions[index]
        }
        fn line_id(&self, index: usize) -> Option<crate::LineId> {
            self.ids[index]
        }
        fn build_line(&self, index: usize, out: &mut crate::LineBuilder<'_>) {
            self.builds.set(self.builds.get() + 1);
            *out.line_mut() = self.lines[index].clone();
        }
    }

    #[test]
    fn row_revision_reuses_49_rows_across_skipped_versions_and_falls_back_without_opt_in() {
        let cfg = ListingConfig::default();
        for opt_in in [true, false] {
            let mut source = RevisionFixture::new(50, opt_in);
            let mut cache = LineCache::default();
            cache.rebuild_trusted(&source, 0..50, &cfg, 0, 80);
            let old_internal_revision = cache.line_revisions[12];
            source.lines[12].mnemonic.as_mut().unwrap().color = Some(egui::Color32::RED);
            if opt_in {
                source.revisions[12] = Some(2);
            }
            source.version.set(7);
            cache.advance_version(&source, &cfg, 7, 50);
            assert_eq!(cache.filled_count(), if opt_in { 49 } else { 0 });
            cache.rebuild_trusted(&source, 0..50, &cfg, 7, 80);
            assert_eq!(source.builds.get(), if opt_in { 51 } else { 100 });
            assert_ne!(
                cache.line_revisions[12], old_internal_revision,
                "метаданные меняют LineContext при прежнем тексте"
            );
            let mut oracle = LineCache::default();
            oracle.rebuild_trusted(&source, 0..50, &cfg, 7, 80);
            assert_eq!(cache.lines, oracle.lines);
            assert_eq!(cache.codes, oracle.codes);
            assert_eq!(cache.content_keys, oracle.content_keys);
        }
    }

    #[test]
    fn row_revision_identity_none_config_and_source_drift_are_conservative() {
        let cfg = ListingConfig::default();
        let mut source = RevisionFixture::new(5, true);
        let mut cache = LineCache::default();
        cache.rebuild_trusted(&source, 0..5, &cfg, 0, 80);
        source.version.set(1);
        source.ids[2] = Some(crate::LineId(9999));
        cache.advance_version(&source, &cfg, 1, 5);
        assert!(
            cache.slot(2).is_none(),
            "равная ревизия не скрывает замену LineId"
        );
        assert!(cache.slot(1).is_some());
        cache.rebuild_trusted(&source, 0..5, &cfg, 1, 80);
        source.version.set(2);
        source.revisions[3] = None;
        cache.advance_version(&source, &cfg, 2, 5);
        assert!(cache.slot(3).is_none());
        cache.rebuild_trusted(&source, 0..5, &cfg, 2, 80);
        source.version.set(3);
        source.drift.set(true);
        cache.advance_version(&source, &cfg, 3, 5);
        assert_eq!(
            cache.filled_count(),
            0,
            "дрейф отбрасывает всю частичную проверку"
        );
        cache.rebuild_trusted(&source, 0..5, &cfg, source.version(), 80);
        source.version.set(5);
        let changed_cfg = ListingConfig {
            comment_column: cfg.comment_column + 1,
            ..cfg.clone()
        };
        cache.advance_version(&source, &changed_cfg, 5, 5);
        assert_eq!(cache.filled_count(), 0, "конфиг сохраняет полный fallback");
    }

    #[test]
    fn insertion_and_deletion_validate_same_indices_not_shifted_revisions() {
        let cfg = ListingConfig::default();
        let mut source = RevisionFixture::new(5, true);
        let mut cache = LineCache::default();
        cache.rebuild_trusted(&source, 0..5, &cfg, 0, 80);
        source.lines.insert(2, Line::default());
        source.revisions.insert(2, Some(1));
        source.ids.insert(2, Some(crate::LineId(999)));
        source.version.set(1);
        cache.advance_version(&source, &cfg, 1, 6);
        assert_eq!(cache.filled_count(), 2);
        cache.rebuild_trusted(&source, 0..6, &cfg, 1, 80);
        assert_eq!(cache.lines, source.lines);
        source.lines.remove(2);
        source.revisions.remove(2);
        source.ids.remove(2);
        source.version.set(2);
        cache.advance_version(&source, &cfg, 2, 5);
        assert_eq!(cache.filled_count(), 2);
        cache.rebuild_trusted(&source, 0..5, &cfg, 2, 80);
        assert_eq!(cache.lines, source.lines);
    }

    #[test]
    fn revision_certificate_rejects_identity_presence_changes_and_count_shrink() {
        let cfg = ListingConfig::default();
        let mut source = RevisionFixture::new(5, true);
        assert_eq!(ListingSource::row_revision(&&source, 0), Some(1));
        let mut cache = LineCache::default();
        cache.rebuild_trusted(&source, 0..5, &cfg, 0, 80);
        source.ids[2] = None;
        source.version.set(1);
        cache.advance_version(&source, &cfg, 1, 5);
        assert!(cache.slot(2).is_none());
        assert!(cache.slot(1).is_some());
        cache.rebuild_trusted(&source, 0..5, &cfg, 1, 80);
        source.ids[2] = Some(crate::LineId(2));
        source.version.set(2);
        cache.advance_version(&source, &cfg, 2, 5);
        assert!(cache.slot(2).is_none());
        cache.rebuild_trusted(&source, 0..5, &cfg, 2, 80);
        source.lines.truncate(3);
        source.revisions.truncate(3);
        source.ids.truncate(3);
        source.version.set(3);
        cache.advance_version(&source, &cfg, 3, 3);
        assert!(cache.slot(3).is_none());
        assert!(cache.slot(4).is_none());
        cache.rebuild_trusted(&source, 0..3, &cfg, 3, 80);
        assert_eq!(cache.lines, source.lines);
    }

    #[test]
    fn scalar_span_memo_keys_layout_width_index_and_version_without_retaining_rows() {
        let mut source = RevisionFixture::new(5, false);
        crate::LineBuilder::new(&mut source.lines[3])
            .kind(crate::LineKind::Comment)
            .comment("alpha beta gamma delta epsilon zeta eta theta");
        source.lines[4] = source.lines[3].clone();
        let cfg = ListingConfig {
            wrap_comments: true,
            ..Default::default()
        };
        let mut state = ListingState::new();
        let initial = state.line_span(&source, &cfg, 12, 3);
        assert!(initial > 1);
        assert_eq!(state.line_span(&source, &cfg, 12, 3), initial);
        assert_eq!(source.builds.get(), 1);
        state.line_span(&source, &cfg, 20, 3);
        assert_eq!(source.builds.get(), 2);
        state.line_span(&source, &cfg, 20, 4);
        assert_eq!(source.builds.get(), 3);
        let changed_cfg = ListingConfig {
            comment_column: cfg.comment_column + 1,
            ..cfg.clone()
        };
        state.line_span(&source, &changed_cfg, 20, 4);
        assert_eq!(source.builds.get(), 4);
        source.version.set(1);
        state.line_span(&source, &changed_cfg, 20, 4);
        assert_eq!(source.builds.get(), 5);
        assert!(state.cache.is_empty(), "memo не расширяет видимый кэш");
        assert!(state.reset_document().is_none());
        assert!(state.span_memo.is_none());
    }

    #[test]
    fn cached_content_survives_idle_and_slot_moves_and_matches_fresh_wrap() {
        struct Source(std::cell::Cell<usize>);
        impl ListingSource for Source {
            fn version(&self) -> u64 {
                0
            }
            fn line_count(&self) -> usize {
                10
            }
            fn find_by_address(&self, _: u64) -> Option<usize> {
                None
            }
            fn build_line(&self, index: usize, out: &mut crate::LineBuilder<'_>) {
                self.0.set(self.0.get() + 1);
                out.address(index as u64)
                    .kind(crate::LineKind::Comment)
                    .comment(&format!("{index}: alpha beta gamma delta epsilon zeta"));
            }
        }
        let source = Source(std::cell::Cell::new(0));
        let cfg = ListingConfig {
            wrap_comments: true,
            ..Default::default()
        };
        let mut cache = LineCache::default();
        cache.rebuild_trusted(&source, 0..4, &cfg, 0, 80);
        let original = cache.content_keys.clone();
        let revisions = cache.line_revisions.clone();
        crate::widget::take_content_hash_calls();
        cache.rebuild_trusted(&source, 0..4, &cfg, 0, 80);
        assert_eq!(
            crate::widget::take_content_hash_calls(),
            0,
            "idle не хэширует содержимое"
        );
        assert_eq!(source.0.get(), 4);
        cache.rebuild_trusted(&source, 1..5, &cfg, 0, 80);
        assert_eq!(&cache.content_keys[..3], &original[1..]);
        assert_eq!(&cache.line_revisions[..3], &revisions[1..]);
        assert_eq!(source.0.get(), 5);
        let shifted_revisions = cache.line_revisions.clone();
        cache.rebuild_trusted(&source, 1..5, &cfg, 0, 12);
        assert_eq!(
            cache.line_revisions, shifted_revisions,
            "wrap не меняет LineContext"
        );
        assert_eq!(source.0.get(), 5);
        let mut oracle = LineCache::default();
        oracle.rebuild_trusted(&source, 1..5, &cfg, 0, 12);
        assert_eq!(cache.content_keys, oracle.content_keys);
        assert_eq!(cache.addr_chars, oracle.addr_chars);
        assert_eq!(cache.codes, oracle.codes);
        let retained = cache.content_keys[0];
        let retained_revision = cache.line_revisions[0];
        cache.rebuild_trusted(&source, 0..4, &cfg, 0, 12);
        assert_eq!(cache.content_keys[1], retained);
        assert_eq!(cache.line_revisions[1], retained_revision);
    }

    #[test]
    fn public_cache_rebuild_refreshes_directly_mutated_content_without_source_call() {
        struct Source(std::cell::Cell<usize>);
        impl ListingSource for Source {
            fn version(&self) -> u64 {
                1
            }
            fn line_count(&self) -> usize {
                1
            }
            fn find_by_address(&self, _: u64) -> Option<usize> {
                None
            }
            fn build_line(&self, _: usize, out: &mut crate::LineBuilder<'_>) {
                self.0.set(self.0.get() + 1);
                out.mnemonic("ret");
            }
        }
        let source = Source(std::cell::Cell::new(0));
        let cfg = ListingConfig::default();
        let mut cache = LineCache::default();
        cache.rebuild(&source, 0..1, &cfg, 1, 80);
        let before = cache.content_keys[0];
        cache.lines[0].mnemonic.as_mut().unwrap().color = Some(egui::Color32::RED);
        cache.addrs[0] = "ЖЖ".to_owned();
        cache.rebuild(&source, 0..1, &cfg, 1, 80);
        assert_ne!(cache.content_keys[0][0], before[0]);
        assert_ne!(cache.content_keys[0][1], before[1]);
        assert_eq!(cache.addr_chars[0], 2);
        assert_eq!(source.0.get(), 1);
    }

    #[test]
    fn public_cache_normalizes_layout_limits_before_keying() {
        struct Source(std::cell::Cell<usize>);
        impl ListingSource for Source {
            fn line_count(&self) -> usize {
                1
            }
            fn version(&self) -> u64 {
                1
            }
            fn find_by_address(&self, _: u64) -> Option<usize> {
                None
            }
            fn build_line(&self, _: usize, out: &mut crate::LineBuilder<'_>) {
                self.0.set(self.0.get() + 1);
                out.address(1)
                    .bytes(&[0xAB; ListingConfig::MAX_VISIBLE_BYTES + 1])
                    .mnemonic("mov")
                    .register("rax")
                    .comment("полный комментарий");
            }
        }
        let source = Source(std::cell::Cell::new(0));
        let raw = ListingConfig {
            bytes_max: usize::MAX,
            mnemonic_width: usize::MAX,
            comment_column: usize::MAX,
            ..Default::default()
        };
        let mut cache = LineCache::default();
        cache.rebuild(&source, 0..1, &raw, 1, 80);
        assert_eq!(source.0.get(), 1);
        assert_eq!(cache.bytes[0].split_whitespace().count(), 256);
        assert!(cache.bytes[0].ends_with('+'));
        assert_eq!(
            cache.lines[0].bytes.len(),
            257,
            "исходные данные сохраняются"
        );
        assert!(cache.codes[0].text.ends_with("полный комментарий"));
        assert!(cache.codes[0].chars < ListingConfig::MAX_COLUMN_CHARS + 100);
        cache.rebuild(&source, 0..1, &raw.normalized(), 1, 80);
        assert_eq!(
            source.0.get(),
            1,
            "эффективно равный конфиг не пересобирает строку"
        );
    }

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
    fn visual_scroll_steps_match_complete_span_prefix_oracle() {
        struct Source;
        impl ListingSource for Source {
            fn line_count(&self) -> usize {
                7
            }
            fn version(&self) -> u64 {
                1
            }
            fn find_by_address(&self, _: u64) -> Option<usize> {
                None
            }
            fn build_line(&self, index: usize, out: &mut crate::LineBuilder<'_>) {
                out.kind(crate::LineKind::Comment)
                    .comment(&"word ".repeat(index * 5 + 1));
            }
        }
        let cfg = ListingConfig {
            wrap_comments: true,
            ..Default::default()
        };
        let source = Source;
        let mut state = ListingState::new();
        state.cache.rebuild(&source, 0..7, &cfg, 1, 12);
        let spans = state.cache.row_spans.clone();
        let total: u32 = spans.iter().sum();
        let mut prefix = vec![0];
        for &span in &spans {
            prefix.push(prefix.last().unwrap() + span);
        }
        let limit = 6.0 + f64::from(spans[6] - 1) / f64::from(spans[6]);
        for visual in 0..total {
            let line = prefix
                .partition_point(|&top| top <= visual)
                .saturating_sub(1)
                .min(6);
            let expected = line as f64 + f64::from(visual - prefix[line]) / f64::from(spans[line]);
            assert!(
                (state.scroll_row - expected).abs() < 1e-10,
                "visual {visual}"
            );
            state.scroll_by_visual(&source, &cfg, 12, 7, 1.0, limit);
        }
        for visual in (0..total - 1).rev() {
            state.scroll_by_visual(&source, &cfg, 12, 7, -1.0, limit);
            let line = prefix
                .partition_point(|&top| top <= visual)
                .saturating_sub(1)
                .min(6);
            let expected = line as f64 + f64::from(visual - prefix[line]) / f64::from(spans[line]);
            assert!(
                (state.scroll_row - expected).abs() < 1e-10,
                "reverse {visual}"
            );
        }
    }

    #[test]
    fn width_only_wrap_reuses_source_lines_and_matches_fresh_layout() {
        struct Source(std::cell::Cell<usize>);
        impl ListingSource for Source {
            fn version(&self) -> u64 {
                1
            }
            fn line_count(&self) -> usize {
                2
            }
            fn find_by_address(&self, _: u64) -> Option<usize> {
                None
            }
            fn build_line(&self, index: usize, out: &mut crate::LineBuilder<'_>) {
                self.0.set(self.0.get() + 1);
                out.kind(crate::types::LineKind::Comment)
                    .address(index as u64)
                    .comment("alpha beta gamma delta epsilon zeta eta theta iota kappa");
            }
        }
        let source = Source(std::cell::Cell::new(0));
        let cfg = ListingConfig {
            wrap_comments: true,
            ..Default::default()
        };
        let mut state = ListingState::new();
        state.cache.rebuild(&source, 0..2, &cfg, 1, 80);
        assert_eq!(source.0.get(), 2);
        let narrow_span = state.line_span(&source, &cfg, 12, 0);
        assert_eq!(source.0.get(), 2, "probe использует актуальную строку кэша");
        state.cache.rebuild(&source, 0..2, &cfg, 1, 12);
        assert_eq!(source.0.get(), 2, "смена ширины не спрашивает источник");
        assert_eq!(state.cache.row_span(0), narrow_span);
        let oracle_source = Source(std::cell::Cell::new(0));
        let mut oracle = LineCache::default();
        oracle.rebuild(&oracle_source, 0..2, &cfg, 1, 12);
        assert_eq!(state.cache.row_spans, oracle.row_spans);
        assert_eq!(state.cache.row_extra, oracle.row_extra);
        for (actual, expected) in state.cache.codes.iter().zip(&oracle.codes) {
            assert_eq!(actual.text, expected.text);
        }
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
    fn document_reset_drops_old_requests_anchors_and_semantic_results() {
        let mut state = ListingState::new();
        state.goto_address(0x1234);
        state.seen_version = Some(1);
        state.anchors = Anchors {
            version: Some(1),
            cursor: Some((
                Cursor {
                    line: 4,
                    address: Some(0x1234),
                },
                LineAnchor {
                    addr: 0x1234,
                    offset: 0,
                },
            )),
            editor: Some((
                41,
                4,
                LineAnchor {
                    addr: 0x1234,
                    offset: 0,
                },
            )),
            top: Some((
                4,
                LineAnchor {
                    addr: 0x1234,
                    offset: 0,
                },
            )),
            top_delta: 0.25,
        };
        state.sel_runs.push(SelRun {
            lo: 4,
            hi: 8,
            lo_anchor: Some(LineAnchor {
                addr: 0x1234,
                offset: 0,
            }),
            hi_anchor: Some(LineAnchor {
                addr: 0x1244,
                offset: 0,
            }),
        });
        state.sel_snapshot_gen = Some(7);
        state.at_bottom = true;
        state.last_line_count = 100;
        state.tail_fit = Some((3, 90.0));
        state.hint_for = Some((4, TokenRef::Comment));
        let ctx = egui::Context::default();
        state.hover_track.update(&ctx, Some((4, TokenRef::Comment)));
        state.semantic_gen = 5;
        #[cfg(feature = "knowledge")]
        {
            state.knowledge_seen = Some(Some(crate::knowledge::Knowledge::default()));
        }
        state.edit_session = 41;
        assert!(state.reset_document().is_none());
        assert!(state.pending.is_none());
        assert!(!state.pending_push_history);
        assert!(state.seen_version.is_none());
        assert!(state.anchors.version.is_none());
        assert!(state.anchors.cursor.is_none());
        assert!(state.anchors.editor.is_none());
        assert!(state.anchors.top.is_none());
        assert_eq!(state.anchors.top_delta, 0.0);
        assert!(state.sel_runs.is_empty());
        assert!(state.sel_snapshot_gen.is_none());
        assert!(!state.at_bottom);
        assert_eq!(state.last_line_count, 0);
        assert!(state.tail_fit.is_none());
        assert!(state.hint_for.is_none());
        assert!(state.hover_track.key().is_none());
        assert_eq!(state.semantic_gen, 0);
        #[cfg(feature = "knowledge")]
        assert!(state.knowledge_seen.is_none());
        assert_eq!(state.edit_session, 42);
        assert!(state.reset_document().is_none());
        assert_eq!(state.edit_session, 43);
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
        let mut v: Vec<Option<u32>> = vec![Some(0), Some(1), Some(2), Some(3)];
        realign(&mut v, -2, 3); // вверх, окно короче: хвост выпал
        assert_eq!(v, vec![None, None, Some(0)]);
    }

    #[test]
    fn rotate_keep_matches_realign_slot_for_slot() {
        // Слот, который `realign` (маска `filled`) считает переехавшим,
        // должен держать ту же старую строку и после `rotate_keep`.
        for len in 0..7usize {
            for n in 0..9usize {
                for shift in -12isize..=12 {
                    let old: Vec<Option<usize>> = (0..len).map(Some).collect();
                    let mut moved = old.clone();
                    realign(&mut moved, shift, n);
                    let mut kept = old.clone();
                    rotate_keep(&mut kept, shift, n);
                    assert_eq!(kept.len(), n);
                    for k in 0..n {
                        if moved[k].is_some() {
                            assert_eq!(
                                kept[k], moved[k],
                                "len {len}, n {n}, shift {shift}, слот {k}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn realign_far_jump_up_does_not_allocate_jump_distance() {
        // Ctrl+Home со строки 5M: раньше вставлялось 5M пустых слотов на
        // каждый из векторов кэша, и лишь потом всё обрезалось до окна.
        let mut v: Vec<Option<Arc<Galley>>> = (0..60).map(|_| None).collect();
        realign(&mut v, -5_000_000, 60);
        assert_eq!(v.len(), 60);
        assert!(v.iter().all(Option::is_none));
        assert!(
            v.capacity() < 1024,
            "ёмкость {} — вставлялась дистанция прыжка",
            v.capacity()
        );
        let mut w: Vec<u64> = vec![1; 60];
        realign(&mut w, 5_000_000, 60);
        assert!(w.iter().all(|&x| x == 0) && w.capacity() < 1024);
    }

    #[test]
    fn cache_slot_math() {
        let mut c = LineCache::default();
        c.first = 100;
        c.lines.resize_with(5, Line::default);
        c.filled = vec![true; 5];
        assert_eq!(c.slot(100), Some(0));
        assert_eq!(c.slot(104), Some(4));
        assert_eq!(c.slot(105), None);
        assert_eq!(c.slot(99), None);
        assert_eq!(c.range(), 100..105);
    }

    #[test]
    fn stale_cache_slots_are_not_served_after_invalidate() {
        // Смена версии: до пересборки слоты хранят строки прежней версии —
        // `get`/`slot` не должны отдавать их как текущие.
        let mut c = LineCache::default();
        c.first = 0;
        c.lines.resize_with(3, Line::default);
        c.codes.resize_with(3, CodeText::default);
        c.addrs.resize_with(3, String::new);
        c.bytes.resize_with(3, String::new);
        c.filled = vec![true; 3];
        assert!(c.get(1).is_some());
        c.invalidate_lines();
        assert!(c.get(1).is_none());
        assert_eq!(c.slot(1), None);
    }

    #[test]
    fn row_extra_prefix_sums_match_spans() {
        let mut c = LineCache::default();
        c.first = 10;
        c.row_spans = vec![1, 3, 1, 2, 1];
        c.row_extra = vec![0, 0, 2, 2, 3, 3];
        assert_eq!(c.extra_rows_before(9), 0, "выше кэша");
        assert_eq!(c.extra_rows_before(10), 0);
        assert_eq!(c.extra_rows_before(12), 2);
        assert_eq!(c.extra_rows_before(14), 3);
        assert_eq!(c.extra_rows_before(1000), 3, "за кэшем — все лишние");
    }

    #[test]
    fn line_anchor_resolve_clamps_into_document() {
        struct S;
        impl ListingSource for S {
            fn line_count(&self) -> usize {
                10
            }
            fn build_line(&self, _: usize, _: &mut crate::builder::LineBuilder<'_>) {}
            fn find_by_address(&self, a: u64) -> Option<usize> {
                (a < 10).then_some(a as usize)
            }
            fn version(&self) -> u64 {
                1
            }
        }
        let a = |addr, offset| LineAnchor { addr, offset };
        assert_eq!(a(5, -1).resolve(&S, 10), Some(4));
        assert_eq!(a(0, -3).resolve(&S, 10), Some(0), "кламп снизу");
        assert_eq!(a(9, 5).resolve(&S, 10), Some(9), "кламп сверху");
        assert_eq!(a(42, 0).resolve(&S, 10), None, "адрес исчез");
        assert_eq!(a(5, 0).resolve(&S, 0), None, "пустой документ");
    }
}
