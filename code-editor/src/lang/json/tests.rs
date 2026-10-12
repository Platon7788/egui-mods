use crate::lang::testutil::lex_from;
use crate::lang::testutil::{lex, lex_doc, of_kind};
use crate::lang::{Language, State};
use crate::token::TokenKind::{
    self, Attribute, Comment, Identifier, Keyword, Number, Punctuation, String,
};

fn json(line: &str) -> Vec<(TokenKind, &str)> {
    lex(&Language::Json, line)
}

fn numbers(line: &str) -> Vec<&str> {
    of_kind(&json(line), Number)
}

#[test]
fn key_value() {
    let toks = json(r#"  "name": "hello""#);
    assert_eq!(of_kind(&toks, Attribute), [r#""name""#]);
    assert_eq!(of_kind(&toks, String), [r#""hello""#]);
}

#[test]
fn keywords_numbers_and_structure() {
    assert_eq!(
        of_kind(&json("true, false, null"), Keyword),
        ["true", "false", "null"]
    );
    assert_eq!(numbers("42, -3.14, 1e10"), ["42", "-3.14", "1e10"]);
    let toks = json(r#"{"a": [1, 2]}"#);
    assert_eq!(of_kind(&toks, Attribute), [r#""a""#]);
    assert_eq!(of_kind(&toks, Punctuation), ["{", "[", ",", "]", "}"]);
}

#[test]
fn jsonc_comments() {
    assert_eq!(
        json("// this is a comment"),
        [(Comment, "// this is a comment")]
    );
    let toks = json("/* inline */ 42");
    assert_eq!(toks, [(Comment, "/* inline */"), (Number, "42")]);
}

#[test]
fn block_comment_carries_across_lines() {
    let (_, state) = lex_from(&Language::Json, "/* start", State::Code);
    assert_eq!(state, State::BlockComment(1));
    let lines = lex_doc(&Language::Json, "/* start\n\nmiddle\nend */ 1\n2");
    assert_eq!(lines[1], []);
    assert_eq!(lines[2], [(Comment, "middle")]);
    assert_eq!(lines[3], [(Comment, "end */"), (Number, "1")]);
    assert_eq!(lines[4], [(Number, "2")]);
}

#[test]
fn comment_markers_inside_strings_are_text() {
    assert_eq!(json(r#""a // b /* c""#), [(String, r#""a // b /* c""#)]);
}

#[test]
fn underscores_are_not_digit_separators() {
    assert_eq!(numbers("1_000"), ["1"]);
}

#[test]
fn decimal_with_exponent() {
    assert_eq!(numbers("-3.14e+2"), ["-3.14e+2"]);
}

#[test]
fn json5_single_quoted_strings_and_keys() {
    let toks = json(r#"{ 'a': 'b' }"#);
    assert_eq!(of_kind(&toks, Attribute), ["'a'"]);
    assert_eq!(of_kind(&toks, String), ["'b'"]);
}

#[test]
fn json5_unquoted_key() {
    let toks = json("{ key: 1 }");
    assert_eq!(of_kind(&toks, Attribute), ["key"]);
    assert_eq!(of_kind(&toks, Number), ["1"]);
}

#[test]
fn json5_infinity_and_nan() {
    for lit in ["Infinity", "-Infinity", "+Infinity", "NaN", "-NaN"] {
        assert_eq!(numbers(lit), [lit], "{lit}");
    }
    let toks = json("NaNoTech");
    assert!(of_kind(&toks, Number).is_empty());
}

#[test]
fn json5_number_forms() {
    for (line, lit) in [("0x1F", "0x1F"), ("+5", "+5"), (".5", ".5"), ("5.", "5.")] {
        assert_eq!(numbers(line), [lit], "{line}");
    }
}

#[test]
fn json5_has_only_hex_radix_prefixes() {
    // JSON5 допускает только 0x; `0b101` и `0o17` — не числа с префиксом.
    assert_eq!(numbers("0b101"), ["0"]);
    assert_eq!(numbers("0o17"), ["0"]);
    assert_eq!(numbers("0XfF"), ["0XfF"]);
}

#[test]
fn unquoted_non_key_identifiers_are_plain() {
    assert!(of_kind(&json("[foo]"), Identifier).is_empty());
}
