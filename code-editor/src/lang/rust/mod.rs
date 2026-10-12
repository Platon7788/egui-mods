//! Rust: ключевые слова, типы, lifetime, макросы, атрибуты (в том числе
//! многострочные), все виды строк и вложенные блочные комментарии.

use super::State;
use super::common::{
    Escape, NumberStyle, char_len_at, is_ident_start, push, scan_char_literal, scan_ident,
    scan_nested_comment, scan_number, scan_operator, scan_quoted, scan_range_operator,
    scan_raw_string,
};
use super::state::AttrString;
use crate::token::{Token, TokenKind};

#[cfg(test)]
mod tests;

/// Лексер Rust.
pub struct RustLang;

builtin_syntax!(RustLang, "Rust", indent = ['{'], tokenize);

fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "as" | "async"
            | "await"
            | "break"
            | "const"
            | "continue"
            | "crate"
            | "dyn"
            | "else"
            | "enum"
            | "extern"
            | "false"
            | "fn"
            | "for"
            | "gen"
            | "if"
            | "impl"
            | "in"
            | "let"
            | "loop"
            | "match"
            | "mod"
            | "move"
            | "mut"
            | "pub"
            | "ref"
            | "return"
            | "self"
            | "Self"
            | "static"
            | "struct"
            | "super"
            | "trait"
            | "true"
            | "type"
            | "unsafe"
            | "use"
            | "where"
            | "while"
            | "yield"
            | "union"
            | "macro_rules"
            | "abstract"
            | "become"
            | "box"
            | "do"
            | "final"
            | "macro"
            | "override"
            | "priv"
            | "try"
            | "typeof"
            | "unsized"
            | "virtual"
    )
}

/// Примитивные типы; остальные типы начинаются с заглавной буквы.
fn is_primitive_type(word: &str) -> bool {
    matches!(
        word,
        "bool"
            | "char"
            | "f16"
            | "f32"
            | "f64"
            | "f128"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "isize"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "usize"
            | "str"
    )
}

/// Строка с кавычкой `"` начиная с позиции после неё: для `scan_quoted`.
fn scan_string(bytes: &[u8], from: usize) -> (usize, bool) {
    scan_quoted(bytes, from, b'"', Escape::Backslash)
}

/// Разбор атрибута `#[...]` (и его продолжения на следующих строках).
///
/// Скобки внутри литералов и комментариев не закрывают атрибут; глубина,
/// вложенный комментарий и литерал сохраняются между строками независимо.
/// Возвращает `Code`, когда атрибут закрыт, иначе состояние продолжения.
fn scan_attribute(line: &str, i: &mut usize, state: State) -> State {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let (mut depth, mut comment_depth, mut string) = match state {
        State::RustAttribute {
            depth,
            comment_depth,
            string,
        } => (depth, comment_depth, string),
        _ => (0, 0, AttrString::None),
    };
    while *i < len {
        if comment_depth > 0 {
            (*i, comment_depth) = scan_nested_comment(bytes, *i, comment_depth);
            continue;
        }
        match string {
            AttrString::Plain => {
                let (end, closed) = scan_string(bytes, *i);
                *i = end;
                if closed {
                    string = AttrString::None;
                }
                continue;
            }
            AttrString::Raw(hashes) => {
                let (end, closed) = scan_raw_string(bytes, *i, hashes);
                *i = end;
                if closed {
                    string = AttrString::None;
                }
                continue;
            }
            AttrString::None => {}
        }
        let rest = &bytes[*i..];
        if rest.starts_with(b"//") {
            *i = len;
            break;
        }
        if rest.starts_with(b"/*") {
            *i += 2;
            comment_depth = 1;
            continue;
        }
        if bytes[*i] == b'r' {
            let hashes = rest[1..].iter().take_while(|&&b| b == b'#').count();
            if bytes.get(*i + 1 + hashes) == Some(&b'"') {
                *i += hashes + 2;
                string = AttrString::Raw(hashes);
                continue;
            }
        }
        if bytes[*i] == b'"' {
            *i += 1;
            string = AttrString::Plain;
            continue;
        }
        if let Some(end) = scan_char_literal(line, *i) {
            *i = end;
            continue;
        }
        match bytes[*i] {
            b'[' => depth += 1,
            b']' => {
                depth = depth.saturating_sub(1);
                *i += 1;
                if depth == 0 {
                    break;
                }
                continue;
            }
            _ => {}
        }
        // Вход scan_char_literal остаётся на границе UTF-8.
        *i += char_len_at(bytes, *i);
    }
    if depth == 0 {
        State::Code
    } else {
        State::RustAttribute {
            depth,
            comment_depth,
            string,
        }
    }
}

fn comment_kind(is_doc: bool) -> TokenKind {
    if is_doc {
        TokenKind::DocComment
    } else {
        TokenKind::Comment
    }
}

/// Префикс строкового литерала (`b`, `c`, `r`, `br`, `cr`) в позиции `i`:
/// `Some((позиция кавычки/решёток, raw))`.
fn string_prefix(bytes: &[u8], i: usize) -> Option<(usize, bool)> {
    let (after, raw) = match bytes[i] {
        b'r' => (i + 1, true),
        b'b' | b'c' if bytes.get(i + 1) == Some(&b'r') => (i + 2, true),
        b'b' | b'c' => (i + 1, false),
        _ => return None,
    };
    let next = bytes.get(after).copied();
    let ok = if raw {
        matches!(next, Some(b'"' | b'#'))
    } else {
        next == Some(b'"')
    };
    ok.then_some((after, raw))
}

fn tokenize(line: &str, state: State) -> (Vec<Token>, State) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(16);
    let mut i = 0;
    let mut depth = 0;

    match state {
        State::RustAttribute { .. } => {
            let carry = scan_attribute(line, &mut i, state);
            push(&mut out, TokenKind::Attribute, 0, i);
            if carry != State::Code {
                return (out, carry);
            }
        }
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
        let at = |offset: usize| bytes.get(i + offset).copied();
        match b {
            b' ' | b'\t' => i += 1,
            b'/' if at(1) == Some(b'/') => {
                let is_doc = (at(2) == Some(b'/') && at(3) != Some(b'/')) || at(2) == Some(b'!');
                push(&mut out, comment_kind(is_doc), i, len);
                return (out, State::Code);
            }
            b'/' if at(1) == Some(b'*') => {
                // `/**/` и `/***` — обычные комментарии, как в rustc.
                let is_doc = (at(2) == Some(b'*') && !matches!(at(3), Some(b'*' | b'/')))
                    || at(2) == Some(b'!');
                let start = i;
                (i, depth) = scan_nested_comment(bytes, i + 2, 1);
                push(&mut out, comment_kind(is_doc), start, i);
            }
            b'#' if matches!(at(1), Some(b'[' | b'!')) => {
                if at(1) == Some(b'!') && at(2) != Some(b'[') {
                    push(&mut out, TokenKind::Punctuation, i, i + 1);
                    i += 1;
                    continue;
                }
                let start = i;
                let carry = scan_attribute(line, &mut i, State::Code);
                push(&mut out, TokenKind::Attribute, start, i);
                if carry != State::Code {
                    return (out, carry);
                }
            }
            b'"' => {
                let start = i;
                let (end, closed) = scan_string(bytes, i + 1);
                i = end;
                push(&mut out, TokenKind::String, start, i);
                if !closed {
                    return (out, State::Quoted { quote: b'"' });
                }
            }
            b'\'' => {
                if let Some(end) = scan_char_literal(line, i) {
                    push(&mut out, TokenKind::CharLit, i, end);
                    i = end;
                } else if at(1).is_some_and(is_ident_start) {
                    let end = scan_ident(bytes, i + 1);
                    push(&mut out, TokenKind::Lifetime, i, end);
                    i = end;
                } else {
                    i += 1;
                }
            }
            b'0'..=b'9' => {
                let start = i;
                // Индекс кортежа после точки: `t.0.1` — два целых, а не `0.1`.
                let after_dot = start > 0
                    && bytes[start - 1] == b'.'
                    && !(start > 1 && bytes[start - 2] == b'.');
                i = if after_dot {
                    bytes[start..]
                        .iter()
                        .take_while(|b| b.is_ascii_digit())
                        .count()
                        + start
                } else {
                    let style = NumberStyle {
                        suffix: true,
                        ..NumberStyle::RUST
                    };
                    scan_number(bytes, start, style)
                };
                push(&mut out, TokenKind::Number, start, i);
            }
            _ if is_ident_start(b) => {
                let start = i;
                if b == b'b'
                    && at(1) == Some(b'\'')
                    && let Some(end) = scan_char_literal(line, i + 1)
                {
                    push(&mut out, TokenKind::CharLit, i, end);
                    i = end;
                    continue;
                }
                if let Some((after, raw)) = string_prefix(bytes, i)
                    && let Some(literal) = scan_prefixed_literal(line, i, after, raw, &mut out)
                {
                    match literal {
                        Literal::Done(end) => {
                            i = end;
                            continue;
                        }
                        Literal::Open(carry) => return (out, carry),
                    }
                }
                if b == b'r' && at(1) == Some(b'#') && at(2).is_some_and(is_ident_start) {
                    // Сырой идентификатор `r#type`.
                    i = scan_ident(bytes, i + 2);
                    continue;
                }
                i = scan_ident(bytes, i);
                let word = &line[start..i];
                let keyword = is_keyword(word);
                if bytes.get(i) == Some(&b'!')
                    && bytes.get(i + 1) != Some(&b'=')
                    && (!keyword || word == "macro_rules")
                {
                    i += 1;
                    push(&mut out, TokenKind::MacroCall, start, i);
                } else if keyword {
                    push(&mut out, TokenKind::Keyword, start, i);
                } else if is_primitive_type(word) || b.is_ascii_uppercase() {
                    push(&mut out, TokenKind::TypeName, start, i);
                }
            }
            b'.' if at(1) == Some(b'.') => {
                let n = scan_range_operator(bytes, i);
                push(&mut out, TokenKind::Operator, i, i + n);
                i += n;
            }
            b'(' | b')' | b'{' | b'}' | b'[' | b']' | b';' | b':' | b',' | b'.' | b'@' | b'?'
            | b'#' => {
                push(&mut out, TokenKind::Punctuation, i, i + 1);
                i += 1;
            }
            _ => {
                let n = scan_operator(bytes, i, &[]);
                if n > 0 {
                    push(&mut out, TokenKind::Operator, i, i + n);
                    i += n;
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

enum Literal {
    /// Литерал закрыт; позиция после него.
    Done(usize),
    /// Литерал не закрыт; состояние продолжения.
    Open(State),
}

/// Строка/символ с префиксом `b`/`c`/`r`: токен добавлен, если это литерал.
fn scan_prefixed_literal(
    line: &str,
    start: usize,
    after: usize,
    raw: bool,
    out: &mut Vec<Token>,
) -> Option<Literal> {
    let bytes = line.as_bytes();
    if raw {
        let hashes = bytes[after..].iter().take_while(|&&b| b == b'#').count();
        if bytes.get(after + hashes) != Some(&b'"') {
            return None;
        }
        let (end, closed) = scan_raw_string(bytes, after + hashes + 1, hashes);
        push(out, TokenKind::String, start, end);
        return Some(if closed {
            Literal::Done(end)
        } else {
            Literal::Open(State::RawString { hashes })
        });
    }
    let (end, closed) = scan_string(bytes, after + 1);
    push(out, TokenKind::String, start, end);
    Some(if closed {
        Literal::Done(end)
    } else {
        Literal::Open(State::Quoted { quote: b'"' })
    })
}
