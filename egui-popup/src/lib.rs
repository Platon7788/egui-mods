//! # egui-popup
//!
//! Всплывающие панели egui в едином скине
//! ([`egui_mods_core::overlay::OverlaySkin`]):
//!
//! - [`Popup`] — панель у якоря (прямоугольник, позиция, указатель) на
//!   `egui::Popup`: перебор сторон, ширина, заголовок с крестиком.
//!   Закрывается по Esc и крестику; клик снаружи — по включённому флагу;
//! - [`context_menu`] — контекстное меню в том же скине;
//! - [`Card`] — панель в правом верхнем углу региона на `egui::Area` с
//!   ограничением заданным прямоугольником (у `egui::Popup` такого нет);
//! - [`CardStack`] — стопка карточек друг под другом через `gap`;
//! - [`header`] — заголовок с крестиком (подпись для скринридера, состояния
//!   hover/фокус внутри прямоугольника кнопки).
//!
//! Скин красит только `Ui` панели, `Style` контекста не меняется.
//!
//! ```
//! use egui::Id;
//! use egui_mods_core::overlay::OverlaySkin;
//! use egui_popup::Card;
//!
//! # egui::__run_test_ui(|ui| {
//! let skin = OverlaySkin::from_style(ui.style());
//! Card::new(Id::unique("search"), &skin).show(ui.ctx(), |ui| {
//!     if egui_popup::header(ui, &skin, "Search", "Close", "Close (Esc)") {
//!         // закрыть
//!     }
//! });
//! # });
//! ```

mod card;
mod header;
mod popup;

pub use card::{Card, CardStack};
pub use egui::{PopupAnchor, PopupCloseBehavior, RectAlign};
pub use header::header;
pub use popup::{Popup, PopupOutput, context_menu};
