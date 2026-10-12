use crate::lang::testutil::{lex, lex_doc, lex_from, of_kind};
use crate::lang::{Language, State};
use crate::token::TokenKind::{self, Comment, Keyword, Number, Operator, Punctuation, String};

fn lua(line: &str) -> Vec<(TokenKind, &str)> {
    lex(&Language::Lua, line)
}

#[test]
fn keywords_include_lua_55_global() {
    let toks = lua("global x = nil; local y; goto done; ::done::");
    assert_eq!(of_kind(&toks, Keyword), ["global", "nil", "local", "goto"]);
    assert!(of_kind(&lua("localx = 1"), Keyword).is_empty());
}

#[test]
fn numbers() {
    for (line, want) in [
        ("x = 42", "42"),
        ("x = 3.14", "3.14"),
        ("x = 5.", "5."),
        ("x = .5e+2", ".5e+2"),
        ("x = 1E-3", "1E-3"),
        ("x = 0xA23p-4", "0xA23p-4"),
        ("x = 0X.8P1", "0X.8P1"),
        ("x = 0xff", "0xff"),
    ] {
        assert_eq!(of_kind(&lua(line), Number), [want], "{line}");
    }
    assert_eq!(of_kind(&lua("1..2 3...4"), Number), ["1", "2", "3", "4"]);
}

#[test]
fn operators_and_punctuation() {
    let toks = lua("a = b // c .. d ~= e <= f << 1; t[1], t.x");
    assert_eq!(
        of_kind(&toks, Operator),
        ["=", "//", "..", "~=", "<=", "<<", "."]
    );
    assert_eq!(of_kind(&toks, Punctuation), [";", "[", "]", ","]);
    assert_eq!(of_kind(&lua("goto x ::a::"), Punctuation), ["::", "::"]);
    assert_eq!(of_kind(&lua("f(...)"), Operator), ["..."]);
}

#[test]
fn comments_and_strings_on_one_line() {
    let toks = lua("x = 'a' .. \"b\\\"c\" -- tail");
    assert_eq!(of_kind(&toks, String), ["'a'", "\"b\\\"c\""]);
    assert_eq!(of_kind(&toks, Comment), ["-- tail"]);
    assert_eq!(lua("--[[ one ]] y"), [(Comment, "--[[ one ]]")]);
    assert_eq!(lua("s = [==[a]=]b]==]")[1], (String, "[==[a]=]b]==]"));
}

#[test]
fn long_comment_and_string_levels_across_lines() {
    let (_, state) = lex_from(&Language::Lua, "--[==[ коммент", State::Code);
    assert_eq!(
        state,
        State::LuaLong {
            equals: 2,
            comment: true
        }
    );
    let (_, same) = lex_from(&Language::Lua, " ]=] [[ -- не закрывают", state);
    assert_eq!(same, state);
    let (toks, next) = lex_from(&Language::Lua, " ]==] local x = [=[текст]=]", same);
    assert_eq!(next, State::Code);
    assert_eq!(of_kind(&toks, Keyword), ["local"]);
    assert_eq!(of_kind(&toks, String), ["[=[текст]=]"]);
    let (_, state) = lex_from(&Language::Lua, "[==[", State::Code);
    assert_eq!(lex_from(&Language::Lua, "]=]==]", state).1, State::Code);
    let prefix = format!("[{}[", "=".repeat(300));
    let (_, state) = lex_from(&Language::Lua, &prefix, State::Code);
    assert_eq!(
        state,
        State::LuaLong {
            equals: 300,
            comment: false
        }
    );
    let close = format!("]{}]", "=".repeat(300));
    assert_eq!(lex_from(&Language::Lua, &close, state).1, State::Code);
    assert_eq!(lex_from(&Language::Lua, "", state).1, state);
}

#[test]
fn multi_line_long_string_document() {
    let lines = lex_doc(&Language::Lua, "x = [[a\n\nb]] .. 1\n-- c");
    assert_eq!(lines[0].last(), Some(&(String, "[[a")));
    assert!(lines[1].is_empty());
    assert_eq!(lines[2], [(String, "b]]"), (Operator, ".."), (Number, "1")]);
    assert_eq!(lines[3], [(Comment, "-- c")]);
}

#[test]
fn escaped_newline_z_and_unterminated_recovery() {
    let (_, state) = lex_from(&Language::Lua, "local s = 'Привет\\", State::Code);
    assert_eq!(
        state,
        State::LuaShort {
            quote: b'\'',
            skip_ws: false
        }
    );
    let (toks, next) = lex_from(&Language::Lua, "мир'; return s", state);
    assert_eq!(next, State::Code);
    assert_eq!(toks[0], (String, "мир'"));
    assert_eq!(lex_from(&Language::Lua, "", state).1, State::Code);
    let (_, state) = lex_from(&Language::Lua, "\"a\\z   ", State::Code);
    assert_eq!(
        state,
        State::LuaShort {
            quote: b'"',
            skip_ws: true
        }
    );
    assert_eq!(lex_from(&Language::Lua, "\"a\\z", State::Code).1, state);
    assert_eq!(lex_from(&Language::Lua, "", state).1, state);
    assert_eq!(lex_from(&Language::Lua, "  b\"", state).1, State::Code);
    assert_eq!(lex_from(&Language::Lua, "'bad", State::Code).1, State::Code);
    assert_eq!(
        lex_from(&Language::Lua, "'a\\'b'", State::Code).1,
        State::Code
    );
}

#[test]
fn crlf_escaped_newline_carries_like_lf() {
    let lf = lex_from(&Language::Lua, "s = 'a\\", State::Code);
    let crlf = lex_from(&Language::Lua, "s = 'a\\\r", State::Code);
    assert_eq!(lf.1, crlf.1);
    assert_eq!(lf.0, crlf.0);
    assert_eq!(
        lf.1,
        State::LuaShort {
            quote: b'\'',
            skip_ws: false
        }
    );
}

#[test]
fn foreign_states_are_ignored() {
    let (toks, state) = lex_from(
        &Language::Lua,
        "x = 1",
        State::LuaShort {
            quote: 0xC3,
            skip_ws: true,
        },
    );
    assert_eq!(state, State::Code);
    assert_eq!(of_kind(&toks, Number), ["1"]);
    assert_eq!(
        lex_from(&Language::Lua, "y", State::BlockComment(1)).1,
        State::Code
    );
}

#[test]
fn utf8_outside_strings_is_skipped_whole() {
    let toks = lua("é = 1 ✓ 2");
    assert_eq!(of_kind(&toks, Number), ["1", "2"]);
    assert_eq!(of_kind(&toks, Operator), ["="]);
}
