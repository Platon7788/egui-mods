//! Метрики и цвета панели навигации.

use egui::{Color32, Visuals};
use egui_mods_core::sanitize::{clamp_or, non_negative_or, positive_or};

/// С какой стороны окна стоит панель.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Side {
    /// Слева (по умолчанию).
    #[default]
    Left,
    /// Справа.
    Right,
}

/// Метрики и цвета панели. Виды читают числа только через `normalized`.
///
/// `#[non_exhaustive]`: стиль строится `from_visuals` (или мостом темы) и
/// правится присваиванием полей — новые поля не ломают приложения.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct NavStyle {
    /// Высота строки пункта.
    pub row_height: f32,
    /// Размер значка (не больше 16).
    pub icon_size: f32,
    /// Сдвиг подписи на один уровень вложенности.
    pub indent: f32,
    /// Ширина развёрнутой панели.
    pub width: f32,
    /// Ширина узкой панели (только значки).
    pub mini_width: f32,
    /// Наименьшая ширина при изменении размера.
    pub min_width: f32,
    /// Наибольшая ширина при изменении размера.
    pub max_width: f32,
    /// Высота заголовка.
    pub header_height: f32,
    /// Длина затухания обрезанной подписи.
    pub fade: f32,
    /// Длительность анимации, секунды.
    pub anim_secs: f32,
    /// Скругление формы строки, кнопки заголовка, поля `Switcher` и
    /// подсказки рейки.
    pub corner_radius: u8,
    /// Ширина метки выбора у внешнего края строки (`0..=8`; `0` — без
    /// метки, остаётся подложка).
    pub marker_width: f32,
    /// Основной цвет текста и значков.
    pub fg: Color32,
    /// Цвет при наведении.
    pub fg_hover: Color32,
    /// Приглушённый цвет (заголовки групп, подсказки).
    pub fg_dim: Color32,
    /// Цвет выключенного пункта.
    pub fg_disabled: Color32,
    /// Фон панели.
    pub bg: Color32,
    /// Непрозрачность фона панели, `0..=1`: `1` — как раньше, меньше —
    /// панель просвечивает. Значки, текст, строки и метка выбора не меняются.
    pub bg_opacity: f32,
    /// Фон выбранного пункта.
    pub selected_bg: Color32,
    /// Цвет разделителей.
    pub line: Color32,
    /// Акцентный цвет (метка выбора, фокус).
    pub accent: Color32,
    /// Цвет предупреждающего бейджа.
    pub warn: Color32,
    /// Цвет критического бейджа.
    pub critical: Color32,
}

impl NavStyle {
    /// Стиль по умолчанию, цвета берутся из `Visuals`.
    #[must_use]
    pub fn from_visuals(v: &Visuals) -> Self {
        Self {
            row_height: 28.0,
            icon_size: 16.0,
            indent: 14.0,
            width: 224.0,
            mini_width: 36.0,
            min_width: 160.0,
            max_width: 360.0,
            header_height: 36.0,
            fade: 16.0,
            anim_secs: 0.12,
            corner_radius: 4,
            marker_width: 2.0,
            fg: v.widgets.inactive.fg_stroke.color,
            fg_hover: v.widgets.hovered.fg_stroke.color,
            fg_dim: v.weak_text_color(),
            fg_disabled: v.widgets.noninteractive.fg_stroke.color.gamma_multiply(0.5),
            bg: v.panel_fill,
            bg_opacity: 1.0,
            selected_bg: v.widgets.active.weak_bg_fill,
            line: v.widgets.noninteractive.bg_stroke.color,
            accent: v.selection.bg_fill,
            warn: v.warn_fg_color,
            critical: v.error_fg_color,
        }
    }

    /// Заливка фона панели с учётом `bg_opacity`.
    #[must_use]
    pub(crate) fn panel_fill(&self) -> Color32 {
        self.bg
            .gamma_multiply(clamp_or(self.bg_opacity, 0.0, 1.0, 1.0))
    }

    /// Копия с исправленными числами: конечные, неотрицательные, согласованные
    /// (`min ≤ width ≤ max`, `1 ≤ icon_size ≤ 16`, `mini_width ≥ icon_size + 8`).
    #[must_use]
    pub(crate) fn normalized(&self) -> Self {
        let mut s = *self;
        s.row_height = positive_or(s.row_height, 28.0);
        s.icon_size = clamp_or(s.icon_size, 1.0, 16.0, 16.0);
        s.indent = non_negative_or(s.indent, 14.0);
        s.header_height = non_negative_or(s.header_height, 36.0);
        s.fade = non_negative_or(s.fade, 16.0);
        s.anim_secs = non_negative_or(s.anim_secs, 0.12);
        s.marker_width = clamp_or(s.marker_width, 0.0, 8.0, 2.0);
        s.bg_opacity = clamp_or(s.bg_opacity, 0.0, 1.0, 1.0);

        let a = positive_or(s.min_width, 160.0);
        let b = positive_or(s.max_width, 360.0);
        s.min_width = a.min(b);
        s.max_width = a.max(b);
        let default_width = 224.0_f32.clamp(s.min_width, s.max_width);
        s.width = clamp_or(s.width, s.min_width, s.max_width, default_width);
        s.mini_width = non_negative_or(s.mini_width, 36.0).max(s.icon_size + 8.0);
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hostile(v: f32) -> NavStyle {
        let mut s = NavStyle::from_visuals(&Visuals::dark());
        s.row_height = v;
        s.icon_size = v;
        s.indent = v;
        s.width = v;
        s.mini_width = v;
        s.min_width = v;
        s.max_width = v;
        s.header_height = v;
        s.fade = v;
        s.anim_secs = v;
        s.marker_width = v;
        s.bg_opacity = v;
        s
    }

    #[test]
    fn normalized_clamps_hostile_numbers() {
        for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0, 0.0, 1e9] {
            let n = hostile(v).normalized();
            for x in [
                n.row_height,
                n.icon_size,
                n.indent,
                n.width,
                n.mini_width,
                n.min_width,
                n.max_width,
                n.header_height,
                n.fade,
                n.anim_secs,
                n.marker_width,
                n.bg_opacity,
            ] {
                assert!(x.is_finite(), "v={v}: {n:?}");
            }
            assert!(
                n.min_width <= n.width && n.width <= n.max_width,
                "v={v}: {n:?}"
            );
            assert!((1.0..=16.0).contains(&n.icon_size), "v={v}: {n:?}");
            assert!(n.mini_width >= n.icon_size + 8.0, "v={v}: {n:?}");
            assert!((0.0..=8.0).contains(&n.marker_width), "v={v}: {n:?}");
            assert!((0.0..=1.0).contains(&n.bg_opacity), "v={v}: {n:?}");
        }
        let mut s = NavStyle::from_visuals(&Visuals::dark());
        s.min_width = 400.0;
        s.max_width = 100.0;
        s.width = 10.0;
        let n = s.normalized();
        assert!(n.min_width <= n.width && n.width <= n.max_width);
    }

    #[test]
    fn normalized_is_idempotent() {
        for v in [f32::NAN, -5.0, 1e9, 20.0] {
            let once = hostile(v).normalized();
            assert_eq!(once, once.normalized());
        }
        let d = NavStyle::from_visuals(&Visuals::dark());
        assert_eq!(d, d.normalized());
    }
}
