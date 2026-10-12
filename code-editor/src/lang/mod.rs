//! Языки и лексеры редактора: 15 встроенных, простой текст и пользовательские.
//!
//! Встроенный язык — каталог с `mod.rs` (структура, лексер) и `tests.rs`.
//! Лексер — функция `fn(line, State) -> (Vec<Token>, State)`: результат
//! зависит только от строки и входного состояния. Перевод строки `\r` из CRLF
//! отрезается один раз в [`builtin_syntax!`], токены его не покрывают.

use std::sync::Arc;

/// Реализует [`SyntaxDefinition`] для встроенного языка.
///
/// `$lex` — `fn(&str, State) -> (Vec<Token>, State)`. Хвостовой `\r` строки
/// отрезается до вызова лексера: токены CRLF-строки равны токенам LF-строки.
macro_rules! builtin_syntax {
    ($ty:ty, $name:literal, indent = $indent:expr, $lex:path) => {
        impl $crate::lang::SyntaxDefinition for $ty {
            fn name(&self) -> &str {
                $name
            }

            fn tokenize_line(
                &self,
                line: &str,
                state: $crate::lang::LineState,
            ) -> (Vec<$crate::token::Token>, $crate::lang::LineState) {
                let line = line.strip_suffix('\r').unwrap_or(line);
                let (tokens, next) = $lex(line, $crate::lang::State::from(state));
                (tokens, next.into())
            }

            fn auto_indent_after(&self) -> &[char] {
                &$indent
            }
        }
    };
}

pub mod asm;
mod common;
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
mod scan;
mod state;
pub mod sql;
#[cfg(test)]
mod testutil;
#[cfg(test)]
mod deep_state;
#[cfg(test)]
mod invariants;
#[cfg(test)]
mod regressions;
#[cfg(test)]
mod tests;
pub mod toml;
pub mod xml;
pub mod yaml;

use std::fmt;

pub use super::token::{Token, TokenKind};
pub use state::{BuiltinState, LineState};
pub(crate) use state::State;

pub(crate) use common::{is_ident_continue, is_ident_start};
pub(in crate::lang) use common::{
    NumberOpts, consume_char_literal, consume_number, scan_block_comment, scan_dq_string_body,
    scan_raw_string_body, scan_until, scan_ws, signed_special_float_len,
};

/// Пользовательская подсветка с переносом состояния между строками.
///
/// Callback вызывается при изменении текста/языка/цветов/шрифта, не на
/// каждом неизменённом кадре. Изменение внутреннего состояния callback
/// требует `CodeEditor::invalidate_highlighting`. Паники callback не перехватываются.
pub trait SyntaxDefinition: Send + Sync {
    /// Название языка для интерфейса.
    fn name(&self) -> &str;

    /// Токены в байтах исходной строки без `\n` и состояние для следующей строки.
    ///
    /// Допускаются пробелы и любые промежутки между диапазонами: они рисуются
    /// обычным цветом, поэтому `Whitespace`-токены излишни. Не меняйте исходный
    /// текст ради подсветки. Для собственного конечного автомата доступен
    /// [`LineState::Custom`]. Начальное состояние — [`LineState::Code`];
    /// результат обязан зависеть только от строки и входного состояния, а не от
    /// порядка вызовов (кеш может повторно использовать строки).
    fn tokenize_line(&self, line: &str, state: LineState) -> (Vec<Token>, LineState);

    /// Как [`tokenize_line`](Self::tokenize_line), но дописывает токены в `out`:
    /// вызывающий переиспользует буфер между строками. Реализация по умолчанию
    /// вызывает `tokenize_line`; переопределяйте, если лексер умеет писать в
    /// буфер без промежуточного `Vec`.
    fn tokenize_line_into(&self, line: &str, state: LineState, out: &mut Vec<Token>) -> LineState {
        let (tokens, next) = self.tokenize_line(line, state);
        out.extend(tokens);
        next
    }

    /// Символы в конце строки, после которых Enter добавляет отступ.
    fn auto_indent_after(&self) -> &[char] {
        &['{']
    }
}

macro_rules! languages {
    ($($(#[$meta:meta])* $variant:ident => $definition:expr,)*) => {
        /// Язык подсветки: встроенный, простой текст или пользовательский.
        #[derive(Clone, Default)]
        pub enum Language {
            $($(#[$meta])* $variant,)*
            /// Пользовательский лексер; равенство — по идентичности `Arc`.
            Custom(Arc<dyn SyntaxDefinition>),
        }

        impl Language {
            /// Встроенные языки в порядке меню; без `Custom`.
            pub fn builtins() -> &'static [Language] {
                const ALL: &[Language] = &[$(Language::$variant,)*];
                ALL
            }
        }

        /// Определение языка: единственная таблица диспетчеризации.
        pub fn definition(language: &Language) -> &dyn SyntaxDefinition {
            match language {
                $(Language::$variant => &$definition,)*
                Language::Custom(def) => def.as_ref(),
            }
        }

        impl fmt::Debug for Language {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                match self {
                    $(Language::$variant => f.write_str(concat!("Language::", stringify!($variant))),)*
                    Language::Custom(def) => write!(f, "Language::Custom({:?})", def.name()),
                }
            }
        }
    };
}

languages! {
    /// Rust.
    #[default]
    Rust => rust::RustLang,
    /// Lua 5.4/5.5.
    Lua => lua::LuaLang,
    /// TOML.
    Toml => toml::TomlLang,
    /// RON (Rusty Object Notation).
    Ron => ron::RonLang,
    /// Rhai.
    Rhai => rhai::RhaiLang,
    /// JSON, JSONC и JSON5.
    Json => json::JsonLang,
    /// YAML.
    Yaml => yaml::YamlLang,
    /// XML и HTML.
    Xml => xml::XmlLang,
    /// Ассемблер (x86 NASM/GAS/MASM).
    Asm => asm::AsmLang,
    /// Шестнадцатеричный дамп.
    Hex => hex::HexLang,
    /// SQL.
    Sql => sql::SqlLang,
    /// Unified diff.
    Diff => diff::DiffLang,
    /// INI и родственные форматы.
    Ini => ini::IniLang,
    /// Dockerfile.
    Dockerfile => dockerfile::DockerfileLang,
    /// Markdown.
    Markdown => markdown::MarkdownLang,
    /// Простой текст без подсветки.
    None => PlainTextLang,
}

impl PartialEq for Language {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Language::Custom(a), Language::Custom(b)) => Arc::ptr_eq(a, b),
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }
}

impl Eq for Language {}

impl Language {
    /// Название языка для интерфейса.
    pub fn name(&self) -> &str {
        definition(self).name()
    }

    /// Язык по расширению файла (с точкой или без, без учёта регистра).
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

    /// Язык по пути к файлу: расширение либо имя `Dockerfile`.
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

/// Простой текст: токенов нет, строка рисуется обычным цветом.
pub struct PlainTextLang;

builtin_syntax!(PlainTextLang, "Plain Text", indent = [], plain_text);

fn plain_text(_line: &str, _state: State) -> (Vec<Token>, State) {
    (Vec::new(), State::Code)
}

/// Токенизировать строку языка `language` с входным состоянием `state`.
pub fn tokenize_line(line: &str, language: &Language, state: LineState) -> (Vec<Token>, LineState) {
    definition(language).tokenize_line(line, state)
}
