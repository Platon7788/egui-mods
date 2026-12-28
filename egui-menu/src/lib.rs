//! # egui-menu
//!
//! Меню для egui поверх штатных `egui::Popup` / `SubMenuButton`: egui уже
//! умеет выпадающие меню, подменю, стрелки внутри меню и AccessKit — здесь
//! то, чего в нём нет.
//!
//! - **Данные вместо колбэков.** Меню — дерево [`Menu`] / [`Entry`] /
//!   [`Item`] с действием `A` в каждом пункте; [`MenuBar::show`] возвращает
//!   выбранное действие.
//! - **Переполнение.** Меню, не влезающие в полосу, уходят в «…»; когда не
//!   влезает ни одно — в гамбургер ([`fit`], проверена перебором).
//! - **Клавиатура как у нативных меню Windows.** Касание Alt (и F10) активирует
//!   полосу, Left/Right переходят между меню, Esc возвращает фокус туда, где он
//!   был.
//! - **Сочетания клавиш** работают независимо от того, видим ли пункт
//!   ([`consume_shortcuts`]).
//!
//! - **Пункты с состоянием и видом** — всё по желанию: [`Item::checked`] /
//!   [`Item::radio`], [`Item::icon`], [`Item::badge`], [`Item::hint`] (и у
//!   выключенного пункта), своя подпись клавиши.
//! - **Скин оверлеев** для выпадающих меню — [`MenuBar::skin`].
//!
//! Крейт ничего не знает об окне и хосте: полосу кладут в любой `Ui` — в том
//! числе в заголовок `egui_host::chrome::title_bar_with`.
//!
//! Простой стоит 0 кадров: перерисовку просят только штатная плавная смена
//! цвета (`animate_bool_with_time`) и сам egui при вводе.

#![deny(unsafe_code)]

mod alt;
mod bar;
mod fit;
mod item;
mod model;
mod shortcut;
mod style;

pub use alt::AltTracker;
pub use bar::{MenuBar, MenuOutput};
pub use fit::{Fit, Overflow, fit};
pub use model::{Badge, BadgeKind, Entry, Item, Mark, Menu};
pub use shortcut::consume_shortcuts;
pub use style::MenuStyle;
