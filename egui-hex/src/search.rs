//! Поиск: образец с масками, задача с бюджетом времени, состояние.
//!
//! `SearchJob` — чистая state-machine: `step(source, patches, budget)`
//! читает чанки, накладывает патчи и ищет; виджет вызывает её каждый кадр
//! с бюджетом `cfg.search.budget_ms`, потребитель может гонять на своём
//! потоке. Бюджет проверяется и внутри чанка (дырки источника без
//! [`HexSource::next_readable`] стоят вызов `read` на байт). Область —
//! весь источник или диапазон ([`SearchScope`]), обход — вперёд или назад;
//! при `cap` дальше — только счётчик `total`.

use std::ops::Range;
use std::time::{Duration, Instant};

use crate::config::{Endian, HexLabels, TextEncoding};
use crate::patches::Patches;
use crate::source::{HexSource, read_holes};

/// Верхняя граница основного чанка; overlap образца добавляется отдельно.
pub const MAX_SEARCH_CHUNK_BYTES: usize = 1024 * 1024;
/// Максимальный образец: превышение — явная ошибка, а не усечение.
pub const MAX_SEARCH_PATTERN_BYTES: usize = 64 * 1024;

fn validate_pattern(pattern: &Pattern) -> Result<(), PatternError> {
    if pattern.bytes.len() != pattern.mask.len() {
        Err(PatternError::LenMismatch)
    } else if pattern.len() > MAX_SEARCH_PATTERN_BYTES {
        Err(PatternError::TooLarge)
    } else {
        Ok(())
    }
}

/// Что ищем.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SearchQuery {
    /// `4D 5A ?? 00`, `4?`, `0x4D`, запятые/пробелы игнорируются.
    Hex(String),
    Text {
        text: String,
        encoding: TextEncoding,
        ignore_case: bool,
    },
    Integer {
        value: i128,
        /// Байт: 1, 2, 4, 8.
        width: u8,
        endian: Endian,
    },
}

/// Где и в каком направлении искать.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct SearchScope {
    /// Диапазон смещений (`None` — весь источник). Совпадение должно лежать
    /// в нём целиком.
    pub range: Option<Range<u64>>,
    /// Обход от конца диапазона к началу: при `cap`/`first_only`
    /// сохраняются совпадения, ближайшие к концу («найти предыдущее»).
    pub backward: bool,
    /// Остановиться на первом совпадении по ходу обхода — «найти
    /// следующее/предыдущее» без прохода по всему источнику.
    pub first_only: bool,
}

impl SearchScope {
    /// Ближайшее совпадение после смещения (`from` исключительно).
    #[must_use]
    pub fn next_after(from: u64, len: u64) -> Self {
        Self {
            range: Some(from.saturating_add(1).min(len)..len),
            backward: false,
            first_only: true,
        }
    }

    /// Ближайшее совпадение, начинающееся до смещения `before`. Совпадение
    /// может заходить за `before` — ищется в `[0, before + plen - 1)`,
    /// поэтому длина образца нужна заранее.
    #[must_use]
    pub fn prev_before(before: u64, pattern_len: usize, len: u64) -> Self {
        let end = before
            .saturating_add(pattern_len.saturating_sub(1) as u64)
            .min(len);
        Self {
            range: Some(0..end),
            backward: true,
            first_only: true,
        }
    }
}

/// Образец: `bytes[i] & mask[i]` должно совпасть с `data & mask[i]`.
/// Маска `0xFF` — точно, `0x00` — любой, `0xF0/0x0F` — нибл, `0xDF` —
/// ASCII-буква без учёта регистра.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Pattern {
    pub bytes: Vec<u8>,
    pub mask: Vec<u8>,
}

/// Ошибка сборки образца поиска. Текст — [`PatternError::message`] (по
/// подписям хоста) или `Display` (русский).
#[derive(Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum PatternError {
    /// `bytes` и `mask` разной длины.
    LenMismatch,
    /// Образец длиннее [`MAX_SEARCH_PATTERN_BYTES`].
    TooLarge,
    /// Нечётное число символов в hex-токене.
    OddHex,
    /// Не hex-символ.
    NotHex(char),
    /// Нет ни одного байта.
    Empty,
    /// Одни маски `??`.
    OnlyMasks,
    /// Пустая строка запроса.
    EmptyText,
    /// Символ не представим в однобайтовой кодировке.
    Unrepresentable { c: char, encoding: TextEncoding },
    /// Ширина целого не 1/2/4/8.
    Width(u8),
    /// Значение не помещается в ширину.
    ValueRange { value: i128, bytes: usize },
}

impl PatternError {
    /// Текст ошибки по подписям интерфейса.
    #[must_use]
    pub fn message(&self, t: &HexLabels) -> String {
        use crate::config::fill;
        match self {
            Self::LenMismatch => t.pat_err_len_mismatch.to_string(),
            Self::TooLarge => fill(
                &t.pat_err_too_large,
                &[("max", &MAX_SEARCH_PATTERN_BYTES.to_string())],
            ),
            Self::OddHex => t.pat_err_odd_hex.to_string(),
            Self::NotHex(c) => fill(&t.pat_err_not_hex, &[("c", &c.to_string())]),
            Self::Empty => t.pat_err_empty.to_string(),
            Self::OnlyMasks => t.pat_err_only_masks.to_string(),
            Self::EmptyText => t.pat_err_empty_text.to_string(),
            Self::Unrepresentable { c, encoding } => fill(
                &t.pat_err_unrepresentable,
                &[("c", &c.to_string()), ("enc", encoding.label())],
            ),
            Self::Width(w) => fill(&t.pat_err_width, &[("width", &w.to_string())]),
            Self::ValueRange { value, bytes } => fill(
                &t.pat_err_value_range,
                &[("value", &value.to_string()), ("n", &bytes.to_string())],
            ),
        }
    }
}

impl std::fmt::Display for PatternError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message(&HexLabels::russian()))
    }
}

impl std::error::Error for PatternError {}

impl Pattern {
    /// Разобрать hex-строку с масками; ошибка — русским текстом.
    pub fn parse_hex(s: &str) -> Result<Self, String> {
        Self::parse_hex_err(s).map_err(|e| e.to_string())
    }

    /// Текстовый образец; ошибка — русским текстом.
    pub fn from_text(
        text: &str,
        encoding: TextEncoding,
        ignore_case: bool,
    ) -> Result<Self, String> {
        Self::from_text_err(text, encoding, ignore_case).map_err(|e| e.to_string())
    }

    /// Целое заданной ширины; ошибка — русским текстом.
    pub fn from_int(value: i128, width: u8, endian: Endian) -> Result<Self, String> {
        Self::from_int_err(value, width, endian).map_err(|e| e.to_string())
    }

    /// Образец по запросу; ошибка — русским текстом.
    pub fn from_query(q: &SearchQuery) -> Result<Self, String> {
        Self::from_query_err(q).map_err(|e| e.to_string())
    }

    /// Образец по запросу; ошибка — текстом из `labels`.
    pub fn from_query_in(q: &SearchQuery, labels: &HexLabels) -> Result<Self, String> {
        Self::from_query_err(q).map_err(|e| e.message(labels))
    }
}

impl Pattern {
    #[must_use]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Разобрать hex-строку с масками.
    pub fn parse_hex_err(s: &str) -> Result<Self, PatternError> {
        let mut bytes = Vec::new();
        let mut mask = Vec::new();
        for raw in s
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
        {
            let tok = raw
                .strip_prefix("0x")
                .or_else(|| raw.strip_prefix("0X"))
                .unwrap_or(raw);
            // Токен может быть склейкой пар: `4D5A9000` или `4D??`.
            let mut chars = tok.chars();
            while let Some(first) = chars.next() {
                let Some(second) = chars.next() else {
                    return Err(PatternError::OddHex);
                };
                if bytes.len() >= MAX_SEARCH_PATTERN_BYTES {
                    return Err(PatternError::TooLarge);
                }
                let mut b = 0u8;
                let mut m = 0u8;
                for (k, c) in [first, second].into_iter().enumerate() {
                    let shift = if k == 0 { 4 } else { 0 };
                    match c {
                        '?' => {}
                        _ => {
                            let d = c.to_digit(16).ok_or(PatternError::NotHex(c))?;
                            b |= (d as u8) << shift;
                            m |= 0xF << shift;
                        }
                    }
                }
                bytes.push(b);
                mask.push(m);
            }
        }
        if bytes.is_empty() {
            return Err(PatternError::Empty);
        }
        if mask.iter().all(|&m| m == 0) {
            return Err(PatternError::OnlyMasks);
        }
        Ok(Self { bytes, mask })
    }

    /// Текст в байтах кодировки; без регистра — маска `0xDF` на буквах
    /// ASCII. Символ, непредставимый в однобайтовой кодировке, — ошибка
    /// (раньше молча становился `?` и искалось не то).
    pub fn from_text_err(
        text: &str,
        encoding: TextEncoding,
        ignore_case: bool,
    ) -> Result<Self, PatternError> {
        let encoded_len = match encoding {
            TextEncoding::Ascii | TextEncoding::Latin1 => {
                text.chars().take(MAX_SEARCH_PATTERN_BYTES + 1).count()
            }
            TextEncoding::Utf8 => text.len(),
            TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
                text.encode_utf16()
                    .take(MAX_SEARCH_PATTERN_BYTES / 2 + 1)
                    .count()
                    * 2
            }
        };
        if encoded_len > MAX_SEARCH_PATTERN_BYTES {
            return Err(PatternError::TooLarge);
        }
        let mut bytes = Vec::with_capacity(encoded_len);
        let mut mask = Vec::with_capacity(encoded_len);
        let push = |bytes: &mut Vec<u8>, mask: &mut Vec<u8>, b: u8, letter: bool| {
            if ignore_case && letter {
                bytes.push(b & 0xDF);
                mask.push(0xDF);
            } else {
                bytes.push(b);
                mask.push(0xFF);
            }
        };
        match encoding {
            TextEncoding::Ascii | TextEncoding::Latin1 => {
                for c in text.chars() {
                    let b = u8::try_from(u32::from(c))
                        .map_err(|_| PatternError::Unrepresentable { c, encoding })?;
                    push(&mut bytes, &mut mask, b, c.is_ascii_alphabetic());
                }
            }
            TextEncoding::Utf8 => {
                for c in text.chars() {
                    let mut buf = [0u8; 4];
                    let s = c.encode_utf8(&mut buf);
                    for &b in s.as_bytes() {
                        push(&mut bytes, &mut mask, b, c.is_ascii_alphabetic());
                    }
                }
            }
            TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
                let be = encoding == TextEncoding::Utf16Be;
                for c in text.chars() {
                    let mut units = [0u16; 2];
                    let n = c.encode_utf16(&mut units).len();
                    let letter = c.is_ascii_alphabetic();
                    for u in &units[..n] {
                        let [lo, hi] = u.to_le_bytes();
                        // Маска регистра — на младшем байте код-юнита.
                        if be {
                            bytes.push(hi);
                            mask.push(0xFF);
                            push(&mut bytes, &mut mask, lo, letter);
                        } else {
                            push(&mut bytes, &mut mask, lo, letter);
                            bytes.push(hi);
                            mask.push(0xFF);
                        }
                    }
                }
            }
        }
        Ok(Self { bytes, mask })
    }

    /// Целое заданной ширины.
    pub fn from_int_err(value: i128, width: u8, endian: Endian) -> Result<Self, PatternError> {
        let w = usize::from(width);
        if !matches!(w, 1 | 2 | 4 | 8) {
            return Err(PatternError::Width(width));
        }
        let bits = w as u32 * 8;
        let min = -(1i128 << (bits - 1));
        let max_u = (1i128 << bits) - 1;
        if value < min || value > max_u {
            return Err(PatternError::ValueRange { value, bytes: w });
        }
        let v = (value as u128) as u64; // двоичное дополнение, младшие `w` байт
        let le = v.to_le_bytes();
        let bytes: Vec<u8> = match endian {
            Endian::Little => le[..w].to_vec(),
            Endian::Big => le[..w].iter().rev().copied().collect(),
        };
        Ok(Self {
            mask: vec![0xFF; w],
            bytes,
        })
    }

    /// Собрать образец по запросу.
    pub fn from_query_err(q: &SearchQuery) -> Result<Self, PatternError> {
        match q {
            SearchQuery::Hex(s) => Self::parse_hex_err(s),
            SearchQuery::Text {
                text,
                encoding,
                ignore_case,
            } => {
                if text.is_empty() {
                    return Err(PatternError::EmptyText);
                }
                Self::from_text_err(text, *encoding, *ignore_case)
            }
            SearchQuery::Integer {
                value,
                width,
                endian,
            } => Self::from_int_err(*value, *width, *endian),
        }
    }

    /// Совпадает ли образец в начале `hay`.
    #[inline]
    fn matches_at(&self, hay: &[u8]) -> bool {
        hay.len() >= self.bytes.len()
            && self
                .bytes
                .iter()
                .zip(&self.mask)
                .zip(hay)
                .all(|((&b, &m), &h)| (h & m) == b)
    }

    /// Все начала совпадений в `hay` (перекрывающиеся допускаются).
    pub fn find_all(&self, hay: &[u8], mut f: impl FnMut(usize) -> bool) {
        let n = self.bytes.len();
        if n == 0 || hay.len() < n {
            return;
        }
        let last = hay.len() - n;
        // Пропуск по первому точному байту — `position` векторизуется.
        let (b0, m0) = (self.bytes[0], self.mask[0]);
        let mut i = 0usize;
        while i <= last {
            if m0 == 0xFF {
                match hay[i..=last].iter().position(|&h| h == b0) {
                    Some(p) => i += p,
                    None => return,
                }
            }
            if self.matches_at(&hay[i..]) && !f(i) {
                return;
            }
            i += 1;
        }
    }
}

/// Блок обратного обхода: начала `[lo, hi)` проверяются вперёд
/// (с `next`), находки копятся и сбрасываются в результаты по убыванию,
/// когда блок пройден целиком.
#[derive(Clone, Debug)]
struct BackBlock {
    lo: u64,
    hi: u64,
    next: u64,
    hits: Vec<u64>,
}

/// Задача поиска по источнику с бюджетом времени.
#[derive(Clone, Debug)]
pub struct SearchJob {
    pattern: Pattern,
    /// Область `[start, end)`.
    start: u64,
    end: u64,
    /// Вперёд — начало следующего чанка; назад — верх ещё не пройденной
    /// части.
    pos: u64,
    backward: bool,
    first_only: bool,
    block: Option<BackBlock>,
    chunk: Vec<u8>,
    valid: Vec<bool>,
    chunk_size: usize,
    results: Vec<u64>,
    total: u64,
    cap: usize,
    done: bool,
    error: Option<String>,
    error_kind: Option<PatternError>,
}

impl SearchJob {
    /// Поиск по всему источнику вперёд.
    #[must_use]
    pub fn new(pattern: Pattern, len: u64, cap: usize, chunk_size: usize) -> Self {
        Self::with_scope(pattern, len, &SearchScope::default(), cap, chunk_size)
    }

    /// Поиск в области `scope` (диапазон зажимается в `[0, len)`).
    #[must_use]
    pub fn with_scope(
        pattern: Pattern,
        len: u64,
        scope: &SearchScope,
        cap: usize,
        chunk_size: usize,
    ) -> Self {
        let (start, end) = scope
            .range
            .as_ref()
            .map_or((0, len), |r| (r.start.min(len), r.end.min(len)));
        let end = end.max(start);
        let error_kind = validate_pattern(&pattern).err();
        let error = error_kind.as_ref().map(ToString::to_string);
        let done = error.is_some() || pattern.is_empty() || end - start < pattern.len() as u64;
        Self {
            pattern,
            start,
            end,
            pos: if scope.backward { end } else { start },
            backward: scope.backward,
            first_only: scope.first_only,
            block: None,
            chunk: Vec::new(),
            valid: Vec::new(),
            chunk_size: chunk_size.clamp(4096, MAX_SEARCH_CHUNK_BYTES),
            results: Vec::new(),
            total: 0,
            cap: if scope.first_only { 1 } else { cap },
            done,
            error,
            error_kind,
        }
    }

    /// Cooperative budget: между ограниченными чанками и чтениями проверяем
    /// время. Сам `HexSource::read` и один scan нельзя прервать; это не hard
    /// deadline. Нулевой бюджет всё равно делает минимальный progress.
    /// Возвращает `true`, если задача завершена (включая [`Self::error`]).
    pub fn step(&mut self, source: &dyn HexSource, patches: &Patches, budget: Duration) -> bool {
        if self.done {
            return true;
        }
        let now = Instant::now();
        // Duration::MAX не представим как Instant. Ограничение одного шага
        // исключает panic и бесконечный poll огромного источника.
        let deadline = now
            .checked_add(budget.min(Duration::from_secs(1)))
            .unwrap_or(now);
        loop {
            let finished = if self.backward {
                self.step_backward(source, patches, deadline)
            } else {
                self.step_forward(source, patches, deadline)
            };
            if finished {
                self.done = true;
                break;
            }
            if Instant::now() >= deadline {
                break;
            }
        }
        self.done
    }

    /// Прочитать `[from, from + want)` в чанк с патчами; возвращает длину
    /// пройденного (дедлайн может оборвать чтение, но не раньше длины
    /// образца).
    fn fill(
        &mut self,
        source: &dyn HexSource,
        patches: &Patches,
        from: u64,
        want: usize,
        deadline: Instant,
    ) -> usize {
        self.chunk.resize(want, 0);
        self.valid.resize(want, false);
        let plen = self.pattern.len();
        let r = read_holes(
            source,
            from,
            &mut self.chunk,
            Some(&mut self.valid),
            Some((deadline, plen)),
        );
        let got = r.covered;
        self.chunk.truncate(got);
        self.valid.truncate(got);
        patches.apply_to(&mut self.chunk, from);
        for (off, _, new) in patches.segments(from..from + got as u64) {
            let i = (off - from) as usize;
            self.valid[i..i + new.len()].fill(true);
        }
        got
    }

    /// Совпадения с началом `< limit` в текущем чанке (без задевающих
    /// дырку). `f(i)` — `false` останавливает обход.
    fn scan(&self, limit: usize, mut f: impl FnMut(usize) -> bool) {
        let plen = self.pattern.len();
        let valid = &self.valid;
        let any_hole = valid.iter().any(|&v| !v);
        self.pattern.find_all(&self.chunk, |i| {
            if i >= limit {
                return false;
            }
            if any_hole && valid[i..i + plen].iter().any(|&v| !v) {
                return true;
            }
            f(i)
        });
    }

    /// Один чанк вперёд. `true` — задача завершена.
    fn step_forward(&mut self, source: &dyn HexSource, patches: &Patches, dl: Instant) -> bool {
        let plen = self.pattern.len();
        let overlap = plen - 1;
        if self.end - self.pos < plen as u64 {
            return true;
        }
        let want = ((self.chunk_size + overlap) as u64).min(self.end - self.pos) as usize;
        let pos = self.pos;
        let got = self.fill(source, patches, pos, want, dl);
        let is_last = pos + got as u64 >= self.end;
        // Совпадения с началом в последних `overlap` байтах найдёт
        // следующий чанк.
        let limit = if is_last {
            got
        } else {
            got.saturating_sub(overlap)
        };
        let mut hits = Vec::new();
        let first_only = self.first_only;
        self.scan(limit, |i| {
            hits.push(pos + i as u64);
            !first_only
        });
        for h in hits {
            self.total += 1;
            if self.results.len() < self.cap {
                self.results.push(h);
            }
        }
        self.pos += limit.max(1) as u64;
        is_last || (self.first_only && !self.results.is_empty())
    }

    /// Шаг назад: блоки от конца области, внутри блока — вперёд (так
    /// дедлайн может оборвать блок на середине без потери места).
    fn step_backward(&mut self, source: &dyn HexSource, patches: &Patches, dl: Instant) -> bool {
        let plen = self.pattern.len();
        let overlap = plen - 1;
        let mut b = match self.block.take() {
            Some(b) => b,
            None => {
                // Начала `[lo, hi)`: совпадение должно кончаться до `end`.
                let hi = self.pos.min(self.end - (plen as u64 - 1));
                if hi <= self.start {
                    return true;
                }
                let lo = hi.saturating_sub(self.chunk_size as u64).max(self.start);
                BackBlock {
                    lo,
                    hi,
                    next: lo,
                    hits: Vec::new(),
                }
            }
        };
        let read_end = (b.hi + overlap as u64).min(self.end);
        let want = (read_end - b.next) as usize;
        let got = self.fill(source, patches, b.next, want, dl);
        let reached = b.next + got as u64 >= read_end;
        let span = (b.hi - b.next) as usize;
        let limit = if reached {
            span
        } else {
            got.saturating_sub(overlap).min(span)
        };
        let base = b.next;
        self.scan(limit, |i| {
            b.hits.push(base + i as u64);
            true
        });
        b.next += limit.max(1) as u64;
        if b.next < b.hi {
            self.block = Some(b);
            return false;
        }
        // Блок пройден: находки — по убыванию.
        for &h in b.hits.iter().rev() {
            self.total += 1;
            if self.results.len() < self.cap {
                self.results.push(h);
            }
            if self.first_only {
                return true;
            }
        }
        self.pos = b.lo;
        b.lo <= self.start
    }

    #[must_use]
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Структурная причина ошибки конфигурации образца.
    #[must_use]
    pub fn error_kind(&self) -> Option<&PatternError> {
        self.error_kind.as_ref()
    }

    /// Ошибка конфигурации образца русским текстом.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Доля пройденного `0..=1`.
    #[must_use]
    pub fn progress(&self) -> f32 {
        let span = self.end - self.start;
        if self.done || span == 0 {
            return 1.0;
        }
        let passed = if self.backward {
            let inner = self.block.as_ref().map_or(0, |b| b.next - b.lo);
            (self.end - self.pos) + inner
        } else {
            self.pos - self.start
        };
        (passed as f64 / span as f64).clamp(0.0, 1.0) as f32
    }

    /// Найденные начала в порядке обхода: вперёд — по возрастанию, назад —
    /// по убыванию.
    #[must_use]
    pub fn results(&self) -> &[u64] {
        &self.results
    }

    /// Обход назад.
    #[must_use]
    pub fn is_backward(&self) -> bool {
        self.backward
    }

    #[must_use]
    pub fn total(&self) -> u64 {
        self.total
    }

    #[must_use]
    pub fn pattern(&self) -> &Pattern {
        &self.pattern
    }

    /// Забрать результаты (задача завершена или нет).
    pub fn take_results(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.results)
    }
}

/// Состояние поиска в виджете.
#[derive(Clone, Debug, Default)]
pub struct SearchState {
    pub query: Option<SearchQuery>,
    /// Область последнего запуска.
    pub scope: SearchScope,
    pub pattern: Pattern,
    /// Отсортированные начала совпадений (смещения), ≤ cap.
    pub results: Vec<u64>,
    /// Всего совпадений (включая не сохранённые).
    pub total: u64,
    /// Индекс текущего в `results`.
    pub current: Option<usize>,
    pub job: Option<SearchJob>,
    pub error: Option<String>,
    /// Структурная причина `error` — текст для интерфейса берётся по подписям
    /// хоста: [`PatternError::message`].
    pub error_kind: Option<PatternError>,
    /// Ключ актуальности результатов: длина и версия источника, версия
    /// патчей на момент завершения.
    pub(crate) key: Option<(u64, u64, u64)>,
    /// Сколько результатов задачи уже перенесено в `results`.
    synced: usize,
}

impl SearchState {
    #[must_use]
    pub fn running(&self) -> bool {
        self.job.as_ref().is_some_and(|j| !j.is_done())
    }

    #[must_use]
    pub fn progress(&self) -> f32 {
        self.job.as_ref().map_or(1.0, SearchJob::progress)
    }

    /// Начало текущего совпадения.
    #[must_use]
    pub fn current_offset(&self) -> Option<u64> {
        self.current.and_then(|i| self.results.get(i).copied())
    }

    pub fn clear(&mut self) {
        self.query = None;
        self.scope = SearchScope::default();
        self.pattern = Pattern::default();
        self.results.clear();
        self.total = 0;
        self.current = None;
        self.job = None;
        self.error = None;
        self.error_kind = None;
        self.key = None;
        self.synced = 0;
    }

    /// Запустить поиск.
    pub(crate) fn start(
        &mut self,
        query: SearchQuery,
        scope: SearchScope,
        len: u64,
        cap: usize,
        chunk: usize,
    ) {
        self.results.clear();
        self.total = 0;
        self.current = None;
        self.error = None;
        self.error_kind = None;
        self.synced = 0;
        // Ключ прошлой задачи к новой не относится: пока новая идёт,
        // «устарели» не показываем.
        self.key = None;
        match Pattern::from_query_err(&query) {
            Ok(p) => {
                let job = SearchJob::with_scope(p.clone(), len, &scope, cap, chunk);
                self.error = job.error().map(str::to_owned);
                self.error_kind = job.error_kind().cloned();
                self.pattern = p;
                self.job = Some(job);
            }
            Err(e) => {
                self.job = None;
                self.pattern = Pattern::default();
                self.error = Some(e.to_string());
                self.error_kind = Some(e);
            }
        }
        self.query = Some(query);
        self.scope = scope;
    }

    /// Шаг задачи; синхронизирует результаты (только новые — без копии
    /// всего списка каждый кадр). Возвращает `true`, если задача
    /// завершилась в этом вызове.
    pub(crate) fn tick(
        &mut self,
        source: &dyn HexSource,
        patches: &Patches,
        budget: Duration,
    ) -> bool {
        let Some(job) = self.job.as_mut() else {
            return false;
        };
        if job.is_done() {
            return false;
        }
        let done = job.step(source, patches, budget);
        let fresh = &job.results()[self.synced.min(job.results().len())..];
        if job.is_backward() {
            // Назад находки идут по убыванию и все меньше уже известных.
            let n = fresh.len();
            self.results.splice(0..0, fresh.iter().rev().copied());
            // Индекс текущего сдвигается вместе с префиксом.
            if let Some(c) = self.current.as_mut() {
                *c += n;
            }
        } else {
            self.results.extend_from_slice(fresh);
        }
        self.synced = job.results().len();
        self.total = job.total();
        if done {
            self.key = Some((source.len(), source.version(), patches.version()));
        }
        done
    }

    /// Индекс ближайшего совпадения с началом `>= from` (циклически).
    #[must_use]
    pub fn next_from(&self, from: u64) -> Option<usize> {
        if self.results.is_empty() {
            return None;
        }
        let i = self.results.partition_point(|&s| s < from);
        Some(if i < self.results.len() { i } else { 0 })
    }

    /// Индекс ближайшего совпадения с началом `< from` (циклически).
    #[must_use]
    pub fn prev_from(&self, from: u64) -> Option<usize> {
        if self.results.is_empty() {
            return None;
        }
        let i = self.results.partition_point(|&s| s < from);
        Some(if i > 0 { i - 1 } else { self.results.len() - 1 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hex_masks() {
        let p = Pattern::parse_hex("4D 5A ?? 4? ?0, 0xFF").unwrap();
        assert_eq!(p.bytes, vec![0x4D, 0x5A, 0x00, 0x40, 0x00, 0xFF]);
        assert_eq!(p.mask, vec![0xFF, 0xFF, 0x00, 0xF0, 0x0F, 0xFF]);
        let p = Pattern::parse_hex("4d5a9000").unwrap();
        assert_eq!(p.bytes, vec![0x4D, 0x5A, 0x90, 0x00]);
        assert!(Pattern::parse_hex("4D 5").is_err());
        assert!(Pattern::parse_hex("ZZ").is_err());
        assert!(Pattern::parse_hex("").is_err());
        assert!(Pattern::parse_hex("?? ??").is_err());
    }

    #[test]
    fn text_patterns() {
        let p = Pattern::from_text("Ab1", TextEncoding::Ascii, false).unwrap();
        assert_eq!(p.bytes, b"Ab1");
        assert_eq!(p.mask, vec![0xFF; 3]);
        let p = Pattern::from_text("Ab1", TextEncoding::Ascii, true).unwrap();
        assert_eq!(p.bytes, vec![b'A' & 0xDF, b'b' & 0xDF, b'1']);
        assert_eq!(p.mask, vec![0xDF, 0xDF, 0xFF]);
        assert!(p.matches_at(b"aB1"));
        assert!(!p.matches_at(b"aB2"));
        let p = Pattern::from_text("Hi", TextEncoding::Utf16Le, false).unwrap();
        assert_eq!(p.bytes, vec![b'H', 0, b'i', 0]);
        let p = Pattern::from_text("é", TextEncoding::Utf8, false).unwrap();
        assert_eq!(p.bytes, "é".as_bytes());
        let p = Pattern::from_text("é", TextEncoding::Latin1, false).unwrap();
        assert_eq!(p.bytes, vec![0xE9]);
    }

    #[test]
    fn int_patterns() {
        let p = Pattern::from_int(0x1234, 2, Endian::Little).unwrap();
        assert_eq!(p.bytes, vec![0x34, 0x12]);
        let p = Pattern::from_int(0x1234, 2, Endian::Big).unwrap();
        assert_eq!(p.bytes, vec![0x12, 0x34]);
        let p = Pattern::from_int(-1, 4, Endian::Little).unwrap();
        assert_eq!(p.bytes, vec![0xFF; 4]);
        let p = Pattern::from_int(255, 1, Endian::Little).unwrap();
        assert_eq!(p.bytes, vec![0xFF]);
        assert!(Pattern::from_int(256, 1, Endian::Little).is_err());
        assert!(Pattern::from_int(-129, 1, Endian::Little).is_err());
        assert!(Pattern::from_int(1, 3, Endian::Little).is_err());
        let p = Pattern::from_int(u64::MAX as i128, 8, Endian::Little).unwrap();
        assert_eq!(p.bytes, vec![0xFF; 8]);
    }

    #[test]
    fn find_all_overlapping_and_wildcards() {
        let p = Pattern::parse_hex("AA ?? AA").unwrap();
        let hay = [0xAAu8, 0x01, 0xAA, 0x02, 0xAA, 0xAA];
        let mut got = Vec::new();
        p.find_all(&hay, |i| {
            got.push(i);
            true
        });
        assert_eq!(got, vec![0, 2]);
        let p = Pattern::parse_hex("AA AA").unwrap();
        got.clear();
        p.find_all(&[0xAA, 0xAA, 0xAA], |i| {
            got.push(i);
            true
        });
        assert_eq!(got, vec![0, 1], "перекрывающиеся совпадения");
        // Маска на первом байте — без пропуска по position.
        let p = Pattern::parse_hex("?1 02").unwrap();
        got.clear();
        p.find_all(&[0x01, 0x02, 0x31, 0x02, 0x41, 0x03], |i| {
            got.push(i);
            true
        });
        assert_eq!(got, vec![0, 2]);
        // Ранний выход.
        got.clear();
        p.find_all(&[0x01, 0x02, 0x31, 0x02], |i| {
            got.push(i);
            false
        });
        assert_eq!(got, vec![0]);
    }

    #[test]
    fn job_finds_across_chunks_with_patches_and_cap() {
        // Источник 100 000 байт, образец `DE AD BE EF` на границах чанков.
        let mut data = vec![0u8; 100_000];
        let positions = [0u64, 4095, 4096 * 3 - 2, 50_000, 99_996];
        for &p in &positions {
            data[p as usize..p as usize + 4].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
        }
        let mut patches = Patches::new();
        // Патч превращает совпадение на 50 000 в несовпадение…
        let _ = patches.set(50_001, 0xAD, 0x00);
        // …и создаёт новое на 70 000.
        for (i, b) in [0xDEu8, 0xAD, 0xBE, 0xEF].iter().enumerate() {
            let _ = patches.set(70_000 + i as u64, 0, *b);
        }
        let pat = Pattern::parse_hex("DE AD BE EF").unwrap();
        let mut job = SearchJob::new(pat, data.len() as u64, 100, 4096);
        let mut steps = 0;
        while !job.step(&data, &patches, Duration::from_micros(50)) {
            steps += 1;
            assert!(steps < 10_000);
        }
        assert!(steps >= 1, "бюджет 50 мкс дробит работу");
        assert_eq!(
            job.results(),
            &[0, 4095, 4096 * 3 - 2, 70_000, 99_996],
            "границы чанков и патчи учтены"
        );
        assert_eq!(job.total(), 5);
        // Cap: сохраняются первые 2, счётчик полный.
        let pat = Pattern::parse_hex("DE AD BE EF").unwrap();
        let mut job = SearchJob::new(pat, data.len() as u64, 2, 4096);
        while !job.step(&data, &patches, Duration::from_secs(1)) {}
        assert_eq!(job.results().len(), 2);
        assert_eq!(job.total(), 5);
        assert_eq!(job.progress(), 1.0);
    }

    #[test]
    fn job_skips_holes_and_short_sources() {
        struct Holey;
        impl HexSource for Holey {
            fn len(&self) -> u64 {
                16
            }
            fn read(&self, offset: u64, out: &mut [u8]) -> usize {
                if offset == 5 {
                    return 0;
                }
                let end = (offset + out.len() as u64).min(16);
                let end = if offset < 5 { end.min(5) } else { end };
                let n = end.saturating_sub(offset) as usize;
                out[..n].fill(0x00);
                n
            }
        }
        // Образец из нулей совпадает везде, кроме мест, задевающих дырку 5.
        let pat = Pattern::parse_hex("00 00").unwrap();
        let mut job = SearchJob::new(pat, 16, 1000, 4096);
        while !job.step(&Holey, &Patches::new(), Duration::from_secs(1)) {}
        let r = job.results();
        assert!(!r.contains(&4) && !r.contains(&5));
        assert!(r.contains(&3) && r.contains(&6));
        assert_eq!(job.total(), 13);
        // Источник короче образца — сразу done.
        let pat = Pattern::parse_hex("00 00 00").unwrap();
        let job = SearchJob::new(pat, 2, 10, 4096);
        assert!(job.is_done());
    }

    #[test]
    fn state_navigation() {
        let mut s = SearchState::default();
        s.start(
            SearchQuery::Hex("01".into()),
            SearchScope::default(),
            8,
            100,
            4096,
        );
        let data = vec![1u8, 0, 1, 0, 0, 1, 0, 0];
        assert!(s.running());
        assert!(s.tick(&data, &Patches::new(), Duration::from_secs(1)));
        assert!(!s.running());
        assert_eq!(s.results, vec![0, 2, 5]);
        assert_eq!(s.next_from(0), Some(0));
        assert_eq!(s.next_from(1), Some(1));
        assert_eq!(s.next_from(6), Some(0), "циклически");
        assert_eq!(s.prev_from(5), Some(1));
        assert_eq!(s.prev_from(0), Some(2), "циклически");
        s.current = Some(1);
        assert_eq!(s.current_offset(), Some(2));
        s.start(
            SearchQuery::Hex("zz".into()),
            SearchScope::default(),
            8,
            100,
            4096,
        );
        assert!(s.error.is_some());
        assert!(!s.running());
        s.clear();
        assert!(s.query.is_none());
    }

    #[test]
    fn state_start_with_bad_query_clears_key() {
        // Регрессия: инвариант «key валиден только при непустой pattern».
        let mut s = SearchState::default();
        // Валидный запуск -> устанавливается ключ.
        s.start(
            SearchQuery::Hex("01".into()),
            SearchScope::default(),
            8,
            100,
            4096,
        );
        let data = vec![1u8, 0, 1, 0, 0, 1, 0, 0];
        let _ = s.tick(&data, &Patches::new(), Duration::from_secs(1));
        assert!(s.key.is_some(), "успешный поиск сохраняет ключ");
        // Плохая маска — ошибка; key должен обнулиться.
        s.start(
            SearchQuery::Hex("zz".into()),
            SearchScope::default(),
            8,
            100,
            4096,
        );
        assert!(s.error.is_some());
        assert!(s.key.is_none(), "ключ сброшен при ошибке pattern");
    }

    #[test]
    fn restart_resets_stale_key_while_new_job_runs() {
        let data = vec![1u8, 0, 1, 0];
        let mut s = SearchState::default();
        s.start(
            SearchQuery::Hex("01".into()),
            SearchScope::default(),
            4,
            100,
            4096,
        );
        let _ = s.tick(&data, &Patches::new(), Duration::from_secs(1));
        assert!(s.key.is_some());
        s.start(
            SearchQuery::Hex("00".into()),
            SearchScope::default(),
            4,
            100,
            4096,
        );
        assert!(s.key.is_none(), "ключ прошлой задачи не относится к новой");
    }

    #[test]
    fn unrepresentable_text_is_an_error_not_question_marks() {
        let e = Pattern::from_text("aЖ", TextEncoding::Ascii, false).unwrap_err();
        assert!(e.contains('Ж'), "{e}");
        let q = SearchQuery::Text {
            text: "€".into(),
            encoding: TextEncoding::Latin1,
            ignore_case: false,
        };
        assert!(Pattern::from_query_err(&q).is_err());
    }

    #[test]
    fn utf16be_pattern_and_case_mask() {
        let p = Pattern::from_text("Hi", TextEncoding::Utf16Be, true).unwrap();
        assert_eq!(p.bytes, vec![0, b'H' & 0xDF, 0, b'I' & 0xDF]);
        assert_eq!(p.mask, vec![0xFF, 0xDF, 0xFF, 0xDF]);
        assert!(p.matches_at(&[0, b'h', 0, b'I']));
        assert!(!p.matches_at(&[b'h', 0, b'i', 0]));
    }

    fn run(job: &mut SearchJob, data: &dyn HexSource) {
        let mut n = 0;
        while !job.step(data, &Patches::new(), Duration::from_micros(20)) {
            n += 1;
            assert!(n < 100_000);
        }
    }

    #[test]
    fn scoped_search_finds_only_matches_fully_inside_range() {
        let mut data = vec![0u8; 20_000];
        for p in [10usize, 100, 5000, 9998, 15_000] {
            data[p] = 0xAB;
            data[p + 1] = 0xCD;
        }
        let pat = Pattern::parse_hex("AB CD").unwrap();
        let scope = SearchScope {
            range: Some(100..9999),
            ..SearchScope::default()
        };
        let mut job = SearchJob::with_scope(pat, 20_000, &scope, 100, 4096);
        run(&mut job, &data);
        assert_eq!(job.results(), &[100, 5000], "9998 выходит за конец области");
    }

    #[test]
    fn backward_search_matches_forward_in_reverse_across_chunks() {
        let mut data = vec![0u8; 50_000];
        let pos = [0usize, 4093, 4096, 8190, 12_000, 49_997];
        for &p in &pos {
            data[p..p + 3].copy_from_slice(&[0xDE, 0xAD, 0xBE]);
        }
        let pat = Pattern::parse_hex("DE AD BE").unwrap();
        let mut fwd = SearchJob::new(pat.clone(), 50_000, 1000, 4096);
        run(&mut fwd, &data);
        let scope = SearchScope {
            backward: true,
            ..SearchScope::default()
        };
        let mut back = SearchJob::with_scope(pat.clone(), 50_000, &scope, 1000, 4096);
        run(&mut back, &data);
        let mut rev: Vec<u64> = back.results().to_vec();
        rev.reverse();
        assert_eq!(rev, fwd.results());
        assert_eq!(back.total(), pos.len() as u64);
        // «Найти предыдущее» от 12 000: ближайшее начало левее — 8190.
        let prev = SearchScope::prev_before(12_000, pat.len(), 50_000);
        let mut job = SearchJob::with_scope(pat.clone(), 50_000, &prev, 1000, 4096);
        run(&mut job, &data);
        assert_eq!(job.results(), &[8190]);
        // …а совпадение, начинающееся ровно левее границы и заходящее за
        // неё, тоже находится.
        let prev = SearchScope::prev_before(12_001, pat.len(), 50_000);
        let mut job = SearchJob::with_scope(pat.clone(), 50_000, &prev, 1000, 4096);
        run(&mut job, &data);
        assert_eq!(job.results(), &[12_000]);
        // «Найти следующее» от 4093: 4096.
        let next = SearchScope::next_after(4093, 50_000);
        let mut job = SearchJob::with_scope(pat, 50_000, &next, 1000, 4096);
        run(&mut job, &data);
        assert_eq!(job.results(), &[4096]);
        assert_eq!(job.total(), 1, "first_only не идёт дальше");
    }

    #[test]
    fn state_mirrors_backward_results_in_ascending_order() {
        let mut data = vec![0u8; 30_000];
        for p in [5usize, 9000, 20_000] {
            data[p] = 0x77;
        }
        let mut s = SearchState::default();
        let scope = SearchScope {
            backward: true,
            ..SearchScope::default()
        };
        s.start(SearchQuery::Hex("77".into()), scope, 30_000, 100, 4096);
        let mut n = 0;
        while !s.tick(&data, &Patches::new(), Duration::from_micros(5)) {
            n += 1;
            assert!(n < 100_000);
            assert!(s.results.windows(2).all(|w| w[0] < w[1]), "по возрастанию");
        }
        assert_eq!(s.results, vec![5, 9000, 20_000]);
    }

    #[test]
    fn search_budget_holds_inside_a_chunk_of_holes() {
        use std::cell::Cell;
        // Источник без карты дырок и сплошная дырка: байт за вызов `read`.
        struct Hole(Cell<u64>);
        impl HexSource for Hole {
            fn len(&self) -> u64 {
                1 << 40
            }
            fn read(&self, _: u64, _: &mut [u8]) -> usize {
                self.0.set(self.0.get() + 1);
                0
            }
        }
        let src = Hole(Cell::new(0));
        let pat = Pattern::parse_hex("AA").unwrap();
        let mut job = SearchJob::new(pat, 1 << 40, 10, 1 << 20);
        let t = Instant::now();
        assert!(!job.step(&src, &Patches::new(), Duration::from_millis(2)));
        assert!(
            t.elapsed() < Duration::from_millis(500),
            "{:?}",
            t.elapsed()
        );
        assert!(src.0.get() < (1 << 20), "чанк прерван бюджетом");
        assert!(job.progress() > 0.0);
    }
}
