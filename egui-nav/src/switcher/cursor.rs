//! Клавиатурный курсор списка `Switcher` — индекс в результате фильтра
//! (`Vec<Match>`), всегда на доступном пункте, если такой есть.
//!
//! Правила: при смене запроса курсор встаёт на выбранный пункт (только с
//! пустым запросом, если он в списке и доступен), иначе на первый доступный;
//! при том же запросе (сменился `Nav`) — остаётся на месте, зажатый в длину
//! списка и сдвинутый на ближайший доступный (сначала вниз, потом вверх).
//! Up/Down — на соседний доступный, у края стоит; Ctrl+Home/End — на первый
//! и последний доступный.

use crate::model::{FlatItem, NavId};

use super::filter::Match;

/// Доступен ли пункт результата `m`: включён и с действием.
pub(super) fn selectable<A>(flat: &[FlatItem<'_, A>], m: &Match) -> bool {
    flat.get(m.index)
        .is_some_and(|f| f.enabled && f.action.is_some())
}

/// Курсор для нового запроса. Первые `recent` записей `matches` — блок
/// «Недавние»: выбранный пункт ищется под ним, в полном списке (место
/// пункта — там; иначе курсор прыгал бы к блоку после каждого выбора).
pub(super) fn initial<A>(
    flat: &[FlatItem<'_, A>],
    matches: &[Match],
    query_empty: bool,
    selected: Option<&NavId>,
    recent: usize,
) -> usize {
    let on_selected = selected.filter(|_| query_empty).and_then(|sel| {
        matches
            .iter()
            .skip(recent)
            .position(|m| selectable(flat, m) && flat.get(m.index).is_some_and(|f| &f.id == sel))
            .map(|p| p + recent)
    });
    on_selected.or_else(|| first(flat, matches)).unwrap_or(0)
}

/// Курсор `cur` после смены списка при том же запросе.
pub(super) fn clamp<A>(flat: &[FlatItem<'_, A>], matches: &[Match], cur: usize) -> usize {
    if matches.is_empty() {
        return 0;
    }
    let cur = cur.min(matches.len() - 1);
    if selectable(flat, &matches[cur]) {
        return cur;
    }
    (cur..matches.len())
        .find(|&i| selectable(flat, &matches[i]))
        .or_else(|| (0..cur).rev().find(|&i| selectable(flat, &matches[i])))
        .unwrap_or(cur)
}

/// Соседний доступный пункт вниз (`down`) или вверх; у края — `cur`.
pub(super) fn step<A>(
    flat: &[FlatItem<'_, A>],
    matches: &[Match],
    cur: usize,
    down: bool,
) -> usize {
    let found = if down {
        (cur + 1..matches.len()).find(|&i| selectable(flat, &matches[i]))
    } else {
        (0..cur.min(matches.len()))
            .rev()
            .find(|&i| selectable(flat, &matches[i]))
    };
    found.unwrap_or(cur)
}

/// Первый доступный пункт.
pub(super) fn first<A>(flat: &[FlatItem<'_, A>], matches: &[Match]) -> Option<usize> {
    matches.iter().position(|m| selectable(flat, m))
}

/// Последний доступный пункт.
pub(super) fn last<A>(flat: &[FlatItem<'_, A>], matches: &[Match]) -> Option<usize> {
    matches.iter().rposition(|m| selectable(flat, m))
}
