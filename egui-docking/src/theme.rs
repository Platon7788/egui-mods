//! Цветовая тема дока.

use egui::Color32;
use egui_tabs::TabTheme;
use egui_window::WindowTheme;

/// Все цвета дока: собственные (фон, разделители, фокус, цели сброса,
/// превью) и вложенные темы лент вкладок и плавающих окон.
///
/// Пресеты — [`Self::dark`] (он же `Default`) и [`Self::light`]; маппинг
/// палитры тем workspace — мост `egui_theme_kit::widgets::dock_theme`
/// (фича `dock`).
///
/// Поля публичны: меняйте нужные через `..DockTheme::dark()`. Структура не
/// `#[non_exhaustive]` ради этой идиомы — новые цвета будут добавляться
/// **только** с значением по умолчанию, равным прежнему внешнему виду.
#[derive(Clone, Debug)]
pub struct DockTheme {
    /// Фон области дока (виден в пустом доке и в зазорах).
    pub bg: Color32,
    /// Фон тела панели под лентой вкладок.
    pub content_bg: Color32,
    /// Разделитель сплита в покое.
    pub splitter: Color32,
    /// Разделитель под курсором.
    pub splitter_hover: Color32,
    /// Разделитель, который тянут.
    pub splitter_active: Color32,
    /// Полоса фокуса над лентой группы в фокусе (`TRANSPARENT` — нет; по
    /// умолчанию нет: фокус виден по линии-акценту активной вкладки, см.
    /// [`Self::unfocused_accent_alpha`]).
    pub focus: Color32,
    /// Множитель непрозрачности линии-акцента активной вкладки в группах
    /// **без** фокуса (`1` — не гасить). Пока фокуса в доке нет вовсе,
    /// линии не гасятся.
    pub unfocused_accent_alpha: f32,
    /// Заливка превью места сброса.
    pub drop_preview_fill: Color32,
    /// Обводка превью места сброса.
    pub drop_preview_stroke: Color32,
    /// Фон кнопки цели сброса.
    pub target_bg: Color32,
    /// Фон кнопки цели под курсором.
    pub target_hover_bg: Color32,
    /// Рамка кнопки цели.
    pub target_border: Color32,
    /// Глиф кнопки цели (схема «куда ляжет панель»).
    pub target_glyph: Color32,
    /// Текст пустого дока.
    pub empty_text: Color32,
    /// Тема лент вкладок групп.
    pub tabs: TabTheme,
    /// Тема плавающих окон.
    pub window: WindowTheme,
}

impl Default for DockTheme {
    fn default() -> Self {
        Self::dark()
    }
}

impl DockTheme {
    /// Тёмный пресет (под `TabTheme::default` и `egui::Visuals::dark`).
    #[must_use]
    pub fn dark() -> Self {
        let accent = Color32::from_rgb(88, 156, 240);
        let tabs = TabTheme::default();
        Self {
            bg: Color32::from_gray(20),
            // Единый источник: тело панели = заливка активной вкладки.
            content_bg: tabs.active_bg,
            splitter: Color32::from_gray(40),
            splitter_hover: Color32::from_gray(90),
            splitter_active: accent,
            focus: Color32::TRANSPARENT,
            unfocused_accent_alpha: 0.45,
            drop_preview_fill: Color32::from_rgba_unmultiplied(88, 156, 240, 56),
            drop_preview_stroke: accent,
            target_bg: Color32::from_gray(36),
            target_hover_bg: Color32::from_rgb(52, 84, 128),
            target_border: Color32::from_gray(90),
            target_glyph: Color32::from_gray(200),
            empty_text: Color32::from_gray(150),
            tabs,
            window: WindowTheme::DEFAULT,
        }
    }

    /// Светлый пресет (под `egui::Visuals::light`). Лента вкладок —
    /// светлая версия `TabTheme::default`.
    #[must_use]
    pub fn light() -> Self {
        let accent = Color32::from_rgb(40, 110, 200);
        let mut tabs = TabTheme::default();
        tabs.strip_bg = Color32::from_gray(228);
        tabs.active_bg = Color32::from_gray(248);
        tabs.inactive_bg = Color32::from_gray(238);
        tabs.seam = Color32::from_black_alpha(26);
        tabs.tab_bg = Color32::from_gray(245);
        tabs.tab_bg_hover = Color32::from_gray(225);
        tabs.separator = Color32::from_gray(200);
        tabs.text = Color32::from_gray(20);
        tabs.text_muted = Color32::from_gray(80);
        tabs.accent = accent;
        tabs.tab_shadow = Color32::from_black_alpha(35);
        tabs.tag_fill = Color32::from_white_alpha(110);
        tabs.tag_text = Color32::from_gray(20);
        tabs.inactive_darken = 0.15;
        tabs.preview_bg = Color32::from_gray(250);
        tabs.preview_border = Color32::from_gray(190);
        tabs.segment_bg = Color32::from_gray(240);
        tabs.segment_bg_hover = Color32::from_gray(225);
        tabs.segment_border = Color32::from_gray(190);
        tabs.focus_ring = accent;
        Self {
            bg: Color32::from_gray(232),
            content_bg: tabs.active_bg,
            splitter: Color32::from_gray(210),
            splitter_hover: Color32::from_gray(160),
            splitter_active: accent,
            focus: Color32::TRANSPARENT,
            unfocused_accent_alpha: 0.45,
            drop_preview_fill: Color32::from_rgba_unmultiplied(40, 110, 200, 48),
            drop_preview_stroke: accent,
            target_bg: Color32::from_gray(250),
            target_hover_bg: Color32::from_rgb(200, 222, 250),
            target_border: Color32::from_gray(150),
            target_glyph: Color32::from_gray(60),
            empty_text: Color32::from_gray(90),
            tabs,
            window: WindowTheme::DEFAULT,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_mods_core::color::contrast_ratio;

    #[test]
    fn presets_keep_text_readable_and_states_distinct() {
        for t in [DockTheme::dark(), DockTheme::light()] {
            assert!(contrast_ratio(t.empty_text, t.bg) >= 4.5);
            assert!(contrast_ratio(t.target_glyph, t.target_bg) >= 4.5);
            assert_ne!(t.splitter, t.splitter_hover);
            assert_ne!(t.splitter_hover, t.splitter_active);
            assert_ne!(t.target_bg, t.target_hover_bg);
            // Полоса фокуса выключена, фокус читается по линии-акценту.
            assert_eq!(t.focus.a(), 0);
            assert!(t.unfocused_accent_alpha > 0.0 && t.unfocused_accent_alpha < 1.0);
            assert_eq!(t.content_bg, t.tabs.active_bg);
            assert!(t.drop_preview_fill.a() > 0 && t.drop_preview_fill.a() < 255);
        }
    }
}
