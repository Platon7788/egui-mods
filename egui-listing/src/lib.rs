//! # egui-listing
//!
//! Листинг дизассемблера для egui 0.37: виртуализация на миллионы строк,
//! xref-стрелки в margin, токен-aware навигация/копирование/подсветка,
//! инлайн-редактирование комментария и rename символа, IDA-совместимые
//! хоткеи.
//!
//! Виджет **не владеет данными**: реализуйте [`ListingSource`], который
//! строит [`Line`] по индексу через [`LineBuilder`], — виджет
//! кэширует окно строк для обычного рендера. Sticky header, проверки
//! переноса и явные операции могут запрашивать строки вне viewport.
//!
//! Дизайн: `docs/LISTING-SPEC.md` в корне workspace; контракт миграции —
//! `egui-listing/docs/MIGRATION.md`.

mod accessibility;
mod addr_select;
mod annotations;
mod arrows;
pub mod builder;
pub mod bulk;
pub mod clipboard;
pub mod color;
pub mod compose;
pub mod config;
mod edit;
pub mod events;
mod input;
pub mod keymap;
#[cfg(feature = "knowledge")]
pub mod knowledge;
pub mod labels;
pub mod marks;
mod popups;
pub mod source;
mod span_rects;
pub mod state;
pub mod theme;
pub mod types;
mod widget;
pub mod xref;
pub mod xref_status;

pub use addr_select::SelectionUnresolved;
pub use widget::{ExtraMenu, listing, listing_with_menu};

pub use builder::LineBuilder;
pub use bulk::{BulkFailure, BulkKind, BulkLimits, BulkOutcome, BulkStage, BulkStatus};
pub use clipboard::{CopyRow, CopyWriter, render_copy};
pub use color::{dim_color, gap_color, token_color, token_underline};
pub use compose::{CodeText, TokenRef, TokenSpan, compose_code, format_address, format_bytes};
pub use config::{CopyFormat, ListingConfig, Selection};
pub use egui_mods_core::bookmarks::{BookmarkEntry, Bookmarks};
pub use egui_mods_core::history::{Anchor, NavigationHistory};
pub use events::{
    BookmarkChange, CommentEdit, EditInterrupted, EditInterruptionReason, ListingEvents,
    MarkChange, SymbolRename,
};
pub use keymap::KeyMap;
pub use labels::ListingLabels;
pub use marks::Marks;
pub use source::ListingSource;
pub use state::{
    CharSelection, ContextInfo, ContextTarget, Cursor, EditContext, GotoPopup, ListingState,
    SymbolHighlight, XrefPopup,
};
pub use theme::{ACCENT, ListingTheme};
pub use types::{
    AddrFormat, ArrowKind, EditableRole, Hint, HintKind, HintLine, JumpArrow, Line, LineContext,
    LineId, LineKind, LineMark, LineTag, LinkTarget, MARK_PALETTE, Mark, MarkAddress, SymbolId,
    TagKind, Token, TokenClass, VisibleLines, Xref, XrefKind, highlight_key_of,
};
pub use xref::assign_lanes;
pub use xref_status::{
    XrefAvailability, XrefReply, XrefReplyError, XrefRequestError, XrefRequestToken, XrefStatus,
};
