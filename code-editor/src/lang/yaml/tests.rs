use crate::lang::testutil::{lex, lex_doc, lex_from, of_kind};
use crate::lang::{Language, State};
use crate::token::TokenKind::{
    self, Attribute, Comment, Keyword, MacroCall, Number, Operator, Punctuation, String, TypeName,
};

fn yaml(line: &str) -> Vec<(TokenKind, &str)> {
    lex(&Language::Yaml, line)
}

fn kinds(line: &str, kind: TokenKind) -> Vec<&str> {
    of_kind(&yaml(line), kind)
}

#[test]
fn hash_in_scalar_is_not_a_comment() {
    assert!(kinds("url: http://x#frag", Comment).is_empty());
    assert_eq!(kinds("a: b # real", Comment), ["# real"]);
}

#[test]
fn indicators_and_markers() {
    assert_eq!(kinds("body: |", Operator), [":", "|"]);
    assert_eq!(kinds("---", Keyword), ["---"]);
    assert_eq!(kinds("--- !tag", Keyword), ["---"]);
    assert_eq!(kinds("--- !tag", TypeName), ["!tag"]);
    assert_eq!(kinds("...", Keyword), ["..."]);
    assert_eq!(kinds("%YAML 1.2", Attribute), ["%YAML 1.2"]);
}

#[test]
fn key_value_and_nesting() {
    let toks = yaml("name: hello");
    assert_eq!(of_kind(&toks, Attribute), ["name"]);
    assert_eq!(of_kind(&toks, Operator), [":"]);
    assert_eq!(kinds("  port: 8080", Attribute), ["port"]);
    assert_eq!(kinds("  port: 8080", Number), ["8080"]);
}

#[test]
fn sequence_items() {
    assert!(kinds("- plain_value", Attribute).is_empty());
    assert_eq!(kinds("  - item", Punctuation), ["-"]);
}

#[test]
fn comment_line() {
    assert_eq!(yaml("# this is a comment")[0].0, Comment);
}

#[test]
fn keywords_anchor_tag() {
    assert_eq!(kinds("enabled: true", Keyword), ["true"]);
    assert_eq!(kinds("x: ~", Keyword), ["~"]);
    assert_eq!(kinds("base: &default", MacroCall), ["&default"]);
    assert_eq!(
        kinds("timestamp: !!timestamp 2024-01-01", TypeName),
        ["!!timestamp"]
    );
}

#[test]
fn anchors_and_aliases_keep_dashes_and_dots() {
    // Раньше имя обрывалось на `-`: `&anchor-name` -> `&anchor`.
    assert_eq!(kinds("a: &anchor-name v", MacroCall), ["&anchor-name"]);
    assert_eq!(kinds("b: *anchor-name", MacroCall), ["*anchor-name"]);
    assert_eq!(kinds("c: &a.b-c1", MacroCall), ["&a.b-c1"]);
    assert_eq!(kinds("l: [*x-1, *y]", MacroCall), ["*x-1", "*y"]);
    assert_eq!(kinds("m: <<: *base-cfg", MacroCall), ["*base-cfg"]);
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
        assert_eq!(kinds(line, Number), [want], "{line}");
    }
}

#[test]
fn bare_string_not_number() {
    assert!(kinds("time: 2:30", Number).is_empty());
}

#[test]
fn special_floats_are_numbers() {
    assert_eq!(kinds("x: .inf", Number), [".inf"]);
    assert_eq!(kinds("y: -.inf", Number), ["-.inf"]);
    assert_eq!(kinds("z: .nan", Number), [".nan"]);
    assert!(kinds("w: .information", Number).is_empty());
}

#[test]
fn quoted_keys_values_and_doubled_quote() {
    assert_eq!(kinds(r#""quoted key": 1"#, Attribute), [r#""quoted key""#]);
    assert_eq!(kinds("'k': 1", Attribute), ["'k'"]);
    assert_eq!(kinds(r#"k: "not a key""#, String), [r#""not a key""#]);
    assert!(kinds(r#"k: "not a key""#, Attribute).len() == 1);
    assert_eq!(kinds("v: 'it''s'", String), ["'it''s'"]);
    assert_eq!(kinds(r#"v: "a\"b""#, String), [r#""a\"b""#]);
}

#[test]
fn block_scalar_carry_state() {
    let (_, st) = lex_from(&Language::Yaml, "body: |", State::Code);
    assert_eq!(st, State::YamlBlockPending { minimum: 1 });
    let (toks, st2) = lex_from(&Language::Yaml, "  hello world", st);
    assert_eq!(of_kind(&toks, String), ["hello world"]);
    assert_eq!(st2, State::YamlBlock { indent: 2 });
    let (_, st3) = lex_from(&Language::Yaml, "", st2);
    assert_eq!(st3, State::YamlBlock { indent: 2 });
    let (toks4, st4) = lex_from(&Language::Yaml, "next: 1", st3);
    assert_eq!(st4, State::Code);
    assert_eq!(of_kind(&toks4, Attribute), ["next"]);
}

#[test]
fn block_scalar_indent_tracks_key() {
    let (_, st) = lex_from(&Language::Yaml, "  data: >-", State::Code);
    assert_eq!(st, State::YamlBlockPending { minimum: 3 });
    let (_, sibling) = lex_from(&Language::Yaml, "  other: x", st);
    assert_eq!(sibling, State::Code);
    let (toks, deep) = lex_from(&Language::Yaml, "      line", st);
    assert_eq!(of_kind(&toks, String), ["line"]);
    assert_eq!(deep, State::YamlBlock { indent: 6 });
}

#[test]
fn double_quoted_scalar_continues_across_lines() {
    // Раньше многострочный «...» терял цвет со второй строки.
    let lines = lex_doc(
        &Language::Yaml,
        "msg: \"first\n  second \\\n  third\"\nnext: 1",
    );
    assert_eq!(
        lines[0],
        [(Attribute, "msg"), (Operator, ":"), (String, "\"first")]
    );
    assert_eq!(lines[1], [(String, "second \\")]);
    assert_eq!(lines[2], [(String, "third\"")]);
    assert_eq!(of_kind(&lines[3], Attribute), ["next"]);
}

#[test]
fn single_quoted_scalar_continues_with_doubled_quotes() {
    let lines = lex_doc(&Language::Yaml, "k: 'a ''b\n\n  c' # done\nz: 1");
    assert_eq!(of_kind(&lines[0], String), ["'a ''b"]);
    assert!(lines[1].is_empty());
    assert_eq!(lines[2], [(String, "c'"), (Comment, "# done")]);
    assert_eq!(of_kind(&lines[3], Attribute), ["z"]);
}

#[test]
fn quoted_continuation_hides_comment_and_key_syntax() {
    let lines = lex_doc(&Language::Yaml, "k: \"open\n# not a comment: nor key\"");
    assert_eq!(lines[1], [(String, "# not a comment: nor key\"")]);
}

#[test]
fn flow_collection_with_multiline_quoted_item() {
    let lines = lex_doc(&Language::Yaml, "l: [a, \"b\n  c\", d]");
    assert_eq!(
        lines[1],
        [(String, "c\""), (Punctuation, ","), (Punctuation, "]")][..]
    );
}

#[test]
fn block_scalar_header_after_a_quoted_continuation_is_not_misread() {
    let lines = lex_doc(&Language::Yaml, "k: \"a\nb\"\nm: |\n  text");
    assert_eq!(of_kind(&lines[3], String), ["text"]);
}
