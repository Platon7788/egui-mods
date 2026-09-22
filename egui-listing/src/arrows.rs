//! Отрисовка xref-стрелок в margin.
//!
//! Дорожка `k` — вертикаль на `x = arrows_end - ARROW_HEAD_W - (k+0.5)·lane_w`
//! (0 — ближе к тексту). Стрелка: горизонтальный «ус» от края текста к
//! дорожке на строке-источнике, вертикаль до строки-цели, «ус» обратно и
//! наконечник ▶ у края текста. Концы за пределами body обрезаются по
//! краю без наконечника — видно, что переход уходит «за экран».
//! Активная (курсор на источнике или цели) рисуется последней, толще и
//! акцентом.

use crate::config::ListingConfig;
use crate::state::LineCache;
use crate::theme::ListingTheme;
use crate::types::{ArrowKind, JumpArrow};
use crate::widget::{ARROW_HEAD_W, Geometry};
use egui::{Color32, Pos2, Shape, Stroke};

/// Длина наконечника.
const HEAD_LEN: f32 = 5.0;
/// Полувысота наконечника.
const HEAD_HALF_H: f32 = 3.0;

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_arrows(
    painter: &egui::Painter,
    g: &Geometry,
    scroll_y: f32,
    arrows: &[JumpArrow],
    lanes: &[u8],
    cursor_line: Option<usize>,
    theme: &ListingTheme,
    cfg: &ListingConfig,
    cache: &LineCache,
) {
    if arrows.is_empty() {
        return;
    }
    let x_edge = g.arrows_end - 1.0;
    let lane_x = |k: u8| g.arrows_end - ARROW_HEAD_W - (k as f32 + 0.5) * cfg.arrow_lane_w;
    // Центр visual-строки: для wrap-строк «центр» — середина её первой
    // визуальной строки (там, где семиколон «якоря»), чтобы стрелка
    // приходилась на видимую позицию комментария, а не в его середину.
    let center_y = |line: usize| g.row_y(scroll_y, line, cache) + g.row_h * 0.5;
    let top = g.body.top();
    let bottom = g.body.bottom();

    // Два прохода: сначала обычные, потом активные — поверх.
    for pass_active in [false, true] {
        for (i, a) in arrows.iter().enumerate() {
            let active = cursor_line == Some(a.from_line) || cursor_line == Some(a.to_line);
            if active != pass_active {
                continue;
            }
            let k = lanes.get(i).copied().unwrap_or(0);
            let x = lane_x(k);
            let color = if active {
                theme.arrow_active
            } else {
                match a.kind {
                    ArrowKind::Direct => theme.arrow,
                    ArrowKind::Conditional => theme.arrow_conditional,
                    ArrowKind::Loop => theme.arrow_loop,
                }
            };
            let stroke = Stroke::new(if active { 1.5 } else { 1.0 }, color);

            let y_from = center_y(a.from_line);
            let y_to = center_y(a.to_line);
            let from_visible = y_from >= top && y_from <= bottom;
            let to_visible = y_to >= top && y_to <= bottom;

            // Ус от источника.
            if from_visible {
                painter.line_segment(
                    [Pos2::new(x_edge - 2.0, y_from), Pos2::new(x, y_from)],
                    stroke,
                );
                // Точка-начало: маленький квадрат, чтобы источник читался.
                painter.rect_filled(
                    egui::Rect::from_center_size(
                        Pos2::new(x_edge - 2.0, y_from),
                        egui::Vec2::splat(2.0),
                    ),
                    0.0,
                    color,
                );
            }
            // Вертикаль (обрезка по body).
            let y0 = y_from.clamp(top, bottom);
            let y1 = y_to.clamp(top, bottom);
            painter.line_segment([Pos2::new(x, y0), Pos2::new(x, y1)], stroke);
            // Ус к цели + наконечник.
            if to_visible {
                painter.line_segment(
                    [Pos2::new(x, y_to), Pos2::new(x_edge - HEAD_LEN, y_to)],
                    stroke,
                );
                painter.add(Shape::convex_polygon(
                    vec![
                        Pos2::new(x_edge - HEAD_LEN, y_to - HEAD_HALF_H),
                        Pos2::new(x_edge, y_to),
                        Pos2::new(x_edge - HEAD_LEN, y_to + HEAD_HALF_H),
                    ],
                    color,
                    Stroke::NONE,
                ));
            } else {
                // Цель за экраном: маленькая «шапка» на краю в направлении.
                let y_cap = if y_to < top { top + 1.0 } else { bottom - 1.0 };
                painter.line_segment(
                    [Pos2::new(x - 2.0, y_cap), Pos2::new(x + 2.0, y_cap)],
                    Stroke::new(stroke.width, dim(color)),
                );
            }
        }
    }
}

fn dim(c: Color32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 160)
}
