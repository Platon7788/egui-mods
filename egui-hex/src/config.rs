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
}

impl AddressWidth {
    /// Число hex-цифр для `[base, base + len)`.
    #[must_use]
    pub fn digits(self, base: u64, len: u64) -> usize {
        match self {
            Self::Digits(d) => usize::from(d.clamp(1, 16)),
            Self::Auto => {
                let max = base.saturating_add(len.saturating_sub(1));
                let bits = 64 - max.leading_zeros() as usize;
                bits.div_ceil(4).clamp(8, 16)
            }
        }
    }
}

/// Режим правки.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum EditMode {
    ReadOnly,
    /// Вход по F2 / двойному клику, выход по Esc.
    #[default]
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

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::HexSpaced => "Hex через пробел",
            Self::HexCompact => "Hex слитно",
            Self::CArray => "Массив C",
            Self::RustArray => "Массив Rust",
            Self::PythonBytes => "Python bytes",
            Self::Base64 => "Base64",
            Self::Text => "Текст",
            Self::HexDump => "Hex-дамп",
        }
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
            dividers: true,
            group_dividers: false,
            categories: true,
            dim_zeros: true,
            regions: RegionStyle::Band,
            detect: DetectConfig::default(),
            edit: EditMode::Explicit,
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
