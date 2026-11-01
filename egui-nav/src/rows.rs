//! Плоский список видимых строк: общий вход для рисования и клавиатуры.
//!
//! Чистая функция над моделью и состоянием; egui здесь не нужен.

use crate::model::{Item, NavId, NavNode, NodeRef};
use crate::state::{NavMode, NavState};

/// Наибольшая поддерживаемая глубина вложенности.
const MAX_DEPTH: usize = 32;

/// Вид строки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowKind {
    /// Заголовок группы.
    GroupHeader,
    /// Пункт.
    Item,
}

/// Строка плоского списка.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    /// Идентификатор узла.
    pub id: NavId,
    /// Глубина: 0 — заголовок группы, 1 — пункт верхнего уровня и т. д.
    pub depth: u8,
    /// Вид строки.
    pub kind: RowKind,
    /// Включена ли строка (выключенная видна, но не фокусируется).
    pub enabled: bool,
    /// Есть ли что раскрывать (дети у пункта; сворачиваемая группа).
    pub expandable: bool,
    /// Раскрыта ли строка (у нераскрываемой — всегда `false` для пункта и
    /// `true` для несворачиваемой группы).
    pub expanded: bool,
    /// Есть ли у узла действие (у контейнера и группы без `action` — нет).
    pub has_action: bool,
}

/// Список видимых строк в порядке показа.
///
/// В `Expanded` — заголовки групп и пункты с учётом раскрытия; в `Mini` —
/// без заголовков, только пункты верхнего уровня (дети открываются во
/// всплывающем окне, а не строками); `Hidden` строк не даёт. Невидимые
/// пункты (с поддеревом) отсутствуют, закреплённая группа идёт последней.
/// `nodes` — обход `Nav::walk` (`Lookup::nodes`).
pub(crate) fn visible_rows<A>(
    nodes: &[NavNode<'_, A>],
    state: &NavState,
    mode: NavMode,
) -> Vec<Row> {
    if mode == NavMode::Hidden {
        return Vec::new();
    }
    let mini = mode == NavMode::Mini;
    let mut rows = Vec::new();
    // Узлы глубже этой отсечены свёрнутой веткой (`None` — ничего не отсечено).
    let mut skip_deeper_than: Option<usize> = None;
    for node in nodes {
        if node.hidden {
            continue;
        }
        if let Some(limit) = skip_deeper_than {
            if node.depth > limit {
                continue;
            }
            skip_deeper_than = None;
        }
        debug_assert!(node.depth <= MAX_DEPTH, "egui-nav: глубина больше 32");
        let depth = u8::try_from(node.depth).unwrap_or(u8::MAX);
        match node.node {
            NodeRef::Group(group) => {
                // Группа без заголовка (`Group::new("")`, типично закреплённый
                // низ) строки-заголовка не имеет: свернуть её нечем, поэтому
                // она всегда раскрыта.
                let titled = !group.title.is_empty();
                let open = !group.collapsible || !titled || state.is_group_open(&node.id);
                if !open && !mini {
                    skip_deeper_than = Some(0);
                }
                if !mini && titled {
                    rows.push(Row {
                        expandable: group.collapsible,
                        expanded: open,
                        has_action: group.action.is_some(),
                        id: node.id.clone(),
                        depth,
                        kind: RowKind::GroupHeader,
                        enabled: true,
                    });
                }
            }
            NodeRef::Item(item) => {
                if mini {
                    if node.depth != 1 {
                        continue;
                    }
                    rows.push(Row {
                        id: node.id.clone(),
                        depth,
                        kind: RowKind::Item,
                        enabled: item.enabled,
                        expandable: false,
                        expanded: false,
                        has_action: item.action.is_some(),
                    });
                    continue;
                }
                rows.push(item_row(
                    item,
                    node.id.clone(),
                    node.depth,
                    depth,
                    state,
                    &mut skip_deeper_than,
                ));
            }
        }
    }
    rows
}

/// Строка пункта развёрнутого дерева (`depth` — глубина строки). Свёрнутый
/// пункт с детьми отсекает своё поддерево: в `skip` пишется его глубина в
/// обходе `walk_depth`.
fn item_row<A>(
    item: &Item<A>,
    id: NavId,
    walk_depth: usize,
    depth: u8,
    state: &NavState,
    skip: &mut Option<usize>,
) -> Row {
    let expandable = item.children.iter().any(|c| c.visible);
    let expanded = expandable && state.is_open(&id);
    if expandable && !expanded {
        *skip = Some(walk_depth);
    }
    Row {
        id,
        depth,
        kind: RowKind::Item,
        enabled: item.enabled,
        expandable,
        expanded,
        has_action: item.action.is_some(),
    }
}

/// Строки дерева одного раздела `Rail`: дети группы `group` с учётом
/// раскрытия, без
/// строки-заголовка группы; глубина строки с нуля (0 — пункт верхнего
/// уровня). Свёрнутость самой группы не учитывается: заголовка, чтобы её
/// раскрыть, в панели нет. Нет такой группы — строк нет. `nodes` — обход
/// `Nav::walk`.
pub(crate) fn section_rows<A>(
    nodes: &[NavNode<'_, A>],
    state: &NavState,
    group: &NavId,
) -> Vec<Row> {
    let Some(start) = nodes.iter().position(|n| n.depth == 0 && &n.id == group) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    let mut skip_deeper_than: Option<usize> = None;
    for node in &nodes[start + 1..] {
        if node.depth == 0 {
            break;
        }
        if node.hidden {
            continue;
        }
        if let Some(limit) = skip_deeper_than {
            if node.depth > limit {
                continue;
            }
            skip_deeper_than = None;
        }
        let NodeRef::Item(item) = node.node else {
            continue;
        };
        debug_assert!(node.depth <= MAX_DEPTH, "egui-nav: глубина больше 32");
        let depth = u8::try_from(node.depth - 1).unwrap_or(u8::MAX);
        let walk_depth = node.depth;
        rows.push(item_row(
            item,
            node.id.clone(),
            walk_depth,
            depth,
            state,
            &mut skip_deeper_than,
        ));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Group, Item, Nav};

    fn leaf(label: &str, a: u32) -> Item<u32> {
        Item::new(label, a)
    }

    fn ids(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.id.as_str()).collect()
    }

    fn sample() -> Nav<u32> {
        Nav::new().group(
            Group::new("Г")
                .item(leaf("Один", 1))
                .item(leaf("Скрытый", 2).visible(false).child(leaf("Потомок", 3)))
                .item(Item::container("Ветка").child(leaf("Лист", 4)))
                .item(leaf("Выкл", 5).enabled(false)),
        )
    }

    #[test]
    fn rows_skip_invisible_and_respect_collapsed() {
        let nav = sample();
        let mut state = NavState::default();
        let rows = visible_rows(&nav.walk(), &state, NavMode::Expanded);
        assert_eq!(ids(&rows), ["Г", "Г/Один", "Г/Ветка", "Г/Выкл"]);
        assert_eq!(rows[0].kind, RowKind::GroupHeader);
        assert_eq!(rows[0].depth, 0);
        assert!(rows[0].expandable && rows[0].expanded);
        assert!(rows[2].expandable && !rows[2].expanded);
        assert!(!rows[1].expandable);
        assert!(!rows[3].enabled);

        state.set_open(&NavId::new("Г/Ветка"), true);
        let rows = visible_rows(&nav.walk(), &state, NavMode::Expanded);
        assert_eq!(
            ids(&rows),
            ["Г", "Г/Один", "Г/Ветка", "Г/Ветка/Лист", "Г/Выкл"]
        );
        assert!(rows[2].expanded);
        assert_eq!(rows[3].depth, 2);

        state.set_group_open(&NavId::new("Г"), false);
        let rows = visible_rows(&nav.walk(), &state, NavMode::Expanded);
        assert_eq!(ids(&rows), ["Г"]);
        assert!(!rows[0].expanded);
    }

    #[test]
    fn non_collapsible_group_is_always_open() {
        let nav = Nav::new().group(Group::new("Г").collapsible(false).item(leaf("А", 1)));
        let mut state = NavState::default();
        state.set_group_open(&NavId::new("Г"), false);
        let rows = visible_rows(&nav.walk(), &state, NavMode::Expanded);
        assert_eq!(ids(&rows), ["Г", "Г/А"]);
        assert!(!rows[0].expandable && rows[0].expanded);
    }

    #[test]
    fn rows_in_mini_show_only_top_level_items() {
        let nav = sample();
        let mut state = NavState::default();
        state.set_open(&NavId::new("Г/Ветка"), true);
        let rows = visible_rows(&nav.walk(), &state, NavMode::Mini);
        assert_eq!(ids(&rows), ["Г/Один", "Г/Ветка", "Г/Выкл"]);
        assert!(
            rows.iter()
                .all(|r| r.kind == RowKind::Item && !r.expandable)
        );
        state.set_group_open(&NavId::new("Г"), false);
        // Свёрнутость группы в Mini не прячет её пункты: заголовков нет.
        let rows = visible_rows(&nav.walk(), &state, NavMode::Mini);
        assert_eq!(rows.len(), 3);
        assert!(visible_rows(&nav.walk(), &state, NavMode::Hidden).is_empty());
    }

    #[test]
    fn pinned_group_comes_last() {
        let nav = Nav::new()
            .pinned_bottom(Group::new("Низ").item(leaf("Настройки", 9)))
            .group(Group::new("Верх").item(leaf("А", 1)))
            .group(Group::new("Сред").item(leaf("Б", 2)));
        let rows = visible_rows(&nav.walk(), &NavState::default(), NavMode::Expanded);
        assert_eq!(
            ids(&rows),
            ["Верх", "Верх/А", "Сред", "Сред/Б", "Низ", "Низ/Настройки"]
        );
    }

    #[test]
    fn untitled_group_has_no_header_and_is_always_open() {
        let nav = Nav::new().pinned_bottom(Group::new("").item(leaf("Настройки", 9)));
        let mut state = NavState::default();
        // Даже устаревшее «свёрнуто» не прячет пункты: заголовка, чтобы
        // раскрыть группу, нет.
        state.set_group_open(&NavId::new(""), false);
        let rows = visible_rows(&nav.walk(), &state, NavMode::Expanded);
        assert_eq!(ids(&rows), ["/Настройки"]);
        assert_eq!(rows[0].kind, RowKind::Item);
    }

    #[test]
    fn section_rows_are_children_of_one_group_from_depth_zero() {
        let nav = sample().group(Group::new("Другой").item(leaf("Чужой", 6)));
        let mut state = NavState::default();
        // Свёрнутость группы панель не учитывает: заголовка нет.
        state.set_group_open(&NavId::new("Г"), false);
        let g = NavId::new("Г");
        let rows = section_rows(&nav.walk(), &state, &g);
        assert_eq!(ids(&rows), ["Г/Один", "Г/Ветка", "Г/Выкл"]);
        assert!(rows.iter().all(|r| r.kind == RowKind::Item && r.depth == 0));
        assert!(rows[1].expandable && !rows[1].expanded);
        assert!(!rows[2].enabled);

        state.set_open(&NavId::new("Г/Ветка"), true);
        let rows = section_rows(&nav.walk(), &state, &g);
        assert_eq!(ids(&rows), ["Г/Один", "Г/Ветка", "Г/Ветка/Лист", "Г/Выкл"]);
        assert!(rows[1].expanded);
        assert_eq!(rows[2].depth, 1);

        let other = section_rows(&nav.walk(), &state, &NavId::new("Другой"));
        assert_eq!(ids(&other), ["Другой/Чужой"]);
        assert!(section_rows(&nav.walk(), &state, &NavId::new("нет")).is_empty());
        // Id пункта — не группа: строк нет.
        assert!(section_rows(&nav.walk(), &state, &NavId::new("Г/Ветка")).is_empty());
    }

    #[test]
    fn empty_nav_has_no_rows() {
        let nav = Nav::<u32>::new();
        assert!(visible_rows(&nav.walk(), &NavState::default(), NavMode::Expanded).is_empty());
    }
}
