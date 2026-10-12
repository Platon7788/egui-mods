use crate::lang::state::AttrString;
use crate::lang::testutil::{lex, lex_doc, lex_from, of_kind};
use crate::lang::{Language, State};
use crate::token::TokenKind::{
    self, Attribute, CharLit, Comment, DocComment, Keyword, Lifetime, MacroCall, Number, Operator,
    Punctuation, String, TypeName,
};

fn rust(line: &str) -> Vec<(TokenKind, &str)> {
    lex(&Language::Rust, line)
}

fn kinds(line: &str, kind: TokenKind) -> Vec<&str> {
    of_kind(&rust(line), kind)
}

fn state_after(line: &str, state: State) -> State {
    lex_from(&Language::Rust, line, state).1
}

const STR: State = State::Quoted { quote: b'"' };
const RAW1: State = State::RawString { hashes: 1 };

#[test]
fn keywords_types_and_plain_identifiers() {
    let toks = rust("fn main() {");
    assert_eq!(toks[0], (Keyword, "fn"));
    assert!(
        !toks.iter().any(|t| t.1 == "main"),
        "обычный идентификатор без токена"
    );
    assert_eq!(kinds("gen fn g() {}", Keyword), ["gen", "fn"]);
    assert_eq!(kinds("union MyUnion {", Keyword), ["union"]);
    assert_eq!(kinds("type Foo = i32;", Keyword), ["type"]);
}

#[test]
fn primitive_and_capitalized_types() {
    assert_eq!(
        kinds(
            "let v: Vec<String> = Vec::new(); let n: u8 = 1; let z: Option<()> = None;",
            TypeName
        ),
        ["Vec", "String", "Vec", "u8", "Option", "None"]
    );
    // `never` — не тип.
    assert!(kinds("let x: never;", TypeName).is_empty());
    assert!(kinds("let usized;", TypeName).is_empty());
}

#[test]
fn strings_and_prefixes() {
    assert_eq!(
        kinds(r#"let s = "hello \"world\"";"#, String),
        [r#""hello \"world\"""#]
    );
    assert_eq!(kinds(r#"let s = c"hi";"#, String), [r#"c"hi""#]);
    assert_eq!(kinds(r##"let s = cr#"raw"#;"##, String), [r##"cr#"raw"#"##]);
    assert_eq!(kinds(r#"let b = b"bytes";"#, String), [r#"b"bytes""#]);
    assert_eq!(kinds(r##"let r = br#"raw"#;"##, String), [r##"br#"raw"#"##]);
    assert_eq!(
        kinds(r###"let s = r#"hello"#;"###, String),
        [r###"r#"hello"#"###]
    );
    assert_eq!(kinds(r#"let s = "no close"#, String), [r#""no close"#]);
}

#[test]
fn raw_identifiers_and_prefix_letters_are_not_eaten() {
    let toks = rust("let r#type = 1;");
    assert_eq!(of_kind(&toks, Keyword), ["let"]);
    assert!(rust("r#match").is_empty());
    assert!(
        rust("let b = 5; let c = 6; let r = 7;")
            .iter()
            .all(|t| t.0 != String)
    );
}

#[test]
fn char_literals_and_lifetimes() {
    for (input, want) in [
        ("'a'", "'a'"),
        ("'é'", "'é'"),
        ("'你'", "'你'"),
        ("'😀'", "'😀'"),
        (r"'\n'", r"'\n'"),
        (r"'\\'", r"'\\'"),
        (r"'\''", r"'\''"),
        (r"'\x41'", r"'\x41'"),
        (r"'\u{1F600}'", r"'\u{1F600}'"),
    ] {
        assert_eq!(kinds(input, CharLit), [want], "{input}");
    }
    assert_eq!(kinds("let c = b'A';", CharLit), ["b'A'"]);
    let toks = rust("fn foo<'a>(x: &'a T)");
    assert_eq!(of_kind(&toks, Lifetime), ["'a", "'a"]);
    assert!(of_kind(&toks, CharLit).is_empty());
    assert_eq!(kinds("'static", Lifetime), ["'static"]);
}

#[test]
fn comments_and_doc_comments() {
    assert_eq!(rust("/// outer")[0], (DocComment, "/// outer"));
    assert_eq!(rust("//! inner")[0], (DocComment, "//! inner"));
    assert_eq!(rust("// plain")[0].0, Comment);
    assert_eq!(rust("//// four")[0].0, Comment);
    assert_eq!(rust("/** doc */")[0].0, DocComment);
    assert_eq!(rust("/*! doc */")[0].0, DocComment);
    assert_eq!(rust("/* plain */")[0].0, Comment);
    assert_eq!(rust("/**/")[0].0, Comment);
    let toks = rust("let x = 5; // comment");
    assert_eq!(toks.last(), Some(&(Comment, "// comment")));
}

#[test]
fn triple_star_block_comment_is_not_a_doc_comment() {
    // rustc: `/***` — обычный комментарий, документация только `/**` + не `*`.
    assert_eq!(rust("/*** banner ***/")[0].0, Comment);
    assert_eq!(rust("/****/")[0].0, Comment);
    assert_eq!(rust("/** doc */")[0].0, DocComment);
    assert_eq!(rust("/**")[0].0, DocComment);
}

#[test]
fn block_comment_state() {
    assert_eq!(state_after("/* start", State::Code), State::BlockComment(1));
    let (toks, st) = lex_from(&Language::Rust, "middle */code", State::BlockComment(1));
    assert_eq!(st, State::Code);
    assert_eq!(toks[0], (Comment, "middle */"));
    assert_eq!(state_after("a /* mid */ b", State::Code), State::Code);
    assert_eq!(state_after("/* a /* b */ c */", State::Code), State::Code);
    assert_eq!(
        state_after("/* a /* b */", State::Code),
        State::BlockComment(1)
    );
    assert_eq!(
        state_after("/* outer /* inner", State::Code),
        State::BlockComment(2)
    );
    let (toks, still) = lex_from(&Language::Rust, "body */ rest", State::BlockComment(2));
    assert_eq!(toks, [(Comment, "body */ rest")]);
    assert_eq!(still, State::BlockComment(1));
    assert_eq!(
        state_after("code /* a /* b */", State::Code),
        State::BlockComment(1)
    );
}

#[test]
fn numbers() {
    assert_eq!(kinds("let x = 0xFF_u8;", Number), ["0xFF_u8"]);
    assert_eq!(
        kinds("1_000 3.14e-2f64 0b1010 1e5", Number),
        ["1_000", "3.14e-2f64", "0b1010", "1e5"]
    );
    assert_eq!(kinds("1..2", Number), ["1", "2"]);
    assert_eq!(kinds("1.max(2)", Number), ["1", "2"]);
}

#[test]
fn tuple_indices_are_integers_and_there_is_no_leading_dot_literal() {
    // `t.0.1` — два индекса, а не число `0.1`; в Rust нет литерала `.5`.
    assert_eq!(kinds("t.0.1", Number), ["0", "1"]);
    assert_eq!(kinds("x.0 + y.1", Number), ["0", "1"]);
    assert_eq!(kinds("t.0.1.2", Number), ["0", "1", "2"]);
    assert_eq!(kinds("a..0", Number), ["0"]);
    assert_eq!(kinds("let f = 0.5;", Number), ["0.5"]);
    assert_eq!(kinds("let f = .5;", Number), ["5"]);
}

#[test]
fn macros_attributes_operators() {
    assert_eq!(rust("println!(\"hi\");")[0], (MacroCall, "println!"));
    assert_eq!(rust("macro_rules! foo {")[0], (MacroCall, "macro_rules!"));
    let toks = rust("a != b");
    assert!(of_kind(&toks, MacroCall).is_empty());
    assert_eq!(of_kind(&toks, Operator), ["!="]);
    assert_eq!(rust("#[derive(Debug)]")[0].0, Attribute);
    assert_eq!(
        rust("#![allow(dead_code)]"),
        [(Attribute, "#![allow(dead_code)]")]
    );
    assert_eq!(
        kinds("a <<= 1 >>= 2 -> 3 => ..= ..", Operator),
        ["<<=", ">>=", "->", "=>", "..=", ".."]
    );
    assert_eq!(kinds("x?;", Punctuation), ["?", ";"]);
}

#[test]
fn attribute_delimiters_inside_literals_and_comments_do_not_leak() {
    for line in [
        r##"#[doc = "]"]"##,
        r##"#[doc = "[é]"]"##,
        r##"#[doc = r#"]"#]"##,
        r##"#[doc = br#"]"#]"##,
        r##"#[doc = cr#"]"#]"##,
        r##"#[example(']')]"##,
        r##"#[example(/* ] /* [ */ */ true)]"##,
    ] {
        let (toks, state) = lex_from(&Language::Rust, line, State::Code);
        assert_eq!(state, State::Code, "{line}");
        assert_eq!(toks, [(Attribute, line)], "{line}");
    }
}

#[test]
fn multiline_attribute_keeps_depth_and_inner_state() {
    let doc = "#[example(\n\n [1, 2], // ]\n /* nested /* ] */\n ] */ true\n )]\npub fn f() {}";
    let lines = lex_doc(&Language::Rust, doc);
    for line in &lines[..6] {
        assert!(line.iter().all(|t| t.0 == Attribute), "{line:?}");
    }
    assert_eq!(lines[6][0], (Keyword, "pub"));
    for (first, second) in [
        (r##"#[doc = "start"##, r##"end"] pub fn f() {}"##),
        (r##"#[doc = r#"start"##, r##"end"#] pub fn f() {}"##),
        ("#[example(/* start", "end */)] pub fn f() {}"),
    ] {
        let state = state_after(first, State::Code);
        assert_ne!(state, State::Code);
        let (toks, state) = lex_from(&Language::Rust, second, state);
        assert_eq!(state, State::Code);
        assert_eq!(toks[0].0, Attribute);
        assert_eq!(of_kind(&toks, Keyword), ["pub", "fn"]);
    }
    assert_eq!(
        state_after("#[a(\"x", State::Code),
        State::RustAttribute {
            depth: 1,
            comment_depth: 0,
            string: AttrString::Plain,
        }
    );
}

#[test]
fn multiline_string_states() {
    let (toks, st) = lex_from(&Language::Rust, r#"let s = "line one"#, State::Code);
    assert_eq!(st, STR);
    assert_eq!(toks.last(), Some(&(String, "\"line one")));
    let line2 = r#"line two"; let x = 1;"#;
    let (toks2, st2) = lex_from(&Language::Rust, line2, st);
    assert_eq!(st2, State::Code);
    assert_eq!(toks2[0], (String, r#"line two""#));
    assert_eq!(of_kind(&toks2, Keyword), ["let"]);
    assert_eq!(state_after(r#"let s = "a b \"#, State::Code), STR);
    let (toks, st) = lex_from(&Language::Rust, r#"esc \" still" end"#, STR);
    assert_eq!(st, State::Code);
    assert_eq!(toks[0], (String, r#"esc \" still""#));
    assert_eq!(state_after(r#"let b = b"bytes"#, State::Code), STR);
    assert_eq!(state_after(r#"let c = c"cstr"#, State::Code), STR);
    assert_eq!(lex_from(&Language::Rust, "", STR).1, STR);
    assert_eq!(
        lex_from(&Language::Rust, "// not a comment", STR).0[0].0,
        String
    );
}

#[test]
fn multiline_raw_string_carries_exact_hashes() {
    assert_eq!(
        state_after(r###"let s = r#"raw start"###, State::Code),
        RAW1
    );
    assert_eq!(state_after(r###"let r = br#"raw"###, State::Code), RAW1);
    assert_eq!(
        state_after(r#"still " open"#, RAW1),
        RAW1,
        "bare quote keeps it open"
    );
    let (toks, st) = lex_from(&Language::Rust, r##"done"# rest"##, RAW1);
    assert_eq!(st, State::Code);
    assert_eq!(toks[0], (String, r##"done"#"##));
    let open = format!("r{}\"", "#".repeat(300));
    let state = state_after(&open, State::Code);
    assert_eq!(state, State::RawString { hashes: 300 });
    assert_eq!(state_after(&format!("\"{}", "#".repeat(255)), state), state);
    assert_eq!(
        state_after(&format!("\"{}", "#".repeat(300)), state),
        State::Code
    );
}

#[test]
fn deep_nested_comments_keep_exact_depth() {
    let state = state_after(&"/*".repeat(65_536), State::Code);
    assert_eq!(state, State::BlockComment(65_536));
    let state = state_after(&"*/".repeat(65_535), state);
    assert_eq!(state, State::BlockComment(1));
    let (toks, state) = lex_from(&Language::Rust, "still comment */ let x = 1", state);
    assert_eq!(state, State::Code);
    assert_eq!(toks[0].0, Comment);
    assert_eq!(of_kind(&toks, Keyword), ["let"]);
}

#[test]
fn utf8_outside_literals_is_skipped_whole() {
    assert_eq!(kinds("let 你好 = 42; // 注释", Comment), ["// 注释"]);
    assert_eq!(kinds("let 你好 = 42;", Number), ["42"]);
}
