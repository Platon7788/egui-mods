use crate::lang::testutil::{lex, lex_doc, lex_from, of_kind};
use crate::lang::{Language, State};
use crate::token::TokenKind::{
    self, Attribute, CharLit, Comment, Keyword, MacroCall, Number, Operator, String,
};

fn ini(line: &str) -> Vec<(TokenKind, &str)> {
    lex(&Language::Ini, line)
}

fn lits(line: &str, kind: TokenKind) -> Vec<&str> {
    of_kind(&ini(line), kind)
}

fn carry(line: &str, state: State) -> State {
    lex_from(&Language::Ini, line, state).1
}

#[test]
fn section_headers() {
    assert_eq!(ini("[database]"), [(Attribute, "[database]")]);
    assert_eq!(lits("[tool.black]", Attribute), ["[tool.black]"]);
    assert_eq!(lits("[unterminated", Attribute), ["[unterminated"]);
}

#[test]
fn git_style_section_splits_quoted_subsection() {
    assert_eq!(
        ini(r#"[remote "origin"]"#),
        [
            (Attribute, "[remote "),
            (String, "\"origin\""),
            (Attribute, "]")
        ]
    );
}

#[test]
fn key_value_equals_and_colon() {
    let toks = ini("host = localhost");
    assert_eq!(of_kind(&toks, Attribute), ["host"]);
    assert_eq!(of_kind(&toks, Operator), ["="]);
    let toks = ini("port: 8080");
    assert_eq!(of_kind(&toks, Attribute), ["port"]);
    assert_eq!(of_kind(&toks, Operator), [":"]);
    assert_eq!(of_kind(&toks, Number), ["8080"]);
}

#[test]
fn keyword_in_key_position_is_attribute_not_keyword() {
    let toks = ini("true = 1");
    assert_eq!(of_kind(&toks, Attribute), ["true"]);
    assert!(of_kind(&toks, Keyword).is_empty());
}

#[test]
fn boolean_keywords_case_insensitive() {
    for word in ["true", "False", "YES", "no", "On", "OFF", "none", "Null"] {
        let line = format!("flag = {word}");
        assert_eq!(lits(&line, Keyword), [word], "{word}");
    }
    assert!(lits("color = red", Keyword).is_empty());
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
        assert_eq!(lits(line, Number), [want], "{line:?}");
    }
}

#[test]
fn dash_before_non_digit_is_not_a_number() {
    assert!(lits("x = -name", Number).is_empty());
}

#[test]
fn variables() {
    assert_eq!(lits("home = ${HOME}", MacroCall), ["${HOME}"]);
    assert_eq!(lits("home = $HOME", MacroCall), ["$HOME"]);
    assert_eq!(lits("path = ${BASE}/bin", MacroCall), ["${BASE}"]);
    assert_eq!(lits("p = %APPDATA%", MacroCall), ["%APPDATA%"]);
}

#[test]
fn lone_percent_is_not_a_variable() {
    assert!(lits("used = 50%", MacroCall).is_empty());
    assert_eq!(lits("used = 50%", Number), ["50"]);
}

#[test]
fn quoted_strings() {
    assert_eq!(lits("name = \"hello world\"", String), ["\"hello world\""]);
    assert_eq!(lits(r"win = 'C:\temp'", String), [r"'C:\temp'"]);
    let toks = ini(r#"msg = "a\nb""#);
    assert_eq!(of_kind(&toks, String), ["\"a", "b\""]);
    assert_eq!(of_kind(&toks, CharLit), ["\\n"]);
}

#[test]
fn comments() {
    assert_eq!(ini("; a comment")[0].0, Comment);
    assert_eq!(ini("# also a comment")[0].0, Comment);
    assert_eq!(lits("x = 1 ; trailing", Comment), ["; trailing"]);
    assert_eq!(
        lits("key = value ; real comment", Comment),
        ["; real comment"]
    );
}

#[test]
fn marker_glued_to_value_is_not_a_comment() {
    assert!(lits("pass#word", Comment).is_empty());
    assert!(lits("url = http://a;b", Comment).is_empty());
}

#[test]
fn trailing_backslash_opens_continuation() {
    assert_eq!(carry(r"paths = a;b;c \", State::Code), State::Continuation);
}

#[test]
fn continuation_line_resumes_and_can_close() {
    let open = carry(r"paths = one \", State::Code);
    let still = carry(r"    two \", open);
    assert_eq!(still, State::Continuation);
    assert_eq!(carry("    three", still), State::Code);
}

#[test]
fn escaped_backslash_does_not_continue() {
    assert_eq!(carry(r"x = C:\\", State::Code), State::Code);
    assert_eq!(carry(r"x = C:\\\", State::Code), State::Continuation);
}

#[test]
fn backslash_inside_a_trailing_comment_is_not_a_continuation() {
    // Раньше `\` в комментарии превращал следующую строку в продолжение.
    for first in [
        r"a = b ; comment \",
        r"a = b # comment \",
        r"a = 1 ; path C:\dir\",
        r"key ; only a comment \",
    ] {
        let text = format!("{first}\nc = d");
        let lines = lex_doc(&Language::Ini, &text);
        assert_eq!(of_kind(&lines[1], Attribute), ["c"], "{first}");
        assert_eq!(carry(first, State::Code), State::Code, "{first}");
    }
}

#[test]
fn backslash_after_a_value_or_inside_a_string_still_continues() {
    for first in [r"a = b \", r#"a = "x ; y" \"#, r"a = glued;b\"] {
        assert_eq!(carry(first, State::Code), State::Continuation, "{first}");
    }
    let lines = lex_doc(&Language::Ini, "a = b \\\n  c = d ; end\ne = f");
    // Строка продолжения — значение, а не новый ключ.
    assert!(of_kind(&lines[1], Attribute).is_empty());
    assert_eq!(of_kind(&lines[1], Comment), ["; end"]);
    assert_eq!(of_kind(&lines[2], Attribute), ["e"]);
}

#[test]
fn continuation_line_is_value() {
    let (toks, _) = lex_from(&Language::Ini, "more values 42", State::Continuation);
    assert_eq!(of_kind(&toks, Number), ["42"]);
}

#[test]
fn blank_line_is_empty_and_code() {
    let (toks, state) = lex_from(&Language::Ini, "", State::Code);
    assert!(toks.is_empty());
    assert_eq!(state, State::Code);
}

#[test]
fn blank_line_inside_a_continuation_ends_it() {
    assert_eq!(carry("", State::Continuation), State::Code);
}
