//! Раскладка хоткеев. По умолчанию — IDA-совместимая; все поля публичны,
//! потребитель перебиндит что угодно.
//!
//! Порядок проверки в `input.rs` — от специфичных к общим: egui
//! `consume_shortcut` игнорирует «лишние» Shift/Alt, поэтому `Ctrl+Shift+C`
//! проверяется раньше `Ctrl+C`, `Shift+H` — раньше `H`.
//!
//! `*` в `egui::Key` отсутствует, поэтому «залипание» подсветки — `Shift+H`.
//! `Ctrl+0` занят сбросом масштаба шрифта — слоты закладок `1..=9`.
//! Слоты: `Alt+цифра` — перейти, `Ctrl+Alt+цифра` — назначить (сравнение
//! точное); `Ctrl+цифра` свободен для вкладок `egui-tabs`.

use egui::{Key, KeyboardShortcut, Modifiers};

const fn ks(m: Modifiers, k: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(m, k)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyMap {
    pub goto: KeyboardShortcut,
    pub goto_alt: KeyboardShortcut,
    pub follow: KeyboardShortcut,
    pub follow_alt: KeyboardShortcut,
    /// История назад (IDA: Esc).
    pub back: KeyboardShortcut,
    pub back_alt: KeyboardShortcut,
    pub history_back: KeyboardShortcut,
    pub history_forward: KeyboardShortcut,
    pub rename: KeyboardShortcut,
    pub comment: KeyboardShortcut,
    pub comment_alt: KeyboardShortcut,
    pub xrefs: KeyboardShortcut,
    pub toggle_highlight: KeyboardShortcut,
    pub find: KeyboardShortcut,
    pub find_next: KeyboardShortcut,
    /// Предыдущее совпадение (`Shift+F3`).
    pub find_prev: KeyboardShortcut,
    pub select_all: KeyboardShortcut,
    pub copy: KeyboardShortcut,
    pub copy_as: KeyboardShortcut,
    pub bookmark_toggle: KeyboardShortcut,
    pub bookmark_list: KeyboardShortcut,
    /// Маркер (цвет + подпись) на строке курсора / выделении.
    pub mark: KeyboardShortcut,
    pub mark_list: KeyboardShortcut,
    /// Модификаторы для `1..=9` — перейти к слоту (по умолчанию `Alt`;
    /// сравнение точное: `Ctrl+Alt+цифра` — это назначение, не переход).
    pub bookmark_slot_goto: Modifiers,
    /// Модификаторы для `1..=9` — назначить слот (по умолчанию `Ctrl+Alt`).
    /// `Ctrl+цифра` оставлен вкладкам `egui-tabs`.
    pub bookmark_slot_set: Modifiers,
    pub up: KeyboardShortcut,
    pub down: KeyboardShortcut,
    pub page_up: KeyboardShortcut,
    pub page_down: KeyboardShortcut,
    pub home: KeyboardShortcut,
    pub end: KeyboardShortcut,
    pub doc_home: KeyboardShortcut,
    pub doc_end: KeyboardShortcut,
    /// Прокрутка на строку без смены курсора.
    pub scroll_up: KeyboardShortcut,
    pub scroll_down: KeyboardShortcut,
    pub font_reset: KeyboardShortcut,
}

impl Default for KeyMap {
    fn default() -> Self {
        Self {
            goto: ks(Modifiers::COMMAND, Key::G),
            goto_alt: ks(Modifiers::NONE, Key::G),
            follow: ks(Modifiers::NONE, Key::Enter),
            follow_alt: ks(Modifiers::NONE, Key::Space),
            back: ks(Modifiers::NONE, Key::Escape),
            back_alt: ks(Modifiers::NONE, Key::Backspace),
            history_back: ks(Modifiers::ALT, Key::ArrowLeft),
            history_forward: ks(Modifiers::ALT, Key::ArrowRight),
            rename: ks(Modifiers::NONE, Key::N),
            comment: ks(Modifiers::NONE, Key::Semicolon),
            comment_alt: ks(Modifiers::NONE, Key::Colon),
            xrefs: ks(Modifiers::NONE, Key::X),
            toggle_highlight: ks(Modifiers::SHIFT, Key::H),
            find: ks(Modifiers::COMMAND, Key::F),
            find_next: ks(Modifiers::NONE, Key::F3),
            find_prev: ks(Modifiers::SHIFT, Key::F3),
            select_all: ks(Modifiers::COMMAND, Key::A),
            copy: ks(Modifiers::COMMAND, Key::C),
            copy_as: ks(Modifiers::COMMAND | Modifiers::SHIFT, Key::C),
            bookmark_toggle: ks(Modifiers::COMMAND, Key::B),
            bookmark_list: ks(Modifiers::COMMAND, Key::K),
            mark: ks(Modifiers::NONE, Key::M),
            mark_list: ks(Modifiers::COMMAND, Key::M),
            bookmark_slot_goto: Modifiers::ALT,
            bookmark_slot_set: Modifiers::COMMAND | Modifiers::ALT,
            up: ks(Modifiers::NONE, Key::ArrowUp),
            down: ks(Modifiers::NONE, Key::ArrowDown),
            page_up: ks(Modifiers::NONE, Key::PageUp),
            page_down: ks(Modifiers::NONE, Key::PageDown),
            home: ks(Modifiers::NONE, Key::Home),
            end: ks(Modifiers::NONE, Key::End),
            doc_home: ks(Modifiers::COMMAND, Key::Home),
            doc_end: ks(Modifiers::COMMAND, Key::End),
            scroll_up: ks(Modifiers::COMMAND, Key::ArrowUp),
            scroll_down: ks(Modifiers::COMMAND, Key::ArrowDown),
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
            k.goto,
            k.goto_alt,
            k.follow,
            k.follow_alt,
            k.back,
            k.back_alt,
            k.history_back,
            k.history_forward,
            k.rename,
            k.comment,
            k.comment_alt,
            k.xrefs,
            k.toggle_highlight,
            k.find,
            k.find_next,
            k.find_prev,
            k.select_all,
            k.copy,
            k.copy_as,
            k.bookmark_toggle,
            k.bookmark_list,
            k.mark,
            k.mark_list,
            k.up,
            k.down,
            k.page_up,
            k.page_down,
            k.home,
            k.end,
            k.doc_home,
            k.doc_end,
            k.scroll_up,
            k.scroll_down,
            k.font_reset,
        ];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b, "дубликат биндинга {a:?}");
            }
        }
    }
}
