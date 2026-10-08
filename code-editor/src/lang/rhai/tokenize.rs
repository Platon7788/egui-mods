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

// Десять parent frames по пять бит: полный текущий brace/comment depth
// хранится отдельно. Редкие превышения получают консервативный fallback.
const MAX_TEMPLATE_PARENTS: usize = 10;
const LEVEL_SHIFT: u32 = 50;
const QUOTED_BIT: u64 = 1 << 54;

pub(in crate::lang) fn tokenize(line: &str, state: LineState) -> (Vec<Token>, LineState) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::with_capacity(16);
    let mut i = 0;
    let mut depth = state.comment_depth();

    if matches!(
        state,
        LineState::Str { quote: b'`', .. } | LineState::RhaiTemplate { .. }
    ) {
        let carry = scan_backtick_template(&mut i, line, bytes, &mut tokens, 0, state);
        if carry != LineState::Code {
            return (tokens, carry);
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
        LineState::comment(depth)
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
        return (depth > 0).then_some(LineState::comment(depth));
    }

    if b == b'`' {
        let bt = *i;
        *i += 1;
        let carry = scan_backtick_template(i, line, bytes, tokens, bt, LineState::Code);
        return (carry != LineState::Code).then_some(carry);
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
    state: LineState,
) -> LineState {
    let len = bytes.len();
    let (mut packed, mut depth, mut comment_depth) = match state {
        LineState::RhaiTemplate {
            packed,
            depth,
            comment_depth,
        } => (packed, depth, comment_depth),
        _ => (0, 0, 0),
    };
    if ((packed >> LEVEL_SHIFT) & 15) as usize > MAX_TEMPLATE_PARENTS {
        push(tokens, TokenKind::String, seg_start, len);
        *i = len;
        return LineState::Str {
            quote: b'`',
            raw: false,
            hashes: 0,
            triple: false,
        };
    }
    while *i < len {
        if comment_depth > 0 {
            let start = *i;
            comment_depth = scan_block_comment(i, bytes, comment_depth);
            push(tokens, TokenKind::Comment, start, *i);
            continue;
        }
        if packed & QUOTED_BIT != 0 {
            let start = *i;
            let (end, closed) = crate::lang::scan_dq_string_body(bytes, *i);
            *i = end;
            push(tokens, TokenKind::String, start, *i);
            if closed {
                packed &= !QUOTED_BIT;
            }
            continue;
        }
        if depth == 0 {
            match bytes[*i] {
                b'`' if bytes.get(*i + 1) == Some(&b'`') => *i += 2,
                b'`' => {
                    *i += 1;
                    push(tokens, TokenKind::String, seg_start, *i);
                    let levels = ((packed >> LEVEL_SHIFT) & 15) as usize;
                    if levels == 0 {
                        return LineState::Code;
                    }
                    let shift = (levels - 1) * 5;
                    depth = ((packed >> shift) & 31) as usize;
                    packed &= !(31 << shift);
                    packed =
                        (packed & !(15 << LEVEL_SHIFT)) | (((levels - 1) as u64) << LEVEL_SHIFT);
                }
                b'$' if bytes.get(*i + 1) == Some(&b'{') => {
                    push(tokens, TokenKind::String, seg_start, *i);
                    push(tokens, TokenKind::Punctuation, *i, *i + 2);
                    *i += 2;
                    depth = 1;
                }
                _ => *i += 1,
            }
            continue;
        }
        let start = *i;
        if bytes[*i..].starts_with(b"//") {
            push(tokens, TokenKind::Comment, *i, len);
            *i = len;
            break;
        }
        if bytes[*i..].starts_with(b"/*") {
            *i += 2;
            comment_depth = scan_block_comment(i, bytes, 1);
            push(tokens, TokenKind::Comment, start, *i);
            continue;
        }
        match bytes[*i] {
            b'`' => {
                let levels = ((packed >> LEVEL_SHIFT) & 15) as usize;
                if levels >= MAX_TEMPLATE_PARENTS || depth > 31 {
                    // Не рекурсируем и не усекаем parent depth. Остаток
                    // строки становится literal; следующий tick восстановит Code.
                    push(tokens, TokenKind::String, *i, len);
                    *i = len;
                    return LineState::Str {
                        quote: b'`',
                        raw: false,
                        hashes: 0,
                        triple: false,
                    };
                }
                packed |= (depth as u64) << (levels * 5);
                packed = (packed & !(15 << LEVEL_SHIFT)) | (((levels + 1) as u64) << LEVEL_SHIFT);
                depth = 0;
                seg_start = *i;
                *i += 1;
            }
            b'"' => {
                *i += 1;
                let (end, closed) = crate::lang::scan_dq_string_body(bytes, *i);
                *i = end;
                push(tokens, TokenKind::String, start, *i);
                if !closed {
                    packed |= QUOTED_BIT;
                }
            }
            b'{' => {
                depth = depth.saturating_add(1);
                push(tokens, TokenKind::Punctuation, *i, *i + 1);
                *i += 1;
            }
            b'}' => {
                depth -= 1;
                push(tokens, TokenKind::Punctuation, *i, *i + 1);
                *i += 1;
                if depth == 0 {
                    seg_start = *i;
                }
            }

            _ => {
                let _ = consume_token(i, line, bytes, tokens);
            }
        }
    }
    if depth == 0 {
        push(tokens, TokenKind::String, seg_start, *i);
    }
    if packed == 0 && depth == 0 && comment_depth == 0 {
        LineState::Str {
            quote: b'`',
            raw: false,
            hashes: 0,
            triple: false,
        }
    } else {
        LineState::RhaiTemplate {
            packed,
            depth,
            comment_depth,
        }
    }
}
