//! Отрисовка узла: рамка, шапка, тело (галлеи из кэша по bucket), LOD,
//! подсветка строк/ключей, футер «… +N».

use std::sync::Arc;

use egui::epaint::TextShape;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, CornerRadius, Galley, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use emath::TSTransform;

use super::edges::with_alpha;
use super::{PaintCtx, bucket_for, bucket_zoom, footer_text};
use crate::body::FontKind;
use crate::config::GraphConfig;
use crate::graph::{Graph, Node};
use crate::ids::NodeId;
use crate::state::{CachedGalleys, GraphState};
use crate::theme::GraphTheme;
use crate::view::GraphView;

/// Стиль узла в кадре.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NodeStyle {
    pub selected: bool,
    pub hovered: bool,
    pub dimmed: bool,
    /// Alpha появления (новые узлы при анимации).
    pub alpha: f32,
}

/// Что под курсором внутри узла.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum BodyHit {
    Header,
    Line(usize),
    Footer,
    Padding,
}

/// Хит-тест по вертикали внутри узла (графовые координаты).
pub(crate) fn body_hit(
    cfg: &GraphConfig,
    rect: Rect,
    p: Pos2,
    lines_shown: u32,
    truncated: bool,
) -> BodyHit {
    let header_h = cfg.header_height();
    let line_h = cfg.line_height();
    let y = p.y - rect.min.y;
    if y < header_h {
        return BodyHit::Header;
    }
    let y = y - header_h - cfg.node_padding.y;
    if y < 0.0 {
        return BodyHit::Padding;
    }
    let i = (y / line_h).floor();
    if i < lines_shown as f32 {
        return BodyHit::Line(i as usize);
    }
    if truncated && i < lines_shown as f32 + 1.0 {
        return BodyHit::Footer;
    }
    BodyHit::Padding
}

fn font_for(theme: &GraphTheme, kind: FontKind, size: f32) -> egui::FontId {
    match kind {
        FontKind::Mono => theme.mono(size),
        FontKind::Ui => theme.ui(size),
        FontKind::Bold => match &theme.font_bold {
            Some(f) => egui::FontId::new(size, f.clone()),
            None => theme.mono(size),
        },
    }
}

fn job_for_line<N>(node: &Node<N>, line: usize, theme: &GraphTheme, size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.break_on_newline = false;
    job.wrap.max_width = f32::INFINITY;
    if let Some(l) = node.body.line_ref(line) {
        for s in l.spans {
            let text = node.body.span_text(s);
            job.append(
                text,
                0.0,
                TextFormat {
                    font_id: font_for(theme, s.font, size),
                    color: s.color,
                    ..Default::default()
                },
            );
        }
    }
    job
}

/// Ключ валидности кэша галлей узла: тело + заголовки + лимит строк.
fn galley_hash<N>(node: &Node<N>, lines_shown: u32, truncated: bool, text_fp: u64) -> u64 {
    use std::hash::{BuildHasher, Hash, Hasher};
    let mut h = foldhash::fast::FixedState::with_seed(0x67616C).build_hasher();
    node.body.hash().hash(&mut h);
    node.title.hash(&mut h);
    node.subtitle.hash(&mut h);
    lines_shown.hash(&mut h);
    truncated.hash(&mut h);
    text_fp.hash(&mut h);
    h.finish()
}

fn build_galleys<N>(
    painter: &Painter,
    node: &Node<N>,
    generation: u32,
    cfg: &GraphConfig,
    theme: &GraphTheme,
    bucket: u16,
    lines_shown: u32,
    truncated: bool,
    text_fp: u64,
    fmt: &mut String,
    built: &mut u64,
) -> CachedGalleys {
    let size = cfg.font_size * bucket_zoom(bucket, cfg.lod.zoom_buckets);
    let title = painter.layout_no_wrap(
        node.title.to_string(),
        font_for(theme, FontKind::Bold, size),
        theme.title,
    );
    let subtitle = node
        .subtitle
        .as_ref()
        .map(|s| painter.layout_no_wrap(s.to_string(), theme.mono(size), theme.subtitle));
    let mut lines: Vec<Arc<Galley>> = Vec::with_capacity(lines_shown as usize);
    for i in 0..lines_shown as usize {
        lines.push(painter.layout_job(job_for_line(node, i, theme, size)));
    }
    let footer = truncated.then(|| {
        footer_text(node.body.line_count() - lines_shown as usize, fmt);
        painter.layout_no_wrap(fmt.clone(), theme.mono(size), theme.subtitle)
    });
    *built += lines.len() as u64 + 1;
    CachedGalleys {
        generation,
        hash: galley_hash(node, lines_shown, truncated, text_fp),
        title,
        subtitle,
        lines,
        footer,
        last_used: 0,
    }
}

/// Получить галлеи узла: точный bucket, при анимации камеры — ближайший
/// имеющийся. Возвращает ключ записи в кэше.
fn galleys_key<N>(
    painter: &Painter,
    state: &mut GraphState,
    node: &Node<N>,
    id: NodeId,
    cfg: &GraphConfig,
    theme: &GraphTheme,
    ctx_fp: u64,
    bucket: u16,
    exact: bool,
    // `body`: нужны ли галлеи тела (LOD 1 — только заголовок).
    body: bool,
) -> (u32, u16) {
    let slot = id.slot();
    let lines_shown = if body {
        state.layout.lines_shown[slot as usize]
    } else {
        0
    };
    let truncated = body && state.layout.truncated[slot as usize];
    let want_hash = galley_hash(node, lines_shown, truncated, ctx_fp);
    let frame = state.galleys.frame;
    let valid = |c: &CachedGalleys| c.generation == id.generation() && c.hash == want_hash;
    if let Some(c) = state.galleys.map.get_mut(&(slot, bucket))
        && valid(c)
    {
        c.last_used = frame;
        return (slot, bucket);
    }
    if !exact
        && let Some(nb) = state.galleys.nearest_bucket(slot, bucket)
        && let Some(c) = state.galleys.map.get_mut(&(slot, nb))
        && valid(c)
    {
        c.last_used = frame;
        return (slot, nb);
    }
    let mut fmt = std::mem::take(&mut state.scratch.fmt);
    let mut g = build_galleys(
        painter,
        node,
        id.generation(),
        cfg,
        theme,
        bucket,
        lines_shown,
        truncated,
        ctx_fp,
        &mut fmt,
        &mut state.stats.galleys_built,
    );
    state.scratch.fmt = fmt;
    g.last_used = frame;
    state.galleys.insert(slot, bucket, g);
    (slot, bucket)
}

fn text_shape(pos: Pos2, galley: &Arc<Galley>, scale: f32, color: Color32) -> TextShape {
    let mut shape = TextShape::new(Pos2::ZERO, galley.clone(), color);
    if (scale - 1.0).abs() > 1e-4 {
        shape.transform(TSTransform::new(pos.to_vec2(), scale));
    } else {
        shape.pos = pos;
    }
    shape
}

/// Нарисовать узел.
pub(crate) fn paint_node<N>(
    ctx: &PaintCtx<'_>,
    graph: &Graph<N>,
    view: &dyn GraphView<N>,
    state: &mut GraphState,
    slot: u32,
    style: NodeStyle,
) {
    let Some(node) = graph.node_by_slot(slot) else {
        return;
    };
    let Some(id) = graph.node_id_of_slot(slot) else {
        return;
    };
    let cfg = ctx.cfg;
    let theme = ctx.theme;
    let zoom = ctx.zoom;
    let rect_g = state.drawn_rect(slot);
    if rect_g == Rect::NOTHING {
        return;
    }
    let rect = ctx.rect_to_screen(rect_g);
    let mut alpha = style.alpha;
    if style.dimmed {
        alpha *= f32::from(theme.node_dim_alpha) / 255.0;
    }
    let mut painter = ctx.painter.with_clip_rect(ctx.canvas);
    painter.set_opacity(alpha);
    let kind_color = node.color.unwrap_or(theme.node_color(node.kind));
    let radius = CornerRadius::same((theme.node_radius * zoom).round().clamp(0.0, 255.0) as u8);

    // LOD 0: только заливка.
    if zoom < cfg.lod.header_min_zoom {
        painter.rect(
            rect,
            radius,
            with_alpha(kind_color, 140),
            Stroke::new(1.0, with_alpha(kind_color, 200)),
            StrokeKind::Inside,
        );
        return;
    }

    // Свечение выделения — вне клипа узла.
    if style.selected {
        let mut glow = egui::epaint::RectShape::new(
            rect.expand(2.0),
            radius,
            theme.selection_glow,
            Stroke::NONE,
            StrokeKind::Outside,
        );
        glow.blur_width = 8.0;
        painter.add(glow);
    }
    // Фон + рамка.
    let border = if style.selected {
        Stroke::new(2.0, theme.selection)
    } else if style.hovered {
        Stroke::new(1.0, theme.node_border_hover)
    } else {
        Stroke::new(1.0, theme.node_border)
    };
    painter.rect(rect, radius, theme.node_bg, border, StrokeKind::Inside);

    // Шапка.
    let header_h = cfg.header_height() * zoom;
    let header = Rect::from_min_size(rect.min, Vec2::new(rect.width(), header_h));
    let header_r = CornerRadius {
        nw: radius.nw,
        ne: radius.ne,
        sw: 0,
        se: 0,
    };
    let mut clip = painter;
    clip.set_clip_rect(rect.shrink(border.width.min(1.0)).intersect(ctx.canvas));
    clip.rect_filled(header, header_r, theme.header_bg);
    let strip_w = (3.0 * zoom).clamp(1.0, 4.0);
    clip.rect_filled(
        Rect::from_min_size(header.min, Vec2::new(strip_w, header_h)),
        CornerRadius {
            nw: radius.nw,
            ne: 0,
            sw: 0,
            se: 0,
        },
        kind_color,
    );
    clip.line_segment(
        [header.left_bottom(), header.right_bottom()],
        Stroke::new(1.0, with_alpha(theme.node_border, 160)),
    );

    let lines_shown = state.layout.lines_shown[slot as usize] as usize;
    let truncated = state.layout.truncated[slot as usize];
    let pad = cfg.node_padding * zoom;
    let line_h = cfg.line_height() * zoom;
    let body_top = rect.min.y + header_h + pad.y;
    let text_x = rect.min.x + strip_w + pad.x;

    // Галлеи нужны и для заголовка (LOD 1), и для тела (LOD 2).
    {
        let bucket = bucket_for(zoom, cfg.lod.zoom_buckets);
        let body_text = zoom >= cfg.lod.text_min_zoom;
        let key = galleys_key(
            &clip,
            state,
            node,
            id,
            cfg,
            theme,
            ctx.text_fp,
            bucket,
            !ctx.camera_animating,
            body_text,
        );
        let scale = zoom / bucket_zoom(key.1, cfg.lod.zoom_buckets);
        let hovered_line = state.hovered_line.filter(|(h, _)| *h == id).map(|(_, l)| l);
        let active_key = state.active_key;
        let g = &state.galleys.map[&key];
        // Заголовок (faux-bold при отсутствии жирного шрифта).
        let th = g.title.rect.height() * scale;
        let ty = header.center().y - th * 0.5;
        clip.add(text_shape(
            Pos2::new(text_x, ty),
            &g.title,
            scale,
            theme.title,
        ));
        if theme.font_bold.is_none() {
            clip.add(text_shape(
                Pos2::new(text_x + 0.5 * scale.max(0.5), ty),
                &g.title,
                scale,
                theme.title,
            ));
        }
        if let Some(sub) = &g.subtitle {
            let sw = sub.rect.width() * scale;
            let sx = rect.max.x - pad.x - sw;
            if sx > text_x + g.title.rect.width() * scale + 8.0 * zoom {
                let sy = header.center().y - sub.rect.height() * scale * 0.5;
                clip.add(text_shape(Pos2::new(sx, sy), sub, scale, theme.subtitle));
            }
        }
        // Строки — только при достаточном zoom.
        for (i, galley) in g
            .lines
            .iter()
            .enumerate()
            .take(if body_text { lines_shown } else { 0 })
        {
            let y0 = body_top + i as f32 * line_h;
            if y0 > ctx.canvas.max.y || y0 + line_h < ctx.canvas.min.y {
                continue;
            }
            let line_rect = Rect::from_min_max(
                Pos2::new(rect.min.x + strip_w, y0),
                Pos2::new(rect.max.x, y0 + line_h),
            );
            if hovered_line == Some(i) {
                clip.rect_filled(line_rect, CornerRadius::ZERO, theme.line_hover);
            }
            let meta = node.body.lines()[i];
            // Подсветка ключей.
            if active_key != 0 {
                for s in &node.body.spans()[meta.spans.0 as usize..meta.spans.1 as usize] {
                    if s.key == active_key {
                        let x0 = galley
                            .pos_from_cursor(egui::text::CCursor::new(s.chars.0 as usize))
                            .min
                            .x
                            * scale;
                        let x1 = galley
                            .pos_from_cursor(egui::text::CCursor::new(s.chars.1 as usize))
                            .min
                            .x
                            * scale;
                        let hr = Rect::from_min_max(
                            Pos2::new(text_x + x0 - 1.0, y0 + 1.0),
                            Pos2::new(text_x + x1 + 1.0, y0 + line_h - 1.0),
                        );
                        clip.rect_filled(hr, CornerRadius::same(2), theme.highlight);
                    }
                }
            }
            let gh = galley.rect.height() * scale;
            let ty = y0 + (line_h - gh) * 0.5;
            let mut shape = text_shape(Pos2::new(text_x, ty), galley, scale, theme.text);
            if meta.dim {
                shape.opacity_factor = 0.55;
            }
            clip.add(shape);
        }
        if body_text
            && truncated
            && let Some(f) = &g.footer
        {
            let y0 = body_top + lines_shown as f32 * line_h;
            let gh = f.rect.height() * scale;
            clip.add(text_shape(
                Pos2::new(text_x, y0 + (line_h - gh) * 0.5),
                f,
                scale,
                theme.subtitle,
            ));
        }
    }
    if zoom < cfg.lod.text_min_zoom {
        // LOD 1: полоски вместо текста.
        let widths = state.layout.line_widths(slot);
        let bar_h = (line_h * 0.5).max(1.0);
        let color = with_alpha(theme.text_dim, 60);
        for (i, w) in widths.iter().enumerate().take(lines_shown) {
            let y0 = body_top + i as f32 * line_h + (line_h - bar_h) * 0.5;
            let bw = (w * zoom).max(2.0).min(rect.width() - pad.x * 2.0);
            clip.rect_filled(
                Rect::from_min_size(Pos2::new(text_x, y0), Vec2::new(bw, bar_h)),
                CornerRadius::ZERO,
                color,
            );
        }
    }
    view.paint_extra(node, &clip, rect, zoom);
}
