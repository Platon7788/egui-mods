//! Всплывающие элементы: goto, xrefs, закладки, copy-as, контекстное
//! меню. TODO(Task 9).

use crate::config::ListingConfig;
use crate::events::ListingEvents;
use crate::source::ListingSource;
use crate::state::ListingState;
use crate::theme::ListingTheme;
use crate::widget::Geometry;
use egui::{Id, Response, Ui};

#[allow(clippy::too_many_arguments)]
pub(crate) fn show_popups(
    _ui: &mut Ui,
    _id: Id,
    _g: &Geometry,
    _source: &dyn ListingSource,
    _cfg: &ListingConfig,
    _theme: &ListingTheme,
    _state: &mut ListingState,
    _events: &mut ListingEvents,
) {
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn context_menu(
    _ui: &mut Ui,
    _base: &Response,
    _g: &Geometry,
    _source: &dyn ListingSource,
    _cfg: &ListingConfig,
    _theme: &ListingTheme,
    _state: &mut ListingState,
    _events: &mut ListingEvents,
) {
}
