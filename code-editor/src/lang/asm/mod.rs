//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::{is_ident_continue, is_ident_start, scan_until, scan_ws};
use crate::lang::State;
use crate::token::{Token, TokenKind};

mod tables;
#[cfg(test)]
mod tests;
mod tokenize;

pub(super) use tokenize::tokenize;

pub struct AsmLang;

builtin_syntax!(AsmLang, "Assembly", indent = [':'], lex);

fn lex(line: &str, _state: State) -> (Vec<Token>, State) {
    (tokenize(line), State::Code)
}

