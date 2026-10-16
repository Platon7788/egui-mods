//! # egui-vtree
//!
//! Виртуальное дерево для egui. Модель — арена с генерационными `NodeId`,
//! плоский кэш видимых строк, который перестраивается только при смене ключа
//! `(экземпляр арены, версия структуры и раскрытия, фильтр, маска узлов,
//! сортировка, сворачивания в фильтре)`; версия данных узлов входит в ключ
//! только при активном фильтре или внутренней сортировке, поэтому правка
//! ячейки без них вид не пересобирает. Мультиколонки живут через тот же
//! [`ColumnDef`] из `egui-vtable`, а заголовок, ячейки, редактор, сетка и
//! скроллбар рисуются общим кодом `egui_vtable::paint` — потребитель
//! получает одинаковое поведение и в таблицах, и в деревьях.

mod arena;
mod copy;
mod editor;
mod flags;
mod navigation;
mod node_set;
mod prepared;
mod retention;
mod state;
mod widget;

#[cfg(test)]
mod perf_1m;

#[cfg(test)]
mod flat_incremental_tests;

#[cfg(test)]
mod selection_tests;

pub use arena::{Descendants, Node, NodeId, TreeArena, TreeNode, TreeNodeCtx};
pub use copy::TreeCopyFormat;
pub use prepared::{FlatRequest, PrepareFlatError, PreparedFlat, PreparedTree, RetiredFlat};
pub use retention::{
    TreeAdmission, TreeAdmissionError, TreeBatchAdmission, TreeBatchAdmissionError, TreeRetention,
    TreeRetentionError, TreeRetentionPreview, TreeRetentionReport, TreeSubtree,
};
pub use state::{PreorderItem, TreeExportStamp, TreeExportView, TreeState, ViewRow};
pub use widget::{
    SCROLLBAR_W, TreeConfig, TreeEvents, dragged_nodes, virtual_tree, virtual_tree_with,
};

// Реэкспорт общих типов из vtable, чтобы потребителю не пришлось
// вручную выравнивать импорты. `CellKind`/`Dir` нужны для реализации
// `TreeNode::cell_kind`, `Borders` — для `TreeConfig::borders`.
pub use egui_vtable::{
    Align, Borders, CellEditInterrupted, CellEditInterruptionReason, CellKind, CellStyle,
    CellTextLayout, CellTextSpan, ColumnDef, CopyColumns, CopyLimitKind, CopyLimits, CopyOverflow,
    CopyRejection, CopyTruncated, Dir, DragItems, DropHover, DropPosition, DropPositions,
    MeterColors, MeterValue, RowDragPayload, RowIndices, RowStyle, Selection, Sizing, TableTheme,
};
// Поле фильтра — общее с таблицей (живёт в `egui-mods-core`).
pub use egui_vtable::{AccessLabels, FilterBarLabels, FilterBarOptions, FilterCount, filter_bar};
