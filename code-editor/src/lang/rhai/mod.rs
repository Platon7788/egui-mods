//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::{NumberOpts, consume_char_literal, consume_number, is_ident_continue, is_ident_start};
use crate::token::{Token, TokenKind};

#[cfg(test)]
mod tests;
mod tokenize;

pub(super) use tokenize::tokenize;

pub struct RhaiLang;

builtin_syntax!(RhaiLang, "Rhai", indent = ['{'], tokenize);

