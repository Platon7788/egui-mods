//! Ширина панели: кромка перетаскивания (`resizable`) и зона возврата у
//! края в режиме `Hidden` (`auto_hide`). Общие для `Sidebar` и `Rail` (у
//! `Rail` кромка — у края панели дерева).

use egui::{CursorIcon, Id, Rect, Sense, Stroke, Ui, pos2, vec2};
use egui_mods_core::sanitize::{clamp_or, finite_or};

use crate::style::{NavStyle, Side};

/// Ширина кромки перетаскивания.
const EDGE_W: f32 = 4.0;
/// Ширина зоны возврата (`reveal_zone`).
pub(crate) const REVEAL_W: f32 = 4.0;

/// Ширина после перетаскивания: шаг `snap` (конечный и положительный,
/// иначе без привязки), затем зажим в `min..=max`. Нечисловое — `fallback`.
fn snap_width(raw: f32, min: f32, max: f32, snap: Option<f32>, fallback: f32) -> f32 {
    let raw = finite_or(raw, fallback);
    let snapped = match snap {
        Some(s) if s.is_finite() && s > 0.0 => (raw / s).round() * s,
        _ => raw,
    };
    clamp_or(snapped, min, max, fallback.clamp(min, max))
}

/// Кромка у внутреннего края `rect` (у `Side::Left` — правого). Возвращает
/// новую ширину, пока кромку тянут. `current` — ширина, от которой считается
/// перетаскивание; `drag_start` — память вида: она же в начале перетаскивания.
pub(crate) fn edge(
    ui: &Ui,
    rect: Rect,
    side: Side,
    id: Id,
    style: &NavStyle,
    snap: Option<f32>,
    current: f32,
    drag_start: &mut Option<f32>,
) -> Option<f32> {
    let w = EDGE_W.min(rect.width()).max(0.0);
    let x = match side {
        Side::Left => rect.right() - w,
        Side::Right => rect.left(),
    };
    let er = Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height()));
    // Клик тоже забирается: под кромкой строка не должна выбираться. Без
    // `FOCUSABLE` (его ставят `Sense::drag()`/`click_and_drag()`): кромка —
    // не точка остановки Tab, клавиатурного действия у неё нет.
    let resp = ui
        .interact(er, id, Sense::CLICK | Sense::DRAG)
        .on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
    if resp.hovered() || resp.dragged() {
        let lx = match side {
            Side::Left => er.right() - 0.5,
            Side::Right => er.left() + 0.5,
        };
        ui.painter()
            .vline(lx, er.y_range(), Stroke::new(1.0, style.fg_dim));
    }
    if resp.drag_started() {
        *drag_start = Some(current);
    }
    let mut out = None;
    if (resp.dragged() || resp.drag_stopped())
        && let Some(start) = *drag_start
        && let (Some(origin), Some(pos)) = ui
            .ctx()
            .input(|i| (i.pointer.press_origin(), i.pointer.interact_pos()))
    {
        let dx = pos.x - origin.x;
        let raw = match side {
            Side::Left => start + dx,
            Side::Right => start - dx,
        };
        out = Some(snap_width(
            raw,
            style.min_width,
            style.max_width,
            snap,
            start,
        ));
    }
    if resp.drag_stopped() {
        *drag_start = None;
    }
    out
}

/// Режим `Hidden`: ничего не рисуется (ширина 0) или, с `auto_hide`, узкая
/// зона у края. Возвращает занятый прямоугольник и «по зоне навели».
pub(crate) fn hidden(ui: &mut Ui, style: &NavStyle, auto_hide: bool) -> (Rect, bool) {
    let h = ui.available_height();
    let h = if h.is_finite() { h.max(0.0) } else { 0.0 };
    let w = if auto_hide {
        REVEAL_W.min(finite_or(ui.available_width(), REVEAL_W).max(0.0))
    } else {
        0.0
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    if !auto_hide {
        return (rect, false);
    }
    ui.painter()
        .with_clip_rect(rect.intersect(ui.clip_rect()))
        .rect_filled(rect, 0.0, style.line);
    (rect, resp.hovered())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_width_steps_then_clamps() {
        assert_eq!(snap_width(261.0, 160.0, 360.0, Some(10.0), 224.0), 260.0);
        assert_eq!(snap_width(266.0, 160.0, 360.0, Some(10.0), 224.0), 270.0);
        assert_eq!(snap_width(1e9, 160.0, 360.0, Some(10.0), 224.0), 360.0);
        assert_eq!(snap_width(-1e9, 160.0, 360.0, None, 224.0), 160.0);
        // Шаг сверх диапазона: зажим побеждает.
        assert_eq!(snap_width(300.0, 160.0, 360.0, Some(1000.0), 224.0), 160.0);
        for snap in [
            Some(f32::NAN),
            Some(-5.0),
            Some(0.0),
            Some(f32::INFINITY),
            Some(1e-30),
        ] {
            let w = snap_width(261.0, 160.0, 360.0, snap, 224.0);
            assert!(
                w.is_finite() && (160.0..=360.0).contains(&w),
                "{snap:?}: {w}"
            );
        }
        assert_eq!(snap_width(f32::NAN, 160.0, 360.0, None, 224.0), 224.0);
    }
}
