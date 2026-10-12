use crate::lang::testutil::{lex, lex_doc, lex_from, of_kind};
use crate::lang::{Language, State};
use crate::token::TokenKind::{self, Comment, Keyword, Number, Operator, Punctuation, String};

fn md(line: &str) -> Vec<(TokenKind, &str)> {
    lex(&Language::Markdown, line)
}

fn kinds(line: &str, kind: TokenKind) -> Vec<&str> {
    of_kind(&md(line), kind)
}

fn state_after(line: &str, state: State) -> State {
    lex_from(&Language::Markdown, line, state).1
}

#[test]
fn fenced_block_carry() {
    let (toks, st) = lex_from(&Language::Markdown, "```rust", State::Code);
    assert_eq!(toks, [(Operator, "```"), (Keyword, "rust")]);
    assert_eq!(
        st,
        State::Fenced {
            fence: b'`',
            count: 3
        }
    );
    let (body, st) = lex_from(&Language::Markdown, "# not a heading", st);
    assert_eq!(body, [(String, "# not a heading")]);
    assert!(matches!(st, State::Fenced { .. }));
    let (close, st) = lex_from(&Language::Markdown, "```", st);
    assert_eq!(close, [(Operator, "```")]);
    assert_eq!(st, State::Code);
}

#[test]
fn fence_needs_a_matching_character_and_enough_length() {
    let st = state_after("~~~", State::Code);
    assert_eq!(
        st,
        State::Fenced {
            fence: b'~',
            count: 3
        }
    );
    assert_eq!(state_after("```", st), st);
    assert_eq!(state_after("~~", st), st);
    assert_eq!(state_after("~~~~", st), State::Code);
    assert_eq!(state_after("~~~ trailing", st), st);
    assert_eq!(state_after("   ~~~  ", st), State::Code);
}

#[test]
fn fence_length_is_not_clamped_to_255() {
    // Раньше длина забора усекалась до u8: 300 обратных кавычек закрывались 255.
    let open = "`".repeat(300);
    let st = state_after(&open, State::Code);
    assert_eq!(
        st,
        State::Fenced {
            fence: b'`',
            count: 300
        }
    );
    assert_eq!(state_after(&"`".repeat(299), st), st);
    assert_eq!(state_after(&"`".repeat(300), st), State::Code);
    assert_eq!(state_after(&"`".repeat(400), st), State::Code);
}

#[test]
fn backtick_info_string_cannot_contain_backticks() {
    // ```` ```code``` ```` — это строчный код, а не забор.
    assert_eq!(state_after("```code``` text", State::Code), State::Code);
    assert!(matches!(
        state_after("``` js", State::Code),
        State::Fenced { .. }
    ));
}

#[test]
fn atx_heading() {
    let toks = md("## Title here");
    assert_eq!(toks, [(Operator, "##"), (Keyword, " Title here")]);
    assert!(kinds("#tag", Keyword).is_empty());
    assert!(kinds("####### seven", Keyword).is_empty());
    assert_eq!(kinds("#", Operator), ["#"]);
}

#[test]
fn inline_code_and_emphasis() {
    let line = "use `code` and **bold** and *it* and _it_ and ~~gone~~ here";
    assert_eq!(
        kinds(line, String),
        ["`code`", "**bold**", "*it*", "_it_", "~~gone~~"]
    );
    assert_eq!(kinds("``a`b``", String), ["``a`b``"]);
}

#[test]
fn intraword_underscores_are_not_emphasis() {
    // Раньше `my_snake_case_fn` окрашивался как `_snake_`.
    assert!(kinds("my_snake_case_fn", String).is_empty());
    assert!(kinds("call my_snake_case_fn() now", String).is_empty());
    assert!(kinds("a_b_c", String).is_empty());
    assert_eq!(kinds("(_ok_)", String), ["_ok_"]);
}

#[test]
fn spaced_asterisks_are_not_emphasis() {
    // Раньше `2 * 3 * 4` выделял `* 3 *`.
    assert!(kinds("2 * 3 * 4", String).is_empty());
    assert!(kinds("a * b", String).is_empty());
    assert!(kinds("x ** y ** z", String).is_empty());
    assert_eq!(
        kinds("2*3*4", String),
        ["*3*"],
        "внутрисловной `*` допустим"
    );
}

#[test]
fn emphasis_requires_flanking_on_both_sides() {
    assert!(kinds("*not closed", String).is_empty());
    assert!(kinds("*closed *", String).is_empty());
    assert_eq!(kinds("*closed*", String), ["*closed*"]);
    assert_eq!(kinds("**a** and **b**", String), ["**a**", "**b**"]);
    assert!(kinds("foo ** bar", String).is_empty());
    assert_eq!(kinds("\\*not\\* *yes*", String), ["*yes*"]);
}

#[test]
fn links_images_and_autolinks() {
    let toks = md("see [text](http://x) now");
    assert_eq!(of_kind(&toks, String), ["http://x"]);
    assert_eq!(of_kind(&toks, Punctuation), ["[", "]", "(", ")"]);
    assert_eq!(kinds("![alt](pic.png)", String), ["pic.png"]);
    assert_eq!(
        kinds("<https://example.com>", String),
        ["<https://example.com>"]
    );
    assert_eq!(kinds("<me@example.com>", String), ["<me@example.com>"]);
    assert!(kinds("a < b > c", String).is_empty());
}

#[test]
fn lists_quotes_and_breaks() {
    assert_eq!(kinds("- item one", Operator), ["-"]);
    assert_eq!(kinds("* item", Operator), ["*"]);
    let toks = md("3. third");
    assert_eq!(of_kind(&toks, Number), ["3"]);
    assert_eq!(of_kind(&toks, Punctuation), ["."]);
    assert_eq!(md("> quoted")[0], (Comment, "> "));
    for hr in ["---", "***", "___", "- - -"] {
        assert_eq!(md(hr), [(Operator, hr)], "{hr}");
    }
}

#[test]
fn escapes_are_literal() {
    assert!(kinds(r"\*not italic\* and \\ backslash", String).is_empty());
}

#[test]
fn indented_code_block() {
    assert_eq!(md("    *not italic*"), [(String, "*not italic*")]);
    assert!(md("\tcode();").iter().any(|t| t.0 == String));
    assert_eq!(kinds("   *italic*", String), ["*italic*"]);
}

#[test]
fn tables() {
    let toks = md("| a | b |");
    assert_eq!(of_kind(&toks, Punctuation), ["|", "|", "|"]);
    let toks = md("|---|:--:|");
    assert_eq!(of_kind(&toks, Operator), ["---", ":--:"]);
    assert_eq!(of_kind(&toks, Punctuation).len(), 3);
    assert_eq!(kinds("a | b or c", Punctuation), ["|"]);
    assert_eq!(kinds("| *a* | `b` |", String), ["*a*", "`b`"]);
}

#[test]
fn fenced_body_indent_and_pipe_stay_code() {
    let st = state_after("```", State::Code);
    let (it, ist) = lex_from(&Language::Markdown, "    still code", st);
    assert_eq!(it, [(String, "    still code")][..]);
    assert!(matches!(ist, State::Fenced { .. }));
    let (pt, pst) = lex_from(&Language::Markdown, "| not | a table |", ist);
    assert_eq!(pt.len(), 1);
    assert!(matches!(pst, State::Fenced { .. }));
    assert!(lex_from(&Language::Markdown, "", st).0.is_empty());
}

#[test]
fn html_comment_inline_and_multiline() {
    // Раньше <!-- --> объявлялся разделителем комментария, но не подсвечивался.
    assert_eq!(
        md("text <!-- hidden --> more")[0],
        (Comment, "<!-- hidden -->")
    );
    assert_eq!(state_after("a <!-- hidden --> b", State::Code), State::Code);
    let lines = lex_doc(
        &Language::Markdown,
        "intro <!-- start\n\n# not heading\nend --> *tail*\nnext",
    );
    assert_eq!(lines[0].last(), Some(&(Comment, "<!-- start")));
    assert!(lines[1].is_empty());
    assert_eq!(lines[2], [(Comment, "# not heading")]);
    assert_eq!(lines[3], [(Comment, "end -->"), (String, "*tail*")]);
    assert!(lines[4].is_empty());
    assert_eq!(
        state_after("<!-- open", State::Code),
        State::BlockComment(1)
    );
    assert_eq!(
        state_after("body", State::BlockComment(1)),
        State::BlockComment(1)
    );
}

#[test]
fn html_comment_markers_inside_code_are_text() {
    assert!(kinds("`<!-- x`", Comment).is_empty());
    let st = state_after("```", State::Code);
    assert!(kinds("x", Comment).is_empty());
    assert_eq!(state_after("<!-- not a comment", st), st);
}

#[test]
fn comment_in_a_table_cell_stays_in_the_cell() {
    assert_eq!(state_after("| <!-- a | b |", State::Code), State::Code);
}
