//! Виртуализация по единому шагу строки.
//!
//! Аналог `ListClipper` из Dear ImGui: даём вертикальный видимый диапазон
//! контента и высоту одной строки — получаем полуоткрытый диапазон индексов
//! `[first, last)` строк, которые действительно попадают в видимую область.

use crate::sanitize::{non_negative_or, positive_or};

/// Полуоткрытый диапазон индексов видимых строк.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VisibleRange {
    /// Индекс первой видимой строки (включительно).
    pub first: usize,
    /// Индекс за последней видимой строкой (эксклюзивно).
    pub last: usize,
}

impl VisibleRange {
    #[inline]
    #[must_use]
    pub fn len(self) -> usize {
        self.last.saturating_sub(self.first)
    }

    #[inline]
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.first >= self.last
    }
}

/// Посчитать видимый диапазон.
///
/// `scroll_y` — смещение верха контента над видимой областью (>= 0);
/// `viewport_h` — высота видимой области;
/// `row_h` — фиксированная высота строки (> 0);
/// `total` — общее число строк.
///
/// Гарантии: `first <= last <= total`; при `total == 0` возвращает пустой
/// диапазон. Неконечные/неположительные `row_h` и `viewport_h` дают пустой
/// диапазон (нельзя посчитать шаг/область). NaN/−∞/отрицательный `scroll_y`
/// означают начало; +∞ — конец при корректных размерах.
#[must_use]
pub fn visible_rows(scroll_y: f32, viewport_h: f32, row_h: f32, total: usize) -> VisibleRange {
    let row_h = positive_or(row_h, 0.0);
    let viewport_h = non_negative_or(viewport_h, 0.0);
    if total == 0 || row_h == 0.0 || viewport_h == 0.0 {
        return VisibleRange::default();
    }
    if scroll_y == f32::INFINITY {
        return VisibleRange {
            first: total,
            last: total,
        };
    }
    let top = non_negative_or(scroll_y, 0.0);
    let bottom = top + viewport_h;
    let first_f = (top / row_h).floor().max(0.0);
    let last_f = (bottom / row_h).ceil().max(0.0);
    // clamp в usize с учётом NaN и переполнения.
    let first = (first_f as usize).min(total);
    let last = (last_f as usize).min(total).max(first);
    VisibleRange { first, last }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_when_no_rows() {
        assert_eq!(visible_rows(0.0, 100.0, 20.0, 0), VisibleRange::default());
    }

    #[test]
    fn empty_when_viewport_zero() {
        assert_eq!(visible_rows(0.0, 0.0, 20.0, 100), VisibleRange::default());
    }

    #[test]
    fn empty_when_row_h_nonpositive() {
        assert_eq!(visible_rows(0.0, 100.0, 0.0, 100), VisibleRange::default());
    }

    #[test]
    fn head_of_list() {
        // Viewport 100 px, шаг 20 → 5 строк.
        let r = visible_rows(0.0, 100.0, 20.0, 1000);
        assert_eq!(r.first, 0);
        assert_eq!(r.last, 5);
    }

    #[test]
    fn middle_partial() {
        // Прокрутка на 25 px → верх режет вторую строку → first=1;
        // низ на 125 px → ceil(125/20)=7 → last=7.
        let r = visible_rows(25.0, 100.0, 20.0, 1000);
        assert_eq!(r.first, 1);
        assert_eq!(r.last, 7);
    }

    #[test]
    fn clamped_to_total() {
        let r = visible_rows(10_000.0, 100.0, 20.0, 100);
        assert_eq!(r.first, 100);
        assert_eq!(r.last, 100);
        assert!(r.is_empty());
    }
}
