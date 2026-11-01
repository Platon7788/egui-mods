//! # egui-nav
//!
//! Панель навигации для egui: `Sidebar`, `Rail`, `Switcher` на одной модели
//! данных. Центры значков лежат на одной вертикали в любом режиме и на любой
//! глубине вложенности (модуль `axis`).
//!
//! Простой стоит 0 кадров: перерисовку просят только штатные `animate_*`,
//! пока значение движется.

#![deny(unsafe_code)]

mod axis;
mod common;
mod keys;
mod model;
mod rail;
mod reorder;
mod rows;
mod sidebar;
mod state;
mod style;
mod switcher;

pub use common::NavOutput;
pub use common::header::Header;
pub use model::{Badge, BadgeKind, FlatItem, Glyph, Group, Item, Nav, NavId};
pub use rail::Rail;
pub use reorder::{DropPosition, Reorder};
pub use sidebar::Sidebar;
pub use state::{NavMode, NavState};
pub use style::{NavStyle, Side};
pub use switcher::Switcher;
