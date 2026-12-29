//! Оверлеи: пилюля статистики, пустой текст, рамка выделения, фокус.

use egui::{Align2, CornerRadius, Rect, Stroke, StrokeKind, Vec2};
use egui_mods_core::text::fill;

use super::PaintCtx;
use crate::graph::Graph;
use crate::state::GraphState;

pub(crate) fn paint_stats<N>(ctx: &PaintCtx<'_>, graph: &Graph<N>, state: &GraphState) {
    let theme = ctx.theme;
    let text = fill(
        &ctx.cfg.labels.stats,
        &[
            ("nodes", &graph.node_count().to_string()),
            ("edges", &graph.edge_count().to_string()),
            ("zoom", &((ctx.zoom * 100.0).round() as i32).to_string()),
            ("shown", &state.stats.nodes_visible.to_string()),
        ],
    );
    let font = theme.ui(11.0);
    let galley = ctx.painter.layout_no_wrap(text, font, theme.overlay_fg);
    let pad = Vec2::new(8.0, 4.0);
    let rect = Rect::from_min_size(
        ctx.canvas.min + Vec2::splat(8.0),
        galley.rect.size() + pad * 2.0,
    );
    ctx.painter
        .rect_filled(rect, CornerRadius::same(5), theme.overlay_bg);
    ctx.painter.rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0, theme.minimap_border),
        StrokeKind::Inside,
    );
    ctx.painter.galley(rect.min + pad, galley, theme.overlay_fg);
}

/// Первая раскладка ещё считается.
pub(crate) fn paint_pending(ctx: &PaintCtx<'_>) {
    if let Some(b) = &ctx.cfg.background_layout
        && !b.text.is_empty()
    {
        ctx.painter.text(
            ctx.canvas.center(),
            Align2::CENTER_CENTER,
            b.text,
            ctx.theme.ui(14.0),
            ctx.theme.text_dim,
        );
    }
}

pub(crate) fn paint_empty(ctx: &PaintCtx<'_>) {
    ctx.painter.text(
        ctx.canvas.center(),
        Align2::CENTER_CENTER,
        ctx.cfg.empty_text,
        ctx.theme.ui(14.0),
        ctx.theme.text_dim,
    );
}

pub(crate) fn paint_marquee(ctx: &PaintCtx<'_>, rect: Rect) {
    let r = rect.intersect(ctx.canvas);
    if !r.is_positive() {
        return;
    }
    ctx.painter.rect(
        r,
        CornerRadius::ZERO,
        ctx.theme.marquee_fill,
        Stroke::new(1.0, ctx.theme.marquee),
        StrokeKind::Inside,
    );
}

pub(crate) fn paint_focus_ring(ctx: &PaintCtx<'_>) {
    ctx.painter.rect_stroke(
        ctx.canvas,
        CornerRadius::ZERO,
        Stroke::new(1.0, ctx.theme.focus_ring),
        StrokeKind::Inside,
    );
}
