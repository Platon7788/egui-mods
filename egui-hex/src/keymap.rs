//! Раскладка хоткеев. По умолчанию — HxD/ImHex-совместимая; все поля
//! публичны, потребитель перебиндит что угодно.
//!
//! Порядок проверки в `input.rs` — от специфичных к общим: egui
//! `consume_shortcut` игнорирует «лишние» модификаторы, поэтому
//! `Ctrl+Shift+C` проверяется раньше `Ctrl+C`, `Shift+F3` — раньше `F3`.
//! Shift-расширение выделения для навигации — модификатор поверх биндинга.

use egui::{Key, KeyboardShortcut, Modifiers};

const fn ks(m: Modifiers, k: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(m, k)
}

/// Раскладка хоткеев виджета. Все поля публичны: потребитель меняет любое
/// сочетание, не пересобирая структуру целиком.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyMap {
    pub left: KeyboardShortcut,
    pub right: KeyboardShortcut,
    pub up: KeyboardShortcut,
    pub down: KeyboardShortcut,
    pub page_up: KeyboardShortcut,
    pub page_down: KeyboardShortcut,
    pub home: KeyboardShortcut,
    pub end: KeyboardShortcut,
    pub doc_start: KeyboardShortcut,
    pub doc_end: KeyboardShortcut,
    pub select_all: KeyboardShortcut,
    pub copy: KeyboardShortcut,
    pub copy_as: KeyboardShortcut,
    pub paste: KeyboardShortcut,
    pub goto: KeyboardShortcut,
    pub find: KeyboardShortcut,
    pub find_next: KeyboardShortcut,
    pub find_prev: KeyboardShortcut,
    pub undo: KeyboardShortcut,
    pub redo: KeyboardShortcut,
    pub redo_alt: KeyboardShortcut,
    pub history_back: KeyboardShortcut,
    pub history_forward: KeyboardShortcut,
    /// Вход/выход из правки (`Explicit`).
    pub edit: KeyboardShortcut,
    /// Enter: `activated` + переход по указателю.
    pub activate: KeyboardShortcut,
    /// Переключение колонки данные ↔ текст.
    pub switch_column: KeyboardShortcut,
    /// Откат байта к оригиналу.
    pub revert: KeyboardShortcut,
    pub revert_alt: KeyboardShortcut,
    pub bookmark_toggle: KeyboardShortcut,
    pub bookmark_list: KeyboardShortcut,
    /// Модификаторы для `1..=9` — перейти к слоту (по умолчанию `Alt`;
    /// сравнение точное: `Ctrl+Alt+цифра` — это назначение, не переход).
    pub bookmark_slot_goto: Modifiers,
    /// Модификаторы для `1..=9` — назначить слот (по умолчанию `Ctrl+Alt`).
    /// `Ctrl+цифра` оставлен вкладкам `egui-tabs`.
    pub bookmark_slot_set: Modifiers,
    pub next_region: KeyboardShortcut,
    pub prev_region: KeyboardShortcut,
    /// Esc: правка → overlay → выделение.
    pub cancel: KeyboardShortcut,
    pub font_reset: KeyboardShortcut,
}

impl Default for KeyMap {
    fn default() -> Self {
        Self {
            left: ks(Modifiers::NONE, Key::ArrowLeft),
            right: ks(Modifiers::NONE, Key::ArrowRight),
            up: ks(Modifiers::NONE, Key::ArrowUp),
            down: ks(Modifiers::NONE, Key::ArrowDown),
            page_up: ks(Modifiers::NONE, Key::PageUp),
            page_down: ks(Modifiers::NONE, Key::PageDown),
            home: ks(Modifiers::NONE, Key::Home),
            end: ks(Modifiers::NONE, Key::End),
            doc_start: ks(Modifiers::COMMAND, Key::Home),
            doc_end: ks(Modifiers::COMMAND, Key::End),
            select_all: ks(Modifiers::COMMAND, Key::A),
            copy: ks(Modifiers::COMMAND, Key::C),
            copy_as: ks(Modifiers::COMMAND | Modifiers::SHIFT, Key::C),
            paste: ks(Modifiers::COMMAND, Key::V),
            goto: ks(Modifiers::COMMAND, Key::G),
            find: ks(Modifiers::COMMAND, Key::F),
            find_next: ks(Modifiers::NONE, Key::F3),
            find_prev: ks(Modifiers::SHIFT, Key::F3),
            undo: ks(Modifiers::COMMAND, Key::Z),
            redo: ks(Modifiers::COMMAND, Key::Y),
            redo_alt: ks(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z),
            history_back: ks(Modifiers::ALT, Key::ArrowLeft),
            history_forward: ks(Modifiers::ALT, Key::ArrowRight),
            edit: ks(Modifiers::NONE, Key::F2),
            activate: ks(Modifiers::NONE, Key::Enter),
            switch_column: ks(Modifiers::NONE, Key::Tab),
            revert: ks(Modifiers::NONE, Key::Backspace),
            revert_alt: ks(Modifiers::NONE, Key::Delete),
            bookmark_toggle: ks(Modifiers::COMMAND, Key::B),
            bookmark_list: ks(Modifiers::COMMAND, Key::K),
            bookmark_slot_goto: Modifiers::ALT,
            bookmark_slot_set: Modifiers::COMMAND | Modifiers::ALT,
            next_region: ks(Modifiers::ALT, Key::ArrowDown),
            prev_region: ks(Modifiers::ALT, Key::ArrowUp),
            cancel: ks(Modifiers::NONE, Key::Escape),
            font_reset: ks(Modifiers::COMMAND, Key::Num0),
        }
    }
}

/// Клавиши цифр `1..=9` для слотов закладок.
pub const SLOT_KEYS: [Key; 9] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_has_no_duplicate_bindings() {
        let k = KeyMap::default();
        let all = [
            k.left,
            k.right,
            k.up,
            k.down,
            k.page_up,
            k.page_down,
            k.home,
            k.end,
            k.doc_start,
            k.doc_end,
            k.select_all,
            k.copy,
            k.copy_as,
            k.paste,
            k.goto,
            k.find,
            k.find_next,
            k.find_prev,
            k.undo,
            k.redo,
            k.redo_alt,
            k.history_back,
            k.history_forward,
            k.edit,
            k.activate,
            k.switch_column,
            k.revert,
            k.revert_alt,
            k.bookmark_toggle,
            k.bookmark_list,
            k.next_region,
            k.prev_region,
            k.cancel,
            k.font_reset,
        ];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b, "дубликат биндинга {a:?}");
            }
        }
    }
}
