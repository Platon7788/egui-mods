//! Линейность лексеров на враждебных однострочных входах: длинные повторы
//! скобок, кавычек, тройных кавычек, dotted-ключей, комментариев и
//! delimiter'ов. Квадратичный разбор на 100 000 символов занял бы минуты,
//! линейный — миллисекунды; граница времени щедрая, чтобы не мигать на CI.

use code_editor::{Language, LineState, lang::tokenize_line};
use std::time::{Duration, Instant};

const LEN: usize = 100_000;
const LIMIT: Duration = Duration::from_secs(5);

const UNITS: &[&str] = &[
    "[",
    "]",
    "[[",
    "\"",
    "'",
    "\"\"",
    "\"\"\"",
    "\"\"\"\"",
    "'''",
    "''''",
    "\"\"\"x\"\"\"\"",
    "a.",
    "a . ",
    "a.\"b\".",
    "\"a\".",
    "1.",
    "[\"a]",
    "['a[",
    "/*",
    "*/",
    "/* */",
    "$",
    "${",
    "$a$",
    "$$",
    "%a",
    "%a%",
    "`",
    "``",
    "\\",
    "\\\\",
    "<",
    "<!--",
    "<![CDATA[",
    "<?",
    "&",
    "&a",
    "*_",
    "*a ",
    "_a ",
    "**a ",
    "~~a ",
    "<!-- ",
    "a*b ",
    "`[<!",
    "[](",
    "r#\"",
    "\"#",
    "--[=[",
    "]=]",
    "<<",
    "<<E",
    "@@",
    "-- ",
    "- ",
    "= ",
    "#",
    "; ",
    ": ",
    "|",
    "> ",
    "\\ ",
    "\"\\",
    "'\\",
    "0x",
    "0x1p",
    "#define ",
    "#include <",
    "// \\\n",
    "L\"",
    "u8",
    "goto ",
    "a:",
    "a(",
    "...",
    "1e",
    "1_",
    ".5.",
    "{",
    "}",
];

fn check(language: &Language, unit: &str) {
    let line = unit.repeat(LEN / unit.len().max(1) + 1);
    let mut state = LineState::Code;
    let start = Instant::now();
    // Два прохода: второй начинается с состояния, оставшегося от первого.
    for _ in 0..2 {
        let (tokens, next) = tokenize_line(&line, language, state);
        let mut end = 0;
        for token in &tokens {
            assert!(token.start >= end && token.start + token.len <= line.len());
            end = token.start + token.len;
        }
        state = next;
    }
    let elapsed = start.elapsed();
    assert!(
        elapsed < LIMIT,
        "{language:?}: повтор {unit:?} x {LEN} занял {elapsed:?}"
    );
}

#[test]
fn every_lexer_is_linear_on_repeated_delimiters() {
    for language in Language::builtins() {
        for unit in UNITS {
            check(language, unit);
        }
    }
}

#[test]
fn toml_hostile_lines_are_linear() {
    let language = Language::Toml;
    for tail in ["", " = 1", " # c", "\"\"\"", "'''"] {
        for unit in ["a.", "[", "]", "\"", "\"\"\"\"", "'", "a . ", "[\"a]"] {
            let line = format!("{}{tail}", unit.repeat(LEN / unit.len()));
            let start = Instant::now();
            let _ = tokenize_line(&line, &language, LineState::Code);
            assert!(start.elapsed() < LIMIT, "{unit:?}{tail:?}");
        }
    }
}
