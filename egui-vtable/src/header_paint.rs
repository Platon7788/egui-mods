//! Общая шапка таблицы и дерева: геометрия, primary resize и rounded фон.
use crate::layout::SORT_ARROW_W;
use crate::layout::normalized_font;
use crate::paint::{HEADER_PAD_X, HeaderOutcome, RESIZE_GRAB_W, truncated_galley};
use crate::{Align, ColumnDef, TableTheme};
use egui::{Color32, CornerRadius, Id, Painter, Pos2, Rect, Sense, Stroke, Ui};
use egui_mods_core::text::ink_center_y;
/// Шапка: подписи, стрелка сортировки, контекстное меню скрытия колонок,
/// ресайз-хэндлы (регистрируются вторым проходом — побеждают клик).
///
/// `hidden` — флаги скрытия из состояния (меню правит их на месте).
#[doc(hidden)]
fn draw_header_inner(
    ui: &mut Ui,
    id: Id,
    painter: &Painter,
    rect: Rect,
    vis_cols: &[usize],
    widths: &[f32],
    col_xs: &[f32],
    cols: &[ColumnDef],
    resizable: bool,
    menu_title: &str,
    theme: &TableTheme,
    sort: Option<(usize, bool)>,
    hidden: &mut Vec<bool>,
    background: Option<(Rect, f32)>,
) -> HeaderOutcome {
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(rect));
    let painter = &painter;
    let mut out = HeaderOutcome::default();
    if let Some((outer, radius)) = background {
        painter.rect_filled(
            outer,
            CornerRadius::same(crate::layout::normalized_corner_radius(outer, radius) as u8),
            theme.header_bg,
        );
    } else {
        painter.rect_filled(rect, CornerRadius::ZERO, theme.header_bg);
    }
    let content_painter = painter.with_clip_rect(painter.clip_rect().intersect(ui.clip_rect()));
    let painter = &content_painter;
    // Один раз до цикла — иначе `iter().any()` в цикле давал O(cols²)/кадр.
    let any_hideable = cols.iter().any(|c| c.hideable);
    let cy = rect.center().y;

    for (slot, &c) in vis_cols.iter().enumerate() {
        let col = &cols[c];
        let x0 = col_xs[slot];
        let x1 = col_xs[slot + 1];
        let click_rect =
            Rect::from_min_max(Pos2::new(x0, rect.top()), Pos2::new(x1, rect.bottom()));
        let resp = ui.interact(
            click_rect.intersect(rect).intersect(ui.clip_rect()),
            id.with(("hdr", c)),
            Sense::click(),
        );
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &col.name)
        });
        ui.ctx().accesskit_node_builder(resp.id, |node| {
            use egui::accesskit::SortDirection::{Ascending, Descending};
            node.set_role(egui::accesskit::Role::ColumnHeader);
            if let Some((_, asc)) = sort.filter(|&(by, _)| by == c) {
                node.set_sort_direction(if asc { Ascending } else { Descending });
            }
        });
        if resp.clicked() && col.sortable {
            out.sort_clicked = Some(c);
        }
        if any_hideable {
            resp.context_menu(|ui| {
                out.hidden_changed |= columns_menu(ui, menu_title, cols, hidden);
            });
        }
        // Шрифт заголовка — всегда UI: mono-колонка с кириллической
        // подписью иначе шла fallback-глифами.
        let pad = col.content_padding(widths[slot]);
        let arrow_w = if col.sortable { SORT_ARROW_W } else { 0.0 };
        let text_max_w = (widths[slot] - pad * 2.0 - arrow_w).max(0.0);
        let (galley, truncated) = truncated_galley(
            painter,
            &col.name,
            normalized_font(&theme.font_ui),
            theme.fg_dim,
            text_max_w,
        );
        if truncated {
            resp.clone().on_hover_text(&col.name);
        }
        let tw = galley.rect.width();
        let y = cy - ink_center_y(&galley);
        let x = match col.header_align.unwrap_or(col.align) {
            Align::Left => x0 + pad,
            Align::Right => x1 - pad - arrow_w - tw,
            Align::Center => (x0 + x1 - tw) * 0.5,
        };
        painter.galley(Pos2::new(x, y), galley, theme.fg_dim);
        if col.sortable
            && let Some((sc, asc)) = sort
            && sc == c
        {
            let ax = x1 - HEADER_PAD_X - SORT_ARROW_W * 0.5;
            draw_sort_arrow(painter, Pos2::new(ax, cy), asc, theme.accent);
        }
        if theme.header_separators && slot + 1 < vis_cols.len() {
            painter.vline(x1, rect.y_range(), Stroke::new(1.0, theme.hair));
        }
    }

    // Все колонки скрыты программно (`set_column_hidden`): меню — единственный
    // способ вернуть их, поэтому оно открывается на всей пустой шапке.
    if vis_cols.is_empty() && any_hideable {
        let resp = ui.interact(
            rect.intersect(ui.clip_rect()),
            id.with("hdr-empty"),
            Sense::click(),
        );
        resp.context_menu(|ui| {
            out.hidden_changed |= columns_menu(ui, menu_title, cols, hidden);
        });
    }

    // Жест ресайза живёт только пока кнопка зажата: без зажатой кнопки
    // отменять нечего, а `data_mut` на колонку каждый кадр — лишние локи.
    if !resizable && ui.input(|i| i.pointer.any_down()) {
        for &c in vis_cols {
            crate::pointer_gesture::cancel(ui, id.with(("resize", c)));
        }
    }
    if resizable {
        for slot in 0..vis_cols.len().saturating_sub(1) {
            let c = vis_cols[slot];
            if !cols[c].resizable {
                if ui.input(|i| i.pointer.any_down()) {
                    crate::pointer_gesture::cancel(ui, id.with(("resize", c)));
                }
                continue;
            }
            let x1 = col_xs[slot + 1];
            let grab = Rect::from_min_max(
                Pos2::new(x1 - RESIZE_GRAB_W * 0.5, rect.top()),
                Pos2::new(x1 + RESIZE_GRAB_W * 0.5, rect.bottom()),
            );
            let resp = ui.interact(
                grab.intersect(rect).intersect(ui.clip_rect()),
                id.with(("resize", c)),
                Sense::click_and_drag(),
            );
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeColumn);
                painter.vline(x1, rect.y_range(), Stroke::new(1.0, theme.accent));
            }
            let dx = crate::pointer_gesture::delta(ui, id.with(("resize", c)), &resp).x;
            if dx != 0.0 {
                out.resized = Some((c, {
                    let (min, max) = cols[c].width_bounds();
                    crate::layout::dimension(widths[slot] + dx, widths[slot]).clamp(min, max)
                }));
            }
        }
    }
    out
}

/// Меню показа/скрытия колонок (правый клик по заголовку).
/// `true` — видимость какой-то колонки изменилась.
fn columns_menu(ui: &mut Ui, title: &str, cols: &[ColumnDef], hidden: &mut Vec<bool>) -> bool {
    let mut changed = false;
    // Локальная плотность меню не меняет style хоста и размеры самой таблицы.
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.spacing_mut().button_padding = egui::vec2(6.0, 2.0);
    ui.spacing_mut().interact_size.y = 20.0;
    ui.set_width(160.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).small().strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let visible = cols
                .iter()
                .enumerate()
                .filter(|(i, _)| !hidden.get(*i).copied().unwrap_or(false))
                .count();
            ui.label(
                egui::RichText::new(format!("{visible}/{}", cols.len()))
                    .small()
                    .weak(),
            );
        });
    });
    ui.separator();
    for (i, col) in cols.iter().enumerate() {
        if !col.hideable {
            continue;
        }
        let mut visible = !hidden.get(i).copied().unwrap_or(false);
        // Последнюю видимую колонку скрыть нельзя: без шапки меню недоступно.
        let only_visible = visible
            && !cols
                .iter()
                .enumerate()
                .any(|(j, _)| j != i && !hidden.get(j).copied().unwrap_or(false));
        if ui
            .add_enabled(!only_visible, egui::Checkbox::new(&mut visible, &col.name))
            .changed()
        {
            if hidden.len() <= i {
                hidden.resize(i + 1, false);
            }
            hidden[i] = !visible;
            changed = true;
        }
    }
    changed
}

/// Треугольник сортировки в заголовке (~8×4 px).
#[doc(hidden)]
pub fn draw_sort_arrow(painter: &Painter, center: Pos2, asc: bool, color: Color32) {
    let (h, w) = (4.0, 4.0);
    let (base_y, tip_y) = if asc {
        (center.y + h * 0.5, center.y - h * 0.5)
    } else {
        (center.y - h * 0.5, center.y + h * 0.5)
    };
    painter.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(center.x - w, base_y),
            Pos2::new(center.x + w, base_y),
            Pos2::new(center.x, tip_y),
        ],
        color,
        Stroke::NONE,
    ));
}

/// Фон — точное пересечение rounded outer frame с header band;
/// content/hit clip задаёт вызывающий Ui, не маска цветом родителя.
#[doc(hidden)]
pub fn draw_header_rounded(
    ui: &mut Ui,
    id: Id,
    painter: &Painter,
    rect: Rect,
    vis_cols: &[usize],
    widths: &[f32],
    col_xs: &[f32],
    cols: &[ColumnDef],
    resizable: bool,
    menu_title: &str,
    theme: &TableTheme,
    sort: Option<(usize, bool)>,
    hidden: &mut Vec<bool>,
    outer: Rect,
    radius: f32,
) -> HeaderOutcome {
    draw_header_inner(
        ui,
        id,
        painter,
        rect,
        vis_cols,
        widths,
        col_xs,
        cols,
        resizable,
        menu_title,
        theme,
        sort,
        hidden,
        Some((outer, radius)),
    )
}
