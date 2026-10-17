//! # egui-hex
//!
//! Hex-просмотр и правка для egui 0.37: `адрес │ данные │ текст`, цветные
//! слои (категории байтов, регионы потребителя, автодетект строк/указателей/
//! энтропии, патчи, совпадения поиска), overview-полоса всего источника,
//! инспектор данных, goto/поиск с масками и бюджетом, выделение и форматы
//! копирования, правка поверх с undo/redo, история переходов, закладки.
//!
//! Источник ([`HexSource`]) — только для чтения; правки живут в оверлее
//! ([`Patches`]), потребитель забирает их сам. Источники до 2⁶⁴ байт:
//! позиция прокрутки — точная целая строка `u64` + доля, колесо, goto и
//! клавиатура точны на всей длине; в `f64` переводится только доля
//! ползунка скроллбара (точность — пиксель трека).
//!
//! Возможность `serde` — сериализация [`HexConfig`], [`Patches`] и
//! закладок (модуль `serde_bookmarks`).
//!
//! Дизайн: `docs/superpowers/specs/2026-09-19-egui-hex-design.md` в корне workspace.

pub mod clipboard;
pub mod config;
pub(crate) mod detect;
pub mod events;
pub(crate) mod glyphs;
pub mod goto;
pub(crate) mod input;
pub mod inspector;
pub mod keymap;
/// Геометрия колонок последнего кадра: позиции ячеек, hit-test — для оверлеев
/// хоста и тестов. Стабильна в пределах кадра; меняется при смене
/// шрифта/ширины/конфига.
pub mod layout;
pub(crate) mod overview;
pub mod patches;
pub(crate) mod popups;
pub mod regions;
pub(crate) mod render;
pub(crate) mod rowmap;
pub(crate) mod scroll;
pub mod search;
#[cfg(feature = "serde")]
pub mod serde_bookmarks;
pub mod source;
pub mod state;
pub(crate) mod style;
pub mod theme;
pub mod undo;
pub mod values;
pub mod view;
pub(crate) mod widget;
pub(crate) mod window;

pub use clipboard::{
    CopyOutcome, CopyRejection, base64, format_bytes, format_bytes_masked, parse_paste,
};
pub use config::{
    AddressWidth, BytesPerRow, ColumnLabels, CopyFormat, DetectConfig, EditMode, Endian, HexConfig,
    HexLabels, OverviewMode, Radix, RegionStyle, SearchConfig, TextAlign, TextEncoding, Unit,
    cell_chars,
};
pub use detect::shannon;
pub use egui_mods_core::bookmarks::{BookmarkEntry, Bookmarks};
pub use egui_mods_core::history::{Anchor, NavigationHistory};
pub use events::{
    Column, DraftReadStatus, EditInterruptReason, HexEditDraft, HexEvents, HexTarget, Hint,
    HintKind, HintLine, InspectorEvents, InterruptedEdit,
};
pub use goto::{GotoEnv, GotoError, eval_goto};
pub use inspector::hex_inspector;
pub use keymap::{KeyMap, SLOT_KEYS};
pub use patches::{PatchRun, Patches};
pub use regions::{HexRegions, Region, RegionId, RegionKind};
pub use search::{
    MAX_SEARCH_CHUNK_BYTES, MAX_SEARCH_PATTERN_BYTES, Pattern, PatternError, SearchJob,
    SearchQuery, SearchScope, SearchState,
};
pub use smol_str::SmolStr;
pub use source::{BytesSource, HexSource};
pub use state::{FillError, GotoPopup, HexState, ScrollAlign, SearchMode, SearchPopup};
pub use theme::{ACCENT, ByteCategory, HexTheme};
pub use undo::{DEFAULT_UNDO_BYTES, Edit, EditKind, UndoStack};
pub use view::{HexView, NoView};
pub use widget::hex_view;
