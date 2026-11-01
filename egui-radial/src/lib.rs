//! Круговые и сотовые панели для egui: орбита, соты, веер, колесо.
//!
//! Крейт самостоятелен: зависит только от `egui` и `egui-mods-core`, о других
//! крейтах репозитория (в том числе `egui-nav`) не знает. Мост к темам — фича
//! `radial` в `egui-theme-kit`.
//!
//! Состояние: этапы 0-1 в работе; пока готов только [`style::RadialStyle`].

mod anim;
mod geom;
pub mod style;

pub use style::RadialStyle;
