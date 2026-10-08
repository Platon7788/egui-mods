//! # egui-dock-lite
//!
//! Лёгкий докинг панелей для egui в духе IDE (Visual Studio), собранный из
//! компонентов workspace: группы вкладок — `egui-tabs`, плавающие окна —
//! `egui-window`.
//!
//! - **Дерево** [`DockState`]: бинарные сплиты (горизонтальные и
//!   вертикальные, с долями) и листья — группы вкладок; плюс плавающие
//!   окна, каждое со своей группой.
//! - **Докинг выключен по умолчанию** ([`DockConfig::docking_enabled`]):
//!   без флага док — фиксированная раскладка (сплиты + вкладки,
//!   перестановка внутри ленты, закрытие, ресайз разделителей). Панель
//!   может запретить докинг себе ([`DockPanel::allow_docking`],
//!   [`DockPanel::allow_float`], [`DockPanel::closable`]).
//! - **Операции** (с флагом): перетащить вкладку в другую группу; сплит
//!   сбросом на «компас» группы (лево/право/верх/низ/центр) или на кнопки у
//!   краёв области — с превью места; вынос в окно (утащить мимо целей или
//!   пункт меню); возврат окна в док (перетащить окно за заголовок на цель
//!   или «вернуть в док»); закрытие; ресайз разделителей с минимальными
//!   размерами; разворот группы (двойной клик по вкладке / меню).
//! - **Раскладка** — снимок [`DockLayout`] со стабильными [`PanelId`]
//!   (фича `serde`).
//! - **Цвета** — [`DockTheme`] (мост палитры —
//!   `egui_theme_kit::widgets::dock_theme`, фича `dock`).
//!
//! ## Пример
//!
//! ```rust,ignore
//! use egui_dock_lite::{dock_area, DockConfig, DockPanel, DockState, DockTheme, DropZone};
//!
//! struct View { title: String }
//! impl egui_tabs::TabItem for View { fn title(&self) -> &str { &self.title } }
//!
//! let mut dock = DockState::new([DockPanel::new("timeline", View { title: "Timeline".into() })]);
//! let root = dock.root_group().unwrap();
//! dock.split(root, DropZone::Right, 0.3, [DockPanel::new("stats", View { title: "Stats".into() })]);
//! let config = DockConfig { docking_enabled: true, ..DockConfig::default() };
//! // …в кадре:
//! let events = dock_area(ui, "main-dock", &mut dock, &config, &DockTheme::default(), |ui, view, _ctx| {
//!     ui.label(&view.title);
//! });
//! if events.layout_changed() { /* сохранить dock.layout() */ }
//! ```

mod area;
mod config;
mod layout;
mod state;
pub mod targets;
mod theme;
mod tree;
mod types;

pub use area::dock_area;
pub use config::{DockConfig, DockLabels};
pub use layout::{DockLayout, FloatingLayout, GroupLayout, LayoutError, LayoutLimits, LayoutNode};
pub use state::DockState;
pub use theme::DockTheme;
pub use types::{
    DockEvent, DockEvents, DockPanel, DockTarget, DropZone, GroupId, PanelCtx, PanelId, SplitAxis,
};
