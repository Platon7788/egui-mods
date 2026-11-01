//! Размещения панели (спека §6): размер [`Size`] и общий кадр панели над
//! движком.
//!
//! Встроенные размещения — в [`inline`] (`show` выделяет квадрат, `show_in`
//! только рисует и регистрирует узлы). HUD и popup — Task 11. Билдер вида —
//! `crate::orbit::Orbit`, рисование — `crate::paint`.

pub(crate) mod inline;

use egui::{Align2, Id, Rect, Ui, UiBuilder, Vec2, vec2};
use egui_mods_core::sanitize::{finite_or, non_negative_or, positive_or};

use crate::RadialOutput;
use crate::arrange::{self, OrbitArrangement, Params};
use crate::engine::Engine;
use crate::engine::a11y::{self, PanelRole};
use crate::engine::frame::{FrameInput, TargetKey};
use crate::engine::input::{self, InputMemory, InputOptions};
use crate::engine::keys::{self, KeyInput, KeyMemory};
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
    keys: KeyMemory,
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

/// Кадр панели в квадрате `square`: движок, клавиатура и AccessKit, ввод
/// указателя, команды, рисование. Ничего не выделяет (это дело `show`).
///
/// Корень панели — дочерний `Ui` с ролью `role` (спека §7.8): узлы
/// регистрируются в нём и становятся его детьми в дереве AccessKit. Свой
/// виджет дочерний `Ui` регистрирует пустым (`min_rect` не растёт: только
/// `interact` и `painter`), так что попадание и сквозной ввод не меняются.
///
/// Порядок кадра: движок → сочетания, запросы AccessKit, клавиши (команды к
/// свежему кадру) → регистрация целей (клик, Enter/Space на хабе) → команды
/// указателя → roving к итоговому кадру → рисование.
pub(crate) fn panel<A: Clone>(
    orbit: &Orbit<'_>,
    ui: &mut Ui,
    instance: Id,
    square: Rect,
    role: PanelRole,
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
    let hub_only = |e: &Engine| e.frame().collapsed || class == Class::Hub;
    let mut kin = KeyInput {
        hub: input::widget_id(instance, TargetKey::Hub),
        focus: orbit.focus,
        request_focus: orbit.request_focus,
        enabled,
        hub_only: hub_only(&inst.engine),
        shortcuts: orbit.shortcuts,
    };

    // Клавиатура и AccessKit — до регистрации: команды к свежему кадру.
    let mut cmds = Vec::new();
    keys::shortcuts(&ctx, radial, &mut inst.keys, &kin, &mut cmds);
    if enabled {
        a11y::poll(
            &ctx,
            &inst.engine,
            instance,
            kin.hub,
            orbit.focus,
            &mut inst.keys,
            &mut cmds,
        );
    }
    keys::request(&ctx, &kin);
    keys::before(&ctx, &arr, &inst.engine, &mut inst.keys, &kin, &mut cmds);
    if !cmds.is_empty() {
        changed |= inst
            .engine
            .run(&arr, &params, radial, state, &fin, &cmds, &mut out.events);
    }
    kin.hub_only = hub_only(&inst.engine);
    keys::fix_roving(&mut inst.keys, inst.engine.frame(), radial, kin.hub_only);

    let mut pui = ui.new_child(
        UiBuilder::new()
            .id_salt(instance)
            .max_rect(square)
            .accessibility_role(role.role()),
    );
    let hub_focusable = keys::hub_focusable(&ctx, &kin);
    let focused_before = ctx.memory(|m| m.has_focus(kin.hub));
    let roving = inst.keys.roving();
    let opts = InputOptions {
        hub_only: kin.hub_only,
        enabled,
        hub_focusable,
        roving,
        backdrop: (orbit.backdrop && !kin.hub_only).then(|| {
            Rect::from_center_size(
                square.center(),
                Vec2::splat(2.0 * paint::backdrop_radius(&style, d)),
            )
        }),
    };
    let describer = a11y::Describer {
        radial,
        frame: inst.engine.frame(),
        panel: role,
        hub_only: kin.hub_only,
        hub_focusable,
        active: roving
            .filter(|_| focused_before)
            .map(|k| input::widget_id(instance, k)),
    };
    let io = input::register(
        &mut pui,
        &inst.engine,
        &mut inst.input,
        instance,
        &opts,
        &mut |u, id, key, rect| describer.describe(u, id, key, rect),
    );
    let focused = keys::after_register(&ctx, &kin);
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
    kin.hub_only = hub_only(&inst.engine);
    keys::finish(&mut inst.keys, inst.engine.frame(), radial, kin.hub_only);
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
        focus: focused.then(|| inst.keys.roving().unwrap_or(TargetKey::Hub)),
    };
    paint::paint(&pui, &mut inst.engine, &mut inst.paint, radial, &pin);

    out.first_match = inst.engine.frame().first_match;
    out.pointer_over = io.pointer_over();
    out.used_rect = square;
    out.class = class;
    out.focused = focused;
    ctx.data_mut(|d| d.insert_temp(instance, inst));
    out
}
