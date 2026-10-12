//! Детерминированный стресс переносимых лексеров: произвольный UTF-8,
//! незавершённые конструкции и публичные граничные состояния.

use super::testutil::tokenize_line;
use super::{Language, State};

fn check(line: &str, language: &Language, state: State) -> State {
    let (tokens, next) = tokenize_line(line, language, state);
    let mut end = 0;
    for token in tokens {
        let stop = token
            .start
            .checked_add(token.len)
            .expect("диапазон без переполнения");
        assert!(
            token.len > 0
                && token.start >= end
                && stop <= line.len()
                && line.is_char_boundary(token.start)
                && line.is_char_boundary(stop),
            "{language:?}, state={state:?}, line={line:?}, token={token:?}"
        );
        end = stop;
    }
    next
}

#[test]
fn all_builtin_lexers_preserve_utf8_ranges_on_malformed_and_mixed_input() {
    let states = [
        State::RustAttribute {
            depth: usize::MAX,
            comment_depth: usize::MAX,
            string: false,
            raw_hashes: u16::MAX,
        },
        State::XmlCdata,
        State::XmlTag {
            quote: b'"',
            value: true,
            raw: u8::MAX,
        },
        State::YamlBlockPending {
            minimum: usize::MAX,
        },
        State::YamlBlock { indent: usize::MAX },
        State::RhaiTemplate {
            packed: u64::MAX,
            depth: usize::MAX,
            comment_depth: usize::MAX,
        },
        State::DeepBlockComment(usize::MAX),
        State::DeepRawString { hashes: usize::MAX },
        State::LuaLong {
            equals: usize::MAX,
            comment: true,
        },
        State::LuaLong {
            equals: 0,
            comment: false,
        },
        State::LuaShort {
            quote: b'"',
            skip_ws: true,
        },
        State::LuaShort {
            quote: b'\'',
            skip_ws: false,
        },
        State::Code,
        State::BlockComment(0),
        State::BlockComment(u16::MAX),
        State::Str {
            quote: b'"',
            raw: false,
            hashes: 0,
            triple: true,
        },
        State::Str {
            quote: b'\'',
            raw: true,
            hashes: u8::MAX,
            triple: false,
        },
        State::Fenced {
            fence: b'`',
            count: u8::MAX,
        },
        State::HtmlRaw { is_style: false },
        State::YamlBlock { indent: usize::from(u16::MAX) },
    ];
    let fragments = [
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
    ];
    let mut seed = 0x1b87_9524_9af0_53c1_u64;
    for language in Language::builtins() {
        let mut carried = State::Code;
        for case in 0..400 {
            let mut line = String::new();
            for _ in 0..case % 40 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                line.push_str(fragments[seed as usize % fragments.len()]);
            }
            carried = check(&line, language, carried);
            for state in states {
                check(&line, language, state);
            }
        }
    }
}
