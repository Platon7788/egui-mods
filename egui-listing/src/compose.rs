//! Сборка текстовых представлений строки: код-часть (одна галлея с
//! паддингом пробелами, как в IDA), адрес и байты.
//!
//! Код-часть — единственная строка `String` + спаны токенов в **char**- и
//! **byte**-индексах. Char-индексы нужны для `Galley::cursor_from_pos` /
//! `pos_from_cursor` (там `CCursor.index` — символьный), byte-индексы —
//! для секций `LayoutJob` и подстрок при копировании.

use crate::config::ListingConfig;
use crate::types::{AddrFormat, Line, LineKind, Token};
use smallvec::SmallVec;
use std::fmt::Write as _;

/// Какой токен строки представляет спан.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TokenRef {
    Prefix,
    Mnemonic,
    Operand(usize),
    Comment,
}

/// Спан токена в код-тексте.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TokenSpan {
    /// Char-индексы `[start, end)`.
    pub start: usize,
    pub end: usize,
    /// Byte-индексы `[byte_start, byte_end)`.
    pub byte_start: usize,
    pub byte_end: usize,
    pub token: TokenRef,
}

impl TokenSpan {
    #[must_use]
    pub fn contains(&self, ch: usize) -> bool {
        self.start <= ch && ch < self.end
    }
}

/// Код-часть строки: текст + спаны. Переиспользуется между кадрами.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CodeText {
    pub text: String,
    pub spans: SmallVec<[TokenSpan; 16]>,
    /// Char-индекс, с которого начинается `; комментарий` (включая `; `).
    pub comment_start: Option<usize>,
    /// Длина текста в символах.
    pub chars: usize,
}

impl CodeText {
    pub fn clear(&mut self) {
        self.text.clear();
        self.spans.clear();
        self.comment_start = None;
        self.chars = 0;
    }

    /// Спан, содержащий char-позицию `ch`. O(log n) — спаны отсортированы
    /// и не пересекаются.
    #[must_use]
    pub fn span_at(&self, ch: usize) -> Option<&TokenSpan> {
        let i = self.spans.partition_point(|s| s.end <= ch);
        self.spans.get(i).filter(|s| s.contains(ch))
    }

    /// Спан по ссылке на токен.
    #[must_use]
    pub fn span_of(&self, r: TokenRef) -> Option<&TokenSpan> {
        self.spans.iter().find(|s| s.token == r)
    }

    /// Токен строки по ссылке из спана.
    #[must_use]
    pub fn token<'l>(&self, line: &'l Line, r: TokenRef) -> Option<&'l Token> {
        match r {
            TokenRef::Prefix => line.prefix.as_ref(),
            TokenRef::Mnemonic => line.mnemonic.as_ref(),
            TokenRef::Operand(i) => line.operands.get(i),
            TokenRef::Comment => line.comment.as_ref(),
        }
    }

    /// Текст без комментария и без хвостовых пробелов — для reassembly.
    #[must_use]
    pub fn code_only(&self) -> &str {
        match self.comment_start {
            Some(ch) => {
                let b = self.byte_at_char(ch);
                self.text[..b].trim_end()
            }
            None => self.text.trim_end(),
        }
    }

    /// Byte-смещение по char-индексу (clamp к длине).
    #[must_use]
    pub fn byte_at_char(&self, ch: usize) -> usize {
        self.text
            .char_indices()
            .nth(ch)
            .map_or(self.text.len(), |(b, _)| b)
    }

    /// Подстрока по char-диапазону `[a, b)`.
    #[must_use]
    pub fn slice_chars(&self, a: usize, b: usize) -> &str {
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        let ba = self.byte_at_char(a);
        let bb = self.byte_at_char(b);
        &self.text[ba..bb]
    }

    fn push_token(&mut self, t: &Token, r: TokenRef) {
        let byte_start = self.text.len();
        let start = self.chars;
        self.text.push_str(&t.text);
        let n = t.text.chars().count();
        self.chars += n;
        self.spans.push(TokenSpan {
            start,
            end: self.chars,
            byte_start,
            byte_end: self.text.len(),
            token: r,
        });
    }

    fn push_spaces(&mut self, n: usize) {
        for _ in 0..n {
            self.text.push(' ');
        }
        self.chars += n;
    }
}

/// Собрать код-часть строки.
///
/// Раскладка: `prefix` (если есть) и `mnemonic` через пробел дополняются
/// пробелами до `cfg.mnemonic_width` (минимум 1 пробел, только если есть
/// операнды), операнды — подряд, комментарий — с `cfg.comment_column`
/// (минимум 2 пробела после кода). Строка без кода с комментарием →
/// `; текст` с колонки 0.
pub fn compose_code(line: &Line, cfg: &ListingConfig, out: &mut CodeText) {
    out.clear();
    match line.kind {
        LineKind::Blank => return,
        LineKind::Separator => {
            out.text.push_str("; ");
            for _ in 0..60 {
                out.text.push('-');
            }
            out.chars = 62;
            out.comment_start = Some(0);
            return;
        }
        _ => {}
    }

    if let Some(p) = &line.prefix {
        out.push_token(p, TokenRef::Prefix);
        out.push_spaces(1);
    }
    if let Some(m) = &line.mnemonic {
        out.push_token(m, TokenRef::Mnemonic);
        if !line.operands.is_empty() {
            let pad = if out.chars < cfg.mnemonic_width {
                cfg.mnemonic_width - out.chars
            } else {
                1
            };
            out.push_spaces(pad);
        }
    }
    for (i, t) in line.operands.iter().enumerate() {
        out.push_token(t, TokenRef::Operand(i));
    }
    if let Some(c) = &line.comment {
        if out.chars > 0 {
            let pad = if out.chars + 2 <= cfg.comment_column {
                cfg.comment_column - out.chars
            } else {
                2
            };
            out.push_spaces(pad);
        }
        // Спан комментария включает `; `, чтобы клик по точке с запятой
        // тоже попадал в токен комментария.
        let byte_start = out.text.len();
        let start = out.chars;
        out.comment_start = Some(start);
        out.text.push_str("; ");
        out.chars += 2;
        out.text.push_str(&c.text);
        out.chars += c.text.chars().count();
        out.spans.push(TokenSpan {
            start,
            end: out.chars,
            byte_start,
            byte_end: out.text.len(),
            token: TokenRef::Comment,
        });
    }
}

/// Перенести длинный комментарий по границе слов, чтобы поместиться в
/// `max_chars` символов на визуальную строку. Каждая новая визуальная
/// строка начинается с `; ` — как продолжение под тем же семиколоном.
///
/// Работает только для строк вида [`LineKind::Comment`]: у них
/// [`compose_code`] уже поставил текст с ведущим `; ` и один спан
/// `TokenRef::Comment` на всё. Прочие строки этот проход не трогает
/// (виджет и не должен звать его для них).
///
/// Строка не переносится, если `max_chars < 4` (нечего резать) или
/// уже помещается. Слово длиннее `max_chars - 2` не режется в
/// середине — уезжает на свою строку целиком, чтобы не портить
/// идентификаторы и адреса в диагностиках.
///
/// Возвращает количество визуальных строк, полученных из одной
/// логической (`1` — перенос не потребовался).
pub fn wrap_comment_in_place(code: &mut CodeText, max_chars: usize) -> u32 {
    if max_chars < 4 || code.chars <= max_chars || !code.text.starts_with("; ") {
        return 1;
    }
    // Оригинальный текст без ведущих `; `.
    let body: String = code.text.chars().skip(2).collect();
    let per_line_body = max_chars.saturating_sub(2).max(1);

    let mut new_text = String::with_capacity(code.text.len() + code.text.len() / per_line_body + 4);
    new_text.push_str("; ");
    let mut current_body_chars = 0usize;

    for (i, w) in body.split(' ').enumerate() {
        let wl = w.chars().count();
        if i == 0 {
            new_text.push_str(w);
            current_body_chars = wl;
            continue;
        }
        // Добавляем ' ' + w, если помещается; иначе — переход на новую visual-строку.
        let with_space = current_body_chars + 1 + wl;
        if current_body_chars > 0 && with_space > per_line_body {
            new_text.push_str("\n; ");
            new_text.push_str(w);
            current_body_chars = wl;
        } else {
            if current_body_chars > 0 {
                new_text.push(' ');
                current_body_chars += 1;
            }
            new_text.push_str(w);
            current_body_chars += wl;
        }
    }

    let new_chars = new_text.chars().count();
    let byte_len = new_text.len();
    let visual_rows = 1 + new_text.chars().filter(|&c| c == '\n').count();
    code.text = new_text;
    code.chars = new_chars;
    code.comment_start = Some(0);
    code.spans.clear();
    code.spans.push(TokenSpan {
        start: 0,
        end: new_chars,
        byte_start: 0,
        byte_end: byte_len,
        token: TokenRef::Comment,
    });
    visual_rows.min(u32::MAX as usize) as u32
}

/// Адрес по формату. `seg` пустой — сегмент не печатается.
pub fn format_address(seg: &str, addr: u64, fmt: AddrFormat, out: &mut String) {
    out.clear();
    match fmt {
        AddrFormat::Compact => {
            let _ = write!(out, "0x{addr:X}");
        }
        AddrFormat::SegOffset { hex_digits } => {
            let w = (hex_digits as usize).clamp(1, 16);
            if seg.is_empty() {
                let _ = write!(out, "{addr:0width$X}", width = w);
            } else {
                let _ = write!(out, "{seg}:{addr:0width$X}", width = w);
            }
        }
        AddrFormat::Suffix => {
            let _ = write!(out, "{addr:X}h");
        }
    }
}

/// Число символов адреса в формате — для ширины колонки. Не зависит от
/// значения: считаем по максимальной длине (16 hex-цифр) для стабильной
/// раскладки при прокрутке.
#[must_use]
pub fn address_width_chars(seg_len: usize, fmt: AddrFormat, max_addr: u64) -> usize {
    let digits = if max_addr == 0 {
        1
    } else {
        (64 - max_addr.leading_zeros() as usize).div_ceil(4)
    };
    match fmt {
        AddrFormat::Compact => 2 + digits,
        AddrFormat::SegOffset { hex_digits } => {
            let w = (hex_digits as usize).clamp(1, 16);
            if seg_len == 0 { w } else { seg_len + 1 + w }
        }
        AddrFormat::Suffix => digits + 1,
    }
}

/// Байты через пробел; если их больше `max` — первые `max-1` и `+`.
pub fn format_bytes(bytes: &[u8], max: usize, out: &mut String) {
    out.clear();
    if bytes.is_empty() || max == 0 {
        return;
    }
    let (shown, overflow) = if bytes.len() > max {
        (max.saturating_sub(1), true)
    } else {
        (bytes.len(), false)
    };
    for (i, b) in bytes.iter().take(shown).enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let _ = write!(out, "{b:02X}");
    }
    if overflow {
        if shown > 0 {
            out.push(' ');
        }
        out.push('+');
    }
}

/// Ширина колонки байтов в символах: `max` триплетов минус разделитель.
#[must_use]
pub const fn bytes_width_chars(max: usize) -> usize {
    if max == 0 { 0 } else { max * 3 - 1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::LineBuilder;
    use crate::types::SymbolId;

    fn cfg() -> ListingConfig {
        ListingConfig {
            mnemonic_width: 8,
            comment_column: 40,
            ..Default::default()
        }
    }

    #[test]
    fn compose_prefix_is_its_own_token() {
        // `rep` — отдельный токен со своим спаном; мнемоника остаётся
        // чистой (`movsb`), иначе lookup-и по мнемонике ломаются.
        let mut l = Line::default();
        crate::builder::LineBuilder::new(&mut l)
            .prefix("rep")
            .mnemonic("movsb")
            .register("rdi");
        let mut c = CodeText::default();
        compose_code(&l, &ListingConfig::default(), &mut c);
        assert!(c.text.starts_with("rep movsb"), "{:?}", c.text);
        assert_eq!(l.mnemonic_str(), "movsb");
        assert_eq!(l.prefix_str(), "rep");
        assert_eq!(c.span_at(0).unwrap().token, TokenRef::Prefix);
        assert_eq!(c.span_at(4).unwrap().token, TokenRef::Mnemonic);
        assert!(c.span_at(3).is_none(), "пробел между ними — вне спанов");
        // Операнды всё так же начинаются с колонки мнемоники.
        let op = c.span_of(TokenRef::Operand(0)).unwrap();
        assert!(op.start >= ListingConfig::default().mnemonic_width);
    }

    #[test]
    fn compose_pads_mnemonic() {
        let mut l = Line::default();
        LineBuilder::new(&mut l).mnemonic("sub").register("rsp");
        let mut c = CodeText::default();
        compose_code(&l, &cfg(), &mut c);
        assert_eq!(c.text, "sub     rsp");
        assert_eq!(c.spans.len(), 2);
        assert_eq!(c.spans[1].start, 8);
    }

    #[test]
    fn compose_no_trailing_pad_without_operands() {
        let mut l = Line::default();
        LineBuilder::new(&mut l).mnemonic("ret");
        let mut c = CodeText::default();
        compose_code(&l, &cfg(), &mut c);
        assert_eq!(c.text, "ret");
    }

    #[test]
    fn compose_comment_column() {
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .mnemonic("mov")
            .register("rax")
            .punct(", ")
            .immediate("1")
            .comment("hi");
        let mut c = CodeText::default();
        compose_code(&l, &cfg(), &mut c);
        assert_eq!(c.comment_start, Some(40));
        assert_eq!(c.text.chars().nth(40), Some(';'));
        assert!(c.text.ends_with("; hi"));
        assert_eq!(c.span_of(TokenRef::Comment).unwrap().start, 40);
        assert_eq!(c.code_only(), "mov     rax, 1");
    }

    #[test]
    fn compose_long_operands_min_two_spaces() {
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .mnemonic("lea")
            .plain(&"x".repeat(50))
            .comment("c");
        let mut c = CodeText::default();
        compose_code(&l, &cfg(), &mut c);
        let cs = c.comment_start.unwrap();
        assert_eq!(cs, 8 + 50 + 2);
        assert!(c.text[..].ends_with("xx  ; c"));
    }

    #[test]
    fn compose_comment_only_line_starts_at_zero() {
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .kind(LineKind::Comment)
            .comment("note");
        let mut c = CodeText::default();
        compose_code(&l, &cfg(), &mut c);
        assert_eq!(c.text, "; note");
        assert_eq!(c.comment_start, Some(0));
    }

    #[test]
    fn compose_function_header_no_mnemonic() {
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .kind(LineKind::FunctionHeader)
            .label("sub_1", SymbolId(1))
            .keyword(" proc near");
        let mut c = CodeText::default();
        compose_code(&l, &cfg(), &mut c);
        assert_eq!(c.text, "sub_1 proc near");
        assert_eq!(c.spans[0].token, TokenRef::Operand(0));
    }

    #[test]
    fn span_at_finds_token() {
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .mnemonic("mov")
            .register("rax")
            .punct(", ")
            .register("rbx");
        let mut c = CodeText::default();
        compose_code(&l, &cfg(), &mut c);
        assert_eq!(c.span_at(0).unwrap().token, TokenRef::Mnemonic);
        assert!(c.span_at(5).is_none(), "паддинг — не токен");
        assert_eq!(c.span_at(8).unwrap().token, TokenRef::Operand(0));
        assert_eq!(c.span_at(13).unwrap().token, TokenRef::Operand(2));
        assert!(c.span_at(100).is_none());
    }

    #[test]
    fn unicode_spans_use_char_indices() {
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .mnemonic("db")
            .plain("\"привет\"")
            .comment("ж");
        let mut c = CodeText::default();
        compose_code(&l, &cfg(), &mut c);
        let s = c.span_of(TokenRef::Operand(0)).unwrap();
        assert_eq!(s.end - s.start, 8);
        assert_eq!(&c.text[s.byte_start..s.byte_end], "\"привет\"");
        assert_eq!(c.slice_chars(s.start, s.end), "\"привет\"");
    }

    #[test]
    fn format_address_variants() {
        let mut s = String::new();
        format_address(".text", 0x1_4000_1000, AddrFormat::Compact, &mut s);
        assert_eq!(s, "0x140001000");
        format_address(".text", 0x1_4000_1000, AddrFormat::seg_offset(), &mut s);
        assert_eq!(s, ".text:0000000140001000");
        format_address("", 0x1_4000_1000, AddrFormat::seg_offset(), &mut s);
        assert_eq!(s, "0000000140001000");
        format_address(".text", 0x1_4000_1000, AddrFormat::Suffix, &mut s);
        assert_eq!(s, "140001000h");
    }

    #[test]
    fn seg_offset_honors_hex_digits() {
        let mut s = String::new();
        // PE32: 8 цифр.
        format_address(".text", 0x0040_1000, AddrFormat::seg_offset_bits(32), &mut s);
        assert_eq!(s, ".text:00401000");
        // Пустой сегмент — только адрес нужной ширины.
        format_address("", 0x1234, AddrFormat::SegOffset { hex_digits: 4 }, &mut s);
        assert_eq!(s, "1234");
        // Кламп верхней границы.
        format_address("", 0x1, AddrFormat::SegOffset { hex_digits: 99 }, &mut s);
        assert_eq!(s.len(), 16);
        // Кламп нижней границы (0 → 1).
        format_address("", 0x1, AddrFormat::SegOffset { hex_digits: 0 }, &mut s);
        assert_eq!(s, "1");
        // Адрес шире hex_digits не обрезается (write! расширяет ширину).
        format_address("", 0xFF_FFFF, AddrFormat::SegOffset { hex_digits: 4 }, &mut s);
        assert_eq!(s, "FFFFFF");
    }

    #[test]
    fn address_width_matches_format() {
        assert_eq!(
            address_width_chars(5, AddrFormat::Compact, 0x1_4000_1000),
            "0x140001000".len()
        );
        assert_eq!(
            address_width_chars(5, AddrFormat::seg_offset(), 1),
            ".text:0000000000000001".len()
        );
        // PE32: узкая колонка.
        assert_eq!(
            address_width_chars(5, AddrFormat::seg_offset_bits(32), 1),
            ".text:00000001".len()
        );
        // Без сегмента ширина = hex_digits.
        assert_eq!(
            address_width_chars(0, AddrFormat::SegOffset { hex_digits: 8 }, 1),
            8
        );
        assert_eq!(address_width_chars(0, AddrFormat::Suffix, 0xFFFF), 5);
    }

    #[test]
    fn wrap_comment_short_line_untouched() {
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .kind(LineKind::Comment)
            .comment("PE0001: ok");
        let mut c = CodeText::default();
        compose_code(&l, &cfg(), &mut c);
        let before = c.text.clone();
        let rows = crate::compose::wrap_comment_in_place(&mut c, 80);
        assert_eq!(rows, 1);
        assert_eq!(c.text, before);
    }

    #[test]
    fn wrap_comment_breaks_by_words_with_semicolon_continuation() {
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .kind(LineKind::Comment)
            .comment("PE0064 scanned 5 data section(s) with 34 vtable(s) from a private type recovery");
        let mut c = CodeText::default();
        compose_code(&l, &cfg(), &mut c);
        // Ширина 30 символов принудит несколько разрывов.
        let rows = crate::compose::wrap_comment_in_place(&mut c, 30);
        assert!(rows >= 2, "должно получиться >1 визуальной строки: {rows}");
        // Каждая visual-строка начинается с `; ` (continuation-семиколон).
        for line in c.text.split('\n') {
            assert!(line.starts_with("; "), "строка без ведущего `; `: {line:?}");
            assert!(
                line.chars().count() <= 32,
                "строка длиннее max_chars+2: {line:?}"
            );
        }
        // Спан комментария на весь текст.
        assert_eq!(c.spans.len(), 1);
        assert_eq!(c.spans[0].token, TokenRef::Comment);
        assert_eq!(c.spans[0].start, 0);
        assert_eq!(c.spans[0].end, c.chars);
        assert_eq!(c.comment_start, Some(0));
    }

    #[test]
    fn wrap_comment_keeps_long_word_intact() {
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .kind(LineKind::Comment)
            .comment("short_prefix VeryLongIdentifierNameThatExceedsWidth end");
        let mut c = CodeText::default();
        compose_code(&l, &cfg(), &mut c);
        let rows = crate::compose::wrap_comment_in_place(&mut c, 20);
        assert!(rows >= 2);
        // Длинное слово присутствует целиком одной подстрокой без разрыва.
        assert!(
            c.text.contains("VeryLongIdentifierNameThatExceedsWidth"),
            "длинное слово не должно резаться внутри: {}",
            c.text
        );
    }

    #[test]
    fn wrap_comment_ignores_too_small_width() {
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .kind(LineKind::Comment)
            .comment("aaa bbb ccc");
        let mut c = CodeText::default();
        compose_code(&l, &cfg(), &mut c);
        let before = c.text.clone();
        let rows = crate::compose::wrap_comment_in_place(&mut c, 3);
        assert_eq!(rows, 1);
        assert_eq!(c.text, before, "при слишком узкой полосе wrap не применяется");
    }

    #[test]
    fn seg_offset_bits_maps_common_widths() {
        assert_eq!(AddrFormat::seg_offset_bits(64), AddrFormat::SegOffset { hex_digits: 16 });
        assert_eq!(AddrFormat::seg_offset_bits(32), AddrFormat::SegOffset { hex_digits: 8 });
        assert_eq!(AddrFormat::seg_offset_bits(16), AddrFormat::SegOffset { hex_digits: 4 });
        assert_eq!(AddrFormat::seg_offset_bits(8), AddrFormat::SegOffset { hex_digits: 2 });
        // Кламп нижней (0-bit).
        assert_eq!(AddrFormat::seg_offset_bits(0), AddrFormat::SegOffset { hex_digits: 1 });
        // Кламп верхней (>64-bit).
        assert_eq!(AddrFormat::seg_offset_bits(255), AddrFormat::SegOffset { hex_digits: 16 });
    }

    #[test]
    fn format_bytes_overflow() {
        let mut s = String::new();
        let bytes: Vec<u8> = (0..10).collect();
        format_bytes(&bytes, 8, &mut s);
        assert!(s.ends_with('+'));
        assert_eq!(s.split(' ').count(), 8, "7 байт + '+'");
        format_bytes(&[0x48, 0x83, 0xEC, 0x28], 8, &mut s);
        assert_eq!(s, "48 83 EC 28");
        format_bytes(&[], 8, &mut s);
        assert_eq!(s, "");
        assert_eq!(bytes_width_chars(8), 23);
    }

    #[test]
    fn separator_and_blank() {
        let mut l = Line::default();
        LineBuilder::new(&mut l).kind(LineKind::Separator);
        let mut c = CodeText::default();
        compose_code(&l, &cfg(), &mut c);
        assert!(c.text.starts_with("; ---"));
        assert_eq!(c.chars, c.text.chars().count());
        LineBuilder::new(&mut l).kind(LineKind::Blank);
        compose_code(&l, &cfg(), &mut c);
        assert!(c.text.is_empty());
    }
}
