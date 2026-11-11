//! Публичные инварианты встроенных лексеров: корректные диапазоны на
//! произвольном UTF-8, детерминизм (результат зависит только от строки и
//! входного состояния) и равенство LF/CRLF. Внутренние состояния проверяются
//! в `src/lang/invariants.rs`.

use code_editor::{Language, LineState, lang::tokenize_line, token::Token};

const FRAGMENTS: &[&str] = &[
    "",
    "Привет",
    "世界",
    "🙂",
    "\u{301}",
    "\r",
    "\t",
    "\0",
    " ",
    "/*",
    "*/",
    "//",
    "<!--",
    "-->",
    "<script>",
    "</script>",
    "r###\"",
    "\"###",
    "\"",
    "'",
    "\\",
    "```",
    "#",
    ":",
    "&",
    "123",
    "0xFF",
    "00",
    "---",
    "{",
    "}",
    "(",
    ")",
    "=",
    "é",
    "[==[",
    "]==]",
    "--[=[",
    "\\z",
    "#include <",
    "#define A \\",
    "// \\",
    "L\"",
    "goto",
    "...",
    "$$",
    "<<EOF",
    "@@ -1 +1 @@",
    "<?",
    "<![CDATA[",
    "]]>",
    "*",
    "_",
    "~~",
    "|",
    "`",
];

fn check(line: &str, language: &Language, state: LineState) -> LineState {
    let (tokens, next) = tokenize_line(line, language, state);
    valid(line, &tokens, language);
    next
}

fn valid(line: &str, tokens: &[Token], language: &Language) {
    let mut end = 0;
    for token in tokens {
        let stop = token
            .start
            .checked_add(token.len)
            .expect("без переполнения");
        assert!(
            token.len > 0
                && token.start >= end
                && stop <= line.len()
                && line.is_char_boundary(token.start)
                && line.is_char_boundary(stop),
            "{language:?}: {line:?}: {token:?}"
        );
        end = stop;
    }
}

fn lines(seed: &mut u64, count: usize) -> Vec<String> {
    (0..count)
        .map(|case| {
            let mut line = String::new();
            for _ in 0..case % 40 {
                *seed ^= *seed << 13;
                *seed ^= *seed >> 7;
                *seed ^= *seed << 17;
                let pick = *seed % u64::try_from(FRAGMENTS.len()).unwrap_or(1);
                line.push_str(FRAGMENTS[usize::try_from(pick).unwrap_or(0)]);
            }
            line
        })
        .collect()
}

#[test]
fn builtin_lexers_keep_valid_ranges_on_malformed_and_mixed_input() {
    let mut seed = 0x1b87_9524_9af0_53c1_u64;
    for language in Language::builtins() {
        let mut carried = LineState::Code;
        for line in lines(&mut seed, 400) {
            carried = check(&line, language, carried);
            // Чужое пользовательское состояние для встроенных языков — `Code`.
            let foreign = check(&line, language, LineState::Custom(u64::MAX));
            assert_eq!(foreign, check(&line, language, LineState::Code));
        }
    }
}

#[test]
fn output_depends_only_on_the_line_and_the_input_state() {
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    for language in Language::builtins() {
        let document = lines(&mut seed, 300);
        let mut inputs = Vec::new();
        let mut cached = Vec::new();
        let mut state = LineState::Code;
        for line in &document {
            inputs.push(state);
            let (tokens, next) = tokenize_line(line, language, state);
            cached.push((tokens, next));
            state = next;
        }
        for (i, line) in document.iter().enumerate() {
            assert_eq!(
                tokenize_line(line, language, inputs[i]),
                cached[i],
                "{language:?} строка {i}: {line:?}"
            );
        }
    }
}

#[test]
fn crlf_and_lf_documents_give_identical_tokens_and_states_for_every_language() {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    for language in Language::builtins() {
        let mut lf_state = LineState::Code;
        let mut crlf_state = LineState::Code;
        for line in lines(&mut seed, 300) {
            if line.ends_with('\r') {
                continue; // отрезается ровно один CR
            }
            let crlf_line = format!("{line}\r");
            let (lf, next_lf) = tokenize_line(&line, language, lf_state);
            let (crlf, next_crlf) = tokenize_line(&crlf_line, language, crlf_state);
            assert_eq!(lf, crlf, "{language:?} {line:?}");
            assert_eq!(next_lf, next_crlf, "{language:?} {line:?}");
            lf_state = next_lf;
            crlf_state = next_crlf;
        }
    }
}

#[test]
fn documents_that_end_cleanly_return_to_code() {
    for (language, lines) in [
        (Language::Yaml, vec!["key: |", "", "  Привет", "next: 2"]),
        (
            Language::Markdown,
            vec!["```rust", "fn main() {}", "```", "plain"],
        ),
        (
            Language::Ini,
            vec!["path=first\\", " second", "enabled=true"],
        ),
        (Language::Sql, vec!["SELECT 'a", "b'", "FROM t"]),
        (Language::Dockerfile, vec!["RUN a \\", "  b", "CMD x"]),
        (Language::Toml, vec!["x = \"\"\"a", "b\"\"\"", "y = 1"]),
        (Language::Diff, vec!["@@ -1 +1 @@", "-a", "+b", "--- c"]),
        (Language::Xml, vec!["<?xml", "?>", "<a/>"]),
        (Language::Asm, vec!["/* c", "*/ ret"]),
        (
            Language::C,
            vec![
                "#define A(x) \\",
                "  ((x) + 1) /* a",
                "b */ \\",
                "  + 2",
                "// c \\",
                "  more",
                "s = \"a\\",
                "b\";",
                "/* c",
                "*/ int x;",
            ],
        ),
    ] {
        let mut state = LineState::Code;
        for line in &lines {
            state = check(line, &language, state);
        }
        assert_eq!(state, LineState::Code, "{language:?}");
    }
}
