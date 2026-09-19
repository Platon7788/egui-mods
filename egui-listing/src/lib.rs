//! # egui-listing
//!
//! Листинг дизассемблера для egui 0.36: виртуализация на миллионы строк,
//! xref-стрелки в margin, токен-aware навигация/копирование/подсветка,
//! инлайн-редактирование комментария и rename символа, IDA-совместимые
//! хоткеи.
//!
//! Виджет **не владеет данными**: реализуйте [`ListingSource`], который
//! строит [`Line`] по индексу через [`LineBuilder`], — виджет спрашивает
//! только видимые строки.
//!
//! Дизайн: `docs/LISTING-SPEC.md`.

pub mod builder;
pub mod compose;
pub mod config;
pub mod events;
pub mod source;
pub mod theme;
pub mod types;

pub use builder::LineBuilder;
pub use compose::{CodeText, TokenRef, TokenSpan, compose_code, format_address, format_bytes};
pub use config::{CopyFormat, ListingConfig, Selection};
pub use events::{CommentEdit, ListingEvents, SymbolRename};
pub use source::ListingSource;
pub use theme::{ACCENT, ListingTheme};
pub use types::{
    AddrFormat, ArrowKind, EditableRole, JumpArrow, Line, LineKind, LineMark, LinkTarget, SymbolId,
    Token, TokenClass, Xref, XrefKind, highlight_key_of,
};
