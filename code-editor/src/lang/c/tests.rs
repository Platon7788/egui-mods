use crate::lang::testutil::{lex, lex_doc, lex_from, of_kind};
use crate::lang::{Language, State};
use crate::token::TokenKind::{
    self, CharLit, Comment, Function, Keyword, Label, Number, Operator, Preprocessor, Punctuation,
    String, TypeName,
};

fn c(line: &str) -> Vec<(TokenKind, &str)> {
    lex(&Language::C, line)
}

fn kinds(line: &str, kind: TokenKind) -> Vec<&str> {
    of_kind(&c(line), kind)
}

fn state_after(line: &str, state: State) -> State {
    lex_from(&Language::C, line, state).1
}

const DQ: State = State::Quoted { quote: b'"' };
const DIRECTIVE: State = State::CDirective {
    block_comment: false,
};

#[test]
fn keywords_and_literals_words() {
    let line = "static inline int f(void) { if (x) return NULL; while (true) break; }";
    assert_eq!(
        kinds(line, Keyword),
        [
            "static", "inline", "if", "return", "NULL", "while", "true", "break"
        ]
    );
    assert_eq!(
        kinds(
            "_Static_assert(1, \"\"); _Thread_local _Noreturn restrict",
            Keyword
        ),
        ["_Static_assert", "_Thread_local", "_Noreturn", "restrict"]
    );
    // Обычный идентификатор и слово с общим префиксом — не ключевые.
    assert!(kinds("iffy returns nullx", Keyword).is_empty());
}

#[test]
fn types_standard_and_pseudocode_extensions() {
    assert_eq!(
        kinds(
            "unsigned long x; size_t n; uint8_t a; int64_t b; uintptr_t p;",
            TypeName
        ),
        [
            "unsigned",
            "long",
            "size_t",
            "uint8_t",
            "int64_t",
            "uintptr_t"
        ]
    );
    assert_eq!(
        kinds(
            "__int64 a; _DWORD *b; BYTE c; _QWORD d; _OWORD e; WORD f;",
            TypeName
        ),
        ["__int64", "_DWORD", "BYTE", "_QWORD", "_OWORD", "WORD"]
    );
    // `uint7_t`, `int_t` — обычные идентификаторы.
    assert!(kinds("uint7_t x; int_t y; uint128_t z;", TypeName).is_empty());
    assert_eq!(
        kinds(
            "int __fastcall f(int a1) __noreturn; __declspec(x) __cdecl",
            Keyword
        ),
        ["__fastcall", "__noreturn", "__declspec", "__cdecl"]
    );
}

#[test]
fn numbers_in_every_form() {
    for (line, want) in [
        ("x = 42;", "42"),
        ("x = 0x1F;", "0x1F"),
        ("x = 0XdeadBEEFULL;", "0XdeadBEEFULL"),
        ("x = 0b1010;", "0b1010"),
        ("x = 0777;", "0777"),
        ("x = 3.14;", "3.14"),
        ("x = 1e-9;", "1e-9"),
        ("x = .5f;", ".5f"),
        ("x = 2.5F;", "2.5F"),
        ("x = 1.;", "1."),
        ("x = 10ul;", "10ul"),
        ("x = 10LLU;", "10LLU"),
        ("x = 0x1p3;", "0x1p3"),
        ("x = 0x.8P-1;", "0x.8P-1"),
    ] {
        assert_eq!(kinds(line, Number), [want], "{line}");
    }
    // `0o` — не префикс в C; `a.b` — не число.
    assert_eq!(kinds("0o17", Number), ["0"]);
    assert!(kinds("s.field", Number).is_empty());
    assert_eq!(kinds("a[1].b", Number), ["1"]);
}

#[test]
fn strings_chars_and_prefixes() {
    assert_eq!(kinds(r#"s = "a\"b" "c";"#, String), [r#""a\"b""#, r#""c""#]);
    assert_eq!(
        kinds(r"c = 'a' + '\'' + '\n';", CharLit),
        ["'a'", r"'\''", r"'\n'"]
    );
    assert_eq!(
        kinds(r#"L"w" u"x" U"y" u8"z" L'c' u'd'"#, String),
        [r#"L"w""#, r#"u"x""#, r#"U"y""#, r#"u8"z""#]
    );
    assert_eq!(kinds(r"L'c' u'd'", CharLit), ["L'c'", "u'd'"]);
    // Идентификатор `L` без кавычки — не строка.
    assert!(kinds("L + u8x", String).is_empty());
    // Незакрытая строка без `\` — локальная ошибка строки.
    assert_eq!(state_after("s = \"open", State::Code), State::Code);
}

#[test]
fn comments_line_and_block() {
    let toks = c("x = 1; // tail");
    assert_eq!(of_kind(&toks, Comment), ["// tail"]);
    assert_eq!(
        c("/* a */ int /* b */ x"),
        [
            (Comment, "/* a */"),
            (TypeName, "int"),
            (Comment, "/* b */")
        ]
    );
    // Комментарии C не вкладываются.
    assert_eq!(
        c("/* a /* b */ int"),
        [(Comment, "/* a /* b */"), (TypeName, "int")]
    );
    // `//` внутри строки и `/*` внутри строки — не комментарии.
    assert!(kinds("s = \"// no /* no\";", Comment).is_empty());
}

#[test]
fn block_comment_spans_lines() {
    let doc = lex_doc(&Language::C, "int a; /* open\nstill\nend */ int b;");
    assert_eq!(
        doc[0],
        [(TypeName, "int"), (Punctuation, ";"), (Comment, "/* open")]
    );
    assert_eq!(doc[1], [(Comment, "still")]);
    assert_eq!(
        doc[2],
        [(Comment, "end */"), (TypeName, "int"), (Punctuation, ";")]
    );
    assert_eq!(state_after("/* open", State::Code), State::BlockComment(1));
    assert_eq!(state_after("end */", State::BlockComment(1)), State::Code);
}

#[test]
fn line_comment_continues_with_backslash() {
    assert_eq!(state_after("// a \\", State::Code), State::CLineComment);
    assert_eq!(c("next int"), [(TypeName, "int")]);
    let (toks, next) = lex_from(&Language::C, "still comment int", State::CLineComment);
    assert_eq!(toks, [(Comment, "still comment int")]);
    assert_eq!(next, State::Code);
    assert_eq!(
        state_after("more \\", State::CLineComment),
        State::CLineComment
    );
    // Два `\` подряд — не продолжение.
    assert_eq!(state_after("// a \\\\", State::Code), State::Code);
}

#[test]
fn string_continues_with_backslash() {
    let doc = lex_doc(&Language::C, "s = \"ab\\\ncd\" + 1;");
    assert_eq!(doc[0].last(), Some(&(String, "\"ab\\")));
    assert_eq!(
        doc[1],
        [
            (String, "cd\""),
            (Operator, "+"),
            (Number, "1"),
            (Punctuation, ";")
        ]
    );
    assert_eq!(state_after("s = \"ab\\", State::Code), DQ);
    assert_eq!(state_after("cd\\", DQ), DQ);
    assert_eq!(state_after("cd\"", DQ), State::Code);
    // Продолжение, не закрытое и без `\` — возврат в `Code`.
    assert_eq!(state_after("cd", DQ), State::Code);
    // Символ с `\` в конце продолжается тем же состоянием с `'`.
    assert_eq!(
        state_after("c = '\\", State::Code),
        State::Quoted { quote: b'\'' }
    );
}

#[test]
fn preprocessor_directive_name_and_include() {
    let toks = c("#include <stdio.h>");
    assert_eq!(toks, [(Preprocessor, "#include"), (String, "<stdio.h>")]);
    let toks = c("  #  include \"a.h\" // c");
    assert_eq!(
        toks,
        [
            (Preprocessor, "#  include"),
            (String, "\"a.h\""),
            (Comment, "// c")
        ]
    );
    assert_eq!(
        c("#pragma once"),
        [(Preprocessor, "#pragma"), (Preprocessor, "once")]
    );
    assert_eq!(c("#endif"), [(Preprocessor, "#endif")]);
    assert_eq!(c("#"), [(Preprocessor, "#")]);
    // `#` не первым — не директива.
    assert_eq!(kinds("x = 1 # 2", Preprocessor).len(), 0);
}

#[test]
fn directive_body_is_c_without_classes_as_preprocessor() {
    let toks = c("#define MAX(a, b) ((a) > (b) ? (a) : (b)) /* m */");
    assert_eq!(toks[0], (Preprocessor, "#define"));
    assert_eq!(toks[1], (Function, "MAX"));
    assert_eq!(*toks.last().unwrap(), (Comment, "/* m */"));
    assert!(
        toks.iter()
            .any(|t| t.0 == Preprocessor && t.1.contains('?'))
    );
    let toks = c("#define N 0x10 \"s\" int");
    assert_eq!(
        toks,
        [
            (Preprocessor, "#define"),
            (Preprocessor, "N"),
            (Number, "0x10"),
            (String, "\"s\""),
            (TypeName, "int"),
        ]
    );
    // В директиве нет меток, `FOO:` — не метка.
    assert!(kinds("#error FOO: bar", Label).is_empty());
}

#[test]
fn directive_continues_with_backslash() {
    assert_eq!(state_after("#define A \\", State::Code), DIRECTIVE);
    let (toks, next) = lex_from(&Language::C, "  x + 1 \\", DIRECTIVE);
    assert_eq!(
        toks,
        [(Preprocessor, "x +"), (Number, "1"), (Preprocessor, "\\")]
    );
    assert_eq!(next, DIRECTIVE);
    let (toks, next) = lex_from(&Language::C, "  y 2", DIRECTIVE);
    assert_eq!(toks, [(Preprocessor, "y"), (Number, "2")]);
    assert_eq!(next, State::Code);
    // После директивы обычный код: метка снова распознаётся.
    assert_eq!(
        lex_from(&Language::C, "end:", State::Code).0,
        [(Label, "end"), (Operator, ":")]
    );
}

#[test]
fn block_comment_inside_directive() {
    assert_eq!(
        state_after("#define A /* open", State::Code),
        State::CDirective {
            block_comment: true
        }
    );
    let open = State::CDirective {
        block_comment: true,
    };
    assert_eq!(state_after("still", open), open);
    // После `*/` директива ещё идёт; без `\` — конец.
    let (toks, next) = lex_from(&Language::C, "end */ x 1", open);
    assert_eq!(
        toks,
        [(Comment, "end */"), (Preprocessor, "x"), (Number, "1")]
    );
    assert_eq!(next, State::Code);
    assert_eq!(state_after("end */ \\", open), DIRECTIVE);
}

#[test]
fn line_comment_in_directive_continues_as_comment() {
    assert_eq!(
        state_after("#define A // c \\", State::Code),
        State::CLineComment
    );
    assert_eq!(state_after("#define A // c", State::Code), State::Code);
}

#[test]
fn function_heuristic() {
    assert_eq!(
        kinds("x = foo(1) + bar (2) + baz;", Function),
        ["foo", "bar"]
    );
    // Ключевые слова и типы перед скобкой — не функции.
    assert!(
        kinds(
            "if (x) sizeof(int) while (y) return (z); int (*p)(void);",
            Function
        )
        .is_empty()
    );
    assert_eq!(kinds("(*fn)(x); a->cb(x);", Function), ["cb"]);
    // Без скобки — не функция.
    assert!(kinds("foo + bar", Function).is_empty());
}

#[test]
fn labels_by_goto_and_line_start() {
    assert_eq!(kinds("goto LABEL_12;", Label), ["LABEL_12"]);
    assert_eq!(kinds("  goto   done ;", Label), ["done"]);
    assert_eq!(kinds("LABEL_12:", Label), ["LABEL_12"]);
    assert_eq!(kinds("  out : return;", Label), ["out"]);
    // Не метки: case/default, `::`, тернарное в середине, поле битов, goto без имени.
    assert!(kinds("case 1:", Label).is_empty());
    assert!(kinds("default:", Label).is_empty());
    assert!(kinds("x ? a : b;", Label).is_empty());
    assert!(kinds("unsigned flags : 3;", Label).is_empty());
    assert!(kinds("A::B", Label).is_empty());
    assert!(kinds("x = 1; end:", Label).is_empty());
    assert!(kinds("goto;", Label).is_empty());
    // Строка, начатая продолжением комментария, меткой не начинается.
    let (toks, _) = lex_from(&Language::C, "*/ out:", State::BlockComment(1));
    assert!(!toks.iter().any(|t| t.0 == Label));
}

#[test]
fn operators_and_punctuation() {
    let toks = c("a->b <<= c ... d++ -- e == f && g ? h : i; p.q");
    assert_eq!(
        of_kind(&toks, Operator),
        ["->", "<<=", "...", "++", "--", "==", "&&", "?", ":", "."]
    );
    assert_eq!(
        of_kind(&c("f(a[1], {2});"), Punctuation),
        ["(", "[", "]", ",", "{", "}", ")", ";"]
    );
}

#[test]
fn unicode_identifiers_and_symbols_keep_char_boundaries() {
    // Unicode-идентификатор — как обычный: перед `(` он функция.
    assert_eq!(kinds("имя(1) + 世界(2)", Function), ["имя", "世界"]);
    for line in [
        "é = '🙂'; \"世界\" /* é */ // ü",
        "#define Ü é",
        "x = 1 @ 🙂 $",
    ] {
        for t in crate::lang::testutil::tokenize_line(line, &Language::C, State::Code).0 {
            assert!(line.is_char_boundary(t.start) && line.is_char_boundary(t.start + t.len));
        }
    }
}

#[test]
fn crlf_equals_lf_per_line_and_state() {
    let samples = [
        "#define A \\",
        "// c \\",
        "s = \"a\\",
        "/* open",
        "x = foo(1);",
        "end:",
        "",
    ];
    let states = [
        State::Code,
        State::BlockComment(1),
        State::CLineComment,
        DIRECTIVE,
        State::CDirective {
            block_comment: true,
        },
        DQ,
    ];
    for state in states {
        for line in samples {
            let crlf_line = format!("{line}\r");
            let lf = crate::lang::testutil::tokenize_line(line, &Language::C, state);
            let crlf = crate::lang::testutil::tokenize_line(&crlf_line, &Language::C, state);
            assert_eq!(lf, crlf, "{state:?} {line:?}");
        }
    }
}

#[test]
fn foreign_quote_state_is_ignored() {
    // `Quoted` с чужой кавычкой (SQL) не должен ломать лексер C.
    let (toks, next) = lex_from(&Language::C, "x = 1;", State::Quoted { quote: b'`' });
    assert_eq!(toks, c("x = 1;"));
    assert_eq!(next, State::Code);
}

#[test]
fn realistic_pseudocode_snippet() {
    let src = "\
__int64 __fastcall sub_140001000(_QWORD *a1, unsigned int a2)
{
  int v3; // eax
  if ( a2 > 0x10 )
    goto LABEL_7;
  v3 = sub_140002000(a1, \"name\", 0i64);
LABEL_7:
  return (unsigned __int8)v3;
}";
    let doc = lex_doc(&Language::C, src);
    assert_eq!(of_kind(&doc[0], Function), ["sub_140001000"]);
    assert_eq!(of_kind(&doc[3], Number), ["0x10"]);
    assert_eq!(of_kind(&doc[4], Label), ["LABEL_7"]);
    assert_eq!(of_kind(&doc[5], Function), ["sub_140002000"]);
    assert_eq!(of_kind(&doc[6], Label), ["LABEL_7"]);
    assert_eq!(of_kind(&doc[2], Comment), ["// eax"]);
}
