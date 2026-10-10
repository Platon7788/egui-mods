//! Геометрия вкладки: санитизированная конфигурация ([`Geo`]) и **единая**
//! раскладка содержимого ([`Parts`] → [`natural_width`] / [`tab_layout`]).
//!
//! Измерение ширины и отрисовка обязаны пользоваться одними и теми же
//! слотами — иначе зарезервированная под бейдж/крестик ширина разъедется с
//! потреблённой и заголовок будет обрезан на ровном месте.

use std::hash::{Hash, Hasher};

use egui::{FontId, Pos2, Rect};
use egui_mods_core::sanitize::{non_negative_or, positive_or};

use crate::types::{AccentLine, TabControlConfig, TabFill, TabStyle};

/// Зазор между точкой статуса и следующим элементом.
pub(crate) const DOT_GAP: f32 = 6.0;
/// Зазор между иконкой и заголовком.
pub(crate) const ICON_GAP: f32 = 5.0;
/// Зазор между заголовком и пилюлей бейджа.
pub(crate) const BADGE_GAP: f32 = 6.0;
/// Горизонтальный внутренний отступ пилюли (с каждой стороны).
pub(crate) const BADGE_PAD: f32 = 5.0;
/// Hit-зона крестика шире глифа на столько (суммарно по оси).
pub(crate) const CLOSE_HIT_EXTRA: f32 = 8.0;

/// Санитизированная копия числовой части [`TabControlConfig`].
///
/// Собирается каждый кадр: NaN / ∞ → значение по умолчанию, отрицательные
/// → 0, `max_w >= min_w`. Дальше по коду числа считаются корректными.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Geo {
    pub tab_h: f32,
    pub min_w: f32,
    pub max_w: f32,
    pub pinned_w: f32,
    pub pad: f32,
    pub close_size: f32,
    pub close_gap: f32,
    pub dot: f32,
    pub bar_h: f32,
    pub drag_threshold: f32,
    pub skew: f32,
    pub overlap: f32,
    pub top_r: f32,
    pub bot_r: f32,
    pub left_r: f32,
    pub show_dot: bool,
    /// Отдельная полоса-акцент под вкладкой: `show_active_underline` и
    /// [`AccentLine::Underline`].
    pub underline: bool,
    pub fill: TabFill,
    pub accent: AccentLine,
    /// Отступ от верха ленты до верха вкладок.
    pub pad_top: f32,
    /// Ширина AA-кромки, физических px.
    pub feather: f32,
    /// Стиль [`TabStyle::Segmented`]: скос и перекрытие — 0, крестиков нет.
    pub segmented: bool,
    pub title_font: FontId,
    pub badge_font: FontId,
}

/// Шрифт с конечным положительным размером в `4..=256` px; иначе —
/// `default_size` (размер из `TabControlConfig::default()`: 13/11 px — уже
/// в пределах, кламп его не меняет).
fn sane_font(f: &FontId, default_size: f32) -> FontId {
    let size = positive_or(f.size, default_size).clamp(4.0, 256.0);
    FontId::new(size, f.family.clone())
}

impl Geo {
    pub fn from_config(c: &TabControlConfig) -> Self {
        // Defaults содержат строки диалога, хотя геометрии нужны числа.
        // Один immutable экземпляр вместо их выделения для каждой ленты/кадра.
        static DEFAULTS: std::sync::OnceLock<TabControlConfig> = std::sync::OnceLock::new();
        let d = DEFAULTS.get_or_init(TabControlConfig::default);
        // Высота: не меньше 8 px — иначе крестик/текст теряют смысл, а
        // `btn_size = tab_h - 4` уходит в минус.
        let tab_h = non_negative_or(c.tab_height, d.tab_height).clamp(8.0, 512.0);
        let min_w = non_negative_or(c.tab_min_width, d.tab_min_width);
        let max_w = non_negative_or(c.tab_max_width, d.tab_max_width).max(min_w);
        let segmented = c.style == TabStyle::Segmented;
        // Сегменты — прямоугольники встык: скоса и перекрытия нет.
        let skew = if segmented {
            0.0
        } else {
            non_negative_or(c.skew_px, d.skew_px)
        };
        // Перекрытие больше половины минимальной вкладки превращает ленту
        // в «колоду» и ломает порядок хитов — ограничиваем.
        let overlap = if segmented {
            0.0
        } else {
            non_negative_or(c.overlap_px, d.overlap_px).min((min_w * 0.5).max(0.0))
        };
        Self {
            tab_h,
            min_w,
            max_w,
            pinned_w: non_negative_or(c.pinned_tab_width, d.pinned_tab_width),
            pad: non_negative_or(c.tab_padding_h, d.tab_padding_h),
            close_size: non_negative_or(c.close_btn_size, d.close_btn_size).min(tab_h),
            close_gap: non_negative_or(c.close_btn_gap, d.close_btn_gap),
            dot: non_negative_or(c.dot_size, d.dot_size).min(tab_h),
            bar_h: non_negative_or(c.accent_bar_h, d.accent_bar_h).min(tab_h * 0.5),
            drag_threshold: non_negative_or(c.drag_threshold, d.drag_threshold),
            skew,
            overlap,
            top_r: non_negative_or(c.top_corner_radius, d.top_corner_radius),
            bot_r: non_negative_or(c.bot_corner_radius, d.bot_corner_radius),
            left_r: non_negative_or(c.left_corner_radius, d.left_corner_radius),
            show_dot: c.show_status_dot,
            underline: c.show_active_underline && c.accent_line == AccentLine::Underline,
            fill: c.fill,
            accent: c.accent_line,
            pad_top: non_negative_or(c.strip_padding_top, d.strip_padding_top).min(tab_h * 4.0),
            feather: non_negative_or(c.edge_feather, d.edge_feather).min(4.0),
            segmented,
            title_font: sane_font(&c.title_font, d.title_font.size),
            badge_font: sane_font(&c.badge_font, d.badge_font.size),
        }
    }

    /// Высота полосы под вкладками: полоса-акцент (если включена) +
    /// 1 px разделителя.
    pub fn band_h(&self) -> f32 {
        (if self.underline { self.bar_h } else { 0.0 }) + 1.0
    }

    /// Хэш всего, что влияет на ширины вкладок (плюс внешние факторы,
    /// которые передаёт вызывающий: масштаб, метрики шрифта).
    pub fn width_signature(&self, extra: &[u32]) -> u64 {
        let mut h = std::hash::DefaultHasher::new();
        for v in [
            self.min_w,
            self.max_w,
            self.pinned_w,
            self.pad,
            self.close_size,
            self.close_gap,
            self.dot,
            self.skew,
            self.title_font.size,
            self.badge_font.size,
        ] {
            v.to_bits().hash(&mut h);
        }
        self.show_dot.hash(&mut h);
        self.segmented.hash(&mut h);
        self.title_font.family.hash(&mut h);
        self.badge_font.family.hash(&mut h);
        extra.hash(&mut h);
        h.finish()
    }
}

/// Что есть у вкладки (размеры уже измерены).
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub(crate) struct Parts {
    /// Слот точки-статуса.
    pub dot: bool,
    /// Ширина иконки (у pinned — глифа: иконка или первая буква).
    pub icon_w: Option<f32>,
    /// Ширина **текста** бейджа (пилюля шире на `2 * BADGE_PAD`).
    pub badge_w: Option<f32>,
    /// Слот крестика.
    pub close: bool,
}

impl Parts {
    /// Левая группа: точка + иконка вместе с зазорами.
    fn left(&self, g: &Geo) -> f32 {
        let dot = if self.dot { g.dot + DOT_GAP } else { 0.0 };
        let icon = self.icon_w.map_or(0.0, |w| w + ICON_GAP);
        dot + icon
    }

    /// Правая группа: бейдж + крестик вместе с зазорами.
    fn right(&self, g: &Geo) -> f32 {
        let badge = self
            .badge_w
            .map_or(0.0, |w| BADGE_GAP + w + 2.0 * BADGE_PAD);
        let close = if self.close {
            g.close_gap + g.close_size
        } else {
            0.0
        };
        badge + close
    }
}

/// Ширина обычной вкладки: естественная ширина содержимого, зажатая в
/// `[min_w, max_w]`.
pub(crate) fn natural_width(g: &Geo, p: &Parts, title_w: f32) -> f32 {
    content_width(g, p, title_w).max(g.min_w).min(g.max_w)
}

/// Ширина содержимого обычной вкладки без клампа `[min_w, max_w]`.
pub(crate) fn content_width(g: &Geo, p: &Parts, title_w: f32) -> f32 {
    g.skew + 2.0 * g.pad + p.left(g) + title_w.max(0.0) + p.right(g)
}

/// Ширина прикреплённой вкладки: `pinned_w` без учёта скоса, но не уже
/// содержимого (точка + глиф).
pub(crate) fn pinned_width(g: &Geo, p: &Parts) -> f32 {
    let dot = if p.dot { g.dot + DOT_GAP } else { 0.0 };
    let content = 2.0 * g.pad + dot + p.icon_w.unwrap_or(0.0);
    g.skew + g.pinned_w.max(content)
}

/// Размещение элементов внутри вкладки.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct TabLayout {
    /// Центр точки-статуса.
    pub dot_c: Option<Pos2>,
    /// Левый край иконки / глифа pinned.
    pub icon_x: Option<f32>,
    /// Левый край заголовка.
    pub title_x: f32,
    /// Доступная заголовку ширина (≥ 0).
    pub title_max: f32,
    /// Прямоугольник пилюли бейджа.
    pub badge: Option<Rect>,
    /// Центр крестика.
    pub close_c: Option<Pos2>,
}

/// Раскладка обычной вкладки шириной `width` с левым краем `left`.
///
/// `width` передаётся явно (а не `rect.width()`): `(left + w) - left` при
/// дробном скролле не равно `w` бит-в-бит, а от `title_max` зависит ключ
/// кэша галлей egui.
pub(crate) fn tab_layout(
    g: &Geo,
    left: f32,
    cy: f32,
    width: f32,
    p: &Parts,
    badge_h: f32,
) -> TabLayout {
    let mut x = left + g.skew + g.pad;
    let dot_c = p.dot.then(|| {
        let c = Pos2::new(x + g.dot * 0.5, cy);
        x += g.dot + DOT_GAP;
        c
    });
    let icon_x = p.icon_w.map(|w| {
        let ix = x;
        x += w + ICON_GAP;
        ix
    });
    let right = left + width - g.pad;
    let close_c = p.close.then(|| Pos2::new(right - g.close_size * 0.5, cy));
    let right_end = right
        - if p.close {
            g.close_size + g.close_gap
        } else {
            0.0
        };
    let badge = p.badge_w.map(|bw| {
        let pill_w = bw + 2.0 * BADGE_PAD;
        Rect::from_min_max(
            Pos2::new(right_end - pill_w, cy - badge_h * 0.5),
            Pos2::new(right_end, cy + badge_h * 0.5),
        )
    });
    let title_max = (width - g.skew - 2.0 * g.pad - p.left(g) - p.right(g)).max(0.0);
    TabLayout {
        dot_c,
        icon_x,
        title_x: x,
        title_max,
        badge,
        close_c,
    }
}

/// Раскладка прикреплённой вкладки: точка слева, глиф по центру остатка.
pub(crate) fn pinned_layout(g: &Geo, left: f32, cy: f32, width: f32, p: &Parts) -> TabLayout {
    let mut x = left + g.skew + g.pad;
    let dot_c = p.dot.then(|| {
        let c = Pos2::new(x + g.dot * 0.5, cy);
        x += g.dot + DOT_GAP;
        c
    });
    let right = left + width - g.pad;
    let icon_x = p.icon_w.map(|w| x + ((right - x) - w).max(0.0) * 0.5);
    TabLayout {
        dot_c,
        icon_x,
        title_x: x,
        title_max: 0.0,
        badge: None,
        close_c: None,
    }
}

/// Hit-зона крестика вокруг центра.
pub(crate) fn close_hit_rect(g: &Geo, c: Pos2) -> Rect {
    Rect::from_center_size(c, egui::Vec2::splat(g.close_size + CLOSE_HIT_EXTRA))
}

/// Хэш-подпись содержимого вкладки, влияющего на её ширину.
pub(crate) fn content_signature(
    title: &str,
    icon: Option<&str>,
    badge: Option<&str>,
    dot: bool,
    pinned: bool,
    close: bool,
) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    title.hash(&mut h);
    icon.hash(&mut h);
    badge.hash(&mut h);
    (dot, pinned, close).hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geo() -> Geo {
        Geo::from_config(&TabControlConfig::default())
    }

    #[test]
    fn measure_and_layout_agree_on_title_room() {
        // Инвариант: при естественной ширине (без клампа) заголовку
        // достаётся ровно его ширина — ни пикселя меньше.
        let g = geo();
        let p = Parts {
            dot: true,
            icon_w: Some(14.0),
            badge_w: Some(20.0),
            close: true,
        };
        let title_w = 100.0;
        let w = natural_width(&g, &p, title_w);
        assert!(w > g.min_w && w < g.max_w);
        let l = tab_layout(&g, 37.5, 12.0, w, &p, 16.0);
        assert!((l.title_max - title_w).abs() < 1e-3, "{}", l.title_max);
        // Пилюля начинается ровно после заголовка + зазор.
        let b = l.badge.unwrap();
        assert!((b.left() - (l.title_x + title_w + BADGE_GAP)).abs() < 1e-3);
    }

    #[test]
    fn segmented_style_zeroes_skew_and_overlap_and_changes_signature() {
        let cfg = TabControlConfig {
            skew_px: 18.0,
            overlap_px: 6.0,
            ..TabControlConfig::segmented()
        };
        let g = Geo::from_config(&cfg);
        assert!(g.segmented);
        assert_eq!((g.skew, g.overlap), (0.0, 0.0));
        let trap = Geo::from_config(&TabControlConfig {
            style: TabStyle::Trapezoid,
            ..cfg
        });
        assert_ne!(g.width_signature(&[]), trap.width_signature(&[]));
        // Без скоса ширина — ровно содержимое (в пределах min/max).
        let p = Parts::default();
        assert_eq!(content_width(&g, &p, 40.0), 2.0 * g.pad + 40.0);
    }

    #[test]
    fn sanitize_never_panics_and_orders_min_max() {
        let cfg = TabControlConfig {
            tab_min_width: 300.0,
            tab_max_width: 100.0,
            tab_height: f32::NAN,
            skew_px: f32::INFINITY,
            overlap_px: -5.0,
            close_btn_size: f32::NEG_INFINITY,
            title_font: FontId::proportional(f32::NAN),
            ..Default::default()
        };
        let g = Geo::from_config(&cfg);
        assert!(g.max_w >= g.min_w);
        // Некорректные числа заменяются умолчаниями (читаем их из конфига).
        let d = TabControlConfig::default();
        assert_eq!(g.tab_h, d.tab_height);
        assert_eq!(g.skew, d.skew_px);
        assert_eq!(g.overlap, 0.0);
        assert!(g.title_font.size.is_finite());
        let w = natural_width(&g, &Parts::default(), f32::NAN.max(0.0));
        assert!(w.is_finite());
    }
}
