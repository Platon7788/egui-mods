//! Удаление циклов: DFS от корня компоненты, рёбра к вершинам на стеке —
//! обратные, `from == to` — петли. Попутно — штампы обхода для начального
//! порядка в слоях (`True` левее `False`).

use egui::Vec2;

use super::components::Comp;
use super::{Csr, Fwd, LayoutInput, Lg};

/// Собрать `Lg` компоненты: локальные индексы, размеры, классификация рёбер.
#[cfg(test)]
pub(crate) fn build(input: &LayoutInput<'_>, comp: &Comp, size_of: &dyn Fn(u32) -> Vec2) -> Lg {
    let max_slot = comp.nodes.iter().copied().max().unwrap_or(0) as usize;
    let mut local = vec![u32::MAX; max_slot + 1];
    build_with_map(input, comp, size_of, &mut local)
}

/// Один slot-map на layout; между компонентами сбрасываются только её узлы.
pub(crate) fn build_with_map(
    input: &LayoutInput<'_>,
    comp: &Comp,
    size_of: &dyn Fn(u32) -> Vec2,
    local: &mut [u32],
) -> Lg {
    let n = comp.nodes.len();
    let cfg = input.cfg;
    for (i, &s) in comp.nodes.iter().enumerate() {
        local[s as usize] = i as u32;
    }
    let mut ledges = Vec::with_capacity(comp.edges.len());
    for &ei in &comp.edges {
        let mut e = input.edges[ei];
        e.from = local[e.from as usize];
        e.to = local[e.to as usize];
        ledges.push(e);
    }
    let mut has_loop = vec![false; n];
    let mut self_loops = Vec::new();
    // Исходящие рёбра, отсортированные по (from_port, order, to): порядок
    // обхода = порядок ветвей слева направо.
    let mut out_idx: Vec<usize> = (0..ledges.len()).collect();
    out_idx.sort_by_key(|&i| {
        let e = &ledges[i];
        (e.from, e.from_port, e.order, e.to, e.id)
    });
    let out = Csr::build(n, out_idx.iter().map(|&i| (ledges[i].from, i as u32)));
    let mut in_degree = vec![0u32; n];
    for (i, e) in ledges.iter().enumerate() {
        if e.from == e.to {
            has_loop[e.from as usize] = true;
            self_loops.push((i, e.from));
        } else {
            in_degree[e.to as usize] += 1;
        }
    }

    // DFS. Корень: entry, иначе минимальный без входящих, иначе минимальный.
    let mut state = vec![0u8; n]; // 0 — не был, 1 — на стеке, 2 — завершён
    let mut stamp = vec![0.0f32; n];
    let mut edge_stamp = vec![0.0f32; ledges.len()];
    let mut reversed = vec![false; ledges.len()];
    let mut clock = 0.0f32;
    let mut stack: Vec<(u32, usize)> = Vec::new();

    let entry_local = input
        .entry
        .and_then(|s| local.get(s as usize).copied())
        .filter(|&l| l != u32::MAX);
    let mut roots: Vec<u32> = Vec::new();
    if let Some(r) = entry_local {
        roots.push(r);
    }
    roots.extend((0..n as u32).filter(|&v| in_degree[v as usize] == 0));
    roots.extend(0..n as u32);

    for root in roots {
        if state[root as usize] != 0 {
            continue;
        }
        state[root as usize] = 1;
        clock += 1.0;
        stamp[root as usize] = clock;
        stack.push((root, 0));
        while let Some(&mut (v, ref mut next)) = stack.last_mut() {
            let outs = out.of(v);
            if *next >= outs.len() {
                state[v as usize] = 2;
                stack.pop();
                continue;
            }
            let ei = outs[*next] as usize;
            *next += 1;
            let e = &ledges[ei];
            if e.from == e.to {
                continue;
            }
            clock += 1.0;
            edge_stamp[ei] = clock;
            match state[e.to as usize] {
                0 => {
                    state[e.to as usize] = 1;
                    clock += 1.0;
                    stamp[e.to as usize] = clock;
                    stack.push((e.to, 0));
                }
                1 => reversed[ei] = true,
                _ => {}
            }
        }
    }

    let mut fwd = Vec::new();
    let mut back = Vec::new();
    for (i, e) in ledges.iter().enumerate() {
        if e.from == e.to {
            continue;
        }
        if reversed[i] {
            back.push((i, e.from, e.to));
        } else {
            fwd.push(Fwd {
                edge: i,
                from: e.from,
                to: e.to,
                stamp: edge_stamp[i],
            });
        }
    }

    let mut width = Vec::with_capacity(n);
    let mut height = Vec::with_capacity(n);
    for (i, &s) in comp.nodes.iter().enumerate() {
        let sz = size_of(s);
        // Петля рисуется справа — резервируем канал, чтобы соседний узел не
        // лёг на неё.
        let extra = if has_loop[i] {
            cfg.channel_gap + 4.0
        } else {
            0.0
        };
        width.push(sz.x + extra);
        height.push(sz.y);
    }

    let result = Lg {
        n,
        m: n,
        slot: comp.nodes.clone(),
        width,
        height,
        rank: vec![0; n],
        layers: Vec::new(),
        pos: vec![0; n],
        up: Csr::default(),
        down: Csr::default(),
        chains: Vec::new(),
        chain_verts: Vec::new(),
        back,
        bundle: Vec::new(),
        self_loops,
        has_loop,
        ledges,
        fwd,
        stamp,
    };
    for &slot in &comp.nodes {
        local[slot as usize] = u32::MAX;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::LayoutConfig;

    #[test]
    fn reusable_slot_map_matches_fresh_components_and_does_not_leak_entry() {
        let sizes = vec![Vec2::splat(10.0); 6];
        let alive = vec![true; 6];
        let positions = vec![None; 6];
        let cfg = LayoutConfig::default();
        let edges = [
            super::super::LayoutEdge {
                id: 0,
                from: 3,
                to: 5,
                from_port: 0,
                to_port: 0,
                order: 2,
            },
            super::super::LayoutEdge {
                id: 1,
                from: 0,
                to: 1,
                from_port: 0,
                to_port: 0,
                order: 2,
            },
        ];
        let input = LayoutInput {
            sizes: &sizes,
            alive: &alive,
            edges: &edges,
            entry: Some(5),
            cfg: &cfg,
            manual_pos: &positions,
        };
        let mut map = vec![u32::MAX; 6];
        for comp in [
            Comp {
                nodes: vec![3, 5],
                edges: vec![0],
            },
            Comp {
                nodes: vec![0, 1],
                edges: vec![1],
            },
        ] {
            let fresh = build(&input, &comp, &|s| sizes[s as usize]);
            let reused = build_with_map(&input, &comp, &|s| sizes[s as usize], &mut map);
            assert_eq!(fresh.stamp, reused.stamp);
            assert_eq!(fresh.slot, reused.slot);
            assert_eq!(fresh.back, reused.back);
            let fwd = |lg: &Lg| {
                lg.fwd
                    .iter()
                    .map(|e| (e.edge, e.from, e.to, e.stamp))
                    .collect::<Vec<_>>()
            };
            assert_eq!(fwd(&fresh), fwd(&reused));
            assert!(map.iter().all(|slot| *slot == u32::MAX));
        }
    }
    use crate::layout::LayoutEdge;

    fn e(from: u32, to: u32, order: u8) -> LayoutEdge {
        LayoutEdge {
            id: 0,
            from,
            to,
            from_port: 0,
            to_port: 0,
            order,
        }
    }

    fn lg(edges: &[LayoutEdge], n: usize, entry: Option<u32>) -> Lg {
        let sizes = vec![Vec2::new(100.0, 40.0); n];
        let alive = vec![true; n];
        let cfg = LayoutConfig::default();
        let manual = vec![None; n];
        let input = LayoutInput {
            sizes: &sizes,
            alive: &alive,
            edges,
            entry,
            cfg: &cfg,
            manual_pos: &manual,
        };
        let comp = Comp {
            nodes: (0..n as u32).collect(),
            edges: (0..edges.len()).collect(),
        };
        build(&input, &comp, &|s| sizes[s as usize])
    }

    #[test]
    fn cycle_marks_one_back_edge() {
        let g = lg(&[e(0, 1, 2), e(1, 2, 2), e(2, 0, 2)], 3, Some(0));
        assert_eq!(g.back.len(), 1);
        assert_eq!((g.back[0].1, g.back[0].2), (2, 0));
        assert_eq!(g.fwd.len(), 2);
    }

    #[test]
    fn dag_has_no_back_edges_and_true_visited_first() {
        // 0 → {1 (False), 2 (True)}
        let g = lg(&[e(0, 1, 1), e(0, 2, 0)], 3, Some(0));
        assert!(g.back.is_empty());
        assert!(g.stamp[2] < g.stamp[1], "True-ветвь обходится первой");
    }

    #[test]
    fn self_loop_is_separated_and_widens_node() {
        let g = lg(&[e(0, 0, 2), e(0, 1, 2)], 2, Some(0));
        assert_eq!(g.self_loops.len(), 1);
        assert!(g.has_loop[0]);
        assert!(g.width[0] > g.width[1]);
        assert_eq!(g.fwd.len(), 1);
    }
}
