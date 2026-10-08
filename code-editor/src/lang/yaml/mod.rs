//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::{NumberOpts, consume_number, is_ident_continue, is_ident_start, scan_ws};
use crate::lang::{LineState, SyntaxDefinition};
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

impl SyntaxDefinition for YamlLang {
    fn name(&self) -> &str {
        "YAML"
    }

    fn tokenize_line(&self, line: &str, state: LineState) -> (Vec<Token>, LineState) {
        // CR завершает физическую CRLF-строку, а не YAML header/content.
        // Только лексический borrowed view: исходные байты и offsets сохранены.
        let line = line.strip_suffix('\r').unwrap_or(line);
        let indent = match state {
            LineState::YamlBlock { indent } => Some(usize::from(indent)),
            LineState::YamlBlockWide { indent } => Some(indent),
            LineState::YamlBlockPending { minimum } => {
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
                LineState::YamlBlock { indent }
            } else {
                LineState::YamlBlockWide { indent }
            };
            return (toks, state);
        }
        tokenize(line)
    }

    fn line_comment_prefix(&self) -> Option<&str> {
        Some("#")
    }
    fn block_comment_delimiters(&self) -> Option<(&str, &str)> {
        None
    }

    fn bracket_pairs(&self) -> &[(char, char)] {
        &[('{', '}'), ('[', ']')]
    }

    fn auto_indent_after(&self) -> &[char] {
        &[':']
    }
    fn auto_dedent_on(&self) -> &[char] {
        &[]
    }

    fn auto_close_pairs(&self) -> &[(&str, &str)] {
        &[("{", "}"), ("[", "]"), ("\"", "\""), ("'", "'")]
    }

    fn is_word_char(&self, c: char) -> bool {
        c.is_alphanumeric() || c == '_' || c == '-'
    }
}
