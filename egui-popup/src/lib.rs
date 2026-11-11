//! # egui-popup
//!
//! Всплывающие панели egui в едином скине
//! ([`egui_mods_core::overlay::OverlaySkin`]):
//!
//! - [`Popup`] — панель у якоря (прямоугольник, позиция, точка открытия) на
//!   `egui::Popup`: перебор сторон, ширина, заголовок с крестиком.
//!   Закрывается по Esc (один слой за нажатие) и крестику; клик снаружи — по
//!   включённому флагу; причина — [`CloseReason`];
//! - меню: [`context_menu`] (правый клик по `Response`), [`menu_at`] (у
//!   точки события), [`menu_below`] (выпадающее под кнопкой) и
//!   [`SkinPopupExt`] — скин на штатном `egui::Popup`;
//! - [`Card`] — панель в правом верхнем углу региона на `egui::Area` с
//!   ограничением заданным прямоугольником (у `egui::Popup` такого нет);
//!   [`Card::show_in`] — над слоем родителя, не выше чужих окон;
//! - [`CardStack`] — стопка карточек друг под другом через `gap`;
//! - [`header`] — заголовок с крестиком (подпись для скринридера, состояния
//!   hover/фокус внутри прямоугольника кнопки).
//!
//! Скин красит только `Ui` панели, `Style` контекста не меняется. Подсказки
//! — крейт `egui-hint`.
//!
//! ```
//! use egui::Id;
//! use egui_mods_core::overlay::OverlaySkin;
//! use egui_popup::Card;
//!
//! # egui::__run_test_ui(|ui| {
//! let skin = OverlaySkin::from_style(ui.style());
//! Card::new(Id::unique("search"), &skin).show_in(ui, |ui| {
//!     if egui_popup::header(ui, &skin, "Search", "Close", "Close (Esc)") {
//!         // закрыть
//!     }
//! });
//! # });
//! ```

mod card;
mod header;
mod menu;
mod popup;

pub use card::{Card, CardStack};
pub use egui::{PopupAnchor, PopupCloseBehavior, RectAlign, SetOpenCommand};
pub use header::header;
pub use menu::{SkinPopupExt, menu_at, menu_below};
pub use popup::{CloseReason, Popup, PopupOutput, context_menu};
