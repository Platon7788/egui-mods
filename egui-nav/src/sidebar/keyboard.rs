//! Клавиатура панели: события egui → `NavKey` → `keys::step` → состояние.
//!
//! Вызывается, только когда фокус egui на одной из строк панели. Свои
//! клавиши съедаются из ввода кадра: иначе Enter/Space дали бы ещё и
//! штатный «клик с клавиатуры» (`FAKE_PRIMARY_CLICKED`) — двойное
//! переключение, а стрелки — пространственный переход фокуса egui.

use egui::{Context, Event, FocusDirection, Key};

use crate::keys::{KeyResult, NavKey, step};
use crate::model::NavId;
use crate::state::NavMode;

use super::mini::PopupCmd;
use super::session::Session;

/// Забрать из ввода кадра клавиши навигации без модификаторов (с
/// автоповтором), по порядку. Если среди них стрелка — сбросить
/// направление перехода фокуса, которое egui уже выставил в начале кадра.
pub(super) fn take_keys(ctx: &Context) -> Vec<NavKey> {
    let mut keys = Vec::new();
    let mut arrow = false;
    ctx.input_mut(|i| {
        i.events.retain(|e| {
            let Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = e
            else {
                return true;
            };
            if !modifiers.is_none() {
                return true;
            }
            let k = match key {
                Key::ArrowUp => NavKey::Up,
                Key::ArrowDown => NavKey::Down,
                Key::ArrowLeft => NavKey::Left,
                Key::ArrowRight => NavKey::Right,
                Key::Home => NavKey::Home,
                Key::End => NavKey::End,
                Key::Enter | Key::Space => NavKey::Enter,
                _ => return true,
            };
            arrow |= matches!(k, NavKey::Up | NavKey::Down | NavKey::Left | NavKey::Right);
            keys.push(k);
            false
        });
    });
    if arrow {
        ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
    }
    keys
}

/// Применить клавиши по очереди. Возвращает строку, на которую надо
/// перенести фокус, — только если она отличается от `current` (`Home` на
/// первой строке фокус заново не запрашивает).
///
/// В рейке у строки с детьми `Right` открывает список (фокус уходит в его
/// первый пункт), `Enter`/`Space` ещё и выбирают пункт с действием; `Left` и
/// переход на другую строку закрывают открытый список.
pub(super) fn apply<A: Clone>(
    keys: &[NavKey],
    current: NavId,
    s: &mut Session<'_, '_, A>,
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
