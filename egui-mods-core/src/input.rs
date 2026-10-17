//! Общие semantic-команды ввода; permission/focus ownership проверяет caller.
use egui::{Event, InputState, Key, Modifiers, Response, Ui};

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
    // egui 0.37 использует один fake-флаг для key и AccessKit. Независимое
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
    take_copy_request_with(ui).is_some()
}

/// Как [`take_copy_request`], но возвращает модификаторы команды, чтобы хост
/// отличал Ctrl+C («копировать») от Ctrl+Shift+C («копировать иначе»).
///
/// `None` — команды не было. Нативный `Event::Copy` не несёт модификаторов:
/// egui-winit 0.37 превращает в него только Ctrl+C без других модификаторов
/// (Ctrl+Shift+C приходит как `Event::Key`), а меню и платформа шлют его
/// напрямую, поэтому для него возвращаются **удерживаемые сейчас**
/// модификаторы (`InputState::modifiers`). Копирование из меню при отпущенных
/// клавишах даёт [`Modifiers::NONE`], а с зажатым Shift — «копировать иначе».
/// Для клавиатурного аккорда возвращаются модификаторы самого события. Если команд несколько, они сливаются в одну: `shift`
/// выставлен, если он был хотя бы у одной. Отбор и потребление событий — те
/// же, что у [`take_copy_request`].
pub fn take_copy_request_with(ui: &Ui) -> Option<Modifiers> {
    ui.input_mut(take_copy_input)
}

fn copy_chord(event: &Event) -> bool {
    matches!(event, Event::Key { key: Key::C, pressed: true, modifiers, .. }
        if !modifiers.alt && (modifiers.ctrl || modifiers.command))
}

/// Съесть нажатие `key` (включая автоповтор) только при **точных**
/// модификаторах ([`Modifiers::matches_exact`]; `COMMAND` совпадает с Ctrl на
/// Windows/Linux и Cmd на macOS). В отличие от `InputState::consume_key`
/// (`matches_logically`) лишние Alt/Shift не допускаются: `Ctrl+Alt+1` не
/// считается `Ctrl+1`. Нажатие с другими модификаторами остаётся в событиях
/// для соседних виджетов. Возвращает, было ли хоть одно совпадение.
///
/// Вместе с нажатием съедается и `Event::Text`, идущий сразу за ним: egui-winit
/// присылает текст для Alt/Option+клавиша (`Alt+1` → `"1"`, `Option+1` →
/// `"¡"`), и без этого сочетание одновременно вводило бы символ в редактор.
///
/// Сравнивается логическая клавиша (`key`), как у `consume_key`. Для цифровых
/// слотов, которые должны работать на любой раскладке, —
/// [`consume_digit_exact`].
pub fn consume_key_exact(input: &mut InputState, modifiers: Modifiers, key: Key) -> bool {
    consume_exact_by(input, modifiers, |k, _| k == key)
}

/// Как [`consume_key_exact`], но совпадает и по **физической** клавише:
/// на AZERTY / QWERTZ `Ctrl+Alt+7` или `Alt+6` приходят логически как `{` /
/// `Minus`, а физически это всё та же `Num7` / `Num6`. Для сочетаний
/// «модификатор + цифра» (вкладки, слоты закладок).
pub fn consume_digit_exact(input: &mut InputState, modifiers: Modifiers, key: Key) -> bool {
    consume_exact_by(input, modifiers, |k, physical| {
        k == key || physical == Some(key)
    })
}

fn consume_exact_by(
    input: &mut InputState,
    modifiers: Modifiers,
    is_key: impl Fn(Key, Option<Key>) -> bool,
) -> bool {
    let mut found = false;
    let mut drop_text = false;
    input.events.retain(|event| {
        let hit = matches!(
            event,
            Event::Key { key: k, physical_key, modifiers: m, pressed: true, .. }
                if is_key(*k, *physical_key) && m.matches_exact(modifiers)
        );
        // Текст того же нажатия идёт следующим событием.
        let text_of_hit = drop_text && matches!(event, Event::Text(_));
        drop_text = hit;
        found |= hit;
        !(hit || text_of_hit)
    });
    found
}

fn take_copy_input(input: &mut InputState) -> Option<Modifiers> {
    let mut requested: Option<Modifiers> = None;
    // Голый Event::Copy (egui-winit) не несёт модификаторов — берём удерживаемые.
    let held = input.modifiers;
    // В egui 0.37 consume_key потребляет key только через events.retain;
    // отдельного consumed-state нет. Его matches_logically допускает лишний Alt
    // и может забрать AltGr+C рядом с Ctrl+C. Точный predicate сохраняет AltGr,
    // а key_pressed/num_presses видят ту же семантику потребления без scratch.
    input.events.retain(|event| {
        let modifiers = match event {
            Event::Copy => held,
            Event::Key { modifiers, .. } if copy_chord(event) => *modifiers,
            _ => return true,
        };
        requested = Some(match requested {
            None => modifiers,
            // Первая команда задаёт ctrl/command; shift побеждает при слиянии.
            Some(prev) => Modifiers {
                shift: prev.shift || modifiers.shift,
                ..if prev.is_none() { modifiers } else { prev }
            },
        });
        false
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
                            button_activation_allowed(&input, egui::Id::unique("button")),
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
            assert!(!button_activation_allowed(
                &input,
                egui::Id::unique("button")
            ));
        }
    }

    #[test]
    fn independent_accesskit_click_wins_over_invalid_keyboard_and_blur() {
        let id = egui::Id::unique("button");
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
        assert!(!button_activation_allowed(
            &input,
            egui::Id::unique("other")
        ));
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
    fn consume_key_exact_ignores_extra_modifiers() {
        let key_ev = |modifiers| Event::Key {
            key: Key::Num1,
            physical_key: Some(Key::Num1),
            pressed: true,
            repeat: false,
            modifiers,
        };
        let alt = key_ev(Modifiers::COMMAND | Modifiers::ALT);
        let shift = key_ev(Modifiers::COMMAND | Modifiers::SHIFT);
        let plain = key_ev(Modifiers::COMMAND);
        let mut input = input(vec![alt.clone(), shift.clone(), plain.clone()]);
        assert!(!consume_key_exact(&mut input, Modifiers::ALT, Key::Num1));
        assert!(consume_key_exact(&mut input, Modifiers::COMMAND, Key::Num1));
        assert_eq!(input.events, vec![alt.clone(), shift]);
        assert!(consume_key_exact(
            &mut input,
            Modifiers::COMMAND | Modifiers::ALT,
            Key::Num1
        ));
        assert_eq!(input.events.len(), 1);
        assert!(!consume_key_exact(
            &mut input,
            Modifiers::COMMAND,
            Key::Num2
        ));
    }

    #[test]
    fn exact_consume_drops_text_of_same_press_and_real_modifiers_match() {
        // Как присылает egui-winit на Windows: Ctrl = {ctrl, command}.
        let win_ctrl = Modifiers {
            ctrl: true,
            command: true,
            ..Modifiers::NONE
        };
        let ctrl_alt = Modifiers {
            alt: true,
            ..win_ctrl
        };
        let key = |key, physical, modifiers| Event::Key {
            key,
            physical_key: Some(physical),
            pressed: true,
            repeat: false,
            modifiers,
        };
        // Alt+1 → ключ + текст "1"; чужой текст после другого ключа остаётся.
        let other = Event::Text("x".into());
        let mut inp = input(vec![
            key(Key::Num1, Key::Num1, Modifiers::ALT),
            Event::Text("1".into()),
            other.clone(),
        ]);
        assert!(consume_digit_exact(&mut inp, Modifiers::ALT, Key::Num1));
        assert_eq!(inp.events, vec![other]);
        // Реальный Ctrl Windows совпадает с COMMAND, Ctrl+Alt — нет.
        let mut inp = input(vec![key(Key::Num2, Key::Num2, ctrl_alt)]);
        assert!(!consume_digit_exact(
            &mut inp,
            Modifiers::COMMAND,
            Key::Num2
        ));
        assert!(consume_digit_exact(
            &mut inp,
            Modifiers::COMMAND | Modifiers::ALT,
            Key::Num2
        ));
        let mut inp = input(vec![key(Key::Num3, Key::Num3, win_ctrl)]);
        assert!(consume_key_exact(&mut inp, Modifiers::COMMAND, Key::Num3));
        // AZERTY: Ctrl+Alt+7 логически `{`, физически Num7.
        let azerty = key(Key::OpenCurlyBracket, Key::Num7, ctrl_alt);
        let mut inp = input(vec![azerty.clone()]);
        assert!(!consume_key_exact(
            &mut inp,
            Modifiers::COMMAND | Modifiers::ALT,
            Key::Num7
        ));
        assert!(consume_digit_exact(
            &mut inp,
            Modifiers::COMMAND | Modifiers::ALT,
            Key::Num7
        ));
        assert!(inp.events.is_empty());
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
        assert!(take_copy_input(&mut input).is_some());
        assert_eq!(input.events, keep);
        assert_eq!(input.events.capacity(), capacity);
        assert!(take_copy_input(&mut input).is_none());
    }

    #[test]
    fn bare_native_copy_reports_held_modifiers() {
        let mut inp = input(vec![Event::Copy]);
        inp.modifiers = Modifiers::CTRL | Modifiers::SHIFT;
        let got = take_copy_input(&mut inp).expect("copy");
        assert!(got.shift && got.ctrl);
        assert!(inp.events.is_empty());
        let mut inp = input(vec![Event::Copy]);
        assert_eq!(take_copy_input(&mut inp), Some(Modifiers::NONE));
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
            assert!(take_copy_input(&mut input).is_some());
            assert_eq!(input.events, [release]);
            assert!(take_copy_input(&mut input).is_none());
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
        assert!(take_copy_input(&mut input).is_some());
        assert!(!input.key_pressed(Key::C));
        assert!(input.events.is_empty());
        assert!(take_copy_input(&mut input).is_none());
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
        assert!(take_copy_input(&mut input).is_some());
        assert_eq!(input.events, keep);
        assert!(take_copy_input(&mut input).is_none());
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
        assert!(take_copy_input(&mut input).is_none());
        assert_eq!(input.events, events);
    }

    #[test]
    fn copy_with_reports_modifiers_and_merges_shift() {
        let mut inp = input(vec![Event::Copy]);
        assert_eq!(take_copy_input(&mut inp), Some(Modifiers::NONE));
        let mut inp = input(vec![key(Modifiers::CTRL, true, false)]);
        assert_eq!(take_copy_input(&mut inp), Some(Modifiers::CTRL));
        let both = Modifiers::CTRL | Modifiers::SHIFT;
        let mut inp = input(vec![key(both, true, false)]);
        assert_eq!(take_copy_input(&mut inp), Some(both));
        // Слияние: shift у любой команды выигрывает, порядок не важен.
        let mut inp = input(vec![
            key(Modifiers::CTRL, true, false),
            key(both, true, true),
        ]);
        assert_eq!(take_copy_input(&mut inp), Some(both));
        let mut inp = input(vec![key(both, true, false), Event::Copy]);
        let got = take_copy_input(&mut inp).unwrap();
        assert!(got.shift && got.ctrl);
        let mut inp = input(vec![Event::Copy, key(both, true, false)]);
        assert!(take_copy_input(&mut inp).unwrap().shift);
        assert!(inp.events.is_empty());
    }
}
