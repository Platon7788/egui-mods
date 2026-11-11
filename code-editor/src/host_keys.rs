//! Клавиши хоста ([`crate::EditorConfig::host_keys`]): сочетания, которые
//! редактор поглощает до `TextEdit`/просмотрщика и отдаёт хосту событием
//! [`crate::EditorOutput::host_keys`].
//!
//! Порядок кадра: Esc закрывает открытую панель поиска; затем клавиши хоста
//! (от сочетаний с большим числом модификаторов к меньшему — как `keymap`
//! листинга, поэтому Shift+N побеждает N); затем встроенные — Enter-активация
//! ссылки, Ctrl+F/Ctrl+H/F3. Хост побеждает встроенные: резервация явная.
//!
//! Гарантии. Редактор владеет клавиатурой, только когда у него фокус; без
//! фокуса и при пустом списке кадр не стоит ничего (клавиши не читаются).
//! Поглощённое событие удаляется из `ctx.input` целиком (`key_pressed` тоже
//! станет `false`); если у него нет `ctrl`/`command`/`alt`, вместе с ним
//! удаляется и следующее за ним [`Event::Text`] этого кадра — сопоставление
//! идёт по позиции события, а не по символу, потому что символ зависит от
//! раскладки («N» на русской — «т»). Клавиши, которые хост не
//! зарезервировал, не трогаются: в режиме только чтения (оба пути) буквенные
//! клавиши и их `Text` видны в `ctx.input` после `show` — хост читает их
//! сам. В редактируемом режиме зарезервированная буква перестаёт
//! печататься — это контракт: резервируйте сочетания с `ctrl`/`command`/`alt`
//! или пользуйтесь этим режимом осознанно.

use crate::{CodeEditor, SymbolId, widget::Ids};
use egui::{Event, EventFilter, Key, KeyboardShortcut, Modifiers, Ui};
use std::ops::Range;

/// Нажатие зарезервированного сочетания ([`crate::EditorConfig::host_keys`]).
/// Повтор клавиши (автоповтор ОС) приходит отдельным событием.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct HostKey {
    /// Сочетание из конфигурации (не нажатые модификаторы события).
    pub shortcut: KeyboardShortcut,
    /// Позиция каретки на момент нажатия: строка и колонка в Unicode scalar,
    /// от нуля (как [`CodeEditor::cursor`]).
    pub cursor: (usize, usize),
    /// Байтовое смещение каретки в документе.
    pub offset: usize,
    /// Символ слоя [`CodeEditor::set_spans`] под кареткой (как
    /// [`CodeEditor::symbol_at_cursor`]) и его диапазон.
    pub symbol: Option<(SymbolId, Range<usize>)>,
}

/// Число модификаторов сочетания: чем больше, тем оно специфичнее.
fn weight(m: Modifiers) -> u8 {
    u8::from(m.alt) + u8::from(m.shift) + u8::from(m.ctrl || m.command || m.mac_cmd)
}

/// Самое специфичное сочетание, совпавшее с нажатием.
fn matching(shortcuts: &[KeyboardShortcut], event: &Event) -> Option<KeyboardShortcut> {
    let Event::Key {
        key,
        pressed: true,
        modifiers,
        ..
    } = event
    else {
        return None;
    };
    shortcuts
        .iter()
        .filter(|s| s.logical_key == *key && modifiers.matches_logically(s.modifiers))
        .max_by_key(|s| weight(s.modifiers))
        .copied()
}

fn is_escape(event: &Event) -> bool {
    matches!(
        event,
        Event::Key {
            key: Key::Escape,
            pressed: true,
            ..
        }
    )
}

/// Фильтр фокуса виджета редактора с учётом клавиш хоста: egui снимает
/// фокус на Esc и уводит его на Tab в `Memory::begin_pass`, до кода кадра,
/// по фильтру фокусного виджета прошлого кадра. Без клавиш хоста фильтр не
/// меняется.
///
/// egui реагирует только на Esc без модификаторов и на Tab без них или с
/// одним Shift. Фильтр — один флаг на клавишу, поэтому он ставится только
/// для сочетания без модификаторов (по `matches_logically` оно ловит и
/// Shift+Tab): резервация Ctrl+Tab или Shift+Esc не должна отнимать у egui
/// обычные Tab и Esc (иначе Tab в просмотрщике — ловушка фокуса). Shift+Tab,
/// зарезервированный отдельно, гасит направление фокуса при поглощении
/// ([`CodeEditor::take_host_keys`]).
pub(crate) fn host_filter(shortcuts: &[KeyboardShortcut], mut base: EventFilter) -> EventFilter {
    for shortcut in shortcuts {
        if shortcut.modifiers != Modifiers::NONE {
            continue;
        }
        match shortcut.logical_key {
            Key::Escape => base.escape = true,
            Key::Tab => base.tab = true,
            _ => {}
        }
    }
    base
}

impl CodeEditor {
    /// Поглотить клавиши хоста этого кадра (до `TextEdit`/просмотрщика).
    pub(crate) fn take_host_keys(&self, ui: &Ui, ids: &Ids) -> Vec<HostKey> {
        if self.config.host_keys.is_empty() {
            return Vec::new();
        }
        let (owner, lost) = ui.memory(|m| {
            let owner = m.has_focus(ids.text);
            // Esc мог снять фокус ещё в `begin_pass` (фильтр прошлого кадра
            // не знал о резервации — первый кадр с фокусом): Esc принадлежит
            // редактору, фокус вернём.
            let lost = !owner && m.focused().is_none() && m.had_focus_last_frame(ids.text);
            (owner, lost)
        });
        if !owner && !lost {
            return Vec::new();
        }
        let shortcuts = &self.config.host_keys;
        let eligible = |event: &Event| owner || is_escape(event);
        let any = ui.input(|i| {
            i.events
                .iter()
                .any(|e| eligible(e) && matching(shortcuts, e).is_some())
        });
        if !any {
            return Vec::new();
        }
        let mut hits: Vec<KeyboardShortcut> = Vec::new();
        ui.input_mut(|i| {
            let events = std::mem::take(&mut i.events);
            let mut kept = Vec::with_capacity(events.len());
            // Следом за поглощённым сочетанием без ctrl/command/alt идёт его
            // `Text`: уберём и его, но не дальше следующего нажатия.
            let mut drop_text = false;
            for event in events {
                match &event {
                    Event::Key {
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        let hit = eligible(&event)
                            .then(|| matching(shortcuts, &event))
                            .flatten();
                        drop_text = hit.is_some()
                            && !(modifiers.ctrl || modifiers.command || modifiers.alt);
                        if let Some(shortcut) = hit {
                            hits.push(shortcut);
                            continue;
                        }
                    }
                    Event::Text(_) if drop_text => {
                        drop_text = false;
                        continue;
                    }
                    _ => {}
                }
                kept.push(event);
            }
            i.events = kept;
        });
        if lost {
            ui.memory_mut(|m| m.request_focus(ids.text));
        }
        // Tab мог выставить направление фокуса ещё в `begin_pass` (первый кадр
        // с фокусом или Shift+Tab без фильтра): поглощённый Tab принадлежит
        // хосту — направление гасится до создания виджета текста.
        if hits.iter().any(|s| s.logical_key == Key::Tab) {
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
        let cursor = self.cursor();
        let offset = self.char_byte(self.cursor.primary.index.into());
        let symbol = self.symbol_at_cursor();
        hits.into_iter()
            .map(|shortcut| HostKey {
                shortcut,
                cursor,
                offset,
                symbol: symbol.clone(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn the_most_specific_shortcut_wins_and_extra_shift_alt_are_ignored() {
        let plain = KeyboardShortcut::new(Modifiers::NONE, Key::N);
        let shifted = KeyboardShortcut::new(Modifiers::SHIFT, Key::N);
        let both = [plain, shifted];
        assert_eq!(
            matching(&both, &press(Key::N, Modifiers::SHIFT)),
            Some(shifted)
        );
        assert_eq!(
            matching(&both, &press(Key::N, Modifiers::NONE)),
            Some(plain)
        );
        // Лишний Alt не мешает (matches_logically), лишний Ctrl — мешает.
        assert_eq!(matching(&both, &press(Key::N, Modifiers::ALT)), Some(plain));
        assert_eq!(matching(&both, &press(Key::N, Modifiers::CTRL)), None);
        assert_eq!(matching(&both, &press(Key::M, Modifiers::NONE)), None);
        let release = Event::Key {
            key: Key::N,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        assert_eq!(matching(&both, &release), None);
    }

    #[test]
    fn the_filter_keeps_escape_and_tab_only_when_reserved() {
        let base = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            tab: false,
            escape: false,
        };
        let same = |f: EventFilter| {
            (f.horizontal_arrows, f.vertical_arrows, f.tab, f.escape) == (true, true, false, false)
        };
        assert!(same(host_filter(&[], base)));
        let n = KeyboardShortcut::new(Modifiers::NONE, Key::N);
        assert!(same(host_filter(&[n], base)));
        let esc = KeyboardShortcut::new(Modifiers::NONE, Key::Escape);
        let filter = host_filter(&[n, esc], base);
        assert!(filter.escape && !filter.tab);
        let tab = KeyboardShortcut::new(Modifiers::NONE, Key::Tab);
        assert!(host_filter(&[tab], base).tab);
        // С модификаторами egui на них не реагирует — фильтр не нужен.
        let ctrl_tab = KeyboardShortcut::new(Modifiers::CTRL, Key::Tab);
        let shift_tab = KeyboardShortcut::new(Modifiers::SHIFT, Key::Tab);
        let shift_esc = KeyboardShortcut::new(Modifiers::SHIFT, Key::Escape);
        assert!(same(host_filter(&[ctrl_tab, shift_tab, shift_esc], base)));
    }
}
