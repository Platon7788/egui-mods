//! Глобальные сочетания клавиш пунктов меню.

use egui::{Context, Key, KeyboardShortcut};
use egui_mods_core::shortcut::{consume_first, has_shortcut_input};

use crate::model::{Entry, Menu};

fn collect<'m, A>(menus: &'m [Menu<A>], out: &mut Vec<(KeyboardShortcut, &'m A)>) {
    for menu in menus.iter().filter(|m| m.enabled) {
        for entry in &menu.entries {
            match entry {
                Entry::Item(item) if item.enabled && item.shortcut_active => {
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

/// Запись сочетания для меню: как `Context::format_shortcut`, но клавиши
/// знаков показаны самим знаком — «Ctrl+,», а не «Ctrl+Comma». Стрелки и
/// прочие клавиши — словом: их символов может не быть в шрифте.
pub(crate) fn format_shortcut(ctx: &Context, shortcut: &KeyboardShortcut) -> String {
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

/// Съедает сочетание клавиш этого кадра и возвращает действие его пункта.
///
/// Обходит всё дерево, включая вложенные подменю и пункты, спрятанные в «…».
/// Выключенные пункты и меню и пункты с `Item::shortcut_active(false)`
/// пропускаются. Сначала проверяются сочетания с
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
    // Кадр без клавиш — дерево меню не собирается.
    if !has_shortcut_input(ctx) {
        return None;
    }
    let mut all = Vec::new();
    collect(menus, &mut all);
    // Политика разбора общая (`egui_mods_core::shortcut::consume_first`);
    // туда уходят индексы, действие берётся из собранного списка.
    let candidates: Vec<(KeyboardShortcut, usize)> = all
        .iter()
        .enumerate()
        .map(|(i, (sc, _))| (*sc, i))
        .collect();
    consume_first(ctx, &candidates).map(|i| all[i].1.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;

    #[test]
    fn punctuation_keys_are_written_as_signs() {
        let ctx = Context::default();
        ctx.set_os(egui::os::OperatingSystem::Windows);
        let text = |m, k| format_shortcut(&ctx, &KeyboardShortcut::new(m, k));
        let ctrl = Modifiers::COMMAND;
        assert_eq!(text(ctrl, Key::Comma), "Ctrl+,");
        assert_eq!(text(ctrl, Key::Minus), "Ctrl+-");
        assert_eq!(text(ctrl, Key::Plus), "Ctrl++");
        assert_eq!(text(Modifiers::NONE, Key::Backtick), "`");
        assert_eq!(text(ctrl | Modifiers::SHIFT, Key::Slash), "Ctrl+Shift+/");
        // Остальное — как у egui.
        for key in [Key::S, Key::F3, Key::ArrowDown, Key::Num1, Key::Enter] {
            let sc = KeyboardShortcut::new(ctrl, key);
            assert_eq!(format_shortcut(&ctx, &sc), ctx.format_shortcut(&sc));
        }
    }
}
