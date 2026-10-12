//! Rhai: ключевые слова, строки (в том числе с продолжением через `\`),
//! шаблоны с интерполяцией `` `...${expr}...` `` и вложенные комментарии.

use super::State;
use super::common::{
    Escape, NumberStyle, char_len_at, ends_with_odd_backslashes, is_ident_start, push,
    scan_char_literal, scan_ident, scan_nested_comment, scan_number, scan_operator, scan_quoted,
    scan_range_operator,
};
use crate::token::{Token, TokenKind};

#[cfg(test)]
mod tests;

/// Лексер Rhai.
pub struct RhaiLang;

builtin_syntax!(RhaiLang, "Rhai", indent = ['{'], tokenize);

fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "let"
            | "const"
            | "if"
            | "else"
            | "while"
            | "loop"
            | "for"
            | "in"
            | "do"
            | "until"
            | "break"
            | "continue"
            | "return"
            | "throw"
            | "try"
            | "catch"
            | "fn"
            | "private"
            | "import"
            | "export"
            | "as"
            | "switch"
            | "is"
            | "type_of"
            | "print"
            | "debug"
            | "true"
            | "false"
            | "this"
            | "call"
            | "curry"
            | "is_def_fn"
            | "is_def_var"
            | "is_shared"
            | "eval"
            | "global"
    )
}

/// Примитивные типы; остальные типы начинаются с заглавной буквы.
fn is_primitive_type(word: &str) -> bool {
    matches!(word, "bool" | "char" | "i64" | "f64")
}

// Десять parent frames по пять бит: полный текущий brace/comment depth
// хранится отдельно. Редкие превышения получают консервативный fallback.
const MAX_TEMPLATE_PARENTS: usize = 10;
const LEVEL_SHIFT: u32 = 50;
const LEVEL_MASK: u64 = 15;
const FRAME_BITS: usize = 5;
const FRAME_MASK: u64 = 31;
const MAX_FRAME_DEPTH: usize = 31;
const QUOTED_BIT: u64 = 1 << 54;

fn levels(packed: u64) -> usize {
    usize::try_from((packed >> LEVEL_SHIFT) & LEVEL_MASK).unwrap_or(0)
}

fn with_levels(packed: u64, levels: usize) -> u64 {
    (packed & !(LEVEL_MASK << LEVEL_SHIFT)) | (u64::try_from(levels).unwrap_or(0) << LEVEL_SHIFT)
}

fn scan_string(bytes: &[u8], from: usize) -> (usize, bool) {
    scan_quoted(bytes, from, b'"', Escape::Backslash)
}

fn operator_kind(bytes: &[u8], i: usize) -> Option<usize> {
    let n = scan_operator(bytes, i, &[*b"**"]);
    if n > 0 {
        return Some(n);
    }
    match bytes[i] {
        b'.' => {
            let n = scan_range_operator(bytes, i);
            (n > 0).then_some(n)
        }
        b'?' if matches!(bytes.get(i + 1), Some(b'.' | b'?')) => Some(2),
        _ => None,
    }
}

/// Обычный токен кода (без комментариев, строк и шаблонов — их обрабатывают
/// вызывающие, потому что они меняют состояние).
fn scan_code_token(line: &str, i: usize, out: &mut Vec<Token>) -> usize {
    let bytes = line.as_bytes();
    let b = bytes[i];
    if matches!(b, b' ' | b'\t') {
        return i + 1;
    }
    if b == b'\'' {
        if let Some(end) = scan_char_literal(line, i) {
            push(out, TokenKind::CharLit, i, end);
            return end;
        }
        push(out, TokenKind::Punctuation, i, i + 1);
        return i + 1;
    }
    if b.is_ascii_digit() || (b == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)) {
        let end = scan_number(bytes, i, NumberStyle::RUST);
        push(out, TokenKind::Number, i, end);
        return end;
    }
    if is_ident_start(b) {
        let end = scan_ident(bytes, i);
        let word = &line[i..end];
        if is_keyword(word) {
            push(out, TokenKind::Keyword, i, end);
        } else if is_primitive_type(word) || b.is_ascii_uppercase() {
            push(out, TokenKind::TypeName, i, end);
        }
        return end;
    }
    if let Some(n) = operator_kind(bytes, i) {
        push(out, TokenKind::Operator, i, i + n);
        return i + n;
    }
    if matches!(
        b,
        b'(' | b')' | b'{' | b'}' | b'[' | b']' | b';' | b':' | b',' | b'.' | b'@' | b'?' | b'#'
    ) {
        push(out, TokenKind::Punctuation, i, i + 1);
        return i + 1;
    }
    i + char_len_at(bytes, i)
}

fn template_fallback(bytes_len: usize, from: usize, out: &mut Vec<Token>) -> State {
    push(out, TokenKind::String, from, bytes_len);
    State::Quoted { quote: b'`' }
}

/// Шаблон `` `...` `` с интерполяциями; `i` — позиция после открывающего
/// `` ` `` (или 0 при продолжении), `seg_start` — начало текущего текстового
/// сегмента. Возвращает `Code`, когда шаблон закрыт.
fn scan_template(
    line: &str,
    i: &mut usize,
    out: &mut Vec<Token>,
    mut seg_start: usize,
    state: State,
) -> State {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let (mut packed, mut depth, mut comment_depth) = match state {
        State::RhaiTemplate {
            packed,
            depth,
            comment_depth,
        } => (packed, depth, comment_depth),
        _ => (0, 0, 0),
    };
    if levels(packed) > MAX_TEMPLATE_PARENTS {
        *i = len;
        return template_fallback(len, seg_start, out);
    }
    while *i < len {
        if comment_depth > 0 {
            let start = *i;
            (*i, comment_depth) = scan_nested_comment(bytes, *i, comment_depth);
            push(out, TokenKind::Comment, start, *i);
            continue;
        }
        if packed & QUOTED_BIT != 0 {
            let start = *i;
            let (end, closed) = scan_string(bytes, *i);
            *i = end;
            push(out, TokenKind::String, start, *i);
            if closed {
                packed &= !QUOTED_BIT;
            }
            continue;
        }
        if depth == 0 {
            // Текст шаблона.
            match bytes[*i] {
                b'`' if bytes.get(*i + 1) == Some(&b'`') => *i += 2,
                b'`' => {
                    *i += 1;
                    push(out, TokenKind::String, seg_start, *i);
                    let parents = levels(packed);
                    if parents == 0 {
                        return State::Code;
                    }
                    let shift = (parents - 1) * FRAME_BITS;
                    depth = usize::try_from((packed >> shift) & FRAME_MASK).unwrap_or(0);
                    packed &= !(FRAME_MASK << shift);
                    packed = with_levels(packed, parents - 1);
                }
                b'$' if bytes.get(*i + 1) == Some(&b'{') => {
                    push(out, TokenKind::String, seg_start, *i);
                    push(out, TokenKind::Punctuation, *i, *i + 2);
                    *i += 2;
                    depth = 1;
                }
                _ => *i += 1,
            }
            continue;
        }
        // Выражение внутри `${ ... }`.
        let start = *i;
        if bytes[*i..].starts_with(b"//") {
            push(out, TokenKind::Comment, *i, len);
            *i = len;
            break;
        }
        if bytes[*i..].starts_with(b"/*") {
            *i += 2;
            (*i, comment_depth) = scan_nested_comment(bytes, *i, 1);
            push(out, TokenKind::Comment, start, *i);
            continue;
        }
        match bytes[*i] {
            b'`' => {
                let parents = levels(packed);
                if parents >= MAX_TEMPLATE_PARENTS || depth > MAX_FRAME_DEPTH {
                    // Не рекурсируем и не усекаем parent depth. Остаток
                    // строки становится literal; следующий tick восстановит Code.
                    *i = len;
                    return template_fallback(len, start, out);
                }
                packed |= u64::try_from(depth).unwrap_or(0) << (parents * FRAME_BITS);
                packed = with_levels(packed, parents + 1);
                depth = 0;
                seg_start = *i;
                *i += 1;
            }
            b'"' => {
                let (end, closed) = scan_string(bytes, *i + 1);
                *i = end;
                push(out, TokenKind::String, start, *i);
                if !closed {
                    packed |= QUOTED_BIT;
                }
            }
            b'{' => {
                depth = depth.saturating_add(1);
                push(out, TokenKind::Punctuation, *i, *i + 1);
                *i += 1;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                push(out, TokenKind::Punctuation, *i, *i + 1);
                *i += 1;
                if depth == 0 {
                    seg_start = *i;
                }
            }
            _ => *i = scan_code_token(line, *i, out),
        }
    }
    if depth == 0 {
        push(out, TokenKind::String, seg_start, *i);
    }
    if packed == 0 && depth == 0 && comment_depth == 0 {
        State::Quoted { quote: b'`' }
    } else {
        State::RhaiTemplate {
            packed,
            depth,
            comment_depth,
        }
    }
}

/// Строка `"..."`; незакрытая строка с `\` в конце продолжается на следующей.
fn scan_dq(
    bytes: &[u8],
    from: usize,
    start: usize,
    out: &mut Vec<Token>,
) -> (usize, Option<State>) {
    let (end, closed) = scan_string(bytes, from);
    push(out, TokenKind::String, start, end);
    let carry =
        (!closed && ends_with_odd_backslashes(bytes)).then_some(State::Quoted { quote: b'"' });
    (end, carry)
}

fn tokenize(line: &str, state: State) -> (Vec<Token>, State) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(16);
    let mut i = 0;
    let mut depth = 0;

    match state {
        State::Quoted { quote: b'`' } | State::RhaiTemplate { .. } => {
            let carry = scan_template(line, &mut i, &mut out, 0, state);
            if carry != State::Code {
                return (out, carry);
            }
        }
        State::Quoted { quote: b'"' } => {
            let (end, carry) = scan_dq(bytes, 0, 0, &mut out);
            if let Some(carry) = carry {
                return (out, carry);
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
            b'/' if next == Some(b'/') => {
                push(&mut out, TokenKind::Comment, i, len);
                i = len;
            }
            b'/' if next == Some(b'*') => {
                let start = i;
                (i, depth) = scan_nested_comment(bytes, i + 2, 1);
                push(&mut out, TokenKind::Comment, start, i);
            }
            b'`' => {
                let start = i;
                i += 1;
                let carry = scan_template(line, &mut i, &mut out, start, State::Code);
                if carry != State::Code {
                    return (out, carry);
                }
            }
            b'"' => {
                let (end, carry) = scan_dq(bytes, i + 1, i, &mut out);
                if let Some(carry) = carry {
                    return (out, carry);
                }
                i = end;
            }
            _ => i = scan_code_token(line, i, &mut out),
        }
    }
    let next = if depth > 0 {
        State::BlockComment(depth)
    } else {
        State::Code
    };
    (out, next)
}
