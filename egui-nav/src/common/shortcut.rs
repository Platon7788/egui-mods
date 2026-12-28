//! Сочетания клавиш пунктов: отбор кандидатов по модели и выбор пункта.
//! Сама политика разбора — общая с `egui-menu`
//! (`egui_mods_core::shortcut::consume_first`).

use egui::{Context, KeyboardShortcut};
use egui_mods_core::shortcut::{consume_first, has_shortcut_input};

use crate::model::NodeRef;
use crate::state::NavState;

use super::{activate, lookup::Lookup};

/// Есть ли в кадре ввод, на который вообще может сработать сочетание: без
/// него модель не обходится (вид в `Hidden` не строит `Lookup`).
pub(crate) fn has_input(ctx: &Context) -> bool {
    has_shortcut_input(ctx)
}

/// Съедает сочетание пункта этого кадра: выбирает пункт и возвращает его
/// действие (как клик). `lookup` — обход модели кадра вида.
///
/// Кандидаты — включённые видимые пункты с действием, у которых ни один
/// предок не выключен и не невидим (в модели: до них не добраться ни
/// кликом, ни клавиатурой). Раскрытие групп и пунктов и режим панели не
/// учитываются: сочетание работает и в свёрнутой группе, и в `Mini`/`Hidden`.
/// Контейнер (`Item::container`, без действия) — не кандидат: его сочетание
/// остаётся остальным виджетам. Второе в паре — взял ли пункт выбор
/// (`Item::selectable`).
pub(crate) fn consume<A: Clone>(
    ctx: &Context,
    lookup: &Lookup<'_, A>,
    state: &mut NavState,
) -> Option<(A, bool)> {
    if !has_input(ctx) {
        return None;
    }
    let nodes = lookup.nodes();
    let mut candidates: Vec<(KeyboardShortcut, usize)> = Vec::new();
    // Глубина выключенного пункта: его поддерево пропускается.
    let mut off_below: Option<usize> = None;
    for (i, n) in nodes.iter().enumerate() {
        if let Some(d) = off_below {
            if n.depth > d {
                continue;
            }
            off_below = None;
        }
        let NodeRef::Item(item) = n.node else {
            continue;
        };
        // `hidden` уже учитывает невидимых предков.
        if n.hidden {
            continue;
        }
        if !item.enabled {
            off_below = Some(n.depth);
            continue;
        }
        if let (Some(sc), Some(_)) = (item.shortcut, item.action.as_ref()) {
            candidates.push((sc, i));
        }
    }
    let i = consume_first(ctx, &candidates)?;
    let selects = matches!(nodes[i].node, NodeRef::Item(item) if item.selectable);
    activate(lookup, state, &nodes[i].id).map(|a| (a, selects))
}
