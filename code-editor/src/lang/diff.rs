//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use crate::lang::{LineState, SyntaxDefinition};
use crate::token::{Token, TokenKind};

pub struct DiffLang;

impl SyntaxDefinition for DiffLang {
    fn name(&self) -> &str {
        "Diff"
    }

    fn tokenize_line(&self, line: &str, _state: LineState) -> (Vec<Token>, LineState) {
        (tokenize(line), LineState::Code)
    }

    fn line_comment_prefix(&self) -> Option<&str> {
        None
    }
    fn block_comment_delimiters(&self) -> Option<(&str, &str)> {
        None
    }

    fn bracket_pairs(&self) -> &[(char, char)] {
        &[]
    }
    fn auto_indent_after(&self) -> &[char] {
        &[]
    }
    fn auto_dedent_on(&self) -> &[char] {
        &[]
    }
    fn auto_close_pairs(&self) -> &[(&str, &str)] {
        &[]
    }
}

fn classify(line: &str) -> TokenKind {
    if line.starts_with("@@") {
        return TokenKind::Attribute;
    }

    if line.starts_with("+++ ") || line.starts_with("--- ") {
        return TokenKind::Attribute;
    }

    for kw in [
        "diff ",
        "index ",
        "similarity",
        "rename",
        "new file",
        "deleted file",
    ] {
        if line.starts_with(kw) {
            return TokenKind::Keyword;
        }
    }

    match line.as_bytes()[0] {
        b'+' => TokenKind::String,
        b'-' => TokenKind::Operator,
        _ => TokenKind::Identifier,
    }
}

fn tokenize(line: &str) -> Vec<Token> {
    if line.is_empty() {
        return Vec::new();
    }
    vec![Token {
        kind: classify(line),
        start: 0,
        len: line.len(),
    }]
}

#[cfg(test)]
mod tests {
    use crate::lang::tokenize_line;
    use crate::lang::{Language, LineState};
    use crate::token::TokenKind;

    fn kind(line: &str) -> Option<TokenKind> {
        let (tokens, _) = tokenize_line(line, &Language::Diff, LineState::Code);
        assert!(
            tokens.len() <= 1,
            "diff should emit at most one token per line"
        );
        tokens.first().map(|t| t.kind)
    }

    #[test]
    fn empty_line_no_tokens() {
        assert_eq!(kind(""), None);
    }

    #[test]
    fn file_headers_are_attributes() {
        assert_eq!(kind("--- a/src/main.rs"), Some(TokenKind::Attribute));
        assert_eq!(kind("+++ b/src/main.rs"), Some(TokenKind::Attribute));
    }

    #[test]
    fn hunk_header_is_attribute() {
        assert_eq!(
            kind("@@ -1,4 +1,6 @@ fn main()"),
            Some(TokenKind::Attribute)
        );
    }

    #[test]
    fn added_and_removed_lines() {
        assert_eq!(kind("+    let x = 1;"), Some(TokenKind::String));
        assert_eq!(kind("-    let x = 0;"), Some(TokenKind::Operator));
    }

    #[test]
    fn metadata_lines_are_keywords() {
        assert_eq!(kind("diff --git a/x b/x"), Some(TokenKind::Keyword));
        assert_eq!(kind("index e69de29..0000000"), Some(TokenKind::Keyword));
        assert_eq!(kind("new file mode 100644"), Some(TokenKind::Keyword));
    }

    #[test]
    fn context_line_is_plain() {
        assert_eq!(kind(" unchanged context"), Some(TokenKind::Identifier));
    }

    #[test]
    fn whole_line_span() {
        let line = "+added content here";
        let (toks, _) = tokenize_line(line, &Language::Diff, LineState::Code);
        assert_eq!(toks[0].len, line.len());
    }
}
