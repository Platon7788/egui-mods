//! Подсказка с названием у строки рейки (`Sidebar` в `Mini`, разделы и
//! кнопки `Rail`).
//!
//! Своя фигура на слое `Order::Tooltip`, а не штатный `Tooltip`: тот, пока
//! показан, просит перерисовку каждый кадр (проверено на egui 0.37), а
//! простой панели должен стоить 0 кадров. Ожидание задержки — один
//! отложенный кадр (`request_repaint_after_secs`).

use egui::{CornerRadius, LayerId, Order, Rect, Response, Stroke, StrokeKind, pos2, vec2};
use egui_mods_core::sanitize::non_negative_or;

use crate::model::NavId;
use crate::style::Side;

use super::row::Look;

/// Внутренний отступ подсказки.
const TIP_PAD: egui::Vec2 = vec2(8.0, 4.0);
/// Зазор между строкой и подсказкой.
const TIP_GAP: f32 = 6.0;

/// Подсказка `label` у строки `row` (отклик `resp`) со стороны контента
/// после `interaction.tooltip_delay` неподвижного наведения. `since` —
/// память вида: строка под курсором и время начала наведения. Пока кнопка
/// мыши зажата, подсказки нет и кадров не просится; отпускание начинает
/// отсчёт заново.
///
/// Возвращает `true`, если курсор над строкой (отсчёт идёт или подсказка
/// показана): вид, у которого за кадр ни одна строка не вернула `true`,
/// сбрасывает `since`.
pub(crate) fn show(
    resp: &Response,
    row: &NavId,
    label: &str,
    look: &Look<'_>,
    since: &mut Option<(NavId, f64)>,
) -> bool {
    if !resp.hovered() || label.is_empty() {
        return false;
    }
    let ctx = &resp.ctx;
    let (now, down, released) =
        ctx.input(|i| (i.time, i.pointer.any_down(), i.pointer.any_released()));
    // Зажатая кнопка: подсказки нет и отсчёт не идёт — без отложенного
    // кадра, иначе неподвижная зажатая кнопка будила бы приложение каждые
    // `tooltip_delay`. Отсчёт начнёт кадр отпускания.
    if down {
        *since = None;
        return true;
    }
    let start = match since {
        Some((r, t)) if r == row && !released => *t,
        _ => {
            *since = Some((row.clone(), now));
            now
        }
    };
    let delay = f64::from(non_negative_or(
        ctx.global_style().interaction.tooltip_delay,
        0.5,
    ));
    let wait = start + delay - now;
    if wait > 0.0 {
        ctx.request_repaint_after_secs(wait as f32);
        return true;
    }
    let st = look.style;
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, resp.id.with("tip")));
    let galley = painter.layout_no_wrap(label.to_owned(), look.font.clone(), st.fg_hover);
    let size = galley.size() + 2.0 * TIP_PAD;
    let x = match look.side {
        Side::Left => resp.rect.right() + TIP_GAP,
        Side::Right => resp.rect.left() - TIP_GAP - size.x,
    };
    let rect = Rect::from_min_size(pos2(x, resp.rect.center().y - size.y / 2.0), size);
    painter.rect(
        rect,
        CornerRadius::same(st.corner_radius),
        st.bg,
        Stroke::new(1.0, st.line),
        StrokeKind::Inside,
    );
    painter.galley(rect.min + TIP_PAD, galley, st.fg_hover);
    true
}
