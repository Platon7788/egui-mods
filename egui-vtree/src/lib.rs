//! # egui-vtree
//!
//! Виртуальное дерево для egui. Модель — арена с генерационными `NodeId`,
//! плоский кэш видимых строк, перестраиваемый только на смену структуры,
//! раскрытия, фильтра или сортировки. Мультиколонки живут через тот же
//! [`ColumnDef`] из `egui-vtable`, а заголовок, ячейки, редактор, сетка и
//! скроллбар рисуются общим кодом `egui_vtable::paint` — потребитель
//! получает одинаковое поведение и в таблицах, и в деревьях.

mod arena;
mod state;
mod widget;

pub use arena::{Node, NodeId, TreeArena, TreeNode, TreeNodeCtx};
pub use state::TreeState;
pub use widget::{
    SCROLLBAR_W, TreeConfig, TreeEvents, dragged_nodes, virtual_tree, virtual_tree_with,
};

// Реэкспорт общих типов из vtable, чтобы потребителю не пришлось
// вручную выравнивать импорты. `CellKind`/`Dir` нужны для реализации
// `TreeNode::cell_kind`, `Borders` — для `TreeConfig::borders`.
pub use egui_vtable::{
    Align, Borders, CellKind, CellStyle, ColumnDef, Dir, DragItems, DropHover, DropPosition,
    DropPositions, RowDragPayload, RowStyle, Selection, Sizing, TableTheme,
};
