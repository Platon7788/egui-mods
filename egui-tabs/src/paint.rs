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
    let pos = text::ink_centered(c, &g, painter.pixels_per_point());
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
    // Центр веера — среднее вершин (внутри выпуклого контура). Центр `rect`
    // для тонкой полосы внутри большого `rect` лежит вне контура: веер из
    // него закрашивает «клин» поперёк вкладки.
    let center = {
        let sum = scratch.iter().fold(Vec2::ZERO, |a, p| a + p.to_vec2());
        (sum / n as f32).to_pos2()
    };
    mesh.vertices.push(Vertex {
        pos: center,
        uv: WHITE_UV,
        color: color_at(center),
    });
    // Внутренний сдвиг кромки не больше половины «вписанного радиуса»
    // (расстояние от центра до ближайшей стороны): у тонкой фигуры (шов
    // 1 px, сходящиеся концы полосы) широкое кольцо иначе выворачивает
    // внутренний контур, веер и кольцо перекрываются и альфа удваивается.
    let inner_cap = {
        let mut inr = f32::MAX;
        for i in 0..n {
            let (a, b) = (scratch[i], scratch[(i + 1) % n]);
            let d = b - a;
            let len = d.length();
            if len > 1e-6 {
                let dist = ((center.x - a.x) * d.y - (center.y - a.y) * d.x).abs() / len;
                inr = inr.min(dist);
            }
        }
        if inr.is_finite() { 0.5 * inr } else { 0.0 }
    };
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
        // Миттер ограничен 2×half: на острых углах тонких фигур (полоса 2 px
        // со скошенными концами) кольцо не должно вылетать далеко за контур
        // и выворачивать внутреннюю кромку.
        let off = if bis.is_finite() {
            let o = bis * (half / cos);
            let cap = 2.0 * half;
            if o.length() > cap {
                o.normalized() * cap
            } else {
                o
            }
        } else {
            Vec2::ZERO
        };
        let c = color_at(cur);
        let inset = if off.length() > inner_cap && off.length() > 0.0 {
            off.normalized() * inner_cap
        } else {
            off
        };
        mesh.vertices.push(Vertex {
            pos: cur - inset,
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

/// Залить выпуклый контур: `Flat` при `feather_px == 1` — `convex_polygon`
/// (штатное AA тесселятора), иначе (градиенты или иная ширина кромки) —
/// [`gradient_mesh`] с собственным AA-кольцом шириной `feather_px`
/// физических пикселей (premultiplied-альфа: наложение кромок соседей
/// смешивается корректно).
#[allow(clippy::too_many_arguments)]
pub(crate) fn fill_convex(
    painter: &Painter,
    pts: &[Pos2],
    scratch: &mut Vec<Pos2>,
    rect: Rect,
    fill: Color32,
    gradient: GradientStyle,
    lighten_factor: f32,
    feather_px: f32,
) {
    if pts.len() < 3 {
        return;
    }
    let std_feather = (feather_px - 1.0).abs() < 1e-3;
    match gradient {
        GradientStyle::Flat if std_feather => {
            painter.add(Shape::convex_polygon(pts.to_vec(), fill, Stroke::NONE));
        }
        _ => {
            let feather = feather_px.max(0.0) / painter.pixels_per_point().max(0.01);
            if let Some(mesh) =
                gradient_mesh(pts, scratch, rect, fill, gradient, lighten_factor, feather)
            {
                painter.add(Shape::mesh(mesh));
            }
        }
    }
}

/// Привязка координаты к физическому пикселю (`ppp` — пикселей на пункт).
pub(crate) fn snap_px(v: f32, ppp: f32) -> f32 {
    let ppp = if ppp.is_finite() && ppp > 0.0 {
        ppp
    } else {
        1.0
    };
    (v * ppp).round() / ppp
}

/// Прямоугольник формы с гранями на физических пикселях: вертикали вкладок
/// чёткие и одинаковые у всех, скосы остаются на AA. Только для рисования —
/// раскладка и анимации живут в нераскруглённых координатах.
///
/// Ширина = ширина исходной, округлённая отдельно: левая грань привязана к
/// пикселю, правая — левая + целая ширина. Иначе при плавном сдвиге
/// (перетаскивание, слайд соседей) округление левого и правого краёв
/// «дребезжит» и ширина прыгает на физический px.
pub(crate) fn snap_rect(r: Rect, ppp: f32) -> Rect {
    let left = snap_px(r.left(), ppp);
    let width = snap_px(r.width(), ppp);
    let top = snap_px(r.top(), ppp);
    let bottom = snap_px(r.bottom(), ppp);
    Rect::from_min_max(Pos2::new(left, top), Pos2::new(left + width, bottom))
}

/// Клип вкладки, расширенный по горизонтали на ширину AA-кромки (не менее
/// 1 физического px + запас на миттер углов), иначе кромка обрезается по
/// самой границе формы.
pub(crate) fn clip_with_feather(r: Rect, feather_px: f32, ppp: f32) -> Rect {
    let ppp = if ppp.is_finite() && ppp > 0.0 {
        ppp
    } else {
        1.0
    };
    let pad = (feather_px.max(1.0) + 1.0) / ppp;
    Rect::from_min_max(
        Pos2::new(r.left() - pad, r.top()),
        Pos2::new(r.right() + pad, r.bottom()),
    )
}

/// Привести контур к обходу по часовой (экранные координаты): так его
/// ждёт [`gradient_mesh`].
pub(crate) fn ensure_clockwise(pts: &mut [Pos2]) {
    let n = pts.len();
    let area: f32 = (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum();
    if area < 0.0 {
        pts.reverse();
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

/// Рамка клавиатурного фокуса кнопки ленты: 1 px `Inside` ровно по `rect`
/// с радиусом самой кнопки (3).
pub(crate) fn draw_focus_ring(painter: &Painter, rect: Rect, color: Color32) {
    painter.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.0, color),
        egui::StrokeKind::Inside,
    );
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
    fn snap_makes_edges_integer_in_physical_pixels() {
        for ppp in [1.0_f32, 1.25, 1.5, 2.0] {
            let r = Rect::from_min_max(Pos2::new(10.37, 3.61), Pos2::new(97.83, 27.49));
            let s = snap_rect(r, ppp);
            for v in [s.left(), s.right(), s.top(), s.bottom()] {
                let px = v * ppp;
                assert!((px - px.round()).abs() < 1e-3, "ppp {ppp}: {v}");
            }
            // Смещение не больше полупикселя.
            assert!((s.left() - r.left()).abs() <= 0.5 / ppp + 1e-4);
        }
        assert_eq!(snap_px(1.3, f32::NAN), 1.0);
        // Ширина не «дребезжит» при плавном сдвиге.
        for ppp in [1.0_f32, 1.25, 1.5] {
            let w0 = snap_rect(
                Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(87.4, 22.0)),
                ppp,
            )
            .width();
            for k in 0..40 {
                let x = 10.0 + k as f32 * 0.137;
                let s = snap_rect(
                    Rect::from_min_size(Pos2::new(x, 0.0), Vec2::new(87.4, 22.0)),
                    ppp,
                );
                assert!(
                    (s.width() - w0).abs() < 1e-3,
                    "ppp {ppp} x {x}: {} vs {w0}",
                    s.width()
                );
            }
        }
    }

    #[test]
    fn clip_includes_feather_on_both_sides() {
        let r = Rect::from_min_max(Pos2::new(10.0, 0.0), Pos2::new(50.0, 20.0));
        for (f, ppp) in [(1.0, 1.0), (1.5, 1.0), (1.5, 1.25), (0.0, 2.0)] {
            let c = clip_with_feather(r, f, ppp);
            let need = f / ppp;
            assert!(c.left() <= r.left() - need && c.right() >= r.right() + need);
            assert_eq!((c.top(), c.bottom()), (r.top(), r.bottom()));
        }
    }

    #[test]
    fn clockwise_fix_reverses_counter_clockwise_contours() {
        let mut ccw = [
            Pos2::new(0.0, 0.0),
            Pos2::new(0.0, 5.0),
            Pos2::new(5.0, 5.0),
            Pos2::new(5.0, 0.0),
        ];
        ensure_clockwise(&mut ccw);
        assert_eq!(ccw[1], Pos2::new(5.0, 5.0));
    }

    /// Расстояние от точки до выпуклого многоугольника (0 — внутри).
    fn dist_to_poly(poly: &[Pos2], p: Pos2) -> f32 {
        let n = poly.len();
        let inside = {
            let sign = |i: usize| {
                let (a, b) = (poly[i], poly[(i + 1) % n]);
                (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
            };
            (0..n).all(|i| sign(i) >= 0.0) || (0..n).all(|i| sign(i) <= 0.0)
        };
        if inside {
            return 0.0;
        }
        (0..n)
            .map(|i| {
                let (a, b) = (poly[i], poly[(i + 1) % n]);
                let ab = b - a;
                let t = ((p - a).dot(ab) / ab.length_sq().max(1e-9)).clamp(0.0, 1.0);
                (a + ab * t).distance(p)
            })
            .fold(f32::MAX, f32::min)
    }

    #[test]
    fn thin_and_acute_meshes_stay_within_feather_of_the_polygon() {
        // Полоса 2 px со скошенными концами (как верх вкладки) и линия 1 px
        // вдоль диагонали — внутри «большого» rect, как в виджете.
        let big = Rect::from_min_size(Pos2::ZERO, Vec2::new(90.0, 22.0));
        let band = [
            Pos2::new(11.0, 0.0),
            Pos2::new(86.0, 0.0),
            Pos2::new(86.0, 2.0),
            Pos2::new(9.0, 2.0),
        ];
        let line = {
            let (a, b) = (Pos2::new(0.0, 22.0), Pos2::new(11.0, 0.0));
            let n = (b - a).rot90().normalized() * 0.5;
            let mut q = [a + n, b + n, b - n, a - n];
            ensure_clockwise(&mut q);
            q
        };
        for feather in [1.0_f32, 1.5, 2.0] {
            for poly in [&band[..], &line[..]] {
                let mut scratch = Vec::new();
                let m = gradient_mesh(
                    poly,
                    &mut scratch,
                    big,
                    Color32::RED,
                    GradientStyle::Flat,
                    0.0,
                    feather,
                )
                .unwrap();
                assert!(m.is_valid());
                for v in &m.vertices {
                    let d = dist_to_poly(poly, v.pos);
                    assert!(d <= feather + 0.01, "вершина {:?} в {d} от контура", v.pos);
                }
                // Внутренний контур не выворачивается: его вершины внутри
                // полигона, а знак площади тот же (обход по часовой).
                let inner: Vec<Pos2> = m.vertices[1..].iter().step_by(2).map(|v| v.pos).collect();
                for p in &inner {
                    assert!(dist_to_poly(poly, *p) < 1e-3, "внутренняя {p:?} вне фигуры");
                }
                let area = |q: &[Pos2]| -> f32 {
                    (0..q.len())
                        .map(|i| q[i].x * q[(i + 1) % q.len()].y - q[(i + 1) % q.len()].x * q[i].y)
                        .sum()
                };
                assert!(area(&inner) > 0.0 && area(poly) > 0.0, "знак площади");
                assert!(area(&inner) <= area(poly) + 1e-3);
            }
        }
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
