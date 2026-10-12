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
mod gesture;
mod header;
mod paint;
mod resize;
mod show;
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
use egui_mods_core::{chrome, text};

use geom::{clamp_size, fit_to_viewport, max_visible, sanitize_limits, sanitize_size};
use state::Geom;
use theme::Palette;

// ─── Константы визуального языка ─────────────────────────────────────

pub(crate) const TITLE_H: f32 = chrome::TITLE_H;
const TITLE_PAD_X: f32 = chrome::TITLE_PAD_X;
/// Радиус скругления окна по умолчанию (логические points) — значение
/// [`WindowTheme::corner_radius`] в [`WindowTheme::DEFAULT`]. Потребитель,
/// скругляющий внутренние полосы по рамке окна, берёт радиус из темы
/// (`theme.corner_radius`), а эту константу — как значение по умолчанию.
pub const CORNER_RADIUS: u8 = chrome::CORNER_RADIUS;
/// Потолок радиуса: половина высоты заголовка.
pub(crate) const MAX_CORNER_RADIUS: u8 = chrome::MAX_CORNER_RADIUS;
/// Зазор между иконкой и заголовком.
const ICON_GAP: f32 = chrome::ICON_GAP;

/// Click-таргет кнопки заголовка. Визуальный глиф (крест / стрелка) внутри
/// меньше — рисуется по base_size + hover-скейлу.
const BTN_HIT: f32 = chrome::BTN_HIT;
const BTN_GAP: f32 = chrome::BTN_GAP;
pub(crate) const RESIZE_HANDLE: f32 = 8.0;

/// Базовые визуальные размеры глифов кнопок (px); на hover — умножаем на
/// [`BTN_HOVER_SCALE`]. Крестик 6.8 px совпадает по «весу» с закрытием
/// таба в `egui-tabs` — единый визуальный язык.
pub(crate) const COLLAPSE_BASE: f32 = 7.0;
pub(crate) const MAXIMIZE_BASE: f32 = 8.0;
pub(crate) const BTN_HOVER_SCALE: f32 = chrome::BTN_HOVER_SCALE;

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
    body_frame: bool,
    /// Вернуть восстановленное окно целиком в область ([`WindowPanel::fit_restored`]).
    fit_restored: bool,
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
    /// Успешное завершение primary-тяги заголовка; отмена не является finish.
    pub drag_finished: bool,
    /// Успешное завершение primary-ресайза, в том числе с финальным delta.
    pub resize_finished: bool,
    /// Незавершённая тяга отменена; последняя запрошенная геометрия сохранена.
    pub drag_cancelled: bool,
    /// Незавершённый ресайз отменён; это не успешный finish.
    pub resize_cancelled: bool,
    /// Раскладка изменилась в этом кадре — единая точка «сохранить раскладку
    /// сейчас»: жест завершён или отменён (`drag_finished`, `resize_finished`,
    /// `drag_cancelled`, `resize_cancelled`), пользователь свернул / развернул
    /// окно (кнопка, двойной клик, меню `…`), развернул во весь экран или
    /// восстановил, сбросил размер двойным кликом по штриховке или закрыл
    /// окно (× или Esc — меняется `was_closed` снимка).
    /// Программное [`WindowPanel::set_state`] / [`WindowPanel::set_collapsed`],
    /// значение `.collapsed(&mut bool)` от приложения и промежуточные кадры
    /// тяги (`dragged`/`resized`) флаг не поднимают.
    pub layout_changed: bool,
    /// Запрошенная геометрия после ввода, без урезания под viewport.
    /// При maximize сохраняет прежний restore-прямоугольник.
    pub requested_state: WindowState,
    /// Указатель над окном, и окно не перекрыто другим слоем.
    pub hovered: bool,
    /// Окно — верхнее среди живых зарегистрированных `egui-window` по
    /// физическому порядку слоёв. egui применяет `move_to_top` в конце
    /// прохода; этот callback не предсказывает будущий порядок.
    /// Прочие `egui::Area`/`egui::Window` не учитываются. Маршрут `Esc`
    /// отдельно учитывает primary-нажатие перед клавишей в текущем вводе.
    pub is_top: bool,
    /// `Response` полосы заголовка — например, для
    /// `title.context_menu(..)`. `None`, если окно не рисовалось.
    pub title: Option<Response>,
    /// Значение, которое вернул content-замыкание (`None`, если тело не
    /// рисовалось: окно закрыто или свёрнуто).
    pub inner: Option<R>,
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
            body_frame: false,
            fit_restored: false,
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
    /// Размер при show ограничен 1..128 points; NaN/∞/неположительный — default.
    /// Семейство сохраняется и должно быть зарегистрировано в Context.
    #[must_use]
    pub fn title_font(mut self, font: FontId) -> Self {
        self.title_font = font;
        self
    }
    /// Шрифт иконки — для иконочных шрифтов в именованном семействе
    /// (`FontFamily::Name("material")`). По умолчанию `proportional(15)`.
    /// Size нормализуется как title_font, но fallback 15 points.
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
    /// `Esc` закрывает окно с `.open(&mut bool)`: последнее primary-нажатие
    /// перед первым подходящим `Esc` направляет его в попавшее под указатель
    /// живое зарегистрированное окно; иначе берётся верхнее `egui-window`.
    /// Более позднее нажатие не меняет адресат более раннего `Esc`.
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
        let id = window_id(id_salt);
        let scoped = state::scope(ctx, id);
        let _ = gesture::cancel(ctx, scoped);
        state::store(ctx, id, state.sanitized());
        // Метка для `fit_restored`: действует до первого движения пользователем.
        ctx.data_mut(|d| d.insert_temp(fit_key(scoped), true));
    }

    /// Слой окна в текущем viewport — тот же, что рисует [`Self::show`]. Для
    /// запросов к `Memory` (`area_rect`, порядок слоёв) без пересборки
    /// внутреннего id. Нужен `ctx`: id окна зависит от viewport.
    #[must_use]
    pub fn layer_id(ctx: &Context, id_salt: impl std::hash::Hash + std::fmt::Debug) -> LayerId {
        layer_of(ctx, window_id(id_salt))
    }

    /// Нарисованный прямоугольник окна по `id_salt` вне [`Self::show`];
    /// `None` — окно ещё не показывалось в этом viewport или забыто
    /// [`Self::forget`]. Совпадает с [`WindowResponse::rect`] последнего
    /// показа с точностью до округления UI (1/32 px; у свёрнутого окна —
    /// полоса заголовка) и остаётся таким же у скрытого окна.
    #[must_use]
    pub fn drawn_rect(
        ctx: &Context,
        id_salt: impl std::hash::Hash + std::fmt::Debug,
    ) -> Option<Rect> {
        let id = window_id(id_salt);
        // egui держит память области до удаления viewport — после `forget`
        // без своего состояния окна прямоугольник был бы устаревшим.
        state::load(ctx, id)?;
        let layer = layer_of(ctx, id);
        ctx.memory(|m| m.area_rect(layer.id))
    }

    /// Прямоугольник крестика закрытия по итогам последнего кадра (как
    /// `Modal::close_button_rect` в `egui-modal`): тот же, что рисуется и
    /// кликается, — для тестов приложения. `None`, если окно в последнем
    /// кадре не рисовалось (не показывалось, скрыто `open(false)`), без
    /// крестика (`closable(false)` или нет `open`) либо заголовок слишком
    /// узок и кнопки свёрнуты в меню действий.
    #[must_use]
    pub fn close_button_rect(
        ctx: &Context,
        id_salt: impl std::hash::Hash + std::fmt::Debug,
    ) -> Option<Rect> {
        let layer = layer_of(ctx, window_id(id_salt));
        // Ответ крестика живёт ещё кадр после скрытия окна — проверяем слой.
        ctx.memory(|m| m.areas().visible_last_frame(&layer))
            .then(|| ctx.read_response(layer.id.with("close")).map(|r| r.rect))
            .flatten()
    }

    /// Навсегда забыть окно в текущем viewport, вернув прежний snapshot.
    /// Удаляет состояние окна, transient-тягу, bring-to-front и регистрацию.
    /// Обычное закрытие сохраняет раскладку; host-owned state содержимого
    /// с произвольными ключами приложение удаляет само.
    pub fn forget(
        ctx: &Context,
        id_salt: impl std::hash::Hash + std::fmt::Debug,
    ) -> Option<WindowState> {
        let logical = window_id(id_salt);
        let previous = state::load(ctx, logical).map(WindowState::sanitized);
        let id = state::scope(ctx, logical);
        let _ = gesture::cancel(ctx, id);
        snap::unregister(ctx, id);
        ctx.data_mut(|d| {
            d.remove::<WindowState>(id);
            d.remove::<bool>(front_key(id));
            d.remove::<bool>(fit_key(id));
        });
        egui::Popup::close_id(ctx, id.with("overflow").with("popup"));
        previous
    }

    /// Поднять окно над остальными (как клик по нему) при ближайшем показе.
    /// Для закрытого окна запрос ждёт открытия: слой не «оживает» заранее и
    /// не отнимает `is_top`/прилипание у видимых окон.
    pub fn bring_to_front(ctx: &Context, id_salt: impl std::hash::Hash + std::fmt::Debug) {
        let id = state::scope(ctx, window_id(id_salt));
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
    /// (например, лента вкладок `egui-tabs` в окне `egui-docking`).
    #[must_use]
    pub fn body_margin(mut self, margin: impl Into<Margin>) -> Self {
        self.body_margin = margin.into();
        self
    }
    /// Внутренняя рамка ниже заголовка. По умолчанию выключена.
    /// Theme inset — снаружи рамки; theme padding добавляется к body_margin
    /// внутри неё. Геометрия ограничена фактически доступным телом.
    #[must_use]
    pub fn body_frame(mut self, on: bool) -> Self {
        self.body_frame = on;
        self
    }

    /// Опция: окно, восстановленное через [`Self::set_state`], целиком
    /// помещается в область ([`Self::constrain_to`], по умолчанию
    /// `content_rect`). Без неё позиция клампится мягко (виден заголовок
    /// и ≥ 96 px его ширины), и окно со снимка с большего монитора может
    /// стоять почти всё за краем. С опцией со следующего показа окно
    /// сдвигается внутрь, а размер ужимается, только если оно больше области.
    ///
    /// Запрошенное состояние ([`Self::state`], `requested_state`) при этом не
    /// меняется: на другом мониторе окно вернётся на место снимка. Сдвиг
    /// держится, пока пользователь сам не двинет или не растянет окно, и
    /// не запрашивает перерисовок. По умолчанию выключено (поведение прежнее).
    #[must_use]
    pub fn fit_restored(mut self, on: bool) -> Self {
        self.fit_restored = on;
        self
    }

    #[must_use]
    pub fn shadow(mut self, on: bool) -> Self {
        self.shadow = on;
        self
    }
}

fn window_id(id_salt: impl std::hash::Hash + std::fmt::Debug) -> Id {
    Id::new(("egui-window", id_salt))
}

/// Слой окна: единственное место, где строится `LayerId` (id с учётом viewport).
pub(crate) fn layer_of(ctx: &Context, logical: Id) -> LayerId {
    LayerId::new(Order::Middle, state::scope(ctx, logical))
}

fn front_key(id: Id) -> Id {
    id.with("bring_to_front")
}

/// Метка «окно восстановлено через `set_state`, подогнать под область».
fn fit_key(id: Id) -> Id {
    id.with("fit_restored")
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
        let rig = egui_test_rig::Rig::new([800.0, 600.0]).warmed_up();
        let frame = || {
            rig.frame(Vec::new(), |ui| {
                WindowPanel::new("still").show(ui.ctx(), |ui| ui.label("x"));
            });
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
