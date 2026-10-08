//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::{NumberOpts, consume_number, is_ident_continue, is_ident_start, scan_until, scan_ws};
use crate::lang::{LineState, SyntaxDefinition};
use crate::token::{Token, TokenKind};
use std::collections::HashSet;
use std::sync::OnceLock;

const KEYWORDS: &[&str] = &[
    "SELECT",
    "FROM",
    "WHERE",
    "INSERT",
    "INTO",
    "VALUES",
    "UPDATE",
    "SET",
    "DELETE",
    "CREATE",
    "ALTER",
    "DROP",
    "TABLE",
    "INDEX",
    "VIEW",
    "JOIN",
    "INNER",
    "LEFT",
    "RIGHT",
    "FULL",
    "OUTER",
    "ON",
    "AS",
    "AND",
    "OR",
    "NOT",
    "NULL",
    "IS",
    "IN",
    "LIKE",
    "BETWEEN",
    "GROUP",
    "BY",
    "ORDER",
    "HAVING",
    "LIMIT",
    "OFFSET",
    "UNION",
    "ALL",
    "DISTINCT",
    "COUNT",
    "SUM",
    "AVG",
    "MIN",
    "MAX",
    "PRIMARY",
    "KEY",
    "FOREIGN",
    "REFERENCES",
    "DEFAULT",
    "UNIQUE",
    "CHECK",
    "CONSTRAINT",
    "CASCADE",
    "INT",
    "INTEGER",
    "BIGINT",
    "SMALLINT",
    "VARCHAR",
    "CHAR",
    "TEXT",
    "BOOLEAN",
    "DATE",
    "TIMESTAMP",
    "DECIMAL",
    "NUMERIC",
    "FLOAT",
    "DOUBLE",
    "SERIAL",
    "CASE",
    "WHEN",
    "THEN",
    "ELSE",
    "END",
    "EXISTS",
    "TRUE",
    "FALSE",
    "BEGIN",
    "COMMIT",
    "ROLLBACK",
    "TRANSACTION",
    "WITH",
    "RETURNING",
    "IF",
];

fn keywords_set() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| KEYWORDS.iter().copied().collect())
}

pub struct SqlLang;

impl SyntaxDefinition for SqlLang {
    fn name(&self) -> &str {
        "SQL"
    }

    fn tokenize_line(&self, line: &str, state: LineState) -> (Vec<Token>, LineState) {
        let in_bc = matches!(state, LineState::BlockComment(_));
        let (tokens, still_open) = tokenize(line, in_bc);
        let end = if still_open {
            LineState::BlockComment(1)
        } else {
            LineState::Code
        };
        (tokens, end)
    }

    fn line_comment_prefix(&self) -> Option<&str> {
        Some("--")
    }
    fn block_comment_delimiters(&self) -> Option<(&str, &str)> {
        Some(("/*", "*/"))
    }

    fn bracket_pairs(&self) -> &[(char, char)] {
        &[('(', ')')]
    }

    fn auto_indent_after(&self) -> &[char] {
        &[]
    }
    fn auto_dedent_on(&self) -> &[char] {
        &[]
    }

    fn auto_close_pairs(&self) -> &[(&str, &str)] {
        &[("(", ")"), ("'", "'"), ("\"", "\"")]
    }
}

fn tokenize(line: &str, mut in_block_comment: bool) -> (Vec<Token>, bool) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::with_capacity(16);
    let mut i = 0;

    if in_block_comment && !line.is_empty() {
        let start = i;
        if scan_until(bytes, &mut i, b"*/") {
            in_block_comment = false;
        }
        tokens.push(Token {
            kind: TokenKind::Comment,
            start,
            len: i - start,
        });
    }

    while i < len {
        let b = bytes[i];

        if b == b' ' || b == b'\t' {
            scan_ws(&mut tokens, bytes, &mut i);
            continue;
        }

        if b == b'-' && i + 1 < len && bytes[i + 1] == b'-' {
            tokens.push(Token {
                kind: TokenKind::Comment,
                start: i,
                len: len - i,
            });
            return (tokens, in_block_comment);
        }

        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            if !scan_until(bytes, &mut i, b"*/") {
                in_block_comment = true;
            }
            tokens.push(Token {
                kind: TokenKind::Comment,
                start,
                len: i - start,
            });
            continue;
        }

        if b == b'\'' {
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\'' {
                    if i + 1 < len && bytes[i + 1] == b'\'' {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            tokens.push(Token {
                kind: TokenKind::String,
                start,
                len: i - start,
            });
            continue;
        }

        if b == b'"' || b == b'`' {
            let quote = b;
            let start = i;
            i += 1;
            while i < len && bytes[i] != quote {
                i += 1;
            }
            if i < len {
                i += 1;
            }
            tokens.push(Token {
                kind: TokenKind::Identifier,
                start,
                len: i - start,
            });
            continue;
        }

        if b.is_ascii_digit() {
            let start = i;
            consume_number(&mut i, bytes, NumberOpts::JSON);
            tokens.push(Token {
                kind: TokenKind::Number,
                start,
                len: i - start,
            });
            continue;
        }

        if is_ident_start(b) {
            let start = i;
            while i < len && is_ident_continue(bytes[i]) {
                i += 1;
            }
            let word = &line[start..i];

            let word_upper: String;
            let word_uc = if word.bytes().any(|c| c.is_ascii_lowercase()) {
                word_upper = word.to_ascii_uppercase();
                word_upper.as_str()
            } else {
                word
            };
            let kind = if keywords_set().contains(word_uc) {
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

        match b {
            b'<' => {
                let n = if i + 1 < len && (bytes[i + 1] == b'=' || bytes[i + 1] == b'>') {
                    2
                } else {
                    1
                };
                tokens.push(Token {
                    kind: TokenKind::Operator,
                    start: i,
                    len: n,
                });
                i += n;
                continue;
            }
            b'>' | b'!' => {
                let n = if i + 1 < len && bytes[i + 1] == b'=' {
                    2
                } else {
                    1
                };
                tokens.push(Token {
                    kind: TokenKind::Operator,
                    start: i,
                    len: n,
                });
                i += n;
                continue;
            }
            b'=' | b'+' | b'-' | b'*' | b'/' | b'%' => {
                tokens.push(Token {
                    kind: TokenKind::Operator,
                    start: i,
                    len: 1,
                });
                i += 1;
                continue;
            }
            _ => {}
        }

        if matches!(b, b'(' | b')' | b',' | b';' | b'.') {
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

#[cfg(test)]
mod tests {
    use crate::lang::tokenize_line;
    use crate::lang::{Language, LineState};
    use crate::token::TokenKind;

    fn tok(line: &str) -> Vec<(TokenKind, String)> {
        let (tokens, _) = tokenize_line(line, &Language::Sql, LineState::Code);
        tokens
            .iter()
            .map(|t| (t.kind, line[t.start..t.start + t.len].to_string()))
            .collect()
    }

    #[test]
    fn keywords_case_insensitive() {
        for kw in ["SELECT", "select", "Select"] {
            let toks = tok(&format!("{kw} *"));
            assert!(
                toks.iter().any(|t| t.0 == TokenKind::Keyword && t.1 == kw),
                "expected keyword for {kw:?}"
            );
        }
    }

    #[test]
    fn line_comment() {
        let toks = tok("SELECT 1 -- trailing");
        assert!(
            toks.iter()
                .any(|t| t.0 == TokenKind::Comment && t.1 == "-- trailing")
        );
    }

    #[test]
    fn block_comment_inline() {
        let toks = tok("a /* c */ b");
        assert!(
            toks.iter()
                .any(|t| t.0 == TokenKind::Comment && t.1 == "/* c */")
        );
    }

    #[test]
    fn block_comment_unterminated_runs_to_eol() {
        let toks = tok("x /* open");
        assert!(
            toks.iter()
                .any(|t| t.0 == TokenKind::Comment && t.1 == "/* open")
        );
    }

    #[test]
    fn block_comment_carries_across_lines() {
        let (_t1, st1) = tokenize_line("SELECT 1 /* open", &Language::Sql, LineState::Code);
        assert_eq!(st1, LineState::BlockComment(1));

        let (t2, st2) = tokenize_line("still inside the comment", &Language::Sql, st1);
        assert_eq!(st2, LineState::BlockComment(1));
        assert!(t2.iter().all(|t| t.kind == TokenKind::Comment));

        let line3 = "*/ SELECT 1";
        let (t3, st3) = tokenize_line(line3, &Language::Sql, st2);
        assert_eq!(st3, LineState::Code);
        assert!(t3.iter().any(|t| t.kind == TokenKind::Comment));
        assert!(
            t3.iter()
                .any(|t| t.kind == TokenKind::Keyword
                    && &line3[t.start..t.start + t.len] == "SELECT")
        );
    }

    #[test]
    fn string_with_doubled_quote() {
        let line = "'it''s ok'";
        let toks = tok(line);
        assert_eq!(toks.len(), 1);
        assert_eq!(toks[0].0, TokenKind::String);
        assert_eq!(toks[0].1, line);
    }

    #[test]
    fn quoted_identifier() {
        let toks = tok("\"my col\" + `other`");
        let idents: Vec<_> = toks
            .iter()
            .filter(|t| t.0 == TokenKind::Identifier)
            .map(|t| t.1.clone())
            .collect();
        assert!(idents.contains(&"\"my col\"".to_string()));
        assert!(idents.contains(&"`other`".to_string()));
    }

    #[test]
    fn operators() {
        let toks = tok("a <= b <> c != d >= 1");
        let ops: Vec<_> = toks
            .iter()
            .filter(|t| t.0 == TokenKind::Operator)
            .map(|t| t.1.clone())
            .collect();
        assert!(ops.contains(&"<=".to_string()));
        assert!(ops.contains(&"<>".to_string()));
        assert!(ops.contains(&"!=".to_string()));
        assert!(ops.contains(&">=".to_string()));
    }

    #[test]
    fn number_literal() {
        let toks = tok("WHERE price > 3.14");
        assert!(
            toks.iter()
                .any(|t| t.0 == TokenKind::Number && t.1 == "3.14")
        );
    }
}
