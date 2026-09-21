//! # egui-tabs
//!
//! Полноценный tab control для egui, вдохновлённый DevExpress XtraTabControl
//! и tab-strip'ами IDE: `TabItem`-трейт на пользовательском типе, авто-id,
//! drag-reorder, overflow-выпадашка, бейджи, индикаторы состояния (dirty /
//! warning / error), опциональное подтверждение закрытия через
//! `egui-modal`, per-tab tooltip и pinned-tabs.
//!
//! Виджет отрисовывает **только tab strip** — контент активной вкладки
//! рендерит потребитель (external content). Это упрощает лейаут и делает
//! компонент нейтральным к layout-стратегиям.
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
//!     if let Some(TabAction::Closed(id)) = tabs.render(ui) {
//!         let _ = id;
//!     }
//! });
//! ```

mod geom;
mod theme;
mod types;
mod widget;

pub use geom::{point_in_trapezoid, trapezoid_perimeter};
pub use theme::TabTheme;
pub use types::{
    Badge, CloseGlyph, GradientStyle, TabAction, TabControlConfig, TabId, TabItem, TabStatus,
};
pub use widget::TabControl;
