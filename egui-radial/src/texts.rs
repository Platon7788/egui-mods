//! Служебные тексты панели: всё, что крейт пишет сам, помимо подписей узлов.
//!
//! Язык крейт не выбирает: тексты передаёт приложение (`Orbit::texts` и
//! одноимённые методы остальных видов). [`RadialTexts::russian`] и
//! [`RadialTexts::english`] — готовые наборы, из них же удобно собрать свой.
//!
//! Языка не касаются и потому не настраиваются: прочерк «—» (значения нет),
//! «99+» на бейдже и «!» предупреждения. Число шага пишется с точкой; другой
//! вид числа, единицы и имена значений — [`crate::Node::value_text`].

use std::borrow::Cow;
use std::fmt;

use egui_mods_core::text::Filled;

use crate::engine::controls::ValueText;
use crate::model::{Badge, NodeData, NodeKind};

/// Служебные тексты панели на языке приложения.
///
/// `{ключ}` в тексте заменяется значением: порядок слов задаёт сам шаблон.
/// Набор передаётся ссылкой и живёт у приложения; тексты можно менять в любой
/// момент — на состояние панели они не влияют.
///
/// ```
/// # fn f(ui: &mut egui::Ui, radial: &egui_radial::Radial<'_, u32>, state: &mut egui_radial::RadialState, texts: &egui_radial::RadialTexts) {
/// use egui_radial::{Orbit, RadialTexts};
/// // Один раз, рядом с состоянием приложения:
/// let german = RadialTexts {
///     more: "Mehr".into(),
///     kids_page: "S. {page}/{pages}".into(),
///     ..RadialTexts::english()
/// };
/// # let _ = german;
/// // Каждый кадр:
/// Orbit::new("nav").texts(texts).show(ui, radial, state);
/// # }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RadialTexts {
    /// Узел «следующая страница».
    pub more: Cow<'static, str>,
    /// Тот же узел на последней странице.
    pub back_to_start: Cow<'static, str>,
    /// Чип «следующая страница» детей.
    pub kids_more: Cow<'static, str>,
    /// Свободный слот сот.
    pub free_slot: Cow<'static, str>,
    /// Название в строке состояния, когда ничего не выбрано.
    pub pick: Cow<'static, str>,
    /// Подсказка под ним.
    pub pick_hint: Cow<'static, str>,
    /// Состояние переключателя: включён.
    pub on: Cow<'static, str>,
    /// Состояние переключателя: выключен.
    pub off: Cow<'static, str>,
    /// Фильтр ничего не нашёл.
    pub nothing_found: Cow<'static, str>,
    /// Совпадения фильтра на других страницах: `{n}`.
    pub matches_elsewhere: Cow<'static, str>,
    /// Страница детей: `{page}` из `{pages}`.
    pub kids_page: Cow<'static, str>,
    /// Доля индикатора и прогресса: `{value}` — целое число процентов.
    pub percent: Cow<'static, str>,
    /// Экранный диктор: хаб свёрнутой панели.
    pub expand: Cow<'static, str>,
    /// Экранный диктор: хаб раскрытой панели.
    pub collapse: Cow<'static, str>,
    /// Экранный диктор: хаб popup.
    pub close: Cow<'static, str>,
    /// Экранный диктор: чип страниц детей — `{page}`, `{pages}`.
    pub a11y_kids_more: Cow<'static, str>,
    /// Экранный диктор: узел с удержанием — предупреждение до нажатия.
    pub hold: Cow<'static, str>,
    /// Экранный диктор: просьба подтвердить после первого нажатия.
    pub confirm: Cow<'static, str>,
    /// Экранный диктор: число на бейдже — `{n}`.
    pub badge_count: Cow<'static, str>,
    /// Экранный диктор: бейдж-точка.
    pub badge_dot: Cow<'static, str>,
    /// Экранный диктор: предупреждающий бейдж.
    pub badge_warning: Cow<'static, str>,
    /// Экранный диктор: критический бейдж.
    pub badge_critical: Cow<'static, str>,
    /// Экранный диктор: прогресс — `{value}` (уже с [`Self::percent`]).
    pub progress: Cow<'static, str>,
    /// Экранный диктор: вход в поле сот (`HexField`).
    pub field: Cow<'static, str>,
    /// Экранный диктор: клавиши поля сот.
    pub field_keys: Cow<'static, str>,
}

/// Набор по умолчанию: панель без `texts(..)` ничего не выделяет.
pub(crate) static DEFAULT: RadialTexts = RadialTexts::russian();

impl Default for RadialTexts {
    fn default() -> Self {
        Self::russian()
    }
}

impl RadialTexts {
    /// Русские тексты (умолчание).
    #[must_use]
    pub const fn russian() -> Self {
        Self {
            more: Cow::Borrowed("Ещё"),
            back_to_start: Cow::Borrowed("К началу"),
            kids_more: Cow::Borrowed("Ещё…"),
            free_slot: Cow::Borrowed("Свободный слот"),
            pick: Cow::Borrowed("Выберите пункт"),
            pick_hint: Cow::Borrowed("наведите или нажмите"),
            on: Cow::Borrowed("Вкл"),
            off: Cow::Borrowed("Выкл"),
            nothing_found: Cow::Borrowed("Ничего не найдено"),
            matches_elsewhere: Cow::Borrowed("совпадений на других страницах: {n}"),
            kids_page: Cow::Borrowed("стр. {page} из {pages}"),
            percent: Cow::Borrowed("{value} %"),
            expand: Cow::Borrowed("Развернуть"),
            collapse: Cow::Borrowed("Свернуть"),
            close: Cow::Borrowed("Закрыть"),
            a11y_kids_more: Cow::Borrowed("Ещё (стр. {page} из {pages})"),
            hold: Cow::Borrowed("Требует подтверждения"),
            confirm: Cow::Borrowed("Нажмите ещё раз для подтверждения"),
            badge_count: Cow::Borrowed("Счётчик: {n}"),
            badge_dot: Cow::Borrowed("Есть новое"),
            badge_warning: Cow::Borrowed("Предупреждение"),
            badge_critical: Cow::Borrowed("Критично"),
            progress: Cow::Borrowed("Прогресс: {value}"),
            field: Cow::Borrowed("Поле сот"),
            field_keys: Cow::Borrowed("Стрелки — соседние соты, Home — центр, Enter — выбор"),
        }
    }

    /// Английские тексты.
    #[must_use]
    pub const fn english() -> Self {
        Self {
            more: Cow::Borrowed("More"),
            back_to_start: Cow::Borrowed("To start"),
            kids_more: Cow::Borrowed("More…"),
            free_slot: Cow::Borrowed("Free slot"),
            pick: Cow::Borrowed("Choose an item"),
            pick_hint: Cow::Borrowed("hover or click"),
            on: Cow::Borrowed("On"),
            off: Cow::Borrowed("Off"),
            nothing_found: Cow::Borrowed("Nothing found"),
            matches_elsewhere: Cow::Borrowed("matches on other pages: {n}"),
            kids_page: Cow::Borrowed("page {page} of {pages}"),
            percent: Cow::Borrowed("{value}%"),
            expand: Cow::Borrowed("Expand"),
            collapse: Cow::Borrowed("Collapse"),
            close: Cow::Borrowed("Close"),
            a11y_kids_more: Cow::Borrowed("More (page {page} of {pages})"),
            hold: Cow::Borrowed("Needs confirmation"),
            confirm: Cow::Borrowed("Press again to confirm"),
            badge_count: Cow::Borrowed("Count: {n}"),
            badge_dot: Cow::Borrowed("New items"),
            badge_warning: Cow::Borrowed("Warning"),
            badge_critical: Cow::Borrowed("Critical"),
            progress: Cow::Borrowed("Progress: {value}"),
            field: Cow::Borrowed("Honeycomb field"),
            field_keys: Cow::Borrowed("Arrows: adjacent cells, Home: center, Enter: choose"),
        }
    }

    /// Подпись узла страниц кольца.
    pub(crate) fn nav(&self, back_to_start: bool) -> &str {
        if back_to_start {
            &self.back_to_start
        } else {
            &self.more
        }
    }

    /// Бейдж словами.
    pub(crate) fn badge(&self, badge: Badge) -> String {
        match badge {
            Badge::Count(n) => Filled {
                template: &self.badge_count,
                args: &[("n", n)],
            }
            .to_string(),
            Badge::Dot => self.badge_dot.to_string(),
            Badge::Warning => self.badge_warning.to_string(),
            Badge::Critical => self.badge_critical.to_string(),
        }
    }

    /// Прогресс словами; не конечный — `None`.
    pub(crate) fn progress(&self, v: f32) -> Option<String> {
        v.is_finite().then(|| {
            Filled {
                template: &self.progress,
                args: &[("value", Shown::Percent(v, &self.percent))],
            }
            .to_string()
        })
    }

    /// Имя чипа страниц детей; `page` — с нуля.
    pub(crate) fn kids_more_name(&self, page: usize, pages: usize) -> String {
        Filled {
            template: &self.a11y_kids_more,
            args: &[("page", page + 1), ("pages", pages)],
        }
        .to_string()
    }
}

/// Показанное значение шага или индикатора — для `Display` (в буфер кэша
/// текстов, без `String` на кадр).
#[derive(Clone, Copy, Debug)]
pub(crate) enum Shown<'s> {
    /// Текст приложения (`value_text`).
    Text(&'s str),
    /// Число шага.
    Number(ValueText),
    /// Доля и шаблон процентов.
    Percent(f32, &'s str),
    /// Значения нет.
    Unknown,
}

impl<'s> Shown<'s> {
    /// Значение шага; `text` — текст приложения вместо числа.
    pub(crate) fn step(text: Option<&'s str>, value: Option<f32>, step: f32) -> Self {
        match (value, text) {
            (None, _) => Self::Unknown,
            (Some(_), Some(t)) => Self::Text(t),
            (Some(v), None) => Self::Number(ValueText { v, step }),
        }
    }

    /// Доля индикатора; `text` — текст приложения вместо процентов.
    pub(crate) fn part(text: Option<&'s str>, value: Option<f32>, t: &'s RadialTexts) -> Self {
        match (value, text) {
            (None, _) => Self::Unknown,
            (Some(_), Some(s)) => Self::Text(s),
            (Some(v), None) => Self::Percent(v, &t.percent),
        }
    }

    /// Показанная доля узла: у индикатора — с его текстом, у прогресса —
    /// проценты.
    pub(crate) fn ring<A>(
        d: Option<&'s NodeData<'_, A>>,
        value: Option<f32>,
        t: &'s RadialTexts,
    ) -> Self {
        let text = d
            .filter(|d| matches!(d.kind(), NodeKind::Gauge { .. }))
            .and_then(|d| d.value_text());
        Self::part(text, value, t)
    }

    /// То же место под самое широкое значение (раскладка не ездит, пока
    /// меняются проценты).
    pub(crate) fn widest(self) -> Self {
        match self {
            Self::Percent(_, t) => Self::Percent(1.0, t),
            other => other,
        }
    }
}

impl fmt::Display for Shown<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Text(s) => f.write_str(s),
            Self::Number(v) => v.fmt(f),
            Self::Percent(v, template) => Filled {
                template,
                args: &[("value", format_args!("{:.0}", v.clamp(0.0, 1.0) * 100.0))],
            }
            .fmt(f),
            Self::Unknown => f.write_str("—"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Поля набора: имя и текст. Новое поле без строки здесь не соберётся.
    fn fields(t: &RadialTexts) -> Vec<(&'static str, &str)> {
        macro_rules! list {
            ($($f:ident),* $(,)?) => {{
                let RadialTexts { $($f),* } = t;
                vec![$((stringify!($f), &**$f)),*]
            }};
        }
        list!(
            more,
            back_to_start,
            kids_more,
            free_slot,
            pick,
            pick_hint,
            on,
            off,
            nothing_found,
            matches_elsewhere,
            kids_page,
            percent,
            expand,
            collapse,
            close,
            a11y_kids_more,
            hold,
            confirm,
            badge_count,
            badge_dot,
            badge_warning,
            badge_critical,
            progress,
            field,
            field_keys,
        )
    }

    fn keys(s: &str) -> Vec<&str> {
        let mut k: Vec<_> = s
            .split('{')
            .skip(1)
            .filter_map(|p| p.split_once('}').map(|(k, _)| k))
            .collect();
        k.sort_unstable();
        k
    }

    #[test]
    fn both_sets_are_complete_and_use_the_same_keys() {
        let (ru, en) = (RadialTexts::russian(), RadialTexts::english());
        assert_eq!(ru, RadialTexts::default());
        for ((name, r), (_, e)) in fields(&ru).into_iter().zip(fields(&en)) {
            assert!(!r.is_empty() && !e.is_empty(), "{name}");
            assert_eq!(keys(r), keys(e), "{name}: ключи шаблонов");
            let cyr = |s: &str| s.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c));
            assert!(!cyr(e), "{name}: русский текст в английском наборе: {e}");
        }
    }

    #[test]
    fn word_order_belongs_to_the_template() {
        let t = RadialTexts {
            percent: "%{value}".into(),
            progress: "{value} done".into(),
            a11y_kids_more: "{pages}/{page}".into(),
            ..RadialTexts::english()
        };
        assert_eq!(t.progress(0.45).as_deref(), Some("%45 done"));
        assert_eq!(t.kids_more_name(0, 3), "3/1");
        assert_eq!(t.progress(f32::NAN), None);
        assert_eq!(
            Shown::part(None, Some(0.5), &t).widest().to_string(),
            "%100"
        );
    }

    #[test]
    fn value_text_replaces_known_values_only() {
        let t = RadialTexts::russian();
        assert_eq!(
            Shown::step(Some("50 мс"), Some(50.0), 1.0).to_string(),
            "50 мс"
        );
        assert_eq!(Shown::step(Some("50 мс"), None, 1.0).to_string(), "—");
        assert_eq!(Shown::step(None, Some(0.5), 0.25).to_string(), "0.50");
        assert_eq!(Shown::part(None, Some(0.42), &t).to_string(), "42 %");
        assert_eq!(
            Shown::part(Some("3 ГБ"), Some(0.4), &t)
                .widest()
                .to_string(),
            "3 ГБ"
        );
    }
}
