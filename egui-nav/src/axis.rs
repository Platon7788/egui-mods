//! Единая ось значков: центр значка в строке не зависит ни от режима
//! (развёрнутая панель или рейка), ни от глубины вложенности.

use egui::{Pos2, Rect, Vec2};

use crate::style::NavStyle;

/// Зазор между значком и подписью.
const ICON_GAP: f32 = 8.0;
/// Правый отступ бейджа.
const BADGE_PAD: f32 = 8.0;
/// Левый отступ подписи в строке без значка.
const NO_ICON_PAD: f32 = 12.0;

/// Геометрия одной строки по оси значков.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RowGeom {
    /// X центра значка (всегда `row.left() + icon_axis`).
    pub icon_center_x: f32,
    /// Прямоугольник значка.
    pub icon_rect: Rect,
    /// X начала подписи (зависит от глубины).
    pub label_x: f32,
    /// X правого края бейджа.
    pub badge_right_x: f32,
}

/// Расстояние от левого края панели до оси значков.
pub(crate) fn icon_axis(style: &NavStyle) -> f32 {
    style.normalized().mini_width / 2.0
}

/// Геометрия строки `row` на глубине `depth`. Глубина сдвигает только подпись.
pub(crate) fn row_geom(row: Rect, depth: u8, style: &NavStyle, has_icon: bool) -> RowGeom {
    let s = style.normalized();
    let cx = row.left() + s.mini_width / 2.0;
    let icon_rect = Rect::from_center_size(Pos2::new(cx, row.center().y), Vec2::splat(s.icon_size));
    let base = if has_icon {
        icon_rect.right() + ICON_GAP
    } else {
        row.left() + NO_ICON_PAD
    };
    RowGeom {
        icon_center_x: cx,
        icon_rect,
        label_x: base + f32::from(depth) * s.indent,
        badge_right_x: row.right() - BADGE_PAD,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Visuals;

    fn style() -> NavStyle {
        NavStyle::from_visuals(&Visuals::dark())
    }

    #[test]
    fn icon_center_is_the_same_for_every_depth() {
        let st = style();
        let row = Rect::from_min_size(Pos2::new(10.0, 40.0), Vec2::new(224.0, 28.0));
        for depth in 0..=5 {
            for has_icon in [true, false] {
                let g = row_geom(row, depth, &st, has_icon);
                assert_eq!(g.icon_center_x, row.left() + icon_axis(&st));
                assert_eq!(g.icon_rect.center().x, g.icon_center_x);
            }
        }
    }

    #[test]
    fn label_moves_right_with_depth_only() {
        let st = style();
        let row = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(224.0, 28.0));
        let g0 = row_geom(row, 0, &st, true);
        for depth in 1..=5u8 {
            let g = row_geom(row, depth, &st, true);
            assert_eq!(g.label_x, g0.label_x + f32::from(depth) * st.indent);
            assert_eq!(g.icon_rect, g0.icon_rect);
            assert_eq!(g.badge_right_x, g0.badge_right_x);
        }
    }
}
