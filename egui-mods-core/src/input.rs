//! Общие semantic-команды ввода; permission/focus ownership проверяет caller.
use egui::{Event, InputState, Key, Response, Ui};

/// Отфильтровать клавиатурный fake-click фокусной кнопки, не меняя ввод.
///
/// Допускается свежий Enter/Space без modifiers при native focus либо
/// независимый AccessKit Click. Автоповтор и modified chords не активируют
/// кнопку. Настоящий pointer click, click sense и UI-фокус сохраняются.
/// Без fake-click helper не читает InputState и не сканирует события.
///
/// Политику полного запрета действий без native focus задаёт caller: например,
/// модалка отдельно снимает CLICKED и FAKE_PRIMARY_CLICKED до этого helper.
pub fn filter_button_activation(ui: &Ui, response: &mut Response) {
    if !response
        .flags
        .contains(egui::response::Flags::FAKE_PRIMARY_CLICKED)
    {
        return;
    }
    if !ui.input(|input| button_activation_allowed(input, response.id)) {
        response
            .flags
            .remove(egui::response::Flags::FAKE_PRIMARY_CLICKED);
    }
}

fn button_activation_allowed(input: &InputState, id: egui::Id) -> bool {
    // egui 0.36 использует один fake-флаг для key и AccessKit. Независимое
    // semantic-действие допустимо даже рядом с отвергнутым chord/repeat.
    input.has_accesskit_action_request(id, egui::accesskit::Action::Click)
        || (input.focused
            && input.events.iter().any(|event| {
                matches!(event, Event::Key {
                    key: Key::Enter | Key::Space, pressed: true, repeat: false, modifiers, ..
                } if modifiers.is_none())
            }))
}

/// Забрать одну команду копирования из native `Event::Copy` либо Ctrl/Command+C.
///
/// Вызывайте только после проверки разрешения, фокуса, непустого selection и
/// отсутствия активного редактора. Helper не определяет владельца команды:
/// вызванный первым допустимый consumer потребляет её для остальных.
///
/// Все semantic Copy и подходящие pressed C (включая repeat) объединяются в
/// один `true`. Alt+C/AltGr+C, обычный C, key release и прочие события остаются.
/// Native Copy не требует modifiers — это также команда меню/интеграции.
/// При невызове helper вход не меняется; второй вызов не повторяет экспорт.
pub fn take_copy_request(ui: &Ui) -> bool {
    ui.input_mut(take_copy_input)
}

fn copy_chord(event: &Event) -> bool {
    matches!(event, Event::Key { key: Key::C, pressed: true, modifiers, .. }
        if !modifiers.alt && (modifiers.ctrl || modifiers.command))
}

fn take_copy_input(input: &mut InputState) -> bool {
    let mut requested = false;
    // В egui 0.36 consume_key потребляет key только через events.retain;
    // отдельного consumed-state нет. Его matches_logically допускает лишний Alt
    // и может забрать AltGr+C рядом с Ctrl+C. Точный predicate сохраняет AltGr,
    // а key_pressed/num_presses видят ту же семантику потребления без scratch.
    input.events.retain(|event| {
        let consume = matches!(event, Event::Copy) || copy_chord(event);
        requested |= consume;
        !consume
    });
    requested
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;

    #[test]
    fn button_keyboard_activation_is_fresh_plain_and_native_focused() {
        for key in [Key::Enter, Key::Space] {
            for modifiers in [
                Modifiers::NONE,
                Modifiers::CTRL,
                Modifiers::SHIFT,
                Modifiers::ALT,
                Modifiers::MAC_CMD,
            ] {
                for repeat in [false, true] {
                    for focused in [false, true] {
                        let event = Event::Key {
                            key,
                            physical_key: Some(key),
                            pressed: true,
                            repeat,
                            modifiers,
                        };
                        let mut input = input(vec![event]);
                        input.focused = focused;
                        let before = input.events.clone();
                        assert_eq!(
                            button_activation_allowed(&input, egui::Id::new("button")),
                            focused && !repeat && modifiers.is_none()
                        );
                        assert_eq!(input.events, before);
                    }
                }
            }
        }
        for event in [
            Event::Text("Enter".into()),
            Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
        ] {
            let mut input = input(vec![event]);
            input.focused = true;
            assert!(!button_activation_allowed(&input, egui::Id::new("button")));
        }
    }

    #[test]
    fn independent_accesskit_click_wins_over_invalid_keyboard_and_blur() {
        let id = egui::Id::new("button");
        let mut input = input(vec![
            Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: true,
                modifiers: Modifiers::CTRL,
            },
            Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
                action: egui::accesskit::Action::Click,
                target_node: id.accesskit_id(),
                target_tree: egui::accesskit::TreeId::ROOT,
                data: None,
            }),
        ]);
        input.focused = false;
        let before = input.events.clone();
        assert!(button_activation_allowed(&input, id));
        assert!(!button_activation_allowed(&input, egui::Id::new("other")));
        assert_eq!(input.events, before);
    }

    fn key(modifiers: Modifiers, pressed: bool, repeat: bool) -> Event {
        Event::Key {
            key: Key::C,
            physical_key: Some(Key::C),
            pressed,
            repeat,
            modifiers,
        }
    }
    fn input(events: Vec<Event>) -> InputState {
        let mut input = InputState::default();
        input.events.extend(events);
        input
    }

    #[test]
    fn native_copy_without_key_or_modifiers_is_one_command() {
        let keep = vec![Event::Cut, Event::Paste("чужой payload".into())];
        let mut input = input(vec![
            Event::Copy,
            keep[0].clone(),
            Event::Copy,
            keep[1].clone(),
        ]);
        let capacity = input.events.capacity();
        assert!(take_copy_input(&mut input));
        assert_eq!(input.events, keep);
        assert_eq!(input.events.capacity(), capacity);
        assert!(!take_copy_input(&mut input));
    }

    #[test]
    fn fallback_uses_actual_event_modifiers_and_preserves_key_release() {
        for modifiers in [
            Modifiers::CTRL,
            Modifiers::COMMAND,
            Modifiers::CTRL | Modifiers::COMMAND,
            Modifiers::MAC_CMD | Modifiers::COMMAND,
            Modifiers::CTRL | Modifiers::SHIFT,
        ] {
            let release = key(modifiers, false, false);
            let mut input = input(vec![key(modifiers, true, false), release.clone()]);
            // InputState.modifiers намеренно NONE: event authoritative.
            assert!(take_copy_input(&mut input));
            assert_eq!(input.events, [release]);
            assert!(!take_copy_input(&mut input));
        }
    }

    #[test]
    fn native_and_multiple_key_patterns_coalesce_and_do_not_leave_fallback() {
        let mut input = input(vec![
            Event::Copy,
            key(Modifiers::CTRL, true, false),
            key(Modifiers::MAC_CMD | Modifiers::COMMAND, true, false),
            Event::Copy,
            key(Modifiers::CTRL, true, true),
        ]);
        assert!(take_copy_input(&mut input));
        assert!(!input.key_pressed(Key::C));
        assert!(input.events.is_empty());
        assert!(!take_copy_input(&mut input));
    }

    #[test]
    fn unrelated_and_altgr_events_survive_even_beside_a_valid_copy() {
        let keep = vec![
            key(Modifiers::CTRL | Modifiers::ALT, true, false),
            key(
                Modifiers::MAC_CMD | Modifiers::COMMAND | Modifiers::ALT,
                true,
                false,
            ),
            key(Modifiers::NONE, true, false),
            Event::Text("ç".into()),
            Event::PointerMoved(egui::pos2(3.0, 4.0)),
        ];
        let mut events = keep.clone();
        events.insert(1, key(Modifiers::CTRL, true, false));
        events.insert(3, Event::Copy);
        let mut input = input(events);
        assert!(take_copy_input(&mut input));
        assert_eq!(input.events, keep);
        assert!(!take_copy_input(&mut input));
        assert_eq!(input.events, keep);
    }

    #[test]
    fn altgr_and_plain_c_alone_are_not_copy_commands() {
        let events = vec![
            key(Modifiers::CTRL | Modifiers::ALT, true, false),
            key(Modifiers::NONE, true, false),
            Event::Text("ç".into()),
        ];
        let mut input = input(events.clone());
        assert!(!take_copy_input(&mut input));
        assert_eq!(input.events, events);
    }
}
