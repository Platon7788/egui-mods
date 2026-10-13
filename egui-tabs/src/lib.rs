//! # egui-tabs
//!
//! Полноценный tab control для egui, вдохновлённый DevExpress XtraTabControl
//! и tab-strip'ами IDE: `TabItem`-трейт на пользовательском типе, авто-id,
//! drag-reorder, overflow-выпадашка, бейджи, индикаторы состояния (dirty /
//! warning / error), опциональное подтверждение закрытия через
//! `egui-modal`, per-tab tooltip, pinned-tabs, клавиатура (MRU) и AccessKit.
//!
//! По умолчанию виджет отрисовывает **только tab strip** — контент активной
//! вкладки рендерит потребитель (external content). Тело вкладки и
//! hover-превью — опционально, через [`TabControl::show_with_content`].
//!
//! ## Быстрый пример
//!
//! ```rust,ignore
//! use egui_tabs::{TabControl, TabItem, TabAction};
//! struct MyTab { name: String }
//! impl TabItem for MyTab { fn title(&self) -> &str { &self.name } }
//!
//! let mut tabs: TabControl<MyTab> = TabControl::new("main");
//! tabs.add(MyTab { name: "Файл 1".into() });
//! tabs.add(MyTab { name: "Файл 2".into() });
//! // …в render loop:
//! egui::CentralPanel::default().show(ui, |ui| {
//!     let resp = tabs.show(ui);
//!     for action in resp.actions() {
//!         if let TabAction::Closed(id) = action { let _ = id; }
//!     }
//! });
//! ```

mod geom;
mod layout;
mod paint;
mod preview;
mod response;
mod theme;
mod types;
mod widget;

pub use geom::{point_in_trapezoid, trapezoid_perimeter, trapezoid_perimeter_into};
pub use preview::{ContentCtx, PREVIEW_TAG, PreviewConfig, PreviewMode};
pub use response::TabResponse;
pub use theme::TabTheme;
pub use types::{
    AccentLine, Badge, CloseActivation, CloseGlyph, GradientStyle, TabAction, TabControlConfig,
    TabFill, TabId, TabItem, TabMenuInfo, TabStatus, TabStyle,
};
pub use widget::TabControl;
