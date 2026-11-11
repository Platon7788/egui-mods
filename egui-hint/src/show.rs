//! Показ подсказки: по наведению на виджет и вручную.

use egui::{
    Context, Event, Id, InnerResponse, Key, LayerId, Order, Popup, PopupAnchor, Rect, RectAlign,
    Response, RichText, Style, Tooltip, Ui,
};
use egui_mods_core::overlay::{OverlayMetrics, OverlaySkin};
use egui_mods_core::sanitize::positive_or;

use crate::hint::Hint;

/// Когда показывать подсказку виджета ([`HintExt`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum HintWhen {
    /// Только у включённого виджета (как `on_hover_ui` egui). По умолчанию.
    #[default]
    Enabled,
    /// Только у выключенного: объяснить, почему он недоступен (как
    /// `on_disabled_hover_ui`).
    Disabled,
    /// У включённого и у выключенного.
    Always,
}

/// Ширина подсказки: наружная (с рамкой) или текста.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Width {
    Outer(f32),
    Text(f32),
}

/// Опции показа подсказки.
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct HintOptions {
    width: Option<Width>,
    suppress_while_pressed: bool,
    interactive: bool,
    when: HintWhen,
    on_focus: bool,
    metrics: OverlayMetrics,
}

impl Default for HintOptions {
    fn default() -> Self {
        Self {
            width: None,
            suppress_while_pressed: true,
            interactive: false,
            when: HintWhen::Enabled,
            on_focus: false,
            metrics: OverlayMetrics::default(),
        }
    }
}

impl HintOptions {
    /// Опции по умолчанию.
    pub fn new() -> Self {
        Self::default()
    }

    /// Наружная максимальная ширина подсказки (с рамкой), как у
    /// `OverlayMetrics::hint_max_width`, `Popup::width` и `card_width`: все
    /// ширины оверлеев наружные. По умолчанию `hint_max_width`; нефинитное
    /// или неположительное значение заменяется им. Перекрывает
    /// [`HintOptions::max_text_width`].
    pub fn max_width(mut self, width: f32) -> Self {
        self.width = Some(Width::Outer(width));
        self
    }

    /// Максимальная ширина **текста** (внутри рамки): наружная получается
    /// прибавлением отступа и обводки скина (`OverlayMetrics::outer_width`).
    /// Нефинитное или неположительное значение — умолчание
    /// `hint_max_width`. Перекрывает [`HintOptions::max_width`].
    pub fn max_text_width(mut self, width: f32) -> Self {
        self.width = Some(Width::Text(width));
        self
    }

    /// Не показывать, пока зажата любая кнопка указателя. По умолчанию
    /// `true`. У интерактивной подсказки ([`HintOptions::interactive`])
    /// нажатие внутри неё самой подсказку не прячет.
    pub fn suppress_while_pressed(mut self, on: bool) -> Self {
        self.suppress_while_pressed = on;
        self
    }

    /// Можно ли навести курсор внутрь подсказки (выделить и скопировать
    /// текст, нажать виджеты содержимого): подсказка не закрывается, пока
    /// курсор над ней или на пути к ней. По умолчанию `false`.
    pub fn interactive(mut self, on: bool) -> Self {
        self.interactive = on;
        self
    }

    /// Когда показывать подсказку виджета: у включённого (по умолчанию),
    /// у выключенного или всегда. На [`HintAt`] не влияет.
    pub fn when(mut self, when: HintWhen) -> Self {
        self.when = when;
        self
    }

    /// Показывать подсказку виджета, пока он в **клавиатурном** фокусе
    /// (фокус получен не нажатием указателя), после задержки стиля
    /// `tooltip_delay`. Подсказка гаснет от нажатия указателя, ввода текста и
    /// любой клавиши, кроме `Tab`/стрелок, и не показывается, пока открыт
    /// попап egui (меню, `ComboBox`); до нового получения фокуса она не
    /// возвращается. Место — под виджетом (`BOTTOM_START`, запасное — над
    /// ним), область та же, что у подсказки по наведению: наведение и фокус
    /// не дают двух подсказок. По умолчанию `false`; на [`HintAt`] не влияет.
    ///
    /// Цена — одно чтение `ctx.data` на кадр у виджета в фокусе; без
    /// перерисовок после показа (одна отложенная — на конец задержки).
    pub fn on_focus(mut self, on: bool) -> Self {
        self.on_focus = on;
        self
    }

    /// Размеры (рамка — `padding`, ширина — `hint_max_width`).
    pub fn metrics(mut self, metrics: OverlayMetrics) -> Self {
        self.metrics = metrics;
        self
    }

    /// Наружная ширина подсказки после санации.
    fn outer_width(&self) -> f32 {
        let m = self.metrics.sanitized();
        match self.width {
            None => m.hint_max_width,
            Some(Width::Outer(w)) => positive_or(w, m.hint_max_width),
            Some(Width::Text(w)) if w.is_finite() && w > 0.0 => m.outer_width(w),
            Some(Width::Text(_)) => m.hint_max_width,
        }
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
    let outer = opts.outer_width();
    let inner = m.content_width(outer).max(1.0);
    let owned = *skin;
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

/// Состояние подсказки по фокусу: хранится в `ctx.data` под `Id` виджета.
#[derive(Clone, Copy, PartialEq)]
struct FocusHint {
    /// Время (секунды `input.time`) получения фокуса.
    since: f64,
    /// Фокус с клавиатуры и подсказку ещё не погасили.
    armed: bool,
}

/// Событие, гасящее подсказку по фокусу: ввод текста, любая клавиша кроме
/// навигации `Tab`/стрелок.
fn dismisses_focus_hint(event: &Event) -> bool {
    match event {
        Event::Text(_) | Event::Paste(_) => true,
        Event::Key { key, pressed, .. } => {
            *pressed
                && !matches!(
                    key,
                    Key::Tab | Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight
                )
        }
        _ => false,
    }
}

/// Ведёт состояние фокуса виджета и говорит, пора ли показывать подсказку
/// по фокусу. Пока идёт задержка — `false` и одна отложенная перерисовка.
fn focus_hint_ready(response: &Response) -> bool {
    let ctx = &response.ctx;
    let key = response.id.with("egui-hint.kbd-focus");
    if !response.has_focus() {
        // Нет фокуса — нет и записи (чтение дешёвое, запись только при её наличии).
        if ctx.data(|d| d.get_temp::<FocusHint>(key).is_some()) {
            ctx.data_mut(|d| d.remove::<FocusHint>(key));
        }
        return false;
    }
    let (now, pressed, released, dismissed) = ctx.input(|i| {
        (
            i.time,
            i.pointer.any_pressed(),
            i.pointer.any_released(),
            i.events.iter().any(dismisses_focus_hint),
        )
    });
    let prev = ctx.data(|d| d.get_temp::<FocusHint>(key));
    let gained = response.gained_focus();
    // Записи нет и фокус не «получен в этом кадре» — он был до включения
    // `on_focus`: происхождение неизвестно, подсказку не показываем.
    let mut state = match prev {
        Some(s) if !gained => s,
        _ => FocusHint {
            since: now,
            armed: gained && !pressed && !released,
        },
    };
    if pressed || dismissed {
        state.armed = false;
    }
    if prev != Some(state) {
        ctx.data_mut(|d| d.insert_temp(key, state));
    }
    if !state.armed || Popup::is_any_open(ctx) {
        return false;
    }
    let delay = positive_or(ctx.global_style().interaction.tooltip_delay, 0.0);
    let left = state.since + f64::from(delay) - now;
    if left > 0.0 {
        ctx.request_repaint_after_secs(left as f32);
        return false;
    }
    true
}

/// Подсказка по наведению на виджет: расширение `egui::Response`,
/// цепочечное, как `on_hover_ui` egui.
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
/// if ui
///     .button("Save")
///     .hint(&skin, Hint::new().title("Save").kbd("Ctrl+S"))
///     .clicked()
/// {
///     // сохранить
/// }
/// ui.button("Open").hint_text(&skin, "Open a file");
/// # });
/// ```
pub trait HintExt: Sized {
    /// Подсказка-данные по наведению; пустая подсказка не показывается.
    fn hint(self, skin: &OverlaySkin, hint: &Hint) -> Self;

    /// То же с опциями.
    fn hint_opts(self, skin: &OverlaySkin, opts: &HintOptions, hint: &Hint) -> Self;

    /// Подсказка-текст (цвет `skin.fg`). Строка собирается, только когда
    /// подсказка показана.
    fn hint_text(self, skin: &OverlaySkin, text: impl Into<String>) -> Self;

    /// Подсказка с произвольным содержимым (скин уже на `Ui`).
    fn hint_ui(self, skin: &OverlaySkin, content: impl FnOnce(&mut Ui)) -> Self;

    /// То же с опциями.
    fn hint_ui_opts(
        self,
        skin: &OverlaySkin,
        opts: &HintOptions,
        content: impl FnOnce(&mut Ui),
    ) -> Self;

    /// Низкоуровневый показ подсказки-данных: ответ области подсказки,
    /// `None` — не показана.
    fn show_hint(
        &self,
        skin: &OverlaySkin,
        opts: &HintOptions,
        hint: &Hint,
    ) -> Option<InnerResponse<()>>;

    /// Низкоуровневый показ произвольного содержимого с его результатом.
    fn show_hint_ui<R>(
        &self,
        skin: &OverlaySkin,
        opts: &HintOptions,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<R>>;
}

impl HintExt for Response {
    fn hint(self, skin: &OverlaySkin, hint: &Hint) -> Self {
        self.hint_opts(skin, &HintOptions::default(), hint)
    }

    fn hint_opts(self, skin: &OverlaySkin, opts: &HintOptions, hint: &Hint) -> Self {
        let _ = self.show_hint(skin, opts, hint);
        self
    }

    fn hint_text(self, skin: &OverlaySkin, text: impl Into<String>) -> Self {
        let _ = self.show_hint_ui(skin, &HintOptions::default(), |ui| {
            ui.label(RichText::new(text).color(skin.fg));
        });
        self
    }

    fn hint_ui(self, skin: &OverlaySkin, content: impl FnOnce(&mut Ui)) -> Self {
        self.hint_ui_opts(skin, &HintOptions::default(), content)
    }

    fn hint_ui_opts(
        self,
        skin: &OverlaySkin,
        opts: &HintOptions,
        content: impl FnOnce(&mut Ui),
    ) -> Self {
        let _ = self.show_hint_ui(skin, opts, content);
        self
    }

    fn show_hint(
        &self,
        skin: &OverlaySkin,
        opts: &HintOptions,
        hint: &Hint,
    ) -> Option<InnerResponse<()>> {
        if hint.is_empty() {
            return None;
        }
        self.show_hint_ui(skin, opts, |ui| hint.show(ui, skin))
    }

    fn show_hint_ui<R>(
        &self,
        skin: &OverlaySkin,
        opts: &HintOptions,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<R>> {
        let state_ok = match opts.when {
            HintWhen::Enabled => self.enabled(),
            HintWhen::Disabled => !self.enabled(),
            HintWhen::Always => true,
        };
        // `should_show_tooltip` сама различает включённый виджет (наведение)
        // и выключенный (указатель в его прямоугольнике).
        // Состояние подсказки по фокусу ведётся каждый кадр — и пока открыта
        // подсказка по наведению: иначе фокус, полученный Tab под указателем,
        // не взводится, а ввод под указателем её не гасит.
        let ready = opts.on_focus && focus_hint_ready(self);
        let open = state_ok
            && !suppressed(&self.ctx, opts, self.id)
            && Tooltip::should_show_tooltip(self, opts.interactive);
        if open {
            return show_tooltip(Tooltip::for_widget(self), skin, opts, content);
        }
        if !ready || !state_ok || suppressed(&self.ctx, opts, self.id) {
            return None;
        }
        let anchor = PopupAnchor::from(self);
        // egui не принимает NaN-прямоугольники (`debug_assert!` в раскладке).
        if let PopupAnchor::ParentRect(r) = anchor
            && !r.is_finite()
        {
            return None;
        }
        let mut tooltip = Tooltip::always_open(self.ctx.clone(), self.layer_id, self.id, anchor);
        tooltip.popup = tooltip
            .popup
            .align(RectAlign::BOTTOM_START)
            .align_alternatives(&[RectAlign::TOP_START]);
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
/// let mut hint = Hint::new();
/// hint.title("Cell").dim("offset 0x10");
/// HintAt::pointer(egui::Id::unique("cell-hint")).show(ui.ctx(), ui.layer_id(), &skin, &hint);
/// # });
/// ```
#[derive(Clone, Copy, Debug)]
#[must_use = "вызовите `.show(…)`"]
pub struct HintAt {
    id: Id,
    anchor: PopupAnchor,
    align: Option<RectAlign>,
    options: HintOptions,
}

impl HintAt {
    /// Подсказка у указателя; нет указателя — нет подсказки.
    ///
    /// `id` — **роль** подсказки («подсказка ячейки»), а не содержимое
    /// (адрес, номер строки): по нему egui заводит слой подсказки и не
    /// освобождает его, `Id` из данных копил бы слои без предела. Смену
    /// содержимого ведёт кэш ([`crate::HintCache`]) или [`crate::HoverDelay`].
    pub fn pointer(id: Id) -> Self {
        Self {
            id,
            anchor: PopupAnchor::Pointer,
            align: None,
            options: HintOptions::default(),
        }
    }

    /// Подсказка у прямоугольника `rect` (в координатах слоя владельца,
    /// трансформация слоя учитывается) на стороне `align`; у нефинитного
    /// `rect` подсказки нет. `id` — роль, не содержимое (см.
    /// [`HintAt::pointer`]).
    pub fn rect(id: Id, rect: Rect, align: RectAlign) -> Self {
        Self {
            id,
            anchor: PopupAnchor::ParentRect(rect),
            align: Some(align),
            options: HintOptions::default(),
        }
    }

    /// Все опции разом.
    pub fn options(mut self, options: HintOptions) -> Self {
        self.options = options;
        self
    }

    /// См. [`HintOptions::max_width`].
    pub fn max_width(mut self, width: f32) -> Self {
        self.options = self.options.max_width(width);
        self
    }

    /// См. [`HintOptions::max_text_width`].
    pub fn max_text_width(mut self, width: f32) -> Self {
        self.options = self.options.max_text_width(width);
        self
    }

    /// См. [`HintOptions::suppress_while_pressed`].
    pub fn suppress_while_pressed(mut self, on: bool) -> Self {
        self.options = self.options.suppress_while_pressed(on);
        self
    }

    /// См. [`HintOptions::interactive`].
    pub fn interactive(mut self, on: bool) -> Self {
        self.options = self.options.interactive(on);
        self
    }

    /// См. [`HintOptions::metrics`].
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
        // `egui::Tooltip` ждёт якорь в глобальных координатах, а
        // прямоугольник задан в координатах слоя владельца (масштаб превью,
        // круговое меню).
        let anchor = match self.anchor {
            PopupAnchor::ParentRect(r) => PopupAnchor::ParentRect(
                ctx.layer_transform_to_global(layer_id).map_or(r, |t| t * r),
            ),
            other => other,
        };
        // egui не принимает NaN-прямоугольники (`debug_assert!` в раскладке).
        if let PopupAnchor::ParentRect(r) = anchor
            && !r.is_finite()
        {
            return None;
        }
        let mut tooltip = Tooltip::always_open(ctx.clone(), layer_id, self.id, anchor);
        if let Some(a) = self.align {
            tooltip.popup = tooltip.popup.align(a);
        }
        show_tooltip(tooltip, skin, &self.options, content)
    }
}
