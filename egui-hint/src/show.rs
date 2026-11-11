//! Показ подсказки: по наведению на виджет и вручную.

use egui::{
    Context, Id, InnerResponse, LayerId, Order, PopupAnchor, Rect, RectAlign, Response, Style,
    Tooltip, Ui,
};
use egui_mods_core::overlay::{OverlayMetrics, OverlaySkin};
use egui_mods_core::sanitize::positive_or;

use crate::hint::Hint;

/// Опции показа подсказки.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HintOptions {
    max_width: Option<f32>,
    suppress_while_pressed: bool,
    interactive: bool,
    metrics: OverlayMetrics,
}

impl Default for HintOptions {
    fn default() -> Self {
        Self {
            max_width: None,
            suppress_while_pressed: true,
            interactive: false,
            metrics: OverlayMetrics::default(),
        }
    }
}

impl HintOptions {
    /// Опции по умолчанию.
    pub fn new() -> Self {
        Self::default()
    }

    /// Наружная максимальная ширина подсказки (с рамкой). По умолчанию
    /// `OverlayMetrics::hint_max_width`; нефинитное или неположительное
    /// значение заменяется ею.
    #[must_use]
    pub fn max_width(mut self, width: f32) -> Self {
        self.max_width = Some(width);
        self
    }

    /// Не показывать, пока зажата любая кнопка указателя. По умолчанию
    /// `true`. У интерактивной подсказки ([`HintOptions::interactive`])
    /// нажатие внутри неё самой подсказку не прячет.
    #[must_use]
    pub fn suppress_while_pressed(mut self, on: bool) -> Self {
        self.suppress_while_pressed = on;
        self
    }

    /// Можно ли навести курсор внутрь подсказки (выделить и скопировать
    /// текст, нажать виджеты содержимого): подсказка не закрывается, пока
    /// курсор над ней или на пути к ней. По умолчанию `false`.
    #[must_use]
    pub fn interactive(mut self, on: bool) -> Self {
        self.interactive = on;
        self
    }

    /// Размеры (рамка — `padding`, ширина — `hint_max_width`).
    #[must_use]
    pub fn metrics(mut self, metrics: OverlayMetrics) -> Self {
        self.metrics = metrics;
        self
    }
}

/// Общий показ: рамка и стиль скина только на `Ui` подсказки.
fn show_tooltip<R>(
    mut tooltip: Tooltip<'_>,
    skin: &OverlaySkin,
    opts: &HintOptions,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<InnerResponse<R>> {
    let m = opts.metrics.sanitized();
    let outer = positive_or(opts.max_width.unwrap_or(m.hint_max_width), m.hint_max_width);
    // Рамка: отступ + обводка 1 px с каждой стороны.
    let pad = m.padding.round().clamp(0.0, 127.0);
    let inner = (outer - 2.0 * (pad + 1.0)).max(1.0);
    let owned = skin.clone();
    let interactive = opts.interactive;
    tooltip.popup = tooltip
        .popup
        .frame(skin.frame_with(&m))
        .style(move |s: &mut Style| owned.apply(s))
        .width(outer);
    tooltip.show(|ui| {
        ui.set_max_width(inner);
        ui.spacing_mut().item_spacing.y = 3.0;
        if interactive {
            // `Tooltip` выключает выделение; интерактивной подсказке оно
            // нужно, а выделяемая метка делает её «интерактивной» для egui.
            ui.style_mut().interaction.selectable_labels = true;
        }
        content(ui)
    })
}

/// Прятать ли подсказку из-за зажатой кнопки указателя. `owner` — `Id`
/// владельца подсказки (виджета или [`HintAt`]).
///
/// Нажатие, начатое внутри открытой **интерактивной** подсказки, её не
/// прячет: иначе кнопку или ссылку в ней не нажать, а текст не выделить —
/// подсказка исчезала бы на нажатии, и отпускание приходилось бы в пустоту.
fn suppressed(ctx: &Context, opts: &HintOptions, owner: Id) -> bool {
    if !opts.suppress_while_pressed {
        return false;
    }
    let (down, origin) = ctx.input(|i| (i.pointer.any_down(), i.pointer.press_origin()));
    if !down {
        return false;
    }
    if !opts.interactive {
        return true;
    }
    let area = Tooltip::next_tooltip_id(ctx, owner);
    let inside = origin.is_some_and(|o| {
        ctx.memory(|m| {
            m.areas()
                .visible_last_frame(&LayerId::new(Order::Tooltip, area))
                && m.area_rect(area).is_some_and(|r| r.contains(o))
        })
    });
    !inside
}

/// Подсказка по наведению на виджет: расширение `egui::Response`.
///
/// Задержку и «одна подсказка на слой» ведёт сам egui
/// (`style.interaction.tooltip_delay`, `egui::Tooltip::should_show_tooltip`);
/// своих таймеров и перерисовок нет.
///
/// ```
/// use egui_hint::{Hint, HintExt};
/// use egui_mods_core::overlay::OverlaySkin;
///
/// # egui::__run_test_ui(|ui| {
/// let skin = OverlaySkin::from_style(ui.style());
/// let hint = Hint::new().title("Save").kbd("Ctrl+S");
/// ui.button("Save").hint(&skin, &hint);
/// # });
/// ```
pub trait HintExt {
    /// Подсказка по наведению; пустая подсказка не показывается.
    fn hint(&self, skin: &OverlaySkin, hint: &Hint) -> Option<InnerResponse<()>>;

    /// То же с опциями.
    fn hint_opts(
        &self,
        skin: &OverlaySkin,
        opts: &HintOptions,
        hint: &Hint,
    ) -> Option<InnerResponse<()>>;

    /// Подсказка с произвольным содержимым (скин уже на `Ui`).
    fn hint_with<R>(
        &self,
        skin: &OverlaySkin,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<R>>;

    /// То же с опциями.
    fn hint_with_opts<R>(
        &self,
        skin: &OverlaySkin,
        opts: &HintOptions,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<R>>;
}

impl HintExt for Response {
    fn hint(&self, skin: &OverlaySkin, hint: &Hint) -> Option<InnerResponse<()>> {
        self.hint_opts(skin, &HintOptions::default(), hint)
    }

    fn hint_opts(
        &self,
        skin: &OverlaySkin,
        opts: &HintOptions,
        hint: &Hint,
    ) -> Option<InnerResponse<()>> {
        if hint.is_empty() {
            return None;
        }
        self.hint_with_opts(skin, opts, |ui| hint.show(ui, skin))
    }

    fn hint_with<R>(
        &self,
        skin: &OverlaySkin,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<R>> {
        self.hint_with_opts(skin, &HintOptions::default(), content)
    }

    fn hint_with_opts<R>(
        &self,
        skin: &OverlaySkin,
        opts: &HintOptions,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<R>> {
        let open = self.enabled()
            && !suppressed(&self.ctx, opts, self.id)
            && Tooltip::should_show_tooltip(self, opts.interactive);
        let mut tooltip = Tooltip::for_widget(self);
        tooltip.popup = tooltip.popup.open(open);
        show_tooltip(tooltip, skin, opts, content)
    }
}

/// Подсказка, которую показывает вызывающий, а не наведение на виджет
/// (например, наведение определяется ячейкой, а не виджетом): открыта
/// «всегда», пока зовут `show`. Задержку, кэш содержимого и решение «когда»
/// ведёт вызывающий.
///
/// ```
/// use egui_hint::{Hint, HintAt};
/// use egui_mods_core::overlay::OverlaySkin;
///
/// # egui::__run_test_ui(|ui| {
/// let skin = OverlaySkin::from_style(ui.style());
/// let hint = Hint::new().title("Cell").dim("offset 0x10");
/// HintAt::pointer(egui::Id::unique("cell")).show(ui.ctx(), ui.layer_id(), &skin, &hint);
/// # });
/// ```
#[derive(Clone, Copy, Debug)]
pub struct HintAt {
    id: Id,
    anchor: PopupAnchor,
    align: Option<RectAlign>,
    options: HintOptions,
}

impl HintAt {
    /// Подсказка у указателя; нет указателя — нет подсказки.
    pub fn pointer(id: Id) -> Self {
        Self {
            id,
            anchor: PopupAnchor::Pointer,
            align: None,
            options: HintOptions::default(),
        }
    }

    /// Подсказка у прямоугольника `rect` на стороне `align`; у нефинитного
    /// `rect` подсказки нет.
    pub fn rect(id: Id, rect: Rect, align: RectAlign) -> Self {
        Self {
            id,
            anchor: PopupAnchor::ParentRect(rect),
            align: Some(align),
            options: HintOptions::default(),
        }
    }

    /// Все опции разом.
    #[must_use]
    pub fn options(mut self, options: HintOptions) -> Self {
        self.options = options;
        self
    }

    /// См. [`HintOptions::max_width`].
    #[must_use]
    pub fn max_width(mut self, width: f32) -> Self {
        self.options = self.options.max_width(width);
        self
    }

    /// См. [`HintOptions::suppress_while_pressed`].
    #[must_use]
    pub fn suppress_while_pressed(mut self, on: bool) -> Self {
        self.options = self.options.suppress_while_pressed(on);
        self
    }

    /// См. [`HintOptions::interactive`].
    #[must_use]
    pub fn interactive(mut self, on: bool) -> Self {
        self.options = self.options.interactive(on);
        self
    }

    /// См. [`HintOptions::metrics`].
    #[must_use]
    pub fn metrics(mut self, metrics: OverlayMetrics) -> Self {
        self.options = self.options.metrics(metrics);
        self
    }

    /// Показать подсказку; пустая подсказка не показывается. `layer_id` —
    /// слой владельца (`ui.layer_id()`).
    pub fn show(
        self,
        ctx: &Context,
        layer_id: LayerId,
        skin: &OverlaySkin,
        hint: &Hint,
    ) -> Option<InnerResponse<()>> {
        if hint.is_empty() {
            return None;
        }
        self.show_with(ctx, layer_id, skin, |ui| hint.show(ui, skin))
    }

    /// То же с произвольным содержимым.
    pub fn show_with<R>(
        self,
        ctx: &Context,
        layer_id: LayerId,
        skin: &OverlaySkin,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<R>> {
        if suppressed(ctx, &self.options, self.id) {
            return None;
        }
        // egui не принимает NaN-прямоугольники (`debug_assert!` в раскладке).
        if let PopupAnchor::ParentRect(r) = self.anchor
            && !r.is_finite()
        {
            return None;
        }
        let mut tooltip = Tooltip::always_open(ctx.clone(), layer_id, self.id, self.anchor);
        if let Some(a) = self.align {
            tooltip.popup = tooltip.popup.align(a);
        }
        show_tooltip(tooltip, skin, &self.options, content)
    }
}
