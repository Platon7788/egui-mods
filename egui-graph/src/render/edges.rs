//! Отрисовка рёбер: полилинии, стрелки, подписи, подсветка/приглушение,
//! простой маршрут после перетаскивания узла.

use std::sync::Arc;

use egui::{Color32, Mesh, Pos2, Rect, Shape, Stroke, Vec2};

use super::PaintCtx;
use crate::config::{Direction, EdgeStyle};
use crate::graph::Graph;
use crate::layout::round_corners;
use crate::state::{GraphState, PathOverride};

/// Длина стрелки в графовых единицах (как в раскладке).
const ARROW_LEN: f32 = 8.0;

/// Предел кэша галлей подписей рёбер (сверх него вытесняются самые давние).
pub(crate) const LABEL_CACHE_MAX: usize = 4096;

/// Параметры простого маршрута (копия нужных полей `LayoutConfig`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct RerouteCfg {
    pub layer_gap: f32,
    pub channel_gap: f32,
    pub radius: f32,
    pub style: EdgeStyle,
    pub direction: Direction,
}

impl Default for RerouteCfg {
    fn default() -> Self {
        Self {
            layer_gap: 40.0,
            channel_gap: 16.0,
            radius: 6.0,
            style: EdgeStyle::Orthogonal,
            direction: Direction::TopDown,
        }
    }
}

/// Простой маршрут `a → b` без дорожек: вниз, поперёк, вниз; цель выше —
/// обход слева. Для `LeftRight` — то же в транспонированных осях.
pub(crate) fn simple_route(a: Rect, b: Rect, self_loop: bool, cfg: &RerouteCfg) -> PathOverride {
    let tr = cfg.direction == Direction::LeftRight;
    let t = |p: Pos2| if tr { Pos2::new(p.y, p.x) } else { p };
    let tv = |v: Vec2| if tr { Vec2::new(v.y, v.x) } else { v };
    let a = Rect::from_min_max(t(a.min), t(a.max));
    let b = Rect::from_min_max(t(b.min), t(b.max));
    let mut raw: Vec<Pos2> = Vec::with_capacity(8);
    let mut label_at = Pos2::new(a.center().x + 3.0, a.max.y + 3.0);
    let arrow = if self_loop {
        let y_a = a.min.y + a.height() * 0.3;
        let y_b = a.min.y + a.height() * 0.7;
        label_at = Pos2::new(a.max.x + 3.0, y_a - 3.0);
        raw.push(Pos2::new(a.max.x, y_a));
        raw.push(Pos2::new(a.max.x + cfg.channel_gap, y_a));
        raw.push(Pos2::new(a.max.x + cfg.channel_gap, y_b));
        raw.push(Pos2::new(a.max.x + ARROW_LEN, y_b));
        (Pos2::new(a.max.x, y_b), Vec2::new(-1.0, 0.0))
    } else if cfg.style == EdgeStyle::Straight {
        let start = a.center_bottom();
        let end = b.center_top();
        let d = end - start;
        let dir = d / d.length().max(1e-3);
        label_at = start + dir * 8.0;
        raw.push(start);
        raw.push(end - dir * ARROW_LEN);
        (end, dir)
    } else {
        let start = Pos2::new(a.center().x, a.max.y);
        let end = Pos2::new(b.center().x, b.min.y);
        raw.push(start);
        if end.y >= start.y + cfg.layer_gap * 0.5 {
            let mid = start.y + (end.y - start.y) * 0.5;
            raw.push(Pos2::new(start.x, mid));
            raw.push(Pos2::new(end.x, mid));
        } else {
            let y1 = start.y + cfg.layer_gap * 0.5;
            let xl = a.min.x.min(b.min.x) - cfg.channel_gap;
            let y2 = end.y - cfg.layer_gap * 0.5;
            raw.push(Pos2::new(start.x, y1));
            raw.push(Pos2::new(xl, y1));
            raw.push(Pos2::new(xl, y2));
            raw.push(Pos2::new(end.x, y2));
        }
        raw.push(Pos2::new(end.x, end.y - ARROW_LEN));
        (end, Vec2::new(0.0, 1.0))
    };
    let radius = crate::layout::radius_for(cfg.style, cfg.radius);
    let mut points = Vec::with_capacity(raw.len() * 5);
    round_corners(&raw, radius, &mut points);
    for p in &mut points {
        *p = t(*p);
    }
    let arrow = (t(arrow.0), tv(arrow.1));
    let mut bbox = Rect::NOTHING;
    for p in &points {
        bbox = bbox.union(Rect::from_min_max(*p, *p));
    }
    bbox = bbox.union(Rect::from_min_max(arrow.0, arrow.0));
    PathOverride {
        points,
        arrow,
        label_at: t(label_at),
        bbox,
    }
}

/// Цвет с заменённой alpha (для premultiplied-цветов темы alpha=255) —
/// общая утилита `egui_mods_core::color`.
pub(crate) use egui_mods_core::color::with_alpha;

/// Точки ломаной без тех, что ближе `tolerance` к предыдущей оставленной:
/// издалека скругление угла меньше пикселя, а стоит как десяток отрезков.
/// Концы сохраняются.
fn extend_simplified(out: &mut Vec<Pos2>, points: impl Iterator<Item = Pos2>, tolerance: f32) {
    let start = out.len();
    let mut dropped = None;
    for p in points {
        let near = out.len() > start && out[out.len() - 1].distance_sq(p) < tolerance * tolerance;
        if near {
            dropped = Some(p);
        } else {
            out.push(p);
            dropped = None;
        }
    }
    if let Some(end) = dropped {
        // Последняя точка — конец ребра: место занимает она.
        if out.len() > start + 1 {
            out.pop();
        }
        out.push(end);
    }
}

/// Нарисовать отрезки ломаной, задевающие холст: у длинного обратного ребра
/// рамка огромна, а видна из неё пара отрезков или ничего.
fn paint_visible(ctx: &PaintCtx<'_>, pts: &[Pos2], stroke: Stroke) {
    visible_runs(pts, ctx.canvas.expand(stroke.width + 1.0), |run| {
        ctx.painter.add(Shape::line(run.to_vec(), stroke));
    });
}

/// Наибольшие куски ломаной, каждый отрезок которых задевает `area`. Стык
/// внутри `area` принадлежит обоим своим отрезкам, поэтому разрывы — только
/// снаружи.
fn visible_runs(pts: &[Pos2], area: egui::Rect, mut run: impl FnMut(&[Pos2])) {
    let mut start = None;
    for (i, [a, b]) in pts.array_windows().enumerate() {
        let hit = area.intersects(egui::Rect::from_two_pos(*a, *b));
        match (hit, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                run(&pts[s..=i]);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        run(&pts[s..]);
    }
}

/// Проход отрисовки рёбер.
#[derive(Copy, Clone, PartialEq, Eq)]
pub(crate) enum EdgePass {
    /// Все рёбра (нет активного набора) или неинцидентные (приглушённо).
    Base,
    /// Инцидентные активному набору — поверх, толще, со свечением.
    Highlight,
}

pub(crate) fn paint_edges<N>(
    ctx: &PaintCtx<'_>,
    graph: &Graph<N>,
    state: &mut GraphState,
    pass: EdgePass,
) {
    let zoom = ctx.zoom;
    let theme = ctx.theme;
    let cfg = ctx.cfg;
    let show_arrows = zoom >= cfg.lod.arrows_min_zoom;
    let ppp = ctx.ppp;
    let base_w = (1.5 * zoom).clamp(1.0, 2.5);
    let arrow_len = (ARROW_LEN * zoom).clamp(4.0, 10.0);
    let GraphState {
        layout,
        scratch,
        path_overrides,
        galleys,
        ..
    } = state;
    let frame = galleys.frame;
    let budget = cfg.lod.text_build_budget;
    let res = &layout.result;
    // Подпись — родным пиксельным размером, как текст узлов; крупнее
    // `max_text_px` — галлея лимитного размера с масштабом.
    let label_true_px = super::text_px_true(cfg.font_size * 0.85, zoom, ppp);
    // Подписи скрываются по их собственному (нарисованному) размеру.
    let show_labels = label_true_px >= cfg.lod.text_min_px;
    let label_px = super::quantize_px(label_true_px, cfg.lod.max_text_px);
    let label_scale = if label_true_px >= cfg.lod.max_text_px.floor() {
        label_true_px / f32::from(label_px)
    } else {
        1.0
    };
    let label_size = super::px_to_pt(label_px, ppp);
    // Стрелки прохода — одним mesh (без Vec на стрелку).
    let arrows: &mut Mesh = Arc::make_mut(&mut scratch.arrows_mesh);
    arrows.clear();
    for &pi in &scratch.visible_edges {
        let path = &res.paths[pi as usize];
        let related = scratch
            .related_edges
            .get(pi as usize)
            .copied()
            .unwrap_or(false);
        match pass {
            EdgePass::Base if related => continue,
            EdgePass::Highlight if !related => continue,
            _ => {}
        }
        let Some(edge) = graph.edge_by_slot(path.edge) else {
            continue;
        };
        let mut color = edge.color.unwrap_or(theme.edge_color(edge.kind));
        if path.reversed
            && !path.self_loop
            && let Some(back) = theme.edge_back
            && edge.color.is_none()
        {
            color = back;
        }
        let mut alpha = ctx.edge_alpha;
        if pass == EdgePass::Base && ctx.any_active {
            alpha *= f32::from(theme.edge_dim_alpha) / 255.0;
        }
        if alpha <= 0.002 {
            continue;
        }
        let color = with_alpha(color, (alpha * 255.0).round() as u8);
        let (points, arrow, label_at) = match path_overrides.get(&path.edge) {
            Some(o) => (&o.points[..], o.arrow, o.label_at),
            None => (res.path_points(path), path.arrow, path.label_at),
        };
        scratch.pts.clear();
        extend_simplified(
            &mut scratch.pts,
            points.iter().map(|p| ctx.to_screen(*p)),
            0.25 / ppp,
        );
        if scratch.pts.len() >= 2 {
            let w = if pass == EdgePass::Highlight {
                base_w * 1.6
            } else {
                base_w
            };
            if pass == EdgePass::Highlight {
                let glow = with_alpha(color, (alpha * 70.0) as u8);
                paint_visible(ctx, &scratch.pts, Stroke::new(w * 3.0, glow));
            }
            paint_visible(ctx, &scratch.pts, Stroke::new(w, color));
        }
        if show_arrows
            // Пропускаем стрелку у вырожденного направления: `normalized()`
            // от `Vec2::ZERO` даёт нулевой вектор — три вершины треугольника
            // схлопывались бы в точку и на теме давали чёрный артефакт.
            && arrow.1.is_finite()
            && arrow.1 != Vec2::ZERO
        {
            let tip = ctx.to_screen(arrow.0);
            let dir = arrow.1.normalized();
            let perp = Vec2::new(-dir.y, dir.x);
            let len = if pass == EdgePass::Highlight {
                arrow_len * 1.2
            } else {
                arrow_len
            };
            let base = tip - dir * len;
            let half = len * 0.38;
            let i0 = arrows.vertices.len() as u32;
            arrows.colored_vertex(tip, color);
            arrows.colored_vertex(base + perp * half, color);
            arrows.colored_vertex(base - perp * half, color);
            arrows.add_triangle(i0, i0 + 1, i0 + 2);
        }
        if show_labels {
            let label = match (&edge.label, edge.kind) {
                (Some(l), _) => Some(l.as_str()),
                (None, crate::graph::EdgeKind::True) if cfg.edge_labels => Some("T"),
                (None, crate::graph::EdgeKind::False) if cfg.edge_labels => Some("F"),
                _ => None,
            };
            if let Some(text) = label {
                // Галлея подписи кэшируется по (ребро, px) с LRU; цвет — через
                // PLACEHOLDER + fallback при отрисовке. Сборка во время
                // анимации — под тем же бюджетом кадра, что и у узлов (1 на
                // подпись); не доставшаяся рисуется ближайшим размером.
                let key = (path.edge, label_px);
                let allowed = !ctx.camera_animating
                    || budget == 0
                    || galleys.frame_built == 0
                    || galleys.frame_built < budget;
                let found = if let Some(e) = scratch.label_galleys.get_mut(&key) {
                    e.1 = frame;
                    Some((e.0.clone(), label_scale))
                } else if allowed {
                    let g = ctx.painter.layout_no_wrap(
                        text.to_owned(),
                        theme.ui(label_size),
                        Color32::PLACEHOLDER,
                    );
                    galleys.frame_built += 1;
                    scratch.label_galleys.insert(key, (g.clone(), frame));
                    Some((g, label_scale))
                } else {
                    (1..=3u16).find_map(|d| {
                        [label_px.saturating_sub(d).max(1), label_px + d]
                            .into_iter()
                            .find_map(|q| {
                                let e = scratch.label_galleys.get_mut(&(path.edge, q))?;
                                e.1 = frame;
                                Some((e.0.clone(), label_true_px / f32::from(q)))
                            })
                    })
                };
                if let Some((galley, scale)) = found {
                    let color = with_alpha(theme.edge_label, (alpha * 255.0) as u8);
                    ctx.painter.add(super::text_shape(
                        ctx.to_screen(label_at),
                        &galley,
                        scale,
                        color,
                        ppp,
                        &mut scratch.scaled,
                    ));
                }
            }
        }
    }
    if !arrows.is_empty() {
        ctx.painter.add(Shape::Mesh(scratch.arrows_mesh.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn runs(pts: &[Pos2]) -> Vec<Vec<Pos2>> {
        let area = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 100.0));
        let mut out = Vec::new();
        visible_runs(pts, area, |r| out.push(r.to_vec()));
        out
    }

    #[test]
    fn only_segments_touching_the_canvas_are_drawn() {
        // Ребро в обход холста: рамка его накрывает, отрезки — нет.
        let around = [
            pos2(50.0, -20.0),
            pos2(200.0, -20.0),
            pos2(200.0, 150.0),
            pos2(50.0, 150.0),
        ];
        assert!(runs(&around).is_empty());
        // Насквозь: оба конца снаружи, вершин внутри нет.
        let across = [pos2(-50.0, 50.0), pos2(150.0, 50.0)];
        assert_eq!(runs(&across), [across.to_vec()]);
        // Вошло, вышло, вернулось: два куска, внутренний угол цел.
        let twice = [
            pos2(-10.0, 10.0),
            pos2(50.0, 10.0),
            pos2(50.0, -30.0),
            pos2(300.0, -30.0),
            pos2(300.0, 70.0),
            pos2(20.0, 70.0),
        ];
        assert_eq!(runs(&twice), [twice[..3].to_vec(), twice[4..].to_vec()]);
        assert!(runs(&[]).is_empty() && runs(&twice[..1]).is_empty());
    }

    #[test]
    fn simplification_keeps_both_ends_and_visible_corners() {
        let simple = |pts: &[Pos2]| {
            let mut out = Vec::new();
            extend_simplified(&mut out, pts.iter().copied(), 0.25);
            out
        };
        let corner = [
            pos2(0.0, 0.0),
            pos2(9.9, 0.0),
            pos2(10.0, 0.1),
            pos2(10.0, 9.0),
        ];
        assert_eq!(simple(&corner), [corner[0], corner[1], corner[3]]);
        let end = [pos2(0.0, 0.0), pos2(9.0, 0.0), pos2(9.1, 0.0)];
        assert_eq!(simple(&end), [end[0], end[2]]);
        let tiny = [pos2(0.0, 0.0), pos2(0.1, 0.0)];
        assert_eq!(simple(&tiny), tiny);
        let big = [
            pos2(0.0, 0.0),
            pos2(5.0, 0.0),
            pos2(6.0, 1.0),
            pos2(6.0, 9.0),
        ];
        assert_eq!(simple(&big), big);
        assert!(simple(&[]).is_empty());
    }
}
