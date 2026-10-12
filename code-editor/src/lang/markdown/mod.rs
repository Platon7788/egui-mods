//! Markdown (CommonMark): заголовки, списки, цитаты, таблицы, заборы кода
//! любой длины, код, акценты по правилам flanking, ссылки и HTML-комментарии.

use super::State;
use crate::token::Token;

mod block;
mod inline;
#[cfg(test)]
mod tests;

/// Лексер Markdown.
pub struct MarkdownLang;

builtin_syntax!(MarkdownLang, "Markdown", indent = [], tokenize);

fn tokenize(line: &str, state: State) -> (Vec<Token>, State) {
    let mut out = Vec::with_capacity(8);
    let next = match state {
        State::Fenced { fence, count } if matches!(fence, b'`' | b'~') => {
            return block::tokenize_fenced(line, fence, count);
        }
        State::BlockComment(_) => match block::tokenize_html_comment(line, &mut out) {
            Some(end) => {
                let open = inline::inline(line, end, &mut out);
                if open {
                    State::BlockComment(1)
                } else {
                    State::Code
                }
            }
            None => State::BlockComment(1),
        },
        _ => block::tokenize_normal(line, &mut out),
    };
    (out, next)
}
