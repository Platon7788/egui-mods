//! Общие помощники тестов лексеров (только `cfg(test)`).

use super::{Language, State, Token, TokenKind, definition};

/// Токенизирует строку с внутренним состоянием; возвращает токены и состояние.
pub(crate) fn tokenize_line(line: &str, language: &Language, state: State) -> (Vec<Token>, State) {
    let (tokens, next) = definition(language).tokenize_line(line, state.into());
    (tokens, next.into())
}

/// Токены строки как `(вид, текст)` из состояния `Code`.
pub(crate) fn lex<'a>(language: &Language, line: &'a str) -> Vec<(TokenKind, &'a str)> {
    lex_from(language, line, State::Code).0
}

/// Токены строки как `(вид, текст)` из заданного состояния и итоговое состояние.
pub(crate) fn lex_from<'a>(
    language: &Language,
    line: &'a str,
    state: State,
) -> (Vec<(TokenKind, &'a str)>, State) {
    let (tokens, next) = tokenize_line(line, language, state);
    let tokens = tokens
        .iter()
        .map(|t| (t.kind, &line[t.start..t.start + t.len]))
        .collect();
    (tokens, next)
}

/// Токены всех строк документа с переносом состояния между строками.
pub(crate) fn lex_doc<'a>(language: &Language, text: &'a str) -> Vec<Vec<(TokenKind, &'a str)>> {
    let mut state = State::Code;
    text.split('\n')
        .map(|line| {
            let (tokens, next) = lex_from(language, line, state);
            state = next;
            tokens
        })
        .collect()
}

/// Тексты токенов заданного вида.
pub(crate) fn of_kind<'a>(tokens: &[(TokenKind, &'a str)], kind: TokenKind) -> Vec<&'a str> {
    tokens
        .iter()
        .filter(|t| t.0 == kind)
        .map(|t| t.1)
        .collect()
}
