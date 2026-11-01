//! Ввод указателя (спека §7.9, `docs/RADIAL-SPIKE.md`): узлы-виджеты,
//! фильтр точных форм, закрепление нажатия, поглощение нарисованного.
//!
//! - Каждая видимая цель (места кольца, чипы, хаб, циклический узел)
//!   регистрируется **каждый кадр** отдельным виджетом
//!   `ui.interact(ограничивающий прямоугольник, Id, CLICK | DRAG)`: egui решает
//!   попадание по прямоугольникам прошлого прохода, и регистрация «только под
//!   курсором» теряет тап и быстрый клик (К4).
//! - Чувство — `Sense::CLICK | Sense::DRAG` **без** `FOCUSABLE` (поправка П1):
//!   узлы не Tab-остановки и не включают `wants_keyboard_input`. Хаб при
//!   `Focus::Tab` — `Sense::click() | Sense::DRAG` (единственная остановка Tab).
//! - Фильтр: клик засчитывается цели `resolve(точка нажатия)` по точным
//!   формам; угол ограничивающего квадрата круга (`resolve` — ничего)
//!   поглощает нажатие без действия. Какой из наших виджетов egui назвал
//!   кликнутым, не важно (квадраты соседей могут перекрываться углами) —
//!   цель определяет только `resolve`.
//! - Закрепление: виджет, получивший нажатие, регистрируется до отпускания,
//!   даже если цель ушла со страницы или из раскладки (иначе egui теряет
//!   клик, interaction.rs:119–124). Отпускание на соседе egui кликом не
//!   считает (сдвиг больше `max_click_dist`) — это отмена.
//! - Поглощение: всё нарисованное непрозрачное (индикатор, выключенный узел,
//!   хаб) — включённый виджет; результат без действия просто игнорируется.
//!   `Ui::disable` не используется (П4): отключённость — только цвет и отказ
//!   движка от команды.

use egui::{Id, PointerButton, Pos2, Rect, Sense, Ui};

use crate::geom::Shape;
use crate::model::Focus;

use super::Engine;
use super::command::Command;
use super::frame::{Target, TargetKey};

/// Чувство узла, чипа, хаба без Tab и всего поглощающего (П1).
#[must_use]
pub(crate) fn node_sense() -> Sense {
    Sense::CLICK | Sense::DRAG
}

/// Чувство хаба: при `Focus::Tab` он — единственная остановка Tab.
#[must_use]
pub(crate) fn hub_sense(focus: Focus) -> Sense {
    match focus {
        Focus::Tab => Sense::click() | Sense::DRAG,
        _ => node_sense(),
    }
}

/// `Id` виджета цели внутри экземпляра `instance`. Узлы и чипы — по
/// [`crate::RadialId::egui_id`] (id уникальны на панель), циклический узел и
/// хаб — свои соли.
#[must_use]
pub(crate) fn widget_id(instance: Id, key: TargetKey) -> Id {
    match key {
        TargetKey::Node(id) | TargetKey::Chip(id) => id.egui_id(instance),
        TargetKey::Nav => instance.with("egui-radial.nav"),
        TargetKey::Hub => instance.with("egui-radial.hub"),
    }
}

/// Закреплённое нажатие: виджет, его прямоугольник и цель `resolve` в точке
/// нажатия (`None` — угол квадрата: поглощено без действия).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Press {
    widget: Id,
    rect: Rect,
    target: Option<TargetKey>,
}

/// Ввод экземпляра между кадрами.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct InputMemory {
    press: Option<Press>,
}

/// Что регистрировать в этом кадре.
#[derive(Clone, Copy, Debug)]
pub(crate) struct InputOptions {
    /// Только хаб (свёрнутая панель или класс `Hub`).
    pub(crate) hub_only: bool,
    /// Панель включена (иначе всё поглощается без команд).
    pub(crate) enabled: bool,
    pub(crate) focus: Focus,
}

/// Итог ввода кадра.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Interactions {
    /// Команды для `Engine::run` (в простое пуст и памяти не выделяет).
    pub(crate) cmds: Vec<Command>,
    /// Цель под указателем (по точной форме и итогу хит-теста egui).
    pub(crate) hovered: Option<TargetKey>,
}

impl Interactions {
    /// Указатель над целью панели (`RadialOutput::pointer_over`).
    #[must_use]
    pub(crate) fn pointer_over(&self) -> bool {
        self.hovered.is_some()
    }
}

/// Состояние обхода целей кадра.
struct Pass {
    instance: Id,
    hover: Option<TargetKey>,
    held: bool,
    pinned_seen: bool,
    out: Interactions,
}

/// Зарегистрировать цели последнего `Engine::run` и перевести ввод egui в
/// команды. Прямоугольники — ограничивающие формы раскладки этого кадра.
pub(crate) fn register(
    ui: &mut Ui,
    engine: &Engine,
    mem: &mut InputMemory,
    instance: Id,
    opts: &InputOptions,
) -> Interactions {
    let hover = ui
        .input(|i| i.pointer.hover_pos())
        .and_then(|p| engine.resolve(p))
        .filter(|&k| !opts.hub_only || k == TargetKey::Hub);
    let mut pass = Pass {
        instance,
        hover,
        held: false,
        pinned_seen: false,
        out: Interactions::default(),
    };

    let hub = engine.decor().hub;
    target(ui, engine, mem, opts, &mut pass, TargetKey::Hub, hub);
    if !opts.hub_only {
        let frame = engine.frame();
        for (i, slot) in engine.slots().iter().enumerate() {
            if let Some(key) = Target::Slot(i).key(frame) {
                target(ui, engine, mem, opts, &mut pass, key, slot.shape);
            }
        }
        for (j, &shape) in engine.chip_shapes().iter().enumerate() {
            if let Some(key) = Target::Chip(j).key(frame) {
                target(ui, engine, mem, opts, &mut pass, key, shape);
            }
        }
    }

    // Закреплённый виджет, чьей цели в кадре нет: держим его до отпускания,
    // результат — без действия (ключа нет в свежем кадре).
    if let Some(p) = mem.press
        && !pass.pinned_seen
    {
        let r = ui.interact(p.rect, p.widget, node_sense());
        pass.held |= r.is_pointer_button_down_on() || r.dragged();
    }
    if !pass.held {
        mem.press = None;
    }
    pass.out
}

/// Одна цель: регистрация, закрепление нажатия, фильтр клика.
fn target(
    ui: &mut Ui,
    engine: &Engine,
    mem: &mut InputMemory,
    opts: &InputOptions,
    pass: &mut Pass,
    key: TargetKey,
    shape: Shape,
) {
    let id = widget_id(pass.instance, key);
    let rect = shape.bounds();
    let sense = if key == TargetKey::Hub {
        hub_sense(opts.focus)
    } else {
        node_sense()
    };
    let r = ui.interact(rect, id, sense);
    if mem.press.is_some_and(|p| p.widget == id) {
        pass.pinned_seen = true;
    }
    if r.contains_pointer() && pass.hover == Some(key) {
        pass.out.hovered = Some(key);
    }

    let down = r.is_pointer_button_down_on() || r.dragged();
    pass.held |= down;
    if down && mem.press.is_none() {
        let origin = ui.input(|i| i.pointer.press_origin());
        mem.press = Some(Press {
            widget: id,
            rect,
            target: resolve_at(engine, opts, origin),
        });
    }

    let fired = if r.clicked_by(PointerButton::Primary) {
        // Нажатие и отпускание в одном кадре (тап): нажатие не успели
        // закрепить — берём точку клика (она в пределах `max_click_dist`).
        match mem.press.take() {
            Some(p) => p.target,
            None => resolve_at(engine, opts, r.interact_pointer_pos()),
        }
    } else if r.clicked() {
        // AccessKit `Click` или Enter/Space на хабе в фокусе — без точки.
        Some(key)
    } else {
        None
    };
    if let Some(t) = fired
        && opts.enabled
    {
        pass.out.cmds.push(match t {
            TargetKey::Hub => Command::HubPress,
            t => Command::Activate(t),
        });
    }
}

/// Цель по точной форме в точке `p` с учётом «только хаб».
fn resolve_at(engine: &Engine, opts: &InputOptions, p: Option<Pos2>) -> Option<TargetKey> {
    p.and_then(|p| engine.resolve(p))
        .filter(|&k| !opts.hub_only || k == TargetKey::Hub)
}
