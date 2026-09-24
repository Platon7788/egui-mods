//! Undo/redo правок: коалесценция набора, группы, лимиты по числу записей
//! и по байтам.
//!
//! Правка со смещением сразу за последней, той же природы и в пределах
//! окна времени дописывается в последнюю запись — «набрал 8 байт подряд»
//! откатывается одним `Ctrl+Z`, как в HxD/ImHex. Группа
//! ([`UndoStack::begin_group`] … [`UndoStack::end_group`]) собирает
//! несколько несмежных правок (откат разбросанных патчей, заполнение) в
//! одну запись: один `Ctrl+Z` — вся операция, и глубина стека не тратится
//! на каждый отрезок.

use std::collections::VecDeque;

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
    /// Заполнение диапазона образцом.
    Fill,
}

/// Одна правка: непрерывный отрезок `[offset, offset + old.len())`.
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
        self.offset.saturating_add(self.old.len() as u64)
    }

    /// Память под значения правки (байт).
    #[inline]
    fn cost(&self) -> usize {
        self.old.len() + self.new.len()
    }
}

/// Окно коалесценции, секунды.
pub const COALESCE_WINDOW: f64 = 1.0;
/// Максимальная длина склеенной записи (байт).
const COALESCE_MAX: usize = 4096;
/// Лимит памяти стека по умолчанию (байт значений `old` + `new`).
pub const DEFAULT_UNDO_BYTES: usize = 64 * 1024 * 1024;

/// Запись стека: правки, откатываемые вместе.
#[derive(Clone, Debug)]
struct Entry {
    edits: SmallVec<[Edit; 1]>,
    /// Собрана группой — не коалесцируется с последующим набором.
    grouped: bool,
    cost: usize,
}

/// Стек undo/redo ограниченной глубины и памяти.
#[derive(Clone, Debug)]
pub struct UndoStack {
    entries: VecDeque<Entry>,
    /// `entries[..pos]` — применённые, `entries[pos..]` — redo.
    pos: usize,
    cap: usize,
    byte_cap: usize,
    bytes: usize,
    last_time: f64,
    group_depth: u32,
    /// Запись текущей группы уже создана (последняя в стеке).
    group_open: bool,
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
            entries: VecDeque::new(),
            pos: 0,
            cap: cap.max(1),
            byte_cap: DEFAULT_UNDO_BYTES,
            bytes: 0,
            last_time: f64::NEG_INFINITY,
            group_depth: 0,
            group_open: false,
        }
    }

    /// Записать правку. Ветка redo сбрасывается. `now` — секунды
    /// (`ctx.input(|i| i.time)`), для коалесценции. Внутри группы правка
    /// дописывается в запись группы.
    pub fn push(&mut self, edit: Edit, now: f64) {
        if edit.is_empty() {
            return;
        }
        if self.group_depth > 0 && self.group_open {
            let cost = edit.cost();
            let e = self.entries.back_mut().expect("запись группы создана");
            match e.edits.last_mut() {
                Some(last) if last.kind == edit.kind && last.end() == edit.offset => {
                    last.old.extend_from_slice(&edit.old);
                    last.new.extend_from_slice(&edit.new);
                }
                _ => e.edits.push(edit),
            }
            e.cost += cost;
            self.bytes += cost;
            return;
        }
        self.drop_redo();
        let within = now - self.last_time <= COALESCE_WINDOW;
        self.last_time = now;
        if self.group_depth == 0
            && within
            && let Some(e) = self.entries.back_mut()
            && !e.grouped
            && e.edits.len() == 1
        {
            let last = &mut e.edits[0];
            if last.kind == edit.kind
                && matches!(edit.kind, EditKind::Hex | EditKind::Text | EditKind::Revert)
                && last.end() == edit.offset
                && last.len() + edit.len() <= COALESCE_MAX
            {
                last.old.extend_from_slice(&edit.old);
                last.new.extend_from_slice(&edit.new);
                e.cost += edit.cost();
                self.bytes += edit.cost();
                return;
            }
            // Повторная правка того же байта той же природы (второй нибл
            // после commit верхнего) — заменяем `new`, оригинал остаётся.
            if last.kind == edit.kind
                && edit.kind == EditKind::Hex
                && edit.len() == 1
                && last.end() == edit.offset.saturating_add(1)
            {
                *last.new.last_mut().expect("непустая запись") = edit.new[0];
                return;
            }
        }
        let cost = edit.cost();
        let grouped = self.group_depth > 0;
        self.entries.push_back(Entry {
            edits: SmallVec::from_elem(edit, 1),
            grouped,
            cost,
        });
        self.bytes += cost;
        self.pos = self.entries.len();
        if grouped {
            self.group_open = true;
        } else {
            self.trim();
        }
    }

    /// Начать группу: правки до парного [`UndoStack::end_group`] станут
    /// одной записью. Группы вкладываются (считается глубина); пустая
    /// группа записи не создаёт.
    pub fn begin_group(&mut self) {
        self.group_depth += 1;
    }

    /// Закончить группу.
    pub fn end_group(&mut self) {
        if self.group_depth == 0 {
            return;
        }
        self.group_depth -= 1;
        if self.group_depth == 0 {
            self.group_open = false;
            self.last_time = f64::NEG_INFINITY;
            self.trim();
        }
    }

    /// Открыта ли группа.
    #[must_use]
    pub fn in_group(&self) -> bool {
        self.group_depth > 0
    }

    /// Откатить: возвращает правки записи в порядке применения; их `old`
    /// нужно применить **в обратном** порядке. Открытая группа закрывается.
    pub fn undo(&mut self) -> Option<&[Edit]> {
        self.close_group();
        if self.pos == 0 {
            return None;
        }
        self.pos -= 1;
        // Откат прерывает коалесценцию: следующая правка — новая запись.
        self.last_time = f64::NEG_INFINITY;
        Some(&self.entries[self.pos].edits)
    }

    /// Повторить: возвращает правки записи, чьи `new` нужно применить по
    /// порядку.
    pub fn redo(&mut self) -> Option<&[Edit]> {
        self.close_group();
        if self.pos >= self.entries.len() {
            return None;
        }
        self.pos += 1;
        self.last_time = f64::NEG_INFINITY;
        Some(&self.entries[self.pos - 1].edits)
    }

    /// Текущая глубина.
    #[must_use]
    pub fn cap(&self) -> usize {
        self.cap
    }

    /// Изменить глубину: лишние (самые старые) записи отбрасываются.
    pub fn set_cap(&mut self, cap: usize) {
        let cap = cap.max(1);
        if cap != self.cap {
            self.cap = cap;
            self.trim();
        }
    }

    /// Лимит памяти значений (байт `old` + `new` по всем записям).
    #[must_use]
    pub fn byte_cap(&self) -> usize {
        self.byte_cap
    }

    /// Изменить лимит памяти: старые записи отбрасываются, пока сумма не
    /// влезет. Последняя запись остаётся всегда — даже больше лимита.
    pub fn set_byte_cap(&mut self, bytes: usize) {
        if bytes != self.byte_cap {
            self.byte_cap = bytes;
            self.trim();
        }
    }

    /// Занято памяти значениями правок (байт).
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.bytes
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
        self.bytes = 0;
        self.last_time = f64::NEG_INFINITY;
        // Идущая группа продолжится новой записью.
        self.group_open = false;
    }

    /// Разорвать коалесценцию (переход, смена колонки).
    pub fn break_coalescing(&mut self) {
        self.last_time = f64::NEG_INFINITY;
    }

    fn close_group(&mut self) {
        if self.group_depth > 0 {
            self.group_depth = 0;
            self.group_open = false;
            self.trim();
        }
    }

    fn drop_redo(&mut self) {
        while self.entries.len() > self.pos {
            let e = self.entries.pop_back().expect("длина > pos");
            self.bytes -= e.cost;
        }
    }

    /// Уложиться в глубину и память: сначала уходят самые старые
    /// применённые записи; если применённых нет — хвост redo (с конца,
    /// чтобы оставшиеся redo-записи были применимы по порядку).
    fn trim(&mut self) {
        if self.group_open {
            return;
        }
        while self.entries.len() > 1
            && (self.entries.len() > self.cap || self.bytes > self.byte_cap)
        {
            let e = if self.pos > 0 {
                self.pos -= 1;
                self.entries.pop_front()
            } else {
                self.entries.pop_back()
            };
            self.bytes -= e.map_or(0, |e| e.cost);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(e: Option<&[Edit]>) -> &Edit {
        let e = e.expect("запись есть");
        assert_eq!(e.len(), 1);
        &e[0]
    }

    #[test]
    fn coalesces_adjacent_same_kind_within_window() {
        let mut u = UndoStack::new(10);
        u.push(Edit::byte(10, 0, 1, EditKind::Hex), 0.0);
        u.push(Edit::byte(11, 0, 2, EditKind::Hex), 0.5);
        u.push(Edit::byte(12, 0, 3, EditKind::Hex), 0.9);
        assert_eq!(u.undo_count(), 1);
        let e = one(u.undo());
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
        let e = one(u.undo());
        assert_eq!(e.old.as_slice(), &[0x00]);
        assert_eq!(e.new.as_slice(), &[0xAB]);
    }

    #[test]
    fn undo_redo_and_truncate() {
        let mut u = UndoStack::new(10);
        u.push(Edit::byte(1, 0, 1, EditKind::Api), 0.0);
        u.push(Edit::byte(5, 0, 1, EditKind::Api), 0.0);
        assert!(u.can_undo());
        assert_eq!(one(u.undo()).offset, 5);
        assert!(u.can_redo());
        assert_eq!(one(u.redo()).offset, 5);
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
        assert_eq!(one(u.undo()).offset, 90);
        assert_eq!(one(u.undo()).offset, 80);
        assert_eq!(one(u.undo()).offset, 70);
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
        assert_eq!(one(u.undo()).offset, 40);
        u.set_cap(0);
        assert_eq!(u.cap(), 1);
        u.set_cap(100);
        assert_eq!(u.cap(), 100);
    }

    #[test]
    fn trimming_with_only_redo_drops_redo_tail_not_head() {
        let mut u = UndoStack::new(10);
        for i in 0..4u64 {
            u.push(Edit::byte(i, 0, 1, EditKind::Api), 0.0);
        }
        while u.undo().is_some() {}
        u.set_cap(2);
        // Остались первые две redo-записи — применимы по порядку.
        assert_eq!(one(u.redo()).offset, 0);
        assert_eq!(one(u.redo()).offset, 1);
        assert!(u.redo().is_none());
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

    #[test]
    fn group_is_one_entry_regardless_of_edit_count() {
        let mut u = UndoStack::new(4);
        u.begin_group();
        for i in 0..1000u64 {
            // Разбросанные отрезки: без группы съели бы всю глубину.
            u.push(Edit::byte(i * 3, 1, 0, EditKind::Revert), 0.0);
        }
        u.begin_group();
        u.push(Edit::byte(5000, 1, 0, EditKind::Revert), 0.0);
        u.end_group();
        assert!(u.in_group(), "вложенная группа не закрывает внешнюю");
        u.end_group();
        assert!(!u.in_group());
        assert_eq!(u.undo_count(), 1);
        let e = u.undo().unwrap();
        assert_eq!(e.len(), 1001);
        // Смежные правки внутри группы склеиваются.
        u.redo();
        u.begin_group();
        u.push(Edit::byte(10, 0, 1, EditKind::Fill), 0.0);
        u.push(Edit::byte(11, 0, 1, EditKind::Fill), 0.0);
        u.end_group();
        let e = u.undo().unwrap();
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].new.as_slice(), &[1, 1]);
        // Пустая группа записи не создаёт.
        let n = u.undo_count();
        u.begin_group();
        u.end_group();
        assert_eq!(u.undo_count(), n);
    }

    #[test]
    fn byte_budget_evicts_oldest_but_keeps_newest() {
        let mut u = UndoStack::new(1000);
        u.set_byte_cap(100);
        for i in 0..10u64 {
            u.push(Edit::block(i * 100, &[0; 20], &[1; 20], EditKind::Api), 0.0);
        }
        assert!(u.bytes() <= 100, "{}", u.bytes());
        assert_eq!(u.undo_count(), 2);
        // Одна запись больше лимита — остаётся (иначе её нельзя откатить).
        u.push(Edit::block(0, &[0; 200], &[1; 200], EditKind::Api), 0.0);
        assert_eq!(u.undo_count(), 1);
        assert_eq!(u.bytes(), 400);
        u.clear();
        assert_eq!(u.bytes(), 0);
    }
}
