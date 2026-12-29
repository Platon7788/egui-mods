//! G04: fallback сохраняет всех владельцев, а не усечённый граф.
use egui::Vec2;
use egui_graph::config::{Direction, LayoutConfig};
use egui_graph::layout::{LayoutEdge, LayoutInput, layout};

#[test]
fn dummy_budget_is_shared_and_long_edges_move_to_channels() {
    let per_component = 512;
    let n = per_component * 3;
    let sizes = vec![Vec2::new(30.0, 20.0); n];
    let alive = vec![true; n];
    let manual = vec![None; n];
    let mut edges = Vec::new();
    for component in 0..3 {
        let base = component * per_component;
        let pairs = (0..per_component - 1)
            .map(|i| (base + i, base + i + 1))
            .chain((0..per_component - 2).map(|i| (base + i, base + per_component - 1)));
        for (from, to) in pairs {
            edges.push(LayoutEdge {
                id: edges.len() as u32,
                from: from as u32,
                to: to as u32,
                from_port: 0,
                to_port: 0,
                order: 2,
            });
        }
    }
    // Оракул ресурса не тратит время на crossing sweeps/угловую геометрию.
    let cfg = LayoutConfig {
        crossing_sweeps: 0,
        edge_style: egui_graph::config::EdgeStyle::Straight,
        ..Default::default()
    };
    let input = LayoutInput {
        sizes: &sizes,
        alive: &alive,
        edges: &edges,
        entry: Some(0),
        cfg: &cfg,
        manual_pos: &manual,
    };
    let result = layout(&input);
    // Бюджет общий на три компоненты по ≈130 тыс. dummy-узлов: лишнее уходит
    // во внешние каналы, и слои остаются слоями.
    assert!(!result.budget_fallback);
    assert_eq!(result.layers.len(), per_component);
    assert_eq!(result.order.len(), n);
    assert_eq!(result.paths.len(), edges.len());
    assert!(
        result
            .rects
            .iter()
            .all(|rect| rect.is_finite() && rect.is_positive())
    );
}

#[test]
fn long_edges_keep_layers_and_every_node_and_edge_deterministically() {
    let n = 1024;
    let sizes = vec![Vec2::new(30.0, 20.0); n];
    let alive = vec![true; n];
    let manual = vec![None; n];
    let mut pairs: Vec<_> = (0..n - 1).map(|i| (i as u32, i as u32 + 1)).collect();
    pairs.extend((0..n - 2).map(|i| (i as u32, n as u32 - 1)));
    pairs.extend([(n as u32 - 1, 0), (5, 5)]);
    let edges: Vec<_> = pairs
        .into_iter()
        .enumerate()
        .map(|(id, (from, to))| LayoutEdge {
            id: id as u32,
            from,
            to,
            from_port: 0,
            to_port: 0,
            order: 2,
        })
        .collect();
    for direction in [Direction::TopDown, Direction::LeftRight] {
        let cfg = LayoutConfig {
            direction,
            ..Default::default()
        };
        let input = LayoutInput {
            sizes: &sizes,
            alive: &alive,
            edges: &edges,
            entry: Some(0),
            cfg: &cfg,
            manual_pos: &manual,
        };
        let result = layout(&input);
        assert!(!result.budget_fallback);
        assert_eq!(result.layers.len(), n, "цепочка — по узлу на слой");
        // Прямое длинное ребро не выдаётся за обратное.
        for p in result.paths.iter().filter(|p| !p.self_loop) {
            let e = &edges[p.edge as usize];
            assert_eq!(p.reversed, e.from > e.to, "{e:?}");
        }
        assert_eq!(result.order.len(), n);
        assert!(
            result
                .rects
                .iter()
                .all(|r| r.is_finite() && r.is_positive())
        );
        assert_eq!(result.paths.len(), edges.len());
        let mut ids: Vec<_> = result.paths.iter().map(|p| p.edge).collect();
        ids.sort_unstable();
        assert_eq!(ids, (0..edges.len() as u32).collect::<Vec<_>>());
        assert!(
            result
                .paths
                .iter()
                .all(|p| p.bbox.is_finite() && !result.path_points(p).is_empty())
        );
        let second = layout(&input);
        assert_eq!(result.rects, second.rects);
        assert_eq!(result.points, second.points);
        assert_eq!(result.order, second.order);
    }
}
