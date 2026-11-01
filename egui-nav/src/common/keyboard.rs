//! Клавиатура дерева строк: события egui → `NavKey` → `keys::step` →
//! состояние. Общая для `Sidebar` и панели дерева `Rail`.
//!
//! Вызывается, только когда фокус egui на одной из строк дерева. Свои
//! клавиши съедаются из ввода кадра (`common::take_keys`).

use crate::keys::{KeyResult, NavKey, step};
use crate::model::NavId;
use crate::state::NavMode;

use super::session::{PopupCmd, Session};

/// Применить клавиши по очереди. Возвращает строку, на которую надо
/// перенести фокус, — только если она отличается от `current` (`Home` на
/// первой строке фокус заново не запрашивает).
///
/// В рейке у строки с детьми `Right` открывает список (фокус уходит в его
/// первый пункт), `Enter`/`Space` ещё и выбирают пункт с действием; `Left` и
/// переход на другую строку закрывают открытый список.
pub(crate) fn apply<A: Clone>(
    keys: &[NavKey],
    current: NavId,
    s: &mut Session<'_, '_, '_, A>,
) -> Option<NavId> {
    let start = current.clone();
    let mut cur = current;
    for &key in keys {
        if s.mode == NavMode::Mini {
            match key {
                NavKey::Right | NavKey::Enter if s.has_popup(&cur) => {
                    if key == NavKey::Enter {
                        s.activate(&cur);
                    }
                    s.popup = Some(PopupCmd::Open(cur.clone()));
                    continue;
                }
                NavKey::Left => {
                    s.popup = Some(PopupCmd::Close);
                    continue;
                }
                _ => {}
            }
        }
        match step(&s.rows, Some(&cur), key) {
            KeyResult::None => {}
            KeyResult::Focus(id) => {
                if s.mode == NavMode::Mini {
                    s.popup = Some(PopupCmd::Close);
                }
                cur = id;
            }
            KeyResult::Expand(id) => s.set_expanded(&id, true),
            KeyResult::Collapse(id) => s.set_expanded(&id, false),
            KeyResult::Activate(id) => s.activate(&id),
        }
    }
    (cur != start).then_some(cur)
}
