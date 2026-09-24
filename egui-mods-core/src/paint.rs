//! Мелкие примитивы отрисовки, общие для виджетов workspace.
//!
//! Только геометрия: размеры, толщины и цвета выбирает вызывающий (у
//! каждого крейта свой стиль — масштаб на hover, толщина по размеру
//! глифа, цвет из темы).

use egui::{Painter, Pos2, Stroke, Vec2};

/// Крестик «закрыть» — две диагонали квадрата `2·half × 2·half` с центром
/// в `center`, без подложки.
///
/// Порядок линий фиксирован: `↘` (из левого верхнего угла), затем `↗`
/// (из левого нижнего) — у всех виджетов одинаковый набор фигур кадра.
pub fn cross(painter: &Painter, center: Pos2, half: f32, stroke: impl Into<Stroke>) {
    let stroke = stroke.into();
    let h = half;
    painter.line_segment(
        [center + Vec2::new(-h, -h), center + Vec2::new(h, h)],
        stroke,
    );
    painter.line_segment(
        [center + Vec2::new(-h, h), center + Vec2::new(h, -h)],
        stroke,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, Shape};

    #[test]
    fn cross_is_two_diagonals_in_fixed_order() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            cross(
                ui.painter(),
                Pos2::new(10.0, 20.0),
                3.0,
                (1.5, Color32::RED),
            );
        });
        let shapes = std::mem::take(&mut out.shapes);
        out.drop_without_applying_deltas();
        let segs: Vec<[Pos2; 2]> = shapes
            .iter()
            .filter_map(|cs| match &cs.shape {
                Shape::LineSegment { points, stroke } => {
                    assert_eq!(*stroke, Stroke::new(1.5, Color32::RED));
                    Some(*points)
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            segs,
            vec![
                [Pos2::new(7.0, 17.0), Pos2::new(13.0, 23.0)],
                [Pos2::new(7.0, 23.0), Pos2::new(13.0, 17.0)],
            ]
        );
    }
}
