//! Рамка окна без системных декораций: заголовок с кнопками и зоны
//! изменения размера. Модуль только рисует и ставит команды во [`Frame`] —
//! к окну ОС он не прикасается (типов winit здесь нет).
//!
//! Кнопки системы нарисованы линиями (не глифами шрифта) в стиле рамки
//! E-NxT: крест / квадрат / «восстановить» / черта в квадрате `[-r, +r]`,
//! координаты привязаны к физическим пикселям, чтобы штрих 1.5 px оставался
//! чётким при любом масштабе. Закрашенного прямоугольника под курсором нет:
//! наведение приподнимает значок (небольшой zoom) и делает его ярче, а
//! значок «закрыть» уходит в цвет опасности.

use egui::{
    Area, Color32, CornerRadius, CursorIcon, FontId, Id, Order, Painter, Pos2, Rect, Response,
    Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::ctl::{Frame, ResizeDir};
use egui_mods_core::sanitize::{clamp_or, non_negative_or};

/// Насколько приглушён значок кнопки в покое относительно `fg`.
const REST_DIM: f32 = 0.7;

/// Внешний вид рамки: размеры и цвета заголовка и зон ресайза.
#[derive(Debug, Clone, PartialEq)]
pub struct ChromeStyle {
    /// Высота полосы заголовка, точки.
    pub height: f32,
    /// Ширина одной кнопки системы, точки.
    pub button_width: f32,
    /// Фон полосы заголовка.
    pub bg: Color32,
    /// Цвет текста заголовка; значки кнопок в покое — его приглушённый вариант.
    pub fg: Color32,
    /// Цвет значка под курсором (кроме «закрыть»).
    pub hover: Color32,
    /// Цвет значка «закрыть» под курсором (цвет опасности).
    pub close_hover: Color32,
    /// Длительность плавного перехода наведения, секунды.
    pub hover_fade: f32,
    /// Толщина зон изменения размера вдоль краёв, точки.
    pub edge: f32,
    /// Сторона квадратных зон в углах, точки (больше `edge`: в угол легче попасть).
    pub corner: f32,
    /// Половина стороны квадрата значка, точки.
    pub icon_radius: f32,
    /// Во сколько раз значок вырастает под курсором (1.0 — без подъёма).
    pub hover_zoom: f32,
}

impl ChromeStyle {
    /// Максимальный публичный размер, точки; фактические зоны дополнительно
    /// ограничиваются полосой/окном. Ноль отключает соответствующий размер.
    pub const MAX_SIZE: f32 = 4096.0;
    /// Максимальное время перехода наведения, секунды.
    pub const MAX_HOVER_FADE: f32 = 10.0;
    /// Максимальное увеличение значка при наведении.
    pub const MAX_HOVER_ZOOM: f32 = 16.0;

    /// Возвращает конечные ограниченные числа, сохраняя цвета и обычные
    /// значения. NaN/бесконечность заменяются штатными defaults.
    #[must_use]
    pub fn normalized(&self) -> Self {
        let defaults = Self::default();
        let mut style = self.clone();
        style.height = clamp_or(style.height, 0.0, Self::MAX_SIZE, defaults.height);
        style.button_width = clamp_or(
            style.button_width,
            0.0,
            Self::MAX_SIZE,
            defaults.button_width,
        );
        style.hover_fade = clamp_or(
            style.hover_fade,
            0.0,
            Self::MAX_HOVER_FADE,
            defaults.hover_fade,
        );
        style.edge = clamp_or(style.edge, 0.0, Self::MAX_SIZE, defaults.edge);
        style.corner = clamp_or(style.corner, 0.0, Self::MAX_SIZE, defaults.corner);
        style.icon_radius = clamp_or(style.icon_radius, 0.0, Self::MAX_SIZE, defaults.icon_radius);
        style.hover_zoom = clamp_or(
            style.hover_zoom,
            0.0,
            Self::MAX_HOVER_ZOOM,
            defaults.hover_zoom,
        );
        style
    }

    /// Стиль из визуала egui: фон — `panel_fill`, текст и подсветка — цвета
    /// текста, «закрыть» — `error_fg_color`. Размеры по умолчанию: высота 28,
    /// кнопка 46, переход 0.08 с, край 6, угол 14, значок 6, подъём 1.20.
    #[must_use]
    pub fn from_visuals(v: &egui::Visuals) -> Self {
        Self {
            height: 28.0,
            button_width: 46.0,
            bg: v.panel_fill,
            fg: v.text_color(),
            hover: v.strong_text_color(),
            close_hover: v.error_fg_color,
            hover_fade: 0.08,
            edge: 6.0,
            corner: 14.0,
            icon_radius: 6.0,
            hover_zoom: 1.20,
        }
    }
}

impl Default for ChromeStyle {
    /// Стиль тёмной темы egui.
    fn default() -> Self {
        Self::from_visuals(&egui::Visuals::dark())
    }
}

/// Что делает кнопка «свернуть» заголовка.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MinimizeAction {
    /// Свернуть окно на панель задач (`Frame::minimize`).
    #[default]
    Minimize,
    /// Спрятать окно в трей (`Frame::hide_to_tray`). Без трея (или если значок
    /// создать нельзя) хост сворачивает окно обычным способом.
    HideToTray,
}

/// Параметры заголовка окна.
#[derive(Clone, Copy)]
pub struct TitleBar<'a> {
    /// Текст заголовка; не влезающий в полосу обрезается с «…».
    pub title: &'a str,
    /// Необязательная иконка слева от текста.
    pub icon: Option<&'a egui::TextureHandle>,
    /// Внешний вид.
    pub style: &'a ChromeStyle,
    /// Действие кнопки «свернуть» (по умолчанию — обычное сворачивание).
    pub minimize: MinimizeAction,
    /// Доступные имена оконных кнопок (AccessKit); по умолчанию русские.
    pub labels: ChromeLabels<'a>,
}

impl<'a> TitleBar<'a> {
    /// Заголовок без иконки, обычное «свернуть», подписи по умолчанию.
    #[must_use]
    pub fn new(title: &'a str, style: &'a ChromeStyle) -> Self {
        Self {
            title,
            icon: None,
            style,
            minimize: MinimizeAction::default(),
            labels: ChromeLabels::default(),
        }
    }
}

/// Локализуемые доступные имена оконных кнопок.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChromeLabels<'a> {
    /// Свернуть окно.
    pub minimize: &'a str,
    /// Развернуть окно.
    pub maximize: &'a str,
    /// Восстановить размер окна.
    pub restore: &'a str,
    /// Закрыть окно.
    pub close: &'a str,
}

impl Default for ChromeLabels<'_> {
    fn default() -> Self {
        Self {
            minimize: "Свернуть",
            maximize: "Развернуть",
            restore: "Восстановить",
            close: "Закрыть окно",
        }
    }
}

impl ChromeLabels<'_> {
    /// Английские имена (по умолчанию — русские).
    pub const ENGLISH: Self = Self {
        minimize: "Minimize",
        maximize: "Maximize",
        restore: "Restore",
        close: "Close window",
    };
}

/// Какую кнопку системы рисовать.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WinButton {
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// Рисует заголовок окна в `ui`: полоса во всю доступную ширину высотой
/// `style.height`, слева иконка и название, справа кнопки «свернуть»,
/// «развернуть/восстановить», «закрыть».
///
/// Действия пользователя уходят командами во `frame`: «свернуть» —
/// `minimize()` либо, при `TitleBar::minimize == HideToTray`, `hide_to_tray()`,
/// «развернуть» — `toggle_maximize()`, «закрыть» — `close()`; нажатие с
/// движением на пустой части — `begin_drag()`, двойной клик по ней —
/// `toggle_maximize()`. Кнопки перетаскивание не начинают. Возвращает отклик
/// всей полосы (только hover).
///
/// Имена кнопок для AccessKit берутся из [`TitleBar::labels`].
///
/// Если заголовок кладут в `Panel::top`, контейнеру нужен `Frame::NONE`:
/// отступы рамки по умолчанию дают двухцветный край вокруг полосы.
pub fn title_bar(ui: &mut Ui, frame: &mut Frame, bar: &TitleBar<'_>) -> Response {
    title_bar_impl(
        ui,
        frame,
        bar,
        &TitleLayout::default(),
        TitleSlots::default(),
    )
}

/// Какие кнопки системы рисует заголовок. Выключенная кнопка не рисуется и
/// места не занимает; остальные сдвигаются к правому краю.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowButtons {
    /// «Свернуть».
    pub minimize: bool,
    /// «Развернуть / восстановить».
    pub maximize: bool,
    /// «Закрыть».
    pub close: bool,
}

impl WindowButtons {
    /// Все три кнопки (по умолчанию).
    pub const ALL: Self = Self {
        minimize: true,
        maximize: true,
        close: true,
    };
    /// Только «закрыть» — диалоги и палитры.
    pub const CLOSE_ONLY: Self = Self {
        minimize: false,
        maximize: false,
        close: true,
    };
    /// Без кнопок системы (окно закрывает само приложение).
    pub const NONE: Self = Self {
        minimize: false,
        maximize: false,
        close: false,
    };

    fn count(self) -> usize {
        usize::from(self.minimize) + usize::from(self.maximize) + usize::from(self.close)
    }
}

impl Default for WindowButtons {
    fn default() -> Self {
        Self::ALL
    }
}

/// Раскладка заголовка со слотами приложения ([`title_bar_with`]). Умолчания
/// ничего не меняют: три кнопки системы, слоты пусты.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TitleLayout {
    /// Какую долю места правее иконки может занять название (0..=1), когда
    /// есть слот меню. Остаток достаётся меню: название усекается «…» раньше,
    /// чем меню начнёт прятать пункты. По умолчанию 0.4.
    pub title_share: f32,
    /// Зазор между названием, меню и слотом справа, точки. По умолчанию 6.
    pub gap: f32,
    /// Кнопки системы.
    pub buttons: WindowButtons,
    /// Разворачивает ли окно двойной клик по пустой части. `None` — как
    /// кнопка «развернуть» (`buttons.maximize`): у диалога без неё двойной
    /// клик тоже не разворачивает. По умолчанию `None`.
    pub double_click_maximize: Option<bool>,
}

impl Default for TitleLayout {
    fn default() -> Self {
        Self {
            title_share: 0.4,
            gap: 6.0,
            buttons: WindowButtons::ALL,
            double_click_maximize: None,
        }
    }
}

type SlotFn<'a> = Box<dyn FnOnce(&mut Ui) + 'a>;

/// Слоты заголовка, которые заполняет приложение в замыкании
/// [`title_bar_with`]. Порядок вызовов не важен: хост сам рисует сначала
/// слот справа (он главнее), потом название и меню.
#[derive(Default)]
pub struct TitleSlots<'a> {
    menu: Option<SlotFn<'a>>,
    trailing: Option<SlotFn<'a>>,
}

impl<'a> TitleSlots<'a> {
    /// Меню (или другое содержимое) правее названия. Получает дочерний `Ui`
    /// слева направо, по центру по вертикали, шириной в остаток между
    /// названием и слотом справа; не влезшее обрезается клипом, поэтому полоса
    /// меню (`egui_menu::MenuBar`) сама прячет пункты в «…».
    pub fn menu(&mut self, content: impl FnOnce(&mut Ui) + 'a) -> &mut Self {
        self.menu = Some(Box::new(content));
        self
    }

    /// Кнопки и значки справа, перед кнопками системы ([`IconButton`]). Дочерний
    /// `Ui` идёт **справа налево** без зазоров (встык, как кнопки системы;
    /// промежуток — `ui.add_space`): первый добавленный виджет — крайний правый.
    /// При нехватке места этот слот главнее меню — сжимается меню.
    pub fn trailing(&mut self, content: impl FnOnce(&mut Ui) + 'a) -> &mut Self {
        self.trailing = Some(Box::new(content));
        self
    }
}

/// [`title_bar`] со слотами приложения и настраиваемой раскладкой: меню правее
/// названия, значки справа, свой набор кнопок системы.
///
/// Занятое слотами не переносит окно и не разворачивает его двойным кликом —
/// клики достаются слотам; левее меню (название) и между меню и слотом справа
/// окно переносится как обычно. Слот должен занять своё место
/// (`ui.allocate_*`, `ui.add`): виджеты, поставленные через `interact`/`put`
/// без выделения места, зона переноса перекрыла бы. Без слотов и с
/// `TitleLayout::default()` поведение такое же, как у [`title_bar`].
///
/// ```no_run
/// # use egui_host::chrome::*;
/// # fn f(ui: &mut egui::Ui, frame: &mut egui_host::Frame, style: &ChromeStyle) {
/// title_bar_with(
///     ui,
///     frame,
///     &TitleBar::new("Моё приложение", style),
///     TitleLayout {
///         buttons: WindowButtons { maximize: false, ..WindowButtons::ALL },
///         ..TitleLayout::default()
///     },
///     |slots| {
///         slots.trailing(|ui| {
///             if IconButton::new("⚙", "Настройки").show(ui, style).clicked() {
///                 // ...
///             }
///         });
///     },
/// );
/// # }
/// ```
pub fn title_bar_with<'a>(
    ui: &mut Ui,
    frame: &mut Frame,
    bar: &TitleBar<'_>,
    layout: TitleLayout,
    content: impl FnOnce(&mut TitleSlots<'a>),
) -> Response {
    let mut slots = TitleSlots::default();
    content(&mut slots);
    title_bar_impl(ui, frame, bar, &layout, slots)
}

fn title_bar_impl(
    ui: &mut Ui,
    frame: &mut Frame,
    bar: &TitleBar<'_>,
    layout: &TitleLayout,
    slots: TitleSlots<'_>,
) -> Response {
    let labels = &bar.labels;
    let normalized = bar.style.normalized();
    let style = &normalized;
    let bar = TitleBar { style, ..*bar };
    let defaults = TitleLayout::default();
    let share = clamp_or(layout.title_share, 0.0, 1.0, defaults.title_share);
    let gap = non_negative_or(layout.gap, defaults.gap);
    let buttons = layout.buttons;
    let width = non_negative_or(
        ui.available_width(),
        non_negative_or(ui.clip_rect().width(), 0.0),
    );
    let height = style
        .height
        .min(non_negative_or(ui.available_height(), style.height));
    let size = vec2(width, height);
    let (strip, strip_resp) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(strip);
    painter.rect_filled(strip, CornerRadius::ZERO, style.bg);

    // Кнопки справа налево: закрыть, развернуть, свернуть (выключенные
    // пропускаются, остальные прижимаются к краю).
    let n = buttons.count();
    let bw = if n == 0 {
        0.0
    } else {
        style.button_width.min(width / n as f32)
    };
    let button_rect = |i: usize| {
        let i = i as f32;
        Rect::from_min_max(
            pos2(strip.right() - bw * (i + 1.0), strip.top()),
            pos2(strip.right() - bw * i, strip.bottom()),
        )
    };
    let mid = if frame.maximized() {
        WinButton::Restore
    } else {
        WinButton::Maximize
    };
    let base = ui.scope_id().with("egui_host_titlebar");
    let mut slot_i = 0;
    if buttons.close {
        let r = button_rect(slot_i);
        slot_i += 1;
        if window_button(ui, base.with("close"), r, WinButton::Close, style, labels).clicked() {
            frame.close();
        }
    }
    if buttons.maximize {
        let r = button_rect(slot_i);
        slot_i += 1;
        if window_button(ui, base.with("max"), r, mid, style, labels).clicked() {
            frame.toggle_maximize();
        }
    }
    if buttons.minimize {
        let r = button_rect(slot_i);
        if window_button(ui, base.with("min"), r, WinButton::Minimize, style, labels).clicked() {
            match bar.minimize {
                MinimizeAction::Minimize => frame.minimize(),
                MinimizeAction::HideToTray => frame.hide_to_tray(),
            }
        }
    }
    let buttons_left = strip.right() - bw * n as f32;

    // Слот справа главнее: он занимает место раньше названия и меню.
    let child_ui = |ui: &mut Ui, rect: Rect, salt: &str, layout: egui::Layout| {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(salt)
                .max_rect(rect)
                .layout(layout),
        );
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        child
    };
    let mut right_edge = buttons_left;
    if let Some(trailing) = slots.trailing {
        let rect = Rect::from_min_max(strip.min, pos2(buttons_left, strip.bottom()));
        if rect.is_finite() && rect.width() > 0.0 {
            let layout = egui::Layout::right_to_left(egui::Align::Center);
            let mut child = child_ui(ui, rect, "egui_host_titlebar_trailing", layout);
            // Значки встык, как кнопки системы; зазор — `ui.add_space`.
            child.spacing_mut().item_spacing = Vec2::ZERO;
            trailing(&mut child);
            let used = child.min_rect();
            if used.width() > 0.0 && used.is_finite() {
                right_edge = (used.left() - gap).clamp(strip.left(), buttons_left);
            }
        }
    }

    // Название и меню — левее слота справа. Двойной клик важнее начала переноса.
    let drag_rect = Rect::from_min_max(strip.min, pos2(right_edge, strip.bottom()));
    // Меню занимает середину; перенос остаётся слева и справа от него.
    let mut zones = [drag_rect, Rect::NOTHING];
    match slots.menu {
        None => {
            paint_title(&painter, drag_rect, &bar, None, 0.0);
        }
        Some(menu) => {
            // Меню всегда остаётся минимум — квадрат высоты полосы (гамбургер
            // полосы меню): иначе при длинном названии меню пропало бы целиком.
            let reserve = style.height.min(drag_rect.width()) + gap;
            let title_end = paint_title(&painter, drag_rect, &bar, Some(share), reserve);
            let left = (title_end + gap).min(drag_rect.right());
            let menu_rect = Rect::from_min_max(
                pos2(left, strip.top()),
                pos2(drag_rect.right().max(left), strip.bottom()),
            );
            if menu_rect.is_finite() {
                let layout = egui::Layout::left_to_right(egui::Align::Center);
                let mut child = child_ui(ui, menu_rect, "egui_host_titlebar_slot", layout);
                menu(&mut child);
                let used = child.min_rect();
                if used.width() > 0.0 {
                    zones = [
                        Rect::from_min_max(strip.min, pos2(left, strip.bottom())),
                        Rect::from_min_max(
                            pos2(used.right().min(drag_rect.right()), strip.top()),
                            drag_rect.right_bottom(),
                        ),
                    ];
                }
            }
        }
    }
    let double_click_maximizes = layout.double_click_maximize.unwrap_or(buttons.maximize);
    for (i, zone) in zones.into_iter().enumerate() {
        if zone.is_finite() && zone.width() > 0.0 {
            // Не `click_and_drag()`: он делает зону фокусируемой, и Tab
            // останавливался бы на безымянной пустоте.
            let sense = Sense::CLICK | Sense::DRAG;
            let drag = ui.interact(zone, base.with(("drag", i)), sense);
            if drag.double_clicked() {
                if double_click_maximizes {
                    frame.toggle_maximize();
                }
            } else if drag.drag_started_by(egui::PointerButton::Primary) {
                frame.begin_drag();
            }
        }
    }
    strip_resp
}

/// Иконка и название слева; текст обрезается «…» по границе `area` (с
/// `share` — не шире этой доли места правее иконки и с запасом `reserve` справа).
/// Возвращает правый край нарисованного.
fn paint_title(
    painter: &Painter,
    area: Rect,
    bar: &TitleBar<'_>,
    share: Option<f32>,
    reserve: f32,
) -> f32 {
    let style = bar.style;
    let mut x = area.left() + 10.0;
    if let Some(tex) = bar.icon {
        let side = (style.height.min(area.height()).max(0.0) * 0.6).round();
        let r = Rect::from_min_size(pos2(x, area.center().y - side / 2.0), Vec2::splat(side));
        painter.image(
            tex.id(),
            r,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        x += side + 8.0;
    }
    let mut wrap = area.right() - 8.0 - x;
    if let Some(share) = share {
        wrap = wrap.min(((area.right() - x) * share).max(0.0));
    }
    wrap = wrap.min(area.right() - x - reserve);
    if wrap <= 0.0 || bar.title.is_empty() {
        return x;
    }
    let mut job = egui::text::LayoutJob::simple(
        bar.title.to_owned(),
        FontId::proportional(13.0),
        style.fg,
        wrap,
    );
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = painter.layout_job(job);
    let y = area.center().y - galley.size().y / 2.0;
    let end = x + galley.size().x;
    painter.galley(pos2(x, y), galley, style.fg);
    end
}

fn window_button(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    kind: WinButton,
    style: &ChromeStyle,
    labels: &ChromeLabels<'_>,
) -> Response {
    let mut resp = ui.interact(rect, id, Sense::click());
    egui_mods_core::input::filter_button_activation(ui, &mut resp);
    let label = match kind {
        WinButton::Minimize => labels.minimize,
        WinButton::Maximize => labels.maximize,
        WinButton::Restore => labels.restore,
        WinButton::Close => labels.close,
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    if resp.has_focus() {
        ui.painter_at(rect).line_segment(
            [
                rect.left_bottom() + vec2(8.0, -3.0),
                rect.right_bottom() + vec2(-8.0, -3.0),
            ],
            Stroke::new(1.0, style.fg),
        );
    }
    // animate_bool_with_time сама просит перерисовку, пока значение движется.
    let t = ui
        .ctx()
        .animate_bool_with_time(id, resp.hovered(), style.hover_fade);
    let painter = ui.painter_at(rect);
    let center = snap_pos(rect.center(), painter.pixels_per_point());

    // Наведение: значок приподнимается и светлеет; «закрыть» уходит в цвет
    // опасности вместо красной плашки.
    let limit = (rect.width().min(rect.height()) * 0.5 - 2.0).max(0.0);
    let base = style.icon_radius.min(limit / style.hover_zoom.max(1.0));
    let r = base * (1.0 + (style.hover_zoom - 1.0) * t);
    let is_close = kind == WinButton::Close;
    let rest = style.fg.gamma_multiply(REST_DIM);
    let hot = if is_close {
        style.close_hover
    } else {
        style.hover
    };
    let col = rest.lerp_to_gamma(hot, t);
    let stroke = Stroke::new(if is_close { 1.8 } else { 1.5 }, col);
    match kind {
        WinButton::Minimize => draw_minimize(&painter, center, r, stroke),
        WinButton::Maximize => draw_maximize(&painter, center, r, stroke),
        WinButton::Restore => draw_restore(&painter, center, r, stroke, col),
        WinButton::Close => draw_close(&painter, center, r, stroke),
    }
    resp
}

/// Кнопка-значок для слота справа ([`TitleSlots::trailing`]) в стиле кнопок
/// системы: на всю высоту полосы, наведение и фокус — сменой цвета внутри
/// формы (без заливки), фокус — подчёркивание, доступное имя и подсказка из
/// `label`.
///
/// `glyph` рисуется шрифтом `font` (по умолчанию пропорциональный 16 pt); для
/// значков `egui-icons` — `FontId::new(16.0, Icon::family())` и кодовая точка
/// значка. Размер глифа не больше [`IconButton::MAX_GLYPH_SIZE`] (16): крупнее
/// значок выглядел бы тяжелее линейных значков кнопок системы, поэтому больший
/// размер молча зажимается.
#[derive(Debug, Clone)]
pub struct IconButton<'a> {
    glyph: &'a str,
    label: &'a str,
    font: Option<FontId>,
    enabled: bool,
}

impl<'a> IconButton<'a> {
    /// Наибольший размер глифа, pt; и размер по умолчанию.
    pub const MAX_GLYPH_SIZE: f32 = 16.0;

    /// Кнопка с глифом и подписью (она же доступное имя и подсказка).
    #[must_use]
    pub fn new(glyph: &'a str, label: &'a str) -> Self {
        Self {
            glyph,
            label,
            font: None,
            enabled: true,
        }
    }

    /// Шрифт глифа; размер больше [`Self::MAX_GLYPH_SIZE`] (и нечисло)
    /// зажимается.
    #[must_use]
    pub fn font(mut self, font: FontId) -> Self {
        self.font = Some(font);
        self
    }

    /// Выключенная кнопка приглушена и не нажимается.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Рисует кнопку в `ui` (в слоте справа — следующей слева от предыдущей).
    pub fn show(self, ui: &mut Ui, style: &ChromeStyle) -> Response {
        let style = style.normalized();
        let h = non_negative_or(ui.available_height(), style.height).min(style.height);
        let w = style
            .button_width
            .min(non_negative_or(ui.available_width(), 0.0));
        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, mut resp) = ui.allocate_exact_size(vec2(w, h), sense);
        egui_mods_core::input::filter_button_activation(ui, &mut resp);
        let label = self.label;
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, self.enabled, label));
        let hot = self.enabled && (resp.hovered() || resp.has_focus());
        let t = ui
            .ctx()
            .animate_bool_with_time(resp.id, hot, style.hover_fade);
        let rest = style.fg.gamma_multiply(REST_DIM);
        let col = if self.enabled {
            rest.lerp_to_gamma(style.hover, t)
        } else {
            rest.gamma_multiply(0.5)
        };
        let painter = ui.painter_at(rect);
        let mut font = self
            .font
            .unwrap_or_else(|| FontId::proportional(Self::MAX_GLYPH_SIZE));
        font.size = clamp_or(font.size, 1.0, Self::MAX_GLYPH_SIZE, Self::MAX_GLYPH_SIZE);
        let galley = painter.layout_no_wrap(self.glyph.to_owned(), font, Color32::PLACEHOLDER);
        let pos =
            egui_mods_core::text::ink_centered(rect.center(), &galley, painter.pixels_per_point());
        painter.galley(pos, galley, col);
        if resp.has_focus() {
            painter.line_segment(
                [
                    rect.left_bottom() + vec2(8.0, -3.0),
                    rect.right_bottom() + vec2(-8.0, -3.0),
                ],
                Stroke::new(1.0, style.fg),
            );
        }
        resp.on_hover_text(label)
    }
}

/// Привязывает точку к середине физического пикселя: штрих по центру ложится
/// на одну строку/столбец, а не на две.
fn snap_pos(p: Pos2, ppp: f32) -> Pos2 {
    let snap = |v: f32| ((v * ppp).floor() + 0.5) / ppp;
    pos2(snap(p.x), snap(p.y))
}

fn draw_close(p: &Painter, c: Pos2, r: f32, stroke: Stroke) {
    let s = r * 0.65;
    p.line_segment([pos2(c.x - s, c.y - s), pos2(c.x + s, c.y + s)], stroke);
    p.line_segment([pos2(c.x + s, c.y - s), pos2(c.x - s, c.y + s)], stroke);
}

fn draw_maximize(p: &Painter, c: Pos2, r: f32, stroke: Stroke) {
    let h = r * 0.72;
    p.rect_stroke(
        Rect::from_center_size(c, Vec2::splat(h * 2.0)),
        CornerRadius::ZERO,
        stroke,
        StrokeKind::Middle,
    );
}

/// Наименьшая толщина полосы знака «восстановить», pt.
const RESTORE_BAR_MIN: f32 = 3.0;

/// «Восстановить»: контур окна с закрашенной полосой вдоль верхней кромки
/// (как в E-NxT), а не каскад из двух квадратов. Полоса не тоньше
/// [`RESTORE_BAR_MIN`]: тонкая при 100 % сливалась с контуром, и знак не
/// отличался от «развернуть».
fn draw_restore(p: &Painter, c: Pos2, r: f32, stroke: Stroke, fill: Color32) {
    let h = r * 0.72;
    let rect = Rect::from_center_size(c, Vec2::splat(h * 2.0));
    p.rect_stroke(rect, CornerRadius::ZERO, stroke, StrokeKind::Middle);
    // Под полосой всегда остаётся пустое поле окна.
    let bar_h = (r * 0.5).max(RESTORE_BAR_MIN).min(rect.height() * 0.6);
    let bar = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + bar_h));
    p.rect_filled(bar, CornerRadius::ZERO, fill);
}

fn draw_minimize(p: &Painter, c: Pos2, r: f32, stroke: Stroke) {
    let h = r * 0.72;
    p.line_segment([pos2(c.x - h, c.y), pos2(c.x + h, c.y)], stroke);
}

/// Зоны изменения размера по краям и углам окна.
///
/// `window_rect` — полный прямоугольник окна в точках (брать до того, как
/// панели его сузят). Под курсором в зоне ставится соответствующий курсор, а
/// нажатие основной кнопки отдаёт ресайз ОС: `frame.begin_resize(dir)`. Зона
/// лежит в слое `Foreground`, поэтому крайняя полоска перехватывает нажатие у
/// виджетов под ней (например, у переноса окна по верху заголовка). При
/// развёрнутом окне ничего не делает.
///
/// Вызывать нужно ПОСЛЕ остального содержимого кадра: курсор ставится через
/// `set_cursor_icon`, где побеждает последняя запись.
///
/// Пока окно не развёрнуто, зона северо-восточного угла и верхние `edge` px
/// перекрывают кнопку «закрыть»: нажатие там меняет размер, а не закрывает
/// (так же в E-NxT и в нативных окнах Windows).
pub fn resize_zones(ui: &mut Ui, frame: &mut Frame, window_rect: Rect, style: &ChromeStyle) {
    if frame.maximized()
        || !ui.is_enabled()
        || !ui.input(|i| i.focused)
        || !window_rect.is_finite()
        || !window_rect.size().is_finite()
        || window_rect.width() <= 0.0
        || window_rect.height() <= 0.0
    {
        return;
    }
    let mut style = style.normalized();
    let half = window_rect.width().min(window_rect.height()) * 0.5;
    style.edge = style.edge.min(half);
    style.corner = style.corner.min(half);
    let ctx = ui.ctx().clone();
    let hover = ctx.pointer_latest_pos();
    if let Some(dir) = hover.and_then(|p| hit_zone(window_rect, p, style.edge, style.corner)) {
        ctx.set_cursor_icon(cursor_for(dir));
    }
    // Начало native resize принадлежит позиции primary press, а не более
    // позднему свободному hover в той же пачке ввода.
    let press = ctx.input(|i| {
        i.events.iter().find_map(|event| match event {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                ..
            } => Some(*pos),
            _ => None,
        })
    });
    let Some(pointer) = press.or(hover) else {
        return;
    };
    let Some(dir) = hit_zone(window_rect, pointer, style.edge, style.corner) else {
        return;
    };
    let hit = zone_rect(window_rect, dir, style.edge, style.corner);
    let resp = Area::new(Id::unique("egui_host_resize_zone"))
        .order(Order::Foreground)
        .fixed_pos(hit.min)
        .interactable(true)
        // Зона ничего не рисует: fade_in только просил бы лишние перерисовки.
        .fade_in(false)
        .show(&ctx, |ui| ui.allocate_rect(hit, Sense::drag()))
        .inner;
    // egui вычисляет response ownership по конечному interact_pos. Native
    // press мог уже уехать внутрь окна; проверяем слой в исходной точке,
    // сохраняя запрет modal/накрывающего Foreground UI.
    let owns_press = press.is_some_and(|p| ctx.layer_id_at(p) == Some(resp.layer_id))
        && ctx.memory(|m| m.allows_interaction(resp.layer_id));
    if owns_press && ctx.input(|i| i.pointer.primary_pressed() && i.pointer.primary_down()) {
        frame.begin_resize(dir);
    }
}

/// Какой край или угол окна `rect` занимает точка `p`. Углы приоритетнее и
/// используют большую зону `corner`; прямые края — полосы шириной `edge`.
/// Точка вне окна и внутренняя область — `None`.
pub(crate) fn hit_zone(rect: Rect, p: Pos2, edge: f32, corner: f32) -> Option<ResizeDir> {
    if !rect.contains(p) {
        return None;
    }
    let near_l = p.x <= rect.left() + corner;
    let near_r = p.x >= rect.right() - corner;
    let near_t = p.y <= rect.top() + corner;
    let near_b = p.y >= rect.bottom() - corner;
    match (near_t, near_b, near_l, near_r) {
        (true, _, true, _) => return Some(ResizeDir::NorthWest),
        (true, _, _, true) => return Some(ResizeDir::NorthEast),
        (_, true, true, _) => return Some(ResizeDir::SouthWest),
        (_, true, _, true) => return Some(ResizeDir::SouthEast),
        _ => {}
    }
    if p.y <= rect.top() + edge {
        Some(ResizeDir::North)
    } else if p.y >= rect.bottom() - edge {
        Some(ResizeDir::South)
    } else if p.x <= rect.left() + edge {
        Some(ResizeDir::West)
    } else if p.x >= rect.right() - edge {
        Some(ResizeDir::East)
    } else {
        None
    }
}

/// Прямоугольник зоны для направления; совпадает с `hit_zone`.
fn zone_rect(r: Rect, dir: ResizeDir, edge: f32, corner: f32) -> Rect {
    match dir {
        ResizeDir::North => Rect::from_min_max(r.min, pos2(r.right(), r.top() + edge)),
        ResizeDir::South => Rect::from_min_max(pos2(r.left(), r.bottom() - edge), r.max),
        ResizeDir::West => Rect::from_min_max(r.min, pos2(r.left() + edge, r.bottom())),
        ResizeDir::East => Rect::from_min_max(pos2(r.right() - edge, r.top()), r.max),
        ResizeDir::NorthWest => {
            Rect::from_min_max(r.min, pos2(r.left() + corner, r.top() + corner))
        }
        ResizeDir::NorthEast => Rect::from_min_max(
            pos2(r.right() - corner, r.top()),
            pos2(r.right(), r.top() + corner),
        ),
        ResizeDir::SouthWest => Rect::from_min_max(
            pos2(r.left(), r.bottom() - corner),
            pos2(r.left() + corner, r.bottom()),
        ),
        ResizeDir::SouthEast => {
            Rect::from_min_max(pos2(r.right() - corner, r.bottom() - corner), r.max)
        }
    }
}

fn cursor_for(dir: ResizeDir) -> CursorIcon {
    match dir {
        ResizeDir::North => CursorIcon::ResizeNorth,
        ResizeDir::South => CursorIcon::ResizeSouth,
        ResizeDir::East => CursorIcon::ResizeEast,
        ResizeDir::West => CursorIcon::ResizeWest,
        ResizeDir::NorthEast => CursorIcon::ResizeNorthEast,
        ResizeDir::NorthWest => CursorIcon::ResizeNorthWest,
        ResizeDir::SouthEast => CursorIcon::ResizeSouthEast,
        ResizeDir::SouthWest => CursorIcon::ResizeSouthWest,
    }
}

#[cfg(test)]
#[path = "chrome_input_tests.rs"]
mod chrome_input_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_labels_have_no_russian() {
        let russian = |s: String| s.chars().any(|c| ('а'..='я').contains(&c));
        assert!(!russian(format!("{:?}", ChromeLabels::ENGLISH)));
        assert!(
            russian(format!("{:?}", ChromeLabels::default())),
            "умолчание — русское"
        );
    }
    use crate::ctl::{Command, WindowState};
    use egui::{Event, PointerButton, Pos2, Rect, pos2, vec2};
    use egui_test_rig::Rig;

    fn press(p: Pos2) -> Vec<Event> {
        vec![
            Event::PointerMoved(p),
            Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
        ]
    }

    fn release(p: Pos2) -> Vec<Event> {
        vec![Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }]
    }

    fn setup() -> (Rig, ChromeStyle) {
        (
            Rig::new([400., 300.]).warmed_up(),
            ChromeStyle::from_visuals(&egui::Visuals::dark()),
        )
    }

    fn bar_frame(rig: &Rig, frame: &mut Frame, style: &ChromeStyle, ev: Vec<Event>) {
        bar_frame_with(rig, frame, style, MinimizeAction::Minimize, ev);
    }

    fn bar_frame_with(
        rig: &Rig,
        frame: &mut Frame,
        style: &ChromeStyle,
        minimize: MinimizeAction,
        ev: Vec<Event>,
    ) {
        let bar = TitleBar {
            title: "t",
            icon: None,
            style,
            minimize,
            labels: ChromeLabels::default(),
        };
        rig.frame(ev, |ui| {
            title_bar(ui, frame, &bar);
        });
    }

    /// Кадр раскладки (egui считает hover по прошлому кадру), наведение, клик.
    fn click_on_bar(x: f32, y: f32, maximized: bool) -> Vec<Command> {
        click_on_bar_with(x, y, maximized, MinimizeAction::Minimize)
    }

    fn click_on_bar_with(x: f32, y: f32, maximized: bool, m: MinimizeAction) -> Vec<Command> {
        let (rig, style) = setup();
        let mut frame = Frame::new(WindowState {
            maximized,
            ..WindowState::default()
        });
        let p = pos2(x, y);
        bar_frame_with(&rig, &mut frame, &style, m, vec![]);
        bar_frame_with(&rig, &mut frame, &style, m, vec![Event::PointerMoved(p)]);
        bar_frame_with(&rig, &mut frame, &style, m, press(p));
        bar_frame_with(&rig, &mut frame, &style, m, release(p));
        bar_frame_with(&rig, &mut frame, &style, m, vec![]);
        frame.take_commands()
    }

    #[test]
    fn hit_zone_edges_and_corners() {
        let r = Rect::from_min_max(pos2(0., 0.), pos2(100., 100.));
        assert_eq!(hit_zone(r, pos2(1., 50.), 6., 14.), Some(ResizeDir::West));
        assert_eq!(hit_zone(r, pos2(99., 50.), 6., 14.), Some(ResizeDir::East));
        assert_eq!(hit_zone(r, pos2(50., 1.), 6., 14.), Some(ResizeDir::North));
        assert_eq!(hit_zone(r, pos2(50., 99.), 6., 14.), Some(ResizeDir::South));
        assert_eq!(
            hit_zone(r, pos2(2., 2.), 6., 14.),
            Some(ResizeDir::NorthWest)
        );
        assert_eq!(
            hit_zone(r, pos2(98., 2.), 6., 14.),
            Some(ResizeDir::NorthEast)
        );
        assert_eq!(
            hit_zone(r, pos2(2., 98.), 6., 14.),
            Some(ResizeDir::SouthWest)
        );
        assert_eq!(
            hit_zone(r, pos2(98., 98.), 6., 14.),
            Some(ResizeDir::SouthEast)
        );
        // Угол шире края: 10 px по обеим осям — всё ещё угол.
        assert_eq!(
            hit_zone(r, pos2(10., 10.), 6., 14.),
            Some(ResizeDir::NorthWest)
        );
        assert_eq!(hit_zone(r, pos2(50., 50.), 6., 14.), None);
        assert_eq!(hit_zone(r, pos2(-1., 50.), 6., 14.), None);
    }

    #[test]
    fn close_button_click_sends_close() {
        assert_eq!(click_on_bar(400. - 10., 10., false), vec![Command::Close]);
    }

    #[test]
    fn minimize_button_sends_minimize() {
        // Третья кнопка справа: x от 400-138 до 400-92.
        assert_eq!(
            click_on_bar(400. - 115., 10., false),
            vec![Command::Minimize]
        );
    }

    #[test]
    fn minimize_button_can_hide_to_tray() {
        assert_eq!(MinimizeAction::default(), MinimizeAction::Minimize);
        assert_eq!(
            click_on_bar_with(400. - 115., 10., false, MinimizeAction::HideToTray),
            vec![Command::HideToTray]
        );
        // Другие кнопки от выбора не зависят.
        assert_eq!(
            click_on_bar_with(400. - 10., 10., false, MinimizeAction::HideToTray),
            vec![Command::Close]
        );
    }

    #[test]
    fn maximize_button_toggles() {
        assert_eq!(
            click_on_bar(400. - 69., 10., false),
            vec![Command::ToggleMaximize]
        );
        // В развёрнутом состоянии та же кнопка («восстановить») тоже переключает.
        assert_eq!(
            click_on_bar(400. - 69., 10., true),
            vec![Command::ToggleMaximize]
        );
    }

    #[test]
    fn double_click_empty_area_toggles_maximize() {
        let (rig, style) = setup();
        let mut frame = Frame::new(WindowState::default());
        let p = pos2(150., 10.);
        bar_frame(&rig, &mut frame, &style, vec![]);
        bar_frame(&rig, &mut frame, &style, vec![Event::PointerMoved(p)]);
        for _ in 0..2 {
            bar_frame(&rig, &mut frame, &style, press(p));
            bar_frame(&rig, &mut frame, &style, release(p));
        }
        bar_frame(&rig, &mut frame, &style, vec![]);
        assert_eq!(frame.take_commands(), vec![Command::ToggleMaximize]);
    }

    #[test]
    fn drag_on_empty_area_begins_drag_but_not_on_buttons() {
        let drag_from = |x: f32| {
            let (rig, style) = setup();
            let mut frame = Frame::new(WindowState::default());
            let a = pos2(x, 10.);
            bar_frame(&rig, &mut frame, &style, vec![]);
            bar_frame(&rig, &mut frame, &style, vec![Event::PointerMoved(a)]);
            bar_frame(&rig, &mut frame, &style, press(a));
            for dy in [12., 20.] {
                let ev = vec![Event::PointerMoved(a + vec2(0., dy))];
                bar_frame(&rig, &mut frame, &style, ev);
            }
            bar_frame(&rig, &mut frame, &style, release(a + vec2(0., 20.)));
            bar_frame(&rig, &mut frame, &style, vec![]);
            frame.take_commands()
        };
        assert_eq!(drag_from(150.), vec![Command::BeginDrag]);
        // Ни одна из трёх кнопок перенос не начинает.
        for x in [400. - 115., 400. - 69., 400. - 23.] {
            assert_eq!(drag_from(x), vec![], "кнопка на x={x}");
        }
    }

    fn zones_frame(rig: &Rig, frame: &mut Frame, style: &ChromeStyle, ev: Vec<Event>) {
        let win = rig.screen_rect();
        rig.frame(ev, |ui| {
            resize_zones(ui, frame, win, style);
        });
    }

    fn press_on_zone(p: Pos2, maximized: bool) -> Vec<Command> {
        let (rig, style) = setup();
        let mut frame = Frame::new(WindowState {
            maximized,
            ..WindowState::default()
        });
        zones_frame(&rig, &mut frame, &style, vec![Event::PointerMoved(p)]);
        zones_frame(&rig, &mut frame, &style, vec![Event::PointerMoved(p)]);
        zones_frame(&rig, &mut frame, &style, press(p));
        zones_frame(&rig, &mut frame, &style, release(p));
        zones_frame(&rig, &mut frame, &style, vec![]);
        frame.take_commands()
    }

    #[test]
    fn resize_zone_press_begins_resize_with_direction() {
        let cases = [
            (pos2(200., 2.), ResizeDir::North),
            (pos2(200., 298.), ResizeDir::South),
            (pos2(2., 150.), ResizeDir::West),
            (pos2(398., 150.), ResizeDir::East),
            (pos2(3., 3.), ResizeDir::NorthWest),
            (pos2(397., 3.), ResizeDir::NorthEast),
            (pos2(3., 297.), ResizeDir::SouthWest),
            (pos2(397., 297.), ResizeDir::SouthEast),
        ];
        for (p, dir) in cases {
            assert_eq!(
                press_on_zone(p, false),
                vec![Command::BeginResize(dir)],
                "{p:?}"
            );
        }
        assert_eq!(press_on_zone(pos2(200., 150.), false), vec![]);
    }

    /// Курсор, который зона ставит при наведении на `p`.
    fn cursor_on_zone(p: Pos2) -> egui::CursorIcon {
        let (rig, style) = setup();
        let mut frame = Frame::new(WindowState::default());
        let win = rig.screen_rect();
        let mut icon = egui::CursorIcon::Default;
        for _ in 0..2 {
            icon = rig
                .frame(vec![Event::PointerMoved(p)], |ui| {
                    resize_zones(ui, &mut frame, win, &style);
                })
                .cursor_icon();
        }
        icon
    }

    #[test]
    fn resize_zone_sets_cursor_per_direction() {
        use egui::CursorIcon as C;
        let cases = [
            (pos2(200., 2.), C::ResizeNorth),
            (pos2(200., 298.), C::ResizeSouth),
            (pos2(2., 150.), C::ResizeWest),
            (pos2(398., 150.), C::ResizeEast),
            (pos2(3., 3.), C::ResizeNorthWest),
            (pos2(397., 3.), C::ResizeNorthEast),
            (pos2(3., 297.), C::ResizeSouthWest),
            (pos2(397., 297.), C::ResizeSouthEast),
            (pos2(200., 150.), C::Default),
        ];
        for (p, icon) in cases {
            assert_eq!(cursor_on_zone(p), icon, "{p:?}");
        }
    }

    #[test]
    fn hover_animation_settles_to_idle() {
        let (rig, style) = setup();
        let mut frame = Frame::new(WindowState::default());
        let bar = TitleBar {
            title: "t",
            icon: None,
            style: &style,
            minimize: MinimizeAction::Minimize,
            labels: ChromeLabels::default(),
        };
        bar_frame(&rig, &mut frame, &style, vec![]);
        bar_frame(
            &rig,
            &mut frame,
            &style,
            vec![Event::PointerMoved(pos2(400. - 10., 10.))],
        );
        let out = rig.settle(30, |ui| {
            title_bar(ui, &mut frame, &bar);
        });
        assert_eq!(out.repaint_delay(), std::time::Duration::MAX);
    }

    #[test]
    fn pointer_resting_in_resize_zone_is_idle() {
        let (rig, style) = setup();
        let mut frame = Frame::new(WindowState::default());
        let win = rig.screen_rect();
        // Появление Area и её проход размеров вправе просить перерисовку (два
        // кадра); дальше, без fade_in (~83 мс анимации), зона обязана молчать.
        rig.frame(vec![Event::PointerMoved(pos2(2., 150.))], |ui| {
            resize_zones(ui, &mut frame, win, &style);
        });
        for _ in 0..2 {
            rig.frame(vec![], |ui| {
                resize_zones(ui, &mut frame, win, &style);
            });
        }
        let next = rig.frame(vec![], |ui| {
            resize_zones(ui, &mut frame, win, &style);
        });
        assert_eq!(
            next.repaint_delay(),
            std::time::Duration::MAX,
            "кадр после появления зоны"
        );
        let out = rig.settle(30, |ui| {
            resize_zones(ui, &mut frame, win, &style);
        });
        assert_eq!(out.repaint_delay(), std::time::Duration::MAX);
    }

    #[test]
    fn native_buttons_have_accessible_labels() {
        for maximized in [false, true] {
            let rig = Rig::new([400.0, 300.0]).with_accesskit().warmed_up();
            let style = ChromeStyle::from_visuals(&egui::Visuals::dark());
            let mut frame = Frame::new(WindowState {
                maximized,
                ..WindowState::default()
            });
            let out = rig.frame(vec![], |ui| {
                title_bar(
                    ui,
                    &mut frame,
                    &TitleBar {
                        title: "Studio",
                        icon: None,
                        style: &style,
                        minimize: MinimizeAction::Minimize,
                        labels: ChromeLabels::default(),
                    },
                );
            });
            let update = out.accesskit_update().expect("AccessKit включён");
            for label in [
                "Свернуть",
                "Закрыть окно",
                if maximized {
                    "Восстановить"
                } else {
                    "Развернуть"
                },
            ] {
                assert!(
                    update
                        .nodes
                        .iter()
                        .any(|(_, node)| node.label() == Some(label)),
                    "{label}"
                );
            }
        }
    }

    #[test]
    fn localized_buttons_have_accessible_names_and_restore_state() {
        for maximized in [false, true] {
            let rig = Rig::new([400.0, 300.0]).with_accesskit().warmed_up();
            let style = ChromeStyle::default();
            let labels = ChromeLabels {
                minimize: "Minimize",
                maximize: "Maximize",
                restore: "Restore size",
                close: "Close Studio",
            };
            let mut frame = Frame::new(WindowState {
                maximized,
                ..WindowState::default()
            });
            let out = rig.frame(vec![], |ui| {
                title_bar(
                    ui,
                    &mut frame,
                    &TitleBar {
                        labels,
                        ..TitleBar::new("Studio", &style)
                    },
                );
            });
            let update = out.accesskit_update().unwrap();
            for label in [
                labels.minimize,
                labels.close,
                if maximized {
                    labels.restore
                } else {
                    labels.maximize
                },
            ] {
                assert!(
                    update
                        .nodes
                        .iter()
                        .any(|(_, node)| node.label() == Some(label)),
                    "{label}"
                );
            }
        }
    }

    #[test]
    fn resize_zones_inactive_when_maximized() {
        assert_eq!(press_on_zone(pos2(2., 150.), true), vec![]);
    }
}
