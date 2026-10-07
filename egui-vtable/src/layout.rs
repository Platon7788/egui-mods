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
/// Предел индексируемого UI-state колонок: неверный индекс не должен
/// превращаться в гигантскую allocation. Setter возвращает отказ выше предела.
pub const MAX_COLUMN_STATE_SLOTS: usize = 65_536;

/// Высота строки из публичного `row_h`: `0`/отрицательная — 1 px, `NaN`/∞ —
/// 20 px. Без этого `body_h / row_h = inf/NaN`, `inf as usize =
/// usize::MAX` ломал навигацию, а `NaN` навсегда заражал прокрутку.
#[doc(hidden)]
#[must_use]
pub fn sanitize_row_h(row_h: f32) -> f32 {
    finite_or(row_h, 20.0).clamp(1.0, 4096.0)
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
        normalized_font(font),
        egui::Color32::WHITE, // цвет здесь не важен — измеряем только ширину
    );
    galley.rect.width() + CELL_PAD_X * 2.0 + SORT_ARROW_W
}

/// Ширина колонки под `n` символов моноширинного шрифта: измеряем `0`
/// (все цифры в mono одной ширины) + отступы + стрелка, если сортируемая.
pub(crate) fn chars_width(ui: &Ui, n: u16, font: &FontId, sortable: bool) -> f32 {
    let g =
        ui.painter()
            .layout_no_wrap("0".to_owned(), normalized_font(font), egui::Color32::WHITE);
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
    let mut stretch_total_weight = 0.0_f64;
    let mut stretch_count = 0usize;

    // Проход 1 — Fixed / override / Auto / Chars.
    for (slot, &c) in vis_cols.iter().enumerate() {
        let col = &cols[c];
        if let Some(w) = overrides.get(c).copied().flatten() {
            widths[slot] = dimension(w, 0.0).max(dimension(col.min, 0.0));
            fixed_sum += widths[slot];
            continue;
        }
        let w = match col.sizing {
            Sizing::Fixed(w) => dimension(w, 0.0),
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
                stretch_total_weight += f64::from(finite_or(weight, 0.0).max(0.0));
                stretch_count += 1;
                continue;
            }
        };
        widths[slot] = dimension(w, 0.0).max(dimension(col.min, 0.0));
        fixed_sum += widths[slot];
    }

    // Проход 2 — Stretch делят остаток (без override: те учтены выше).
    if stretch_count > 0 {
        let remain = (dimension(avail_w, 0.0) - fixed_sum).max(0.0);
        for (slot, &c) in vis_cols.iter().enumerate() {
            let col = &cols[c];
            let Sizing::Stretch(weight) = col.sizing else {
                continue;
            };
            if overrides.get(c).copied().flatten().is_some() {
                continue;
            }
            let share = if stretch_total_weight > 0.0 {
                (f64::from(remain)
                    * (f64::from(finite_or(weight, 0.0).max(0.0)) / stretch_total_weight))
                    as f32
            } else {
                // Stretch есть, но все веса нулевые — поровну.
                remain / stretch_count as f32
            };
            widths[slot] = dimension(share, 0.0).max(dimension(col.min, 0.0));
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
    xs.push(finite_or(left_x, 0.0).clamp(-MAX_LAYOUT_EXTENT, MAX_LAYOUT_EXTENT));
    let mut acc = finite_or(left_x, 0.0).clamp(-MAX_LAYOUT_EXTENT, MAX_LAYOUT_EXTENT);
    for &w in widths {
        acc = (f64::from(acc) + f64::from(dimension(w, 0.0)))
            .clamp(-f64::from(MAX_LAYOUT_EXTENT), f64::from(MAX_LAYOUT_EXTENT))
            as f32;
        xs.push(acc);
    }
    xs
}

/// Верхняя граница локальной геометрии: при 2^20 f32 ещё различает 1/8 px.
/// Это защитный предел неверных config чисел, не размер виртуального источника.
pub const MAX_LAYOUT_EXTENT: f32 = 1_048_576.0;
/// Конечный локальный размер; обычные положительные значения сохраняются.
pub fn dimension(value: f32, fallback: f32) -> f32 {
    finite_or(value, fallback).clamp(0.0, MAX_LAYOUT_EXTENT)
}
/// Размер шрифта ограничен для защиты atlas/layout; family сохраняется.
pub fn normalized_font(font: &FontId) -> FontId {
    FontId::new(
        finite_or(font.size, 13.0).clamp(1.0, 512.0),
        font.family.clone(),
    )
}
/// Радиус совпадает с целочисленной геометрией CornerRadius egui.
pub fn normalized_corner_radius(outer: egui::Rect, value: f32) -> f32 {
    finite_or(value, 0.0)
        .clamp(
            0.0,
            outer.width().max(0.0).min(outer.height().max(0.0)) * 0.5,
        )
        .min(255.0)
        .floor()
}
/// Точное попадание в rounded outer frame, включая границу.
pub fn rounded_contains(outer: egui::Rect, radius: f32, p: egui::Pos2) -> bool {
    if !outer.contains(p) {
        return false;
    }
    let r = normalized_corner_radius(outer, radius);
    if r == 0.0 {
        return true;
    }
    let center = egui::Pos2::new(
        p.x.clamp(outer.left() + r, outer.right() - r),
        p.y.clamp(outer.top() + r, outer.bottom() - r),
    );
    p.distance_sq(center) <= r * r
}
/// Вписанный прямоугольник отдельной горизонтальной полосы. Не применять
/// ко всему body: на крайних полосах намеренно консервативно отсекает текст.
pub fn rounded_clip_rect(segment: egui::Rect, outer: egui::Rect, radius: f32) -> egui::Rect {
    let mut clip = segment.intersect(outer);
    let r = normalized_corner_radius(outer, radius);
    if r == 0.0 || (clip.width() <= 0.0 || clip.height() < 0.0) {
        return clip;
    }
    let distance = (clip.top() - outer.top())
        .min(outer.bottom() - clip.bottom())
        .max(0.0);
    if distance < r {
        let dy = r - distance;
        let inset = r - (r * r - dy * dy).max(0.0).sqrt();
        clip.min.x = clip.min.x.max(outer.left() + inset);
        clip.max.x = clip.max.x.min(outer.right() - inset);
    }
    clip
}

/// Вертикальная вписанная полоса для scrollbar и вертикальной сетки.
pub fn rounded_vertical_clip_rect(
    segment: egui::Rect,
    outer: egui::Rect,
    radius: f32,
) -> egui::Rect {
    let swap = |r: egui::Rect| {
        egui::Rect::from_min_max(egui::pos2(r.min.y, r.min.x), egui::pos2(r.max.y, r.max.x))
    };
    swap(rounded_clip_rect(swap(segment), swap(outer), radius))
}
