//! Межстрочное состояние лексеров.
//!
//! Публичная поверхность — [`LineState`]: `Code`, пользовательское
//! `Custom(u64)` и непрозрачное состояние встроенных языков. Кодировка
//! встроенных состояний ([`State`]) — внутренняя: её можно менять между
//! версиями без нарушения semver.

/// Состояние лексера на границе строк.
///
/// Начальное состояние документа — [`LineState::Code`]. Встроенные языки
/// возвращают непрозрачное состояние, которое нужно лишь передать обратно в
/// `tokenize_line` для следующей строки. Собственные лексеры используют
/// [`LineState::Custom`] для своего конечного автомата; встроенные языки
/// трактуют чужое `Custom` как `Code`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
#[non_exhaustive]
pub enum LineState {
    /// Обычный код, начало документа.
    #[default]
    Code,
    /// Компактное состояние пользовательского лексера, трактуемое им самим.
    Custom(u64),
    /// Непрозрачное состояние встроенного лексера.
    #[doc(hidden)]
    Builtin(BuiltinState),
}

/// Непрозрачное состояние встроенного лексера: содержимое недоступно.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct BuiltinState(pub(crate) State);

impl From<LineState> for State {
    fn from(state: LineState) -> Self {
        match state {
            LineState::Builtin(BuiltinState(state)) => state,
            LineState::Code | LineState::Custom(_) => State::Code,
        }
    }
}

impl From<State> for LineState {
    fn from(state: State) -> Self {
        match state {
            State::Code => LineState::Code,
            state => LineState::Builtin(BuiltinState(state)),
        }
    }
}

/// Литерал внутри атрибута Rust, не закрытый к концу строки.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(crate) enum AttrString {
    None,
    /// Обычная строка `"..."`.
    Plain,
    /// Raw string с таким числом решёток.
    Raw(usize),
}

/// Элемент HTML, чьё тело не разбирается как разметка.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(crate) enum RawElement {
    None,
    Script,
    Style,
}

/// Внутренняя кодировка состояний встроенных лексеров.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub(crate) enum State {
    #[default]
    Code,
    /// Вложенный блочный комментарий (глубина ≥ 1): Rust, RON, Rhai; для
    /// C, JSON, SQL, ASM, XML, Markdown — всегда 1.
    BlockComment(usize),
    /// Raw string Rust/RON: тело до `"` и `hashes` решёток.
    RawString {
        hashes: usize,
    },
    /// Rust attribute: скобки, вложенный комментарий и литерал между строками.
    RustAttribute {
        depth: usize,
        comment_depth: usize,
        string: AttrString,
    },
    Fenced {
        fence: u8,
        count: usize,
    },
    /// HTML: тело `<script>` / `<style>` до соответствующего закрывающего тега.
    XmlRaw {
        style: bool,
    },
    /// XML CDATA продолжается до точного delimiter `]]>`.
    XmlCdata,
    /// XML processing instruction продолжается до `?>`.
    XmlPi,
    /// XML `<!DOCTYPE ... [ ... ]>` и подобное: баланс `<`/`>` на конец строки.
    XmlDoctype {
        depth: usize,
    },
    /// XML/HTML открытый tag: открытая кавычка (0 — нет), ожидание значения
    /// после `=` и вид элемента с «сырым» телом.
    XmlTag {
        quote: u8,
        value: bool,
        raw: RawElement,
    },
    /// YAML: внутри блочного скаляра с точным content indent.
    YamlBlock {
        indent: usize,
    },
    /// YAML: минимальный допустимый отступ до первой непустой content line.
    YamlBlockPending {
        minimum: usize,
    },
    /// Rhai: bounded стек вложенных templates и межстрочное выражение.
    RhaiTemplate {
        packed: u64,
        depth: usize,
        comment_depth: usize,
    },
    /// Lua: уровень long bracket не ограничивается u8/u16.
    LuaLong {
        equals: usize,
        comment: bool,
    },
    /// Продолжение short string через escaped newline или `\z`.
    LuaShort {
        quote: u8,
        skip_ws: bool,
    },
    /// Diff: внутри hunk, остаток строк старой и новой стороны.
    DiffHunk {
        old: usize,
        new: usize,
    },
    /// Продолжение закавыченного фрагмента на следующих строках (SQL `'...'`,
    /// C: строка или символ с `\` в конце строки).
    Quoted {
        quote: u8,
    },
    /// INI: значение продолжается на следующей строке после `\`.
    Continuation,
    /// TOML: тело многострочной строки `"""` / `'''` (literal — `quote == '\''`).
    Triple {
        quote: u8,
    },
    /// SQL: тело dollar-quoted строки до закрывающего delimiter с тем же tag.
    Dollar {
        tag: Tag,
    },
    /// Dockerfile: продолжение инструкции после `\`; `quote` — открытая
    /// кавычка (0 — нет), `from` — инструкция `FROM` (слово `AS`).
    DockerCont {
        quote: u8,
        from: bool,
    },
    /// C: `//`-комментарий продолжается на следующей строке через `\`.
    CLineComment,
    /// C: директива препроцессора продолжается на следующей строке через
    /// `\`; `block_comment` — внутри блочного комментария, начатого в
    /// директиве (после его конца директива ещё не закончилась).
    CDirective {
        block_comment: bool,
    },
    /// Dockerfile: тело heredoc до строки-терминатора.
    DockerHeredoc {
        tag: Tag,
        strip_tabs: bool,
    },
}

/// Короткий delimiter (heredoc, dollar-quote) внутри `Copy`-состояния.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(crate) struct Tag {
    bytes: [u8; Tag::CAPACITY],
    len: u8,
}

impl Tag {
    const CAPACITY: usize = 24;

    /// `None`, если delimiter длиннее вместимости (такой не отслеживается).
    pub(crate) fn new(text: &[u8]) -> Option<Self> {
        let mut bytes = [0; Self::CAPACITY];
        bytes.get_mut(..text.len())?.copy_from_slice(text);
        Some(Self {
            bytes,
            len: u8::try_from(text.len()).ok()?,
        })
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }
}
