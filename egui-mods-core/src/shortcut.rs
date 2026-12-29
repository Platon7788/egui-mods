//! Глобальные сочетания клавиш: единая политика разбора для крейтов, у
//! которых пункты несут `KeyboardShortcut` (`egui-menu`, `egui-nav`), и
//! единая подпись сочетания ([`format_shortcut`]).

use egui::{Context, Event, Key, KeyboardShortcut};

/// Модификаторы, по которым egui различает сочетания: лишние Shift и Alt он
/// прощает (`matches_logically`), Ctrl/Command — нет. Поэтому «специфичнее» =
/// больше Alt/Shift.
fn specificity(sc: &KeyboardShortcut) -> u32 {
    u32::from(sc.modifiers.alt) + u32::from(sc.modifiers.shift)
}

/// Нужно ли сочетание полю, в котором идёт ввод: такие не перехватываются.
fn text_edit_owns(sc: &KeyboardShortcut) -> bool {
    let m = sc.modifiers;
    let with_ctrl = m.ctrl || m.command || m.mac_cmd;
    match sc.logical_key {
        // Перемещение, выделение и удаление — с любыми модификаторами.
        Key::Backspace
        | Key::Delete
        | Key::Home
        | Key::End
        | Key::Insert
        | Key::ArrowLeft
        | Key::ArrowRight
        | Key::ArrowUp
        | Key::ArrowDown
        | Key::PageUp
        | Key::PageDown => true,
        // Выделить всё, буфер обмена, повтор: ровно Ctrl. Отмена — и с Shift.
        Key::A | Key::C | Key::V | Key::X | Key::Y if with_ctrl => !m.shift && !m.alt,
        Key::Z if with_ctrl => !m.alt,
        // Функциональные клавиши ничего не вводят.
        key if is_function_key(key) => false,
        // Остальное без Ctrl и Alt — это ввод: буквы, Shift+буква, Enter, Tab.
        _ => !with_ctrl && !m.alt,
    }
}

/// `F1`…`F35`.
fn is_function_key(key: Key) -> bool {
    key.name()
        .strip_prefix('F')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// egui-winit превращает Ctrl+C/X/V в `Event::Copy/Cut/Paste` и `Event::Key`
/// для них не создаёт — для таких сочетаний съедается это событие.
fn consume_clipboard(ctx: &Context, sc: &KeyboardShortcut) -> bool {
    if sc.modifiers.alt || sc.modifiers.shift || !(sc.modifiers.command || sc.modifiers.ctrl) {
        return false;
    }
    let want = match sc.logical_key {
        Key::C => |e: &Event| matches!(e, Event::Copy),
        Key::X => |e: &Event| matches!(e, Event::Cut),
        Key::V => |e: &Event| matches!(e, Event::Paste(_) | Event::PasteImage(_)),
        _ => return false,
    };
    ctx.input_mut(|i| {
        let pos = i.events.iter().position(want);
        pos.map(|p| i.events.remove(p)).is_some()
    })
}

/// Есть ли в кадре ввод, на который может сработать хоть одно сочетание:
/// нажатая клавиша (`Event::Key`) или `Event::Copy/Cut/Paste`. Без него
/// [`consume_first`] сразу возвращает `None`; вызывающий может проверить это
/// раньше и не собирать кандидатов (`egui-menu`, `egui-nav`).
#[must_use]
pub fn has_shortcut_input(ctx: &Context) -> bool {
    ctx.input(|i| {
        i.events.iter().any(|e| {
            matches!(
                e,
                Event::Key { pressed: true, .. }
                    | Event::Copy
                    | Event::Cut
                    | Event::Paste(_)
                    | Event::PasteImage(_)
            )
        })
    })
}

/// Съедает первое сработавшее в этом кадре сочетание из `candidates` и
/// возвращает его значение.
///
/// Сначала проверяются сочетания с большим числом Alt/Shift (Ctrl/Command не
/// считаются: их egui различает сам), поэтому `Ctrl+Shift+S` не съедается
/// пунктом `Ctrl+S`, в каком бы порядке они ни шли. При равной специфичности
/// выигрывает объявленное раньше. `Ctrl+C/X/V` ловятся и как
/// `Event::Copy/Cut/Paste` (так их отдаёт egui-winit): совпавшее событие
/// удаляется из `input.events`.
///
/// Пока фокус в текстовом поле (`Context::text_edit_focused`), не
/// перехватывается то, что нужно полю: печатные клавиши, Enter и Tab без Ctrl и
/// Alt, `Ctrl+Z/Y/A/C/X/V` и клавиши перемещения и удаления. Функциональные
/// клавиши (F5) и прочие сочетания (`Ctrl+Enter`, `Ctrl+Shift+C`) работают.
///
/// Сработавшее сочетание съедается, поэтому повторный вызов в том же кадре
/// его уже не увидит. Отбор кандидатов (выключенные, невидимые пункты) —
/// забота вызывающего; `T: Copy` — обычно индекс в его списке.
pub fn consume_first<T: Copy>(ctx: &Context, candidates: &[(KeyboardShortcut, T)]) -> Option<T> {
    // Кадр без клавиш (почти каждый) — без сортировки и выделений.
    if candidates.is_empty() || !has_shortcut_input(ctx) {
        return None;
    }
    let mut order: Vec<&(KeyboardShortcut, T)> = candidates.iter().collect();
    order.sort_by_key(|(sc, _)| std::cmp::Reverse(specificity(sc)));
    let typing = ctx.text_edit_focused();
    for &(sc, value) in order {
        if typing && text_edit_owns(&sc) {
            continue;
        }
        if consume_clipboard(ctx, &sc) || ctx.input_mut(|i| i.consume_shortcut(&sc)) {
            return Some(value);
        }
    }
    None
}

/// Подпись сочетания: как `Context::format_shortcut`, но клавиши знаков
/// показаны самим знаком — «Ctrl+,», а не «Ctrl+Comma». Стрелки и прочие
/// клавиши — словом: их символов может не быть в шрифте.
#[must_use]
pub fn format_shortcut(ctx: &Context, shortcut: &KeyboardShortcut) -> String {
    let text = ctx.format_shortcut(shortcut);
    let key = shortcut.logical_key;
    let symbol = match key {
        // У egui здесь типографский минус; на клавише — дефис.
        Key::Minus => "-",
        _ => key.symbol_or_name(),
    };
    let is_sign = symbol.len() == 1 && symbol.bytes().all(|b| b.is_ascii_punctuation());
    match text.strip_suffix(key.name()) {
        Some(modifiers) if is_sign => format!("{modifiers}{symbol}"),
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use egui::{Context, Event, Key, KeyboardShortcut, Modifiers};
    use egui_test_rig::{Rig, ev};

    use super::{consume_first, format_shortcut, has_shortcut_input};

    /// `Ctrl`, как его отдаёт настоящий бэкенд на Windows/Linux.
    const CTRL: Modifiers = Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    };

    fn sc(m: Modifiers, k: Key) -> KeyboardShortcut {
        KeyboardShortcut::new(m, k)
    }

    /// Кадр с событиями: результат `consume_first` (до любых виджетов).
    fn run(rig: &Rig, events: Vec<Event>, cands: &[(KeyboardShortcut, u8)]) -> Option<u8> {
        let mut r = None;
        rig.frame(events, |ui| r = consume_first(ui.ctx(), cands));
        r
    }

    #[test]
    fn specificity_prefers_shift() {
        // Объявлены «не в том» порядке: Ctrl+S раньше Ctrl+Shift+S.
        let cands = [
            (sc(Modifiers::COMMAND, Key::S), 1),
            (sc(Modifiers::COMMAND | Modifiers::SHIFT, Key::S), 2),
        ];
        let rig = Rig::new([200.0, 100.0]).warmed_up();
        assert_eq!(
            run(&rig, ev::key(Key::S, CTRL | Modifiers::SHIFT), &cands),
            Some(2)
        );
        assert_eq!(run(&rig, ev::key(Key::S, CTRL), &cands), Some(1));
        // Alt повышает специфичность так же: Ctrl+Alt+K раньше Ctrl+K.
        let cands = [
            (sc(Modifiers::COMMAND, Key::K), 1),
            (sc(Modifiers::COMMAND | Modifiers::ALT, Key::K), 2),
        ];
        assert_eq!(
            run(&rig, ev::key(Key::K, CTRL | Modifiers::ALT), &cands),
            Some(2)
        );
    }

    #[test]
    fn clipboard_events_match_ctrl_c_x_v() {
        let cands = [
            (sc(Modifiers::COMMAND, Key::C), 1),
            (sc(Modifiers::COMMAND, Key::X), 2),
            (sc(Modifiers::CTRL, Key::V), 3),
        ];
        let rig = Rig::new([200.0, 100.0]).warmed_up();
        // egui-winit превращает Ctrl+C/X/V в события буфера, без `Event::Key`.
        assert_eq!(run(&rig, vec![Event::Copy], &cands), Some(1));
        assert_eq!(run(&rig, vec![Event::Cut], &cands), Some(2));
        assert_eq!(
            run(&rig, vec![Event::Paste("t".to_owned())], &cands),
            Some(3)
        );
        // Событие съедено: виджеты дальше по кадру его не видят.
        let mut left = true;
        rig.frame(vec![Event::Copy], |ui| {
            assert_eq!(consume_first(ui.ctx(), &cands), Some(1));
            left = ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy)));
        });
        assert!(!left, "Event::Copy должен быть съеден");
        // С Shift или Alt — уже не буфер обмена.
        let shifted = [(sc(Modifiers::COMMAND | Modifiers::SHIFT, Key::C), 9)];
        assert_eq!(run(&rig, vec![Event::Copy], &shifted), None);
    }

    #[test]
    fn text_edit_blocks_bare_and_owned_keys() {
        let cands = [
            (sc(Modifiers::COMMAND, Key::Z), 1),
            (sc(Modifiers::NONE, Key::F5), 2),
            (sc(Modifiers::COMMAND, Key::S), 3),
            (sc(Modifiers::COMMAND, Key::C), 4),
            (sc(Modifiers::COMMAND, Key::Enter), 5),
            (sc(Modifiers::SHIFT, Key::S), 6),
            (sc(Modifiers::NONE, Key::Enter), 7),
        ];
        let rig = Rig::new([300.0, 100.0]).warmed_up();
        let mut text = String::new();
        let mut run_te = |events: Vec<Event>| {
            let mut r = None;
            rig.frame(events, |ui| {
                // Как у приложения: сочетания разбираются до виджетов кадра,
                // `text_edit_focused` — по фокусу прошлого кадра.
                r = consume_first(ui.ctx(), &cands);
                ui.text_edit_singleline(&mut text).request_focus();
            });
            r
        };
        run_te(vec![]);
        run_te(vec![]);
        assert_eq!(run_te(ev::key(Key::Z, CTRL)), None, "Ctrl+Z — поля");
        assert_eq!(
            run_te(ev::key(Key::F5, Modifiers::NONE)),
            Some(2),
            "F5 ничего не вводит"
        );
        assert_eq!(run_te(ev::key(Key::Enter, CTRL)), Some(5), "Ctrl+Enter");
        assert_eq!(
            run_te(ev::key(Key::S, Modifiers::SHIFT)),
            None,
            "Shift+S — буква"
        );
        assert_eq!(run_te(ev::key(Key::Enter, Modifiers::NONE)), None);
        assert_eq!(run_te(vec![Event::Copy]), None, "Ctrl+C — поля");
        assert_eq!(
            run_te(ev::key(Key::S, CTRL)),
            Some(3),
            "Ctrl+S полю не нужен"
        );
        // Без фокуса в поле те же сочетания работают.
        let rig = Rig::new([300.0, 100.0]).warmed_up();
        assert_eq!(
            run(&rig, ev::key(Key::F5, Modifiers::NONE), &cands),
            Some(2)
        );
        assert_eq!(run(&rig, ev::key(Key::Z, CTRL), &cands), Some(1));
    }

    #[test]
    fn consumed_once_per_frame() {
        let cands = [(sc(Modifiers::COMMAND, Key::N), 1)];
        let rig = Rig::new([200.0, 100.0]).warmed_up();
        let mut got = (None, None);
        rig.frame(ev::key(Key::N, CTRL), |ui| {
            got = (
                consume_first(ui.ctx(), &cands),
                consume_first(ui.ctx(), &cands),
            );
        });
        assert_eq!(got, (Some(1), None), "второй вызов в том же кадре — пусто");
        // Первое совпадение выигрывает при равной специфичности.
        let dup = [
            (sc(Modifiers::COMMAND, Key::N), 1),
            (sc(Modifiers::COMMAND, Key::N), 2),
        ];
        assert_eq!(run(&rig, ev::key(Key::N, CTRL), &dup), Some(1));
        // Пустой кадр и пустой список — ничего.
        assert_eq!(run(&rig, vec![], &cands), None);
        assert_eq!(run(&rig, ev::key(Key::N, CTRL), &[]), None);
    }

    #[test]
    fn shortcut_input_is_key_press_or_clipboard() {
        let rig = Rig::new([200.0, 100.0]).warmed_up();
        let probe = |events: Vec<Event>| {
            let mut r = false;
            rig.frame(events, |ui| r = has_shortcut_input(ui.ctx()));
            r
        };
        assert!(!probe(vec![]));
        assert!(!probe(ev::text("a")));
        assert!(probe(ev::key(Key::A, Modifiers::NONE)));
        assert!(probe(vec![Event::Copy]));
        assert!(probe(vec![Event::Paste("x".to_owned())]));
        // Только отпускание — не ввод для сочетания.
        assert!(!probe(vec![ev::key_event(Key::A, false, Modifiers::NONE)]));
    }

    #[test]
    fn punctuation_keys_are_written_as_signs() {
        let ctx = Context::default();
        ctx.set_os(egui::os::OperatingSystem::Windows);
        let text = |m, k| format_shortcut(&ctx, &sc(m, k));
        let ctrl = Modifiers::COMMAND;
        assert_eq!(text(ctrl, Key::Comma), "Ctrl+,");
        assert_eq!(text(ctrl, Key::Minus), "Ctrl+-");
        assert_eq!(text(ctrl, Key::Plus), "Ctrl++");
        assert_eq!(text(Modifiers::NONE, Key::Backtick), "`");
        assert_eq!(text(ctrl | Modifiers::SHIFT, Key::Slash), "Ctrl+Shift+/");
        // Остальное — как у egui.
        for key in [Key::S, Key::F3, Key::ArrowDown, Key::Num1, Key::Enter] {
            assert_eq!(text(ctrl, key), ctx.format_shortcut(&sc(ctrl, key)));
        }
    }
}
