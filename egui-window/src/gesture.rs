//! Единая primary-тяга: origin на нажатии, полный delta и финальная Event.pos.
use crate::{TITLE_H, geom, resize, snap, state::Geom};
use egui::{Context, Event, Id, LayerId, Order, PointerButton, Pos2, Rect, Vec2};

#[derive(Clone, Copy)]
enum Kind {
    Move,
    Resize(resize::Edges),
}
#[derive(Clone, Copy)]
struct Gesture {
    owner: Id,
    kind: Kind,
    start: Rect,
    press: Pos2,
    engaged: bool,
}

pub(crate) struct Params {
    pub id: Id,
    pub bounds: Rect,
    pub snap: f32,
    pub min: Vec2,
    pub max: Option<Vec2>,
    pub movable: bool,
    pub resizable: bool,
    pub fixed_x: bool,
    pub fixed_y: bool,
}
#[derive(Default)]
pub(crate) struct Outcome {
    pub moved: bool,
    pub resized: bool,
    /// Оси тянущихся краёв при [`Self::resized`].
    pub resized_axes: egui::Vec2b,
    pub dragging: bool,
    pub resizing: bool,
    pub drag_finished: bool,
    pub resize_finished: bool,
    pub drag_cancelled: bool,
    pub resize_cancelled: bool,
}
fn key(id: Id) -> Id {
    id.with("gesture")
}

pub(crate) fn cancel(ctx: &Context, id: Id) -> Outcome {
    ctx.data_mut(|d| cancel_in(d, id))
}

/// Снять transient-жест под уже взятой блокировкой данных.
pub(crate) fn cancel_in(d: &mut egui::util::IdTypeMap, id: Id) -> Outcome {
    let g = d.get_temp::<Gesture>(key(id));
    d.remove::<Gesture>(key(id));
    let mut out = Outcome::default();
    if let Some(g) = g.filter(|g| g.engaged) {
        match g.kind {
            Kind::Move => out.drag_cancelled = true,
            Kind::Resize(_) => out.resize_cancelled = true,
        }
    }
    out
}

pub(crate) fn step(ctx: &Context, p: &Params, draw: &mut Geom) -> Outcome {
    let allowed = ctx.input(|i| i.focused) && ctx.memory(|m| m.top_modal_layer()).is_none();
    let mut g = ctx.data(|d| d.get_temp::<Gesture>(key(p.id)));
    if !allowed
        || g.is_some_and(|g| match g.kind {
            Kind::Move => !p.movable,
            Kind::Resize(e) => {
                !p.resizable
                    || draw.collapsed
                    || ((e.left || e.right) && p.fixed_x)
                    || ((e.top || e.bottom) && p.fixed_y)
            }
        })
    {
        return cancel(ctx, p.id);
    }
    // Владелец определяется egui по прошлым hit rect, не ручным contains:
    // заголовок под popup/другим окном не может захватить чужое нажатие.
    let press = ctx.input(|i| {
        i.events.iter().find_map(|event| match event {
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                ..
            } if pos.x.is_finite() && pos.y.is_finite() => Some(*pos),
            _ => None,
        })
    });
    if g.is_none()
        && let Some(press) = press
    {
        let title = p.id.with("drag");
        let mut candidate = None;
        if p.resizable && !draw.collapsed {
            for (owner, edges) in resize::candidates(p.id, p.fixed_x, p.fixed_y) {
                if ctx
                    .read_response(owner)
                    .is_some_and(|r| r.is_pointer_button_down_on())
                {
                    candidate = Some((owner, Kind::Resize(edges)));
                    break;
                }
            }
        }
        if candidate.is_none()
            && p.movable
            && ctx
                .read_response(title)
                .is_some_and(|r| r.is_pointer_button_down_on())
        {
            candidate = Some((title, Kind::Move));
        }
        if let Some((owner, kind)) = candidate {
            g = Some(Gesture {
                owner,
                kind,
                start: Rect::from_min_size(draw.pos, draw.size),
                press,
                engaged: false,
            });
        }
    }
    let Some(mut g) = g else {
        return Outcome::default();
    };
    let response = ctx.read_response(g.owner);
    let active = response
        .as_ref()
        .is_some_and(|r| r.dragged_by(PointerButton::Primary));
    let release = ctx.input(|i| {
        i.events.iter().find_map(|event| match event {
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                ..
            } if pos.x.is_finite() && pos.y.is_finite() => Some(*pos),
            _ => None,
        })
    });
    // На release dragged_id уже None. Это завершение, а не потеря ownership.
    let stopped = response
        .as_ref()
        .is_some_and(|r| r.drag_stopped_by(PointerButton::Primary));
    let primary_down = ctx.input(|i| i.pointer.button_down(PointerButton::Primary));
    if response.is_none()
        || (release.is_none()
            && (!primary_down
                || (g.engaged && ctx.dragged_id() != Some(g.owner))
                || ctx.dragged_id().is_some_and(|owner| owner != g.owner)))
    {
        ctx.data_mut(|d| d.insert_temp(key(p.id), g));
        return cancel(ctx, p.id);
    }
    g.engaged |= active;
    let mut out = Outcome::default();
    if active || (g.engaged && stopped && release.is_some()) {
        let pointer = release.or_else(|| ctx.input(|i| i.pointer.latest_pos()));
        if let Some(pointer) = pointer.filter(|pos| pos.x.is_finite() && pos.y.is_finite()) {
            let delta = pointer - g.press;
            match g.kind {
                Kind::Move => {
                    let height = if draw.collapsed { TITLE_H } else { draw.size.y };
                    let mut rect =
                        Rect::from_min_size(g.start.min + delta, Vec2::new(draw.size.x, height));
                    if p.snap > 0.0 {
                        rect = snap::with_neighbours(ctx, p.id, |other| {
                            snap::snap_move(rect, p.bounds, other, p.snap)
                        });
                    }
                    draw.pos = geom::clamp_pos(rect.min, draw.size.x, p.bounds);
                    out.moved = true;
                    out.dragging = active;
                    out.drag_finished = stopped && release.is_some();
                }
                Kind::Resize(edges) => {
                    let rect = resize::resize_rect(
                        g.start,
                        edges,
                        delta,
                        p.min,
                        p.max,
                        p.bounds,
                        |rect| {
                            if p.snap > 0.0 {
                                snap::with_neighbours(ctx, p.id, |other| {
                                    snap::snap_edges(rect, edges, p.bounds, other, p.snap)
                                })
                            } else {
                                rect
                            }
                        },
                    );
                    draw.pos = geom::clamp_pos(rect.min, rect.width(), p.bounds);
                    draw.size = rect.size();
                    out.resized = true;
                    out.resized_axes =
                        egui::Vec2b::new(edges.left || edges.right, edges.top || edges.bottom);
                    out.resizing = active;
                    out.resize_finished = stopped && release.is_some();
                    ctx.move_to_top(LayerId::new(Order::Middle, p.id));
                }
            }
        }
    }
    if release.is_some() {
        ctx.data_mut(|d| d.remove::<Gesture>(key(p.id)));
        if g.engaged && !stopped {
            match g.kind {
                Kind::Move => out.drag_cancelled = true,
                Kind::Resize(_) => out.resize_cancelled = true,
            }
        }
    } else {
        ctx.data_mut(|d| d.insert_temp(key(p.id), g));
    }
    out
}
