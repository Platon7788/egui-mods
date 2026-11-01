//! Команды движка: чистое применение к `RadialState` с событиями.
//!
//! Слой ввода (мышь, клавиатура, AccessKit, удержание) переводит жест в
//! [`Command`] и зовёт [`apply`]; сама логика выбора здесь и проверяется без
//! `Ui`. После команды, меняющей страницу/раскрытие, кадр устарел: его
//! пересобирают ([`super::frame::Frame::build`]) до рисования либо на
//! следующем кадре с `request_repaint`.

use egui_mods_core::sanitize::finite_or;

use crate::model::{NodeData, NodeKind, Radial, RadialId, Selection};
use crate::state::RadialState;

use super::events::RadialEvent;
use super::frame::{Frame, ItemKind, Target};

/// Команда движка.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Command {
    /// Выбрать цель (клик, Enter/Space, AccessKit `Click`, конец удержания).
    Activate(Target),
    /// Шаг значения на `delta` шагов (←/→, колесо, Increment/Decrement).
    Step { target: Target, delta: i32 },
    /// Закрыть чипы (Esc, клик вне).
    CloseChips,
    /// Следующая страница по циклу.
    NextPage,
    /// Свернуть/развернуть панель (хаб).
    ToggleCollapse,
}

/// Применить команду. Возвращает `true`, если изменилось состояние или
/// появились события. Выключенные цели поглощают команду без действия.
///
/// Выбор (спека §5.3, §7.5): в `selected` попадают только действия (узлы и
/// чипы) и только при `Selection::Persistent`; `Selected` — при смене выбора
/// (`Persistent`) или при каждом выборе (`Momentary`); `Selection::None` не
/// пишет и не шлёт. Контейнер только раскрывает; действие с детьми шлёт
/// `Action` и переключает раскрытие; переключатель/шаг/индикатор не выбираются
/// никогда (у них с детьми нажатие только раскрывает).
pub(crate) fn apply<A: Clone>(
    cmd: Command,
    radial: &Radial<'_, A>,
    frame: &Frame,
    state: &mut RadialState,
    selection: Selection,
    events: &mut Vec<RadialEvent<A>>,
) -> bool {
    let before = state.clone();
    let n0 = events.len();
    match cmd {
        Command::Activate(t) => activate(t, radial, frame, state, selection, events),
        Command::Step { target, delta } => {
            if let Some((d, it)) = frame.target_data(radial, target)
                && it.flags.enabled
                && let Some(id) = it.id
            {
                step(d, id, delta, events);
            }
        }
        Command::CloseChips => state.open = None,
        Command::NextPage => {
            if frame.pages.has_nav() {
                go_page(frame.pages.next(state.page), state, events);
            }
        }
        Command::ToggleCollapse => {
            state.collapsed = !state.collapsed;
            if state.collapsed {
                state.open = None;
            }
            events.push(RadialEvent::Collapsed(state.collapsed));
        }
    }
    events.len() != n0 || *state != before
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
    selection: Selection,
    events: &mut Vec<RadialEvent<A>>,
) {
    if let Target::Slot(i) = t
        && let Some(ItemKind::Nav { target, .. }) = frame.items.get(i).map(|it| it.kind)
    {
        go_page(target, state, events);
        return;
    }
    let Some((d, it)) = frame.target_data(radial, t) else {
        return;
    };
    let Some(id) = it.id else { return };
    if !it.flags.enabled {
        return;
    }
    let opens = matches!(t, Target::Slot(_)) && it.flags.has_children;
    match d.kind() {
        NodeKind::Action(a) => {
            events.push(RadialEvent::Action(a.clone()));
            select(id, state, selection, events);
        }
        // С детьми управляющий узел ведёт себя как контейнер.
        _ if opens => {}
        NodeKind::Toggle { on } => events.push(RadialEvent::Toggled { id, on: !on }),
        NodeKind::Stepper { .. } => step(d, id, 1, events),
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
