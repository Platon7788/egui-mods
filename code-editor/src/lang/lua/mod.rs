//! Лексическая подсветка Lua 5.4/5.5; не заменяет parser или проверку программы.
//! Long brackets, short strings, escaped newline и `\z` сохраняют состояние.

use super::common::{
    NumberStyle, char_len_at, is_ident_start, push, scan_ident, scan_number,
};
use super::State;
use crate::token::{Token, TokenKind};

#[cfg(test)]
mod tests;

/// Лексер Lua.
pub struct LuaLang;

// Lua использует do/then/function/repeat вместо скобок; `{` — таблицы.
builtin_syntax!(LuaLang, "Lua", indent = ['{'], tokenize);

fn is_keyword(word: &str) -> bool {
    matches!(
        word,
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
    )
}

/// `[==[` / `]==]` в позиции `start`: `(уровень, позиция после скобки)`.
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

/// Конец long bracket уровня `equals`, начиная с `i`.
fn long_end(bytes: &[u8], mut i: usize, equals: usize) -> (usize, bool) {
    while i < bytes.len() {
        if bytes[i] == b']'
            && let Some((count, end)) = bracket(bytes, i, b']')
        {
            if count == equals {
                return (end, true);
            }
            // Не пропускаем последний ]: он может начинать следующий delimiter.
            i = end - 1;
            continue;
        }
        i += 1;
    }
    (bytes.len(), false)
}

/// Конец short string; состояние — продолжение через `\`+перевод строки или `\z`.
fn short_end(bytes: &[u8], mut i: usize, quote: u8, mut skip_ws: bool) -> (usize, State) {
    let len = bytes.len();
    let carry = |skip_ws| State::LuaShort { quote, skip_ws };
    while i < len {
        if skip_ws {
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i == len {
                return (i, carry(true));
            }
            skip_ws = false;
        }
        if bytes[i] == quote {
            return (i + 1, State::Code);
        }
        if bytes[i] == b'\\' {
            i += 1;
            if i == len {
                return (len, carry(false));
            }
            skip_ws = bytes[i] == b'z';
        }
        i += 1;
    }
    // Незакрытая обычная строка без escaped newline — ошибка локальной строки.
    (i, if skip_ws { carry(true) } else { State::Code })
}

const MULTI_CHAR_OPERATORS: [&str; 10] =
    ["...", "..", "//", "<<", ">>", "<=", ">=", "==", "~=", "::"];

fn tokenize(line: &str, mut state: State) -> (Vec<Token>, State) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(16);
    let mut i = 0;
    // Lua short strings используют только ASCII кавычки. Невалидное
    // внешнее состояние не может закрыть строку посередине UTF-8 символа.
    state = match state {
        State::LuaShort { quote, .. } if !matches!(quote, b'"' | b'\'') => State::Code,
        State::LuaShort { skip_ws: false, .. } if line.is_empty() => State::Code,
        State::LuaLong { .. } | State::LuaShort { .. } => state,
        _ => State::Code,
    };
    while i < len {
        let start = i;
        let kind = match state {
            State::LuaLong { equals, comment } => {
                let (end, closed) = long_end(bytes, i, equals);
                i = end;
                if closed {
                    state = State::Code;
                }
                if comment {
                    TokenKind::Comment
                } else {
                    TokenKind::String
                }
            }
            State::LuaShort { quote, skip_ws } => {
                (i, state) = short_end(bytes, i, quote, skip_ws);
                TokenKind::String
            }
            _ => {
                let b = bytes[i];
                if b.is_ascii_whitespace() {
                    i += 1;
                    continue;
                } else if bytes[i..].starts_with(b"--") {
                    i += 2;
                    if let Some((equals, content)) = bracket(bytes, i, b'[') {
                        let (end, closed) = long_end(bytes, content, equals);
                        i = end;
                        if !closed {
                            state = State::LuaLong {
                                equals,
                                comment: true,
                            };
                        }
                    } else {
                        i = len;
                    }
                    TokenKind::Comment
                } else if let Some((equals, content)) = bracket(bytes, i, b'[') {
                    let (end, closed) = long_end(bytes, content, equals);
                    i = end;
                    if !closed {
                        state = State::LuaLong {
                            equals,
                            comment: false,
                        };
                    }
                    TokenKind::String
                } else if matches!(b, b'\'' | b'"') {
                    (i, state) = short_end(bytes, i + 1, b, false);
                    TokenKind::String
                } else if b.is_ascii_digit()
                    || (b == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
                {
                    i = scan_number(bytes, i, NumberStyle::LUA);
                    TokenKind::Number
                } else if is_ident_start(b) {
                    i = scan_ident(bytes, i);
                    if !is_keyword(&line[start..i]) {
                        continue;
                    }
                    TokenKind::Keyword
                } else if !b.is_ascii() {
                    i += char_len_at(bytes, i);
                    continue;
                } else {
                    let multi = MULTI_CHAR_OPERATORS
                        .iter()
                        .find(|op| bytes[i..].starts_with(op.as_bytes()));
                    i += multi.map_or_else(|| char_len_at(bytes, i), |op| op.len());
                    if b"(){}[];,:".contains(&b) {
                        TokenKind::Punctuation
                    } else {
                        TokenKind::Operator
                    }
                }
            }
        };
        push(&mut out, kind, start, i);
    }
    (out, state)
}
