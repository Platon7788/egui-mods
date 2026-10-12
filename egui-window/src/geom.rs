//! Геометрия без egui-состояния: кламп размера и позиции под экран,
//! нормализация лимитов билдера.

use egui::{Pos2, Rect, Vec2};
use egui_mods_core::sanitize::is_positive_size;

use crate::{KEEP_VISIBLE, MIN_BODY_H, TITLE_H, VIEWPORT_MARGIN};

pub(crate) fn clamp_size(mut size: Vec2, min: Vec2, max: Option<Vec2>) -> Vec2 {
    size.x = size.x.max(min.x);
    size.y = size.y.max(min.y);
    if let Some(m) = max {
        size.x = size.x.min(m.x);
        size.y = size.y.min(m.y);
    }
    size
}

/// Лимиты билдера в рабочем виде: `min` конечен, не меньше нуля по X и
/// не ниже полосы заголовка + [`MIN_BODY_H`] по Y; `max` не меньше `min`,
/// NaN в `max` — «без ограничения». Порядок вызовов `.min_size`/`.max_size`
/// не важен — нормализация идёт при `show`.
pub(crate) fn sanitize_limits(
    min: Vec2,
    max: Option<Vec2>,
    fallback_min: Vec2,
) -> (Vec2, Option<Vec2>) {
    let min = if min.x.is_finite() && min.y.is_finite() {
        min
    } else {
        fallback_min
    };
    let min = Vec2::new(min.x.max(0.0), min.y.max(TITLE_H + MIN_BODY_H));
    let axis = |m: f32, lo: f32| if m.is_nan() { f32::INFINITY } else { m.max(lo) };
    let max = max.map(|m| Vec2::new(axis(m.x, min.x), axis(m.y, min.y)));
    (min, max)
}

/// Конечный положительный размер или `fallback`.
pub(crate) fn sanitize_size(size: Vec2, fallback: Vec2) -> Vec2 {
    if is_positive_size(size) {
        size
    } else {
        fallback
    }
}

/// Наибольший размер окна, который помещается в `bounds` (минус margin).
/// Не меньше полосы заголовка — даже на нулевом экране.
pub(crate) fn max_visible(bounds: Rect) -> Vec2 {
    Vec2::new(
        (bounds.width() - VIEWPORT_MARGIN * 2.0).max(TITLE_H),
        (bounds.height() - VIEWPORT_MARGIN * 2.0).max(TITLE_H),
    )
}

pub(crate) fn fit_to_viewport(size: Vec2, bounds: Rect) -> Vec2 {
    size.min(max_visible(bounds))
}

/// Позиция окна ширины `width` под `bounds`: сверху — не выше края, снизу —
/// title bar целиком на экране, слева/справа — на экране остаётся не
/// меньше [`KEEP_VISIBLE`] px заголовка (или всё окно, если оно уже).
pub(crate) fn clamp_pos(mut pos: Pos2, width: f32, bounds: Rect) -> Pos2 {
    let keep = KEEP_VISIBLE.min(width);
    let right = bounds.right() - VIEWPORT_MARGIN;
    let bottom = bounds.bottom() - VIEWPORT_MARGIN;
    let left = bounds.left() + VIEWPORT_MARGIN;
    let top = bounds.top() + VIEWPORT_MARGIN;
    // Сначала бинды с защитой `min <= max` (на экране уже `keep` бинды
    // иначе перекрещиваются), потом кламп. `max`/`min` вместо `clamp`:
    // NaN из повреждённого состояния не паникует, а прижимается к краю.
    let x_max = right - keep;
    let x_min = (left - width + keep).min(x_max);
    let y_max = bottom - TITLE_H;
    let y_min = top.min(y_max);
    pos.x = pos.x.max(x_min).min(x_max);
    pos.y = pos.y.max(y_min).min(y_max);
    pos
}

/// Позиция окна `size` целиком внутри `bounds` (минус margin). Размер уже
/// ужат под область; `max`/`min` вместо `clamp` — NaN не паникует.
pub(crate) fn fit_pos_inside(mut pos: Pos2, size: Vec2, bounds: Rect) -> Pos2 {
    let left = bounds.left() + VIEWPORT_MARGIN;
    let top = bounds.top() + VIEWPORT_MARGIN;
    pos.x = pos
        .x
        .min(bounds.right() - VIEWPORT_MARGIN - size.x)
        .max(left);
    pos.y = pos
        .y
        .min(bounds.bottom() - VIEWPORT_MARGIN - size.y)
        .max(top);
    pos
}

/// Прямоугольник окна «во весь экран»: всё `bounds` минус margin.
pub(crate) fn maximized_rect(bounds: Rect) -> Rect {
    Rect::from_min_size(
        bounds.min + Vec2::splat(VIEWPORT_MARGIN),
        max_visible(bounds),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_size_respects_min_and_max() {
        let min = Vec2::new(100.0, 80.0);
        assert_eq!(clamp_size(Vec2::splat(10.0), min, None), min);
        let s = clamp_size(Vec2::splat(9999.0), min, Some(Vec2::new(400.0, 300.0)));
        assert_eq!(s, Vec2::new(400.0, 300.0));
    }

    #[test]
    fn clamp_pos_keeps_title_bar_grab_zone_visible() {
        let vp = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let p = clamp_pos(Pos2::new(10_000.0, 10_000.0), 200.0, vp);
        assert!(vp.right() - p.x >= KEEP_VISIBLE, "{p:?}");
        assert!(p.y + TITLE_H <= vp.bottom(), "{p:?}");
        let p = clamp_pos(Pos2::new(-10_000.0, 50.0), 200.0, vp);
        assert!(p.x + 200.0 - vp.left() >= KEEP_VISIBLE, "{p:?}");
    }

    #[test]
    fn clamp_on_zero_screen_is_finite_and_nonpanicking() {
        let p = clamp_pos(Pos2::new(f32::NAN, 5.0), 300.0, Rect::ZERO);
        assert!(p.x.is_finite() && p.y.is_finite(), "{p:?}");
        let s = fit_to_viewport(Vec2::splat(300.0), Rect::ZERO);
        assert!(s.x >= TITLE_H && s.y >= TITLE_H, "{s:?}");
    }

    #[test]
    fn limits_are_normalized_whatever_the_input() {
        let fb = Vec2::new(180.0, 66.0);
        // Перевёрнутые: max < min — max подтягивается к min.
        let (min, max) = sanitize_limits(Vec2::new(300.0, 200.0), Some(Vec2::new(100.0, 50.0)), fb);
        assert_eq!(max, Some(min));
        // Отрицательный и ниже заголовка.
        let (min, _) = sanitize_limits(Vec2::new(-5.0, 3.0), None, fb);
        assert_eq!(min, Vec2::new(0.0, TITLE_H + MIN_BODY_H));
        // Неконечный min — fallback, NaN в max — без ограничения.
        let (min, max) = sanitize_limits(
            Vec2::new(f32::NAN, 1.0),
            Some(Vec2::new(f32::NAN, 500.0)),
            fb,
        );
        assert_eq!(min, fb);
        assert_eq!(max, Some(Vec2::new(f32::INFINITY, 500.0)));
        assert_eq!(sanitize_size(Vec2::new(-1.0, 5.0), fb), fb);
    }
}
