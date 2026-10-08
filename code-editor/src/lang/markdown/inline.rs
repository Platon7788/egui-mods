//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::*;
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

pub(super) fn inline(line: &str, start: usize, tokens: &mut Vec<Token>) {
    inline_range(line, start, line.len(), tokens);
}

pub(super) fn inline_range(line: &str, start: usize, end: usize, tokens: &mut Vec<Token>) {
    let bytes = line.as_bytes();
    let mut i = start;
    let mut bracket = NextDelimiter::default();
    let mut paren = NextDelimiter::default();
    let mut angle = NextDelimiter::default();
    let mut scheme = NextDelimiter::default();
    let mut mail = NextDelimiter::default();
    let mut space = NextDelimiter::default();
    let mut backticks = None;

    while i < end {
        match bytes[i] {
            b'`' => {
                let open = i;
                let mut n = 0usize;
                while i < end && bytes[i] == b'`' {
                    i += 1;
                    n += 1;
                }

                let close = backticks
                    .get_or_insert_with(|| BacktickRuns::new(bytes, start, end))
                    .close_after(open, n);
                match close {
                    Some(end) => {
                        tokens.push(tok(TokenKind::String, open, end));
                        i = end;
                    }
                    None => {
                        tokens.push(tok(TokenKind::Punctuation, open, i));
                    }
                }
            }

            d @ (b'*' | b'_') => {
                if i + 1 < end && bytes[i + 1] == d {
                    let open = i;
                    let mut j = i + 2;
                    let mut found = None;
                    while j + 1 < end {
                        if bytes[j] == d && bytes[j + 1] == d {
                            found = Some(j);
                            break;
                        }
                        j += 1;
                    }
                    match found {
                        Some(cl) => {
                            tokens.push(tok(TokenKind::String, open, cl + 2));
                            i = cl + 2;
                        }
                        None => {
                            tokens.push(tok(TokenKind::Punctuation, open, open + 2));
                            i = open + 2;
                        }
                    }
                } else {
                    let open = i;
                    let mut j = i + 1;
                    let mut found = None;
                    while j < end {
                        if bytes[j] == d {
                            found = Some(j);
                            break;
                        }
                        j += 1;
                    }
                    match found {
                        Some(cl) => {
                            tokens.push(tok(TokenKind::String, open, cl + 1));
                            i = cl + 1;
                        }
                        None => {
                            tokens.push(tok(TokenKind::Punctuation, open, open + 1));
                            i = open + 1;
                        }
                    }
                }
            }

            b'~' => {
                if i + 1 < end && bytes[i + 1] == b'~' {
                    let open = i;
                    let mut j = i + 2;
                    let mut found = None;
                    while j + 1 < end {
                        if bytes[j] == b'~' && bytes[j + 1] == b'~' {
                            found = Some(j);
                            break;
                        }
                        j += 1;
                    }
                    match found {
                        Some(cl) => {
                            tokens.push(tok(TokenKind::String, open, cl + 2));
                            i = cl + 2;
                        }
                        None => {
                            tokens.push(tok(TokenKind::Punctuation, open, open + 2));
                            i = open + 2;
                        }
                    }
                } else {
                    tokens.push(tok(TokenKind::Identifier, i, i + 1));
                    i += 1;
                }
            }

            b'[' => {
                if let Some((cb, cp)) = link_bounds(bytes, end, i, &mut bracket, &mut paren) {
                    push_link(tokens, i, cb, cp);
                    i = cp + 1;
                } else {
                    tokens.push(tok(TokenKind::Punctuation, i, i + 1));
                    i += 1;
                }
            }

            b'!' => {
                if i + 1 < end
                    && bytes[i + 1] == b'['
                    && let Some((cb, cp)) = link_bounds(bytes, end, i + 1, &mut bracket, &mut paren)
                {
                    tokens.push(tok(TokenKind::Punctuation, i, i + 1));
                    push_link(tokens, i + 1, cb, cp);
                    i = cp + 1;
                } else {
                    tokens.push(tok(TokenKind::Identifier, i, i + 1));
                    i += 1;
                }
            }

            b'<' => {
                let open = i;
                if let Some(j) = angle.find(bytes, i + 1, end, b">") {
                    let is_uri = scheme
                        .find(bytes, open + 1, end, b"://")
                        .is_some_and(|p| p + 3 <= j);
                    let is_mail = mail.find(bytes, open + 1, end, b"@").is_some_and(|p| p < j)
                        && space
                            .find(bytes, open + 1, end, b" ")
                            .is_none_or(|p| p >= j);
                    if is_uri || is_mail {
                        tokens.push(tok(TokenKind::String, open, j + 1));
                        i = j + 1;
                        continue;
                    }
                }

                tokens.push(tok(TokenKind::Punctuation, open, open + 1));
                i = open + 1;
            }

            b'\\' => {
                if i + 1 < end {
                    let nb = bytes[i + 1];
                    let adv = if nb < 0x80 {
                        2
                    } else {
                        1 + line[i + 1..end].chars().next().map_or(1, |c| c.len_utf8())
                    };
                    tokens.push(tok(TokenKind::Identifier, i, i + adv));
                    i += adv;
                } else {
                    tokens.push(tok(TokenKind::Identifier, i, i + 1));
                    i += 1;
                }
            }

            _ => {
                let run_start = i;
                while i < end
                    && !matches!(
                        bytes[i],
                        b'`' | b'*' | b'_' | b'~' | b'[' | b'!' | b'<' | b'\\'
                    )
                {
                    i += 1;
                }
                tokens.push(tok(TokenKind::Identifier, run_start, i));
            }
        }
    }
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

fn push_link(tokens: &mut Vec<Token>, open_bracket: usize, cb: usize, cp: usize) {
    tokens.push(tok(TokenKind::Punctuation, open_bracket, open_bracket + 1));
    if cb > open_bracket + 1 {
        tokens.push(tok(TokenKind::Identifier, open_bracket + 1, cb));
    }
    tokens.push(tok(TokenKind::Punctuation, cb, cb + 1));
    tokens.push(tok(TokenKind::Punctuation, cb + 1, cb + 2));
    if cp > cb + 2 {
        tokens.push(tok(TokenKind::String, cb + 2, cp));
    }
    tokens.push(tok(TokenKind::Punctuation, cp, cp + 1));
}
