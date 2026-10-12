//! Unified diff.
//!
//! Заголовки файлов (`--- `/`+++ `) допустимы только вне hunk: внутри hunk
//! такие строки — удалённая `-- x` и добавленная `++ x`. Границы hunk берутся
//! из счётчиков `@@ -a,b +c,d @@`; чужая строка завершает hunk досрочно.

use super::State;
use super::common::push;
use crate::token::{Token, TokenKind};

#[cfg(test)]
mod tests;

/// Лексер unified diff.
pub struct DiffLang;

builtin_syntax!(DiffLang, "Diff", indent = [], tokenize);

const METADATA: &[&str] = &[
    "diff ",
    "index ",
    "similarity",
    "dissimilarity",
    "rename",
    "copy ",
    "new file",
    "deleted file",
    "old mode",
    "new mode",
    "Binary files",
];

/// `N` либо `N,M` в начале `s`: число строк диапазона и остаток.
fn range(s: &str) -> Option<(usize, &str)> {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    s.get(..digits)?.parse::<usize>().ok()?;
    let rest = &s[digits..];
    let Some(tail) = rest.strip_prefix(',') else {
        return Some((1, rest));
    };
    let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
    Some((tail.get(..digits)?.parse().ok()?, &tail[digits..]))
}

/// Число строк старой и новой стороны из `@@ -a,b +c,d @@`.
fn parse_hunk_header(line: &str) -> Option<(usize, usize)> {
    let (old, rest) = range(line.strip_prefix("@@ -")?)?;
    let (new, rest) = range(rest.strip_prefix(" +")?)?;
    rest.starts_with(" @@").then_some((old, new))
}

fn hunk_state(old: usize, new: usize) -> State {
    if old == 0 && new == 0 {
        State::Code
    } else {
        State::DiffHunk { old, new }
    }
}

/// Строка внутри hunk: вид токена и новые счётчики; `None` — строка чужая.
fn hunk_line(first: Option<u8>, old: usize, new: usize) -> Option<(Option<TokenKind>, State)> {
    Some(match first {
        None | Some(b' ') if old > 0 && new > 0 => (None, hunk_state(old - 1, new - 1)),
        Some(b'-') if old > 0 => (Some(TokenKind::Operator), hunk_state(old - 1, new)),
        Some(b'+') if new > 0 => (Some(TokenKind::String), hunk_state(old, new - 1)),
        Some(b'\\') => (Some(TokenKind::Comment), State::DiffHunk { old, new }),
        _ => return None,
    })
}

fn tokenize(line: &str, state: State) -> (Vec<Token>, State) {
    let mut out = Vec::new();
    let first = line.as_bytes().first().copied();
    let (kind, next) = match state {
        State::DiffHunk { old, new } => match hunk_line(first, old, new) {
            Some(result) => result,
            None => outside(line, first),
        },
        _ => outside(line, first),
    };
    if let Some(kind) = kind {
        push(&mut out, kind, 0, line.len());
    }
    (out, next)
}

/// Строка вне hunk: заголовки, метаданные, начало hunk.
fn outside(line: &str, first: Option<u8>) -> (Option<TokenKind>, State) {
    if line.starts_with("@@") {
        let next = parse_hunk_header(line).map_or(State::Code, |(old, new)| hunk_state(old, new));
        return (Some(TokenKind::Attribute), next);
    }
    if line.starts_with("+++ ") || line.starts_with("--- ") {
        return (Some(TokenKind::Attribute), State::Code);
    }
    if METADATA.iter().any(|prefix| line.starts_with(prefix)) {
        return (Some(TokenKind::Keyword), State::Code);
    }
    let kind = match first {
        Some(b'+') => Some(TokenKind::String),
        Some(b'-') => Some(TokenKind::Operator),
        _ => None,
    };
    (kind, State::Code)
}
