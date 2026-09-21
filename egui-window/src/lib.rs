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
//!   `ctx.data` между кадрами по id окна. Хранится **запрошенный** размер;
//!   под viewport окно клампится только при отрисовке — маленький экран
//!   не «усушивает» окно навсегда.
//! - **auto_height** — высота по содержимому (HUD, диалоги).
//! - **collapsed снаружи** — `.collapsed(&mut bool)` или
//!   [`WindowPanel::set_collapsed`] для горячих клавиш.
//!
//! ## Первый кадр
//!
//! Новая `egui::Area` делает sizing pass (кадр без вывода) и fade-in
//! ~0.1 с — в headless-тестах цвета первых кадров идут с примесью α;
//! проверяйте фигуры начиная со второго-третьего кадра.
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
    Color32, Context, CornerRadius, FontId, Id, LayerId, Margin, Order, PointerButton, Pos2, Rect,
    Sense, Stroke, StrokeKind, Ui, Vec2,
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
    icon_font: FontId,
    title_font: FontId,
    open: Option<&'a mut bool>,
    collapsed: Option<&'a mut bool>,
    draggable: bool,
    resizable: bool,
    collapsible: bool,
    closable: bool,
    auto_height: bool,
    open_expanded: bool,
    default_size: Vec2,
    min_size: Vec2,
    max_size: Option<Vec2>,
    default_pos: Option<Pos2>,
    /// Первый показ — по центру viewport-а (см. `default_pos_centered`).
    center_default: bool,
    /// Показывать мягкую многослойную тень.
    shadow: bool,
}

/// Ответ виджета за кадр. Клонируется, `Copy` не имплементирован (в inner
/// `Option<R>` может лежать не-`Copy` значение из content-замыкания).
///
/// `#[non_exhaustive]` защищает от SemVer-ломки при добавлении полей.
#[non_exhaustive]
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
            icon_font: FontId::proportional(15.0),
            title_font: FontId::proportional(13.5),
            open: None,
            collapsed: None,
            draggable: true,
            resizable: true,
            collapsible: true,
            closable: true,
            auto_height: false,
            open_expanded: true,
            default_size: Vec2::new(480.0, 360.0),
            min_size: Vec2::new(180.0, TITLE_H + 40.0),
            max_size: None,
            default_pos: None,
            center_default: false,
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
    /// Шрифт иконки — для иконочных шрифтов в именованном семействе
    /// (`FontFamily::Name("material")`). По умолчанию `proportional(15)`.
    #[must_use]
    pub fn icon_font(mut self, font: FontId) -> Self {
        self.icon_font = font;
        self
    }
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
    /// Высота окна — по содержимому (ширина из state). Ресайз по
    /// вертикали отключается. Для HUD и диалогов.
    #[must_use]
    pub fn auto_height(mut self, on: bool) -> Self {
        self.auto_height = on;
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

    /// Свернуть/развернуть окно снаружи (например, горячей клавишей),
    /// не держа `&mut bool`. Действует со следующего кадра.
    pub fn set_collapsed(ctx: &Context, id_salt: impl std::hash::Hash + std::fmt::Debug, on: bool) {
        let id = Id::new(("egui-window", id_salt));
        ctx.data_mut(|d| {
            if let Some(mut b) = d.get_persisted::<StateBits>(id) {
                b.collapsed = on;
                d.insert_persisted(id, b);
            } else {
                d.insert_persisted(
                    id,
                    StateBits {
                        collapsed: on,
                        ..StateBits::UNSET
                    },
                );
            }
        });
    }

    /// Свёрнуто ли окно (по сохранённому состоянию); `None` — окно ещё
    /// не показывалось.
    #[must_use]
    pub fn is_collapsed(
        ctx: &Context,
        id_salt: impl std::hash::Hash + std::fmt::Debug,
    ) -> Option<bool> {
        let id = Id::new(("egui-window", id_salt));
        ctx.data_mut(|d| d.get_persisted::<StateBits>(id).map(|b| b.collapsed))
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

    /// При первом показе поставить окно по центру viewport-а (дальше —
    /// как обычно, позиция берётся из сохранённого состояния).
    ///
    /// Центр считается по итоговому [`Self::default_size`] в момент
    /// `show()`, поэтому порядок вызовов билдера не важен: `.default_size`
    /// и `.default_pos_centered()` можно поменять местами. Явный
    /// [`Self::default_pos`] приоритетнее — при обоих вызовах центр
    /// игнорируется.
    #[must_use]
    pub fn default_pos_centered(mut self) -> Self {
        self.center_default = true;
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
        let is_open = self.open.as_deref().copied().unwrap_or(true);
        let mut out = WindowResponse {
            still_open: is_open,
            collapsed: false,
            rect: Rect::ZERO,
            dragged: false,
            resized: false,
            inner: None,
        };
        // ── State ───────────────────────────────────────────────
        // Центрирование по умолчанию: считаем позицию до загрузки, чтобы она
        // подставилась только там, где сохранённого состояния ещё нет.
        let default_pos = self.default_pos.or_else(|| {
            self.center_default.then(|| {
                let v = ctx.input(|i| i.viewport_rect());
                (v.center() - self.default_size * 0.5).round()
            })
        });
        let mut state = WindowState::load_or(ctx, self.id, default_pos, self.default_size);
        if !is_open {
            // Запомнить, что окно было закрыто — при открытии развернём.
            if !state.was_closed {
                state.was_closed = true;
                state.store(ctx, self.id);
            }
            return out;
        }
        // Свёрнутость под контролем приложения — читаем его значение.
        if let Some(c) = self.collapsed.as_deref() {
            state.collapsed = *c;
        }
        // Повторное открытие — развернуть (в т.ч. поверх флага приложения;
        // он синхронизируется в конце кадра).
        if state.was_closed {
            state.was_closed = false;
            if self.open_expanded {
                state.collapsed = false;
            }
        }

        // Запрошенный размер — под min/max. Под viewport клампим только
        // «картинку» (draw), сохранённый размер не трогаем: иначе окно,
        // впервые показанное на маленьком экране, урезано навсегда.
        state.size = clamp_size(state.size, self.min_size, self.max_size);
        // `content_rect`, а не `viewport_rect`: `Area.constrain(true)` (по
        // умолчанию) ограничивает по content_rect, вычтя `TopBottomPanel` и
        // `SidePanel`. Кламп по viewport_rect позволял окну съезжать под
        // топ-панель — дребезг между нашим clamp и constrain'ом Area.
        let viewport = ctx.content_rect();
        let mut draw = clamp_within_viewport(state, viewport);
        let user_moved = std::cell::Cell::new(false);

        // При свёртке видима только полоса title bar.
        let visible_h = if draw.collapsed { TITLE_H } else { draw.size.y };
        let outer_size = Vec2::new(draw.size.x, visible_h);
        let fixed_x = self
            .max_size
            .is_some_and(|m| (m.x - self.min_size.x).abs() < 0.5);
        let fixed_y = self.auto_height
            || self
                .max_size
                .is_some_and(|m| (m.y - self.min_size.y).abs() < 0.5);
        let mut content_h: Option<f32> = None;

        // ── Area с фиксированной позицией ──────────────────────
        egui::Area::new(self.id)
            .order(Order::Middle)
            .fixed_pos(draw.pos)
            .movable(false)
            .constrain(true)
            .show(ctx, |ui| {
                let (alloc_rect, _) = ui.allocate_exact_size(outer_size, Sense::hover());
                let mut rect = alloc_rect;

                let painter = ui.painter_at(rect.expand(24.0));
                let visuals = ui.visuals();
                let bg = blend(visuals.window_fill, Color32::from_white_alpha(14));
                let border = visuals.widgets.noninteractive.bg_stroke.color;
                let text_color = visuals.text_color();

                // Фон/тень/обводка рисуются ПОСЛЕ содержимого (для
                // auto_height высота известна только тогда) — резервируем
                // места в списке фигур и заполняем в конце.
                let shadow_slots: Vec<egui::layers::ShapeIdx> = if self.shadow {
                    (0..6).map(|_| painter.add(egui::Shape::Noop)).collect()
                } else {
                    Vec::new()
                };
                let body_slot = painter.add(egui::Shape::Noop);

                // ── Title bar ───────────────────────────────────
                let title_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), TITLE_H));
                let title_bg = blend(bg, Color32::from_white_alpha(24));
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
                painter.rect_filled(title_rect, title_corners, title_bg);
                if !draw.collapsed {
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
                    // Только левая кнопка тянет окно за title bar: с
                    // `dragged()` любой скролл-жест средней кнопкой
                    // случайно перетаскивал tool-window.
                    if self.draggable && drag_resp.dragged_by(PointerButton::Primary) {
                        draw.pos += drag_resp.drag_delta();
                        user_moved.set(true);
                        out.dragged = true;
                    }
                    if self.collapsible && drag_resp.double_clicked() {
                        draw.collapsed = !draw.collapsed;
                    }
                    if drag_resp.clicked() || drag_resp.dragged_by(PointerButton::Primary) {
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
                        self.icon_font.clone(),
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
                        draw.collapsed,
                        r.hovered(),
                        text_color,
                    );
                    if r.clicked() {
                        draw.collapsed = !draw.collapsed;
                    }
                }
                if drag_hovered && !btns_hovered {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }

                // ── Body ────────────────────────────────────────
                if !draw.collapsed {
                    let body_rect = Rect::from_min_max(
                        Pos2::new(rect.left(), rect.top() + TITLE_H),
                        if self.auto_height {
                            // Высоту не ограничиваем — измерим содержимое.
                            Pos2::new(rect.right(), f32::INFINITY)
                        } else {
                            rect.right_bottom()
                        },
                    );
                    let mut body_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(body_rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    // Содержимое режется по телу: `new_child` наследует clip
                    // всей Area (весь экран), и широкая таблица/длинные
                    // строки заезжали на соседние панели.
                    let clip = if self.auto_height {
                        Rect::from_min_max(
                            body_rect.min,
                            Pos2::new(body_rect.right(), viewport.bottom()),
                        )
                    } else {
                        body_rect
                    };
                    body_ui.set_clip_rect(clip.intersect(ui.clip_rect()));
                    let inner_frame = egui::Frame::new()
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(&mut body_ui, |ui| content(ui));
                    out.inner = Some(inner_frame.inner);
                    if self.auto_height {
                        content_h = Some(inner_frame.response.rect.height());
                    }
                    if inner_frame.response.clicked() {
                        title_clicked = true;
                    }
                }

                // auto_height: этот кадр рисуем по фактической высоте
                // содержимого, чтобы рамка не отставала от него.
                if let Some(h) = content_h {
                    let wanted = clamp_size(
                        Vec2::new(draw.size.x, TITLE_H + h),
                        self.min_size,
                        self.max_size,
                    )
                    .y
                    .min(viewport.height() - VIEWPORT_MARGIN * 2.0);
                    rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), wanted));
                    if (draw.size.y - wanted).abs() > 0.5 {
                        draw.size.y = wanted;
                        user_moved.set(true);
                        ui.ctx().request_repaint();
                    }
                }

                // ── Resize handles (только по свободным осям) ──
                if self.resizable && !draw.collapsed && !(fixed_x && fixed_y) {
                    let d = handle_resize(ui, self.id, rect, text_color, fixed_x, fixed_y);
                    if d.any() {
                        out.resized = true;
                        user_moved.set(true);
                        // Противоположная грань — якорь: сначала клампим
                        // размер, потом считаем позицию от неё. Иначе на
                        // min_size окно продолжало бы ехать, не меняя ширины.
                        let right = draw.pos.x + draw.size.x;
                        let bottom = draw.pos.y + draw.size.y;
                        draw.size =
                            clamp_size(draw.size + d.size_delta(), self.min_size, self.max_size);
                        if d.left != 0.0 {
                            draw.pos.x = right - draw.size.x;
                        }
                        if d.top != 0.0 {
                            draw.pos.y = bottom - draw.size.y;
                        }
                    }
                }

                if title_clicked {
                    ui.ctx().move_to_top(LayerId::new(Order::Middle, self.id));
                }

                // ── Отложенные фон/тень/обводка по итоговому rect ──
                let final_rect = if draw.collapsed {
                    Rect::from_min_size(rect.min, Vec2::new(rect.width(), TITLE_H))
                } else {
                    rect
                };
                for (i, slot) in shadow_slots.iter().enumerate() {
                    painter.set(*slot, shadow_layer(final_rect, i));
                }
                painter.set(
                    body_slot,
                    egui::Shape::rect_filled(final_rect, CornerRadius::same(CORNER_R), bg),
                );
                painter.rect_stroke(
                    final_rect,
                    CornerRadius::same(CORNER_R),
                    Stroke::new(1.0, border),
                    StrokeKind::Inside,
                );
                out.rect = final_rect;
            });

        // ── Пост-обработка: сохраняем ЗАПРОШЕННОЕ состояние. ───
        //     Позиция/размер, изменённые пользователем в этом кадре,
        //     берутся из draw (они — относительно того, что он видел);
        //     иначе остаётся сохранённое, без клампа под viewport.
        if user_moved.get() {
            state.pos = draw.pos;
            state.size = draw.size;
        }
        state.collapsed = draw.collapsed;
        state.size = clamp_size(state.size, self.min_size, self.max_size);
        state.store(ctx, self.id);
        if let Some(c) = self.collapsed {
            *c = state.collapsed;
        }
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
    // Порядок важен: `min(right - TITLE_H).max(left - size + TITLE_H)`
    // при `viewport.width() < 2·TITLE_H` даёт `min < max` — окно
    // съезжало наполовину влево. Строим бинды сначала, потом clamp с
    // защитой `max >= min`.
    let x_max = right - TITLE_H;
    let x_min = (left - s.size.x + TITLE_H).min(x_max);
    let y_max = bottom - TITLE_H;
    let y_min = top.min(y_max);
    s.pos.x = s.pos.x.clamp(x_min, x_max);
    s.pos.y = s.pos.y.clamp(y_min, y_max);
    s
}

// ─── State ───────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug)]
struct WindowState {
    pos: Pos2,
    size: Vec2,
    collapsed: bool,
    /// Окно было закрыто (`open == false`) — при открытии развернуть.
    was_closed: bool,
}

impl WindowState {
    fn load_or(ctx: &Context, id: Id, default_pos: Option<Pos2>, default_size: Vec2) -> Self {
        ctx.data_mut(|d| {
            let b = d.get_persisted::<StateBits>(id);
            // Считаем состояние валидным только когда все f32 конечны и
            // размер положительный. `set_collapsed` до первого показа
            // пишет NaN в pos/size — эта же ветка ловит и повреждённое
            // состояние (например, повреждённый persistent-storage).
            let full = |b: &StateBits| {
                b.pos_x.is_finite()
                    && b.pos_y.is_finite()
                    && b.size_x.is_finite()
                    && b.size_y.is_finite()
                    && b.size_x > 0.0
                    && b.size_y > 0.0
            };
            match b {
                Some(b) if full(&b) => Self {
                    pos: Pos2::new(b.pos_x, b.pos_y),
                    size: Vec2::new(b.size_x, b.size_y),
                    collapsed: b.collapsed,
                    was_closed: b.was_closed,
                },
                Some(b) => Self {
                    pos: default_pos.unwrap_or(Pos2::new(120.0, 100.0)),
                    size: default_size,
                    collapsed: b.collapsed,
                    was_closed: b.was_closed,
                },
                None => Self {
                    pos: default_pos.unwrap_or(Pos2::new(120.0, 100.0)),
                    size: default_size,
                    collapsed: false,
                    was_closed: false,
                },
            }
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
                    was_closed: self.was_closed,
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
    was_closed: bool,
}

impl StateBits {
    /// Позиция/размер ещё не заданы (окно не показывалось).
    const UNSET: Self = Self {
        pos_x: f32::NAN,
        pos_y: f32::NAN,
        size_x: f32::NAN,
        size_y: f32::NAN,
        collapsed: false,
        was_closed: false,
    };
}

// ─── Отрисовка ────────────────────────────────────────────────────────

/// Один слой мягкой тени «карточки»: шесть расходящихся полупрозрачных
/// прямоугольников со сдвигом вниз — дешёвая имитация gaussian blur.
fn shadow_layer(rect: Rect, i: usize) -> egui::Shape {
    let f = i as f32;
    let alpha = ((28.0 - f * 4.5).max(3.0)) as u8;
    let expand = f + 1.0;
    let rr = rect
        .translate(Vec2::new(0.0, 3.0 + f * 0.7))
        .expand(expand * 0.6);
    egui::Shape::rect_filled(
        rr,
        CornerRadius::same(CORNER_R + i as u8),
        Color32::from_black_alpha(alpha),
    )
}

/// Сдвиг каждой грани окна за кадр. Тянут всегда ровно одну грань (или
/// две на углу), остальные — нули.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
struct EdgeDrag {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

impl EdgeDrag {
    fn any(self) -> bool {
        self != Self::default()
    }

    /// Прирост размера от сдвига граней.
    fn size_delta(self) -> Vec2 {
        Vec2::new(self.right - self.left, self.bottom - self.top)
    }
}

/// Обработка resize-хэндлов: четыре грани и четыре угла. Ось с `min == max`
/// (или высота при `auto_height`) не получает ни хэндла, ни курсора.
///
/// Возвращает сдвиги граней, а не один `delta`: при тяге за левую/верхнюю
/// грань меняется и позиция окна, и её нельзя посчитать до клампа размера —
/// иначе на минимальной ширине окно продолжало бы ехать вбок, уже не
/// уменьшаясь.
fn handle_resize(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    text_color: Color32,
    fixed_x: bool,
    fixed_y: bool,
) -> EdgeDrag {
    let mut d = EdgeDrag::default();
    let painter = ui.painter().clone();

    // ── Углы: приоритет над гранями, поэтому грани их зону не занимают. ──
    if !fixed_x && !fixed_y {
        let corners = [
            (
                "nw",
                rect.left_top(),
                egui::CursorIcon::ResizeNwSe,
                -1.0_f32,
                -1.0_f32,
            ),
            (
                "ne",
                rect.right_top(),
                egui::CursorIcon::ResizeNeSw,
                1.0,
                -1.0,
            ),
            (
                "sw",
                rect.left_bottom(),
                egui::CursorIcon::ResizeNeSw,
                -1.0,
                1.0,
            ),
            (
                "se",
                rect.right_bottom(),
                egui::CursorIcon::ResizeNwSe,
                1.0,
                1.0,
            ),
        ];
        for (name, corner, cursor, sx, sy) in corners {
            let h = RESIZE_HANDLE;
            let c = Rect::from_min_max(
                Pos2::new(
                    corner.x - if sx < 0.0 { 3.0 } else { h },
                    corner.y - if sy < 0.0 { 3.0 } else { h },
                ),
                Pos2::new(
                    corner.x + if sx < 0.0 { h } else { 3.0 },
                    corner.y + if sy < 0.0 { h } else { 3.0 },
                ),
            );
            let r = ui.interact(c, id.with(("resize", name)), Sense::drag());
            if r.hovered() || r.dragged() {
                ui.ctx().set_cursor_icon(cursor);
            }
            if r.dragged() {
                let dd = r.drag_delta();
                if sx < 0.0 {
                    d.left += dd.x;
                } else {
                    d.right += dd.x;
                }
                if sy < 0.0 {
                    d.top += dd.y;
                } else {
                    d.bottom += dd.y;
                }
            }
            // Штриховка-хинт — только у классического SE-угла. От цвета
            // текста с альфой: читается и на тёмной, и на светлой теме.
            if name == "se" {
                let hint_color = if r.hovered() {
                    text_color
                } else {
                    Color32::from_rgba_unmultiplied(
                        text_color.r(),
                        text_color.g(),
                        text_color.b(),
                        120,
                    )
                };
                let cx = rect.right() - 2.0;
                let cy = rect.bottom() - 2.0;
                for i in 0..3 {
                    let off = i as f32 * 3.0;
                    painter.line_segment(
                        [Pos2::new(cx - off, cy), Pos2::new(cx, cy - off)],
                        Stroke::new(1.0, hint_color),
                    );
                }
            }
        }
    }

    // Зона, которую грань уступает углам на своих концах.
    let corner_gap = if fixed_x || fixed_y {
        0.0
    } else {
        RESIZE_HANDLE
    };

    if !fixed_x {
        // Грань не заходит на title bar: там перетаскивание окна.
        let y0 = rect.top() + TITLE_H;
        let y1 = (rect.bottom() - corner_gap).max(y0 + 1.0);
        for (name, x, slot) in [
            ("l", rect.left(), &mut d.left),
            ("r", rect.right(), &mut d.right),
        ] {
            let edge = Rect::from_min_max(Pos2::new(x - 3.0, y0), Pos2::new(x + 3.0, y1));
            let r = ui.interact(edge, id.with(("resize", name)), Sense::drag());
            if r.hovered() || r.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if r.dragged() {
                *slot += r.drag_delta().x;
            }
        }
    }

    if !fixed_y {
        let x0 = rect.left() + corner_gap;
        let x1 = (rect.right() - corner_gap).max(x0 + 1.0);
        // Верхняя грань лежит на title bar — отдаём ей 3 px снаружи и 2 px
        // внутрь, чтобы окно по-прежнему легко таскалось за шапку.
        for (name, y, out_px, in_px, slot) in [
            ("t", rect.top(), 3.0, 2.0, &mut d.top),
            ("b", rect.bottom(), 3.0, 3.0, &mut d.bottom),
        ] {
            let edge = Rect::from_min_max(Pos2::new(x0, y - out_px), Pos2::new(x1, y + in_px));
            let r = ui.interact(edge, id.with(("resize", name)), Sense::drag());
            if r.hovered() || r.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            }
            if r.dragged() {
                *slot += r.drag_delta().y;
            }
        }
    }

    d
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
                was_closed: false,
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
                was_closed: false,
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
