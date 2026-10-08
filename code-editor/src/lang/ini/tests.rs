//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use crate::lang::tokenize_line;
use crate::lang::{Language, LineState};
use crate::token::TokenKind;
use TokenKind::*;

fn tok(line: &str) -> Vec<(TokenKind, std::string::String)> {
    let (tokens, _) = tokenize_line(line, &Language::Ini, LineState::Code);
    tokens
        .iter()
        .map(|t| (t.kind, line[t.start..t.start + t.len].to_string()))
        .collect()
}

fn lits(line: &str, kind: TokenKind) -> Vec<&str> {
    let (tokens, _) = tokenize_line(line, &Language::Ini, LineState::Code);
    tokens
        .iter()
        .filter(|t| t.kind == kind)
        .map(|t| &line[t.start..t.start + t.len])
        .collect()
}

fn carry(line: &str, state: LineState) -> LineState {
    tokenize_line(line, &Language::Ini, state).1
}

#[test]
fn section_header_plain_is_single_attribute() {
    let toks = tok("[database]");
    assert_eq!(toks.len(), 1);
    assert_eq!(toks[0], (Attribute, "[database]".to_string()));
}

#[test]
fn section_header_dotted_stays_single_attribute() {
    assert_eq!(lits("[tool.black]", Attribute), vec!["[tool.black]"]);
}

#[test]
fn git_style_section_splits_quoted_subsection() {
    let toks = tok(r#"[remote "origin"]"#);
    assert_eq!(toks[0], (Attribute, "[remote ".to_string()));
    assert_eq!(toks[1], (String, "\"origin\"".to_string()));
    assert_eq!(toks[2], (Attribute, "]".to_string()));
}

#[test]
fn unterminated_section_still_tiles() {
    assert_eq!(lits("[unterminated", Attribute), vec!["[unterminated"]);
}

#[test]
fn key_value_equals() {
    let toks = tok("host = localhost");
    assert!(toks.contains(&(Attribute, "host".to_string())));
    assert!(toks.contains(&(Operator, "=".to_string())));
    assert!(toks.contains(&(Identifier, "localhost".to_string())));
}

#[test]
fn key_value_colon() {
    let toks = tok("port: 8080");
    assert!(toks.contains(&(Attribute, "port".to_string())));
    assert!(toks.contains(&(Operator, ":".to_string())));
    assert!(toks.contains(&(Number, "8080".to_string())));
}

#[test]
fn keyword_in_key_position_is_attribute_not_keyword() {
    let toks = tok("true = 1");
    assert!(toks.contains(&(Attribute, "true".to_string())));
    assert!(toks.iter().all(|t| t.0 != Keyword));
}

#[test]
fn boolean_keywords_case_insensitive() {
    for word in ["true", "False", "YES", "no", "On", "OFF", "none", "Null"] {
        let line = format!("flag = {word}");
        assert_eq!(
            lits(&line, Keyword),
            vec![word],
            "boolean `{word}` should be a Keyword"
        );
    }
}

#[test]
fn non_keyword_bare_value_is_identifier() {
    assert_eq!(lits("color = red", Identifier), vec!["red"]);
}

#[test]
fn numbers_signed_float_radix() {
    for (line, want) in [
        ("a = 42", "42"),
        ("a = -5", "-5"),
        ("a = +7", "+7"),
        ("a = 3.14", "3.14"),
        ("a = -0.5", "-0.5"),
        ("a = .5", ".5"),
        ("a = 0xFF", "0xFF"),
        ("a = 0b1010", "0b1010"),
        ("a = 1_000", "1_000"),
        ("a = 1.5e10", "1.5e10"),
    ] {
        assert_eq!(lits(line, Number), vec![want], "{line:?}");
    }
}

#[test]
fn dash_before_non_digit_is_not_a_number() {
    assert_eq!(lits("x = -name", Number), Vec::<&str>::new());
    assert_eq!(lits("x = -name", Identifier), vec!["-name"]);
}

#[test]
fn braced_variable_is_macro_call() {
    assert_eq!(lits("home = ${HOME}", MacroCall), vec!["${HOME}"]);
}

#[test]
fn bare_dollar_variable_is_macro_call() {
    assert_eq!(lits("home = $HOME", MacroCall), vec!["$HOME"]);
}

#[test]
fn variable_then_path_tail_splits() {
    let toks = tok("path = ${BASE}/bin");
    assert!(toks.contains(&(MacroCall, "${BASE}".to_string())));
    assert!(toks.contains(&(Identifier, "/bin".to_string())));
}

#[test]
fn windows_percent_variable_is_macro_call() {
    assert_eq!(lits("p = %APPDATA%", MacroCall), vec!["%APPDATA%"]);
}

#[test]
fn lone_percent_is_not_a_variable() {
    assert_eq!(lits("used = 50%", MacroCall), Vec::<&str>::new());
    assert!(lits("used = 50%", Number).contains(&"50"));
}

#[test]
fn quoted_string_no_escape_is_single_token() {
    assert_eq!(
        lits("name = \"hello world\"", String),
        vec!["\"hello world\""]
    );
}

#[test]
fn double_quoted_escape_splits_into_charlit() {
    let toks = tok(r#"msg = "a\nb""#);
    assert!(toks.contains(&(String, "\"a".to_string())));
    assert!(toks.contains(&(CharLit, "\\n".to_string())));
    assert!(toks.contains(&(String, "b\"".to_string())));
}

#[test]
fn single_quoted_string_is_literal() {
    assert_eq!(lits(r"win = 'C:\temp'", String), vec![r"'C:\temp'"]);
}

#[test]
fn full_line_comments() {
    assert_eq!(tok("; a comment")[0].0, Comment);
    assert_eq!(tok("# also a comment")[0].0, Comment);
}

#[test]
fn inline_comment_after_value() {
    let toks = tok("x = 1 ; trailing");
    assert!(toks.contains(&(Number, "1".to_string())));
    assert!(toks.contains(&(Comment, "; trailing".to_string())));
}

#[test]
fn marker_glued_to_value_is_not_a_comment() {
    assert!(lits("pass#word", Identifier).contains(&"pass#word"));
    assert!(lits("url = http://a;b", Identifier).contains(&"http://a;b"));
    assert!(tok("pass#word").iter().all(|t| t.0 != Comment));
}

#[test]
fn spaced_marker_opens_a_comment() {
    let toks = tok("key = value ; real comment");
    assert!(toks.contains(&(Identifier, "value".to_string())));
    assert!(toks.contains(&(Comment, "; real comment".to_string())));
}

#[test]
fn trailing_backslash_opens_continuation() {
    let state = carry(r"paths = a;b;c \", LineState::Code);
    assert!(matches!(state, LineState::Str { quote: b'\\', .. }));
}

#[test]
fn continuation_line_resumes_and_can_close() {
    let open = carry(r"paths = one \", LineState::Code);
    assert!(matches!(open, LineState::Str { .. }));

    let still = carry(r"    two \", open);
    assert!(matches!(still, LineState::Str { .. }));

    let closed = carry("    three", still);
    assert_eq!(closed, LineState::Code);
}

#[test]
fn escaped_backslash_does_not_continue() {
    assert_eq!(carry(r"x = C:\\", LineState::Code), LineState::Code);
}

#[test]
fn continuation_line_tiles_and_is_value() {
    let open = LineState::Str {
        quote: b'\\',
        raw: true,
        hashes: 0,
        triple: false,
    };
    let (toks, _) = tokenize_line("more values 42", &Language::Ini, open);
    assert!(toks.iter().any(|t| t.kind == Number));

    let total: usize = toks.iter().map(|t| t.len).sum();
    assert_eq!(total, "more values 42".len());
}

#[test]
fn blank_line_is_empty_and_code() {
    let (toks, state) = tokenize_line("", &Language::Ini, LineState::Code);
    assert!(toks.is_empty());
    assert_eq!(state, LineState::Code);
}
