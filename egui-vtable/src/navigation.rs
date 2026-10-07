//! Навигация по display-порядку и UI Shift-диапазоны.
use crate::index::ViewRef;
use crate::paint;
use crate::{CellKind, Selection, TableConfig, TableEvents, TableRowCtx, TableState};
use egui::{Key, Ui};

/// UI Shift следует отображению; публичный TableState::range_select_to остаётся
/// диапазоном исходных индексов для совместимости программного управления.
pub(crate) fn select_display_range(
    state: &mut TableState,
    view: ViewRef<'_>,
    target: usize,
    additive: bool,
) -> bool {
    let anchor = state.selection.anchor().unwrap_or(target);
    let Some(a) = view.position(anchor) else {
        // Скрытый якорь не задаёт display-диапазон: начать с target.
        if !additive {
            return state.selection.single(target);
        }
        state.selection.set_anchor(Some(target));
        return state.selection.range_add(target);
    };
    let Some(b) = view.position(target) else {
        return false;
    };
    if matches!(view, ViewRef::Identity(_)) {
        if !additive {
            return state.selection.range_to(target);
        }
        let changed = state.selection.range_add(target);
        state.selection.set_anchor(Some(anchor));
        return changed;
    }
    let (lo, hi) = (a.min(b), a.max(b));
    let previous = if additive {
        state.selection.ranges().collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let changed = state.selection.replace_ranges(
        previous.into_iter().chain(
            (lo..=hi)
                .filter_map(|position| view.get(position))
                .map(|src| src..src.saturating_add(1)),
        ),
    );
    state.selection.set_anchor(Some(anchor));
    changed
}

/// Ctrl+A охватывает весь текущий view; повтор без изменения не меняет event/gen.
pub(crate) fn select_all(state: &mut TableState, view: ViewRef<'_>) -> bool {
    let n = view.len();
    let unchanged = state.selection.len() == n
        && match view {
            ViewRef::Identity(n) => n == 0 || state.selection.ranges().eq(std::iter::once(0..n)),
            ViewRef::Mapped(..) | ViewRef::Fifo(..) => {
                view.iter().all(|src| state.selection.contains(src))
            }
        };
    if unchanged {
        return false;
    }
    match view {
        ViewRef::Identity(n) => state.selection.replace_range(0..n),
        ViewRef::Mapped(..) | ViewRef::Fifo(..) => state.selection.replace(view.iter()),
    }
    true
}

// ─── Клавиатура ────────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_keyboard<
    C: ?Sized,
    R: TableRowCtx<C>,
    S: crate::TableSource<Row = R> + ?Sized,
>(
    ui: &mut Ui,
    view: ViewRef<'_>,
    rows: &S,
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
                Selection::Multi if shift => select_display_range(
                    state,
                    view,
                    src,
                    ui.input(|i| i.modifiers.ctrl || i.modifiers.command),
                ),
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
        && state.pending_edit.is_none()
        && events.cell_edit_interrupted.is_none()
        && ui.input(|i| i.key_pressed(Key::F2))
        && let Some(cur) = state.cursor
        && let Some(row) = rows.get(cur)
        && let Some(&c) = vis_cols.iter().find(|&&c| {
            matches!(row.cell_kind(ctx, c), CellKind::Text) && row.cell_editable(ctx, c)
        })
    {
        let mut initial = String::new();
        row.cell(ctx, c, &mut initial);
        state.start_editing(cur, c, initial);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_million_selection_uses_intervals_and_repeat_does_not_bump() {
        let mut state = TableState::new();
        state.selection.single(5);
        state.selection.toggle(999_999);
        assert!(select_display_range(
            &mut state,
            ViewRef::Identity(1_000_000),
            999_997,
            true
        ));
        assert_eq!(
            state.selection.ranges().collect::<Vec<_>>(),
            [5..6, 999_997..1_000_000]
        );
        assert_eq!(state.selection.anchor(), Some(999_999));
        assert!(select_all(&mut state, ViewRef::Identity(1_000_000)));
        {
            let mut ranges = state.selection.ranges();
            assert_eq!(ranges.next(), Some(0..1_000_000));
            assert_eq!(ranges.next(), None);
        }
        let generation = state.selection.generation();
        assert!(!select_all(&mut state, ViewRef::Identity(1_000_000)));
        assert_eq!(state.selection.generation(), generation);
    }
}
