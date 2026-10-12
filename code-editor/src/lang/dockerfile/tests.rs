use crate::lang::Language;
use crate::lang::testutil::{lex, lex_doc, of_kind};
use crate::token::TokenKind::{
    self, Attribute, Comment, Keyword, MacroCall, Number, Operator, String,
};

fn dk(line: &str) -> Vec<(TokenKind, &str)> {
    lex(&Language::Dockerfile, line)
}

fn doc(text: &str) -> Vec<Vec<(TokenKind, &str)>> {
    lex_doc(&Language::Dockerfile, text)
}

#[test]
fn instruction_keyword() {
    let toks = dk("FROM rust:1.90 AS builder");
    assert_eq!(of_kind(&toks, Keyword), ["FROM", "AS"]);
}

#[test]
fn instruction_case_insensitive() {
    assert_eq!(of_kind(&dk("run echo hi"), Keyword), ["run"]);
    assert_eq!(of_kind(&dk("Copy a b"), Keyword), ["Copy"]);
}

#[test]
fn comment_and_parser_directive() {
    assert_eq!(dk("# a comment"), [(Comment, "# a comment")]);
    assert_eq!(
        dk("# syntax=docker/dockerfile:1"),
        [(Attribute, "# syntax=docker/dockerfile:1")]
    );
    assert_eq!(dk("#ESCAPE=`"), [(Attribute, "#ESCAPE=`")]);
    assert_eq!(dk("   # indented"), [(Comment, "# indented")]);
}

#[test]
fn variables() {
    assert_eq!(of_kind(&dk("ENV PATH=$HOME"), MacroCall), ["$HOME"]);
    assert_eq!(of_kind(&dk("RUN echo ${MY_VAR}"), MacroCall), ["${MY_VAR}"]);
}

#[test]
fn option_flag() {
    assert_eq!(
        of_kind(&dk("COPY --from=builder /app /app"), Attribute),
        ["--from"]
    );
}

#[test]
fn string_value() {
    assert_eq!(
        of_kind(&dk("CMD [\"echo\", \"hi\"]"), String),
        ["\"echo\"", "\"hi\""]
    );
    assert_eq!(of_kind(&dk("RUN echo 'a\\b'"), String), ["'a\\b'"]);
}

#[test]
fn numbers() {
    assert_eq!(of_kind(&dk("EXPOSE 8080"), Number), ["8080"]);
    assert_eq!(of_kind(&dk("FROM rust:1.90"), Number), ["1.90"]);
}

#[test]
fn hash_inside_arguments_is_not_a_comment() {
    for line in [
        "ENV URL=https://example.test/#fragment",
        "RUN echo 'quoted#value' # shell text",
    ] {
        assert!(of_kind(&dk(line), Comment).is_empty(), "{line}");
    }
}

#[test]
fn only_the_first_line_of_an_instruction_has_an_instruction_keyword() {
    // Раньше первое слово каждой строки искалось среди инструкций:
    // `add-apt-repository` подсвечивался как `ADD`.
    let lines = doc(
        "RUN apt-get update \\\n    add-apt-repository ppa:x \\\n    && apt-get install -y curl",
    );
    assert_eq!(of_kind(&lines[0], Keyword), ["RUN"]);
    assert!(of_kind(&lines[1], Keyword).is_empty(), "{:?}", lines[1]);
    assert!(of_kind(&lines[2], Keyword).is_empty(), "{:?}", lines[2]);
    let lines = doc("RUN a \\\n  copy x \\\n  FROM y");
    assert!(lines[1..].iter().all(|l| of_kind(l, Keyword).is_empty()));
}

#[test]
fn next_instruction_after_the_continuation_ends_is_a_keyword_again() {
    let lines = doc("RUN a \\\n  b\nCOPY x y");
    assert_eq!(of_kind(&lines[2], Keyword), ["COPY"]);
}

#[test]
fn shell_operators_and_the_continuation_backslash_are_operators() {
    let toks = dk("RUN a && b || c | d ; e > f >> g \\");
    assert_eq!(
        of_kind(&toks, Operator),
        ["&&", "||", "|", ";", ">", ">>", "\\"]
    );
    // Обратный слэш не в конце строки — не продолжение.
    assert!(!of_kind(&dk("RUN echo a\\nb"), Operator).contains(&"\\"));
    // Продолжение допускает пробелы после `\`.
    assert_eq!(of_kind(&dk("RUN a \\  "), Operator), ["\\"]);
}

#[test]
fn quoted_string_continues_across_a_continuation() {
    let lines = doc("RUN echo \"first \\\nsecond\" && x");
    assert_eq!(of_kind(&lines[0], String), ["\"first \\"]);
    assert_eq!(of_kind(&lines[1], String), ["second\""]);
    assert_eq!(of_kind(&lines[1], Operator), ["&&"]);
    let lines = doc("RUN echo 'a \\\n# not a comment' b");
    assert!(of_kind(&lines[1], Comment).is_empty());
    assert_eq!(of_kind(&lines[1], String), ["# not a comment'"]);
}

#[test]
fn unterminated_string_without_continuation_does_not_leak() {
    let lines = doc("RUN echo \"open\nFROM x");
    assert_eq!(of_kind(&lines[1], Keyword), ["FROM"]);
}

#[test]
fn comment_and_blank_lines_inside_a_continuation_keep_it() {
    let lines = doc("RUN a \\\n# comment\n\n  FROM b\nCOPY x y");
    assert_eq!(lines[1], [(Comment, "# comment")]);
    assert!(lines[2].is_empty());
    assert!(of_kind(&lines[3], Keyword).is_empty());
    assert_eq!(of_kind(&lines[4], Keyword), ["COPY"]);
}

#[test]
fn as_is_a_keyword_only_in_from() {
    assert_eq!(of_kind(&dk("FROM x as builder"), Keyword), ["FROM", "as"]);
    assert_eq!(of_kind(&dk("RUN echo as"), Keyword), ["RUN"]);
    let lines = doc("FROM x \\\n  AS b");
    assert_eq!(of_kind(&lines[1], Keyword), ["AS"]);
}

#[test]
fn onbuild_and_healthcheck_nest_an_instruction() {
    assert_eq!(
        of_kind(&dk("ONBUILD RUN make"), Keyword),
        ["ONBUILD", "RUN"]
    );
    assert_eq!(
        of_kind(&dk("HEALTHCHECK --interval=5s CMD curl x"), Keyword),
        ["HEALTHCHECK", "CMD"]
    );
    assert_eq!(
        of_kind(&dk("HEALTHCHECK NONE"), Keyword),
        ["HEALTHCHECK", "NONE"]
    );
}

#[test]
fn heredoc_body_is_a_string_until_the_terminator() {
    let lines = doc("RUN <<EOF\necho hi\n# not a comment\nEOF\nFROM x");
    assert_eq!(of_kind(&lines[0], Keyword), ["RUN"]);
    assert_eq!(of_kind(&lines[0], Operator), ["<<"]);
    assert_eq!(lines[1], [(String, "echo hi")]);
    assert_eq!(lines[2], [(String, "# not a comment")]);
    assert_eq!(lines[3], [(Attribute, "EOF")]);
    assert_eq!(of_kind(&lines[4], Keyword), ["FROM"]);
}

#[test]
fn heredoc_variants_dash_quotes_and_empty_lines() {
    let lines = doc("COPY <<-\"EOT\" /dst\n\t\tbody\n\n\tEOT\nRUN x");
    assert_eq!(lines[1], [(String, "\t\tbody")]);
    assert!(lines[2].is_empty());
    assert_eq!(lines[3], [(Attribute, "\tEOT")]);
    assert_eq!(of_kind(&lines[4], Keyword), ["RUN"]);
    // Без `-` терминатор с отступом не закрывает heredoc.
    let lines = doc("RUN <<EOF\n\tEOF\nEOF\nRUN y");
    assert_eq!(lines[1], [(String, "\tEOF")]);
    assert_eq!(lines[2], [(Attribute, "EOF")]);
    assert_eq!(of_kind(&lines[3], Keyword), ["RUN"]);
}

#[test]
fn shift_operator_without_a_tag_is_not_a_heredoc() {
    let lines = doc("RUN echo $((1 << 2))\nFROM x");
    assert_eq!(of_kind(&lines[1], Keyword), ["FROM"]);
}

#[test]
fn crlf_continuation_matches_lf() {
    let lf = doc("RUN a \\\n  b");
    let crlf = doc("RUN a \\\r\n  b");
    assert_eq!(lf[0].len(), crlf[0].len());
}
