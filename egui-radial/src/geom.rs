//! Чистая геометрия видов: полярные и осевые координаты, формы попадания,
//! кольца сот, прижим чипов, классы размера и страницы.
//!
//! Модуль не знает ни `Ui`, ни контекста egui: только числа. Соглашения:
//!
//! - Экранные координаты, ось `y` вниз.
//! - Угол в градусах задан как в математике на экране: `0` - вправо, `90` -
//!   вниз, `180` - влево, `270` - вверх (то есть по часовой стрелке на экране).
//!   «От верха» - это угол `-90`.
//! - Шестигранник - «острием вверх» (pointy-top), `s` - радиус описанной
//!   окружности; осевые координаты `(q, r)`: `x = s*sqrt(3)*(q + r/2)`,
//!   `y = 1.5*s*r`.

use std::ops::Range;

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use egui_mods_core::sanitize::{finite_or, non_negative_or, positive_or};

const SQRT_3: f32 = 1.732_050_8;

/// Диаметр, с которого начинается класс [`Class::Full`].
const FULL_MIN: f32 = 360.0;
/// Диаметр, с которого начинается класс [`Class::Compact`].
const COMPACT_MIN: f32 = 220.0;
/// Диаметр, с которого начинается класс [`Class::Tiny`].
const TINY_MIN: f32 = 160.0;
/// Гистерезис границ классов, pt.
const HYSTERESIS: f32 = 8.0;

/// Точка на окружности: центр `(cx, cy)`, радиус `r`, угол `deg` (см. начало модуля).
#[must_use]
pub(crate) fn polar(cx: f32, cy: f32, r: f32, deg: f32) -> Pos2 {
    let a = deg.to_radians();
    pos2(cx + r * a.cos(), cy + r * a.sin())
}

/// Осевые координаты клетки -> смещение её центра от центра `(0, 0)`.
#[must_use]
pub(crate) fn axial_to_px(q: i32, r: i32, s: f32) -> Vec2 {
    let (q, r) = (q as f32, r as f32);
    vec2(s * SQRT_3 * (q + r * 0.5), 1.5 * s * r)
}

/// Смещение от центра `(0, 0)` -> осевые координаты ближайшей клетки.
///
/// Нулевой или нефинитный `s` (и точка) дают `(0, 0)`.
#[must_use]
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "поиск клетки по точке — тесты сот; движок ищет по формам мест"
    )
)]
pub(crate) fn px_to_axial(p: Vec2, s: f32) -> (i32, i32) {
    let s = positive_or(s, f32::NAN);
    if s.is_nan() || !p.x.is_finite() || !p.y.is_finite() {
        return (0, 0);
    }
    let qf = (SQRT_3 / 3.0 * p.x - p.y / 3.0) / s;
    let rf = (2.0 / 3.0 * p.y) / s;
    // Округление в кубических координатах: пересчитываем ось с наибольшей ошибкой.
    let sf = -qf - rf;
    let (mut q, mut r, ss) = (qf.round(), rf.round(), sf.round());
    let (dq, dr, ds) = ((q - qf).abs(), (r - rf).abs(), (ss - sf).abs());
    if dq > dr && dq > ds {
        q = -r - ss;
    } else if dr > ds {
        r = -q - ss;
    }
    (q as i32, r as i32)
}

/// Кольцо сот радиуса `n` вокруг `(0, 0)`: `6n` клеток (для `n = 0` - одна).
///
/// Порядок - по часовой стрелке на экране. Старт - верхняя клетка кольца:
/// самая верхняя, а среди равных по высоте - первая по часовой от вертикали
/// (при чётном `n` она лежит ровно над центром, при нечётном - чуть правее).
#[must_use]
pub(crate) fn ring(n: u32) -> Vec<(i32, i32)> {
    if n == 0 {
        return vec![(0, 0)];
    }
    let n = n as i32;
    // Обход от левого верхнего угла кольца: E, SE, SW, W, NW, NE.
    let dirs = [(1, 0), (0, 1), (-1, 1), (-1, 0), (0, -1), (1, -1)];
    let mut cells = Vec::with_capacity(6 * n as usize);
    let (mut q, mut r) = (0, -n);
    for (dq, dr) in dirs {
        for _ in 0..n {
            cells.push((q, r));
            q += dq;
            r += dr;
        }
    }
    // Верхний ряд (r = -n): первая клетка с неотрицательным x, т. е. 2q + r >= 0.
    let start = (n + 1) / 2;
    let idx = cells
        .iter()
        .position(|&c| c == (start, -n))
        .unwrap_or_default();
    cells.rotate_left(idx);
    cells
}

/// Форма узла для попадания и ограничивающего прямоугольника.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Shape {
    /// Круг.
    Circle {
        /// Центр.
        c: Pos2,
        /// Радиус.
        r: f32,
    },
    /// Шестигранник «острием вверх»; `s` - радиус описанной окружности
    /// (плитка - вся клетка; рисуемый шестигранник меньше, это забота рисования).
    Hex {
        /// Центр.
        c: Pos2,
        /// Радиус описанной окружности.
        s: f32,
    },
    /// Выпуклый многоугольник до `POLY_MAX` вершин (ячейка и хаб веера,
    /// сектор колеса, карточка; R-C1): попадание полуплоскостями.
    Poly(Poly),
    /// Скруглённый прямоугольник (чип); радиус зажимается половиной меньшей стороны.
    Pill {
        /// Прямоугольник.
        rect: Rect,
        /// Радиус скругления.
        r: f32,
    },
    /// Скошенная пилюля (чип сот, волна 5): прямоугольник `rect`, у которого
    /// четыре угла срезаны прямыми — катет `cut.x` по горизонтали и `cut.y`
    /// по вертикали (зажимаются половинами сторон, мусор → 0). Выпуклый
    /// восьмиугольник `chamfer_pts`; стороны слева и справа — вертикальные.
    Chamfer {
        /// Прямоугольник.
        rect: Rect,
        /// Катеты среза по горизонтали и вертикали.
        cut: Vec2,
    },
}

impl Shape {
    /// Точка внутри формы (граница включена).
    #[must_use]
    pub fn contains(&self, p: Pos2) -> bool {
        if !p.x.is_finite() || !p.y.is_finite() {
            return false;
        }
        match *self {
            Self::Circle { c, r } => (p - c).length_sq() <= r * r,
            Self::Hex { c, s } => {
                let d = p - c;
                let (dx, dy) = (d.x.abs(), d.y.abs());
                dx <= SQRT_3 * 0.5 * s && dy <= s - dx / SQRT_3
            }
            Self::Poly(ref poly) => poly.contains(p),
            Self::Pill { rect, r } => {
                if !rect.contains(p) {
                    return false;
                }
                let r = r.clamp(0.0, rect.width().min(rect.height()) * 0.5);
                // Расстояние до внутреннего прямоугольника (центры скруглений).
                let inner = rect.shrink(r);
                let dx = (inner.min.x - p.x).max(p.x - inner.max.x).max(0.0);
                let dy = (inner.min.y - p.y).max(p.y - inner.max.y).max(0.0);
                dx * dx + dy * dy <= r * r
            }
            Self::Chamfer { rect, cut } => chamfer_contains(rect, cut, p),
        }
    }

    /// Ограничивающий прямоугольник формы.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        match *self {
            Self::Circle { c, r } => Rect::from_center_size(c, Vec2::splat(2.0 * r)),
            Self::Hex { c, s } => Rect::from_center_size(c, vec2(SQRT_3 * s, 2.0 * s)),
            Self::Poly(ref poly) => poly.bounds(),
            Self::Pill { rect, .. } | Self::Chamfer { rect, .. } => rect,
        }
    }
}

// ---------------------------------------------------------------------------
// Скошенная пилюля (волна 5)
// ---------------------------------------------------------------------------

/// Вертикальный катет среза чипа сот — доля высоты чипа (постоянный при
/// любой ширине: срез не растёт с подписью).
const CHAMFER_DY_K: f32 = 0.3;
/// Горизонтальный катет среза на единицу вертикального: срез 45°. Ruling
/// волны 5: сравнивался и наклон грани соты (`√3`, 30° к горизонтали) —
/// у чипа высотой 26 pt его вертикальная сторона всего 10 pt (концы почти
/// острые), срезы съедают 27 pt ширины против 16 и при 100 % рисуются
/// лесенкой 2 : 1; 45° — ровная диагональ пикселей и «кнопка» наброска.
const CHAMFER_SLOPE: f32 = 1.0;

/// Катеты среза чипа сот высоты `h`: `(CHAMFER_SLOPE·dy, dy)`, `dy =
/// 0,3·h`. Мусор → нулевой срез.
#[must_use]
pub(crate) fn chamfer_cut(h: f32) -> Vec2 {
    let dy = non_negative_or(h, 0.0) * CHAMFER_DY_K;
    vec2(dy * CHAMFER_SLOPE, dy)
}

/// Срез, приведённый к прямоугольнику `rect`: не конечный или
/// отрицательный катет → 0, катеты не больше половин сторон. Отношение
/// катетов (угол среза) при зажиме сохраняется: зажимается общий множитель.
#[must_use]
pub(crate) fn chamfer_fit(rect: Rect, cut: Vec2) -> Vec2 {
    let (cx, cy) = (non_negative_or(cut.x, 0.0), non_negative_or(cut.y, 0.0));
    let (hw, hh) = (
        non_negative_or(rect.width(), 0.0) * 0.5,
        non_negative_or(rect.height(), 0.0) * 0.5,
    );
    if cx <= 0.0 || cy <= 0.0 {
        return Vec2::ZERO;
    }
    let f = (hw / cx).min(hh / cy).min(1.0);
    vec2(cx * f, cy * f)
}

/// Вершины скошенной пилюли по часовой стрелке на экране, от левого конца
/// верхней стороны: верх (2), правый срез, правая сторона (2), низ (2),
/// левая сторона (2). Срез зажат ([`chamfer_fit`]); при нулевом срезе
/// соседние вершины совпадают (вырожденные рёбра нулевой длины допустимы).
#[must_use]
pub(crate) fn chamfer_pts(rect: Rect, cut: Vec2) -> [Pos2; 8] {
    let c = chamfer_fit(rect, cut);
    let (l, t, r, b) = (rect.min.x, rect.min.y, rect.max.x, rect.max.y);
    [
        pos2(l + c.x, t),
        pos2(r - c.x, t),
        pos2(r, t + c.y),
        pos2(r, b - c.y),
        pos2(r - c.x, b),
        pos2(l + c.x, b),
        pos2(l, b - c.y),
        pos2(l, t + c.y),
    ]
}

/// Точка внутри скошенной пилюли (граница включена): полуплоскости —
/// вертикальная и горизонтальная полосы и срезанный угол
/// `cy·(|dx| − (hw − cx)) + cx·(|dy| − (hh − cy)) ≤ cx·cy` (симметрия по
/// осям). Не конечные координаты — мимо.
#[must_use]
fn chamfer_contains(rect: Rect, cut: Vec2, p: Pos2) -> bool {
    if !(rect.is_finite() && rect.width() >= 0.0 && rect.height() >= 0.0) {
        return false;
    }
    let c = chamfer_fit(rect, cut);
    let d = p - rect.center();
    let (ax, ay) = (d.x.abs(), d.y.abs());
    let (hw, hh) = (rect.width() * 0.5, rect.height() * 0.5);
    if ax > hw || ay > hh {
        return false;
    }
    c.y * (ax - (hw - c.x)) + c.x * (ay - (hh - c.y)) <= c.x * c.y
}

/// Скошенная пилюля, сдвинутая внутрь на `d` по нормали каждой стороны (тот
/// же угол среза): прямоугольник `shrink(d)`, катеты — с множителем
/// `1 + d·(|n| − 1/cx − 1/cy)`, `|n| = √(1/cx² + 1/cy²)` (смещённая
/// прямая среза в новых координатах угла). Контур фокуса, полоса прогресса
/// и растушёвка ложатся внутрь формы. Слишком большое `d` — пустой
/// прямоугольник в центре.
#[must_use]
pub(crate) fn chamfer_inset(rect: Rect, cut: Vec2, d: f32) -> (Rect, Vec2) {
    let d = finite_or(d, 0.0);
    let c = chamfer_fit(rect, cut);
    let half = vec2(rect.width(), rect.height()) * 0.5 - Vec2::splat(d);
    let inner = Rect::from_center_size(rect.center(), (half * 2.0).max(Vec2::ZERO));
    if c.x <= 0.0 || c.y <= 0.0 {
        return (inner, Vec2::ZERO);
    }
    let n = (1.0 / (c.x * c.x) + 1.0 / (c.y * c.y)).sqrt();
    let f = (1.0 + d * (n - 1.0 / c.x - 1.0 / c.y)).max(0.0);
    (inner, c * f)
}

// ---------------------------------------------------------------------------
// Контур выпуклого многоугольника (прогресс по периметру)
// ---------------------------------------------------------------------------

/// Длина замкнутого контура `pts` (рёбра `pts[i] → pts[i+1]` и последнее —
/// к первой). Пустой — 0.
#[must_use]
pub(crate) fn perimeter(pts: &[Pos2]) -> f32 {
    let n = pts.len();
    (0..n).map(|i| (pts[(i + 1) % n] - pts[i]).length()).sum()
}

/// Точка контура `pts` на длине `s` от `pts[0]` по обходу (по модулю
/// периметра; `s < 0` — назад). Нулевой периметр или NaN — `pts[0]`;
/// пустой — начало координат.
#[must_use]
pub(crate) fn point_at(pts: &[Pos2], s: f32) -> Pos2 {
    let Some(&first) = pts.first() else {
        return Pos2::ZERO;
    };
    let total = perimeter(pts);
    if !(total > 0.0 && total.is_finite() && s.is_finite()) {
        return first;
    }
    let mut s = s.rem_euclid(total);
    let n = pts.len();
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let len = (b - a).length();
        if s <= len {
            return if len > 0.0 {
                a + (b - a) * (s / len)
            } else {
                a
            };
        }
        s -= len;
    }
    first
}

/// Ломаная контура `pts` от длины `s0` (от `pts[0]` по обходу) на длину
/// `len` (зажимается в `0..=периметр`) в `out`: начальная точка, пройденные
/// вершины, конечная. Возвращает число точек (не больше `out.len()`; при
/// `len = 0` — 1). Без выделений.
pub(crate) fn arc_points(pts: &[Pos2], s0: f32, len: f32, out: &mut [Pos2]) -> usize {
    let n = pts.len();
    let total = perimeter(pts);
    if n == 0 || out.is_empty() || !(total > 0.0 && total.is_finite()) {
        if let (Some(o), Some(&p)) = (out.first_mut(), pts.first()) {
            *o = p;
            return 1;
        }
        return 0;
    }
    let s0 = finite_or(s0, 0.0).rem_euclid(total);
    let len = if len.is_nan() {
        0.0
    } else {
        len.clamp(0.0, total)
    };
    let mut k = 0;
    out[k] = point_at(pts, s0);
    k += 1;
    // Ребро, на котором лежит начало, и остаток пути по нему.
    let mut i = 0;
    let mut acc = 0.0;
    while i < n {
        let e = (pts[(i + 1) % n] - pts[i]).length();
        if s0 < acc + e || i == n - 1 {
            break;
        }
        acc += e;
        i += 1;
    }
    let mut left = len;
    let mut to_vertex = acc + (pts[(i + 1) % n] - pts[i]).length() - s0;
    for _ in 0..=n {
        if left <= to_vertex || k >= out.len() {
            break;
        }
        left -= to_vertex;
        i = (i + 1) % n;
        // Совпавшие вершины (вырожденное ребро) — одной точкой: у ломаной
        // тесселятора нулевых отрезков нет.
        if (pts[i] - out[k - 1]).length_sq() > 1e-8 {
            out[k] = pts[i];
            k += 1;
        }
        to_vertex = (pts[(i + 1) % n] - pts[i]).length();
    }
    if left > 1e-4 && k < out.len() {
        out[k] = point_at(pts, s0 + len);
        k += 1;
    }
    k
}

// ---------------------------------------------------------------------------
// Огранённые формы (этап 3): многоугольники полярной сетки
// ---------------------------------------------------------------------------

/// Наибольшее число вершин [`Poly`]: ячейка — 4, хаб-восьмиугольник и
/// прямоугольник со срезом — 8 (R-C1).
pub(crate) const POLY_MAX: usize = 8;
/// Наибольшее число вершин контура [`Plate`] (подложка веера — 11–16,
/// R-C2; колеса со ступенью под плитками — до 24; с запасом). Не больше
/// буфера тесселятора `paint::poly` (32): контур рисуется целиком.
pub(crate) const PLATE_MAX: usize = 32;
/// Соседние вершины ближе этого — одна вершина, pt.
const MERGE_EPS: f32 = 1e-4;
/// Допуск выпуклости: синус поворота «не в ту сторону».
const CONVEX_EPS: f32 = 1e-4;
/// Наименьшая удвоенная площадь невырожденной формы, pt².
const AREA_EPS: f32 = 1e-6;
/// Катет среза [`chamfer_corners`] — не больше этой доли ребра.
const CHAMFER_LEG_K: f32 = 0.4;

fn cross(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

fn finite_pos(p: Pos2) -> bool {
    p.x.is_finite() && p.y.is_finite()
}

/// Удвоенная ориентированная площадь (`> 0` — обход по часовой на экране),
/// веером от первой вершины: меньше потерь точности вдали от начала
/// координат.
fn area2(pts: &[Pos2]) -> f32 {
    let Some(&o) = pts.first() else {
        return 0.0;
    };
    (1..pts.len().saturating_sub(1))
        .map(|i| cross(pts[i] - o, pts[i + 1] - o))
        .sum()
}

/// Скопировать `pts` в `out`, сливая совпадающие (ближе [`MERGE_EPS`])
/// соседние вершины, в том числе конец с началом. Число вершин; `None` —
/// не конечная вершина или не помещается в `out`.
fn merge_ring(pts: &[Pos2], out: &mut [Pos2]) -> Option<usize> {
    let close = |a: Pos2, b: Pos2| (a - b).length_sq() <= MERGE_EPS * MERGE_EPS;
    let mut n = 0;
    for &p in pts {
        if !finite_pos(p) {
            return None;
        }
        if n > 0 && close(p, out[n - 1]) {
            continue;
        }
        *out.get_mut(n)? = p;
        n += 1;
    }
    while n > 1 && close(out[n - 1], out[0]) {
        n -= 1;
    }
    Some(n)
}

/// Обход по часовой выпуклый: каждый поворот — вправо (с допуском
/// [`CONVEX_EPS`]), разворотов назад нет, и полный оборот ровно один
/// (звезда с поворотами в одну сторону обходит дважды).
fn convex_cw(pts: &[Pos2]) -> bool {
    let n = pts.len();
    let unit = |e: Vec2| {
        let l = e.length();
        (l > 0.0 && l.is_finite()).then(|| e / l)
    };
    let mut turn = 0.0;
    for i in 0..n {
        let (Some(u0), Some(u1)) = (
            unit(pts[i] - pts[(i + n - 1) % n]),
            unit(pts[(i + 1) % n] - pts[i]),
        ) else {
            return false;
        };
        let (s, c) = (cross(u0, u1), u0.dot(u1));
        if s < -CONVEX_EPS || (c < 0.0 && s.abs() <= CONVEX_EPS) {
            return false;
        }
        turn += s.atan2(c);
    }
    (turn - std::f32::consts::TAU).abs() < 1e-2
}

/// Выпуклый многоугольник до `POLY_MAX` вершин, обход по часовой на
/// экране (`Shape::Poly`, R-C1). Создаётся только проверенным
/// ([`Poly::new`]); хвост массива за `n` — нули.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Poly {
    pts: [Pos2; POLY_MAX],
    n: u8,
}

impl Poly {
    /// Проверенный многоугольник: все вершины конечны, совпадающие соседние
    /// слиты, вершин `3..=POLY_MAX`, площадь не нулевая, выпуклый (допуск
    /// `1e-4` синуса поворота); обход против часовой разворачивается.
    #[must_use]
    pub fn new(pts: &[Pos2]) -> Option<Self> {
        let mut buf = [Pos2::ZERO; POLY_MAX];
        let n = merge_ring(pts, &mut buf)?;
        if n < 3 {
            return None;
        }
        let ring = &mut buf[..n];
        let a = area2(ring);
        if !(a.abs() > AREA_EPS && a.is_finite()) {
            return None;
        }
        if a < 0.0 {
            ring.reverse();
        }
        convex_cw(ring).then_some(Self {
            pts: buf,
            n: n as u8,
        })
    }

    /// Вершины (по часовой на экране).
    #[must_use]
    pub fn points(&self) -> &[Pos2] {
        &self.pts[..usize::from(self.n)]
    }

    /// Точка внутри (граница включена): по правую сторону от каждого ребра.
    /// Не конечная точка — мимо.
    #[must_use]
    pub fn contains(&self, p: Pos2) -> bool {
        // Прямоугольник — дешёвый отсев и страховка вырожденного
        // восьмиугольника (`octagon` с нулевой апофемой — точка).
        if !finite_pos(p) || !self.bounds().contains(p) {
            return false;
        }
        let pts = self.points();
        let n = pts.len();
        (0..n).all(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            cross(b - a, p - a) >= 0.0
        })
    }

    /// Ограничивающий прямоугольник.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        Rect::from_points(self.points())
    }

    /// Центроид площади (вырожденный — среднее вершин).
    #[must_use]
    pub(crate) fn centroid(&self) -> Pos2 {
        let pts = self.points();
        let o = pts[0];
        let (mut a, mut c) = (0.0, Vec2::ZERO);
        for i in 1..pts.len() - 1 {
            let (p, q) = (pts[i] - o, pts[i + 1] - o);
            let w = cross(p, q);
            a += w;
            c += (p + q) * w;
        }
        let g = c / (3.0 * a);
        if a.abs() > AREA_EPS && g.x.is_finite() && g.y.is_finite() {
            return o + g;
        }
        let sum = pts.iter().fold(Vec2::ZERO, |s, &p| s + (p - o));
        o + sum / pts.len() as f32
    }

    /// Образ вершин под `f` — снова проверенный (`None`, если образ не
    /// выпуклый или вырожден; отражение меняет обход — он выравнивается).
    #[must_use]
    pub(crate) fn map(&self, f: impl Fn(Pos2) -> Pos2) -> Option<Self> {
        let mut buf = [Pos2::ZERO; POLY_MAX];
        for (o, &p) in buf.iter_mut().zip(self.points()) {
            *o = f(p);
        }
        Self::new(&buf[..usize::from(self.n)])
    }

    /// Сдвиг на `v` без повторной проверки (сдвиг сохраняет выпуклость и
    /// обход; запомненная подложка колеса).
    #[must_use]
    pub(crate) fn translated(&self, v: Vec2) -> Self {
        let mut s = *self;
        s.pts[..usize::from(self.n)]
            .iter_mut()
            .for_each(|p| *p += v);
        s
    }

    /// Повершинная смесь `self → b` при доле `t`: только при равном числе
    /// вершин и выпуклом итоге с тем же обходом (вывернутая середина —
    /// `None`).
    #[must_use]
    pub(crate) fn lerp(&self, b: &Self, t: f32) -> Option<Self> {
        if self.n != b.n || !t.is_finite() {
            return None;
        }
        let n = usize::from(self.n);
        let mut buf = [Pos2::ZERO; POLY_MAX];
        for (i, o) in buf.iter_mut().enumerate().take(n) {
            *o = self.pts[i].lerp(b.pts[i], t);
        }
        let a = area2(&buf[..n]);
        if a.is_nan() || a <= AREA_EPS {
            return None;
        }
        Self::new(&buf[..n])
    }
}

/// Отрезки `ab` и `cd` пересекаются или касаются (точно, без допуска).
fn segments_touch(a: Pos2, b: Pos2, c: Pos2, d: Pos2) -> bool {
    let o = |p: Pos2, q: Pos2, r: Pos2| cross(q - p, r - p);
    let (d1, d2, d3, d4) = (o(c, d, a), o(c, d, b), o(a, b, c), o(a, b, d));
    let apart = |x: f32, y: f32| (x > 0.0 && y < 0.0) || (x < 0.0 && y > 0.0);
    if apart(d1, d2) && apart(d3, d4) {
        return true;
    }
    let on = |p: Pos2, q: Pos2, r: Pos2, v: f32| {
        v == 0.0
            && r.x >= p.x.min(q.x)
            && r.x <= p.x.max(q.x)
            && r.y >= p.y.min(q.y)
            && r.y <= p.y.max(q.y)
    };
    on(c, d, a, d1) || on(c, d, b, d2) || on(a, b, c, d3) || on(a, b, d, d4)
}

/// Простой контур: несмежные рёбра не пересекаются и не касаются (перебор
/// пар), смежные не разворачиваются назад.
fn plate_simple(pts: &[Pos2]) -> bool {
    let n = pts.len();
    for i in 0..n {
        let (a, b, c) = (pts[i], pts[(i + 1) % n], pts[(i + 2) % n]);
        let (e0, e1) = (b - a, c - b);
        if cross(e0, e1).abs() <= CONVEX_EPS * e0.length() * e1.length() && e0.dot(e1) < 0.0 {
            return false;
        }
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            if segments_touch(a, b, pts[j], pts[(j + 1) % n]) {
                return false;
            }
        }
    }
    true
}

/// Подложка веера: простой (возможно, невыпуклый) многоугольник до
/// `PLATE_MAX` вершин, обход по часовой на экране (R-C2). Рисуется и
/// регистрируется выпуклыми частями; сам контур — для попадания и оракулов.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plate {
    pts: [Pos2; PLATE_MAX],
    n: u8,
}

impl Plate {
    /// Проверенный контур: конечный, совпадающие соседние слиты, вершин
    /// `3..=PLATE_MAX`, площадь не нулевая, без самопересечений и касаний;
    /// обход против часовой разворачивается.
    #[must_use]
    pub fn new(pts: &[Pos2]) -> Option<Self> {
        let mut buf = [Pos2::ZERO; PLATE_MAX];
        let n = merge_ring(pts, &mut buf)?;
        if n < 3 {
            return None;
        }
        let ring = &mut buf[..n];
        let a = area2(ring);
        if !(a.abs() > AREA_EPS && a.is_finite()) {
            return None;
        }
        if a < 0.0 {
            ring.reverse();
        }
        plate_simple(ring).then_some(Self {
            pts: buf,
            n: n as u8,
        })
    }

    /// Вершины контура (по часовой на экране).
    #[must_use]
    pub fn points(&self) -> &[Pos2] {
        &self.pts[..usize::from(self.n)]
    }

    /// Сдвиг на `v` без повторной проверки (сдвиг сохраняет простоту и
    /// обход; запомненная подложка колеса).
    #[must_use]
    pub(crate) fn translated(&self, v: Vec2) -> Self {
        let mut s = *self;
        s.pts[..usize::from(self.n)]
            .iter_mut()
            .for_each(|p| *p += v);
        s
    }

    /// Точка внутри по чётности пересечений луча вправо. Не конечная — мимо.
    #[must_use]
    pub fn contains(&self, p: Pos2) -> bool {
        if !finite_pos(p) || !self.bounds().contains(p) {
            return false;
        }
        let pts = self.points();
        let mut inside = false;
        let mut j = pts.len() - 1;
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[j]);
            if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                inside = !inside;
            }
            j = i;
        }
        inside
    }

    /// Ограничивающий прямоугольник.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        Rect::from_points(self.points())
    }
}

/// Ориентация четверти веера (R-F1): локальные координаты `v` (четверть
/// `x, y ≥ 0` от вершины `origin`) отражаются знаками `sx`, `sy` на экран.
/// Берётся только знак (`< 0` — отражение, остальное, включая NaN, — `+1`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Facing {
    pub(crate) origin: Pos2,
    pub(crate) sx: f32,
    pub(crate) sy: f32,
}

#[cfg_attr(not(test), expect(dead_code, reason = "веер — Task 4–5"))]
impl Facing {
    fn signs(self) -> Vec2 {
        let s = |x: f32| if x < 0.0 { -1.0 } else { 1.0 };
        vec2(s(self.sx), s(self.sy))
    }

    fn origin(self) -> Pos2 {
        pos2(finite_or(self.origin.x, 0.0), finite_or(self.origin.y, 0.0))
    }

    /// Локальная точка → экран. Не конечная координата — `0`.
    #[must_use]
    pub(crate) fn to_screen(self, v: Vec2) -> Pos2 {
        let s = self.signs();
        self.origin() + vec2(s.x * finite_or(v.x, 0.0), s.y * finite_or(v.y, 0.0))
    }

    /// Экран → локальная точка (обратное к [`Self::to_screen`]).
    #[must_use]
    pub(crate) fn to_local(self, p: Pos2) -> Vec2 {
        let (s, o) = (self.signs(), self.origin());
        vec2(
            s.x * (finite_or(p.x, o.x) - o.x),
            s.y * (finite_or(p.y, o.y) - o.y),
        )
    }
}

/// Точка прямой, параллельной лучу `deg` из начала координат и сдвинутой
/// на `offset` по нормали в сторону роста угла, на расстоянии `r` от
/// начала (`lineAt` макета); при `r < |offset|` — проекция начала на
/// прямую. Мусор: не конечные `deg`, `offset` → `0`, `r` → `0`.
#[cfg_attr(not(test), expect(dead_code, reason = "веер — Task 4–5"))]
#[must_use]
pub(crate) fn ray_point(deg: f32, offset: f32, r: f32) -> Vec2 {
    let a = finite_or(deg, 0.0).rem_euclid(360.0).to_radians();
    let (o, r) = (finite_or(offset, 0.0), non_negative_or(r, 0.0));
    let (u, n) = (vec2(a.cos(), a.sin()), vec2(-a.sin(), a.cos()));
    // `√(r² − o²)` без переполнения квадратов.
    let t = if r > o.abs() {
        let q = o / r;
        r * ((1.0 - q) * (1.0 + q)).sqrt()
    } else {
        0.0
    };
    u * t + n * o
}

/// Трапеция клина `a0..a1` (градусы) полярной сетки: боковые стороны — на
/// прямых `ray_point(a0, +half_gap)` и `ray_point(a1, −half_gap)` (зазор
/// `2·half_gap` с соседом), хорды — на расстояниях `r0` и `r1` от вершины.
/// Порядок: внутренняя и внешняя у `a0`, внешняя и внутренняя у `a1` (при
/// `a0 < a1` — по часовой на экране).
#[cfg_attr(not(test), expect(dead_code, reason = "веер — Task 4–5"))]
#[must_use]
pub(crate) fn band_cell(a0: f32, a1: f32, r0: f32, r1: f32, half_gap: f32) -> [Vec2; 4] {
    let g = finite_or(half_gap, 0.0);
    [
        ray_point(a0, g, r0),
        ray_point(a0, g, r1),
        ray_point(a1, -g, r1),
        ray_point(a1, -g, r0),
    ]
}

/// Срез каждого угла выпуклого многоугольника `pts` (до `POLY_MAX / 2`
/// вершин) прямой с равными катетами `min(c, 0,4·ребро)` по обоим рёбрам
/// угла: 4 вершины → 8; у вершины `i` — точки `2i` (к предыдущей) и `2i + 1`
/// (к следующей). Нулевой срез — исходный многоугольник; мусорный `c` → `0`;
/// невыпуклый итог, вырожденное ребро, больше 4 вершин — `None`.
#[must_use]
pub(crate) fn chamfer_corners(pts: &[Pos2], c: f32) -> Option<Poly> {
    let n = pts.len();
    if !(3..=POLY_MAX / 2).contains(&n) {
        return None;
    }
    let c = non_negative_or(c, 0.0);
    let mut out = [Pos2::ZERO; POLY_MAX];
    for (i, &v) in pts.iter().enumerate() {
        let (a, b) = (pts[(i + n - 1) % n], pts[(i + 1) % n]);
        let (la, lb) = ((a - v).length(), (b - v).length());
        if !(la > 0.0 && lb > 0.0 && la.is_finite() && lb.is_finite()) {
            return None;
        }
        let leg = c.min(CHAMFER_LEG_K * la).min(CHAMFER_LEG_K * lb);
        out[2 * i] = v + (a - v) * (leg / la);
        out[2 * i + 1] = v + (b - v) * (leg / lb);
    }
    Poly::new(&out[..2 * n])
}

/// Внутренняя нормаль ребра `a → b` при обходе по часовой на экране.
fn inward(a: Pos2, b: Pos2) -> Vec2 {
    let e = b - a;
    vec2(-e.y, e.x) / e.length()
}

/// Многоугольник `p`, стороны которого сдвинуты внутрь на `d` (вершина —
/// пересечение соседних сдвинутых прямых): контур фокуса и дорожка
/// прогресса внутри формы. Вершин столько же; ребро, схлопнувшееся или
/// развернувшееся (слишком большое `d`), и не конечное `d` — `None`.
#[must_use]
pub(crate) fn poly_inset(p: &Poly, d: f32) -> Option<Poly> {
    if !d.is_finite() {
        return None;
    }
    let pts = p.points();
    let n = pts.len();
    let mut out = [Pos2::ZERO; POLY_MAX];
    for i in 0..n {
        let (a, v, b) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        let (n0, n1) = (inward(a, v), inward(v, b));
        // `q·n0 = v·n0 + d` и `q·n1 = v·n1 + d`: `q = v + d·(n0 + n1)/(1 + n0·n1)`.
        let k = 1.0 + n0.dot(n1);
        if k.is_nan() || k <= 1e-6 {
            return None;
        }
        out[i] = v + (n0 + n1) * (d / k);
    }
    for i in 0..n {
        let e = pts[(i + 1) % n] - pts[i];
        let f = out[(i + 1) % n] - out[i];
        let along = e.dot(f);
        if along.is_nan() || along <= MERGE_EPS * e.length() {
            return None;
        }
    }
    Poly::new(&out[..n])
}

/// Правильный восьмиугольник с центром `c` и апофемой `apothem`; вершины —
/// на углах `rot_deg + 45°·i` (по часовой на экране). При `rot_deg = 22,5`
/// стороны смотрят на оси и диагонали (мера [`oct_r`]). Мусор: центр → `0`,
/// угол → `0`, апофема → `0` (вырожденный — попадание только в `c`).
#[must_use]
pub(crate) fn octagon(c: Pos2, apothem: f32, rot_deg: f32) -> Poly {
    let c = pos2(finite_or(c.x, 0.0), finite_or(c.y, 0.0));
    let r = non_negative_or(apothem, 0.0) / 22.5_f32.to_radians().cos();
    let rot = finite_or(rot_deg, 0.0).rem_euclid(360.0);
    Poly {
        pts: std::array::from_fn(|i| polar(c.x, c.y, r, rot + 45.0 * i as f32)),
        n: POLY_MAX as u8,
    }
}

/// Апофемная мера (R-W2): `oct_r(v) ≤ a` ⇔ `v` в
/// `octagon(0, a, 22,5)` — наибольшая проекция на оси и диагонали. Не
/// конечный `v` — `f32::MAX` («дальше всего»).
#[must_use]
pub(crate) fn oct_r(v: Vec2) -> f32 {
    if !(v.x.is_finite() && v.y.is_finite()) {
        return f32::MAX;
    }
    let k = std::f32::consts::FRAC_1_SQRT_2;
    v.x.abs()
        .max(v.y.abs())
        .max((v.x + v.y).abs() * k)
        .max((v.x - v.y).abs() * k)
}

/// Прижать чип размера `size` с центром `center` к `bounds`, оставив `margin`
/// от краёв. Если места не хватает по оси, чип центруется по этой оси.
///
/// Мусор не паникует: не конечные координаты `bounds` → `0`, перевёрнутые
/// границы упорядочиваются (`Rect::NOTHING` → точка в начале координат), не
/// конечный или отрицательный `size` → `0`, не конечный `center` → центр
/// очищенных `bounds`.
#[must_use]
pub(crate) fn clamp_chip(center: Pos2, size: Vec2, bounds: Rect, margin: f32) -> Pos2 {
    let margin = non_negative_or(margin, 0.0);
    let axis = |v: f32, lo: f32, hi: f32, size: f32| {
        let (lo, hi) = (finite_or(lo, 0.0), finite_or(hi, 0.0));
        let (lo, hi) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        let half = non_negative_or(size, 0.0) * 0.5;
        let (lo, hi) = (lo + margin + half, hi - margin - half);
        if lo > hi {
            (lo + hi) * 0.5
        } else {
            finite_or(v, (lo + hi) * 0.5).clamp(lo, hi)
        }
    };
    pos2(
        axis(center.x, bounds.min.x, bounds.max.x, size.x),
        axis(center.y, bounds.min.y, bounds.max.y, size.y),
    )
}

/// Класс размера панели (деградация, спека §4.3): что рисуется при данном
/// диаметре. Сообщается в [`crate::RadialOutput::class`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Class {
    /// От 360 pt: всё как в макете.
    Full,
    /// 220..360 pt.
    Compact,
    /// 160..220 pt.
    Tiny,
    /// Меньше 160 pt: рисуется только хаб.
    Hub,
}

impl Class {
    /// Полуоткрытый диапазон диаметров класса.
    fn range(self) -> (f32, f32) {
        match self {
            Self::Full => (FULL_MIN, f32::INFINITY),
            Self::Compact => (COMPACT_MIN, FULL_MIN),
            Self::Tiny => (TINY_MIN, COMPACT_MIN),
            Self::Hub => (f32::NEG_INFINITY, TINY_MIN),
        }
    }

    fn plain(d: f32) -> Self {
        if d >= FULL_MIN {
            Self::Full
        } else if d >= COMPACT_MIN {
            Self::Compact
        } else if d >= TINY_MIN {
            Self::Tiny
        } else {
            Self::Hub
        }
    }
}

/// Класс по диаметру. С `prev` граница сдвигается на +-8 pt в пользу прежнего
/// класса, чтобы дрожание размера на границе не мигало видом.
#[must_use]
pub(crate) fn class(diameter: f32, prev: Option<Class>) -> Class {
    let d = finite_or(diameter, 0.0);
    if let Some(p) = prev {
        let (lo, hi) = p.range();
        if d >= lo - HYSTERESIS && d < hi + HYSTERESIS {
            return p;
        }
    }
    Class::plain(d)
}

/// Класс с нижней границей полноценного вида `min` (`Size::Fit { min }`,
/// спека §4.1): меньше `min` — [`Class::Hub`], иначе [`class`], причём его
/// `Hub` при диаметре не меньше `min` становится `Tiny`. Гистерезис ±8 pt
/// действует и на границе `min`. `Size::Fixed` передаёт `min = 160`, и
/// результат совпадает с [`class`].
#[must_use]
pub(crate) fn class_with_min(diameter: f32, min: f32, prev: Option<Class>) -> Class {
    let d = finite_or(diameter, 0.0);
    let min = non_negative_or(min, TINY_MIN);
    let hub = match prev {
        Some(Class::Hub) => d < min + HYSTERESIS,
        Some(_) => d < min - HYSTERESIS,
        None => d < min,
    };
    if hub {
        return Class::Hub;
    }
    match class(d, prev.filter(|&p| p != Class::Hub)) {
        Class::Hub => Class::Tiny,
        c => c,
    }
}

/// Нижняя граница полноценного вида по умолчанию (`Size::Fit { min }`).
pub(crate) const FIT_MIN_DEFAULT: f32 = TINY_MIN;

/// Верхняя граница `Size::Fit { max }` по умолчанию (спека §4.1). Общая для
/// [`fit`] и умолчания `Size`.
pub(crate) const FIT_MAX_DEFAULT: f32 = 640.0;

/// Диаметр квадрата `Size::Fit { min, max }` для доступной области `avail`.
///
/// Зажим только сверху (`<= max`). Меньше `min` возвращается сам доступный
/// размер (класс `Hub` определяет [`class`]), поэтому `min` здесь не нужен.
/// Не конечная сторона `avail` (высота внутри вертикального `ScrollArea` —
/// `∞`, мусор — NaN) не учитывается: берётся меньшая **конечная** сторона,
/// зажатая в `0..=max`; `max` — только если конечных сторон нет.
#[must_use]
pub(crate) fn fit(avail: Vec2, _min: f32, max: f32) -> f32 {
    let max = positive_or(max, FIT_MAX_DEFAULT);
    let side = match (avail.x.is_finite(), avail.y.is_finite()) {
        (true, true) => avail.x.min(avail.y),
        (true, false) => avail.x,
        (false, true) => avail.y,
        (false, false) => return max,
    };
    side.clamp(0.0, max)
}

/// Разбиение `n` узлов на страницы.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Pages {
    n: usize,
    /// Узлов на странице (без циклического).
    size: usize,
    /// Число страниц (не меньше 1).
    count: usize,
}

/// Страницы для `n` узлов при вместимости кольца `capacity` (меньше 2 -> 2).
///
/// Если `n <= capacity`, страница одна и без навигационного узла. Иначе на
/// странице `capacity - 1` узел плюс один циклический («Ещё» / «К началу»).
#[must_use]
pub(crate) fn paginate(n: usize, capacity: usize) -> Pages {
    let capacity = capacity.max(2);
    if n <= capacity {
        Pages {
            n,
            size: capacity,
            count: 1,
        }
    } else {
        let size = capacity - 1;
        Pages {
            n,
            size,
            count: n.div_ceil(size),
        }
    }
}

impl Pages {
    /// Число страниц (не меньше 1).
    #[must_use]
    pub(crate) fn count(&self) -> usize {
        self.count
    }

    /// Есть ли циклический навигационный узел.
    #[must_use]
    pub(crate) fn has_nav(&self) -> bool {
        self.count > 1
    }

    /// Индексы узлов страницы `page` (за пределами - пустой диапазон).
    #[must_use]
    pub(crate) fn range(&self, page: usize) -> Range<usize> {
        if page >= self.count {
            return 0..0;
        }
        let lo = page * self.size;
        lo..(lo + self.size).min(self.n)
    }

    /// Страница, на которой лежит узел `index` (для автоперехода фильтра).
    #[must_use]
    pub(crate) fn page_of(&self, index: usize) -> usize {
        (index / self.size).min(self.count - 1)
    }

    /// Следующая страница по циклу (с последней - на первую).
    #[must_use]
    pub(crate) fn next(&self, page: usize) -> usize {
        (page + 1) % self.count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Допуск оракула на граничных пикселях, pt.
    const EPS: f32 = 0.5;
    /// Шаг плотной сетки оракула, pt.
    const STEP: f32 = 0.25;

    /// Перебор плотной сетки вокруг формы: `contains` обязан совпасть со знаком
    /// независимого оракула `signed` (внутри > 0) везде, кроме полосы +-`EPS`.
    /// Возвращает число точек внутри.
    fn scan(shape: Shape, signed: &dyn Fn(Pos2) -> f32) -> usize {
        let b = shape.bounds().expand(3.0);
        let (nx, ny) = ((b.width() / STEP) as i32, (b.height() / STEP) as i32);
        let loose = shape.bounds().expand(1e-3);
        let mut inside = 0;
        for iy in 0..=ny {
            for ix in 0..=nx {
                let p = pos2(b.min.x + ix as f32 * STEP, b.min.y + iy as f32 * STEP);
                let d = signed(p);
                let got = shape.contains(p);
                if d.abs() > EPS {
                    assert_eq!(got, d > 0.0, "{shape:?} p={p:?} d={d}");
                }
                if got {
                    inside += 1;
                    assert!(loose.contains(p), "{shape:?}: {p:?} вне bounds");
                }
            }
        }
        inside
    }

    #[test]
    fn axial_roundtrips_for_all_cells_ring0_to_ring4() {
        for s in [10.0_f32, 37.5, 120.0] {
            for n in 0..=4 {
                for (q, r) in ring(n) {
                    let p = axial_to_px(q, r, s);
                    assert_eq!(px_to_axial(p, s), (q, r), "s={s} ({q},{r})");
                    // Небольшой сдвиг внутри клетки не меняет клетку.
                    let off = vec2(0.3 * s, -0.2 * s);
                    assert_eq!(px_to_axial(p + off, s), (q, r), "s={s} off ({q},{r})");
                }
            }
        }
        assert_eq!(px_to_axial(vec2(1.0, 1.0), 0.0), (0, 0));
        assert_eq!(px_to_axial(vec2(f32::NAN, 1.0), 10.0), (0, 0));
    }

    #[test]
    fn ring_has_6n_unique_cells_in_clockwise_order_from_top() {
        assert_eq!(ring(0), vec![(0, 0)]);
        // Угол от верха по часовой, градусы [0, 360).
        let ang = |(q, r): (i32, i32)| {
            let v = axial_to_px(q, r, 1.0);
            v.x.atan2(-v.y).to_degrees().rem_euclid(360.0)
        };
        for n in 1..=6u32 {
            let cells = ring(n);
            assert_eq!(cells.len(), 6 * n as usize);
            let mut uniq = cells.clone();
            uniq.sort_unstable();
            uniq.dedup();
            assert_eq!(uniq.len(), cells.len(), "n={n} повторы");
            // Все клетки действительно на кольце n (шестигранное расстояние).
            for &(q, r) in &cells {
                assert_eq!((q.abs() + r.abs() + (q + r).abs()) / 2, n as i32);
            }
            // Старт - в верхнем ряду, не левее вертикали.
            let top = cells
                .iter()
                .map(|&(_, r)| r)
                .min()
                .expect("кольцо не пусто");
            assert_eq!(cells[0].1, top, "n={n} старт не сверху");
            assert!(
                2 * cells[0].0 + cells[0].1 >= 0,
                "n={n} старт левее вертикали"
            );
            if n % 2 == 0 {
                assert_eq!(2 * cells[0].0 + cells[0].1, 0, "n={n}: ровно над центром");
            }
            assert!(ang(cells[0]) < 31.0, "n={n} старт далеко от верха");
            // Угол растёт по кругу: суммарный оборот ровно 360, каждый шаг < 180.
            let mut total = 0.0;
            for i in 0..cells.len() {
                let (a, b) = (ang(cells[i]), ang(cells[(i + 1) % cells.len()]));
                let d = (b - a).rem_euclid(360.0);
                assert!(d > 0.0 && d < 180.0, "n={n} i={i} шаг {d}");
                total += d;
            }
            assert!((total - 360.0).abs() < 1e-2, "n={n} оборот {total}");
        }
        assert_eq!(ring(1)[0], (1, -1));
        assert_eq!(ring(1)[1], (1, 0), "после верха-справа идёт восток");
        assert_eq!(ring(2)[0], (1, -2));
    }

    #[test]
    fn hex_contains_matches_pixel_oracle_on_dense_grid() {
        let s = 20.0_f32;
        let c = pos2(3.1, -2.7);
        let hex = Shape::Hex { c, s };
        // Оракул независим от аналитики: рёбра между вершинами polar(), обход по часовой.
        let verts: Vec<Pos2> = (0..6)
            .map(|i| polar(c.x, c.y, s, -90.0 + 60.0 * i as f32))
            .collect();
        let signed = |p: Pos2| {
            (0..6)
                .map(|i| {
                    let (a, b) = (verts[i], verts[(i + 1) % 6]);
                    let e = b - a;
                    let outward = vec2(e.y, -e.x).normalized();
                    -((p - a).dot(outward))
                })
                .fold(f32::INFINITY, f32::min)
        };
        let inside = scan(hex, &signed);
        assert!(inside > 10_000);
        // Площадь = 3*sqrt(3)/2 * s^2.
        let area = inside as f32 * STEP * STEP;
        let want = 1.5 * SQRT_3 * s * s;
        assert!((area - want).abs() / want < 0.01, "area {area} vs {want}");
    }

    #[test]
    fn circle_pill_contains_vs_oracle() {
        let c = pos2(1.0, 2.0);
        scan(Shape::Circle { c, r: 15.0 }, &|p| 15.0 - (p - c).length());

        // Скруглённый прямоугольник: знаковое расстояние (SDF).
        for r in [0.0_f32, 6.0, 12.5, 40.0] {
            let rect = Rect::from_min_max(pos2(-10.0, -5.0), pos2(30.0, 20.0));
            let rr = r.min(12.5);
            scan(Shape::Pill { rect, r }, &|p| {
                let q = (p - rect.center()).abs() - rect.size() * 0.5 + Vec2::splat(rr);
                let outside = vec2(q.x.max(0.0), q.y.max(0.0)).length();
                let inside = q.x.max(q.y).min(0.0);
                -(outside + inside - rr)
            });
        }
    }

    /// Независимый оракул скошенной пилюли: вершины — из прямоугольника и
    /// катетов (свой зажим), знак — чётность пересечений луча вправо (point in
    /// polygon), модуль — расстояние до ближайшего ребра.
    fn chamfer_oracle(rect: Rect, cut: Vec2) -> impl Fn(Pos2) -> f32 {
        let f = (rect.width() * 0.5 / cut.x)
            .min(rect.height() * 0.5 / cut.y)
            .min(1.0);
        let (cx, cy) = (cut.x * f, cut.y * f);
        let (l, t, r, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
        let v = [
            pos2(l, t + cy),
            pos2(l + cx, t),
            pos2(r - cx, t),
            pos2(r, t + cy),
            pos2(r, b - cy),
            pos2(r - cx, b),
            pos2(l + cx, b),
            pos2(l, b - cy),
        ];
        move |p: Pos2| {
            let n = v.len();
            let mut inside = false;
            let mut dist = f32::INFINITY;
            for i in 0..n {
                let (a, c) = (v[i], v[(i + 1) % n]);
                if (a.y > p.y) != (c.y > p.y) {
                    let x = a.x + (p.y - a.y) / (c.y - a.y) * (c.x - a.x);
                    if p.x < x {
                        inside = !inside;
                    }
                }
                let e = c - a;
                let len2 = e.length_sq();
                let tt = if len2 > 0.0 {
                    ((p - a).dot(e) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                dist = dist.min((p - (a + e * tt)).length());
            }
            if inside { dist } else { -dist }
        }
    }

    #[test]
    fn chamfer_contains_matches_polygon_oracle_on_dense_grid() {
        let rect = Rect::from_min_size(pos2(-30.5, 4.25), vec2(96.0, 26.0));
        for cut in [
            vec2(7.8, 7.8),
            vec2(7.8 * SQRT_3, 7.8),
            vec2(3.0, 9.0),
            vec2(13.0, 13.0),
        ] {
            let sh = Shape::Chamfer { rect, cut };
            let inside = scan(sh, &chamfer_oracle(rect, cut));
            // Площадь — прямоугольник без четырёх треугольников среза.
            let area = inside as f32 * STEP * STEP;
            let c = chamfer_fit(rect, cut);
            let want = rect.area() - 2.0 * c.x * c.y;
            assert!(
                (area - want).abs() / want < 0.02,
                "{cut:?}: {area} vs {want}"
            );
        }
    }

    #[test]
    fn chamfer_bbox_corners_are_outside() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(90.0, 26.0));
        let sh = Shape::Chamfer {
            rect,
            cut: chamfer_cut(26.0),
        };
        for corner in [
            rect.left_top(),
            rect.right_top(),
            rect.left_bottom(),
            rect.right_bottom(),
        ] {
            // Угол ограничивающего прямоугольника и точка в 2 pt от него
            // внутрь по диагонали — вне формы (клик уходит миру/соседу).
            let inward = (rect.center() - corner).normalized() * 2.0;
            assert!(!sh.contains(corner), "{corner:?}");
            assert!(!sh.contains(corner + inward), "{corner:?}");
        }
        // Середины сторон и центр — внутри.
        for p in [
            rect.center(),
            rect.center_top(),
            rect.center_bottom(),
            rect.left_center(),
            rect.right_center(),
        ] {
            assert!(sh.contains(p), "{p:?}");
        }
    }

    #[test]
    fn chamfer_degenerate_sizes_are_safe() {
        let cut = chamfer_cut(26.0);
        // Уже двух срезов: срез ужимается с тем же углом, форма — по оракулу.
        for w in [2.0_f32, 8.0, 15.6, 15.7] {
            let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, 26.0));
            scan(Shape::Chamfer { rect, cut }, &chamfer_oracle(rect, cut));
            let c = chamfer_fit(rect, cut);
            assert!(c.x <= w * 0.5 + 1e-5 && (c.x / c.y - cut.x / cut.y).abs() < 1e-4);
        }
        // Нулевая ширина: только отрезок оси, без паники.
        let zero = Shape::Chamfer {
            rect: Rect::from_min_size(pos2(0.0, 0.0), vec2(0.0, 26.0)),
            cut,
        };
        assert!(zero.contains(pos2(0.0, 13.0)));
        assert!(!zero.contains(pos2(0.1, 13.0)));
        // NaN и ∞ — мимо, без паники; огромная ширина — срез тот же.
        for bad in [f32::NAN, f32::INFINITY, -5.0] {
            let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(bad, 26.0));
            let sh = Shape::Chamfer { rect, cut };
            assert!(!sh.contains(pos2(1.0, 13.0)), "{bad}");
            let _ = chamfer_pts(rect, cut);
            let _ = chamfer_inset(rect, cut, 1.0);
            let _ = sh.bounds();
        }
        for bad_cut in [
            vec2(f32::NAN, 3.0),
            vec2(-1.0, 3.0),
            vec2(f32::INFINITY, 1.0),
        ] {
            let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(80.0, 26.0));
            let sh = Shape::Chamfer { rect, cut: bad_cut };
            assert!(sh.contains(pos2(40.0, 13.0)));
        }
        let huge = Rect::from_min_size(pos2(0.0, 0.0), vec2(1e7, 26.0));
        assert_eq!(chamfer_fit(huge, cut), cut);
        let sh = Shape::Chamfer { rect: huge, cut };
        assert!(!sh.contains(pos2(0.5, 0.5)));
        assert!(sh.contains(pos2(5e6, 13.0)));
        assert_eq!(chamfer_cut(f32::NAN), Vec2::ZERO);
    }

    #[test]
    fn chamfer_pts_are_convex_clockwise_with_vertical_sides() {
        let rect = Rect::from_min_size(pos2(5.0, 5.0), vec2(80.0, 26.0));
        let p = chamfer_pts(rect, chamfer_cut(26.0));
        let n = p.len();
        for i in 0..n {
            let (a, b, c) = (p[i], p[(i + 1) % n], p[(i + 2) % n]);
            let cross = (b - a).x * (c - b).y - (b - a).y * (c - b).x;
            // По часовой на экране (ось y вниз) — поворот вправо: cross ≥ 0.
            assert!(cross >= -1e-4, "i={i} cross={cross}");
        }
        assert_eq!(p[2].x, p[3].x);
        assert_eq!(p[6].x, p[7].x);
        assert_eq!(p[0].y, p[1].y);
        assert_eq!(p[0].y, rect.top());
        // Срез — постоянный при любой ширине.
        let wide = chamfer_pts(rect.expand2(vec2(60.0, 0.0)), chamfer_cut(26.0));
        assert!(((wide[1] - wide[2]) - (p[1] - p[2])).length() < 1e-4);
    }

    #[test]
    fn chamfer_inset_moves_every_edge_by_d() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(90.0, 26.0));
        for cut in [chamfer_cut(26.0), vec2(7.8 * SQRT_3, 7.8)] {
            let outer = chamfer_pts(rect, cut);
            for d in [0.5_f32, 1.0, 2.75] {
                let (r2, c2) = chamfer_inset(rect, cut, d);
                let inner = chamfer_pts(r2, c2);
                // Каждое внутреннее ребро — на расстоянии d от своего внешнего.
                for i in 0..8 {
                    let (a, b) = (outer[i], outer[(i + 1) % 8]);
                    let e = b - a;
                    if e.length() < 1e-3 {
                        continue;
                    }
                    let nrm = vec2(-e.y, e.x).normalized();
                    for q in [inner[i], inner[(i + 1) % 8]] {
                        let dist = (q - a).dot(nrm).abs();
                        assert!((dist - d).abs() < 1e-3, "cut={cut:?} d={d} i={i}: {dist}");
                    }
                }
                // Угол среза тот же.
                assert!((c2.x / c2.y - cut.x / cut.y).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn perimeter_point_and_arc_match_dense_walk() {
        let rect = Rect::from_min_size(pos2(3.0, -4.0), vec2(80.0, 26.0));
        let pts = chamfer_pts(rect, chamfer_cut(26.0));
        let total = perimeter(&pts);
        // Оракул: шаги по 0,01 pt вдоль рёбер.
        let mut walk = Vec::new();
        for i in 0..8 {
            let (a, b) = (pts[i], pts[(i + 1) % 8]);
            let len = (b - a).length();
            let m = (len / 0.01).ceil() as usize;
            for j in 0..m {
                walk.push(a + (b - a) * (j as f32 / m as f32));
            }
        }
        let c = chamfer_cut(26.0);
        let want_total = 2.0 * (80.0 - 2.0 * c.x) + 2.0 * (26.0 - 2.0 * c.y) + 4.0 * c.length();
        assert!((total - want_total).abs() < 1e-3, "{total} vs {want_total}");
        for i in 0..200 {
            let s = total * i as f32 / 200.0;
            let p = point_at(&pts, s);
            let near = walk
                .iter()
                .map(|w| (*w - p).length())
                .fold(f32::INFINITY, f32::min);
            assert!(near < 0.02, "s={s}: {p:?} не на контуре");
            // Длина ломаной `arc_points` от начала — ровно s, конец — point_at.
            let mut buf = [Pos2::ZERO; 12];
            let s0 = (pts[1].x - pts[0].x) * 0.5;
            let k = arc_points(&pts, s0, s, &mut buf);
            let len: f32 = buf[..k].windows(2).map(|w| (w[1] - w[0]).length()).sum();
            assert!((len - s).abs() < 1e-2, "s={s}: длина {len}");
            assert!((buf[k - 1] - point_at(&pts, s0 + s)).length() < 1e-3);
            assert!((buf[0] - point_at(&pts, s0)).length() < 1e-4);
        }
        // Старт — середина верхней стороны; полный круг возвращается к нему.
        let mut buf = [Pos2::ZERO; 12];
        let s0 = (pts[1].x - pts[0].x) * 0.5;
        assert!((point_at(&pts, s0) - rect.center_top()).length() < 1e-4);
        let k = arc_points(&pts, s0, total, &mut buf);
        assert_eq!(k, 10, "начало, 8 вершин, конец");
        assert!((buf[k - 1] - buf[0]).length() < 1e-3);
        // Мусор — без паники.
        assert_eq!(point_at(&[], 1.0), Pos2::ZERO);
        assert_eq!(point_at(&pts, f32::NAN), pts[0]);
        assert_eq!(arc_points(&pts, 0.0, f32::NAN, &mut buf), 1);
        assert_eq!(arc_points(&[], 0.0, 1.0, &mut buf), 0);
        // Вырожденный срез — без нулевых отрезков в ломаной.
        let flat = chamfer_pts(rect, Vec2::ZERO);
        let k = arc_points(&flat, 0.0, perimeter(&flat), &mut buf);
        assert!(
            buf[..k].windows(2).all(|w| (w[1] - w[0]).length() > 1e-4),
            "{:?}",
            &buf[..k]
        );
    }

    #[test]
    fn clamp_chip_stays_inside_bounds_for_all_angles() {
        let bounds = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 200.0));
        let size = vec2(80.0, 24.0);
        let margin = 4.0;
        for deg in 0..360 {
            for r in [0.0_f32, 90.0, 180.0, 400.0] {
                let want = polar(150.0, 100.0, r, deg as f32);
                let got = clamp_chip(want, size, bounds, margin);
                let rect = Rect::from_center_size(got, size);
                assert!(
                    bounds.shrink(margin - 1e-3).contains_rect(rect),
                    "deg={deg} r={r} {rect:?}"
                );
                if bounds
                    .shrink(margin)
                    .contains_rect(Rect::from_center_size(want, size))
                {
                    assert_eq!(got, want, "внутри - без сдвига");
                }
            }
        }
        // Мало места: центруется, без паники.
        let tiny = Rect::from_min_size(pos2(0.0, 0.0), vec2(40.0, 10.0));
        assert_eq!(
            clamp_chip(pos2(500.0, 500.0), size, tiny, 4.0),
            tiny.center()
        );
        let nan = clamp_chip(pos2(f32::NAN, 1.0), size, bounds, margin);
        assert!(nan.x.is_finite() && nan.y.is_finite());
    }

    #[test]
    fn clamp_chip_sanitizes_nan_inf_size_and_bounds() {
        let finite = |p: Pos2| p.x.is_finite() && p.y.is_finite();
        let bounds = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 200.0));
        let size = vec2(80.0, 24.0);
        // Не конечный размер — как нулевой: точка просто зажимается в bounds.
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let got = clamp_chip(pos2(500.0, 50.0), vec2(bad, bad), bounds, 0.0);
            assert_eq!(got, pos2(300.0, 50.0));
        }
        // Не конечный центр — центр bounds.
        let got = clamp_chip(pos2(f32::NAN, f32::INFINITY), size, bounds, 4.0);
        assert_eq!(got, bounds.center());
        // Rect::NOTHING и NaN/∞-границы: без паники, конечный результат.
        for b in [
            Rect::NOTHING,
            Rect::EVERYTHING,
            Rect::from_min_max(pos2(f32::NAN, 0.0), pos2(100.0, f32::NAN)),
            Rect::from_min_max(pos2(100.0, 100.0), pos2(0.0, 0.0)),
        ] {
            for c in [pos2(10.0, 10.0), pos2(f32::NAN, f32::NAN)] {
                let got = clamp_chip(c, size, b, f32::NAN);
                assert!(finite(got), "{b:?} {c:?} -> {got:?}");
            }
        }
        assert_eq!(
            clamp_chip(pos2(5.0, 5.0), size, Rect::NOTHING, 0.0),
            pos2(0.0, 0.0)
        );
        // Перевёрнутые границы упорядочиваются.
        let flipped = Rect::from_min_max(pos2(300.0, 200.0), pos2(0.0, 0.0));
        assert_eq!(
            clamp_chip(pos2(150.0, 100.0), size, flipped, 0.0),
            pos2(150.0, 100.0)
        );
    }

    #[test]
    fn class_has_hysteresis_no_flicker_on_boundary_jitter() {
        assert_eq!(class(480.0, None), Class::Full);
        assert_eq!(class(359.9, None), Class::Compact);
        assert_eq!(class(220.0, None), Class::Compact);
        assert_eq!(class(219.9, None), Class::Tiny);
        assert_eq!(class(160.0, None), Class::Tiny);
        assert_eq!(class(159.9, None), Class::Hub);
        assert_eq!(class(f32::NAN, None), Class::Hub);
        // Дрожание +-5 pt около каждой границы: класс не меняется.
        for edge in [FULL_MIN, COMPACT_MIN, TINY_MIN] {
            for start in [class(edge + 20.0, None), class(edge - 20.0, None)] {
                let mut cur = start;
                for i in 0..200 {
                    let d = edge + if i % 2 == 0 { 5.0 } else { -5.0 };
                    cur = class(d, Some(cur));
                    assert_eq!(cur, start, "edge={edge} мигает");
                }
            }
        }
        // Большой сдвиг класс меняет.
        assert_eq!(class(340.0, Some(Class::Full)), Class::Compact);
        assert_eq!(class(368.1, Some(Class::Compact)), Class::Full);
        assert_eq!(class(100.0, Some(Class::Full)), Class::Hub);
    }

    #[test]
    fn class_with_min_moves_hub_edge_and_keeps_hysteresis() {
        // min = 160 — то же, что `class`.
        for d in [100.0, 159.9, 160.0, 219.9, 300.0, 480.0, f32::NAN] {
            assert_eq!(class_with_min(d, TINY_MIN, None), class(d, None), "d={d}");
        }
        // Своя граница выше 160: меньше неё — Hub.
        assert_eq!(class_with_min(250.0, 300.0, None), Class::Hub);
        assert_eq!(class_with_min(300.0, 300.0, None), Class::Compact);
        // Граница ниже 160: от неё — Tiny, а не Hub.
        assert_eq!(class_with_min(120.0, 100.0, None), Class::Tiny);
        assert_eq!(class_with_min(99.0, 100.0, None), Class::Hub);
        // Дрожание ±5 у границы min не мигает.
        for start in [Class::Hub, Class::Compact] {
            let mut cur = start;
            for i in 0..50 {
                let d = 300.0 + if i % 2 == 0 { 5.0 } else { -5.0 };
                cur = class_with_min(d, 300.0, Some(cur));
                assert_eq!(cur, start);
            }
        }
        // Мусорный min — умолчание 160.
        assert_eq!(class_with_min(150.0, f32::NAN, None), Class::Hub);
    }

    #[test]
    fn fit_clamps_only_from_above_and_handles_inf_nan() {
        assert_eq!(fit(vec2(800.0, 500.0), 160.0, 640.0), 500.0);
        assert_eq!(fit(vec2(2000.0, 3000.0), 160.0, 640.0), 640.0);
        // Ниже min - сам доступный размер.
        assert_eq!(fit(vec2(100.0, 300.0), 160.0, 640.0), 100.0);
        assert_eq!(fit(vec2(0.0, 300.0), 160.0, 640.0), 0.0);
        // Одна сторона не конечна — берётся конечная (ScrollArea по вертикали).
        assert_eq!(fit(vec2(300.0, f32::INFINITY), 160.0, 640.0), 300.0);
        for bad in [f32::INFINITY, f32::NAN, f32::NEG_INFINITY] {
            assert_eq!(fit(vec2(bad, 300.0), 160.0, 640.0), 300.0);
            assert_eq!(fit(vec2(300.0, bad), 160.0, 640.0), 300.0);
            assert_eq!(fit(vec2(bad, 2000.0), 160.0, 640.0), 640.0);
            assert_eq!(fit(vec2(-5.0, bad), 160.0, 640.0), 0.0);
        }
        // Обе стороны не конечны — max.
        assert_eq!(fit(vec2(f32::INFINITY, f32::INFINITY), 160.0, 640.0), 640.0);
        assert_eq!(fit(vec2(f32::NAN, f32::INFINITY), 160.0, 500.0), 500.0);
        assert_eq!(
            fit(vec2(f32::NAN, f32::NAN), 160.0, f32::NAN),
            FIT_MAX_DEFAULT
        );
        // Мусорный max не рушит результат.
        assert_eq!(fit(vec2(300.0, 300.0), 160.0, f32::NAN), 300.0);
    }

    #[test]
    fn paginate_cycles_pages_and_handles_capacity_0_1_2_and_n_0_1() {
        // Помещается: одна страница, без навигации.
        let p = paginate(8, 8);
        assert_eq!((p.count(), p.has_nav(), p.range(0)), (1, false, 0..8));
        // 9 узлов при 8: страницы по 7 + «Ещё».
        let p = paginate(9, 8);
        assert!(p.has_nav());
        assert_eq!((p.count(), p.range(0), p.range(1)), (2, 0..7, 7..9));
        assert_eq!(p.next(0), 1);
        assert_eq!(p.next(1), 0, "на последней - К началу");
        assert_eq!(p.range(2), 0..0);
        // Покрытие: каждый индекс ровно на одной странице, page_of согласован.
        for cap in 0..=13 {
            let eff = cap.max(2);
            for n in 0..=40 {
                let p = paginate(n, cap);
                assert!(p.count() >= 1);
                assert_eq!(p.has_nav(), n > eff, "cap={cap} n={n}");
                let mut seen = vec![0; n];
                for pg in 0..p.count() {
                    let r = p.range(pg);
                    let limit = if p.has_nav() { eff - 1 } else { eff };
                    assert!(r.len() <= limit, "cap={cap} n={n}");
                    for i in r {
                        seen[i] += 1;
                        assert_eq!(p.page_of(i), pg);
                    }
                }
                assert!(seen.iter().all(|&c| c == 1), "cap={cap} n={n}");
                // Цикл замыкается.
                let mut pg = 0;
                for _ in 0..p.count() {
                    pg = p.next(pg);
                }
                assert_eq!(pg, 0);
            }
        }
        // Крайние случаи без паники.
        assert_eq!(paginate(0, 0).range(0), 0..0);
        assert_eq!(paginate(1, 1).range(0), 0..1);
        assert_eq!(paginate(3, 1), paginate(3, 2));
        assert_eq!(
            paginate(3, 0).count(),
            3,
            "capacity 2: по одному узлу + навигация"
        );
        assert_eq!(paginate(0, 8).page_of(5), 0);
    }

    // -----------------------------------------------------------------------
    // Огранённые формы (этап 3)
    // -----------------------------------------------------------------------

    /// Детерминированный генератор (xorshift64*): без внешних крейтов.
    struct Rng(u64);

    impl Rng {
        fn unit(&mut self) -> f32 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            let x = self.0.wrapping_mul(0x2545_f491_4f6c_dd1d);
            (x >> 40) as f32 / (1u64 << 24) as f32
        }

        fn range(&mut self, a: f32, b: f32) -> f32 {
            a + (b - a) * self.unit()
        }
    }

    fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
        let e = b - a;
        let l2 = e.length_sq();
        let t = if l2 > 0.0 {
            ((p - a).dot(e) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (p - (a + e * t)).length()
    }

    /// Расстояние до ближайшего ребра контура.
    fn edge_dist(pts: &[Pos2], p: Pos2) -> f32 {
        (0..pts.len())
            .map(|i| seg_dist(p, pts[i], pts[(i + 1) % pts.len()]))
            .fold(f32::INFINITY, f32::min)
    }

    /// Оракул: чётность пересечений луча вправо (`pip` макета).
    fn parity(pts: &[Pos2], p: Pos2) -> bool {
        let mut inside = false;
        let mut j = pts.len() - 1;
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[j]);
            if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                inside = !inside;
            }
            j = i;
        }
        inside
    }

    /// Знаковое расстояние до прямой ребра `a → b` (внутрь при обходе по
    /// часовой на экране — положительное).
    fn side_dist(a: Pos2, b: Pos2, q: Pos2) -> f32 {
        let e = b - a;
        (e.x * (q - a).y - e.y * (q - a).x) / e.length()
    }

    fn sq(x0: f32, y0: f32, w: f32, h: f32) -> [Pos2; 4] {
        [
            pos2(x0, y0),
            pos2(x0 + w, y0),
            pos2(x0 + w, y0 + h),
            pos2(x0, y0 + h),
        ]
    }

    #[test]
    fn poly_new_validates() {
        let s = sq(0.0, 0.0, 10.0, 10.0);
        let p = Poly::new(&s).expect("квадрат");
        assert_eq!(p.points(), &s);
        // Против часовой — обход развёрнут.
        let mut ccw = s;
        ccw.reverse();
        let p = Poly::new(&ccw).expect("квадрат против часовой");
        assert_eq!(p.points(), &s);
        // Дубли слиты, в том числе через стык конца с началом.
        let dup = [s[0], s[0], s[1], s[2], s[2], s[3], s[0]];
        assert_eq!(Poly::new(&dup).expect("дубли").points(), &s);
        // Невыпуклый, мало и много вершин, мусор, вырожденные.
        let reflex = [s[0], s[1], pos2(5.0, 2.0), s[2], s[3]];
        assert_eq!(Poly::new(&reflex), None, "вогнутая вершина");
        assert_eq!(Poly::new(&s[..2]), None, "2 вершины");
        let nine: Vec<Pos2> = (0..9)
            .map(|i| polar(0.0, 0.0, 10.0, 40.0 * i as f32))
            .collect();
        assert_eq!(Poly::new(&nine), None, "9 вершин");
        let eight: Vec<Pos2> = (0..8)
            .map(|i| polar(0.0, 0.0, 10.0, 45.0 * i as f32))
            .collect();
        assert!(Poly::new(&eight).is_some(), "8 вершин");
        let mut nan = s;
        nan[2].x = f32::NAN;
        assert_eq!(Poly::new(&nan), None, "NaN");
        let mut inf = s;
        inf[1].y = f32::INFINITY;
        assert_eq!(Poly::new(&inf), None, "∞");
        assert_eq!(Poly::new(&[s[1]; 5]), None, "все совпадают");
        let line = [pos2(0.0, 0.0), pos2(5.0, 0.0), pos2(10.0, 0.0)];
        assert_eq!(Poly::new(&line), None, "на одной прямой");
        let back = [s[0], s[1], s[2], pos2(10.0, 5.0)];
        assert_eq!(Poly::new(&back), None, "ребро назад");
        // Пентаграмма: все повороты в одну сторону, но обход дважды.
        let star: Vec<Pos2> = (0..5)
            .map(|i| polar(0.0, 0.0, 10.0, 144.0 * i as f32))
            .collect();
        assert_eq!(Poly::new(&star), None, "звезда");
        assert_eq!(Poly::new(&[]), None);
    }

    /// Случайная выпуклая форма: огранённая трапеция клина или
    /// восьмиугольник, ужатые до ~6 pt и сдвинутые до ±500 pt.
    fn random_poly(rng: &mut Rng, k: usize) -> Option<Poly> {
        let center = pos2(rng.range(-500.0, 500.0), rng.range(-500.0, 500.0));
        if k % 4 == 3 {
            return Some(octagon(
                center,
                rng.range(0.5, 3.0),
                rng.range(-360.0, 360.0),
            ));
        }
        let a0 = rng.range(-180.0, 180.0);
        let span = rng.range(8.0, 60.0);
        let r0 = rng.range(10.0, 80.0);
        let r1 = r0 + rng.range(4.0, 60.0);
        let g = rng.range(0.0, 3.0);
        let cell = band_cell(a0, a0 + span, r0, r1, g);
        let b = Rect::from_points(&cell.map(|v| v.to_pos2()));
        let k = 6.0 / b.size().max_elem();
        let f = Facing {
            origin: center,
            sx: if rng.unit() < 0.5 { -1.0 } else { 1.0 },
            sy: if rng.unit() < 0.5 { -1.0 } else { 1.0 },
        };
        let pts = cell.map(|v| f.to_screen((v - b.center().to_vec2()) * k));
        chamfer_corners(&pts, rng.range(0.0, 1.0))
    }

    #[test]
    fn poly_hit_matches_crossing_oracle() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let (mut polys, mut points, mut skipped) = (0, 0usize, 0);
        for k in 0..10_000 {
            let Some(poly) = random_poly(&mut rng, k) else {
                skipped += 1;
                continue;
            };
            polys += 1;
            let pts = poly.points();
            let b = poly.bounds().expand(0.5);
            let (nx, ny) = ((b.width() / STEP) as i32, (b.height() / STEP) as i32);
            for iy in 0..=ny {
                for ix in 0..=nx {
                    let p = pos2(b.min.x + ix as f32 * STEP, b.min.y + iy as f32 * STEP);
                    points += 1;
                    let got = poly.contains(p);
                    if got != parity(pts, p) {
                        let d = edge_dist(pts, p);
                        assert!(d < 1e-3, "k={k} {pts:?} p={p:?} got={got} d={d}");
                    }
                    if got {
                        assert!(poly.bounds().expand(1e-3).contains(p));
                    }
                }
            }
            assert!(!poly.contains(pos2(f32::NAN, pts[0].y)));
            assert!(!poly.contains(pos2(f32::INFINITY, f32::INFINITY)));
        }
        assert!(polys > 9_500, "форм {polys}, пропущено {skipped}");
        assert!(points > 3_000_000, "точек {points}");
    }

    #[test]
    fn bbox_corners_do_not_hit() {
        let f = Facing {
            origin: pos2(100.0, 100.0),
            sx: 1.0,
            sy: 1.0,
        };
        let poly = Poly::new(&band_cell(22.5, 67.5, 40.0, 90.0, 2.0).map(|v| f.to_screen(v)))
            .expect("трапеция");
        let b = poly.bounds();
        for corner in [
            b.left_top(),
            b.right_top(),
            b.left_bottom(),
            b.right_bottom(),
        ] {
            let inward = (b.center() - corner).normalized() * 2.0;
            assert!(!poly.contains(corner), "{corner:?}");
            assert!(!poly.contains(corner + inward), "{corner:?}");
        }
        assert!(poly.contains(poly.centroid()));
        assert_eq!(Shape::Poly(poly).bounds(), b);
        assert!(!Shape::Poly(poly).contains(b.left_top()));
        assert!(Shape::Poly(poly).contains(poly.centroid()));
    }

    #[test]
    fn plate_contains_and_parts_cover_exactly() {
        let f = Facing {
            origin: pos2(300.0, 260.0),
            sx: -1.0,
            sy: -1.0,
        };
        let rays = [0.0_f32, 18.0, 36.0, 54.0, 72.0, 90.0];
        // Внутренний край — хорды, у лучей 36 и 72 вырез-ступень; внешний —
        // ступень у луча 54 и 72 (ячейка короче соседей).
        let r0 = [40.0_f32, 40.0, 55.0, 55.0, 40.0];
        let r1 = [150.0_f32, 150.0, 150.0, 120.0, 150.0];
        let mut local: Vec<Vec2> = Vec::new();
        let mut push = |v: Vec2| {
            if local.last() != Some(&v) {
                local.push(v);
            }
        };
        for j in 0..5 {
            push(ray_point(rays[j], 0.0, r1[j]));
            push(ray_point(rays[j + 1], 0.0, r1[j]));
        }
        for j in (0..5).rev() {
            push(ray_point(rays[j + 1], 0.0, r0[j]));
            push(ray_point(rays[j], 0.0, r0[j]));
        }
        let contour: Vec<Pos2> = local.iter().map(|&v| f.to_screen(v)).collect();
        assert_eq!(contour.len(), 16);
        let plate = Plate::new(&contour).expect("подложка");
        assert_eq!(plate.points().len(), 16);
        let parts: Vec<Poly> = (0..5)
            .map(|j| {
                let c = band_cell(rays[j], rays[j + 1], r0[j], r1[j], 0.0);
                Poly::new(&c.map(|v| f.to_screen(v))).expect("часть")
            })
            .collect();
        let near_part_edge = |p: Pos2| parts.iter().any(|q| edge_dist(q.points(), p) < 1e-3);
        let b = plate.bounds().expand(1.0);
        let (nx, ny) = ((b.width() / STEP) as i32, (b.height() / STEP) as i32);
        let (mut inside, mut total) = (0usize, 0usize);
        for iy in 0..=ny {
            for ix in 0..=nx {
                let p = pos2(b.min.x + ix as f32 * STEP, b.min.y + iy as f32 * STEP);
                total += 1;
                let hits = parts.iter().filter(|q| q.contains(p)).count();
                let got = plate.contains(p);
                if got != (hits > 0) {
                    assert!(
                        edge_dist(plate.points(), p) < 1e-3 || near_part_edge(p),
                        "p={p:?} plate={got} parts={hits}"
                    );
                }
                if hits > 1 {
                    assert!(near_part_edge(p), "перекрытие частей в {p:?}");
                }
                inside += usize::from(got);
            }
        }
        assert!(inside > 100_000 && inside < total, "{inside} из {total}");
        // Подложка — по оракулу чётности; мусор — мимо.
        assert!(!plate.contains(pos2(f32::NAN, 200.0)));
        assert!(
            !plate.contains(f.to_screen(vec2(10.0, 10.0))),
            "вырез у хаба"
        );
        assert!(plate.contains(f.to_screen(ray_point(27.0, 0.0, 100.0))));
        // Самопересечение, мало вершин, слишком много — `None`.
        let bow = [
            pos2(0.0, 0.0),
            pos2(10.0, 10.0),
            pos2(10.0, 0.0),
            pos2(0.0, 10.0),
        ];
        assert_eq!(Plate::new(&bow), None, "бантик");
        assert_eq!(Plate::new(&contour[..2]), None);
        let many: Vec<Pos2> = (0..PLATE_MAX + 1)
            .map(|i| polar(0.0, 0.0, 50.0, 360.0 / (PLATE_MAX + 1) as f32 * i as f32))
            .collect();
        assert_eq!(Plate::new(&many), None, "PLATE_MAX + 1 вершин");
        assert!(Plate::new(&many[..PLATE_MAX]).is_some(), "PLATE_MAX вершин");
        // Касание вершиной несмежного ребра — не простой.
        let touch = [
            pos2(0.0, 0.0),
            pos2(20.0, 0.0),
            pos2(20.0, 20.0),
            pos2(10.0, 0.0),
            pos2(0.0, 20.0),
        ];
        assert_eq!(Plate::new(&touch), None, "касание");
    }

    #[test]
    fn chamfer_corners_equal_legs() {
        for (rect, c, want) in [
            (sq(0.0, 0.0, 60.0, 30.0), 3.0_f32, 3.0_f32),
            (sq(0.0, 0.0, 60.0, 5.0), 3.0, 2.0),
            (sq(-4.0, 7.0, 60.0, 30.0), 100.0, 12.0),
        ] {
            let p = chamfer_corners(&rect, c).expect("срез");
            let pts = p.points();
            assert_eq!(pts.len(), 8);
            for i in 0..4 {
                let v = rect[i];
                let (prev, next) = (rect[(i + 3) % 4], rect[(i + 1) % 4]);
                let (q0, q1) = (pts[2 * i], pts[2 * i + 1]);
                let (l0, l1) = ((q0 - v).length(), (q1 - v).length());
                assert!((l0 - l1).abs() < 1e-4, "{rect:?} c={c} i={i}: {l0} vs {l1}");
                assert!((l0 - want).abs() < 1e-4, "{rect:?} c={c} i={i}: {l0}");
                assert!(l0 <= 0.4 * (prev - v).length().min((next - v).length()) + 1e-4);
                // Прямой угол — срез 45°.
                let cut = (q1 - q0).normalized();
                let along = (next - v).normalized();
                assert!((cut.dot(along).abs() - 0.5_f32.sqrt()).abs() < 1e-4);
            }
        }
        // Нулевой срез — исходный четырёхугольник; трапеция — катеты равны.
        let rect = sq(0.0, 0.0, 60.0, 30.0);
        assert_eq!(
            chamfer_corners(&rect, 0.0).expect("без среза").points(),
            &rect
        );
        let cell = band_cell(10.0, 40.0, 50.0, 100.0, 2.0).map(|v| v.to_pos2());
        let p = chamfer_corners(&cell, 3.0).expect("трапеция");
        let base = Poly::new(&cell).expect("трапеция без среза");
        for (i, &v) in base.points().iter().enumerate() {
            let (l0, l1) = (
                (p.points()[2 * i] - v).length(),
                (p.points()[2 * i + 1] - v).length(),
            );
            assert!((l0 - 3.0).abs() < 1e-4 && (l1 - 3.0).abs() < 1e-4, "i={i}");
        }
        // Больше 4 вершин — 2n > POLY_MAX, мусор — `None`.
        let pent: Vec<Pos2> = (0..5)
            .map(|i| polar(0.0, 0.0, 20.0, 72.0 * i as f32))
            .collect();
        assert_eq!(chamfer_corners(&pent, 2.0), None);
        assert_eq!(
            chamfer_corners(&rect, f32::NAN).expect("NaN → 0").points(),
            &rect
        );
    }

    #[test]
    fn poly_inset_inside() {
        let cell = band_cell(10.0, 40.0, 50.0, 100.0, 2.0).map(|v| v.to_pos2());
        let shapes = [
            Poly::new(&sq(3.0, -2.0, 60.0, 30.0)).expect("прямоугольник"),
            chamfer_corners(&sq(3.0, -2.0, 60.0, 30.0), 3.0).expect("карточка"),
            chamfer_corners(&cell, 3.0).expect("ячейка"),
            Poly::new(&cell).expect("трапеция"),
            octagon(pos2(40.0, 40.0), 26.0, 22.5),
        ];
        for p in shapes {
            let outer = p.points();
            for d in [0.5_f32, 1.0, 2.0] {
                let q = poly_inset(&p, d).expect("сдвиг");
                assert_eq!(q.points().len(), outer.len());
                for &v in q.points() {
                    assert!(p.contains(v), "{v:?} вне");
                    let ds: Vec<f32> = (0..outer.len())
                        .map(|i| side_dist(outer[i], outer[(i + 1) % outer.len()], v))
                        .collect();
                    assert!(ds.iter().all(|&x| x >= d - 1e-3), "d={d} {ds:?}");
                    let on = ds.iter().filter(|&&x| (x - d).abs() < 1e-3).count();
                    assert!(on >= 2, "d={d}: вершина на {on} сторонах {ds:?}");
                }
            }
            assert_eq!(poly_inset(&p, 500.0), None, "слишком большое d");
            assert_eq!(poly_inset(&p, f32::NAN), None);
            assert_eq!(poly_inset(&p, 0.0), Some(p));
        }
        // Ровно до схлопывания — вырождение.
        let s = Poly::new(&sq(0.0, 0.0, 10.0, 10.0)).expect("квадрат");
        assert_eq!(poly_inset(&s, 5.0), None);
        assert!(poly_inset(&s, 4.9).is_some());
    }

    #[test]
    fn facing_mirrors_exactly() {
        let o = pos2(200.0, 150.0);
        let cell = band_cell(10.0, 40.0, 50.0, 100.0, 2.0);
        let at = |sx: f32, sy: f32| {
            let f = Facing { origin: o, sx, sy };
            for v in cell {
                assert!((f.to_local(f.to_screen(v)) - v).length() < 1e-4);
            }
            cell.map(|v| f.to_screen(v))
        };
        let base = at(1.0, 1.0);
        let mx = |p: Pos2| pos2(2.0 * o.x - p.x, p.y);
        let my = |p: Pos2| pos2(p.x, 2.0 * o.y - p.y);
        for (sx, sy, m) in [
            (-1.0, 1.0, &mx as &dyn Fn(Pos2) -> Pos2),
            (1.0, -1.0, &my),
            (-1.0, -1.0, &|p| mx(my(p))),
        ] {
            let got = at(sx, sy);
            for i in 0..4 {
                assert!((got[i] - m(base[i])).length() < 1e-4, "{sx},{sy} i={i}");
            }
            // Отражение меняет обход — `Poly::new` приводит его к часовой.
            let poly = Poly::new(&got).expect("клин");
            let inner = m(Poly::new(&base).expect("клин").centroid());
            assert!(poly.contains(inner) && (poly.centroid() - inner).length() < 1e-3);
        }
        // Знак — только знак: мусор не ломает отражение.
        let f = Facing {
            origin: o,
            sx: f32::NAN,
            sy: -3.0,
        };
        assert_eq!(f.to_screen(vec2(1.0, 1.0)), pos2(201.0, 149.0));
        assert_eq!(f.to_screen(vec2(f32::NAN, 1.0)), pos2(200.0, 149.0));
    }

    #[test]
    fn ray_point_and_band_cell_geometry() {
        // Точка прямой, сдвинутой на offset в сторону роста угла, на
        // расстоянии r от вершины; при r < |offset| — проекция вершины.
        for (deg, off, r) in [(0.0_f32, 2.0, 50.0), (37.0, -1.5, 80.0), (90.0, 3.0, 10.0)] {
            let p = ray_point(deg, off, r);
            assert!((p.length() - r).abs() < 1e-3);
            let n = Vec2::angled((deg + 90.0).to_radians());
            assert!((p.dot(n) - off).abs() < 1e-4);
            assert!(p.dot(Vec2::angled(deg.to_radians())) > 0.0);
        }
        let p = ray_point(30.0, 5.0, 2.0);
        assert!((p - Vec2::angled(120.0_f32.to_radians()) * 5.0).length() < 1e-4);
        let c = band_cell(10.0, 40.0, 50.0, 100.0, 2.0);
        assert!((c[0].length() - 50.0).abs() < 1e-3 && (c[1].length() - 100.0).abs() < 1e-3);
        assert!((c[2].length() - 100.0).abs() < 1e-3 && (c[3].length() - 50.0).abs() < 1e-3);
        // Зазор между соседними клиньями — 2·half_gap по нормали к лучу.
        let d = band_cell(40.0, 70.0, 50.0, 100.0, 2.0);
        let n = Vec2::angled(130.0_f32.to_radians());
        assert!(((d[0] - c[3]).dot(n) - 4.0).abs() < 1e-3);
    }

    #[test]
    fn oct_r_matches_octagon() {
        let a = 20.0;
        let oct = octagon(Pos2::ZERO, a, 22.5);
        assert_eq!(oct.points().len(), 8);
        let mut inside = 0;
        let mut y = -25.0_f32;
        while y <= 25.0 {
            let mut x = -25.0_f32;
            while x <= 25.0 {
                let v = vec2(x, y);
                let r = oct_r(v);
                if (r - a).abs() > 1e-3 {
                    assert_eq!(r <= a, oct.contains(v.to_pos2()), "{v:?} r={r}");
                }
                inside += usize::from(r <= a);
                x += STEP;
            }
            y += STEP;
        }
        // Площадь правильного восьмиугольника: 8·a²·tg 22,5°.
        let want = 8.0 * a * a * 22.5_f32.to_radians().tan();
        let area = inside as f32 * STEP * STEP;
        assert!((area - want).abs() / want < 0.01, "{area} vs {want}");
        assert!((oct_r(vec2(20.0, 0.0)) - 20.0).abs() < 1e-5);
        assert!((oct_r(vec2(-10.0, -10.0)) - 200.0_f32.sqrt()).abs() < 1e-4);
        assert!((oct.centroid() - Pos2::ZERO).length() < 1e-4);
    }

    #[test]
    fn shape_size_bounded() {
        assert!(
            std::mem::size_of::<Shape>() <= 80,
            "{}",
            std::mem::size_of::<Shape>()
        );
    }

    #[test]
    fn garbage_never_panics() {
        let fin = |p: Pos2| p.x.is_finite() && p.y.is_finite();
        let finv = |v: Vec2| v.x.is_finite() && v.y.is_finite();
        let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e9, -1e9, 0.0];
        for &x in &bad {
            for &y in &bad {
                assert!(finv(ray_point(x, y, x)), "ray_point {x} {y}");
                assert!(finv(ray_point(y, 1.0, 50.0)));
                for v in band_cell(x, y, x, y, x) {
                    assert!(finv(v), "band_cell {x} {y}");
                }
                assert!(oct_r(vec2(x, y)).is_finite());
                let o = octagon(pos2(x, y), x, y);
                assert!(o.points().iter().all(|&p| fin(p)));
                assert!(fin(o.centroid()) && o.bounds().is_finite());
                let _ = o.contains(pos2(x, y));
                let f = Facing {
                    origin: pos2(x, y),
                    sx: x,
                    sy: y,
                };
                assert!(fin(f.to_screen(vec2(x, y))) && finv(f.to_local(pos2(x, y))));
                let pts = [
                    pos2(x, 0.0),
                    pos2(10.0, y),
                    pos2(10.0, 10.0),
                    pos2(0.0, 10.0),
                ];
                if let Some(p) = Poly::new(&pts) {
                    assert!(p.points().iter().all(|&q| fin(q)));
                    assert!(fin(p.centroid()));
                    let _ = poly_inset(&p, x).map(|q| assert!(q.points().iter().all(|&v| fin(v))));
                    let _ = p.lerp(&p, x);
                    let _ = p.map(|v| pos2(v.x * x, v.y * x));
                }
                if let Some(p) = chamfer_corners(&pts, y) {
                    assert!(p.points().iter().all(|&q| fin(q)));
                }
                if let Some(p) = Plate::new(&pts) {
                    let _ = p.contains(pos2(y, x));
                    assert!(p.bounds().is_finite());
                }
            }
        }
        let s = Poly::new(&sq(0.0, 0.0, 10.0, 10.0)).expect("квадрат");
        assert_eq!(s.map(|_| pos2(f32::NAN, 0.0)), None);
        assert_eq!(s.lerp(&s, f32::NAN), None);
        assert_eq!(chamfer_corners(&[], 1.0), None);
        assert_eq!(Plate::new(&[]), None);
    }

    #[test]
    fn poly_lerp_and_map() {
        let a = Poly::new(&sq(0.0, 0.0, 10.0, 10.0)).expect("a");
        let b = Poly::new(&sq(10.0, 20.0, 30.0, 10.0)).expect("b");
        let m = a.lerp(&b, 0.5).expect("середина");
        assert_eq!(m.points()[2], pos2(25.0, 20.0));
        assert_eq!(a.lerp(&b, 0.0), Some(a));
        // Разное число вершин.
        assert_eq!(a.lerp(&octagon(Pos2::ZERO, 5.0, 22.5), 0.5), None);
        // Выпуклые концы, вывернутая середина (обход против часовой): рёбра
        // по пути разворачиваются — такой переход не форма.
        let c = Poly::new(&[
            pos2(0.0, 0.0),
            pos2(1.0, 0.0),
            pos2(1.0, 4.0),
            pos2(0.0, 4.0),
        ])
        .expect("c");
        let d = Poly::new(&[
            pos2(4.0, 1.0),
            pos2(0.0, 1.0),
            pos2(0.0, 0.0),
            pos2(4.0, 0.0),
        ])
        .expect("d");
        assert_eq!(c.lerp(&d, 0.5), None);
        // map: отражение меняет обход — приводится к часовой.
        let r = a.map(|v| pos2(-v.x, v.y)).expect("отражение");
        assert!((r.centroid() - pos2(-5.0, 5.0)).length() < 1e-5);
        assert!(r.contains(pos2(-1.0, 1.0)));
    }
}
