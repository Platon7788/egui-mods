//! Раскладки сот (спека §9.2): [`HexOrbitArrangement`] — 12 клеток кольца
//! `ring(2)` вокруг шестигранной карточки хаба; [`HexFieldArrangement`] — до
//! 37 клеток `ring(0..=3)` от центра со сдвигом поля. Здесь же — чистые
//! помощники картинки поля (лупа, параллакс, приглушение дальних) и сдвига
//! (зажим, сдвиг фильтром).
//!
//! Метрики — константы в pt при диаметре 480 (умножаются на `k = d / 480`);
//! новых полей `RadialStyle` нет (R15). Шестигранник — острием вверх, `s` —
//! радиус описанной окружности (соглашения `geom`).

use egui::{Align2, Pos2, Vec2};
use egui_mods_core::sanitize::positive_or;

use super::{
    Arrangement, BASE_DIAMETER, ChipAnchor, Decor, Dir, HubKind, LabelAnchor, MAX_DIAMETER,
    MIN_TARGET, Nav, NavHint, Params, Slot, order_by_position,
};
use crate::geom::{self, Shape};
use crate::style::RadialStyle;

const SQRT_3: f32 = 1.732_050_8;

/// Клетки `HexOrbit` — `ring(2)` от верха по часовой стрелке (позиции 0..12).
pub(crate) const HEX_ORBIT_CELLS: [(i8, i8); 12] = [
    (1, -2),
    (2, -2),
    (2, -1),
    (2, 0),
    (1, 1),
    (0, 2),
    (-1, 2),
    (-2, 2),
    (-2, 1),
    (-2, 0),
    (-1, -1),
    (0, -2),
];

/// Клетки `HexField` — `ring(0)`, `ring(1)`, `ring(2)`, `ring(3)` подряд
/// (позиции 0..37: центр, затем кольца от верха по часовой стрелке).
pub(crate) const HEX_FIELD_CELLS: [(i8, i8); 37] = [
    (0, 0),
    // ring(1)
    (1, -1),
    (1, 0),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (0, -1),
    // ring(2)
    (1, -2),
    (2, -2),
    (2, -1),
    (2, 0),
    (1, 1),
    (0, 2),
    (-1, 2),
    (-2, 2),
    (-2, 1),
    (-2, 0),
    (-1, -1),
    (0, -2),
    // ring(3)
    (2, -3),
    (3, -3),
    (3, -2),
    (3, -1),
    (3, 0),
    (2, 1),
    (1, 2),
    (0, 3),
    (-1, 3),
    (-2, 3),
    (-3, 3),
    (-3, 2),
    (-3, 1),
    (-3, 0),
    (-2, -1),
    (-1, -2),
    (0, -3),
    (1, -3),
];

/// Нарисованная сота — доля клетки (зазор между сотами; хит — вся клетка).
pub(crate) const HEX_DRAW: f32 = 0.93;
/// Хаб-шестигранник (карточка `HexOrbit`, кнопка `HexField` в классе `Hub`)
/// — во столько раз больше клетки.
pub(crate) const HUB_HEX_K: f32 = 1.75;
/// Радиус дуги чипов `HexOrbit`, pt при 480 (R13).
pub(crate) const HEX_CHIP_RADIUS: f32 = 194.0;
/// Чипы `HexField` — дальше центра клетки на столько, pt при 480 (R13).
pub(crate) const FIELD_CHIP_GAP: f32 = 80.0;
/// Ширина лупы `σ`, pt при 480 (R3).
pub(crate) const LENS_SIGMA: f32 = 68.0;
/// Прирост масштаба картинки в центре лупы (R3).
pub(crate) const LENS_GAIN: f32 = 0.55;
/// Наибольший сдвиг картинки от указателя, pt при 480 (R3).
pub(crate) const LENS_SHIFT: f32 = 11.0;
/// Время включения и гашения лупы, с (R3).
pub(crate) const LENS_SECS: f32 = 0.2;
/// Доля смещения указателя от центра, на которую едет картинка (R4).
pub(crate) const PARALLAX: f32 = 0.07;
/// Наибольшая длина сдвига поля, pt при 480 (R7).
pub(crate) const PAN_LIMIT: f32 = 92.0;
/// Время возврата сдвига поля, с (R7).
pub(crate) const PAN_SECS: f32 = 0.5;
/// Доля сдвига к первому совпадению фильтра (R8).
pub(crate) const FILTER_PAN_K: f32 = 0.6;
/// Конус стрелок поля: `cos` угла больше (R11).
pub(crate) const NAV_COS: f32 = 0.45;
/// Приглушение дальних (R14): `(расстояние, масштаб, непрозрачность)` —
/// дальше порога (pt при 480) картинка мельче, значок и подпись бледнее.
/// Пороги — по убыванию.
pub(crate) const FAR: [(f32, f32, f32); 2] = [(150.0, 0.88, 0.55), (100.0, 0.95, 0.8)];

/// Сколько сторон `HexOrbit` помещается в диаметре: всё кольцо `ring(2)`
/// (5 клеток в ширину, `8,66·S`) с хабом — в квадрате.
const ORBIT_ACROSS: f32 = 9.2;
/// Сколько сторон `HexField` помещается в диаметре: хотя бы `ring(1)`
/// (`3·√3·S`); дальние кольца отрезает [`field_cells`].
const FIELD_ACROSS: f32 = 3.0 * SQRT_3;
/// Якорь подписи соты — ниже центра клетки на эту долю стороны (R2).
const LABEL_DROP: f32 = 0.45;

/// Диаметр как у [`super::scaled_style`]: мусор → 480, сверху — предел.
fn sane_diameter(d: f32) -> f32 {
    positive_or(d, BASE_DIAMETER).min(MAX_DIAMETER)
}

/// Сторона клетки: `hex_size` стиля, зажатая сверху `d / across` (`across` —
/// сколько сторон помещается в диаметре) и снизу целью попадания
/// ([`MIN_TARGET`] по ширине клетки `√3·S`; нижняя граница сильнее верхней).
/// Мусор не паникует: не конечный `hex_size` → верхняя граница.
#[must_use]
pub(crate) fn hex_side(style: &RadialStyle, d: f32, across: f32) -> f32 {
    let hi = sane_diameter(d) / positive_or(across, 1.0);
    positive_or(style.hex_size, hi)
        .min(hi)
        .max(MIN_TARGET / SQRT_3)
}

/// Число клеток поля: 1, 7, 19 или 37 — наибольшее число колец `R ≤ 3`, при
/// котором поле `(2R + 1)·√3·s` помещается в диаметр `d`. Мусор → 1.
#[must_use]
pub(crate) fn field_cells(d: f32, s: f32) -> usize {
    const COUNTS: [usize; 4] = [1, 7, 19, 37];
    if !(d.is_finite() && s.is_finite() && s > 0.0) {
        return 1;
    }
    (0..COUNTS.len())
        .rev()
        .find(|&r| (2 * r + 1) as f32 * SQRT_3 * s <= d)
        .map_or(1, |r| COUNTS[r])
}

/// Картинка клетки под лупой (R3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lens {
    /// Сдвиг картинки от указателя.
    pub(crate) offset: Vec2,
    /// Масштаб картинки (`1 + 0,55·g`).
    pub(crate) scale: f32,
    /// Сила лупы у клетки, `0..=1`.
    pub(crate) g: f32,
}

impl Lens {
    /// Лупы нет.
    pub(crate) const NONE: Self = Self {
        offset: Vec2::ZERO,
        scale: 1.0,
        g: 0.0,
    };

    /// Приглушение дальних [`far`], снятое лупой: поднятая сота не
    /// приглушена (`g = 1` → `(1, 1)`, `g = 0` → как есть).
    #[must_use]
    pub(crate) fn lift(self, far: (f32, f32)) -> (f32, f32) {
        let up = |v: f32| v + (1.0 - v) * self.g;
        (up(far.0), up(far.1))
    }
}

/// Лупа у клетки с центром `cell` при указателе `pointer` (R3):
/// `g = сила · exp(−(d/σ)²)`, `σ = 68·k`, масштаб `1 + 0,55·g`, сдвиг от
/// указателя `11·k·g·min(1, d/σ)`. Множитель `min(1, d/σ)` гасит сдвиг у
/// самого указателя: картинка не прыгает, когда указатель проходит центр
/// клетки, и сота под указателем его не теряет (оракул R4). `strength = 0` и
/// мусор → [`Lens::NONE`].
#[must_use]
pub(crate) fn lens(cell: Pos2, pointer: Pos2, k: f32, strength: f32) -> Lens {
    let to = cell - pointer;
    let sane = to.x.is_finite() && to.y.is_finite() && k.is_finite() && k > 0.0;
    if !sane || !strength.is_finite() || strength <= 0.0 {
        return Lens::NONE;
    }
    let d = to.length();
    let x = d / (LENS_SIGMA * k);
    let g = strength.min(1.0) * (-x * x).exp();
    let offset = if d > 0.0 {
        to * (LENS_SHIFT * k * g * x.min(1.0) / d)
    } else {
        Vec2::ZERO
    };
    Lens {
        offset,
        scale: 1.0 + LENS_GAIN * g,
        g,
    }
}

/// Параллакс картинки (R4): `(указатель − центр квадрата) · 0,07 · (1 − g) ·
/// сила`. Мусор → ноль.
#[must_use]
pub(crate) fn parallax(pointer: Pos2, center: Pos2, g: f32, strength: f32) -> Vec2 {
    let v = pointer - center;
    if !(v.x.is_finite() && v.y.is_finite() && g.is_finite() && strength.is_finite()) {
        return Vec2::ZERO;
    }
    v * (PARALLAX * (1.0 - g.clamp(0.0, 1.0)) * strength.clamp(0.0, 1.0))
}

/// Радиус локальной активации эффектов поля, pt при 480 (R4, B2): дальше
/// стольких от содержимого лупа и параллакс выключены.
pub(crate) const FX_REACH: f32 = 12.0;
/// Потолок длины параллакса, pt при 480 (R4, B2).
pub(crate) const PARALLAX_CAP: f32 = 3.0;
/// Страховка R4 набирается с силой лупы (с учётом активации) от этой доли
/// до 1 и гаснет на [`GUARD_NEAR`] pt от хита клетки: поправка (доли
/// пикселя) не прыгает ни на границе клеток, ни когда сила лупы доходит до 1.
const GUARD_FROM: f32 = 0.9;
const GUARD_NEAR: f32 = 1.0;

/// Евклидово расстояние от точки `p` до шестигранника «острием вверх» `c, s`
/// (`s` — радиус описанной окружности); внутри — 0. Мусор — бесконечность.
/// Формула — расстояние до правильного шестигранника со сменой осей (у
/// «острием вверх» вертикальные рёбра — `|x| = s·cos30`).
#[must_use]
pub(crate) fn hex_distance(p: Pos2, c: Pos2, s: f32) -> f32 {
    let d = p - c;
    if !(d.x.is_finite() && d.y.is_finite() && s.is_finite() && s > 0.0) {
        return f32::INFINITY;
    }
    // Оси меняются местами: «острием вверх» ↔ «плоским верхом».
    const KX: f32 = -0.866_025_4;
    const KY: f32 = 0.5;
    const KZ: f32 = 0.577_350_3;
    let a = s * 0.866_025_4;
    let (mut x, mut y) = (d.y.abs(), d.x.abs());
    let m = 2.0 * (KX * x + KY * y).min(0.0);
    x -= m * KX;
    y -= m * KY;
    let x = x - x.clamp(-KZ * a, KZ * a);
    let y = y - a;
    if y <= 0.0 { 0.0 } else { x.hypot(y) }
}

/// Локальная активация эффектов поля (R4, B2): `w = 1 − smoothstep(z)`,
/// `z = clamp(d / (12·k), 0, 1)`, `d` — расстояние указателя до содержимого.
/// Внутри содержимого — 1, дальше `12·k` — ровно 0, на границах нулевая
/// производная. Мусор — 0.
#[must_use]
pub(crate) fn activation(d: f32, k: f32) -> f32 {
    if d.is_nan() || !(k.is_finite() && k > 0.0) {
        return 0.0;
    }
    let z = (d / (FX_REACH * k)).clamp(0.0, 1.0);
    1.0 - z * z * (3.0 - 2.0 * z)
}

/// Параллакс с потолком `3·k` (R4, B2): `P · min(1, 3k / |P|)`.
#[must_use]
pub(crate) fn cap_parallax(v: Vec2, k: f32) -> Vec2 {
    let len = v.length();
    let cap = PARALLAX_CAP * k.max(0.0);
    if len.is_finite() && len > cap && len > 0.0 {
        v * (cap / len)
    } else if len.is_finite() {
        v
    } else {
        Vec2::ZERO
    }
}

/// Страховка R4: ближайший к `raw` центр картинки-шестигранника со стороной
/// `sd`, содержащей точку `p` с запасом `margin` по апофеме (отрицательный —
/// допуск: точка может быть и снаружи на столько). Допустимые центры —
/// шестигранник той же ориентации вокруг `p` (шесть неравенств `n_j·(p − c)
/// ≤ √3/2·sd − margin`): внутри — `raw` как есть, иначе — ближайшая точка
/// его контура (шесть отрезков). Постоянная цена, без выделений; мусор и
/// вырожденный допуск — `raw`.
#[must_use]
pub(crate) fn keep_under(raw: Pos2, p: Pos2, sd: f32, margin: f32) -> Pos2 {
    let a = sd * 0.866_025_4 - margin;
    let v = raw - p;
    if !(a > 0.0 && a.is_finite() && v.x.is_finite() && v.y.is_finite()) {
        return raw;
    }
    let normal = |j: usize| {
        let ang = (60.0 * j as f32).to_radians();
        Vec2::new(ang.cos(), ang.sin())
    };
    if (0..6).all(|j| v.dot(normal(j)) <= a) {
        return raw;
    }
    // Вершины допустимого шестигранника (радиус `a / cos30`): между
    // нормалями `j` и `j + 1` — под углом `30° + 60°·j`.
    let r = a / 0.866_025_4;
    let vert = |j: usize| {
        let ang = (30.0 + 60.0 * j as f32).to_radians();
        Vec2::new(ang.cos(), ang.sin()) * r
    };
    let mut best = v;
    let mut best_d = f32::INFINITY;
    for j in 0..6 {
        let (q0, q1) = (vert(j), vert((j + 1) % 6));
        let e = q1 - q0;
        let t = ((v - q0).dot(e) / e.length_sq()).clamp(0.0, 1.0);
        let q = q0 + e * t;
        let d = (v - q).length_sq();
        if d < best_d {
            best_d = d;
            best = q;
        }
    }
    p + best
}

/// Эффекты поля кадра (R3, R4): указатель `at` (угасая — последний), силы
/// лупы и параллакса `0..=1`, центр поля `origin` (со сдвигом), досягаемость
/// `reach` (дальше от `origin` параллакс не растёт), активация `w` по
/// расстоянию указателя до содержимого ([`activation`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FieldFx {
    pub(crate) at: Pos2,
    pub(crate) lens: f32,
    pub(crate) parallax: f32,
    pub(crate) origin: Pos2,
    pub(crate) reach: f32,
    pub(crate) w: f32,
}

impl FieldFx {
    /// Ни лупы, ни параллакса.
    pub(crate) const NONE: Self = Self {
        at: Pos2::ZERO,
        lens: 0.0,
        parallax: 0.0,
        origin: Pos2::ZERO,
        reach: 0.0,
        w: 0.0,
    };
}

/// Картинка клетки поля.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Picture {
    /// Сдвиг картинки: лупа от указателя, параллакс к нему, страховка R4.
    pub(crate) shift: Vec2,
    /// Масштаб: приглушение дальних (R14), снятое лупой, и лупа.
    pub(crate) scale: f32,
    /// Непрозрачность значка и подписи (R14, снятая лупой).
    pub(crate) ink: f32,
    /// Сила лупы у клетки.
    pub(crate) g: f32,
}

/// Картинка клетки `c, s` поля (неподвижный центр со сдвигом поля, сторона
/// клетки) — одна формула для рисования и оракула R4:
/// - лупа силой `сила·w` (`lensed = false` — без лупы: заглушка-«дыра»);
/// - параллакс `P = 0,07·сила·(1 − g₁)·(eye − origin)` (`g₁` — профиль лупы
///   без силы: клетка под указателем почти не едет, `eye` — указатель, не
///   дальше `reach`), с потолком `3·k` и множителем `w`;
/// - приглушение дальних по расстоянию от центра квадрата `center`, снятое
///   лупой;
/// - страховка R4 при полной силе лупы: клетка, чей хит содержит указатель,
///   рисуется так, что её картинка его содержит ([`keep_under`] с запасом
///   `margin`). Поправка (доли пикселя) входит с весом — силой лупы от 0,9
///   до 1 и близостью указателя к хиту клетки (1 pt): она не прыгает ни на
///   границе клеток, ни когда сила лупы доходит до 1. При
///   `lens(false)` — без неё (картинка 93 % клетки меньше хита —
///   документированный предел).
#[must_use]
pub(crate) fn picture(
    fx: &FieldFx,
    c: Pos2,
    s: f32,
    k: f32,
    center: Pos2,
    lensed: bool,
    margin: f32,
) -> Picture {
    let w = fx.w.clamp(0.0, 1.0);
    let l = if lensed && fx.lens > 0.0 && w > 0.0 {
        lens(c, fx.at, k, fx.lens * w)
    } else {
        Lens::NONE
    };
    let par = if fx.parallax > 0.0 && w > 0.0 {
        let profile = lens(c, fx.at, k, 1.0).g;
        let to = fx.at - fx.origin;
        let len = to.length();
        let eye = if len > fx.reach && len > 0.0 {
            fx.origin + to * (fx.reach / len)
        } else {
            fx.at
        };
        cap_parallax(parallax(eye, fx.origin, profile, fx.parallax), k) * w
    } else {
        Vec2::ZERO
    };
    let (fs, ink) = l.lift(far((c - center).length(), k));
    let scale = fs * l.scale;
    let mut shift = l.offset + par;
    let strength = ((fx.lens * w - GUARD_FROM) / (1.0 - GUARD_FROM)).clamp(0.0, 1.0);
    if lensed && strength > 0.0 {
        let near = (1.0 - hex_distance(fx.at, c, s) / GUARD_NEAR).clamp(0.0, 1.0);
        if near > 0.0 {
            let raw = c + shift;
            let fixed = keep_under(raw, fx.at, s * HEX_DRAW * scale, margin);
            shift += (fixed - raw) * (strength * near);
        }
    }
    Picture {
        shift,
        scale,
        ink,
        g: l.g,
    }
}

/// Активация эффектов поля по указателю `at`: расстояние до объединения
/// хит-клеток содержимого `cells` (занятые места и свободные слоты; без лупы
/// и параллакса — неподвижные клетки) → [`activation`]. Хит-клетки, а не
/// картинки 93 %: между соседними занятыми сотами `w = 1` — лупа не
/// «дышит» в зазорах, и строгая гарантия R4 при полной лупе не теряется.
#[must_use]
pub(crate) fn field_activation<'s>(
    at: Pos2,
    cells: impl IntoIterator<Item = &'s Shape>,
    k: f32,
) -> f32 {
    let d = cells
        .into_iter()
        .map(|sh| match *sh {
            Shape::Hex { c, s } => hex_distance(at, c, s),
            _ => f32::INFINITY,
        })
        .fold(f32::INFINITY, f32::min);
    activation(d, k)
}

/// Приглушение дальних (R14) по расстоянию `dist` центра клетки (со сдвигом)
/// от центра квадрата: `(масштаб картинки, непрозрачность значка и подписи)`.
/// Мусор → `(1, 1)`. Поднятую лупой соту приглушение не трогает
/// ([`Lens::lift`]).
#[must_use]
pub(crate) fn far(dist: f32, k: f32) -> (f32, f32) {
    FAR.iter()
        .find(|&&(lim, _, _)| dist > lim * k)
        .map_or((1.0, 1.0), |&(_, scale, alpha)| (scale, alpha))
}

/// Сдвиг поля (pt при 480), зажатый длиной 92 (R7); не конечное → ноль.
#[must_use]
pub(crate) fn clamp_pan(pan: Vec2) -> Vec2 {
    if !(pan.x.is_finite() && pan.y.is_finite()) {
        return Vec2::ZERO;
    }
    // Длина через наибольшую ось: квадрат огромного сдвига не переполняется.
    let m = pan.x.abs().max(pan.y.abs());
    if m == 0.0 {
        return Vec2::ZERO;
    }
    let u = pan / m;
    let len_u = u.length();
    // Допуск ~8 ULP: зажатый результат длиной «92 плюс ошибка округления»
    // повторно не перемасштабируется — зажим идемпотентен по битам (A7).
    if m * len_u > PAN_LIMIT * (1.0 + 1e-6) {
        u * (PAN_LIMIT / len_u)
    } else {
        pan
    }
}

/// Сдвиг поля к клетке `cell_480` (смещение от центра, pt при 480) по
/// фильтру (R8): `−c · min(1, 92/|c|) · 0,6`.
#[must_use]
pub(crate) fn filter_pan(cell_480: Vec2) -> Vec2 {
    -clamp_pan(cell_480) * FILTER_PAN_K
}

/// Сдвиг поля на экране: `clamp_pan(pan) · k` (R7). Центр поля — центр
/// квадрата плюс этот сдвиг; «столбец» стрелок (`KeyMemory`) хранится без
/// него и пересчитывается в координаты мест прибавлением.
#[must_use]
pub(crate) fn pan_offset(p: &Params<'_>) -> Vec2 {
    clamp_pan(p.pan) * scale_k(p.diameter)
}

/// Сосед поля сот по стрелке (R11, спека §7.7): из мест в конусе
/// `cos > 0,45` (≈ ±63°) от направления стрелки — минимум
/// `расстояние / cos`; ничья (меньше 1e-3 стороны) — ближе к столбцу
/// `column_x`, затем правее, затем выше, затем меньший индекс. На сетке
/// острием вверх ↑/↓ так попадают в диагонального соседа (`√3·S / cos 30°
/// = 2·S` против `3·S` прямо через ряд), ←/→ — в соседа по ряду. `column_x`
/// — в координатах мест (со сдвигом поля); не конечный — как `None`. Home —
/// место с наименьшим порядком (позиция 0 — центральная клетка, если
/// занята), End — с наибольшим. Вне мест и некуда — `None`. Без выделений.
#[must_use]
pub(crate) fn hex_neighbor(
    slots: &[Slot],
    i: usize,
    dir: Dir,
    column_x: Option<f32>,
) -> Option<usize> {
    let cur = slots.get(i)?;
    let v = match dir {
        Dir::Left => Vec2::new(-1.0, 0.0),
        Dir::Right => Vec2::new(1.0, 0.0),
        Dir::Up => Vec2::new(0.0, -1.0),
        Dir::Down => Vec2::new(0.0, 1.0),
        Dir::Home => return (0..slots.len()).min_by_key(|&j| slots[j].order),
        Dir::End => return (0..slots.len()).max_by_key(|&j| slots[j].order),
    };
    let me = cur.shape.bounds();
    // Допуск ничьей — в долях стороны клетки (высота шестигранника — 2·S).
    let unit = me.height() * 0.5;
    let tol = 1e-3
        * if unit.is_finite() && unit > 0.0 {
            unit
        } else {
            1.0
        };
    let me = me.center();
    let column_x = column_x.filter(|x| x.is_finite());
    // Ключ кандидата: (d/cos, |x − столбец|, −x, y) — меньше лучше.
    let key = |j: usize| -> Option<[f32; 4]> {
        if j == i {
            return None;
        }
        let c = slots[j].shape.bounds().center();
        let off = c - me;
        let d = off.length();
        if !(d.is_finite() && d > 0.0) {
            return None;
        }
        let cos = off.dot(v) / d;
        (cos > NAV_COS).then(|| {
            let col = column_x.map_or(0.0, |x| (c.x - x).abs());
            [d / cos, col, -c.x, c.y]
        })
    };
    // «a лучше b»: по порядку ключей, числа — с допуском.
    let better = |a: [f32; 4], b: [f32; 4]| {
        a.iter()
            .zip(&b)
            .find(|&(x, y)| (x - y).abs() >= tol)
            .is_some_and(|(x, y)| x < y)
    };
    let mut best: Option<(usize, [f32; 4])> = None;
    for j in 0..slots.len() {
        let Some(k) = key(j) else {
            continue;
        };
        if best.is_none_or(|(_, b)| better(k, b)) {
            best = Some((j, k));
        }
    }
    best.map(|(j, _)| j)
}

/// Множитель метрик `k = d / 480` (диаметр очищен, как у стиля).
pub(crate) fn scale_k(d: f32) -> f32 {
    sane_diameter(d) / BASE_DIAMETER
}

/// Клетка позиции `pos` поля: по таблице, а за ней (вырожденный случай —
/// мест больше клеток) — дальше по той же спирали колец.
fn field_cell(pos: usize) -> (i32, i32) {
    if let Some(&(q, r)) = HEX_FIELD_CELLS.get(pos) {
        return (i32::from(q), i32::from(r));
    }
    let (mut first, mut n) = (HEX_FIELD_CELLS.len(), 4_u32);
    loop {
        let len = 6 * n as usize;
        if pos < first + len {
            return geom::ring(n)[pos - first];
        }
        first += len;
        n += 1;
    }
}

/// Направление клетки от центра, градусы; у центральной — вверх (−90).
fn cell_angle(off: Vec2) -> f32 {
    if off.length_sq() > 1e-6 {
        off.y.atan2(off.x).to_degrees()
    } else {
        -90.0
    }
}

/// Место-шестигранник: подпись внутри клетки под значком (R2).
fn hex_slot(c: Pos2, s: f32, angle: f32, chip: ChipAnchor, order: usize, cell: (i32, i32)) -> Slot {
    Slot {
        shape: Shape::Hex { c, s },
        angle,
        label: LabelAnchor {
            pos: c + Vec2::new(0.0, LABEL_DROP * s),
            align: Align2::CENTER_CENTER,
        },
        chip,
        order,
        cell: Some(cell),
    }
}

/// Позиция места `i`: `positions[i]`, без позиций — `i`.
fn position_of(p: &Params<'_>, i: usize) -> usize {
    p.positions.get(i).map_or(i, |&k| usize::from(k))
}

/// Орбита из сот (спека §9.2): 12 клеток `ring(2)` от верха по часовой
/// стрелке вокруг карточки хаба 1,75·S; сдвига поля нет.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct HexOrbitArrangement;

/// Поле сот (спека §9.2): клетки `ring(0..=3)` от центра (сколько
/// помещается, [`field_cells`]), всё поле — со сдвигом `pan`. Хаба нет:
/// центральная клетка — невидимая остановка Tab (R9), в классе `Hub` —
/// кнопка-шестигранник 1,75·S.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct HexFieldArrangement;

impl HexOrbitArrangement {
    fn side(p: &Params<'_>) -> f32 {
        hex_side(p.style, p.diameter, ORBIT_ACROSS)
    }
}

impl Arrangement for HexOrbitArrangement {
    fn fit_capacity(&self, _p: &Params<'_>) -> usize {
        HEX_ORBIT_CELLS.len()
    }

    fn chamfer_chips(&self) -> bool {
        true
    }

    fn positions(&self, _p: &Params<'_>) -> usize {
        HEX_ORBIT_CELLS.len()
    }

    /// Конечная раскладка: места с позицией вне кольца (больше 12 мест без
    /// позиций) не кладутся — движок столько не просит (вместимость ≤ 12).
    fn layout(&self, n: usize, p: &Params<'_>, out: &mut Vec<Slot>) {
        out.clear();
        let s = Self::side(p);
        let chip_r = HEX_CHIP_RADIUS * scale_k(p.diameter);
        for i in 0..n {
            let Some(&(q, r)) = HEX_ORBIT_CELLS.get(position_of(p, i)) else {
                break;
            };
            let cell = (i32::from(q), i32::from(r));
            let off = geom::axial_to_px(cell.0, cell.1, s);
            let angle = cell_angle(off);
            let chip = ChipAnchor {
                center: p.center,
                radius: chip_r,
                angle,
            };
            let order = order_by_position(p.positions, n, i);
            out.push(hex_slot(p.center + off, s, angle, chip, order, cell));
        }
    }

    fn decor(&self, p: &Params<'_>) -> Decor {
        Decor {
            hub: Shape::Hex {
                c: p.center,
                s: HUB_HEX_K * Self::side(p),
            },
            kind: HubKind::Card,
            card: None,
        }
    }

    /// Все незанятые клетки кольца (R10), вне зависимости от вместимости.
    fn placeholders(&self, used: &[u16], _capacity: usize, p: &Params<'_>, out: &mut Vec<Shape>) {
        out.clear();
        let s = Self::side(p);
        for (pos, &(q, r)) in HEX_ORBIT_CELLS.iter().enumerate() {
            if !used.iter().any(|&u| usize::from(u) == pos) {
                let c = p.center + geom::axial_to_px(i32::from(q), i32::from(r), s);
                out.push(Shape::Hex { c, s });
            }
        }
    }
}

impl HexFieldArrangement {
    fn side(p: &Params<'_>) -> f32 {
        hex_side(p.style, p.diameter, FIELD_ACROSS)
    }

    /// Центр поля: центр квадрата со сдвигом `pan · k` (R7).
    fn origin(p: &Params<'_>) -> Pos2 {
        p.center + pan_offset(p)
    }
}

impl Arrangement for HexFieldArrangement {
    fn chamfer_chips(&self) -> bool {
        true
    }

    fn fit_capacity(&self, p: &Params<'_>) -> usize {
        field_cells(sane_diameter(p.diameter), Self::side(p))
    }

    fn positions(&self, p: &Params<'_>) -> usize {
        self.fit_capacity(p)
    }

    /// Кладёт все `n` мест: позиция за числом клеток поля (одна клетка при
    /// минимуме страницы 2) — следующая клетка спирали.
    fn layout(&self, n: usize, p: &Params<'_>, out: &mut Vec<Slot>) {
        out.clear();
        let s = Self::side(p);
        let o = Self::origin(p);
        let gap = FIELD_CHIP_GAP * scale_k(p.diameter);
        for i in 0..n {
            let cell = field_cell(position_of(p, i));
            let off = geom::axial_to_px(cell.0, cell.1, s);
            let angle = cell_angle(off);
            let chip = ChipAnchor {
                center: o,
                radius: off.length() + gap,
                angle,
            };
            let order = order_by_position(p.positions, n, i);
            out.push(hex_slot(o + off, s, angle, chip, order, cell));
        }
    }

    /// Хаба нет (R9): невидимая остановка Tab на центральной клетке; в
    /// классе `Hub` — кнопка 1,75·S в центре квадрата (без сдвига).
    fn decor(&self, p: &Params<'_>) -> Decor {
        let s = Self::side(p);
        if p.hub_class {
            Decor {
                hub: Shape::Hex {
                    c: p.center,
                    s: HUB_HEX_K * s,
                },
                kind: HubKind::Button,
                card: None,
            }
        } else {
            Decor {
                hub: Shape::Hex {
                    c: Self::origin(p),
                    s,
                },
                kind: HubKind::FocusOnly,
                card: None,
            }
        }
    }

    /// Стрелки в сторону (R11): [`hex_neighbor`] со столбцом из `hint`.
    fn neighbor(&self, slots: &[Slot], i: usize, dir: Dir, hint: NavHint) -> Nav {
        hex_neighbor(slots, i, dir, hint.column_x).map_or(Nav::None, Nav::Slot)
    }

    /// Квадрат панели (R12): клетки сдвинутого поля за ним не видны и не
    /// ловят ввод.
    fn clip(&self, p: &Params<'_>) -> Option<egui::Rect> {
        Some(egui::Rect::from_center_size(
            p.center,
            Vec2::splat(sane_diameter(p.diameter)),
        ))
    }

    /// Незанятые позиции `0..capacity` (R10).
    fn placeholders(&self, used: &[u16], capacity: usize, p: &Params<'_>, out: &mut Vec<Shape>) {
        out.clear();
        let s = Self::side(p);
        let o = Self::origin(p);
        for pos in 0..capacity.min(HEX_FIELD_CELLS.len()) {
            if !used.iter().any(|&u| usize::from(u) == pos) {
                let (q, r) = field_cell(pos);
                out.push(Shape::Hex {
                    c: o + geom::axial_to_px(q, r, s),
                    s,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arrange::{ring_neighbor, scaled_style};
    use egui::{Rect, Visuals, pos2, vec2};

    fn style(d: f32) -> RadialStyle {
        scaled_style(&RadialStyle::from_visuals(&Visuals::dark()), d)
    }

    fn params(st: &RadialStyle, d: f32) -> Params<'_> {
        Params {
            center: pos2(300.0, 200.0),
            diameter: d,
            style: st,
            collapsed: false,
            chip_bounds: Rect::from_center_size(pos2(300.0, 200.0), Vec2::splat(d)),
            list_bounds: Rect::from_min_size(Pos2::ZERO, Vec2::splat(1000.0)),
            pan: Vec2::ZERO,
            positions: &[],
            hub_class: false,
            chip_width: None,
            scale: 1.0,
            quadrant: crate::arrange::Quadrant::default(),
            children: crate::arrange::ChildrenStyle::default(),
            plate: true,
            wheel: crate::arrange::wheel::WheelGeom::default(),
            count: 0,
        }
    }

    fn hex(s: &Shape) -> (Pos2, f32) {
        match *s {
            Shape::Hex { c, s } => (c, s),
            ref other => panic!("не шестигранник: {other:?}"),
        }
    }

    /// Угол от верха по часовой стрелке, `[0, 360)`.
    fn from_top(a: f32) -> f32 {
        (a + 90.0).rem_euclid(360.0)
    }

    /// Шестигранное расстояние клетки от центра (номер кольца).
    fn ring_of((q, r): (i32, i32)) -> i32 {
        (q.abs() + r.abs() + (q + r).abs()) / 2
    }

    /// Оракул «точка в шестиграннике» по полуплоскостям рёбер между
    /// вершинами `geom::polar` (независим от `Shape::contains`): знаковое
    /// расстояние, внутри > 0.
    fn oracle(c: Pos2, s: f32, p: Pos2) -> f32 {
        let v: [Pos2; 6] =
            std::array::from_fn(|i| geom::polar(c.x, c.y, s, -90.0 + 60.0 * i as f32));
        (0..6)
            .map(|i| {
                let (a, b) = (v[i], v[(i + 1) % 6]);
                let e = b - a;
                let outward = vec2(e.y, -e.x).normalized();
                -(p - a).dot(outward)
            })
            .fold(f32::INFINITY, f32::min)
    }

    fn finite_slot(s: &Slot) -> bool {
        s.shape.bounds().is_finite()
            && s.label.pos.is_finite()
            && s.chip.center.is_finite()
            && s.chip.radius.is_finite()
            && s.chip.angle.is_finite()
            && s.angle.is_finite()
    }

    fn assert_no_overlap(out: &[Slot], ctx: &str) {
        for (i, a) in out.iter().enumerate() {
            for b in &out[i + 1..] {
                let ((ca, sa), (cb, _)) = (hex(&a.shape), hex(&b.shape));
                let d = (ca - cb).length();
                assert!(d >= SQRT_3 * sa - 1e-3, "{ctx}: {d} < √3·{sa}");
            }
        }
    }

    #[test]
    fn cell_tables_match_geom_ring() {
        let wide = |t: &[(i8, i8)]| -> Vec<(i32, i32)> {
            t.iter()
                .map(|&(q, r)| (i32::from(q), i32::from(r)))
                .collect()
        };
        assert_eq!(wide(&HEX_ORBIT_CELLS), geom::ring(2));
        let want: Vec<(i32, i32)> = (0..=3).flat_map(geom::ring).collect();
        assert_eq!(wide(&HEX_FIELD_CELLS), want);
        for t in [&HEX_ORBIT_CELLS[..], &HEX_FIELD_CELLS[..]] {
            let mut u = wide(t);
            u.sort_unstable();
            u.dedup();
            assert_eq!(u.len(), t.len(), "повторы");
        }
    }

    /// H1: `HexOrbit` — 12 мест от верха по часовой, без перекрытий, хаб не
    /// задевает клетки, всё в квадрате.
    #[test]
    fn hexorbit_places_12_from_top_clockwise_without_overlap() {
        let a = HexOrbitArrangement;
        let mut out = Vec::new();
        for d in [480.0, 300.0, 200.0, 160.0] {
            let st = style(d);
            let p = params(&st, d);
            let k = d / 480.0;
            assert_eq!((a.fit_capacity(&p), a.positions(&p)), (12, 12));
            let s = hex_side(&st, d, ORBIT_ACROSS);
            if d == 480.0 {
                assert_eq!(s, 34.0, "макет: S = 34");
            }
            assert!(SQRT_3 * s >= MIN_TARGET - 1e-3, "d={d}: цель {s}");
            let hub = a.decor(&p);
            assert_eq!(hub.kind, HubKind::Card);
            assert_eq!(hex(&hub.hub), (p.center, HUB_HEX_K * s));
            for n in 0..=14 {
                a.layout(n, &p, &mut out);
                assert_eq!(out.len(), n.min(12), "d={d} n={n}");
                for (i, sl) in out.iter().enumerate() {
                    let ctx = format!("d={d} n={n} i={i}");
                    let (c, ss) = hex(&sl.shape);
                    assert_eq!(ss, s, "{ctx}");
                    assert_eq!(sl.order, i, "{ctx}");
                    assert_eq!(sl.cell, Some(geom::ring(2)[i]), "{ctx}");
                    let off = c - p.center;
                    assert!(
                        (sl.angle - off.y.atan2(off.x).to_degrees()).abs() < 1e-3,
                        "{ctx}"
                    );
                    assert!(
                        p.bounds().expand(1e-3).contains_rect(sl.shape.bounds()),
                        "{ctx}: вне квадрата"
                    );
                    // Описанные окружности хаба и клетки не пересекаются.
                    assert!(off.length() >= (HUB_HEX_K + 1.0) * s - 1e-3, "{ctx}");
                    assert!(sl.shape.contains(sl.label.pos), "{ctx}: подпись вне клетки");
                    assert!(sl.label.pos.y > c.y, "{ctx}: подпись ниже центра");
                    assert_eq!(sl.chip.center, p.center, "{ctx}");
                    assert!((sl.chip.radius - HEX_CHIP_RADIUS * k).abs() < 1e-3);
                    assert_eq!(sl.chip.angle, sl.angle);
                    if i > 0 {
                        assert!(
                            from_top(sl.angle) > from_top(out[i - 1].angle),
                            "{ctx}: не по часовой"
                        );
                    }
                }
                if let Some(first) = out.first() {
                    let (c, _) = hex(&first.shape);
                    assert!((c.x - p.center.x).abs() < 1e-3 && c.y < p.center.y);
                }
                assert_no_overlap(&out, &format!("d={d} n={n}"));
            }
        }
    }

    /// Позиции: место `i` в клетке `positions[i]`, порядок обхода — ранг
    /// позиции; заглушки — незанятые клетки (`HexOrbit` — все 12,
    /// `HexField` — `< capacity`).
    #[test]
    fn positions_and_placeholders_follow_cells() {
        let st = style(480.0);
        let pos = [4u16, 0, 11, 2];
        let p = Params {
            positions: &pos,
            ..params(&st, 480.0)
        };
        let mut out = Vec::new();
        type Case<'c> = (&'c dyn Arrangement, &'c [(i8, i8)]);
        let arrs: [Case<'_>; 2] = [
            (&HexOrbitArrangement, &HEX_ORBIT_CELLS),
            (&HexFieldArrangement, &HEX_FIELD_CELLS),
        ];
        for (a, cells) in arrs {
            a.layout(pos.len(), &p, &mut out);
            assert_eq!(out.len(), 4);
            let orders: Vec<usize> = out.iter().map(|s| s.order).collect();
            assert_eq!(orders, [2, 0, 3, 1]);
            for (sl, &k) in out.iter().zip(&pos) {
                let (q, r) = cells[usize::from(k)];
                assert_eq!(sl.cell, Some((i32::from(q), i32::from(r))));
            }
            let mut ph = Vec::new();
            a.placeholders(&pos, 10, &p, &mut ph);
            // Орбита — все 12 без занятых; поле — `0..10` без 0, 2, 4.
            let want = if cells.len() == 12 { 12 - 4 } else { 10 - 3 };
            assert_eq!(ph.len(), want);
            for s in &ph {
                assert!(
                    out.iter().all(|sl| hex(&sl.shape).0 != hex(s).0),
                    "заглушка на узле"
                );
            }
        }
    }

    /// H1: `HexField` — кольца от центра, вместимость по диаметру.
    #[test]
    fn hexfield_rings_from_center_and_capacity_by_diameter() {
        let f = HexFieldArrangement;
        let mut out = Vec::new();
        let st = style(480.0);
        let p = params(&st, 480.0);
        assert_eq!((f.fit_capacity(&p), f.positions(&p)), (37, 37));
        f.layout(37, &p, &mut out);
        assert_eq!(out.len(), 37);
        let (c0, s) = hex(&out[0].shape);
        assert_eq!((c0, s), (p.center, 34.0));
        assert_eq!((out[0].angle, out[0].chip.angle), (-90.0, -90.0));
        let rings: Vec<i32> = out
            .iter()
            .map(|sl| ring_of(sl.cell.expect("клетка")))
            .collect();
        let want: Vec<i32> = (0..=3)
            .flat_map(|r: i32| std::iter::repeat_n(r, if r == 0 { 1 } else { 6 * r as usize }))
            .collect();
        assert_eq!(rings, want, "кольца по порядку");
        for (i, sl) in out.iter().enumerate() {
            assert_eq!(sl.order, i);
            let (q, r) = HEX_FIELD_CELLS[i];
            assert_eq!(sl.cell, Some((i32::from(q), i32::from(r))));
            let (c, _) = hex(&sl.shape);
            assert!(p.bounds().contains_rect(sl.shape.bounds()), "i={i}");
            // Чипы — дальше клетки на 80 pt.
            let want_r = (c - p.center).length() + FIELD_CHIP_GAP;
            assert!((sl.chip.radius - want_r).abs() < 1e-3);
            assert_eq!(sl.chip.center, p.center);
        }
        assert_no_overlap(&out, "поле 37");

        // Границы колец.
        for s in [10.0_f32, 16.5, 34.0] {
            let mut prev = 1;
            for (r, want) in [(0usize, 1usize), (1, 7), (2, 19), (3, 37)] {
                let edge = (2 * r + 1) as f32 * SQRT_3 * s;
                assert_eq!(field_cells(edge * 1.0001, s), want, "s={s} r={r}");
                assert_eq!(field_cells(edge * 0.9999, s), prev, "s={s} r={r}");
                prev = want;
            }
            assert_eq!(field_cells(1e6, s), 37);
        }
        for (d, s) in [
            (f32::NAN, 10.0),
            (f32::INFINITY, 10.0),
            (-5.0, 10.0),
            (480.0, 0.0),
            (480.0, f32::NAN),
            (480.0, -1.0),
            (480.0, f32::INFINITY),
        ] {
            assert_eq!(field_cells(d, s), 1, "d={d} s={s}");
        }
        // Вместимость по диаметру через раскладку.
        for (d, want) in [
            (100.0, 7),
            (160.0, 19),
            (220.0, 37),
            (300.0, 37),
            (480.0, 37),
        ] {
            let st = style(d);
            assert_eq!(f.fit_capacity(&params(&st, d)), want, "d={d}");
        }

        // Хаб: невидимая остановка Tab на центральной клетке; в классе Hub —
        // кнопка 1,75·S в центре квадрата.
        let dec = f.decor(&p);
        assert_eq!(dec.kind, HubKind::FocusOnly);
        assert_eq!(hex(&dec.hub), (p.center, s));
        let hub = f.decor(&Params {
            hub_class: true,
            chip_width: None,
            scale: 1.0,
            quadrant: crate::arrange::Quadrant::default(),
            children: crate::arrange::ChildrenStyle::default(),
            plate: true,
            count: 0,
            pan: vec2(30.0, 0.0),
            ..p
        });
        assert_eq!(hub.kind, HubKind::Button);
        assert_eq!(hex(&hub.hub), (p.center, HUB_HEX_K * s));
    }

    /// H2: попадание в соты по оракулу полуплоскостей, без щелей и
    /// двойных попаданий.
    #[test]
    fn hex_hit_matches_oracle_and_tiles_have_no_gaps() {
        const STEP: f32 = 0.25;
        const EPS: f32 = 0.5;
        let mut out = Vec::new();
        let field = HexFieldArrangement;
        for d in [160.0_f32, 300.0, 480.0] {
            for pan in [Vec2::ZERO, vec2(40.0, -30.0)] {
                let st = style(d);
                let p = Params {
                    pan,
                    ..params(&st, d)
                };
                let n = field.fit_capacity(&p);
                field.layout(n, &p, &mut out);
                let cells: Vec<(Pos2, f32)> = out.iter().map(|sl| hex(&sl.shape)).collect();
                let (origin, s) = cells[0];
                let rings = match n {
                    1 => 0,
                    7 => 1,
                    19 => 2,
                    _ => 3,
                };
                let area = cells
                    .iter()
                    .fold(p.bounds(), |r, &(c, s)| {
                        r.union(Shape::Hex { c, s }.bounds())
                    })
                    .expand(2.0);
                let (nx, ny) = ((area.width() / STEP) as i32, (area.height() / STEP) as i32);
                let mut covered = 0usize;
                let mut row = Vec::new();
                for iy in 0..=ny {
                    let y = area.min.y + iy as f32 * STEP;
                    row.clear();
                    row.extend((0..cells.len()).filter(|&j| (y - cells[j].0.y).abs() <= s + 1.0));
                    for ix in 0..=nx {
                        let pt = pos2(area.min.x + ix as f32 * STEP, y);
                        let (mut hits, mut edge) = (0, false);
                        for &j in &row {
                            let (c, cs) = cells[j];
                            if (pt.x - c.x).abs() > cs + 1.0 {
                                continue;
                            }
                            let sd = oracle(c, cs, pt);
                            let got = out[j].shape.contains(pt);
                            if sd.abs() > EPS {
                                assert_eq!(got, sd > 0.0, "d={d} {pan:?} {pt:?} клетка {j}");
                            } else {
                                edge = true;
                            }
                            hits += usize::from(got);
                        }
                        // Ближайшая клетка сетки — в поле ⇔ точка в объединении.
                        let cell = geom::px_to_axial(pt - origin, s);
                        let inside = ring_of(cell) <= rings;
                        if !edge {
                            assert_eq!(hits, usize::from(inside), "d={d} {pan:?} {pt:?}");
                        }
                        covered += usize::from(hits > 0);
                    }
                }
                // Площадь объединения — ровно n клеток.
                let got = covered as f32 * STEP * STEP;
                let want = n as f32 * 1.5 * SQRT_3 * s * s;
                assert!((got - want).abs() / want < 0.01, "d={d}: {got} vs {want}");
            }
        }
        // Орбита: клетки не пересекаются, `contains` совпадает с оракулом.
        let st = style(480.0);
        let p = params(&st, 480.0);
        HexOrbitArrangement.layout(12, &p, &mut out);
        let b = p.bounds();
        let mut y = b.min.y;
        while y <= b.max.y {
            let mut x = b.min.x;
            while x <= b.max.x {
                let pt = pos2(x, y);
                let mut hits = 0;
                for sl in &out {
                    let (c, s) = hex(&sl.shape);
                    let sd = oracle(c, s, pt);
                    let got = sl.shape.contains(pt);
                    if sd.abs() > EPS {
                        assert_eq!(got, sd > 0.0, "орбита {pt:?}");
                        hits += usize::from(got);
                    }
                }
                assert!(hits <= 1, "орбита {pt:?}: {hits}");
                x += 1.0;
            }
            y += 1.0;
        }
    }

    #[test]
    fn pan_moves_cells_and_chip_anchors_together() {
        let d = 300.0;
        let k = d / 480.0;
        let st = style(d);
        let p0 = params(&st, d);
        let f = HexFieldArrangement;
        let n = f.fit_capacity(&p0);
        let (mut a, mut b) = (Vec::new(), Vec::new());
        f.layout(n, &p0, &mut a);
        let near = |u: Vec2, v: Vec2| (u - v).length() < 1e-3;
        for (pan, shift) in [
            (vec2(30.0, -20.0), vec2(30.0, -20.0) * k),
            // Длиннее предела — зажимается до 92.
            (vec2(300.0, 400.0), vec2(55.2, 73.6) * k),
        ] {
            let p1 = Params { pan, ..p0 };
            f.layout(n, &p1, &mut b);
            assert_eq!(a.len(), b.len());
            for (x, y) in a.iter().zip(&b) {
                assert!(near(hex(&y.shape).0 - hex(&x.shape).0, shift), "{pan:?}");
                assert!(near(y.label.pos - x.label.pos, shift));
                assert!(near(y.chip.center - x.chip.center, shift));
                assert!((y.chip.radius - x.chip.radius).abs() < 1e-3);
                assert_eq!((y.chip.angle, y.angle), (x.chip.angle, x.angle));
            }
            assert!(near(
                hex(&f.decor(&p1).hub).0 - hex(&f.decor(&p0).hub).0,
                shift
            ));
            let (mut ph0, mut ph1) = (Vec::new(), Vec::new());
            f.placeholders(&[0, 1], n, &p0, &mut ph0);
            f.placeholders(&[0, 1], n, &p1, &mut ph1);
            assert_eq!(ph0.len(), n - 2);
            for (x, y) in ph0.iter().zip(&ph1) {
                assert!(near(hex(y).0 - hex(x).0, shift));
            }
            // Орбита из сот сдвига не знает.
            let o = HexOrbitArrangement;
            o.layout(12, &p0, &mut a);
            o.layout(12, &p1, &mut b);
            assert_eq!(a, b);
            f.layout(n, &p0, &mut a);
        }
    }

    #[test]
    fn degenerate_sizes_and_garbage_do_not_panic() {
        let arrs: [&dyn Arrangement; 2] = [&HexOrbitArrangement, &HexFieldArrangement];
        let mut out = Vec::new();
        let mut ph = Vec::new();
        for d in [0.0, 1.0, f32::NAN, f32::INFINITY, 1e9] {
            for pan in [
                Vec2::ZERO,
                vec2(f32::NAN, 1.0),
                vec2(1e9, -1e9),
                vec2(f32::INFINITY, 0.0),
            ] {
                for bad_hex in [false, true] {
                    let mut st = style(d);
                    if bad_hex {
                        st.hex_size = f32::NAN;
                    }
                    for hub_class in [false, true] {
                        let p = Params {
                            pan,
                            hub_class,
                            ..params(&st, d)
                        };
                        let ctx = format!("d={d} {pan:?} hex={bad_hex}");
                        for (ai, a) in arrs.iter().enumerate() {
                            let fit = a.fit_capacity(&p);
                            let npos = a.positions(&p);
                            assert!(fit >= 1 && npos >= 1, "{ctx}");
                            for n in [0, 1, 2, fit, fit + 3] {
                                let positions: Vec<u16> = (0..n as u16).collect();
                                for ps in [&[][..], &positions[..]] {
                                    let pp = Params { positions: ps, ..p };
                                    a.layout(n, &pp, &mut out);
                                    if ai == 1 {
                                        assert_eq!(out.len(), n, "{ctx}: поле кладёт все");
                                    } else {
                                        assert_eq!(out.len(), n.min(12), "{ctx}");
                                    }
                                    assert!(out.iter().all(finite_slot), "{ctx} n={n}");
                                }
                            }
                            assert!(a.decor(&p).hub.bounds().is_finite(), "{ctx}");
                            a.placeholders(&[], fit, &p, &mut ph);
                            assert!(ph.len() <= npos.max(fit), "{ctx}");
                            assert!(ph.iter().all(|s| s.bounds().is_finite()), "{ctx}");
                        }
                    }
                }
            }
        }
        // Одна клетка при минимуме страницы 2 (узел + циклический): поле
        // кладёт оба места, не друг на друга.
        let st = style(1.0);
        let p = Params {
            positions: &[0, 1],
            ..params(&st, 1.0)
        };
        assert_eq!(HexFieldArrangement.fit_capacity(&p), 1);
        HexFieldArrangement.layout(2, &p, &mut out);
        assert_eq!(out.len(), 2);
        assert_no_overlap(&out, "d=1");
        // Позиции за таблицей (вырожденный случай) — дальше по спирали.
        let far_pos = [36u16, 37, 60];
        let st = style(480.0);
        let p = Params {
            positions: &far_pos,
            ..params(&st, 480.0)
        };
        HexFieldArrangement.layout(3, &p, &mut out);
        assert_eq!(out.len(), 3);
        assert_eq!(out[1].cell.map(ring_of), Some(4));
        assert_no_overlap(&out, "за таблицей");
    }

    #[test]
    fn lens_profile_matches_spec() {
        let e = std::f32::consts::E;
        for k in [1.0_f32, 0.5] {
            let c = pos2(100.0, 50.0);
            let l = lens(c, c, k, 1.0);
            assert_eq!(l.g, 1.0);
            assert!((l.scale - 1.55).abs() < 1e-6);
            assert_eq!(l.offset, Vec2::ZERO);
            let at = |dist: f32, dir: Vec2| lens(c, c - dir * dist, k, 1.0);
            let l = at(LENS_SIGMA * k, vec2(1.0, 0.0));
            assert!((l.g - 1.0 / e).abs() < 1e-5, "k={k}: {}", l.g);
            assert!((l.scale - (1.0 + 0.55 / e)).abs() < 1e-5);
            for i in 0..=400 {
                let dist = i as f32 * 0.75;
                for dir in [vec2(1.0, 0.0), vec2(-0.6, 0.8), vec2(0.0, -1.0)] {
                    let l = at(dist, dir);
                    assert!(l.offset.length() <= LENS_SHIFT * k + 1e-4, "k={k} d={dist}");
                    assert!(l.offset.length() <= LENS_SHIFT * k * l.g + 1e-4);
                    // От указателя: по направлению «указатель → клетка».
                    if l.offset.length() > 1e-4 {
                        let u = l.offset.normalized();
                        assert!((u - dir).length() < 1e-3, "k={k} d={dist} {u:?}");
                    }
                    // Нет скачка у указателя: сдвиг растёт от нуля.
                    assert!(l.offset.length() <= LENS_SHIFT * k * dist / (LENS_SIGMA * k) + 1e-4);
                    assert!((0.0..=1.0).contains(&l.g));
                }
            }
            // Сила лупы масштабирует g.
            let half = lens(c, c, k, 0.5);
            assert_eq!(half.g, 0.5);
            assert!((half.scale - (1.0 + 0.55 * 0.5)).abs() < 1e-6);
        }
        let c = pos2(10.0, 10.0);
        for l in [
            lens(c, pos2(12.0, 10.0), 1.0, 0.0),
            lens(c, pos2(f32::NAN, 10.0), 1.0, 1.0),
            lens(pos2(f32::INFINITY, 0.0), c, 1.0, 1.0),
            lens(c, pos2(12.0, 10.0), f32::NAN, 1.0),
            lens(c, pos2(12.0, 10.0), 0.0, 1.0),
            lens(c, pos2(12.0, 10.0), 1.0, f32::NAN),
            lens(c, pos2(12.0, 10.0), 1.0, -1.0),
        ] {
            assert_eq!(l, Lens::NONE);
        }
        // Подъём приглушения лупой.
        let far = (0.88, 0.55);
        assert_eq!(Lens::NONE.lift(far), far);
        let full = lens(c, c, 1.0, 1.0);
        assert_eq!(full.lift(far), (1.0, 1.0));
        let (a, b) = Lens { g: 0.5, ..full }.lift(far);
        assert!((a - 0.94).abs() < 1e-6 && (b - 0.775).abs() < 1e-6);

        // Параллакс: к смещению указателя от центра, гаснет с g и силой.
        let (pt, ctr) = (pos2(140.0, 80.0), pos2(100.0, 100.0));
        let v = parallax(pt, ctr, 0.0, 1.0);
        assert!((v - vec2(40.0, -20.0) * PARALLAX).length() < 1e-5);
        assert!(
            (parallax(pt, ctr, 0.5, 0.5) - vec2(40.0, -20.0) * PARALLAX * 0.25).length() < 1e-5
        );
        assert_eq!(parallax(pt, ctr, 1.0, 1.0), Vec2::ZERO);
        assert_eq!(parallax(pt, ctr, 0.0, 0.0), Vec2::ZERO);
        assert_eq!(parallax(pos2(f32::NAN, 0.0), ctr, 0.0, 1.0), Vec2::ZERO);
        assert_eq!(parallax(pt, ctr, f32::NAN, 1.0), Vec2::ZERO);
        assert_eq!(parallax(pt, ctr, 0.0, f32::INFINITY), Vec2::ZERO);
    }

    /// Эффекты поля как в рисовании: центр поля (невидимый хаб со сдвигом),
    /// досягаемость по местам, активация по хит-клеткам мест.
    fn fx_of(
        f: &HexFieldArrangement,
        p: &Params<'_>,
        out: &[Slot],
        at: Pos2,
        ls: f32,
        ps: f32,
    ) -> FieldFx {
        let decor = f.decor(p);
        let origin = if decor.kind == HubKind::FocusOnly {
            decor.hub.bounds().center()
        } else {
            p.center
        };
        let reach = out
            .iter()
            .map(|sl| {
                let (c, s) = hex(&sl.shape);
                (c - origin).length() + s
            })
            .fold(0.0, f32::max);
        let k = p.diameter / BASE_DIAMETER;
        FieldFx {
            at,
            lens: ls,
            parallax: ps,
            origin,
            reach,
            w: field_activation(at, out.iter().map(|sl| &sl.shape), k),
        }
    }

    /// Оракул R4 (B2): при любой точке внутри поля нарисованная сота клетки
    /// под точкой (лупа, параллакс с потолком и активацией, приглушение
    /// дальних, страховка) — по независимым полуплоскостям:
    /// - полная лупа (с параллаксом и без) — содержит точку с запасом;
    /// - неполная лупа и `lens(false)` с параллаксом — зазор не больше
    ///   разницы хита и картинки без эффектов плюс потолок параллакса
    ///   (документированный предел: картинка 93 % клетки меньше хита).
    ///
    /// Диаметры 480, 220, 160, 100; сдвиг поля 0 и (60, 40).
    #[test]
    fn picture_under_pointer_contains_pointer() {
        let f = HexFieldArrangement;
        let mut out = Vec::new();
        // (сила лупы, сила параллакса, строго).
        let modes = [
            (1.0, 1.0, true),
            (1.0, 0.0, true),
            (0.5, 1.0, false),
            (0.0, 1.0, false),
        ];
        for d in [480.0_f32, 220.0, 160.0, 100.0] {
            for pan in [Vec2::ZERO, vec2(60.0, 40.0)] {
                let k = d / 480.0;
                let st = style(d);
                let p = Params {
                    pan,
                    ..params(&st, d)
                };
                f.layout(f.fit_capacity(&p), &p, &mut out);
                let b = p.bounds();
                let mut checked = 0usize;
                let mut y = b.min.y;
                while y <= b.max.y {
                    let mut x = b.min.x;
                    while x <= b.max.x {
                        let pt = pos2(x, y);
                        if let Some(sl) = out.iter().find(|sl| sl.shape.contains(pt)) {
                            let (c, s) = hex(&sl.shape);
                            for (ls, ps, strict) in modes {
                                let fx = fx_of(&f, &p, &out, pt, ls, ps);
                                assert_eq!(fx.w, 1.0, "в хит-клетке содержимого w = 1");
                                let pic = picture(&fx, c, s, k, p.center, true, 0.1);
                                let sd = s * HEX_DRAW * pic.scale;
                                let inset = oracle(c + pic.shift, sd, pt);
                                if strict {
                                    assert!(
                                        inset >= 0.05,
                                        "d={d} {pan:?} {pt:?} лупа {ls}: {inset}"
                                    );
                                } else {
                                    let (fs, _) = far((c - p.center).length(), k);
                                    let gap = s * COS30_T * (1.0 - HEX_DRAW * fs);
                                    assert!(
                                        -inset <= gap + PARALLAX_CAP * k + 1e-3,
                                        "d={d} {pan:?} {pt:?} лупа {ls}: {inset} > {gap}"
                                    );
                                }
                            }
                            checked += 1;
                        }
                        x += 1.0;
                    }
                    y += 1.0;
                }
                assert!(checked > 1_000, "d={d}: {checked}");
            }
        }
    }

    /// Страховка R4 непрерывна (B2): путь указателя через всё поле мелким
    /// шагом — сдвиг картинки любой клетки меняется на шаг не больше, чем
    /// позволяет гладкость лупы (никаких скачков на границах клеток, где
    /// включается и выключается поправка). Диаметры с поправкой: 100 и 160.
    #[test]
    fn guard_is_continuous_across_cell_borders() {
        let f = HexFieldArrangement;
        let mut out = Vec::new();
        for d in [100.0_f32, 160.0, 480.0] {
            let k = d / 480.0;
            let st = style(d);
            let p = params(&st, d);
            f.layout(f.fit_capacity(&p), &p, &mut out);
            let b = p.bounds();
            for (a, z) in [
                (b.left_top(), b.right_bottom()),
                (b.left_center(), b.right_center()),
                (b.center_top(), b.center_bottom()),
            ] {
                let n = 4000;
                let mut prev: Option<Vec<Vec2>> = None;
                for i in 0..=n {
                    let at = a + (z - a) * (i as f32 / n as f32);
                    let fx = fx_of(&f, &p, &out, at, 1.0, 1.0);
                    let pics: Vec<Vec2> = out
                        .iter()
                        .map(|sl| {
                            let (c, s) = hex(&sl.shape);
                            picture(&fx, c, s, k, p.center, true, 0.1).shift
                        })
                        .collect();
                    if let Some(prev) = &prev {
                        let step = (z - a).length() / n as f32;
                        for (u, v) in prev.iter().zip(&pics) {
                            assert!(
                                (*u - *v).length() <= 2.0 * step + 1e-3,
                                "d={d} {at:?}: {u:?} → {v:?}"
                            );
                        }
                    }
                    prev = Some(pics);
                }
            }
        }
    }

    /// Над пустотой поле не плывёт (B2): у редкого поля (7 мест) путь
    /// указателя от центра клетки кольца 1 наружу — картинки всех мест меняются
    /// непрерывно (без скачка на границе клетки и на `12·k`), а дальше `12·k`
    /// от содержимого — ровно как без эффектов.
    #[test]
    fn effects_fade_out_over_void_without_jumps() {
        let f = HexFieldArrangement;
        let mut out = Vec::new();
        for d in [480.0_f32, 160.0] {
            let k = d / 480.0;
            let st = style(d);
            let p = params(&st, d);
            f.layout(7, &p, &mut out);
            let (c1, _) = hex(&out[1].shape);
            let dir = (c1 - p.center).normalized();
            let step = 0.05 * k;
            let mut prev: Option<Vec<Vec2>> = None;
            let mut t = 0.0;
            while t <= 90.0 * k {
                let at = c1 + dir * t;
                let fx = fx_of(&f, &p, &out, at, 1.0, 1.0);
                let pics: Vec<Vec2> = out
                    .iter()
                    .map(|sl| {
                        let (c, s) = hex(&sl.shape);
                        picture(&fx, c, s, k, p.center, true, 0.1).shift
                    })
                    .collect();
                if let Some(prev) = &prev {
                    for (a, b) in prev.iter().zip(&pics) {
                        assert!((*a - *b).length() <= 0.3, "d={d} t={t}: {a:?} → {b:?}");
                    }
                }
                let dist = out
                    .iter()
                    .map(|sl| {
                        let (c, s) = hex(&sl.shape);
                        hex_distance(at, c, s)
                    })
                    .fold(f32::INFINITY, f32::min);
                if dist >= FX_REACH * k {
                    assert_eq!(fx.w, 0.0);
                    for (sl, v) in out.iter().zip(&pics) {
                        let (c, s) = hex(&sl.shape);
                        let none = picture(&FieldFx::NONE, c, s, k, p.center, true, 0.1);
                        assert_eq!(*v, none.shift, "d={d} t={t}: дальше 12k");
                    }
                }
                prev = Some(pics);
                t += step;
            }
        }
    }

    const COS30_T: f32 = 0.866_025_4;

    /// Контрпример Codex к исходной формуле (B2): D = 160, k = 1/3,
    /// S = 28/√3, клетка (−28; 48,49742), указатель (−28; 32,34778) у её
    /// верхней вершины — полная лупа с прежним параллаксом без потолка
    /// выпускала указатель на ≈ 0,0161 pt. Потолок `3·k` и страховка
    /// [`keep_under`] его закрывают.
    #[test]
    fn codex_counterexample_is_closed() {
        let k = 1.0 / 3.0;
        let s = 28.0 / 3.0_f32.sqrt();
        let (c, pt) = (pos2(-28.0, 48.497_42), pos2(-28.0, 32.347_78));
        assert!(oracle(c, s, pt) > 0.0, "указатель в хит-клетке");
        // Прежняя формула: параллакс без потолка, без страховки.
        let l = lens(c, pt, k, 1.0);
        let old = parallax(pt, Pos2::ZERO, l.g, 1.0);
        let (fs, _) = l.lift(far(c.to_vec2().length(), k));
        let sd = s * HEX_DRAW * fs * l.scale;
        let inset = oracle(c + l.offset + old, sd, pt);
        assert!((inset + 0.0161).abs() < 2e-3, "воспроизведение: {inset}");
        // Страховка сама по себе закрывает его.
        let fixed = keep_under(c + l.offset + old, pt, sd, 0.0);
        assert!(oracle(fixed, sd, pt) >= -1e-4);
        // Новая формула.
        let fx = FieldFx {
            at: pt,
            lens: 1.0,
            parallax: 1.0,
            origin: Pos2::ZERO,
            reach: 1e3,
            w: 1.0,
        };
        let pic = picture(&fx, c, s, k, Pos2::ZERO, true, 0.1);
        let inset = oracle(c + pic.shift, s * HEX_DRAW * pic.scale, pt);
        assert!(inset >= 0.09, "новая формула: {inset}");
    }

    /// Расстояние до шестигранника — против перебора отрезков контура.
    #[test]
    fn hex_distance_matches_segment_oracle() {
        let (c, s) = (pos2(10.0, -5.0), 20.0);
        let v: [Pos2; 6] =
            std::array::from_fn(|i| geom::polar(c.x, c.y, s, -90.0 + 60.0 * i as f32));
        let seg = |p: Pos2, a: Pos2, b: Pos2| {
            let e = b - a;
            let t = ((p - a).dot(e) / e.length_sq()).clamp(0.0, 1.0);
            (p - (a + e * t)).length()
        };
        for iy in -40..=40 {
            for ix in -40..=40 {
                let p = c + vec2(ix as f32, iy as f32);
                let want = if oracle(c, s, p) >= 0.0 {
                    0.0
                } else {
                    (0..6)
                        .map(|i| seg(p, v[i], v[(i + 1) % 6]))
                        .fold(f32::INFINITY, f32::min)
                };
                let got = hex_distance(p, c, s);
                assert!((got - want).abs() < 1e-3, "{p:?}: {got} vs {want}");
            }
        }
        assert_eq!(hex_distance(pos2(f32::NAN, 0.0), c, s), f32::INFINITY);
        assert_eq!(hex_distance(c, c, f32::NAN), f32::INFINITY);
    }

    /// Активация: 1 внутри, 0 дальше 12·k, монотонна, гладкие края;
    /// потолок параллакса; страховка возвращает ближайший допустимый центр.
    #[test]
    fn activation_cap_and_keep_under() {
        for k in [1.0_f32, 0.5, 1.0 / 3.0] {
            assert_eq!(activation(0.0, k), 1.0);
            assert_eq!(activation(FX_REACH * k, k), 0.0);
            assert_eq!(activation(1e9, k), 0.0);
            let mut prev = 1.0;
            for i in 0..=120 {
                let w = activation(i as f32 * 0.1 * k, k);
                assert!(w <= prev + 1e-6 && (0.0..=1.0).contains(&w));
                prev = w;
            }
            // Нулевая производная на краях.
            let e = 1e-3 * k;
            assert!(1.0 - activation(e, k) < 1e-4);
            assert!(activation(FX_REACH * k - e, k) < 1e-4);
            let v = vec2(30.0, -40.0);
            assert!((cap_parallax(v, k).length() - PARALLAX_CAP * k).abs() < 1e-4);
            assert_eq!(cap_parallax(vec2(0.5, 0.0) * k, k), vec2(0.5, 0.0) * k);
        }
        assert_eq!(activation(f32::NAN, 1.0), 0.0);
        assert_eq!(cap_parallax(vec2(f32::NAN, 0.0), 1.0), Vec2::ZERO);
        // Страховка: результат допустим, и ближе него допустимого нет
        // (перебор по сетке допустимых центров).
        let (pt, sd) = (pos2(0.0, 0.0), 10.0);
        for (rx, ry) in [
            (30.0, 0.0),
            (0.0, -25.0),
            (12.0, 13.0),
            (-9.0, 8.5),
            (2.0, 1.0),
        ] {
            let raw = pos2(rx, ry);
            let got = keep_under(raw, pt, sd, 0.0);
            assert!(oracle(got, sd, pt) >= -1e-4, "{raw:?} → {got:?}");
            let dist = (got - raw).length();
            for iy in -60..=60 {
                for ix in -60..=60 {
                    let cand = pos2(ix as f32 * 0.25, iy as f32 * 0.25);
                    if oracle(cand, sd, pt) >= 0.0 {
                        assert!((cand - raw).length() >= dist - 1e-3, "{raw:?}: {cand:?}");
                    }
                }
            }
        }
        assert!(keep_under(pos2(f32::NAN, 0.0), pt, sd, 0.0).x.is_nan());
    }

    #[test]
    fn far_and_pan_helpers() {
        for k in [1.0_f32, 0.5] {
            assert_eq!(far(0.0, k), (1.0, 1.0));
            assert_eq!(far(100.0 * k, k), (1.0, 1.0));
            assert_eq!(far(100.0 * k + 0.01, k), (0.95, 0.8));
            assert_eq!(far(150.0 * k, k), (0.95, 0.8));
            assert_eq!(far(150.0 * k + 0.01, k), (0.88, 0.55));
            assert_eq!(far(1e9, k), (0.88, 0.55));
        }
        assert_eq!(far(f32::NAN, 1.0), (1.0, 1.0));
        assert_eq!(far(200.0, f32::NAN), (1.0, 1.0));

        let near = |u: Vec2, v: Vec2| (u - v).length() < 1e-3;
        assert!(near(clamp_pan(vec2(300.0, 400.0)), vec2(55.2, 73.6)));
        assert!((clamp_pan(vec2(-1e9, 1e9)).length() - PAN_LIMIT).abs() < 1e-3);
        assert!((clamp_pan(vec2(3e30, 0.0)).length() - PAN_LIMIT).abs() < 1e-3);
        assert_eq!(clamp_pan(vec2(30.0, -40.0)), vec2(30.0, -40.0));
        assert_eq!(clamp_pan(Vec2::ZERO), Vec2::ZERO);
        // Идемпотентность по битам (A7): панель зажимает сдвиг дважды за кадр
        // (вход и итог), итог сравнивается с приведённым входом — разница в
        // последнем бите давала бы кадр каждый кадр.
        for i in 0..3600u32 {
            let a = (i as f32 * 0.1).to_radians();
            for len in [50.0f32, 92.0, 92.000_01, 93.0, 1e3, 1e9, 3e30] {
                let p = vec2(a.cos(), a.sin()) * len;
                let once = clamp_pan(p);
                let twice = clamp_pan(once);
                assert_eq!(
                    (once.x.to_bits(), once.y.to_bits()),
                    (twice.x.to_bits(), twice.y.to_bits()),
                    "{p:?}"
                );
            }
        }
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(clamp_pan(vec2(bad, 1.0)), Vec2::ZERO);
            assert_eq!(clamp_pan(vec2(1.0, bad)), Vec2::ZERO);
            assert_eq!(filter_pan(vec2(bad, 1.0)), Vec2::ZERO);
        }
        assert!(near(
            filter_pan(vec2(300.0, 400.0)),
            vec2(-55.2, -73.6) * 0.6
        ));
        assert!(near(filter_pan(vec2(10.0, 0.0)), vec2(-6.0, 0.0)));
        assert_eq!(filter_pan(Vec2::ZERO), Vec2::ZERO);
        assert_eq!(FILTER_PAN_K, 0.6);
    }

    const ARROWS: [Dir; 4] = [Dir::Left, Dir::Right, Dir::Up, Dir::Down];

    fn center_of(s: &Slot) -> Pos2 {
        s.shape.bounds().center()
    }

    /// Место с клеткой `cell`.
    fn at(out: &[Slot], cell: (i32, i32)) -> usize {
        out.iter()
            .position(|s| s.cell == Some(cell))
            .unwrap_or_else(|| panic!("нет клетки {cell:?}"))
    }

    /// Оракул R11 перебором (независимо от [`hex_neighbor`]): все места в
    /// конусе `cos > 0,45`; минимум `d/cos`; ничья (в долях стороны < 1e-3)
    /// — ближе к `column_x`, затем правее, затем выше, затем меньший индекс.
    fn oracle_neighbor(out: &[Slot], i: usize, dir: Dir, column_x: Option<f32>) -> Option<usize> {
        let v = match dir {
            Dir::Left => vec2(-1.0, 0.0),
            Dir::Right => vec2(1.0, 0.0),
            Dir::Up => vec2(0.0, -1.0),
            Dir::Down => vec2(0.0, 1.0),
            Dir::Home | Dir::End => unreachable!(),
        };
        let (_, s) = hex(&out[i].shape);
        let tol = 1e-3 * s;
        let me = center_of(&out[i]);
        // (d/cos, |x − столбец|, x, y, индекс)
        let mut cand: Vec<(f32, f32, f32, f32, usize)> = Vec::new();
        for (j, sl) in out.iter().enumerate() {
            if j == i {
                continue;
            }
            let c = center_of(sl);
            let off = c - me;
            let d = off.length();
            let cos = off.dot(v) / d;
            if cos > NAV_COS {
                let col = column_x.map_or(0.0, |x| (c.x - x).abs());
                cand.push((d / cos, col, c.x, c.y, j));
            }
        }
        let best = cand.iter().map(|c| c.0).reduce(f32::min)?;
        cand.retain(|c| c.0 - best < tol);
        let best = cand.iter().map(|c| c.1).fold(f32::INFINITY, f32::min);
        cand.retain(|c| c.1 - best < tol);
        let best = cand.iter().map(|c| c.2).fold(f32::NEG_INFINITY, f32::max);
        cand.retain(|c| best - c.2 < tol);
        let best = cand.iter().map(|c| c.3).fold(f32::INFINITY, f32::min);
        cand.retain(|c| c.3 - best < tol);
        cand.iter().map(|c| c.4).min()
    }

    /// H6: стрелки поля совпадают с перебором для 37, 19, 7 мест, без сдвига
    /// и со сдвигом, без столбца и с каждым столбцом поля (и между ними).
    #[test]
    fn hex_neighbor_matches_bruteforce_oracle() {
        let f = HexFieldArrangement;
        let mut out = Vec::new();
        let mut checked = 0usize;
        for (d, want) in [(480.0_f32, 37usize), (160.0, 19), (100.0, 7)] {
            for pan in [Vec2::ZERO, vec2(40.0, -25.0)] {
                let st = style(d);
                let p = Params {
                    pan,
                    ..params(&st, d)
                };
                let n = f.fit_capacity(&p);
                assert_eq!(n, want, "d={d}");
                // Всё поле и (у 37) поле с дырами — незанятыми позициями.
                let mut sets: Vec<Vec<u16>> = vec![Vec::new()];
                if n == 37 {
                    sets.push((0..37).filter(|p| p % 3 != 1).collect());
                    sets.push((0..37).filter(|p| p % 2 == 0).collect());
                    sets.push(vec![0, 1, 3, 20, 22, 33]);
                }
                for set in &sets {
                    if set.is_empty() {
                        f.layout(n, &p, &mut out);
                    } else {
                        let pp = Params {
                            positions: set,
                            ..p
                        };
                        f.layout(set.len(), &pp, &mut out);
                    }
                    let mut columns: Vec<Option<f32>> = vec![None];
                    for sl in &out {
                        let x = center_of(sl).x;
                        columns.extend([Some(x), Some(x + 3.0), Some(x - 7.5)]);
                    }
                    for i in 0..out.len() {
                        for dir in ARROWS {
                            for &col in &columns {
                                let want = oracle_neighbor(&out, i, dir, col);
                                let got = hex_neighbor(&out, i, dir, col);
                                let ctx = format!("d={d} {pan:?} {set:?} i={i} {dir:?} {col:?}");
                                assert_eq!(got, want, "{ctx}");
                                let nav = f.neighbor(
                                    &out,
                                    i,
                                    dir,
                                    NavHint {
                                        column_x: col,
                                        open: None,
                                    },
                                );
                                assert_eq!(nav, got.map_or(Nav::None, Nav::Slot));
                                checked += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(checked > 60_000, "{checked}");
        // Дыра: восточной клетки нет — → из центра к северо-восточной и
        // юго-восточной поровну (d/cos, x); ничья — выше.
        let st = style(480.0);
        let pos = [0u16, 3, 1];
        let p = Params {
            positions: &pos,
            ..params(&st, 480.0)
        };
        f.layout(3, &p, &mut out);
        assert_eq!(hex_neighbor(&out, 0, Dir::Right, None), Some(2));
        assert_eq!(hex_neighbor(&out, 0, Dir::Right, Some(0.0)), Some(2));
    }

    /// Сдвиг поля стрелок не меняет: тот же ответ при столбце, сдвинутом
    /// вместе с полем.
    #[test]
    fn hex_neighbor_is_pan_invariant() {
        let f = HexFieldArrangement;
        let st = style(480.0);
        let p0 = params(&st, 480.0);
        let pan = vec2(40.0, -25.0);
        let p1 = Params { pan, ..p0 };
        let (mut a, mut b) = (Vec::new(), Vec::new());
        f.layout(37, &p0, &mut a);
        f.layout(37, &p1, &mut b);
        let shift = pan_offset(&p1);
        assert_eq!(shift, pan);
        for i in 0..37 {
            for dir in ARROWS {
                for col in [None, Some(300.0), Some(300.0 + 29.4)] {
                    let moved = col.map(|x| x + shift.x);
                    assert_eq!(
                        hex_neighbor(&a, i, dir, col),
                        hex_neighbor(&b, i, dir, moved),
                        "i={i} {dir:?} {col:?}"
                    );
                }
            }
        }
    }

    /// Из центра: → восток, ← запад, ↑ северо-восток, ↓ юго-восток; с
    /// запомненным столбцом центра повторная ↑ возвращается в столбец
    /// (зигзаг); каждая из шести соседних клеток — не больше двух нажатий.
    #[test]
    fn all_six_neighbors_reachable() {
        let f = HexFieldArrangement;
        for (d, n) in [(480.0_f32, 37), (160.0, 19), (100.0, 7)] {
            let st = style(d);
            let p = params(&st, d);
            let mut out = Vec::new();
            f.layout(n, &p, &mut out);
            let c = at(&out, (0, 0));
            let go = |i: usize, dir: Dir, col: Option<f32>| hex_neighbor(&out, i, dir, col);
            assert_eq!(
                go(c, Dir::Right, None),
                Some(at(&out, (1, 0))),
                "d={d} восток"
            );
            assert_eq!(
                go(c, Dir::Left, None),
                Some(at(&out, (-1, 0))),
                "d={d} запад"
            );
            assert_eq!(go(c, Dir::Up, None), Some(at(&out, (1, -1))), "d={d} СВ");
            assert_eq!(go(c, Dir::Down, None), Some(at(&out, (0, 1))), "d={d} ЮВ");
            let col = Some(center_of(&out[c]).x);
            let ne = at(&out, (1, -1));
            let se = at(&out, (0, 1));
            if n > 7 {
                // Зигзаг: СВ, затем снова ↑ — клетка прямо над центром.
                assert_eq!(go(ne, Dir::Up, col), Some(at(&out, (1, -2))), "d={d}");
                assert_eq!(go(se, Dir::Down, col), Some(at(&out, (-1, 2))), "d={d}");
                // Без столбца — правее.
                assert_eq!(go(ne, Dir::Up, None), Some(at(&out, (2, -2))), "d={d}");
            }
            // ↓ с СВ с тем же столбцом — назад в центр.
            assert_eq!(go(ne, Dir::Down, col), Some(c), "d={d}");
            assert_eq!(go(se, Dir::Up, col), Some(c), "d={d}");
            // Все шесть соседей — за ≤ 2 нажатия (перебор пар стрелок).
            for cell in geom::ring(1) {
                let target = at(&out, cell);
                let reach = ARROWS.iter().any(|&a| {
                    let Some(j) = go(c, a, col) else {
                        return false;
                    };
                    j == target
                        || ARROWS
                            .iter()
                            .any(|&b| go(j, b, Some(center_of(&out[c]).x)) == Some(target))
                });
                assert!(reach, "d={d}: {cell:?} не достижима за 2 нажатия");
            }
        }
    }

    /// С крайних клеток стрелка наружу — `Nav::None`; одно место — всё
    /// `None`, кроме Home/End; Home — центральная клетка (позиция 0), End —
    /// наибольший порядок.
    #[test]
    fn no_neighbor_beyond_edge() {
        let f = HexFieldArrangement;
        let st = style(480.0);
        let p = params(&st, 480.0);
        let mut out = Vec::new();
        f.layout(37, &p, &mut out);
        let nav = |i: usize, dir: Dir| f.neighbor(&out, i, dir, NavHint::default());
        for (cell, dir) in [
            ((3, 0), Dir::Right),
            ((-3, 0), Dir::Left),
            ((0, -3), Dir::Up),
            ((1, -3), Dir::Up),
            ((3, -3), Dir::Up),
            ((0, 3), Dir::Down),
            ((-3, 3), Dir::Down),
            ((-2, 3), Dir::Down),
        ] {
            assert_eq!(nav(at(&out, cell), dir), Nav::None, "{cell:?} {dir:?}");
        }
        // Угол верхнего ряда: → не наружу — в конусе ±63° юго-восточный сосед.
        assert_eq!(
            nav(at(&out, (3, -3)), Dir::Right),
            Nav::Slot(at(&out, (3, -2)))
        );
        for i in 0..37 {
            assert_eq!(nav(i, Dir::Home), Nav::Slot(0), "i={i}");
            assert_eq!(nav(i, Dir::End), Nav::Slot(36), "i={i}");
        }
        assert_eq!(nav(37, Dir::Right), Nav::None, "вне мест");
        assert_eq!(f.neighbor(&[], 0, Dir::Home, NavHint::default()), Nav::None);

        // Позиции вразнобой: Home — позиция 0 (центр), End — наибольшая.
        let pos = [12u16, 0, 30, 5];
        let pp = Params {
            positions: &pos,
            ..p
        };
        f.layout(4, &pp, &mut out);
        let nav = |i: usize, dir: Dir| f.neighbor(&out, i, dir, NavHint::default());
        assert_eq!(nav(0, Dir::Home), Nav::Slot(1));
        assert_eq!(nav(1, Dir::End), Nav::Slot(2));

        // Одно место.
        f.layout(1, &p, &mut out);
        for dir in ARROWS {
            for col in [None, Some(300.0)] {
                assert_eq!(
                    f.neighbor(
                        &out,
                        0,
                        dir,
                        NavHint {
                            column_x: col,
                            open: None
                        }
                    ),
                    Nav::None
                );
            }
        }
        assert_eq!(nav_one(&f, &out, Dir::Home), Nav::Slot(0));
        assert_eq!(nav_one(&f, &out, Dir::End), Nav::Slot(0));

        // Мусор в столбце не паникует и не меняет ответ без ничьей.
        f.layout(37, &p, &mut out);
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for i in 0..37 {
                for dir in ARROWS {
                    assert_eq!(
                        hex_neighbor(&out, i, dir, Some(bad)),
                        hex_neighbor(&out, i, dir, None),
                        "i={i} {dir:?} {bad}"
                    );
                }
            }
        }
    }

    fn nav_one(f: &HexFieldArrangement, out: &[Slot], dir: Dir) -> Nav {
        f.neighbor(out, 0, dir, NavHint::default())
    }

    /// Орбита из сот ходит по кольцу, как `Orbit`.
    #[test]
    fn hexorbit_neighbor_is_ring_order() {
        let o = HexOrbitArrangement;
        let st = style(480.0);
        let p = params(&st, 480.0);
        let mut out = Vec::new();
        o.layout(12, &p, &mut out);
        for i in 0..12 {
            for dir in [
                Dir::Left,
                Dir::Right,
                Dir::Up,
                Dir::Down,
                Dir::Home,
                Dir::End,
            ] {
                let want = ring_neighbor(&out, i, dir).map_or(Nav::None, Nav::Slot);
                let hint = NavHint {
                    column_x: Some(300.0),
                    open: None,
                };
                assert_eq!(o.neighbor(&out, i, dir, hint), want, "i={i} {dir:?}");
            }
        }
    }
}
