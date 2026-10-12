use crate::lang::testutil::lex_from;
use crate::lang::testutil::{lex, lex_doc, of_kind};
use crate::lang::{Language, State};
use crate::token::TokenKind::{
    self, Attribute, Comment, Identifier, Keyword, Number, Operator, Punctuation, String,
};

fn toml(line: &str) -> Vec<(TokenKind, &str)> {
    lex(&Language::Toml, line)
}

fn lits(line: &str, kind: TokenKind) -> Vec<&str> {
    of_kind(&toml(line), kind)
}

#[test]
fn section_headers() {
    assert_eq!(lits("[package]", Attribute), ["[package]"]);
    assert_eq!(lits("[[a.b.c]]", Attribute), ["[[a.b.c]]"]);
    assert_eq!(lits("  [ spaced ] # tail", Attribute), ["[ spaced ]"]);
    assert_eq!(lits("[a] # tail", Comment), ["# tail"]);
}

#[test]
fn quoted_brackets_in_table_headers_do_not_change_depth() {
    // Раньше `]` внутри кавычек закрывал заголовок раньше времени.
    assert_eq!(lits(r#"["a]b"]"#, Attribute), [r#"["a]b"]"#]);
    assert_eq!(lits(r#"[x."a]]b".y]"#, Attribute), [r#"[x."a]]b".y]"#]);
    assert_eq!(lits("[['a[b']]", Attribute), ["[['a[b']]"]);
    assert_eq!(lits(r#"["a\"]b"] # c"#, Attribute), [r#"["a\"]b"]"#]);
    assert_eq!(lits(r#"["a]b"] # c"#, Comment), ["# c"]);
}

#[test]
fn inline_array_value_is_not_a_section_header() {
    let line = r#"members = ["crate", "app"]"#;
    assert_eq!(lits(line, Punctuation), ["[", ",", "]"]);
    assert_eq!(lits(line, Attribute), ["members"]);
    assert_eq!(lits(line, String), ["\"crate\"", "\"app\""]);
}

#[test]
fn keys_and_values() {
    assert_eq!(lits("name = \"hello\"", Attribute), ["name"]);
    assert_eq!(lits("name = \"hello\"", String), ["\"hello\""]);
    assert_eq!(lits("my-key = 42", Attribute), ["my-key"]);
    assert!(lits("color = red", Identifier).is_empty());
    assert_eq!(lits("enabled = true", Keyword), ["true"]);
}

#[test]
fn numeric_and_keyword_bare_keys_are_keys() {
    // Раньше `1234 = x` подсвечивалось как число, `true = 1` как ключевое слово.
    assert_eq!(lits("1234 = \"x\"", Attribute), ["1234"]);
    assert!(lits("1234 = \"x\"", Number).is_empty());
    assert_eq!(lits("a.1.b = 1", Attribute), ["a", "1", "b"]);
    assert_eq!(lits("true = 1", Attribute), ["true"]);
    assert_eq!(lits("2024-01-01 = 1", Attribute), ["2024-01-01"]);
    assert_eq!(lits("x = 1234", Number), ["1234"]);
    assert_eq!(lits("x = {1 = 2}", Attribute), ["x", "1"]);
}

#[test]
fn literal_string_no_escape() {
    assert_eq!(lits(r"p = 'C:\t'", String), [r"'C:\t'"]);
    assert_eq!(lits(r#"p = "a\"b""#, String), [r#""a\"b""#]);
}

#[test]
fn comment() {
    assert_eq!(toml("# comment"), [(Comment, "# comment")]);
    assert_eq!(lits("a = \"#not\" # yes", Comment), ["# yes"]);
}

#[test]
fn numbers_radix_signs_underscores() {
    for (line, want) in [
        ("x = -0xFF", "-0xFF"),
        ("x = +0xDEAD_BEEF", "+0xDEAD_BEEF"),
        ("x = +0b1010", "+0b1010"),
        ("x = -0o755", "-0o755"),
        ("a = 1_000_000", "1_000_000"),
        ("a = 1.5e10", "1.5e10"),
        ("a = -42", "-42"),
    ] {
        assert_eq!(lits(line, Number), [want], "{line}");
    }
}

#[test]
fn multiline_triple_strings() {
    let (t1, s1) = lex_from(&Language::Toml, "x = \"\"\"start", State::Code);
    assert_eq!(s1, State::Triple { quote: b'"' });
    assert_eq!(t1.last(), Some(&(String, "\"\"\"start")));
    let lines = lex_doc(
        &Language::Toml,
        "x = \"\"\"start\nmiddle\n\nend\"\"\"\nafter = 1",
    );
    assert_eq!(lines[1], [(String, "middle")]);
    assert!(lines[2].is_empty());
    assert_eq!(lines[3], [(String, "end\"\"\"")]);
    assert_eq!(of_kind(&lines[4], Attribute), ["after"]);

    let lines = lex_doc(&Language::Toml, "y = '''C:\\raw\\\ndone'''\nz = 1");
    assert_eq!(lines[1], [(String, "done'''")]);
    assert_eq!(of_kind(&lines[2], Attribute), ["z"]);
}

#[test]
fn escaped_quotes_do_not_close_a_basic_triple_string() {
    let lines = lex_doc(&Language::Toml, "x = \"\"\"a\\\"\"\"\nstill\"\"\"");
    assert_eq!(lines[1], [(String, "still\"\"\"")]);
    // В literal-строке обратный слэш не экранирует.
    let lines = lex_doc(&Language::Toml, "x = '''a\\'''\nb = 1");
    assert_eq!(of_kind(&lines[1], Attribute), ["b"]);
}

#[test]
fn single_line_triple_closes_immediately() {
    let (_, state) = lex_from(&Language::Toml, "x = \"\"\"y\"\"\"", State::Code);
    assert_eq!(state, State::Code);
    assert_eq!(lits("x = \"\"\"y\"\"\"", String), ["\"\"\"y\"\"\""]);
}

#[test]
fn up_to_two_quotes_before_the_closing_delimiter_are_content() {
    // TOML: `"""x""""` — строка `x"`, закрывающая тройка — последние три.
    for body in ["x\"", "x\"\""] {
        let line = format!("a = \"\"\"{body}\"\"\" # c");
        let (toks, state) = lex_from(&Language::Toml, &line, State::Code);
        assert_eq!(state, State::Code, "{line}");
        assert_eq!(
            of_kind(&toks, String),
            [format!("\"\"\"{body}\"\"\"")],
            "{line}"
        );
        assert_eq!(of_kind(&toks, Comment), ["# c"], "{line}");
    }
    let (toks, state) = lex_from(&Language::Toml, "a = '''x'''' # c", State::Code);
    assert_eq!(state, State::Code);
    assert_eq!(of_kind(&toks, String), ["'''x''''"]);
    // На следующей строке то же правило.
    let lines = lex_doc(&Language::Toml, "a = \"\"\"\nx\"\"\"\" # c\nb = 1");
    assert_eq!(lines[1], [(String, "x\"\"\"\""), (Comment, "# c")]);
    assert_eq!(of_kind(&lines[2], Attribute), ["b"]);
}

#[test]
fn datetimes_are_numbers() {
    for (line, want) in [
        ("d = 2024-01-01", "2024-01-01"),
        ("t = 07:32:00", "07:32:00"),
        ("t = 07:32:00.999", "07:32:00.999"),
        ("dt = 2024-01-01T07:32:00", "2024-01-01T07:32:00"),
        ("dt = 2024-01-01T07:32:00Z", "2024-01-01T07:32:00Z"),
        ("z = 2024-01-01T07:32:00+07:00", "2024-01-01T07:32:00+07:00"),
        ("s = 2024-01-01 07:32:00", "2024-01-01 07:32:00"),
    ] {
        assert_eq!(lits(line, Number), [want], "{line}");
    }
}

#[test]
fn dotted_key_every_segment_is_attribute() {
    assert_eq!(lits("a.b.c = 1", Attribute), ["a", "b", "c"]);
    assert_eq!(lits("a.b.c = 1", Punctuation), [".", "."]);
    assert_eq!(lits(r#""q key" = 1"#, Attribute), [r#""q key""#]);
    assert_eq!(lits("'lit key' = 1", Attribute), ["'lit key'"]);
    assert_eq!(lits(r#"a."b".c = 1"#, Attribute), ["a", r#""b""#, "c"]);
    assert_eq!(lits(r#"x = "not a key""#, String), [r#""not a key""#]);
}

#[test]
fn special_floats_are_numbers() {
    for (line, want) in [
        ("x = inf", "inf"),
        ("x = +inf", "+inf"),
        ("x = -inf", "-inf"),
        ("x = nan", "nan"),
        ("x = +nan", "+nan"),
        ("x = -nan", "-nan"),
    ] {
        assert_eq!(lits(line, Number), [want], "{line}");
    }
}

#[test]
fn equals_is_an_operator() {
    assert_eq!(lits("a = 1", Operator), ["="]);
}
