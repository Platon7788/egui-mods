//! Цветовая тема виджета.

use egui::Color32;

/// Палитра цветов для tab strip.
#[derive(Clone, Debug)]
pub struct TabTheme {
    /// Фон полосы вкладок (пространство под неактивными).
    pub strip_bg: Color32,
    /// Заливка неактивной вкладки.
    pub tab_bg: Color32,
    /// Заливка hover-состояния.
    pub tab_bg_hover: Color32,
    /// Заливка активной вкладки.
    pub tab_bg_active: Color32,
    /// Цвет разделительной линии под strip (кроме активной вкладки).
    pub separator: Color32,
    /// Цвет текста активной вкладки.
    pub text: Color32,
    /// Цвет текста неактивной.
    pub text_muted: Color32,
    /// Акцентный цвет (полоска активной, hover-подкраска крестика).
    pub accent: Color32,
    /// Цвет крестика — всегда красный, hover-эффект реализован масштабом,
    /// а не заливкой фона.
    pub close: Color32,
    /// Оставлено для обратной совместимости API; не используется в отрисовке.
    #[deprecated(note = "hover-эффект теперь через масштаб крестика, не через фон")]
    pub close_hover_bg: Color32,
    /// Цвет точки — активна.
    pub dot_active: Color32,
    /// Цвет точки — неактивна.
    pub dot_inactive: Color32,
    /// Цвет точки — warning.
    pub dot_warning: Color32,
    /// Цвет точки — error.
    pub dot_error: Color32,
    /// Цвет точки — dirty.
    pub dot_dirty: Color32,
}

impl Default for TabTheme {
    fn default() -> Self {
        Self {
            strip_bg: Color32::from_gray(20),
            tab_bg: Color32::from_gray(36),
            tab_bg_hover: Color32::from_gray(48),
            tab_bg_active: Color32::from_gray(58),
            separator: Color32::from_black_alpha(80),
            text: Color32::from_gray(230),
            text_muted: Color32::from_gray(160),
            accent: Color32::from_rgb(88, 156, 240),
            // Красный «диезной» насыщенности — читается как «destructive»
            // без агрессии на неактивном табе.
            close: Color32::from_rgb(220, 90, 90),
            #[allow(deprecated)]
            close_hover_bg: Color32::TRANSPARENT,
            dot_active: Color32::from_rgb(80, 200, 120),
            dot_inactive: Color32::from_gray(120),
            dot_warning: Color32::from_rgb(230, 170, 40),
            dot_error: Color32::from_rgb(220, 60, 70),
            dot_dirty: Color32::from_rgb(80, 200, 240),
        }
    }
}
