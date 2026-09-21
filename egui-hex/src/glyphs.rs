//! Таблица галлей по тексту ячейки и форматирование ячеек.
//!
//! Галлея раскладывается один раз с цветом `Color32::PLACEHOLDER`, цвет
//! подставляется в `TextShape::override_text_color` при отрисовке. В режиме
//! `Hex/u8` таблица заполняется 256 (+ текст) записями, и стабильный кадр
//! не раскладывает ни одной галлеи.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use egui::epaint::Galley;
use egui::{Color32, FontId, Painter};

use crate::config::{Endian, Radix, TextEncoding, Unit};

/// Максимальная длина текста ячейки (`Bin/u64`).
pub(crate) const CELL_MAX: usize = 64;

/// Ключ галлеи — текст ячейки без аллокации. Хэшируются только `len` байт.
#[derive(Copy, Clone, Eq)]
pub(crate) struct CellKey {
    len: u8,
    bytes: [u8; CELL_MAX],
}

impl CellKey {
    pub fn new(s: &[u8]) -> Self {
        let n = s.len().min(CELL_MAX);
        let mut bytes = [0u8; CELL_MAX];
        bytes[..n].copy_from_slice(&s[..n]);
        Self {
            len: n as u8,
            bytes,
        }
    }

    #[inline]
    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }
}

impl PartialEq for CellKey {
    fn eq(&self, other: &Self) -> bool {
        self.as_bytes() == other.as_bytes()
    }
}

impl Hash for CellKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_bytes().hash(state);
    }
}

impl std::fmt::Debug for CellKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", String::from_utf8_lossy(self.as_bytes()))
    }
}

struct Slot {
    galley: Arc<Galley>,
    last_used: u32,
}

/// Лимит записей; при превышении убираются не использованные > 60 кадров.
const CAP: usize = 16_384;
const STALE_FRAMES: u32 = 60;

/// Кэш галлей ячеек.
pub(crate) struct GlyphCache {
    map: HashMap<CellKey, Slot, foldhash::fast::FixedState>,
    /// Быстрый путь `Hex/u8`: пары `00..FF` в верхнем/нижнем регистре.
    hex: [Option<Arc<Galley>>; 512],
    fingerprint: u64,
    /// Отпечаток атласа глифов (см. [`atlas_probe`]).
    atlas: u64,
    frame: u32,
    /// Раскладок за всё время — для тестов «стабильный кадр = 0 раскладок».
    pub layouts: u64,
}

impl Default for GlyphCache {
    fn default() -> Self {
        Self {
            map: HashMap::with_hasher(foldhash::fast::FixedState::with_seed(0x48_45_58)),
            hex: std::array::from_fn(|_| None),
            fingerprint: 0,
            atlas: 0,
            frame: 0,
            layouts: 0,
        }
    }
}

impl std::fmt::Debug for GlyphCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GlyphCache")
            .field("entries", &self.map.len())
            .field("layouts", &self.layouts)
            .finish()
    }
}

/// Строка-зонд для контроля атласа: покрывает глифы, которых точно много
/// в кадре.
const PROBE: &str = "0123456789ABCDEFabcdef.?·";

/// Отпечаток положения глифов зонда в атласе. epaint пересоздаёт атлас при
/// заполнении > 80 % или смене DPI — тогда UV всех старых галлей чужие, и
/// кэш нужно сбросить. Сама раскладка зонда идёт через кэш egui (одна и та
/// же `LayoutJob` каждый кадр) — практически бесплатна.
pub(crate) fn atlas_probe(painter: &Painter, font: &FontId) -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let g = painter.layout_no_wrap(PROBE.to_owned(), font.clone(), Color32::PLACEHOLDER);
    let mut h = foldhash::fast::FixedState::with_seed(0x41_54).build_hasher();
    for row in &g.rows {
        for gl in &row.row.glyphs {
            h.write_u16(gl.uv_rect.min[0]);
            h.write_u16(gl.uv_rect.min[1]);
            h.write_u16(gl.uv_rect.max[0]);
            h.write_u16(gl.uv_rect.max[1]);
        }
    }
    h.finish()
}

impl GlyphCache {
    /// Начало кадра: смена отпечатка шрифта или положения глифов в атласе
    /// сбрасывает всё. Возвращает `true`, если кэш сброшен.
    pub fn begin_frame(&mut self, fingerprint: u64, atlas: u64) -> bool {
        self.frame = self.frame.wrapping_add(1);
        if fingerprint != self.fingerprint || atlas != self.atlas {
            self.fingerprint = fingerprint;
            self.atlas = atlas;
            self.map.clear();
            self.hex = std::array::from_fn(|_| None);
            return true;
        }
        false
    }

    /// Конец кадра: вытеснение устаревших при переполнении.
    ///
    /// Сначала пробуем удалить только «старые» записи (`> STALE_FRAMES`).
    /// Если после этого `map` всё ещё выше `CAP` — это быстрый скролл по
    /// огромному источнику: сортируем по `last_used` и урезаем LRU-хвост.
    /// Без этого шага при активном использовании HashMap мог расти
    /// неограниченно (retain по «старше» ничего не удалял, все `last_used`
    /// свежие).
    pub fn end_frame(&mut self) {
        if self.map.len() <= CAP {
            return;
        }
        let frame = self.frame;
        self.map
            .retain(|_, s| frame.wrapping_sub(s.last_used) <= STALE_FRAMES);
        if self.map.len() > CAP {
            // Собираем `(ключ, last_used)`, сортируем по свежести, режем
            // хвост. Аллокация — только на перегрузке (редкая ветка).
            let mut victims: Vec<(CellKey, u32)> =
                self.map.iter().map(|(k, s)| (*k, s.last_used)).collect();
            victims.sort_unstable_by_key(|e| e.1);
            let excess = self.map.len() - CAP;
            for (k, _) in victims.into_iter().take(excess) {
                self.map.remove(&k);
            }
        }
    }

    #[inline]
    fn layout(&mut self, painter: &Painter, font: &FontId, text: &str) -> Arc<Galley> {
        self.layouts += 1;
        painter.layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER)
    }

    /// Галлея пары hex-цифр байта.
    pub fn hex_byte(
        &mut self,
        painter: &Painter,
        font: &FontId,
        b: u8,
        upper: bool,
    ) -> Arc<Galley> {
        let i = usize::from(b) + if upper { 256 } else { 0 };
        if let Some(g) = &self.hex[i] {
            return g.clone();
        }
        let mut buf = [0u8; 2];
        hex_pair(b, upper, &mut buf);
        let s = std::str::from_utf8(&buf).expect("hex ASCII");
        let g = self.layout(painter, font, s);
        self.hex[i] = Some(g.clone());
        g
    }

    /// Галлея произвольного текста ячейки. Тексты длиннее [`CELL_MAX`]
    /// (подписи адреса от `HexView::format_address`) не кэшируются здесь —
    /// ключ бы их обрезал и склеил разные строки; за них отвечает кэш
    /// галлей самого epaint (`layout_no_wrap` по тому же `LayoutJob`).
    pub fn get(&mut self, painter: &Painter, font: &FontId, text: &str) -> Arc<Galley> {
        if text.len() > CELL_MAX {
            return self.layout(painter, font, text);
        }
        let key = CellKey::new(text.as_bytes());
        let frame = self.frame;
        if let Some(slot) = self.map.get_mut(&key) {
            slot.last_used = frame;
            return slot.galley.clone();
        }
        let galley = self.layout(painter, font, text);
        self.map.insert(
            key,
            Slot {
                galley: galley.clone(),
                last_used: frame,
            },
        );
        galley
    }

    #[cfg(test)]
    pub fn entries(&self) -> usize {
        self.map.len()
    }
}

const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";
const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";

/// Две hex-цифры байта.
#[inline]
pub(crate) fn hex_pair(b: u8, upper: bool, out: &mut [u8; 2]) {
    let t = if upper { HEX_UPPER } else { HEX_LOWER };
    out[0] = t[usize::from(b >> 4)];
    out[1] = t[usize::from(b & 0xF)];
}

/// Значение юнита из байтов (LE/BE), `bytes.len() == unit.bytes()`.
#[inline]
pub(crate) fn unit_value(bytes: &[u8], endian: Endian) -> u64 {
    let mut buf = [0u8; 8];
    let n = bytes.len().min(8);
    match endian {
        Endian::Little => {
            buf[..n].copy_from_slice(&bytes[..n]);
            u64::from_le_bytes(buf)
        }
        Endian::Big => {
            buf[8 - n..].copy_from_slice(&bytes[..n]);
            u64::from_be_bytes(buf)
        }
    }
}

/// Текст ячейки данных: `bytes` — байты юнита, результат — ASCII в `out`,
/// длина = `cell_chars(radix, unit)` (дополнение нулями слева).
pub(crate) fn format_unit(
    bytes: &[u8],
    radix: Radix,
    unit: Unit,
    endian: Endian,
    upper: bool,
    out: &mut [u8; CELL_MAX],
) -> usize {
    let width = crate::config::cell_chars(radix, unit);
    match radix {
        Radix::Hex => {
            // Побайтово в порядке отображения — без сборки значения.
            let mut i = 0;
            let n = unit.bytes();
            for k in 0..n {
                let b = match endian {
                    Endian::Little => bytes[n - 1 - k],
                    Endian::Big => bytes[k],
                };
                let mut pair = [0u8; 2];
                hex_pair(b, upper, &mut pair);
                out[i] = pair[0];
                out[i + 1] = pair[1];
                i += 2;
            }
        }
        Radix::Bin => {
            let v = unit_value(bytes, endian);
            for (k, o) in out.iter_mut().enumerate().take(width) {
                let bit = (v >> (width - 1 - k)) & 1;
                *o = b'0' + bit as u8;
            }
        }
        Radix::Dec | Radix::Oct => {
            let mut v = unit_value(bytes, endian);
            let base = if radix == Radix::Dec { 10 } else { 8 };
            for k in (0..width).rev() {
                out[k] = b'0' + (v % base) as u8;
                v /= base;
            }
        }
    }
    width
}

/// Символ текстовой колонки для однобайтовых кодировок. Возвращает
/// `(символ, печатный)`.
#[inline]
pub(crate) fn text_char(b: u8, enc: TextEncoding) -> (char, bool) {
    match enc {
        TextEncoding::Latin1 if (0xA0..=0xFF).contains(&b) => (char::from(b), true),
        _ if (0x20..=0x7E).contains(&b) => (char::from(b), true),
        _ => ('.', false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_units() {
        let mut out = [0u8; CELL_MAX];
        let n = format_unit(
            &[0xAB],
            Radix::Hex,
            Unit::U8,
            Endian::Little,
            true,
            &mut out,
        );
        assert_eq!(&out[..n], b"AB");
        let n = format_unit(
            &[0xAB],
            Radix::Hex,
            Unit::U8,
            Endian::Little,
            false,
            &mut out,
        );
        assert_eq!(&out[..n], b"ab");
        let n = format_unit(
            &[0x34, 0x12],
            Radix::Hex,
            Unit::U16,
            Endian::Little,
            true,
            &mut out,
        );
        assert_eq!(&out[..n], b"1234");
        let n = format_unit(
            &[0x34, 0x12],
            Radix::Hex,
            Unit::U16,
            Endian::Big,
            true,
            &mut out,
        );
        assert_eq!(&out[..n], b"3412");
        let n = format_unit(&[255], Radix::Dec, Unit::U8, Endian::Little, true, &mut out);
        assert_eq!(&out[..n], b"255");
        let n = format_unit(&[7], Radix::Dec, Unit::U8, Endian::Little, true, &mut out);
        assert_eq!(&out[..n], b"007");
        let n = format_unit(&[8], Radix::Oct, Unit::U8, Endian::Little, true, &mut out);
        assert_eq!(&out[..n], b"010");
        let n = format_unit(&[5], Radix::Bin, Unit::U8, Endian::Little, true, &mut out);
        assert_eq!(&out[..n], b"00000101");
        let n = format_unit(
            &[0xFF; 8],
            Radix::Dec,
            Unit::U64,
            Endian::Little,
            true,
            &mut out,
        );
        assert_eq!(&out[..n], b"18446744073709551615");
        let n = format_unit(
            &[0xFF; 8],
            Radix::Oct,
            Unit::U64,
            Endian::Little,
            true,
            &mut out,
        );
        assert_eq!(n, 22);
        assert_eq!(&out[..n], b"1777777777777777777777");
        let n = format_unit(
            &[1, 0, 0, 0, 0, 0, 0, 0x80],
            Radix::Bin,
            Unit::U64,
            Endian::Little,
            true,
            &mut out,
        );
        assert_eq!(n, 64);
        assert_eq!(out[0], b'1');
        assert_eq!(out[63], b'1');
        assert_eq!(&out[1..63], &[b'0'; 62][..]);
    }

    #[test]
    fn text_chars() {
        assert_eq!(text_char(b'A', TextEncoding::Ascii), ('A', true));
        assert_eq!(text_char(0x00, TextEncoding::Ascii), ('.', false));
        assert_eq!(text_char(0xE9, TextEncoding::Ascii), ('.', false));
        assert_eq!(text_char(0xE9, TextEncoding::Latin1), ('é', true));
        assert_eq!(text_char(0x7F, TextEncoding::Latin1), ('.', false));
    }

    #[test]
    fn long_text_bypasses_cache() {
        let ctx = egui::Context::default();
        let out = ctx.run_ui(Default::default(), |ui| {
            let painter = ui.painter();
            let font = FontId::monospace(13.0);
            let mut c = GlyphCache::default();
            c.begin_frame(1, 0);
            let a = "m".repeat(CELL_MAX + 1);
            let b = format!("{a}X");
            let ga = c.get(painter, &font, &a);
            let gb = c.get(painter, &font, &b);
            assert_ne!(ga.text(), gb.text(), "длинные строки не склеиваются");
            assert_eq!(c.entries(), 0, "длинные строки не занимают кэш");
        });
        out.drop_without_applying_deltas();
    }

    #[test]
    fn cell_key_eq_hash_by_len() {
        let a = CellKey::new(b"AB");
        let b = CellKey::new(b"AB\0");
        assert_ne!(a, b);
        assert_eq!(a, CellKey::new(b"AB"));
        let long = CellKey::new(&[b'1'; 100]);
        assert_eq!(long.as_bytes().len(), CELL_MAX);
    }

    #[test]
    fn glyph_cache_layouts_once() {
        let ctx = egui::Context::default();
        let out = ctx.run_ui(Default::default(), |ui| {
            {
                let painter = ui.painter();
                let font = FontId::monospace(13.0);
                let mut c = GlyphCache::default();
                c.begin_frame(1, 0);
                for b in 0..=255u8 {
                    c.hex_byte(painter, &font, b, true);
                }
                assert_eq!(c.layouts, 256);
                for b in 0..=255u8 {
                    c.hex_byte(painter, &font, b, true);
                }
                assert_eq!(c.layouts, 256, "повтор — без раскладок");
                c.get(painter, &font, "??");
                c.get(painter, &font, "??");
                assert_eq!(c.layouts, 257);
                assert_eq!(c.entries(), 1);
                // Смена отпечатка шрифта — сброс.
                assert!(c.begin_frame(2, 0));
                c.hex_byte(painter, &font, 0, true);
                assert_eq!(c.layouts, 258);
                assert_eq!(c.entries(), 0);
                // Смена атласа — тоже сброс; тот же — нет.
                c.hex_byte(painter, &font, 1, true);
                assert!(!c.begin_frame(2, 0));
                assert!(c.begin_frame(2, 7));
                assert_eq!(c.layouts, 259);
                c.hex_byte(painter, &font, 1, true);
                assert_eq!(c.layouts, 260);
                let p1 = atlas_probe(painter, &font);
                assert_eq!(p1, atlas_probe(painter, &font), "зонд стабилен в кадре");
                c.end_frame();
            }
        });
        out.drop_without_applying_deltas();
    }
}
