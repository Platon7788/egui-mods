//! # egui-hex
//!
//! Hex-просмотр и правка для egui 0.36: `адрес │ данные │ текст`, цветные
//! слои (категории байтов, регионы потребителя, автодетект строк/указателей/
//! энтропии, патчи, совпадения поиска), overview-полоса всего источника,
//! инспектор данных, goto/поиск с масками и бюджетом, выделение и форматы
//! копирования, правка поверх с undo/redo, история переходов, закладки.
//!
//! Источник ([`HexSource`]) — только для чтения; правки живут в оверлее
//! ([`Patches`]), потребитель забирает их сам. Источники до 2⁶⁴ байт —
//! прокрутка в строках `f64`, точность не теряется.
//!
//! Дизайн: `docs/superpowers/specs/2026-09-19-egui-hex-design.md`.

pub mod patches;
pub mod regions;
pub mod source;
pub mod undo;

pub use patches::{PatchRun, Patches};
pub use regions::{HexRegions, Region, RegionId, RegionKind};
pub use source::{BytesSource, HexSource};
pub use undo::{Edit, EditKind, UndoStack};
