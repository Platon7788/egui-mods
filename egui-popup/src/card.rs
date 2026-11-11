//! `Card` — панель в углу региона и `CardStack` — их вертикальная раскладка.

use egui::{Area, Context, Id, InnerResponse, Order, Pos2, Rect, Ui};
use egui_mods_core::overlay::{OverlayMetrics, OverlaySkin};

/// Позиция карточки: правый верхний угол `region` с отступом `margin` на
/// высоте `y`; в узком регионе не уходит левее `region.left() + margin`.
fn corner_pos(region: Rect, width: f32, margin: f32, y: f32) -> Pos2 {
    Pos2::new(
        (region.right() - width - margin).max(region.left() + margin),
        y,
    )
}

/// Прямоугольник из публичного поля, пригодный для egui: конечный и не
/// вывернутый (нулевой размер допустим).
fn sane_rect(rect: Option<Rect>) -> Option<Rect> {
    rect.filter(|r| r.is_finite() && r.width() >= 0.0 && r.height() >= 0.0)
}

/// Панель в углу региона на `egui::Area` (`Order::Foreground`, фиксированная
/// позиция). В отличие от [`crate::Popup`] ограничивается **заданным
/// прямоугольником**, а не экраном: у `egui::Popup` нет `constrain_to`.
///
/// Ширина панели (с рамкой) — [`OverlayMetrics::card_width`], цвета — скин.
/// Скин красит только `Ui` внутри панели, `Style` контекста не меняется.
///
/// ```
/// use egui::Id;
/// use egui_mods_core::overlay::OverlaySkin;
/// use egui_popup::Card;
///
/// # egui::__run_test_ui(|ui| {
/// let skin = OverlaySkin::dark();
/// let region = ui.max_rect();
/// Card::new(Id::unique("goto"), &skin)
///     .region(region)
///     .top_right_at(region.top() + 8.0)
///     .show(ui.ctx(), |ui| {
///         ui.label("Go to address");
///     });
/// # });
/// ```
#[derive(Debug)]
#[must_use = "вызовите `.show(ctx, …)`"]
pub struct Card<'a> {
    id: Id,
    skin: &'a OverlaySkin,
    metrics: OverlayMetrics,
    region: Option<Rect>,
    constrain_to: Option<Rect>,
    y: Option<f32>,
    pos: Option<Pos2>,
    enabled: bool,
}

impl<'a> Card<'a> {
    /// Карточка с `id` слоя `egui::Area` и скином.
    pub fn new(id: Id, skin: &'a OverlaySkin) -> Self {
        Self {
            id,
            skin,
            metrics: OverlayMetrics::default(),
            region: None,
            constrain_to: None,
            y: None,
            pos: None,
            enabled: true,
        }
    }

    /// Размеры (ширина, отступы, поля региона). По умолчанию —
    /// [`OverlayMetrics::default`].
    pub fn metrics(mut self, metrics: OverlayMetrics) -> Self {
        self.metrics = metrics;
        self
    }

    /// Регион, в углу которого стоит карточка. По умолчанию — весь экран
    /// (`ctx.content_rect()`).
    pub fn region(mut self, region: Rect) -> Self {
        self.region = Some(region);
        self
    }

    /// Прямоугольник, за который карточка не выходит. По умолчанию — регион.
    pub fn constrain_to(mut self, rect: Rect) -> Self {
        self.constrain_to = Some(rect);
        self
    }

    /// Правый верхний угол региона (с отступом `margin`), верх карточки — на
    /// высоте `y`. По умолчанию `y` — верх региона плюс `margin`.
    pub fn top_right_at(mut self, y: f32) -> Self {
        self.y = Some(y);
        self
    }

    /// Произвольная позиция левого верхнего угла (перекрывает
    /// [`Card::top_right_at`]).
    pub fn pos(mut self, pos: Pos2) -> Self {
        self.pos = Some(pos);
        self
    }

    /// `false` — карточка видна, но не принимает ввод (например, окно
    /// приложения без фокуса). По умолчанию `true`.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Показать карточку. Возвращает результат содержимого и ответ области
    /// (`response.rect` — фактический прямоугольник).
    ///
    /// Нефинитные или вывернутые `region`/`constrain_to` заменяются
    /// умолчаниями (экран и регион), нефинитные `pos`/`y` — углом региона:
    /// egui не принимает NaN-прямоугольники.
    pub fn show<R>(self, ctx: &Context, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let m = self.metrics.sanitized();
        let region = sane_rect(self.region).unwrap_or_else(|| ctx.content_rect());
        let y = self
            .y
            .filter(|y| y.is_finite())
            .unwrap_or(region.top() + m.margin);
        let pos = self
            .pos
            .filter(|p| p.is_finite())
            .unwrap_or_else(|| corner_pos(region, m.card_width, m.margin, y));
        let skin = self.skin;
        let frame = skin.frame_with(&m);
        // Ширина внутри рамки: наружная — ровно `card_width` (отступы и
        // обводка 1 px с двух сторон).
        let pad = m.padding.round().clamp(0.0, 127.0);
        let inner_w = (m.card_width - 2.0 * (pad + 1.0)).max(0.0);
        Area::new(self.id)
            .enabled(self.enabled)
            .order(Order::Foreground)
            .fixed_pos(pos)
            .constrain_to(sane_rect(self.constrain_to).unwrap_or(region))
            .show(ctx, |ui| {
                skin.apply(ui.style_mut());
                frame
                    .show(ui, |ui| {
                        ui.set_width(inner_w);
                        content(ui)
                    })
                    .inner
            })
    }
}

/// Вертикальная раскладка карточек в углу региона: каждая следующая — под
/// предыдущей через [`OverlayMetrics::gap`].
///
/// ```
/// use egui::Id;
/// use egui_mods_core::overlay::OverlaySkin;
/// use egui_popup::{Card, CardStack};
///
/// # egui::__run_test_ui(|ui| {
/// let skin = OverlaySkin::dark();
/// let region = ui.max_rect();
/// let mut stack = CardStack::new(region.top() + 8.0, Default::default());
/// stack.push(ui.ctx(), Card::new(Id::unique("a"), &skin).region(region), |ui| {
///     ui.label("first");
/// });
/// stack.push(ui.ctx(), Card::new(Id::unique("b"), &skin).region(region), |ui| {
///     ui.label("second");
/// });
/// # });
/// ```
#[derive(Clone, Copy, Debug)]
pub struct CardStack {
    metrics: OverlayMetrics,
    y: f32,
}

impl CardStack {
    /// Стек с верхом первой карточки на высоте `top`.
    pub fn new(top: f32, metrics: OverlayMetrics) -> Self {
        Self {
            metrics: metrics.sanitized(),
            y: if top.is_finite() { top } else { 0.0 },
        }
    }

    /// Верх следующей карточки.
    pub fn y(&self) -> f32 {
        self.y
    }

    /// Показать карточку на текущей высоте и сдвинуть стек под неё (по
    /// фактическому прямоугольнику этого кадра). Размеры карточки — размеры
    /// стека: её собственные [`Card::metrics`] и [`Card::top_right_at`]
    /// заменяются.
    pub fn push<R>(
        &mut self,
        ctx: &Context,
        card: Card<'_>,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let out = card
            .metrics(self.metrics)
            .top_right_at(self.y)
            .show(ctx, content);
        self.y = out.response.rect.bottom() + self.metrics.gap;
        out
    }

    /// Верх карточки под областью `last_area_id`, показанной раньше (по её
    /// прямоугольнику из памяти egui): низ плюс `gap`. Области ещё нет
    /// (первый кадр) — `fallback`, оценку задаёт вызывающий.
    pub fn next_y(&self, ctx: &Context, last_area_id: Id, fallback: f32) -> f32 {
        ctx.memory(|m| m.area_rect(last_area_id))
            .map_or(fallback, |r| r.bottom() + self.metrics.gap)
    }
}
