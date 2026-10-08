//! Выделение в видимом порядке и клавиатурная навигация дерева.
use crate::arena::{NodeId, TreeArena, TreeNodeCtx};
use crate::state::{EditOrigin, FlatRow, TreeState};
use crate::widget::{TreeConfig, TreeEvents, set_expanded};
use egui::{Key, Ui};
use egui_vtable::{CellKind, ColumnDef, Selection, paint};

// ─── Выделение / клавиатура ──────────────────────────────────────────

pub(crate) fn handle_click<T>(
    arena: &TreeArena<T>,
    state: &mut TreeState,
    mode: Selection,
    id: NodeId,
    modifiers: egui::Modifiers,
    flat: &[FlatRow],
    events: &mut TreeEvents,
) {
    let changed = match mode {
        Selection::None => return,
        Selection::Single => select_one(state, id),
        Selection::Multi => {
            if modifiers.shift {
                let anchor = visible_anchor(arena, flat, state.anchor, id);
                state.range_select_via_flat(flat, anchor, id, modifiers.command || modifiers.ctrl)
            } else if modifiers.command || modifiers.ctrl {
                state.toggle_selection(id)
            } else {
                select_one(state, id)
            }
        }
    };
    if changed {
        events.selection_changed = true;
    }
}

/// Скрытый anchor разрешается в ближайшего видимого предка; не теряем
/// hidden selection только из-за collapse/filter.
fn visible_anchor<T>(
    arena: &TreeArena<T>,
    flat: &[FlatRow],
    anchor: Option<NodeId>,
    fallback: NodeId,
) -> NodeId {
    let mut current = anchor;
    while let Some(node) = current {
        if flat.iter().any(|r| r.node == node) {
            return node;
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

/// Позиция курсора в плоском виде с кэшем по `(курсор, поколение)`.
fn cursor_display(state: &mut TreeState, flat: &[FlatRow]) -> Option<usize> {
    let cur = state.cursor?;
    let generation = state.flat.generation;
    if let Some((c, g, d)) = state.cursor_disp
        && c == cur
        && g == generation
        && flat.get(d).is_some_and(|r| r.node == cur)
    {
        return Some(d);
    }
    let d = flat.iter().position(|r| r.node == cur)?;
    state.cursor_disp = Some((cur, generation, d));
    Some(d)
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
            let anchor = visible_anchor(arena, flat, state.anchor, id);
            state.range_select_via_flat(flat, anchor, id, additive)
        }
        Selection::Single | Selection::Multi => select_one(state, id),
    };
    if changed {
        events.selection_changed = true;
    }
    state.cursor = Some(id);
    state.cursor_disp = Some((id, state.flat.generation, disp));
    let d = disp as f64;
    if d < state.scroll_row {
        state.scroll_row = d.clamp(0.0, max_scroll_row);
    } else if d > state.scroll_row + page_rows as f64 - 1.0 {
        state.scroll_row = (d - (page_rows as f64 - 1.0)).clamp(0.0, max_scroll_row);
    }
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
        && ui.input(|i| i.key_pressed(Key::F2))
        && let Some(cur) = state.cursor
        && let Some(node) = arena.get(cur)
        && let Some(&c) = vis_cols.iter().find(|&&c| {
            matches!(node.data().cell_kind(ctx, c), CellKind::Text)
                && node.data().cell_editable(ctx, c)
        })
    {
        let mut initial = String::new();
        node.data().cell(ctx, c, &mut initial);
        if state.start_editing(cur, c, initial.clone()) {
            state.edit_origin = Some(EditOrigin {
                arena: arena.instance_id(),
                node: cur,
                col: c,
                original: initial,
                key: node.data().key(ctx),
            });
        }
    }
}
