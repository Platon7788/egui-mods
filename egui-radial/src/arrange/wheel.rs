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
use egui_mods_core::sanitize::{clamp_or, finite_or, non_negative_or};

use super::fan::{RING, Ring, cross, facet_quad, ray_chord};
use super::{
    Arrangement, Backdrop, ChildDeco, ChildIn, ChildMode, ChildrenStyle, ChipAnchor, Decor, Dir,
    HubKind, LabelAnchor, Nav, NavHint, Params, Slot,
};
use crate::geom::{self, Plate, Poly, Shape};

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
/// [`WheelDims::of`].
pub(crate) const WHEEL_K1: f32 = WHEEL_R1 + 46.0;
/// Поле у края квадрата колеса, pt.
pub(crate) const WHEEL_MARGIN: f32 = 4.0;
/// Отступ подложки от секторов, центра и плиток, pt (не масштабируется, как
/// `p` веера, макет v7: `p = 6`).
pub(crate) const WHEEL_PAD: f32 = super::fan::FAN_PAD;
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
// Пропорции (`Wheel::hub_radius`, `Wheel::tile_depth`)
// ---------------------------------------------------------------------------

/// Глубина полосы плиток по умолчанию, pt при `k = 1`: от внешней хорды
/// сектора через зазор до внешней хорды плиток (`K1 − R1 − gap` = 42).
pub(crate) const WHEEL_TILE: f32 = WHEEL_K1 - WHEEL_R1 - WHEEL_GAP;
/// Наименьшая апофема центра, pt при `k = 1`: карточка названия
/// (`hub_card`, высота `0,6·a` = 24) вмещает строку названия и строку
/// подсказки (12,5 + 1 + 10 pt).
pub(crate) const WHEEL_HUB_MIN: f32 = 40.0;
/// Наименьшая глубина сектора (`R1 − R0`), pt при `k = 1`: столбец «значок
/// над подписью» (значок 20 и строка подписи) с полями.
pub(crate) const WHEEL_SECTOR_MIN: f32 = 48.0;
/// Наименьшая глубина плиток, pt при `k = 1`: строка подписи ребёнка с
/// полями (выше выноски, 24).
pub(crate) const WHEEL_TILE_MIN: f32 = 30.0;
/// Наибольшая глубина плиток, pt при `k = 1`: при ней центр — наименьший, а
/// сектор — наименьшей глубины.
pub(crate) const WHEEL_TILE_MAX: f32 =
    WHEEL_K1 - WHEEL_GAP - (WHEEL_HUB_MIN + WHEEL_GAP + WHEEL_SECTOR_MIN);

/// Пропорции колеса внутри его постоянного габарита (pt при `k = 1`):
/// апофема центра и глубина полосы плиток; сектора получают остаток.
/// Внешняя хорда плиток `K1`, сторона квадрата [`WHEEL_BASE`] и масштаб `k`
/// от пропорций не зависят — `Size` по-прежнему задаёт габарит целиком
/// (решение R-W12 спеки, `docs/RADIAL-PERF.md` §17).
///
/// Числа уже приведены ([`Self::new`]): конечные, в границах; порядок
/// приведения — сначала плитки, затем центр (центр уступает).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WheelGeom {
    /// Апофема центра-восьмиугольника.
    hub: f32,
    /// Глубина полосы плиток (нарисованной, без зазора).
    tile: f32,
}

impl Default for WheelGeom {
    fn default() -> Self {
        Self {
            hub: WHEEL_HUB_R,
            tile: WHEEL_TILE,
        }
    }
}

impl WheelGeom {
    /// Пропорции из чисел приложения: мусор (`NaN`, `±∞`) — умолчание
    /// параметра, остальное зажимается: плитки в
    /// `WHEEL_TILE_MIN..=WHEEL_TILE_MAX`, затем центр в
    /// `WHEEL_HUB_MIN..=R1 − WHEEL_SECTOR_MIN − gap` (сектор не мельче
    /// наименьшего при любом сочетании).
    #[must_use]
    pub(crate) fn new(hub: f32, tile: f32) -> Self {
        let tile = clamp_or(tile, WHEEL_TILE_MIN, WHEEL_TILE_MAX, WHEEL_TILE);
        let r1 = WHEEL_K1 - WHEEL_GAP - tile;
        let hub_max = r1 - WHEEL_SECTOR_MIN - WHEEL_GAP;
        let hub = finite_or(hub, WHEEL_HUB_R).clamp(WHEEL_HUB_MIN, hub_max);
        Self { hub, tile }
    }

    /// Внутренняя апофема секторов (`R0`), pt при `k = 1`.
    fn r0(self) -> f32 {
        self.hub + WHEEL_GAP
    }

    /// Внешняя апофема секторов (`R1`), pt при `k = 1`.
    fn r1(self) -> f32 {
        WHEEL_K1 - WHEEL_GAP - self.tile
    }

    /// Ключ памяти потока (биты чисел).
    fn key(self) -> (u32, u32) {
        (self.hub.to_bits(), self.tile.to_bits())
    }
}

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
    /// Отступ подложки (`WHEEL_PAD`, не масштабируется).
    pub(crate) pad: f32,
    /// Пропорции, из которых посчитаны размеры (ключ памяти потока).
    pub(crate) geom: WheelGeom,
}

impl WheelDims {
    /// Размеры при масштабе `k` с пропорциями по умолчанию (тесты раскладки).
    #[cfg(test)]
    #[must_use]
    pub(crate) fn new(k: f32) -> Self {
        Self::of(k, WheelGeom::default())
    }

    /// Размеры при масштабе `k` и пропорциях `g` (мусорный `k` → 1; не больше
    /// 1, не меньше `0,01` — формы остаются невырожденными, класс уже `Hub`).
    /// Пороги идут за своими хордами: смена сектора, гистерезис, порог детей
    /// и столбец выносок — от `R1`, порог жеста — от `R0`.
    #[must_use]
    pub(crate) fn of(k: f32, g: WheelGeom) -> Self {
        let k = finite_or(k, 1.0).clamp(0.01, 1.0);
        let gap = if k < WHEEL_GAP_K {
            WHEEL_GAP_SMALL
        } else {
            WHEEL_GAP
        };
        let (r0, r1) = (g.r0(), g.r1());
        Self {
            k,
            r0: r0 * k,
            r1: r1 * k,
            hub_a: g.hub * k,
            gap,
            // Зазор сектор — плитки — тот же `gap`, что между секторами (не
            // масштабируется, как у веера).
            k0: r1 * k + gap,
            k1: WHEEL_K1 * k,
            k_mid: 0.5 * (r1 * k + gap + WHEEL_K1 * k),
            tile_gap: gap,
            tile_min_w: TILE_MIN_W * k,
            call_w: CALL_W * k,
            call_h: CALL_H * k,
            call_gap: CALL_GAP,
            call_cut: CALL_CUT,
            call_offset: CALL_OFFSET * k,
            call_min_room: CALL_MIN_ROOM * k,
            kid_r: r1 * k + 0.5 * gap,
            switch_r: (r1 + (WHEEL_SWITCH_R - WHEEL_R1)) * k,
            hyst_r: (r1 + (WHEEL_HYST_R - WHEEL_R1)) * k,
            gesture_min: (r0 - (WHEEL_R0 - WHEEL_GESTURE_MIN)) * k,
            margin: WHEEL_MARGIN * k,
            pad: WHEEL_PAD,
            geom: g,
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
        2.0 * (self.geom.r1() + (CALL_EXTENT - WHEEL_R1)) * self.k
    }

    /// Сторона квадрата прижима `Tiles` с подложкой: наибольший вынос
    /// оффсета плиток на `pad` по осям (плитки над соседним сектором у клина
    /// 4+ детей выходят за `K1` по оси своего сектора — у верхнего сектора
    /// с пятью плитками до `K1 + 15` при `k = 1`) и не меньше квадрата вида
    /// с полем. Квадрат вида и масштаб — прежние (`WHEEL_BASE`); подложка у
    /// прижатого к краю окна колеса не уходит за окно. Углы — с фаской, как
    /// у контура (тест сверяет с настоящим контуром при всех `k`, секторах и
    /// числах плиток).
    #[must_use]
    pub(crate) fn side_plate(&self) -> f32 {
        let key = (self.k.to_bits(), self.geom.key());
        if let Some(v) = SIDE_MEMO.with(|m| memo_get(m, key)) {
            return v;
        }
        #[cfg(test)]
        MISSES.with(|m| m.set([m.get()[0], m.get()[1] + 1, m.get()[2]]));
        let v = self.side_plate_uncached();
        SIDE_MEMO.with(|m| memo_put(m, key, v));
        v
    }

    /// [`Self::side_plate`] без памяти (зовётся каждый кадр прижима popup и
    /// HUD; перебор плиток — десятки микросекунд).
    fn side_plate_uncached(&self) -> f32 {
        2.0 * self.reach(self.pad)
    }

    /// Сторона квадрата, в который целиком ложится нарисованное колесо с
    /// плитками: с подложкой (`plate`) — сторона прижима [`Self::side_plate`]
    /// (но мимо её памяти: подбор [`fit_k`] перебирает много масштабов и
    /// вытеснял бы из неё стороны показанных колёс), без неё — вынос плиток
    /// (у клина 4+ детей они лежат и над соседним сектором), не меньше
    /// квадрата вида с полем (при всех `k` плитки в него помещаются — тест
    /// `show_in_plate_and_tiles_stay_inside_rect`).
    #[must_use]
    pub(crate) fn side_drawn(&self, plate: bool) -> f32 {
        if plate {
            self.side_plate_uncached()
        } else {
            2.0 * self.reach(0.0)
        }
    }

    /// Наибольший вынос по осям от центра колеса оффсета плиток на `pad`
    /// (с фаской углов, как у контура подложки), не меньше `K1` с полем.
    fn reach(&self, pad: f32) -> f32 {
        let mut reach = self.k1 + pad.max(self.margin);
        // Осевой (0) и диагональный (1) сектор; остальные — повороты на 90°.
        for k in 0..2 {
            for n in 1..=TILES_MAX {
                for j in 0..n {
                    let (b0, b1, f) = tile_wedge(k, j, n, self);
                    let q = facet_quad(b0, b1, f, self.k0, self.k1, self.tile_gap);
                    let o = offset_convex(&q, pad);
                    // Углы оффсета — с фаской «ровный отступ» (как у
                    // огибающей, катет не длиннее 0,4 ребра).
                    let pts = o.pts();
                    let n4 = pts.len();
                    for i in 0..n4 {
                        let v = pts[i];
                        let (a, b) = (pts[(i + n4 - 1) % n4], pts[(i + 1) % n4]);
                        let (la, lb) = ((a - v).length(), (b - v).length());
                        let (ua, ub) = ((a - v) / la.max(EPS), (b - v) / lb.max(EPS));
                        let h = ua.dot(ub).clamp(-1.0, 1.0).acos() * 0.5;
                        let leg = if h > BEVEL_MAX_HALF_DEG.to_radians() || h <= 1e-4 {
                            0.0
                        } else {
                            ((pad / h.sin() - pad) / h.cos()).min(0.4 * la.min(lb))
                        };
                        for w in [v + ua * leg, v + ub * leg] {
                            reach = reach.max(w.x.abs()).max(w.y.abs());
                        }
                    }
                }
            }
        }
        reach
    }
}

/// Масштаб колеса со стороной квадрата размещения `d` во встроенном
/// размещении (`show`, `show_in`): наибольший `k ≤ k0`, при
/// котором нарисованное колесо с плитками ([`WheelDims::side_drawn`]) лежит
/// в квадрате `d`. Подложка не масштабируется (оффсет `p = 6`), поэтому
/// масштаб по одному квадрату вида (`WHEEL_BASE·k`) выносил её ступень за
/// квадрат, и она поглощала ввод соседних виджетов. Мусор и `d ≤ 0` — `k0`
/// (его чистит `view_scale`); результат не меньше `0,01` (как `wheel_k`) и
/// запоминается по `(d, k0, plate, g)`; `k0 ≤ 0,01` — как есть.
#[must_use]
pub(crate) fn fit_k(d: f32, k0: f32, plate: bool, g: WheelGeom) -> f32 {
    // Масштаб уже у нижнего предела — класс `Hub`, подложки нет.
    if !(d.is_finite() && d > 0.0 && k0.is_finite() && k0 > FIT_K_MIN) {
        return k0;
    }
    let key = (d.to_bits(), k0.to_bits(), plate, g.key());
    if let Some(v) = FIT_MEMO.with(|m| memo_get(m, key)) {
        return v;
    }
    #[cfg(test)]
    MISSES.with(|m| m.set([m.get()[0], m.get()[1], m.get()[2] + 1]));
    let side = |k: f32| WheelDims::of(k, g).side_drawn(plate);
    let mut k = k0.min(1.0);
    // Сторона почти линейна по `k` (`a·k + b`, `b` — подложка и зазоры):
    // `k ← k·d/side(k)` сходится за несколько шагов (множитель `b/side`).
    for _ in 0..8 {
        let s = side(k);
        if s <= d {
            break;
        }
        k = (k * d / s).clamp(FIT_K_MIN, k0);
    }
    // Не сошлось (остаток сходимости или квадрат меньше подложки при любом
    // `k`) — делением отрезка `[FIT_K_MIN, k]`: нижний конец помещается.
    if side(k) > d {
        let (mut lo, mut hi) = (FIT_K_MIN, k);
        if side(lo) > d {
            hi = lo;
        }
        for _ in 0..24 {
            if hi - lo <= 1e-5 {
                break;
            }
            let mid = 0.5 * (lo + hi);
            if side(mid) <= d {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        k = lo;
    }
    FIT_MEMO.with(|m| memo_put(m, key, k));
    k
}

/// Ключ памяти `fit_k`: биты стороны и `k0`, подложка, пропорции.
type FitKey = (u32, u32, bool, (u32, u32));

/// Нижний предел масштаба встроенного колеса (как у `paint::wheel::wheel_k`).
const FIT_K_MIN: f32 = 0.01;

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
// Подложка (§9.5, п. 11; макет v7: `wheelPlate`)
// ---------------------------------------------------------------------------

/// Компонент огибающей подложки: выпуклый многоугольник (локальные
/// координаты) до 8 вершин.
#[derive(Clone, Copy)]
struct Comp {
    p: [Vec2; 8],
    n: usize,
}

impl Comp {
    const EMPTY: Self = Self {
        p: [Vec2::ZERO; 8],
        n: 0,
    };

    fn pts(&self) -> &[Vec2] {
        &self.p[..self.n]
    }
}

/// Компонентов не больше: центр, восемь секторов, плитки страницы.
const COMPS: usize = 1 + WHEEL_SLOTS + TILES_MAX;
/// Точек сырой огибающей не больше (по две на подынтервал, с запасом).
const ENV_MAX: usize = 4 * COMPS * 8;

/// Оффсет выпуклого многоугольника `src` наружу на `p` с острыми углами:
/// вершина — пересечение сдвинутых соседних рёбер (рёбра на расстоянии
/// ровно `p` от рёбер формы). Вырождение — пустой компонент.
fn offset_convex(src: &[Vec2], p: f32) -> Comp {
    let n = src.len();
    let mut out = Comp::EMPTY;
    if !(3..=8).contains(&n) {
        return out;
    }
    let area: f32 = (0..n).map(|i| cross(src[i], src[(i + 1) % n])).sum();
    if !(area.abs() > EPS && area.is_finite()) {
        return out;
    }
    let s = area.signum();
    // Внешняя нормаль ребра `a → b`: справа от направления при обходе против
    // часовой (в осях `cross`), слева — при обходе по часовой.
    let line = |i: usize| {
        let (a, b) = (src[i], src[(i + 1) % n]);
        let d = b - a;
        let l = d.length().max(EPS);
        (a + vec2(d.y, -d.x) * (s * p / l), d)
    };
    for i in 0..n {
        let (a0, d0) = line((i + n - 1) % n);
        let (a1, d1) = line(i);
        let den = cross(d0, d1);
        out.p[i] = if den.abs() < 1e-9 {
            a1
        } else {
            a0 + d0 * (cross(a1 - a0, d1) / den)
        };
    }
    out.n = n;
    out
}

/// Выпуклая оболочка до 8 точек (монотонная цепь Эндрю), обход против
/// часовой в осях `cross`; точки на рёбрах отбрасываются.
fn hull(src: &[Vec2]) -> Comp {
    let mut pts = [Vec2::ZERO; 8];
    let n = src.len().min(8);
    pts[..n].copy_from_slice(&src[..n]);
    let pts = &mut pts[..n];
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let mut h = [Vec2::ZERO; 16];
    let mut k = 0;
    for pass in 0..2 {
        let start = k;
        for i in 0..n {
            let v = if pass == 0 { pts[i] } else { pts[n - 1 - i] };
            while k >= start + 2 && cross(h[k - 1] - h[k - 2], v - h[k - 2]) <= 1e-6 {
                k -= 1;
            }
            h[k] = v;
            k += 1;
        }
        k -= 1;
    }
    let mut out = Comp::EMPTY;
    out.n = k.min(8);
    out.p[..out.n].copy_from_slice(&h[..out.n]);
    out
}

/// Дальнее пересечение луча `u` из начала координат с выпуклым `poly`:
/// `(расстояние, ребро)`; луч мимо — `None`.
fn far_hit(poly: &[Vec2], u: Vec2) -> Option<(f32, usize)> {
    let n = poly.len();
    let mut best: Option<(f32, usize)> = None;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let d = b - a;
        let den = cross(u, d);
        if den.abs() < 1e-9 {
            continue;
        }
        let t = cross(a, d) / den;
        let s = cross(a, u) / den;
        if t > 0.0 && (-1e-5..=1.0 + 1e-5).contains(&s) && best.is_none_or(|(bt, _)| t > bt) {
            best = Some((t, i));
        }
    }
    best
}

/// Расстояние вдоль луча `u` до прямой ребра `i` многоугольника `poly`.
fn on_line(poly: &[Vec2], i: usize, u: Vec2) -> Option<f32> {
    let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
    let d = b - a;
    let den = cross(u, d);
    (den.abs() > 1e-9).then(|| cross(a, d) / den)
}

/// Угол точки, радианы `0..2π`.
fn ang(v: Vec2) -> f32 {
    v.y.atan2(v.x).rem_euclid(std::f32::consts::TAU)
}

/// Вершина `b` между `a` и `c` лишняя: короткое ребро или три точки на одной
/// прямой (`b` между).
fn straight(a: Vec2, b: Vec2, c: Vec2) -> bool {
    let (e0, e1, ac) = (b - a, c - b, c - a);
    let (l0, l1, l) = (e0.length(), e1.length(), ac.length());
    // Отклонение от прямой — по расстоянию (точки огибающей с лучей под
    // углом теряют ~1e-4 pt на округлении угла), не по углу.
    l0 < 1e-3
        || l1 < 1e-3
        || (l > 0.0 && cross(ac, e0).abs() / l <= STRAIGHT_TOL && e0.dot(e1) > 0.0)
}

/// Вершина ближе этого к прямой соседей — на прямой, pt.
const STRAIGHT_TOL: f32 = 0.01;
/// Фаска не ставится у вершин тупее `2·75°` (как у веера, `bevelSel`).
const BEVEL_MAX_HALF_DEG: f32 = 75.0;

/// Точка пересечения прямой `a + t·(b − a)` с ребром `c → d` или его
/// продолжением за `d` не дальше `reach` (параметр ребра `0..`): за вогнутой
/// вершиной `d` прямая фаски может встретить следующее ребро и под ней —
/// тогда `d` уходит, новая вершина остаётся вогнутой.
fn cut_segment(a: Vec2, b: Vec2, c: Vec2, d: Vec2, reach: f32) -> Option<Vec2> {
    let (r, e) = (b - a, d - c);
    let den = cross(r, e);
    if den.abs() < 1e-9 {
        return None;
    }
    let s = cross(c - a, r) / den;
    let x = c + e * s;
    (s >= -1e-5 && (s <= 1.0 + 1e-5 || (x - d).length() <= reach)).then_some(x)
}

/// Фаска «ровный отступ» (`bevelSel` v7) у выпуклых вершин огибающей:
/// отрезок в `p` от вершины формы внутри (катет `(p/sin h − p)/cos h`). Если
/// соседняя вершина вогнута и ребро до неё короче катета (ступень плиток
/// у угла сектора), прямая фаски доводится до следующего ребра за ней, а
/// вогнутая вершина уходит — иначе угол остался бы острым дальше `p` от
/// формы. Между двумя выпуклыми вершинами катет не длиннее `0,4` ребра (как
/// в макете).
fn bevel_env(src: &Ring, p: f32) -> Ring {
    let n = src.n;
    let pts = src.pts();
    let mut out = Ring::new();
    if n < 3 {
        return *src;
    }
    // Срезы: `(точка на стороне «назад», точка «вперёд»)`, убранные вершины.
    let mut cuts: [Option<(Vec2, Vec2)>; RING] = [None; RING];
    let mut gone = [false; RING];
    for i in 0..n {
        if !src.cv[i] || gone[i] {
            continue;
        }
        let v = pts[i];
        let (ip, inx) = ((i + n - 1) % n, (i + 1) % n);
        let (a, b) = (pts[ip], pts[inx]);
        let (la, lb) = ((a - v).length(), (b - v).length());
        if !(la > 0.0 && lb > 0.0) {
            continue;
        }
        let (ua, ub) = ((a - v) / la, (b - v) / lb);
        let h = ua.dot(ub).clamp(-1.0, 1.0).acos() * 0.5;
        if h > BEVEL_MAX_HALF_DEG.to_radians() || h <= 1e-4 {
            continue;
        }
        let leg = (p / h.sin() - p) / h.cos();
        let (fa, fb) = (v + ua * leg, v + ub * leg);
        // Сторона: катет помещается (с долей у выпуклого соседа), или
        // прямая фаски доходит до ребра за вогнутым соседом.
        let side = |near: usize, far: usize, l: f32, foot: Vec2, u: Vec2| {
            let cap = if src.cv[near] { 0.4 * l } else { l };
            if leg <= cap {
                return Some((foot, None));
            }
            if !src.cv[near] && !gone[near] && n > 4 {
                if let Some(x) = cut_segment(fa, fb, pts[far], pts[near], 2.0 * leg) {
                    return Some((x, Some(near)));
                }
            }
            // Не дошла — катет по доле ребра.
            Some((v + u * cap.min(leg), None))
        };
        let back = side(ip, (i + n - 2) % n, la, fa, ua);
        let fwd = side(inx, (i + 2) % n, lb, fb, ub);
        let (Some((pa, ga)), Some((pb, gb))) = (back, fwd) else {
            continue;
        };
        // Катеты по доле — на прямой фаски не лежат: ставим как в макете
        // (оба по меньшей доле), если хоть одна сторона не дошла.
        let (pa, pb) = if ga.is_none() && (pa - fa).length() > 1e-4
            || gb.is_none() && (pb - fb).length() > 1e-4
        {
            let l = (pa - v).length().min((pb - v).length());
            (v + ua * l, v + ub * l)
        } else {
            (pa, pb)
        };
        if let Some(g) = ga {
            gone[g] = true;
        }
        if let Some(g) = gb {
            gone[g] = true;
        }
        cuts[i] = Some((pa, pb));
    }
    for i in 0..n {
        if gone[i] {
            continue;
        }
        match cuts[i] {
            Some((pa, pb)) => {
                out.push(pa, false);
                out.push(pb, false);
            }
            None => out.push(pts[i], false),
        }
    }
    out
}

/// Точка огибающей на границе подынтервала: угол и точная точка, если она
/// известна (вершина компонента или пересечение двух дальних прямых), — с
/// лучей под углом точки теряли бы ~1e-3 pt на округлении угла.
#[derive(Clone, Copy)]
struct Mark {
    a: f32,
    p: Vec2,
    /// `(компонент, ребро)`, на прямой которых точка точна: у вершины —
    /// оба смежных ребра, у пересечения — обе прямые.
    on: [(usize, usize); 2],
}

/// Внешняя огибающая объединения `comps` из начала координат — контур
/// звёздного относительно начала многоугольника: на каждом луче — дальнее
/// пересечение (каждый компонент пересекает луч отрезком, касающимся центра
/// или перекрывающим компонент, который его касается). Между углами вершин
/// компонентов дальние рёбра постоянны; внутри такого интервала огибающая
/// меняет прямую только в пересечениях прямых (они добавляются). Вершины —
/// точные (вершина компонента или пересечение прямых), порядок — по росту
/// угла (по часовой на экране); совпадающие соседние точки слиты, вершины
/// на прямой убраны.
fn envelope(comps: &[Comp], out: &mut Ring) {
    use std::f32::consts::TAU;
    const NONE: (usize, usize) = (usize::MAX, usize::MAX);
    out.n = 0;
    let mut marks = [Mark {
        a: 0.0,
        p: Vec2::ZERO,
        on: [NONE; 2],
    }; COMPS * 8];
    let mut k = 0;
    for (ci, c) in comps.iter().enumerate() {
        let n = c.n;
        for (vi, &v) in c.pts().iter().enumerate() {
            if k < marks.len() {
                marks[k] = Mark {
                    a: ang(v),
                    p: v,
                    on: [(ci, vi), (ci, (vi + n - 1) % n)],
                };
                k += 1;
            }
        }
    }
    if k < 3 {
        return;
    }
    let marks = &mut marks[..k];
    marks.sort_by(|x, y| x.a.total_cmp(&y.a));
    let mut raw = [Vec2::ZERO; ENV_MAX];
    let mut nr = 0;
    let mut push = |v: Vec2| {
        if !(v.x.is_finite() && v.y.is_finite()) {
            return;
        }
        if nr > 0 && (raw[nr - 1] - v).length() < MERGE_TOL {
            return;
        }
        if nr < ENV_MAX {
            raw[nr] = v;
            nr += 1;
        }
    };
    for i in 0..k {
        let lo = marks[i].a;
        let hi = if i + 1 < k {
            marks[i + 1].a
        } else {
            marks[0].a + TAU
        };
        if hi - lo < 1e-6 {
            continue;
        }
        let um = Vec2::angled(0.5 * (lo + hi));
        // Дальние рёбра на этом интервале.
        let mut act = [(0_usize, 0_usize); COMPS];
        let mut na = 0;
        for (ci, c) in comps.iter().enumerate() {
            if let Some((_, e)) = far_hit(c.pts(), um) {
                act[na] = (ci, e);
                na += 1;
            }
        }
        let act = &act[..na];
        if act.is_empty() {
            continue;
        }
        // Границы подынтервалов: концы интервала (точки — вершины с этим
        // углом) и пересечения дальних прямых внутри него.
        let mut cut = [Mark {
            a: 0.0,
            p: Vec2::ZERO,
            on: [NONE; 2],
        }; 2 + COMPS * COMPS / 2];
        let mut nc = 0;
        cut[nc] = Mark { a: lo, ..marks[i] };
        nc += 1;
        for a in 0..na {
            for b in a + 1..na {
                let (pa, ea) = (comps[act[a].0].pts(), act[a].1);
                let (pb, eb) = (comps[act[b].0].pts(), act[b].1);
                let (a0, a1) = (pa[ea], pa[(ea + 1) % pa.len()]);
                let (b0, b1) = (pb[eb], pb[(eb + 1) % pb.len()]);
                let (da, db) = (a1 - a0, b1 - b0);
                let den = cross(da, db);
                if den.abs() < 1e-9 {
                    continue;
                }
                let x = a0 + da * (cross(b0 - a0, db) / den);
                let mut t = ang(x);
                if t < lo {
                    t += TAU;
                }
                if t > lo + 1e-6 && t < hi - 1e-6 && nc + 1 < cut.len() {
                    cut[nc] = Mark {
                        a: t,
                        p: x,
                        on: [act[a], act[b]],
                    };
                    nc += 1;
                }
            }
        }
        let end = if i + 1 < k { marks[i + 1] } else { marks[0] };
        cut[nc] = Mark { a: hi, ..end };
        nc += 1;
        let cut = &mut cut[..nc];
        cut.sort_by(|x, y| x.a.total_cmp(&y.a));
        for w in 0..nc - 1 {
            let (m0, m1) = (cut[w], cut[w + 1]);
            if m1.a - m0.a < 1e-7 {
                continue;
            }
            let um = Vec2::angled(0.5 * (m0.a + m1.a));
            let best = act
                .iter()
                .filter_map(|&(ci, e)| on_line(comps[ci].pts(), e, um).map(|t| (t, ci, e)))
                .max_by(|x, y| x.0.total_cmp(&y.0));
            let Some((_, ci, e)) = best else {
                continue;
            };
            for m in [m0, m1] {
                // Точная точка, если она на прямой победителя: вершина того
                // же компонента (на углу вершины могут сойтись несколько —
                // ищутся все с этим углом) или пересечение с его прямой.
                let exact = m.on.contains(&(ci, e)).then_some(m.p).or_else(|| {
                    marks
                        .iter()
                        .filter(|q| (q.a - m.a.rem_euclid(TAU)).abs() < 1e-6)
                        .find(|q| q.on.contains(&(ci, e)))
                        .map(|q| q.p)
                });
                let u = Vec2::angled(m.a);
                match exact {
                    Some(p) => push(p),
                    None => {
                        if let Some(t) = on_line(comps[ci].pts(), e, u) {
                            push(u * t);
                        }
                    }
                }
            }
        }
    }
    // Замыкание: последняя точка совпадает с первой — убрать.
    while nr > 1 && (raw[nr - 1] - raw[0]).length() < MERGE_TOL {
        nr -= 1;
    }
    // Вершины на прямой (с замыканием).
    let mut keep = [Vec2::ZERO; ENV_MAX];
    let mut nk = 0;
    for &v in &raw[..nr] {
        while nk >= 2 && straight(keep[nk - 2], keep[nk - 1], v) {
            nk -= 1;
        }
        keep[nk] = v;
        nk += 1;
    }
    let mut start = 0;
    let mut changed = true;
    while changed && nk - start >= 3 {
        changed = false;
        if straight(keep[nk - 1], keep[start], keep[start + 1]) {
            start += 1;
            changed = true;
        }
        if nk - start >= 3 && straight(keep[nk - 2], keep[nk - 1], keep[start]) {
            nk -= 1;
            changed = true;
        }
    }
    for &v in &keep[start..nk] {
        out.push(v, false);
    }
}

/// Соседние точки огибающей ближе этого — одна, pt.
const MERGE_TOL: f32 = 5e-3;

/// Знак обхода контура (удвоенная площадь).
fn ring_sign(p: &[Vec2]) -> f32 {
    (0..p.len())
        .map(|i| cross(p[i], p[(i + 1) % p.len()]))
        .sum::<f32>()
        .signum()
}

/// Поворот контура в вершине `i` (`s` — знак обхода): `> 0` — выпуклая.
fn turn(p: &[Vec2], i: usize, s: f32) -> f32 {
    let n = p.len();
    let (a, v, b) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
    s * cross(v - a, b - v)
}

/// Контур подложки колеса в локальных координатах: внешняя огибающая
/// оффсетов на `pad` центра, занятых секторов (клетки без зазора между
/// соседями — макет v7 сводит восемь секторов в один восьмиугольник
/// `R1 + p`; у края занятых — сторона в `m = p − gap/2` за лучом, как у
/// веера) и плиток `tiles = (сектор, n)` (каждая плитка — своим оффсетом в
/// оболочке с центром колеса: ступень там, где у соседних плиток разные лица,
/// получается сама, над пустой позицией — клин к центру); выпуклые вершины —
/// фаска «ровный отступ» (`bevelSel`, [`bevel_env`]).
fn plate_ring(d: &WheelDims, count: usize, tiles: Option<(usize, usize)>) -> Ring {
    let count = count.min(WHEEL_SLOTS);
    if count == 0 {
        return Ring::new();
    }
    let mut comps = [Comp::EMPTY; COMPS];
    let mut nc = 0;
    let p = d.pad;
    let m = (p - 0.5 * d.gap).max(0.0);
    // Центр: оффсет восьмиугольника хаба.
    let hub = hub_poly(d);
    let mut hv = [Vec2::ZERO; 8];
    let hn = hub.points().len().min(8);
    for (o, q) in hv.iter_mut().zip(hub.points()) {
        *o = q.to_vec2();
    }
    comps[nc] = offset_convex(&hv[..hn], p);
    nc += 1;
    // Сектора: внешняя хорда `R1 + p`, боковые стороны — на лучах (у
    // занятого соседа) или в `m` за лучом (край занятых).
    let full = count == WHEEL_SLOTS;
    let (a_in, a_out) = ((d.r0 - p).max(EPS), d.r1 + p);
    for i in 0..count {
        let a = sector_deg(i);
        let (b0, b1) = (a - 22.5, a + 22.5);
        let h0 = if full || i > 0 { 0.0 } else { -m };
        let h1 = if full || i + 1 < count { 0.0 } else { m };
        let mut c = Comp::EMPTY;
        c.p[..4].copy_from_slice(&[
            ray_chord(b0, h0, a, a_in),
            ray_chord(b0, h0, a, a_out),
            ray_chord(b1, h1, a, a_out),
            ray_chord(b1, h1, a, a_in),
        ]);
        c.n = 4;
        comps[nc] = c;
        nc += 1;
    }
    // Плитки: оффсет нарисованной плитки (с зазором) на `p`, вместе с
    // центром колеса (выпуклая оболочка): над занятыми секторами оболочка не
    // выходит за их подложку, а над пустой позицией (клин 4+ детей у края
    // занятых) подложка тянется к центру клином — плитки не висят отдельно,
    // и контур остаётся звёздным относительно центра.
    if let Some((k, n)) = tiles.filter(|&(k, n)| n > 0 && k < count) {
        let n = n.min(TILES_MAX);
        for j in 0..n {
            let (b0, b1, f) = tile_wedge(k, j, n, d);
            let q = facet_quad(b0, b1, f, d.k0, d.k1, d.tile_gap);
            let o = offset_convex(&q, p);
            if o.n == 4 {
                let pts = [Vec2::ZERO, o.p[0], o.p[1], o.p[2], o.p[3]];
                comps[nc] = hull(&pts);
                nc += 1;
            }
        }
    }
    let mut env = Ring::new();
    envelope(&comps[..nc], &mut env);
    if env.n < 3 {
        return Ring::new();
    }
    let s = ring_sign(env.pts());
    for i in 0..env.n {
        env.cv[i] = turn(env.pts(), i, s) > 1e-6;
    }
    bevel_env(&env, p)
}

/// Подложка колеса с центром `c` и `count` занятыми местами (у `tiles` —
/// со ступенью под плитками): контур `outline` (экран) и выпуклые части
/// `part` — клинья из центра колеса между вершинами контура. Клин кончается
/// на вогнутой вершине (шов — луч из центра через неё; обе стороны выпуклы,
/// контур звёздный относительно центра), не длиннее `POLY_MAX − 1` вершин
/// контура и уже 150°. Соседние части делят центр и вершину контура — швы
/// побитово общие.
pub(crate) fn wheel_plate(
    d: &WheelDims,
    c: Pos2,
    count: usize,
    tiles: Option<(usize, usize)>,
    outline: &mut Option<Plate>,
    part: &mut dyn FnMut(Poly),
) {
    let c = pos2(finite_or(c.x, 0.0), finite_or(c.y, 0.0));
    // Раскладка зовёт подложку каждый кадр (и не раз за кадр); огибающая,
    // проверка контура и частей — десятки микросекунд. Форма зависит только
    // от масштаба, числа мест и плиток, а центр — лишь сдвиг: в памяти потока
    // (фиксированной, без выделений) лежит подложка с центром в нуле, при
    // попадании она сдвигается в `c` (тяга и скольжение HUD, прокрутка,
    // несколько колёс и масштабов на экране не пересчитывают её).
    let key = PlateKey {
        k: d.k.to_bits(),
        geom: d.geom.key(),
        count: count.min(WHEEL_SLOTS),
        tiles: tiles.map(|(k, n)| (k, n.min(TILES_MAX))),
    };
    let shift = c.to_vec2();
    let emit = |e: &PlateMemo, outline: &mut Option<Plate>, part: &mut dyn FnMut(Poly)| {
        *outline = e.outline.map(|o| o.translated(shift));
        e.parts[..e.n]
            .iter()
            .for_each(|q| part(q.translated(shift)));
    };
    let hit = PLATE_MEMO.with(|m| {
        let mut m = m.borrow_mut();
        let i = m.iter().position(|e| e.is_some_and(|e| e.key == key))?;
        // Последний использованный — первым (вытесняется самый старый).
        m[..=i].rotate_right(1);
        m[0]
    });
    if let Some(e) = hit {
        emit(&e, outline, part);
        return;
    }
    let mut e = PlateMemo {
        key,
        outline: None,
        parts: [geom::octagon(Pos2::ZERO, 0.5, 22.5); MEMO_PARTS],
        n: 0,
    };
    let mut over = false;
    let mut local = None;
    wheel_plate_uncached(d, Pos2::ZERO, count, tiles, &mut local, &mut |q| {
        if e.n < MEMO_PARTS {
            e.parts[e.n] = q;
            e.n += 1;
        } else {
            over = true;
        }
    });
    e.outline = local;
    if over {
        // Частей больше памяти (не бывает при `WHEEL_SLOTS` и `TILES_MAX`) —
        // пересчёт прямо в `c`, без памяти.
        wheel_plate_uncached(d, c, count, tiles, outline, part);
        return;
    }
    emit(&e, outline, part);
    PLATE_MEMO.with(|m| {
        let mut m = m.borrow_mut();
        m.rotate_right(1);
        m[0] = Some(e);
    });
}

/// Ключ запомненной подложки.
#[derive(Clone, Copy, PartialEq, Eq)]
struct PlateKey {
    k: u32,
    geom: (u32, u32),
    count: usize,
    tiles: Option<(usize, usize)>,
}

/// Частей у запомненной подложки не больше (больше — без памяти).
const MEMO_PARTS: usize = 16;

/// Запомненная подложка: контур и части с центром колеса в нуле.
#[derive(Clone, Copy)]
struct PlateMemo {
    key: PlateKey,
    outline: Option<Plate>,
    parts: [Poly; MEMO_PARTS],
    n: usize,
}

/// Последних подложек потока: без ступени и со ступенью у нескольких колёс
/// разного масштаба (popup и HUD, колёса на панелях), с запасом на раскрытие.
const PLATE_MEMO_LEN: usize = 8;

/// Записей в памяти стороны прижима и `fit_k` (несколько колёс разного
/// масштаба или размера на экране).
const SMALL_MEMO_LEN: usize = 4;

/// Маленькая память «ключ → значение» потока без выделений: последний
/// записанный — первым.
type SmallMemo<K> = std::cell::Cell<[Option<(K, f32)>; SMALL_MEMO_LEN]>;

fn memo_get<K: Copy + PartialEq>(m: &SmallMemo<K>, key: K) -> Option<f32> {
    m.get()
        .iter()
        .flatten()
        .find(|(k, _)| *k == key)
        .map(|e| e.1)
}

fn memo_put<K: Copy>(m: &SmallMemo<K>, key: K, v: f32) {
    let mut a = m.get();
    a.rotate_right(1);
    a[0] = Some((key, v));
    m.set(a);
}

thread_local! {
    static PLATE_MEMO: std::cell::RefCell<[Option<PlateMemo>; PLATE_MEMO_LEN]> =
        const { std::cell::RefCell::new([None; PLATE_MEMO_LEN]) };
    /// Сторона прижима с подложкой по масштабу и пропорциям
    /// (`WheelDims::side_plate`).
    static SIDE_MEMO: SmallMemo<(u32, (u32, u32))> = const { std::cell::Cell::new([None; SMALL_MEMO_LEN]) };
    /// Масштаб встроенного колеса по стороне квадрата (`fit_k`).
    static FIT_MEMO: SmallMemo<FitKey> = const { std::cell::Cell::new([None; SMALL_MEMO_LEN]) };
}

#[cfg(test)]
thread_local! {
    /// Промахи памяти потока (тесты): подложка, сторона прижима, `fit_k`.
    pub(crate) static MISSES: std::cell::Cell<[u32; 3]> = const { std::cell::Cell::new([0; 3]) };
}

/// [`wheel_plate`] без памяти.
fn wheel_plate_uncached(
    d: &WheelDims,
    c: Pos2,
    count: usize,
    tiles: Option<(usize, usize)>,
    outline: &mut Option<Plate>,
    part: &mut dyn FnMut(Poly),
) {
    #[cfg(test)]
    MISSES.with(|m| m.set([m.get()[0] + 1, m.get()[1], m.get()[2]]));
    *outline = None;
    let ring = plate_ring(d, count, tiles);
    if ring.n < 3 {
        return;
    }
    let pts = ring.pts();
    let n = pts.len();
    let mut scr = [Pos2::ZERO; RING];
    for (o, &v) in scr.iter_mut().zip(pts) {
        *o = c + v;
    }
    *outline = Plate::new(&scr[..n]);
    if outline.is_none() {
        return;
    }
    let s = ring_sign(pts);
    let reflex = |i: usize| turn(pts, i, s) < -1e-6;
    let start = (0..n).find(|&i| reflex(i)).unwrap_or(0);
    let emit = |idx: &[usize], part: &mut dyn FnMut(Poly)| {
        let mut buf = [Pos2::ZERO; geom::POLY_MAX];
        buf[0] = c;
        for (o, &i) in buf[1..].iter_mut().zip(idx) {
            *o = scr[i];
        }
        if let Some(poly) = Poly::new(&buf[..1 + idx.len()]) {
            part(poly);
            return;
        }
        // Не принят (вырождение) — треугольниками.
        for w in idx.windows(2) {
            if let Some(t) = Poly::new(&[c, scr[w[0]], scr[w[1]]]) {
                part(t);
            }
        }
    };
    let mut idx = [0_usize; geom::POLY_MAX - 1];
    idx[0] = start;
    let mut ni = 1;
    for step in 1..=n {
        let i = (start + step) % n;
        idx[ni] = i;
        ni += 1;
        let span = (ang(pts[i]) - ang(pts[idx[0]])).rem_euclid(std::f32::consts::TAU);
        if step == n || reflex(i) || ni == idx.len() || span > 150_f32.to_radians() {
            emit(&idx[..ni], part);
            idx[0] = i;
            ni = 1;
        }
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
/// `Tiles` — с подложкой над ней при `plate`, без неё у `Callouts` — R-W3)
/// лежал в `host`; не помещается по оси
/// — центр рамки по этой оси. Мусор не паникует и не даёт не конечных чисел.
#[must_use]
pub(crate) fn wheel_clamp(
    center: Pos2,
    d: &WheelDims,
    style: ChildrenStyle,
    plate: bool,
    host: Rect,
) -> Pos2 {
    let side = match style {
        ChildrenStyle::Tiles if plate => d.side_plate(),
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
        let d = WheelDims::of(p.scale, p.wheel);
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
        let d = WheelDims::of(p.scale, p.wheel);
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

    /// Подложка (§9.5, п. 11): оффсет центра и занятых секторов на `pad`
    /// с фаской «ровный отступ»; `Params::plate` выключен или мест нет — без
    /// подложки. Ступень под плитками — у [`Self::children`].
    fn backdrop(&self, p: &Params<'_>, out: &mut Backdrop) {
        out.clear();
        if !p.plate || p.count == 0 {
            return;
        }
        let d = WheelDims::of(p.scale, p.wheel);
        let parts = &mut out.parts;
        wheel_plate(
            &d,
            center_of(p),
            p.count,
            None,
            &mut out.outline,
            &mut |q| parts.push(q),
        );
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
        let d = WheelDims::of(p.scale, p.wheel);
        let ctr = center_of(p);
        let k = c.slot_index % WHEEL_SLOTS;
        let n = c.count;
        match p.children {
            ChildrenStyle::Tiles => {
                out.extend((0..n).map(|j| Shape::Poly(at(tile_hit(k, j, n, &d), ctr))));
                deco.mode = ChildMode::Tiles;
                if p.plate && p.count > 0 {
                    // Полный контур со ступенью под плитками — рисуется вместо
                    // `Backdrop::outline`, части поглощают между плитками.
                    let parts = &mut deco.plate_parts;
                    wheel_plate(&d, ctr, p.count, Some((k, n)), &mut deco.plate, &mut |q| {
                        parts.push(q)
                    });
                }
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
