use crate::lang::testutil::{lex, lex_doc};
use crate::lang::Language;
use crate::token::TokenKind::{self, Attribute, Comment, Keyword, Operator, String};

fn kind(line: &str) -> Option<TokenKind> {
    let tokens = lex(&Language::Diff, line);
    assert!(tokens.len() <= 1, "не больше одного токена на строку");
    tokens.first().map(|t| t.0)
}

fn kinds(text: &str) -> Vec<Option<TokenKind>> {
    lex_doc(&Language::Diff, text)
        .iter()
        .map(|line| line.first().map(|t| t.0))
        .collect()
}

#[test]
fn empty_line_no_tokens() {
    assert_eq!(kind(""), None);
}

#[test]
fn file_headers_are_attributes() {
    assert_eq!(kind("--- a/src/main.rs"), Some(Attribute));
    assert_eq!(kind("+++ b/src/main.rs"), Some(Attribute));
}

#[test]
fn hunk_header_is_attribute() {
    assert_eq!(kind("@@ -1,4 +1,6 @@ fn main()"), Some(Attribute));
}

#[test]
fn added_and_removed_lines() {
    assert_eq!(kind("+    let x = 1;"), Some(String));
    assert_eq!(kind("-    let x = 0;"), Some(Operator));
}

#[test]
fn metadata_lines_are_keywords() {
    assert_eq!(kind("diff --git a/x b/x"), Some(Keyword));
    assert_eq!(kind("index e69de29..0000000"), Some(Keyword));
    assert_eq!(kind("new file mode 100644"), Some(Keyword));
}

#[test]
fn context_line_is_plain_and_has_no_token() {
    assert_eq!(kind(" unchanged context"), None);
}

#[test]
fn whole_line_span() {
    let line = "+added content here";
    let tokens = lex(&Language::Diff, line);
    assert_eq!(tokens, [(String, line)]);
}

#[test]
fn dashes_inside_a_hunk_are_changes_not_file_headers() {
    // Удалённая строка «-- x» в SQL/Lua даёт `--- x`, добавленная «++ x» — `+++ x`.
    let text = "@@ -1,3 +1,3 @@\n context\n--- removed dashes\n+++ added pluses\n tail";
    assert_eq!(
        kinds(text),
        [
            Some(Attribute),
            None,
            Some(Operator),
            Some(String),
            None
        ]
    );
}

#[test]
fn headers_return_after_the_hunk_line_counts_are_spent() {
    let text = "--- a/f\n+++ b/f\n@@ -1 +1 @@\n-old\n+new\n--- a/g\n+++ b/g\n@@ -1 +1 @@\n--- x\n+++ y";
    assert_eq!(
        kinds(text),
        [
            Some(Attribute),
            Some(Attribute),
            Some(Attribute),
            Some(Operator),
            Some(String),
            Some(Attribute),
            Some(Attribute),
            Some(Attribute),
            Some(Operator),
            Some(String),
        ]
    );
}

#[test]
fn counts_default_to_one_and_blank_context_lines_count() {
    let text = "@@ -1,2 +1,2 @@\n\n--- a\n+++ b\n--- c";
    // Пустая строка — контекст с обрезанным пробелом; `--- a` удалена,
    // `+++ b` добавлена; hunk исчерпан, `--- c` снова заголовок.
    assert_eq!(
        kinds(text),
        [
            Some(Attribute),
            None,
            Some(Operator),
            Some(String),
            Some(Attribute)
        ]
    );
}

#[test]
fn a_foreign_line_ends_the_hunk_early() {
    let text = "@@ -1,9 +1,9 @@\n ctx\ndiff --git a/x b/x\n--- a/x\n+++ b/x";
    assert_eq!(
        kinds(text),
        [
            Some(Attribute),
            None,
            Some(Keyword),
            Some(Attribute),
            Some(Attribute)
        ]
    );
}

#[test]
fn no_newline_marker_is_a_comment_and_costs_no_count() {
    let text = "@@ -1 +1 @@\n-old\n\\ No newline at end of file\n+new\n--- next";
    assert_eq!(
        kinds(text),
        [
            Some(Attribute),
            Some(Operator),
            Some(Comment),
            Some(String),
            Some(Attribute)
        ]
    );
}

#[test]
fn malformed_hunk_header_does_not_open_a_hunk() {
    for header in ["@@ -x +y @@", "@@ -1,2 @@", "@@@ -1,2 -1,2 +1,3 @@@"] {
        let text = format!("{header}\n--- a\n+++ b");
        assert_eq!(
            kinds(&text),
            [Some(Attribute), Some(Attribute), Some(Attribute)],
            "{header}"
        );
    }
}

#[test]
fn zero_length_ranges_open_no_hunk() {
    let text = "@@ -0,0 +0,0 @@\n--- a";
    assert_eq!(kinds(text), [Some(Attribute), Some(Attribute)]);
}

#[test]
fn huge_counts_do_not_overflow() {
    let text = format!("@@ -1,{0} +1,{0} @@\n-x\n+y\n context", usize::MAX);
    assert_eq!(
        kinds(&text),
        [Some(Attribute), Some(Operator), Some(String), None]
    );
}
