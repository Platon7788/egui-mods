//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::scan_ws;
use crate::lang::{LineState, SyntaxDefinition};
use crate::token::{Token, TokenKind};

pub struct HexLang;

impl SyntaxDefinition for HexLang {
    fn name(&self) -> &str {
        "Hex"
    }

    fn tokenize_line(&self, line: &str, _state: LineState) -> (Vec<Token>, LineState) {
        (tokenize(line), LineState::Code)
    }

    fn line_comment_prefix(&self) -> Option<&str> {
        Some("//")
    }
    fn block_comment_delimiters(&self) -> Option<(&str, &str)> {
        None
    }
    fn bracket_pairs(&self) -> &[(char, char)] {
        &[]
    }
    fn auto_indent_after(&self) -> &[char] {
        &[]
    }
    fn auto_dedent_on(&self) -> &[char] {
        &[]
    }
    fn auto_close_pairs(&self) -> &[(&str, &str)] {
        &[]
    }

    fn is_word_char(&self, c: char) -> bool {
        c.is_ascii_hexdigit()
    }
}

#[inline]
fn hex_nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => 0,
    }
}

fn tokenize(line: &str) -> Vec<Token> {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::with_capacity(len / 3 + 4);
    let mut i = 0;

    while i < len {
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            tokens.push(Token {
                kind: TokenKind::Comment,
                start: i,
                len: len - i,
            });
            return tokens;
        }

        if bytes[i] == b' ' || bytes[i] == b'\t' {
            scan_ws(&mut tokens, bytes, &mut i);
            continue;
        }

        if bytes[i].is_ascii_hexdigit() {
            let start = i;
            let mut nibbles = 0u8;
            while i < len && bytes[i].is_ascii_hexdigit() && nibbles < 2 {
                i += 1;
                nibbles += 1;
            }
            let kind = if nibbles == 2 {
                let hi = hex_nibble(bytes[start]);
                let lo = hex_nibble(bytes[start + 1]);
                let val = (hi << 4) | lo;
                match val {
                    0x00 => TokenKind::HexNull,
                    0xFF => TokenKind::HexFF,
                    0x20..=0x7E => TokenKind::HexPrintable,
                    _ => TokenKind::HexDefault,
                }
            } else {
                TokenKind::Attribute
            };
            tokens.push(Token {
                kind,
                start,
                len: i - start,
            });
            continue;
        }

        let ch_len = line[i..].chars().next().map_or(1, |c| c.len_utf8());
        tokens.push(Token {
            kind: TokenKind::Operator,
            start: i,
            len: ch_len,
        });
        i += ch_len;
    }

    tokens
}

#[cfg(test)]
mod tests {
    use crate::lang::tokenize_line;
    use crate::lang::{Language, LineState};
    use crate::token::TokenKind;

    fn tok(line: &str) -> Vec<(TokenKind, String)> {
        let (tokens, _) = tokenize_line(line, &Language::Hex, LineState::Code);
        tokens
            .iter()
            .map(|t| (t.kind, line[t.start..t.start + t.len].to_string()))
            .collect()
    }

    #[test]
    fn byte_values() {
        let toks = tok("00 41 FF");
        assert_eq!(toks[0].0, TokenKind::HexNull);
        assert_eq!(toks[2].0, TokenKind::HexPrintable);
        assert_eq!(toks[4].0, TokenKind::HexFF);
    }

    #[test]
    fn lone_nibble() {
        let toks = tok("A ");
        assert_eq!(toks[0].0, TokenKind::Attribute);
    }

    #[test]
    fn comment() {
        let toks = tok("DE AD // header");
        assert!(toks.last().unwrap().0 == TokenKind::Comment);
    }

    #[test]
    fn invalid_chars() {
        let toks = tok("GG");

        assert!(toks.iter().any(|t| t.0 == TokenKind::Operator));
    }

    #[test]
    fn word_char_excludes_space() {
        use crate::lang::SyntaxDefinition;
        use crate::lang::hex::HexLang;
        assert!(HexLang.is_word_char('0'));
        assert!(HexLang.is_word_char('A'));
        assert!(HexLang.is_word_char('f'));
        assert!(!HexLang.is_word_char(' '));
        assert!(!HexLang.is_word_char('\t'));
        assert!(!HexLang.is_word_char('G'));
    }
}
