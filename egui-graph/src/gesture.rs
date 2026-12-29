//! Owned-жест: неизменная identity, замороженные участники и точное отпускание.

use egui::{Event, Id, PointerButton, Pos2, Rect, Ui, Vec2};

use crate::config::GraphConfig;
use crate::events::GraphEvents;
use crate::graph::Graph;
use crate::ids::NodeId;
use crate::render::minimap::MinimapGeom;
use crate::state::{GraphState, PathOverride};
use crate::view::GraphView;

pub(crate) enum Drag {
    Node {
        start: Vec<(NodeId, Pos2)>,
        before: Before,
    },
    Pan,
    Minimap,
    Marquee {
        start: Pos2,
        add: bool,
    },
}

/// Маршруты до переноса: отмена возвращает их, а не строит упрощённые.
pub(crate) struct Before {
    /// Рёбра переносимых узлов и их маршрут (`None` — из раскладки).
    routes: Vec<(u32, Option<PathOverride>)>,
    nodes_moved: bool,
}

impl Drag {
    pub fn node(state: &GraphState, start: Vec<(NodeId, Pos2)>) -> Self {
        let lc = &state.layout;
        let mut edges: Vec<u32> = start
            .iter()
            .filter(|(id, _)| (id.slot() as usize) + 1 < lc.out_edges.start.len())
            .flat_map(|(id, _)| {
                lc.out_edges
                    .of(id.slot())
                    .iter()
                    .chain(lc.in_edges.of(id.slot()))
                    .copied()
            })
            .collect();
        edges.sort_unstable();
        edges.dedup();
        let before = Before {
            routes: edges
                .into_iter()
                .map(|e| (e, state.path_overrides.get(&e).cloned()))
                .collect(),
            nodes_moved: state.nodes_moved,
        };
        Self::Node { start, before }
    }
}

pub(crate) struct OwnedDrag {
    pub kind: Drag,
    button: PointerButton,
    /// Точка захвата в координатах графа: узел не отстаёт от курсора, если
    /// во время переноса прокрутить или изменить масштаб.
    press: Pos2,
    last: Pos2,
    instance: u64,
    version: u64,
    layout_key: u64,
    /// Номер раскладки: готовая фоновая сменила координаты под жестом.
    layouts: u64,
}

impl OwnedDrag {
    pub fn new<N>(
        kind: Drag,
        button: PointerButton,
        press: Pos2,
        graph: &Graph<N>,
        state: &GraphState,
    ) -> Self {
        Self {
            kind,
            button,
            press: state.camera.to_graph(state.last_canvas, press),
            last: press,
            instance: graph.instance_id(),
            version: graph.version(),
            layout_key: state.layout.key,
            layouts: state.stats.layouts,
        }
    }

    fn same_cohort<N>(&self, graph: &Graph<N>, state: &GraphState) -> bool {
        self.instance == graph.instance_id()
            && self.version == graph.version()
            && self.layout_key == state.layout.key
            && self.layouts == state.stats.layouts
            && match &self.kind {
                Drag::Node { start, .. } => start
                    .iter()
                    .all(|(id, _)| graph.contains(*id) && state.position(*id).is_some()),
                _ => true,
            }
    }
}

/// Проверка до auto-focus: внешняя передача фокуса не должна быть тут же украдена обратно.
/// Возвращает `(отменён, геометрия изменена)`.
pub(crate) fn validate<N>(
    ui: &Ui,
    id: Id,
    graph: &Graph<N>,
    view: &dyn GraphView<N>,
    cfg: &GraphConfig,
    state: &mut GraphState,
) -> (bool, bool) {
    let Some(drag) = state.drag.as_ref() else {
        return (false, false);
    };
    let permitted = match &drag.kind {
        Drag::Node { start, .. } => {
            cfg.input.node_drag
                && start
                    .iter()
                    .all(|(id, _)| graph.node(*id).is_some_and(|node| view.can_move(node)))
        }
        Drag::Minimap => cfg.minimap.show,
        _ => true,
    };
    let focus = ui.input(|input| input.focused) && ui.memory(|memory| memory.has_focus(id));
    let owner = ui.ctx().dragged_id();
    let finishing = release(ui, drag.button).is_some();
    // egui снимает drag при отпускании любой кнопки. Возвращаем
    // только нашего владельца, если его собственная кнопка ещё зажата.
    let unrelated_release = ui.input(|input| {
        input.pointer.button_down(drag.button)
            && input.events.iter().any(|event| {
                matches!(event,
                Event::PointerButton { button, pressed: false, .. } if *button != drag.button)
            })
    });
    let restore_owner = owner.is_none()
        && !finishing
        && unrelated_release
        && ui.ctx().drag_stopped_id() == Some(id);
    let owned = owner == Some(id)
        || (owner.is_none() && finishing && ui.ctx().drag_stopped_id() == Some(id))
        || restore_owner;
    if !focus || !owned || !permitted || !drag.same_cohort(graph, state) {
        stop_owner(ui, id);
        return (true, cancel(graph, state));
    }
    if restore_owner {
        ui.ctx().set_dragged_id(id);
    }
    (false, false)
}

/// Новая раскладка не сдвинула узлы: текущий жест остаётся в силе.
pub(crate) fn keep_owner(state: &mut GraphState) {
    let layouts = state.stats.layouts;
    if let Some(drag) = &mut state.drag {
        drag.layouts = layouts;
    }
}

/// Снятие нашего захвата также запрещает повторный старт до нового press.
pub(crate) fn stop_owner(ui: &Ui, id: Id) {
    if ui.ctx().dragged_id() == Some(id) {
        ui.ctx().stop_dragging();
    }
}

/// Отмена не является успешным переносом. Старые координаты не пишутся в изменённую модель.
pub(crate) fn cancel<N>(graph: &Graph<N>, state: &mut GraphState) -> bool {
    let Some(drag) = state.drag.take() else {
        return false;
    };
    let mut changed = false;
    if drag.same_cohort(graph, state)
        && let Drag::Node { start, before } = drag.kind
    {
        for (id, pos) in start {
            if let Some(rect) = state.rects.get_mut(id.slot() as usize)
                && rect.min != pos
            {
                *rect = Rect::from_min_size(pos, rect.size());
                changed = true;
            }
        }
        if changed {
            for (edge, route) in before.routes {
                match route {
                    Some(r) => state.path_overrides.insert(edge, r),
                    None => state.path_overrides.remove(&edge),
                };
            }
            state.nodes_moved = before.nodes_moved;
        }
    }
    if changed {
        state.refresh_bounds();
        state.layout.minimap_dirty = true;
    }
    state.marquee = None;
    state.pan_velocity = Vec2::ZERO;
    changed
}

/// Положение указателя (egui хранит его в координатах окна) — в координатах
/// слоя графа: внутри `egui::Scene` слой сдвинут и масштабирован.
pub(crate) fn to_layer(ui: &Ui, pos: Pos2) -> Pos2 {
    match ui.ctx().layer_transform_from_global(ui.layer_id()) {
        Some(from_global) => from_global * pos,
        None => pos,
    }
}

/// Событие владельца — единственное основание завершения. Поздний hover уже свободен.
fn release(ui: &Ui, button: PointerButton) -> Option<Pos2> {
    ui.input(|input| {
        input.events.iter().find_map(|event| match event {
            Event::PointerButton {
                pos,
                button: actual,
                pressed: false,
                ..
            } if *actual == button => Some(*pos),
            _ => None,
        })
    })
    .map(|pos| to_layer(ui, pos))
}

/// Начальная точка именно кнопки-владельца; в установившемся drag она хранится у egui.
pub(crate) fn press(ui: &Ui, button: PointerButton) -> Option<Pos2> {
    ui.input(|input| {
        input
            .events
            .iter()
            .rev()
            .find_map(|event| match event {
                Event::PointerButton {
                    pos,
                    button: actual,
                    pressed: true,
                    ..
                } if *actual == button => Some(*pos),
                _ => None,
            })
            .or_else(|| input.pointer.press_origin())
    })
    .map(|pos| to_layer(ui, pos))
}

fn snapped(pos: Pos2, step: Option<f32>) -> Pos2 {
    match step {
        Some(step) if step.is_finite() && step > 0.0 => {
            let result = Pos2::new((pos.x / step).round() * step, (pos.y / step).round() * step);
            if result.is_finite() { result } else { pos }
        }
        _ => pos,
    }
}

/// Применить движение и затем finish. Вызвавший код уже проверил cohort/permissions/focus.
pub(crate) fn step<N>(
    ui: &Ui,
    graph: &Graph<N>,
    cfg: &GraphConfig,
    state: &mut GraphState,
    events: &mut GraphEvents,
    canvas: Rect,
    dt: f32,
    minimap: Option<MinimapGeom>,
) -> bool {
    let Some(mut drag) = state.drag.take() else {
        return false;
    };
    let released = release(ui, drag.button);
    let down = ui.input(|input| input.pointer.button_down(drag.button));
    let pos = released.or_else(|| {
        let pos = ui.input(|input| input.pointer.interact_pos())?;
        Some(to_layer(ui, pos))
    });
    if released.is_none() && (!down || pos.is_none()) {
        state.drag = Some(drag);
        return cancel(graph, state);
    }
    let Some(pos) = pos.filter(|pos| pos.is_finite()) else {
        state.drag = Some(drag);
        return cancel(graph, state);
    };
    let delta = pos - drag.last;
    let mut changed = false;
    match &mut drag.kind {
        Drag::Node { start, .. } => {
            let delta = state.camera.to_graph(canvas, pos) - drag.press;
            if delta.is_finite() {
                for &(id, initial) in start.iter() {
                    let pos = snapped(initial + delta, cfg.input.snap_to_grid);
                    if !pos.is_finite() {
                        continue;
                    }
                    if let Some(rect) = state.rects.get_mut(id.slot() as usize)
                        && rect.min != pos
                    {
                        *rect = Rect::from_min_size(pos, rect.size());
                        state.reroute_incident(id.slot());
                        changed = true;
                    }
                }
                if changed {
                    state.nodes_moved = true;
                    state.layout.minimap_dirty = true;
                }
            }
        }
        Drag::Pan => {
            ui.ctx().set_cursor_icon(egui::CursorIcon::AllScroll);
            if delta != Vec2::ZERO {
                state.camera.pan(delta);
                state.camera_dirty = true;
            }
            // Вес прошлого убывает со временем, а не с числом кадров: пока
            // указатель стоит, кадров нет, и броска при отпускании не будет.
            if dt > 0.0 {
                let keep = (-dt / 0.025).exp();
                state.pan_velocity = state.pan_velocity * keep + delta / dt * (1.0 - keep);
            }
        }
        Drag::Marquee { start, .. } => state.marquee = Some(Rect::from_two_pos(*start, pos)),
        Drag::Minimap => {
            if let Some(minimap) = minimap {
                let target = minimap
                    .to_graph(pos)
                    .clamp(minimap.bounds.min, minimap.bounds.max);
                state
                    .camera
                    .center_on(target, canvas.size(), None, false, 0.0);
                state.camera.touched = true;
                state.camera_dirty = true;
            }
        }
    }
    drag.last = pos;
    if changed {
        state.refresh_bounds();
    }
    if released.is_some() {
        match drag.kind {
            Drag::Node { start, .. } => {
                for (id, initial) in start {
                    if let Some(rect) = state.position(id)
                        && rect.min != initial
                    {
                        events.node_moved.push((id, rect.min));
                    }
                }
            }
            Drag::Pan => {
                if cfg.input.pan_inertia {
                    state.camera.fling(state.pan_velocity);
                    state.camera_dirty = true;
                }
                state.pan_velocity = Vec2::ZERO;
            }
            Drag::Marquee { add, .. } => {
                if let Some(rect) = state.marquee.take() {
                    let rect = Rect::from_min_max(
                        state.camera.to_graph(canvas, rect.min),
                        state.camera.to_graph(canvas, rect.max),
                    );
                    let old = state.selection.clone();
                    if !add {
                        state.selection.clear();
                        state.anchor = None;
                    }
                    for (id, _) in graph.nodes() {
                        let drawn = state.drawn_rect(id.slot());
                        if drawn != Rect::NOTHING && drawn.intersects(rect) {
                            state.selection.insert(id);
                            state.anchor = Some(id);
                        }
                    }
                    events.selection_changed |= old != state.selection;
                }
            }
            Drag::Minimap => {}
        }
        state.marquee = None;
    } else {
        state.drag = Some(drag);
    }
    changed
}
