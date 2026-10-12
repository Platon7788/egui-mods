//! SQL: ключевые слова без учёта регистра, строки `'...'` (в том числе
//! многострочные), dollar-quoted тела Postgres, комментарии `--` и `/* */`.

use super::common::{
    Escape, NumberStyle, char_len_at, find_end, fold_ascii, is_ident_continue, is_ident_start,
    push, scan_ident, scan_number, scan_quoted,
};
use super::state::Tag;
use super::State;
use crate::token::{Token, TokenKind};

#[cfg(test)]
mod tests;

/// Лексер SQL.
pub struct SqlLang;

builtin_syntax!(SqlLang, "SQL", indent = [], tokenize);

fn is_keyword(word: &str) -> bool {
    let mut buf = [0; 16];
    fold_ascii(word, true, &mut buf).is_some_and(|word| {
        matches!(
            word,
            "SELECT"
                | "FROM"
                | "WHERE"
                | "INSERT"
                | "INTO"
                | "VALUES"
                | "UPDATE"
                | "SET"
                | "DELETE"
                | "CREATE"
                | "ALTER"
                | "DROP"
                | "TABLE"
                | "INDEX"
                | "VIEW"
                | "JOIN"
                | "INNER"
                | "LEFT"
                | "RIGHT"
                | "FULL"
                | "OUTER"
                | "ON"
                | "AS"
                | "AND"
                | "OR"
                | "NOT"
                | "NULL"
                | "IS"
                | "IN"
                | "LIKE"
                | "BETWEEN"
                | "GROUP"
                | "BY"
                | "ORDER"
                | "HAVING"
                | "LIMIT"
                | "OFFSET"
                | "UNION"
                | "ALL"
                | "DISTINCT"
                | "COUNT"
                | "SUM"
                | "AVG"
                | "MIN"
                | "MAX"
                | "PRIMARY"
                | "KEY"
                | "FOREIGN"
                | "REFERENCES"
                | "DEFAULT"
                | "UNIQUE"
                | "CHECK"
                | "CONSTRAINT"
                | "CASCADE"
                | "INT"
                | "INTEGER"
                | "BIGINT"
                | "SMALLINT"
                | "VARCHAR"
                | "CHAR"
                | "TEXT"
                | "BOOLEAN"
                | "DATE"
                | "TIMESTAMP"
                | "DECIMAL"
                | "NUMERIC"
                | "FLOAT"
                | "DOUBLE"
                | "SERIAL"
                | "CASE"
                | "WHEN"
                | "THEN"
                | "ELSE"
                | "END"
                | "EXISTS"
                | "TRUE"
                | "FALSE"
                | "BEGIN"
                | "COMMIT"
                | "ROLLBACK"
                | "TRANSACTION"
                | "WITH"
                | "RETURNING"
                | "IF"
        )
    })
}

/// Конец закрывающего `$tag$` начиная с `from`.
fn find_dollar_close(bytes: &[u8], from: usize, tag: &[u8]) -> Option<usize> {
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b'$'
            && bytes[i + 1..].starts_with(tag)
            && bytes.get(i + 1 + tag.len()) == Some(&b'$')
        {
            return Some(i + tag.len() + 2);
        }
        i += 1;
    }
    None
}

/// Открывающий `$tag$` в позиции `i`: диапазон tag и позиция после него.
fn dollar_open(bytes: &[u8], i: usize) -> Option<(usize, usize)> {
    // `a$b$` — часть идентификатора, а не начало строки.
    if i > 0 && is_ident_continue(bytes[i - 1]) {
        return None;
    }
    let start = i + 1;
    let end = if bytes.get(start).copied().is_some_and(is_ident_start) {
        scan_ident(bytes, start)
    } else {
        start
    };
    (bytes.get(end) == Some(&b'$')).then_some((start, end))
}

fn tokenize(line: &str, state: State) -> (Vec<Token>, State) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(16);
    let mut i = 0;

    match state {
        State::BlockComment(_) => match find_end(bytes, 0, b"*/") {
            Some(end) => {
                push(&mut out, TokenKind::Comment, 0, end);
                i = end;
            }
            None => {
                push(&mut out, TokenKind::Comment, 0, len);
                return (out, state);
            }
        },
        State::Quoted { quote: b'\'' } => {
            let (end, closed) = scan_quoted(bytes, 0, b'\'', Escape::Doubled);
            push(&mut out, TokenKind::String, 0, end);
            if !closed {
                return (out, state);
            }
            i = end;
        }
        State::Dollar { tag } => match find_dollar_close(bytes, 0, tag.as_bytes()) {
            Some(end) => {
                push(&mut out, TokenKind::String, 0, end);
                i = end;
            }
            None => {
                push(&mut out, TokenKind::String, 0, len);
                return (out, state);
            }
        },
        _ => {}
    }

    while i < len {
        let b = bytes[i];
        let next = bytes.get(i + 1).copied();
        match b {
            b' ' | b'\t' => i += 1,
            b'-' if next == Some(b'-') => {
                push(&mut out, TokenKind::Comment, i, len);
                break;
            }
            b'/' if next == Some(b'*') => match find_end(bytes, i + 2, b"*/") {
                Some(end) => {
                    push(&mut out, TokenKind::Comment, i, end);
                    i = end;
                }
                None => {
                    push(&mut out, TokenKind::Comment, i, len);
                    return (out, State::BlockComment(1));
                }
            },
            b'\'' => {
                let (end, closed) = scan_quoted(bytes, i + 1, b'\'', Escape::Doubled);
                push(&mut out, TokenKind::String, i, end);
                if !closed {
                    return (out, State::Quoted { quote: b'\'' });
                }
                i = end;
            }
            // Квотированные идентификаторы рисуются обычным цветом.
            b'"' | b'`' => i = scan_quoted(bytes, i + 1, b, Escape::None).0,
            b'$' if next.is_some_and(|n| n.is_ascii_digit()) => {
                let end = scan_number(bytes, i + 1, NumberStyle::DECIMAL);
                push(&mut out, TokenKind::MacroCall, i, end);
                i = end;
            }
            b'$' => {
                let open = dollar_open(bytes, i).and_then(|(start, end)| {
                    Tag::new(&bytes[start..end]).map(|tag| (tag, end + 1))
                });
                if let Some((tag, body)) = open {
                    match find_dollar_close(bytes, body, tag.as_bytes()) {
                        Some(end) => {
                            push(&mut out, TokenKind::String, i, end);
                            i = end;
                        }
                        None => {
                            push(&mut out, TokenKind::String, i, len);
                            return (out, State::Dollar { tag });
                        }
                    }
                } else {
                    i += 1;
                }
            }
            b'0'..=b'9' => {
                let end = scan_number(bytes, i, NumberStyle::DECIMAL);
                push(&mut out, TokenKind::Number, i, end);
                i = end.max(i + 1);
            }
            _ if is_ident_start(b) => {
                let end = scan_ident(bytes, i);
                if is_keyword(&line[i..end]) {
                    push(&mut out, TokenKind::Keyword, i, end);
                }
                i = end;
            }
            b'<' | b'>' | b'!' | b'|' | b':' | b'=' | b'+' | b'-' | b'*' | b'/' | b'%' => {
                let n = match (b, next) {
                    (b'<', Some(b'=' | b'>')) | (b'>' | b'!', Some(b'=')) => 2,
                    (b'|', Some(b'|')) | (b':', Some(b':')) => 2,
                    (b':' | b'!' | b'|', _) => 0,
                    _ => 1,
                };
                push(&mut out, TokenKind::Operator, i, i + n);
                i += n.max(1);
            }
            b'(' | b')' | b',' | b';' | b'.' => {
                push(&mut out, TokenKind::Punctuation, i, i + 1);
                i += 1;
            }
            _ => i += char_len_at(bytes, i),
        }
    }
    (out, State::Code)
}
