//! # egui-mods-core
//!
//! Общий фундамент для крейтов `egui-vtable`, `egui-vtree`, `egui-hex` и др.
//!
//! Здесь живёт только то, что реально повторяется у нескольких потребителей:
//! расчёт видимого диапазона строк по единому шагу, модель выделения строк
//! (None / Single / Multi с якорем), TSV-экспорт и мелкие геометрические
//! утилиты. Каждый элемент вынесен сюда после того, как оказалось нужен как
//! минимум в двух крейтах — «выделять по мере повторения, не раньше».

pub mod bookmarks;
pub mod clipper;
pub mod glyphs;
pub mod history;
pub mod retention;
pub mod ring;
pub mod selection;
pub mod tsv;

pub use bookmarks::{BookmarkEntry, Bookmarks};
pub use clipper::visible_rows;
pub use glyphs::atlas_probe;
pub use history::{Anchor, NavigationHistory};
pub use retention::{
    BucketedFifo, Custom, EvictionPolicy, EvictionReport, FifoOldest, RetentionBuffer,
};
pub use ring::{MAX_RING_CAPACITY, RingBuffer};
pub use selection::{MultiSelection, Selection};
