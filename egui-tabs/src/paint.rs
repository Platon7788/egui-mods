//! Отрисовка: заливка трапеции (с AA), глифы, цветовые утилиты.

use std::sync::Arc;

use egui::{
    Color32, CornerRadius, FontId, Galley, Painter, Pos2, Rect, Shape, Stroke, Vec2,
    epaint::{Mesh, Vertex, WHITE_UV},
    text::TextFormat,
};
use egui_mods_core::{paint::cross, text};

use crate::types::{CloseGlyph, GradientStyle};

// ─── Текст ────────────────────────────────────────────────────────────

/// Однострочная раскладка заголовка с многоточием
/// (`egui_mods_core::text::elided_job`), цвет — отложенный
/// (`PLACEHOLDER` → `fallback_color` при отрисовке).
///
/// Один и тот же job используется для измерения (`max_width = ∞`) и для
/// отрисовки вместившегося заголовка. Цвет входит в ключ кэша галлей
/// egui, поэтому он всегда `PLACEHOLDER`: измерение и отрисовка любым
/// цветом — одна раскладка.
pub(crate) fn title_galley(
    painter: &Painter,
    text: &str,
    font: &FontId,
    max_width: f32,
) -> Arc<Galley> {
    painter.layout_job(text::elided_job(
        text,
        TextFormat::simple(font.clone(), Color32::PLACEHOLDER),
        max_width,
    ))
}

/// Галлея короткого текста (иконка, бейдж, эталон) с отложенным цветом.
pub(crate) fn plain_galley(painter: &Painter, text: &str, font: &FontId) -> Arc<Galley> {
    painter.layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER)
}

/// Нарисовать галлею по центру точки `c` (горизонталь — по ширине
/// раскладки, вертикаль — по чернилам, `text::ink_centered`).
pub(crate) fn galley_centered(painter: &Painter, c: Pos2, g: Arc<Galley>, color: Color32) {
    let pos = text::ink_centered(c, &g);
    painter.galley(pos, g, color);
}

// ─── Цвета ────────────────────────────────────────────────────────────

/// Заглушить цвет до «мутного» тона для неактивных вкладок.
pub(crate) fn muted(c: Color32, sat: f32, dark: f32) -> Color32 {
    let sat = unit(sat);
    let dark = unit(dark);
    let gray = (f32::from(c.r()) + f32::from(c.g()) + f32::from(c.b())) / 3.0;
    let mix_sat = |ch: u8| -> u8 { to_u8((gray + (f32::from(ch) - gray) * sat) * (1.0 - dark)) };
    Color32::from_rgba_premultiplied(mix_sat(c.r()), mix_sat(c.g()), mix_sat(c.b()), c.a())
}

/// Осветлить цвет — интерполяция к белому.
pub(crate) fn lighten(c: Color32, f: f32) -> Color32 {
    let f = unit(f);
    let mix = |ch: u8| -> u8 { to_u8(f32::from(ch) + (255.0 - f32::from(ch)) * f) };
    Color32::from_rgba_premultiplied(mix(c.r()), mix(c.g()), mix(c.b()), c.a())
}

/// Линейная интерполяция двух цветов.
pub(crate) fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = unit(t);
    let mix = |x: u8, y: u8| -> u8 { to_u8(f32::from(x) * (1.0 - t) + f32::from(y) * t) };
    Color32::from_rgba_premultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// `[0; 1]`, NaN → 0.
fn unit(v: f32) -> f32 {
    if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) }
}

fn to_u8(v: f32) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// Цвет текста на заливке: общая WCAG-утилита `egui_mods_core::color`
/// (`preferred`, если контраст не ниже порога, иначе контрастнейшие чернила).
pub(crate) use egui_mods_core::color::readable_on;

// ─── Заливка трапеции ─────────────────────────────────────────────────

/// Убрать подряд идущие (и замыкающие) совпадающие точки — иначе нормаль
/// нулевого ребра даёт NaN.
fn dedup_into(src: &[Pos2], out: &mut Vec<Pos2>) {
    out.clear();
    for &p in src {
        if out.last().is_none_or(|q: &Pos2| q.distance_sq(p) > 1e-6) {
            out.push(p);
        }
    }
    while out.len() > 1 && out[0].distance_sq(out[out.len() - 1]) <= 1e-6 {
        out.pop();
    }
}

/// Внешняя нормаль ребра `a → b` для контура по часовой (экранные
/// координаты, y вниз).
fn edge_normal(a: Pos2, b: Pos2) -> Vec2 {
    let d = (b - a).normalized();
    Vec2::new(d.y, -d.x)
}

/// Выпуклый контур `pts` (по часовой) с per-vertex градиентом и
/// сглаживанием краёв: внешнее кольцо шириной `feather` уходит в
/// прозрачность — как `epaint` делает для `convex_polygon`, но с цветами
/// вершин. `scratch` — переиспользуемый буфер.
pub(crate) fn gradient_mesh(
    pts: &[Pos2],
    scratch: &mut Vec<Pos2>,
    rect: Rect,
    base: Color32,
    gradient: GradientStyle,
    lighten_factor: f32,
    feather: f32,
) -> Option<Mesh> {
    dedup_into(pts, scratch);
    let n = scratch.len();
    if n < 3 {
        return None;
    }
    let top_c = lighten(base, lighten_factor);
    let color_at = |p: Pos2| -> Color32 {
        let t = match gradient {
            GradientStyle::Flat => return base,
            GradientStyle::Vertical => (p.y - rect.top()) / rect.height().max(1.0),
            GradientStyle::Diagonal => {
                let tx = (p.x - rect.left()) / rect.width().max(1.0);
                let ty = (p.y - rect.top()) / rect.height().max(1.0);
                (tx + ty) * 0.5
            }
        };
        lerp_color(top_c, base, t)
    };
    let half = feather.max(0.0) * 0.5;
    let mut mesh = Mesh::default();
    mesh.vertices.reserve(2 * n + 1);
    mesh.indices.reserve(3 * n + 6 * n);
    let center = rect.center();
    mesh.vertices.push(Vertex {
        pos: center,
        uv: WHITE_UV,
        color: color_at(center),
    });
    for i in 0..n {
        let prev = scratch[(i + n - 1) % n];
        let cur = scratch[i];
        let next = scratch[(i + 1) % n];
        let n0 = edge_normal(prev, cur);
        let n1 = edge_normal(cur, next);
        let bis = (n0 + n1).normalized();
        // Миттер: смещение вдоль биссектрисы, чтобы кольцо имело
        // постоянную толщину по нормали рёбер; ограничено на острых углах.
        let cos = bis.dot(n1).max(0.3);
        let off = if bis.is_finite() {
            bis * (half / cos)
        } else {
            Vec2::ZERO
        };
        let c = color_at(cur);
        mesh.vertices.push(Vertex {
            pos: cur - off,
            uv: WHITE_UV,
            color: c,
        });
        mesh.vertices.push(Vertex {
            pos: cur + off,
            uv: WHITE_UV,
            color: Color32::TRANSPARENT,
        });
    }
    let n = n as u32;
    let inner = |i: u32| 1 + 2 * (i % n);
    let outer = |i: u32| 2 + 2 * (i % n);
    for i in 0..n {
        mesh.indices.extend_from_slice(&[0, inner(i), inner(i + 1)]);
        mesh.indices.extend_from_slice(&[
            inner(i),
            outer(i),
            outer(i + 1),
            inner(i),
            outer(i + 1),
            inner(i + 1),
        ]);
    }
    Some(mesh)
}

/// Залить выпуклый контур: `Flat` — `convex_polygon` (штатное AA
/// тесселятора), градиенты — [`gradient_mesh`] с собственным AA-кольцом.
pub(crate) fn fill_convex(
    painter: &Painter,
    pts: &[Pos2],
    scratch: &mut Vec<Pos2>,
    rect: Rect,
    fill: Color32,
    gradient: GradientStyle,
    lighten_factor: f32,
) {
    if pts.len() < 3 {
        return;
    }
    match gradient {
        GradientStyle::Flat => {
            painter.add(Shape::convex_polygon(pts.to_vec(), fill, Stroke::NONE));
        }
        GradientStyle::Vertical | GradientStyle::Diagonal => {
            let feather = 1.0 / painter.pixels_per_point().max(0.01);
            if let Some(mesh) =
                gradient_mesh(pts, scratch, rect, fill, gradient, lighten_factor, feather)
            {
                painter.add(Shape::mesh(mesh));
            }
        }
    }
}

// ─── Глифы ────────────────────────────────────────────────────────────

/// Крестик как две диагональные линии (без фона).
pub(crate) fn draw_close_glyph(
    painter: &Painter,
    center: Pos2,
    size: f32,
    glyph: CloseGlyph,
    color: Color32,
) {
    let r = size * 0.5;
    let stroke_w = match glyph {
        CloseGlyph::Cross => (size * 0.22).clamp(1.25, 2.0),
        CloseGlyph::CrossBold | CloseGlyph::SquareX | CloseGlyph::CircleX => {
            (size * 0.28).clamp(1.5, 2.5)
        }
    };
    let stroke = Stroke::new(stroke_w, color);
    if matches!(glyph, CloseGlyph::SquareX) {
        painter.rect_stroke(
            Rect::from_center_size(center, Vec2::splat(r * 2.4)),
            CornerRadius::same(2),
            stroke,
            egui::StrokeKind::Inside,
        );
    } else if matches!(glyph, CloseGlyph::CircleX) {
        painter.circle_stroke(center, r * 1.2, stroke);
    }
    cross(painter, center, r, stroke);
}

/// Кнопка ленты (`+`, `▾`): подложка + глиф по центру.
pub(crate) fn draw_icon_button(
    painter: &Painter,
    rect: Rect,
    glyph: &str,
    font: &FontId,
    bg: Color32,
    fg: Color32,
) {
    painter.rect_filled(rect, CornerRadius::same(3), bg);
    galley_centered(
        painter,
        rect.center(),
        plain_galley(painter, glyph, font),
        fg,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradient_mesh_is_finite_with_duplicate_points() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(80.0, 24.0));
        let pts = [
            Pos2::new(14.0, 0.0),
            Pos2::new(14.0, 0.0),
            Pos2::new(80.0, 0.0),
            Pos2::new(80.0, 24.0),
            Pos2::new(0.0, 24.0),
            Pos2::new(14.0, 0.0),
        ];
        let mut scratch = Vec::new();
        let m = gradient_mesh(
            &pts,
            &mut scratch,
            rect,
            Color32::RED,
            GradientStyle::Vertical,
            0.3,
            1.0,
        )
        .expect("4 уникальные точки");
        assert!(
            m.vertices
                .iter()
                .all(|v| v.pos.x.is_finite() && v.pos.y.is_finite())
        );
        // Кольцо AA: половина вершин контура прозрачна.
        let transparent = m
            .vertices
            .iter()
            .filter(|v| v.color == Color32::TRANSPARENT)
            .count();
        assert_eq!(transparent, 4);
        assert!(m.is_valid());
    }

    #[test]
    fn readable_on_switches_ink_on_bright_fill() {
        let yellow = Color32::from_rgb(250, 230, 60);
        let light = Color32::from_gray(240);
        let dark = Color32::from_gray(24);
        assert_eq!(readable_on(yellow, light, 3.0, dark, light), dark);
        let navy = Color32::from_rgb(20, 30, 90);
        assert_eq!(readable_on(navy, light, 3.0, dark, light), light);
    }
}
