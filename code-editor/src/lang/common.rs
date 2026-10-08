//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use crate::token::{Token, TokenKind};

#[inline]
pub(crate) fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

#[inline]
pub(crate) fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

#[derive(Clone, Copy)]
pub(in crate::lang) struct NumberOpts {
    pub(in crate::lang) underscore: bool,

    pub(in crate::lang) radix: bool,

    pub(in crate::lang) float: bool,
}

impl NumberOpts {
    pub(in crate::lang) const JSON: Self = Self {
        underscore: false,
        radix: false,
        float: true,
    };

    pub(in crate::lang) const RUST_LIKE: Self = Self {
        underscore: true,
        radix: true,
        float: true,
    };
}

pub(in crate::lang) fn consume_number(i: &mut usize, bytes: &[u8], opts: NumberOpts) -> bool {
    let len = bytes.len();
    let start = *i;

    if opts.radix && *i + 1 < len && bytes[*i] == b'0' {
        let radix = match bytes[*i + 1] {
            b'x' | b'X' => Some(b'x'),
            b'b' | b'B' => Some(b'b'),
            b'o' | b'O' => Some(b'o'),
            _ => None,
        };
        if let Some(k) = radix {
            *i += 2;
            while *i < len {
                let c = bytes[*i];
                let valid = match k {
                    b'x' => c.is_ascii_hexdigit(),
                    b'b' => c == b'0' || c == b'1',
                    b'o' => (b'0'..=b'7').contains(&c),
                    _ => false,
                };
                if !(valid || (opts.underscore && c == b'_')) {
                    break;
                }
                *i += 1;
            }
            return *i > start;
        }
    }

    while *i < len && (bytes[*i].is_ascii_digit() || (opts.underscore && bytes[*i] == b'_')) {
        *i += 1;
    }

    if opts.float {
        if *i + 1 < len && bytes[*i] == b'.' && bytes[*i + 1].is_ascii_digit() {
            *i += 1;
            while *i < len && (bytes[*i].is_ascii_digit() || (opts.underscore && bytes[*i] == b'_'))
            {
                *i += 1;
            }
        }

        if *i < len && (bytes[*i] == b'e' || bytes[*i] == b'E') {
            *i += 1;
            if *i < len && (bytes[*i] == b'+' || bytes[*i] == b'-') {
                *i += 1;
            }
            while *i < len && (bytes[*i].is_ascii_digit() || (opts.underscore && bytes[*i] == b'_'))
            {
                *i += 1;
            }
        }
    }

    *i > start
}

pub(in crate::lang) fn consume_char_literal(line: &str, i: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let len = bytes.len();

    if i + 1 >= len || bytes[i] != b'\'' {
        return None;
    }

    let mut p = i + 1;

    if bytes[p] == b'\\' {
        p += 1;
        if p >= len {
            return None;
        }
        match bytes[p] {
            b'x' => {
                p += 1;
                let mut count = 0;
                while count < 2 && p < len && bytes[p].is_ascii_hexdigit() {
                    p += 1;
                    count += 1;
                }
            }
            b'u' => {
                p += 1;
                if p < len && bytes[p] == b'{' {
                    p += 1;
                    let mut digits = 0;
                    while digits < 6 && p < len && bytes[p].is_ascii_hexdigit() {
                        p += 1;
                        digits += 1;
                    }
                    if p < len && bytes[p] == b'}' {
                        p += 1;
                    }
                }
            }
            _ => {
                p += 1;
            }
        }
    } else {
        let c = line[p..].chars().next()?;
        p += c.len_utf8();
    }

    if p < len && bytes[p] == b'\'' {
        Some(p + 1)
    } else {
        None
    }
}

pub(in crate::lang) fn scan_block_comment(i: &mut usize, bytes: &[u8], mut depth: usize) -> usize {
    let len = bytes.len();
    while *i < len {
        if *i + 1 < len && bytes[*i] == b'/' && bytes[*i + 1] == b'*' {
            depth = depth.saturating_add(1);
            *i += 2;
        } else if *i + 1 < len && bytes[*i] == b'*' && bytes[*i + 1] == b'/' {
            depth = depth.saturating_sub(1);
            *i += 2;
            if depth == 0 {
                break;
            }
        } else {
            *i += 1;
        }
    }
    depth
}

pub(in crate::lang) fn scan_ws(tokens: &mut Vec<Token>, bytes: &[u8], i: &mut usize) {
    let len = bytes.len();
    if *i < len && (bytes[*i] == b' ' || bytes[*i] == b'\t') {
        let start = *i;
        while *i < len && (bytes[*i] == b' ' || bytes[*i] == b'\t') {
            *i += 1;
        }
        tokens.push(Token {
            kind: TokenKind::Whitespace,
            start,
            len: *i - start,
        });
    }
}

pub(in crate::lang) fn scan_dq_string_body(bytes: &[u8], start: usize) -> (usize, bool) {
    let len = bytes.len();
    let mut i = start;
    while i < len {
        if bytes[i] == b'\\' && i + 1 < len {
            i += 2;
        } else if bytes[i] == b'"' {
            return (i + 1, true);
        } else {
            i += 1;
        }
    }
    (len, false)
}

pub(in crate::lang) fn scan_raw_string_body(
    bytes: &[u8],
    start: usize,
    hashes: usize,
) -> (usize, bool) {
    let len = bytes.len();
    let mut i = start;
    while i < len {
        if bytes[i] == b'"' {
            let mut end_hashes = 0;
            let mut j = i + 1;
            while j < len && bytes[j] == b'#' && end_hashes < hashes {
                end_hashes += 1;
                j += 1;
            }
            if end_hashes == hashes {
                return (j, true);
            }
        }
        i += 1;
    }
    (len, false)
}

pub(in crate::lang) fn signed_special_float_len(
    bytes: &[u8],
    i: usize,
    nan: &[u8],
) -> Option<usize> {
    if !matches!(bytes.get(i), Some(&b'+') | Some(&b'-')) || i + 4 > bytes.len() {
        return None;
    }
    let seg = &bytes[i + 1..i + 4];
    ((seg == b"inf" || seg == nan) && (i + 4 == bytes.len() || !is_ident_continue(bytes[i + 4])))
        .then_some(4)
}

pub(in crate::lang) fn scan_until(bytes: &[u8], i: &mut usize, needle: &[u8]) -> bool {
    let len = bytes.len();
    let n = needle.len();
    while *i < len {
        if *i + n <= len && &bytes[*i..*i + n] == needle {
            *i += n;
            return true;
        }
        *i += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ident_predicates() {
        assert!(is_ident_start(b'a'));
        assert!(is_ident_start(b'_'));
        assert!(!is_ident_start(b'1'));
        assert!(is_ident_continue(b'9'));
        assert!(!is_ident_continue(b'-'));
    }

    #[test]
    fn number_radix_and_float() {
        let mut i = 0;
        let b = b"0xDEAD_BEEF";
        assert!(consume_number(&mut i, b, NumberOpts::RUST_LIKE));
        assert_eq!(i, b.len());

        let mut i = 0;
        let b = b"3.14e-5";
        assert!(consume_number(&mut i, b, NumberOpts::RUST_LIKE));
        assert_eq!(i, b.len());

        let mut i = 0;
        let b = b"1_000";
        consume_number(&mut i, b, NumberOpts::JSON);
        assert_eq!(i, 1);
    }

    #[test]
    fn number_does_not_eat_range_dots() {
        let mut i = 0;
        let b = b"1..2";
        consume_number(&mut i, b, NumberOpts::RUST_LIKE);
        assert_eq!(i, 1, "range `1..2` should stop after `1`");
    }

    #[test]
    fn char_literal_variants() {
        assert_eq!(consume_char_literal("'a'", 0), Some(3));
        assert_eq!(consume_char_literal(r"'\n'", 0), Some(4));
        assert_eq!(consume_char_literal(r"'\x41'", 0), Some(6));

        assert_eq!(consume_char_literal("'a", 0), None);

        assert_eq!(consume_char_literal("'abc", 0), None);
    }

    #[test]
    fn block_comment_single_line_nesting() {
        let b = b"/* a /* b */ c */";
        let mut i = 2;
        let depth = scan_block_comment(&mut i, b, 1);
        assert_eq!(depth, 0, "nested comment should close on the same line");
        assert_eq!(i, b.len());
    }

    #[test]
    fn block_comment_carries_over() {
        let b = b"/* a /* b";
        let mut i = 2;
        let depth = scan_block_comment(&mut i, b, 1);
        assert_eq!(depth, 2);
        assert_eq!(i, b.len());
    }

    #[test]
    fn block_comment_resume_closes() {
        let b = b" still */ after";
        let mut i = 0;
        let depth = scan_block_comment(&mut i, b, 1);
        assert_eq!(depth, 0);
        assert_eq!(&b[i..], b" after");
    }
}
