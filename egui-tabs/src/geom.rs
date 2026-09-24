//! Геометрия трапециевидной вкладки со скруглёнными правыми углами.
//!
//! Форма (по часовой стрелке от верхнего-левого после скоса):
//! ```text
//!   (left+skew, top)  ── (right-top_r, top)
//!         ╲                          ╲ arc top-r
//!          ╲                          │
//!           ╲                         │ (right, y)
//!            ╲                        │
//!             ╲                    ╱  arc bot-r
//!             (left, bottom) ── (right-bot_r, bottom)
//! ```
//! Левый скос — прямая диагональ; правые углы — четверть-круги.

use egui::{Pos2, Rect};
use egui_mods_core::sanitize::non_negative_or;
use std::f32::consts::PI;

/// Число сегментов, аппроксимирующих четверть-круг углового скругления.
/// 6 сегментов дают визуально гладкий контур при радиусе ≤ 12 px.
pub const CORNER_SEGMENTS: usize = 6;

/// Сегментов bezier-аппроксимации для сглаживания обтузных углов диагонали
/// (углы диагонали к горизонтали ~118°). 3-4 сегмента визуально гладкие.
pub const DIAG_CORNER_SEGMENTS: usize = 3;

/// Одна точка квадратичной бeзье-кривой (P0, C, P1) в параметре `t ∈ [0;1]`.
#[inline]
fn quad_bezier(p0: Pos2, c: Pos2, p1: Pos2, t: f32) -> Pos2 {
    let u = 1.0 - t;
    Pos2::new(
        u * u * p0.x + 2.0 * u * t * c.x + t * t * p1.x,
        u * u * p0.y + 2.0 * u * t * c.y + t * t * p1.y,
    )
}

/// Точки периметра трапеции со скруглёнными углами, по часовой.
///
/// `top_r`, `bot_r` — четверть-круги в правых углах (90°).
/// `left_r` — bezier-скругление обоих левых углов диагонали (обтузные
/// углы, скругляются через квадратичный bezier).
///
/// Все радиусы кламп'ятся к безопасному максимуму — не больше половины
/// высоты и не больше половины ширины прямой части.
#[must_use]
pub fn trapezoid_perimeter(
    rect: Rect,
    skew: f32,
    left_r: f32,
    top_r: f32,
    bot_r: f32,
) -> Vec<Pos2> {
    let mut pts = Vec::with_capacity(PERIMETER_CAPACITY);
    trapezoid_perimeter_into(&mut pts, rect, skew, left_r, top_r, bot_r);
    pts
}

/// Максимум точек периметра — ёмкость буфера без реаллокаций.
pub const PERIMETER_CAPACITY: usize = 4 * DIAG_CORNER_SEGMENTS + 2 * (CORNER_SEGMENTS + 1) + 4;

/// То же, что [`trapezoid_perimeter`], но в переиспользуемый буфер
/// (`out` очищается). Без аллокаций, если ёмкости хватает.
pub fn trapezoid_perimeter_into(
    out: &mut Vec<Pos2>,
    rect: Rect,
    skew: f32,
    left_r: f32,
    top_r: f32,
    bot_r: f32,
) {
    out.clear();
    // Нечисловая геометрия — пустой контур (ни паники в `clamp`, ни NaN
    // в вершинах).
    if !(rect.is_finite() && skew.is_finite()) {
        return;
    }
    let fin = |v: f32| non_negative_or(v, 0.0);
    let (left_r, top_r, bot_r) = (fin(left_r), fin(top_r), fin(bot_r));
    let pts = out;
    let h = rect.height().max(0.0);
    let skew = skew.max(0.0);
    let w_body = (rect.width() - skew).max(0.0);
    let max_r = (h * 0.5).min(w_body * 0.5).max(0.0);
    let top_r = top_r.clamp(0.0, max_r);
    let bot_r = bot_r.clamp(0.0, max_r);
    // left_r не должен «съесть» больше половины диагонали и не больше
    // остаточной ширины после правых скруглений.
    let diag_half = (skew * skew + h * h).sqrt() * 0.5;
    let left_max = diag_half.min(w_body - top_r).min(w_body - bot_r).max(0.0);
    let left_r = left_r.clamp(0.0, left_max);

    // Направление вдоль диагонали от точки (left+skew, top) к (left, bottom).
    let diag_len = (skew * skew + h * h).sqrt().max(1e-6);
    let diag_dx = -skew / diag_len;
    let diag_dy = h / diag_len;

    // 1) Верхний угол диагонали: bezier между диагональю и горизонталью.
    let tl_corner = Pos2::new(rect.left() + skew, rect.top());
    if left_r > 0.0 && skew > 0.0 {
        // Точка на диагонали в `left_r` от угла (движение по diag от угла).
        // diag_dx отрицателен, diag_dy положителен → идём влево-вниз.
        let p_diag = Pos2::new(
            tl_corner.x + left_r * diag_dx,
            tl_corner.y + left_r * diag_dy,
        );
        // Точка на верхней грани в `left_r` от угла (выходим из угла).
        let p_top = Pos2::new(tl_corner.x + left_r, tl_corner.y);
        pts.push(p_diag);
        for i in 1..=DIAG_CORNER_SEGMENTS {
            let t = i as f32 / (DIAG_CORNER_SEGMENTS + 1) as f32;
            pts.push(quad_bezier(p_diag, tl_corner, p_top, t));
        }
        pts.push(p_top);
    } else {
        pts.push(tl_corner);
    }

    // 2) Верхняя грань до начала top-right arc.
    if top_r > 0.0 {
        pts.push(Pos2::new(rect.right() - top_r, rect.top()));
        let cx = rect.right() - top_r;
        let cy = rect.top() + top_r;
        for i in 1..=CORNER_SEGMENTS {
            let t = i as f32 / CORNER_SEGMENTS as f32;
            let a = -PI * 0.5 + t * PI * 0.5;
            pts.push(Pos2::new(cx + top_r * a.cos(), cy + top_r * a.sin()));
        }
    } else {
        pts.push(Pos2::new(rect.right(), rect.top()));
    }

    // 3) Правая грань до начала bot-right arc.
    if bot_r > 0.0 {
        pts.push(Pos2::new(rect.right(), rect.bottom() - bot_r));
        let cx = rect.right() - bot_r;
        let cy = rect.bottom() - bot_r;
        for i in 1..=CORNER_SEGMENTS {
            let t = i as f32 / CORNER_SEGMENTS as f32;
            let a = t * PI * 0.5;
            pts.push(Pos2::new(cx + bot_r * a.cos(), cy + bot_r * a.sin()));
        }
    } else {
        pts.push(Pos2::new(rect.right(), rect.bottom()));
    }

    // 4) Нижняя грань до нижнего угла диагонали.
    let bl_corner = Pos2::new(rect.left(), rect.bottom());
    if left_r > 0.0 && skew > 0.0 {
        // Точка на нижней грани в `left_r` от угла.
        let p_bot = Pos2::new(bl_corner.x + left_r, bl_corner.y);
        // Точка на диагонали в `left_r` от угла (вверх по диагонали) —
        // направление противоположно (diag_dx, diag_dy).
        let p_diag = Pos2::new(
            bl_corner.x - left_r * diag_dx,
            bl_corner.y - left_r * diag_dy,
        );
        pts.push(p_bot);
        for i in 1..=DIAG_CORNER_SEGMENTS {
            let t = i as f32 / (DIAG_CORNER_SEGMENTS + 1) as f32;
            pts.push(quad_bezier(p_bot, bl_corner, p_diag, t));
        }
        pts.push(p_diag);
    } else {
        pts.push(bl_corner);
    }

    // (замыкание через диагональ — обратно к первой точке — неявно)
}

/// `true`, если точка `p` внутри трапеции со скосом слева.
///
/// Скруглённые правые углы дают ~5 px «избыточной» зоны в углу — это
/// приемлемо: клики в углу форгивно засчитываются как попадание.
#[must_use]
pub fn point_in_trapezoid(p: Pos2, rect: Rect, skew: f32) -> bool {
    if p.y < rect.top() || p.y > rect.bottom() {
        return false;
    }
    if p.x > rect.right() {
        return false;
    }
    let h = rect.height();
    if h <= 0.0 {
        return false;
    }
    let t = (p.y - rect.top()) / h;
    let x_left = rect.left() + skew * (1.0 - t);
    p.x >= x_left
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, Rect, Vec2};

    fn r() -> Rect {
        Rect::from_min_size(Pos2::new(100.0, 10.0), Vec2::new(80.0, 24.0))
    }

    #[test]
    fn zero_skew_matches_rect_contains() {
        let rect = r();
        for &p in &[
            Pos2::new(100.0, 10.0),
            Pos2::new(180.0, 34.0),
            Pos2::new(140.0, 22.0),
            Pos2::new(99.9, 22.0),
            Pos2::new(180.1, 22.0),
            Pos2::new(140.0, 9.9),
            Pos2::new(140.0, 34.01),
        ] {
            assert_eq!(point_in_trapezoid(p, rect, 0.0), rect.contains(p));
        }
    }

    #[test]
    fn diagonal_edge_is_linear() {
        let rect = r();
        // y=22 → t=0.5, x_left = 100 + 14*0.5 = 107.
        assert!(!point_in_trapezoid(Pos2::new(106.9, 22.0), rect, 14.0));
        assert!(point_in_trapezoid(Pos2::new(107.1, 22.0), rect, 14.0));
    }

    #[test]
    fn hole_of_diagonal_is_excluded() {
        let rect = r();
        assert!(!point_in_trapezoid(Pos2::new(100.5, 10.5), rect, 14.0));
        assert!(point_in_trapezoid(Pos2::new(100.5, 33.5), rect, 14.0));
    }

    #[test]
    fn perimeter_without_rounding_is_four_points() {
        let rect = r();
        let pts = trapezoid_perimeter(rect, 14.0, 0.0, 0.0, 0.0);
        assert_eq!(pts.len(), 4);
        assert!((pts[0].x - (rect.left() + 14.0)).abs() < 1e-4);
        assert!((pts[0].y - rect.top()).abs() < 1e-4);
        assert!((pts.last().unwrap().x - rect.left()).abs() < 1e-4);
        assert!((pts.last().unwrap().y - rect.bottom()).abs() < 1e-4);
    }

    #[test]
    fn perimeter_with_all_rounding_stays_in_rect() {
        let rect = r();
        let pts = trapezoid_perimeter(rect, 14.0, 3.0, 6.0, 4.0);
        for p in &pts {
            assert!(p.x >= rect.left() - 0.01);
            assert!(p.x <= rect.right() + 0.01);
            assert!(p.y >= rect.top() - 0.01);
            assert!(p.y <= rect.bottom() + 0.01);
        }
    }

    #[test]
    fn perimeter_clamps_giant_radius() {
        let rect = r();
        let pts = trapezoid_perimeter(rect, 14.0, 999.0, 999.0, 999.0);
        for p in &pts {
            assert!(p.x >= rect.left() - 0.01);
            assert!(p.x <= rect.right() + 0.01);
            assert!(p.y >= rect.top() - 0.01);
            assert!(p.y <= rect.bottom() + 0.01);
        }
    }

    #[test]
    fn perimeter_of_non_finite_input_is_empty_and_does_not_panic() {
        let mut buf = Vec::new();
        trapezoid_perimeter_into(&mut buf, r(), f32::NAN, 1.0, 1.0, 1.0);
        assert!(buf.is_empty());
        trapezoid_perimeter_into(&mut buf, r(), 14.0, f32::NAN, f32::INFINITY, -3.0);
        assert!(buf.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
    }

    #[test]
    fn perimeter_into_reuses_buffer_without_growth() {
        let mut buf = Vec::with_capacity(PERIMETER_CAPACITY);
        let cap = buf.capacity();
        trapezoid_perimeter_into(&mut buf, r(), 14.0, 3.0, 6.0, 4.0);
        assert!(buf.len() <= PERIMETER_CAPACITY);
        assert_eq!(buf.capacity(), cap);
    }

    #[test]
    fn left_corner_rounding_softens_top_left() {
        let rect = r();
        let sharp = trapezoid_perimeter(rect, 14.0, 0.0, 0.0, 0.0);
        let round = trapezoid_perimeter(rect, 14.0, 3.0, 0.0, 0.0);
        // Округлённый периметр длиннее — bezier добавляет промежуточные точки.
        assert!(round.len() > sharp.len());
        // В округлённом первая точка — на диагонали (X < left+skew, Y > top).
        assert!(round[0].x < rect.left() + 14.0);
        assert!(round[0].y > rect.top());
    }
}
