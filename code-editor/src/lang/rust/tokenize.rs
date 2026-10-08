//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::keywords::{builtin_types_set, keywords_set};
use super::strings::{scan_raw_str_body, scan_str_body, str_carry};
use super::*;
use crate::lang::{LineState, scan_block_comment, scan_ws};

// Скобки внутри литералов/комментариев не закрывают attribute; внутреннее
// состояние и глубина attribute сохраняются независимо между строками.
fn scan_attribute(i: &mut usize, line: &str, bytes: &[u8], state: LineState) -> LineState {
    let (mut depth, mut comment_depth, mut string, mut raw_hashes) = match state {
        LineState::RustAttribute {
            depth,
            comment_depth,
            string,
            raw_hashes,
        } => (depth, comment_depth, string, raw_hashes),
        _ => (0, 0, false, 0),
    };
    while *i < bytes.len() {
        if comment_depth > 0 {
            comment_depth = scan_block_comment(i, bytes, comment_depth);
            continue;
        }
        if string {
            let closed = if raw_hashes > 0 {
                scan_raw_str_body(i, bytes, usize::from(raw_hashes - 1))
            } else {
                scan_str_body(i, bytes)
            };
            if closed {
                string = false;
                raw_hashes = 0;
            }
            continue;
        }
        if bytes[*i..].starts_with(b"//") {
            *i = bytes.len();
            break;
        }
        if bytes[*i..].starts_with(b"/*") {
            *i += 2;
            comment_depth = 1;
            continue;
        }
        if bytes[*i] == b'r' {
            let mut content = *i + 1;
            while bytes.get(content) == Some(&b'#') {
                content += 1;
            }
            if bytes.get(content) == Some(&b'"') {
                let hashes = content - *i - 1;
                *i = content + 1;
                if let Ok(count) = u16::try_from(hashes + 1) {
                    string = true;
                    raw_hashes = count;
                } else if !scan_raw_str_body(i, bytes, hashes) {
                    // Невалидный Rust delimiter >65534: сохраняем literal,
                    // но отказываемся от внешнего attribute state.
                    return LineState::raw_string(hashes);
                }
                continue;
            }
        }
        if bytes[*i] == b'"' {
            *i += 1;
            string = true;
            continue;
        }
        if let Some(end) = consume_char_literal(line, *i) {
            *i = end;
            continue;
        }
        match bytes[*i] {
            b'[' => depth = depth.saturating_add(1),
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
        // Вход consume_char_literal и slice остаётся на UTF-8 границе.
        *i += line[*i..].chars().next().map_or(1, char::len_utf8);
    }
    if depth == 0 {
        LineState::Code
    } else {
        LineState::RustAttribute {
            depth,
            comment_depth,
            string,
            raw_hashes,
        }
    }
}

pub(in crate::lang) fn tokenize(line: &str, state: LineState) -> (Vec<Token>, LineState) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::with_capacity(16);
    let mut i = 0;

    let mut depth = state.comment_depth();

    if matches!(state, LineState::RustAttribute { .. }) {
        let carry = scan_attribute(&mut i, line, bytes, state);
        if i > 0 {
            tokens.push(Token {
                kind: TokenKind::Attribute,
                start: 0,
                len: i,
            });
        }
        if carry != LineState::Code {
            return (tokens, carry);
        }
    }

    if matches!(
        state,
        LineState::Str { .. } | LineState::DeepRawString { .. }
    ) {
        let closed = if let Some(hashes) = state.raw_hashes() {
            scan_raw_str_body(&mut i, bytes, hashes)
        } else {
            scan_str_body(&mut i, bytes)
        };
        if i > 0 {
            tokens.push(Token {
                kind: TokenKind::String,
                start: 0,
                len: i,
            });
        }
        if !closed {
            return (tokens, state);
        }
    }

    if depth == 0 && matches!(state, LineState::Code) {
        let trimmed = line.trim();
        if trimmed.starts_with("// USER CODE BEGIN") || trimmed.starts_with("// USER CODE END") {
            tokens.push(Token {
                kind: TokenKind::UserCodeMarker,
                start: 0,
                len: line.len(),
            });
            return (tokens, LineState::Code);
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

        let b = bytes[i];

        if b == b' ' || b == b'\t' {
            scan_ws(&mut tokens, bytes, &mut i);
            continue;
        }

        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            let is_doc =
                (i + 2 < len && bytes[i + 2] == b'/' && !(i + 3 < len && bytes[i + 3] == b'/'))
                    || (i + 2 < len && bytes[i + 2] == b'!');
            tokens.push(Token {
                kind: if is_doc {
                    TokenKind::DocComment
                } else {
                    TokenKind::Comment
                },
                start: i,
                len: len - i,
            });
            return (tokens, LineState::Code);
        }

        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;

            let is_doc = i + 2 < len
                && ((bytes[i + 2] == b'*' && !(i + 3 < len && bytes[i + 3] == b'/'))
                    || bytes[i + 2] == b'!');
            i += 2;
            depth = scan_block_comment(&mut i, bytes, 1);
            tokens.push(Token {
                kind: if is_doc {
                    TokenKind::DocComment
                } else {
                    TokenKind::Comment
                },
                start,
                len: i - start,
            });
            continue;
        }

        if b == b'#' && i + 1 < len && (bytes[i + 1] == b'[' || bytes[i + 1] == b'!') {
            let start = i;

            if bytes[i + 1] == b'!' && !(i + 2 < len && bytes[i + 2] == b'[') {
                tokens.push(Token {
                    kind: TokenKind::Punctuation,
                    start,
                    len: 1,
                });
                i += 1;
                continue;
            }
            let carry = scan_attribute(&mut i, line, bytes, LineState::Code);
            tokens.push(Token {
                kind: TokenKind::Attribute,
                start,
                len: i - start,
            });
            if carry != LineState::Code {
                return (tokens, carry);
            }
            continue;
        }

        if b == b'"' {
            let start = i;
            i += 1;
            let closed = scan_str_body(&mut i, bytes);
            tokens.push(Token {
                kind: TokenKind::String,
                start,
                len: i - start,
            });
            if !closed {
                return (tokens, str_carry(false, 0));
            }
            continue;
        }

        if b == b'b' && i + 1 < len && (bytes[i + 1] == b'"' || bytes[i + 1] == b'\'') {
            if bytes[i + 1] == b'"' {
                let start = i;
                i += 2;
                let closed = scan_str_body(&mut i, bytes);
                tokens.push(Token {
                    kind: TokenKind::String,
                    start,
                    len: i - start,
                });
                if !closed {
                    return (tokens, str_carry(false, 0));
                }
                continue;
            } else if let Some(end) = consume_char_literal(line, i + 1) {
                tokens.push(Token {
                    kind: TokenKind::CharLit,
                    start: i,
                    len: end - i,
                });
                i = end;
                continue;
            }
        }

        if b == b'c' && i + 1 < len && bytes[i + 1] == b'"' {
            let start = i;
            i += 2;
            let closed = scan_str_body(&mut i, bytes);
            tokens.push(Token {
                kind: TokenKind::String,
                start,
                len: i - start,
            });
            if !closed {
                return (tokens, str_carry(false, 0));
            }
            continue;
        }

        if b == b'r' && i + 2 < len && bytes[i + 1] == b'#' && is_ident_start(bytes[i + 2]) {
            let start = i;
            i += 2;
            while i < len && is_ident_continue(bytes[i]) {
                i += 1;
            }
            tokens.push(Token {
                kind: TokenKind::Identifier,
                start,
                len: i - start,
            });
            continue;
        }

        if (b == b'r' && i + 1 < len && (bytes[i + 1] == b'"' || bytes[i + 1] == b'#'))
            || ((b == b'b' || b == b'c')
                && i + 2 < len
                && bytes[i + 1] == b'r'
                && (bytes[i + 2] == b'"' || bytes[i + 2] == b'#'))
        {
            let start = i;

            if b == b'b' || b == b'c' {
                i += 1;
            }
            i += 1;
            let mut hashes = 0usize;
            while i < len && bytes[i] == b'#' {
                hashes += 1;
                i += 1;
            }
            if i < len && bytes[i] == b'"' {
                i += 1;
                let closed = scan_raw_str_body(&mut i, bytes, hashes);
                tokens.push(Token {
                    kind: TokenKind::String,
                    start,
                    len: i - start,
                });
                if !closed {
                    return (tokens, LineState::raw_string(hashes));
                }
                continue;
            }
            i = start;
        }

        if let Some(end) = consume_char_literal(line, i) {
            tokens.push(Token {
                kind: TokenKind::CharLit,
                start: i,
                len: end - i,
            });
            i = end;
            continue;
        }

        if b == b'\'' && i + 1 < len && is_ident_start(bytes[i + 1]) {
            let start = i;
            i += 1;
            while i < len && is_ident_continue(bytes[i]) {
                i += 1;
            }
            tokens.push(Token {
                kind: TokenKind::Lifetime,
                start,
                len: i - start,
            });
            continue;
        }

        if b.is_ascii_digit() || (b == b'.' && i + 1 < len && bytes[i + 1].is_ascii_digit()) {
            let start = i;
            consume_number(&mut i, bytes, NumberOpts::RUST_LIKE);

            if i < len && is_ident_start(bytes[i]) {
                while i < len && is_ident_continue(bytes[i]) {
                    i += 1;
                }
            }
            tokens.push(Token {
                kind: TokenKind::Number,
                start,
                len: i - start,
            });
            continue;
        }

        if is_ident_start(b) {
            let start = i;
            while i < len && is_ident_continue(bytes[i]) {
                i += 1;
            }
            let word = &line[start..i];

            if i < len
                && bytes[i] == b'!'
                && !(i + 1 < len && bytes[i + 1] == b'=')
                && (!keywords_set().contains(word) || word == "macro_rules")
            {
                i += 1;
                tokens.push(Token {
                    kind: TokenKind::MacroCall,
                    start,
                    len: i - start,
                });
                continue;
            }
            let kind = if keywords_set().contains(word) {
                TokenKind::Keyword
            } else if builtin_types_set().contains(word)
                || word.chars().next().is_some_and(|c| c.is_uppercase())
            {
                TokenKind::TypeName
            } else {
                TokenKind::Identifier
            };
            tokens.push(Token {
                kind,
                start,
                len: i - start,
            });
            continue;
        }

        if b == b'.' && i + 1 < len && bytes[i + 1] == b'.' {
            let start = i;
            i += 2;
            if i < len && bytes[i] == b'=' {
                i += 1;
            }
            tokens.push(Token {
                kind: TokenKind::Operator,
                start,
                len: i - start,
            });
            continue;
        }

        if matches!(
            b,
            b'+' | b'-'
                | b'*'
                | b'/'
                | b'%'
                | b'='
                | b'!'
                | b'<'
                | b'>'
                | b'&'
                | b'|'
                | b'^'
                | b'~'
        ) {
            let start = i;
            i += 1;
            if i < len
                && matches!(
                    (b, bytes[i]),
                    (b'=', b'=')
                        | (b'!', b'=')
                        | (b'<', b'=')
                        | (b'>', b'=')
                        | (b'-', b'>')
                        | (b'=', b'>')
                        | (b'&', b'&')
                        | (b'|', b'|')
                        | (b'<', b'<')
                        | (b'>', b'>')
                        | (b'+', b'=')
                        | (b'-', b'=')
                        | (b'*', b'=')
                        | (b'/', b'=')
                        | (b'%', b'=')
                        | (b'&', b'=')
                        | (b'|', b'=')
                        | (b'^', b'=')
                )
            {
                i += 1;
            }
            tokens.push(Token {
                kind: TokenKind::Operator,
                start,
                len: i - start,
            });
            continue;
        }

        if matches!(
            b,
            b'(' | b')'
                | b'{'
                | b'}'
                | b'['
                | b']'
                | b';'
                | b':'
                | b','
                | b'.'
                | b'@'
                | b'?'
                | b'#'
        ) {
            tokens.push(Token {
                kind: TokenKind::Punctuation,
                start: i,
                len: 1,
            });
            i += 1;
            continue;
        }

        let ch_len = line[i..].chars().next().map_or(1, |c| c.len_utf8());
        tokens.push(Token {
            kind: TokenKind::Identifier,
            start: i,
            len: ch_len,
        });
        i += ch_len;
    }

    let end = if depth > 0 {
        LineState::comment(depth)
    } else {
        LineState::Code
    };
    (tokens, end)
}
