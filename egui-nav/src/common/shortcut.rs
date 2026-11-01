//! Сочетания клавиш пунктов: отбор кандидатов по модели и выбор пункта.
//! Сама политика разбора — общая с `egui-menu`
//! (`egui_mods_core::shortcut::consume_first`).

use egui::{Context, Event, KeyboardShortcut};
use egui_mods_core::shortcut::consume_first;

use crate::model::{Nav, NodeRef};
use crate::state::NavState;

/// Есть ли в кадре ввод, на который вообще может сработать сочетание:
/// без него дерево не обходится.
fn has_candidate_input(ctx: &Context) -> bool {
    ctx.input(|i| {
        i.events.iter().any(|e| {
            matches!(
                e,
                Event::Key { pressed: true, .. } | Event::Copy | Event::Cut | Event::Paste(_)
            )
        })
    })
}

/// Съедает сочетание пункта этого кадра: выбирает пункт и возвращает его
/// действие (как клик).
///
/// Кандидаты — включённые видимые пункты с действием, у которых ни один
/// предок не выключен и не невидим (в модели: до них не добраться ни
/// кликом, ни клавиатурой). Раскрытие групп и пунктов и режим панели не
/// учитываются: сочетание работает и в свёрнутой группе, и в `Mini`/`Hidden`.
/// Контейнер (`Item::container`, без действия) — не кандидат: его сочетание
/// остаётся остальным виджетам.
pub(crate) fn consume<A: Clone>(ctx: &Context, nav: &Nav<A>, state: &mut NavState) -> Option<A> {
    if !has_candidate_input(ctx) {
        return None;
    }
    let nodes = nav.walk();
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
    let node = &nodes[i];
    let NodeRef::Item(item) = node.node else {
        return None;
    };
    let action = item.action.clone()?;
    state.select(&node.id);
    Some(action)
}
