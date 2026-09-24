//! Пайплайн слоёв стилей на видимое окно: на каждый байт — цвет текста в
//! колонках данных и текста, цвет полосы региона, цвет фона и флаги.
//!
//! Порядок применения (спека §5): категория → регион → детект → связанный
//! диапазон → поиск → патч → дырка → вхождения выделения → выделение →
//! курсор/hover.

use egui::Color32;

use crate::config::{HexConfig, RegionStyle};
use crate::detect::{DetKind, Detected};
use crate::patches::Patches;
use crate::regions::HexRegions;
use crate::theme::{HexTheme, Palette};
use crate::window::FrameWindow;

/// Флаги ячейки.
pub(crate) mod flags {
    pub const SEL: u16 = 1 << 0;
    pub const CUR: u16 = 1 << 1;
    pub const PATCH: u16 = 1 << 2;
    pub const SEARCH: u16 = 1 << 3;
    pub const SEARCH_CUR: u16 = 1 << 4;
    pub const HOLE: u16 = 1 << 5;
    pub const PTR: u16 = 1 << 6;
    pub const STR: u16 = 1 << 7;
    pub const HOVER: u16 = 1 << 8;
    /// Первый байт региона верхнего слоя — скруглённый левый торец.
    pub const REGION_START: u16 = 1 << 9;
    /// Последний байт региона — скруглённый правый торец.
    pub const REGION_END: u16 = 1 << 10;
    /// Вхождение выделенного фрагмента.
    pub const SEL_OCC: u16 = 1 << 11;
    /// Связанный диапазон (синхронизация с листингом).
    pub const LINKED: u16 = 1 << 12;
}

/// Стиль одного байта.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) struct CellStyle {
    /// Цвет текста в колонке данных.
    pub fg: Color32,
    /// Цвет текста в текстовой колонке.
    pub tfg: Color32,
    /// Полоса региона (`TRANSPARENT` — нет).
    pub band: Color32,
    /// Фон: вхождение / поиск / выделение (`TRANSPARENT` — нет).
    pub bg: Color32,
    pub flags: u16,
}

impl CellStyle {
    #[inline]
    pub fn has(self, f: u16) -> bool {
        self.flags & f != 0
    }
}

/// Входы пайплайна.
pub(crate) struct StyleCtx<'a> {
    pub cfg: &'a HexConfig,
    pub theme: &'a HexTheme,
    pub palette: &'a Palette,
    pub regions: &'a HexRegions,
    /// Адрес байта 0.
    pub base: u64,
    pub patches: &'a Patches,
    pub detected: &'a Detected,
    /// Начала совпадений поиска (смещения, отсортированы) и длина образца.
    pub search: &'a [u64],
    pub search_len: usize,
    pub search_current: Option<u64>,
    /// Выделение `[lo, hi)` в смещениях.
    pub selection: Option<(u64, u64)>,
    /// Связанный диапазон `[lo, hi)` в смещениях.
    pub linked: Option<(u64, u64)>,
    /// Смещение первого байта юнита под курсором.
    pub cursor: Option<u64>,
    pub unit_bytes: usize,
    pub hover: Option<u64>,
    /// Вхождения выделенного фрагмента (смещения) и его длина.
    pub sel_occ: &'a [u64],
    pub sel_len: usize,
}

/// Посчитать стили для `count` байт с `rows_off`. `out` перезаполняется.
pub(crate) fn compute_styles(
    window: &FrameWindow,
    rows_off: u64,
    count: usize,
    ctx: &StyleCtx<'_>,
    out: &mut Vec<CellStyle>,
) {
    out.clear();
    if count == 0 {
        return;
    }
    let theme = ctx.theme;
    let end = rows_off + count as u64;

    // 1. Категория / дырка.
    out.reserve(count);
    for k in 0..count {
        let off = rows_off + k as u64;
        let (fg, tfg, flags) = match window.index(off) {
            Some(i) if window.valid[i] => {
                let b = usize::from(window.bytes[i]);
                (ctx.palette.data[b], ctx.palette.text[b], 0)
            }
            _ => (theme.hole, theme.hole, flags::HOLE),
        };
        out.push(CellStyle {
            fg,
            tfg,
            band: Color32::TRANSPARENT,
            bg: Color32::TRANSPARENT,
            flags,
        });
    }

    // Пересечение диапазона смещений с окном → индексы в `out`.
    let clip = |s: u64, e: u64| -> Option<(usize, usize)> {
        let s = s.max(rows_off);
        let e = e.min(end);
        (s < e).then(|| ((s - rows_off) as usize, (e - rows_off) as usize))
    };

    // 2. Регионы — снизу вверх по слоям, верхний перекрывает.
    let a0 = ctx.base.wrapping_add(rows_off);
    let a1 = a0.wrapping_add(count as u64);
    if a1 > a0 {
        for layer in 0..ctx.regions.layers() {
            ctx.regions.for_range(layer, a0..a1, |id| {
                let Some(r) = ctx.regions.get(id) else { return };
                // Пересечение с источником — зажим, а не `wrapping_sub`:
                // регион, начинающийся ниже базы, раньше «заворачивался» и
                // пропадал.
                let Some(span) = r.offsets_in(ctx.base, end) else {
                    return;
                };
                let Some((i0, i1)) = clip(span.start, span.end) else {
                    return;
                };
                let band = matches!(ctx.cfg.regions, RegionStyle::Band | RegionStyle::Both)
                    .then(|| theme.region_band(r.color))
                    .unwrap_or(Color32::TRANSPARENT);
                let ink = matches!(ctx.cfg.regions, RegionStyle::Ink | RegionStyle::Both);
                for c in &mut out[i0..i1] {
                    c.band = band;
                    c.flags &= !(flags::REGION_START | flags::REGION_END);
                    if ink && !c.has(flags::HOLE) {
                        c.fg = r.color;
                        c.tfg = r.color;
                    }
                }
                // Торцы — только у настоящих границ региона, не у среза.
                if r.start >= ctx.base && r.start - ctx.base >= rows_off {
                    out[i0].flags |= flags::REGION_START;
                }
                if r.end.checked_sub(ctx.base).is_some_and(|e| e <= end) {
                    out[i1 - 1].flags |= flags::REGION_END;
                }
            });
        }
    }

    // 3. Детект: строки, затем указатели поверх.
    for kind in [DetKind::Ascii, DetKind::Utf16, DetKind::Pointer] {
        let color = if kind == DetKind::Pointer {
            theme.detect_pointer
        } else {
            theme.detect_string
        };
        let flag = if kind == DetKind::Pointer {
            flags::PTR
        } else {
            flags::STR
        };
        let first = ctx.detected.spans.partition_point(|s| s.end <= rows_off);
        for s in &ctx.detected.spans[first..] {
            if s.start >= end {
                break;
            }
            if s.kind != kind {
                continue;
            }
            let Some((i0, i1)) = clip(s.start, s.end) else {
                continue;
            };
            for c in &mut out[i0..i1] {
                if c.has(flags::HOLE) || (kind != DetKind::Pointer && c.has(flags::PTR)) {
                    continue;
                }
                c.fg = color;
                c.tfg = color;
                c.flags |= flag;
            }
        }
    }

    // 3'. Связанный диапазон — фон под поиском и выделением.
    if let Some((lo, hi)) = ctx.linked
        && let Some((i0, i1)) = clip(lo, hi)
    {
        for c in &mut out[i0..i1] {
            c.bg = theme.linked;
            c.flags |= flags::LINKED;
        }
    }

    // 4. Поиск.
    if ctx.search_len > 0 && !ctx.search.is_empty() {
        let plen = ctx.search_len as u64;
        let first = ctx
            .search
            .partition_point(|&s| s.saturating_add(plen) <= rows_off);
        for &s in &ctx.search[first..] {
            if s >= end {
                break;
            }
            let Some((i0, i1)) = clip(s, s.saturating_add(plen)) else {
                continue;
            };
            let cur = ctx.search_current == Some(s);
            let (bg, flag) = if cur {
                (theme.search_current, flags::SEARCH_CUR)
            } else {
                (theme.search, flags::SEARCH)
            };
            for c in &mut out[i0..i1] {
                // Текущее совпадение не перекрывается обычным.
                if cur || !c.has(flags::SEARCH_CUR) {
                    c.bg = bg;
                }
                c.flags |= flag;
            }
        }
    }

    // 5. Патчи.
    for (off, _, new) in ctx.patches.segments(rows_off..end) {
        let i = (off - rows_off) as usize;
        for c in &mut out[i..i + new.len()] {
            c.fg = theme.patched;
            c.tfg = theme.patched;
            c.flags |= flags::PATCH;
            c.flags &= !flags::HOLE;
        }
    }

    // 6. Вхождения выделения.
    if ctx.sel_len > 0 && !ctx.sel_occ.is_empty() {
        let occ_bg = Color32::from_rgba_unmultiplied(
            theme.accent.r(),
            theme.accent.g(),
            theme.accent.b(),
            46,
        );
        let plen = ctx.sel_len as u64;
        let first = ctx
            .sel_occ
            .partition_point(|&s| s.saturating_add(plen) <= rows_off);
        for &s in &ctx.sel_occ[first..] {
            if s >= end {
                break;
            }
            let Some((i0, i1)) = clip(s, s.saturating_add(plen)) else {
                continue;
            };
            for c in &mut out[i0..i1] {
                if c.bg == Color32::TRANSPARENT {
                    c.bg = occ_bg;
                }
                c.flags |= flags::SEL_OCC;
            }
        }
    }

    // 7. Выделение.
    if let Some((lo, hi)) = ctx.selection
        && let Some((i0, i1)) = clip(lo, hi)
    {
        for c in &mut out[i0..i1] {
            c.bg = theme.selection;
            c.flags |= flags::SEL;
        }
    }

    // 8. Курсор и hover — только флаги; цвета берёт отрисовка.
    let ub = ctx.unit_bytes.max(1) as u64;
    if let Some(cur) = ctx.cursor
        && let Some((i0, i1)) = clip(cur, cur.saturating_add(ub))
    {
        for c in &mut out[i0..i1] {
            c.flags |= flags::CUR;
        }
    }
    if let Some(h) = ctx.hover
        && let Some((i0, i1)) = clip(h, h.saturating_add(ub))
    {
        for c in &mut out[i0..i1] {
            c.flags |= flags::HOVER;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{DetectConfig, Endian};
    use crate::regions::Region;
    use crate::view::NoView;

    struct Fx {
        cfg: HexConfig,
        theme: HexTheme,
        palette: Palette,
        regions: HexRegions,
        patches: Patches,
        detected: Detected,
        window: FrameWindow,
    }

    fn fx(bytes: &[u8]) -> Fx {
        let cfg = HexConfig::default();
        let theme = HexTheme::dark();
        let mut palette = Palette::empty();
        palette.ensure(&theme, &cfg);
        let mut window = FrameWindow::default();
        let patches = Patches::new();
        window.ensure(&bytes.to_vec(), &patches, 0, bytes.len());
        Fx {
            cfg,
            theme,
            palette,
            regions: HexRegions::new(),
            patches,
            detected: Detected::default(),
            window,
        }
    }

    fn styles(f: &Fx, extra: impl FnOnce(&mut StyleCtx<'_>)) -> Vec<CellStyle> {
        let mut ctx = StyleCtx {
            cfg: &f.cfg,
            theme: &f.theme,
            palette: &f.palette,
            regions: &f.regions,
            base: 0x1000,
            patches: &f.patches,
            detected: &f.detected,
            search: &[],
            search_len: 0,
            search_current: None,
            selection: None,
            linked: None,
            cursor: None,
            unit_bytes: 1,
            hover: None,
            sel_occ: &[],
            sel_len: 0,
        };
        extra(&mut ctx);
        let mut out = Vec::new();
        compute_styles(&f.window, 0, f.window.len(), &ctx, &mut out);
        out
    }

    #[test]
    fn layer_order_region_search_patch_selection() {
        let mut f = fx(&[0x00, 0x41, 0x42, 0x43, 0xFF, 0x00, 0x00, 0x00]);
        f.regions
            .add(Region::new(0x1001..0x1005, Color32::RED, "r").layer(0));
        f.regions
            .add(Region::new(0x1002..0x1003, Color32::GREEN, "g").layer(1));
        let _ = f.patches.set(3, 0x43, 0x99);
        f.window.ensure(
            &vec![0x00, 0x41, 0x42, 0x43, 0xFF, 0x00, 0x00, 0x00],
            &f.patches,
            0,
            8,
        );
        let s = styles(&f, |c| {
            c.search = &[1];
            c.search_len = 2;
            c.search_current = Some(1);
            c.selection = Some((2, 4));
            c.cursor = Some(2);
            c.hover = Some(6);
        });
        let t = &f.theme;
        // Категории.
        assert_eq!(s[0].fg, t.cat_zero);
        assert_eq!(s[4].fg, t.cat_ff);
        assert_eq!(s[0].tfg, t.text_dot);
        assert_eq!(s[1].tfg, t.text);
        // Регионы: верхний слой в байте 2, торцы.
        assert_eq!(s[1].band, t.region_band(Color32::RED));
        assert_eq!(s[2].band, t.region_band(Color32::GREEN));
        assert!(s[1].has(flags::REGION_START));
        assert!(s[2].has(flags::REGION_START) && s[2].has(flags::REGION_END));
        assert!(s[4].has(flags::REGION_END));
        assert!(!s[3].has(flags::REGION_END));
        assert_eq!(s[0].band, Color32::TRANSPARENT);
        // Поиск: текущее совпадение.
        assert_eq!(s[1].bg, t.search_current);
        assert!(s[1].has(flags::SEARCH_CUR));
        // Выделение перекрывает фон поиска на байте 2.
        assert_eq!(s[2].bg, t.selection);
        assert!(s[2].has(flags::SEL) && s[2].has(flags::CUR));
        assert!(!s[1].has(flags::SEL));
        // Патч — цвет текста.
        assert_eq!(s[3].fg, t.patched);
        assert!(s[3].has(flags::PATCH));
        assert!(s[6].has(flags::HOVER));
        assert!(!s[5].has(flags::HOVER));
    }

    #[test]
    fn ink_style_and_detect_colors() {
        let mut f = fx(b"\0\0Hello world\0\0\0\x10\0\0\0");
        f.cfg.regions = RegionStyle::Ink;
        f.regions
            .add(Region::new(0x1000..0x1002, Color32::BLUE, "b"));
        let cfg = DetectConfig {
            pointers: true,
            pointer_size: 4,
            pointer_align: 4,
            min_string_len: 4,
            ..DetectConfig::default()
        };
        let len = f.window.len() as u64;
        f.detected.ensure(
            &f.window,
            &cfg,
            Endian::Little,
            &NoView,
            0..len,
            0,
            0,
            1,
            f.window.len(),
        );
        let s = styles(&f, |_| {});
        assert_eq!(s[0].fg, Color32::BLUE, "Ink — цвет региона");
        assert_eq!(s[0].band, Color32::TRANSPARENT);
        assert_eq!(s[2].fg, f.theme.detect_string);
        assert!(s[2].has(flags::STR));
        // Указатель по смещению 16 (значение 0x10 внутри источника).
        assert!(s[16].has(flags::PTR));
        assert_eq!(s[16].fg, f.theme.detect_pointer);
    }

    #[test]
    fn holes_and_occurrences() {
        struct Holey;
        impl crate::source::HexSource for Holey {
            fn len(&self) -> u64 {
                8
            }
            fn read(&self, offset: u64, out: &mut [u8]) -> usize {
                if offset == 3 {
                    return 0;
                }
                let end = (offset + out.len() as u64).min(8);
                let end = if offset < 3 { end.min(3) } else { end };
                let n = end.saturating_sub(offset) as usize;
                out[..n].fill(0x41);
                n
            }
        }
        let mut f = fx(&[0; 8]);
        f.window.invalidate();
        f.window.ensure(&Holey, &f.patches, 0, 8);
        let s = styles(&f, |c| {
            c.sel_occ = &[0, 5];
            c.sel_len = 2;
        });
        assert!(s[3].has(flags::HOLE));
        assert_eq!(s[3].fg, f.theme.hole);
        assert!(s[0].has(flags::SEL_OCC) && s[1].has(flags::SEL_OCC));
        assert!(!s[2].has(flags::SEL_OCC));
        assert_ne!(s[5].bg, Color32::TRANSPARENT);
    }

    #[test]
    fn region_starting_below_base_is_drawn_clipped() {
        let mut f = fx(&[0u8; 8]);
        // base = 0x1000: регион [0x0F00, 0x1004) должен окрасить байты 0..4.
        f.regions
            .add(Region::new(0x0F00..0x1004, Color32::RED, "r"));
        let s = styles(&f, |_| {});
        let band = f.theme.region_band(Color32::RED);
        assert!(s[..4].iter().all(|c| c.band == band), "{:?}", &s[..4]);
        assert_eq!(s[4].band, Color32::TRANSPARENT);
        assert!(!s[0].has(flags::REGION_START), "у среза нет левого торца");
        assert!(s[3].has(flags::REGION_END));
    }

    #[test]
    fn linked_range_is_a_background_below_selection() {
        let f = fx(&[0u8; 8]);
        let s = styles(&f, |c| {
            c.linked = Some((2, 6));
            c.selection = Some((4, 5));
        });
        assert_eq!(s[2].bg, f.theme.linked);
        assert!(s[5].has(flags::LINKED));
        assert_eq!(s[4].bg, f.theme.selection, "выделение поверх");
        assert_eq!(s[1].bg, Color32::TRANSPARENT);
    }

    #[test]
    fn empty_count_clears() {
        let f = fx(&[1, 2, 3]);
        let mut out = vec![CellStyle {
            fg: Color32::RED,
            tfg: Color32::RED,
            band: Color32::RED,
            bg: Color32::RED,
            flags: 0xFFFF,
        }];
        let ctx = StyleCtx {
            cfg: &f.cfg,
            theme: &f.theme,
            palette: &f.palette,
            regions: &f.regions,
            base: 0,
            patches: &f.patches,
            detected: &f.detected,
            search: &[],
            search_len: 0,
            search_current: None,
            selection: None,
            linked: None,
            cursor: None,
            unit_bytes: 1,
            hover: None,
            sel_occ: &[],
            sel_len: 0,
        };
        compute_styles(&f.window, 0, 0, &ctx, &mut out);
        assert!(out.is_empty());
    }
}
