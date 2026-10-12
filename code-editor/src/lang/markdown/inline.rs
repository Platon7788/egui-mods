//! Строчный уровень Markdown: код, акценты, ссылки, автоссылки, HTML-комментарии.
//!
//! Каждый поиск парного разделителя идёт только вперёд и не повторяется для
//! каждого незакрытого разделителя: строка из тысяч `[`, `<`, `*a` разбирается
//! за линейное время.

use crate::lang::common::{char_len_at, find_end, push};
use crate::token::{Token, TokenKind};
use std::collections::{HashMap, VecDeque};

// Поиск только вперёд: незакрытые delimiters не заставляют сканировать
// один и тот же хвост для каждого '[' или '<'.
#[derive(Default)]
struct NextDelimiter {
    searched: usize,
    next: Option<usize>,
}

impl NextDelimiter {
    fn find(&mut self, bytes: &[u8], start: usize, end: usize, needle: &[u8]) -> Option<usize> {
        if self.next.is_some_and(|next| next >= start) {
            return self.next;
        }
        let from = start.max(self.searched);
        self.next = bytes[from..end]
            .windows(needle.len())
            .position(|window| window == needle)
            .map(|offset| from + offset);
        self.searched = self.next.map_or(end, |next| next + 1);
        self.next
    }
}

struct BacktickRuns(HashMap<usize, VecDeque<(usize, usize)>>);

impl BacktickRuns {
    fn new(bytes: &[u8], mut i: usize, end: usize) -> Self {
        let mut runs: HashMap<usize, VecDeque<(usize, usize)>> = HashMap::new();
        while i < end {
            if bytes[i] == b'`' {
                let start = i;
                while i < end && bytes[i] == b'`' {
                    i += 1;
                }
                runs.entry(i - start).or_default().push_back((start, i));
            } else {
                i += 1;
            }
        }
        Self(runs)
    }

    fn close_after(&mut self, open: usize, count: usize) -> Option<usize> {
        let runs = self.0.get_mut(&count)?;
        while runs.front().is_some_and(|&(start, _)| start <= open) {
            runs.pop_front();
        }
        runs.front().map(|&(_, end)| end)
    }
}

/// Разделитель акцента: `*`, `_` или `~`.
#[derive(Clone, Copy)]
struct Emphasis {
    marker: u8,
    /// Сколько символов открывающего и закрывающего разделителя образуют токен.
    width: usize,
}

impl Emphasis {
    fn slot(self) -> usize {
        let marker = match self.marker {
            b'*' => 0,
            b'_' => 1,
            _ => 2,
        };
        marker * 2 + self.width - 1
    }
}

fn is_punctuation(c: char) -> bool {
    c.is_ascii_punctuation() || (!c.is_ascii() && !c.is_alphanumeric() && !c.is_whitespace())
}

/// Может ли серия разделителей `[run, run + len)` открывать/закрывать акцент
/// по правилам left/right-flanking CommonMark. Начало и конец диапазона —
/// пробелы. Внутрисловное `_` акцент не образует.
fn flanking(
    line: &str,
    start: usize,
    end: usize,
    run: usize,
    len: usize,
    marker: u8,
) -> (bool, bool) {
    let before = if run > start {
        line[..run].chars().next_back().unwrap_or(' ')
    } else {
        ' '
    };
    let after = if run + len < end {
        line[run + len..].chars().next().unwrap_or(' ')
    } else {
        ' '
    };
    let left = !after.is_whitespace()
        && (!is_punctuation(after) || before.is_whitespace() || is_punctuation(before));
    let right = !before.is_whitespace()
        && (!is_punctuation(before) || after.is_whitespace() || is_punctuation(after));
    if marker == b'_' {
        (
            left && (!right || is_punctuation(before)),
            right && (!left || is_punctuation(after)),
        )
    } else {
        (left, right)
    }
}

/// Строчные элементы в `line[start..]`; `true`, если строка закончилась
/// незакрытым HTML-комментарием.
pub(super) fn inline(line: &str, start: usize, out: &mut Vec<Token>) -> bool {
    inline_range(line, start, line.len(), out)
}

pub(super) fn inline_range(line: &str, start: usize, end: usize, out: &mut Vec<Token>) -> bool {
    let bytes = line.as_bytes();
    let mut i = start;
    let mut bracket = NextDelimiter::default();
    let mut paren = NextDelimiter::default();
    let mut angle = NextDelimiter::default();
    let mut scheme = NextDelimiter::default();
    let mut mail = NextDelimiter::default();
    let mut space = NextDelimiter::default();
    let mut backticks = None;
    // После неудачного поиска закрывающего акцента позже он тем более не найдётся.
    let mut no_closer = [false; 6];

    while i < end {
        match bytes[i] {
            b'`' => {
                let open = i;
                while i < end && bytes[i] == b'`' {
                    i += 1;
                }
                let n = i - open;
                let close = backticks
                    .get_or_insert_with(|| BacktickRuns::new(bytes, start, end))
                    .close_after(open, n);
                match close {
                    Some(close) => {
                        push(out, TokenKind::String, open, close);
                        i = close;
                    }
                    None => push(out, TokenKind::Punctuation, open, i),
                }
            }

            d @ (b'*' | b'_' | b'~') => {
                let run = i;
                let mut len = 1;
                while run + len < end && bytes[run + len] == d {
                    len += 1;
                }
                let width = if len >= 2 { 2 } else { 1 };
                if d == b'~' && width == 1 {
                    // Одинарная тильда — обычный символ.
                    i += 1;
                    continue;
                }
                let emphasis = Emphasis { marker: d, width };
                let closer = flanking(line, start, end, run, len, d)
                    .0
                    .then(|| {
                        find_emphasis_closer(line, start, end, run + len, emphasis, &mut no_closer)
                    })
                    .flatten();
                match closer {
                    Some(close) => {
                        push(out, TokenKind::String, run, close);
                        i = close;
                    }
                    None => {
                        push(out, TokenKind::Punctuation, run, run + width);
                        i = run + width;
                    }
                }
            }

            b'[' => {
                if let Some((cb, cp)) = link_bounds(bytes, end, i, &mut bracket, &mut paren) {
                    push_link(out, i, cb, cp);
                    i = cp + 1;
                } else {
                    push(out, TokenKind::Punctuation, i, i + 1);
                    i += 1;
                }
            }

            b'!' => {
                if bytes.get(i + 1) == Some(&b'[')
                    && i + 1 < end
                    && let Some((cb, cp)) = link_bounds(bytes, end, i + 1, &mut bracket, &mut paren)
                {
                    push(out, TokenKind::Punctuation, i, i + 1);
                    push_link(out, i + 1, cb, cp);
                    i = cp + 1;
                } else {
                    i += 1;
                }
            }

            b'<' => {
                let open = i;
                if bytes[open..end].starts_with(b"<!--") {
                    match find_end(&bytes[..end], open + 4, b"-->") {
                        Some(close) => {
                            push(out, TokenKind::Comment, open, close);
                            i = close;
                        }
                        None => {
                            push(out, TokenKind::Comment, open, end);
                            return end == bytes.len();
                        }
                    }
                    continue;
                }
                if let Some(j) = angle.find(bytes, i + 1, end, b">") {
                    let is_uri = scheme
                        .find(bytes, open + 1, end, b"://")
                        .is_some_and(|p| p + 3 <= j);
                    let is_mail = mail.find(bytes, open + 1, end, b"@").is_some_and(|p| p < j)
                        && space
                            .find(bytes, open + 1, end, b" ")
                            .is_none_or(|p| p >= j);
                    if is_uri || is_mail {
                        push(out, TokenKind::String, open, j + 1);
                        i = j + 1;
                        continue;
                    }
                }
                push(out, TokenKind::Punctuation, open, open + 1);
                i = open + 1;
            }

            b'\\' => {
                // Экранированный символ — обычный текст.
                i += 1;
                if i < end {
                    i += char_len_at(bytes, i);
                }
            }

            _ => {
                while i < end
                    && !matches!(
                        bytes[i],
                        b'`' | b'*' | b'_' | b'~' | b'[' | b'!' | b'<' | b'\\'
                    )
                {
                    i += 1;
                }
            }
        }
    }
    false
}

/// Закрывающая серия для акцента: позиция после неё, если найдена.
fn find_emphasis_closer(
    line: &str,
    start: usize,
    end: usize,
    from: usize,
    emphasis: Emphasis,
    no_closer: &mut [bool; 6],
) -> Option<usize> {
    let slot = emphasis.slot();
    if no_closer[slot] {
        return None;
    }
    let bytes = line.as_bytes();
    let mut j = from;
    while j < end {
        if bytes[j] == b'\\' {
            j += 2;
            continue;
        }
        if bytes[j] == emphasis.marker {
            let mut len = 1;
            while j + len < end && bytes[j + len] == emphasis.marker {
                len += 1;
            }
            if len >= emphasis.width && flanking(line, start, end, j, len, emphasis.marker).1 {
                return Some(j + emphasis.width);
            }
            j += len;
        } else {
            j += 1;
        }
    }
    no_closer[slot] = true;
    None
}

fn link_bounds(
    bytes: &[u8],
    end: usize,
    open_bracket: usize,
    bracket: &mut NextDelimiter,
    paren: &mut NextDelimiter,
) -> Option<(usize, usize)> {
    let j = bracket.find(bytes, open_bracket + 1, end, b"]")?;
    if j + 1 >= end || bytes[j + 1] != b'(' {
        return None;
    }
    let k = paren.find(bytes, j + 2, end, b")")?;
    Some((j, k))
}

fn push_link(out: &mut Vec<Token>, open_bracket: usize, cb: usize, cp: usize) {
    push(out, TokenKind::Punctuation, open_bracket, open_bracket + 1);
    push(out, TokenKind::Punctuation, cb, cb + 1);
    push(out, TokenKind::Punctuation, cb + 1, cb + 2);
    push(out, TokenKind::String, cb + 2, cp);
    push(out, TokenKind::Punctuation, cp, cp + 1);
}
