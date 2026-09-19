//! Тесты раскладки (чистый модуль, без egui-кадра).

mod common;

use common::{Lcg, gen_cfg};
use egui::{Pos2, Rect, Vec2};
use egui_graph::config::{Direction, EdgeStyle, LayoutConfig, LayoutKind};
use egui_graph::layout::{LayoutEdge, LayoutInput, LayoutResult, layout};
use egui_graph::{EdgeKind, Graph, NodeId};

/// Размеры узлов как их измерил бы виджет (без шрифтов).
fn sizes_of(g: &Graph<u64>) -> (Vec<Vec2>, Vec<bool>, Vec<Option<Pos2>>) {
    let n = g
        .nodes()
        .map(|(id, _)| id.slot() as usize + 1)
        .max()
        .unwrap_or(0);
    let mut sizes = vec![Vec2::ZERO; n];
    let mut alive = vec![false; n];
    let mut pos = vec![None; n];
    for (id, node) in g.nodes() {
        let w = 60.0 + 7.0 * node.body.max_chars().max(node.title.len() as u32) as f32;
        let h = 22.0 + 16.0 * node.body.line_count() as f32;
        sizes[id.slot() as usize] = Vec2::new(w, h);
        alive[id.slot() as usize] = true;
        pos[id.slot() as usize] = node.pos;
    }
    (sizes, alive, pos)
}

fn edges_of(g: &Graph<u64>) -> Vec<LayoutEdge> {
    g.edges()
        .map(|(id, e)| LayoutEdge {
            id: id.slot(),
            from: e.from.slot(),
            to: e.to.slot(),
            from_port: e.from_port,
            to_port: e.to_port,
            order: match e.kind {
                EdgeKind::True => 0,
                EdgeKind::False => 1,
                EdgeKind::Flow => 2,
                EdgeKind::Custom(c) => 3 + c,
            },
        })
        .collect()
}

fn run(g: &Graph<u64>, cfg: &LayoutConfig) -> LayoutResult {
    let (sizes, alive, pos) = sizes_of(g);
    let edges = edges_of(g);
    layout(&LayoutInput {
        sizes: &sizes,
        alive: &alive,
        edges: &edges,
        entry: g.entry().map(|e| e.slot()),
        cfg,
        manual_pos: &pos,
    })
}

fn rect(res: &LayoutResult, id: NodeId) -> Rect {
    res.rects[id.slot() as usize]
}

fn path_of<'a>(res: &'a LayoutResult, edge_slot: u32) -> &'a [Pos2] {
    let p = res
        .paths
        .iter()
        .find(|p| p.edge == edge_slot)
        .expect("нет маршрута");
    res.path_points(p)
}

fn node(g: &mut Graph<u64>, title: &str, lines: usize) -> NodeId {
    g.node_builder(0)
        .title(title)
        .body(|b| {
            for i in 0..lines {
                b.line(i as u64).mono("nop", egui::Color32::WHITE);
            }
        })
        .finish()
}

#[test]
fn empty_and_single() {
    let g: Graph<u64> = Graph::new();
    let res = run(&g, &LayoutConfig::default());
    assert!(res.rects.is_empty());
    assert!(res.paths.is_empty());
    assert_eq!(res.bounds, Rect::NOTHING);

    let mut g: Graph<u64> = Graph::new();
    let a = node(&mut g, "a", 3);
    let res = run(&g, &LayoutConfig::default());
    let r = rect(&res, a);
    assert!(r.width() > 0.0 && r.height() > 0.0);
    assert_eq!(res.layers.len(), 1);
    assert_eq!(res.order, vec![a.slot()]);
    assert_eq!(res.bounds, r);
}

#[test]
fn diamond_true_left_false_right_same_layer() {
    let mut g: Graph<u64> = Graph::new();
    let a = node(&mut g, "a", 2);
    let b = node(&mut g, "b", 2);
    let c = node(&mut g, "c", 2);
    let d = node(&mut g, "d", 2);
    g.connect(a, b, EdgeKind::False);
    let e_ac = g.connect(a, c, EdgeKind::True).unwrap();
    g.connect(b, d, EdgeKind::Flow);
    g.connect(c, d, EdgeKind::Flow);
    let res = run(&g, &LayoutConfig::default());
    let (ra, rb, rc, rd) = (rect(&res, a), rect(&res, b), rect(&res, c), rect(&res, d));
    assert!(rc.max.x <= rb.min.x, "True левее False: {rc:?} vs {rb:?}");
    assert!((rb.min.y - rc.min.y).abs() < 1e-3, "ветви на одном слое");
    assert!(
        ra.max.y < rb.min.y && rb.max.y < rd.min.y,
        "слои сверху вниз"
    );
    let mid = (rb.center().x + rc.center().x) * 0.5;
    assert!(
        (ra.center().x - mid).abs() < 2.0,
        "родитель по центру ветвей"
    );
    assert!((rd.center().x - mid).abs() < 2.0);
    // Порты: рёбра из a стартуют из разных x, True — левее.
    let p_ac = path_of(&res, e_ac.slot());
    assert!(p_ac[0].x < ra.center().x);
    assert!((p_ac[0].y - ra.max.y).abs() < 1e-3, "старт на нижней грани");
    assert_eq!(res.layers.len(), 3);
    assert_eq!(res.layer_of[d.slot() as usize], 2);
}

#[test]
fn cycle_back_edge_routes_left_of_nodes() {
    let mut g: Graph<u64> = Graph::new();
    let a = node(&mut g, "a", 1);
    let b = node(&mut g, "b", 1);
    let c = node(&mut g, "c", 1);
    g.connect(a, b, EdgeKind::Flow);
    g.connect(b, c, EdgeKind::Flow);
    let back = g.connect(c, a, EdgeKind::Flow).unwrap();
    let res = run(&g, &LayoutConfig::default());
    let p = res.paths.iter().find(|p| p.edge == back.slot()).unwrap();
    assert!(p.reversed);
    let pts = res.path_points(p);
    let min_node_x = [a, b, c]
        .iter()
        .map(|id| rect(&res, *id).min.x)
        .fold(f32::INFINITY, f32::min);
    assert!(
        pts.iter().any(|q| q.x < min_node_x),
        "обратное ребро идёт во внешнем канале слева"
    );
    // Стрелка — в верхнюю грань a.
    assert!((p.arrow.0.y - rect(&res, a).min.y).abs() < 1e-3);
    assert!(p.arrow.1.y > 0.0);
    // bounds включают канал.
    assert!(res.bounds.min.x < min_node_x);
}

#[test]
fn long_edge_dummies_are_straight() {
    // a→b→c→d и a→d: длинное ребро через два слоя — вертикальный участок
    // между слоями 1 и 2 без горизонтальных отрезков.
    let mut g: Graph<u64> = Graph::new();
    let a = node(&mut g, "a", 1);
    let b = node(&mut g, "b", 1);
    let c = node(&mut g, "c", 1);
    let d = node(&mut g, "d", 1);
    g.connect(a, b, EdgeKind::Flow);
    g.connect(b, c, EdgeKind::Flow);
    g.connect(c, d, EdgeKind::Flow);
    let long = g.connect(a, d, EdgeKind::True).unwrap();
    let mut cfg = LayoutConfig::default();
    cfg.edge_radius = 0.0;
    let res = run(&g, &cfg);
    let pts = path_of(&res, long.slot());
    let rb = rect(&res, b);
    let rc = rect(&res, c);
    // Точки внутри полосы слоёв b..c должны иметь одинаковый x.
    let inside: Vec<&Pos2> = pts
        .iter()
        .filter(|p| p.y > rb.min.y && p.y < rc.max.y)
        .collect();
    assert!(!inside.is_empty(), "{pts:?}");
    let x0 = inside[0].x;
    assert!(inside.iter().all(|p| (p.x - x0).abs() < 1e-3), "{pts:?}");
    // Ребро не проходит сквозь b и c.
    for p in pts {
        assert!(
            !rb.contains(*p) && !rc.contains(*p),
            "маршрут сквозь узел: {p:?}"
        );
    }
}

#[test]
fn no_overlaps_on_random_graph() {
    let g = gen_cfg(300, 7);
    let res = run(&g, &LayoutConfig::default());
    let rects: Vec<Rect> = g.nodes().map(|(id, _)| rect(&res, id)).collect();
    for i in 0..rects.len() {
        for j in (i + 1)..rects.len() {
            assert!(
                !rects[i].intersects(rects[j]),
                "наложение {i} и {j}: {:?} / {:?}",
                rects[i],
                rects[j]
            );
        }
    }
    // Каждое ребро имеет маршрут и стрелку у грани цели.
    assert_eq!(res.paths.len(), g.edge_count());
    for p in &res.paths {
        assert!(p.points.1 > p.points.0);
        assert!(p.bbox.is_finite());
    }
    // Все прямые (не обратные) рёбра: цель ниже источника.
    for (id, e) in g.edges() {
        let p = res.paths.iter().find(|p| p.edge == id.slot()).unwrap();
        let rf = rect(&res, e.from);
        let rt = rect(&res, e.to);
        if !p.reversed {
            assert!(rt.min.y > rf.max.y - 1e-3, "прямое ребро вниз");
        }
    }
}

#[test]
fn deterministic() {
    let g = gen_cfg(120, 3);
    let a = run(&g, &LayoutConfig::default());
    let b = run(&g, &LayoutConfig::default());
    assert_eq!(a.rects, b.rects);
    assert_eq!(a.points, b.points);
}

#[test]
fn left_right_transposes() {
    let mut g: Graph<u64> = Graph::new();
    let a = node(&mut g, "a", 2);
    let b = node(&mut g, "b", 2);
    g.connect(a, b, EdgeKind::Flow);
    let mut cfg = LayoutConfig::default();
    cfg.direction = Direction::LeftRight;
    let res = run(&g, &cfg);
    let (ra, rb) = (rect(&res, a), rect(&res, b));
    assert!(rb.min.x > ra.max.x, "b правее a: {ra:?} {rb:?}");
    // Размеры не транспонированы: ширина узла как измерено.
    let (sizes, _, _) = sizes_of(&g);
    assert!((ra.width() - sizes[a.slot() as usize].x).abs() < 1e-3);
    assert!((ra.height() - sizes[a.slot() as usize].y).abs() < 1e-3);
    // Стрелка входит слева.
    let p = &res.paths[0];
    assert!(p.arrow.1.x > 0.0 && p.arrow.1.y.abs() < 1e-3);
    assert!((p.arrow.0.x - rb.min.x).abs() < 1e-3);
}

#[test]
fn components_do_not_overlap() {
    let mut g: Graph<u64> = Graph::new();
    let a = node(&mut g, "a", 1);
    let b = node(&mut g, "b", 1);
    let c = node(&mut g, "c", 1);
    let d = node(&mut g, "d", 1);
    g.connect(a, b, EdgeKind::Flow);
    g.connect(c, d, EdgeKind::Flow);
    let res = run(&g, &LayoutConfig::default());
    let comp1 = rect(&res, a).union(rect(&res, b));
    let comp2 = rect(&res, c).union(rect(&res, d));
    assert!(!comp1.intersects(comp2));
    assert!(comp1.min.x < comp2.min.x, "компонента входа первая (слева)");
}

#[test]
fn self_loop_and_straight_style() {
    let mut g: Graph<u64> = Graph::new();
    let a = node(&mut g, "a", 1);
    let b = node(&mut g, "b", 1);
    let lp = g.connect(a, a, EdgeKind::Flow).unwrap();
    g.connect(a, b, EdgeKind::Flow);
    let res = run(&g, &LayoutConfig::default());
    let p = res.paths.iter().find(|p| p.edge == lp.slot()).unwrap();
    assert!(p.self_loop);
    let ra = rect(&res, a);
    assert!(res.path_points(p).iter().all(|q| q.x >= ra.max.x - 1e-3));
    assert!(p.arrow.1.x < 0.0);

    let mut cfg = LayoutConfig::default();
    cfg.edge_style = EdgeStyle::Straight;
    let res = run(&g, &cfg);
    let p = res.paths.iter().find(|p| p.edge != lp.slot()).unwrap();
    assert_eq!(res.path_points(p).len(), 2);
}

#[test]
fn manual_layout_uses_positions() {
    let mut g: Graph<u64> = Graph::new();
    let a = node(&mut g, "a", 1);
    let b = node(&mut g, "b", 1);
    g.node_mut(a).unwrap().pos = Some(Pos2::new(10.0, 20.0));
    g.node_mut(b).unwrap().pos = Some(Pos2::new(300.0, 400.0));
    let c = node(&mut g, "c", 1); // без позиции — сетка
    g.connect(a, b, EdgeKind::Flow);
    g.connect(b, a, EdgeKind::Flow);
    let mut cfg = LayoutConfig::default();
    cfg.kind = LayoutKind::Manual;
    let res = run(&g, &cfg);
    assert_eq!(rect(&res, a).min, Pos2::new(10.0, 20.0));
    assert_eq!(rect(&res, b).min, Pos2::new(300.0, 400.0));
    assert!(rect(&res, c).is_finite());
    assert_eq!(res.paths.len(), 2);
    assert!(res.layers.is_empty());
    assert_eq!(res.order.len(), 3);
    // Обратное (b→a, цель выше) — обход слева.
    let p = res
        .paths
        .iter()
        .find(|p| {
            let e = g.edges().find(|(id, _)| id.slot() == p.edge).unwrap().1;
            e.from == b
        })
        .unwrap();
    assert!(res.path_points(p).iter().any(|q| q.x < 10.0));
}

#[test]
fn removed_nodes_are_skipped() {
    let mut g: Graph<u64> = Graph::new();
    let a = node(&mut g, "a", 1);
    let b = node(&mut g, "b", 1);
    let c = node(&mut g, "c", 1);
    g.connect(a, b, EdgeKind::Flow);
    g.connect(b, c, EdgeKind::Flow);
    g.remove_node(b);
    let res = run(&g, &LayoutConfig::default());
    assert_eq!(res.rects[b.slot() as usize], Rect::NOTHING);
    assert!(res.paths.is_empty());
    assert!(rect(&res, a).is_finite() && rect(&res, c).is_finite());
}

#[test]
#[ignore = "бенч: cargo test --release -- --ignored"]
fn bench_5000_nodes() {
    let g = gen_cfg(5000, 11);
    let t = std::time::Instant::now();
    let res = run(&g, &LayoutConfig::default());
    let ms = t.elapsed().as_secs_f32() * 1000.0;
    assert_eq!(res.paths.len(), g.edge_count());
    assert!(ms < 150.0, "раскладка 5000 узлов: {ms:.1} мс");
}

#[test]
fn random_small_graphs_never_panic() {
    let mut rng = Lcg(99);
    for _ in 0..50 {
        let n = 1 + rng.below(40) as usize;
        let g = gen_cfg(n, rng.next());
        let res = run(&g, &LayoutConfig::default());
        assert_eq!(res.paths.len(), g.edge_count());
    }
}

// ─── Регрессии аудита ──────────────────────────────────────────────────

/// Мульти-рёбра и две петли на одном узле: все маршруты есть, петли не
/// совпадают, рёбра стартуют из разных портов.
#[test]
fn multi_edges_and_double_self_loop() {
    let mut g: Graph<u64> = Graph::new();
    let a = node(&mut g, "a", 2);
    let b = node(&mut g, "b", 2);
    let e1 = g.connect(a, b, EdgeKind::True).unwrap();
    let e2 = g.connect(a, b, EdgeKind::False).unwrap();
    let l1 = g.connect(a, a, EdgeKind::Flow).unwrap();
    let l2 = g.connect(a, a, EdgeKind::Flow).unwrap();
    let res = run(&g, &LayoutConfig::default());
    assert_eq!(res.paths.len(), 4);
    let p1 = path_of(&res, e1.slot());
    let p2 = path_of(&res, e2.slot());
    assert!(
        (p1[0].x - p2[0].x).abs() > 4.0,
        "разные порты: {p1:?} {p2:?}"
    );
    let q1 = path_of(&res, l1.slot());
    let q2 = path_of(&res, l2.slot());
    let max_x = |p: &[Pos2]| p.iter().map(|q| q.x).fold(f32::NEG_INFINITY, f32::max);
    assert!((max_x(q1) - max_x(q2)).abs() > 2.0, "петли стопкой наружу");
}

/// Каналы обратных рёбер с пересекающимися диапазонами слоёв не совпадают;
/// горизонтальные сегменты одной дорожки не накладываются.
#[test]
fn back_edge_channels_and_tracks_do_not_overlap() {
    let mut rng = Lcg(30);
    for _ in 0..40 {
        let n = 10 + rng.below(50) as usize;
        let g = gen_cfg(n, rng.next());
        let mut cfg = LayoutConfig::default();
        cfg.edge_radius = 0.0;
        let res = run(&g, &cfg);
        // Каналы: вертикальный участок обратного ребра — минимальный x пути.
        let backs: Vec<(f32, f32, f32)> = res
            .paths
            .iter()
            .filter(|p| p.reversed && !p.self_loop)
            .map(|p| {
                let pts = res.path_points(p);
                let cx = pts.iter().map(|q| q.x).fold(f32::INFINITY, f32::min);
                let y0 = pts.iter().map(|q| q.y).fold(f32::INFINITY, f32::min);
                let y1 = pts.iter().map(|q| q.y).fold(f32::NEG_INFINITY, f32::max);
                (cx, y0, y1)
            })
            .collect();
        for i in 0..backs.len() {
            for j in (i + 1)..backs.len() {
                let (ax, ay0, ay1) = backs[i];
                let (bx, by0, by1) = backs[j];
                if ay0 < by1 && by0 < ay1 {
                    assert!(
                        (ax - bx).abs() >= cfg.channel_gap - 0.5,
                        "каналы совпали: {ax} {bx}"
                    );
                }
            }
        }
        // Горизонтальные сегменты: на одной y не пересекаются по x (разные рёбра).
        let mut segs: Vec<(f32, f32, f32, u32)> = Vec::new();
        for p in &res.paths {
            let pts = res.path_points(p);
            for w in pts.windows(2) {
                if (w[0].y - w[1].y).abs() < 1e-3 && (w[0].x - w[1].x).abs() > 1e-3 {
                    segs.push((w[0].y, w[0].x.min(w[1].x), w[0].x.max(w[1].x), p.edge));
                }
            }
        }
        for i in 0..segs.len() {
            for j in (i + 1)..segs.len() {
                let (ay, a0, a1, ae) = segs[i];
                let (by, b0, b1, be) = segs[j];
                if ae != be && (ay - by).abs() < 1e-3 {
                    assert!(
                        a1 <= b0 + 1e-3 || b1 <= a0 + 1e-3,
                        "наложение сегментов на дорожке y={ay}: [{a0},{a1}] [{b0},{b1}]"
                    );
                }
            }
        }
    }
}

/// Компонента входа первой, остальные — по возрастанию слота.
#[test]
fn components_order_after_entry_rotation() {
    let mut g: Graph<u64> = Graph::new();
    let a = node(&mut g, "a", 1);
    let b = node(&mut g, "b", 1);
    let c = node(&mut g, "c", 1);
    g.set_entry(Some(c));
    let res = run(&g, &LayoutConfig::default());
    let xa = rect(&res, a).min.x;
    let xb = rect(&res, b).min.x;
    let xc = rect(&res, c).min.x;
    assert!(xc < xa && xa < xb, "c | a | b: {xc} {xa} {xb}");
}

#[test]
#[should_panic(expected = "LayoutInput")]
fn layout_input_invariants_are_checked() {
    let sizes = vec![Vec2::splat(10.0); 2];
    let alive = vec![true; 3];
    let cfg = LayoutConfig::default();
    let manual = vec![None; 2];
    let _ = layout(&LayoutInput {
        sizes: &sizes,
        alive: &alive,
        edges: &[],
        entry: None,
        cfg: &cfg,
        manual_pos: &manual,
    });
}
