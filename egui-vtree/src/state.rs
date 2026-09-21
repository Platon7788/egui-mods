//! Состояние дерева между кадрами.

use crate::arena::NodeId;
use std::collections::BTreeSet;

/// Состояние дерева. Выделение хранится как множество `NodeId` (без учёта
/// generation-упаковки — `NodeId` сам сопоставим и хешируется, но `BTreeSet`
/// нужен упорядоченный обход для `selected()`).
#[derive(Default)]
pub struct TreeState {
    pub(crate) widths: Vec<Option<f32>>,
    pub(crate) hidden: Vec<bool>,
    pub(crate) selection: BTreeSet<NodeId>,
    pub(crate) anchor: Option<NodeId>,
    pub(crate) cursor: Option<NodeId>,
    pub(crate) scroll_row: f32,
    pub(crate) scroll_to: Option<NodeId>,
    /// Кэш плоских видимых строк + версия дерева, на которой он собран.
    pub(crate) flat_cache: Vec<FlatRow>,
    pub(crate) flat_version: u64,
    /// Редактируемая сейчас ячейка `(NodeId, col)`.
    pub(crate) editing: Option<(NodeId, usize)>,
    /// Буфер редактируемого текста.
    pub(crate) edit_buf: String,
    /// На следующем кадре потребовать фокус на TextEdit'е.
    pub(crate) edit_focus_pending: bool,
}

/// Строка плоского кэша: узел + глубина + флаг «последний ребёнок» (для
/// отрисовки соединительных линий, если понадобится).
#[derive(Copy, Clone, Debug)]
pub(crate) struct FlatRow {
    pub node: NodeId,
    pub depth: u16,
    #[allow(dead_code)] // задел под соединительные линии; уже вычисляется корректно
    pub is_last_child: bool,
}

impl TreeState {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn scroll_to(&mut self, id: NodeId) {
        self.scroll_to = Some(id);
    }

    /// Текущая позиция прокрутки (в строках). Для тестов на устойчивость
    /// состояния после плохого `row_h`.
    #[must_use]
    #[doc(hidden)]
    pub fn debug_scroll_row(&self) -> f32 {
        self.scroll_row
    }

    /// Выделить один узел.
    pub fn select(&mut self, id: NodeId) {
        self.selection.clear();
        self.selection.insert(id);
        self.anchor = Some(id);
        self.cursor = Some(id);
    }

    /// Переключить (Ctrl+click).
    pub fn toggle_selection(&mut self, id: NodeId) -> bool {
        let changed = if self.selection.contains(&id) {
            self.selection.remove(&id)
        } else {
            self.selection.insert(id)
        };
        self.anchor = Some(id);
        self.cursor = Some(id);
        changed
    }

    /// Диапазон от текущего якоря (Shift+click).
    /// Для дерева «диапазон» — это подряд идущие строки *в плоском виде*,
    /// поэтому этот метод обычно зовёт сам виджет с уже нужным списком id.
    pub(crate) fn range_select_via_flat(
        &mut self,
        flat: &[FlatRow],
        from: NodeId,
        to: NodeId,
    ) -> bool {
        let (Some(a), Some(b)) = (
            flat.iter().position(|r| r.node == from),
            flat.iter().position(|r| r.node == to),
        ) else {
            return false;
        };
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let before = self.selection.clone();
        self.selection.clear();
        for r in &flat[lo..=hi] {
            self.selection.insert(r.node);
        }
        self.anchor = Some(from);
        self.cursor = Some(to);
        before != self.selection
    }

    #[must_use]
    pub fn is_selected(&self, id: NodeId) -> bool {
        self.selection.contains(&id)
    }

    pub fn selected(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.selection.iter().copied()
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
        self.anchor = None;
        self.cursor = None;
    }

    #[must_use]
    pub fn is_column_hidden(&self, col: usize) -> bool {
        self.hidden.get(col).copied().unwrap_or(false)
    }

    pub fn set_column_hidden(&mut self, col: usize, hidden: bool) {
        if self.hidden.len() <= col {
            self.hidden.resize(col + 1, false);
        }
        self.hidden[col] = hidden;
    }

    #[must_use]
    pub fn column_width_override(&self, col: usize) -> Option<f32> {
        self.widths.get(col).copied().flatten()
    }

    pub fn set_column_width(&mut self, col: usize, w: f32) {
        if self.widths.len() <= col {
            self.widths.resize(col + 1, None);
        }
        self.widths[col] = Some(w);
    }

    /// Программно запустить редактирование ячейки.
    pub fn start_editing(&mut self, node: NodeId, col: usize, initial: String) {
        self.editing = Some((node, col));
        self.edit_buf = initial;
        self.edit_focus_pending = true;
    }

    /// Прекратить редактирование, отбросив изменения.
    pub fn stop_editing(&mut self) {
        self.editing = None;
        self.edit_buf.clear();
        self.edit_focus_pending = false;
    }

    /// В режиме ли редактирования сейчас.
    #[must_use]
    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// Текущая редактируемая ячейка.
    #[must_use]
    pub fn editing_cell(&self) -> Option<(NodeId, usize)> {
        self.editing
    }
}
