//! Цветовая тема виджета.

use egui::Color32;

/// Палитра цветов для tab strip.
#[derive(Clone, Debug)]
pub struct TabTheme {
    /// Фон полосы вкладок (пространство под неактивными).
    pub strip_bg: Color32,
    /// Заливка кнопок в strip (`+`, `▾`) — hover-fallback.
    /// Заливка вкладки не отсюда: берётся из `TabItem::tab_color()`
    /// или из [`Self::accent`] (базовый цвет активной), для неактивных —
    /// с приглушением по [`Self::inactive_saturation`] / [`Self::inactive_darken`].
    pub tab_bg: Color32,
    /// Hover-состояние для кнопок strip'а (`+`, `▾`).
    pub tab_bg_hover: Color32,
    /// Цвет разделительной линии под strip.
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
    /// Мягкая тень под трапецией (обычно полупрозрачный чёрный).
    /// Ноль-alpha — тень не рисуется.
    pub tab_shadow: Color32,
    /// Насыщенность неактивной вкладки: `1.0` = как у активной, `0.0` =
    /// в оттенках серого. Значение около `0.55` даёт «мутную» версию.
    pub inactive_saturation: f32,
    /// Затемнение неактивной вкладки поверх desaturation: `0.0` = как у
    /// активной по яркости, `1.0` = полностью чёрная. Около `0.35`.
    pub inactive_darken: f32,
    /// Насколько светлее верхняя граница градиента относительно базового
    /// цвета: `0.0` = как база, `1.0` = чисто белый. Около `0.25`.
    pub gradient_lighten: f32,
}

impl Default for TabTheme {
    fn default() -> Self {
        Self {
            strip_bg: Color32::from_gray(20),
            tab_bg: Color32::from_gray(36),
            tab_bg_hover: Color32::from_gray(48),
            separator: Color32::from_black_alpha(80),
            text: Color32::from_gray(230),
            text_muted: Color32::from_gray(160),
            accent: Color32::from_rgb(88, 156, 240),
            // Красный «диезной» насыщенности — читается как «destructive»
            // без агрессии на неактивном табе.
            close: Color32::from_rgb(220, 90, 90),
            dot_active: Color32::from_rgb(80, 200, 120),
            dot_inactive: Color32::from_gray(120),
            dot_warning: Color32::from_rgb(230, 170, 40),
            dot_error: Color32::from_rgb(220, 60, 70),
            dot_dirty: Color32::from_rgb(80, 200, 240),
            // Мягкая тень 2px под трапецией — «наплыв» вкладок над контентом.
            tab_shadow: Color32::from_black_alpha(60),
            // «Мутная» неактивная: 55% насыщенности + 35% затемнения.
            inactive_saturation: 0.55,
            inactive_darken: 0.35,
            // Мягкий блик сверху при градиенте: +25% к белому.
            gradient_lighten: 0.25,
        }
    }
}
