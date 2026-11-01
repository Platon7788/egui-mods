//! Слой панели над миром (спека §6, `docs/RADIAL-SPIKE.md` К1–К3): общая
//! механика `show_hud` и `show_popup`.
//!
//! - Панель рисуется в корневом `Ui` своего `LayerId` без `Area`
//!   (`Ui::new(.., UiBuilder::new().layer_id(..).max_rect(content_rect))`):
//!   в нём **ничего не выделяется**, `min_rect` остаётся пустым, узлы — только
//!   `interact` и `painter`, поэтому пустое место пропускает клики, тягу и
//!   колесо миру (К2).
//! - Каждый показанный кадр слой вносится в `Areas::order` через
//!   `set_state` (иначе он рисуется поверх всего, а попадание получает под
//!   всем, К3): порядки отрисовки и попадания совпадают.
//! - Прямоугольник состояния — нарисованное **под указателем** (узел, хаб,
//!   чип, подложка) либо, когда под указателем ничего нет, прямоугольник
//!   **нулевого размера в центре квадрата** (под хабом): так
//!   `ctx.is_pointer_over_egui()` и `egui_wants_pointer_input()` истинны над
//!   узлами и ложны над пустым местом (К1). Заглушка лежит внутри панели, а
//!   не за экраном: иначе она раздувала бы `ctx.globally_used_rect()` (у
//!   `Order::Middle`). `interactable: false` для «пустого» состояния нельзя:
//!   такой слой выпадает из хит-теста целиком.

use egui::{Align2, AreaState, Context, LayerId, Pos2, Rect, Ui, UiBuilder, Vec2};
use egui_mods_core::sanitize::finite_or;

/// Корневой `Ui` слоя `layer` на всю `content_rect` (ничего не выделяет).
pub(crate) fn layer_ui(ctx: &Context, layer: LayerId) -> Ui {
    Ui::new(
        ctx.clone(),
        layer.id.with("egui-radial.layer"),
        UiBuilder::new()
            .layer_id(layer)
            .max_rect(ctx.content_rect()),
    )
}

/// Внести слой в порядок `Areas` с прямоугольником `hot` (нарисованное под
/// указателем) или точкой в центре квадрата панели `square`.
pub(crate) fn set_state(ctx: &Context, layer: LayerId, hot: Option<Rect>, square: Rect) {
    let r = hot.unwrap_or_else(|| Rect::from_min_size(square.center(), Vec2::ZERO));
    ctx.memory_mut(|m| {
        m.areas_mut().set_state(
            layer,
            AreaState {
                pivot_pos: Some(r.min),
                pivot: Align2::LEFT_TOP,
                size: Some(r.size()),
                interactable: true,
                last_became_visible_at: None,
            },
        );
    });
}

/// Центр квадрата стороны `d`, прижатый так, чтобы квадрат целиком лежал в
/// `bounds`; больше `bounds` — по центру `bounds` (по каждой оси отдельно).
/// Не конечный `center` заменяется центром `bounds`.
#[must_use]
pub(crate) fn clamp_center(center: Pos2, d: f32, bounds: Rect) -> Pos2 {
    let mid = bounds.center();
    let axis = |v: f32, lo: f32, hi: f32, m: f32| {
        let v = finite_or(v, m);
        let (lo, hi) = (lo + d * 0.5, hi - d * 0.5);
        if lo > hi { m } else { v.clamp(lo, hi) }
    };
    Pos2::new(
        axis(center.x, bounds.min.x, bounds.max.x, mid.x),
        axis(center.y, bounds.min.y, bounds.max.y, mid.y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn clamp_center_keeps_whole_square_inside() {
        let b = Rect::from_min_max(pos2(0.0, 0.0), pos2(600.0, 400.0));
        assert_eq!(clamp_center(pos2(10.0, 10.0), 100.0, b), pos2(50.0, 50.0));
        assert_eq!(
            clamp_center(pos2(590.0, 399.0), 100.0, b),
            pos2(550.0, 350.0)
        );
        assert_eq!(
            clamp_center(pos2(300.0, 200.0), 100.0, b),
            pos2(300.0, 200.0)
        );
        // Больше границ по оси — по центру этой оси.
        assert_eq!(clamp_center(pos2(10.0, 10.0), 500.0, b), pos2(250.0, 200.0));
        assert_eq!(
            clamp_center(pos2(f32::NAN, f32::INFINITY), 100.0, b),
            pos2(300.0, 200.0)
        );
    }
}
