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
    Child, Class, Node, Orbit, Radial, RadialEvent, RadialOutput, RadialState, RadialStyle, Size,
    Wheel,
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

/// Сообщение о двойнике называет вид панели, а не всегда `Orbit`.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "Wheel::new")]
fn twin_panic_names_the_view() {
    let rig = rig();
    let mut state = RadialState::default();
    let r = radial();
    rig.frame(vec![], |ui| {
        for _ in 0..2 {
            let _ = egui_radial::Wheel::new("twin").style(style()).show_in(
                ui,
                square(),
                &r,
                &mut state,
            );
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

// ---------------------------------------------------------------------------
// A1: попадание — по показанной форме (раскрытие, вылет страницы, чипы).
//
// Оракул: перебор времени шагом 1/240 с и точек — тап в кадре `k + 1`
// ожидает действие ровно той цели, чью форму показало изображение кадра `k`
// (верхнюю из накрывающих точку), и ничего — вне всех показанных форм.
// Формы изображения у кольца берутся из нарисованного (круги узлов, пилюли
// чипов) — независимо от раскладки; у сот — из формулы спеки (§7.9):
// `u_i = clamp((τ − iδ)/a)`, `q(u) = 1 + 3(u−1)³ + 2(u−1)²`, центр
// `c₀ + (c* − c₀)q`, сторона `S·(0,2 + 0,8q)`; формула сверяется с
// нарисованными кругами кольца. Точки ближе `A1_EPS` к краю любой формы и
// над хабом/циклическим узлом (их нажатие меняет сцену) не проверяются.

const A1_DT: f64 = 1.0 / 240.0;
const A1_EPS: f32 = 0.75;
/// Радиус попадания узла кольца и сторона клетки сот при 480 pt.
const A1_NODE_R: f32 = 25.0;
const A1_CELL_S: f32 = 34.0;

/// Показанная форма цели (попадание).
#[derive(Clone, Copy, Debug)]
enum Form {
    Circle(Pos2, f32),
    /// Шестигранник «острием вверх», радиус описанной окружности.
    Hex(Pos2, f32),
    /// Скруглённый прямоугольник (чип).
    Pill(Rect, f32),
}

impl Form {
    /// Ограничивающий прямоугольник (так регистрируется виджет).
    fn bounds(self) -> Rect {
        match self {
            Self::Circle(c, r) => Rect::from_center_size(c, Vec2::splat(2.0 * r)),
            Self::Hex(c, s) => Rect::from_center_size(c, vec2(1.732_050_8 * s, 2.0 * s)),
            Self::Pill(rect, _) => rect,
        }
    }

    /// Знаковое расстояние до края (внутри — отрицательное; у углов
    /// шестигранника снаружи — оценка снизу: точка лишь чаще «у края»).
    fn sd(self, p: Pos2) -> f32 {
        match self {
            Self::Circle(c, r) => p.distance(c) - r,
            Self::Hex(c, s) => {
                let d = p - c;
                let (x, y) = (d.x.abs(), d.y.abs());
                let a = 0.866_025_4 * s;
                (x - a).max(0.5 * x + 0.866_025_4 * y - a)
            }
            Self::Pill(rect, r) => {
                let r = r.min(rect.width().min(rect.height()) * 0.5);
                let q = (p - rect.center()).abs() - (rect.size() * 0.5 - Vec2::splat(r));
                let out = vec2(q.x.max(0.0), q.y.max(0.0)).length();
                out + q.x.max(q.y).min(0.0) - r
            }
        }
    }
}

/// Показанные цели изображения (последние — сверху): `Some(действие)` —
/// проверяемая, `None` — нажатие меняет сцену (хаб, циклический узел,
/// раскрытый родитель): точку не трогаем.
type Shown = Vec<(Option<u32>, Form)>;

/// Что должен дать тап в `p` по изображению `shown`: `None` — точка у края
/// или над целью, меняющей сцену (не проверяется), `Some(None)` — ничего,
/// `Some(Some(a))` — ровно действие `a`.
fn a1_expect(shown: &Shown, p: Pos2) -> Option<Option<u32>> {
    if shown.iter().any(|(_, f)| f.sd(p).abs() < A1_EPS) {
        return None;
    }
    match shown.iter().rev().find(|(_, f)| f.sd(p) < 0.0) {
        None => Some(None),
        Some((Some(a), _)) => Some(Some(*a)),
        Some((None, _)) => None,
    }
}

/// Пружина спеки (полная сила при 0,55 с).
fn a1_q(u: f32) -> f32 {
    if u <= 0.0 {
        0.0
    } else if u >= 1.0 {
        1.0
    } else {
        let v = u - 1.0;
        1.0 + 3.0 * v * v * v + 2.0 * v * v
    }
}

/// Доля узла `i` при времени раскрытия `tau` (с): `a` — 0,55 с, `δ` — 40 мс.
fn a1_u(tau: f32, i: usize) -> f32 {
    ((tau - 0.04 * i as f32) / 0.55).clamp(0.0, 1.0)
}

/// Длительность раскрытия `n` мест (с): узлы `0,55 + 0,04·(n − 1)`, кольцо
/// 0,9 — что дольше.
fn a1_total(n: usize) -> f32 {
    (0.55 + 0.04 * n.saturating_sub(1) as f32).max(0.9)
}

/// Нарисованные круги узлов кольца (хаб и трек — в самом центре, узел там
/// не бывает): форма попадания — радиус + 1,5 (штрих 1 px снаружи радиуса
/// в epaint 0.37 и полпикселя растушёвки).
fn a1_node_circles(out: &egui_test_rig::FrameOutput) -> Vec<(Pos2, f32)> {
    out.flat()
        .into_iter()
        .filter_map(|s| match s {
            egui::Shape::Circle(c) if c.center != C => Some((c.center, c.radius + 1.5)),
            _ => None,
        })
        .collect()
}

/// Место `i` из `n` по направлению центра нарисованного круга.
fn a1_slot_of(c: Pos2, n: usize) -> usize {
    let d = c - C;
    let a = d.y.atan2(d.x).to_degrees() + 90.0;
    let step = 360.0 / n as f32;
    ((a.rem_euclid(360.0) / step).round() as usize) % n
}

/// Точка `k`-го тапа прогонки `run`: конечный центр места (дефект A1), луч
/// места (доля пути, сдвиг поперёк) или узел сетки квадрата.
fn a1_pick(run: u32, k: u32, n: usize, end_of: &dyn Fn(usize) -> Pos2) -> Pos2 {
    let j = ((k * 5 + run * 3) as usize) % n;
    let end = end_of(j);
    match (k + run) % 4 {
        0 => end,
        3 => {
            let g = ((k / 4) * 7 + run * 13) % 81;
            pos2(
                C.x - 200.0 + 50.0 * (g % 9) as f32,
                C.y - 200.0 + 50.0 * (g / 9) as f32,
            )
        }
        m => {
            let f = [0.12, 0.25, 0.4, 0.55, 0.7, 0.85, 1.0, 1.1][((k / 4 + run) % 8) as usize];
            let off = [-14.0, 0.0, 14.0][((k / 2 + run + m) % 3) as usize];
            let dir = (end - C).normalized();
            C + (end - C) * f + vec2(-dir.y, dir.x) * off
        }
    }
}

/// Должен ли тап в `p` дойти до мира под панелью: `Some(true)` — дальше
/// радиуса попадания egui (`interact_radius`, 5 pt) от прямоугольников всех
/// показанных форм (ещё не показанная цель не поглощает), `Some(false)` —
/// внутри показанной формы (поглощает), иначе не проверяется.
fn a1_world(shown: &Shown, p: Pos2) -> Option<bool> {
    if shown.iter().any(|(_, f)| f.sd(p) < -A1_EPS) {
        Some(false)
    } else if shown
        .iter()
        .all(|(_, f)| f.bounds().distance_to_pos(p) > 6.0)
    {
        Some(true)
    } else {
        None
    }
}

/// Итог прогонок оракула.
#[derive(Debug, Default)]
struct A1Stats {
    /// Тапов с ожидаемым действием / без действия.
    hits: u32,
    misses: u32,
    /// Тапов, дошедших до мира (мимо всех показанных форм).
    world: u32,
    /// Тапов «без действия» в конечный центр ещё не показанного места.
    hidden_end: u32,
}

/// Панель сцены: кадр с моделью и состоянием.
type A1View = dyn Fn(&mut Ui, &Radial<'static, u32>, &mut RadialState) -> RadialOutput<u32>;
/// Подготовка сцены: кадры стенда до `k = 0` и запуск анимации.
type A1Start = dyn Fn(&Rig, &mut dyn FnMut(&mut Ui), &RefCell<RadialState>);

/// Сцена прогонки.
struct A1Scene<'s> {
    radial: Radial<'static, u32>,
    view: &'s A1View,
    /// Кадры до момента `k = 0` и смена состояния, запускающая анимацию.
    start: &'s A1Start,
    /// Показанные цели изображения `k`-го кадра при времени раскрытия `τ`.
    shown: &'s dyn Fn(&egui_test_rig::FrameOutput, u32, f32) -> Shown,
    /// Длительность раскрытия (часы `τ`: собственная `animate_bool` egui той
    /// же длительности и цели — независимо от панели).
    total: f32,
    /// Конечные центры мест (по ним считается `hidden_end`).
    ends: Vec<Pos2>,
    frames: u32,
}

/// Прогонка `run`: сцена готовится, затем каждый кадр — тап в
/// `a1_pick(run, k)` и сверка с изображением прошлого кадра.
fn a1_run(sc: &A1Scene<'_>, run: u32, stats: &mut A1Stats) {
    let rig = Rig::new([600.0, 600.0]).dt(A1_DT).warmed_up();
    rig.set_predicted_dt(A1_DT as f32);
    let state = RefCell::new(RadialState::default());
    let events = RefCell::new(Vec::new());
    let tau = Cell::new(0.0_f32);
    let world = Cell::new(false);
    let mut f = |ui: &mut Ui| {
        // Мир под панелью (тот же слой, зарегистрирован раньше — ниже).
        let w = ui.interact(ui.max_rect(), Id::unique("a1-world"), Sense::click());
        world.set(world.get() | w.clicked());
        let open = !state.borrow().collapsed;
        let e = ui
            .ctx()
            .animate_bool_with_time(Id::unique("a1-probe"), open, sc.total);
        tau.set(e * sc.total);
        let out = (sc.view)(ui, &sc.radial, &mut state.borrow_mut());
        events.borrow_mut().extend(out.events);
    };
    (sc.start)(&rig, &mut f, &state);
    let n = sc.ends.len();
    let mut out = rig.frame(vec![], &mut f);
    for k in 1..sc.frames {
        let img = (sc.shown)(&out, k, tau.get());
        let p = a1_pick(run, k, n, &|j| sc.ends[j]);
        let Some(want) = a1_expect(&img, p) else {
            out = rig.frame(vec![], &mut f);
            continue;
        };
        events.borrow_mut().clear();
        world.set(false);
        out = rig.frame(ev::click(p, M), &mut f);
        let got = actions(&events.borrow());
        let want_v: Vec<u32> = want.into_iter().collect();
        assert_eq!(
            got, want_v,
            "прогонка {run}, кадр {k}, тап {p:?}, изображение {img:?}"
        );
        if let Some(w) = a1_world(&img, p) {
            assert_eq!(
                world.get(),
                w,
                "мир: прогонка {run}, кадр {k}, тап {p:?}, {img:?}"
            );
            stats.world += u32::from(w);
        }
        match want {
            Some(_) => stats.hits += 1,
            None => {
                stats.misses += 1;
                stats.hidden_end += u32::from(sc.ends.contains(&p));
            }
        }
    }
}

fn a1_orbit(
    ui: &mut Ui,
    r: &Radial<'static, u32>,
    st: &mut RadialState,
    capacity: usize,
) -> RadialOutput<u32> {
    Orbit::new("a1-orbit")
        .style(style())
        .size(Size::Fixed(480.0))
        .selection(egui_radial::Selection::Momentary)
        .labels(egui_radial::Labels::None)
        .capacity(capacity)
        .close_chips_on_click_outside(false)
        .show_in(ui, square(), r, st)
}

fn a1_actions(n: usize, from: u32) -> Radial<'static, u32> {
    let mut r = Radial::new();
    for i in 0..n {
        let v = from + i as u32;
        r.push(Node::new(format!("Узел {v}"), v).id(("a1", v)));
    }
    r
}

/// Цели изображения кольца по нарисованным кругам: место → действие
/// `payload(i)` (`None` — циклический узел), хаб — сверху.
fn a1_orbit_shown(
    out: &egui_test_rig::FrameOutput,
    n: usize,
    payload: &dyn Fn(usize) -> Option<u32>,
) -> Shown {
    let mut v: Shown = a1_node_circles(out)
        .into_iter()
        .map(|(c, r)| (payload(a1_slot_of(c, n)), Form::Circle(c, r)))
        .collect();
    v.push((None, Form::Circle(C, 30.0)));
    v
}

/// Раскрытие `Orbit` (8 узлов): тап в ещё не показанный узел ничего не
/// делает, в показанный (пусть маленький и полупрозрачный) — его действие;
/// нарисованные формы совпадают с формулой спеки.
#[test]
fn a1_orbit_expand_hits_only_shown_forms() {
    let n = 8;
    let shown = |out: &egui_test_rig::FrameOutput, k: u32, tau: f32| -> Shown {
        let circles = a1_node_circles(out);
        let want = (0..n).filter(|&i| a1_u(tau, i) > 0.0).count();
        assert_eq!(circles.len(), want, "кадр {k}: τ {tau}");
        for &(c, rr) in &circles {
            let i = a1_slot_of(c, n);
            let q = a1_q(a1_u(tau, i));
            let fc = C + (node(i, n) - C) * q;
            let fr = A1_NODE_R * (0.2 + 0.8 * q);
            assert!(
                c.distance(fc) < 0.05 && (rr - fr).abs() < 0.05,
                "кадр {k}: узел {i} {c:?}/{rr} против формулы {fc:?}/{fr}"
            );
        }
        a1_orbit_shown(out, n, &|i| Some(i as u32))
    };
    let sc = A1Scene {
        radial: a1_actions(n, 0),
        view: &|ui, r, st| a1_orbit(ui, r, st, 8),
        start: &|rig, f, state| {
            state.borrow_mut().collapsed = true;
            rig.settle(3, &mut *f);
            state.borrow_mut().collapsed = false;
        },
        shown: &shown,
        total: a1_total(n),
        ends: (0..n).map(|j| node(j, n)).collect(),
        frames: 240,
    };
    let mut stats = A1Stats::default();
    for run in 0..6 {
        a1_run(&sc, run, &mut stats);
    }
    assert!(stats.hits > 150 && stats.misses > 150, "{stats:?}");
    assert!(
        stats.hidden_end > 8 && stats.world > 50,
        "дефект A1 проверен: {stats:?}"
    );
}

/// Смена страницы `Orbit` (вместимость 4: три узла и циклический): узлы
/// новой страницы вылетают из центра — тап в их конечное место до вылета
/// ничего не делает, исчезнувший узел прошлой страницы не превращается в
/// соседа.
#[test]
fn a1_orbit_page_flight_hits_only_shown_forms() {
    let n = 4;
    let sc = A1Scene {
        radial: a1_actions(7, 0),
        view: &|ui, r, st| a1_orbit(ui, r, st, 4),
        start: &|rig, f, state| {
            rig.settle(3, &mut *f);
            state.borrow_mut().page = 1;
        },
        // Страница 1: узлы 3, 4, 5 и циклический на месте 3.
        shown: &|out, _, _| a1_orbit_shown(out, n, &|i| (i < 3).then_some(3 + i as u32)),
        total: a1_total(n),
        ends: (0..n).map(|j| node(j, n)).collect(),
        frames: 200,
    };
    let mut stats = A1Stats::default();
    for run in 0..6 {
        a1_run(&sc, run, &mut stats);
    }
    assert!(stats.hits > 100 && stats.misses > 100, "{stats:?}");
    assert!(stats.hidden_end > 4, "дефект A1 проверен: {stats:?}");
}

/// Вылет чипов: раскрытый узел (сверху) показывает детей пилюлями,
/// вылетающими из него; тап в конечное место чипа до вылета — ничего, в
/// показанную пилюлю — действие ребёнка.
#[test]
fn a1_orbit_chip_flight_hits_only_shown_forms() {
    let n = 4;
    let mut radial = Radial::new().node(
        Node::new("Папка", 90)
            .id("a1-folder")
            .child(egui_radial::Child::new("Ребёнок 0", 100))
            .child(egui_radial::Child::new("Ребёнок 1", 101))
            .child(egui_radial::Child::new("Ребёнок 2", 102)),
    );
    for i in 1..n {
        radial.push(Node::new(format!("Узел {i}"), i as u32).id(("a1", i)));
    }
    // Конечные пилюли — по кадру после вылета.
    let ends: RefCell<Vec<Pos2>> = RefCell::default();
    let pills = |out: &egui_test_rig::FrameOutput| -> Vec<(Rect, f32)> {
        out.rects()
            .into_iter()
            // Пилюли — скругление в полвысоты (в полёте чип и выше 26 pt: перелёт).
            .filter(|r| (2.0 * f32::from(r.corner_radius.nw) - r.rect.height()).abs() <= 1.5)
            .map(|r| (r.rect, f32::from(r.corner_radius.nw)))
            .collect()
    };
    {
        let rig = Rig::new([600.0, 600.0]).warmed_up();
        let mut st = RadialState::default();
        st.open = Some(egui_radial::RadialId::new("a1-folder").value());
        let out = rig.settle(60, |ui| {
            let _ = a1_orbit(ui, &radial, &mut st, 8);
        });
        *ends.borrow_mut() = pills(&out).iter().map(|(r, _)| r.center()).collect();
        assert_eq!(ends.borrow().len(), 3, "три чипа");
    }
    let shown = |out: &egui_test_rig::FrameOutput, _k: u32, _tau: f32| -> Shown {
        // Чипы рисуются после узлов и хаба — сверху; раскрытый родитель
        // (место 0) меняет сцену.
        let mut v = a1_orbit_shown(out, n, &|i| (i > 0).then_some(i as u32));
        for (j, (rect, r)) in pills(out).into_iter().enumerate() {
            v.push((Some(100 + j as u32), Form::Pill(rect, r)));
        }
        v
    };
    let sc = A1Scene {
        radial,
        view: &|ui, r, st| a1_orbit(ui, r, st, 8),
        start: &|rig, f, state| {
            rig.settle(3, &mut *f);
            state.borrow_mut().open = Some(egui_radial::RadialId::new("a1-folder").value());
        },
        shown: &shown,
        total: a1_total(n),
        ends: ends.borrow().clone(),
        frames: 170,
    };
    let mut stats = A1Stats::default();
    for run in 0..6 {
        a1_run(&sc, run, &mut stats);
    }
    assert!(stats.hits > 30 && stats.misses > 100, "{stats:?}");
    assert!(stats.hidden_end > 4, "дефект A1 проверен: {stats:?}");
}

/// Центр клетки `(q, r)` при стороне `A1_CELL_S` (480 pt) от центра `C`.
fn a1_hex_at(q: i32, r: i32) -> Pos2 {
    C + vec2(
        A1_CELL_S * 1.732_050_8 * (q as f32 + r as f32 * 0.5),
        1.5 * A1_CELL_S * r as f32,
    )
}

/// Клетки `HexOrbit` по порядку мест (от верха по часовой).
const A1_HEX_ORBIT: [(i32, i32); 12] = [
    (1, -2),
    (2, -2),
    (2, -1),
    (2, 0),
    (1, 1),
    (0, 2),
    (-1, 2),
    (-2, 2),
    (-2, 1),
    (-2, 0),
    (-1, -1),
    (0, -2),
];

/// Раскрытие `HexOrbit` (9 сот): формы изображения — по формуле спеки
/// (вылет клетки преобразует и её хит-клетку), карточка хаба 1,75·S сверху.
#[test]
fn a1_hexorbit_expand_hits_only_shown_forms() {
    let n = 9;
    let ends: Vec<Pos2> = A1_HEX_ORBIT[..n]
        .iter()
        .map(|&(q, r)| a1_hex_at(q, r))
        .collect();
    let shown = |_: &egui_test_rig::FrameOutput, _k: u32, tau: f32| -> Shown {
        let mut v: Shown = (0..n)
            .filter(|&i| a1_u(tau, i) > 0.0)
            .map(|i| {
                let q = a1_q(a1_u(tau, i));
                let c = C + (ends[i] - C) * q;
                (Some(i as u32), Form::Hex(c, A1_CELL_S * (0.2 + 0.8 * q)))
            })
            .collect();
        v.push((None, Form::Hex(C, A1_CELL_S * 1.75)));
        v
    };
    let sc = A1Scene {
        radial: a1_actions(n, 0),
        view: &|ui, r, st| {
            egui_radial::HexOrbit::new("a1-hexorbit")
                .style(style())
                .size(Size::Fixed(480.0))
                .selection(egui_radial::Selection::Momentary)
                .labels(egui_radial::Labels::None)
                .show_in(ui, square(), r, st)
        },
        start: &|rig, f, state| {
            state.borrow_mut().collapsed = true;
            rig.settle(3, &mut *f);
            state.borrow_mut().collapsed = false;
        },
        shown: &shown,
        total: a1_total(n),
        ends: ends.clone(),
        frames: 240,
    };
    let mut stats = A1Stats::default();
    for run in 0..6 {
        a1_run(&sc, run, &mut stats);
    }
    assert!(stats.hits > 150 && stats.misses > 150, "{stats:?}");
    assert!(stats.hidden_end > 8, "дефект A1 проверен: {stats:?}");
}

/// Узел, убранный приложением между нажатием и отпусканием, действия не
/// даёт, и его место не достаётся соседу, сдвинувшемуся на него.
#[test]
fn a1_node_removed_between_press_and_release_does_nothing() {
    let rig = rig();
    let full = a1_actions(4, 0);
    let fewer = Radial::new()
        .node(Node::new("Узел 1", 1).id(("a1", 1_u32)))
        .node(Node::new("Узел 2", 2).id(("a1", 2_u32)))
        .node(Node::new("Узел 3", 3).id(("a1", 3_u32)));
    let mut st = RadialState::default();
    let top = node(0, 4);
    let mut evs = Vec::new();
    rig.settle(3, |ui| {
        let _ = a1_orbit(ui, &full, &mut st, 8);
    });
    let _ = rig.frame(vec![Event::PointerMoved(top)], |ui| {
        evs.extend(a1_orbit(ui, &full, &mut st, 8).events);
    });
    let _ = rig.frame(
        vec![ev::pointer_button(top, PointerButton::Primary, true, M)],
        |ui| evs.extend(a1_orbit(ui, &full, &mut st, 8).events),
    );
    // Узел 0 убран: место сверху теперь у узла 1.
    let _ = rig.frame(
        vec![ev::pointer_button(top, PointerButton::Primary, false, M)],
        |ui| evs.extend(a1_orbit(ui, &fewer, &mut st, 8).events),
    );
    assert!(actions(&evs).is_empty(), "{evs:?}");
    // Следующий клик — уже по показанному узлу 1.
    let _ = rig.frame(vec![], |ui| {
        evs.extend(a1_orbit(ui, &fewer, &mut st, 8).events);
    });
    let _ = rig.frame(ev::click(top, M), |ui| {
        evs.extend(a1_orbit(ui, &fewer, &mut st, 8).events);
    });
    assert_eq!(actions(&evs), [1]);
}

/// `animate(false)`: раскрытие — итог в том же кадре, тап следующего кадра
/// попадает в узел.
#[test]
fn a1_animate_false_hits_final_forms_next_frame() {
    let rig = rig();
    let r = a1_actions(8, 0);
    let mut st = RadialState::default();
    st.collapsed = true;
    let view = |ui: &mut Ui, st: &mut RadialState| {
        Orbit::new("a1-still")
            .style(style())
            .size(Size::Fixed(480.0))
            .selection(egui_radial::Selection::Momentary)
            .animate(false)
            .show_in(ui, square(), &r, st)
    };
    rig.settle(3, |ui| {
        let _ = view(ui, &mut st);
    });
    st.collapsed = false;
    let _ = rig.frame(vec![], |ui| {
        let _ = view(ui, &mut st);
    });
    let mut evs = Vec::new();
    let _ = rig.frame(ev::click(node(5, 8), M), |ui| {
        evs.extend(view(ui, &mut st).events);
    });
    assert_eq!(actions(&evs), [5]);
}

// ---------------------------------------------------------------------------
// A5: покрытие, владение жестом и цель — три разных результата.
//
// Сцена: HUD `Orbit` 480 pt (стиль не масштабируется) с центром (300, 300)
// над холстом мира; мир читает `ctx.is_pointer_over_egui()` **после** панели.

/// HUD-кадр: холст мира, затем панель; `over` — `is_pointer_over_egui()`
/// после панели, `canvas` — клик холста.
struct A5Hud {
    rig: Rig,
    state: RefCell<RadialState>,
    events: RefCell<Vec<RadialEvent<u32>>>,
    over: Cell<bool>,
    canvas: Cell<bool>,
    /// Чужое окно (Area) поверх панели в этой точке.
    cover: Cell<Option<Pos2>>,
    cover_clicked: Cell<bool>,
}

impl A5Hud {
    fn new() -> Self {
        Self {
            rig: rig(),
            state: RefCell::default(),
            events: RefCell::default(),
            over: Cell::new(false),
            canvas: Cell::new(false),
            cover: Cell::new(None),
            cover_clicked: Cell::new(false),
        }
    }

    fn frame(&self, events: Vec<Event>) {
        let _ = self.rig.frame(events, |ui| {
            let c = ui.interact(
                ui.max_rect(),
                Id::unique("a5-world"),
                Sense::click_and_drag(),
            );
            self.canvas.set(self.canvas.get() | c.clicked());
            let ctx = ui.ctx().clone();
            let out = Orbit::new("a5-hud")
                .style(style())
                .size(Size::Fixed(480.0))
                .anchor(C)
                .selection(egui_radial::Selection::Momentary)
                .show_hud(
                    &ctx,
                    Id::unique("a5-hud-layer"),
                    &radial(),
                    &mut self.state.borrow_mut(),
                );
            self.events.borrow_mut().extend(out.events);
            if let Some(at) = self.cover.get() {
                egui::Area::new(Id::unique("a5-cover"))
                    .order(egui::Order::Tooltip)
                    .fixed_pos(at - vec2(30.0, 30.0))
                    .show(&ctx, |ui| {
                        let (_, r) = ui.allocate_exact_size(vec2(60.0, 60.0), Sense::click());
                        self.cover_clicked
                            .set(self.cover_clicked.get() | r.clicked());
                    });
            }
            self.over.set(ctx.is_pointer_over_egui());
        });
    }
}

/// Покрытие — по показанной геометрии, не по `Response::hovered`: пока
/// держат нажатие на узле и ведут указатель на соседний узел (egui его не
/// наводит — нажатие закреплено), мир после панели видит «указатель над
/// egui»; на пустом месте — нет.
#[test]
fn a5_cover_follows_shown_geometry_not_hover() {
    let s = A5Hud::new();
    s.frame(vec![]);
    let (a, b) = (node(0, 4), node(3, 4));
    s.frame(vec![Event::PointerMoved(a)]);
    s.frame(vec![ev::pointer_button(a, PointerButton::Primary, true, M)]);
    s.frame(vec![Event::PointerMoved(b)]);
    s.frame(vec![]);
    assert!(s.over.get(), "над нарисованным соседом при удержании");
    s.frame(vec![Event::PointerMoved(EMPTY)]);
    s.frame(vec![]);
    assert!(!s.over.get(), "пустое место при удержании");
    s.frame(vec![ev::pointer_button(
        EMPTY,
        PointerButton::Primary,
        false,
        M,
    )]);
    assert!(
        actions(&s.events.borrow()).is_empty(),
        "отпускание мимо — не клик"
    );
}

/// Чужое окно поверх узла: нажатие принадлежит ему — панель действия не
/// выполняет, хотя под окном показан её узел.
#[test]
fn a5_foreign_window_over_node_owns_the_press() {
    let s = A5Hud::new();
    s.cover.set(Some(node(0, 4)));
    s.frame(vec![]);
    s.frame(vec![Event::PointerMoved(node(0, 4))]);
    s.frame(vec![]);
    s.frame(ev::click(node(0, 4), M));
    s.frame(vec![]);
    assert!(s.cover_clicked.get(), "клик достался окну");
    assert!(
        actions(&s.events.borrow()).is_empty(),
        "{:?}",
        s.events.borrow()
    );
    assert!(!s.canvas.get(), "и не миру");
}

/// Тяга мира, начатая на пустом месте и отпущенная над узлом, узлу не
/// достаётся: жестом владеет мир.
#[test]
fn a5_world_drag_released_over_node_is_not_a_click() {
    let s = A5Hud::new();
    s.frame(vec![]);
    s.frame(vec![Event::PointerMoved(EMPTY)]);
    s.frame(vec![ev::pointer_button(
        EMPTY,
        PointerButton::Primary,
        true,
        M,
    )]);
    let to = node(0, 4);
    for k in 1..=6 {
        let p = EMPTY + (to - EMPTY) * (k as f32 / 6.0);
        s.frame(vec![Event::PointerMoved(p)]);
    }
    s.frame(vec![ev::pointer_button(
        to,
        PointerButton::Primary,
        false,
        M,
    )]);
    s.frame(vec![]);
    assert!(
        actions(&s.events.borrow()).is_empty(),
        "{:?}",
        s.events.borrow()
    );
}

/// Свободный слот, занятый узлом посреди нажатия, нажатие не передаёт:
/// отпускание не даёт ни действия нового узла, ни просьбы занятого слота;
/// следующий клик — уже узлу.
#[test]
fn a5_slot_filled_during_press_does_not_inherit_it() {
    let rig = rig();
    let n = Cell::new(3_u32);
    let mut st = RadialState::default();
    let mut evs = Vec::new();
    let frame = |events: Vec<Event>, st: &mut RadialState, evs: &mut Vec<RadialEvent<u32>>| {
        let _ = rig.frame(events, |ui| {
            let mut r = Radial::new();
            for i in 0..n.get() {
                r.push(Node::new(format!("Сота {i}"), i).id(("a5s", i)));
            }
            let rect = Rect::from_center_size(C, Vec2::splat(300.0));
            let out = egui_radial::HexOrbit::new("a5-slots")
                .size(Size::Fixed(300.0))
                .slots(true)
                .animate(false)
                .show_in(ui, rect, &r, st);
            evs.extend(out.events);
        });
    };
    // Позиция 3 — клетка (2, 0): при трёх узлах свободный слот.
    let p = hex_at(2.0, 0.0);
    frame(vec![], &mut st, &mut evs);
    frame(vec![Event::PointerMoved(p)], &mut st, &mut evs);
    frame(
        vec![ev::pointer_button(p, PointerButton::Primary, true, M)],
        &mut st,
        &mut evs,
    );
    n.set(4);
    frame(vec![], &mut st, &mut evs);
    frame(
        vec![ev::pointer_button(p, PointerButton::Primary, false, M)],
        &mut st,
        &mut evs,
    );
    frame(vec![], &mut st, &mut evs);
    assert!(evs.is_empty(), "нажатие слота не досталось узлу: {evs:?}");
    frame(ev::click(p, M), &mut st, &mut evs);
    assert_eq!(actions(&evs), [3]);
}

// ---------------------------------------------------------------------------
// Веер (этап 3): `Fan` над миром — HUD и `show_in`.
//
// Сцена: экран 600 × 600, мир — `ScrollArea` с кликабельным холстом (или
// холст на весь экран); веер `Size::Fixed(480)` (k = 1, квадрат 304) в углу
// `BottomRight` квадрата 480 с центром (300, 300): хаб в (502, 502), хорды
// ячеек 142 и 196, подложка до 202 от хаба. Числа — макет v7.

const FAN_A0: f32 = 142.0;
const FAN_A1: f32 = 196.0;
const FAN_PAD: f32 = 6.0;
const FAN_GAP: f32 = 4.0;
/// Хаб `BottomRight` в 38 от угла квадрата 480.
const FAN_HUB: Pos2 = Pos2::new(540.0 - 38.0, 540.0 - 38.0);

#[derive(Clone, Copy, PartialEq)]
enum FanHost {
    Hud,
    In,
}

/// Экранная точка локальной четверти `BottomRight` (оси вверх и влево).
fn fan_at(v: Vec2) -> Pos2 {
    FAN_HUB - v
}

fn fan_u(deg: f32) -> Vec2 {
    Vec2::angled(deg.to_radians())
}

/// Центр ячейки `i` из `n` (середина оси клина между хордами).
fn fan_cell(i: usize, n: usize) -> Pos2 {
    let w = 90.0 / n.max(3) as f32;
    fan_at(fan_u((i as f32 + 0.5) * w) * (0.5 * (FAN_A0 + FAN_A1)))
}

/// Выемка подложки между хабом и ячейками.
fn fan_plate() -> Pos2 {
    fan_at(fan_u(30.0) * 90.0)
}

/// Дальний угол ограничивающего прямоугольника ячейки 2 из 6 (с отступом 1):
/// внутри прямоугольника, вне ячейки и вне подложки.
fn fan_bbox_corner() -> Pos2 {
    let w = 15.0_f32;
    fan_at(vec2(
        FAN_A1 * (2.0 * w).to_radians().cos() - 1.0,
        FAN_A1 * (3.0 * w).to_radians().sin() - 1.0,
    ))
}

/// Вне подложки (приближённо): за внешней хордой или за боковыми сторонами.
fn fan_outside_plate(p: Pos2) -> bool {
    let v = FAN_HUB - p;
    v.x < -(FAN_PAD - 0.5 * FAN_GAP)
        || v.y < -(FAN_PAD - 0.5 * FAN_GAP)
        || v.length() > FAN_A1 + FAN_PAD
}

struct FanFix {
    rig: Rig,
    host: FanHost,
    focus: Option<egui_radial::Focus>,
    /// Якорь HUD (хаб до прижима к рамке).
    anchor: Pos2,
    scroll: bool,
    state: RefCell<RadialState>,
    events: RefCell<Vec<RadialEvent<u32>>>,
    world_clicked: Cell<bool>,
    world_key_w: Cell<bool>,
    offset: Cell<f32>,
    pointer_over: Cell<bool>,
    over_egui: Cell<bool>,
    focused: Cell<bool>,
    used: Cell<Rect>,
}

impl FanFix {
    fn new(host: FanHost) -> Self {
        Self {
            rig: rig(),
            host,
            focus: None,
            anchor: FAN_HUB,
            scroll: true,
            state: RefCell::default(),
            events: RefCell::default(),
            world_clicked: Cell::new(false),
            world_key_w: Cell::new(false),
            offset: Cell::new(0.0),
            pointer_over: Cell::new(false),
            over_egui: Cell::new(false),
            focused: Cell::new(false),
            used: Cell::new(Rect::NOTHING),
        }
    }

    fn draw(&self, ui: &mut Ui) {
        if self.scroll {
            let so = egui::ScrollArea::vertical()
                .id_salt("fan-world")
                .max_height(600.0)
                .show(ui, |ui| {
                    let (_, canvas) = ui.allocate_exact_size(vec2(590.0, 3000.0), Sense::click());
                    self.world_clicked
                        .set(self.world_clicked.get() | canvas.clicked());
                });
            self.offset.set(so.state.clamped_offset().y);
        } else {
            let canvas = ui.interact(ui.max_rect(), Id::unique("fan-canvas"), Sense::click());
            self.world_clicked
                .set(self.world_clicked.get() | canvas.clicked());
        }
        if ui.input(|i| i.key_pressed(egui::Key::W)) {
            self.world_key_w.set(true);
        }
        let mut r = Radial::new();
        for i in 0..6u32 {
            r.push(Node::new(format!("Узел {i}"), i).id(("fp", i)));
        }
        let ctx = ui.ctx().clone();
        let mut fan = egui_radial::Fan::new("pass-fan")
            .size(Size::Fixed(480.0))
            .corner(egui_radial::Corner::BottomRight)
            .animate(false);
        if let Some(f) = self.focus {
            fan = fan.focus(f);
        }
        let st = &mut self.state.borrow_mut();
        let out = match self.host {
            FanHost::Hud => {
                fan.anchor(self.anchor)
                    .show_hud(&ctx, Id::unique("fan-pass-layer"), &r, st)
            }
            FanHost::In => fan.show_in(ui, square(), &r, st),
        };
        self.pointer_over.set(out.pointer_over);
        self.over_egui.set(ctx.is_pointer_over_egui());
        self.focused.set(out.focused);
        self.used.set(out.used_rect);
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

/// Веер в HUD: за внешней хордой подложки и в углу прямоугольника ячейки вне
/// форм пустое место отдаёт миру клик и колесо (прокол, Ф1); ячейка — нет.
#[test]
fn hud_fan_empty_space_passes_click_and_wheel() {
    let corner = fan_bbox_corner();
    let beyond = fan_at(fan_u(45.0) * (FAN_A1 + FAN_PAD + 20.0));
    assert!(fan_outside_plate(corner), "{corner:?}");
    assert!(fan_outside_plate(beyond), "{beyond:?}");
    for p in [corner, beyond, pos2(60.0, 60.0)] {
        let s = FanFix::new(FanHost::Hud);
        let _ = s.frame(vec![]);
        let (evs, world) = s.click(p);
        assert!(evs.is_empty(), "{p:?}: {evs:?}");
        assert!(world, "{p:?}: клик ушёл миру");
        assert!(!s.pointer_over.get(), "{p:?}: панель не занята");
        let s = FanFix::new(FanHost::Hud);
        let _ = s.frame(vec![]);
        assert!(s.wheel(p) > 1.0, "{p:?}: колесо крутит мир");
    }
    // Контроль: ячейка поглощает клик и колесо.
    let s = FanFix::new(FanHost::Hud);
    let _ = s.frame(vec![]);
    let (evs, world) = s.click(fan_cell(2, 6));
    assert_eq!(actions(&evs), [2]);
    assert!(!world, "ячейка поглотила клик");
    let s = FanFix::new(FanHost::Hud);
    let _ = s.frame(vec![]);
    assert!(s.wheel(fan_cell(2, 6)) < 1.0, "ячейка поглотила колесо");
}

/// Подложка (выемка между хабом и ячейками) и хаб поглощают клик в HUD и во
/// встроенном веере: мир его не получает.
#[test]
fn hud_fan_plate_absorbs_without_world() {
    for host in [FanHost::Hud, FanHost::In] {
        let s = FanFix::new(host);
        let _ = s.frame(vec![]);
        let (evs, world) = s.click(fan_plate());
        assert!(evs.is_empty(), "{evs:?}");
        assert!(!world, "подложка — нарисованное, мир клика не получает");
        assert!(s.pointer_over.get(), "над подложкой панель занята");
        let s = FanFix::new(host);
        let _ = s.frame(vec![]);
        let (_, world) = s.click(FAN_HUB);
        assert!(!world, "хаб поглотил клик");
        assert!(s.state.borrow().collapsed, "клик по хабу свернул веер");
    }
}

/// `show_in`: углы прямоугольников вне форм поглощаются (R-C3, один слой). Доля
/// площади «поглощено, но вне формы» в квадрате 246 × 246 от хаба — оценка
/// спайка (`docs/RADIAL-SPIKE.md`, «Этап 3: веер»): частями подложки 4,6 %,
/// ожидание плана ≤ 5 %. Здесь — на настоящем виде.
///
/// Оракул «вне формы» — точный (приёмка Task 9): тот же веер в HUD, где
/// поглощение идёт строго по формам (`Seen::resolve`, прокол Ф1), отдаёт
/// точке клик мира ⇔ точка вне ячеек, подложки и хаба. Прежняя оценка
/// (внешний край подложки — дуга A1 + 6, боковые края — полосы) давала
/// 4,8 %, точная доля — 4,6 % (76 из 1657 точек сетки 6 pt); запас до 5 %
/// — 0,4 п. п., оценка шумом формы больше не размыта.
#[test]
fn show_in_fan_bbox_corner_absorbed_documented() {
    // Один угол: поглощён.
    let s = FanFix::new(FanHost::In);
    let _ = s.frame(vec![]);
    let (evs, world) = s.click(fan_bbox_corner());
    assert!(evs.is_empty(), "{evs:?}");
    assert!(!world, "угол прямоугольника ячейки в show_in поглощён");
    // Доля по сетке.
    let mut s = FanFix::new(FanHost::In);
    s.scroll = false;
    let _ = s.frame(vec![]);
    let mut hud = FanFix::new(FanHost::Hud);
    hud.scroll = false;
    let _ = hud.frame(vec![]);
    let step = 6.0;
    let mut total = 0usize;
    let mut slop = 0usize;
    let mut approx = 0usize;
    let mut y = 0.0;
    while y < 246.0 {
        let mut x = 0.0;
        while x < 246.0 {
            let v = vec2(x + 0.5 * step, y + 0.5 * step);
            let p = fan_at(v);
            x += step;
            // Хаб (сворачивает веер) и его кромку не трогаем.
            if v.length() < 34.0 {
                continue;
            }
            total += 1;
            let (_, world) = s.click(p);
            let (_, outside) = hud.click(p);
            // `show_in` не пропускает того, что HUD поглощает (формы — те же).
            assert!(!(world && !outside), "{p:?}: show_in пропустил форму");
            if !world && outside {
                slop += 1;
            }
            if !world && fan_outside_plate(p) {
                approx += 1;
            }
        }
        y += step;
    }
    let share = slop as f32 / total as f32;
    eprintln!(
        "доля show_in: {slop}/{total} = {:.1} % (оценка дугой: {approx}/{total} = {:.1} %)",
        share * 100.0,
        approx as f32 / total as f32 * 100.0
    );
    assert!(share > 0.0, "углы прямоугольников поглощаются: {share}");
    assert!(share <= 0.05, "доля {:.1} % выше 5 %", share * 100.0);
}

/// `ctx.is_pointer_over_egui()` и `RadialOutput::pointer_over`: над ячейкой и
/// подложкой — истина, за подложкой (в HUD — и в углу прямоугольника) — ложь.
#[test]
fn is_pointer_over_egui_over_cell_true_beyond_plate_false() {
    for host in [FanHost::Hud, FanHost::In] {
        let mut s = FanFix::new(host);
        s.scroll = false;
        let _ = s.frame(vec![]);
        // Встроенный веер живёт в корневом слое: `is_pointer_over_egui` над
        // ним ложна всегда; слой HUD — истинен над нарисованным.
        let hud = host == FanHost::Hud;
        for p in [fan_cell(2, 6), fan_plate()] {
            s.to(p);
            assert!(s.pointer_over.get(), "{p:?}: pointer_over");
            assert_eq!(s.over_egui.get(), hud, "{p:?}: is_pointer_over_egui");
        }
        let beyond = fan_at(fan_u(45.0) * (FAN_A1 + FAN_PAD + 20.0));
        for p in [beyond, fan_bbox_corner(), pos2(60.0, 60.0)] {
            s.to(p);
            assert!(!s.pointer_over.get(), "{p:?}: pointer_over");
            assert!(!s.over_egui.get(), "{p:?}: is_pointer_over_egui");
        }
    }
}

/// `Focus::Off` (по умолчанию в HUD): клик по ячейке фокус не берёт, WASD
/// и Tab остаются миру.
#[test]
fn fan_focus_off_keeps_world_keyboard() {
    let s = FanFix::new(FanHost::Hud);
    let _ = s.frame(vec![]);
    let (evs, _) = s.click(fan_cell(1, 6));
    assert_eq!(actions(&evs), [1]);
    let _ = s.frame(vec![]);
    assert!(!s.rig.ctx().egui_wants_keyboard_input());
    assert!(!s.focused.get());
    let _ = s.frame(ev::key(egui::Key::W, M));
    assert!(s.world_key_w.get(), "W дошла до мира");
    let _ = s.frame(ev::key(egui::Key::Tab, M));
    let _ = s.frame(vec![]);
    assert!(!s.focused.get(), "Tab хаб не фокусирует");
}

/// Хаб HUD-веера прижат к углу экрана (якорь за краем): рамка обрезает
/// квадрат, хаб встаёт в 38 от угла экрана. Пустое место и угол
/// прямоугольника ячейки вне форм по-прежнему отдают миру клик и колесо,
/// ячейка и подложка поглощают.
#[test]
fn hud_fan_hub_in_screen_corner_passes_empty_space() {
    let hub = pos2(600.0 - 38.0, 600.0 - 38.0);
    let at = |v: Vec2| hub - v;
    let corner = at(vec2(
        FAN_A1 * 30.0_f32.to_radians().cos() - 1.0,
        FAN_A1 * 45.0_f32.to_radians().sin() - 1.0,
    ));
    let beyond = at(fan_u(45.0) * (FAN_A1 + FAN_PAD + 20.0));
    let cell = at(fan_u(37.5) * (0.5 * (FAN_A0 + FAN_A1)));
    let plate = at(fan_u(30.0) * 90.0);
    let make = || {
        let mut s = FanFix::new(FanHost::Hud);
        s.anchor = pos2(599.0, 599.0);
        let _ = s.frame(vec![]);
        let _ = s.frame(vec![]);
        s
    };
    for p in [corner, beyond] {
        let s = make();
        let (evs, world) = s.click(p);
        assert!(evs.is_empty(), "{p:?}: {evs:?}");
        assert!(world, "{p:?}: клик ушёл миру");
        assert!(make().wheel(p) > 1.0, "{p:?}: колесо крутит мир");
    }
    let (evs, world) = make().click(cell);
    assert_eq!(actions(&evs), [2], "ячейка в углу экрана");
    assert!(!world);
    let (evs, world) = make().click(plate);
    assert!(evs.is_empty() && !world, "подложка поглощает");
}

// ---------------------------------------------------------------------------
// Колесо (этап 4): `Wheel` над миром — popup, HUD и `show_in`.
//
// Сцена: экран 600 × 600, мир — `ScrollArea` с кликабельным холстом; колесо
// `Size::Fixed(480)` (k = 1, квадрат 364) с центром (300, 300): апофемы
// секторов 58 и 132, плитки на 140..178. Узел 2 — с тремя детьми.

const WC: Pos2 = Pos2::new(300.0, 300.0);
const W_R0: f32 = 58.0;
const W_R1: f32 = 132.0;
const W_RIGHT: PointerButton = PointerButton::Secondary;

#[derive(Clone, Copy, PartialEq)]
enum WheelHost {
    Popup,
    Hud,
    In,
}

fn w_u(deg: f32) -> Vec2 {
    Vec2::angled(deg.to_radians())
}

fn w_axis(k: usize) -> f32 {
    -90.0 + 45.0 * k as f32
}

/// Середина сектора `k`.
fn w_sector(k: usize) -> Pos2 {
    WC + w_u(w_axis(k)) * (0.5 * (W_R0 + W_R1))
}

struct WheelFix {
    rig: Rig,
    host: WheelHost,
    /// Мир — `ScrollArea` (колесо мыши крутит его); иначе холст на весь экран,
    /// не занимающий места (`is_pointer_over_egui` честна).
    scroll: Cell<bool>,
    open: Cell<bool>,
    open_on_press: Cell<bool>,
    at: Cell<Option<Pos2>>,
    state: RefCell<RadialState>,
    events: RefCell<Vec<RadialEvent<u32>>>,
    world_clicked: Cell<bool>,
    world_hovered: Cell<bool>,
    offset: Cell<f32>,
    pointer_over: Cell<bool>,
    over_egui: Cell<bool>,
}

impl WheelFix {
    fn new(host: WheelHost) -> Self {
        let s = Self {
            rig: rig(),
            host,
            scroll: Cell::new(true),
            open: Cell::new(host != WheelHost::Popup),
            open_on_press: Cell::new(false),
            at: Cell::new(None),
            state: RefCell::default(),
            events: RefCell::default(),
            world_clicked: Cell::new(false),
            world_hovered: Cell::new(false),
            offset: Cell::new(0.0),
            pointer_over: Cell::new(false),
            over_egui: Cell::new(false),
        };
        // Тёплый старт: первый кадр раскладки позади.
        for _ in 0..3 {
            let _ = s.frame(vec![]);
        }
        s
    }

    fn draw(&self, ui: &mut Ui) {
        if self.scroll.get() {
            let so = egui::ScrollArea::vertical()
                .id_salt("wheel-world")
                .max_height(600.0)
                .show(ui, |ui| {
                    let (_, canvas) = ui.allocate_exact_size(vec2(590.0, 3000.0), Sense::click());
                    self.world_clicked.set(
                        self.world_clicked.get() | canvas.clicked() | canvas.secondary_clicked(),
                    );
                    self.world_hovered.set(canvas.hovered());
                });
            self.offset.set(so.state.clamped_offset().y);
        } else {
            let canvas = ui.interact(ui.max_rect(), Id::unique("wheel-canvas"), Sense::click());
            self.world_clicked
                .set(self.world_clicked.get() | canvas.clicked() | canvas.secondary_clicked());
            self.world_hovered.set(canvas.hovered());
        }
        let ctx = ui.ctx().clone();
        if self.open_on_press.get()
            && !self.open.get()
            && let Some(p) =
                ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()))
            && let Some(p) = p
        {
            self.at.set(Some(p));
            self.open.set(true);
        }
        let at = self.at.get().unwrap_or(WC);
        let mut r = Radial::new();
        for i in 0..8u32 {
            let mut node = Node::new(format!("Узел {i}"), i).id(("wp", i));
            if i == 2 {
                for j in 0..3 {
                    node = node.child(Child::new(format!("Дитя {j}"), 100 + j).id(("wpk", j)));
                }
            }
            r.push(node);
        }
        let w = Wheel::new("pass-wheel")
            .size(Size::Fixed(480.0))
            .animate(false);
        let st = &mut self.state.borrow_mut();
        let out = match self.host {
            WheelHost::Popup => w.show_popup(&ctx, at, self.open.get(), &r, st),
            WheelHost::Hud => w
                .anchor(at)
                .show_hud(&ctx, Id::unique("wheel-pass-layer"), &r, st),
            WheelHost::In => w.show_in(ui, square(), &r, st),
        };
        if out.events.iter().any(|e| matches!(e, RadialEvent::Closed)) {
            self.open.set(false);
        }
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

    /// Клик в `p`: события панели и «миру пришёл клик».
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

    /// Нажатие правой кнопкой в `p`: popup открывается этим кадром.
    fn press(&self, p: Pos2) {
        self.open_on_press.set(true);
        self.press_on(p);
    }

    fn press_on(&self, p: Pos2) {
        self.to(p);
        let _ = self.frame(vec![
            Event::PointerMoved(p),
            ev::pointer_button(p, W_RIGHT, true, M),
        ]);
    }

    fn swipe(&self, from: Pos2, to: Pos2, steps: usize) {
        for i in 1..=steps {
            let p = from + (to - from) * (i as f32 / steps as f32);
            let _ = self.frame(vec![Event::PointerMoved(p)]);
        }
    }

    fn release(&self, p: Pos2) {
        let _ = self.frame(vec![
            Event::PointerMoved(p),
            ev::pointer_button(p, W_RIGHT, false, M),
        ]);
        let _ = self.frame(vec![]);
    }
}

/// Popup: клик по миру вне колеса закрывает его (`Closed`) и доходит до мира
/// (одно нажатие — и закрытие, и действие мира); клик по сектору — выбор без
/// клика мира.
#[test]
fn wheel_popup_click_outside_closes_and_reaches_world() {
    let outside = pos2(60.0, 60.0);
    let s = WheelFix::new(WheelHost::Popup);
    s.open.set(true);
    for _ in 0..3 {
        let _ = s.frame(vec![]);
    }
    let (evs, world) = s.click(outside);
    assert!(
        evs.iter().any(|e| matches!(e, RadialEvent::Closed)),
        "клик снаружи закрыл popup: {evs:?}"
    );
    assert!(world, "клик дошёл до мира");
    assert!(!s.open.get());

    // Контроль: сектор поглощает клик.
    let s = WheelFix::new(WheelHost::Popup);
    s.open.set(true);
    for _ in 0..3 {
        let _ = s.frame(vec![]);
    }
    let (evs, world) = s.click(w_sector(4));
    assert_eq!(actions(&evs), [4], "{evs:?}");
    assert!(!world, "сектор поглотил клик");
}

/// HUD: пустое место (угол квадрата вне колеса, вне восьмиугольника у вершины
/// без плиток, за рамкой колеса) отдаёт миру клик и колесо; сектор, центр и
/// выемка плитки — нет.
#[test]
fn hud_wheel_empty_positions_pass_through() {
    // Вершина восьмиугольника сектора на радиусе R1 / cos(22,5°) ≈ 143;
    // плитки без горячего сектора не показаны.
    let beyond_vertex = WC + w_u(w_axis(0) + 22.5) * 160.0;
    let square_corner = WC + vec2(175.0, 175.0);
    let far = pos2(60.0, 60.0);
    for p in [beyond_vertex, square_corner, far] {
        let s = WheelFix::new(WheelHost::Hud);
        s.scroll.set(false);
        let (evs, world) = s.click(p);
        assert!(evs.is_empty(), "{p:?}: {evs:?}");
        assert!(world, "{p:?}: клик ушёл миру");
        assert!(!s.pointer_over.get(), "{p:?}: панель не занята");
        assert!(!s.over_egui.get(), "{p:?}: is_pointer_over_egui");
        let s = WheelFix::new(WheelHost::Hud);
        assert!(s.wheel(p) > 1.0, "{p:?}: колесо крутит мир");
    }
    // Контроль: сектор поглощает клик, колесо и держит `pointer_over`.
    let s = WheelFix::new(WheelHost::Hud);
    let (evs, world) = s.click(w_sector(4));
    assert_eq!(actions(&evs), [4], "{evs:?}");
    assert!(!world, "сектор поглотил клик");
    let s = WheelFix::new(WheelHost::Hud);
    assert!(s.wheel(w_sector(4)) < 1.0, "сектор поглотил колесо");
    let s = WheelFix::new(WheelHost::Hud);
    s.scroll.set(false);
    s.to(w_sector(4));
    assert!(s.pointer_over.get() && s.over_egui.get());
    // Центр поглощает.
    let s = WheelFix::new(WheelHost::Hud);
    let (_, world) = s.click(WC);
    assert!(!world, "центр поглотил клик");
}

/// Жест блокирует мир только пока жив: клик, колесо, наведение мира за
/// пределами колеса во время жеста не доходят до мира; после отпускания и
/// закрытия — доходят.
#[test]
fn wheel_gesture_blocks_world_only_while_alive() {
    let away = pos2(60.0, 540.0);
    let s = WheelFix::new(WheelHost::Popup);
    s.press(WC);
    assert!(s.open.get(), "кадр нажатия открыл колесо");
    s.swipe(WC, w_sector(4), 4);
    // Указатель уходит в мир за гистерезис — жест жив до отпускания.
    s.swipe(w_sector(4), away, 5);
    assert!(!s.world_hovered.get(), "мир не наведён во время жеста");
    let before = s.offset.get();
    let _ = s.frame(vec![ev::wheel(vec2(0.0, -80.0), M)]);
    for _ in 0..10 {
        let _ = s.frame(vec![]);
    }
    assert!(
        (s.offset.get() - before).abs() < 1.0,
        "колесо мыши миру не ушло"
    );
    assert!(s.pointer_over.get(), "pointer_over истинен в жесте");
    // Отпускание над сектором — выбор и закрытие.
    s.swipe(away, w_sector(4), 6);
    s.release(w_sector(4));
    assert!(!s.open.get(), "после выбора popup закрыт");
    // Жив больше нет: мир получает и колесо, и клик.
    s.events.borrow_mut().clear();
    s.world_clicked.set(false);
    let (_, world) = s.click(away);
    assert!(world, "после жеста клик доходит до мира");
    assert!(s.wheel(away) > 1.0, "после жеста колесо крутит мир");
}

/// `ctx.is_pointer_over_egui()` в жесте истинна всюду (указатель ведёт колесо),
/// после жеста — ложна над миром.
#[test]
fn is_pointer_over_egui_during_gesture_true_after_false() {
    let away = pos2(60.0, 540.0);
    let s = WheelFix::new(WheelHost::Popup);
    s.scroll.set(false);
    s.press(WC);
    s.swipe(WC, w_sector(2), 4);
    s.swipe(w_sector(2), away, 5);
    assert!(s.over_egui.get(), "в жесте над миром: is_pointer_over_egui");
    assert!(s.pointer_over.get(), "в жесте: pointer_over");
    // Esc отменяет жест и закрывает popup.
    let _ = s.frame(ev::key(egui::Key::Escape, M));
    s.release(away);
    for _ in 0..3 {
        let _ = s.frame(vec![]);
    }
    s.to(away);
    assert!(!s.open.get());
    assert!(!s.over_egui.get(), "после жеста над миром: ложно");
    assert!(!s.pointer_over.get(), "после жеста: pointer_over ложен");
}

/// `show_in`: сектор поглощает клик (выбор без клика мира), жест со своего
/// сектора до плитки — выбор ребёнка без клика мира.
#[test]
fn show_in_wheel_absorbs_click_and_gesture() {
    let s = WheelFix::new(WheelHost::In);
    let (evs, world) = s.click(w_sector(4));
    assert_eq!(actions(&evs), [4], "{evs:?}");
    assert!(!world, "сектор поглотил клик");
    let s = WheelFix::new(WheelHost::In);
    s.events.borrow_mut().clear();
    s.world_clicked.set(false);
    let tile = WC + w_u(w_axis(2)) * 159.0;
    s.press_on(w_sector(2));
    s.swipe(w_sector(2), tile, 6);
    s.release(tile);
    assert!(
        s.events
            .borrow()
            .iter()
            .any(|e| matches!(e, RadialEvent::Action(101..=102))),
        "{:?}",
        s.events.borrow().len()
    );
    assert!(!s.world_clicked.get(), "мир клика не получил");
}
