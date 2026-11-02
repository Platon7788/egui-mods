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
pub(crate) enum Shape {
    /// Круг.
    Circle { c: Pos2, r: f32 },
    /// Шестигранник «острием вверх»; `s` - радиус описанной окружности
    /// (плитка - вся клетка; рисуемый шестигранник меньше, это забота рисования).
    Hex { c: Pos2, s: f32 },
    /// Кольцевой сектор: радиусы `r0..=r1`, углы `a0..=a1` градусов
    /// (от `a0` до `a1` в сторону возрастания угла; `a1 < a0` — дуга через
    /// 360, `a1 - a0 >= 360` — полное кольцо).
    #[cfg_attr(not(test), expect(dead_code, reason = "колесо — этап 4"))]
    Sector {
        c: Pos2,
        r0: f32,
        r1: f32,
        a0: f32,
        a1: f32,
    },
    /// Скруглённый прямоугольник (чип); радиус зажимается половиной меньшей стороны.
    Pill { rect: Rect, r: f32 },
    /// Скошенная пилюля (чип сот, волна 5): прямоугольник `rect`, у которого
    /// четыре угла срезаны прямыми — катет `cut.x` по горизонтали и `cut.y`
    /// по вертикали (зажимаются половинами сторон, мусор → 0). Выпуклый
    /// восьмиугольник [`chamfer_pts`]; стороны слева и справа — вертикальные.
    Chamfer { rect: Rect, cut: Vec2 },
}

impl Shape {
    /// Точка внутри формы (граница включена).
    #[must_use]
    pub(crate) fn contains(&self, p: Pos2) -> bool {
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
            Self::Sector { c, r0, r1, a0, a1 } => {
                let d = p - c;
                let len = d.length();
                if len < r0 || len > r1 {
                    return false;
                }
                let raw = a1 - a0;
                if len == 0.0 || raw >= 360.0 {
                    return true;
                }
                // `a1 < a0` — дуга через 360: 300..20 = 80°.
                let span = raw.rem_euclid(360.0);
                let ang = d.y.atan2(d.x).to_degrees();
                (ang - a0).rem_euclid(360.0) <= span
            }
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
    pub(crate) fn bounds(&self) -> Rect {
        match *self {
            Self::Circle { c, r } => Rect::from_center_size(c, Vec2::splat(2.0 * r)),
            Self::Hex { c, s } => Rect::from_center_size(c, vec2(SQRT_3 * s, 2.0 * s)),
            Self::Sector { c, r1, .. } => Rect::from_center_size(c, Vec2::splat(2.0 * r1)),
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
    fn circle_sector_pill_contains_vs_oracle() {
        let c = pos2(1.0, 2.0);
        scan(Shape::Circle { c, r: 15.0 }, &|p| 15.0 - (p - c).length());

        // Сектор, включая переходы через 0/360, `a1 < a0` и дугу > 180°.
        for (a0, a1) in [
            (30.0_f32, 100.0),
            (-60.0, 20.0),
            (300.0, 400.0),
            (170.0, 190.0),
            (300.0, 20.0),
            (350.0, 10.0),
            (100.0, 30.0),
        ] {
            let (r0, r1) = (8.0, 24.0);
            let sh = Shape::Sector { c, r0, r1, a0, a1 };
            // Дуга считается явно, без rem_euclid.
            let span = if a1 >= a0 { a1 - a0 } else { a1 - a0 + 360.0 };
            let cross = |u: Vec2, v: Vec2| u.x * v.y - u.y * v.x;
            let e0 = vec2(a0.to_radians().cos(), a0.to_radians().sin());
            let e1 = vec2(a1.to_radians().cos(), a1.to_radians().sin());
            let inside = scan(sh, &|p| {
                let d = p - c;
                let len = d.length();
                let radial = (len - r0).min(r1 - len);
                // Внутри по углу — по векторным произведениям с лучами-краями:
                // d «после» e0 и «до» e1 (ось y вниз, угол растёт по часовой).
                let after0 = cross(e0, d) >= 0.0;
                let before1 = cross(d, e1) >= 0.0;
                let in_angle = if span <= 180.0 {
                    after0 && before1
                } else {
                    after0 || before1
                };
                // Расстояние до ближайшего луча-края (для допуска сетки).
                let to_ray = |e: Vec2| {
                    if d.dot(e) > 0.0 {
                        cross(e, d).abs()
                    } else {
                        len
                    }
                };
                let edge = to_ray(e0).min(to_ray(e1));
                if in_angle { radial.min(edge) } else { -edge }
            });
            // Площадь кольцевого сектора.
            let area = inside as f32 * STEP * STEP;
            let want = 0.5 * span.to_radians() * (r1 * r1 - r0 * r0);
            assert!(
                (area - want).abs() / want < 0.02,
                "{a0}..{a1}: {area} vs {want}"
            );
        }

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
}
