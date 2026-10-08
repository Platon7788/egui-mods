//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use crate::lang::{LineState, SyntaxDefinition};
use crate::token::{Token, TokenKind};

mod block;
mod inline;
#[cfg(test)]
mod tests;

use block::{tokenize_fenced, tokenize_normal};

pub struct MarkdownLang;

impl SyntaxDefinition for MarkdownLang {
    fn name(&self) -> &str {
        "Markdown"
    }

    fn tokenize_line(&self, line: &str, state: LineState) -> (Vec<Token>, LineState) {
        // Лексический view без CR из CRLF; offsets и исходный документ не меняются.
        let line = line.strip_suffix('\r').unwrap_or(line);
        match state {
            LineState::Fenced { fence, count } => tokenize_fenced(line, fence, count),
            _ => tokenize_normal(line),
        }
    }

    fn line_comment_prefix(&self) -> Option<&str> {
        None
    }
    fn block_comment_delimiters(&self) -> Option<(&str, &str)> {
        Some(("<!--", "-->"))
    }

    fn bracket_pairs(&self) -> &[(char, char)] {
        &[('[', ']'), ('(', ')')]
    }

    fn auto_indent_after(&self) -> &[char] {
        &[]
    }
    fn auto_dedent_on(&self) -> &[char] {
        &[]
    }

    fn auto_close_pairs(&self) -> &[(&str, &str)] {
        &[("[", "]"), ("(", ")"), ("`", "`")]
    }
}

#[inline]
fn tok(kind: TokenKind, start: usize, end: usize) -> Token {
    Token {
        kind,
        start,
        len: end - start,
    }
}
