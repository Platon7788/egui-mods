//! `Card` — панель в углу региона и `CardStack` — их вертикальная раскладка.

use egui::emath::TSTransform;
use egui::{Area, Context, Id, InnerResponse, LayerId, Order, Pos2, Rect, Ui};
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

/// Панель в углу региона на `egui::Area` (фиксированная позиция). В отличие
/// от [`crate::Popup`] ограничивается **заданным прямоугольником**, а не
/// экраном: у `egui::Popup` нет `constrain_to`.
///
/// Показ:
/// - [`Card::show_in`] — над слоем родителя `ui` (его `Order`, подслой
///   egui): карточка в плавающем окне не ложится поверх других окон;
/// - [`Card::show`] — `Order::Foreground`, поверх всего (в том числе чужих
///   окон).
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
///     .show_in(ui, |ui| {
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
    /// Карточка с `id` слоя `egui::Area` и скином. `id` — **роль** карточки
    /// («поиск», «переход»), а не содержимое: egui не освобождает слои.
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
    /// (`ctx.content_rect()`) у [`Card::show`] и видимая часть родителя
    /// (`ui.clip_rect()`) у [`Card::show_in`].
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

    /// Показать карточку поверх всего (`Order::Foreground`). Координаты —
    /// глобальные. Возвращает результат содержимого и ответ области
    /// (`response.rect` — фактический прямоугольник).
    ///
    /// Нефинитные или вывернутые `region`/`constrain_to` заменяются
    /// умолчаниями (экран и регион), нефинитные `pos`/`y` — углом региона:
    /// egui не принимает NaN-прямоугольники.
    pub fn show<R>(self, ctx: &Context, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let region = ctx.content_rect();
        self.show_on(
            ctx,
            Order::Foreground,
            region,
            TSTransform::IDENTITY,
            content,
        )
    }

    /// Показать карточку над слоем `ui`: её `Area` — того же `Order`, что
    /// родитель, и подслой egui (`Context::set_sublayer`) — стоит сразу над
    /// ним, но не выше окон, лежащих над родителем. Координаты — слоя `ui`
    /// (его трансформация учитывается). Остальное — как у [`Card::show`].
    pub fn show_in<R>(self, ui: &Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let ctx = ui.ctx();
        let parent = ui.layer_id();
        // egui поддерживает один уровень подслоёв: у карточки внутри
        // карточки родитель — корневой слой.
        let root = ctx
            .memory(|m| m.areas().parent_layer(parent))
            .unwrap_or(parent);
        ctx.set_sublayer(root, LayerId::new(root.order, self.id));
        let to_global = ctx
            .layer_transform_to_global(parent)
            .unwrap_or(TSTransform::IDENTITY);
        self.show_on(ctx, root.order, ui.clip_rect(), to_global, content)
    }

    fn show_on<R>(
        self,
        ctx: &Context,
        order: Order,
        default_region: Rect,
        to_global: TSTransform,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let m = self.metrics.sanitized();
        let region = sane_rect(self.region)
            .or(sane_rect(Some(default_region)))
            .unwrap_or_else(|| ctx.content_rect());
        let y = self
            .y
            .filter(|y| y.is_finite())
            .unwrap_or(region.top() + m.margin);
        let pos = self
            .pos
            .filter(|p| p.is_finite())
            .unwrap_or_else(|| corner_pos(region, m.card_width, m.margin, y));
        let constrain = sane_rect(self.constrain_to).unwrap_or(region);
        let (pos, constrain) = (to_global * pos, to_global * constrain);
        let skin = self.skin;
        let frame = skin.frame_with(&m);
        // Ширина внутри рамки: наружная — ровно `card_width`.
        let inner_w = m.content_width(m.card_width);
        Area::new(self.id)
            .enabled(self.enabled)
            .order(order)
            .fixed_pos(pos)
            .constrain_to(constrain)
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

/// Перевод глобальных координат в координаты слоя `ui`.
fn from_global(ui: &Ui) -> TSTransform {
    ui.ctx()
        .layer_transform_from_global(ui.layer_id())
        .unwrap_or(TSTransform::IDENTITY)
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
/// stack.push_in(ui, Card::new(Id::unique("a"), &skin).region(region), |ui| {
///     ui.label("first");
/// });
/// stack.push_in(ui, Card::new(Id::unique("b"), &skin).region(region), |ui| {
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
        self.advance(TSTransform::IDENTITY, out.response.rect);
        out
    }

    /// То же через [`Card::show_in`]: над слоем `ui`.
    pub fn push_in<R>(
        &mut self,
        ui: &Ui,
        card: Card<'_>,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let out = card
            .metrics(self.metrics)
            .top_right_at(self.y)
            .show_in(ui, content);
        self.advance(from_global(ui), out.response.rect);
        out
    }

    /// Сдвинуть стек под карточку `card` (прямоугольник слоя карточки —
    /// глобальный; `from_global` переводит его в координаты стека).
    fn advance(&mut self, from_global: TSTransform, card: Rect) {
        self.y = (from_global * card).bottom() + self.metrics.gap;
    }

    /// Верх карточки под областью `last_area_id`, показанной раньше (по её
    /// прямоугольнику из памяти egui): низ плюс `gap`. Области ещё нет
    /// (первый кадр) — `fallback`, оценку задаёт вызывающий.
    ///
    /// Результат — в глобальных координатах, для карточек через
    /// [`Card::show`]. Для [`Card::show_in`] в слое с трансформацией берите
    /// [`Self::next_y_in`].
    pub fn next_y(&self, ctx: &Context, last_area_id: Id, fallback: f32) -> f32 {
        ctx.memory(|m| m.area_rect(last_area_id))
            .map_or(fallback, |r| r.bottom() + self.metrics.gap)
    }

    /// [`Self::next_y`] в координатах слоя `ui` — для карточек, показанных
    /// через [`Card::show_in`]: egui хранит прямоугольник области в
    /// глобальных координатах, здесь он переводится обратно.
    pub fn next_y_in(&self, ui: &Ui, last_area_id: Id, fallback: f32) -> f32 {
        let from_global = from_global(ui);
        ui.ctx()
            .memory(|m| m.area_rect(last_area_id))
            .map_or(fallback, |r| (from_global * r).bottom() + self.metrics.gap)
    }
}
