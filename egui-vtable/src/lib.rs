//! # egui-vtable
//!
//! Виртуальная таблица для egui. Виджет — «нарисовать за кадр»: `TableRow`
//! отдаёт содержимое ячейки в переиспользуемый буфер; layout может аллоцировать,
//! `TableState` держит сортировку/фильтр/выделение/ширины между кадрами.
//!
//! Быстрый старт см. в `examples/demo.rs` (100 000 строк, сортировка,
//! фильтр, ресайз колонок).

mod api;
mod cell;
mod cell_paint;
pub mod clipboard;
mod column_state;
pub mod dnd;
mod editor;
#[doc(hidden)]
pub mod frame;
mod header_paint;
#[doc(hidden)]
pub mod hooks;
mod index;
pub mod layout;
mod navigation;
pub mod paint;
mod pointer_gesture;
#[cfg(test)]
mod row_metadata_tests;
mod source;
mod state;
mod stream_queue;
mod streaming;
mod widget;

pub use api::{
    AccessLabels, Align, Borders, CellKind, CellStyle, ColumnDef, Dir, RowStyle, Selection, Sizing,
    TableConfig, TableEvents, TableRow, TableRowCtx, TableTheme,
};
pub use cell::{
    CellEditInterrupted, CellEditInterruptionReason, CellTextLayout, CellTextSpan, CopyColumns,
    CopyLimitKind, CopyLimits, CopyOverflow, CopyRejection, CopyTruncated, MeterColors, MeterState,
    MeterValue,
};
#[doc(hidden)]
pub use column_state::ColumnState;
pub use dnd::{DragItems, DropHover, DropPosition, DropPositions, RowDragPayload, RowRanges};
pub use layout::{CELL_PAD_X, SORT_ARROW_W};
pub use paint::{
    HEADER_PAD_X, ICON_GAP, SCROLLBAR_W, arrow_center, arrow_size, blend, cell_icon_size,
    checkbox_center, contrast_ink, draw_arrow, draw_checkbox, draw_icon_texture,
    draw_leading_texture,
};
pub use source::{
    FifoWindow, TableSource, virtual_table, virtual_table_source, virtual_table_source_with,
    virtual_table_with,
};
pub use state::{ExportStamp, ExportView, TableState};
// Поле фильтра — общее для таблицы и дерева (живёт в `egui-mods-core`).
pub use egui_mods_core::filter_bar::{FilterBarLabels, FilterBarOptions, FilterCount, filter_bar};
pub use stream_queue::{StreamDrainError, StreamQueue, StreamSendError};
pub use streaming::{StreamBatch, StreamRefusal, StreamSource};

mod source_sync;
pub use source_sync::{SourceResetReason, SourceSync};
