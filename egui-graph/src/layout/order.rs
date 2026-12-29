//! Dummy-узлы для длинных рёбер, начальный порядок слоёв по штампам DFS,
//! минимизация пересечений: barycenter-свипы + локальные перестановки
//! соседей (transpose), лучший порядок сохраняется.

use std::sync::atomic::{AtomicBool, Ordering};

use super::{Chain, Csr, Fwd, LayoutConfig, Lg};

/// Вставить dummy, собрать слои (начальный порядок — штамп обхода) и списки
/// соседей между слоями.
#[cfg(test)]
pub(crate) fn build_layers(lg: &mut Lg, cfg: &LayoutConfig) -> bool {
    build_layers_with_budget(lg, cfg, &mut 262_144)
}

pub(crate) fn build_layers_with_budget(
    lg: &mut Lg,
    cfg: &LayoutConfig,
    remaining: &mut usize,
) -> bool {
    // Отказ до первой записи: сумма rank spans может быть квадратичной.
    if !demote_long_edges(lg, *remaining) {
        return false;
    }
    let mut dummy = 0_usize;
    for f in &lg.fwd {
        let span = lg.rank[f.to as usize]
            .saturating_sub(lg.rank[f.from as usize])
            .saturating_sub(1) as usize;
        let Some(total) = dummy.checked_add(span) else {
            return false;
        };
        dummy = total;
        if dummy > *remaining {
            return false;
        }
    }
    if lg
        .n
        .checked_add(dummy)
        .is_none_or(|n| n >= u32::MAX as usize)
        || lg
            .fwd
            .len()
            .checked_mul(2)
            .and_then(|n| n.checked_add(dummy))
            .is_none_or(|n| n >= u32::MAX as usize)
    {
        return false;
    }
    *remaining -= dummy;
    let n = lg.n;
    let mut m = n;
    let mut segments: Vec<(u32, u32)> = Vec::new();
    lg.chains.clear();
    lg.chain_verts.clear();
    for f in lg.fwd.clone() {
        let r0 = lg.rank[f.from as usize];
        let r1 = lg.rank[f.to as usize];
        let start = lg.chain_verts.len() as u32;
        lg.chain_verts.push(f.from);
        let mut prev = f.from;
        for r in (r0 + 1)..r1 {
            let d = m as u32;
            m += 1;
            lg.rank.push(r);
            lg.width.push(cfg.track_gap);
            lg.height.push(0.0);
            lg.stamp.push(f.stamp);
            lg.pos.push(0);
            lg.chain_verts.push(d);
            segments.push((prev, d));
            prev = d;
        }
        lg.chain_verts.push(f.to);
        segments.push((prev, f.to));
        lg.chains.push(Chain {
            edge: f.edge,
            verts: (start, lg.chain_verts.len() as u32),
        });
    }
    lg.m = m;
    let nl = lg.rank.iter().copied().max().map_or(0, |r| r as usize + 1);
    let mut layers: Vec<Vec<u32>> = vec![Vec::new(); nl];
    for v in 0..m as u32 {
        layers[lg.rank[v as usize] as usize].push(v);
    }
    for layer in &mut layers {
        layer.sort_by(|a, b| {
            lg.stamp[*a as usize]
                .total_cmp(&lg.stamp[*b as usize])
                .then(a.cmp(b))
        });
    }
    lg.layers = layers;
    recompute_pos(lg);
    lg.down = Csr::build(m, segments.iter().copied());
    lg.up = Csr::build(m, segments.iter().map(|&(a, b)| (b, a)));
    true
}

/// Предел суммарной длины внешних каналов (в слоях).
const MAX_CHANNEL_SPAN: usize = 64 << 20;

/// Если dummy-узлов нужно больше `budget`, самые длинные прямые рёбра уходят во
/// внешние каналы, как обратные. Рёбра к одной цели делят канал, дорожку и порт:
/// сотни переходов на общий выход — одна линия с ответвлениями. `false` — и
/// каналов получилось бы слишком много.
fn demote_long_edges(lg: &mut Lg, budget: usize) -> bool {
    let span = |lg: &Lg, f: &Fwd| {
        lg.rank[f.to as usize]
            .saturating_sub(lg.rank[f.from as usize])
            .saturating_sub(1) as usize
    };
    let mut total = lg
        .fwd
        .iter()
        .fold(0usize, |s, f| s.saturating_add(span(lg, f)));
    if total <= budget {
        return true;
    }
    let mut by_span: Vec<(usize, usize)> = lg
        .fwd
        .iter()
        .enumerate()
        .map(|(i, f)| (span(lg, f), i))
        .collect();
    by_span.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut long = vec![false; lg.fwd.len()];
    // Длина канала цели — по самому длинному её ребру, а оно идёт первым.
    let mut seen = vec![false; lg.n];
    let mut channels = 0usize;
    for (s, i) in by_span {
        if total <= budget {
            break;
        }
        let to = lg.fwd[i].to as usize;
        if !std::mem::replace(&mut seen[to], true) {
            channels += s;
            if channels > MAX_CHANNEL_SPAN {
                return false;
            }
        }
        long[i] = true;
        total -= s;
    }
    let mut leader = vec![u32::MAX; lg.n];
    for (f, _) in lg.fwd.iter().zip(&long).filter(|(_, long)| **long) {
        let own = lg.back.len() as u32;
        let first = &mut leader[f.to as usize];
        if *first == u32::MAX {
            *first = own;
        }
        lg.bundle.resize(lg.back.len(), u32::MAX);
        lg.bundle
            .push(if *first == own { u32::MAX } else { *first });
        lg.back.push((f.edge, f.from, f.to));
    }
    let mut keep = long.iter().map(|l| !l);
    lg.fwd.retain(|_| keep.next().unwrap_or(true));
    true
}

fn recompute_pos(lg: &mut Lg) {
    for layer in &lg.layers {
        for (i, &v) in layer.iter().enumerate() {
            lg.pos[v as usize] = i as u32;
        }
    }
}

/// Пересечения между слоями `i` и `i+1` (Barth–Jünger–Mutzel через
/// дерево-аккумулятор).
pub(crate) fn crossings_between(lg: &Lg, i: usize, scratch: &mut Vec<(u32, u32)>) -> u64 {
    scratch.clear();
    for &v in &lg.layers[i] {
        for &w in lg.down.of(v) {
            scratch.push((lg.pos[v as usize], lg.pos[w as usize]));
        }
    }
    if scratch.len() < 2 {
        return 0;
    }
    scratch.sort_unstable();
    let width = lg.layers[i + 1].len();
    // Fenwick по позициям нижнего слоя.
    let mut tree = vec![0u32; width + 1];
    let mut total = 0u64;
    for (inserted, &(_, pw)) in scratch.iter().enumerate() {
        // сколько уже вставленных имеют pos > pw
        let mut k = pw as usize + 1;
        let mut le = 0u64;
        while k > 0 {
            le += u64::from(tree[k]);
            k &= k - 1;
        }
        total += inserted as u64 - le;
        let mut k = pw as usize + 1;
        while k <= width {
            tree[k] += 1;
            k += k.isolate_lowest_one();
        }
    }
    total
}

pub(crate) fn total_crossings(lg: &Lg, scratch: &mut Vec<(u32, u32)>) -> u64 {
    (0..lg.layers.len().saturating_sub(1))
        .map(|i| crossings_between(lg, i, scratch))
        .sum()
}

/// Переупорядочить слой `i` по барицентру соседей в слое `fixed`
/// (`up == true` → соседи сверху). Вершины без соседей остаются на местах.
/// `keys` — scratch `(барицентр, индекс в слое, вершина)`, живёт весь
/// `minimize_crossings`: без аллокаций на слой × свип.
fn barycenter_pass(lg: &mut Lg, i: usize, up: bool, keys: &mut Vec<(f32, u32, u32)>) {
    keys.clear();
    for (idx, &v) in lg.layers[i].iter().enumerate() {
        let nb = if up { lg.up.of(v) } else { lg.down.of(v) };
        if nb.is_empty() {
            continue;
        }
        let sum: f32 = nb.iter().map(|&u| lg.pos[u as usize] as f32).sum();
        keys.push((sum / nb.len() as f32, idx as u32, v));
    }
    keys.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    // Подвижные вершины (с соседями) занимают те же позиции слоя, что до
    // свипа, в порядке барицентров; неподвижные не трогаются. Ячейка
    // читается до записи в неё — копия слоя не нужна.
    let layer = &mut lg.layers[i];
    let mut next = 0usize;
    for slot in layer.iter_mut() {
        let movable = if up {
            !lg.up.of(*slot).is_empty()
        } else {
            !lg.down.of(*slot).is_empty()
        };
        if movable {
            *slot = keys[next].2;
            next += 1;
        }
    }
    for (idx, &v) in layer.iter().enumerate() {
        lg.pos[v as usize] = idx as u32;
    }
}

/// Пересечения пары соседних вершин `v` (левее) и `w` с соседями в одном
/// направлении.
///
/// Возвращает `(сейчас, после обмена)`. Соседи обеих вершин отсортированы по
/// позиции ([`sort_neighbours`]), поэтому хватает слияния: у узлов с тысячами
/// рёбер перебор всех пар стоил бы секунды.
fn pair_crossings(lg: &Lg, v: u32, w: u32, up: bool) -> (u64, u64) {
    let side = if up { &lg.up } else { &lg.down };
    let (nv, nw) = (side.of(v), side.of(w));
    let pos = |u: u32| lg.pos[u as usize];
    let (mut below, mut upto) = (0, 0);
    let (mut now, mut swapped) = (0u64, 0u64);
    for &a in nv {
        let p = pos(a);
        while below < nw.len() && pos(nw[below]) < p {
            below += 1;
        }
        upto = upto.max(below);
        while upto < nw.len() && pos(nw[upto]) == p {
            upto += 1;
        }
        now += below as u64;
        swapped += (nw.len() - upto) as u64;
    }
    (now, swapped)
}

/// Упорядочить соседей вершин слоя `i` по их позициям.
fn sort_neighbours(lg: &mut Lg, i: usize) {
    let Lg {
        layers,
        pos,
        up,
        down,
        ..
    } = lg;
    for &v in &layers[i] {
        for side in [&mut *up, &mut *down] {
            let (a, b) = (side.start[v as usize], side.start[v as usize + 1]);
            side.items[a as usize..b as usize].sort_unstable_by_key(|&u| pos[u as usize]);
        }
    }
}

/// Локальные перестановки соседних вершин, уменьшающие пересечения.
fn transpose_pass(lg: &mut Lg) -> bool {
    let mut improved_any = false;
    let nl = lg.layers.len();
    for i in 0..nl {
        // Соседние слои при перестановках внутри слоя не меняются.
        sort_neighbours(lg, i);
        let mut improved = true;
        let mut guard = 0;
        while improved && guard < 8 {
            improved = false;
            guard += 1;
            let len = lg.layers[i].len();
            for k in 0..len.saturating_sub(1) {
                let v = lg.layers[i][k];
                let w = lg.layers[i][k + 1];
                let mut before = 0;
                let mut after = 0;
                for up in [true, false] {
                    let (now, swapped) = pair_crossings(lg, v, w, up);
                    before += now;
                    after += swapped;
                }
                if after < before {
                    lg.layers[i][k] = w;
                    lg.layers[i][k + 1] = v;
                    lg.pos[w as usize] = k as u32;
                    lg.pos[v as usize] = k as u32 + 1;
                    improved = true;
                    improved_any = true;
                }
            }
        }
    }
    improved_any
}

/// Минимизация пересечений: свипы вниз/вверх + transpose, лучший порядок
/// сохраняется. Выход при отсутствии улучшений два прохода подряд.
pub(crate) fn minimize_crossings(lg: &mut Lg, cfg: &LayoutConfig, cancel: &AtomicBool) {
    let nl = lg.layers.len();
    if nl < 2 {
        return;
    }
    let mut scratch = Vec::new();
    let mut keys = Vec::new();
    let mut best = total_crossings(lg, &mut scratch);
    let mut best_layers = lg.layers.clone();
    if best == 0 {
        return;
    }
    let mut stale = 0;
    for it in 0..cfg.crossing_sweeps.max(1) {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        if it % 2 == 0 {
            for i in 1..nl {
                barycenter_pass(lg, i, true, &mut keys);
            }
        } else {
            for i in (0..nl - 1).rev() {
                barycenter_pass(lg, i, false, &mut keys);
            }
        }
        transpose_pass(lg);
        let c = total_crossings(lg, &mut scratch);
        if c < best {
            best = c;
            best_layers.clone_from(&lg.layers);
            stale = 0;
            if c == 0 {
                break;
            }
        } else {
            stale += 1;
            if stale >= 2 {
                break;
            }
        }
    }
    lg.layers = best_layers;
    recompute_pos(lg);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::components::Comp;
    use crate::layout::{LayoutEdge, LayoutInput, cycles, rank};
    use egui::Vec2;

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

    fn make(edges: &[LayoutEdge], n: usize) -> Lg {
        let sizes = vec![Vec2::new(100.0, 40.0); n];
        let alive = vec![true; n];
        let cfg = LayoutConfig::default();
        let manual = vec![None; n];
        let input = LayoutInput {
            sizes: &sizes,
            alive: &alive,
            edges,
            entry: Some(0),
            cfg: &cfg,
            manual_pos: &manual,
        };
        let comp = Comp {
            nodes: (0..n as u32).collect(),
            edges: (0..edges.len()).collect(),
        };
        let mut lg = cycles::build(&input, &comp, &|s| sizes[s as usize]);
        rank::assign(&mut lg);
        build_layers(&mut lg, &cfg);
        lg
    }

    #[test]
    fn dummies_inserted_for_long_edge() {
        // 0→1→2→3 и 0→3: ребро через 3 слоя даёт 2 dummy.
        let lg = make(&[e(0, 1, 2), e(1, 2, 2), e(2, 3, 2), e(0, 3, 2)], 4);
        assert_eq!(lg.m, 6);
        assert_eq!(lg.layers.len(), 4);
        assert_eq!(lg.layers[1].len(), 2);
        let long = lg.chains.iter().find(|c| c.edge == 3).unwrap();
        assert_eq!(long.verts.1 - long.verts.0, 4);
    }

    #[test]
    fn dummy_expansion_is_bounded_before_materialization() {
        let n = 1024;
        let mut edges: Vec<_> = (0..n - 1).map(|i| e(i as u32, i as u32 + 1, 2)).collect();
        edges.extend((0..n - 2).map(|i| e(i as u32, n as u32 - 1, 2)));
        let lg = make(&edges, n);
        assert!(
            lg.m <= n + 262_144,
            "rank spans must be budgeted before allocation: {}",
            lg.m
        );
    }

    #[test]
    fn crossing_count_and_minimization() {
        // Крест: 0→3, 1→2 при начальном порядке [0,1] / [2,3] (штампы:
        // 0 обходится, идёт в 3; потом 1 в 2 → слой 1 = [3, 2] уже без
        // пересечений). Форсируем плохой порядок вручную.
        let mut lg = make(&[e(0, 3, 2), e(1, 2, 2), e(4, 0, 2), e(4, 1, 2)], 5);
        // Слои: 4 | 0,1 | 3,2
        lg.layers[2] = vec![2, 3];
        recompute_pos(&mut lg);
        let mut scratch = Vec::new();
        assert_eq!(total_crossings(&lg, &mut scratch), 1);
        minimize_crossings(&mut lg, &LayoutConfig::default(), &AtomicBool::new(false));
        assert_eq!(total_crossings(&lg, &mut scratch), 0);
    }

    /// Прежний `barycenter_pass` (с копией слоя и маской) — эталон.
    fn barycenter_reference(lg: &mut Lg, i: usize, up: bool) {
        let mut keys: Vec<(f32, u32, u32)> = Vec::new();
        let layer = &lg.layers[i];
        let mut fixed = vec![false; layer.len()];
        for (idx, &v) in layer.iter().enumerate() {
            let nb = if up { lg.up.of(v) } else { lg.down.of(v) };
            if nb.is_empty() {
                fixed[idx] = true;
                continue;
            }
            let sum: f32 = nb.iter().map(|&u| lg.pos[u as usize] as f32).sum();
            keys.push((sum / nb.len() as f32, idx as u32, v));
        }
        keys.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let old = lg.layers[i].clone();
        let mut next = 0usize;
        for idx in 0..old.len() {
            if fixed[idx] {
                lg.layers[i][idx] = old[idx];
            } else {
                lg.layers[i][idx] = keys[next].2;
                next += 1;
            }
        }
        for (idx, &v) in lg.layers[i].iter().enumerate() {
            lg.pos[v as usize] = idx as u32;
        }
    }

    #[test]
    fn barycenter_pass_without_copies_matches_reference() {
        // Граф со «сквозными» dummy и вершинами без соседей в слое.
        let mut edges = Vec::new();
        let mut s = 7u64;
        for v in 1..40u32 {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
            let from = ((s >> 33) % u64::from(v)) as u32;
            edges.push(e(from, v, 2));
        }
        let base = make(&edges, 40);
        let mut keys = Vec::new();
        for sweep in 0..4 {
            let mut a = make(&edges, 40);
            a.layers.clone_from(&base.layers);
            recompute_pos(&mut a);
            let mut b = make(&edges, 40);
            b.layers.clone_from(&base.layers);
            recompute_pos(&mut b);
            let up = sweep % 2 == 0;
            for i in 0..a.layers.len() {
                barycenter_pass(&mut a, i, up, &mut keys);
                barycenter_reference(&mut b, i, up);
                assert_eq!(a.layers[i], b.layers[i], "свип {sweep}, слой {i}");
                assert_eq!(a.pos, b.pos);
            }
        }
    }

    #[test]
    fn true_branch_left_of_false() {
        // 0 → {1 False, 2 True}
        let lg = make(&[e(0, 1, 1), e(0, 2, 0)], 3);
        assert!(lg.pos[2] < lg.pos[1]);
    }
}
