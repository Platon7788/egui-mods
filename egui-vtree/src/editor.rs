//! Identity и жизненный цикл инлайн-редактора дерева (пара к `editor` таблицы:
//! те же причины прерывания, тот же порядок проверок).
use crate::arena::{NodeId, TreeArena, TreeNodeCtx};
use crate::state::{EditOrigin, TreeState, ViewRow};
use crate::{TreeConfig, TreeEvents};
use egui_mods_core::clipper::VisibleRange;
use egui_vtable::{CellEditInterruptionReason as Reason, CellKind, ColumnDef};

/// Ключ узла встречается в арене больше одного раза: по такому ключу
/// потребитель не восстановит правку (`AmbiguousIdentity`, как у таблицы).
/// O(слотов); зовётся один раз при открытии редактора.
fn key_is_ambiguous<C: ?Sized, T: TreeNodeCtx<C>>(arena: &TreeArena<T>, ctx: &C, key: u64) -> bool {
    arena
        .mask_where(|_, data| data.key(ctx) == Some(key))
        .iter()
        .filter(|&&same| same)
        .take(2)
        .count()
        > 1
}

/// Открыть редактор ячейки `(node, col)` с текущим текстом: текст, ключ и
/// identity фиксируются сразу. `false` — слот занят (активная или не забранная
/// правка), счётчик сессий исчерпан либо узла нет. Неоднозначный ключ
/// немедленно прерывает правку с сохранением draft.
pub(crate) fn open<C: ?Sized, T: TreeNodeCtx<C>>(
    arena: &TreeArena<T>,
    ctx: &C,
    state: &mut TreeState,
    node: NodeId,
    col: usize,
) -> bool {
    let Some(n) = arena.get(node) else {
        return false;
    };
    let data = n.data();
    let mut initial = String::new();
    data.cell(ctx, col, &mut initial);
    if !state.start_editing(node, col, initial.clone()) {
        return false;
    }
    let key = data.key(ctx);
    state.edit_origin = Some(EditOrigin {
        arena: arena.instance_id(),
        node,
        col,
        original: initial,
        key,
    });
    if key.is_some_and(|key| key_is_ambiguous(arena, ctx, key)) {
        state.interrupt_edit(Reason::AmbiguousIdentity);
    }
    true
}

/// Отмена редактора, который не может быть нарисован (см. таблицу).
pub(crate) fn validate<C: ?Sized, T: TreeNodeCtx<C>>(
    arena: &TreeArena<T>,
    ctx: &C,
    cols: &[ColumnDef],
    cfg: &TreeConfig,
    state: &mut TreeState,
) {
    let Some((node, col)) = state.editing else {
        return;
    };
    let ok = cfg.text_editable
        && col < cols.len()
        && arena.get(node).is_some_and(|n| {
            matches!(n.data().cell_kind(ctx, col), CellKind::Text)
                && n.data().cell_editable(ctx, col)
        });
    if !ok {
        let reason = if !arena.contains(node) || col >= cols.len() {
            Reason::MissingCell
        } else {
            Reason::PermissionChanged
        };
        state.interrupt_edit(reason);
        return;
    }
    // Буфер из состояния: `String` на кадр не аллоцируется (только при открытии).
    let mut current = std::mem::take(&mut state.edit_scratch);
    current.clear();
    let data = arena.get(node).expect("проверен живой узел").data();
    data.cell(ctx, col, &mut current);
    if let Some(origin) = &state.edit_origin {
        let verdict =
            if origin.arena != arena.instance_id() || origin.node != node || origin.col != col {
                Some(Reason::IdentityChanged)
            } else if origin.original != current {
                Some(Reason::SourceChanged)
            } else {
                None
            };
        if let Some(reason) = verdict {
            state.interrupt_edit(reason);
        }
    } else {
        // Редактор запущен публичным `start_editing`: identity фиксируется на
        // первой проверке, как у таблицы (там же — проверка неоднозначного ключа).
        let key = data.key(ctx);
        state.edit_origin = Some(EditOrigin {
            arena: arena.instance_id(),
            node,
            col,
            original: current.clone(),
            key,
        });
        if key.is_some_and(|key| key_is_ambiguous(arena, ctx, key)) {
            state.interrupt_edit(Reason::AmbiguousIdentity);
        }
    }
    state.edit_scratch = current;
}

/// Редактор, не нарисованный в кадре, не висит вечно: только что открытый
/// за экраном — докрутка (или отмена, если узла нет в плоском виде или
/// колонка скрыта); уже открытый ушёл с экрана (прокрутка, свёрнут
/// родитель, фильтр) — коммит.
pub(crate) fn finish_undrawn<T>(
    flat: &[ViewRow],
    arena: &TreeArena<T>,
    cols: &[ColumnDef],
    state: &mut TreeState,
    range: VisibleRange,
    repaint: &egui::Context,
    events: &mut TreeEvents,
) {
    let Some((node, col)) = state.editing else {
        return;
    };
    if state.edit_drawn {
        return;
    }
    if !arena.contains(node) || col >= cols.len() {
        state.interrupt_edit(Reason::MissingCell);
        return;
    }
    if state.edit_focus_pending {
        let pos = flat.iter().position(|r| r.node == node);
        if !state.is_column_hidden(col) && !range.is_empty() && pos.is_some() {
            state.scroll_to = Some(node);
            // Прокрутка применится на следующем кадре: без запроса кадр не придёт.
            // Строка уже в диапазоне, но не нарисована (её срезал родитель) —
            // прокрутка ничего не сдвинет: кадр не просим, иначе цикл в простое.
            if pos.is_some_and(|p| p < range.first || p >= range.last) {
                repaint.request_repaint();
            }
        } else {
            state.interrupt_edit(Reason::MissingCell);
        }
        return;
    }
    let value = std::mem::take(&mut state.edit_buf);
    events.cell_edit_committed = Some((node, col, value));
    state.stop_editing();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TreeNode, TreeState};

    struct N(Option<u64>, &'static str);
    impl TreeNode for N {
        fn cell(&self, _col: usize, out: &mut String) {
            out.clear();
            out.push_str(self.1);
        }
        fn cell_editable(&self, _col: usize) -> bool {
            true
        }
        fn key(&self) -> Option<u64> {
            self.0
        }
    }

    #[test]
    fn open_captures_identity_and_refuses_an_occupied_slot() {
        let mut arena = TreeArena::new();
        let a = arena.add_root(N(Some(1), "a"));
        let mut state = TreeState::new();
        assert!(open(&arena, &(), &mut state, a, 0));
        let origin = state.edit_origin.as_ref().expect("origin");
        assert_eq!((origin.node, origin.col, origin.key), (a, 0, Some(1)));
        assert_eq!(origin.original, "a");
        assert!(state.is_editing());
        assert!(!open(&arena, &(), &mut state, a, 0), "слот занят");
    }

    #[test]
    fn duplicate_key_interrupts_with_ambiguous_identity_and_keeps_the_draft() {
        let mut arena = TreeArena::new();
        let a = arena.add_root(N(Some(7), "a"));
        let _b = arena.add_root(N(Some(7), "b"));
        let mut state = TreeState::new();
        assert!(open(&arena, &(), &mut state, a, 0));
        assert!(!state.is_editing());
        let draft = state.take_edit_draft().expect("draft сохранён");
        assert_eq!(draft.reason, Reason::AmbiguousIdentity);
        assert_eq!((draft.draft.as_str(), draft.key), ("a", Some(7)));
    }

    #[test]
    fn nodes_without_a_key_never_count_as_ambiguous() {
        let mut arena = TreeArena::new();
        let a = arena.add_root(N(None, "a"));
        let _b = arena.add_root(N(None, "b"));
        let mut state = TreeState::new();
        assert!(open(&arena, &(), &mut state, a, 0));
        assert!(state.is_editing());
    }

    #[test]
    fn exhausted_session_counter_refuses_instead_of_panicking() {
        let mut arena = TreeArena::new();
        let a = arena.add_root(N(None, "a"));
        let mut state = TreeState::new();
        state.edit_session = u64::MAX;
        assert!(!state.start_editing(a, 0, String::new()));
        assert!(!open(&arena, &(), &mut state, a, 0));
        assert!(!state.is_editing());
    }
}
