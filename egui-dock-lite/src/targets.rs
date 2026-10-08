//! Геометрия целей сброса: «компас» над группой и кнопки у краёв области.
//!
//! Функции публичны — по ним приложение (и тесты) знают, куда навести
//! курсор, чтобы попасть в цель; док использует те же прямоугольники для
//! отрисовки и hit-test.

use egui::{Pos2, Rect, Vec2};

use crate::types::DropZone;

/// Отступ кнопок у краёв области от края, px.
const EDGE_MARGIN: f32 = 6.0;

/// Кнопки «компаса» над группой `group`: центр и четыре стороны вокруг
/// него. `size` — сторона кнопки; в маленькой группе кнопки уменьшаются,
/// чтобы компас помещался. Область меньше 28 px или неконечная скрывает
/// цели (`Rect::NOTHING`): рисование и hit-test используют один результат.
#[must_use]
pub fn compass(group: Rect, size: f32) -> [(DropZone, Rect); 5] {
    if !group.is_finite() || group.width().min(group.height()) < 28.0 {
        return DropZone::ALL.map(|z| (z, Rect::NOTHING));
    }
    let fit = group.width().min(group.height()) / 3.5;
    let s = egui_mods_core::sanitize::clamp_or(size, 8.0, fit.max(8.0), 30.0_f32.min(fit));
    let step = s + (s * 0.15).round();
    let c = group.center();
    let at = |dx: f32, dy: f32| Rect::from_center_size(c + Vec2::new(dx, dy), Vec2::splat(s));
    [
        (DropZone::Center, at(0.0, 0.0)),
        (DropZone::Left, at(-step, 0.0)),
        (DropZone::Right, at(step, 0.0)),
        (DropZone::Top, at(0.0, -step)),
        (DropZone::Bottom, at(0.0, step)),
    ]
}

/// Кнопки у середин краёв всей области: сброс сюда кладёт панель сплитом
/// над корнем дерева (у края всей области).
#[must_use]
pub fn edge_buttons(area: Rect, size: f32) -> [(DropZone, Rect); 4] {
    if !area.is_finite() || area.width().min(area.height()) < 28.0 {
        return [
            DropZone::Left,
            DropZone::Right,
            DropZone::Top,
            DropZone::Bottom,
        ]
        .map(|z| (z, Rect::NOTHING));
    }
    let fit = area.width().min(area.height()) - 2.0 * EDGE_MARGIN;
    let s = egui_mods_core::sanitize::clamp_or(size, 8.0, fit, 30.0_f32.min(fit));
    let h = s * 0.5 + EDGE_MARGIN;
    let c = area.center();
    let at = |p: Pos2| Rect::from_center_size(p, Vec2::splat(s));
    [
        (DropZone::Left, at(Pos2::new(area.left() + h, c.y))),
        (DropZone::Right, at(Pos2::new(area.right() - h, c.y))),
        (DropZone::Top, at(Pos2::new(c.x, area.top() + h))),
        (DropZone::Bottom, at(Pos2::new(c.x, area.bottom() - h))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compass_buttons_do_not_overlap_and_fit_small_groups() {
        let g = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
        let c = compass(g, 30.0);
        for (i, (_, a)) in c.iter().enumerate() {
            assert!(g.contains_rect(*a));
            for (_, b) in &c[i + 1..] {
                assert!(!a.intersects(*b));
            }
        }
        let small = Rect::from_min_size(Pos2::ZERO, Vec2::new(60.0, 60.0));
        for (_, r) in compass(small, 30.0) {
            assert!(small.contains_rect(r), "{r:?}");
        }
    }
}
