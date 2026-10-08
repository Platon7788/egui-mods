//! Детерминированный стресс переносимых лексеров: произвольный UTF-8,
//! незавершённые конструкции и публичные граничные состояния.

use code_editor::{Language, LineState, lang::tokenize_line};

fn check(line: &str, language: &Language, state: LineState) -> LineState {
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
        LineState::RustAttribute {
            depth: usize::MAX,
            comment_depth: usize::MAX,
            string: false,
            raw_hashes: u16::MAX,
        },
        LineState::XmlCdata,
        LineState::XmlTag {
            quote: b'"',
            value: true,
            raw: u8::MAX,
        },
        LineState::YamlBlockPending {
            minimum: usize::MAX,
        },
        LineState::YamlBlockWide { indent: usize::MAX },
        LineState::RhaiTemplate {
            packed: u64::MAX,
            depth: usize::MAX,
            comment_depth: usize::MAX,
        },
        LineState::DeepBlockComment(usize::MAX),
        LineState::DeepRawString { hashes: usize::MAX },
        LineState::LuaLong {
            equals: usize::MAX,
            comment: true,
        },
        LineState::LuaLong {
            equals: 0,
            comment: false,
        },
        LineState::LuaShort {
            quote: b'"',
            skip_ws: true,
        },
        LineState::LuaShort {
            quote: b'\'',
            skip_ws: false,
        },
        LineState::Custom(u64::MAX),
        LineState::Code,
        LineState::BlockComment(0),
        LineState::BlockComment(u16::MAX),
        LineState::Str {
            quote: b'"',
            raw: false,
            hashes: 0,
            triple: true,
        },
        LineState::Str {
            quote: b'\'',
            raw: true,
            hashes: u8::MAX,
            triple: false,
        },
        LineState::Fenced {
            fence: b'`',
            count: u8::MAX,
        },
        LineState::HtmlRaw { is_style: false },
        LineState::YamlBlock { indent: u16::MAX },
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
        let mut carried = LineState::Code;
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
