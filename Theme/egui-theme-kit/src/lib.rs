//! # egui-theme-kit
//!
//! Собирает темы воедино: реестр паков для рантайма, мосты из палитры в темы
//! виджетов (`egui-hex`, `egui-listing`, `egui-graph`, `egui-vtable`,
//! `egui-tabs`) и опциональный безрамочный chrome.
//!
//! Зачем отдельный крейт: ядро [`egui_theme`] не может зависеть от паков
//! (получился бы цикл), а виджетные крейты намеренно ничего не знают про
//! темы — их `*Theme` заполняет потребитель. Kit — единственное место, где
//! эти три мира встречаются, и всё в нём включается фичами:
//!
//! ```toml
//! # только палитры, без мостов:
//! egui-theme-kit = { path = "...", default-features = false, features = ["packs"] }
//! # всё сразу:
//! egui-theme-kit = { path = "...", features = ["widgets", "chrome"] }
//! ```
//!
//! ```no_run
//! # fn demo(ctx: &egui::Context) {
//! let pack = egui_theme_kit::by_id("night-rider").unwrap_or_else(egui_theme_kit::default_pack);
//! pack.apply(ctx); // egui::Visuals из палитры
//! # }
//! ```
//!
//! **Chrome отдельный по замыслу.** Тема — это данные (цвета и метрики),
//! безрамочное окно — поведение и платформа. Кому нужны только цвета, не
//! должен тянуть реализацию окна, поэтому [`chrome`] — опциональная фича, а
//! не обязательный слой.

pub use egui_theme::{Rgba8, ThemePack, ThemePalette, apply, visuals};

#[cfg(feature = "canvas")]
pub use egui_theme::Canvas;

#[cfg(feature = "chrome")]
pub mod chrome;

pub mod widgets;

/// Все паки, собранные в сборке (порядок стабилен: тёмные, затем светлые).
#[must_use]
pub fn packs() -> &'static [&'static ThemePack] {
    PACKS
}

/// Пак по идентификатору из настроек.
#[must_use]
pub fn by_id(id: &str) -> Option<&'static ThemePack> {
    PACKS.iter().copied().find(|p| p.id == id)
}

/// Пак по умолчанию — первый доступный.
///
/// # Panics
/// Если крейт собран без единой фичи-пака (`default-features = false` и ни
/// одного `night-rider`/`dark-outlet`/`day-rider`).
#[must_use]
pub fn default_pack() -> &'static ThemePack {
    PACKS
        .first()
        .copied()
        .expect("egui-theme-kit собран без единого пака: включите фичу `packs`")
}

/// Первый тёмный / светлый пак — для следования системной теме.
#[must_use]
pub fn first_dark() -> Option<&'static ThemePack> {
    PACKS.iter().copied().find(|p| p.palette.is_dark)
}

#[must_use]
pub fn first_light() -> Option<&'static ThemePack> {
    PACKS.iter().copied().find(|p| !p.palette.is_dark)
}

/// Пак под системное предпочтение egui.
#[must_use]
pub fn for_theme(theme: egui::Theme) -> Option<&'static ThemePack> {
    match theme {
        egui::Theme::Dark => first_dark().or_else(first_light),
        egui::Theme::Light => first_light().or_else(first_dark),
    }
}

/// Список собран на этапе компиляции из включённых фич.
static PACKS: &[&ThemePack] = &[
    #[cfg(feature = "night-rider")]
    &egui_theme_night_rider::PACK,
    #[cfg(feature = "dark-outlet")]
    &egui_theme_dark_outlet::PACK,
    #[cfg(feature = "day-rider")]
    &egui_theme_day_rider::PACK,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_is_addressable_by_id() {
        assert!(!packs().is_empty());
        for p in packs() {
            assert_eq!(by_id(p.id).map(|q| q.id), Some(p.id));
            assert!(!p.name.is_empty());
        }
        assert!(by_id("нет такого").is_none());
        assert_eq!(default_pack().id, packs()[0].id);
    }

    #[cfg(all(feature = "night-rider", feature = "day-rider"))]
    #[test]
    fn dark_and_light_are_distinguished() {
        let d = first_dark().expect("есть тёмный");
        let l = first_light().expect("есть светлый");
        assert!(d.palette.is_dark && !l.palette.is_dark);
        assert_eq!(for_theme(egui::Theme::Dark).map(|p| p.id), Some(d.id));
        assert_eq!(for_theme(egui::Theme::Light).map(|p| p.id), Some(l.id));
        assert!(d.visuals().dark_mode);
        assert!(!l.visuals().dark_mode);
    }

    #[test]
    fn ids_are_unique_and_kebab_case() {
        let mut ids: Vec<&str> = packs().iter().map(|p| p.id).collect();
        ids.sort_unstable();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n, "дубликаты id");
        for id in ids {
            assert!(
                id.chars().all(|c| c.is_ascii_lowercase() || c == '-'),
                "id «{id}» не kebab-case"
            );
        }
    }
}
