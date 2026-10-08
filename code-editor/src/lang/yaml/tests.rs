//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use crate::lang::tokenize_line;
use crate::lang::{Language, LineState};
use crate::token::TokenKind;

fn tok(line: &str) -> Vec<(TokenKind, String)> {
    let (tokens, _) = tokenize_line(line, &Language::Yaml, LineState::Code);
    tokens
        .iter()
        .map(|t| (t.kind, line[t.start..t.start + t.len].to_string()))
        .collect()
}

fn has(line: &str, kind: TokenKind, s: &str) -> bool {
    tok(line).iter().any(|(k, v)| *k == kind && v == s)
}

#[test]
fn hash_in_scalar_is_not_a_comment() {
    assert!(!has("url: http://x#frag", TokenKind::Comment, "#frag"));
    assert!(
        !tok("url: http://x#frag")
            .iter()
            .any(|(k, _)| *k == TokenKind::Comment)
    );
}

#[test]
fn indicators_and_markers() {
    assert!(has("body: |", TokenKind::Operator, "|"));
    assert!(has("---", TokenKind::Keyword, "---"));
    assert!(has("--- !tag", TokenKind::Keyword, "---"));
    assert!(tok("--- !tag").iter().any(|(_, s)| s.contains("tag")));
}

#[test]
fn key_value_and_nesting() {
    assert!(has("name: hello", TokenKind::Attribute, "name"));
    assert!(has("name: hello", TokenKind::Operator, ":"));
    assert!(has("name: hello", TokenKind::Identifier, "hello"));
    assert!(has("  port: 8080", TokenKind::Attribute, "port"));
    assert!(has("  port: 8080", TokenKind::Number, "8080"));
}

#[test]
fn bare_scalar_value_is_identifier() {
    assert!(has("- plain_value", TokenKind::Identifier, "plain_value"));
    assert!(
        !tok("- plain_value")
            .iter()
            .any(|t| t.0 == TokenKind::Attribute)
    );
    assert!(has("  - item", TokenKind::Punctuation, "-"));
}

#[test]
fn comment_line() {
    assert_eq!(tok("# this is a comment")[0].0, TokenKind::Comment);
}

#[test]
fn keywords_anchor_tag() {
    assert!(has("enabled: true", TokenKind::Keyword, "true"));
    assert!(has("base: &default", TokenKind::MacroCall, "&default"));
    assert!(has(
        "timestamp: !!timestamp 2024-01-01",
        TokenKind::TypeName,
        "!!timestamp"
    ));
}

#[test]
fn unterminated_quoted_no_panic() {
    assert!(
        tok(r#"key: "unclosed"#)
            .iter()
            .any(|t| t.0 == TokenKind::String)
    );
}

#[test]
fn radix_and_underscore_separators() {
    for (line, want) in [
        ("a: 0xDEAD_BEEF", "0xDEAD_BEEF"),
        ("a: 0o755", "0o755"),
        ("a: 0b1010", "0b1010"),
        ("a: 1_000_000", "1_000_000"),
        ("a: 3.14", "3.14"),
    ] {
        assert!(has(line, TokenKind::Number, want), "input {line:?}");
    }
}

#[test]
fn bare_string_not_number() {
    assert!(!tok("time: 2:30").iter().any(|t| t.0 == TokenKind::Number));
}

#[test]
fn single_quote_doubled_escape() {
    let strs: Vec<_> = tok("v: 'it''s'")
        .into_iter()
        .filter(|t| t.0 == TokenKind::String)
        .collect();
    assert_eq!(strs.len(), 1, "got {strs:?}");
    assert_eq!(strs[0].1, "'it''s'");
}

#[test]
fn block_scalar_carry_state() {
    let (_, st) = tokenize_line("body: |", &Language::Yaml, LineState::Code);
    assert_eq!(st, LineState::YamlBlockPending { minimum: 1 });

    let (toks, st2) = tokenize_line("  hello world", &Language::Yaml, st);
    assert!(toks.iter().any(|t| t.kind == TokenKind::String));
    assert_eq!(st2, LineState::YamlBlock { indent: 2 });

    let (_, st3) = tokenize_line("", &Language::Yaml, st2);
    assert_eq!(st3, LineState::YamlBlock { indent: 2 });

    let (toks4, st4) = tokenize_line("next: 1", &Language::Yaml, st3);
    assert_eq!(st4, LineState::Code);
    assert!(toks4.iter().any(|t| t.kind == TokenKind::Attribute));
}

#[test]
fn block_scalar_indent_tracks_key() {
    let (_, st) = tokenize_line("  data: >-", &Language::Yaml, LineState::Code);
    assert_eq!(st, LineState::YamlBlockPending { minimum: 3 });

    let (_, sibling) = tokenize_line("  other: x", &Language::Yaml, st);
    assert_eq!(sibling, LineState::Code);

    let (toks, deep) = tokenize_line("      line", &Language::Yaml, st);
    assert!(toks.iter().any(|t| t.kind == TokenKind::String));
    assert_eq!(deep, LineState::YamlBlock { indent: 6 });
}

#[test]
fn quoted_key_is_attribute() {
    assert!(has(
        r#""quoted key": 1"#,
        TokenKind::Attribute,
        r#""quoted key""#
    ));
    assert!(!has(
        r#""quoted key": 1"#,
        TokenKind::String,
        r#""quoted key""#
    ));
    assert!(has("'k': 1", TokenKind::Attribute, "'k'"));
    assert!(!has("'k': 1", TokenKind::String, "'k'"));
}

#[test]
fn quoted_value_stays_string() {
    assert!(has(
        r#"k: "not a key""#,
        TokenKind::String,
        r#""not a key""#
    ));
    assert!(!has(
        r#"k: "not a key""#,
        TokenKind::Attribute,
        r#""not a key""#
    ));
}

#[test]
fn special_floats_are_numbers() {
    assert!(has("x: .inf", TokenKind::Number, ".inf"));
    assert!(has("y: -.inf", TokenKind::Number, "-.inf"));
    assert!(has("z: .nan", TokenKind::Number, ".nan"));
    assert!(
        !tok("w: .information")
            .iter()
            .any(|t| t.0 == TokenKind::Number)
    );
}
