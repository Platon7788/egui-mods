//! `Popup` — тонкая обёртка над `egui::Popup` в едином скине.

use egui::{
    Context, Id, InnerResponse, LayerId, Order, PopupAnchor, PopupCloseBehavior, RectAlign,
    Response, Ui,
};
use egui_mods_core::overlay::{OverlayMetrics, OverlaySkin};
use egui_mods_core::sanitize::{non_negative_or, positive_or};

use crate::header::header;

/// Результат [`Popup::show`].
#[derive(Debug)]
pub struct PopupOutput<R> {
    /// Результат содержимого.
    pub inner: R,
    /// Панель просит закрыться в этом кадре: Esc, крестик, `ui.close()` или
    /// клик снаружи (если включён `dismiss_on_outside_click`). Показ
    /// прекращает вызывающий — перестав звать `show`.
    pub closed: bool,
    /// Ответ области панели (`rect` — фактический прямоугольник).
    pub response: Response,
}

/// Всплывающая панель у якоря. Обёртка над `egui::Popup`: якорь, перебор
/// сторон, ширина и скин; рамка и цвета берутся из [`OverlaySkin`].
///
/// Закрытие по умолчанию — **только** Esc и крестик заголовка; клик снаружи
/// не закрывает (в отличие от `egui::Popup`, у которого по умолчанию
/// `CloseOnClick`). Клик снаружи включает
/// [`Popup::dismiss_on_outside_click`]. Состояние «открыто» хранит
/// вызывающий: не зовёт `show` — панели нет.
///
/// Скин красит только `Ui` панели: `Style` контекста не меняется.
/// Ограничивается панель **экраном** (так делает `egui::Area`), а не
/// регионом — для панели в углу региона есть [`crate::Card`].
///
/// ```
/// use egui::{Id, Rect, pos2};
/// use egui_mods_core::overlay::OverlaySkin;
/// use egui_popup::{Popup, PopupAnchor};
///
/// # let mut open = true;
/// # egui::__run_test_ui(|ui| {
/// let skin = OverlaySkin::dark();
/// let anchor = Rect::from_min_size(pos2(100.0, 40.0), egui::vec2(80.0, 20.0));
/// if open {
///     if let Some(out) = Popup::new(Id::unique("hint"), &skin)
///         .anchor(PopupAnchor::ParentRect(anchor))
///         .title("Details")
///         .show(ui.ctx(), |ui| ui.label("body"))
///     {
///         open = !out.closed;
///     }
/// }
/// # });
/// ```
#[derive(Debug)]
#[must_use = "вызовите `.show(…)`"]
pub struct Popup<'a> {
    id: Id,
    skin: &'a OverlaySkin,
    metrics: OverlayMetrics,
    anchor: PopupAnchor,
    align: Option<RectAlign>,
    alternatives: Option<&'a [RectAlign]>,
    close_behavior: PopupCloseBehavior,
    width: Option<f32>,
    gap: f32,
    title: Option<&'a str>,
    close_label: &'a str,
    close_hover: &'a str,
}

impl<'a> Popup<'a> {
    /// Панель с `id` и скином. Якорь по умолчанию — указатель.
    pub fn new(id: Id, skin: &'a OverlaySkin) -> Self {
        Self {
            id,
            skin,
            metrics: OverlayMetrics::default(),
            anchor: PopupAnchor::Pointer,
            align: None,
            alternatives: None,
            close_behavior: PopupCloseBehavior::IgnoreClicks,
            width: None,
            gap: 0.0,
            title: None,
            close_label: "Close",
            close_hover: "",
        }
    }

    /// Размеры (рамка — `padding`). По умолчанию [`OverlayMetrics::default`].
    pub fn metrics(mut self, metrics: OverlayMetrics) -> Self {
        self.metrics = metrics;
        self
    }

    /// Якорь: прямоугольник, позиция или указатель.
    pub fn anchor(mut self, anchor: impl Into<PopupAnchor>) -> Self {
        self.anchor = anchor.into();
        self
    }

    /// Предпочтительная сторона относительно якоря.
    pub fn align(mut self, align: RectAlign) -> Self {
        self.align = Some(align);
        self
    }

    /// Запасные стороны, если предпочтительная не помещается на экране.
    pub fn align_alternatives(mut self, alternatives: &'a [RectAlign]) -> Self {
        self.alternatives = Some(alternatives);
        self
    }

    /// Зазор между якорем и панелью (конечное, не меньше нуля).
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = non_negative_or(gap, 0.0);
        self
    }

    /// Наружная ширина панели с рамкой. Без неё панель с заголовком — ширины
    /// [`OverlayMetrics::card_width`], без заголовка — по содержимому.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Заголовок с крестиком ([`header`]); без него содержимое — как есть.
    pub fn title(mut self, title: &'a str) -> Self {
        self.title = Some(title);
        self
    }

    /// Подпись крестика для скринридера и подсказка при наведении.
    /// По умолчанию `"Close"` и без подсказки.
    pub fn close_texts(mut self, label: &'a str, hover: &'a str) -> Self {
        self.close_label = label;
        self.close_hover = hover;
        self
    }

    /// Закрывать ли по клику вне панели. По умолчанию `false`.
    pub fn dismiss_on_outside_click(mut self, on: bool) -> Self {
        self.close_behavior = if on {
            PopupCloseBehavior::CloseOnClickOutside
        } else {
            PopupCloseBehavior::IgnoreClicks
        };
        self
    }

    /// Показать панель поверх всего. `None` — якорь — указатель, а его нет,
    /// или якорь нефинитный (NaN/∞ в прямоугольнике или позиции).
    ///
    /// Панель не привязана ни к какому слою приложения: подсказки виджетов
    /// под ней показываются как обычно. (`egui::Popup` регистрирует себя
    /// открытым на слое-родителе, и egui прячет все подсказки этого слоя —
    /// для постоянной панели на фоновом слое это погасило бы подсказки всего
    /// приложения.) Поведение меню — [`Popup::show_in`].
    pub fn show<R>(
        self,
        ctx: &Context,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<PopupOutput<R>> {
        // Собственный слой-«родитель», на котором нет виджетов: отметка
        // открытой панели никому не мешает.
        let parent = LayerId::new(Order::Foreground, self.id.with("egui-popup.parent"));
        self.show_on(ctx, parent, content)
    }

    /// То же, но панель привязана к слою `ui`, как меню и `ComboBox` egui:
    /// пока она открыта, egui прячет подсказки виджетов этого слоя (чтобы
    /// подсказка фона не легла поверх панели). Для временной панели «по
    /// клику»; постоянной — [`Popup::show`].
    pub fn show_in<R>(self, ui: &Ui, content: impl FnOnce(&mut Ui) -> R) -> Option<PopupOutput<R>> {
        self.show_on(ui.ctx(), ui.layer_id(), content)
    }

    fn show_on<R>(
        self,
        ctx: &Context,
        layer: LayerId,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<PopupOutput<R>> {
        let Self {
            id,
            skin,
            metrics,
            anchor,
            align,
            alternatives,
            close_behavior,
            width,
            gap,
            title,
            close_label,
            close_hover,
        } = self;
        // egui не принимает NaN-прямоугольники (`debug_assert!` в раскладке).
        let finite = match anchor {
            PopupAnchor::ParentRect(r) => r.is_finite(),
            PopupAnchor::Position(p) => p.is_finite(),
            PopupAnchor::Pointer | PopupAnchor::PointerFixed => true,
        };
        if !finite {
            return None;
        }
        let owned = skin.clone();
        let m = metrics.sanitized();
        // Заголовок прижимает крестик к правому краю, поэтому у панели с
        // заголовком ширина обязана быть определённой: без явной —
        // `card_width`. Без заголовка и без `width` панель по содержимому.
        let outer_w = match (width, title) {
            (Some(w), _) => Some(positive_or(w, m.card_width)),
            (None, Some(_)) => Some(m.card_width),
            (None, None) => None,
        };
        let pad = m.padding.round().clamp(0.0, 127.0);
        let inner_w = outer_w.map(|w| (w - 2.0 * (pad + 1.0)).max(0.0));
        let mut popup = egui::Popup::new(id, ctx.clone(), anchor, layer)
            .close_behavior(close_behavior)
            .gap(gap)
            .frame(skin.frame_with(&metrics))
            .style(move |s: &mut egui::Style| owned.apply(s));
        if let Some(a) = align {
            popup = popup.align(a);
        }
        if let Some(alts) = alternatives {
            popup = popup.align_alternatives(alts);
        }
        if let Some(w) = outer_w {
            popup = popup.width(w);
        }
        let InnerResponse { inner, response } = popup.show(|ui| {
            if let Some(w) = inner_w {
                ui.set_width(w);
            }
            if let Some(t) = title
                && header(ui, skin, t, close_label, close_hover)
            {
                ui.close();
            }
            content(ui)
        })?;
        Some(PopupOutput {
            inner,
            closed: response.should_close(),
            response,
        })
    }
}

/// Контекстное меню по правому клику на `response` в скине: обёртка над
/// `egui::Popup::context_menu` (открытие, закрытие кликом и позиция у
/// указателя — как в egui), стиль меню egui плюс скин на `Ui` меню.
///
/// ```
/// use egui_mods_core::overlay::OverlaySkin;
///
/// # egui::__run_test_ui(|ui| {
/// let skin = OverlaySkin::dark();
/// let r = ui.label("right click me");
/// egui_popup::context_menu(&r, &skin, |ui| {
///     if ui.button("Copy").clicked() {
///         ui.close();
///     }
/// });
/// # });
/// ```
pub fn context_menu<R>(
    response: &Response,
    skin: &OverlaySkin,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<InnerResponse<R>> {
    let owned = skin.clone();
    egui::Popup::context_menu(response)
        .frame(skin.frame())
        .style(move |s: &mut egui::Style| owned.apply_menu(s))
        .show(content)
}
