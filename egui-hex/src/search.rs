//! Поиск: образец с масками, задача с бюджетом времени, состояние.
//!
//! `SearchJob` — чистая state-machine: `step(source, patches, budget)`
//! читает чанки, накладывает патчи и ищет; виджет вызывает её каждый кадр
//! с бюджетом `cfg.search.budget_ms`, потребитель может гонять на своём
//! потоке. Результаты отсортированы по построению; при `cap` дальше — только
//! счётчик `total`.

use std::time::{Duration, Instant};

use crate::config::{Endian, TextEncoding};
use crate::patches::Patches;
use crate::source::HexSource;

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

/// Образец: `bytes[i] & mask[i]` должно совпасть с `data & mask[i]`.
/// Маска `0xFF` — точно, `0x00` — любой, `0xF0/0x0F` — нибл, `0xDF` —
/// ASCII-буква без учёта регистра.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Pattern {
    pub bytes: Vec<u8>,
    pub mask: Vec<u8>,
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
    pub fn parse_hex(s: &str) -> Result<Self, String> {
        let mut bytes = Vec::new();
        let mut mask = Vec::new();
        let cleaned: String = s
            .replace(',', " ")
            .split_whitespace()
            .map(|tok| {
                tok.strip_prefix("0x")
                    .or_else(|| tok.strip_prefix("0X"))
                    .unwrap_or(tok)
            })
            .collect::<Vec<_>>()
            .join(" ");
        for tok in cleaned.split_whitespace() {
            // Токен может быть склейкой пар: `4D5A9000` или `4D??`.
            let chars: Vec<char> = tok.chars().collect();
            if !chars.len().is_multiple_of(2) {
                return Err(format!("нечётное число символов в «{tok}»"));
            }
            for pair in chars.chunks(2) {
                let mut b = 0u8;
                let mut m = 0u8;
                for (k, &c) in pair.iter().enumerate() {
                    let shift = if k == 0 { 4 } else { 0 };
                    match c {
                        '?' => {}
                        _ => {
                            let d = c
                                .to_digit(16)
                                .ok_or_else(|| format!("не hex-символ «{c}» в «{tok}»"))?;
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
            return Err("пустой образец".to_owned());
        }
        if mask.iter().all(|&m| m == 0) {
            return Err("образец из одних масок".to_owned());
        }
        Ok(Self { bytes, mask })
    }

    /// Текст в байтах кодировки; без регистра — маска `0xDF` на буквах ASCII.
    #[must_use]
    pub fn from_text(text: &str, encoding: TextEncoding, ignore_case: bool) -> Self {
        let mut bytes = Vec::with_capacity(text.len() * 2);
        let mut mask = Vec::with_capacity(text.len() * 2);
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
                    let b = if (c as u32) < 256 {
                        c as u32 as u8
                    } else {
                        b'?'
                    };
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
            TextEncoding::Utf16Le => {
                for c in text.chars() {
                    let mut units = [0u16; 2];
                    let n = c.encode_utf16(&mut units).len();
                    for u in &units[..n] {
                        let [lo, hi] = u.to_le_bytes();
                        push(&mut bytes, &mut mask, lo, c.is_ascii_alphabetic());
                        bytes.push(hi);
                        mask.push(0xFF);
                    }
                }
            }
        }
        Self { bytes, mask }
    }

    /// Целое заданной ширины.
    pub fn from_int(value: i128, width: u8, endian: Endian) -> Result<Self, String> {
        let w = usize::from(width);
        if !matches!(w, 1 | 2 | 4 | 8) {
            return Err(format!("ширина {width} не поддерживается"));
        }
        let bits = w as u32 * 8;
        let min = -(1i128 << (bits - 1));
        let max_u = (1i128 << bits) - 1;
        if value < min || value > max_u {
            return Err(format!("значение {value} не помещается в {w} байт"));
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
    pub fn from_query(q: &SearchQuery) -> Result<Self, String> {
        match q {
            SearchQuery::Hex(s) => Self::parse_hex(s),
            SearchQuery::Text {
                text,
                encoding,
                ignore_case,
            } => {
                if text.is_empty() {
                    return Err("пустая строка".to_owned());
                }
                Ok(Self::from_text(text, *encoding, *ignore_case))
            }
            SearchQuery::Integer {
                value,
                width,
                endian,
            } => Self::from_int(*value, *width, *endian),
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

/// Задача поиска по источнику с бюджетом времени.
#[derive(Clone, Debug)]
pub struct SearchJob {
    pattern: Pattern,
    /// Следующее смещение чанка.
    pos: u64,
    len: u64,
    chunk: Vec<u8>,
    valid: Vec<bool>,
    chunk_size: usize,
    results: Vec<u64>,
    total: u64,
    cap: usize,
    done: bool,
}

impl SearchJob {
    #[must_use]
    pub fn new(pattern: Pattern, len: u64, cap: usize, chunk_size: usize) -> Self {
        let done = pattern.is_empty() || len < pattern.len() as u64;
        Self {
            pattern,
            pos: 0,
            len,
            chunk: Vec::new(),
            valid: Vec::new(),
            chunk_size: chunk_size.max(4096),
            results: Vec::new(),
            total: 0,
            cap,
            done,
        }
    }

    /// Выполнять до исчерпания бюджета. Возвращает `true`, если задача
    /// завершена.
    pub fn step(&mut self, source: &dyn HexSource, patches: &Patches, budget: Duration) -> bool {
        if self.done {
            return true;
        }
        let t0 = Instant::now();
        let plen = self.pattern.len();
        let overlap = plen - 1;
        loop {
            if self.pos + plen as u64 > self.len {
                self.done = true;
                break;
            }
            let want = (self.chunk_size + overlap).min((self.len - self.pos) as usize);
            self.chunk.resize(want, 0);
            self.valid.resize(want, true);
            // Дырки читаем как нули; совпадения, задевающие дырку, пропускаем.
            let _ =
                crate::source::read_with_holes(source, self.pos, &mut self.chunk, &mut self.valid);
            patches.apply_to(&mut self.chunk, self.pos);
            if !patches.is_empty() {
                for (off, _, _) in patches.range(self.pos..self.pos + want as u64) {
                    self.valid[(off - self.pos) as usize] = true;
                }
            }
            let valid = &self.valid;
            let any_hole = valid.iter().any(|&v| !v);
            let base = self.pos;
            // Совпадения с началом в последних `overlap` байтах найдёт
            // следующий чанк.
            let limit = want.saturating_sub(overlap);
            let is_last = self.pos + want as u64 >= self.len;
            let results = &mut self.results;
            let total = &mut self.total;
            let cap = self.cap;
            self.pattern.find_all(&self.chunk, |i| {
                if i >= limit && !is_last {
                    return false;
                }
                if any_hole && valid[i..i + plen].iter().any(|&v| !v) {
                    return true;
                }
                *total += 1;
                if results.len() < cap {
                    results.push(base + i as u64);
                }
                true
            });
            self.pos += limit.max(1) as u64;
            if is_last {
                self.done = true;
                break;
            }
            if t0.elapsed() >= budget {
                break;
            }
        }
        self.done
    }

    #[must_use]
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Доля пройденного `0..=1`.
    #[must_use]
    pub fn progress(&self) -> f32 {
        if self.done || self.len == 0 {
            1.0
        } else {
            (self.pos as f64 / self.len as f64).clamp(0.0, 1.0) as f32
        }
    }

    #[must_use]
    pub fn results(&self) -> &[u64] {
        &self.results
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
    pub pattern: Pattern,
    /// Отсортированные начала совпадений (смещения), ≤ cap.
    pub results: Vec<u64>,
    /// Всего совпадений (включая не сохранённые).
    pub total: u64,
    /// Индекс текущего в `results`.
    pub current: Option<usize>,
    pub job: Option<SearchJob>,
    pub error: Option<String>,
    /// Ключ актуальности результатов: версии источника и патчей.
    pub(crate) key: Option<(u64, u64, u64)>,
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
        self.pattern = Pattern::default();
        self.results.clear();
        self.total = 0;
        self.current = None;
        self.job = None;
        self.error = None;
        self.key = None;
    }

    /// Запустить поиск.
    pub(crate) fn start(&mut self, query: SearchQuery, len: u64, cap: usize, chunk: usize) {
        self.results.clear();
        self.total = 0;
        self.current = None;
        self.error = None;
        match Pattern::from_query(&query) {
            Ok(p) => {
                self.job = Some(SearchJob::new(p.clone(), len, cap, chunk));
                self.pattern = p;
            }
            Err(e) => {
                self.job = None;
                self.pattern = Pattern::default();
                self.error = Some(e);
                // Инвариант: `key` валиден только с непустой pattern.
                self.key = None;
            }
        }
        self.query = Some(query);
    }

    /// Шаг задачи; синхронизирует результаты. Возвращает `true`, если
    /// задача завершилась в этом вызове.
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
        // Результаты видны по мере накопления.
        self.results.clear();
        self.results.extend_from_slice(job.results());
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
        let p = Pattern::from_text("Ab1", TextEncoding::Ascii, false);
        assert_eq!(p.bytes, b"Ab1");
        assert_eq!(p.mask, vec![0xFF; 3]);
        let p = Pattern::from_text("Ab1", TextEncoding::Ascii, true);
        assert_eq!(p.bytes, vec![b'A' & 0xDF, b'b' & 0xDF, b'1']);
        assert_eq!(p.mask, vec![0xDF, 0xDF, 0xFF]);
        assert!(p.matches_at(b"aB1"));
        assert!(!p.matches_at(b"aB2"));
        let p = Pattern::from_text("Hi", TextEncoding::Utf16Le, false);
        assert_eq!(p.bytes, vec![b'H', 0, b'i', 0]);
        let p = Pattern::from_text("é", TextEncoding::Utf8, false);
        assert_eq!(p.bytes, "é".as_bytes());
        let p = Pattern::from_text("é", TextEncoding::Latin1, false);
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
        s.start(SearchQuery::Hex("01".into()), 8, 100, 4096);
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
        s.start(SearchQuery::Hex("zz".into()), 8, 100, 4096);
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
        s.start(SearchQuery::Hex("01".into()), 8, 100, 4096);
        let data = vec![1u8, 0, 1, 0, 0, 1, 0, 0];
        let _ = s.tick(&data, &Patches::new(), Duration::from_secs(1));
        assert!(s.key.is_some(), "успешный поиск сохраняет ключ");
        // Плохая маска — ошибка; key должен обнулиться.
        s.start(SearchQuery::Hex("zz".into()), 8, 100, 4096);
        assert!(s.error.is_some());
        assert!(s.key.is_none(), "ключ сброшен при ошибке pattern");
    }
}
