//! Перетаскивание порядка в `Sidebar`.

use super::*;
use egui::StrokeKind;
use egui_nav::{Group, Item, NavMode};

const T: Role = Role::TreeItem;

/// «Г»: А, Б (перетаскиваемые), В (нет), контейнер «Папка» › «Лист»,
/// выключенный «Выкл», «Нет» (не принимает сброс); «Д»: Е; закреплённый
/// низ — «Настройки». Перетаскиваемы все, кроме В (и группы — по `groups`).
fn nav_with(groups: bool, pinned: bool) -> Nav<Act> {
    Nav::new()
        .group(
            Group::new("Г")
                .draggable(groups)
                .item(Item::new("А", Act::A).draggable(true))
                .item(Item::new("Б", Act::B).draggable(true))
                .item(Item::new("В", Act::C))
                .item(
                    Item::container("Папка")
                        .draggable(true)
                        .child(Item::new("Лист", Act::Leaf).draggable(true)),
                )
                .item(Item::new("Выкл", Act::Off).draggable(true).enabled(false))
                .item(
                    Item::new("Нет", Act::No)
                        .draggable(true)
                        .accepts_drop(false),
                ),
        )
        .group(
            Group::new("Д")
                .draggable(groups)
                .item(Item::new("Е", Act::E).draggable(true)),
        )
        .pinned_bottom(
            Group::new("")
                .draggable(pinned)
                .item(Item::new("Настройки", Act::Settings).draggable(true)),
        )
}

fn nav() -> Nav<Act> {
    nav_with(false, false)
}

fn on() -> Sidebar {
    Sidebar::new("t").reorder(true)
}

#[test]
fn reorder_off_by_default_changes_nothing() {
    // Всё помечено перетаскиваемым, но у вида `reorder` не включён.
    let mut s = Stand::sidebar(nav_with(true, true), Sidebar::new("t"));
    // Близнец без флагов перетаскивания: рисунок должен совпасть.
    let plain = Nav::new()
        .group(
            Group::new("Г")
                .item(Item::new("А", Act::A))
                .item(Item::new("Б", Act::B))
                .item(Item::new("В", Act::C))
                .item(Item::container("Папка").child(Item::new("Лист", Act::Leaf)))
                .item(Item::new("Выкл", Act::Off).enabled(false))
                .item(Item::new("Нет", Act::No)),
        )
        .group(Group::new("Д").item(Item::new("Е", Act::E)))
        .pinned_bottom(Group::new("").item(Item::new("Настройки", Act::Settings)));
    let mut twin = Stand::sidebar(plain, Sidebar::new("t"));

    let out = s.frame(vec![]);
    let (a, e, g) = (rect(&out, T, "А"), rect(&out, T, "Е"), rect(&out, T, "Г"));
    for (from, to) in [(a.center(), at(e, 0.9)), (at(g, 0.5), at(e, 0.1))] {
        let held = s.hold(from, to);
        let twin_held = twin.hold(from, to);
        assert!(no_payload(&s), "без reorder перетаскивание не начинается");
        // Строки не чувствуют перетаскивания: egui тащит то же, что у
        // близнеца без флагов.
        assert_eq!(s.rig.ctx().dragged_id(), None);
        assert_eq!(twin.rig.ctx().dragged_id(), None);
        assert!(!grabbing(&held));
        assert_eq!(held.texts(), twin_held.texts());
        assert_eq!(held.rects(), twin_held.rects());
        assert_eq!(held.flat().len(), twin_held.flat().len());
        let rel = s.frame(ev::release(to, Modifiers::NONE));
        let twin_rel = twin.frame(ev::release(to, Modifiers::NONE));
        assert!(s.last().reorder.is_none());
        assert_eq!(rel.repaint_delay(), twin_rel.repaint_delay());
        assert_eq!(rel.rects(), twin_rel.rects());
    }
    assert!(s.reorders.is_empty());
    assert_eq!(s.state.selected(), None);
    // Прежний поток: клик выбирает.
    let _ = s.frame(ev::click(rect(&out, T, "Б").center(), Modifiers::NONE));
    assert_eq!(s.state.selected(), Some(&id("Г/Б")));
    assert_eq!(s.actions, vec![Act::B]);
}

#[test]
fn drag_item_before_after_returns_reorder_and_keeps_selection() {
    let mut s = Stand::sidebar(nav(), on());
    let out = s.frame(vec![]);
    let _ = s.frame(ev::click(rect(&out, T, "В").center(), Modifiers::NONE));
    let changed = s.changed;
    let state = s.state.clone();

    let rel = s.drag_rows(T, "А", T, "Б", 0.8);
    assert_eq!(
        s.last().reorder,
        Some(reorder("Г/А", "Г/Б", DropPosition::After))
    );
    assert!(!s.last().selected_changed && s.last().action.is_none());
    // Следующий кадр (его просит сам egui после ввода) покажет порядок,
    // применённый приложением.
    assert_eq!(rel.repaint_delay(), Duration::ZERO);
    // Между группами.
    let _ = s.drag_rows(T, "Е", T, "А", 0.1);
    assert_eq!(
        s.last().reorder,
        Some(reorder("Д/Е", "Г/А", DropPosition::Before))
    );
    // Ровно по одному сообщению на сброс; выбор и раскрытие те же.
    assert_eq!(s.reorders.len(), 2);
    assert_eq!(s.state, state);
    assert_eq!(s.changed, changed);
    assert_eq!(s.actions, vec![Act::C]);
}

#[test]
fn drag_into_container_only() {
    let mut s = Stand::sidebar(nav(), on());
    let _ = s.drag_rows(T, "А", T, "Папка", 0.5);
    assert_eq!(
        s.last().reorder,
        Some(reorder("Г/А", "Г/Папка", DropPosition::Into))
    );
    // Середина обычного пункта — не `Into`.
    let _ = s.drag_rows(T, "А", T, "Е", 0.45);
    assert_eq!(
        s.last().reorder,
        Some(reorder("Г/А", "Д/Е", DropPosition::Before))
    );
    let _ = s.drag_rows(T, "А", T, "Е", 0.55);
    assert_eq!(
        s.last().reorder.as_ref().map(|r| r.position),
        Some(DropPosition::After)
    );
    // Заголовок группы — `Into` группы.
    let _ = s.drag_rows(T, "А", T, "Д", 0.1);
    assert_eq!(
        s.last().reorder,
        Some(reorder("Г/А", "Д", DropPosition::Into))
    );
    assert!(s.reorders.iter().all(|r| r.position != DropPosition::Into
        || r.target == id("Г/Папка")
        || r.target == id("Д")));
}

#[test]
fn moving_container_into_its_own_child_is_rejected() {
    let mut s = Stand::sidebar(nav(), on());
    s.state.set_open(&id("Г/Папка"), true);
    let _ = s.drag_rows(T, "Папка", T, "Лист", 0.5);
    assert_eq!(s.last().reorder, None);
    let _ = s.drag_rows(T, "Папка", T, "Папка", 0.9);
    assert_eq!(s.last().reorder, None, "на себя");
    assert!(s.reorders.is_empty());
}

#[test]
fn non_draggable_item_cannot_be_dragged() {
    let mut s = Stand::sidebar(nav(), on());
    let out = s.frame(vec![]);
    for from in ["В", "Выкл", "Г"] {
        let held = s.hold(rect(&out, T, from).center(), at(rect(&out, T, "Б"), 0.9));
        assert!(no_payload(&s), "{from} не перетаскивается");
        assert!(!grabbing(&held), "{from}");
        assert!(lines(&held, style().accent).is_empty(), "{from}");
        let _ = s.frame(ev::release(at(rect(&out, T, "Б"), 0.9), Modifiers::NONE));
    }
    assert!(s.reorders.is_empty());
    // Флаги без `reorder(true)` у вида — тоже ничего (см. первый тест).
}

#[test]
fn accepts_drop_false_is_not_a_target() {
    let mut s = Stand::sidebar(nav(), on());
    for f in [0.1, 0.5, 0.9] {
        let _ = s.drag_rows(T, "А", T, "Нет", f);
        assert_eq!(s.last().reorder, None, "Нет, доля {f}");
        let _ = s.drag_rows(T, "А", T, "Выкл", f);
        assert_eq!(s.last().reorder, None, "выключенный, доля {f}");
    }
    assert!(s.reorders.is_empty());
    // «Нет» сам перетаскивается: флаг только о приёме.
    let _ = s.drag_rows(T, "Нет", T, "А", 0.1);
    assert_eq!(
        s.last().reorder,
        Some(reorder("Г/Нет", "Г/А", DropPosition::Before))
    );
}

#[test]
fn esc_cancels_drag() {
    let mut s = Stand::sidebar(nav(), on());
    let out = s.frame(vec![]);
    let (a, b) = (rect(&out, T, "А"), rect(&out, T, "Б"));
    let state = s.state.clone();
    let held = s.hold(a.center(), at(b, 0.9));
    assert!(!lines(&held, style().accent).is_empty(), "отметка до Esc");
    let after_esc = s.frame(esc());
    assert!(
        lines(&after_esc, style().accent).is_empty(),
        "Esc убрал отметку"
    );
    assert_ne!(
        text_color(&after_esc, "А"),
        style().fg_dim,
        "строка больше не приглушена"
    );
    assert!(no_payload(&s));
    let _ = s.frame(vec![Event::PointerMoved(at(b, 0.8))]);
    let _ = s.frame(ev::release(at(b, 0.8), Modifiers::NONE));
    assert!(s.reorders.is_empty());
    assert_eq!(s.state, state);
    assert!(s.actions.is_empty());
    // Следующий жест работает как обычно.
    let _ = s.drag_rows(T, "А", T, "Б", 0.9);
    assert_eq!(
        s.last().reorder,
        Some(reorder("Г/А", "Г/Б", DropPosition::After))
    );
}

fn text_color(out: &FrameOutput, text: &str) -> Color32 {
    common::text_color(out, text)
}

#[test]
fn drop_indicator_is_a_line_inside_the_row_band_no_accent_fill() {
    let mut s = Stand::sidebar(nav(), on());
    let st = style();
    let out = s.frame(vec![]);
    let (a, b, p) = (
        rect(&out, T, "А"),
        rect(&out, T, "Б"),
        rect(&out, T, "Папка"),
    );

    let held = s.hold(a.center(), at(b, 0.9));
    let ls = lines(&held, st.accent);
    assert_eq!(ls.len(), 1, "одна линия: {ls:?}");
    let (p0, p1, w) = ls[0];
    assert_eq!(w, 2.0);
    assert_eq!(p0.y, p1.y, "горизонтальная");
    // Толщина 2 px целиком внутри полосы строки, у её нижнего края.
    assert!(
        p0.y - w / 2.0 >= b.top() && p0.y + w / 2.0 <= b.bottom(),
        "{p0:?} в {b:?}"
    );
    assert!(p0.y > b.center().y);
    assert!(p0.x >= b.left() && p1.x <= b.right());
    assert!(
        held.rects_with_fill(st.accent).is_empty(),
        "никакой заливки акцентом"
    );
    assert!(grabbing(&held));
    assert_eq!(
        text_color(&held, "А"),
        st.fg_dim,
        "перетаскиваемая строка приглушена"
    );
    let _ = s.frame(ev::release(at(b, 0.9), Modifiers::NONE));

    // `Into`: обводка 1 px внутри строки контейнера, без заливки.
    let held = s.hold(a.center(), at(p, 0.5));
    assert!(lines(&held, st.accent).is_empty());
    let os = outlines(&held, st.accent);
    assert_eq!(os.len(), 1, "{os:?}");
    assert_eq!(os[0].stroke.width, 1.0);
    assert_eq!(os[0].stroke_kind, StrokeKind::Inside);
    assert_eq!(os[0].fill, Color32::TRANSPARENT);
    assert!(common::inside(p, os[0].rect));
    assert!(held.rects_with_fill(st.accent).is_empty());
    // Над недопустимой целью отметки нет.
    let _ = s.frame(vec![Event::PointerMoved(at(rect(&out, T, "Нет"), 0.5))]);
    let over_bad = s.frame(vec![Event::PointerMoved(at(rect(&out, T, "Нет"), 0.6))]);
    assert!(lines(&over_bad, st.accent).is_empty());
    assert!(outlines(&over_bad, st.accent).is_empty());
    let _ = s.frame(ev::release(at(rect(&out, T, "Нет"), 0.6), Modifiers::NONE));
    // Сообщён только первый сброс (на «Б»).
    assert_eq!(s.reorders, vec![reorder("Г/А", "Г/Б", DropPosition::After)]);
}

#[test]
fn group_reorder_requires_group_draggable() {
    let mut s = Stand::sidebar(nav(), on());
    let _ = s.drag_rows(T, "Д", T, "Г", 0.1);
    assert_eq!(s.last().reorder, None, "группы без draggable");
    assert!(no_payload(&s));

    let mut s = Stand::sidebar(nav_with(true, false), on());
    let _ = s.drag_rows(T, "Д", T, "Г", 0.1);
    assert_eq!(
        s.last().reorder,
        Some(reorder("Д", "Г", DropPosition::Before))
    );
    // Над пунктом чужой группы — по половине полосы группы, без `Into`.
    let _ = s.drag_rows(T, "Г", T, "Е", 0.9);
    assert_eq!(
        s.last().reorder,
        Some(reorder("Г", "Д", DropPosition::After))
    );
    let _ = s.drag_rows(T, "Д", T, "Папка", 0.5);
    assert_eq!(
        s.last()
            .reorder
            .as_ref()
            .map(|r| (r.target.as_str(), r.position)),
        Some(("Г", DropPosition::After))
    );
    // Закреплённая группа — не цель для групп.
    let _ = s.drag_rows(T, "Д", T, "Настройки", 0.5);
    assert_eq!(s.last().reorder, None);
}

#[test]
fn pinned_group_items_join_only_with_pinned_group_draggable() {
    let mut s = Stand::sidebar(nav(), on());
    let _ = s.drag_rows(T, "А", T, "Настройки", 0.1);
    assert_eq!(s.last().reorder, None, "закреплённый пункт — не цель");
    let _ = s.drag_rows(T, "Настройки", T, "А", 0.1);
    assert_eq!(s.last().reorder, None, "и не источник");

    let mut s = Stand::sidebar(nav_with(false, true), on());
    let _ = s.drag_rows(T, "А", T, "Настройки", 0.1);
    assert_eq!(
        s.last().reorder,
        Some(reorder("Г/А", "/Настройки", DropPosition::Before))
    );
    let _ = s.drag_rows(T, "Настройки", T, "Б", 0.9);
    assert_eq!(
        s.last().reorder,
        Some(reorder("/Настройки", "Г/Б", DropPosition::After))
    );
}

#[test]
fn idle_after_drop_asks_no_repaint() {
    let mut s = Stand::sidebar(nav(), on());
    let out = s.frame(vec![]);
    let (a, b) = (rect(&out, T, "А"), rect(&out, T, "Б"));
    let _ = s.hold(a.center(), at(b, 0.9));
    // Зажатая кнопка без движения — кадров не просит.
    assert!(is_idle(&s.quiet()));
    let _ = s.frame(ev::release(at(b, 0.9), Modifiers::NONE));
    assert!(s.last().reorder.is_some());
    assert!(is_idle(&s.quiet()), "после сброса — простой");
    assert!(no_payload(&s));
    // Сброс мимо цели и отмена Esc — тоже простой.
    let _ = s.drag(a.center(), at(rect(&out, T, "Нет"), 0.5));
    assert!(is_idle(&s.quiet()));
    let _ = s.hold(a.center(), at(b, 0.9));
    let _ = s.frame(esc());
    let _ = s.frame(ev::release(at(b, 0.9), Modifiers::NONE));
    assert!(is_idle(&s.quiet()));
}

#[test]
fn drag_threshold_click_still_selects() {
    let mut s = Stand::sidebar(nav(), on());
    let out = s.frame(vec![]);
    let a = rect(&out, T, "А");
    // Сдвиг меньше порога egui — это клик.
    let _ = s.frame(ev::press(a.center(), Modifiers::NONE));
    let _ = s.frame(vec![Event::PointerMoved(a.center() + egui::vec2(2.0, 1.0))]);
    let _ = s.frame(ev::release(
        a.center() + egui::vec2(2.0, 1.0),
        Modifiers::NONE,
    ));
    assert_eq!(s.state.selected(), Some(&id("Г/А")));
    assert_eq!(s.actions, vec![Act::A]);
    assert!(s.reorders.is_empty() && no_payload(&s));
    // Обычный клик по перетаскиваемому контейнеру раскрывает его.
    let _ = s.frame(ev::click(rect(&out, T, "Папка").center(), Modifiers::NONE));
    assert!(s.state.is_open(&id("Г/Папка")));
}

#[test]
fn reorder_works_on_mini_rail_rows() {
    let mut s = Stand::sidebar(nav(), on());
    s.state.set_mode("t", NavMode::Mini);
    for _ in 0..30 {
        let _ = s.frame(vec![]);
    }
    let _ = s.drag_rows(T, "А", T, "Е", 0.9);
    assert_eq!(
        s.last().reorder,
        Some(reorder("Г/А", "Д/Е", DropPosition::After))
    );
}

#[test]
fn vanished_moved_item_cancels_silently() {
    let mut s = Stand::sidebar(nav(), on());
    let out = s.frame(vec![]);
    let (a, b) = (rect(&out, T, "А"), rect(&out, T, "Б"));
    let _ = s.hold(a.center(), at(b, 0.9));
    // Приложение убрало перетаскиваемый пункт посреди жеста.
    s.nav.groups[0].items.remove(0);
    let held = s.frame(vec![Event::PointerMoved(at(b, 0.8))]);
    assert!(lines(&held, style().accent).is_empty());
    assert!(no_payload(&s));
    let _ = s.frame(ev::release(at(b, 0.8), Modifiers::NONE));
    assert!(s.reorders.is_empty());
    assert!(is_idle(&s.quiet()));
}

#[test]
fn hostile_navs_with_reorder_on_do_not_panic() {
    // Пустой `Nav`, один пункт, ничего перетаскиваемого.
    let mut s = Stand::sidebar(Nav::new(), on());
    let _ = s.drag(pos2(20.0, 20.0), pos2(20.0, 120.0));
    assert!(s.reorders.is_empty());
    let one = Nav::new().group(Group::new("Г").item(Item::new("А", Act::A).draggable(true)));
    let mut s = Stand::sidebar(one, on());
    let _ = s.drag_rows(T, "А", T, "А", 0.9);
    let _ = s.drag_rows(T, "А", T, "Г", 0.5);
    assert_eq!(s.reorders, vec![reorder("Г/А", "Г", DropPosition::Into)]);
    let mut s = Stand::sidebar(
        Nav::new().group(
            Group::new("Г")
                .item(Item::new("А", Act::A))
                .item(Item::new("Б", Act::B)),
        ),
        on(),
    );
    let _ = s.drag_rows(T, "А", T, "Б", 0.9);
    assert!(s.reorders.is_empty() && no_payload(&s));
}

#[test]
fn autoscroll_near_the_edge_while_dragging_then_idle_at_the_limit() {
    let mut g = Group::new("Г");
    for i in 0..30u8 {
        g = g.item(Item::new(format!("П{i}"), Act::Many(i)).draggable(true));
    }
    let mut s = Stand::new(
        Nav::new().group(g),
        [320.0, 240.0],
        View::Sidebar(on().style(style())),
    );
    let out = s.frame(vec![]);
    let first = rect(&out, T, "П0");
    let bottom = s.rig.screen_rect().bottom() - 3.0;
    let _ = s.hold(first.center(), pos2(first.center().x, bottom));
    // Первый кадр после ввода просит сам egui; второй — уже прокрутка.
    let moved = s.quiet();
    assert!(!is_idle(&moved), "у края прокрутка просит кадры");
    let mut out = moved;
    for _ in 0..400 {
        out = s.frame(vec![]);
        if is_idle(&out) {
            break;
        }
    }
    assert!(is_idle(&out), "у предела прокрутки кадров не просит");
    assert!(
        rect(&out, T, "П0").top() < first.top(),
        "список прокрутился"
    );
    let _ = s.frame(ev::release(pos2(first.center().x, bottom), Modifiers::NONE));
    assert_eq!(
        s.last().reorder,
        Some(reorder("Г/П0", "Г/П29", DropPosition::After))
    );
}

#[test]
fn into_mark_is_not_hidden_by_the_focus_ring_of_the_target() {
    let mut s = Stand::sidebar(nav(), on());
    let st = style();
    let out = s.frame(vec![]);
    // Фокус в панели, затем клик по контейнеру переносит фокус на него.
    let _ = s.frame(ev::key(Key::Tab, Modifiers::NONE));
    let _ = s.frame(ev::click(rect(&out, T, "Папка").center(), Modifiers::NONE));
    let out = s.quiet();
    let p = rect(&out, T, "Папка");
    let ring = outlines(&out, st.accent);
    assert_eq!(ring.len(), 1, "кольцо фокуса на «Папка»: {ring:?}");
    assert!(common::inside(p, ring[0].rect));

    // Пока идёт перетаскивание, кольца фокуса нет — видна только рамка `Into`.
    let held = s.hold(rect(&out, T, "А").center(), at(p, 0.5));
    let os = outlines(&held, st.accent);
    assert_eq!(os.len(), 1, "{os:?}");
    assert!(common::inside(p, os[0].rect));
    // Над другой целью (линия) рамки нет вовсе — значит, кольцо скрыто.
    let over_b = s.frame(vec![Event::PointerMoved(at(rect(&out, T, "Б"), 0.9))]);
    assert!(
        outlines(&over_b, st.accent).is_empty(),
        "кольцо фокуса скрыто"
    );
    let _ = s.frame(vec![Event::PointerMoved(at(p, 0.5))]);
    let _ = s.frame(ev::release(at(p, 0.5), Modifiers::NONE));
    assert_eq!(
        s.last().reorder,
        Some(reorder("Г/А", "Г/Папка", DropPosition::Into))
    );
    // После сброса кольцо фокуса снова на месте — одна обводка.
    let after = s.quiet();
    let os = outlines(&after, st.accent);
    assert_eq!(os.len(), 1, "{os:?}");
    assert!(common::inside(rect(&after, T, "Папка"), os[0].rect));

    // После отмены Esc кольцо не скрыто: оно есть ровно тогда, когда фокус
    // ещё у строки (сам egui в кадре Esc снимает фокус).
    let _ = s.hold(rect(&after, T, "А").center(), at(p, 0.5));
    let _ = s.frame(esc());
    let _ = s.frame(ev::release(at(p, 0.5), Modifiers::NONE));
    let after = s.quiet();
    let focused = s.rig.ctx().memory(|m| m.focused()).is_some();
    assert_eq!(outlines(&after, st.accent).len(), usize::from(focused));
    // Фокус снова в панели (Tab) — кольцо рисуется, перетаскивания нет.
    let after = s.frame(ev::key(Key::Tab, Modifiers::NONE));
    assert!(s.rig.ctx().memory(|m| m.focused()).is_some());
    assert_eq!(outlines(&after, st.accent).len(), 1);
}
