//! Чистый разбор цели сброса: строки кадра с прямоугольниками, указатель и
//! перетаскиваемый узел → цель и позиция. Ввода egui здесь нет — только
//! геометрия (`Rect`, `Pos2`) и флаги строк.
//!
//! Правила (решение для `egui-nav`):
//! - цель — строка под указателем (внутри и её прямоугольника, и области
//!   обрезки: прокрученная за край строка целью не бывает); между строками,
//!   вне списка, при `NaN` — цели нет, «ближайшей» строки не ищем;
//! - **пункт** бросается на пункт: у контейнера (`Item::container` или пункт
//!   с детьми) верхняя четверть строки — `Before`, нижняя — `After`, середина
//!   — `Into`; у остальных верхняя половина — `Before`, нижняя — `After`. На
//!   строку группы (заголовок `Sidebar`, раздел рейки `Rail`) — только
//!   `Into` всей строкой. Не цель: сам пункт и его поддерево, выключенная
//!   строка, `accepts_drop == false`, строка закреплённой группы без
//!   `Group::draggable`;
//! - **группа** бросается между группами: указатель над любой строкой группы
//!   (заголовок или пункт), позиция — по половине полосы группы (все её
//!   строки в той же области обрезки): верх — `Before`, низ — `After`;
//!   `Into` нет. Если у группы есть своя строка, цель ищется только в её
//!   области (у `Rail` — на рейке, не в панели). Не цель: сама группа,
//!   закреплённая группа, выключенный раздел рейки.

use egui::{Pos2, Rect};

use super::DropPosition;
use crate::model::NavId;

/// Строка кадра как возможная цель сброса.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Slot {
    pub id: NavId,
    /// Группа строки (у строки группы — она сама); `None` — неизвестна.
    pub group: Option<NavId>,
    /// Строка группы (заголовок `Sidebar`, раздел рейки `Rail`).
    pub is_group: bool,
    /// Строка закреплённой группы.
    pub pinned: bool,
    /// Строка участвует в перетаскивании пунктов: не закреплённая или
    /// закреплённая группа с `Group::draggable`.
    pub open: bool,
    pub enabled: bool,
    /// `Item::accepts_drop`; у группы — `true`.
    pub accepts: bool,
    /// Контейнер: `Item::container` или пункт с детьми.
    pub container: bool,
    /// Прямоугольник строки на экране.
    pub rect: Rect,
    /// Область обрезки, в которой строка нарисована.
    pub clip: Rect,
}

/// Перетаскиваемый узел.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Moved {
    pub id: NavId,
    /// Группа (иначе пункт).
    pub is_group: bool,
    /// Сам узел и всё его поддерево: целью быть не могут.
    pub excluded: Vec<NavId>,
}

/// Найденная цель: что сообщить и где рисовать отметку.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Hit {
    pub target: NavId,
    pub position: DropPosition,
    /// Полоса отметки: строка цели или (у группы) полоса всех её строк.
    pub mark: Rect,
    /// Область обрезки отметки.
    pub clip: Rect,
}

/// Позиция сброса пункта по `y` внутри строки `rect`; `into` — строка
/// принимает `Into` (контейнер). `None` — `y` вне строки, пустая строка или
/// `NaN`.
pub(crate) fn item_position(rect: Rect, y: f32, into: bool) -> Option<DropPosition> {
    let h = rect.height();
    // Сравнения с `NaN` ложны: такая строка или `y` позиции не дают.
    if !(h > 0.0 && y >= rect.top() && y <= rect.bottom()) {
        return None;
    }
    let f = (y - rect.top()) / h;
    Some(if into {
        if f < 0.25 {
            DropPosition::Before
        } else if f >= 0.75 {
            DropPosition::After
        } else {
            DropPosition::Into
        }
    } else if f < 0.5 {
        DropPosition::Before
    } else {
        DropPosition::After
    })
}

/// Цель сброса под указателем `pointer` для узла `moved` среди строк
/// `slots`; `None` — сбросить некуда.
pub(crate) fn resolve(slots: &[Slot], pointer: Pos2, moved: &Moved) -> Option<Hit> {
    let under = slots
        .iter()
        .find(|s| s.rect.contains(pointer) && s.clip.contains(pointer))?;
    if moved.is_group {
        group_hit(slots, under, pointer, moved)
    } else {
        item_hit(under, pointer, moved)
    }
}

/// Пункт над строкой `s`.
fn item_hit(s: &Slot, pointer: Pos2, moved: &Moved) -> Option<Hit> {
    if !(s.open && s.enabled && s.accepts) || moved.excluded.contains(&s.id) {
        return None;
    }
    let position = if s.is_group {
        DropPosition::Into
    } else {
        item_position(s.rect, pointer.y, s.container)?
    };
    Some(Hit {
        target: s.id.clone(),
        position,
        mark: s.rect,
        clip: s.clip,
    })
}

/// Группа над строкой `under`: цель — группа этой строки, позиция — по
/// половине её полосы.
fn group_hit(slots: &[Slot], under: &Slot, pointer: Pos2, moved: &Moved) -> Option<Hit> {
    let group = under.group.as_ref()?;
    if under.pinned || group == &moved.id || moved.excluded.contains(group) {
        return None;
    }
    // Есть своя строка группы (заголовок, раздел рейки) — цель только в её
    // области: пункты панели `Rail` целью для раздела не служат.
    if slots
        .iter()
        .any(|s| s.is_group && s.id == *group && s.clip != under.clip)
    {
        return None;
    }
    let mut band: Option<Rect> = None;
    for s in slots {
        if s.group.as_ref() != Some(group) || s.clip != under.clip || s.pinned {
            continue;
        }
        if s.is_group && !s.enabled {
            return None;
        }
        band = Some(band.map_or(s.rect, |b| b.union(s.rect)));
    }
    let band = band?;
    let position = if pointer.y < band.center().y {
        DropPosition::Before
    } else {
        DropPosition::After
    };
    Some(Hit {
        target: group.clone(),
        position,
        mark: band,
        clip: under.clip,
    })
}

#[cfg(test)]
mod tests {
    use egui::{pos2, vec2};

    use super::*;

    const H: f32 = 20.0;
    const CLIP: Rect = Rect {
        min: pos2(0.0, 0.0),
        max: pos2(100.0, 200.0),
    };

    fn id(s: &str) -> NavId {
        NavId::new(s)
    }

    /// Пункт `name` группы `group` в строке номер `n`.
    fn item(name: &str, group: &str, n: usize) -> Slot {
        Slot {
            id: id(name),
            group: Some(id(group)),
            is_group: false,
            pinned: false,
            open: true,
            enabled: true,
            accepts: true,
            container: false,
            rect: Rect::from_min_size(pos2(0.0, n as f32 * H), vec2(100.0, H)),
            clip: CLIP,
        }
    }

    fn header(name: &str, n: usize) -> Slot {
        Slot {
            is_group: true,
            ..item(name, name, n)
        }
    }

    fn moved_item(name: &str, subtree: &[&str]) -> Moved {
        Moved {
            id: id(name),
            is_group: false,
            excluded: std::iter::once(name)
                .chain(subtree.iter().copied())
                .map(id)
                .collect(),
        }
    }

    fn moved_group(name: &str, items: &[&str]) -> Moved {
        Moved {
            is_group: true,
            ..moved_item(name, items)
        }
    }

    /// Точка в строке `n` на доле `f` её высоты.
    fn at(n: usize, f: f32) -> Pos2 {
        pos2(50.0, (n as f32 + f) * H)
    }

    fn pos(hit: Option<Hit>) -> Option<(String, DropPosition)> {
        hit.map(|h| (h.target.to_string(), h.position))
    }

    /// Г: [заголовок Г, А, Б, Папка(контейнер), Папка/В]; Д: [заголовок Д, Е].
    fn sample() -> Vec<Slot> {
        vec![
            header("Г", 0),
            item("А", "Г", 1),
            item("Б", "Г", 2),
            Slot {
                container: true,
                ..item("Папка", "Г", 3)
            },
            item("Папка/В", "Г", 4),
            header("Д", 5),
            item("Е", "Д", 6),
        ]
    }

    #[test]
    fn plain_item_splits_by_halves() {
        let r = Rect::from_min_size(pos2(0.0, 10.0), vec2(10.0, 20.0));
        assert_eq!(item_position(r, 10.0, false), Some(DropPosition::Before));
        assert_eq!(item_position(r, 19.9, false), Some(DropPosition::Before));
        assert_eq!(item_position(r, 20.0, false), Some(DropPosition::After));
        assert_eq!(item_position(r, 30.0, false), Some(DropPosition::After));
        assert_eq!(item_position(r, 30.1, false), None);
        assert_eq!(item_position(r, 9.9, false), None);
    }

    #[test]
    fn container_splits_quarter_middle_quarter() {
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(10.0, 20.0));
        assert_eq!(item_position(r, 4.9, true), Some(DropPosition::Before));
        assert_eq!(item_position(r, 5.0, true), Some(DropPosition::Into));
        assert_eq!(item_position(r, 14.9, true), Some(DropPosition::Into));
        assert_eq!(item_position(r, 15.0, true), Some(DropPosition::After));
    }

    #[test]
    fn item_position_rejects_nan_and_empty_rows() {
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(10.0, 20.0));
        assert_eq!(item_position(r, f32::NAN, true), None);
        let empty = Rect::from_min_size(pos2(0.0, 0.0), vec2(10.0, 0.0));
        assert_eq!(item_position(empty, 0.0, false), None);
        let nan = Rect::from_min_size(pos2(0.0, f32::NAN), vec2(10.0, 20.0));
        assert_eq!(item_position(nan, 5.0, false), None);
    }

    #[test]
    fn item_before_after_and_into_container() {
        let s = sample();
        let m = moved_item("Е", &[]);
        assert_eq!(
            pos(resolve(&s, at(1, 0.2), &m)),
            Some(("А".into(), DropPosition::Before))
        );
        assert_eq!(
            pos(resolve(&s, at(2, 0.7), &m)),
            Some(("Б".into(), DropPosition::After))
        );
        assert_eq!(
            pos(resolve(&s, at(3, 0.5), &m)),
            Some(("Папка".into(), DropPosition::Into))
        );
        assert_eq!(
            pos(resolve(&s, at(3, 0.1), &m)),
            Some(("Папка".into(), DropPosition::Before))
        );
        let hit = resolve(&s, at(2, 0.7), &m).expect("цель");
        assert_eq!(hit.mark, s[2].rect);
        assert_eq!(hit.clip, CLIP);
    }

    #[test]
    fn item_onto_group_row_is_into_the_group() {
        let s = sample();
        let m = moved_item("А", &[]);
        for f in [0.05, 0.5, 0.95] {
            assert_eq!(
                pos(resolve(&s, at(5, f), &m)),
                Some(("Д".into(), DropPosition::Into))
            );
        }
    }

    #[test]
    fn moving_item_onto_its_own_descendant_is_rejected() {
        let s = sample();
        let m = moved_item("Папка", &["Папка/В"]);
        assert_eq!(resolve(&s, at(4, 0.5), &m), None, "в своё поддерево");
        assert_eq!(resolve(&s, at(3, 0.5), &m), None, "на себя");
        assert!(resolve(&s, at(2, 0.5), &m).is_some(), "соседи — можно");
    }

    #[test]
    fn disabled_not_accepting_and_closed_pinned_rows_are_skipped() {
        let mut s = sample();
        s[1].enabled = false;
        s[2].accepts = false;
        s[6].pinned = true;
        s[6].open = false;
        let m = moved_item("Папка/В", &[]);
        assert_eq!(resolve(&s, at(1, 0.2), &m), None, "выключенный");
        assert_eq!(resolve(&s, at(2, 0.2), &m), None, "accepts_drop = false");
        assert_eq!(
            resolve(&s, at(6, 0.2), &m),
            None,
            "закреплённый без draggable"
        );
        // Не цель — значит и не повод искать соседа: цели нет совсем.
        s[6].open = true;
        assert!(
            resolve(&s, at(6, 0.2), &m).is_some(),
            "закреплённый с draggable"
        );
    }

    #[test]
    fn container_that_does_not_accept_is_not_even_before_after() {
        let mut s = sample();
        s[3].accepts = false;
        let m = moved_item("А", &[]);
        for f in [0.1, 0.5, 0.9] {
            assert_eq!(resolve(&s, at(3, f), &m), None);
        }
    }

    #[test]
    fn hostile_inputs_give_no_target() {
        let s = sample();
        let m = moved_item("А", &[]);
        assert_eq!(resolve(&[], at(1, 0.5), &m), None, "пустой список");
        assert_eq!(resolve(&s, pos2(f32::NAN, 30.0), &m), None);
        assert_eq!(resolve(&s, pos2(50.0, f32::NAN), &m), None);
        assert_eq!(resolve(&s, pos2(50.0, 1000.0), &m), None, "ниже строк");
        // Строка прокручена за край области обрезки.
        let mut clipped = sample();
        clipped[1].clip = Rect::from_min_max(pos2(0.0, 40.0), pos2(100.0, 200.0));
        assert_eq!(resolve(&clipped, at(1, 0.5), &m), None);
        let mut nan = sample();
        nan[2].rect = Rect::from_min_size(pos2(0.0, f32::NAN), vec2(100.0, H));
        assert_eq!(resolve(&nan, at(2, 0.5), &moved_item("Е", &[])), None);
        // Один пункт — сам себе не цель.
        let single = vec![item("А", "Г", 0)];
        assert_eq!(resolve(&single, at(0, 0.5), &m), None);
    }

    #[test]
    fn group_moves_by_band_halves_without_into() {
        let s = sample();
        let m = moved_group("Д", &["Е"]);
        // Полоса «Г» — строки 0..5: верхняя половина — Before, нижняя — After.
        assert_eq!(
            pos(resolve(&s, at(0, 0.5), &m)),
            Some(("Г".into(), DropPosition::Before))
        );
        assert_eq!(
            pos(resolve(&s, at(1, 0.5), &m)),
            Some(("Г".into(), DropPosition::Before))
        );
        assert_eq!(
            pos(resolve(&s, at(3, 0.5), &m)),
            Some(("Г".into(), DropPosition::After)),
            "середина контейнера — не Into для группы"
        );
        assert_eq!(
            pos(resolve(&s, at(4, 0.5), &m)),
            Some(("Г".into(), DropPosition::After))
        );
        let hit = resolve(&s, at(4, 0.5), &m).expect("цель");
        assert_eq!(hit.mark, s[0].rect.union(s[4].rect));
        assert_eq!(resolve(&s, at(6, 0.5), &m), None, "на себя");
        assert_eq!(resolve(&s, at(5, 0.5), &m), None, "на свой заголовок");
    }

    #[test]
    fn group_move_skips_pinned_and_disabled_sections() {
        let mut s = sample();
        for slot in &mut s[5..] {
            slot.pinned = true;
        }
        let m = moved_group("Г", &["А", "Б", "Папка", "Папка/В"]);
        assert_eq!(resolve(&s, at(6, 0.5), &m), None, "закреплённая группа");
        // Раздел рейки: одна строка группы, выключенный — не цель.
        let mut rail = vec![header("Р1", 0), header("Р2", 1)];
        let m = moved_group("Р1", &[]);
        assert_eq!(
            pos(resolve(&rail, at(1, 0.9), &m)),
            Some(("Р2".into(), DropPosition::After))
        );
        rail[1].enabled = false;
        assert_eq!(resolve(&rail, at(1, 0.9), &m), None);
    }

    #[test]
    fn group_band_is_limited_to_the_clip_under_pointer() {
        // Строки той же группы в другой области (рейка и панель `Rail`) в
        // полосу не входят.
        let mut s = vec![header("Р1", 0), header("Р2", 1), item("Р2/А", "Р2", 5)];
        s[2].clip = Rect::from_min_max(pos2(0.0, 100.0), pos2(100.0, 200.0));
        let m = moved_group("Р1", &[]);
        let hit = resolve(&s, at(1, 0.5), &m).expect("цель");
        assert_eq!(hit.mark, s[1].rect);
        // У группы есть своя строка (раздел рейки) — над пунктами панели
        // цели для группы нет.
        assert_eq!(resolve(&s, at(5, 0.5), &m), None);
        // Строк групп нет совсем (рейка `Sidebar` в `Mini`) — полоса из
        // пунктов.
        let mini = vec![item("А", "Г", 0), item("Б", "Г", 1), item("Е", "Д", 2)];
        assert_eq!(
            pos(resolve(&mini, at(0, 0.5), &moved_group("Д", &["Е"]))),
            Some(("Г".into(), DropPosition::Before))
        );
    }
}
