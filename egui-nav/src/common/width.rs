//! Ширина вида для `NavOutput::width`, общая для `Sidebar` и `Rail`:
//! анимация смены режима, кадр режима `Hidden` (зона `auto_hide`) и правило
//! «одна перерисовка при смене сообщённой ширины».
//!
//! Виды различаются только целью ширины (`Sidebar` — ширина панели или
//! рейки, `Rail` — рейка плюс панель): её считает вид и передаёт в
//! [`animated`] параметром `target`.

use egui::{Context, Id, Rect, Ui};
use egui_mods_core::sanitize::finite_or;

use crate::state::{NavMode, NavState};
use crate::style::NavStyle;

use super::resize;

/// Память ширины вида между кадрами (часть временной памяти вида).
#[derive(Clone, Debug, Default)]
pub(crate) struct WidthMem {
    /// Последний видимый режим: в него возвращает зона `auto_hide`.
    pub last_visible: Option<NavMode>,
    /// Режим и целевая ширина прошлого кадра: анимируется только смена
    /// режима.
    pub anim: Option<(NavMode, f32)>,
    /// `NavOutput::width` прошлого кадра: при смене — один кадр, чтобы
    /// приложение успело применить новую ширину к своей `Panel`.
    pub last_width: Option<f32>,
}

impl WidthMem {
    /// Запомнить ширину для `NavOutput::width`; если она сменилась с
    /// прошлого кадра — попросить один кадр (приложение применит её к
    /// `Panel` только в следующем). Во время анимации кадры и так идут;
    /// устоявшаяся ширина кадров не просит. Первый кадр тоже просит
    /// следующий: приложению нужен кадр, чтобы применить ширину впервые.
    pub(crate) fn report(&mut self, ctx: &Context, width: f32) {
        if self.last_width != Some(width) {
            ctx.request_repaint();
            self.last_width = Some(width);
        }
    }
}

/// Итог кадра `Hidden`.
pub(crate) struct HiddenFrame {
    /// Занятый прямоугольник (пустой или зона `auto_hide`).
    pub rect: Rect,
    /// По зоне навели: режим вида уже возвращён в последний видимый
    /// (`NavOutput::mode_changed`).
    pub revealed: bool,
    /// Желаемая ширина для `NavOutput::width`: `REVEAL_W` с `auto_hide`,
    /// иначе 0 — не нарисованная (зона, зажатая узким `Ui`, иначе сообщила
    /// бы 0, `Panel` ушла бы в 0 — и зоны не стало бы). Уже сообщена
    /// через [`WidthMem::report`].
    pub wanted: f32,
}

/// Кадр режима `Hidden` вида `key`: ширина анимации `anim_id` сбрасывается
/// в 0 (возврат растит вид от края), рисуется зона `auto_hide` (или ничего);
/// наведение на зону возвращает `mem.last_visible` (по умолчанию
/// `Expanded`) в `state` и просит кадр.
pub(crate) fn hidden_frame(
    ui: &mut Ui,
    style: &NavStyle,
    auto_hide: bool,
    anim_id: Id,
    mem: &mut WidthMem,
    state: &mut NavState,
    key: &str,
) -> HiddenFrame {
    let ctx = ui.ctx().clone();
    ctx.animate_value_with_time(anim_id, 0.0, 0.0);
    mem.anim = Some((NavMode::Hidden, 0.0));
    let (rect, revealed) = resize::hidden(ui, style, auto_hide);
    if revealed {
        state.set_mode(key, mem.last_visible.unwrap_or_default());
        ctx.request_repaint();
    }
    let wanted = if auto_hide { resize::REVEAL_W } else { 0.0 };
    mem.report(&ctx, wanted);
    HiddenFrame {
        rect,
        revealed,
        wanted,
    }
}

/// Анимированная желаемая ширина видимого режима `mode` с целью `target`
/// (её считает вид). Запоминает `mode` как последний видимый. Переход
/// между режимами анимируется за `anim_secs`; смена цели в том же режиме
/// (кромка, приложение) — сразу. Результат конечный и неотрицательный.
pub(crate) fn animated(
    ctx: &Context,
    anim_id: Id,
    mem: &mut WidthMem,
    mode: NavMode,
    target: f32,
    anim_secs: f32,
) -> f32 {
    mem.last_visible = Some(mode);
    let secs = match mem.anim {
        Some((m, t)) if m == mode && t != target => 0.0,
        _ => anim_secs,
    };
    mem.anim = Some((mode, target));
    finite_or(ctx.animate_value_with_time(anim_id, target, secs), target).max(0.0)
}
