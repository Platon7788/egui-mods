//! # egui-vtree
//!
//! Виртуальное дерево для egui. Модель — арена с генерационными `NodeId`,
//! плоский кэш видимых строк, перестраиваемый только на смену развёрнутости
//! или структуры. Мультиколонки живут через тот же [`ColumnDef`] из
//! `egui-vtable` — потребитель получает одинаковое поведение колонок и в
//! таблицах, и в деревьях.

mod arena;
mod state;
mod widget;

pub use arena::{Node, NodeId, TreeArena, TreeNode};
pub use state::TreeState;
pub use widget::{TreeConfig, TreeEvents, virtual_tree};

// Реэкспорт общих типов из vtable, чтобы потребителю не пришлось
// вручную выравнивать импорты.
pub use egui_vtable::{Align, CellStyle, ColumnDef, RowStyle, Selection, Sizing, TableTheme};
