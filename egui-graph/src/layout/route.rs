//! Роутинг рёбер: порты по граням, дорожки в зазорах между слоями,
//! внешние каналы обратных рёбер, петли, скругления. Плюс `Manual`.
//!
//! Зазоры нумеруются `0..=nl`: зазор `g` — *над* слоем `g` (зазор `nl` —
//! под последним). Сегмент между слоями `i` и `i+1` лежит в зазоре `i+1`.
//!
//! Порядок дорожек в зазоре (сверху вниз): нижние горизонтали обратных
//! рёбер (оба «хвоста» вверх — короткие стубы у источника), затем прямые
//! сегменты «влево» (по возрастанию x) и «вправо» (по убыванию x) — они
//! могут делить дорожки, затем верхние горизонтали обратных рёбер (оба
//! хвоста вниз, у цели). Внутри одного направления более «внутренний»
//! сегмент идёт ниже — так избегаются лишние пересечения со стубами.

use egui::{Pos2, Rect, Vec2};

use super::{EdgePath, LayoutConfig, LayoutInput, LayoutResult, Lg, radius_for, round_corners};

/// Длина стрелки (графовые единицы).
pub(crate) const ARROW_LEN: f32 = 8.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    BackLower,
    Left,
    Right,
    BackUpper,
}

struct Seg {
    gap: usize,
    x0: f32,
    x1: f32,
    group: Group,
    /// Куда записать дорожку: `(chain seg index)` или `(back index, lower?)`.
    target: SegTarget,
}

#[derive(Clone, Copy)]
enum SegTarget {
    Chain(usize),
    Back(usize, bool),
}

/// Результат первой фазы роутинга (до Y).
pub(crate) struct Routed {
    pub tracks_per_gap: Vec<u32>,
    /// Начало точек/маршрутов этой компоненты в `LayoutResult`.
    pub points_start: usize,
    pub paths_start: usize,
    /// По цепочке: x выходного порта у источника, x входного у цели.
    chain_out_x: Vec<f32>,
    chain_in_x: Vec<f32>,
    /// По сегменту цепочки (глобальный индекс): дорожка или `None` (прямой).
    seg_track: Vec<Option<u32>>,
    seg_start: Vec<usize>,
    /// Обратные рёбра: x порта выхода, x канала, x порта входа, дорожки.
    back_out_x: Vec<f32>,
    back_channel_x: Vec<f32>,
    back_in_x: Vec<f32>,
    back_track: Vec<(u32, u32)>,
}

fn node_top_bottom(lg: &Lg, ys: &[(f32, f32)], v: u32) -> (f32, f32) {
    let y0 = ys[lg.rank[v as usize] as usize].0;
    (y0, y0 + lg.height[v as usize])
}

/// Фаза 1: порты, каналы, дорожки.
pub(crate) fn route(lg: &Lg, x: &[f32], cfg: &LayoutConfig) -> Routed {
    let n = lg.n;
    let nl = lg.layers.len();
    let nc = lg.chains.len();
    let nb = lg.back.len();

    // У кого ребро берёт канал и вход: у себя или у первого в пучке.
    let leader = |b: usize| match lg.bundle.get(b) {
        Some(&l) if l != u32::MAX => l as usize,
        _ => b,
    };
    // Слои, через которые идёт канал (у пучка — через которые идёт любой).
    let mut spans: Vec<(usize, usize)> = lg
        .back
        .iter()
        .map(|&(_, u, v)| {
            let (a, b) = (lg.rank[u as usize] as usize, lg.rank[v as usize] as usize);
            (a.min(b), a.max(b))
        })
        .collect();
    for b in 0..nb {
        let l = leader(b);
        if l != b {
            spans[l] = (spans[l].0.min(spans[b].0), spans[l].1.max(spans[b].1));
        }
    }
    // Каналы: короткие — ближе к узлам.
    let mut back_order: Vec<usize> = (0..nb).filter(|&b| leader(b) == b).collect();
    back_order.sort_by_key(|&i| (spans[i].1 - spans[i].0, lg.back[i].0));
    // Канал = левее всех узлов затронутых слоёв И левее уже размещённых
    // каналов с пересекающимся диапазоном слоёв — каналы не совпадают.
    // Оба минимума — по слоям: `left_of[r]` — min(левый край узла слоя
    // `r`, x каналов, уже проходящих через `r`). Канал с диапазоном,
    // пересекающим `[r0, r1]`, проходит хотя бы через один его слой, так
    // что min по `left_of[r0..=r1]` — ровно прежний min по узлам и
    // пересекающимся каналам, но за O(диапазон) вместо O(узлы + каналы).
    let mut back_channel_x = vec![0.0f32; nb];
    let mut left_of: Vec<f32> = Vec::new();
    if nb > 0 {
        left_of = lg
            .layers
            .iter()
            .map(|layer| {
                layer.iter().fold(f32::INFINITY, |m, &w| {
                    m.min(x[w as usize] - lg.width[w as usize] * 0.5)
                })
            })
            .collect();
    }
    for &bi in &back_order {
        let (r0, r1) = spans[bi];
        let base = left_of[r0..=r1]
            .iter()
            .fold(f32::INFINITY, |m, &l| m.min(l));
        let cx = base - cfg.channel_gap;
        for l in &mut left_of[r0..=r1] {
            *l = l.min(cx);
        }
        back_channel_x[bi] = cx;
    }
    for b in 0..nb {
        back_channel_x[b] = back_channel_x[leader(b)];
    }

    // Выходы/входы реальных вершин: (x следующей/предыдущей точки, что это).
    // exit: (v, next_x, Chain(c) | Back(b))
    let mut exits: Vec<Vec<(f32, SegTarget)>> = vec![Vec::new(); n];
    let mut entries: Vec<Vec<(f32, SegTarget)>> = vec![Vec::new(); n];
    for (c, ch) in lg.chains.iter().enumerate() {
        let verts = &lg.chain_verts[ch.verts.0 as usize..ch.verts.1 as usize];
        let v0 = verts[0];
        let vt = verts[verts.len() - 1];
        let next_x = x[verts[1] as usize];
        let prev_x = x[verts[verts.len() - 2] as usize];
        exits[v0 as usize].push((next_x, SegTarget::Chain(c)));
        entries[vt as usize].push((prev_x, SegTarget::Chain(c)));
    }
    for (b, &(_, u, v)) in lg.back.iter().enumerate() {
        exits[u as usize].push((back_channel_x[b], SegTarget::Back(b, true)));
        if leader(b) == b {
            entries[v as usize].push((back_channel_x[b], SegTarget::Back(b, false)));
        }
    }
    let mut chain_out_x = vec![0.0f32; nc];
    let mut chain_in_x = vec![0.0f32; nc];
    let mut back_out_x = vec![0.0f32; nb];
    let mut back_in_x = vec![0.0f32; nb];
    let pad = cfg.port_spacing * 0.5;
    let assign_ports =
        |list: &mut Vec<(f32, SegTarget)>, v: u32, out: &mut Vec<f32>, back: &mut Vec<f32>| {
            list.sort_by(|a, b| {
                a.0.total_cmp(&b.0).then_with(|| match (a.1, b.1) {
                    (SegTarget::Chain(i), SegTarget::Chain(j)) => i.cmp(&j),
                    (SegTarget::Back(i, _), SegTarget::Back(j, _)) => i.cmp(&j),
                    (SegTarget::Back(..), _) => std::cmp::Ordering::Less,
                    _ => std::cmp::Ordering::Greater,
                })
            });
            let k = list.len();
            if k == 0 {
                return;
            }
            // Реальная ширина узла (без резерва под петлю): порты — вдоль неё.
            let w = lg.width[v as usize]
                - if lg.has_loop[v as usize] {
                    cfg.channel_gap + 4.0
                } else {
                    0.0
                };
            let cx = x[v as usize] - lg.width[v as usize] * 0.5 + w * 0.5;
            let s = if k > 1 {
                cfg.port_spacing
                    .min((w - 2.0 * pad).max(0.0) / (k as f32 - 1.0))
            } else {
                0.0
            };
            for (j, (_, t)) in list.iter().enumerate() {
                let px = cx + (j as f32 - (k as f32 - 1.0) * 0.5) * s;
                match *t {
                    SegTarget::Chain(c) => out[c] = px,
                    SegTarget::Back(b, _) => back[b] = px,
                }
            }
        };
    for v in 0..n as u32 {
        assign_ports(&mut exits[v as usize], v, &mut chain_out_x, &mut back_out_x);
        assign_ports(&mut entries[v as usize], v, &mut chain_in_x, &mut back_in_x);
    }

    // Сегменты зазоров.
    let mut seg_start = Vec::with_capacity(nc + 1);
    let mut total_segs = 0usize;
    for ch in &lg.chains {
        seg_start.push(total_segs);
        total_segs += (ch.verts.1 - ch.verts.0) as usize - 1;
    }
    seg_start.push(total_segs);
    let mut segs: Vec<Seg> = Vec::new();
    let mut seg_track = vec![None; total_segs];
    for (c, ch) in lg.chains.iter().enumerate() {
        let verts = &lg.chain_verts[ch.verts.0 as usize..ch.verts.1 as usize];
        for j in 0..verts.len() - 1 {
            let a = verts[j];
            let b = verts[j + 1];
            let x0 = if j == 0 {
                chain_out_x[c]
            } else {
                x[a as usize]
            };
            let x1 = if j + 2 == verts.len() {
                chain_in_x[c]
            } else {
                x[b as usize]
            };
            if (x0 - x1).abs() < 0.5 {
                continue;
            }
            segs.push(Seg {
                gap: lg.rank[a as usize] as usize + 1,
                x0,
                x1,
                group: if x1 < x0 { Group::Left } else { Group::Right },
                target: SegTarget::Chain(seg_start[c] + j),
            });
        }
    }
    for (b, &(_, u, v)) in lg.back.iter().enumerate() {
        segs.push(Seg {
            gap: lg.rank[u as usize] as usize + 1,
            x0: back_out_x[b],
            x1: back_channel_x[b],
            group: Group::BackLower,
            target: SegTarget::Back(b, true),
        });
        if leader(b) != b {
            continue;
        }
        segs.push(Seg {
            gap: lg.rank[v as usize] as usize,
            x0: back_channel_x[b],
            x1: back_in_x[b],
            group: Group::BackUpper,
            target: SegTarget::Back(b, false),
        });
    }

    // Дорожки по зазорам.
    let mut tracks_per_gap = vec![0u32; nl + 1];
    let mut back_track = vec![(0u32, 0u32); nb];
    let mut by_gap: Vec<Vec<usize>> = vec![Vec::new(); nl + 1];
    for (i, s) in segs.iter().enumerate() {
        by_gap[s.gap].push(i);
    }
    let half = cfg.track_gap * 0.5;
    let mut occupancy: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut placed: Vec<(usize, u32)> = Vec::new(); // (seg, track) в этом зазоре
    for (g, list) in by_gap.iter().enumerate() {
        if list.is_empty() {
            continue;
        }
        occupancy.clear();
        placed.clear();
        let mut max_track: i64 = -1;
        let groups = [
            Group::BackLower,
            Group::Left,
            Group::Right,
            Group::BackUpper,
        ];
        let mut base_after_backlower = 0u32;
        for grp in groups {
            let mut members: Vec<usize> = list
                .iter()
                .copied()
                .filter(|&i| segs[i].group == grp)
                .collect();
            if members.is_empty() {
                continue;
            }
            match grp {
                Group::Left | Group::BackLower | Group::BackUpper => {
                    members.sort_by(|&a, &b| {
                        segs[a]
                            .x0
                            .min(segs[a].x1)
                            .total_cmp(&segs[b].x0.min(segs[b].x1))
                            .then(a.cmp(&b))
                    });
                }
                Group::Right => {
                    members.sort_by(|&a, &b| {
                        segs[b]
                            .x0
                            .max(segs[b].x1)
                            .total_cmp(&segs[a].x0.max(segs[a].x1))
                            .then(a.cmp(&b))
                    });
                }
            }
            let min_track = match grp {
                Group::BackLower => 0,
                Group::Left | Group::Right => base_after_backlower,
                Group::BackUpper => (max_track + 1) as u32,
            };
            for &si in &members {
                let s = &segs[si];
                let lo = s.x0.min(s.x1);
                let hi = s.x0.max(s.x1);
                let mut t = min_track;
                // O(k²) по сегментам одного зазора (проверка уже
                // размещённых и занятости дорожек). Осознанно: k — рёбра
                // между двумя соседними слоями, в CFG это единицы–десятки;
                // даже switch на сотни целей — доли миллисекунды. Точный
                // субквадратичный вариант (дерево интервалов с max по
                // дорожке + first-fit) сложнее и менял бы порядок проверки.
                if matches!(grp, Group::Left | Group::Right) {
                    for &(pj, pt) in &placed {
                        let p = &segs[pj];
                        if p.group == grp {
                            let plo = p.x0.min(p.x1);
                            let phi = p.x0.max(p.x1);
                            if plo < hi && lo < phi {
                                t = t.max(pt + 1);
                            }
                        }
                    }
                }
                loop {
                    while occupancy.len() <= t as usize {
                        occupancy.push(Vec::new());
                    }
                    let free = occupancy[t as usize]
                        .iter()
                        .all(|&(a, b)| hi + half <= a || b + half <= lo);
                    if free {
                        break;
                    }
                    t += 1;
                }
                occupancy[t as usize].push((lo, hi));
                placed.push((si, t));
                max_track = max_track.max(i64::from(t));
                match s.target {
                    SegTarget::Chain(k) => seg_track[k] = Some(t),
                    SegTarget::Back(b, lower) => {
                        if lower {
                            back_track[b].0 = t;
                        } else {
                            back_track[b].1 = t;
                        }
                    }
                }
            }
            if grp == Group::BackLower {
                base_after_backlower = (max_track + 1) as u32;
            }
        }
        tracks_per_gap[g] = (max_track + 1) as u32;
    }

    for b in 0..nb {
        back_track[b].1 = back_track[leader(b)].1;
        back_in_x[b] = back_in_x[leader(b)];
    }

    Routed {
        tracks_per_gap,
        points_start: 0,
        paths_start: 0,
        chain_out_x,
        chain_in_x,
        seg_track,
        seg_start,
        back_out_x,
        back_channel_x,
        back_in_x,
        back_track,
    }
}

/// Y дорожки `t` в зазоре `g`.
fn track_y(gap_top: &[f32], g: usize, t: u32, nl: usize, cfg: &LayoutConfig) -> f32 {
    let lead = if g == 0 || g == nl {
        0.0
    } else {
        cfg.layer_gap * 0.5
    };
    gap_top[g] + lead + (t as f32 + 0.5) * cfg.track_gap
}

/// Фаза 2: точки маршрутов, прямоугольники узлов.
pub(crate) fn finish(
    lg: &Lg,
    x: &[f32],
    ys: &super::coords::Ys,
    routed: &mut Routed,
    cfg: &LayoutConfig,
    input: &LayoutInput<'_>,
    res: &mut LayoutResult,
) {
    let nl = lg.layers.len();
    routed.points_start = res.points.len();
    routed.paths_start = res.paths.len();
    let transpose = input.cfg.direction == super::Direction::LeftRight;
    // Прямоугольники реальных узлов (абстрактные оси).
    for (v, &slot) in lg.slot.iter().enumerate().take(lg.n) {
        let s = input.sizes[slot as usize];
        let size = if transpose { Vec2::new(s.y, s.x) } else { s };
        let left = x[v] - lg.width[v] * 0.5;
        let top = ys.layers[lg.rank[v] as usize].0;
        res.rects[slot as usize] = Rect::from_min_size(Pos2::new(left, top), size);
    }
    let radius = radius_for(cfg.edge_style, cfg.edge_radius);
    let mut raw: Vec<Pos2> = Vec::new();
    let mut rounded: Vec<Pos2> = Vec::new();
    let push_path = |raw: &mut Vec<Pos2>,
                     rounded: &mut Vec<Pos2>,
                     res: &mut LayoutResult,
                     edge: u32,
                     reversed: bool,
                     self_loop: bool,
                     arrow: (Pos2, Vec2),
                     label_at: Pos2| {
        round_corners(raw, radius, rounded);
        let start = res.points.len() as u32;
        res.points.extend_from_slice(rounded);
        let end = res.points.len() as u32;
        let mut bbox = Rect::NOTHING;
        for p in rounded.iter() {
            bbox = bbox.union(Rect::from_min_max(*p, *p));
        }
        bbox = bbox.union(Rect::from_min_max(arrow.0, arrow.0));
        res.paths.push(EdgePath {
            edge,
            points: (start, end),
            reversed,
            self_loop,
            arrow,
            label_at,
            bbox,
        });
    };
    let ly = &ys.layers;
    let gt = &ys.gap_top;

    // Прямые цепочки.
    for (c, ch) in lg.chains.iter().enumerate() {
        let verts = &lg.chain_verts[ch.verts.0 as usize..ch.verts.1 as usize];
        let edge_slot = lg.ledges[ch.edge].id;
        raw.clear();
        let v0 = verts[0];
        let vt = verts[verts.len() - 1];
        let (_, bottom0) = node_top_bottom(lg, ly, v0);
        let (top_t, _) = node_top_bottom(lg, ly, vt);
        let out_x = routed.chain_out_x[c];
        let in_x = routed.chain_in_x[c];
        if cfg.edge_style == super::EdgeStyle::Straight {
            raw.push(Pos2::new(out_x, bottom0));
            let end = Pos2::new(in_x, top_t);
            let d = end - raw[0];
            let len = d.length().max(1e-3);
            let dir = d / len;
            raw.push(end - dir * ARROW_LEN);
            let label_at = raw[0] + dir * 8.0 + Vec2::new(3.0, 0.0);
            push_path(
                &mut raw,
                &mut rounded,
                res,
                edge_slot,
                false,
                false,
                (end, dir),
                label_at,
            );
            continue;
        }
        raw.push(Pos2::new(out_x, bottom0));
        for j in 0..verts.len() - 1 {
            let a = verts[j];
            let b = verts[j + 1];
            let xa = if j == 0 { out_x } else { x[a as usize] };
            let xb = if j + 2 == verts.len() {
                in_x
            } else {
                x[b as usize]
            };
            let g = lg.rank[a as usize] as usize + 1;
            if let Some(t) = routed.seg_track[routed.seg_start[c] + j] {
                let yt = track_y(gt, g, t, nl, cfg);
                raw.push(Pos2::new(xa, yt));
                raw.push(Pos2::new(xb, yt));
            }
            let (top_b, _) = node_top_bottom(lg, ly, b);
            raw.push(Pos2::new(xb, top_b));
        }
        // Укоротить на стрелку (не выше предыдущей точки маршрута).
        let last = raw.len() - 1;
        let floor_y = raw[last - 1].y;
        raw[last].y = (raw[last].y - ARROW_LEN).max(floor_y);
        let label_at = Pos2::new(out_x + 3.0, bottom0 + 3.0);
        push_path(
            &mut raw,
            &mut rounded,
            res,
            edge_slot,
            false,
            false,
            (Pos2::new(in_x, top_t), Vec2::new(0.0, 1.0)),
            label_at,
        );
    }

    // Внешние каналы: обратные рёбра и длинные прямые.
    for (b, &(ei, u, v)) in lg.back.iter().enumerate() {
        let edge_slot = lg.ledges[ei].id;
        raw.clear();
        let (_, bottom_u) = node_top_bottom(lg, ly, u);
        let (top_v, _) = node_top_bottom(lg, ly, v);
        let pu = routed.back_out_x[b];
        let pv = routed.back_in_x[b];
        let cx = routed.back_channel_x[b];
        let (t_lo, t_hi) = routed.back_track[b];
        let y_lo = track_y(gt, lg.rank[u as usize] as usize + 1, t_lo, nl, cfg);
        let y_hi = track_y(gt, lg.rank[v as usize] as usize, t_hi, nl, cfg);
        raw.push(Pos2::new(pu, bottom_u));
        raw.push(Pos2::new(pu, y_lo));
        raw.push(Pos2::new(cx, y_lo));
        raw.push(Pos2::new(cx, y_hi));
        raw.push(Pos2::new(pv, y_hi));
        raw.push(Pos2::new(pv, top_v - ARROW_LEN));
        let label_at = Pos2::new(pu + 3.0, bottom_u + 3.0);
        push_path(
            &mut raw,
            &mut rounded,
            res,
            edge_slot,
            lg.rank[u as usize] >= lg.rank[v as usize],
            false,
            (Pos2::new(pv, top_v), Vec2::new(0.0, 1.0)),
            label_at,
        );
    }

    // Петли: справа от узла; несколько петель одного узла — стопкой наружу.
    // Номер петли у узла — счётчик по вершине (O(1), не пересчёт списка).
    let mut loops_seen: Vec<u32> = if lg.self_loops.is_empty() {
        Vec::new()
    } else {
        vec![0; lg.n]
    };
    for &(ei, v) in &lg.self_loops {
        let edge_slot = lg.ledges[ei].id;
        raw.clear();
        let k = loops_seen[v as usize] as f32;
        loops_seen[v as usize] += 1;
        let slot = lg.slot[v as usize];
        let r = res.rects[slot as usize];
        let (top, _) = node_top_bottom(lg, ly, v);
        let h = r.height();
        let right = r.max.x;
        let spread = (h * 0.2 / (k + 1.0)).min(6.0);
        let y_a = top + h * 0.3 - k * spread;
        let y_b = top + h * 0.7 + k * spread;
        let out = cfg.channel_gap + k * (cfg.track_gap * 0.6);
        raw.push(Pos2::new(right, y_a));
        raw.push(Pos2::new(right + out, y_a));
        raw.push(Pos2::new(right + out, y_b));
        raw.push(Pos2::new(right + ARROW_LEN, y_b));
        let label_at = Pos2::new(right + 3.0, y_a - 3.0);
        push_path(
            &mut raw,
            &mut rounded,
            res,
            edge_slot,
            true,
            true,
            (Pos2::new(right, y_b), Vec2::new(-1.0, 0.0)),
            label_at,
        );
    }
}

/// Узлы, упорядоченные по верхнему краю: сколько из них задевает коридор.
struct RowIndex {
    rects: Vec<Rect>,
    /// Наибольший нижний край среди узлов до этого включительно.
    bottom: Vec<f32>,
}

impl RowIndex {
    fn new(rects: &[Rect]) -> Self {
        let mut rects: Vec<Rect> = rects
            .iter()
            .copied()
            .filter(|r| *r != Rect::NOTHING)
            .collect();
        rects.sort_unstable_by(|a, b| a.min.y.total_cmp(&b.min.y));
        let mut max = f32::NEG_INFINITY;
        let bottom = rects
            .iter()
            .map(|r| {
                max = max.max(r.max.y);
                max
            })
            .collect();
        Self { rects, bottom }
    }

    fn hits(&self, area: Rect) -> usize {
        let from = self.bottom.partition_point(|&y| y < area.min.y);
        let to = self.rects.partition_point(|r| r.min.y <= area.max.y);
        self.rects
            .get(from..to)
            .unwrap_or_default()
            .iter()
            .filter(|r| r.intersects(area))
            .count()
    }
}

/// `Manual`: позиции из `Node::pos`, простые маршруты без дорожек.
pub(crate) fn manual(input: &LayoutInput<'_>, res: &mut LayoutResult) {
    let cfg = input.cfg;
    let transpose = cfg.direction == super::Direction::LeftRight;
    let t = |p: Pos2| if transpose { Pos2::new(p.y, p.x) } else { p };
    let ts = |s: Vec2| if transpose { Vec2::new(s.y, s.x) } else { s };
    // Сетка для узлов без позиции.
    let mut cell = Vec2::ZERO;
    for (i, a) in input.alive.iter().enumerate() {
        if *a {
            cell = cell.max(ts(input.sizes[i]));
        }
    }
    cell += Vec2::new(cfg.node_gap * 2.0, cfg.layer_gap);
    let mut auto_i = 0usize;
    for slot in 0..input.alive.len() {
        if !input.alive[slot] {
            continue;
        }
        let size = ts(input.sizes[slot]);
        let pos = match input.manual_pos[slot] {
            Some(p) if p.is_finite() => t(Pos2::new(
                egui_mods_core::sanitize::clamp_or(p.x, -1e12, 1e12, 0.0),
                egui_mods_core::sanitize::clamp_or(p.y, -1e12, 1e12, 0.0),
            )),
            _ => {
                let col = (auto_i % 8) as f32;
                let row = (auto_i / 8) as f32;
                auto_i += 1;
                Pos2::new(col * cell.x, row * cell.y)
            }
        };
        res.rects[slot] = Rect::from_min_size(pos, size);
    }
    let radius = radius_for(cfg.edge_style, cfg.edge_radius);
    let mut raw = Vec::new();
    let mut rounded = Vec::new();
    // Нужен только рёбрам вверх.
    let mut rows = None;
    for e in input.edges {
        if !input.alive[e.from as usize] || !input.alive[e.to as usize] {
            continue;
        }
        let a = res.rects[e.from as usize];
        let b = res.rects[e.to as usize];
        raw.clear();
        let (arrow, label_at) = if e.from == e.to {
            let y_a = a.min.y + a.height() * 0.3;
            let y_b = a.min.y + a.height() * 0.7;
            raw.push(Pos2::new(a.max.x, y_a));
            raw.push(Pos2::new(a.max.x + cfg.channel_gap, y_a));
            raw.push(Pos2::new(a.max.x + cfg.channel_gap, y_b));
            raw.push(Pos2::new(a.max.x + ARROW_LEN, y_b));
            (
                (Pos2::new(a.max.x, y_b), Vec2::new(-1.0, 0.0)),
                Pos2::new(a.max.x + 3.0, y_a - 3.0),
            )
        } else if cfg.edge_style == super::EdgeStyle::Straight {
            let start = a.center_bottom();
            let end = b.center_top();
            let d = end - start;
            let dir = d / d.length().max(1e-3);
            raw.push(start);
            raw.push(end - dir * ARROW_LEN);
            ((end, dir), start + dir * 8.0)
        } else {
            let start = Pos2::new(a.center().x, a.max.y);
            let end = Pos2::new(b.center().x, b.min.y);
            raw.push(start);
            if end.y >= start.y + cfg.layer_gap {
                let mid = start.y + (end.y - start.y) * 0.5;
                raw.push(Pos2::new(start.x, mid));
                raw.push(Pos2::new(end.x, mid));
            } else {
                // Обход: вниз, в боковой коридор (слева или справа от обоих —
                // где меньше чужих узлов на пути), вверх, к цели.
                let y1 = start.y + cfg.layer_gap * 0.5;
                let y2 = end.y - cfg.layer_gap * 0.5;
                let xl = a.min.x.min(b.min.x) - cfg.channel_gap;
                let xr = a.max.x.max(b.max.x) + cfg.channel_gap;
                let rows = rows.get_or_insert_with(|| RowIndex::new(&res.rects));
                let hits = |x: f32| -> usize {
                    let corridor = Rect::from_min_max(
                        Pos2::new(x.min(start.x).min(end.x), y2.min(y1)),
                        Pos2::new(x.max(start.x).max(end.x), y1.max(y2)),
                    );
                    let own = [a, b].iter().filter(|r| r.intersects(corridor)).count();
                    rows.hits(corridor) - own
                };
                let x = if hits(xr) < hits(xl) { xr } else { xl };
                raw.push(Pos2::new(start.x, y1));
                raw.push(Pos2::new(x, y1));
                raw.push(Pos2::new(x, y2));
                raw.push(Pos2::new(end.x, y2));
            }
            raw.push(Pos2::new(end.x, end.y - ARROW_LEN));
            (
                (end, Vec2::new(0.0, 1.0)),
                Pos2::new(start.x + 3.0, start.y + 3.0),
            )
        };
        round_corners(&raw, radius, &mut rounded);
        let start = res.points.len() as u32;
        res.points.extend_from_slice(&rounded);
        let end = res.points.len() as u32;
        let mut bbox = Rect::NOTHING;
        for p in &rounded {
            bbox = bbox.union(Rect::from_min_max(*p, *p));
        }
        bbox = bbox.union(Rect::from_min_max(arrow.0, arrow.0));
        res.paths.push(EdgePath {
            edge: e.id,
            points: (start, end),
            reversed: false,
            self_loop: e.from == e.to,
            arrow,
            label_at,
            bbox,
        });
    }
    // Порядок: по (y, x).
    let mut order: Vec<u32> = (0..input.alive.len() as u32)
        .filter(|&s| input.alive[s as usize])
        .collect();
    order.sort_by(|a, b| {
        let ra = res.rects[*a as usize];
        let rb = res.rects[*b as usize];
        ra.min
            .y
            .total_cmp(&rb.min.y)
            .then(ra.min.x.total_cmp(&rb.min.x))
            .then(a.cmp(b))
    });
    res.order = order;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::components::Comp;
    use crate::layout::{LayoutEdge, coords, cycles, order, rank};

    /// Прежний (квадратичный) выбор каналов обратных рёбер — эталон.
    fn channels_reference(lg: &Lg, x: &[f32], cfg: &LayoutConfig) -> Vec<f32> {
        let nb = lg.back.len();
        let mut back_order: Vec<usize> = (0..nb).collect();
        back_order.sort_by_key(|&i| {
            let (e, u, v) = lg.back[i];
            (lg.rank[u as usize] - lg.rank[v as usize], e)
        });
        let mut placed: Vec<(usize, usize, f32)> = Vec::new();
        let mut out = vec![0.0f32; nb];
        for &bi in &back_order {
            let (_, u, v) = lg.back[bi];
            let r0 = lg.rank[v as usize] as usize;
            let r1 = lg.rank[u as usize] as usize;
            let mut base = f32::INFINITY;
            for layer in &lg.layers[r0..=r1] {
                for &w in layer {
                    base = base.min(x[w as usize] - lg.width[w as usize] * 0.5);
                }
            }
            for &(p0, p1, px) in &placed {
                if p0 <= r1 && r0 <= p1 {
                    base = base.min(px);
                }
            }
            let cx = base - cfg.channel_gap;
            placed.push((r0, r1, cx));
            out[bi] = cx;
        }
        out
    }

    /// Случайный связный граф с обратными рёбрами и петлями.
    fn random_edges(n: u32, seed: u64) -> Vec<LayoutEdge> {
        let mut s = seed;
        let mut next = move |m: u32| {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((s >> 33) % u64::from(m.max(1))) as u32
        };
        let mut edges = Vec::new();
        let push = |from: u32, to: u32, edges: &mut Vec<LayoutEdge>| {
            edges.push(LayoutEdge {
                id: edges.len() as u32,
                from,
                to,
                from_port: 0,
                to_port: 0,
                order: 2,
            });
        };
        for v in 1..n {
            push(next(v), v, &mut edges);
        }
        for _ in 0..n {
            let a = next(n);
            let b = next(n);
            push(a, b, &mut edges);
        }
        edges
    }

    #[test]
    fn row_index_counts_like_a_full_scan() {
        let mut seed = 5_u64;
        let mut rnd = |n: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 33) % n) as f32
        };
        let mut found = 0;
        for n in [0, 1, 7, 200] {
            let mut rects: Vec<Rect> = (0..n)
                .map(|_| {
                    let size = Vec2::new(rnd(60), rnd(300));
                    Rect::from_min_size(Pos2::new(rnd(900), rnd(900)), size)
                })
                .collect();
            rects.push(Rect::NOTHING);
            let index = RowIndex::new(&rects);
            for _ in 0..300 {
                let min = Pos2::new(rnd(1000) - 50.0, rnd(1000) - 50.0);
                let area = Rect::from_min_size(min, Vec2::new(rnd(80), rnd(400)));
                let want = rects
                    .iter()
                    .filter(|r| **r != Rect::NOTHING && r.intersects(area))
                    .count();
                assert_eq!(index.hits(area), want);
                found += want;
            }
        }
        assert!(found > 1000);
    }

    #[test]
    fn back_edge_channels_match_quadratic_reference() {
        let cfg = LayoutConfig::default();
        let mut checked_back = 0usize;
        for seed in 0..24u64 {
            let n = 12 + (seed as u32 % 5) * 9;
            let edges = random_edges(n, seed + 1);
            let sizes: Vec<Vec2> = (0..n)
                .map(|i| Vec2::new(60.0 + (i % 7) as f32 * 13.0, 30.0 + (i % 3) as f32 * 11.0))
                .collect();
            let alive = vec![true; n as usize];
            let manual = vec![None; n as usize];
            let input = LayoutInput {
                sizes: &sizes,
                alive: &alive,
                edges: &edges,
                entry: Some(0),
                cfg: &cfg,
                manual_pos: &manual,
            };
            let comp = Comp {
                nodes: (0..n).collect(),
                edges: (0..edges.len()).collect(),
            };
            let mut lg = cycles::build(&input, &comp, &|s| sizes[s as usize]);
            rank::assign(&mut lg);
            order::build_layers(&mut lg, &cfg);
            order::minimize_crossings(&mut lg, &cfg, &Default::default());
            let x = coords::assign_x(&lg, &cfg);
            let routed = route(&lg, &x, &cfg);
            let want = channels_reference(&lg, &x, &cfg);
            assert_eq!(routed.back_channel_x, want, "seed {seed}");
            checked_back += want.len();
        }
        assert!(
            checked_back > 20,
            "выборка без обратных рёбер: {checked_back}"
        );
    }
}
