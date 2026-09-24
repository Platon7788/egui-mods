//! Автодетект на видимом окне: строки ASCII/UTF-16LE, кандидаты-указатели,
//! энтропия строк. Работает только над окном кадра (+ margin) — O(окно).

use std::ops::Range;

use crate::config::{DetectConfig, Endian};
use crate::view::HexView;
use crate::window::FrameWindow;

/// Вид детектированного фрагмента.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum DetKind {
    Ascii,
    Utf16,
    Pointer,
}

/// Фрагмент `[start, end)` (смещения источника).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) struct DetSpan {
    pub start: u64,
    pub end: u64,
    pub kind: DetKind,
    /// Для указателя — значение.
    pub value: u64,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
struct DetectKey {
    window_start: u64,
    window_len: usize,
    generation: u64,
    view_version: u64,
    rows_off: u64,
    rows: usize,
    bpr: usize,
    cfg_hash: u64,
}

/// Результат детекта окна.
#[derive(Clone, Debug, Default)]
pub(crate) struct Detected {
    /// Отсортированы по `start`.
    pub spans: Vec<DetSpan>,
    /// Энтропия по видимым строкам, `0..=255`.
    pub entropy: Vec<u8>,
    key: Option<DetectKey>,
    /// Счётчик пересчётов — для тестов.
    pub runs: u64,
}

/// Байт печатного ASCII (для детекта строк: без табуляции/перевода строки).
#[inline]
fn printable(b: u8) -> bool {
    (0x20..=0x7E).contains(&b)
}

/// Энтропия Шеннона, бит на байт `0..=8`.
#[must_use]
pub fn shannon(bytes: &[u8]) -> f32 {
    if bytes.is_empty() {
        return 0.0;
    }
    let mut hist = [0u32; 256];
    for &b in bytes {
        hist[usize::from(b)] += 1;
    }
    let n = bytes.len() as f32;
    let mut e = 0.0f32;
    for &c in &hist {
        if c > 0 {
            let p = c as f32 / n;
            e -= p * p.log2();
        }
    }
    e
}

fn cfg_hash(cfg: &DetectConfig, endian: Endian) -> u64 {
    (u64::from(cfg.strings))
        | (u64::from(cfg.utf16) << 1)
        | (u64::from(cfg.pointers) << 2)
        | (u64::from(cfg.entropy) << 3)
        | (u64::from(cfg.min_string_len) << 8)
        | (u64::from(cfg.pointer_size) << 16)
        | (u64::from(cfg.pointer_align) << 24)
        | ((endian as u64) << 32)
}

impl Detected {
    /// Пересчитать, если окно/конфиг изменились. `rows_off..` — видимые
    /// строки (для энтропии). Возвращает `true` при пересчёте.
    pub fn ensure(
        &mut self,
        window: &FrameWindow,
        cfg: &DetectConfig,
        endian: Endian,
        view: &dyn HexView,
        source_range: Range<u64>,
        base: u64,
        rows_off: u64,
        rows: usize,
        bpr: usize,
    ) -> bool {
        let key = DetectKey {
            window_start: window.start,
            window_len: window.len(),
            generation: window.generation,
            view_version: view.version(),
            rows_off,
            rows,
            bpr,
            cfg_hash: cfg_hash(cfg, endian),
        };
        if self.key == Some(key) {
            return false;
        }
        self.key = Some(key);
        self.runs += 1;
        self.spans.clear();
        self.entropy.clear();
        if window.len() == 0 {
            return true;
        }
        if cfg.strings {
            detect_ascii(
                window,
                usize::from(cfg.min_string_len).max(1),
                &mut self.spans,
            );
        }
        if cfg.utf16 {
            detect_utf16(
                window,
                usize::from(cfg.min_string_len).max(1),
                &mut self.spans,
            );
        }
        if cfg.pointers {
            detect_pointers(
                window,
                cfg,
                endian,
                view,
                source_range,
                base,
                &mut self.spans,
            );
        }
        self.spans.sort_by_key(|s| (s.start, s.end));
        if cfg.entropy {
            self.entropy.reserve(rows);
            for r in 0..rows {
                let off = rows_off + (r * bpr) as u64;
                let n = bpr.max(64);
                let e = window
                    .index(off)
                    .map(|i| {
                        let end = (i + n).min(window.len());
                        let valid_end = window.valid[i..end]
                            .iter()
                            .position(|&v| !v)
                            .map_or(end, |p| i + p);
                        shannon(&window.bytes[i..valid_end]) / 8.0
                    })
                    .unwrap_or(0.0);
                self.entropy.push((e.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
        }
        true
    }

    /// Указатель, начинающийся ровно в `off`.
    pub fn pointer_at(&self, off: u64) -> Option<&DetSpan> {
        let i = self.spans.partition_point(|s| s.start < off);
        self.spans[i..]
            .iter()
            .take_while(|s| s.start == off)
            .find(|s| s.kind == DetKind::Pointer)
    }

    /// Фрагменты, содержащие смещение (для подсказки).
    pub fn at(&self, off: u64) -> impl Iterator<Item = &DetSpan> + '_ {
        // Строки могут быть длинными — линейный проход по пересекающим
        // (окно небольшое).
        self.spans
            .iter()
            .filter(move |s| s.start <= off && off < s.end)
    }

    pub fn invalidate(&mut self) {
        self.key = None;
    }
}

fn detect_ascii(w: &FrameWindow, min_len: usize, out: &mut Vec<DetSpan>) {
    let n = w.len();
    let mut i = 0usize;
    while i < n {
        if !(w.valid[i] && printable(w.bytes[i])) {
            i += 1;
            continue;
        }
        let s = i;
        while i < n && w.valid[i] && printable(w.bytes[i]) {
            i += 1;
        }
        if i - s >= min_len {
            out.push(DetSpan {
                start: w.start + s as u64,
                end: w.start + i as u64,
                kind: DetKind::Ascii,
                value: 0,
            });
        }
    }
}

fn detect_utf16(w: &FrameWindow, min_len: usize, out: &mut Vec<DetSpan>) {
    let n = w.len();
    let unit_ok = |i: usize| {
        i + 1 < n && w.valid[i] && w.valid[i + 1] && printable(w.bytes[i]) && w.bytes[i + 1] == 0
    };
    let mut i = 0usize;
    while i + 1 < n {
        if !unit_ok(i) {
            i += 1;
            continue;
        }
        let s = i;
        while unit_ok(i) {
            i += 2;
        }
        let count = (i - s) / 2;
        if count >= min_len {
            out.push(DetSpan {
                start: w.start + s as u64,
                end: w.start + i as u64,
                kind: DetKind::Utf16,
                value: 0,
            });
        }
    }
}

fn detect_pointers(
    w: &FrameWindow,
    cfg: &DetectConfig,
    endian: Endian,
    view: &dyn HexView,
    source_range: Range<u64>,
    base: u64,
    out: &mut Vec<DetSpan>,
) {
    let size = usize::from(cfg.pointer_size.clamp(2, 8));
    let align = u64::from(cfg.pointer_align.max(1));
    let n = w.len();
    if n < size {
        return;
    }
    // Первое смещение окна, выровненное по адресу.
    let first_addr = base.wrapping_add(w.start);
    let skip = (align - first_addr % align) % align;
    let mut i = skip as usize;
    while i + size <= n {
        if w.valid[i..i + size].iter().all(|&v| v) {
            let value = crate::values::uint(&w.bytes[i..i + size], endian);
            if value != 0 && view.is_pointer_candidate(value, source_range.clone()) {
                out.push(DetSpan {
                    start: w.start + i as u64,
                    end: w.start + (i + size) as u64,
                    kind: DetKind::Pointer,
                    value,
                });
            }
        }
        i += align as usize;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patches::Patches;
    use crate::view::NoView;

    fn window(bytes: &[u8], start: u64) -> FrameWindow {
        let mut w = FrameWindow::default();
        let mut all = vec![0u8; start as usize];
        all.extend_from_slice(bytes);
        w.ensure(&all, &Patches::new(), start, bytes.len());
        w
    }

    fn run(bytes: &[u8], start: u64, cfg: &DetectConfig) -> Detected {
        let w = window(bytes, start);
        let mut d = Detected::default();
        let len = start + bytes.len() as u64;
        d.ensure(
            &w,
            cfg,
            Endian::Little,
            &NoView,
            0..len,
            0,
            start,
            1,
            bytes.len(),
        );
        d
    }

    #[test]
    fn ascii_strings_min_len() {
        let cfg = DetectConfig {
            utf16: false,
            pointers: false,
            min_string_len: 4,
            ..DetectConfig::default()
        };
        let d = run(b"\0\0abc\0Hello, world!\0\x01xyzw\xff", 100, &cfg);
        let strs: Vec<_> = d
            .spans
            .iter()
            .filter(|s| s.kind == DetKind::Ascii)
            .collect();
        assert_eq!(strs.len(), 2);
        assert_eq!((strs[0].start, strs[0].end), (106, 119));
        assert_eq!((strs[1].start, strs[1].end), (121, 125));
    }

    #[test]
    fn utf16_strings() {
        let cfg = DetectConfig {
            strings: false,
            pointers: false,
            min_string_len: 3,
            ..DetectConfig::default()
        };
        let mut bytes = vec![0u8, 0];
        for c in "Hi!!".encode_utf16() {
            bytes.extend_from_slice(&c.to_le_bytes());
        }
        bytes.extend_from_slice(&[0x41, 0x41, 0x00, 0x00]);
        let d = run(&bytes, 0, &cfg);
        let u: Vec<_> = d
            .spans
            .iter()
            .filter(|s| s.kind == DetKind::Utf16)
            .collect();
        assert_eq!(u.len(), 1);
        assert_eq!((u[0].start, u[0].end), (2, 10));
    }

    #[test]
    fn pointers_by_default_range_and_hook() {
        struct Only(u64);
        impl HexView for Only {
            fn is_pointer_candidate(&self, v: u64, _r: Range<u64>) -> bool {
                v == self.0
            }
        }
        let cfg = DetectConfig {
            strings: false,
            utf16: false,
            pointer_size: 4,
            pointer_align: 4,
            ..DetectConfig::default()
        };
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&0x10u32.to_le_bytes()); // внутри [0, 32)
        bytes.extend_from_slice(&0x1000u32.to_le_bytes()); // вне
        bytes.extend_from_slice(&0u32.to_le_bytes()); // ноль — не указатель
        bytes.extend_from_slice(&0x1Fu32.to_le_bytes());
        bytes.extend_from_slice(&[0u8; 16]);
        let w = window(&bytes, 0);
        let mut d = Detected::default();
        d.ensure(&w, &cfg, Endian::Little, &NoView, 0..32, 0, 0, 1, 32);
        let ptrs: Vec<_> = d
            .spans
            .iter()
            .filter(|s| s.kind == DetKind::Pointer)
            .collect();
        assert_eq!(ptrs.len(), 2);
        assert_eq!(ptrs[0].value, 0x10);
        assert_eq!(ptrs[1].start, 12);
        assert!(d.pointer_at(12).is_some());
        assert!(d.pointer_at(13).is_none());
        // Хук решает сам.
        let mut d2 = Detected::default();
        d2.ensure(&w, &cfg, Endian::Little, &Only(0x1000), 0..32, 0, 0, 1, 32);
        let ptrs: Vec<_> = d2
            .spans
            .iter()
            .filter(|s| s.kind == DetKind::Pointer)
            .collect();
        assert_eq!(ptrs.len(), 1);
        assert_eq!(ptrs[0].value, 0x1000);
        // Big-endian.
        let mut d3 = Detected::default();
        d3.ensure(
            &w,
            &cfg,
            Endian::Big,
            &Only(0x1000_0000),
            0..32,
            0,
            0,
            1,
            32,
        );
        assert_eq!(d3.spans.len(), 1, "0x10 LE == 0x10000000 BE");
    }

    #[test]
    fn detect_cache_follows_view_version() {
        use std::cell::Cell;
        struct V(Cell<u64>, Cell<u64>);
        impl HexView for V {
            fn is_pointer_candidate(&self, v: u64, _r: Range<u64>) -> bool {
                v == self.1.get()
            }
            fn version(&self) -> u64 {
                self.0.get()
            }
        }
        let cfg = DetectConfig {
            strings: false,
            utf16: false,
            pointer_size: 4,
            pointer_align: 4,
            ..DetectConfig::default()
        };
        let mut bytes = vec![0u8; 16];
        bytes[..4].copy_from_slice(&0x77u32.to_le_bytes());
        let w = window(&bytes, 0);
        let v = V(Cell::new(0), Cell::new(0));
        let mut d = Detected::default();
        d.ensure(&w, &cfg, Endian::Little, &v, 0..16, 0, 0, 1, 16);
        assert!(d.spans.is_empty());
        // Хук передумал (новый анализ), версия выросла — пересчёт.
        v.1.set(0x77);
        assert!(!d.ensure(&w, &cfg, Endian::Little, &v, 0..16, 0, 0, 1, 16));
        v.0.set(1);
        assert!(d.ensure(&w, &cfg, Endian::Little, &v, 0..16, 0, 0, 1, 16));
        assert_eq!(d.spans.len(), 1);
    }

    #[test]
    fn pointer_alignment_uses_address_not_offset() {
        let cfg = DetectConfig {
            strings: false,
            utf16: false,
            pointer_size: 4,
            pointer_align: 4,
            ..DetectConfig::default()
        };
        // Окно начинается со смещения 1, base = 3 → адрес 4 выровнен при i = 0.
        let mut bytes = vec![0u8; 12];
        bytes[0..4].copy_from_slice(&8u32.to_le_bytes());
        let w = window(&bytes, 1);
        let mut d = Detected::default();
        d.ensure(&w, &cfg, Endian::Little, &NoView, 0..64, 3, 1, 1, 12);
        assert_eq!(d.spans.len(), 1);
        assert_eq!(d.spans[0].start, 1);
    }

    #[test]
    fn entropy_rows_and_cache_key() {
        let cfg = DetectConfig {
            strings: false,
            utf16: false,
            pointers: false,
            entropy: true,
            ..DetectConfig::default()
        };
        let mut bytes = vec![0u8; 64];
        bytes.extend((0..=255u8).cycle().take(64));
        let w = window(&bytes, 0);
        let mut d = Detected::default();
        assert!(d.ensure(&w, &cfg, Endian::Little, &NoView, 0..128, 0, 0, 2, 64));
        assert_eq!(d.entropy, vec![0, 191]); // log2(64)/8 = 0.75
        assert!(!d.ensure(&w, &cfg, Endian::Little, &NoView, 0..128, 0, 0, 2, 64));
        assert_eq!(d.runs, 1);
        assert!((shannon(&[]) - 0.0).abs() < 1e-6);
        assert!((shannon(&[7; 10]) - 0.0).abs() < 1e-6);
        let all: Vec<u8> = (0..=255).collect();
        assert!((shannon(&all) - 8.0).abs() < 1e-4);
    }

    #[test]
    fn holes_break_strings() {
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
                out[..n].fill(b'A');
                n
            }
        }
        use crate::source::HexSource;
        let mut w = FrameWindow::default();
        w.ensure(&Holey, &Patches::new(), 0, 16);
        let cfg = DetectConfig {
            utf16: false,
            pointers: false,
            min_string_len: 3,
            ..DetectConfig::default()
        };
        let mut d = Detected::default();
        d.ensure(&w, &cfg, Endian::Little, &NoView, 0..16, 0, 0, 1, 16);
        assert_eq!(d.spans.len(), 2);
        assert_eq!((d.spans[0].start, d.spans[0].end), (0, 5));
        assert_eq!((d.spans[1].start, d.spans[1].end), (6, 16));
    }
}
