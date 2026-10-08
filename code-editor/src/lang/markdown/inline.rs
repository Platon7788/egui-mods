//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::*;

pub(super) fn inline(line: &str, start: usize, tokens: &mut Vec<Token>) {
    inline_range(line, start, line.len(), tokens);
}

pub(super) fn inline_range(line: &str, start: usize, end: usize, tokens: &mut Vec<Token>) {
    let bytes = line.as_bytes();
    let mut i = start;

    while i < end {
        match bytes[i] {
            b'`' => {
                let open = i;
                let mut n = 0usize;
                while i < end && bytes[i] == b'`' {
                    i += 1;
                    n += 1;
                }

                let mut j = i;
                let mut close = None;
                while j < end {
                    if bytes[j] == b'`' {
                        let mut m = 0usize;
                        while j < end && bytes[j] == b'`' {
                            j += 1;
                            m += 1;
                        }
                        if m == n {
                            close = Some(j);
                            break;
                        }
                    } else {
                        j += 1;
                    }
                }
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
                if let Some((cb, cp)) = link_bounds(bytes, end, i) {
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
                    && let Some((cb, cp)) = link_bounds(bytes, end, i + 1)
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
                let mut j = i + 1;
                while j < end && bytes[j] != b'>' {
                    j += 1;
                }
                if j < end {
                    let inner = &line[open + 1..j];
                    if inner.contains("://") || (inner.contains('@') && !inner.contains(' ')) {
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

fn link_bounds(bytes: &[u8], end: usize, open_bracket: usize) -> Option<(usize, usize)> {
    let mut j = open_bracket + 1;
    while j < end && bytes[j] != b']' {
        j += 1;
    }
    if j >= end {
        return None;
    }
    if j + 1 >= end || bytes[j + 1] != b'(' {
        return None;
    }
    let mut k = j + 2;
    while k < end && bytes[k] != b')' {
        k += 1;
    }
    if k >= end {
        return None;
    }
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
