//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::{NumberOpts, consume_number, is_ident_continue, is_ident_start, scan_ws};
use crate::lang::State;
use crate::token::{Token, TokenKind};

#[cfg(test)]
mod tests;
mod tokenize;

pub(super) use tokenize::{block_body_line, tokenize};

const KEYWORDS: &[&str] = &[
    "true", "false", "null", "yes", "no", "on", "off", "True", "False", "Null", "Yes", "No", "On",
    "Off", "TRUE", "FALSE", "NULL", "YES", "NO", "ON", "OFF",
];

pub struct YamlLang;

builtin_syntax!(YamlLang, "YAML", indent = [':'], lex);

fn lex(line: &str, state: State) -> (Vec<Token>, State) {
    let indent = match state {
        State::YamlBlock { indent } => Some(usize::from(indent)),
        State::YamlBlockWide { indent } => Some(indent),
        State::YamlBlockPending { minimum } => {
            let ws = line
                .bytes()
                .take_while(|b| matches!(b, b' ' | b'\t'))
                .count();
            if ws == line.len() {
                return (block_body_line(line, minimum).unwrap_or_default(), state);
            }
            // Менее глубоко отступленный comment не определяет content indent.
            if line.as_bytes().get(ws) == Some(&b'#') && ws < minimum {
                return (tokenize(line).0, state);
            }
            (ws >= minimum).then_some(ws)
        }
        _ => None,
    };
    if let Some(indent) = indent
        && let Some(toks) = block_body_line(line, indent)
    {
        let state = if let Ok(indent) = u16::try_from(indent) {
            State::YamlBlock { indent }
        } else {
            State::YamlBlockWide { indent }
        };
        return (toks, state);
    }
    tokenize(line)
}

