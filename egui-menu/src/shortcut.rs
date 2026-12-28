//! Глобальные сочетания клавиш пунктов меню.

use egui::{Context, KeyboardShortcut};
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
