//! Эталонные лексические сценарии из Lua Reference Manual, §3.1.
use code_editor::{Language, LineState, lang::tokenize_line, token::TokenKind};

fn lex(line: &str, state: LineState) -> (Vec<(String, TokenKind)>, LineState) {
    let (tokens, next) = tokenize_line(line, &Language::Lua, state);
    (
        tokens
            .into_iter()
            .filter(|t| t.kind != TokenKind::Whitespace)
            .map(|t| (line[t.start..t.start + t.len].to_owned(), t.kind))
            .collect(),
        next,
    )
}

#[test]
fn keywords_numbers_operators_and_detection() {
    assert_eq!(Language::from_path("scripts/INIT.LUA"), Some(Language::Lua));
    assert!(
        lex("global x", LineState::Code)
            .0
            .contains(&("global".into(), TokenKind::Keyword))
    );
    let (tokens, state) = lex(
        "local x = 0xA23p-4 + .5e+2; return x..'!' // 2 ~= nil",
        LineState::Code,
    );
    assert_eq!(state, LineState::Code);
    for expected in [
        ("local", TokenKind::Keyword),
        ("0xA23p-4", TokenKind::Number),
        (".5e+2", TokenKind::Number),
        ("..", TokenKind::Operator),
        ("'!'", TokenKind::String),
        ("//", TokenKind::Operator),
        ("~=", TokenKind::Operator),
    ] {
        assert!(
            tokens.contains(&(expected.0.into(), expected.1)),
            "{tokens:?}"
        );
    }
    let (tokens, _) = lex("1..2 3...4", LineState::Code);
    assert_eq!(
        tokens.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
        ["1", "..", "2", "3", "...", "4"]
    );
}

#[test]
fn long_strings_comments_exact_delimiters_and_overlap() {
    let (_, state) = lex("--[==[ коммент", LineState::Code);
    assert_ne!(state, LineState::Code);
    let (_, shorter) = lex("--[=[ коммент", LineState::Code);
    assert_ne!(state, shorter, "уровень long bracket входит в состояние");
    let (_, same) = lex(" ]=] [[ -- не закрывают", state);
    assert_eq!(same, state);
    let (tokens, next) = lex(" ]==] local x = [=[текст]=]", same);
    assert_eq!(next, LineState::Code);
    assert!(tokens.contains(&("local".into(), TokenKind::Keyword)));
    assert!(tokens.contains(&("[=[текст]=]".into(), TokenKind::String)));
    let (_, state) = lex("[==[", LineState::Code);
    let (_, state) = lex("]=]==]", state);
    assert_eq!(state, LineState::Code);
    let prefix = format!("[{}[", "=".repeat(300));
    let (_, state) = lex(&prefix, LineState::Code);
    assert_ne!(state, LineState::Code);
    let (_, shorter) = lex(&format!("[{}[", "=".repeat(299)), LineState::Code);
    assert_ne!(state, shorter, "уровень свыше u8 не усекается");
    let (_, next) = lex(&format!("]{}]", "=".repeat(300)), state);
    assert_eq!(next, LineState::Code);
    assert_eq!(lex("", state).1, state);
}

#[test]
fn escaped_newline_z_and_unterminated_local_recovery() {
    let (_, state) = lex("local s = 'Привет\\", LineState::Code);
    assert_ne!(state, LineState::Code);
    let (tokens, next) = lex("мир'; return s", state);
    assert_eq!(next, LineState::Code);
    assert_eq!(tokens[0], ("мир'".into(), TokenKind::String));
    assert_eq!(lex("", state).1, LineState::Code);
    let (_, state) = lex("\"a\\z   ", LineState::Code);
    assert_eq!(lex("\"a\\z", LineState::Code).1, state);
    assert_eq!(lex("", state).1, state);
    assert_eq!(lex("  b\"", state).1, LineState::Code);
    assert_eq!(lex("'bad", LineState::Code).1, LineState::Code);
    assert_eq!(lex("'a\\'b'", LineState::Code).1, LineState::Code);
}
