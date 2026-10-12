//! Выражения перехода (`Ctrl+G`): числа, символы, `+ - *`, скобки,
//! переменные `$`, `$start`, `$end`, `$base`, относительный сдвиг.
//!
//! Грамматика:
//!
//! ```text
//! ввод   := ('+' | '-') выраж      — относительно курсора
//!         | выраж
//! выраж  := терм (('+' | '-') терм)*
//! терм   := унар ('*' унар)*
//! унар   := '-' унар | атом
//! атом   := число | переменная | имя | '(' выраж ')'
//! число  := 0x1F | 1Fh | 1F (голое — hex, как в hex-редакторах)
//!         | #31 | 0n31 (десятичное); '_' — разделитель
//! ```
//!
//! Имя сначала ищется через [`crate::HexView::resolve_symbol`], затем
//! разбирается как число: `add` — символ, если он есть, иначе `0xADD`.
//! Арифметика проверяемая: переполнение и уход ниже нуля — ошибки, а не
//! «завёрнутый» адрес.

use crate::config::{HexLabels, fill};

/// Окружение выражения. Все значения — **адреса** (`base + offset`).
pub struct GotoEnv<'a> {
    /// Адрес курсора (`$` и относительный сдвиг).
    pub cursor: u64,
    /// Выделение `[start, end)` в адресах (`$start`, `$end`).
    pub selection: Option<(u64, u64)>,
    /// Адрес байта 0 источника (`$base`).
    pub base: u64,
    /// Имя → адрес.
    pub resolve: &'a dyn Fn(&str) -> Option<u64>,
}

/// Число: `0x…`/`…h` — hex, `#…`/`0n…` — dec, иначе hex (соглашение
/// hex-редакторов). `_` — разделитель.
#[must_use]
pub fn parse_number(s: &str) -> Option<u64> {
    let s = s.trim().replace('_', "");
    if s.is_empty() {
        return None;
    }
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return u64::from_str_radix(h, 16).ok();
    }
    if let Some(d) = s.strip_prefix('#').or_else(|| s.strip_prefix("0n")) {
        return d.parse().ok();
    }
    if let Some(h) = s.strip_suffix('h').or_else(|| s.strip_suffix('H')) {
        return u64::from_str_radix(h, 16).ok();
    }
    u64::from_str_radix(&s, 16).ok()
}

/// Ошибка выражения перехода. Текст — по подписям: [`GotoError::message`]
/// (язык хоста) или `Display` (русский).
#[derive(Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum GotoError {
    /// Пустой ввод.
    Empty,
    /// Знак без числа.
    NoNumberAfterSign,
    /// Лишний токен в конце.
    Extra(String),
    /// Результат меньше нуля.
    Negative,
    /// Результат больше `u64`.
    Overflow64,
    /// Переполнение промежуточного значения.
    ExprOverflow,
    /// Выражение оборвано.
    Truncated,
    /// Нет `)`.
    NoClose,
    /// На месте числа — другой токен.
    ExpectedNumber(String),
    /// `$start`/`$end` без выделения.
    NoSelection(String),
    /// Неизвестная `$`-переменная.
    UnknownVar(String),
    /// Ни символ, ни число.
    UnknownName(String),
}

impl GotoError {
    /// Текст ошибки по подписям интерфейса.
    #[must_use]
    pub fn message(&self, t: &HexLabels) -> String {
        let plain = |s: &str| s.to_owned();
        match self {
            Self::Empty => plain(&t.goto_err_empty),
            Self::NoNumberAfterSign => plain(&t.goto_err_no_number_after_sign),
            Self::Extra(x) => fill(&t.goto_err_extra, &[("tok", x)]),
            Self::Negative => plain(&t.goto_err_negative),
            Self::Overflow64 => plain(&t.goto_err_overflow64),
            Self::ExprOverflow => plain(&t.goto_err_expr_overflow),
            Self::Truncated => plain(&t.goto_err_truncated),
            Self::NoClose => plain(&t.goto_err_no_close),
            Self::ExpectedNumber(x) => fill(&t.goto_err_expected_number, &[("tok", x)]),
            Self::NoSelection(x) => fill(&t.goto_err_no_selection, &[("name", x)]),
            Self::UnknownVar(x) => fill(&t.goto_err_unknown_var, &[("name", x)]),
            Self::UnknownName(x) => fill(&t.goto_err_unknown_name, &[("name", x)]),
        }
    }
}

impl std::fmt::Display for GotoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message(&HexLabels::russian()))
    }
}

impl std::error::Error for GotoError {}

/// Вычислить выражение перехода; ошибка — русским текстом. Для своего
/// языка — [`eval_goto_in`].
pub fn eval_goto(input: &str, env: &GotoEnv<'_>) -> Result<u64, String> {
    eval_goto_err(input, env).map_err(|e| e.to_string())
}

/// То же, ошибка — текстом из `labels` (`HexConfig::texts`).
pub fn eval_goto_in(input: &str, env: &GotoEnv<'_>, labels: &HexLabels) -> Result<u64, String> {
    eval_goto_err(input, env).map_err(|e| e.message(labels))
}

/// Вычислить выражение перехода. Возвращает **адрес**; структурная ошибка.
pub fn eval_goto_err(input: &str, env: &GotoEnv<'_>) -> Result<u64, GotoError> {
    let s = input.trim();
    if s.is_empty() {
        return Err(GotoError::Empty);
    }
    let toks = tokenize(s)?;
    // Ведущий знак — сдвиг от курсора (`+10`, `-0x20`).
    let (rel, start) = match toks.first() {
        Some(Tok::Plus) => (Some(true), 1),
        Some(Tok::Minus) => (Some(false), 1),
        _ => (None, 0),
    };
    let mut p = Parser {
        toks: &toks,
        i: start,
        env,
    };
    if p.i >= toks.len() {
        return Err(GotoError::NoNumberAfterSign);
    }
    let v = p.expr()?;
    if let Some(t) = toks.get(p.i) {
        return Err(GotoError::Extra(t.text().to_owned()));
    }
    let v = match rel {
        Some(true) => i128::from(env.cursor) + v,
        Some(false) => i128::from(env.cursor) - v,
        None => v,
    };
    u64::try_from(v).map_err(|_| {
        if v < 0 {
            GotoError::Negative
        } else {
            GotoError::Overflow64
        }
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Tok {
    Plus,
    Minus,
    Star,
    Open,
    Close,
    Word(String),
}

impl Tok {
    fn text(&self) -> &str {
        match self {
            Self::Plus => "+",
            Self::Minus => "-",
            Self::Star => "*",
            Self::Open => "(",
            Self::Close => ")",
            Self::Word(w) => w,
        }
    }
}

fn tokenize(s: &str) -> Result<Vec<Tok>, GotoError> {
    let mut out = Vec::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut Vec<Tok>| {
        if !word.is_empty() {
            out.push(Tok::Word(std::mem::take(word)));
        }
    };
    for c in s.chars() {
        let t = match c {
            '+' => Some(Tok::Plus),
            '-' => Some(Tok::Minus),
            '*' => Some(Tok::Star),
            '(' => Some(Tok::Open),
            ')' => Some(Tok::Close),
            c if c.is_whitespace() => None,
            c => {
                word.push(c);
                continue;
            }
        };
        flush(&mut word, &mut out);
        if let Some(t) = t {
            out.push(t);
        }
    }
    flush(&mut word, &mut out);
    if out.is_empty() {
        return Err(GotoError::Empty);
    }
    Ok(out)
}

/// Рекурсивный спуск над `i128`: промежуточные значения могут быть
/// отрицательными (`$end - $start - 1`), итог проверяется в конце.
struct Parser<'a, 'e> {
    toks: &'a [Tok],
    i: usize,
    env: &'a GotoEnv<'e>,
}

/// Предел промежуточных значений: за ним — ошибка, а не переполнение `i128`.
const LIMIT: i128 = 1 << 100;

fn checked(v: Option<i128>) -> Result<i128, GotoError> {
    v.filter(|v| v.abs() < LIMIT).ok_or(GotoError::ExprOverflow)
}

impl Parser<'_, '_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.i)
    }

    fn expr(&mut self) -> Result<i128, GotoError> {
        let mut v = self.term()?;
        loop {
            match self.peek() {
                Some(Tok::Plus) => {
                    self.i += 1;
                    let r = self.term()?;
                    v = checked(v.checked_add(r))?;
                }
                Some(Tok::Minus) => {
                    self.i += 1;
                    let r = self.term()?;
                    v = checked(v.checked_sub(r))?;
                }
                _ => return Ok(v),
            }
        }
    }

    fn term(&mut self) -> Result<i128, GotoError> {
        let mut v = self.unary()?;
        while self.peek() == Some(&Tok::Star) {
            self.i += 1;
            let r = self.unary()?;
            v = checked(v.checked_mul(r))?;
        }
        Ok(v)
    }

    fn unary(&mut self) -> Result<i128, GotoError> {
        if self.peek() == Some(&Tok::Minus) {
            self.i += 1;
            return Ok(-self.unary()?);
        }
        self.atom()
    }

    fn atom(&mut self) -> Result<i128, GotoError> {
        let Some(t) = self.toks.get(self.i) else {
            return Err(GotoError::Truncated);
        };
        self.i += 1;
        match t {
            Tok::Open => {
                let v = self.expr()?;
                if self.peek() != Some(&Tok::Close) {
                    return Err(GotoError::NoClose);
                }
                self.i += 1;
                Ok(v)
            }
            Tok::Word(w) => self.word(w).map(i128::from),
            other => Err(GotoError::ExpectedNumber(other.text().to_owned())),
        }
    }

    fn word(&self, w: &str) -> Result<u64, GotoError> {
        let sel = || {
            self.env
                .selection
                .ok_or_else(|| GotoError::NoSelection(w.to_owned()))
        };
        match w {
            "$" => return Ok(self.env.cursor),
            "$start" => return sel().map(|s| s.0),
            "$end" => return sel().map(|s| s.1),
            "$base" => return Ok(self.env.base),
            _ if w.starts_with('$') => {
                return Err(GotoError::UnknownVar(w.to_owned()));
            }
            _ => {}
        }
        if let Some(a) = (self.env.resolve)(w) {
            return Ok(a);
        }
        parse_number(w).ok_or_else(|| GotoError::UnknownName(w.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(resolve: &'a dyn Fn(&str) -> Option<u64>) -> GotoEnv<'a> {
        GotoEnv {
            cursor: 0x100,
            selection: Some((0x200, 0x280)),
            base: 0x1000,
            resolve,
        }
    }

    #[test]
    fn numbers() {
        assert_eq!(parse_number("0x10"), Some(16));
        assert_eq!(parse_number("10h"), Some(16));
        assert_eq!(parse_number("10"), Some(16), "bare — hex");
        assert_eq!(parse_number("#10"), Some(10));
        assert_eq!(parse_number("0n10"), Some(10));
        assert_eq!(parse_number("1_000"), Some(0x1000));
        assert_eq!(parse_number("zz"), None);
        assert_eq!(parse_number(""), None);
    }

    #[test]
    fn goto_grammar_legacy_forms() {
        let resolve = |n: &str| match n {
            "main" => Some(0x1000),
            _ => None,
        };
        let e = GotoEnv {
            cursor: 0,
            ..env(&resolve)
        };
        assert_eq!(eval_goto("0x40", &e), Ok(0x40));
        assert_eq!(eval_goto("main", &e), Ok(0x1000));
        assert_eq!(eval_goto("main+0x30", &e), Ok(0x1030));
        assert_eq!(eval_goto("main-4", &e), Ok(0xFFC));
        assert_eq!(eval_goto("#256", &e), Ok(256));
        assert!(eval_goto("", &e).is_err());
        assert!(eval_goto("nope", &e).is_err());
        assert!(eval_goto("main+zz", &e).is_err());
        let e = env(&resolve);
        assert_eq!(eval_goto("+10", &e), Ok(0x110));
        assert_eq!(eval_goto("-0x10", &e), Ok(0xF0));
    }

    #[test]
    fn expressions_variables_and_precedence() {
        let resolve = |n: &str| (n == "add").then_some(0x5000);
        let e = env(&resolve);
        assert_eq!(eval_goto("$", &e), Ok(0x100));
        assert_eq!(eval_goto("$ + 4*0x10", &e), Ok(0x140), "* раньше +");
        assert_eq!(eval_goto("($ + 4) * 2", &e), Ok(0x208));
        assert_eq!(eval_goto("$end", &e), Ok(0x280));
        assert_eq!(eval_goto("$end - $start", &e), Ok(0x80));
        assert_eq!(eval_goto("$base + #16", &e), Ok(0x1010));
        assert_eq!(eval_goto("+ 2*8", &e), Ok(0x110), "сдвиг — выражением");
        assert_eq!(eval_goto("-(-4)", &e), Ok(0x104));
        assert_eq!(eval_goto("add", &e), Ok(0x5000), "символ раньше hex");
        assert_eq!(eval_goto("ade", &e), Ok(0xADE));
    }

    #[test]
    fn clear_errors() {
        let resolve = |_: &str| None;
        let e = GotoEnv {
            selection: None,
            ..env(&resolve)
        };
        let err = |s: &str| eval_goto(s, &e).unwrap_err();
        assert!(err("$end").contains("нет выделения"));
        assert!(err("$foo").contains("неизвестная переменная"));
        assert!(err("(1 + 2").contains("скобки"));
        assert!(err("1 +").contains("оборвано"));
        assert!(err("1 2").contains("лишнее"));
        assert!(err("0 - 5").contains("меньше нуля"));
        assert!(err("-0x200").contains("меньше нуля"));
        assert!(err("FFFFFFFFFFFFFFFF + 1").contains("больше"));
        assert!(err("FFFFFFFFFFFFFFFF * FFFFFFFFFFFFFFFF").contains("переполнение"));
        assert!(err("+").contains("нет числа"));
        assert!(err("* 3").contains("ожидалось число"));
    }
}
