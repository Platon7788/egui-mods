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
    Closed(TabId),
    DoubleClicked(TabId),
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
    /// Радиус скругления углов вкладки.
    pub corner_radius: f32,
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
    pub confirm_close: bool,
    /// Показывать точку-индикатор статуса.
    pub show_status_dot: bool,
}

impl Default for TabControlConfig {
    fn default() -> Self {
        Self {
            // Более компактный и элегантный дефолт:
            // — высота полосы 24 px вместо 28 (плотнее, IDE-подобно);
            // — крестик 8 px (–33 %) — визуально не тянет на себя внимание;
            // — скругление 5 px — мягче, «карточка», не «плитка».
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
            corner_radius: 5.0,
            dot_size: 7.0,
            accent_bar_h: 2.0,
            drag_threshold: 4.0,
            close_glyph: CloseGlyph::Cross,
            closable: true,
            show_add_button: false,
            overflow_dropdown: true,
            drag_reorder: true,
            confirm_close: false,
            show_status_dot: true,
        }
    }
}
