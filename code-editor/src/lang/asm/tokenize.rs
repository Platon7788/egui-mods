//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::tables::{is_directive, is_mnemonic, is_register};
use super::*;

fn is_asm_ident_continue(b: u8) -> bool {
    is_ident_continue(b) || b == b'.'
}

pub(in crate::lang) fn tokenize(line: &str) -> Vec<Token> {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::with_capacity(16);
    let mut i = 0;

    while i < len {
        let b = bytes[i];

        if b == b' ' || b == b'\t' {
            scan_ws(&mut tokens, bytes, &mut i);
            continue;
        }

        if b == b';' || b == b'#' || (b == b'/' && i + 1 < len && bytes[i + 1] == b'/') {
            tokens.push(Token {
                kind: TokenKind::Comment,
                start: i,
                len: len - i,
            });
            return tokens;
        }

        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            scan_until(bytes, &mut i, b"*/");
            tokens.push(Token {
                kind: TokenKind::Comment,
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
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                } else if bytes[i] == quote {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            tokens.push(Token {
                kind: TokenKind::String,
                start,
                len: i - start,
            });
            continue;
        }

        if b == b'%' && i + 1 < len && is_ident_start(bytes[i + 1]) {
            let start = i;
            i += 1;
            while i < len && is_ident_continue(bytes[i]) {
                i += 1;
            }
            let word = &line[start..i];
            let kind = if is_directive(word) {
                TokenKind::Attribute
            } else {
                TokenKind::TypeName
            };
            tokens.push(Token {
                kind,
                start,
                len: i - start,
            });
            continue;
        }

        if b == b'$' {
            let start = i;
            i += 1;
            if i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'-' || bytes[i] == b'+') {
                if bytes[i] == b'-' || bytes[i] == b'+' {
                    i += 1;
                }
                consume_number(&mut i, bytes);
                tokens.push(Token {
                    kind: TokenKind::Number,
                    start,
                    len: i - start,
                });
            } else if i < len && is_ident_start(bytes[i]) {
                while i < len && is_ident_continue(bytes[i]) {
                    i += 1;
                }
                tokens.push(Token {
                    kind: TokenKind::Identifier,
                    start,
                    len: i - start,
                });
            } else {
                tokens.push(Token {
                    kind: TokenKind::Operator,
                    start,
                    len: 1,
                });
            }
            continue;
        }

        if b.is_ascii_digit() || (b == b'-' && i + 1 < len && bytes[i + 1].is_ascii_digit()) {
            let start = i;
            if b == b'-' {
                i += 1;
            }
            consume_number(&mut i, bytes);

            if i < len
                && matches!(
                    bytes[i],
                    b'h' | b'H' | b'b' | b'B' | b'o' | b'O' | b'd' | b'D'
                )
            {
                if i + 1 >= len || !is_ident_continue(bytes[i + 1]) {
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

        if b == b'.' && i + 1 < len && (is_ident_start(bytes[i + 1]) || bytes[i + 1] == b'.') {
            let start = i;
            i += 1;
            while i < len && is_asm_ident_continue(bytes[i]) {
                i += 1;
            }

            if i < len && bytes[i] == b':' {
                i += 1;
                tokens.push(Token {
                    kind: TokenKind::MacroCall,
                    start,
                    len: i - start,
                });
                continue;
            }
            tokens.push(Token {
                kind: TokenKind::Attribute,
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

            if i < len && bytes[i] == b':' {
                i += 1;
                tokens.push(Token {
                    kind: TokenKind::MacroCall,
                    start,
                    len: i - start,
                });
                continue;
            }

            let word = &line[start..i];

            let word_lower: String;
            let word_lc = if word.bytes().any(|c| c.is_ascii_uppercase()) {
                word_lower = word.to_ascii_lowercase();
                word_lower.as_str()
            } else {
                word
            };

            let kind = if is_register(word_lc) {
                TokenKind::TypeName
            } else if is_mnemonic(word_lc) {
                TokenKind::Keyword
            } else if is_directive(word) || is_directive(word_lc) {
                TokenKind::Attribute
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

        if matches!(
            b,
            b'+' | b'-' | b'*' | b'/' | b'=' | b'!' | b'<' | b'>' | b'&' | b'|' | b'^' | b'~'
        ) {
            tokens.push(Token {
                kind: TokenKind::Operator,
                start: i,
                len: 1,
            });
            i += 1;
            continue;
        }

        if matches!(
            b,
            b'(' | b')' | b'[' | b']' | b'{' | b'}' | b':' | b',' | b'.' | b'@'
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

    tokens
}

fn consume_number(i: &mut usize, bytes: &[u8]) {
    let len = bytes.len();
    if *i >= len {
        return;
    }

    if bytes[*i] == b'0' && *i + 1 < len {
        match bytes[*i + 1] {
            b'x' | b'X' => {
                *i += 2;
                while *i < len && (bytes[*i].is_ascii_hexdigit() || bytes[*i] == b'_') {
                    *i += 1;
                }
                return;
            }

            b'b' | b'B' if *i + 2 < len && (bytes[*i + 2] == b'0' || bytes[*i + 2] == b'1') => {
                *i += 2;
                while *i < len && (bytes[*i] == b'0' || bytes[*i] == b'1' || bytes[*i] == b'_') {
                    *i += 1;
                }
                return;
            }
            b'o' | b'O' => {
                *i += 2;
                while *i < len && ((bytes[*i] >= b'0' && bytes[*i] <= b'7') || bytes[*i] == b'_') {
                    *i += 1;
                }
                return;
            }
            _ => {}
        }
    }

    while *i < len && (bytes[*i].is_ascii_hexdigit() || bytes[*i] == b'_') {
        *i += 1;
    }

    if *i < len && bytes[*i] == b'.' && *i + 1 < len && bytes[*i + 1].is_ascii_digit() {
        *i += 1;
        while *i < len && (bytes[*i].is_ascii_digit() || bytes[*i] == b'_') {
            *i += 1;
        }
    }
}
