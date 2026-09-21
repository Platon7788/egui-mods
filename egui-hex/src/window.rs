//! Окно данных кадра: видимые строки (+ margin для детекта), прочитанные
//! одним проходом с учётом дырок и с наложенными патчами.
//!
//! Перечитывается только при смене ключа `(start, len, длина и версия
//! источника, версия патчей)` — в простом кадре ни одного `read`. Подмена
//! источника с той же длиной и версией окно не заметит — потребитель растит
//! `version`.

use crate::patches::Patches;
use crate::source::{HexSource, read_with_holes};

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
struct WindowKey {
    start: u64,
    len: usize,
    source_len: u64,
    source_version: u64,
    patch_version: u64,
}

/// Окно байтов `[start, start + bytes.len())`.
#[derive(Clone, Debug, Default)]
pub(crate) struct FrameWindow {
    pub start: u64,
    pub bytes: Vec<u8>,
    /// Байт прочитан (не дырка и не за концом).
    pub valid: Vec<bool>,
    key: Option<WindowKey>,
    /// Счётчик перечитываний — для тестов.
    pub reads: u64,
}

impl FrameWindow {
    /// Обновить окно. Возвращает `true`, если перечитано.
    pub fn ensure(
        &mut self,
        source: &dyn HexSource,
        patches: &Patches,
        start: u64,
        len: usize,
    ) -> bool {
        let key = WindowKey {
            start,
            len,
            source_len: source.len(),
            source_version: source.version(),
            patch_version: patches.version(),
        };
        if self.key == Some(key) {
            return false;
        }
        self.key = Some(key);
        self.start = start;
        self.bytes.resize(len, 0);
        self.valid.resize(len, false);
        if len > 0 {
            read_with_holes(source, start, &mut self.bytes, &mut self.valid);
            patches.apply_to(&mut self.bytes, start);
            // Патченный байт видим даже в дырке: пользователь его ввёл.
            if !patches.is_empty() {
                let end = start.saturating_add(len as u64);
                for (off, _, _) in patches.iter() {
                    if off >= start && off < end {
                        self.valid[(off - start) as usize] = true;
                    }
                }
            }
        }
        self.reads += 1;
        true
    }

    /// Сбросить ключ — следующий `ensure` перечитает.
    pub fn invalidate(&mut self) {
        self.key = None;
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    #[inline]
    #[cfg(test)]
    pub fn end(&self) -> u64 {
        self.start + self.bytes.len() as u64
    }

    /// Индекс смещения в окне.
    #[inline]
    pub fn index(&self, off: u64) -> Option<usize> {
        if off < self.start {
            return None;
        }
        let i = off - self.start;
        (i < self.bytes.len() as u64).then_some(i as usize)
    }

    /// Байт по смещению: `None` — вне окна или дырка.
    #[inline]
    pub fn byte(&self, off: u64) -> Option<u8> {
        let i = self.index(off)?;
        self.valid[i].then_some(self.bytes[i])
    }

    /// Срез `n` байт с `off`, если весь внутри окна (дырки не проверяются).
    #[inline]
    pub fn slice(&self, off: u64, n: usize) -> Option<&[u8]> {
        let i = self.index(off)?;
        (i + n <= self.bytes.len()).then(|| &self.bytes[i..i + n])
    }

    /// Все `n` байт с `off` прочитаны.
    #[inline]
    pub fn all_valid(&self, off: u64, n: usize) -> bool {
        match self.index(off) {
            Some(i) if i + n <= self.valid.len() => self.valid[i..i + n].iter().all(|&v| v),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Holey(Vec<u8>);
    impl HexSource for Holey {
        fn len(&self) -> u64 {
            self.0.len() as u64
        }
        fn read(&self, offset: u64, out: &mut [u8]) -> usize {
            // Дырка на [8, 12).
            if (8..12).contains(&offset) {
                return 0;
            }
            let end = (offset + out.len() as u64).min(self.0.len() as u64);
            let end = if offset < 8 { end.min(8) } else { end };
            let n = end.saturating_sub(offset) as usize;
            out[..n].copy_from_slice(&self.0[offset as usize..offset as usize + n]);
            n
        }
        fn version(&self) -> u64 {
            7
        }
    }

    #[test]
    fn window_reads_once_and_overlays_patches() {
        let src = Holey((0..32).collect());
        let mut p = Patches::new();
        let _ = p.set(2, 2, 0xAA);
        let _ = p.set(9, 0, 0xBB); // патч в дырке — видим
        let mut w = FrameWindow::default();
        assert!(w.ensure(&src, &p, 0, 16));
        assert!(!w.ensure(&src, &p, 0, 16), "тот же ключ — без чтения");
        assert_eq!(w.reads, 1);
        assert_eq!(w.byte(2), Some(0xAA));
        assert_eq!(w.byte(8), None, "дырка");
        assert_eq!(w.byte(9), Some(0xBB), "патч в дырке");
        assert_eq!(w.byte(12), Some(12));
        assert_eq!(w.byte(16), None, "вне окна");
        assert!(!w.all_valid(6, 4));
        assert!(w.all_valid(12, 4));
        assert_eq!(w.slice(12, 4), Some(&[12u8, 13, 14, 15][..]));
        assert_eq!(w.slice(14, 4), None);
        // Смена патчей — перечитка.
        let _ = p.set(3, 3, 0xCC);
        assert!(w.ensure(&src, &p, 0, 16));
        assert_eq!(w.byte(3), Some(0xCC));
        // Сдвиг окна и хвост за концом.
        assert!(w.ensure(&src, &p, 28, 8));
        assert_eq!(w.byte(31), Some(31));
        assert_eq!(w.byte(32), None);
        assert_eq!(w.end(), 36);
        w.invalidate();
        assert!(w.ensure(&src, &p, 28, 8));
    }
}
