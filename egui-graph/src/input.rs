//! Ввод: фокус, hit-test, выделение, перетаскивание узлов, pan/zoom,
//! рамка, клавиатура, миникарта, tooltip.

use egui::{Id, Key, Modifiers, PointerButton, Pos2, Rect, Response, Ui, Vec2};

use crate::config::GraphConfig;
use crate::events::{ContextTarget, GraphEvents};
use crate::gesture::{self, Drag, OwnedDrag};
use crate::graph::Graph;
use crate::ids::NodeId;
use crate::render::minimap;
use crate::render::nodes::{BodyHit, body_hit};
use crate::state::GraphState;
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
    // Позиции символов — из галлеи, нарисованной последней (её масштаб
    // `paint_scale` запомнил рисовальщик: `1` — родной размер).
    let Some((g, paint_scale)) = state.galleys.painted_of(id.slot()) else {
        return 0;
    };
    let Some(galley) = g.lines.get(line) else {
        return 0;
    };
    // x в точках галлеи: экранный сдвиг от начала текста / масштаб; отступ
    // текста — та же формула, что в раскладке и отрисовке (`text_inset`).
    let text_x = r.min.x + crate::render::text_inset(cfg);
    let local_x = (p.x - text_x) * state.camera.zoom / paint_scale.max(1e-3);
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
) -> bool {
    let inp = &cfg.input;
    let modifiers = ui.input(|i| i.modifiers);
    let ctrl = modifiers.command;
    let shift = modifiers.shift;
    let space = ui.input(|i| i.key_down(Key::Space));
    let native_focus = ui.input(|input| input.focused);
    let (cancelled, mut geometry_changed) = gesture::validate(ui, id, graph, view, cfg, state);
    // ── Фокус. ──────────────────────────────────────────────────────────
    if native_focus
        && !cancelled
        && (resp.clicked() || resp.secondary_clicked() || resp.drag_started())
    {
        ui.memory_mut(|m| m.request_focus(id));
    }
    if native_focus && !cancelled && inp.auto_focus && resp.hovered() {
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
    let hover_pos = ui
        .input(|i| i.pointer.hover_pos())
        .map(|pos| gesture::to_layer(ui, pos));
    let over_minimap = mm.is_some_and(|g| hover_pos.is_some_and(|p| g.rect.contains(p)));
    let minimap_gesture = state
        .drag
        .as_ref()
        .is_some_and(|drag| matches!(drag.kind, Drag::Minimap));
    let minimap_start = native_focus
        && !cancelled
        && state.drag.is_none()
        && resp.drag_started_by(PointerButton::Primary)
        && gesture::press(ui, PointerButton::Primary)
            .is_some_and(|press| mm.is_some_and(|g| g.rect.contains(press)));
    if minimap_start && let Some(press) = gesture::press(ui, PointerButton::Primary) {
        state.drag = Some(OwnedDrag::new(
            Drag::Minimap,
            PointerButton::Primary,
            press,
            graph,
            state,
        ));
    }
    if minimap_gesture || minimap_start {
        geometry_changed |= gesture::step(ui, graph, cfg, state, events, canvas, dt, mm);
        state.hovered = None;
        state.hovered_line = None;
        state.active_key = 0;
        return geometry_changed;
    }
    if native_focus
        && !cancelled
        && state.drag.is_none()
        && resp.clicked_by(PointerButton::Primary)
        && let Some(g) = mm
        && let Some(pos) = resp.interact_pointer_pos()
        && g.rect.contains(pos)
    {
        state.camera.center_on(
            g.to_graph(pos).clamp(g.bounds.min, g.bounds.max),
            canvas.size(),
            None,
            false,
            0.0,
        );
        state.camera.touched = true;
        state.camera_dirty = true;
        state.hovered = None;
        state.hovered_line = None;
        state.active_key = 0;
        return geometry_changed;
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
    let body_visible = crate::render::text_px_true(
        cfg.font_size,
        state.camera.zoom,
        ui.ctx().pixels_per_point(),
    ) >= cfg.lod.text_min_px;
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
        let layer_scale = ui
            .ctx()
            .layer_transform_from_global(ui.layer_id())
            .map_or(1.0, |t| t.scaling);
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
                state.camera.pan(scroll * layer_scale);
            }
            state.camera_dirty = true;
            ui.input_mut(|i| {
                i.smooth_scroll_delta = Vec2::ZERO;
            });
        }
    }

    // ── Клики. ──────────────────────────────────────────────────────────
    if !cancelled
        && resp.clicked_by(PointerButton::Primary)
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
                    BodyHit::Footer if body_visible => {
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
    if !cancelled
        && !over_minimap
        && resp.double_clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        let gp = state.camera.to_graph(canvas, p);
        events.double_clicked = hit_node(graph, state, gp);
    }
    if !cancelled
        && inp.context_menu
        && !over_minimap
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

    // ── Перетаскивание: origin и cohort больше не зависят от hover/selection. ──
    if native_focus && !cancelled && state.drag.is_none() {
        let button = if resp.drag_started_by(PointerButton::Middle) {
            Some(PointerButton::Middle)
        } else if resp.drag_started_by(PointerButton::Primary) {
            Some(PointerButton::Primary)
        } else {
            None
        };
        if let Some(button) = button
            && let Some(press) = gesture::press(ui, button)
        {
            let kind = if button == PointerButton::Middle {
                Some(Drag::Pan)
            } else {
                let gp = state.camera.to_graph(canvas, press);
                match hit_node(graph, state, gp) {
                    Some(node)
                        if inp.node_drag
                            && !shift
                            && !space
                            && graph.node(node).is_some_and(|node| view.can_move(node)) =>
                    {
                        if !state.is_selected(node) {
                            state.select_only(node);
                            events.selection_changed = true;
                        }
                        let start = state
                            .selection
                            .iter()
                            .filter_map(|id| {
                                if !graph.node(*id).is_some_and(|node| view.can_move(node)) {
                                    return None;
                                }
                                state.position(*id).map(|rect| (*id, rect.min))
                            })
                            .collect();
                        Some(Drag::node(state, start))
                    }
                    _ if space => Some(Drag::Pan),
                    _ if shift || inp.marquee_lmb => Some(Drag::Marquee {
                        start: press,
                        add: ctrl,
                    }),
                    _ if inp.pan_lmb => Some(Drag::Pan),
                    _ => None,
                }
            };
            if let Some(kind) = kind {
                state.camera.touched = true;
                state.drag = Some(OwnedDrag::new(kind, button, press, graph, state));
            }
        }
    }
    geometry_changed |= gesture::step(ui, graph, cfg, state, events, canvas, dt, mm);
    // ── Клавиатура. ─────────────────────────────────────────────────────
    if native_focus && has_focus && inp.keyboard {
        geometry_changed |= handle_keyboard(ui, id, graph, cfg, state, events, canvas, modifiers);
    }
    geometry_changed
}

/// Tab на последнем узле и Shift+Tab на первом уводят фокус к соседнему
/// виджету: иначе с клавиатуры из графа не выйти. Вызывать до `interact` графа —
/// там egui передаёт фокус дальше.
pub(crate) fn leave_by_tab(ui: &Ui, id: Id, cfg: &GraphConfig, state: &mut GraphState) {
    if !cfg.tab_navigation || !cfg.input.keyboard || !ui.memory(|m| m.has_focus(id)) {
        return;
    }
    let Some(anchor) = state.anchor else {
        return;
    };
    let order = &state.layout.result.order;
    let pressed = |m| ui.input(|i| i.key_pressed(Key::Tab) && i.modifiers == m);
    let dir = if order.last() == Some(&anchor.slot()) && pressed(Modifiers::NONE) {
        egui::FocusDirection::Next
    } else if order.first() == Some(&anchor.slot()) && pressed(Modifiers::SHIFT) {
        egui::FocusDirection::Previous
    } else {
        return;
    };
    // Вернувшийся фокус начинает обход заново.
    state.anchor = None;
    ui.memory_mut(|m| m.move_focus(dir));
    // Клавиша потрачена: в кадре Shift+Tab граф ещё в фокусе.
    ui.input_mut(|i| {
        i.events
            .retain(|e| !matches!(e, egui::Event::Key { key: Key::Tab, .. }))
    });
}

fn consume(ui: &mut Ui, m: Modifiers, key: Key) -> bool {
    ui.input_mut(|i| i.consume_key(m, key))
}

fn handle_keyboard<N>(
    ui: &mut Ui,
    id: Id,
    graph: &Graph<N>,
    cfg: &GraphConfig,
    state: &mut GraphState,
    events: &mut GraphEvents,
    canvas: Rect,
    modifiers: Modifiers,
) -> bool {
    let mut geometry_changed = false;
    let none = Modifiers::NONE;
    let shift = Modifiers::SHIFT;
    let cmd = Modifiers::COMMAND;
    let step = if modifiers.shift { 200.0 } else { 40.0 };
    // Alt+↓/↑ — по ребру к преемнику/предшественнику. До прокрутки: `consume`
    // без модификаторов забрал бы и Alt+стрелку.
    let down = consume(ui, Modifiers::ALT, Key::ArrowDown);
    let up = consume(ui, Modifiers::ALT, Key::ArrowUp);
    if (down || up)
        && let Some(id) = state.anchor
        && state.layout.is_live(id)
    {
        let lc = &state.layout;
        let edges = if down { &lc.out_edges } else { &lc.in_edges };
        let next = edges.of(id.slot()).iter().find_map(|&e| {
            let (from, to) = *lc.edge_ends.get(e as usize)?;
            graph
                .node_id_of_slot(if down { to } else { from })
                .filter(|n| *n != id)
        });
        if next.is_some() {
            state.pending_focus = next;
        }
    }
    // Shift+F10 — контекстное меню текущего узла.
    if cfg.input.context_menu
        && consume(ui, shift, Key::F10)
        && let Some(id) = state.anchor
        && let Some(r) = state.position(id)
    {
        let at = state.camera.to_screen(canvas, r.center());
        events.context = Some((ContextTarget::Node(id), at.clamp(canvas.min, canvas.max)));
    }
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
    // Нечего отменять — клавиша остаётся окну, диалогу или меню.
    let cancellable =
        state.marquee.is_some() || state.drag.is_some() || !state.selection.is_empty();
    if cancellable && consume(ui, none, Key::Escape) {
        if state.marquee.is_some() || state.drag.is_some() {
            gesture::stop_owner(ui, id);
            geometry_changed |= gesture::cancel(graph, state);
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
        // Shift+Tab — первым: `consume` не смотрит на лишний Shift, и
        // образец без модификаторов забрал бы обе комбинации.
        let back = consume(ui, shift, Key::Tab);
        let fwd = consume(ui, none, Key::Tab);
        if fwd || back {
            let order = &state.layout.result.order;
            if !order.is_empty() {
                let cur = state
                    .anchor
                    .and_then(|a| order.iter().position(|s| *s == a.slot()));
                let next = match (cur, fwd) {
                    (Some(i), true) => (i + 1).min(order.len() - 1),
                    (Some(i), false) => i.saturating_sub(1),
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
    if cfg.input.copy_to_clipboard
        && !state.selection.is_empty()
        && egui_mods_core::input::take_copy_request(ui)
    {
        copy_to_clipboard(ui, graph, cfg, state, events);
    }
    geometry_changed
}

/// Записать выделенные узлы в буфер обмена (Ctrl+C и
/// [`GraphState::request_copy`]); отказ — `events.copy_rejected`, буфер и
/// выделение не трогаются.
pub(crate) fn copy_to_clipboard<N>(
    ui: &Ui,
    graph: &Graph<N>,
    cfg: &GraphConfig,
    state: &mut GraphState,
    events: &mut GraphEvents,
) {
    let mut out = std::mem::take(&mut state.scratch.copy);
    match build_copy_text(graph, state, cfg, &mut out) {
        // Пустую строку в буфер не пишем: она затёрла бы чужое содержимое
        // ничем (выделены только удалённые из графа узлы).
        Ok(()) if out.is_empty() => {}
        Ok(()) => ui.ctx().copy_text(out.clone()),
        Err(r) => events.copy_rejected = Some(r),
    }
    state.scratch.copy = out;
}

/// Текст выделенных узлов в порядке раскладки (заголовок, `  ; подзаголовок`,
/// строки тела) под бюджетом [`GraphConfig::copy_limits`] — тот самый путь,
/// что у Ctrl+C. Ничего не усекает: превышение бюджета — отказ без текста.
/// Пустое выделение — пустой текст.
///
/// Порядок — по раскладке последнего кадра виджета; выделенные узлы, которых в
/// ней нет (до первого кадра, добавлены после него), идут следом в порядке
/// `NodeId`. Поэтому непустое выделение живых узлов даёт непустой текст, а
/// `Ok("")` однозначно значит «копировать нечего».
pub fn copy_text<N>(
    graph: &Graph<N>,
    state: &GraphState,
    cfg: &GraphConfig,
) -> Result<String, crate::events::CopyRejection> {
    let mut out = String::new();
    build_copy_text(graph, state, cfg, &mut out)?;
    Ok(out)
}

fn build_copy_text<N>(
    graph: &Graph<N>,
    state: &GraphState,
    cfg: &GraphConfig,
    out: &mut String,
) -> Result<(), crate::events::CopyRejection> {
    use crate::events::CopyRejection;
    out.clear();
    if state.selection.is_empty() {
        return Ok(());
    }
    if state.selection.len() > cfg.copy_limits.max_nodes {
        return Err(CopyRejection::NodeLimit);
    }
    // Полный размер известен из immutable Graph; никаких промежуточных
    // String/formatter callbacks до отказа. Учитываем все разделители.
    let mut bytes = 0_usize;
    let mut count = 0_usize;
    for nid in &state.selection {
        let Some(node) = graph.node(*nid) else {
            continue;
        };
        let subtitle = node
            .subtitle
            .as_ref()
            .map_or(0, |s| s.len().saturating_add(4));
        let parts = [
            node.title.len(),
            subtitle,
            node.body.text().len(),
            node.body.line_count().saturating_sub(1),
            2,
            usize::from(count > 0),
        ];
        let size = parts
            .into_iter()
            .try_fold(bytes, |n, part| n.checked_add(part));
        let Some(size) = size.filter(|n| *n <= cfg.copy_limits.max_bytes) else {
            return Err(CopyRejection::ByteLimit);
        };
        bytes = size;
        count += 1;
    }
    out.reserve(bytes);
    // Сначала порядок раскладки, затем не вошедшие в неё (стабильно по id).
    let mut seen: Vec<crate::ids::NodeId> = Vec::new();
    let mut seq: Vec<crate::ids::NodeId> = Vec::with_capacity(state.selection.len());
    for &slot in &state.layout.result.order {
        if let Some(nid) = graph.node_id_of_slot(slot)
            && state.selection.contains(&nid)
        {
            seq.push(nid);
        }
    }
    if seq.len() < state.selection.len() {
        seen.extend_from_slice(&seq);
        seen.sort_unstable();
        seq.extend(
            state
                .selection
                .iter()
                .copied()
                .filter(|n| seen.binary_search(n).is_err()),
        );
    }
    for nid in seq {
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
    Ok(())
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
        state.hover_track.reset();
        state.hint_for = None;
        return;
    }
    let Some(node_id) = state.hovered else {
        state.hover_track.reset();
        state.hint_for = None;
        return;
    };
    let line = state.hovered_line.map(|(_, l)| l);
    // Задержка из конфига (уже зажата в `0..=60`), «grace time» egui и одна
    // отложенная перерисовка — `HoverDelay`.
    state.hover_track.set_delay(cfg.tooltip_delay);
    if !state.hover_track.update(ui.ctx(), Some((node_id, line))) {
        return;
    }
    let hint_key = (
        graph.instance_id(),
        graph.version(),
        graph.content_version(),
        node_id,
        line,
    );
    if state.hint_for != Some(hint_key) {
        state.hint_for = Some(hint_key);
        // Моноширинный только заголовок, значок предупреждения — один раз
        // при сборке (`Hint::push`), а не `format!` в каждом кадре показа.
        state
            .hint_buf
            .clear()
            .font(egui_hint::HintFont::MonoTitle)
            .warning_prefix(egui_icons::icons::ICON_WARNING.codepoint);
        if let Some(node) = graph.node(node_id) {
            view.hint(node, line, &mut state.hint_buf);
        }
    }
    if state.hint_buf.is_empty() {
        return;
    }
    // Рамка, стиль и цвета — скин `theme.overlay` (только на `Ui` подсказки).
    egui_hint::HintAt::pointer(id.with("hint"))
        .max_text_width(460.0)
        .show(ui.ctx(), ui.layer_id(), &theme.overlay, &state.hint_buf);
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
