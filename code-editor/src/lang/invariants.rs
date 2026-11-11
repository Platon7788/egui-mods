//! Детерминированный стресс переносимых лексеров: произвольный UTF-8,
//! незавершённые конструкции и публичные граничные состояния.

use super::state::{AttrString, RawElement};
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
            string: AttrString::Raw(usize::MAX),
        },
        State::XmlCdata,
        State::XmlTag {
            quote: b'"',
            value: true,
            raw: RawElement::Style,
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
        State::BlockComment(usize::MAX),
        State::RawString { hashes: usize::MAX },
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
        State::CLineComment,
        State::CDirective {
            block_comment: true,
        },
        State::CDirective {
            block_comment: false,
        },
        State::Quoted { quote: b'"' },
        State::Quoted { quote: b'\'' },
        State::BlockComment(0),
        State::BlockComment(usize::from(u16::MAX)),
        State::Triple { quote: b'"' },
        State::Triple { quote: b'\'' },
        State::Fenced {
            fence: b'`',
            count: usize::MAX,
        },
        State::XmlRaw { style: false },
        State::YamlBlock {
            indent: usize::from(u16::MAX),
        },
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
        "#include <",
        "#define A \\",
        "// \\",
        "L\"",
        "u8'",
        "goto",
        "...",
        "0x1p",
        "\\\\",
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
                let pick = seed % u64::try_from(fragments.len()).unwrap_or(1);
                line.push_str(fragments[usize::try_from(pick).unwrap_or(0)]);
            }
            carried = check(&line, language, carried);
            for state in states {
                check(&line, language, state);
            }
        }
    }
}
