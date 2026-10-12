//! Подписи панели поиска, не привязанные к языку документа.

use std::borrow::Cow;

/// Подписи панели поиска. Статические строки задаются через
/// `Cow::Borrowed`/`.into()`, локализация во время работы — через
/// `Cow::Owned(String)`.
#[derive(Clone, Debug)]
pub struct EditorLabels {
    /// Заголовок поля поиска.
    pub find: Cow<'static, str>,
    /// Флажок учёта регистра.
    pub case: Cow<'static, str>,
    /// Флажок «слово целиком».
    pub word: Cow<'static, str>,
    /// Кнопка перехода к предыдущему совпадению.
    pub previous: Cow<'static, str>,
    /// Кнопка перехода к следующему совпадению.
    pub next: Cow<'static, str>,
    /// Флажок и заголовок строки замены.
    pub replace: Cow<'static, str>,
    /// Кнопка замены выбранного совпадения.
    pub replace_next: Cow<'static, str>,
    /// Кнопка замены всех совпадений.
    pub replace_all: Cow<'static, str>,
    /// Кнопка закрытия панели.
    pub close: Cow<'static, str>,
    /// Подсказка к счётчику, когда результаты ограничены.
    pub limited: Cow<'static, str>,
}

impl Default for EditorLabels {
    fn default() -> Self {
        Self {
            find: "Find".into(),
            case: "Aa".into(),
            word: "Word".into(),
            previous: "Previous".into(),
            next: "Next".into(),
            replace: "Replace".into(),
            replace_next: "Replace selected".into(),
            replace_all: "Replace all".into(),
            close: "Close".into(),
            limited: "Displayed matches and navigation are limited. Replace all processes the entire document.".into(),
        }
    }
}

impl EditorLabels {
    /// Русские подписи панели.
    #[must_use]
    pub fn russian() -> Self {
        Self {
            find: "Найти".into(),
            case: "Aa".into(),
            word: "Слово".into(),
            previous: "Назад".into(),
            next: "Вперёд".into(),
            replace: "Замена".into(),
            replace_next: "Заменить выделенное".into(),
            replace_all: "Заменить всё".into(),
            close: "Закрыть".into(),
            limited: "Отображение и навигация ограничены. Замена всех обрабатывает весь документ."
                .into(),
        }
    }
}
