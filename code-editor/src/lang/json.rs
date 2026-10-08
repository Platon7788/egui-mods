//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::{NumberOpts, consume_number, is_ident_continue, is_ident_start, scan_until, scan_ws};
use crate::lang::{LineState, SyntaxDefinition};
use crate::token::{Token, TokenKind};

const KEYWORDS: &[&str] = &["true", "false", "null"];

pub struct JsonLang;

impl SyntaxDefinition for JsonLang {
    fn name(&self) -> &str {
        "JSON"
    }

    fn tokenize_line(&self, line: &str, state: LineState) -> (Vec<Token>, LineState) {
        let in_bc = matches!(state, LineState::BlockComment(_));
        let (tokens, still_in_block) = tokenize(line, in_bc);
        let end = if still_in_block {
            LineState::BlockComment(1)
        } else {
            LineState::Code
        };
        (tokens, end)
    }

    fn line_comment_prefix(&self) -> Option<&str> {
        Some("//")
    }
    fn block_comment_delimiters(&self) -> Option<(&str, &str)> {
        Some(("/*", "*/"))
    }

    fn bracket_pairs(&self) -> &[(char, char)] {
        &[('{', '}'), ('[', ']')]
    }

    fn auto_indent_after(&self) -> &[char] {
        &['{', '[']
    }
    fn auto_dedent_on(&self) -> &[char] {
        &['}', ']']
    }

    fn auto_close_pairs(&self) -> &[(&str, &str)] {
        &[("{", "}"), ("[", "]"), ("\"", "\"")]
    }
}

fn tokenize(line: &str, mut in_block_comment: bool) -> (Vec<Token>, bool) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::with_capacity(16);
    let mut i = 0;

    while i < len {
        if in_block_comment {
            let start = i;
            if scan_until(bytes, &mut i, b"*/") {
                in_block_comment = false;
            }
            tokens.push(Token {
                kind: TokenKind::Comment,
                start,
                len: i - start,
            });
            continue;
        }

        let b = bytes[i];

        if b == b' ' || b == b'\t' {
            scan_ws(&mut tokens, bytes, &mut i);
            continue;
        }

        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            tokens.push(Token {
                kind: TokenKind::Comment,
                start: i,
                len: len - i,
            });
            return (tokens, false);
        }

        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            in_block_comment = !scan_until(bytes, &mut i, b"*/");
            tokens.push(Token {
                kind: TokenKind::Comment,
                start,
                len: i - start,
            });
            continue;
        }

        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                } else if bytes[i] == quote {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }

            let mut j = i;
            while j < len && (bytes[j] == b' ' || bytes[j] == b'\t') {
                j += 1;
            }
            let kind = if j < len && bytes[j] == b':' {
                TokenKind::Attribute
            } else {
                TokenKind::String
            };
            tokens.push(Token {
                kind,
                start,
                len: i - start,
            });
            continue;
        }

        if (b.is_ascii_digit()
            || b == b'+'
            || b == b'-'
            || (b == b'.' && i + 1 < len && bytes[i + 1].is_ascii_digit())
            || bytes[i..].starts_with(b"Infinity")
            || bytes[i..].starts_with(b"NaN"))
            && let Some(end) = consume_json5_number(line, i)
        {
            tokens.push(Token {
                kind: TokenKind::Number,
                start: i,
                len: end - i,
            });
            i = end;
            continue;
        }

        if is_ident_start(b) {
            let start = i;
            while i < len && is_ident_continue(bytes[i]) {
                i += 1;
            }
            let word = &line[start..i];

            let mut j = i;
            while j < len && (bytes[j] == b' ' || bytes[j] == b'\t') {
                j += 1;
            }
            let kind = if j < len && bytes[j] == b':' {
                TokenKind::Attribute
            } else if KEYWORDS.contains(&word) {
                TokenKind::Keyword
            } else {
                TokenKind::Identifier
            };
            tokens.push(Token {
                kind,
                start,
                len: i - start,
            });
            continue;
        }

        if b == b':' {
            tokens.push(Token {
                kind: TokenKind::Operator,
                start: i,
                len: 1,
            });
            i += 1;
            continue;
        }

        if matches!(b, b'{' | b'}' | b'[' | b']' | b',') {
            tokens.push(Token {
                kind: TokenKind::Punctuation,
                start: i,
                len: 1,
            });
            i += 1;
            continue;
        }

        let ch_len = line[i..].chars().next().map_or(1, |c| c.len_utf8());
        tokens.push(Token {
            kind: TokenKind::Identifier,
            start: i,
            len: ch_len,
        });
        i += ch_len;
    }

    (tokens, in_block_comment)
}

fn consume_json5_number(line: &str, start: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = start;

    if i < len && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }

    for word in [b"Infinity".as_slice(), b"NaN".as_slice()] {
        if bytes[i..].starts_with(word) {
            let end = i + word.len();
            if end >= len || !is_ident_continue(bytes[end]) {
                return Some(end);
            }
        }
    }

    let opts = NumberOpts {
        underscore: false,
        radix: true,
        float: true,
    };
    let body = i;
    if i < len && bytes[i] == b'.' && i + 1 < len && bytes[i + 1].is_ascii_digit() {
        consume_number(&mut i, bytes, opts);
    } else if i < len && bytes[i].is_ascii_digit() {
        let is_hex = bytes[i] == b'0' && i + 1 < len && matches!(bytes[i + 1], b'x' | b'X');
        consume_number(&mut i, bytes, opts);

        if !is_hex && i < len && bytes[i] == b'.' {
            i += 1;
            while i < len && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i < len && (bytes[i] == b'e' || bytes[i] == b'E') {
                i += 1;
                if i < len && (bytes[i] == b'+' || bytes[i] == b'-') {
                    i += 1;
                }
                while i < len && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            }
        }
    }

    if i > body { Some(i) } else { None }
}

#[cfg(test)]
mod tests {
    use crate::lang::tokenize_line;
    use crate::lang::{Language, LineState};
    use crate::token::TokenKind;

    fn tok(line: &str) -> Vec<(TokenKind, String)> {
        let (tokens, _) = tokenize_line(line, &Language::Json, LineState::Code);
        tokens
            .iter()
            .map(|t| (t.kind, line[t.start..t.start + t.len].to_string()))
            .collect()
    }

    #[test]
    fn key_value() {
        let toks = tok(r#"  "name": "hello""#);
        let attrs: Vec<_> = toks
            .iter()
            .filter(|t| t.0 == TokenKind::Attribute)
            .collect();
        let strings: Vec<_> = toks.iter().filter(|t| t.0 == TokenKind::String).collect();
        assert_eq!(attrs.len(), 1);
        assert_eq!(strings.len(), 1);
        assert_eq!(attrs[0].1, r#""name""#);
        assert_eq!(strings[0].1, r#""hello""#);
    }

    #[test]
    fn keywords() {
        let toks = tok("true, false, null");
        let kws: Vec<_> = toks.iter().filter(|t| t.0 == TokenKind::Keyword).collect();
        assert_eq!(kws.len(), 3);
    }

    #[test]
    fn numbers() {
        let toks = tok("42, -3.14, 1e10");
        let nums: Vec<_> = toks.iter().filter(|t| t.0 == TokenKind::Number).collect();
        assert_eq!(nums.len(), 3);
    }

    #[test]
    fn jsonc_comment() {
        let toks = tok("// this is a comment");
        assert_eq!(toks[0].0, TokenKind::Comment);
    }

    #[test]
    fn jsonc_block_comment() {
        let toks = tok("/* inline */ 42");
        assert!(
            toks.iter()
                .any(|t| t.0 == TokenKind::Comment && t.1 == "/* inline */")
        );
        assert!(toks.iter().any(|t| t.0 == TokenKind::Number && t.1 == "42"));

        let (_, still_in) = tokenize_line("/* start", &Language::Json, LineState::Code);
        assert_eq!(still_in, LineState::BlockComment(1));
        let (toks2, done) = tokenize_line("end */ 1", &Language::Json, LineState::BlockComment(1));
        assert_eq!(done, LineState::Code);
        assert_eq!(toks2[0].kind, TokenKind::Comment);
        assert_eq!(&"end */ 1"[..toks2[0].len], "end */");
    }

    #[test]
    fn nested_structure() {
        let toks = tok(r#"{"a": [1, 2]}"#);
        assert!(
            toks.iter()
                .any(|t| t.0 == TokenKind::Attribute && t.1 == r#""a""#)
        );
        assert!(toks.iter().any(|t| t.0 == TokenKind::Number && t.1 == "1"));
    }

    #[test]
    fn no_underscore_separators() {
        let toks = tok("1_000");

        let nums: Vec<_> = toks.iter().filter(|t| t.0 == TokenKind::Number).collect();
        assert_eq!(nums.len(), 1);
        assert_eq!(nums[0].1, "1");

        assert!(toks.iter().any(|t| t.1.starts_with('_')));
    }

    #[test]
    fn decimal_with_exponent() {
        let toks = tok("-3.14e+2");
        let nums: Vec<_> = toks.iter().filter(|t| t.0 == TokenKind::Number).collect();
        assert_eq!(nums.len(), 1);
        assert_eq!(nums[0].1, "-3.14e+2");
    }

    fn only_number(line: &str) -> Vec<String> {
        tok(line)
            .into_iter()
            .filter(|t| t.0 == TokenKind::Number)
            .map(|t| t.1)
            .collect()
    }

    #[test]
    fn json5_single_quoted_string() {
        let toks = tok(r#"{ 'a': 'b' }"#);
        assert!(
            toks.iter()
                .any(|t| t.0 == TokenKind::Attribute && t.1 == "'a'")
        );
        assert!(
            toks.iter()
                .any(|t| t.0 == TokenKind::String && t.1 == "'b'")
        );
    }

    #[test]
    fn json5_unquoted_key() {
        let toks = tok("{ key: 1 }");
        assert!(
            toks.iter()
                .any(|t| t.0 == TokenKind::Attribute && t.1 == "key")
        );
        assert!(toks.iter().any(|t| t.0 == TokenKind::Number && t.1 == "1"));
    }

    #[test]
    fn json5_infinity_and_nan() {
        for lit in ["Infinity", "-Infinity", "+Infinity", "NaN", "-NaN"] {
            assert_eq!(only_number(lit), vec![lit.to_string()], "input {lit:?}");
        }
        let toks = tok("NaNoTech");
        assert!(toks.iter().any(|t| t.0 == TokenKind::Identifier));
        assert!(!toks.iter().any(|t| t.0 == TokenKind::Number));
    }

    #[test]
    fn json5_number_forms() {
        for (line, lit) in [("0x1F", "0x1F"), ("+5", "+5"), (".5", ".5"), ("5.", "5.")] {
            assert_eq!(only_number(line), vec![lit.to_string()], "input {line:?}");
        }
    }
}
