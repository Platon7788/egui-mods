//! Колесо (спека §9.4, утверждённый дизайн v7 — раздел «УТВЕРЖДЁННЫЙ ДИЗАЙН»
//! плана этапов 3–4): восьмигранная полярная сетка вокруг центра.
//!
//! Углы — как везде в крейте: `0` вправо, `90` вниз (по часовой на экране),
//! позиция `0` — сверху (`−90`), далее по часовой через `45°`. Формы:
//!
//! - сектор — четырёхугольник (без срезов, v7) между двумя восьмиугольниками
//!   апофем [`WHEEL_R0`], [`WHEEL_R1`]: боковые стороны на лучах `±22,5°`,
//!   хорды — стороны восьмиугольников (перпендикулярны оси сектора);
//!   нарисованный сдвинут внутрь на `gap/2` с каждой стороны, **хит** — вся
//!   клетка (R-C3: мёртвых зазоров нет);
//! - центр — правильный восьмиугольник апофемы [`WHEEL_HUB_R`];
//! - плитки детей — четырёхугольники клина `W` с центром на угле сектора в
//!   полосе `K0..K1` (R-W4), делятся на `n` равных плиток;
//! - выноски (R-W5) — прямоугольные плашки со срезом `c` (малый, как у
//!   плашек веера) столбцом сбоку колеса с прямым указателем из трёх точек.
//!
//! Мера радиуса — апофема `oct_r(v) = max_k (v·u_k)` ([`geom::oct_r`]): все
//! пороги ([`wheel_pick`]) заданы в ней.
//!
//! Чистые функции: координаты **локальные** (центр колеса — начало
//! координат, ось `y` вниз), размеры — в pt при масштабе `k` ([`WheelDims`]).
//! Числа — таблица «Параметры» плана (константы ниже, pt при `k = 1`);
//! масштаб — от базы [`WHEEL_BASE`] (R-F3, R-W3).

use egui::{Align2, Pos2, Rect, Vec2, pos2, vec2};
use egui_mods_core::sanitize::{finite_or, non_negative_or};

use super::fan::facet_quad;
use super::{
    Arrangement, ChildDeco, ChildIn, ChildMode, ChildrenStyle, ChipAnchor, Decor, Dir, HubKind,
    LabelAnchor, Nav, NavHint, Params, Slot,
};
use crate::geom::{self, Poly, Shape};

// ---------------------------------------------------------------------------
// Параметры (pt при k = 1)
// ---------------------------------------------------------------------------

/// Апофема внутреннего восьмиугольника.
pub(crate) const WHEEL_R0: f32 = 58.0;
/// Апофема внешнего восьмиугольника.
pub(crate) const WHEEL_R1: f32 = 132.0;
/// Апофема центра-хаба.
pub(crate) const WHEEL_HUB_R: f32 = WHEEL_R0 - WHEEL_GAP;
/// Зазор между секторами и плитками, pt (не масштабируется)…
pub(crate) const WHEEL_GAP: f32 = 4.0;
/// …и в малом окне (`k <` [`WHEEL_GAP_K`]).
pub(crate) const WHEEL_GAP_SMALL: f32 = 3.0;
/// Масштаб, ниже которого зазор — [`WHEEL_GAP_SMALL`].
pub(crate) const WHEEL_GAP_K: f32 = 0.8;
/// Полоса плиток детей: внешняя хорда. Внутренняя — в зазоре `gap` от
/// внешней хорды сектора (макет v7: «ряды отделены тем же зазором g»), см.
/// [`WheelDims::new`].
pub(crate) const WHEEL_K1: f32 = WHEEL_R1 + 46.0;
/// Поле у края квадрата колеса, pt.
pub(crate) const WHEEL_MARGIN: f32 = 4.0;
/// Сторона квадрата колеса при `k = 1` (`2·(K1 + 4)` = 364).
pub(crate) const WHEEL_BASE: f32 = 2.0 * (WHEEL_K1 + WHEEL_MARGIN);
/// Позиций колеса.
pub(crate) const WHEEL_SLOTS: usize = 8;
/// Наименьшая ширина плитки по средней хорде, pt.
pub(crate) const TILE_MIN_W: f32 = 30.0;
/// Клин плиток: наименьший и наибольший, градусы (R-W4).
pub(crate) const TILE_WEDGE_MIN: f32 = 41.8;
pub(crate) const TILE_WEDGE_MAX: f32 = 86.8;
/// Плиток на странице вместе с «ещё…» (больше — 6 + «ещё…»).
pub(crate) const TILES_MAX: usize = 7;
/// Выноска: ширина, высота, зазор, срез (малый `c`, не масштабируется),
/// отступ от колеса, наименьшее место сбоку.
pub(crate) const CALL_W: f32 = 116.0;
pub(crate) const CALL_H: f32 = 24.0;
pub(crate) const CALL_GAP: f32 = 6.0;
pub(crate) const CALL_CUT: f32 = 3.0;
pub(crate) const CALL_OFFSET: f32 = 12.0;
pub(crate) const CALL_MIN_ROOM: f32 = 84.0;
/// Радиальный указатель выноски: от `R1 + 1` до `R1 + 6` (px).
const LEAD_FROM: f32 = 1.0;
const LEAD_TO: f32 = 6.0;
/// Пороги выбора (W3): смена сектора, гистерезис (порог детей — середина
/// зазора между сектором и плитками, `WheelDims::kid_r`).
pub(crate) const WHEEL_SWITCH_R: f32 = WHEEL_R1 + 14.0;
pub(crate) const WHEEL_HYST_R: f32 = WHEEL_R1 + 90.0;
/// Порог смещения жеста (W1).
pub(crate) const WHEEL_GESTURE_MIN: f32 = WHEEL_R0 - 8.0;
/// Колесо в `Callouts` без полосы плиток: за `R1` — отступ выноски и её
/// наименьшая ширина (R-W3, уточнение приёмки Task 16: у края окна столбец
/// иначе сужался бы до пустоты и выходил за рамку).
const CALL_EXTENT: f32 = WHEEL_R1 + CALL_OFFSET + CALL_MIN_ROOM;
/// Допуск «почти горизонтально» у столбца выносок (косинус сектора).
const SIDE_COS: f32 = 0.2;
/// Малость для знаков и делителей.
const EPS: f32 = 1e-4;

// ---------------------------------------------------------------------------
// Размеры
// ---------------------------------------------------------------------------

/// Размеры колеса при масштабе `k` (всё в pt, уже умножено на `k`; зазор,
/// зазор выносок и срез выносок — не масштабируются).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WheelDims {
    /// Масштаб `0 < k ≤ 1`.
    pub(crate) k: f32,
    pub(crate) r0: f32,
    pub(crate) r1: f32,
    pub(crate) hub_a: f32,
    pub(crate) gap: f32,
    pub(crate) k0: f32,
    pub(crate) k1: f32,
    /// Средняя хорда плиток (радиус якоря детей).
    pub(crate) k_mid: f32,
    pub(crate) tile_gap: f32,
    pub(crate) tile_min_w: f32,
    pub(crate) call_w: f32,
    pub(crate) call_h: f32,
    pub(crate) call_gap: f32,
    pub(crate) call_cut: f32,
    pub(crate) call_offset: f32,
    pub(crate) call_min_room: f32,
    pub(crate) kid_r: f32,
    pub(crate) switch_r: f32,
    pub(crate) hyst_r: f32,
    pub(crate) gesture_min: f32,
    /// Поле у края квадрата.
    pub(crate) margin: f32,
}

impl WheelDims {
    /// Размеры при масштабе `k` (мусор → 1; не больше 1, не меньше `0,01` —
    /// формы остаются невырожденными, класс уже `Hub`).
    #[must_use]
    pub(crate) fn new(k: f32) -> Self {
        let k = finite_or(k, 1.0).clamp(0.01, 1.0);
        let gap = if k < WHEEL_GAP_K {
            WHEEL_GAP_SMALL
        } else {
            WHEEL_GAP
        };
        Self {
            k,
            r0: WHEEL_R0 * k,
            r1: WHEEL_R1 * k,
            hub_a: WHEEL_HUB_R * k,
            gap,
            // Зазор сектор — плитки — тот же `gap`, что между секторами (не
            // масштабируется, как у веера).
            k0: WHEEL_R1 * k + gap,
            k1: WHEEL_K1 * k,
            k_mid: 0.5 * (WHEEL_R1 * k + gap + WHEEL_K1 * k),
            tile_gap: gap,
            tile_min_w: TILE_MIN_W * k,
            call_w: CALL_W * k,
            call_h: CALL_H * k,
            call_gap: CALL_GAP,
            call_cut: CALL_CUT,
            call_offset: CALL_OFFSET * k,
            call_min_room: CALL_MIN_ROOM * k,
            kid_r: WHEEL_R1 * k + 0.5 * gap,
            switch_r: WHEEL_SWITCH_R * k,
            hyst_r: WHEEL_HYST_R * k,
            gesture_min: WHEEL_GESTURE_MIN * k,
            margin: WHEEL_MARGIN * k,
        }
    }

    /// Сторона квадрата колеса с полосой плиток при этом масштабе.
    #[must_use]
    pub(crate) fn side(&self) -> f32 {
        2.0 * (self.k1 + self.margin)
    }

    /// Сторона квадрата колеса без полосы плиток — у `Callouts` (R-W3).
    #[must_use]
    pub(crate) fn side_callouts(&self) -> f32 {
        2.0 * CALL_EXTENT * self.k
    }
}

// ---------------------------------------------------------------------------
// Секторы
// ---------------------------------------------------------------------------

fn u(deg: f32) -> Vec2 {
    Vec2::angled(deg.to_radians())
}

/// Угол оси сектора `k`: позиция `0` — сверху (`−90`), далее по часовой.
#[must_use]
pub(crate) fn sector_deg(k: usize) -> f32 {
    -90.0 + 45.0 * (k % WHEEL_SLOTS) as f32
}

/// Позиция по углу `deg` (позиция `0` — сверху, по часовой); границы между
/// секторами — на `±22,5°` от осей. Не конечный угол — `0`.
#[must_use]
pub(crate) fn sector_of_angle(deg: f32) -> usize {
    let a = finite_or(deg, -90.0);
    ((a + 90.0 + 22.5) / 45.0).floor().rem_euclid(8.0) as usize % WHEEL_SLOTS
}

/// Вырожденная форма-заглушка (мусорные размеры): число форм обязано
/// совпасть с числом мест.
fn dot() -> Poly {
    geom::octagon(Pos2::ZERO, 0.5, 22.5)
}

fn quad(pts: [Vec2; 4]) -> Option<Poly> {
    Poly::new(&pts.map(|v| pos2(v.x, v.y)))
}

/// Хит сектора `k` (R-C3): вся клетка между лучами `±22,5°` от апофемы `r0`
/// до `r1`, без зазора. Восемь хитов покрывают полосу между восьмиугольниками
/// без зазоров и перекрытий.
#[must_use]
pub(crate) fn sector_hit(k: usize, d: &WheelDims) -> Poly {
    let m = sector_deg(k);
    quad(facet_quad(m - 22.5, m + 22.5, m, d.r0, d.r1, 0.0)).unwrap_or_else(dot)
}

/// Нарисованный сектор `k` (оракул тестов; рисование сдвигает боковые
/// стороны показанной формы тем же `gap/2`): боковые стороны сдвинуты внутрь на `gap/2`
/// (зазор с соседом постоянен), хорды — стороны восьмиугольников (R-W2).
#[cfg(test)]
#[must_use]
pub(crate) fn sector_drawn(k: usize, d: &WheelDims) -> Poly {
    let m = sector_deg(k);
    quad(facet_quad(m - 22.5, m + 22.5, m, d.r0, d.r1, d.gap)).unwrap_or_else(dot)
}

/// Хаб колеса — правильный восьмиугольник апофемы `hub_a` в начале координат.
#[must_use]
pub(crate) fn hub_poly(d: &WheelDims) -> Poly {
    geom::octagon(Pos2::ZERO, d.hub_a, 22.5)
}

// ---------------------------------------------------------------------------
// Плитки детей
// ---------------------------------------------------------------------------

/// Клин `n` плиток, градусы (R-W4): `clamp(n·(TILE_MIN_W + TILE_GAP)/K_mid,
/// TILE_WEDGE_MIN, TILE_WEDGE_MAX)` — при 1–3 детях сектор, дальше клин растёт
/// с числом детей.
#[must_use]
pub(crate) fn tiles_wedge(n: usize, d: &WheelDims) -> f32 {
    let w = (n as f32 * (d.tile_min_w + d.tile_gap) / d.k_mid.max(EPS)).to_degrees();
    finite_or(w, TILE_WEDGE_MIN).clamp(TILE_WEDGE_MIN, TILE_WEDGE_MAX)
}

/// Клин плитки `j` из `n` у сектора `k`: `(b0, b1, лицо)`, градусы. Лицо —
/// ось сектора, над которым лежит середина плитки (свой сектор или, у
/// широкого клина с 4+ детьми, соседний): хорды плитки параллельны внешней
/// хорде этого сектора, и зазор до него по всей хорде — ровно `gap`, как у
/// ряда детей макета v7 (`W.push({…, f: ca})`). Над чужим сектором хорда
/// плитки только дальше (угол до своей оси не меньше, чем до чужой), так что
/// зазор нигде не меньше `gap`. С хордами по оси самой плитки зазор крайних
/// плиток сходил на нет у угла (8 pt в середине, ≈ 0,3 pt у угла).
fn tile_wedge(k: usize, j: usize, n: usize, d: &WheelDims) -> (f32, f32, f32) {
    let n = n.max(1);
    let w = tiles_wedge(n, d);
    let step = w / n as f32;
    let m = sector_deg(k);
    let b0 = m - 0.5 * w + step * j.min(n - 1) as f32;
    let axis = b0 + 0.5 * step;
    let off = angle_diff(axis, m);
    let face = if off.abs() <= 22.5 {
        m
    } else {
        m + 45.0 * off.signum()
    };
    (b0, b0 + step, face)
}

/// Хит плитки `j` из `n` сектора `k`: клин плитки между хордами `K0`, `K1`
/// (перпендикулярными оси сектора под плиткой, см. [`tile_wedge`]) без
/// зазора.
#[must_use]
pub(crate) fn tile_hit(k: usize, j: usize, n: usize, d: &WheelDims) -> Poly {
    let (b0, b1, f) = tile_wedge(k, j, n, d);
    quad(facet_quad(b0, b1, f, d.k0, d.k1, 0.0)).unwrap_or_else(dot)
}

/// Нарисованная плитка (оракул тестов): с зазором `tile_gap` (стороны сдвинуты внутрь).
#[cfg(test)]
#[must_use]
pub(crate) fn tile_drawn(k: usize, j: usize, n: usize, d: &WheelDims) -> Poly {
    let (b0, b1, f) = tile_wedge(k, j, n, d);
    quad(facet_quad(b0, b1, f, d.k0, d.k1, d.tile_gap)).unwrap_or_else(dot)
}

// ---------------------------------------------------------------------------
// Выноски
// ---------------------------------------------------------------------------

/// Столбец выносок `n` детей сектора (R-W5): координаты — те же, что у
/// `center`, переданного в [`callouts`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Callouts {
    /// `+1` — столбец справа от колеса, `−1` — слева.
    pub(crate) side: f32,
    /// Прямоугольник всего столбца.
    pub(crate) rect: Rect,
    pub(crate) rows: usize,
    /// Сектор-родитель.
    pub(crate) sector: usize,
    /// Начало указателя — точка оси сектора на `R1 + 1`.
    pub(crate) leader_from: Pos2,
    center: Pos2,
    dir: Vec2,
    row_h: f32,
    row_gap: f32,
    cut: f32,
    lead_to: f32,
}

impl Callouts {
    /// Прямоугольник выноски `j` (без среза).
    #[must_use]
    pub(crate) fn row_rect(&self, j: usize) -> Rect {
        let top = self.rect.top() + j as f32 * (self.row_h + self.row_gap);
        Rect::from_min_size(
            pos2(self.rect.left(), top),
            vec2(self.rect.width(), self.row_h),
        )
    }

    /// Нарисованная выноска `j`: прямоугольник со срезом `c`.
    #[must_use]
    pub(crate) fn row_shape(&self, j: usize) -> Poly {
        let r = self.row_rect(j);
        geom::chamfer_corners(
            &[
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
            ],
            self.cut,
        )
        .unwrap_or_else(dot)
    }

    /// Прямой указатель к выноске `j`: радиальный отрезок `R1 + 1 .. R1 + 6`
    /// по оси сектора и прямая к ближнему краю выноски на её середине.
    #[must_use]
    pub(crate) fn leader(&self, j: usize) -> [Pos2; 3] {
        let r = self.row_rect(j);
        let x = if self.side > 0.0 { r.left() } else { r.right() };
        [
            self.leader_from,
            self.center + self.dir * self.lead_to,
            pos2(x, r.center().y),
        ]
    }
}

/// Столбец выносок для `n` детей сектора `k` у колеса с центром `center` в
/// рамке `bounds` (R-W5). Сторона — по косинусу оси сектора (`> 0,2` —
/// справа, `< −0,2` — слева, иначе где больше места; меньше `CALL_MIN_ROOM` —
/// другая сторона, если указатель при этом не пересечёт колесо). Столбец
/// сдвигается по вертикали так, чтобы прямая от оси сектора до каждой
/// выноски шла по внешнюю сторону стороны восьмиугольника сектора (колесо не
/// пересекает), затем прижимается к рамке.
#[must_use]
pub(crate) fn callouts(k: usize, n: usize, d: &WheelDims, center: Pos2, bounds: Rect) -> Callouts {
    let center = pos2(finite_or(center.x, 0.0), finite_or(center.y, 0.0));
    let dir = u(sector_deg(k));
    let rows = n;
    let h = d.call_h;
    let total = if rows == 0 {
        0.0
    } else {
        rows as f32 * h + (rows - 1) as f32 * d.call_gap
    };
    let reach = d.r1 + d.call_offset;
    let lo = pos2(
        finite_or(bounds.min.x, 0.0).min(finite_or(bounds.max.x, 0.0)),
        finite_or(bounds.min.y, 0.0).min(finite_or(bounds.max.y, 0.0)),
    );
    let hi = pos2(
        finite_or(bounds.min.x, 0.0).max(finite_or(bounds.max.x, 0.0)),
        finite_or(bounds.min.y, 0.0).max(finite_or(bounds.max.y, 0.0)),
    );
    let room = |s: f32| {
        if s > 0.0 {
            hi.x - (center.x + reach)
        } else {
            (center.x - reach) - lo.x
        }
    };
    let mut side = if dir.x > SIDE_COS {
        1.0
    } else if dir.x < -SIDE_COS {
        -1.0
    } else if room(1.0) >= room(-1.0) {
        1.0
    } else {
        -1.0
    };
    // «Другая сторона» — только там, где указатель не пересечёт колесо
    // (столбец у вертикальных секторов).
    if room(side) < d.call_min_room && dir.x.abs() <= SIDE_COS && room(-side) > room(side) {
        side = -side;
    }
    let w = d.call_w.min(room(side).max(0.0));
    let x_near = center.x + side * reach;
    let (x0, x1) = if side > 0.0 {
        (x_near, x_near + w)
    } else {
        (x_near - w, x_near)
    };
    // Вертикаль: по оси сектора, затем условие «снаружи стороны сектора».
    let lead_to = d.r1 + LEAD_TO;
    let p1 = dir * lead_to;
    let mut top = p1.y - 0.5 * total;
    if rows > 0 {
        let xn = side * reach;
        let first = 0.5 * h;
        let last = total - 0.5 * h;
        if dir.y < -EPS {
            // Нижняя выноска не ниже `ymax` (в локальных координатах).
            let ymax = (xn * dir.x - lead_to) / -dir.y;
            top = top.min(ymax - last);
        } else if dir.y > EPS {
            let ymin = (lead_to - xn * dir.x) / dir.y;
            top = top.max(ymin - first);
        }
    }
    // Прижим к рамке (рамка важнее: столбец не должен выходить).
    let (ylo, yhi) = (lo.y - center.y, hi.y - center.y - total);
    top = if ylo > yhi {
        0.5 * (ylo + yhi)
    } else {
        top.clamp(ylo, yhi)
    };
    let rect = Rect::from_min_max(pos2(x0, center.y + top), pos2(x1, center.y + top + total));
    Callouts {
        side,
        rect,
        rows,
        sector: k % WHEEL_SLOTS,
        leader_from: center + dir * (d.r1 + LEAD_FROM),
        center,
        dir,
        row_h: h,
        row_gap: d.call_gap,
        cut: d.call_cut,
        lead_to,
    }
}

// ---------------------------------------------------------------------------
// Выбор под указателем
// ---------------------------------------------------------------------------

/// Геометрия детей сектора для [`wheel_pick`] (координаты — локальные, центр
/// колеса в нуле).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum KidsGeom {
    /// `n` плиток над сектором `k`.
    Tiles { k: usize, n: usize },
    /// Столбец выносок, посчитанный для центра в нуле.
    Callouts(Callouts),
}

/// Что под указателем: горячий сектор (с гистерезисом) и ребёнок.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pick {
    pub(crate) sector: Option<usize>,
    pub(crate) child: Option<usize>,
}

/// Угол вектора, градусы `−180..=180`.
fn angle_of(v: Vec2) -> f32 {
    v.y.atan2(v.x).to_degrees()
}

/// Разность углов `a − b` в `−180..=180`.
fn angle_diff(a: f32, b: f32) -> f32 {
    (a - b + 180.0).rem_euclid(360.0) - 180.0
}

/// Ребёнок сектора `s` под точкой `v` (радиус `r`, угол `ang`).
fn kid_at(kg: KidsGeom, v: Vec2, r: f32, ang: f32, gesture: bool, d: &WheelDims) -> Option<usize> {
    match kg {
        KidsGeom::Tiles { k, n } => {
            if n == 0 {
                return None;
            }
            let w = tiles_wedge(n, d);
            let off = angle_diff(ang, sector_deg(k));
            if off.abs() > 0.5 * w {
                return None;
            }
            let step = w / n as f32;
            let j = (((off + 0.5 * w) / step).floor().max(0.0) as usize).min(n - 1);
            if gesture {
                // «Смах»: без верхнего предела радиуса.
                return (r >= d.kid_r).then_some(j);
            }
            // Только по форме: хорды `K0`, `K1` по лицу плитки.
            let (_, _, f) = tile_wedge(k, j, n, d);
            let x = v.dot(u(f));
            (x >= d.k0 && x <= d.k1).then_some(j)
        }
        KidsGeom::Callouts(c) => {
            if c.rows == 0 {
                return None;
            }
            let pitch = c.row_h + c.row_gap;
            let by_y = |y: f32| {
                let j = ((y - c.rect.top() + 0.5 * c.row_gap) / pitch).floor();
                (j >= 0.0 && j < c.rows as f32).then_some(j as usize)
            };
            let in_x = v.x >= c.rect.left() && v.x <= c.rect.right();
            if !gesture {
                return if in_x { by_y(v.y) } else { None };
            }
            if r < d.kid_r {
                return None;
            }
            // «Смах»: у столбца — по высоте строки (в пределах столбца и
            // полстроки сверху и снизу), иначе — по углу от сектора.
            let beyond = c.side * v.x
                >= c.side * (c.rect.left() + c.rect.right()) * 0.5 - 0.5 * c.rect.width();
            let near =
                v.y >= c.rect.top() - 0.5 * c.row_h && v.y <= c.rect.bottom() + 0.5 * c.row_h;
            if beyond && near {
                let j = by_y(v.y.clamp(c.rect.top(), c.rect.bottom() - EPS));
                return j.or(Some(0));
            }
            let off = angle_diff(ang, sector_deg(c.sector));
            if off.abs() > 45.0 {
                return None;
            }
            let j =
                (((off + 45.0) / 90.0 * c.rows as f32).floor().max(0.0) as usize).min(c.rows - 1);
            Some(j)
        }
    }
}

/// Выбор под указателем `v` (от центра, в pt масштаба `d`), правила R-W6–R-W8:
///
/// 1. Дети горячего сектора под точкой (без `gesture` — по формам плиток и
///    выносок; с `gesture` — «смах»: при `oct_r ≥ KID_R` ребёнка выбирает
///    угол без верхнего предела радиуса, выноски — по высоте строки, ближе к
///    столбцу, иначе по углу от сектора); с `gesture` угол за клином плиток
///    горячего — соседний сектор с детьми.
/// 2. Иначе при `R0 ≤ oct_r ≤ SWITCH_R` — сектор по углу (смена сектора;
///    пустая позиция — ничего).
/// 3. Иначе горячий держится, пока `oct_r < HYST_R`; дальше — ничего.
///
/// `filled` — число занятых позиций (`0..=8`), `kids(s)` — дети сектора `s`
/// (`None` — без детей). Мусорная точка, `filled = 0`, `hot` вне занятых —
/// `Pick::default()`.
#[must_use]
pub(crate) fn wheel_pick(
    v: Vec2,
    hot: Option<usize>,
    filled: usize,
    kids: &dyn Fn(usize) -> Option<KidsGeom>,
    d: &WheelDims,
    gesture: bool,
) -> Pick {
    let filled = filled.min(WHEEL_SLOTS);
    if !(v.x.is_finite() && v.y.is_finite()) || filled == 0 {
        return Pick::default();
    }
    let hot = hot.filter(|&h| h < filled);
    let r = geom::oct_r(v);
    let ang = angle_of(v);
    let sec = sector_of_angle(ang);
    let try_kids = |s: usize| {
        kids(s)
            .and_then(|kg| kid_at(kg, v, r, ang, gesture, d))
            .map(|j| Pick {
                sector: Some(s),
                child: Some(j),
            })
    };
    if let Some(h) = hot
        && let Some(p) = try_kids(h)
    {
        return p;
    }
    if gesture && r >= d.kid_r {
        for s in [
            sec,
            (sec + 1) % WHEEL_SLOTS,
            (sec + WHEEL_SLOTS - 1) % WHEEL_SLOTS,
        ] {
            if s < filled
                && Some(s) != hot
                && let Some(p) = try_kids(s)
            {
                return p;
            }
        }
    }
    if r >= d.r0 && r <= d.switch_r {
        return Pick {
            sector: (sec < filled).then_some(sec),
            child: None,
        };
    }
    Pick {
        sector: hot.filter(|_| r < d.hyst_r),
        child: None,
    }
}

// ---------------------------------------------------------------------------
// Прижим
// ---------------------------------------------------------------------------

/// Центр колеса, прижатый так, чтобы квадрат колеса (с полосой плиток у
/// `Tiles`, без неё у `Callouts` — R-W3) лежал в `host`; не помещается по оси
/// — центр рамки по этой оси. Мусор не паникует и не даёт не конечных чисел.
#[must_use]
pub(crate) fn wheel_clamp(center: Pos2, d: &WheelDims, style: ChildrenStyle, host: Rect) -> Pos2 {
    let side = match style {
        ChildrenStyle::Tiles => d.side(),
        ChildrenStyle::Callouts => d.side_callouts(),
    };
    geom::clamp_chip(center, Vec2::splat(non_negative_or(side, 0.0)), host, 0.0)
}

// ---------------------------------------------------------------------------
// Раскладка
// ---------------------------------------------------------------------------

/// Центр раскладки: мусорные координаты → ноль.
fn center_of(p: &Params<'_>) -> Pos2 {
    pos2(finite_or(p.center.x, 0.0), finite_or(p.center.y, 0.0))
}

/// Многоугольник, перенесённый из локальных координат (центр в нуле) к
/// центру `c` (вырождение — заглушка в центре).
fn at(poly: Poly, c: Pos2) -> Poly {
    poly.map(|p| p + c.to_vec2())
        .unwrap_or_else(|| geom::octagon(c, 0.5, 22.5))
}

/// Прямоугольник карточки названия внутри хаба: ширина — апофема хаба в обе
/// стороны, высота `0,3·a` в обе — углы лежат внутри восьмиугольника
/// (`(w + h)/√2 ≤ a`).
fn hub_card(c: Pos2, d: &WheelDims) -> Rect {
    let a = d.hub_a;
    let h = 0.3 * a;
    let w = a.min(std::f32::consts::SQRT_2 * a - h);
    Rect::from_center_size(c, vec2(2.0 * w, 2.0 * h))
}

/// Колесо (спека §9.4, R-W1–R-W8): до восьми мест по `45°` от верха по
/// часовой, хаб — восьмиугольник в центре, дети — плитки или выноски по
/// `Params::children`, раскрытие — «горячим» сектором ([`wheel_pick`]), а не
/// `RadialState::open`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct WheelArrangement;

impl Arrangement for WheelArrangement {
    fn fit_capacity(&self, _p: &Params<'_>) -> usize {
        WHEEL_SLOTS
    }

    /// Места `0..n` (не больше восьми) — позиции `0..n` сверху по часовой;
    /// остальные позиции пусты: не регистрируются и пропускают ввод.
    fn layout(&self, n: usize, p: &Params<'_>, out: &mut Vec<Slot>) {
        out.clear();
        let d = WheelDims::new(p.scale);
        let c = center_of(p);
        for i in 0..n.min(WHEEL_SLOTS) {
            let m = sector_deg(i);
            out.push(Slot {
                shape: Shape::Poly(at(sector_hit(i, &d), c)),
                angle: m.rem_euclid(360.0),
                label: LabelAnchor {
                    pos: c + u(m) * (0.5 * (d.r0 + d.r1)),
                    align: Align2::CENTER_CENTER,
                },
                chip: ChipAnchor {
                    center: c,
                    radius: d.k_mid,
                    angle: m.rem_euclid(360.0),
                },
                order: i,
                cell: None,
            });
        }
    }

    fn decor(&self, p: &Params<'_>) -> Decor {
        let d = WheelDims::new(p.scale);
        let c = center_of(p);
        Decor {
            hub: Shape::Poly(at(hub_poly(&d), c)),
            kind: HubKind::Button,
            card: Some(hub_card(c, &d)),
        }
    }

    /// Стрелки (R-W8): ←/→ — соседний сектор по кругу, ↑ — к детям
    /// раскрытого (горячего) сектора, ↓ из сектора — некуда (из детей —
    /// [`Self::chip_neighbor`]), Home/End — края.
    fn neighbor(&self, slots: &[Slot], i: usize, dir: Dir, hint: NavHint) -> Nav {
        let n = slots.len();
        if n == 0 || i >= n {
            return Nav::None;
        }
        match dir {
            Dir::Left => Nav::Slot((i + n - 1) % n),
            Dir::Right => Nav::Slot((i + 1) % n),
            Dir::Home => Nav::Slot(0),
            Dir::End => Nav::Slot(n - 1),
            Dir::Up if hint.open == Some(i) => Nav::IntoChips,
            Dir::Up | Dir::Down => Nav::None,
        }
    }

    /// Дети (R-W8): ↑ — следующий, ↓ — предыдущий, с первого — к сектору
    /// (`OutOfChips`); ←/→ — по кругу; Home/End — края.
    fn chip_neighbor(&self, j: usize, count: usize, dir: Dir) -> Nav {
        if count == 0 {
            return Nav::None;
        }
        let j = j.min(count - 1);
        match dir {
            Dir::Up if j + 1 < count => Nav::Chip(j + 1),
            Dir::Up => Nav::None,
            Dir::Down if j > 0 => Nav::Chip(j - 1),
            Dir::Down => Nav::OutOfChips,
            Dir::Left => Nav::Chip((j + count - 1) % count),
            Dir::Right => Nav::Chip((j + 1) % count),
            Dir::Home => Nav::Chip(0),
            Dir::End => Nav::Chip(count - 1),
        }
    }

    fn base_side(&self) -> f32 {
        WHEEL_BASE
    }

    /// Дети горячего сектора: плитки над ним (хиты клина `K0..K1`) или
    /// столбец выносок с прямым указателем (R-W4, R-W5).
    fn children(
        &self,
        c: &ChildIn<'_>,
        p: &Params<'_>,
        out: &mut Vec<Shape>,
        deco: &mut ChildDeco,
    ) {
        out.clear();
        let d = WheelDims::new(p.scale);
        let ctr = center_of(p);
        let k = c.slot_index % WHEEL_SLOTS;
        let n = c.count;
        match p.children {
            ChildrenStyle::Tiles => {
                out.extend((0..n).map(|j| Shape::Poly(at(tile_hit(k, j, n, &d), ctr))));
                deco.mode = ChildMode::Tiles;
            }
            ChildrenStyle::Callouts => {
                let co = callouts(k, n, &d, ctr, c.bounds);
                out.extend((0..n).map(|j| Shape::Poly(co.row_shape(j))));
                // Указатель — к строке, ближайшей к оси сектора по высоте.
                let li = (0..n).min_by(|&a, &b| {
                    let da = (co.row_rect(a).center().y - co.leader_from.y).abs();
                    let db = (co.row_rect(b).center().y - co.leader_from.y).abs();
                    da.total_cmp(&db)
                });
                deco.leader = li.map(|j| (co.leader(j), j));
                deco.mode = ChildMode::Callouts;
            }
        }
    }

    fn kids_page(&self) -> Option<usize> {
        Some(TILES_MAX)
    }
}

#[cfg(test)]
mod tests;
