//! Размещения панели (спека §6): билдер [`Orbit`], размер [`Size`] и общий
//! кадр панели над движком.
//!
//! Встроенные размещения — в [`inline`] (`show` выделяет квадрат, `show_in`
//! только рисует и регистрирует узлы). HUD и popup — Task 11.
//!
//! Рисование здесь — временная отладочная заглушка (круги и пилюли): её
//! заменяет полноценное рисование Task 9.

pub(crate) mod inline;

use egui::{Align2, AsIdSalt, Color32, Id, IdSalt, Rect, Stroke, Ui, Vec2, vec2};
use egui_mods_core::sanitize::{finite_or, non_negative_or, positive_or};

use crate::RadialOutput;
use crate::arrange::{self, OrbitArrangement, Params};
use crate::engine::Engine;
use crate::engine::frame::{FrameInput, ItemKind, TargetKey};
use crate::engine::input::{self, InputMemory, InputOptions};
use crate::geom::{self, Class, Shape};
use crate::model::{Focus, Hub, Labels, Radial, Selection};
use crate::state::RadialState;
use crate::style::RadialStyle;

/// Наибольший диаметр (защита от враждебных чисел).
const MAX_DIAMETER: f32 = 16384.0;

/// Размер квадрата панели (спека §4.1).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Size {
    /// Квадрат фиксированного диаметра (макет — 480 pt).
    Fixed(f32),
    /// Квадрат по меньшей конечной стороне доступной области, зажатый только
    /// сверху (`≤ max`). Меньше `min` — класс [`Class::Hub`] (рисуется только
    /// хаб), квадрат равен доступному размеру.
    Fit {
        /// Нижняя граница полноценного вида (по умолчанию 160).
        min: f32,
        /// Верхняя граница диаметра (по умолчанию 640).
        max: f32,
    },
}

impl Default for Size {
    fn default() -> Self {
        Self::Fit {
            min: geom::FIT_MIN_DEFAULT,
            max: geom::FIT_MAX_DEFAULT,
        }
    }
}

impl Size {
    /// Диаметр для доступной области `avail` (мусор очищается).
    #[must_use]
    pub(crate) fn diameter(self, avail: Vec2) -> f32 {
        match self {
            Self::Fixed(d) => positive_or(d, arrange::BASE_DIAMETER).min(MAX_DIAMETER),
            Self::Fit { min, max } => geom::fit(avail, min, max).min(MAX_DIAMETER),
        }
    }

    /// Нижняя граница полноценного вида.
    #[must_use]
    fn min(self) -> f32 {
        match self {
            Self::Fixed(_) => geom::FIT_MIN_DEFAULT,
            Self::Fit { min, .. } => non_negative_or(min, geom::FIT_MIN_DEFAULT),
        }
    }
}

/// Квадрат диаметра `d` в области `area` по `align`. Не конечная сторона
/// области (высота в вертикальном `ScrollArea`) заменяется диаметром.
#[must_use]
pub(crate) fn place_square(area: Rect, d: f32, align: Align2) -> Rect {
    let side = |v: f32| finite_or(v, d).max(0.0);
    let min = egui::pos2(finite_or(area.min.x, 0.0), finite_or(area.min.y, 0.0));
    let frame = Rect::from_min_size(min, vec2(side(area.width()), side(area.height())));
    align.align_size_within_rect(Vec2::splat(d), frame)
}

/// Круговая панель «Орбита» (спека §9.1): узлы на кольце вокруг хаба.
///
/// Билдеры ядра (§5.5) пока только запоминаются; поведение подключается по
/// задачам плана (подписи, анимация — Task 9, фокус — Task 10).
#[derive(Clone, Debug)]
#[must_use]
pub struct Orbit<'a> {
    pub(crate) salt: IdSalt,
    pub(crate) style: Option<RadialStyle>,
    pub(crate) size: Size,
    pub(crate) selection: Selection,
    pub(crate) labels: Labels,
    pub(crate) capacity: usize,
    pub(crate) filter: &'a str,
    pub(crate) animate: bool,
    pub(crate) enabled: bool,
    pub(crate) align: Align2,
    pub(crate) focus: Focus,
    pub(crate) hub: Hub<'a>,
}

impl<'a> Orbit<'a> {
    /// Панель с солью `id`. У встроенных размещений `Id` экземпляра —
    /// `ui.scope_id().with(id)`; два экземпляра на одном `Id` в одном
    /// проходе — паника в debug.
    pub fn new(id: impl AsIdSalt) -> Self {
        Self {
            salt: IdSalt::new(id),
            style: None,
            size: Size::default(),
            selection: Selection::default(),
            labels: Labels::default(),
            capacity: 8,
            filter: "",
            animate: true,
            enabled: true,
            align: Align2::CENTER_CENTER,
            focus: Focus::default(),
            hub: Hub::default(),
        }
    }

    /// Стиль (по умолчанию — `RadialStyle::from_visuals` текущего `Ui`).
    pub fn style(mut self, style: RadialStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Размер квадрата (по умолчанию `Size::Fit { min: 160, max: 640 }`).
    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// Кто ведёт выбор (по умолчанию `Selection::Persistent`).
    pub fn selection(mut self, selection: Selection) -> Self {
        self.selection = selection;
        self
    }

    /// Где показывать подписи (по умолчанию `Labels::Auto`).
    pub fn labels(mut self, labels: Labels) -> Self {
        self.labels = labels;
        self
    }

    /// Мест в кольце (по умолчанию 8; больше узлов — страницы).
    pub fn capacity(mut self, capacity: usize) -> Self {
        self.capacity = capacity;
        self
    }

    /// Строка фильтра (пустая — фильтра нет).
    pub fn filter(mut self, query: &'a str) -> Self {
        self.filter = query;
        self
    }

    /// Анимация раскрытия (по умолчанию включена).
    pub fn animate(mut self, on: bool) -> Self {
        self.animate = on;
        self
    }

    /// Панель включена (выключенная рисуется приглушённо и поглощает ввод).
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }

    /// Положение квадрата в избыточной области (по умолчанию по центру).
    pub fn align(mut self, align: Align2) -> Self {
        self.align = align;
        self
    }

    /// Фокусируемость с клавиатуры (по умолчанию `Focus::Tab`).
    pub fn focus(mut self, focus: Focus) -> Self {
        self.focus = focus;
        self
    }

    /// Оформление хаба.
    pub fn hub(mut self, hub: Hub<'a>) -> Self {
        self.hub = hub;
        self
    }
}

/// Память экземпляра между кадрами (в `Memory` по `Id` экземпляра).
#[derive(Clone, Debug, Default)]
struct Instance {
    engine: Engine,
    input: InputMemory,
    class: Option<Class>,
    /// Проход, в котором экземпляр уже показан (обнаружение двойников).
    pass: Option<u64>,
}

/// Кадр панели в квадрате `square`: движок, ввод, команды, рисование.
/// Ничего не выделяет (это дело `show`).
pub(crate) fn panel<A: Clone>(
    orbit: &Orbit<'_>,
    ui: &mut Ui,
    instance: Id,
    square: Rect,
    radial: &Radial<'_, A>,
    state: &mut RadialState,
) -> RadialOutput<A> {
    let ctx = ui.ctx().clone();
    let mut inst: Instance = ctx
        .data_mut(|d| d.remove_temp(instance))
        .unwrap_or_default();
    let pass = ctx.cumulative_pass_nr();
    if cfg!(debug_assertions) && inst.pass == Some(pass) {
        panic!(
            "egui-radial: два экземпляра панели на один Id {instance:?} в одном проходе — \
             задайте разные Orbit::new(..)"
        );
    }
    inst.pass = Some(pass);

    let d = square.width();
    let class = geom::class_with_min(d, orbit.size.min(), inst.class);
    inst.class = Some(class);
    let base = orbit
        .style
        .clone()
        .unwrap_or_else(|| RadialStyle::from_visuals(ui.visuals()));
    let style = arrange::scaled_style(&base, d);
    let params = Params {
        center: square.center(),
        diameter: d,
        style: &style,
        collapsed: state.collapsed,
        chip_bounds: square,
        pan: state.pan,
    };
    let fin = FrameInput::new(orbit.capacity, orbit.filter)
        .with_selection(orbit.selection)
        .with_class(class);
    let arr = OrbitArrangement;

    let mut out = RadialOutput::default();
    let mut changed = inst
        .engine
        .run(&arr, &params, radial, state, &fin, &[], &mut out.events);
    let opts = InputOptions {
        hub_only: inst.engine.frame().collapsed || class == Class::Hub,
        enabled: orbit.enabled,
        focus: orbit.focus,
    };
    let io = input::register(ui, &inst.engine, &mut inst.input, instance, &opts);
    if !io.cmds.is_empty() {
        changed |= inst.engine.run(
            &arr,
            &params,
            radial,
            state,
            &fin,
            &io.cmds,
            &mut out.events,
        );
    }
    if changed {
        // Ровно один кадр: приложение до панели видело старое состояние.
        ctx.request_repaint();
    }

    paint_debug(ui, &inst.engine, &style, &opts, orbit.enabled, io.hovered);

    out.first_match = inst.engine.frame().first_match;
    out.pointer_over = io.pointer_over();
    out.used_rect = square;
    out.class = class;
    ctx.data_mut(|d| d.insert_temp(instance, inst));
    out
}

/// Временное рисование (до Task 9): трек, места кругами, чипы пилюлями, хаб.
/// Выключенное и приглушённое — цветом, без `Ui::disable`.
fn paint_debug(
    ui: &Ui,
    engine: &Engine,
    style: &RadialStyle,
    opts: &InputOptions,
    enabled: bool,
    hovered: Option<TargetKey>,
) {
    let painter = ui.painter();
    let fill = |on: bool, hot: bool| {
        if !on || !enabled {
            style.node_bg.gamma_multiply(0.4)
        } else if hot {
            style.node_bg_hover
        } else {
            style.node_bg
        }
    };
    let line = Stroke::new(1.0, style.line);
    if !opts.hub_only {
        if let arrange::Track::Circle { c, r } = engine.decor().track {
            painter.circle_stroke(c, r, line);
        }
        let frame = engine.frame();
        for (slot, item) in engine.slots().iter().zip(&frame.items) {
            let key = item.id.map_or(TargetKey::Nav, TargetKey::Node);
            let on = matches!(item.kind, ItemKind::Nav { .. }) || item.flags.enabled;
            let stroke = if item.flags.selected {
                Stroke::new(1.0, style.accent)
            } else {
                line
            };
            paint_shape(painter, slot.shape, fill(on, hovered == Some(key)), stroke);
        }
        for (shape, chip) in engine.chip_shapes().iter().zip(&frame.chips) {
            let hot = hovered == Some(TargetKey::Chip(chip.id));
            paint_shape(painter, *shape, fill(chip.flags.enabled, hot), line);
        }
    }
    let hub = engine.decor().hub;
    paint_shape(
        painter,
        hub,
        fill(true, hovered == Some(TargetKey::Hub)),
        line,
    );
}

fn paint_shape(painter: &egui::Painter, shape: Shape, fill: Color32, stroke: Stroke) {
    match shape {
        Shape::Circle { c, r } => {
            painter.circle(c, r, fill, stroke);
        }
        Shape::Pill { rect, r } => {
            painter.rect(rect, r, fill, stroke, egui::StrokeKind::Inside);
        }
        other => {
            painter.rect(other.bounds(), 0.0, fill, stroke, egui::StrokeKind::Inside);
        }
    }
}
