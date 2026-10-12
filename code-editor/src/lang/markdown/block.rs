//! Блочный уровень Markdown: заголовки, списки, цитаты, таблицы, заборы.

use super::inline::{inline, inline_range};
use crate::lang::State;
use crate::lang::common::{push, skip_blanks};
use crate::token::{Token, TokenKind};

/// Строка внутри fenced code block: либо закрывающий забор, либо код.
pub(super) fn tokenize_fenced(line: &str, fence: u8, count: usize) -> (Vec<Token>, State) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::new();
    let keep = State::Fenced { fence, count };
    if len == 0 {
        return (out, keep);
    }
    let fence_start = skip_blanks(bytes, 0);
    let run = bytes[fence_start..]
        .iter()
        .take_while(|&&b| b == fence)
        .count();
    let fence_end = fence_start + run;
    let only_blanks = bytes[fence_end..]
        .iter()
        .all(|&c| matches!(c, b' ' | b'\t'));
    if run >= count && only_blanks {
        push(&mut out, TokenKind::Operator, fence_start, fence_end);
        return (out, State::Code);
    }
    push(&mut out, TokenKind::String, 0, len);
    (out, keep)
}

/// Продолжение многострочного HTML-комментария: позиция после `-->`, если он закрыт.
pub(super) fn tokenize_html_comment(line: &str, out: &mut Vec<Token>) -> Option<usize> {
    let bytes = line.as_bytes();
    let end = crate::lang::common::find_end(bytes, 0, b"-->");
    push(out, TokenKind::Comment, 0, end.unwrap_or(bytes.len()));
    end
}

pub(super) fn tokenize_normal(line: &str, out: &mut Vec<Token>) -> State {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let cs = skip_blanks(bytes, 0);
    if cs >= len {
        return State::Code;
    }

    if is_indented_code(bytes, cs) {
        push(out, TokenKind::String, cs, len);
        return State::Code;
    }

    let first = bytes[cs];
    if matches!(first, b'`' | b'~') {
        let run = bytes[cs..].iter().take_while(|&&b| b == first).count();
        // Backtick fence не может содержать backtick в info string.
        let info_ok = first == b'~' || !bytes[cs + run..].contains(&b'`');
        if run >= 3 && info_ok {
            push(out, TokenKind::Operator, cs, cs + run);
            push(out, TokenKind::Keyword, cs + run, len);
            return State::Fenced {
                fence: first,
                count: run,
            };
        }
    }

    if is_thematic_break(bytes, cs) {
        push(out, TokenKind::Operator, cs, len);
        return State::Code;
    }

    if first == b'#' {
        let hashes = bytes[cs..].iter().take_while(|&&b| b == b'#').count();
        let k = cs + hashes;
        if hashes <= 6 && bytes.get(k).is_none_or(|&b| matches!(b, b' ' | b'\t')) {
            push(out, TokenKind::Operator, cs, k);
            push(out, TokenKind::Keyword, k, len);
            return State::Code;
        }
    }

    if first == b'>' {
        let k = skip_blanks(bytes, cs + 1);
        push(out, TokenKind::Comment, cs, k);
        return finish(inline(line, k, out));
    }

    if matches!(first, b'-' | b'*' | b'+') && matches!(bytes.get(cs + 1), Some(b' ' | b'\t')) {
        push(out, TokenKind::Operator, cs, cs + 1);
        return finish(inline(line, cs + 1, out));
    }

    if first.is_ascii_digit() {
        let k = cs
            + bytes[cs..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
        if matches!(bytes.get(k), Some(b'.' | b')'))
            && bytes.get(k + 1).is_none_or(|&b| matches!(b, b' ' | b'\t'))
        {
            push(out, TokenKind::Number, cs, k);
            push(out, TokenKind::Punctuation, k, k + 1);
            return finish(inline(line, k + 1, out));
        }
    }

    if bytes[cs..].contains(&b'|') {
        if is_delimiter_row(&bytes[cs..]) {
            tokenize_delimiter_row(bytes, cs, out);
            State::Code
        } else {
            tokenize_table_row(line, cs, out);
            State::Code
        }
    } else {
        finish(inline(line, cs, out))
    }
}

fn finish(comment_open: bool) -> State {
    if comment_open {
        State::BlockComment(1)
    } else {
        State::Code
    }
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

fn is_delimiter_row(row: &[u8]) -> bool {
    let mut has_dash = false;
    for &b in row {
        match b {
            b'-' => has_dash = true,
            b'|' | b':' | b' ' | b'\t' => {}
            _ => return false,
        }
    }
    has_dash
}

fn tokenize_delimiter_row(bytes: &[u8], cs: usize, out: &mut Vec<Token>) {
    let len = bytes.len();
    let mut i = cs;
    while i < len {
        match bytes[i] {
            b'|' => {
                push(out, TokenKind::Punctuation, i, i + 1);
                i += 1;
            }
            b' ' | b'\t' => i += 1,
            _ => {
                let s = i;
                while i < len && matches!(bytes[i], b'-' | b':') {
                    i += 1;
                }
                push(out, TokenKind::Operator, s, i);
            }
        }
    }
}

fn tokenize_table_row(line: &str, cs: usize, out: &mut Vec<Token>) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut cell_start = cs;
    for (i, &b) in bytes.iter().enumerate().skip(cs) {
        if b == b'|' {
            if i > cell_start {
                inline_range(line, cell_start, i, out);
            }
            push(out, TokenKind::Punctuation, i, i + 1);
            cell_start = i + 1;
        }
    }
    if cell_start < len {
        inline_range(line, cell_start, len, out);
    }
}

fn is_thematic_break(bytes: &[u8], cs: usize) -> bool {
    let mut marker = 0u8;
    let mut count = 0usize;
    for &b in &bytes[cs..] {
        match b {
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
    }
    count >= 3
}
