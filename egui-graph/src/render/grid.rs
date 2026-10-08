//! Фон холста: точки или линии сетки одним `Mesh`.

use std::sync::Arc;

use egui::{Pos2, Rect, Shape, Vec2};

use super::PaintCtx;
use super::edges::with_alpha;
use crate::config::GridStyle;
use crate::state::GraphState;

pub(crate) fn paint_grid(ctx: &PaintCtx<'_>, state: &mut GraphState) {
    let style = ctx.cfg.grid;
    if style == GridStyle::None {
        return;
    }
    let step_g = ctx.cfg.grid_step.max(1.0);
    let mut step = step_g * ctx.zoom;
    // Guard: `Camera::zoom` — публичное поле, пользователь может выставить
    // `0.0` или `NaN` в обход `set()`. Без этой проверки цикл ниже вечно
    // умножает `step` на 2, вешая рендер-поток.
    if !step.is_finite() || step <= 0.0 {
        return;
    }
    // Слишком частая сетка — укрупняем шаг ×2, пока не станет ≥ 14 px:
    // иначе десятки тысяч почти невидимых квадов на кадр.
    while step < 14.0 {
        step *= 2.0;
    }
    let fade = ((step - 14.0) / 14.0).clamp(0.0, 1.0);
    if fade < 0.1 {
        return;
    }
    let base = ctx.theme.grid;
    let color = with_alpha(
        base,
        (f32::from(base.to_srgba_unmultiplied()[3]) * fade) as u8,
    );
    let canvas = ctx.canvas;
    let origin = canvas.min + ctx.offset;
    // Даже при большом offset начало не дальше одного шага от viewport:
    // origin + floor(..)*step теряло точность и создавало лишние тысячи клеток.
    let start_x = canvas.min.x - (canvas.min.x - origin.x).rem_euclid(step);
    let start_y = canvas.min.y - (canvas.min.y - origin.y).rem_euclid(step);
    let mesh = Arc::make_mut(&mut state.scratch.grid_mesh);
    mesh.clear();
    match style {
        GridStyle::Dots => {
            let r = 1.0;
            let mut y = start_y;
            while y <= canvas.max.y {
                let mut x = start_x;
                while x <= canvas.max.x {
                    mesh.add_colored_rect(
                        Rect::from_center_size(Pos2::new(x, y), Vec2::splat(r * 2.0)),
                        color,
                    );
                    x += step;
                }
                y += step;
            }
        }
        GridStyle::Lines => {
            let mut x = start_x;
            while x <= canvas.max.x {
                mesh.add_colored_rect(
                    Rect::from_min_max(
                        Pos2::new(x, canvas.min.y),
                        Pos2::new(x + 1.0, canvas.max.y),
                    ),
                    color,
                );
                x += step;
            }
            let mut y = start_y;
            while y <= canvas.max.y {
                mesh.add_colored_rect(
                    Rect::from_min_max(
                        Pos2::new(canvas.min.x, y),
                        Pos2::new(canvas.max.x, y + 1.0),
                    ),
                    color,
                );
                y += step;
            }
        }
        GridStyle::None => {}
    }
    if !mesh.is_empty() {
        ctx.painter
            .add(Shape::Mesh(state.scratch.grid_mesh.clone()));
    }
}
