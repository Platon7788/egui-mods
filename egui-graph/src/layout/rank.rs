//! Слои: longest path по прямым рёбрам (`rank(v) = max rank(pred) + 1`).
//!
//! Компактность не нужна — обе ветви условного перехода ложатся под
//! родителем, длинные рёбра получают dummy-каналы.

use super::Lg;

pub(crate) fn assign(lg: &mut Lg) {
    let n = lg.n;
    let mut in_deg = vec![0u32; n];
    let mut out: Vec<Vec<u32>> = vec![Vec::new(); n];
    for f in &lg.fwd {
        in_deg[f.to as usize] += 1;
        out[f.from as usize].push(f.to);
    }
    // Kahn: очередь в порядке индексов — детерминированно.
    let mut queue: Vec<u32> = (0..n as u32).filter(|&v| in_deg[v as usize] == 0).collect();
    let mut head = 0;
    let mut rank = vec![0u32; n];
    let mut seen = 0usize;
    while head < queue.len() {
        let v = queue[head];
        head += 1;
        seen += 1;
        for &w in &out[v as usize] {
            rank[w as usize] = rank[w as usize].max(rank[v as usize] + 1);
            in_deg[w as usize] -= 1;
            if in_deg[w as usize] == 0 {
                queue.push(w);
            }
        }
    }
    // После удаления циклов граф прямых рёбер ацикличен; страховка на
    // случай неконсистентности — оставшиеся вершины кладём вниз.
    if seen < n {
        let max = rank.iter().copied().max().unwrap_or(0);
        for v in 0..n {
            if in_deg[v] > 0 {
                rank[v] = max + 1;
            }
        }
    }
    lg.rank = rank;
}
