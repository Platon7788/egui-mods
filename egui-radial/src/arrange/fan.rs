//! Веер (спека §9.3, утверждённый дизайн v7 — раздел «УТВЕРЖДЁННЫЙ ДИЗАЙН»
//! плана этапов 3–4): огранённая полярная сетка в четверти от угла рамки.
//!
//! Всё строится в локальной четверти (R-F1: угол `φ` от `0` вдоль
//! горизонтального края до `90` вдоль вертикального, экран `= хаб + (sx·x,
//! sy·y)`, [`Facing`]) и отражается знаками — без веток по углу. Формы — как
//! в макете (`v5_core.js`: `rayChord`, `facetQuad`, `fanPlate`, `fanCard5`,
//! `fanKidRow5`, `fanKidPlates5`; `v7_build.py`: `bevelSel`, `fitQ`):
//!
//! - ячейка — четырёхугольник клина `90/n` без срезов: стороны параллельны
//!   лучам и сдвинуты внутрь на `g/2`, две хорды перпендикулярны оси клина
//!   (апофемы `a0`, `a1`);
//! - хит ячейки — вся клетка (R-C3): между лучами клина от `a0 − p` до
//!   внешнего края подложки `a1 + p`;
//! - хаб — правильный восьмиугольник (апофема `hub_a`), вырез подложки —
//!   восьмиугольник `hub_a + g` ([`Cutout::Step`]);
//! - подложка — оффсет: боковые стороны в `m = p − g/2` от крайних лучей,
//!   внешняя ломаная — хорды ячеек (над рядом детей — хорды детей) на `+p`,
//!   выпуклые углы — фаска «ровный отступ» (`bevelSel`, в `p` от вершины
//!   формы); выпуклые части — клинья между лучами из хаба (Ф2 спайка), у
//!   вогнутой вершины ступени ряда — шов по биссектрисе её угла;
//! - дети — второй ряд четырёхугольников на тех же лучах (`Row`) или столбец
//!   скошенных плашек сбоку с линией-указателем (`Plates`), R-F7.
//!
//! Числа — таблица «Параметры» плана, заполненная по макету v7 (константы
//! ниже); масштаб `k` — от базы [`FAN_BASE`] (R-F3), подгонка — как
//! `fanScale5` макета (`k` уменьшается шагом 0,01, пока веер не войдёт в
//! сторону квадрата).

use egui::{Align2, Pos2, Rect, Vec2, pos2, vec2};
use egui_mods_core::sanitize::finite_or;

use super::{
    Arrangement, Backdrop, ChildDeco, ChildIn, ChildKind, ChildMode, ChipAnchor, ChipNav, Decor,
    Dir, Fold, HubKind, LabelAnchor, Nav, NavHint, Params, Slot,
};
use crate::geom::{self, Facing, Plate, Poly, Shape};

// ---------------------------------------------------------------------------
// Параметры (макет v7, pt при k = 1)
// ---------------------------------------------------------------------------

/// Зазор между соседними формами, pt (не масштабируется)…
pub(crate) const FAN_GAP: f32 = 4.0;
/// …и в малом окне (`k <` [`FAN_GAP_K`]).
pub(crate) const FAN_GAP_SMALL: f32 = 3.0;
/// Масштаб, ниже которого зазор — [`FAN_GAP_SMALL`].
pub(crate) const FAN_GAP_K: f32 = 0.8;
/// Отступ подложки от форм (и от выреза), pt.
pub(crate) const FAN_PAD: f32 = 6.0;
/// Малый срез `c` (карточка, скошенные плашки), pt.
pub(crate) const FAN_CUT: f32 = 3.0;
/// Внутренняя хорда ячеек `a0 = round(142·k)`.
pub(crate) const FAN_R_IN: f32 = 142.0;
/// Высота ячейки `a1 − a0 = round(max(44, 54·k))`.
pub(crate) const FAN_BAND: f32 = 54.0;
pub(crate) const FAN_BAND_MIN: f32 = 44.0;
/// Высота второго ряда `a3 − a2 = round(max(38, 46·k))`; `a2 = a1 + g`.
pub(crate) const FAN_KID_D: f32 = 46.0;
pub(crate) const FAN_KID_D_MIN: f32 = 38.0;
/// Апофема хаба-восьмиугольника: 26, при `k <` [`FAN_HUB_K`] — 22.
pub(crate) const FAN_HUB_A: f32 = 26.0;
pub(crate) const FAN_HUB_A_SMALL: f32 = 22.0;
pub(crate) const FAN_HUB_K: f32 = 0.75;
/// Центр хаба от угла квадрата: `ceil(hub_a + 12)` (38 / 34).
pub(crate) const FAN_HUB_MARGIN: f32 = 12.0;
/// Поле квадрата за внешним краем подложки, pt.
pub(crate) const FAN_MARGIN: f32 = 4.0;
/// Наименьшая ширина ячейки по средней хорде (без зазора) — ёмкость.
pub(crate) const FAN_CELL_MIN_W: f32 = 32.0;
/// Ребёнок ряда делит клин родителя, пока не уже этого (`G5.kmin`); иначе —
/// по ребёнку на ячейку сетки.
pub(crate) const FAN_KID_MIN_W: f32 = 34.0;
/// Детей во втором ряду без плашек (правило `Auto`, R-F7).
pub(crate) const FAN_ROW_MAX: usize = 4;
/// Детей на странице вместе с «ещё…» (R-C4).
pub(crate) const FAN_KIDS_PAGE: usize = 6;
/// Ёмкость веера.
pub(crate) const FAN_CAP_MIN: usize = 3;
pub(crate) const FAN_CAP_MAX: usize = 7;
/// Ячеек раскладывается не больше (защита от враждебного `n`).
pub(crate) const FAN_N_MAX: usize = 16;
/// Наименьший масштаб макета; ниже веер ужимается равномерно.
pub(crate) const FAN_K_MIN: f32 = 0.5;
/// Карточка названия в выемке: высота, ширина (`fanCard5`).
pub(crate) const FAN_CARD_H: f32 = 36.0;
pub(crate) const FAN_CARD_MIN_W: f32 = 64.0;
pub(crate) const FAN_CARD_MAX_W: f32 = 128.0;
/// Скошенные плашки детей: ширина (при `k < 0,8` — 112), высота; зазор — `g`.
pub(crate) const PLATE_W: f32 = 128.0;
pub(crate) const PLATE_W_SMALL: f32 = 112.0;
pub(crate) const PLATE_H: f32 = 26.0;
/// Плашки от края рамки, pt.
pub(crate) const PLATE_MARGIN: f32 = 4.0;
/// Фаска «ровный отступ» не ставится у вершин тупее `2·75°`.
const BEVEL_MAX_HALF_DEG: f32 = 75.0;
/// Бейдж: форма сжимается на столько (острый угол без среза, `QPAD`)…
const BADGE_INSET: f32 = 1.5;
/// …и рамка бейджа отстоит от неё ещё на столько.
const BADGE_PAD: f32 = 1.5;
/// Вырез подложки у хаба.
pub(crate) const FAN_CUTOUT: Cutout = Cutout::Step;

/// Сторона квадрата веера при `k = 1` — [`fan_extent`]`(1)` (тест
/// `fan_extent_and_capacity`): хаб в `inset = 38` от угла, подложка с рядом
/// детей при трёх ячейках (наибольший вынос) `E = (a3 + p + m·sin 15°) /
/// cos 15°`, поле 4.
pub(crate) const FAN_BASE: f32 = 303.961_3;

/// Вырез подложки вокруг хаба.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cutout {
    /// Одна хорда, перпендикулярная биссектрисе веера.
    #[cfg_attr(not(test), expect(dead_code, reason = "утверждён вырез по хабу"))]
    Chord,
    /// По восьмиугольнику `хаб + g` (утверждённый вид).
    Step,
}

/// Дети раскрытой ячейки веера ([`crate::Fan::children`], утверждённый вид).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum FanChildren {
    /// Столбец скошенных плашек сбоку веера с прямой линией-указателем (не
    /// помещается в области — второй ряд). Умолчание.
    #[default]
    Plates,
    /// Второй ряд четырёхугольников над ячейкой на ступени подложки.
    Row,
    /// По правилам: второй ряд — до 4 детей без переключателей и шагов,
    /// если подписи помещаются целиком; иначе плашки, если столбец
    /// помещается; иначе второй ряд с сокращениями.
    Auto,
}

/// Подписи второго ряда — одна на весь ряд (R-F7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowLabels {
    /// Значок над именем.
    Stack,
    /// Только имя.
    Text,
    /// Значок и сокращение (не помещается — только значок).
    Abbr,
}

// ---------------------------------------------------------------------------
// Размеры
// ---------------------------------------------------------------------------

/// Размеры веера при масштабе `k` (всё в pt, уже умножено на `s`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FanDims {
    /// Масштаб макета после подгонки (`FAN_K_MIN..=1`).
    pub(crate) k: f32,
    /// Равномерное ужатие ниже [`FAN_K_MIN`] (1 — нет).
    pub(crate) s: f32,
    /// Зазор, отступ подложки, отступ её сторон от крайних лучей (`p − g/2`),
    /// малый срез.
    pub(crate) g: f32,
    pub(crate) p: f32,
    pub(crate) m: f32,
    pub(crate) cut: f32,
    /// Апофема хаба, апофема выреза (`hub_a + g`), центр хаба от угла.
    pub(crate) hub_a: f32,
    pub(crate) cut_a: f32,
    pub(crate) inset: f32,
    /// Хорды ячеек `a0`, `a1` и второго ряда `KP0 = a1 + g`, `KP1`.
    pub(crate) a0: f32,
    pub(crate) a1: f32,
    pub(crate) kp0: f32,
    pub(crate) kp1: f32,
    /// Полоса хитов `Rb0 = a0 − p`, `Rb1 = a1 + p` (внешний край подложки) и
    /// внешний край подложки над рядом `a3 + p`.
    pub(crate) rb0: f32,
    pub(crate) rb1: f32,
    pub(crate) rk1: f32,
    /// Средняя хорда ряда (`K_mid`, радиус якоря чипов).
    pub(crate) k_mid: f32,
    /// Плашки детей.
    pub(crate) plate_w: f32,
    pub(crate) plate_h: f32,
}

/// Размеры по макету при масштабе `k` (`fanDims5`; мусор → 1, ниже
/// [`FAN_K_MIN`] — равномерное ужатие размеров `k = 0,5`).
#[must_use]
pub(crate) fn fan_dims(k: f32) -> FanDims {
    let k = finite_or(k, 1.0).clamp(0.0, 1.0);
    if k >= FAN_K_MIN {
        mock_dims(k, 1.0)
    } else {
        // Не ноль: формы остаются невырожденными (класс уже `Hub`).
        mock_dims(FAN_K_MIN, (k / FAN_K_MIN).max(0.01))
    }
}

fn mock_dims(k: f32, s: f32) -> FanDims {
    let g = if k < FAN_GAP_K {
        FAN_GAP_SMALL
    } else {
        FAN_GAP
    };
    let p = FAN_PAD;
    let hub_a = if k < FAN_HUB_K {
        FAN_HUB_A_SMALL
    } else {
        FAN_HUB_A
    };
    let a0 = (FAN_R_IN * k).round();
    let a1 = a0 + (FAN_BAND * k).max(FAN_BAND_MIN).round();
    let a2 = a1 + g;
    let a3 = a2 + (FAN_KID_D * k).max(FAN_KID_D_MIN).round();
    let plate_w = if k < FAN_GAP_K {
        PLATE_W_SMALL
    } else {
        PLATE_W
    };
    FanDims {
        k,
        s,
        g: g * s,
        p: p * s,
        m: (p - 0.5 * g) * s,
        cut: FAN_CUT * s,
        hub_a: hub_a * s,
        cut_a: (hub_a + g) * s,
        inset: (hub_a + FAN_HUB_MARGIN).ceil() * s,
        a0: a0 * s,
        a1: a1 * s,
        kp0: a2 * s,
        kp1: a3 * s,
        rb0: (a0 - p) * s,
        rb1: (a1 + p) * s,
        rk1: (a3 + p) * s,
        k_mid: 0.5 * (a2 + a3) * s,
        plate_w: plate_w * s,
        plate_h: PLATE_H * s,
    }
}

/// Сторона квадрата веера при масштабе `k`: хаб в `inset` от угла, вынос
/// подложки с рядом детей при трёх ячейках и поле [`FAN_MARGIN`].
#[must_use]
pub(crate) fn fan_extent(k: f32) -> f32 {
    let d = fan_dims(k);
    let half = 15_f32.to_radians();
    d.inset + (d.rk1 + d.m * half.sin()) / half.cos() + FAN_MARGIN * d.s
}

/// Размеры, при которых веер входит в сторону `side` (`fanScale5`: `k` от 1
/// шагом 0,01; ниже 0,5 — равномерное ужатие). Мусор → `k = 1`.
#[must_use]
pub(crate) fn fan_fit(side: f32) -> FanDims {
    let side = if side.is_finite() && side >= 0.0 {
        side
    } else {
        FAN_BASE
    };
    for i in (50..=100).rev() {
        let k = i as f32 / 100.0;
        if fan_extent(k) <= side + 1e-3 {
            return fan_dims(k);
        }
    }
    fan_dims(FAN_K_MIN * side / fan_extent(FAN_K_MIN))
}

// ---------------------------------------------------------------------------
// Полярная сетка (формулы макета)
// ---------------------------------------------------------------------------

fn u(deg: f32) -> Vec2 {
    Vec2::angled(deg.to_radians())
}

pub(super) fn cross(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

/// `rayChord`: точка прямой, параллельной лучу `b` и сдвинутой по нормали
/// (в сторону роста угла) на `h`, на хорде `{v·u(f) = a}`.
#[must_use]
pub(crate) fn ray_chord(b: f32, h: f32, f: f32, a: f32) -> Vec2 {
    let (ub, n, uf) = (u(b), u(b + 90.0), u(f));
    let t = (a - h * n.dot(uf)) / ub.dot(uf);
    ub * t + n * h
}

/// `lineX`: пересечение хорд `{v·u(fa) = aa}` и `{v·u(fb) = ab}`.
fn line_x(fa: f32, aa: f32, fb: f32, ab: f32) -> Vec2 {
    let (a, b) = (u(fa), u(fb));
    let det = cross(a, b);
    vec2((aa * b.y - ab * a.y) / det, (a.x * ab - b.x * aa) / det)
}

/// `facetQuad`: четырёхугольник клина `[b0, b1]` с хордами по оси `f` на
/// апофемах `a0`, `a1` и зазором `g`. Порядок: внутренняя и внешняя у `b0`,
/// внешняя и внутренняя у `b1`.
#[must_use]
pub(crate) fn facet_quad(b0: f32, b1: f32, f: f32, a0: f32, a1: f32, g: f32) -> [Vec2; 4] {
    let h = 0.5 * g;
    [
        ray_chord(b0, h, f, a0),
        ray_chord(b0, h, f, a1),
        ray_chord(b1, -h, f, a1),
        ray_chord(b1, -h, f, a0),
    ]
}

/// Локальный многоугольник → проверенный экранный.
fn to_poly(f: &Facing, pts: &[Vec2]) -> Option<Poly> {
    let mut buf = [Pos2::ZERO; geom::POLY_MAX];
    if pts.len() > geom::POLY_MAX {
        return None;
    }
    for (o, &v) in buf.iter_mut().zip(pts) {
        *o = f.to_screen(v);
    }
    Poly::new(&buf[..pts.len()])
}

/// Экранный угол локального направления `deg` (соглашение `geom`, `0..360`).
fn screen_angle(f: &Facing, deg: f32) -> f32 {
    let v = f.to_screen(u(deg)) - f.to_screen(Vec2::ZERO);
    v.y.atan2(v.x).to_degrees().rem_euclid(360.0)
}

// ---------------------------------------------------------------------------
// Веер в квадрате
// ---------------------------------------------------------------------------

/// Веер в квадрате раскладки: размеры, ориентация с вершиной в хабе, число
/// ячеек, клин ячейки и размах (при `n < 3` клин — как у трёх, веер уже).
#[derive(Clone, Copy, Debug)]
pub(crate) struct FanFrame {
    pub(crate) d: FanDims,
    pub(crate) f: Facing,
    pub(crate) n: usize,
    pub(crate) wedge: f32,
    pub(crate) span: f32,
    pub(crate) square: Rect,
}

impl FanFrame {
    /// Клин ячейки `i`: `(b0, b1, ось)`.
    #[must_use]
    pub(crate) fn cell(&self, i: usize) -> (f32, f32, f32) {
        let b0 = i as f32 * self.wedge;
        (b0, b0 + self.wedge, b0 + 0.5 * self.wedge)
    }

    /// Хаб на экране.
    #[must_use]
    pub(crate) fn hub(&self) -> Pos2 {
        self.f.to_screen(Vec2::ZERO)
    }
}

/// Веер раскладки с `n` ячейками: сторона квадрата `k·FAN_BASE` (мусорный
/// `k` → 1, нулевой — наименьший веер), хаб в углу квадрата по
/// `Params::quadrant` на `inset`.
#[must_use]
pub(crate) fn fan_frame(p: &Params<'_>, n: usize) -> FanFrame {
    let k = if p.scale.is_finite() && p.scale >= 0.0 {
        p.scale.min(1.0)
    } else {
        1.0
    };
    let side = k * FAN_BASE;
    let d = fan_fit(side);
    let center = pos2(finite_or(p.center.x, 0.0), finite_or(p.center.y, 0.0));
    let signs = p.quadrant.facing(Pos2::ZERO);
    let sgn = vec2(signs.sx, signs.sy);
    let corner = center - sgn * (0.5 * side);
    let hub = corner + sgn * d.inset;
    let n = n.min(FAN_N_MAX);
    let wedge = 90.0 / n.max(FAN_CAP_MIN) as f32;
    FanFrame {
        d,
        f: p.quadrant.facing(hub),
        n,
        wedge,
        span: wedge * n as f32,
        square: Rect::from_center_size(center, Vec2::splat(side)),
    }
}

/// Нарисованная ячейка `i` из `n` — четырёхугольник с зазором (без срезов,
/// утверждённый дизайн).
#[must_use]
pub(crate) fn cell_drawn(i: usize, n: usize, d: &FanDims, f: &Facing) -> Option<Poly> {
    let wedge = 90.0 / n.clamp(FAN_CAP_MIN, FAN_N_MAX) as f32;
    let b0 = i as f32 * wedge;
    to_poly(
        f,
        &facet_quad(b0, b0 + wedge, b0 + 0.5 * wedge, d.a0, d.a1, d.g),
    )
}

// ---------------------------------------------------------------------------
// Подложка: контур и выпуклые части
// ---------------------------------------------------------------------------

/// Вершин в рабочем буфере контура и частей (подложка колеса — тоже).
pub(super) const RING: usize = 40;

/// Многоугольник в локальных координатах (без выделений) и маска выпуклых
/// вершин контура (фаска «ровный отступ»).
#[derive(Clone, Copy)]
pub(super) struct Ring {
    pub(super) p: [Vec2; RING],
    pub(super) cv: [bool; RING],
    pub(super) n: usize,
}

impl Ring {
    pub(super) fn new() -> Self {
        Self {
            p: [Vec2::ZERO; RING],
            cv: [false; RING],
            n: 0,
        }
    }

    pub(super) fn push(&mut self, v: Vec2, cv: bool) {
        if self.n < RING && v.x.is_finite() && v.y.is_finite() {
            self.p[self.n] = v;
            self.cv[self.n] = cv;
            self.n += 1;
        }
    }

    pub(super) fn pts(&self) -> &[Vec2] {
        &self.p[..self.n]
    }
}

/// Отрезок внешней ломаной подложки: клин `[b0, b1]`, ось хорды `f`, апофема
/// внешнего края `a` (уже с `+p`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Seg {
    b0: f32,
    b1: f32,
    f: f32,
    a: f32,
}

/// Отрезков внешней ломаной не больше.
const SEG_MAX: usize = FAN_N_MAX + 2;

/// Выход прямой `o + t·dir` из выпуклого многоугольника (`lineConvex`).
fn line_exit(poly: &[Vec2], o: Vec2, dir: Vec2) -> Option<Vec2> {
    let mut tb = f32::NEG_INFINITY;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let e = b - a;
        let den = cross(dir, e);
        if den.abs() < 1e-12 {
            continue;
        }
        let w = a - o;
        let (t, s) = (cross(w, e) / den, cross(w, dir) / den);
        if (-1e-6..=1.0 + 1e-6).contains(&s) && t > tb {
            tb = t;
        }
    }
    tb.is_finite().then(|| o + dir * tb)
}

/// Контур подложки (`fanPlate` макета с размахом `span`): боковые стороны в
/// `m` от лучей `0` и `span`, внешняя ломаная по `segs`, вырез `cutout`;
/// маска — выпуклые вершины внешней стороны.
fn plate_ring(segs: &[Seg], span: f32, d: &FanDims, cutout: Cutout) -> Ring {
    let mut r = Ring::new();
    let (Some(&first), Some(&last)) = (segs.first(), segs.last()) else {
        return r;
    };
    let m = d.m;
    let (o0, d0) = (vec2(0.0, -m), u(0.0));
    let (o1, d1) = (u(span + 90.0) * m, u(span));
    let oct = geom::octagon(Pos2::ZERO, d.cut_a, 22.5);
    let mut cut = [Vec2::ZERO; geom::POLY_MAX];
    for (c, q) in cut.iter_mut().zip(oct.points()) {
        *c = q.to_vec2();
    }
    let (x1, x2, inner) = match cutout {
        Cutout::Step => {
            let mut inner = [Vec2::ZERO; geom::POLY_MAX];
            let mut k = 0;
            for &v in &cut {
                if v.dot(u(90.0)) > -m + 0.01 && v.dot(u(span + 90.0)) < m - 0.01 {
                    inner[k] = v;
                    k += 1;
                }
            }
            let ang = |v: Vec2| v.y.atan2(v.x);
            inner[..k].sort_by(|a, b| ang(*b).total_cmp(&ang(*a)));
            (line_exit(&cut, o0, d0), line_exit(&cut, o1, d1), (inner, k))
        }
        Cutout::Chord => {
            let w = u(0.5 * span);
            let hit = |o: Vec2, dir: Vec2| {
                let den = dir.dot(w);
                (den.abs() > 1e-9).then(|| o + dir * ((d.cut_a - o.dot(w)) / den))
            };
            (hit(o0, d0), hit(o1, d1), ([Vec2::ZERO; geom::POLY_MAX], 0))
        }
    };
    let (Some(x1), Some(x2)) = (x1, x2) else {
        return r;
    };
    r.push(x1, false);
    r.push(ray_chord(0.0, -m, first.f, first.a), true);
    for w in segs.windows(2) {
        let (s, t, b) = (w[0], w[1], w[0].b1);
        if (s.a - t.a).abs() < 1e-6 {
            if (s.f - t.f).abs() > 1e-6 {
                r.push(line_x(s.f, s.a, t.f, t.a), true);
            }
        } else if s.a < t.a {
            r.push(ray_chord(b, -m, s.f, s.a), false);
            r.push(ray_chord(b, -m, t.f, t.a), true);
        } else {
            r.push(ray_chord(b, m, s.f, s.a), true);
            r.push(ray_chord(b, m, t.f, t.a), false);
        }
    }
    r.push(ray_chord(span, m, last.f, last.a), true);
    r.push(x2, false);
    for &v in &inner.0[..inner.1] {
        r.push(v, false);
    }
    r
}

/// Фаска «ровный отступ» (`bevelSel` v7): выпуклая вершина маски заменяется
/// отрезком, стоящим ровно в `p` от вершины формы внутри (катет ≤ 0,4
/// ребра); вершины тупее `2·75°` остаются.
fn bevel(src: &Ring, p: f32) -> Ring {
    let mut out = Ring::new();
    let n = src.n;
    for i in 0..n {
        let v = src.p[i];
        if !src.cv[i] {
            out.push(v, false);
            continue;
        }
        let (a, b) = (src.p[(i + n - 1) % n], src.p[(i + 1) % n]);
        let (la, lb) = ((a - v).length(), (b - v).length());
        if !(la > 0.0 && lb > 0.0) {
            out.push(v, false);
            continue;
        }
        let (ua, ub) = ((a - v) / la, (b - v) / lb);
        let h = ua.dot(ub).clamp(-1.0, 1.0).acos() * 0.5;
        if h > BEVEL_MAX_HALF_DEG.to_radians() {
            out.push(v, false);
            continue;
        }
        let leg = ((p / h.sin() - p) / h.cos()).min(la * 0.4).min(lb * 0.4);
        out.push(v + ua * leg, false);
        out.push(v + ub * leg, false);
    }
    out
}

/// Отсечение полуплоскостью `dist(v) ≥ 0` (Сазерленд — Ходжмен, ε = 1e-3,
/// как в спайке): соседняя часть считает точку шва с `−dist` и получает её
/// побитово той же.
fn clip(src: &Ring, dist: impl Fn(Vec2) -> f32) -> Ring {
    const EPS: f32 = 1e-3;
    let mut out = Ring::new();
    let n = src.n;
    for i in 0..n {
        let (a, b) = (src.p[(i + n - 1) % n], src.p[i]);
        let (da, db) = (dist(a), dist(b));
        let cut = a + (b - a) * (da / (da - db));
        if db >= -EPS {
            if da < -EPS && db > EPS {
                out.push(cut, false);
            }
            out.push(b, false);
        } else if da > EPS {
            out.push(cut, false);
        }
    }
    out
}

/// Удвоенная ориентированная площадь.
fn ring_area2(r: &Ring) -> f32 {
    let p = r.pts();
    (0..p.len())
        .map(|i| cross(p[i], p[(i + 1) % p.len()]))
        .sum()
}

/// Выпуклая часть на экран; невыпуклая (вогнутая вершина ступени ряда)
/// режется швом по биссектрисе вогнутого угла (рекомендация спайка) — обе
/// половины снова проверяются (глубина ≤ `depth`).
fn emit_convex(piece: &Ring, f: &Facing, depth: u8, out: &mut dyn FnMut(Poly)) {
    if piece.n < 3 {
        return;
    }
    if let Some(poly) = to_poly(f, piece.pts()) {
        out(poly);
        return;
    }
    if depth == 0 {
        return;
    }
    let s = ring_area2(piece).signum();
    let p = piece.pts();
    let n = p.len();
    for i in 0..n {
        let (a, v, b) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        let (ea, eb) = (v - a, b - v);
        let (la, lb) = (ea.length(), eb.length());
        if la <= 1e-6 || lb <= 1e-6 || s * cross(ea, eb) >= -1e-4 * la * lb {
            continue;
        }
        let w = -((a - v) / la + (b - v) / lb);
        if w.length() < 1e-6 {
            continue;
        }
        let line = |x: Vec2| cross(w, x - v);
        emit_convex(&clip(piece, line), f, depth - 1, out);
        emit_convex(&clip(piece, |x| -line(x)), f, depth - 1, out);
        return;
    }
}

/// Контур (с фаской) и выпуклые части подложки по отрезкам `segs`: части —
/// клинья между лучами из хаба (границы отрезков и лучи через вершины
/// выреза — биссектрисы его углов, Ф2). `outline` — контур на экране,
/// `part` — каждая часть.
fn build_plate(
    segs: &[Seg],
    span: f32,
    d: &FanDims,
    f: &Facing,
    cutout: Cutout,
    outline: &mut Option<Plate>,
    part: &mut dyn FnMut(Poly),
) {
    let ring = bevel(&plate_ring(segs, span, d, cutout), d.p);
    if ring.n < 3 {
        *outline = None;
        return;
    }
    let mut scr = [Pos2::ZERO; RING];
    for (o, &v) in scr.iter_mut().zip(ring.pts()) {
        *o = f.to_screen(v);
    }
    *outline = Plate::new(&scr[..ring.n]);
    // Швы: внутренние границы отрезков и лучи через вершины выреза.
    let mut seams = [0.0_f32; SEG_MAX + 2 * geom::POLY_MAX + 2];
    let mut k = 0;
    seams[k] = -45.0;
    k += 1;
    for s in &segs[..segs.len().saturating_sub(1)] {
        seams[k] = s.b1;
        k += 1;
    }
    if cutout == Cutout::Step {
        for &v in ring.pts() {
            let a = v.y.atan2(v.x).to_degrees();
            if (v.length() - d.cut_a / 22.5_f32.to_radians().cos()).abs() < 1e-3
                && a > 0.0
                && a < span
            {
                seams[k] = a;
                k += 1;
            }
        }
    }
    seams[k] = span + 45.0;
    k += 1;
    let seams = &mut seams[..k];
    seams.sort_by(f32::total_cmp);
    for w in 0..seams.len() - 1 {
        let (a0, a1) = (seams[w], seams[w + 1]);
        if (a1 - a0).abs() < 1e-3 {
            continue;
        }
        let (ua, ub) = (u(a0), u(a1));
        let p1 = clip(&ring, |v| cross(ua, v));
        let p2 = clip(&p1, |v| -cross(ub, v));
        emit_convex(&p2, f, 3, part);
    }
}

/// Отрезки подложки без ряда: по ячейке на отрезок, край `a1 + p`.
fn base_segs(fr: &FanFrame, out: &mut [Seg; SEG_MAX]) -> usize {
    let n = fr.n.min(SEG_MAX);
    for (i, s) in out.iter_mut().enumerate().take(n) {
        let (b0, b1, f) = fr.cell(i);
        *s = Seg {
            b0,
            b1,
            f,
            a: fr.d.rb1,
        };
    }
    n
}

/// Контур подложки без ряда детей на экране (для поиска места плашек,
/// оракулов и рисования).
fn base_outline(fr: &FanFrame, cutout: Cutout) -> Ring {
    let mut segs = [Seg {
        b0: 0.0,
        b1: 0.0,
        f: 0.0,
        a: 0.0,
    }; SEG_MAX];
    let k = base_segs(fr, &mut segs);
    bevel(&plate_ring(&segs[..k], fr.span, &fr.d, cutout), fr.d.p)
}

// ---------------------------------------------------------------------------
// Второй ряд
// ---------------------------------------------------------------------------

/// Клин второго ряда (`fanKidRow5`, обобщён): ячейки сетки делятся на `q`
/// равных подклиньев с осью хорды своей ячейки (хорды детей параллельны
/// хордам ячеек — зазор постоянный), дети занимают подклинья `start..start +
/// kids` подряд. `q = kids` и родитель целиком — дети делят клин родителя;
/// `q = 1` — по ячейке на ребёнка; детей больше ячеек — `q = ⌈kids/n⌉`
/// (как половины сектора колеса макета). `b0`, `wd` — клин ряда, градусы.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RowSpan {
    pub(crate) b0: f32,
    pub(crate) wd: f32,
    pub(crate) q: usize,
    pub(crate) start: usize,
    pub(crate) kids: usize,
    wedge: f32,
}

impl RowSpan {
    /// Клин ребёнка `j`: `(b0, b1, ось)` — ось хорды его ячейки.
    #[must_use]
    pub(crate) fn kid(&self, j: usize) -> (f32, f32, f32) {
        let q = self.q.max(1);
        let t = self.start + j;
        let cell = (t / q) as f32;
        let sw = self.wedge / q as f32;
        let b0 = cell * self.wedge + (t % q) as f32 * sw;
        (b0, b0 + sw, (cell + 0.5) * self.wedge)
    }
}

/// Клин ряда `kids` детей ячейки `cell` из `cells` (`fanKidRow5`): делят клин
/// родителя, пока ребёнок по средней хорде не уже [`FAN_KID_MIN_W`]; иначе —
/// по ячейке сетки на ребёнка (центр — родитель, у краёв сдвиг внутрь, как в
/// макете); детей больше ячеек — подклинья `⌈kids/n⌉` с центром у родителя.
#[must_use]
pub(crate) fn kid_row(cell: usize, cells: usize, kids: usize, d: &FanDims) -> RowSpan {
    let n = cells.clamp(1, FAN_N_MAX);
    let wedge = 90.0 / n.max(FAN_CAP_MIN) as f32;
    let ci = cell.min(n - 1);
    let m = kids.max(1);
    let wsub = 2.0 * d.k_mid * (0.5 * wedge / m as f32).to_radians().tan() - d.g;
    let (q, start) = if m == 1 || wsub >= FAN_KID_MIN_W * d.s {
        (m, ci * m)
    } else if m <= n {
        let (c, m_i, n_i) = (ci as isize, m as isize, n as isize);
        let s = if m % 2 == 1 {
            c - (m_i - 1) / 2
        } else if (ci as f32) < (n as f32 - 1.0) * 0.5 {
            c - m_i / 2 + 1
        } else {
            c - m_i / 2
        };
        (1, s.clamp(0, n_i - m_i) as usize)
    } else {
        let q = m.div_ceil(n);
        let total = (n * q) as isize;
        let s = (2 * (ci * q) as isize + q as isize - m as isize).div_euclid(2);
        (q, s.clamp(0, total - m as isize) as usize)
    };
    let mut row = RowSpan {
        b0: 0.0,
        wd: m as f32 * wedge / q as f32,
        q,
        start,
        kids: m,
        wedge,
    };
    row.b0 = row.kid(0).0;
    row
}

/// Отрезки подложки с рядом `row`: ячейка вне ряда — край `a1 + p`, под
/// рядом — `a3 + p`; ячейка, покрытая рядом частично, — два отрезка по её
/// оси (ступень внутри ячейки).
fn row_segs(fr: &FanFrame, row: &RowSpan, out: &mut [Seg; SEG_MAX]) -> usize {
    let d = &fr.d;
    let q = row.q.max(1);
    let sw = fr.wedge / q as f32;
    let (lo, hi) = (row.start, row.start + row.kids);
    let mut k = 0;
    let mut push = |s: Seg| {
        if k < SEG_MAX {
            out[k] = s;
            k += 1;
        }
    };
    for j in 0..fr.n {
        let (b0, b1, f) = fr.cell(j);
        let (c0, c1) = ((j * q).max(lo), (j * q + q).min(hi));
        if c0 >= c1 {
            push(Seg {
                b0,
                b1,
                f,
                a: d.rb1,
            });
            continue;
        }
        let x0 = b0 + (c0 - j * q) as f32 * sw;
        let x1 = b0 + (c1 - j * q) as f32 * sw;
        if x0 > b0 + 1e-4 {
            push(Seg {
                b0,
                b1: x0,
                f,
                a: d.rb1,
            });
        }
        push(Seg {
            b0: x0,
            b1: x1,
            f,
            a: d.rk1,
        });
        if x1 < b1 - 1e-4 {
            push(Seg {
                b0: x1,
                b1,
                f,
                a: d.rb1,
            });
        }
    }
    k
}

/// Ширина полосы подписи внутри формы на высоте `y0..y1` (обе строки
/// `hspan` внутри формы, сжатой на 2): наибольшая ширина подписи с центром
/// `cx`. Пусто — 0.
fn label_fit(poly: &Poly, cx: f32, y0: f32, y1: f32) -> f32 {
    let Some(inner) = geom::poly_inset(poly, 2.0) else {
        return 0.0;
    };
    let span = |y: f32| {
        let pts = inner.points();
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            if (a.y - y) * (b.y - y) <= 0.0 && a.y != b.y {
                let x = a.x + (y - a.y) * (b.x - a.x) / (b.y - a.y);
                lo = lo.min(x);
                hi = hi.max(x);
            }
        }
        (lo, hi)
    };
    let (l0, r0) = span(y0);
    let (l1, r1) = span(y1);
    let half = (cx - l0.max(l1)).min(r0.min(r1) - cx);
    if half.is_finite() {
        (2.0 * half - 2.0).max(0.0)
    } else {
        0.0
    }
}

/// Ширины подписи ребёнка ряда: значок над именем (полоса `y + 3..y + 16`
/// от центра) и только имя (`y ± 6,5`).
#[must_use]
pub(crate) fn kid_label_fits(poly: &Poly) -> (f32, f32) {
    let c = poly.centroid();
    (
        label_fit(poly, c.x, c.y + 3.0, c.y + 16.0),
        label_fit(poly, c.x, c.y - 6.5, c.y + 6.5),
    )
}

/// Подписи ряда — одна на весь ряд: значок над именем, если у всех имя
/// помещается в полосу под значком; иначе только имя; иначе сокращение.
#[must_use]
pub(crate) fn row_label_mode(widths: &[f32], fit_stack: &[f32], fit_text: &[f32]) -> RowLabels {
    let all = |fit: &[f32]| {
        widths.len() == fit.len()
            && widths
                .iter()
                .zip(fit)
                .all(|(w, f)| w.is_finite() && *w <= *f)
    };
    if all(fit_stack) {
        RowLabels::Stack
    } else if all(fit_text) {
        RowLabels::Text
    } else {
        RowLabels::Abbr
    }
}

/// Правило `Auto` (R-F7, утверждённый дизайн): второй ряд — до
/// [`FAN_ROW_MAX`] детей без шагов и переключателей и с подписями целиком;
/// иначе плашки, если столбец помещается вне подложки; иначе второй ряд
/// (сокращения).
#[must_use]
pub(crate) fn auto_children(
    count: usize,
    switchy: bool,
    labels: RowLabels,
    column_fits: bool,
) -> ChildMode {
    if count <= FAN_ROW_MAX && !switchy && labels != RowLabels::Abbr {
        ChildMode::Row
    } else if column_fits {
        ChildMode::Plates
    } else {
        ChildMode::Row
    }
}

// ---------------------------------------------------------------------------
// Плашки сбоку
// ---------------------------------------------------------------------------

/// Чётность пересечений (точка в простом многоугольнике).
fn parity(pts: &[Pos2], p: Pos2) -> bool {
    let mut inside = false;
    let mut j = pts.len().wrapping_sub(1);
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn segments_cross(a: Pos2, b: Pos2, c: Pos2, d: Pos2) -> bool {
    let o = |p: Pos2, q: Pos2, r: Pos2| cross(q - p, r - p).signum();
    o(a, b, c) != o(a, b, d) && o(c, d, a) != o(c, d, b)
}

/// Многоугольник и прямоугольник пересекаются (`polyBoxHit` макета).
fn poly_rect_hit(pts: &[Pos2], r: Rect) -> bool {
    let corners = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ];
    if corners.iter().any(|&c| parity(pts, c)) || pts.iter().any(|&p| r.contains(p)) {
        return true;
    }
    (0..pts.len()).any(|i| {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        (0..4).any(|j| segments_cross(a, b, corners[j], corners[(j + 1) % 4]))
    })
}

/// Смещения угла поиска места столбца от луча ячейки, градусы (макет).
const COLUMN_DD: [f32; 23] = [
    0.0, 6.0, -6.0, 12.0, -12.0, 18.0, -18.0, 24.0, -24.0, 32.0, -32.0, 40.0, -40.0, 50.0, -50.0,
    60.0, -60.0, 75.0, -75.0, 90.0, -90.0, 110.0, -110.0,
];

/// Столбец `kids` скошенных плашек у ячейки `cell` веера `fr` в рамке
/// `bounds` (`fanKidPlates5`): поиск вокруг луча ячейки (смещения
/// [`COLUMN_DD`], шаг радиуса 3), столбец с отступом `p` не задевает подложку
/// и хаб, целиком в рамке (отступ [`PLATE_MARGIN`]), ближе к внешней кромке
/// ячейки. Линия-указатель — два прямых отрезка: от середины внешней кромки
/// ячейки радиально за подложку, затем к ближайшей точке края столбца (на
/// боковой стороне — на уровне ближайшей плашки); второе — индекс этой
/// плашки. Места нет — `None`.
#[must_use]
pub(crate) fn plate_column(
    fr: &FanFrame,
    cell: usize,
    kids: usize,
    bounds: Rect,
) -> Option<(Rect, [Pos2; 3], usize)> {
    let d = &fr.d;
    if kids == 0 || fr.n == 0 || !bounds.is_finite() {
        return None;
    }
    let (_, _, fc) = fr.cell(cell.min(fr.n - 1));
    let (pw, ph, gp) = (d.plate_w, d.plate_h, d.g);
    let t = kids as f32 * ph + (kids - 1) as f32 * gp;
    let om = fr.f.to_screen(u(fc) * d.a1);
    let inner = bounds.shrink(PLATE_MARGIN);
    if !(inner.width() >= pw && inner.height() >= t) {
        return None;
    }
    let ring = base_outline(fr, FAN_CUTOUT);
    let mut plate = [Pos2::ZERO; RING];
    for (o, &v) in plate.iter_mut().zip(ring.pts()) {
        *o = fr.f.to_screen(v);
    }
    let plate = &plate[..ring.n];
    let hub = geom::octagon(fr.hub(), d.hub_a, 22.5);
    let hits = |r: Rect| poly_rect_hit(plate, r) || poly_rect_hit(hub.points(), r);
    let near = |r: Rect, p: Pos2| {
        (p - pos2(
            p.x.clamp(r.left(), r.right()),
            p.y.clamp(r.top(), r.bottom()),
        ))
        .length()
    };
    let mut best: Option<(Rect, f32)> = None;
    for dd in COLUMN_DD {
        let a = fc + dd;
        let mut rr = d.rb1 + 8.0 * d.s;
        while rr < d.a1 + 420.0 * d.s {
            let r = Rect::from_center_size(fr.f.to_screen(u(a) * rr), vec2(pw, t));
            rr += 3.0 * d.s;
            if hits(r.expand(d.p)) {
                continue;
            }
            if !inner.contains_rect(r) {
                break;
            }
            let sc = near(r, om) + dd.abs() * 0.3;
            if best.is_none_or(|(_, b)| sc < b) {
                best = Some((r, sc));
            }
            break;
        }
    }
    let (col, _) = best?;
    // Ближайшая точка края столбца; на боковой стороне — на уровне плашки.
    let mut np = pos2(
        om.x.clamp(col.left(), col.right()),
        om.y.clamp(col.top(), col.bottom()),
    );
    let item_y = |j: usize| col.top() + j as f32 * (ph + gp) + 0.5 * ph;
    let li = (0..kids)
        .min_by(|&a, &b| {
            (item_y(a) - np.y)
                .abs()
                .total_cmp(&(item_y(b) - np.y).abs())
        })
        .unwrap_or(0);
    if np.x == col.left() || np.x == col.right() {
        np.y = item_y(li);
    }
    // Колено: радиально от кромки ячейки за край подложки.
    let mut knee = fr.f.to_screen(u(fc) * (d.rb1 + gp));
    if (knee - om).length() >= (np - om).length() {
        knee = om.lerp(np, 0.5);
    }
    Some((col, [om, knee, np], li))
}

// ---------------------------------------------------------------------------
// Карточка и бейдж
// ---------------------------------------------------------------------------

/// Прямоугольник со срезом `c` (8 вершин, по часовой на экране от левого
/// конца верхней стороны) — плашки детей.
fn chamfer_rect(r: Rect, c: f32) -> Option<Poly> {
    geom::chamfer_corners(
        &[
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
        ],
        c,
    )
}

/// Карточка названия и подсказки в выемке подложки (`fanCard5`, R-F8):
/// прямоугольник высоты [`FAN_CARD_H`] в `g` от ячеек и в `p` от выреза и
/// сторон подложки, ширины `64..=128`, самый широкий и ближе к биссектрисе.
/// Ячеек меньше трёх (последняя страница) — клин ячейки тот же, что у трёх,
/// подложка уже (`span < 90°`): карточка ещё и в `g/2` внутрь от луча
/// `span` (боковой стороны подложки), а «ближе к биссектрисе» — к лучу
/// `span/2`; иначе она уходила бы за подложку (приёмка демо). `None` — не
/// помещается (строка состояния, R-F8) или ячеек нет.
#[must_use]
pub(crate) fn fan_card(d: &FanDims, f: &Facing, n: usize) -> Option<Rect> {
    if !(1..=FAN_N_MAX).contains(&n) {
        return None;
    }
    let wedge = 90.0 / n.max(FAN_CAP_MIN) as f32;
    let span = wedge * n as f32;
    // Нормаль боковой стороны `span` наружу и луч биссектрисы (только при
    // `span < 90°`: при 90° сторона — ось, её держит `x0 ≥ lo`, и счёт —
    // прежний, побитно).
    let narrow = span < 90.0;
    let side_n = u(span + 90.0);
    let mid = u(0.5 * span);
    let (h, lim, lo) = (FAN_CARD_H * d.s, d.a0 - d.g, 0.5 * d.g);
    let (wmin, wmax) = (FAN_CARD_MIN_W * d.s, FAN_CARD_MAX_W * d.s);
    // Вырез, расширенный на `p`: восьмиугольник с апофемой `cut_a + p`, его
    // стороны смотрят по осям и диагоналям — разделяющая ось среди них.
    let clear = d.cut_a + d.p;
    let c = d.cut;
    let r2 = std::f32::consts::FRAC_1_SQRT_2;
    let apart = |x0: f32, y0: f32, w: f32| {
        x0 >= clear
            || y0 >= clear
            || (x0 + y0 + c) * r2 >= clear
            || (x0 - (y0 + h) + c) * r2 >= clear
            || (y0 - (x0 + w) + c) * r2 >= clear
    };
    let step = 2.0 * d.s;
    // Лучи биссектрис ячеек: sin/cos — один раз, а не на каждый узел сетки.
    let mut rays = [Vec2::ZERO; FAN_N_MAX];
    for (j, ray) in rays.iter_mut().enumerate().take(n) {
        *ray = u((j as f32 + 0.5) * wedge);
    }
    let rays = &rays[..n];
    let mut best: Option<(f32, f32, f32, f32)> = None;
    let mut y0 = lo;
    while y0 <= lim {
        // Предел ширины по лучам при `x0 = 0`: от `x0` зависит только вычитаемое
        // (`min(vⱼ − x0) = min(vⱼ) − x0` точно: вычитание монотонно), поэтому
        // минимум по лучам — на строку, а не на узел.
        let reach = rays
            .iter()
            .fold(f32::INFINITY, |m, uf| m.min((lim - (y0 + h) * uf.y) / uf.x));
        let mut x0 = lo;
        while x0 <= lim {
            let w = reach - x0;
            // Ширина с ростом `x0` только убывает: дальше `wmin` не набрать.
            if w.partial_cmp(&wmin).is_none_or(std::cmp::Ordering::is_lt) {
                break;
            }
            let w = w.floor().min(wmax);
            // Угол карточки, ближний к стороне `span`, — левый дальний.
            let inside = !narrow || vec2(x0, y0 + h).dot(side_n) <= -lo;
            if inside && apart(x0, y0, w) {
                let off = if narrow {
                    let cc = vec2(x0 + 0.5 * w, y0 + 0.5 * h);
                    std::f32::consts::SQRT_2 * (cc.x * mid.y - cc.y * mid.x)
                } else {
                    (x0 + 0.5 * w) - (y0 + 0.5 * h)
                };
                let sc = w - 0.35 * off.abs();
                if best.is_none_or(|b| sc > b.3) {
                    best = Some((x0, y0, w, sc));
                }
            }
            x0 += step;
        }
        y0 += step;
    }
    let (x0, y0, w, _) = best?;
    Some(Rect::from_two_pos(
        f.to_screen(vec2(x0, y0)),
        f.to_screen(vec2(x0 + w, y0 + h)),
    ))
}

/// Бейдж размера `size` у вершины `corner` формы `cell` (`fitQ` макета без
/// перебора по сетке): форма сжимается на 1,5, рамка с полем 1,5 целиком в
/// ней и не задевает чернил значка `avoid`; из допустимых центров — ближайший
/// к вершине. Допустимые центры — выпуклая область `F` (рёбра сжатой формы,
/// сдвинутые внутрь на опору рамки `hx·|nx| + hy·|ny|`) без прямоугольника
/// `A` (значок, расширенный на полрамки); ближайшая к вершине точка `F \ A`
/// лежит среди вершин `F`, пересечений её рёбер с краями `A`, углов `A` и
/// проекций вершины на рёбра — они и перебираются (≤ 100 точек, без
/// выделений). Не помещается — `None`.
/// Не нашлось — ещё раз без сжатия (запасной путь `fitQ`).
#[must_use]
pub(crate) fn badge_box(cell: &Poly, corner: usize, size: Vec2, avoid: Rect) -> Option<Rect> {
    badge_in(cell, corner, size, avoid, BADGE_INSET)
        .or_else(|| badge_in(cell, corner, size, avoid, 0.0))
}

fn badge_in(cell: &Poly, corner: usize, size: Vec2, avoid: Rect, inset: f32) -> Option<Rect> {
    if !(size.x.is_finite() && size.y.is_finite() && size.x >= 0.0 && size.y >= 0.0) {
        return None;
    }
    let inner = if inset > 0.0 {
        geom::poly_inset(cell, inset)?
    } else {
        *cell
    };
    let cp = cell.points();
    let v = cp[corner % cp.len()];
    let pts = inner.points();
    let n = pts.len();
    let c = inner.centroid();
    let half = size * 0.5 + Vec2::splat(BADGE_PAD);
    // Вершины `F`: пересечения соседних сдвинутых рёбер.
    let shifted = |i: usize| {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let e = b - a;
        let nrm = vec2(-e.y, e.x) / e.length();
        (a + nrm * (half.x * nrm.x.abs() + half.y * nrm.y.abs()), e)
    };
    let mut fv = [Pos2::ZERO; geom::POLY_MAX];
    for (i, o) in fv.iter_mut().enumerate().take(n) {
        let ((p1, e1), (p2, e2)) = (shifted((i + n - 1) % n), shifted(i));
        let den = cross(e1, e2);
        *o = if den.abs() > 1e-9 {
            p1 + e1 * (cross(p2 - p1, e2) / den)
        } else {
            p2
        };
    }
    let fv = &fv[..n];
    let forbid = if avoid.is_finite() && avoid.is_positive() {
        avoid.expand2(half)
    } else {
        Rect::NOTHING
    };
    let fits = |q: Pos2| {
        let r = Rect::from_center_size(q, size).expand(BADGE_PAD);
        [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
        ]
        .iter()
        .all(|&w| inner.contains(w))
    };
    let free = |q: Pos2| {
        !(q.x > forbid.min.x + 1e-3
            && q.x < forbid.max.x - 1e-3
            && q.y > forbid.min.y + 1e-3
            && q.y < forbid.max.y - 1e-3)
    };
    let mut best: Option<(Pos2, f32)> = None;
    let mut take = |q: Pos2| {
        if !(q.x.is_finite() && q.y.is_finite()) {
            return;
        }
        // На волос к центроиду: граница области — граница попадания.
        let q = q + (c - q) * 1e-4;
        let dist = (q - v).length_sq();
        if best.is_none_or(|(_, d)| dist < d) && fits(q) && free(q) {
            best = Some((q, dist));
        }
    };
    let proj = |p: Pos2, a: Pos2, b: Pos2| {
        let e = b - a;
        let t = if e.length_sq() > 0.0 {
            ((p - a).dot(e) / e.length_sq()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        a + e * t
    };
    let ac = [
        forbid.left_top(),
        forbid.right_top(),
        forbid.right_bottom(),
        forbid.left_bottom(),
    ];
    for i in 0..n {
        let (a, b) = (fv[i], fv[(i + 1) % n]);
        take(a);
        take(proj(v, a, b));
        let e = b - a;
        for x in [forbid.min.x, forbid.max.x] {
            if e.x.abs() > 1e-9 {
                let t = (x - a.x) / e.x;
                if (0.0..=1.0).contains(&t) {
                    take(a + e * t);
                }
            }
        }
        for y in [forbid.min.y, forbid.max.y] {
            if e.y.abs() > 1e-9 {
                let t = (y - a.y) / e.y;
                if (0.0..=1.0).contains(&t) {
                    take(a + e * t);
                }
            }
        }
    }
    if forbid.is_finite() {
        for j in 0..4 {
            take(ac[j]);
            take(proj(v, ac[j], ac[(j + 1) % 4]));
        }
    }
    best.map(|(q, _)| Rect::from_center_size(q, size))
}

/// Бейдж ячейки `i`: у внешнего угла со стороны большего угла веера, затем
/// у другого внешнего (`orig[2]`, `orig[1]` макета).
#[must_use]
pub(crate) fn cell_badge(fr: &FanFrame, i: usize, size: Vec2, avoid: Rect) -> Option<Rect> {
    let (b0, b1, fc) = fr.cell(i);
    let d = &fr.d;
    let q = facet_quad(b0, b1, fc, d.a0, d.a1, d.g);
    let cell = to_poly(&fr.f, &q)?;
    for v in [q[2], q[1]] {
        let p = fr.f.to_screen(v);
        let k = cell
            .points()
            .iter()
            .position(|&w| (w - p).length() < 1e-3)?;
        if let Some(r) = badge_box(&cell, k, size, avoid) {
            return Some(r);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Раскладка
// ---------------------------------------------------------------------------

/// Веер (спека §9.3): раскладка с выбором детей `children`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FanArrangement {
    pub(crate) children: FanChildren,
}

/// Раскладка веера с детьми `children` (статическая — для `view::arrangement`).
#[must_use]
pub(crate) fn fan_arrangement(children: FanChildren) -> &'static FanArrangement {
    match children {
        FanChildren::Plates => &FanArrangement {
            children: FanChildren::Plates,
        },
        FanChildren::Row => &FanArrangement {
            children: FanChildren::Row,
        },
        FanChildren::Auto => &FanArrangement {
            children: FanChildren::Auto,
        },
    }
}

impl FanArrangement {
    /// Ряд детей: формы, ступенчатая подложка (полный контур — рисуется
    /// вместо `Backdrop::outline`) и её выпуклые части.
    fn row(fr: &FanFrame, cell: usize, count: usize, out: &mut Vec<Shape>, deco: &mut ChildDeco) {
        let d = &fr.d;
        let row = kid_row(cell, fr.n, count, d);
        for j in 0..count {
            let (b0, b1, f) = row.kid(j);
            let q = facet_quad(b0, b1, f, d.kp0, d.kp1, d.g);
            // Вырожденный ребёнок (мусорные размеры) — точкой-ромбом у хаба:
            // число форм обязано совпасть с числом детей.
            let poly = to_poly(&fr.f, &q).unwrap_or_else(|| geom::octagon(fr.hub(), 0.5, 22.5));
            out.push(Shape::Poly(poly));
        }
        let mut segs = [Seg {
            b0: 0.0,
            b1: 0.0,
            f: 0.0,
            a: 0.0,
        }; SEG_MAX];
        let k = row_segs(fr, &row, &mut segs);
        let parts = &mut deco.plate_parts;
        build_plate(
            &segs[..k],
            fr.span,
            d,
            &fr.f,
            FAN_CUTOUT,
            &mut deco.plate,
            &mut |p| parts.push(p),
        );
        deco.mode = ChildMode::Row;
    }

    /// Плашки сбоку по найденному столбцу.
    fn plates(
        fr: &FanFrame,
        count: usize,
        col: (Rect, [Pos2; 3], usize),
        out: &mut Vec<Shape>,
        deco: &mut ChildDeco,
    ) {
        let (rect, leader, li) = col;
        let (ph, gp) = (fr.d.plate_h, fr.d.g);
        for j in 0..count {
            let r = Rect::from_min_size(
                pos2(rect.left(), rect.top() + j as f32 * (ph + gp)),
                vec2(rect.width(), ph),
            );
            let poly =
                chamfer_rect(r, fr.d.cut).unwrap_or_else(|| geom::octagon(r.center(), 0.5, 22.5));
            out.push(Shape::Poly(poly));
        }
        deco.leader = Some((leader, li));
        deco.mode = ChildMode::Plates;
    }
}

impl Arrangement for FanArrangement {
    fn fit_capacity(&self, p: &Params<'_>) -> usize {
        let d = fan_frame(p, FAN_CAP_MAX).d;
        let am = 0.5 * (d.a0 + d.a1);
        let smin = 2.0
            * ((FAN_CELL_MIN_W * d.s + d.g) / (2.0 * am))
                .atan()
                .to_degrees();
        let n = (90.0 / smin + 1e-6).floor();
        if n.is_finite() {
            (n.max(0.0) as usize).clamp(FAN_CAP_MIN, FAN_CAP_MAX)
        } else {
            FAN_CAP_MIN
        }
    }

    fn layout(&self, n: usize, p: &Params<'_>, out: &mut Vec<Slot>) {
        out.clear();
        let fr = fan_frame(p, n);
        let d = &fr.d;
        let hub = fr.hub();
        for i in 0..fr.n {
            let (b0, b1, fc) = fr.cell(i);
            let Some(hit) = to_poly(&fr.f, &facet_quad(b0, b1, fc, d.rb0, d.rb1, 0.0)) else {
                break;
            };
            let angle = screen_angle(&fr.f, fc);
            out.push(Slot {
                shape: Shape::Poly(hit),
                angle,
                label: LabelAnchor {
                    pos: fr.f.to_screen(u(fc) * (0.5 * (d.a0 + d.a1))),
                    align: Align2::CENTER_CENTER,
                },
                chip: ChipAnchor {
                    center: hub,
                    radius: d.k_mid,
                    angle,
                },
                order: i,
                cell: None,
            });
        }
    }

    fn decor(&self, p: &Params<'_>) -> Decor {
        let fr = fan_frame(p, p.count);
        Decor {
            hub: Shape::Poly(geom::octagon(fr.hub(), fr.d.hub_a, 22.5)),
            kind: HubKind::Button,
            card: fan_card(&fr.d, &fr.f, fr.n),
        }
    }

    /// Стрелки (R-F9): преобладает проекция на касательную (рост индекса в
    /// центре ячейки) — сосед по дуге по кругу (знак — по проекции; почти
    /// поперёк, `|cos| < 0,3`, — →/↓ вперёд, ←/↑ назад, `navStep` макета);
    /// преобладает радиальная наружу — в детей раскрытой ячейки
    /// (`hint.open`), внутрь — некуда. Home/End — края.
    fn neighbor(&self, slots: &[Slot], i: usize, dir: Dir, hint: NavHint) -> Nav {
        let n = slots.len();
        let Some(s) = slots.get(i) else {
            return Nav::None;
        };
        let a = match dir {
            Dir::Home => return Nav::Slot(0),
            Dir::End => return Nav::Slot(n - 1),
            Dir::Right => vec2(1.0, 0.0),
            Dir::Left => vec2(-1.0, 0.0),
            Dir::Down => vec2(0.0, 1.0),
            Dir::Up => vec2(0.0, -1.0),
        };
        let r = (s.label.pos - s.chip.center).normalized();
        let mut t = vec2(-r.y, r.x);
        let toward = if i + 1 < n {
            slots[i + 1].label.pos - s.label.pos
        } else if i > 0 {
            s.label.pos - slots[i - 1].label.pos
        } else {
            t
        };
        if t.dot(toward) < 0.0 {
            t = -t;
        }
        let (pt, pr) = (a.dot(t), a.dot(r));
        let (pt, pr) = (finite_or(pt, 1.0), finite_or(pr, 0.0));
        if pr.abs() > pt.abs() + 1e-3 {
            return if pr > 0.0 && hint.open == Some(i) {
                Nav::IntoChips
            } else {
                Nav::None
            };
        }
        let forward = if pt.abs() < 0.3 {
            matches!(dir, Dir::Right | Dir::Down)
        } else {
            pt > 0.0
        };
        Nav::Slot(if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        })
    }

    /// Стрелки в детях (R-F9). Ряд — правило ячеек по ряду: проекция на
    /// касательную (рост индекса) больше радиальной — `±1` по кругу,
    /// радиальная внутрь (к хабу) — к ячейке-родителю ([`Nav::OutOfChips`]),
    /// наружу — некуда. Плашки — по столбцу: вдоль оси столбца `±1`, поперёк
    /// к ячейке-родителю — наружу из детей, поперёк от неё — по столбцу
    /// (→ вперёд, ← назад). Home/End — края. Без места-родителя и в других
    /// режимах — по умолчанию.
    fn chip_neighbor_in(&self, nav: &ChipNav<'_>, j: usize, dir: Dir) -> Nav {
        let n = nav.chips.len();
        let Some(parent) = nav.parent.filter(|_| n > 0) else {
            return self.chip_neighbor(j, n, dir);
        };
        let j = j.min(n - 1);
        let a = match dir {
            Dir::Home => return Nav::Chip(0),
            Dir::End => return Nav::Chip(n - 1),
            Dir::Right => vec2(1.0, 0.0),
            Dir::Left => vec2(-1.0, 0.0),
            Dir::Down => vec2(0.0, 1.0),
            Dir::Up => vec2(0.0, -1.0),
        };
        let at = |k: usize| nav.chips[k].bounds().center();
        let c = at(j);
        // Направление роста индекса у ребёнка `j`.
        let grow = if j + 1 < n {
            at(j + 1) - c
        } else if j > 0 {
            c - at(j - 1)
        } else {
            Vec2::ZERO
        };
        let step = |forward: bool| {
            Nav::Chip(if forward {
                (j + 1) % n
            } else {
                (j + n - 1) % n
            })
        };
        match nav.mode {
            ChildMode::Row => {
                let r = (c - parent.chip.center).normalized();
                let mut t = vec2(-r.y, r.x);
                if t.dot(grow) < 0.0 {
                    t = -t;
                }
                let (pt, pr) = (finite_or(a.dot(t), 1.0), finite_or(a.dot(r), 0.0));
                if pr.abs() > pt.abs() + 1e-3 {
                    return if pr < 0.0 { Nav::OutOfChips } else { Nav::None };
                }
                step(if pt.abs() < 0.3 {
                    matches!(dir, Dir::Right | Dir::Down)
                } else {
                    pt > 0.0
                })
            }
            ChildMode::Plates => {
                let axis = if grow.length_sq() > 0.0 {
                    grow.normalized()
                } else {
                    vec2(0.0, 1.0)
                };
                let along = finite_or(a.dot(axis), 0.0);
                if along.abs() > 0.5 {
                    return step(along > 0.0);
                }
                if a.dot(parent.label.pos - c) > 0.0 {
                    Nav::OutOfChips
                } else {
                    step(matches!(dir, Dir::Right | Dir::Down))
                }
            }
            _ => self.chip_neighbor(j, n, dir),
        }
    }

    fn base_side(&self) -> f32 {
        FAN_BASE
    }

    /// Хаб в `inset` от угла квадрата по ориентации: `±(inset − side/2)`.
    fn hub_offset(&self, p: &Params<'_>) -> Vec2 {
        let fr = fan_frame(p, p.count);
        fr.hub() - fr.square.center()
    }

    fn backdrop(&self, p: &Params<'_>, out: &mut Backdrop) {
        out.clear();
        let fr = fan_frame(p, p.count);
        if fr.n == 0 {
            return;
        }
        let mut segs = [Seg {
            b0: 0.0,
            b1: 0.0,
            f: 0.0,
            a: 0.0,
        }; SEG_MAX];
        let k = base_segs(&fr, &mut segs);
        let parts = &mut out.parts;
        build_plate(
            &segs[..k],
            fr.span,
            &fr.d,
            &fr.f,
            FAN_CUTOUT,
            &mut out.outline,
            &mut |q| parts.push(q),
        );
    }

    /// Дети раскрытой ячейки (R-F7, утверждённый дизайн): ровно `c.count`
    /// форм. `Plates` — столбец сбоку, места нет — второй ряд; `Row` —
    /// второй ряд; `Auto` — [`auto_children`]. У ряда `ChildDeco::plate` —
    /// полный контур подложки со ступенью (рисуется вместо
    /// `Backdrop::outline`), `plate_parts` — его выпуклые части (поглощают).
    fn children(
        &self,
        c: &ChildIn<'_>,
        p: &Params<'_>,
        out: &mut Vec<Shape>,
        deco: &mut ChildDeco,
    ) {
        out.clear();
        let fr = fan_frame(p, p.count.max(c.slot_index + 1));
        let count = c.count;
        if count == 0 || fr.n == 0 {
            deco.mode = ChildMode::Row;
            return;
        }
        let cell = c.slot_index.min(fr.n - 1);
        let column = || plate_column(&fr, cell, count, c.bounds);
        let col = match self.children {
            FanChildren::Row => None,
            FanChildren::Plates => column(),
            FanChildren::Auto => {
                let switchy = (0..count)
                    .any(|j| matches!((c.kind)(j), ChildKind::Stepper | ChildKind::Toggle));
                let labels = self.row_labels(&fr, cell, c);
                let pick = |fits: bool| auto_children(count, switchy, labels, fits);
                if pick(true) == ChildMode::Row {
                    None
                } else {
                    column()
                }
            }
        };
        match col {
            Some(col) => Self::plates(&fr, count, col, out, deco),
            None => Self::row(&fr, cell, count, out, deco),
        }
    }

    fn kids_page(&self) -> Option<usize> {
        Some(FAN_KIDS_PAGE)
    }

    fn fold(&self, i: usize, p: &Params<'_>) -> Fold {
        let fr = fan_frame(p, p.count);
        if i >= fr.n {
            return Fold::Fly;
        }
        let (_, _, fc) = fr.cell(i);
        Fold::Rotate {
            pivot: fr.hub(),
            deg: -fc * fr.f.sx.signum() * fr.f.sy.signum(),
        }
    }
}

impl FanArrangement {
    /// Подписи ряда детей ячейки `cell` (ширина имени — `c.width`).
    fn row_labels(&self, fr: &FanFrame, cell: usize, c: &ChildIn<'_>) -> RowLabels {
        let d = &fr.d;
        let row = kid_row(cell, fr.n, c.count, d);
        let mut stack = [0.0_f32; FAN_KIDS_PAGE];
        let mut text = [0.0_f32; FAN_KIDS_PAGE];
        let mut widths = [0.0_f32; FAN_KIDS_PAGE];
        let k = c.count.min(FAN_KIDS_PAGE);
        for j in 0..k {
            let (b0, b1, f) = row.kid(j);
            if let Some(poly) = to_poly(&fr.f, &facet_quad(b0, b1, f, d.kp0, d.kp1, d.g)) {
                (stack[j], text[j]) = kid_label_fits(&poly);
            }
            widths[j] = (c.width)(j);
        }
        if c.count > FAN_KIDS_PAGE {
            return RowLabels::Abbr;
        }
        row_label_mode(&widths[..k], &stack[..k], &text[..k])
    }
}

/// Ёмкость по формуле `fanN` макета при масштабе `k` (оракул тестов).
#[cfg(test)]
fn capacity_at(k: f32) -> usize {
    let d = fan_fit(k * FAN_BASE);
    let am = 0.5 * (d.a0 + d.a1);
    let smin = 2.0 * ((FAN_CELL_MIN_W * d.s + d.g) / (2.0 * am)).atan();
    ((std::f32::consts::FRAC_PI_2 / smin + 1e-6).floor() as usize).clamp(FAN_CAP_MIN, FAN_CAP_MAX)
}

#[cfg(test)]
mod tests;
