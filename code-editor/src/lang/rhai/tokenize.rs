//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::*;
use crate::lang::{LineState, scan_block_comment, scan_ws};

const KEYWORDS: &[&str] = &[
    "let",
    "const",
    "if",
    "else",
    "while",
    "loop",
    "for",
    "in",
    "do",
    "until",
    "break",
    "continue",
    "return",
    "throw",
    "try",
    "catch",
    "fn",
    "private",
    "import",
    "export",
    "as",
    "switch",
    "is",
    "type_of",
    "print",
    "debug",
    "true",
    "false",
    "this",
    "call",
    "curry",
    "is_def_fn",
    "is_def_var",
    "is_shared",
    "eval",
    "global",
];

const BUILTIN_TYPES: &[&str] = &[
    "bool", "char", "i64", "f64", "String", "Array", "Map", "Blob", "Dynamic", "Instant", "FnPtr",
    "Decimal",
];

pub(in crate::lang) fn tokenize(line: &str, state: LineState) -> (Vec<Token>, LineState) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::with_capacity(16);
    let mut i = 0;
    let mut depth: u32 = if let LineState::BlockComment(d) = state {
        u32::from(d)
    } else {
        0
    };

    if let LineState::Str { quote: b'`', .. } = state {
        let closed = scan_backtick_template(&mut i, line, bytes, &mut tokens, 0);
        if !closed {
            return (tokens, state);
        }
    }

    while i < len {
        if depth > 0 {
            let start = i;
            depth = scan_block_comment(&mut i, bytes, depth);
            tokens.push(Token {
                kind: TokenKind::Comment,
                start,
                len: i - start,
            });
            continue;
        }

        if let Some(carry) = consume_token(&mut i, line, bytes, &mut tokens) {
            return (tokens, carry);
        }
    }

    let end = if depth > 0 {
        LineState::BlockComment(depth.min(u16::MAX as u32) as u16)
    } else {
        LineState::Code
    };
    (tokens, end)
}

fn consume_token(
    i: &mut usize,
    line: &str,
    bytes: &[u8],
    tokens: &mut Vec<Token>,
) -> Option<LineState> {
    let len = bytes.len();
    let b = bytes[*i];

    if b == b' ' || b == b'\t' {
        scan_ws(tokens, bytes, i);
        return None;
    }

    if b == b'/' && *i + 1 < len && bytes[*i + 1] == b'/' {
        push(tokens, TokenKind::Comment, *i, len);
        *i = len;
        return None;
    }

    if b == b'/' && *i + 1 < len && bytes[*i + 1] == b'*' {
        let start = *i;
        *i += 2;
        let depth = scan_block_comment(i, bytes, 1);
        push(tokens, TokenKind::Comment, start, *i);
        return (depth > 0).then_some(LineState::BlockComment(depth.min(u16::MAX as u32) as u16));
    }

    if b == b'`' {
        let bt = *i;
        *i += 1;
        if scan_backtick_template(i, line, bytes, tokens, bt) {
            return None;
        }
        return Some(LineState::Str {
            quote: b'`',
            raw: false,
            hashes: 0,
            triple: false,
        });
    }

    if b == b'"' {
        let start = *i;
        *i += 1;
        while *i < len {
            if bytes[*i] == b'\\' && *i + 1 < len {
                *i += 2;
            } else if bytes[*i] == b'"' {
                *i += 1;
                break;
            } else {
                *i += 1;
            }
        }
        push(tokens, TokenKind::String, start, *i);
        return None;
    }

    if b == b'\'' {
        if let Some(end) = consume_char_literal(line, *i) {
            push(tokens, TokenKind::CharLit, *i, end);
            *i = end;
        } else {
            push(tokens, TokenKind::Punctuation, *i, *i + 1);
            *i += 1;
        }
        return None;
    }

    if b.is_ascii_digit() || (b == b'.' && *i + 1 < len && bytes[*i + 1].is_ascii_digit()) {
        let start = *i;
        consume_number(i, bytes, NumberOpts::RUST_LIKE);
        push(tokens, TokenKind::Number, start, *i);
        return None;
    }

    if is_ident_start(b) {
        let start = *i;
        while *i < len && is_ident_continue(bytes[*i]) {
            *i += 1;
        }
        let word = &line[start..*i];
        let kind = if KEYWORDS.contains(&word) {
            TokenKind::Keyword
        } else if BUILTIN_TYPES.contains(&word)
            || word.chars().next().is_some_and(|c| c.is_uppercase())
        {
            TokenKind::TypeName
        } else {
            TokenKind::Identifier
        };
        push(tokens, kind, start, *i);
        return None;
    }

    if matches!(
        b,
        b'+' | b'-' | b'*' | b'/' | b'%' | b'=' | b'!' | b'<' | b'>' | b'&' | b'|' | b'^' | b'~'
    ) {
        let start = *i;
        *i += 1;
        if *i < len
            && matches!(
                (b, bytes[*i]),
                (b'=', b'=')
                    | (b'!', b'=')
                    | (b'<', b'=')
                    | (b'>', b'=')
                    | (b'-', b'>')
                    | (b'=', b'>')
                    | (b'&', b'&')
                    | (b'|', b'|')
                    | (b'+', b'=')
                    | (b'-', b'=')
                    | (b'*', b'=')
                    | (b'/', b'=')
                    | (b'*', b'*')
                    | (b'<', b'<')
                    | (b'>', b'>')
                    | (b'%', b'=')
                    | (b'&', b'=')
                    | (b'|', b'=')
                    | (b'^', b'=')
            )
        {
            *i += 1;
        }
        push(tokens, TokenKind::Operator, start, *i);
        return None;
    }

    if b == b'.' && *i + 1 < len && bytes[*i + 1] == b'.' {
        let start = *i;
        *i += 2;
        if *i < len && bytes[*i] == b'=' {
            *i += 1;
        }
        push(tokens, TokenKind::Operator, start, *i);
        return None;
    }

    if b == b'?' && *i + 1 < len && matches!(bytes[*i + 1], b'.' | b'?') {
        push(tokens, TokenKind::Operator, *i, *i + 2);
        *i += 2;
        return None;
    }

    if matches!(
        b,
        b'(' | b')' | b'{' | b'}' | b'[' | b']' | b';' | b':' | b',' | b'.' | b'@' | b'?' | b'#'
    ) {
        push(tokens, TokenKind::Punctuation, *i, *i + 1);
        *i += 1;
        return None;
    }

    let ch_len = line[*i..].chars().next().map_or(1, |c| c.len_utf8());
    push(tokens, TokenKind::Identifier, *i, *i + ch_len);
    *i += ch_len;
    None
}

#[inline]
fn push(tokens: &mut Vec<Token>, kind: TokenKind, start: usize, end: usize) {
    if end > start {
        tokens.push(Token {
            kind,
            start,
            len: end - start,
        });
    }
}

fn scan_backtick_template(
    i: &mut usize,
    line: &str,
    bytes: &[u8],
    tokens: &mut Vec<Token>,
    mut seg_start: usize,
) -> bool {
    let len = bytes.len();
    while *i < len {
        match bytes[*i] {
            b'`' => {
                *i += 1;
                push(tokens, TokenKind::String, seg_start, *i);
                return true;
            }
            b'$' if *i + 1 < len && bytes[*i + 1] == b'{' => {
                push(tokens, TokenKind::String, seg_start, *i);
                push(tokens, TokenKind::Punctuation, *i, *i + 2);
                *i += 2;
                scan_interp_expr(i, line, bytes, tokens);
                seg_start = *i;
            }
            _ => *i += 1,
        }
    }
    push(tokens, TokenKind::String, seg_start, *i);
    false
}

fn scan_interp_expr(i: &mut usize, line: &str, bytes: &[u8], tokens: &mut Vec<Token>) {
    let len = bytes.len();
    let mut depth = 1u32;
    while *i < len {
        match bytes[*i] {
            b'{' => {
                depth += 1;
                push(tokens, TokenKind::Punctuation, *i, *i + 1);
                *i += 1;
            }
            b'}' => {
                depth -= 1;
                push(tokens, TokenKind::Punctuation, *i, *i + 1);
                *i += 1;
                if depth == 0 {
                    return;
                }
            }

            _ => {
                let _ = consume_token(i, line, bytes, tokens);
            }
        }
    }
}
