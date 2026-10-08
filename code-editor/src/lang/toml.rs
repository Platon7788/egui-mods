//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use super::{
    NumberOpts, consume_number, is_ident_continue, is_ident_start, scan_ws,
    signed_special_float_len,
};
use crate::lang::{LineState, SyntaxDefinition};
use crate::token::{Token, TokenKind};

const KEYWORDS: &[&str] = &["true", "false"];

pub struct TomlLang;

impl SyntaxDefinition for TomlLang {
    fn name(&self) -> &str {
        "TOML"
    }

    fn tokenize_line(&self, line: &str, state: LineState) -> (Vec<Token>, LineState) {
        tokenize(line, state)
    }

    fn line_comment_prefix(&self) -> Option<&str> {
        Some("#")
    }
    fn block_comment_delimiters(&self) -> Option<(&str, &str)> {
        None
    }

    fn bracket_pairs(&self) -> &[(char, char)] {
        &[('[', ']'), ('{', '}')]
    }

    fn auto_indent_after(&self) -> &[char] {
        &[]
    }
    fn auto_dedent_on(&self) -> &[char] {
        &[]
    }

    fn auto_close_pairs(&self) -> &[(&str, &str)] {
        &[("[", "]"), ("{", "}"), ("\"", "\""), ("'", "'")]
    }
}

fn push(tokens: &mut Vec<Token>, kind: TokenKind, start: usize, len: usize) {
    tokens.push(Token { kind, start, len });
}

fn tokenize(line: &str, state: LineState) -> (Vec<Token>, LineState) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::with_capacity(8);
    let mut i = 0;
    // Все сегменты dotted key разделяют один результат просмотра хвоста.
    let mut key_scan = None;

    if let LineState::Str {
        quote,
        raw,
        triple: true,
        ..
    } = state
    {
        let (end, closed) = scan_triple_close(bytes, 0, quote, !raw);
        if end > 0 {
            push(&mut tokens, TokenKind::String, 0, end);
        }
        i = end;
        if !closed {
            return (tokens, state);
        }
    }

    while i < len {
        let b = bytes[i];

        if b == b' ' || b == b'\t' {
            scan_ws(&mut tokens, bytes, &mut i);
            continue;
        }

        if b == b'#' {
            push(&mut tokens, TokenKind::Comment, i, len - i);
            return (tokens, LineState::Code);
        }

        if b == b'[' && tokens.iter().all(|t| t.kind == TokenKind::Whitespace) {
            let start = i;
            let mut depth = 0i32;
            while i < len {
                depth += match bytes[i] {
                    b'[' => 1,
                    b']' => -1,
                    _ => 0,
                };
                i += 1;
                if depth == 0 {
                    break;
                }
            }
            push(&mut tokens, TokenKind::Attribute, start, i - start);
            continue;
        }

        if b == b'"' || b == b'\'' {
            let quote = b;

            if i + 2 < len && bytes[i + 1] == quote && bytes[i + 2] == quote {
                let raw = quote == b'\'';
                let (end, closed) = scan_triple_close(bytes, i + 3, quote, !raw);
                push(&mut tokens, TokenKind::String, i, end - i);
                i = end;
                if !closed {
                    return (
                        tokens,
                        LineState::Str {
                            quote,
                            raw,
                            hashes: 0,
                            triple: true,
                        },
                    );
                }
                continue;
            }

            let start = i;
            i = scan_quoted_end(bytes, i, quote, quote == b'"');
            let kind = if key_path_reaches_eq(bytes, i, &mut key_scan) {
                TokenKind::Attribute
            } else {
                TokenKind::String
            };
            push(&mut tokens, kind, start, i - start);
            continue;
        }

        if let Some(end) = match_datetime(bytes, i) {
            push(&mut tokens, TokenKind::Number, i, end - i);
            i = end;
            continue;
        }

        if let Some(n) = signed_special_float_len(bytes, i, b"nan") {
            push(&mut tokens, TokenKind::Number, i, n);
            i += n;
            continue;
        }

        if b.is_ascii_digit()
            || ((b == b'-' || b == b'+') && i + 1 < len && bytes[i + 1].is_ascii_digit())
        {
            let start = i;
            if b == b'-' || b == b'+' {
                i += 1;
            }
            consume_number(&mut i, bytes, NumberOpts::RUST_LIKE);
            push(&mut tokens, TokenKind::Number, start, i - start);
            continue;
        }

        if is_ident_start(b) {
            let start = i;
            while i < len && (is_ident_continue(bytes[i]) || bytes[i] == b'-') {
                i += 1;
            }
            let word = &line[start..i];
            let kind = if KEYWORDS.contains(&word) {
                TokenKind::Keyword
            } else if key_path_reaches_eq(bytes, i, &mut key_scan) {
                TokenKind::Attribute
            } else if word == "inf" || word == "nan" {
                TokenKind::Number
            } else {
                TokenKind::Identifier
            };
            push(&mut tokens, kind, start, i - start);
            continue;
        }

        if b == b'=' {
            push(&mut tokens, TokenKind::Operator, i, 1);
            i += 1;
            continue;
        }

        if matches!(b, b'{' | b'}' | b',' | b'.' | b'[' | b']') {
            push(&mut tokens, TokenKind::Punctuation, i, 1);
            i += 1;
            continue;
        }

        let ch_len = line[i..].chars().next().map_or(1, |c| c.len_utf8());
        push(&mut tokens, TokenKind::Identifier, i, ch_len);
        i += ch_len;
    }

    (tokens, LineState::Code)
}

fn scan_triple_close(bytes: &[u8], start: usize, quote: u8, escapes: bool) -> (usize, bool) {
    let len = bytes.len();
    let mut i = start;
    while i < len {
        if escapes && bytes[i] == b'\\' {
            i += if i + 1 < len { 2 } else { 1 };
            continue;
        }
        if bytes[i] == quote && i + 2 < len && bytes[i + 1] == quote && bytes[i + 2] == quote {
            return (i + 3, true);
        }
        i += 1;
    }
    (len, false)
}

fn scan_quoted_end(bytes: &[u8], mut i: usize, quote: u8, escapes: bool) -> usize {
    let len = bytes.len();
    i += 1;
    while i < len && bytes[i] != quote {
        if escapes && bytes[i] == b'\\' && i + 1 < len {
            i += 1;
        }
        i += 1;
    }
    i + usize::from(i < len)
}

fn digits(bytes: &[u8], start: usize, count: usize) -> bool {
    start + count <= bytes.len() && bytes[start..start + count].iter().all(u8::is_ascii_digit)
}

fn match_date(bytes: &[u8], p: usize) -> Option<usize> {
    let dash = |o| bytes.get(p + o) == Some(&b'-');
    (digits(bytes, p, 4)
        && dash(4)
        && digits(bytes, p + 5, 2)
        && dash(7)
        && digits(bytes, p + 8, 2))
    .then_some(p + 10)
}

fn match_time(bytes: &[u8], p: usize) -> Option<usize> {
    if digits(bytes, p, 2)
        && bytes.get(p + 2) == Some(&b':')
        && digits(bytes, p + 3, 2)
        && bytes.get(p + 5) == Some(&b':')
        && digits(bytes, p + 6, 2)
    {
        let mut e = p + 8;
        if bytes.get(e) == Some(&b'.') && digits(bytes, e + 1, 1) {
            e += 1;
            while e < bytes.len() && bytes[e].is_ascii_digit() {
                e += 1;
            }
        }
        Some(e)
    } else {
        None
    }
}

fn match_offset(bytes: &[u8], p: usize) -> Option<usize> {
    match bytes.get(p) {
        Some(&b'Z') | Some(&b'z') => Some(p + 1),
        Some(&b'+') | Some(&b'-')
            if digits(bytes, p + 1, 2)
                && bytes.get(p + 3) == Some(&b':')
                && digits(bytes, p + 4, 2) =>
        {
            Some(p + 6)
        }
        _ => None,
    }
}

fn match_datetime(bytes: &[u8], i: usize) -> Option<usize> {
    let Some(after_date) = match_date(bytes, i) else {
        return match_time(bytes, i);
    };
    let sep_ok = matches!(bytes.get(after_date), Some(&(b'T' | b't' | b' ')));
    match sep_ok.then(|| match_time(bytes, after_date + 1)).flatten() {
        Some(t) => Some(match_offset(bytes, t).unwrap_or(t)),
        None => Some(after_date),
    }
}

fn key_path_reaches_eq(bytes: &[u8], mut j: usize, cached: &mut Option<(usize, bool)>) -> bool {
    if let Some((end, result)) = *cached
        && j <= end
    {
        return result;
    }
    let len = bytes.len();
    let result = loop {
        while j < len && matches!(bytes[j], b' ' | b'\t') {
            j += 1;
        }
        match bytes.get(j) {
            Some(&b'=') => break true,
            Some(&b'.') => {
                j += 1;
                while j < len && matches!(bytes[j], b' ' | b'\t') {
                    j += 1;
                }
                match bytes.get(j) {
                    Some(&q) if matches!(q, b'"' | b'\'') => {
                        j = scan_quoted_end(bytes, j, q, q == b'"');
                    }
                    Some(&c) if is_ident_start(c) => {
                        while j < len && (is_ident_continue(bytes[j]) || bytes[j] == b'-') {
                            j += 1;
                        }
                    }
                    _ => break false,
                }
            }
            _ => break false,
        }
    };
    *cached = Some((j, result));
    result
}

#[cfg(test)]
mod tests {
    use crate::lang::tokenize_line;
    use crate::lang::{Language, LineState};
    use crate::token::TokenKind;
    use TokenKind::*;

    fn lits(line: &str, kind: TokenKind) -> Vec<&str> {
        let (toks, _) = tokenize_line(line, &Language::Toml, LineState::Code);
        toks.iter()
            .filter(|t| t.kind == kind)
            .map(|t| &line[t.start..t.start + t.len])
            .collect()
    }

    #[test]
    fn section_headers() {
        assert_eq!(lits("[package]", Attribute), vec!["[package]"]);
        assert_eq!(lits("[[a.b.c]]", Attribute), vec!["[[a.b.c]]"]);
    }

    #[test]
    fn inline_array_value_is_not_a_section_header() {
        let line = r#"members = ["crate", "app"]"#;
        assert_eq!(lits(line, Punctuation), vec!["[", ",", "]"]);
        assert_eq!(lits(line, Attribute), vec!["members"]);
        assert_eq!(lits(line, String), vec!["\"crate\"", "\"app\""]);
    }

    #[test]
    fn keys_and_values() {
        assert_eq!(lits("name = \"hello\"", Attribute), vec!["name"]);
        assert_eq!(lits("name = \"hello\"", String), vec!["\"hello\""]);

        assert_eq!(lits("my-key = 42", Attribute), vec!["my-key"]);
        assert_eq!(lits("color = red", Identifier), vec!["red"]);
    }

    #[test]
    fn literal_string_no_escape() {
        assert_eq!(lits(r"p = 'C:\t'", String), vec![r"'C:\t'"]);
    }

    #[test]
    fn comment() {
        let (toks, _) = tokenize_line("# comment", &Language::Toml, LineState::Code);
        assert_eq!(toks[0].kind, Comment);
    }

    #[test]
    fn numbers_radix_signs_underscores() {
        for (line, want) in [
            ("x = -0xFF", "-0xFF"),
            ("x = +0xDEAD_BEEF", "+0xDEAD_BEEF"),
            ("x = +0b1010", "+0b1010"),
            ("x = -0o755", "-0o755"),
            ("a = 1_000_000", "1_000_000"),
            ("a = 1.5e10", "1.5e10"),
            ("a = -42", "-42"),
        ] {
            assert_eq!(lits(line, Number), vec![want], "{line:?}");
        }
    }

    #[test]
    fn multiline_triple_strings() {
        let (t1, s1) = tokenize_line("x = \"\"\"start", &Language::Toml, LineState::Code);
        assert!(matches!(s1, LineState::Str { raw: false, .. }));
        assert!(matches!(s1, LineState::Str { triple: true, .. }));
        assert_eq!(t1.last().unwrap().kind, String);
        let (_t2, s2) = tokenize_line("middle", &Language::Toml, s1);
        assert_eq!(s2, s1, "still open on line 2");
        let (t3, s3) = tokenize_line("end\"\"\"", &Language::Toml, s2);
        assert_eq!(s3, LineState::Code);
        assert_eq!(t3[0].kind, String);

        let (_l, ls) = tokenize_line(r"y = '''C:\raw", &Language::Toml, LineState::Code);
        assert!(matches!(ls, LineState::Str { raw: true, .. }));
        let (lt, le) = tokenize_line("done'''", &Language::Toml, ls);
        assert_eq!(le, LineState::Code);
        assert_eq!(lt[0].kind, String);
    }

    #[test]
    fn single_line_triple_closes_immediately() {
        let (_toks, s) = tokenize_line("x = \"\"\"y\"\"\"", &Language::Toml, LineState::Code);
        assert_eq!(s, LineState::Code);
        assert_eq!(lits("x = \"\"\"y\"\"\"", String), vec!["\"\"\"y\"\"\""]);
    }

    #[test]
    fn datetimes_are_numbers() {
        for (line, want) in [
            ("d = 2024-01-01", "2024-01-01"),
            ("t = 07:32:00", "07:32:00"),
            ("t = 07:32:00.999", "07:32:00.999"),
            ("dt = 2024-01-01T07:32:00", "2024-01-01T07:32:00"),
            ("dt = 2024-01-01T07:32:00Z", "2024-01-01T07:32:00Z"),
            ("z = 2024-01-01T07:32:00+07:00", "2024-01-01T07:32:00+07:00"),
            ("s = 2024-01-01 07:32:00", "2024-01-01 07:32:00"),
        ] {
            assert_eq!(lits(line, Number), vec![want], "{line:?}");
        }
    }

    #[test]
    fn dotted_key_every_segment_is_attribute() {
        assert_eq!(lits("a.b.c = 1", Attribute), vec!["a", "b", "c"]);
        assert_eq!(lits("a.b.c = 1", Punctuation), vec![".", "."]);
        assert_eq!(lits(r#""q key" = 1"#, Attribute), vec![r#""q key""#]);
        assert_eq!(lits("'lit key' = 1", Attribute), vec!["'lit key'"]);
        assert_eq!(lits(r#"a."b".c = 1"#, Attribute), vec!["a", r#""b""#, "c"]);
        assert_eq!(lits(r#"a."b".c = 1"#, Punctuation), vec![".", "."]);
        assert_eq!(lits(r#"x = "not a key""#, String), vec![r#""not a key""#]);
    }

    #[test]
    fn special_floats_are_numbers() {
        for (line, want) in [
            ("x = inf", "inf"),
            ("x = +inf", "+inf"),
            ("x = -inf", "-inf"),
            ("x = nan", "nan"),
            ("x = +nan", "+nan"),
            ("x = -nan", "-nan"),
        ] {
            assert_eq!(lits(line, Number), vec![want], "{line:?}");
        }
    }
}
