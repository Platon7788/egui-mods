//! RON (Rusty Object Notation): поля, строки (в том числе многострочные и
//! raw), числа со знаком и префиксом, комментарии `//` и вложенные `/* */`.

use super::common::{
    Escape, NumberStyle, char_len_at, is_ident_start, next_non_blank, push, scan_char_literal,
    scan_ident, scan_nested_comment, scan_number, scan_quoted, scan_range_operator,
    scan_raw_string, signed_special_float_len,
};
use super::State;
use crate::token::{Token, TokenKind};

#[cfg(test)]
mod tests;

/// Лексер RON.
pub struct RonLang;

builtin_syntax!(RonLang, "RON", indent = ['(', '{', '['], tokenize);

fn scan_string(bytes: &[u8], from: usize) -> (usize, bool) {
    scan_quoted(bytes, from, b'"', Escape::Backslash)
}

/// Начало числа: цифра, `.5`, либо знак перед ними.
fn is_number_start(bytes: &[u8], i: usize) -> bool {
    let digit_at = |j: usize| bytes.get(j).is_some_and(u8::is_ascii_digit);
    match bytes[i] {
        b'0'..=b'9' => true,
        b'.' => digit_at(i + 1),
        b'-' | b'+' => digit_at(i + 1) || (bytes.get(i + 1) == Some(&b'.') && digit_at(i + 2)),
        _ => false,
    }
}

fn tokenize(line: &str, state: State) -> (Vec<Token>, State) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(16);
    let mut i = 0;
    let mut depth = 0;

    match state {
        State::Quoted { quote: b'"' } => {
            let (end, closed) = scan_string(bytes, 0);
            push(&mut out, TokenKind::String, 0, end);
            if !closed {
                return (out, state);
            }
            i = end;
        }
        State::RawString { hashes } => {
            let (end, closed) = scan_raw_string(bytes, 0, hashes);
            push(&mut out, TokenKind::String, 0, end);
            if !closed {
                return (out, state);
            }
            i = end;
        }
        State::BlockComment(d) => depth = d,
        _ => {}
    }

    while i < len {
        if depth > 0 {
            let start = i;
            (i, depth) = scan_nested_comment(bytes, i, depth);
            push(&mut out, TokenKind::Comment, start, i);
            continue;
        }
        let b = bytes[i];
        let next = bytes.get(i + 1).copied();
        match b {
            b' ' | b'\t' => i += 1,
            b'/' if next == Some(b'/') => {
                push(&mut out, TokenKind::Comment, i, len);
                return (out, State::Code);
            }
            b'/' if next == Some(b'*') => {
                let start = i;
                (i, depth) = scan_nested_comment(bytes, i + 2, 1);
                push(&mut out, TokenKind::Comment, start, i);
            }
            b'#' if next == Some(b'!') => {
                let start = i;
                let mut brackets = 0usize;
                while i < len {
                    match bytes[i] {
                        b'[' => brackets += 1,
                        b']' => {
                            brackets = brackets.saturating_sub(1);
                            if brackets == 0 {
                                i += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                push(&mut out, TokenKind::Attribute, start, i);
            }
            b'"' => {
                let start = i;
                let (end, closed) = scan_string(bytes, i + 1);
                i = end;
                if !closed {
                    push(&mut out, TokenKind::String, start, i);
                    return (out, State::Quoted { quote: b'"' });
                }
                let kind = if next_non_blank(bytes, i) == Some(b':') {
                    TokenKind::Attribute
                } else {
                    TokenKind::String
                };
                push(&mut out, kind, start, i);
            }
            b'r' if matches!(next, Some(b'"' | b'#'))
                && raw_string_open(bytes, i).is_some() =>
            {
                let hashes = raw_string_open(bytes, i).unwrap_or(0);
                let (end, closed) = scan_raw_string(bytes, i + 2 + hashes, hashes);
                push(&mut out, TokenKind::String, i, end);
                i = end;
                if !closed {
                    return (out, State::RawString { hashes });
                }
            }
            b'\'' => {
                if let Some(end) = scan_char_literal(line, i) {
                    push(&mut out, TokenKind::CharLit, i, end);
                    i = end;
                } else {
                    i += 1;
                }
            }
            b'.' if next == Some(b'.') => {
                let n = scan_range_operator(bytes, i);
                push(&mut out, TokenKind::Operator, i, i + n);
                i += n;
            }
            b':' | b'=' => {
                push(&mut out, TokenKind::Operator, i, i + 1);
                i += 1;
            }
            b'(' | b')' | b'{' | b'}' | b'[' | b']' | b',' | b';' => {
                push(&mut out, TokenKind::Punctuation, i, i + 1);
                i += 1;
            }
            _ => {
                if let Some(n) = signed_special_float_len(bytes, i, b"NaN") {
                    push(&mut out, TokenKind::Number, i, i + n);
                    i += n;
                } else if is_number_start(bytes, i) {
                    let sign = usize::from(matches!(b, b'-' | b'+'));
                    let end = scan_number(bytes, i + sign, NumberStyle::RUST);
                    push(&mut out, TokenKind::Number, i, end);
                    i = end;
                } else if is_ident_start(b) {
                    let start = i;
                    i = scan_ident(bytes, i);
                    let word = &line[start..i];
                    let kind = if matches!(word, "true" | "false") {
                        Some(TokenKind::Keyword)
                    } else if next_non_blank(bytes, i) == Some(b':') {
                        Some(TokenKind::Attribute)
                    } else if matches!(word, "inf" | "NaN") {
                        Some(TokenKind::Number)
                    } else if b.is_ascii_uppercase() {
                        Some(TokenKind::TypeName)
                    } else {
                        None
                    };
                    if let Some(kind) = kind {
                        push(&mut out, kind, start, i);
                    }
                } else if matches!(b, b'-' | b'+') {
                    push(&mut out, TokenKind::Operator, i, i + 1);
                    i += 1;
                } else if b == b'.' {
                    push(&mut out, TokenKind::Punctuation, i, i + 1);
                    i += 1;
                } else {
                    i += char_len_at(bytes, i);
                }
            }
        }
    }
    let next = if depth > 0 {
        State::BlockComment(depth)
    } else {
        State::Code
    };
    (out, next)
}

/// `r"` / `r#"` в позиции `i`: число решёток.
fn raw_string_open(bytes: &[u8], i: usize) -> Option<usize> {
    let hashes = bytes[i + 1..].iter().take_while(|&&b| b == b'#').count();
    (bytes.get(i + 1 + hashes) == Some(&b'"')).then_some(hashes)
}
