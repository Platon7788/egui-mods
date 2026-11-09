//! Метрики и цвета круговых панелей.

use egui::{Color32, Visuals};
use egui_mods_core::color::mix_toward;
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
// Старый сохранённый стиль без новых полей читается: недостающие — из
// `from_visuals(&Visuals::default())` (как `RadialState`).
#[cfg_attr(feature = "serde", serde(default = "RadialStyle::serde_default"))]
#[non_exhaustive]
pub struct RadialStyle {
    /// Размер узла (диаметр круга; не меньше 28 — минимальная цель).
    pub node_size: f32,
    /// Радиус кольца узлов (орбита) / шаг сот.
    pub ring_radius: f32,
    /// Сторона соты `S` (ширина плитки `S * sqrt(3)`).
    pub hex_size: f32,
    /// Диаметр кнопки-хаба орбиты (`Orbit`): не меньше 28 (цель попадания)
    /// и не больше кольца узлов без зазора 10 pt (`2·(ring_radius −
    /// node_size/2 − 10)`, при умолчаниях — 178), чтобы хаб с бейджем не
    /// накрывал узлы. Остальные виды его не читают: центр `HexOrbit` —
    /// карточка `1,75·hex_size` (сетка сот), хаб `Fan` — утверждённый вид v7,
    /// центр `Wheel` — `Wheel::hub_radius`.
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
    /// Задержка между соседними узлами при появлении, миллисекунды (`0` —
    /// без ступеньки: все узлы вылетают разом; до 1000; мусор и
    /// отрицательное → 40).
    pub stagger_ms: f32,
    /// Множитель скорости всех анимаций (по умолчанию 1; `0.1..=5`, мусор и
    /// `<= 0` → 1): длительности и задержки делятся на него — раскрытие и
    /// сворачивание, ступенька узлов, комета, чипы, живые значения, открытие
    /// popup. Смысловые длительности не меняет (`hold_to_confirm`, окно
    /// подтверждения AccessKit). Переопределяется `Orbit::animation_speed`.
    pub anim_speed: f32,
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
    /// Цвет внешнего декоративного кольца-трека (орбита — `R + 18`): тон
    /// `line`, сдвинутый к фону и чуть холоднее — глубина, а не второе
    /// равное кольцо. Внутреннее кольцо через центры узлов — по-прежнему
    /// `fg_dim`.
    pub track_color: Color32,
    /// Непрозрачность трека, `0..=1` (по умолчанию 0,5).
    pub track_opacity: f32,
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

/// Границы множителя скорости анимаций.
const SPEED_MIN: f32 = 0.1;
const SPEED_MAX: f32 = 5.0;

/// Множитель скорости: конечный положительный, зажатый в `0.1..=5`; `NaN`,
/// `±∞`, `0` и отрицательный → 1.
#[must_use]
pub(crate) fn sanitize_speed(v: f32) -> f32 {
    clamp_or(positive_or(v, 1.0), SPEED_MIN, SPEED_MAX, 1.0)
}

/// Непрозрачность трека по умолчанию.
pub(crate) const TRACK_OPACITY: f32 = 0.5;
/// Доля сдвига тона трека к фону.
const TRACK_TO_BG: f32 = 0.3;
/// Доля холодного оттенка в тоне трека.
const TRACK_COOL: f32 = 0.12;
/// Холодный оттенок трека (сине-серый).
const TRACK_COOL_TINT: Color32 = Color32::from_rgb(96, 116, 156);

/// Тон трека: `line`, сдвинутый к фону `bg` и чуть к холодному оттенку
/// (непрозрачный; прозрачность — отдельно, `track_opacity`).
#[must_use]
pub fn track_tone(line: Color32, bg: Color32) -> Color32 {
    let c = mix_toward(line.to_opaque(), bg.to_opaque(), TRACK_TO_BG);
    mix_toward(c, TRACK_COOL_TINT, TRACK_COOL)
}

impl RadialStyle {
    /// Умолчание недостающих полей при чтении (`serde`): стиль из
    /// `Visuals::default()`.
    #[cfg(feature = "serde")]
    fn serde_default() -> Self {
        Self::from_visuals(&Visuals::default())
    }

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
            anim_speed: 1.0,
            fill_opacity: 1.0,
            fg: v.widgets.inactive.fg_stroke.color,
            fg_hover: v.widgets.hovered.fg_stroke.color,
            fg_dim: v.weak_text_color(),
            fg_disabled: v.widgets.noninteractive.fg_stroke.color.gamma_multiply(0.5),
            node_bg: v.widgets.inactive.weak_bg_fill,
            node_bg_hover: v.widgets.hovered.weak_bg_fill,
            line: v.widgets.noninteractive.bg_stroke.color,
            track_color: track_tone(v.widgets.noninteractive.bg_stroke.color, v.panel_fill),
            track_opacity: TRACK_OPACITY,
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
        // Ноль — честный «без ступеньки», а не умолчание.
        let stagger = if s.stagger_ms == 0.0 {
            0.0
        } else {
            positive_or(s.stagger_ms, 40.0)
        };
        s.stagger_ms = clamp_or(stagger, 0.0, 1000.0, 40.0);
        s.anim_speed = sanitize_speed(s.anim_speed);
        s.fill_opacity = clamp_or(s.fill_opacity, 0.0, 1.0, 1.0);
        s.track_opacity = clamp_or(s.track_opacity, 0.0, 1.0, TRACK_OPACITY);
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

    /// Формат сохранения (фича `serde`): стиль и перечисления настроек
    /// проходят JSON туда и обратно; старый стиль без поля читается с
    /// умолчанием этого поля.
    #[cfg(feature = "serde")]
    #[test]
    fn serde_roundtrip_style_and_settings() {
        use crate::arrange::{ChildrenStyle, FanChildren};
        use crate::fan::Corner;
        use crate::model::{Focus, Labels, RadialId, Selection};
        fn rt<T>(v: &T)
        where
            T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
        {
            let json = serde_json::to_string(v).unwrap();
            let back: T = serde_json::from_str(&json).unwrap();
            assert_eq!(&back, v, "{json}");
        }
        for c in [
            Corner::Auto,
            Corner::TopLeft,
            Corner::TopRight,
            Corner::BottomLeft,
            Corner::BottomRight,
        ] {
            rt(&c);
        }
        for f in [FanChildren::Auto, FanChildren::Plates, FanChildren::Row] {
            rt(&f);
        }
        for c in [ChildrenStyle::Tiles, ChildrenStyle::Callouts] {
            rt(&c);
        }
        for l in [Labels::Auto, Labels::Always, Labels::None] {
            rt(&l);
        }
        for s in [Selection::Persistent, Selection::Momentary, Selection::None] {
            rt(&s);
        }
        for f in [Focus::Tab, Focus::Off] {
            rt(&f);
        }
        rt(&RadialId::new(("w", 3u32)));

        let mut st = RadialStyle::from_visuals(&Visuals::light());
        st.node_size = 40.0;
        st.focus_ring = Color32::from_rgb(1, 2, 3);
        rt(&st);
        // Старый стиль без поля `focus_ring` (и с лишним полем) читается:
        // недостающее — умолчание, остальное — как было.
        let mut v = serde_json::to_value(&st).unwrap();
        let obj = v.as_object_mut().unwrap();
        obj.remove("focus_ring");
        obj.insert("legacy".into(), serde_json::json!(1));
        let old: RadialStyle = serde_json::from_value(v).unwrap();
        assert_eq!(old.node_size, 40.0);
        assert_eq!(old.focus_ring, RadialStyle::serde_default().focus_ring);
        let empty: RadialStyle = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, RadialStyle::serde_default());
    }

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
        s.anim_speed = v;
        s.fill_opacity = v;
        s.track_opacity = v;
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
            ] {
                assert!(x.is_finite() && x > 0.0, "v={v}: {n:?}");
            }
            assert!(
                n.stagger_ms.is_finite() && (0.0..=1000.0).contains(&n.stagger_ms),
                "v={v}: {n:?}"
            );
            assert!((0.0..=1.0).contains(&n.fill_opacity), "v={v}: {n:?}");
            assert!((0.0..=1.0).contains(&n.track_opacity), "v={v}: {n:?}");
            assert!(
                (SPEED_MIN..=SPEED_MAX).contains(&n.anim_speed),
                "v={v}: {n:?}"
            );
            assert!(n.icon_size <= 22.0, "v={v}: {n:?}");
            assert!(n.node_size >= 28.0, "v={v}: {n:?}");
        }
        let d = RadialStyle::from_visuals(&Visuals::dark());
        assert_eq!(d, d.normalized());
        // Ноль ступеньки — без ступеньки (не 40 мс); мусор — 40.
        assert_eq!(hostile(0.0).normalized().stagger_ms, 0.0);
        assert_eq!(hostile(-5.0).normalized().stagger_ms, 40.0);
        assert_eq!(hostile(f32::NAN).normalized().stagger_ms, 40.0);
        assert_eq!(hostile(1e9).normalized().stagger_ms, 1000.0);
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

    #[test]
    fn speed_garbage_falls_back_to_one_and_clamps() {
        for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -2.0, 0.0] {
            assert_eq!(sanitize_speed(v), 1.0, "{v}");
        }
        assert_eq!(sanitize_speed(0.01), SPEED_MIN);
        assert_eq!(sanitize_speed(100.0), SPEED_MAX);
        assert_eq!(sanitize_speed(2.0), 2.0);
        assert_eq!(RadialStyle::from_visuals(&Visuals::dark()).anim_speed, 1.0);
    }

    /// Трек — не второе равное кольцо: тон между `line` и фоном,
    /// непрозрачный цвет, прозрачность — отдельным полем.
    #[test]
    fn track_is_line_toward_background_and_translucent() {
        for v in [Visuals::dark(), Visuals::light()] {
            let s = RadialStyle::from_visuals(&v);
            assert!(s.track_color.is_opaque());
            assert_ne!(s.track_color, s.line);
            assert_eq!(s.track_opacity, TRACK_OPACITY);
            assert!((0.4..=0.55).contains(&s.track_opacity));
            // Ближе к фону, чем `line`: яркость сдвинута в сторону `bg`.
            let lum = |c: Color32| f32::from(c.r()) + f32::from(c.g()) + f32::from(c.b());
            let (l, t, b) = (lum(s.line), lum(s.track_color), lum(s.bg));
            assert!((t - b).abs() < (l - b).abs(), "line {l}, track {t}, bg {b}");
        }
    }
}
