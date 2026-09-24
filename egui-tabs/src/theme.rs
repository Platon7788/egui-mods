//! Цветовая тема виджета.

use egui::{Color32, Shadow};

use crate::Badge;

/// Палитра цветов для tab strip.
#[derive(Clone, Debug, PartialEq)]
pub struct TabTheme {
    /// Фон полосы вкладок (пространство под неактивными).
    pub strip_bg: Color32,
    /// Заливка кнопок в strip (`+`, `▾`).
    /// Заливка вкладки не отсюда: берётся из `TabItem::tab_color()`
    /// или из [`Self::accent`] (базовый цвет активной), для неактивных —
    /// с приглушением по [`Self::inactive_saturation`] / [`Self::inactive_darken`].
    pub tab_bg: Color32,
    /// Hover-состояние для кнопок strip'а (`+`, `▾`).
    pub tab_bg_hover: Color32,
    /// Цвет разделительной линии под strip (под активной не рисуется).
    pub separator: Color32,
    /// Цвет текста активной вкладки.
    pub text: Color32,
    /// Цвет текста неактивной.
    pub text_muted: Color32,
    /// Акцентный цвет: заливка вкладки без `tab_color`, контур
    /// перетаскиваемой вкладки и маркер места вставки.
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
    /// Пресет «мягкого тега» ([`Self::tag`]): заливка пилюли. Обычно
    /// полупрозрачная — сквозь неё видна заливка вкладки любого цвета.
    pub tag_fill: Color32,
    /// Пресет «мягкого тега»: цвет текста.
    pub tag_text: Color32,
    /// Насыщенность неактивной вкладки: `1.0` = как у активной, `0.0` =
    /// в оттенках серого. Значение около `0.55` даёт «мутную» версию.
    pub inactive_saturation: f32,
    /// Затемнение неактивной вкладки поверх desaturation: `0.0` = как у
    /// активной по яркости, `1.0` = полностью чёрная. Около `0.35`.
    pub inactive_darken: f32,
    /// Насколько светлее верхняя граница градиента относительно базового
    /// цвета: `0.0` = как база, `1.0` = чисто белый. Около `0.25`.
    pub gradient_lighten: f32,
    /// Автоконтраст заголовка: если у вкладки нет
    /// [`crate::TabItem::text_color`] и цвет темы ([`Self::text`] /
    /// [`Self::text_muted`]) даёт на заливке вкладки контраст ниже
    /// [`Self::min_text_contrast`], берётся [`Self::text_on_light`] или
    /// [`Self::text_on_dark`] — что контрастнее. Спасает заголовки на
    /// ярких `tab_color` (жёлтый, салатовый).
    pub auto_contrast_text: bool,
    /// Порог контраста (WCAG, 1…21) для [`Self::auto_contrast_text`].
    pub min_text_contrast: f32,
    /// Тёмные «чернила» для светлых заливок.
    pub text_on_light: Color32,
    /// Светлые «чернила» для тёмных заливок.
    pub text_on_dark: Color32,
    /// Фон рамки превью содержимого.
    pub preview_bg: Color32,
    /// Обводка рамки превью.
    pub preview_border: Color32,
    /// Толщина обводки превью.
    pub preview_border_width: f32,
    /// Скругление рамки превью.
    pub preview_rounding: f32,
    /// Тень рамки превью.
    pub preview_shadow: Shadow,
    /// Отступ от рамки до уменьшенного содержимого.
    pub preview_padding: f32,
    /// Заливка неактивного сегмента ([`crate::TabStyle::Segmented`]).
    /// Активный заливается как вкладка: `TabItem::tab_color` или
    /// [`Self::accent`].
    pub segment_bg: Color32,
    /// Заливка неактивного сегмента под курсором (плавный переход от
    /// [`Self::segment_bg`]).
    pub segment_bg_hover: Color32,
    /// Общая рамка группы сегментов и разделители между ними.
    pub segment_border: Color32,
    /// Кольцо клавиатурного фокуса вокруг активного сегмента, когда фокус
    /// на ленте ([`crate::TabStyle::Segmented`]).
    pub focus_ring: Color32,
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
            // Мягкий тег: затемнение на 27 % поверх заливки вкладки + светлый
            // текст — контраст не зависит от `tab_color`.
            tag_fill: Color32::from_black_alpha(70),
            tag_text: Color32::from_gray(235),
            // «Мутная» неактивная: 55% насыщенности + 35% затемнения.
            inactive_saturation: 0.55,
            inactive_darken: 0.35,
            // Мягкий блик сверху при градиенте: +25% к белому.
            gradient_lighten: 0.25,
            auto_contrast_text: true,
            // 3.0 — WCAG-порог для крупного/полужирного текста: не трогает
            // штатные палитры, но ловит «белое на жёлтом».
            min_text_contrast: 3.0,
            text_on_light: Color32::from_gray(24),
            text_on_dark: Color32::from_gray(240),
            preview_bg: Color32::from_gray(24),
            preview_border: Color32::from_gray(70),
            preview_border_width: 1.0,
            preview_rounding: 6.0,
            preview_shadow: Shadow {
                offset: [0, 4],
                blur: 12,
                spread: 0,
                color: Color32::from_black_alpha(96),
            },
            preview_padding: 4.0,
            // Сегменты: нейтральная подложка на тон светлее ленты, рамка —
            // как у кнопок `+`/`▾` при наведении.
            segment_bg: Color32::from_gray(32),
            segment_bg_hover: Color32::from_gray(44),
            segment_border: Color32::from_gray(58),
            focus_ring: Color32::from_rgb(160, 200, 255),
        }
    }
}

impl TabTheme {
    /// «Мягкий» тег из пресета темы: [`Self::tag_fill`] + [`Self::tag_text`].
    /// Для своих цветов — [`Badge::styled`].
    #[must_use]
    pub fn tag(&self, text: impl Into<String>) -> Badge {
        Badge::styled(text, self.tag_fill, self.tag_text)
    }
}
