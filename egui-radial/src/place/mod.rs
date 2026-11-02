//! Размещения панели (спека §6): размер [`Size`] и общий кадр панели над
//! движком.
//!
//! Встроенные размещения — в [`inline`] (`show` выделяет квадрат, `show_in`
//! только рисует и регистрирует узлы); слои над миром — [`hud`]
//! (`show_hud`, постоянный) и [`popup`] (`show_popup`, открывается по
//! параметру); общая механика слоя — [`layer`]; рамка, положение и
//! закрепление HUD (чистая математика) — [`pin`]. Билдер вида —
//! `crate::orbit::Orbit`, рисование — `crate::paint`.

pub(crate) mod hud;
pub(crate) mod inline;
pub(crate) mod layer;
pub(crate) mod list;
pub mod pin;
pub(crate) mod popup;
pub(crate) mod registry;

use egui::{Align2, Context, Id, Rect, Ui, UiBuilder, Vec2, vec2};
use egui_mods_core::sanitize::{finite_or, non_negative_or, positive_or};

use crate::RadialOutput;
use crate::arrange::{self, Arrangement, HubKind, Params};
use crate::engine::Engine;
use crate::engine::a11y::{self, PanelRole};
use crate::engine::command::Command;
use crate::engine::controls::{self, ControlsInput, ControlsMemory};
use crate::engine::frame::{FrameInput, TargetKey};
use crate::engine::input::{self, InputMemory, InputOptions};
use crate::engine::keys::{self, KeyInput, KeyMemory};
use crate::geom::{self, Class};
use crate::model::{Focus, Radial};
use crate::paint::{self, PaintInput, PaintMemory};
use crate::state::RadialState;
use crate::style::RadialStyle;
use crate::view::{Core, ViewKind, ViewOpts, arrangement};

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
    controls: ControlsMemory,
    paint: PaintMemory,
    class: Option<Class>,
    /// Проход, в котором экземпляр уже показан (обнаружение двойников).
    pass: Option<u64>,
    /// Отметки показа для уборки памяти (`registry`).
    seen: registry::Seen,
}

/// Анимация разрешена: билдер `animate(true)` и `anim_secs` не нулевой.
/// Нулевой (или отрицательный) `anim_secs` `normalized` заменил бы
/// умолчанием, поэтому смотрим на исходный стиль.
fn animation_on(core: &Core<'_>, base: &RadialStyle) -> bool {
    core.animate && !(base.anim_secs.is_finite() && base.anim_secs <= 0.0)
}

/// Как размещение показывает панель в этом кадре.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    /// Квадрат панели.
    pub(crate) square: Rect,
    /// Роль корня AccessKit.
    pub(crate) role: PanelRole,
    /// Границы прижима чипов (квадрат; у HUD/popup — `content_rect`).
    pub(crate) chip_bounds: Rect,
    /// Рамка списка детей класса `Tiny` (окно; у HUD — `Host`).
    pub(crate) list_bounds: Rect,
    /// Режим фокуса (умолчание размещения уже подставлено).
    pub(crate) focus: Focus,
    /// Запрос фокуса хабу в этом кадре (`Orbit::request_focus`, захват popup).
    pub(crate) request_focus: bool,
    /// Esc и без фокуса панели, если фокуса нет ни у кого (popup).
    pub(crate) escape_unfocused: bool,
    /// Нажатие хаба вне класса `Hub` не сворачивает, а отмечается в
    /// [`Extra::hub_pressed`] (popup: хаб-«×» закрывает).
    pub(crate) hub_closes: bool,
    /// Ввод и клавиатура; `false` — только рисование (закрывающийся popup).
    pub(crate) interactive: bool,
    /// Цель анимации раскрытия вместо `!collapsed` (popup: `open`).
    pub(crate) expand: Option<bool>,
    /// Начать «с чистого листа»: чипы закрыты, roving — хаб, чипы прошлого
    /// показа не доигрываются (popup в кадре открытия).
    pub(crate) reset: bool,
}

impl Place {
    /// Встроенное размещение в квадрате `square`; список детей класса
    /// `Tiny` — в окне `screen` (`ctx.content_rect()`).
    pub(crate) fn inline(core: &Core<'_>, square: Rect, screen: Rect) -> Self {
        Self {
            square,
            role: PanelRole::Navigation,
            chip_bounds: square,
            list_bounds: screen,
            focus: core.focus.unwrap_or(Focus::Tab),
            request_focus: core.request_focus,
            escape_unfocused: false,
            hub_closes: false,
            interactive: true,
            expand: None,
            reset: false,
        }
    }

    /// Слой над миром (HUD, popup): чипы прижаты к `content`, остальное —
    /// как у встроенных; особенности popup задаёт он сам поверх.
    pub(crate) fn layer(
        core: &Core<'_>,
        square: Rect,
        content: Rect,
        role: PanelRole,
        focus: Focus,
    ) -> Self {
        Self {
            role,
            chip_bounds: content,
            list_bounds: content,
            focus,
            ..Self::inline(core, square, content)
        }
    }
}

/// Что панель сообщает размещению сверх [`RadialOutput`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Extra {
    /// Прямоугольник нарисованного под указателем (цель или подложка) —
    /// для `Areas::set_state` слоя HUD/popup.
    pub(crate) hot_rect: Option<Rect>,
    /// Ограничивающий прямоугольник хаба.
    pub(crate) hub_rect: Rect,
    /// Нажатие закреплено на хабе (перенос HUD).
    pub(crate) pressing_hub: bool,
    /// Второй Esc (чипов нет).
    pub(crate) escaped: bool,
    /// Нажат хаб при `Place::hub_closes`.
    pub(crate) hub_pressed: bool,
    /// В этом кадре было нажатие (любой кнопкой), не доставшееся ни одному
    /// виджету панели (ушло миру).
    pub(crate) pressed_outside: bool,
    /// Доля раскрытия после рисования.
    pub(crate) expand: f32,
}

impl Default for Extra {
    fn default() -> Self {
        Self {
            hot_rect: None,
            hub_rect: Rect::NOTHING,
            pressing_hub: false,
            escaped: false,
            hub_pressed: false,
            pressed_outside: false,
            expand: 0.0,
        }
    }
}

/// Неизменный вход кадра панели (после первого `Engine::run`).
struct Pass<'p, 'a, 'r, A> {
    ctx: &'p Context,
    core: &'p Core<'a>,
    arr: &'static dyn Arrangement,
    place: &'p Place,
    instance: Id,
    radial: &'p Radial<'r, A>,
    params: &'p Params<'p>,
    fin: &'p FrameInput<'p>,
    class: Class,
}

impl<A: Clone> Pass<'_, '_, '_, A> {
    fn hub_only(&self, e: &Engine) -> bool {
        e.frame().collapsed || self.class == Class::Hub
    }

    /// Прогнать команды на движке (если есть) без повторной сборки кадра
    /// (кадр собран первым `Engine::run` этого же вызова); `true` —
    /// состояние изменилось.
    fn run(
        &self,
        inst: &mut Instance,
        state: &mut RadialState,
        cmds: &[Command],
        out: &mut RadialOutput<A>,
    ) -> bool {
        !cmds.is_empty()
            && inst.engine.run_more(
                self.arr,
                self.params,
                self.radial,
                state,
                self.fin,
                cmds,
                &mut out.events,
            )
    }

    /// Клавиатура и AccessKit до регистрации (команды к свежему кадру):
    /// сочетания, запросы AccessKit, запрос/отказ фокуса, клавиши панели.
    /// Возвращает «второй Esc».
    fn keyboard(&self, inst: &mut Instance, kin: &KeyInput, cmds: &mut Vec<Command>) -> bool {
        let ctx = self.ctx;
        keys::shortcuts(ctx, self.radial, &mut inst.keys, kin, cmds);
        if kin.enabled {
            a11y::poll(
                ctx,
                &inst.engine,
                self.instance,
                kin.hub,
                self.place.focus,
                &mut inst.keys,
                cmds,
            );
        }
        keys::request(ctx, kin);
        keys::before(
            ctx,
            self.arr,
            self.radial,
            &inst.engine,
            &mut inst.keys,
            kin,
            cmds,
        );
        inst.keys.take_escaped()
    }

    /// Регистрация целей в корне панели `pui` с описанием для AccessKit,
    /// фильтр фокуса. Возвращает ввод кадра и «хаб в фокусе».
    fn pointer(
        &self,
        pui: &mut Ui,
        lui: Option<&Ui>,
        inst: &mut Instance,
        kin: &KeyInput,
        backdrop: Option<Rect>,
    ) -> (input::Interactions, bool) {
        let ctx = self.ctx;
        let hub_focusable = keys::hub_focusable(ctx, kin);
        let focused_before = ctx.memory(|m| m.has_focus(kin.hub));
        let roving = inst.keys.roving();
        let opts = InputOptions {
            hub_only: kin.hub_only,
            enabled: kin.enabled,
            hub_focusable,
            roving,
            backdrop,
        };
        let describer = a11y::Describer {
            radial: self.radial,
            frame: inst.engine.frame(),
            panel: self.place.role,
            hub_only: kin.hub_only,
            hub_focusable,
            active: roving
                .filter(|_| focused_before)
                .map(|k| input::widget_id(self.instance, k)),
            armed: inst.controls.armed(ctx.input(|i| i.time)),
            hub_badge: self.core.hub.badge,
            hub_progress: self.core.hub.progress,
            list: inst.engine.list().is_some(),
            focus_only_hub: inst.engine.decor().kind == HubKind::FocusOnly,
        };
        let io = input::register(
            pui,
            lui,
            &inst.engine,
            &mut inst.input,
            self.instance,
            &opts,
            &mut |u, id, key, rect| describer.describe(u, id, key, rect),
        );
        let focused = keys::after_register(ctx, kin);
        inst.keys.note_focus(ctx.memory(|m| m.focused()));
        (io, focused)
    }
}

/// Центр лупы поля сот (R3, спайк С8): указатель в координатах слоя панели —
/// только пока egui наводит **наш** виджет клетки поля (сота, циклический
/// узел, свободный слот). Чип, хаб, список, перекрытие поля другим слоем
/// (`Area`, окно, popup — тогда egui не наводит ни одну соту) и выключенная
/// панель лупу не включают. Хит лупа не видит: регистрация уже прошла.
fn lens_pointer(
    ctx: &Context,
    pui: &Ui,
    opts: ViewOpts,
    live: bool,
    io: &input::Interactions,
) -> Option<egui::Pos2> {
    if opts.kind != ViewKind::HexField || !live {
        return None;
    }
    io.hovered_key()
        .filter(|k| matches!(k, TargetKey::Node(_) | TargetKey::Nav | TargetKey::Free(_)))?;
    let p = ctx.input(|i| i.pointer.hover_pos())?;
    let p = ctx
        .layer_transform_from_global(pui.layer_id())
        .map_or(p, |t| t * p);
    p.is_finite().then_some(p)
}

/// Кадр панели в квадрате `place.square`: движок, клавиатура и AccessKit,
/// ввод указателя, команды, рисование. Ничего не выделяет (это дело `show`).
///
/// Корень панели — дочерний `Ui` с ролью `place.role` (спека §7.8): узлы
/// регистрируются в нём и становятся его детьми в дереве AccessKit. Свой
/// виджет дочерний `Ui` регистрирует пустым (`min_rect` не растёт: только
/// `interact` и `painter`), так что попадание и сквозной ввод не меняются.
///
/// Порядок кадра: движок → сочетания, запросы AccessKit, клавиши (команды к
/// свежему кадру) → регистрация целей (клик, Enter/Space на хабе) → команды
/// указателя → roving к итоговому кадру → рисование.
pub(crate) fn panel<A: Clone>(
    core: &Core<'_>,
    opts: ViewOpts,
    ui: &mut Ui,
    instance: Id,
    place: &Place,
    radial: &Radial<'_, A>,
    state: &mut RadialState,
) -> (RadialOutput<A>, Extra) {
    let square = place.square;
    let ctx = ui.ctx().clone();
    // Запись экземпляра забирается из своего места `IdTypeMap` и в конце
    // кладётся обратно (без `remove_temp`/`insert_temp`: те упаковывали бы
    // `Instance` в новый `Box` каждый кадр). В месте на время кадра остаётся
    // пустая запись с номером прохода — для обнаружения двойников.
    let pass_nr = ctx.cumulative_pass_nr();
    let (mut inst, twin) = ctx.data_mut(|d| {
        let slot = d.get_temp_mut_or_default::<Instance>(instance);
        let twin = slot.pass == Some(pass_nr);
        let inst = std::mem::take(slot);
        slot.pass = Some(pass_nr);
        (inst, twin)
    });
    if cfg!(debug_assertions) && twin {
        panic!(
            "egui-radial: два экземпляра панели на один Id {instance:?} в одном проходе — \
             задайте разные Orbit::new(..)"
        );
    }
    inst.pass = Some(pass_nr);
    if place.reset {
        state.open = None;
        inst.keys.set_roving(None);
        inst.keys.note_focus(None);
    }

    let d = square.width();
    let class = geom::class_with_min(d, core.size.min(), inst.class);
    inst.class = Some(class);
    let base = core
        .style
        .clone()
        .unwrap_or_else(|| RadialStyle::from_visuals(ui.visuals()));
    let mut style = arrange::scaled_style(&base, d);
    // Скорость анимаций: делим времена (смысловые длительности — удержание,
    // окно AccessKit — живут не в стиле и не меняются).
    let speed = core
        .animation_speed
        .map_or(style.anim_speed, crate::style::sanitize_speed);
    style.anim_secs /= speed;
    style.stagger_ms /= speed;
    let params = Params {
        center: square.center(),
        diameter: d,
        style: &style,
        collapsed: state.collapsed,
        chip_bounds: place.chip_bounds,
        list_bounds: place.list_bounds,
        pan: state.pan,
        positions: &[],
        hub_class: class == Class::Hub,
    };
    let arr = arrangement(opts.kind);
    // Свободные слоты — у видов с позициями и `slots(true)` (R10).
    let fin = FrameInput::new(core.capacity, core.filter)
        .with_selection(core.selection)
        .with_class(class)
        .with_positions(arr.positions(&params), opts.slots)
        // Поле сот не сворачивается (R9).
        .with_collapsible(opts.kind != ViewKind::HexField);
    let p = Pass {
        ctx: &ctx,
        core,
        arr,
        place,
        instance,
        radial,
        params: &params,
        fin: &fin,
        class,
    };

    let mut out = RadialOutput::default();
    let mut extra = Extra::default();
    if place.interactive {
        // Колесо над списком прошлого кадра — прокрутка до раскладки этого.
        list::wheel(&ctx, &mut inst.engine, instance, radial, core.wheel_step);
    }
    let mut changed = inst
        .engine
        .run(arr, &params, radial, state, &fin, &[], &mut out.events);
    if place.reset {
        // Чипы прошлого показа не доигрываются.
        inst.engine.end_closing();
    }
    // В выключенном родительском `Ui` egui кликов виджетам не даёт: панель
    // рисуется приглушённо и команд не исполняет сама.
    let enabled = p.core.enabled && ui.is_enabled();
    let mut kin = KeyInput {
        hub: input::widget_id(instance, TargetKey::Hub),
        focus: place.focus,
        request_focus: place.request_focus,
        enabled,
        hub_only: p.hub_only(&inst.engine),
        shortcuts: core.shortcuts,
        // Открытый список закрывается Esc и без фокуса панели, если фокуса
        // нет ни у кого (как меню).
        escape_unfocused: place.escape_unfocused || inst.engine.list().is_some(),
        shift: arrange::pan_offset(&params),
    };

    let roving_before = inst.keys.roving();
    if place.interactive {
        let mut cmds = Vec::new();
        if inst.engine.list().is_some() && list::lost_focus(&ctx, kin.hub, inst.keys.last_focus()) {
            cmds.push(Command::CloseChips);
        }
        // Esc во время удержания — только отмена (до клавиш панели).
        controls::escape(&ctx, &mut inst.controls, &mut out.events);
        extra.escaped = p.keyboard(&mut inst, &kin, &mut cmds);
        changed |= p.run(&mut inst, state, &cmds, &mut out);
    }
    kin.hub_only = p.hub_only(&inst.engine);
    keys::fix_roving(&mut inst.keys, inst.engine.frame(), radial, kin.hub_only);
    if let Some(k) = inst.keys.roving().filter(|&k| Some(k) != roving_before) {
        // Клавиатура увела фокус на строку за краем списка — прокрутить к ней.
        let _ = inst.engine.scroll_list_to(k);
    }

    let mut pui = ui.new_child(
        UiBuilder::new()
            .id_salt(instance)
            .max_rect(square)
            .accessibility_role(place.role.role()),
    );
    let mut io = input::Interactions::default();
    let mut focused = false;
    if place.interactive {
        let backdrop = (core.backdrop && !kin.hub_only).then(|| {
            Rect::from_center_size(
                square.center(),
                Vec2::splat(2.0 * paint::backdrop_radius(&style, d)),
            )
        });
        let parent = inst
            .engine
            .frame()
            .open
            .map(|id| input::widget_id(instance, TargetKey::Node(id)));
        let lui = inst
            .engine
            .list()
            .filter(|_| !kin.hub_only)
            .map(|l| list::ui(&ctx, instance, l, parent));
        (io, focused) = p.pointer(&mut pui, lui.as_ref(), &mut inst, &kin, backdrop);
        // Нажатие «вне» — только то, что не досталось ни одному виджету панели
        // (поглощённое панелью миру не ушло и popup не закрывает).
        let (pressed, primary) = ctx.input(|i| {
            i.events
                .iter()
                .fold((false, false), |(any, prim), e| match e {
                    egui::Event::PointerButton {
                        pressed: true,
                        button,
                        ..
                    } => (true, prim || *button == egui::PointerButton::Primary),
                    _ => (any, prim),
                })
        });
        extra.pressed_outside = pressed && !io.press_hit;
        // Чипы закрываются нажатием основной кнопкой вне панели (спека §7.5;
        // тот же признак «не досталось ни одному виджету панели», что у
        // popup). Popup закрывается целиком — у него это его правило.
        if core.close_chips_on_click_outside
            && enabled
            && !place.hub_closes
            && primary
            && !io.press_hit
            && state.open.is_some()
        {
            io.cmds.push(Command::CloseChips);
        }
        if place.hub_closes && class != Class::Hub {
            // Хаб popup — «×»: закрыть, а не свернуть.
            let before = io.cmds.len();
            io.cmds
                .retain(|c| !matches!(c, Command::HubPress | Command::Activate(TargetKey::Hub)));
            extra.hub_pressed = io.cmds.len() != before;
        }
        let cin = ControlsInput {
            enabled,
            hub_only: kin.hub_only,
            focused,
            roving: inst.keys.roving(),
            pressed: inst.input.pressed_target(),
            wheel_step: core.wheel_step,
        };
        let hold_frame = controls::after_register(
            &ctx,
            &inst.engine,
            radial,
            &mut inst.controls,
            &cin,
            &mut io,
            &mut out.events,
        );
        if hold_frame {
            // Кадры — только пока идёт удержание (и один после его конца).
            ctx.request_repaint();
        }
        changed |= p.run(&mut inst, state, &io.cmds, &mut out);
        // Строка списка — в своём слое (его состояние — подложка списка).
        extra.hot_rect = io
            .hovered
            .filter(|&(k, _)| !list::is_row(&inst.engine, k))
            .map(|(_, r)| r)
            .or(backdrop.filter(|_| io.over_backdrop));
        extra.pressing_hub = inst.input.pressing_hub();
    } else {
        // Не интерактивна (закрывается): незавершённое нажатие забывается,
        // идущее удержание отменяется (`HoldCancelled`).
        inst.input = InputMemory::default();
        inst.controls.cancel(&mut out.events);
    }
    kin.hub_only = p.hub_only(&inst.engine);
    let roving_before = inst.keys.roving();
    keys::finish(&mut inst.keys, &inst.engine, radial, kin.hub_only, focused);
    if let Some(k) = inst.keys.roving().filter(|&k| Some(k) != roving_before) {
        let _ = inst.engine.scroll_list_to(k);
    }
    if changed {
        // Ровно один кадр: приложение до панели видело старое состояние.
        ctx.request_repaint();
    }

    // Список детей класса `Tiny` — в масштабе 1 (читается как меню при любом
    // диаметре панели), со временами анимаций панели.
    let list_style = inst.engine.list().map(|_| {
        let mut s = arrange::scaled_style(&base, arrange::BASE_DIAMETER);
        s.anim_secs = style.anim_secs;
        s.stagger_ms = style.stagger_ms;
        s
    });
    let list_painter = inst
        .engine
        .list()
        .filter(|_| !kin.hub_only)
        .map(|l| egui::Painter::new(ctx.clone(), list::layer(instance), l.card));
    let lens = lens_pointer(&ctx, &pui, opts, enabled && place.interactive, &io);
    let pin = PaintInput {
        instance,
        style: &style,
        list_style: list_style.as_ref(),
        square,
        class,
        view: opts.kind,
        labels: core.labels,
        selection: core.selection,
        enabled,
        animate: animation_on(core, &base),
        backdrop: core.backdrop,
        hub: &core.hub,
        hovered: io.hovered_key(),
        focus: focused.then(|| inst.keys.roving().unwrap_or(TargetKey::Hub)),
        expand: place.expand,
        hold: inst.controls.hold_progress(),
        lens,
        lens_on: opts.lens,
        parallax_on: opts.parallax,
        speed,
    };
    extra.expand = paint::paint(
        &pui,
        list_painter.as_ref(),
        &mut inst.engine,
        &mut inst.paint,
        radial,
        &pin,
    );
    if let Some(l) = inst.engine.list().filter(|_| list_painter.is_some()) {
        list::raise(&ctx, instance, l.card);
    }
    extra.hub_rect = inst.engine.decor().hub.bounds();

    out.first_match = inst.engine.frame().first_match;
    out.pointer_over = io.pointer_over();
    out.used_rect = square;
    out.class = class;
    out.focused = focused;
    out.instance = instance;
    let show = registry::Show::of(&ctx, core.memory_ttl);
    // Запись — на место, показ — в реестр окна, попутно уборка ушедших.
    ctx.data_mut(|d| registry::put_back(d, instance, inst, show));
    (out, extra)
}
