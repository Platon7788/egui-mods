//! # egui-vtable
//!
//! Виртуальная таблица для egui. Виджет — «нарисовать за кадр»: `TableRow`
//! отдаёт содержимое ячейки в переданный буфер (ноль аллокаций на строку),
//! `TableState` держит сортировку/фильтр/выделение/ширины между кадрами.
//!
//! Быстрый старт см. в `examples/demo.rs` (100 000 строк, сортировка,
//! фильтр, ресайз колонок).

mod api;
mod index;
mod layout;
mod state;
mod widget;

pub use api::{
    Align, Borders, CellKind, CellStyle, ColumnDef, RowStyle, Selection, Sizing, TableConfig,
    TableEvents, TableRow, TableTheme,
};
pub use index::IndexCache;
pub use state::TableState;
pub use widget::virtual_table;
