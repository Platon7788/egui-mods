use crate::lang::Language;
use crate::lang::testutil::{lex, lex_doc, of_kind};
use crate::token::TokenKind::{
    self, Comment, Keyword, MacroCall, Number, Operator, Punctuation, String,
};

fn sql(line: &str) -> Vec<(TokenKind, &str)> {
    lex(&Language::Sql, line)
}

fn doc(text: &str) -> Vec<Vec<(TokenKind, &str)>> {
    lex_doc(&Language::Sql, text)
}

#[test]
fn keywords_case_insensitive() {
    for kw in ["SELECT", "select", "Select"] {
        assert_eq!(of_kind(&sql(&format!("{kw} *")), Keyword), [kw]);
    }
}

#[test]
fn identifiers_and_overlong_words_are_not_keywords() {
    assert!(of_kind(&sql("selected users"), Keyword).is_empty());
    let long = format!("select{}", "a".repeat(40));
    assert!(of_kind(&sql(&long), Keyword).is_empty());
    let long = "S".repeat(40);
    assert!(of_kind(&sql(&long), Keyword).is_empty());
}

#[test]
fn line_comment() {
    assert_eq!(
        of_kind(&sql("SELECT 1 -- trailing"), Comment),
        ["-- trailing"]
    );
}

#[test]
fn comment_markers_inside_strings_are_text() {
    assert_eq!(sql("'a -- b /* c'"), [(String, "'a -- b /* c'")]);
}

#[test]
fn block_comment_inline_and_unterminated() {
    assert_eq!(of_kind(&sql("a /* c */ b"), Comment), ["/* c */"]);
    assert_eq!(of_kind(&sql("x /* open"), Comment), ["/* open"]);
}

#[test]
fn block_comment_carries_across_lines() {
    let lines = doc("SELECT 1 /* open\nstill inside the comment\n*/ SELECT 2");
    assert_eq!(lines[1], [(Comment, "still inside the comment")]);
    assert_eq!(
        lines[2],
        [(Comment, "*/"), (Keyword, "SELECT"), (Number, "2")]
    );
}

#[test]
fn string_with_doubled_quote() {
    assert_eq!(sql("'it''s ok'"), [(String, "'it''s ok'")]);
}

#[test]
fn quoted_identifiers_are_not_strings() {
    assert!(of_kind(&sql("\"my col\" + `other`"), String).is_empty());
}

#[test]
fn operators() {
    let toks = sql("a <= b <> c != d >= 1 || x :: int");
    assert_eq!(
        of_kind(&toks, Operator),
        ["<=", "<>", "!=", ">=", "||", "::"]
    );
}

#[test]
fn number_literal() {
    assert_eq!(of_kind(&sql("WHERE price > 3.14"), Number), ["3.14"]);
}

#[test]
fn punctuation() {
    assert_eq!(of_kind(&sql("f(a, b);"), Punctuation), ["(", ",", ")", ";"]);
}

#[test]
fn string_continues_across_lines() {
    // Многострочный литерал раньше терял цвет со второй строки.
    let lines = doc("SELECT 'first\nsecond' || x\nFROM t");
    assert_eq!(lines[0], [(Keyword, "SELECT"), (String, "'first")]);
    assert_eq!(lines[1], [(String, "second'"), (Operator, "||")]);
    assert_eq!(lines[2], [(Keyword, "FROM")]);
}

#[test]
fn doubled_quote_at_line_end_keeps_the_string_open() {
    let lines = doc("x = 'it''\nok' AND y");
    assert_eq!(of_kind(&lines[0], String), ["'it''"]);
    assert_eq!(of_kind(&lines[1], String), ["ok'"]);
    assert_eq!(of_kind(&lines[1], Keyword), ["AND"]);
}

#[test]
fn empty_and_comment_looking_lines_inside_a_string_stay_strings() {
    let lines = doc("'a\n\n-- not a comment\n/* nor this */ b'; SELECT 1");
    assert!(lines[1].is_empty());
    assert_eq!(lines[2], [(String, "-- not a comment")]);
    assert_eq!(lines[3][0], (String, "/* nor this */ b'"));
    assert_eq!(of_kind(&lines[3], Keyword), ["SELECT"]);
}

#[test]
fn dollar_quoted_body_is_a_string() {
    let lines = doc("CREATE FUNCTION f() AS $$\nBEGIN SELECT 'x'; END\n$$ LANGUAGE sql;");
    assert_eq!(of_kind(&lines[0], Keyword), ["CREATE", "AS"]);
    assert_eq!(of_kind(&lines[0], String), ["$$"]);
    assert_eq!(lines[1], [(String, "BEGIN SELECT 'x'; END")]);
    assert_eq!(lines[2][0], (String, "$$"));
    assert_eq!(lines[2].last(), Some(&(Punctuation, ";")));
}

#[test]
fn tagged_dollar_quotes_need_the_same_tag() {
    let lines = doc("SELECT $body$ one\n$$ and $other$ stay inside\n$body$ + 1");
    assert_eq!(of_kind(&lines[0], String), ["$body$ one"]);
    assert_eq!(lines[1], [(String, "$$ and $other$ stay inside")]);
    assert_eq!(
        lines[2],
        [(String, "$body$"), (Operator, "+"), (Number, "1")]
    );
}

#[test]
fn dollar_quote_closing_on_the_same_line() {
    assert_eq!(sql("SELECT $$a'b$$, 1")[1], (String, "$$a'b$$"));
    assert_eq!(sql("SELECT $t$x$t$")[1], (String, "$t$x$t$"));
}

#[test]
fn positional_parameters_are_not_dollar_quotes() {
    let lines = doc("SELECT $1, $2\nFROM t");
    assert_eq!(of_kind(&lines[0], MacroCall), ["$1", "$2"]);
    assert_eq!(of_kind(&lines[1], Keyword), ["FROM"]);
}

#[test]
fn overlong_dollar_tag_is_ignored() {
    let text = format!("SELECT ${}$ x\nFROM t", "a".repeat(40));
    let lines = doc(&text);
    assert_eq!(of_kind(&lines[1], Keyword), ["FROM"]);
}
