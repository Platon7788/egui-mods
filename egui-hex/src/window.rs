//! Окно данных кадра: видимые строки (+ margin для детекта), прочитанные
//! одним проходом с учётом дырок.
//!
//! Два слоя: **сырые** байты источника (без патчей) и **вид** — сырые с
//! наложенными патчами (его читают детект, стили и отрисовка). Сырой слой
//! перечитывается только при смене `(start, len, длина и версия
//! источника)`; смена патчей пересобирает вид из сырого без единого
//! `read`. Сырой слой не зависит от патчей и потому никогда не устаревает
//! относительно них — на нём держится [`crate::HexState::byte_at`]: undo,
//! откат и повторная правка в одном кадре видят истинный оригинал, а не
//! патч прошлого кадра. Подмена источника с той же длиной и версией окно
//! не заметит — потребитель растит `version`.

use crate::patches::Patches;
use crate::source::{HexSource, read_holes};

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
struct RawKey {
    start: u64,
    len: usize,
    source_len: u64,
    source_version: u64,
}

/// Окно байтов `[start, start + bytes.len())`.
#[derive(Clone, Debug, Default)]
pub(crate) struct FrameWindow {
    pub start: u64,
    /// Вид: байты с наложенными патчами.
    pub bytes: Vec<u8>,
    /// Байт вида прочитан (не дырка и не за концом) или патчен.
    pub valid: Vec<bool>,
    /// Сырые байты источника и их валидность.
    raw: Vec<u8>,
    raw_valid: Vec<bool>,
    raw_key: Option<RawKey>,
    /// Версия патчей, наложенных на вид.
    view_patches: Option<u64>,
    /// Чтений источника за всё время — для тестов «стабильный кадр».
    pub reads: u64,
    /// Растёт при каждой пересборке вида — ключ кэшей детекта/вхождений.
    pub generation: u64,
}

impl FrameWindow {
    /// Обновить окно. Возвращает `true`, если вид пересобран.
    pub fn ensure(
        &mut self,
        source: &dyn HexSource,
        patches: &Patches,
        start: u64,
        len: usize,
    ) -> bool {
        let key = RawKey {
            start,
            len,
            source_len: source.len(),
            source_version: source.version(),
        };
        let reread = self.raw_key != Some(key);
        if reread {
            self.raw_key = Some(key);
            self.start = start;
            self.raw.resize(len, 0);
            self.raw_valid.resize(len, false);
            if len > 0 {
                read_holes(
                    source,
                    start,
                    &mut self.raw,
                    Some(&mut self.raw_valid),
                    None,
                );
            }
            self.reads += 1;
        }
        if !reread && self.view_patches == Some(patches.version()) {
            return false;
        }
        self.view_patches = Some(patches.version());
        self.bytes.clear();
        self.bytes.extend_from_slice(&self.raw);
        self.valid.clear();
        self.valid.extend_from_slice(&self.raw_valid);
        if len > 0 && !patches.is_empty() {
            let end = start.saturating_add(len as u64);
            // Только патчи окна — не весь оверлей.
            for (off, _, new) in patches.segments(start..end) {
                let i = (off - start) as usize;
                self.bytes[i..i + new.len()].copy_from_slice(new);
                // Патченный байт видим даже в дырке: пользователь его ввёл.
                self.valid[i..i + new.len()].fill(true);
            }
        }
        self.generation = self.generation.wrapping_add(1);
        true
    }

    /// Сбросить ключи — следующий `ensure` перечитает.
    pub fn invalidate(&mut self) {
        self.raw_key = None;
        self.view_patches = None;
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

    /// Байт вида по смещению: `None` — вне окна или дырка.
    #[inline]
    #[cfg(test)]
    pub fn byte(&self, off: u64) -> Option<u8> {
        let i = self.index(off)?;
        self.valid[i].then_some(self.bytes[i])
    }

    /// Срез `n` байт вида с `off`, если весь внутри окна (дырки не
    /// проверяются).
    #[inline]
    pub fn slice(&self, off: u64, n: usize) -> Option<&[u8]> {
        let i = self.index(off)?;
        (i + n <= self.bytes.len()).then(|| &self.bytes[i..i + n])
    }

    /// Все `n` байт вида с `off` прочитаны.
    #[inline]
    pub fn all_valid(&self, off: u64, n: usize) -> bool {
        match self.index(off) {
            Some(i) if i + n <= self.valid.len() => self.valid[i..i + n].iter().all(|&v| v),
            _ => false,
        }
    }

    /// Сырой слой соответствует текущему содержимому источника.
    #[inline]
    fn raw_fresh(&self, source: &dyn HexSource) -> bool {
        self.raw_key
            .is_some_and(|k| k.source_len == source.len() && k.source_version == source.version())
    }

    /// Сырой байт источника (без патчей), если окно его покрывает и
    /// актуально: `Some(None)` — дырка.
    #[inline]
    pub fn raw_byte(&self, source: &dyn HexSource, off: u64) -> Option<Option<u8>> {
        if !self.raw_fresh(source) {
            return None;
        }
        let i = off.checked_sub(self.start)?;
        let i = usize::try_from(i).ok().filter(|&i| i < self.raw.len())?;
        Some(self.raw_valid[i].then_some(self.raw[i]))
    }

    /// Скопировать сырой блок, если окно покрывает его целиком и актуально.
    pub fn raw_block(
        &self,
        source: &dyn HexSource,
        off: u64,
        out: &mut [u8],
        valid: &mut [bool],
    ) -> bool {
        if !self.raw_fresh(source) || off < self.start {
            return false;
        }
        let Ok(i) = usize::try_from(off - self.start) else {
            return false;
        };
        let Some(j) = i.checked_add(out.len()).filter(|&j| j <= self.raw.len()) else {
            return false;
        };
        out.copy_from_slice(&self.raw[i..j]);
        valid.copy_from_slice(&self.raw_valid[i..j]);
        true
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
        // Смена патчей — пересборка вида без чтения источника.
        let _ = p.set(3, 3, 0xCC);
        assert!(w.ensure(&src, &p, 0, 16));
        assert_eq!(w.reads, 1, "патчи не перечитывают источник");
        assert_eq!(w.byte(3), Some(0xCC));
        // Сдвиг окна и хвост за концом.
        assert!(w.ensure(&src, &p, 28, 8));
        assert_eq!(w.byte(31), Some(31));
        assert_eq!(w.byte(32), None);
        assert_eq!(w.end(), 36);
        w.invalidate();
        assert!(w.ensure(&src, &p, 28, 8));
    }

    #[test]
    fn raw_layer_ignores_patches_and_tracks_source_version() {
        let src = Holey((0..32).collect());
        let mut p = Patches::new();
        let _ = p.set(2, 2, 0xAA);
        let mut w = FrameWindow::default();
        w.ensure(&src, &p, 0, 16);
        assert_eq!(w.raw_byte(&src, 2), Some(Some(2)), "сырой — без патча");
        assert_eq!(w.raw_byte(&src, 8), Some(None), "дырка");
        assert_eq!(w.raw_byte(&src, 16), None, "вне окна");
        let mut out = [0u8; 4];
        let mut valid = [false; 4];
        assert!(w.raw_block(&src, 6, &mut out, &mut valid));
        assert_eq!(out, [6, 7, 0, 0]);
        assert_eq!(valid, [true, true, false, false]);
        assert!(!w.raw_block(&src, 14, &mut out, &mut valid), "не целиком");
        // Другая версия источника — сырой слой не используется.
        let other = crate::BytesSource::new((0..32).collect::<Vec<u8>>(), 0);
        assert_eq!(w.raw_byte(&other, 2), None);
    }
}
