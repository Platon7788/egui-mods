//! Публичные типы виджета.

/// Идентификатор вкладки. Стабильный: не переиспользуется в рамках одного
/// [`crate::TabControl`] после удаления.
pub type TabId = u64;

/// Визуальный статус вкладки — управляет цветом индикатора-точки.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum TabStatus {
    #[default]
    Active,
    Inactive,
    Warning,
    Error,
    /// «Есть несохранённые изменения» — индикатор рисуется вместо крестика.
    Dirty,
    /// Без индикатора вовсе.
    None,
}

/// Бейдж (маленькая «пилюля» после заголовка).
#[derive(Clone, Debug)]
pub struct Badge {
    pub text: String,
    pub color: [u8; 3],
}

impl Badge {
    pub fn count(n: u32, color: [u8; 3]) -> Self {
        Self {
            text: n.to_string(),
            color,
        }
    }
    pub fn label(text: impl Into<String>, color: [u8; 3]) -> Self {
        Self {
            text: text.into(),
            color,
        }
    }
}

/// Стиль глифа «крестик закрытия».
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum CloseGlyph {
    #[default]
    Cross,
    CrossBold,
    SquareX,
    CircleX,
}

/// Стиль заливки трапеции вкладки.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum GradientStyle {
    /// Однотонная заливка базовым цветом.
    #[default]
    Flat,
    /// Вертикальный градиент: сверху светлее, снизу — базовый цвет.
    Vertical,
    /// Диагональный градиент: верхний-левый угол светлее.
    Diagonal,
}

/// Пользовательский тип вкладки — реализует этот трейт, чтобы указать
/// заголовок, иконку, бейдж, статус и т.п.
pub trait TabItem {
    /// Заголовок (обязательное).
    fn title(&self) -> &str;

    /// Иконка перед заголовком (пикточка или короткий emoji).
    fn icon(&self) -> Option<&str> {
        None
    }

    fn badge(&self) -> Option<Badge> {
        None
    }

    fn status(&self) -> TabStatus {
        TabStatus::Active
    }

    fn tooltip(&self) -> Option<&str> {
        None
    }

    /// Персональный акцентный цвет (замещает цвет статуса при отрисовке
    /// подчёркивания/полоски активной вкладки).
    fn tab_color(&self) -> Option<[u8; 3]> {
        None
    }

    fn dot_color(&self) -> Option<[u8; 3]> {
        None
    }

    /// Персональный цвет текста заголовка.
    fn text_color(&self) -> Option<[u8; 3]> {
        None
    }

    /// Можно ли закрыть вкладку крестиком.
    fn is_closable(&self) -> bool {
        true
    }

    /// «Прикреплена» — компактная и не участвует в overflow / drag-reorder.
    fn is_pinned(&self) -> bool {
        false
    }
}

/// Событие взаимодействия за кадр (не более одного).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TabAction {
    Activated(TabId),
    /// Вкладка закрыта виджетом (клик по крестику при
    /// [`TabControlConfig::confirm_close`] `= false` и
    /// [`TabControlConfig::defer_close`] `= false`, либо подтверждение во
    /// встроенной модалке `confirm_close`). Вкладки уже нет в
    /// [`crate::TabControl`].
    Closed(TabId),
    /// Пользователь кликнул крестик, но виджет **не** удалил вкладку —
    /// эмиттится только при [`TabControlConfig::defer_close`] `= true`.
    /// Потребитель после своего подтверждения зовёт
    /// [`crate::TabControl::remove`]; при отмене — просто игнорирует. Пока
    /// вкладка не удалена, повторный клик по крестику даст новое
    /// `CloseRequested` с тем же `TabId`.
    CloseRequested(TabId),
    DoubleClicked(TabId),
    /// Вкладка перемещена drag-reorder'ом. К моменту события порядок
    /// [`crate::TabControl::iter`] / [`crate::TabControl::order`] уже
    /// отражает новое состояние — читать порядок можно в том же кадре.
    Reordered(TabId),
    AddRequested,
}

/// Настройки tab control.
#[derive(Clone, Debug)]
pub struct TabControlConfig {
    pub tab_height: f32,
    pub tab_min_width: f32,
    pub tab_max_width: f32,
    /// Ширина «прикреплённой» вкладки (иконка/без текста).
    pub pinned_tab_width: f32,
    /// Горизонтальный отступ содержимого вкладки.
    pub tab_padding_h: f32,
    /// Размер крестика.
    pub close_btn_size: f32,
    /// Расстояние от текста до крестика.
    pub close_btn_gap: f32,
    /// Диаметр точки-индикатора статуса.
    pub dot_size: f32,
    /// Ширина полоски-акцента активной вкладки.
    pub accent_bar_h: f32,
    /// Порог движения мыши для начала drag-reorder.
    pub drag_threshold: f32,
    /// Стиль крестика.
    pub close_glyph: CloseGlyph,
    /// Разрешить закрытие вкладок (если [`TabItem::is_closable`] тоже да).
    pub closable: bool,
    /// Показать кнопку `+` в конце ленты.
    pub show_add_button: bool,
    /// Показать overflow-выпадашку (▾), когда вкладки не помещаются.
    pub overflow_dropdown: bool,
    /// Разрешить drag-reorder.
    pub drag_reorder: bool,
    /// Спрашивать подтверждение перед закрытием (модалка через `egui-modal`).
    ///
    /// Игнорируется, если [`Self::defer_close`] `= true`: приоритет —
    /// внешнее подтверждение потребителя.
    pub confirm_close: bool,
    /// Отдать подтверждение закрытия наружу.
    ///
    /// При `true` клик по крестику **не** удаляет вкладку и эмиттит
    /// [`TabAction::CloseRequested`]. Потребитель показывает свою модалку
    /// и, при подтверждении, зовёт [`crate::TabControl::remove`]; при
    /// отмене — ничего не делает. Полезно, когда у приложения свой
    /// диалог, i18n или проверка «есть несохранённые правки».
    ///
    /// По приоритету перекрывает [`Self::confirm_close`].
    pub defer_close: bool,
    /// Показывать точку-индикатор статуса.
    pub show_status_dot: bool,
    /// Ширина левого скоса трапеции в пикселях.
    pub skew_px: f32,
    /// Ширина перекрытия соседних вкладок.
    pub overlap_px: f32,
    /// Радиус скругления правого верхнего угла трапеции.
    pub top_corner_radius: f32,
    /// Радиус скругления правого нижнего угла трапеции.
    pub bot_corner_radius: f32,
    /// Скругление левых углов диагонали (верхнего и нижнего). Меньше
    /// правых радиусов — угол там уже обтузный, сильное сглаживание
    /// «съест» диагональ. Значение 0 оставляет углы острыми.
    pub left_corner_radius: f32,
    /// Стиль заливки — плоская или градиент.
    pub gradient: GradientStyle,
    /// Показывать тонкую акцентную полосу под активной вкладкой
    /// (между низом трапеции и разделителем strip'а).
    pub show_active_underline: bool,
}

impl Default for TabControlConfig {
    fn default() -> Self {
        Self {
            // 24 px — компактный дефолт для трапеции: IDE-подобная
            // плотность, «купол» ещё читается, текст не давит.
            tab_height: 24.0,
            tab_min_width: 72.0,
            tab_max_width: 240.0,
            pinned_tab_width: 40.0,
            tab_padding_h: 9.0,
            // Визуальный размер крестика (в px). Он рисуется линиями,
            // а не глифом — так масштабирование на hover честное.
            close_btn_size: 7.0,
            // ≈ 1 символ Segoe UI 12.5 отступа между текстом и крестиком.
            close_btn_gap: 12.0,
            dot_size: 7.0,
            accent_bar_h: 2.0,
            drag_threshold: 4.0,
            close_glyph: CloseGlyph::Cross,
            closable: true,
            show_add_button: false,
            overflow_dropdown: true,
            drag_reorder: true,
            confirm_close: false,
            defer_close: false,
            show_status_dot: true,
            // Скос по горизонтали в 18 px: диагональ читается уверенно
            // и даёт видимый «купол» без излишней остроты.
            skew_px: 18.0,
            // Небольшое перекрытие — вкладки «дышат», но левый скос
            // соседа всё равно накрывает правый край предыдущей.
            overlap_px: 6.0,
            // Умеренное скругление сверху — «купол», не перекрывает форму.
            top_corner_radius: 6.0,
            // Лёгкое скругление снизу — снимает остроту.
            bot_corner_radius: 4.0,
            // Мягкая сглаженность левых углов диагонали — снимает
            // острый угол на подъёме, не глотая саму диагональ.
            left_corner_radius: 3.0,
            // Плоская заливка — самый читаемый вариант, лучше всего
            // передаёт per-tab цвет.
            gradient: GradientStyle::Flat,
            // Активная подчёркнута снизу тонкой линией цвета акцента.
            show_active_underline: true,
        }
    }
}
