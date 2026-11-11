//! # egui-hint
//!
//! Подсказки egui в едином скине
//! ([`egui_mods_core::overlay::OverlaySkin`]) поверх `egui::Tooltip`:
//!
//! - [`Hint`] — содержимое как данные и переиспользуемый буфер: строки
//!   `Title`/`Text`/`Dim`/`Warning`/`Kbd` ([`HintKind`]), шрифт
//!   ([`HintFont`]), префикс предупреждений;
//! - [`HintCache`] — кэш содержимого по ключу (владелец — вызывающий);
//! - [`HintExt`] — `response.hint(&skin, &hint)`, `hint_text`, `hint_ui`:
//!   цепочечная подсказка по наведению на виджет со штатной задержкой egui
//!   (`ui.button("Save").hint(..).clicked()`);
//! - [`HintAt`] — ручной показ у указателя или прямоугольника, когда
//!   «наведено» определяет не виджет, а, например, ячейка;
//! - [`HoverDelay`] — задержка наведения по ключу для [`HintAt`] (с «grace
//!   time» egui, одна отложенная перерисовка);
//! - [`HintOptions`] — ширина (наружная или текста), подавление при зажатой
//!   кнопке, интерактивность, включённый/выключенный виджет ([`HintWhen`]),
//!   размеры.
//!
//! Скин красит только `Ui` подсказки, `Style` контекста не меняется. Открытая
//! подсказка в простое не просит перерисовок.
//!
//! ```
//! use egui_hint::{Hint, HintExt};
//! use egui_mods_core::overlay::OverlaySkin;
//!
//! # egui::__run_test_ui(|ui| {
//! let skin = OverlaySkin::from_style(ui.style());
//! let run = ui.button("Run").hint(&skin, Hint::new().title("Run").kbd("F5"));
//! if run.clicked() {
//!     // запуск
//! }
//! # });
//! ```

mod hint;
mod hover;
mod show;

pub use hint::{Hint, HintCache, HintFont, HintKind, HintLine};
pub use hover::HoverDelay;
pub use show::{HintAt, HintExt, HintOptions, HintWhen};
