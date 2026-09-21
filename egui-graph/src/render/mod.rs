//! Кадр: измерение узлов, пересборка раскладки по версии, culling,
//! контекст отрисовки.

pub(crate) mod edges;
pub(crate) mod grid;
pub(crate) mod minimap;
pub(crate) mod nodes;
pub(crate) mod overlay;
pub(crate) mod pulse;

use std::hash::{BuildHasher, Hash, Hasher};

use egui::{Painter, Pos2, Rect, Vec2};

use crate::body::FontKind;
use crate::config::{Direction, GraphConfig, LayoutKind};
use crate::events::GraphEvents;
use crate::graph::Graph;
use crate::layout::{Csr, LayoutEdge, LayoutInput, layout};
use crate::state::{GraphState, LayoutAnim, LayoutCache};
use crate::theme::GraphTheme;
use crate::view::GraphView;

/// Контекст отрисовки кадра.
pub(crate) struct PaintCtx<'a> {
    pub painter: &'a Painter,
    pub canvas: Rect,
    pub zoom: f32,
    pub offset: Vec2,
    pub cfg: &'a GraphConfig,
    pub theme: &'a GraphTheme,
    /// Alpha рёбер во время анимации перестроения (0..1).
    pub edge_alpha: f32,
    /// Есть активный набор (hover/выбор) — остальное приглушается.
    pub any_active: bool,
    /// Камера анимируется — текст из ближайшего bucket.
    pub camera_animating: bool,
    /// Отпечаток шрифтов/цветов, вшитых в галлеи (`text_fingerprint`).
    pub text_fp: u64,
}

impl PaintCtx<'_> {
    #[inline]
    pub(crate) fn to_screen(&self, p: Pos2) -> Pos2 {
        self.canvas.min + self.offset + p.to_vec2() * self.zoom
    }

    #[inline]
    pub(crate) fn rect_to_screen(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.to_screen(r.min), self.to_screen(r.max))
    }
}

/// Ступень zoom для кэша галлей.
pub(crate) fn bucket_for(zoom: f32, buckets: u16) -> u16 {
    (zoom * f32::from(buckets)).round().max(1.0) as u16
}

/// Zoom, соответствующий bucket.
pub(crate) fn bucket_zoom(bucket: u16, buckets: u16) -> f32 {
    f32::from(bucket) / f32::from(buckets.max(1))
}

/// Ключ конфигурации, влияющей на размеры/раскладку.
fn layout_key(cfg: &GraphConfig, theme: &GraphTheme, expanded_gen: u64) -> u64 {
    let mut h = foldhash::fast::FixedState::with_seed(0x6C61).build_hasher();
    cfg.font_size.to_bits().hash(&mut h);
    cfg.line_height().to_bits().hash(&mut h);
    cfg.node_padding.x.to_bits().hash(&mut h);
    cfg.node_padding.y.to_bits().hash(&mut h);
    let l = &cfg.layout;
    (l.kind as u8).hash(&mut h);
    (l.direction as u8).hash(&mut h);
    l.node_gap.to_bits().hash(&mut h);
    l.layer_gap.to_bits().hash(&mut h);
    l.track_gap.to_bits().hash(&mut h);
    l.channel_gap.to_bits().hash(&mut h);
    (l.edge_style as u8).hash(&mut h);
    l.edge_radius.to_bits().hash(&mut h);
    l.port_spacing.to_bits().hash(&mut h);
    l.crossing_sweeps.hash(&mut h);
    l.component_gap.to_bits().hash(&mut h);
    l.max_body_lines.hash(&mut h);
    l.min_node_width.to_bits().hash(&mut h);
    theme.font_mono.hash(&mut h);
    theme.font_ui.hash(&mut h);
    theme.font_bold.hash(&mut h);
    expanded_gen.hash(&mut h);
    h.finish()
}

/// Отпечаток параметров, вшитых в галлеи (размер шрифта, семейства, цвета
/// заголовков): при смене — старые галлеи невалидны.
pub(crate) fn text_fingerprint(cfg: &GraphConfig, theme: &GraphTheme) -> u64 {
    let mut h = foldhash::fast::FixedState::with_seed(0x7478).build_hasher();
    cfg.font_size.to_bits().hash(&mut h);
    cfg.lod.zoom_buckets.hash(&mut h);
    theme.font_mono.hash(&mut h);
    theme.font_ui.hash(&mut h);
    theme.font_bold.hash(&mut h);
    theme.title.to_array().hash(&mut h);
    theme.subtitle.to_array().hash(&mut h);
    h.finish()
}

/// Размер полосы индекса рёбер по главной оси (графовые единицы).
const EDGE_BAND: f32 = 512.0;

/// Текст футера «… +N строк».
pub(crate) fn footer_text(hidden: usize, out: &mut String) {
    use std::fmt::Write;
    out.clear();
    let _ = write!(out, "… +{hidden}");
}

/// Пересобрать раскладку, если версия графа/конфигурация изменились.
pub(crate) fn ensure_layout<N>(
    painter: &Painter,
    graph: &Graph<N>,
    view: &dyn GraphView<N>,
    cfg: &GraphConfig,
    theme: &GraphTheme,
    state: &mut GraphState,
    events: &mut GraphEvents,
) {
    let key = layout_key(cfg, theme, state.expanded_gen);
    if !state.invalidated
        && state.layout.version == Some(graph.version())
        && state.layout.instance == graph.instance_id()
        && state.layout.key == key
    {
        return;
    }
    state.invalidated = false;
    let t0 = std::time::Instant::now();

    let n_slots = graph.node_slots();
    let e_slots = graph.edge_slots();
    let pad = cfg.node_padding;
    let header_h = cfg.header_height();
    let line_h = cfg.line_height();
    let mono = theme.mono(cfg.font_size);
    let ui_font = theme.ui(cfg.font_size);
    let adv = painter
        .layout_no_wrap("0".to_owned(), mono, egui::Color32::WHITE)
        .rect
        .width()
        .max(1.0);

    let mut sizes = vec![Vec2::ZERO; n_slots];
    let mut alive = vec![false; n_slots];
    let mut manual_pos = vec![None; n_slots];
    let mut line_w_start = vec![0u32; n_slots + 1];
    let mut line_w: Vec<f32> = Vec::new();
    let mut lines_shown = vec![0u32; n_slots];
    let mut truncated = vec![false; n_slots];
    let mut fmt = String::new();

    for slot in 0..n_slots as u32 {
        line_w_start[slot as usize] = line_w.len() as u32;
        let Some(node) = graph.node_by_slot(slot) else {
            continue;
        };
        let id = graph.node_id_of_slot(slot).expect("живой слот");
        alive[slot as usize] = true;
        manual_pos[slot as usize] = node.pos;
        let title_w = match &theme.font_bold {
            Some(f) => painter
                .layout_no_wrap(
                    node.title.to_string(),
                    egui::FontId::new(cfg.font_size, f.clone()),
                    egui::Color32::WHITE,
                )
                .rect
                .width(),
            None => node.title.chars().count() as f32 * adv + 0.5,
        };
        let sub_w = node
            .subtitle
            .as_ref()
            .map_or(0.0, |s| s.chars().count() as f32 * adv + 12.0);
        // 3 — полоса вида слева, текст начинается после неё.
        let hw = title_w + sub_w + 3.0;
        let total = node.body.line_count();
        let shown = match cfg.layout.max_body_lines {
            Some(max) if total > max && !state.expanded.contains(&id) => max,
            _ => total,
        };
        lines_shown[slot as usize] = shown as u32;
        truncated[slot as usize] = shown < total;
        let mut body_w = 0.0f32;
        for i in 0..total {
            let Some(l) = node.body.line_ref(i) else {
                continue;
            };
            let mut w = 0.0f32;
            for s in l.spans {
                let text = node.body.span_text(s);
                w += match s.font {
                    FontKind::Mono | FontKind::Bold => (s.chars.1 - s.chars.0) as f32 * adv,
                    FontKind::Ui => painter
                        .layout_no_wrap(text.to_owned(), ui_font.clone(), egui::Color32::WHITE)
                        .rect
                        .width(),
                };
            }
            line_w.push(w);
            if i < shown {
                body_w = body_w.max(w);
            }
        }
        if shown < total {
            footer_text(total - shown, &mut fmt);
            body_w = body_w.max(fmt.chars().count() as f32 * adv);
        }
        let mut w = (hw + pad.x * 2.0)
            .max(body_w + 3.0 + pad.x * 2.0)
            .max(cfg.layout.min_node_width);
        let mut h = header_h;
        if total > 0 {
            h += pad.y * 2.0 + shown as f32 * line_h;
            if shown < total {
                h += line_h;
            }
        }
        if let Some(hint) = view.node_size_hint(node) {
            w = w.max(hint.x);
            h = h.max(hint.y);
        }
        sizes[slot as usize] = Vec2::new(w.ceil(), h.ceil());
    }
    line_w_start[n_slots] = line_w.len() as u32;

    let mut edges: Vec<LayoutEdge> = Vec::with_capacity(graph.edge_count());
    let mut edge_ends = vec![(u32::MAX, u32::MAX); e_slots];
    for (eid, e) in graph.edges() {
        if !graph.contains(e.from) || !graph.contains(e.to) {
            continue;
        }
        edges.push(LayoutEdge {
            id: eid.slot(),
            from: e.from.slot(),
            to: e.to.slot(),
            from_port: e.from_port,
            to_port: e.to_port,
            order: e.kind.order(),
        });
        edge_ends[eid.slot() as usize] = (e.from.slot(), e.to.slot());
    }

    let result = layout(&LayoutInput {
        sizes: &sizes,
        alive: &alive,
        edges: &edges,
        entry: graph.entry().map(|e| e.slot()),
        cfg: &cfg.layout,
        manual_pos: &manual_pos,
    });

    // Анимация перестроения: откуда едут выжившие узлы.
    if cfg.animate_layout && state.had_layout && cfg.anim_duration > 0.0 {
        let mut from = vec![Rect::NOTHING; n_slots];
        for slot in 0..n_slots as u32 {
            if alive[slot as usize] {
                let old = state.drawn_rect(slot);
                if old != Rect::NOTHING && old.is_finite() {
                    from[slot as usize] = old;
                }
            }
        }
        // Есть ли реально движущиеся узлы.
        let moving = from
            .iter()
            .zip(&result.rects)
            .any(|(a, b)| *a != Rect::NOTHING && (a.min - b.min).length() > 0.5);
        state.anim = moving.then_some(LayoutAnim {
            from,
            t: 0.0,
            dur: cfg.anim_duration,
        });
    } else {
        state.anim = None;
    }

    state.rects.clone_from(&result.rects);
    state.path_overrides.clear();

    let out_edges = Csr::build(n_slots, edges.iter().map(|e| (e.from, e.id)));
    let in_edges = Csr::build(n_slots, edges.iter().map(|e| (e.to, e.id)));
    let mut path_of_edge = vec![u32::MAX; e_slots];
    for (i, p) in result.paths.iter().enumerate() {
        if let Some(slot) = path_of_edge.get_mut(p.edge as usize) {
            *slot = i as u32;
        }
    }

    let generations: Vec<u32> = (0..n_slots as u32)
        .map(|s| graph.node_id_of_slot(s).map_or(0, |id| id.generation()))
        .collect();
    // Индекс маршрутов по полосам главной оси.
    let main = |r: &Rect| -> (f32, f32) {
        match cfg.layout.direction {
            Direction::TopDown => (r.min.y, r.max.y),
            Direction::LeftRight => (r.min.x, r.max.x),
        }
    };
    let band_origin = if result.bounds == Rect::NOTHING {
        0.0
    } else {
        main(&result.bounds).0
    };
    let band_of = |v: f32| -> u32 { ((v - band_origin) / EDGE_BAND).floor().max(0.0) as u32 };
    let n_bands = if result.bounds == Rect::NOTHING {
        0
    } else {
        band_of(main(&result.bounds).1) as usize + 1
    };
    let mut band_pairs: Vec<(u32, u32)> = Vec::new();
    for (i, p) in result.paths.iter().enumerate() {
        if p.bbox == Rect::NOTHING {
            continue;
        }
        let (lo, hi) = main(&p.bbox);
        for b in band_of(lo)..=band_of(hi).min(n_bands.saturating_sub(1) as u32) {
            band_pairs.push((b, i as u32));
        }
    }
    let edge_bands = Csr::build(n_bands, band_pairs.iter().copied());
    state.nodes_moved = false;
    state.scratch.edge_stamp.clear();
    state.scratch.edge_stamp.resize(result.paths.len(), 0);
    state.scratch.label_galleys.clear();

    // Чистка состояния от мёртвых id.
    state.selection.retain(|id| graph.contains(*id));
    state.expanded.retain(|id| graph.contains(*id));
    if state.anchor.is_some_and(|a| !graph.contains(a)) {
        state.anchor = state.selection.iter().next_back().copied();
    }
    if state.hovered.is_some_and(|h| !graph.contains(h)) {
        state.hovered = None;
        state.hovered_line = None;
    }
    state.scratch.related_nodes.clear();
    state.scratch.related_nodes.resize(n_slots, false);
    state.scratch.related_edges.clear();
    state
        .scratch
        .related_edges
        .resize(result.paths.len(), false);
    state.scratch.marked_nodes.clear();
    state.scratch.marked_edges.clear();

    state.layout = LayoutCache {
        version: Some(graph.version()),
        instance: graph.instance_id(),
        generations,
        key,
        result,
        out_edges,
        in_edges,
        edge_ends,
        path_of_edge,
        line_w_start,
        line_w,
        lines_shown,
        truncated,
        minimap_dirty: true,
        edge_bands,
        band_origin,
        band_size: EDGE_BAND,
    };
    state.stats.layouts += 1;
    state.stats.last_layout_ms = t0.elapsed().as_secs_f32() * 1000.0;
    events.layout_rebuilt = true;
    if !state.had_layout || cfg.fit_on_change || !state.camera.touched {
        state.pending_fit = true;
    }
    state.had_layout = true;
}

/// Видимый набор узлов/рёбер (индексы: слоты узлов, индексы маршрутов).
pub(crate) fn collect_visible(state: &mut GraphState, cfg: &GraphConfig, canvas: Rect) {
    let vis = state.camera.visible_graph_rect(canvas);
    // Считаем «камера двигается» до деструктуризации `state` (см. `linear` ниже).
    let camera_moving = state.camera.is_animating() || state.pan_velocity != egui::Vec2::ZERO;
    let GraphState {
        layout,
        scratch,
        rects,
        anim,
        path_overrides,
        nodes_moved,
        galleys,
        ..
    } = state;
    let res = &layout.result;
    scratch.visible_nodes.clear();
    scratch.visible_edges.clear();
    // Линейный проход по всем рёбрам, если:
    // 1. идёт анимация раскладки (`anim`) или узлы двигали;
    // 2. layout не слоистый / нет слоёв (band-индекс не строится);
    // 3. камера **активно** двигается — pan-инерция после MMB-drag или
    //    ease-out после zoom-by. Band-индекс по главной оси рассчитан
    //    относительно `bounds` раскладки; во время быстрых pan/zoom
    //    рёбра, у которых `bbox` заходит за границы `bounds` (петли,
    //    внешние каналы обратных рёбер), на пограничных кадрах могли
    //    проваливаться в чужую полосу. Линейный проход в момент
    //    интеракции их удерживает — цена: O(paths) по bbox-intersect
    //    вместо O(видимых полос), заметно только на графах в десятки
    //    тысяч рёбер, а «дырок» на экране больше нет.
    let linear = anim.is_some()
        || *nodes_moved
        || !path_overrides.is_empty()
        || cfg.layout.kind != LayoutKind::Layered
        || res.layers.is_empty()
        || camera_moving;
    let anim: &Option<LayoutAnim> = anim;
    let drawn = |slot: u32| -> Rect {
        let r = rects.get(slot as usize).copied().unwrap_or(Rect::NOTHING);
        if let Some(a) = anim
            && let Some(from) = a.from.get(slot as usize)
            && *from != Rect::NOTHING
            && r != Rect::NOTHING
        {
            let e = crate::camera::ease_out_cubic(a.t);
            return Rect::from_min_size(from.min + (r.min - from.min) * e, r.size());
        }
        r
    };
    if linear {
        for &slot in &res.order {
            let r = drawn(slot);
            if r != Rect::NOTHING && r.intersects(vis) {
                scratch.visible_nodes.push(slot);
            }
        }
    } else {
        let (lo, hi) = match cfg.layout.direction {
            Direction::TopDown => (vis.min.y, vis.max.y),
            Direction::LeftRight => (vis.min.x, vis.max.x),
        };
        // Первый слой, чей hi >= lo.
        let start = res.layers.partition_point(|l| l.hi < lo);
        for layer in &res.layers[start..] {
            if layer.lo > hi {
                break;
            }
            for &slot in &res.order[layer.nodes.0 as usize..layer.nodes.1 as usize] {
                let r = rects[slot as usize];
                if r.intersects(vis) {
                    scratch.visible_nodes.push(slot);
                }
            }
        }
    }
    // Рёбра: при перетаскиваниях/анимации — линейно; иначе по полосам
    // главной оси с дедупликацией штампом кадра.
    if linear || layout.edge_bands.start.len() < 2 {
        for (i, p) in res.paths.iter().enumerate() {
            let bbox = path_overrides.get(&p.edge).map_or(p.bbox, |o| o.bbox);
            if bbox.intersects(vis) {
                scratch.visible_edges.push(i as u32);
            }
        }
    } else {
        let stamp = galleys.frame;
        let (lo, hi) = match cfg.layout.direction {
            Direction::TopDown => (vis.min.y, vis.max.y),
            Direction::LeftRight => (vis.min.x, vis.max.x),
        };
        let n_bands = layout.edge_bands.start.len() - 1;
        let band = |v: f32| -> usize {
            (((v - layout.band_origin) / layout.band_size)
                .floor()
                .max(0.0) as usize)
                .min(n_bands.saturating_sub(1))
        };
        if scratch.edge_stamp.len() != res.paths.len() {
            scratch.edge_stamp.clear();
            scratch.edge_stamp.resize(res.paths.len(), 0);
        }
        for b in band(lo)..=band(hi) {
            for &pi in layout.edge_bands.of(b as u32) {
                let st = &mut scratch.edge_stamp[pi as usize];
                if *st == stamp {
                    continue;
                }
                *st = stamp;
                if res.paths[pi as usize].bbox.intersects(vis) {
                    scratch.visible_edges.push(pi);
                }
            }
        }
    }
    state.stats.nodes_visible = state.scratch.visible_nodes.len();
    state.stats.edges_visible = state.scratch.visible_edges.len();
}
