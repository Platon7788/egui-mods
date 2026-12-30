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
use egui::{Context, Event, Id, KeyboardShortcut, Rect, Ui};
use egui_mods_core::shortcut::format_shortcut;

use crate::model::{Badge, Focus, NodeKind, Radial};
use crate::texts::{RadialTexts, Shown};

use super::Engine;
use super::command::Command;
use super::frame::{ChipKind, Frame, ItemKind, Target, TargetKey};
use super::input::widget_id;
use super::keys::KeyMemory;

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
    pub(crate) texts: &'r RadialTexts,
    /// Сочетания узлов включены (`Orbit::shortcuts`).
    pub(crate) shortcuts: bool,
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
pub(crate) fn hub_status(
    t: &RadialTexts,
    badge: Option<Badge>,
    progress: Option<f32>,
) -> Option<String> {
    join([
        badge.map(|b| t.badge(b)),
        progress.and_then(|v| t.progress(v)),
    ])
}

/// Непустые части описания через запятую.
fn join<const N: usize>(parts: [Option<String>; N]) -> Option<String> {
    let s = parts
        .into_iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .reduce(|a, b| a + ", " + &b)?;
    Some(s)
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
        let ctx = ui.ctx();
        let shortcut = ctx.accesskit_node_builder(id, |n| {
            n.set_bounds(bounds(rect));
            self.fill(n, key)
        });
        if let Some(Some(sc)) = shortcut {
            // Подпись сочетания читает `Context`: внутри замыкания он занят.
            let s = format_shortcut(ctx, &sc);
            ctx.accesskit_node_builder(id, |n| n.set_keyboard_shortcut(s));
        }
    }

    /// Заполнить узел; возвращает сочетание, которое осталось подписать.
    fn fill(&self, n: &mut Node, key: TargetKey) -> Option<KeyboardShortcut> {
        let t = self.texts;
        // Строки списка класса `Tiny` — пункты меню в любом размещении.
        let menu = self.panel == PanelRole::Menu
            || (self.list && matches!(key, TargetKey::Chip(_) | TargetKey::ChipMore));
        let frame = self.frame;
        let item_role = if menu { Role::MenuItem } else { Role::Button };
        if key == TargetKey::Hub && self.focus_only_hub {
            // Невидимый хаб — вход в поле: имя поля и подсказка клавиш.
            n.set_role(Role::Group);
            n.set_label(&*t.field);
            n.set_description(&*t.field_keys);
            if self.hub_focusable {
                n.add_action(Action::Focus);
            }
            if let Some(a) = self.active {
                n.set_active_descendant(a.accesskit_id());
            }
            return None;
        }
        if key == TargetKey::Hub {
            n.set_role(Role::Button);
            if menu && !self.hub_only {
                // Хаб popup — «×»: закрывает меню, а не сворачивает.
                n.set_label(&*t.close);
            } else {
                n.set_label(if self.hub_only {
                    &*t.expand
                } else {
                    &*t.collapse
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
            if let Some(d) = hub_status(t, self.hub_badge, self.hub_progress) {
                n.set_description(d);
            }
            return None;
        }
        let target = frame.resolve_key(key)?;
        n.add_action(Action::Focus);
        match target {
            Target::Slot(i) => {
                if let Some(ItemKind::Free { .. }) = frame.items.get(i).map(|it| it.kind) {
                    n.set_role(Role::Button);
                    n.set_label(&*t.free_slot);
                    n.add_action(Action::Click);
                    return None;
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
        if let Target::Slot(i) = target
            && let Some(ItemKind::Nav { back_to_start, .. }) = frame.items.get(i).map(|it| it.kind)
        {
            n.set_role(item_role);
            n.set_label(t.nav(back_to_start));
            n.add_action(Action::Click);
            return None;
        }
        if let Target::Chip(j) = target
            && let Some(ChipKind::More { page, pages }) = frame.chips.get(j).map(|c| c.kind)
        {
            // «Ещё…» детей (R-C4): «Ещё (стр. k из n)», нажатие листает.
            n.set_role(item_role);
            n.set_label(t.kids_more_name(page, pages));
            n.add_action(Action::Click);
            return None;
        }
        let (d, r) = frame.target_data(self.radial, target)?;
        n.set_label(d.label());
        if !r.flags.enabled {
            n.set_disabled();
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
                    n.set_value(Shown::step(d.value_text(), Some(v), step).to_string());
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
                    if let Some(s) = d.value_text() {
                        n.set_value(s);
                    }
                }
                n.set_min_numeric_value(0.0);
                n.set_max_numeric_value(1.0);
            }
            NodeKind::Container => {
                n.set_role(item_role);
                n.add_action(Action::Click);
            }
        }
        // Полное число бейджа (на экране — «99+»): значением, а если
        // значение уже своё (шаг, текст индикатора) — описанием, как и
        // бейджи без числа: на экране их различает только цвет.
        let own_value = matches!(d.kind(), NodeKind::Stepper { .. })
            || (matches!(d.kind(), NodeKind::Gauge { .. }) && d.value_text().is_some());
        let badge = match d.badge() {
            Some(Badge::Count(c)) if !own_value => {
                n.set_value(c.to_string());
                None
            }
            b => b.map(|b| t.badge(b)),
        };
        let description = if self.armed == Some(key) {
            Some(t.confirm.to_string())
        } else {
            join([
                d.hint().map(str::to_owned),
                badge,
                d.progress()
                    .filter(|_| !matches!(d.kind(), NodeKind::Gauge { .. }))
                    .and_then(|v| t.progress(v)),
                d.hold_to_confirm().map(|_| t.hold.to_string()),
            ])
        };
        if let Some(s) = description {
            n.set_description(s);
        }
        if r.flags.has_children {
            n.set_expanded(r.flags.open);
            n.add_action(if r.flags.open {
                Action::Collapse
            } else {
                Action::Expand
            });
        }
        d.working_shortcut().filter(|_| self.shortcuts)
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
