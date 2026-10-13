//! # egui-theme-kit
//!
//! Собирает темы воедино: реестр паков для рантайма, мосты из палитры в темы
//! виджетов (`egui-hex`, `egui-listing`, `egui-graph`, `egui-vtable`,
//! `egui-tabs`, `egui-window`, `egui-modal`, `egui-toast`, `egui-prof`,
//! `egui-docking`, `code-editor`) и опциональный безрамочный chrome.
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
//! должен тянуть реализацию окна, поэтому `chrome` — опциональная фича, а
//! не обязательный слой.

pub use egui_theme::{
    LogLevel, Rgba8, SemanticTokens, ThemePack, ThemePalette, apply, preference, style, style_onto,
    visuals,
};

#[cfg(feature = "canvas")]
pub use egui_theme::Canvas;

#[cfg(feature = "chrome")]
pub mod chrome;

pub mod widgets;

mod active;
pub use active::ActiveTheme;

/// Смысловые токены потребителя пака (8 категорий и `special`) — **канонический
/// источник**: константа `SEMANTIC` поставляемого пака (кэш, сверяемый
/// тестами с `palette.derived_semantic()`), для неизвестного пака — вывод из
/// его палитры ([`SemanticTokens::derive`]). Тот же результат, что
/// `ActiveTheme::semantic`.
#[must_use]
pub fn semantic_of(pack: &ThemePack) -> SemanticTokens {
    match pack {
        #[cfg(feature = "night-rider")]
        p if *p == egui_theme_night_rider::PACK => egui_theme_night_rider::SEMANTIC,
        #[cfg(feature = "dark-outlet")]
        p if *p == egui_theme_dark_outlet::PACK => egui_theme_dark_outlet::SEMANTIC,
        #[cfg(feature = "slate-rider")]
        p if *p == egui_theme_slate_rider::PACK => egui_theme_slate_rider::SEMANTIC,
        #[cfg(feature = "day-rider")]
        p if *p == egui_theme_day_rider::PACK => egui_theme_day_rider::SEMANTIC,
        _ => SemanticTokens::derive(&pack.palette),
    }
}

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

/// Пак из настроек: сохранённый id, а если его нет (`None`, пак убран из
/// сборки, опечатка) — [`default_pack`].
///
/// # Panics
/// Если крейт собран без единой фичи-пака (как [`default_pack`]).
#[must_use]
pub fn by_id_or_default(id: Option<&str>) -> &'static ThemePack {
    id.and_then(by_id).unwrap_or_else(default_pack)
}

/// Первый пак противоположной светлоты (для «тёмная ↔ светлая»): у тёмного —
/// первый светлый, у светлого — первый тёмный.
#[must_use]
pub fn opposite(pack: &ThemePack) -> Option<&'static ThemePack> {
    PACKS
        .iter()
        .copied()
        .find(|p| p.palette.is_dark != pack.palette.is_dark)
}

/// Пак по умолчанию — первый доступный.
///
/// # Panics
/// Если крейт собран без единой фичи-пака (`default-features = false` и ни
/// одного `night-rider`/`dark-outlet`/`slate-rider`/`day-rider`).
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
    #[cfg(feature = "slate-rider")]
    &egui_theme_slate_rider::PACK,
    #[cfg(feature = "day-rider")]
    &egui_theme_day_rider::PACK,
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Токены паков читаются на фонах пака (берутся константы `SEMANTIC`
    /// паков — кэш вывода, сверяемый тестами `egui-theme`); чужой пак
    /// получает вывод из палитры.
    #[cfg(any(
        feature = "night-rider",
        feature = "dark-outlet",
        feature = "slate-rider",
        feature = "day-rider"
    ))]
    #[test]
    fn semantic_of_prefers_explicit_pack_tokens() {
        for p in packs() {
            let s = semantic_of(p);
            // Константа пака — кэш вывода из палитры.
            assert_eq!(s, p.palette.derived_semantic(), "{}", p.id);
            for c in s.all() {
                for bg in [p.palette.ground, p.palette.surface, p.palette.well] {
                    assert!(egui_theme::contrast_ratio(c, bg) >= 3.0, "{}", p.id);
                }
            }
        }
        let custom = ThemePack {
            id: "custom",
            name: "Custom",
            palette: packs()[0].palette,
            canvas_png: None,
        };
        assert_eq!(semantic_of(&custom), custom.palette.derived_semantic());
    }

    /// Без единого пака реестр пуст, а `default_pack` паникует по
    /// контракту — тест имеет смысл только с паками.
    #[cfg(any(
        feature = "night-rider",
        feature = "dark-outlet",
        feature = "slate-rider",
        feature = "day-rider"
    ))]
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
    fn opposite_pairs_dark_and_light() {
        for p in packs() {
            let o = opposite(p).expect("есть пара");
            assert_ne!(o.palette.is_dark, p.palette.is_dark, "{}", p.id);
        }
        assert_eq!(opposite(first_dark().unwrap()), first_light());
        assert_eq!(opposite(first_light().unwrap()), first_dark());
    }

    #[cfg(any(
        feature = "night-rider",
        feature = "dark-outlet",
        feature = "slate-rider",
        feature = "day-rider"
    ))]
    #[test]
    fn by_id_or_default_restores_saved_choice() {
        assert_eq!(by_id_or_default(None), default_pack());
        assert_eq!(by_id_or_default(Some("нет такого")), default_pack());
        for p in packs() {
            assert_eq!(by_id_or_default(Some(p.id)), *p);
        }
    }

    /// Порядок реестра стабилен: тёмные, затем светлые, внутри — порядок
    /// фич; id уникальны.
    #[test]
    fn registry_order_is_dark_then_light() {
        let flags: Vec<bool> = packs().iter().map(|p| p.palette.is_dark).collect();
        assert!(flags.windows(2).all(|w| w[0] || !w[1]), "{flags:?}");
        let expected: &[&str] = &[
            #[cfg(feature = "night-rider")]
            "night-rider",
            #[cfg(feature = "dark-outlet")]
            "dark-outlet",
            #[cfg(feature = "slate-rider")]
            "slate-rider",
            #[cfg(feature = "day-rider")]
            "day-rider",
        ];
        let ids: Vec<&str> = packs().iter().map(|p| p.id).collect();
        assert_eq!(ids, expected);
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

    #[cfg(not(any(
        feature = "night-rider",
        feature = "dark-outlet",
        feature = "slate-rider",
        feature = "day-rider"
    )))]
    #[test]
    fn registry_is_empty_without_packs() {
        assert!(packs().is_empty());
        assert!(by_id("night-rider").is_none());
        assert!(first_dark().is_none() && first_light().is_none());
        assert!(for_theme(egui::Theme::Dark).is_none());
    }

    /// Контраст WCAG 2.x для всех собранных паков: текст ≥ 4.5:1 на фонах,
    /// где он рисуется (подробная проверка — `egui-theme/tests/contrast.rs`).
    #[test]
    fn packs_meet_wcag_text_contrast() {
        use egui_theme::{Rgba8, contrast_ratio};
        for pack in packs() {
            let p = &pack.palette;
            let text = [p.ink, p.ink_dim, p.muted, p.warn, p.danger, p.link()];
            for fg in text {
                for bg in [p.ground, p.surface, p.well] {
                    let r = contrast_ratio(fg, bg);
                    assert!(r >= 4.5, "{}: {fg:?} на {bg:?} = {r:.2}", pack.id);
                }
            }
            assert!(contrast_ratio(p.cta_ink, p.cta) >= 4.5, "{}: cta", pack.id);
            let sel = p.selection_fill().to_srgba_unmultiplied();
            let sel = Rgba8(sel[0], sel[1], sel[2], sel[3]);
            for bg in [p.ground, p.surface, p.well] {
                let r = contrast_ratio(p.selection_ink, sel.over(bg));
                assert!(r >= 4.5, "{}: selection_ink = {r:.2}", pack.id);
            }
        }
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
