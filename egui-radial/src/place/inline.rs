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

use crate::engine::a11y::PanelRole;
use crate::orbit::Orbit;

use super::{panel, place_square};

impl Orbit<'_> {
    /// Панель в потоке `ui`: квадрат по [`super::Size`] и `align` в доступной
    /// области выделяется (`allocate_rect`), панель рисуется в нём.
    /// `Id` экземпляра — `ui.scope_id().with_salt(IdSalt::new(id))`.
    pub fn show<A: Clone>(
        self,
        ui: &mut Ui,
        radial: &Radial<'_, A>,
        state: &mut RadialState,
    ) -> RadialOutput<A> {
        let instance = ui.scope_id().with_salt(self.salt);
        let avail = ui.available_rect_before_wrap();
        let d = self.size.diameter(avail.size());
        let square = place_square(avail, d, self.align);
        let _ = ui.allocate_rect(square, Sense::hover());
        panel(
            &self,
            ui,
            instance,
            square,
            PanelRole::Navigation,
            radial,
            state,
        )
    }

    /// Панель в прямоугольнике `rect` поверх содержимого того же `ui`:
    /// **ничего не выделяет** (только рисование и `interact` узлов), курсор и
    /// `min_rect` не меняются. Квадрат — по [`super::Size`] от размера `rect`
    /// и `align` внутри него.
    pub fn show_in<A: Clone>(
        self,
        ui: &mut Ui,
        rect: Rect,
        radial: &Radial<'_, A>,
        state: &mut RadialState,
    ) -> RadialOutput<A> {
        let instance = ui.scope_id().with_salt(self.salt);
        let d = self.size.diameter(rect.size());
        let square = place_square(rect, d, self.align);
        panel(
            &self,
            ui,
            instance,
            square,
            PanelRole::Navigation,
            radial,
            state,
        )
    }
}
