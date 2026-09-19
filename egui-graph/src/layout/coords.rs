//! Координаты: X — Brandes–Köpf (4 выравнивания + балансировка) с учётом
//! ширин; Y — по слоям с зазором, растущим на число дорожек.

use std::collections::HashSet;

use super::{LayoutConfig, Lg};

type Set = HashSet<(u32, u32), foldhash::fast::FixedState>;

fn is_dummy(lg: &Lg, v: u32) -> bool {
    (v as usize) >= lg.n
}

/// Конфликты типа 1: обычное ребро пересекает внутренний сегмент
/// (dummy–dummy). Такие рёбра не участвуют в выравнивании.
fn type1_conflicts(lg: &Lg) -> Set {
    let mut set: Set = HashSet::with_hasher(foldhash::fast::FixedState::with_seed(1));
    let nl = lg.layers.len();
    for i in 0..nl.saturating_sub(1) {
        let prev_len = lg.layers[i].len();
        let layer = &lg.layers[i + 1];
        let mut k0 = 0usize;
        let mut scan_pos = 0usize;
        let last = layer.len().saturating_sub(1);
        for (i1, &v) in layer.iter().enumerate() {
            // Внутренний сегмент: v — dummy, и его верхний сосед — dummy.
            let inner_upper = if is_dummy(lg, v) {
                lg.up.of(v).iter().copied().find(|&u| is_dummy(lg, u))
            } else {
                None
            };
            let k1 =
                inner_upper.map_or(prev_len.saturating_sub(1), |u| lg.pos[u as usize] as usize);
            if inner_upper.is_some() || i1 == last {
                for &w in &layer[scan_pos..=i1] {
                    for &u in lg.up.of(w) {
                        let up_pos = lg.pos[u as usize] as usize;
                        if (up_pos < k0 || k1 < up_pos) && !(is_dummy(lg, u) && is_dummy(lg, w)) {
                            set.insert((u, w));
                            set.insert((w, u));
                        }
                    }
                }
                scan_pos = i1 + 1;
                k0 = k1;
            }
        }
    }
    set
}

/// Один из четырёх вариантов: `down` — соседи сверху (иначе снизу),
/// `left` — слева направо (иначе зеркально).
struct Variant {
    down: bool,
    left: bool,
}

/// Слои в порядке обхода варианта и позиции в них.
fn oriented_layers(lg: &Lg, v: &Variant) -> (Vec<Vec<u32>>, Vec<u32>) {
    let mut layers: Vec<Vec<u32>> = lg.layers.clone();
    if !v.down {
        layers.reverse();
    }
    if !v.left {
        for l in &mut layers {
            l.reverse();
        }
    }
    let mut pos = vec![0u32; lg.m];
    for l in &layers {
        for (i, &x) in l.iter().enumerate() {
            pos[x as usize] = i as u32;
        }
    }
    (layers, pos)
}

fn vertical_alignment(
    lg: &Lg,
    v: &Variant,
    layers: &[Vec<u32>],
    pos: &[u32],
    conflicts: &Set,
) -> (Vec<u32>, Vec<u32>) {
    let m = lg.m;
    let mut root: Vec<u32> = (0..m as u32).collect();
    let mut align: Vec<u32> = (0..m as u32).collect();
    let mut nb: Vec<u32> = Vec::new();
    for layer in layers.iter().skip(1) {
        let mut r: i64 = -1;
        for &w in layer {
            nb.clear();
            nb.extend_from_slice(if v.down { lg.up.of(w) } else { lg.down.of(w) });
            if nb.is_empty() {
                continue;
            }
            nb.sort_by_key(|&u| pos[u as usize]);
            let d = nb.len();
            let lo = (d - 1) / 2;
            let hi = d / 2;
            for mi in [lo, hi] {
                if align[w as usize] != w {
                    break;
                }
                let u = nb[mi];
                if !conflicts.contains(&(u, w)) && r < i64::from(pos[u as usize]) {
                    align[u as usize] = w;
                    root[w as usize] = root[u as usize];
                    align[w as usize] = root[w as usize];
                    r = i64::from(pos[u as usize]);
                }
            }
        }
    }
    (root, align)
}

/// Расстояние между центрами соседей `u` (левее) и `w`.
fn sep(lg: &Lg, cfg: &LayoutConfig, u: u32, w: u32) -> f32 {
    let du = is_dummy(lg, u);
    let dw = is_dummy(lg, w);
    let gap = match (du, dw) {
        (false, false) => cfg.node_gap,
        (true, true) => cfg.track_gap,
        _ => cfg.node_gap * 0.5,
    };
    lg.width[u as usize] * 0.5 + lg.width[w as usize] * 0.5 + gap
}

/// Горизонтальная компактация по блок-графу корней (стиль dagre):
/// pass1 — минимальные координаты (longest path), pass2 — подтянуть к
/// правым соседям.
fn horizontal_compaction(
    lg: &Lg,
    cfg: &LayoutConfig,
    layers: &[Vec<u32>],
    root: &[u32],
) -> Vec<f32> {
    let m = lg.m;
    // Рёбра блок-графа: root[u] → root[w] с весом sep (max при дубликатах).
    let mut edges: Vec<(u32, u32, f32)> = Vec::new();
    for layer in layers {
        for k in 1..layer.len() {
            let u = layer[k - 1];
            let w = layer[k];
            let ru = root[u as usize];
            let rw = root[w as usize];
            if ru != rw {
                edges.push((ru, rw, sep(lg, cfg, u, w)));
            }
        }
    }
    edges.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then(b.2.total_cmp(&a.2)));
    edges.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
    let mut in_deg = vec![0u32; m];
    let mut out: Vec<Vec<(u32, f32)>> = vec![Vec::new(); m];
    let mut inc: Vec<Vec<(u32, f32)>> = vec![Vec::new(); m];
    for &(a, b, wgt) in &edges {
        out[a as usize].push((b, wgt));
        inc[b as usize].push((a, wgt));
        in_deg[b as usize] += 1;
    }
    let mut xs = vec![0.0f32; m];
    // Топологический порядок корней (Kahn, детерминированный).
    let mut queue: Vec<u32> = (0..m as u32)
        .filter(|&v| root[v as usize] == v && in_deg[v as usize] == 0)
        .collect();
    let mut order: Vec<u32> = Vec::with_capacity(m);
    let mut head = 0;
    while head < queue.len() {
        let v = queue[head];
        head += 1;
        order.push(v);
        for &(w, _) in &out[v as usize] {
            in_deg[w as usize] -= 1;
            if in_deg[w as usize] == 0 {
                queue.push(w);
            }
        }
    }
    // Страховка от цикла (не должно случаться): дописать оставшиеся корни.
    let n_roots = (0..m).filter(|&v| root[v] == v as u32).count();
    if order.len() < n_roots {
        let mut seen = vec![false; m];
        for &v in &order {
            seen[v as usize] = true;
        }
        for v in 0..m as u32 {
            if root[v as usize] == v && !seen[v as usize] {
                order.push(v);
            }
        }
    }
    // pass1: минимальные координаты.
    for &v in &order {
        let mut x = 0.0f32;
        for &(p, wgt) in &inc[v as usize] {
            x = x.max(xs[p as usize] + wgt);
        }
        xs[v as usize] = x;
    }
    // pass2: подтянуть к правым соседям, где это не раздвигает.
    for &v in order.iter().rev() {
        let mut min = f32::INFINITY;
        for &(s, wgt) in &out[v as usize] {
            min = min.min(xs[s as usize] - wgt);
        }
        if min.is_finite() {
            xs[v as usize] = xs[v as usize].max(min);
        }
    }
    let roots_x: Vec<f32> = root.iter().map(|&r| xs[r as usize]).collect();
    roots_x
}

/// X-координаты центров всех вершин (включая dummy).
pub(crate) fn assign_x(lg: &Lg, cfg: &LayoutConfig) -> Vec<f32> {
    let m = lg.m;
    if m == 0 {
        return Vec::new();
    }
    let conflicts = type1_conflicts(lg);
    let variants = [
        Variant {
            down: true,
            left: true,
        },
        Variant {
            down: true,
            left: false,
        },
        Variant {
            down: false,
            left: true,
        },
        Variant {
            down: false,
            left: false,
        },
    ];
    let mut results: Vec<Vec<f32>> = Vec::with_capacity(4);
    for v in &variants {
        let (layers, pos) = oriented_layers(lg, v);
        let (root, _align) = vertical_alignment(lg, v, &layers, &pos, &conflicts);
        let mut xs = horizontal_compaction(lg, cfg, &layers, &root);
        if !v.left {
            for x in &mut xs {
                *x = -*x;
            }
        }
        results.push(xs);
    }
    // Балансировка: выровнять по самому узкому, взять среднее двух медиан.
    let extent = |xs: &[f32]| -> (f32, f32) {
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        for (x, w) in xs.iter().zip(&lg.width).take(m) {
            lo = lo.min(x - w * 0.5);
            hi = hi.max(x + w * 0.5);
        }
        (lo, hi)
    };
    let extents: Vec<(f32, f32)> = results.iter().map(|xs| extent(xs)).collect();
    let mut best = 0;
    for i in 1..4 {
        if extents[i].1 - extents[i].0 < extents[best].1 - extents[best].0 {
            best = i;
        }
    }
    let target = extents[best];
    for (i, xs) in results.iter_mut().enumerate() {
        let shift = if variants[i].left {
            target.0 - extents[i].0
        } else {
            target.1 - extents[i].1
        };
        for x in xs.iter_mut() {
            *x += shift;
        }
    }
    let mut out = vec![0.0f32; m];
    for v in 0..m {
        let mut vals = [results[0][v], results[1][v], results[2][v], results[3][v]];
        vals.sort_by(f32::total_cmp);
        out[v] = (vals[1] + vals[2]) * 0.5;
    }
    // Нормализация: минимальный левый край в 0.
    let (lo, _) = extent(&out);
    for x in &mut out {
        *x -= lo;
    }
    out
}

/// Границы слоёв и верх зазоров по Y. Зазор `g` — над слоем `g`
/// (`0..=nl`); высота зазора — `layer_gap + tracks × track_gap` (крайние —
/// только под дорожки).
pub(crate) struct Ys {
    pub layers: Vec<(f32, f32)>,
    pub gap_top: Vec<f32>,
}

pub(crate) fn assign_y(lg: &Lg, tracks_per_gap: &[u32], cfg: &LayoutConfig) -> Ys {
    let nl = lg.layers.len();
    let gap_h = |g: usize| -> f32 {
        let t = tracks_per_gap.get(g).copied().unwrap_or(0) as f32;
        if g == 0 || g == nl {
            if t > 0.0 {
                cfg.layer_gap * 0.5 + t * cfg.track_gap
            } else {
                0.0
            }
        } else {
            cfg.layer_gap + t * cfg.track_gap
        }
    };
    let mut layers = Vec::with_capacity(nl);
    let mut gap_top = Vec::with_capacity(nl + 1);
    let mut y = 0.0f32;
    gap_top.push(0.0);
    y += gap_h(0);
    for (i, layer) in lg.layers.iter().enumerate() {
        let h = layer
            .iter()
            .map(|&v| lg.height[v as usize])
            .fold(0.0f32, f32::max);
        layers.push((y, y + h));
        y += h;
        gap_top.push(y);
        y += gap_h(i + 1);
    }
    Ys { layers, gap_top }
}
