//! Общие части видов `Sidebar` и `Rail`: результат кадра (`NavOutput`),
//! рисование строки (`row`), заголовок (`header`), подсказка рейки (`tip`),
//! обход модели по id (`lookup`), строки дерева и их клавиатура (`session`,
//! `keyboard`), кромка и зона `Hidden` (`resize`), анимируемая ширина и
//! кадр `Hidden` (`width`), сочетания клавиш пунктов (`shortcut`), клавиши
//! навигации и выбор узла.

pub(crate) mod header;
pub(crate) mod keyboard;
pub(crate) mod lookup;
pub(crate) mod resize;
pub(crate) mod row;
pub(crate) mod session;
pub(crate) mod shortcut;
pub(crate) mod tip;
pub(crate) mod width;

use egui::{Context, Event, FocusDirection, Key, Rect};

use crate::keys::NavKey;
use crate::model::{NavId, NavNode, NodeRef};
use crate::reorder::Reorder;
use crate::state::NavState;

use lookup::Lookup;

/// Результат кадра вида (`Sidebar`, `Rail`). Приложение сохраняет
/// `NavState`, когда `selected_changed` (или раскрытие, режим, ширина,
/// раздел) поменяли его.
///
/// `#[non_exhaustive]`: результат строит только вид, новые поля не ломают
/// приложения.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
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
    /// Перестановка, брошенная в этом кадре (только при `reorder(true)`,
    /// один раз — в кадре отпускания кнопки над допустимой целью). Вид
    /// `Nav` и `NavState` не меняет: порядок применяет приложение.
    pub reorder: Option<Reorder>,
    /// Пользователь закрывает вид: Esc в поле `Switcher` при пустом запросе
    /// (фокус с поля при этом снят). Один кадр; у `Sidebar` и `Rail` всегда
    /// `false`. Палитра в модальном окне закрывается по этому полю.
    pub dismissed: bool,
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
/// состояние не меняется). Пункт с `selectable(false)` отдаёт действие, а
/// выбор не трогает.
pub(crate) fn activate<A: Clone>(
    lookup: &Lookup<'_, A>,
    state: &mut NavState,
    id: &NavId,
) -> Option<A> {
    let node = lookup.get(id)?;
    let (enabled, selectable, action) = match node.node {
        NodeRef::Item(i) => (i.enabled, i.selectable, i.action.as_ref()),
        NodeRef::Group(g) => (true, true, g.action.as_ref()),
    };
    let action = action.filter(|_| enabled)?;
    if selectable {
        state.select(id);
    }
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

/// Цена кадра: каждый вид обходит `Nav` ровно один раз за кадр (в том числе
/// в кадре с клавишей, когда разбираются сочетания), `Sidebar` в `Hidden`
/// без ввода — ни разу.
#[cfg(test)]
mod walk_count {
    use egui::{Key, Modifiers};
    use egui_test_rig::{Rig, ev};

    use crate::model::{Group, Item, Nav, WALKS};
    use crate::state::{NavMode, NavState};
    use crate::{Rail, Sidebar, Switcher};

    fn nav() -> Nav<u32> {
        Nav::new()
            .group(
                Group::new("А")
                    .item(Item::new("Один", 1).child(Item::new("Лист", 2)))
                    .item(Item::new("Два", 3)),
            )
            .group(Group::new("Б").item(Item::new("Три", 4)))
            .pinned_bottom(Group::new("").item(Item::new("Низ", 5)))
    }

    /// Обходов `Nav` за один кадр `show` с событиями `events`.
    fn walks(rig: &Rig, events: Vec<egui::Event>, mut show: impl FnMut(&mut egui::Ui)) -> usize {
        let before = WALKS.with(std::cell::Cell::get);
        rig.frame(events, |ui| show(ui));
        WALKS.with(std::cell::Cell::get) - before
    }

    #[test]
    fn every_view_walks_the_model_once_per_frame() {
        let nav = nav();
        let key = || ev::key(Key::Q, Modifiers::NONE);
        let mut state = NavState::default();
        state.set_open(&crate::NavId::new("А/Один"), true);
        let rig = Rig::new([300.0, 400.0]).warmed_up();
        for mode in [NavMode::Expanded, NavMode::Mini] {
            state.set_mode("s", mode);
            let mut show = |ui: &mut egui::Ui| {
                Sidebar::new("s").reorder(true).show(ui, &nav, &mut state);
            };
            assert_eq!(walks(&rig, vec![], &mut show), 1, "Sidebar {mode:?}");
            assert_eq!(
                walks(&rig, key(), &mut show),
                1,
                "Sidebar {mode:?} + клавиша"
            );
        }
        state.set_mode("s", NavMode::Hidden);
        let mut show = |ui: &mut egui::Ui| {
            Sidebar::new("s").show(ui, &nav, &mut state);
        };
        assert_eq!(walks(&rig, vec![], &mut show), 0, "Sidebar Hidden");
        assert_eq!(walks(&rig, key(), &mut show), 1, "Hidden + клавиша");

        let mut show = |ui: &mut egui::Ui| {
            Rail::new("r").reorder(true).show(ui, &nav, &mut state);
        };
        assert_eq!(walks(&rig, vec![], &mut show), 1, "Rail");
        assert_eq!(walks(&rig, key(), &mut show), 1, "Rail + клавиша");

        let mut show = |ui: &mut egui::Ui| {
            Switcher::new("w").show(ui, &nav, &mut state);
        };
        assert_eq!(walks(&rig, vec![], &mut show), 1, "Switcher");
        assert_eq!(walks(&rig, key(), &mut show), 1, "Switcher + клавиша");
    }
}
