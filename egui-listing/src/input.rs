//! Ввод: мышь (клики, drag char-selection, hover-подсветка) и клавиатура
//! (навигация, шорткаты `KeyMap`). Переходы и история — здесь же.

use crate::config::ListingConfig;
use crate::events::ListingEvents;
use crate::history::Anchor;
use crate::keymap::KeyMap;
use crate::source::ListingSource;
use crate::state::ListingState;
use crate::theme::ListingTheme;
use crate::widget::Geometry;
use egui::{Id, Response, Ui};

/// Перейти к строке: курсор, одиночное выделение, прокрутка так, чтобы
/// строка оказалась в верхней трети окна (как в IDA). `push_history` —
/// запомнить текущую позицию в истории.
pub(crate) fn navigate_to_line(
    state: &mut ListingState,
    line: usize,
    address: Option<u64>,
    rows_fitting: f32,
    push_history: bool,
) {
    if push_history && let Some(cur) = state.cursor_address() {
        let offset = state
            .cursor_line()
            .map_or(0, |l| (l as f32 - state.scroll_row).max(0.0) as usize);
        state.history.push(Anchor {
            address: cur,
            viewport_offset: offset,
        });
    }
    state.set_cursor(line, address);
    state.selection.single(line);
    state.char_sel = None;
    let third = (rows_fitting / 3.0).floor();
    state.scroll_row = (line as f32 - third).max(0.0);
}

/// Мышь: TODO(Task 7).
#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_pointer(
    _ui: &mut Ui,
    _id: Id,
    _g: &Geometry,
    _base: &Response,
    _source: &dyn ListingSource,
    _cfg: &ListingConfig,
    _theme: &ListingTheme,
    _state: &mut ListingState,
    _events: &mut ListingEvents,
    _scroll_y: f32,
    _n: usize,
    _max_scroll_row: f32,
) {
}

/// Клавиатура: TODO(Task 7).
#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_keyboard(
    _ui: &mut Ui,
    _id: Id,
    _g: &Geometry,
    _source: &dyn ListingSource,
    _cfg: &ListingConfig,
    _theme: &ListingTheme,
    _keymap: &KeyMap,
    _state: &mut ListingState,
    _events: &mut ListingEvents,
    _n: usize,
    _max_scroll_row: f32,
) {
}
