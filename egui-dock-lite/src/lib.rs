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
//!   (фича `serde`); восстановление с явными ошибками и бюджетом —
//!   [`DockState::try_from_layout_with`] / [`DockState::try_apply_layout_with`].
//! - **Свои пункты меню вкладки** — [`DockViewer`] и [`dock_area_with`].
//! - **Клавиатура** — лента с клавиатурным фокусом (Tab) сама обрабатывает
//!   свои клавиши, фокус дока следует за ней.
//! - **Цвета** — [`DockTheme`] (мост палитры —
//!   `egui_theme_kit::widgets::dock_theme`, фича `dock`).
//!
//! ## Пример
//!
//! ```rust,no_run
//! use egui_dock_lite::{dock_area, DockConfig, DockPanel, DockState, DockTheme, DropZone};
//!
//! struct View { title: String }
//! impl egui_tabs::TabItem for View { fn title(&self) -> &str { &self.title } }
//!
//! let mut dock = DockState::new([DockPanel::new("timeline", View { title: "Timeline".into() })]);
//! let root = dock.root_group().unwrap();
//! dock.split(root, DropZone::Right, 0.3, [DockPanel::new("stats", View { title: "Stats".into() })]).unwrap();
//! let config = DockConfig { docking_enabled: true, ..DockConfig::default() };
//! // …в кадре:
//! # fn frame(ui: &mut egui::Ui, dock: &mut DockState<View>, config: &DockConfig) {
//! let events = dock_area(ui, "main-dock", dock, config, &DockTheme::default(), |ui, view, _ctx| {
//!     ui.label(&view.title);
//! });
//! if events.layout_changed() { /* сохранить dock.layout() */ }
//! # }
//! # let _ = frame;
//! ```
//!
//! Со своими пунктами контекстного меню вкладки:
//!
//! ```rust,no_run
//! use egui_dock_lite::{dock_area_with, DockConfig, DockState, DockTheme, DockViewer, PanelCtx, TabMenuAction};
//! # struct View { title: String }
//! # impl egui_tabs::TabItem for View { fn title(&self) -> &str { &self.title } }
//!
//! struct Viewer;
//! impl DockViewer<View> for Viewer {
//!     fn ui(&mut self, ui: &mut egui::Ui, view: &mut View, _ctx: &PanelCtx) {
//!         ui.label(&view.title);
//!     }
//!     fn context_menu(&mut self, ui: &mut egui::Ui, view: &mut View, _ctx: &PanelCtx)
//!         -> Option<TabMenuAction>
//!     {
//!         if ui.button("Сбросить").clicked() {
//!             view.title.clear();
//!             ui.close();
//!         }
//!         None
//!     }
//! }
//! # fn frame(ui: &mut egui::Ui, dock: &mut DockState<View>, config: &DockConfig) {
//! let events = dock_area_with(ui, "main-dock", dock, config, &DockTheme::default(), &mut Viewer);
//! # let _ = events;
//! # }
//! # let _ = frame;
//! ```

/// README как doctest: каждый его пример обязан компилироваться.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

mod area;
mod config;
mod layout;
mod state;
pub mod targets;
mod theme;
mod tree;
mod types;
mod viewer;

pub use area::{dock_area, dock_area_with};
pub use config::{DockConfig, DockLabels};
pub use layout::{
    DockLayout, FloatingLayout, GroupLayout, LayoutError, LayoutLimits, LayoutNode, RestoreError,
};
pub use state::DockState;
pub use theme::DockTheme;
pub use types::{
    DockEvent, DockEvents, DockPanel, DockTarget, DropZone, GroupId, PanelCtx, PanelId, SplitAxis,
};
pub use viewer::{DockViewer, TabMenuAction};
