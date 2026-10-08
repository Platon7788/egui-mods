//! Лексическая подсветка Lua 5.4/5.5; не заменяет parser или проверку программы.
//! Long brackets, short strings, escaped newline и \z сохраняют состояние.

use super::{LineState, SyntaxDefinition, Token, TokenKind};

pub struct LuaLang;

impl SyntaxDefinition for LuaLang {
    fn name(&self) -> &str {
        "Lua"
    }
    fn tokenize_line(&self, line: &str, state: LineState) -> (Vec<Token>, LineState) {
        tokenize(line, state)
    }
    fn line_comment_prefix(&self) -> Option<&str> {
        Some("--")
    }
    fn block_comment_delimiters(&self) -> Option<(&str, &str)> {
        Some(("--[[", "]]"))
    }
    // Lua использует ключевые слова do/then/function/repeat, а не символы.
    fn auto_indent_after(&self) -> &[char] {
        &['{']
    }
    fn auto_dedent_on(&self) -> &[char] {
        &['}']
    }
}

fn bracket(bytes: &[u8], start: usize, delimiter: u8) -> Option<(usize, usize)> {
    if bytes.get(start) != Some(&delimiter) {
        return None;
    }
    let mut end = start + 1;
    while bytes.get(end) == Some(&b'=') {
        end += 1;
    }
    (bytes.get(end) == Some(&delimiter)).then_some((end - start - 1, end + 1))
}

fn long_end(bytes: &[u8], mut i: usize, equals: usize) -> (usize, bool) {
    while i < bytes.len() {
        if bytes[i] == b']' {
            if let Some((count, end)) = bracket(bytes, i, b']') {
                if count == equals {
                    return (end, true);
                }
                // Не пропускаем последний ]: он может начинать следующий delimiter.
                i = end - 1;
                continue;
            }
        }
        i += 1;
    }
    (bytes.len(), false)
}

fn short_end(bytes: &[u8], mut i: usize, quote: u8, mut skip_ws: bool) -> (usize, LineState) {
    while i < bytes.len() {
        if skip_ws {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i == bytes.len() {
                return (
                    i,
                    LineState::LuaShort {
                        quote,
                        skip_ws: true,
                    },
                );
            }
            skip_ws = false;
        }
        if bytes[i] == quote {
            return (i + 1, LineState::Code);
        }
        if bytes[i] == b'\\' {
            i += 1;
            if i == bytes.len() || (bytes[i] == b'\r' && i + 1 == bytes.len()) {
                return (
                    bytes.len(),
                    LineState::LuaShort {
                        quote,
                        skip_ws: false,
                    },
                );
            }
            if bytes[i] == b'z' {
                skip_ws = true;
            }
        }
        i += 1;
    }
    // Незакрытая обычная строка без escaped newline — ошибка локальной строки.
    (
        i,
        if skip_ws {
            LineState::LuaShort {
                quote,
                skip_ws: true,
            }
        } else {
            LineState::Code
        },
    )
}

fn number(bytes: &[u8], mut i: usize) -> usize {
    let hex = bytes.get(i) == Some(&b'0') && matches!(bytes.get(i + 1), Some(b'x' | b'X'));
    if hex {
        i += 2;
    }
    let digit = |b: u8| {
        if hex {
            b.is_ascii_hexdigit()
        } else {
            b.is_ascii_digit()
        }
    };
    while i < bytes.len() && digit(bytes[i]) {
        i += 1;
    }
    if bytes.get(i) == Some(&b'.') && bytes.get(i + 1) != Some(&b'.') {
        i += 1;
        while i < bytes.len() && digit(bytes[i]) {
            i += 1;
        }
    }
    if bytes.get(i).is_some_and(|b| {
        if hex {
            matches!(b, b'p' | b'P')
        } else {
            matches!(b, b'e' | b'E')
        }
    }) {
        i += 1;
        if matches!(bytes.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
    }
    i
}

fn tokenize(line: &str, mut state: LineState) -> (Vec<Token>, LineState) {
    let bytes = line.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    // Lua short strings используют только ASCII кавычки. Невалидное
    // внешнее состояние не может закрыть строку посередине UTF-8 символа.
    if let LineState::LuaShort { quote, .. } = state
        && !matches!(quote, b'"' | b'\'')
    {
        state = LineState::Code;
    }
    if line.is_empty() && matches!(state, LineState::LuaShort { skip_ws: false, .. }) {
        state = LineState::Code;
    }
    if !matches!(
        state,
        LineState::LuaLong { .. } | LineState::LuaShort { .. }
    ) {
        state = LineState::Code;
    }
    while i < bytes.len() {
        let start = i;
        let kind;
        match state {
            LineState::LuaLong { equals, comment } => {
                let (end, closed) = long_end(bytes, i, equals);
                i = end;
                if closed {
                    state = LineState::Code;
                }
                kind = if comment {
                    TokenKind::Comment
                } else {
                    TokenKind::String
                };
            }
            LineState::LuaShort { quote, skip_ws } => {
                (i, state) = short_end(bytes, i, quote, skip_ws);
                kind = TokenKind::String;
            }
            _ => {
                let b = bytes[i];
                if b.is_ascii_whitespace() {
                    i += 1;
                    while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
                        i += 1;
                    }
                    kind = TokenKind::Whitespace;
                } else if line[i..].starts_with("--") {
                    i += 2;
                    if let Some((equals, content)) = bracket(bytes, i, b'[') {
                        let (end, closed) = long_end(bytes, content, equals);
                        i = end;
                        if !closed {
                            state = LineState::LuaLong {
                                equals,
                                comment: true,
                            };
                        }
                    } else {
                        i = bytes.len();
                    }
                    kind = TokenKind::Comment;
                } else if let Some((equals, content)) = bracket(bytes, i, b'[') {
                    let (end, closed) = long_end(bytes, content, equals);
                    i = end;
                    if !closed {
                        state = LineState::LuaLong {
                            equals,
                            comment: false,
                        };
                    }
                    kind = TokenKind::String;
                } else if matches!(b, b'\'' | b'"') {
                    (i, state) = short_end(bytes, i + 1, b, false);
                    kind = TokenKind::String;
                } else if b.is_ascii_digit()
                    || (b == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
                {
                    i = number(bytes, i);
                    kind = TokenKind::Number;
                } else if b.is_ascii_alphabetic() || b == b'_' {
                    i += 1;
                    while bytes
                        .get(i)
                        .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
                    {
                        i += 1;
                    }
                    kind = if matches!(
                        &line[start..i],
                        "and"
                            | "global"
                            | "break"
                            | "do"
                            | "else"
                            | "elseif"
                            | "end"
                            | "false"
                            | "for"
                            | "function"
                            | "goto"
                            | "if"
                            | "in"
                            | "local"
                            | "nil"
                            | "not"
                            | "or"
                            | "repeat"
                            | "return"
                            | "then"
                            | "true"
                            | "until"
                            | "while"
                    ) {
                        TokenKind::Keyword
                    } else {
                        TokenKind::Identifier
                    };
                } else {
                    let multi = ["...", "..", "//", "<<", ">>", "<=", ">=", "==", "~=", "::"]
                        .into_iter()
                        .find(|s| line[i..].starts_with(s));
                    i += multi.map_or_else(
                        || line[start..].chars().next().unwrap().len_utf8(),
                        str::len,
                    );
                    kind = if b"(){}[];,:".contains(&b) {
                        TokenKind::Punctuation
                    } else {
                        TokenKind::Operator
                    };
                }
            }
        }
        tokens.push(Token {
            start,
            len: i - start,
            kind,
        });
    }
    (tokens, state)
}
