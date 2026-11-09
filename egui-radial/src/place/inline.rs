//! Встроенные размещения (спека §6): `show` — в потоке `Ui` с выделением
//! квадрата, `show_in` — в заданном прямоугольнике без выделения.
//!
//! Оба работают в слое `ui`: выделенный квадрат (`Sense::hover`) мир того же
//! слоя не блокирует (спайк, `allocated_square_in_same_layer_does_not_block_canvas`),
//! пустое место панели виджетов не создаёт, клики и тяга уходят виджетам
//! под панелью.

use egui::{Rect, Sense, Ui};

use crate::RadialOutput;
use crate::model::Radial;
use crate::state::RadialState;
use crate::view::View;

use super::{Place, panel, place_square};

/// Панель в потоке `ui` (`Orbit::show`): квадрат по [`super::Size`] и `align`
/// в доступной области выделяется (`allocate_rect`), панель рисуется в нём.
pub(crate) fn show<'a, V: View<'a>, A: Clone>(
    v: &V,
    ui: &mut Ui,
    radial: &Radial<'_, A>,
    state: &mut RadialState,
) -> RadialOutput<A> {
    let core = v.core();
    let instance = ui.scope_id().with_salt(core.salt);
    let _ = super::session_enter(ui.ctx(), instance, core.session);
    let avail = ui.available_rect_before_wrap();
    let d = core.size.diameter(avail.size());
    let square = place_square(avail, d, core.align);
    let _ = ui.allocate_rect(square, Sense::hover());
    let place = Place::inline(core, square, window_in_layer(ui));
    panel(core, v.opts(), ui, instance, &place, radial, state).0
}

/// Панель в прямоугольнике `rect` поверх содержимого того же `ui`
/// (`Orbit::show_in`): ничего не выделяет.
pub(crate) fn show_in<'a, V: View<'a>, A: Clone>(
    v: &V,
    ui: &mut Ui,
    rect: Rect,
    radial: &Radial<'_, A>,
    state: &mut RadialState,
) -> RadialOutput<A> {
    let core = v.core();
    let instance = ui.scope_id().with_salt(core.salt);
    let _ = super::session_enter(ui.ctx(), instance, core.session);
    let d = core.size.diameter(rect.size());
    let square = place_square(rect, d, core.align);
    let place = Place {
        area: if rect.is_finite() && rect.is_positive() {
            rect
        } else {
            square
        },
        ..Place::inline(core, square, window_in_layer(ui))
    };
    panel(core, v.opts(), ui, instance, &place, radial, state).0
}

/// Окно (`content_rect`) в координатах слоя `ui` — рамка списка детей
/// класса `Tiny` задаётся в координатах панели (A8); недопустимое
/// преобразование слоя — окно как есть (ввод панель всё равно отклонит).
fn window_in_layer(ui: &Ui) -> Rect {
    let screen = ui.ctx().content_rect();
    match ui.ctx().layer_transform_to_global(ui.layer_id()) {
        Some(t) if crate::engine::input::valid_transform(t) => t.inverse() * screen,
        _ => screen,
    }
}
