//! Слабосвязные компоненты: раскладываются отдельно и упаковываются рядом.

use super::LayoutInput;

/// Компонента: слоты узлов (по возрастанию) и индексы её рёбер.
pub(crate) struct Comp {
    pub nodes: Vec<u32>,
    pub edges: Vec<usize>,
}

fn find(parent: &mut [u32], mut x: u32) -> u32 {
    while parent[x as usize] != x {
        let p = parent[x as usize];
        parent[x as usize] = parent[p as usize];
        x = p;
    }
    x
}

fn union(parent: &mut [u32], a: u32, b: u32) {
    let ra = find(parent, a);
    let rb = find(parent, b);
    if ra != rb {
        // Меньший корень — представитель: детерминированно.
        if ra < rb {
            parent[rb as usize] = ra;
        } else {
            parent[ra as usize] = rb;
        }
    }
}

/// Разбить живые узлы на компоненты. Компонента с `entry` — первая,
/// остальные — по минимальному слоту.
pub(crate) fn split(input: &LayoutInput<'_>) -> Vec<Comp> {
    let n = input.alive.len();
    let mut parent: Vec<u32> = (0..n as u32).collect();
    let alive = |s: u32| input.alive.get(s as usize).copied().unwrap_or(false);
    for e in input.edges {
        if alive(e.from) && alive(e.to) {
            union(&mut parent, e.from, e.to);
        }
    }
    // root → индекс компоненты
    let mut comp_of_root: Vec<u32> = vec![u32::MAX; n];
    let mut comps: Vec<Comp> = Vec::new();
    for s in 0..n as u32 {
        if !alive(s) {
            continue;
        }
        let r = find(&mut parent, s);
        let ci = if comp_of_root[r as usize] == u32::MAX {
            comps.push(Comp {
                nodes: Vec::new(),
                edges: Vec::new(),
            });
            comp_of_root[r as usize] = (comps.len() - 1) as u32;
            comps.len() - 1
        } else {
            comp_of_root[r as usize] as usize
        };
        comps[ci].nodes.push(s);
    }
    for (i, e) in input.edges.iter().enumerate() {
        if alive(e.from) && alive(e.to) {
            let r = find(&mut parent, e.from);
            comps[comp_of_root[r as usize] as usize].edges.push(i);
        }
    }
    // Компонента входа — первой.
    if let Some(entry) = input.entry
        && alive(entry)
    {
        let r = find(&mut parent, entry);
        let ci = comp_of_root[r as usize] as usize;
        if ci != 0 {
            // Не swap: остальные компоненты остаются по возрастанию слота.
            comps[..=ci].rotate_right(1);
        }
    }
    comps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::LayoutConfig;
    use crate::layout::LayoutEdge;
    use egui::Vec2;

    fn e(from: u32, to: u32) -> LayoutEdge {
        LayoutEdge {
            id: 0,
            from,
            to,
            from_port: 0,
            to_port: 0,
            order: 2,
        }
    }

    #[test]
    fn splits_and_puts_entry_first() {
        let sizes = vec![Vec2::splat(10.0); 5];
        let alive = vec![true, true, true, true, false];
        let edges = vec![e(0, 1), e(2, 3)];
        let cfg = LayoutConfig::default();
        let manual = vec![None; 5];
        let input = LayoutInput {
            sizes: &sizes,
            alive: &alive,
            edges: &edges,
            entry: Some(2),
            cfg: &cfg,
            manual_pos: &manual,
        };
        let comps = split(&input);
        assert_eq!(comps.len(), 2);
        assert_eq!(comps[0].nodes, vec![2, 3], "компонента входа первая");
        assert_eq!(comps[1].nodes, vec![0, 1]);
        assert_eq!(comps[0].edges, vec![1]);
    }
}
