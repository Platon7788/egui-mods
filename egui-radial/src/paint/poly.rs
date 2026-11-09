//! Тесселятор выпуклых многоугольников веера (R-C2, спайк этапа 3 (в)):
//! заливка с растушёвкой **внутри** контура и только по выбранным рёбрам,
//! контур 1 px внутри формы и прогресс по периметру. Всё — в переданный меш
//! (меш пула рисования), без выделений.
//!
//! Растушёвка: внешний край полосы — само ребро (α = 0), внутренний — ребро,
//! сдвинутое внутрь на `feather` (α = 1); за форму не выходит ни одна
//! вершина. Части подложки рисуются с растушёвкой только по рёбрам на её
//! контуре, а вершины полосы у шва двух частей вычисляются из одних и тех
//! же входов одной формулой — побитово равны: шва нет.

use egui::epaint::tessellator::Path;
use egui::epaint::{ColorMode, Mesh, PathStroke};
use egui::{Color32, Pos2, StrokeKind, Vec2};

use crate::geom::{self, Poly};

/// Вершин у части не больше (буферы на стеке).
const MAX: usize = 32;

fn cross(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

/// Удвоенная ориентированная площадь.
fn area2(pts: &[Pos2]) -> f32 {
    let n = pts.len();
    (0..n)
        .map(|i| cross(pts[i].to_vec2(), pts[(i + 1) % n].to_vec2()))
        .sum()
}

/// Прямая ребра `a → b`, сдвинутая внутрь на `d` (`s` — знак площади
/// многоугольника): точка и направление.
fn offset_line(a: Pos2, b: Pos2, s: f32, d: f32) -> (Pos2, Vec2) {
    let e = (b - a).normalized();
    (a + Vec2::new(-e.y, e.x) * (s * d), e)
}

/// Пересечение прямых (параллельные — точка второй).
fn line_meet((a0, d0): (Pos2, Vec2), (a1, d1): (Pos2, Vec2)) -> Pos2 {
    let c = cross(d0, d1);
    if c.abs() < 1e-6 {
        a1
    } else {
        a0 + d0 * (cross(a1 - a0, d1) / c)
    }
}

/// Расстояние от точки до отрезка.
fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let e = b - a;
    let t = if e.length_sq() > 0.0 {
        ((p - a).dot(e) / e.length_sq()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p - (a + e * t)).length()
}

/// Ребро `bit` в маске.
fn on(mask: u32, i: usize) -> bool {
    i < 32 && mask & (1 << i) != 0
}

/// Внутренний многоугольник: рёбра маски сдвинуты внутрь на `f`, остальные
/// на месте; вершина — пересечение соседних прямых.
fn inner_poly(pts: &[Pos2], mask: u32, f: f32, out: &mut [Pos2; MAX]) {
    let n = pts.len();
    let s = area2(pts).signum();
    for i in 0..n {
        let ip = (i + n - 1) % n;
        let (p0, p1, p2) = (pts[ip], pts[i], pts[(i + 1) % n]);
        let d0 = if on(mask, ip) { f } else { 0.0 };
        let d1 = if on(mask, i) { f } else { 0.0 };
        out[i] = line_meet(offset_line(p0, p1, s, d0), offset_line(p1, p2, s, d1));
    }
}

/// Сплошной внутренний многоугольник `q` веером и полоса растушёвки у
/// каждого ребра маски (внешний край — само ребро, α = 0).
fn emit(mesh: &mut Mesh, pts: &[Pos2], q: &[Pos2], mask: u32, color: Color32) {
    let n = pts.len();
    if n < 3 || color.a() == 0 || q.iter().chain(pts).any(|p| !p.is_finite()) {
        return;
    }
    let base = mesh.vertices.len() as u32;
    for &v in &q[..n] {
        mesh.colored_vertex(v, color);
    }
    for i in 1..n as u32 - 1 {
        mesh.add_triangle(base, base + i, base + i + 1);
    }
    for i in 0..n {
        if !on(mask, i) {
            continue;
        }
        let j = (i + 1) % n;
        let b = mesh.vertices.len() as u32;
        mesh.colored_vertex(pts[i], Color32::TRANSPARENT);
        mesh.colored_vertex(pts[j], Color32::TRANSPARENT);
        mesh.add_triangle(b, b + 1, base + j as u32);
        mesh.add_triangle(b, base + j as u32, base + i as u32);
    }
}

/// Допуск осевого ребра: разница координат концов, pt.
const AXIS_TOL: f32 = 0.02;

/// Привязка осевых рёбер формы к сетке физических пикселей шага `g` (в pt):
/// у вертикального ребра `x` обоих концов, у горизонтального `y` округляются
/// до кратного `g` (общее значение — среднее концов, поэтому не зависит от
/// направления обхода). Вершина смещается не больше чем на `g / 2` по оси;
/// остальные рёбра остаются прямыми между сдвинутыми вершинами. Форма,
/// которую привязка вывернула или сплющила вдвое, — без привязки.
fn snap_to_grid<'a>(pts: &'a [Pos2], g: f32, buf: &'a mut [Pos2; MAX]) -> &'a [Pos2] {
    let n = pts.len();
    if n > MAX || !(g > 0.0 && g.is_finite()) {
        return pts;
    }
    buf[..n].copy_from_slice(pts);
    let snap = |c: f32| (c / g).round() * g;
    for i in 0..n {
        let j = (i + 1) % n;
        let (a, b) = (pts[i], pts[j]);
        if (a.x - b.x).abs() < AXIS_TOL {
            let x = snap(0.5 * (a.x + b.x));
            buf[i].x = x;
            buf[j].x = x;
        }
        if (a.y - b.y).abs() < AXIS_TOL {
            let y = snap(0.5 * (a.y + b.y));
            buf[i].y = y;
            buf[j].y = y;
        }
    }
    let (before, after) = (area2(pts), area2(&buf[..n]));
    if !after.is_finite() || after * before <= 0.0 || after.abs() < 0.5 * before.abs() {
        return pts;
    }
    &buf[..n]
}

/// Контур подложки `pts` с осевыми рёбрами на сетке физических пикселей шага
/// `g` (как у [`outline_inside`]): части, чьи вершины берутся из этого
/// контура, заливаются ровно до линии контура, без полупикселя между ними.
pub(crate) fn snap_contour<'a>(pts: &'a [Pos2], g: f32, buf: &'a mut [Pos2; MAX]) -> &'a [Pos2] {
    snap_to_grid(pts, g, buf)
}

/// Выпуклый многоугольник `pts` цветом `color` в меш: растушёвка шириной
/// `feather` внутри формы у рёбер маски `aa_edges` (бит `i` — ребро `pts[i] →
/// pts[i+1]`), остальные рёбра — без растушёвки (шов с соседней частью).
pub(crate) fn fill_convex(
    mesh: &mut Mesh,
    pts: &[Pos2],
    color: Color32,
    feather: f32,
    aa_edges: u32,
) {
    if !(3..=MAX).contains(&pts.len()) || !(feather.is_finite() && feather >= 0.0) {
        return;
    }
    // Осевые рёбра — на сетку пикселей (`feather` — один физический пиксель),
    // как и у контура: заливка и линия не расходятся.
    let mut sb = [Pos2::ZERO; MAX];
    let pts = snap_to_grid(pts, feather, &mut sb);
    let mut q = [Pos2::ZERO; MAX];
    inner_poly(pts, aa_edges, feather, &mut q);
    emit(mesh, pts, &q[..pts.len()], aa_edges, color);
}

/// Выпуклая часть `part` подложки с контуром `contour` (R-C2): растушёвка —
/// только у рёбер, лежащих на контуре; вершины полосы — общие с соседними
/// частями (вершина контура — пересечение его сдвинутых рёбер; точка шва на
/// ребре контура — пересечение сдвинутого ребра с прямой шва).
pub(crate) fn fill_part(
    mesh: &mut Mesh,
    part: &[Pos2],
    contour: &[Pos2],
    color: Color32,
    feather: f32,
) {
    let (n, k) = (part.len(), contour.len());
    if !(3..=MAX).contains(&n) || k < 3 || !(feather.is_finite() && feather >= 0.0) {
        return;
    }
    let s = area2(contour).signum();
    // Ребро части на контуре: обе вершины на одном ребре контура.
    let edge_of = |p: Pos2| {
        // Расстояние до каждого ребра — один раз (не по два на сравнение).
        let mut best = (f32::INFINITY, 0);
        for e in 0..k {
            let dist = seg_dist(p, contour[e], contour[(e + 1) % k]);
            if dist < best.0 {
                best = (dist, e);
            }
        }
        best.1
    };
    let mut mask = 0u32;
    for i in 0..n {
        let (a, b) = (part[i], part[(i + 1) % n]);
        let e = edge_of(a.lerp(b, 0.5));
        let (c0, c1) = (contour[e], contour[(e + 1) % k]);
        if seg_dist(a, c0, c1) < 1e-2 && seg_dist(b, c0, c1) < 1e-2 && (b - a).length() > 1e-4 {
            mask |= 1 << i;
        }
    }
    let mut q = [Pos2::ZERO; MAX];
    for i in 0..n {
        let ip = (i + n - 1) % n;
        let v = part[i];
        let (pa, na) = (on(mask, ip), on(mask, i));
        q[i] = if !pa && !na {
            v
        } else if let Some(j) = contour.iter().position(|&w| (w - v).length_sq() < 1e-6) {
            let (cp, cn) = (contour[(j + k - 1) % k], contour[(j + 1) % k]);
            let w = contour[j];
            line_meet(
                offset_line(cp, w, s, feather),
                offset_line(w, cn, s, feather),
            )
        } else if pa && na {
            line_meet(
                offset_line(part[ip], v, s, feather),
                offset_line(v, part[(i + 1) % n], s, feather),
            )
        } else {
            // Шов: прямая соседнего ребра части с каноническим направлением
            // (у соседней части то же ребро в обратном обходе).
            let other = if pa { part[(i + 1) % n] } else { part[ip] };
            let mut d = (other - v).normalized();
            if d.x < 0.0 || (d.x == 0.0 && d.y < 0.0) {
                d = -d;
            }
            let e = edge_of(v);
            line_meet(
                offset_line(contour[e], contour[(e + 1) % k], s, feather),
                (v, d),
            )
        };
    }
    emit(mesh, part, &q[..n], mask, color);
}

/// Четырёхугольник `p` с двумя боковыми сторонами (не параллельной парой
/// хорд — сектор и плитка колеса) сдвинутыми внутрь на `d`: зазор между
/// соседями по лучам постоянен, хорды остаются на месте. Не четырёхугольник,
/// вырождение или не конечное `d` — `None`.
pub(crate) fn inset_sides(p: &Poly, d: f32) -> Option<Poly> {
    let pts = p.points();
    if pts.len() != 4 || !d.is_finite() {
        return None;
    }
    let dir = |i: usize| (pts[(i + 1) % 4] - pts[i]).normalized();
    let par = |i: usize| cross(dir(i), dir((i + 2) % 4)).abs();
    // Хорды — пара ближе к параллельной; боковые — другая.
    let sides: u32 = if par(0) <= par(1) { 0b1010 } else { 0b0101 };
    let mut q = [Pos2::ZERO; MAX];
    inner_poly(pts, sides, d.max(0.0), &mut q);
    if q[..4].iter().any(|v| !v.is_finite()) {
        return None;
    }
    Poly::new(&q[..4])
}

/// Контур ширины `width` цвета `color` целиком внутри выпуклой формы `pts`.
///
/// `feather` — один физический пиксель (`1 / ppp`). Осевые рёбра формы
/// привязаны к сетке пикселей ([`snap_to_grid`]), ширина округлена до целых
/// пикселей (не меньше одного, `n`), кольца — на расстояниях от края (α):
/// 0 (0), `0,5` px (1), `n − 0,5` px (1), `n + 0,5` px (0). В центрах
/// пикселей у осевого ребра α = 1 для первых `n` рядов и 0 для следующего:
/// линия ровно в `n` пикселей без полутонов; у скошенных рёбер спад
/// шириной в пиксель. Без `feather` (0) — прежняя полоса: края без привязки.
pub(crate) fn outline_inside(
    mesh: &mut Mesh,
    pts: &[Pos2],
    width: f32,
    color: Color32,
    feather: f32,
) {
    let n = pts.len();
    if !(3..=MAX).contains(&n) || color.a() == 0 || !(width > 0.0 && width.is_finite()) {
        return;
    }
    let f = if feather.is_finite() {
        feather.max(0.0)
    } else {
        0.0
    };
    let mut sb = [Pos2::ZERO; MAX];
    let pts = snap_to_grid(pts, f, &mut sb);
    let (d1, d2, d3) = if f > 0.0 {
        let px = ((width / f + 0.499).floor().max(1.0)) * f;
        let d2 = (px - 0.5 * f).max(0.5 * f);
        (0.5 * f, d2, d2 + f)
    } else {
        (0.0, width, width)
    };
    let all = u32::MAX;
    let (mut r1, mut r2, mut r3) = ([Pos2::ZERO; MAX], [Pos2::ZERO; MAX], [Pos2::ZERO; MAX]);
    inner_poly(pts, all, d1, &mut r1);
    inner_poly(pts, all, d2, &mut r2);
    inner_poly(pts, all, d3, &mut r3);
    if [&r1, &r2, &r3]
        .iter()
        .any(|r| r[..n].iter().any(|p| !p.is_finite()))
    {
        return;
    }
    // Слишком узкая форма — без контура (кольца вывернулись бы).
    if area2(&r3[..n]) * area2(pts) <= 0.0 {
        return;
    }
    let base = mesh.vertices.len() as u32;
    let t = Color32::TRANSPARENT;
    for (ring, c) in [
        (pts, t),
        (&r1[..n], color),
        (&r2[..n], color),
        (&r3[..n], t),
    ] {
        for &p in ring {
            mesh.colored_vertex(p, c);
        }
    }
    let n32 = n as u32;
    for ring in 0..3u32 {
        for i in 0..n32 {
            let j = (i + 1) % n32;
            let (a, b) = (base + ring * n32 + i, base + ring * n32 + j);
            let (c, d) = (a + n32, b + n32);
            mesh.add_triangle(a, b, d);
            mesh.add_triangle(a, d, c);
        }
    }
}

/// Отступ средней линии полосы прогресса от края формы: контур 1 + зазор
/// 0,75 + полполосы 1 (как у сот и скошенных чипов, B1).
pub(crate) const PROGRESS_INSET: f32 = 2.75;
/// Ширина полосы прогресса, pt.
pub(crate) const PROGRESS_W: f32 = 2.0;

/// Прогресс `t` (`0..=1`) по периметру формы `poly` (средняя линия — на
/// [`PROGRESS_INSET`] внутри): от середины ребра `start` по часовой стрелке,
/// концы прямые; 100 % — замкнутый контур без шва.
pub(crate) fn perimeter_progress(
    path: &mut Path,
    mesh: &mut Mesh,
    poly: &Poly,
    start: usize,
    t: f32,
    width: f32,
    color: Color32,
    feather: f32,
) {
    let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    if t <= 0.0 || color.a() == 0 {
        return;
    }
    let Some(ring) = geom::poly_inset(poly, PROGRESS_INSET) else {
        return;
    };
    let pts = ring.points();
    let n = pts.len();
    let stroke = PathStroke {
        width,
        color: ColorMode::Solid(color),
        kind: StrokeKind::Middle,
    };
    path.clear();
    if t >= 1.0 - 1e-4 {
        path.add_line_loop(pts);
        path.stroke_closed(feather, &stroke, mesh);
        return;
    }
    let st = start % n;
    let s0: f32 = (0..st).map(|i| (pts[i + 1] - pts[i]).length()).sum::<f32>()
        + 0.5 * (pts[(st + 1) % n] - pts[st]).length();
    let mut buf = [Pos2::ZERO; geom::POLY_MAX + 2];
    let k = geom::arc_points(pts, s0, t * geom::perimeter(pts), &mut buf);
    if k < 2 {
        return;
    }
    path.add_open_points(&buf[..k]);
    path.stroke_open(feather, &stroke, mesh);
}

/// Ребро формы `poly`, ближайшее к точке `hub` (по середине ребра) —
/// внутренняя хорда ребёнка-четырёхугольника.
pub(crate) fn inner_edge(poly: &Poly, hub: Pos2) -> usize {
    let pts = poly.points();
    let n = pts.len();
    (0..n)
        .min_by(|&a, &b| {
            let m = |i: usize| (pts[i].lerp(pts[(i + 1) % n], 0.5) - hub).length_sq();
            m(a).total_cmp(&m(b))
        })
        .unwrap_or(0)
}

/// Шкала индикатора `t` (`0..=1`) вдоль ребра `edge` формы `poly` (макет v7:
/// `gtr`/`gfl` по внутренней хорде ребёнка): средняя линия — на
/// [`PROGRESS_INSET`] внутри формы, концы — в углах той же сжатой формы, что
/// и у прогресса по периметру; дорожка `track` во всю длину, заполнение
/// `fill` — от конца ребра к началу, концы прямые. Обход формы по часовой у
/// внутренней хорды идёт против часовой вокруг хаба, поэтому заполнение
/// растёт по часовой вокруг хаба — от луча `b0` к `b1`, как `gfl` макета.
#[allow(clippy::too_many_arguments)]
pub(crate) fn edge_gauge(
    path: &mut Path,
    mesh: &mut Mesh,
    poly: &Poly,
    edge: usize,
    t: f32,
    width: f32,
    (track, fill): (Color32, Color32),
    feather: f32,
) {
    let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    let Some(ring) = geom::poly_inset(poly, PROGRESS_INSET) else {
        return;
    };
    let pts = ring.points();
    let n = pts.len();
    let (a, b) = (pts[(edge + 1) % n], pts[edge % n]);
    // NaN длины — тоже выход (сравнение с NaN ложно в обе стороны).
    let long = |v: Vec2| v.length().partial_cmp(&1e-3) == Some(std::cmp::Ordering::Greater);
    if !long(b - a) {
        return;
    }
    let mut seg = |to: Pos2, color: Color32| {
        if color.a() == 0 || !long(to - a) {
            return;
        }
        let stroke = PathStroke {
            width,
            color: ColorMode::Solid(color),
            kind: StrokeKind::Middle,
        };
        path.clear();
        path.add_open_points(&[a, to]);
        path.stroke_open(feather, &stroke, mesh);
    };
    seg(b, track);
    if t > 0.0 {
        seg(a.lerp(b, t), fill);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn quad() -> [Pos2; 4] {
        [
            pos2(10.0, 10.0),
            pos2(60.0, 12.0),
            pos2(55.0, 50.0),
            pos2(14.0, 44.0),
        ]
    }

    fn inside(pts: &[Pos2], p: Pos2) -> bool {
        let s = area2(pts).signum();
        let n = pts.len();
        (0..n).all(|i| s * cross(pts[(i + 1) % n] - pts[i], p - pts[i]) >= -1e-3)
    }

    /// Все вершины заливки, контура и прогресса — внутри формы; заливка
    /// без маски — без прозрачных вершин.
    #[test]
    fn everything_stays_inside() {
        let q = quad();
        let poly = Poly::new(&q).expect("форма");
        let pts = poly.points();
        let mut m = Mesh::default();
        fill_convex(&mut m, pts, Color32::RED, 1.0, u32::MAX);
        outline_inside(&mut m, pts, 1.0, Color32::GREEN, 1.0);
        let mut path = Path::default();
        perimeter_progress(&mut path, &mut m, &poly, 0, 0.6, 2.0, Color32::BLUE, 1.0);
        assert!(!m.vertices.is_empty());
        for v in &m.vertices {
            assert!(inside(pts, v.pos), "{:?}", v.pos);
        }
        let mut m = Mesh::default();
        fill_convex(&mut m, pts, Color32::RED, 1.0, 0);
        assert!(m.vertices.iter().all(|v| v.color == Color32::RED));
        // Мусор — ничего, без паники.
        let mut m = Mesh::default();
        fill_convex(
            &mut m,
            &[pos2(f32::NAN, 0.0); 4],
            Color32::RED,
            1.0,
            u32::MAX,
        );
        outline_inside(&mut m, &q, f32::NAN, Color32::RED, 1.0);
        fill_convex(&mut m, &q[..2], Color32::RED, 1.0, u32::MAX);
        assert!(m.vertices.is_empty());
    }

    /// Шкала индикатора по ребру: внутри формы, у выбранного ребра (полоса
    /// не дальше отступа и полуширины с растушёвкой), заполнение — доля `t`
    /// длины от начала ребра; мусор и вырожденные формы — без паники и без
    /// не конечных вершин.
    #[test]
    fn edge_gauge_stays_on_edge() {
        let q = quad();
        let poly = Poly::new(&q).expect("форма");
        let pts = poly.points();
        let hub = pos2(12.0, 80.0);
        let e = inner_edge(&poly, hub);
        assert_eq!(e, 2, "ребро 2 → 3 — ближе всех к точке снизу");
        let (a, b) = (pts[e], pts[(e + 1) % 4]);
        let line_d = |p: Pos2| {
            let ab = b - a;
            cross(ab, p - a).abs() / ab.length()
        };
        let mut path = Path::default();
        let mut m = Mesh::default();
        let cols = (Color32::GRAY, Color32::BLUE);
        edge_gauge(&mut path, &mut m, &poly, e, 0.5, PROGRESS_W, cols, 1.0);
        assert!(!m.vertices.is_empty());
        for v in &m.vertices {
            assert!(inside(pts, v.pos), "{:?}", v.pos);
            let d = line_d(v.pos);
            assert!(d <= PROGRESS_INSET + 0.5 * PROGRESS_W + 1.0 + 1e-3, "{d}");
        }
        // Заполнение — половина длины сжатого ребра, от его конца.
        let ring = geom::poly_inset(&poly, PROGRESS_INSET).expect("кольцо");
        let (ra, rb) = (ring.points()[e], ring.points()[(e + 1) % 4]);
        let blue: Vec<Pos2> = m
            .vertices
            .iter()
            .filter(|v| v.color == Color32::BLUE)
            .map(|v| v.pos)
            .collect();
        let along = |p: Pos2| (p - rb).dot((ra - rb).normalized());
        let far = blue.iter().map(|&p| along(p)).fold(f32::MIN, f32::max);
        let near = blue.iter().map(|&p| along(p)).fold(f32::MAX, f32::min);
        assert!(near > -1.5, "от конца ребра: {near}");
        let half = 0.5 * (rb - ra).length();
        assert!((far - half).abs() < 1.5, "{far} против {half}");
        // 0 — только дорожка; мусор — ничего не конечного.
        let mut m = Mesh::default();
        edge_gauge(&mut path, &mut m, &poly, e, 0.0, PROGRESS_W, cols, 1.0);
        assert!(m.vertices.iter().all(|v| v.color != Color32::BLUE));
        for t in [f32::NAN, -1.0, 2.0] {
            let mut m = Mesh::default();
            edge_gauge(&mut path, &mut m, &poly, e, t, PROGRESS_W, cols, 1.0);
            assert!(m.vertices.iter().all(|v| v.pos.is_finite()));
        }
        let tiny = geom::octagon(pos2(5.0, 5.0), 1e-6, 22.5);
        let mut m = Mesh::default();
        edge_gauge(&mut path, &mut m, &tiny, 0, 0.5, PROGRESS_W, cols, 1.0);
        assert!(m.vertices.iter().all(|v| v.pos.is_finite()));
    }

    /// Две части, делящие прямоугольник швом: у шва растушёвки нет, вершины
    /// полосы на шве у обеих частей побитово равны.
    /// Прогресс на исчезающе малой форме (вылет ячейки из точки, малый
    /// масштаб) и на форме, почти съеденной отступом дорожки: ни одной не
    /// конечной вершины (страж к `arc` — там стресс 10⁶ кадров нашёл NaN от
    /// совпавших точек пути).
    #[test]
    fn progress_on_collapsed_form_is_finite() {
        let mut path = Path::default();
        let c = pos2(727.6, 384.7);
        let mut forms = Vec::new();
        for i in 0..400 {
            let side = 1e-7_f32 * 1.06_f32.powi(i);
            forms.push(Poly::new(&[
                c,
                c + egui::vec2(side, 0.0),
                c + egui::vec2(side, side),
                c + egui::vec2(0.0, side),
            ]));
            forms.push(Poly::new(&[
                c,
                c + egui::vec2(side, 0.1 * side),
                c + egui::vec2(0.8 * side, 0.7 * side),
                c + egui::vec2(0.1 * side, 0.6 * side),
            ]));
            forms.push(Some(geom::octagon(c, side, 22.5)));
        }
        for poly in forms.into_iter().flatten() {
            for (start, t) in [(0, 0.42), (1, 0.9), (2, 1.0), (3, 0.01), (0, 0.999)] {
                let mut m = Mesh::default();
                perimeter_progress(
                    &mut path,
                    &mut m,
                    &poly,
                    start,
                    t,
                    PROGRESS_W,
                    Color32::RED,
                    1.0,
                );
                for v in &m.vertices {
                    assert!(v.pos.is_finite(), "{poly:?} t {t}: {:?}", v.pos);
                }
            }
        }
    }

    #[test]
    fn parts_share_seam_vertices() {
        let contour = [
            pos2(0.0, 0.0),
            pos2(40.0, 0.0),
            pos2(40.0, 20.0),
            pos2(0.0, 20.0),
        ];
        let a = [
            pos2(0.0, 0.0),
            pos2(17.3, 0.0),
            pos2(23.1, 20.0),
            pos2(0.0, 20.0),
        ];
        let b = [
            pos2(17.3, 0.0),
            pos2(40.0, 0.0),
            pos2(40.0, 20.0),
            pos2(23.1, 20.0),
        ];
        let (mut ma, mut mb) = (Mesh::default(), Mesh::default());
        fill_part(&mut ma, &a, &contour, Color32::RED, 1.0);
        fill_part(&mut mb, &b, &contour, Color32::RED, 1.0);
        let solid = |m: &Mesh| -> Vec<Pos2> {
            m.vertices
                .iter()
                .filter(|v| v.color == Color32::RED)
                .map(|v| v.pos)
                .collect()
        };
        let (sa, sb) = (solid(&ma), solid(&mb));
        let shared = sa.iter().filter(|p| sb.contains(p)).count();
        assert_eq!(shared, 2, "{sa:?} {sb:?}");
        // Шов не растушёван: прозрачных вершин на шве нет.
        for m in [&ma, &mb] {
            for v in m
                .vertices
                .iter()
                .filter(|v| v.color == Color32::TRANSPARENT)
            {
                assert!(
                    seg_dist(v.pos, pos2(17.3, 0.0), pos2(23.1, 20.0)) > 1e-3
                        || v.pos.y == 0.0
                        || v.pos.y == 20.0
                );
            }
        }
    }

    /// α вдоль оси по вершинам одного угла колец контура (4 кольца по `n`
    /// вершин): кусочно-линейно между кольцами, как интерполирует растр.
    fn alpha_at(rings: &[(f32, f32)], x: f32) -> f32 {
        if x <= rings[0].0 {
            return rings[0].1;
        }
        for w in rings.windows(2) {
            if x <= w[1].0 {
                let t = if w[1].0 > w[0].0 {
                    (x - w[0].0) / (w[1].0 - w[0].0)
                } else {
                    1.0
                };
                return w[0].1 + t * (w[1].1 - w[0].1);
            }
        }
        rings[3].1
    }

    fn on_grid(c: f32, ppp: f32) -> bool {
        let v = c * ppp;
        (v - v.round()).abs() < 2e-3
    }

    /// Осевой прямоугольник вне сетки: при любом `ppp` рёбра колец лежат на
    /// пикселях, в центрах пикселей у края — целые `n` рядов с α = 1 и затем
    /// 0 (никаких полутонов), смещение края от исходного — не больше
    /// полпикселя по оси.
    #[test]
    fn axis_outline_lands_on_pixel_grid() {
        let rect = [
            pos2(10.3, 20.7),
            pos2(70.1, 20.7),
            pos2(70.1, 50.9),
            pos2(10.3, 50.9),
        ];
        // Ширина контура 1 pt в целых физических пикселях — явной таблицей (не
        // той же формулой, что в коде): при 1,5 — 1 px (0,67 pt, тоньше 1 pt),
        // при 2,5 — 2 px; при 1 и 2 — ровно 1 pt.
        for (ppp, n_px) in [(1.0_f32, 1_usize), (1.25, 1), (1.5, 1), (2.0, 2), (2.5, 2)] {
            let px = 1.0 / ppp;
            let mut m = Mesh::default();
            outline_inside(&mut m, &rect, 1.0, Color32::GREEN, px);
            assert_eq!(m.vertices.len(), 16);
            // Левое ребро: вершина 0 каждого кольца; верхнее: тоже.
            let ring = |axis: usize| -> Vec<(f32, f32)> {
                (0..4)
                    .map(|r| {
                        let v = m.vertices[r * 4];
                        let c = if axis == 0 { v.pos.x } else { v.pos.y };
                        (c, f32::from(v.color.a()) / 255.0)
                    })
                    .collect()
            };
            for axis in 0..2 {
                let r = ring(axis);
                let orig = if axis == 0 { rect[0].x } else { rect[0].y };
                assert!(on_grid(r[0].0, ppp), "ppp {ppp}: край {}", r[0].0);
                assert!(
                    (r[0].0 - orig).abs() <= 0.5 * px + 1e-4,
                    "ppp {ppp}: край сдвинут {} → {}",
                    orig,
                    r[0].0
                );
                for k in 0..n_px + 2 {
                    let centre = r[0].0 + (k as f32 + 0.5) * px;
                    let a = alpha_at(&r, centre);
                    let want = if k < n_px { 1.0 } else { 0.0 };
                    assert!(
                        (a - want).abs() < 2e-2,
                        "ppp {ppp} ось {axis}: ряд {k} α {a}, ждали {want}"
                    );
                }
            }
            // Противоположные рёбра: тоже на сетке.
            for (i, axis) in [(2usize, 0usize), (2, 1)] {
                let v = m.vertices[i].pos;
                assert!(on_grid(if axis == 0 { v.x } else { v.y }, ppp), "ppp {ppp}");
            }
            // Заливка по той же привязке: край на сетке.
            let mut f = Mesh::default();
            fill_convex(&mut f, &rect, Color32::RED, px, u32::MAX);
            let tr = f.vertices.iter().filter(|v| v.color.a() == 0);
            for v in tr {
                assert!(on_grid(v.pos.x, ppp) && on_grid(v.pos.y, ppp), "{v:?}");
            }
        }
    }

    /// Скошенные рёбра привязка не трогает; у формы с осевыми и косыми
    /// рёбрами (восьмиугольник) вершины сдвинуты не больше чем на полпикселя
    /// по оси, форма остаётся выпуклой.
    #[test]
    fn snap_keeps_slanted_and_bounds_shift() {
        let q = quad();
        let mut b = [Pos2::ZERO; MAX];
        assert_eq!(snap_to_grid(&q, 0.8, &mut b), &q[..]);
        let oct = geom::octagon(pos2(101.37, 77.21), 26.0, 22.5);
        for ppp in [1.0_f32, 1.25, 1.5, 2.0] {
            let g = 1.0 / ppp;
            let mut b = [Pos2::ZERO; MAX];
            let sn = snap_to_grid(oct.points(), g, &mut b);
            let mut onaxis = 0;
            for (a, s) in oct.points().iter().zip(sn) {
                assert!((a.x - s.x).abs() <= 0.5 * g + 1e-4 && (a.y - s.y).abs() <= 0.5 * g + 1e-4);
                if on_grid(s.x, ppp) || on_grid(s.y, ppp) {
                    onaxis += 1;
                }
            }
            assert!(onaxis >= 4, "ppp {ppp}");
            assert!(area2(sn) * area2(oct.points()) > 0.0);
        }
    }

    /// Шов подложки при дробном `ppp` (1,25 / 1,5): части настоящим
    /// `fill_part` на косом контуре; вершины сплошных многоугольников у шва
    /// побитово равны, а плотные (α = 1) треугольники двух частей покрывают
    /// каждую точку шва глубже `feather` от контура — щели нет.
    #[test]
    fn plate_seam_has_no_gap_at_fractional_ppp() {
        let contour = [
            pos2(3.3, 2.1),
            pos2(143.7, 9.9),
            pos2(131.2, 91.4),
            pos2(14.8, 77.6),
        ];
        // Шов — отрезок между серединами двух противоположных рёбер.
        let (s0, s1) = (
            contour[0].lerp(contour[1], 0.37),
            contour[3].lerp(contour[2], 0.61),
        );
        let a = [contour[0], s0, s1, contour[3]];
        let b = [s0, contour[1], contour[2], s1];
        for ppp in [1.0_f32, 1.25, 1.5, 2.0] {
            let f = 1.0 / ppp;
            let (mut ma, mut mb) = (Mesh::default(), Mesh::default());
            fill_part(&mut ma, &a, &contour, Color32::RED, f);
            fill_part(&mut mb, &b, &contour, Color32::RED, f);
            let solid = |m: &Mesh| -> Vec<Pos2> {
                m.vertices
                    .iter()
                    .filter(|v| v.color == Color32::RED)
                    .map(|v| v.pos)
                    .collect()
            };
            let (sa, sb) = (solid(&ma), solid(&mb));
            assert_eq!(sa.iter().filter(|p| sb.contains(p)).count(), 2, "ppp {ppp}");
            // Покрытие: точка в плотном треугольнике (все вершины α = 1).
            let covered = |p: Pos2| {
                [&ma, &mb].iter().any(|m| {
                    m.indices.chunks(3).any(|t| {
                        let v = [0, 1, 2].map(|i| m.vertices[t[i] as usize]);
                        v.iter().all(|x| x.color == Color32::RED) && tri_has(&v.map(|x| x.pos), p)
                    })
                })
            };
            for i in 1..40 {
                let p = s0.lerp(s1, i as f32 / 40.0);
                if to_contour(&contour, p) > f + 1e-3 {
                    assert!(covered(p), "ppp {ppp}: щель у шва в {p:?}");
                }
            }
        }
    }

    /// Подложка колеса (§9.5, п. 11) при дробном `ppp`: части — настоящая
    /// раскладка (`arrange::wheel::wheel_plate`: восемь мест без плиток,
    /// ступень под семью плитками с разными лицами, три места и клин над
    /// пустыми позициями) настоящим `fill_part`; у каждого шва (центр —
    /// вершина контура) плотные треугольники частей покрывают шов глубже
    /// `feather` от контура — щели нет; вершины частей на швах побитово общие
    /// (`wheel_plate` отдаёт их из контура и центра).
    #[test]
    fn wheel_plate_seams_have_no_gap_at_fractional_ppp() {
        use crate::arrange::wheel::{WheelDims, wheel_plate};
        let c = pos2(401.37, 299.61);
        for (k, count, tiles) in [
            (1.0_f32, 8, None),
            (1.0, 8, Some((1, 7))),
            (0.7, 3, Some((2, 7))),
            (0.45, 5, Some((0, 4))),
        ] {
            let d = WheelDims::new(k);
            let mut outline = None;
            let mut parts = Vec::new();
            wheel_plate(&d, c, count, tiles, &mut outline, &mut |q| parts.push(q));
            let contour = outline.expect("контур");
            let contour = contour.points();
            for ppp in [1.0_f32, 1.25, 1.5, 2.0] {
                let f = 1.0 / ppp;
                let meshes: Vec<Mesh> = parts
                    .iter()
                    .map(|p| {
                        let mut m = Mesh::default();
                        fill_part(&mut m, p.points(), contour, Color32::RED, f);
                        m
                    })
                    .collect();
                let covered = |p: Pos2| {
                    meshes.iter().any(|m| {
                        m.indices.chunks(3).any(|t| {
                            let v = [0, 1, 2].map(|i| m.vertices[t[i] as usize]);
                            v.iter().all(|x| x.color == Color32::RED)
                                && tri_has(&v.map(|x| x.pos), p)
                        })
                    })
                };
                for part in &parts {
                    for &v in part.points().iter().filter(|&&v| v != c) {
                        for i in 1..16 {
                            let p = c.lerp(v, i as f32 / 16.0);
                            if to_contour(contour, p) > f + 1e-3 {
                                assert!(
                                    covered(p),
                                    "k {k} count {count} {tiles:?} ppp {ppp}: щель у шва в {p:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    fn tri_has(t: &[Pos2; 3], p: Pos2) -> bool {
        let s = cross(t[1] - t[0], t[2] - t[0]).signum();
        (0..3).all(|i| s * cross(t[(i + 1) % 3] - t[i], p - t[i]) >= -1e-4)
    }

    fn to_contour(c: &[Pos2], p: Pos2) -> f32 {
        (0..c.len())
            .map(|i| seg_dist(p, c[i], c[(i + 1) % c.len()]))
            .fold(f32::INFINITY, f32::min)
    }
}
