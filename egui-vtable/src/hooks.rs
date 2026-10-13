//! Общие кирпичи трейтов строк/узлов: `TableRow`/`TableRowCtx` (таблица) и
//! `TreeNode`/`TreeNodeCtx` (дерево) зеркалят друг друга ~20 хуков
//! отображения/правки/перетаскивания.
//!
//! Общий supertrait (`CellSource`) здесь невозможен без поломки потребителей:
//! все они пишут `impl TableRow for X { fn cell(..) {..} }`, а метод
//! supertrait'а нельзя определить в `impl` подтрейта (E0407). Поэтому
//! трейты остаются раздельными, а общая логика вынесена в
//! [`directed`] и `forward_unit_ctx_hooks!`: тела «по умолчанию» и
//! пересылка `TableRow -> TableRowCtx<()>` / `TreeNode -> TreeNodeCtx<()>`
//! существуют в одном экземпляре, а не в двух расходящихся.
//!
//! Модуль скрыт из документации: это внутренний слой пары
//! `egui-vtable` / `egui-vtree`.

use std::cmp::Ordering;

/// Направленное сравнение: порядок `o` как есть при `asc`, иначе развёрнутый.
/// Тело по умолчанию всех четырёх `compare_dir`.
#[must_use]
pub fn directed(o: Ordering, asc: bool) -> Ordering {
    if asc { o } else { o.reverse() }
}

/// Пересылка общих хуков безконтекстного трейта (`$tr`: `TableRow` /
/// `TreeNode`) в одноимённые методы контекстного трейта с `ctx = ()`.
/// Вызывается внутри `impl<T: $tr> …Ctx<()> for T { … }`; `$key` — тип
/// идентификатора строки в `DropHover` (`usize` у таблицы, `NodeId` у
/// дерева). Методы, которых нет у второго трейта (`accepts_children`),
/// дописываются рядом с вызовом.
#[doc(hidden)]
#[macro_export]
macro_rules! forward_unit_ctx_hooks {
    ($tr:path, $key:ty) => {
        fn cell(&self, _ctx: &(), col: usize, out: &mut String) {
            <Self as $tr>::cell(self, col, out);
        }
        fn cell_display(
            &self,
            _ctx: &(),
            col: usize,
            layout: &$crate::CellTextLayout<'_>,
            out: &mut String,
        ) {
            <Self as $tr>::cell_display(self, col, layout, out);
        }
        fn cell_display_spans(
            &self,
            _ctx: &(),
            col: usize,
            layout: &$crate::CellTextLayout<'_>,
            out: &mut Vec<$crate::CellTextSpan>,
        ) {
            <Self as $tr>::cell_display_spans(self, col, layout, out);
        }
        fn has_hover_ui(&self, _ctx: &(), col: usize) -> bool {
            <Self as $tr>::has_hover_ui(self, col)
        }
        fn hover_ui(&self, _ctx: &(), col: usize, ui: &mut ::egui::Ui) {
            <Self as $tr>::hover_ui(self, col, ui);
        }
        fn cell_spans(&self, _ctx: &(), col: usize, out: &mut Vec<$crate::CellTextSpan>) {
            <Self as $tr>::cell_spans(self, col, out);
        }
        fn row_style(&self, _ctx: &()) -> Option<$crate::RowStyle> {
            <Self as $tr>::row_style(self)
        }
        fn cell_style(&self, _ctx: &(), col: usize) -> Option<$crate::CellStyle> {
            <Self as $tr>::cell_style(self, col)
        }
        fn cell_kind(&self, _ctx: &(), col: usize) -> $crate::CellKind {
            <Self as $tr>::cell_kind(self, col)
        }
        fn cell_editable(&self, _ctx: &(), col: usize) -> bool {
            <Self as $tr>::cell_editable(self, col)
        }
        fn compare(&self, _ctx: &(), other: &Self, col: usize) -> ::std::cmp::Ordering {
            <Self as $tr>::compare(self, other, col)
        }
        fn compare_dir(
            &self,
            _ctx: &(),
            other: &Self,
            col: usize,
            asc: bool,
        ) -> ::std::cmp::Ordering {
            <Self as $tr>::compare_dir(self, other, col, asc)
        }
        fn matches(&self, _ctx: &(), needle: &str) -> bool {
            <Self as $tr>::matches(self, needle)
        }
        fn key(&self, _ctx: &()) -> Option<u64> {
            <Self as $tr>::key(self)
        }
        fn hover_text(&self, _ctx: &(), col: usize) -> Option<String> {
            <Self as $tr>::hover_text(self, col)
        }
        fn cell_texture(&self, _ctx: &(), col: usize) -> Option<::egui::TextureId> {
            <Self as $tr>::cell_texture(self, col)
        }
        fn draggable(&self, _ctx: &()) -> bool {
            <Self as $tr>::draggable(self)
        }
        fn accepts_drop(
            &self,
            _ctx: &(),
            payload: &$crate::RowDragPayload,
            pos: $crate::DropPosition,
        ) -> bool {
            <Self as $tr>::accepts_drop(self, payload, pos)
        }
        fn accepts_drop_empty(_ctx: &(), payload: &$crate::RowDragPayload) -> bool {
            <Self as $tr>::accepts_drop_empty(payload)
        }
        fn drag_label(
            _ctx: &(),
            payload: &$crate::RowDragPayload,
            hover: $crate::DropHover<'_, Self, $key>,
        ) -> Option<String> {
            <Self as $tr>::drag_label(payload, hover)
        }
    };
}
