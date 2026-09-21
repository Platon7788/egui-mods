//! Конфигурация виджета: раскладка колонок, слои раскраски, режим
//! правки, поиск, детект.

use smol_str::SmolStr;

/// Байт в строке.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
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
}

impl TextEncoding {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Ascii => "ASCII",
            Self::Latin1 => "Latin-1",
            Self::Utf8 => "UTF-8",
            Self::Utf16Le => "UTF-16LE",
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
pub enum OverviewMode {
    Off,
    #[default]
    Regions,
    Entropy,
    Both,
}

/// Формат копирования.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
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

/// Где стоит текстовая колонка.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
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
        }
    }
}

impl HexConfig {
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
