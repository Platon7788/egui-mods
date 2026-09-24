//! Ввод: фокус, hit-test, выделение, перетаскивание узлов, pan/zoom,
//! рамка, клавиатура, миникарта, tooltip.

use egui::{Id, Key, Modifiers, PointerButton, Pos2, Rect, Response, Ui, Vec2};

use crate::config::GraphConfig;
use crate::events::{ContextTarget, GraphEvents, HintKind};
use crate::graph::Graph;
use crate::ids::NodeId;
use crate::render::minimap;
use crate::render::nodes::{BodyHit, body_hit};
use crate::state::{Drag, GraphState};
use crate::theme::GraphTheme;
use crate::view::GraphView;

/// Узел под точкой (графовые координаты): последний нарисованный — верхний.
pub(crate) fn hit_node<N>(graph: &Graph<N>, state: &GraphState, p: Pos2) -> Option<NodeId> {
    for &slot in state.scratch.visible_nodes.iter().rev() {
        let r = state.drawn_rect(slot);
        if r != Rect::NOTHING && r.contains(p) {
            return graph.node_id_of_slot(slot);
        }
    }
    None
}

/// Что под точкой внутри узла.
fn hit_body(cfg: &GraphConfig, state: &GraphState, id: NodeId, p: Pos2) -> BodyHit {
    let slot = id.slot();
    let r = state.drawn_rect(slot);
    let shown = state
        .layout
        .lines_shown
        .get(slot as usize)
        .copied()
        .unwrap_or(0);
    let trunc = state
        .layout
        .truncated
        .get(slot as usize)
        .copied()
        .unwrap_or(false);
    body_hit(cfg, r, p, shown, trunc)
}

/// Ключ спана под точкой в строке `line` узла (0 — нет).
fn span_key_at<N>(
    graph: &Graph<N>,
    state: &GraphState,
    cfg: &GraphConfig,
    id: NodeId,
    line: usize,
    p: Pos2,
) -> u32 {
    let Some(node) = graph.node(id) else {
        return 0;
    };
    let Some(l) = node.body.line_ref(line) else {
        return 0;
    };
    let r = state.drawn_rect(id.slot());
    // Нужна галлея нужного bucket для позиций символов; берём любую
    // имеющуюся (масштаб компенсируем).
    let buckets = cfg.lod.zoom_buckets;
    let want = crate::render::bucket_for(state.camera.zoom, buckets);
    let Some(b) = state.galleys.nearest_bucket(id.slot(), want) else {
        return 0;
    };
    let Some(g) = state.galleys.map.get(&(id.slot(), b)) else {
        return 0;
    };
    let Some(galley) = g.lines.get(line) else {
        return 0;
    };
    let bz = crate::render::bucket_zoom(b, buckets);
    // x в единицах галлеи: (p.x - text_x_graph) * bz; отступ текста — та
    // же формула, что в раскладке и отрисовке (`text_inset`).
    let text_x = r.min.x + crate::render::text_inset(cfg);
    let local_x = (p.x - text_x) * bz;
    if local_x < 0.0 {
        return 0;
    }
    let c = galley.cursor_from_pos(Vec2::new(local_x, 0.0)).index.0 as u32;
    // Обрезанная строка: за видимой частью — «…», не символ спана.
    if let Some(keep) = crate::render::visible_chars(l.meta.chars, cfg.layout.max_line_chars)
        && c >= keep
    {
        return 0;
    }
    l.spans
        .iter()
        .find(|s| c >= s.chars.0 && c < s.chars.1)
        .map_or(0, |s| s.key)
}

fn snap(p: Pos2, step: Option<f32>) -> Pos2 {
    match step {
        Some(s) if s > 0.0 => Pos2::new((p.x / s).round() * s, (p.y / s).round() * s),
        _ => p,
    }
}

pub(crate) fn handle_input<N>(
    ui: &mut Ui,
    id: Id,
    resp: &Response,
    graph: &Graph<N>,
    view: &dyn GraphView<N>,
    cfg: &GraphConfig,
    state: &mut GraphState,
    events: &mut GraphEvents,
    canvas: Rect,
    dt: f32,
) {
    let inp = &cfg.input;
    let modifiers = ui.input(|i| i.modifiers);
    let ctrl = modifiers.command;
    let shift = modifiers.shift;
    let space = ui.input(|i| i.key_down(Key::Space));
    // Кнопка отпущена без `drag_stopped` (клик, потеря окна) — жест закончен.
    if state.drag.is_some()
        && !resp.drag_stopped()
        && !resp.dragged()
        && !ui.input(|i| i.pointer.any_down())
    {
        state.drag = None;
        state.marquee = None;
    }

    // ── Фокус. ──────────────────────────────────────────────────────────
    if resp.clicked() || resp.secondary_clicked() || resp.drag_started() {
        ui.memory_mut(|m| m.request_focus(id));
    }
    if inp.auto_focus && resp.hovered() {
        // Никто не в фокусе — берём. «Кража» у других виджетов при
        // движении — только по явной опции (листинг/таблица рядом иначе
        // теряют клавиатуру от проезда мышью); у текстовых полей — никогда.
        let focused_none = ui.memory(|m| m.focused().is_none());
        let moving = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
        if focused_none || (inp.auto_focus_steal && moving && !ui.ctx().text_edit_focused()) {
            ui.memory_mut(|m| m.request_focus(id));
        }
    }
    let has_focus = ui.memory(|m| m.has_focus(id));
    if has_focus {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    tab: cfg.tab_navigation,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            );
        });
    }

    // ── Миникарта: перехватывает указатель над собой. ───────────────────
    let mm = minimap::geometry(cfg, state, canvas);
    let hover_pos = ui.input(|i| i.pointer.hover_pos());
    let over_minimap = mm.is_some_and(|g| hover_pos.is_some_and(|p| g.rect.contains(p)));
    let minimap_gesture = matches!(state.drag, Some(Drag::Minimap));
    if let Some(g) = mm
        && (resp.drag_started() || resp.dragged() || resp.clicked())
        && let Some(p) = resp.interact_pointer_pos()
        && (g.rect.contains(p) || minimap_gesture)
        && !matches!(
            state.drag,
            Some(Drag::Node { .. } | Drag::Marquee { .. } | Drag::Pan)
        )
    {
        // Начатый на миникарте жест продолжает центрирование и за её
        // пределами — без рывка в pan холста; цель — в границах графа.
        let target = g.to_graph(p).clamp(g.bounds.min, g.bounds.max);
        state
            .camera
            .center_on(target, canvas.size(), None, false, 0.0);
        state.camera.touched = true;
        state.camera_dirty = true;
        if resp.drag_started() || resp.dragged() {
            state.drag = Some(Drag::Minimap);
        }
        if resp.drag_stopped() {
            state.drag = None;
        }
        // Ничего больше в этом кадре.
        state.hovered = None;
        state.hovered_line = None;
        state.active_key = 0;
        return;
    }

    // ── Hover. ──────────────────────────────────────────────────────────
    let prev_hover = state.hovered;
    let hover_graph = hover_pos
        .filter(|_| resp.hovered() && !over_minimap)
        .map(|p| state.camera.to_graph(canvas, p));
    let hovered = hover_graph.and_then(|p| hit_node(graph, state, p));
    state.hovered = hovered;
    state.hovered_line = None;
    state.active_key = 0;
    // Строки тела различимы только при видимом тексте (LOD 2).
    let body_visible = state.camera.zoom >= cfg.lod.text_min_zoom;
    if let (Some(hid), Some(p)) = (hovered, hover_graph)
        && body_visible
        && let BodyHit::Line(l) = hit_body(cfg, state, hid, p)
    {
        state.hovered_line = Some((hid, l));
        state.active_key = span_key_at(graph, state, cfg, hid, l, p);
    }
    if prev_hover != hovered {
        ui.ctx().request_repaint();
    }

    // ── Колесо / пинч. ──────────────────────────────────────────────────
    if resp.hovered() && !over_minimap {
        let (zoom_delta, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta));
        let pivot = hover_pos.unwrap_or(canvas.center()) - canvas.min;
        let pivot = Pos2::ZERO + pivot;
        if (zoom_delta - 1.0).abs() > 1e-4 {
            state
                .camera
                .zoom_by(zoom_delta, pivot, cfg.zoom_min, cfg.zoom_max);
            state.camera_dirty = true;
            // Пинч = zoom: показываем курсор направления.
            set_zoom_cursor(ui, zoom_delta >= 1.0);
        }
        if scroll != Vec2::ZERO {
            // Колесо зумит, когда так сконфигурировано, или Ctrl+колесо
            // (независимо от preset'а — привычка большинства редакторов).
            let want_zoom = ctrl || inp.wheel_zooms;
            if want_zoom {
                let f = 1.0015f32.powf(scroll.y);
                state.camera.zoom_by(f, pivot, cfg.zoom_min, cfg.zoom_max);
                set_zoom_cursor(ui, scroll.y > 0.0);
            } else {
                state.camera.pan(scroll);
            }
            state.camera_dirty = true;
            ui.input_mut(|i| {
                i.smooth_scroll_delta = Vec2::ZERO;
            });
        }
    }

    // ── Клики. ──────────────────────────────────────────────────────────
    if resp.clicked_by(PointerButton::Primary)
        && let Some(p) = resp.interact_pointer_pos()
    {
        let gp = state.camera.to_graph(canvas, p);
        match hit_node(graph, state, gp) {
            Some(nid) => {
                if ctrl {
                    state.toggle(nid);
                } else if shift {
                    state.select(nid);
                } else {
                    state.select_only(nid);
                }
                events.selection_changed = true;
                events.clicked = Some(nid);
                match hit_body(cfg, state, nid, gp) {
                    BodyHit::Line(l) if body_visible => {
                        if let Some(m) = graph.node(nid).and_then(|n| n.body.lines().get(l)) {
                            events.line_clicked = Some((nid, l, m.data));
                        }
                    }
                    BodyHit::Footer => {
                        let e = !state.is_expanded(nid);
                        state.expand(nid, e);
                    }
                    _ => {}
                }
            }
            None => {
                if !ctrl && !state.selection.is_empty() {
                    state.clear_selection();
                    events.selection_changed = true;
                }
            }
        }
    }
    if resp.double_clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        let gp = state.camera.to_graph(canvas, p);
        events.double_clicked = hit_node(graph, state, gp);
    }
    if inp.context_menu
        && resp.secondary_clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        let gp = state.camera.to_graph(canvas, p);
        let target = match hit_node(graph, state, gp) {
            Some(nid) => {
                if !state.is_selected(nid) {
                    state.select_only(nid);
                    events.selection_changed = true;
                }
                ContextTarget::Node(nid)
            }
            None => ContextTarget::Canvas,
        };
        events.context = Some((target, p));
    }

    // ── Перетаскивание. ─────────────────────────────────────────────────
    if resp.drag_started_by(PointerButton::Middle) {
        state.drag = Some(Drag::Pan);
    } else if resp.drag_started_by(PointerButton::Primary)
        && let Some(p) = resp.interact_pointer_pos()
    {
        let gp = state.camera.to_graph(canvas, p);
        let hit = hit_node(graph, state, gp);
        state.drag = match hit {
            Some(nid)
                if inp.node_drag
                    && !shift
                    && !space
                    && graph.node(nid).is_some_and(|n| view.can_move(n)) =>
            {
                if !state.is_selected(nid) {
                    state.select_only(nid);
                    events.selection_changed = true;
                }
                let start: Vec<(NodeId, Pos2)> = state
                    .selection
                    .iter()
                    .filter_map(|id| state.position(*id).map(|r| (*id, r.min)))
                    .collect();
                Some(Drag::Node {
                    start,
                    moved: false,
                    accum: Vec2::ZERO,
                })
            }
            // Узел нельзя двигать (или Shift/Space) — ведём себя как на холсте.
            Some(_) | None => {
                if space {
                    Some(Drag::Pan)
                } else if shift || inp.marquee_lmb {
                    Some(Drag::Marquee {
                        start: p,
                        add: ctrl,
                    })
                } else if inp.pan_lmb {
                    Some(Drag::Pan)
                } else {
                    None
                }
            }
        };
    }
    if resp.dragged() {
        let delta = resp.drag_delta();
        let cur = resp.interact_pointer_pos();
        match &mut state.drag {
            Some(Drag::Pan) => {
                // Стрелки во все стороны — универсальный курсор навигации по
                // холсту (одинаково для MMB-pan и Space+LMB).
                ui.ctx().set_cursor_icon(egui::CursorIcon::AllScroll);
                if delta != Vec2::ZERO {
                    state.camera.pan(delta);
                    state.camera_dirty = true;
                }
                // Скорость жеста для инерции (сглаженная).
                let v = if dt > 0.0 { delta / dt } else { Vec2::ZERO };
                state.pan_velocity = state.pan_velocity * 0.5 + v * 0.5;
            }
            Some(Drag::Minimap) => {}
            Some(Drag::Marquee { start, .. }) => {
                if let Some(p) = cur {
                    state.marquee = Some(Rect::from_two_pos(*start, p));
                }
            }
            Some(Drag::Node {
                start,
                moved,
                accum,
                ..
            }) => {
                *accum += delta;
                if *accum != Vec2::ZERO {
                    *moved = true;
                    let zoom = state.camera.zoom.max(1e-3);
                    let starts: smallvec::SmallVec<[(NodeId, Pos2); 8]> =
                        start.iter().copied().collect();
                    let d = *accum / zoom;
                    for (nid, p0) in starts {
                        let np = snap(p0 + d, inp.snap_to_grid);
                        if let Some(r) = state.rects.get_mut(nid.slot() as usize)
                            && *r != Rect::NOTHING
                        {
                            *r = Rect::from_min_size(np, r.size());
                        }
                    }
                    let slots: smallvec::SmallVec<[u32; 8]> =
                        start.iter().map(|(id, _)| id.slot()).collect();
                    for s in slots {
                        state.reroute_incident(s);
                    }
                    state.nodes_moved = true;
                    state.layout.minimap_dirty = true;
                }
            }
            None => {}
        }
    }
    if resp.drag_stopped() {
        match state.drag.take() {
            Some(Drag::Pan) => {
                if inp.pan_inertia {
                    state.camera.fling(state.pan_velocity);
                    state.camera_dirty = true;
                }
                state.pan_velocity = Vec2::ZERO;
            }
            Some(Drag::Node { start, moved, .. }) => {
                if moved {
                    for (nid, _) in start {
                        if let Some(r) = state.position(nid) {
                            events.node_moved.push((nid, r.min));
                        }
                    }
                }
            }
            Some(Drag::Marquee { add, .. }) => {
                if let Some(m) = state.marquee.take() {
                    let gm = Rect::from_min_max(
                        state.camera.to_graph(canvas, m.min),
                        state.camera.to_graph(canvas, m.max),
                    );
                    if !add {
                        state.selection.clear();
                    }
                    for (nid, _) in graph.nodes() {
                        let r = state.drawn_rect(nid.slot());
                        if r != Rect::NOTHING && r.intersects(gm) {
                            state.selection.insert(nid);
                            state.anchor = Some(nid);
                        }
                    }
                    events.selection_changed = true;
                }
            }
            _ => {}
        }
        state.marquee = None;
    }

    // ── Клавиатура. ─────────────────────────────────────────────────────
    if has_focus && inp.keyboard {
        handle_keyboard(ui, graph, cfg, state, events, canvas, modifiers);
    }
}

fn consume(ui: &mut Ui, m: Modifiers, key: Key) -> bool {
    ui.input_mut(|i| i.consume_key(m, key))
}

fn handle_keyboard<N>(
    ui: &mut Ui,
    graph: &Graph<N>,
    cfg: &GraphConfig,
    state: &mut GraphState,
    events: &mut GraphEvents,
    canvas: Rect,
    modifiers: Modifiers,
) {
    let none = Modifiers::NONE;
    let shift = Modifiers::SHIFT;
    let cmd = Modifiers::COMMAND;
    let step = if modifiers.shift { 200.0 } else { 40.0 };
    let mut pan = Vec2::ZERO;
    for (k, d) in [
        (Key::ArrowLeft, Vec2::new(step, 0.0)),
        (Key::ArrowRight, Vec2::new(-step, 0.0)),
        (Key::ArrowUp, Vec2::new(0.0, step)),
        (Key::ArrowDown, Vec2::new(0.0, -step)),
    ] {
        if consume(ui, none, k) || consume(ui, shift, k) {
            pan += d;
        }
    }
    if pan != Vec2::ZERO {
        state.camera.pan(pan);
        state.camera_dirty = true;
    }
    let center = Pos2::ZERO + canvas.size() * 0.5;
    if consume(ui, none, Key::Plus)
        || consume(ui, shift, Key::Plus)
        || consume(ui, shift, Key::Equals)
        || consume(ui, none, Key::Equals)
    {
        state
            .camera
            .zoom_by(1.2, center, cfg.zoom_min, cfg.zoom_max);
        state.camera_dirty = true;
    }
    if consume(ui, none, Key::Minus) {
        state
            .camera
            .zoom_by(1.0 / 1.2, center, cfg.zoom_min, cfg.zoom_max);
        state.camera_dirty = true;
    }
    if consume(ui, none, Key::Num0) {
        state
            .camera
            .set_zoom_immediate(1.0, center, cfg.zoom_min, cfg.zoom_max);
        state.camera_dirty = true;
    }
    if consume(ui, none, Key::F) || consume(ui, none, Key::Home) {
        state.pending_fit = true;
        state.camera.touched = true;
    }
    if consume(ui, none, Key::Escape) {
        if state.marquee.is_some() || state.drag.is_some() {
            state.marquee = None;
            state.drag = None;
        } else if !state.selection.is_empty() {
            state.clear_selection();
            events.selection_changed = true;
        }
    }
    if consume(ui, cmd, Key::A) {
        for (nid, _) in graph.nodes() {
            state.selection.insert(nid);
        }
        state.anchor = state.selection.iter().next_back().copied();
        events.selection_changed = true;
    }
    if cfg.tab_navigation {
        let fwd = consume(ui, none, Key::Tab);
        let back = consume(ui, shift, Key::Tab);
        if fwd || back {
            let order = &state.layout.result.order;
            if !order.is_empty() {
                let cur = state
                    .anchor
                    .and_then(|a| order.iter().position(|s| *s == a.slot()));
                let next = match (cur, fwd) {
                    (Some(i), true) => (i + 1) % order.len(),
                    (Some(i), false) => (i + order.len() - 1) % order.len(),
                    (None, true) => 0,
                    (None, false) => order.len() - 1,
                };
                if let Some(nid) = graph.node_id_of_slot(order[next]) {
                    state.pending_focus = Some(nid);
                }
            }
        }
    }
    if consume(ui, none, Key::Enter) {
        events.activated = state.anchor;
    }
    if consume(ui, none, Key::Delete) && !state.selection.is_empty() {
        events.delete_requested = true;
    }
    if cfg.input.copy_to_clipboard && consume(ui, cmd, Key::C) && !state.selection.is_empty() {
        let out = &mut state.scratch.copy;
        out.clear();
        let order = &state.layout.result.order;
        for &slot in order {
            let Some(nid) = graph.node_id_of_slot(slot) else {
                continue;
            };
            if !state.selection.contains(&nid) {
                continue;
            }
            let Some(node) = graph.node(nid) else {
                continue;
            };
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&node.title);
            if let Some(s) = &node.subtitle {
                out.push_str("  ; ");
                out.push_str(s);
            }
            out.push('\n');
            node.body.plain_text(out);
            out.push('\n');
        }
        ui.ctx().copy_text(out.clone());
    }
}

/// Подсказка `GraphView::hint` при задержке курсора.
pub(crate) fn show_tooltip<N>(
    ui: &mut Ui,
    id: Id,
    graph: &Graph<N>,
    view: &dyn GraphView<N>,
    cfg: &GraphConfig,
    theme: &GraphTheme,
    state: &mut GraphState,
) {
    let any_input = ui.input(|i| i.pointer.any_down() || !i.keys_down.is_empty());
    if !cfg.tooltips || state.drag.is_some() || any_input {
        state.hover_track = None;
        state.hint_for = None;
        return;
    }
    let Some(node_id) = state.hovered else {
        state.hover_track = None;
        state.hint_for = None;
        return;
    };
    let line = state.hovered_line.map(|(_, l)| l);
    let now = ui.input(|i| i.time);
    let since = match state.hover_track {
        Some((n, l, s)) if n == node_id && l == line => s,
        _ => {
            state.hover_track = Some((node_id, line, now));
            now
        }
    };
    let delay = f64::from(cfg.tooltip_delay);
    let elapsed = now - since;
    if elapsed < delay {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(delay - elapsed));
        return;
    }
    if state.hint_for != Some((node_id, line)) {
        state.hint_for = Some((node_id, line));
        state.hint_buf.clear();
        if let Some(node) = graph.node(node_id) {
            view.hint(node, line, &mut state.hint_buf);
        }
    }
    if state.hint_buf.is_empty() {
        return;
    }
    let hint = &state.hint_buf;
    egui::Tooltip::always_open(
        ui.ctx().clone(),
        ui.layer_id(),
        id.with("hint"),
        egui::PopupAnchor::Pointer,
    )
    .show(|ui| {
        ui.set_max_width(460.0);
        ui.spacing_mut().item_spacing.y = 3.0;
        for l in &hint.lines {
            match l.kind {
                HintKind::Title => {
                    ui.label(
                        egui::RichText::new(&l.text)
                            .strong()
                            .monospace()
                            .color(theme.title),
                    );
                }
                HintKind::Text => {
                    ui.label(&l.text);
                }
                HintKind::Dim => {
                    ui.weak(&l.text);
                }
                HintKind::Warning => {
                    ui.colored_label(theme.tooltip_warning, format!("⚠ {}", l.text));
                }
            }
        }
    });
}

/// Курсор во время активного изменения масштаба колесом или пинчем.
///
/// `zoom_in = true` — приближаем (лупа с плюсом), иначе — с минусом. egui
/// сбрасывает курсор в конце кадра, поэтому вызывать нужно каждый кадр
/// движения; в стабильном состоянии курсор возвращается к нормальному.
fn set_zoom_cursor(ui: &mut Ui, zoom_in: bool) {
    ui.ctx().set_cursor_icon(if zoom_in {
        egui::CursorIcon::ZoomIn
    } else {
        egui::CursorIcon::ZoomOut
    });
}
