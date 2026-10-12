//! Палитра виджета: два пресета (`dark` по умолчанию, `light`) и палитра
//! категорий байтов (256 записей, собирается раз при смене темы/конфига).

use egui::{Color32, FontFamily, FontId};

use crate::config::HexConfig;

/// Единый акцент workspace (vtable/tabs/listing/graph).
pub const ACCENT: Color32 = Color32::from_rgb(88, 156, 240);

/// Цвета и шрифты виджета.
#[derive(Clone, Debug)]
pub struct HexTheme {
    pub bg: Color32,
    pub fg: Color32,
    pub fg_dim: Color32,
    pub hair: Color32,
    pub accent: Color32,
    pub header_bg: Color32,
    pub header_fg: Color32,
    pub addr: Color32,
    /// Полупрозрачная заливка выделения.
    pub selection: Color32,
    pub selection_outline: Color32,
    /// Курсор в активной колонке.
    pub cursor: Color32,
    /// Зеркало курсора в другой колонке.
    pub cursor_inactive: Color32,
    /// Цвет цифр/символа под курсором в активной колонке (вне правки):
    /// читается на `cursor`, наложенном на `bg` (≥ 4.5:1).
    pub cursor_text: Color32,
    pub hover: Color32,
    /// Категории: `00`, управляющие, печатные ASCII, `80..=FE`, `FF`.
    pub cat_zero: Color32,
    pub cat_control: Color32,
    pub cat_printable: Color32,
    pub cat_high: Color32,
    pub cat_ff: Color32,
    /// Текстовая колонка: печатный символ и точка-заменитель.
    pub text: Color32,
    pub text_dot: Color32,
    /// Патченный байт.
    pub patched: Color32,
    /// Совпадение поиска / текущее.
    pub search: Color32,
    pub search_current: Color32,
    /// Дырка источника (`??`).
    pub hole: Color32,
    /// Alpha полосы региона.
    pub region_alpha: u8,
    pub detect_string: Color32,
    pub detect_pointer: Color32,
    /// Градиент энтропии (гаттер и overview).
    pub entropy_low: Color32,
    pub entropy_mid: Color32,
    pub entropy_high: Color32,
    pub bookmark: Color32,
    pub overview_bg: Color32,
    pub overview_viewport: Color32,
    /// Вспышка цели перехода.
    pub flash: Color32,
    /// Фон связанного диапазона ([`crate::HexState::set_linked_offsets`]) —
    /// подсветка синхронизации с листингом/графом.
    pub linked: Color32,
    /// Фон/текст overlay-панелей.
    pub overlay_bg: Color32,
    pub overlay_fg: Color32,
    pub tooltip_warning: Color32,
    /// Моноширинное семейство колонок.
    pub font_family: FontFamily,
    /// Шрифт overlay/инспектора.
    pub font_ui: FontId,
}

impl Default for HexTheme {
    fn default() -> Self {
        Self::dark()
    }
}

impl HexTheme {
    #[must_use]
    pub fn dark() -> Self {
        Self {
            bg: Color32::from_gray(22),
            fg: Color32::from_gray(215),
            fg_dim: Color32::from_gray(130),
            hair: Color32::from_gray(48),
            accent: ACCENT,
            header_bg: Color32::from_gray(30),
            header_fg: Color32::from_gray(150),
            addr: Color32::from_gray(140),
            selection: Color32::from_rgba_unmultiplied(88, 156, 240, 60),
            selection_outline: Color32::from_rgba_unmultiplied(88, 156, 240, 200),
            cursor: Color32::from_rgba_unmultiplied(88, 156, 240, 150),
            cursor_inactive: Color32::from_rgba_unmultiplied(88, 156, 240, 60),
            cursor_text: Color32::WHITE,
            hover: Color32::from_white_alpha(14),
            cat_zero: Color32::from_gray(90),
            cat_control: Color32::from_rgb(156, 120, 200),
            cat_printable: Color32::from_rgb(200, 215, 160),
            cat_high: Color32::from_rgb(214, 160, 110),
            cat_ff: Color32::from_rgb(225, 110, 100),
            text: Color32::from_gray(215),
            text_dot: Color32::from_gray(80),
            patched: Color32::from_rgb(255, 200, 80),
            search: Color32::from_rgba_unmultiplied(255, 200, 60, 70),
            search_current: Color32::from_rgba_unmultiplied(255, 150, 40, 130),
            hole: Color32::from_rgb(150, 70, 70),
            region_alpha: 40,
            detect_string: Color32::from_rgb(206, 145, 120),
            detect_pointer: Color32::from_rgb(120, 200, 240),
            entropy_low: Color32::from_rgb(40, 90, 160),
            entropy_mid: Color32::from_rgb(90, 190, 120),
            entropy_high: Color32::from_rgb(240, 90, 70),
            bookmark: Color32::from_rgb(230, 170, 40),
            overview_bg: Color32::from_gray(28),
            overview_viewport: Color32::from_rgba_unmultiplied(255, 255, 255, 26),
            flash: Color32::from_rgba_unmultiplied(255, 220, 90, 120),
            linked: Color32::from_rgba_unmultiplied(120, 200, 160, 50),
            overlay_bg: Color32::from_rgb(36, 38, 46),
            overlay_fg: Color32::from_gray(220),
            tooltip_warning: Color32::from_rgb(240, 170, 60),
            font_family: FontFamily::Monospace,
            font_ui: FontId::proportional(13.0),
        }
    }

    #[must_use]
    pub fn light() -> Self {
        Self {
            bg: Color32::from_gray(250),
            fg: Color32::from_gray(30),
            fg_dim: Color32::from_gray(120),
            hair: Color32::from_gray(220),
            accent: ACCENT,
            header_bg: Color32::from_gray(240),
            header_fg: Color32::from_gray(110),
            addr: Color32::from_gray(120),
            selection: Color32::from_rgba_unmultiplied(88, 156, 240, 60),
            selection_outline: Color32::from_rgba_unmultiplied(50, 120, 220, 200),
            cursor: Color32::from_rgba_unmultiplied(88, 156, 240, 140),
            cursor_inactive: Color32::from_rgba_unmultiplied(88, 156, 240, 50),
            cursor_text: Color32::from_gray(16),
            hover: Color32::from_black_alpha(10),
            cat_zero: Color32::from_gray(175),
            cat_control: Color32::from_rgb(130, 80, 180),
            cat_printable: Color32::from_rgb(60, 110, 40),
            cat_high: Color32::from_rgb(170, 100, 40),
            cat_ff: Color32::from_rgb(200, 60, 50),
            text: Color32::from_gray(30),
            text_dot: Color32::from_gray(190),
            patched: Color32::from_rgb(190, 120, 0),
            search: Color32::from_rgba_unmultiplied(255, 220, 0, 90),
            search_current: Color32::from_rgba_unmultiplied(255, 170, 0, 130),
            hole: Color32::from_rgb(200, 90, 90),
            region_alpha: 48,
            detect_string: Color32::from_rgb(160, 80, 50),
            detect_pointer: Color32::from_rgb(20, 120, 190),
            entropy_low: Color32::from_rgb(120, 160, 220),
            entropy_mid: Color32::from_rgb(90, 180, 110),
            entropy_high: Color32::from_rgb(220, 80, 60),
            bookmark: Color32::from_rgb(210, 150, 20),
            overview_bg: Color32::from_gray(238),
            overview_viewport: Color32::from_rgba_unmultiplied(0, 0, 0, 26),
            flash: Color32::from_rgba_unmultiplied(255, 200, 40, 110),
            linked: Color32::from_rgba_unmultiplied(40, 150, 100, 45),
            overlay_bg: Color32::from_gray(245),
            overlay_fg: Color32::from_gray(30),
            tooltip_warning: Color32::from_rgb(200, 120, 20),
            font_family: FontFamily::Monospace,
            font_ui: FontId::proportional(13.0),
        }
    }

    /// Цвет полосы региона с альфой темы.
    #[inline]
    #[must_use]
    pub fn region_band(&self, color: Color32) -> Color32 {
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), self.region_alpha)
    }

    /// Цвет энтропии `e ∈ [0, 1]` по трёхточечному градиенту.
    #[must_use]
    pub fn entropy_color(&self, e: f32) -> Color32 {
        let e = e.clamp(0.0, 1.0);
        if e < 0.5 {
            lerp(self.entropy_low, self.entropy_mid, e * 2.0)
        } else {
            lerp(self.entropy_mid, self.entropy_high, (e - 0.5) * 2.0)
        }
    }

    /// Отпечаток для кэшей, зависящих от темы.
    pub(crate) fn fingerprint(&self) -> u64 {
        use std::hash::{BuildHasher, Hash, Hasher};
        let mut h = foldhash::fast::FixedState::with_seed(0x4845).build_hasher();
        for c in [
            self.fg,
            self.cat_zero,
            self.cat_control,
            self.cat_printable,
            self.cat_high,
            self.cat_ff,
            self.text,
            self.text_dot,
            self.patched,
            self.hole,
            self.detect_string,
            self.detect_pointer,
        ] {
            c.to_array().hash(&mut h);
        }
        self.region_alpha.hash(&mut h);
        match &self.font_family {
            FontFamily::Monospace => 0u8.hash(&mut h),
            FontFamily::Proportional => 1u8.hash(&mut h),
            FontFamily::Name(n) => n.hash(&mut h),
        }
        h.finish()
    }
}

/// Линейная интерполяция цветов (непремультиплицированно).
#[must_use]
pub(crate) fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        f(a.r(), b.r()),
        f(a.g(), b.g()),
        f(a.b(), b.b()),
        f(a.a(), b.a()),
    )
}

/// Категория байта.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum ByteCategory {
    Zero,
    Control,
    Printable,
    High,
    Ff,
}

impl ByteCategory {
    #[inline]
    #[must_use]
    pub fn of(b: u8) -> Self {
        match b {
            0x00 => Self::Zero,
            0x01..=0x1F | 0x7F => Self::Control,
            0x20..=0x7E => Self::Printable,
            0xFF => Self::Ff,
            _ => Self::High,
        }
    }

    /// Подпись категории по подписям интерфейса (`HexConfig::texts`).
    #[must_use]
    pub fn label_in(self, t: &crate::config::HexLabels) -> &str {
        t.category(self)
    }

    /// Русская подпись; свой язык: [`Self::label_in`].
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Zero => "ноль",
            Self::Control => "управляющий",
            Self::Printable => "печатный",
            Self::High => "верхняя половина",
            Self::Ff => "0xFF",
        }
    }
}

/// Палитра цветов текста по значению байта — для колонки данных и текста.
#[derive(Clone, Debug)]
pub(crate) struct Palette {
    pub data: [Color32; 256],
    pub text: [Color32; 256],
    pub fingerprint: u64,
}

impl Palette {
    pub(crate) fn empty() -> Self {
        Self {
            data: [Color32::TRANSPARENT; 256],
            text: [Color32::TRANSPARENT; 256],
            fingerprint: 0,
        }
    }

    pub(crate) fn key(theme: &HexTheme, cfg: &HexConfig) -> u64 {
        theme.fingerprint()
            ^ (u64::from(cfg.categories) << 1)
            ^ (u64::from(cfg.dim_zeros) << 2)
            ^ ((cfg.text_encoding as u64) << 3)
    }

    /// Пересобрать, если ключ изменился. Возвращает `true` при пересборке.
    pub(crate) fn ensure(&mut self, theme: &HexTheme, cfg: &HexConfig) -> bool {
        let key = Self::key(theme, cfg);
        if key == self.fingerprint {
            return false;
        }
        self.fingerprint = key;
        for b in 0..=255u8 {
            let cat = ByteCategory::of(b);
            self.data[usize::from(b)] = if cfg.categories {
                match cat {
                    ByteCategory::Zero => theme.cat_zero,
                    ByteCategory::Control => theme.cat_control,
                    ByteCategory::Printable => theme.cat_printable,
                    ByteCategory::High => theme.cat_high,
                    ByteCategory::Ff => theme.cat_ff,
                }
            } else if cfg.dim_zeros && b == 0 {
                theme.cat_zero
            } else {
                theme.fg
            };
            let latin1 = cfg.text_encoding == crate::config::TextEncoding::Latin1;
            let printable = (0x20..=0x7E).contains(&b) || (latin1 && (0xA0..=0xFF).contains(&b));
            self.text[usize::from(b)] = if printable {
                theme.text
            } else {
                theme.text_dot
            };
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_and_palette() {
        assert_eq!(ByteCategory::of(0), ByteCategory::Zero);
        assert_eq!(ByteCategory::of(0x1F), ByteCategory::Control);
        assert_eq!(ByteCategory::of(0x7F), ByteCategory::Control);
        assert_eq!(ByteCategory::of(b'A'), ByteCategory::Printable);
        assert_eq!(ByteCategory::of(0x80), ByteCategory::High);
        assert_eq!(ByteCategory::of(0xFF), ByteCategory::Ff);
        let t = HexTheme::dark();
        let mut cfg = HexConfig::default();
        let mut p = Palette::empty();
        assert!(p.ensure(&t, &cfg));
        assert!(!p.ensure(&t, &cfg), "тот же ключ — без пересборки");
        assert_eq!(p.data[0], t.cat_zero);
        assert_eq!(p.data[b'a' as usize], t.cat_printable);
        assert_eq!(p.text[b'a' as usize], t.text);
        assert_eq!(p.text[0xE9], t.text_dot);
        cfg.categories = false;
        cfg.text_encoding = crate::config::TextEncoding::Latin1;
        assert!(p.ensure(&t, &cfg));
        assert_eq!(p.data[b'a' as usize], t.fg);
        assert_eq!(p.data[0], t.cat_zero, "dim_zeros без категорий");
        assert_eq!(p.text[0xE9], t.text, "Latin-1 печатный");
    }

    #[test]
    fn entropy_gradient_endpoints() {
        let t = HexTheme::dark();
        assert_eq!(t.entropy_color(0.0), t.entropy_low);
        assert_eq!(t.entropy_color(0.5), t.entropy_mid);
        assert_eq!(t.entropy_color(1.0), t.entropy_high);
        assert_eq!(t.entropy_color(7.0), t.entropy_high);
    }

    #[test]
    fn fingerprint_changes_with_theme() {
        let a = HexTheme::dark();
        let b = HexTheme::light();
        assert_ne!(a.fingerprint(), b.fingerprint());
        assert_eq!(a.fingerprint(), HexTheme::dark().fingerprint());
    }
}
