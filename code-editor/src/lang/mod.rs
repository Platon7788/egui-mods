//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
pub mod asm;
pub mod diff;
pub mod dockerfile;
pub mod hex;
pub mod ini;
pub mod json;
pub mod lua;
pub mod markdown;
pub mod rhai;
pub mod ron;
pub mod rust;
pub mod sql;
pub mod toml;
pub mod xml;
pub mod yaml;

use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LineState {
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
    /// packed — внутреннее компактное кодирование лексера Rhai.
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
    /// Компактное состояние пользовательского лексера, трактуемое callback.
    Custom(u64),
}

/// Пользовательская подсветка с переносом состояния между строками.
/// Callback вызывается при изменении текста/языка/цветов/шрифта, не на
/// каждом неизменённом кадре. Изменение внутреннего состояния callback
/// требует `CodeEditor::invalidate_highlighting`. Паники callback не перехватываются.
pub trait SyntaxDefinition: Send + Sync {
    fn name(&self) -> &str;

    /// Токены в байтах исходной строки без `\n` и состояние для следующей строки.
    /// Допускаются пробелы между диапазонами: они рисуются обычным цветом.
    /// Не меняйте исходный текст ради подсветки.
    /// Для собственного конечного автомата доступен `LineState::Custom(u64)`.
    /// Начальный state — Code; результат должен зависеть от строки и входного
    /// state, а не от порядка вызовов (кеш может повторно использовать строки).
    fn tokenize_line(&self, line: &str, state: LineState) -> (Vec<Token>, LineState);

    fn line_comment_prefix(&self) -> Option<&str> {
        Some("//")
    }

    fn block_comment_delimiters(&self) -> Option<(&str, &str)> {
        Some(("/*", "*/"))
    }

    fn bracket_pairs(&self) -> &[(char, char)] {
        &[('(', ')'), ('{', '}'), ('[', ']')]
    }

    fn auto_indent_after(&self) -> &[char] {
        &['{']
    }

    fn auto_dedent_on(&self) -> &[char] {
        &['}']
    }

    fn auto_close_pairs(&self) -> &[(&str, &str)] {
        &[("(", ")"), ("{", "}"), ("[", "]"), ("\"", "\"")]
    }

    fn is_word_char(&self, c: char) -> bool {
        c.is_alphanumeric() || c == '_'
    }
}

#[derive(Clone, Default)]
pub enum Language {
    None,

    #[default]
    Rust,
    Lua,

    Toml,

    Ron,

    Hex,

    Rhai,

    Json,

    Yaml,

    Xml,

    Asm,

    Sql,

    Diff,

    Ini,

    Dockerfile,

    Markdown,

    Custom(Arc<dyn SyntaxDefinition>),
}

impl std::fmt::Debug for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Language::None => write!(f, "Language::None"),
            Language::Rust => write!(f, "Language::Rust"),
            Language::Lua => write!(f, "Language::Lua"),
            Language::Toml => write!(f, "Language::Toml"),
            Language::Ron => write!(f, "Language::Ron"),
            Language::Hex => write!(f, "Language::Hex"),
            Language::Rhai => write!(f, "Language::Rhai"),
            Language::Json => write!(f, "Language::Json"),
            Language::Yaml => write!(f, "Language::Yaml"),
            Language::Xml => write!(f, "Language::Xml"),
            Language::Asm => write!(f, "Language::Asm"),
            Language::Sql => write!(f, "Language::Sql"),
            Language::Diff => write!(f, "Language::Diff"),
            Language::Ini => write!(f, "Language::Ini"),
            Language::Dockerfile => write!(f, "Language::Dockerfile"),
            Language::Markdown => write!(f, "Language::Markdown"),
            Language::Custom(def) => write!(f, "Language::Custom(\"{}\")", def.name()),
        }
    }
}

impl PartialEq for Language {
    fn eq(&self, other: &Self) -> bool {
        if let (Language::Custom(a), Language::Custom(b)) = (self, other) {
            return Arc::ptr_eq(a, b);
        }
        matches!(
            (self, other),
            (Language::None, Language::None)
                | (Language::Lua, Language::Lua)
                | (Language::Rust, Language::Rust)
                | (Language::Toml, Language::Toml)
                | (Language::Ron, Language::Ron)
                | (Language::Hex, Language::Hex)
                | (Language::Rhai, Language::Rhai)
                | (Language::Json, Language::Json)
                | (Language::Yaml, Language::Yaml)
                | (Language::Xml, Language::Xml)
                | (Language::Asm, Language::Asm)
                | (Language::Sql, Language::Sql)
                | (Language::Diff, Language::Diff)
                | (Language::Ini, Language::Ini)
                | (Language::Dockerfile, Language::Dockerfile)
                | (Language::Markdown, Language::Markdown)
        )
    }
}

impl LineState {
    pub(super) fn comment_depth(self) -> usize {
        match self {
            Self::BlockComment(d) => usize::from(d),
            Self::DeepBlockComment(d) => d,
            _ => 0,
        }
    }
    pub(super) fn comment(depth: usize) -> Self {
        if depth == 0 {
            Self::Code
        } else if let Ok(d) = u16::try_from(depth) {
            Self::BlockComment(d)
        } else {
            Self::DeepBlockComment(depth)
        }
    }
    pub(super) fn raw_hashes(self) -> Option<usize> {
        match self {
            Self::Str {
                raw: true, hashes, ..
            } => Some(usize::from(hashes)),
            Self::DeepRawString { hashes } => Some(hashes),
            _ => None,
        }
    }
    pub(super) fn raw_string(hashes: usize) -> Self {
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

impl Language {
    pub fn name(&self) -> &str {
        match self {
            Language::None => "Plain Text",
            Language::Rust => "Rust",
            Language::Lua => "Lua",
            Language::Toml => "TOML",
            Language::Ron => "RON",
            Language::Rhai => "Rhai",
            Language::Json => "JSON",
            Language::Yaml => "YAML",
            Language::Xml => "XML",
            Language::Asm => "Assembly",
            Language::Hex => "Hex",
            Language::Sql => "SQL",
            Language::Diff => "Diff",
            Language::Ini => "INI",
            Language::Dockerfile => "Dockerfile",
            Language::Markdown => "Markdown",
            Language::Custom(def) => def.name(),
        }
    }

    pub fn builtins() -> &'static [Language] {
        const ALL: &[Language] = &[
            Language::Rust,
            Language::Lua,
            Language::Toml,
            Language::Ron,
            Language::Rhai,
            Language::Json,
            Language::Yaml,
            Language::Xml,
            Language::Asm,
            Language::Hex,
            Language::Sql,
            Language::Diff,
            Language::Ini,
            Language::Dockerfile,
            Language::Markdown,
            Language::None,
        ];
        ALL
    }

    pub fn from_extension(ext: &str) -> Option<Language> {
        let ext = ext.strip_prefix('.').unwrap_or(ext).to_ascii_lowercase();
        Some(match ext.as_str() {
            "rs" => Language::Rust,
            "lua" => Language::Lua,
            "toml" => Language::Toml,
            "ron" => Language::Ron,
            "rhai" => Language::Rhai,
            "json" | "jsonc" | "json5" => Language::Json,
            "yaml" | "yml" => Language::Yaml,
            "xml" | "html" | "htm" | "svg" | "xhtml" => Language::Xml,
            "s" | "asm" | "nasm" => Language::Asm,
            "hex" => Language::Hex,
            "sql" => Language::Sql,
            "diff" | "patch" => Language::Diff,
            "ini" | "cfg" | "conf" | "properties" | "editorconfig" | "gitconfig" | "desktop"
            | "service" | "inf" => Language::Ini,
            "dockerfile" => Language::Dockerfile,
            "md" | "markdown" | "mdown" | "mkd" => Language::Markdown,
            _ => return None,
        })
    }

    pub fn from_path(path: &str) -> Option<Language> {
        let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let stem = file.split('.').next().unwrap_or(file);
        if stem.eq_ignore_ascii_case("Dockerfile") {
            return Some(Language::Dockerfile);
        }
        let ext = file.rsplit_once('.').map(|(_, e)| e)?;
        Language::from_extension(ext)
    }
}

pub use super::token::{Token, TokenKind};

mod common;

pub(in crate::lang) use common::{
    NumberOpts, consume_char_literal, consume_number, scan_block_comment, scan_dq_string_body,
    scan_raw_string_body, scan_until, scan_ws, signed_special_float_len,
};
pub(crate) use common::{is_ident_continue, is_ident_start};

pub struct PlainTextLang;

impl SyntaxDefinition for PlainTextLang {
    fn name(&self) -> &str {
        "Plain Text"
    }

    fn tokenize_line(&self, line: &str, _state: LineState) -> (Vec<Token>, LineState) {
        if line.is_empty() {
            (vec![], LineState::Code)
        } else {
            (
                vec![Token {
                    kind: TokenKind::Identifier,
                    start: 0,
                    len: line.len(),
                }],
                LineState::Code,
            )
        }
    }

    fn line_comment_prefix(&self) -> Option<&str> {
        None
    }
    fn block_comment_delimiters(&self) -> Option<(&str, &str)> {
        None
    }
    fn bracket_pairs(&self) -> &[(char, char)] {
        &[]
    }
    fn auto_indent_after(&self) -> &[char] {
        &[]
    }
    fn auto_dedent_on(&self) -> &[char] {
        &[]
    }
    fn auto_close_pairs(&self) -> &[(&str, &str)] {
        &[]
    }
}

pub fn tokenize_line(line: &str, language: &Language, state: LineState) -> (Vec<Token>, LineState) {
    match language {
        Language::None => PlainTextLang.tokenize_line(line, state),
        Language::Rust => rust::RustLang.tokenize_line(line, state),
        Language::Lua => lua::LuaLang.tokenize_line(line, state),
        Language::Ron => ron::RonLang.tokenize_line(line, state),
        Language::Rhai => rhai::RhaiLang.tokenize_line(line, state),
        Language::Toml => toml::TomlLang.tokenize_line(line, state),
        Language::Json => json::JsonLang.tokenize_line(line, state),
        Language::Yaml => yaml::YamlLang.tokenize_line(line, state),
        Language::Xml => xml::XmlLang.tokenize_line(line, state),
        Language::Hex => hex::HexLang.tokenize_line(line, state),
        Language::Asm => asm::AsmLang.tokenize_line(line, state),
        Language::Sql => sql::SqlLang.tokenize_line(line, state),
        Language::Diff => diff::DiffLang.tokenize_line(line, state),
        Language::Ini => ini::IniLang.tokenize_line(line, state),
        Language::Dockerfile => dockerfile::DockerfileLang.tokenize_line(line, state),
        Language::Markdown => markdown::MarkdownLang.tokenize_line(line, state),
        Language::Custom(def) => def.tokenize_line(line, state),
    }
}

pub fn definition(language: &Language) -> &dyn SyntaxDefinition {
    match language {
        Language::None => &PlainTextLang,
        Language::Rust => &rust::RustLang,
        Language::Lua => &lua::LuaLang,
        Language::Ron => &ron::RonLang,
        Language::Rhai => &rhai::RhaiLang,
        Language::Toml => &toml::TomlLang,
        Language::Json => &json::JsonLang,
        Language::Yaml => &yaml::YamlLang,
        Language::Xml => &xml::XmlLang,
        Language::Hex => &hex::HexLang,
        Language::Asm => &asm::AsmLang,
        Language::Sql => &sql::SqlLang,
        Language::Diff => &diff::DiffLang,
        Language::Ini => &ini::IniLang,
        Language::Dockerfile => &dockerfile::DockerfileLang,
        Language::Markdown => &markdown::MarkdownLang,
        Language::Custom(def) => def.as_ref(),
    }
}

#[cfg(test)]
mod tests;
