//! Внешний вид верхнего уровня полосы.

use egui::{Color32, Visuals};
use egui_mods_core::sanitize::{non_negative_or, positive_or};

/// Цвета и метрики кнопок полосы. Состояния показываются сменой цвета текста
/// внутри формы кнопки: ни заливки акцентом, ни подсветки за границей.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuStyle {
    /// Цвет подписи в покое.
    pub fg: Color32,
    /// Цвет подписи под курсором, при фокусе и у открытого меню.
    pub fg_hover: Color32,
    /// Цвет подписи выключенного меню.
    pub fg_disabled: Color32,
    /// Высота полосы.
    pub height: f32,
    /// Размер шрифта подписей.
    pub font_size: f32,
    /// Внутренний отступ кнопки слева и справа.
    pub padding_x: f32,
    /// Зазор между соседними кнопками.
    pub gap: f32,
    /// Длительность плавной смены цвета, секунд.
    pub fade: f32,
}

impl MenuStyle {
    /// Цвета из `Visuals`, метрики по умолчанию.
    #[must_use]
    pub fn from_visuals(v: &Visuals) -> Self {
        Self {
            fg: v.widgets.inactive.fg_stroke.color,
            fg_hover: v.widgets.hovered.fg_stroke.color,
            fg_disabled: v.widgets.noninteractive.fg_stroke.color.gamma_multiply(0.5),
            height: 28.0,
            font_size: 13.0,
            padding_x: 8.0,
            gap: 2.0,
            fade: 0.1,
        }
    }

    /// Метрики с защитой от `NaN` / ∞ / отрицательных значений.
    #[must_use]
    pub(crate) fn normalized(&self) -> Self {
        Self {
            height: positive_or(self.height, 28.0),
            font_size: positive_or(self.font_size, 13.0),
            padding_x: non_negative_or(self.padding_x, 8.0),
            gap: non_negative_or(self.gap, 2.0),
            fade: non_negative_or(self.fade, 0.1),
            ..self.clone()
        }
    }
}

impl Default for MenuStyle {
    fn default() -> Self {
        Self::from_visuals(&Visuals::dark())
    }
}
