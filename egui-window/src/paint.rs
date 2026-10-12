//! Рисование рамки: тень, глифы кнопок заголовка, рамка фокуса.

use egui::epaint::PathShape;
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::{BTN_HOVER_SCALE, CLOSE_BASE, COLLAPSE_BASE, MAXIMIZE_BASE};

/// Мягкая тень окна — один размытый прямоугольник epaint (`blur_width`),
/// а не стопка полупрозрачных слоёв.
pub(crate) fn shadow(rect: Rect, shadow: egui::Shadow, corner_radius: u8) -> egui::Shape {
    egui::Shape::Rect(shadow.as_shape(rect, CornerRadius::same(corner_radius)))
}

fn glyph_size(base: f32, hover: bool) -> f32 {
    if hover { base * BTN_HOVER_SCALE } else { base }
}

/// Единый стиль крестика во всём workspace: без квадратной заливки,
/// на hover — визуальный масштаб `BTN_HOVER_SCALE`.
pub(crate) fn close_btn(painter: &Painter, center: Pos2, hover: bool, color: Color32) {
    let size = glyph_size(CLOSE_BASE, hover);
    let r = size * 0.5;
    let stroke = Stroke::new((size * 0.22).clamp(1.3, 2.0), color);
    egui_mods_core::paint::cross(painter, center, r, stroke);
}

/// Стрелка сворачивания (▾ раскрыто / ▸ свёрнуто), без квадратной заливки.
pub(crate) fn collapse_btn(
    painter: &Painter,
    center: Pos2,
    collapsed: bool,
    hover: bool,
    color: Color32,
) {
    let r = glyph_size(COLLAPSE_BASE, hover) * 0.5;
    let points = if collapsed {
        [
            center + Vec2::new(-r * 0.4, -r),
            center + Vec2::new(-r * 0.4, r),
            center + Vec2::new(r * 0.9, 0.0),
        ]
    } else {
        [
            center + Vec2::new(-r, -r * 0.4),
            center + Vec2::new(r, -r * 0.4),
            center + Vec2::new(0.0, r * 0.9),
        ]
    };
    // Любая заливаемая фигура epaint владеет `Vec` точек — одна аллокация
    // на 3 точки неизбежна в его API.
    painter.add(PathShape::convex_polygon(
        points.to_vec(),
        color,
        Stroke::NONE,
    ));
}

/// «Во весь экран»: квадрат; у развёрнутого — два смещённых квадрата
/// («восстановить»). Только обводки — без аллокаций.
pub(crate) fn maximize_btn(
    painter: &Painter,
    center: Pos2,
    maximized: bool,
    hover: bool,
    color: Color32,
) {
    let s = glyph_size(MAXIMIZE_BASE, hover);
    let stroke = Stroke::new(1.2, color);
    if maximized {
        let d = s * 0.22;
        let back = Rect::from_center_size(center + Vec2::new(d, -d), Vec2::splat(s * 0.78));
        let front = Rect::from_center_size(center + Vec2::new(-d, d), Vec2::splat(s * 0.78));
        painter.rect_stroke(back, 1.0, stroke, StrokeKind::Middle);
        painter.rect_stroke(front, 1.0, stroke, StrokeKind::Middle);
    } else {
        painter.rect_stroke(
            Rect::from_center_size(center, Vec2::splat(s)),
            1.0,
            stroke,
            StrokeKind::Middle,
        );
    }
}

/// Рамка клавиатурного фокуса кнопки заголовка.
pub(crate) fn focus_ring(painter: &Painter, btn: Rect, color: Color32) {
    painter.rect_stroke(
        btn.shrink(1.0),
        3.0,
        Stroke::new(1.0, color),
        StrokeKind::Inside,
    );
}

/// После единственного layout ограничить новые фигуры content по фактическому
/// телу. Фон Frame зарезервирован до start; popup и чужие слои не затрагиваются.
pub(crate) fn clip_content_range(
    ctx: &egui::Context,
    layer: egui::LayerId,
    start: usize,
    end: usize,
    clip: Rect,
) {
    ctx.graphics_mut(|graphics| {
        if let Some(list) = graphics.get_mut(layer) {
            for index in start..end {
                list.mutate_shape(egui::layers::ShapeIdx(index), |shape| {
                    shape.clip_rect = shape.clip_rect.intersect(clip);
                });
            }
        }
    });
}
