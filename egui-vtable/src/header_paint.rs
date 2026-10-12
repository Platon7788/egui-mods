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
#[allow(clippy::too_many_arguments)]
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
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &col.name)
        });
        if resp.clicked() && col.sortable {
            out.sort_clicked = Some(c);
        }
        if any_hideable {
            resp.context_menu(|ui| columns_menu(ui, menu_title, cols, hidden));
        }
        // Шрифт заголовка — всегда UI: mono-колонка с кириллической
        // подписью иначе шла fallback-глифами.
        let text_max_w = (widths[slot] - HEADER_PAD_X * 2.0 - SORT_ARROW_W).max(4.0);
        let (galley, _) = truncated_galley(
            painter,
            &col.name,
            normalized_font(&theme.font_ui),
            theme.fg_dim,
            text_max_w,
        );
        let tw = galley.rect.width();
        let y = cy - ink_center_y(&galley);
        let x = match col.align {
            Align::Left => x0 + HEADER_PAD_X,
            Align::Right => x1 - HEADER_PAD_X - SORT_ARROW_W - tw,
            Align::Center => (x0 + x1 - tw) * 0.5,
        };
        painter.galley(Pos2::new(x, y), galley, theme.fg_dim);
        if let Some((sc, asc)) = sort
            && sc == c
        {
            let ax = x1 - HEADER_PAD_X - SORT_ARROW_W * 0.5;
            draw_sort_arrow(painter, Pos2::new(ax, cy), asc, theme.accent);
        }
        if slot + 1 < vis_cols.len() {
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
        resp.context_menu(|ui| columns_menu(ui, menu_title, cols, hidden));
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
                out.resized = Some((
                    c,
                    crate::layout::dimension(widths[slot] + dx, widths[slot])
                        .max(crate::layout::dimension(cols[c].min, 0.0)),
                ));
            }
        }
    }
    out
}

/// Меню показа/скрытия колонок (правый клик по заголовку).
fn columns_menu(ui: &mut Ui, title: &str, cols: &[ColumnDef], hidden: &mut Vec<bool>) {
    ui.label(title);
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
        }
    }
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

/// Совместимая прямоугольная шапка.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn draw_header(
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
) -> HeaderOutcome {
    draw_header_inner(
        ui, id, painter, rect, vis_cols, widths, col_xs, cols, resizable, menu_title, theme, sort,
        hidden, None,
    )
}
/// Фон — точное пересечение rounded outer frame с header band;
/// content/hit clip задаёт вызывающий Ui, не маска цветом родителя.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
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
