//! Виртуальное дерево — рендер плоского кэша строк за кадр.
//!
//! Общая архитектура полностью совпадает с `egui-vtable`: кэш видимого
//! диапазона по единому шагу `row_h`, свой скроллбар, аккуратный header,
//! поддержка [`CellKind::Text`] / [`CellKind::Icon`] / [`CellKind::Checkbox`] /
//! [`CellKind::Button`] и инлайн-редактирование. Единственная разница —
//! иерархия: первая колонка держит треугольник expand/collapse и отступ по
//! глубине узла. Кэш `state.flat_cache` пересобирается только когда
//! `arena.version()` уходит вперёд от `state.flat_version`.

use crate::arena::{NodeId, TreeArena, TreeNode};
use crate::state::{FlatRow, TreeState};
use egui::{
    Color32, CornerRadius, FontId, Id, Key, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use egui_mods_core::{tsv, visible_rows};
use egui_vtable::{
    Align, CellKind, ColumnDef, Selection, Sizing, TableTheme, blend, draw_arrow, draw_checkbox,
    draw_icon_texture, draw_leading_texture,
};
use std::sync::Arc;

/// Ширина полосы прокрутки — как в `egui-vtable`.
pub const SCROLLBAR_W: f32 = 10.0;
const CELL_PAD_X: f32 = 6.0;
const HEADER_PAD_X: f32 = 6.0;
const RESIZE_GRAB_W: f32 = 7.0;
const INDENT_PX: f32 = 16.0;
const TRIANGLE_W: f32 = 14.0;

/// События виджета за кадр. **Не** `Copy`, потому что `cell_edit_committed`
/// содержит `String`.
///
/// Поле может быть добавлено в minor-версии — деструктурируйте через
/// `..` или используйте методы, чтобы не ловить SemVer-ломающие правки.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct TreeEvents {
    pub clicked: Option<NodeId>,
    pub double_clicked: Option<NodeId>,
    pub activated: Option<NodeId>,
    pub context: Option<(NodeId, Pos2)>,
    pub toggled_expand: Option<NodeId>,
    pub selection_changed: bool,
    /// Клик по интерактивной ячейке (Button/Checkbox) — `(NodeId, col)`.
    pub cell_clicked: Option<(NodeId, usize)>,
    /// Клик по чекбоксу — `(NodeId, col)`.
    pub checkbox_toggled: Option<(NodeId, usize)>,
    /// Пользователь закоммитил редактирование ячейки Enter'ом.
    pub cell_edit_committed: Option<(NodeId, usize, String)>,
    /// Ячейка под указателем `(NodeId, col)`.
    pub hovered: Option<(NodeId, usize)>,
    /// Сколько строк видно в плоском списке (после expand/collapse).
    pub shown: usize,
}

/// Конфиг дерева. Флаги совпадают с `TableConfig`.
#[derive(Copy, Clone, Debug)]
pub struct TreeConfig {
    pub row_h: f32,
    pub header: bool,
    pub borders_outer: bool,
    pub borders_inner_h: bool,
    pub row_bg: bool,
    pub selection: Selection,
    pub resizable: bool,
    pub hover: bool,
    pub keyboard_nav: bool,
    pub copy_to_clipboard: bool,
    pub text_editable: bool,
    /// Прокрутка целыми строками (см. `TableConfig::snap_scroll`).
    pub snap_scroll: bool,
    /// Подпись контекстного меню заголовка; меню только при наличии
    /// скрываемых колонок.
    pub columns_menu_title: &'static str,
}

impl Default for TreeConfig {
    fn default() -> Self {
        Self {
            row_h: 20.0,
            header: true,
            borders_outer: true,
            borders_inner_h: false,
            row_bg: false,
            selection: Selection::Multi,
            resizable: true,
            hover: true,
            keyboard_nav: true,
            copy_to_clipboard: true,
            text_editable: false,
            snap_scroll: true,
            columns_menu_title: "Колонки",
        }
    }
}

/// Отрисовать дерево и обработать ввод.
pub fn virtual_tree<T: TreeNode>(
    ui: &mut Ui,
    id: Id,
    arena: &mut TreeArena<T>,
    cols: &[ColumnDef],
    cfg: &TreeConfig,
    theme: &TableTheme,
    state: &mut TreeState,
) -> TreeEvents {
    let mut events = TreeEvents::default();

    // Sanity: `cfg.row_h` — публичное поле; `0`/отрицательное/NaN даёт
    // деление на ноль в скролле и превращает `scroll_row` в NaN
    // навсегда (`NaN.clamp(a, b) = NaN`).
    let row_h = if cfg.row_h.is_finite() {
        cfg.row_h.max(1.0)
    } else {
        20.0
    };
    if !state.scroll_row.is_finite() {
        state.scroll_row = 0.0;
    }

    let outer_size = ui
        .available_size_before_wrap()
        .max(Vec2::new(60.0, row_h.max(20.0)));
    let (_, outer_rect) = ui.allocate_space(outer_size);
    if outer_rect.width() < 2.0 || outer_rect.height() < 2.0 {
        return events;
    }
    // Interact под НАШИМ `id` (см. egui-vtable): иначе egui снимает фокус
    // на следующем кадре и клавиатура работает на одну клавишу.
    // Ответ не нужен — важна регистрация `id` в кадре.
    let _base_resp = ui.interact(outer_rect, id, Sense::click_and_drag());
    let painter = ui.painter_at(outer_rect);
    painter.rect_filled(outer_rect, CornerRadius::ZERO, theme.bg);

    // Плоский кэш пересобираем только на смену версии арены.
    if state.flat_version != arena.version() {
        rebuild_flat(arena, state);
        state.flat_version = arena.version();
    }
    // `take` + `restore` вместо `clone`: ~200 КБ heap-аллокации/кадр для
    // 10k строк. Кэш возвращается в конце функции, версия не меняется —
    // повторной пересборки не будет.
    let flat = std::mem::take(&mut state.flat_cache);
    let n = flat.len();

    // Отбраковка UI-state, ссылающегося на удалённые узлы (generational
    // NodeId выберет `arena.get(id) → None`). Selection, cursor, editing,
    // scroll_to — все чистятся синхронно.
    let before_len = state.selection.len();
    state.selection.retain(|id| arena.get(*id).is_some());
    if before_len != state.selection.len() {
        events.selection_changed = true;
    }
    if let Some(c) = state.cursor
        && arena.get(c).is_none()
    {
        state.cursor = None;
    }
    // Anchor тоже чистим: без этого следующий Shift+click делал
    // range-select от несуществующего узла и молча ничего не выделял.
    if let Some(a) = state.anchor
        && arena.get(a).is_none()
    {
        state.anchor = None;
    }
    if let Some(s) = state.scroll_to
        && arena.get(s).is_none()
    {
        state.scroll_to = None;
    }
    if let Some((row, _col)) = state.editing
        && arena.get(row).is_none()
    {
        state.editing = None;
        state.edit_buf.clear();
        state.edit_focus_pending = false;
    }

    let header_h = if cfg.header { row_h.max(18.0) } else { 0.0 };
    let content_h = n as f32 * row_h;
    let body_h = (outer_rect.height() - header_h).max(0.0);
    let need_bar = content_h > body_h + 0.5;
    let bar_w = if need_bar { SCROLLBAR_W } else { 0.0 };
    let inner_w = (outer_rect.width() - bar_w).max(0.0);
    let header_rect = Rect::from_min_max(
        outer_rect.left_top(),
        Pos2::new(outer_rect.left() + inner_w, outer_rect.top() + header_h),
    );
    let body_rect = Rect::from_min_max(
        Pos2::new(outer_rect.left(), outer_rect.top() + header_h),
        Pos2::new(outer_rect.left() + inner_w, outer_rect.bottom()),
    );
    let scroll_rect = Rect::from_min_max(
        Pos2::new(outer_rect.left() + inner_w, outer_rect.top() + header_h),
        outer_rect.right_bottom(),
    );

    let vis_cols: Vec<usize> = (0..cols.len())
        .filter(|&c| !state.is_column_hidden(c))
        .collect();
    let widths = compute_widths(&vis_cols, cols, state, inner_w, theme, ui);
    let col_xs = accumulate_xs(outer_rect.left(), &widths);

    if let Some(target) = state.scroll_to.take()
        && let Some(pos) = flat.iter().position(|r| r.node == target)
    {
        let rows_fitting = (body_h / row_h).floor().max(1.0);
        state.scroll_row = ((pos as f32) - (rows_fitting / 2.0).floor()).max(0.0);
    }

    if ui.rect_contains_pointer(body_rect) {
        let dy = ui.input(|i| i.smooth_scroll_delta.y);
        if dy.abs() > 0.0 {
            state.scroll_row -= dy / row_h;
        }
    }
    let rows_fitting = (body_h / row_h).floor().max(0.0);
    let max_scroll_row = (n as f32 - rows_fitting).max(0.0);
    state.scroll_row = state.scroll_row.clamp(0.0, max_scroll_row);
    let draw_row = if cfg.snap_scroll {
        state.scroll_row.round()
    } else {
        state.scroll_row
    };
    let scroll_y = draw_row * row_h;
    let range = visible_rows(scroll_y, body_h, row_h, n);
    events.shown = n;

    // Клики по строкам/заголовку перехватывают их собственные `interact`
    // (зарегистрированы позже — побеждают), поэтому `base_resp.clicked()`
    // срабатывает только на пустом месте. Фокус — по любому клику внутри.
    let clicked_inside =
        ui.rect_contains_pointer(outer_rect) && ui.input(|i| i.pointer.any_click());
    if clicked_inside {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let has_focus = ui.memory(|m| m.has_focus(id));
    if has_focus {
        // Иначе egui переводит фокус стрелками на соседние виджеты.
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    tab: false,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: false,
                },
            );
        });
    }

    if cfg.header {
        draw_header(
            ui,
            id,
            &painter,
            header_rect,
            &vis_cols,
            &widths,
            &col_xs,
            cols,
            cfg,
            theme,
            state,
        );
    }

    // ── Тело ─────────────────────────────────────────────────────────────
    let mut cell_buf = String::with_capacity(96);
    let hover_pos = ui
        .rect_contains_pointer(body_rect)
        .then(|| ui.input(|i| i.pointer.hover_pos()))
        .flatten();
    let mods = ui.input(|i| i.modifiers);
    let mut toggled: Option<NodeId> = None;
    // Клиппим body — как в vtable, чтобы плавный скролл не «уплывал» под шапку.
    let body_painter = painter.with_clip_rect(body_rect);

    for display_i in range.first..range.last {
        let Some(&row) = flat.get(display_i) else {
            continue;
        };
        let y0 = body_rect.top() + display_i as f32 * row_h - scroll_y;
        let y1 = y0 + row_h;
        let row_rect = Rect::from_min_max(
            Pos2::new(body_rect.left(), y0),
            Pos2::new(body_rect.right(), y1),
        );
        if y1 <= body_rect.top() || y0 >= body_rect.bottom() {
            continue;
        }

        let is_selected = state.is_selected(row.node);
        let is_hover = hover_pos.is_some_and(|p| row_rect.contains(p));

        let base_bg = if cfg.row_bg && display_i % 2 == 1 {
            blend(theme.bg, Color32::from_white_alpha(8))
        } else {
            Color32::TRANSPARENT
        };
        if base_bg != Color32::TRANSPARENT {
            body_painter.rect_filled(row_rect, CornerRadius::ZERO, base_bg);
        }
        if is_hover && cfg.hover && !is_selected {
            body_painter.rect_filled(row_rect, CornerRadius::ZERO, theme.hover);
        }
        if is_selected {
            body_painter.rect_filled(row_rect, CornerRadius::ZERO, theme.selection);
        }

        let row_id = id.with(("row", row.node.to_u64()));
        let row_resp = ui.interact(row_rect, row_id, Sense::click_and_drag());
        if row_resp.clicked() {
            handle_click(state, cfg.selection, row.node, mods, &flat, &mut events);
            events.clicked = Some(row.node);
        }
        if row_resp.double_clicked() {
            events.double_clicked = Some(row.node);
            // Инлайн-edit trigger по dblclick — как в vtable.
            if cfg.text_editable
                && state.editing.is_none()
                && let Some(p) = row_resp.interact_pointer_pos()
            {
                for (slot2, &c2) in vis_cols.iter().enumerate() {
                    let cx0 = col_xs[slot2];
                    let cx1 = col_xs[slot2 + 1];
                    if p.x >= cx0 && p.x < cx1 {
                        if arena.get(row.node).is_some_and(|n| {
                            matches!(n.data().cell_kind(c2), CellKind::Text)
                                && n.data().cell_editable(c2)
                        }) {
                            state.editing = Some((row.node, c2));
                            state.edit_buf.clear();
                            if let Some(n) = arena.get(row.node) {
                                n.data().cell(c2, &mut state.edit_buf);
                            }
                            state.edit_focus_pending = true;
                        }
                        break;
                    }
                }
            }
            // Двойной клик вне expand-хэндла — раскрыть/свернуть.
            // НЕ переключаем, если только что открыли инлайн-редактор:
            // раньше двойной клик по редактируемой ячейке узла с детьми
            // одновременно ставил `editing` и переключал раскрытие.
            if state.editing.is_none() && arena.get(row.node).is_some_and(|n| n.expandable()) {
                toggled = Some(row.node);
            }
        }
        if row_resp.secondary_clicked()
            && let Some(p) = row_resp.interact_pointer_pos()
        {
            events.context = Some((row.node, p));
        }

        let Some(node) = arena.get(row.node) else {
            continue;
        };
        let row_style = node.data().row_style().unwrap_or_default();
        let fg = row_style.fg.unwrap_or(theme.fg);
        let has_children = node.expandable();
        let expanded = node.expanded();

        let cy = (y0 + y1) * 0.5;
        for (slot, &c) in vis_cols.iter().enumerate() {
            let col = &cols[c];
            let x0 = col_xs[slot];
            let x1 = col_xs[slot + 1];
            let cell_style = node.data().cell_style(c).unwrap_or_default();
            if let Some(bg) = cell_style.bg {
                let cell_rect = Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1));
                body_painter.rect_filled(cell_rect, CornerRadius::ZERO, bg);
            }
            let cell_fg = cell_style.fg.unwrap_or(fg);

            // Первая колонка = «tree» — отступ + expand triangle.
            let (content_x0, content_x1) = if slot == 0 {
                let indent = f32::from(row.depth) * INDENT_PX;
                let start = x0 + CELL_PAD_X + indent;
                let tri_center = Pos2::new(start + TRIANGLE_W * 0.5, cy);
                if has_children {
                    let tri_rect = Rect::from_center_size(tri_center, Vec2::splat(TRIANGLE_W));
                    let tri_resp = ui.interact(
                        tri_rect,
                        id.with(("tri", row.node.to_u64())),
                        Sense::click(),
                    );
                    let color = if tri_resp.hovered() {
                        theme.accent
                    } else {
                        theme.fg_dim
                    };
                    draw_triangle(&body_painter, tri_center, expanded, color);
                    if tri_resp.clicked() {
                        toggled = Some(row.node);
                    }
                }
                (start + TRIANGLE_W, x1 - CELL_PAD_X)
            } else {
                (x0 + CELL_PAD_X, x1 - CELL_PAD_X)
            };
            // «Виртуальный» x-диапазон под содержимое ячейки — с уже вычтенным
            // индентом первой колонки.
            let inner_x0 = content_x0;
            let inner_x1 = content_x1;

            let font = if col.mono {
                theme.font_mono.clone()
            } else {
                theme.font_ui.clone()
            };
            cell_buf.clear();
            node.data().cell(c, &mut cell_buf);
            let kind = node.data().cell_kind(c);
            // Ячейка под мышью: событие + подсказка узла.
            if is_hover && hover_pos.is_some_and(|p| p.x >= x0 && p.x < x1) {
                events.hovered = Some((row.node, c));
                if let Some(text) = node.data().hover_text(c) {
                    let cell_rect = Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1));
                    let r = ui.interact(cell_rect, id.with(("hov", row.node, c)), Sense::hover());
                    r.on_hover_text(text);
                }
            }

            match kind {
                CellKind::Text => {
                    let editing_here = state.editing == Some((row.node, c));
                    if editing_here {
                        let cell_rect = Rect::from_min_max(
                            Pos2::new(inner_x0 - 2.0, y0),
                            Pos2::new(inner_x1 + 2.0, y1),
                        );
                        body_painter.rect_filled(
                            cell_rect.shrink(1.0),
                            CornerRadius::same(2),
                            theme.bg,
                        );
                        let edit_id = id.with(("edit", row.node.to_u64(), c));
                        let te = egui::TextEdit::singleline(&mut state.edit_buf)
                            .id(edit_id)
                            .frame(egui::Frame::NONE)
                            .desired_width(inner_x1 - inner_x0 + 4.0)
                            .font(font.clone())
                            .text_color(cell_fg);
                        let resp = ui.put(cell_rect, te);
                        if state.edit_focus_pending {
                            resp.request_focus();
                            state.edit_focus_pending = false;
                        }
                        // Однострочный TextEdit на Enter сам снимает фокус в
                        // том же кадре — коммит по `lost_focus() && Enter`.
                        let enter = ui.input(|i| i.key_pressed(Key::Enter));
                        let escape = ui.input(|i| i.key_pressed(Key::Escape));
                        if resp.lost_focus() && enter {
                            let new_val = std::mem::take(&mut state.edit_buf);
                            events.cell_edit_committed = Some((row.node, c, new_val));
                            state.editing = None;
                        } else if escape || resp.lost_focus() {
                            state.editing = None;
                            state.edit_buf.clear();
                        }
                    } else {
                        let icon_adv = match node.data().cell_texture(c) {
                            Some(tid) => draw_leading_texture(
                                &body_painter,
                                tid,
                                inner_x0,
                                inner_x1,
                                cy,
                                row_h,
                            ),
                            None => 0.0,
                        };
                        let truncated = draw_text_cell(
                            &body_painter,
                            &cell_buf,
                            inner_x0 + icon_adv,
                            inner_x1,
                            cy,
                            col.align,
                            font.clone(),
                            cell_fg,
                        );
                        if is_hover && truncated && !cell_buf.is_empty() {
                            let cell_rect =
                                Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1));
                            if hover_pos.is_some_and(|p| cell_rect.contains(p)) {
                                let text_full = cell_buf.clone();
                                let cell_resp = ui.interact(
                                    cell_rect,
                                    id.with(("cell", row.node.to_u64(), c)),
                                    Sense::hover(),
                                );
                                cell_resp.on_hover_text(text_full);
                            }
                        }
                    }
                }
                CellKind::Icon => {
                    if let Some(tid) = node.data().cell_texture(c) {
                        draw_icon_texture(
                            &body_painter,
                            tid,
                            inner_x0,
                            inner_x1,
                            cy,
                            row_h,
                            col.align,
                        );
                    } else {
                        let g =
                            body_painter.layout_no_wrap(cell_buf.clone(), font.clone(), cell_fg);
                        let gw = g.rect.width();
                        let gy_c = g.mesh_bounds.center().y;
                        let ax = match col.align {
                            Align::Left => inner_x0,
                            Align::Right => inner_x1 - gw,
                            Align::Center => (inner_x0 + inner_x1 - gw) * 0.5,
                        };
                        body_painter.galley(Pos2::new(ax, cy - gy_c), g, cell_fg);
                    }
                }
                CellKind::Arrow(dir) => {
                    let size = egui_vtable::arrow_size(row_h);
                    let center = match col.align {
                        Align::Left => Pos2::new(inner_x0 + size, cy),
                        Align::Right => Pos2::new(inner_x1 - size, cy),
                        Align::Center => Pos2::new((inner_x0 + inner_x1) * 0.5, cy),
                    };
                    draw_arrow(&body_painter, center, dir, cell_fg, size);
                }
                CellKind::Checkbox(checked) => {
                    let size = 14.0_f32.min(row_h - 2.0);
                    let cx = match col.align {
                        Align::Left => inner_x0 + size * 0.5,
                        Align::Right => inner_x1 - size * 0.5,
                        Align::Center => (inner_x0 + inner_x1) * 0.5,
                    };
                    let box_rect = Rect::from_center_size(Pos2::new(cx, cy), Vec2::splat(size));
                    let cell_resp = ui.interact(
                        box_rect.expand(3.0),
                        id.with(("chk", row.node.to_u64(), c)),
                        Sense::click(),
                    );
                    draw_checkbox(&body_painter, box_rect, checked, cell_resp.hovered(), theme);
                    if cell_resp.clicked() {
                        events.checkbox_toggled = Some((row.node, c));
                        events.cell_clicked = Some((row.node, c));
                    }
                }
                CellKind::Button => {
                    let btn_h = 14.0_f32.min(row_h - 2.0);
                    let text_size = body_painter
                        .layout_no_wrap(cell_buf.clone(), font.clone(), cell_fg)
                        .rect
                        .size();
                    let cell_w = (inner_x1 - inner_x0).max(0.0);
                    let btn_w = (text_size.x + 16.0).min(cell_w).max(24.0);
                    let bx0 = match col.align {
                        Align::Left => inner_x0,
                        Align::Right => inner_x1 - btn_w,
                        Align::Center => (inner_x0 + inner_x1 - btn_w) * 0.5,
                    };
                    let btn_rect = Rect::from_min_size(
                        Pos2::new(bx0, cy - btn_h * 0.5),
                        Vec2::new(btn_w, btn_h),
                    );
                    let btn_resp = ui.interact(
                        btn_rect,
                        id.with(("btn", row.node.to_u64(), c)),
                        Sense::click(),
                    );
                    draw_button(
                        &body_painter,
                        btn_rect,
                        &cell_buf,
                        &btn_resp,
                        theme,
                        font.clone(),
                        cell_fg,
                    );
                    if btn_resp.clicked() {
                        events.cell_clicked = Some((row.node, c));
                    }
                }
                CellKind::Badge {
                    fg,
                    bg,
                    corner_radius,
                } => {
                    // Паритет с egui-vtable: используем ту же
                    // `paint::draw_badge` — одна функция на два крейта,
                    // чтобы визуальные правки badge не расходились между
                    // таблицей и деревом. У дерева `inner_x0..inner_x1`
                    // — уже готовые границы контента (chevron + tree-lines
                    // вычтены), передаём как есть.
                    egui_vtable::paint::draw_badge(
                        &body_painter,
                        &cell_buf,
                        inner_x0,
                        inner_x1,
                        cy,
                        row_h,
                        col.align,
                        &font,
                        fg,
                        bg,
                        corner_radius,
                    );
                }
            }
        }
    }

    if let Some(nid) = toggled
        && arena.toggle_expand(nid).is_some()
    {
        events.toggled_expand = Some(nid);
    }

    // Сетка + рамка. Учитываем scroll_y — иначе горизонтальные линии стоят
    // статично при плавной прокрутке и текст заезжает на них.
    if cfg.borders_inner_h {
        let offset = scroll_y.rem_euclid(row_h);
        let mut y = body_rect.top() + row_h - offset;
        while y < body_rect.bottom() {
            if y >= body_rect.top() {
                painter.hline(body_rect.x_range(), y, Stroke::new(1.0, theme.hair));
            }
            y += row_h;
        }
    }
    if cfg.borders_outer {
        painter.rect_stroke(
            outer_rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, theme.hair),
            StrokeKind::Inside,
        );
        if cfg.header {
            painter.hline(
                outer_rect.x_range(),
                header_rect.bottom(),
                Stroke::new(1.0, theme.hair),
            );
        }
    }

    if bar_w > 0.0 {
        draw_scrollbar(
            ui,
            id,
            &painter,
            scroll_rect,
            n,
            rows_fitting,
            theme,
            state,
            max_scroll_row,
        );
    }

    if has_focus && n > 0 && cfg.keyboard_nav {
        handle_keys(
            ui,
            arena,
            cols,
            cfg,
            state,
            &flat,
            rows_fitting.max(1.0) as usize,
            max_scroll_row,
            &mut events,
        );
    }

    // Возвращаем плоский кэш обратно (см. `mem::take` выше). Версия не
    // менялась — при следующем кадре без правки арены пересборки не будет.
    state.flat_cache = flat;
    events
}

// ─── Плоский кэш ─────────────────────────────────────────────────────────

fn rebuild_flat<T: TreeNode>(arena: &TreeArena<T>, state: &mut TreeState) {
    state.flat_cache.clear();
    // Итеративный обход через стек: рекурсия здесь падала на реальных
    // данных — цепочках PE-импортов, глубоких иерархиях файловой системы.
    // Стек хранит (id, depth, is_last_child).
    let roots = arena.roots();
    let mut stack: Vec<(NodeId, u16, bool)> = Vec::with_capacity(roots.len().max(64));
    // На стек кладём в обратном порядке — pop идёт с конца, а рисуем
    // корни в исходном порядке.
    for (i, &r) in roots.iter().enumerate().rev() {
        let is_last = i + 1 == roots.len();
        stack.push((r, 0, is_last));
    }
    while let Some((id, depth, is_last)) = stack.pop() {
        state.flat_cache.push(FlatRow {
            node: id,
            depth,
            is_last_child: is_last,
        });
        if let Some(n) = arena.get(id)
            && n.expanded()
        {
            let ch = n.children();
            let count = ch.len();
            for (i, &c) in ch.iter().enumerate().rev() {
                stack.push((c, depth.saturating_add(1), i + 1 == count));
            }
        }
    }
}

// ─── Заголовок / сетка ────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
fn draw_header(
    ui: &mut Ui,
    id: Id,
    painter: &egui::Painter,
    rect: Rect,
    vis_cols: &[usize],
    widths: &[f32],
    col_xs: &[f32],
    cols: &[ColumnDef],
    cfg: &TreeConfig,
    theme: &TableTheme,
    state: &mut TreeState,
) {
    painter.rect_filled(rect, CornerRadius::ZERO, theme.header_bg);
    // Проход 1 — подписи.
    for (slot, &c) in vis_cols.iter().enumerate() {
        let col = &cols[c];
        let x0 = col_xs[slot];
        let x1 = col_xs[slot + 1];
        let cy = rect.center().y;
        // Шрифт заголовка — всегда UI (кириллица в mono-колонке шла
        // fallback-глифами).
        let font = theme.font_ui.clone();
        let text_max_w = (widths[slot] - HEADER_PAD_X * 2.0).max(4.0);
        let (galley, _) = truncated_galley(painter, &col.name, font, theme.fg_dim, text_max_w);
        let tsize = galley.rect.size();
        let y_offset = galley.mesh_bounds.center().y;
        let text_pos = match col.align {
            Align::Left => Pos2::new(x0 + HEADER_PAD_X, cy - y_offset),
            Align::Right => Pos2::new(x1 - HEADER_PAD_X - tsize.x, cy - y_offset),
            Align::Center => Pos2::new((x0 + x1 - tsize.x) * 0.5, cy - y_offset),
        };
        painter.galley(text_pos, galley, theme.fg_dim);
        if slot + 1 < vis_cols.len() {
            painter.vline(x1, rect.y_range(), Stroke::new(1.0, theme.hair));
        }
        // Контекстное меню скрытия колонок — только если есть что скрывать.
        if cols.iter().any(|c| c.hideable) {
            let hdr_rect =
                Rect::from_min_max(Pos2::new(x0, rect.top()), Pos2::new(x1, rect.bottom()));
            let resp = ui.interact(hdr_rect, id.with(("hdr", c)), Sense::click());
            resp.context_menu(|ui| {
                ui.label(cfg.columns_menu_title);
                ui.separator();
                for (i, col) in cols.iter().enumerate() {
                    if !col.hideable {
                        continue;
                    }
                    let mut visible = !state.is_column_hidden(i);
                    if ui.checkbox(&mut visible, &col.name).changed() {
                        state.set_column_hidden(i, !visible);
                    }
                }
            });
        }
    }
    // Проход 2 — ресайз-хэндлы (после всех подписей → побеждают перекрытие).
    if cfg.resizable {
        for slot in 0..vis_cols.len().saturating_sub(1) {
            let c = vis_cols[slot];
            let col = &cols[c];
            let x1 = col_xs[slot + 1];
            let grab = Rect::from_min_max(
                Pos2::new(x1 - RESIZE_GRAB_W * 0.5, rect.top()),
                Pos2::new(x1 + RESIZE_GRAB_W * 0.5, rect.bottom()),
            );
            let grab_resp = ui.interact(grab, id.with(("hdr_res", c)), Sense::click_and_drag());
            if grab_resp.hovered() || grab_resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeColumn);
                painter.vline(x1, rect.y_range(), Stroke::new(1.0, theme.accent));
            }
            if grab_resp.dragged() {
                let dx = grab_resp.drag_delta().x;
                if dx.abs() > 0.0 {
                    let new_w = (widths[slot] + dx).max(col.min);
                    state.set_column_width(c, new_w);
                }
            }
        }
    }
}

fn draw_triangle(painter: &egui::Painter, center: Pos2, expanded: bool, color: Color32) {
    let r = 4.0;
    let points = if expanded {
        vec![
            Pos2::new(center.x - r, center.y - r * 0.4),
            Pos2::new(center.x + r, center.y - r * 0.4),
            Pos2::new(center.x, center.y + r * 0.7),
        ]
    } else {
        vec![
            Pos2::new(center.x - r * 0.4, center.y - r),
            Pos2::new(center.x - r * 0.4, center.y + r),
            Pos2::new(center.x + r * 0.7, center.y),
        ]
    };
    painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
}

// ─── Выделение / клавиатура ──────────────────────────────────────────

fn handle_click(
    state: &mut TreeState,
    mode: Selection,
    id: NodeId,
    modifiers: egui::Modifiers,
    flat: &[FlatRow],
    events: &mut TreeEvents,
) {
    match mode {
        Selection::None => {}
        Selection::Single => {
            let changed = !state.is_selected(id) || state.selection.len() != 1;
            state.select(id);
            if changed {
                events.selection_changed = true;
            }
        }
        Selection::Multi => {
            let changed = if modifiers.shift {
                let anchor = state.anchor.unwrap_or(id);
                state.range_select_via_flat(flat, anchor, id)
            } else if modifiers.command || modifiers.ctrl {
                state.toggle_selection(id)
            } else {
                let ch = !state.is_selected(id) || state.selection.len() != 1;
                state.select(id);
                ch
            };
            if changed {
                events.selection_changed = true;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_keys<T: TreeNode>(
    ui: &mut Ui,
    arena: &mut TreeArena<T>,
    cols: &[ColumnDef],
    cfg: &TreeConfig,
    state: &mut TreeState,
    flat: &[FlatRow],
    page_rows: usize,
    max_scroll_row: f32,
    events: &mut TreeEvents,
) {
    let n = flat.len();
    let shift = ui.input(|i| i.modifiers.shift);
    let mods = ui.input(|i| i.modifiers);
    let cur_idx = state
        .cursor
        .and_then(|c| flat.iter().position(|r| r.node == c));

    let move_to = |disp: usize, state: &mut TreeState, events: &mut TreeEvents| {
        let id = flat[disp].node;
        let changed = if shift {
            let anchor = state.anchor.unwrap_or(id);
            state.range_select_via_flat(flat, anchor, id)
        } else {
            let ch = !state.is_selected(id) || state.selection.len() != 1;
            state.select(id);
            ch
        };
        state.cursor = Some(id);
        if changed {
            events.selection_changed = true;
        }
        if (disp as f32) < state.scroll_row {
            state.scroll_row = (disp as f32).clamp(0.0, max_scroll_row);
        } else if (disp as f32) > state.scroll_row + page_rows as f32 - 1.0 {
            state.scroll_row =
                ((disp as f32) - (page_rows as f32 - 1.0)).clamp(0.0, max_scroll_row);
        }
    };

    if ui.input(|i| i.key_pressed(Key::ArrowDown)) && n > 0 {
        let next = cur_idx.map_or(0, |d| (d + 1).min(n - 1));
        move_to(next, state, events);
    }
    if ui.input(|i| i.key_pressed(Key::ArrowUp)) && n > 0 {
        let next = cur_idx.map_or(0, |d| d.saturating_sub(1));
        move_to(next, state, events);
    }
    if ui.input(|i| i.key_pressed(Key::PageDown)) && n > 0 {
        let next = cur_idx.map_or(0, |d| (d + page_rows).min(n - 1));
        move_to(next, state, events);
    }
    if ui.input(|i| i.key_pressed(Key::PageUp)) && n > 0 {
        let next = cur_idx.map_or(0, |d| d.saturating_sub(page_rows));
        move_to(next, state, events);
    }
    if ui.input(|i| i.key_pressed(Key::Home)) && n > 0 {
        move_to(0, state, events);
    }
    if ui.input(|i| i.key_pressed(Key::End)) && n > 0 {
        move_to(n - 1, state, events);
    }
    if ui.input(|i| i.key_pressed(Key::ArrowRight))
        && let Some(cur) = state.cursor
        && let Some(node) = arena.get(cur)
        && node.expandable()
        && !node.expanded()
    {
        let _ = arena.set_expanded(cur, true);
        events.toggled_expand = Some(cur);
    }
    if ui.input(|i| i.key_pressed(Key::ArrowLeft))
        && let Some(cur) = state.cursor
    {
        if let Some(node) = arena.get(cur) {
            if node.expanded() {
                let _ = arena.set_expanded(cur, false);
                events.toggled_expand = Some(cur);
            } else if let Some(parent) = node.parent() {
                state.select(parent);
                events.selection_changed = true;
            }
        }
    }
    if ui.input(|i| i.key_pressed(Key::Enter))
        && let Some(cur) = state.cursor
    {
        events.activated = Some(cur);
    }
    // F2 → редактирование первой редактируемой Text-ячейки узла-курсора.
    if cfg.text_editable
        && state.editing.is_none()
        && ui.input(|i| i.key_pressed(Key::F2))
        && let Some(cur) = state.cursor
    {
        for c in 0..cols.len() {
            if !state.is_column_hidden(c)
                && arena.get(cur).is_some_and(|n| {
                    matches!(n.data().cell_kind(c), CellKind::Text) && n.data().cell_editable(c)
                })
            {
                state.editing = Some((cur, c));
                state.edit_buf.clear();
                if let Some(n) = arena.get(cur) {
                    n.data().cell(c, &mut state.edit_buf);
                }
                state.edit_focus_pending = true;
                break;
            }
        }
    }
    if cfg.copy_to_clipboard
        && mods.command
        && ui.input(|i| i.key_pressed(Key::C))
        && !state.selection.is_empty()
    {
        copy_tsv(ui, arena, flat, cols, state);
    }
}

fn copy_tsv<T: TreeNode>(
    ui: &mut Ui,
    arena: &TreeArena<T>,
    flat: &[FlatRow],
    cols: &[ColumnDef],
    state: &TreeState,
) {
    let mut buf = String::with_capacity(96);
    let mut rows: Vec<Vec<String>> = Vec::new();
    for row in flat {
        if !state.is_selected(row.node) {
            continue;
        }
        let Some(n) = arena.get(row.node) else {
            continue;
        };
        let mut cells: Vec<String> = Vec::with_capacity(cols.len());
        for c in 0..cols.len() {
            buf.clear();
            n.data().cell(c, &mut buf);
            let indent = if c == 0 {
                "  ".repeat(row.depth as usize)
            } else {
                String::new()
            };
            cells.push(format!("{indent}{buf}"));
        }
        rows.push(cells);
    }
    let text = tsv::write_tsv(rows.iter().map(|r| r.iter().map(String::as_str)));
    ui.ctx().copy_text(text);
}

// ─── Скроллбар ────────────────────────────────────────────────────────

fn draw_scrollbar(
    ui: &mut Ui,
    id: Id,
    painter: &egui::Painter,
    rect: Rect,
    total: usize,
    rows_fitting: f32,
    theme: &TableTheme,
    state: &mut TreeState,
    max_scroll_row: f32,
) {
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        blend(theme.bg, Color32::from_black_alpha(30)),
    );
    if total == 0 || max_scroll_row <= 0.0 {
        return;
    }
    let track_h = rect.height();
    let thumb_ratio = (rows_fitting / total as f32).clamp(0.05, 1.0);
    let thumb_h = (track_h * thumb_ratio).max(24.0);
    let progress = state.scroll_row / max_scroll_row;
    let thumb_top = rect.top() + progress * (track_h - thumb_h);
    let hit_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 2.0, thumb_top),
        Pos2::new(rect.right() - 2.0, thumb_top + thumb_h),
    );
    let thumb_resp = ui.interact(hit_rect, id.with("tree_thumb"), Sense::click_and_drag());
    let focused = thumb_resp.hovered() || thumb_resp.dragged();
    let inset = if focused { 0.5 } else { 2.0 };
    let thumb_rect = Rect::from_min_max(
        Pos2::new(rect.left() + inset, thumb_top),
        Pos2::new(rect.right() - inset, thumb_top + thumb_h),
    );
    let color = if thumb_resp.dragged() {
        theme.accent
    } else if thumb_resp.hovered() {
        blend(theme.fg_dim, Color32::from_white_alpha(60))
    } else {
        theme.fg_dim
    };
    painter.rect_filled(thumb_rect, CornerRadius::same(3), color);
    if thumb_resp.dragged() {
        let dy = thumb_resp.drag_delta().y;
        let pixels_per_row = (track_h - thumb_h) / max_scroll_row.max(1.0);
        if pixels_per_row > 0.0 && dy.abs() > 0.0 {
            state.scroll_row = (state.scroll_row + dy / pixels_per_row).clamp(0.0, max_scroll_row);
        }
    }
}

// ─── Утилиты (те же, что в vtable; чтобы vtree был самодостаточен) ───

fn compute_widths(
    vis_cols: &[usize],
    cols: &[ColumnDef],
    state: &TreeState,
    avail_w: f32,
    theme: &TableTheme,
    ui: &Ui,
) -> Vec<f32> {
    let mut widths = vec![0.0_f32; vis_cols.len()];
    let mut fixed_sum = 0.0_f32;
    let mut stretch_total = 0.0_f32;
    let mut stretch_slots: Vec<usize> = Vec::new();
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
                let g = ui
                    .painter()
                    .layout_no_wrap(col.name.clone(), font.clone(), Color32::WHITE);
                let w = (g.rect.width() + CELL_PAD_X * 2.0 + 12.0).max(col.min);
                widths[slot] = w;
                fixed_sum += w;
            }
            Sizing::Chars(n) => {
                let g = ui.painter().layout_no_wrap(
                    "0".to_owned(),
                    theme.font_mono.clone(),
                    Color32::WHITE,
                );
                let arrow = if col.sortable { 12.0 } else { 0.0 };
                let w = (g.rect.width() * f32::from(n) + CELL_PAD_X * 2.0 + arrow).max(col.min);
                widths[slot] = w;
                fixed_sum += w;
            }
            Sizing::Stretch(weight) => {
                stretch_total += weight.max(0.0);
                stretch_slots.push(slot);
            }
        }
    }
    let remain = (avail_w - fixed_sum).max(0.0);
    if stretch_total > 0.0 {
        for &slot in &stretch_slots {
            let c = vis_cols[slot];
            let Sizing::Stretch(weight) = cols[c].sizing else {
                unreachable!()
            };
            widths[slot] = (remain * weight.max(0.0) / stretch_total).max(cols[c].min);
        }
    } else if !stretch_slots.is_empty() {
        let share = remain / stretch_slots.len() as f32;
        for &slot in &stretch_slots {
            let c = vis_cols[slot];
            widths[slot] = share.max(cols[c].min);
        }
    }
    widths
}

fn accumulate_xs(left: f32, widths: &[f32]) -> Vec<f32> {
    let mut xs = Vec::with_capacity(widths.len() + 1);
    xs.push(left);
    let mut acc = left;
    for &w in widths {
        acc += w;
        xs.push(acc);
    }
    xs
}

fn truncated_galley(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
) -> (Arc<egui::epaint::Galley>, bool) {
    let full = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    if full.rect.width() <= max_w || text.is_empty() {
        return (full, false);
    }
    let bounds: Vec<usize> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .collect();
    let mut lo = 0usize;
    let mut hi = bounds.len().saturating_sub(1);
    let mut best_galley: Option<Arc<egui::epaint::Galley>> = None;
    let mut buf = String::with_capacity(text.len() + 3);
    while lo <= hi {
        let mid = (lo + hi) / 2;
        buf.clear();
        buf.push_str(&text[..bounds[mid]]);
        buf.push('…');
        let g = painter.layout_no_wrap(buf.clone(), font.clone(), color);
        if g.rect.width() <= max_w {
            best_galley = Some(g);
            lo = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    if let Some(g) = best_galley {
        return (g, true);
    }
    buf.clear();
    buf.push('…');
    let g = painter.layout_no_wrap(buf, font, color);
    (g, true)
}

/// Нарисовать текст ячейки. Возвращает `true`, если обрезан — вызывающий
/// использует это для tooltip'а вместо повторной раскладки. Аналог из
/// `egui-vtable::draw_text_cell`.
fn draw_text_cell(
    painter: &egui::Painter,
    text: &str,
    x0: f32,
    x1: f32,
    cy: f32,
    align: Align,
    font: FontId,
    color: Color32,
) -> bool {
    let text_max_w = (x1 - x0).max(4.0);
    let (galley, truncated) = truncated_galley(painter, text, font, color, text_max_w);
    let tsize = galley.rect.size();
    let y_offset = galley.mesh_bounds.center().y;
    let text_pos = match align {
        Align::Left => Pos2::new(x0, cy - y_offset),
        Align::Right => Pos2::new(x1 - tsize.x, cy - y_offset),
        Align::Center => Pos2::new((x0 + x1 - tsize.x) * 0.5, cy - y_offset),
    };
    painter.galley(text_pos, galley, color);
    truncated
}

fn draw_button(
    painter: &egui::Painter,
    rect: Rect,
    label: &str,
    resp: &Response,
    theme: &TableTheme,
    font: FontId,
    text_color: Color32,
) {
    let pressed = resp.is_pointer_button_down_on();
    let base = blend(theme.bg, Color32::from_white_alpha(28));
    let bg = if pressed {
        blend(theme.accent, Color32::from_black_alpha(60))
    } else if resp.hovered() {
        theme.accent
    } else {
        base
    };
    painter.rect_filled(rect, CornerRadius::same(4), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, blend(bg, Color32::from_black_alpha(40))),
        StrokeKind::Inside,
    );
    let g = painter.layout_no_wrap(label.to_owned(), font, text_color);
    let gy_c = g.mesh_bounds.center().y;
    let gw = g.rect.width();
    painter.galley(
        Pos2::new(rect.center().x - gw * 0.5, rect.center().y - gy_c),
        g,
        text_color,
    );
}
