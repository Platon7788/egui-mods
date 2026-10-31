//! Раскладка верхнего уровня: сколько меню влезает в полосу.
//!
//! Чистая функция без egui: ширины подписей приходят снаружи, поэтому её
//! можно проверять перебором (см. тесты) и она не зависит от шрифтов.

use egui_mods_core::sanitize::non_negative_or;

/// Что делать с меню, которые не влезли.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overflow {
    /// Всё влезло.
    None,
    /// Часть меню видна, остальные спрятаны за кнопкой «…».
    Dots,
    /// Не влезло ни одно меню: вместо них одна кнопка-гамбургер со всеми.
    Hamburger,
}

/// Результат [`fit`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fit {
    /// Сколько первых меню показано в полосе.
    pub visible: usize,
    /// Что стоит после них.
    pub overflow: Overflow,
}

/// Сколько первых из `widths` влезает в `avail`.
///
/// Между соседними элементами `gap`. Если влезло всё — `Overflow::None`.
/// Иначе справа резервируется кнопка шириной `overflow_w` (с таким же
/// зазором перед ней) и берётся наибольший префикс, который с ней влезает;
/// если не влез даже один — `Overflow::Hamburger` (видна только кнопка).
/// Нечисловые и отрицательные входы считаются нулём.
#[must_use]
pub fn fit(widths: &[f32], gap: f32, avail: f32, overflow_w: f32) -> Fit {
    let gap = non_negative_or(gap, 0.0);
    // Бесконечная ширина (неограниченный `Ui`) — «влезает всё»; NaN — нуль.
    let avail = if avail.is_nan() { 0.0 } else { avail.max(0.0) };
    let overflow_w = non_negative_or(overflow_w, 0.0);
    let w = |i: usize| non_negative_or(widths[i], 0.0);

    let n = widths.len();
    if n == 0 {
        return Fit {
            visible: 0,
            overflow: Overflow::None,
        };
    }
    let total: f32 = (0..n).map(w).sum::<f32>() + gap * (n - 1) as f32;
    if total <= avail {
        return Fit {
            visible: n,
            overflow: Overflow::None,
        };
    }
    // k видимых + кнопка: Σ(w_i + gap) + overflow_w.
    let mut used = overflow_w;
    let mut visible = 0;
    for i in 0..n {
        used += w(i) + gap;
        if used > avail {
            break;
        }
        visible += 1;
    }
    Fit {
        visible,
        overflow: if visible == 0 {
            Overflow::Hamburger
        } else {
            Overflow::Dots
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Оракул: перебор k с самого большого.
    fn oracle(widths: &[f32], gap: f32, avail: f32, ow: f32) -> Fit {
        let n = widths.len();
        if n == 0 {
            return Fit {
                visible: 0,
                overflow: Overflow::None,
            };
        }
        let all = widths.iter().sum::<f32>() + gap * (n - 1) as f32;
        if all <= avail {
            return Fit {
                visible: n,
                overflow: Overflow::None,
            };
        }
        for k in (0..n).rev() {
            let cost = widths[..k].iter().map(|w| w + gap).sum::<f32>() + ow;
            if cost <= avail || k == 0 {
                return Fit {
                    visible: k,
                    overflow: if k == 0 {
                        Overflow::Hamburger
                    } else {
                        Overflow::Dots
                    },
                };
            }
        }
        unreachable!()
    }

    /// Детерминированный псевдослучайный набор без зависимостей.
    fn lcg(seed: &mut u64) -> f32 {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*seed >> 40) % 1000) as f32 / 10.0
    }

    #[test]
    fn matches_oracle_on_random_inputs() {
        let mut seed = 7;
        for _ in 0..5000 {
            let n = (lcg(&mut seed) as usize) % 9;
            let widths: Vec<f32> = (0..n).map(|_| 10.0 + lcg(&mut seed)).collect();
            let gap = lcg(&mut seed) / 10.0;
            let ow = 10.0 + lcg(&mut seed) / 4.0;
            let avail = lcg(&mut seed) * 6.0;
            assert_eq!(
                fit(&widths, gap, avail, ow),
                oracle(&widths, gap, avail, ow),
                "{widths:?} gap={gap} avail={avail} ow={ow}"
            );
        }
    }

    #[test]
    fn wider_bar_never_shows_fewer() {
        let widths = [40.0, 32.0, 56.0, 48.0, 36.0];
        let mut prev = 0;
        for a in 0..400 {
            let f = fit(&widths, 4.0, a as f32, 24.0);
            assert!(f.visible >= prev, "avail={a}");
            prev = f.visible;
        }
        assert_eq!(prev, widths.len());
    }

    #[test]
    fn empty_and_degenerate_inputs() {
        assert_eq!(fit(&[], 4.0, 100.0, 20.0).overflow, Overflow::None);
        // Ничего не влезает — гамбургер, даже если не влезает и он.
        let f = fit(&[50.0, 50.0], 4.0, 0.0, 24.0);
        assert_eq!((f.visible, f.overflow), (0, Overflow::Hamburger));
        // NaN / ∞ / отрицательные числа не роняют и не дают мусор.
        let f = fit(&[f32::NAN, -5.0, 30.0], f32::NAN, f32::NAN, f32::INFINITY);
        assert!(f.visible <= 3);
        let f = fit(&[30.0, 30.0], 4.0, f32::INFINITY, 24.0);
        assert_eq!(f.visible, 2);
    }

    #[test]
    fn exact_boundary_fits() {
        // 40 + 4 + 40 = 84 — ровно влезает без кнопки.
        assert_eq!(fit(&[40.0, 40.0], 4.0, 84.0, 24.0).visible, 2);
        // Чуть уже: первое + зазор + кнопка = 40+4+24 = 68.
        assert_eq!(fit(&[40.0, 40.0], 4.0, 83.9, 24.0).visible, 1);
        assert_eq!(fit(&[40.0, 40.0], 4.0, 67.9, 24.0).visible, 0);
    }
}
