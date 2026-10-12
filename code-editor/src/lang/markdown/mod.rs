//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use crate::lang::State;
use crate::token::{Token, TokenKind};

mod block;
mod inline;
#[cfg(test)]
mod tests;

use block::{tokenize_fenced, tokenize_normal};

pub struct MarkdownLang;

builtin_syntax!(MarkdownLang, "Markdown", indent = [], lex);

fn lex(line: &str, state: State) -> (Vec<Token>, State) {
    match state {
        State::Fenced { fence, count } => tokenize_fenced(line, fence, count),
        _ => tokenize_normal(line),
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
