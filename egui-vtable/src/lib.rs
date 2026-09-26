//! # egui-vtable
//!
//! Виртуальная таблица для egui. Виджет — «нарисовать за кадр»: `TableRow`
//! отдаёт содержимое ячейки в переданный буфер (ноль аллокаций на строку),
//! `TableState` держит сортировку/фильтр/выделение/ширины между кадрами.
//!
//! Быстрый старт см. в `examples/demo.rs` (100 000 строк, сортировка,
//! фильтр, ресайз колонок).

mod api;
pub mod dnd;
mod index;
pub mod layout;
pub mod paint;
mod state;
mod widget;

pub use api::{
    Align, Borders, CellKind, CellStyle, ColumnDef, Dir, RowStyle, Selection, Sizing, TableConfig,
    TableEvents, TableRow, TableRowCtx, TableTheme,
};
pub use dnd::{DragItems, DropHover, DropPosition, DropPositions, RowDragPayload};
pub use index::IndexCache;
pub use layout::{CELL_PAD_X, SORT_ARROW_W};
pub use paint::{
    HEADER_PAD_X, ICON_GAP, SCROLLBAR_W, arrow_center, arrow_size, blend, cell_icon_size,
    checkbox_center, contrast_ink, draw_arrow, draw_checkbox, draw_icon_texture,
    draw_leading_texture,
};
pub use state::TableState;
pub use widget::{virtual_table, virtual_table_with};
