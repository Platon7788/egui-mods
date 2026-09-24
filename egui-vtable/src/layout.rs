//! Расчёт ширин видимых колонок за кадр.
//!
//! Порядок применения политик: сначала фиксированные (`Fixed`), затем `Auto`
//! (по подписи заголовка) и `Chars`, остаток отдаётся `Stretch`
//! пропорционально весу. Пользовательские override-ширины из состояния
//! перекрывают всё, кроме нижней границы `col.min`.
//!
//! Общий для `egui-vtable` и `egui-vtree` — поэтому функции публичные, но
//! `#[doc(hidden)]`: это внутренняя кухня двух крейтов, не стабильный API.

use crate::api::{ColumnDef, Sizing, TableTheme};
use egui::{FontId, Ui};
use egui_mods_core::sanitize::finite_or;

/// Горизонтальный отступ содержимого ячейки от границ колонки.
pub const CELL_PAD_X: f32 = 6.0;
/// Место под стрелку сортировки в заголовке.
pub const SORT_ARROW_W: f32 = 12.0;

/// Высота строки из публичного `row_h`: `0`/отрицательная — 1 px, `NaN`/∞ —
/// 20 px. Без этого `body_h / row_h = inf/NaN`, `inf as usize =
/// usize::MAX` ломал навигацию, а `NaN` навсегда заражал прокрутку.
#[doc(hidden)]
#[must_use]
pub fn sanitize_row_h(row_h: f32) -> f32 {
    finite_or(row_h, 20.0).max(1.0)
}

/// Ширина `Auto`-колонки: подпись заголовка + двойной [`CELL_PAD_X`] +
/// место под стрелку сортировки.
///
/// Аллоцирует копию подписи на раскладку (`layout_no_wrap` берёт `String`);
/// сам galley egui кэширует между кадрами, так что это O(колонок) мелких
/// аллокаций за кадр, не O(ячеек).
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

/// Итоговые ширины видимых колонок (`vis_cols` — номера в `cols`).
///
/// Приоритет: `overrides[col]` (ресайз пользователя) > `Fixed` > `Auto` /
/// `Chars` > `Stretch(weight)`; всё не уже `col.min`. `Stretch` делят
/// остаток `avail_w`. Сумма **может превышать** `avail_w`: фиксированные
/// ширины и минимумы не сжимаются, горизонтальной прокрутки нет — правые
/// колонки просто обрезаются клипом виджета.
#[doc(hidden)]
#[must_use]
pub fn compute_widths(
    vis_cols: &[usize],
    cols: &[ColumnDef],
    overrides: &[Option<f32>],
    avail_w: f32,
    theme: &TableTheme,
    ui: &Ui,
) -> Vec<f32> {
    let mut widths = vec![0.0_f32; vis_cols.len()];
    let mut fixed_sum = 0.0_f32;
    let mut stretch_total_weight = 0.0_f32;
    let mut stretch_count = 0usize;

    // Проход 1 — Fixed / override / Auto / Chars.
    for (slot, &c) in vis_cols.iter().enumerate() {
        let col = &cols[c];
        if let Some(w) = overrides.get(c).copied().flatten() {
            widths[slot] = w.max(col.min);
            fixed_sum += widths[slot];
            continue;
        }
        let w = match col.sizing {
            Sizing::Fixed(w) => w,
            Sizing::Auto => {
                let font = if col.mono {
                    &theme.font_mono
                } else {
                    &theme.font_ui
                };
                auto_width(ui, &col.name, font)
            }
            Sizing::Chars(n) => chars_width(ui, n, &theme.font_mono, col.sortable),
            Sizing::Stretch(weight) => {
                stretch_total_weight += weight.max(0.0);
                stretch_count += 1;
                continue;
            }
        };
        widths[slot] = w.max(col.min);
        fixed_sum += widths[slot];
    }

    // Проход 2 — Stretch делят остаток (без override: те учтены выше).
    if stretch_count > 0 {
        let remain = (avail_w - fixed_sum).max(0.0);
        for (slot, &c) in vis_cols.iter().enumerate() {
            let col = &cols[c];
            let Sizing::Stretch(weight) = col.sizing else {
                continue;
            };
            if overrides.get(c).copied().flatten().is_some() {
                continue;
            }
            let share = if stretch_total_weight > 0.0 {
                remain * weight.max(0.0) / stretch_total_weight
            } else {
                // Stretch есть, но все веса нулевые — поровну.
                remain / stretch_count as f32
            };
            widths[slot] = share.max(col.min);
        }
    }
    widths
}

/// Кумулятивные X-координаты левого края каждой колонки, начиная с
/// `left_x`. Возвращает `widths.len() + 1` точек — последняя это правая
/// граница последней колонки.
#[doc(hidden)]
#[must_use]
pub fn accumulate_xs(left_x: f32, widths: &[f32]) -> Vec<f32> {
    let mut xs = Vec::with_capacity(widths.len() + 1);
    xs.push(left_x);
    let mut acc = left_x;
    for &w in widths {
        acc += w;
        xs.push(acc);
    }
    xs
}
