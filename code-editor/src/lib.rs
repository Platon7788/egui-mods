//! Редактор кода поверх egui TextEdit: языки, gutter, маркеры, поиск/замена.
//!
//! Документ принадлежит редактору. Просмотр сохраняет исходные UTF-8 байты,
//! включая CRLF. Ввод Enter выполняется штатным TextEdit (LF); автоматического
//! преобразования всего файла нет.
//!
//! # Большие документы
//!
//! Подсветка и раскладка инкрементальны: правка перетокенизирует только
//! изменённые строки, а доступ к выделению и курсору идёт по индексу строк.
//! Штатный `TextEdit` по-прежнему копирует текст на каждой правке и хранит
//! до 100 полных снимков для undo; воспроизводимый замер для документа около
//! 1 МБ — `cargo test -p code-editor --release --test performance --
//! --ignored --nocapture megabyte`.
//!
//! Большой документ только для чтения — [`ViewMode::Virtual`]
//! ([`EditorConfig::view`]): раскладываются только видимые строки, копии
//! текста и undo нет; замер — `virtual_readonly_megabytes` в том же файле.
//!
//! # Токены
//!
//! [`Token`] и [`TokenKind`] доступны в корне крейта для собственных
//! [`SyntaxDefinition`].
//!
//! ```
//! use code_editor::{CodeEditor, Language};
//! let mut editor = CodeEditor::new("fn main() {}\n");
//! editor.config.language = Language::Rust;
//! // Внутри UI: editor.show(ui, "source-editor");
//! assert_eq!(editor.text(), "fn main() {}\n");
//! ```

mod buffer;
mod casing;
mod geometry;
mod gutter;
mod hex_input;
mod highlight;
mod host_keys;
mod keyboard;
mod labels;
pub mod lang;
mod layers;
mod occurrences;
pub mod search;
mod spans;
mod theme;
pub mod token;
mod viewer;
mod widget;

pub use casing::UppercaseMode;
pub use geometry::EditorGeometry;
pub use host_keys::HostKey;
pub use keyboard::KeyboardLayoutStatus;
pub use labels::EditorLabels;
pub use lang::{Language, LineState, SyntaxDefinition};
pub use layers::{GutterLabel, InlineText, LineHighlight, RangeHighlight};
pub use search::{SearchOptions, SearchState};
pub use spans::{
    Activation, ContextTarget, EditorHooks, Hint, SemanticSpan, SymbolEvent, SymbolId,
    UnderlineMode,
};
pub use theme::{EditorTheme, SyntaxColors};
pub use token::{Token, TokenKind};
pub use widget::{EditorOutput, GutterRow, ViewMode};

use egui::text::{CCursor, CCursorRange};
use std::ops::Range;

/// Конфигурация поведения. Изменяется между вызовами `show`.
#[derive(Clone, Debug)]
pub struct EditorConfig {
    /// Язык подсветки и правил отступа. Смена перестраивает подсветку.
    pub language: Language,
    /// Запретить любые правки (ввод, замену, программные правки); выделение
    /// и копирование работают.
    pub read_only: bool,
    /// Показывать номера строк в gutter.
    pub line_numbers: bool,
    /// Переносить длинные строки по ширине редактора вместо горизонтальной
    /// прокрутки.
    pub word_wrap: bool,
    /// Подсвечивать строку с курсором, пока редактор в фокусе.
    pub highlight_current_line: bool,
    /// Кликом по gutter запросить переключение breakpoint. По умолчанию выключено.
    pub breakpoint_clicks: bool,
    /// Однострочное поле (адрес, байты, выражение) с подсветкой и правилами
    /// ввода редактора. Высота — один ряд ([`EditorConfig::height`] не
    /// действует), без gutter, переноса, подсветки строки каретки, панели
    /// поиска и полос прокрутки (за кареткой поле прокручивается само).
    /// Enter (и с Shift/Alt) не вставляется, а отдаётся в
    /// [`EditorOutput::submitted`]; Tab переводит фокус дальше. Переводы
    /// строк во вставке и IME: хвостовые отбрасываются, внутренние становятся
    /// пробелом. Программный текст ([`CodeEditor::set_text`],
    /// [`CodeEditor::edit`]) не преобразуется — передавайте одну строку.
    /// [`ViewMode::Virtual`] в этом режиме не действует. По умолчанию
    /// выключено.
    pub single_line: bool,
    /// Включить Ctrl+F/Ctrl+H/F3 и встроенную панель поиска.
    pub search_enabled: bool,
    /// Автоматический отступ при Enter. По умолчанию выключен.
    pub auto_indent: bool,
    /// Tab вставляет пробелы. По умолчанию используется штатный символ Tab.
    pub insert_spaces: bool,
    /// Автоматический регистр ввода; загрузка, Paste, IME и undo сохраняют байты.
    pub uppercase: UppercaseMode,
    /// На Windows временно активировать установленную английскую раскладку.
    /// Требует вызовов UI и удаления редактора/Context в одном потоке UI.
    pub english_layout_on_focus: bool,
    /// Локально разделять пары HEX при клавиатурном вводе в Language::Hex.
    /// Whitespace — граница байтов; Delete/Paste/IME/undo не нормализуются.
    /// По умолчанию выключено: адрес (`6CD0000`) вводится слитно.
    pub hex_auto_space: bool,
    /// Размер отступа; нормализуется в диапазон 1..=16.
    pub tab_size: usize,
    /// Размер моноширинного шрифта в точках; нормализуется в 6..=96, при
    /// нечисловом или неположительном значении берётся 14.
    pub font_size: f32,
    /// Фиксированная высота редактора в точках (по умолчанию 480): блок
    /// занимает её целиком и для однострочного документа. Единственное
    /// ограничение — доступная высота родителя за вычетом рамки (14 точек),
    /// но не меньше 1; нечисловое или неположительное значение заменяется
    /// на 480. Содержимое выше прокручивается внутри этой области.
    pub height: f32,
    /// Подсказка в пустом документе (как `TextEdit::hint_text`): шрифт
    /// редактора, цвет `weak_text_color`. `None` — без подсказки.
    pub hint_text: Option<String>,
    /// Предел длины документа в байтах UTF-8. Правка, после которой документ
    /// длиннее предела и длиннее, чем был, отклоняется целиком без усечения:
    /// ввод, Paste, IME, Enter/Tab (весь кадр ввода), [`CodeEditor::edit`]
    /// (`EditError::TooLong`), замены поиска; отказ — в
    /// [`EditorOutput::edit_refused`]. Undo/redo, [`CodeEditor::set_text`] и
    /// укорачивающие правки не ограничиваются. `None` — без предела.
    pub max_len: Option<usize>,
    /// Держать гаттер под маркеры (24 px) и без номеров строк и маркеров,
    /// чтобы первый маркер не сдвигал текст. По умолчанию выключено.
    pub reserve_marker_gutter: bool,
    /// Путь отрисовки. [`ViewMode::Virtual`] действует только вместе с
    /// [`EditorConfig::read_only`] (иначе — `TextEdit`, см.
    /// [`EditorOutput::view`]): раскладываются только видимые строки, поэтому
    /// документ в мегабайты открывается за миллисекунды и не держит раскладку
    /// целиком. Выделение мышью и клавиатурой, копирование, поиск и
    /// `hint_text` — как у TextEdit только для чтения (плюс PageUp/PageDown и
    /// автопрокрутка при drag); поиск по большому документу идёт порциями по
    /// кадрам ([`SearchState::in_progress`]). Отличия от TextEdit: Tab и Esc
    /// не захватываются (переход и снятие фокуса), каретка не мигает (простой
    /// без перерисовок), диктору отдаются узел документа и текст видимых
    /// строк (до 1024 символов на строку) без каретки и выделения. Ограничения `Virtual`: перенос строк
    /// ([`EditorConfig::word_wrap`]) не поддерживается; строка рисуется в ряд
    /// фиксированной высоты (символ запасного шрифта выше ряда обрезается);
    /// прокрутка — `f32`, точна до ~10⁶ строк; длинная строка раскладывается
    /// целиком (одна строка в мегабайт стоит как раньше). Переход обратно в
    /// `TextEdit` (снятие `read_only` или смена режима) стоит одной полной
    /// раскладки документа. По умолчанию `TextEdit`.
    pub view: ViewMode,
    /// Подчёркивание ссылок-символов ([`SemanticSpan::link`]) цветом
    /// [`EditorTheme::symbol_link`]. По умолчанию — под указателем.
    pub symbol_underline: UnderlineMode,
    /// Двойной клик по ссылке-символу даёт
    /// [`EditorOutput::symbol_activated`](crate::EditorOutput::symbol_activated)
    /// и **не** выделяет слово. Действует только при непустом слое
    /// диапазонов. В пути `TextEdit` слово успевает выделиться на кадр
    /// нажатия (его выделяет сам `TextEdit`), выделение тут же отменяется и
    /// кадр перерисовывается — возможна одна кадровая вспышка. В
    /// [`ViewMode::Virtual`] выделения нет вовсе. По умолчанию `true`.
    pub activate_on_double_click: bool,
    /// Задержка подсказки символа под указателем, секунды. Нечисловая и
    /// отрицательная — задержка стиля egui (`tooltip_delay`). По умолчанию
    /// 0.4.
    pub hint_delay: f32,
    /// Подсвечивать вхождения слова или символа под указателем (а в фокусе
    /// без выделения — под кареткой) в видимых строках цветом
    /// [`EditorTheme::occurrence`]. Ключ: символ слоя
    /// [`CodeEditor::set_spans`], иначе слово идентификатора (лексер не
    /// закрасил его особым классом или закрасил как функцию, тип, метку и
    /// т. п.; ключевые слова, строки, комментарии и числа не подходят);
    /// указатель приоритетнее каретки, каретка — только в фокусе и без
    /// выделения. Совпадения ищутся по тексту (целые слова, с учётом
    /// регистра), в том числе в строках и комментариях. Работает в обоих
    /// путях, считает только видимые строки (не более 2048 вхождений на
    /// кадр). По умолчанию выключено.
    pub highlight_occurrences: bool,
    /// Минимальная ширина колонки меток слева от номеров
    /// ([`CodeEditor::set_gutter_labels`]) в символах (не больше 32): колонка
    /// не меняет ширину, когда метки приходят позже. 0 и нет меток — колонки
    /// нет. По умолчанию 0.
    pub gutter_label_min_chars: usize,
    /// Контекстное меню по правому клику (в скине
    /// [`EditorTheme::overlay`]): содержимое — [`EditorHooks::context_menu`].
    /// Событие [`EditorOutput::context`](crate::EditorOutput::context)
    /// приходит и при `false`. По умолчанию выключено.
    pub context_menu: bool,
    /// Сочетания клавиш, зарезервированные хостом: редактор поглощает их до
    /// `TextEdit`/просмотрщика (они не печатаются, не двигают каретку, не
    /// снимают и не уводят фокус — Esc и Tab тоже; резервация Ctrl+Tab или
    /// Shift+Esc обычные Tab и Esc не отнимает) и отдаёт хосту в
    /// [`EditorOutput::host_keys`] с позицией каретки и символом под ней.
    /// Действуют, только пока у редактора фокус. Побеждают встроенные
    /// клавиши (кроме Esc, закрывающего панель поиска); при совпадении
    /// выигрывает сочетание с большим числом модификаторов. В режиме только
    /// чтения нерезервированные буквы остаются видны в `ctx.input` после
    /// `show`; в редактируемом режиме зарезервированная буква перестаёт
    /// печататься — резервируйте сочетания с `ctrl`/`command`/`alt`. Пусто
    /// по умолчанию (кадр не читает клавиш).
    pub host_keys: Vec<egui::KeyboardShortcut>,
    /// Клик по номеру (метке) строки в gutter выделяет строку целиком
    /// вместе с переводом строки, Shift-клик — диапазон строк от якоря, перетаскивание
    /// по gutter — диапазон до строки под указателем (в видимых строках,
    /// без автопрокрутки); фокус переходит редактору. Копирование такого
    /// выделения даёт строки целиком. Вместе с
    /// [`EditorConfig::breakpoint_clicks`]: переключение точки останова —
    /// только полоса маркеров (левые 14 точек), выделение — остальное
    /// gutter. По умолчанию выключено.
    pub gutter_line_select: bool,
}

impl Default for EditorConfig {
    fn default() -> Self {
        Self {
            language: Language::Rust,
            read_only: false,
            line_numbers: true,
            word_wrap: false,
            highlight_current_line: true,
            breakpoint_clicks: false,
            single_line: false,
            search_enabled: true,
            auto_indent: false,
            insert_spaces: false,
            uppercase: UppercaseMode::Off,
            english_layout_on_focus: false,
            hex_auto_space: false,
            tab_size: 4,
            font_size: 14.0,
            height: 480.0,
            hint_text: None,
            max_len: None,
            reserve_marker_gutter: false,
            view: ViewMode::TextEdit,
            symbol_underline: UnderlineMode::Hover,
            activate_on_double_click: true,
            hint_delay: 0.4,
            highlight_occurrences: false,
            gutter_label_min_chars: 0,
            context_menu: false,
            host_keys: Vec::new(),
            gutter_line_select: false,
        }
    }
}

/// Смысл маркера. Маркеры относятся к текущим номерам строк; интегратор
/// обновляет их после изменений документа (это не устойчивые якоря).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MarkerKind {
    /// Ошибка (цвет [`EditorTheme::error`]).
    Error,
    /// Предупреждение (цвет [`EditorTheme::warning`]).
    Warning,
    /// Точка останова (цвет [`EditorTheme::breakpoint`]).
    Breakpoint,
    /// Свой знак хоста (например «▶» у строки текущего адреса). Глиф
    /// рисуется моноширинным шрифтом не крупнее 13 pt по центру полосы
    /// маркеров, цветом `color` (цвет — данные хоста, не тема); управляющий
    /// или пробельный символ рисуется точкой этого цвета. Подсказка — `message`
    /// маркера, как у остальных видов.
    Custom {
        /// Знак в полосе маркеров.
        glyph: char,
        /// Цвет знака.
        color: egui::Color32,
    },
}

/// Доменная проверка правки без зависимости редактора от формата документа.
/// Возвращает длину принятого префикса replacement в байтах UTF-8 или None.
/// Частичный префикс допустим только при partial=true; 0 при непустой вставке
/// означает отказ, включая восстановление заменяемого выделения. Загрузка
/// set_text и точные снимки Undo/Redo намеренно не преобразуются.
pub trait EditAdmission: Send + Sync {
    /// range относится к исходному text; буфер и границы UTF-8 уже проверены.
    fn admit(
        &self,
        text: &str,
        range: Range<usize>,
        replacement: &str,
        partial: bool,
    ) -> Option<usize>;
}

/// Причина отказа программной правки. Отказ не меняет текст и undo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EditError {
    /// Редактор в режиме [`EditorConfig::read_only`].
    ReadOnly,
    /// Диапазон выходит за документ или режет UTF-8 символ.
    InvalidRange,
    /// Документ перерос бы [`EditorConfig::max_len`].
    TooLong,
    /// Доменная политика отклонила правку.
    Admission,
}

/// Маркер с пояснением; номер строки отсчитывается от нуля.
#[derive(Clone, Debug)]
pub struct LineMarker {
    /// Номер логической строки от нуля. Строки за концом документа не рисуются.
    pub line: usize,
    /// Смысл маркера: цвет точки в gutter.
    pub kind: MarkerKind,
    /// Текст подсказки при наведении на gutter; несколько маркеров одной
    /// строки показываются списком, цвет точки берётся у первого.
    pub message: String,
}

/// Куда поставить строку при [`CodeEditor::scroll_to_line`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LineAlign {
    /// Верх строки — к верху видимой области.
    Top,
    /// Середина строки — к середине видимой области.
    Center,
    /// Только если строка видна не целиком: минимальная прокрутка, чтобы
    /// она стала видна (строка выше области — к верху, ниже — к низу).
    IfNeeded,
}

/// Что сохранить при замене документа [`CodeEditor::load_text`]. По
/// умолчанию ([`LoadOptions::new`]) не сохраняется ничего — как
/// [`CodeEditor::set_text`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct LoadOptions {
    keep_scroll: bool,
    keep_cursor: bool,
    keep_search: bool,
    keep_line_layers: bool,
}

impl LoadOptions {
    /// Ничего не сохранять.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// Сохранить всё: прокрутку, каретку, поиск и построчные слои.
    #[must_use]
    pub fn keep_view() -> Self {
        Self {
            keep_scroll: true,
            keep_cursor: true,
            keep_search: true,
            keep_line_layers: true,
        }
    }
    /// Не сбрасывать смещение прокрутки (egui сам ограничит его, если новый
    /// документ короче). Каретка тогда переводится без прокрутки к ней.
    #[must_use]
    pub fn keep_scroll(mut self, on: bool) -> Self {
        self.keep_scroll = on;
        self
    }
    /// Перенести каретку и выделение по (строка, колонка) с ограничением
    /// числом строк и длиной строки; иначе каретка в начале документа.
    #[must_use]
    pub fn keep_cursor(mut self, on: bool) -> Self {
        self.keep_cursor = on;
        self
    }
    /// Сохранить панель поиска: открыта ли, строку замены, запрос и
    /// параметры; совпадения пересчитываются по новому тексту.
    #[must_use]
    pub fn keep_search(mut self, on: bool) -> Self {
        self.keep_search = on;
        self
    }
    /// Сохранить построчные слои (маркеры, фоны строк, метки gutter,
    /// inline-текст); строки за концом нового документа не рисуются. Слои
    /// по байтам (диапазоны, фон диапазонов) очищаются всегда.
    #[must_use]
    pub fn keep_line_layers(mut self, on: bool) -> Self {
        self.keep_line_layers = on;
        self
    }
}

/// Последний сохранённый документ для [`CodeEditor::is_modified`].
enum Saved {
    /// Копия текста на момент сохранения.
    Text(String),
    /// Совпадает с текущим текстом. В режиме только чтения копию не держим:
    /// документ не меняется, а копия создаётся перед первой правкой после
    /// снятия [`EditorConfig::read_only`].
    SameAsText,
}

impl Saved {
    fn of(text: &str, read_only: bool) -> Self {
        if read_only {
            Self::SameAsText
        } else {
            Self::Text(text.to_owned())
        }
    }
}

/// Отложенная до `show` прокрутка к строке.
#[derive(Clone, Copy)]
struct ScrollRequest {
    line: usize,
    align: LineAlign,
}

#[derive(Clone)]
pub(crate) struct Snapshot {
    pub text: String,
    pub cursor: CCursorRange,
}

/// Состояние одного документа. Для разных редакторов используйте разные `id_salt`.
pub struct CodeEditor {
    /// Поведение; можно менять между кадрами.
    pub config: EditorConfig,
    /// Цвета; можно менять между кадрами (подсветка перестроится).
    pub theme: EditorTheme,
    /// Состояние панели поиска и замены. Кеш результатов привязан к
    /// ревизии и длине текста редактора; документ с той же ревизией и той
    /// же длиной, но другим содержимым, кеш не обновит.
    pub search: SearchState,
    /// Подписи панели поиска.
    pub labels: EditorLabels,
    text: String,
    admission: Option<std::sync::Arc<dyn EditAdmission>>,
    saved: Saved,
    modified: bool,
    revision: u64,
    line_bytes: Vec<usize>,
    line_chars: Vec<usize>,
    /// Символов во всём документе (считается вместе с индексом строк).
    total_chars: usize,
    cursor: CCursorRange,
    /// Программная каретка для TextEdit; `reveal` — прокрутить к ней.
    pending_cursor: Option<CCursorRange>,
    reveal_cursor: bool,
    pending_scroll: Option<ScrollRequest>,
    pending_edit: Option<Snapshot>,
    /// Документ заменён после прошлого `show` (`EditorOutput::changed`).
    replaced: bool,
    /// Сбросить состояние TextEdit (undo, выделение) при следующем `show`.
    reset_state: bool,
    /// Сбросить смещение прокрутки при следующем `show`.
    reset_scroll: bool,
    markers: Vec<LineMarker>,
    /// Фоны, inline-текст и метки gutter хоста.
    layers: layers::Layers,
    /// Кеш подсветки вхождений.
    occurrences: occurrences::Occurrences,
    /// Слой диапазонов хоста: отсортирован, без пересечений.
    spans: Vec<SemanticSpan>,
    /// Ревизия слоя (перекраска, подсказки).
    spans_rev: u64,
    links: spans::LinkState,
    gutter_select: gutter::GutterSelect,
    cache: highlight::HighlightCache,
    rows: widget::RowMap,
    /// Состояние пути [`ViewMode::Virtual`]: фронт лексера и окно строк.
    viewer: viewer::VirtualView,
    geometry: EditorGeometry,
    keyboard: keyboard::Registration,
    ime_composing: bool,
    ime_last_pass: Option<(egui::Id, u64)>,
    /// Замена поиска отклонена пределом длины; сообщается следующим `show`.
    edit_refused: bool,
}

impl Default for CodeEditor {
    fn default() -> Self {
        Self::new("")
    }
}

impl std::fmt::Debug for CodeEditor {
    /// Без текста документа: он может быть очень большим.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CodeEditor")
            .field("config", &self.config)
            .field("bytes", &self.text.len())
            .field("lines", &self.line_count())
            .field("revision", &self.revision)
            .field("modified", &self.modified)
            .field("cursor", &self.cursor())
            .field("markers", &self.markers.len())
            .field("search", &self.search.query)
            .finish_non_exhaustive()
    }
}

impl CodeEditor {
    /// Загрузить документ без нормализации и потери исходных байтов.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let mut editor = Self {
            config: EditorConfig::default(),
            theme: EditorTheme::default(),
            search: SearchState::default(),
            labels: EditorLabels::default(),
            admission: None,
            saved: Saved::Text(text.clone()),
            text,
            modified: false,
            revision: 0,
            line_bytes: Vec::new(),
            line_chars: Vec::new(),
            total_chars: 0,
            cursor: CCursorRange::one(CCursor::new(0)),
            pending_cursor: None,
            reveal_cursor: false,
            pending_scroll: None,
            pending_edit: None,
            replaced: false,
            reset_state: true,
            reset_scroll: true,
            markers: Vec::new(),
            layers: Default::default(),
            occurrences: Default::default(),
            spans: Vec::new(),
            spans_rev: 0,
            links: Default::default(),
            gutter_select: Default::default(),
            cache: Default::default(),
            rows: Default::default(),
            viewer: Default::default(),
            geometry: EditorGeometry::default(),
            keyboard: Default::default(),
            ime_composing: false,
            ime_last_pass: None,
            edit_refused: false,
        };
        editor.index_lines();
        editor
    }

    /// Установить доменную политику ввода и программных правок. По умолчанию отсутствует.
    pub fn set_admission(&mut self, admission: Option<std::sync::Arc<dyn EditAdmission>>) {
        self.admission = admission;
    }

    fn admitted_len(
        &self,
        range: Range<usize>,
        replacement: &str,
        partial: bool,
    ) -> Result<usize, EditError> {
        let len = self
            .admission
            .as_ref()
            .map_or(Some(replacement.len()), |p| {
                p.admit(&self.text, range, replacement, partial)
            });
        len.filter(|&n| {
            n <= replacement.len()
                && replacement.is_char_boundary(n)
                && (partial || n == replacement.len())
                && (replacement.is_empty() || n > 0)
        })
        .ok_or(EditError::Admission)
    }

    /// Текущий документ (исходные UTF-8 байты, включая CRLF).
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Последний результат управления раскладкой (обновляется в конце UI pass).
    #[must_use]
    pub fn keyboard_layout_status(&self) -> KeyboardLayoutStatus {
        self.keyboard.status()
    }

    /// Явно преобразовать выделение одной операцией undo. `hex_only` меняет
    /// только ASCII a..f; остальные символы и длина HEX-представления сохраняются.
    ///
    /// Возвращает `Ok(true)`, если текст изменился, и `Ok(false)`, если
    /// преобразовывать нечего (пустое выделение или регистр уже верный).
    ///
    /// # Errors
    ///
    /// [`EditError::ReadOnly`] в режиме только чтения; [`EditError::TooLong`],
    /// если преобразование (например `ß` → `SS`) превысило бы
    /// [`EditorConfig::max_len`]. Текст и undo при отказе не меняются.
    pub fn uppercase_selection(&mut self, hex_only: bool) -> Result<bool, EditError> {
        let [a, b] = self.cursor.sorted_cursors();
        let range = self.char_byte(a.index.into())..self.char_byte(b.index.into());
        let replacement = casing::convert(&self.text[range.clone()], hex_only).into_owned();
        let start = range.start;
        let changed = self.edit(range, &replacement)?;
        if changed {
            self.select_bytes(start..start + replacement.len());
        }
        Ok(changed)
    }
    /// Счётчик изменений текста; растёт при каждой правке и замене документа
    /// (с переполнением по модулю 2^64). Подходит для кеширования снаружи.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Отличается ли документ от последнего сохранённого
    /// ([`CodeEditor::mark_saved`], [`CodeEditor::set_text`], конструктор).
    #[must_use]
    pub fn is_modified(&self) -> bool {
        self.modified
    }
    /// Число логических строк (не меньше 1); пустая последняя строка после
    /// финального `\n` считается.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.line_bytes.len()
    }
    /// Сколько раз перестраивалась подсветка; полезно для диагностики простоя.
    #[must_use]
    pub fn highlight_builds(&self) -> u64 {
        self.cache.builds
    }

    /// Полностью заменить документ; сбрасывает undo/выделение/прокрутку при `show`.
    /// Маркеры старого документа и поиск очищаются, подсветка строится
    /// заново. Сохранить вид — [`CodeEditor::load_text`].
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.replace_document(text.into(), LoadOptions::new());
        self.cache = Default::default();
        self.rows = Default::default();
        self.viewer.reset();
    }

    /// Заменить документ, сохранив выбранное в `opts`.
    ///
    /// Документ новый: undo очищен, он считается сохранённым
    /// (`is_modified() == false`), [`CodeEditor::revision`] растёт, снимок
    /// [`CodeEditor::geometry`] очищен до следующего `show`. Подсветка не
    /// сбрасывается: в пути TextEdit следующий кадр перелексирует и разложит
    /// только строки, отличные от прежнего документа (общий префикс и
    /// суффикс переиспользуются); в `Virtual` лексер откатывается к первой
    /// изменённой строке, окно видимых строк раскладывается заново. С [`LoadOptions::new`] в остальном — как
    /// [`CodeEditor::set_text`].
    pub fn load_text(&mut self, text: impl Into<String>, opts: LoadOptions) {
        self.replace_document(text.into(), opts);
    }

    /// Новый снимок того же документа: [`CodeEditor::load_text`] с
    /// [`LoadOptions::keep_view`] — прокрутка, каретка (по строке и колонке),
    /// поиск и построчные слои (маркеры, фон строк, метки gutter, inline)
    /// сохраняются; байтовые слои (`spans`, диапазоны) очищаются.
    pub fn replace_text_keep_view(&mut self, text: impl Into<String>) {
        self.replace_document(text.into(), LoadOptions::keep_view());
    }

    fn replace_document(&mut self, text: String, opts: LoadOptions) {
        let ends = opts.keep_cursor.then(|| {
            [self.cursor.secondary, self.cursor.primary]
                .map(|end| self.line_column(end.index.into()))
        });
        let previous = std::mem::replace(&mut self.text, text);
        self.saved = Saved::of(&self.text, self.config.read_only);
        self.modified = false;
        self.revision = self.revision.wrapping_add(1);
        self.index_lines();
        // Путь `Virtual`: лексер откатывается к первой изменённой строке.
        if self.viewer.has_lexed() {
            let prefix = highlight::common_prefix(previous.as_bytes(), self.text.as_bytes());
            let line = self.line_bytes.partition_point(|&start| start <= prefix) - 1;
            self.viewer.text_replaced(self.revision, line);
        }
        drop(previous);
        self.cursor = match ends {
            Some([secondary, primary]) => CCursorRange::two(
                CCursor::new(self.clamped_char(secondary)),
                CCursor::new(self.clamped_char(primary)),
            ),
            None => CCursorRange::one(CCursor::new(0)),
        };
        self.pending_cursor = Some(self.cursor);
        // С сохранённой прокруткой каретка переносится без прокрутки к ней.
        self.reveal_cursor = !opts.keep_scroll;
        self.pending_edit = None;
        self.replaced = true;
        self.reset_state = true;
        // Сброс прокрутки, заказанный прежней заменой до `show`, остаётся.
        self.reset_scroll |= !opts.keep_scroll;
        self.ime_composing = false;
        self.ime_last_pass = None;
        if !opts.keep_line_layers {
            self.markers.clear();
        }
        // Байты диапазонов хоста устарели, построчные слои — по опции.
        self.layers.document_replaced(opts.keep_line_layers);
        self.search = if opts.keep_search {
            SearchState {
                open: self.search.open,
                show_replace: self.search.show_replace,
                query: std::mem::take(&mut self.search.query),
                replacement: std::mem::take(&mut self.search.replacement),
                options: self.search.options,
                max_matches: self.search.max_matches,
                ..SearchState::default()
            }
        } else {
            SearchState::default()
        };
        self.geometry.clear(self.text.len());
        // Байты слоя диапазонов устарели.
        self.clear_spans();
    }

    /// Отметить текущий документ сохранённым; undo остаётся доступен.
    pub fn mark_saved(&mut self) {
        match (&mut self.saved, self.config.read_only) {
            (_, true) => self.saved = Saved::SameAsText,
            (Saved::Text(saved), false) => saved.clone_from(&self.text),
            (Saved::SameAsText, false) => self.saved = Saved::Text(self.text.clone()),
        }
        self.modified = false;
    }

    /// Создать копию сохранённого текста, отложенную в режиме только чтения:
    /// вызывается до первой возможной правки после снятия `read_only`.
    fn ensure_saved_copy(&mut self) {
        if !self.config.read_only && matches!(self.saved, Saved::SameAsText) {
            self.saved = Saved::Text(self.text.clone());
        }
    }
    /// Вызвать после изменения внутреннего состояния Custom SyntaxDefinition.
    pub fn invalidate_highlighting(&mut self) {
        self.cache.invalidate();
        self.viewer.reset();
    }
    /// Заменить маркеры; сортировка позволяет обходить только видимые строки.
    pub fn set_markers(&mut self, mut markers: Vec<LineMarker>) {
        markers.sort_by_key(|m| m.line);
        self.markers = markers;
    }
    /// Текущие маркеры, отсортированные по строке.
    #[must_use]
    pub fn markers(&self) -> &[LineMarker] {
        &self.markers
    }

    /// Программная правка по байтовому диапазону, с проверкой UTF-8.
    /// Объединяется с другими программными правками до `show` в одну
    /// undo-операцию. `Ok(true)` — текст изменён, `Ok(false)` — замена
    /// совпала с прежним текстом и ничего не изменилось. После правки курсор
    /// стоит в конце вставленного текста.
    ///
    /// # Errors
    ///
    /// - [`EditError::ReadOnly`] — включён [`EditorConfig::read_only`];
    /// - [`EditError::InvalidRange`] — диапазон выходит за документ или
    ///   начинается/кончается внутри UTF-8 символа;
    /// - [`EditError::TooLong`] — документ стал бы длиннее
    ///   [`EditorConfig::max_len`] (и длиннее, чем был).
    ///
    /// - [`EditError::Admission`] — доменная политика отказала в правке.
    ///
    /// При политике допуска может быть принят только префикс replacement.
    /// При любой ошибке текст, курсор и undo не меняются.
    pub fn edit(&mut self, range: Range<usize>, replacement: &str) -> Result<bool, EditError> {
        if self.config.read_only {
            return Err(EditError::ReadOnly);
        }
        let Some(previous) = self.text.get(range.clone()) else {
            return Err(EditError::InvalidRange);
        };
        if previous == replacement {
            return Ok(false);
        }
        let accepted = self.admitted_len(range.clone(), replacement, true)?;
        let replacement = &replacement[..accepted];
        if self.exceeds_limit(self.text.len() - range.len() + replacement.len()) {
            return Err(EditError::TooLong);
        }
        self.begin_edit();
        self.text.replace_range(range.clone(), replacement);
        let end = range.start + replacement.len();
        self.changed();
        self.select_bytes(end..end);
        Ok(true)
    }

    /// Позиция курсора: строка и колонка в Unicode scalar, от нуля.
    #[must_use]
    pub fn cursor(&self) -> (usize, usize) {
        self.line_column(self.cursor.primary.index.into())
    }

    /// Перейти к строке/колонке; выход за границы безопасно ограничивается.
    /// Каретка ставится и прокручивается в центр; отменяет ещё не
    /// применённую [`CodeEditor::scroll_to_line`].
    pub fn goto(&mut self, line: usize, column: usize) {
        let cursor = CCursorRange::one(CCursor::new(self.clamped_char((line, column))));
        self.navigate(cursor, true);
        self.pending_scroll = None;
    }

    /// Поставить каретку на строку/колонку (Unicode scalar, от нуля) без
    /// прокрутки и без смены фокуса; выход за границы ограничивается, как у
    /// [`CodeEditor::goto`]. Применяется при следующем `show`.
    pub fn set_cursor(&mut self, line: usize, column: usize) {
        let cursor = CCursorRange::one(CCursor::new(self.clamped_char((line, column))));
        self.navigate(cursor, false);
    }

    /// Выделить байтовый диапазон документа без прокрутки и без смены
    /// фокуса; каретка — в `range.end`.
    ///
    /// # Errors
    ///
    /// [`EditError::InvalidRange`] — диапазон обратный, выходит за документ
    /// или начинается/кончается внутри UTF-8 символа; выделение не меняется.
    pub fn select_range(&mut self, range: Range<usize>) -> Result<(), EditError> {
        if self.text.get(range.clone()).is_none() {
            return Err(EditError::InvalidRange);
        }
        self.select_bytes_with(range, false);
        Ok(())
    }

    /// Прокрутить при следующем `show` так, чтобы строка `line` встала по
    /// `align`; каретка, выделение и фокус не меняются, горизонтальная
    /// прокрутка тоже. Строка за концом документа — последняя. Из
    /// нескольких вызовов до `show` действует последний;
    /// [`CodeEditor::goto`] после вызова его отменяет. Прокрутка плавная,
    /// как у прочей прокрутки egui (`Style::scroll_animation`).
    pub fn scroll_to_line(&mut self, line: usize, align: LineAlign) {
        self.pending_scroll = Some(ScrollRequest { line, align });
    }

    /// Показать строку, только если она видна не целиком:
    /// [`CodeEditor::scroll_to_line`] с [`LineAlign::IfNeeded`].
    pub fn reveal_line(&mut self, line: usize) {
        self.scroll_to_line(line, LineAlign::IfNeeded);
    }

    /// Видимые логические строки последнего `show` (как
    /// [`EditorGeometry::visible_lines`]); пусто до первого кадра и после
    /// смены документа.
    #[must_use]
    #[doc(alias = "first_visible_line")]
    pub fn visible_line_range(&self) -> Range<usize> {
        self.geometry.visible_lines()
    }

    /// Снимок геометрии видимых строк последнего `show`: hit-test
    /// ([`EditorGeometry::pos_to_offset`]) и прямоугольники символов для
    /// рисования поверх текста.
    #[must_use]
    pub fn geometry(&self) -> &EditorGeometry {
        &self.geometry
    }

    /// Строка и колонка (Unicode scalar) символа `char_index` документа.
    fn line_column(&self, char_index: usize) -> (usize, usize) {
        let line = self
            .line_chars
            .partition_point(|&start| start <= char_index)
            .saturating_sub(1);
        (line, char_index.saturating_sub(self.line_chars[line]))
    }

    /// Программная каретка: в TextEdit при следующем `show`; `reveal` —
    /// прокрутить к ней (в центр).
    fn navigate(&mut self, cursor: CCursorRange, reveal: bool) {
        self.cursor = cursor;
        self.pending_cursor = Some(cursor);
        self.reveal_cursor = reveal;
    }

    /// Индекс символа по строке/колонке с ограничением числом строк и
    /// длиной содержимого строки (без хвостовых `\r`/`\n`).
    fn clamped_char(&self, (line, column): (usize, usize)) -> usize {
        let line = line.min(self.line_count() - 1);
        let start = self.line_bytes[line];
        let end = self
            .line_bytes
            .get(line + 1)
            .copied()
            .unwrap_or(self.text.len());
        let count = self.text[start..end]
            .trim_end_matches(['\r', '\n'])
            .chars()
            .count();
        self.line_chars[line] + column.min(count)
    }

    /// Выделенный текст без копирования; пустая строка при пустом выделении.
    /// Стоимость пропорциональна длине строк выделения, а не документа.
    #[must_use]
    pub fn selected_text(&self) -> &str {
        let [a, b] = self.cursor.sorted_cursors();
        &self.text[self.char_byte(a.index.into())..self.char_byte(b.index.into())]
    }

    /// Доступна ли панель поиска: в однострочном поле её нет.
    pub(crate) fn search_available(&self) -> bool {
        self.config.search_enabled && !self.config.single_line
    }

    /// Обновить результаты поиска без кадра UI.
    pub fn refresh_search(&mut self) {
        self.search.refresh(&self.text, self.revision);
    }
    /// Перейти к следующему/предыдущему найденному диапазону с циклическим переходом.
    pub fn find_next(&mut self, backwards: bool) -> Option<Range<usize>> {
        self.refresh_search();
        let len = self.search.matches.len();
        if len == 0 {
            return None;
        }
        let index = match self.search.current {
            Some(i) if backwards => (i + len - 1) % len,
            Some(i) => (i + 1) % len,
            None if backwards => {
                let byte = self.char_byte(self.cursor.secondary.index.into());
                self.search
                    .matches
                    .partition_point(|r| r.end <= byte)
                    .checked_sub(1)
                    .unwrap_or(len - 1)
            }
            None => {
                let byte = self.char_byte(self.cursor.primary.index.into());
                self.search.matches.partition_point(|r| r.start < byte) % len
            }
        };
        self.search.current = Some(index);
        let range = self.search.matches[index].clone();
        self.select_bytes(range.clone());
        Some(range)
    }

    /// Заменить все совпадения одной undo-операцией при следующем `show`.
    /// В read-only ничего не меняет. Лимит отображаемых совпадений не влияет.
    /// Сверх [`EditorConfig::max_len`] не заменяет ничего и возвращает 0;
    /// отказ — в `edit_refused` следующего `show`.
    pub fn replace_all(&mut self) -> usize {
        if self.config.read_only {
            return 0;
        }
        let (text, count) = search::replace_all(
            &self.text,
            &self.search.query,
            &self.search.replacement,
            self.search.options,
        );
        if text != self.text {
            if self.exceeds_limit(text.len())
                || self.admitted_len(0..self.text.len(), &text, false).is_err()
            {
                self.edit_refused = true;
                return 0;
            }
            self.begin_edit();
            self.text = text;
            self.changed();
            self.goto(0, 0);
        }
        count
    }

    /// Заменить выбранное совпадение. Несовпадающее выделение сначала
    /// переходит к ближайшему результату; произвольный текст не удаляется.
    pub fn replace_current(&mut self) -> bool {
        if self.config.read_only {
            return false;
        }
        self.refresh_search();
        let [a, b] = self.cursor.sorted_cursors();
        let range = self.char_byte(a.index.into())..self.char_byte(b.index.into());
        if !self.search.matches.contains(&range) {
            self.find_next(false);
            return false;
        }
        if self.text[range.clone()] == self.search.replacement {
            return false;
        }
        if self
            .admitted_len(range.clone(), &self.search.replacement, false)
            .is_err()
        {
            self.edit_refused = true;
            return false;
        }
        if self.exceeds_limit(self.text.len() - range.len() + self.search.replacement.len()) {
            self.edit_refused = true;
            return false;
        }
        self.begin_edit();
        self.text
            .replace_range(range.clone(), &self.search.replacement);
        let end = range.start + self.search.replacement.len();
        self.changed();
        self.select_bytes(end..end);
        true
    }

    /// Правка до длины `len` нарушает предел: длиннее предела и длиннее
    /// текущего документа (укорачивать документ сверх предела можно).
    fn exceeds_limit(&self, len: usize) -> bool {
        self.config
            .max_len
            .is_some_and(|max| len > max && len > self.text.len())
    }
    /// Байтовое смещение символа `index`; за концом документа — его длина.
    /// Работает по индексу строк: стоимость пропорциональна длине строки.
    fn char_byte(&self, index: usize) -> usize {
        let line = self
            .line_chars
            .partition_point(|&start| start <= index)
            .saturating_sub(1);
        let start = self.line_bytes[line];
        self.text[start..]
            .char_indices()
            .nth(index - self.line_chars[line])
            .map_or(self.text.len(), |(offset, _)| start + offset)
    }
    fn select_bytes(&mut self, range: Range<usize>) {
        self.select_bytes_with(range, true);
    }
    fn select_bytes_with(&mut self, range: Range<usize>, reveal: bool) {
        let line = self
            .line_bytes
            .partition_point(|&start| start <= range.start)
            .saturating_sub(1);
        let a = self.line_chars[line]
            + self.text[self.line_bytes[line]..range.start]
                .chars()
                .count();
        let b = a + self.text[range].chars().count();
        self.navigate(CCursorRange::two(CCursor::new(a), CCursor::new(b)), reveal);
    }
    fn begin_edit(&mut self) {
        self.ensure_saved_copy();
        if self.pending_edit.is_none() {
            self.pending_edit = Some(Snapshot {
                text: self.text.clone(),
                cursor: self.cursor,
            });
        }
    }
    fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.modified = match &self.saved {
            Saved::Text(saved) => self.text != *saved,
            Saved::SameAsText => false,
        };
        self.index_lines();
        // Диапазоны хоста привязаны к байтам прежнего текста.
        self.clear_spans();
        self.layers.text_edited();
    }
    /// Перестроить индекс строк. Поиск `\n` и подсчёт символов идут по
    /// срезам (memchr и быстрый `chars().count()`), без декодирования каждого
    /// символа; ёмкость векторов переиспользуется.
    fn index_lines(&mut self) {
        self.line_bytes.clear();
        self.line_chars.clear();
        self.line_bytes.push(0);
        self.line_chars.push(0);
        let (mut byte, mut chars) = (0, 0);
        while let Some(newline) = self.text[byte..].find('\n') {
            let end = byte + newline + 1;
            chars += self.text[byte..end].chars().count();
            byte = end;
            self.line_bytes.push(byte);
            self.line_chars.push(chars);
        }
        self.total_chars = chars + self.text[byte..].chars().count();
    }
}
