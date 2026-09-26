//! Реализация [`virtual_table`] — рендер + ввод за один проход.
//!
//! Разбиение на этапы — сверху вниз в теле функции, чтобы читалось как
//! алгоритм, а не как ORM: (1) кэш индекса, (2) геометрия, (3) ширины,
//! (4) вход прокрутки, (5) фокус, (6) заголовок, (7) видимые строки,
//! (8) скроллбар, (9) сетка/рамка, (10) клавиатура, (11) Ctrl+A / Ctrl+C.
//! Перетаскивание строк (источник и цель) — общий код [`crate::dnd`].
//!
//! Индексы во всех событиях наружу — **в исходном `rows`**, а не в
//! отсортированном/отфильтрованном порядке.

use crate::api::{
    CellKind, ColumnDef, Selection, TableConfig, TableEvents, TableRow, TableRowCtx, TableTheme,
};
use crate::dnd::{self, DragItems, DragKeys, DropHover, DropMark, DropPosition, RowDragPayload};
use crate::index::ViewRef;
use crate::layout::{CELL_PAD_X, accumulate_xs, compute_widths, sanitize_row_h};
use crate::paint::{self, EditOutcome, SCROLLBAR_W};
use crate::state::{DragOrigin, OwnDrag, TableState};
use egui::{CornerRadius, DragAndDrop, Id, Key, Pos2, Rect, Sense, Ui, Vec2};
use egui_mods_core::{clipper::VisibleRange, sanitize::finite_or, visible_rows};

/// Отрисовать виджет и обработать ввод. Возвращает события за кадр.
///
/// Смысл всех аргументов — см. §4.1 плана `docs/PORTING-PLAN.md`.
///
/// # Панические ситуации
///
/// Не паникует сам. Пустой массив строк, пустые колонки, нулевые размеры,
/// `row_h` = 0/NaN, устаревшие индексы в состоянии — покрыты тестами.
/// Паника возможна только из кода потребителя — например, `sort_by` с
/// [`TableRow::compare`], не задающим полный порядок (см. его контракт).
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

    // Sanity: `cfg.row_h` — публичное поле (см. `sanitize_row_h`); дальше
    // по кадру ходит только санитизированное значение.
    let row_h = sanitize_row_h(cfg.row_h);
    state.scroll_row = finite_or(state.scroll_row, 0.0);
    // Обрезаем stale cursor: F2 на источнике, из которого потребитель
    // удалил строки без bump `rows_version`, паниковал бы на `rows[cur]`.
    if state.cursor.is_some_and(|c| c >= rows.len()) {
        state.cursor = None;
    }
    validate_editor(rows, ctx, cols, cfg, state);
    // Источник перетаскивания помним, только пока наш payload жив (Esc,
    // отпускание или чужой payload — забыть). Без drag — ни одного запроса.
    if state.drag_origin.is_some() && dnd::own_payload(ui, id).is_none() {
        state.drag_origin = None;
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
    // клика. Ответ не нужен — важна регистрация `id` в кадре.
    let _base_resp = ui.interact(outer_rect, id, Sense::click_and_drag());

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

    // ── (1) Кэш индекса `display -> source`. Отображение вынимается из
    //        состояния на кадр и возвращается в конце: раньше здесь был
    //        `to_vec()` — O(n) аллокация и копия каждый кадр (8 МБ при 1M).
    state.ensure_index(rows, ctx, rows_version, cols);
    let repr = state.take_view();
    draw_table(
        ui,
        id,
        outer_rect,
        repr.as_ref(),
        rows,
        ctx,
        cols,
        cfg,
        theme,
        state,
        row_h,
        &mut events,
    );
    state.restore_view(repr);
    events
}

/// Кадр таблицы при вынутом отображении `view`.
#[allow(clippy::too_many_arguments)]
fn draw_table<C: ?Sized, R: TableRowCtx<C>>(
    ui: &mut Ui,
    id: Id,
    outer_rect: Rect,
    view: ViewRef<'_>,
    rows: &[R],
    ctx: &C,
    cols: &[ColumnDef],
    cfg: &TableConfig,
    theme: &TableTheme,
    state: &mut TableState,
    row_h: f32,
    events: &mut TableEvents,
) {
    let painter = ui.painter_at(outer_rect);
    painter.rect_filled(outer_rect, CornerRadius::ZERO, theme.bg);
    let n = view.len();
    events.shown = n;

    // Якорь прокрутки после выселения строк под фильтром/сортировкой:
    // верхняя строка источника возвращается наверх по свежему индексу.
    if let Some(src) = state.scroll_anchor.take()
        && let Some(pos) = view.position(src)
    {
        state.scroll_row = pos as f64 + state.scroll_row.fract();
    }

    // Отбраковать выделения, вышедшие за границу (строк стало меньше).
    // O(k) проход — только если с прошлой проверки менялось выделение или
    // источник укоротился; стриминговый рост проверку не будит.
    let sel_gen = state.selection.generation();
    if state
        .sel_checked
        .is_none_or(|(g, len)| g != sel_gen || rows.len() < len)
    {
        if state.selection.retain_below(rows.len()) {
            events.selection_changed = true;
        }
        state.sel_checked = Some((state.selection.generation(), rows.len()));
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
    let widths = compute_widths(&vis_cols, cols, &state.widths, inner_w, theme, ui);
    let col_xs = accumulate_xs(outer_rect.left(), &widths);

    // ── (4) Отложенный scroll_to. ───────────────────────────────────────
    if let Some(target) = state.scroll_to.take()
        && let Some(pos) = view.position(target)
    {
        let rows_fitting = (body_h / row_h).floor().max(1.0);
        // Целая строка — иначе текст на дробных пикселях мылится.
        state.scroll_row = (pos as f64 - f64::from((rows_fitting / 2.0).floor())).max(0.0);
    }

    // ── (5) Прокрутка колесом. Ограничение диапазона. ───────────────────
    if ui.rect_contains_pointer(body_rect) {
        let dy = ui.input(|i| i.smooth_scroll_delta.y);
        if dy.abs() > 0.0 {
            state.scroll_row -= f64::from(dy / row_h);
        }
    }
    let rows_fitting = (body_h / row_h).floor().max(0.0);
    let max_scroll_row = (n as f64 - f64::from(rows_fitting)).max(0.0);

    // Auto-scroll follow-newest: если пользователь на прошлом кадре был на
    // дне и число строк выросло (streaming append), догоняем.
    // Отменяется как только он прокрутит вверх (см. запись at_bottom ниже).
    if cfg.auto_scroll_on_append && state.at_bottom && n > state.last_row_count {
        state.scroll_row = max_scroll_row;
    }
    state.scroll_row = state.scroll_row.clamp(0.0, max_scroll_row);
    // Автопрокрутка у краёв тела во время перетаскивания над таблицей-целью.
    if cfg.accept_drops {
        dnd::autoscroll(ui, body_rect, row_h, &mut state.scroll_row, max_scroll_row);
    }

    // Snap: колесо накапливается дробно в `scroll_row`, рисуем по целой
    // строке — строки на целых пикселях, текст не мылится (IDA-подобно).
    let draw_row = if cfg.snap_scroll {
        state.scroll_row.round()
    } else {
        state.scroll_row
    };
    // Целая верхняя строка `origin` + доля строки в px: Y на экране
    // считается от `origin` малыми f32, а не `i * row_h` всей таблицы — у
    // f32 на миллионах строк шаг значения доходит до десятков px, и строки
    // съезжали и слипались (VECTRE-FEEDBACK 2026-09-24, egui-listing).
    let origin = draw_row.floor() as usize;
    let scroll_y = ((draw_row - origin as f64) * f64::from(row_h)) as f32;
    let range = {
        let r = visible_rows(scroll_y, body_h, row_h, n.saturating_sub(origin));
        VisibleRange {
            first: origin + r.first,
            last: origin + r.last,
        }
    };

    // Отметить, был ли пользователь на дне В КОНЦЕ этого кадра —
    // для использования следующим кадром. Порог 0.5 строки, чтобы
    // микро-jitter не выключал follow-режим.
    state.at_bottom = state.scroll_row >= max_scroll_row - 0.5;
    state.last_row_count = n;

    // ── (6) Фокус: клик по outer забирает фокус на этот id. ─────────────
    let has_focus = paint::claim_focus(ui, id, outer_rect);

    // ── (7) Заголовок. ──────────────────────────────────────────────────
    if cfg.header {
        let h = paint::draw_header(
            ui,
            id,
            &painter,
            header_rect,
            &vis_cols,
            &widths,
            &col_xs,
            cols,
            cfg.resizable,
            cfg.columns_menu_title,
            theme,
            state.sort,
            &mut state.hidden,
        );
        if let Some(c) = h.sort_clicked {
            state.sort = Some(paint::next_sort(state.sort, c));
            events.sort_changed = true;
        }
        if let Some((c, w)) = h.resized {
            state.set_column_width(c, w);
        }
    }

    // ── (8) Видимые строки. ─────────────────────────────────────────────
    state.edit_drawn = false;
    let drag_from = draw_body(
        ui, id, &painter, body_rect, view, rows, ctx, &vis_cols, &col_xs, cols, cfg, theme, state,
        row_h, range, scroll_y, origin, events,
    );
    finish_undrawn_editor(view, rows, cols, state, range, events);
    if let Some(src) = drag_from {
        start_row_drag(ui, id, view, rows, ctx, state, src);
        events.drag_started = Some(src);
    }
    events.dragging = cfg.drag_rows && dnd::own_drag_active(ui, id);
    let mark = if cfg.accept_drops {
        drop_target(
            ui, id, view, rows, ctx, cfg, theme, state, body_rect, row_h, origin, scroll_y, events,
        )
    } else {
        None
    };

    // ── (9) Сетка + рамка. Сетка знает scroll_y — иначе горизонтальные
    //       линии стоят статично, а строки уплывают на дробные пиксели.
    paint::draw_grid(
        &painter,
        body_rect,
        &col_xs,
        &cfg.borders,
        theme.hair,
        row_h,
        scroll_y,
    );
    paint::draw_frame(
        &painter,
        outer_rect,
        cfg.header.then_some(header_rect.bottom()),
        &cfg.borders,
        theme.hair,
    );
    // Подсветка цели сброса — поверх строк и сетки.
    if let Some(mark) = mark {
        dnd::paint_drop_mark(
            &painter.with_clip_rect(body_rect),
            mark,
            theme.drop_target,
            theme.drop_denied,
        );
    }

    // ── (10) Скроллбар (по правой полоске). ─────────────────────────────
    if bar_w > 0.0 {
        paint::draw_scrollbar(
            ui,
            id,
            &painter,
            scroll_rect,
            n,
            rows_fitting,
            theme,
            &mut state.scroll_row,
            max_scroll_row,
        );
    }

    // ── (11) Клавиатура. Гейт через флаг `keyboard_nav`.
    if has_focus && n > 0 && cfg.keyboard_nav {
        handle_keyboard(
            ui,
            view,
            rows,
            ctx,
            &vis_cols,
            cfg,
            state,
            rows_fitting.max(1.0) as usize,
            max_scroll_row,
            events,
        );
    }
    // Ctrl+A / Ctrl+C доступны независимо от `keyboard_nav`: у них
    // свои флаги (`Selection::Multi` для A, `copy_to_clipboard` для C).
    // Иначе выключение навигации молча ломало копирование.
    if has_focus && n > 0 {
        let command = ui.input(|i| i.modifiers.command);
        if cfg.selection == Selection::Multi && command && ui.input(|i| i.key_pressed(Key::A)) {
            match view {
                // Без фильтра и сортировки — один интервал, O(1).
                ViewRef::Identity(n) => state.selection.replace_range(0..n),
                ViewRef::Mapped(..) => state.selection.replace(view.iter()),
            }
            events.selection_changed = true;
        }
        if cfg.copy_to_clipboard
            && command
            && ui.input(|i| i.key_pressed(Key::C))
            && !state.selection.is_empty()
        {
            copy_selection_tsv(ui, view, rows, ctx, &vis_cols, state);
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

// ─── Инлайн-редактор: жизненный цикл ───────────────────────────────────

/// Отбраковать редактор, который не может быть нарисован: выключен
/// `text_editable`, строка/колонка вне диапазона, ячейка не текстовая или
/// не редактируемая. Отмена без события — строки для коммита нет или
/// редактирование запрещено.
fn validate_editor<C: ?Sized, R: TableRowCtx<C>>(
    rows: &[R],
    ctx: &C,
    cols: &[ColumnDef],
    cfg: &TableConfig,
    state: &mut TableState,
) {
    let Some((row, col)) = state.editing else {
        return;
    };
    let ok = cfg.text_editable
        && col < cols.len()
        && rows.get(row).is_some_and(|r| {
            matches!(r.cell_kind(ctx, col), CellKind::Text) && r.cell_editable(ctx, col)
        });
    if !ok {
        state.stop_editing();
    }
}

/// Редактор, не нарисованный в этом кадре, не должен висеть вечно (раньше
/// `editing` оставался `Some`, блокируя двойной клик и F2).
///
/// - Только что открытый (`start_editing` на строку за экраном): строка в
///   отображении и колонка видима — докручиваем к ней; иначе — отмена.
/// - Уже открытый ушёл с экрана (прокрутка, скрытая колонка, фильтр):
///   коммит набранного — как при уходе фокуса.
fn finish_undrawn_editor<R>(
    view: ViewRef<'_>,
    rows: &[R],
    cols: &[ColumnDef],
    state: &mut TableState,
    range: VisibleRange,
    events: &mut TableEvents,
) {
    let Some((row, col)) = state.editing else {
        return;
    };
    if state.edit_drawn {
        return;
    }
    if row >= rows.len() || col >= cols.len() {
        state.stop_editing();
        return;
    }
    if state.edit_focus_pending {
        if !state.is_column_hidden(col) && !range.is_empty() && view.position(row).is_some() {
            state.scroll_to = Some(row);
        } else {
            state.stop_editing();
        }
        return;
    }
    let value = std::mem::take(&mut state.edit_buf);
    events.cell_edit_committed = Some((row, col, value));
    state.editing = None;
}

// ─── Тело таблицы ──────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
fn draw_body<C: ?Sized, R: TableRowCtx<C>>(
    ui: &mut Ui,
    id: Id,
    painter: &egui::Painter,
    rect: Rect,
    view: ViewRef<'_>,
    rows: &[R],
    ctx: &C,
    vis_cols: &[usize],
    col_xs: &[f32],
    cols: &[ColumnDef],
    cfg: &TableConfig,
    theme: &TableTheme,
    state: &mut TableState,
    row_h: f32,
    range: VisibleRange,
    scroll_y: f32,
    origin: usize,
    events: &mut TableEvents,
) -> Option<usize> {
    let mut drag_from = None;
    let mut cell_buf = String::with_capacity(96);
    let hover_pos = ui
        .rect_contains_pointer(rect)
        .then(|| ui.input(|i| i.pointer.hover_pos()))
        .flatten();
    let modifiers = ui.input(|i| i.modifiers);
    // Клиппер тела: общий `painter` привязан к outer_rect — при плавном
    // скролле верхняя часть первой строки уползала под шапку и затирала
    // её. Здесь зона вывода ограничена прямоугольником body.
    let body_painter = painter.with_clip_rect(rect);

    for display_i in range.first..range.last {
        let Some(src_i) = view.get(display_i) else {
            continue;
        };
        // От `origin` — малые числа при любом числе строк (display_i ≥ origin).
        let y0 = rect.top() + (display_i - origin) as f32 * row_h - scroll_y;
        let y1 = y0 + row_h;
        if y1 <= rect.top() || y0 >= rect.bottom() {
            continue;
        }
        let row_rect = Rect::from_min_max(Pos2::new(rect.left(), y0), Pos2::new(rect.right(), y1));
        let row = &rows[src_i];
        let row_style = row.row_style(ctx).unwrap_or_default();
        let base_bg = paint::row_base_bg(display_i, row_style.bg, cfg.row_bg, theme);

        let row_resp = ui.interact(row_rect, id.with(("row", src_i)), Sense::click_and_drag());
        let is_selected = state.is_selected(src_i);
        let is_hover = hover_pos.is_some_and(|p| row_rect.contains(p));

        // Слои фона: базовый (row_bg / row_style), затем hover, затем
        // selection — выделение остаётся полупрозрачным «поверх».
        if base_bg != egui::Color32::TRANSPARENT {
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
        // Drag строки: opt-in, строка разрешает, и она не редактируется
        // (в редакторе сдвиг мыши — выделение текста).
        if cfg.drag_rows
            && dnd::row_drag_started(ui, &row_resp, row_rect)
            && state.editing.is_none_or(|(r, _)| r != src_i)
            && row.draggable(ctx)
        {
            drag_from = Some(src_i);
        }
        if row_resp.double_clicked() {
            events.double_clicked = Some(src_i);
            // Инлайн-редактирование: редактируемая Text-ячейка под курсором.
            if cfg.text_editable
                && state.editing.is_none()
                && let Some(p) = row_resp.interact_pointer_pos()
                && let Some(slot) =
                    (0..vis_cols.len()).find(|&s| p.x >= col_xs[s] && p.x < col_xs[s + 1])
            {
                let c = vis_cols[slot];
                if matches!(row.cell_kind(ctx, c), CellKind::Text) && row.cell_editable(ctx, c) {
                    state.editing = Some((src_i, c));
                    state.edit_buf.clear();
                    row.cell(ctx, c, &mut state.edit_buf);
                    state.edit_focus_pending = true;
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

        let fg = paint::row_fg(&row_style, theme);
        for (slot, &c) in vis_cols.iter().enumerate() {
            let col = &cols[c];
            let x0 = col_xs[slot];
            let x1 = col_xs[slot + 1];
            let cell_rect = Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1));
            let cell_style = row.cell_style(ctx, c).unwrap_or_default();
            let cell_hovered = is_hover && hover_pos.is_some_and(|p| cell_rect.contains(p));
            // Ячейка под мышью: событие наружу + подсказка строки.
            if cell_hovered {
                events.hovered = Some((src_i, c));
                if let Some(text) = row.hover_text(ctx, c) {
                    ui.interact(cell_rect, id.with(("hov", src_i, c)), Sense::hover())
                        .on_hover_text(text);
                }
            }
            if let Some(cbg) = cell_style.bg {
                body_painter.rect_filled(cell_rect, CornerRadius::ZERO, cbg);
            }
            let cell_fg = cell_style.fg.unwrap_or(fg);
            let font = if col.mono {
                &theme.font_mono
            } else {
                &theme.font_ui
            };
            let kind = row.cell_kind(ctx, c);

            if matches!(kind, CellKind::Text) && state.editing == Some((src_i, c)) {
                state.edit_drawn = true;
                let edit_rect = Rect::from_min_max(
                    Pos2::new(x0 + 2.0, y0 + 1.0),
                    Pos2::new(x1 - 2.0, y1 - 1.0),
                );
                let outcome = paint::cell_editor(
                    ui,
                    &body_painter,
                    id.with(("edit", src_i, c)),
                    cell_rect,
                    edit_rect,
                    &mut state.edit_buf,
                    &mut state.edit_focus_pending,
                    font.clone(),
                    cell_fg,
                    theme,
                );
                match outcome {
                    EditOutcome::Open => {}
                    EditOutcome::Commit => {
                        let value = std::mem::take(&mut state.edit_buf);
                        events.cell_edit_committed = Some((src_i, c, value));
                        state.editing = None;
                    }
                    EditOutcome::Cancel => state.stop_editing(),
                }
                continue;
            }

            cell_buf.clear();
            row.cell(ctx, c, &mut cell_buf);
            let texture = if matches!(kind, CellKind::Text | CellKind::Icon) {
                row.cell_texture(ctx, c)
            } else {
                None
            };
            let hit = paint::draw_cell(
                ui,
                &body_painter,
                id.with(("cell", src_i, c)),
                kind,
                &cell_buf,
                texture,
                x0 + CELL_PAD_X,
                x1 - CELL_PAD_X,
                cell_rect,
                row_h,
                col.align,
                font,
                cell_fg,
                theme,
                cell_hovered,
            );
            if hit.toggled {
                events.checkbox_toggled = Some((src_i, c));
            }
            if hit.clicked {
                events.cell_clicked = Some((src_i, c));
            }
        }
    }
    drag_from
}

// ─── Перетаскивание строк ──────────────────────────────────────────────

/// Начать перетаскивание со строки `src`: payload — выделение (в порядке
/// отображения, только прошедшие фильтр строки), если строку взяли из
/// него, иначе одна эта строка. Запоминает происхождение, версию строк и
/// ключи перетаскиваемых (для пересборки строк посреди drag).
fn start_row_drag<C: ?Sized, R: TableRowCtx<C>>(
    ui: &Ui,
    id: Id,
    view: ViewRef<'_>,
    rows: &[R],
    ctx: &C,
    state: &mut TableState,
    src: usize,
) {
    let (items, origin) = if state.is_selected(src) {
        let mut v = Vec::with_capacity(state.selection.len());
        if view.is_ascending() {
            v.extend(
                state
                    .selection
                    .iter()
                    .filter(|&i| view.position(i).is_some()),
            );
        } else {
            v.extend(view.iter().filter(|&i| state.is_selected(i)));
        }
        (v, DragOrigin::Selection)
    } else {
        (vec![src], DragOrigin::Single(src))
    };
    // Первая строка без ключа обрывает сбор — у таблиц без `key` это O(1).
    let keys = DragKeys::collect(items.iter().map(|&i| rows.get(i).and_then(|r| r.key(ctx))));
    state.drag_origin = Some(OwnDrag {
        origin,
        version: state.seen_version.unwrap_or_default(),
        keys,
    });
    DragAndDrop::set_payload(
        ui.ctx(),
        RowDragPayload {
            source: id,
            items: DragItems::Rows(items),
        },
    );
}

/// Строка `src` перетаскивается этой таблицей (`own` — payload наш).
///
/// Пока `rows_version` тот же, что на начало drag, — по происхождению
/// (O(1)); сменился (потребитель пересобрал строки) — индексы уже чужие,
/// своё узнаётся по ключам [`TableRowCtx::key`], а без ключей не
/// узнаётся вовсе. Payload, положенный от имени таблицы кодом
/// потребителя (происхождения нет), — поиском в payload.
fn is_own_row<C: ?Sized, R: TableRowCtx<C>>(
    state: &TableState,
    rows: &[R],
    ctx: &C,
    payload: &RowDragPayload,
    src: usize,
) -> bool {
    match &state.drag_origin {
        Some(d) if state.seen_version == Some(d.version) => match d.origin {
            DragOrigin::Single(s) => s == src,
            DragOrigin::Selection => state.is_selected(src),
        },
        Some(d) => d.keys.as_ref().is_some_and(|keys| {
            rows.get(src)
                .and_then(|r| r.key(ctx))
                .is_some_and(|k| keys.contains(k))
        }),
        None => payload.rows().is_some_and(|r| r.contains(&src)),
    }
}

/// Цель сброса над телом таблицы: события `drop_*`, курсор, подпись у
/// указателя, отметка для подсветки. Нельзя сбросить на свою
/// перетаскиваемую строку, на строку с `accepts_drop == false` и в пустое
/// место при `accepts_drop_empty == false` (курсор `NoDrop`, отметка
/// «нельзя», ни `drop_over`, ни `dropped`).
#[allow(clippy::too_many_arguments)]
fn drop_target<C: ?Sized, R: TableRowCtx<C>>(
    ui: &Ui,
    id: Id,
    view: ViewRef<'_>,
    rows: &[R],
    ctx: &C,
    cfg: &TableConfig,
    theme: &TableTheme,
    state: &TableState,
    body_rect: Rect,
    row_h: f32,
    origin: usize,
    scroll_y: f32,
    events: &mut TableEvents,
) -> Option<DropMark> {
    let frame = dnd::probe_drop(ui, body_rect, row_h, origin, scroll_y, view.len())?;
    let payload = &*frame.payload;
    let own = payload.source == id;
    // Под указателем: строка (позиция по зонам, разрешение строкой) или
    // пустое место (разрешение типом строки).
    let (row, position, rect, allowed) = match frame.probe {
        None => (None, None, frame.empty, R::accepts_drop_empty(ctx, payload)),
        Some(probe) => {
            let src = view.get(probe.display)?;
            let pos = dnd::drop_position(cfg.drop_positions, probe.rect, probe.y);
            let ok = pos.filter(|&p| {
                !(own && is_own_row(state, rows, ctx, payload, src))
                    && rows
                        .get(src)
                        .is_some_and(|r| r.accepts_drop(ctx, payload, p))
            });
            (Some(src), ok, probe.rect, ok.is_some())
        }
    };
    // Подпись у указателя — пока кнопка зажата (в кадре сброса не нужна).
    if !frame.released
        && let Some(text) = R::drag_label(
            ctx,
            payload,
            DropHover {
                row: row.and_then(|s| rows.get(s).map(|r| (r, s))),
                position,
                allowed,
            },
        )
        && let Some(p) = ui.input(|i| i.pointer.hover_pos())
    {
        dnd::paint_drag_label(
            ui.ctx(),
            id,
            p,
            text,
            theme.font_ui.clone(),
            theme.fg,
            theme.bg,
            if allowed {
                theme.drop_target
            } else {
                theme.drop_denied
            },
        );
    }
    dnd::set_drop_cursor(ui, allowed);
    if !allowed {
        return cfg.drop_highlight.then_some(DropMark::Denied(rect));
    }
    events.drop_over = true;
    events.drop_payload = Some(frame.payload.clone());
    if frame.released {
        events.dropped = true;
        events.dropped_on = row;
    }
    // Пустое место — рамка с заливкой по всей пустой зоне (как «внутрь»).
    let position = position.unwrap_or(DropPosition::Into);
    if let Some(src) = row {
        events.drop_hover = Some((src, rect));
        events.drop_position = Some(position);
    }
    (cfg.drop_highlight && rect.height() > 0.0).then_some(DropMark::Target {
        rect,
        position,
        line_x0: rect.left(),
    })
}

fn handle_row_click(
    state: &mut TableState,
    mode: Selection,
    src_i: usize,
    modifiers: egui::Modifiers,
    events: &mut TableEvents,
) {
    let changed = match mode {
        Selection::None => return,
        Selection::Single => state.selection.single(src_i),
        Selection::Multi => {
            if modifiers.shift {
                state.selection.range_to(src_i)
            } else if modifiers.command || modifiers.ctrl {
                state.selection.toggle(src_i)
            } else {
                state.selection.single(src_i)
            }
        }
    };
    if changed {
        events.selection_changed = true;
    }
    state.cursor = Some(src_i);
}

// ─── Клавиатура ────────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
fn handle_keyboard<C: ?Sized, R: TableRowCtx<C>>(
    ui: &mut Ui,
    view: ViewRef<'_>,
    rows: &[R],
    ctx: &C,
    vis_cols: &[usize],
    cfg: &TableConfig,
    state: &mut TableState,
    page_rows: usize,
    max_scroll_row: f64,
    events: &mut TableEvents,
) {
    let n = view.len();
    // Позицию курсора ищем только на клавишах навигации (под сортировкой
    // это O(n)) и кэшируем по (курсор, поколение индекса).
    if n > 0 && paint::nav_key_pressed(ui) {
        let generation = state.index.generation();
        let cur = cursor_display(state, view, generation);
        let target = ui.input(|i| {
            let mut d = cur;
            if i.key_pressed(Key::ArrowDown) {
                d = Some(d.map_or(0, |d| (d + 1).min(n - 1)));
            }
            if i.key_pressed(Key::ArrowUp) {
                d = Some(d.map_or(0, |d| d.saturating_sub(1)));
            }
            if i.key_pressed(Key::PageDown) {
                d = Some(d.map_or(0, |d| d.saturating_add(page_rows).min(n - 1)));
            }
            if i.key_pressed(Key::PageUp) {
                d = Some(d.map_or(0, |d| d.saturating_sub(page_rows)));
            }
            if i.key_pressed(Key::Home) {
                d = Some(0);
            }
            if i.key_pressed(Key::End) {
                d = Some(n - 1);
            }
            d
        });
        if let Some(disp) = target
            && let Some(src) = view.get(disp)
        {
            let shift = ui.input(|i| i.modifiers.shift);
            let changed = match cfg.selection {
                Selection::None => false,
                Selection::Multi if shift => state.selection.range_to(src),
                Selection::Single | Selection::Multi => state.selection.single(src),
            };
            if changed {
                events.selection_changed = true;
            }
            state.cursor = Some(src);
            state.cursor_disp = Some((src, generation, disp));
            ensure_visible(state, disp, page_rows, max_scroll_row);
        }
    }
    if ui.input(|i| i.key_pressed(Key::Enter))
        && let Some(src) = state.cursor
    {
        events.activated = Some(src);
    }
    // F2 — редактирование первой видимой редактируемой Text-ячейки курсора.
    if cfg.text_editable
        && state.editing.is_none()
        && ui.input(|i| i.key_pressed(Key::F2))
        && let Some(cur) = state.cursor
        && let Some(row) = rows.get(cur)
        && let Some(&c) = vis_cols.iter().find(|&&c| {
            matches!(row.cell_kind(ctx, c), CellKind::Text) && row.cell_editable(ctx, c)
        })
    {
        state.editing = Some((cur, c));
        state.edit_buf.clear();
        row.cell(ctx, c, &mut state.edit_buf);
        state.edit_focus_pending = true;
    }
}

/// Позиция курсора (или первой выделенной строки) в отображении, с кэшем
/// по `(курсор, поколение индекса)`.
fn cursor_display(state: &mut TableState, view: ViewRef<'_>, generation: u64) -> Option<usize> {
    let src = state.cursor.or_else(|| state.selection.iter().next())?;
    if let Some((s, g, d)) = state.cursor_disp
        && s == src
        && g == generation
        && view.get(d) == Some(src)
    {
        return Some(d);
    }
    let d = view.position(src)?;
    state.cursor_disp = Some((src, generation, d));
    Some(d)
}

fn ensure_visible(state: &mut TableState, disp: usize, page_rows: usize, max_scroll_row: f64) {
    let top = state.scroll_row;
    let bottom = top + page_rows as f64 - 1.0;
    if (disp as f64) < top {
        state.scroll_row = (disp as f64).clamp(0.0, max_scroll_row);
    } else if (disp as f64) > bottom {
        state.scroll_row = ((disp as f64) - (page_rows as f64 - 1.0)).clamp(0.0, max_scroll_row);
    }
}

/// Ctrl+C: выделенные строки в порядке отображения, только видимые
/// колонки, TSV. Один выходной `String` и один буфер ячейки — без
/// `String` на ячейку.
fn copy_selection_tsv<C: ?Sized, R: TableRowCtx<C>>(
    ui: &Ui,
    view: ViewRef<'_>,
    rows: &[R],
    ctx: &C,
    vis_cols: &[usize],
    state: &TableState,
) {
    let mut out = String::new();
    let mut buf = String::with_capacity(96);
    let mut emit = |src: usize, out: &mut String| {
        let Some(row) = rows.get(src) else {
            return;
        };
        for (k, &c) in vis_cols.iter().enumerate() {
            if k > 0 {
                out.push('\t');
            }
            buf.clear();
            row.cell(ctx, c, &mut buf);
            paint::push_tsv_cell(out, &buf);
        }
        out.push('\n');
    };
    if view.is_ascending() {
        // Порядок отображения == порядок источника: идём по выделению
        // (уже отсортировано), отфильтрованные строки пропускаем.
        for src in state.selection.iter() {
            if view.position(src).is_some() {
                emit(src, &mut out);
            }
        }
    } else {
        for src in view.iter() {
            if state.is_selected(src) {
                emit(src, &mut out);
            }
        }
    }
    if !out.is_empty() {
        ui.ctx().copy_text(out);
    }
}
