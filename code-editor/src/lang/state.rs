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

/// Внутренняя кодировка состояний встроенных лексеров.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub(crate) enum State {
    #[default]
    Code,
    BlockComment(u16),
    /// Точная глубина вложенности свыше u16::MAX (Rust/RON/Rhai).
    DeepBlockComment(usize),
    /// Raw string с delimiter свыше 255 hashes, без усечения состояния.
    DeepRawString {
        hashes: usize,
    },
    /// Rust attribute: скобки, вложенный комментарий и литерал между строками.
    /// raw_hashes = 0 для обычной строки; иначе число hashes + 1.
    RustAttribute {
        depth: usize,
        comment_depth: usize,
        string: bool,
        raw_hashes: u16,
    },
    Str {
        quote: u8,
        raw: bool,
        hashes: u8,
        triple: bool,
    },
    Fenced {
        fence: u8,
        count: u8,
    },
    HtmlRaw {
        is_style: bool,
    },
    /// XML CDATA продолжается до точного delimiter `]]>`.
    XmlCdata,
    /// XML/HTML открытый tag: quote, ожидание value после =, raw body kind.
    /// raw = 0 обычный tag, 1 script, 2 style.
    XmlTag {
        quote: u8,
        value: bool,
        raw: u8,
    },
    YamlBlock {
        indent: u16,
    },
    /// YAML: минимальный допустимый отступ до первой непустой content line.
    YamlBlockPending {
        minimum: usize,
    },
    /// Точный YAML content indent, включая отступы свыше u16::MAX.
    YamlBlockWide {
        indent: usize,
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
    /// Продолжение закавыченного фрагмента на следующих строках (SQL `'...'`).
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

impl State {
    pub(crate) fn comment_depth(self) -> usize {
        match self {
            Self::BlockComment(d) => usize::from(d),
            Self::DeepBlockComment(d) => d,
            _ => 0,
        }
    }

    pub(crate) fn comment(depth: usize) -> Self {
        if depth == 0 {
            Self::Code
        } else if let Ok(d) = u16::try_from(depth) {
            Self::BlockComment(d)
        } else {
            Self::DeepBlockComment(depth)
        }
    }

    pub(crate) fn raw_hashes(self) -> Option<usize> {
        match self {
            Self::Str {
                raw: true, hashes, ..
            } => Some(usize::from(hashes)),
            Self::DeepRawString { hashes } => Some(hashes),
            _ => None,
        }
    }

    pub(crate) fn raw_string(hashes: usize) -> Self {
        if let Ok(hashes) = u8::try_from(hashes) {
            Self::Str {
                quote: b'"',
                raw: true,
                hashes,
                triple: false,
            }
        } else {
            Self::DeepRawString { hashes }
        }
    }
}
