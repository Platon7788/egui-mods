//! Пользовательский конечный автомат: текст между @@ подсвечивается как строка.
//! Пример не зависит от native UI и сохраняет state через пустые строки.
use code_editor::{
    CodeEditor, Language, LineState, SyntaxDefinition,
    token::{Token, TokenKind},
};
use std::sync::Arc;

struct Tagged;
impl SyntaxDefinition for Tagged {
    fn name(&self) -> &str {
        "Tagged"
    }
    fn tokenize_line(&self, line: &str, state: LineState) -> (Vec<Token>, LineState) {
        let mut active = state == LineState::Custom(1);
        let mut tokens = Vec::new();
        let mut start = 0;
        while start < line.len() {
            let delimiter = line[start..].find("@@").map(|i| start + i);
            let end = delimiter.map_or(line.len(), |i| i + 2);
            tokens.push(Token {
                start,
                len: end - start,
                kind: if active {
                    TokenKind::String
                } else {
                    TokenKind::Identifier
                },
            });
            if delimiter.is_some() {
                active = !active;
            }
            start = end;
        }
        (tokens, LineState::Custom(u64::from(active)))
    }
    fn line_comment_prefix(&self) -> Option<&str> {
        None
    }
    fn block_comment_delimiters(&self) -> Option<(&str, &str)> {
        None
    }
}

fn main() {
    let mut editor = CodeEditor::new("prefix @@\nПривет\n@@ suffix");
    editor.config.language = Language::Custom(Arc::new(Tagged));
    let (_, state) =
        code_editor::lang::tokenize_line("@@", &editor.config.language, LineState::Code);
    assert_eq!(state, LineState::Custom(1));
    let (tokens, state) =
        code_editor::lang::tokenize_line("Привет", &editor.config.language, state);
    assert_eq!(tokens[0].kind, TokenKind::String);
    assert_eq!(state, LineState::Custom(1));
}
