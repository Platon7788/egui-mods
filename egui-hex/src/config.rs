//! Конфигурация виджета: раскладка колонок, слои раскраски, режим
//! правки, поиск, детект.

use egui_mods_core::sanitize::{clamp_or, finite_or, positive_or};
use smol_str::SmolStr;

/// Байт в строке.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BytesPerRow {
    /// Максимум, кратный группе/юниту, помещающийся по ширине.
    #[default]
    Auto,
    /// Фиксировано: `unit..=256`, округляется вниз до кратного юниту.
    Fixed(u16),
}

impl BytesPerRow {
    /// Верхняя граница байтов в строке.
    pub const MAX: usize = 256;

    /// Нормализовать фиксированное значение под юнит и группу.
    #[must_use]
    pub fn normalize(n: usize, unit: Unit) -> usize {
        let u = unit.bytes();
        let n = n.clamp(u, Self::MAX);
        n - n % u
    }
}

/// Система счисления ячейки данных.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Radix {
    #[default]
    Hex,
    Dec,
    Oct,
    Bin,
}

impl Radix {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Hex => "hex",
            Self::Dec => "dec",
            Self::Oct => "oct",
            Self::Bin => "bin",
        }
    }
}

/// Юнит ячейки данных.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Unit {
    #[default]
    U8,
    U16,
    U32,
    U64,
}

impl Unit {
    #[inline]
    #[must_use]
    pub fn bytes(self) -> usize {
        match self {
            Self::U8 => 1,
            Self::U16 => 2,
            Self::U32 => 4,
            Self::U64 => 8,
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::U8 => "u8",
            Self::U16 => "u16",
            Self::U32 => "u32",
            Self::U64 => "u64",
        }
    }
}

/// Порядок байтов многобайтовых значений.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Endian {
    #[default]
    Little,
    Big,
}

impl Endian {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Little => "LE",
            Self::Big => "BE",
        }
    }
}

/// Кодировка текстовой колонки и текстового поиска.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum TextEncoding {
    /// Печатный ASCII, остальное — `.`.
    #[default]
    Ascii,
    /// ASCII + `0xA0..=0xFF` как U+00A0..U+00FF.
    Latin1,
    /// Символ в первой ячейке, продолжения — `·`.
    Utf8,
    /// 2 байта на код-юнит, суррогатные пары — 4.
    Utf16Le,
    /// Как `Utf16Le`, старший байт первым.
    Utf16Be,
}

impl TextEncoding {
    /// Все кодировки — для меню выбора.
    pub const ALL: [TextEncoding; 5] = [
        Self::Ascii,
        Self::Latin1,
        Self::Utf8,
        Self::Utf16Le,
        Self::Utf16Be,
    ];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Ascii => "ASCII",
            Self::Latin1 => "Latin-1",
            Self::Utf8 => "UTF-8",
            Self::Utf16Le => "UTF-16LE",
            Self::Utf16Be => "UTF-16BE",
        }
    }

    /// Порядок байтов UTF-16 (`None` — не UTF-16).
    #[must_use]
    pub fn utf16(self) -> Option<Endian> {
        match self {
            Self::Utf16Le => Some(Endian::Little),
            Self::Utf16Be => Some(Endian::Big),
            _ => None,
        }
    }

    /// Закодировать текст. Однобайтовые кодировки принимают символы
    /// `U+0000..=U+00FF` (байт = код); первый непредставимый символ —
    /// ошибка, а не молчаливая подмена на `?`.
    pub fn encode(self, text: &str) -> Result<Vec<u8>, char> {
        match self {
            Self::Utf8 => Ok(text.as_bytes().to_vec()),
            Self::Utf16Le => Ok(text.encode_utf16().flat_map(u16::to_le_bytes).collect()),
            Self::Utf16Be => Ok(text.encode_utf16().flat_map(u16::to_be_bytes).collect()),
            Self::Ascii | Self::Latin1 => text
                .chars()
                .map(|c| u8::try_from(u32::from(c)).map_err(|_| c))
                .collect(),
        }
    }

    /// Правка в текстовой колонке возможна только там, где символ = байт.
    #[must_use]
    pub fn editable(self) -> bool {
        matches!(self, Self::Ascii | Self::Latin1)
    }
}

/// Ширина адресной колонки.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum AddressWidth {
    /// По максимальному адресу, минимум 8 цифр.
    #[default]
    Auto,
    /// Фиксированное число hex-цифр (1..=16).
    Digits(u8),
    /// Скрыть адресную колонку вместе с её зазором и разделителем.
    Hidden,
}

impl AddressWidth {
    /// Число hex-цифр для `[base, base + len)`.
    #[must_use]
    pub fn digits(self, base: u64, len: u64) -> usize {
        match self {
            Self::Hidden => 0,
            Self::Digits(d) => usize::from(d.clamp(1, 16)),
            Self::Auto => {
                let max = base.saturating_add(len.saturating_sub(1));
                let bits = 64 - max.leading_zeros() as usize;
                bits.div_ceil(4).clamp(8, 16)
            }
        }
    }
}

/// Режим правки. По умолчанию `ReadOnly` (правка — opt-in).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum EditMode {
    /// Только просмотр: ни ввода, ни вставки, ни undo.
    #[default]
    ReadOnly,
    /// Вход по F2 / двойному клику, выход по Esc.
    Explicit,
    /// Любой hex-символ/печатный символ сразу правит.
    Direct,
}

/// Как показывать регионы.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum RegionStyle {
    /// Полоса фона цветом региона.
    #[default]
    Band,
    /// Цвет текста.
    Ink,
    Both,
}

/// Содержимое overview-полосы.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum OverviewMode {
    Off,
    #[default]
    Regions,
    Entropy,
    Both,
}

/// Формат копирования.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum CopyFormat {
    /// `4D 5A 90 00`
    #[default]
    HexSpaced,
    /// `4D5A9000`
    HexCompact,
    /// `{ 0x4D, 0x5A, 0x90, 0x00 }`
    CArray,
    /// `[0x4D, 0x5A, 0x90, 0x00]`
    RustArray,
    /// `b"MZ\x90\x00"`
    PythonBytes,
    Base64,
    /// Текст по кодировке колонки (непечатные — `.`).
    Text,
    /// `xxd`-подобный дамп с адресами и текстом.
    HexDump,
}

impl CopyFormat {
    pub const ALL: [CopyFormat; 8] = [
        Self::HexSpaced,
        Self::HexCompact,
        Self::CArray,
        Self::RustArray,
        Self::PythonBytes,
        Self::Base64,
        Self::Text,
        Self::HexDump,
    ];

    /// Подпись из набора текстов ([`HexLabels::copy_format`]).
    #[must_use]
    pub fn label_in(self, labels: &HexLabels) -> &str {
        labels.copy_format(self)
    }
}

/// Автодетект на видимом окне.
#[derive(Clone, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct DetectConfig {
    /// Строки печатного ASCII.
    pub strings: bool,
    /// Минимальная длина строки (символов).
    pub min_string_len: u8,
    /// Строки UTF-16LE (печатный ASCII через `00`).
    pub utf16: bool,
    /// Кандидаты-указатели: значения `pointer_size` байт по выравниванию
    /// `pointer_align`, попадающие в источник (или по хуку).
    pub pointers: bool,
    pub pointer_size: u8,
    pub pointer_align: u8,
    /// Энтропия строки — полоса в гаттере.
    pub entropy: bool,
}

impl Default for DetectConfig {
    fn default() -> Self {
        Self {
            strings: true,
            min_string_len: 5,
            utf16: true,
            pointers: true,
            pointer_size: 8,
            pointer_align: 4,
            entropy: false,
        }
    }
}

impl DetectConfig {
    /// Хоть один слой включён.
    #[must_use]
    pub fn any(&self) -> bool {
        self.strings || self.utf16 || self.pointers || self.entropy
    }
}

/// Параметры поиска.
#[derive(Clone, PartialEq, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct SearchConfig {
    /// Предел сохранённых совпадений; дальше — только счётчик.
    pub max_results: usize,
    /// Бюджет на кадр, мс.
    pub budget_ms: f32,
    /// Размер чанка чтения.
    pub chunk: usize,
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            max_results: 100_000,
            budget_ms: 4.0,
            chunk: 256 * 1024,
        }
    }
}

impl SearchConfig {
    /// Бюджет кадра для фоновых задач (поиск, энтропия overview).
    /// Не число/бесконечность/≤ 0 → умолчание 4 мс; иначе `0.1..=1000` мс.
    #[must_use]
    pub fn budget(&self) -> std::time::Duration {
        // Умолчание 4 мс лежит внутри диапазона — кламп его не меняет.
        let ms = positive_or(self.budget_ms, 4.0).clamp(0.1, 1000.0);
        std::time::Duration::from_secs_f32(ms / 1000.0)
    }
}

/// Где стоит текстовая колонка.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum TextAlign {
    /// Прижата к правому краю (как HxD / 010 Editor / IDA): при фиксированном
    /// `bytes_per_row` пустое место уходит между данными и текстом, а не
    /// зияет справа от текста.
    #[default]
    Right,
    /// Сразу за колонкой данных.
    Natural,
}

/// Подписи колонок в заголовке. Текст — дело потребителя (язык интерфейса,
/// сокращения); виджет только центрирует их над своими колонками.
#[derive(Clone, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct ColumnLabels {
    /// Над адресной колонкой.
    pub address: SmolStr,
    /// Над текстовой колонкой.
    pub text: SmolStr,
}

impl Default for ColumnLabels {
    fn default() -> Self {
        Self {
            address: SmolStr::new_static("Адрес"),
            text: SmolStr::new_static("Текст"),
        }
    }
}

impl ColumnLabels {
    /// Английские подписи (`Address` / `Text`).
    #[must_use]
    pub fn english() -> Self {
        Self {
            address: SmolStr::new_static("Address"),
            text: SmolStr::new_static("Text"),
        }
    }

    /// Свои подписи.
    #[must_use]
    pub fn new(address: impl Into<SmolStr>, text: impl Into<SmolStr>) -> Self {
        Self {
            address: address.into(),
            text: text.into(),
        }
    }
}

/// Тексты интерфейса виджета: заголовки окон, подписи, ошибки, подсказки.
/// Умолчание — русский ([`HexLabels::russian`]); [`HexLabels::english`] —
/// английский; любое поле можно заменить своим (язык интерфейса хоста).
///
/// Поля со `{…}` — шаблоны: виджет подставляет значения вместо
/// `{addr}`, `{base}`, `{lo}`, `{hi}`, `{n}`, `{offset}`, `{orig}`,
/// `{value}`, `{name}`, `{len}`, `{cursor}`, `{add}`, `{slot}`, `{kind}`,
/// `{label}`, `{start}`, `{end}` (см. описание поля). Ошибки перехода
/// ([`crate::GotoError::message`]), разбора образца ([`crate::PatternError::message`]),
/// заливки ([`crate::FillError::message`]) и подписи инспектора тоже здесь.
///
/// Структура `#[non_exhaustive]`: новые подписи добавляются без слома
/// потребителей, но литерал `HexLabels { .. }` и `..Default::default()` вне
/// крейта не собрать — берите `russian()`/`english()` и меняйте поля.
#[derive(Clone, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
#[non_exhaustive]
pub struct HexLabels {
    // ── Форматы копирования ──────────────────────────────────────────
    pub copy_hex_spaced: SmolStr,
    pub copy_hex_compact: SmolStr,
    pub copy_c_array: SmolStr,
    pub copy_rust_array: SmolStr,
    pub copy_python_bytes: SmolStr,
    pub copy_base64: SmolStr,
    pub copy_text: SmolStr,
    pub copy_hex_dump: SmolStr,
    // ── Заголовки окон ───────────────────────────────────────────────
    pub goto_title: SmolStr,
    pub search_title: SmolStr,
    pub copy_as_title: SmolStr,
    pub bookmarks_title: SmolStr,
    /// Подпись крестика для скринридера.
    pub close: SmolStr,
    /// Подсказка крестика.
    pub close_hover: SmolStr,
    // ── Переход ──────────────────────────────────────────────────────
    pub goto_help: SmolStr,
    /// `{addr}` — шестнадцатеричный адрес без `0x`.
    pub goto_out_of_range: SmolStr,
    /// `{addr}`, `{base}` — шестнадцатеричные, без `0x`.
    pub goto_below_base: SmolStr,
    // ── Поиск ────────────────────────────────────────────────────────
    pub search_mode_text: SmolStr,
    pub search_mode_int: SmolStr,
    pub search_ignore_case: SmolStr,
    /// `{n}` — ширина целого в байтах.
    pub search_width: SmolStr,
    pub search_hint_text: SmolStr,
    pub search_hint_int: SmolStr,
    pub search_in_selection: SmolStr,
    /// `{lo}`, `{hi}` — шестнадцатеричные, без `0x`.
    pub search_in_selection_range: SmolStr,
    pub search_backward: SmolStr,
    pub search_run: SmolStr,
    pub search_prev: SmolStr,
    pub search_next: SmolStr,
    pub search_reset: SmolStr,
    /// `{n}` — число сохранённых совпадений.
    pub search_saved: SmolStr,
    pub search_stale: SmolStr,
    pub search_help: SmolStr,
    // ── Закладки ─────────────────────────────────────────────────────
    /// `{add}` — сочетание «добавить закладку», `{slot}` — сочетание
    /// слотов (по клавиатурной раскладке виджета).
    pub bookmarks_empty: SmolStr,
    /// Крестик строки списка: подсказка и подпись для скринридера.
    pub bookmark_remove: SmolStr,
    pub bookmarks_help: SmolStr,
    // ── Подсказка при наведении ──────────────────────────────────────
    /// `{offset}` — шестнадцатеричное смещение без `0x`.
    pub tip_offset: SmolStr,
    pub tip_unavailable: SmolStr,
    /// `{orig}` — оригинальный байт, две hex-цифры.
    pub tip_patch: SmolStr,
    /// `{n}` — длина в байтах.
    pub tip_ascii_string: SmolStr,
    /// `{n}` — число символов.
    pub tip_utf16_string: SmolStr,
    /// `{value}` — шестнадцатеричное значение, `{name}` — имя (с отступом
    /// или пусто).
    pub tip_pointer: SmolStr,
    /// `{kind}`, `{label}`, `{start}`, `{end}` — вид, имя, границы региона.
    pub tip_region: SmolStr,
    // ── Категории байтов и виды регионов ─────────────────────────────
    pub cat_zero: SmolStr,
    pub cat_control: SmolStr,
    pub cat_printable: SmolStr,
    pub cat_high: SmolStr,
    pub cat_ff: SmolStr,
    pub kind_section: SmolStr,
    pub kind_function: SmolStr,
    pub kind_string: SmolStr,
    pub kind_struct: SmolStr,
    pub kind_field: SmolStr,
    pub kind_import: SmolStr,
    pub kind_export: SmolStr,
    pub kind_data: SmolStr,
    pub kind_custom: SmolStr,
    // ── Прочее ───────────────────────────────────────────────────────
    /// Строка-разделитель режима `collapse_holes`: `{n}` — размер пропуска
    /// в байтах (десятичный, с единицами), `{lo}`, `{hi}` — границы
    /// пропуска, шестнадцатеричные без `0x`, `{size}` — размер в hex.
    pub gap_row: SmolStr,
    /// Описание виджета для скринридера: `{len}` — байт, `{cursor}` —
    /// адрес курсора hex без `0x`.
    pub a11y_summary: SmolStr,
    pub a11y_editing: SmolStr,
    // ── Ошибки перехода (`GotoError::message`) ─────────────────────────────
    pub goto_err_empty: SmolStr,
    pub goto_err_no_number_after_sign: SmolStr,
    /// `{tok}` — лишний токен.
    pub goto_err_extra: SmolStr,
    pub goto_err_negative: SmolStr,
    pub goto_err_overflow64: SmolStr,
    pub goto_err_expr_overflow: SmolStr,
    pub goto_err_truncated: SmolStr,
    pub goto_err_no_close: SmolStr,
    /// `{tok}` — токен на месте числа.
    pub goto_err_expected_number: SmolStr,
    /// `{name}` — переменная (`$start`/`$end`).
    pub goto_err_no_selection: SmolStr,
    /// `{name}` — переменная.
    pub goto_err_unknown_var: SmolStr,
    /// `{name}` — слово.
    pub goto_err_unknown_name: SmolStr,
    // ── Ошибки образца поиска (`PatternError::message`) ──────────────
    pub pat_err_len_mismatch: SmolStr,
    /// `{max}` — предел в байтах.
    pub pat_err_too_large: SmolStr,
    pub pat_err_odd_hex: SmolStr,
    /// `{c}` — символ.
    pub pat_err_not_hex: SmolStr,
    pub pat_err_empty: SmolStr,
    pub pat_err_only_masks: SmolStr,
    pub pat_err_empty_text: SmolStr,
    /// `{c}` — символ, `{enc}` — кодировка.
    pub pat_err_unrepresentable: SmolStr,
    /// `{width}` — ширина.
    pub pat_err_width: SmolStr,
    /// `{value}`, `{n}` — значение и ширина в байтах.
    pub pat_err_value_range: SmolStr,
    // ── Ошибки заливки (`FillError::message`) ────────────────────────
    pub fill_err_empty: SmolStr,
    pub fill_err_out_of_source: SmolStr,
    /// `{len}`, `{limit}` — байт.
    pub fill_err_too_large: SmolStr,
    // ── Копирование ──────────────────────────────────────────────────
    /// Отказ: в выделении есть дырки, а формат не умеет «неизвестный байт».
    pub copy_err_holes: SmolStr,
    // ── Инспектор (`hex_inspector`) ──────────────────────────────────
    pub inspector_empty: SmolStr,
    pub inspector_click_copy: SmolStr,
    pub inspector_char: SmolStr,
    pub inspector_pointer: SmolStr,
    pub inspector_follow: SmolStr,
    pub inspector_dos_datetime: SmolStr,
    /// `{v}` — значение, `{n}` — длина кодировки в байтах.
    pub inspector_leb: SmolStr,
    /// `{lo}`, `{hi}` — адреса hex без `0x`, `{n}` — байт.
    pub inspector_selection: SmolStr,
    pub inspector_sum: SmolStr,
    pub inspector_entropy: SmolStr,
    /// `{v}` — энтропия.
    pub inspector_entropy_value: SmolStr,
    pub inspector_summary_cap: SmolStr,
    /// Поколение подписей: наборы `russian()`/`english()` различаются им,
    /// а потребитель, меняющий поля **на месте**, увеличивает его сам —
    /// по нему виджет сбрасывает кэш подсказки при наведении.
    pub revision: u64,
}

impl Default for HexLabels {
    fn default() -> Self {
        Self::russian()
    }
}

impl HexLabels {
    fn build(ru: bool) -> Self {
        let t = |r: &str, e: &str| SmolStr::new(if ru { r } else { e });
        Self {
            copy_hex_spaced: t("Hex через пробел", "Hex, spaced"),
            copy_hex_compact: t("Hex слитно", "Hex, compact"),
            copy_c_array: t("Массив C", "C array"),
            copy_rust_array: t("Массив Rust", "Rust array"),
            copy_python_bytes: t("Python bytes", "Python bytes"),
            copy_base64: t("Base64", "Base64"),
            copy_text: t("Текст", "Text"),
            copy_hex_dump: t("Hex-дамп", "Hex dump"),
            goto_title: t("Перейти к адресу", "Go to address"),
            search_title: t("Поиск", "Search"),
            copy_as_title: t("Копировать как", "Copy as"),
            bookmarks_title: t("Закладки", "Bookmarks"),
            close: t("Закрыть", "Close"),
            close_hover: t("Закрыть (Esc)", "Close (Esc)"),
            goto_help: t(
                "Enter — перейти, Esc — закрыть. Числа — hex, `#123` — десятичное; \
                 `+ - *`, скобки, `$` — курсор, `$start`/`$end` — выделение.",
                "Enter to go, Esc to close. Numbers are hex, `#123` is decimal; \
                 `+ - *`, parentheses, `$` is the cursor, `$start`/`$end` the selection.",
            ),
            goto_out_of_range: t(
                "адрес 0x{addr} вне источника",
                "address 0x{addr} is outside the source",
            ),
            goto_below_base: t(
                "адрес 0x{addr} ниже базы 0x{base}",
                "address 0x{addr} is below the base 0x{base}",
            ),
            search_mode_text: t("Текст", "Text"),
            search_mode_int: t("Целое", "Integer"),
            search_ignore_case: t("без регистра", "ignore case"),
            search_width: t("{n} байт", "{n} bytes"),
            search_hint_text: t("строка", "string"),
            search_hint_int: t("число: 1234 · -1 · 0x1F", "number: 1234 · -1 · 0x1F"),
            search_in_selection: t("в выделении", "in selection"),
            search_in_selection_range: t(
                "в выделении 0x{lo}..0x{hi}",
                "in selection 0x{lo}..0x{hi}",
            ),
            search_backward: t("назад", "backward"),
            search_run: t("Найти", "Find"),
            search_prev: t("Предыдущее", "Previous"),
            search_next: t("Следующее", "Next"),
            search_reset: t("Сброс", "Reset"),
            search_saved: t("(сохранено {n})", "({n} kept)"),
            search_stale: t("устарели", "stale"),
            search_help: t(
                "Enter — найти / далее, F3 · Shift+F3 — по совпадениям, Esc — закрыть",
                "Enter to find / next, F3 · Shift+F3 to step, Esc to close",
            ),
            bookmark_remove: t("Удалить закладку", "Remove bookmark"),
            bookmarks_empty: t(
                "Пусто. {add} — добавить, {slot} — слот.",
                "Empty. {add} to add, {slot} for a slot.",
            ),
            bookmarks_help: t(
                "Клик — перейти, × — удалить, Esc — закрыть",
                "Click to go, × to remove, Esc to close",
            ),
            tip_offset: t("(смещение 0x{offset})", "(offset 0x{offset})"),
            tip_unavailable: t("недоступно (дырка источника)", "unavailable (source hole)"),
            tip_patch: t("патч: было 0x{orig}", "patch: was 0x{orig}"),
            tip_ascii_string: t("строка ASCII, {n} байт", "ASCII string, {n} bytes"),
            tip_utf16_string: t(
                "строка UTF-16LE, {n} символов",
                "UTF-16LE string, {n} chars",
            ),
            tip_pointer: t("указатель на 0x{value}{name}", "pointer to 0x{value}{name}"),
            tip_region: t(
                "{kind}: {label}  [0x{start}..0x{end})",
                "{kind}: {label}  [0x{start}..0x{end})",
            ),
            cat_zero: t("ноль", "zero"),
            cat_control: t("управляющий", "control"),
            cat_printable: t("печатный", "printable"),
            cat_high: t("верхняя половина", "high half"),
            cat_ff: t("0xFF", "0xFF"),
            kind_section: t("секция", "section"),
            kind_function: t("функция", "function"),
            kind_string: t("строка", "string"),
            kind_struct: t("структура", "struct"),
            kind_field: t("поле", "field"),
            kind_import: t("импорт", "import"),
            kind_export: t("экспорт", "export"),
            kind_data: t("данные", "data"),
            kind_custom: t("регион", "region"),
            gap_row: t(
                "пропуск {n} (0x{size}) · 0x{lo}..0x{hi}",
                "gap {n} (0x{size}) · 0x{lo}..0x{hi}",
            ),
            a11y_summary: t(
                "Hex-просмотр, {len} байт, курсор 0x{cursor}",
                "Hex view, {len} bytes, cursor 0x{cursor}",
            ),
            a11y_editing: t(", правка", ", editing"),
            goto_err_empty: t("введите адрес", "enter an address"),
            goto_err_no_number_after_sign: t("нет числа после знака", "no number after the sign"),
            goto_err_extra: t(
                "лишнее «{tok}» в выражении",
                "unexpected “{tok}” in the expression",
            ),
            goto_err_negative: t("адрес меньше нуля", "address is below zero"),
            goto_err_overflow64: t("адрес больше 2⁶⁴", "address exceeds 2⁶⁴"),
            goto_err_expr_overflow: t("переполнение в выражении", "overflow in the expression"),
            goto_err_truncated: t("выражение оборвано", "the expression is cut off"),
            goto_err_no_close: t("нет закрывающей скобки", "missing closing parenthesis"),
            goto_err_expected_number: t(
                "ожидалось число, а не «{tok}»",
                "expected a number, not “{tok}”",
            ),
            goto_err_no_selection: t("«{name}»: нет выделения", "“{name}”: no selection"),
            goto_err_unknown_var: t(
                "неизвестная переменная «{name}» ($, $start, $end, $base)",
                "unknown variable “{name}” ($, $start, $end, $base)",
            ),
            goto_err_unknown_name: t(
                "неизвестное имя или число «{name}»",
                "unknown name or number “{name}”",
            ),
            pat_err_len_mismatch: t(
                "длины bytes и mask образца различаются",
                "pattern bytes and mask differ in length",
            ),
            pat_err_too_large: t(
                "образец превышает {max} байт",
                "pattern exceeds {max} bytes",
            ),
            pat_err_odd_hex: t(
                "нечётное число символов в hex-токене",
                "odd number of characters in a hex token",
            ),
            pat_err_not_hex: t("не hex-символ «{c}»", "not a hex character “{c}”"),
            pat_err_empty: t("пустой образец", "empty pattern"),
            pat_err_only_masks: t("образец из одних масок", "pattern made of wildcards only"),
            pat_err_empty_text: t("пустая строка", "empty string"),
            pat_err_unrepresentable: t(
                "символ «{c}» не представим в {enc}",
                "character “{c}” is not representable in {enc}",
            ),
            pat_err_width: t(
                "ширина {width} не поддерживается",
                "width {width} is not supported",
            ),
            pat_err_value_range: t(
                "значение {value} не помещается в {n} байт",
                "value {value} does not fit in {n} bytes",
            ),
            fill_err_empty: t("пустой образец", "empty pattern"),
            fill_err_out_of_source: t("диапазон вне источника", "range is outside the source"),
            fill_err_too_large: t(
                "диапазон {len} байт больше предела {limit}",
                "range of {len} bytes exceeds the limit {limit}",
            ),
            copy_err_holes: t(
                "в выделении есть недоступные байты (дырки): этот формат их не передаёт",
                "the selection contains unreadable bytes (holes): this format cannot carry them",
            ),
            inspector_empty: t("Источник пуст", "The source is empty"),
            inspector_click_copy: t("Клик — копировать", "Click to copy"),
            inspector_char: t("символ", "char"),
            inspector_pointer: t("указатель", "pointer"),
            inspector_follow: t("Перейти", "Go to"),
            inspector_dos_datetime: t("DOS дата/время", "DOS date/time"),
            inspector_leb: t("{v}  ({n} байт)", "{v}  ({n} bytes)"),
            inspector_selection: t(
                "Выделение 0x{lo}..0x{hi}  ({n} байт)",
                "Selection 0x{lo}..0x{hi}  ({n} bytes)",
            ),
            inspector_sum: t("сумма", "sum"),
            inspector_entropy: t("энтропия", "entropy"),
            inspector_entropy_value: t("{v} бит/байт", "{v} bits/byte"),
            inspector_summary_cap: t(
                "CRC/энтропия — только для выделений до 1 МиБ",
                "CRC/entropy only for selections up to 1 MiB",
            ),
            revision: u64::from(!ru),
        }
    }

    /// Русские тексты (умолчание).
    #[must_use]
    pub fn russian() -> Self {
        Self::build(true)
    }

    /// Английские тексты.
    #[must_use]
    pub fn english() -> Self {
        Self::build(false)
    }

    /// Отпечаток подписей подсказки при наведении: `revision` и сами строки
    /// `tip_*`, `cat_*`, `kind_*` — ключ кэша подсказки. Замена подписей
    /// на месте без увеличения `revision` тоже замечается.
    #[must_use]
    pub(crate) fn tooltip_fingerprint(&self) -> u64 {
        use std::hash::{BuildHasher, Hash, Hasher};
        let mut h = foldhash::fast::FixedState::with_seed(0x54_50).build_hasher();
        self.revision.hash(&mut h);
        for s in [
            &self.tip_offset,
            &self.tip_unavailable,
            &self.tip_patch,
            &self.tip_ascii_string,
            &self.tip_utf16_string,
            &self.tip_pointer,
            &self.tip_region,
            &self.cat_zero,
            &self.cat_control,
            &self.cat_printable,
            &self.cat_high,
            &self.cat_ff,
            &self.kind_section,
            &self.kind_function,
            &self.kind_string,
            &self.kind_struct,
            &self.kind_field,
            &self.kind_import,
            &self.kind_export,
            &self.kind_data,
            &self.kind_custom,
        ] {
            s.as_str().hash(&mut h);
        }
        h.finish()
    }

    /// Подпись формата копирования.
    #[must_use]
    pub fn copy_format(&self, f: CopyFormat) -> &str {
        match f {
            CopyFormat::HexSpaced => &self.copy_hex_spaced,
            CopyFormat::HexCompact => &self.copy_hex_compact,
            CopyFormat::CArray => &self.copy_c_array,
            CopyFormat::RustArray => &self.copy_rust_array,
            CopyFormat::PythonBytes => &self.copy_python_bytes,
            CopyFormat::Base64 => &self.copy_base64,
            CopyFormat::Text => &self.copy_text,
            CopyFormat::HexDump => &self.copy_hex_dump,
        }
    }

    /// Подпись категории байта.
    #[must_use]
    pub fn category(&self, c: crate::theme::ByteCategory) -> &str {
        use crate::theme::ByteCategory as C;
        match c {
            C::Zero => &self.cat_zero,
            C::Control => &self.cat_control,
            C::Printable => &self.cat_printable,
            C::High => &self.cat_high,
            C::Ff => &self.cat_ff,
        }
    }

    /// Подпись вида региона.
    #[must_use]
    pub fn region_kind(&self, k: crate::regions::RegionKind) -> &str {
        use crate::regions::RegionKind as K;
        match k {
            K::Section => &self.kind_section,
            K::Function => &self.kind_function,
            K::String => &self.kind_string,
            K::Struct => &self.kind_struct,
            K::Field => &self.kind_field,
            K::Import => &self.kind_import,
            K::Export => &self.kind_export,
            K::Data => &self.kind_data,
            K::Custom(_) => &self.kind_custom,
        }
    }
}

/// Подстановка `{ключ}` в шаблон. Неизвестные ключи остаются как есть.
#[must_use]
pub(crate) fn fill(template: &str, args: &[(&str, &str)]) -> String {
    // Один проход: подставленное значение заново не разбирается.
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let hit = tail.find('}').and_then(|j| {
            let key = &tail[1..j];
            args.iter().find(|(k, _)| *k == key).map(|(_, v)| (j, *v))
        });
        if let Some((j, v)) = hit {
            out.push_str(v);
            rest = &tail[j + 1..];
        } else {
            out.push('{');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Конфигурация виджета.
#[derive(Clone, PartialEq, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct HexConfig {
    pub bytes_per_row: BytesPerRow,
    /// Байт в группе (доп. пробел после группы). 0 — без групп.
    pub group_bytes: u8,
    pub radix: Radix,
    pub unit: Unit,
    pub endian: Endian,
    pub text_column: bool,
    /// Положение текстовой колонки.
    pub text_align: TextAlign,
    pub text_encoding: TextEncoding,
    pub uppercase: bool,
    pub address_width: AddressWidth,
    pub header: bool,
    /// Подписи колонок в заголовке.
    pub labels: ColumnLabels,
    /// Тексты окон, ошибок и подсказок (язык интерфейса).
    pub texts: HexLabels,
    pub dividers: bool,
    /// Пунктирные направляющие между группами.
    pub group_dividers: bool,
    /// Раскраска по категории байта.
    pub categories: bool,
    /// `00` приглушённо.
    pub dim_zeros: bool,
    pub regions: RegionStyle,
    pub detect: DetectConfig,
    pub edit: EditMode,
    pub overview: OverviewMode,
    pub overview_width: f32,
    pub search: SearchConfig,
    pub font_size: f32,
    /// Ctrl+wheel — масштаб шрифта.
    pub font_zoom: bool,
    /// Брать фокус при наведении (если никто не в фокусе / не текстовое поле).
    pub auto_focus: bool,
    pub smooth_scroll: bool,
    /// Рисовать строки только целиком: внутренняя позиция остаётся дробной
    /// (плавное колесо), но кадр рисуется от округлённой строки — верхняя
    /// строка не обрезается, как в HxD/010/IDA.
    pub snap_scroll: bool,
    pub flash_on_goto: bool,
    /// Гаттер: закладки + энтропия.
    pub gutter: bool,
    /// Курсор/hover зеркалятся в обеих колонках.
    pub link_columns: bool,
    /// Подсвечивать вхождения выделения (≤ 64 байт) в окне.
    pub highlight_selection: bool,
    pub copy_format: CopyFormat,
    /// Enter на детектированном указателе — событие `follow`.
    pub enter_follows_pointer: bool,
    /// Глубина undo: применяется к [`crate::HexState`] на каждом кадре,
    /// уменьшение отбрасывает самые старые записи.
    pub undo_depth: usize,
    /// Лимит памяти undo (байт значений правок), применяется как
    /// `undo_depth`. Самая свежая запись остаётся даже больше лимита.
    pub undo_bytes: usize,
    /// Предел копирования в буфер (байт источника). Больше — копируется
    /// начало, событие [`crate::HexEvents::copy_truncated`].
    pub copy_limit: u64,
    /// Предел вставки (байт после разбора). Больше — вставка отклоняется
    /// целиком, событие [`crate::HexEvents::paste_rejected`].
    pub paste_limit: usize,
    /// При смене `HexSource::version()` обновлять оригиналы патчей по
    /// новому содержимому (живая память): байты, совпавшие с новым
    /// значением, перестают быть патчами. Выключено — оригиналы остаются
    /// снимком момента правки (см. [`crate::HexState::refresh_originals`]).
    pub refresh_originals: bool,
    /// Сжать дырки (opt-in): строки только по читаемым отрезкам источника,
    /// между ними — строка-разделитель с размером пропуска; адреса
    /// настоящие. Границы читаемого берутся из [`crate::HexSource::next_readable`]
    /// и [`crate::HexSource::readable_end`]; источник без `readable_end`
    /// считается сплошным (сжатие ничего не меняет).
    pub collapse_holes: bool,
    /// Задержка подсказки при наведении на ячейку, секунды (как у
    /// листинга и графа). Смена ячейки сразу после показанной подсказки —
    /// без задержки («grace time» egui). Читается через
    /// [`HexConfig::tooltip_delay_secs`].
    pub tooltip_delay: f32,
}

impl Default for HexConfig {
    fn default() -> Self {
        Self {
            bytes_per_row: BytesPerRow::Auto,
            group_bytes: 4,
            radix: Radix::Hex,
            unit: Unit::U8,
            endian: Endian::Little,
            text_column: true,
            text_align: TextAlign::Right,
            text_encoding: TextEncoding::Ascii,
            uppercase: true,
            address_width: AddressWidth::Auto,
            header: true,
            labels: ColumnLabels::default(),
            texts: HexLabels::default(),
            dividers: true,
            group_dividers: false,
            categories: true,
            dim_zeros: true,
            regions: RegionStyle::Band,
            detect: DetectConfig::default(),
            edit: EditMode::ReadOnly,
            overview: OverviewMode::Regions,
            overview_width: 28.0,
            search: SearchConfig::default(),
            font_size: 13.0,
            font_zoom: true,
            auto_focus: true,
            smooth_scroll: true,
            snap_scroll: true,
            flash_on_goto: true,
            gutter: true,
            link_columns: true,
            highlight_selection: true,
            copy_format: CopyFormat::HexSpaced,
            enter_follows_pointer: true,
            undo_depth: 256,
            undo_bytes: crate::undo::DEFAULT_UNDO_BYTES,
            copy_limit: 4 * 1024 * 1024,
            paste_limit: 16 * 1024 * 1024,
            refresh_originals: false,
            collapse_holes: false,
            tooltip_delay: 0.4,
        }
    }
}

/// Размер шрифта в допустимых границах; не число/бесконечность — `fallback`.
#[must_use]
pub(crate) fn sanitize_font(px: f32, fallback: f32) -> f32 {
    use crate::layout::{FONT_MAX, FONT_MIN};
    // Запасной `fallback` сам может быть не числом — тогда 13 px.
    let px = finite_or(px, finite_or(fallback, 13.0));
    px.clamp(FONT_MIN, FONT_MAX)
}

impl HexConfig {
    /// `font_size`, очищенный от NaN/∞ и зажатый в `FONT_MIN..=FONT_MAX`.
    #[must_use]
    pub fn font_size_px(&self) -> f32 {
        sanitize_font(self.font_size, 13.0)
    }

    /// Ширина overview-полосы: не число/бесконечность — 28 px; иначе
    /// `8..=512` px.
    #[must_use]
    pub fn overview_width_px(&self) -> f32 {
        clamp_or(self.overview_width, 8.0, 512.0, 28.0)
    }

    /// Задержка подсказки: не число/бесконечность — 0,4 с; иначе `0..=60` с.
    #[must_use]
    pub fn tooltip_delay_secs(&self) -> f32 {
        clamp_or(self.tooltip_delay, 0.0, 60.0, 0.4)
    }

    /// Правка данных возможна только в `Hex/u8`.
    #[must_use]
    pub fn data_editable(&self) -> bool {
        self.edit != EditMode::ReadOnly && self.radix == Radix::Hex && self.unit == Unit::U8
    }

    /// Правка текста — только при однобайтовой кодировке.
    #[must_use]
    pub fn text_editable(&self) -> bool {
        self.edit != EditMode::ReadOnly && self.text_column && self.text_encoding.editable()
    }
}

/// Ширина ячейки данных в символах.
#[must_use]
pub fn cell_chars(radix: Radix, unit: Unit) -> usize {
    match (radix, unit) {
        (Radix::Hex, u) => u.bytes() * 2,
        (Radix::Bin, u) => u.bytes() * 8,
        (Radix::Dec, Unit::U8) => 3,
        (Radix::Dec, Unit::U16) => 5,
        (Radix::Dec, Unit::U32) => 10,
        (Radix::Dec, Unit::U64) => 20,
        (Radix::Oct, Unit::U8) => 3,
        (Radix::Oct, Unit::U16) => 6,
        (Radix::Oct, Unit::U32) => 11,
        (Radix::Oct, Unit::U64) => 22,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_chars_table() {
        assert_eq!(cell_chars(Radix::Hex, Unit::U8), 2);
        assert_eq!(cell_chars(Radix::Hex, Unit::U64), 16);
        assert_eq!(cell_chars(Radix::Dec, Unit::U8), 3);
        assert_eq!(cell_chars(Radix::Dec, Unit::U64), 20);
        assert_eq!(cell_chars(Radix::Oct, Unit::U32), 11);
        assert_eq!(cell_chars(Radix::Bin, Unit::U16), 16);
        // Максимумы влезают: u64 dec = 18446744073709551615 (20), oct = 22 цифры.
        assert_eq!(format!("{:o}", u64::MAX).len(), 22);
    }

    #[test]
    fn bpr_normalize() {
        assert_eq!(BytesPerRow::normalize(0, Unit::U8), 1);
        assert_eq!(BytesPerRow::normalize(15, Unit::U32), 12);
        assert_eq!(BytesPerRow::normalize(1000, Unit::U8), 256);
        assert_eq!(BytesPerRow::normalize(3, Unit::U64), 8);
    }

    #[test]
    fn address_digits() {
        assert_eq!(AddressWidth::Hidden.digits(u64::MAX, u64::MAX), 0);
        assert_eq!(AddressWidth::Auto.digits(0, 0x1000), 8);
        assert_eq!(AddressWidth::Auto.digits(0, 0), 8);
        assert_eq!(AddressWidth::Auto.digits(0x1_0000_0000, 16), 9);
        assert_eq!(AddressWidth::Auto.digits(0x7FF6_0000_0000, 0x10000), 12);
        assert_eq!(AddressWidth::Auto.digits(u64::MAX - 1, 2), 16);
        assert_eq!(AddressWidth::Digits(0).digits(0, 0), 1);
        assert_eq!(AddressWidth::Digits(40).digits(0, 0), 16);
    }

    #[test]
    fn non_finite_floats_are_sanitized_at_entry() {
        let mut c = HexConfig::default();
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            c.font_size = bad;
            let f = c.font_size_px();
            assert!(f.is_finite() && (9.0..=24.0).contains(&f), "{bad} → {f}");
            c.overview_width = bad;
            assert_eq!(c.overview_width_px(), 28.0);
            c.search.budget_ms = bad;
            assert_eq!(c.search.budget(), std::time::Duration::from_millis(4));
        }
        c.search.budget_ms = -5.0;
        assert_eq!(c.search.budget(), std::time::Duration::from_millis(4));
        c.search.budget_ms = 1e9;
        assert_eq!(c.search.budget(), std::time::Duration::from_secs(1));
        c.font_size = 100.0;
        assert_eq!(c.font_size_px(), 24.0);
        assert_eq!(sanitize_font(f32::NAN, f32::NAN), 13.0);
    }

    #[test]
    fn text_encoding_rejects_unrepresentable_chars() {
        assert_eq!(TextEncoding::Ascii.encode("Hé"), Ok(vec![b'H', 0xE9]));
        assert_eq!(TextEncoding::Latin1.encode("aЖ"), Err('Ж'));
        assert_eq!(TextEncoding::Utf16Be.encode("A"), Ok(vec![0, b'A']));
        assert_eq!(TextEncoding::Utf16Le.encode("A"), Ok(vec![b'A', 0]));
        assert_eq!(TextEncoding::Utf8.encode("Ж"), Ok("Ж".as_bytes().to_vec()));
        assert_eq!(TextEncoding::Utf16Be.utf16(), Some(Endian::Big));
        assert_eq!(TextEncoding::Latin1.utf16(), None);
        assert!(!TextEncoding::Utf16Be.editable());
    }

    #[cfg(feature = "serde")]
    #[test]
    fn config_round_trips_through_serde_and_tolerates_missing_fields() {
        let mut c = HexConfig::default();
        c.bytes_per_row = BytesPerRow::Fixed(24);
        c.text_encoding = TextEncoding::Utf16Be;
        c.labels = ColumnLabels::english();
        c.address_width = AddressWidth::Digits(12);
        let s = serde_json::to_string(&c).unwrap();
        let back: HexConfig = serde_json::from_str(&s).unwrap();
        assert_eq!(back, c);
        // Старый файл без новых полей — умолчания.
        let partial: HexConfig = serde_json::from_str(r#"{"group_bytes": 8}"#).unwrap();
        assert_eq!(partial.group_bytes, 8);
        assert_eq!(partial.paste_limit, HexConfig::default().paste_limit);
    }

    #[test]
    fn editability() {
        let mut c = HexConfig::default();
        assert!(!c.data_editable(), "по умолчанию — ReadOnly");
        c.edit = EditMode::Explicit;
        assert!(c.data_editable());
        assert!(c.text_editable());
        c.radix = Radix::Dec;
        assert!(!c.data_editable());
        c.radix = Radix::Hex;
        c.text_encoding = TextEncoding::Utf8;
        assert!(!c.text_editable());
        c.edit = EditMode::ReadOnly;
        assert!(!c.data_editable());
    }
}
