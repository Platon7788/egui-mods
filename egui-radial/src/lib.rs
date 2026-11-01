//! Круговые и сотовые панели для egui: орбита, соты, веер, колесо.
//!
//! Крейт самостоятелен: зависит только от `egui`, `egui-mods-core` и
//! `smallvec`, о других крейтах репозитория (в том числе `egui-nav`) не знает.
//! Мост к темам — фича `radial` в `egui-theme-kit`.
//!
//! Состояние: этапы 0-1 в работе; готовы [`style::RadialStyle`] и модель
//! данных [`model`], состояние [`state::RadialState`].

mod anim;
mod geom;
pub mod model;
pub mod state;
pub mod style;

pub use model::{
    Badge, Child, Focus, Glyph, Hub, Labels, Node, NodeData, NodeKind, Radial, RadialBuffer,
    RadialId, Selection,
};
pub use state::RadialState;
pub use style::RadialStyle;
