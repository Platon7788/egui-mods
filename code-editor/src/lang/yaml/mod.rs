//! YAML: ключи, скаляры, якоря и теги, блочные скаляры `|`/`>` и
//! многострочные строки в кавычках (переносятся состоянием).

use super::State;
use super::common::{
    Escape, NumberStyle, char_len_at, push, scan_number, scan_quoted, skip_blanks,
};
use crate::token::{Token, TokenKind};

#[cfg(test)]
mod tests;

/// Лексер YAML.
pub struct YamlLang;

builtin_syntax!(YamlLang, "YAML", indent = [':'], tokenize);

fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "true"
            | "false"
            | "null"
            | "yes"
            | "no"
            | "on"
            | "off"
            | "True"
            | "False"
            | "Null"
            | "Yes"
            | "No"
            | "On"
            | "Off"
            | "TRUE"
            | "FALSE"
            | "NULL"
            | "YES"
            | "NO"
            | "ON"
            | "OFF"
    )
}

fn is_blank(b: u8) -> bool {
    matches!(b, b' ' | b'\t')
}

fn is_flow_indicator(b: u8) -> bool {
    matches!(b, b'{' | b'}' | b'[' | b']' | b',')
}

fn escape_of(quote: u8) -> Escape {
    if quote == b'"' {
        Escape::Backslash
    } else {
        Escape::Doubled
    }
}

/// Строка целиком принадлежит блочному скаляру с отступом `indent`.
fn block_body_line(line: &str, indent: usize) -> Option<Vec<Token>> {
    let bytes = line.as_bytes();
    let ws = skip_blanks(bytes, 0);
    if ws < bytes.len() && ws < indent {
        return None;
    }
    let mut out = Vec::new();
    push(&mut out, TokenKind::String, ws, bytes.len());
    Some(out)
}

fn tokenize(line: &str, state: State) -> (Vec<Token>, State) {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    match state {
        State::Quoted {
            quote: quote @ (b'"' | b'\''),
        } => {
            let start = skip_blanks(bytes, 0);
            let (end, closed) = scan_quoted(bytes, start, quote, escape_of(quote));
            push(&mut out, TokenKind::String, start, end);
            if !closed {
                return (out, state);
            }
            let next = scan_content(line, end, 0, &mut out);
            return (out, next);
        }
        State::YamlBlock { indent } => {
            if let Some(tokens) = block_body_line(line, indent) {
                return (tokens, state);
            }
        }
        State::YamlBlockPending { minimum } => {
            let ws = skip_blanks(bytes, 0);
            if ws == bytes.len() {
                return (block_body_line(line, minimum).unwrap_or_default(), state);
            }
            // Менее глубоко отступленный comment не определяет content indent.
            if bytes[ws] == b'#' && ws < minimum {
                let mut comment = Vec::new();
                push(&mut comment, TokenKind::Comment, ws, bytes.len());
                return (comment, state);
            }
            if ws >= minimum
                && let Some(tokens) = block_body_line(line, ws)
            {
                return (tokens, State::YamlBlock { indent: ws });
            }
        }
        _ => {}
    }
    let next = scan_line(line, &mut out);
    (out, next)
}

/// Строка с самого начала: отступ, маркеры последовательностей, директивы.
fn scan_line(line: &str, out: &mut Vec<Token>) -> State {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = skip_blanks(bytes, 0);
    let lead_indent = i;

    // Compact mapping после sequence markers имеет собственный parent indent.
    let mut content_start = i;
    let mut sequence_indent = lead_indent;
    while bytes.get(content_start) == Some(&b'-')
        && bytes.get(content_start + 1).copied().is_some_and(is_blank)
    {
        sequence_indent = content_start;
        content_start = skip_blanks(bytes, content_start + 1);
    }
    // У `- |` scalar принадлежит самой sequence; у `- key: |` — mapping.
    let parent_indent = if matches!(bytes.get(content_start), Some(b'|' | b'>')) {
        sequence_indent
    } else {
        content_start
    };

    match bytes.get(i) {
        Some(b'#') => {
            push(out, TokenKind::Comment, i, len);
            return State::Code;
        }
        Some(b'%') => {
            push(out, TokenKind::Attribute, i, len);
            return State::Code;
        }
        _ => {}
    }
    if (bytes[i..].starts_with(b"---") || bytes[i..].starts_with(b"..."))
        && bytes.get(i + 3).is_none_or(|&b| is_blank(b))
    {
        push(out, TokenKind::Keyword, i, i + 3);
        i += 3;
    }
    scan_content(line, i, parent_indent, out)
}

/// Токены строки начиная с `i`; `parent_indent` — отступ владельца блочного скаляра.
fn scan_content(line: &str, mut i: usize, parent_indent: usize, out: &mut Vec<Token>) -> State {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut pending_block = State::Code;

    while i < len {
        let b = bytes[i];
        let next = bytes.get(i + 1).copied();
        let after_blank = i > 0 && is_blank(bytes[i - 1]);
        let ends_word = next.is_none_or(is_blank);
        match b {
            b' ' | b'\t' => i += 1,
            b'#' if i == 0 || after_blank => {
                push(out, TokenKind::Comment, i, len);
                return pending_block;
            }
            b'~' => {
                push(out, TokenKind::Keyword, i, i + 1);
                i += 1;
            }
            b'|' | b'>' => {
                let start = i;
                let mut explicit_indent = None;
                i += 1;
                while i < len && matches!(bytes[i], b'-' | b'+' | b'0'..=b'9') {
                    if matches!(bytes[i], b'1'..=b'9') {
                        explicit_indent = Some(usize::from(bytes[i] - b'0'));
                    }
                    i += 1;
                }
                push(out, TokenKind::Operator, start, i);
                let rest = skip_blanks(bytes, i);
                if rest >= len || bytes[rest] == b'#' {
                    pending_block = match explicit_indent {
                        Some(offset) => State::YamlBlock {
                            indent: parent_indent.saturating_add(offset),
                        },
                        None => State::YamlBlockPending {
                            minimum: parent_indent.saturating_add(1),
                        },
                    };
                }
            }
            b'&' | b'*' if next.is_some_and(|n| !is_blank(n) && !is_flow_indicator(n)) => {
                let start = i;
                i += 1;
                while i < len && !is_blank(bytes[i]) && !is_flow_indicator(bytes[i]) {
                    i += 1;
                }
                push(out, TokenKind::MacroCall, start, i);
            }
            b'!' => {
                let start = i;
                i += 1;
                while i < len && !is_blank(bytes[i]) && bytes[i] != b',' {
                    i += 1;
                }
                push(out, TokenKind::TypeName, start, i);
            }
            b'"' | b'\'' => {
                let (end, closed) = scan_quoted(bytes, i + 1, b, escape_of(b));
                if !closed {
                    push(out, TokenKind::String, i, end);
                    return State::Quoted { quote: b };
                }
                let colon = skip_blanks(bytes, end);
                let is_key = bytes.get(colon) == Some(&b':')
                    && bytes.get(colon + 1).is_none_or(|&c| is_blank(c));
                let kind = if is_key {
                    TokenKind::Attribute
                } else {
                    TokenKind::String
                };
                push(out, kind, i, end);
                i = end;
            }
            b':' if ends_word => {
                push(out, TokenKind::Operator, i, i + 1);
                i += 1;
            }
            b'-' if ends_word => {
                push(out, TokenKind::Punctuation, i, i + 1);
                i += 1;
            }
            b'{' | b'}' | b'[' | b']' | b',' => {
                push(out, TokenKind::Punctuation, i, i + 1);
                i += 1;
            }
            _ => {
                if let Some(end) = special_float(bytes, i) {
                    push(out, TokenKind::Number, i, end);
                    i = end;
                } else if let Some(end) = number(bytes, i) {
                    push(out, TokenKind::Number, i, end);
                    i = end;
                } else {
                    i = scan_scalar(line, i, out);
                }
            }
        }
    }
    pending_block
}

/// `.inf`, `-.nan` и т. п. — число, только если слово заканчивается там.
fn special_float(bytes: &[u8], i: usize) -> Option<usize> {
    let b = bytes[i];
    let after = match b {
        b'.' => i + 1,
        b'-' | b'+' if bytes.get(i + 1) == Some(&b'.') => i + 2,
        _ => return None,
    };
    let word = bytes.get(after..after + 3)?;
    let matched = [&b"inf"[..], b"Inf", b"INF", b"nan", b"NaN", b"NAN"].contains(&word);
    let end = after + 3;
    (matched
        && bytes
            .get(end)
            .is_none_or(|&c| is_blank(c) || matches!(c, b'#' | b',' | b']' | b'}')))
    .then_some(end)
}

/// Число, за которым идёт разделитель; иначе это часть обычного скаляра.
fn number(bytes: &[u8], i: usize) -> Option<usize> {
    let b = bytes[i];
    let signed = matches!(b, b'-' | b'+');
    if !(b.is_ascii_digit() || signed && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)) {
        return None;
    }
    let end = scan_number(bytes, i + usize::from(signed), NumberStyle::RUST);
    bytes
        .get(end)
        .is_none_or(|&c| is_blank(c) || matches!(c, b'#' | b',' | b']' | b'}'))
        .then_some(end)
}

/// Обычный скаляр до `#` после пробела, `: ` или flow-индикатора.
fn scan_scalar(line: &str, start: usize, out: &mut Vec<Token>) -> usize {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = start;
    while i < len {
        let c = bytes[i];
        if c == b'#' && i > 0 && is_blank(bytes[i - 1]) {
            break;
        }
        if c == b':' && bytes.get(i + 1).is_none_or(|&n| is_blank(n)) {
            break;
        }
        if is_flow_indicator(c) {
            break;
        }
        i += 1;
    }
    if i == start {
        let n = char_len_at(bytes, i);
        push(out, TokenKind::Punctuation, start, start + n);
        return start + n;
    }
    let mut end = i;
    while end > start && is_blank(bytes[end - 1]) {
        end -= 1;
    }
    let key = bytes.get(i) == Some(&b':');
    let word = &line[start..end];
    if is_keyword(word) {
        push(out, TokenKind::Keyword, start, end);
    } else if key {
        push(out, TokenKind::Attribute, start, end);
    }
    i
}
