//! TOML: заголовки таблиц, dotted-ключи, строки (в том числе многострочные
//! `"""`/`'''`), даты, числа с префиксами. Межстрочное состояние — только
//! тело незакрытой тройной строки.

use super::State;
use super::common::{
    Escape, NumberStyle, char_len_at, push, scan_number, scan_quoted, signed_special_float_len,
    skip_blanks,
};
use crate::token::{Token, TokenKind};

#[cfg(test)]
mod tests;

/// Лексер TOML.
pub struct TomlLang;

builtin_syntax!(TomlLang, "TOML", indent = [], tokenize);

fn is_bare_key_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')
}

fn scan_bare_key(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && is_bare_key_byte(bytes[i]) {
        i += 1;
    }
    i
}

fn escape_of(quote: u8) -> Escape {
    if quote == b'"' {
        Escape::Backslash
    } else {
        Escape::None
    }
}

/// Конец тела тройной строки: закрывает последняя тройка в серии из 3–5
/// кавычек (до двух лишних кавычек перед ней — содержимое).
fn scan_triple_body(bytes: &[u8], from: usize, quote: u8) -> (usize, bool) {
    let len = bytes.len();
    let mut i = from;
    while i < len {
        let b = bytes[i];
        if b == b'\\' && quote == b'"' {
            i = (i + 2).min(len);
        } else if b == quote {
            let run = bytes[i..]
                .iter()
                .take(5)
                .take_while(|&&c| c == quote)
                .count();
            if run >= 3 {
                return (i + run.min(5), true);
            }
            i += run;
        } else {
            i += 1;
        }
    }
    (len, false)
}

/// Заголовок таблицы `[a."b]".c]` / `[[a]]`: квотированные ключи не
/// участвуют в балансе скобок.
fn scan_table_header(bytes: &[u8], start: usize) -> usize {
    let len = bytes.len();
    let mut i = start;
    let mut depth = 0usize;
    while i < len {
        match bytes[i] {
            b'[' => depth += 1,
            b']' => {
                depth = depth.saturating_sub(1);
                i += 1;
                if depth == 0 {
                    break;
                }
                continue;
            }
            q @ (b'"' | b'\'') => {
                i = scan_quoted(bytes, i + 1, q, escape_of(q)).0;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    i
}

fn digits(bytes: &[u8], start: usize, count: usize) -> bool {
    bytes
        .get(start..start + count)
        .is_some_and(|d| d.iter().all(u8::is_ascii_digit))
}

fn match_date(bytes: &[u8], p: usize) -> Option<usize> {
    let dash = |o| bytes.get(p + o) == Some(&b'-');
    (digits(bytes, p, 4)
        && dash(4)
        && digits(bytes, p + 5, 2)
        && dash(7)
        && digits(bytes, p + 8, 2))
    .then_some(p + 10)
}

fn match_time(bytes: &[u8], p: usize) -> Option<usize> {
    if digits(bytes, p, 2)
        && bytes.get(p + 2) == Some(&b':')
        && digits(bytes, p + 3, 2)
        && bytes.get(p + 5) == Some(&b':')
        && digits(bytes, p + 6, 2)
    {
        let mut e = p + 8;
        if bytes.get(e) == Some(&b'.') && digits(bytes, e + 1, 1) {
            e += 1;
            while bytes.get(e).is_some_and(u8::is_ascii_digit) {
                e += 1;
            }
        }
        Some(e)
    } else {
        None
    }
}

fn match_offset(bytes: &[u8], p: usize) -> Option<usize> {
    match bytes.get(p) {
        Some(b'Z' | b'z') => Some(p + 1),
        Some(b'+' | b'-')
            if digits(bytes, p + 1, 2)
                && bytes.get(p + 3) == Some(&b':')
                && digits(bytes, p + 4, 2) =>
        {
            Some(p + 6)
        }
        _ => None,
    }
}

fn match_datetime(bytes: &[u8], i: usize) -> Option<usize> {
    let Some(after_date) = match_date(bytes, i) else {
        return match_time(bytes, i);
    };
    let sep_ok = matches!(bytes.get(after_date), Some(b'T' | b't' | b' '));
    match sep_ok.then(|| match_time(bytes, after_date + 1)).flatten() {
        Some(t) => Some(match_offset(bytes, t).unwrap_or(t)),
        None => Some(after_date),
    }
}

/// Ведёт ли путь ключей начиная с `j` (пробелы, `.`, сегменты) к `=`.
/// Результат кешируется: все сегменты dotted-ключа делят один просмотр хвоста.
fn key_path_reaches_eq(bytes: &[u8], mut j: usize, cached: &mut Option<(usize, bool)>) -> bool {
    if let Some((end, result)) = *cached
        && j <= end
    {
        return result;
    }
    let result = loop {
        j = skip_blanks(bytes, j);
        match bytes.get(j) {
            Some(b'=') => break true,
            Some(b'.') => {
                j = skip_blanks(bytes, j + 1);
                match bytes.get(j) {
                    Some(&q @ (b'"' | b'\'')) => j = scan_quoted(bytes, j + 1, q, escape_of(q)).0,
                    Some(&c) if is_bare_key_byte(c) => j = scan_bare_key(bytes, j),
                    _ => break false,
                }
            }
            _ => break false,
        }
    };
    *cached = Some((j, result));
    result
}

fn tokenize(line: &str, state: State) -> (Vec<Token>, State) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(8);
    let mut i = 0;
    let mut key_scan = None;

    if let State::Triple {
        quote: quote @ (b'"' | b'\''),
    } = state
    {
        let (end, closed) = scan_triple_body(bytes, 0, quote);
        push(&mut out, TokenKind::String, 0, end);
        if !closed {
            return (out, state);
        }
        i = end;
    }

    while i < len {
        let b = bytes[i];
        match b {
            b' ' | b'\t' => i += 1,
            b'#' => {
                push(&mut out, TokenKind::Comment, i, len);
                break;
            }
            b'[' if out.is_empty() => {
                let end = scan_table_header(bytes, i);
                push(&mut out, TokenKind::Attribute, i, end);
                i = end;
            }
            b'"' | b'\'' => {
                if bytes[i + 1..].starts_with(&[b, b]) {
                    let (end, closed) = scan_triple_body(bytes, i + 3, b);
                    push(&mut out, TokenKind::String, i, end);
                    if !closed {
                        return (out, State::Triple { quote: b });
                    }
                    i = end;
                } else {
                    let end = scan_quoted(bytes, i + 1, b, escape_of(b)).0;
                    let kind = if key_path_reaches_eq(bytes, end, &mut key_scan) {
                        TokenKind::Attribute
                    } else {
                        TokenKind::String
                    };
                    push(&mut out, kind, i, end);
                    i = end;
                }
            }
            b'=' => {
                push(&mut out, TokenKind::Operator, i, i + 1);
                i += 1;
            }
            b'{' | b'}' | b',' | b'.' | b'[' | b']' => {
                push(&mut out, TokenKind::Punctuation, i, i + 1);
                i += 1;
            }
            _ => {
                if let Some(n) = signed_special_float_len(bytes, i, b"nan") {
                    push(&mut out, TokenKind::Number, i, i + n);
                    i += n;
                } else if matches!(b, b'+' | b'-')
                    && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
                {
                    let end = scan_number(bytes, i + 1, NumberStyle::RUST);
                    push(&mut out, TokenKind::Number, i, end);
                    i = end;
                } else if is_bare_key_byte(b) && b != b'-' {
                    let end = scan_bare_key(bytes, i);
                    let kind = if key_path_reaches_eq(bytes, end, &mut key_scan) {
                        Some(TokenKind::Attribute)
                    } else if let Some(date_end) = match_datetime(bytes, i) {
                        push(&mut out, TokenKind::Number, i, date_end);
                        i = date_end;
                        continue;
                    } else if b.is_ascii_digit() {
                        let number_end = scan_number(bytes, i, NumberStyle::RUST);
                        push(&mut out, TokenKind::Number, i, number_end);
                        i = number_end;
                        continue;
                    } else {
                        match &line[i..end] {
                            "true" | "false" => Some(TokenKind::Keyword),
                            "inf" | "nan" => Some(TokenKind::Number),
                            _ => None,
                        }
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
