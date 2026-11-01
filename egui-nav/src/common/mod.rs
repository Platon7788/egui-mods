//! Общие части видов `Sidebar` и `Rail`: результат кадра (`NavOutput`),
//! рисование строки (`row`), заголовок (`header`), подсказка рейки (`tip`),
//! обход модели по id (`lookup`), строки дерева и их клавиатура (`session`,
//! `keyboard`), кромка и зона `Hidden` (`resize`), сочетания клавиш пунктов
//! (`shortcut`), клавиши навигации и выбор узла.

pub(crate) mod header;
pub(crate) mod keyboard;
pub(crate) mod lookup;
pub(crate) mod resize;
pub(crate) mod row;
pub(crate) mod session;
pub(crate) mod shortcut;
pub(crate) mod tip;

use egui::{Context, Event, FocusDirection, Key, Rect};

use crate::keys::NavKey;
use crate::model::{NavId, NavNode, NodeRef};
use crate::state::NavState;

use lookup::Lookup;

/// Результат кадра вида (`Sidebar`, `Rail`). Приложение сохраняет
/// `NavState`, когда `selected_changed` (или раскрытие, режим, ширина,
/// раздел) поменяли его.
#[derive(Clone, Debug, PartialEq)]
pub struct NavOutput<A> {
    /// Действие пункта, выбранного в этом кадре кликом, Enter/Space или
    /// сочетанием клавиш пункта.
    pub action: Option<A>,
    /// `NavState::selected` в этом кадре стал другим.
    pub selected_changed: bool,
    /// Режим вида сменил сам вид в этом кадре (кнопка сворачивания, зона
    /// `auto_hide`). `state.set_mode` приложения сюда не попадает.
    pub mode_changed: bool,
    /// Ширина, которую вид хочет занять в этом кадре (с анимацией
    /// перехода). `Sidebar`: в `Expanded` — сохранённая в `NavState` или
    /// `NavStyle::width`, зажатая в `min_width..=max_width`; в `Mini` —
    /// `mini_width`. `Rail`: `mini_width` рейки плюс, если панель дерева
    /// видна, её ширина (сохранённая или `NavStyle::width`, зажатая так же).
    /// В `Hidden` — 0 (с `auto_hide` — ширина зоны). Не зависит от ширины
    /// переданного `Ui`: её можно каждый кадр отдавать своей `Panel`
    /// (`exact_size`), и вид дорастёт до цели, даже если `Ui` уже на
    /// внутренние отступы рамки. Когда значение меняется, вид просит ровно
    /// один следующий кадр — чтобы новая ширина успела примениться;
    /// устоявшееся значение кадров не просит.
    pub width: f32,
    /// Занятый видом прямоугольник (не шире `Ui`).
    pub used_rect: Rect,
}

/// Подпись узла: название группы или подпись пункта.
pub(crate) fn label_of<'a, A>(node: &NavNode<'a, A>) -> &'a str {
    match node.node {
        NodeRef::Group(g) => g.title.as_str(),
        NodeRef::Item(i) => i.label.as_str(),
    }
}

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
