//! Размещения панели (спека §6): размер [`Size`] и общий кадр панели над
//! движком.
//!
//! Встроенные размещения — в [`inline`] (`show` выделяет квадрат, `show_in`
//! только рисует и регистрирует узлы). HUD и popup — Task 11. Билдер вида —
//! `crate::orbit::Orbit`, рисование — `crate::paint`.

pub(crate) mod inline;

use egui::{Align2, Id, Rect, Ui, Vec2, vec2};
use egui_mods_core::sanitize::{finite_or, non_negative_or, positive_or};

use crate::RadialOutput;
use crate::arrange::{self, OrbitArrangement, Params};
use crate::engine::Engine;
use crate::engine::frame::FrameInput;
use crate::engine::input::{self, InputMemory, InputOptions};
use crate::geom::{self, Class};
use crate::model::Radial;
use crate::orbit::Orbit;
use crate::paint::{self, PaintInput, PaintMemory};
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

/// Память экземпляра между кадрами (в `Memory` по `Id` экземпляра).
#[derive(Clone, Debug, Default)]
struct Instance {
    engine: Engine,
    input: InputMemory,
    paint: PaintMemory,
    class: Option<Class>,
    /// Проход, в котором экземпляр уже показан (обнаружение двойников).
    pass: Option<u64>,
}

/// Анимация разрешена: билдер `animate(true)` и `anim_secs` не нулевой.
/// Нулевой (или отрицательный) `anim_secs` `normalized` заменил бы
/// умолчанием, поэтому смотрим на исходный стиль.
fn animation_on(orbit: &Orbit<'_>, base: &RadialStyle) -> bool {
    orbit.animate && !(base.anim_secs.is_finite() && base.anim_secs <= 0.0)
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
    // В выключенном родительском `Ui` egui кликов виджетам не даёт: панель
    // рисуется приглушённо и команд не исполняет сама.
    let enabled = orbit.enabled && ui.is_enabled();
    let hub_only = inst.engine.frame().collapsed || class == Class::Hub;
    let opts = InputOptions {
        hub_only,
        enabled,
        focus: orbit.focus,
        roving_index: None,
        backdrop: (orbit.backdrop && !hub_only).then(|| {
            Rect::from_center_size(
                square.center(),
                Vec2::splat(2.0 * paint::backdrop_radius(&style, d)),
            )
        }),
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

    let pin = PaintInput {
        instance,
        style: &style,
        square,
        class,
        labels: orbit.labels,
        selection: orbit.selection,
        enabled,
        animate: animation_on(orbit, &base),
        backdrop: orbit.backdrop,
        hub: &orbit.hub,
        hovered: io.hovered_key(),
    };
    paint::paint(ui, &mut inst.engine, &mut inst.paint, radial, &pin);

    out.first_match = inst.engine.frame().first_match;
    out.pointer_over = io.pointer_over();
    out.used_rect = square;
    out.class = class;
    ctx.data_mut(|d| d.insert_temp(instance, inst));
    out
}
