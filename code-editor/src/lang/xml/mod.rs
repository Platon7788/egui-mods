//! XML и HTML: теги и атрибуты, комментарии, CDATA, processing instructions,
//! DOCTYPE, сущности и «сырые» тела `<script>` / `<style>`. Незавершённая на
//! строке конструкция переносится состоянием.

use super::State;
use super::common::{char_len_at, find_end, is_ident_continue, is_ident_start, push};
use super::state::RawElement;
use crate::token::{Token, TokenKind};

#[cfg(test)]
mod tests;

/// Лексер XML/HTML.
pub struct XmlLang;

builtin_syntax!(XmlLang, "XML", indent = ['>'], tokenize);

/// Что сейчас разбирается.
enum Mode {
    Content,
    Comment,
    Cdata,
    Pi,
    Doctype(usize),
    Tag(TagState),
    Raw { style: bool },
}

#[derive(Clone, Copy)]
struct TagState {
    quote: u8,
    value: bool,
    raw: RawElement,
}

/// Добавляет строковый фрагмент, сливая его с соседним предыдущим.
fn push_string(out: &mut Vec<Token>, start: usize, end: usize) {
    if end <= start {
        return;
    }
    if let Some(last) = out.last_mut()
        && last.kind == TokenKind::String
        && last.start + last.len == start
    {
        last.len += end - start;
    } else {
        push(out, TokenKind::String, start, end);
    }
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

/// Тело открытого тега начиная с `*i`. `true` — тег закончился (`>` или `/>`).
fn scan_tag_body(
    line: &str,
    i: &mut usize,
    out: &mut Vec<Token>,
    tag: &mut TagState,
) -> Option<bool> {
    let bytes = line.as_bytes();
    let len = bytes.len();
    while *i < len {
        if tag.quote != 0 {
            let mut segment = *i;
            while *i < len && bytes[*i] != tag.quote {
                if bytes[*i] == b'&' {
                    push_string(out, segment, *i);
                    let entity = *i;
                    *i += 1;
                    while *i < len
                        && !matches!(bytes[*i], b';' | b'&' | b'<')
                        && bytes[*i] != tag.quote
                    {
                        *i += 1;
                    }
                    if bytes.get(*i) == Some(&b';') {
                        *i += 1;
                    }
                    push(out, TokenKind::MacroCall, entity, *i);
                    segment = *i;
                } else {
                    *i += 1;
                }
            }
            if *i < len {
                *i += 1;
                tag.quote = 0;
                tag.value = false;
            }
            push_string(out, segment, *i);
            continue;
        }
        let b = bytes[*i];
        if is_space(b) {
            *i += 1;
        } else if bytes[*i..].starts_with(b"/>") {
            push(out, TokenKind::Punctuation, *i, *i + 2);
            *i += 2;
            return Some(true);
        } else if b == b'>' {
            push(out, TokenKind::Punctuation, *i, *i + 1);
            *i += 1;
            return Some(false);
        } else if b == b'=' {
            push(out, TokenKind::Operator, *i, *i + 1);
            *i += 1;
            tag.value = true;
        } else if matches!(b, b'"' | b'\'') {
            // Открывающая кавычка окрашивается вместе с первой частью строки.
            push_string(out, *i, *i + 1);
            tag.quote = b;
            *i += 1;
        } else if tag.value {
            let start = *i;
            while *i < len
                && !is_space(bytes[*i])
                && bytes[*i] != b'>'
                && !bytes[*i..].starts_with(b"/>")
            {
                *i += 1;
            }
            push_string(out, start, *i);
            tag.value = false;
        } else if is_ident_start(b) || b == b':' {
            let start = *i;
            while *i < len && (is_ident_continue(bytes[*i]) || matches!(bytes[*i], b'-' | b':')) {
                *i += 1;
            }
            push(out, TokenKind::TypeName, start, *i);
        } else {
            *i += char_len_at(bytes, *i);
        }
    }
    None
}

/// Позиция `<` закрывающего тега `</script` / `</style` (без учёта регистра).
fn find_raw_close(bytes: &[u8], from: usize, style: bool) -> Option<usize> {
    let needle: &[u8] = if style { b"</style" } else { b"</script" };
    let n = needle.len();
    let mut i = from;
    while i + n <= bytes.len() {
        if bytes[i] == b'<'
            && bytes[i..i + n].eq_ignore_ascii_case(needle)
            && bytes
                .get(i + n)
                .is_none_or(|&c| is_space(c) || matches!(c, b'/' | b'>'))
        {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Баланс `<`/`>` для `<!DOCTYPE ...>`: позиция после закрытия либо `len`.
fn scan_doctype(bytes: &[u8], mut i: usize, mut depth: usize) -> (usize, usize) {
    while i < bytes.len() {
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
    (i, depth)
}

fn initial_mode(state: State) -> Mode {
    match state {
        State::BlockComment(_) => Mode::Comment,
        State::XmlCdata => Mode::Cdata,
        State::XmlPi => Mode::Pi,
        State::XmlDoctype { depth } => Mode::Doctype(depth),
        State::XmlTag { quote, value, raw } => Mode::Tag(TagState {
            // Публичное состояние не должно превращать байт UTF-8 в delimiter.
            quote: if matches!(quote, b'"' | b'\'') {
                quote
            } else {
                0
            },
            value,
            raw,
        }),
        State::XmlRaw { style } => Mode::Raw { style },
        _ => Mode::Content,
    }
}

/// Продолжение конструкции, ограниченной `needle`, начиная с `*i`.
fn scan_until(
    bytes: &[u8],
    i: &mut usize,
    needle: &[u8],
    kind: TokenKind,
    out: &mut Vec<Token>,
) -> bool {
    let start = *i;
    let found = find_end(bytes, *i, needle);
    *i = found.unwrap_or(bytes.len());
    if kind == TokenKind::String {
        push_string(out, start, *i);
    } else {
        push(out, kind, start, *i);
    }
    found.is_some()
}

fn tokenize(line: &str, state: State) -> (Vec<Token>, State) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(16);
    let mut i = 0;
    let mut mode = initial_mode(state);

    while i < len {
        match &mut mode {
            Mode::Tag(tag) => {
                if let Some(self_closed) = scan_tag_body(line, &mut i, &mut out, tag) {
                    mode = match (tag.raw, self_closed) {
                        (RawElement::Script, false) => Mode::Raw { style: false },
                        (RawElement::Style, false) => Mode::Raw { style: true },
                        _ => Mode::Content,
                    };
                }
            }
            Mode::Cdata => {
                if scan_until(bytes, &mut i, b"]]>", TokenKind::String, &mut out) {
                    mode = Mode::Content;
                }
            }
            Mode::Pi => {
                if scan_until(bytes, &mut i, b"?>", TokenKind::Attribute, &mut out) {
                    mode = Mode::Content;
                }
            }
            Mode::Comment => {
                if scan_until(bytes, &mut i, b"-->", TokenKind::Comment, &mut out) {
                    mode = Mode::Content;
                }
            }
            Mode::Doctype(depth) => {
                let start = i;
                (i, *depth) = scan_doctype(bytes, i, *depth);
                push(&mut out, TokenKind::Attribute, start, i);
                if *depth == 0 {
                    mode = Mode::Content;
                }
            }
            Mode::Raw { style } => match find_raw_close(bytes, i, *style) {
                Some(close) => {
                    push_string(&mut out, i, close);
                    i = close;
                    mode = Mode::Content;
                }
                None => {
                    push_string(&mut out, i, len);
                    i = len;
                }
            },
            Mode::Content => {
                mode = scan_content(line, &mut i, &mut out);
            }
        }
    }

    let next = match mode {
        Mode::Content => State::Code,
        Mode::Comment => State::BlockComment(1),
        Mode::Cdata => State::XmlCdata,
        Mode::Pi => State::XmlPi,
        Mode::Doctype(depth) => State::XmlDoctype { depth },
        Mode::Tag(tag) => State::XmlTag {
            quote: tag.quote,
            value: tag.value,
            raw: tag.raw,
        },
        Mode::Raw { style } => State::XmlRaw { style },
    };
    (out, next)
}

/// Один шаг в обычном содержимом; возвращает режим после него.
fn scan_content(line: &str, i: &mut usize, out: &mut Vec<Token>) -> Mode {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let rest = &bytes[*i..];
    if rest.starts_with(b"<!--") {
        let start = *i;
        *i += 4;
        let found = find_end(bytes, *i, b"-->");
        *i = found.unwrap_or(len);
        push(out, TokenKind::Comment, start, *i);
        return if found.is_some() {
            Mode::Content
        } else {
            Mode::Comment
        };
    }
    if rest.starts_with(b"<![CDATA[") {
        let start = *i;
        *i += 9;
        let found = find_end(bytes, *i, b"]]>");
        *i = found.unwrap_or(len);
        push_string(out, start, *i);
        return if found.is_some() {
            Mode::Content
        } else {
            Mode::Cdata
        };
    }
    if rest.starts_with(b"<?") {
        let start = *i;
        *i += 2;
        let found = find_end(bytes, *i, b"?>");
        *i = found.unwrap_or(len);
        push(out, TokenKind::Attribute, start, *i);
        return if found.is_some() {
            Mode::Content
        } else {
            Mode::Pi
        };
    }
    if rest.starts_with(b"<!") {
        let start = *i;
        let (end, depth) = scan_doctype(bytes, *i, 0);
        *i = end;
        push(out, TokenKind::Attribute, start, end);
        return if depth == 0 {
            Mode::Content
        } else {
            Mode::Doctype(depth)
        };
    }
    if rest.starts_with(b"<") {
        let start = *i;
        *i += 1;
        let closing = bytes.get(*i) == Some(&b'/');
        *i += usize::from(closing);
        push(out, TokenKind::Punctuation, start, *i);
        let mut raw = RawElement::None;
        if bytes
            .get(*i)
            .is_some_and(|&b| is_ident_start(b) || b == b':')
        {
            let name_start = *i;
            while *i < len
                && (is_ident_continue(bytes[*i]) || matches!(bytes[*i], b'-' | b':' | b'.'))
            {
                *i += 1;
            }
            push(out, TokenKind::Keyword, name_start, *i);
            let name = &line[name_start..*i];
            if !closing {
                if name.eq_ignore_ascii_case("script") {
                    raw = RawElement::Script;
                } else if name.eq_ignore_ascii_case("style") {
                    raw = RawElement::Style;
                }
            }
        }
        return Mode::Tag(TagState {
            quote: 0,
            value: false,
            raw,
        });
    }
    if rest.starts_with(b"&") {
        let start = *i;
        *i += 1;
        while *i < len && !matches!(bytes[*i], b';' | b' ' | b'<') {
            *i += 1;
        }
        if bytes.get(*i) == Some(&b';') {
            *i += 1;
        }
        push(out, TokenKind::MacroCall, start, *i);
        return Mode::Content;
    }
    // Обычный текст: без токенов.
    while *i < len && bytes[*i] != b'<' && bytes[*i] != b'&' {
        *i += 1;
    }
    Mode::Content
}
