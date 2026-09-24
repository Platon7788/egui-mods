//! # egui-window
//!
//! Плавающее tool-window для egui — то, чем `egui::Window` могло бы быть,
//! если бы у него был аккуратный title bar с иконкой, крестиком и кнопкой
//! сворачивания, честные ресайз-хэндлы (углы + грани) и произвольный
//! контент внутри.
//!
//! - **draggable** — тянется за title bar левой кнопкой; double-click по
//!   бару свернёт / раскроет. Окно можно частично увести за край, но
//!   полоса заголовка шириной не меньше 96 px остаётся видна.
//! - **resizable** — все четыре грани и четыре угла; double-click по
//!   SE-углу (штриховка) возвращает `default_size`.
//! - **collapsible** — «свернуть» до одной полоски title bar (`▾`/`▸`).
//! - **maximizable** (opt-in) — кнопка «во весь экран» / «восстановить».
//! - **closable** — × в правом верхнем углу (только при `.open(&mut bool)`),
//!   опционально — `Esc` для верхнего окна ([`WindowPanel::close_on_escape`]).
//! - **snap** (opt-in) — прилипание к краям и к другим `egui-window` при
//!   перетаскивании и ресайзе ([`WindowPanel::snap`]).
//! - **title bar** — иконка, заголовок с `…`, свои кнопки
//!   ([`WindowPanel::title_bar_extra`]), `Response` заголовка в ответе
//!   (контекстное меню).
//! - **z-order** — нажатие на окно поднимает его (это делает сама
//!   `egui::Area`), снаружи — [`WindowPanel::bring_to_front`].
//! - **state** — позиция / размер / свёрнутость хранятся в `ctx.data` по id
//!   окна. Хранится **запрошенный** размер; под экран окно клампится только
//!   при отрисовке. Снимок для своей сериализации —
//!   [`WindowPanel::state`] / [`WindowPanel::set_state`].
//! - **auto_height**, **scroll** — высота по содержимому, прокрутка тела.
//! - **тема и подписи** — [`WindowTheme`], [`WindowLabels`].
//!
//! ## Первый кадр
//!
//! Новая `egui::Area` делает sizing pass (кадр без вывода) и fade-in
//! ~0.1 с — в headless-тестах цвета первых кадров идут с примесью α;
//! проверяйте фигуры начиная со второго-третьего кадра.
//!
//! Внутри — что угодно: `egui_vtable`, `egui_vtree`, форма, график.
//! Виджет только организует «раму», контент рисует потребитель через
//! замыкание в [`WindowPanel::show`].
//!
//! ## Фичи
//!
//! - `serde` — `Serialize`/`Deserialize` для [`WindowState`],
//!   [`WindowTheme`], [`WindowLabels`]; состояние окна кладётся в `ctx.data`
//!   как persisted. Без фичи крейт собирается и при включённом
//!   `egui/persistence` где-то в дереве зависимостей — состояние тогда
//!   хранится как temp.
//!
//! ## Быстрый пример
//!
//! ```rust,ignore
//! use egui_window::WindowPanel;
//!
//! let mut open = true;
//! WindowPanel::new("procmon")
//!     .title("Мониторинг процессов")
//!     .icon("📺")
//!     .open(&mut open)
//!     .default_size([560.0, 480.0])
//!     .min_size([240.0, 120.0])
//!     .show(ctx, |ui| {
//!         ui.horizontal(|ui| { /* поиск, кнопки */ });
//!         // ...тут ваш vtable / контент
//!     });
//! ```

mod geom;
mod paint;
mod resize;
mod snap;
mod state;
mod theme;

pub use state::WindowState;
pub use theme::{WindowLabels, WindowTheme};

use std::borrow::Cow;

use egui::text::TextFormat;
use egui::{
    Context, CornerRadius, FontId, Id, Key, LayerId, Margin, Modifiers, Order, PointerButton, Pos2,
    Rect, Response, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, WidgetType,
};
use egui_mods_core::text;

use geom::{clamp_pos, clamp_size, fit_to_viewport, max_visible, sanitize_limits, sanitize_size};
use state::Geom;
use theme::Palette;

// ─── Константы визуального языка ─────────────────────────────────────

pub(crate) const TITLE_H: f32 = 26.0;
const TITLE_PAD_X: f32 = 10.0;
pub(crate) const CORNER_R: u8 = 6;
/// Зазор между иконкой и заголовком.
const ICON_GAP: f32 = 8.0;

/// Click-таргет кнопки заголовка. Визуальный глиф (крест / стрелка) внутри
/// меньше — рисуется по base_size + hover-скейлу.
const BTN_HIT: f32 = 18.0;
const BTN_GAP: f32 = 6.0;
pub(crate) const RESIZE_HANDLE: f32 = 8.0;

/// Базовые визуальные размеры глифов кнопок (px); на hover — умножаем на
/// [`BTN_HOVER_SCALE`]. Крестик 6.8 px совпадает по «весу» с закрытием
/// таба в `egui-tabs` — единый визуальный язык.
pub(crate) const CLOSE_BASE: f32 = 6.8;
pub(crate) const COLLAPSE_BASE: f32 = 7.0;
pub(crate) const MAXIMIZE_BASE: f32 = 8.0;
pub(crate) const BTN_HOVER_SCALE: f32 = 1.22;

/// Минимальный отступ окна от края области при клампе.
pub(crate) const VIEWPORT_MARGIN: f32 = 4.0;
/// Сколько пикселей title bar-а обязано остаться на экране, когда окно
/// уведено за левый/правый край: кнопки справа занимают ~52 px, остаток —
/// зона захвата, за которую окно возвращают назад.
pub(crate) const KEEP_VISIBLE: f32 = 96.0;
/// Минимальная высота тела под заголовком — нижняя граница `min_size.y`.
pub(crate) const MIN_BODY_H: f32 = 1.0;
/// Позиция первого показа без `default_pos` / `default_pos_centered`.
const DEFAULT_POS: Pos2 = Pos2::new(120.0, 100.0);
const DEFAULT_SIZE: Vec2 = Vec2::new(480.0, 360.0);
/// Отступ тела по умолчанию ([`WindowPanel::body_margin`]).
const DEFAULT_BODY_MARGIN: Margin = Margin::symmetric(10, 8);
const DEFAULT_MIN_SIZE: Vec2 = Vec2::new(180.0, TITLE_H + 40.0);

type TitleBarExtra<'a> = Box<dyn FnOnce(&mut Ui) + 'a>;

/// `static`, а не `&WindowLabels::DEFAULT`: `Cow` не даёт продвинуть
/// константу до `'static`-ссылки.
static DEFAULT_LABELS: WindowLabels = WindowLabels::DEFAULT;

// ─── Строение окна ────────────────────────────────────────────────────

/// Билдер окна.
pub struct WindowPanel<'a> {
    id: Id,
    title: Cow<'a, str>,
    icon: Option<Cow<'a, str>>,
    icon_font: FontId,
    title_font: FontId,
    open: Option<&'a mut bool>,
    collapsed: Option<&'a mut bool>,
    theme: Option<&'a WindowTheme>,
    labels: Option<&'a WindowLabels>,
    title_bar_extra: Option<TitleBarExtra<'a>>,
    draggable: bool,
    resizable: bool,
    collapsible: bool,
    closable: bool,
    maximizable: bool,
    close_on_escape: bool,
    auto_height: bool,
    scroll: bool,
    open_expanded: bool,
    snap: f32,
    default_size: Vec2,
    min_size: Vec2,
    max_size: Option<Vec2>,
    default_pos: Option<Pos2>,
    /// Первый показ — по центру области (см. `default_pos_centered`).
    center_default: bool,
    /// Область, в которой живёт окно; `None` — `ctx.content_rect()`.
    constrain: Option<Rect>,
    /// Показывать мягкую тень.
    shadow: bool,
    /// Внутренний отступ тела ([`WindowPanel::body_margin`]).
    body_margin: Margin,
}

/// Ответ виджета за кадр.
///
/// `#[non_exhaustive]` защищает от SemVer-ломки при добавлении полей.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct WindowResponse<R> {
    /// `false`, если окно закрыли в этом кадре (× или `Esc`) и `*open`
    /// перевели в `false`, либо оно уже было закрыто.
    pub still_open: bool,
    /// Свёрнут ли сейчас (после этого кадра).
    pub collapsed: bool,
    /// Развёрнуто ли во весь экран (после этого кадра).
    pub maximized: bool,
    /// Нарисованный в этом кадре прямоугольник окна (`Rect::ZERO`, если
    /// окно не рисовалось).
    pub rect: Rect,
    /// Пользователь тянет за title bar в этом кадре.
    pub dragged: bool,
    /// Пользователь тянет за resize handle (угол или грань) в этом кадре.
    pub resized: bool,
    /// Указатель над окном, и окно не перекрыто другим слоем.
    pub hovered: bool,
    /// Окно — верхнее среди видимых `egui-window` (по порядку слоёв на
    /// конец прошлого кадра). Прочие `egui::Area`/`egui::Window` не
    /// учитываются. По этому признаку работает `Esc`.
    pub is_top: bool,
    /// `Response` полосы заголовка — например, для
    /// `title.context_menu(..)`. `None`, если окно не рисовалось.
    pub title: Option<Response>,
    /// Значение, которое вернул content-замыкание (`None`, если тело не
    /// рисовалось: окно закрыто или свёрнуто).
    pub inner: Option<R>,
}

/// Что пользователь изменил в этом кадре — сохраняется только это:
/// перетаскивание не фиксирует ширину, урезанную под маленький экран, а
/// `auto_height` не трогает ничего, кроме высоты.
#[derive(Default)]
struct Effects {
    moved: bool,
    resized_by_user: bool,
    reset_size: bool,
    auto_h: Option<f32>,
    toggle_maximize: bool,
    close_clicked: bool,
}

impl<'a> WindowPanel<'a> {
    /// Создать окно с уникальным `id_salt`. Одинаковый salt между кадрами —
    /// одно и то же окно (сохраняется позиция / размер / свёрнутость).
    #[must_use]
    pub fn new(id_salt: impl std::hash::Hash + std::fmt::Debug) -> Self {
        Self {
            id: window_id(id_salt),
            title: Cow::Borrowed(""),
            icon: None,
            icon_font: FontId::proportional(15.0),
            title_font: FontId::proportional(13.5),
            open: None,
            collapsed: None,
            theme: None,
            labels: None,
            title_bar_extra: None,
            draggable: true,
            resizable: true,
            collapsible: true,
            closable: true,
            maximizable: false,
            close_on_escape: false,
            auto_height: false,
            scroll: false,
            open_expanded: true,
            snap: 0.0,
            default_size: DEFAULT_SIZE,
            min_size: DEFAULT_MIN_SIZE,
            max_size: None,
            default_pos: None,
            center_default: false,
            constrain: None,
            shadow: true,
            body_margin: DEFAULT_BODY_MARGIN,
        }
    }

    /// Заголовок. Не влезающий в title bar — обрезается с `…`.
    ///
    /// Раскладка текста в egui требует `String`: `String`/`Cow::Owned`
    /// уходят в неё без копии, `&str` копируется раз за кадр.
    #[must_use]
    pub fn title(mut self, t: impl Into<Cow<'a, str>>) -> Self {
        self.title = t.into();
        self
    }
    /// Глиф / emoji слева от заголовка (про копирование — как у
    /// [`Self::title`]).
    #[must_use]
    pub fn icon(mut self, i: impl Into<Cow<'a, str>>) -> Self {
        self.icon = Some(i.into());
        self
    }
    /// Шрифт заголовка. По умолчанию `FontId::proportional(13.5)`.
    #[must_use]
    pub fn title_font(mut self, font: FontId) -> Self {
        self.title_font = font;
        self
    }
    /// Шрифт иконки — для иконочных шрифтов в именованном семействе
    /// (`FontFamily::Name("material")`). По умолчанию `proportional(15)`.
    #[must_use]
    pub fn icon_font(mut self, font: FontId) -> Self {
        self.icon_font = font;
        self
    }
    /// Открытость окна: при `false` окно не рисуется, × и `Esc` переводят
    /// флаг в `false`. Без этого вызова крестика нет — закрыть окно нечем.
    #[must_use]
    pub fn open(mut self, open: &'a mut bool) -> Self {
        self.open = Some(open);
        self
    }
    /// Свёрнутость под контролем приложения: значение читается перед
    /// отрисовкой и записывается после (кнопка/двойной клик меняют его).
    /// Без этого вызова свёрнутость живёт только в `ctx.data`.
    #[must_use]
    pub fn collapsed(mut self, collapsed: &'a mut bool) -> Self {
        self.collapsed = Some(collapsed);
        self
    }
    /// Цвета окна. По умолчанию [`WindowTheme::DEFAULT`].
    #[must_use]
    pub fn theme(mut self, theme: &'a WindowTheme) -> Self {
        self.theme = Some(theme);
        self
    }
    /// Подписи кнопок для AccessKit. По умолчанию [`WindowLabels::DEFAULT`]
    /// (по-русски).
    #[must_use]
    pub fn labels(mut self, labels: &'a WindowLabels) -> Self {
        self.labels = Some(labels);
        self
    }
    /// Свои виджеты в заголовке — между текстом и штатными кнопками,
    /// раскладка справа налево, по центру полосы. Заголовок обрезается до
    /// них. Клики по ним не тянут окно.
    #[must_use]
    pub fn title_bar_extra(mut self, add: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.title_bar_extra = Some(Box::new(add));
        self
    }
    /// Высота окна — по содержимому (ширина из state). Ресайз по
    /// вертикали отключается. Для HUD и диалогов.
    ///
    /// Тело получает высоту до нижнего края области (и не больше
    /// `max_size.y`), поэтому `ui.available_height()` внутри конечна.
    #[must_use]
    pub fn auto_height(mut self, on: bool) -> Self {
        self.auto_height = on;
        self
    }
    /// Обернуть тело в `ScrollArea` по обеим осям. С `auto_height` окно
    /// растёт по содержимому до края области, дальше — прокрутка.
    #[must_use]
    pub fn scroll(mut self, on: bool) -> Self {
        self.scroll = on;
        self
    }
    /// Разворачивать окно при повторном открытии (`open` false → true).
    /// По умолчанию `true`: закрытое свёрнутым окно не появляется одной
    /// полоской заголовка.
    #[must_use]
    pub fn open_expanded(mut self, on: bool) -> Self {
        self.open_expanded = on;
        self
    }
    /// `Esc` закрывает окно, если оно верхнее среди `egui-window`
    /// ([`WindowResponse::is_top`]) и привязано `.open(&mut bool)`.
    ///
    /// Клавиша обрабатывается **после** содержимого: виджет, поглотивший
    /// `Esc` (`consume_key` — отмена поиска, выделения), побеждает. Окно не
    /// закрывается, если открыт модальный слой (`egui::Modal`, `egui-modal`),
    /// popup, или в прошлом кадре фокус был в поле ввода (первый `Esc`
    /// лишь снимает фокус). Клавиша поглощается — за нажатие закрывается
    /// одно окно. По умолчанию выключено.
    #[must_use]
    pub fn close_on_escape(mut self, on: bool) -> Self {
        self.close_on_escape = on;
        self
    }
    /// Прилипание: при перетаскивании грань окна, а при ресайзе — тянущаяся
    /// грань в пределах `px` от края области или от грани другого видимого
    /// `egui-window` встаёт на неё. `0` (по умолчанию) — выключено.
    #[must_use]
    pub fn snap(mut self, px: f32) -> Self {
        self.snap = egui_mods_core::sanitize::non_negative_or(px, 0.0);
        self
    }
    /// Кнопка «во весь экран» / «восстановить». Развёрнутое окно занимает
    /// всю область (следует за её размером), не тянется и не ресайзится;
    /// прежний прямоугольник хранится в [`WindowState`]. Double-click по
    /// заголовку по-прежнему сворачивает. По умолчанию выключено.
    #[must_use]
    pub fn maximizable(mut self, on: bool) -> Self {
        self.maximizable = on;
        self
    }
    /// Область, в которой живёт окно: кламп позиции, «во весь экран»,
    /// центр по умолчанию, клип рисования. По умолчанию —
    /// `ctx.content_rect()` (весь экран минус safe-area, **без** вычета
    /// панелей): чтобы окна не заезжали под панели, передайте
    /// `ctx.available_rect()` после них.
    #[must_use]
    pub fn constrain_to(mut self, rect: Rect) -> Self {
        self.constrain = Some(rect);
        self
    }

    /// Свернуть/развернуть окно снаружи (например, горячей клавишей),
    /// не держа `&mut bool`. Действует со следующего показа.
    pub fn set_collapsed(ctx: &Context, id_salt: impl std::hash::Hash + std::fmt::Debug, on: bool) {
        let id = window_id(id_salt);
        let mut s = state::load(ctx, id).unwrap_or_default();
        s.collapsed = on;
        state::store(ctx, id, s);
    }

    /// Свёрнуто ли окно; `None` — окно ещё не показывалось (у него нет
    /// геометрии), даже если [`Self::set_collapsed`] уже вызван.
    #[must_use]
    pub fn is_collapsed(
        ctx: &Context,
        id_salt: impl std::hash::Hash + std::fmt::Debug,
    ) -> Option<bool> {
        state::load(ctx, window_id(id_salt))
            .map(WindowState::sanitized)
            .filter(|s| s.pos.is_some())
            .map(|s| s.collapsed)
    }

    /// Снимок сохранённого состояния окна; `None` — ни показов, ни
    /// [`Self::set_state`] ещё не было.
    #[must_use]
    pub fn state(
        ctx: &Context,
        id_salt: impl std::hash::Hash + std::fmt::Debug,
    ) -> Option<WindowState> {
        state::load(ctx, window_id(id_salt)).map(WindowState::sanitized)
    }

    /// Заменить состояние окна (восстановление раскладки). Действует со
    /// следующего `show`; незаданные `pos`/`size` возьмутся из
    /// `default_pos`/`default_size`, позиция под область клампится.
    pub fn set_state(
        ctx: &Context,
        id_salt: impl std::hash::Hash + std::fmt::Debug,
        state: WindowState,
    ) {
        state::store(ctx, window_id(id_salt), state.sanitized());
    }

    /// Поднять окно над остальными (как клик по нему) при ближайшем показе.
    /// Для закрытого окна запрос ждёт открытия: слой не «оживает» заранее и
    /// не отнимает `is_top`/прилипание у видимых окон.
    pub fn bring_to_front(ctx: &Context, id_salt: impl std::hash::Hash + std::fmt::Debug) {
        let id = window_id(id_salt);
        ctx.data_mut(|d| d.insert_temp(front_key(id), true));
    }

    #[must_use]
    pub fn draggable(mut self, on: bool) -> Self {
        self.draggable = on;
        self
    }
    #[must_use]
    pub fn resizable(mut self, on: bool) -> Self {
        self.resizable = on;
        self
    }
    #[must_use]
    pub fn collapsible(mut self, on: bool) -> Self {
        self.collapsible = on;
        self
    }
    /// Показывать × (при привязанном `.open(&mut bool)`). По умолчанию `true`.
    #[must_use]
    pub fn closable(mut self, on: bool) -> Self {
        self.closable = on;
        self
    }
    /// Размер первого показа и сброса double-click-ом по штриховке.
    /// Неконечный или неположительный — `480×360`.
    #[must_use]
    pub fn default_size(mut self, size: impl Into<Vec2>) -> Self {
        self.default_size = size.into();
        self
    }
    /// Нижняя граница ресайза. Нормализуется при `show`: отрицательное — 0,
    /// высота — не меньше полосы заголовка + 1 px, неконечное — `180×66`.
    #[must_use]
    pub fn min_size(mut self, size: impl Into<Vec2>) -> Self {
        self.min_size = size.into();
        self
    }
    /// Верхняя граница ресайза. Меньше `min_size` — подтягивается к нему,
    /// NaN по оси — без ограничения.
    #[must_use]
    pub fn max_size(mut self, size: impl Into<Vec2>) -> Self {
        self.max_size = Some(size.into());
        self
    }
    #[must_use]
    pub fn default_pos(mut self, pos: impl Into<Pos2>) -> Self {
        self.default_pos = Some(pos.into());
        self
    }

    /// При первом показе поставить окно по центру области
    /// ([`Self::constrain_to`], по умолчанию `content_rect`); дальше
    /// позиция берётся из сохранённого состояния. Порядок вызовов билдера
    /// не важен. Явный [`Self::default_pos`] приоритетнее.
    #[must_use]
    pub fn default_pos_centered(mut self) -> Self {
        self.center_default = true;
        self
    }
    /// Внутренний отступ тела (между рамкой и содержимым). По умолчанию
    /// `10×8`; `Margin::ZERO` — содержимое вплотную к рамке и заголовку
    /// (например, лента вкладок `egui-tabs` в окне `egui-dock-lite`).
    #[must_use]
    pub fn body_margin(mut self, margin: impl Into<Margin>) -> Self {
        self.body_margin = margin.into();
        self
    }
    #[must_use]
    pub fn shadow(mut self, on: bool) -> Self {
        self.shadow = on;
        self
    }

    /// Показать. `content` рисует произвольное содержимое внутри окна.
    /// Если `.open(&mut bool)` был вызван и bool == false — окно не рисуется.
    pub fn show<R>(self, ctx: &Context, content: impl FnOnce(&mut Ui) -> R) -> WindowResponse<R> {
        let Self {
            id,
            title,
            icon,
            icon_font,
            title_font,
            open,
            collapsed: collapsed_binding,
            theme,
            labels,
            title_bar_extra,
            draggable,
            resizable,
            collapsible,
            closable,
            maximizable,
            close_on_escape,
            auto_height,
            scroll,
            open_expanded,
            snap,
            default_size,
            min_size,
            max_size,
            default_pos,
            center_default,
            constrain,
            shadow,
            body_margin,
        } = self;
        let (min_size, max_size) = sanitize_limits(min_size, max_size, DEFAULT_MIN_SIZE);
        let default_size = clamp_size(
            sanitize_size(default_size, DEFAULT_SIZE),
            min_size,
            max_size,
        );
        let layer_id = LayerId::new(Order::Middle, id);
        let stored = state::load(ctx, id).map(WindowState::sanitized);

        let is_open = open.as_deref().copied().unwrap_or(true);
        let mut out = WindowResponse {
            still_open: is_open,
            collapsed: stored.is_some_and(|s| s.collapsed),
            maximized: stored.is_some_and(|s| s.maximized),
            rect: Rect::ZERO,
            dragged: false,
            resized: false,
            hovered: false,
            is_top: false,
            title: None,
            inner: None,
        };
        if !is_open {
            // Запомнить, что окно было закрыто — при открытии развернём.
            // Геометрию не пишем: закрытое с первого кадра окно не должно
            // «застолбить» центр экрана текущего размера.
            let mut s = stored.unwrap_or_default();
            if !s.was_closed {
                s.was_closed = true;
                state::store(ctx, id, s);
            }
            return out;
        }
        snap::register(ctx, id);
        if ctx
            .data_mut(|d| d.remove_temp::<bool>(front_key(id)))
            .unwrap_or(false)
        {
            ctx.move_to_top(layer_id);
        }

        // Область окна. `content_rect` — экран минус safe-area; панели он
        // НЕ вычитает — для этого `.constrain_to(ctx.available_rect())`.
        // Кламп ниже — единственный источник правды о позиции: `Area`
        // работает с `constrain(false)`, иначе её кламп «целиком внутрь»
        // расходился бы с нашим «частично за краем».
        let bounds = constrain
            .filter(|r| r.is_finite())
            .unwrap_or_else(|| ctx.content_rect());

        // ── State ───────────────────────────────────────────────
        let mut state = Geom::resolve(stored, default_size, || {
            default_pos.unwrap_or_else(|| {
                if center_default {
                    (bounds.center() - default_size * 0.5).round()
                } else {
                    DEFAULT_POS
                }
            })
        });
        if let Some(c) = collapsed_binding.as_deref() {
            state.collapsed = *c;
        }
        // Повторное открытие — развернуть (в т.ч. поверх флага приложения;
        // он синхронизируется в конце кадра).
        if state.was_closed {
            state.was_closed = false;
            if open_expanded {
                state.collapsed = false;
            }
        }
        state.maximized &= maximizable;
        // Запрошенный размер — под min/max. Под область клампим только
        // «картинку» (draw): иначе окно, впервые показанное на маленьком
        // экране, урезано навсегда.
        state.size = clamp_size(state.size, min_size, max_size);
        let mut draw = state.for_drawing(bounds, auto_height);
        let mut fx = Effects::default();

        let fixed_x = max_size.is_some_and(|m| (m.x - min_size.x).abs() < 0.5);
        let fixed_y = auto_height || max_size.is_some_and(|m| (m.y - min_size.y).abs() < 0.5);
        let theme = theme.unwrap_or(&WindowTheme::DEFAULT);
        let labels = labels.unwrap_or(&DEFAULT_LABELS);
        let show_close = closable && open.is_some();
        let can_move = draggable && !draw.maximized;
        let can_resize = resizable && !draw.maximized && !(fixed_x && fixed_y);
        let requested_h = state.size.y;

        // Поднимать наверх по нажатию `Area` умеет сама
        // (`pointer_pressed_on_area` в egui 0.36).
        egui::Area::new(id)
            .order(Order::Middle)
            .fixed_pos(draw.pos)
            .movable(false)
            // `constrain_to` — ради клипа рисования по области; сам кламп
            // выключаем следующим вызовом (см. выше).
            .constrain_to(bounds)
            .constrain(false)
            .show(ctx, |ui| {
                // AccessKit: окно — узел Role::Window с заголовком. Свой
                // виджет `Area` регистрирует под `id.with("move")`
                // (egui 0.36, `Area::begin`).
                ui.ctx().accesskit_node_builder(id.with("move"), |n| {
                    n.set_role(egui::accesskit::Role::Window);
                    n.set_label(title.as_ref());
                });
                let pal = Palette::resolve(theme, ui.visuals());
                let painter = ui.painter().clone();
                let visible_h = if draw.collapsed { TITLE_H } else { draw.size.y };
                let mut rect =
                    Rect::from_min_size(ui.max_rect().min, Vec2::new(draw.size.x, visible_h));

                // Фон/тень/обводка рисуются ПОСЛЕ содержимого (высота при
                // auto_height известна только тогда) — резервируем слоты.
                let shadow_slot =
                    (shadow && pal.shadow.color.a() > 0).then(|| painter.add(egui::Shape::Noop));
                let body_slot = painter.add(egui::Shape::Noop);

                // ── Title bar ───────────────────────────────────
                let title_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), TITLE_H));
                let title_corners = if draw.collapsed {
                    CornerRadius::same(CORNER_R)
                } else {
                    CornerRadius {
                        nw: CORNER_R,
                        ne: CORNER_R,
                        sw: 0,
                        se: 0,
                    }
                };
                painter.rect_filled(title_rect, title_corners, pal.title_bg);
                if !draw.collapsed {
                    painter.hline(
                        title_rect.x_range(),
                        title_rect.bottom() - 0.5,
                        Stroke::new(1.0, pal.title_separator),
                    );
                }

                // Полоса заголовка кликается всегда (контекстное меню через
                // `WindowResponse::title`), тянется — если можно. Не
                // фокусируемая: Tab не должен останавливаться на ней.
                let sense = if can_move {
                    Sense::CLICK | Sense::DRAG
                } else {
                    Sense::CLICK
                };
                let title_resp = ui.interact(title_rect, id.with("drag"), sense);
                title_resp.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Other, ui.is_enabled(), title.as_ref())
                });
                if can_move {
                    drag_title(
                        ui,
                        &title_resp,
                        id,
                        bounds,
                        snap,
                        visible_h,
                        &mut draw,
                        &mut fx,
                    );
                    out.dragged = fx.moved;
                }
                if collapsible && title_resp.double_clicked() {
                    draw.collapsed = !draw.collapsed;
                }

                // ── Кнопки справа налево: [collapse] [maximize] [close] ─
                let cy = title_rect.center().y;
                let mut right = title_rect.right() - TITLE_PAD_X;
                let mut next_btn = |on: bool| {
                    on.then(|| {
                        let r = Rect::from_center_size(
                            Pos2::new(right - BTN_HIT * 0.5, cy),
                            Vec2::splat(BTN_HIT),
                        );
                        right = r.left() - BTN_GAP;
                        r
                    })
                };
                let close_rect = next_btn(show_close);
                let max_rect = next_btn(maximizable);
                let collapse_rect = next_btn(collapsible);
                let text_left = title_rect.left() + TITLE_PAD_X;
                let mut text_right = right;

                // ── Свои виджеты заголовка ─────────────────────
                if let Some(extra) = title_bar_extra {
                    let slot = Rect::from_min_max(
                        Pos2::new(text_left, title_rect.top()),
                        Pos2::new(text_right, title_rect.bottom()),
                    );
                    if slot.width() > 0.0 {
                        let mut child = ui.new_child(
                            UiBuilder::new()
                                .max_rect(slot)
                                .layout(egui::Layout::right_to_left(egui::Align::Center)),
                        );
                        child.set_clip_rect(slot.intersect(ui.clip_rect()));
                        extra(&mut child);
                        let used = child.min_rect();
                        if used.width() > 0.0 {
                            text_right = used.left() - BTN_GAP;
                        }
                    }
                }

                // ── Иконка + заголовок (обрезаются до кнопок) ──
                let text_painter = painter.with_clip_rect(Rect::from_min_max(
                    title_rect.min,
                    Pos2::new(text_right, title_rect.bottom()),
                ));
                let mut cursor_x = text_left;
                if let Some(icon) = icon {
                    let g = text_painter.layout_no_wrap(icon.into_owned(), icon_font, pal.text);
                    let gw = g.rect.width();
                    // Иконка — по видимым пикселям глифа (mesh_bounds).
                    let y = cy - text::ink_center_y(&g);
                    text_painter.galley(Pos2::new(cursor_x, y), g, pal.text);
                    cursor_x += gw + ICON_GAP;
                }
                let title_w = text_right - cursor_x;
                if !title.is_empty() && title_w > 0.0 {
                    let mut job = text::elided_job(
                        title.into_owned(),
                        TextFormat::simple(title_font, pal.text),
                        title_w,
                    );
                    // Заголовок обрывается на первом `\n` (второй ряд не
                    // влезает в `max_rows = 1` и уходит в многоточие) — так
                    // было и до перехода на общий `elided_job`.
                    job.break_on_newline = true;
                    let g = text_painter.layout_job(job);
                    // Текст — по метрикам шрифта (высота строки), не по
                    // mesh_bounds: иначе «Graph» и «Запросы» (с выносными
                    // элементами и без) стояли бы на разных базовых линиях.
                    let y = cy - text::line_center_y(&g);
                    text_painter.galley(Pos2::new(cursor_x, y), g, pal.text);
                }

                // ── Кнопки ─────────────────────────────────────
                let enabled = ui.is_enabled();
                let button = |r: Rect, name: &str, label: &str| {
                    let resp = ui.interact(r, id.with(name), Sense::click());
                    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
                    if resp.has_focus() {
                        paint::focus_ring(&painter, r, pal.focus);
                    }
                    resp
                };
                let mut btns_hovered = false;
                if let Some(br) = close_rect {
                    let r = button(br, "close", &labels.close);
                    btns_hovered |= r.hovered();
                    paint::close_btn(&painter, br.center(), r.hovered(), pal.close);
                    fx.close_clicked |= r.clicked();
                }
                if let Some(br) = max_rect {
                    let label = if draw.maximized {
                        &labels.restore
                    } else {
                        &labels.maximize
                    };
                    let r = button(br, "maximize", label);
                    btns_hovered |= r.hovered();
                    let color = if r.hovered() {
                        pal.maximize_hover
                    } else {
                        pal.maximize
                    };
                    paint::maximize_btn(&painter, br.center(), draw.maximized, r.hovered(), color);
                    fx.toggle_maximize |= r.clicked();
                }
                if let Some(br) = collapse_rect {
                    let label = if draw.collapsed {
                        &labels.expand
                    } else {
                        &labels.collapse
                    };
                    let r = button(br, "collapse", label);
                    btns_hovered |= r.hovered();
                    let color = if r.hovered() {
                        pal.collapse_hover
                    } else {
                        pal.collapse
                    };
                    paint::collapse_btn(&painter, br.center(), draw.collapsed, r.hovered(), color);
                    if r.clicked() {
                        draw.collapsed = !draw.collapsed;
                    }
                }
                if btns_hovered {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
                } else if out.dragged {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                } else if can_move && title_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }

                // ── Body ────────────────────────────────────────
                if !draw.collapsed {
                    let body_top = rect.top() + TITLE_H;
                    let body_bottom = if auto_height {
                        // Высота заранее неизвестна — даём телу место до
                        // низа области (и не больше max_size): бесконечный
                        // max_rect отдавал содержимому `available_height()
                        // == ∞`, и растягивающиеся виджеты ломали раскладку.
                        let mut b = bounds.bottom() - VIEWPORT_MARGIN;
                        if let Some(m) = max_size {
                            b = b.min(rect.top() + m.y);
                        }
                        b.max(body_top)
                    } else {
                        rect.bottom()
                    };
                    let body_rect = Rect::from_min_max(
                        Pos2::new(rect.left(), body_top),
                        Pos2::new(rect.right(), body_bottom),
                    );
                    let mut body_ui = ui.new_child(
                        UiBuilder::new()
                            .max_rect(body_rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    // Содержимое режется по телу: `new_child` наследует clip
                    // всей Area, и широкая таблица заезжала бы на соседей.
                    body_ui.set_clip_rect(body_rect.intersect(ui.clip_rect()));
                    let inner_frame =
                        egui::Frame::new()
                            .inner_margin(body_margin)
                            .show(&mut body_ui, |ui| {
                                if scroll {
                                    egui::ScrollArea::both()
                                        .id_salt(id.with("scroll"))
                                        .auto_shrink([false, auto_height])
                                        .show(ui, content)
                                        .inner
                                } else {
                                    content(ui)
                                }
                            });
                    out.inner = Some(inner_frame.inner);

                    // auto_height: этот кадр рисуем по фактической высоте
                    // содержимого, чтобы рамка не отставала от него.
                    if auto_height {
                        let h = inner_frame.response.rect.height();
                        let requested =
                            clamp_size(Vec2::new(draw.size.x, TITLE_H + h), min_size, max_size).y;
                        let shown = requested.min(max_visible(bounds).y);
                        rect.max.y = rect.min.y + shown;
                        draw.size.y = shown;
                        // Перерисовка — только если сменилась запрошенная
                        // высота; сравниваем с сохранённой, а не с экранной,
                        // поэтому на крошечном экране цикла нет.
                        if (requested_h - requested).abs() > 0.5 {
                            ui.ctx().request_repaint();
                        }
                        fx.auto_h = Some(requested);
                    }
                }

                // ── Resize ──────────────────────────────────────
                if can_resize && !draw.collapsed {
                    apply_resize(
                        ui,
                        ResizeCtx {
                            id,
                            layer_id,
                            rect,
                            bounds,
                            snap,
                            min_size,
                            max_size,
                            default_size,
                            fixed_x,
                            fixed_y,
                        },
                        &pal,
                        &mut draw,
                        &mut fx,
                    );
                    out.resized = fx.resized_by_user;
                }

                // ── Отложенные фон/тень/обводка по итоговому rect ──
                let final_rect = if draw.collapsed {
                    Rect::from_min_size(rect.min, Vec2::new(rect.width(), TITLE_H))
                } else {
                    rect
                };
                if let Some(slot) = shadow_slot {
                    painter.set(slot, paint::shadow(final_rect, pal.shadow));
                }
                painter.set(
                    body_slot,
                    egui::Shape::rect_filled(final_rect, CornerRadius::same(CORNER_R), pal.body_bg),
                );
                painter.rect_stroke(
                    final_rect,
                    CornerRadius::same(CORNER_R),
                    Stroke::new(1.0, pal.border),
                    StrokeKind::Inside,
                );
                // Размер `Area` берётся из `min_rect` Ui — подгоняем его под
                // итоговую рамку: hit-test, подъём по нажатию и соседи по
                // прилипанию видят то же, что нарисовано (в т.ч. при росте
                // auto_height в этом же кадре).
                ui.expand_to_include_rect(final_rect);
                out.rect = final_rect;
                out.hovered = ui.rect_contains_pointer(final_rect);
                out.title = Some(title_resp);
            });

        // ── Закрытие: × или Esc — после содержимого. ─────────────
        let escape =
            close_on_escape && open.as_deref() == Some(&true) && escape_requested(ctx, layer_id);
        if fx.close_clicked || escape {
            if let Some(o) = open {
                *o = false;
            }
            out.still_open = false;
        }
        state::note_text_focus(ctx);

        // ── Пост-обработка: сохраняем ЗАПРОШЕННОЕ состояние. ───
        if fx.moved || fx.resized_by_user {
            state.pos = draw.pos;
        }
        if fx.resized_by_user {
            state.size = draw.size;
        }
        if fx.reset_size {
            state.size = default_size;
        }
        if let Some(h) = fx.auto_h {
            state.size.y = h;
        }
        if fx.toggle_maximize {
            state.maximized = !state.maximized;
        }
        state.collapsed = draw.collapsed;
        state.size = clamp_size(state.size, min_size, max_size);
        let new = WindowState::from(state);
        // Пишем только изменения: `insert_*` на каждом кадре — лишние
        // аллокации в `IdTypeMap`.
        if stored != Some(new) {
            state::store(ctx, id, new);
        }
        if let Some(c) = collapsed_binding {
            *c = state.collapsed;
        }
        out.collapsed = state.collapsed;
        out.maximized = state.maximized;
        out.is_top = snap::is_top_layer(ctx, layer_id);
        out
    }
}

fn window_id(id_salt: impl std::hash::Hash + std::fmt::Debug) -> Id {
    Id::new(("egui-window", id_salt))
}

fn front_key(id: Id) -> Id {
    id.with("bring_to_front")
}

/// Закрыть ли верхнее окно по `Esc` (вызывается после содержимого).
fn escape_requested(ctx: &Context, layer: LayerId) -> bool {
    ctx.input(|i| i.key_pressed(Key::Escape))
        // Модалка (`egui::Modal`, `egui-modal`) сверху — её `Esc`.
        && ctx.memory(|m| m.top_modal_layer()).is_none()
        // Первый `Esc` из поля ввода только снимает фокус (egui снимает
        // его ещё в `begin_pass`, поэтому смотрим на прошлый кадр).
        && !state::text_focused_last_pass(ctx)
        && !ctx.text_edit_focused()
        && !egui::Popup::is_any_open(ctx)
        && snap::is_top_layer(ctx, layer)
        && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
}

/// Перетаскивание за заголовок: позиция = позиция на нажатии + полный сдвиг
/// указателя, поэтому кламп и прилипание не копятся между кадрами — нет
/// ни мёртвой зоны при возврате от края, ни «залипания». Только левая
/// кнопка: средней кнопкой скроллят/панорамируют.
fn drag_title(
    ui: &Ui,
    resp: &Response,
    id: Id,
    bounds: Rect,
    snap: f32,
    visible_h: f32,
    draw: &mut Geom,
    fx: &mut Effects,
) {
    let start_id = id.with("drag_start");
    if resp.dragged_by(PointerButton::Primary) {
        let start = if resp.drag_started_by(PointerButton::Primary) {
            ui.ctx().data_mut(|d| d.insert_temp(start_id, draw.pos));
            draw.pos
        } else {
            ui.ctx()
                .data(|d| d.get_temp::<Pos2>(start_id))
                .unwrap_or(draw.pos)
        };
        let delta = resp.total_drag_delta().unwrap_or_default();
        let mut r = Rect::from_min_size(start + delta, Vec2::new(draw.size.x, visible_h));
        if snap > 0.0 {
            r = snap::with_neighbours(ui.ctx(), id, |o| snap::snap_move(r, bounds, o, snap));
        }
        draw.pos = clamp_pos(r.min, draw.size.x, bounds);
        fx.moved = true;
    }
    if resp.drag_stopped() {
        ui.ctx().data_mut(|d| d.remove::<Pos2>(start_id));
    }
}

/// Неизменные параметры ресайза за кадр.
struct ResizeCtx {
    id: Id,
    layer_id: LayerId,
    rect: Rect,
    bounds: Rect,
    snap: f32,
    min_size: Vec2,
    max_size: Option<Vec2>,
    default_size: Vec2,
    fixed_x: bool,
    fixed_y: bool,
}

/// Ресайз: как и перетаскивание, от прямоугольника на момент нажатия и
/// полного сдвига указателя (см. [`resize::resize_rect`]).
fn apply_resize(ui: &Ui, c: ResizeCtx, pal: &Palette, draw: &mut Geom, fx: &mut Effects) {
    let input = resize::interact(ui, c.id, c.rect, pal, c.fixed_x, c.fixed_y);
    let start_id = c.id.with("resize_start");
    let current = Rect::from_min_size(draw.pos, draw.size);
    if input.started {
        // Хэндлы выступают за rect Area на 3 px — нажатие там `Area` не
        // видит и сама окно не поднимает.
        ui.ctx().move_to_top(c.layer_id);
        ui.ctx().data_mut(|d| d.insert_temp(start_id, current));
    }
    if input.reset {
        fx.reset_size = true;
        draw.size = fit_to_viewport(c.default_size, c.bounds);
    } else if let Some((edges, delta)) = input.active {
        let start = ui
            .ctx()
            .data(|d| d.get_temp::<Rect>(start_id))
            .unwrap_or(current);
        let r = resize::resize_rect(start, edges, delta, c.min_size, c.max_size, c.bounds, |r| {
            if c.snap > 0.0 {
                snap::with_neighbours(ui.ctx(), c.id, |o| {
                    snap::snap_edges(r, edges, c.bounds, o, c.snap)
                })
            } else {
                r
            }
        });
        draw.size = r.size();
        draw.pos = clamp_pos(r.min, r.width(), c.bounds);
        fx.resized_by_user = true;
    }
    if input.stopped {
        ui.ctx().data_mut(|d| d.remove::<Rect>(start_id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "serde")]
    #[test]
    fn public_state_theme_and_labels_are_serde() {
        fn assert_serde<T: serde::Serialize + serde::de::DeserializeOwned>() {}
        assert_serde::<WindowState>();
        assert_serde::<WindowTheme>();
        assert_serde::<WindowLabels>();
    }

    #[test]
    fn unchanged_state_is_not_rewritten_each_frame() {
        let ctx = Context::default();
        let frame = || {
            let mut raw = egui::RawInput::default();
            raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)));
            ctx.run_ui(raw, |ui| {
                WindowPanel::new("still").show(ui.ctx(), |ui| ui.label("x"));
            })
            .drop_without_applying_deltas();
        };
        for _ in 0..3 {
            frame();
        }
        state::STORES.with(|c| c.set(0));
        for _ in 0..5 {
            frame();
        }
        assert_eq!(
            state::STORES.with(std::cell::Cell::get),
            0,
            "без изменений не пишем"
        );
    }

    #[test]
    fn default_limits_are_already_normal() {
        let (min, max) = sanitize_limits(DEFAULT_MIN_SIZE, None, DEFAULT_MIN_SIZE);
        assert_eq!((min, max), (DEFAULT_MIN_SIZE, None));
    }
}
