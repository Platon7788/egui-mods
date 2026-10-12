//! Шестнадцатеричный дамп: байты `AB`, одиночные ниббл, комментарии `//`.
//! Межстрочного состояния нет.

use super::State;
use super::common::{char_len_at, push};
use crate::token::{Token, TokenKind};

#[cfg(test)]
mod tests;

/// Лексер hex-дампа.
pub struct HexLang;

builtin_syntax!(HexLang, "Hex", indent = [], tokenize);

fn nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        _ => b - b'A' + 10,
    }
}

fn byte_kind(hi: u8, lo: u8) -> TokenKind {
    match (nibble(hi) << 4) | nibble(lo) {
        0x00 => TokenKind::HexNull,
        0xFF => TokenKind::HexFF,
        0x20..=0x7E => TokenKind::HexPrintable,
        _ => TokenKind::HexDefault,
    }
}

fn tokenize(line: &str, _state: State) -> (Vec<Token>, State) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(len / 3 + 1);
    let mut i = 0;
    while i < len {
        let b = bytes[i];
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            push(&mut out, TokenKind::Comment, i, len);
            break;
        }
        if matches!(b, b' ' | b'\t') {
            i += 1;
        } else if b.is_ascii_hexdigit() {
            let start = i;
            if bytes.get(i + 1).is_some_and(u8::is_ascii_hexdigit) {
                i += 2;
                push(&mut out, byte_kind(b, bytes[start + 1]), start, i);
            } else {
                i += 1;
                push(&mut out, TokenKind::Attribute, start, i);
            }
        } else {
            let n = char_len_at(bytes, i);
            push(&mut out, TokenKind::Operator, i, i + n);
            i += n;
        }
    }
    (out, State::Code)
}
