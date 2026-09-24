//! Позиция прокрутки: целая строка `u64` + доля строки.
//!
//! `f64` хранит целые точно только до 2⁵³: на источнике 2⁶⁴ байт по 16 в
//! строке (2⁶⁰ строк) позиция округлялась до 256 строк — колесо не
//! двигало окно, курсор после goto оказывался вне видимого, а
//! `first * bpr` переполнялся. Здесь строка — точное целое, а в `f64`
//! живут только малые величины: доля строки и сдвиги колеса/анимации.
//! В `f64` через всю длину переводится лишь доля ползунка скроллбара.

use egui_mods_core::sanitize::non_negative_or;

/// Позиция прокрутки: `row + frac`, `0 <= frac < 1`.
#[derive(Copy, Clone, PartialEq, PartialOrd, Debug, Default)]
pub(crate) struct ScrollPos {
    pub row: u64,
    pub frac: f64,
}

impl ScrollPos {
    pub const ZERO: Self = Self { row: 0, frac: 0.0 };

    #[inline]
    pub fn at_row(row: u64) -> Self {
        Self { row, frac: 0.0 }
    }

    /// Максимум прокрутки: `total_rows - fit`, не меньше нуля.
    pub fn max_for(total_rows: u64, fit: f32) -> Self {
        let fit = f64::from(non_negative_or(fit, 0.0));
        let whole = fit.ceil();
        // Каст f64 → u64 насыщающий: огромный `fit` даёт `u64::MAX`.
        let w = whole as u64;
        if total_rows < w || (total_rows == w && whole == fit) {
            return Self::ZERO;
        }
        Self {
            row: total_rows - w,
            frac: whole - fit,
        }
    }

    /// Приблизительно в `f64` (точно до 2⁵³ строк) — для ползунка и API.
    #[inline]
    pub fn as_f64(self) -> f64 {
        self.row as f64 + self.frac
    }

    /// Сдвиг на `delta` строк (дробный, любого знака) с насыщением на
    /// `0` и `u64::MAX`. Не число/бесконечность — без сдвига.
    pub fn add_rows(self, delta: f64) -> Self {
        if !delta.is_finite() || delta == 0.0 {
            return self;
        }
        let t = self.frac + delta;
        let whole = t.floor();
        let mut frac = t - whole;
        // Касты насыщающие; `whole` вне i64 — всё равно край диапазона.
        let step = whole as i64;
        let mut row = match self.row.checked_add_signed(step) {
            Some(r) => r,
            None if step < 0 => return Self::ZERO,
            None => return Self::at_row(u64::MAX),
        };
        if frac >= 1.0 {
            // `t - floor(t)` для крошечного отрицательного `t` округляется до 1.
            frac = 0.0;
            row = row.saturating_add(1);
        }
        Self { row, frac }
    }

    /// Разность `self - other` в строках (точно, пока разность < 2⁵³).
    #[inline]
    pub fn rows_since(self, other: Self) -> f64 {
        (i128::from(self.row) - i128::from(other.row)) as f64 + (self.frac - other.frac)
    }

    /// Не дальше `max`.
    #[inline]
    pub fn min(self, max: Self) -> Self {
        if self > max { max } else { self }
    }

    /// К ближайшей целой строке.
    #[inline]
    pub fn round(self) -> Self {
        if self.frac >= 0.5 {
            Self::at_row(self.row.saturating_add(1))
        } else {
            Self::at_row(self.row)
        }
    }

    /// Первая строка, видимая целиком сверху.
    #[inline]
    pub fn ceil_row(self) -> u64 {
        self.row.saturating_add(u64::from(self.frac > 0.0))
    }

    /// Доля `0..=1` от `max` — только для ползунка.
    pub fn ratio(self, max: Self) -> f64 {
        let m = max.as_f64();
        if m <= 0.0 {
            0.0
        } else {
            (self.as_f64() / m).clamp(0.0, 1.0)
        }
    }

    /// Позиция по доле ползунка. Концы точные (`0` и `max`); посередине
    /// — с точностью 2⁻³² длины, чего хватает на пиксель любого трека.
    pub fn from_ratio(t: f64, max: Self) -> Self {
        if !t.is_finite() || t <= 0.0 {
            return Self::ZERO;
        }
        if t >= 1.0 {
            return max;
        }
        if max.row < (1u64 << 52) {
            return Self::ZERO.add_rows(t * max.as_f64()).min(max);
        }
        let q = (t * 4_294_967_296.0) as u128;
        let row = ((u128::from(max.row) * q) >> 32) as u64;
        Self::at_row(row).min(max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_is_total_minus_fit() {
        assert_eq!(ScrollPos::max_for(100, 20.0), ScrollPos::at_row(80));
        let m = ScrollPos::max_for(100, 20.25);
        assert_eq!(m.row, 79);
        assert!((m.frac - 0.75).abs() < 1e-9);
        assert_eq!(ScrollPos::max_for(10, 20.0), ScrollPos::ZERO);
        assert_eq!(ScrollPos::max_for(20, 20.0), ScrollPos::ZERO);
        assert_eq!(ScrollPos::max_for(20, 19.5).frac, 0.5);
        assert_eq!(ScrollPos::max_for(u64::MAX, 20.0).row, u64::MAX - 20);
        assert_eq!(ScrollPos::max_for(5, f32::NAN), ScrollPos::at_row(5));
    }

    #[test]
    fn add_rows_is_exact_at_2_pow_60() {
        let p = ScrollPos::at_row(1u64 << 60);
        assert_eq!(
            p.add_rows(-3.0).row,
            (1u64 << 60) - 3,
            "колесо двигает на 3"
        );
        assert_eq!(p.add_rows(1.5).row, (1u64 << 60) + 1);
        assert!((p.add_rows(1.5).frac - 0.5).abs() < 1e-12);
        assert_eq!(ScrollPos::at_row(2).add_rows(-10.0), ScrollPos::ZERO);
        assert_eq!(ScrollPos::at_row(u64::MAX - 1).add_rows(10.0).row, u64::MAX);
        assert_eq!(p.add_rows(f64::NAN), p);
        let tiny = ScrollPos::at_row(5).add_rows(-1e-300);
        assert!(tiny.frac < 1.0 && tiny <= ScrollPos::at_row(5));
        assert_eq!(p.add_rows(-2.25).rows_since(p), -2.25);
    }

    #[test]
    fn ratio_maps_ends_exactly() {
        let max = ScrollPos::max_for(u64::MAX, 20.5);
        assert_eq!(ScrollPos::from_ratio(1.0, max), max);
        assert_eq!(ScrollPos::from_ratio(0.0, max), ScrollPos::ZERO);
        let mid = ScrollPos::from_ratio(0.5, max);
        assert!((mid.ratio(max) - 0.5).abs() < 1e-6);
        let small = ScrollPos::max_for(100, 10.0);
        let p = ScrollPos::from_ratio(0.25, small);
        assert!((p.as_f64() - 22.5).abs() < 1e-9);
        assert_eq!(
            ScrollPos { row: 3, frac: 0.5 }.round(),
            ScrollPos::at_row(4)
        );
        assert_eq!(ScrollPos { row: 3, frac: 0.2 }.ceil_row(), 4);
    }
}
