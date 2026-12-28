//! Модель меню: данные, а не колбэки.
//!
//! Приложение описывает меню деревом [`Menu`] / [`Entry`], а `MenuBar::show`
//! возвращает действие `A`, выбранное пользователем (мышью, клавиатурой или
//! сочетанием клавиш). Колбэков нет: действие — это значение, которое
//! приложение обрабатывает там, где держит своё состояние (для egui-host —
//! в `HostApp::on_message`).

use egui::{Id, KeyboardShortcut, RichText};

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
    /// стабильность состояния. По умолчанию — подпись и номер её повтора
    /// среди меню полосы (не позиция: вставка меню перед открытым его не
    /// закрывает).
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

/// Отметка пункта с состоянием. Состояние держит приложение: выбор пункта
/// возвращает его действие, как у обычного, а сам пункт ничего не
/// переключает.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mark {
    /// Независимый флажок: галочка, если `true`.
    Check(bool),
    /// Пункт группы «один из нескольких»: точка, если `true`. Группа — это
    /// соседние пункты; следит за единственностью выбора приложение.
    Radio(bool),
}

/// Тон бейджа.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BadgeKind {
    /// Обычный (приглушённый текст).
    #[default]
    Neutral,
    /// Предупреждение (`Visuals::warn_fg_color`).
    Warning,
    /// Ошибка (`Visuals::error_fg_color`).
    Critical,
}

/// Счётчик справа в строке пункта (перед сочетанием клавиш).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Badge {
    /// Тон.
    pub kind: BadgeKind,
    /// Число; больше 99 показывается как «99+».
    pub value: u32,
}

impl Badge {
    /// Нейтральный счётчик.
    #[must_use]
    pub fn count(value: u32) -> Self {
        Self {
            kind: BadgeKind::Neutral,
            value,
        }
    }

    /// Делает счётчик предупреждением.
    #[must_use]
    pub fn warning(mut self) -> Self {
        self.kind = BadgeKind::Warning;
        self
    }

    /// Делает счётчик ошибкой.
    #[must_use]
    pub fn critical(mut self) -> Self {
        self.kind = BadgeKind::Critical;
        self
    }
}

/// Нейтральный счётчик: `Item::badge(12)`.
impl From<u32> for Badge {
    fn from(value: u32) -> Self {
        Self::count(value)
    }
}

/// Пункт меню: подпись, действие и необязательные сочетание клавиш, значок,
/// отметка, счётчик и подсказка.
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
    /// Срабатывает ли сочетание. `false` — подпись видна, но клавиша
    /// остаётся тому, кто владеет ею сейчас (например виджету в фокусе).
    pub shortcut_active: bool,
    /// Своя подпись клавиши вместо записи `shortcut`; работает и без него
    /// (клавишу обрабатывает приложение).
    pub shortcut_text: Option<String>,
    /// Выключенный пункт виден, не выбирается, его сочетание не срабатывает.
    pub enabled: bool,
    /// Отметка состояния слева; `None` — обычный пункт.
    pub mark: Option<Mark>,
    /// Значок слева от подписи: глиф шрифта значков. Свой цвет `RichText`
    /// сохраняется, без него значок цвета подписи.
    pub icon: Option<RichText>,
    /// Счётчик справа.
    pub badge: Option<Badge>,
    /// Подсказка по наведению — и у выключенного пункта (причина
    /// недоступности).
    pub hint: Option<String>,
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
            shortcut_active: true,
            shortcut_text: None,
            enabled: true,
            mark: None,
            icon: None,
            badge: None,
            hint: None,
        }
    }

    /// Флажок: галочка слева, если `on`. Состояние держит приложение.
    #[must_use]
    pub fn checked(mut self, on: bool) -> Self {
        self.mark = Some(Mark::Check(on));
        self
    }

    /// Пункт группы «один из нескольких»: точка слева, если `on`.
    #[must_use]
    pub fn radio(mut self, on: bool) -> Self {
        self.mark = Some(Mark::Radio(on));
        self
    }

    /// Значок слева, например `egui_icons::icons::ICON_SAVE` (`Icon`
    /// превращается в `RichText`). Если значок или отметка есть хотя бы у
    /// одного пункта меню, подписи всех его строк сдвигаются на одну ось.
    #[must_use]
    pub fn icon(mut self, icon: impl Into<RichText>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Счётчик справа: `badge(12)` или `badge(Badge::count(12).warning())`.
    #[must_use]
    pub fn badge(mut self, badge: impl Into<Badge>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    /// Подсказка по наведению, в том числе у выключенного пункта.
    #[must_use]
    pub fn hint(mut self, text: impl Into<String>) -> Self {
        self.hint = Some(text.into());
        self
    }

    /// Своя подпись клавиши (см. [`Item::shortcut_text`](Item#structfield.shortcut_text)).
    #[must_use]
    pub fn shortcut_text(mut self, text: impl Into<String>) -> Self {
        self.shortcut_text = Some(text.into());
        self
    }

    /// Срабатывает ли сочетание (по умолчанию да); подпись видна в любом
    /// случае.
    #[must_use]
    pub fn shortcut_active(mut self, on: bool) -> Self {
        self.shortcut_active = on;
        self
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
