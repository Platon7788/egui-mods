//! Расчёт ширин видимых колонок за кадр.
//!
//! Порядок применения политик: сначала фиксированные (`Fixed`), затем `Auto`
//! (по подписи заголовка), остаток отдаётся `Stretch` пропорционально весу.
//! Пользовательские override-ширины из `TableState::widths` перекрывают
//! всё, кроме нижней границы `col.min`.

use crate::api::{ColumnDef, Sizing, TableTheme};
use crate::state::TableState;
use egui::{FontId, Ui};

/// Горизонтальный отступ содержимого ячейки от границ колонки.
pub const CELL_PAD_X: f32 = 6.0;
/// Место под стрелку сортировки в заголовке.
pub const SORT_ARROW_W: f32 = 12.0;

/// Посчитать ширину `Auto`-колонки как ширину подписи заголовка + двойной
/// [`CELL_PAD_X`]. Не аллоцирует — использует `layout_no_wrap` из painter.
pub(crate) fn auto_width(ui: &Ui, name: &str, font: &FontId) -> f32 {
    let galley = ui.painter().layout_no_wrap(
        name.to_owned(),
        font.clone(),
        egui::Color32::WHITE, // цвет здесь не важен — измеряем только ширину
    );
    galley.rect.width() + CELL_PAD_X * 2.0 + SORT_ARROW_W
}

/// Ширина колонки под `n` символов моноширинного шрифта: измеряем `0`
/// (все цифры в mono одной ширины) + отступы + стрелка, если сортируемая.
pub(crate) fn chars_width(ui: &Ui, n: u16, font: &FontId, sortable: bool) -> f32 {
    let g = ui
        .painter()
        .layout_no_wrap("0".to_owned(), font.clone(), egui::Color32::WHITE);
    let arrow = if sortable { SORT_ARROW_W } else { 0.0 };
    g.rect.width() * f32::from(n) + CELL_PAD_X * 2.0 + arrow
}

/// Итоговая ширина визуальной колонки.
///
/// Приоритет: `state.widths[col]` > `Fixed` > `Auto` > `Stretch(weight)`.
/// Общая сумма может быть меньше `avail_w` (Stretch=0) или ровна ему
/// (Stretch>0). Больше `avail_w` не бывает.
pub(crate) fn compute_widths(
    vis_cols: &[usize],
    cols: &[ColumnDef],
    state: &TableState,
    avail_w: f32,
    theme: &TableTheme,
    ui: &Ui,
) -> Vec<f32> {
    let mut widths = vec![0.0_f32; vis_cols.len()];
    let mut fixed_sum = 0.0_f32;
    let mut stretch_total_weight = 0.0_f32;
    let mut stretch_slots: Vec<usize> = Vec::new();

    // Проход 1 — Fixed / override / Auto.
    for (slot, &c) in vis_cols.iter().enumerate() {
        let col = &cols[c];
        if let Some(w) = state.column_width_override(c) {
            widths[slot] = w.max(col.min);
            fixed_sum += widths[slot];
            continue;
        }
        match col.sizing {
            Sizing::Fixed(w) => {
                widths[slot] = w.max(col.min);
                fixed_sum += widths[slot];
            }
            Sizing::Auto => {
                let font = if col.mono {
                    &theme.font_mono
                } else {
                    &theme.font_ui
                };
                let w = auto_width(ui, &col.name, font).max(col.min);
                widths[slot] = w;
                fixed_sum += w;
            }
            Sizing::Chars(n) => {
                let w = chars_width(ui, n, &theme.font_mono, col.sortable).max(col.min);
                widths[slot] = w;
                fixed_sum += w;
            }
            Sizing::Stretch(weight) => {
                stretch_total_weight += weight.max(0.0);
                stretch_slots.push(slot);
            }
        }
    }

    // Проход 2 — Stretch делят остаток.
    let remain = (avail_w - fixed_sum).max(0.0);
    if stretch_total_weight > 0.0 {
        for &slot in &stretch_slots {
            let c = vis_cols[slot];
            let col = &cols[c];
            let Sizing::Stretch(weight) = col.sizing else {
                unreachable!("slot добавлен только для Stretch");
            };
            let share = remain * weight.max(0.0) / stretch_total_weight;
            widths[slot] = share.max(col.min);
        }
    } else if !stretch_slots.is_empty() {
        // Stretch есть, но все веса нулевые — раздаём поровну.
        let share = remain / stretch_slots.len() as f32;
        for &slot in &stretch_slots {
            let c = vis_cols[slot];
            widths[slot] = share.max(cols[c].min);
        }
    }
    widths
}

/// Кумулятивные X-координаты левого края каждой колонки, начиная с
/// `left_x`. Возвращает `vis_cols.len() + 1` точек — последняя это правая
/// граница последней колонки.
pub(crate) fn accumulate_xs(left_x: f32, widths: &[f32]) -> Vec<f32> {
    let mut xs = Vec::with_capacity(widths.len() + 1);
    xs.push(left_x);
    let mut acc = left_x;
    for &w in widths {
        acc += w;
        xs.push(acc);
    }
    xs
}
