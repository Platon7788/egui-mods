//! Общие части видов `Sidebar` и `Rail`: рисование строки (`row`),
//! подсказка рейки (`tip`), обход модели по id (`lookup`), сочетания клавиш
//! пунктов (`shortcut`), клавиши навигации и выбор узла.

pub(crate) mod lookup;
pub(crate) mod row;
pub(crate) mod shortcut;
pub(crate) mod tip;

use egui::{Context, Event, FocusDirection, Key};

use crate::keys::NavKey;
use crate::model::{NavId, NodeRef};
use crate::state::NavState;

use lookup::Lookup;

/// Высота полосы над закреплённой группой (линия-разделитель посередине).
pub(crate) const PINNED_GAP: f32 = 5.0;

/// Ключ вида в `NavState` (режим, ширина, раздел): `id_salt` в форме
/// `Debug`, у строки без кавычек (`"main"` → `main`).
pub(crate) fn view_key(id_salt: &impl std::fmt::Debug) -> String {
    let debug = format!("{id_salt:?}");
    debug
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .map_or_else(|| debug.clone(), str::to_owned)
}

/// Выбрать узел и вернуть его действие (выключенный и без действия — нет,
/// состояние не меняется).
pub(crate) fn activate<A: Clone>(
    lookup: &Lookup<'_, A>,
    state: &mut NavState,
    id: &NavId,
) -> Option<A> {
    let node = lookup.get(id)?;
    let (enabled, action) = match node.node {
        NodeRef::Item(i) => (i.enabled, i.action.as_ref()),
        NodeRef::Group(g) => (true, g.action.as_ref()),
    };
    let action = action.filter(|_| enabled)?;
    state.select(id);
    Some(action.clone())
}

/// Забрать из ввода кадра клавиши навигации без модификаторов (с
/// автоповтором), по порядку. Если среди них стрелка — сбросить
/// направление перехода фокуса, которое egui уже выставил в начале кадра.
///
/// Свои клавиши съедаются: иначе Enter/Space дали бы ещё и штатный «клик с
/// клавиатуры» (`FAKE_PRIMARY_CLICKED`) — двойное срабатывание, а стрелки —
/// пространственный переход фокуса egui.
pub(crate) fn take_keys(ctx: &Context) -> Vec<NavKey> {
    let mut keys = Vec::new();
    let mut arrow = false;
    ctx.input_mut(|i| {
        i.events.retain(|e| {
            let Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = e
            else {
                return true;
            };
            if !modifiers.is_none() {
                return true;
            }
            let k = match key {
                Key::ArrowUp => NavKey::Up,
                Key::ArrowDown => NavKey::Down,
                Key::ArrowLeft => NavKey::Left,
                Key::ArrowRight => NavKey::Right,
                Key::Home => NavKey::Home,
                Key::End => NavKey::End,
                Key::Enter | Key::Space => NavKey::Enter,
                _ => return true,
            };
            arrow |= matches!(k, NavKey::Up | NavKey::Down | NavKey::Left | NavKey::Right);
            keys.push(k);
            false
        });
    });
    if arrow {
        ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
    }
    keys
}

/// Запомнить ширину для `NavOutput::width`; если она сменилась с прошлого
/// кадра — попросить один кадр (приложение применит её к `Panel` только в
/// следующем). Во время анимации кадры и так идут; устоявшаяся ширина
/// кадров не просит. Первый кадр тоже просит следующий: приложению нужен
/// кадр, чтобы применить ширину впервые.
pub(crate) fn report_width(ctx: &Context, last: &mut Option<f32>, width: f32) {
    if *last != Some(width) {
        ctx.request_repaint();
        *last = Some(width);
    }
}
