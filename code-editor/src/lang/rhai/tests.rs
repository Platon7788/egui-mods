use crate::lang::testutil::{lex, lex_doc, lex_from, of_kind};
use crate::lang::{Language, State};
use crate::token::TokenKind::{
    self, CharLit, Comment, Keyword, Number, Operator, Punctuation, String, TypeName,
};

fn rhai(line: &str) -> Vec<(TokenKind, &str)> {
    lex(&Language::Rhai, line)
}

fn kinds(line: &str, kind: TokenKind) -> Vec<&str> {
    of_kind(&rhai(line), kind)
}

#[test]
fn keywords() {
    assert_eq!(
        kinds("let x = fn() { return 42; };", Keyword),
        ["let", "fn", "return"]
    );
    assert_eq!(kinds("do {} until x", Keyword), ["do", "until"]);
    assert_eq!(kinds("global::X", Keyword), ["global"]);
}

#[test]
fn operators() {
    assert_eq!(kinds("for x in 0..10 {}", Operator), ["..",]);
    assert_eq!(kinds("0..=9", Operator), ["..="]);
    assert_eq!(kinds("a?.b ?? c", Operator), ["?.", "??"]);
    assert_eq!(kinds("a ** b <= c", Operator), ["**", "<="]);
    assert_eq!(kinds("x <<= 1", Operator), ["<<="]);
}

#[test]
fn strings_and_chars() {
    assert_eq!(
        kinds(r#"let s = "hello world";"#, String),
        [r#""hello world""#]
    );
    assert_eq!(kinds("let s = `template`;", String), ["`template`"]);
    for (input, want) in [
        ("let c = 'é';", "'é'"),
        ("let c = '你';", "'你'"),
        (r"let c = '\n';", r"'\n'"),
    ] {
        assert_eq!(kinds(input, CharLit), [want], "{input}");
    }
}

#[test]
fn types() {
    assert_eq!(kinds("let a: Dynamic = 42;", TypeName), ["Dynamic"]);
    assert_eq!(kinds("a: i64, b: bool", TypeName), ["i64", "bool"]);
}

#[test]
fn radix_and_underscore_separators() {
    for (line, want) in [
        ("let a = 0xDEAD_BEEF;", "0xDEAD_BEEF"),
        ("let a = 0b1010;", "0b1010"),
        ("let a = 0o755;", "0o755"),
        ("let a = 1_000;", "1_000"),
        ("let a = 1.5e10;", "1.5e10"),
    ] {
        assert_eq!(kinds(line, Number), [want], "{line}");
    }
}

#[test]
fn backtick_interpolation_splits_text_and_code() {
    let toks = rhai("`Hello ${name}!`");
    assert_eq!(of_kind(&toks, String), ["`Hello ", "!`"]);
    assert_eq!(of_kind(&toks, Punctuation), ["${", "}"]);
    let toks = rhai("`sum = ${a + b * 2}`");
    assert_eq!(of_kind(&toks, Operator), ["+", "*"]);
    assert_eq!(of_kind(&toks, Number), ["2"]);
    assert_eq!(kinds(r#"`${ f("a}b") }`"#, String), ["`", r#""a}b""#, "`"]);
}

#[test]
fn doubled_backtick_does_not_open_interpolation_as_code() {
    let line = "let s = `a `` let b`";
    let (toks, state) = lex_from(&Language::Rhai, line, State::Code);
    assert_eq!(state, State::Code);
    assert_eq!(of_kind(&toks, Keyword), ["let"]);
    assert_eq!(toks.last().map(|t| t.0), Some(String));
}

#[test]
fn block_comments() {
    let (_, state) = lex_from(&Language::Rhai, "/* start", State::Code);
    assert_eq!(state, State::BlockComment(1));
    let (toks, done) = lex_from(&Language::Rhai, "end */ code", State::BlockComment(1));
    assert_eq!(done, State::Code);
    assert_eq!(toks[0], (Comment, "end */"));
    assert_eq!(
        lex_from(&Language::Rhai, "/* a /* b */ c */", State::Code).1,
        State::Code
    );
    assert_eq!(
        lex_from(&Language::Rhai, "/* a /* b */", State::Code).1,
        State::BlockComment(1)
    );
}

#[test]
fn unterminated_strings_do_not_carry_without_a_backslash() {
    let (toks, state) = lex_from(&Language::Rhai, r#"let s = "no close"#, State::Code);
    assert_eq!(state, State::Code);
    assert_eq!(of_kind(&toks, String), [r#""no close"#]);
}

#[test]
fn backslash_continued_string_carries() {
    // Раньше `\` в конце незакрытой строки терял продолжение.
    let lines = lex_doc(
        &Language::Rhai,
        "let s = \"first \\\nsecond \\\nthird\"; let x = 1;",
    );
    assert_eq!(of_kind(&lines[0], String), ["\"first \\"]);
    assert_eq!(lines[1], [(String, "second \\")]);
    assert_eq!(lines[2][0], (String, "third\""));
    assert_eq!(of_kind(&lines[2], Keyword), ["let"]);
    let (_, state) = lex_from(&Language::Rhai, "\"a \\\\", State::Code);
    assert_eq!(
        state,
        State::Code,
        "экранированный обратный слэш — не продолжение"
    );
}

#[test]
fn multiline_backtick_carries() {
    let (_, st) = lex_from(&Language::Rhai, "let s = `line one", State::Code);
    assert_eq!(st, State::Quoted { quote: b'`' });
    let (toks, st2) = lex_from(&Language::Rhai, "line two`;", st);
    assert_eq!(st2, State::Code);
    assert_eq!(toks[0], (String, "line two`"));
}

#[test]
fn multiline_backtick_interpolation_on_resume() {
    let (_, st) = lex_from(&Language::Rhai, "`start", State::Code);
    let (toks, st2) = lex_from(&Language::Rhai, "mid ${x} end`", st);
    assert_eq!(st2, State::Code);
    assert_eq!(of_kind(&toks, Punctuation), ["${", "}"]);
}

#[test]
fn multiline_interpolation_keeps_nested_comments_and_expressions() {
    let (_, state) = lex_from(&Language::Rhai, "let s = `value ${ /*", State::Code);
    assert!(matches!(
        state,
        State::RhaiTemplate {
            depth: 1,
            comment_depth: 1,
            ..
        }
    ));
    let (toks, state) = lex_from(&Language::Rhai, "nested /* } */ comment */ 1", state);
    assert_eq!(toks[0].0, Comment);
    assert_eq!(of_kind(&toks, Number), ["1"]);
    let (toks, state) = lex_from(&Language::Rhai, "}`; let x = 2;", state);
    assert_eq!(state, State::Code);
    assert_eq!(of_kind(&toks, Keyword), ["let"]);
}

#[test]
fn nested_templates_return_to_the_outer_expression() {
    let (_, state) = lex_from(&Language::Rhai, "let s = `outer ${ `inner ${", State::Code);
    let (toks, state) = lex_from(&Language::Rhai, "{ let x = 42; x }", state);
    assert_eq!(of_kind(&toks, Keyword), ["let"]);
    assert!(matches!(state, State::RhaiTemplate { depth: 1, .. }));
    let (toks, state) = lex_from(&Language::Rhai, "} end` + 1 } done`; let x = 2;", state);
    assert_eq!(state, State::Code);
    assert_eq!(of_kind(&toks, Operator), ["+", "="]);
    assert_eq!(of_kind(&toks, Keyword), ["let"]);
}

#[test]
fn deeply_nested_unfinished_templates_use_a_bounded_fallback() {
    let line = "`${".repeat(100_000);
    let (toks, state) = lex_from(&Language::Rhai, &line, State::Code);
    assert_eq!(state, State::Quoted { quote: b'`' });
    assert_eq!(toks.last().map(|t| t.0), Some(String));
    assert!(toks.len() < 200);
}
