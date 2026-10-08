//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
#[cfg(test)]
mod tests;
mod tokenize;

use crate::lang::{LineState, SyntaxDefinition};
use crate::token::Token;

pub struct IniLang;

impl SyntaxDefinition for IniLang {
    fn name(&self) -> &str {
        "INI"
    }

    fn tokenize_line(&self, line: &str, state: LineState) -> (Vec<Token>, LineState) {
        // Лексический view без CR из CRLF; offsets и исходный документ не меняются.
        let line = line.strip_suffix('\r').unwrap_or(line);
        tokenize::tokenize(line, state)
    }

    fn line_comment_prefix(&self) -> Option<&str> {
        Some(";")
    }
    fn block_comment_delimiters(&self) -> Option<(&str, &str)> {
        None
    }

    fn bracket_pairs(&self) -> &[(char, char)] {
        &[('[', ']'), ('{', '}')]
    }
    fn auto_indent_after(&self) -> &[char] {
        &[]
    }
    fn auto_dedent_on(&self) -> &[char] {
        &[]
    }
    fn auto_close_pairs(&self) -> &[(&str, &str)] {
        &[("[", "]"), ("{", "}"), ("\"", "\""), ("'", "'")]
    }

    fn is_word_char(&self, c: char) -> bool {
        c.is_alphanumeric() || c == '_' || c == '-' || c == '.'
    }
}
