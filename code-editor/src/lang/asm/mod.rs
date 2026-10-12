//! Ассемблер x86 (Intel/NASM, AT&T/GAS, MASM): мнемоники, регистры,
//! директивы, метки, числа с префиксом и суффиксом, строки, комментарии
//! `;`, `#`, `//` и блочные `/* */` (переносятся между строками).

use super::State;
use super::common::{
    Escape, NumberStyle, char_len_at, find_end, fold_ascii, is_ident_continue, is_ident_start,
    push, scan_ident, scan_number, scan_quoted,
};
use crate::token::{Token, TokenKind};

mod tables;
#[cfg(test)]
mod tests;

/// Лексер ассемблера.
pub struct AsmLang;

builtin_syntax!(AsmLang, "Assembly", indent = [':'], tokenize);

/// Длиннейшее слово таблиц короче буфера; более длинное не бывает ключевым.
const FOLD_CAPACITY: usize = 24;

/// Класс слова из таблицы; `word` — как написано.
fn classify(word: &str) -> Option<TokenKind> {
    let mut buf = [0; FOLD_CAPACITY];
    let folded = fold_ascii(word, false, &mut buf)?;
    // Директивы MASM — только точное написание в верхнем регистре.
    let class = tables::lookup(folded).or_else(|| {
        if folded == word {
            None
        } else {
            tables::lookup(word)
        }
    })?;
    Some(match class {
        tables::Class::Register => TokenKind::TypeName,
        tables::Class::Mnemonic => TokenKind::Keyword,
        tables::Class::Directive => TokenKind::Attribute,
    })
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
        let next = bytes.get(i + 1).copied();
        match b {
            b' ' | b'\t' => i += 1,
            b';' | b'#' => {
                push(&mut out, TokenKind::Comment, i, len);
                break;
            }
            b'/' if next == Some(b'/') => {
                push(&mut out, TokenKind::Comment, i, len);
                break;
            }
            b'/' if next == Some(b'*') => match find_end(bytes, i + 2, b"*/") {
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
                push(&mut out, TokenKind::String, i, end);
                i = end;
            }
            b'%' if next.is_some_and(is_ident_start) => {
                let end = scan_ident(bytes, i + 1);
                let word = &line[i..end];
                let kind = if classify(word) == Some(TokenKind::Attribute) {
                    TokenKind::Attribute
                } else {
                    TokenKind::TypeName
                };
                push(&mut out, kind, i, end);
                i = end;
            }
            b'$' => {
                let mut end = i + 1;
                if next.is_some_and(|n| n.is_ascii_digit() || matches!(n, b'-' | b'+')) {
                    end += usize::from(matches!(next, Some(b'-' | b'+')));
                    end = scan_number(bytes, end, NumberStyle::ASM);
                    push(&mut out, TokenKind::Number, i, end);
                } else if next.is_some_and(is_ident_start) {
                    end = scan_ident(bytes, end);
                } else {
                    push(&mut out, TokenKind::Operator, i, end);
                }
                i = end;
            }
            b'0'..=b'9' | b'-' if b != b'-' || next.is_some_and(|n| n.is_ascii_digit()) => {
                let digits = if b == b'-' { i + 1 } else { i };
                let mut end = scan_number(bytes, digits, NumberStyle::ASM);
                // Суффикс системы счисления: `0FFh`, `101b`, `17o`, `9d`.
                if bytes
                    .get(end)
                    .is_some_and(|c| matches!(c.to_ascii_lowercase(), b'h' | b'b' | b'o' | b'd'))
                    && bytes.get(end + 1).is_none_or(|&c| !is_ident_continue(c))
                {
                    end += 1;
                }
                push(&mut out, TokenKind::Number, i, end);
                i = end;
            }
            b'.' if next.is_some_and(|n| is_ident_start(n) || n == b'.') => {
                let mut end = i + 1;
                while end < len && (is_ident_continue(bytes[end]) || bytes[end] == b'.') {
                    end += 1;
                }
                if bytes.get(end) == Some(&b':') {
                    end += 1;
                    push(&mut out, TokenKind::MacroCall, i, end);
                } else {
                    push(&mut out, TokenKind::Attribute, i, end);
                }
                i = end;
            }
            _ if is_ident_start(b) => {
                let mut end = scan_ident(bytes, i);
                if bytes.get(end) == Some(&b':') {
                    end += 1;
                    push(&mut out, TokenKind::MacroCall, i, end);
                } else if let Some(kind) = classify(&line[i..end]) {
                    push(&mut out, kind, i, end);
                }
                i = end;
            }
            b'+' | b'-' | b'*' | b'/' | b'=' | b'!' | b'<' | b'>' | b'&' | b'|' | b'^' | b'~' => {
                push(&mut out, TokenKind::Operator, i, i + 1);
                i += 1;
            }
            b'(' | b')' | b'[' | b']' | b'{' | b'}' | b':' | b',' | b'.' | b'@' => {
                push(&mut out, TokenKind::Punctuation, i, i + 1);
                i += 1;
            }
            _ => i += char_len_at(bytes, i),
        }
    }
    (out, State::Code)
}
