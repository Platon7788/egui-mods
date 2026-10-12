//! Общие примитивы лексеров.
//!
//! Единые соглашения: функции работают над `&[u8]` строки, принимают позицию
//! `i` и возвращают новую позицию (или `(позиция, флаг)`); аргументы всегда в
//! порядке `(bytes, позиция, параметры)`. Позиции остаются на границах UTF-8,
//! если вход на границе: сканируются только ASCII-разделители, а символы вне
//! ASCII пропускаются целиком через [`char_len_at`].

use crate::token::{Token, TokenKind};

/// Добавляет токен `[start, end)`; пустые диапазоны пропускаются.
#[inline]
pub(crate) fn push(out: &mut Vec<Token>, kind: TokenKind, start: usize, end: usize) {
    if end > start {
        out.push(Token {
            kind,
            start,
            len: end - start,
        });
    }
}

#[inline]
pub(crate) fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

#[inline]
pub(crate) fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Конец идентификатора `[A-Za-z0-9_]*`, начиная с `i`.
#[inline]
pub(crate) fn scan_ident(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && is_ident_continue(bytes[i]) {
        i += 1;
    }
    i
}

/// Позиция после пробелов и табуляций, начиная с `i`.
#[inline]
pub(crate) fn skip_blanks(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
        i += 1;
    }
    i
}

/// Первый байт после пробелов и табуляций, начиная с `i`.
#[inline]
pub(crate) fn next_non_blank(bytes: &[u8], i: usize) -> Option<u8> {
    bytes.get(skip_blanks(bytes, i)).copied()
}

/// Длина в байтах символа UTF-8, начинающегося в позиции `i < bytes.len()`.
/// Для остатка вне ASCII нужен целый символ, чтобы токены не резали UTF-8.
#[inline]
pub(crate) fn char_len_at(bytes: &[u8], i: usize) -> usize {
    let n = match bytes[i] {
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        _ => 1,
    };
    n.min(bytes.len() - i)
}

/// Нечётное число `\` в конце строки: последний `\` экранирует перевод строки.
pub(crate) fn ends_with_odd_backslashes(bytes: &[u8]) -> bool {
    bytes.iter().rev().take_while(|&&b| b == b'\\').count() % 2 == 1
}

/// Как внутри кавычек обрабатывается экранирование.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Escape {
    /// Кавычка заканчивает строку всегда (TOML literal, SQL-идентификатор).
    None,
    /// `\` экранирует следующий байт.
    Backslash,
    /// Удвоенная кавычка — литеральная кавычка (SQL, YAML `'...'`).
    Doubled,
}

/// Конец закавыченного фрагмента. `from` — позиция сразу после открывающей
/// кавычки. Возвращает позицию после закрывающей кавычки либо `bytes.len()`,
/// и признак «закрыто».
pub(crate) fn scan_quoted(bytes: &[u8], from: usize, quote: u8, escape: Escape) -> (usize, bool) {
    let len = bytes.len();
    let mut i = from;
    while i < len {
        let b = bytes[i];
        if b == quote {
            if escape == Escape::Doubled && bytes.get(i + 1) == Some(&quote) {
                i += 2;
                continue;
            }
            return (i + 1, true);
        }
        if b == b'\\' && escape == Escape::Backslash {
            i = (i + 2).min(len);
            continue;
        }
        i += 1;
    }
    (len, false)
}

/// Raw string Rust/RON: тело до `"` + `hashes` решёток. `from` — после `"`.
pub(crate) fn scan_raw_string(bytes: &[u8], from: usize, hashes: usize) -> (usize, bool) {
    let len = bytes.len();
    let mut i = from;
    while i < len {
        if bytes[i] == b'"' {
            let tail = &bytes[i + 1..];
            if tail.len() >= hashes && tail[..hashes].iter().all(|&b| b == b'#') {
                return (i + 1 + hashes, true);
            }
        }
        i += 1;
    }
    (len, false)
}

/// Позиция сразу после первого вхождения `needle` начиная с `from`.
pub(crate) fn find_end(bytes: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    if from > bytes.len() {
        return None;
    }
    bytes[from..]
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|offset| from + offset + needle.len())
}

/// Вложенный блочный комментарий `/* */` с глубиной `depth` (≥ 1 внутри).
/// Возвращает позицию и оставшуюся глубину; 0 означает «закрыт».
pub(crate) fn scan_nested_comment(bytes: &[u8], mut i: usize, mut depth: usize) -> (usize, usize) {
    let len = bytes.len();
    while i < len {
        match bytes[i..] {
            [b'/', b'*', ..] => {
                depth = depth.saturating_add(1);
                i += 2;
            }
            [b'*', b'/', ..] => {
                depth = depth.saturating_sub(1);
                i += 2;
                if depth == 0 {
                    break;
                }
            }
            _ => i += 1,
        }
    }
    (i, depth)
}

/// Конец char literal Rust/RON/Rhai (`'a'`, `'\n'`, `'\u{1F600}'`) либо `None`.
pub(crate) fn scan_char_literal(line: &str, i: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let len = bytes.len();
    if i + 1 >= len || bytes[i] != b'\'' {
        return None;
    }
    let mut p = i + 1;
    if bytes[p] == b'\\' {
        p += 1;
        if p >= len {
            return None;
        }
        match bytes[p] {
            b'x' => {
                p += 1;
                let mut count = 0;
                while count < 2 && p < len && bytes[p].is_ascii_hexdigit() {
                    p += 1;
                    count += 1;
                }
            }
            b'u' => {
                p += 1;
                if bytes.get(p) == Some(&b'{') {
                    p += 1;
                    let mut digits = 0;
                    while digits < 6 && p < len && bytes[p].is_ascii_hexdigit() {
                        p += 1;
                        digits += 1;
                    }
                    if bytes.get(p) == Some(&b'}') {
                        p += 1;
                    }
                }
            }
            _ => p += char_len_at(bytes, p),
        }
    } else {
        p += char_len_at(bytes, p);
    }
    (bytes.get(p) == Some(&b'\'')).then_some(p + 1)
}

/// Какие префиксы системы счисления понимает числовой литерал.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Radix {
    /// Только десятичные.
    Decimal,
    /// `0x`.
    Hex,
    /// `0x`, `0b`, `0o`.
    All,
}

/// Правила числового литерала.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NumberStyle {
    /// `_` внутри цифр.
    pub underscore: bool,
    pub radix: Radix,
    /// Дробная часть и экспонента `e`.
    pub float: bool,
    /// `5.` — десятичная точка без цифр после неё (но не `5..`).
    pub trailing_dot: bool,
    /// Шестнадцатеричная дробь и экспонента `p` (Lua, C).
    pub hex_float: bool,
    /// После числа поглощать суффикс типа (`1u32`, `2.5f64`).
    pub suffix: bool,
    /// Десятичная часть может содержать hex-цифры (ассемблер: `0FFh`).
    pub hex_digits: bool,
}

impl NumberStyle {
    /// Десятичные целые и дроби: SQL, Dockerfile.
    pub(crate) const DECIMAL: Self = Self {
        underscore: false,
        radix: Radix::Decimal,
        float: true,
        trailing_dot: false,
        hex_float: false,
        suffix: false,
        hex_digits: false,
    };
    /// Rust, RON, Rhai, TOML, YAML, INI.
    pub(crate) const RUST: Self = Self {
        underscore: true,
        radix: Radix::All,
        float: true,
        trailing_dot: false,
        hex_float: false,
        suffix: false,
        hex_digits: false,
    };
    /// JSON5: только `0x`, `5.` допустимо.
    pub(crate) const JSON5: Self = Self {
        underscore: false,
        radix: Radix::Hex,
        float: true,
        trailing_dot: true,
        hex_float: false,
        suffix: false,
        hex_digits: false,
    };
    /// Lua 5.4: `0x`, hex-дроби, `5.`.
    pub(crate) const LUA: Self = Self {
        underscore: false,
        radix: Radix::Hex,
        float: true,
        trailing_dot: true,
        hex_float: true,
        suffix: false,
        hex_digits: false,
    };
    /// Ассемблер: `0x`, `0b`, `0o`, суффиксные hex-цифры.
    pub(crate) const ASM: Self = Self {
        underscore: true,
        radix: Radix::All,
        float: true,
        trailing_dot: false,
        hex_float: false,
        suffix: false,
        hex_digits: true,
    };
}

fn skip_digits(bytes: &[u8], mut i: usize, base: u32, underscore: bool) -> usize {
    while let Some(&b) = bytes.get(i) {
        let ok = match base {
            2 => matches!(b, b'0' | b'1'),
            8 => matches!(b, b'0'..=b'7'),
            16 => b.is_ascii_hexdigit(),
            _ => b.is_ascii_digit(),
        };
        if !(ok || (underscore && b == b'_')) {
            break;
        }
        i += 1;
    }
    i
}

/// Экспонента `e`/`p` со знаком; поглощается только при наличии цифры.
fn skip_exponent(bytes: &[u8], i: usize, markers: [u8; 2]) -> usize {
    if bytes.get(i).is_some_and(|b| markers.contains(b)) {
        let mut j = i + 1;
        if matches!(bytes.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        if bytes.get(j).is_some_and(u8::is_ascii_digit) {
            return skip_digits(bytes, j, 10, false);
        }
    }
    i
}

/// Конец числового литерала, начинающегося в `start` (без знака).
/// Если числа нет, возвращает `start`.
pub(crate) fn scan_number(bytes: &[u8], start: usize, style: NumberStyle) -> usize {
    let mut i = start;
    if style.radix != Radix::Decimal && bytes.get(i) == Some(&b'0') {
        let base = match bytes.get(i + 1).map(u8::to_ascii_lowercase) {
            Some(b'x') => 16,
            Some(b'b') if style.radix == Radix::All => 2,
            Some(b'o') if style.radix == Radix::All => 8,
            _ => 0,
        };
        if base != 0 {
            let digits = skip_digits(bytes, i + 2, base, style.underscore);
            let has_digit = bytes[i + 2..digits].iter().any(|&b| b != b'_');
            if has_digit || (base == 16 && style.hex_float && bytes.get(i + 2) == Some(&b'.')) {
                i = digits;
                if style.hex_float && base == 16 {
                    if bytes.get(i) == Some(&b'.') && bytes.get(i + 1) != Some(&b'.') {
                        i = skip_digits(bytes, i + 1, 16, false);
                    }
                    i = skip_exponent(bytes, i, *b"pP");
                }
                if style.suffix {
                    i = scan_ident(bytes, i);
                }
                return i;
            }
        }
    }
    let base = if style.hex_digits { 16 } else { 10 };
    i = skip_digits(bytes, i, base, style.underscore);
    let had_digits = i > start;
    if style.float {
        if bytes.get(i) == Some(&b'.') {
            if bytes.get(i + 1).is_some_and(u8::is_ascii_digit) {
                i = skip_digits(bytes, i + 1, 10, style.underscore);
            } else if style.trailing_dot && had_digits && bytes.get(i + 1) != Some(&b'.') {
                i += 1;
            }
        }
        if i > start {
            i = skip_exponent(bytes, i, *b"eE");
        }
    }
    if style.suffix && i > start {
        i = scan_ident(bytes, i);
    }
    i
}

/// Двухсимвольные операторы, общие для Rust и Rhai.
pub(crate) const C_OPERATORS: &[[u8; 2]] = &[
    *b"==", *b"!=", *b"<=", *b">=", *b"->", *b"=>", *b"&&", *b"||", *b"<<", *b">>", *b"+=", *b"-=",
    *b"*=", *b"/=", *b"%=", *b"&=", *b"|=", *b"^=",
];

/// Длина оператора C-подобного языка в позиции `i` (0, если это не оператор).
/// `extra` добавляет языковые двухсимвольные операторы к [`C_OPERATORS`].
pub(crate) fn scan_operator(bytes: &[u8], i: usize, extra: &[[u8; 2]]) -> usize {
    let first = bytes[i];
    if !matches!(
        first,
        b'+' | b'-' | b'*' | b'/' | b'%' | b'=' | b'!' | b'<' | b'>' | b'&' | b'|' | b'^' | b'~'
    ) {
        return 0;
    }
    let Some(&second) = bytes.get(i + 1) else {
        return 1;
    };
    let pair = [first, second];
    if C_OPERATORS.contains(&pair) || extra.contains(&pair) {
        // `<<=` и `>>=`.
        if matches!(pair, [b'<', b'<'] | [b'>', b'>']) && bytes.get(i + 2) == Some(&b'=') {
            return 3;
        }
        return 2;
    }
    1
}

/// `..` либо `..=` в позиции `i`: длина оператора диапазона или 0.
pub(crate) fn scan_range_operator(bytes: &[u8], i: usize) -> usize {
    if bytes[i..].starts_with(b"..") {
        if bytes.get(i + 2) == Some(&b'=') {
            3
        } else {
            2
        }
    } else {
        0
    }
}

/// `+inf`/`-nan` и подобное: длина (4) либо `None`.
pub(crate) fn signed_special_float_len(bytes: &[u8], i: usize, nan: &[u8]) -> Option<usize> {
    if !matches!(bytes.get(i), Some(b'+' | b'-')) || i + 4 > bytes.len() {
        return None;
    }
    let seg = &bytes[i + 1..i + 4];
    ((seg == b"inf" || seg == nan) && bytes.get(i + 4).is_none_or(|&b| !is_ident_continue(b)))
        .then_some(4)
}

/// Слово в ASCII-регистре без аллокации; `None`, если оно длиннее буфера
/// (такое слово заведомо не ключевое).
pub(crate) fn fold_ascii<'a, const N: usize>(
    word: &str,
    upper: bool,
    buf: &'a mut [u8; N],
) -> Option<&'a str> {
    let bytes = word.as_bytes();
    if bytes.len() > N {
        return None;
    }
    for (dst, src) in buf.iter_mut().zip(bytes) {
        *dst = if upper {
            src.to_ascii_uppercase()
        } else {
            src.to_ascii_lowercase()
        };
    }
    std::str::from_utf8(&buf[..bytes.len()]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(text: &str, style: NumberStyle) -> &str {
        &text[..scan_number(text.as_bytes(), 0, style)]
    }

    #[test]
    fn ident_predicates() {
        assert!(is_ident_start(b'a') && is_ident_start(b'_') && !is_ident_start(b'1'));
        assert!(is_ident_continue(b'9') && !is_ident_continue(b'-'));
        assert_eq!(scan_ident(b"abc_9-x", 0), 5);
    }

    #[test]
    fn blanks_and_lookahead() {
        assert_eq!(skip_blanks(b"  \tx", 0), 3);
        assert_eq!(next_non_blank(b"key  : v", 3), Some(b':'));
        assert_eq!(next_non_blank(b"key  ", 3), None);
    }

    #[test]
    fn char_len_covers_whole_utf8_characters() {
        let text = "aé世😀";
        let bytes = text.as_bytes();
        assert_eq!(char_len_at(bytes, 0), 1);
        assert_eq!(char_len_at(bytes, 1), 2);
        assert_eq!(char_len_at(bytes, 3), 3);
        assert_eq!(char_len_at(bytes, 6), 4);
    }

    #[test]
    fn odd_trailing_backslashes() {
        assert!(ends_with_odd_backslashes(b"a\\"));
        assert!(!ends_with_odd_backslashes(b"a\\\\"));
        assert!(ends_with_odd_backslashes(b"a\\\\\\"));
        assert!(!ends_with_odd_backslashes(b""));
    }

    #[test]
    fn quoted_scanning_by_escape_mode() {
        assert_eq!(
            scan_quoted(br#"ab\"c" x"#, 0, b'"', Escape::Backslash),
            (6, true)
        );
        assert_eq!(
            scan_quoted(br#"ab\"c" x"#, 0, b'"', Escape::None),
            (4, true)
        );
        assert_eq!(
            scan_quoted(b"it''s' x", 0, b'\'', Escape::Doubled),
            (6, true)
        );
        assert_eq!(scan_quoted(b"open", 0, b'"', Escape::Backslash), (4, false));
        assert_eq!(scan_quoted(b"x\\", 0, b'"', Escape::Backslash), (2, false));
    }

    #[test]
    fn raw_string_needs_all_hashes() {
        assert_eq!(scan_raw_string(b"a\"#b\"##", 0, 2), (7, true));
        assert_eq!(scan_raw_string(b"a\"#", 0, 2), (3, false));
        assert_eq!(scan_raw_string(b"a\"", 0, 0), (2, true));
    }

    #[test]
    fn find_end_locates_needle() {
        assert_eq!(find_end(b"ab-->c", 0, b"-->"), Some(5));
        assert_eq!(find_end(b"ab--", 0, b"-->"), None);
        assert_eq!(find_end(b"ab", 5, b"-->"), None);
    }

    #[test]
    fn nested_comment_depth() {
        let b = b"/* a /* b */ c */";
        assert_eq!(scan_nested_comment(b, 2, 1), (b.len(), 0));
        assert_eq!(scan_nested_comment(b"/* a /* b", 2, 1), (9, 2));
        let b = b" still */ after";
        let (end, depth) = scan_nested_comment(b, 0, 1);
        assert_eq!((depth, &b[end..]), (0, &b" after"[..]));
    }

    #[test]
    fn char_literals() {
        assert_eq!(scan_char_literal("'a'", 0), Some(3));
        assert_eq!(scan_char_literal(r"'\n'", 0), Some(4));
        assert_eq!(scan_char_literal(r"'\x41'", 0), Some(6));
        assert_eq!(scan_char_literal("'é'", 0), Some(4));
        assert_eq!(scan_char_literal("'a", 0), None);
        assert_eq!(scan_char_literal("'abc", 0), None);
    }

    #[test]
    fn numbers_by_style() {
        assert_eq!(number("0xDEAD_BEEF+1", NumberStyle::RUST), "0xDEAD_BEEF");
        assert_eq!(number("3.14e-5x", NumberStyle::RUST), "3.14e-5");
        assert_eq!(number("1_000", NumberStyle::DECIMAL), "1");
        assert_eq!(number("1..2", NumberStyle::RUST), "1");
        assert_eq!(number("1.max(2)", NumberStyle::RUST), "1");
        assert_eq!(number("1e", NumberStyle::RUST), "1");
        assert_eq!(number("0b102", NumberStyle::RUST), "0b10");
        assert_eq!(number("0x", NumberStyle::RUST), "0");
        assert_eq!(number("0b1", NumberStyle::JSON5), "0");
        assert_eq!(number("0xFF", NumberStyle::JSON5), "0xFF");
        assert_eq!(number("5.", NumberStyle::JSON5), "5.");
        assert_eq!(number("5..", NumberStyle::LUA), "5");
        assert_eq!(number("0xA23p-4", NumberStyle::LUA), "0xA23p-4");
        assert_eq!(number("0x.8p1", NumberStyle::LUA), "0x.8p1");
        assert_eq!(number(".5e+2", NumberStyle::LUA), ".5e+2");
        assert_eq!(number("0FFh", NumberStyle::ASM), "0FF");
        assert_eq!(
            number(
                "1.5",
                NumberStyle {
                    suffix: true,
                    ..NumberStyle::RUST
                }
            ),
            "1.5"
        );
        assert_eq!(
            number(
                "1u32;",
                NumberStyle {
                    suffix: true,
                    ..NumberStyle::RUST
                }
            ),
            "1u32"
        );
    }

    #[test]
    fn operators() {
        assert_eq!(scan_operator(b"==x", 0, &[]), 2);
        assert_eq!(scan_operator(b"<<=x", 0, &[]), 3);
        assert_eq!(scan_operator(b"**", 0, &[]), 1);
        assert_eq!(scan_operator(b"**", 0, &[*b"**"]), 2);
        assert_eq!(scan_operator(b"+", 0, &[]), 1);
        assert_eq!(scan_operator(b"a", 0, &[]), 0);
        assert_eq!(scan_range_operator(b"..=", 0), 3);
        assert_eq!(scan_range_operator(b"..", 0), 2);
        assert_eq!(scan_range_operator(b".x", 0), 0);
    }

    #[test]
    fn special_floats() {
        assert_eq!(signed_special_float_len(b"-inf", 0, b"nan"), Some(4));
        assert_eq!(signed_special_float_len(b"+nan,", 0, b"nan"), Some(4));
        assert_eq!(signed_special_float_len(b"-infx", 0, b"nan"), None);
    }

    #[test]
    fn folding_does_not_allocate_and_rejects_long_words() {
        let mut buf = [0u8; 8];
        assert_eq!(fold_ascii("SeLeCt", true, &mut buf), Some("SELECT"));
        assert_eq!(fold_ascii("SeLeCt", false, &mut buf), Some("select"));
        assert_eq!(fold_ascii("verylongword", true, &mut buf), None);
    }

    #[test]
    fn push_skips_empty_ranges() {
        let mut out = Vec::new();
        push(&mut out, TokenKind::Number, 2, 2);
        push(&mut out, TokenKind::Number, 2, 5);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].start, out[0].len), (2, 3));
    }
}
