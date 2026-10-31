//! Глобальные сочетания клавиш пунктов меню.

use egui::{Context, Event, Key, KeyboardShortcut};

use crate::model::{Entry, Menu};

/// Модификаторы, по которым egui различает сочетания: лишние Shift и Alt он
/// прощает (`matches_logically`), Ctrl/Command — нет. Поэтому «специфичнее» =
/// больше Alt/Shift.
fn specificity(sc: &KeyboardShortcut) -> u32 {
    u32::from(sc.modifiers.alt) + u32::from(sc.modifiers.shift)
}

/// Клавиши, которыми управляет сам `TextEdit`: пока в поле идёт ввод,
/// сочетания меню на них не перехватывают.
fn text_edit_owns(key: Key) -> bool {
    matches!(
        key,
        Key::A
            | Key::C
            | Key::V
            | Key::X
            | Key::Y
            | Key::Z
            | Key::Backspace
            | Key::Delete
            | Key::Home
            | Key::End
            | Key::Insert
            | Key::ArrowLeft
            | Key::ArrowRight
            | Key::ArrowUp
            | Key::ArrowDown
            | Key::PageUp
            | Key::PageDown
            | Key::Enter
            | Key::Tab
    )
}

fn collect<'m, A>(menus: &'m [Menu<A>], out: &mut Vec<(KeyboardShortcut, &'m A)>) {
    for menu in menus.iter().filter(|m| m.enabled) {
        for entry in &menu.entries {
            match entry {
                Entry::Item(item) if item.enabled => {
                    if let Some(sc) = item.shortcut {
                        out.push((sc, &item.action));
                    }
                }
                Entry::Submenu(sub) => collect(std::slice::from_ref(sub), out),
                _ => {}
            }
        }
    }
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
        Key::V => |e: &Event| matches!(e, Event::Paste(_)),
        _ => return false,
    };
    ctx.input_mut(|i| {
        let pos = i.events.iter().position(want);
        pos.map(|p| i.events.remove(p)).is_some()
    })
}

/// Съедает сочетание клавиш этого кадра и возвращает действие его пункта.
///
/// Обходит всё дерево, включая вложенные подменю и пункты, спрятанные в «…».
/// Выключенные пункты и меню пропускаются. Сначала проверяются сочетания с
/// большим числом Alt/Shift, поэтому `Ctrl+Shift+S` не съедается пунктом
/// `Ctrl+S`. `Ctrl+C/X/V` ловятся и как `Event::Copy/Cut/Paste` (так их
/// отдаёт egui-winit).
///
/// Пока фокус в текстовом поле (`Context::text_edit_focused`), сочетания без
/// модификаторов и на клавиши самого поля (`Ctrl+Z/Y/A/C/X/V`, стрелки,
/// Home/End, Backspace/Delete …) не перехватываются — иначе пункт меню
/// отбирал бы у поля отмену и выделение.
///
/// Сочетания срабатывают и при открытом модальном окне приложения — закрывать
/// пункты на время модалки приложение должно само (`Item::enabled`).
///
/// `MenuBar::show` вызывает это сам; отдельно нужно, если полосы на экране
/// нет, а сочетания должны работать.
pub fn consume_shortcuts<A: Clone>(ctx: &Context, menus: &[Menu<A>]) -> Option<A> {
    let mut all = Vec::new();
    collect(menus, &mut all);
    if all.is_empty() {
        return None;
    }
    all.sort_by_key(|(sc, _)| std::cmp::Reverse(specificity(sc)));
    let typing = ctx.text_edit_focused();
    for (sc, action) in all {
        if typing && (sc.modifiers.is_none() || text_edit_owns(sc.logical_key)) {
            continue;
        }
        if consume_clipboard(ctx, &sc) || ctx.input_mut(|i| i.consume_shortcut(&sc)) {
            return Some(action.clone());
        }
    }
    None
}
