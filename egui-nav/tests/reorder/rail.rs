//! Перетаскивание порядка в `Rail`: дерево панели и разделы рейки.

use super::*;
use egui_nav::{Glyph, Group, Item};

const T: Role = Role::TreeItem;
const TAB: Role = Role::Tab;

/// «Анализ» (Обзор; Ветка › Лист; контейнер Папка › Вложенный), «Сервис»
/// (Журнал) — перетаскиваемые разделы при `groups`; «Отчёты» — нет;
/// закреплённый низ — «Настройки». Пункты перетаскиваемы.
fn nav_with(groups: bool) -> Nav<Act> {
    Nav::new()
        .group(
            Group::new("Анализ")
                .icon(Glyph::new("A"))
                .draggable(groups)
                .item(Item::new("Обзор", Act::A).draggable(true))
                .item(
                    Item::new("Ветка", Act::B)
                        .draggable(true)
                        .child(Item::new("Лист", Act::Leaf).draggable(true)),
                )
                .item(
                    Item::container("Папка")
                        .draggable(true)
                        .child(Item::new("Вложенный", Act::C)),
                ),
        )
        .group(
            Group::new("Сервис")
                .icon(Glyph::new("S"))
                .draggable(groups)
                .item(Item::new("Журнал", Act::E).draggable(true)),
        )
        .group(Group::new("Отчёты").action(Act::Off))
        .pinned_bottom(Group::new("").item(Item::new("Настройки", Act::Settings)))
}

fn on() -> Rail {
    Rail::new("t").reorder(true)
}

#[test]
fn reorder_in_rail_panel_and_sections() {
    let mut s = Stand::rail(nav_with(true), on());
    let state = s.state.clone();

    // Дерево панели.
    let _ = s.drag_rows(T, "Обзор", T, "Ветка", 0.9);
    assert_eq!(
        s.last().reorder,
        Some(reorder("Анализ/Обзор", "Анализ/Ветка", DropPosition::After))
    );
    let _ = s.drag_rows(T, "Обзор", T, "Папка", 0.5);
    assert_eq!(
        s.last().reorder,
        Some(reorder("Анализ/Обзор", "Анализ/Папка", DropPosition::Into))
    );
    // Разделы рейки — среди разделов.
    let _ = s.drag_rows(TAB, "Анализ", TAB, "Сервис", 0.9);
    assert_eq!(
        s.last().reorder,
        Some(reorder("Анализ", "Сервис", DropPosition::After))
    );
    let _ = s.drag_rows(TAB, "Сервис", TAB, "Анализ", 0.1);
    assert_eq!(
        s.last().reorder,
        Some(reorder("Сервис", "Анализ", DropPosition::Before))
    );
    // Пункт панели на раздел рейки — в другой раздел.
    let _ = s.drag_rows(T, "Обзор", TAB, "Сервис", 0.5);
    assert_eq!(
        s.last().reorder,
        Some(reorder("Анализ/Обзор", "Сервис", DropPosition::Into))
    );
    // Раздел без `draggable` не перетаскивается.
    let _ = s.drag_rows(TAB, "Отчёты", TAB, "Анализ", 0.1);
    assert_eq!(s.last().reorder, None);
    assert!(no_payload(&s));
    // Закреплённая кнопка — ни источник, ни цель.
    let _ = s.drag_rows(Role::Button, "Настройки", TAB, "Анализ", 0.1);
    let _ = s.drag_rows(TAB, "Анализ", Role::Button, "Настройки", 0.5);
    assert_eq!(s.last().reorder, None);

    // Выбор, раскрытие и активный раздел вид не менял; действий нет.
    assert_eq!(s.reorders.len(), 5);
    assert_eq!(s.state, state);
    assert!(s.actions.is_empty());
    assert_eq!(s.changed, 0);
}

#[test]
fn rail_sections_need_group_draggable() {
    let mut s = Stand::rail(nav_with(false), on());
    let _ = s.drag_rows(TAB, "Анализ", TAB, "Сервис", 0.9);
    assert_eq!(s.last().reorder, None);
    // Пункты при этом перетаскиваются.
    let _ = s.drag_rows(T, "Ветка", T, "Обзор", 0.1);
    assert_eq!(
        s.last().reorder,
        Some(reorder(
            "Анализ/Ветка",
            "Анализ/Обзор",
            DropPosition::Before
        ))
    );
}

#[test]
fn rail_reorder_off_by_default_changes_nothing() {
    let mut s = Stand::rail(nav_with(true), Rail::new("t"));
    let out = s.frame(vec![]);
    for (role, from, to) in [(T, "Обзор", "Ветка"), (TAB, "Анализ", "Сервис")]
    {
        let to = at(rect(&out, role, to), 0.9);
        let held = s.hold(rect(&out, role, from).center(), to);
        // Строки не чувствуют перетаскивания, отметки и курсора нет.
        assert_eq!(s.rig.ctx().dragged_id(), None, "{from}");
        assert!(no_payload(&s) && !grabbing(&held));
        assert!(lines(&held, style().accent).is_empty());
        let _ = s.frame(ev::release(to, Modifiers::NONE));
    }
    assert!(s.reorders.is_empty());
    assert!(s.actions.is_empty());
    // Клик по разделу работает как прежде.
    let _ = s.frame(ev::click(
        rect(&out, TAB, "Сервис").center(),
        Modifiers::NONE,
    ));
    assert_eq!(s.actions, vec![Act::E]);
}

#[test]
fn rail_drag_shows_indicator_esc_cancels_and_goes_idle() {
    let mut s = Stand::rail(nav_with(true), on());
    let st = style();
    let out = s.frame(vec![]);
    let (a, b) = (rect(&out, TAB, "Анализ"), rect(&out, TAB, "Сервис"));
    let held = s.hold(a.center(), at(b, 0.9));
    let ls = lines(&held, st.accent);
    assert_eq!(ls.len(), 1, "{ls:?}");
    assert!(ls[0].0.y + 1.0 <= b.bottom() && ls[0].0.y - 1.0 >= b.top());
    assert!(
        held.rects_with_fill(st.accent)
            .iter()
            .all(|r| r.rect.width() <= 2.0),
        "акцентом залита только метка выбора 2 px"
    );
    let after = s.frame(esc());
    assert!(lines(&after, st.accent).is_empty());
    let _ = s.frame(ev::release(at(b, 0.9), Modifiers::NONE));
    assert!(s.reorders.is_empty());
    assert!(is_idle(&s.quiet()));
    // Сброс в панели — один кадр и простой.
    let _ = s.drag_rows(T, "Обзор", T, "Ветка", 0.1);
    assert!(s.last().reorder.is_some());
    assert!(is_idle(&s.quiet()));
}
