//! Регрессии потери межстрочного состояния на границах старых счётчиков.
use super::testutil::tokenize_line;
use super::{Language, State};
use crate::token::TokenKind;

#[test]
fn deep_nested_comments_keep_exact_depth_across_lines() {
    for language in [Language::Rust, Language::Ron, Language::Rhai] {
        let (_, state) = tokenize_line(&"/*".repeat(65_536), &language, State::Code);
        assert_eq!(state, State::DeepBlockComment(65_536), "{language:?}");
        let (_, state) = tokenize_line(&"*/".repeat(65_535), &language, state);
        assert_eq!(state, State::BlockComment(1), "{language:?}");
        let (tokens, state) = tokenize_line("still comment */ let x = 1", &language, state);
        assert_eq!(state, State::Code);
        assert_eq!(tokens[0].kind, TokenKind::Comment);
        assert!(
            tokens
                .iter()
                .any(|t| t.kind != TokenKind::Comment && t.kind != TokenKind::Whitespace)
        );
    }
}

#[test]
fn raw_delimiters_are_not_truncated_between_lines() {
    for language in [Language::Rust, Language::Ron] {
        let (_, state) = tokenize_line(
            &format!("r{}\"", "#".repeat(300)),
            &language,
            State::Code,
        );
        assert_eq!(state, State::DeepRawString { hashes: 300 });
        let (_, state) = tokenize_line(&format!("\"{}", "#".repeat(255)), &language, state);
        assert_eq!(state, State::DeepRawString { hashes: 300 });
        let (_, state) = tokenize_line(&format!("\"{}", "#".repeat(300)), &language, state);
        assert_eq!(state, State::Code);
    }
}
