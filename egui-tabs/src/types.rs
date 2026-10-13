//! Публичные типы виджета.

use egui::{Color32, FontId};

use crate::preview::PreviewConfig;

/// Идентификатор вкладки. Стабильный: не переиспользуется в рамках одного
/// [`crate::TabControl`] после удаления.
pub type TabId = u64;

/// Снимок вкладки для контекстного меню
/// ([`crate::TabControl::show_with_context_menu`]).
///
/// Считается до показа попапа и только пока меню открыто; замыкание меню не
/// может спросить ленту само (она занята `&mut self`). Числа считаются тем же
/// правилом, что [`crate::TabControl::others_closable`] /
/// [`crate::TabControl::to_right_closable`]: прикреплённые и незакрываемые
/// вкладки (и всё при `TabControlConfig::closable == false`) не входят.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TabMenuInfo {
    /// Вкладка, для которой открыто меню.
    pub id: TabId,
    /// Позиция вкладки в визуальном порядке
    /// ([`crate::TabControl::visual_order`]): прикреплённые слева.
    pub index: usize,
    /// Можно ли закрыть саму эту вкладку из UI.
    pub closable: bool,
    /// Сколько вкладок удалит `close_others(id)`.
    pub others_closable: usize,
    /// Сколько вкладок удалит `close_to_right(id)`.
    pub to_right_closable: usize,
}

/// Визуальный статус вкладки — управляет цветом индикатора-точки.
///
/// По умолчанию — [`TabStatus::None`]: точка не рисуется и не занимает
/// места. Статус — это *данные* вкладки («анализ идёт», «ошибка»), а не
/// признак активности: активную вкладку и так выделяет заливка.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum TabStatus {
    /// Зелёная точка ([`crate::TabTheme::dot_active`]).
    Active,
    /// Серая точка ([`crate::TabTheme::dot_inactive`]).
    Inactive,
    /// Янтарная точка ([`crate::TabTheme::dot_warning`]).
    Warning,
    /// Красная точка ([`crate::TabTheme::dot_error`]).
    Error,
    /// «Есть несохранённые изменения» — точка [`crate::TabTheme::dot_dirty`];
    /// на месте крестика тоже рисуется точка (клик по ней закрывает).
    Dirty,
    /// Без индикатора вовсе (слот точки не резервируется).
    #[default]
    None,
}

/// Бейдж (маленькая «пилюля» после заголовка).
///
/// `fill` может быть полупрозрачным — тогда сквозь пилюлю видна заливка
/// вкладки («мягкий» тег, читаемый на любом `tab_color`). Готовый пресет
/// такого тега из темы — [`crate::TabTheme::tag`].
#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub text: String,
    /// Заливка пилюли (альфа учитывается; `TRANSPARENT` — без пилюли,
    /// только текст).
    pub fill: Color32,
    /// Цвет текста.
    pub text_color: Color32,
}

impl Badge {
    /// Счётчик: непрозрачная пилюля `color`, белый текст.
    pub fn count(n: u32, color: [u8; 3]) -> Self {
        Self::label(n.to_string(), color)
    }

    /// Метка: непрозрачная пилюля `color`, белый текст.
    pub fn label(text: impl Into<String>, color: [u8; 3]) -> Self {
        let [r, g, b] = color;
        Self::styled(text, Color32::from_rgb(r, g, b), Color32::WHITE)
    }

    /// Полный контроль: заливка (с альфой) и цвет текста.
    pub fn styled(text: impl Into<String>, fill: Color32, text_color: Color32) -> Self {
        Self {
            text: text.into(),
            fill,
            text_color,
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
#[non_exhaustive]
pub enum GradientStyle {
    /// Однотонная заливка базовым цветом.
    #[default]
    Flat,
    /// Вертикальный градиент: сверху светлее, снизу — базовый цвет.
    Vertical,
    /// Диагональный градиент: верхний-левый угол светлее.
    Diagonal,
}

/// Откуда берётся заливка вкладки.
///
/// Умолчание самого enum — классическое `Colored`;
/// [`TabControlConfig::default()`] явно берёт [`TabFill::Surface`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TabFill {
    /// Заливка цветом вкладки: активная — `TabItem::tab_color` или
    /// [`crate::TabTheme::accent`], неактивные — его приглушённая версия
    /// ([`crate::TabTheme::inactive_saturation`] /
    /// [`crate::TabTheme::inactive_darken`]).
    #[default]
    Colored,
    /// Нейтральная «поверхность» в стиле IDE: активная заливается
    /// [`crate::TabTheme::active_bg`] (цвет фона контента под ней),
    /// неактивные — [`crate::TabTheme::inactive_bg`]; при наведении
    /// неактивная плавно идёт к активной (до половины пути). Если у вкладки
    /// есть `tab_color`, заливка слегка подкрашивается им на
    /// [`crate::TabTheme::tint`]. Цвет вкладки читается по линии-акценту
    /// ([`TabControlConfig::accent_line`]).
    Surface,
}

/// Линия-акцент активной вкладки.
///
/// Умолчание самого enum — классическое `Underline`;
/// [`TabControlConfig::default()`] явно берёт [`AccentLine::Top`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AccentLine {
    /// Отдельная полоса высотой [`TabControlConfig::accent_bar_h`] под
    /// трапецией (при [`TabControlConfig::show_active_underline`]).
    #[default]
    Underline,
    /// Полоса внутри формы вкладки вдоль верхней грани (повторяет скос и
    /// скругление). Активная вкладка при этом дотягивается до низа ленты.
    Top,
    /// Полоса внутри формы вдоль нижней грани.
    Bottom,
    /// Без линии. Активная дотягивается до низа ленты.
    None,
}

/// Визуальный стиль ленты.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TabStyle {
    /// Трапеции со скосом слева и скруглёнными углами, перекрытие
    /// соседей, крестики — лента документов IDE.
    #[default]
    Trapezoid,
    /// Сегментированный переключатель: плоские прямоугольные сегменты
    /// встык одной высоты, общая рамка и разделители
    /// ([`crate::TabTheme::segment_border`]), без скоса, перекрытия и
    /// крестиков (закрытие из UI выключено независимо от
    /// [`TabControlConfig::closable`]). Содержимое сегмента центрируется,
    /// если сегмент шире его (`tab_min_width`). Скругление внешних углов
    /// крайних сегментов — [`TabControlConfig::top_corner_radius`].
    /// Готовый пресет — [`TabControlConfig::segmented`].
    Segmented,
}

/// Пользовательский тип вкладки — реализует этот трейт, чтобы указать
/// заголовок, иконку, бейдж, статус и т.п.
///
/// Все методы зовутся каждый кадр, поэтому должны быть дешёвыми. Менять
/// возвращаемые значения можно в любой момент (через
/// [`crate::TabControl::get_mut`] / [`crate::TabControl::iter_mut`] или
/// внутреннюю мутабельность) — виджет сам замечает изменение заголовка,
/// иконки, бейджа и флагов и перемеряет только изменившиеся вкладки.
pub trait TabItem {
    /// Заголовок (обязательное). Не помещается — обрезается с `…`.
    fn title(&self) -> &str;

    /// Иконка перед заголовком (пиктограмма или короткий emoji). У
    /// прикреплённой вкладки иконка — единственное содержимое; без иконки
    /// там рисуется первая буква заголовка.
    fn icon(&self) -> Option<&str> {
        None
    }

    /// Бейдж — «пилюля» справа от заголовка ([`Badge`]).
    ///
    /// Виджет зовёт метод **ровно один раз за кадр** на вкладку и
    /// переиспользует результат для измерения и отрисовки — реализация
    /// `self.badge.clone()` достаточна.
    fn badge(&self) -> Option<Badge> {
        None
    }

    /// Статус — цвет точки-индикатора слева от заголовка ([`TabStatus`];
    /// по умолчанию [`TabStatus::None`] — без точки).
    fn status(&self) -> TabStatus {
        TabStatus::None
    }

    /// Всплывающая подсказка при наведении на вкладку (plain text).
    fn tooltip(&self) -> Option<&str> {
        None
    }

    /// Персональный цвет **заливки всей вкладки** (трапеции). Активная
    /// заливается им как есть, неактивные — приглушённой версией
    /// ([`crate::TabTheme::inactive_saturation`] /
    /// [`crate::TabTheme::inactive_darken`]); тем же цветом рисуется
    /// полоса под активной. `None` — [`crate::TabTheme::accent`].
    fn tab_color(&self) -> Option<[u8; 3]> {
        None
    }

    /// Персональный цвет точки-индикатора: замещает цвет темы, выбранный
    /// по [`Self::status`]. Точка рисуется, только если статус не
    /// [`TabStatus::None`] и включён [`TabControlConfig::show_status_dot`].
    fn dot_color(&self) -> Option<[u8; 3]> {
        None
    }

    /// Персональный цвет текста заголовка (и иконки). `None` — цвет темы
    /// ([`crate::TabTheme::text`] / [`crate::TabTheme::text_muted`]) с
    /// автоконтрастом ([`crate::TabTheme::auto_contrast_text`]).
    fn text_color(&self) -> Option<[u8; 3]> {
        None
    }

    /// Можно ли закрыть вкладку крестиком.
    fn is_closable(&self) -> bool {
        true
    }

    /// «Прикреплена» — компактная (иконка + статус), стоит слева, не
    /// скроллится, не закрывается из UI и не участвует в drag-reorder.
    /// Переопределяется без изменения данных через
    /// [`crate::TabControl::set_pinned`].
    fn is_pinned(&self) -> bool {
        false
    }

    /// Разрешено ли превью содержимого при наведении
    /// ([`TabControlConfig::preview`]). Отключайте для дорогого,
    /// чувствительного или «побочного» содержимого. По умолчанию — да.
    fn show_preview(&self) -> bool {
        true
    }
}

/// Событие взаимодействия.
///
/// За кадр их может быть несколько (например, закрытие активной вкладки —
/// `Closed` + `Activated` соседа): полный список —
/// [`crate::TabResponse::actions`] из [`crate::TabControl::show`].
/// [`crate::TabControl::render`] возвращает одно, самое значимое.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TabAction {
    /// Активная вкладка сменилась по действию пользователя (клик, выбор в
    /// выпадашке, клавиатура, закрытие активной). Программные
    /// [`crate::TabControl::set_active`] / [`crate::TabControl::remove`]
    /// событий не шлют.
    Activated(TabId),
    /// Вкладка закрыта виджетом (крестик / средняя кнопка / Ctrl+W при
    /// [`TabControlConfig::confirm_close`] `= false` и
    /// [`TabControlConfig::defer_close`] `= false`, либо подтверждение во
    /// встроенной модалке `confirm_close`). Вкладки уже нет в
    /// [`crate::TabControl`].
    Closed(TabId),
    /// Пользователь запросил закрытие, но виджет **не** удалил вкладку —
    /// эмиттится только при [`TabControlConfig::defer_close`] `= true`.
    /// Потребитель после своего подтверждения зовёт
    /// [`crate::TabControl::remove`]; при отмене — просто игнорирует. Пока
    /// вкладка не удалена, повторный клик по крестику даст новое
    /// `CloseRequested` с тем же `TabId`.
    CloseRequested(TabId),
    /// Двойной клик по вкладке (не по крестику).
    DoubleClicked(TabId),
    /// Вкладка перемещена drag-reorder'ом. К моменту события порядок
    /// [`crate::TabControl::iter`] / [`crate::TabControl::order`] уже
    /// отражает новое состояние — читать порядок можно в том же кадре.
    Reordered(TabId),
    /// Клик по `+` или двойной клик по пустому месту ленты
    /// ([`TabControlConfig::add_on_double_click`]).
    AddRequested,
}

/// Какую вкладку активировать, когда виджет закрывает активную.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum CloseActivation {
    /// Последнюю использованную (MRU) — как в IDE.
    #[default]
    Mru,
    /// Соседа в **визуальном** порядке (прикреплённые — первыми): правого,
    /// а если закрыта последняя — левого. Как в браузерах.
    Neighbor,
}

/// Настройки tab control.
///
/// Все числа проверяются на входе каждого кадра: NaN / ∞ заменяются
/// значением по умолчанию, отрицательные — нулём, `tab_max_width` не
/// меньше `tab_min_width`. Паники от «плохой» конфигурации нет.
#[derive(Clone, Debug, PartialEq)]
pub struct TabControlConfig {
    /// Визуальный стиль: трапеции (по умолчанию) или сегменты
    /// ([`TabStyle::Segmented`], пресет [`Self::segmented`]).
    pub style: TabStyle,
    /// Высота трапеции вкладки (strip выше на полосу-акцент и разделитель).
    pub tab_height: f32,
    pub tab_min_width: f32,
    pub tab_max_width: f32,
    /// Минимальная ширина «прикреплённой» вкладки без учёта скоса
    /// (иконка/первая буква + статус; шире — если иконка не помещается).
    pub pinned_tab_width: f32,
    /// Горизонтальный отступ содержимого вкладки.
    pub tab_padding_h: f32,
    /// Размер крестика.
    pub close_btn_size: f32,
    /// Расстояние от текста до крестика.
    pub close_btn_gap: f32,
    /// Диаметр точки-индикатора статуса.
    pub dot_size: f32,
    /// Высота полосы-акцента под активной вкладкой (см.
    /// [`Self::show_active_underline`]).
    pub accent_bar_h: f32,
    /// Порог движения мыши для начала drag-reorder (поверх порога клика
    /// egui).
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
    /// При `true` запрос закрытия **не** удаляет вкладку и эмиттит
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
    /// Источник заливки вкладки: цвет вкладки или нейтральная поверхность
    /// ([`TabFill`]).
    pub fill: TabFill,
    /// Линия-акцент активной вкладки ([`AccentLine`]). Всё, кроме
    /// [`AccentLine::Underline`], отключает отдельную полосу под вкладкой
    /// (как `show_active_underline = false`): активная вкладка тянется до
    /// низа ленты, разделитель под ней прерывается. С [`TabFill::Colored`]
    /// линия цвета вкладки на заливке того же цвета не видна.
    pub accent_line: AccentLine,
    /// Отступ от верха ленты до верха вкладок, px (по умолчанию 2; у
    /// [`Self::classic`] — 0). Отрицательное значение считается нулём,
    /// нечисловое — умолчанием. Лента выше на эту величину; hit-тест
    /// следует за вкладками.
    pub strip_padding_top: f32,
    /// Ширина AA-кромки заливок вкладок в физических пикселях. `1.0` —
    /// штатное сглаживание egui (по умолчанию). Больше (около `1.5`) —
    /// мягче крутая диагональ при 100 % масштабе: заливка идёт через
    /// собственный меш с кольцом такой ширины.
    pub edge_feather: f32,
    /// Показывать полосу-акцент высотой [`Self::accent_bar_h`] под активной
    /// вкладкой (между низом трапеции и разделителем strip'а). Под
    /// активной разделитель не рисуется — она «перетекает» в контент.
    pub show_active_underline: bool,
    /// Шрифт заголовка (и иконки).
    pub title_font: FontId,
    /// Шрифт бейджа.
    pub badge_font: FontId,
    /// Горячие клавиши без фокуса на ленте: Ctrl+Tab / Ctrl+Shift+Tab
    /// (MRU), Ctrl+PgUp / Ctrl+PgDn (визуальный порядок), Ctrl+W (закрыть
    /// активную). Когда фокус клавиатуры на самой ленте, клавиши работают
    /// всегда; флаг включает их глобально (кроме фокуса в `TextEdit`) —
    /// это решение приложения, поэтому по умолчанию выключено.
    pub keyboard_shortcuts: bool,
    /// Ctrl+1…9 — n-я вкладка (Ctrl+9 — последняя), только при точных
    /// модификаторах (цифра — и по физической клавише, для AZERTY / QWERTZ):
    /// Ctrl+Alt+цифра и Ctrl+Shift+цифра не перехватываются
    /// (Ctrl+Alt — слоты закладок листинга / hex, Ctrl+Shift — приложению).
    /// `false` — цифры не
    /// съедаются вовсе, остальные сочетания работают. По умолчанию `true`;
    /// действует там же, где [`Self::keyboard_shortcuts`].
    pub digit_shortcuts: bool,
    /// Средняя кнопка мыши закрывает вкладку (с учётом `closable`,
    /// [`Self::confirm_close`] / [`Self::defer_close`]).
    pub middle_click_close: bool,
    /// Двойной клик по пустому месту ленты — [`TabAction::AddRequested`].
    /// При [`Self::show_add_button`] `= true` работает всегда.
    pub add_on_double_click: bool,
    /// Кого активировать при закрытии активной вкладки.
    pub close_activation: CloseActivation,
    /// Заголовок встроенной модалки подтверждения закрытия.
    pub confirm_title: String,
    /// Текст модалки; `{title}` заменяется заголовком вкладки.
    pub confirm_text: String,
    /// Кнопка подтверждения закрытия.
    pub confirm_ok: String,
    /// Кнопка отмены.
    pub confirm_cancel: String,
    /// Подпись крестика для экранных дикторов (AccessKit).
    pub close_label: String,
    /// Подпись кнопки `+` (AccessKit).
    pub add_label: String,
    /// Подпись кнопки `▾` (AccessKit и подсказка).
    pub overflow_label: String,
    /// Текст модалки для вкладки со статусом [`TabStatus::Dirty`];
    /// `{title}` заменяется заголовком.
    pub confirm_text_dirty: String,
    /// Превью содержимого вкладки при наведении (`None` — выключено).
    /// Рисуется в [`crate::TabControl::show_with_content`] или
    /// [`crate::TabControl::preview_ui`].
    pub preview: Option<PreviewConfig>,
    /// Пульсация точек `Warning` / `Error` (перерисовка ~30 Гц только пока
    /// такие точки видны).
    pub pulse_status: bool,
    /// Крестик только у активной вкладки и под курсором (≈70 %
    /// непрозрачности; 100 % — при наведении на сам крестик). `false` —
    /// крестик виден всегда.
    pub close_on_hover_only: bool,
    /// Кнопки прокрутки ‹ › по краям ленты при переполнении (удержание —
    /// непрерывная прокрутка).
    pub scroll_buttons: bool,
    /// Скорость прокрутки кнопками ‹ › при удержании, px/с.
    pub scroll_speed: f32,
    /// Анимация появления новой вкладки (ширина и прозрачность).
    pub animate_open: bool,
    /// Длительность появления, с.
    pub open_anim_secs: f32,
    /// Анимация закрытия. При `true` [`TabAction::Closed`] приходит **после**
    /// анимации (вкладка до этого остаётся в [`crate::TabControl`]), поэтому
    /// по умолчанию выключено.
    pub animate_close: bool,
    /// Длительность закрытия, с.
    pub close_anim_secs: f32,
    /// Активировать неактивную вкладку после наведения на столько секунд
    /// (`None` — выключено).
    pub hover_activate_secs: Option<f32>,
    /// Заглушка тела при отсутствии вкладок
    /// ([`crate::TabControl::show_with_content`]).
    pub empty_text: String,
}

impl Default for TabControlConfig {
    /// Умолчание — «IDE + шов»: нейтральные вкладки-поверхности
    /// ([`TabFill::Surface`]), линия-акцент по верху активной
    /// ([`AccentLine::Top`]), высота 22 px, скос и перекрытие по 11 px
    /// (соседи без клиновидных щелей), отступ сверху 2 px, мягкая кромка
    /// 1.5 px. Шов между вкладками включается темой ([`crate::TabTheme::seam`]).
    /// Прежний вид — [`Self::classic`] (+ [`crate::TabTheme::classic`]).
    fn default() -> Self {
        Self {
            fill: TabFill::Surface,
            accent_line: AccentLine::Top,
            tab_height: 22.0,
            skew_px: 11.0,
            overlap_px: 11.0,
            top_corner_radius: 4.0,
            bot_corner_radius: 0.0,
            left_corner_radius: 2.0,
            accent_bar_h: 2.0,
            strip_padding_top: 2.0,
            edge_feather: 1.5,
            title_font: FontId::proportional(12.5),
            show_active_underline: false,
            ..Self::classic()
        }
    }
}

impl TabControlConfig {
    /// Прежний («классический») вид: заливка цветом вкладки
    /// ([`TabFill::Colored`]), полоса-акцент под активной
    /// ([`AccentLine::Underline`]), высота 24 px, скос 18, перекрытие 6,
    /// скругления 6 / 4 / 3, без отступа сверху, шрифт 13 pt, штатная
    /// кромка egui. Вместе с [`crate::TabTheme::classic`] даёт прежние геометрию
    /// и цвета; исправления кромок (клип, полоса под активной, привязка к
    /// пикселям, разделитель pinned) действуют и здесь.
    #[must_use]
    pub fn classic() -> Self {
        Self {
            style: TabStyle::Trapezoid,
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
            fill: TabFill::Colored,
            accent_line: AccentLine::Underline,
            strip_padding_top: 0.0,
            edge_feather: 1.0,
            // Активная подчёркнута снизу полосой своего цвета.
            show_active_underline: true,
            title_font: FontId::proportional(13.0),
            badge_font: FontId::proportional(11.0),
            // Глобальные горячие клавиши — решение приложения.
            keyboard_shortcuts: false,
            digit_shortcuts: true,
            middle_click_close: true,
            add_on_double_click: false,
            close_activation: CloseActivation::Mru,
            confirm_title: "Закрыть вкладку?".to_owned(),
            confirm_text: "Вкладка «{title}» будет закрыта. Продолжить?".to_owned(),
            confirm_ok: "Закрыть".to_owned(),
            confirm_cancel: "Отмена".to_owned(),
            close_label: "Закрыть вкладку".to_owned(),
            add_label: "Новая вкладка".to_owned(),
            overflow_label: "Все вкладки".to_owned(),
            confirm_text_dirty:
                "Во вкладке «{title}» есть несохранённые изменения. Закрыть без сохранения?"
                    .to_owned(),
            preview: None,
            pulse_status: true,
            close_on_hover_only: true,
            scroll_buttons: false,
            scroll_speed: 600.0,
            animate_open: true,
            open_anim_secs: 0.12,
            animate_close: false,
            close_anim_secs: 0.15,
            hover_activate_secs: None,
            empty_text: "Нет вкладок".to_owned(),
        }
    }
}

impl TabControlConfig {
    /// Пресет «лента документов IDE» — то же, что [`Self::default`] (явное
    /// имя для кода, который не должен зависеть от смены умолчаний).
    #[must_use]
    pub fn ide() -> Self {
        Self::default()
    }

    /// Пресет «компактная цветная лента»: заливка цветом вкладки
    /// ([`TabFill::Colored`]), без отдельной линии-акцента
    /// ([`AccentLine::None`] — на заливке того же цвета она всё равно не
    /// видна), высота 22 px, скос и перекрытие по 11 px, отступ сверху 2 px.
    /// Активная тянется до низа ленты и «перетекает» в контент.
    #[must_use]
    pub fn compact() -> Self {
        Self {
            fill: TabFill::Colored,
            accent_line: AccentLine::None,
            tab_height: 22.0,
            skew_px: 11.0,
            overlap_px: 11.0,
            top_corner_radius: 4.0,
            bot_corner_radius: 0.0,
            left_corner_radius: 2.0,
            strip_padding_top: 2.0,
            edge_feather: 1.5,
            title_font: FontId::proportional(12.5),
            show_active_underline: false,
            ..Self::classic()
        }
    }

    /// Пресет «сегментированный переключатель видов»: [`TabStyle::Segmented`],
    /// компактная высота 22 px, без крестиков, `+`, drag-reorder, закрытия
    /// средней кнопкой и анимации появления, без полосы-акцента (активный
    /// сегмент выделен заливкой). Остальное — как у [`Self::classic`] (умолчания
    /// IDE-вида на сегменты не влияют);
    /// поля можно донастроить после вызова.
    ///
    /// Клавиатура — как у любой ленты в фокусе: ←/→ — соседний сегмент
    /// (по кругу), Home/End — первый/последний; фокус ленте дают Tab и
    /// [`crate::TabControl::request_focus`]. AccessKit —
    /// роли `TabList`/`Tab` с признаком «выбран».
    #[must_use]
    pub fn segmented() -> Self {
        Self {
            style: TabStyle::Segmented,
            tab_height: 22.0,
            tab_min_width: 56.0,
            tab_padding_h: 10.0,
            closable: false,
            show_add_button: false,
            drag_reorder: false,
            middle_click_close: false,
            show_active_underline: false,
            animate_open: false,
            top_corner_radius: 4.0,
            ..Self::classic()
        }
    }
}
