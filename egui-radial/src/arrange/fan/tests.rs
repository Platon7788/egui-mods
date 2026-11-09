//! Тесты раскладки веера (Task 4 плана этапов 3–4): углы и зеркала,
//! зазоры, покрытие хитов, подложка и её части, масштаб, дети, карточка,
//! бейдж, стрелки, вырожденные входы.

use egui::{Visuals, pos2};

use super::*;
use crate::arrange::{ChildrenStyle, Quadrant, scaled_style};
use crate::geom::Class;
use crate::style::RadialStyle;

const QS: [Quadrant; 4] = [
    Quadrant::TopLeft,
    Quadrant::TopRight,
    Quadrant::BottomLeft,
    Quadrant::BottomRight,
];
const C: Pos2 = pos2(500.0, 400.0);

fn style() -> RadialStyle {
    scaled_style(&RadialStyle::from_visuals(&Visuals::dark()), 480.0)
}

fn big() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0))
}

fn params(
    st: &RadialStyle,
    center: Pos2,
    k: f32,
    q: Quadrant,
    n: usize,
    bounds: Rect,
) -> Params<'_> {
    Params {
        center,
        diameter: 480.0 * k,
        style: st,
        collapsed: false,
        chip_bounds: bounds,
        list_bounds: bounds,
        pan: Vec2::ZERO,
        positions: &[],
        hub_class: false,
        chip_width: None,
        scale: k,
        quadrant: q,
        children: ChildrenStyle::default(),
        plate: true,
        wheel: crate::arrange::wheel::WheelGeom::default(),
        count: n,
    }
}

fn poly(s: &Shape) -> Poly {
    match *s {
        Shape::Poly(p) => p,
        ref other => panic!("ожидался многоугольник: {other:?}"),
    }
}

fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 {
        ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p - (a + ab * t)).length()
}

/// Расстояние от точки до замкнутой ломаной.
fn edge_dist(pts: &[Pos2], p: Pos2) -> f32 {
    (0..pts.len())
        .map(|i| seg_dist(p, pts[i], pts[(i + 1) % pts.len()]))
        .fold(f32::INFINITY, f32::min)
}

/// Расстояние между непересекающимися контурами: вершины до рёбер в обе
/// стороны.
fn poly_dist(a: &[Pos2], b: &[Pos2]) -> f32 {
    let ab = a
        .iter()
        .map(|&p| edge_dist(b, p))
        .fold(f32::INFINITY, f32::min);
    let ba = b
        .iter()
        .map(|&p| edge_dist(a, p))
        .fold(f32::INFINITY, f32::min);
    ab.min(ba)
}

/// Выпуклые многоугольники перекрываются глубже `tol` (разделяющие оси).
fn convex_overlap(a: &[Pos2], b: &[Pos2], tol: f32) -> bool {
    for p in [a, b] {
        for i in 0..p.len() {
            let e = p[(i + 1) % p.len()] - p[i];
            let nrm = vec2(-e.y, e.x).normalized();
            let proj = |q: &[Pos2]| {
                q.iter()
                    .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &v| {
                        let d = v.to_vec2().dot(nrm);
                        (lo.min(d), hi.max(d))
                    })
            };
            let ((a0, a1), (b0, b1)) = (proj(a), proj(b));
            if a1 <= b0 + tol || b1 <= a0 + tol {
                return false;
            }
        }
    }
    true
}

fn rect_pts(r: Rect) -> [Pos2; 4] {
    [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
}

fn finite(p: Pos2) -> bool {
    p.x.is_finite() && p.y.is_finite()
}

fn backdrop(arr: &FanArrangement, p: &Params<'_>) -> Backdrop {
    let mut b = Backdrop::default();
    arr.backdrop(p, &mut b);
    b
}

fn slots(arr: &FanArrangement, p: &Params<'_>) -> Vec<Slot> {
    let mut out = Vec::new();
    arr.layout(p.count, p, &mut out);
    out
}

/// Дети ячейки `i`: ширина имени `w(j)`, вид `kind(j)`.
fn kids(
    arr: &FanArrangement,
    p: &Params<'_>,
    i: usize,
    count: usize,
    w: &dyn Fn(usize) -> f32,
    kind: &dyn Fn(usize) -> ChildKind,
) -> (Vec<Shape>, ChildDeco) {
    let s = slots(arr, p);
    let c = ChildIn {
        slot: &s[i],
        slot_index: i,
        count,
        width: w,
        kind,
        style: p.style,
        bounds: p.chip_bounds,
    };
    let (mut out, mut deco) = (Vec::new(), ChildDeco::default());
    arr.children(&c, p, &mut out, &mut deco);
    assert_eq!(out.len(), count, "ровно c.count форм");
    (out, deco)
}

fn short(_: usize) -> f32 {
    20.0
}

fn action(_: usize) -> ChildKind {
    ChildKind::Action
}

const PLATES: FanArrangement = FanArrangement {
    children: FanChildren::Plates,
};
const ROW: FanArrangement = FanArrangement {
    children: FanChildren::Row,
};
const AUTO: FanArrangement = FanArrangement {
    children: FanChildren::Auto,
};

/// Квадрат веера в правом нижнем углу большой рамки (место для плашек).
fn corner_params(st: &RadialStyle, q: Quadrant, n: usize, k: f32) -> Params<'_> {
    let b = big();
    let side = k * FAN_BASE;
    let s = vec2(0.5 * side, 0.5 * side);
    let center = match q {
        Quadrant::TopLeft => b.min + s,
        Quadrant::TopRight => pos2(b.max.x - s.x, b.min.y + s.y),
        Quadrant::BottomLeft => pos2(b.min.x + s.x, b.max.y - s.y),
        Quadrant::BottomRight => b.max - s,
    };
    params(st, center, k, q, n, b)
}

// ---------------------------------------------------------------------------

#[test]
fn fan_corners_mirror_and_angles() {
    let st = style();
    for n in 3..=7 {
        let base = params(&st, C, 1.0, Quadrant::TopLeft, n, big());
        let fr0 = fan_frame(&base, n);
        for q in QS {
            let p = params(&st, C, 1.0, q, n, big());
            let s = slots(&PLATES, &p);
            assert_eq!(s.len(), n);
            let (lo, hi) = match q {
                Quadrant::TopLeft => (0.0, 90.0),
                Quadrant::TopRight => (90.0, 180.0),
                Quadrant::BottomLeft => (270.0, 360.0),
                Quadrant::BottomRight => (180.0, 270.0),
            };
            for sl in &s {
                assert!(sl.angle > lo && sl.angle < hi, "{q:?} n={n}: {}", sl.angle);
            }
            let fr = fan_frame(&p, n);
            let (sx, sy) = (fr.f.sx, fr.f.sy);
            let mirror = |v: Pos2| fr.hub() + (v - fr0.hub()) * vec2(sx, sy);
            let same = |a: &[Pos2], b: &[Pos2]| {
                a.len() == b.len()
                    && a.iter().all(|&v| {
                        let m = mirror(v);
                        b.iter().any(|&w| (w - m).length() < 1e-3)
                    })
            };
            let s0 = slots(&PLATES, &base);
            for i in 0..n {
                let c0 = cell_drawn(i, n, &fr0.d, &fr0.f).unwrap();
                let c1 = cell_drawn(i, n, &fr.d, &fr.f).unwrap();
                assert!(same(c0.points(), c1.points()), "{q:?} ячейка {i}");
                assert!(same(
                    poly(&s0[i].shape).points(),
                    poly(&s[i].shape).points()
                ));
            }
            let (b0, b1) = (backdrop(&PLATES, &base), backdrop(&PLATES, &p));
            assert!(same(
                b0.outline.unwrap().points(),
                b1.outline.unwrap().points()
            ));
            assert_eq!(b0.parts.len(), b1.parts.len());
            let (h0, h1) = (PLATES.decor(&base).hub, PLATES.decor(&p).hub);
            assert!(same(poly(&h0).points(), poly(&h1).points()));
            // Хаб в своём углу квадрата.
            let sq = fr.square;
            let corner = sq.center() - vec2(sx, sy) * (0.5 * sq.width());
            assert!((fr.hub() - corner).length() > 0.0);
            let dl = fr.f.to_local(corner);
            assert!((dl.x + fr.d.inset).abs() < 1e-3 && (dl.y + fr.d.inset).abs() < 1e-3);
        }
    }
}

#[test]
fn fan_cells_gap_constant_and_no_overlap() {
    let st = style();
    // `k` — масштаб макета (сторона квадрата — `fan_extent(k)`); 0,3 — ниже
    // наименьшего, равномерное ужатие.
    for k in [1.0, 0.8, 0.6, 0.5, 0.3] {
        for n in 3..=7 {
            let side = if k >= FAN_K_MIN {
                fan_extent(k)
            } else {
                k * FAN_BASE
            };
            let p = params(&st, C, side / FAN_BASE, Quadrant::BottomRight, n, big());
            let fr = fan_frame(&p, n);
            let d = fr.d;
            if k >= FAN_K_MIN {
                assert!((d.k - k).abs() < 1e-4 && d.s == 1.0, "k={k}: {d:?}");
            } else {
                assert!(d.s < 1.0);
            }
            let want_g = if d.k < FAN_GAP_K { 3.0 } else { 4.0 } * d.s;
            assert!((d.g - want_g).abs() < 1e-5, "k={k}");
            let cells: Vec<Poly> = (0..n)
                .map(|i| cell_drawn(i, n, &d, &fr.f).unwrap())
                .collect();
            let plate = backdrop(&PLATES, &p).outline.expect("контур");
            let hub = poly(&PLATES.decor(&p).hub);
            for (i, a) in cells.iter().enumerate() {
                assert_eq!(a.points().len(), 4, "ячейка — четырёхугольник");
                if i + 1 < n {
                    let g = poly_dist(a.points(), cells[i + 1].points());
                    assert!((g - d.g).abs() <= 0.05, "k={k} n={n} i={i}: зазор {g}");
                }
                for b in &cells[i + 1..] {
                    assert!(!convex_overlap(a.points(), b.points(), 0.0));
                }
                for &v in a.points() {
                    assert!(plate.contains(v), "k={k} n={n}: ячейка {i} вне подложки");
                }
                let pad = poly_dist(a.points(), plate.points());
                assert!(pad >= d.p - 0.05, "k={k} n={n} i={i}: отступ {pad}");
                assert!(!convex_overlap(a.points(), hub.points(), 0.0));
            }
            for &v in hub.points() {
                assert!(!plate.contains(v), "хаб задевает подложку");
            }
            let hp = poly_dist(hub.points(), plate.points());
            assert!(hp >= d.g - 0.05, "k={k} n={n}: хаб от подложки {hp}");
        }
    }
}

#[test]
fn fan_hit_tiles_cover_wedge_without_gaps() {
    let st = style();
    for (n, step) in [(3, 0.5), (5, 0.5), (7, 0.25)] {
        let p = params(&st, C, 1.0, Quadrant::BottomRight, n, big());
        let fr = fan_frame(&p, n);
        let d = fr.d;
        let s = slots(&PLATES, &p);
        let hits: Vec<Poly> = s.iter().map(|sl| poly(&sl.shape)).collect();
        for (i, h) in hits.iter().enumerate() {
            let c = cell_drawn(i, n, &d, &fr.f).unwrap();
            assert!(
                c.points().iter().all(|&v| h.contains(v)),
                "хит {i} ⊇ ячейка"
            );
        }
        let sq = fr.square;
        let (nx, ny) = ((sq.width() / step) as usize, (sq.height() / step) as usize);
        let mut covered = 0usize;
        for iy in 0..=ny {
            for ix in 0..=nx {
                let q = sq.min + vec2(ix as f32 * step, iy as f32 * step);
                let cnt = hits.iter().filter(|h| h.contains(q)).count();
                let v = fr.f.to_local(q);
                let phi = v.y.atan2(v.x).to_degrees();
                let want = (0.0..=fr.span).contains(&phi) && {
                    let j = ((phi / fr.wedge) as usize).min(n - 1);
                    let (_, _, fc) = fr.cell(j);
                    (d.rb0..=d.rb1).contains(&v.dot(u(fc)))
                };
                let ok = if want { cnt == 1 } else { cnt == 0 };
                if !ok {
                    let near = hits
                        .iter()
                        .map(|h| edge_dist(h.points(), q))
                        .fold(f32::INFINITY, f32::min);
                    assert!(near <= 0.5, "n={n} {q:?}: хитов {cnt}, ожидалось {want}");
                } else if want {
                    covered += 1;
                }
            }
        }
        assert!(covered > 1000, "полоса не пуста: {covered}");
    }
}

/// Растр 1 pt: точка в контуре ⇔ точка в одной из частей; части не
/// перекрываются (сумма площадей = площадь контура) — без ряда и с рядом
/// (ступени, биссектрисы вогнутых вершин).
#[test]
fn fan_plate_parts_cover_outline() {
    let st = style();
    let area = |pts: &[Pos2]| {
        (0..pts.len())
            .map(|i| {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                a.x * b.y - b.x * a.y
            })
            .sum::<f32>()
            .abs()
            * 0.5
    };
    let check = |outline: &Plate, parts: &[Poly], ctx: &str| {
        let sum: f32 = parts.iter().map(|p| area(p.points())).sum();
        let total = area(outline.points());
        assert!((sum - total).abs() < 0.5, "{ctx}: площади {sum} ≠ {total}");
        let b = outline.bounds().expand(2.0);
        let mut y = b.top();
        while y <= b.bottom() {
            let mut x = b.left();
            while x <= b.right() {
                let q = pos2(x, y);
                let inside = outline.contains(q);
                let any = parts.iter().any(|p| p.contains(q));
                if inside != any {
                    let near = edge_dist(outline.points(), q);
                    assert!(near < 0.05, "{ctx}: {q:?} контур {inside}, части {any}");
                }
                x += 1.0;
            }
            y += 1.0;
        }
    };
    for q in [Quadrant::BottomRight, Quadrant::TopRight] {
        for n in 3..=7 {
            let p = params(&st, C, 1.0, q, n, big());
            let b = backdrop(&PLATES, &p);
            check(
                b.outline.as_ref().unwrap(),
                &b.parts,
                &format!("{q:?} n={n}"),
            );
            if q != Quadrant::BottomRight || n % 2 == 0 {
                continue;
            }
            for cell in [0, n / 2, n - 1] {
                for m in [1, 3, 6] {
                    let (_, deco) = kids(&ROW, &p, cell, m, &short, &action);
                    assert_eq!(deco.mode, ChildMode::Row);
                    let ctx = format!("{q:?} n={n} ряд {cell}×{m}");
                    check(deco.plate.as_ref().expect(&ctx), &deco.plate_parts, &ctx);
                }
            }
        }
    }
}

/// Ф2 спайка: швы частей проходят через вершины контура (лучи границ ячеек,
/// лучи через вершины выреза) и делят их угол пополам — у обеих частей одна
/// общая вершина полосы растушёвки.
#[test]
fn plate_seams_bisect_contour_vertices() {
    let st = style();
    let ang = |a: Vec2, b: Vec2| cross(a, b).atan2(a.dot(b)).abs();
    for q in QS {
        for n in 4..=7 {
            let p = params(&st, C, 1.0, q, n, big());
            let b = backdrop(&PLATES, &p);
            let o = b.outline.unwrap();
            let op = o.points();
            let m = op.len();
            let mut shared = 0;
            for (vi, &v) in op.iter().enumerate() {
                let (prev, next) = (op[(vi + m - 1) % m], op[(vi + 1) % m]);
                let mut owners = 0;
                for part in &b.parts {
                    let pp = part.points();
                    let Some(k) = pp.iter().position(|&w| (w - v).length() < 1e-3) else {
                        continue;
                    };
                    owners += 1;
                    let (a, c) = (pp[(k + pp.len() - 1) % pp.len()], pp[(k + 1) % pp.len()]);
                    // Ребро по контуру — то, что лежит на ребре контура.
                    let on = |w: Pos2| seg_dist(w, v, prev) < 1e-3 || seg_dist(w, v, next) < 1e-3;
                    let seam = match (on(a), on(c)) {
                        (true, false) => c,
                        (false, true) => a,
                        _ => continue,
                    };
                    let s = seam - v;
                    let d = ang(s, prev - v) - ang(s, next - v);
                    assert!(
                        d.abs() < 0.5_f32.to_radians(),
                        "{q:?} n={n}: шов не биссектриса"
                    );
                }
                shared += usize::from(owners >= 2);
            }
            assert!(shared > n, "{q:?} n={n}: общих вершин {shared}");
        }
    }
}

#[test]
fn fan_only_straight_edges() {
    let st = style();
    for n in 3..=7 {
        let p = corner_params(&st, Quadrant::BottomRight, n, 1.0);
        let mut shapes: Vec<Shape> = slots(&PLATES, &p).iter().map(|s| s.shape).collect();
        let hub = PLATES.decor(&p).hub;
        shapes.push(hub);
        shapes.extend(backdrop(&PLATES, &p).parts.iter().map(|&q| Shape::Poly(q)));
        let (row, rd) = kids(&ROW, &p, n / 2, 3, &short, &action);
        shapes.extend(row.iter().copied());
        shapes.extend(rd.plate_parts.iter().map(|&q| Shape::Poly(q)));
        let (pl, pd) = kids(&PLATES, &p, n / 2, 5, &short, &action);
        assert_eq!(pd.mode, ChildMode::Plates);
        for s in &shapes {
            assert!(matches!(s, Shape::Poly(_)), "{s:?}");
        }
        // Хаб — правильный восьмиугольник.
        let h = poly(&hub);
        let e: Vec<f32> = (0..8)
            .map(|i| (h.points()[(i + 1) % 8] - h.points()[i]).length())
            .collect();
        assert!(e.iter().all(|&l| (l - e[0]).abs() < 1e-3));
        // Ячейки и дети ряда — четыре стороны; плашки — срез `c` у всех углов.
        for r in &row {
            assert_eq!(poly(r).points().len(), 4);
        }
        for s in &pl {
            let q = poly(s);
            let pts = q.points();
            assert_eq!(pts.len(), 8);
            for i in 0..4 {
                let leg = (pts[2 * i + 1] - pts[2 * i]).length() / std::f32::consts::SQRT_2;
                assert!((leg - FAN_CUT).abs() <= 0.05, "катет {leg}");
            }
        }
    }
}

#[test]
fn fan_extent_and_capacity() {
    assert!(
        (fan_extent(1.0) - FAN_BASE).abs() < 1e-3,
        "{}",
        fan_extent(1.0)
    );
    assert!((FAN_BASE - 303.96).abs() < 0.5);
    let st = style();
    let cap = |k: f32| PLATES.fit_capacity(&params(&st, C, k, Quadrant::BottomRight, 7, big()));
    assert_eq!(cap(1.0), 7);
    assert!((4..=6).contains(&cap(0.5)), "{}", cap(0.5));
    for k in [1.0, 0.8, 0.6, 0.5] {
        assert_eq!(cap(k), capacity_at(k));
    }
    // Подгонка: веер входит в сторону квадрата при любом `k`.
    for i in 1..=100 {
        let k = i as f32 / 100.0;
        let d = fan_fit(k * FAN_BASE);
        let ext = d.inset
            + (d.rk1 + d.m * 15_f32.to_radians().sin()) / 15_f32.to_radians().cos()
            + FAN_MARGIN * d.s;
        assert!(ext <= k * FAN_BASE + 1e-2, "k={k}: {ext}");
    }
    // Мусорный масштаб — как `k = 1`; формы конечны.
    for k in [f32::NAN, f32::INFINITY, -1.0] {
        assert_eq!(cap(k), 7, "{k}");
        let p = params(&st, C, k, Quadrant::BottomRight, 5, big());
        for s in slots(&PLATES, &p) {
            assert!(poly(&s.shape).points().iter().all(|&v| finite(v)));
        }
    }
}

#[test]
fn fan_tiny_host_degrades_without_overlap() {
    let st = style();
    let frames = [
        Rect::from_min_size(pos2(10.0, 20.0), vec2(140.0, 480.0)),
        Rect::from_min_size(pos2(10.0, 20.0), vec2(220.0, 220.0)),
        Rect::from_min_size(pos2(10.0, 20.0), Vec2::ZERO),
        Rect::from_min_max(pos2(f32::NAN, 0.0), pos2(f32::NAN, f32::NAN)),
    ];
    for (fi, frame) in frames.into_iter().enumerate() {
        let side = frame.width().min(frame.height());
        let vs = crate::place::view_scale(side, FAN_BASE);
        let class = geom::class(vs.diameter, None);
        if fi < 3 {
            assert_ne!(class, Class::Full, "кадр {fi}: класс деградирует");
        }
        let center = pos2(
            finite_or(frame.center().x, 0.0),
            finite_or(frame.center().y, 0.0),
        );
        for q in QS {
            let p = params(&st, center, vs.k, q, 7, frame);
            let fr = fan_frame(&p, 7);
            let sq = fr.square.expand(0.5);
            let mut all: Vec<Pos2> = Vec::new();
            for s in slots(&PLATES, &p) {
                all.extend_from_slice(poly(&s.shape).points());
            }
            let dec = PLATES.decor(&p);
            all.extend_from_slice(poly(&dec.hub).points());
            if let Some(c) = dec.card {
                all.extend(rect_pts(c));
            }
            let b = backdrop(&PLATES, &p);
            if let Some(o) = b.outline {
                all.extend_from_slice(o.points());
            }
            for cell in 0..7 {
                let (row, deco) = kids(&ROW, &p, cell, 6, &short, &action);
                for r in &row {
                    all.extend_from_slice(poly(r).points());
                }
                if let Some(o) = deco.plate {
                    all.extend_from_slice(o.points());
                }
            }
            assert!(all.iter().all(|&v| finite(v)), "кадр {fi}: NaN");
            // Рамка 0 × 0 — класс `Hub` (рисуется только хаб): формы лишь
            // конечны.
            if fi < 2 {
                for v in &all {
                    assert!(sq.contains(*v), "кадр {fi} {q:?}: {v:?} вне {sq:?}");
                }
            }
            // Ячейки не перекрываются и в малом окне.
            let cells: Vec<Poly> = (0..7)
                .map(|i| cell_drawn(i, 7, &fr.d, &fr.f).unwrap())
                .collect();
            for (i, a) in cells.iter().enumerate() {
                for c in &cells[i + 1..] {
                    assert!(!convex_overlap(a.points(), c.points(), 1e-3));
                }
            }
        }
    }
}

#[test]
fn kid_row_width_and_edge_shift() {
    let st = style();
    for k in [1.0, 0.5] {
        for n in 3..=7 {
            let p = params(
                &st,
                C,
                fan_extent(k) / FAN_BASE,
                Quadrant::BottomRight,
                n,
                big(),
            );
            let fr = fan_frame(&p, n);
            let d = fr.d;
            for cell in [0, n / 2, n - 1] {
                let (pb0, pb1, _) = fr.cell(cell);
                for m in 1..=6 {
                    let row = kid_row(cell, n, m, &d);
                    assert!(row.b0 >= -1e-4 && row.b0 + row.wd <= 90.0 + 1e-3, "{row:?}");
                    // Над родителем (у краёв — сдвиг внутрь, родитель покрыт).
                    assert!(
                        row.b0 <= pb0 + 1e-3 && row.b0 + row.wd >= pb1 - 1e-3,
                        "{row:?}"
                    );
                    assert!(row.start + m <= n * row.q, "{row:?}");
                    // Ребёнок не уже `kmin`, если клин сетки это позволяет.
                    let sub_w =
                        2.0 * d.k_mid * (0.5 * fr.wedge / row.q as f32).to_radians().tan() - d.g;
                    for j in 0..m {
                        let (b0, b1, f) = row.kid(j);
                        let w = (ray_chord(b1, -0.5 * d.g, f, d.k_mid)
                            - ray_chord(b0, 0.5 * d.g, f, d.k_mid))
                        .length();
                        assert!(
                            w >= FAN_KID_MIN_W.min(sub_w) - 0.5,
                            "k={k} n={n} cell={cell} m={m}: {w}"
                        );
                    }
                    // Ряд в своей подложке, не на ячейках и не друг на друге.
                    let (row_s, deco) = kids(&ROW, &p, cell, m, &short, &action);
                    let plate = deco.plate.expect("подложка ряда");
                    let cells: Vec<Poly> = (0..n)
                        .map(|i| cell_drawn(i, n, &d, &fr.f).unwrap())
                        .collect();
                    for (j, r) in row_s.iter().enumerate() {
                        let r = poly(r);
                        assert!(r.points().iter().all(|&v| plate.contains(v)));
                        assert!(poly_dist(r.points(), plate.points()) >= d.p - 0.05);
                        for c in &cells {
                            assert!(!convex_overlap(r.points(), c.points(), 0.0));
                            assert!(poly_dist(r.points(), c.points()) >= d.g - 0.05);
                        }
                        if j + 1 < m {
                            let g = poly_dist(r.points(), poly(&row_s[j + 1]).points());
                            assert!((g - d.g).abs() <= 0.05, "зазор детей {g}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn children_mode_rules() {
    use RowLabels::{Abbr, Stack, Text};
    // Правило `Auto` целиком.
    assert_eq!(auto_children(3, false, Stack, true), ChildMode::Row);
    assert_eq!(auto_children(4, false, Text, false), ChildMode::Row);
    assert_eq!(auto_children(5, false, Stack, true), ChildMode::Plates);
    assert_eq!(auto_children(5, false, Stack, false), ChildMode::Row);
    assert_eq!(auto_children(2, true, Stack, true), ChildMode::Plates);
    assert_eq!(auto_children(2, false, Abbr, true), ChildMode::Plates);
    assert_eq!(auto_children(2, false, Abbr, false), ChildMode::Row);
    // Подписи ряда — одна на ряд.
    assert_eq!(
        row_label_mode(&[10.0, 20.0], &[30.0, 30.0], &[40.0, 40.0]),
        Stack
    );
    assert_eq!(
        row_label_mode(&[10.0, 35.0], &[30.0, 30.0], &[40.0, 40.0]),
        Text
    );
    assert_eq!(
        row_label_mode(&[10.0, 45.0], &[30.0, 30.0], &[40.0, 40.0]),
        Abbr
    );
    assert_eq!(row_label_mode(&[f32::NAN], &[30.0], &[40.0]), Abbr);

    // Сквозь раскладку.
    let st = style();
    let roomy = corner_params(&st, Quadrant::BottomRight, 7, 1.0);
    let fr = fan_frame(&roomy, 7);
    let cramped = Params {
        chip_bounds: fr.square,
        ..roomy
    };
    let long = |_: usize| 500.0;
    let step = |j: usize| {
        if j == 1 {
            ChildKind::Stepper
        } else {
            ChildKind::Action
        }
    };
    let mode = |a: &FanArrangement,
                p: &Params<'_>,
                m: usize,
                w: &dyn Fn(usize) -> f32,
                k: &dyn Fn(usize) -> ChildKind| { kids(a, p, 3, m, w, k).1.mode };
    assert_eq!(mode(&AUTO, &roomy, 3, &short, &action), ChildMode::Row);
    assert_eq!(mode(&AUTO, &roomy, 5, &short, &action), ChildMode::Plates);
    assert_eq!(mode(&AUTO, &cramped, 5, &short, &action), ChildMode::Row);
    assert_eq!(mode(&AUTO, &roomy, 3, &short, &step), ChildMode::Plates);
    assert_eq!(mode(&AUTO, &roomy, 3, &long, &action), ChildMode::Plates);
    assert_eq!(mode(&AUTO, &cramped, 3, &long, &action), ChildMode::Row);
    assert_eq!(
        AUTO.row_labels(
            &fr,
            3,
            &ChildIn {
                slot: &slots(&AUTO, &cramped)[3],
                slot_index: 3,
                count: 3,
                width: &long,
                kind: &action,
                style: &st,
                bounds: cramped.chip_bounds,
            }
        ),
        Abbr
    );
    // Умолчание — плашки; места нет — ряд; `Row` — всегда ряд.
    assert_eq!(mode(&PLATES, &roomy, 2, &short, &action), ChildMode::Plates);
    assert_eq!(mode(&PLATES, &cramped, 5, &short, &action), ChildMode::Row);
    assert_eq!(mode(&ROW, &roomy, 6, &long, &step), ChildMode::Row);
    assert_eq!(PLATES.kids_page(), Some(FAN_KIDS_PAGE));
}

#[test]
fn plate_column_outside_fan_and_in_bounds() {
    let st = style();
    for q in QS {
        for n in [3, 5, 7] {
            let p = corner_params(&st, q, n, 1.0);
            let fr = fan_frame(&p, n);
            let ring = base_outline(&fr, FAN_CUTOUT);
            let plate: Vec<Pos2> = ring.pts().iter().map(|&v| fr.f.to_screen(v)).collect();
            let hub = geom::octagon(fr.hub(), fr.d.hub_a, 22.5);
            let inner = big().shrink(PLATE_MARGIN);
            for cell in 0..n {
                let drawn = cell_drawn(cell, n, &fr.d, &fr.f).unwrap();
                for m in [1, 3, 6] {
                    let (col, lead, li) = plate_column(&fr, cell, m, big())
                        .unwrap_or_else(|| panic!("{q:?} n={n} cell={cell} m={m}: места нет"));
                    let r = col.expand(fr.d.p - 0.01);
                    assert!(!poly_rect_hit(&plate, r), "{q:?} {cell}/{m}: на подложке");
                    assert!(!poly_rect_hit(hub.points(), r));
                    assert!(inner.contains_rect(col));
                    assert!(li < m);
                    // Линия-указатель: от внешней кромки ячейки к краю столбца.
                    assert!(edge_dist(drawn.points(), lead[0]) < 0.05);
                    assert!(edge_dist(&rect_pts(col), lead[2]) < 0.05);
                    assert!(
                        (lead[1] - lead[0]).length() > 0.0 && (lead[2] - lead[1]).length() > 0.0
                    );
                    assert!(!parity(&plate, lead[1]), "колено за подложкой");
                }
            }
            // Рамка — сам квадрат веера: места нет.
            assert!(plate_column(&fr, n / 2, 5, fr.square).is_none());
        }
    }
    let p = corner_params(&st, Quadrant::BottomRight, 7, 1.0);
    let fr = fan_frame(&p, 7);
    assert!(plate_column(&fr, 3, 0, big()).is_none());
    let nan = Rect::from_min_max(pos2(f32::NAN, 0.0), pos2(1.0, 1.0));
    assert!(plate_column(&fr, 3, 3, nan).is_none());
}

#[test]
fn fan_card_rules() {
    let st = style();
    for q in QS {
        for n in 3..=7 {
            let p = params(&st, C, 1.0, q, n, big());
            let fr = fan_frame(&p, n);
            let card = fan_card(&fr.d, &fr.f, n).unwrap_or_else(|| panic!("{q:?} n={n}"));
            assert!(card.width() >= FAN_CARD_MIN_W && card.width() <= FAN_CARD_MAX_W);
            assert_eq!(PLATES.decor(&p).card, Some(card));
            let plate = backdrop(&PLATES, &p).outline.unwrap();
            let rp = rect_pts(card);
            assert!(
                rp.iter().all(|&v| plate.contains(v)),
                "{q:?} n={n}: вне подложки"
            );
            assert!(
                poly_dist(&rp, plate.points()) >= fr.d.p - 2.5,
                "у края подложки"
            );
            for i in 0..n {
                let c = cell_drawn(i, n, &fr.d, &fr.f).unwrap();
                assert!(!convex_overlap(&rp, c.points(), 0.0));
                assert!(poly_dist(&rp, c.points()) >= fr.d.g - 0.05);
            }
            let hub = poly(&PLATES.decor(&p).hub);
            assert!(!convex_overlap(&rp, hub.points(), 0.0));
        }
    }
    for n in 3..=7 {
        let p = params(&st, C, 0.5, Quadrant::BottomRight, n, big());
        let fr = fan_frame(&p, n);
        if let Some(c) = fan_card(&fr.d, &fr.f, n) {
            assert!(c.width() >= FAN_CARD_MIN_W * fr.d.s);
        }
    }
    let p = params(&st, C, 1.0, Quadrant::BottomRight, 0, big());
    let fr = fan_frame(&p, 0);
    assert_eq!(fan_card(&fr.d, &fr.f, 0), None);
}

/// Последняя страница с двумя ячейками (приёмка демо: строка состояния
/// уходила в дальний угол квадрата, за подложку): карточка есть, целиком в
/// подложке, в `g` от ячеек и не на хабе; при одной ячейке — в подложке или
/// нет совсем (строка состояния, R-F8).
#[test]
fn fan_card_on_short_page_inside_plate() {
    let st = style();
    for q in QS {
        for n in [1, 2] {
            let p = params(&st, C, 1.0, q, n, big());
            let fr = fan_frame(&p, n);
            let card = fan_card(&fr.d, &fr.f, n);
            if n == 2 {
                assert!(card.is_some(), "{q:?}: у двух ячеек карточка есть");
            }
            let Some(card) = card else { continue };
            assert_eq!(PLATES.decor(&p).card, Some(card));
            let plate = backdrop(&PLATES, &p).outline.unwrap();
            let rp = rect_pts(card);
            assert!(
                rp.iter().all(|&v| plate.contains(v)),
                "{q:?} n={n}: вне подложки {card:?}"
            );
            assert!(
                poly_dist(&rp, plate.points()) >= 0.5 * fr.d.g - 0.05,
                "у края"
            );
            for i in 0..n {
                let c = cell_drawn(i, n, &fr.d, &fr.f).unwrap();
                assert!(poly_dist(&rp, c.points()) >= fr.d.g - 0.05);
            }
            let hub = poly(&PLATES.decor(&p).hub);
            assert!(!convex_overlap(&rp, hub.points(), 0.0));
        }
    }
}

#[test]
fn badge_box_inside_cell() {
    let st = style();
    for q in QS {
        for n in 3..=7 {
            let p = params(&st, C, 1.0, q, n, big());
            let fr = fan_frame(&p, n);
            let s = slots(&PLATES, &p);
            for (i, sl) in s.iter().enumerate() {
                let cell = cell_drawn(i, n, &fr.d, &fr.f).unwrap();
                // Значок — по якорю подписи (середина ячейки по радиусу, `ctrL`
                // макета), чернила 18 × 18.
                let icon = Rect::from_center_size(sl.label.pos, Vec2::splat(18.0));
                let got = cell_badge(&fr, i, vec2(13.0, 11.0), icon);
                // Места нет только у повёрнутых узких ячеек (как `cl.bd = null`
                // макета): до пяти ячеек и у крайних — всегда есть.
                let must = n <= 5 || i == 0 || i == n - 1;
                let Some(b) = got else {
                    assert!(!must, "{q:?} n={n} i={i}");
                    continue;
                };
                assert!(rect_pts(b).iter().all(|&v| cell.contains(v)));
                assert!(!b.intersects(icon));
                // У внешнего края: дальше от хаба, чем значок.
                let r = |v: Pos2| (v - fr.hub()).length();
                assert!(r(b.center()) > r(icon.center()));
                assert_eq!(badge_box(&cell, 0, vec2(200.0, 200.0), icon), None);
                assert_eq!(badge_box(&cell, 1, vec2(f32::NAN, 1.0), icon), None);
                // Значок во всю ячейку — места нет.
                assert_eq!(badge_box(&cell, 2, vec2(13.0, 11.0), cell.bounds()), None);
            }
        }
    }
}

#[test]
fn fan_neighbor_matches_oracle() {
    let st = style();
    let dirs = [
        Dir::Left,
        Dir::Right,
        Dir::Up,
        Dir::Down,
        Dir::Home,
        Dir::End,
    ];
    let mut into = 0;
    for q in QS {
        for n in 3..=7 {
            let p = params(&st, C, 1.0, q, n, big());
            let fr = fan_frame(&p, n);
            let s = slots(&PLATES, &p);
            for i in 0..n {
                let (_, _, fc) = fr.cell(i);
                let hub = fr.hub();
                let r = (fr.f.to_screen(u(fc)) - hub).normalized();
                let t = (fr.f.to_screen(u(fc + 90.0)) - hub).normalized();
                for open in [None, Some(i), Some((i + 1) % n)] {
                    let hint = NavHint {
                        column_x: None,
                        open,
                    };
                    for dir in dirs {
                        let a = match dir {
                            Dir::Left => vec2(-1.0, 0.0),
                            Dir::Right => vec2(1.0, 0.0),
                            Dir::Up => vec2(0.0, -1.0),
                            Dir::Down => vec2(0.0, 1.0),
                            Dir::Home | Dir::End => Vec2::ZERO,
                        };
                        let (pt, pr) = (a.dot(t), a.dot(r));
                        let want = match dir {
                            Dir::Home => Nav::Slot(0),
                            Dir::End => Nav::Slot(n - 1),
                            _ if pr.abs() > pt.abs() + 1e-3 => {
                                if pr > 0.0 && open == Some(i) {
                                    Nav::IntoChips
                                } else {
                                    Nav::None
                                }
                            }
                            _ => {
                                let fwd = if pt.abs() < 0.3 {
                                    matches!(dir, Dir::Right | Dir::Down)
                                } else {
                                    pt > 0.0
                                };
                                Nav::Slot(if fwd { (i + 1) % n } else { (i + n - 1) % n })
                            }
                        };
                        let got = PLATES.neighbor(&s, i, dir, hint);
                        assert_eq!(got, want, "{q:?} n={n} i={i} {dir:?} open={open:?}");
                        into += usize::from(got == Nav::IntoChips);
                    }
                }
            }
        }
    }
    assert!(into > 0, "наружу — в детей раскрытой");
    assert_eq!(
        PLATES.neighbor(&[], 0, Dir::Home, NavHint::default()),
        Nav::None
    );
}

#[test]
fn fan_fold_rotates_to_first_ray() {
    let st = style();
    for q in QS {
        let p = params(&st, C, 1.0, q, 5, big());
        let fr = fan_frame(&p, 5);
        let s = slots(&PLATES, &p);
        for (i, sl) in s.iter().enumerate() {
            let Fold::Rotate { pivot, deg } = PLATES.fold(i, &p) else {
                panic!("поворот");
            };
            assert_eq!(pivot, fr.hub());
            let rot = crate::present::rotated(sl.shape, pivot, deg);
            let c = poly(&rot).centroid();
            let v = fr.f.to_local(c);
            // Ось ячейки повёрнута на первый луч (`φ = 0`).
            assert!(v.y.atan2(v.x).to_degrees().abs() < 1e-2, "{q:?} {i}: {v:?}");
        }
        assert_eq!(PLATES.fold(9, &p), Fold::Fly);
    }
}

#[test]
fn cutout_chord_variant_is_valid() {
    let st = style();
    let p = params(&st, C, 1.0, Quadrant::BottomRight, 5, big());
    let fr = fan_frame(&p, 5);
    let mut segs = [Seg {
        b0: 0.0,
        b1: 0.0,
        f: 0.0,
        a: 0.0,
    }; SEG_MAX];
    let k = base_segs(&fr, &mut segs);
    let mut outline = None;
    let mut parts = Vec::new();
    build_plate(
        &segs[..k],
        fr.span,
        &fr.d,
        &fr.f,
        Cutout::Chord,
        &mut outline,
        &mut |q| parts.push(q),
    );
    let o = outline.expect("контур с хордой");
    let hub = geom::octagon(fr.hub(), fr.d.hub_a, 22.5);
    assert!(poly_dist(hub.points(), o.points()) >= fr.d.g - 0.05);
    assert!(parts.len() >= k);
}

#[test]
fn fan_garbage_never_panics() {
    let st = style();
    let bad = [f32::NAN, f32::INFINITY, -1.0, 0.0, 1e9];
    for &k in &bad {
        for &cx in &bad {
            for n in [0, 1, 2, 3, 50] {
                let p = params(&st, pos2(cx, 300.0), k, Quadrant::TopRight, n, big());
                let s = slots(&AUTO, &p);
                // Центр за 1e9 — точность f32 съедает формы: мест меньше.
                assert!(s.len() <= n.min(FAN_N_MAX));
                if cx.abs() < 1e6 {
                    assert_eq!(s.len(), n.min(FAN_N_MAX), "k={k} cx={cx} n={n}");
                }
                let _ = AUTO.decor(&p);
                let b = backdrop(&AUTO, &p);
                assert!(
                    b.parts
                        .iter()
                        .all(|q| q.points().iter().all(|&v| finite(v)))
                );
                let _ = AUTO.fit_capacity(&p);
                let _ = AUTO.fold(0, &p);
                if let Some(sl) = s.first() {
                    for arr in [&AUTO, &PLATES, &ROW] {
                        for m in [0, 1, 6, 9] {
                            let c = ChildIn {
                                slot: sl,
                                slot_index: 40,
                                count: m,
                                width: &|_| f32::NAN,
                                kind: &action,
                                style: &st,
                                bounds: p.chip_bounds,
                            };
                            let (mut out, mut deco) = (Vec::new(), ChildDeco::default());
                            arr.children(&c, &p, &mut out, &mut deco);
                            assert_eq!(out.len(), m);
                        }
                    }
                }
            }
        }
    }
    assert!(fan_fit(f32::NAN).k == 1.0 && fan_fit(-5.0).k == 1.0);
    assert!(fan_dims(f32::NAN).k == 1.0);
}

/// Прямой перебор карточки (до оптимизации Task 8: лучи считались в каждом
/// узле сетки) — оракул для `fan_card`.
fn fan_card_brute(d: &FanDims, f: &Facing, n: usize) -> Option<Rect> {
    if !(1..=FAN_N_MAX).contains(&n) {
        return None;
    }
    let wedge = 90.0 / n.max(FAN_CAP_MIN) as f32;
    let span = wedge * n as f32;
    let (h, lim, lo) = (FAN_CARD_H * d.s, d.a0 - d.g, 0.5 * d.g);
    let (wmin, wmax) = (FAN_CARD_MIN_W * d.s, FAN_CARD_MAX_W * d.s);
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
    let mut best: Option<(f32, f32, f32, f32)> = None;
    let mut y0 = lo;
    while y0 <= lim {
        let mut x0 = lo;
        while x0 <= lim {
            let mut w = f32::INFINITY;
            for j in 0..n {
                let uf = u((j as f32 + 0.5) * wedge);
                w = w.min((lim - (y0 + h) * uf.y) / uf.x - x0);
            }
            if w >= wmin {
                let w = w.floor().min(wmax);
                // Подложка уже 90° (ячеек меньше трёх): все углы карточки —
                // в `g/2` внутрь от луча `span`; счёт — от биссектрисы `span/2`.
                let inside = span >= 90.0
                    || [(x0, y0), (x0 + w, y0), (x0, y0 + h), (x0 + w, y0 + h)]
                        .iter()
                        .all(|&(x, y)| vec2(x, y).dot(u(span + 90.0)) <= -0.5 * d.g);
                if inside && apart(x0, y0, w) {
                    let off = if span < 90.0 {
                        let m = u(0.5 * span);
                        let (cx, cy) = (x0 + 0.5 * w, y0 + 0.5 * h);
                        std::f32::consts::SQRT_2 * (cx * m.y - cy * m.x)
                    } else {
                        (x0 + 0.5 * w) - (y0 + 0.5 * h)
                    };
                    let sc = w - 0.35 * off.abs();
                    if best.is_none_or(|b| sc > b.3) {
                        best = Some((x0, y0, w, sc));
                    }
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

/// Оптимизированная карточка совпадает с прямым перебором побитно на всех
/// ориентациях, числах ячеек (в том числе вне допустимых) и масштабах.
#[test]
fn fan_card_matches_brute_force() {
    let st = style();
    let mut found = 0;
    for q in QS {
        for n in 0..=18 {
            for k in [1.0, 0.9, 0.75, 0.6, 0.5, 0.4, 0.3, 0.2, 0.1, 0.0] {
                let p = params(&st, C, k, q, n, big());
                let fr = fan_frame(&p, n);
                let want = fan_card_brute(&fr.d, &fr.f, n);
                let got = fan_card(&fr.d, &fr.f, n);
                assert_eq!(got, want, "{q:?} n={n} k={k}");
                found += usize::from(got.is_some());
            }
        }
    }
    assert!(found > 40, "карточка почти не находилась: {found}");
}

/// Стрелки в детях (R-F9): ряд — то же правило, что у ячеек, по ряду
/// (вдоль ряда ±1, радиально внутрь — к ячейке-родителю, наружу — некуда);
/// плашки — по столбцу (↑/↓ вдоль, к ячейке поперёк — к родителю).
#[test]
fn fan_chip_arrows_leave_children_inward() {
    let st = style();
    let dirs = [Dir::Left, Dir::Right, Dir::Up, Dir::Down];
    let vec_of = |d: Dir| match d {
        Dir::Left => vec2(-1.0, 0.0),
        Dir::Right => vec2(1.0, 0.0),
        Dir::Up => vec2(0.0, -1.0),
        _ => vec2(0.0, 1.0),
    };
    for q in QS {
        let p = params(&st, C, 1.0, q, 4, big());
        let s = slots(&ROW, &p);
        for (arr, mode) in [(ROW, ChildMode::Row), (PLATES, ChildMode::Plates)] {
            let n = 4;
            let (shapes, deco) = kids(&arr, &p, 1, n, &short, &action);
            assert_eq!(deco.mode, mode, "{q:?}");
            let nav = ChipNav::new(&shapes, Some(&s[1]), deco.mode);
            let hub = s[1].chip.center;
            for (j, sh) in shapes.iter().enumerate() {
                let c = sh.bounds().center();
                let mut out = 0;
                for d in dirs {
                    let got = arr.chip_neighbor_in(&nav, j, d);
                    let v = vec_of(d);
                    match mode {
                        ChildMode::Row => {
                            let r = (c - hub).normalized();
                            if v.dot(r) < -0.75 {
                                assert_eq!(got, Nav::OutOfChips, "{q:?} ряд {j} {d:?}");
                            }
                        }
                        _ => {
                            let to_parent = s[1].label.pos - c;
                            if v.y == 0.0 && v.dot(to_parent) > 0.0 {
                                assert_eq!(got, Nav::OutOfChips, "{q:?} плашки {j} {d:?}");
                            }
                        }
                    }
                    match got {
                        Nav::OutOfChips => out += 1,
                        Nav::Chip(k) => assert!(k < n),
                        Nav::None => {}
                        other => panic!("{q:?} {j} {d:?}: {other:?}"),
                    }
                }
                // Наружу — не больше одной стрелки (у ряда на диагонали 45°
                // радиальная не преобладает ни у одной — тогда вдоль ряда).
                let want = if mode == ChildMode::Plates {
                    1..=1
                } else {
                    0..=1
                };
                assert!(
                    want.contains(&out),
                    "{q:?} {mode:?} {j}: {out} стрелок наружу"
                );
            }
            // Home/End — края.
            assert_eq!(arr.chip_neighbor_in(&nav, 2, Dir::Home), Nav::Chip(0));
            assert_eq!(arr.chip_neighbor_in(&nav, 0, Dir::End), Nav::Chip(n - 1));
        }
    }
}
