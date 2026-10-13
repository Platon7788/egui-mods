//! Модель данных листинга: токены, строки, стрелки переходов, xref-ы.
//!
//! Всё здесь — «плоские» значения без ссылок на источник. Виджет получает
//! их из [`crate::ListingSource::build_line`] через [`crate::LineBuilder`]
//! для окна рендера, дополнительных probes и явных операций. Переиспользуемые
//! скретчи уменьшают стоимость повторного заполнения, но не гарантируют
//! отсутствие аллокаций для длинного текста или роста буферов:
//! `SmolStr` (inline ≤ 23 байт) и `SmallVec` с inline-ёмкостью.

use egui::Color32;
use smallvec::SmallVec;
use smol_str::SmolStr;

/// Идентификатор символа в базе потребителя. Виджет его не интерпретирует —
/// только передаёт обратно в событиях (`symbol_renamed`) и в `LinkTarget`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SymbolId(pub u64);

/// Стабильная идентичность строки внутри одного документа, независимо от индекса.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LineId(pub u64);

/// Класс токена — определяет цвет из [`crate::ListingTheme`] и поведение
/// (у каких классов есть symbol-highlight).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TokenClass {
    /// Префикс инструкции (`rep`, `lock`, `xacquire`) — отдельный токен,
    /// а не часть мнемоники: иначе любой lookup по мнемонике видел бы
    /// `"rep movsb"` вместо `"movsb"`.
    Prefix,
    Mnemonic,
    Register,
    Immediate,
    Address,
    /// Имя функции / глобала (`sub_…`, `main`).
    Symbol,
    /// Метка базового блока (`loc_…`) — отдельный цвет, чтобы переходы
    /// внутри функции визуально отличались от вызовов.
    Label,
    String,
    Keyword,
    Punct,
    Comment,
    Plain,
}

impl TokenClass {
    /// Участвует ли класс в symbol-highlight (подсветка одинаковых токенов
    /// при наведении). Пунктуация, ключевые слова и комментарии — нет:
    /// подсвечивать все запятые бессмысленно.
    #[must_use]
    pub const fn highlightable(self) -> bool {
        matches!(
            self,
            Self::Register
                | Self::Symbol
                | Self::Label
                | Self::Address
                | Self::Immediate
                | Self::String
        )
    }
}

/// Куда ведёт токен при follow (двойной клик / Enter).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum LinkTarget {
    /// Прямой адрес — виджет сам найдёт строку через `find_by_address`.
    Address(u64),
    /// Символ без известного адреса — виджет спросит `resolve_symbol`
    /// по тексту токена; если источник не знает — `follow_failed`.
    Symbol(SymbolId),
    /// Показать список перекрёстных ссылок на адрес.
    XrefList(u64),
    /// Строковый литерал по адресу — то же, что `Address`, но с другим
    /// пунктом контекстного меню.
    StringLit(u64),
}

/// Что можно редактировать инлайн по этому токену.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum EditableRole {
    #[default]
    None,
    /// Комментарий строки (`;` / `:`).
    Comment,
    /// Имя символа (`N`).
    Label,
}

/// Один токен код-части строки.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub text: SmolStr,
    pub class: TokenClass,
    pub link: Option<LinkTarget>,
    /// Ключ symbol-highlight: все токены с одинаковым ключом подсвечиваются
    /// вместе. По умолчанию — хэш текста для highlightable-классов.
    pub highlight_key: Option<u32>,
    pub editable: EditableRole,
    /// Символ, который представляет токен (имя функции/метки или ссылка на
    /// него). Нужен для `symbol_renamed`: rename по `N` работает и на
    /// определении, и на любой ссылке.
    pub symbol: Option<SymbolId>,
    /// Явный цвет вместо цвета класса из темы — например, `call`/`jmp`
    /// другим оттенком, чем прочие мнемоники (см. `knowledge`).
    pub color: Option<Color32>,
    /// Своя гарнитура для глифов токена (`None` — основная гарнитура темы).
    /// Размер шрифта тот же. Ширина глифов — своя: токен другой ширины сдвигает
    /// последующие токены и колонку комментария той строки; колонки остаются
    /// на месте только для гарнитуры той же ширины (моноширинной, с тем же
    /// шагом). Гарнитура, не зарегистрированная в шрифтах egui, не
    /// применяется — рисуется основная.
    /// Литерал `Token { .. }` без `..` нужно дополнить этим полем; штатный
    /// путь — [`Token::new`] и [`Token::with_font_family`].
    pub font_family: Option<egui::FontFamily>,
}

impl Token {
    /// Создать токен; `highlight_key` вычисляется автоматически для
    /// классов, у которых [`TokenClass::highlightable`].
    #[must_use]
    pub fn new(text: &str, class: TokenClass) -> Self {
        Self {
            text: SmolStr::new(text),
            class,
            link: None,
            highlight_key: class.highlightable().then(|| highlight_key_of(text)),
            editable: EditableRole::None,
            symbol: None,
            color: None,
            font_family: None,
        }
    }

    #[must_use]
    pub fn with_color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }

    /// Нарисовать глифы токена другой гарнитурой (см. [`Token::font_family`]).
    #[must_use]
    pub fn with_font_family(mut self, family: egui::FontFamily) -> Self {
        self.font_family = Some(family);
        self
    }

    #[must_use]
    pub fn with_symbol(mut self, sym: SymbolId) -> Self {
        self.symbol = Some(sym);
        self
    }

    #[must_use]
    pub fn with_link(mut self, link: LinkTarget) -> Self {
        self.link = Some(link);
        self
    }

    #[must_use]
    pub fn with_editable(mut self, role: EditableRole) -> Self {
        self.editable = role;
        self
    }

    #[must_use]
    pub fn with_highlight_key(mut self, key: Option<u32>) -> Self {
        self.highlight_key = key;
        self
    }
}

/// Ключ symbol-highlight по тексту. Детерминирован в рамках процесса
/// (foldhash с фиксированным seed) — этого достаточно: ключи не персистятся.
#[must_use]
pub fn highlight_key_of(text: &str) -> u32 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = foldhash::fast::FixedState::with_seed(0x5EED_1157).build_hasher();
    h.write(text.as_bytes());
    // Свёртка 64 → 32 бит XOR-ом половин: сохраняем энтропию обеих.
    let v = h.finish();
    (v as u32) ^ ((v >> 32) as u32)
}

/// Тип строки листинга. Влияет на раскладку код-части и оформление.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineKind {
    #[default]
    Instruction,
    /// `db`/`dq`/`align` и т.п. — как инструкция, но без стрелок.
    Data,
    /// `sub_XXXX proc near` — акцентная полоса, подчёркнутое имя.
    FunctionHeader,
    /// `loc_XXXX:` — метка базового блока.
    BlockLabel,
    /// Отдельная строка комментария (`; …`).
    Comment,
    /// Визуальный разделитель между функциями.
    Separator,
    /// Пустая строка.
    Blank,
    /// Строка неассемблерного текста (например, код C): код-часть — токены
    /// подряд, без колонки мнемоники и паддинга; ассемблерные хуки её
    /// пропускают: inlay-теги (`line_tag`, `knowledge`), подсказки и цвет
    /// мнемоники из `knowledge`. Стрелки даёт `ListingSource::line_arrows`
    /// только если источник сам их вернёт. Мнемоника и операнды, если заданы,
    /// выкладываются подряд как обычные токены.
    Text,
}

/// Одна строка листинга в развёрнутом виде.
///
/// Заполняется через [`crate::LineBuilder`]; поля публичны, чтобы источник
/// мог при желании собрать строку вручную, а тесты — проверить результат.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub kind: LineKind,
    pub address: Option<u64>,
    pub segment: SmolStr,
    pub bytes: SmallVec<[u8; 16]>,
    /// Мнемоника — отдельно, чтобы паддинг до `mnemonic_width` был
    /// детерминирован. Для строк без мнемоники — `None`.
    pub mnemonic: Option<Token>,
    /// Префикс перед мнемоникой (`rep`, `lock`). Занимает место в колонке
    /// мнемоники, но в `mnemonic_str()` не входит.
    pub prefix: Option<Token>,
    pub operands: SmallVec<[Token; 12]>,
    pub comment: Option<Token>,
    /// Строка открывает новый базовый блок — переключает striping.
    pub block_start: bool,
    /// Приглушить строку: код линейной развёртки, «не уверены, что это
    /// инструкция», чужой регион. Виджет смешивает цвета токенов с фоном
    /// на [`crate::ListingTheme::dim_mix`].
    pub dim: bool,
}

impl Line {
    /// Сбросить содержимое, сохранив ёмкость `SmallVec`-ов.
    pub fn clear(&mut self) {
        self.kind = LineKind::Instruction;
        self.address = None;
        self.segment = SmolStr::default();
        self.bytes.clear();
        self.mnemonic = None;
        self.prefix = None;
        self.operands.clear();
        self.comment = None;
        self.block_start = false;
        self.dim = false;
    }

    /// Первый токен с ролью [`EditableRole::Label`] — имя функции/метки.
    #[must_use]
    pub fn label_token(&self) -> Option<&Token> {
        self.operands
            .iter()
            .find(|t| t.editable == EditableRole::Label)
    }

    /// Есть ли у строки код-часть (мнемоника или операнды).
    #[must_use]
    pub fn has_code(&self) -> bool {
        self.mnemonic.is_some() || !self.operands.is_empty()
    }

    /// Текст мнемоники **без префикса** (`""`, если нет) — то, что
    /// ожидают lookup-ы по мнемонике.
    #[must_use]
    pub fn mnemonic_str(&self) -> &str {
        self.mnemonic.as_ref().map_or("", |t| t.text.as_str())
    }

    /// Текст префикса (`""`, если нет).
    #[must_use]
    pub fn prefix_str(&self) -> &str {
        self.prefix.as_ref().map_or("", |t| t.text.as_str())
    }

    /// Операнды одной строкой (конкатенация токенов без комментария) —
    /// вход для детекторов `disasm-knowledge` и подобных.
    pub fn operands_text(&self, out: &mut String) {
        out.clear();
        for t in &self.operands {
            out.push_str(&t.text);
        }
    }
}

/// Класс inlay-тега строки (см. [`LineTag`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TagKind {
    /// Нейтральная подсказка: идиома, паттерн компилятора.
    Info,
    /// Граница функции/блока (пролог, эпилог).
    Boundary,
    /// Предупреждение: anti-disasm / anti-debug / подозрительное.
    Warning,
}

/// Inlay-тег — короткая приглушённая подпись у правого края строки
/// («prologue», «PEB access», «⚠ opaque predicate»). В отличие от
/// маркера (`M`) — не пользовательский, а вычисляемый (источником или
/// `knowledge`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineTag {
    pub text: SmolStr,
    pub kind: TagKind,
}

/// Класс строки подсказки (тултипа).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum HintKind {
    /// Заголовок (ярче).
    Title,
    /// Обычный текст.
    Text,
    /// Приглушённый (роль регистра, дельта перехода).
    Dim,
    /// Предупреждение (gotcha, anti-RE).
    Warning,
}

/// Одна строка тултипа.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HintLine {
    pub kind: HintKind,
    pub text: String,
}

/// Подсказка по токену/строке — рисуется виджетом при задержке
/// наведения. Буфер переиспользуется между показами.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hint {
    pub lines: Vec<HintLine>,
}

impl Hint {
    pub fn clear(&mut self) {
        self.lines.clear();
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn push(&mut self, kind: HintKind, text: impl Into<String>) -> &mut Self {
        self.lines.push(HintLine {
            kind,
            text: text.into(),
        });
        self
    }

    pub fn title(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(HintKind::Title, text)
    }

    pub fn text(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(HintKind::Text, text)
    }

    pub fn dim(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(HintKind::Dim, text)
    }

    pub fn warning(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(HintKind::Warning, text)
    }
}

/// Контекст строки для тегов/подсказок: соседи по видимому окну
/// (детекторы идиом смотрят на prev/next).
#[derive(Copy, Clone, Debug)]
pub struct LineContext<'a> {
    pub index: usize,
    pub prev: Option<&'a Line>,
    pub line: &'a Line,
    pub next: Option<&'a Line>,
    /// Токен под указателем (для подсказок); `None` — по строке целиком.
    pub token: Option<&'a Token>,
}

/// Вид стрелки перехода в margin.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ArrowKind {
    /// Безусловный `jmp`.
    Direct,
    /// Условный `jcc`.
    Conditional,
    /// Переход назад (цикл) — независимо от условности.
    Loop,
}

/// Стрелка перехода между двумя строками листинга.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct JumpArrow {
    pub from_line: usize,
    pub to_line: usize,
    pub kind: ArrowKind,
}

impl JumpArrow {
    #[must_use]
    pub const fn lo(&self) -> usize {
        if self.from_line < self.to_line {
            self.from_line
        } else {
            self.to_line
        }
    }

    #[must_use]
    pub const fn hi(&self) -> usize {
        if self.from_line < self.to_line {
            self.to_line
        } else {
            self.from_line
        }
    }

    /// Длина стрелки в строках. Короткие ложатся ближе к тексту.
    #[must_use]
    pub const fn span(&self) -> usize {
        self.hi() - self.lo()
    }
}

/// Тип перекрёстной ссылки.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum XrefKind {
    Call,
    Jump,
    Read,
    Write,
    Offset,
}

impl XrefKind {
    #[must_use]
    pub const fn short(self) -> &'static str {
        match self {
            Self::Call => "call",
            Self::Jump => "jmp",
            Self::Read => "r",
            Self::Write => "w",
            Self::Offset => "o",
        }
    }
}

/// Перекрёстная ссылка. В списке «на адрес» (`xrefs_to`) `addr` — откуда
/// ссылаются; в списке «из строки» (`xrefs_from`) `addr` — куда ведёт
/// ссылка. Одна структура на оба направления: виджет показывает их в
/// соседних секциях одного popup-а.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Xref {
    /// Адрес другой стороны ссылки.
    pub addr: u64,
    pub kind: XrefKind,
    /// Готовая подпись для списка (`sub_140001000+1B`). Источник знает
    /// свои имена лучше виджета.
    pub label: SmolStr,
}

/// Дешёвый адрес строки для массовых маркеров
/// ([`ListingSource::mark_address`](crate::ListingSource::mark_address)).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum MarkAddress {
    /// Адрес дёшево не известен — виджет построит строку через `build_line`.
    #[default]
    Unknown,
    /// Строка достоверно не имеет адреса.
    NoAddress,
    /// Адрес строки.
    At(u64),
}

/// Пользовательский маркер строки: цвет заливки + подпись-«пилюля».
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub color: Color32,
    pub label: SmolStr,
}

/// Палитра маркеров (`M`): имя и цвет. Приглушённые, чтобы текст поверх
/// тонированной строки оставался читаемым в обеих темах.
pub const MARK_PALETTE: [(&str, Color32); 6] = [
    ("красный", Color32::from_rgb(214, 84, 84)),
    ("оранжевый", Color32::from_rgb(222, 140, 56)),
    ("жёлтый", Color32::from_rgb(214, 190, 60)),
    ("зелёный", Color32::from_rgb(88, 190, 110)),
    ("синий", Color32::from_rgb(88, 156, 240)),
    ("фиолетовый", Color32::from_rgb(170, 110, 220)),
];

/// Метка в гаттере (левее адреса): точка breakpoint-а, покрытие и т.п.
/// Даёт приложению рисовать свои маркеры без closure-хуков в конфиге.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LineMark {
    pub color: Color32,
    /// Глиф вместо кружка; `None` — кружок диаметром ~7 px.
    pub glyph: Option<char>,
}

/// Формат адреса в колонке.
///
/// `SegOffset { hex_digits }` фиксирует ширину адресной части — так
/// раскладка не «дышит» при прокрутке и остаётся выровненной колонка в
/// колонку. Число цифр 1..=16; для PE32 обычно 8, для PE32+/PE64 — 16.
/// Значения вне диапазона клампятся при форматировании и подсчёте
/// ширины колонки.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum AddrFormat {
    /// `0x140001000`
    #[default]
    Compact,
    /// `.text:0000000140001000` (16) или `.text:00401000` (8).
    SegOffset {
        /// Ширина hex-части адреса. Клампится в 1..=16.
        hex_digits: u8,
    },
    /// `140001000h`
    Suffix,
}

impl AddrFormat {
    /// `SegOffset` с 16 hex-цифрами (64-битный образ).
    #[must_use]
    pub const fn seg_offset() -> Self {
        Self::SegOffset { hex_digits: 16 }
    }

    /// `SegOffset` с шириной под разрядность образа (8/16/32/64 →
    /// 2/4/8/16 hex-цифр). Прочие значения округляются вверх и
    /// клампятся в 1..=16.
    #[must_use]
    pub const fn seg_offset_bits(bits: u8) -> Self {
        let d = bits.div_ceil(4);
        let d = if d == 0 {
            1
        } else if d > 16 {
            16
        } else {
            d
        };
        Self::SegOffset { hex_digits: d }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_new_sets_key_for_register() {
        let t = Token::new("rax", TokenClass::Register);
        assert_eq!(t.highlight_key, Some(highlight_key_of("rax")));
        assert_eq!(t.editable, EditableRole::None);
        assert!(t.link.is_none());
    }

    #[test]
    fn token_new_no_key_for_punct() {
        assert!(Token::new(",", TokenClass::Punct).highlight_key.is_none());
        assert!(
            Token::new("ptr", TokenClass::Keyword)
                .highlight_key
                .is_none()
        );
    }

    #[test]
    fn highlight_key_stable_and_distinct() {
        assert_eq!(highlight_key_of("rax"), highlight_key_of("rax"));
        assert_ne!(highlight_key_of("rax"), highlight_key_of("rbx"));
    }

    #[test]
    fn jump_arrow_span_symmetric() {
        let a = JumpArrow {
            from_line: 10,
            to_line: 3,
            kind: ArrowKind::Loop,
        };
        assert_eq!(a.span(), 7);
        assert_eq!(a.lo(), 3);
        assert_eq!(a.hi(), 10);
    }

    #[test]
    fn line_clear_keeps_capacity() {
        let mut l = Line::default();
        for _ in 0..20 {
            l.operands.push(Token::new("x", TokenClass::Plain));
        }
        let cap = l.operands.capacity();
        l.clear();
        assert!(l.operands.is_empty());
        assert_eq!(l.operands.capacity(), cap);
    }
}

/// Видимое окно листинга — аргумент [`crate::ListingSource::line_arrows`].
///
/// Кроме диапазона строк несёт диапазон адресов: источникам, у которых
/// стрелки лежат по адресу, не нужно маппить оба конца каждого перехода
/// в индексы строк — достаточно отсечь всё, что вне окна.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisibleLines {
    /// Индексы видимых строк `[first, last)`.
    pub lines: std::ops::Range<usize>,
    /// Минимальный и максимальный адрес окна (конец включительно), независимо
    /// от порядка адресов строк. `None` — ни у одной строки окна адреса нет.
    pub addresses: Option<std::ops::RangeInclusive<u64>>,
}

impl VisibleLines {
    /// Попадает ли адрес в видимое окно. Если адресов нет — `true`
    /// (фильтровать не по чему, решает потребитель).
    #[must_use]
    pub fn contains_address(&self, addr: u64) -> bool {
        self.addresses.as_ref().is_none_or(|r| r.contains(&addr))
    }
}
