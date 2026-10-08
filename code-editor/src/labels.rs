//! Подписи панели поиска, не привязанные к языку документа.

/// Подписи можно заменить своими статическими строками.
#[derive(Clone, Debug)]
pub struct EditorLabels {
    pub find: &'static str,
    pub word: &'static str,
    pub previous: &'static str,
    pub next: &'static str,
    pub replace: &'static str,
    pub replace_next: &'static str,
    pub replace_all: &'static str,
    pub close: &'static str,
    pub limited: &'static str,
}

impl Default for EditorLabels {
    fn default() -> Self {
        Self {
            find: "Find",
            word: "Word",
            previous: "Previous",
            next: "Next",
            replace: "Replace",
            replace_next: "Replace selected",
            replace_all: "Replace all",
            close: "Close",
            limited: "Displayed matches and navigation are limited. Replace all processes the entire document.",
        }
    }
}

impl EditorLabels {
    /// Русские подписи панели.
    pub fn russian() -> Self {
        Self {
            find: "Найти",
            word: "Слово",
            previous: "Назад",
            next: "Вперёд",
            replace: "Замена",
            replace_next: "Заменить выделенное",
            replace_all: "Заменить всё",
            close: "Закрыть",
            limited: "Отображение и навигация ограничены. Замена всех обрабатывает весь документ.",
        }
    }
}
