//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use crate::lang::LineState;
use crate::lang::{NumberOpts, consume_number, is_ident_continue, is_ident_start, scan_ws};
use crate::token::{Token, TokenKind};

const CONT: LineState = LineState::Str {
    quote: b'\\',
    raw: true,
    hashes: 0,
    triple: false,
};

const KEYWORDS: &[&str] = &["true", "false", "yes", "no", "on", "off", "none", "null"];

fn is_keyword(word: &str) -> bool {
    KEYWORDS.iter().any(|k| word.eq_ignore_ascii_case(k))
}

fn push(tokens: &mut Vec<Token>, kind: TokenKind, start: usize, len: usize) {
    if len > 0 {
        tokens.push(Token { kind, start, len });
    }
}

fn is_comment_start(bytes: &[u8], i: usize) -> bool {
    i == 0 || bytes[i - 1] == b' ' || bytes[i - 1] == b'\t'
}

fn ends_with_continuation(bytes: &[u8]) -> bool {
    let mut n = 0usize;
    let mut j = bytes.len();
    while j > 0 && bytes[j - 1] == b'\\' {
        n += 1;
        j -= 1;
    }
    n % 2 == 1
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

fn scan_percent_var(bytes: &[u8], i: usize) -> Option<usize> {
    let len = bytes.len();
    let mut j = i + 1;
    if j >= len || !is_ident_start(bytes[j]) {
        return None;
    }
    while j < len && is_ident_continue(bytes[j]) {
        j += 1;
    }
    (j < len && bytes[j] == b'%').then_some(j + 1)
}

fn tokenize_string(line: &str, tokens: &mut Vec<Token>, i: &mut usize) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let quote = bytes[*i];
    let escapes = quote == b'"';
    let mut run_start = *i;
    *i += 1;

    while *i < len {
        let b = bytes[*i];
        if escapes && b == b'\\' {
            push(tokens, TokenKind::String, run_start, *i - run_start);
            let esc_start = *i;
            *i += 1;
            if *i < len {
                let adv = line[*i..].chars().next().map_or(1, |c| c.len_utf8());
                *i += adv;
            }
            push(tokens, TokenKind::CharLit, esc_start, *i - esc_start);
            run_start = *i;
            continue;
        }
        if b == quote {
            *i += 1;
            break;
        }
        let adv = line[*i..].chars().next().map_or(1, |c| c.len_utf8());
        *i += adv;
    }

    push(tokens, TokenKind::String, run_start, *i - run_start);
}

fn tokenize_value(line: &str, tokens: &mut Vec<Token>, i: &mut usize) {
    let bytes = line.as_bytes();
    let len = bytes.len();

    while *i < len {
        let b = bytes[*i];

        if b == b' ' || b == b'\t' {
            scan_ws(tokens, bytes, i);
            continue;
        }

        if (b == b';' || b == b'#') && is_comment_start(bytes, *i) {
            push(tokens, TokenKind::Comment, *i, len - *i);
            *i = len;
            return;
        }

        if b == b'"' || b == b'\'' {
            tokenize_string(line, tokens, i);
            continue;
        }

        if b == b'$' && *i + 1 < len {
            let next = bytes[*i + 1];
            if next == b'{' {
                let start = *i;
                *i += 2;
                while *i < len && bytes[*i] != b'}' {
                    *i += 1;
                }
                if *i < len {
                    *i += 1;
                }
                push(tokens, TokenKind::MacroCall, start, *i - start);
                continue;
            }
            if is_ident_start(next) {
                let start = *i;
                *i += 1;
                while *i < len && is_ident_continue(bytes[*i]) {
                    *i += 1;
                }
                push(tokens, TokenKind::MacroCall, start, *i - start);
                continue;
            }
        }

        if b == b'%'
            && let Some(end) = scan_percent_var(bytes, *i)
        {
            push(tokens, TokenKind::MacroCall, *i, end - *i);
            *i = end;
            continue;
        }

        if is_number_start(bytes, *i) {
            let start = *i;
            if bytes[*i] == b'-' || bytes[*i] == b'+' {
                *i += 1;
            }
            consume_number(i, bytes, NumberOpts::RUST_LIKE);
            push(tokens, TokenKind::Number, start, *i - start);
            continue;
        }

        let start = *i;
        while *i < len {
            let c = bytes[*i];
            if c == b' ' || c == b'\t' {
                break;
            }
            if (c == b';' || c == b'#') && is_comment_start(bytes, *i) {
                break;
            }
            *i += 1;
        }
        if *i == start {
            let adv = line[start..].chars().next().map_or(1, |c| c.len_utf8());
            *i += adv;
        }
        let kind = if is_keyword(&line[start..*i]) {
            TokenKind::Keyword
        } else {
            TokenKind::Identifier
        };
        push(tokens, kind, start, *i - start);
    }
}

fn tokenize_section(line: &str, tokens: &mut Vec<Token>, i: &mut usize) {
    let bytes = line.as_bytes();
    let len = bytes.len();

    loop {
        let start = *i;
        while *i < len && bytes[*i] != b'"' && bytes[*i] != b']' {
            *i += 1;
        }
        if *i < len && bytes[*i] == b']' {
            *i += 1;
            push(tokens, TokenKind::Attribute, start, *i - start);
            break;
        }
        push(tokens, TokenKind::Attribute, start, *i - start);
        if *i >= len {
            break;
        }

        tokenize_string(line, tokens, i);
    }

    tokenize_value(line, tokens, i);
}

fn tokenize_fresh(line: &str) -> (Vec<Token>, LineState) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::with_capacity(8);
    let mut i = 0;

    scan_ws(&mut tokens, bytes, &mut i);
    if i >= len {
        return (tokens, LineState::Code);
    }

    if bytes[i] == b';' || bytes[i] == b'#' {
        push(&mut tokens, TokenKind::Comment, i, len - i);
        return (tokens, LineState::Code);
    }

    if bytes[i] == b'[' {
        tokenize_section(line, &mut tokens, &mut i);
        return (tokens, LineState::Code);
    }

    let key_start = i;
    while i < len {
        let c = bytes[i];
        if c == b'=' || c == b':' || c == b';' || c == b'#' {
            break;
        }
        i += 1;
    }
    let stop = i;
    let has_separator = stop < len && (bytes[stop] == b'=' || bytes[stop] == b':');

    if has_separator {
        let mut key_end = stop;
        while key_end > key_start && (bytes[key_end - 1] == b' ' || bytes[key_end - 1] == b'\t') {
            key_end -= 1;
        }
        push(
            &mut tokens,
            TokenKind::Attribute,
            key_start,
            key_end - key_start,
        );
        push(&mut tokens, TokenKind::Whitespace, key_end, stop - key_end);
        push(&mut tokens, TokenKind::Operator, stop, 1);
        i = stop + 1;
    } else {
        i = key_start;
    }

    tokenize_value(line, &mut tokens, &mut i);

    let end = if ends_with_continuation(bytes) {
        CONT
    } else {
        LineState::Code
    };
    (tokens, end)
}

fn tokenize_continuation(line: &str) -> (Vec<Token>, LineState) {
    let mut tokens = Vec::with_capacity(8);
    let mut i = 0;
    tokenize_value(line, &mut tokens, &mut i);
    let end = if ends_with_continuation(line.as_bytes()) {
        CONT
    } else {
        LineState::Code
    };
    (tokens, end)
}

pub(super) fn tokenize(line: &str, state: LineState) -> (Vec<Token>, LineState) {
    match state {
        LineState::Str { .. } => tokenize_continuation(line),

        _ => tokenize_fresh(line),
    }
}
