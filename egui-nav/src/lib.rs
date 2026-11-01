//! # egui-nav
//!
//! Панель навигации для egui: `Sidebar`, `Rail`, `Switcher` на одной модели
//! данных. Центры значков лежат на одной вертикали в любом режиме и на любой
//! глубине вложенности (модуль `axis`).
//!
//! Простой стоит 0 кадров: перерисовку просят только штатные `animate_*`,
//! пока значение движется.

#![deny(unsafe_code)]

// Геометрия пока не используется видами (они появятся на следующих задачах).
#[allow(dead_code)]
mod axis;
mod keys;
mod model;
mod rows;
mod state;
mod style;

pub use model::{Badge, BadgeKind, FlatItem, Glyph, Group, Item, Nav, NavId};
pub use state::{NavMode, NavState};
pub use style::{NavStyle, Side};
