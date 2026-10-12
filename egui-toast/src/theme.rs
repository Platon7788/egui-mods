//! Цвета и шрифты уведомлений — [`ToastTheme`].

use egui::{Color32, CornerRadius, FontId, Shadow, Stroke, Visuals};
use egui_mods_core::color::{AA_TEXT, DARK_INK, LIGHT_INK, readable_on};

use crate::ToastKind;

/// Тема уведомлений: всё, чем карточка красится.
///
/// По умолчанию ([`ToastTheme::from_visuals`]) выводится из активных
/// `egui::Visuals`. Для своей палитры заполните поля (или возьмите мост
/// `egui_theme_kit::widgets::toast_theme`, фича `toast`) и передайте в
/// [`crate::Toasts::theme`].
///
/// Чернила кнопок действий выбираются по контрасту WCAG с заливкой
/// ([`ToastTheme::action_ink`]).
#[derive(Clone, Debug, PartialEq)]
pub struct ToastTheme {
    /// Заливка карточки.
    pub card_fill: Color32,
    /// Обводка карточки.
    pub card_stroke: Stroke,
    /// Скругление карточки.
    pub corner_radius: CornerRadius,
    /// Тень карточки.
    pub shadow: Shadow,
    /// Основной текст.
    pub text: Color32,
    /// Поясняющий текст (`detail`).
    pub detail: Color32,
    /// Шрифт основного текста.
    pub text_font: FontId,
    /// Шрифт поясняющего текста.
    pub detail_font: FontId,
    /// Шрифт подписей кнопок действий.
    pub action_font: FontId,
    /// Полоса слева у [`ToastKind::Info`].
    pub info: Color32,
    /// Полоса у [`ToastKind::Success`].
    pub success: Color32,
    /// Полоса у [`ToastKind::Warning`].
    pub warning: Color32,
    /// Полоса у [`ToastKind::Error`].
    pub error: Color32,
    /// Заливка кнопки действия.
    pub action_fill: Color32,
    /// Желательный текст кнопки действия; если на `action_fill` он ниже
    /// 4.5:1, берутся контрастные чернила.
    pub action_text: Color32,
    /// Крестик закрытия.
    pub close: Color32,
}

impl ToastTheme {
    /// Тема из `egui::Visuals`.
    #[must_use]
    pub fn from_visuals(v: &Visuals) -> Self {
        let [r, g, b, _] = v.selection.bg_fill.to_srgba_unmultiplied();
        Self {
            card_fill: v.window_fill,
            card_stroke: Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color),
            corner_radius: CornerRadius::same(8),
            shadow: Shadow {
                offset: [0, 6],
                blur: 18,
                spread: 0,
                color: Color32::from_black_alpha(110),
            },
            text: v.strong_text_color(),
            detail: v.text_color(),
            text_font: FontId::proportional(13.5),
            detail_font: FontId::proportional(12.0),
            action_font: FontId::proportional(12.0),
            info: Color32::from_rgb(58, 120, 214),
            success: Color32::from_rgb(60, 175, 100),
            warning: v.warn_fg_color,
            error: v.error_fg_color,
            action_fill: Color32::from_rgb(r, g, b),
            action_text: v.widgets.inactive.fg_stroke.color,
            close: crate::CLOSE_RED,
        }
    }

    /// Цвет полосы вида `kind`.
    #[must_use]
    pub fn kind_color(&self, kind: ToastKind) -> Color32 {
        match kind {
            ToastKind::Info => self.info,
            ToastKind::Success => self.success,
            ToastKind::Warning => self.warning,
            ToastKind::Error => self.error,
        }
    }

    /// Текст кнопки действия: `action_text`, если он читается на
    /// `action_fill` (≥ 4.5:1), иначе контрастные чернила.
    #[must_use]
    pub fn action_ink(&self) -> Color32 {
        readable_on(
            self.action_fill,
            self.action_text,
            AA_TEXT,
            DARK_INK,
            LIGHT_INK,
        )
    }
}

impl Default for ToastTheme {
    fn default() -> Self {
        Self::from_visuals(&Visuals::dark())
    }
}
