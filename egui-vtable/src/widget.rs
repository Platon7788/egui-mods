//! Реализация [`virtual_table`] — рендер + ввод за один проход.
//!
//! Разбиение на этапы — сверху вниз в теле функции, чтобы читалось как
//! алгоритм, а не как ORM: (1) кэш индекса, (2) геометрия, (3) ширины,
//! (4) вход прокрутки, (5) фокус, (6) заголовок, (7) видимые строки,
//! (8) скроллбар, (9) сетка/рамка, (10) клавиатура, (11) Ctrl+C.
//!
//! Индексы во всех событиях наружу — **в исходном `rows`**, а не в
//! отсортированном/отфильтрованном порядке.

use crate::api::{
    Align, CellKind, ColumnDef, RowStyle, Selection, TableConfig, TableEvents, TableRow,
    TableRowCtx, TableTheme,
};
use crate::layout::{CELL_PAD_X, SORT_ARROW_W, accumulate_xs, compute_widths};
use crate::paint::{self, blend, checkbox_center, draw_checkbox};
use crate::state::TableState;
use egui::{
    Color32, CornerRadius, FontId, Id, Key, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2, epaint::Galley,
};
use egui_mods_core::{tsv, visible_rows};
use std::sync::Arc;

/// Ширина полосы прокрутки (правая полоска, не поверх текста).
pub const SCROLLBAR_W: f32 = 10.0;
/// Ширина «горячей» зоны разделителя колонок для ресайза.
const RESIZE_GRAB_W: f32 = 7.0;
/// Отступ текста в заголовке слева/справа.
pub const HEADER_PAD_X: f32 = 6.0;

/// Отрисовать виджет и обработать ввод. Возвращает события за кадр.
///
/// Смысл всех аргументов — см. §4.1 плана `docs/PORTING-PLAN.md`.
///
/// # Панические ситуации
///
/// Не паникует. Пустой массив строк, пустые колонки, нулевые размеры — все
/// покрыты тестами §4.3 (пункты 1, 9).
pub fn virtual_table<R: TableRow>(
    ui: &mut Ui,
    id: Id,
    rows: &[R],
    rows_version: u64,
    cols: &[ColumnDef],
    cfg: &TableConfig,
    theme: &TableTheme,
    state: &mut TableState,
) -> TableEvents {
    virtual_table_with(ui, id, rows, &(), rows_version, cols, cfg, theme, state)
}

/// То же, что [`virtual_table`], но строки реализуют [`TableRowCtx<C>`] и
/// получают `ctx` в каждый метод — разрядность образа, локаль и прочие
/// per-table данные не надо хранить в каждой строке.
#[allow(clippy::too_many_arguments)]
pub fn virtual_table_with<C: ?Sized, R: TableRowCtx<C>>(
    ui: &mut Ui,
    id: Id,
    rows: &[R],
    ctx: &C,
    rows_version: u64,
    cols: &[ColumnDef],
    cfg: &TableConfig,
    theme: &TableTheme,
    state: &mut TableState,
) -> TableEvents {
    let mut events = TableEvents::default();

    // Sanity: `cfg.row_h` — публичное поле. `0`/NaN превращают
    // `body_h / row_h = inf/NaN`; `inf as usize = usize::MAX`, keyboard-nav
    // получает `usize::MAX` шаг и переполняется; `NaN` заражает
    // `scroll_row` навсегда.
    let row_h = if cfg.row_h.is_finite() {
        cfg.row_h.max(1.0)
    } else {
        20.0
    };
    if !state.scroll_row.is_finite() {
        state.scroll_row = 0.0;
    }
    // Обрезаем stale cursor: F2 на источнике, из которого потребитель
    // удалил строки без bump `rows_version`, паниковал бы на `rows[cur]`.
    if let Some(c) = state.cursor
        && c >= rows.len()
    {
        state.cursor = None;
    }

    // ── (0) Резервирование площади под весь виджет. ─────────────────────
    let outer_size = ui
        .available_size_before_wrap()
        .max(Vec2::new(60.0, row_h.max(20.0)));
    let (_, outer_rect) = ui.allocate_space(outer_size);
    if outer_rect.width() < 2.0 || outer_rect.height() < 2.0 {
        return events; // площади фактически нет — рисовать нечего.
    }
    // Interact под НАШИМ `id`, а не auto-id от allocate: фокус просится на
    // `id`, а egui снимает фокус с виджета, чей id не был использован в
    // кадре — иначе клавиатура работает только на одну клавишу после
    // клика.
    // Ответ не нужен — важна регистрация `id` в кадре.
    let _base_resp = ui.interact(outer_rect, id, Sense::click_and_drag());
    let painter = ui.painter_at(outer_rect);
    painter.rect_filled(outer_rect, CornerRadius::ZERO, theme.bg);

    // ── (1a) Смена версии строк: перенос выделения/курсора по ключам
    //        (`TableRow::key`), если строки их дают.
    if state.seen_version != Some(rows_version) {
        if state.seen_version.is_some()
            && (!state.sel_keys.is_empty() || state.cursor_key.is_some())
        {
            remap_by_keys(rows, ctx, state);
            events.selection_changed = true;
        }
        state.seen_version = Some(rows_version);
    }

    // ── (1) Кэш индекса `display -> source`. ────────────────────────────
    let sort_external = state
        .sort
        .is_some_and(|(c, _)| cols.get(c).is_some_and(|d| d.sort_external));
    let view: Vec<usize> = state
        .index
        .ensure(
            rows,
            ctx,
            rows_version,
            &state.filter,
            state.sort,
            sort_external,
        )
        .to_vec();
    let n = view.len();
    events.shown = n;

    // Отбраковать выделения, вышедшие за границу (если строк стало меньше).
    if state.selection.retain_below(rows.len()) {
        events.selection_changed = true;
    }

    // ── (2) Геометрия. Заголовок сверху, полоса прокрутки справа. ───────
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

    // ── (3) Видимые колонки и их ширины. ────────────────────────────────
    let vis_cols: Vec<usize> = (0..cols.len())
        .filter(|&c| !state.is_column_hidden(c))
        .collect();
    let widths = compute_widths(&vis_cols, cols, state, inner_w, theme, ui);
    let col_xs = accumulate_xs(outer_rect.left(), &widths);

    // ── (4) Отложенный scroll_to. ───────────────────────────────────────
    if let Some(target) = state.scroll_to.take() {
        if let Some(pos) = view.iter().position(|&i| i == target) {
            let rows_fitting = (body_h / row_h).floor().max(1.0);
            // Целая строка — иначе текст на дробных пикселях мылится.
            state.scroll_row = ((pos as f32) - (rows_fitting / 2.0).floor()).max(0.0);
        }
    }

    // ── (5) Прокрутка колесом. Ограничение диапазона. ───────────────────
    let body_hovered = ui.rect_contains_pointer(body_rect);
    if body_hovered {
        let dy = ui.input(|i| i.smooth_scroll_delta.y);
        if dy.abs() > 0.0 {
            state.scroll_row -= dy / row_h;
        }
    }
    let rows_fitting = (body_h / row_h).floor().max(0.0);
    let max_scroll_row = (n as f32 - rows_fitting).max(0.0);

    // Auto-scroll follow-newest: если пользователь на прошлом кадре был на
    // дне и число строк выросло (streaming append), догоняем.
    // Отменяется как только он прокрутит вверх (см. запись at_bottom ниже).
    if cfg.auto_scroll_on_append && state.at_bottom && n > state.last_row_count {
        state.scroll_row = max_scroll_row;
    }
    state.scroll_row = state.scroll_row.clamp(0.0, max_scroll_row);

    // Snap: колесо накапливается дробно в `scroll_row`, рисуем по целой
    // строке — строки на целых пикселях, текст не мылится (IDA-подобно).
    let draw_row = if cfg.snap_scroll {
        state.scroll_row.round()
    } else {
        state.scroll_row
    };
    let scroll_y = draw_row * row_h;
    let range = visible_rows(scroll_y, body_h, row_h, n);

    // Отметить, был ли пользователь на дне В КОНЦЕ этого кадра —
    // для использования следующим кадром. Порог 0.5 строки, чтобы
    // микро-jitter не выключал follow-режим.
    state.at_bottom = state.scroll_row >= max_scroll_row - 0.5;
    state.last_row_count = n;

    // ── (6) Фокус: клик по outer забирает фокус на этот id. ─────────────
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

    // ── (7) Заголовок. ──────────────────────────────────────────────────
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
            &mut events,
        );
    }

    // ── (8) Видимые строки. ─────────────────────────────────────────────
    draw_body(
        ui,
        id,
        &painter,
        body_rect,
        &view,
        rows,
        ctx,
        &vis_cols,
        &widths[..],
        &col_xs,
        cols,
        cfg,
        theme,
        state,
        range.first,
        range.last,
        scroll_y,
        &mut events,
    );

    // ── (9) Сетка + рамка. Передаём scroll_y — иначе горизонтальные линии
    //       стоят статично, а строки уплывают на дробные пиксели, и текст
    //       заезжает на линию.
    draw_grid(
        &painter,
        body_rect,
        &col_xs,
        cfg,
        theme,
        range.last - range.first,
        scroll_y,
    );
    if cfg.borders.outer {
        painter.rect_stroke(
            outer_rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, theme.hair),
            StrokeKind::Inside,
        );
        // Линия под заголовком — заметнее общего hair.
        if cfg.header {
            let y = header_rect.bottom();
            painter.hline(outer_rect.x_range(), y, Stroke::new(1.0, theme.hair));
        }
    }

    // ── (10) Скроллбар (по правой полоске). ─────────────────────────────
    if bar_w > 0.0 {
        draw_scrollbar(
            ui,
            id,
            &painter,
            scroll_rect,
            n,
            rows_fitting,
            row_h,
            theme,
            state,
            max_scroll_row,
        );
    }

    // ── (11) Клавиатура. Гейт через флаг `keyboard_nav`.
    if has_focus && n > 0 && cfg.keyboard_nav {
        handle_keyboard(
            ui,
            &view,
            rows,
            ctx,
            cols,
            cfg,
            state,
            rows_fitting.max(1.0) as usize,
            n,
            max_scroll_row,
            &mut events,
        );
    }
    // Ctrl+A / Ctrl+C доступны независимо от `keyboard_nav`: у них
    // свои флаги (`Selection::Multi` для A, `copy_to_clipboard` для C).
    // Иначе выключение навигации молча ломало копирование.
    if has_focus && n > 0 {
        let mods = ui.input(|i| i.modifiers);
        if cfg.selection == Selection::Multi && mods.command && ui.input(|i| i.key_pressed(Key::A))
        {
            state.selection.replace(view.iter().copied());
            events.selection_changed = true;
        }
        if cfg.copy_to_clipboard
            && mods.command
            && ui.input(|i| i.key_pressed(Key::C))
            && !state.selection.is_empty()
        {
            copy_selection_tsv(ui, &view, rows, ctx, cols, state);
        }
    }

    // ── (12) Снимок ключей выделения — для переноса при смене версии.
    if state.sel_keys_gen != Some(state.selection.generation()) {
        state.sel_keys_gen = Some(state.selection.generation());
        state.sel_keys.clear();
        for i in state.selection.iter() {
            if let Some(k) = rows.get(i).and_then(|r| r.key(ctx)) {
                state.sel_keys.push(k);
            }
        }
    }
    state.cursor_key = state
        .cursor
        .and_then(|i| rows.get(i))
        .and_then(|r| r.key(ctx));

    events
}

/// Перенести выделение/курсор по ключам строк после смены `rows_version`:
/// один проход по строкам строит `key → index`.
fn remap_by_keys<C: ?Sized, R: TableRowCtx<C>>(rows: &[R], ctx: &C, state: &mut TableState) {
    let mut map: std::collections::HashMap<u64, usize, foldhash::fast::RandomState> =
        std::collections::HashMap::with_capacity_and_hasher(
            rows.len(),
            foldhash::fast::RandomState::default(),
        );
    for (i, r) in rows.iter().enumerate() {
        if let Some(k) = r.key(ctx) {
            map.entry(k).or_insert(i);
        }
    }
    let keys = std::mem::take(&mut state.sel_keys);
    state
        .selection
        .replace(keys.iter().filter_map(|k| map.get(k).copied()));
    state.sel_keys = keys;
    state.cursor = state.cursor_key.and_then(|k| map.get(&k).copied());
    if let Some(c) = state.cursor {
        state.selection.set_anchor(Some(c));
    }
}

// ─── Заголовок ──────────────────────────────────────────────────────────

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
    cfg: &TableConfig,
    theme: &TableTheme,
    state: &mut TableState,
    events: &mut TableEvents,
) {
    painter.rect_filled(rect, CornerRadius::ZERO, theme.header_bg);

    // Считаем один раз до цикла — раньше это `iter().any()` вертелось
    // O(cols²)/кадр только для решения, регистрировать ли меню.
    let any_hideable = cols.iter().any(|c| c.hideable);

    // ─── Проход 1: клики + отрисовка. `click_rect` берёт всю ширину
    //     колонки — метка «садится» ровно в свои границы; grab-хэндлы
    //     регистрируются во втором проходе (побеждают перекрытие). ────
    for (slot, &c) in vis_cols.iter().enumerate() {
        let col = &cols[c];
        let x0 = col_xs[slot];
        let x1 = col_xs[slot + 1];
        let cy = rect.center().y;

        let click_rect =
            Rect::from_min_max(Pos2::new(x0, rect.top()), Pos2::new(x1, rect.bottom()));
        let click_id = id.with(("hdr", c));
        let click_resp = ui.interact(click_rect, click_id, Sense::click());
        if click_resp.clicked() && col.sortable {
            state.sort = Some(match state.sort {
                Some((cc, asc)) if cc == c => (c, !asc),
                _ => (c, true),
            });
            events.sort_changed = true;
        }
        // Меню скрытия — только когда есть что скрывать.
        if any_hideable {
            click_resp.context_menu(|ui| header_context_menu(ui, cols, cfg, state));
        }

        // Текст заголовка. Считаем top-left напрямую (как в теле):
        // `Align2::pos_in_rect` в предыдущей версии применяли к rect с
        // центром в якорной точке — это давало смещение на пол-размера.
        // Шрифт заголовка — всегда UI: mono-колонка с кириллической
        // подписью иначе шла fallback-глифами.
        let text_color = theme.fg_dim;
        let font = theme.font_ui.clone();
        let arrow_w = SORT_ARROW_W;
        let text_max_w = (widths[slot] - HEADER_PAD_X * 2.0 - arrow_w).max(4.0);
        let (galley, _trunc) =
            truncated_galley(painter, &col.name, font.clone(), text_color, text_max_w);
        let tsize = galley.rect.size();
        let y_offset = galley.mesh_bounds.center().y;
        let text_pos = match col.align {
            Align::Left => Pos2::new(x0 + HEADER_PAD_X, cy - y_offset),
            Align::Right => Pos2::new(x1 - HEADER_PAD_X - arrow_w - tsize.x, cy - y_offset),
            Align::Center => Pos2::new((x0 + x1 - tsize.x) * 0.5, cy - y_offset),
        };
        painter.galley(text_pos, galley, text_color);

        if let Some((sc, asc)) = state.sort
            && sc == c
        {
            let ax = x1 - HEADER_PAD_X - arrow_w * 0.5;
            draw_sort_arrow(painter, Pos2::new(ax, cy), asc, theme.accent);
        }

        if slot + 1 < vis_cols.len() {
            painter.vline(x1, rect.y_range(), Stroke::new(1.0, theme.hair));
        }
    }

    // ─── Проход 2: ресайз-хэндлы. Регистрируем ПОСЛЕ всех кликов —
    //     позднее зарегистрированный `interact` побеждает при наведении
    //     на общую точку, поэтому drag не «съедает» сортировка. ────────
    if cfg.resizable {
        for slot in 0..vis_cols.len().saturating_sub(1) {
            let c = vis_cols[slot];
            let col = &cols[c];
            let x1 = col_xs[slot + 1];
            let grab = Rect::from_min_max(
                Pos2::new(x1 - RESIZE_GRAB_W * 0.5, rect.top()),
                Pos2::new(x1 + RESIZE_GRAB_W * 0.5, rect.bottom()),
            );
            let grab_id = id.with(("resize", c));
            let grab_resp = ui.interact(grab, grab_id, Sense::click_and_drag());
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

fn header_context_menu(ui: &mut Ui, cols: &[ColumnDef], cfg: &TableConfig, state: &mut TableState) {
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
}

fn draw_sort_arrow(painter: &egui::Painter, center: Pos2, asc: bool, color: Color32) {
    // Треугольник со стороной ~8 px.
    let h = 4.0;
    let w = 4.0;
    let points = if asc {
        vec![
            Pos2::new(center.x - w, center.y + h * 0.5),
            Pos2::new(center.x + w, center.y + h * 0.5),
            Pos2::new(center.x, center.y - h * 0.5),
        ]
    } else {
        vec![
            Pos2::new(center.x - w, center.y - h * 0.5),
            Pos2::new(center.x + w, center.y - h * 0.5),
            Pos2::new(center.x, center.y + h * 0.5),
        ]
    };
    painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
}

// ─── Тело таблицы ──────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
fn draw_body<C: ?Sized, R: TableRowCtx<C>>(
    ui: &mut Ui,
    id: Id,
    painter: &egui::Painter,
    rect: Rect,
    view: &[usize],
    rows: &[R],
    ctx: &C,
    vis_cols: &[usize],
    _widths: &[f32],
    col_xs: &[f32],
    cols: &[ColumnDef],
    cfg: &TableConfig,
    theme: &TableTheme,
    state: &mut TableState,
    first: usize,
    last: usize,
    scroll_y: f32,
    events: &mut TableEvents,
) {
    // Санитизировано в `virtual_table_with`, но эта функция публично
    // недостижима — доверять параметру безопасно.
    let row_h = cfg.row_h.max(1.0);
    let mut cell_buf = String::with_capacity(96);
    let hover_pos = ui
        .rect_contains_pointer(rect)
        .then(|| ui.input(|i| i.pointer.hover_pos()))
        .flatten();
    let modifiers = ui.input(|i| i.modifiers);
    // Ключевой фикс: клиппер тела. Общий `painter` привязан к outer_rect —
    // при плавном скролле верхняя часть первой строки уползает под шапку
    // и затирает её. Здесь ограничиваем зону вывода прямоугольником body.
    let body_painter = painter.with_clip_rect(rect);

    for display_i in first..last {
        let Some(&src_i) = view.get(display_i) else {
            continue;
        };
        let y0 = rect.top() + display_i as f32 * row_h - scroll_y;
        let y1 = y0 + row_h;
        let row_rect = Rect::from_min_max(Pos2::new(rect.left(), y0), Pos2::new(rect.right(), y1));
        if y1 <= rect.top() || y0 >= rect.bottom() {
            continue;
        }

        let row_style = rows[src_i].row_style(ctx).unwrap_or(RowStyle::default());
        let base_bg = row_bg_for(display_i, row_style.bg, cfg, theme);

        let row_id = id.with(("row", src_i));
        let row_resp: Response = ui.interact(row_rect, row_id, Sense::click_and_drag());
        let is_selected = state.is_selected(src_i);
        let is_hover = hover_pos.is_some_and(|p| row_rect.contains(p));

        // Слои фона: сначала базовый (row_bg / row_style), затем hover, затем
        // selection — так seleection остаётся полупрозрачным «поверх», а не
        // подменяет hover.
        if base_bg != Color32::TRANSPARENT {
            body_painter.rect_filled(row_rect, CornerRadius::ZERO, base_bg);
        }
        if is_hover && cfg.hover && !is_selected {
            body_painter.rect_filled(row_rect, CornerRadius::ZERO, theme.hover);
        }
        if is_selected {
            body_painter.rect_filled(row_rect, CornerRadius::ZERO, theme.selection);
        }

        if row_resp.clicked() {
            handle_row_click(state, cfg.selection, src_i, modifiers, events);
            events.clicked = Some(src_i);
        }
        if row_resp.double_clicked() {
            events.double_clicked = Some(src_i);
            // Инлайн-редактирование: если включён `text_editable` и по X-координате
            // клика найдена редактируемая Text-ячейка — переводим в edit-mode.
            if cfg.text_editable
                && state.editing.is_none()
                && let Some(p) = row_resp.interact_pointer_pos()
            {
                for (slot2, &c2) in vis_cols.iter().enumerate() {
                    let cx0 = col_xs[slot2];
                    let cx1 = col_xs[slot2 + 1];
                    if p.x >= cx0 && p.x < cx1 {
                        if matches!(rows[src_i].cell_kind(ctx, c2), CellKind::Text)
                            && rows[src_i].cell_editable(ctx, c2)
                        {
                            state.editing = Some((src_i, c2));
                            state.edit_buf.clear();
                            rows[src_i].cell(ctx, c2, &mut state.edit_buf);
                            state.edit_focus_pending = true;
                        }
                        break;
                    }
                }
            }
        }
        if row_resp.secondary_clicked()
            && let Some(p) = row_resp.interact_pointer_pos()
        {
            events.context = Some((src_i, p));
            if !is_selected && cfg.selection != Selection::None {
                state.selection.single(src_i);
                state.cursor = Some(src_i);
                events.selection_changed = true;
            }
        }

        let fg_row = row_style.fg.unwrap_or(theme.fg);
        let fg = if row_style.weak {
            blend(fg_row, theme.fg_dim)
        } else {
            fg_row
        };
        let cy = (y0 + y1) * 0.5;
        for (slot, &c) in vis_cols.iter().enumerate() {
            let col = &cols[c];
            let x0 = col_xs[slot];
            let x1 = col_xs[slot + 1];
            let cell_style = rows[src_i].cell_style(ctx, c).unwrap_or_default();
            let cell_rect_full = Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1));
            // Ячейка под мышью: событие наружу + подсказка строки.
            if is_hover && hover_pos.is_some_and(|p| cell_rect_full.contains(p)) {
                events.hovered = Some((src_i, c));
                if let Some(text) = rows[src_i].hover_text(ctx, c) {
                    let r = ui.interact(cell_rect_full, id.with(("hov", src_i, c)), Sense::hover());
                    r.on_hover_text(text);
                }
            }
            if let Some(cbg) = cell_style.bg {
                let cell_rect = Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1));
                body_painter.rect_filled(cell_rect, CornerRadius::ZERO, cbg);
            }
            let cell_fg = cell_style.fg.unwrap_or(fg);

            cell_buf.clear();
            rows[src_i].cell(ctx, c, &mut cell_buf);
            let kind = rows[src_i].cell_kind(ctx, c);
            let font = if col.mono {
                theme.font_mono.clone()
            } else {
                theme.font_ui.clone()
            };

            match kind {
                CellKind::Text => {
                    let editing_here = state.editing == Some((src_i, c));
                    if editing_here {
                        // Инлайн-редактор: TextEdit в клетке. Enter коммитит
                        // (событие + очистка state), Esc/blur — отменяют.
                        let cell_rect = Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1));
                        body_painter.rect_filled(
                            cell_rect.shrink(1.0),
                            CornerRadius::same(2),
                            theme.bg,
                        );
                        let te_rect = Rect::from_min_max(
                            Pos2::new(x0 + 2.0, y0 + 1.0),
                            Pos2::new(x1 - 2.0, y1 - 1.0),
                        );
                        let edit_id = id.with(("edit", src_i, c));
                        let te = egui::TextEdit::singleline(&mut state.edit_buf)
                            .id(edit_id)
                            .frame(egui::Frame::NONE)
                            .desired_width(x1 - x0 - 4.0)
                            .font(font.clone())
                            .text_color(cell_fg);
                        let resp = ui.put(te_rect, te);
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
                            events.cell_edit_committed = Some((src_i, c, new_val));
                            state.editing = None;
                        } else if escape || resp.lost_focus() {
                            state.editing = None;
                            state.edit_buf.clear();
                        }
                    } else {
                        // Иконка занимает место слева; `draw_text_cell` сам
                        // добавит `CELL_PAD_X`, поэтому сдвигаем именно x0.
                        let icon_adv = match rows[src_i].cell_texture(ctx, c) {
                            Some(tid) => paint::draw_leading_texture(
                                &body_painter,
                                tid,
                                x0 + CELL_PAD_X,
                                x1 - CELL_PAD_X,
                                cy,
                                row_h,
                            ),
                            None => 0.0,
                        };
                        let truncated = draw_text_cell(
                            &body_painter,
                            &cell_buf,
                            x0 + icon_adv,
                            x1,
                            cy,
                            col.align,
                            font,
                            cell_fg,
                        );
                        // Tooltip для обрезанной ячейки — только при hover
                        // и реальной обрезке; флаг `truncated` возвращается
                        // из `draw_text_cell`, повторной раскладки нет.
                        if is_hover && truncated && !cell_buf.is_empty() {
                            let cell_rect =
                                Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1));
                            if hover_pos.is_some_and(|p| cell_rect.contains(p)) {
                                let text_full = cell_buf.clone();
                                let cell_resp = ui.interact(
                                    cell_rect,
                                    id.with(("cell", src_i, c)),
                                    Sense::hover(),
                                );
                                cell_resp.on_hover_text(text_full);
                            }
                        }
                    }
                }
                CellKind::Icon => {
                    if let Some(tid) = rows[src_i].cell_texture(ctx, c) {
                        paint::draw_icon_texture(
                            &body_painter,
                            tid,
                            x0 + CELL_PAD_X,
                            x1 - CELL_PAD_X,
                            cy,
                            row_h,
                            col.align,
                        );
                    } else {
                        // Иконка — единичный глиф, центрируется по mesh_bounds,
                        // а не по bounding box: без этого одиночный «τ» / «ƒ»
                        // визуально уползает вверх ячейки.
                        let g =
                            body_painter.layout_no_wrap(cell_buf.clone(), font.clone(), cell_fg);
                        let gw = g.rect.width();
                        let gy_c = g.mesh_bounds.center().y;
                        let ax = match col.align {
                            Align::Left => x0 + CELL_PAD_X,
                            Align::Right => x1 - CELL_PAD_X - gw,
                            Align::Center => (x0 + x1 - gw) * 0.5,
                        };
                        body_painter.galley(Pos2::new(ax, cy - gy_c), g, cell_fg);
                    }
                }
                CellKind::Arrow(dir) => {
                    let size = paint::arrow_size(row_h);
                    let center = paint::arrow_center(x0, x1, cy, size, col.align);
                    paint::draw_arrow(&body_painter, center, dir, cell_fg, size);
                }
                CellKind::Checkbox(checked) => {
                    // 14 px — компактный дефолт, оставляет 3 px паддинга в
                    // строке 20 px и визуально не «плитой» на фоне ячейки.
                    let size = 14.0_f32.min(row_h - 2.0);
                    let box_center = checkbox_center(x0, x1, cy, size, col.align);
                    let box_rect = Rect::from_center_size(box_center, Vec2::splat(size));
                    let cell_resp = ui.interact(
                        box_rect.expand(3.0),
                        id.with(("chk", src_i, c)),
                        Sense::click(),
                    );
                    draw_checkbox(&body_painter, box_rect, checked, cell_resp.hovered(), theme);
                    if cell_resp.clicked() {
                        events.checkbox_toggled = Some((src_i, c));
                        events.cell_clicked = Some((src_i, c));
                    }
                }
                CellKind::Button => {
                    // 14 px — стандарт (совпадает с checkbox); ограничиваем
                    // сверху высотой строки.
                    let btn_h = 14.0_f32.min(row_h - 2.0);
                    let (btn_rect, btn_resp) = button_rect_and_resp(
                        ui,
                        &body_painter,
                        &cell_buf,
                        x0,
                        x1,
                        cy,
                        btn_h,
                        col.align,
                        &font,
                        cell_fg,
                        id.with(("btn", src_i, c)),
                    );
                    draw_button(
                        &body_painter,
                        btn_rect,
                        &cell_buf,
                        &btn_resp,
                        theme,
                        font,
                        cell_fg,
                    );
                    if btn_resp.clicked() {
                        events.cell_clicked = Some((src_i, c));
                    }
                }
                CellKind::Badge {
                    fg,
                    bg,
                    corner_radius,
                } => {
                    // Badge — «pill» со статусом. Ширина по тексту (hug), в
                    // отличие от Button, у которого есть минимум 24 px:
                    // короткие метки `OK`/`ERR`/`WARN` должны прижиматься к
                    // тексту, а не «плавать» в увеличенной пилюле.
                    // Высота — как у Button/Checkbox (14 px), клампится под
                    // row_h. Некликабельный.
                    paint::draw_badge(
                        &body_painter,
                        &cell_buf,
                        x0 + CELL_PAD_X,
                        x1 - CELL_PAD_X,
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
}

// ─── Хелперы отрисовки CellKind ─────────────────────────────────────────

/// Нарисовать текст ячейки. Возвращает `true`, если текст был обрезан —
/// вызывающий использует это, чтобы решить, показывать ли tooltip. Без
/// возврата вызывающий раньше вторично звал `truncated_galley` только
/// ради флага — двойная раскладка и двойная аллокация галлеи на кадр.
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
    let text_max_w = (x1 - x0 - CELL_PAD_X * 2.0).max(4.0);
    let (galley, truncated) = truncated_galley(painter, text, font, color, text_max_w);
    let tsize = galley.rect.size();
    // Вертикаль — по mesh_bounds центру видимых глифов, а не по bounding box
    // с leading/descender: иначе cap-only текст («27923», «Type») зрительно
    // «уползает» к верхнему краю ячейки.
    let y_offset = galley.mesh_bounds.center().y;
    let text_pos = match align {
        Align::Left => Pos2::new(x0 + CELL_PAD_X, cy - y_offset),
        Align::Right => Pos2::new(x1 - CELL_PAD_X - tsize.x, cy - y_offset),
        Align::Center => Pos2::new((x0 + x1 - tsize.x) * 0.5, cy - y_offset),
    };
    painter.galley(text_pos, galley, color);
    truncated
}

#[allow(clippy::too_many_arguments)]
fn button_rect_and_resp(
    ui: &mut Ui,
    painter: &egui::Painter,
    label: &str,
    x0: f32,
    x1: f32,
    cy: f32,
    btn_h: f32,
    align: Align,
    font: &FontId,
    color: Color32,
    id: Id,
) -> (Rect, Response) {
    let text_size = painter
        .layout_no_wrap(label.to_owned(), font.clone(), color)
        .rect
        .size();
    let cell_w = (x1 - x0 - CELL_PAD_X * 2.0).max(0.0);
    let btn_w = (text_size.x + 16.0).min(cell_w).max(24.0);
    let bx0 = match align {
        Align::Left => x0 + CELL_PAD_X,
        Align::Right => x1 - CELL_PAD_X - btn_w,
        Align::Center => (x0 + x1 - btn_w) * 0.5,
    };
    let rect = Rect::from_min_size(Pos2::new(bx0, cy - btn_h * 0.5), Vec2::new(btn_w, btn_h));
    let resp = ui.interact(rect, id, Sense::click());
    (rect, resp)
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
    // Текст — вертикально по mesh_bounds, чтобы cap-only «Open» стоял
    // ровно по центру кнопки, а не над ним.
    let g = painter.layout_no_wrap(label.to_owned(), font, text_color);
    let gy_c = g.mesh_bounds.center().y;
    let gw = g.rect.width();
    painter.galley(
        Pos2::new(rect.center().x - gw * 0.5, rect.center().y - gy_c),
        g,
        text_color,
    );
}

fn handle_row_click(
    state: &mut TableState,
    mode: Selection,
    src_i: usize,
    modifiers: egui::Modifiers,
    events: &mut TableEvents,
) {
    match mode {
        Selection::None => {}
        Selection::Single => {
            if state.selection.single(src_i) {
                events.selection_changed = true;
            }
            state.cursor = Some(src_i);
        }
        Selection::Multi => {
            let changed = if modifiers.shift {
                state.selection.range_to(src_i)
            } else if modifiers.command || modifiers.ctrl {
                state.selection.toggle(src_i)
            } else {
                state.selection.single(src_i)
            };
            if changed {
                events.selection_changed = true;
            }
            state.cursor = Some(src_i);
        }
    }
}

fn row_bg_for(
    display_i: usize,
    custom: Option<Color32>,
    cfg: &TableConfig,
    theme: &TableTheme,
) -> Color32 {
    if let Some(c) = custom {
        return c;
    }
    if cfg.row_bg && display_i % 2 == 1 {
        // Чуть светлее фона таблицы.
        blend(theme.bg, Color32::from_white_alpha(8))
    } else {
        Color32::TRANSPARENT
    }
}

// ─── Сетка ─────────────────────────────────────────────────────────────

fn draw_grid(
    painter: &egui::Painter,
    body_rect: Rect,
    col_xs: &[f32],
    cfg: &TableConfig,
    theme: &TableTheme,
    visible_rows: usize,
    scroll_y: f32,
) {
    if cfg.borders.inner_v {
        for &x in col_xs.iter().skip(1).take(col_xs.len().saturating_sub(2)) {
            painter.vline(x, body_rect.y_range(), Stroke::new(1.0, theme.hair));
        }
    }
    if cfg.borders.inner_h {
        // Стартовая точка первой видимой границы: правая нижняя грань row 0
        // относительно body_rect.top() с учётом дробной прокрутки. Так линия
        // ВСЕГДА совпадает с нижним краем нарисованной строки и «плывёт»
        // синхронно с текстом при smooth scroll.
        let row_h = cfg.row_h.max(1.0);
        let offset = scroll_y.rem_euclid(row_h);
        let mut y = body_rect.top() + row_h - offset;
        // +1 итерация — на случай, когда offset близок к 0 и последняя линия
        // должна лежать точно на нижнем крае body.
        for _ in 0..=visible_rows {
            if y > body_rect.bottom() {
                break;
            }
            if y >= body_rect.top() {
                painter.hline(body_rect.x_range(), y, Stroke::new(1.0, theme.hair));
            }
            y += row_h;
        }
    }
}

// ─── Скроллбар ─────────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
fn draw_scrollbar(
    ui: &mut Ui,
    id: Id,
    painter: &egui::Painter,
    rect: Rect,
    total_rows: usize,
    rows_fitting: f32,
    row_h: f32,
    theme: &TableTheme,
    state: &mut TableState,
    max_scroll_row: f32,
) {
    // Дорожка.
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        blend(theme.bg, Color32::from_black_alpha(30)),
    );
    if total_rows == 0 || max_scroll_row <= 0.0 {
        return;
    }
    let track_h = rect.height();
    let thumb_ratio = (rows_fitting / total_rows as f32).clamp(0.05, 1.0);
    let thumb_h = (track_h * thumb_ratio).max(24.0);
    let progress = state.scroll_row / max_scroll_row;
    let thumb_top = rect.top() + progress * (track_h - thumb_h);
    // «Хит-зона» — постоянная ширина (2 px inset), чтобы drag не терялся.
    let hit_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 2.0, thumb_top),
        Pos2::new(rect.right() - 2.0, thumb_top + thumb_h),
    );
    let thumb_resp = ui.interact(hit_rect, id.with("scrollthumb"), Sense::click_and_drag());
    // Focus-effect: на hover/drag thumb визуально «раздувается» ~15 % по
    // ширине (inset 2.0 → 0.5) и получает акцентный цвет.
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
        if dy.abs() > 0.0 {
            let pixels_per_row = (track_h - thumb_h) / max_scroll_row.max(1.0);
            if pixels_per_row > 0.0 {
                state.scroll_row =
                    (state.scroll_row + dy / pixels_per_row).clamp(0.0, max_scroll_row);
            }
        }
    }

    // Клик по дорожке — прыжок на страницу.
    let track_resp = ui.interact(rect, id.with("scrolltrack"), Sense::click());
    if track_resp.clicked()
        && let Some(p) = track_resp.interact_pointer_pos()
        && !thumb_rect.contains(p)
    {
        let dir = if p.y < thumb_top { -1.0 } else { 1.0 };
        state.scroll_row = (state.scroll_row + dir * rows_fitting).clamp(0.0, max_scroll_row);
    }
    let _ = row_h; // явно молчим — используется в вызывающем коде.
}

// ─── Клавиатура ────────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
fn handle_keyboard<C: ?Sized, R: TableRowCtx<C>>(
    ui: &mut Ui,
    view: &[usize],
    rows: &[R],
    ctx: &C,
    cols: &[ColumnDef],
    cfg: &TableConfig,
    state: &mut TableState,
    page_rows: usize,
    n: usize,
    max_scroll_row: f32,
    events: &mut TableEvents,
) {
    let shift = ui.input(|i| i.modifiers.shift);
    let mut cur_display = current_display_index(state, view);

    let move_to = |disp: usize, state: &mut TableState, events: &mut TableEvents| {
        let src = view[disp];
        let changed = if shift && cfg.selection == Selection::Multi {
            state.selection.range_to(src)
        } else {
            state.selection.single(src)
        };
        state.cursor = Some(src);
        if changed {
            events.selection_changed = true;
        }
        ensure_visible(state, cfg, disp, page_rows, max_scroll_row);
    };

    if ui.input(|i| i.key_pressed(Key::ArrowDown)) && n > 0 {
        let next = cur_display.map_or(0, |d| (d + 1).min(n - 1));
        cur_display = Some(next);
        move_to(next, state, events);
    }
    if ui.input(|i| i.key_pressed(Key::ArrowUp)) && n > 0 {
        let next = cur_display.map_or(0, |d| d.saturating_sub(1));
        cur_display = Some(next);
        move_to(next, state, events);
    }
    if ui.input(|i| i.key_pressed(Key::PageDown)) && n > 0 {
        let next = cur_display.map_or(0, |d| (d + page_rows).min(n - 1));
        cur_display = Some(next);
        move_to(next, state, events);
    }
    if ui.input(|i| i.key_pressed(Key::PageUp)) && n > 0 {
        let next = cur_display.map_or(0, |d| d.saturating_sub(page_rows));
        cur_display = Some(next);
        move_to(next, state, events);
    }
    if ui.input(|i| i.key_pressed(Key::Home)) && n > 0 {
        cur_display = Some(0);
        move_to(0, state, events);
    }
    if ui.input(|i| i.key_pressed(Key::End)) && n > 0 {
        cur_display = Some(n - 1);
        move_to(n - 1, state, events);
    }
    if ui.input(|i| i.key_pressed(Key::Enter))
        && let Some(src) = state.cursor
    {
        events.activated = Some(src);
    }
    // F2 — начать редактирование первой редактируемой Text-ячейки строки-курсора.
    if cfg.text_editable
        && state.editing.is_none()
        && ui.input(|i| i.key_pressed(Key::F2))
        && let Some(cur) = state.cursor
    {
        for c in 0..cols.len() {
            if !state.is_column_hidden(c)
                && matches!(rows[cur].cell_kind(ctx, c), CellKind::Text)
                && rows[cur].cell_editable(ctx, c)
            {
                state.editing = Some((cur, c));
                state.edit_buf.clear();
                rows[cur].cell(ctx, c, &mut state.edit_buf);
                state.edit_focus_pending = true;
                break;
            }
        }
    }
    // Ctrl+A / Ctrl+C обрабатываются в `virtual_table_with` до этого
    // вызова — с независимым от `keyboard_nav` гейтом.
    let _ = cur_display; // финальное значение уже отражено в state.
}

fn current_display_index(state: &TableState, view: &[usize]) -> Option<usize> {
    let cur_src = state.cursor.or_else(|| state.selection.iter().next())?;
    view.iter().position(|&s| s == cur_src)
}

fn ensure_visible(
    state: &mut TableState,
    cfg: &TableConfig,
    disp: usize,
    page_rows: usize,
    max_scroll_row: f32,
) {
    let top = state.scroll_row;
    let bottom = top + page_rows as f32 - 1.0;
    if (disp as f32) < top {
        state.scroll_row = (disp as f32).clamp(0.0, max_scroll_row);
    } else if (disp as f32) > bottom {
        state.scroll_row = ((disp as f32) - (page_rows as f32 - 1.0)).clamp(0.0, max_scroll_row);
    }
    let _ = cfg;
}

fn copy_selection_tsv<C: ?Sized, R: TableRowCtx<C>>(
    ui: &mut Ui,
    view: &[usize],
    rows: &[R],
    ctx: &C,
    cols: &[ColumnDef],
    state: &TableState,
) {
    // Индексы в отображаемом порядке, чтобы копируемый текст соответствовал
    // тому, что пользователь видит.
    let mut selected_display: Vec<usize> = view
        .iter()
        .enumerate()
        .filter_map(|(d, &s)| state.is_selected(s).then_some(d))
        .collect();
    selected_display.sort_unstable();
    let mut cells: Vec<Vec<String>> = Vec::with_capacity(selected_display.len());
    let mut buf = String::with_capacity(96);
    for d in selected_display {
        let s = view[d];
        let mut row_cells = Vec::with_capacity(cols.len());
        for c in 0..cols.len() {
            buf.clear();
            rows[s].cell(ctx, c, &mut buf);
            row_cells.push(std::mem::take(&mut buf));
            buf = String::with_capacity(96);
        }
        cells.push(row_cells);
    }
    let text = tsv::write_tsv(cells.iter().map(|row| row.iter().map(String::as_str)));
    ui.ctx().copy_text(text);
}

// ─── Утилиты ────────────────────────────────────────────────────────────

/// Рассчитать текст «до многоточия», если полный не влезает в `max_w`.
///
/// Возвращает готовый galley + флаг «обрезалось». Первая попытка — целиком;
/// если влезло, второй раскладки не делаем. При обрезке — бинарный поиск по
/// символьным границам, O(log n) вызовов `layout_no_wrap`.
fn truncated_galley(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
) -> (Arc<Galley>, bool) {
    let full = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    if full.rect.width() <= max_w || text.is_empty() {
        return (full, false);
    }
    // char-границы.
    let bounds: Vec<usize> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .collect();
    // Бинарный поиск максимального `k`, при котором `text[..bounds[k]]+"…"` ≤ max_w.
    let mut lo = 0usize;
    let mut hi = bounds.len().saturating_sub(1);
    let mut buf = String::with_capacity(text.len() + 3);
    let ellipsis = '…';
    let mut best = 0;
    let mut best_galley: Option<Arc<Galley>> = None;
    while lo <= hi {
        let mid = (lo + hi) / 2;
        buf.clear();
        buf.push_str(&text[..bounds[mid]]);
        buf.push(ellipsis);
        let g = painter.layout_no_wrap(buf.clone(), font.clone(), color);
        if g.rect.width() <= max_w {
            best = mid;
            best_galley = Some(g);
            if mid == usize::MAX {
                break;
            }
            lo = mid + 1;
        } else {
            if mid == 0 {
                break;
            }
            hi = mid - 1;
        }
    }
    if let Some(g) = best_galley {
        return (g, true);
    }
    // Ни один символ + «…» не влезает — вернём хотя бы одну "…".
    buf.clear();
    buf.push(ellipsis);
    let g = painter.layout_no_wrap(buf, font, color);
    let _ = best;
    (g, true)
}

// Extension: `Pos2::at_x` — «версия точки с заменённым X».
#[allow(dead_code)] // задел под будущий per-column bg — оставляем.
trait Pos2Ext {
    fn at_x(self, x: f32) -> Pos2;
}
impl Pos2Ext for Pos2 {
    fn at_x(self, x: f32) -> Pos2 {
        Pos2::new(x, self.y)
    }
}
