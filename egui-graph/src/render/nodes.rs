//! Отрисовка узла: рамка, шапка, тело (галлеи из кэша по размеру шрифта в
//! физических пикселях), LOD в пикселях, подсветка строк/ключей, футер
//! «… +N».
//!
//! Текст рисуется в родном пиксельном размере: галлея строится шрифтом
//! `px / ppp` пунктов (`px` — целое), позиция привязана к физическим
//! пикселям, трансформации нет. Растяжение допустимо только временно (во
//! время анимации камеры, пока точный размер не собран) и для текста
//! крупнее `lod.max_text_px`.

use std::sync::Arc;

use egui::{CornerRadius, Galley, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use emath::GuiRounding as _;

use super::edges::with_alpha;
use super::{
    PaintCtx, font_for, footer_text, job_for_line, kind_strip_px, needs_faux_bold, one_line_job,
    px_to_pt, quantize_px, smaller_px, text_inset, text_px_true, text_shape, visible_chars,
};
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
    px: u16,
    lines_shown: u32,
    truncated: bool,
    text_fp: u64,
    fmt: &mut String,
    built: &mut u64,
) -> CachedGalleys {
    let size = px_to_pt(px, painter.pixels_per_point());
    let max = cfg.layout.max_line_chars;
    let title = painter.layout_job(one_line_job(
        &node.title,
        font_for(theme, FontKind::Bold, size),
        theme.title,
    ));
    let subtitle = node
        .subtitle
        .as_ref()
        .map(|s| painter.layout_job(one_line_job(s, theme.mono(size), theme.subtitle)));
    // Строк не больше, чем есть в теле: устаревший `lines_shown` (кэш
    // раскладки от другого содержимого) не порождает пустых галлей.
    let n = (lines_shown as usize).min(node.body.line_count());
    let mut lines: Vec<Arc<Galley>> = Vec::with_capacity(n);
    let mut lines_bold: Vec<Option<Arc<Galley>>> = Vec::with_capacity(n);
    for i in 0..n {
        lines.push(painter.layout_job(job_for_line(&node.body, i, theme, size, max, false)));
        let bold = node
            .body
            .line_ref(i)
            .is_some_and(|l| needs_faux_bold(theme, l.spans));
        lines_bold.push(
            bold.then(|| painter.layout_job(job_for_line(&node.body, i, theme, size, max, true))),
        );
    }
    let footer = truncated.then(|| {
        footer_text(
            node.body.line_count().saturating_sub(lines_shown as usize),
            fmt,
        );
        painter.layout_job(one_line_job(fmt, theme.mono(size), theme.subtitle))
    });
    *built += lines.len() as u64 + 1;
    let max_w = std::iter::once(title.rect.width())
        .chain(lines.iter().map(|g| g.rect.width()))
        .chain(footer.iter().map(|g| g.rect.width()))
        .fold(0.0f32, f32::max);
    CachedGalleys {
        generation,
        hash: galley_hash(node, lines_shown, truncated, text_fp),
        title,
        subtitle,
        lines,
        lines_bold,
        footer,
        max_w,
        last_used: 0,
    }
}

/// Допуск замены размера во время анимации: чужая галлея с отличием не
/// больше 4 % растягивается трансформацией вместо пересборки.
const ANIM_REUSE_TOLERANCE: f32 = 0.04;

/// Выбранные галлеи узла: размер в кэше и масштаб рисования.
struct Pick {
    px: u16,
    scale: f32,
}

/// Подобрать галлеи узла.
///
/// Обычно это точный квантованный размер (собирается при отсутствии) без
/// трансформации; если самая широкая строка не влезает в узел (`avail` —
/// точки экрана от начала текста до правого края) — следующий меньший
/// размер. Крупнее `max_text_px` — галлея лимитного размера с масштабом,
/// ужатым так, чтобы строка не вылезла из узла. Во время анимации камеры:
/// вместо сборки берётся соседний размер в пределах допуска (растяжение,
/// только если влезает), а сборка идёт под бюджетом кадра; не доставшиеся
/// узлы рисуются из ближайшего имеющегося размера (или полосками), а при
/// пустом кэше — хотя бы заголовком (он вне бюджета). После анимации
/// точный размер собирается без бюджета — «щелчка» нет.
// `body`: нужны ли галлеи тела (LOD 1 — только заголовок).
fn pick_galleys<N>(
    painter: &Painter,
    state: &mut GraphState,
    node: &Node<N>,
    id: NodeId,
    ctx: &PaintCtx<'_>,
    body: bool,
    avail: f32,
) -> Option<Pick> {
    let (cfg, theme) = (ctx.cfg, ctx.theme);
    let slot = id.slot();
    let generation = id.generation();
    let lines_shown = if body {
        state
            .layout
            .lines_shown
            .get(slot as usize)
            .copied()
            .unwrap_or(0)
    } else {
        0
    };
    let truncated = body
        && state
            .layout
            .truncated
            .get(slot as usize)
            .copied()
            .unwrap_or(false);
    let hash = galley_hash(node, lines_shown, truncated, ctx.text_fp);
    let true_px = text_px_true(cfg.font_size, ctx.zoom, ctx.ppp);
    let want = quantize_px(true_px, cfg.lod.max_text_px);
    // Не меньше лимита растеризации — галлея лимитного размера с масштабом.
    let clamped = true_px >= cfg.lod.max_text_px.floor();
    let dx = if theme.font_bold.is_none() {
        1.0 / ctx.ppp
    } else {
        0.0
    };
    let budget = cfg.lod.text_build_budget;
    let cost = (lines_shown as usize).min(node.body.line_count()) + 1;
    // Фиксирует, что реально рисуется (его читает hit-test).
    let finish = |state: &mut GraphState, px: u16, scale: f32| {
        state.galleys.painted.insert(slot, (px, scale));
        Some(Pick { px, scale })
    };
    // Влезает ли запись `px` в узел при масштабе `scale`.
    let fits = |state: &GraphState, px: u16, scale: f32| {
        state
            .galleys
            .map
            .get(&(slot, px))
            .is_some_and(|c| c.max_w * scale + dx <= avail)
    };

    let mut px = want;
    // Последняя валидная запись родного размера (откат, если на следующий
    // меньший размер не хватило бюджета).
    let mut native: Option<u16> = None;
    for attempt in 0..4 {
        if !state.galleys.touch_valid(slot, px, generation, hash) {
            if attempt == 0
                && ctx.camera_animating
                && let Some(q) = state.galleys.nearest_valid(
                    slot,
                    true_px,
                    generation,
                    hash,
                    Some(ANIM_REUSE_TOLERANCE),
                )
                && fits(state, q, true_px / f32::from(q))
            {
                state.galleys.touch_valid(slot, q, generation, hash);
                return finish(state, q, true_px / f32::from(q));
            }
            let allowed = !ctx.camera_animating
                || budget == 0
                || state.galleys.frame_built == 0
                || state.galleys.frame_built + cost <= budget;
            if !allowed {
                if let Some(q) = native {
                    return finish(state, q, 1.0);
                }
                if let Some(q) = state
                    .galleys
                    .nearest_valid(slot, true_px, generation, hash, None)
                {
                    state.galleys.touch_valid(slot, q, generation, hash);
                    return finish(state, q, true_px / f32::from(q));
                }
                // Кэша нет: заголовок вне бюджета (дёшево), тело — полоски.
                let mut fmt = std::mem::take(&mut state.scratch.fmt);
                let mut g = build_galleys(
                    painter,
                    node,
                    generation,
                    cfg,
                    theme,
                    px,
                    0,
                    false,
                    ctx.text_fp,
                    &mut fmt,
                    &mut state.stats.galleys_built,
                );
                state.scratch.fmt = fmt;
                g.last_used = state.galleys.frame;
                state.galleys.insert(slot, px, g);
                return finish(state, px, 1.0);
            }
            let mut fmt = std::mem::take(&mut state.scratch.fmt);
            let mut g = build_galleys(
                painter,
                node,
                generation,
                cfg,
                theme,
                px,
                lines_shown,
                truncated,
                ctx.text_fp,
                &mut fmt,
                &mut state.stats.galleys_built,
            );
            state.scratch.fmt = fmt;
            g.last_used = state.galleys.frame;
            state.galleys.frame_built += cost;
            state.galleys.insert(slot, px, g);
        }
        native = Some(px);
        if clamped {
            // Растянутая галлея: масштаб ужимается, если строка не влезает.
            let mut scale = true_px / f32::from(px);
            if let Some(c) = state.galleys.map.get(&(slot, px))
                && c.max_w > 0.0
            {
                scale = scale.min(((avail - dx) / c.max_w).max(1e-3));
            }
            return finish(state, px, scale);
        }
        if fits(state, px, 1.0) || px == 1 {
            return finish(state, px, 1.0);
        }
        px = smaller_px(px);
    }
    native.and_then(|q| finish(state, q, 1.0))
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

    // LOD по размеру шрифта в физических пикселях (не по zoom: читаемость
    // зависит от пикселей, а не от масштаба камеры и DPI).
    let ppp = ctx.ppp;
    let true_px = text_px_true(cfg.font_size, zoom, ppp);
    // LOD 0: только заливка.
    if true_px < cfg.lod.header_min_px {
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
    let strip_w = kind_strip_px(zoom);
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

    // `get`: кэш раскладки обязан покрывать все слоты графа, но устаревший
    // кэш не должен ронять кадр.
    let lines_shown = state
        .layout
        .lines_shown
        .get(slot as usize)
        .copied()
        .unwrap_or(0) as usize;
    let truncated = state
        .layout
        .truncated
        .get(slot as usize)
        .copied()
        .unwrap_or(false);
    let pad = cfg.node_padding * zoom;
    let line_h = cfg.line_height() * zoom;
    let body_top = rect.min.y + header_h + pad.y;
    // Строки текста — с постоянным целым шагом в физических пикселях (дробный
    // шаг при округлении каждой строки давал бы дрожь ±1 px). Шаг округляется,
    // только если накопленный дрейф по телу укладывается в нижний отступ;
    // иначе остаётся дробный.
    let line_px = line_h * ppp;
    let pitch_px = line_px.round().max(1.0);
    let rows = lines_shown + usize::from(truncated);
    let snap_rows = rows as f32 * (pitch_px - line_px).abs() <= (pad.y * ppp).min(0.2 * line_px);
    let (row_top, row_h) = if snap_rows {
        (body_top.round_to_pixels(ppp), pitch_px / ppp)
    } else {
        (body_top, line_h)
    };
    // Отступ текста — та же формула, что в раскладке и hit-test; начало
    // текста привязано к физическим пикселям.
    let text_x = (rect.min.x + text_inset(cfg) * zoom).round_to_pixels(ppp);
    let body_text = true_px >= cfg.lod.text_min_px;
    // Сколько влезает от начала текста до правого края узла: зазор — четверть
    // правого отступа, но не меньше 2 px (текст не упирается в рамку).
    let gap = (cfg.node_padding.x * zoom * 0.25).max(2.0);
    let avail = rect.max.x - gap - text_x;

    // Галлеи нужны и для заголовка (LOD 1), и для тела (LOD 2). Не собраны
    // (бюджет анимации, пустой кэш) — для тела вместо текста полоски.
    let pick = pick_galleys(&clip, state, node, id, ctx, body_text, avail);
    let mut body_drawn = false;
    if let Some(Pick { px, scale }) = pick {
        let hovered_line = state.hovered_line.filter(|(h, _)| *h == id).map(|(_, l)| l);
        let active_key = state.active_key;
        let g = &state.galleys.map[&(slot, px)];
        // Заголовок (faux-bold при отсутствии жирного шрифта).
        let th = g.title.rect.height() * scale;
        let ty = header.center().y - th * 0.5;
        clip.add(text_shape(
            Pos2::new(text_x, ty),
            &g.title,
            scale,
            theme.title,
            ppp,
            &mut state.scratch.scaled,
        ));
        // Faux-bold: копия ровно на один физический пиксель правее.
        let bold_dx = 1.0 / ppp;
        if theme.font_bold.is_none() {
            clip.add(text_shape(
                Pos2::new(text_x + bold_dx, ty),
                &g.title,
                scale,
                theme.title,
                ppp,
                &mut state.scratch.scaled,
            ));
        }
        if let Some(sub) = &g.subtitle {
            let sw = sub.rect.width() * scale;
            let sx = rect.max.x - pad.x - sw;
            if sx > text_x + g.title.rect.width() * scale + 8.0 * zoom {
                let sy = header.center().y - sub.rect.height() * scale * 0.5;
                clip.add(text_shape(
                    Pos2::new(sx, sy),
                    sub,
                    scale,
                    theme.subtitle,
                    ppp,
                    &mut state.scratch.scaled,
                ));
            }
        }
        // Строки — только при достаточном размере шрифта.
        body_drawn = body_text && (lines_shown == 0 || !g.lines.is_empty());
        for (i, galley) in g
            .lines
            .iter()
            .enumerate()
            .take(if body_text { lines_shown } else { 0 })
        {
            let y0 = row_top + i as f32 * row_h;
            if y0 > ctx.canvas.max.y || y0 + row_h < ctx.canvas.min.y {
                continue;
            }
            let line_rect = Rect::from_min_max(
                Pos2::new(rect.min.x + strip_w, y0),
                Pos2::new(rect.max.x, y0 + row_h),
            );
            if hovered_line == Some(i) {
                clip.rect_filled(line_rect, CornerRadius::ZERO, theme.line_hover);
            }
            // Галлеи построены по тому же телу (хэш тела в ключе кэша), но
            // строки может не оказаться при устаревшем кэше раскладки.
            let Some(l) = node.body.line_ref(i) else {
                continue;
            };
            let meta = l.meta;
            // Подсветка ключей (в пределах видимой части обрезанной строки).
            if active_key != 0 {
                let keep = visible_chars(meta.chars, cfg.layout.max_line_chars);
                for s in l.spans {
                    if s.key == active_key {
                        let (c0, c1) = match keep {
                            Some(k) if s.chars.0 >= k => continue,
                            Some(k) => (s.chars.0, s.chars.1.min(k)),
                            None => s.chars,
                        };
                        let x0 = galley
                            .pos_from_cursor(egui::text::CCursor::new(c0 as usize))
                            .min
                            .x
                            * scale;
                        let x1 = galley
                            .pos_from_cursor(egui::text::CCursor::new(c1 as usize))
                            .min
                            .x
                            * scale;
                        let hr = Rect::from_min_max(
                            Pos2::new(text_x + x0 - 1.0, y0 + 1.0),
                            Pos2::new(text_x + x1 + 1.0, y0 + row_h - 1.0),
                        );
                        clip.rect_filled(hr, CornerRadius::same(2), theme.highlight);
                    }
                }
            }
            let gh = galley.rect.height() * scale;
            let ty = y0 + (row_h - gh) * 0.5;
            let opacity = if meta.dim { 0.55 } else { 1.0 };
            let mut shape = text_shape(
                Pos2::new(text_x, ty),
                galley,
                scale,
                theme.text,
                ppp,
                &mut state.scratch.scaled,
            );
            shape.opacity_factor = opacity;
            clip.add(shape);
            // Faux-bold жирных спанов: вторая галлея (прочие спаны прозрачны)
            // со сдвигом, как у заголовка.
            if let Some(Some(bold)) = g.lines_bold.get(i) {
                let mut shape = text_shape(
                    Pos2::new(text_x + bold_dx, ty),
                    bold,
                    scale,
                    theme.text,
                    ppp,
                    &mut state.scratch.scaled,
                );
                shape.opacity_factor = opacity;
                clip.add(shape);
            }
        }
        if body_text
            && truncated
            && let Some(f) = &g.footer
        {
            let y0 = row_top + lines_shown as f32 * row_h;
            let gh = f.rect.height() * scale;
            clip.add(text_shape(
                Pos2::new(text_x, y0 + (row_h - gh) * 0.5),
                f,
                scale,
                theme.subtitle,
                ppp,
                &mut state.scratch.scaled,
            ));
        }
    }
    if !body_drawn {
        // LOD 1 (или текст ещё не собран): полоски вместо текста.
        let widths = state.layout.line_widths(slot);
        let bar_h = (row_h * 0.5).round_to_pixels(ppp).max(1.0 / ppp);
        let color = with_alpha(theme.text_dim, 60);
        for (i, w) in widths.iter().enumerate().take(lines_shown) {
            let y0 = (row_top + i as f32 * row_h + (row_h - bar_h) * 0.5).round_to_pixels(ppp);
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
