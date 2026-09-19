//! Отрисовка xref-стрелок в margin. TODO(Task 8).

use crate::config::ListingConfig;
use crate::theme::ListingTheme;
use crate::types::JumpArrow;
use crate::widget::Geometry;

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_arrows(
    _painter: &egui::Painter,
    _g: &Geometry,
    _scroll_y: f32,
    _arrows: &[JumpArrow],
    _lanes: &[u8],
    _cursor_line: Option<usize>,
    _theme: &ListingTheme,
    _cfg: &ListingConfig,
) {
}
