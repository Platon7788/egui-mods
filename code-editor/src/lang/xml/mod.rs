//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::{is_ident_continue, is_ident_start, scan_until};
use crate::lang::{LineState, SyntaxDefinition};
use crate::token::{Token, TokenKind};

#[cfg(test)]
mod tests;

pub struct XmlLang;

impl SyntaxDefinition for XmlLang {
    fn name(&self) -> &str {
        "XML"
    }

    fn tokenize_line(&self, line: &str, state: LineState) -> (Vec<Token>, LineState) {
        tokenize(line, state)
    }

    fn line_comment_prefix(&self) -> Option<&str> {
        None
    }
    fn block_comment_delimiters(&self) -> Option<(&str, &str)> {
        Some(("<!--", "-->"))
    }

    fn bracket_pairs(&self) -> &[(char, char)] {
        &[('(', ')'), ('{', '}'), ('[', ']'), ('<', '>')]
    }

    fn auto_indent_after(&self) -> &[char] {
        &['>']
    }
    fn auto_dedent_on(&self) -> &[char] {
        &[]
    }

    fn auto_close_pairs(&self) -> &[(&str, &str)] {
        &[
            ("(", ")"),
            ("{", "}"),
            ("[", "]"),
            ("\"", "\""),
            ("'", "'"),
            ("<", ">"),
        ]
    }

    fn is_word_char(&self, c: char) -> bool {
        c.is_alphanumeric() || c == '_' || c == '-' || c == ':' || c == '.'
    }
}

#[inline]
fn emit(tokens: &mut Vec<Token>, kind: TokenKind, start: usize, len: usize) {
    if kind == TokenKind::String
        && let Some(previous) = tokens.last_mut()
        && previous.kind == kind
        && previous.start + previous.len == start
    {
        previous.len += len;
        return;
    }
    tokens.push(Token { kind, start, len });
}

// Scanner тела tag общий для первой строки и continuation. XML entities
// внутри multiline attribute остаются выделенными, включая UTF-8 рядом с ними.
fn scan_tag_body(
    i: &mut usize,
    line: &str,
    tokens: &mut Vec<Token>,
    mut quote: u8,
    mut value: bool,
) -> (bool, bool, u8, bool) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    while *i < len {
        if quote != 0 {
            let mut segment = *i;
            while *i < len && bytes[*i] != quote {
                if bytes[*i] == b'&' {
                    if *i > segment {
                        emit(tokens, TokenKind::String, segment, *i - segment);
                    }
                    let entity = *i;
                    *i += 1;
                    while *i < len && !matches!(bytes[*i], b';' | b'&' | b'<') && bytes[*i] != quote
                    {
                        *i += 1;
                    }
                    if bytes.get(*i) == Some(&b';') {
                        *i += 1;
                    }
                    emit(tokens, TokenKind::MacroCall, entity, *i - entity);
                    segment = *i;
                } else {
                    *i += 1;
                }
            }
            if *i < len {
                *i += 1;
                quote = 0;
                value = false;
            }
            if *i > segment {
                emit(tokens, TokenKind::String, segment, *i - segment);
            }
            continue;
        }
        if matches!(bytes[*i], b' ' | b'\t' | b'\r' | b'\n') {
            let start = *i;
            while *i < len && matches!(bytes[*i], b' ' | b'\t' | b'\r' | b'\n') {
                *i += 1;
            }
            emit(tokens, TokenKind::Whitespace, start, *i - start);
            continue;
        }
        if bytes[*i..].starts_with(b"/>") {
            emit(tokens, TokenKind::Punctuation, *i, 2);
            *i += 2;
            return (true, true, 0, false);
        }
        if bytes[*i] == b'>' {
            emit(tokens, TokenKind::Punctuation, *i, 1);
            *i += 1;
            return (true, false, 0, false);
        }
        if bytes[*i] == b'=' {
            emit(tokens, TokenKind::Operator, *i, 1);
            *i += 1;
            value = true;
            continue;
        }
        if matches!(bytes[*i], b'"' | b'\'') {
            let start = *i;
            quote = bytes[*i];
            *i += 1;
            // Открывающая кавычка окрашивается вместе с первой частью строки.
            emit(tokens, TokenKind::String, start, 1);
            continue;
        }
        if value {
            let start = *i;
            while *i < len
                && !matches!(bytes[*i], b' ' | b'\t' | b'\r' | b'\n' | b'>')
                && !bytes[*i..].starts_with(b"/>")
            {
                *i += 1;
            }
            emit(tokens, TokenKind::String, start, *i - start);
            value = false;
            continue;
        }
        if is_ident_start(bytes[*i]) || bytes[*i] == b':' {
            let start = *i;
            while *i < len && (is_ident_continue(bytes[*i]) || matches!(bytes[*i], b'-' | b':')) {
                *i += 1;
            }
            emit(tokens, TokenKind::TypeName, start, *i - start);
            continue;
        }
        let count = line[*i..].chars().next().map_or(1, char::len_utf8);
        emit(tokens, TokenKind::Identifier, *i, count);
        *i += count;
    }
    (false, false, quote, value)
}

fn find_raw_close(bytes: &[u8], from: usize, is_style: bool) -> Option<usize> {
    let needle: &[u8] = if is_style { b"</style" } else { b"</script" };
    let nlen = needle.len();
    let len = bytes.len();
    let mut i = from;
    while i + nlen <= len {
        if bytes[i] == b'<'
            && needle
                .iter()
                .enumerate()
                .all(|(k, n)| bytes[i + k].eq_ignore_ascii_case(n))
            && bytes
                .get(i + nlen)
                .is_none_or(|c| matches!(c, b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>'))
        {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn tokenize(line: &str, state: LineState) -> (Vec<Token>, LineState) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::with_capacity(16);
    let mut i = 0;

    let mut in_block_comment = matches!(state, LineState::BlockComment(_));
    let mut in_cdata = matches!(state, LineState::XmlCdata);
    let mut tag = match state {
        LineState::XmlTag { quote, value, raw } => {
            // Публичное состояние не должно превращать байт UTF-8 в delimiter.
            let quote = if matches!(quote, b'"' | b'\'') {
                quote
            } else {
                0
            };
            Some((quote, value, raw))
        }
        _ => None,
    };

    let mut raw: Option<bool> = match state {
        LineState::HtmlRaw { is_style } => Some(is_style),
        _ => None,
    };

    while i < len {
        if let Some((quote, value, raw_kind)) = tag {
            let (closed, self_closed, quote, value) =
                scan_tag_body(&mut i, line, &mut tokens, quote, value);
            if closed {
                tag = None;
                if !self_closed && matches!(raw_kind, 1 | 2) {
                    raw = Some(raw_kind == 2);
                }
            } else {
                tag = Some((quote, value, raw_kind));
            }
            continue;
        }
        if in_cdata {
            let start = i;
            in_cdata = !scan_until(bytes, &mut i, b"]]>");
            emit(&mut tokens, TokenKind::String, start, i - start);
            continue;
        }
        if let Some(is_style) = raw {
            match find_raw_close(bytes, i, is_style) {
                Some(p) => {
                    if p > i {
                        emit(&mut tokens, TokenKind::String, i, p - i);
                    }
                    i = p;
                    raw = None;
                    continue;
                }
                None => {
                    if len > i {
                        emit(&mut tokens, TokenKind::String, i, len - i);
                    }
                    i = len;
                    continue;
                }
            }
        }

        if in_block_comment {
            let start = i;
            if scan_until(bytes, &mut i, b"-->") {
                in_block_comment = false;
            }
            emit(&mut tokens, TokenKind::Comment, start, i - start);
            continue;
        }

        let b = bytes[i];

        if b == b' ' || b == b'\t' {
            let start = i;
            while i < len && (bytes[i] == b' ' || bytes[i] == b'\t') {
                i += 1;
            }
            emit(&mut tokens, TokenKind::Whitespace, start, i - start);
            continue;
        }

        if b == b'<'
            && i + 3 < len
            && bytes[i + 1] == b'!'
            && bytes[i + 2] == b'-'
            && bytes[i + 3] == b'-'
        {
            let start = i;
            i += 4;
            in_block_comment = !scan_until(bytes, &mut i, b"-->");
            emit(&mut tokens, TokenKind::Comment, start, i - start);
            continue;
        }

        if b == b'<' && i + 9 <= len && &bytes[i..i + 9] == b"<![CDATA[" {
            let start = i;
            i += 9;
            in_cdata = !scan_until(bytes, &mut i, b"]]>");
            emit(&mut tokens, TokenKind::String, start, i - start);
            continue;
        }

        if b == b'<' && i + 1 < len && bytes[i + 1] == b'?' {
            let start = i;
            i += 2;
            scan_until(bytes, &mut i, b"?>");
            emit(&mut tokens, TokenKind::Attribute, start, i - start);
            continue;
        }

        if b == b'<' && i + 1 < len && bytes[i + 1] == b'!' {
            let start = i;
            let mut depth = 0u32;
            while i < len {
                match bytes[i] {
                    b'<' => depth += 1,
                    b'>' => {
                        depth = depth.saturating_sub(1);
                        i += 1;
                        if depth == 0 {
                            break;
                        }
                        continue;
                    }
                    _ => {}
                }
                i += 1;
            }
            emit(&mut tokens, TokenKind::Attribute, start, i - start);
            continue;
        }

        if b == b'<' {
            let start = i;
            i += 1;
            let mut is_close_tag = false;
            if i < len && bytes[i] == b'/' {
                i += 1;
                is_close_tag = true;
            }
            emit(&mut tokens, TokenKind::Punctuation, start, i - start);

            let mut tag_name: Option<(usize, usize)> = None;
            if i < len && (is_ident_start(bytes[i]) || bytes[i] == b':') {
                let name_start = i;
                while i < len
                    && (is_ident_continue(bytes[i])
                        || bytes[i] == b'-'
                        || bytes[i] == b':'
                        || bytes[i] == b'.')
                {
                    i += 1;
                }
                emit(&mut tokens, TokenKind::Keyword, name_start, i - name_start);
                tag_name = Some((name_start, i));
            }

            let raw_kind = if !is_close_tag {
                match tag_name.map(|(s, e)| &line[s..e]) {
                    Some(name) if name.eq_ignore_ascii_case("script") => 1,
                    Some(name) if name.eq_ignore_ascii_case("style") => 2,
                    _ => 0,
                }
            } else {
                0
            };
            tag = Some((0, false, raw_kind));
            continue;
        }

        if b == b'&' {
            let start = i;
            i += 1;
            while i < len && bytes[i] != b';' && bytes[i] != b' ' && bytes[i] != b'<' {
                i += 1;
            }
            if i < len && bytes[i] == b';' {
                i += 1;
            }
            emit(&mut tokens, TokenKind::MacroCall, start, i - start);
            continue;
        }

        {
            let start = i;
            while i < len && bytes[i] != b'<' && bytes[i] != b'&' {
                i += 1;
            }
            if i > start {
                emit(&mut tokens, TokenKind::Identifier, start, i - start);
            }
        }
    }

    let end = if in_cdata {
        LineState::XmlCdata
    } else if let Some((quote, value, raw)) = tag {
        LineState::XmlTag { quote, value, raw }
    } else if in_block_comment {
        LineState::BlockComment(1)
    } else if let Some(is_style) = raw {
        LineState::HtmlRaw { is_style }
    } else {
        LineState::Code
    };
    (tokens, end)
}
