//! Undo/redo правок с коалесценцией набора.
//!
//! Правка со смещением сразу за последней, той же природы и в пределах
//! окна времени дописывается в последнюю запись — «набрал 8 байт подряд»
//! откатывается одним `Ctrl+Z`, как в HxD/ImHex.

use smallvec::SmallVec;

/// Природа правки — разные не склеиваются.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum EditKind {
    /// Ниблы в колонке данных.
    Hex,
    /// Символы в текстовой колонке.
    Text,
    /// Вставка из буфера (один блок — одна запись).
    Paste,
    /// Откат байта к оригиналу (`Backspace`/`Delete`).
    Revert,
    /// Программная правка через API.
    Api,
}

/// Одна запись: непрерывный отрезок `[offset, offset + old.len())`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Edit {
    pub offset: u64,
    pub old: SmallVec<[u8; 8]>,
    pub new: SmallVec<[u8; 8]>,
    pub kind: EditKind,
}

impl Edit {
    #[must_use]
    pub fn byte(offset: u64, old: u8, new: u8, kind: EditKind) -> Self {
        Self {
            offset,
            old: SmallVec::from_slice(&[old]),
            new: SmallVec::from_slice(&[new]),
            kind,
        }
    }

    #[must_use]
    pub fn block(offset: u64, old: &[u8], new: &[u8], kind: EditKind) -> Self {
        debug_assert_eq!(old.len(), new.len());
        Self {
            offset,
            old: SmallVec::from_slice(old),
            new: SmallVec::from_slice(new),
            kind,
        }
    }

    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.old.len()
    }

    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.old.is_empty()
    }

    #[inline]
    #[must_use]
    pub fn end(&self) -> u64 {
        self.offset + self.old.len() as u64
    }
}

/// Окно коалесценции, секунды.
pub const COALESCE_WINDOW: f64 = 1.0;
/// Максимальная длина склеенной записи (байт).
const COALESCE_MAX: usize = 4096;

/// Стек undo/redo ограниченной глубины.
#[derive(Clone, Debug)]
pub struct UndoStack {
    entries: Vec<Edit>,
    /// `entries[..pos]` — применённые, `entries[pos..]` — redo.
    pos: usize,
    cap: usize,
    last_time: f64,
}

impl Default for UndoStack {
    fn default() -> Self {
        Self::new(256)
    }
}

impl UndoStack {
    #[must_use]
    pub fn new(cap: usize) -> Self {
        Self {
            entries: Vec::new(),
            pos: 0,
            cap: cap.max(1),
            last_time: f64::NEG_INFINITY,
        }
    }

    /// Записать правку. Ветка redo сбрасывается. `now` — секунды
    /// (`ctx.input(|i| i.time)`), для коалесценции.
    pub fn push(&mut self, edit: Edit, now: f64) {
        if edit.is_empty() {
            return;
        }
        self.entries.truncate(self.pos);
        let within = now - self.last_time <= COALESCE_WINDOW;
        self.last_time = now;
        if within
            && let Some(last) = self.entries.last_mut()
            && last.kind == edit.kind
            && matches!(edit.kind, EditKind::Hex | EditKind::Text | EditKind::Revert)
            && last.end() == edit.offset
            && last.len() + edit.len() <= COALESCE_MAX
        {
            last.old.extend_from_slice(&edit.old);
            last.new.extend_from_slice(&edit.new);
            return;
        }
        // Повторная правка того же байта той же природы (второй нибл после
        // commit верхнего) — заменяем `new`, оригинал остаётся.
        if within
            && let Some(last) = self.entries.last_mut()
            && last.kind == edit.kind
            && edit.kind == EditKind::Hex
            && edit.len() == 1
            && last.end() == edit.offset + 1
        {
            *last.new.last_mut().expect("непустая запись") = edit.new[0];
            return;
        }
        self.entries.push(edit);
        if self.entries.len() > self.cap {
            let excess = self.entries.len() - self.cap;
            self.entries.drain(..excess);
        }
        self.pos = self.entries.len();
    }

    /// Откатить: возвращает запись, чьи `old` нужно применить.
    pub fn undo(&mut self) -> Option<&Edit> {
        if self.pos == 0 {
            return None;
        }
        self.pos -= 1;
        // Откат прерывает коалесценцию: следующая правка — новая запись.
        self.last_time = f64::NEG_INFINITY;
        Some(&self.entries[self.pos])
    }

    /// Повторить: возвращает запись, чьи `new` нужно применить.
    pub fn redo(&mut self) -> Option<&Edit> {
        if self.pos >= self.entries.len() {
            return None;
        }
        let e = &self.entries[self.pos];
        self.pos += 1;
        self.last_time = f64::NEG_INFINITY;
        Some(e)
    }

    /// Текущая глубина.
    #[must_use]
    pub fn cap(&self) -> usize {
        self.cap
    }

    /// Изменить глубину: лишние (самые старые) записи отбрасываются.
    pub fn set_cap(&mut self, cap: usize) {
        let cap = cap.max(1);
        if cap == self.cap {
            return;
        }
        self.cap = cap;
        if self.entries.len() > cap {
            let excess = self.entries.len() - cap;
            self.entries.drain(..excess);
            self.pos = self.pos.saturating_sub(excess);
        }
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        self.pos > 0
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        self.pos < self.entries.len()
    }

    #[must_use]
    pub fn undo_count(&self) -> usize {
        self.pos
    }

    #[must_use]
    pub fn redo_count(&self) -> usize {
        self.entries.len() - self.pos
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.pos = 0;
        self.last_time = f64::NEG_INFINITY;
    }

    /// Разорвать коалесценцию (переход, смена колонки).
    pub fn break_coalescing(&mut self) {
        self.last_time = f64::NEG_INFINITY;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesces_adjacent_same_kind_within_window() {
        let mut u = UndoStack::new(10);
        u.push(Edit::byte(10, 0, 1, EditKind::Hex), 0.0);
        u.push(Edit::byte(11, 0, 2, EditKind::Hex), 0.5);
        u.push(Edit::byte(12, 0, 3, EditKind::Hex), 0.9);
        assert_eq!(u.undo_count(), 1);
        let e = u.undo().unwrap();
        assert_eq!(e.offset, 10);
        assert_eq!(e.new.as_slice(), &[1, 2, 3]);
        assert_eq!(e.old.as_slice(), &[0, 0, 0]);
    }

    #[test]
    fn no_coalesce_on_gap_kind_or_time() {
        let mut u = UndoStack::new(10);
        u.push(Edit::byte(10, 0, 1, EditKind::Hex), 0.0);
        u.push(Edit::byte(12, 0, 2, EditKind::Hex), 0.1); // разрыв
        u.push(Edit::byte(13, 0, 3, EditKind::Text), 0.2); // другая природа
        u.push(Edit::byte(14, 0, 4, EditKind::Text), 5.0); // время вышло
        assert_eq!(u.undo_count(), 4);
    }

    #[test]
    fn second_nibble_replaces_last_new() {
        let mut u = UndoStack::new(10);
        // Верхний нибл закоммичен: 0x00 → 0xA0, потом нижний: 0xA0 → 0xAB.
        u.push(Edit::byte(10, 0x00, 0xA0, EditKind::Hex), 0.0);
        u.push(Edit::byte(10, 0xA0, 0xAB, EditKind::Hex), 0.1);
        assert_eq!(u.undo_count(), 1);
        let e = u.undo().unwrap();
        assert_eq!(e.old.as_slice(), &[0x00]);
        assert_eq!(e.new.as_slice(), &[0xAB]);
    }

    #[test]
    fn undo_redo_and_truncate() {
        let mut u = UndoStack::new(10);
        u.push(Edit::byte(1, 0, 1, EditKind::Api), 0.0);
        u.push(Edit::byte(5, 0, 1, EditKind::Api), 0.0);
        assert!(u.can_undo());
        assert_eq!(u.undo().unwrap().offset, 5);
        assert!(u.can_redo());
        assert_eq!(u.redo().unwrap().offset, 5);
        assert!(!u.can_redo());
        u.undo();
        u.push(Edit::byte(9, 0, 1, EditKind::Api), 0.0);
        assert!(!u.can_redo(), "новая правка сбрасывает redo");
        assert_eq!(u.undo_count(), 2);
    }

    #[test]
    fn cap_trims_oldest() {
        let mut u = UndoStack::new(3);
        for i in 0..10u64 {
            u.push(Edit::byte(i * 10, 0, 1, EditKind::Api), 0.0);
        }
        assert_eq!(u.undo_count(), 3);
        assert_eq!(u.undo().unwrap().offset, 90);
        assert_eq!(u.undo().unwrap().offset, 80);
        assert_eq!(u.undo().unwrap().offset, 70);
        assert!(u.undo().is_none());
    }

    #[test]
    fn set_cap_trims_and_keeps_position() {
        let mut u = UndoStack::new(10);
        for i in 0..6u64 {
            u.push(Edit::byte(i * 10, 0, 1, EditKind::Api), 0.0);
        }
        u.undo();
        assert_eq!(u.undo_count(), 5);
        assert_eq!(u.redo_count(), 1);
        u.set_cap(3);
        assert_eq!(u.cap(), 3);
        // Отброшены 3 старейшие; позиция сдвинулась вместе с ними.
        assert_eq!(u.undo_count(), 2);
        assert_eq!(u.redo_count(), 1);
        assert_eq!(u.undo().unwrap().offset, 40);
        u.set_cap(0);
        assert_eq!(u.cap(), 1);
        u.set_cap(100);
        assert_eq!(u.cap(), 100);
    }

    #[test]
    fn undo_breaks_coalescing() {
        let mut u = UndoStack::new(10);
        u.push(Edit::byte(10, 0, 1, EditKind::Hex), 0.0);
        u.undo();
        u.redo();
        u.push(Edit::byte(11, 0, 2, EditKind::Hex), 0.1);
        assert_eq!(u.undo_count(), 2);
    }
}
