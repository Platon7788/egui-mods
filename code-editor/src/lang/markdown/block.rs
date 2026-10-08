//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::inline::{inline, inline_range};
use super::*;

pub(super) fn tokenize_fenced(line: &str, fence: u8, count: u8) -> (Vec<Token>, LineState) {
    let bytes = line.as_bytes();
    let len = bytes.len();

    if len == 0 {
        return (vec![], LineState::Fenced { fence, count });
    }

    let mut i = 0;
    while i < len && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    let ws_end = i;

    let fence_start = i;
    let mut n = 0usize;
    while i < len && bytes[i] == fence {
        i += 1;
        n += 1;
    }
    let fence_end = i;

    let only_ws = bytes[fence_end..].iter().all(|&c| c == b' ' || c == b'\t');

    if n >= count as usize && only_ws {
        let mut tokens = Vec::with_capacity(3);
        if ws_end > 0 {
            tokens.push(tok(TokenKind::Whitespace, 0, ws_end));
        }
        tokens.push(tok(TokenKind::Operator, fence_start, fence_end));
        if fence_end < len {
            tokens.push(tok(TokenKind::Whitespace, fence_end, len));
        }
        return (tokens, LineState::Code);
    }

    (
        vec![tok(TokenKind::String, 0, len)],
        LineState::Fenced { fence, count },
    )
}

pub(super) fn tokenize_normal(line: &str) -> (Vec<Token>, LineState) {
    let bytes = line.as_bytes();
    let len = bytes.len();

    if len == 0 {
        return (vec![], LineState::Code);
    }

    let mut tokens = Vec::with_capacity(8);

    let mut i = 0;
    while i < len && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    if i > 0 {
        tokens.push(tok(TokenKind::Whitespace, 0, i));
    }
    let cs = i;

    if cs >= len {
        return (tokens, LineState::Code);
    }

    if is_indented_code(bytes, cs) {
        tokens.push(tok(TokenKind::String, cs, len));
        return (tokens, LineState::Code);
    }

    let first = bytes[cs];
    if first == b'`' || first == b'~' {
        let mut k = cs;
        let mut n = 0usize;
        while k < len && bytes[k] == first {
            k += 1;
            n += 1;
        }
        if n >= 3 {
            tokens.push(tok(TokenKind::Operator, cs, k));
            if k < len {
                tokens.push(tok(TokenKind::Keyword, k, len));
            }
            let count = n.min(u8::MAX as usize) as u8;
            return (
                tokens,
                LineState::Fenced {
                    fence: first,
                    count,
                },
            );
        }
    }

    if is_thematic_break(bytes, cs, len) {
        tokens.push(tok(TokenKind::Operator, cs, len));
        return (tokens, LineState::Code);
    }

    if first == b'#' {
        let mut k = cs;
        let mut h = 0usize;
        while k < len && bytes[k] == b'#' {
            k += 1;
            h += 1;
        }
        if h <= 6 && (k >= len || bytes[k] == b' ' || bytes[k] == b'\t') {
            tokens.push(tok(TokenKind::Operator, cs, k));
            if k < len {
                tokens.push(tok(TokenKind::Keyword, k, len));
            }
            return (tokens, LineState::Code);
        }
    }

    if first == b'>' {
        let mut k = cs + 1;
        while k < len && (bytes[k] == b' ' || bytes[k] == b'\t') {
            k += 1;
        }
        tokens.push(tok(TokenKind::Comment, cs, k));
        inline(line, k, &mut tokens);
        return (tokens, LineState::Code);
    }

    if matches!(first, b'-' | b'*' | b'+')
        && cs + 1 < len
        && (bytes[cs + 1] == b' ' || bytes[cs + 1] == b'\t')
    {
        tokens.push(tok(TokenKind::Operator, cs, cs + 1));
        inline(line, cs + 1, &mut tokens);
        return (tokens, LineState::Code);
    }

    if first.is_ascii_digit() {
        let mut k = cs;
        while k < len && bytes[k].is_ascii_digit() {
            k += 1;
        }
        if k < len
            && (bytes[k] == b'.' || bytes[k] == b')')
            && (k + 1 >= len || bytes[k + 1] == b' ' || bytes[k + 1] == b'\t')
        {
            tokens.push(tok(TokenKind::Number, cs, k));
            tokens.push(tok(TokenKind::Punctuation, k, k + 1));
            inline(line, k + 1, &mut tokens);
            return (tokens, LineState::Code);
        }
    }

    if bytes[cs..len].contains(&b'|') {
        if is_delimiter_row(bytes, cs, len) {
            tokenize_delimiter_row(bytes, cs, len, &mut tokens);
        } else {
            tokenize_table_row(line, cs, len, &mut tokens);
        }
    } else {
        inline(line, cs, &mut tokens);
    }
    (tokens, LineState::Code)
}

fn is_indented_code(bytes: &[u8], cs: usize) -> bool {
    let mut columns = 0usize;
    for &b in &bytes[..cs] {
        columns += if b == b'\t' { 4 } else { 1 };
        if columns >= 4 {
            return true;
        }
    }
    false
}

fn is_delimiter_row(bytes: &[u8], cs: usize, len: usize) -> bool {
    let mut has_dash = false;
    for &b in &bytes[cs..len] {
        match b {
            b'-' => has_dash = true,
            b'|' | b':' | b' ' | b'\t' => {}
            _ => return false,
        }
    }
    has_dash
}

fn tokenize_delimiter_row(bytes: &[u8], cs: usize, len: usize, tokens: &mut Vec<Token>) {
    let mut i = cs;
    while i < len {
        match bytes[i] {
            b'|' => {
                tokens.push(tok(TokenKind::Punctuation, i, i + 1));
                i += 1;
            }
            b' ' | b'\t' => {
                let s = i;
                while i < len && (bytes[i] == b' ' || bytes[i] == b'\t') {
                    i += 1;
                }
                tokens.push(tok(TokenKind::Whitespace, s, i));
            }
            _ => {
                let s = i;
                while i < len && (bytes[i] == b'-' || bytes[i] == b':') {
                    i += 1;
                }
                tokens.push(tok(TokenKind::Operator, s, i));
            }
        }
    }
}

fn tokenize_table_row(line: &str, cs: usize, len: usize, tokens: &mut Vec<Token>) {
    let bytes = line.as_bytes();
    let mut cell_start = cs;
    let mut i = cs;
    while i < len {
        if bytes[i] == b'|' {
            if i > cell_start {
                inline_range(line, cell_start, i, tokens);
            }
            tokens.push(tok(TokenKind::Punctuation, i, i + 1));
            i += 1;
            cell_start = i;
        } else {
            i += 1;
        }
    }
    if cell_start < len {
        inline_range(line, cell_start, len, tokens);
    }
}

fn is_thematic_break(bytes: &[u8], cs: usize, len: usize) -> bool {
    let mut marker = 0u8;
    let mut count = 0usize;
    let mut k = cs;
    while k < len {
        match bytes[k] {
            b' ' | b'\t' => {}
            c @ (b'-' | b'*' | b'_') => {
                if marker == 0 {
                    marker = c;
                } else if c != marker {
                    return false;
                }
                count += 1;
            }
            _ => return false,
        }
        k += 1;
    }
    count >= 3
}
