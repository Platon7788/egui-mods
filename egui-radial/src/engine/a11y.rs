//! Доступность (спека §7.8, `docs/RADIAL-SPIKE.md` §7.9 п.5).
//!
//! Узлы — **настоящие виджеты** слоя ввода (`engine::input`), а не голые
//! `accesskit_node_builder` (те подвешиваются к корню окна, К9): размещение
//! создаёт корень панели — дочерний `Ui` с ролью по размещению
//! ([`PanelRole`]), — узлы регистрируются в нём, чипы — во вложенной группе
//! под раскрытым узлом. Здесь — только описание узла по его виду
//! ([`Describer::describe`], зовётся тем же проходом сразу после `interact`) и
//! опрос запросов действий ([`poll`]).
//!
//! | Вид | Роль (в меню / вне меню) | Состояние | Действия |
//! |---|---|---|---|
//! | действие | `MenuItem` / `Button` | выбран | Click, Focus |
//! | действие с `checked` | `MenuItemRadio` / `RadioButton` | `toggled` | Click, Focus |
//! | переключатель | `MenuItemCheckBox` / `CheckBox` | `toggled` | Click, Focus |
//! | шаг | `SpinButton` | значение, min, max, step | Increment, Decrement, Focus |
//! | индикатор | `ProgressIndicator` | значение 0..=1 | Focus |
//! | с детьми | как вид | `expanded` | + Expand / Collapse |
//! | с удержанием | как вид | после первого `Click` — описание «подтвердите» | `Click` дважды за 3 с |
//! | циклический | `MenuItem` / `Button` | — | Click, Focus |
//! | свободный слот | `Button` «Свободный слот» | — | Click, Focus |
//! | хаб | `Button` | `expanded`, `active_descendant`, описание — статус (бейдж, прогресс) | Click (+ Focus) |
//! | хаб popup | `Button` «Закрыть» | `active_descendant` (без `expanded`) | Click (+ Focus) |
//! | невидимый хаб `HexField` (R9) | `Group` «Поле сот», описание — клавиши | `active_descendant` | Focus |
//!
//! «k из n» — `position_in_set` / `size_of_set` (кольцо — узлы и циклический
//! узел страницы, без свободных слотов; чипы — дети раскрытого). `Focus` к узлу egui игнорирует (узел не
//! `FOCUSABLE`): движок сам переводит roving и отдаёт фокус хабу; `Click`
//! приходит как `Response::clicked` того же виджета.
//!
//! Без AccessKit (`accesskit_node_builder` отвечает `None`) описание ничего не
//! делает и не выделяет; опрос — одна проверка событий кадра.

use egui::accesskit::{Action, Node, Rect as AkRect, Role, Toggled};
use egui::{Context, Event, Id, Rect, Ui};

use crate::model::{Badge, Focus, NodeKind, Radial};
use crate::paint::TEXT_FREE_SLOT;

use super::Engine;
use super::command::Command;
use super::controls;
use super::frame::{ChipKind, Frame, ItemKind, Target, TargetKey};
use super::input::widget_id;
use super::keys::KeyMemory;

/// Подписи без модели (локализация — позже, как у текстов рисования).
const TEXT_EXPAND: &str = "Развернуть";
const TEXT_COLLAPSE: &str = "Свернуть";
const TEXT_CLOSE: &str = "Закрыть";
const TEXT_MORE: &str = "Ещё";
const TEXT_BACK: &str = "К началу";
/// Описание узла с удержанием после первого AccessKit `Click`.
const TEXT_CONFIRM: &str = "Нажмите ещё раз для подтверждения";
/// Префикс числа бейджа в описании шага и хаба.
const TEXT_BADGE: &str = "Счётчик: ";
/// Бейджи-значки хаба в описании.
const TEXT_DOT: &str = "Есть новое";
const TEXT_WARNING: &str = "Предупреждение";
const TEXT_CRITICAL: &str = "Критично";
/// Префикс прогресса хаба в описании.
const TEXT_PROGRESS: &str = "Прогресс: ";
/// Имя невидимого хаба `HexField` (R9) — вход в поле сот.
pub(crate) const TEXT_FIELD: &str = "Поле сот";
/// Описание невидимого хаба `HexField`: клавиши поля (R11).
pub(crate) const TEXT_FIELD_KEYS: &str = "Стрелки — соседние соты, Home — центр, Enter — выбор";

/// Роль корня панели по размещению (спека §7.8): `show`/`show_in` —
/// навигация (U1, U2, U7), `show_popup` — меню (U3), `show_hud` — панель
/// инструментов (U4, U5, U8). Задаёт размещение.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanelRole {
    Navigation,
    Menu,
    Toolbar,
}

impl PanelRole {
    /// Роль AccessKit корня.
    #[must_use]
    pub(crate) fn role(self) -> Role {
        match self {
            Self::Navigation => Role::Navigation,
            Self::Menu => Role::Menu,
            Self::Toolbar => Role::Toolbar,
        }
    }
}

/// Описание целей кадра.
pub(crate) struct Describer<'r, 'a, A> {
    pub(crate) radial: &'r Radial<'a, A>,
    pub(crate) frame: &'r Frame,
    pub(crate) panel: PanelRole,
    /// Панель свёрнута до хаба (или класс `Hub`).
    pub(crate) hub_only: bool,
    /// Хаб фокусируемый (у него есть действие `Focus`).
    pub(crate) hub_focusable: bool,
    /// Виджет roving-цели, пока панель в фокусе (`active_descendant` хаба).
    pub(crate) active: Option<Id>,
    /// Узел с удержанием, взведённый первым AccessKit `Click` (описание —
    /// просьба подтвердить).
    pub(crate) armed: Option<TargetKey>,
    /// Статус хаба (`Orbit::hub`): бейдж и прогресс — описание хаба (у
    /// свёрнутой панели это всё, что видно, U5/U8).
    pub(crate) hub_badge: Option<Badge>,
    pub(crate) hub_progress: Option<f32>,
    /// Дети раскрытого узла — списком класса `Tiny` (роль `Menu`, пункты
    /// меню).
    pub(crate) list: bool,
    /// Хаб — невидимая остановка Tab (`HubKind::FocusOnly`, R9): роль
    /// `Group` без `Click`.
    pub(crate) focus_only_hub: bool,
}

/// Описание статуса хаба: «Счётчик: 3, Прогресс: 45 %»; `None` — статуса нет.
#[must_use]
pub(crate) fn hub_status(badge: Option<Badge>, progress: Option<f32>) -> Option<String> {
    let b = badge.map(|b| match b {
        Badge::Count(c) => format!("{TEXT_BADGE}{c}"),
        Badge::Dot => TEXT_DOT.to_owned(),
        Badge::Warning => TEXT_WARNING.to_owned(),
        Badge::Critical => TEXT_CRITICAL.to_owned(),
    });
    let p = progress
        .filter(|v| v.is_finite())
        .map(|v| format!("{TEXT_PROGRESS}{:.0} %", v.clamp(0.0, 1.0) * 100.0));
    match (b, p) {
        (Some(b), Some(p)) => Some(format!("{b}, {p}")),
        (b, p) => b.or(p),
    }
}

/// Имя чипа «ещё…» детей: «Ещё (стр. k из n)», `page` — с нуля (R-C4).
#[must_use]
pub(crate) fn kids_more_label(page: usize, pages: usize) -> String {
    format!("{TEXT_MORE} (стр. {} из {pages})", page + 1)
}

fn bounds(r: Rect) -> AkRect {
    AkRect {
        x0: r.min.x.into(),
        y0: r.min.y.into(),
        x1: r.max.x.into(),
        y1: r.max.y.into(),
    }
}

impl<A> Describer<'_, '_, A> {
    /// Описать цель `key` (виджет `id`, прямоугольник `rect`) в дереве
    /// AccessKit. Родитель уже задан `interact` (корень панели или группа
    /// чипов).
    pub(crate) fn describe(&self, ui: &Ui, id: Id, key: TargetKey, rect: Rect) {
        let _ = ui.ctx().accesskit_node_builder(id, |n| {
            n.set_bounds(bounds(rect));
            self.fill(n, key);
        });
    }

    fn fill(&self, n: &mut Node, key: TargetKey) {
        // Строки списка класса `Tiny` — пункты меню в любом размещении.
        let menu = self.panel == PanelRole::Menu
            || (self.list && matches!(key, TargetKey::Chip(_) | TargetKey::ChipMore));
        let frame = self.frame;
        let item_role = if menu { Role::MenuItem } else { Role::Button };
        if key == TargetKey::Hub && self.focus_only_hub {
            // Невидимый хаб — вход в поле: имя поля и подсказка клавиш.
            n.set_role(Role::Group);
            n.set_label(TEXT_FIELD);
            n.set_description(TEXT_FIELD_KEYS);
            if self.hub_focusable {
                n.add_action(Action::Focus);
            }
            if let Some(a) = self.active {
                n.set_active_descendant(a.accesskit_id());
            }
            return;
        }
        if key == TargetKey::Hub {
            n.set_role(Role::Button);
            if menu && !self.hub_only {
                // Хаб popup — «×»: закрывает меню, а не сворачивает.
                n.set_label(TEXT_CLOSE);
            } else {
                n.set_label(if self.hub_only {
                    TEXT_EXPAND
                } else {
                    TEXT_COLLAPSE
                });
                n.set_expanded(!self.hub_only);
            }
            n.add_action(Action::Click);
            if self.hub_focusable {
                n.add_action(Action::Focus);
            }
            if let Some(a) = self.active {
                n.set_active_descendant(a.accesskit_id());
            }
            if let Some(d) = hub_status(self.hub_badge, self.hub_progress) {
                n.set_description(d);
            }
            return;
        }
        let Some(t) = frame.resolve_key(key) else {
            return;
        };
        n.add_action(Action::Focus);
        match t {
            Target::Slot(i) => {
                if let Some(ItemKind::Free { .. }) = frame.items.get(i).map(|it| it.kind) {
                    n.set_role(Role::Button);
                    n.set_label(TEXT_FREE_SLOT);
                    n.add_action(Action::Click);
                    return;
                }
                // Свободные слоты — в конце кадра и в «k из n» не входят.
                let set = frame
                    .items
                    .iter()
                    .filter(|it| !matches!(it.kind, ItemKind::Free { .. }))
                    .count();
                n.set_position_in_set(i + 1);
                n.set_size_of_set(set);
            }
            Target::Chip(j) => {
                n.set_position_in_set(j + 1);
                n.set_size_of_set(frame.chips.len());
            }
            Target::Hub => {}
        }
        if let Target::Slot(i) = t
            && let Some(ItemKind::Nav { back_to_start, .. }) = frame.items.get(i).map(|it| it.kind)
        {
            n.set_role(item_role);
            n.set_label(if back_to_start { TEXT_BACK } else { TEXT_MORE });
            n.add_action(Action::Click);
            return;
        }
        if let Target::Chip(j) = t
            && let Some(ChipKind::More { page, pages }) = frame.chips.get(j).map(|c| c.kind)
        {
            // «Ещё…» детей (R-C4): «Ещё (стр. k из n)», нажатие листает.
            n.set_role(item_role);
            n.set_label(kids_more_label(page, pages));
            n.add_action(Action::Click);
            return;
        }
        let Some((d, r)) = frame.target_data(self.radial, t) else {
            return;
        };
        n.set_label(d.label());
        if !r.flags.enabled {
            n.set_disabled();
        }
        if self.armed == Some(key) {
            n.set_description(TEXT_CONFIRM);
        }
        let toggled = |n: &mut Node, on: bool| {
            n.set_toggled(if on { Toggled::True } else { Toggled::False });
        };
        match *d.kind() {
            NodeKind::Action(_) => {
                match d.checked() {
                    Some(on) => {
                        n.set_role(if menu {
                            Role::MenuItemRadio
                        } else {
                            Role::RadioButton
                        });
                        toggled(n, on);
                    }
                    None => n.set_role(item_role),
                }
                if r.flags.selected {
                    n.set_selected(true);
                }
                n.add_action(Action::Click);
            }
            NodeKind::Toggle { on } => {
                n.set_role(if menu {
                    Role::MenuItemCheckBox
                } else {
                    Role::CheckBox
                });
                toggled(n, on);
                n.add_action(Action::Click);
            }
            NodeKind::Stepper {
                value,
                min,
                max,
                step,
            } => {
                n.set_role(Role::SpinButton);
                if let Some(v) = value {
                    n.set_numeric_value(v.into());
                    n.set_value(controls::format_value(v, step));
                }
                n.set_min_numeric_value(min.into());
                n.set_max_numeric_value(max.into());
                n.set_numeric_value_step(step.into());
                n.add_action(Action::Increment);
                n.add_action(Action::Decrement);
            }
            NodeKind::Gauge { value } => {
                n.set_role(Role::ProgressIndicator);
                if let Some(v) = value {
                    n.set_numeric_value(v.into());
                }
                n.set_min_numeric_value(0.0);
                n.set_max_numeric_value(1.0);
            }
            NodeKind::Container => {
                n.set_role(item_role);
                n.add_action(Action::Click);
            }
        }
        if let Some(Badge::Count(c)) = d.badge() {
            // Полное число бейджа (на экране — «99+»): значением, а у шага,
            // чьё значение — число шага, — описанием (если не занято).
            if matches!(d.kind(), NodeKind::Stepper { .. }) {
                if self.armed != Some(key) {
                    n.set_description(format!("{TEXT_BADGE}{c}"));
                }
            } else {
                n.set_value(c.to_string());
            }
        }
        if r.flags.has_children {
            n.set_expanded(r.flags.open);
            n.add_action(if r.flags.open {
                Action::Collapse
            } else {
                Action::Expand
            });
        }
    }
}

/// Запросы AccessKit к целям кадра (кроме `Click` — он приходит кликом
/// виджета): `Focus` — roving на цель и фокус хабу (кроме `Focus::Off`);
/// `Expand`/`Collapse` — раскрыть/закрыть чипы; `Increment`/`Decrement` — шаг
/// (событие `Stepped` даёт команда шага). Кадр без запросов — одна проверка.
pub(crate) fn poll(
    ctx: &Context,
    engine: &Engine,
    instance: Id,
    hub: Id,
    focus: Focus,
    mem: &mut KeyMemory,
    cmds: &mut Vec<Command>,
) {
    let any = ctx.input(|i| {
        i.events
            .iter()
            .any(|e| matches!(e, Event::AccessKitActionRequest(_)))
    });
    if !any {
        return;
    }
    let frame = engine.frame();
    let slots = (0..frame.items.len()).map(Target::Slot);
    let chips = (0..frame.chips.len()).map(Target::Chip);
    for key in slots.chain(chips).filter_map(|t| t.key(frame)) {
        let id = widget_id(instance, key);
        let count = |a: Action| ctx.input(|i| i.num_accesskit_action_requests(id, a));
        if count(Action::Focus) > 0 {
            mem.set_roving(Some(key));
            if focus != Focus::Off {
                ctx.memory_mut(|m| m.request_focus(hub));
            }
        }
        if let TargetKey::Node(nid) = key {
            if count(Action::Expand) > 0 {
                cmds.push(Command::Expand(key));
            }
            if count(Action::Collapse) > 0 && frame.open == Some(nid) {
                cmds.push(Command::CloseChips);
            }
        }
        let delta = count(Action::Increment) as i32 - count(Action::Decrement) as i32;
        if delta != 0 {
            cmds.push(Command::Step { target: key, delta });
        }
    }
}
