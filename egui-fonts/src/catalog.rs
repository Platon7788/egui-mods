//! Статический каталог встроенных шрифтов: таблица `FontInfo` с байтами
//! `include_bytes!` под `cfg(feature)`. Выключенная фича не оставляет в
//! бинарнике ни байта шрифта; без фич каталог пуст.

use std::fmt;

/// Начертание файла шрифта. В egui вес — отдельное семейство, а не свойство
/// шрифта, поэтому не-Regular начертания доступны как именованные семейства
/// ([`ui_family`](crate::ui_family), [`mono_family`](crate::mono_family)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Style {
    /// Обычное начертание.
    Regular,
    /// Средний вес.
    Medium,
    /// Жирное.
    Bold,
    /// Курсив.
    Italic,
}

impl Style {
    /// Короткое имя для имён семейств и шрифтов.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Regular => "regular",
            Self::Medium => "medium",
            Self::Bold => "bold",
            Self::Italic => "italic",
        }
    }
}

/// Группа каталога.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Kind {
    /// Пропорциональный шрифт интерфейса.
    Ui,
    /// Моноширинный.
    Mono,
    /// Письменность (Noto Sans «письмо»).
    Script,
    /// CJK-регион (подмножество).
    Cjk,
    /// Символы, математика, значки разработчика.
    Symbols,
    /// Emoji (монохромный или цветной).
    Emoji,
}

/// Один встроенный файл шрифта.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct FontFile {
    /// Путь внутри `assets/`.
    pub name: &'static str,
    /// Начертание.
    pub style: Style,
    /// Байты файла.
    pub data: &'static [u8],
}

impl fmt::Debug for FontFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FontFile")
            .field("name", &self.name)
            .field("style", &self.style)
            .field("bytes", &self.data.len())
            .finish()
    }
}

/// Запись каталога: шрифт, чья cargo-фича включена.
#[derive(Debug)]
#[non_exhaustive]
pub struct FontInfo {
    /// Идентификатор = имя cargo-фичи (`"ui-inter"`).
    pub id: &'static str,
    /// Семейство (`"Inter"`).
    pub family: &'static str,
    /// Группа.
    pub kind: Kind,
    /// Письменности, которые шрифт закрывает (по основному назначению).
    pub scripts: &'static [&'static str],
    /// Лицензия шрифта (выражение SPDX: `OFL-1.1`, `MIT AND OFL-1.1`); тексты —
    /// `assets/<каталог>/LICENSE*`.
    pub license: &'static str,
    /// Сумма размеров всех файлов записи, байт.
    pub embedded_bytes: usize,
    /// Файлы (начертания).
    pub files: &'static [FontFile],
}

impl FontInfo {
    /// Файл начертания, если есть.
    #[must_use]
    pub fn file(&self, style: Style) -> Option<&'static FontFile> {
        self.files.iter().find(|f| f.style == style)
    }

    /// Файл `Regular` (или первый, если обычного нет).
    #[must_use]
    pub fn regular(&self) -> Option<&'static FontFile> {
        self.file(Style::Regular).or_else(|| self.files.first())
    }
}

#[allow(dead_code, unused_macros, reason = "без шрифтовых фич записей нет")]
const fn total(files: &[FontFile]) -> usize {
    let mut sum = 0;
    let mut i = 0;
    while i < files.len() {
        sum += files[i].data.len();
        i += 1;
    }
    sum
}

#[allow(dead_code, unused_macros, reason = "без шрифтовых фич записей нет")]
macro_rules! font {
    ($id:literal, $family:literal, $kind:ident, $license:literal,
     [$($script:literal),*], [$(($style:ident, $file:literal)),+ $(,)?]) => {{
        const FILES: &[FontFile] = &[$(FontFile {
            name: $file,
            style: Style::$style,
            data: include_bytes!(concat!("../assets/", $file)),
        }),+];
        FontInfo {
            id: $id,
            family: $family,
            kind: Kind::$kind,
            scripts: &[$($script),*],
            license: $license,
            embedded_bytes: total(FILES),
            files: FILES,
        }
    }};
}

static CATALOG: &[FontInfo] = &[
    #[cfg(feature = "ui-inter")]
    font!(
        "ui-inter",
        "Inter",
        Ui,
        "OFL-1.1",
        ["Latin", "Cyrillic", "Greek"],
        [
            (Regular, "inter/Inter-Regular.ttf"),
            (Medium, "inter/Inter-Medium.ttf"),
            (Bold, "inter/Inter-Bold.ttf"),
            (Italic, "inter/Inter-Italic.ttf"),
        ]
    ),
    #[cfg(feature = "ui-roboto")]
    font!(
        "ui-roboto",
        "Roboto",
        Ui,
        "OFL-1.1",
        ["Latin", "Cyrillic", "Greek"],
        [
            (Regular, "roboto/Roboto-Regular.ttf"),
            (Medium, "roboto/Roboto-Medium.ttf"),
            (Bold, "roboto/Roboto-Bold.ttf"),
        ]
    ),
    #[cfg(feature = "ui-plex-sans")]
    font!(
        "ui-plex-sans",
        "IBM Plex Sans",
        Ui,
        "OFL-1.1",
        ["Latin", "Cyrillic", "Greek"],
        [
            (Regular, "plex-sans/IBMPlexSans-Regular.ttf"),
            (Medium, "plex-sans/IBMPlexSans-Medium.ttf"),
            (Bold, "plex-sans/IBMPlexSans-Bold.ttf"),
        ]
    ),
    #[cfg(feature = "ui-noto-sans")]
    font!(
        "ui-noto-sans",
        "Noto Sans",
        Ui,
        "OFL-1.1",
        ["Latin", "Cyrillic", "Greek"],
        [
            (Regular, "noto-sans/NotoSans-Regular.ttf"),
            (Bold, "noto-sans/NotoSans-Bold.ttf"),
        ]
    ),
    #[cfg(feature = "mono-jetbrains")]
    font!(
        "mono-jetbrains",
        "JetBrains Mono",
        Mono,
        "OFL-1.1",
        ["Latin", "Cyrillic", "Greek"],
        [
            (Regular, "jetbrains-mono/JetBrainsMono-Regular.ttf"),
            (Bold, "jetbrains-mono/JetBrainsMono-Bold.ttf"),
        ]
    ),
    #[cfg(feature = "mono-fira-code")]
    font!(
        "mono-fira-code",
        "Fira Code",
        Mono,
        "OFL-1.1",
        ["Latin", "Cyrillic", "Greek"],
        [
            (Regular, "fira-code/FiraCode-Regular.ttf"),
            (Bold, "fira-code/FiraCode-Bold.ttf"),
        ]
    ),
    #[cfg(feature = "mono-plex")]
    font!(
        "mono-plex",
        "IBM Plex Mono",
        Mono,
        "OFL-1.1",
        ["Latin", "Cyrillic"],
        [
            (Regular, "plex-mono/IBMPlexMono-Regular.ttf"),
            (Bold, "plex-mono/IBMPlexMono-Bold.ttf"),
        ]
    ),
    #[cfg(feature = "mono-source-code")]
    font!(
        "mono-source-code",
        "Source Code Pro",
        Mono,
        "OFL-1.1",
        ["Latin", "Cyrillic", "Greek"],
        [
            (Regular, "source-code-pro/SourceCodePro-Regular.ttf"),
            (Bold, "source-code-pro/SourceCodePro-Bold.ttf"),
        ]
    ),
    #[cfg(feature = "mono-cascadia")]
    font!(
        "mono-cascadia",
        "Cascadia Code",
        Mono,
        "OFL-1.1",
        ["Latin", "Cyrillic", "Greek"],
        [
            (Regular, "cascadia-code/CascadiaCode-Regular.ttf"),
            (Bold, "cascadia-code/CascadiaCode-Bold.ttf"),
        ]
    ),
    #[cfg(feature = "script-hebrew")]
    font!(
        "script-hebrew",
        "Noto Sans Hebrew",
        Script,
        "OFL-1.1",
        ["Hebrew"],
        [
            (Regular, "noto-sans-hebrew/NotoSansHebrew-Regular.ttf"),
            (Bold, "noto-sans-hebrew/NotoSansHebrew-Bold.ttf"),
        ]
    ),
    #[cfg(feature = "script-arabic")]
    font!(
        "script-arabic",
        "Noto Sans Arabic",
        Script,
        "OFL-1.1",
        ["Arabic"],
        [
            (Regular, "noto-sans-arabic/NotoSansArabic-Regular.ttf"),
            (Bold, "noto-sans-arabic/NotoSansArabic-Bold.ttf"),
        ]
    ),
    #[cfg(feature = "script-devanagari")]
    font!(
        "script-devanagari",
        "Noto Sans Devanagari",
        Script,
        "OFL-1.1",
        ["Devanagari"],
        [
            (
                Regular,
                "noto-sans-devanagari/NotoSansDevanagari-Regular.ttf"
            ),
            (Bold, "noto-sans-devanagari/NotoSansDevanagari-Bold.ttf"),
        ]
    ),
    #[cfg(feature = "script-thai")]
    font!(
        "script-thai",
        "Noto Sans Thai",
        Script,
        "OFL-1.1",
        ["Thai"],
        [
            (Regular, "noto-sans-thai/NotoSansThai-Regular.ttf"),
            (Bold, "noto-sans-thai/NotoSansThai-Bold.ttf"),
        ]
    ),
    #[cfg(feature = "script-armenian")]
    font!(
        "script-armenian",
        "Noto Sans Armenian",
        Script,
        "OFL-1.1",
        ["Armenian"],
        [(Regular, "noto-sans-armenian/NotoSansArmenian-Regular.ttf"),]
    ),
    #[cfg(feature = "script-georgian")]
    font!(
        "script-georgian",
        "Noto Sans Georgian",
        Script,
        "OFL-1.1",
        ["Georgian"],
        [(Regular, "noto-sans-georgian/NotoSansGeorgian-Regular.ttf"),]
    ),
    #[cfg(feature = "script-bengali")]
    font!(
        "script-bengali",
        "Noto Sans Bengali",
        Script,
        "OFL-1.1",
        ["Bengali"],
        [(Regular, "noto-sans-bengali/NotoSansBengali-Regular.ttf"),]
    ),
    #[cfg(feature = "script-tamil")]
    font!(
        "script-tamil",
        "Noto Sans Tamil",
        Script,
        "OFL-1.1",
        ["Tamil"],
        [(Regular, "noto-sans-tamil/NotoSansTamil-Regular.ttf"),]
    ),
    #[cfg(feature = "cjk-sc")]
    font!(
        "cjk-sc",
        "Noto Sans CJK SC (GB 2312)",
        Cjk,
        "OFL-1.1",
        ["Han (Simplified)", "Kana"],
        [(Regular, "noto-sans-cjk-sc/NotoSansSC-GB2312-Regular.otf"),]
    ),
    #[cfg(feature = "cjk-tc")]
    font!(
        "cjk-tc",
        "Noto Sans CJK TC (Big5 L1)",
        Cjk,
        "OFL-1.1",
        ["Han (Traditional)", "Kana"],
        [(Regular, "noto-sans-cjk-tc/NotoSansTC-Big5L1-Regular.otf"),]
    ),
    #[cfg(feature = "cjk-jp")]
    font!(
        "cjk-jp",
        "Noto Sans CJK JP (JIS X 0208)",
        Cjk,
        "OFL-1.1",
        ["Han (Japanese)", "Kana"],
        [(Regular, "noto-sans-cjk-jp/NotoSansJP-JISX0208-Regular.otf"),]
    ),
    #[cfg(feature = "cjk-kr")]
    font!(
        "cjk-kr",
        "Noto Sans CJK KR (KS X 1001)",
        Cjk,
        "OFL-1.1",
        ["Hangul", "Hanja"],
        [(Regular, "noto-sans-cjk-kr/NotoSansKR-KSX1001-Regular.otf"),]
    ),
    #[cfg(feature = "symbols")]
    font!(
        "symbols",
        "Noto Sans Symbols",
        Symbols,
        "OFL-1.1",
        ["Symbols"],
        [(Regular, "noto-sans-symbols/NotoSansSymbols-Regular.ttf"),]
    ),
    #[cfg(feature = "symbols2")]
    font!(
        "symbols2",
        "Noto Sans Symbols 2",
        Symbols,
        "OFL-1.1",
        ["Symbols"],
        [(Regular, "noto-sans-symbols2/NotoSansSymbols2-Regular.ttf"),]
    ),
    #[cfg(feature = "math")]
    font!(
        "math",
        "Noto Sans Math",
        Symbols,
        "OFL-1.1",
        ["Math"],
        [(Regular, "noto-sans-math/NotoSansMath-Regular.ttf"),]
    ),
    #[cfg(feature = "nerd")]
    font!(
        "nerd",
        "Symbols Nerd Font Mono (subset)",
        Symbols,
        // Оставленные наборы: MIT (Devicons, Octicons, Powerline, Seti, Hack…)
        // и OFL-1.1 (Weather Icons) — `assets/nerd-symbols/LICENSE-COMPONENTS.txt`.
        "MIT AND OFL-1.1",
        ["Private Use"],
        [(Regular, "nerd-symbols/SymbolsNerdFontMono-Subset.ttf"),]
    ),
    #[cfg(feature = "emoji-mono")]
    font!(
        "emoji-mono",
        "Noto Emoji",
        Emoji,
        "OFL-1.1",
        ["Emoji"],
        [(Regular, "noto-emoji/NotoEmoji-Regular.ttf"),]
    ),
    #[cfg(feature = "emoji-color")]
    font!(
        "emoji-color",
        "Noto Color Emoji (COLRv1, no flags)",
        Emoji,
        "OFL-1.1",
        ["Emoji"],
        [(Regular, "noto-color-emoji/Noto-COLRv1-noflags.ttf"),]
    ),
    #[cfg(feature = "emoji-color-flags")]
    font!(
        "emoji-color-flags",
        "Noto Color Emoji (COLRv1, with flags)",
        Emoji,
        "OFL-1.1",
        ["Emoji"],
        [(Regular, "noto-color-emoji/Noto-COLRv1.ttf"),]
    ),
];

/// Что скомпилировано в этот бинарник: по записи на каждую включённую
/// шрифтовую фичу, в порядке таблицы. Без фич — пустой срез.
#[must_use]
pub fn catalog() -> &'static [FontInfo] {
    CATALOG
}

/// Запись каталога по `id`, если фича включена.
#[must_use]
pub fn lookup(id: &str) -> Option<&'static FontInfo> {
    CATALOG.iter().find(|i| i.id == id)
}

/// Сумма байт всех скомпилированных шрифтов (то, что фичи кладут в бинарник
/// независимо от выбранного `FontSet`). Без фич — 0.
#[must_use]
pub fn catalog_total_bytes() -> usize {
    CATALOG.iter().map(|i| i.embedded_bytes).sum()
}

/// Перечисление шрифтов одной группы: варианты есть только у включённых фич,
/// поэтому выбор отсутствующего шрифта — ошибка компиляции.
macro_rules! font_enum {
    ($(#[$meta:meta])* $name:ident {
        $($(#[$vmeta:meta])* $feat:literal => $var:ident),* $(,)?
    }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum $name {
            $($(#[$vmeta])* #[cfg(feature = $feat)] $var,)*
        }

        impl $name {
            /// Все включённые варианты в порядке каталога.
            pub const ALL: &'static [Self] = &[$(#[cfg(feature = $feat)] Self::$var,)*];

            /// `id` записи каталога (имя фичи).
            #[must_use]
            pub const fn id(self) -> &'static str {
                match self {
                    $(#[cfg(feature = $feat)] Self::$var => $feat,)*
                }
            }

            /// Запись каталога: метаданные и байты.
            #[must_use]
            pub fn info(self) -> &'static FontInfo {
                match lookup(self.id()) {
                    Some(info) => info,
                    // Вариант существует только при включённой фиче, а запись
                    // каталога — при той же фиче (tests/catalog.rs).
                    None => unreachable!("каталог без записи для включённой фичи"),
                }
            }
        }

        impl From<$name> for crate::FontSource {
            fn from(v: $name) -> Self {
                Self::Embedded(v.id())
            }
        }
    };
}

font_enum! {
    /// Пропорциональный шрифт интерфейса.
    UiFont {
        /// Inter 4.1 (`ui-inter`): Regular, Medium, Bold, Italic.
        "ui-inter" => Inter,
        /// Roboto 3.016 (`ui-roboto`).
        "ui-roboto" => Roboto,
        /// IBM Plex Sans (`ui-plex-sans`).
        "ui-plex-sans" => PlexSans,
        /// Noto Sans (`ui-noto-sans`).
        "ui-noto-sans" => NotoSans,
    }
}

font_enum! {
    /// Моноширинный шрифт.
    MonoFont {
        /// JetBrains Mono (`mono-jetbrains`).
        "mono-jetbrains" => JetBrains,
        /// Fira Code с лигатурами (`mono-fira-code`).
        "mono-fira-code" => FiraCode,
        /// IBM Plex Mono (`mono-plex`).
        "mono-plex" => Plex,
        /// Source Code Pro (`mono-source-code`).
        "mono-source-code" => SourceCode,
        /// Cascadia Code с лигатурами (`mono-cascadia`).
        "mono-cascadia" => Cascadia,
    }
}

font_enum! {
    /// Письменность (Noto Sans «письмо»), без CJK.
    Script {
        /// Иврит (`script-hebrew`).
        "script-hebrew" => Hebrew,
        /// Арабский (`script-arabic`).
        "script-arabic" => Arabic,
        /// Деванагари (`script-devanagari`).
        "script-devanagari" => Devanagari,
        /// Тайский (`script-thai`).
        "script-thai" => Thai,
        /// Армянский (`script-armenian`).
        "script-armenian" => Armenian,
        /// Грузинский (`script-georgian`).
        "script-georgian" => Georgian,
        /// Бенгальский (`script-bengali`).
        "script-bengali" => Bengali,
        /// Тамильский (`script-tamil`).
        "script-tamil" => Tamil,
    }
}

font_enum! {
    /// Регион CJK: подмножество Noto Sans CJK (один вес).
    Cjk {
        /// Упрощённый китайский, GB 2312 (`cjk-sc`).
        "cjk-sc" => Sc,
        /// Традиционный китайский, Big5 уровень 1 (`cjk-tc`).
        "cjk-tc" => Tc,
        /// Японский, JIS X 0208 уровни 1–2 (`cjk-jp`).
        "cjk-jp" => Jp,
        /// Корейский, KS X 1001 (`cjk-kr`).
        "cjk-kr" => Kr,
    }
}

font_enum! {
    /// Символы и значки разработчика.
    Symbols {
        /// Noto Sans Symbols: стрелки, технические, геометрия (`symbols`).
        "symbols" => Symbols,
        /// Noto Sans Symbols 2: игры, шрифт Брайля, legacy computing (`symbols2`).
        "symbols2" => Symbols2,
        /// Noto Sans Math (`math`).
        "math" => Math,
        /// Symbols Nerd Font Mono, подмножество без CC-BY (`nerd`).
        "nerd" => Nerd,
    }
}

font_enum! {
    /// Emoji. Запасной шрифт для символов, которых нет в основных.
    Emoji {
        /// Монохромный Noto Emoji, окрашивается цветом текста (`emoji-mono`).
        "emoji-mono" => Mono,
        /// Цветной Noto Color Emoji COLRv1 без флагов (`emoji-color`).
        "emoji-color" => Color,
        /// Цветной COLRv1 с флагами (`emoji-color-flags`).
        "emoji-color-flags" => ColorFlags,
    }
}
