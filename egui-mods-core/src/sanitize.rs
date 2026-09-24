//! Санитизация чисел из публичных полей конфигов, тем и состояний.
//!
//! Виджеты workspace принимают размеры, задержки и масштабы из открытых
//! полей — потребитель может записать туда `NaN`, `±∞` или отрицательное
//! значение. Дальше такое число либо паникует (`f32::clamp` с `NaN`-
//! границей, `Duration::from_secs_f32(-1.0)`), либо тихо «заражает»
//! геометрию: `NaN` в прокрутке остаётся навсегда, `inf as usize` даёт
//! `usize::MAX`. Раньше каждый крейт держал свои однострочники
//! (`nonneg`, `fin`, `secs`, `if v.is_finite() { … } else { … }`); здесь —
//! одна реализация на всех.
//!
//! Функции обобщены по [`Real`] (`f32` и `f64`): задержка из `f32`-поля,
//! которую виджет считает в `f64`, санитизируется в своём типе без потери
//! точности умолчания.
//!
//! | функция | конечное `v` | `NaN` / `±∞` |
//! |---|---|---|
//! | [`finite_or`] | `v` | `default` |
//! | [`non_negative_or`] | `max(v, 0)` | `default` |
//! | [`positive_or`] | `v`, если `v > 0`, иначе `default` | `default` |
//! | [`clamp_or`] | `clamp(v, lo, hi)` | `default` |
//!
//! `default` возвращается как есть — без клампа и проверок: это константа
//! вызывающего, и она должна быть корректной сама по себе.

use egui::Vec2;

mod sealed {
    pub trait Sealed {}
    impl Sealed for f32 {}
    impl Sealed for f64 {}
}

/// Вещественный тип, который понимают функции модуля: `f32` или `f64`.
///
/// Трейт запечатан — реализовать его вне крейта нельзя.
pub trait Real: sealed::Sealed + Copy + PartialOrd {
    /// Ноль этого типа.
    const ZERO: Self;
    /// Не `NaN` и не `±∞`.
    fn is_finite(self) -> bool;
    /// Больший из двух (`NaN`-семантика — как у `f32::max`).
    fn max(self, other: Self) -> Self;
    /// `clamp` стандартной библиотеки (паникует при `lo > hi` или `NaN`-
    /// границе).
    fn clamp(self, lo: Self, hi: Self) -> Self;
}

macro_rules! impl_real {
    ($t:ty) => {
        impl Real for $t {
            const ZERO: Self = 0.0;
            #[inline]
            fn is_finite(self) -> bool {
                <$t>::is_finite(self)
            }
            #[inline]
            fn max(self, other: Self) -> Self {
                <$t>::max(self, other)
            }
            #[inline]
            fn clamp(self, lo: Self, hi: Self) -> Self {
                <$t>::clamp(self, lo, hi)
            }
        }
    };
}

impl_real!(f32);
impl_real!(f64);

/// `v`, если конечно; `NaN` / `±∞` → `default`.
#[inline]
#[must_use]
pub fn finite_or<T: Real>(v: T, default: T) -> T {
    if v.is_finite() { v } else { default }
}

/// Конечное `v`, поднятое до нуля (отрицательное → `0`); `NaN` / `±∞` →
/// `default`.
///
/// Для отступов, радиусов, толщин, задержек — всего, где отрицательное
/// значение бессмысленно, а «очень большое» — законно.
#[inline]
#[must_use]
pub fn non_negative_or<T: Real>(v: T, default: T) -> T {
    if v.is_finite() {
        v.max(T::ZERO)
    } else {
        default
    }
}

/// `v`, если конечно и строго положительно; иначе (`0`, отрицательное,
/// `NaN`, `±∞`) → `default`.
///
/// Для масштабов, шагов, высот строк — всего, на что потом делят.
#[inline]
#[must_use]
pub fn positive_or<T: Real>(v: T, default: T) -> T {
    if v.is_finite() && v > T::ZERO {
        v
    } else {
        default
    }
}

/// Конечное `v`, зажатое в `lo..=hi`; `NaN` / `±∞` → `default`.
///
/// `+∞` тоже уходит в `default`, а не в `hi`: бесконечность в поле
/// конфига — такая же ошибка, как `NaN`.
///
/// # Panics
///
/// Как `f32::clamp`: если `lo > hi` или граница — `NaN`. Границы — константы
/// вызывающего, а не пользовательский ввод.
#[inline]
#[must_use]
pub fn clamp_or<T: Real>(v: T, lo: T, hi: T, default: T) -> T {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        default
    }
}

/// Размер конечен и строго положителен по обеим осям.
///
/// Проверка восстановленного/переданного размера окна, карточки,
/// превью: `NaN`, `±∞`, `0` и отрицательное — не размер.
#[inline]
#[must_use]
pub fn is_positive_size(size: Vec2) -> bool {
    size.x.is_finite() && size.y.is_finite() && size.x > 0.0 && size.y > 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAD: [f32; 3] = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];

    #[test]
    fn finite_or_passes_finite_and_replaces_rest() {
        assert_eq!(finite_or(-3.5_f32, 1.0), -3.5);
        assert_eq!(finite_or(0.0_f64, 1.0), 0.0);
        for b in BAD {
            assert_eq!(finite_or(b, 7.0), 7.0, "{b}");
        }
        assert_eq!(finite_or(f64::NAN, 0.4), 0.4, "f64 — без потери точности");
    }

    #[test]
    fn non_negative_or_lifts_negative_to_zero() {
        assert_eq!(non_negative_or(-2.0_f32, 5.0), 0.0);
        assert_eq!(non_negative_or(2.0_f32, 5.0), 2.0);
        assert_eq!(non_negative_or(-0.0_f32, 5.0), 0.0);
        for b in BAD {
            assert_eq!(non_negative_or(b, 5.0), 5.0, "{b}");
        }
        assert_eq!(non_negative_or(f64::MAX, 1.0), f64::MAX);
    }

    #[test]
    fn positive_or_rejects_zero_and_negative() {
        assert_eq!(positive_or(0.5_f32, 1.0), 0.5);
        assert_eq!(positive_or(0.0_f32, 1.0), 1.0);
        assert_eq!(positive_or(-0.0_f32, 1.0), 1.0);
        assert_eq!(positive_or(-4.0_f32, 1.0), 1.0);
        for b in BAD {
            assert_eq!(positive_or(b, 1.0), 1.0, "{b}");
        }
    }

    #[test]
    fn clamp_or_clamps_finite_and_defaults_infinite() {
        assert_eq!(clamp_or(100.0_f32, 0.0, 5.0, 0.12), 5.0);
        assert_eq!(clamp_or(-1.0_f32, 0.0, 5.0, 0.12), 0.0);
        assert_eq!(clamp_or(2.0_f32, 0.0, 5.0, 0.12), 2.0);
        for b in BAD {
            assert_eq!(clamp_or(b, 0.0, 5.0, 0.12), 0.12, "{b}");
        }
        // Умолчание не клампится: это ответственность вызывающего.
        assert_eq!(clamp_or(f32::NAN, 0.0, 5.0, 9.0), 9.0);
    }

    #[test]
    #[should_panic]
    fn clamp_or_panics_on_inverted_bounds() {
        let _ = clamp_or(1.0_f32, 5.0, 0.0, 0.0);
    }

    #[test]
    fn positive_size_requires_both_axes() {
        assert!(is_positive_size(Vec2::new(1.0, 1.0)));
        assert!(!is_positive_size(Vec2::new(0.0, 1.0)));
        assert!(!is_positive_size(Vec2::new(1.0, -1.0)));
        assert!(!is_positive_size(Vec2::new(f32::NAN, 1.0)));
        assert!(!is_positive_size(Vec2::new(1.0, f32::INFINITY)));
    }
}
