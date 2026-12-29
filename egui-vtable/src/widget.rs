//! Реализация [`crate::virtual_table`] — рендер + ввод за один проход.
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
    CellKind, ColumnDef, Selection, TableConfig, TableEvents, TableRowCtx, TableTheme,
};
use crate::dnd::{self, DragItems, DragKeys, DropHover, DropMark, RowDragPayload, RowRanges};
use crate::editor;
use crate::frame::{self, BodyWindow, FrameGeom, ScrollParams};
use crate::index::ViewRef;
use crate::layout::sanitize_row_h;
use crate::paint::{self, EditOutcome};
use crate::state::{DragOrigin, OwnDrag, TableState};
use egui::{CornerRadius, DragAndDrop, Id, Pos2, Rect, Sense, Ui, Vec2};
use egui_mods_core::{MultiSelection, clipper::VisibleRange, sanitize::finite_or};

/// Общая реализация `virtual_table[_with]` над любым `TableSource`.
pub(crate) fn show<C: ?Sized, R: TableRowCtx<C>, S: crate::TableSource<Row = R> + ?Sized>(
    ui: &mut Ui,
    id: Id,
    rows: &S,
    ctx: &C,
    rows_version: u64,
    cols: &[ColumnDef],
    cfg: &TableConfig,
    theme: &TableTheme,
    state: &mut TableState,
) -> TableEvents {
    let mut events = TableEvents::default();
    let selection_before = state.selection.generation();
    state.prepare_source(rows);
    events.source_sync = state.pending_source_sync.take();
    // Публичный payload хранит индексы: после FIFO-сдвига они обозначают другие строки.
    if matches!(
        events.source_sync,
        Some(crate::SourceSync::Reset(_) | crate::SourceSync::Fifo { evicted: 1.., .. })
    ) {
        if dnd::own_payload(ui, id).is_some() {
            DragAndDrop::clear_payload(ui.ctx());
        }
        state.drag_origin = None;
    }
    events.selection_changed = selection_before != state.selection.generation();

    // Sanity: `cfg.row_h` — публичное поле (см. `sanitize_row_h`); дальше
    // по кадру ходит только санитизированное значение.
    let row_h = sanitize_row_h(cfg.row_h);
    state.scroll_row = finite_or(state.scroll_row, 0.0);
    // Обрезаем stale cursor: F2 на источнике, из которого потребитель
    // удалил строки без bump `rows_version`, паниковал бы на `rows[cur]`.
    if state.cursor.is_some_and(|c| c >= rows.len()) {
        state.cursor = None;
    }
    events.cell_edit_interrupted = state.report_edit();
    if state.prepared_actions_ready() {
        editor::validate(rows, ctx, rows_version, cols, cfg, state);
    }
    if events.cell_edit_interrupted.is_none() {
        events.cell_edit_interrupted = state.report_edit();
    }
    if state.sort.is_some_and(|(c, _)| c >= cols.len()) {
        state.sort = None;
        events.sort_changed = true;
    }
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
            && state.fifo_window.is_none()
            && (!state.sel_keys.entries().is_empty()
                || state.cursor_key.is_some()
                || state.anchor_key.is_some())
        {
            events.selection_changed |= remap_by_keys(rows, ctx, state);
        } else {
            state.sel_keys.mark_stale();
        }
        state.seen_version = Some(rows_version);
    }

    // ── (1) Кэш индекса `display -> source`. Отображение вынимается из
    //        состояния на кадр и возвращается в конце: раньше здесь был
    //        `to_vec()` — O(n) аллокация и копия каждый кадр (8 МБ при 1M).
    state.ensure_index(rows, ctx, rows_version, cols);
    // Счёт «N из M» над таблицей хост берёт из `visible_len()` прошлого кадра:
    // число изменилось — ещё один кадр, чтобы счёт догнал (в покое — ничего).
    let len = state.visible_len();
    frame::note_drawn_len(ui, &mut state.drawn_len, len);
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
fn draw_table<C: ?Sized, R: TableRowCtx<C>, S: crate::TableSource<Row = R> + ?Sized>(
    ui: &mut Ui,
    id: Id,
    outer_rect: Rect,
    view: ViewRef<'_>,
    rows: &S,
    ctx: &C,
    cols: &[ColumnDef],
    cfg: &TableConfig,
    theme: &TableTheme,
    state: &mut TableState,
    row_h: f32,
    events: &mut TableEvents,
) {
    let painter = ui.painter_at(outer_rect);
    let n = view.len();
    let g = FrameGeom::new(outer_rect, cfg.corner_radius, cfg.header, row_h, n);
    g.paint_bg(&painter, theme.bg);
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

    // ── (3) Видимые колонки и их ширины. ────────────────────────────────
    // Буферы берутся из состояния и возвращаются в конце кадра: без трёх
    // `Vec` и копий подписей на каждый кадр.
    let mut scratch = std::mem::take(&mut state.layout_scratch);
    frame::layout_columns(ui, &mut scratch, cols, &state.columns, &g, theme);
    let (vis_cols, col_xs) = (&scratch.vis_cols, &scratch.col_xs);
    paint::view_semantics(
        ui,
        id,
        view.len(),
        vis_cols.len(),
        false,
        cfg.selection == Selection::Multi,
    );

    // ── (4) Отложенный scroll_to, follow, колесо, автопрокрутка. ────────
    // Follow задаёт исходную позицию нового окна; ручной scroll_to/колесо
    // имеют приоритет. Навигация и scrollbar также применяются позже.
    let follow = cfg.auto_scroll_on_append
        && state.at_bottom
        && (n > state.last_row_count || g.rows_fitting != state.last_rows_fitting);
    let scroll_to = state.scroll_to.take().and_then(|t| view.position(t));
    let BodyWindow {
        pointer_inside,
        origin,
        scroll_y,
        range,
        wheel_up,
    } = frame::scroll_frame(
        ui,
        &g,
        &mut state.scroll_row,
        ScrollParams {
            follow,
            scroll_to,
            accept_drops: cfg.accept_drops,
            snap: cfg.snap_scroll,
        },
    );
    let (outer_rect, radius, body_rect) = (g.outer, g.radius, g.body_rect);

    state.last_row_count = n;
    state.last_rows_fitting = g.rows_fitting;

    // ── (6) Фокус: клик по outer забирает фокус на этот id. ─────────────
    let has_focus = frame::claim_focus(ui, id, &g, pointer_inside);

    // Один зонд AccessKit на кадр.
    let accessibility = frame::accesskit_probe(ui, id);

    // ── (7) Заголовок. ──────────────────────────────────────────────────
    if cfg.header {
        frame::draw_header(
            ui,
            id,
            "header-input",
            &painter,
            &g,
            &scratch,
            cols,
            cfg.resizable,
            cfg.columns_menu_title,
            &mut state.columns,
            &mut state.sort,
            &mut events.sort_changed,
            &mut events.columns_changed,
            theme,
            accessibility,
        );
    }

    // Header мог изменить запрошенный внешний sort в этом же кадре.
    let actions = state.prepared_actions_ready();
    let mut guarded_cfg = *cfg;
    if !actions {
        frame::guard_unprepared(
            &mut guarded_cfg.text_editable,
            &mut guarded_cfg.keyboard_nav,
            &mut guarded_cfg.copy_to_clipboard,
            &mut guarded_cfg.drag_rows,
            &mut guarded_cfg.accept_drops,
            &mut guarded_cfg.selection,
        );
    }
    let cfg = &guarded_cfg;

    // ── (8) Видимые строки. ─────────────────────────────────────────────
    // Popup может закрыться Enter/Esc при рисовании custom-контрола: тот же
    // key event не должен затем активировать строку или двигать курсор таблицы.
    let popup_owned_input = egui::Popup::is_any_open(ui.ctx());
    state.edit_drawn = false;
    let drag_from = draw_body(
        ui,
        id,
        &painter,
        body_rect,
        outer_rect,
        view,
        rows,
        ctx,
        vis_cols,
        col_xs,
        cols,
        cfg,
        theme,
        state,
        row_h,
        range,
        scroll_y,
        origin,
        actions,
        accessibility,
        events,
    );
    if actions {
        editor::finish_undrawn(view, rows, cols, state, range, ui.ctx(), events);
    }
    if events.cell_edit_interrupted.is_none() {
        events.cell_edit_interrupted = state.report_edit();
    }
    if let Some(src) = drag_from {
        start_row_drag(ui, id, view, rows, ctx, state, src);
        events.drag_started = Some(src);
    }
    events.dragging = cfg.drag_rows && dnd::own_drag_active(ui, id);
    events.body_rect = Some(body_rect);
    let mark = if cfg.accept_drops {
        let mark = drop_target(
            ui, id, view, rows, ctx, cfg, theme, state, body_rect, outer_rect, radius, row_h,
            origin, scroll_y, events,
        );
        if cfg.header
            && events.drop_hovering.is_none()
            && frame::header_drop_denied(ui, id, theme, &g, |payload, hover| {
                R::drag_label(ctx, payload, hover)
            })
        {
            events.drop_hovering = Some(false);
        }
        mark
    } else {
        None
    };

    // ── (9) Сетка + рамка + подсветка цели сброса. ──────────────────────
    frame::paint_chrome(
        &painter,
        &g,
        col_xs,
        &cfg.borders,
        cfg.header,
        theme,
        scroll_y,
        mark,
    );

    // ── (10) Скроллбар (по правой полоске). ─────────────────────────────
    frame::paint_scrollbar(ui, id, &painter, &g, theme, &mut state.scroll_row);

    // ── (11) Клавиатура. Гейт через флаг `keyboard_nav`.
    let has_focus = has_focus
        && !popup_owned_input
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.memory(|m| m.has_focus(id));
    if has_focus && n > 0 && cfg.keyboard_nav {
        crate::navigation::handle_keyboard(
            ui,
            view,
            rows,
            ctx,
            vis_cols,
            cfg,
            state,
            g.page_rows(),
            g.max_scroll_row,
            events,
        );
    }
    // Ctrl+A / Ctrl+C доступны независимо от `keyboard_nav`: у них
    // свои флаги (`Selection::Multi` для A, `copy_to_clipboard` для C).
    // Иначе выключение навигации молча ломало копирование.
    if actions && frame::shortcuts_armed(ui, id, has_focus, state.editing.is_some()) {
        if frame::select_all_pressed(ui, cfg.selection) {
            events.selection_changed |= crate::navigation::select_all(state, view);
        }
        if frame::copy_pressed(ui, cfg.copy_to_clipboard, !state.selection.is_empty()) {
            match crate::clipboard::copy_table_tsv(
                ui,
                view,
                rows,
                ctx,
                vis_cols,
                cols.len(),
                state,
                cfg,
            ) {
                Ok(truncated) => events.copy_truncated = truncated,
                Err(error) => events.copy_rejected = Some(error),
            }
        }
    }

    state.at_bottom = g.follow_tail(state.scroll_row, wheel_up, &mut state.tail_released);

    // ── (12) Снимок ключей выделения — для переноса при смене версии.
    if state.fifo_window.is_some() {
        // Позиции FIFO переносит сертификат окна, снимок не нужен.
        state.sel_keys.clear();
    } else {
        let TableState {
            sel_keys,
            selection,
            ..
        } = state;
        sel_keys.sync(selection, |i| crate::source::row_key(rows, i, ctx));
    }
    let keyed =
        |i: Option<usize>| i.and_then(|i| crate::source::row_key(rows, i, ctx).map(|k| (i, k)));
    state.cursor_key = keyed(state.cursor);
    let anchor = state.selection.anchor();
    state.anchor_key = if anchor == state.cursor {
        state.cursor_key
    } else {
        keyed(anchor)
    };
    state.layout_scratch = scratch;
}

/// Перенести выделение, курсор и якорь Shift-диапазона по ключам при смене
/// `rows_version`. Возвращает `true`, если выделение или курсор действительно
/// изменились (перенос одного якоря — не изменение). Якорь, чья строка исчезла,
/// встаёт на курсор.
///
/// Снимок ключей применяется, только пока он описывает **текущие**
/// выделение/курсор: если хост успел вызвать `select()` и т. п. после
/// снимка, его новое значение не затирается старыми ключами. Если все
/// выбранные строки по-прежнему на своих местах с теми же ключами — O(k),
/// без прохода по источнику; иначе проход O(n), память O(k). Неоднозначные
/// ключи не переносятся на произвольно выбранный объект.
fn remap_by_keys<C: ?Sized, R: TableRowCtx<C>, S: crate::TableSource<Row = R> + ?Sized>(
    rows: &S,
    ctx: &C,
    state: &mut TableState,
) -> bool {
    let sel_fresh = state.sel_keys.is_fresh(&state.selection);
    let cursor_snapshot = state.cursor_key.filter(|&(i, _)| state.cursor == Some(i));
    let anchor_snapshot = state
        .anchor_key
        .filter(|&(i, _)| state.selection.anchor() == Some(i));
    let still_there = |&(i, k): &(usize, u64)| crate::source::row_key(rows, i, ctx) == Some(k);
    if (!sel_fresh || state.sel_keys.entries().iter().all(still_there))
        && cursor_snapshot.as_ref().is_none_or(still_there)
        && anchor_snapshot.as_ref().is_none_or(still_there)
    {
        if !sel_fresh || !state.sel_keys.is_complete() {
            state.sel_keys.mark_stale();
        }
        return false;
    }
    let mut map: std::collections::HashMap<
        u64,
        (Option<usize>, bool),
        foldhash::fast::RandomState,
    > = std::collections::HashMap::with_hasher(foldhash::fast::RandomState::default());
    if sel_fresh {
        for &(_, key) in state.sel_keys.entries() {
            map.entry(key).or_insert((None, false));
        }
    }
    for (_, key) in cursor_snapshot.into_iter().chain(anchor_snapshot) {
        map.entry(key).or_insert((None, false));
    }
    for (i, r) in rows.iter().enumerate() {
        if let Some(k) = rows.key(i).or_else(|| r.key(ctx))
            && let Some((position, ambiguous)) = map.get_mut(&k)
        {
            if position.is_some() {
                *ambiguous = true;
            } else {
                *position = Some(i);
            }
        }
    }
    let unique = |key: &u64| {
        map.get(key)
            .and_then(|(position, ambiguous)| (!ambiguous).then_some(*position).flatten())
    };
    let mut changed = false;
    if sel_fresh {
        let mut next: Vec<usize> = state
            .sel_keys
            .entries()
            .iter()
            .filter_map(|(_, key)| unique(key))
            .collect();
        next.sort_unstable();
        next.dedup();
        if !state.selection.iter().eq(next.iter().copied()) {
            state.selection.replace(next);
            changed = true;
        }
    }
    if let Some((old, key)) = cursor_snapshot {
        let new = unique(&key);
        changed |= new != Some(old);
        state.cursor = new;
        if let Some(c) = new {
            state.selection.set_anchor(Some(c));
        }
    }
    if let Some(a) = anchor_snapshot.and_then(|(_, key)| unique(&key)) {
        state.selection.set_anchor(Some(a));
    }
    // Пары «строка — ключ» описывали прежний порядок: снимок собирается заново.
    state.sel_keys.clear();
    changed
}

// ─── Тело таблицы ──────────────────────────────────────────────────────

fn draw_body<C: ?Sized, R: TableRowCtx<C>, S: crate::TableSource<Row = R> + ?Sized>(
    ui: &mut Ui,
    id: Id,
    painter: &egui::Painter,
    rect: Rect,
    outer_rect: Rect,
    view: ViewRef<'_>,
    rows: &S,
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
    actions: bool,
    accessibility: bool,
    events: &mut TableEvents,
) -> Option<usize> {
    // Изолируем auto-id пользовательских контролов от UI потребителя:
    // число видимых ячеек и переключение AccessKit/edit не меняют следующий host-id.
    let body_clip = rect.intersect(ui.clip_rect());
    let mut body_ui = ui.new_child(
        egui::UiBuilder::new()
            .scope_id(id.with("body-input"))
            .accessibility_parent(id)
            .max_rect(rect),
    );
    paint::with_clip_rect(&mut body_ui, body_clip, |ui| {
        let body_clip = ui.clip_rect();
        // Отдельный Ui строки нужен для accessibility-иерархии. Без неё
        // явные id и временный clip дают тот же ввод без аллокации UiStack.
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
            ui.set_clip_rect(body_clip);
            let Some(src_i) = view.get(display_i) else {
                continue;
            };
            // От `origin` — малые числа при любом числе строк (display_i ≥ origin).
            let y0 = rect.top() + (display_i - origin) as f32 * row_h - scroll_y;
            let y1 = y0 + row_h;
            if y1 <= rect.top() || y0 >= rect.bottom() {
                continue;
            }
            let row_rect =
                Rect::from_min_max(Pos2::new(rect.left(), y0), Pos2::new(rect.right(), y1));
            let Some(row) = rows.get(src_i) else {
                continue;
            };
            let row_style = row.row_style(ctx).unwrap_or_default();
            let base_bg = paint::row_base_bg(display_i, row_style.bg, cfg.row_bg, theme);

            // У keyed-строк identity не зависит от версии/индекса: append или
            // фильтрация между press/release не должны терять клик. Другой key
            // не наследует pointer ownership удалённой строки. Без key от
            // подмены записи на том же индексе защищают версия, явный
            // `invalidate_view` и усечение; дописанный хвост прежних строк не
            // двигает и клик не отменяет.
            let row_id = if let Some(key) = crate::source::row_key(rows, src_i, ctx) {
                id.with(("keyed-row", state.source_identity, key))
            } else {
                id.with((
                    "row",
                    src_i,
                    state.seen_version,
                    state.view_epoch,
                    state.shrink_epoch,
                ))
            };
            let row_clip = crate::layout::rounded_clip_rect(
                row_rect.intersect(rect),
                outer_rect,
                cfg.corner_radius,
            )
            .intersect(ui.clip_rect());
            if !row_clip.is_positive() {
                continue;
            }
            let mut row_ui = accessibility.then(|| {
                ui.new_child(
                    egui::UiBuilder::new()
                        .scope_id(row_id.with("input"))
                        .accessibility_parent(id)
                        .max_rect(row_rect),
                )
            });
            let ui = row_ui.as_mut().unwrap_or(ui);
            ui.set_clip_rect(row_clip);
            let body_painter = body_painter.with_clip_rect(row_clip);
            let row_resp = ui.interact(
                row_rect,
                row_id,
                if actions {
                    Sense::click_and_drag()
                } else {
                    Sense::hover()
                },
            );
            let is_selected = state.is_selected(src_i);
            let is_hover = hover_pos.is_some_and(|p| row_clip.contains(p));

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

            if actions && row_resp.clicked() {
                handle_row_click(state, view, cfg.selection, src_i, modifiers, events);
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
            if actions && row_resp.double_clicked() {
                events.double_clicked = Some(src_i);
                // Инлайн-редактирование: редактируемая Text-ячейка под курсором.
                if cfg.text_editable
                    && state.editing.is_none()
                    && state.pending_edit.is_none()
                    && events.cell_edit_interrupted.is_none()
                    && let Some(p) = row_resp.interact_pointer_pos()
                    && let Some(slot) =
                        (0..vis_cols.len()).find(|&s| p.x >= col_xs[s] && p.x < col_xs[s + 1])
                {
                    let c = vis_cols[slot];
                    if matches!(row.cell_kind(ctx, c), CellKind::Text)
                        && row.cell_enabled(ctx, c)
                        && row.cell_editable(ctx, c)
                    {
                        let mut initial = String::new();
                        row.cell(ctx, c, &mut initial);
                        let _ = state.start_editing(src_i, c, initial);
                        editor::validate(
                            rows,
                            ctx,
                            state.seen_version.unwrap_or_default(),
                            cols,
                            cfg,
                            state,
                        );
                        if events.cell_edit_interrupted.is_none() {
                            events.cell_edit_interrupted = state.report_edit();
                        }
                    }
                }
            }
            if actions
                && row_resp.secondary_clicked()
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
                let cell_clip = cell_rect.intersect(row_clip);
                if !cell_clip.is_positive() {
                    continue;
                }
                let cell_style = row.cell_style(ctx, c).unwrap_or_default();
                let cell_hovered = is_hover && hover_pos.is_some_and(|p| cell_rect.contains(p));
                let custom_tooltip = cell_hovered && row.has_hover_ui(ctx, c);
                let hover_text = cell_hovered.then(|| row.hover_text(ctx, c)).flatten();
                // Ячейка под мышью: событие наружу + подсказка строки.
                if cell_hovered {
                    events.hovered = Some((src_i, c));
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
                let pad = col.content_padding(x1 - x0);
                let content_rect =
                    Rect::from_min_max(Pos2::new(x0 + pad, y0), Pos2::new(x1 - pad, y1));
                // `Ui` на ячейку — только тем колонкам, где его могут взять.
                let custom = row.has_cell_ui(ctx, c) && {
                    let mut custom_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .scope_id(row_id.with(("custom-cell", c)))
                            .max_rect(content_rect)
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );
                    custom_ui.set_clip_rect(cell_clip);
                    if !actions || !row.cell_enabled(ctx, c) {
                        custom_ui.disable();
                    }
                    row.cell_ui(ctx, c, &mut custom_ui)
                };
                if custom {
                    if slot == 0 {
                        cell_buf.clear();
                        row.cell(ctx, c, &mut cell_buf);
                        paint::row_semantics(
                            ui,
                            &row_resp,
                            &cell_buf,
                            state.is_selected(src_i),
                            display_i,
                            view.len(),
                            None,
                            None,
                            accessibility,
                        );
                    }
                    continue;
                }

                if actions
                    && row.cell_enabled(ctx, c)
                    && matches!(kind, CellKind::Text)
                    && state.editing == Some((src_i, c))
                {
                    if slot == 0 {
                        paint::row_semantics(
                            ui,
                            &row_resp,
                            &state.edit_buf,
                            state.is_selected(src_i),
                            display_i,
                            view.len(),
                            None,
                            None,
                            accessibility,
                        );
                    }

                    state.edit_drawn = true;
                    let edit_rect = Rect::from_min_max(
                        Pos2::new(x0 + 2.0, y0 + 1.0),
                        Pos2::new(x1 - 2.0, y1 - 1.0),
                    );
                    let outcome = paint::cell_editor(
                        ui,
                        &body_painter,
                        id.with(("edit-session", state.edit_session)),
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
                            state.stop_editing();
                        }
                        EditOutcome::Cancel => state.stop_editing(),
                    }
                    continue;
                }

                cell_buf.clear();
                let texture = if matches!(kind, CellKind::Text | CellKind::Icon) {
                    row.cell_texture(ctx, c)
                } else {
                    None
                };
                let text_layout = crate::CellTextLayout::new(
                    ui,
                    paint::cell_text_width(
                        body_painter.clip_rect(),
                        cell_rect,
                        x0 + pad,
                        x1 - pad,
                        row_h,
                        kind == CellKind::Text && texture.is_some(),
                    ),
                    font,
                );
                row.cell_display(ctx, c, &text_layout, &mut cell_buf);
                if slot == 0 {
                    paint::row_semantics(
                        ui,
                        &row_resp,
                        &cell_buf,
                        state.is_selected(src_i),
                        display_i,
                        view.len(),
                        None,
                        None,
                        accessibility,
                    );
                }
                let mut spans = std::mem::take(&mut state.cell_spans);
                spans.clear();
                row.cell_display_spans(ctx, c, &text_layout, &mut spans);
                // Отключаем настоящий egui-контрол, включая AccessKit/клавиатуру,
                // сохраняя его id, размеры и отдельную подсказку причины.
                let disabled = (!row.cell_enabled(ctx, c)).then(|| {
                    ui.new_child(
                        egui::UiBuilder::new()
                            .scope_id(row_id.with(("disabled-cell", c)))
                            .max_rect(cell_rect)
                            .disabled(),
                    )
                });
                debug_assert!(
                    disabled
                        .as_ref()
                        .is_none_or(|cell_ui| !cell_ui.is_enabled())
                );
                let mut cell_painter = body_painter.clone();
                if disabled.is_some() {
                    cell_painter.multiply_opacity(0.45);
                }
                let hit = paint::draw_cell_spans_with_tooltip(
                    disabled.as_ref().unwrap_or(ui),
                    &cell_painter,
                    row_id.with(("cell", c)),
                    kind,
                    &cell_buf,
                    texture,
                    x0 + pad,
                    x1 - pad,
                    cell_rect,
                    row_h,
                    col.align,
                    font,
                    cell_fg,
                    theme,
                    cell_hovered,
                    &spans,
                    !(custom_tooltip || hover_text.is_some()),
                    &cfg.access_labels,
                );
                if disabled.is_some() && matches!(kind, CellKind::Checkbox(_)) {
                    debug_assert!(
                        !ui.ctx()
                            .read_response(row_id.with(("cell", c)).with("chk"))
                            .expect("drawn checkbox")
                            .enabled(),
                        "disabled checkbox was re-enabled"
                    );
                }
                state.cell_spans = spans;
                // Подсказка принадлежит реальному контролу; отдельный hover-widget
                // перекрывается Button/Checkbox и никогда не получает hovered().
                if cell_hovered {
                    let control = match kind {
                        CellKind::Button | CellKind::ActionLink => {
                            Some(row_id.with(("cell", c)).with("btn"))
                        }
                        CellKind::Checkbox(_) => Some(row_id.with(("cell", c)).with("chk")),
                        _ => None,
                    };
                    let mut response = control
                        .and_then(|id| ui.ctx().read_response(id))
                        .filter(|response| response.hovered())
                        .unwrap_or_else(|| row_resp.clone());
                    response.rect = cell_rect;
                    if custom_tooltip {
                        response.on_hover_ui(|tooltip_ui| row.hover_ui(ctx, c, tooltip_ui));
                    } else if let Some(text) = hover_text {
                        response.on_hover_text(text);
                    }
                }
                if actions && hit.toggled {
                    events.checkbox_toggled = Some((src_i, c));
                }
                if actions && hit.clicked {
                    events.cell_clicked = Some((src_i, c));
                }
            }
            // Строка в правке уже подписана текстом поля.
            if accessibility && state.editing.is_none_or(|(i, _)| i != src_i) {
                let texts: Vec<String> = vis_cols
                    .iter()
                    .map(|&c| {
                        cell_buf.clear();
                        row.cell(ctx, c, &mut cell_buf);
                        cell_buf.clone()
                    })
                    .collect();
                let cursor = ui.memory(|m| m.has_focus(id)) && state.cursor == Some(src_i);
                let cells = texts.iter().map(String::as_str);
                paint::row_details(ui, id, row_resp.id, cursor, cells);
            }
        }
        ui.set_clip_rect(body_clip);
        drag_from
    })
}

// ─── Перетаскивание строк ──────────────────────────────────────────────

/// Начать перетаскивание со строки `src`: payload — выделение (в порядке
/// отображения, только прошедшие фильтр строки), если строку взяли из
/// него, иначе одна эта строка. Запоминает происхождение, версию строк и
/// ключи перетаскиваемых (для пересборки строк посреди drag).
fn start_row_drag<C: ?Sized, R: TableRowCtx<C>, S: crate::TableSource<Row = R> + ?Sized>(
    ui: &Ui,
    id: Id,
    view: ViewRef<'_>,
    rows: &S,
    ctx: &C,
    state: &mut TableState,
    src: usize,
) {
    let (items, origin) = if state.is_selected(src) {
        let identity_len = match view {
            ViewRef::Identity(n) => Some(n),
            _ => None,
        };
        if let Some(n) = identity_len
            && state.selection.len() >= RowRanges::MIN_SELECTION
        {
            // Большое выделение без фильтра и сортировки: отрезки вместо
            // вектора и замороженной копии на миллион индексов.
            let ranges = RowRanges::new(state.selection.ranges().filter_map(|r| {
                let r = r.start..r.end.min(n);
                (r.start < r.end).then_some(r)
            }));
            let mut frozen = MultiSelection::default();
            frozen.replace_ranges(ranges.ranges().iter().cloned());
            (DragItems::RowRanges(ranges), DragOrigin::Selection(frozen))
        } else {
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
            let mut frozen = MultiSelection::default();
            frozen.replace(v.iter().copied());
            (DragItems::Rows(v), DragOrigin::Selection(frozen))
        }
    } else {
        (DragItems::Rows(vec![src]), DragOrigin::Single(src))
    };
    // Первая строка без ключа обрывает сбор — у таблиц без `key` это O(1).
    let keys =
        DragKeys::collect(payload_rows(&items).map(|i| crate::source::row_key(rows, i, ctx)));
    state.drag_origin = Some(OwnDrag {
        source_identity: state.source_identity,
        fifo_window: state.fifo_window,
        origin,
        version: state.seen_version.unwrap_or_default(),
        keys,
    });
    DragAndDrop::set_payload(ui.ctx(), RowDragPayload { source: id, items });
}

/// Строки таблицы из payload источника (без вектора для отрезков).
fn payload_rows(items: &DragItems) -> Box<dyn Iterator<Item = usize> + '_> {
    match items {
        DragItems::Rows(v) => Box::new(v.iter().copied()),
        DragItems::RowRanges(r) => Box::new(r.iter()),
        DragItems::Nodes(_) => Box::new(std::iter::empty()),
    }
}

/// Строка `src` перетаскивается этой таблицей (`own` — payload наш).
///
/// Пока `rows_version` тот же, что на начало drag, — по происхождению
/// (O(1)); сменился (потребитель пересобрал строки) — индексы уже чужие,
/// своё узнаётся по ключам [`TableRowCtx::key`], а без ключей не
/// узнаётся вовсе. Payload, положенный от имени таблицы кодом
/// потребителя (происхождения нет), — поиском в payload.
fn is_own_row<C: ?Sized, R: TableRowCtx<C>, S: crate::TableSource<Row = R> + ?Sized>(
    state: &TableState,
    rows: &S,
    ctx: &C,
    payload: &RowDragPayload,
    src: usize,
) -> bool {
    match &state.drag_origin {
        Some(d) if d.source_identity != state.source_identity => false,
        Some(d) if state.seen_version == Some(d.version) && state.fifo_window == d.fifo_window => {
            match &d.origin {
                DragOrigin::Single(s) => *s == src,
                DragOrigin::Selection(frozen) => frozen.contains(src),
            }
        }
        Some(d) => d.keys.as_ref().is_some_and(|keys| {
            crate::source::row_key(rows, src, ctx).is_some_and(|k| keys.contains(k))
        }),
        None => payload.contains_row(src),
    }
}

/// Цель сброса над телом таблицы: события `drop_*`, курсор, подпись у
/// указателя, отметка для подсветки. Нельзя сбросить на свою
/// перетаскиваемую строку, на строку с `accepts_drop == false` и в пустое
/// место при `accepts_drop_empty == false` (курсор `NoDrop`, отметка
/// «нельзя», ни `drop_allowed()`, ни `dropped`). Общий хвост разбора — в
/// [`dnd::resolve_drop`].
fn drop_target<C: ?Sized, R: TableRowCtx<C>, S: crate::TableSource<Row = R> + ?Sized>(
    ui: &Ui,
    id: Id,
    view: ViewRef<'_>,
    rows: &S,
    ctx: &C,
    cfg: &TableConfig,
    theme: &TableTheme,
    state: &TableState,
    body_rect: Rect,
    outer_rect: Rect,
    radius: f32,
    row_h: f32,
    origin: usize,
    scroll_y: f32,
    events: &mut TableEvents,
) -> Option<DropMark> {
    let frame = dnd::probe_drop_rounded(
        ui,
        body_rect,
        outer_rect,
        radius,
        row_h,
        origin,
        scroll_y,
        view.len(),
    )?;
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
    let resolved = dnd::resolve_drop(
        ui,
        id,
        theme,
        cfg.drop_highlight,
        &frame,
        position,
        rect,
        allowed,
        rect.left(),
        || {
            R::drag_label(
                ctx,
                payload,
                DropHover {
                    row: row.and_then(|s| rows.get(s).map(|r| (r, s))),
                    position,
                    allowed,
                },
            )
        },
    );
    events.drop_hovering = Some(allowed);
    if allowed {
        events.drop_payload = resolved.payload;
        if resolved.released {
            events.dropped = true;
            events.dropped_on = row;
        }
        if let Some(src) = row {
            events.drop_hover = Some((src, rect));
            events.drop_position = Some(resolved.position);
        }
    }
    resolved.mark
}

fn handle_row_click(
    state: &mut TableState,
    view: ViewRef<'_>,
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
                crate::navigation::select_display_range(
                    state,
                    view,
                    src_i,
                    modifiers.ctrl || modifiers.command,
                )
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
