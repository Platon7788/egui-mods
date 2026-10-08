//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::{is_ident_continue, is_ident_start, scan_until, scan_ws};
use crate::lang::{LineState, SyntaxDefinition};
use crate::token::{Token, TokenKind};

mod tables;
#[cfg(test)]
mod tests;
mod tokenize;

pub(super) use tokenize::tokenize;

pub struct AsmLang;

impl SyntaxDefinition for AsmLang {
    fn name(&self) -> &str {
        "Assembly"
    }

    fn tokenize_line(&self, line: &str, _state: LineState) -> (Vec<Token>, LineState) {
        (tokenize(line), LineState::Code)
    }

    fn line_comment_prefix(&self) -> Option<&str> {
        Some(";")
    }
    fn block_comment_delimiters(&self) -> Option<(&str, &str)> {
        None
    }

    fn bracket_pairs(&self) -> &[(char, char)] {
        &[('[', ']'), ('(', ')')]
    }

    fn auto_indent_after(&self) -> &[char] {
        &[':']
    }
    fn auto_dedent_on(&self) -> &[char] {
        &[]
    }

    fn auto_close_pairs(&self) -> &[(&str, &str)] {
        &[("[", "]"), ("(", ")"), ("\"", "\""), ("'", "'")]
    }
}
