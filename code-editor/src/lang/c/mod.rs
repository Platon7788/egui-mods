//! Лексическая подсветка C (C11 и расширения псевдокода декомпиляторов);
//! не заменяет препроцессор и разбор программы.
//!
//! Состояние между строками: `/* */` — `State::BlockComment(1)` (комментарии C
//! не вкладываются), `//` с `\` в конце — `State::CLineComment`, строка или
//! символ с `\` в конце — `State::Quoted`, директива препроцессора с `\` в
//! конце — `State::CDirective`.
//!
//! Таблица расширений псевдокода (IDA/Hex-Rays и подобные):
//! `__int8`..`__int64`, `_BYTE`/`_WORD`/`_DWORD`/`_QWORD`/`_OWORD` и
//! `BYTE`/`WORD`/`DWORD`/`QWORD` — типы; `__fastcall`, `__stdcall`, `__cdecl`,
//! `__thiscall`, `__usercall`, `__userpurge`, `__noreturn`, `__declspec`,
//! `__unaligned` — ключевые слова.
//!
//! Эвристики, которым нужен только текст строки: идентификатор, за которым
//! (через пробелы) стоит `(`, — `Function`; `goto имя` и `имя:` первым
//! токеном строки — `Label`. Всё без возвратов дальше текущего токена:
//! разбор линейный.
//!
//! Границы. Тело директивы — тоже C, но токены без класса (идентификаторы,
//! операторы, пунктуация) окрашиваются как `Preprocessor`. Строка внутри
//! директивы, продолженная через `\`, на следующей строке лексируется заново
//! (состояние хранит только «директива продолжается»).

use super::State;
use super::common::{
    Escape, NumberStyle, Radix, char_len_at, ends_with_odd_backslashes, find_end, push,
    scan_number, scan_operator, scan_quoted, skip_blanks,
};
use crate::token::{Token, TokenKind};

#[cfg(test)]
mod tests;

/// Лексер C.
pub struct CLang;

builtin_syntax!(CLang, "C", indent = ['{'], tokenize);

/// Ключевые слова C11/C23, расширения псевдокода, `true`/`false`/`NULL`.
fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "auto"
            | "break"
            | "case"
            | "const"
            | "continue"
            | "default"
            | "do"
            | "else"
            | "enum"
            | "extern"
            | "for"
            | "goto"
            | "if"
            | "inline"
            | "register"
            | "restrict"
            | "return"
            | "sizeof"
            | "static"
            | "struct"
            | "switch"
            | "typedef"
            | "union"
            | "volatile"
            | "while"
            | "_Alignas"
            | "_Alignof"
            | "_Atomic"
            | "_Generic"
            | "_Noreturn"
            | "_Static_assert"
            | "_Thread_local"
            | "alignas"
            | "alignof"
            | "constexpr"
            | "static_assert"
            | "thread_local"
            | "typeof"
            | "true"
            | "false"
            | "NULL"
            | "nullptr"
            | "__fastcall"
            | "__stdcall"
            | "__cdecl"
            | "__thiscall"
            | "__usercall"
            | "__userpurge"
            | "__noreturn"
            | "__declspec"
            | "__unaligned"
    )
}

/// `[u]int{8,16,32,64}_t`.
fn is_fixed_width(word: &str) -> bool {
    let rest = word.strip_prefix('u').unwrap_or(word);
    rest.strip_prefix("int")
        .and_then(|r| r.strip_suffix("_t"))
        .is_some_and(|bits| matches!(bits, "8" | "16" | "32" | "64"))
}

/// Типы: базовые, стандартные библиотечные и расширения псевдокода.
fn is_type(word: &str) -> bool {
    matches!(
        word,
        "void"
            | "char"
            | "short"
            | "int"
            | "long"
            | "float"
            | "double"
            | "signed"
            | "unsigned"
            | "_Bool"
            | "_Complex"
            | "_Imaginary"
            | "bool"
            | "wchar_t"
            | "char16_t"
            | "char32_t"
            | "size_t"
            | "ssize_t"
            | "ptrdiff_t"
            | "uintptr_t"
            | "intptr_t"
            | "intmax_t"
            | "uintmax_t"
            | "__int8"
            | "__int16"
            | "__int32"
            | "__int64"
            | "_BYTE"
            | "_WORD"
            | "_DWORD"
            | "_QWORD"
            | "_OWORD"
            | "BYTE"
            | "WORD"
            | "DWORD"
            | "QWORD"
    ) || is_fixed_width(word)
}

/// Длина первого символа идентификатора в `i`: ASCII-буква, `_` или
/// алфавитный символ Unicode.
fn ident_start_len(line: &str, i: usize) -> Option<usize> {
    let c = line[i..].chars().next()?;
    (c.is_ascii_alphabetic() || c == '_' || (!c.is_ascii() && c.is_alphabetic()))
        .then(|| c.len_utf8())
}

/// Конец идентификатора: ASCII `[A-Za-z0-9_]` и алфавитно-цифровые символы Unicode.
fn scan_ident(line: &str, mut i: usize) -> usize {
    for c in line[i..].chars() {
        if c.is_ascii_alphanumeric() || c == '_' || (!c.is_ascii() && c.is_alphanumeric()) {
            i += c.len_utf8();
        } else {
            break;
        }
    }
    i
}

/// Числа C: `0x`, `0b`, десятичные, восьмеричные, дробные, шестнадцатеричные
/// дроби; суффиксы поглощаются как продолжение числа (`10UL`, `1.5f`).
const NUMBER: NumberStyle = NumberStyle {
    underscore: false,
    radix: Radix::All,
    float: true,
    trailing_dot: true,
    hex_float: true,
    suffix: true,
    hex_digits: false,
};

/// Конец числа в `i`. `0o` в C не префикс: число — только `0`.
fn scan_c_number(bytes: &[u8], i: usize) -> usize {
    if bytes[i] == b'0' && matches!(bytes.get(i + 1), Some(b'o' | b'O')) {
        return i + 1;
    }
    scan_number(bytes, i, NUMBER)
}

/// Директивы, у которых `<…>` — имя файла.
fn is_include(name: &str) -> bool {
    matches!(name, "include" | "include_next" | "import")
}

/// Остаток блочного комментария, начатого на предыдущей строке: токен от
/// позиции 0. `Some(позиция после */)`, иначе вся строка — комментарий и `None`.
fn finish_block_comment(bytes: &[u8], out: &mut Vec<Token>) -> Option<usize> {
    if let Some(end) = find_end(bytes, 0, b"*/") {
        push(out, TokenKind::Comment, 0, end);
        Some(end)
    } else {
        push(out, TokenKind::Comment, 0, bytes.len());
        None
    }
}

/// Тело директивы без классов: операторы, пунктуация и промежутки между
/// остальными токенами становятся `Preprocessor`. Токены строк, чисел,
/// комментариев, ключевых слов, типов и функций сохраняются. Токены левее
/// `from` (имя директивы) не трогаются.
fn fill_directive(bytes: &[u8], tokens: Vec<Token>, from: usize) -> Vec<Token> {
    let mut out = Vec::with_capacity(tokens.len() + 2);
    let mut pos = from;
    let gap = |out: &mut Vec<Token>, mut from: usize, mut to: usize| {
        while from < to && bytes[from].is_ascii_whitespace() {
            from += 1;
        }
        while to > from && bytes[to - 1].is_ascii_whitespace() {
            to -= 1;
        }
        push(out, TokenKind::Preprocessor, from, to);
    };
    for token in tokens {
        if token.start < from {
            out.push(token);
        } else if matches!(token.kind, TokenKind::Operator | TokenKind::Punctuation) {
            // Остаётся в промежутке: окрасится вместе с соседями.
        } else {
            gap(&mut out, pos, token.start);
            pos = token.start + token.len;
            out.push(token);
        }
    }
    gap(&mut out, pos, bytes.len());
    out
}

fn tokenize(line: &str, state: State) -> (Vec<Token>, State) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let odd_backslash = ends_with_odd_backslashes(bytes);
    let mut out = Vec::with_capacity(16);
    let mut i = 0;
    let mut directive = false;
    // Директива началась на этой строке: тело — после имени.
    let mut body_from = 0;
    let mut next = State::Code;

    // Продолжение конструкции предыдущей строки.
    match state {
        State::CLineComment => {
            push(&mut out, TokenKind::Comment, 0, len);
            let next = if odd_backslash {
                State::CLineComment
            } else {
                State::Code
            };
            return (out, next);
        }
        State::BlockComment(_) => match finish_block_comment(bytes, &mut out) {
            Some(end) => i = end,
            None => return (out, State::BlockComment(1)),
        },
        State::CDirective { block_comment } => {
            directive = true;
            if block_comment {
                match finish_block_comment(bytes, &mut out) {
                    Some(end) => i = end,
                    None => {
                        return (
                            out,
                            State::CDirective {
                                block_comment: true,
                            },
                        );
                    }
                }
            }
        }
        State::Quoted { quote } if matches!(quote, b'"' | b'\'') => {
            let (end, closed) = scan_quoted(bytes, 0, quote, Escape::Backslash);
            push(&mut out, quote_kind(quote), 0, end);
            i = end;
            if !closed {
                let next = if odd_backslash {
                    State::Quoted { quote }
                } else {
                    State::Code
                };
                return (out, next);
            }
        }
        _ => {}
    }

    // Первый непробельный символ строки (метка, директива) — только если
    // строка не началась с продолжения.
    let mut line_start = i == 0 && !directive;
    let mut terminal = false;
    while i < len && !terminal {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        let at_line_start = line_start;
        line_start = false;
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            i = len;
            if odd_backslash {
                next = State::CLineComment;
            }
            push(&mut out, TokenKind::Comment, start, i);
        } else if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            if let Some(end) = find_end(bytes, i + 2, b"*/") {
                i = end;
            } else {
                i = len;
                next = if directive {
                    State::CDirective {
                        block_comment: true,
                    }
                } else {
                    State::BlockComment(1)
                };
                terminal = true;
            }
            push(&mut out, TokenKind::Comment, start, i);
        } else if matches!(b, b'"' | b'\'') {
            i = string_end(bytes, i, directive, odd_backslash, &mut next);
            push(&mut out, quote_kind(b), start, i);
        } else if b.is_ascii_digit()
            || (b == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            i = scan_c_number(bytes, i);
            push(&mut out, TokenKind::Number, start, i);
        } else if let Some(first) = ident_start_len(line, i) {
            let end = scan_ident(line, i + first);
            let word = &line[i..end];
            if matches!(word, "L" | "u" | "U" | "u8")
                && let Some(q) = bytes
                    .get(end)
                    .copied()
                    .filter(|q| matches!(q, b'"' | b'\''))
            {
                // Префикс строкового литерала входит в токен.
                i = string_end(bytes, end, directive, odd_backslash, &mut next);
                push(&mut out, quote_kind(q), start, i);
                continue;
            }
            i = end;
            if word == "goto" {
                push(&mut out, TokenKind::Keyword, start, i);
                let name = skip_blanks(bytes, i);
                if let Some(first) = ident_start_len(line, name) {
                    let name_end = scan_ident(line, name + first);
                    push(&mut out, TokenKind::Label, name, name_end);
                    i = name_end;
                }
            } else if is_keyword(word) {
                push(&mut out, TokenKind::Keyword, start, i);
            } else if is_type(word) {
                push(&mut out, TokenKind::TypeName, start, i);
            } else {
                let after = skip_blanks(bytes, i);
                if at_line_start
                    && bytes.get(after) == Some(&b':')
                    && bytes.get(after + 1) != Some(&b':')
                {
                    push(&mut out, TokenKind::Label, start, i);
                } else if bytes.get(after) == Some(&b'(') {
                    push(&mut out, TokenKind::Function, start, i);
                }
            }
        } else if b == b'#' && at_line_start {
            directive = true;
            let name = skip_blanks(bytes, i + 1);
            let end = super::common::scan_ident(bytes, name);
            i = end.max(i + 1);
            push(&mut out, TokenKind::Preprocessor, start, i);
            body_from = i;
            if is_include(&line[name..end]) {
                let open = skip_blanks(bytes, i);
                if bytes.get(open) == Some(&b'<')
                    && let Some(close) = bytes[open..].iter().position(|&c| c == b'>')
                {
                    i = open + close + 1;
                    push(&mut out, TokenKind::String, open, i);
                }
            }
        } else if bytes[i..].starts_with(b"...") {
            i += 3;
            push(&mut out, TokenKind::Operator, start, i);
        } else if matches!(b, b'.' | b'?' | b':' | b'#') {
            i += 1;
            push(&mut out, TokenKind::Operator, start, i);
        } else if matches!(b, b'(' | b')' | b'[' | b']' | b'{' | b'}' | b';' | b',') {
            i += 1;
            push(&mut out, TokenKind::Punctuation, start, i);
        } else if let n @ 1.. = scan_operator(bytes, i, &[*b"++", *b"--"]) {
            i += n;
            push(&mut out, TokenKind::Operator, start, i);
        } else {
            // Прочие символы (`\`, `@`, `$`, Unicode вне идентификаторов)
            // рисуются обычным цветом.
            i += char_len_at(bytes, i);
        }
    }

    if directive {
        out = fill_directive(bytes, out, body_from);
        if next == State::Code && odd_backslash {
            next = State::CDirective {
                block_comment: false,
            };
        }
    }
    (out, next)
}

/// Конец строки/символа, открывающая кавычка которых в `open`; ставит
/// `next = Quoted`, если литерал продолжается через `\` (в директиве
/// продолжается сама директива).
fn string_end(
    bytes: &[u8],
    open: usize,
    directive: bool,
    odd_backslash: bool,
    next: &mut State,
) -> usize {
    let quote = bytes[open];
    let (end, closed) = scan_quoted(bytes, open + 1, quote, Escape::Backslash);
    if !closed && odd_backslash && !directive {
        *next = State::Quoted { quote };
    }
    end
}

fn quote_kind(quote: u8) -> TokenKind {
    if quote == b'"' {
        TokenKind::String
    } else {
        TokenKind::CharLit
    }
}
