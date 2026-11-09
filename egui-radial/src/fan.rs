//! Вид «Веер» (спека §9.3): публичный билдер [`Fan`] над движком и
//! раскладкой `FanArrangement`.
//!
//! Ячейки — четырёхугольники клиньев четверти круга (прямые стороны на
//! лучах, две прямые хорды), подложка — огранённый оффсет-многоугольник,
//! хаб — восьмиугольник в углу. Дети раскрытой ячейки — столбец скошенных
//! плашек сбоку ([`FanChildren::Plates`], умолчание) или второй ряд
//! четырёхугольников над ячейкой ([`FanChildren::Row`]). Рисование —
//! `crate::paint::fan`.

use std::time::Duration;

use egui::{Align, Align2, AsIdSalt, Context, Id, KeyboardShortcut, Order, Pos2, Rect, Vec2};

pub use crate::arrange::FanChildren;
use crate::arrange::Quadrant;
use crate::model::{Focus, Hub, Labels, Selection};
use crate::place::Size;
use crate::place::pin::{Host, Pinning, Placement};
use crate::place::registry::Ttl;
use crate::style::RadialStyle;
use crate::view::{Core, View, ViewKind, ViewOpts, core_builders, placements};

/// Угол, из которого раскрыт веер (спека §9.3, F1): вершина веера — в этом
/// углу области, ячейки идут веером к противоположному.
///
/// `Auto` (умолчание) у `show`/`show_in`: с [`Fan::anchor`] — ближайший к
/// якорю угол области, иначе — по [`Fan::align`] (`LEFT`/`TOP` — левый/верхний,
/// остальное — правый/нижний; `CENTER_CENTER` — правый нижний).
///
/// У `show_hud` и `show_popup` панель ставится по **хабу**: [`Fan::anchor`]
/// и сохранённое `RadialState::placement` — положение хаба, квадрат веера
/// сдвигается, чтобы целиком войти в рамку. `Auto` в HUD — по положению хаба
/// относительно центра рамки (хаб левее центра — веер раскрыт вправо, выше —
/// вниз) с гистерезисом 16 pt; тяга хаба (`movable`) переключает явный угол в
/// `Auto` (положение становится `Floating`), хаб при смене ориентации
/// остаётся под указателем. Закрепление у угла рамки (`pinning`) — веер
/// раскрыт из этого угла, у середины стороны и центра — `Auto`. Свёрнутый
/// HUD занимает только хаб там же. У `show_popup` хаб — в точке открытия,
/// `Auto` — в сторону большего места по каждой оси. `Moved` сообщает
/// положение хаба в координатах рамки.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Corner {
    /// Левый верхний угол (ячейки — по углам экрана 0..90°).
    TopLeft,
    /// Правый верхний (90..180°).
    TopRight,
    /// Левый нижний (270..360°).
    BottomLeft,
    /// Правый нижний (180..270°).
    BottomRight,
    /// По выравниванию или якорю (см. тип).
    #[default]
    Auto,
}

/// Ориентация веера для угла `corner` в области `area` (R-F4): явный угол —
/// он сам; `Auto` — ближайший к `anchor` угол области (мусорный якорь — как
/// без него), без якоря — по `align`.
#[must_use]
pub(crate) fn quadrant_for(
    corner: Corner,
    align: Align2,
    anchor: Option<Pos2>,
    area: Rect,
) -> Quadrant {
    let pick = |left: bool, top: bool| match (left, top) {
        (true, true) => Quadrant::TopLeft,
        (false, true) => Quadrant::TopRight,
        (true, false) => Quadrant::BottomLeft,
        (false, false) => Quadrant::BottomRight,
    };
    match corner {
        Corner::TopLeft => Quadrant::TopLeft,
        Corner::TopRight => Quadrant::TopRight,
        Corner::BottomLeft => Quadrant::BottomLeft,
        Corner::BottomRight => Quadrant::BottomRight,
        Corner::Auto => match anchor.filter(|a| a.x.is_finite() && a.y.is_finite()) {
            Some(a) if area.is_finite() => {
                let c = area.center();
                pick(a.x < c.x, a.y < c.y)
            }
            _ => pick(align.x() == Align::Min, align.y() == Align::Min),
        },
    }
}

/// Квадрат веера со стороной `side` в углу `q` области `area` (R-F4).
#[must_use]
pub(crate) fn corner_square(area: Rect, side: f32, q: Quadrant) -> Rect {
    let align = match q {
        Quadrant::TopLeft => Align2::LEFT_TOP,
        Quadrant::TopRight => Align2::RIGHT_TOP,
        Quadrant::BottomLeft => Align2::LEFT_BOTTOM,
        Quadrant::BottomRight => Align2::RIGHT_BOTTOM,
    };
    align.align_size_within_rect(Vec2::splat(side), area)
}

/// Веер из угла (спека §9.3): до 7 ячеек-четырёхугольников веером от
/// восьмигранного хаба в углу области.
///
/// ```no_run
/// # fn f(ui: &mut egui::Ui, state: &mut egui_radial::RadialState) {
/// use egui_radial::{Corner, Fan, Node, Radial};
/// let radial = Radial::new().node(Node::new("Обзор", 1)).node(Node::new("Поиск", 2));
/// let out = Fan::new("tools").corner(Corner::BottomRight).show(ui, &radial, state);
/// # let _ = out;
/// # }
/// ```
///
/// Квадрат веера (сторона 304 pt при масштабе 1, меньше — ужимается вместе
/// с областью) встаёт в угол доступной области по [`Self::corner`]; дети
/// раскрытой ячейки могут занимать всю область. Название и подсказка
/// наведённого — в карточке в выемке подложки (не поместилась — строка
/// состояния); подписи ячеек — по [`Self::labels`] под значком, если
/// помещаются у всех ячеек. Клавиатура — как у [`crate::Orbit`]: стрелки
/// ходят по ячейкам (направление — по ходу веера), стрелка «наружу» — к детям
/// раскрытой ячейки.
#[derive(Clone, Debug)]
#[must_use]
pub struct Fan<'a> {
    pub(crate) core: Core<'a>,
    corner: Corner,
    children: FanChildren,
}

impl<'a> Fan<'a> {
    /// Веер с солью `id` и 7 ячейками. У встроенных размещений `Id`
    /// экземпляра — `ui.scope_id().with_salt(IdSalt::new(id))`; два
    /// экземпляра на одном `Id` в одном проходе — паника в debug.
    pub fn new(id: impl AsIdSalt) -> Self {
        Self {
            core: Core::new(id, 7),
            corner: Corner::Auto,
            children: FanChildren::default(),
        }
    }

    /// Угол веера (по умолчанию [`Corner::Auto`]).
    pub fn corner(mut self, corner: Corner) -> Self {
        self.corner = corner;
        self
    }

    /// Дети раскрытой ячейки (по умолчанию [`FanChildren::Plates`] —
    /// скошенные плашки сбоку; не помещаются в области — второй ряд).
    pub fn children(mut self, children: FanChildren) -> Self {
        self.children = children;
        self
    }
}

impl<'a> View<'a> for Fan<'a> {
    fn core(&self) -> &Core<'a> {
        &self.core
    }

    fn opts(&self) -> ViewOpts {
        ViewOpts {
            kind: ViewKind::Fan(self.children),
            slots: false,
            pan: false,
            lens: false,
            parallax: false,
            corner: self.corner,
            children: crate::arrange::ChildrenStyle::default(),
            plate: true,
            wheel: crate::arrange::wheel::WheelGeom::default(),
        }
    }
}

core_builders!(Fan);
placements!(Fan);

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    /// Умолчания и свои билдеры пишут поля вида.
    #[test]
    fn builders_write_core_and_opts() {
        let f = Fan::new("f");
        assert_eq!(f.core.capacity, 7);
        let o = f.opts();
        assert_eq!(o.kind, ViewKind::Fan(FanChildren::Plates));
        assert_eq!(o.corner, Corner::Auto);
        let f = f
            .corner(Corner::TopLeft)
            .children(FanChildren::Row)
            .capacity(5);
        let o = f.opts();
        assert_eq!(o.kind, ViewKind::Fan(FanChildren::Row));
        assert_eq!(o.corner, Corner::TopLeft);
        assert_eq!(f.core.capacity, 5);
    }

    /// R-F4: явный угол — сам; `Auto` — по якорю, иначе по выравниванию.
    #[test]
    fn quadrant_rules() {
        let area = Rect::from_min_size(pos2(0.0, 0.0), Vec2::splat(400.0));
        let q = |c, a, an| quadrant_for(c, a, an, area);
        assert_eq!(
            q(Corner::TopRight, Align2::LEFT_TOP, None),
            Quadrant::TopRight
        );
        assert_eq!(
            q(Corner::Auto, Align2::CENTER_CENTER, None),
            Quadrant::BottomRight
        );
        assert_eq!(q(Corner::Auto, Align2::LEFT_TOP, None), Quadrant::TopLeft);
        assert_eq!(q(Corner::Auto, Align2::RIGHT_TOP, None), Quadrant::TopRight);
        assert_eq!(
            q(Corner::Auto, Align2::LEFT_BOTTOM, None),
            Quadrant::BottomLeft
        );
        let tr = Some(pos2(390.0, 10.0));
        assert_eq!(q(Corner::Auto, Align2::LEFT_BOTTOM, tr), Quadrant::TopRight);
        let nan = Some(pos2(f32::NAN, 0.0));
        assert_eq!(q(Corner::Auto, Align2::LEFT_TOP, nan), Quadrant::TopLeft);
        let sq = corner_square(area, 100.0, Quadrant::BottomLeft);
        assert_eq!(
            sq,
            Rect::from_min_size(pos2(0.0, 300.0), Vec2::splat(100.0))
        );
    }
}
