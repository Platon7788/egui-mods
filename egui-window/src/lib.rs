//! # egui-window
//!
//! Плавающее tool-window для egui — то, чем `egui::Window` могло бы быть,
//! если бы у него был аккуратный title bar с иконкой, крестиком и кнопкой
//! сворачивания, честные ресайз-хэндлы (угол + грани) и произвольный
//! контент внутри.
//!
//! - **draggable** — тянется за title bar; double-click по бару свернёт /
//!   раскроет.
//! - **resizable** — правый нижний угол + правая и нижняя грани; размер
//!   и позиция клампятся внутрь viewport.
//! - **collapsible** — «свернуть» до одной полоски title bar (`▾`/`▸`).
//! - **closable** — × в правом верхнем углу.
//! - **icon** — глиф слева от заголовка.
//! - **z-order** — клик по окну поднимает его наверх среди других
//!   `egui-window`.
//! - **persistent** — позиция / размер / свёрнутость сохраняются в
//!   `ctx.data` между кадрами по id окна.
//!
//! Внутри — что угодно: [`egui_vtable`], [`egui_vtree`], форма, график.
//! Виджет только организует «раму», контент рисует потребитель через
//! замыкание в [`WindowPanel::show`].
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

use egui::{
    Color32, Context, CornerRadius, FontId, Id, LayerId, Margin, Order, Pos2, Rect, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};

// ─── Константы визуального языка ─────────────────────────────────────

const TITLE_H: f32 = 26.0;
const TITLE_PAD_X: f32 = 10.0;
const CORNER_R: u8 = 6;

/// Click-таргет кнопки заголовка. Визуальный глиф (крест / стрелка) внутри
/// меньше — рисуется по base_size + hover-скейлу.
const BTN_HIT: f32 = 18.0;
const BTN_GAP: f32 = 6.0;
const RESIZE_HANDLE: f32 = 8.0;

/// Базовые визуальные размеры крестика и стрелки сворачивания (px). При
/// hover — умножаем на [`BTN_HOVER_SCALE`]. Крестик 6.8 px совпадает по
/// «весу» с закрытием таба в `egui-tabs` — единый визуальный язык.
const CLOSE_BASE: f32 = 6.8;
const COLLAPSE_BASE: f32 = 7.0;
const BTN_HOVER_SCALE: f32 = 1.22;

/// Единый цвет крестика во всём workspace (см. `egui-tabs`).
const CLOSE_RED: Color32 = Color32::from_rgb(220, 90, 90);
/// Единый цвет стрелки сворачивания при hover — «активный» зелёный.
const COLLAPSE_GREEN: Color32 = Color32::from_rgb(80, 200, 120);

/// Минимальный отступ окна от края viewport при клампе.
const VIEWPORT_MARGIN: f32 = 4.0;

// ─── Строение окна ────────────────────────────────────────────────────

/// Билдер окна.
pub struct WindowPanel<'a> {
    id: Id,
    title: String,
    icon: Option<String>,
    title_font: FontId,
    open: Option<&'a mut bool>,
    draggable: bool,
    resizable: bool,
    collapsible: bool,
    closable: bool,
    default_size: Vec2,
    min_size: Vec2,
    max_size: Option<Vec2>,
    default_pos: Option<Pos2>,
    /// Показывать мягкую многослойную тень.
    shadow: bool,
}

/// Ответ виджета за кадр. Клонируется, `Copy` не имплементирован (в inner
/// `Option<R>` может лежать не-`Copy` значение из content-замыкания).
pub struct WindowResponse<R> {
    /// `false`, если пользователь нажал крестик и `*open` перевели в `false`.
    pub still_open: bool,
    /// Свёрнут ли сейчас (после этого кадра).
    pub collapsed: bool,
    /// Текущее положение / размер (для внешней сериализации).
    pub rect: Rect,
    /// Пользователь тянет за title bar в этом кадре.
    pub dragged: bool,
    /// Пользователь тянет за resize handle (угол или грань) в этом кадре.
    pub resized: bool,
    /// Значение, которое вернул content-замыкание (`None` только если окно
    /// не рисуется — `*open == false`).
    pub inner: Option<R>,
}

impl<'a> WindowPanel<'a> {
    /// Создать окно с уникальным `id_salt`. Одинаковый salt между кадрами —
    /// одно и то же окно (сохраняется позиция / размер / свёрнутость).
    #[must_use]
    pub fn new(id_salt: impl std::hash::Hash + std::fmt::Debug) -> Self {
        Self {
            id: Id::new(("egui-window", id_salt)),
            title: String::new(),
            icon: None,
            title_font: FontId::proportional(13.5),
            open: None,
            draggable: true,
            resizable: true,
            collapsible: true,
            closable: true,
            default_size: Vec2::new(480.0, 360.0),
            min_size: Vec2::new(180.0, TITLE_H + 40.0),
            max_size: None,
            default_pos: None,
            shadow: true,
        }
    }

    #[must_use]
    pub fn title(mut self, t: impl Into<String>) -> Self {
        self.title = t.into();
        self
    }
    #[must_use]
    pub fn icon(mut self, i: impl Into<String>) -> Self {
        self.icon = Some(i.into());
        self
    }
    /// Шрифт заголовка. По умолчанию `FontId::proportional(13.5)`.
    #[must_use]
    pub fn title_font(mut self, font: FontId) -> Self {
        self.title_font = font;
        self
    }
    #[must_use]
    pub fn open(mut self, open: &'a mut bool) -> Self {
        self.open = Some(open);
        self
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
    #[must_use]
    pub fn closable(mut self, on: bool) -> Self {
        self.closable = on;
        self
    }
    #[must_use]
    pub fn default_size(mut self, size: impl Into<Vec2>) -> Self {
        self.default_size = size.into();
        self
    }
    #[must_use]
    pub fn min_size(mut self, size: impl Into<Vec2>) -> Self {
        self.min_size = size.into();
        self
    }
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
    #[must_use]
    pub fn shadow(mut self, on: bool) -> Self {
        self.shadow = on;
        self
    }

    /// Показать. `content` рисует произвольное содержимое внутри окна.
    /// Если `.open(&mut bool)` был вызван и bool == false — окно не рисуется.
    pub fn show<R>(
        self,
        ctx: &Context,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> WindowResponse<R> {
        let is_open = self.open.as_deref().copied().unwrap_or(true);
        let mut out = WindowResponse {
            still_open: is_open,
            collapsed: false,
            rect: Rect::ZERO,
            dragged: false,
            resized: false,
            inner: None,
        };
        if !is_open {
            return out;
        }

        // ── State ───────────────────────────────────────────────
        let mut state =
            WindowState::load_or(ctx, self.id, self.default_pos, self.default_size);

        // Клампуем размер под min/max ДО отрисовки.
        state.size = clamp_size(state.size, self.min_size, self.max_size);
        // Клампуем позицию/размер под viewport, чтобы окно всегда было
        // reachable даже после сброса разрешения экрана.
        let viewport = ctx.input(|i| i.viewport_rect());
        state = clamp_within_viewport(state, viewport);

        // При свёртке видима только полоса title bar.
        let visible_h = if state.collapsed {
            TITLE_H
        } else {
            state.size.y
        };
        let outer_size = Vec2::new(state.size.x, visible_h);

        // ── Area с фиксированной позицией ──────────────────────
        egui::Area::new(self.id)
            .order(Order::Middle)
            .fixed_pos(state.pos)
            .movable(false)
            .constrain(true)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(outer_size, Sense::hover());

                let painter = ui.painter_at(rect.expand(24.0));
                // ── Многослойная мягкая тень ────────────────────
                if self.shadow {
                    draw_shadow(&painter, rect);
                }

                let visuals = ui.visuals();
                let bg = blend(visuals.window_fill, Color32::from_white_alpha(14));
                let border = visuals.widgets.noninteractive.bg_stroke.color;
                let text_color = visuals.text_color();

                // ── Body fill ───────────────────────────────────
                painter.rect_filled(rect, CornerRadius::same(CORNER_R), bg);

                // ── Title bar ───────────────────────────────────
                //     В свёрнутом виде окно — это ТОЛЬКО title bar,
                //     поэтому округляем все 4 угла. В раскрытом — только
                //     верхние (нижняя граница — hline к body).
                let title_rect =
                    Rect::from_min_size(rect.min, Vec2::new(rect.width(), TITLE_H));
                let title_bg = blend(bg, Color32::from_white_alpha(24));
                let title_corners = if state.collapsed {
                    CornerRadius::same(CORNER_R)
                } else {
                    CornerRadius {
                        nw: CORNER_R,
                        ne: CORNER_R,
                        sw: 0,
                        se: 0,
                    }
                };
                painter.rect_filled(title_rect, title_corners, title_bg);
                if !state.collapsed {
                    painter.hline(
                        title_rect.x_range(),
                        title_rect.bottom() - 0.5,
                        Stroke::new(1.0, blend(bg, Color32::from_black_alpha(80))),
                    );
                }

                // ── Drag + double-click по title bar ───────────
                let mut drag_hovered = false;
                let mut title_clicked = false;
                if self.draggable || self.collapsible {
                    let drag_id = self.id.with("drag");
                    let sense = if self.draggable {
                        Sense::click_and_drag()
                    } else {
                        Sense::click()
                    };
                    let drag_resp = ui.interact(title_rect, drag_id, sense);
                    if self.draggable && drag_resp.dragged() {
                        state.pos += drag_resp.drag_delta();
                        out.dragged = true;
                    }
                    // Двойной клик по title bar → свернуть/развернуть.
                    if self.collapsible && drag_resp.double_clicked() {
                        state.collapsed = !state.collapsed;
                    }
                    if drag_resp.clicked() || drag_resp.dragged() {
                        title_clicked = true;
                    }
                    drag_hovered = drag_resp.hovered();
                }

                // ── Иконка + заголовок ─────────────────────────
                let mut cursor_x = title_rect.left() + TITLE_PAD_X;
                let cy = title_rect.center().y;
                if let Some(icon) = &self.icon {
                    let g = ui.painter().layout_no_wrap(
                        icon.clone(),
                        FontId::proportional(15.0),
                        text_color,
                    );
                    let gw = g.rect.width();
                    let gy_c = g.mesh_bounds.center().y;
                    ui.painter()
                        .galley(Pos2::new(cursor_x, cy - gy_c), g, text_color);
                    cursor_x += gw + 8.0;
                }
                if !self.title.is_empty() {
                    let g = ui.painter().layout_no_wrap(
                        self.title.clone(),
                        self.title_font.clone(),
                        text_color,
                    );
                    let gy_c = g.mesh_bounds.center().y;
                    ui.painter()
                        .galley(Pos2::new(cursor_x, cy - gy_c), g, text_color);
                }

                // ── Кнопки справа: [collapse] [close] ─────────
                //     Регистрируем ПОСЛЕ drag — hover на кнопках нужен, чтобы
                //     блокировать курсор Grab и перекрыть его на Default.
                let mut btns_hovered = false;
                let mut btn_x = title_rect.right() - TITLE_PAD_X;
                if self.closable {
                    btn_x -= BTN_HIT;
                    let br = Rect::from_min_size(
                        Pos2::new(btn_x, cy - BTN_HIT * 0.5),
                        Vec2::splat(BTN_HIT),
                    );
                    let r = ui.interact(br, self.id.with("close"), Sense::click());
                    if r.hovered() {
                        btns_hovered = true;
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
                    }
                    draw_close_btn(ui.painter(), br.center(), r.hovered());
                    if r.clicked() {
                        if let Some(open) = self.open {
                            *open = false;
                        }
                        out.still_open = false;
                    }
                    btn_x -= BTN_GAP;
                }
                if self.collapsible {
                    btn_x -= BTN_HIT;
                    let br = Rect::from_min_size(
                        Pos2::new(btn_x, cy - BTN_HIT * 0.5),
                        Vec2::splat(BTN_HIT),
                    );
                    let r = ui.interact(br, self.id.with("collapse"), Sense::click());
                    if r.hovered() {
                        btns_hovered = true;
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
                    }
                    draw_collapse_btn(
                        ui.painter(),
                        br.center(),
                        state.collapsed,
                        r.hovered(),
                        text_color,
                    );
                    if r.clicked() {
                        state.collapsed = !state.collapsed;
                    }
                }

                // Grab-курсор только когда мы не над кнопками.
                if drag_hovered && !btns_hovered {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }

                // ── Body ────────────────────────────────────────
                if !state.collapsed {
                    let body_rect = Rect::from_min_max(
                        Pos2::new(rect.left(), rect.top() + TITLE_H),
                        rect.right_bottom(),
                    );
                    let mut body_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(body_rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    let inner_frame = egui::Frame::new()
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(&mut body_ui, |ui| content(ui));
                    out.inner = Some(inner_frame.inner);
                    // Клик по body тоже поднимает окно наверх.
                    if inner_frame.response.clicked() {
                        title_clicked = true;
                    }
                }

                // ── Resize handles ─────────────────────────────
                if self.resizable && !state.collapsed {
                    let (any_resize, size_delta) =
                        handle_resize(ui, self.id, rect, text_color, bg);
                    if any_resize {
                        out.resized = true;
                    }
                    state.size += size_delta;
                    state.size = clamp_size(state.size, self.min_size, self.max_size);
                }

                // ── Клик по любой части окна → на верх z-order.
                if title_clicked {
                    ui.ctx().move_to_top(LayerId::new(Order::Middle, self.id));
                }

                // ── Внешняя контурная обводка (последней) ──────
                //     Сплошная 1 px линия по всему периметру, включая верх
                //     title bar. Раньше стояла в начале — верх затирал fill.
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(CORNER_R),
                    Stroke::new(1.0, border),
                    StrokeKind::Inside,
                );
            });

        // ── Пост-обработка: клампим и сохраняем. ────────────────
        state.size = clamp_size(state.size, self.min_size, self.max_size);
        state = clamp_within_viewport(state, viewport);
        state.store(ctx, self.id);

        out.rect = Rect::from_min_size(state.pos, state.size);
        out.collapsed = state.collapsed;
        out
    }
}

// ─── Клампы ──────────────────────────────────────────────────────────

fn clamp_size(mut size: Vec2, min: Vec2, max: Option<Vec2>) -> Vec2 {
    size.x = size.x.max(min.x);
    size.y = size.y.max(min.y);
    if let Some(m) = max {
        size.x = size.x.min(m.x);
        size.y = size.y.min(m.y);
    }
    size
}

/// Держим окно в границах viewport: и позицию, и размер. Иначе после смены
/// разрешения экрана или ресайза «за край» окно можно потерять.
fn clamp_within_viewport(mut s: WindowState, viewport: Rect) -> WindowState {
    // Размер не больше viewport (минус margin).
    let max_w = (viewport.width() - VIEWPORT_MARGIN * 2.0).max(TITLE_H);
    let max_h = (viewport.height() - VIEWPORT_MARGIN * 2.0).max(TITLE_H);
    s.size.x = s.size.x.min(max_w);
    s.size.y = s.size.y.min(max_h);
    // Позиция — так, чтобы title bar был как минимум наполовину в viewport.
    // Формально: правый край окна не левее (left + margin), левый край не
    // правее (right - margin), верх не ниже (bottom - TITLE_H).
    let right = viewport.right() - VIEWPORT_MARGIN;
    let bottom = viewport.bottom() - VIEWPORT_MARGIN;
    let left = viewport.left() + VIEWPORT_MARGIN;
    let top = viewport.top() + VIEWPORT_MARGIN;
    s.pos.x = s.pos.x.min(right - TITLE_H).max(left - s.size.x + TITLE_H);
    s.pos.y = s.pos.y.min(bottom - TITLE_H).max(top);
    s
}

// ─── State ───────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug)]
struct WindowState {
    pos: Pos2,
    size: Vec2,
    collapsed: bool,
}

impl WindowState {
    fn load_or(
        ctx: &Context,
        id: Id,
        default_pos: Option<Pos2>,
        default_size: Vec2,
    ) -> Self {
        ctx.data_mut(|d| {
            d.get_persisted::<StateBits>(id).map_or_else(
                || Self {
                    pos: default_pos.unwrap_or(Pos2::new(120.0, 100.0)),
                    size: default_size,
                    collapsed: false,
                },
                |b| Self {
                    pos: Pos2::new(b.pos_x, b.pos_y),
                    size: Vec2::new(b.size_x, b.size_y),
                    collapsed: b.collapsed,
                },
            )
        })
    }

    fn store(self, ctx: &Context, id: Id) {
        ctx.data_mut(|d| {
            d.insert_persisted(
                id,
                StateBits {
                    pos_x: self.pos.x,
                    pos_y: self.pos.y,
                    size_x: self.size.x,
                    size_y: self.size.y,
                    collapsed: self.collapsed,
                },
            );
        });
    }
}

/// Уплощённое представление — сериализуется через `ctx.data`.
#[derive(Clone, Copy, Debug)]
struct StateBits {
    pos_x: f32,
    pos_y: f32,
    size_x: f32,
    size_y: f32,
    collapsed: bool,
}

// ─── Отрисовка ────────────────────────────────────────────────────────

fn draw_shadow(painter: &egui::Painter, rect: Rect) {
    // Двухслойная мягкая тень «карточки» — рисуем несколько расходящихся
    // полупрозрачных прямоугольников со сдвигом вниз. Дешёвая имитация
    // gaussian blur, но визуально даёт правильную глубину.
    for i in 0..6 {
        let f = i as f32;
        let alpha = ((28.0 - f * 4.5).max(3.0)) as u8;
        let expand = f + 1.0;
        let rr = rect
            .translate(Vec2::new(0.0, 3.0 + f * 0.7))
            .expand(expand * 0.6);
        painter.rect_filled(
            rr,
            CornerRadius::same(CORNER_R + i as u8),
            Color32::from_black_alpha(alpha),
        );
    }
}

/// Обработка resize-хэндлов. Возвращает `(any_resize, delta_size)`.
fn handle_resize(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    text_color: Color32,
    bg: Color32,
) -> (bool, Vec2) {
    let mut delta = Vec2::ZERO;
    let mut any = false;
    let painter = ui.painter().clone();

    // Правый нижний угол.
    let corner = Rect::from_min_size(
        Pos2::new(rect.right() - RESIZE_HANDLE, rect.bottom() - RESIZE_HANDLE),
        Vec2::splat(RESIZE_HANDLE),
    );
    let r = ui.interact(corner, id.with("resize_c"), Sense::drag());
    if r.hovered() || r.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
    }
    if r.dragged() {
        delta += r.drag_delta();
        any = true;
    }
    // Штриховка-хинт.
    let hint_color = if r.hovered() {
        text_color
    } else {
        blend(bg, Color32::from_white_alpha(60))
    };
    let cx = corner.right() - 2.0;
    let cy = corner.bottom() - 2.0;
    for i in 0..3 {
        let off = i as f32 * 3.0;
        painter.line_segment(
            [Pos2::new(cx - off, cy), Pos2::new(cx, cy - off)],
            Stroke::new(1.0, hint_color),
        );
    }

    // Правая грань.
    let right = Rect::from_min_max(
        Pos2::new(rect.right() - 3.0, rect.top() + TITLE_H),
        Pos2::new(rect.right() + 3.0, rect.bottom() - RESIZE_HANDLE),
    );
    let r2 = ui.interact(right, id.with("resize_r"), Sense::drag());
    if r2.hovered() || r2.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    if r2.dragged() {
        delta.x += r2.drag_delta().x;
        any = true;
    }

    // Нижняя грань.
    let bottom = Rect::from_min_max(
        Pos2::new(rect.left(), rect.bottom() - 3.0),
        Pos2::new(rect.right() - RESIZE_HANDLE, rect.bottom() + 3.0),
    );
    let r3 = ui.interact(bottom, id.with("resize_b"), Sense::drag());
    if r3.hovered() || r3.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    if r3.dragged() {
        delta.y += r3.drag_delta().y;
        any = true;
    }

    (any, delta)
}

/// Единый стиль крестика во всём workspace: без квадратной заливки,
/// красный `CLOSE_RED`, на hover — визуальный масштаб `BTN_HOVER_SCALE`.
fn draw_close_btn(painter: &egui::Painter, center: Pos2, hover: bool) {
    let size = if hover {
        CLOSE_BASE * BTN_HOVER_SCALE
    } else {
        CLOSE_BASE
    };
    let r = size * 0.5;
    let stroke_w = (size * 0.22).clamp(1.3, 2.0);
    let stroke = Stroke::new(stroke_w, CLOSE_RED);
    painter.line_segment(
        [
            Pos2::new(center.x - r, center.y - r),
            Pos2::new(center.x + r, center.y + r),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(center.x - r, center.y + r),
            Pos2::new(center.x + r, center.y - r),
        ],
        stroke,
    );
}

/// Стрелка сворачивания. Base — цвет текста темы (нейтральный),
/// hover — зелёный + масштаб `BTN_HOVER_SCALE`. Без квадратной заливки.
fn draw_collapse_btn(
    painter: &egui::Painter,
    center: Pos2,
    collapsed: bool,
    hover: bool,
    base_color: Color32,
) {
    let color = if hover { COLLAPSE_GREEN } else { base_color };
    let r = if hover {
        COLLAPSE_BASE * BTN_HOVER_SCALE * 0.5
    } else {
        COLLAPSE_BASE * 0.5
    };
    let points = if collapsed {
        // ▸ — свёрнуто.
        vec![
            Pos2::new(center.x - r * 0.4, center.y - r),
            Pos2::new(center.x - r * 0.4, center.y + r),
            Pos2::new(center.x + r * 0.9, center.y),
        ]
    } else {
        // ▾ — раскрыто.
        vec![
            Pos2::new(center.x - r, center.y - r * 0.4),
            Pos2::new(center.x + r, center.y - r * 0.4),
            Pos2::new(center.x, center.y + r * 0.9),
        ]
    };
    painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
}

fn blend(base: Color32, over: Color32) -> Color32 {
    if over.a() == 0 {
        return base;
    }
    let a = f32::from(over.a()) / 255.0;
    let inv = 1.0 - a;
    let mix = |b: u8, o: u8| ((f32::from(b) * inv) + (f32::from(o) * a)).round() as u8;
    Color32::from_rgba_premultiplied(
        mix(base.r(), over.r()),
        mix(base.g(), over.g()),
        mix(base.b(), over.b()),
        255,
    )
}

// ─── Тесты ────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_size_respects_min() {
        let s = clamp_size(Vec2::new(10.0, 10.0), Vec2::new(100.0, 80.0), None);
        assert_eq!(s, Vec2::new(100.0, 80.0));
    }

    #[test]
    fn clamp_size_respects_max() {
        let s = clamp_size(
            Vec2::new(9999.0, 9999.0),
            Vec2::new(50.0, 50.0),
            Some(Vec2::new(400.0, 300.0)),
        );
        assert_eq!(s, Vec2::new(400.0, 300.0));
    }

    #[test]
    fn viewport_clamp_keeps_title_bar_visible() {
        let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        // Окно уплыло за правый край.
        let s = clamp_within_viewport(
            WindowState {
                pos: Pos2::new(10_000.0, 10_000.0),
                size: Vec2::new(200.0, 150.0),
                collapsed: false,
            },
            viewport,
        );
        // Title bar не полностью за краем.
        assert!(s.pos.x < viewport.right(), "уплыл вправо: {}", s.pos.x);
        assert!(s.pos.y < viewport.bottom(), "уплыл вниз: {}", s.pos.y);
    }

    #[test]
    fn viewport_clamp_shrinks_oversized_window() {
        let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
        let s = clamp_within_viewport(
            WindowState {
                pos: Pos2::new(0.0, 0.0),
                size: Vec2::new(10_000.0, 10_000.0),
                collapsed: false,
            },
            viewport,
        );
        assert!(s.size.x <= viewport.width());
        assert!(s.size.y <= viewport.height());
    }

    #[test]
    fn blend_transparent_over_returns_base() {
        assert_eq!(
            blend(Color32::RED, Color32::from_black_alpha(0)),
            Color32::RED
        );
    }

    #[test]
    fn blend_full_alpha_over_returns_over_color() {
        let out = blend(Color32::RED, Color32::BLUE);
        assert_eq!(out, Color32::BLUE);
    }
}
