//! Выделение в видимом порядке и клавиатурная навигация дерева.
use crate::arena::{NodeId, TreeArena, TreeNodeCtx};
use crate::state::{FlatRow, TreeState};
use crate::widget::{TreeConfig, TreeEvents, set_expanded};
use egui::{Key, Ui};
use egui_mods_core::nav;
use egui_vtable::{CellKind, ColumnDef, Selection, paint};

// ─── Выделение / клавиатура ──────────────────────────────────────────

pub(crate) fn handle_click<T>(
    arena: &TreeArena<T>,
    state: &mut TreeState,
    mode: Selection,
    id: NodeId,
    display: usize,
    modifiers: egui::Modifiers,
    flat: &[FlatRow],
    events: &mut TreeEvents,
) {
    let changed = match mode {
        Selection::None => return,
        Selection::Single => select_one_at(state, id, display),
        Selection::Multi => {
            if modifiers.shift {
                let from = visible_anchor(arena, state, flat, display);
                state.range_select_positions(
                    flat,
                    from,
                    display,
                    modifiers.command || modifiers.ctrl,
                )
            } else if modifiers.command || modifiers.ctrl {
                let changed = state.toggle_selection(id);
                state.remember_anchor_position(id, display);
                changed
            } else {
                select_one_at(state, id, display)
            }
        }
    };
    if changed {
        events.selection_changed = true;
    }
}

/// Позиция якоря в плоском виде. Скрытый anchor разрешается в ближайшего
/// видимого предка (не теряем hidden selection только из-за collapse/filter);
/// нет ни якоря, ни видимого предка — `fallback`. Позиция берётся из кэша
/// якоря, поиск O(n) — только когда вид пересобран.
fn visible_anchor<T>(
    arena: &TreeArena<T>,
    state: &mut TreeState,
    flat: &[FlatRow],
    fallback: usize,
) -> usize {
    let mut current = state.anchor;
    while let Some(node) = current {
        if let Some(pos) = state.anchor_position(flat, node) {
            return pos;
        }
        current = arena.get(node).and_then(|n| n.parent());
    }
    fallback
}

/// Выделить один узел; `true`, если состав изменился.
fn select_one(state: &mut TreeState, id: NodeId) -> bool {
    let changed = !state.is_selected(id) || state.selection.len() != 1;
    state.select(id);
    changed
}

/// [`select_one`] для узла на известной позиции вида: якорь и курсор
/// запоминают позицию, следующий Shift+click не ищет их по виду.
fn select_one_at(state: &mut TreeState, id: NodeId, display: usize) -> bool {
    let changed = select_one(state, id);
    state.remember_anchor_position(id, display);
    state.cursor_disp = Some((id, state.flat.generation, display));
    changed
}

/// Позиция курсора в плоском виде с кэшем по `(курсор, поколение)`.
fn cursor_display(state: &mut TreeState, flat: &[FlatRow]) -> Option<usize> {
    let cur = state.cursor?;
    nav::cached_position(
        &mut state.cursor_disp,
        cur,
        state.flat.generation,
        |d| flat.get(d).is_some_and(|r| r.node == cur),
        || flat.iter().position(|r| r.node == cur),
    )
}

/// Перевести курсор на строку `disp` плоского вида с выделением по режиму
/// (Shift в `Multi` — диапазон от якоря) и докруткой.
#[allow(clippy::too_many_arguments)]
fn move_cursor<T>(
    arena: &TreeArena<T>,
    state: &mut TreeState,
    cfg: &TreeConfig,
    flat: &[FlatRow],
    disp: usize,
    shift: bool,
    additive: bool,
    page_rows: usize,
    max_scroll_row: f64,
    events: &mut TreeEvents,
) {
    let Some(row) = flat.get(disp) else {
        return;
    };
    let id = row.node;
    let changed = match cfg.selection {
        Selection::None => false,
        Selection::Multi if shift => {
            let from = visible_anchor(arena, state, flat, disp);
            state.range_select_positions(flat, from, disp, additive)
        }
        Selection::Single | Selection::Multi => select_one(state, id),
    };
    if changed {
        events.selection_changed = true;
    }
    state.cursor = Some(id);
    state.cursor_disp = Some((id, state.flat.generation, disp));
    nav::ensure_visible(&mut state.scroll_row, disp, page_rows, max_scroll_row);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_keys<C: ?Sized, T: TreeNodeCtx<C>>(
    ui: &mut Ui,
    arena: &mut TreeArena<T>,
    ctx: &C,
    vis_cols: &[usize],
    cols: &[ColumnDef],
    cfg: &TreeConfig,
    state: &mut TreeState,
    flat: &[FlatRow],
    page_rows: usize,
    max_scroll_row: f64,
    filtering: bool,
    events: &mut TreeEvents,
) {
    let n = flat.len();
    let modifiers = ui.input(|i| i.modifiers);
    let shift = modifiers.shift;
    let additive = modifiers.command || modifiers.ctrl;
    if paint::nav_key_pressed(ui) {
        let cur = cursor_display(state, flat);
        let target = ui.input(|i| nav::nav_target(i, cur, n, page_rows));
        if let Some(d) = target {
            move_cursor(
                arena,
                state,
                cfg,
                flat,
                d,
                shift,
                additive,
                page_rows,
                max_scroll_row,
                events,
            );
        }
    }

    // → : свёрнутый — раскрыть; раскрытый — к первому ребёнку.
    // ← : раскрытый — свернуть; свёрнутый — к родителю.
    let right = ui.input(|i| i.key_pressed(Key::ArrowRight));
    let left = ui.input(|i| i.key_pressed(Key::ArrowLeft));
    if (right || left)
        && let Some(cur) = state.cursor
        && let Some(d) = cursor_display(state, flat)
    {
        let row = flat[d];
        if right && row.expandable {
            if row.expanded {
                if flat.get(d + 1).is_some_and(|r| r.depth > row.depth) {
                    move_cursor(
                        arena,
                        state,
                        cfg,
                        flat,
                        d + 1,
                        false,
                        false,
                        page_rows,
                        max_scroll_row,
                        events,
                    );
                }
            } else {
                set_expanded(arena, state, filtering, flat, cur, Some(true), events);
            }
        } else if left {
            if row.expandable && row.expanded {
                set_expanded(arena, state, filtering, flat, cur, Some(false), events);
            } else if let Some(parent) = arena.get(cur).and_then(|n| n.parent())
                && let Some(pd) = flat[..d].iter().rposition(|r| r.node == parent)
            {
                move_cursor(
                    arena,
                    state,
                    cfg,
                    flat,
                    pd,
                    false,
                    false,
                    page_rows,
                    max_scroll_row,
                    events,
                );
            }
        }
    }
    // Раскрытие выше могло сделать принятый prepared flat устаревшим.
    // Другие команды этого же кадра не используют прежнюю интерпретацию.
    if !state.prepared_actions_ready(arena, cols) {
        return;
    }
    if ui.input(|i| i.key_pressed(Key::Enter))
        && let Some(cur) = state.cursor
    {
        events.activated = Some(cur);
    }
    // F2 → редактирование первой видимой редактируемой Text-ячейки курсора.
    if cfg.text_editable
        && state.editing.is_none()
        && state.pending_edit.is_none()
        && events.cell_edit_interrupted.is_none()
        && ui.input(|i| i.key_pressed(Key::F2))
        && let Some(cur) = state.cursor
        && let Some(node) = arena.get(cur)
        && let Some(c) = nav::first_editable_column(vis_cols, |c| {
            matches!(node.data().cell_kind(ctx, c), CellKind::Text)
                && node.data().cell_editable(ctx, c)
        })
    {
        let _ = crate::editor::open(arena, ctx, state, cur, c);
        if events.cell_edit_interrupted.is_none() {
            events.cell_edit_interrupted = state.report_edit();
        }
    }
}
