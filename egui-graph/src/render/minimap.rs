//! Миникарта: узлы одним mesh (пересборка только при смене раскладки /
//! геометрии), прямоугольник viewport'а, выбранные узлы поверх.

use std::sync::Arc;

use egui::{CornerRadius, Mesh, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

use super::PaintCtx;
use super::edges::with_alpha;
use crate::config::{Corner, GraphConfig};
use crate::graph::Graph;
use crate::state::GraphState;

/// Геометрия миникарты в кадре.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MinimapGeom {
    pub rect: Rect,
    pub bounds: Rect,
    pub scale: f32,
    /// Экранная точка графового `bounds.min`.
    pub origin: Pos2,
}

impl MinimapGeom {
    #[inline]
    pub(crate) fn to_mm(self, p: Pos2) -> Pos2 {
        self.origin + (p - self.bounds.min) * self.scale
    }
    #[inline]
    pub(crate) fn to_graph(self, p: Pos2) -> Pos2 {
        self.bounds.min + (p - self.origin) / self.scale
    }
}

/// Прямоугольник миникарты на холсте.
pub(crate) fn rect_of(cfg: &GraphConfig, canvas: Rect) -> Rect {
    let m = &cfg.minimap;
    let margin = m
        .margin
        .min((canvas.width().min(canvas.height()) * 0.5 - 10.0).max(0.0));
    let size = m
        .size
        .min(canvas.size() - Vec2::splat(margin * 2.0))
        .max(Vec2::splat(20.0));
    let min = match m.corner {
        Corner::TopLeft => canvas.min + Vec2::splat(margin),
        Corner::TopRight => Pos2::new(canvas.max.x - margin - size.x, canvas.min.y + margin),
        Corner::BottomLeft => Pos2::new(canvas.min.x + margin, canvas.max.y - margin - size.y),
        Corner::BottomRight => canvas.max - size - Vec2::splat(margin),
    };
    Rect::from_min_size(min, size)
}

/// Геометрия, если миникарту нужно показывать.
pub(crate) fn geometry(cfg: &GraphConfig, state: &GraphState, canvas: Rect) -> Option<MinimapGeom> {
    if !cfg.minimap.show {
        return None;
    }
    let bounds = state.layout_bounds()?;
    if cfg.minimap.auto_hide_when_fits
        && state
            .camera
            .visible_graph_rect(canvas)
            .contains_rect(bounds)
    {
        return None;
    }
    let rect = rect_of(cfg, canvas);
    let inner = rect.shrink(6.0);
    let scale =
        (inner.width() / bounds.width().max(1.0)).min(inner.height() / bounds.height().max(1.0));
    let content = bounds.size() * scale;
    let origin = inner.min + (inner.size() - content) * 0.5;
    Some(MinimapGeom {
        rect,
        bounds,
        scale,
        origin,
    })
}

pub(crate) fn paint_minimap<N>(
    ctx: &PaintCtx<'_>,
    graph: &Graph<N>,
    state: &mut GraphState,
    geom: MinimapGeom,
) {
    let theme = ctx.theme;
    let painter = ctx.painter;
    painter.rect(
        geom.rect,
        CornerRadius::same(4),
        theme.minimap_bg,
        Stroke::new(1.0, theme.minimap_border),
        StrokeKind::Inside,
    );
    let clip = painter.with_clip_rect(geom.rect);

    // Mesh узлов и рёбер — пересобираем при смене раскладки/геометрии/анимации.
    let style = {
        use std::hash::{BuildHasher as _, Hash as _, Hasher as _};
        let mut h = foldhash::fast::FixedState::default().build_hasher();
        (
            theme.text_dim,
            theme.block,
            theme.entry,
            theme.exit,
            theme.custom,
        )
            .hash(&mut h);
        (ctx.cfg.minimap.edges, ctx.cfg.minimap.max_edges).hash(&mut h);
        h.finish()
    };
    let key = (geom.rect, geom.bounds, style);
    let dirty = state.layout.minimap_dirty
        || state.scratch.minimap_key != Some(key)
        || state.anim.is_some();
    if dirty {
        let show_edges = ctx.cfg.minimap.edges && graph.edge_count() <= ctx.cfg.minimap.max_edges;
        let GraphState {
            layout,
            scratch,
            rects,
            anim,
            ..
        } = state;
        let mesh: &mut Mesh = Arc::make_mut(&mut scratch.minimap_mesh);
        mesh.clear();
        if show_edges {
            let ec = with_alpha(theme.text_dim, 90);
            for path in &layout.result.paths {
                let (a, b) = layout.edge_ends[path.edge as usize];
                if a == u32::MAX || a == b {
                    continue;
                }
                let ra = rects[a as usize];
                let rb = rects[b as usize];
                if ra == Rect::NOTHING || rb == Rect::NOTHING {
                    continue;
                }
                let p0 = geom.to_mm(ra.center());
                let p1 = geom.to_mm(rb.center());
                add_line(mesh, p0, p1, 1.0, ec);
            }
        }
        for slot in &layout.result.order {
            let r = {
                let r = rects[*slot as usize];
                if let Some(a) = anim
                    && let Some(from) = a.from.get(*slot as usize)
                    && *from != Rect::NOTHING
                {
                    let e = crate::camera::ease_out_cubic(a.t);
                    Rect::from_min_size(from.min + (r.min - from.min) * e, r.size())
                } else {
                    r
                }
            };
            if r == Rect::NOTHING {
                continue;
            }
            let Some(node) = graph.node_by_slot(*slot) else {
                continue;
            };
            let color = node.color.unwrap_or(theme.node_color(node.kind));
            let mm = Rect::from_min_max(geom.to_mm(r.min), geom.to_mm(r.max));
            let mm = Rect::from_min_size(mm.min, mm.size().max(Vec2::splat(2.0)));
            mesh.add_colored_rect(mm, with_alpha(color, 170));
        }
        scratch.minimap_key = Some(key);
        layout.minimap_dirty = false;
    }
    clip.add(Shape::Mesh(state.scratch.minimap_mesh.clone()));

    // Выбранные — поверх.
    let mut selected = Mesh::default();
    for id in &state.selection {
        if let Some(r) = state.position(*id) {
            let mm = Rect::from_min_max(geom.to_mm(r.min), geom.to_mm(r.max));
            selected.add_colored_rect(
                Rect::from_min_size(mm.min, mm.size().max(Vec2::splat(2.0))),
                theme.selection,
            );
        }
    }
    if !selected.is_empty() {
        clip.add(Shape::mesh(selected));
    }
    // Viewport.
    let vis = state.camera.visible_graph_rect(ctx.canvas);
    let vr = Rect::from_min_max(geom.to_mm(vis.min), geom.to_mm(vis.max)).intersect(geom.rect);
    if vr.is_positive() {
        clip.rect(
            vr,
            CornerRadius::ZERO,
            with_alpha(theme.minimap_view, 40),
            Stroke::new(1.0, theme.minimap_view),
            StrokeKind::Inside,
        );
    }
}

/// Тонкий отрезок как квад в mesh.
fn add_line(mesh: &mut Mesh, a: Pos2, b: Pos2, w: f32, color: egui::Color32) {
    let d = b - a;
    let len = d.length();
    if len < 0.5 {
        return;
    }
    let n = Vec2::new(-d.y, d.x) / len * (w * 0.5);
    let idx = mesh.vertices.len() as u32;
    mesh.colored_vertex(a + n, color);
    mesh.colored_vertex(b + n, color);
    mesh.colored_vertex(b - n, color);
    mesh.colored_vertex(a - n, color);
    mesh.add_triangle(idx, idx + 1, idx + 2);
    mesh.add_triangle(idx, idx + 2, idx + 3);
}
