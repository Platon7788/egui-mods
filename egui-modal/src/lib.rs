//! # egui-modal
//!
//! Аккуратное модальное окно для egui. Штатный `egui::Modal` рисует
//! «голую» рамку: без иконки, без набора кнопок, без хоткеев. Здесь —
//! карточка с тенью и радиусом, полупрозрачная подложка, автопозиционирование
//! по центру, focus trap, хоткеи (Enter — primary, Esc — отмена),
//! прокрутка высокого содержимого с всегда видимым футером, необязательный
//! крестик, состояние «занято», плавное появление и тема
//! ([`ModalTheme`]).
//!
//! ## Быстрый пример
//!
//! ```rust,no_run
//! # use egui_modal::{Modal, ModalIcon, ButtonKind, ModalAction};
//! # let ctx: egui::Context = egui::Context::default();
//! # let mut open = true;
//! let out = Modal::new("confirm_delete")
//!     .title("Удалить объект?")
//!     .icon(ModalIcon::Question)
//!     .open(&mut open)
//!     .show(&ctx, |ui, m| {
//!         ui.label("Это действие нельзя отменить.");
//!         m.footer(
//!             |ui, s| {
//!                 let _ = s.button(ui, "Отмена", ButtonKind::Default).cancel();
//!             },
//!             |ui, s| {
//!                 let _ = s.button(ui, "Удалить", ButtonKind::Danger).primary();
//!             },
//!         );
//!     });
//! match out.action {
//!     Some(ModalAction::Primary) => { /* удалить */ }
//!     Some(_) => { /* отмена или закрытие */ }
//!     None => {}
//! }
//! ```
//!
//! ## Диалоги с решением
//!
//! `close_on_backdrop` по умолчанию `false`: промах мышью не должен терять
//! решение пользователя. Для диалога с решением добавьте
//! `.close_button(true)` (явный крестик); `.close_on_backdrop(true)`
//! включайте для лёгких информационных модалок (палитра команд, отчёт) —
//! клик мимо карточки закроет её как `Dismissed(Backdrop)`.
//!
//! ## Клавиши и порядок отрисовки
//!
//! egui раздаёт ввод в порядке отрисовки: код, нарисованный **до** модалки
//! в том же кадре, видит Enter/Esc раньше неё. Рисуйте модалки в начале
//! кадра или глушите свои хоткеи, пока [`is_blocking`] возвращает `true`.

mod theme;

pub use theme::{ButtonColors, CLOSE_RED, ModalHeader, ModalTheme};

use std::sync::Arc;

use egui_mods_core::chrome;
use egui_mods_core::sanitize::non_negative_or;
use egui_mods_core::stack;

use egui::{
    Align, Align2, Color32, Context, CornerRadius, Event, FontId, Frame, Galley, Id, Key, Layout,
    Margin, Response, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};

/// Тип иконки заголовка. Рисуем сами, чтобы не тянуть шрифтовые зависимости.
#[non_exhaustive]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ModalIcon {
    Info,
    Success,
    Warning,
    Error,
    Question,
}

/// Тип кнопки — определяет цвет и реакцию на Enter.
#[non_exhaustive]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    /// Обычная нейтральная кнопка.
    Default,
    /// Основное действие — акцентный цвет, Enter триггерит.
    Primary,
    /// Опасное действие — цвет `danger`; Enter **не** триггерит (нужен явный
    /// клик), пока не включено [`Modal::enter_confirms_danger`].
    Danger,
}

/// Какую кнопку сфокусировать при открытии.
#[non_exhaustive]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum InitialFocus {
    /// По умолчанию: «Отмена», если основное действие — [`ButtonKind::Danger`]
    /// (Enter/Space тогда безопасно отменяют); иначе фокус не ставится и
    /// Enter жмёт primary.
    #[default]
    Auto,
    /// Кнопка `.primary()`.
    Primary,
    /// Кнопка `.cancel()`.
    Cancel,
    /// Не трогать фокус.
    None,
}

/// Чем закончилась модалка в этом кадре (одно действие на кадр).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ModalAction {
    /// Кнопка `.primary()` — кликом, Enter'ом или Enter/Space в фокусе.
    Primary,
    /// Кнопка `.cancel()`.
    Cancel,
    /// Закрыта без кнопки.
    Dismissed(DismissReason),
}

impl ModalAction {
    /// Отмена в любом виде: [`Self::Cancel`] или [`Self::Dismissed`]
    /// (Esc, фон, крестик, [`Modal::close`]).
    #[must_use]
    pub fn is_cancel(self) -> bool {
        matches!(self, Self::Cancel | Self::Dismissed(_))
    }
}

/// Как модалку закрыли без кнопки.
#[non_exhaustive]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DismissReason {
    /// Esc.
    Escape,
    /// Клик по затемнению.
    Backdrop,
    /// Крестик в заголовке.
    CloseButton,
    /// [`Modal::close`].
    Programmatic,
}

/// Есть ли на экране модальный слой (по итогам прошлого кадра) — egui или
/// этого крейта.
///
/// Ввод раздаётся в порядке отрисовки, и код, нарисованный до модалки,
/// видит её Enter/Esc. Глушите по этому флагу свои хоткеи или рисуйте
/// модалки раньше остального UI.
#[must_use]
pub fn is_blocking(ctx: &Context) -> bool {
    ctx.memory(|m| m.top_modal_layer().is_some())
}

/// Билдер модального окна.
pub struct Modal<'a> {
    id: Id,
    title: Option<String>,
    icon: Option<ModalIcon>,
    title_icon: Option<(String, FontId)>,
    open: Option<&'a mut bool>,
    width: f32,
    max_width: f32,
    max_height: Option<f32>,
    close_on_backdrop: bool,
    close_on_escape: bool,
    enter_when_typing: bool,
    esc_when_typing: bool,
    enter_confirms_danger: bool,
    close_button: bool,
    close_label: String,
    busy: bool,
    fade: bool,
    initial_focus: InitialFocus,
    theme: Option<ModalTheme>,
}

impl<'a> Modal<'a> {
    /// Создать модалку с уникальным `id_salt` (обычно строка «purpose»).
    ///
    /// Две модалки с одним `id_salt` в одном кадре делят состояние и слой —
    /// так делать нельзя (egui не отличит их друг от друга). `Debug` нужен
    /// `egui::Id::new` (отладочные предупреждения о коллизии id).
    #[must_use]
    pub fn new(id_salt: impl std::hash::Hash + std::fmt::Debug) -> Self {
        Self {
            id: base_id(id_salt),
            title: None,
            icon: None,
            title_icon: None,
            open: None,
            width: 380.0,
            max_width: 560.0,
            max_height: None,
            close_on_backdrop: false,
            close_on_escape: true,
            enter_when_typing: false,
            esc_when_typing: false,
            enter_confirms_danger: false,
            close_button: false,
            close_label: "Закрыть".to_owned(),
            busy: false,
            fade: true,
            initial_focus: InitialFocus::Auto,
            theme: None,
        }
    }

    /// Id крестика закрытия модалки с этим `id_salt` — для
    /// `ctx.read_response(..)` в тестах приложения. Крестик рисуется только
    /// при [`Self::close_button`].
    #[must_use]
    pub fn close_button_id(id_salt: impl std::hash::Hash + std::fmt::Debug) -> Id {
        close_id(card_id(base_id(id_salt)))
    }

    /// Прямоугольник крестика закрытия по итогам последнего кадра; `None`,
    /// если крестик не рисовался (нет [`Self::close_button`], модалка закрыта).
    #[must_use]
    pub fn close_button_rect(
        ctx: &Context,
        id_salt: impl std::hash::Hash + std::fmt::Debug,
    ) -> Option<egui::Rect> {
        ctx.read_response(Self::close_button_id(id_salt))
            .map(|r| r.rect)
    }

    /// Прямоугольник карточки по итогам последнего кадра; `None`, если
    /// модалка в нём не рисовалась (ещё не открывалась или уже закрыта и
    /// затухание кончилось) — устаревший прямоугольник не возвращается.
    #[must_use]
    pub fn card_rect(
        ctx: &Context,
        id_salt: impl std::hash::Hash + std::fmt::Debug,
    ) -> Option<egui::Rect> {
        let id = card_id(base_id(id_salt));
        let layer = egui::LayerId::new(egui::Order::Foreground, id);
        let drawn = ctx.memory(|m| m.areas().visible_last_frame(&layer));
        drawn.then(|| ctx.memory(|m| m.area_rect(id))).flatten()
    }

    /// Закрыть модалку с этим `id_salt` программно — например, по событию
    /// извне. Сработает при ближайшем `show` (в этом или следующем кадре):
    /// привязанный `bool` станет `false`, `action` —
    /// `Dismissed(Programmatic)`.
    pub fn close(ctx: &Context, id_salt: impl std::hash::Hash + std::fmt::Debug) {
        let base = base_id(id_salt);
        let state_id = card_id(base).with("state");
        let shown = ctx.data(|d| d.get_temp::<ModalState>(state_id));
        let request = CloseRequest {
            viewport: ctx.viewport_id(),
            frame: ctx.cumulative_frame_nr(),
            opening: shown
                .filter(|st| st.last_frame.is_some())
                .map(|st| st.opening),
        };
        ctx.data_mut(|d| d.insert_temp(close_request_id(base), request));
        // Внешний запрос может прийти, когда реактивный native loop спит.
        // Сначала публикуем запрос, затем будим следующий show — и в том окне,
        // где модалка: оно может быть не текущим.
        ctx.request_repaint();
        if let Some(viewport) = shown.and_then(|st| st.viewport)
            && viewport != ctx.viewport_id()
        {
            ctx.request_repaint_of(viewport);
        }
    }

    /// Привязать состояние открытости к внешнему `bool`. Esc, клик по фону,
    /// крестик ([`Self::close_button`]), [`Self::close`] и кнопки
    /// `.primary()`/`.cancel()` поставят его в `false`.
    #[must_use]
    pub fn open(mut self, open: &'a mut bool) -> Self {
        self.open = Some(open);
        self
    }

    /// Заголовок. Длинный переносится по ширине карточки. Он же — имя
    /// диалога для AccessKit.
    #[must_use]
    pub fn title(mut self, t: impl Into<String>) -> Self {
        self.title = Some(t.into());
        self
    }

    #[must_use]
    pub fn icon(mut self, i: ModalIcon) -> Self {
        self.icon = Some(i);
        self
    }

    /// Целевая ширина карточки (высота — auto). По умолчанию 380 px.
    ///
    /// Итоговая ширина дополнительно ограничена [`Self::max_width`] и
    /// шириной экрана за вычетом полей: на узком окне карточка сжимается,
    /// а не уезжает за край.
    #[must_use]
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }

    #[must_use]
    pub fn max_width(mut self, w: f32) -> Self {
        self.max_width = w;
        self
    }

    /// Потолок высоты карточки. По умолчанию — высота экрана минус поля; он
    /// же ограничивает и явное значение. NaN, бесконечность и значения
    /// меньше минимума заменяются безопасными.
    ///
    /// Тело карточки, не влезающее под потолок, **прокручивается**
    /// (`ScrollArea`); заголовок и футер ([`ModalMediator::footer`])
    /// остаются на месте. Кнопки, нарисованные прямо в теле через
    /// [`ModalMediator::button`], прокручиваются вместе с ним — держите
    /// действия в футере.
    #[must_use]
    pub fn max_height(mut self, h: f32) -> Self {
        self.max_height = Some(h);
        self
    }

    /// Закрывать модалку по клику вне карточки (`Dismissed(Backdrop)`).
    /// По умолчанию — нет: промах мышью не должен терять решение
    /// пользователя. Включайте для лёгких модалок без решения (палитра
    /// команд, отчёт).
    #[must_use]
    pub fn close_on_backdrop(mut self, on: bool) -> Self {
        self.close_on_backdrop = on;
        self
    }

    /// Закрывать по Esc. По умолчанию — да.
    ///
    /// Esc обрабатывается только у **верхней** модалки, не в кадре её
    /// открытия и только если не открыт ни один popup (Esc сначала закрывает
    /// выпадающий список внутри карточки). Клавиша потребляется
    /// (`InputState::consume_key`) — код, нарисованный после модалки, её не
    /// увидит.
    #[must_use]
    pub fn close_on_escape(mut self, on: bool) -> Self {
        self.close_on_escape = on;
        self
    }

    /// Показать крестик закрытия в правом углу заголовка. По умолчанию — нет.
    ///
    /// Цвет — [`ModalTheme::close`] (по умолчанию общий для workspace
    /// `rgb(220, 90, 90)`), 7 px, без подложки, +20 % яркости при
    /// наведении. Клик — `Dismissed(CloseButton)`.
    #[must_use]
    pub fn close_button(mut self, on: bool) -> Self {
        self.close_button = on;
        self
    }

    /// Доступное имя крестика ([`Self::close_button`]) для экранного
    /// диктора. По умолчанию — «Закрыть».
    #[must_use]
    pub fn close_label(mut self, label: impl Into<String>) -> Self {
        self.close_label = label.into();
        self
    }

    /// Разрешить Enter как «primary», когда фокус в текстовом поле карточки.
    ///
    /// По умолчанию `false`: `TextEdit` оставляет Enter себе, и набор текста
    /// не закрывает диалог. Включайте, если в карточке однострочное поле и
    /// Enter должен означать «подтвердить».
    #[must_use]
    pub fn enter_when_typing(mut self, on: bool) -> Self {
        self.enter_when_typing = on;
        self
    }

    /// Закрывать по Esc, даже когда фокус в текстовом поле карточки.
    ///
    /// По умолчанию `false`: первый Esc только снимает фокус с поля
    /// (стандарт egui), второй — закрывает диалог. Так случайный Esc не
    /// теряет набранный текст.
    #[must_use]
    pub fn esc_when_typing(mut self, on: bool) -> Self {
        self.esc_when_typing = on;
        self
    }

    /// Разрешить Enter подтверждать `.primary()` вида
    /// [`ButtonKind::Danger`]. По умолчанию нет — опасное действие только
    /// явным кликом (или Enter/Space на кнопке в фокусе).
    #[must_use]
    pub fn enter_confirms_danger(mut self, on: bool) -> Self {
        self.enter_confirms_danger = on;
        self
    }

    /// Состояние «занято» (идёт операция): в заголовке крутится спиннер,
    /// кнопки модалки выключены, Esc, клик по фону, крестик и Enter не
    /// действуют. [`Self::close`] работает.
    #[must_use]
    pub fn busy(mut self, on: bool) -> Self {
        self.busy = on;
        self
    }

    /// Плавное появление и исчезновение (по умолчанию — да, длительность —
    /// [`ModalTheme::fade_time`]).
    ///
    /// Исчезновение видно, если после закрытия `show` продолжают вызывать с
    /// `open(&mut false)`: карточка дорисовывается ещё `fade_time` секунд
    /// без ввода (содержимое при этом вызывается). Кто вызывает `show`
    /// только пока открыто, увидит лишь появление.
    #[must_use]
    pub fn fade(mut self, on: bool) -> Self {
        self.fade = on;
        self
    }

    /// Какую кнопку сфокусировать при открытии (см. [`InitialFocus`]).
    /// Кнопка в фокусе обведена кольцом [`ModalTheme::focus_ring`], Enter и
    /// Space нажимают её.
    #[must_use]
    pub fn initial_focus(mut self, f: InitialFocus) -> Self {
        self.initial_focus = f;
        self
    }

    /// Иконка-глиф в заголовке — символ шрифта `font` (например, Material
    /// Icons), цвета заголовка [`ModalTheme::title_color`]. Рисуется перед
    /// заголовком в обоих видах ([`ModalHeader`]); вместе с [`Self::icon`]
    /// стоит правее круглой иконки.
    #[must_use]
    pub fn title_icon(mut self, glyph: impl Into<String>, font: FontId) -> Self {
        self.title_icon = Some((glyph.into(), font));
        self
    }

    /// Тема модалки. По умолчанию — [`ModalTheme::from_visuals`] активного
    /// стиля.
    #[must_use]
    pub fn theme(mut self, theme: &ModalTheme) -> Self {
        self.theme = Some(theme.clone());
        self
    }

    /// Отрисовать. `content` рисует тело и кнопки (через
    /// [`ModalMediator::button`] / [`ModalMediator::footer`]).
    ///
    /// Возвращает [`ModalOutcome`]: что произошло и открыта ли модалка.
    pub fn show<R>(
        mut self,
        ctx: &Context,
        content: impl FnOnce(&mut Ui, &mut ModalMediator) -> R,
    ) -> ModalOutcome<R> {
        // Галочка `ModalIcon::Success` — из шрифта egui-icons.
        egui_icons::install(ctx);
        let mut outcome: ModalOutcome<R> = ModalOutcome::empty();
        let now = ctx.cumulative_frame_nr();
        let card_id = card_id(self.id);
        let layer = egui::LayerId::new(egui::Order::Foreground, card_id);
        let state_id = card_id.with("state");
        let mut st: ModalState = ctx.data(|d| d.get_temp(state_id)).unwrap_or_default();

        let mut open_ref = self.open.take();
        let mut is_open = open_ref.as_deref().copied().unwrap_or(true);

        // Программное закрытие: запрос этого или прошлого кадра. Старые
        // запросы (модалка тогда не рисовалась) выбрасываются — иначе
        // повторное открытие закрылось бы сразу.
        let close_key = close_request_id(self.id);
        let requested = ctx.data_mut(|d| d.remove_temp::<CloseRequest>(close_key));
        // Модалка на экране с прошлого кадра: запрос из любого окна относится к
        // этому же её открытию (номера кадров у окон разные).
        let live = st.last_frame.is_some_and(|f| f + 1 >= now);
        if is_open
            && requested.is_some_and(|r| {
                (r.viewport == ctx.viewport_id() && r.frame + 1 >= now)
                    || (live && r.opening == Some(st.opening))
            })
        {
            is_open = false;
            if let Some(slot) = open_ref.as_deref_mut() {
                *slot = false;
            }
            outcome.was_open = true;
            outcome.action = Some(ModalAction::Dismissed(DismissReason::Programmatic));
        }

        let fade_time = non_negative_or(
            self.theme
                .as_ref()
                .map_or(DEFAULT_FADE_TIME, |t| t.fade_time),
            DEFAULT_FADE_TIME,
        );
        let opacity = if self.fade && fade_time > 0.0 {
            ctx.animate_bool_with_time(card_id.with("fade"), is_open, fade_time)
        } else if is_open {
            1.0
        } else {
            0.0
        };

        let geometry = Geometry::new(ctx, &self);
        if !is_open {
            // Закрыли снаружи: фокус из карточки возвращается хозяину.
            if live {
                st.hand_focus_back(ctx, layer, state_id);
            }
            st.last_frame = None;
            st.prev_focus = None;
            ctx.data_mut(|d| d.insert_temp(state_id, st));
            if opacity > 0.0 {
                // Исчезновение: карточка без ввода и без модального слоя.
                let _ = self.draw(ctx, &geometry, &mut st, opacity, Mode::Ghost, content);
            }
            return outcome;
        }
        outcome.was_open = true;

        // Кадр открытия: Enter/Esc этого кадра модалке не адресованы (тот
        // же Enter мог её открыть), а две модалки, открытые в одном кадре,
        // ещё не знают, кто из них верхняя.
        if st.last_frame.is_none_or(|f| f + 1 < now) {
            st.opened_frame = now;
            st.opening = st.opening.wrapping_add(1);
            st.prev_focus = None;
        }
        let opening = st.opened_frame == now;
        st.last_frame = Some(now);
        st.viewport = Some(ctx.viewport_id());

        // Focus trap: egui уводит Tab и клики в верхний модальный слой.
        // `top_modal_layer()` — значение прошлого кадра; `None` («модалок не
        // было») значит, что верхняя — мы.
        let is_top = ctx.memory_mut(|m| {
            m.set_modal_layer(layer);
            m.top_modal_layer().is_none_or(|top| top == layer)
        });
        // Список egui владеет первым Esc, даже если открылся до карточки.
        // Панель `egui-popup` — только если она выше карточки.
        let popup_open = stack::egui_popup_open(ctx);
        let keys_live = is_top && !opening && !self.busy && ctx.input(|i| i.focused);

        // Фокус на начало кадра (до того, как содержимое его поменяет:
        // однострочный `TextEdit` сам снимает фокус по Enter).
        let focused_start = ctx.memory(|m| m.focused());
        let focus_start = focused_start.map(|id| focus_is_inside(ctx, id, layer).unwrap_or(true));
        let typing_start = focus_start == Some(true) && ctx.text_edit_focused();
        // Фокус, заказанный до первого показа для виджета, которого ещё нет:
        // в кадре открытия Area egui рисует содержимое выключенным (проход
        // измерения) и сам снимает с него фокус — вернём после.
        if opening
            && let Some(id) = focused_start
            && ctx.read_response(id).is_none()
        {
            st.pending_focus = Some(id);
        }
        // Чей фокус вернуть при закрытии: виджет вне карточки.
        if opening && focus_start == Some(false) {
            st.prev_focus = focused_start;
        }

        let mode = Mode::Live { is_top };
        let drawn = self.draw(ctx, &geometry, &mut st, opacity, mode, content);
        let Drawn {
            value,
            mut actions,
            backdrop_clicked,
            cross_clicked,
        } = drawn;
        outcome.value = Some(value);

        // Focus trap после содержимого: теперь видны и виджеты этого
        // кадра, так что фокус, заказанный приложением до первого показа,
        // не теряется.
        if let Some(id) = st.pending_focus {
            if is_top
                && ctx.memory(|m| m.focused()).is_none()
                && focus_is_inside(ctx, id, layer) == Some(true)
            {
                ctx.memory_mut(|m| m.request_focus(id));
            }
            if !opening {
                st.pending_focus = None;
            }
        }
        let focus_in_card = is_top && trap_focus(ctx, layer);

        // Esc.
        let mut dismiss = None;
        if keys_live
            && self.close_on_escape
            && !popup_open
            && !stack::egui_popup_open(ctx)
            && !stack::panel_above(ctx, layer)
            && take_key(ctx, Key::Escape)
        {
            // Esc в поле: egui уже снял фокус в начале кадра — этим нажатие
            // и ограничивается.
            if !(st.typing && !self.esc_when_typing) {
                dismiss = Some(DismissReason::Escape);
            }
        }
        if !self.busy {
            if cross_clicked {
                dismiss = Some(DismissReason::CloseButton);
            } else if self.close_on_backdrop && backdrop_clicked && dismiss.is_none() {
                dismiss = Some(DismissReason::Backdrop);
            }
        }

        // Enter → primary: не в кадре открытия, не повтор, не когда фокус на
        // виджете карточки (он сам обработает Enter), и только если есть
        // подходящая primary — иначе клавиша остаётся приложению.
        let enter_free = match focus_start {
            None | Some(false) => true,
            Some(true) => typing_start && self.enter_when_typing,
        };
        let enter_target = actions.primary.is_some_and(|p| {
            p.enabled && (p.kind != ButtonKind::Danger || self.enter_confirms_danger)
        });
        if keys_live && enter_free && enter_target && take_key(ctx, Key::Enter) {
            actions.clicked_primary = true;
        }

        // Начальный фокус — в кадре открытия, если фокус не внутри.
        if opening && is_top && !focus_in_card && st.pending_focus.is_none() {
            let target = match self.initial_focus {
                InitialFocus::Auto => actions
                    .primary
                    .filter(|p| p.kind == ButtonKind::Danger)
                    .and(actions.cancel),
                InitialFocus::Primary => actions.primary.map(|p| p.id),
                InitialFocus::Cancel => actions.cancel,
                InitialFocus::None => None,
            };
            if let Some(id) = target {
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }

        st.typing = focus_in_card && ctx.text_edit_focused();

        // Одно действие на кадр; отмена побеждает.
        if actions.clicked_cancel {
            outcome.action = Some(ModalAction::Cancel);
        } else if let Some(r) = dismiss {
            outcome.action = Some(ModalAction::Dismissed(r));
        } else if actions.clicked_primary {
            outcome.action = Some(ModalAction::Primary);
        }
        outcome.still_open = outcome.action.is_none();
        if !outcome.still_open {
            st.hand_focus_back(ctx, layer, state_id);
        }
        ctx.data_mut(|d| d.insert_temp(state_id, st));
        if let Some(slot) = open_ref
            && !outcome.still_open
        {
            *slot = false;
        }
        outcome
    }

    /// Нарисовать карточку (живую или гаснущую).
    fn draw<R>(
        &self,
        ctx: &Context,
        g: &Geometry,
        st: &mut ModalState,
        opacity: f32,
        mode: Mode,
        content: impl FnOnce(&mut Ui, &mut ModalMediator) -> R,
    ) -> Drawn<R> {
        let card_id = card_id(self.id);
        let (live, is_top) = match mode {
            Mode::Live { is_top } => (true, is_top),
            Mode::Ghost => (false, true),
        };
        let busy = self.busy || !live;
        let mut backdrop_clicked = false;
        let mut cross_clicked = false;

        let inner = egui::Area::new(card_id)
            .kind(egui::UiKind::Modal)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .order(egui::Order::Foreground)
            .interactable(live)
            .fade_in(false)
            .sense(Sense::hover())
            .show(ctx, |ui| {
                ui.multiply_opacity(opacity);
                let theme = self
                    .theme
                    .clone()
                    .unwrap_or_else(|| ModalTheme::from_visuals(ui.visuals()));

                // 1) Затемнение — отдельный child Ui с кликом «мимо карточки».
                //    Sense без FOCUSABLE: подложка не должна попадать в Tab.
                let mut backdrop = ui.new_child(
                    UiBuilder::new()
                        .sense(Sense::CLICK | Sense::DRAG)
                        .max_rect(g.screen),
                );
                backdrop.set_min_size(g.screen.size());
                // Под несколькими модалками затемняет только верхняя.
                if is_top {
                    ui.painter().rect_filled(g.screen, 0.0, theme.backdrop);
                }
                backdrop_clicked = live && backdrop.response().clicked();

                // 2) Карточка — во вложенном scope со своим sense (тоже без
                //    FOCUSABLE), чтобы клики не «проваливались» на подложку.
                ui.scope_builder(UiBuilder::new().sense(Sense::CLICK | Sense::DRAG), |ui| {
                    let title = self.title.clone();
                    ctx.accesskit_node_builder(ui.unique_id(), |node| {
                        node.set_role(egui::accesskit::Role::Dialog);
                        node.set_modal();
                        if let Some(t) = title {
                            node.set_label(t);
                        }
                    });
                    let window_header = theme.header == ModalHeader::Window;
                    let card_radius = if window_header {
                        CornerRadius::same(
                            theme.window_corner_radius.min(chrome::MAX_CORNER_RADIUS),
                        )
                    } else {
                        theme.corner_radius
                    };
                    Frame::new()
                        .fill(theme.card_fill)
                        .stroke(theme.card_stroke)
                        .corner_radius(card_radius)
                        .inner_margin(Margin::ZERO)
                        .shadow(theme.shadow)
                        .show(ui, |ui| {
                            ui.set_width(g.card_w);
                            ui.set_max_height(g.card_max_h);
                            let top = ui.cursor().min.y;
                            if self.title.is_some()
                                || self.icon.is_some()
                                || self.title_icon.is_some()
                                || self.close_button
                                || self.busy
                            {
                                let parts = HeaderParts {
                                    title: self.title.as_deref(),
                                    icon: self.icon,
                                    title_icon: self.title_icon.as_ref(),
                                    close_id: self.close_button.then(|| close_id(card_id)),
                                    close_label: &self.close_label,
                                    busy: self.busy,
                                };
                                cross_clicked = if window_header {
                                    window_header_bar(ui, &theme, &parts)
                                } else {
                                    header(ui, &theme, &parts)
                                } && live;
                            }
                            let header_h = ui.cursor().min.y - top;
                            body_and_footer(ui, g, st, header_h, card_id, theme, busy, content)
                        })
                        .inner
                })
                .inner
            })
            .inner;
        let (value, actions) = inner;
        Drawn {
            value,
            actions,
            backdrop_clicked,
            cross_clicked,
        }
    }
}

/// Тело (прокрутка) и футер (всегда виден) карточки.
///
/// Футер рисуется в собственном `Ui` под телом: [`ModalMediator::footer`]
/// вызывается изнутри содержимого, но попадает сюда, а не в прокрутку.
/// Его место считается по высоте тела прошлого прохода; если оно
/// изменилось, проход перерисовывается (`request_discard`) — egui сделает
/// это в том же кадре.
fn body_and_footer<R>(
    ui: &mut Ui,
    g: &Geometry,
    st: &mut ModalState,
    header_h: f32,
    card_id: Id,
    theme: ModalTheme,
    busy: bool,
    content: impl FnOnce(&mut Ui, &mut ModalMediator) -> R,
) -> (R, Actions) {
    Frame::new()
        // Правое поле стоит внутри `ScrollArea` (`content_margin`): плавающая
        // полоса прокрутки ложится в него, а не на контент.
        .inner_margin(Margin {
            left: BODY_PAD_X as i8,
            right: 0,
            top: BODY_PAD_Y as i8,
            bottom: BODY_PAD_Y as i8,
        })
        .show(ui, |ui| {
            let gap = ui.spacing().item_spacing.y;
            let body_max =
                (g.card_max_h - header_h - st.footer_h - BODY_PAD_Y * 2.0).max(MIN_BODY_H);
            let predicted = st.body_h.min(body_max);
            let body_top = ui.cursor().min.y;
            let footer_rect = egui::Rect::from_min_size(
                pos2(ui.max_rect().left(), body_top + predicted + gap),
                vec2((ui.available_width() - BODY_PAD_X).max(0.0), g.card_max_h),
            );
            let footer_ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(footer_rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            let mut mediator = ModalMediator {
                actions: Actions::default(),
                theme,
                busy,
                footer_ui: Some(footer_ui),
                footer_used: false,
            };
            // Тело прокручивалось в прошлом проходе → полю хватает на полосу.
            let scrolls = st.body_h > body_max + 0.5;
            let right_pad = body_right_pad(&ui.spacing().scroll, scrolls);
            let scroll = egui::ScrollArea::vertical()
                .id_salt(card_id.with("body"))
                .content_margin(Margin {
                    left: 0,
                    right: right_pad,
                    top: 0,
                    bottom: 0,
                })
                .max_height(body_max)
                // Иначе egui не даст прокрутке стать ниже 64 px (умолчание
                // `min_scrolled_height`): при `body_max` < 64 тело выше
                // предсказанного — футер не сходится, проход отбрасывается
                // каждый кадр, карточка вылезает за экран.
                .min_scrolled_height(MIN_BODY_H)
                .auto_shrink([false, true])
                .show(ui, |ui| content(ui, &mut mediator));
            // `inner_rect` у `ScrollArea::show` — до `auto_shrink`: при теле
            // короче `body_max` он во всю высоту, и без `min` раскладка
            // «сдвигалась» каждый кадр (лишний проход на каждом кадре).
            let shown = scroll.inner_rect.height().min(scroll.content_size.y);
            let footer_h = match mediator.footer_ui.take() {
                Some(f) if mediator.footer_used => f.min_rect().height() + gap,
                _ => 0.0,
            };
            if footer_h > 0.0 {
                ui.allocate_space(vec2(ui.available_width(), footer_h - gap));
            }
            let moved = (shown - predicted).abs() > 0.5 || (footer_h - st.footer_h).abs() > 0.5;
            st.body_h = scroll.content_size.y;
            st.footer_h = footer_h;
            if moved && !ui.ctx().will_discard() {
                ui.ctx().request_discard("egui-modal: раскладка футера");
                // Проходов больше нет (`max_passes` исчерпан или = 1): egui
                // молча покажет этот кадр, а событийное приложение не
                // перерисуется до ввода — досчитать следующим кадром.
                if !ui.ctx().will_discard() {
                    ui.ctx().request_repaint();
                }
            }
            (scroll.inner, mediator.actions)
        })
        .inner
}

/// Площадь под плавающую полосу прокрутки: ширина полосы и её поля.
fn scrollbar_footprint(scroll: &egui::style::ScrollStyle) -> f32 {
    scroll.bar_width + scroll.bar_inner_margin + scroll.bar_outer_margin
}

/// Правое поле содержимого тела (внутри `ScrollArea`), points. Без
/// прокрутки — [`BODY_PAD_X`], как раньше; при прокрутке — не меньше
/// площади полосы, чтобы плавающая полоса не легла на контент. Сплошная
/// полоса (`floating == false`) место под себя отнимает у egui сама.
fn body_right_pad(scroll: &egui::style::ScrollStyle, scrolls: bool) -> i8 {
    let bar = if scroll.floating && scrolls {
        scrollbar_footprint(scroll)
    } else {
        0.0
    };
    BODY_PAD_X.max(bar).ceil().min(f32::from(i8::MAX)) as i8
}

/// Геометрия карточки на этот кадр.
struct Geometry {
    screen: egui::Rect,
    card_w: f32,
    card_max_h: f32,
}

impl Geometry {
    fn new(ctx: &Context, m: &Modal<'_>) -> Self {
        let screen = ctx.content_rect();
        Self {
            screen,
            card_w: card_width(m.width, m.max_width, screen.width()),
            card_max_h: card_max_height(m.max_height, screen.height()),
        }
    }
}

#[derive(Copy, Clone)]
enum Mode {
    Live { is_top: bool },
    Ghost,
}

struct Drawn<R> {
    value: R,
    actions: Actions,
    backdrop_clicked: bool,
    cross_clicked: bool,
}

/// Состояние модалки между кадрами (`Context::data`, по id карточки).
#[derive(Clone, Copy, Default)]
struct ModalState {
    /// Кадр последнего живого показа.
    last_frame: Option<u64>,
    /// Кадр открытия.
    opened_frame: u64,
    /// В конце прошлого кадра фокус был в текстовом поле карточки.
    typing: bool,
    /// Полная высота содержимого тела.
    body_h: f32,
    /// Высота футера с зазором.
    footer_h: f32,
    /// Фокус, заказанный приложением до первого показа (см. `Modal::show`).
    pending_focus: Option<Id>,
    /// Номер открытия: отличает его от следующего.
    opening: u64,
    /// Окно, в котором модалка показана.
    viewport: Option<egui::ViewportId>,
    /// Виджет, у которого фокус был до открытия.
    prev_focus: Option<Id>,
}

impl ModalState {
    /// Вернуть фокус тому, у кого он был до открытия, — если к закрытию его не
    /// занял кто-то вне карточки.
    fn hand_focus_back(&self, ctx: &Context, layer: egui::LayerId, state: Id) {
        let Some(owner) = self.prev_focus else {
            return;
        };
        let held = ctx.memory(|m| m.focused());
        if held.is_some_and(|id| focus_is_inside(ctx, id, layer) != Some(true)) {
            return;
        }
        ctx.add_plugin(FocusReturn::default());
        ctx.with_plugin(|p: &mut FocusReturn| {
            p.0.push(Handover {
                owner,
                held,
                state,
                viewport: ctx.viewport_id(),
                frame: ctx.cumulative_frame_nr(),
            });
        });
        ctx.request_repaint();
    }
}

/// Возврат фокуса после закрытия. Сразу его не отдать: ещё один кадр egui
/// считает закрытую карточку верхней и снимает фокус со всего, что под ней.
/// Поэтому — в конце следующего кадра; модалка к нему всё ещё на экране
/// (приложение не приняло ответ) — фокус остаётся в ней.
#[derive(Default)]
struct FocusReturn(Vec<Handover>);

#[derive(Clone, Copy)]
struct Handover {
    owner: Id,
    /// Что было в фокусе при закрытии (виджет карточки или ничего).
    held: Option<Id>,
    /// Ключ [`ModalState`].
    state: Id,
    viewport: egui::ViewportId,
    frame: u64,
}

impl egui::Plugin for FocusReturn {
    fn debug_name(&self) -> &'static str {
        "egui-modal focus"
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        if self.0.is_empty() {
            return;
        }
        let ctx = ui.ctx();
        let (viewport, now) = (ctx.viewport_id(), ctx.cumulative_frame_nr());
        self.0.retain(|h| {
            if h.viewport != viewport || h.frame >= now {
                return true;
            }
            let shown = ctx
                .data(|d| d.get_temp::<ModalState>(h.state))
                .and_then(|st| st.last_frame);
            let focused = ctx.memory(|m| m.focused());
            if shown.is_none_or(|f| f < now)
                && (focused.is_none() || focused == h.held)
                && ctx.read_response(h.owner).is_some()
            {
                ctx.memory_mut(|m| m.request_focus(h.owner));
                ctx.request_repaint();
            }
            false
        });
    }
}

/// Запрос [`Modal::close`].
#[derive(Clone, Copy, Default)]
struct CloseRequest {
    viewport: egui::ViewportId,
    frame: u64,
    /// Какое открытие закрыть, если модалка уже показана.
    opening: Option<u64>,
}

// ─── Кнопки ──────────────────────────────────────────────────────────

/// Зарегистрированная `.primary()`.
#[derive(Copy, Clone)]
struct PrimaryTarget {
    id: Id,
    kind: ButtonKind,
    enabled: bool,
}

/// Что кнопки сообщили за кадр.
#[derive(Default)]
struct Actions {
    clicked_primary: bool,
    clicked_cancel: bool,
    primary: Option<PrimaryTarget>,
    cancel: Option<Id>,
}

impl Actions {
    fn merge(&mut self, o: Self) {
        self.clicked_primary |= o.clicked_primary;
        self.clicked_cancel |= o.clicked_cancel;
        self.primary = self.primary.or(o.primary);
        self.cancel = self.cancel.or(o.cancel);
    }
}

/// Помощник внутри `content`: рисует кнопки модалки и принимает
/// `.primary()` / `.cancel()` — по этим тегам Enter и начальный фокус
/// находят нужное действие.
pub struct ModalMediator {
    actions: Actions,
    theme: ModalTheme,
    busy: bool,
    footer_ui: Option<Ui>,
    footer_used: bool,
}

impl ModalMediator {
    /// Нарисовать кнопку в текущем месте `ui` (в теле — прокручивается
    /// вместе с ним; для действий используйте [`Self::footer`]).
    ///
    /// Кнопка рисуется при `.primary()` / `.cancel()` / `.plain()` (или при
    /// отбрасывании handle), поэтому [`ButtonHandle::enabled`] успевает
    /// повлиять на вид и клики.
    pub fn button<'b>(
        &'b mut self,
        ui: &'b mut Ui,
        label: impl Into<String>,
        kind: ButtonKind,
    ) -> ButtonHandle<'b> {
        ButtonHandle::new(
            ui,
            &mut self.actions,
            &self.theme,
            self.busy,
            label.into(),
            kind,
        )
    }

    /// Модалка в состоянии «занято» ([`Modal::busy`]).
    #[must_use]
    pub fn is_busy(&self) -> bool {
        self.busy
    }

    /// Футер с симметричной раскладкой кнопок: левый набор жмётся к левому
    /// краю карточки, правый — к правому.
    ///
    /// Футер **не прокручивается**: где бы в содержимом ни был вызов, он
    /// рисуется в отдельной зоне под телом карточки. Внутри замыканий —
    /// кнопки [`FooterSide::button`] и [`FooterSide::dont_ask_again`].
    pub fn footer(
        &mut self,
        left: impl FnOnce(&mut Ui, &mut FooterSide<'_>),
        right: impl FnOnce(&mut Ui, &mut FooterSide<'_>),
    ) {
        let Self {
            actions,
            theme,
            busy,
            footer_ui,
            footer_used,
        } = self;
        // Зона футера существует всё время вызова `content` (см. `show`).
        let Some(target) = footer_ui.as_mut() else {
            return;
        };
        *footer_used = true;
        target.add_space(FOOTER_GAP);
        let theme: &ModalTheme = theme;
        let mut left_side = FooterSide::new(theme, *busy);
        let mut right_side = FooterSide::new(theme, *busy);
        egui::Sides::new().spacing(8.0).show(
            target,
            |ui| left(ui, &mut left_side),
            |ui| right(ui, &mut right_side),
        );
        actions.merge(left_side.actions);
        actions.merge(right_side.actions);
    }
}

/// Одна из двух сторон футера: свои флаги кнопок, после `Sides::show`
/// сливаются в [`ModalMediator`].
pub struct FooterSide<'m> {
    actions: Actions,
    theme: &'m ModalTheme,
    busy: bool,
}

impl<'m> FooterSide<'m> {
    fn new(theme: &'m ModalTheme, busy: bool) -> Self {
        Self {
            actions: Actions::default(),
            theme,
            busy,
        }
    }

    /// Кнопка футера (ширина по тексту, минимум 75 px; высота 24 px) —
    /// как [`ModalMediator::button`].
    pub fn button<'s>(
        &'s mut self,
        ui: &'s mut Ui,
        label: impl Into<String>,
        kind: ButtonKind,
    ) -> ButtonHandle<'s> {
        ButtonHandle::new(
            ui,
            &mut self.actions,
            self.theme,
            self.busy,
            label.into(),
            kind,
        )
    }

    /// Флажок «Больше не спрашивать» (подпись — `label`). Выключен, пока
    /// модалка «занята».
    pub fn dont_ask_again(
        &mut self,
        ui: &mut Ui,
        value: &mut bool,
        label: impl Into<egui::WidgetText>,
    ) -> Response {
        ui.add_enabled(!self.busy, egui::Checkbox::new(value, label))
    }
}

/// Кнопка модалки до отрисовки. Пометьте её `.primary()` (Enter),
/// `.cancel()` или `.plain()`; [`Self::enabled`] — до этого.
///
/// Отброшенный handle рисует кнопку как `.plain()`.
#[must_use = "пометьте кнопку .primary() / .cancel() / .plain()"]
pub struct ButtonHandle<'b> {
    ui: &'b mut Ui,
    actions: &'b mut Actions,
    theme: &'b ModalTheme,
    rect: egui::Rect,
    id: Id,
    galley: Arc<Galley>,
    kind: ButtonKind,
    enabled: bool,
    done: bool,
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum Role {
    Primary,
    Cancel,
    Plain,
}

impl<'b> ButtonHandle<'b> {
    fn new(
        ui: &'b mut Ui,
        actions: &'b mut Actions,
        theme: &'b ModalTheme,
        busy: bool,
        label: String,
        kind: ButtonKind,
    ) -> Self {
        // Одна раскладка на кнопку: цвет подставляется при отрисовке.
        let galley =
            ui.painter()
                .layout_no_wrap(label, theme.button_font.clone(), Color32::PLACEHOLDER);
        let desired = vec2(
            (galley.size().x + BUTTON_PAD_X * 2.0).max(BUTTON_MIN_W),
            BUTTON_H,
        );
        let (rect, alloc) = ui.allocate_exact_size(desired, Sense::hover());
        Self {
            ui,
            actions,
            theme,
            rect,
            id: alloc.id.with("modal-button"),
            galley,
            kind,
            enabled: !busy,
            done: false,
        }
    }

    /// Включить/выключить кнопку. Выключенная не нажимается, не берёт фокус
    /// и не реагирует на Enter. «Занятая» модалка выключает все кнопки.
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled &= on;
        self
    }

    /// Основное действие: клик, Enter (кроме [`ButtonKind::Danger`], см.
    /// [`Modal::enter_confirms_danger`]) или Enter/Space в фокусе.
    pub fn primary(mut self) -> Response {
        self.finish(Role::Primary)
    }

    /// Отмена: клик или Enter/Space в фокусе. Esc, крестик и фон дают
    /// `Dismissed` (тоже [`ModalAction::is_cancel`]).
    pub fn cancel(mut self) -> Response {
        self.finish(Role::Cancel)
    }

    /// Обычная кнопка — без привязки к Enter/Esc.
    pub fn plain(mut self) -> Response {
        self.finish(Role::Plain)
    }

    fn finish(&mut self, role: Role) -> Response {
        self.done = true;
        // Disabled scope содержимого также выключает fallback Enter.
        self.enabled &= self.ui.is_enabled();
        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let mut resp = self.ui.interact(self.rect, self.id, sense);
        let native_focused = self.ui.input(|i| i.focused);
        if !native_focused {
            // В egui 0.37.0 (как и 0.36.2) fake-click Enter/Space не проверяет native
            // focus. Оставляем click sense: hover sense/disabled Area сняли бы
            // запомненный фокус при AltTab. Фильтруем только результат кнопки,
            // не меняя чужие события InputState и внешний focus lifecycle.
            resp.flags.remove(
                egui::response::Flags::CLICKED | egui::response::Flags::FAKE_PRIMARY_CLICKED,
            );
        } else {
            egui_mods_core::input::filter_button_activation(self.ui, &mut resp);
        }
        name_button(&resp, self.enabled, self.galley.text());
        paint_button(
            self.ui,
            self.theme,
            &resp,
            &self.galley,
            self.kind,
            self.enabled,
        );
        let clicked = self.enabled && resp.clicked();
        match role {
            Role::Primary => {
                if self.actions.primary.is_none() {
                    self.actions.primary = Some(PrimaryTarget {
                        id: self.id,
                        kind: self.kind,
                        enabled: self.enabled,
                    });
                }
                self.actions.clicked_primary |= clicked;
            }
            Role::Cancel => {
                if self.actions.cancel.is_none() && self.enabled {
                    self.actions.cancel = Some(self.id);
                }
                self.actions.clicked_cancel |= clicked;
            }
            Role::Plain => {}
        }
        resp
    }
}

impl Drop for ButtonHandle<'_> {
    fn drop(&mut self) {
        if !self.done {
            let _ = self.finish(Role::Plain);
        }
    }
}

/// Что вернула модалка.
#[must_use]
pub struct ModalOutcome<R> {
    /// Модалка была открыта **в начале** этого кадра и её содержимое
    /// отрисовано. Закрытие в этом же кадре значение не меняет — см.
    /// [`Self::still_open`].
    pub was_open: bool,
    /// Модалка остаётся открытой после этого кадра.
    pub still_open: bool,
    /// Итог кадра: одно действие; при одновременных «отмене» и «primary»
    /// побеждает отмена. Отмена любого вида — [`ModalAction::is_cancel`].
    pub action: Option<ModalAction>,
    /// Что вернуло `content` (`None`, если модалка не рисовалась).
    pub value: Option<R>,
}

impl<R> ModalOutcome<R> {
    fn empty() -> Self {
        Self {
            was_open: false,
            still_open: false,
            action: None,
            value: None,
        }
    }
}

// ─── Метрики ─────────────────────────────────────────────────────────

/// Минимальная ширина кнопки и отступ текста от краёв.
const BUTTON_MIN_W: f32 = 75.0;
const BUTTON_PAD_X: f32 = 12.0;
const BUTTON_H: f32 = 24.0;
/// Поля тела карточки.
const BODY_PAD_X: f32 = 16.0;
const BODY_PAD_Y: f32 = 12.0;
/// Зазор над футером.
const FOOTER_GAP: f32 = 6.0;
/// Минимальная высота видимой части тела.
const MIN_BODY_H: f32 = 24.0;
/// Поле карточки до края экрана.
const CARD_MARGIN: f32 = 16.0;
/// Минимальный потолок высоты карточки.
const CARD_MIN_H: f32 = 64.0;
/// Минимальная ширина карточки — даже на крошечном экране.
const CARD_MIN_W: f32 = 120.0;
/// Размах крестика (сторона квадрата, в который вписаны диагонали).
const CLOSE_GLYPH: f32 = 7.0;
/// Кликабельная зона крестика.
const CLOSE_HIT: f32 = 18.0;
/// Диаметр иконки заголовка.
const ICON_D: f32 = 22.0;
/// Длительность анимации без темы.
const DEFAULT_FADE_TIME: f32 = 0.12;

fn base_id(id_salt: impl std::hash::Hash + std::fmt::Debug) -> Id {
    Id::unique(("egui-modal", id_salt))
}

fn close_request_id(base: Id) -> Id {
    base.with("close-request")
}

/// Id карточки (слоя `Area`) модалки с базовым id `base`: единственное место,
/// где он выводится. От него считаются id крестика, состояния и затухания.
fn card_id(base: Id) -> Id {
    base.with("modal")
}

/// Id крестика — стабильный, от id карточки.
fn close_id(card_id: Id) -> Id {
    card_id.with("close")
}

/// Ширина карточки: запрошенная, но не больше `max_width` и не шире экрана
/// за вычетом полей. NaN в любом аргументе не протекает: `f32::min`/`max`
/// отдают не-NaN операнд.
fn card_width(width: f32, max_width: f32, screen_w: f32) -> f32 {
    width
        .min(max_width)
        .min(screen_w - CARD_MARGIN * 2.0)
        .max(CARD_MIN_W)
}

/// Потолок высоты: запрошенный (NaN/∞/отрицательный — игнорируется), но
/// не выше экрана за вычетом полей и не ниже минимума.
fn card_max_height(requested: Option<f32>, screen_h: f32) -> f32 {
    let screen_cap = screen_h - CARD_MARGIN * 2.0;
    let cap = match requested {
        Some(h) if h.is_finite() => h.min(screen_cap),
        _ => screen_cap,
    };
    if cap.is_finite() {
        cap.max(CARD_MIN_H)
    } else {
        CARD_MIN_H
    }
}

// ─── Клавиши и фокус ─────────────────────────────────────────────────

/// Потребить нажатие `key` без модификаторов, если в кадре есть **не
/// повтор** (`repeat: false`). Автоповтор зажатой клавиши не подтверждает
/// цепочку модалок.
fn take_key(ctx: &Context, key: Key) -> bool {
    ctx.input_mut(|i| {
        let fresh = i.events.iter().any(|e| {
            matches!(e, Event::Key { key: k, pressed: true, repeat: false, modifiers, .. }
                if *k == key && modifiers.is_none())
        });
        if fresh {
            // matches_logically у consume_key допускает лишний Alt/Shift:
            // соседние чужие chords должны остаться приложению.
            i.events.retain(|e| {
                !matches!(e, Event::Key { key: k, pressed: true, modifiers, .. }
                    if *k == key && modifiers.is_none())
            });
        }
        fresh
    })
}

/// Лежит ли виджет `id` в карточке (или в слое над ней, например в popup'е
/// из карточки). `None` — виджет ещё не встречался.
fn focus_is_inside(ctx: &Context, id: Id, layer: egui::LayerId) -> Option<bool> {
    let l = ctx.read_response(id)?.layer_id;
    Some(
        l == layer
            || ctx.memory(|m| m.top_modal_layer() == Some(layer) && m.is_above_modal_layer(l)),
    )
}

/// Focus trap верхней модалки: снять фокус с виджета вне карточки.
///
/// `set_modal_layer` запрещает только *получать* фокус под модалкой, но не
/// отбирает уже полученный: поле под подложкой продолжало бы принимать
/// ввод. Неизвестный виджет (фокус заказан, виджета ещё нет) не трогаем —
/// его снимет сам egui, если он так и не появится.
///
/// Возвращает `true`, если фокус внутри карточки.
fn trap_focus(ctx: &Context, layer: egui::LayerId) -> bool {
    let Some(focused) = ctx.memory(|m| m.focused()) else {
        return false;
    };
    match focus_is_inside(ctx, focused, layer) {
        Some(true) => true,
        Some(false) => {
            ctx.memory_mut(|m| m.surrender_focus(focused));
            false
        }
        None => false,
    }
}

// ─── Отрисовка ───────────────────────────────────────────────────────

fn paint_button(
    ui: &Ui,
    theme: &ModalTheme,
    resp: &Response,
    galley: &Arc<Galley>,
    kind: ButtonKind,
    enabled: bool,
) {
    let c = theme.button_colors(kind);
    let (fill, ink) = if !enabled {
        (
            c.fill.lerp_to_gamma(theme.card_fill, 0.5),
            c.ink.lerp_to_gamma(theme.card_fill, 0.5),
        )
    } else if resp.is_pointer_button_down_on() {
        (c.pressed, c.ink)
    } else if resp.hovered() {
        (c.hover, c.ink)
    } else {
        (c.fill, c.ink)
    };
    let r = resp.rect;
    let p = ui.painter();
    p.rect_filled(r, theme.button_corner_radius, fill);
    p.rect_stroke(
        r,
        theme.button_corner_radius,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    if resp.has_focus() {
        // Фокус — 1 px внутри собственной формы кнопки, ничего за её рамкой.
        p.rect_stroke(
            r,
            theme.button_corner_radius,
            Stroke::new(1.0, theme.focus_ring),
            StrokeKind::Inside,
        );
    }
    // Подпись в замкнутой рамке — по прописным: соседние кнопки делят базовую линию.
    let pos = egui_mods_core::text::caps_centered(p, r.center(), galley);
    p.galley(pos, galley.clone(), ink);
}

/// Заголовок карточки. `close_id` — показать крестик с этим id. Возвращает
/// `true`, если крестик нажат.
fn header(ui: &mut Ui, theme: &ModalTheme, parts: &HeaderParts<'_>) -> bool {
    let HeaderParts {
        title,
        icon,
        title_icon,
        close_id,
        close_label,
        busy,
    } = *parts;
    let mut cross_clicked = false;
    Frame::new()
        .inner_margin(Margin {
            left: 16,
            right: 16,
            top: 14,
            bottom: 10,
        })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(i) = icon {
                    draw_icon(ui, theme, i);
                    ui.add_space(10.0);
                }
                if let Some((glyph, font)) = title_icon {
                    ui.label(
                        egui::RichText::new(glyph.as_str())
                            .font(font.clone())
                            .color(theme.title_color),
                    );
                    ui.add_space(chrome::ICON_GAP);
                }
                let gap = ui.spacing().item_spacing.x;
                let mut reserve = 0.0;
                if close_id.is_some() {
                    reserve += CLOSE_HIT + gap;
                }
                if busy {
                    reserve += CLOSE_HIT + gap;
                }
                let title_w = (ui.available_width() - reserve).max(0.0);
                if let Some(t) = title {
                    // Заголовок переносится по ширине, а не распирает
                    // карточку за экран.
                    ui.allocate_ui_with_layout(
                        vec2(title_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_max_width(title_w);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(t)
                                        .font(theme.title_font.clone())
                                        .color(theme.title_color),
                                )
                                .wrap(),
                            );
                        },
                    );
                }
                if close_id.is_some() || busy {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(id) = close_id {
                            cross_clicked =
                                close_cross(ui, theme, id, close_label, !busy).clicked();
                        }
                        if busy {
                            ui.add(egui::Spinner::new().size(14.0));
                        }
                    });
                }
            });
        });
    // Тонкая линия под заголовком — по фактически занятой ширине.
    let rect = ui.min_rect();
    let y = ui.cursor().min.y;
    ui.painter()
        .hline(rect.x_range(), y, Stroke::new(1.0, theme.separator));
    cross_clicked
}

/// Что рисует заголовок.
#[derive(Clone, Copy)]
struct HeaderParts<'p> {
    title: Option<&'p str>,
    icon: Option<ModalIcon>,
    title_icon: Option<&'p (String, FontId)>,
    /// Показать крестик с этим id.
    close_id: Option<Id>,
    /// Доступное имя крестика.
    close_label: &'p str,
    busy: bool,
}

/// Компактный заголовок «как у окна» ([`ModalHeader::Window`]): геометрия,
/// шрифт и крестик из `egui_mods_core::chrome` — те же, что рисует
/// `egui-window`. Возвращает `true`, если крестик нажат.
fn window_header_bar(ui: &mut Ui, theme: &ModalTheme, parts: &HeaderParts<'_>) -> bool {
    let HeaderParts {
        title,
        icon,
        title_icon,
        close_id,
        close_label,
        busy,
    } = *parts;
    // Полоса вплотную к телу: без межстрочного зазора после неё.
    let spacing_y = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 0.0;
    let (bar, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), chrome::TITLE_H), Sense::hover());
    ui.spacing_mut().item_spacing.y = spacing_y;

    // Рамка карточки лежит поверх края полосы: внутренний радиус на 1 меньше.
    let radius = theme.window_corner_radius.min(chrome::MAX_CORNER_RADIUS);
    chrome::paint_title_bar(
        ui.painter(),
        bar,
        radius.saturating_sub(1),
        theme.title_bg,
        Some(theme.separator),
    );

    let enabled = !busy;
    let mut cross_clicked = false;
    let mut right = bar.right() - chrome::TITLE_PAD_X;
    let cross_rect = chrome::close_rect(bar);
    if let Some(id) = close_id {
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let resp = ui
            .interact(cross_rect, id, sense)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        name_button(&resp, enabled, close_label);
        if resp.has_focus() {
            chrome::focus_ring(ui.painter(), cross_rect, theme.focus_ring);
        }
        let color = if enabled {
            theme.close
        } else {
            theme.close.gamma_multiply(0.5)
        };
        chrome::close_btn(
            ui.painter(),
            cross_rect.center(),
            enabled && resp.hovered(),
            color,
        );
        cross_clicked = resp.clicked();
        right = cross_rect.left() - chrome::BTN_GAP;
    }
    if busy {
        let d = 14.0;
        let spinner =
            egui::Rect::from_center_size(pos2(right - d * 0.5, bar.center().y), Vec2::splat(d));
        egui::Spinner::new().size(d).paint_at(ui, spinner);
        right = spinner.left() - chrome::BTN_GAP;
    }

    let painter = ui.painter().with_clip_rect(egui::Rect::from_min_max(
        bar.min,
        pos2(right.max(bar.left()), bar.bottom()),
    ));
    let cy = bar.center().y;
    let mut x = chrome::text_left(bar);
    if let Some(i) = icon {
        let d = 16.0;
        let (bg, fg) = theme.icon_colors(i);
        painter.circle_filled(pos2(x + d * 0.5, cy), d * 0.5, bg);
        let (glyph, font) = icon_glyph(i, 11.0);
        painter.text(
            pos2(x + d * 0.5, cy),
            Align2::CENTER_CENTER,
            glyph,
            font,
            fg,
        );
        x += d + chrome::ICON_GAP;
    }
    if let Some((glyph, font)) = title_icon {
        let g = painter.layout_no_wrap(glyph.clone(), font.clone(), theme.title_color);
        let y = cy - egui_mods_core::text::ink_center_y(&g);
        let w = g.rect.width();
        painter.galley(pos2(x, y), g, theme.title_color);
        x += w + chrome::ICON_GAP;
    }
    if let Some(t) = title {
        let w = right - x;
        if w > 0.0 {
            let font = FontId::new(chrome::TITLE_FONT_SIZE, theme.title_font.family.clone());
            let mut job = egui_mods_core::text::elided_job(
                t,
                egui::TextFormat::simple(font, theme.title_color),
                w,
            );
            job.break_on_newline = true;
            let g = painter.layout_job(job);
            let y = cy - egui_mods_core::text::line_center_y(&g);
            painter.galley(pos2(x, y), g, theme.title_color);
        }
    }
    cross_clicked
}

/// Роль «кнопка» и доступное имя для экранного диктора: голый `interact`
/// даёт узел без имени.
fn name_button(resp: &Response, enabled: bool, label: &str) {
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
}

/// Крестик закрытия: две диагонали без подложки, +20 % яркости на hover
/// и при клавиатурном фокусе.
fn close_cross(ui: &mut Ui, theme: &ModalTheme, id: Id, label: &str, enabled: bool) -> Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(CLOSE_HIT), Sense::hover());
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let resp = ui
        .interact(rect, id, sense)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    name_button(&resp, enabled, label);
    let color = if !enabled {
        theme.close.gamma_multiply(0.5)
    } else if resp.hovered() || resp.has_focus() {
        egui_mods_core::color::brighten(theme.close, 1.2)
    } else {
        theme.close
    };
    if resp.has_focus() {
        chrome::focus_ring(ui.painter(), rect, theme.focus_ring);
    }
    let c = rect.center();
    let h = CLOSE_GLYPH * 0.5;
    egui_mods_core::paint::cross(ui.painter(), c, h, Stroke::new(1.4, color));
    resp
}

/// Символ значка и шрифт нужного размера. Галочки нет во встроенных
/// шрифтах egui 0.37 — она берётся из egui-icons.
fn icon_glyph(icon: ModalIcon, size: f32) -> (&'static str, FontId) {
    match icon {
        ModalIcon::Info => ("i", FontId::proportional(size)),
        ModalIcon::Question => ("?", FontId::proportional(size)),
        ModalIcon::Success => (
            egui_icons::icons::ICON_CHECK.codepoint,
            FontId::new(size, egui_icons::Icon::family()),
        ),
        ModalIcon::Warning => ("!", FontId::proportional(size)),
        ModalIcon::Error => ("×", FontId::proportional(size)),
    }
}

fn draw_icon(ui: &mut Ui, theme: &ModalTheme, icon: ModalIcon) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(ICON_D), Sense::hover());
    let (bg, fg) = theme.icon_colors(icon);
    ui.painter().circle_filled(rect.center(), ICON_D * 0.5, bg);
    let (glyph, font) = icon_glyph(icon, 15.0);
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, glyph, font, fg);
}

#[cfg(test)]
mod tests;
