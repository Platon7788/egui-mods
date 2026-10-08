//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::*;

pub(in crate::lang) fn block_body_line(line: &str, indent: usize) -> Option<Vec<Token>> {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut ws = 0;
    while ws < len && (bytes[ws] == b' ' || bytes[ws] == b'\t') {
        ws += 1;
    }
    let blank = ws == len;
    if !blank && ws < indent {
        return None;
    }
    let mut tokens = Vec::new();
    if ws > 0 {
        tokens.push(Token {
            kind: TokenKind::Whitespace,
            start: 0,
            len: ws,
        });
    }
    if ws < len {
        tokens.push(Token {
            kind: TokenKind::String,
            start: ws,
            len: len - ws,
        });
    }
    Some(tokens)
}

fn end_state(pending_block: Option<LineState>) -> LineState {
    match pending_block {
        Some(state) => state,
        None => LineState::Code,
    }
}

pub(in crate::lang) fn tokenize(line: &str) -> (Vec<Token>, LineState) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::with_capacity(16);
    let mut i = 0;
    let mut lead_indent = 0usize;

    let mut pending_block = None;

    if i < len && (bytes[i] == b' ' || bytes[i] == b'\t') {
        let start = i;
        while i < len && (bytes[i] == b' ' || bytes[i] == b'\t') {
            i += 1;
        }
        lead_indent = i - start;
        tokens.push(Token {
            kind: TokenKind::Whitespace,
            start,
            len: i - start,
        });
    }

    // Compact mapping после sequence markers имеет собственный parent indent.
    let mut content_start = i;
    let mut sequence_indent = lead_indent;
    while bytes.get(content_start) == Some(&b'-')
        && bytes
            .get(content_start + 1)
            .is_some_and(|b| matches!(b, b' ' | b'\t'))
    {
        sequence_indent = content_start;
        content_start += 1;
        while bytes
            .get(content_start)
            .is_some_and(|b| matches!(b, b' ' | b'\t'))
        {
            content_start += 1;
        }
    }
    // У `- |` scalar принадлежит самой sequence; у `- key: |` — mapping.
    if matches!(bytes.get(content_start), Some(b'|' | b'>')) {
        lead_indent = sequence_indent;
    } else {
        lead_indent = content_start;
    }

    if i < len && bytes[i] == b'#' {
        tokens.push(Token {
            kind: TokenKind::Comment,
            start: i,
            len: len - i,
        });
        return (tokens, LineState::Code);
    }

    if i < len && bytes[i] == b'%' {
        tokens.push(Token {
            kind: TokenKind::Attribute,
            start: i,
            len: len - i,
        });
        return (tokens, LineState::Code);
    }

    if (bytes[i..].starts_with(b"---") || bytes[i..].starts_with(b"..."))
        && (i + 3 == len || bytes[i + 3] == b' ' || bytes[i + 3] == b'\t')
    {
        tokens.push(Token {
            kind: TokenKind::Keyword,
            start: i,
            len: 3,
        });
        i += 3;
    }

    while i < len {
        let b = bytes[i];

        if b == b' ' || b == b'\t' {
            scan_ws(&mut tokens, bytes, &mut i);
            continue;
        }

        if b == b'#' && (i == 0 || bytes[i - 1] == b' ' || bytes[i - 1] == b'\t') {
            tokens.push(Token {
                kind: TokenKind::Comment,
                start: i,
                len: len - i,
            });
            return (tokens, end_state(pending_block));
        }

        if b == b'~' {
            tokens.push(Token {
                kind: TokenKind::Keyword,
                start: i,
                len: 1,
            });
            i += 1;
            continue;
        }

        if b == b'|' || b == b'>' {
            let start = i;
            i += 1;
            let mut explicit_indent = None;
            while i < len && matches!(bytes[i], b'-' | b'+' | b'0'..=b'9') {
                if matches!(bytes[i], b'1'..=b'9') {
                    explicit_indent = Some(usize::from(bytes[i] - b'0'));
                }
                i += 1;
            }
            tokens.push(Token {
                kind: TokenKind::Operator,
                start,
                len: i - start,
            });

            let mut k = i;
            while k < len && (bytes[k] == b' ' || bytes[k] == b'\t') {
                k += 1;
            }
            if k >= len || bytes[k] == b'#' {
                pending_block = Some(if let Some(offset) = explicit_indent {
                    let indent = lead_indent.saturating_add(offset);
                    if let Ok(indent) = u16::try_from(indent) {
                        LineState::YamlBlock { indent }
                    } else {
                        LineState::YamlBlockWide { indent }
                    }
                } else {
                    LineState::YamlBlockPending {
                        minimum: lead_indent.saturating_add(1),
                    }
                });
            }
            continue;
        }

        if (b == b'&' || b == b'*') && i + 1 < len && is_ident_start(bytes[i + 1]) {
            let start = i;
            i += 1;
            while i < len && is_ident_continue(bytes[i]) {
                i += 1;
            }
            tokens.push(Token {
                kind: TokenKind::MacroCall,
                start,
                len: i - start,
            });
            continue;
        }

        if b == b'!' {
            let start = i;
            i += 1;
            while i < len && !matches!(bytes[i], b' ' | b'\t' | b'\n' | b',') {
                i += 1;
            }
            tokens.push(Token {
                kind: TokenKind::TypeName,
                start,
                len: i - start,
            });
            continue;
        }

        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len && quote == b'"' {
                    i += 2;
                } else if bytes[i] == quote {
                    if quote == b'\'' && i + 1 < len && bytes[i + 1] == b'\'' {
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else {
                    i += 1;
                }
            }

            let mut j = i;
            while j < len && (bytes[j] == b' ' || bytes[j] == b'\t') {
                j += 1;
            }
            let kind = if j < len
                && bytes[j] == b':'
                && (j + 1 >= len || bytes[j + 1] == b' ' || bytes[j + 1] == b'\t')
            {
                TokenKind::Attribute
            } else {
                TokenKind::String
            };
            tokens.push(Token {
                kind,
                start,
                len: i - start,
            });
            continue;
        }

        if b == b':' && (i + 1 >= len || bytes[i + 1] == b' ' || bytes[i + 1] == b'\t') {
            tokens.push(Token {
                kind: TokenKind::Operator,
                start: i,
                len: 1,
            });
            i += 1;
            continue;
        }

        if b == b'-' && (i + 1 >= len || bytes[i + 1] == b' ' || bytes[i + 1] == b'\t') {
            tokens.push(Token {
                kind: TokenKind::Punctuation,
                start: i,
                len: 1,
            });
            i += 1;
            continue;
        }

        if matches!(b, b'{' | b'}' | b'[' | b']' | b',') {
            tokens.push(Token {
                kind: TokenKind::Punctuation,
                start: i,
                len: 1,
            });
            i += 1;
            continue;
        }

        if b == b'.' || ((b == b'-' || b == b'+') && i + 1 < len && bytes[i + 1] == b'.') {
            let start = i;
            let after = if b == b'.' { i + 1 } else { i + 2 };
            let word = &bytes[after..];
            let matched = word.starts_with(b"inf")
                || word.starts_with(b"Inf")
                || word.starts_with(b"INF")
                || word.starts_with(b"nan")
                || word.starts_with(b"NaN")
                || word.starts_with(b"NAN");
            let end = after + 3;
            if matched
                && (end >= len || matches!(bytes[end], b' ' | b'\t' | b'#' | b',' | b']' | b'}'))
            {
                tokens.push(Token {
                    kind: TokenKind::Number,
                    start,
                    len: end - start,
                });
                i = end;
                continue;
            }
        }

        if b.is_ascii_digit()
            || ((b == b'-' || b == b'+') && i + 1 < len && bytes[i + 1].is_ascii_digit())
        {
            let start = i;
            let save = i;
            if b == b'-' || b == b'+' {
                i += 1;
            }
            consume_number(&mut i, bytes, NumberOpts::RUST_LIKE);
            if i >= len || matches!(bytes[i], b' ' | b'\t' | b'#' | b',' | b']' | b'}') {
                tokens.push(Token {
                    kind: TokenKind::Number,
                    start,
                    len: i - start,
                });
                continue;
            }
            i = save;
        }

        {
            let start = i;
            while i < len {
                let c = bytes[i];
                if c == b'#' && i > 0 && matches!(bytes[i - 1], b' ' | b'\t') {
                    break;
                }
                if c == b':' && (i + 1 >= len || bytes[i + 1] == b' ' || bytes[i + 1] == b'\t') {
                    break;
                }
                if matches!(c, b'{' | b'}' | b'[' | b']' | b',') {
                    break;
                }
                i += 1;
            }

            if i == start && i < len {
                let adv = line[i..].chars().next().map_or(1, |c| c.len_utf8());
                tokens.push(Token {
                    kind: TokenKind::Punctuation,
                    start,
                    len: adv,
                });
                i += adv;
                continue;
            }

            let mut end = i;
            while end > start && matches!(bytes[end - 1], b' ' | b'\t') {
                end -= 1;
            }

            let stopped_at_key_colon = i < len && bytes[i] == b':';
            if end > start {
                let word = &line[start..end];
                let kind = if KEYWORDS.contains(&word) {
                    TokenKind::Keyword
                } else if stopped_at_key_colon {
                    TokenKind::Attribute
                } else {
                    TokenKind::Identifier
                };
                tokens.push(Token {
                    kind,
                    start,
                    len: end - start,
                });
            }
            if end < i {
                tokens.push(Token {
                    kind: TokenKind::Whitespace,
                    start: end,
                    len: i - end,
                });
            }
        }
    }

    (tokens, end_state(pending_block))
}
