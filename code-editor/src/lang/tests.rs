//! Сквозные проверки всех встроенных языков: диспетчеризация, инварианты
//! диапазонов, детерминизм и равенство LF/CRLF. Тесты отдельного языка лежат
//! рядом с его кодом.
use super::state::{AttrString, RawElement, Tag};
use super::testutil::tokenize_line;
use super::*;
use std::sync::Arc;

#[test]
fn empty_line_has_no_tokens_in_every_builtin_language() {
    for lang in Language::builtins() {
        let (toks, state) = tokenize_line("", lang, State::Code);
        assert!(toks.is_empty(), "{lang:?}: {toks:?}");
        assert_eq!(state, State::Code, "{lang:?}");
    }
}

#[test]
fn plain_text_emits_no_tokens() {
    let (toks, state) = tokenize_line("hello world", &Language::None, State::Code);
    assert!(toks.is_empty());
    assert_eq!(state, State::Code);
}

#[test]
fn builtin_names_are_stable_and_agree_with_definitions() {
    for (lang, name) in [
        (Language::None, "Plain Text"),
        (Language::Rust, "Rust"),
        (Language::C, "C"),
        (Language::Lua, "Lua"),
        (Language::Ron, "RON"),
        (Language::Rhai, "Rhai"),
        (Language::Toml, "TOML"),
        (Language::Json, "JSON"),
        (Language::Yaml, "YAML"),
        (Language::Xml, "XML"),
        (Language::Hex, "Hex"),
        (Language::Asm, "Assembly"),
        (Language::Sql, "SQL"),
        (Language::Diff, "Diff"),
        (Language::Ini, "INI"),
        (Language::Dockerfile, "Dockerfile"),
        (Language::Markdown, "Markdown"),
    ] {
        assert_eq!(lang.name(), name);
        assert_eq!(definition(&lang).name(), name);
    }
}

#[test]
fn builtins_are_unique_and_exclude_custom() {
    let all = Language::builtins();
    assert_eq!(all.len(), 17);
    for (i, a) in all.iter().enumerate() {
        assert!(!matches!(a, Language::Custom(_)));
        for b in &all[i + 1..] {
            assert_ne!(a, b);
        }
    }
}

struct Dummy;
impl SyntaxDefinition for Dummy {
    fn name(&self) -> &str {
        "Dummy"
    }
    fn tokenize_line(&self, _line: &str, state: LineState) -> (Vec<Token>, LineState) {
        (Vec::new(), state)
    }
}

#[test]
fn language_equality_is_by_variant_and_custom_identity() {
    let a = Language::Custom(Arc::new(Dummy));
    let b = Language::Custom(Arc::new(Dummy));
    assert_eq!(a, a.clone());
    assert_ne!(a, b);
    assert_ne!(a, Language::None);
    assert_eq!(Language::Rust, Language::Rust);
    assert_ne!(Language::Rust, Language::Rhai);
    assert_eq!(format!("{:?}", Language::Sql), "Language::Sql");
    assert_eq!(format!("{a:?}"), "Language::Custom(\"Dummy\")");
    assert_eq!(a.name(), "Dummy");
}

#[test]
fn custom_and_unknown_states_are_treated_as_code_by_builtins() {
    for lang in Language::builtins() {
        let a = definition(lang).tokenize_line("x = 1", LineState::Code);
        let b = definition(lang).tokenize_line("x = 1", LineState::Custom(7));
        assert_eq!(a, b, "{lang:?}");
    }
}

#[test]
fn from_extension_mapping() {
    assert_eq!(Language::from_extension("rs"), Some(Language::Rust));
    assert_eq!(Language::from_extension(".RS"), Some(Language::Rust));
    assert_eq!(Language::from_extension("c"), Some(Language::C));
    assert_eq!(Language::from_extension("H"), Some(Language::C));
    assert_eq!(Language::from_extension(".h"), Some(Language::C));
    assert_eq!(Language::from_path("src/main.c"), Some(Language::C));
    assert_eq!(Language::from_path("include/a.H"), Some(Language::C));
    assert_eq!(Language::from_extension("toml"), Some(Language::Toml));
    assert_eq!(Language::from_extension("jsonc"), Some(Language::Json));
    assert_eq!(Language::from_extension("json5"), Some(Language::Json));
    assert_eq!(Language::from_extension("nasm"), Some(Language::Asm));
    assert_eq!(Language::from_extension("yml"), Some(Language::Yaml));
    assert_eq!(Language::from_extension("HTML"), Some(Language::Xml));
    assert_eq!(Language::from_extension("asm"), Some(Language::Asm));
    assert_eq!(Language::from_extension("sql"), Some(Language::Sql));
    assert_eq!(Language::from_extension("patch"), Some(Language::Diff));
    assert_eq!(Language::from_extension("diff"), Some(Language::Diff));
    assert_eq!(Language::from_extension("cfg"), Some(Language::Ini));
    assert_eq!(Language::from_extension("conf"), Some(Language::Ini));
    assert_eq!(Language::from_extension("properties"), Some(Language::Ini));
    assert_eq!(
        Language::from_extension("editorconfig"),
        Some(Language::Ini)
    );
    assert_eq!(Language::from_extension("desktop"), Some(Language::Ini));
    assert_eq!(
        Language::from_extension("dockerfile"),
        Some(Language::Dockerfile)
    );
    assert_eq!(Language::from_extension("txt"), None);
    assert_eq!(Language::from_extension("xyz"), None);
}

#[test]
fn from_path_detection() {
    assert_eq!(Language::from_path("src/main.rs"), Some(Language::Rust));
    assert_eq!(
        Language::from_path("C:\\proj\\schema.SQL"),
        Some(Language::Sql)
    );
    for dockerfile in [
        "Dockerfile",
        "docker/Dockerfile",
        "Dockerfile.dev",
        "docker/Dockerfile.prod",
        "build.dockerfile",
    ] {
        assert_eq!(
            Language::from_path(dockerfile),
            Some(Language::Dockerfile),
            "{dockerfile}"
        );
    }
    assert_eq!(Language::from_path("README"), None);
    assert_eq!(Language::from_path("notes.txt"), None);
}

/// Строки, на которых лексеры обязаны не паниковать и отдавать корректные диапазоны.
const SAMPLES: &[&str] = &[
    "",
    " ",
    "\t\t",
    "/* unterminated",
    "*/ stray close",
    "\"unterminated string",
    "'unterminated char",
    "r#\"unterminated raw",
    "你好世界 — 多字节",
    "😀😀😀",
    "0x 0b 0o 1_2_3 1.2e+3 .5 1..2 1..=3",
    "#![attr(unclosed",
    "<!-- xml unclosed",
    "<![CDATA[ unclosed",
    "/*",
    "x /*",
    "<!--",
    "<![CDATA[",
    "<?",
    "key: value # comment",
    "DE AD BE EF GG",
    "&amp; <b>x</b>",
    "let x = b'\\x41'; // mix",
    "\\\\\\ stray backslashes",
    ":::,,,...===!!!",
    "a = \"\"\"triple basic open",
    "b = '''triple literal open",
    "s = r#\"raw open no close",
    "key: |",
    "block: >-",
    "```rust",
    "~~~",
    "<script>var x = 1 < 2;",
    "<style>.a { color: red }",
    "`backtick ${world",
    "text with ]]> stray close",
    "close triple \"\"\" here",
    "end raw \"# here",
    "fence close ```",
    "path = C:\\dir\\",
    "RUN apt-get update \\",
    "@@ -1,2 +1,2 @@",
    "$$ body $$ and $tag$ x",
    "x = 'multi",
    "<?xml version=\"1.0\"",
    "<!DOCTYPE html [",
    "--[==[ long",
    "]==] after",
    "#define A(x) \\",
    "#include <a.h> /* open",
    "// comment \\",
    "s = L\"wide \\",
    "c = u8'\\'",
    "out: goto out; 0x1p-3 0o7 ... <<= ->",
];

fn states() -> Vec<State> {
    vec![
        State::Code,
        State::BlockComment(1),
        State::BlockComment(3),
        State::BlockComment(70_000),
        State::RawString { hashes: 300 },
        State::RawString { hashes: 0 },
        State::RustAttribute {
            depth: 2,
            comment_depth: 1,
            string: AttrString::Raw(2),
        },
        State::RustAttribute {
            depth: usize::MAX,
            comment_depth: usize::MAX,
            string: AttrString::Plain,
        },
        State::Quoted { quote: b'`' },
        State::Fenced {
            fence: b'`',
            count: 3,
        },
        State::Fenced {
            fence: 0xC3,
            count: 1,
        },
        State::Fenced {
            fence: b'~',
            count: 4,
        },
        State::XmlRaw { style: false },
        State::XmlRaw { style: true },
        State::XmlCdata,
        State::XmlPi,
        State::XmlDoctype { depth: 2 },
        State::XmlTag {
            quote: b'"',
            value: true,
            raw: RawElement::Script,
        },
        State::YamlBlock { indent: 0 },
        State::YamlBlock { indent: 4 },
        State::YamlBlockPending { minimum: 2 },
        State::RhaiTemplate {
            packed: u64::MAX,
            depth: usize::MAX,
            comment_depth: usize::MAX,
        },
        State::LuaLong {
            equals: 1,
            comment: true,
        },
        State::LuaShort {
            quote: b'"',
            skip_ws: true,
        },
        State::Quoted { quote: b'\'' },
        State::Quoted { quote: b'"' },
        State::CLineComment,
        State::CDirective {
            block_comment: false,
        },
        State::CDirective {
            block_comment: true,
        },
        State::Continuation,
        State::Triple { quote: b'"' },
        State::Triple { quote: b'\'' },
        State::Dollar {
            tag: Tag::new(b"body").unwrap(),
        },
        State::DiffHunk { old: 2, new: 3 },
        State::DiffHunk { old: 0, new: 0 },
        State::DockerCont {
            quote: 0,
            from: false,
        },
        State::DockerCont {
            quote: b'"',
            from: true,
        },
        State::DockerHeredoc {
            tag: Tag::new(b"EOF").unwrap(),
            strip_tabs: true,
        },
    ]
}

fn assert_valid(tokens: &[Token], line: &str, context: &str) {
    let mut end = 0;
    for token in tokens {
        let stop = token.start.checked_add(token.len).expect("no overflow");
        assert!(
            token.len > 0
                && token.start >= end
                && stop <= line.len()
                && line.is_char_boundary(token.start)
                && line.is_char_boundary(stop),
            "{context}: {token:?} on {line:?}"
        );
        end = stop;
    }
}

#[test]
fn ranges_are_ordered_non_overlapping_on_char_boundaries_in_all_states() {
    for lang in Language::builtins() {
        for state in states() {
            for line in SAMPLES {
                let (tokens, _) = tokenize_line(line, lang, state);
                assert_valid(&tokens, line, &format!("{lang:?} {state:?}"));
            }
        }
    }
}

#[test]
fn output_depends_only_on_line_and_input_state() {
    // Кеш редактора повторно использует строки: два вызова и «свежая»
    // токенизация документа с перенесённым состоянием дают один результат.
    for lang in Language::builtins() {
        for state in states() {
            for line in SAMPLES {
                let first = tokenize_line(line, lang, state);
                // Прогрев «чужими» строками не должен менять результат.
                for other in SAMPLES.iter().take(5) {
                    let _ = tokenize_line(other, lang, State::Code);
                }
                assert_eq!(first, tokenize_line(line, lang, state), "{lang:?} {line:?}");
            }
        }
    }
}

#[test]
fn cached_document_pass_equals_fresh_per_line_pass() {
    for lang in Language::builtins() {
        let mut inputs = Vec::new();
        let mut state = State::Code;
        let mut carried = Vec::new();
        for line in SAMPLES {
            inputs.push(state);
            let (tokens, next) = tokenize_line(line, lang, state);
            carried.push(tokens);
            state = next;
        }
        for (i, line) in SAMPLES.iter().enumerate() {
            let (fresh, _) = tokenize_line(line, lang, inputs[i]);
            assert_eq!(fresh, carried[i], "{lang:?} line {i}");
        }
    }
}

#[test]
fn trailing_cr_equals_lf_for_every_language_and_state() {
    for lang in Language::builtins() {
        for state in states() {
            for line in SAMPLES {
                let crlf = format!("{line}\r");
                let (lf_tokens, lf_next) = tokenize_line(line, lang, state);
                let (crlf_tokens, crlf_next) = tokenize_line(&crlf, lang, state);
                assert_eq!(lf_tokens, crlf_tokens, "{lang:?} {state:?} {line:?}");
                assert_eq!(lf_next, crlf_next, "{lang:?} {state:?} {line:?}");
            }
        }
    }
}

#[test]
fn languages_without_block_comments_do_not_carry_them() {
    for lang in [
        Language::Toml,
        Language::Yaml,
        Language::Hex,
        Language::Diff,
    ] {
        for line in ["/* not a comment here */", "x */", "/* x"] {
            let (_, carry) = tokenize_line(line, &lang, State::Code);
            assert_eq!(carry, State::Code, "{lang:?} carried block-comment state");
        }
    }
}

#[test]
fn languages_with_block_comments_carry_unterminated_ones() {
    for lang in [
        Language::Rust,
        Language::C,
        Language::Ron,
        Language::Rhai,
        Language::Json,
        Language::Sql,
        Language::Asm,
    ] {
        let (_, carry) = tokenize_line("x /* open", &lang, State::Code);
        assert_ne!(carry, State::Code, "{lang:?} lost an open block comment");
        let (_, closed) = tokenize_line("still */ y", &lang, carry);
        assert_eq!(closed, State::Code, "{lang:?}");
    }
}
