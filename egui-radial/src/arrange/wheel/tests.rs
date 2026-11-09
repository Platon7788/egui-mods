//! Тесты геометрии колеса (Task 14 плана этапов 3–4): сетка секторов,
//! плитки, выноски, выбор под указателем (оракул — независимая запись правил
//! через многоугольники), прижим, вырожденные входы.

use super::*;

fn d1() -> WheelDims {
    WheelDims::new(1.0)
}

fn p2(v: Vec2) -> Pos2 {
    pos2(v.x, v.y)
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

fn edge_dist(pts: &[Pos2], p: Pos2) -> f32 {
    (0..pts.len())
        .map(|i| seg_dist(p, pts[i], pts[(i + 1) % pts.len()]))
        .fold(f32::INFINITY, f32::min)
}

/// Расстояние между непересекающимися выпуклыми контурами.
fn poly_dist(a: &[Pos2], b: &[Pos2]) -> f32 {
    let one = |x: &[Pos2], y: &[Pos2]| {
        x.iter()
            .map(|&p| edge_dist(y, p))
            .fold(f32::INFINITY, f32::min)
    };
    one(a, b).min(one(b, a))
}

/// Детерминированный генератор `0..1`.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 40) as f32) / (1u64 << 24) as f32
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }

    fn below(&mut self, n: usize) -> usize {
        ((self.next() * n as f32) as usize).min(n - 1)
    }
}

#[test]
fn hub_and_page_constants() {
    let d = d1();
    let hub = hub_poly(&d);
    assert_eq!(hub.points().len(), 8);
    assert!(hub.contains(Pos2::ZERO) && !hub.contains(pos2(d.hub_a + 0.5, 0.0)));
    assert!(hub.contains(pos2(d.hub_a - 0.01, 0.0)));
    // Хаб внутри внутреннего восьмиугольника с зазором.
    assert!(d.hub_a < d.r0);
    assert_eq!(TILES_MAX, 7);
    assert_eq!(WHEEL_SLOTS, 8);
}

#[test]
fn wheel_base_is_364() {
    assert!((WHEEL_BASE - 364.0).abs() <= 0.5, "{WHEEL_BASE}");
    let d = d1();
    assert!((d.side() - WHEEL_BASE).abs() < 1e-3);
    let s = WheelDims::new(0.5);
    assert!((s.side() - 0.5 * WHEEL_BASE).abs() < 1e-3);
    assert_eq!(WheelDims::new(f32::NAN).k, 1.0);
    assert!(WheelDims::new(-3.0).k > 0.0);
}

#[test]
fn sectors_tile_octagon_band_without_gaps() {
    let d = d1();
    let hits: Vec<Poly> = (0..8).map(|k| sector_hit(k, &d)).collect();
    let drawn: Vec<Poly> = (0..8).map(|k| sector_drawn(k, &d)).collect();
    let eps = 1e-2;
    let mut y = -140.0_f32;
    let (mut inside, mut outside) = (0, 0);
    while y <= 140.0 {
        let mut x = -140.0_f32;
        while x <= 140.0 {
            let v = vec2(x, y);
            let r = geom::oct_r(v);
            let n = hits.iter().filter(|h| h.contains(p2(v))).count();
            if r > d.r0 + eps && r < d.r1 - eps {
                // На луче между секторами — оба соседа.
                let rel = (angle_of(v) + 67.5).rem_euclid(45.0);
                let edge = rel.min(45.0 - rel);
                if edge > 0.05 {
                    assert_eq!(n, 1, "{v:?}: хитов {n}");
                } else {
                    assert!(n >= 1, "{v:?}");
                }
                inside += 1;
            } else if r < d.r0 - eps || r > d.r1 + eps {
                assert_eq!(n, 0, "{v:?}: вне полосы");
                outside += 1;
            }
            x += 0.25;
        }
        y += 0.25;
    }
    assert!(inside > 500_000 && outside > 50_000, "{inside} {outside}");
    // Нарисованный — четырёхугольник внутри хита, зазор с соседом = gap.
    for k in 0..8 {
        assert_eq!(drawn[k].points().len(), 4, "четырёхугольник без срезов");
        assert_eq!(hits[k].points().len(), 4);
        for &p in drawn[k].points() {
            assert!(hits[k].contains(p) || edge_dist(hits[k].points(), p) < 1e-3);
        }
        let gap = poly_dist(drawn[k].points(), drawn[(k + 1) % 8].points());
        assert!((gap - d.gap).abs() <= 0.05, "сектор {k}: зазор {gap}");
    }
    // Малое окно — зазор 3.
    let s = WheelDims::new(0.7);
    let gap = poly_dist(sector_drawn(0, &s).points(), sector_drawn(1, &s).points());
    assert!((gap - WHEEL_GAP_SMALL).abs() <= 0.05, "{gap}");
}

#[test]
fn sector_order_from_top_clockwise() {
    let d = d1();
    let c = |k| sector_hit(k, &d).centroid();
    assert!(c(0).y < -80.0 && c(0).x.abs() < 1e-2, "{:?}", c(0));
    assert!(c(2).x > 80.0 && c(2).y.abs() < 1e-2, "{:?}", c(2));
    assert!(c(4).y > 80.0 && c(4).x.abs() < 1e-2, "{:?}", c(4));
    assert!(c(6).x < -80.0 && c(6).y.abs() < 1e-2, "{:?}", c(6));
    for (deg, k) in [
        (-90.0, 0),
        (-45.0, 1),
        (0.0, 2),
        (45.0, 3),
        (90.0, 4),
        (180.0, 6),
        (-135.0, 7),
    ] {
        assert_eq!(sector_of_angle(deg), k, "{deg}");
        assert_eq!(sector_of_angle(deg + 360.0), k);
        assert_eq!(sector_of_angle(deg - 360.0), k);
    }
    assert_eq!(sector_of_angle(f32::NAN), 0);
    assert_eq!(sector_of_angle(f32::INFINITY), 0);
    assert_eq!(sector_deg(8), sector_deg(0));
}

#[test]
fn tiles_wedge_by_count() {
    let d = d1();
    for n in 1..=3 {
        assert!((tiles_wedge(n, &d) - TILE_WEDGE_MIN).abs() < 1e-3, "{n}");
    }
    // 4·(30 + 4) / K_mid, K_mid = (R1 + gap + K1) / 2 = 157 → 49,6°.
    assert!(
        (tiles_wedge(4, &d) - 49.6).abs() < 0.3,
        "{}",
        tiles_wedge(4, &d)
    );
    assert!(tiles_wedge(7, &d) <= TILE_WEDGE_MAX + 1e-3);
    assert!(tiles_wedge(7, &d) > tiles_wedge(4, &d));
    assert!((tiles_wedge(0, &d) - TILE_WEDGE_MIN).abs() < 1e-3);
    for k in [0, 1, 2, 5, 7] {
        for n in 1..=7 {
            let (b0, _, _) = tile_wedge(k, 0, n, &d);
            let (_, b1, _) = tile_wedge(k, n - 1, n, &d);
            assert!(
                (0.5 * (b0 + b1) - sector_deg(k)).abs() < 1e-3,
                "клин по центру сектора {k}, n={n}"
            );
            let step = tiles_wedge(n, &d) / n as f32;
            for j in 0..n {
                let (a0, a1, f) = tile_wedge(k, j, n, &d);
                // Ширина по средней хорде.
                let q = facet_quad(a0, a1, f, d.k0, d.k1, d.tile_gap);
                let mid = 0.5 * ((q[0] - q[3]).length() + (q[1] - q[2]).length());
                assert!(mid >= TILE_MIN_W - 0.5, "k={k} n={n} j={j}: ширина {mid}");
                assert!((a1 - a0 - step).abs() < 1e-3);
                // Плитка в полосе `K0..K1` по своей оси.
                let t = tile_drawn(k, j, n, &d);
                for &p in t.points() {
                    let x = (p - Pos2::ZERO).dot(u(f));
                    assert!(x >= d.k0 - 1e-2 && x <= d.k1 + 1e-2, "{x}");
                }
                let h = tile_hit(k, j, n, &d);
                assert_eq!(h.points().len(), 4);
                assert_eq!(t.points().len(), 4);
            }
        }
    }
}

/// Зазор плиток до секторов (макет v7: «ряды отделены тем же зазором g»):
/// ни одна нарисованная плитка не ближе `gap` ни к одному нарисованному
/// сектору, а у плиток над своим сектором внутренняя хорда параллельна его
/// внешней и отстоит ровно на `gap` (до правки — хорды по оси плитки: 8 pt в
/// середине, ≈ 0,3 pt у угла крайней плитки).
#[test]
fn tiles_keep_gap_to_sectors() {
    for scale in [1.0, 0.85, 0.7, 0.5] {
        let d = WheelDims::new(scale);
        let secs: Vec<Vec<Pos2>> = (0..8)
            .map(|s| sector_drawn(s, &d).points().to_vec())
            .collect();
        for k in 0..8 {
            for n in 1..=7 {
                for j in 0..n {
                    let t = tile_drawn(k, j, n, &d);
                    let pts = t.points();
                    for (s, sp) in secs.iter().enumerate() {
                        let gap = poly_dist(pts, sp);
                        assert!(
                            gap >= d.gap - 0.02,
                            "k={scale} сектор {k} n={n} j={j} ↔ сектор {s}: {gap}"
                        );
                    }
                    let (_, _, f) = tile_wedge(k, j, n, &d);
                    if (f - sector_deg(k)).abs() < 1e-3 {
                        // Внутренняя хорда — на `r1 + gap` по оси сектора.
                        let inner: Vec<f32> = pts
                            .iter()
                            .map(|&p| (p - Pos2::ZERO).dot(u(f)))
                            .filter(|&x| x < 0.5 * (d.k0 + d.k1))
                            .collect();
                        assert_eq!(inner.len(), 2, "k={scale} {k} n={n} j={j}");
                        for x in inner {
                            assert!((x - (d.r1 + d.gap)).abs() < 1e-2, "{x}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn callouts_side_and_room() {
    let d = d1();
    let big = Rect::from_center_size(Pos2::ZERO, Vec2::splat(1000.0));
    for k in 0..8 {
        for n in [1, 3, 6, 7] {
            let c = callouts(k, n, &d, Pos2::ZERO, big);
            assert_eq!(c.rows, n);
            assert!(big.contains_rect(c.rect), "k={k} n={n}: {:?}", c.rect);
            let cos = u(sector_deg(k)).x;
            if cos > 0.2 {
                assert_eq!(c.side, 1.0, "k={k}");
            }
            if cos < -0.2 {
                assert_eq!(c.side, -1.0, "k={k}");
            }
            for j in 0..n {
                let lead = c.leader(j);
                assert_eq!(lead.len(), 3);
                // Все три точки и сами отрезки — снаружи внешнего
                // восьмиугольника.
                for w in lead.windows(2) {
                    for t in 0..=40 {
                        let p = w[0].lerp(w[1], t as f32 / 40.0);
                        assert!(
                            geom::oct_r(p.to_vec2()) >= d.r1 - 1e-3,
                            "k={k} n={n} j={j}: указатель в колесе {p:?}"
                        );
                    }
                }
                let r = c.row_rect(j);
                assert!(c.rect.contains_rect(r));
                // Конец — на ближнем к колесу краю выноски.
                let near = if c.side > 0.0 { r.left() } else { r.right() };
                assert!((lead[2].x - near).abs() < 1e-3);
                assert!((c.row_shape(j).bounds().size() - r.size()).length() < 1e-3);
            }
            // Выноски не пересекаются друг с другом.
            for j in 1..n {
                assert!(c.row_rect(j).min.y >= c.row_rect(j - 1).max.y + CALL_GAP - 1e-3);
            }
        }
    }
    // Верхний сектор (косинус 0): там, где больше места.
    let right = Rect::from_min_max(pos2(-200.0, -300.0), pos2(400.0, 300.0));
    let left = Rect::from_min_max(pos2(-400.0, -300.0), pos2(200.0, 300.0));
    assert_eq!(callouts(0, 3, &d, Pos2::ZERO, right).side, 1.0);
    assert_eq!(callouts(0, 3, &d, Pos2::ZERO, left).side, -1.0);
    // Места справа меньше `CALL_MIN_ROOM` — слева.
    let narrow = Rect::from_min_max(
        pos2(-400.0, -300.0),
        pos2(d.r1 + d.call_offset + 50.0, 300.0),
    );
    let c = callouts(4, 3, &d, Pos2::ZERO, narrow);
    assert_eq!(c.side, -1.0, "{c:?}");
    // Боковой сектор не меняет сторону (указатель пересёк бы колесо), плашка
    // сужается до места.
    let c = callouts(2, 3, &d, Pos2::ZERO, narrow);
    assert_eq!(c.side, 1.0);
    assert!((c.rect.width() - 50.0).abs() < 1e-3, "{:?}", c.rect);
}

fn kids_for(s: usize, bounds: Rect, d: &WheelDims, seed: u32) -> Option<KidsGeom> {
    match (s as u32 * 7 + seed) % 4 {
        0 => None,
        1 => Some(KidsGeom::Tiles {
            k: s,
            n: 1 + (s + seed as usize) % 7,
        }),
        2 => Some(KidsGeom::Tiles { k: s, n: 3 }),
        _ => Some(KidsGeom::Callouts(callouts(
            s,
            1 + (s + seed as usize) % 7,
            d,
            Pos2::ZERO,
            bounds,
        ))),
    }
}

/// Оракул: те же правила R-W6–R-W8, записанные независимо — формами
/// (хиты `sector_hit`/`tile_hit`, восьмиугольники порогов) и перебором.
fn reference(
    v: Vec2,
    hot: Option<usize>,
    filled: usize,
    kids: &dyn Fn(usize) -> Option<KidsGeom>,
    d: &WheelDims,
    gesture: bool,
) -> Pick {
    let none = Pick::default();
    let filled = filled.min(8);
    if !(v.x.is_finite() && v.y.is_finite()) || filled == 0 {
        return none;
    }
    let hot = hot.filter(|&h| h < filled);
    let p = p2(v);
    let within = |a: f32| geom::octagon(Pos2::ZERO, a, 22.5).contains(p);
    let ang = angle_of(v);
    let far = !within(d.kid_r);
    let child = |s: usize| -> Option<usize> {
        match kids(s)? {
            KidsGeom::Tiles { k, n } => {
                if gesture {
                    if !far {
                        return None;
                    }
                    (0..n).find(|&j| {
                        let (b0, b1, _) = tile_wedge(k, j, n, d);
                        let a = angle_diff(ang, 0.5 * (b0 + b1));
                        a.abs() <= 0.5 * (b1 - b0)
                    })
                } else {
                    (0..n).find(|&j| tile_hit(k, j, n, d).contains(p))
                }
            }
            KidsGeom::Callouts(c) => {
                let rows = c.rows;
                if !gesture {
                    return (0..rows)
                        .find(|&j| c.row_rect(j).expand2(vec2(0.0, 0.5 * CALL_GAP)).contains(p));
                }
                if !far || rows == 0 {
                    return None;
                }
                let col = c.rect;
                let beyond = c.side * v.x >= c.side * col.center().x - 0.5 * col.width();
                let near =
                    v.y >= col.top() - 0.5 * d.call_h && v.y <= col.bottom() + 0.5 * d.call_h;
                if beyond && near {
                    return (0..rows).min_by(|&a, &b| {
                        let da = (v.y - c.row_rect(a).center().y).abs();
                        let db = (v.y - c.row_rect(b).center().y).abs();
                        da.total_cmp(&db)
                    });
                }
                let off = angle_diff(ang, sector_deg(c.sector));
                if off.abs() > 45.0 {
                    return None;
                }
                (0..rows).find(|&j| {
                    let lo = -45.0 + 90.0 * j as f32 / rows as f32;
                    let hi = -45.0 + 90.0 * (j + 1) as f32 / rows as f32;
                    off >= lo && (off < hi || j + 1 == rows)
                })
            }
        }
    };
    if let Some(h) = hot
        && let Some(j) = child(h)
    {
        return Pick {
            sector: Some(h),
            child: Some(j),
        };
    }
    if gesture && far {
        let nearest = (0..8).min_by(|&a, &b| {
            angle_diff(ang, sector_deg(a))
                .abs()
                .total_cmp(&angle_diff(ang, sector_deg(b)).abs())
        });
        let sec = nearest.unwrap_or(0);
        for s in [sec, (sec + 1) % 8, (sec + 7) % 8] {
            if s < filled
                && Some(s) != hot
                && let Some(j) = child(s)
            {
                return Pick {
                    sector: Some(s),
                    child: Some(j),
                };
            }
        }
    }
    if !within(d.r0) && within(d.switch_r) {
        let sec = (0..8)
            .min_by(|&a, &b| {
                angle_diff(ang, sector_deg(a))
                    .abs()
                    .total_cmp(&angle_diff(ang, sector_deg(b)).abs())
            })
            .unwrap_or(0);
        return Pick {
            sector: (sec < filled).then_some(sec),
            child: None,
        };
    }
    Pick {
        sector: hot.filter(|_| within(d.hyst_r)),
        child: None,
    }
}

#[test]
fn wheel_pick_matches_reference_impl() {
    let mut rng = Lcg(0x5EED_1234);
    let bounds = Rect::from_center_size(Pos2::ZERO, Vec2::splat(700.0));
    let (mut mismatches, mut with_child, mut with_sector) = (0, 0, 0);
    let total = 100_000;
    for i in 0..total {
        let k = if i % 3 == 0 { 0.8 } else { 1.0 };
        let d = WheelDims::new(k);
        let seed = rng.below(1000) as u32;
        let kids = |s: usize| kids_for(s, bounds, &d, seed);
        let v = vec2(rng.range(-320.0, 320.0), rng.range(-320.0, 320.0));
        let hot = match rng.below(11) {
            10 => None,
            9 => Some(11),
            h => Some(h % 8),
        };
        let filled = rng.below(10);
        let gesture = rng.below(2) == 0;
        let got = wheel_pick(v, hot, filled, &kids, &d, gesture);
        let want = reference(v, hot, filled, &kids, &d, gesture);
        if got != want {
            mismatches += 1;
            assert!(
                mismatches < 30,
                "{v:?} hot={hot:?} filled={filled} g={gesture}: {got:?} / {want:?}"
            );
        }
        with_child += usize::from(got.child.is_some());
        with_sector += usize::from(got.sector.is_some());
    }
    // Расхождения допустимы только на границах форм (точность `f32`).
    println!(
        "wheel_pick: {total} точек, расхождений {mismatches}, с ребёнком {with_child}, с сектором {with_sector}"
    );
    assert!(mismatches <= 10);
    assert!(with_child > 3_000 && with_sector > 20_000);
}

#[test]
fn hysteresis_keeps_hot_until_r1_plus_90() {
    let d = d1();
    let none = |_: usize| None;
    assert!((d.hyst_r - (WHEEL_R1 + 90.0)).abs() < 1e-3);
    for deg in [0.0_f32, 10.0, 22.0, 40.0, 60.0] {
        let mut r = 60.0_f32;
        while r < 400.0 {
            let v = u(deg) * r;
            let m = geom::oct_r(v);
            let got = wheel_pick(v, Some(2), 8, &none, &d, false);
            if m > d.r0 + 0.01 && m < d.switch_r - 0.01 {
                assert_eq!(got.sector, Some(sector_of_angle(deg)), "{deg} {m}");
            } else if m > d.switch_r + 0.01 && m < d.hyst_r - 0.01 {
                assert_eq!(got.sector, Some(2), "держится: {deg} {m}");
            } else if m > d.hyst_r + 0.01 {
                assert_eq!(got.sector, None, "{deg} {m}");
            }
            assert_eq!(got.child, None);
            r += 1.0;
        }
    }
    // Внутри хаба горячий держится (`oct_r < R0`).
    assert_eq!(
        wheel_pick(vec2(5.0, 5.0), Some(3), 8, &none, &d, false).sector,
        Some(3)
    );
    // Без горячего вне полосы — ничего.
    assert_eq!(
        wheel_pick(vec2(150.0, 0.0), None, 8, &none, &d, false),
        Pick::default()
    );
    // Дети держат горячий дальше гистерезиса: плитка на `K0..K1` под указателем.
    let tiles = |s: usize| (s == 2).then_some(KidsGeom::Tiles { k: 2, n: 3 });
    let p = wheel_pick(vec2(160.0, 0.0), Some(2), 8, &tiles, &d, false);
    assert_eq!((p.sector, p.child), (Some(2), Some(1)));
    // «Смах» за ободом: угол выбирает ребёнка без верхнего предела радиуса.
    let p = wheel_pick(vec2(900.0, 0.0), Some(2), 8, &tiles, &d, true);
    assert_eq!((p.sector, p.child), (Some(2), Some(1)));
    let p = wheel_pick(vec2(900.0, 0.0), Some(2), 8, &tiles, &d, false);
    assert_eq!(p, Pick::default());
}

#[test]
fn wheel_clamped_to_tiny_host() {
    let d = d1();
    for style in [ChildrenStyle::Tiles, ChildrenStyle::Callouts] {
        let side = match style {
            ChildrenStyle::Tiles => d.side(),
            ChildrenStyle::Callouts => d.side_callouts(),
        };
        // Рамка вмещает колесо: оно в рамке для любого центра.
        let host = Rect::from_min_size(pos2(10.0, 20.0), Vec2::splat(side + 100.0));
        for c in [
            pos2(0.0, 0.0),
            pos2(10.0, 20.0),
            host.center(),
            pos2(1e9, -1e9),
        ] {
            let q = wheel_clamp(c, &d, style, false, host);
            assert!(
                host.contains_rect(Rect::from_center_size(q, Vec2::splat(side))),
                "{style:?} {c:?} -> {q:?}"
            );
        }
        // Меньше колеса, пусто, не число: центр рамки, конечно.
        for h in [
            Rect::from_min_size(Pos2::ZERO, Vec2::splat(200.0)),
            Rect::from_min_size(pos2(5.0, 5.0), Vec2::ZERO),
            Rect::NOTHING,
            Rect::from_min_max(pos2(f32::NAN, 0.0), pos2(100.0, f32::INFINITY)),
        ] {
            for c in [pos2(0.0, 0.0), pos2(f32::NAN, 3.0), pos2(199.0, 199.0)] {
                let q = wheel_clamp(c, &d, style, false, h);
                assert!(q.x.is_finite() && q.y.is_finite(), "{h:?} {c:?} -> {q:?}");
            }
        }
        let h = Rect::from_min_size(Pos2::ZERO, Vec2::splat(200.0));
        assert_eq!(wheel_clamp(pos2(0.0, 0.0), &d, style, false, h), h.center());
    }
    // Степень вырождения размеров: формы остаются конечными.
    for k in [0.0, 1e-9, f32::NAN, -1.0, f32::INFINITY] {
        let s = WheelDims::new(k);
        for i in 0..8 {
            for p in [
                sector_hit(i, &s),
                sector_drawn(i, &s),
                tile_hit(i, 0, 3, &s),
                tile_drawn(i, 2, 3, &s),
            ] {
                assert!(
                    p.points()
                        .iter()
                        .all(|q| q.x.is_finite() && q.y.is_finite())
                );
            }
        }
        let c = callouts(
            1,
            4,
            &s,
            Pos2::ZERO,
            Rect::from_center_size(Pos2::ZERO, Vec2::splat(300.0)),
        );
        assert!(c.rect.is_finite(), "{k}: {c:?}");
    }
}

#[test]
fn garbage_pick_is_none() {
    let d = d1();
    let tiles = |s: usize| Some(KidsGeom::Tiles { k: s, n: 3 });
    let none = Pick::default();
    for g in [false, true] {
        assert_eq!(
            wheel_pick(vec2(f32::NAN, 1.0), Some(1), 8, &tiles, &d, g),
            none
        );
        assert_eq!(
            wheel_pick(vec2(1.0, f32::INFINITY), Some(1), 8, &tiles, &d, g),
            none
        );
        assert_eq!(
            wheel_pick(vec2(100.0, 0.0), Some(2), 0, &tiles, &d, g),
            none
        );
        // Горячий вне занятых позиций — как без горячего.
        assert_eq!(
            wheel_pick(vec2(300.0, 0.0), Some(7), 3, &tiles, &d, g),
            wheel_pick(vec2(300.0, 0.0), None, 3, &tiles, &d, g)
        );
        assert_eq!(
            wheel_pick(vec2(300.0, 0.0), Some(40), 8, &|_| None, &d, g),
            none
        );
        // Пустая позиция под указателем в полосе — ничего.
        assert_eq!(
            wheel_pick(vec2(0.0, 100.0), None, 3, &|_| None, &d, g),
            none
        );
    }
    // Все 8 занятых: центр между секторами — по углу.
    assert_eq!(
        wheel_pick(vec2(0.0, -100.0), None, 8, &|_| None, &d, false).sector,
        Some(0)
    );
    // Мусор в размерах не ломает выбор.
    let s = WheelDims::new(f32::NAN);
    let _ = wheel_pick(vec2(10.0, 10.0), Some(1), 8, &tiles, &s, true);
}

#[test]
fn arrangement_neighbors_and_params() {
    use crate::arrange::{Arrangement, Dir, Nav, NavHint, Params};
    use crate::style::RadialStyle;
    let st = RadialStyle::from_visuals(&egui::Visuals::dark());
    let p = Params::new(pos2(300.0, 300.0), 364.0, &st);
    let arr = WheelArrangement;
    assert_eq!(
        (arr.base_side(), arr.fit_capacity(&p), arr.kids_page()),
        (WHEEL_BASE, 8, Some(7))
    );
    let mut slots = Vec::new();
    arr.layout(5, &Params { scale: 1.0, ..p }, &mut slots);
    assert_eq!(slots.len(), 5);
    let open = NavHint {
        open: Some(2),
        ..NavHint::default()
    };
    let none = NavHint::default();
    assert_eq!(arr.neighbor(&slots, 0, Dir::Left, none), Nav::Slot(4));
    assert_eq!(arr.neighbor(&slots, 4, Dir::Right, none), Nav::Slot(0));
    assert_eq!(arr.neighbor(&slots, 2, Dir::Up, open), Nav::IntoChips);
    assert_eq!(arr.neighbor(&slots, 1, Dir::Up, open), Nav::None);
    assert_eq!(arr.neighbor(&slots, 2, Dir::Down, open), Nav::None);
    assert_eq!(arr.neighbor(&slots, 9, Dir::Left, none), Nav::None);
    assert_eq!(arr.neighbor(&[], 0, Dir::Left, none), Nav::None);
    // Дети: ↑ следующий, ↓ предыдущий, с первого — к сектору.
    assert_eq!(arr.chip_neighbor(0, 3, Dir::Up), Nav::Chip(1));
    assert_eq!(arr.chip_neighbor(2, 3, Dir::Up), Nav::None);
    assert_eq!(arr.chip_neighbor(2, 3, Dir::Down), Nav::Chip(1));
    assert_eq!(arr.chip_neighbor(0, 3, Dir::Down), Nav::OutOfChips);
    assert_eq!(arr.chip_neighbor(0, 3, Dir::Left), Nav::Chip(2));
    assert_eq!(arr.chip_neighbor(9, 3, Dir::End), Nav::Chip(2));
    assert_eq!(arr.chip_neighbor(0, 0, Dir::Up), Nav::None);
    // Умолчание трейта — по кругу.
    let orbit = crate::arrange::OrbitArrangement;
    assert_eq!(orbit.chip_neighbor(0, 3, Dir::Up), Nav::Chip(2));
    assert_eq!(orbit.chip_neighbor(2, 3, Dir::Down), Nav::Chip(0));
    // Хаб и карточка: карточка внутри хаба.
    let d = d1();
    let decor = arr.decor(&Params { scale: 1.0, ..p });
    let Shape::Poly(hub) = decor.hub else {
        panic!("хаб — восьмиугольник");
    };
    assert_eq!(hub.points().len(), 8);
    let card = decor.card.expect("карточка в хабе");
    for c in [
        card.left_top(),
        card.right_top(),
        card.left_bottom(),
        card.right_bottom(),
    ] {
        assert!(hub.contains(c), "{c:?}");
    }
    assert!(card.width() <= 2.0 * d.hub_a + 1e-3);
}

// ---------------------------------------------------------------------------
// Подложка (§9.5, п. 11)
// ---------------------------------------------------------------------------

/// Подложка с центром в `c`: контур и части.
fn plate_of(
    d: &WheelDims,
    c: Pos2,
    count: usize,
    tiles: Option<(usize, usize)>,
) -> (Plate, Vec<Poly>) {
    let mut outline = None;
    let mut parts = Vec::new();
    wheel_plate(d, c, count, tiles, &mut outline, &mut |q| parts.push(q));
    let o = outline.unwrap_or_else(|| panic!("контур: count {count}, tiles {tiles:?}, k {}", d.k));
    (o, parts)
}

fn area(pts: &[Pos2]) -> f32 {
    0.5 * (0..pts.len())
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            a.x * b.y - a.y * b.x
        })
        .sum::<f32>()
        .abs()
}

/// Нарисованные формы колеса (сектора с зазором, центр, плитки) в `c`.
fn drawn_shapes(d: &WheelDims, c: Pos2, count: usize, tiles: Option<(usize, usize)>) -> Vec<Poly> {
    let mut v: Vec<Poly> = (0..count).map(|i| at(sector_drawn(i, d), c)).collect();
    v.push(at(hub_poly(d), c));
    if let Some((k, n)) = tiles {
        v.extend((0..n).map(|j| at(tile_drawn(k, j, n, d), c)));
    }
    v
}

/// Случай подложки: масштаб, число мест, `(сектор, плиток)`.
type PlateCase = (f32, usize, Option<(usize, usize)>);

/// Все случаи: масштабы, число мест, сектор и число плиток.
fn plate_cases() -> Vec<PlateCase> {
    let mut out = Vec::new();
    for k in [0.35_f32, 0.6, 0.79, 0.8, 1.0] {
        for count in 1..=WHEEL_SLOTS {
            out.push((k, count, None));
            for s in 0..count {
                for n in 1..=TILES_MAX {
                    out.push((k, count, Some((s, n))));
                }
            }
        }
    }
    out
}

/// Подложка — простой контур не длиннее `PLATE_MAX`, содержит каждую
/// форму (сектора, центр, плитки) с отступом не меньше `pad` (оракул —
/// расстояние вершин форм до рёбер контура), и отступ ровный: ни одна точка
/// контура не дальше `pad + gap/2` от ближайшей формы (у углов
/// восьмиугольника фаска стоит в `p` от вершины клетки без зазора, а
/// вершины секторов — на `gap/2` от луча). Части точно покрывают контур:
/// сумма площадей равна площади контура, каждая вершина части — центр
/// колеса или **побитово** вершина контура (швы соседних частей общие).
#[test]
fn plate_contains_shapes_with_even_margin_and_parts_tile_it() {
    let c = pos2(400.3, 300.7);
    let mut worst_far = 0.0_f32;
    let mut most = 0;
    for (k, count, tiles) in plate_cases() {
        let d = WheelDims::new(k);
        let (o, parts) = plate_of(&d, c, count, tiles);
        let pts = o.points();
        most = most.max(pts.len());
        assert!(pts.len() <= geom::PLATE_MAX);
        let shapes = drawn_shapes(&d, c, count, tiles);
        for s in &shapes {
            for &v in s.points() {
                assert!(
                    o.contains(v),
                    "k {k} count {count} {tiles:?}: вершина {v:?} вне"
                );
                let m = edge_dist(pts, v);
                assert!(
                    m >= d.pad - 5e-3,
                    "k {k} count {count} {tiles:?}: отступ {m}"
                );
            }
        }
        // Ровность: точки рёбер контура не дальше `pad + gap/2` от форм —
        // кроме перемычки к центру под плитками над пустой позицией (клин
        // шире занятых секторов у края, `count < 8`): там форм нет.
        let overhang = tiles.is_some_and(|(s, n)| {
            let w = tiles_wedge(n, &d);
            let a = sector_deg(s) + 90.0;
            count < WHEEL_SLOTS && (a - 0.5 * w < -22.5 || a + 0.5 * w > 45.0 * count as f32 - 22.5)
        });
        for i in (0..pts.len()).filter(|_| !overhang) {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            for t in 0..=8 {
                let q = a.lerp(b, t as f32 / 8.0);
                let near = shapes
                    .iter()
                    .map(|s| {
                        if s.contains(q) {
                            0.0
                        } else {
                            edge_dist(s.points(), q)
                        }
                    })
                    .fold(f32::INFINITY, f32::min);
                worst_far = worst_far.max(near - d.pad);
                assert!(
                    near <= d.pad + 0.5 * d.gap + 0.05,
                    "k {k} count {count} {tiles:?}: точка контура {q:?} в {near} от форм"
                );
            }
        }
        let sum: f32 = parts.iter().map(|p| area(p.points())).sum();
        let whole = area(pts);
        assert!(
            (sum - whole).abs() <= 1e-4 * whole,
            "k {k} count {count} {tiles:?}: части {sum} против {whole}"
        );
        for p in &parts {
            for &v in p.points() {
                assert!(
                    v == c || pts.contains(&v),
                    "k {k} count {count} {tiles:?}: вершина части {v:?} не на контуре"
                );
            }
        }
    }
    eprintln!(
        "подложка: вершин контура не больше {most}, отступ сверх pad не больше {worst_far:.3}"
    );
}

/// Без плиток и с восемью местами подложка — восьмиугольник апофемы
/// `R1 + pad` с фаской у каждой вершины (16 вершин, макет v7); ступень под
/// плитками выходит на `K1 + pad` по оси сектора и входит в квадрат
/// прижима; у пустых позиций — только оффсет центра.
#[test]
fn plate_shape_matches_mockup() {
    let d = d1();
    let (o, parts) = plate_of(&d, Pos2::ZERO, 8, None);
    assert_eq!(o.points().len(), 16, "{:?}", o.points());
    assert!(parts.len() >= 3);
    let reach = |o: &Plate, deg: f32| {
        let u = Vec2::angled(deg.to_radians());
        o.points()
            .iter()
            .map(|p| p.to_vec2().dot(u))
            .fold(f32::MIN, f32::max)
    };
    for i in 0..8 {
        let r = reach(&o, sector_deg(i));
        assert!((r - (d.r1 + d.pad)).abs() < 1e-3, "сектор {i}: {r}");
    }
    // Ступень под плитками сектора 2 (ось — вправо).
    let (o, _) = plate_of(&d, Pos2::ZERO, 8, Some((2, 3)));
    let r = reach(&o, 0.0);
    assert!((r - (d.k1 + d.pad)).abs() < 5e-3, "ступень {r}");
    assert!(r <= 0.5 * d.side_plate() + 1e-3, "прижим вмещает ступень");
    eprintln!("сторона прижима с подложкой при k = 1: {}", d.side_plate());
    let mut tight = [0.0_f32; 101];
    for (s, n, k) in (0..8).flat_map(|s| {
        (1..=TILES_MAX).flat_map(move |n| [0.35_f32, 0.6, 0.8, 1.0].map(|k| (s, n, k)))
    }) {
        let d = WheelDims::new(k);
        {
            let (o, _) = plate_of(&d, Pos2::ZERO, 8, Some((s, n)));
            let b = o.bounds();
            let h = 0.5 * d.side_plate() + 1e-3;
            assert!(
                b.min.x >= -h && b.max.x <= h && b.min.y >= -h && b.max.y <= h,
                "сектор {s}, плиток {n}, k {k}: {b:?} вне {h}"
            );
            tight[(k * 100.0) as usize % 101] = tight[(k * 100.0) as usize % 101]
                .max(b.max.x.max(b.max.y).max(-b.min.x).max(-b.min.y));
        }
    }
    // Прижим не шире нужного: наибольший вынос контура при каждом `k` — в
    // пределах 0,5 pt от половины стороны прижима.
    for k in [0.35_f32, 0.6, 0.8, 1.0] {
        let h = 0.5 * WheelDims::new(k).side_plate();
        let got = tight[(k * 100.0) as usize % 101];
        assert!(h - got <= 0.5, "k {k}: прижим {h}, вынос {got}");
    }
    // Пять мест: у пустой позиции 6 — только оффсет центра (`hub_a + pad`).
    let (o, _) = plate_of(&d, Pos2::ZERO, 5, None);
    let r = reach(&o, sector_deg(6));
    assert!(
        (r - (d.hub_a + d.pad)).abs() < 1e-3,
        "пустая позиция 6: {r}"
    );
}

/// Мусор и пустое колесо: без подложки, без паники.
#[test]
fn plate_garbage_is_none() {
    let d = d1();
    let mut o = None;
    let mut n = 0;
    wheel_plate(&d, Pos2::ZERO, 0, None, &mut o, &mut |_| n += 1);
    assert!(o.is_none() && n == 0);
    wheel_plate(
        &d,
        pos2(f32::NAN, 1.0),
        8,
        Some((9, 3)),
        &mut o,
        &mut |_| {
            n += 1;
        },
    );
    assert!(
        o.is_some(),
        "мусорный центр — к нулю, сектор вне занятых — без ступени"
    );
    let d = WheelDims::new(f32::NAN);
    wheel_plate(&d, Pos2::ZERO, 99, Some((0, 99)), &mut o, &mut |_| ());
    assert!(o.is_some());
}

/// Раскладка: `backdrop` — подложка без ступени, дети `Tiles` — контур со
/// ступенью в `ChildDeco::plate`; `plate = false` — подложки нет нигде; у
/// выносок ступени нет.
#[test]
fn arrangement_backdrop_and_tiles_plate() {
    use crate::arrange::{Arrangement, Backdrop, ChildDeco, ChildIn, Params};
    use crate::style::RadialStyle;
    let st = RadialStyle::from_visuals(&egui::Visuals::dark());
    let c = pos2(300.0, 300.0);
    let p = Params {
        scale: 1.0,
        count: 8,
        ..Params::new(c, 364.0, &st)
    };
    let arr = WheelArrangement;
    let mut b = Backdrop::default();
    arr.backdrop(&p, &mut b);
    let base = b.outline.expect("подложка");
    assert_eq!(base.points().len(), 16);
    let mut slots = Vec::new();
    arr.layout(8, &p, &mut slots);
    let cin = ChildIn {
        slot: &slots[2],
        slot_index: 2,
        count: 3,
        width: &|_| 0.0,
        kind: &|_| crate::arrange::ChildKind::Action,
        style: &st,
        bounds: Rect::from_center_size(c, Vec2::splat(800.0)),
    };
    let mut out = Vec::new();
    let mut deco = ChildDeco::default();
    arr.children(&cin, &p, &mut out, &mut deco);
    assert_eq!(out.len(), 3);
    let step = deco.plate.expect("ступень");
    assert!(step.points().len() > base.points().len());
    assert!(!deco.plate_parts.is_empty());
    let off = Params { plate: false, ..p };
    arr.backdrop(&off, &mut b);
    assert!(b.outline.is_none() && b.parts.is_empty());
    let mut deco = ChildDeco::default();
    arr.children(&cin, &off, &mut out, &mut deco);
    assert!(deco.plate.is_none() && deco.plate_parts.is_empty());
    let call = Params {
        children: ChildrenStyle::Callouts,
        ..p
    };
    let mut deco = ChildDeco::default();
    arr.children(&cin, &call, &mut out, &mut deco);
    assert!(deco.plate.is_none());
}

/// Масштаб встроенного колеса (`fit_k`): нарисованное (подложка со
/// ступенью или плитки) ложится в квадрат `d`, масштаб — наибольший такой
/// (на 0,3 % больше уже не помещается), не больше `k0`, не убывает с `d`;
/// мусор — `k0`, без не конечных чисел.
#[test]
fn fit_k_fits_drawn_wheel_into_square() {
    for plate in [true, false] {
        let mut prev = 0.0_f32;
        let mut d = 20.0_f32;
        while d < 600.0 {
            let k0 = (d / WHEEL_BASE).min(1.0);
            let k = fit_k(d, k0, plate, WheelGeom::default());
            assert!(k.is_finite() && k > 0.0 && k <= k0, "d {d}: k {k}, k0 {k0}");
            let side = WheelDims::new(k).side_drawn(plate);
            if k > FIT_K_MIN {
                assert!(side <= d + 1e-3, "плита {plate}, d {d}: сторона {side}");
            }
            // Ниже `k = 1/3` колесо — кнопка-хаб (класс `Hub`), подложки нет.
            if k < k0 && k > 1.0 / 3.0 {
                let more = WheelDims::new(k * 1.003).side_drawn(plate);
                assert!(more > d, "плита {plate}, d {d}: k {k} не наибольший");
            }
            assert!(
                k <= 1.0 / 3.0 || k >= prev - 1e-6,
                "плита {plate}, d {d}: k {k} < {prev}"
            );
            prev = k;
            d += 1.7;
        }
        // Квадрат 480 вмещает колесо с подложкой целиком — масштаб 1.
        assert_eq!(fit_k(480.0, 1.0, plate, WheelGeom::default()), 1.0);
    }
    for junk in [f32::NAN, f32::INFINITY, -5.0, 0.0] {
        assert_eq!(fit_k(junk, 0.7, true, WheelGeom::default()), 0.7, "{junk}");
    }
    assert!(fit_k(1.0, 0.002, true, WheelGeom::default()).is_finite());
    assert!(
        fit_k(300.0, f32::NAN, true, WheelGeom::default()).is_nan(),
        "мусорный k0 — как есть"
    );
}

/// Память подложки, стороны прижима и `fit_k` (аудит A2): три центра (тяга
/// HUD, прокрутка, несколько колёс) и два масштаба (popup и HUD) по очереди —
/// пересчётов не больше, чем различных ключей без центра.
#[test]
fn wheel_memos_survive_moving_centres_and_two_scales() {
    // Свои масштабы, чтобы не попасть в память, нагретую другими тестами потока.
    let dims = [WheelDims::new(0.8137), WheelDims::new(0.9173)];
    let centres = [pos2(200.0, 200.0), pos2(431.5, 288.25), pos2(-40.0, 977.0)];
    MISSES.with(|m| m.set([0; 3]));
    let mut first: Vec<Option<(Plate, Vec<Poly>)>> = vec![None; 2];
    for i in 0..100 {
        let d = &dims[i % 2];
        let c = centres[i % 3];
        let (o, parts) = plate_of(d, c, 8, Some((2, 5)));
        // Тот же результат, что у пересчёта в этом центре (сдвиг запомненного).
        let shift = c - centres[0];
        match &first[i % 2] {
            None if i % 3 == 0 => first[i % 2] = Some((o, parts)),
            Some((o0, p0)) => {
                for (a, b) in o.points().iter().zip(o0.points()) {
                    assert!((*a - (*b + shift)).length() < 1e-3, "контур сдвинут");
                }
                assert_eq!(parts.len(), p0.len(), "число частей");
            }
            None => {}
        }
        let _ = d.side_plate();
        let _ = fit_k([300.0, 377.0][i % 2], 1.0, true, WheelGeom::default());
    }
    let [plate, side, fit] = MISSES.with(std::cell::Cell::get);
    assert!(plate <= 2, "подложка: {plate} пересчётов на 2 ключа");
    assert!(side <= 2, "сторона прижима: {side} пересчётов на 2 ключа");
    assert!(fit <= 2, "fit_k: {fit} пересчётов на 2 ключа");
}

// ---------------------------------------------------------------------------
// Пропорции (`WheelGeom`, R-W10)
// ---------------------------------------------------------------------------

/// Приведение пропорций: умолчание — прежние числа побитово; мусор —
/// умолчание параметра; плитки в `30..=82`, центр в `40..=R1 − 52`; сектор
/// не мельче 48 pt при любом сочетании; габарит (`K1`, сторона квадрата) от
/// пропорций не зависит.
#[test]
fn geom_sanitized_and_footprint_fixed() {
    let d = WheelDims::of(1.0, WheelGeom::default());
    assert_eq!(d, WheelDims::new(1.0));
    assert_eq!((d.hub_a, d.r0, d.r1, d.k1), (54.0, 58.0, 132.0, 178.0));
    assert_eq!(
        (d.switch_r, d.hyst_r, d.gesture_min, d.side_callouts()),
        (146.0, 222.0, 50.0, 456.0)
    );
    assert_eq!(
        WheelGeom::new(f32::NAN, f32::INFINITY),
        WheelGeom::default()
    );
    let junk = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -5.0,
        0.0,
        39.0,
        40.0,
        54.0,
        80.0,
        81.0,
        1e9,
    ];
    for &h in &junk {
        for &t in &junk {
            let g = WheelGeom::new(h, t);
            // Хорды — при `k = 1` (зазор не масштабируется: при малом `k`
            // полоса плиток вырождается и без пропорций, класс там `Hub`).
            let d = WheelDims::of(1.0, g);
            let ctx = format!("центр {h}, плитки {t}: {d:?}");
            let tile = d.k1 - d.k0;
            assert!(
                (WHEEL_TILE_MIN - 1e-4..=WHEEL_TILE_MAX + 1e-4).contains(&tile),
                "{ctx}"
            );
            assert!(d.hub_a >= WHEEL_HUB_MIN - 1e-4, "{ctx}");
            assert!(d.r1 - d.r0 >= WHEEL_SECTOR_MIN - 1e-4, "{ctx}");
            assert!(d.r0 > d.hub_a && d.k0 > d.r1 && d.k1 > d.k0, "{ctx}");
            assert!(d.gesture_min > 0.0 && d.switch_r > d.r1, "{ctx}");
            for k in [0.01_f32, 0.5, 0.79, 1.0] {
                let d = WheelDims::of(k, g);
                let ctx = format!("центр {h}, плитки {t}, k {k}: {d:?}");
                for x in [d.r0, d.r1, d.hub_a, d.k0, d.k1, d.switch_r, d.hyst_r] {
                    assert!(x.is_finite() && x > 0.0, "{ctx}");
                }
                assert_eq!(d.k1, WHEEL_K1 * d.k, "{ctx}");
                assert_eq!(d.side(), WheelDims::new(k).side(), "{ctx}");
            }
        }
    }
}

/// Хиты секторов с любыми пропорциями покрывают полосу `R0..R1` без зазоров
/// (оракул — `wheel_pick` по углу и радиусу против принадлежности
/// многоугольнику хита), центр лежит внутри `R0`, плитки — в `K0..K1`.
#[test]
fn geom_hits_match_pick() {
    for g in [
        WheelGeom::new(40.0, 30.0),
        WheelGeom::new(80.0, 42.0),
        WheelGeom::new(40.0, 82.0),
        WheelGeom::new(60.0, 56.0),
    ] {
        let d = WheelDims::of(1.0, g);
        let none = |_: usize| None;
        for step in 0..720 {
            // Мимо самих лучей-границ (точка на луче — общая у двух хитов).
            let a = step as f32 * 0.5 + 0.25;
            // Мера радиуса — апофема (`oct_r`): точка на апофеме `r` под
            // углом `off` от оси сектора лежит на `r / cos(off)`.
            let off = (a + 90.0 + 22.5).rem_euclid(45.0) - 22.5;
            for r in [d.r0 + 0.5, 0.5 * (d.r0 + d.r1), d.r1 - 0.5] {
                let v = u(a) * (r / off.to_radians().cos());
                let pick = wheel_pick(v, None, 8, &none, &d, false);
                let s = pick.sector.expect("сектор под точкой полосы");
                assert!(
                    sector_hit(s, &d).contains(p2(v)),
                    "{g:?}: угол {a}, r {r}: сектор {s}"
                );
            }
        }
        for p in hub_poly(&d).points() {
            assert!(geom::oct_r(p.to_vec2()) <= d.r0 - d.gap + 1e-3, "{g:?}");
        }
        for n in 1..=TILES_MAX {
            for j in 0..n {
                for p in tile_hit(1, j, n, &d).points() {
                    let x = geom::oct_r(p.to_vec2());
                    assert!(x >= d.k0 - 1e-2, "{g:?}: плитка {j}/{n} {x}");
                }
            }
        }
    }
}

/// Память потока различает пропорции: подложка, сторона прижима и `fit_k`
/// для двух пропорций при одном масштабе — каждая своя (как без памяти).
/// Ключ без пропорций отдавал бы второй подложке контур первой.
#[test]
fn geom_memo_keys_include_proportions() {
    let k = 0.8231;
    let ga = WheelGeom::new(40.0, 30.0);
    let gb = WheelGeom::new(80.0, 42.0);
    let outline = |g: WheelGeom, cached: bool| {
        let d = WheelDims::of(k, g);
        let mut o = None;
        if cached {
            wheel_plate(&d, Pos2::ZERO, 8, Some((2, 3)), &mut o, &mut |_| {});
        } else {
            wheel_plate_uncached(&d, Pos2::ZERO, 8, Some((2, 3)), &mut o, &mut |_| {});
        }
        o.map(|p| p.points().to_vec())
    };
    let (a, b) = (outline(ga, true), outline(gb, true));
    assert_ne!(a, b, "разные пропорции — разные подложки");
    assert_eq!(a, outline(ga, false));
    assert_eq!(b, outline(gb, false));
    assert_eq!(outline(gb, true), outline(gb, false));
    for g in [ga, gb, ga] {
        let d = WheelDims::of(k, g);
        assert_eq!(d.side_plate(), d.side_plate_uncached(), "{g:?}");
    }
    for g in [ga, gb, ga] {
        let fit = fit_k(300.0, 1.0, true, g);
        assert!(
            WheelDims::of(fit, g).side_drawn(true) <= 300.0 + 1e-3,
            "{g:?}"
        );
    }
}
