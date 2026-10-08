//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::{
    NumberOpts, consume_char_literal, consume_number, is_ident_continue, is_ident_start,
    scan_block_comment, scan_dq_string_body, scan_raw_string_body, scan_ws,
    signed_special_float_len,
};
use crate::lang::{LineState, SyntaxDefinition};
use crate::token::{Token, TokenKind};

mod tokenize;

pub(super) use tokenize::tokenize;

const KEYWORDS: &[&str] = &["true", "false"];

fn push(tokens: &mut Vec<Token>, kind: TokenKind, start: usize, len: usize) {
    tokens.push(Token { kind, start, len });
}

pub struct RonLang;

impl SyntaxDefinition for RonLang {
    fn name(&self) -> &str {
        "RON"
    }

    fn tokenize_line(&self, line: &str, state: LineState) -> (Vec<Token>, LineState) {
        tokenize(line, state)
    }

    fn line_comment_prefix(&self) -> Option<&str> {
        Some("//")
    }
    fn block_comment_delimiters(&self) -> Option<(&str, &str)> {
        Some(("/*", "*/"))
    }

    fn bracket_pairs(&self) -> &[(char, char)] {
        &[('(', ')'), ('{', '}'), ('[', ']')]
    }

    fn auto_indent_after(&self) -> &[char] {
        &['(', '{', '[']
    }
    fn auto_dedent_on(&self) -> &[char] {
        &[')', '}', ']']
    }

    fn auto_close_pairs(&self) -> &[(&str, &str)] {
        &[("(", ")"), ("{", "}"), ("[", "]"), ("\"", "\""), ("'", "'")]
    }
}

#[cfg(test)]
mod carry_tests {
    use crate::lang::tokenize_line;
    use crate::lang::{Language, LineState};
    use crate::token::TokenKind;

    #[test]
    fn multiline_string_opens_carries_and_closes() {
        let (t1, s1) = tokenize_line("name: \"hello", &Language::Ron, LineState::Code);
        assert!(matches!(
            s1,
            LineState::Str {
                quote: b'"',
                raw: false,
                triple: false,
                ..
            }
        ));
        assert!(t1.iter().any(|t| t.kind == TokenKind::String));

        let (t2, s2) = tokenize_line("still going", &Language::Ron, s1);
        assert_eq!(s2, s1);
        assert_eq!(t2[0].kind, TokenKind::String);

        let (t3, s3) = tokenize_line("world\"", &Language::Ron, s2);
        assert_eq!(s3, LineState::Code);
        assert_eq!(t3[0].kind, TokenKind::String);
    }

    #[test]
    fn multiline_raw_string_carries_hashes() {
        let (_t1, s1) = tokenize_line("p: r#\"C:\\start", &Language::Ron, LineState::Code);
        assert!(matches!(
            s1,
            LineState::Str {
                raw: true,
                hashes: 1,
                triple: false,
                ..
            }
        ));

        let (_t2, s2) = tokenize_line("has a \" quote", &Language::Ron, s1);
        assert_eq!(s2, s1);

        let (t3, s3) = tokenize_line("end\"#", &Language::Ron, s2);
        assert_eq!(s3, LineState::Code);
        assert_eq!(t3[0].kind, TokenKind::String);
    }

    #[test]
    fn empty_line_inside_string_keeps_state() {
        let (_t1, s1) = tokenize_line("x: \"open", &Language::Ron, LineState::Code);
        let (t2, s2) = tokenize_line("", &Language::Ron, s1);
        assert_eq!(s2, s1);
        assert!(t2.is_empty());
    }

    #[test]
    fn special_floats_are_numbers() {
        for (line, want) in [
            ("x: inf", "inf"),
            ("x: -inf", "-inf"),
            ("x: +inf", "+inf"),
            ("x: NaN", "NaN"),
        ] {
            let (toks, _) = tokenize_line(line, &Language::Ron, LineState::Code);
            let nums: Vec<_> = toks
                .iter()
                .filter(|t| t.kind == TokenKind::Number)
                .map(|t| &line[t.start..t.start + t.len])
                .collect();
            assert_eq!(nums, vec![want], "input {line:?}");
        }
    }

    #[test]
    fn capitalized_key_is_attribute_not_typename() {
        let (toks, _) = tokenize_line("Key: 5", &Language::Ron, LineState::Code);
        assert_eq!(toks[0].kind, TokenKind::Attribute);
        assert_eq!(toks[0].len, "Key".len());

        let (toks2, _) = tokenize_line("v: Some", &Language::Ron, LineState::Code);
        assert!(toks2.iter().any(|t| t.kind == TokenKind::TypeName));
    }
}
