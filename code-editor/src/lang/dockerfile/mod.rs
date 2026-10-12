//! Dockerfile: инструкции, флаги, переменные, оболочечные операторы.
//!
//! Логическая инструкция может занимать несколько строк через `\`: ключевое
//! слово ищется только в её первой строке, а открытая кавычка и heredoc
//! (`<<EOF`) переносятся состоянием. Escape-символ `` ` `` из директивы
//! `# escape=` не поддерживается.

use super::State;
use super::common::{
    Escape, NumberStyle, char_len_at, fold_ascii, is_ident_start, push, scan_ident, scan_number,
    scan_quoted, skip_blanks,
};
use super::state::Tag;
use crate::token::{Token, TokenKind};

#[cfg(test)]
mod tests;

/// Лексер Dockerfile.
pub struct DockerfileLang;

builtin_syntax!(DockerfileLang, "Dockerfile", indent = [], tokenize);

fn is_instruction(word: &str) -> bool {
    let mut buf = [0; 12];
    fold_ascii(word, true, &mut buf).is_some_and(|word| {
        matches!(
            word,
            "FROM"
                | "RUN"
                | "CMD"
                | "LABEL"
                | "MAINTAINER"
                | "EXPOSE"
                | "ENV"
                | "ADD"
                | "COPY"
                | "ENTRYPOINT"
                | "VOLUME"
                | "USER"
                | "WORKDIR"
                | "ARG"
                | "ONBUILD"
                | "STOPSIGNAL"
                | "HEALTHCHECK"
                | "SHELL"
        )
    })
}

fn is_word(word: &str, expected: &str) -> bool {
    word.eq_ignore_ascii_case(expected)
}

fn escape_of(quote: u8) -> Escape {
    if quote == b'"' {
        Escape::Backslash
    } else {
        Escape::None
    }
}

fn is_parser_directive(comment: &str) -> bool {
    let body = comment.trim_start_matches('#').trim_start();
    ["syntax=", "escape=", "check="].iter().any(|name| {
        body.get(..name.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(name))
    })
}

/// Строка heredoc: тело — строка целиком, терминатор — точный tag.
fn heredoc_line(line: &str, tag: Tag, strip_tabs: bool, state: State) -> (Vec<Token>, State) {
    let body = if strip_tabs {
        line.trim_start_matches('\t')
    } else {
        line
    };
    let mut out = Vec::new();
    if body.as_bytes() == tag.as_bytes() {
        push(&mut out, TokenKind::Attribute, 0, line.len());
        return (out, State::Code);
    }
    push(&mut out, TokenKind::String, 0, line.len());
    (out, state)
}

/// Heredoc-метка после `<<`: `(strip_tabs, конец метки, tag)`.
fn scan_heredoc(bytes: &[u8], at: usize) -> Option<(bool, usize, Option<Tag>)> {
    let mut i = at + 2;
    let strip = bytes.get(i) == Some(&b'-');
    i += usize::from(strip);
    let quote = bytes.get(i).copied().filter(|b| matches!(b, b'"' | b'\''));
    i += usize::from(quote.is_some());
    if !bytes.get(i).copied().is_some_and(is_ident_start) {
        return None;
    }
    let tag_start = i;
    let tag_end = scan_ident(bytes, i);
    i = tag_end;
    if let Some(q) = quote {
        if bytes.get(i) != Some(&q) {
            return None;
        }
        i += 1;
    }
    Some((strip, i, Tag::new(&bytes[tag_start..tag_end])))
}

fn tokenize(line: &str, state: State) -> (Vec<Token>, State) {
    if let State::DockerHeredoc { tag, strip_tabs } = state {
        return heredoc_line(line, tag, strip_tabs, state);
    }
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(8);
    let (mut open, mut from, continuing, mut expecting) = match state {
        State::DockerCont { quote, from } => (
            if matches!(quote, b'"' | b'\'') {
                quote
            } else {
                0
            },
            from,
            true,
            false,
        ),
        _ => (0, false, false, true),
    };
    let mut i = 0;
    let start = skip_blanks(bytes, 0);
    if continuing && start == len {
        // Пустая строка внутри продолжения не прерывает инструкцию.
        return (out, state);
    }
    if open != 0 {
        let (end, closed) = scan_quoted(bytes, 0, open, escape_of(open));
        push(&mut out, TokenKind::String, 0, end);
        i = end;
        if closed {
            open = 0;
        }
    } else {
        if bytes.get(start) == Some(&b'#') {
            let kind = if is_parser_directive(&line[start..]) {
                TokenKind::Attribute
            } else {
                TokenKind::Comment
            };
            push(&mut out, kind, start, len);
            return (out, state);
        }
    }

    let mut trimmed = len;
    while trimmed > 0 && matches!(bytes[trimmed - 1], b' ' | b'\t') {
        trimmed -= 1;
    }
    let continues = trimmed > 0 && bytes[trimmed - 1] == b'\\';
    let mut healthcheck = false;
    let mut heredoc = None;

    while i < len {
        let b = bytes[i];
        if matches!(b, b' ' | b'\t') {
            i += 1;
            continue;
        }
        let word_start = i == 0 || matches!(bytes[i - 1], b' ' | b'\t');
        let first = std::mem::take(&mut expecting);
        match b {
            b'"' | b'\'' => {
                let (end, closed) = scan_quoted(bytes, i + 1, b, escape_of(b));
                push(&mut out, TokenKind::String, i, end);
                i = end;
                open = if closed { 0 } else { b };
            }
            b'$' => {
                let start = i;
                i += 1;
                if bytes.get(i) == Some(&b'{') {
                    i = bytes[i..]
                        .iter()
                        .position(|&c| c == b'}')
                        .map_or(len, |p| i + p + 1);
                } else {
                    i = scan_ident(bytes, i);
                }
                push(&mut out, TokenKind::MacroCall, start, i);
            }
            b'-' if word_start && bytes.get(i + 1) == Some(&b'-') => {
                let start = i;
                i += 2;
                while i < len && !matches!(bytes[i], b' ' | b'\t' | b'=') {
                    i += 1;
                }
                push(&mut out, TokenKind::Attribute, start, i);
            }
            b'\\' if continues && i == trimmed - 1 => {
                push(&mut out, TokenKind::Operator, i, i + 1);
                i += 1;
            }
            b'<' if bytes.get(i + 1) == Some(&b'<') => {
                if let Some((strip, end, tag)) = scan_heredoc(bytes, i) {
                    let operator_end = i + 2 + usize::from(strip);
                    push(&mut out, TokenKind::Operator, i, operator_end);
                    push(&mut out, TokenKind::Attribute, operator_end, end);
                    if heredoc.is_none() {
                        heredoc = tag.map(|tag| (tag, strip));
                    }
                    i = end;
                } else {
                    push(&mut out, TokenKind::Operator, i, i + 2);
                    i += 2;
                }
            }
            b'&' | b'|' | b'>' | b'<' | b';' | b'=' => {
                let double = matches!(b, b'&' | b'|' | b'>') && bytes.get(i + 1) == Some(&b);
                let n = 1 + usize::from(double);
                push(&mut out, TokenKind::Operator, i, i + n);
                i += n;
            }
            b'0'..=b'9' => {
                let end = scan_number(bytes, i, NumberStyle::DECIMAL);
                push(&mut out, TokenKind::Number, i, end);
                i = end.max(i + 1);
            }
            _ if is_ident_start(b) => {
                let start = i;
                i = scan_ident(bytes, i);
                let word = &line[start..i];
                let mut kind = None;
                if first {
                    if is_instruction(word) {
                        kind = Some(TokenKind::Keyword);
                        expecting = is_word(word, "ONBUILD");
                        healthcheck = is_word(word, "HEALTHCHECK");
                        from = is_word(word, "FROM");
                    }
                } else if healthcheck && word_start {
                    healthcheck = false;
                    if is_word(word, "CMD") || is_word(word, "NONE") {
                        kind = Some(TokenKind::Keyword);
                    }
                } else if from && is_word(word, "AS") {
                    kind = Some(TokenKind::Keyword);
                }
                if let Some(kind) = kind {
                    push(&mut out, kind, start, i);
                }
            }
            _ => i += char_len_at(bytes, i),
        }
    }

    let next = if let Some((tag, strip_tabs)) = heredoc {
        State::DockerHeredoc { tag, strip_tabs }
    } else if continues {
        State::DockerCont { quote: open, from }
    } else {
        State::Code
    };
    (out, next)
}
