//! Общие фикстуры тестов: прежний («классический») вид ленты.
#![allow(dead_code)]

use egui::{Color32, FontId};
use egui_tabs::{AccentLine, TabControlConfig, TabFill, TabTheme};

/// Прежний вид `TabControlConfig::classic()` — только фикстура пиксельных
/// тестов, в библиотеке пресета нет.
pub fn classic_cfg() -> TabControlConfig {
    TabControlConfig {
        tab_height: 24.0,
        skew_px: 18.0,
        overlap_px: 6.0,
        top_corner_radius: 6.0,
        bot_corner_radius: 4.0,
        left_corner_radius: 3.0,
        fill: TabFill::Colored,
        accent_line: AccentLine::Underline,
        strip_padding_top: 0.0,
        edge_feather: 1.0,
        title_font: FontId::proportional(13.0),
        // Тесты тянут вкладки; в библиотеке перетаскивание — opt-in.
        drag_reorder: true,
        ..TabControlConfig::default()
    }
}

/// Прежняя тема `TabTheme::classic()`: лента `gray(20)`, шов выключен.
pub fn classic_theme() -> TabTheme {
    TabTheme {
        strip_bg: Color32::from_gray(20),
        seam: Color32::TRANSPARENT,
        ..TabTheme::default()
    }
}
