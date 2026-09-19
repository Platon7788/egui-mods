//! Инлайн-редактор комментария / имени символа. TODO(Task 10).

use crate::events::ListingEvents;
use crate::state::ListingState;
use crate::theme::ListingTheme;
use crate::widget::Geometry;
use egui::{Id, Ui};

pub(crate) fn show_editor(
    _ui: &mut Ui,
    _id: Id,
    _g: &Geometry,
    _scroll_y: f32,
    _theme: &ListingTheme,
    _state: &mut ListingState,
    _events: &mut ListingEvents,
) {
}
