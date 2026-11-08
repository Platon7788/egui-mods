//! Команды движка: чистое применение к `RadialState` с событиями.
//!
//! Слой ввода (мышь, клавиатура, AccessKit, удержание) переводит жест в
//! [`Command`] с **устойчивым ключом** цели ([`TargetKey`]) и передаёт его в
//! `Engine::run`, который применяет команды по одной и пересобирает кадр после
//! каждой, изменившей состояние. Напрямую [`apply`] зовут только движок и тесты.

use egui_mods_core::sanitize::finite_or;

use crate::geom::Class;
use crate::model::{NodeData, NodeKind, Radial, RadialId, Selection};
use crate::state::RadialState;

use super::events::RadialEvent;
use super::frame::{Frame, FrameInput, ItemKind, Target, TargetKey};

/// Команда движка.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Command {
    /// Выбрать цель (клик, Enter/Space, AccessKit `Click`, конец удержания).
    /// `Activate(TargetKey::Hub)` — то же, что [`Command::HubPress`];
    /// `Activate(TargetKey::Free(k))` — `RadialEvent::SlotRequested(k)`.
    Activate(TargetKey),
    /// Шаг значения на `delta` шагов (←/→, колесо при `wheel_step`, AccessKit
    /// Increment/Decrement).
    Step { target: TargetKey, delta: i32 },
    /// Раскрыть узел с детьми без выбора (AccessKit `Expand`); уже раскрытый
    /// не трогается.
    Expand(TargetKey),
    /// Сочетание клавиш узла или ребёнка `id`: цель в кадре (на странице, панель
    /// не свёрнута, класс не `Hub`) — как [`Command::Activate`]; иначе — прямое действие по
    /// модели без раскрытия (действие — `Action` и выбор, переключатель —
    /// `Toggled`, прочее — ничего).
    Shortcut(RadialId),
    /// Закрыть чипы (Esc, клик вне, AccessKit `Collapse`).
    CloseChips,
    /// Следующая страница по циклу (только тесты движка: клавиатурной
    /// команды страниц нет, страницы листает циклический узел).
    #[cfg(test)]
    NextPage,
    /// Свернуть/развернуть панель (только тесты движка: в работе
    /// сворачивание идёт через [`Command::HubPress`]).
    #[cfg(test)]
    ToggleCollapse,
    /// Нажатие хаба: в классе `Hub` — `HubClicked` (что показать, решает
    /// приложение), иначе — свернуть/развернуть.
    HubPress,
}

/// Снимок полей состояния, которые меняют команды и приведение кадра.
pub(crate) type Snapshot = (Option<u64>, Option<u64>, usize, bool);

/// Снимок для сравнения «изменилось ли состояние» без клонирования.
#[must_use]
pub(crate) fn snapshot(s: &RadialState) -> Snapshot {
    (s.selected, s.open, s.page, s.collapsed)
}

/// Применить команду к кадру `frame` (он должен быть свежим: ключ разрешается
/// в его индексах; ключа нет — команда пропадает). Возвращает `true`, если
/// изменилось состояние или появились события. Выключенные цели поглощают
/// команду без действия.
///
/// Выбор (спека §5.3, §7.5): в `selected` попадают только действия (узлы и
/// чипы) и только при `Selection::Persistent`; `Selected` — при смене выбора
/// (`Persistent`) или при каждом выборе (`Momentary`); `Selection::None` не
/// пишет и не шлёт. Контейнер только раскрывает; действие с детьми шлёт
/// `Action` и переключает раскрытие; переключатель/шаг/индикатор не выбираются
/// никогда (у них с детьми нажатие только раскрывает). Нажатие на шаг ничего
/// не делает: значение меняют только [`Command::Step`].
pub(crate) fn apply<A: Clone>(
    cmd: Command,
    radial: &Radial<'_, A>,
    frame: &Frame,
    state: &mut RadialState,
    input: &FrameInput<'_>,
    events: &mut Vec<RadialEvent<A>>,
) -> bool {
    let before = snapshot(state);
    let n0 = events.len();
    match cmd {
        Command::Activate(TargetKey::Hub) | Command::HubPress => hub_press(state, input, events),
        // Свободный слот — только просьба приложению (R10): состояние не
        // меняется; ключа нет в кадре (слот заняли) — ничего.
        Command::Activate(key @ TargetKey::Free(pos)) => {
            if frame.resolve_key(key).is_some() {
                events.push(RadialEvent::SlotRequested(usize::from(pos)));
            }
        }
        Command::Activate(key) => {
            if let Some(t) = frame.resolve_key(key) {
                activate(t, radial, frame, state, input, events);
            }
        }
        Command::Step { target, delta } => {
            if let Some(t) = frame.resolve_key(target)
                && let Some((d, r)) = frame.target_data(radial, t)
                && r.flags.enabled
            {
                step(d, r.id, delta, events);
            }
        }
        Command::Expand(key) => {
            if let Some(t @ Target::Slot(_)) = frame.resolve_key(key)
                && let Some((_, r)) = frame.target_data(radial, t)
                && r.flags.enabled
                && r.flags.has_children
                && input.open_override.is_none()
                && state.open != Some(r.id.value())
            {
                state.open = Some(r.id.value());
                events.push(RadialEvent::Opened(r.id));
            }
        }
        Command::Shortcut(id) => {
            let hub_only = frame.collapsed || input.class == Class::Hub;
            shortcut(id, radial, frame, hub_only, state, input, events);
        }
        Command::CloseChips => {
            // Горячий сектор колеса — не состояние (R-W6).
            if input.open_override.is_none() {
                state.open = None;
            }
        }
        #[cfg(test)]
        Command::NextPage => {
            if frame.pages.has_nav() {
                go_page(frame.pages.next(state.page), state, events);
            }
        }
        #[cfg(test)]
        Command::ToggleCollapse => toggle_collapse(state, events),
    }
    events.len() != n0 || snapshot(state) != before
}

fn hub_press<A>(state: &mut RadialState, input: &FrameInput<'_>, events: &mut Vec<RadialEvent<A>>) {
    if input.class == Class::Hub {
        events.push(RadialEvent::HubClicked);
    } else {
        toggle_collapse(state, events);
    }
}

fn toggle_collapse<A>(state: &mut RadialState, events: &mut Vec<RadialEvent<A>>) {
    state.collapsed = !state.collapsed;
    if state.collapsed {
        state.open = None;
    }
    events.push(RadialEvent::Collapsed(state.collapsed));
}

fn go_page<A>(page: usize, state: &mut RadialState, events: &mut Vec<RadialEvent<A>>) {
    state.page = page;
    state.open = None;
    events.push(RadialEvent::PageChanged(page));
}

fn activate<A: Clone>(
    t: Target,
    radial: &Radial<'_, A>,
    frame: &Frame,
    state: &mut RadialState,
    input: &FrameInput<'_>,
    events: &mut Vec<RadialEvent<A>>,
) {
    let selection = input.selection;
    if let Target::Slot(i) = t
        && let Some(ItemKind::Nav { target, .. }) = frame.items.get(i).map(|it| it.kind)
    {
        go_page(target, state, events);
        return;
    }
    let Some((d, r)) = frame.target_data(radial, t) else {
        return;
    };
    if !r.flags.enabled {
        return;
    }
    let id = r.id;
    // С детьми управляющий узел — контейнер; раскрытие в состояние пишется,
    // если оно не ведётся горячим сектором (колесо, R-W6: без `Opened`).
    let container = !r.chip && r.flags.has_children;
    let opens = container && input.open_override.is_none();
    match d.kind() {
        NodeKind::Action(a) => {
            events.push(RadialEvent::Action(a.clone()));
            select(id, state, selection, events);
        }
        // С детьми управляющий узел ведёт себя как контейнер.
        _ if container => {}
        NodeKind::Toggle { on } => events.push(RadialEvent::Toggled { id, on: !on }),
        _ => {}
    }
    if opens {
        if state.open == Some(id.value()) {
            state.open = None;
        } else {
            state.open = Some(id.value());
            events.push(RadialEvent::Opened(id));
        }
    }
}

/// Сочетание клавиш (см. [`Command::Shortcut`]).
fn shortcut<A: Clone>(
    id: RadialId,
    radial: &Radial<'_, A>,
    frame: &Frame,
    hub_only: bool,
    state: &mut RadialState,
    input: &FrameInput<'_>,
    events: &mut Vec<RadialEvent<A>>,
) {
    let selection = input.selection;
    // Свёрнутая панель и класс `Hub` рисуют только хаб: раскрывать чипы
    // нельзя — действие напрямую по модели.
    if !hub_only {
        let in_frame = frame
            .resolve_key(TargetKey::Node(id))
            .or_else(|| frame.resolve_key(TargetKey::Chip(id)));
        if let Some(t) = in_frame {
            activate(t, radial, frame, state, input, events);
            return;
        }
    }
    if !radial.is_visible(id) || !radial.is_enabled(id) {
        return;
    }
    let Some(v) = radial.find(id) else {
        return;
    };
    match v.data.kind() {
        NodeKind::Action(a) => {
            events.push(RadialEvent::Action(a.clone()));
            select(id, state, selection, events);
        }
        NodeKind::Toggle { on } => events.push(RadialEvent::Toggled { id, on: !on }),
        _ => {}
    }
}

fn select<A>(
    id: RadialId,
    state: &mut RadialState,
    selection: Selection,
    events: &mut Vec<RadialEvent<A>>,
) {
    match selection {
        Selection::Persistent => {
            if state.selected != Some(id.value()) {
                state.select(id);
                events.push(RadialEvent::Selected(id));
            }
        }
        Selection::Momentary => events.push(RadialEvent::Selected(id)),
        _ => {}
    }
}

/// Шаг значения: от текущего (неизвестное — от `min`), зажат в диапазон;
/// без изменения — без события.
fn step<A>(d: &NodeData<'_, A>, id: RadialId, delta: i32, events: &mut Vec<RadialEvent<A>>) {
    let NodeKind::Stepper {
        value,
        min,
        max,
        step,
    } = *d.kind()
    else {
        return;
    };
    let base = value.unwrap_or(min);
    let next = finite_or(base + delta as f32 * step, base).clamp(min, max);
    if value != Some(next) {
        events.push(RadialEvent::Stepped { id, value: next });
    }
}
