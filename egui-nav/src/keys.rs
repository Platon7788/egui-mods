//! Клавиатурный автомат: по списку строк, текущему фокусу и клавише
//! решает, что делать. Чистая функция, без egui.

use crate::model::NavId;
use crate::rows::Row;

/// Клавиша навигации.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // Task 4: вид переводит события egui в `NavKey`.
pub(crate) enum NavKey {
    Up,
    Down,
    Home,
    End,
    Left,
    Right,
    Enter,
}

/// Решение автомата.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)] // Task 4: вид применяет результат к состоянию.
pub(crate) enum KeyResult {
    /// Ничего не делать.
    None,
    /// Перенести фокус на строку.
    Focus(NavId),
    /// Раскрыть строку.
    Expand(NavId),
    /// Свернуть строку.
    Collapse(NavId),
    /// Активировать пункт (выбрать, вернуть действие).
    Activate(NavId),
}

/// Один шаг автомата.
///
/// `Up`/`Down`/`Home`/`End` обходят только включённые строки без заворота.
/// Без фокуса (или с устаревшим, которого нет в списке) `Down` и `Home`
/// берут первую включённую строку, `Up` и `End` — последнюю, остальные
/// клавиши ничего не делают.
#[allow(dead_code)] // Task 4: вызывается видом.
pub(crate) fn step(rows: &[Row], current: Option<&NavId>, key: NavKey) -> KeyResult {
    let first = || rows.iter().find(|r| r.enabled);
    let last = || rows.iter().rev().find(|r| r.enabled);
    let focus = |row: Option<&Row>| row.map_or(KeyResult::None, |r| KeyResult::Focus(r.id.clone()));

    let Some(index) = current.and_then(|c| rows.iter().position(|r| &r.id == c)) else {
        return match key {
            NavKey::Down | NavKey::Home => focus(first()),
            NavKey::Up | NavKey::End => focus(last()),
            _ => KeyResult::None,
        };
    };
    let row = &rows[index];
    match key {
        NavKey::Home => focus(first()),
        NavKey::End => focus(last()),
        NavKey::Down => focus(rows[index + 1..].iter().find(|r| r.enabled)),
        NavKey::Up => focus(rows[..index].iter().rev().find(|r| r.enabled)),
        // Выключенная строка действий не выполняет (фокус с неё всё же уходит).
        _ if !row.enabled => KeyResult::None,
        NavKey::Left => {
            if row.expandable && row.expanded {
                KeyResult::Collapse(row.id.clone())
            } else {
                focus(enabled_ancestor(rows, index))
            }
        }
        NavKey::Right => {
            if !row.expandable {
                KeyResult::None
            } else if !row.expanded {
                KeyResult::Expand(row.id.clone())
            } else {
                // Первая включённая строка поддерева (оно идёт сразу следом).
                focus(
                    rows[index + 1..]
                        .iter()
                        .take_while(|r| r.depth > row.depth)
                        .find(|r| r.enabled),
                )
            }
        }
        NavKey::Enter => {
            if row.has_action {
                KeyResult::Activate(row.id.clone())
            } else if row.expandable {
                if row.expanded {
                    KeyResult::Collapse(row.id.clone())
                } else {
                    KeyResult::Expand(row.id.clone())
                }
            } else {
                KeyResult::None
            }
        }
    }
}

/// Ближайший включённый предок: строка выше с меньшей глубиной; выключенных
/// предков перешагиваем, поднимаясь дальше.
fn enabled_ancestor(rows: &[Row], index: usize) -> Option<&Row> {
    let mut bound = rows[index].depth;
    for row in rows[..index].iter().rev() {
        if row.depth < bound {
            if row.enabled {
                return Some(row);
            }
            bound = row.depth;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Group, Item, Nav};
    use crate::rows::visible_rows;
    use crate::state::{NavMode, NavState};

    fn id(s: &str) -> NavId {
        NavId::new(s)
    }

    fn leaf(label: &str, a: u32) -> Item<u32> {
        Item::new(label, a)
    }

    /// Г: Один, Выкл (выключен), Ветка{Лист, Контейнер{Глубже}}, Последний.
    fn nav() -> Nav<u32> {
        Nav::new().group(
            Group::new("Г")
                .item(leaf("Один", 1))
                .item(leaf("Выкл", 2).enabled(false))
                .item(
                    leaf("Ветка", 3)
                        .child(leaf("Лист", 4))
                        .child(Item::container("Конт").child(leaf("Глубже", 5))),
                )
                .item(leaf("Последний", 6)),
        )
    }

    fn rows_with(open: &[&str]) -> Vec<Row> {
        let mut state = NavState::default();
        for o in open {
            state.set_open(&id(o), true);
        }
        visible_rows(&nav(), &state, NavMode::Expanded)
    }

    #[test]
    fn step_down_up_skip_disabled() {
        let rows = rows_with(&[]);
        let down = |c: &str| step(&rows, Some(&id(c)), NavKey::Down);
        let up = |c: &str| step(&rows, Some(&id(c)), NavKey::Up);
        assert_eq!(down("Г"), KeyResult::Focus(id("Г/Один")));
        assert_eq!(down("Г/Один"), KeyResult::Focus(id("Г/Ветка")));
        assert_eq!(down("Г/Последний"), KeyResult::None);
        assert_eq!(up("Г/Ветка"), KeyResult::Focus(id("Г/Один")));
        assert_eq!(up("Г"), KeyResult::None);
    }

    #[test]
    fn step_home_end() {
        let rows = rows_with(&[]);
        assert_eq!(
            step(&rows, Some(&id("Г/Ветка")), NavKey::Home),
            KeyResult::Focus(id("Г"))
        );
        assert_eq!(
            step(&rows, Some(&id("Г/Ветка")), NavKey::End),
            KeyResult::Focus(id("Г/Последний"))
        );
    }

    #[test]
    fn step_left_collapses_then_focuses_parent() {
        let rows = rows_with(&["Г/Ветка"]);
        // Раскрытая ветка сворачивается.
        assert_eq!(
            step(&rows, Some(&id("Г/Ветка")), NavKey::Left),
            KeyResult::Collapse(id("Г/Ветка"))
        );
        // Лист и свёрнутая ветка уходят к родителю.
        assert_eq!(
            step(&rows, Some(&id("Г/Ветка/Лист")), NavKey::Left),
            KeyResult::Focus(id("Г/Ветка"))
        );
        assert_eq!(
            step(&rows, Some(&id("Г/Ветка/Конт")), NavKey::Left),
            KeyResult::Focus(id("Г/Ветка"))
        );
        // Пункт верхнего уровня — к заголовку группы.
        assert_eq!(
            step(&rows, Some(&id("Г/Один")), NavKey::Left),
            KeyResult::Focus(id("Г"))
        );
        // Раскрытая группа сворачивается, у заголовка без родителя дальше нет.
        assert_eq!(
            step(&rows, Some(&id("Г")), NavKey::Left),
            KeyResult::Collapse(id("Г"))
        );
    }

    #[test]
    fn step_left_on_collapsed_group_header_is_none() {
        let mut state = NavState::default();
        state.set_group_open(&id("Г"), false);
        let rows = visible_rows(&nav(), &state, NavMode::Expanded);
        assert_eq!(step(&rows, Some(&id("Г")), NavKey::Left), KeyResult::None);
    }

    #[test]
    fn step_right_expands_then_enters_first_child() {
        let closed = rows_with(&[]);
        assert_eq!(
            step(&closed, Some(&id("Г/Ветка")), NavKey::Right),
            KeyResult::Expand(id("Г/Ветка"))
        );
        let open = rows_with(&["Г/Ветка"]);
        assert_eq!(
            step(&open, Some(&id("Г/Ветка")), NavKey::Right),
            KeyResult::Focus(id("Г/Ветка/Лист"))
        );
        // Лист раскрывать нечего.
        assert_eq!(
            step(&open, Some(&id("Г/Один")), NavKey::Right),
            KeyResult::None
        );
        // Свёрнутая группа раскрывается.
        let mut state = NavState::default();
        state.set_group_open(&id("Г"), false);
        let rows = visible_rows(&nav(), &state, NavMode::Expanded);
        assert_eq!(
            step(&rows, Some(&id("Г")), NavKey::Right),
            KeyResult::Expand(id("Г"))
        );
    }

    #[test]
    fn step_enter_activates_enabled_and_toggles_container() {
        let rows = rows_with(&["Г/Ветка"]);
        assert_eq!(
            step(&rows, Some(&id("Г/Один")), NavKey::Enter),
            KeyResult::Activate(id("Г/Один"))
        );
        // Пункт с действием и детьми — активируется, а не переключается.
        assert_eq!(
            step(&rows, Some(&id("Г/Ветка")), NavKey::Enter),
            KeyResult::Activate(id("Г/Ветка"))
        );
        // Контейнер без действия переключается.
        assert_eq!(
            step(&rows, Some(&id("Г/Ветка/Конт")), NavKey::Enter),
            KeyResult::Expand(id("Г/Ветка/Конт"))
        );
        let rows = rows_with(&["Г/Ветка", "Г/Ветка/Конт"]);
        assert_eq!(
            step(&rows, Some(&id("Г/Ветка/Конт")), NavKey::Enter),
            KeyResult::Collapse(id("Г/Ветка/Конт"))
        );
        // Заголовок группы без действия переключается.
        assert_eq!(
            step(&rows, Some(&id("Г")), NavKey::Enter),
            KeyResult::Collapse(id("Г"))
        );
        // Выключенный пункт не активируется.
        assert_eq!(
            step(&rows, Some(&id("Г/Выкл")), NavKey::Enter),
            KeyResult::None
        );
    }

    #[test]
    fn step_with_no_current_enters_from_the_ends() {
        let rows = rows_with(&[]);
        assert_eq!(step(&rows, None, NavKey::Down), KeyResult::Focus(id("Г")));
        assert_eq!(step(&rows, None, NavKey::Home), KeyResult::Focus(id("Г")));
        assert_eq!(
            step(&rows, None, NavKey::Up),
            KeyResult::Focus(id("Г/Последний"))
        );
        assert_eq!(
            step(&rows, None, NavKey::End),
            KeyResult::Focus(id("Г/Последний"))
        );
        assert_eq!(step(&rows, None, NavKey::Left), KeyResult::None);
        assert_eq!(step(&rows, None, NavKey::Right), KeyResult::None);
        assert_eq!(step(&rows, None, NavKey::Enter), KeyResult::None);
    }

    #[test]
    fn step_on_empty_or_all_disabled_rows_is_none() {
        for key in [
            NavKey::Up,
            NavKey::Down,
            NavKey::Home,
            NavKey::End,
            NavKey::Left,
            NavKey::Right,
            NavKey::Enter,
        ] {
            assert_eq!(step(&[], None, key), KeyResult::None);
            assert_eq!(step(&[], Some(&id("x")), key), KeyResult::None);
        }
        let nav = Nav::new().group(
            Group::new("Г")
                .collapsible(false)
                .item(leaf("А", 1).enabled(false))
                .item(leaf("Б", 2).enabled(false)),
        );
        let rows: Vec<Row> = visible_rows(&nav, &NavState::default(), NavMode::Mini);
        assert_eq!(rows.len(), 2);
        for key in [NavKey::Up, NavKey::Down, NavKey::Home, NavKey::End] {
            assert_eq!(step(&rows, None, key), KeyResult::None);
            assert_eq!(step(&rows, Some(&id("Г/А")), key), KeyResult::None);
        }
    }

    #[test]
    fn step_with_stale_current_acts_like_no_current() {
        let rows = rows_with(&[]);
        let stale = id("удалён");
        assert_eq!(
            step(&rows, Some(&stale), NavKey::Down),
            KeyResult::Focus(id("Г"))
        );
        assert_eq!(
            step(&rows, Some(&stale), NavKey::Up),
            KeyResult::Focus(id("Г/Последний"))
        );
        assert_eq!(step(&rows, Some(&stale), NavKey::Enter), KeyResult::None);
    }

    #[test]
    fn step_left_skips_disabled_parent_to_enabled_ancestor() {
        let nav = Nav::new()
            .group(Group::new("Г").item(Item::container("Р").enabled(false).child(leaf("Д", 1))));
        let mut state = NavState::default();
        state.set_open(&id("Г/Р"), true);
        let rows = visible_rows(&nav, &state, NavMode::Expanded);
        assert_eq!(
            step(&rows, Some(&id("Г/Р/Д")), NavKey::Left),
            KeyResult::Focus(id("Г"))
        );
    }
}
