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
        positions: &[],
        hub_class: false,
        chip_width: None,
        scale: 1.0,
        quadrant: crate::arrange::Quadrant::default(),
        children: crate::arrange::ChildrenStyle::default(),
        plate: true,
        wheel: crate::arrange::wheel::WheelGeom::default(),
        count: 0,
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

/// Позы в момент `now` при гашении `T_exit = 0,18` с (A2).
fn timing_at(now: f64) -> crate::present::Timing {
    crate::present::Timing {
        now,
        exit_secs: 0.18,
        ..crate::present::Timing::settled()
    }
}

#[test]
fn collapse_keeps_exiting_chips_until_fade_ends() {
    let style = style480();
    let rb = with_box();
    let run = Run {
        arr: &OrbitArrangement,
        style: &style,
        cap: 8,
    };
    let square = egui::Rect::from_center_size(params(&style).center, egui::Vec2::splat(480.0));
    let mut e = Engine::default();
    let mut st = RadialState::default();
    st.set_open(Some(RadialId::new("box")));
    run.go(&mut e, &rb, &mut st, "", &[]);
    e.present(&timing_at(0.0), square, false);
    let shapes: Vec<Shape> = e.chip_shapes().to_vec();
    assert!(e.presentation().exits.is_empty());

    // Свернули — живых чипов нет, уходящие гаснут на месте своей формы.
    run.go(&mut e, &rb, &mut st, "", &[Command::ToggleCollapse]);
    e.present(&timing_at(0.1), square, false);
    assert!(e.frame().chips.is_empty() && e.chip_shapes().is_empty());
    let exits = &e.presentation().exits;
    assert_eq!(exits.len(), 3);
    assert_eq!(exits[0].0, RadialId::new("atk"));
    assert_eq!(exits[1].2.shape, shapes[1]);
    assert!(exits.iter().all(|x| (x.2.chip_alpha() - 1.0).abs() < 1e-6));
    assert!(e.chip_transitions());
    // Уходящие — не цели (поглощают без действия — снимок, `seal`).
    let c = shapes[0].bounds().center();
    assert!(!matches!(e.resolve(c), Some(TargetKey::Chip(_))));
    // Посреди гашения — на месте, тусклее; к `T_exit` — убраны.
    run.go(&mut e, &rb, &mut st, "", &[]);
    e.present(&timing_at(0.2), square, false);
    let exits = &e.presentation().exits;
    assert_eq!(exits.len(), 3);
    assert_eq!(exits[1].2.shape, shapes[1]);
    assert!(exits[1].2.chip_alpha() < 0.5 && exits[1].2.chip_alpha() > 0.0);
    e.present(&timing_at(0.28), square, false);
    assert!(e.presentation().exits.is_empty() && !e.chip_transitions());

    // Закрыли и сразу раскрыли тот же узел — уходящих нет (та же запись
    // вернулась), позы — от показанной к конечной.
    let open_box = Command::Activate(TargetKey::Node(RadialId::new("box")));
    run.go(
        &mut e,
        &rb,
        &mut st,
        "",
        &[Command::ToggleCollapse, open_box],
    );
    e.present(&timing_at(1.0), square, false);
    assert_eq!(e.frame().chips.len(), 3);
    run.go(&mut e, &rb, &mut st, "", &[Command::CloseChips]);
    e.present(&timing_at(1.05), square, false);
    assert_eq!(e.presentation().exits.len(), 3);
    run.go(&mut e, &rb, &mut st, "", &[open_box]);
    e.present(&timing_at(1.1), square, false);
    assert!(e.presentation().exits.is_empty());
    assert!(e.chip_transitions(), "возврат идёт");
    e.present(&timing_at(1.4), square, false);
    assert!(!e.chip_transitions());
    assert_eq!(e.presentation().chips[0].shape, shapes[0]);
}

/// Предел уходящих (A2): больше `MAX_EXITS` одновременно — старейшие
/// завершаются досрочно.
#[test]
fn exits_are_capped_dropping_oldest() {
    let style = style480();
    let mut rb: Radial<'static, Act> = Radial::new();
    for i in 0..40u32 {
        let mut n = Node::new(format!("n{i}"), Act::N(i as usize)).id(("n", i));
        for k in 0..4u32 {
            n = n.child(Child::new(format!("c{i}.{k}"), Act::Child).id(("c", i, k)));
        }
        rb.push(n);
    }
    let run = Run {
        arr: &OrbitArrangement,
        style: &style,
        cap: 8,
    };
    let square = egui::Rect::from_center_size(params(&style).center, egui::Vec2::splat(480.0));
    let mut e = Engine::default();
    let mut st = RadialState::default();
    for i in 0..40u32 {
        st.set_open(Some(RadialId::new(("n", i))));
        st.page = (i / 7) as usize;
        run.go(&mut e, &rb, &mut st, "", &[]);
        e.present(&timing_at(f64::from(i) * 0.001), square, false);
        assert!(e.presentation().exits.len() <= crate::present::MAX_EXITS);
    }
    let exits = &e.presentation().exits;
    assert_eq!(exits.len(), crate::present::MAX_EXITS);
    // Старейшие ушли: первого раскрытого среди уходящих нет.
    assert!(
        !exits
            .iter()
            .any(|x| x.0 == RadialId::new(("c", 0u32, 0u32)))
    );
    assert!(
        exits
            .iter()
            .any(|x| x.0 == RadialId::new(("c", 38u32, 0u32)))
    );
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

/// Бенч кадра движка сот (этап 2, Task 11): `Engine::run` с раскладками
/// [`HexOrbitArrangement`] (12 позиций) и [`HexFieldArrangement`] (37) на 7,
/// 19 и 37 узлах, свободные слоты включены, фильтр меняется каждые 3 кадра.
/// Бюджет — p50 ≤ 300 мкс в release. Запуск:
/// `cargo test --release -p egui-radial --lib hex_engine_frame_budget -- --ignored --nocapture`.
#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn hex_engine_frame_budget() {
    use crate::arrange::{HexFieldArrangement, HexOrbitArrangement};
    const QUERIES: [&str; 6] = ["", "у", "уз", "узе", "узел 1", "узел 12"];
    let st = style480();
    let p = params(&st);
    println!("| раскладка | узлов | p50 мкс | p95 мкс | p99 мкс |");
    let cases: [(&str, &dyn Arrangement, usize, usize); 6] = [
        ("HexOrbit", &HexOrbitArrangement, 12, 7),
        ("HexOrbit", &HexOrbitArrangement, 12, 12),
        ("HexField", &HexFieldArrangement, 37, 7),
        ("HexField", &HexFieldArrangement, 37, 19),
        ("HexField", &HexFieldArrangement, 37, 37),
        ("HexField", &HexFieldArrangement, 37, 128),
    ];
    for (name, arr, cap, n) in cases {
        let labels: Vec<String> = (0..n).map(|i| format!("Узел {i}")).collect();
        let mut r = Radial::new();
        for (i, l) in labels.iter().enumerate() {
            r.push(
                Node::new(l.as_str(), Act::N(i))
                    .id(("n", i))
                    .child(Child::new("Пункт", Act::Child).id(("c", i))),
            );
        }
        let mut state = RadialState::default();
        let mut engine = Engine::default();
        let mut ev = Vec::new();
        let mut us = Vec::new();
        for f in 0..3000 {
            let fin =
                FrameInput::new(cap, QUERIES[(f / 3) % QUERIES.len()]).with_positions(cap, true);
            let t0 = std::time::Instant::now();
            let _ = engine.run(arr, &p, &r, &mut state, &fin, &[], &mut ev);
            let dt = t0.elapsed().as_secs_f64() * 1e6;
            ev.clear();
            if f >= 300 {
                us.push(dt);
            }
        }
        us.sort_by(f64::total_cmp);
        let pct = |q: f64| us[((us.len() - 1) as f64 * q).round() as usize];
        println!(
            "| {name} | {n:>5} | {:>7.1} | {:>7.1} | {:>7.1} |",
            pct(0.5),
            pct(0.95),
            pct(0.99)
        );
        if !cfg!(debug_assertions) {
            assert!(
                pct(0.5) <= 300.0,
                "кадр движка {name} {n}: {} мкс",
                pct(0.5)
            );
        }
    }
}

/// Бенч кадра движка веера (этап 3, Task 8): `Engine::run` с раскладкой
/// `FanArrangement` (плашки и ряд) на 3/7/64 узлах, раскрыт узел 0 с 5
/// детьми, фильтр меняется каждые 3 кадра. Бюджет — p50 ≤ 300 мкс в release.
/// Запуск:
/// `cargo test --release -p egui-radial --lib fan_engine_frame_budget -- --ignored --nocapture`.
#[test]
#[ignore = "бенч: release, -- --ignored --nocapture"]
fn fan_engine_frame_budget() {
    use crate::arrange::{FanChildren, fan_arrangement};
    const QUERIES: [&str; 6] = ["", "у", "уз", "узе", "узел 1", "узел 12"];
    let st = style480();
    let p = params(&st);
    println!("| дети | ячеек | узлов | p50 мкс | p95 мкс | p99 мкс |");
    let cases = [
        (FanChildren::Plates, 3usize, 3usize),
        (FanChildren::Plates, 7, 7),
        (FanChildren::Plates, 7, 64),
        (FanChildren::Row, 7, 7),
        (FanChildren::Row, 7, 64),
    ];
    for (kids, cap, n) in cases {
        let arr = fan_arrangement(kids);
        let labels: Vec<String> = (0..n).map(|i| format!("Узел {i}")).collect();
        let mut r = Radial::new();
        for (i, l) in labels.iter().enumerate() {
            let mut node = Node::new(l.as_str(), Act::N(i)).id(("n", i));
            if i == 0 {
                for j in 0..5 {
                    node = node.child(Child::new("Пункт", Act::Child).id(("c", j)));
                }
            }
            r.push(node);
        }
        let mut state = RadialState::default();
        state.set_open(Some(nid(0)));
        let mut engine = Engine::default();
        let mut ev = Vec::new();
        let mut us = Vec::new();
        for f in 0..3000 {
            let fin = FrameInput::new(cap, QUERIES[(f / 3) % QUERIES.len()]);
            let t0 = std::time::Instant::now();
            let _ = engine.run(arr, &p, &r, &mut state, &fin, &[], &mut ev);
            let dt = t0.elapsed().as_secs_f64() * 1e6;
            ev.clear();
            if f >= 300 {
                us.push(dt);
            }
        }
        us.sort_by(f64::total_cmp);
        let pct = |q: f64| us[((us.len() - 1) as f64 * q).round() as usize];
        println!(
            "| {kids:?} | {cap} | {n:>5} | {:>7.1} | {:>7.1} | {:>7.1} |",
            pct(0.5),
            pct(0.95),
            pct(0.99)
        );
        if !cfg!(debug_assertions) {
            assert!(
                pct(0.5) <= 300.0,
                "кадр движка веера {kids:?} {n}: {} мкс",
                pct(0.5)
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Позиции, свободные слоты, заглушки, хаб видов (этап 2, R10).
// ---------------------------------------------------------------------------

use crate::arrange::HubKind;

/// `n` узлов-действий с id `n0..`.
fn nodes(n: usize) -> Radial<'static, Act> {
    let mut r = Radial::new();
    for i in 0..n {
        r.push(Node::new("узел", Act::N(i)).id(("n", i)));
    }
    r
}

fn positions(f: &Frame) -> Vec<u16> {
    f.items.iter().map(|it| it.pos).collect()
}

/// Кадр движка с явным входом и параметрами.
fn run_fin(
    e: &mut Engine,
    arr: &dyn Arrangement,
    p: &Params<'_>,
    r: &Radial<'_, Act>,
    st: &mut RadialState,
    fin: &FrameInput<'_>,
    cmds: &[Command],
) -> Vec<RadialEvent<Act>> {
    let mut ev = Vec::new();
    let _ = e.run(arr, p, r, st, fin, cmds, &mut ev);
    ev
}

#[test]
fn positions_fill_from_zero_and_nav_takes_last() {
    let style = style480();
    let p = params(&style);
    let hex = HexRing::new();
    assert_eq!(hex.positions(&p), 12);
    let fin = FrameInput::new(12, "");
    let mut e = Engine::default();

    let mut st = RadialState::default();
    run_fin(&mut e, &hex, &p, &nodes(5), &mut st, &fin, &[]);
    assert_eq!(positions(e.frame()), [0, 1, 2, 3, 4]);
    // Место `i` раскладки — клетка позиции элемента `i`.
    assert_eq!(e.slots().len(), 5);

    let mut st = RadialState::default();
    run_fin(&mut e, &hex, &p, &nodes(20), &mut st, &fin, &[]);
    let f = e.frame();
    assert_eq!(f.items.len(), 12);
    assert_eq!(positions(f), (0..12).collect::<Vec<u16>>());
    assert!(matches!(f.items[11].kind, ItemKind::Nav { .. }));
    assert!(
        f.items[..11]
            .iter()
            .all(|it| matches!(it.kind, ItemKind::Node { .. }))
    );

    // Орбита позиций не знает: место `i` у элемента `i`, свободных нет.
    let mut st = RadialState::default();
    let orbit = FrameInput::new(8, "").with_positions(0, true);
    run_fin(
        &mut e,
        &OrbitArrangement,
        &p,
        &nodes(5),
        &mut st,
        &orbit,
        &[],
    );
    assert_eq!(OrbitArrangement.positions(&p), 0);
    assert_eq!(positions(e.frame()), [0, 1, 2, 3, 4]);
    assert_eq!(e.frame().items.len(), 5);
    assert!(e.placeholders().is_empty());
}

#[test]
fn slot_pins_place_node_on_requested_position() {
    let r = ten();
    let mut st = RadialState {
        slots: vec![None, None, None, Some(nid(2).value())],
        ..RadialState::default()
    };
    let mut f = Frame::default();
    let mut ev = Vec::new();
    let fin = FrameInput::new(12, "").with_positions(12, false);
    f.build(&r, &mut st, &fin, &mut ev);
    let at = |id: RadialId| f.items.iter().find(|it| it.id == Some(id)).map(|it| it.pos);
    assert_eq!(at(nid(2)), Some(3));
    assert_eq!(at(nid(0)), Some(0));
    assert_eq!(at(nid(1)), Some(1));
    assert_eq!(at(nid(3)), Some(2));
    assert_eq!(at(nid(4)), Some(4));
    assert_eq!(at(nid(9)), Some(9));
    // Порядок элементов кадра — порядок видимости (не позиций).
    assert_eq!(f.items[2].id, Some(nid(2)));
    assert!(ev.is_empty());
}

#[test]
fn slot_pins_survive_hostile_state() {
    // 15 узлов, n5 скрыт: видимых 14, вместимость 12 → страница 0 — 11 узлов
    // и циклический на позиции 11.
    let mut r = Radial::new();
    for i in 0..15 {
        r.push(Node::new("узел", Act::N(i)).id(("n", i)).visible(i != 5));
    }
    let v = |i: usize| Some(nid(i).value());
    let mut slots = vec![None; 21];
    slots[0] = v(13); // узел другой страницы — игнор
    slots[1] = v(5); // скрытый — игнор
    slots[2] = v(7); // два слота на один id — меньший индекс
    slots[6] = v(7);
    slots[4] = Some(RadialId::new("нет такого").value()); // неизвестный → None
    slots[11] = v(8); // позиция циклического — игнор
    slots[20] = v(9); // ≥ capacity — игнор
    let mut st = RadialState {
        slots,
        ..RadialState::default()
    };
    let mut f = Frame::default();
    let mut ev = Vec::new();
    let fin = FrameInput::new(12, "").with_positions(12, true);
    f.build(&r, &mut st, &fin, &mut ev);
    assert_eq!(st.slots[4], None, "clamp_to чистит неизвестный id");
    assert_eq!(st.slots.len(), 21);
    let got: Vec<(Option<RadialId>, u16)> = f
        .items
        .iter()
        .filter(|it| !matches!(it.kind, ItemKind::Free { .. }))
        .map(|it| (it.id, it.pos))
        .collect();
    let want = [
        (Some(nid(0)), 0),
        (Some(nid(1)), 1),
        (Some(nid(2)), 3),
        (Some(nid(3)), 4),
        (Some(nid(4)), 5),
        (Some(nid(6)), 6),
        (Some(nid(7)), 2),
        (Some(nid(8)), 7),
        (Some(nid(9)), 8),
        (Some(nid(10)), 9),
        (Some(nid(11)), 10),
        (None, 11),
    ];
    assert_eq!(got, want);
    // Позиции уникальны и меньше вместимости (вместе со свободными).
    let mut seen = [false; 12];
    for it in &f.items {
        let k = usize::from(it.pos);
        assert!(k < 12, "{it:?}");
        assert!(!seen[k], "повтор позиции {k}");
        seen[k] = true;
    }

    // Меньшая вместимость: пины за её краем не действуют, мусорная длина
    // `slots` не паникует.
    let mut st = RadialState {
        slots: vec![v(3); 1000],
        ..RadialState::default()
    };
    let fin = FrameInput::new(5, "").with_positions(12, true);
    f.build(&r, &mut st, &fin, &mut ev);
    assert_eq!(positions(&f)[..5], [1, 2, 3, 0, 4], "n3 — на позиции 0");
    assert!(f.items.iter().all(|it| it.pos < 5));
}

#[test]
fn free_items_only_with_free_slots_and_emit_slot_requested() {
    let style = style480();
    let p = params(&style);
    let hex = HexRing::new();
    let r = nodes(5);
    let mut e = Engine::default();

    let mut st = RadialState::default();
    let off = FrameInput::new(12, "");
    run_fin(&mut e, &hex, &p, &r, &mut st, &off, &[]);
    assert!(
        e.frame()
            .items
            .iter()
            .all(|it| !matches!(it.kind, ItemKind::Free { .. }))
    );
    assert_eq!(e.frame().resolve_key(TargetKey::Free(7)), None);

    let on = FrameInput::new(12, "").with_positions(12, true);
    run_fin(&mut e, &hex, &p, &r, &mut st, &on, &[]);
    let f = e.frame();
    let free: Vec<u16> = f
        .items
        .iter()
        .filter_map(|it| match it.kind {
            ItemKind::Free { pos } => {
                assert_eq!(pos, it.pos);
                assert_eq!(it.id, None);
                Some(pos)
            }
            _ => None,
        })
        .collect();
    assert_eq!(free, (5..12).collect::<Vec<u16>>());
    // Свободные — после узлов, у каждого своё место раскладки и ключ.
    assert_eq!(e.slots().len(), 12);
    assert_eq!(Target::Slot(7).key(f), Some(TargetKey::Free(7)));
    assert_eq!(f.resolve_key(TargetKey::Free(7)), Some(Target::Slot(7)));
    let c7 = e.slots()[7].shape.bounds().center();
    assert_eq!(e.resolve(c7), Some(TargetKey::Free(7)));

    let before = st.clone();
    let ev = run_fin(
        &mut e,
        &hex,
        &p,
        &r,
        &mut st,
        &on,
        &[Command::Activate(TargetKey::Free(7))],
    );
    assert_eq!(ev, [RadialEvent::SlotRequested(7)]);
    assert_eq!(st, before, "состояние не меняется");
    // Занятая позиция — не свободный слот: ключ пропадает без события.
    let ev = run_fin(
        &mut e,
        &hex,
        &p,
        &r,
        &mut st,
        &on,
        &[Command::Activate(TargetKey::Free(2))],
    );
    assert!(ev.is_empty());
    // Шаг и раскрытие по свободному — ничего.
    let ev = run_fin(
        &mut e,
        &hex,
        &p,
        &r,
        &mut st,
        &on,
        &[
            Command::Step {
                target: TargetKey::Free(7),
                delta: 1,
            },
            Command::Expand(TargetKey::Free(7)),
        ],
    );
    assert!(ev.is_empty());
    assert_eq!(st, before);
}

/// Выключенная панель: нажатие на свободный слот поглощается без команды.
#[test]
fn free_slot_click_on_disabled_panel_is_swallowed() {
    use super::input::{InputMemory, InputOptions, register};
    use egui::Modifiers;
    use egui_test_rig::{Rig, ev};

    let style = style480();
    let p = params(&style);
    let hex = HexRing::new();
    let r = nodes(5);
    let inst = egui::Id::unique("egui-radial.free-tests");
    for enabled in [true, false] {
        let rig = Rig::new([480.0, 480.0]).warmed_up();
        let mut e = Engine::default();
        let mut mem = InputMemory::default();
        let mut st = RadialState::default();
        let on = FrameInput::new(12, "").with_positions(12, true);
        run_fin(&mut e, &hex, &p, &r, &mut st, &on, &[]);
        let c7 = e.slots()[7].shape.bounds().center();
        let opts = InputOptions {
            hub_only: false,
            enabled,
            hub_focusable: false,
            roving: None,
            backdrop: None,
            pan: None,
            pass: 0,
            list_layer: None,
            puncture: false,
            culled: false,
        };
        let square = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(480.0, 480.0));
        let mut io = Vec::new();
        let mut hit = false;
        for events in [vec![], ev::click(c7, Modifiers::NONE), vec![]] {
            let _ = rig.frame(events, |ui| {
                let pass = ui.ctx().cumulative_pass_nr();
                let opts = InputOptions { pass, ..opts };
                e.present(&crate::present::Timing::settled(), square, false);
                let got = register(ui, None, &e, &mut mem, inst, &opts, &mut |_, _, _, _| {});
                e.seal(pass);
                io.extend(got.cmds);
                hit |= got.press_hit;
            });
        }
        assert!(hit, "нажатие поглощено панелью");
        if enabled {
            assert_eq!(io, [Command::Activate(TargetKey::Free(7))]);
        } else {
            assert!(io.is_empty(), "{io:?}");
        }
    }
}

#[test]
fn free_items_ignore_filter_selection_and_first_match() {
    let style = style480();
    let p = params(&style);
    let hex = HexRing::new();
    let r = ten();
    let mut e = Engine::default();
    let mut st = RadialState::default();
    // «Цель» — n7; страница одна (10 узлов, 12 позиций), свободные 10 и 11.
    let fin = FrameInput::new(12, "цель").with_positions(12, true);
    run_fin(&mut e, &hex, &p, &r, &mut st, &fin, &[]);
    let f = e.frame();
    assert_eq!(f.first_match, Some(nid(7)));
    assert_eq!(f.match_count, 1);
    let free: Vec<_> = f
        .items
        .iter()
        .filter(|it| matches!(it.kind, ItemKind::Free { .. }))
        .collect();
    assert_eq!(free.len(), 2);
    assert!(free.iter().all(|it| it.flags.dimmed && !it.flags.matched));
    assert!(
        free.iter()
            .all(|it| !it.flags.selected && !it.flags.has_children)
    );

    // Без фильтра — не приглушены; выбор не меняется.
    let fin = FrameInput::new(12, "")
        .with_positions(12, true)
        .with_selection(Selection::Persistent);
    run_fin(&mut e, &hex, &p, &r, &mut st, &fin, &[]);
    assert!(
        e.frame()
            .items
            .iter()
            .filter(|it| matches!(it.kind, ItemKind::Free { .. }))
            .all(|it| !it.flags.dimmed)
    );
    st.select(nid(1));
    let ev = run_fin(
        &mut e,
        &hex,
        &p,
        &r,
        &mut st,
        &fin,
        &[Command::Activate(TargetKey::Free(10))],
    );
    assert_eq!(ev, [RadialEvent::SlotRequested(10)]);
    assert_eq!(st.selected_id(), Some(nid(1)));
    assert_eq!(st.open, None);
    // Строка состояния свободного слота — своя подпись, без данных узла.
    let f = e.frame();
    let free_slot = f.resolve_key(TargetKey::Free(10));
    assert_eq!(status(&r, f, free_slot).title, StatusTitle::FreeSlot);
}

#[test]
fn placeholders_cover_unused_positions() {
    let style = style480();
    let p = params(&style);
    let hex = HexRing::new();
    let r = nodes(5);
    let mut e = Engine::default();
    let mut st = RadialState::default();
    for free in [false, true] {
        let fin = FrameInput::new(12, "").with_positions(12, free);
        run_fin(&mut e, &hex, &p, &r, &mut st, &fin, &[]);
        assert_eq!(e.placeholders().len(), 7, "free={free}");
        // Заглушки — не на местах узлов.
        for ph in e.placeholders() {
            let c = ph.bounds().center();
            for (it, s) in e.frame().items.iter().zip(e.slots()) {
                if matches!(it.kind, ItemKind::Node { .. }) {
                    assert!((s.shape.bounds().center() - c).length() > 1.0);
                }
            }
        }
    }

    // `relayout` с другим сдвигом двигает места и заглушки, кадр тот же.
    let items = e.frame().items.clone();
    let slots0: Vec<Pos2> = e
        .slots()
        .iter()
        .map(|s| s.shape.bounds().center())
        .collect();
    let ph0: Vec<Pos2> = e
        .placeholders()
        .iter()
        .map(|s| s.bounds().center())
        .collect();
    let pan = vec2(30.0, -20.0);
    let moved = Params { pan, ..p };
    e.relayout(&hex, &moved);
    assert_eq!(e.frame().items, items);
    assert_eq!(e.slots().len(), slots0.len());
    for (s, c0) in e.slots().iter().zip(&slots0) {
        let d = s.shape.bounds().center() - *c0;
        assert!((d - pan).length() < 1e-3, "{d:?}");
    }
    assert_eq!(e.placeholders().len(), ph0.len());
    for (s, c0) in e.placeholders().iter().zip(&ph0) {
        assert!((s.bounds().center() - *c0 - pan).length() < 1e-3);
    }
}

#[test]
fn not_collapsible_ignores_state_collapsed() {
    let rb = with_box();
    let mut st = RadialState {
        collapsed: true,
        ..RadialState::default()
    };
    st.set_open(Some(RadialId::new("box")));
    let mut f = Frame::default();
    let mut ev = Vec::new();
    let fin = FrameInput::new(8, "").with_collapsible(false);
    f.build(&rb, &mut st, &fin, &mut ev);
    assert!(!f.collapsed);
    assert_eq!(f.open, Some(RadialId::new("box")), "чипы не закрыты");
    assert!(st.collapsed, "состояние приложения не трогается");
    // По умолчанию сворачиваемая.
    f.build(&rb, &mut st, &FrameInput::new(8, ""), &mut ev);
    assert!(f.collapsed);
}

#[test]
fn focus_only_hub_is_not_resolved() {
    let style = style480();
    let p = params(&style);
    let r = nodes(5);
    let center = p.center;
    let mut e = Engine::default();
    let mut st = RadialState::default();
    let fin = FrameInput::new(12, "");
    run_fin(&mut e, &HexRing::new(), &p, &r, &mut st, &fin, &[]);
    assert_eq!(e.decor().kind, HubKind::Button);
    assert_eq!(e.resolve(center), Some(TargetKey::Hub));

    let fo = HexRing::focus_only();
    run_fin(&mut e, &fo, &p, &r, &mut st, &fin, &[]);
    assert_eq!(e.decor().kind, HubKind::FocusOnly);
    let got = e.resolve(center);
    assert!(
        matches!(got, None | Some(TargetKey::Node(_) | TargetKey::Free(_))),
        "{got:?}"
    );
    for q in grid(4.1) {
        assert_ne!(e.resolve(q), Some(TargetKey::Hub), "{q:?}");
    }
    // Свёрнутая — тоже не хаб.
    run_fin(
        &mut e,
        &fo,
        &p,
        &r,
        &mut st,
        &fin,
        &[Command::ToggleCollapse],
    );
    assert!(e.frame().collapsed);
    assert_eq!(e.resolve(center), None);
}

// ---------------------------------------------------------------------------
// Этап 3: крючки раскладки — подложка, дети от вида, страницы детей, поворот
// (тестовая раскладка `PolyRing`).
// ---------------------------------------------------------------------------

mod poly {
    use egui::Modifiers;
    use egui::accesskit::{Action, Role};
    use egui::{Id, Sense, Ui};
    use egui_test_rig::{FrameOutput, Rig, ev};

    use super::*;
    use crate::arrange::{
        Backdrop, ChildDeco, ChildIn, ChildKind, ChildMode, ChipAnchor, Decor, Fold, LabelAnchor,
        Quadrant, Slot,
    };
    use crate::engine::a11y::{Describer, PanelRole};
    use crate::engine::frame::ChipKind;
    use crate::engine::input::{self, InputMemory, InputOptions, Interactions, widget_id};
    use crate::geom::{Plate, Poly};
    use crate::present::{self, Timing};

    /// Радиусы `PolyRing` при `k = 1`, pt: ячейки, подложка-шестиугольник
    /// (вершины на лучах границ ячеек), хаб, полоса ряда детей и её лента.
    const IN: f32 = 70.0;
    const OUT: f32 = 130.0;
    const HALF_GAP: f32 = 3.0;
    const PLATE_R: f32 = 170.0;
    const HUB: f32 = 40.0;
    const K0: f32 = 180.0;
    const K1: f32 = 222.0;
    const RIBBON: f32 = 4.0;
    /// Детей рядом не больше (иначе — плашки).
    const ROW_MAX: usize = 4;
    /// Мест — шесть клиньев по 60°.
    const CELLS: usize = 6;

    /// Тестовая раскладка: 6 трапеций вокруг центра (клин `i` — `[−120 +
    /// 60i, −60 + 60i]`, зазор `2·HALF_GAP`), подложка — шестиугольник с
    /// вершинами на лучах границ клиньев (части — 6 треугольников из
    /// центра), хаб — восьмиугольник; дети до [`ROW_MAX`] — ряд трапеций на
    /// ленте над клином родителя (`Row`), больше или с шагом — плашки
    /// (`Plates`). Проверяет, что движок не завязан на круг и чипы.
    #[derive(Clone, Copy, Debug)]
    pub(super) struct PolyRing {
        pub(super) kids_page: Option<usize>,
        pub(super) fold: bool,
        pub(super) base: f32,
    }

    impl PolyRing {
        pub(super) fn new() -> Self {
            Self {
                kids_page: None,
                fold: false,
                base: crate::arrange::BASE_DIAMETER,
            }
        }

        fn wedge(i: usize) -> (f32, f32) {
            let a0 = -120.0 + 60.0 * i as f32;
            (a0, a0 + 60.0)
        }

        fn quad(p: &Params<'_>, v: [Vec2; 4]) -> Poly {
            Poly::new(&v.map(|v| p.center + v)).expect("трапеция")
        }

        fn cell(i: usize, p: &Params<'_>) -> Poly {
            let (a0, a1) = Self::wedge(i);
            let k = p.scale;
            Self::quad(p, geom::band_cell(a0, a1, IN * k, OUT * k, HALF_GAP))
        }

        fn ray(p: &Params<'_>, deg: f32, r: f32) -> Pos2 {
            p.center + geom::ray_point(deg, 0.0, r)
        }
    }

    impl Arrangement for PolyRing {
        fn fit_capacity(&self, _p: &Params<'_>) -> usize {
            CELLS
        }

        fn layout(&self, n: usize, p: &Params<'_>, out: &mut Vec<Slot>) {
            out.clear();
            for i in 0..n.min(CELLS) {
                let shape = Self::cell(i, p);
                let (a0, a1) = Self::wedge(i);
                let angle = (a0 + a1) * 0.5;
                out.push(Slot {
                    shape: Shape::Poly(shape),
                    angle,
                    label: LabelAnchor {
                        pos: shape.centroid(),
                        align: egui::Align2::CENTER_CENTER,
                    },
                    chip: ChipAnchor {
                        center: p.center,
                        radius: K0,
                        angle,
                    },
                    order: i,
                    cell: None,
                });
            }
        }

        fn decor(&self, p: &Params<'_>) -> Decor {
            Decor {
                hub: Shape::Poly(geom::octagon(p.center, HUB * p.scale, 22.5)),
                kind: HubKind::Button,
                card: None,
            }
        }

        fn base_side(&self) -> f32 {
            self.base
        }

        fn backdrop(&self, p: &Params<'_>, out: &mut Backdrop) {
            out.clear();
            let k = p.scale;
            let v: [Pos2; CELLS] =
                std::array::from_fn(|i| Self::ray(p, Self::wedge(i).0, PLATE_R * k));
            out.outline = Plate::new(&v);
            for i in 0..CELLS {
                let part = Poly::new(&[p.center, v[i], v[(i + 1) % CELLS]]).expect("часть");
                out.parts.push(part);
            }
        }

        fn children(
            &self,
            c: &ChildIn<'_>,
            p: &Params<'_>,
            out: &mut Vec<Shape>,
            deco: &mut ChildDeco,
        ) {
            out.clear();
            let n = c.count;
            let stepper = (0..n).any(|j| (c.kind)(j) == ChildKind::Stepper);
            if n <= ROW_MAX && !stepper {
                // Ряд: клин родителя делится на `n` равных трапеций; лента —
                // те же клинья без зазора, шире полосы на `RIBBON`.
                deco.mode = ChildMode::Row;
                let (a0, a1) = Self::wedge(c.slot_index);
                let w = (a1 - a0) / n.max(1) as f32;
                let mut outer = [Pos2::ZERO; 2 * (ROW_MAX + 1)];
                for j in 0..n {
                    let (b0, b1) = (a0 + w * j as f32, a0 + w * (j + 1) as f32);
                    out.push(Shape::Poly(Self::quad(
                        p,
                        geom::band_cell(b0, b1, K0, K1, HALF_GAP),
                    )));
                    let part = geom::band_cell(b0, b1, K0 - RIBBON, K1 + RIBBON, 0.0);
                    deco.plate_parts.push(Self::quad(p, part));
                }
                for j in 0..=n {
                    let b = a0 + w * j as f32;
                    outer[j] = Self::ray(p, b, K1 + RIBBON);
                    outer[2 * n + 1 - j] = Self::ray(p, b, K0 - RIBBON);
                }
                deco.plate = Plate::new(&outer[..2 * (n + 1)]);
            } else {
                // Плашки: столбец прямоугольников со срезом справа от
                // подложки, линия-указатель — от родителя к первой.
                deco.mode = ChildMode::Plates;
                let x0 = p.center.x + PLATE_R + 8.0;
                for j in 0..n {
                    let y = p.center.y - 100.0 + 28.0 * j as f32;
                    let r = Rect::from_min_size(pos2(x0, y), vec2((c.width)(j).min(90.0), 24.0));
                    let pts = [
                        r.left_top(),
                        r.right_top(),
                        r.right_bottom(),
                        r.left_bottom(),
                    ];
                    let plate = geom::chamfer_corners(&pts, 3.0).expect("плашка");
                    out.push(Shape::Poly(plate));
                }
                let from = c.slot.shape.bounds().center();
                let to = pos2(x0, p.center.y - 88.0);
                deco.leader = Some(([from, pos2(to.x - 6.0, to.y), to], 0));
            }
            let _ = c.bounds;
        }

        fn kids_page(&self) -> Option<usize> {
            self.kids_page
        }

        fn fold(&self, i: usize, p: &Params<'_>) -> Fold {
            if self.fold {
                // «Сложены» на первом луче: место `i` повёрнуто назад на 60°·i.
                Fold::Rotate {
                    pivot: p.center,
                    deg: -60.0 * i as f32,
                }
            } else {
                Fold::Fly
            }
        }
    }

    /// Узлы-действия `n0..n5`; у `n1` — `kids` детей `k0..` (подписи по
    /// [`KIDS`]), у `n2` — два ребёнка.
    fn ring(kids: usize) -> Radial<'static, Act> {
        let mut r = Radial::new();
        for (i, label) in LABELS.iter().enumerate().take(CELLS) {
            let mut n = Node::new(*label, Act::N(i)).id(("n", i));
            if i == 1 {
                n = Node::container("Набор").id(("n", i));
                for j in 0..kids {
                    n = n.child(Child::new(KIDS[j % KIDS.len()], Act::Child).id(("k", j)));
                }
            }
            if i == 2 {
                n = n
                    .child(Child::new("Север", Act::Child).id("s0"))
                    .child(Child::new("Юг", Act::Child).id("s1"));
            }
            r.push(n);
        }
        r
    }

    const KIDS: [&str; 9] = [
        "Альфа",
        "Бета",
        "Гамма",
        "Дельта",
        "Эпсилон",
        "Дзета",
        "Эта",
        "Цель",
        "Йота",
    ];

    fn kid(j: usize) -> RadialId {
        RadialId::new(("k", j))
    }

    fn chip_ids(e: &Engine) -> Vec<TargetKey> {
        e.frame().chips.iter().map(|c| c.key()).collect()
    }

    fn square(st: &RadialStyle) -> Rect {
        Rect::from_center_size(params(st).center, Vec2::splat(480.0))
    }

    /// Кадр движка, позы у цели и снимок «нарисованного» прохода `pass`.
    fn settle(
        e: &mut Engine,
        arr: &PolyRing,
        r: &Radial<'_, Act>,
        st: &mut RadialState,
        q: &str,
        pass: u64,
    ) {
        let style = style480();
        let run = Run {
            arr,
            style: &style,
            cap: 8,
        };
        let _ = run.go(e, r, st, q, &[]);
        e.present(&Timing::settled(), square(&style), false);
        e.seal(pass);
    }

    /// Точки сетки `step` по квадрату панели.
    fn points(step: f32) -> impl Iterator<Item = Pos2> {
        grid(step)
    }

    #[test]
    fn quadrant_facing_signs() {
        let o = pos2(10.0, 20.0);
        let v = vec2(3.0, 4.0);
        let got = [
            Quadrant::TopLeft,
            Quadrant::TopRight,
            Quadrant::BottomLeft,
            Quadrant::BottomRight,
        ]
        .map(|q| q.facing(o).to_screen(v));
        assert_eq!(
            got,
            [
                pos2(13.0, 24.0),
                pos2(7.0, 24.0),
                pos2(13.0, 16.0),
                pos2(7.0, 16.0)
            ]
        );
        assert_eq!(Quadrant::default(), Quadrant::BottomRight);
    }

    /// Подложка из частей (R-C2): нажатие между трапециями поглощается без
    /// действия, миру не уходит; вне контура (вне всех прямоугольников
    /// панели) — уходит миру. Покрытие (A5) — часть под указателем, вне
    /// контура — нет; `pointer_over` — только над подложкой.
    #[test]
    fn backdrop_parts_absorb_without_action() {
        let style = style480();
        let arr = PolyRing::new();
        let r = ring(3);
        let c = params(&style).center;
        // Между ячейками 0 и 1 — на луче −60° (зазор 6 pt), внутри подложки.
        let gap = c + geom::ray_point(-60.0, 0.0, 100.0);
        // За верхней стороной шестиугольника (апофема 147,2).
        let outside = c + vec2(0.0, -160.0);

        let rig = Rig::new([600.0, 600.0]).warmed_up();
        let mut s = Scene {
            e: Engine::default(),
            mem: InputMemory::default(),
            st: RadialState::default(),
            puncture: false,
        };
        let frame = |s: &mut Scene, events: Vec<egui::Event>| s.world_frame(&rig, &arr, &r, events);
        let _ = frame(&mut s, vec![]);
        let e = &s.e;
        assert!(e.backdrop().outline.is_some() && e.backdrop().parts.len() == CELLS);
        assert!(e.backdrop().outline.unwrap().contains(gap));
        assert!(!e.backdrop().outline.unwrap().contains(outside));
        assert!(e.slots().iter().all(|s| !s.shape.contains(gap)));

        let part = e
            .backdrop()
            .parts
            .iter()
            .find(|q| q.contains(gap))
            .copied()
            .unwrap();
        let (io, _) = frame(&mut s, vec![egui::Event::PointerMoved(gap)]);
        assert!(io.pointer_over() && io.over_plate, "{io:?}");
        assert!(io.hovered.is_none());
        assert_eq!(io.covered, Some(part.bounds()), "покрытие — часть");
        let (io, world_clicked) = frame(&mut s, ev::click(gap, Modifiers::NONE));
        assert!(io.press_hit && !world_clicked, "поглощено");
        assert!(
            io.cmds.is_empty() && s.st.selected.is_none(),
            "{:?}",
            io.cmds
        );

        let _ = frame(&mut s, vec![egui::Event::PointerMoved(outside)]);
        let (io, world_clicked) = frame(&mut s, vec![egui::Event::PointerMoved(outside)]);
        assert!(!io.pointer_over() && io.covered.is_none(), "{io:?}");
        let (io, world_clicked2) = frame(&mut s, ev::click(outside, Modifiers::NONE));
        assert!(!world_clicked && world_clicked2 && !io.press_hit, "миру");
    }

    /// Движок, ввод и состояние экземпляра в тестах с `Rig`.
    struct Scene {
        e: Engine,
        mem: InputMemory,
        st: RadialState,
        /// Прокол углов (Ф1, как у HUD).
        puncture: bool,
    }

    impl Scene {
        /// Кадр: холст мира `CLICK | DRAG` под панелью, затем панель.
        /// Возвращает ввод панели и «мир получил клик».
        fn world_frame(
            &mut self,
            rig: &Rig,
            arr: &PolyRing,
            r: &Radial<'_, Act>,
            events: Vec<egui::Event>,
        ) -> (Interactions, bool) {
            let mut io = Interactions::default();
            let mut world_clicked = false;
            let world = Id::unique("poly.world");
            let _ = rig.frame(events, |ui| {
                let w = ui.interact(ui.max_rect(), world, Sense::click_and_drag());
                world_clicked = w.clicked();
                io = register_frame(
                    ui,
                    &mut self.e,
                    &mut self.mem,
                    arr,
                    r,
                    &mut self.st,
                    None,
                    self.puncture,
                );
            });
            (io, world_clicked)
        }

        /// Кадр с описанием целей для AccessKit.
        fn described(
            &mut self,
            rig: &Rig,
            arr: &PolyRing,
            r: &Radial<'_, Act>,
            events: Vec<egui::Event>,
        ) -> (Interactions, FrameOutput) {
            let mut io = Interactions::default();
            let out = rig.frame(events, |ui| {
                io = described_frame(ui, &mut self.e, &mut self.mem, arr, r, &mut self.st);
            });
            (io, out)
        }
    }

    /// Регистрация и ввод кадра: движок, позы у цели, `register`, снимок.
    fn register_frame(
        ui: &mut Ui,
        e: &mut Engine,
        mem: &mut InputMemory,
        arr: &PolyRing,
        r: &Radial<'_, Act>,
        st: &mut RadialState,
        timing: Option<Timing>,
        puncture: bool,
    ) -> Interactions {
        let style = style480();
        let p = params(&style);
        let fin = FrameInput::new(8, "");
        let mut ev = Vec::new();
        let _ = e.run(arr, &p, r, st, &fin, &[], &mut ev);
        let pass = ui.ctx().cumulative_pass_nr();
        let opts = InputOptions {
            hub_only: false,
            enabled: true,
            hub_focusable: true,
            roving: None,
            backdrop: None,
            pan: None,
            pass,
            list_layer: None,
            puncture,
            culled: false,
        };
        e.present(
            &timing.unwrap_or_else(Timing::settled),
            square(&style),
            false,
        );
        let io = input::register(ui, None, e, mem, inst(), &opts, &mut |_, _, _, _| {});
        let _ = e.run_more(arr, &p, r, st, &fin, &io.cmds, &mut ev);
        e.seal(pass);
        io
    }

    fn inst() -> Id {
        Id::unique("egui-radial.poly-tests")
    }

    /// Места — по форме, не по прямоугольнику (R-C3): точка в углу
    /// прямоугольника трапеции A внутри B — цель B; в углу прямоугольника
    /// вне всех форм, подложки и ленты — целей нет и не поглощается.
    #[test]
    fn poly_slots_resolve_by_shape_not_bbox() {
        let mut e = Engine::default();
        let arr = PolyRing::new();
        let r = ring(3);
        let mut st = RadialState::default();
        st.set_open(Some(nid(1)));
        settle(&mut e, &arr, &r, &mut st, "", 7);
        let slots = e.slots().to_vec();
        let shape = |i: usize| slots[i].shape;
        let key = |i: usize| TargetKey::Node(nid(i));
        let mut cross = 0;
        let mut empty = 0;
        for q in points(0.9) {
            let seen = e.resolve_seen(8, q, q);
            assert_eq!(seen, e.resolve(q), "{q:?}: снимок = эталон");
            for a in 0..CELLS {
                let b = (a + 1) % CELLS;
                if shape(a).bounds().contains(q) && !shape(a).contains(q) && shape(b).contains(q) {
                    assert_eq!(seen, Some(key(b)), "{q:?}: {a} → {b}");
                    cross += 1;
                }
            }
            let in_any_rect = slots.iter().any(|s| s.shape.bounds().contains(q))
                || e.chip_shapes().iter().any(|s| s.bounds().contains(q))
                || e.decor().hub.bounds().contains(q);
            let in_shape = slots.iter().any(|s| s.shape.contains(q))
                || e.chip_shapes().iter().any(|s| s.contains(q))
                || e.decor().hub.contains(q);
            let in_plate = e.backdrop().outline.is_some_and(|o| o.contains(q))
                || e.child_deco().plate.is_some_and(|o| o.contains(q));
            if in_any_rect && !in_shape && !in_plate {
                assert_eq!(seen, None, "{q:?}");
                assert_eq!(e.seen_absorber(8, q), None, "{q:?}: не поглощается");
                empty += 1;
            }
            if in_plate && !in_shape {
                assert_eq!(seen, None, "{q:?}: подложка — не цель");
                assert!(e.seen_absorber(8, q).is_some(), "{q:?}: поглощает");
            }
        }
        assert!(cross > 20 && empty > 20, "{cross} {empty}");
    }

    /// Дети — раскладкой вида: у `PolyRing` ряд трапеций, режим `Row`,
    /// лента ряда поглощает между детьми; у орбиты — прежние чипы.
    #[test]
    fn children_hook_replaces_chip_layout() {
        let mut e = Engine::default();
        let r = ring(3);
        let mut st = RadialState::default();
        st.set_open(Some(nid(1)));
        settle(&mut e, &PolyRing::new(), &r, &mut st, "", 3);
        assert_eq!(e.chip_shapes().len(), 3);
        for s in e.chip_shapes() {
            let Shape::Poly(q) = s else {
                panic!("ряд — многоугольники: {s:?}");
            };
            assert_eq!(q.points().len(), 4);
        }
        let deco = e.child_deco();
        assert_eq!(deco.mode, ChildMode::Row);
        let ribbon = deco.plate.expect("лента");
        assert_eq!(deco.plate_parts.len(), 3);
        // Между первым и вторым ребёнком — лента: целей нет, поглощает.
        let (a0, _) = PolyRing::wedge(1);
        let at = params(&style480()).center + geom::ray_point(a0 + 20.0, 0.0, (K0 + K1) * 0.5);
        assert!(ribbon.contains(at) && !e.chip_shapes().iter().any(|s| s.contains(at)));
        assert_eq!(e.resolve_seen(4, at, at), None);
        assert!(e.seen_absorber(4, at).is_some());
        // Ребёнок — цель.
        let c0 = present::center_of(e.chip_shapes()[0]);
        assert_eq!(e.resolve_seen(4, c0, c0), Some(TargetKey::Chip(kid(0))));

        // Плашки — у пяти детей; лента не нужна.
        let r5 = ring(5);
        settle(&mut e, &PolyRing::new(), &r5, &mut st, "", 5);
        assert_eq!(e.child_deco().mode, ChildMode::Plates);
        assert!(e.child_deco().plate.is_none() && e.child_deco().leader.is_some());

        // Орбита — умолчание крючка: чипы-пилюли, режим `Chips`, без ленты.
        let style = style480();
        let run = Run {
            arr: &OrbitArrangement,
            style: &style,
            cap: 8,
        };
        let _ = run.go(&mut e, &r, &mut st, "", &[]);
        assert_eq!(e.child_deco(), &ChildDeco::default());
        assert!(
            e.chip_shapes()
                .iter()
                .all(|s| matches!(s, Shape::Pill { .. }))
        );
        assert!(e.backdrop().outline.is_none() && e.backdrop().parts.is_empty());
    }

    /// Страницы детей (R-C4): 9 детей по 6 — 5 детей и «ещё…»; нажатие —
    /// следующая страница по кругу без событий; смена раскрытого узла —
    /// страница 0.
    #[test]
    fn kid_pages_cycle_and_reset() {
        let style = style480();
        let arr = PolyRing {
            kids_page: Some(6),
            ..PolyRing::new()
        };
        let run = Run {
            arr: &arr,
            style: &style,
            cap: 8,
        };
        let r = ring(9);
        let mut e = Engine::default();
        let mut st = RadialState::default();
        st.set_open(Some(nid(1)));
        let _ = run.go(&mut e, &r, &mut st, "", &[]);
        let page0: Vec<TargetKey> = (0..5)
            .map(|j| TargetKey::Chip(kid(j)))
            .chain([TargetKey::ChipMore])
            .collect();
        assert_eq!(chip_ids(&e), page0);
        assert_eq!(
            e.frame().chips[5].kind,
            ChipKind::More { page: 0, pages: 2 }
        );
        assert_eq!(e.chip_shapes().len(), 6, "форма у каждого, «ещё…» тоже");
        assert_eq!(
            e.frame().resolve_key(TargetKey::ChipMore),
            Some(Target::Chip(5))
        );
        assert_eq!(e.child_deco().mode, ChildMode::Plates);

        let more = [Command::Activate(TargetKey::ChipMore)];
        let (_, ev) = run.go(&mut e, &r, &mut st, "", &more);
        assert!(ev.is_empty(), "событий нет: {ev:?}");
        let page1: Vec<TargetKey> = (5..9)
            .map(|j| TargetKey::Chip(kid(j)))
            .chain([TargetKey::ChipMore])
            .collect();
        assert_eq!(chip_ids(&e), page1);
        assert_eq!(
            e.frame().chips[4].kind,
            ChipKind::More { page: 1, pages: 2 }
        );
        assert_eq!(st.open, Some(nid(1).value()), "узел остаётся раскрытым");
        // Страница держится между кадрами.
        let _ = run.go(&mut e, &r, &mut st, "", &[]);
        assert_eq!(chip_ids(&e), page1);
        // По кругу.
        let (_, ev) = run.go(&mut e, &r, &mut st, "", &more);
        assert!(ev.is_empty());
        assert_eq!(chip_ids(&e), page0);
        // Смена раскрытого узла и возврат — страница 0.
        let _ = run.go(&mut e, &r, &mut st, "", &more);
        assert_eq!(chip_ids(&e), page1);
        let other = [Command::Activate(TargetKey::Node(nid(2)))];
        let _ = run.go(&mut e, &r, &mut st, "", &other);
        assert_eq!(e.frame().open, Some(nid(2)));
        assert!(
            !chip_ids(&e).contains(&TargetKey::ChipMore),
            "у двух детей страниц нет"
        );
        let back = [Command::Activate(TargetKey::Node(nid(1)))];
        let _ = run.go(&mut e, &r, &mut st, "", &back);
        assert_eq!(chip_ids(&e), page0);
        // Закрыть и открыть — тоже с нуля.
        let _ = run.go(&mut e, &r, &mut st, "", &more);
        let _ = run.go(&mut e, &r, &mut st, "", &[Command::CloseChips]);
        let _ = run.go(&mut e, &r, &mut st, "", &back);
        assert_eq!(chip_ids(&e), page0);
        // «Ещё…» без страниц — ничего (ключа нет).
        let r4 = ring(4);
        let (_, ev) = run.go(&mut e, &r4, &mut st, "", &more);
        assert!(ev.is_empty());
        assert_eq!(e.frame().chips.len(), 4);
        // Ровно 6 детей — страница одна, без «ещё…».
        let r6 = ring(6);
        let _ = run.go(&mut e, &r6, &mut st, "", &[]);
        assert_eq!(e.frame().chips.len(), 6);
        assert!(!chip_ids(&e).contains(&TargetKey::ChipMore));
        // Без страниц у раскладки — все 9 детей сразу.
        let flat = PolyRing::new();
        let run_flat = Run {
            arr: &flat,
            style: &style,
            cap: 8,
        };
        let _ = run_flat.go(&mut e, &r, &mut st, "", &[]);
        assert_eq!(e.frame().chips.len(), 9);
    }

    /// Фильтр (Review Focus 4): совпадение у ребёнка 7 — страница детей с
    /// ним; первое совпадение — сам ребёнок (его родитель — раскрытый узел);
    /// событий нет. Ушедший пользователем на страницу без совпадений не
    /// тянется назад, пока строка фильтра та же.
    #[test]
    fn kid_pages_follow_filter() {
        let style = style480();
        let arr = PolyRing {
            kids_page: Some(6),
            ..PolyRing::new()
        };
        let run = Run {
            arr: &arr,
            style: &style,
            cap: 8,
        };
        let r = ring(9);
        let mut e = Engine::default();
        let mut st = RadialState::default();
        st.set_open(Some(nid(1)));
        let _ = run.go(&mut e, &r, &mut st, "", &[]);
        assert!(!chip_ids(&e).contains(&TargetKey::Chip(kid(7))));
        let (_, ev) = run.go(&mut e, &r, &mut st, "цел", &[]);
        assert!(ev.is_empty(), "{ev:?}");
        assert!(
            chip_ids(&e).contains(&TargetKey::Chip(kid(7))),
            "страница с ним"
        );
        let fm = e.frame().first_match.expect("совпадение");
        assert_eq!(fm, kid(7));
        assert_eq!(r.find(fm).and_then(|v| v.parent), Some(nid(1)));
        let more = &e.frame().chips[4];
        assert_eq!(more.kind, ChipKind::More { page: 1, pages: 2 });
        assert!(
            more.flags.dimmed && !more.flags.matched,
            "на другой странице совпадений нет"
        );
        // Пользователь ушёл на страницу 0 — та же строка его не тянет.
        let _ = run.go(
            &mut e,
            &r,
            &mut st,
            "цел",
            &[Command::Activate(TargetKey::ChipMore)],
        );
        assert!(!chip_ids(&e).contains(&TargetKey::Chip(kid(7))));
        let more = e.frame().chips.last().unwrap();
        assert!(
            more.flags.matched,
            "«ещё…» отмечает совпадение на другой странице"
        );
        let _ = run.go(&mut e, &r, &mut st, "цел", &[]);
        assert!(!chip_ids(&e).contains(&TargetKey::Chip(kid(7))));
        // Раскрыли узел заново при том же фильтре — страница с совпадением.
        let _ = run.go(&mut e, &r, &mut st, "цел", &[Command::CloseChips]);
        st.set_open(Some(nid(1)));
        let _ = run.go(&mut e, &r, &mut st, "цел", &[]);
        assert!(chip_ids(&e).contains(&TargetKey::Chip(kid(7))));
        // Другая строка — страница её совпадения.
        let _ = run.go(&mut e, &r, &mut st, "аль", &[]);
        assert!(chip_ids(&e).contains(&TargetKey::Chip(kid(0))));
    }

    /// Поворот (R-F10): при `q = 0` форма повёрнута на `deg` вокруг
    /// вершины, при `q = 1` — конечная; снимок и регистрация — по показанной
    /// (повёрнутой) форме.
    #[test]
    fn fold_rotate_pose_starts_on_first_ray() {
        let style = style480();
        let p = params(&style);
        let cell = Shape::Poly(PolyRing::cell(2, &p));
        let fold = Fold::Rotate {
            pivot: p.center,
            deg: -120.0,
        };
        let mut t = Timing::settled();
        t.nodes = 0.0;
        let pose = present::slot_pose(&t, 2, CELLS, p.center, cell, fold);
        let want = present::rotated(cell, p.center, -120.0);
        assert_eq!(pose.shape, want, "q = 0 — на первом луче");
        assert!(!pose.shown());
        // На первом луче — там же, где ячейка 0.
        let c0 = PolyRing::cell(0, &p).centroid();
        assert!((present::center_of(want) - c0).length() < 1e-3);
        let pose = present::slot_pose(&Timing::settled(), 2, CELLS, p.center, cell, fold);
        assert_eq!(pose.shape, cell, "q = 1 — конечная");
        assert_eq!(pose.scale, 1.0, "без масштаба");
        // Вылет — прежний (масштаб и перенос).
        let fly = present::slot_pose(&Timing::settled(), 2, CELLS, p.center, cell, Fold::Fly);
        assert_eq!(fly.shape, cell);
        // Мусор — исходная форма.
        assert_eq!(present::rotated(cell, p.center, f32::NAN), cell);
        assert_eq!(present::rotated(cell, pos2(f32::INFINITY, 0.0), 30.0), cell);

        // Середина раскрытия: показанное повёрнуто, ввод — по нему.
        let arr = PolyRing {
            fold: true,
            ..PolyRing::new()
        };
        let r = ring(0);
        let rig = Rig::new([600.0, 600.0]).warmed_up();
        let mut e = Engine::default();
        let mut mem = InputMemory::default();
        let mut st = RadialState::default();
        let mid = Timing {
            nodes: 0.12,
            per: 1.0,
            ..Timing::settled()
        };
        let mut pass = 0;
        let _ = rig.frame(vec![], |ui| {
            pass = ui.ctx().cumulative_pass_nr();
            let _ = register_frame(ui, &mut e, &mut mem, &arr, &r, &mut st, Some(mid), false);
        });
        let shown = e.presentation().slots[3];
        assert!(shown.shown() && shown.q > 0.0 && shown.q < 1.0, "{shown:?}");
        let fin = e.slots()[3].shape;
        assert_ne!(shown.shape, fin);
        let want = present::rotated(fin, params(&style).center, -180.0 * (1.0 - shown.q));
        assert_eq!(shown.shape, want);
        let id = widget_id(inst(), TargetKey::Node(nid(3)));
        let resp = rig.ctx().read_response(id).expect("виджет места");
        assert_eq!(
            resp.rect,
            shown.shape.bounds(),
            "регистрация — по показанной"
        );
        let at = present::center_of(shown.shape);
        assert_eq!(
            e.resolve_seen(pass + 1, at, at),
            Some(TargetKey::Node(nid(3)))
        );
    }

    /// Уход и возврат детей-многоугольников (A2): снимок показанной позы и
    /// гашение на месте; смена режима (ряд ↔ плашки) при возврате — сразу
    /// конечная форма (у плашки 8 вершин против 4 у трапеции).
    #[test]
    fn chip_exit_with_poly_shapes() {
        let style = style480();
        let arr = PolyRing::new();
        let run = Run {
            arr: &arr,
            style: &style,
            cap: 8,
        };
        let sq = square(&style);
        let r4 = ring(4);
        let mut e = Engine::default();
        let mut st = RadialState::default();
        st.set_open(Some(nid(1)));
        let _ = run.go(&mut e, &r4, &mut st, "", &[]);
        e.present(&timing_at(0.0), sq, false);
        assert_eq!(e.child_deco().mode, ChildMode::Row);
        let shapes: Vec<Shape> = e.chip_shapes().to_vec();
        assert!(shapes.iter().all(|s| matches!(s, Shape::Poly(_))));
        assert_eq!(
            e.presentation().chips[0].shape,
            shapes[0],
            "у цели — сама форма"
        );

        let _ = run.go(&mut e, &r4, &mut st, "", &[Command::CloseChips]);
        e.present(&timing_at(0.05), sq, false);
        let exits = e.presentation().exits.clone();
        assert_eq!(exits.len(), 4);
        for (j, x) in exits.iter().enumerate() {
            assert_eq!(x.0, kid(j));
            assert_eq!(x.2.shape, shapes[j], "снимок показанной позы");
            assert!((x.2.chip_alpha() - 1.0).abs() < 1e-6);
        }
        e.present(&timing_at(0.12), sq, false);
        let exits = &e.presentation().exits;
        assert_eq!(exits[2].2.shape, shapes[2], "гаснет на месте");
        let a = exits[2].2.chip_alpha();
        assert!(a > 0.0 && a < 1.0, "{a}");

        // Вернулись при пяти детях — плашки: форма сразу конечная.
        let r5 = ring(5);
        let _ = run.go(
            &mut e,
            &r5,
            &mut st,
            "",
            &[Command::Activate(TargetKey::Node(nid(1)))],
        );
        e.present(&timing_at(0.13), sq, false);
        assert_eq!(e.child_deco().mode, ChildMode::Plates);
        assert!(e.presentation().exits.is_empty(), "та же запись вернулась");
        assert!(e.chip_transitions());
        for j in 0..4 {
            let pose = e.presentation().chips[j];
            let Shape::Poly(q) = pose.shape else {
                panic!("{pose:?}");
            };
            assert_eq!(q.points().len(), 8, "плашка");
            assert_eq!(pose.shape, e.chip_shapes()[j], "без смеси форм");
            assert!(pose.fade > 0.0 && pose.fade <= 1.0);
        }
        e.present(&timing_at(0.5), sq, false);
        assert!(!e.chip_transitions());

        // Тот же режим: уход посреди вылета — снимок той позы, что была
        // показана (центроид между родителем и местом).
        let mut e = Engine::default();
        let mut st = RadialState::default();
        st.set_open(Some(nid(1)));
        let _ = run.go(&mut e, &r4, &mut st, "", &[]);
        let half = crate::present::Timing {
            chips: 0.15,
            depart: 0.15,
            chip_per: 1.0,
            ..timing_at(1.1)
        };
        e.present(&half, sq, false);
        let flying = e.presentation().chips[1];
        assert!(flying.shown() && flying.scale < 1.0);
        let Shape::Poly(fq) = flying.shape else {
            panic!("{flying:?}");
        };
        assert!(
            sq.expand(1e-3).contains_rect(fq.bounds()),
            "прижат к квадрату"
        );
        let _ = run.go(&mut e, &r4, &mut st, "", &[Command::CloseChips]);
        e.present(&half, sq, false);
        let x = e
            .presentation()
            .exits
            .iter()
            .find(|x| x.0 == kid(1))
            .unwrap();
        assert_eq!(x.2.shape, flying.shape, "снимок — показанная поза");
    }

    /// Масштаб от базы вида (R-F3): база 317 — при 480 сторона 317 и
    /// `k = 1`, при 200 — `k ≈ 0,63`, класс `Compact`; мусор — `k = 1`; база
    /// 480 — прежнее поведение (растёт с квадратом).
    #[test]
    fn scale_from_base_side() {
        use crate::place::view_scale;
        let fan = PolyRing {
            base: 317.0,
            ..PolyRing::new()
        };
        let base = fan.base_side();
        let v = view_scale(480.0, base);
        assert!(
            v.own_base && v.k == 1.0 && v.side == 317.0 && v.diameter == 480.0,
            "{v:?}"
        );
        let v = view_scale(200.0, base);
        assert!((v.k - 200.0 / 317.0).abs() < 1e-6 && (v.k - 0.63).abs() < 0.005);
        assert!((v.side - 200.0).abs() < 1e-3);
        assert_eq!(
            geom::class_with_min(v.diameter, 160.0, None),
            Class::Compact
        );
        for junk in [f32::NAN, f32::INFINITY, -5.0] {
            let v = view_scale(junk, base);
            assert!(
                v.k == 1.0 && v.side == 317.0 && v.diameter == 480.0,
                "{junk}: {v:?}"
            );
        }
        let v = view_scale(100.0, f32::NAN);
        assert!(!v.own_base && v.side == 100.0, "мусорная база — 480");
        // База 480 — как раньше: квадрат и диаметр — сама сторона.
        for d in [640.0, 480.0, 200.0, 0.0] {
            let v = view_scale(d, PolyRing::new().base_side());
            assert!(!v.own_base && v.side == d && v.diameter == d && v.k == d / 480.0);
        }
        // Мелкий квадрат — класс `Hub`.
        let v = view_scale(100.0, base);
        assert_eq!(geom::class_with_min(v.diameter, 160.0, None), Class::Hub);
    }

    /// Прокол (Ф1): с ним угол прямоугольника вне всех форм и подложек
    /// уходит миру (HUD), без него — поглощается (`show`/`show_in`, R-C3);
    /// формы с проколом работают как прежде.
    #[test]
    fn puncture_passes_bbox_corners_to_world() {
        let arr = PolyRing::new();
        let r = ring(3);
        // Угол прямоугольника ребёнка ряда вне форм, ленты и подложки.
        let mut e = Engine::default();
        let mut st = RadialState::default();
        st.set_open(Some(nid(1)));
        settle(&mut e, &arr, &r, &mut st, "", 1);
        let in_shape = |q: Pos2| {
            e.slots().iter().any(|s| s.shape.contains(q))
                || e.chip_shapes().iter().any(|s| s.contains(q))
                || e.decor().hub.contains(q)
        };
        let in_plate = |q: Pos2| {
            e.backdrop().outline.is_some_and(|o| o.contains(q))
                || e.child_deco().plate.is_some_and(|o| o.contains(q))
        };
        let near = |q: Pos2, d: f32| {
            [vec2(d, 0.0), vec2(-d, 0.0), vec2(0.0, d), vec2(0.0, -d)]
                .iter()
                .any(|&o| in_shape(q + o) || in_plate(q + o))
        };
        let corner = points(1.3)
            .find(|&q| {
                e.chip_shapes()
                    .iter()
                    .any(|s| s.bounds().shrink(2.0).contains(q))
                    && !in_shape(q)
                    && !in_plate(q)
                    && !near(q, 2.0)
            })
            .expect("угол прямоугольника ребёнка вне форм");
        let kid0 = present::center_of(e.chip_shapes()[0]);

        for puncture in [false, true] {
            let rig = Rig::new([600.0, 600.0]).warmed_up();
            let mut s = Scene {
                e: Engine::default(),
                mem: InputMemory::default(),
                st: RadialState::default(),
                puncture,
            };
            s.st.set_open(Some(nid(1)));
            let _ = s.world_frame(&rig, &arr, &r, vec![]);
            let _ = s.world_frame(&rig, &arr, &r, vec![egui::Event::PointerMoved(corner)]);
            let (io, _) = s.world_frame(&rig, &arr, &r, vec![egui::Event::PointerMoved(corner)]);
            assert!(
                !io.pointer_over() && io.covered.is_none(),
                "{puncture}: {io:?}"
            );
            let (io, world) = s.world_frame(&rig, &arr, &r, ev::click(corner, Modifiers::NONE));
            assert!(io.cmds.is_empty(), "{puncture}: {:?}", io.cmds);
            assert_eq!(world, puncture, "прокол {puncture}: угол миру");
            assert_eq!(io.press_hit, !puncture);
            // Ребёнок — по-прежнему цель.
            let _ = s.world_frame(&rig, &arr, &r, vec![egui::Event::PointerMoved(kid0)]);
            let (io, world) = s.world_frame(&rig, &arr, &r, ev::click(kid0, Modifiers::NONE));
            assert!(!world, "{puncture}");
            assert_eq!(
                io.cmds,
                [Command::Activate(TargetKey::Chip(kid(0)))],
                "{puncture}"
            );
        }
    }

    /// AccessKit (R-C4): «ещё…» — кнопка «Ещё (стр. 1 из 2)», `Click`
    /// листает страницы детей.
    #[test]
    fn a11y_more_chip_is_button_with_page() {
        let arr = PolyRing {
            kids_page: Some(6),
            ..PolyRing::new()
        };
        let r = ring(9);
        let rig = Rig::new([600.0, 600.0]).with_accesskit().warmed_up();
        let mut s = Scene {
            e: Engine::default(),
            mem: InputMemory::default(),
            st: RadialState::default(),
            puncture: false,
        };
        s.st.set_open(Some(nid(1)));
        let more_id = widget_id(inst(), TargetKey::ChipMore);
        let _ = s.described(&rig, &arr, &r, vec![]);
        let (_, out) = s.described(&rig, &arr, &r, vec![]);
        let label = |out: &FrameOutput| {
            let u = out.accesskit_update().expect("AccessKit");
            u.nodes
                .iter()
                .find(|(id, _)| *id == more_id.accesskit_id())
                .map(|(_, n)| {
                    (
                        n.label().map(str::to_owned),
                        n.role(),
                        n.supports_action(Action::Click),
                    )
                })
        };
        assert_eq!(
            label(&out),
            Some((Some("Ещё (стр. 1 из 2)".to_owned()), Role::Button, true))
        );
        let click = egui::Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
            action: Action::Click,
            target_tree: egui::accesskit::TreeId::ROOT,
            target_node: more_id.accesskit_id(),
            data: None,
        });
        let (io, _) = s.described(&rig, &arr, &r, vec![click]);
        assert!(
            io.cmds.contains(&Command::Activate(TargetKey::ChipMore)),
            "{:?}",
            io.cmds
        );
        assert_eq!(s.e.frame().kid_page.map(|k| k.page), Some(1));
        let (_, out) = s.described(&rig, &arr, &r, vec![]);
        assert_eq!(
            label(&out).and_then(|l| l.0),
            Some("Ещё (стр. 2 из 2)".to_owned())
        );
    }

    /// Кадр с описанием целей для AccessKit (как `place::Pass::pointer`).
    fn described_frame(
        ui: &mut Ui,
        e: &mut Engine,
        mem: &mut InputMemory,
        arr: &PolyRing,
        r: &Radial<'_, Act>,
        st: &mut RadialState,
    ) -> Interactions {
        let puncture = false;
        let style = style480();
        let p = params(&style);
        let fin = FrameInput::new(8, "");
        let mut ev = Vec::new();
        let _ = e.run(arr, &p, r, st, &fin, &[], &mut ev);
        let pass = ui.ctx().cumulative_pass_nr();
        let opts = InputOptions {
            hub_only: false,
            enabled: true,
            hub_focusable: true,
            roving: None,
            backdrop: None,
            pan: None,
            pass,
            list_layer: None,
            puncture,
            culled: false,
        };
        e.present(&Timing::settled(), square(&style), false);
        let io = {
            let d = Describer {
                radial: r,
                frame: e.frame(),
                panel: PanelRole::Navigation,
                hub_only: false,
                hub_focusable: true,
                active: None,
                armed: None,
                hub_badge: None,
                hub_progress: None,
                list: false,
                focus_only_hub: false,
            };
            input::register(ui, None, e, mem, inst(), &opts, &mut |u, id, key, rect| {
                d.describe(u, id, key, rect);
            })
        };
        let _ = e.run_more(arr, &p, r, st, &fin, &io.cmds, &mut ev);
        e.seal(pass);
        io
    }
}

// ---------------------------------------------------------------------------
// Этап 4: колесо — раскладка, горячий сектор вместо `state.open`.
// ---------------------------------------------------------------------------

mod wheel {
    use super::*;
    use crate::arrange::{ChildMode, ChildrenStyle, WheelArrangement};
    use crate::engine::WheelMemory;
    use crate::geom::Shape;
    use crate::present::center_of;

    /// Шесть узлов-действий `n0..n5`; у `n1` — `kids` детей `k0..`.
    fn model(kids: usize) -> Radial<'static, Act> {
        let mut r = Radial::new();
        for (i, l) in LABELS.iter().enumerate().take(6) {
            if i == 1 {
                let mut n = Node::container("Набор").id(("n", i));
                for j in 0..kids {
                    n = n.child(Child::new(format!("Дитя {j}"), Act::Child).id(("k", j)));
                }
                r.push(n);
            } else {
                r.push(Node::new(*l, Act::N(i)).id(("n", i)));
            }
        }
        r
    }

    fn at_sector(p: &Params<'_>, k: usize, r: f32) -> Pos2 {
        p.center + Vec2::angled((-90.0 + 45.0 * k as f32).to_radians()) * r
    }

    #[test]
    fn wheel_layout_eight_from_top() {
        let style = style480();
        let p = params(&style);
        let arr = WheelArrangement;
        let mut e = Engine::default();
        let mut st = RadialState::default();
        let fin = FrameInput::new(8, "");
        run_fin(&mut e, &arr, &p, &nodes(5), &mut st, &fin, &[]);
        // Пять мест: 0..4 сверху по часовой; позиции 5..7 пусты.
        assert_eq!(e.slots().len(), 5);
        for (i, want) in [-90.0_f32, -45.0, 0.0, 45.0, 90.0].into_iter().enumerate() {
            let v = e.slots()[i].shape.bounds().center() - p.center;
            let a = v.y.atan2(v.x).to_degrees();
            assert!((a - want).abs() < 1.0, "место {i}: {a}");
            assert_eq!(e.slots()[i].order, i);
            assert_eq!(
                e.resolve(at_sector(&p, i, 95.0)),
                Some(TargetKey::Node(nid(i)))
            );
        }
        for k in 5..8 {
            let q = at_sector(&p, k, 95.0);
            assert_eq!(e.resolve(q), None, "позиция {k} пуста: не регистрируется");
            assert_eq!(e.resolve_seen(1, q, q), None);
        }
        assert_eq!(e.resolve(p.center), Some(TargetKey::Hub));

        // Двенадцать узлов: семь мест и «Ещё» в позиции 7.
        let mut st = RadialState::default();
        run_fin(&mut e, &arr, &p, &nodes(12), &mut st, &fin, &[]);
        assert_eq!(e.slots().len(), 8);
        assert!(matches!(e.frame().items[7].kind, ItemKind::Nav { .. }));
        assert_eq!(e.frame().pages.count(), 2);
        assert_eq!(
            e.resolve(at_sector(&p, 7, 95.0)),
            Target::Slot(7).key(e.frame())
        );
        // Выше восьми — не больше восьми мест, вместимость зажата.
        assert_eq!(arr.fit_capacity(&p), 8);
        let big = FrameInput::new(99, "");
        let mut st = RadialState::default();
        run_fin(&mut e, &arr, &p, &nodes(20), &mut st, &big, &[]);
        assert_eq!(e.slots().len(), 8);
    }

    #[test]
    fn hot_sector_opens_kids_without_state_open() {
        let style = style480();
        let p = params(&style);
        let arr = WheelArrangement;
        let r = model(3);
        let mut e = Engine::default();
        let mut st = RadialState::default();
        let mut mem = WheelMemory::default();
        let fin = FrameInput::new(8, "");
        let ev = run_fin(&mut e, &arr, &p, &r, &mut st, &fin, &[]);
        assert!(ev.is_empty() && e.chip_shapes().is_empty());

        // Наведение на сектор 1 с детьми — он горячий.
        let over1 = at_sector(&p, 1, 95.0);
        let hot = e.wheel_hot(&r, &p, &mut mem, Some(over1), None, false);
        assert_eq!(hot, Some(nid(1)));
        assert_eq!(mem.hot, hot);
        let open = FrameInput::new(8, "").with_open_override(hot);
        let ev = run_fin(&mut e, &arr, &p, &r, &mut st, &open, &[]);
        assert_eq!(e.frame().chips.len(), 3);
        assert_eq!(e.chip_shapes().len(), 3);
        for s in e.chip_shapes() {
            let Shape::Poly(q) = s else {
                panic!("плитка — многоугольник: {s:?}");
            };
            assert_eq!(q.points().len(), 4);
        }
        assert_eq!(e.child_deco().mode, ChildMode::Tiles);
        assert_eq!(st.open, None, "RadialState::open не пишется");
        assert!(ev.iter().all(|x| !matches!(x, RadialEvent::Opened(_))));
        assert_eq!(e.frame().open, Some(nid(1)));
        assert!(e.frame().items[1].flags.open && e.frame().hot_open);

        // Нажатие на сектор-контейнер, раскрытый горячим: состояния и `Opened` нет.
        let key = TargetKey::Node(nid(1));
        let ev = run_fin(
            &mut e,
            &arr,
            &p,
            &r,
            &mut st,
            &open,
            &[Command::Activate(key), Command::Expand(key)],
        );
        assert!(ev.iter().all(|x| !matches!(x, RadialEvent::Opened(_))));
        assert_eq!(st.open, None);
        // Закрытие чипов не трогает горячий сектор.
        run_fin(&mut e, &arr, &p, &r, &mut st, &open, &[Command::CloseChips]);
        assert_eq!(e.frame().chips.len(), 3);

        // Указатель на плитке и в зазоре до неё — горячий держится.
        let tile = center_of(e.chip_shapes()[1]);
        assert_eq!(
            e.wheel_hot(&r, &p, &mut mem, Some(tile), None, false),
            Some(nid(1))
        );
        let gap = at_sector(&p, 1, 135.0);
        assert_eq!(
            e.wheel_hot(&r, &p, &mut mem, Some(gap), None, false),
            Some(nid(1))
        );
        // Далеко за гистерезисом — никто; соседний сектор — он.
        let far = p.center + vec2(0.0, -230.0);
        assert_eq!(e.wheel_hot(&r, &p, &mut mem, Some(far), None, false), None);
        let over3 = at_sector(&p, 3, 95.0);
        assert_eq!(
            e.wheel_hot(&r, &p, &mut mem, Some(over3), None, false),
            Some(nid(3))
        );
        // Горячий без детей ничего не раскрывает.
        let open3 = FrameInput::new(8, "").with_open_override(mem.hot);
        run_fin(&mut e, &arr, &p, &r, &mut st, &open3, &[]);
        assert!(e.chip_shapes().is_empty() && e.frame().open.is_none());

        // Roving сменился — горячий следует за клавиатурой; ребёнок — родитель.
        let kb = Some(TargetKey::Node(nid(1)));
        assert_eq!(e.wheel_hot(&r, &p, &mut mem, None, kb, false), Some(nid(1)));
        // Без смены roving и без указателя горячий не трогается.
        assert_eq!(e.wheel_hot(&r, &p, &mut mem, None, kb, false), Some(nid(1)));
        assert!(mem.gesture.is_none());
        // Состояние приложения не мешает: `state.open` игнорируется.
        st.set_open(Some(nid(1)));
        let none = FrameInput::new(8, "").with_open_override(None);
        run_fin(&mut e, &arr, &p, &r, &mut st, &none, &[]);
        assert!(e.chip_shapes().is_empty());
        assert_eq!(st.open, Some(nid(1).value()), "не читается и не пишется");
    }

    /// Дети — цели `Chip` у обоих видов; «ещё…» — `ChipMore`; выноски — с
    /// указателем.
    #[test]
    fn tiles_and_callouts_targets() {
        let style = style480();
        let arr = WheelArrangement;
        for children in [ChildrenStyle::Tiles, ChildrenStyle::Callouts] {
            let p = Params {
                children,
                ..params(&style)
            };
            let r = model(10);
            let mut e = Engine::default();
            let mut st = RadialState::default();
            let open = FrameInput::new(8, "").with_open_override(Some(nid(1)));
            run_fin(&mut e, &arr, &p, &r, &mut st, &open, &[]);
            // 10 детей: 6 и «ещё…».
            assert_eq!(e.frame().chips.len(), 7, "{children:?}");
            assert_eq!(e.chip_shapes().len(), 7);
            let keys: Vec<_> = e.frame().chips.iter().map(|c| c.key()).collect();
            assert_eq!(keys[0], TargetKey::Chip(RadialId::new(("k", 0usize))));
            assert_eq!(keys[6], TargetKey::ChipMore);
            match children {
                ChildrenStyle::Tiles => {
                    assert_eq!(e.child_deco().mode, ChildMode::Tiles);
                    assert!(e.child_deco().leader.is_none());
                }
                ChildrenStyle::Callouts => {
                    assert_eq!(e.child_deco().mode, ChildMode::Callouts);
                    let (lead, j) = e.child_deco().leader.expect("указатель");
                    assert!(j < 7);
                    assert!(lead.iter().all(|q| q.x.is_finite() && q.y.is_finite()));
                }
            }
            // Каждая плитка/выноска — цель по своей форме.
            let square = Rect::from_center_size(p.center, Vec2::splat(p.diameter));
            e.present(&crate::present::Timing::settled(), square, false);
            e.seal(2);
            for (j, k) in keys.iter().enumerate() {
                let c = center_of(e.chip_shapes()[j]);
                assert_eq!(e.resolve_seen(3, c, c), Some(*k), "{children:?} {j}");
            }
        }
    }

    /// Модель приложения уменьшилась между кадрами: `wheel_hot` смотрит
    /// кадр прошлого прохода, и индекс узла с детьми может не существовать —
    /// без паники, горячего нет (регресс Task 19, нашёл стресс).
    #[test]
    fn wheel_hot_survives_model_shrunk_since_last_frame() {
        let style = style480();
        let p = params(&style);
        let arr = WheelArrangement;
        let r = model(3);
        let mut e = Engine::default();
        let mut st = RadialState::default();
        let mut mem = WheelMemory::default();
        run_fin(&mut e, &arr, &p, &r, &mut st, &FrameInput::new(8, ""), &[]);
        // Узлов стало один: у кадра движка узел 1 (с детьми) ещё есть.
        let small = nodes(1);
        for k in 0..6 {
            let at = at_sector(&p, k, 95.0);
            let _ = e.wheel_hot(&small, &p, &mut mem, Some(at), None, false);
            let _ = e.wheel_hot(&small, &p, &mut mem, Some(at), None, true);
        }
    }

    /// Бенч кадра движка колеса (этап 4, Task 19): `Engine::run` с
    /// `WheelArrangement` на 8 и 64 узлах (страницы по восемь), у узла 5 —
    /// 10 детей (семь плиток или выноски), горячий сектор обходит все восемь
    /// каждые 3 кадра через `wheel_hot` (как жест), фильтр меняется каждые 3
    /// кадра. Бюджет — p50 ≤ 300 мкс в release. Запуск:
    /// `cargo test --release -p egui-radial --lib wheel_engine_frame_budget -- --ignored --nocapture`.
    #[test]
    #[ignore = "бенч: release, -- --ignored --nocapture"]
    fn wheel_engine_frame_budget() {
        const QUERIES: [&str; 6] = ["", "у", "уз", "узе", "узел 1", "узел 12"];
        let style = style480();
        let arr = WheelArrangement;
        println!("| дети | узлов | p50 мкс | p95 мкс | p99 мкс |");
        for children in [ChildrenStyle::Tiles, ChildrenStyle::Callouts] {
            let p = Params {
                children,
                ..params(&style)
            };
            for n in [8usize, 64] {
                let labels: Vec<String> = (0..n).map(|i| format!("Узел {i}")).collect();
                let mut r = Radial::new();
                for (i, l) in labels.iter().enumerate() {
                    let mut node = Node::new(l.as_str(), Act::N(i)).id(("n", i));
                    if i % 8 == 5 || i % 8 == 2 {
                        let kids = if i % 8 == 5 { 10 } else { 3 };
                        for j in 0..kids {
                            node = node.child(Child::new("Пункт", Act::Child).id(("c", i, j)));
                        }
                    }
                    r.push(node);
                }
                let mut state = RadialState::default();
                let mut engine = Engine::default();
                let mut mem = WheelMemory::default();
                let mut ev = Vec::new();
                let mut us = Vec::new();
                for f in 0..3000 {
                    let k = (f / 3) % 8;
                    let ang = (-90.0 + 45.0 * k as f32 + 8.0 * ((f % 3) as f32 - 1.0)).to_radians();
                    let rad = 95.0 + 70.0 * ((f / 24) % 2) as f32;
                    let ptr = p.center + Vec2::angled(ang) * rad;
                    let fin = FrameInput::new(8, QUERIES[(f / 3) % QUERIES.len()]);
                    let t0 = std::time::Instant::now();
                    let hot = engine.wheel_hot(&r, &p, &mut mem, Some(ptr), None, true);
                    let fin = fin.with_open_override(hot);
                    let _ = engine.run(&arr, &p, &r, &mut state, &fin, &[], &mut ev);
                    let dt = t0.elapsed().as_secs_f64() * 1e6;
                    ev.clear();
                    if f >= 300 {
                        us.push(dt);
                    }
                }
                us.sort_by(f64::total_cmp);
                let pct = |q: f64| us[((us.len() - 1) as f64 * q).round() as usize];
                println!(
                    "| {children:?} | {n:>5} | {:>7.1} | {:>7.1} | {:>7.1} |",
                    pct(0.5),
                    pct(0.95),
                    pct(0.99)
                );
                if !cfg!(debug_assertions) {
                    assert!(
                        pct(0.5) <= 300.0,
                        "кадр движка колеса {children:?} {n}: {} мкс",
                        pct(0.5)
                    );
                }
            }
        }
    }
}
