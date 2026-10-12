use crate::lang::testutil::{lex, lex_doc, lex_from, of_kind};
use crate::lang::{Language, State};
use crate::token::TokenKind::{
    self, Attribute, CharLit, Comment, Keyword, Number, Operator, String, TypeName,
};

fn ron(line: &str) -> Vec<(TokenKind, &str)> {
    lex(&Language::Ron, line)
}

fn kinds(line: &str, kind: TokenKind) -> Vec<&str> {
    of_kind(&ron(line), kind)
}

#[test]
fn keywords_and_fields() {
    let toks = ron("enabled: true");
    assert_eq!(of_kind(&toks, Keyword), ["true"]);
    assert_eq!(of_kind(&toks, Attribute), ["enabled"]);
}

#[test]
fn struct_with_field_keys() {
    let toks = ron("GameConfig(width: 1920, title: \"Hi\")");
    assert_eq!(of_kind(&toks, TypeName), ["GameConfig"]);
    assert_eq!(of_kind(&toks, Attribute), ["width", "title"]);
    assert_eq!(of_kind(&toks, Number), ["1920"]);
    assert_eq!(of_kind(&toks, String), ["\"Hi\""]);
}

#[test]
fn enum_variants_are_type_names() {
    assert_eq!(kinds("value: Some(42)", TypeName), ["Some"]);
    assert_eq!(kinds("value: None", TypeName), ["None"]);
}

#[test]
fn capitalized_key_is_attribute_not_type_name() {
    let toks = ron("Key: 5");
    assert_eq!(toks[0], (Attribute, "Key"));
}

#[test]
fn map_with_string_keys_and_values() {
    assert_eq!(ron("\"key\": 42")[0], (Attribute, "\"key\""));
    assert_eq!(kinds("title: \"Hello\"", String), ["\"Hello\""]);
}

#[test]
fn line_comment() {
    let toks = ron("x: 5 // comment");
    assert_eq!(toks.last(), Some(&(Comment, "// comment")));
}

#[test]
fn block_comments_nest_and_carry() {
    let (toks, state) = lex_from(&Language::Ron, "/* start", State::Code);
    assert_eq!(state, State::BlockComment(1));
    assert_eq!(toks[0].0, Comment);
    let (toks, state) = lex_from(&Language::Ron, "middle */ rest", State::BlockComment(1));
    assert_eq!(state, State::Code);
    assert_eq!(toks[0], (Comment, "middle */"));
    assert_eq!(
        lex_from(&Language::Ron, "/* a /* b */ c */", State::Code).1,
        State::Code
    );
    assert_eq!(
        lex_from(&Language::Ron, "/* a /* b */", State::Code).1,
        State::BlockComment(1)
    );
}

#[test]
fn signed_numbers_and_radix() {
    assert_eq!(kinds("a: +1.5", Number), ["+1.5"]);
    assert!(kinds("a: +1.5", Operator).iter().all(|op| *op != "+"));
    for (input, want) in [
        ("a: -0xFF", "-0xFF"),
        ("a: +0xDEAD_BEEF", "+0xDEAD_BEEF"),
        ("a: -0b1010", "-0b1010"),
        ("a: -0o755", "-0o755"),
        ("a: +42", "+42"),
        ("a: .5", ".5"),
    ] {
        assert_eq!(kinds(input, Number), [want], "{input}");
    }
}

#[test]
fn special_floats_are_numbers() {
    for (line, want) in [
        ("x: inf", "inf"),
        ("x: -inf", "-inf"),
        ("x: +inf", "+inf"),
        ("x: NaN", "NaN"),
    ] {
        assert_eq!(kinds(line, Number), [want], "{line}");
    }
}

#[test]
fn raw_string_and_char_literals() {
    assert_eq!(
        kinds(r###"path: r#"C:\Users"#"###, String),
        [r###"r#"C:\Users"#"###]
    );
    for (input, want) in [
        ("c: 'x'", "'x'"),
        ("c: 'é'", "'é'"),
        ("c: '😀'", "'😀'"),
        (r"c: '\n'", r"'\n'"),
        (r"c: '\u{1F600}'", r"'\u{1F600}'"),
    ] {
        assert_eq!(kinds(input, CharLit), [want], "{input}");
    }
}

#[test]
fn extension_attribute() {
    let line = "#![enable(implicit_some)]";
    assert_eq!(ron(line), [(Attribute, line)]);
}

#[test]
fn multiline_string_opens_carries_and_closes() {
    let lines = lex_doc(&Language::Ron, "name: \"hello\nstill going\n\nworld\"");
    assert_eq!(lines[0].last(), Some(&(String, "\"hello")));
    assert_eq!(lines[1], [(String, "still going")]);
    assert!(lines[2].is_empty());
    assert_eq!(lines[3], [(String, "world\"")]);
    let (_, state) = lex_from(&Language::Ron, "x: \"open", State::Code);
    assert_eq!(state, State::Quoted { quote: b'"' });
}

#[test]
fn multiline_raw_string_carries_hashes() {
    let (_, s1) = lex_from(&Language::Ron, "p: r#\"C:\\start", State::Code);
    assert_eq!(s1, State::RawString { hashes: 1 });
    let (_, s2) = lex_from(&Language::Ron, "has a \" quote", s1);
    assert_eq!(s2, s1);
    let (toks, s3) = lex_from(&Language::Ron, "end\"#", s2);
    assert_eq!(s3, State::Code);
    assert_eq!(toks[0].0, String);
}

#[test]
fn deep_nesting_and_hashes_are_exact() {
    let (_, state) = lex_from(&Language::Ron, &"/*".repeat(70_000), State::Code);
    assert_eq!(state, State::BlockComment(70_000));
    let open = format!("r{}\"", "#".repeat(300));
    assert_eq!(
        lex_from(&Language::Ron, &open, State::Code).1,
        State::RawString { hashes: 300 }
    );
}

#[test]
fn ranges_and_punctuation() {
    assert_eq!(kinds("0..=5", Operator), ["..="]);
    assert_eq!(kinds("a.b", TokenKind::Punctuation), ["."]);
}
