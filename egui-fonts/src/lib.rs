//! Менеджер шрифтов для egui 0.37.
//!
//! Бинарник содержит только шрифты, чьи cargo-фичи включены явно
//! (`default = []`: без фич — ни одного байта шрифта). Приложение описывает
//! набор [`FontSet`] и ставит его одним вызовом [`install`]:
//!
//! * основной шрифт интерфейса и моноширинный — первыми в `Proportional` и
//!   `Monospace` (`FontInsert`, `Highest`);
//! * письменности, CJK, символы и emoji — запасные: egui разбирает файл только
//!   при первом символе, которого нет в предыдущих гранях (`FontProvider`);
//! * жирное/средний вес/курсив и заголовок — именованные семейства
//!   ([`ui_family`], [`mono_family`], [`heading_family`]);
//! * системный источник (`system-fonts`), значки `egui-icons` (`icons`),
//!   файлы и байты приложения ([`FontSource`]) — без вложения в бинарник.
//!
//! Перечисления [`UiFont`], [`MonoFont`], [`Script`], [`Cjk`], [`Symbols`],
//! [`Emoji`] содержат только варианты включённых фич: выбор не подключённого
//! шрифта — ошибка компиляции.
//!
//! ```
//! use egui_fonts::{FontSet, install};
//!
//! let ctx = egui::Context::default();
//! // Без шрифтовых фич набор пуст, но install всё равно корректен.
//! let report = install(&ctx, &FontSet::new()).unwrap();
//! assert_eq!(report.embedded_bytes, 0);
//! // Повтор того же набора — быстрый путь без выделений памяти.
//! assert!(install(&ctx, &FontSet::new()).unwrap().already_installed);
//! ```
//!
//! Заменить `FontDefinitions` контекста, не потеряв основные шрифты набора, —
//! [`set_fonts`] (вместо пары `Context::set_fonts` + `install`).

#![warn(missing_docs)]

#[cfg(feature = "bidi")]
pub mod bidi;
mod catalog;
mod error;
mod install;
mod set;
mod sharpness;
mod source;
mod tweak;

pub use catalog::{
    Cjk, Emoji, FontFile, FontInfo, Kind, MonoFont, Script, Style, Symbols, UiFont, catalog,
    catalog_total_bytes, lookup,
};
pub use error::FontError;
pub use install::{InstallReport, heading_family, install, mono_family, set_fonts, ui_family};
pub use set::{FontSet, Role};
pub use sharpness::Sharpness;
pub use source::FontSource;
pub use tweak::{Tweak, start_for as start_tweak};
