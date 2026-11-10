//! # egui-hint
//!
//! Подсказки egui в едином скине
//! ([`egui_mods_core::overlay::OverlaySkin`]) поверх `egui::Tooltip`:
//!
//! - [`Hint`] — содержимое как данные: строки `Title`/`Text`/`Dim`/
//!   `Warning`/`Kbd` ([`HintKind`]), флаг моноширинности;
//! - [`HintCache`] — кэш содержимого по ключу (владелец — вызывающий);
//! - [`HintExt`] — `response.hint(&skin, &hint)` и `response.hint_with(..)`:
//!   подсказка по наведению на виджет со штатной задержкой egui;
//! - [`HintAt`] — ручной показ у указателя или прямоугольника, когда
//!   «наведено» определяет не виджет, а, например, ячейка;
//! - [`HintOptions`] — ширина, подавление при зажатой кнопке,
//!   интерактивность, размеры.
//!
//! Скин красит только `Ui` подсказки, `Style` контекста не меняется. Своих
//! таймеров и `request_repaint*` нет: открытая подсказка в простое не просит
//! перерисовок.
//!
//! ```
//! use egui_hint::{Hint, HintExt};
//! use egui_mods_core::overlay::OverlaySkin;
//!
//! # egui::__run_test_ui(|ui| {
//! let skin = OverlaySkin::from_style(ui.style());
//! ui.button("Run").hint(&skin, &Hint::new().title("Run").kbd("F5"));
//! # });
//! ```

mod hint;
mod show;

pub use hint::{Hint, HintCache, HintKind, HintLine};
pub use show::{HintAt, HintExt, HintOptions};
