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
        (0..k)
            .min_by(|&a, &b| {
                seg_dist(p, contour[a], contour[(a + 1) % k]).total_cmp(&seg_dist(
                    p,
                    contour[b],
                    contour[(b + 1) % k],
                ))
            })
            .unwrap_or(0)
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

/// Контур ширины `width` цвета `color` целиком внутри выпуклой формы `pts`:
/// внешний край растушёвки — край формы (α = 0), полоса — `width` внутри.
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
    let all = u32::MAX;
    let (mut r1, mut r2, mut r3) = ([Pos2::ZERO; MAX], [Pos2::ZERO; MAX], [Pos2::ZERO; MAX]);
    // Кольца: край (α 0), `f` (α 1), `width` (α 1), `width + f` (α 0); при
    // `width ≤ f` средние кольца сливаются.
    let solid = width.max(f);
    inner_poly(pts, all, f, &mut r1);
    inner_poly(pts, all, solid, &mut r2);
    inner_poly(pts, all, solid + f, &mut r3);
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
#[expect(clippy::too_many_arguments, reason = "плоские параметры рисования")]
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
}
