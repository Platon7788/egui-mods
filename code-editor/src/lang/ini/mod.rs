//! INI и родственные форматы (`.cfg`, `.conf`, `.properties`, `.desktop`):
//! секции, `key = value` / `key: value`, переменные, строки, комментарии
//! `;` и `#` (только после пробела). Значение продолжается на следующей
//! строке после нечётного числа `\` в конце, если строка не кончилась
//! комментарием.

use super::State;
use super::common::{
    NumberStyle, char_len_at, ends_with_odd_backslashes, is_ident_start, push, scan_ident,
    scan_number, skip_blanks,
};
use crate::token::{Token, TokenKind};

#[cfg(test)]
mod tests;

/// Лексер INI.
pub struct IniLang;

builtin_syntax!(IniLang, "INI", indent = [], tokenize);

fn is_keyword(word: &str) -> bool {
    ["true", "false", "yes", "no", "on", "off", "none", "null"]
        .iter()
        .any(|keyword| word.eq_ignore_ascii_case(keyword))
}

fn is_comment_start(bytes: &[u8], i: usize) -> bool {
    matches!(bytes[i], b';' | b'#') && (i == 0 || matches!(bytes[i - 1], b' ' | b'\t'))
}

fn is_number_start(bytes: &[u8], i: usize) -> bool {
    let digit_at = |j: usize| bytes.get(j).is_some_and(u8::is_ascii_digit);
    match bytes[i] {
        b'0'..=b'9' => true,
        b'.' => digit_at(i + 1),
        b'-' | b'+' => digit_at(i + 1) || (bytes.get(i + 1) == Some(&b'.') && digit_at(i + 2)),
        _ => false,
    }
}

/// `%NAME%` в позиции `i`: конец переменной.
fn scan_percent_var(bytes: &[u8], i: usize) -> Option<usize> {
    let start = i + 1;
    if !bytes.get(start).copied().is_some_and(is_ident_start) {
        return None;
    }
    let end = scan_ident(bytes, start);
    (bytes.get(end) == Some(&b'%')).then_some(end + 1)
}

/// Строка в кавычках; в `"..."` escape-последовательности выделяются отдельно.
fn scan_string(bytes: &[u8], mut i: usize, out: &mut Vec<Token>) -> usize {
    let len = bytes.len();
    let quote = bytes[i];
    let mut run = i;
    i += 1;
    while i < len {
        let b = bytes[i];
        if quote == b'"' && b == b'\\' {
            push(out, TokenKind::String, run, i);
            let escape = i;
            i += 1;
            if i < len {
                i += char_len_at(bytes, i);
            }
            push(out, TokenKind::CharLit, escape, i);
            run = i;
        } else if b == quote {
            i += 1;
            break;
        } else {
            i += char_len_at(bytes, i);
        }
    }
    push(out, TokenKind::String, run, i);
    i
}

/// Значение до конца строки. Возвращает `true`, если строка закончилась комментарием.
fn scan_value(line: &str, mut i: usize, out: &mut Vec<Token>) -> bool {
    let bytes = line.as_bytes();
    let len = bytes.len();
    while i < len {
        let b = bytes[i];
        if matches!(b, b' ' | b'\t') {
            i += 1;
        } else if is_comment_start(bytes, i) {
            push(out, TokenKind::Comment, i, len);
            return true;
        } else if b == b'"' || b == b'\'' {
            i = scan_string(bytes, i, out);
        } else if b == b'$' && bytes.get(i + 1) == Some(&b'{') {
            let end = bytes[i..]
                .iter()
                .position(|&c| c == b'}')
                .map_or(len, |p| i + p + 1);
            push(out, TokenKind::MacroCall, i, end);
            i = end;
        } else if b == b'$' && bytes.get(i + 1).copied().is_some_and(is_ident_start) {
            let end = scan_ident(bytes, i + 1);
            push(out, TokenKind::MacroCall, i, end);
            i = end;
        } else if b == b'%'
            && let Some(end) = scan_percent_var(bytes, i)
        {
            push(out, TokenKind::MacroCall, i, end);
            i = end;
        } else if is_number_start(bytes, i) {
            let sign = usize::from(matches!(b, b'-' | b'+'));
            let end = scan_number(bytes, i + sign, NumberStyle::RUST);
            push(out, TokenKind::Number, i, end);
            i = end;
        } else {
            let start = i;
            while i < len && !matches!(bytes[i], b' ' | b'\t') {
                i += 1;
            }
            if i == start {
                i += char_len_at(bytes, i);
            }
            if is_keyword(&line[start..i]) {
                push(out, TokenKind::Keyword, start, i);
            }
        }
    }
    false
}

/// Заголовок секции `[name]` или `[remote "origin"]`; хвост — значение.
fn scan_section(line: &str, mut i: usize, out: &mut Vec<Token>) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    loop {
        let start = i;
        while i < len && bytes[i] != b'"' && bytes[i] != b']' {
            i += 1;
        }
        if bytes.get(i) == Some(&b']') {
            i += 1;
            push(out, TokenKind::Attribute, start, i);
            break;
        }
        push(out, TokenKind::Attribute, start, i);
        if i >= len {
            break;
        }
        i = scan_string(bytes, i, out);
    }
    scan_value(line, i, out);
}

fn tokenize(line: &str, state: State) -> (Vec<Token>, State) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(8);
    let start = skip_blanks(bytes, 0);

    // Продолжение целиком — значение; пустая строка его завершает.
    let in_continuation = state == State::Continuation;
    if start >= len {
        return (out, State::Code);
    }
    let ended_in_comment = if in_continuation {
        scan_value(line, 0, &mut out)
    } else if matches!(bytes[start], b';' | b'#') {
        push(&mut out, TokenKind::Comment, start, len);
        return (out, State::Code);
    } else if bytes[start] == b'[' {
        scan_section(line, start, &mut out);
        return (out, State::Code);
    } else {
        let sep = bytes[start..]
            .iter()
            .position(|b| matches!(b, b'=' | b':' | b';' | b'#'))
            .map_or(len, |p| start + p);
        let mut value_start = start;
        if matches!(bytes.get(sep), Some(b'=' | b':')) {
            let key_end = start + line[start..sep].trim_end_matches([' ', '\t']).len();
            push(&mut out, TokenKind::Attribute, start, key_end);
            push(&mut out, TokenKind::Operator, sep, sep + 1);
            value_start = sep + 1;
        }
        scan_value(line, value_start, &mut out)
    };

    let continues = !ended_in_comment && ends_with_odd_backslashes(bytes);
    (
        out,
        if continues {
            State::Continuation
        } else {
            State::Code
        },
    )
}
