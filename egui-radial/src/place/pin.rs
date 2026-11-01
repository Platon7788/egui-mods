//! Рамка, положение и закрепление HUD (спека §6.1): чистая математика без
//! `Ui` и контекста egui.
//!
//! - [`Host`] — рамка, в которой живёт панель: окно целиком
//!   (`ctx.content_rect()`) или прямоугольник приложения (тело вкладки,
//!   док-панель). [`host_rect`] чистит её от мусора.
//! - [`Placement`] — положение панели, не зависящее от размера рамки: доля
//!   свободного хода по осям плюс смещение (`Floating`) либо привязка к
//!   якорю с отступом (`Pinned`). [`to_abs`] / [`to_rel`] переводят его в
//!   центр квадрата и обратно.
//! - [`Pinning`] — закрепление при переносе: магнит к якорям ([`Anchors`])
//!   или сетка.
//!
//! Все функции принимают враждебные числа (NaN, `±∞`, нулевая и огромная
//! рамка, отрицательный размер) и не паникуют: координаты зажимаются в
//! `±`[`MAX_COORD`], квадрат всегда прижат к рамке ([`clamp_to_host`]).
//! Центр квадрата больше рамки по оси стоит по центру рамки по этой оси.

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use egui_mods_core::sanitize::{finite_or, non_negative_or};

/// Наибольшая по модулю координата рамки (защита от «огромных» рамок).
pub const MAX_COORD: f32 = 1.0e6;

/// Порог магнита по умолчанию, pt.
pub const DEFAULT_THRESHOLD: f32 = 28.0;
/// Расстояние открепления по умолчанию, pt.
pub const DEFAULT_UNPIN_DISTANCE: f32 = 40.0;
/// Отступ закреплённой панели от краёв рамки по умолчанию, pt.
pub const DEFAULT_MARGIN: f32 = 12.0;
/// Запас открепления над порогом магнита, pt: `unpin_distance` не меньше
/// `threshold + UNPIN_HYSTERESIS`, иначе только что открепленную панель
/// магнит тут же притягивает к тому же якорю (и при отпускании снова
/// закрепляет) — дрожь событий `Unpinned`/`Pinned` и неоткрепляемая панель.
pub const UNPIN_HYSTERESIS: f32 = 4.0;

/// Рамка панели `show_hud` (спека §6.1).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub enum Host {
    /// Окно программы целиком: `ctx.content_rect()` (по умолчанию).
    #[default]
    Screen,
    /// Прямоугольник, который приложение даёт каждый кадр **до** вызова
    /// `show_hud` (тело вкладки, док-панель). Пересекается с
    /// `ctx.content_rect()`: за окном панель не показать.
    Rect(Rect),
}

/// Якорь закрепления: 4 угла, 4 середины сторон, центр рамки.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Anchor {
    /// Левый верхний угол.
    TopLeft,
    /// Середина верхней стороны.
    Top,
    /// Правый верхний угол.
    TopRight,
    /// Середина левой стороны.
    Left,
    /// Центр.
    Center,
    /// Середина правой стороны.
    Right,
    /// Левый нижний угол.
    BottomLeft,
    /// Середина нижней стороны.
    Bottom,
    /// Правый нижний угол.
    BottomRight,
}

impl Anchor {
    /// Все девять якорей по строкам (сверху вниз, слева направо) — порядок
    /// [`anchor_points`].
    pub const ALL: [Self; 9] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Left,
        Self::Center,
        Self::Right,
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
    ];
    /// Четыре угла.
    pub const CORNERS: [Self; 4] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
    ];
    /// Четыре середины сторон.
    pub const EDGES: [Self; 4] = [Self::Top, Self::Left, Self::Right, Self::Bottom];

    /// Доля по осям: `0` — левый/верхний край, `0.5` — середина, `1` —
    /// правый/нижний.
    #[must_use]
    pub const fn frac(self) -> Vec2 {
        let (x, y) = match self {
            Self::TopLeft => (0.0, 0.0),
            Self::Top => (0.5, 0.0),
            Self::TopRight => (1.0, 0.0),
            Self::Left => (0.0, 0.5),
            Self::Center => (0.5, 0.5),
            Self::Right => (1.0, 0.5),
            Self::BottomLeft => (0.0, 1.0),
            Self::Bottom => (0.5, 1.0),
            Self::BottomRight => (1.0, 1.0),
        };
        vec2(x, y)
    }
}

/// Какие якоря разрешены для закрепления.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub enum Anchors<'a> {
    /// Все девять (по умолчанию).
    #[default]
    Nine,
    /// Четыре угла.
    Corners,
    /// Четыре середины сторон.
    Edges,
    /// Свой список (пустой — закреплять некуда; повторы не мешают).
    Custom(&'a [Anchor]),
}

impl<'a> Anchors<'a> {
    /// Список разрешённых якорей.
    #[must_use]
    pub fn list(self) -> &'a [Anchor] {
        match self {
            Self::Nine => &Anchor::ALL,
            Self::Corners => &Anchor::CORNERS,
            Self::Edges => &Anchor::EDGES,
            Self::Custom(list) => list,
        }
    }
}

/// Закрепление при переносе HUD (`Orbit::pinning`; по умолчанию выключено).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub enum Pinning<'a> {
    /// Без закрепления (по умолчанию): свободный перенос.
    #[default]
    Off,
    /// Магнит к якорям: во время тяги рисуются призраки панели у каждого
    /// разрешённого якоря, в пределах `threshold` панель прилипает к
    /// ближайшему, отпускание у якоря закрепляет (`RadialEvent::Pinned`).
    /// Тяга закреплённой панели дальше `unpin_distance` от якоря открепляет
    /// (`RadialEvent::Unpinned`). `unpin_distance` поднимается до
    /// `threshold + `[`UNPIN_HYSTERESIS`], если задан меньше (иначе магнит
    /// возвращал бы панель к якорю сразу после открепления). Конструктор с
    /// умолчаниями — [`Pinning::snap`].
    Snap {
        /// Порог магнита, pt (по умолчанию 28).
        threshold: f32,
        /// Расстояние открепления, pt (по умолчанию 40).
        unpin_distance: f32,
        /// Отступ закреплённой панели от краёв рамки, pt (по умолчанию 12).
        margin: f32,
        /// Разрешённые якоря.
        anchors: Anchors<'a>,
    },
    /// Сетка: левый верхний угол квадрата при тяге прилипает к узлам сетки
    /// шага `step` от угла рамки; положение остаётся `Floating`. Шаг меньше
    /// 1 pt или не конечный — сетки нет.
    Grid {
        /// Шаг сетки, pt.
        step: f32,
    },
}

impl Pinning<'_> {
    /// Магнит ко всем девяти якорям с умолчаниями (28 / 40 / отступ 12).
    #[must_use]
    pub const fn snap() -> Self {
        Self::Snap {
            threshold: DEFAULT_THRESHOLD,
            unpin_distance: DEFAULT_UNPIN_DISTANCE,
            margin: DEFAULT_MARGIN,
            anchors: Anchors::Nine,
        }
    }

    /// Числа очищены: порог, расстояние и отступ — не отрицательные конечные
    /// (мусор — умолчание); расстояние открепления не меньше
    /// `threshold + UNPIN_HYSTERESIS`.
    #[must_use]
    pub(crate) fn sanitized(self) -> Self {
        match self {
            Self::Snap {
                threshold,
                unpin_distance,
                margin,
                anchors,
            } => {
                let threshold = non_negative_or(threshold, DEFAULT_THRESHOLD).min(MAX_COORD);
                Self::Snap {
                    threshold,
                    unpin_distance: non_negative_or(unpin_distance, DEFAULT_UNPIN_DISTANCE)
                        .max(threshold + UNPIN_HYSTERESIS)
                        .min(MAX_COORD + UNPIN_HYSTERESIS),
                    margin: non_negative_or(margin, DEFAULT_MARGIN).min(MAX_COORD),
                    anchors,
                }
            }
            other => other,
        }
    }
}

/// Положение панели относительно рамки (`RadialState::placement`, `serde`).
///
/// Не зависит от размера рамки: при изменении размера окна, вкладки или дока
/// свободная панель остаётся на той же доле хода, закреплённая — у своего
/// края или угла.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Placement {
    /// Свободная панель. Центр по оси: `min + d/2 + frac · (ширина − d) +
    /// offset` — `frac` это доля **свободного хода** квадрата `d` в рамке
    /// (`0` — прижат к левому/верхнему краю, `1` — к правому/нижнему),
    /// `offset` — добавка в pt. Квадрат затем прижимается к рамке.
    Floating {
        /// Доля свободного хода по осям.
        frac: Vec2,
        /// Смещение, pt.
        offset: Vec2,
    },
    /// Закреплена у якоря с отступом `margin` от краёв рамки (отступ
    /// уменьшается, если иначе квадрат не помещается).
    Pinned {
        /// Якорь.
        anchor: Anchor,
        /// Отступ, pt.
        margin: f32,
    },
}

impl Placement {
    /// Свободная панель у якоря `anchor` (доля хода по якорю) со смещением
    /// `offset` — например, `floating_at(Anchor::BottomRight, vec2(-16.0,
    /// -16.0))`: правый нижний угол с отступом 16, но без закрепления.
    #[must_use]
    pub const fn floating_at(anchor: Anchor, offset: Vec2) -> Self {
        Self::Floating {
            frac: anchor.frac(),
            offset,
        }
    }

    /// Закреплена ли панель.
    #[must_use]
    pub const fn pinned(self) -> Option<Anchor> {
        match self {
            Self::Pinned { anchor, .. } => Some(anchor),
            Self::Floating { .. } => None,
        }
    }

    /// Все числа конечны (иначе `RadialState::clamp_to` сбрасывает
    /// положение).
    #[must_use]
    pub(crate) fn is_finite(self) -> bool {
        match self {
            Self::Floating { frac, offset } => frac.is_finite() && offset.is_finite(),
            Self::Pinned { margin, .. } => margin.is_finite(),
        }
    }
}

fn coord(v: f32, fallback: f32) -> f32 {
    finite_or(v, fallback).clamp(-MAX_COORD, MAX_COORD)
}

/// Чистая рамка: не конечная — `fallback` (а если и он мусор —
/// `Rect::ZERO`), координаты зажаты в `±MAX_COORD`, отрицательный размер →
/// нулевой.
#[must_use]
pub fn sanitize_rect(r: Rect, fallback: Rect) -> Rect {
    let finite = |r: Rect| r.min.is_finite() && r.max.is_finite();
    let r = if finite(r) {
        r
    } else if finite(fallback) {
        fallback
    } else {
        Rect::ZERO
    };
    let min = pos2(coord(r.min.x, 0.0), coord(r.min.y, 0.0));
    let max = pos2(
        coord(r.max.x, 0.0).max(min.x),
        coord(r.max.y, 0.0).max(min.y),
    );
    Rect::from_min_max(min, max)
}

/// Прямоугольник рамки в этом кадре: `Screen` — `content`, `Rect` —
/// пересечение с `content` (не пересекаются — рамка нулевого размера у
/// ближайшей точки `content`). Всё очищено [`sanitize_rect`].
#[must_use]
pub fn host_rect(host: Host, content: Rect) -> Rect {
    let content = sanitize_rect(content, Rect::ZERO);
    match host {
        Host::Screen => content,
        Host::Rect(r) => {
            let r = sanitize_rect(r, content);
            let min = pos2(
                r.min.x.clamp(content.min.x, content.max.x),
                r.min.y.clamp(content.min.y, content.max.y),
            );
            let max = pos2(
                r.max.x.clamp(min.x, content.max.x),
                r.max.y.clamp(min.y, content.max.y),
            );
            Rect::from_min_max(min, max)
        }
    }
}

fn side(d: f32) -> f32 {
    non_negative_or(d, 0.0).min(2.0 * MAX_COORD)
}

/// Центр квадрата стороны `d`, прижатый так, чтобы квадрат целиком лежал в
/// `host`; больше рамки по оси — по центру рамки по этой оси. Не конечный
/// `center` заменяется центром рамки.
#[must_use]
pub fn clamp_to_host(center: Pos2, d: f32, host: Rect) -> Pos2 {
    let host = sanitize_rect(host, Rect::ZERO);
    let d = side(d);
    let mid = host.center();
    let axis = |v: f32, lo: f32, hi: f32, m: f32| {
        let v = finite_or(v, m);
        let (lo, hi) = (lo + d * 0.5, hi - d * 0.5);
        if lo > hi { m } else { v.clamp(lo, hi) }
    };
    pos2(
        axis(center.x, host.min.x, host.max.x, mid.x),
        axis(center.y, host.min.y, host.max.y, mid.y),
    )
}

/// Центр квадрата `d` у якоря `anchor` с отступом `margin` (отступ по оси
/// уменьшается до половины свободного хода, чтобы якоря не менялись местами).
#[must_use]
pub fn anchor_point(anchor: Anchor, host: Rect, d: f32, margin: f32) -> Pos2 {
    let host = sanitize_rect(host, Rect::ZERO);
    let d = side(d);
    let margin = non_negative_or(margin, 0.0);
    let f = anchor.frac();
    let axis = |lo: f32, hi: f32, f: f32| {
        let free = hi - lo - d;
        if free <= 0.0 {
            return (lo + hi) * 0.5;
        }
        let m = margin.min(free * 0.5);
        lo + d * 0.5 + m + f * (free - 2.0 * m)
    };
    clamp_to_host(
        pos2(
            axis(host.min.x, host.max.x, f.x),
            axis(host.min.y, host.max.y, f.y),
        ),
        d,
        host,
    )
}

/// Центры квадрата `d` у всех девяти якорей в порядке [`Anchor::ALL`].
#[must_use]
pub fn anchor_points(host: Rect, d: f32, margin: f32) -> [Pos2; 9] {
    Anchor::ALL.map(|a| anchor_point(a, host, d, margin))
}

/// Ближайший к центру `pos` якорь из `anchors` в пределах `threshold`
/// (включительно); при равных расстояниях — первый в списке.
#[must_use]
pub fn nearest_anchor(
    pos: Pos2,
    host: Rect,
    d: f32,
    margin: f32,
    anchors: &[Anchor],
    threshold: f32,
) -> Option<Anchor> {
    if !pos.is_finite() {
        return None;
    }
    let threshold = non_negative_or(threshold, 0.0);
    let mut best: Option<(Anchor, f32)> = None;
    for &a in anchors {
        let dist = pos.distance(anchor_point(a, host, d, margin));
        if dist <= threshold && best.is_none_or(|(_, b)| dist < b) {
            best = Some((a, dist));
        }
    }
    best.map(|(a, _)| a)
}

/// Центр квадрата `d` для положения `placement` в рамке `host` (прижат к
/// рамке; мусор в числах — середина хода, нулевое смещение и отступ).
#[must_use]
pub fn to_abs(placement: Placement, host: Rect, d: f32) -> Pos2 {
    let host = sanitize_rect(host, Rect::ZERO);
    let d = side(d);
    match placement {
        Placement::Floating { frac, offset } => {
            let axis = |lo: f32, hi: f32, f: f32, o: f32| {
                let free = hi - lo - d;
                let f = finite_or(f, 0.5).clamp(-MAX_COORD, MAX_COORD);
                let o = coord(o, 0.0);
                if free <= 0.0 {
                    (lo + hi) * 0.5
                } else {
                    lo + d * 0.5 + f * free + o
                }
            };
            clamp_to_host(
                pos2(
                    axis(host.min.x, host.max.x, frac.x, offset.x),
                    axis(host.min.y, host.max.y, frac.y, offset.y),
                ),
                d,
                host,
            )
        }
        Placement::Pinned { anchor, margin } => anchor_point(anchor, host, d, margin),
    }
}

/// Свободное положение для центра `center` квадрата `d` в рамке `host`:
/// центр сначала прижимается к рамке, смещение нулевое; ось без
/// свободного хода — доля `0.5`. `to_abs(to_rel(c)) == clamp_to_host(c)`.
#[must_use]
pub fn to_rel(center: Pos2, host: Rect, d: f32) -> Placement {
    let host = sanitize_rect(host, Rect::ZERO);
    let d = side(d);
    let c = clamp_to_host(center, d, host);
    let axis = |lo: f32, hi: f32, v: f32| {
        let free = hi - lo - d;
        if free <= 0.0 {
            0.5
        } else {
            ((v - lo - d * 0.5) / free).clamp(0.0, 1.0)
        }
    };
    Placement::Floating {
        frac: vec2(
            axis(host.min.x, host.max.x, c.x),
            axis(host.min.y, host.max.y, c.y),
        ),
        offset: Vec2::ZERO,
    }
}

/// Центр квадрата `d`, у которого левый верхний угол прилип к ближайшему
/// узлу сетки шага `step` от угла рамки; затем прижат к рамке. Шаг меньше
/// 1 pt или не конечный — только прижим.
#[must_use]
pub fn snap_to_grid(center: Pos2, d: f32, host: Rect, step: f32) -> Pos2 {
    let host = sanitize_rect(host, Rect::ZERO);
    let d = side(d);
    let c = clamp_to_host(center, d, host);
    if !step.is_finite() || step < 1.0 {
        return c;
    }
    let snap = |v: f32, lo: f32| lo + ((v - d * 0.5 - lo) / step).round() * step + d * 0.5;
    clamp_to_host(pos2(snap(c.x, host.min.x), snap(c.y, host.min.y)), d, host)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
    }

    #[test]
    fn clamp_keeps_whole_square_inside() {
        let b = r(0.0, 0.0, 600.0, 400.0);
        assert_eq!(clamp_to_host(pos2(10.0, 10.0), 100.0, b), pos2(50.0, 50.0));
        assert_eq!(
            clamp_to_host(pos2(590.0, 399.0), 100.0, b),
            pos2(550.0, 350.0)
        );
        assert_eq!(
            clamp_to_host(pos2(300.0, 200.0), 100.0, b),
            pos2(300.0, 200.0)
        );
        // Больше границ по оси — по центру этой оси.
        assert_eq!(
            clamp_to_host(pos2(10.0, 10.0), 500.0, b),
            pos2(250.0, 200.0)
        );
        assert_eq!(
            clamp_to_host(pos2(f32::NAN, f32::INFINITY), 100.0, b),
            pos2(300.0, 200.0)
        );
    }

    #[test]
    fn anchors_with_margin_and_order() {
        let b = r(100.0, 50.0, 900.0, 650.0);
        let p = anchor_points(b, 200.0, 10.0);
        assert_eq!(p[0], pos2(210.0, 160.0));
        assert_eq!(p[4], pos2(500.0, 350.0));
        assert_eq!(p[8], pos2(790.0, 540.0));
        assert_eq!(p[1], pos2(500.0, 160.0));
        assert_eq!(p[5], pos2(790.0, 350.0));
        // Отступ больше половины хода — уменьшается, якоря не меняются местами.
        let p = anchor_points(r(0.0, 0.0, 300.0, 300.0), 200.0, 500.0);
        assert!(p[0].x <= p[1].x && p[1].x <= p[2].x, "{p:?}");
        assert_eq!(p[0], p[8], "всё в центре при отступе во весь ход");
    }

    #[test]
    fn nearest_respects_threshold_list_and_ties() {
        let b = r(0.0, 0.0, 800.0, 600.0);
        let tl = anchor_point(Anchor::TopLeft, b, 200.0, 0.0);
        let near = tl + vec2(10.0, 10.0);
        assert_eq!(
            nearest_anchor(near, b, 200.0, 0.0, &Anchor::ALL, 28.0),
            Some(Anchor::TopLeft)
        );
        assert_eq!(
            nearest_anchor(near, b, 200.0, 0.0, &Anchor::ALL, 10.0),
            None
        );
        assert_eq!(
            nearest_anchor(near, b, 200.0, 0.0, &Anchor::EDGES, 28.0),
            None
        );
        assert_eq!(nearest_anchor(near, b, 200.0, 0.0, &[], 1e9), None);
        assert_eq!(
            nearest_anchor(pos2(f32::NAN, 0.0), b, 200.0, 0.0, &Anchor::ALL, 1e9),
            None
        );
        // Все якоря в одной точке (квадрат больше рамки) — первый в списке.
        assert_eq!(
            nearest_anchor(
                pos2(400.0, 300.0),
                b,
                900.0,
                0.0,
                &[Anchor::Bottom, Anchor::Top],
                1.0
            ),
            Some(Anchor::Bottom)
        );
    }

    #[test]
    fn unpin_distance_never_below_threshold_plus_hysteresis() {
        let snap = |threshold, unpin_distance| Pinning::Snap {
            threshold,
            unpin_distance,
            margin: 0.0,
            anchors: Anchors::Nine,
        };
        let unpin = |p: Pinning<'_>| match p.sanitized() {
            Pinning::Snap { unpin_distance, .. } => unpin_distance,
            _ => unreachable!(),
        };
        assert_eq!(unpin(snap(28.0, 40.0)), 40.0, "умолчания не трогаются");
        assert_eq!(unpin(snap(60.0, 10.0)), 60.0 + UNPIN_HYSTERESIS);
        assert_eq!(unpin(snap(0.0, 0.0)), UNPIN_HYSTERESIS);
        assert_eq!(
            unpin(snap(f32::NAN, f32::NAN)),
            DEFAULT_UNPIN_DISTANCE.max(DEFAULT_THRESHOLD + UNPIN_HYSTERESIS)
        );
        assert!(unpin(snap(1e30, 1e30)).is_finite());
    }

    #[test]
    fn grid_snaps_top_left_corner() {
        let b = r(10.0, 20.0, 810.0, 620.0);
        // Левый верхний угол (10 + 47, 20 + 52) → (10 + 50, 20 + 50).
        let c = snap_to_grid(pos2(57.0 + 50.0, 72.0 + 50.0), 100.0, b, 25.0);
        assert_eq!(c, pos2(60.0 + 50.0, 70.0 + 50.0));
        // Шаг-мусор — только прижим.
        assert_eq!(
            snap_to_grid(pos2(57.0, 72.0), 100.0, b, f32::NAN),
            pos2(60.0, 72.0)
        );
        assert_eq!(
            snap_to_grid(pos2(107.0, 122.0), 100.0, b, 0.5),
            pos2(107.0, 122.0)
        );
    }

    #[test]
    fn host_rect_intersects_and_sanitizes() {
        let c = r(0.0, 0.0, 800.0, 600.0);
        assert_eq!(host_rect(Host::Screen, c), c);
        assert_eq!(
            host_rect(Host::Rect(r(100.0, 100.0, 300.0, 200.0)), c),
            r(100.0, 100.0, 300.0, 200.0)
        );
        assert_eq!(
            host_rect(Host::Rect(r(-1e9, -1e9, 1e9, 1e9)), c),
            c,
            "огромная — по окну"
        );
        assert_eq!(
            host_rect(Host::Rect(r(f32::NAN, 0.0, 10.0, 10.0)), c),
            c,
            "NaN — окно"
        );
        let off = host_rect(Host::Rect(r(900.0, 700.0, 1000.0, 800.0)), c);
        assert_eq!(off.size(), Vec2::ZERO);
        let neg = host_rect(Host::Rect(r(300.0, 300.0, 100.0, 100.0)), c);
        assert_eq!(neg.size(), Vec2::ZERO);
    }
}
