//! Сборка текстовых представлений строки: код-часть (одна галлея с
//! паддингом пробелами, как в IDA), адрес и байты.
//!
//! Код-часть — единственная строка `String` + спаны токенов в **char**- и
//! **byte**-индексах. Char-индексы нужны для `Galley::cursor_from_pos` /
//! `pos_from_cursor` (там `CCursor.index` — символьный), byte-индексы —
//! для секций `LayoutJob` и подстрок при копировании.

use crate::config::ListingConfig;
use crate::types::{AddrFormat, Line, LineKind, Token};
use egui_mods_core::fmt::push_hex_bytes;
use smallvec::SmallVec;
use std::borrow::Cow;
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

/// Что вставляется в текст на месте переноса `wrap_comments` вместо
/// одного пробела: продолжение печатается под ведущим `;`.
const WRAP_INSERT: &str = "\n; ";

/// Код-часть строки: текст + спаны. Переиспользуется между кадрами.
///
/// Собирается [`compose_code`]; поля публичны для чтения (мосты вроде
/// `egui-graph` читают `text` и `spans`). Инварианты, которые держит
/// сборка и на которые опирается виджет: `chars == text.chars().count()`,
/// спаны отсортированы, не пересекаются и лежат на границах символов
/// `text`, `comment_start` — char-индекс внутри `text`. Меняйте поля
/// только через [`compose_code`] / [`wrap_comment_in_place`].
///
/// При `wrap_comments` `text` — **отображаемый** текст: на местах
/// переноса вместо пробела стоит `\n; `. Логический текст (для
/// копирования, закладок) — [`Self::unwrapped`] и
/// [`Self::logical_slice_chars`]: он не зависит от ширины окна и
/// совпадает с текстом той же строки вне окна.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CodeText {
    pub text: String,
    pub spans: SmallVec<[TokenSpan; 16]>,
    /// Char-индекс, с которого начинается `; комментарий` (включая `; `).
    pub comment_start: Option<usize>,
    /// Длина текста в символах.
    pub chars: usize,
    /// Точки переноса `wrap_comments`: byte-индексы в `text` по
    /// возрастанию, с каждого стоит [`WRAP_INSERT`] (3 байта, 3 символа)
    /// вместо одного пробела логического текста. Пусто — без переноса.
    wraps: SmallVec<[usize; 4]>,
}

impl CodeText {
    pub fn clear(&mut self) {
        self.text.clear();
        self.spans.clear();
        self.comment_start = None;
        self.chars = 0;
        self.wraps.clear();
    }

    /// Перенесён ли текст (`wrap_comments`): в [`Self::text`] есть
    /// вставленные `\n; `.
    #[must_use]
    pub fn is_wrapped(&self) -> bool {
        !self.wraps.is_empty()
    }

    /// Логический текст — без вставок переноса (каждая `\n; ` снова
    /// пробел). Без переноса — заимствование `text` без аллокации.
    #[must_use]
    pub fn unwrapped(&self) -> Cow<'_, str> {
        if self.wraps.is_empty() {
            return Cow::Borrowed(&self.text);
        }
        Cow::Owned(self.logical_bytes(0, self.text.len()))
    }

    /// Логическая подстрока по **отображаемому** char-диапазону `[a, b)`
    /// (индексы галлеи, char-selection): вставки переноса в диапазоне
    /// превращаются обратно в один пробел, даже если диапазон задевает
    /// вставку частично. Без переноса — то же, что [`Self::slice_chars`].
    #[must_use]
    pub fn logical_slice_chars(&self, a: usize, b: usize) -> Cow<'_, str> {
        if self.wraps.is_empty() {
            return Cow::Borrowed(self.slice_chars(a, b));
        }
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        Cow::Owned(self.logical_bytes(self.byte_at_char(a), self.byte_at_char(b)))
    }

    /// Логические byte-границы отображаемого диапазона. Частично задетая
    /// вставка переноса включает соответствующий исходный пробел целиком.
    pub(crate) fn logical_byte_range(&self, a: usize, b: usize) -> std::ops::Range<usize> {
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        let endpoint = |position: usize, end: bool| {
            let mut removed = 0;
            for &start in &self.wraps {
                let finish = start + WRAP_INSERT.len();
                if finish <= position {
                    removed += WRAP_INSERT.len() - 1;
                } else if start < position {
                    return start - removed + usize::from(end);
                } else {
                    break;
                }
            }
            position - removed
        };
        endpoint(self.byte_at_char(a), false)..endpoint(self.byte_at_char(b), true)
    }

    /// Отображаемые byte-границы сохраненного логического среза. Не строит
    /// полный unwrapped-текст и отказывает невалидным UTF-8 границам.
    fn display_byte_range(&self, range: std::ops::Range<usize>) -> Option<std::ops::Range<usize>> {
        let length = self.text.len() - self.wraps.len() * (WRAP_INSERT.len() - 1);
        if range.start > range.end || range.end > length {
            return None;
        }
        let endpoint = |position: usize| {
            let mut inserted = 0;
            for &start in &self.wraps {
                if position <= start - inserted {
                    break;
                }
                inserted += WRAP_INSERT.len() - 1;
            }
            position + inserted
        };
        let result = endpoint(range.start)..endpoint(range.end);
        (self.text.is_char_boundary(result.start) && self.text.is_char_boundary(result.end))
            .then_some(result)
    }

    pub(crate) fn display_char_range(
        &self,
        range: std::ops::Range<usize>,
    ) -> Option<std::ops::Range<usize>> {
        let range = self.display_byte_range(range)?;
        Some(self.text[..range.start].chars().count()..self.text[..range.end].chars().count())
    }

    pub(crate) fn logical_slice_bytes(
        &self,
        range: std::ops::Range<usize>,
    ) -> Option<Cow<'_, str>> {
        let range = self.display_byte_range(range)?;
        if self.wraps.is_empty() {
            Some(Cow::Borrowed(&self.text[range]))
        } else {
            Some(Cow::Owned(self.logical_bytes(range.start, range.end)))
        }
    }

    /// `text[ba..bb]` с заменой каждой задетой вставки переноса на пробел.
    fn logical_bytes(&self, ba: usize, bb: usize) -> String {
        let mut out = String::with_capacity(bb.saturating_sub(ba));
        let mut cur = ba;
        for &ws in &self.wraps {
            let we = ws + WRAP_INSERT.len();
            if we <= cur || ws >= bb {
                continue;
            }
            if ws > cur {
                out.push_str(&self.text[cur..ws]);
            }
            out.push(' ');
            cur = we;
        }
        if cur < bb {
            out.push_str(&self.text[cur..bb]);
        }
        out
    }

    /// Вернуть текст к логическому (снять перенос) — перед повторным
    /// переносом под другую ширину.
    fn unwrap_in_place(&mut self) {
        if self.wraps.is_empty() {
            return;
        }
        self.text = self.logical_bytes(0, self.text.len());
        self.chars -= self.wraps.len() * (WRAP_INSERT.len() - 1);
        self.wraps.clear();
        self.reset_comment_span();
    }

    /// Строка-комментарий: один спан `Comment` на весь текст.
    fn reset_comment_span(&mut self) {
        self.comment_start = Some(0);
        self.spans.clear();
        self.spans.push(TokenSpan {
            start: 0,
            end: self.chars,
            byte_start: 0,
            byte_end: self.text.len(),
            token: TokenRef::Comment,
        });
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

    /// Подстрока **отображаемого** текста по char-диапазону `[a, b)`. У
    /// перенесённого комментария захватывает вставки `\n; `; для
    /// копирования — [`Self::logical_slice_chars`].
    #[must_use]
    pub fn slice_chars(&self, a: usize, b: usize) -> &str {
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        let ba = self.byte_at_char(a);
        let bb = self.byte_at_char(b);
        &self.text[ba..bb]
    }

    /// Дописать текст токена, заменив управляющие символы пробелом (см.
    /// [`crate::LineBuilder`]: `\n` в однострочном слоте давал бы галлею
    /// на две строки). Возвращает число символов.
    fn push_clean(&mut self, s: &str) -> usize {
        if s.chars().any(char::is_control) {
            let mut n = 0;
            for c in s.chars() {
                self.text.push(if c.is_control() { ' ' } else { c });
                n += 1;
            }
            n
        } else {
            self.text.push_str(s);
            s.chars().count()
        }
    }

    fn push_token(&mut self, t: &Token, r: TokenRef) {
        let byte_start = self.text.len();
        let start = self.chars;
        let n = self.push_clean(&t.text);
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
/// Искусственный паддинг ограничен [`ListingConfig::MAX_COLUMN_CHARS`],
/// исходный текст токенов сохраняется целиком.
pub fn compose_code(line: &Line, cfg: &ListingConfig, out: &mut CodeText) {
    out.clear();
    // Прямой вызов helper тоже ограничивает искусственный паддинг, не текст.
    let mnemonic_width = cfg.mnemonic_width.min(ListingConfig::MAX_COLUMN_CHARS);
    let comment_column = cfg.comment_column.min(ListingConfig::MAX_COLUMN_CHARS);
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
        // `LineKind::Text`: без колонки мнемоники — токены идут подряд.
        if !line.operands.is_empty() && line.kind != LineKind::Text {
            let pad = if out.chars < mnemonic_width {
                mnemonic_width - out.chars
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
            let pad = if out.chars + 2 <= comment_column {
                comment_column - out.chars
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
        out.chars += out.push_clean(&c.text);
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
/// Перенос — чистая вставка: один пробел исходного текста на месте
/// разрыва заменяется на `\n; `, остальные символы (в том числе двойные
/// пробелы) сохраняются. Поэтому логический текст восстанавливается
/// точно ([`CodeText::unwrapped`]) — копирование не зависит от ширины
/// окна. Повторный вызов переносит заново от логического текста.
///
/// Строка не переносится, если `max_chars < 4` (нечего резать) или
/// уже помещается. Слово длиннее `max_chars - 2` не режется в
/// середине — уезжает на свою строку целиком, чтобы не портить
/// идентификаторы и адреса в диагностиках.
///
/// Возвращает количество визуальных строк, полученных из одной
/// логической (`1` — перенос не потребовался).
pub fn wrap_comment_in_place(code: &mut CodeText, max_chars: usize) -> u32 {
    code.unwrap_in_place();
    if max_chars < 4 || code.chars <= max_chars || !code.text.starts_with("; ") {
        return 1;
    }
    let chars: Vec<char> = code.text.chars().collect();
    let n = chars.len();
    // Тело visual-строки — после её `; `, не длиннее `per` символов.
    let per = max_chars - 2;
    let mut breaks: SmallVec<[usize; 8]> = SmallVec::new();
    // Char-индекс начала тела текущей visual-строки.
    let mut s = 2usize;
    while n - s > per {
        let lim = s + per; // < n: тело `[s, q)` помещается при q ≤ lim
        let q = (s + 1..=lim)
            .rev()
            .find(|&i| chars[i] == ' ')
            // Слово длиннее строки — целиком, до первого пробела после.
            .or_else(|| (lim + 1..n).find(|&i| chars[i] == ' '));
        let Some(q) = q else { break };
        if q + 1 >= n {
            // Пробел в самом конце: продолжение было бы пустым.
            break;
        }
        breaks.push(q);
        s = q + 1;
    }
    if breaks.is_empty() {
        return 1;
    }

    let mut text = String::with_capacity(code.text.len() + breaks.len() * 2);
    let mut next = breaks.iter().copied().peekable();
    for (i, &c) in chars.iter().enumerate() {
        if next.peek() == Some(&i) {
            next.next();
            code.wraps.push(text.len());
            text.push_str(WRAP_INSERT);
        } else {
            text.push(c);
        }
    }
    code.text = text;
    code.chars = n + breaks.len() * (WRAP_INSERT.len() - 1);
    code.reset_comment_span();
    u32::try_from(breaks.len() + 1).unwrap_or(u32::MAX)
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
                for c in seg.chars() {
                    out.push(if c.is_control() { ' ' } else { c });
                }
                let _ = write!(out, ":{addr:0width$X}", width = w);
            }
        }
        AddrFormat::Suffix => {
            let _ = write!(out, "{addr:X}h");
        }
    }
}

/// Число символов адреса в формате — для ширины колонки.
///
/// `SegOffset` использует минимум `hex_digits`, расширяясь под значение,
/// плюс сегмент длиной `seg_len`. `Compact` и `Suffix` печатают адрес без
/// ведущих нулей — их ширина считается по `max_addr` (наибольший адрес в
/// окне); стабильность колонки при прокрутке обеспечивает виджет,
/// запоминая максимум (high-water mark).
/// Непредставимая ширина с сегментом насыщается до `usize::MAX`.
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
            let w = (hex_digits as usize).clamp(1, 16).max(digits);
            if seg_len == 0 {
                w
            } else {
                seg_len.saturating_add(1).saturating_add(w)
            }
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
    push_hex_bytes(out, &bytes[..shown], " ", true);
    if overflow {
        if shown > 0 {
            out.push(' ');
        }
        out.push('+');
    }
}

/// Ширина колонки байтов в символах: `max` триплетов минус разделитель.
/// Непредставимый результат насыщается до `usize::MAX`.
#[must_use]
pub const fn bytes_width_chars(max: usize) -> usize {
    if max == 0 {
        0
    } else {
        (max - 1).saturating_mul(3).saturating_add(2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::LineBuilder;
    use crate::types::{SymbolId, Token};

    #[test]
    fn logical_byte_anchors_cover_partial_wrap_unicode_and_backward_ranges() {
        let code = CodeText {
            text: "α\n; β".into(),
            chars: 5,
            wraps: smallvec::smallvec![2],
            ..Default::default()
        };
        for (start, end, expected) in [
            (1, 2, " "),
            (2, 3, " "),
            (3, 4, " "),
            (4, 1, " "),
            (0, 5, "α β"),
            (4, 5, "β"),
        ] {
            let range = code.logical_byte_range(start, end);
            assert_eq!(code.logical_slice_bytes(range.clone()).unwrap(), expected);
            let display = code.display_char_range(range).unwrap();
            assert_eq!(
                code.logical_slice_chars(display.start, display.end),
                expected
            );
        }
        assert_eq!(code.logical_byte_range(4, 5), 3..5);
        assert!(code.logical_slice_bytes(1..3).is_none(), "граница внутри α");
        let unwrapped = CodeText {
            text: "α β".into(),
            chars: 3,
            ..Default::default()
        };
        assert_eq!(unwrapped.logical_slice_bytes(3..5).unwrap(), "β");
        assert_eq!(unwrapped.display_char_range(3..5), Some(2..3));
    }

    #[test]
    fn public_width_helpers_saturate_without_overflow() {
        for (bytes, expected) in [(0, 0), (1, 2), (8, 23), (usize::MAX, usize::MAX)] {
            assert_eq!(bytes_width_chars(bytes), expected);
        }
        assert_eq!(bytes_width_chars(usize::MAX / 3), usize::MAX - 1);
        assert_eq!(bytes_width_chars(usize::MAX / 3 + 1), usize::MAX);
        assert_eq!(
            address_width_chars(usize::MAX, AddrFormat::SegOffset { hex_digits: 16 }, 0),
            usize::MAX
        );
    }

    #[test]
    fn direct_compose_bounds_padding_and_generic_bytes_remain_lossless() {
        let mut line = Line::default();
        LineBuilder::new(&mut line)
            .mnemonic("mov")
            .register("rax")
            .comment("полный комментарий");
        let cfg = ListingConfig {
            mnemonic_width: usize::MAX,
            comment_column: usize::MAX,
            ..Default::default()
        };
        let mut code = CodeText::default();
        compose_code(&line, &cfg, &mut code);
        assert!(code.text.starts_with("mov"));
        assert!(code.text.ends_with("полный комментарий"));
        assert!(code.chars < ListingConfig::MAX_COLUMN_CHARS + 100);
        let bytes = [0xAB; ListingConfig::MAX_VISIBLE_BYTES + 1];
        let mut text = String::new();
        format_bytes(&bytes, usize::MAX, &mut text);
        assert_eq!(text.split_whitespace().count(), bytes.len());
        assert!(!text.contains('+'));
    }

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
        format_address(
            ".text",
            0x0040_1000,
            AddrFormat::seg_offset_bits(32),
            &mut s,
        );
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
        format_address(
            "",
            0xFF_FFFF,
            AddrFormat::SegOffset { hex_digits: 4 },
            &mut s,
        );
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
    fn address_width_matches_actual_unicode_and_expanded_digits() {
        for seg in ["", ".text", "сегмент界", "a\n\t\u{7}b"] {
            for addr in [0, 1, 0xFFFF, 0x1_0000_0000, u64::MAX] {
                for hex_digits in [0, 1, 4, 8, 16, 99] {
                    let fmt = AddrFormat::SegOffset { hex_digits };
                    let mut text = String::new();
                    format_address(seg, addr, fmt, &mut text);
                    assert_eq!(
                        address_width_chars(seg.chars().count(), fmt, addr),
                        text.chars().count()
                    );
                    assert!(!text.chars().any(char::is_control));
                }
            }
        }
        let mut text = String::new();
        format_address(
            "a\n\t\u{7}b",
            1,
            AddrFormat::SegOffset { hex_digits: 4 },
            &mut text,
        );
        assert_eq!(text, "a   b:0001");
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
        LineBuilder::new(&mut l).kind(LineKind::Comment).comment(
            "PE0064 scanned 5 data section(s) with 34 vtable(s) from a private type recovery",
        );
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
        assert_eq!(
            c.text, before,
            "при слишком узкой полосе wrap не применяется"
        );
    }

    #[test]
    fn wrapped_comment_unwraps_to_exact_logical_text() {
        // Копирование не должно зависеть от ширины окна: логический текст
        // перенесённого комментария — байт в байт исходный, включая
        // двойные пробелы, которые раньше терялись после разрыва.
        let src = "alpha beta  gamma delta epsilon zeta eta theta iota kappa";
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .kind(LineKind::Comment)
            .comment(src);
        let mut plain = CodeText::default();
        compose_code(&l, &cfg(), &mut plain);
        for width in [8, 12, 17, 25, 40] {
            let mut c = plain.clone();
            let rows = wrap_comment_in_place(&mut c, width);
            assert!(rows >= 2, "ширина {width}: {rows}");
            assert!(c.is_wrapped());
            assert_eq!(c.chars, c.text.chars().count(), "инвариант chars");
            assert_eq!(c.spans[0].byte_end, c.text.len());
            assert_eq!(c.text.matches('\n').count() + 1, rows as usize);
            assert_eq!(c.unwrapped(), plain.text, "ширина {width}");
            assert_eq!(c.logical_slice_chars(0, c.chars), plain.text);
            // Повторный перенос под другую ширину — от логического текста.
            wrap_comment_in_place(&mut c, width + 7);
            assert_eq!(c.unwrapped(), plain.text);
        }
        assert!(!plain.is_wrapped());
        assert!(
            matches!(plain.unwrapped(), Cow::Borrowed(_)),
            "без аллокации"
        );
    }

    #[test]
    fn char_selection_across_wrap_does_not_capture_inserted_chars() {
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .kind(LineKind::Comment)
            .comment("aaaa bbbb cccc dddd");
        let mut c = CodeText::default();
        compose_code(&l, &cfg(), &mut c);
        wrap_comment_in_place(&mut c, 8);
        let nl = c.text.find('\n').expect("перенос есть");
        let ch_nl = c.text[..nl].chars().count();
        // Отображаемый срез захватывает `\n; `, логический — нет.
        assert!(c.slice_chars(ch_nl - 2, ch_nl + 7).contains('\n'));
        let s = c.logical_slice_chars(ch_nl - 2, ch_nl + 7);
        assert!(!s.contains('\n') && !s.contains(';'), "{s:?}");
        assert_eq!(s, "aa bbbb");
        // Срез, начинающийся внутри вставки, даёт её пробел.
        assert_eq!(c.logical_slice_chars(ch_nl + 1, ch_nl + 7), " bbbb");
        // Обратный порядок концов — то же.
        assert_eq!(c.logical_slice_chars(ch_nl + 7, ch_nl - 2), "aa bbbb");
    }

    #[test]
    fn compose_replaces_control_chars_even_in_manual_lines() {
        // Строку можно собрать и в обход билдера (`line_mut`, поля
        // `Line` публичны): `\n` в тексте токена не должен давать галлею на
        // две строки в однострочном слоте.
        let mut l = Line::default();
        l.mnemonic = Some(Token::new("mo\nv", crate::types::TokenClass::Mnemonic));
        l.operands
            .push(Token::new("r\tax", crate::types::TokenClass::Register));
        l.comment = Some(Token::new("a\r\nb", crate::types::TokenClass::Comment));
        let mut c = CodeText::default();
        compose_code(&l, &cfg(), &mut c);
        assert!(!c.text.chars().any(char::is_control), "{:?}", c.text);
        assert_eq!(c.chars, c.text.chars().count());
        assert_eq!(
            c.slice_chars(c.spans[0].start, c.spans[0].end),
            "mo v",
            "спаны на тех же местах"
        );
        assert!(c.text.ends_with("; a  b"));
    }

    #[test]
    fn seg_offset_bits_maps_common_widths() {
        assert_eq!(
            AddrFormat::seg_offset_bits(64),
            AddrFormat::SegOffset { hex_digits: 16 }
        );
        assert_eq!(
            AddrFormat::seg_offset_bits(32),
            AddrFormat::SegOffset { hex_digits: 8 }
        );
        assert_eq!(
            AddrFormat::seg_offset_bits(16),
            AddrFormat::SegOffset { hex_digits: 4 }
        );
        assert_eq!(
            AddrFormat::seg_offset_bits(8),
            AddrFormat::SegOffset { hex_digits: 2 }
        );
        // Кламп нижней (0-bit).
        assert_eq!(
            AddrFormat::seg_offset_bits(0),
            AddrFormat::SegOffset { hex_digits: 1 }
        );
        // Кламп верхней (>64-bit).
        assert_eq!(
            AddrFormat::seg_offset_bits(255),
            AddrFormat::SegOffset { hex_digits: 16 }
        );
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
