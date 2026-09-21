//! Источник байтов — только для чтения.
//!
//! Виджет никогда не пишет в источник: правки живут в оверлее
//! [`crate::Patches`], потребитель забирает их сам. Источник может быть
//! стриминговым (память процесса, файл на диске) и содержать дырки —
//! [`HexSource::read`] возвращает число **ведущих** прочитанных байт.

use std::sync::Arc;

/// Источник данных hex-виджета.
pub trait HexSource {
    /// Длина в байтах. `u64` — виртуальные/стриминговые источники могут
    /// быть больше адресного пространства процесса.
    fn len(&self) -> u64;

    /// Пусто?
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Адрес байта со смещением 0 (VA/RVA образа, 0 для файла). Все
    /// адреса публичного API виджета — `base() + offset`.
    fn base(&self) -> u64 {
        0
    }

    /// Прочитать `out.len()` байт со смещения `offset`.
    ///
    /// Возвращает число **ведущих** прочитанных байт. Меньше запрошенного
    /// означает: дальше — дырка (unmapped) или конец источника. Виджет
    /// продолжит чтение со смещения `offset + n + 1`, а непрочитанные байты
    /// покажет как `??`. Чтение за пределами `len()` возвращает 0.
    fn read(&self, offset: u64, out: &mut [u8]) -> usize;

    /// Версия содержимого: растёт при изменении данных (живая память).
    /// Виджет сбрасывает кэши окна/детекта/overview и перечитывает.
    fn version(&self) -> u64 {
        0
    }
}

/// Общий код чтения из непрерывного среза с базовым смещением 0.
#[inline]
fn read_slice(bytes: &[u8], offset: u64, out: &mut [u8]) -> usize {
    let Ok(off) = usize::try_from(offset) else {
        return 0;
    };
    if off >= bytes.len() {
        return 0;
    }
    let n = out.len().min(bytes.len() - off);
    out[..n].copy_from_slice(&bytes[off..off + n]);
    n
}

impl HexSource for [u8] {
    fn len(&self) -> u64 {
        <[u8]>::len(self) as u64
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> usize {
        read_slice(self, offset, out)
    }
}

impl HexSource for Vec<u8> {
    fn len(&self) -> u64 {
        Vec::len(self) as u64
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> usize {
        read_slice(self, offset, out)
    }
}

impl<T: HexSource + ?Sized> HexSource for &T {
    fn len(&self) -> u64 {
        (**self).len()
    }
    fn base(&self) -> u64 {
        (**self).base()
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> usize {
        (**self).read(offset, out)
    }
    fn version(&self) -> u64 {
        (**self).version()
    }
}

impl<T: HexSource + ?Sized> HexSource for Box<T> {
    fn len(&self) -> u64 {
        (**self).len()
    }
    fn base(&self) -> u64 {
        (**self).base()
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> usize {
        (**self).read(offset, out)
    }
    fn version(&self) -> u64 {
        (**self).version()
    }
}

impl<T: HexSource + ?Sized> HexSource for Arc<T> {
    fn len(&self) -> u64 {
        (**self).len()
    }
    fn base(&self) -> u64 {
        (**self).base()
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> usize {
        (**self).read(offset, out)
    }
    fn version(&self) -> u64 {
        (**self).version()
    }
}

/// Байты в памяти с базовым адресом и версией — самый частый источник
/// (образ файла, снимок памяти).
#[derive(Clone, Debug, Default)]
pub struct BytesSource {
    pub bytes: Arc<[u8]>,
    /// Адрес байта 0.
    pub base: u64,
    /// Версия содержимого: потребитель растит при подмене `bytes`.
    pub version: u64,
}

impl BytesSource {
    #[must_use]
    pub fn new(bytes: impl Into<Arc<[u8]>>, base: u64) -> Self {
        Self {
            bytes: bytes.into(),
            base,
            version: 0,
        }
    }

    /// Подменить содержимое (версия растёт).
    pub fn replace(&mut self, bytes: impl Into<Arc<[u8]>>) {
        self.bytes = bytes.into();
        self.version = self.version.wrapping_add(1);
    }
}

impl HexSource for BytesSource {
    fn len(&self) -> u64 {
        <[u8]>::len(&self.bytes) as u64
    }
    fn base(&self) -> u64 {
        self.base
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> usize {
        read_slice(&self.bytes, offset, out)
    }
    fn version(&self) -> u64 {
        self.version
    }
}

/// Прочитать `out.len()` байт с учётом дырок: `valid[i]` — байт `i`
/// прочитан. Непрочитанные байты обнуляются. Возвращает число прочитанных.
///
/// Дырки обходятся сдвигом на `n + 1` после короткого чтения — O(длина
/// дырки) вызовов только там, где дырки есть.
pub(crate) fn read_with_holes(
    source: &dyn HexSource,
    offset: u64,
    out: &mut [u8],
    valid: &mut [bool],
) -> usize {
    debug_assert_eq!(out.len(), valid.len());
    let len = source.len();
    let mut got = 0usize;
    let mut cur = 0usize;
    valid.fill(false);
    while cur < out.len() {
        let off = offset.saturating_add(cur as u64);
        if off >= len {
            break;
        }
        let want = out.len() - cur;
        let n = source.read(off, &mut out[cur..cur + want]);
        let n = n.min(want);
        if n > 0 {
            valid[cur..cur + n].fill(true);
            got += n;
            cur += n;
        }
        if n < want {
            // Дырка (или конец): один байт пропускаем и пробуем дальше.
            if n == 0 {
                out[cur] = 0;
            }
            cur += usize::from(n == 0);
        }
    }
    for (b, v) in out.iter_mut().zip(valid.iter()) {
        if !*v {
            *b = 0;
        }
    }
    got
}

/// Прочитать `out.len()` байт, пропуская дырки (непрочитанные байты —
/// нули). Возвращает число прочитанных. В отличие от одиночного
/// [`HexSource::read`], не теряет данные за первой дыркой.
pub(crate) fn read_filling_holes(source: &dyn HexSource, offset: u64, out: &mut [u8]) -> usize {
    let len = source.len();
    let mut got = 0usize;
    let mut cur = 0usize;
    out.fill(0);
    while cur < out.len() {
        let off = offset.saturating_add(cur as u64);
        if off >= len {
            break;
        }
        let want = out.len() - cur;
        let n = source.read(off, &mut out[cur..cur + want]).min(want);
        if n > 0 {
            got += n;
            cur += n;
        } else {
            // Дырка: байт остаётся нулём, идём дальше.
            out[cur] = 0;
            cur += 1;
        }
    }
    got
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Источник с дыркой `[hole_start, hole_end)`.
    struct Holey {
        data: Vec<u8>,
        hole: std::ops::Range<u64>,
    }

    impl HexSource for Holey {
        fn len(&self) -> u64 {
            self.data.len() as u64
        }
        fn read(&self, offset: u64, out: &mut [u8]) -> usize {
            if self.hole.contains(&offset) {
                return 0;
            }
            let end = (offset + out.len() as u64).min(self.data.len() as u64);
            let end = if offset < self.hole.start {
                end.min(self.hole.start)
            } else {
                end
            };
            let n = end.saturating_sub(offset) as usize;
            out[..n].copy_from_slice(&self.data[offset as usize..offset as usize + n]);
            n
        }
    }

    #[test]
    fn slice_read_clamps() {
        let v: Vec<u8> = (0..10).collect();
        let mut out = [0u8; 4];
        assert_eq!(HexSource::read(&v, 8, &mut out), 2);
        assert_eq!(&out[..2], &[8, 9]);
        assert_eq!(HexSource::read(&v, 10, &mut out), 0);
        assert_eq!(HexSource::read(&v, u64::MAX, &mut out), 0);
        assert_eq!(HexSource::len(&v), 10);
    }

    #[test]
    fn holes_are_skipped_and_marked() {
        let src = Holey {
            data: (0..16).collect(),
            hole: 4..8,
        };
        let mut out = [0xEEu8; 12];
        let mut valid = [true; 12];
        let got = read_with_holes(&src, 2, &mut out, &mut valid);
        assert_eq!(got, 8);
        assert_eq!(&out[..2], &[2, 3]);
        assert_eq!(&valid[..2], &[true, true]);
        assert_eq!(&valid[2..6], &[false; 4]);
        assert_eq!(&out[2..6], &[0; 4]);
        assert_eq!(&out[6..], &[8, 9, 10, 11, 12, 13]);
        assert!(valid[6..].iter().all(|&v| v));
    }

    #[test]
    fn read_past_end_is_invalid() {
        let v: Vec<u8> = vec![1, 2, 3];
        let mut out = [0u8; 5];
        let mut valid = [true; 5];
        assert_eq!(read_with_holes(&v, 1, &mut out, &mut valid), 2);
        assert_eq!(valid, [true, true, false, false, false]);
    }

    #[test]
    fn filling_holes_keeps_bytes_after_hole() {
        let src = Holey {
            data: (0..16).collect(),
            hole: 4..8,
        };
        let mut out = [0xEEu8; 12];
        let got = read_filling_holes(&src, 2, &mut out);
        assert_eq!(got, 8);
        assert_eq!(out, [2, 3, 0, 0, 0, 0, 8, 9, 10, 11, 12, 13]);
        // Одиночный `read` останавливается на дырке — контраст.
        let mut naive = [0xEEu8; 12];
        let n = src.read(2, &mut naive);
        assert_eq!(n, 2);
    }

    #[test]
    fn bytes_source_versioning() {
        let mut s = BytesSource::new(vec![1u8, 2, 3], 0x1000);
        assert_eq!(s.base(), 0x1000);
        assert_eq!(s.version(), 0);
        s.replace(vec![9u8]);
        assert_eq!(s.version(), 1);
        assert_eq!(s.len(), 1);
    }
}
