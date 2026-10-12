//! Источник байтов — только для чтения.
//!
//! Виджет никогда не пишет в источник: правки живут в оверлее
//! [`crate::Patches`], потребитель забирает их сам. Источник может быть
//! стриминговым (память процесса, файл на диске) и содержать дырки —
//! [`HexSource::read`] возвращает число **ведущих** прочитанных байт, а
//! [`HexSource::next_readable`] говорит, где дырка кончается.

use std::sync::Arc;
use std::time::Instant;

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
    /// Возвращает число **ведущих** прочитанных байт. Короткое чтение
    /// (`0 < n < out.len()`) допустимо — например, на границе страницы:
    /// виджет повторит чтение со смещения `offset + n`. Чтение `0` байт
    /// означает дырку (unmapped) в `offset`: виджет спросит
    /// [`HexSource::next_readable`] и продолжит с ответа, а непрочитанные
    /// байты покажет как `??`. Чтение за пределами `len()` возвращает 0.
    fn read(&self, offset: u64, out: &mut [u8]) -> usize;

    /// Первое смещение `>= offset`, которое **может** читаться; `None` —
    /// до конца источника читаемого нет.
    ///
    /// Контракт для режима `collapse_holes`: ответ согласован с
    /// [`HexSource::read`] и [`HexSource::readable_end`] и **не меняется**,
    /// пока не вырос [`HexSource::holes_version`]. Ответ `<= offset` при
    /// нечитаемом байте виджет считает «не знаю» и идёт страницами (4 КиБ);
    /// после ~1000 таких ответов сжатие отключается (`collapse_incomplete`).
    ///
    /// Вызывается, только когда `read(offset, …)` вернул 0. Виджет всегда
    /// продвигается хотя бы на байт, поэтому ответ `offset` (умолчание)
    /// означает «не знаю» — дырка обходится по байту за вызов `read`, что
    /// дорого на больших дырках живой памяти. Источник с картой регионов
    /// (`VirtualQueryEx`, `/proc/pid/maps`) должен вернуть начало следующего
    /// региона — тогда дырка любой длины стоит один вызов.
    fn next_readable(&self, offset: u64) -> Option<u64> {
        (offset < self.len()).then_some(offset)
    }

    /// Конец читаемого отрезка: если `read(offset, …)` читает, — первое
    /// смещение `> offset`, с которого источник уже не читается (начало
    /// дырки или `len()`); `None` — неизвестно (умолчание: отрезок тянется
    /// до конца источника).
    ///
    /// Нужен только режиму [`crate::HexConfig::collapse_holes`]: вместе с
    /// [`HexSource::next_readable`] он даёт карту читаемых отрезков за один
    /// вызов на отрезок. Источник с картой регионов (`VirtualQueryEx`,
    /// `/proc/pid/maps`) возвращает конец региона, а подряд идущие читаемые
    /// регионы может склеивать.
    ///
    /// Контракт: ответ **строго больше** `offset` (иначе виджет считает
    /// отрезок до границы страницы и засчитывает источнику ошибку) и не
    /// меняется, пока не вырос [`HexSource::holes_version`]. Каждый вызов —
    /// возможный системный вызов: виджет обходит источник порциями по
    /// бюджету кадра и кэширует отрезки под `(len, base, holes_version)`.
    fn readable_end(&self, _offset: u64) -> Option<u64> {
        None
    }

    /// Версия содержимого: растёт при изменении данных (живая память).
    /// Виджет сбрасывает кэши окна/детекта/overview и перечитывает.
    fn version(&self) -> u64 {
        0
    }

    /// Версия **набора регионов** (границ дырок): растёт, когда появился,
    /// исчез или сдвинулся читаемый регион. Не путать с [`HexSource::version`]
    /// (байты внутри регионов): рост `version()` без роста `holes_version()`
    /// карту сжатых строк не пересобирает и источник не обходит заново.
    /// Умолчание 0 — «дырки не меняются, пока не изменилась `len()`/`base()`».
    fn holes_version(&self) -> u64 {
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

/// Проброс всех методов через указатель — иначе переопределённые
/// `next_readable`/`version` терялись бы за `&T`/`Box<T>`/`Arc<T>`.
macro_rules! forward_source {
    ($($t:ty),*) => {$(
        impl<T: HexSource + ?Sized> HexSource for $t {
            fn len(&self) -> u64 {
                (**self).len()
            }
            fn base(&self) -> u64 {
                (**self).base()
            }
            fn read(&self, offset: u64, out: &mut [u8]) -> usize {
                (**self).read(offset, out)
            }
            fn next_readable(&self, offset: u64) -> Option<u64> {
                (**self).next_readable(offset)
            }
            fn readable_end(&self, offset: u64) -> Option<u64> {
                (**self).readable_end(offset)
            }
            fn version(&self) -> u64 {
                (**self).version()
            }
            fn holes_version(&self) -> u64 {
                (**self).holes_version()
            }
        }
    )*};
}

forward_source!(&T, Box<T>, Arc<T>);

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

/// Итог [`read_holes`].
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct HoleRead {
    /// Прочитано байт (не дырки и не за концом).
    pub got: usize,
    /// Пройдено байт с начала буфера: `out.len()`, если чтение не прервано
    /// дедлайном. Байты за `covered` не тронуты чтением (обнулены).
    pub covered: usize,
}

/// Прочитать `out.len()` байт с обходом дырок. Непрочитанные байты (дырки,
/// хвост за концом) — нули; `valid[i]` (если передан) — байт `i` прочитан.
///
/// Короткое чтение повторяется с места остановки; нулевое — дырка,
/// пропускаемая до [`HexSource::next_readable`] (не меньше байта за шаг).
/// `deadline` прерывает обход после того, как пройдено не меньше
/// `min_cover` байт: большие дырки источника без `next_readable` стоят
/// по вызову `read` на байт, и без дедлайна один чанк поиска мог бы
/// занять секунды.
pub(crate) fn read_holes(
    source: &dyn HexSource,
    offset: u64,
    out: &mut [u8],
    mut valid: Option<&mut [bool]>,
    deadline: Option<(Instant, usize)>,
) -> HoleRead {
    if let Some(v) = valid.as_deref_mut() {
        debug_assert_eq!(v.len(), out.len());
        v.fill(false);
    }
    let len = source.len();
    let total = out.len();
    let mut got = 0usize;
    let mut cur = 0usize;
    while cur < total {
        let off = offset.saturating_add(cur as u64);
        if off >= len {
            out[cur..].fill(0);
            break;
        }
        // Минимум — в `u64`: на 32-битном таргете `len - off` не влезает в
        // `usize`, а каст до `min` беззвучно усекал бы длину.
        let want = ((total - cur) as u64).min(len - off) as usize;
        let n = source.read(off, &mut out[cur..cur + want]).min(want);
        if n > 0 {
            if let Some(v) = valid.as_deref_mut() {
                v[cur..cur + n].fill(true);
            }
            got += n;
            cur += n;
        } else {
            // Дырка в `off`: пропускаем до следующего читаемого (минимум байт).
            let skip_to = match source.next_readable(off) {
                Some(next) => {
                    let next = next.max(off.saturating_add(1));
                    usize::try_from(next - offset).map_or(total, |x| x.min(total))
                }
                None => total,
            };
            out[cur..skip_to].fill(0);
            cur = skip_to;
        }
        if let Some((d, min_cover)) = deadline
            && cur >= min_cover
            && cur < total
            && Instant::now() >= d
        {
            out[cur..].fill(0);
            return HoleRead { got, covered: cur };
        }
    }
    HoleRead {
        got,
        covered: total,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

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

    /// Источник на весь `u64` с огромной дыркой и счётчиком вызовов `read`.
    struct HugeHole {
        hole: std::ops::Range<u64>,
        knows_holes: bool,
        reads: Cell<u64>,
    }

    impl HexSource for HugeHole {
        fn len(&self) -> u64 {
            u64::MAX
        }
        fn read(&self, offset: u64, out: &mut [u8]) -> usize {
            self.reads.set(self.reads.get() + 1);
            if self.hole.contains(&offset) {
                return 0;
            }
            let end = offset.saturating_add(out.len() as u64);
            let end = if offset < self.hole.start {
                end.min(self.hole.start)
            } else {
                end
            };
            let n = (end - offset) as usize;
            for (i, b) in out[..n].iter_mut().enumerate() {
                *b = (offset.wrapping_add(i as u64)) as u8;
            }
            n
        }
        fn next_readable(&self, offset: u64) -> Option<u64> {
            if self.knows_holes && self.hole.contains(&offset) {
                Some(self.hole.end)
            } else {
                Some(offset)
            }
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
        let r = read_holes(&src, 2, &mut out, Some(&mut valid), None);
        assert_eq!(r.got, 8);
        assert_eq!(r.covered, 12);
        assert_eq!(&out[..2], &[2, 3]);
        assert_eq!(&valid[..2], &[true, true]);
        assert_eq!(&valid[2..6], &[false; 4]);
        assert_eq!(&out[2..6], &[0; 4]);
        assert_eq!(&out[6..], &[8, 9, 10, 11, 12, 13]);
        assert!(valid[6..].iter().all(|&v| v));
        // Одиночный `read` останавливается на дырке — контраст.
        let mut naive = [0xEEu8; 12];
        assert_eq!(src.read(2, &mut naive), 2);
    }

    #[test]
    fn read_past_end_is_invalid_and_zeroed() {
        let v: Vec<u8> = vec![1, 2, 3];
        let mut out = [0xEEu8; 5];
        let mut valid = [true; 5];
        let r = read_holes(&v, 1, &mut out, Some(&mut valid), None);
        assert_eq!(r.got, 2);
        assert_eq!(valid, [true, true, false, false, false]);
        assert_eq!(out, [2, 3, 0, 0, 0]);
        // Смещение у самого `u64::MAX` — без переполнения.
        let r = read_holes(&v, u64::MAX, &mut out, None, None);
        assert_eq!(r.got, 0);
    }

    #[test]
    fn hole_extent_api_makes_huge_hole_cost_one_read() {
        // Дырка 1 ГиБ посреди 2 ГиБ буфера: источник знает её границы.
        let src = HugeHole {
            hole: 16..(1 << 30),
            knows_holes: true,
            reads: Cell::new(0),
        };
        let mut out = vec![0xEEu8; 32];
        let r = read_holes(&src, (1 << 30) - 16, &mut out, None, None);
        assert_eq!(r.got, 16);
        assert!(src.reads.get() <= 2, "дырка обойдена за один вызов");
        // Большой буфер через всю дырку: вызовов — единицы, не миллиард.
        src.reads.set(0);
        let mut big = vec![0u8; 1 << 20];
        let r = read_holes(&src, 0, &mut big, None, None);
        assert_eq!(r.got, 16);
        assert!(src.reads.get() <= 3, "{} вызовов", src.reads.get());
    }

    #[test]
    fn default_hole_walk_is_bounded_by_deadline() {
        // Источник без карты дырок: байт за вызов. Дедлайн в прошлом —
        // обход останавливается сразу после `min_cover`.
        let src = HugeHole {
            hole: 0..(1 << 40),
            knows_holes: false,
            reads: Cell::new(0),
        };
        let mut out = vec![0u8; 1 << 20];
        let r = read_holes(&src, 0, &mut out, None, Some((Instant::now(), 8)));
        assert_eq!(r.got, 0);
        assert_eq!(r.covered, 8, "пройдено ровно `min_cover`");
        assert_eq!(src.reads.get(), 8, "по вызову на байт дырки, не 2²⁰");
    }

    #[test]
    fn forwarding_impls_keep_hole_extent_and_version() {
        let src = HugeHole {
            hole: 0..100,
            knows_holes: true,
            reads: Cell::new(0),
        };
        let boxed: Box<dyn HexSource> = Box::new(src);
        assert_eq!(boxed.next_readable(5), Some(100));
        let r: &dyn HexSource = &boxed;
        assert_eq!(r.next_readable(5), Some(100));
        let arc: Arc<BytesSource> = Arc::new(BytesSource::new(vec![1u8], 0));
        assert_eq!(arc.next_readable(0), Some(0));
        assert_eq!(arc.next_readable(1), None, "за концом — читаемого нет");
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
