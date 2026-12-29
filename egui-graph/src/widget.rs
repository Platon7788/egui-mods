//! Оркестрация кадра: площадь, раскладка, камера, ввод, culling,
//! отрисовка, tooltip.

use egui::{CornerRadius, Id, Sense, Ui, Vec2};

use crate::config::GraphConfig;
use crate::events::GraphEvents;
use crate::graph::Graph;
use crate::render::edges::{EdgePass, RerouteCfg};
use crate::render::nodes::NodeStyle;
use crate::render::{self, PaintCtx};
use crate::state::GraphState;
use crate::theme::GraphTheme;
use crate::view::{GraphView, NoView};

/// Виджет графа без хуков расширения.
#[must_use = "GraphEvents несёт результат кадра (выбор, клики, изменение viewport); проигнорировать его почти всегда баг"]
pub fn graph_view<N>(
    ui: &mut Ui,
    id: Id,
    graph: &Graph<N>,
    cfg: &GraphConfig,
    theme: &GraphTheme,
    state: &mut GraphState,
) -> GraphEvents {
    graph_view_with(ui, id, graph, &NoView, cfg, theme, state)
}

/// Виджет графа с хуками [`GraphView`].
#[must_use = "GraphEvents несёт результат кадра (выбор, клики, изменение viewport); проигнорировать его почти всегда баг"]
pub fn graph_view_with<N>(
    ui: &mut Ui,
    id: Id,
    graph: &Graph<N>,
    view: &dyn GraphView<N>,
    cfg: &GraphConfig,
    theme: &GraphTheme,
    state: &mut GraphState,
) -> GraphEvents {
    // Значок предупреждения в подсказке — из egui-icons.
    egui_icons::install(ui.ctx());
    let mut events = GraphEvents::default();
    let cfg = cfg.normalized();
    let cfg = &cfg;
    let mut theme = theme.clone();
    theme.node_radius = egui_mods_core::sanitize::clamp_or(theme.node_radius, 0.0, 255.0, 4.0);
    let theme = &theme;

    // ── Площадь и фокус. ────────────────────────────────────────────────
    let size = ui.available_size_before_wrap().max(Vec2::new(40.0, 40.0));
    let (_, canvas) = ui.allocate_space(size);
    if canvas.width() < 2.0 || canvas.height() < 2.0 {
        return events;
    }
    // Interact под нашим `id`: иначе egui снимает фокус («dead-man switch»).
    crate::input::leave_by_tab(ui, id, cfg, state);
    let resp = ui.interact(canvas, id, Sense::click_and_drag());
    let painter = ui.painter_at(canvas);
    painter.rect_filled(canvas, CornerRadius::ZERO, theme.bg);
    state.last_canvas = canvas;
    state.galleys.frame += 1;
    state.galleys.frame_built = 0;
    if state.scratch.scaled.len() > 8192 {
        state.scratch.scaled.clear();
    }
    state.camera_dirty = false;
    state.reroute_cfg = RerouteCfg {
        layer_gap: cfg.layout.layer_gap,
        channel_gap: cfg.layout.channel_gap,
        radius: cfg.layout.edge_radius,
        style: cfg.layout.edge_style,
        direction: cfg.layout.direction,
    };

    // Санитизация камеры: `offset`/`zoom` — публичные поля, потребитель
    // может выставить `NaN`/`inf`/`0`. Один плохой кадр — и все дальнейшие
    // `to_screen`/`to_graph` возвращают `NaN`, `Rect::intersects` паникует
    // в debug, culling глохнет.
    if !state.camera.offset.is_finite() {
        state.camera.offset = egui::Vec2::ZERO;
    }
    state.camera.normalize();
    let cam_before = (state.camera.offset, state.camera.zoom);
    // Устаревшие id в выделении (узел удалён, слот переиспользован).
    if !state.selection.is_empty() {
        state.selection.retain(|id| graph.contains(*id));
        if state.anchor.is_some_and(|a| !graph.contains(a)) {
            state.anchor = state.selection.iter().next_back().copied();
        }
    }

    // ── Время. ──────────────────────────────────────────────────────────
    let now = ui.input(|i| i.time);
    let dt = state
        .last_time
        .map_or(0.0, |t| (now - t) as f32)
        .clamp(0.0, 0.25);
    state.last_time = Some(now);

    // ── Атлас глифов. ───────────────────────────────────────────────────
    // Пересоздание атласа epaint делает UV кэшированных галлей чужими —
    // сбрасываем кэши по зонду.
    let atlas = egui_mods_core::atlas_probe(
        &painter,
        &egui::FontId::new(cfg.font_size, theme.font_mono.clone()),
    );
    if state.atlas_fp != atlas {
        state.atlas_fp = atlas;
        state.galleys.clear();
        state.scratch.label_galleys.clear();
        state.scratch.scaled.clear();
    }

    // ── Раскладка. ──────────────────────────────────────────────────────
    render::ensure_layout(&painter, graph, view, cfg, theme, state, &mut events);

    // ── Отложенные fit / focus. ─────────────────────────────────────────
    // Пока раскладка считается, просьбы ждут её: старые координаты уже неверны.
    let ready = state.job.is_none();
    if ready && state.pending_fit {
        state.pending_fit = false;
        if let Some(b) = state.layout_bounds() {
            let animate = state.camera.touched && cfg.anim_duration > 0.0;
            // Не помещается целиком — показать вход, а не середину.
            let anchor = graph
                .entry()
                .and_then(|e| state.position(e))
                .or_else(|| {
                    let first = *state.layout.result.order.first()?;
                    state.rects.get(first as usize).copied()
                })
                .filter(|r| *r != egui::Rect::NOTHING)
                .map_or(b.center(), |r| match cfg.layout.direction {
                    crate::config::Direction::TopDown => r.center_top(),
                    crate::config::Direction::LeftRight => r.left_center(),
                });
            state.camera.fit_around(
                b,
                anchor,
                canvas.size(),
                cfg.fit_padding,
                cfg.zoom_min,
                cfg.zoom_max.min(cfg.fit_max_zoom.max(cfg.zoom_min)),
                animate,
                cfg.anim_duration,
            );
            state.camera_dirty = true;
        }
    }
    if ready
        && let Some(target) = state.pending_focus.take()
        && graph.contains(target)
        && let Some(r) = state.position(target)
    {
        state.select_only(target);
        events.selection_changed = true;
        state.camera.center_on(
            r.center(),
            canvas.size(),
            None,
            cfg.anim_duration > 0.0,
            cfg.anim_duration,
        );
        state.camera.touched = true;
        state.camera_dirty = true;
    }

    // ── Анимации. ───────────────────────────────────────────────────────
    // Начатая после покоя анимация делает первый шаг со следующего кадра:
    // `dt` сейчас — время простоя, и она закончилась бы, не показавшись.
    let dt_anim = if state.was_animating { dt } else { 0.0 };
    let cam_animating = state.camera.tick(dt_anim, cfg.zoom_smoothing);
    if cam_animating {
        state.camera_dirty = true;
    }
    if let Some(a) = &mut state.anim {
        a.t += if a.dur > 0.0 { dt_anim / a.dur } else { 1.0 };
        if a.t >= 1.0 {
            state.anim = None;
            state.layout.minimap_dirty = true;
        }
    }

    // ── Culling → ввод → culling (камера могла сдвинуться). ────────────
    render::collect_visible(state, cfg, canvas);
    let geometry_changed = crate::input::handle_input(
        ui,
        id,
        &resp,
        graph,
        view,
        cfg,
        state,
        &mut events,
        canvas,
        dt,
    );
    if ready && std::mem::take(&mut state.pending_copy) && !state.selection.is_empty() {
        crate::input::copy_to_clipboard(ui, graph, cfg, state, &mut events);
    }
    if state.camera_dirty || state.anim.is_some() || geometry_changed {
        render::collect_visible(state, cfg, canvas);
    }
    compute_related(state, cfg);

    // ── Отрисовка. ──────────────────────────────────────────────────────
    let edge_alpha = match &state.anim {
        Some(a) => crate::camera::ease_out_cubic(((a.t - 0.4) / 0.6).clamp(0.0, 1.0)),
        None => 1.0,
    };
    let any_active = cfg.dim_unrelated && state.hovered.is_some();
    let ctx = PaintCtx {
        painter: &painter,
        canvas,
        zoom: state.camera.zoom,
        offset: state.camera.offset,
        cfg,
        theme,
        edge_alpha,
        any_active,
        camera_animating: cam_animating,
        text_fp: render::text_fingerprint(cfg, theme, painter.pixels_per_point()),
        ppp: painter.pixels_per_point(),
    };
    render::grid::paint_grid(&ctx, state);
    if graph.is_empty() {
        render::overlay::paint_empty(&ctx);
    } else {
        if state.job.is_some() && state.layout.version.is_none() {
            render::overlay::paint_pending(&ctx);
        }
        // Пульсация — до `Highlight` и до узлов: капли уходят под шапку
        // целевой ноды, а не выезжают на неё. Проход чистит уже мёртвые
        // помеченные слоты, чтобы пульсация не пережила удаление ребра.
        state.sweep_edge_pulses(graph);
        render::edges::paint_edges(&ctx, graph, state, EdgePass::Base);
        let pulse_wake = render::pulse::paint_pulses(&ctx, graph, state, now);
        render::edges::paint_edges(&ctx, graph, state, EdgePass::Highlight);
        // Живая пульсация — регулярный кадр вслед за движением капель.
        // 1/60 достаточно для плавности; при `min_zoom`-отсечении сюда не
        // придём (`paint_pulses` вернёт `false`).
        if pulse_wake {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        }
        let visible: smallvec::SmallVec<[u32; 64]> =
            state.scratch.visible_nodes.iter().copied().collect();
        for slot in visible {
            let Some(nid) = graph.node_id_of_slot(slot) else {
                continue;
            };
            let selected = state.selection.contains(&nid);
            let hovered = state.hovered == Some(nid);
            let related = state
                .scratch
                .related_nodes
                .get(slot as usize)
                .copied()
                .unwrap_or(false);
            let alpha = match &state.anim {
                Some(a)
                    if a.from
                        .get(slot as usize)
                        .is_some_and(|f| *f == egui::Rect::NOTHING) =>
                {
                    crate::camera::ease_out_cubic(a.t)
                }
                _ => 1.0,
            };
            render::nodes::paint_node(
                &ctx,
                graph,
                view,
                state,
                slot,
                NodeStyle {
                    selected,
                    hovered,
                    dimmed: any_active && !related && !selected && !hovered,
                    alpha,
                },
            );
        }
    }
    if let Some(m) = state.marquee {
        render::overlay::paint_marquee(&ctx, m);
    }
    if let Some(geom) = render::minimap::geometry(cfg, state, canvas) {
        render::minimap::paint_minimap(&ctx, graph, state, geom);
    }
    if cfg.stats_overlay {
        render::overlay::paint_stats(&ctx, graph, state);
    }
    if ui.memory(|m| m.has_focus(id)) {
        render::overlay::paint_focus_ring(&ctx);
    }
    publish_accessibility(ui, &resp, graph, cfg, state);
    crate::input::show_tooltip(ui, id, graph, view, cfg, theme, state);

    // ── Итог кадра. ─────────────────────────────────────────────────────
    events.shown = state.scratch.visible_nodes.len();
    events.hovered = state.hovered;
    events.hovered_line = state.hovered_line.and_then(|(id, l)| {
        graph
            .node(id)
            .and_then(|n| n.body.lines().get(l).map(|m| (id, l, m.data)))
    });
    events.viewport_changed =
        state.camera_dirty || cam_before != (state.camera.offset, state.camera.zoom);
    // Ещё кадр — пока идёт анимация. Бюджет сборки галлей действует только
    // во время анимации камеры (инерция панорамы тоже входит в
    // `is_animating`), поэтому недособранный текст дособирается в тех же
    // кадрах, а в покое перерисовок нет.
    state.was_animating = state.camera.is_animating() || state.anim.is_some();
    if state.was_animating {
        ui.ctx().request_repaint();
    }
    state.galleys.evict(8192, 180);
    let frame = state.galleys.frame;
    state
        .scratch
        .evict_labels(frame, render::edges::LABEL_CACHE_MAX, 180);
    events
}

/// Граф для экранного диктора: сколько узлов и рёбер, какой узел текущий и
/// сколько у него связей. Без AccessKit замыкание не вызывается.
fn publish_accessibility<N>(
    ui: &Ui,
    resp: &egui::Response,
    graph: &Graph<N>,
    cfg: &GraphConfig,
    state: &GraphState,
) {
    use egui_mods_core::text::fill;
    let labels = &cfg.labels;
    ui.ctx().accesskit_node_builder(resp.id, |node| {
        node.set_role(egui::accesskit::Role::GraphicsDocument);
        node.set_label(fill(
            &labels.a11y_graph,
            &[
                ("nodes", &graph.node_count().to_string()),
                ("edges", &graph.edge_count().to_string()),
            ],
        ));
        if let Some(id) = state.anchor
            && let Some(n) = graph.node(id)
        {
            let lc = &state.layout;
            let slot = id.slot();
            let degree = |csr: &crate::layout::Csr| {
                if lc.is_live(id) && (slot as usize) + 1 < csr.start.len() {
                    csr.of(slot).len()
                } else {
                    0
                }
            };
            node.set_value(fill(
                &labels.a11y_node,
                &[
                    ("title", &n.title.chars().take(256).collect::<String>()),
                    ("incoming", &degree(&lc.in_edges).to_string()),
                    ("outgoing", &degree(&lc.out_edges).to_string()),
                ],
            ));
        }
    });
}

/// Связанные с активным набором (hover ∪ выделение) узлы и рёбра.
fn compute_related(state: &mut GraphState, cfg: &GraphConfig) {
    let GraphState {
        layout,
        scratch,
        hovered,
        selection,
        ..
    } = state;
    let n = layout.result.rects.len();
    // Снимаем только прошлые пометки — без O(N+E) заливки каждый кадр.
    for s in scratch.marked_nodes.drain(..) {
        if let Some(m) = scratch.related_nodes.get_mut(s as usize) {
            *m = false;
        }
    }
    for e in scratch.marked_edges.drain(..) {
        if let Some(m) = scratch.related_edges.get_mut(e as usize) {
            *m = false;
        }
    }
    if scratch.related_nodes.len() != n || scratch.related_edges.len() != layout.result.paths.len()
    {
        scratch.related_nodes.clear();
        scratch.related_nodes.resize(n, false);
        scratch.related_edges.clear();
        scratch
            .related_edges
            .resize(layout.result.paths.len(), false);
    }
    if !cfg.dim_unrelated && selection.is_empty() && hovered.is_none() {
        return;
    }
    let mut mark = |slot: u32| {
        let s = slot as usize;
        if s >= n || s + 1 >= layout.out_edges.start.len() {
            return;
        }
        scratch.related_nodes[s] = true;
        scratch.marked_nodes.push(slot);
        for &e in layout
            .out_edges
            .of(slot)
            .iter()
            .chain(layout.in_edges.of(slot))
        {
            let (a, b) = layout.edge_ends[e as usize];
            if a == u32::MAX {
                continue;
            }
            if let Some(&pi) = layout.path_of_edge.get(e as usize)
                && pi != u32::MAX
            {
                scratch.related_edges[pi as usize] = true;
                scratch.marked_edges.push(pi);
            }
            let other = if a == slot { b } else { a };
            if (other as usize) < n {
                scratch.related_nodes[other as usize] = true;
                scratch.marked_nodes.push(other);
            }
        }
    };
    if let Some(h) = hovered {
        mark(h.slot());
    }
    for id in selection.iter() {
        mark(id.slot());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, Event, Modifiers, PointerButton, Pos2, RawInput, Rect};

    #[test]
    fn distant_manual_nodes_do_not_expand_dense_edge_band_index() {
        let rig = egui_test_rig::Rig::new([800.0, 600.0]).warmed_up();
        let mut graph = Graph::<()>::new();
        let a = graph.node_builder(()).title("near").finish();
        let b = graph.node_builder(()).title("far").finish();
        graph.node_mut(a).unwrap().pos = Some(Pos2::new(40.0, 40.0));
        graph.node_mut(b).unwrap().pos = Some(Pos2::new(40.0, 100_000_000.0));
        graph.connect(a, b, crate::graph::EdgeKind::Flow).unwrap();
        let mut cfg = GraphConfig::default();
        cfg.layout.kind = crate::config::LayoutKind::Manual;
        cfg.grid = crate::config::GridStyle::None;
        cfg.minimap.show = false;
        cfg.animate_layout = false;
        let mut state = GraphState::new();
        rig.frame(vec![], |ui| {
            let _ = graph_view(
                ui,
                Id::unique("band-budget"),
                &graph,
                &cfg,
                &GraphTheme::dark(),
                &mut state,
            );
        });
        assert_eq!(
            state.layout.result.paths.len(),
            1,
            "source edge must survive"
        );
        assert!(state.layout.edge_bands.start.len() <= 65_537);
        assert!(state.layout.edge_bands.items.len() <= 1_048_576);
        assert!(state.stats.edge_index_fallback);
        let expected: Vec<_> = state
            .layout
            .result
            .paths
            .iter()
            .enumerate()
            .filter_map(|(i, path)| {
                path.bbox
                    .intersects(state.camera.visible_graph_rect(state.canvas()))
                    .then_some(i as u32)
            })
            .collect();
        assert_eq!(
            state.scratch.visible_edges, expected,
            "linear fallback is the full bbox oracle"
        );
    }

    fn frame<N>(
        ctx: &egui::Context,
        graph: &Graph<N>,
        cfg: &GraphConfig,
        state: &mut GraphState,
        events: Vec<Event>,
    ) {
        let theme = GraphTheme::dark();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 900.0))),
            events,
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| {
            let _ = graph_view(ui, Id::unique("g"), graph, cfg, &theme, state);
        });
        out.drop_without_applying_deltas();
    }

    /// Устаревший кэш раскладки (строк в `lines_shown` больше, чем в теле,
    /// «… +N» от чужого тела) не роняет отрисовку, hover, клик по строке и
    /// футеру. Публичный путь к такому кэшу закрыт (`Graph::clone` даёт
    /// новый `instance`), но отрисовка обязана быть устойчивой сама по себе.
    #[test]
    fn paint_survives_stale_layout_cache() {
        let body = |n: u64| {
            let mut g: Graph<u64> = Graph::new();
            g.node_builder(0)
                .title("n")
                .body(|b| {
                    for i in 0..n {
                        b.line(i).mono("mov rax, rbx", Color32::WHITE).key(1);
                    }
                })
                .finish();
            g
        };
        let big = body(100);
        let small = body(3);
        let ctx = egui::Context::default();
        let mut cfg = GraphConfig::default();
        cfg.anim_duration = 0.0;
        cfg.animate_layout = false;
        let mut st = GraphState::new();
        frame(&ctx, &big, &cfg, &mut st, vec![]);
        frame(&ctx, &big, &cfg, &mut st, vec![]);
        assert_eq!(st.layout.lines_shown.first(), Some(&60));
        // Подделка: кэш «принадлежит» маленькому графу.
        st.layout.instance = small.instance_id();
        st.layout.version = Some(small.version());
        st.layout.content = small.content_version();
        let r = st.position(small.nodes().next().unwrap().0).unwrap();
        for k in [0.5f32, 2.5, 10.5, 59.5, 60.5] {
            let y = r.min.y + cfg.header_height() + cfg.node_padding.y + cfg.line_height() * k;
            let p = st.graph_to_screen(Pos2::new(r.min.x + 40.0, y));
            frame(&ctx, &small, &cfg, &mut st, vec![Event::PointerMoved(p)]);
            let click = vec![
                Event::PointerMoved(p),
                Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ];
            frame(&ctx, &small, &cfg, &mut st, click);
        }
    }
}
