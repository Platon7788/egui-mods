//! JSON, JSONC и JSON5: комментарии, строки в обеих кавычках, ключи без
//! кавычек, `0x`-числа, `Infinity`/`NaN`. Межстрочное состояние — только
//! незакрытый блочный комментарий.

use super::common::{
    Escape, NumberStyle, char_len_at, find_end, is_ident_continue, is_ident_start, next_non_blank,
    push, scan_ident, scan_number, scan_quoted,
};
use super::State;
use crate::token::{Token, TokenKind};

#[cfg(test)]
mod tests;

/// Лексер JSON/JSON5.
pub struct JsonLang;

builtin_syntax!(JsonLang, "JSON", indent = ['{', '['], tokenize);

/// Число JSON5 в позиции `i`: знак, `Infinity`/`NaN`, `.5`, `5.`, `0x1F`.
fn scan_json5_number(bytes: &[u8], i: usize) -> Option<usize> {
    let body = i + usize::from(matches!(bytes[i], b'+' | b'-'));
    for word in [&b"Infinity"[..], b"NaN"] {
        if bytes[body..].starts_with(word) {
            let end = body + word.len();
            return bytes
                .get(end)
                .is_none_or(|&b| !is_ident_continue(b))
                .then_some(end);
        }
    }
    let end = scan_number(bytes, body, NumberStyle::JSON5);
    (end > body).then_some(end)
}

fn tokenize(line: &str, state: State) -> (Vec<Token>, State) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(16);
    let mut i = 0;

    if matches!(state, State::BlockComment(_)) {
        match find_end(bytes, 0, b"*/") {
            Some(end) => {
                push(&mut out, TokenKind::Comment, 0, end);
                i = end;
            }
            None => {
                push(&mut out, TokenKind::Comment, 0, len);
                return (out, state);
            }
        }
    }

    while i < len {
        let b = bytes[i];
        match b {
            b' ' | b'\t' => i += 1,
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                push(&mut out, TokenKind::Comment, i, len);
                break;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => match find_end(bytes, i + 2, b"*/") {
                Some(end) => {
                    push(&mut out, TokenKind::Comment, i, end);
                    i = end;
                }
                None => {
                    push(&mut out, TokenKind::Comment, i, len);
                    return (out, State::BlockComment(1));
                }
            },
            b'"' | b'\'' => {
                let (end, _) = scan_quoted(bytes, i + 1, b, Escape::Backslash);
                let kind = if next_non_blank(bytes, end) == Some(b':') {
                    TokenKind::Attribute
                } else {
                    TokenKind::String
                };
                push(&mut out, kind, i, end);
                i = end;
            }
            b':' => {
                push(&mut out, TokenKind::Operator, i, i + 1);
                i += 1;
            }
            b'{' | b'}' | b'[' | b']' | b',' => {
                push(&mut out, TokenKind::Punctuation, i, i + 1);
                i += 1;
            }
            _ => {
                let number_start =
                    b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'I' | b'N');
                if number_start && let Some(end) = scan_json5_number(bytes, i) {
                    push(&mut out, TokenKind::Number, i, end);
                    i = end;
                } else if is_ident_start(b) {
                    let end = scan_ident(bytes, i);
                    let kind = if next_non_blank(bytes, end) == Some(b':') {
                        Some(TokenKind::Attribute)
                    } else if matches!(&line[i..end], "true" | "false" | "null") {
                        Some(TokenKind::Keyword)
                    } else {
                        None
                    };
                    if let Some(kind) = kind {
                        push(&mut out, kind, i, end);
                    }
                    i = end;
                } else {
                    i += char_len_at(bytes, i);
                }
            }
        }
    }
    (out, State::Code)
}
