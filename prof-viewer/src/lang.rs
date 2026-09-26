//! Язык интерфейса вьюера: [`Lang`] (русский по умолчанию, английский) и
//! макрос [`tr!`](crate::tr) — пара «русский, английский» на месте
//! использования. Английская половина пары проверяется при **сборке**:
//! кириллицы в ней быть не может ([`no_cyrillic`]), так что строка без
//! перевода или с забытой русской вставкой не соберётся. Форматные
//! строки собираются из переведённых частей
//! (`format!("{} {path}", tr!(lang, "загрузка", "loading"))`).
//!
//! Строки панели `egui-prof` — отдельный набор
//! ([`egui_prof::ProfStrings`]), его выбирает [`Lang::prof_strings`].

use egui_prof::ProfStrings;

/// Язык интерфейса.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    /// Русский (по умолчанию).
    #[default]
    Ru,
    /// Английский.
    En,
}

impl Lang {
    /// Строка своего языка из пары.
    #[must_use]
    pub const fn pick(self, ru: &'static str, en: &'static str) -> &'static str {
        match self {
            Self::Ru => ru,
            Self::En => en,
        }
    }

    /// Код для файла настроек (`ru` / `en`).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Ru => "ru",
            Self::En => "en",
        }
    }

    /// Язык по коду (`ru` / `en`, без регистра); неизвестный — `None`.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim().to_ascii_lowercase().as_str() {
            "ru" => Some(Self::Ru),
            "en" => Some(Self::En),
            _ => None,
        }
    }

    /// Строки панели `egui-prof` этого языка.
    #[must_use]
    pub fn prof_strings(self) -> ProfStrings {
        match self {
            Self::Ru => ProfStrings::ru(),
            Self::En => ProfStrings::en(),
        }
    }
}

/// В строке нет кириллицы (U+0400…U+047F: в UTF-8 — ведущие байты
/// `0xD0` / `0xD1`). `const`: проверка английских строк при сборке.
#[must_use]
pub const fn no_cyrillic(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == 0xD0 || b[i] == 0xD1 {
            return false;
        }
        i += 1;
    }
    true
}

/// Строка языка `lang` из пары `"русский", "english"`; английская
/// половина без кириллицы — проверка при сборке.
#[macro_export]
macro_rules! tr {
    ($lang:expr, $ru:literal, $en:literal) => {{
        const _: () = assert!(
            $crate::lang::no_cyrillic($en),
            "English string contains Cyrillic"
        );
        $crate::lang::Lang::pick($lang, $ru, $en)
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cyrillic_check_and_codes() {
        assert!(no_cyrillic("Symbol paths… “x” — 12 µs"));
        assert!(!no_cyrillic("Пути"));
        assert!(!no_cyrillic("ok ё"));
        assert_eq!(Lang::from_code(" EN "), Some(Lang::En));
        assert_eq!(Lang::from_code("de"), None);
        for l in [Lang::Ru, Lang::En] {
            assert_eq!(Lang::from_code(l.code()), Some(l));
        }
        assert_eq!(tr!(Lang::En, "Открыть…", "Open…"), "Open…");
        assert_eq!(tr!(Lang::Ru, "Открыть…", "Open…"), "Открыть…");
    }

    #[test]
    fn english_panel_strings_have_no_cyrillic() {
        for (name, text) in Lang::En.prof_strings().iter() {
            assert!(no_cyrillic(text), "{name}: {text}");
        }
    }
}
