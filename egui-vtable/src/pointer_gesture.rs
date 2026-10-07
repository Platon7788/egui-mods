//! Накопление локального primary жеста с авторитетной release координатой.
use egui::{Event, Id, PointerButton, Pos2, Response, Ui, Vec2};
#[derive(Clone, Copy)]
struct Gesture {
    last: Pos2,
    active: bool,
}
/// Возвращает только ещё не применённую часть движения. Ни idle repaint,
/// ни повторного применения release; secondary release отменяет жест.
pub(crate) fn delta(ui: &Ui, id: Id, response: &Response) -> Vec2 {
    let key = id.with("bounded-primary-gesture");
    let (focused, down, pressed, press, hover, release, other_release) = ui.input(|i| {
        let first = i.events.iter().find_map(|e| match e {
            Event::PointerButton {
                pos,
                button,
                pressed: false,
                ..
            } => Some((*button, *pos)),
            _ => None,
        });
        let release = first
            .filter(|(button, _)| *button == PointerButton::Primary)
            .map(|(_, pos)| pos);
        let other = first.is_some_and(|(button, _)| button != PointerButton::Primary);
        (
            i.focused,
            i.pointer.primary_down(),
            i.pointer.button_pressed(PointerButton::Primary),
            i.pointer.press_origin(),
            i.pointer.interact_pos(),
            release,
            other,
        )
    });
    let mut gesture = ui.ctx().data(|d| d.get_temp::<Gesture>(key));
    if pressed {
        gesture = None;
    }
    if !focused || other_release {
        ui.ctx().data_mut(|d| d.remove::<Gesture>(key));
        return Vec2::ZERO;
    }
    if gesture.is_none() && response.is_pointer_button_down_on() && down {
        gesture = press.map(|last| Gesture {
            last,
            active: false,
        });
    }
    let Some(mut g) = gesture else {
        return Vec2::ZERO;
    };
    // Release сам по себе не превращает click ниже порога в drag.
    g.active |= response.dragged() || response.drag_started();
    let pointer = release.or(hover);
    let result = if g.active
        && (response.dragged() || release.is_some())
        && pointer.is_some_and(|p| p.x.is_finite() && p.y.is_finite())
    {
        let p = pointer.unwrap();
        let delta = p - g.last;
        g.last = p;
        delta
    } else {
        Vec2::ZERO
    };
    if release.is_some() || !down {
        ui.ctx().data_mut(|d| d.remove::<Gesture>(key));
    } else {
        ui.ctx().data_mut(|d| d.insert_temp(key, g));
    }
    result
}
pub(crate) fn cancel(ui: &Ui, id: Id) {
    ui.ctx()
        .data_mut(|d| d.remove::<Gesture>(id.with("bounded-primary-gesture")));
}
