//! Тесты ядра движка: страницы, фильтр, кадр, команды, строка состояния.

use super::command::{Command, apply};
use super::events::RadialEvent;
use super::frame::{
    Frame, FrameInput, ItemKind, StatusLive, StatusTitle, Target, TargetKey, status,
};
use crate::model::{Child, Node, Radial, RadialId, Selection};
use crate::state::RadialState;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    N(usize),
    Child,
}

const LABELS: [&str; 10] = [
    "Обзор",
    "Карта",
    "Бой",
    "Склад",
    "Почта",
    "Задачи",
    "Лог",
    "Цель",
    "Опции",
    "Помощь",
];

/// Десять узлов-действий с явными id `n0..n9`.
fn ten() -> Radial<'static, Act> {
    let mut r = Radial::new();
    for (i, l) in LABELS.iter().enumerate() {
        r.push(Node::new(*l, Act::N(i)).id(("n", i)));
    }
    r
}

fn nid(i: usize) -> RadialId {
    RadialId::new(("n", i))
}

fn build(
    f: &mut Frame,
    r: &Radial<'_, Act>,
    st: &mut RadialState,
    cap: usize,
    q: &str,
) -> Vec<RadialEvent<Act>> {
    let mut ev = Vec::new();
    f.build(r, st, &FrameInput::new(cap, q), &mut ev);
    ev
}

fn inp(mode: Selection) -> FrameInput<'static> {
    FrameInput::new(8, "").with_selection(mode)
}

fn key(f: &Frame, t: Target) -> TargetKey {
    t.key(f).expect("цель в кадре")
}

fn node_ids(f: &Frame) -> Vec<Option<RadialId>> {
    f.items.iter().map(|it| it.id).collect()
}

#[test]
fn pages_cycle_and_last_page_node_is_back_to_start() {
    let r = ten();
    let mut st = RadialState::default();
    let mut f = Frame::default();
    // Вместимость 4: по 3 узла + циклический; 10 узлов -> 4 страницы (3,3,3,1).
    assert!(build(&mut f, &r, &mut st, 4, "").is_empty());
    assert_eq!(f.pages.count(), 4);
    assert_eq!(f.items.len(), 4);
    assert_eq!(
        node_ids(&f)[..3],
        [Some(nid(0)), Some(nid(1)), Some(nid(2))]
    );
    assert_eq!(
        f.items[3].kind,
        ItemKind::Nav {
            target: 1,
            back_to_start: false,
            matches_elsewhere: 0
        }
    );
    assert_eq!(f.items[3].id, None);

    let mut ev = Vec::new();
    for want in 1..4 {
        ev.clear();
        let nav = f.items.len() - 1;
        assert!(apply(
            Command::Activate(key(&f, Target::Slot(nav))),
            &r,
            &f,
            &mut st,
            &inp(Selection::Persistent),
            &mut ev
        ));
        assert_eq!(ev, [RadialEvent::PageChanged(want)]);
        assert_eq!(st.page, want);
        assert!(build(&mut f, &r, &mut st, 4, "").is_empty());
    }
    // Последняя страница: один узел и «К началу».
    assert_eq!(node_ids(&f), [Some(nid(9)), None]);
    assert_eq!(
        f.items[1].kind,
        ItemKind::Nav {
            target: 0,
            back_to_start: true,
            matches_elsewhere: 0
        }
    );
    ev.clear();
    apply(
        Command::NextPage,
        &r,
        &f,
        &mut st,
        &inp(Selection::Persistent),
        &mut ev,
    );
    assert_eq!(ev, [RadialEvent::PageChanged(0)]);
    assert_eq!(st.page, 0);

    // Узлов не больше вместимости — одна страница без циклического узла.
    let mut st = RadialState::default();
    build(&mut f, &r, &mut st, 10, "");
    assert_eq!(f.pages.count(), 1);
    assert_eq!(f.items.len(), 10);
    assert!(f.items.iter().all(|it| it.id.is_some()));
    ev.clear();
    assert!(!apply(
        Command::NextPage,
        &r,
        &f,
        &mut st,
        &inp(Selection::Persistent),
        &mut ev
    ));
    assert!(ev.is_empty());
}

#[test]
fn filter_is_case_insensitive_unicode_and_matches_children() {
    let r = Radial::new()
        .node(Node::new("Обзор", Act::N(0)).id("ov"))
        .node(
            Node::container("Карта")
                .id("map")
                .child(Child::new("СВОДКА", Act::Child).id("sum"))
                .child(Child::new("Слои", Act::Child).id("layers")),
        )
        .node(Node::new("Ärger", Act::N(2)).id("ae"));
    let mut st = RadialState::default();
    let mut f = Frame::default();

    build(&mut f, &r, &mut st, 8, "ОБЗ");
    assert!(f.filter_active);
    assert!(f.items[0].flags.matched && !f.items[0].flags.dimmed);
    assert!(!f.items[1].flags.matched && f.items[1].flags.dimmed);
    assert!(f.items[2].flags.dimmed);

    build(&mut f, &r, &mut st, 8, "äRG");
    assert!(f.items[2].flags.matched);
    assert_eq!(f.match_count, 1);

    // Совпадение у ребёнка подсвечивает родителя и чип.
    st.set_open(Some(RadialId::new("map")));
    build(&mut f, &r, &mut st, 8, "свод");
    let map = f.items[1].flags;
    assert!(map.matched && map.child_matched && !map.dimmed);
    assert_eq!(f.chips.len(), 2);
    assert!(f.chips[0].flags.matched && !f.chips[0].flags.dimmed);
    assert!(!f.chips[1].flags.matched && f.chips[1].flags.dimmed);
    assert_eq!(f.first_match, Some(RadialId::new("sum")));

    // Пробелы по краям не считаются, пустая строка — фильтра нет.
    build(&mut f, &r, &mut st, 8, "   ");
    assert!(!f.filter_active);
    assert!(
        f.items
            .iter()
            .all(|it| !it.flags.dimmed && !it.flags.matched)
    );
    build(&mut f, &r, &mut st, 8, " карта ");
    assert!(f.items[1].flags.matched && !f.items[1].flags.child_matched);
}

#[test]
fn filter_on_other_page_autojumps_and_emits_page_changed_once() {
    let r = ten();
    let mut st = RadialState::default();
    let mut f = Frame::default();
    assert!(build(&mut f, &r, &mut st, 4, "").is_empty());

    // «Цель» — узел 7, страница 2 (по 3 узла).
    let ev = build(&mut f, &r, &mut st, 4, "цель");
    assert_eq!(ev, [RadialEvent::PageChanged(2)]);
    assert_eq!(st.page, 2);
    assert_eq!(f.page, 2);
    assert_eq!(f.items[1].id, Some(nid(7)));
    assert!(f.items[1].flags.matched);

    // Повтор того же кадра — без событий.
    assert!(build(&mut f, &r, &mut st, 4, "цель").is_empty());
    assert_eq!(st.page, 2);

    // Пользователь ушёл на страницу без совпадений — назад не тянет.
    st.set_page(0);
    assert!(build(&mut f, &r, &mut st, 4, "цель").is_empty());
    assert_eq!(st.page, 0);
    // Циклический узел несёт число совпадений на других страницах.
    assert_eq!(
        f.items[3].kind,
        ItemKind::Nav {
            target: 1,
            back_to_start: false,
            matches_elsewhere: 1
        }
    );

    // Совпадение на текущей странице — перехода нет, даже если есть и дальше.
    let ev = build(&mut f, &r, &mut st, 4, "о");
    assert!(ev.is_empty(), "{ev:?}");
    assert_eq!(st.page, 0);
}

#[test]
fn first_match_is_first_in_visible_order() {
    let r = Radial::new()
        .node(Node::new("x0 выкл", Act::N(0)).id("x0").enabled(false))
        .node(Node::new("x1 скрыт", Act::N(1)).id("x1").visible(false))
        .node(
            Node::container("бета")
                .id("b")
                .child(Child::new("скрытый x", Act::Child).id("bh").visible(false))
                .child(Child::new("x2", Act::Child).id("b2")),
        )
        .node(Node::new("x3", Act::N(3)).id("x3"));
    let mut st = RadialState::default();
    let mut f = Frame::default();
    build(&mut f, &r, &mut st, 8, "X");
    // Выключенный подсвечен, но первым совпадением не считается; скрытые
    // не участвуют; ребёнок «беты» раньше следующего узла.
    assert_eq!(f.first_match, Some(RadialId::new("b2")));
    assert_eq!(f.visible.len(), 3);
    assert!(f.items[0].flags.matched && !f.items[0].flags.enabled);
    assert_eq!(f.match_count, 3);

    build(&mut f, &r, &mut st, 8, "x3");
    assert_eq!(f.first_match, Some(RadialId::new("x3")));
    build(&mut f, &r, &mut st, 8, "");
    assert_eq!(f.first_match, None);
}

#[test]
fn empty_filter_result_flagged_for_status_line() {
    let r = ten();
    let mut st = RadialState::default();
    let mut f = Frame::default();
    let ev = build(&mut f, &r, &mut st, 4, "zzz");
    assert!(ev.is_empty(), "без совпадений страница не меняется");
    assert!(f.filter_active && f.nothing_found);
    assert_eq!(f.match_count, 0);
    assert_eq!(f.first_match, None);
    assert!(f.items.iter().all(|it| it.flags.dimmed));
    let s = status(&r, &f, None);
    assert_eq!(s.live, StatusLive::NothingFound);

    build(&mut f, &r, &mut st, 4, "");
    assert!(!f.filter_active && !f.nothing_found);
    assert_eq!(status(&r, &f, None).live, StatusLive::None);
}

#[test]
fn membership_change_with_open_chip_drops_open_if_node_gone() {
    let with_mode = |extra: bool| {
        let mut r = Radial::new();
        for (i, l) in LABELS.iter().enumerate().take(5) {
            r.push(Node::new(*l, Act::N(i)).id(("n", i)));
        }
        r.push(
            Node::container("Режим")
                .id("mode")
                .child(Child::new("Атака", Act::Child).id("atk"))
                .child(Child::toggle("Щит", true).id("shield")),
        );
        if extra {
            r.push(Node::new("Цель", Act::N(9)).id(("n", 9)));
        }
        r
    };
    let mut st = RadialState::default();
    let mut f = Frame::default();

    // Режим на странице 1 (вместимость 4: по 3 узла).
    let r = with_mode(true);
    st.set_page(1);
    st.set_open(Some(RadialId::new("mode")));
    st.select(RadialId::new("atk"));
    assert!(build(&mut f, &r, &mut st, 4, "").is_empty());
    assert_eq!(f.chips.len(), 2);
    assert_eq!(f.open_slot, Some(2));
    assert!(f.items[2].flags.open && f.items[2].flags.child_selected);
    assert!(f.chips[0].flags.selected);

    // Состав сменился: узла «Режим» нет — раскрытие и выбор ребёнка сброшены,
    // чипов нет.
    let mut r2 = Radial::new();
    for (i, l) in LABELS.iter().enumerate().take(7) {
        r2.push(Node::new(*l, Act::N(i)).id(("n", i)));
    }
    assert!(build(&mut f, &r2, &mut st, 4, "").is_empty());
    assert_eq!(st.open, None);
    assert_eq!(st.selected, None);
    assert!(f.chips.is_empty());
    assert_eq!(f.open_slot, None);
    // Следующий кадр без изменений — без событий.
    assert!(build(&mut f, &r2, &mut st, 4, "").is_empty());

    // Открытый чип + фильтр с совпадением на другой странице: автопереход
    // закрывает чипы (узел не на текущей странице), но это не «пропажа».
    let r = with_mode(true);
    st.set_page(1);
    st.set_open(Some(RadialId::new("mode")));
    build(&mut f, &r, &mut st, 4, "");
    assert_eq!(f.chips.len(), 2);
    let ev = build(&mut f, &r, &mut st, 4, "цель");
    assert_eq!(ev, [RadialEvent::PageChanged(2)]);
    assert_eq!(st.open, None);
    assert!(f.chips.is_empty());

    // Узел скрыт приложением — чипы закрываются (показывать нечего).
    let mut r3 = with_mode(false);
    st.set_page(1);
    st.set_open(Some(RadialId::new("mode")));
    build(&mut f, &r3, &mut st, 4, "");
    assert_eq!(f.chips.len(), 2);
    r3 = {
        let mut r = Radial::new();
        for (i, l) in LABELS.iter().enumerate().take(5) {
            r.push(Node::new(*l, Act::N(i)).id(("n", i)));
        }
        r.push(
            Node::container("Режим")
                .id("mode")
                .visible(false)
                .child(Child::new("Атака", Act::Child).id("atk")),
        );
        r
    };
    build(&mut f, &r3, &mut st, 4, "");
    assert_eq!(st.open, None);
    assert!(f.chips.is_empty());

    // Все дети скрыты — раскрывать нечем.
    let r4 = Radial::new().node(
        Node::container("Режим")
            .id("mode")
            .child(Child::new("Атака", Act::Child).id("atk").visible(false)),
    );
    let mut st = RadialState::default();
    st.set_open(Some(RadialId::new("mode")));
    build(&mut f, &r4, &mut st, 4, "");
    assert_eq!(st.open, None);
    assert!(!f.items[0].flags.has_children);

    // Свёрнутая панель закрывает чипы, но это не «пропажа».
    let r = with_mode(false);
    let mut st = RadialState {
        collapsed: true,
        page: 1,
        ..RadialState::default()
    };
    st.set_open(Some(RadialId::new("mode")));
    build(&mut f, &r, &mut st, 4, "");
    assert_eq!(st.open, None);
    assert!(f.chips.is_empty() && f.collapsed);
}

#[test]
fn selection_semantics_per_mode_and_node_kind() {
    let r = Radial::new()
        .node(Node::new("Действие", Act::N(0)).id("act"))
        .node(Node::toggle("Автобой", false).id("tog"))
        .node(Node::stepper("Порог", 0.5, 0.0..=1.0, 0.25).id("step"))
        .node(Node::gauge("Цель", 0.3).id("gauge"))
        .node(
            Node::container("Режим")
                .id("box")
                .child(Child::new("Атака", Act::Child).id("atk")),
        )
        .node(
            Node::new("Обзор", Act::N(5))
                .id("ov")
                .child(Child::new("Сводка", Act::Child).id("sum")),
        )
        .node(Node::new("Выкл", Act::N(6)).id("off").enabled(false))
        .node(Node::stepper("Новый", f32::NAN, 0.0..=1.0, 0.25).id("nan"));
    let id = RadialId::new;

    for mode in [Selection::Persistent, Selection::Momentary, Selection::None] {
        let mut st = RadialState::default();
        let mut f = Frame::default();
        build(&mut f, &r, &mut st, 8, "");
        let mut ev = Vec::new();
        let act = |st: &mut RadialState, f: &Frame, t: Target, ev: &mut Vec<_>| {
            ev.clear();
            apply(Command::Activate(key(f, t)), &r, f, st, &inp(mode), ev)
        };

        // Действие: Action всегда; Selected и запись — по режиму.
        act(&mut st, &f, Target::Slot(0), &mut ev);
        match mode {
            Selection::Persistent => {
                assert_eq!(
                    ev,
                    [
                        RadialEvent::Action(Act::N(0)),
                        RadialEvent::Selected(id("act"))
                    ]
                );
                assert_eq!(st.selected_id(), Some(id("act")));
            }
            Selection::Momentary => {
                assert_eq!(
                    ev,
                    [
                        RadialEvent::Action(Act::N(0)),
                        RadialEvent::Selected(id("act"))
                    ]
                );
                assert_eq!(st.selected, None);
            }
            _ => {
                assert_eq!(ev, [RadialEvent::Action(Act::N(0))]);
                assert_eq!(st.selected, None);
            }
        }
        let sel = st.selected;

        // Переключатель, шаг, индикатор — без выбора.
        act(&mut st, &f, Target::Slot(1), &mut ev);
        assert_eq!(
            ev,
            [RadialEvent::Toggled {
                id: id("tog"),
                on: true
            }]
        );
        // Нажатие на шаг значения не меняет (только ←/→, колесо, AccessKit).
        assert!(!act(&mut st, &f, Target::Slot(2), &mut ev));
        assert!(ev.is_empty());
        let step = |st: &mut RadialState, f: &Frame, t: Target, delta: i32, ev: &mut Vec<_>| {
            ev.clear();
            let target = key(f, t);
            apply(Command::Step { target, delta }, &r, f, st, &inp(mode), ev)
        };
        step(&mut st, &f, Target::Slot(2), 1, &mut ev);
        assert_eq!(
            ev,
            [RadialEvent::Stepped {
                id: id("step"),
                value: 0.75
            }]
        );
        step(&mut st, &f, Target::Slot(2), -3, &mut ev);
        assert_eq!(
            ev,
            [RadialEvent::Stepped {
                id: id("step"),
                value: 0.0
            }],
            "значение зажато в диапазон"
        );
        act(&mut st, &f, Target::Slot(3), &mut ev);
        assert!(ev.is_empty());
        // Неизвестное значение шага: первый шаг — от min.
        step(&mut st, &f, Target::Slot(7), 1, &mut ev);
        assert_eq!(
            ev,
            [RadialEvent::Stepped {
                id: id("nan"),
                value: 0.25
            }]
        );
        assert_eq!(st.selected, sel);

        // Контейнер только раскрывает; повтор — сворачивает без события.
        act(&mut st, &f, Target::Slot(4), &mut ev);
        assert_eq!(ev, [RadialEvent::Opened(id("box"))]);
        assert_eq!(st.open_id(), Some(id("box")));
        assert_eq!(st.selected, sel);
        build(&mut f, &r, &mut st, 8, "");
        // Чип-действие: событие ребёнка, родитель остаётся раскрытым.
        act(&mut st, &f, Target::Chip(0), &mut ev);
        assert_eq!(ev[0], RadialEvent::Action(Act::Child));
        assert_eq!(st.open_id(), Some(id("box")));
        if mode == Selection::Persistent {
            assert_eq!(st.selected_id(), Some(id("atk")));
        }
        act(&mut st, &f, Target::Slot(4), &mut ev);
        assert!(ev.is_empty());
        assert_eq!(st.open, None);

        // Действие с детьми: Action + раскрытие (+ выбор по режиму).
        build(&mut f, &r, &mut st, 8, "");
        act(&mut st, &f, Target::Slot(5), &mut ev);
        assert_eq!(ev[0], RadialEvent::Action(Act::N(5)));
        assert_eq!(ev.last(), Some(&RadialEvent::Opened(id("ov"))));
        assert_eq!(st.open_id(), Some(id("ov")));
        assert_eq!(
            st.selected_id() == Some(id("ov")),
            mode == Selection::Persistent
        );

        // Выключенный узел поглощает без событий.
        let before = st.clone();
        assert!(!act(&mut st, &f, Target::Slot(6), &mut ev));
        assert!(ev.is_empty());
        assert_eq!(st, before);
    }
}

#[test]
fn collapse_and_close_commands() {
    let r = Radial::new().node(
        Node::container("Режим")
            .id("box")
            .child(Child::new("Атака", Act::Child).id("atk")),
    );
    let mut st = RadialState::default();
    let mut f = Frame::default();
    st.set_open(Some(RadialId::new("box")));
    build(&mut f, &r, &mut st, 8, "");
    let mut ev = Vec::new();
    assert!(apply(
        Command::CloseChips,
        &r,
        &f,
        &mut st,
        &inp(Selection::Persistent),
        &mut ev
    ));
    assert_eq!(st.open, None);
    assert!(!apply(
        Command::CloseChips,
        &r,
        &f,
        &mut st,
        &inp(Selection::Persistent),
        &mut ev
    ));
    st.set_open(Some(RadialId::new("box")));
    apply(
        Command::ToggleCollapse,
        &r,
        &f,
        &mut st,
        &inp(Selection::Persistent),
        &mut ev,
    );
    assert_eq!(ev, [RadialEvent::Collapsed(true)]);
    assert!(st.collapsed);
    assert_eq!(st.open, None, "сворачивание закрывает чипы");
    build(&mut f, &r, &mut st, 8, "");
    assert!(f.collapsed);
    ev.clear();
    apply(
        Command::ToggleCollapse,
        &r,
        &f,
        &mut st,
        &inp(Selection::Persistent),
        &mut ev,
    );
    assert_eq!(ev, [RadialEvent::Collapsed(false)]);
}

#[test]
fn status_line_title_and_live_text() {
    let r = Radial::new()
        .node(
            Node::new("Обзор", Act::N(0))
                .id("ov")
                .hint("Сводка по всему"),
        )
        .node(Node::toggle("Автобой", true).id("tog"))
        .node(Node::stepper("Порог", 0.5, 0.0..=1.0, 0.1).id("step"))
        .node(Node::gauge("Цель", 0.25).id("g"))
        .node(Node::new("a", Act::N(4)))
        .node(Node::new("b", Act::N(5)));
    let mut st = RadialState::default();
    let mut f = Frame::default();
    build(&mut f, &r, &mut st, 4, "");

    let s = status(&r, &f, None);
    assert_eq!(s.title, StatusTitle::None);
    let s = status(&r, &f, Some(Target::Slot(0)));
    assert_eq!(s.title, StatusTitle::Label("Обзор"));
    assert_eq!(s.hint, Some("Сводка по всему"));
    assert_eq!(s.live, StatusLive::None);
    let s = status(&r, &f, Some(Target::Slot(1)));
    assert_eq!(s.live, StatusLive::Toggle(true));
    let s = status(&r, &f, Some(Target::Slot(2)));
    assert_eq!(
        s.live,
        StatusLive::Value {
            value: Some(0.5),
            step: 0.1
        }
    );
    let s = status(&r, &f, Some(Target::Slot(3)));
    assert_eq!(s.title, StatusTitle::More { matches: 0 });

    // Без наведения — выбранный узел.
    st.select(RadialId::new("ov"));
    build(&mut f, &r, &mut st, 8, "");
    assert_eq!(status(&r, &f, None).title, StatusTitle::Label("Обзор"));
    assert_eq!(
        status(&r, &f, Some(Target::Slot(3))).live,
        StatusLive::Gauge(Some(0.25))
    );
    // Мусорная цель — как без наведения.
    assert_eq!(
        status(&r, &f, Some(Target::Chip(9))).title,
        StatusTitle::Label("Обзор")
    );
}

#[test]
fn frame_model_rebuild_reuses_buffers() {
    let r = ten();
    let mut st = RadialState::default();
    let mut f = Frame::default();
    build(&mut f, &r, &mut st, 4, "о");
    let caps = |f: &Frame| {
        (
            f.items.as_ptr(),
            f.items.capacity(),
            f.visible.as_ptr(),
            f.visible.capacity(),
            f.filter.buffers(),
        )
    };
    let before = caps(&f);
    let folds = f.filter.refolds();
    for _ in 0..3 {
        let ev = build(&mut f, &r, &mut st, 4, "о");
        assert!(ev.is_empty() && ev.capacity() == 0);
        assert_eq!(caps(&f), before);
    }
    assert_eq!(
        f.filter.refolds(),
        folds,
        "подписи не менялись — не свёрнуты заново"
    );

    // Новый `Radial` того же состава (новый кадр приложения) — тоже без пересборки.
    let r2 = ten();
    build(&mut f, &r2, &mut st, 4, "о");
    assert_eq!(f.filter.refolds(), folds);
    assert_eq!(caps(&f), before);
}

#[test]
fn lowercase_cache_does_not_allocate_per_frame() {
    // Смена строки фильтра подписи не трогает; смена подписи свёртывает заново
    // в те же буферы (подпись той же длины — память не растёт и не переезжает).
    let mut f = Frame::default();
    let mut st = RadialState::default();
    let r = ten();
    build(&mut f, &r, &mut st, 4, "цель");
    let b = f.filter.buffers();
    let folds = f.filter.refolds();
    build(&mut f, &r, &mut st, 4, "лог");
    assert_eq!(f.filter.refolds(), folds);
    assert_eq!(f.filter.buffers(), b);

    let mut r2 = Radial::new();
    for (i, l) in LABELS.iter().enumerate() {
        let l = if i == 3 { "Склон" } else { *l };
        r2.push(Node::new(l, Act::N(i)).id(("n", i)));
    }
    build(&mut f, &r2, &mut st, 4, "лог");
    assert_eq!(f.filter.refolds(), folds + 1);
    assert_eq!(f.filter.buffers(), b);
}

// ---------------------------------------------------------------------------
// Движок целиком: ключи целей, команды, попадание, закрытие чипов.
// ---------------------------------------------------------------------------

use super::Engine;
use crate::arrange::{Arrangement, HexRing, OrbitArrangement, Params, scaled_style};
use crate::geom::{self, Class, Shape};
use crate::style::RadialStyle;
use egui::{Pos2, Rect, Vec2, Visuals, pos2, vec2};

fn style480() -> RadialStyle {
    scaled_style(&RadialStyle::from_visuals(&Visuals::dark()), 480.0)
}

fn params(st: &RadialStyle) -> Params<'_> {
    Params {
        center: pos2(240.0, 240.0),
        diameter: 480.0,
        style: st,
        collapsed: false,
        chip_bounds: Rect::from_min_size(Pos2::ZERO, Vec2::splat(480.0)),
        list_bounds: Rect::from_min_size(Pos2::ZERO, Vec2::splat(480.0)),
        pan: Vec2::ZERO,
    }
}

/// Кадр движка: вместимость `cap`, фильтр `q`, команды `cmds`.
struct Run<'t> {
    arr: &'t dyn Arrangement,
    style: &'t RadialStyle,
    cap: usize,
}

impl Run<'_> {
    fn go(
        &self,
        e: &mut Engine,
        r: &Radial<'_, Act>,
        st: &mut RadialState,
        q: &str,
        cmds: &[Command],
    ) -> (bool, Vec<RadialEvent<Act>>) {
        let mut ev = Vec::new();
        let changed = e.run(
            self.arr,
            &params(self.style),
            r,
            st,
            &FrameInput::new(self.cap, q),
            cmds,
            &mut ev,
        );
        (changed, ev)
    }
}

/// Пять действий и контейнер «Режим» с тремя детьми.
fn with_box() -> Radial<'static, Act> {
    let mut r = Radial::new();
    for (i, l) in LABELS.iter().enumerate().take(5) {
        r.push(Node::new(*l, Act::N(i)).id(("n", i)));
    }
    r.push(
        Node::container("Режим")
            .id("box")
            .child(Child::new("Атака", Act::Child).id("atk"))
            .child(Child::toggle("Щит", true).id("shield"))
            .child(Child::new("Отход", Act::Child).id("back")),
    );
    r
}

#[test]
fn events_vec_does_not_allocate_when_empty() {
    // Кадры простоя через движок: события не пишутся, память не выделяется,
    // «состояние изменилось» не возвращается.
    let (style, r) = (style480(), ten());
    let run = Run {
        arr: &OrbitArrangement,
        style: &style,
        cap: 4,
    };
    let mut st = RadialState::default();
    let mut e = Engine::default();
    for q in ["", "", "о", "о"] {
        let (changed, ev) = run.go(&mut e, &r, &mut st, q, &[]);
        assert!(!changed, "q={q:?}");
        assert_eq!(ev.capacity(), 0, "q={q:?}");
    }
}

#[test]
fn pinned_key_survives_page_and_membership_change() {
    let r = ten();
    let mut st = RadialState::default();
    st.set_page(1);
    let mut f = Frame::default();
    build(&mut f, &r, &mut st, 4, "");
    // Нажатие закреплено на n4 (место 1 страницы 1).
    let k = key(&f, Target::Slot(1));
    assert_eq!(k, TargetKey::Node(nid(4)));
    assert_eq!(key(&f, Target::Slot(3)), TargetKey::Nav);
    assert_eq!(f.resolve_key(TargetKey::Nav), Some(Target::Slot(3)));
    assert_eq!(f.resolve_key(TargetKey::Hub), Some(Target::Hub));
    assert_eq!(Target::Slot(9).key(&f), None);

    // Страница сменилась до отпускания — ключ никуда не ведёт, команда пропадает.
    st.set_page(0);
    build(&mut f, &r, &mut st, 4, "");
    assert_eq!(f.resolve_key(k), None);
    let mut ev = Vec::new();
    let input = inp(Selection::Persistent);
    assert!(!apply(
        Command::Activate(k),
        &r,
        &f,
        &mut st,
        &input,
        &mut ev
    ));
    assert!(ev.is_empty());
    assert_eq!(st.selected, None);

    // Узел вставлен перед закреплённым — тот же узел на сдвинутом месте.
    let mut r2 = Radial::new();
    for (i, l) in LABELS.iter().enumerate() {
        if i == 3 {
            r2.push(Node::new("Новый", Act::N(99)).id("new"));
        }
        r2.push(Node::new(*l, Act::N(i)).id(("n", i)));
    }
    st.set_page(1);
    build(&mut f, &r2, &mut st, 4, "");
    assert_eq!(f.resolve_key(k), Some(Target::Slot(2)));
    assert!(apply(
        Command::Activate(k),
        &r2,
        &f,
        &mut st,
        &input,
        &mut ev
    ));
    assert_eq!(ev[0], RadialEvent::Action(Act::N(4)), "не сдвинутый сосед");

    // Узел удалён — никуда.
    let mut r3 = Radial::new();
    for (i, l) in LABELS.iter().enumerate().filter(|&(i, _)| i != 4) {
        r3.push(Node::new(*l, Act::N(i)).id(("n", i)));
    }
    build(&mut f, &r3, &mut st, 4, "");
    assert_eq!(f.resolve_key(k), None);

    // Чип — по id ребёнка.
    let rb = with_box();
    let mut st = RadialState::default();
    st.set_open(Some(RadialId::new("box")));
    build(&mut f, &rb, &mut st, 8, "");
    let kc = key(&f, Target::Chip(1));
    assert_eq!(kc, TargetKey::Chip(RadialId::new("shield")));
    assert_eq!(f.resolve_key(kc), Some(Target::Chip(1)));
}

#[test]
fn engine_run_applies_commands_on_fresh_frame() {
    let (style, r) = (style480(), ten());
    let run = Run {
        arr: &OrbitArrangement,
        style: &style,
        cap: 4,
    };
    let mut st = RadialState::default();
    let mut e = Engine::default();
    run.go(&mut e, &r, &mut st, "", &[]);
    assert_eq!(e.slots().len(), e.frame().items.len());

    // Две команды за кадр: «Ещё», затем узел следующей страницы — вторая
    // разрешается в пересобранном кадре.
    let cmds = [
        Command::Activate(TargetKey::Nav),
        Command::Activate(TargetKey::Node(nid(4))),
    ];
    let (changed, ev) = run.go(&mut e, &r, &mut st, "", &cmds);
    assert!(changed);
    assert_eq!(
        ev,
        [
            RadialEvent::PageChanged(1),
            RadialEvent::Action(Act::N(4)),
            RadialEvent::Selected(nid(4)),
        ]
    );
    assert_eq!(e.frame().page, 1);
    assert!(e.frame().items[1].flags.selected);
    // Следующий кадр без команд — простой.
    let (changed, ev) = run.go(&mut e, &r, &mut st, "", &[]);
    assert!(!changed && ev.is_empty());

    // Раскрытие видно в кадре того же вызова: чипы и их формы.
    let rb = with_box();
    let mut st = RadialState::default();
    let cmds = [Command::Activate(TargetKey::Node(RadialId::new("box")))];
    let run8 = Run { cap: 8, ..run };
    let (changed, ev) = run8.go(&mut e, &rb, &mut st, "", &cmds);
    assert!(changed);
    assert_eq!(ev, [RadialEvent::Opened(RadialId::new("box"))]);
    assert_eq!(e.frame().chips.len(), 3);
    assert_eq!(e.chip_shapes().len(), 3);
    assert!(matches!(e.chip_shapes()[0], Shape::Pill { .. }));

    // Вместимость панели больше, чем помещается в раскладку, — берётся fit.
    let mut big = Radial::new();
    for i in 0..20 {
        big.push(Node::new("x", Act::N(i)).id(("b", i)));
    }
    let hex = HexRing::new();
    let run64 = Run {
        arr: &hex,
        style: &style,
        cap: 64,
    };
    let mut st = RadialState::default();
    run64.go(&mut e, &big, &mut st, "", &[]);
    assert_eq!(e.frame().items.len(), 12);
    assert_eq!(e.slots().len(), 12);
}

#[test]
fn hub_press_toggles_collapse_or_reports_hub_click() {
    let r = ten();
    let mut st = RadialState::default();
    let mut f = Frame::default();
    build(&mut f, &r, &mut st, 4, "");
    let mut ev = Vec::new();
    let full = FrameInput::new(4, "");
    assert!(apply(Command::HubPress, &r, &f, &mut st, &full, &mut ev));
    assert_eq!(ev, [RadialEvent::Collapsed(true)]);
    assert!(st.collapsed);
    ev.clear();
    let hub_key = Command::Activate(TargetKey::Hub);
    apply(hub_key, &r, &f, &mut st, &full, &mut ev);
    assert_eq!(ev, [RadialEvent::Collapsed(false)]);

    // В классе Hub хаб — только сигнал приложению.
    ev.clear();
    let hub = FrameInput::new(4, "").with_class(Class::Hub);
    assert!(apply(Command::HubPress, &r, &f, &mut st, &hub, &mut ev));
    assert_eq!(ev, [RadialEvent::HubClicked]);
    assert!(!st.collapsed);
}

/// Независимый оракул попадания: круг — по расстоянию, сота — по округлению
/// осевых координат (плитка — вся клетка), чипы — `Shape::Pill` (оракул формы
/// проверен в `geom`). Порядок: чипы > хаб > места.
fn oracle(e: &Engine, hex: Option<f32>, center: Pos2, p: Pos2) -> Option<TargetKey> {
    if let Some(j) = e.chip_shapes().iter().position(|s| s.contains(p)) {
        return Some(TargetKey::Chip(e.frame().chips[j].id));
    }
    let in_hub = match (hex, e.decor().hub) {
        (Some(s), _) => geom::px_to_axial(p - center, 1.75 * s) == (0, 0),
        (None, Shape::Circle { c, r }) => (p - c).length() <= r,
        _ => unreachable!(),
    };
    if in_hub {
        return Some(TargetKey::Hub);
    }
    let i = e
        .slots()
        .iter()
        .position(|s| match (hex, s.shape, s.cell) {
            (Some(sz), _, Some(cell)) => geom::px_to_axial(p - center, sz) == cell,
            (None, Shape::Circle { c, r }, _) => (p - c).length() <= r,
            _ => unreachable!(),
        })?;
    Target::Slot(i).key(e.frame())
}

/// Точки плотной сетки по площади 480 × 480 (смещение — мимо границ).
fn grid(step: f32) -> impl Iterator<Item = Pos2> {
    let n = (480.0 / step) as usize;
    (0..n).flat_map(move |j| {
        (0..n).map(move |i| pos2(0.17 + i as f32 * step, 0.31 + j as f32 * step))
    })
}

#[test]
fn resolve_matches_geometry_oracle_for_orbit_and_hexring() {
    let style = style480();
    let rb = with_box();
    let hexring = HexRing::new();
    let arrs: [(&dyn Arrangement, Option<f32>); 2] =
        [(&OrbitArrangement, None), (&hexring, Some(style.hex_size))];
    let jitter = [
        vec2(0.25, 0.0),
        vec2(-0.25, 0.0),
        vec2(0.0, 0.25),
        vec2(0.0, -0.25),
    ];
    for (arr, hex) in arrs {
        let run = Run {
            arr,
            style: &style,
            cap: 8,
        };
        let mut e = Engine::default();
        let mut st = RadialState::default();
        st.set_open(Some(RadialId::new("box")));
        run.go(&mut e, &rb, &mut st, "", &[]);
        assert_eq!(e.chip_shapes().len(), 3);
        let center = params(&style).center;
        let (mut chips, mut hubs, mut slots) = (0, 0, 0);
        for p in grid(1.7) {
            let want = oracle(&e, hex, center, p);
            // Граница форм (±0,25 pt) неоднозначна — пропускаем.
            if jitter
                .iter()
                .any(|&d| oracle(&e, hex, center, p + d) != want)
            {
                continue;
            }
            assert_eq!(e.resolve(p), want, "hex={hex:?} p={p:?}");
            match want {
                Some(TargetKey::Chip(_)) => chips += 1,
                Some(TargetKey::Hub) => hubs += 1,
                Some(_) => slots += 1,
                None => {}
            }
        }
        assert!(
            chips > 100 && hubs > 100 && slots > 100,
            "{chips} {hubs} {slots}"
        );

        // Свёрнутая панель отвечает только хабом.
        run.go(&mut e, &rb, &mut st, "", &[Command::ToggleCollapse]);
        for p in grid(3.3) {
            let got = e.resolve(p);
            assert!(matches!(got, None | Some(TargetKey::Hub)), "{got:?}");
        }
    }
}

#[test]
fn collapse_keeps_closing_chips_until_animation_ends() {
    let style = style480();
    let rb = with_box();
    let run = Run {
        arr: &OrbitArrangement,
        style: &style,
        cap: 8,
    };
    let mut e = Engine::default();
    let mut st = RadialState::default();
    st.set_open(Some(RadialId::new("box")));
    run.go(&mut e, &rb, &mut st, "", &[]);
    let shapes: Vec<Shape> = e.chip_shapes().to_vec();
    assert!(e.closing_chips().is_empty());

    // Свернули — живых чипов нет, закрывающиеся остались для анимации.
    run.go(&mut e, &rb, &mut st, "", &[Command::ToggleCollapse]);
    assert!(e.frame().chips.is_empty() && e.chip_shapes().is_empty());
    let closing = e.closing_chips();
    assert_eq!(closing.len(), 3);
    assert_eq!(closing[0].id, RadialId::new("atk"));
    assert_eq!(closing[1].shape, shapes[1]);
    // Закрывающиеся не интерактивны.
    let c = shapes[0].bounds().center();
    assert!(!matches!(e.resolve(c), Some(TargetKey::Chip(_))));
    // Кадры анимации — чипы на месте; конец анимации — убраны.
    run.go(&mut e, &rb, &mut st, "", &[]);
    assert_eq!(e.closing_chips().len(), 3);
    e.end_closing();
    assert!(e.closing_chips().is_empty());

    // Закрыли и снова раскрыли тот же узел — закрывающихся нет.
    let open_box = Command::Activate(TargetKey::Node(RadialId::new("box")));
    run.go(
        &mut e,
        &rb,
        &mut st,
        "",
        &[Command::ToggleCollapse, open_box],
    );
    assert_eq!(e.frame().chips.len(), 3);
    run.go(&mut e, &rb, &mut st, "", &[Command::CloseChips]);
    assert_eq!(e.closing_chips().len(), 3);
    run.go(&mut e, &rb, &mut st, "", &[open_box]);
    assert!(e.closing_chips().is_empty());
}

#[test]
fn filter_autojumps_when_membership_moves_match_off_page() {
    let r = ten();
    let mut st = RadialState::default();
    let mut f = Frame::default();
    let ev = build(&mut f, &r, &mut st, 4, "цель");
    assert_eq!(ev, [RadialEvent::PageChanged(2)]);

    // «Цель» переехала на первую страницу: на текущей совпадение было и
    // пропало — переход вслед за ним.
    let moved = |first: usize| {
        let mut r = Radial::new();
        r.push(Node::new(LABELS[first], Act::N(first)).id(("n", first)));
        for (i, l) in LABELS.iter().enumerate().filter(|&(i, _)| i != first) {
            r.push(Node::new(*l, Act::N(i)).id(("n", i)));
        }
        r
    };
    let r2 = moved(7);
    let ev = build(&mut f, &r2, &mut st, 4, "цель");
    assert_eq!(ev, [RadialEvent::PageChanged(0)]);
    assert!(build(&mut f, &r2, &mut st, 4, "цель").is_empty());

    // Пользователь ушёл на страницу без совпадений: смена состава назад не тянет.
    st.set_page(1);
    assert!(build(&mut f, &r2, &mut st, 4, "цель").is_empty());
    let r3 = moved(8);
    let ev = build(&mut f, &r3, &mut st, 4, "цель");
    assert!(ev.is_empty(), "{ev:?}");
    assert_eq!(st.page, 1);
}

/// Бенч кадра движка (Task 18, спека §10): `Engine::run` — сборка кадра,
/// фильтр, приведение состояния, раскладка мест и чипов — на 8/32/64/128
/// узлах; фильтр меняется каждые 3 кадра, чипы узла 0 открыты. Бюджет —
/// p50 ≤ 300 мкс на 64 узлах в release. Запуск:
/// `cargo test --release -p egui-radial --lib engine_frame_budget -- --ignored --nocapture`.
#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn engine_frame_budget() {
    const QUERIES: [&str; 6] = ["", "у", "уз", "узе", "узел 1", "узел 12"];
    let st = style480();
    let p = params(&st);
    println!("| узлов | p50 мкс | p95 мкс | p99 мкс |");
    for n in [8usize, 32, 64, 128] {
        let labels: Vec<String> = (0..n).map(|i| format!("Узел {i}")).collect();
        let mut r = Radial::new();
        for (i, l) in labels.iter().enumerate() {
            r.push(
                Node::new(l.as_str(), Act::N(i))
                    .id(("n", i))
                    .child(Child::new("Пункт", Act::Child).id(("c", i)))
                    .child(Child::new("Ещё пункт", Act::Child).id(("d", i))),
            );
        }
        let mut state = RadialState::default();
        state.set_open(Some(nid(0)));
        let mut engine = Engine::default();
        let mut ev = Vec::new();
        let mut us = Vec::new();
        for f in 0..3000 {
            let fin = FrameInput::new(8, QUERIES[(f / 3) % QUERIES.len()]);
            let t0 = std::time::Instant::now();
            let _ = engine.run(&OrbitArrangement, &p, &r, &mut state, &fin, &[], &mut ev);
            let dt = t0.elapsed().as_secs_f64() * 1e6;
            ev.clear();
            if f >= 300 {
                us.push(dt);
            }
        }
        us.sort_by(f64::total_cmp);
        let pct = |q: f64| us[((us.len() - 1) as f64 * q).round() as usize];
        println!(
            "| {n:>5} | {:>7.1} | {:>7.1} | {:>7.1} |",
            pct(0.5),
            pct(0.95),
            pct(0.99)
        );
        if !cfg!(debug_assertions) && n == 64 {
            assert!(pct(0.5) <= 300.0, "кадр движка 64: {} мкс", pct(0.5));
        }
    }
}
