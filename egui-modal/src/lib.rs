//! # egui-modal
//!
//! Аккуратное модальное окно для egui. Штатный `Window`/`Modal` из egui
//! рисует «резиновую» рамку без тени, без затемнённого фона и без набора
//! кнопок «из коробки». Здесь — карточка с тенью и радиусом, полупрозрачная
//! подложка, автопозиционирование по центру, focus trap и хоткеи (Enter —
//! primary, Esc — cancel).
//!
//! ## Быстрый пример
//!
//! ```rust,no_run
//! # use egui_modal::{Modal, ModalIcon, ButtonKind};
//! # let ctx: egui::Context = egui::Context::default();
//! # let mut open = true;
//! let out = Modal::new("confirm_delete")
//!     .title("Удалить объект?")
//!     .icon(ModalIcon::Question)
//!     .open(&mut open)
//!     .show(&ctx, |ui, m| {
//!         ui.label("Это действие нельзя отменить.");
//!         m.button(ui, "Отмена", ButtonKind::Default).cancel();
//!         m.button(ui, "Удалить", ButtonKind::Danger).primary();
//!     });
//! if out.clicked_primary { /* удалить */ }
//! if out.clicked_cancel { /* закрыть */ }
//! ```

use egui::{
    Align2, Color32, Context, CornerRadius, FontId, Frame, Id, Key, Margin, Response, Sense,
    Shadow, Stroke, StrokeKind, Ui, Vec2,
};

/// Тип иконки заголовка. Рисуем сами, чтобы не тянуть шрифтовые зависимости.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ModalIcon {
    Info,
    Success,
    Warning,
    Error,
    Question,
}

/// Тип кнопки — определяет цвет и приоритет фокуса по умолчанию.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    /// Обычная нейтральная кнопка.
    Default,
    /// Основное действие — акцентный цвет, Enter триггерит.
    Primary,
    /// Опасное действие — красный акцент, Enter НЕ триггерит (нужен явный клик).
    Danger,
}

/// Билдер модального окна.
pub struct Modal<'a> {
    id: Id,
    title: Option<String>,
    icon: Option<ModalIcon>,
    open: Option<&'a mut bool>,
    width: f32,
    max_width: f32,
    max_height: Option<f32>,
    close_on_backdrop: bool,
    close_on_escape: bool,
    enter_when_typing: bool,
}

impl<'a> Modal<'a> {
    /// Создать модалку с уникальным `id_salt` (обычно строка «purpose»).
    #[must_use]
    pub fn new(id_salt: impl std::hash::Hash + std::fmt::Debug) -> Self {
        Self {
            id: Id::new(("egui-modal", id_salt)),
            title: None,
            icon: None,
            open: None,
            width: 380.0,
            max_width: 560.0,
            max_height: None,
            close_on_backdrop: true,
            close_on_escape: true,
            enter_when_typing: false,
        }
    }

    /// Привязать состояние открытости к внешнему `bool`. Esc/крестик/клик
    /// по фону поставят его в `false`.
    #[must_use]
    pub fn open(mut self, open: &'a mut bool) -> Self {
        self.open = Some(open);
        self
    }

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

    /// Потолок высоты карточки. По умолчанию — высота доступной области
    /// минус поля.
    ///
    /// Потолок нужен не только чтобы карточка влезала в экран: `Area` с
    /// `Align2::CENTER_CENTER` позиционируется по размеру **прошлого**
    /// кадра, поэтому содержимое, занимающее всю доступную высоту
    /// (`ScrollArea::auto_shrink(false)`, `set_min_height(available)`),
    /// без потолка растило бы карточку кадр за кадром. С потолком
    /// «доступная высота» — константа, и размер сходится за один кадр.
    ///
    /// Содержимое выше потолка обрезается: если оно может быть сколь
    /// угодно длинным, оберните его в [`egui::ScrollArea`].
    #[must_use]
    pub fn max_height(mut self, h: f32) -> Self {
        self.max_height = Some(h);
        self
    }

    /// Закрывать модалку по клику вне карточки. По умолчанию — да.
    #[must_use]
    pub fn close_on_backdrop(mut self, on: bool) -> Self {
        self.close_on_backdrop = on;
        self
    }

    /// Закрывать по Esc. По умолчанию — да.
    ///
    /// Esc обрабатывается только у **верхней** модалки и только если не
    /// открыт ни один popup, после чего клавиша потребляется
    /// (`InputState::consume_key`) — окно под модалкой на то же нажатие
    /// уже не среагирует.
    #[must_use]
    pub fn close_on_escape(mut self, on: bool) -> Self {
        self.close_on_escape = on;
        self
    }

    /// Разрешить Enter как «primary», когда фокус в текстовом поле.
    ///
    /// По умолчанию `false`: `TextEdit` внутри карточки оставляет Enter
    /// себе, и набор текста не закрывает диалог. Включайте, если в
    /// карточке однострочное поле и Enter должен означать «подтвердить».
    #[must_use]
    pub fn enter_when_typing(mut self, on: bool) -> Self {
        self.enter_when_typing = on;
        self
    }

    /// Отрисовать. `content` рисует тело + кнопки (через
    /// `mediator.button(..)`).
    ///
    /// Возвращает [`ModalOutcome`]: какая кнопка нажата и был ли закрыт.
    pub fn show<R>(
        self,
        ctx: &Context,
        content: impl FnOnce(&mut Ui, &mut ModalMediator) -> R,
    ) -> ModalOutcome<R> {
        let mut outcome: ModalOutcome<R> = ModalOutcome::empty();

        let open_ref = self.open;
        let is_open = open_ref.as_deref().copied().unwrap_or(true);
        if !is_open {
            return outcome;
        }
        outcome.was_open = true;

        let card_id = self.id.with("modal");
        let layer = egui::LayerId::new(egui::Order::Foreground, card_id);

        // Focus trap: egui уводит Tab и клики только в верхний модальный
        // слой. Штатный `egui::Modal` делает ровно это; `UiKind::Modal`
        // сам по себе — нет.
        // `top_modal_layer()` отдаёт значение прошлого кадра, поэтому `None`
        // («модалок не было») означает, что верхняя — мы: только что
        // зарегистрировались. Иначе первый кадр новой модалки был бы глухим
        // к Esc и Enter.
        let is_top = ctx.memory_mut(|m| {
            m.set_modal_layer(layer);
            m.top_modal_layer().is_none_or(|top| top == layer)
        });
        let any_popup_open = egui::Popup::is_any_open(ctx);

        // Клавиши: только у верхней модалки и с потреблением — иначе на
        // одно нажатие реагируют и модалка, и окно под ней.
        // Именно текстовое поле, а не «любой сфокусированный виджет»:
        // сфокусированный чекбокс не должен отменять Enter-подтверждение.
        let typing = ctx.text_edit_focused();
        let key_enter = is_top
            && (self.enter_when_typing || !typing)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
        let key_esc = is_top
            && self.close_on_escape
            && !any_popup_open
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));

        let mut mediator = ModalMediator {
            enter_pressed: key_enter,
            esc_pressed: key_esc,
            clicked_primary: false,
            clicked_cancel: false,
            _phantom: std::marker::PhantomData,
        };

        // Один Area на весь экран — сначала рисуем ЗАТЕМНЕНИЕ, потом на нём
        // карточку. Оба лежат в одной paint-очереди этого Area, порядок
        // гарантирован: сначала прямоугольник фона, затем frame карточки
        // поверх. Никаких отдельных `layer_painter` — они не гарантируют
        // z-порядок внутри одной `Order`.
        let card_w = self.width.min(self.max_width);
        let screen = ctx.content_rect();
        let card_max_h = self
            .max_height
            .unwrap_or_else(|| (screen.height() - CARD_MARGIN * 2.0).max(TITLE_MIN_H));
        let mut backdrop_clicked = false;
        let mut inner_ret: Option<R> = None;

        egui::Area::new(card_id)
            .kind(egui::UiKind::Modal)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .order(egui::Order::Foreground)
            .interactable(true)
            .sense(egui::Sense::hover())
            .show(ctx, |ui| {
                // 1) Затемнение на всю видимую область — как отдельный child
                //    Ui, чтобы поймать клик «мимо карточки».
                let mut backdrop_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .sense(egui::Sense::click_and_drag())
                        .max_rect(screen),
                );
                backdrop_ui.set_min_size(screen.size());
                ui.painter().rect_filled(
                    screen,
                    CornerRadius::ZERO,
                    Color32::from_black_alpha(140),
                );
                if self.close_on_backdrop {
                    backdrop_clicked = backdrop_ui.response().clicked();
                }

                // 2) Карточка — во вложенном scope с собственным sense, чтобы
                //    клики по карточке не «проваливались» на backdrop.
                let card_scope = ui.scope_builder(
                    egui::UiBuilder::new().sense(egui::Sense::click_and_drag()),
                    |ui| {
                        let frame = Frame::new()
                            .fill(ui.visuals().window_fill)
                            .stroke(Stroke::new(
                                1.0,
                                ui.visuals().widgets.noninteractive.bg_stroke.color,
                            ))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::same(0))
                            .shadow(Shadow {
                                offset: [0, 12],
                                blur: 32,
                                spread: 0,
                                color: Color32::from_black_alpha(140),
                            });
                        frame
                            .show(ui, |ui| {
                                ui.set_width(card_w);
                                // Потолок высоты — константа кадра, а не
                                // размер прошлого кадра: см. `max_height`.
                                ui.set_max_height(card_max_h);
                                if self.title.is_some() || self.icon.is_some() {
                                    header(ui, &self.title, self.icon);
                                }
                                Frame::new()
                                    .inner_margin(Margin::symmetric(16, 12))
                                    .show(ui, |ui| content(ui, &mut mediator))
                                    .inner
                            })
                            .inner
                    },
                );
                inner_ret = Some(card_scope.inner);
            });

        outcome.value = inner_ret;
        outcome.clicked_primary = mediator.clicked_primary;
        outcome.clicked_cancel = mediator.clicked_cancel;

        let want_close = mediator.clicked_cancel
            || mediator.clicked_primary
            || key_esc
            || (self.close_on_backdrop && backdrop_clicked);
        // Esc и клик по фону — это отмена, даже если кнопки `.cancel()` в
        // карточке нет: иначе вызывающий не отличит «закрыли» от «ничего».
        if key_esc || (self.close_on_backdrop && backdrop_clicked) {
            outcome.clicked_cancel = true;
        }
        outcome.still_open = !want_close;
        if let Some(open_slot) = open_ref
            && want_close
        {
            *open_slot = false;
        }
        outcome
    }
}

/// Помощник, доступный внутри `content`: рисует стандартные кнопки и
/// принимает `.primary()` / `.cancel()` — по этим тегам Enter и Esc
/// триггерят нужное действие даже без клика мыши.
pub struct ModalMediator<'a> {
    enter_pressed: bool,
    esc_pressed: bool,
    clicked_primary: bool,
    clicked_cancel: bool,
    _phantom: std::marker::PhantomData<&'a ()>,
}

impl<'a> ModalMediator<'a> {
    /// Нарисовать кнопку. Возвращает `ButtonHandle`, на котором `.primary()`
    /// / `.cancel()` объявят её основным / отменным действием.
    #[must_use]
    pub fn button<'b>(
        &'b mut self,
        ui: &mut Ui,
        label: impl Into<String>,
        kind: ButtonKind,
    ) -> ButtonHandle<'a, 'b> {
        let label = label.into();
        let resp = paint_modal_button(ui, &label, kind);
        ButtonHandle {
            resp,
            mediator: self,
            kind,
        }
    }

    /// Провести под контентом «футер» с симметричной раскладкой кнопок:
    /// левый набор жмётся к левому краю карточки, правый — к правому.
    /// Отступы от краёв одинаковые (наследуются от `inner_margin` карточки).
    ///
    /// Внутри замыканий используйте [`FooterSide::button`] — она принимает
    /// те же аргументы, что и [`ModalMediator::button`], и позволяет пометить
    /// кнопку `.primary()` / `.cancel()`.
    pub fn footer(
        &mut self,
        ui: &mut Ui,
        left: impl FnOnce(&mut Ui, &mut FooterSide),
        right: impl FnOnce(&mut Ui, &mut FooterSide),
    ) {
        ui.add_space(6.0);
        // Каждой стороне даём собственный `FooterSide` — так избегаем
        // одновременного `&mut` на `self` из двух замыканий (rustc отклоняет).
        let mut left_side = FooterSide::from_mediator(self);
        let mut right_side = FooterSide::from_mediator(self);
        egui::Sides::new().spacing(8.0).show(
            ui,
            |ui| left(ui, &mut left_side),
            |ui| right(ui, &mut right_side),
        );
        self.clicked_primary |= left_side.clicked_primary | right_side.clicked_primary;
        self.clicked_cancel |= left_side.clicked_cancel | right_side.clicked_cancel;
    }
}

/// Одна из двух сторон футера. Держит копии enter/esc-флагов и локальные
/// clicked_primary/clicked_cancel; после `Sides::show` их результат
/// сливается обратно в [`ModalMediator`].
pub struct FooterSide {
    enter_pressed: bool,
    esc_pressed: bool,
    clicked_primary: bool,
    clicked_cancel: bool,
}

impl FooterSide {
    fn from_mediator(m: &ModalMediator<'_>) -> Self {
        Self {
            enter_pressed: m.enter_pressed,
            esc_pressed: m.esc_pressed,
            clicked_primary: false,
            clicked_cancel: false,
        }
    }

    /// Нарисовать кнопку в футере (75 × 24, тот же стиль, что и у
    /// [`ModalMediator::button`]).
    #[must_use]
    pub fn button<'s>(
        &'s mut self,
        ui: &mut Ui,
        label: impl Into<String>,
        kind: ButtonKind,
    ) -> FooterButtonHandle<'s> {
        let resp = paint_modal_button(ui, &label.into(), kind);
        FooterButtonHandle {
            resp,
            side: self,
            kind,
        }
    }
}

/// Handle кнопки в футере.
pub struct FooterButtonHandle<'s> {
    resp: Response,
    side: &'s mut FooterSide,
    kind: ButtonKind,
}

impl FooterButtonHandle<'_> {
    pub fn primary(self) -> Response {
        let is_click = self.resp.clicked();
        let is_enter = self.side.enter_pressed && !matches!(self.kind, ButtonKind::Danger);
        if is_click || is_enter {
            self.side.clicked_primary = true;
        }
        self.resp
    }
    pub fn cancel(self) -> Response {
        if self.resp.clicked() || self.side.esc_pressed {
            self.side.clicked_cancel = true;
        }
        self.resp
    }
    pub fn plain(self) -> Response {
        self.resp
    }
}

/// Минимальная ширина кнопки и отступ текста от краёв.
const BUTTON_MIN_W: f32 = 75.0;
const BUTTON_PAD_X: f32 = 12.0;
const BUTTON_H: f32 = 24.0;

/// Цвета кнопки — из активной темы (`egui::Visuals`), а не захардкоженные:
/// акцент берётся из `selection.stroke`, опасное действие — из
/// `error_fg_color`, поэтому модалка следует теме приложения.
fn button_colors(visuals: &egui::Visuals, kind: ButtonKind) -> (Color32, Color32) {
    match kind {
        ButtonKind::Default => (
            visuals.widgets.inactive.bg_fill,
            visuals.widgets.inactive.fg_stroke.color,
        ),
        ButtonKind::Primary => {
            let bg = visuals.selection.stroke.color;
            (bg, contrast_ink(bg))
        }
        ButtonKind::Danger => {
            let bg = visuals.error_fg_color;
            (bg, contrast_ink(bg))
        }
    }
}

/// Чёрный или белый текст — по яркости заливки (ITU-R BT.601).
fn contrast_ink(bg: Color32) -> Color32 {
    let l = 0.299 * f32::from(bg.r()) + 0.587 * f32::from(bg.g()) + 0.114 * f32::from(bg.b());
    if l > 150.0 {
        Color32::from_rgb(20, 20, 20)
    } else {
        Color32::WHITE
    }
}

fn paint_modal_button(ui: &mut Ui, label: &str, kind: ButtonKind) -> Response {
    let (bg, fg) = button_colors(ui.visuals(), kind);
    let font = FontId::proportional(12.5);
    // Ширина — по тексту: длинные подписи («Не сохранять», «Autoanalyze»)
    // раньше вылезали за фиксированные 75 px.
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), fg);
    let desired = Vec2::new(
        (galley.rect.width() + BUTTON_PAD_X * 2.0).max(BUTTON_MIN_W),
        BUTTON_H,
    );
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let hover = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let color = if pressed {
        multiply(bg, 0.85)
    } else if hover {
        multiply(bg, 1.1)
    } else {
        bg
    };
    ui.painter().rect_filled(rect, CornerRadius::same(4), color);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, multiply(bg, 0.75)),
        StrokeKind::Inside,
    );
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    resp
}

/// Возвращаемое значение вокруг `button()`. Позволяет пометить кнопку как
/// `primary()` (Enter будет её триггерить) или `cancel()` (Esc/крестик).
pub struct ButtonHandle<'a, 'b> {
    resp: Response,
    mediator: &'b mut ModalMediator<'a>,
    kind: ButtonKind,
}

impl<'a, 'b> ButtonHandle<'a, 'b> {
    /// Пометить как основное действие. Enter триггерит **только** если
    /// это не `Danger` (там нужен явный клик по UX-соображениям).
    pub fn primary(self) -> Response {
        let is_click = self.resp.clicked();
        let is_enter = self.mediator.enter_pressed && !matches!(self.kind, ButtonKind::Danger);
        if is_click || is_enter {
            self.mediator.clicked_primary = true;
        }
        self.resp
    }

    /// Пометить как отменное действие. Esc сработает как клик.
    pub fn cancel(self) -> Response {
        if self.resp.clicked() || self.mediator.esc_pressed {
            self.mediator.clicked_cancel = true;
        }
        self.resp
    }

    /// Обычная кнопка — без Enter/Esc-хука.
    pub fn plain(self) -> Response {
        self.resp
    }
}

/// Что вернула модалка.
pub struct ModalOutcome<R> {
    /// Модалка была открыта **в начале** этого кадра и её содержимое
    /// отрисовано. Закрытие в этом же кадре значение не меняет — см.
    /// [`Self::still_open`].
    pub was_open: bool,
    /// Модалка остаётся открытой после этого кадра. `false` в кадре
    /// закрытия — удобно для «пока открыта, не обрабатывать хоткеи».
    pub still_open: bool,
    pub clicked_primary: bool,
    /// Отмена: кнопка `.cancel()`, Esc или клик по затемнению.
    pub clicked_cancel: bool,
    pub value: Option<R>,
}

impl<R> ModalOutcome<R> {
    fn empty() -> Self {
        Self {
            was_open: false,
            still_open: false,
            clicked_primary: false,
            clicked_cancel: false,
            value: None,
        }
    }
}

/// Поле карточки до края экрана при расчёте потолка высоты.
const CARD_MARGIN: f32 = 16.0;
/// Минимальный потолок: на совсем маленьком экране карточка всё равно
/// должна быть хоть какой-то высоты.
const TITLE_MIN_H: f32 = 64.0;

// ─── Отрисовка заголовка ─────────────────────────────────────────────

fn header(ui: &mut Ui, title: &Option<String>, icon: Option<ModalIcon>) {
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
                    draw_icon(ui, i);
                    ui.add_space(10.0);
                }
                if let Some(t) = title {
                    ui.label(egui::RichText::new(t).size(15.0).strong());
                }
            });
        });
    // Тонкая линия под заголовком — по фактически занятой ширине
    // (`min_rect`), а не по `max_rect`: при клампе `max_width` линия
    // выходила за карточку.
    let sep_color = ui.visuals().widgets.noninteractive.bg_stroke.color;
    let rect = ui.min_rect();
    let y = ui.cursor().min.y;
    ui.painter()
        .hline(rect.x_range(), y, Stroke::new(1.0, sep_color));
}

fn draw_icon(ui: &mut Ui, icon: ModalIcon) {
    let d = 22.0;
    let (rect, _) = ui.allocate_at_least(Vec2::splat(d), Sense::hover());
    let (bg, fg) = match icon {
        ModalIcon::Info => (Color32::from_rgb(58, 120, 214), Color32::WHITE),
        ModalIcon::Success => (Color32::from_rgb(60, 175, 100), Color32::WHITE),
        ModalIcon::Warning => (Color32::from_rgb(230, 170, 40), Color32::BLACK),
        ModalIcon::Error => (Color32::from_rgb(220, 60, 70), Color32::WHITE),
        ModalIcon::Question => (Color32::from_rgb(90, 100, 120), Color32::WHITE),
    };
    ui.painter().circle_filled(rect.center(), d * 0.5, bg);
    let glyph = match icon {
        ModalIcon::Info | ModalIcon::Question => "i",
        ModalIcon::Success => "✓",
        ModalIcon::Warning => "!",
        ModalIcon::Error => "×",
    };
    let final_glyph = if matches!(icon, ModalIcon::Question) {
        "?"
    } else {
        glyph
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        final_glyph,
        FontId::proportional(15.0),
        fg,
    );
}

fn multiply(c: Color32, factor: f32) -> Color32 {
    let f = |v: u8| ((v as f32 * factor).round().clamp(0.0, 255.0)) as u8;
    Color32::from_rgba_premultiplied(f(c.r()), f(c.g()), f(c.b()), c.a())
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Id, Pos2, RawInput, Rect};

    #[test]
    fn button_colors_follow_theme() {
        // Акцент и «опасное» — из Visuals, а не захардкожены: тема меняет их.
        let mut v = egui::Visuals::dark();
        v.selection.stroke.color = Color32::from_rgb(0x47, 0x6B, 0xA2);
        v.error_fg_color = Color32::from_rgb(0xC0, 0x60, 0x58);
        let (bg, fg) = button_colors(&v, ButtonKind::Primary);
        assert_eq!(bg, Color32::from_rgb(0x47, 0x6B, 0xA2));
        assert_eq!(fg, Color32::WHITE, "на тёмной заливке — светлый текст");
        let (bg, _) = button_colors(&v, ButtonKind::Danger);
        assert_eq!(bg, Color32::from_rgb(0xC0, 0x60, 0x58));
        let (bg, fg) = button_colors(&v, ButtonKind::Default);
        assert_eq!(bg, v.widgets.inactive.bg_fill);
        assert_eq!(fg, v.widgets.inactive.fg_stroke.color);
        // Светлый акцент — тёмный текст.
        v.selection.stroke.color = Color32::from_rgb(0xF0, 0xE8, 0x90);
        let (_, fg) = button_colors(&v, ButtonKind::Primary);
        assert_eq!(fg, Color32::from_rgb(20, 20, 20));
    }

    #[test]
    fn long_button_labels_are_not_clipped() {
        let ctx = egui::Context::default();
        let mut widths: Vec<f32> = Vec::new();
        let out = ctx.run_ui(RawInput::default(), |ui| {
            for label in ["OK", "Не сохранять и выйти"] {
                let r = paint_modal_button(ui, label, ButtonKind::Default);
                widths.push(r.rect.width());
            }
        });
        out.drop_without_applying_deltas();
        assert_eq!(widths[0], BUTTON_MIN_W, "короткая подпись — минимум 75 px");
        assert!(
            widths[1] > BUTTON_MIN_W,
            "длинная подпись должна расширять кнопку: {}",
            widths[1]
        );
    }

    /// Кадр с событиями: экран 800×600, часы идут по секунде.
    fn frame(ctx: &Context, events: Vec<egui::Event>, f: impl FnMut(&mut Ui)) {
        let mut raw = RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)));
        raw.events = events;
        let mut f = f;
        let out = ctx.run_ui(raw, |ui| f(ui));
        out.drop_without_applying_deltas();
    }

    fn esc() -> Vec<egui::Event> {
        vec![egui::Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]
    }

    fn enter() -> Vec<egui::Event> {
        vec![egui::Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]
    }

    #[test]
    fn escape_closes_and_is_consumed() {
        let ctx = egui::Context::default();
        let mut open = true;
        frame(&ctx, vec![], |_| {});

        let mut leaked = true;
        let mut cancelled = false;
        let mut still_open = true;
        frame(&ctx, esc(), |ui| {
            let out = Modal::new("esc")
                .open(&mut open)
                .show(ui.ctx(), |ui, _m| ui.label("тело"));
            cancelled = out.clicked_cancel;
            still_open = out.still_open;
            // То, что увидит окно под модалкой на том же кадре.
            leaked = ui.ctx().input(|i| i.key_pressed(Key::Escape));
        });
        assert!(!open, "Esc закрывает модалку");
        assert!(cancelled, "Esc — это отмена, даже без кнопки .cancel()");
        assert!(!still_open, "still_open == false в кадре закрытия");
        assert!(!leaked, "Esc потреблён — окно под модалкой его не увидит");
    }

    #[test]
    fn escape_ignored_when_disabled() {
        let ctx = egui::Context::default();
        let mut open = true;
        frame(&ctx, vec![], |_| {});
        let mut leaked = false;
        frame(&ctx, esc(), |ui| {
            let _ = Modal::new("esc2")
                .open(&mut open)
                .close_on_escape(false)
                .show(ui.ctx(), |ui, _m| ui.label("тело"));
            leaked = ui.ctx().input(|i| i.key_pressed(Key::Escape));
        });
        assert!(open, "close_on_escape(false) — Esc не закрывает");
        assert!(leaked, "и не потребляется: клавиша нужна вызывающему");
    }

    #[test]
    fn enter_yields_to_focused_text_edit() {
        let ctx = egui::Context::default();
        let mut open = true;
        let mut buf = String::new();
        let edit_id = Id::new("modal_edit");

        // 1) Кадр с фокусом в поле.
        frame(&ctx, vec![], |ui| {
            let _ = Modal::new("ent").open(&mut open).show(ui.ctx(), |ui, _m| {
                let r = ui.add(egui::TextEdit::singleline(&mut buf).id(edit_id));
                r.request_focus();
            });
        });
        assert!(ctx.text_edit_focused(), "поле получило фокус");

        // 2) Enter при наборе — модалка его не трогает.
        let mut primary = false;
        let mut seen_by_edit = false;
        frame(&ctx, enter(), |ui| {
            let out = Modal::new("ent").open(&mut open).show(ui.ctx(), |ui, m| {
                let _ = ui.add(egui::TextEdit::singleline(&mut buf).id(edit_id));
                let _ = m.button(ui, "Ок", ButtonKind::Primary).primary();
            });
            primary = out.clicked_primary;
            seen_by_edit = ui.ctx().input(|i| i.key_pressed(Key::Enter));
        });
        assert!(!primary, "Enter во время набора не жмёт primary");
        assert!(seen_by_edit || !open, "Enter остался полю, а не съеден");
    }

    #[test]
    fn enter_triggers_primary_without_text_focus() {
        let ctx = egui::Context::default();
        let mut open = true;
        frame(&ctx, vec![], |ui| {
            let _ = Modal::new("ent2").open(&mut open).show(ui.ctx(), |ui, m| {
                let _ = m.button(ui, "Ок", ButtonKind::Primary).primary();
            });
        });
        let mut primary = false;
        frame(&ctx, enter(), |ui| {
            let out = Modal::new("ent2").open(&mut open).show(ui.ctx(), |ui, m| {
                let _ = m.button(ui, "Ок", ButtonKind::Primary).primary();
            });
            primary = out.clicked_primary;
        });
        assert!(primary, "без фокуса в поле Enter — это primary");
        assert!(!open, "и модалка закрывается");
    }

    #[test]
    fn greedy_content_does_not_grow_the_card() {
        // Содержимое, занимающее всю доступную высоту, раньше растило
        // карточку кадр за кадром (Area с CENTER_CENTER позиционируется по
        // размеру прошлого кадра).
        let ctx = egui::Context::default();
        let mut open = true;
        let mut heights = Vec::new();
        for _ in 0..6 {
            let mut h = 0.0;
            frame(&ctx, vec![], |ui| {
                let out = Modal::new("grow").open(&mut open).show(ui.ctx(), |ui, _m| {
                    let avail = ui.available_height();
                    ui.set_min_height(avail);
                    avail
                });
                h = out.value.unwrap_or(0.0);
            });
            heights.push(h);
        }
        let last = *heights.last().unwrap();
        let prev = heights[heights.len() - 2];
        assert!(
            (last - prev).abs() < 0.5,
            "высота сошлась, а не растёт: {heights:?}"
        );
        assert!(last <= 600.0, "карточка не выше экрана: {heights:?}");
    }

    #[test]
    fn opens_and_closes_via_bool() {
        let ctx = egui::Context::default();
        let mut open = true;
        // Прогрев.
        let mut raw = RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)));
        let out = ctx.run_ui(raw, |_ui| {});
        out.drop_without_applying_deltas();

        // Кадр с открытой модалкой.
        let mut raw2 = RawInput::default();
        raw2.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)));
        let out = ctx.run_ui(raw2, |_ui| {
            let _ = Modal::new("t")
                .title("Заголовок")
                .icon(ModalIcon::Info)
                .open(&mut open)
                .show(&ctx, |ui, m| {
                    ui.label("Тело");
                    let _ = m.button(ui, "Ок", ButtonKind::Primary).primary();
                    let _ = m.button(ui, "Отмена", ButtonKind::Default).cancel();
                });
        });
        out.drop_without_applying_deltas();
        assert!(open, "клик не был — модалка остаётся открытой");
    }
}
