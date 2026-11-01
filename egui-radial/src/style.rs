//! Метрики и цвета круговых панелей.

use egui::{Color32, Visuals};
use egui_mods_core::sanitize::{clamp_or, positive_or};

/// Метрики и цвета круговой панели. Движок читает числа только через
/// `normalized`.
///
/// Длины заданы в pt для площади 480 x 480 (спека §5.2) и масштабируются на
/// `diameter / 480` (`scaled`). `#[non_exhaustive]`: стиль строится
/// `from_visuals` (или мостом темы) и правится присваиванием полей — новые поля
/// не ломают приложения.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct RadialStyle {
    /// Размер узла (диаметр круга; не меньше 28 — минимальная цель).
    pub node_size: f32,
    /// Радиус кольца узлов (орбита) / шаг сот.
    pub ring_radius: f32,
    /// Сторона соты `S` (ширина плитки `S * sqrt(3)`).
    pub hex_size: f32,
    /// Диаметр кнопки-хаба.
    pub hub_size: f32,
    /// Ширина чипа вложенного пункта.
    pub chip_w: f32,
    /// Высота чипа вложенного пункта.
    pub chip_h: f32,
    /// Радиус дуги, по которой стоят чипы.
    pub chip_radius: f32,
    /// Угловой разброс чипов по дуге, градусы.
    pub chip_spread_deg: f32,
    /// Размер значка (не больше 22).
    pub icon_size: f32,
    /// Длительность анимации узла, секунды.
    pub anim_secs: f32,
    /// Задержка между соседними узлами при появлении, миллисекунды.
    pub stagger_ms: f32,
    /// Непрозрачность заливки узлов, `0..=1`.
    pub fill_opacity: f32,
    /// Основной цвет текста и значков.
    pub fg: Color32,
    /// Цвет при наведении.
    pub fg_hover: Color32,
    /// Приглушённый цвет (подписи, подсказки).
    pub fg_dim: Color32,
    /// Цвет выключенного узла.
    pub fg_disabled: Color32,
    /// Фон узла.
    pub node_bg: Color32,
    /// Фон узла при наведении.
    pub node_bg_hover: Color32,
    /// Цвет контуров и разделителей.
    pub line: Color32,
    /// Акцентный цвет (выбор).
    pub accent: Color32,
    /// Контур фокуса клавиатуры: 1 px внутри формы узла, чипа или хаба (по
    /// умолчанию — `fg_hover`, без заливки акцентом).
    pub focus_ring: Color32,
    /// Цвет предупреждающего бейджа.
    pub warn: Color32,
    /// Цвет критического бейджа.
    pub critical: Color32,
    /// Фон подложки панели.
    pub bg: Color32,
}

/// Верхняя граница любой длины: защита от враждебных чисел.
const MAX_LEN: f32 = 4096.0;

impl RadialStyle {
    /// Стиль по умолчанию (спека §5.2, «Орбита»), цвета берутся из `Visuals`.
    #[must_use]
    pub fn from_visuals(v: &Visuals) -> Self {
        Self {
            node_size: 50.0,
            ring_radius: 124.0,
            hex_size: 34.0,
            hub_size: 60.0,
            chip_w: 78.0,
            chip_h: 26.0,
            chip_radius: 196.0,
            chip_spread_deg: 26.0,
            icon_size: 20.0,
            anim_secs: 0.55,
            stagger_ms: 40.0,
            fill_opacity: 1.0,
            fg: v.widgets.inactive.fg_stroke.color,
            fg_hover: v.widgets.hovered.fg_stroke.color,
            fg_dim: v.weak_text_color(),
            fg_disabled: v.widgets.noninteractive.fg_stroke.color.gamma_multiply(0.5),
            node_bg: v.widgets.inactive.weak_bg_fill,
            node_bg_hover: v.widgets.hovered.weak_bg_fill,
            line: v.widgets.noninteractive.bg_stroke.color,
            accent: v.selection.bg_fill,
            focus_ring: v.widgets.hovered.fg_stroke.color,
            warn: v.warn_fg_color,
            critical: v.error_fg_color,
            bg: v.panel_fill,
        }
    }

    /// Копия с исправленными числами: конечные, положительные, согласованные
    /// (`node_size >= 28`, `icon_size <= 22`, `fill_opacity` в `0..=1`).
    #[must_use]
    pub(crate) fn normalized(&self) -> Self {
        let mut s = self.clone();
        let len = |x: f32, d: f32| clamp_or(positive_or(x, d), 1.0e-3, MAX_LEN, d);
        s.node_size = len(s.node_size, 50.0).max(28.0);
        s.ring_radius = len(s.ring_radius, 124.0);
        s.hex_size = len(s.hex_size, 34.0);
        s.hub_size = len(s.hub_size, 60.0);
        s.chip_w = len(s.chip_w, 78.0);
        s.chip_h = len(s.chip_h, 26.0);
        s.chip_radius = len(s.chip_radius, 196.0);
        s.chip_spread_deg = clamp_or(s.chip_spread_deg, 1.0, 90.0, 26.0);
        s.icon_size = clamp_or(s.icon_size, 1.0, 22.0, 20.0);
        s.anim_secs = clamp_or(positive_or(s.anim_secs, 0.55), 0.01, 10.0, 0.55);
        s.stagger_ms = clamp_or(positive_or(s.stagger_ms, 40.0), 1.0, 1000.0, 40.0);
        s.fill_opacity = clamp_or(s.fill_opacity, 0.0, 1.0, 1.0);
        s
    }

    /// Копия с длинами, умноженными на `k` (`diameter / 480`). Углы, время,
    /// непрозрачность и цвета не меняются. Границы (`node_size >= 28`) здесь не
    /// применяются — их накладывает `normalized`.
    #[must_use]
    pub(crate) fn scaled(&self, k: f32) -> Self {
        let mut s = self.clone();
        s.node_size *= k;
        s.ring_radius *= k;
        s.hex_size *= k;
        s.hub_size *= k;
        s.chip_w *= k;
        s.chip_h *= k;
        s.chip_radius *= k;
        s.icon_size *= k;
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hostile(v: f32) -> RadialStyle {
        let mut s = RadialStyle::from_visuals(&Visuals::dark());
        s.node_size = v;
        s.ring_radius = v;
        s.hex_size = v;
        s.hub_size = v;
        s.chip_w = v;
        s.chip_h = v;
        s.chip_radius = v;
        s.chip_spread_deg = v;
        s.icon_size = v;
        s.anim_secs = v;
        s.stagger_ms = v;
        s.fill_opacity = v;
        s
    }

    #[test]
    fn normalized_clamps_hostile_numbers() {
        for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0, 0.0, 1e9] {
            let n = hostile(v).normalized();
            for x in [
                n.node_size,
                n.ring_radius,
                n.hex_size,
                n.hub_size,
                n.chip_w,
                n.chip_h,
                n.chip_radius,
                n.chip_spread_deg,
                n.icon_size,
                n.anim_secs,
                n.stagger_ms,
            ] {
                assert!(x.is_finite() && x > 0.0, "v={v}: {n:?}");
            }
            assert!((0.0..=1.0).contains(&n.fill_opacity), "v={v}: {n:?}");
            assert!(n.icon_size <= 22.0, "v={v}: {n:?}");
            assert!(n.node_size >= 28.0, "v={v}: {n:?}");
        }
        let d = RadialStyle::from_visuals(&Visuals::dark());
        assert_eq!(d, d.normalized());
    }

    #[test]
    fn scaled_is_proportional() {
        let d = RadialStyle::from_visuals(&Visuals::dark());
        let h = d.scaled(0.5);
        assert_eq!(h.node_size, d.node_size * 0.5);
        assert_eq!(h.ring_radius, d.ring_radius * 0.5);
        assert_eq!(h.hex_size, d.hex_size * 0.5);
        assert_eq!(h.hub_size, d.hub_size * 0.5);
        assert_eq!(h.chip_w, d.chip_w * 0.5);
        assert_eq!(h.chip_h, d.chip_h * 0.5);
        assert_eq!(h.chip_radius, d.chip_radius * 0.5);
        assert_eq!(h.icon_size, d.icon_size * 0.5);
        // Углы, время и цвета от масштаба не зависят.
        assert_eq!(h.chip_spread_deg, d.chip_spread_deg);
        assert_eq!(h.anim_secs, d.anim_secs);
        assert_eq!(h.fg, d.fg);
        assert_eq!(d.scaled(1.0), d);
    }

    #[test]
    fn from_visuals_dark_and_light_differ_in_colors() {
        let dark = RadialStyle::from_visuals(&Visuals::dark());
        let light = RadialStyle::from_visuals(&Visuals::light());
        assert_ne!(dark.fg, light.fg);
        assert_ne!(dark.bg, light.bg);
        assert_eq!(dark.node_size, light.node_size);
        // Контур фокуса по умолчанию — цвет наведения, не акцент.
        assert_eq!(dark.focus_ring, dark.fg_hover);
        assert_eq!(light.focus_ring, light.fg_hover);
        assert_eq!(dark.scaled(0.5).focus_ring, dark.focus_ring);
    }
}
