//! Ввод встроенной панели (Task 8, спека §7.9): узлы-виджеты, поглощение
//! нарисованного, сквозной ввод пустого места, `show`/`show_in`.
//!
//! Фикстура U8 в виде встроенной панели: экран 600 × 600, под панелью —
//! холст мира `click_and_drag` на весь экран (зарегистрирован раньше, то есть
//! ниже в том же слое), поверх — `Orbit::show_in` в квадрате 480 с центром
//! (300, 300). При 480 pt стиль не масштабируется: кольцо 124, узел 50,
//! хаб 60; четыре узла стоят сверху, справа, снизу и слева.

use std::cell::{Cell, RefCell};

use egui::{
    Align2, Event, Id, Modifiers, PointerButton, Pos2, Rect, Sense, TouchDeviceId, TouchId,
    TouchPhase, Ui, UiBuilder, Vec2, Visuals, pos2, vec2,
};
use egui_radial::{
    Class, Node, Orbit, Radial, RadialEvent, RadialOutput, RadialState, RadialStyle, Size,
};
use egui_test_rig::{Rig, ev};

const M: Modifiers = Modifiers::NONE;
const C: Pos2 = Pos2::new(300.0, 300.0);
const RING: f32 = 124.0;
const NODE_R: f32 = 25.0;
/// Пустое место панели: между хабом (r 30) и кольцом.
const EMPTY: Pos2 = Pos2::new(300.0, 240.0);

/// Центр узла `i` из `n` (от верха по часовой).
fn node(i: usize, n: usize) -> Pos2 {
    let a = (-90.0 + 360.0 * i as f32 / n as f32).to_radians();
    C + RING * vec2(a.cos(), a.sin())
}

fn square() -> Rect {
    Rect::from_center_size(C, Vec2::splat(480.0))
}

fn style() -> RadialStyle {
    RadialStyle::from_visuals(&Visuals::dark())
}

fn rig() -> Rig {
    Rig::new([600.0, 600.0]).warmed_up()
}

/// Четыре узла: действие 1, индикатор, выключенное действие 3, действие 4.
fn radial() -> Radial<'static, u32> {
    Radial::new()
        .node(Node::new("Один", 1))
        .node(Node::gauge("Индикатор", 0.5))
        .node(Node::new("Три", 3).enabled(false))
        .node(Node::new("Четыре", 4))
}

#[derive(Default)]
struct Seen {
    canvas_clicked: bool,
    canvas_dragged: bool,
    events: Vec<RadialEvent<u32>>,
    pointer_over: bool,
}

/// Кадр фикстуры U8: холст, затем панель `show_in` поверх.
fn scene<'a>(seen: &'a RefCell<Seen>, state: &'a RefCell<RadialState>) -> impl FnMut(&mut Ui) + 'a {
    move |ui: &mut Ui| {
        let canvas = ui.interact(ui.max_rect(), Id::unique("canvas"), Sense::click_and_drag());
        let out = Orbit::new("u8")
            .style(style())
            .size(Size::Fixed(480.0))
            .show_in(ui, square(), &radial(), &mut state.borrow_mut());
        let mut s = seen.borrow_mut();
        s.canvas_clicked |= canvas.clicked();
        s.canvas_dragged |= canvas.dragged();
        s.events.extend(out.events);
        s.pointer_over = out.pointer_over;
    }
}

fn touch(phase: TouchPhase, pos: Pos2) -> Event {
    Event::Touch {
        device_id: TouchDeviceId(1),
        id: TouchId(0),
        phase,
        pos,
        force: None,
    }
}

/// Тап пальцем, как его шлёт egui-winit: без предварительного наведения,
/// всё в одном кадре (`docs/RADIAL-SPIKE.md`, §7.9 п.6).
fn tap(pos: Pos2) -> Vec<Event> {
    vec![
        touch(TouchPhase::Start, pos),
        Event::PointerMoved(pos),
        ev::pointer_button(pos, PointerButton::Primary, true, M),
        touch(TouchPhase::End, pos),
        ev::pointer_button(pos, PointerButton::Primary, false, M),
        Event::PointerGone,
    ]
}

fn actions(events: &[RadialEvent<u32>]) -> Vec<u32> {
    events
        .iter()
        .filter_map(|e| match e {
            RadialEvent::Action(a) => Some(*a),
            _ => None,
        })
        .collect()
}

#[test]
fn click_on_empty_space_reaches_canvas_below() {
    let rig = rig();
    let (seen, state) = (RefCell::default(), RefCell::default());
    let mut f = scene(&seen, &state);
    rig.frame(vec![], &mut f);
    rig.frame(ev::click(EMPTY, M), &mut f);
    let s = seen.borrow();
    assert!(s.canvas_clicked, "пустое место панели — миру");
    assert!(s.events.is_empty(), "{:?}", s.events);
}

#[test]
fn click_on_node_does_not_reach_canvas() {
    let rig = rig();
    let (seen, state) = (RefCell::default(), RefCell::default());
    let mut f = scene(&seen, &state);
    rig.frame(vec![], &mut f);
    rig.frame(ev::click(node(0, 4), M), &mut f);
    let s = seen.borrow();
    assert_eq!(actions(&s.events), [1]);
    assert!(!s.canvas_clicked, "узел поглотил клик");
}

#[test]
fn click_on_indicator_or_disabled_node_is_absorbed() {
    for (i, what) in [(1, "индикатор"), (2, "выключенный узел")] {
        let rig = rig();
        let (seen, state) = (RefCell::default(), RefCell::default());
        let mut f = scene(&seen, &state);
        rig.frame(vec![], &mut f);
        rig.frame(ev::click(node(i, 4), M), &mut f);
        // У края (ближе 5 pt к границе круга) — тоже поглощено: узел не
        // отключён через `Ui::disable`, он зарегистрирован включённым.
        let edge = node(i, 4) + vec2(NODE_R - 2.0, 0.0);
        rig.frame(ev::click(edge, M), &mut f);
        let s = seen.borrow();
        assert!(s.events.is_empty(), "{what}: {:?}", s.events);
        assert!(!s.canvas_clicked, "{what}: мир клик не получил");
    }
}

#[test]
fn press_on_node_and_drag_20pt_does_not_pan_canvas() {
    let rig = rig();
    let (seen, state) = (RefCell::default(), RefCell::default());
    let mut f = scene(&seen, &state);
    rig.frame(vec![], &mut f);
    let from = node(0, 4);
    rig.drag(from, from + vec2(0.0, 20.0), 4, M, &mut f);
    let s = seen.borrow();
    assert!(!s.canvas_dragged, "мир не панорамируется");
    assert!(!s.canvas_clicked);
    assert!(s.events.is_empty(), "тяга — не клик: {:?}", s.events);
}

#[test]
fn tap_without_hover_activates_node() {
    let rig = rig();
    let (seen, state) = (RefCell::default(), RefCell::default());
    let mut f = scene(&seen, &state);
    rig.frame(vec![], &mut f); // указателя нет вовсе
    rig.frame(tap(node(3, 4)), &mut f);
    let s = seen.borrow();
    assert_eq!(actions(&s.events), [4], "тап без hover попал в узел");
    assert!(!s.canvas_clicked, "и не ушёл миру");
}

#[test]
fn release_on_neighbor_node_is_not_a_click_on_neighbor() {
    let rig = rig();
    let (seen, state) = (RefCell::default(), RefCell::default());
    let mut f = scene(&seen, &state);
    rig.frame(vec![], &mut f);
    rig.drag(node(0, 4), node(3, 4), 4, M, &mut f);
    let s = seen.borrow();
    assert!(s.events.is_empty(), "ни A, ни B: {:?}", s.events);
    assert!(!s.canvas_dragged && !s.canvas_clicked);
    drop(s);

    // Контроль: после отмены следующий клик по соседу работает.
    rig.frame(ev::click(node(3, 4), M), &mut f);
    assert_eq!(actions(&seen.borrow().events), [4]);
}

#[test]
fn corner_of_circle_bbox_absorbs_without_action() {
    let rig = rig();
    let (seen, state) = (RefCell::default(), RefCell::default());
    let mut f = scene(&seen, &state);
    rig.frame(vec![], &mut f);
    // Угол квадрата узла справа: в квадрате, но вне круга (32,5 > 25).
    let corner = node(1, 4) + vec2(NODE_R - 2.0, NODE_R - 2.0);
    assert!(corner.distance(node(1, 4)) > NODE_R);
    // Узел справа — индикатор; берём верхний (действие) для честности.
    let corner0 = node(0, 4) + vec2(NODE_R - 2.0, -(NODE_R - 2.0));
    for p in [corner, corner0] {
        rig.frame(ev::click(p, M), &mut f);
    }
    let s = seen.borrow();
    assert!(s.events.is_empty(), "угол — без действия: {:?}", s.events);
    assert!(!s.canvas_clicked, "угол поглощён");
}

#[test]
fn show_allocates_square_and_show_in_does_not() {
    let rig = rig();
    let mut state = RadialState::default();
    let r = radial();
    let shown = Cell::new((Rect::NOTHING, Rect::NOTHING, Rect::NOTHING));
    rig.frame(vec![], |ui| {
        let before = ui.cursor();
        let out = Orbit::new("show")
            .style(style())
            .size(Size::Fixed(200.0))
            .align(Align2::LEFT_TOP)
            .show(ui, &r, &mut state);
        shown.set((before, ui.cursor(), out.used_rect));
    });
    let (before, after, used) = shown.get();
    assert_eq!(used.size(), Vec2::splat(200.0));
    assert_eq!(used.min, before.min, "LEFT_TOP — у курсора");
    assert!(
        after.min.y >= used.max.y,
        "курсор ушёл за квадрат: {after:?}"
    );

    let inside = Cell::new((Rect::NOTHING, Rect::NOTHING, Rect::NOTHING, Rect::NOTHING));
    rig.frame(vec![], |ui| {
        let (before, min_before) = (ui.cursor(), ui.min_rect());
        let area = Rect::from_min_size(pos2(50.0, 60.0), vec2(300.0, 200.0));
        let out = Orbit::new("show_in")
            .style(style())
            .size(Size::Fixed(150.0))
            .show_in(ui, area, &r, &mut state);
        assert_eq!(ui.min_rect(), min_before, "show_in не растит min_rect");
        inside.set((before, ui.cursor(), out.used_rect, area));
    });
    let (before, after, used, area) = inside.get();
    assert_eq!(before, after, "show_in не двигает курсор");
    assert_eq!(used.size(), Vec2::splat(150.0));
    assert_eq!(used.center(), area.center(), "по умолчанию — по центру");
}

#[test]
fn two_instances_have_independent_response_ids() {
    let rig = rig();
    let (a, b) = (
        RefCell::new(RadialState::default()),
        RefCell::new(RadialState::default()),
    );
    let events = RefCell::new((Vec::new(), Vec::new()));
    let left = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 300.0));
    let right = Rect::from_min_size(pos2(300.0, 0.0), vec2(300.0, 300.0));
    let ids = Cell::new((Id::NULL, Id::NULL));
    let mut f = |ui: &mut Ui| {
        let r = radial();
        let oa = Orbit::new("a")
            .style(style())
            .size(Size::Fixed(300.0))
            .show_in(ui, left, &r, &mut a.borrow_mut());
        let ob = Orbit::new("b")
            .style(style())
            .size(Size::Fixed(300.0))
            .show_in(ui, right, &r, &mut b.borrow_mut());
        ids.set((ui.scope_id().with("a"), ui.scope_id().with("b")));
        let mut e = events.borrow_mut();
        e.0.extend(oa.events);
        e.1.extend(ob.events);
    };
    rig.frame(vec![], &mut f);
    // Верхний узел левой панели: кольцо 124 · 300/480.
    let top_left = left.center() - vec2(0.0, RING * 300.0 / 480.0);
    rig.frame(ev::click(top_left, M), &mut f);
    {
        let e = events.borrow();
        assert_eq!(actions(&e.0), [1]);
        assert!(e.1.is_empty(), "правая панель не задета: {:?}", e.1);
    }
    assert_eq!(
        a.borrow().selected,
        Some(radial().nodes().next().unwrap().data().id().0)
    );
    assert_eq!(b.borrow().selected, None);

    // Узлы с одинаковыми RadialId у двух экземпляров — разные виджеты.
    let (ia, ib) = ids.get();
    let rid = radial().nodes().next().unwrap().data().id();
    let (wa, wb) = (rid.egui_id(ia), rid.egui_id(ib));
    assert_ne!(wa, wb);
    let ctx = rig.ctx();
    let (ra, rb) = (ctx.read_response(wa), ctx.read_response(wb));
    assert!(ra.is_some() && rb.is_some(), "оба узла зарегистрированы");
    assert_ne!(ra.unwrap().rect, rb.unwrap().rect);
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "один Id")]
fn same_instance_id_twice_panics_in_debug() {
    let rig = rig();
    let mut state = RadialState::default();
    let r = radial();
    rig.frame(vec![], |ui| {
        for _ in 0..2 {
            let _ = Orbit::new("twin")
                .style(style())
                .show_in(ui, square(), &r, &mut state);
        }
    });
}

#[test]
fn fit_square_follows_available_and_class_hub_below_min() {
    let rig = Rig::new([1000.0, 1000.0]).warmed_up();
    let r = radial();
    let run = |w: f32, h: f32| -> RadialOutput<u32> {
        let mut state = RadialState::default();
        let out = RefCell::new(None);
        rig.frame(vec![], |ui| {
            let area = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
            let o = ui
                .scope_builder(UiBuilder::new().max_rect(area), |ui| {
                    Orbit::new(("fit", w.to_bits(), h.to_bits()))
                        .style(style())
                        .size(Size::Fit {
                            min: 160.0,
                            max: 640.0,
                        })
                        .show(ui, &r, &mut state)
                })
                .inner;
            *out.borrow_mut() = Some(o);
        });
        out.into_inner().unwrap()
    };
    let o = run(300.0, 500.0);
    assert_eq!(o.used_rect.size(), Vec2::splat(300.0), "по меньшей стороне");
    assert_eq!(o.class, Class::Compact);
    let o = run(900.0, 900.0);
    assert_eq!(o.used_rect.size(), Vec2::splat(640.0), "зажат сверху");
    assert_eq!(o.class, Class::Full);
    let o = run(120.0, 400.0);
    assert_eq!(
        o.used_rect.size(),
        Vec2::splat(120.0),
        "меньше min — сколько есть"
    );
    assert_eq!(o.class, Class::Hub);

    // Класс Hub: регистрируется только хаб, нажатие — `HubClicked`.
    let area = Rect::from_min_size(Pos2::ZERO, vec2(120.0, 120.0));
    let (seen, state) = (
        RefCell::new(Vec::new()),
        RefCell::new(RadialState::default()),
    );
    let canvas = Cell::new(false);
    let mut f = |ui: &mut Ui| {
        let c = ui.interact(ui.max_rect(), Id::unique("canvas"), Sense::click_and_drag());
        let o = Orbit::new("hub")
            .style(style())
            .size(Size::Fit {
                min: 160.0,
                max: 640.0,
            })
            .show_in(ui, area, &r, &mut state.borrow_mut());
        assert_eq!(o.class, Class::Hub);
        seen.borrow_mut().extend(o.events);
        canvas.set(canvas.get() | c.clicked());
    };
    rig.frame(vec![], &mut f);
    // Где был бы верхний узел (кольцо 124 · 120/480 = 31) — пусто.
    rig.frame(ev::click(pos2(60.0, 60.0 - 31.0), M), &mut f);
    assert!(seen.borrow().is_empty());
    assert!(canvas.get(), "узлов нет — клик миру");
    rig.frame(ev::click(area.center(), M), &mut f);
    assert_eq!(*seen.borrow(), [RadialEvent::HubClicked]);
    assert!(!state.borrow().collapsed, "в классе Hub хаб не сворачивает");
}

#[test]
fn pointer_over_true_over_node_false_over_empty() {
    let rig = rig();
    let (seen, state) = (RefCell::default(), RefCell::default());
    let mut f = scene(&seen, &state);
    rig.frame(vec![], &mut f);
    rig.frame(vec![Event::PointerMoved(node(0, 4))], &mut f);
    assert!(seen.borrow().pointer_over, "над узлом");
    rig.frame(vec![Event::PointerMoved(EMPTY)], &mut f);
    assert!(!seen.borrow().pointer_over, "над пустым местом");
    rig.frame(vec![Event::PointerMoved(C)], &mut f);
    assert!(seen.borrow().pointer_over, "над хабом");
    let corner = node(0, 4) + vec2(NODE_R - 2.0, -(NODE_R - 2.0));
    rig.frame(vec![Event::PointerMoved(corner)], &mut f);
    assert!(!seen.borrow().pointer_over, "угол квадрата — не узел");
}

#[test]
fn collapsed_registers_only_hub() {
    let rig = rig();
    let seen = RefCell::default();
    let mut collapsed = RadialState::default();
    collapsed.collapsed = true;
    let state = RefCell::new(collapsed);
    let mut f = scene(&seen, &state);
    rig.frame(vec![], &mut f);
    rig.frame(ev::click(node(0, 4), M), &mut f);
    {
        let s = seen.borrow();
        assert!(s.events.is_empty(), "{:?}", s.events);
        assert!(s.canvas_clicked, "узлов свёрнутой панели нет — клик миру");
    }
    seen.borrow_mut().canvas_clicked = false;
    rig.frame(ev::click(C, M), &mut f);
    let s = seen.borrow();
    assert_eq!(s.events, [RadialEvent::Collapsed(false)]);
    assert!(!s.canvas_clicked);
    assert!(!state.borrow().collapsed);
}

#[test]
fn state_change_requests_one_repaint_then_idle() {
    let rig = rig();
    let (seen, state) = (RefCell::default(), RefCell::default());
    let mut f = scene(&seen, &state);
    rig.settle(3, &mut f);
    let out = rig.frame(ev::click(node(0, 4), M), &mut f);
    assert_eq!(
        out.repaint_delay(),
        std::time::Duration::ZERO,
        "выбор — кадр"
    );
    let out = rig.settle(3, &mut f);
    assert_eq!(
        out.repaint_delay(),
        std::time::Duration::MAX,
        "простой — 0 кадров"
    );
}

/// Кадр фикстуры U8 с настраиваемой панелью.
fn scene_with<'a>(
    seen: &'a RefCell<Seen>,
    state: &'a RefCell<RadialState>,
    query: &'a RefCell<String>,
    backdrop: bool,
    radial: fn() -> Radial<'static, u32>,
) -> impl FnMut(&mut Ui) + 'a {
    move |ui: &mut Ui| {
        let canvas = ui.interact(ui.max_rect(), Id::unique("canvas"), Sense::click_and_drag());
        let q = query.borrow();
        let out = Orbit::new("u8")
            .style(style())
            .size(Size::Fixed(480.0))
            .backdrop(backdrop)
            .filter(&q)
            .show_in(ui, square(), &radial(), &mut state.borrow_mut());
        let mut s = seen.borrow_mut();
        s.canvas_clicked |= canvas.clicked();
        s.canvas_dragged |= canvas.dragged();
        s.events.extend(out.events);
        s.pointer_over = out.pointer_over;
    }
}

#[test]
fn backdrop_off_by_default_and_absorbs_when_on() {
    for (backdrop, absorbed) in [(false, false), (true, true)] {
        let rig = rig();
        let (seen, state, q) = (RefCell::default(), RefCell::default(), RefCell::default());
        let mut f = scene_with(&seen, &state, &q, backdrop, radial);
        rig.frame(vec![], &mut f);
        rig.frame(ev::click(EMPTY, M), &mut f);
        let s = seen.borrow();
        assert_eq!(s.canvas_clicked, !absorbed, "backdrop({backdrop})");
        assert!(s.events.is_empty(), "без действия: {:?}", s.events);
        assert_eq!(s.pointer_over, absorbed, "pointer_over над подложкой");
    }
}

#[test]
fn drag_started_on_node_keeps_pointer_over() {
    let rig = rig();
    let (seen, state) = (RefCell::default(), RefCell::default());
    let mut f = scene(&seen, &state);
    rig.frame(vec![], &mut f);
    rig.frame(ev::press(node(0, 4), M), &mut f);
    assert!(seen.borrow().pointer_over);
    rig.frame(vec![Event::PointerMoved(EMPTY)], &mut f);
    assert!(
        seen.borrow().pointer_over,
        "тяга с узла над пустым местом — всё ещё панель"
    );
    rig.frame(ev::release(EMPTY, M), &mut f);
    rig.frame(vec![Event::PointerMoved(EMPTY + vec2(1.0, 0.0))], &mut f);
    assert!(
        !seen.borrow().pointer_over,
        "после отпускания пустое место — миру"
    );
    assert!(!seen.borrow().canvas_dragged);
}

/// Бейдж сидит на краю круга: его часть вне круга лежит в квадрате узла и
/// поглощается без действия (см. `paint::badge`).
#[test]
fn badge_is_absorbed_without_action() {
    fn with_badge() -> Radial<'static, u32> {
        Radial::new()
            .node(Node::new("Один", 1).badge(egui_radial::Badge::count(5)))
            .node(Node::new("Два", 2))
            .node(Node::new("Три", 3))
            .node(Node::new("Четыре", 4))
    }
    let rig = rig();
    let (seen, state, q) = (RefCell::default(), RefCell::default(), RefCell::default());
    let mut f = scene_with(&seen, &state, &q, false, with_badge);
    rig.frame(vec![], &mut f);
    // Центр бейджа — на круге под −45°; точка правее и выше — вне круга.
    let p = node(0, 4)
        + NODE_R
            * vec2(
                std::f32::consts::FRAC_1_SQRT_2,
                -std::f32::consts::FRAC_1_SQRT_2,
            )
        + vec2(5.0, -4.0);
    assert!((p - node(0, 4)).length() > NODE_R);
    rig.frame(ev::click(p, M), &mut f);
    let s = seen.borrow();
    assert!(
        !s.canvas_clicked,
        "бейдж — нарисованное, мир не получает клик"
    );
    assert!(s.events.is_empty(), "{:?}", s.events);
}

/// Кадр с кликом запускает движок дважды; события не удваиваются, а
/// автопереход фильтра в том же кадре даёт одно `PageChanged`.
#[test]
fn second_engine_run_on_click_frame_does_not_duplicate_events() {
    fn ten() -> Radial<'static, u32> {
        let mut r = Radial::new();
        for i in 0..10u32 {
            r.push(Node::new(format!("Пункт {i}"), i));
        }
        r.push(Node::new("Цель", 99));
        r
    }
    let rig = rig();
    let (seen, state, q) = (RefCell::default(), RefCell::default(), RefCell::default());
    let mut f = scene_with(&seen, &state, &q, false, ten);
    rig.frame(vec![], &mut f);
    rig.frame(ev::click(node(0, 8), M), &mut f);
    {
        let s = seen.borrow();
        assert_eq!(
            s.events,
            [
                RadialEvent::Action(0),
                RadialEvent::Selected(egui_radial::RadialId::from_label_path(None, "Пункт 0", 0))
            ],
            "ровно одно действие и один выбор"
        );
    }
    seen.borrow_mut().events.clear();
    // Фильтр уводит на вторую страницу, и в том же кадре — клик.
    *q.borrow_mut() = "цель".to_owned();
    rig.frame(ev::click(node(1, 8), M), &mut f);
    let s = seen.borrow();
    let pages = s
        .events
        .iter()
        .filter(|e| matches!(e, RadialEvent::PageChanged(_)))
        .count();
    assert_eq!(pages, 1, "{:?}", s.events);
    let actions = s
        .events
        .iter()
        .filter(|e| matches!(e, RadialEvent::Action(_)))
        .count();
    assert!(actions <= 1, "{:?}", s.events);
}

/// Смена состояния просит ровно один кадр: считаем запросы перерисовки из
/// кода крейта (`Context::repaint_causes` — причины запросов прошлого кадра),
/// а не задержку: egui сам перерисовывает лишний кадр после ввода.
#[test]
fn state_change_requests_exactly_one_repaint() {
    let requests_after = |pos: Pos2| {
        let rig = rig();
        let (seen, state) = (RefCell::default(), RefCell::default());
        let mut inner = scene(&seen, &state);
        let ours = Cell::new(0usize);
        let mut f = |ui: &mut Ui| {
            let n = ui
                .ctx()
                .repaint_causes()
                .iter()
                .filter(|c| c.file.contains("egui-radial"))
                .count();
            ours.set(ours.get() + n);
            inner(ui);
        };
        rig.settle(3, &mut f);
        ours.set(0);
        let _ = rig.frame(ev::click(pos, M), &mut f);
        for _ in 0..10 {
            let _ = rig.frame(vec![], &mut f);
        }
        ours.get()
    };
    assert_eq!(requests_after(EMPTY), 0, "клик мимо — ни одного запроса");
    assert_eq!(requests_after(node(0, 4)), 1, "выбор — ровно один запрос");
}

// ---------------------------------------------------------------------------
// Соты (этап 2): `HexOrbit` / `HexField` над миром — HUD и `show_in`.
//
// Сцена: экран 600 × 600, мир — `ScrollArea` с кликабельным холстом на весь
// экран; панель (300 pt, стиль масштабируется: сторона клетки
// `34 · 300 / 480`) стоит с центром (300, 300).

/// Сторона клетки при 300 pt.
const HEX_S: f32 = 34.0 * 300.0 / 480.0;
/// Угол квадрата панели: вне хаба и клеток.
const HEX_CORNER: Pos2 = Pos2::new(300.0 - 140.0, 300.0 - 140.0);

#[derive(Clone, Copy, PartialEq)]
enum Host {
    OrbitHud,
    OrbitIn,
    FieldHud,
    FieldIn,
}

/// Центр клетки `(q, r)` при стороне `HEX_S` от центра `C`.
fn hex_at(q: f32, r: f32) -> Pos2 {
    C + vec2(HEX_S * 1.732_050_8 * (q + r * 0.5), 1.5 * HEX_S * r)
}

struct HexFix {
    rig: Rig,
    host: Host,
    n: u32,
    slots: bool,
    pan: bool,
    /// Мир — `ScrollArea` (иначе холст без выделения места: корневой `Ui`
    /// остаётся свободным, и `is_pointer_over_egui` не истинна над миром).
    scroll: bool,
    state: RefCell<RadialState>,
    events: RefCell<Vec<RadialEvent<u32>>>,
    world_clicked: Cell<bool>,
    offset: Cell<f32>,
    pointer_over: Cell<bool>,
    over_egui: Cell<bool>,
}

impl HexFix {
    fn new(host: Host, n: u32) -> Self {
        Self {
            rig: rig(),
            host,
            n,
            slots: false,
            pan: false,
            scroll: true,
            state: RefCell::default(),
            events: RefCell::default(),
            world_clicked: Cell::new(false),
            offset: Cell::new(0.0),
            pointer_over: Cell::new(false),
            over_egui: Cell::new(false),
        }
    }

    fn draw(&self, ui: &mut Ui) {
        if self.scroll {
            let so = egui::ScrollArea::vertical()
                .id_salt("hex-world")
                .max_height(600.0)
                .show(ui, |ui| {
                    let (_, canvas) = ui.allocate_exact_size(vec2(590.0, 3000.0), Sense::click());
                    self.world_clicked
                        .set(self.world_clicked.get() | canvas.clicked());
                });
            self.offset.set(so.state.clamped_offset().y);
        } else {
            let canvas = ui.interact(ui.max_rect(), Id::unique("hex-canvas"), Sense::click());
            self.world_clicked
                .set(self.world_clicked.get() | canvas.clicked());
        }
        let mut r = Radial::new();
        for i in 0..self.n {
            r.push(Node::new(format!("Сота {i}"), i).id(("hp", i)));
        }
        let ctx = ui.ctx().clone();
        let rect = Rect::from_center_size(C, Vec2::splat(300.0));
        let st = &mut self.state.borrow_mut();
        let layer = Id::unique("hex-pass-layer");
        let out = match self.host {
            Host::OrbitHud => egui_radial::HexOrbit::new("pass-ho")
                .size(Size::Fixed(300.0))
                .anchor(C)
                .slots(self.slots)
                .animate(false)
                .show_hud(&ctx, layer, &r, st),
            Host::OrbitIn => egui_radial::HexOrbit::new("pass-ho")
                .size(Size::Fixed(300.0))
                .slots(self.slots)
                .animate(false)
                .show_in(ui, rect, &r, st),
            Host::FieldHud => egui_radial::HexField::new("pass-hf")
                .size(Size::Fixed(300.0))
                .anchor(C)
                .slots(self.slots)
                .pan(self.pan)
                .animate(false)
                .show_hud(&ctx, layer, &r, st),
            Host::FieldIn => egui_radial::HexField::new("pass-hf")
                .size(Size::Fixed(300.0))
                .slots(self.slots)
                .pan(self.pan)
                .animate(false)
                .show_in(ui, rect, &r, st),
        };
        self.pointer_over.set(out.pointer_over);
        self.over_egui.set(ctx.is_pointer_over_egui());
        self.events.borrow_mut().extend(out.events);
    }

    fn frame(&self, events: Vec<Event>) -> egui_test_rig::FrameOutput {
        self.rig.frame(events, |ui| self.draw(ui))
    }

    /// Указатель в `p` и ещё кадр: ответы виджетов успевают обновиться.
    fn to(&self, p: Pos2) {
        let _ = self.frame(vec![Event::PointerMoved(p)]);
        let _ = self.frame(vec![]);
    }

    /// Клик в `p`: событий панели и «миру пришёл клик».
    fn click(&self, p: Pos2) -> (Vec<RadialEvent<u32>>, bool) {
        self.to(p);
        self.events.borrow_mut().clear();
        self.world_clicked.set(false);
        let _ = self.frame(ev::click(p, M));
        let _ = self.frame(vec![]);
        (
            std::mem::take(&mut self.events.borrow_mut()),
            self.world_clicked.get(),
        )
    }

    /// Колесо над `p`: на сколько точек прокрутился мир.
    fn wheel(&self, p: Pos2) -> f32 {
        self.to(p);
        let before = self.offset.get();
        let _ = self.frame(vec![ev::wheel(vec2(0.0, -80.0), M)]);
        for _ in 0..30 {
            let _ = self.frame(vec![]);
        }
        self.offset.get() - before
    }
}

/// Пустое место `HexOrbit` (угол квадрата, свободная клетка без `slots`)
/// отдаёт миру клик и колесо; хаб и занятая клетка — поглощают.
#[test]
fn hud_hexorbit_empty_space_passes_click_and_wheel() {
    // Свободная клетка: узлов 3, позиция 5 — клетка (0, 2).
    let free = hex_at(0.0, 2.0);
    for p in [HEX_CORNER, free] {
        let s = HexFix::new(Host::OrbitHud, 3);
        let _ = s.frame(vec![]);
        let (evs, world) = s.click(p);
        assert!(evs.is_empty(), "{p:?}: {evs:?}");
        assert!(world, "{p:?}: клик ушёл миру");
        assert!(!s.pointer_over.get(), "{p:?}: панель не занята");
        let s = HexFix::new(Host::OrbitHud, 3);
        let _ = s.frame(vec![]);
        assert!(s.wheel(p) > 1.0, "{p:?}: колесо крутит мир");
    }
    // Контроль: занятая клетка поглощает колесо и клик.
    let s = HexFix::new(Host::OrbitHud, 3);
    let _ = s.frame(vec![]);
    let (evs, world) = s.click(hex_at(1.0, -2.0));
    assert_eq!(actions(&evs), [0]);
    assert!(!world, "узел поглотил клик");
}

/// `HexField` без `slots` и `pan`: свободная клетка и пустое место
/// пропускают клик и колесо миру; со `slots` — клетка-цель поглощает.
#[test]
fn hud_hexfield_free_cell_passes_without_slots_and_pan() {
    // Узлов 10: позиция 15 — клетка (-2, 1) свободна.
    let free = hex_at(-2.0, 1.0);
    for p in [HEX_CORNER, free] {
        let s = HexFix::new(Host::FieldHud, 10);
        let _ = s.frame(vec![]);
        let (evs, world) = s.click(p);
        assert!(evs.is_empty(), "{p:?}: {evs:?}");
        assert!(world, "{p:?}: клик ушёл миру");
        let s = HexFix::new(Host::FieldHud, 10);
        let _ = s.frame(vec![]);
        assert!(s.wheel(p) > 1.0, "{p:?}: колесо крутит мир");
    }
    // `slots`: свободная клетка — цель и мир клика не получает.
    let mut s = HexFix::new(Host::FieldHud, 10);
    s.slots = true;
    let _ = s.frame(vec![]);
    let (evs, world) = s.click(free);
    assert_eq!(evs, [RadialEvent::SlotRequested(15)]);
    assert!(!world, "цель слота поглотила клик");
    // `pan`: пустое место поля — площадь тяги, мир клика не получает.
    let mut s = HexFix::new(Host::FieldHud, 10);
    s.pan = true;
    let _ = s.frame(vec![]);
    let (_, world) = s.click(HEX_CORNER);
    assert!(!world, "площадь тяги поглотила клик");
}

/// Карточка хаба `HexOrbit` поглощает клик (сворачивание) — мир его не
/// получает ни в HUD, ни во встроенной панели.
#[test]
fn hexorbit_hub_card_absorbs_click_without_world() {
    for host in [Host::OrbitHud, Host::OrbitIn] {
        let s = HexFix::new(host, 5);
        let _ = s.frame(vec![]);
        let (_, world) = s.click(C);
        assert!(!world, "карточка хаба — нарисованное, миру клик не идёт");
        assert!(s.state.borrow().collapsed, "клик по хабу свернул панель");
    }
}

/// `ctx.is_pointer_over_egui()` и `RadialOutput::pointer_over`: над клеткой
/// и карточкой — истина, над свободной клеткой и пустым местом — ложь.
#[test]
fn is_pointer_over_egui_over_cell_true_over_free_false() {
    for (host, node_at, free_at) in [
        (Host::OrbitHud, hex_at(1.0, -2.0), hex_at(0.0, 2.0)),
        (Host::OrbitIn, hex_at(1.0, -2.0), hex_at(0.0, 2.0)),
        (Host::FieldHud, hex_at(1.0, 0.0), hex_at(-2.0, 1.0)),
        (Host::FieldIn, hex_at(1.0, 0.0), hex_at(-2.0, 1.0)),
    ] {
        let n = if matches!(host, Host::OrbitHud | Host::OrbitIn) {
            3
        } else {
            10
        };
        let mut s = HexFix::new(host, n);
        s.scroll = false;
        let _ = s.frame(vec![]);
        // Встроенная панель живёт в корневом слое: egui над ним «не egui»,
        // и `is_pointer_over_egui` там ложна всегда; слои HUD — истинны над
        // нарисованным.
        let hud = matches!(host, Host::OrbitHud | Host::FieldHud);
        s.to(node_at);
        assert!(s.pointer_over.get(), "над клеткой: pointer_over");
        assert_eq!(s.over_egui.get(), hud, "над клеткой: is_pointer_over_egui");
        s.to(free_at);
        assert!(!s.pointer_over.get(), "над свободной: pointer_over");
        assert!(!s.over_egui.get(), "над свободной: is_pointer_over_egui");
        s.to(HEX_CORNER);
        assert!(!s.pointer_over.get(), "над углом: pointer_over");
        assert!(!s.over_egui.get(), "над углом: is_pointer_over_egui");
    }
}
