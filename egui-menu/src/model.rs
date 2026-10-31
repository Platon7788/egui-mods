//! Модель меню: данные, а не колбэки.
//!
//! Приложение описывает меню деревом [`Menu`] / [`Entry`], а `MenuBar::show`
//! возвращает действие `A`, выбранное пользователем (мышью, клавиатурой или
//! сочетанием клавиш). Колбэков нет: действие — это значение, которое
//! приложение обрабатывает там, где держит своё состояние (для egui-host —
//! в `HostApp::on_message`).

use egui::{Id, KeyboardShortcut};

/// Выпадающее меню: заголовок и пункты. Верхний уровень полосы — срез `Menu`;
/// вложенное подменю — `Entry::Submenu`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Menu<A> {
    /// Подпись.
    pub label: String,
    /// Пункты в порядке показа.
    pub entries: Vec<Entry<A>>,
    /// Выключенное меню видно, но не открывается.
    pub enabled: bool,
    /// Явный идентификатор, если подписи меняются (локализация) и нужна
    /// стабильность состояния. По умолчанию — позиция.
    pub id: Option<Id>,
}

/// Строка меню.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Entry<A> {
    /// Обычный пункт.
    Item(Item<A>),
    /// Вложенное подменю (любой глубины).
    Submenu(Menu<A>),
    /// Разделитель.
    Separator,
}

/// Пункт меню: подпись, действие и необязательное сочетание клавиш.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Item<A> {
    /// Подпись.
    pub label: String,
    /// Действие, которое вернёт `show` при выборе пункта.
    pub action: A,
    /// Сочетание клавиш: показывается справа и срабатывает глобально, пока
    /// пункт и все его меню включены (видимость пункта не важна — он может
    /// быть спрятан в «…»).
    pub shortcut: Option<KeyboardShortcut>,
    /// Выключенный пункт виден, не выбирается, его сочетание не срабатывает.
    pub enabled: bool,
}

impl<A> Menu<A> {
    /// Пустое включённое меню.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            entries: Vec::new(),
            enabled: true,
            id: None,
        }
    }

    /// Добавляет пункт.
    #[must_use]
    pub fn item(mut self, item: Item<A>) -> Self {
        self.entries.push(Entry::Item(item));
        self
    }

    /// Добавляет вложенное подменю.
    #[must_use]
    pub fn submenu(mut self, menu: Menu<A>) -> Self {
        self.entries.push(Entry::Submenu(menu));
        self
    }

    /// Добавляет разделитель.
    #[must_use]
    pub fn separator(mut self) -> Self {
        self.entries.push(Entry::Separator);
        self
    }

    /// Включает или выключает меню целиком.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Явный идентификатор (см. [`Menu::id`]).
    #[must_use]
    pub fn with_id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }
}

impl<A> Item<A> {
    /// Включённый пункт без сочетания клавиш.
    #[must_use]
    pub fn new(label: impl Into<String>, action: A) -> Self {
        Self {
            label: label.into(),
            action,
            shortcut: None,
            enabled: true,
        }
    }

    /// Сочетание клавиш пункта.
    #[must_use]
    pub fn shortcut(mut self, shortcut: KeyboardShortcut) -> Self {
        self.shortcut = Some(shortcut);
        self
    }

    /// Включает или выключает пункт.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}
