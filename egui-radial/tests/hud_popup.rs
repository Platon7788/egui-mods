//! Размещения над миром (Task 11, спека §6): `show_hud` и `show_popup`, слои,
//! перенос.
//!
//! Фикстура U8: экран 800 × 600; мир — `ScrollArea` с холстом
//! `click_and_drag` на всю ширину, холст ещё и сам читает колесо, пока
//! указатель над ним (как `Scene`: `contains_pointer`). Поверх — HUD
//! (`show_hud`) квадратом 480 с центром (400, 300): при 480 pt стиль не
//! масштабируется — кольцо 124, узел 50, хаб 60, четыре узла сверху, справа,
//! снизу и слева.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use egui::epaint::CircleShape;
use egui::{
    Color32, Event, Id, Key, LayerId, Modifiers, Pos2, Rect, ScrollArea, Sense, Shape, Ui, Vec2,
    Visuals, pos2, vec2,
};
use egui_radial::{
    Child, Class, Node, Orbit, Placement, Radial, RadialEvent, RadialOutput, RadialState,
    RadialStyle, Selection, Size, Wheel, pin,
};
use egui_test_rig::{FrameOutput, Rig, ev};

const M: Modifiers = Modifiers::NONE;
const C: Pos2 = Pos2::new(400.0, 300.0);
const RING: f32 = 124.0;
/// Пустое место панели: между хабом (r 30) и кольцом.
const EMPTY: Pos2 = Pos2::new(400.0, 240.0);
/// Далеко от панели (над миром).
const AWAY: Pos2 = Pos2::new(60.0, 560.0);
const FILL_A: Color32 = Color32::from_rgb(11, 12, 13);
const FILL_B: Color32 = Color32::from_rgb(31, 32, 33);
const FILL_POP: Color32 = Color32::from_rgb(51, 52, 53);

fn node(i: usize) -> Pos2 {
    let a = (-90.0 + 90.0 * i as f32).to_radians();
    C + RING * vec2(a.cos(), a.sin())
}

fn screen() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))
}

fn rig() -> Rig {
    Rig::new([800.0, 600.0]).warmed_up()
}

fn style(fill: Color32) -> RadialStyle {
    let mut s = RadialStyle::from_visuals(&Visuals::dark());
    s.node_bg = fill;
    s.fill_opacity = 1.0;
    s
}

/// Четыре действия `base + 1 ..= base + 4`; у третьего — два ребёнка.
fn radial(base: u32) -> Radial<'static, u32> {
    Radial::new()
        .node(Node::new("Один", base + 1))
        .node(Node::new("Два", base + 2))
        .node(
            Node::new("Три", base + 3)
                .child(Child::new("Альфа", base + 31))
                .child(Child::new("Бета", base + 32)),
        )
        .node(Node::new("Четыре", base + 4))
}

fn hud_id() -> Id {
    Id::unique("hud_a")
}

fn hud() -> Orbit<'static> {
    Orbit::new("hud")
        .style(style(FILL_A))
        .size(Size::Fixed(480.0))
        .anchor(C)
}

fn popup() -> Orbit<'static> {
    Orbit::new("pop")
        .style(style(FILL_POP))
        .size(Size::Fixed(480.0))
        .selection(Selection::Momentary)
}

#[derive(Default)]
struct World {
    /// Мир — `ScrollArea` с холстом (иначе голый холст `interact` на весь
    /// экран, как игровой мир: корневой `Ui` свободен, и над пустым местом
    /// `is_pointer_over_egui()` ложен).
    scroll: bool,
    clicked: bool,
    dragged: bool,
    /// Колесо, прочитанное холстом под указателем (как `Scene`).
    wheel: f32,
    /// Сдвиг `ScrollArea`.
    offset: f32,
    /// Клавиша W дошла до мира.
    key_w: bool,
}

/// Мир под панелью: холст на весь экран или `ScrollArea` с холстом на 2000 pt.
fn world(ui: &mut Ui, w: &RefCell<World>) {
    if !w.borrow().scroll {
        let resp = ui.interact(ui.max_rect(), Id::unique("canvas"), Sense::click_and_drag());
        let mut w = w.borrow_mut();
        w.clicked |= resp.clicked();
        w.dragged |= resp.dragged();
        if resp.contains_pointer() {
            w.wheel += ui.input(|i| i.smooth_scroll_delta.y.abs());
        }
        w.key_w |= ui.input(|i| i.key_pressed(Key::W));
        return;
    }
    let out = ScrollArea::vertical()
        .id_salt("world")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let (_, resp) =
                ui.allocate_exact_size(vec2(ui.available_width(), 2000.0), Sense::click_and_drag());
            let mut w = w.borrow_mut();
            w.clicked |= resp.clicked();
            w.dragged |= resp.dragged();
            if resp.contains_pointer() {
                w.wheel += ui.input(|i| i.smooth_scroll_delta.y.abs());
            }
            w.key_w |= ui.input(|i| i.key_pressed(Key::W));
        });
    w.borrow_mut().offset = out.state.clamped_offset().y;
}

#[derive(Default)]
struct Seen {
    events: Vec<RadialEvent<u32>>,
    pointer_over: bool,
    used_rect: Option<Rect>,
    class: Option<Class>,
    focused: bool,
    layer: Option<LayerId>,
}

impl Seen {
    fn take(&mut self, out: RadialOutput<u32>) {
        self.events.extend(out.events);
        self.pointer_over = out.pointer_over;
        self.used_rect = Some(out.used_rect);
        self.class = Some(out.class);
        self.focused = out.focused;
        self.layer = out.layer;
    }
}

/// Кадр фикстуры: мир, затем HUD с настройкой `cfg`.
fn scene<'a>(
    w: &'a RefCell<World>,
    st: &'a RefCell<RadialState>,
    seen: &'a RefCell<Seen>,
    cfg: impl Fn(Orbit<'static>) -> Orbit<'static> + 'a,
) -> impl FnMut(&mut Ui) + 'a {
    move |ui: &mut Ui| {
        world(ui, w);
        let ctx = ui.ctx().clone();
        let out = cfg(hud()).show_hud(&ctx, hud_id(), &radial(0), &mut st.borrow_mut());
        seen.borrow_mut().take(out);
    }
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

fn closed(events: &[RadialEvent<u32>]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, RadialEvent::Closed))
        .count()
}

fn circles(out: &FrameOutput) -> Vec<CircleShape> {
    out.flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::Circle(c) => Some(c),
            _ => None,
        })
        .collect()
}

/// Индекс первого круга с заливкой `fill` в порядке отрисовки.
fn paint_index(out: &FrameOutput, fill: Color32) -> Option<usize> {
    out.flat()
        .iter()
        .position(|s| matches!(s, Shape::Circle(c) if c.fill == fill))
}

/// Кадры без событий, пока egui просит перерисовку; число таких кадров.
fn run_until_idle(rig: &Rig, mut f: impl FnMut(&mut Ui)) -> usize {
    let mut busy = 0;
    while rig.frame(vec![], &mut f).repaint_delay() != Duration::MAX {
        busy += 1;
        assert!(busy < 400, "анимация не кончается");
    }
    busy
}

// ---------------------------------------------------------------------------
// HUD над миром: сквозной ввод, поглощение, `is_pointer_over_egui`.

#[test]
fn hud_over_canvas_passes_wheel_and_click_from_empty_space() {
    for scroll in [true, false] {
        let rig = rig();
        let w = RefCell::new(World {
            scroll,
            ..World::default()
        });
        let (st, seen) = (RefCell::default(), RefCell::default());
        let mut f = scene(&w, &st, &seen, |o| o);
        rig.settle(2, &mut f);

        rig.frame(ev::click(EMPTY, M), &mut f);
        assert!(w.borrow().clicked, "клик по пустому месту HUD — миру");

        rig.drag(EMPTY, EMPTY + vec2(0.0, 30.0), 4, M, &mut f);
        assert!(w.borrow().dragged, "тяга с пустого места — миру");

        rig.frame(vec![Event::PointerMoved(EMPTY)], &mut f);
        rig.frame(vec![ev::wheel(vec2(0.0, -120.0), M)], &mut f);
        rig.settle(20, &mut f);
        let w = w.borrow();
        if scroll {
            assert!(w.offset > 0.0, "ScrollArea под пустым местом прокрутилась");
        }
        assert!(
            w.wheel > 0.0,
            "холст (как Scene) получил колесо, ScrollArea: {scroll}"
        );
        assert!(
            seen.borrow().events.is_empty(),
            "{:?}",
            seen.borrow().events
        );
    }
}

#[test]
fn wheel_over_node_is_absorbed_not_leaked() {
    let rig = rig();
    let w = RefCell::new(World {
        scroll: true,
        ..World::default()
    });
    let (st, seen) = (RefCell::default(), RefCell::default());
    let mut f = scene(&w, &st, &seen, |o| o);
    rig.settle(2, &mut f);
    rig.frame(vec![Event::PointerMoved(node(0))], &mut f);
    rig.frame(vec![ev::wheel(vec2(0.0, -120.0), M)], &mut f);
    rig.settle(20, &mut f);
    {
        let w = w.borrow();
        assert_eq!(w.offset, 0.0, "колесо над узлом миру не ушло");
        assert_eq!(w.wheel, 0.0, "и холсту тоже");
    }
    rig.frame(ev::click(node(0), M), &mut f);
    assert_eq!(actions(&seen.borrow().events), [1]);
    assert!(!w.borrow().clicked, "узел поглотил клик");
}

#[test]
fn is_pointer_over_egui_true_over_node_false_over_empty() {
    let rig = rig();
    let (w, st, seen) = (RefCell::default(), RefCell::default(), RefCell::default());
    let mut f = scene(&w, &st, &seen, |o| o);
    rig.settle(2, &mut f);
    let probe = |at: Pos2, f: &mut dyn FnMut(&mut Ui)| {
        rig.frame(vec![Event::PointerMoved(at)], &mut *f);
        let ctx = rig.ctx();
        (ctx.is_pointer_over_egui(), ctx.egui_wants_pointer_input())
    };
    assert_eq!(probe(node(1), &mut f), (true, true), "над узлом");
    assert!(seen.borrow().pointer_over);
    assert_eq!(probe(EMPTY, &mut f), (false, false), "над пустым местом");
    assert!(!seen.borrow().pointer_over);
    assert_eq!(probe(C, &mut f), (true, true), "над хабом");

    // Тяга, начатая на узле и ушедшая на пустое место: панель держит указатель.
    rig.frame(ev::press(node(0), M), &mut f);
    rig.frame(vec![Event::PointerMoved(EMPTY)], &mut f);
    assert!(seen.borrow().pointer_over, "тяга с узла — pointer_over");
    assert!(rig.ctx().egui_wants_pointer_input());
    rig.frame(ev::release(EMPTY, M), &mut f);
    assert!(!w.borrow().dragged, "мир не панорамировался");
    rig.frame(vec![Event::PointerMoved(EMPTY)], &mut f);
    assert!(!seen.borrow().pointer_over);
}

// ---------------------------------------------------------------------------
// Слои: два HUD, popup над HUD.

#[test]
fn two_huds_have_deterministic_order_and_bring_to_front_works() {
    let rig = rig();
    let (sa, sb) = (RefCell::default(), RefCell::default());
    let (ea, eb) = (RefCell::new(Seen::default()), RefCell::new(Seen::default()));
    let raise_a = Cell::new(false);
    let mut f = |ui: &mut Ui| {
        let ctx = ui.ctx().clone();
        let a = hud().show_hud(&ctx, Id::unique("hud_a"), &radial(0), &mut sa.borrow_mut());
        if raise_a.take() {
            a.bring_to_front(&ctx);
        }
        ea.borrow_mut().take(a);
        let b = Orbit::new("hud_b")
            .style(style(FILL_B))
            .size(Size::Fixed(480.0))
            .anchor(C)
            .show_hud(&ctx, Id::unique("hud_b"), &radial(10), &mut sb.borrow_mut());
        eb.borrow_mut().take(b);
    };
    let out = rig.settle(2, &mut f);
    assert!(
        paint_index(&out, FILL_B) > paint_index(&out, FILL_A),
        "B показан позже — рисуется выше"
    );
    rig.frame(ev::click(node(0), M), &mut f);
    assert_eq!(actions(&eb.borrow().events), [11], "B выше и в попадании");
    assert!(actions(&ea.borrow().events).is_empty());

    // Повтор кадров порядок не меняет.
    let out = rig.settle(3, &mut f);
    assert!(paint_index(&out, FILL_B) > paint_index(&out, FILL_A));

    let layer_a = ea.borrow().layer.expect("слой HUD");
    assert_eq!(
        layer_a,
        LayerId::new(egui::Order::Foreground, Id::unique("hud_a"))
    );
    // Выход встроенной панели слоя не имеет — ничего не делает.
    RadialOutput::<u32>::default().bring_to_front(rig.ctx());
    raise_a.set(true);
    ea.borrow_mut().events.clear();
    eb.borrow_mut().events.clear();
    let out = rig.settle(2, &mut f);
    assert!(
        paint_index(&out, FILL_A) > paint_index(&out, FILL_B),
        "после bring_to_front(A) A рисуется выше"
    );
    rig.frame(ev::click(node(1), M), &mut f);
    assert_eq!(actions(&ea.borrow().events), [2], "и получает клик");
    assert!(actions(&eb.borrow().events).is_empty());
}

#[test]
fn popup_over_hud_draws_and_hits_above() {
    for popup_first in [false, true] {
        let rig = rig();
        let (sh, sp) = (RefCell::default(), RefCell::default());
        let (eh, ep) = (RefCell::new(Seen::default()), RefCell::new(Seen::default()));
        let (show_hud, open) = (Cell::new(!popup_first), Cell::new(popup_first));
        let mut f = |ui: &mut Ui| {
            let ctx = ui.ctx().clone();
            if show_hud.get() {
                let h = hud().show_hud(&ctx, hud_id(), &radial(0), &mut sh.borrow_mut());
                eh.borrow_mut().take(h);
            }
            let p = popup().show_popup(&ctx, C, open.get(), &radial(20), &mut sp.borrow_mut());
            ep.borrow_mut().take(p);
        };
        run_until_idle(&rig, &mut f);
        // Второй слой появляется позже первого.
        show_hud.set(true);
        open.set(true);
        run_until_idle(&rig, &mut f);
        let out = rig.frame(vec![], &mut f);
        assert!(
            paint_index(&out, FILL_POP) > paint_index(&out, FILL_A),
            "popup рисуется над HUD (popup первым: {popup_first})"
        );
        rig.frame(ev::click(node(0), M), &mut f);
        assert_eq!(
            actions(&ep.borrow().events),
            [21],
            "popup первым: {popup_first}"
        );
        assert!(
            actions(&eh.borrow().events).is_empty(),
            "HUD клика не получил"
        );
    }
}

// ---------------------------------------------------------------------------
// Перенос и прижим.

/// Положение относительно рамки — доля хода: после пересчёта центр может
/// отличаться на единицу последнего знака `f32`.
fn center_of(seen: &RefCell<Seen>) -> Pos2 {
    seen.borrow().used_rect.expect("кадр был").center()
}

#[test]
fn movable_off_by_default_and_drag_moves_hud_immediately_and_emits_moved_on_release() {
    // Выключено: тяга хаба ничего не двигает и миру не уходит.
    let rig = rig();
    let (w, st, seen) = (
        RefCell::default(),
        RefCell::<RadialState>::default(),
        RefCell::default(),
    );
    let mut f = scene(&w, &st, &seen, |o| o);
    rig.settle(2, &mut f);
    rig.drag(C, C + vec2(60.0, 40.0), 4, M, &mut f);
    assert_eq!(center_of(&seen), C);
    assert_eq!(st.borrow().placement, None);
    assert!(
        !seen
            .borrow()
            .events
            .iter()
            .any(|e| matches!(e, RadialEvent::Moved(_)))
    );
    assert!(!w.borrow().dragged, "тяга хаба миру не ушла");

    // Включено: панель сразу под указателем, `Moved` — при отпускании.
    let rig = self::rig();
    let (w, st, seen) = (
        RefCell::default(),
        RefCell::<RadialState>::default(),
        RefCell::default(),
    );
    let mut f = scene(&w, &st, &seen, |o| o.movable(true));
    rig.settle(2, &mut f);
    let grab = C + vec2(10.0, 5.0); // в хабе, не в центре
    rig.frame(ev::press(grab, M), &mut f);
    for step in 1..=4 {
        let p = grab + vec2(15.0, 10.0) * step as f32;
        rig.frame(vec![Event::PointerMoved(p)], &mut f);
        assert_eq!(
            center_of(&seen),
            p - vec2(10.0, 5.0),
            "шаг {step}: панель нарисована под указателем в том же кадре"
        );
        assert!(seen.borrow().pointer_over);
        assert!(
            !seen
                .borrow()
                .events
                .iter()
                .any(|e| matches!(e, RadialEvent::Moved(_))),
            "Moved только при отпускании"
        );
    }
    let end = grab + vec2(60.0, 40.0);
    rig.frame(ev::release(end, M), &mut f);
    let want = end - vec2(10.0, 5.0);
    let moved: Vec<_> = seen
        .borrow()
        .events
        .iter()
        .filter_map(|e| match e {
            RadialEvent::Moved(p) => Some(*p),
            _ => None,
        })
        .collect();
    assert_eq!(moved, [want]);
    let saved = pin::to_abs(
        st.borrow().placement.expect("положение записано"),
        screen(),
        480.0,
    );
    assert!(saved.distance(want) < 1e-3, "{saved:?} {want:?}");
    assert!(
        !seen
            .borrow()
            .events
            .iter()
            .any(|e| matches!(e, RadialEvent::Collapsed(_))),
        "тяга хаба — не клик"
    );
    assert!(!w.borrow().dragged);
    rig.settle(2, &mut f);
    assert!(
        center_of(&seen).distance(want) < 1e-3,
        "положение из placement"
    );

    // Короткий клик хаба по-прежнему сворачивает.
    rig.frame(ev::click(want, M), &mut f);
    assert!(seen.borrow().events.contains(&RadialEvent::Collapsed(true)));
}

#[test]
fn drag_from_node_does_not_move_hud() {
    let rig = rig();
    let (w, st, seen) = (
        RefCell::default(),
        RefCell::<RadialState>::default(),
        RefCell::default(),
    );
    let mut f = scene(&w, &st, &seen, |o| o.movable(true));
    rig.settle(2, &mut f);
    rig.drag(node(0), node(0) + vec2(60.0, 40.0), 4, M, &mut f);
    assert_eq!(center_of(&seen), C);
    assert_eq!(st.borrow().placement, None);
    assert!(
        seen.borrow().events.is_empty(),
        "{:?}",
        seen.borrow().events
    );
    assert!(!w.borrow().dragged, "тяга с узла миру не ушла");
}

#[test]
fn movable_clamps_to_content_rect() {
    let rig = rig();
    let (w, st, seen) = (
        RefCell::default(),
        RefCell::<RadialState>::default(),
        RefCell::default(),
    );
    let mut f = scene(&w, &st, &seen, |o| o.movable(true));
    rig.settle(2, &mut f);
    rig.drag(C, pos2(790.0, 590.0), 5, M, &mut f);
    let r = seen.borrow().used_rect.unwrap();
    assert!(screen().contains_rect(r), "{r:?}");
    assert_eq!(r.center(), pos2(560.0, 360.0));
    assert!(
        seen.borrow()
            .events
            .contains(&RadialEvent::Moved(pos2(560.0, 360.0)))
    );
    rig.drag(pos2(560.0, 360.0), pos2(-50.0, -50.0), 5, M, &mut f);
    assert_eq!(center_of(&seen), pos2(240.0, 240.0));
}

#[test]
fn hud_clamps_whole_square_to_content_rect() {
    let garbage = Placement::Floating {
        frac: vec2(f32::NAN, 0.5),
        offset: Vec2::ZERO,
    };
    for (pos, anchor, size, want) in [
        (
            Some(pin::to_rel(pos2(10.0, 10.0), screen(), 480.0)),
            None,
            480.0,
            pos2(240.0, 240.0),
        ),
        (None, Some(pos2(790.0, 590.0)), 480.0, pos2(560.0, 360.0)),
        (None, Some(pos2(0.0, 0.0)), 200.0, pos2(100.0, 100.0)),
        // Мусор в `placement` сбрасывается — положение по якорю.
        (
            Some(garbage),
            Some(pos2(300.0, 200.0)),
            200.0,
            pos2(300.0, 200.0),
        ),
        // Больше экрана по высоте — по центру по этой оси.
        (None, Some(pos2(0.0, 0.0)), 700.0, pos2(350.0, 300.0)),
    ] {
        let rig = rig();
        let mut s = RadialState::default();
        s.placement = pos;
        let st = RefCell::new(s);
        let (w, seen) = (RefCell::default(), RefCell::default());
        let mut f = scene(&w, &st, &seen, move |o| {
            let o = o.size(Size::Fixed(size));
            match anchor {
                Some(a) => o.anchor(a),
                None => o,
            }
        });
        rig.settle(2, &mut f);
        let r = seen.borrow().used_rect.unwrap();
        assert_eq!(r.center(), want, "{pos:?} {anchor:?} {size}");
        if size <= 600.0 {
            assert!(screen().contains_rect(r), "{r:?}");
        }
    }
}

// ---------------------------------------------------------------------------
// Popup.

struct Pop {
    open: Cell<bool>,
    state: RefCell<RadialState>,
    seen: RefCell<Seen>,
    world: RefCell<World>,
}

impl Pop {
    fn new() -> Self {
        Self {
            open: Cell::new(false),
            state: RefCell::default(),
            seen: RefCell::default(),
            world: RefCell::default(),
        }
    }

    /// Кадр приложения: мир, popup; по `Closed` приложение закрывает.
    fn frame<'a>(
        &'a self,
        cfg: impl Fn(Orbit<'static>) -> Orbit<'static> + 'a,
    ) -> impl FnMut(&mut Ui) + 'a {
        move |ui: &mut Ui| {
            world(ui, &self.world);
            let ctx = ui.ctx().clone();
            let out = cfg(popup()).show_popup(
                &ctx,
                C,
                self.open.get(),
                &radial(20),
                &mut self.state.borrow_mut(),
            );
            if closed(&out.events) > 0 {
                self.open.set(false);
            }
            self.seen.borrow_mut().take(out);
        }
    }
}

/// Открыть popup и дождаться конца анимации.
fn open_settled(rig: &Rig, p: &Pop, f: &mut dyn FnMut(&mut Ui)) {
    p.open.set(true);
    run_until_idle(rig, &mut *f);
    p.seen.borrow_mut().events.clear();
}

#[test]
fn popup_closes_on_escape_click_outside_and_action_with_options() {
    // Esc.
    let rig = rig();
    let p = Pop::new();
    let mut f = p.frame(|o| o);
    open_settled(&rig, &p, &mut f);
    rig.frame(ev::key(Key::Escape, M), &mut f);
    assert_eq!(closed(&p.seen.borrow().events), 1, "Esc");
    assert!(!p.open.get());

    // Нажатие вне форм: закрывает, нажатие уходит миру; с опцией — нет.
    for (on, want) in [(true, 1), (false, 0)] {
        let rig = self::rig();
        let p = Pop::new();
        let mut f = p.frame(move |o| o.close_on_click_outside(on));
        open_settled(&rig, &p, &mut f);
        rig.frame(ev::click(AWAY, M), &mut f);
        rig.frame(ev::click(EMPTY, M), &mut f);
        assert_eq!(
            closed(&p.seen.borrow().events),
            want,
            "клик вне, опция {on}"
        );
        assert!(p.world.borrow().clicked, "нажатие вне ушло миру");
    }

    // Выбор действия: закрывает; с опцией — нет. Чипы-раскрытие не закрывают.
    for (on, want) in [(true, 1), (false, 0)] {
        let rig = self::rig();
        let p = Pop::new();
        let mut f = p.frame(move |o| o.close_on_action(on));
        open_settled(&rig, &p, &mut f);
        rig.frame(ev::click(node(1), M), &mut f);
        let seen = p.seen.borrow();
        assert_eq!(actions(&seen.events), [22]);
        assert_eq!(closed(&seen.events), want, "действие, опция {on}");
    }

    // Хаб-«×» закрывает.
    let rig = self::rig();
    let p = Pop::new();
    let mut f = p.frame(|o| o);
    open_settled(&rig, &p, &mut f);
    rig.frame(ev::click(C, M), &mut f);
    assert_eq!(closed(&p.seen.borrow().events), 1, "хаб");
    assert!(
        !p.seen
            .borrow()
            .events
            .contains(&RadialEvent::Collapsed(true))
    );

    // Нажатие, которым popup открыли (тот же кадр), его не закрывает.
    let rig = self::rig();
    let p = Pop::new();
    let mut f = p.frame(|o| o);
    rig.settle(2, &mut f);
    p.open.set(true);
    rig.frame(ev::click(AWAY, M), &mut f);
    assert_eq!(closed(&p.seen.borrow().events), 0, "кадр открытия");
    assert!(p.open.get());
}

#[test]
fn popup_escape_closes_chips_first_then_popup() {
    let rig = rig();
    let p = Pop::new();
    let mut f = p.frame(|o| o);
    open_settled(&rig, &p, &mut f);
    rig.frame(ev::click(node(2), M), &mut f);
    assert!(p.state.borrow().open.is_some(), "чипы раскрыты");
    assert_eq!(closed(&p.seen.borrow().events), 0, "раскрытие не закрывает");
    rig.settle(2, &mut f);

    rig.frame(ev::key(Key::Escape, M), &mut f);
    assert_eq!(p.state.borrow().open, None, "первый Esc закрыл чипы");
    assert_eq!(closed(&p.seen.borrow().events), 0);
    assert!(p.open.get());
    rig.settle(2, &mut f);

    rig.frame(ev::key(Key::Escape, M), &mut f);
    assert_eq!(
        closed(&p.seen.borrow().events),
        1,
        "второй Esc закрыл popup"
    );
}

#[test]
fn popup_focus_returns_to_previous_widget() {
    let rig = rig();
    let p = Pop::new();
    let button = Cell::new(None::<Id>);
    let mut inner = p.frame(|o| o);
    let mut f = |ui: &mut Ui| {
        let r = ui.button("До");
        button.set(Some(r.id));
        inner(ui);
    };
    rig.settle(2, &mut f);
    let btn = button.get().unwrap();
    rig.ctx().memory_mut(|m| m.request_focus(btn));
    rig.settle(2, &mut f);
    assert!(rig.ctx().memory(|m| m.has_focus(btn)));

    p.open.set(true);
    rig.settle(3, &mut f);
    assert!(p.seen.borrow().focused, "popup захватил фокус при открытии");
    assert!(!rig.ctx().memory(|m| m.has_focus(btn)));

    rig.frame(ev::key(Key::Escape, M), &mut f);
    assert!(!p.open.get(), "закрыт по Esc");
    rig.settle(2, &mut f);
    assert!(
        rig.ctx().memory(|m| m.has_focus(btn)),
        "фокус вернулся кнопке"
    );

    // И при закрытии выбором.
    p.open.set(true);
    rig.settle(3, &mut f);
    assert!(p.seen.borrow().focused);
    rig.frame(ev::click(node(0), M), &mut f);
    assert!(!p.open.get());
    rig.settle(2, &mut f);
    assert!(rig.ctx().memory(|m| m.has_focus(btn)), "после выбора");
}

#[test]
fn popup_open_animation_plays_each_time_open_toggles() {
    let rig = rig();
    let p = Pop::new();
    let mut f = p.frame(|o| o);
    rig.settle(2, &mut f);
    for round in 0..3 {
        p.open.set(true);
        let first = rig.frame(vec![], &mut f);
        assert_eq!(
            first.repaint_delay(),
            Duration::ZERO,
            "раунд {round}: кадр открытия"
        );
        let mid = rig.frame(vec![], &mut f);
        let small = circles(&mid)
            .iter()
            .filter(|c| c.fill == FILL_POP)
            .all(|c| c.radius < 24.0);
        assert!(small, "раунд {round}: узлы ещё вылетают");
        let busy = run_until_idle(&rig, &mut f);
        assert!(
            busy > 5,
            "раунд {round}: анимации открытия не было ({busy})"
        );
        let open = rig.frame(vec![], &mut f);
        assert_eq!(
            circles(&open).iter().filter(|c| c.fill == FILL_POP).count(),
            5,
            "раунд {round}: четыре узла и хаб"
        );

        p.open.set(false);
        let busy = run_until_idle(&rig, &mut f);
        assert!(
            busy > 5,
            "раунд {round}: анимации закрытия не было ({busy})"
        );
        let gone = rig.frame(vec![], &mut f);
        assert!(
            circles(&gone).is_empty(),
            "раунд {round}: popup не рисуется"
        );
    }
}

#[test]
fn popup_closed_requests_nothing() {
    let rig = rig();
    let p = Pop::new();
    let mut f = p.frame(|o| o);
    let out = rig.settle(3, &mut f);
    assert_eq!(out.repaint_delay(), Duration::MAX, "закрытый — ни кадра");
    assert!(circles(&out).is_empty(), "и ничего не рисует");
    assert!(p.seen.borrow().layer.is_none(), "слоя нет");

    open_settled(&rig, &p, &mut f);
    assert_eq!(
        rig.frame(vec![], &mut f).repaint_delay(),
        Duration::MAX,
        "открытый в покое"
    );
    p.open.set(false);
    run_until_idle(&rig, &mut f);
    for _ in 0..3 {
        let out = rig.frame(vec![], &mut f);
        assert_eq!(out.repaint_delay(), Duration::MAX);
        assert!(circles(&out).is_empty());
    }
    // Слой отпущен: над местом popup указатель — у мира.
    rig.frame(vec![Event::PointerMoved(node(0))], &mut f);
    rig.frame(vec![Event::PointerMoved(node(0))], &mut f);
    assert!(!rig.ctx().is_pointer_over_egui());
    rig.frame(ev::click(node(0), M), &mut f);
    assert!(p.world.borrow().clicked);
}

// ---------------------------------------------------------------------------
// Класс `Hub`, свёрнутый HUD, клавиатура мира.

#[test]
fn hub_class_emits_hub_clicked() {
    let rig = rig();
    let (w, st, seen) = (
        RefCell::default(),
        RefCell::<RadialState>::default(),
        RefCell::default(),
    );
    let mut f = scene(&w, &st, &seen, |o| o.size(Size::Fixed(100.0)));
    rig.settle(2, &mut f);
    assert_eq!(seen.borrow().class, Some(Class::Hub));
    rig.frame(ev::click(C, M), &mut f);
    assert_eq!(seen.borrow().events, [RadialEvent::HubClicked], "HUD");
    assert!(!st.borrow().collapsed);

    let rig = self::rig();
    let p = Pop::new();
    let mut f = p.frame(|o| o.size(Size::Fixed(100.0)));
    open_settled(&rig, &p, &mut f);
    assert_eq!(p.seen.borrow().class, Some(Class::Hub));
    rig.frame(ev::click(C, M), &mut f);
    assert_eq!(p.seen.borrow().events, [RadialEvent::HubClicked], "popup");
    assert!(p.open.get(), "решение за приложением");
}

#[test]
fn collapsed_hud_keeps_only_hub_interactive() {
    let rig = rig();
    let mut s = RadialState::default();
    s.collapsed = true;
    let st = RefCell::new(s);
    let (w, seen) = (RefCell::default(), RefCell::default());
    let mut f = scene(&w, &st, &seen, |o| o);
    rig.settle(2, &mut f);
    let r = seen.borrow().used_rect.unwrap();
    assert_eq!(
        r,
        Rect::from_center_size(C, Vec2::splat(60.0)),
        "занят только хаб"
    );

    rig.frame(vec![Event::PointerMoved(node(0))], &mut f);
    rig.frame(vec![Event::PointerMoved(node(0))], &mut f);
    assert!(!rig.ctx().is_pointer_over_egui(), "место узла свободно");
    rig.frame(ev::click(node(0), M), &mut f);
    assert!(w.borrow().clicked, "клик на месте узла — миру");
    assert!(seen.borrow().events.is_empty());

    rig.frame(ev::click(C, M), &mut f);
    assert_eq!(seen.borrow().events, [RadialEvent::Collapsed(false)]);
}

#[test]
fn hud_focus_off_keeps_game_keyboard() {
    let rig = rig();
    let (w, st, seen) = (
        RefCell::default(),
        RefCell::<RadialState>::default(),
        RefCell::default(),
    );
    let mut f = scene(&w, &st, &seen, |o| o);
    rig.settle(2, &mut f);
    rig.frame(ev::click(node(0), M), &mut f);
    assert_eq!(actions(&seen.borrow().events), [1]);
    rig.settle(2, &mut f);
    assert!(
        !rig.ctx().egui_wants_keyboard_input(),
        "клик по узлу фокус не взял"
    );
    assert!(!seen.borrow().focused);
    rig.frame(ev::key(Key::W, M), &mut f);
    assert!(w.borrow().key_w, "WASD дошли до мира");
    rig.frame(ev::key(Key::Tab, M), &mut f);
    assert!(!seen.borrow().focused, "Tab хаб не фокусирует");
}

// ---------------------------------------------------------------------------
// Правки по ревью задач 10–11.

/// Нажатие, которое панель поглотила (угол квадрата узла вне круга, промах у
/// края), popup не закрывает; нажатие, ушедшее миру, закрывает.
#[test]
fn popup_swallowed_press_does_not_close_world_press_does() {
    let rig = rig();
    let p = Pop::new();
    let mut f = p.frame(|o| o);
    open_settled(&rig, &p, &mut f);
    let corner = node(0) + vec2(23.0, -23.0); // в квадрате узла, вне круга
    rig.frame(ev::click(corner, M), &mut f);
    assert_eq!(closed(&p.seen.borrow().events), 0, "угол квадрата узла");
    assert!(!p.world.borrow().clicked, "поглощено панелью");
    assert!(actions(&p.seen.borrow().events).is_empty());
    // Промах в 3 pt от квадрата узла над холстом `click_and_drag` egui отдаёт
    // холсту (замер спайка): он ушёл миру — и popup закрывается.
    rig.frame(ev::click(node(1) + vec2(28.0, 0.0), M), &mut f);
    assert_eq!(
        closed(&p.seen.borrow().events),
        usize::from(p.world.borrow().clicked),
        "закрыт тогда и только тогда, когда нажатие досталось миру"
    );
    p.seen.borrow_mut().events.clear();
    p.open.set(true);
    run_until_idle(&rig, &mut f);
    p.world.borrow_mut().clicked = false;

    rig.frame(ev::click(AWAY, M), &mut f);
    assert_eq!(closed(&p.seen.borrow().events), 1, "нажатие миру закрывает");
    assert!(p.world.borrow().clicked, "и достаётся миру");
}

#[test]
fn popup_hub_is_named_close_without_expanded() {
    let rig = rig().with_accesskit();
    let p = Pop::new();
    let mut f = p.frame(|o| o);
    p.open.set(true);
    rig.settle(3, &mut f);
    let out = rig.frame(vec![], &mut f);
    let update = out.accesskit_update().expect("AccessKit включён");
    let hub: Vec<_> = update
        .nodes
        .iter()
        .filter(|(_, n)| n.label() == Some("Закрыть"))
        .collect();
    assert_eq!(hub.len(), 1, "хаб popup — «Закрыть»");
    assert_eq!(hub[0].1.is_expanded(), None, "без expanded");
    assert!(
        !update
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Свернуть"))
    );
}

#[test]
fn disabled_panel_hub_is_not_a_tab_stop_and_keys_pass_through() {
    let rig = Rig::new([800.0, 600.0])
        .sync_modifiers(egui_test_rig::ModifierSync::FromKeys)
        .warmed_up();
    let st = RefCell::new(RadialState::default());
    let focused = Cell::new(false);
    let request = Cell::new(true);
    let (esc, right) = (Cell::new(false), Cell::new(false));
    let mut f = |ui: &mut Ui| {
        let out = Orbit::new("off")
            .style(style(FILL_A))
            .size(Size::Fixed(480.0))
            .enabled(false)
            .request_focus(request.take())
            .show_in(
                ui,
                Rect::from_center_size(C, Vec2::splat(480.0)),
                &radial(0),
                &mut st.borrow_mut(),
            );
        focused.set(out.focused);
        esc.set(esc.get() | ui.input(|i| i.key_pressed(Key::Escape)));
        right.set(right.get() | ui.input(|i| i.key_pressed(Key::ArrowRight)));
    };
    rig.settle(3, &mut f);
    assert!(!focused.get(), "выключенная панель фокус не берёт");
    assert!(!rig.ctx().egui_wants_keyboard_input());
    rig.frame(ev::key(Key::Tab, M), &mut f);
    rig.settle(2, &mut f);
    assert!(!focused.get(), "и не остановка Tab");
    assert!(!rig.ctx().egui_wants_keyboard_input());
    rig.frame(ev::key(Key::Escape, M), &mut f);
    rig.frame(ev::key(Key::ArrowRight, M), &mut f);
    assert!(esc.get() && right.get(), "Esc и стрелки дошли до мира");
}

#[test]
fn popup_open_resets_chips_and_roving() {
    let rig = rig();
    let p = Pop::new();
    let mut f = p.frame(|o| o);
    open_settled(&rig, &p, &mut f);
    rig.frame(ev::click(node(2), M), &mut f);
    assert!(p.state.borrow().open.is_some(), "чипы раскрыты");
    // Roving уводим на узел, затем закрываем хабом.
    rig.frame(ev::key(Key::ArrowRight, M), &mut f);
    rig.frame(ev::click(C, M), &mut f);
    assert!(!p.open.get());
    run_until_idle(&rig, &mut f);

    p.open.set(true);
    rig.frame(vec![], &mut f);
    assert_eq!(p.state.borrow().open, None, "открытие — чипы закрыты");
    run_until_idle(&rig, &mut f);
    p.seen.borrow_mut().events.clear();
    // Enter на хабе в фокусе: roving — хаб, значит это нажатие хаба (закрыть).
    rig.frame(ev::key(Key::Enter, M), &mut f);
    let seen = p.seen.borrow();
    assert!(actions(&seen.events).is_empty(), "{:?}", seen.events);
    assert_eq!(closed(&seen.events), 1, "roving сброшен на хаб");
}

#[test]
fn idle_layer_state_stays_inside_panel() {
    let rig = rig();
    let (w, st, seen) = (
        RefCell::default(),
        RefCell::<RadialState>::default(),
        RefCell::default(),
    );
    let mut f = scene(&w, &st, &seen, |o| o.order(egui::Order::Middle));
    rig.settle(3, &mut f);
    rig.frame(vec![Event::PointerMoved(EMPTY)], &mut f);
    let used = rig.ctx().globally_used_rect();
    assert!(
        screen().contains_rect(used),
        "заглушка не за экраном: {used:?}"
    );
    assert!(!rig.ctx().is_pointer_over_egui(), "пустое место — миру");
    rig.frame(ev::click(EMPTY, M), &mut f);
    assert!(w.borrow().clicked);
    rig.frame(vec![Event::PointerMoved(node(0))], &mut f);
    assert!(rig.ctx().is_pointer_over_egui(), "узел Middle-HUD");
}

#[test]
fn shortcut_in_hub_class_fires_action_without_opening_chips() {
    let rig = Rig::new([800.0, 600.0])
        .sync_modifiers(egui_test_rig::ModifierSync::FromKeys)
        .warmed_up();
    let st = RefCell::new(RadialState::default());
    let seen = RefCell::new(Seen::default());
    let ctrl_k = egui::KeyboardShortcut::new(Modifiers::CTRL, Key::K);
    let mut f = |ui: &mut Ui| {
        let r = Radial::new().node(
            Node::new("Три", 3)
                .shortcut(ctrl_k)
                .child(Child::new("Альфа", 31)),
        );
        let out = hud().size(Size::Fixed(100.0)).shortcuts(true).show_hud(
            ui.ctx(),
            hud_id(),
            &r,
            &mut st.borrow_mut(),
        );
        seen.borrow_mut().take(out);
    };
    rig.settle(2, &mut f);
    assert_eq!(seen.borrow().class, Some(Class::Hub));
    rig.frame(ev::key(Key::K, Modifiers::CTRL), &mut f);
    assert_eq!(actions(&seen.borrow().events), [3]);
    assert_eq!(st.borrow().open, None, "в классе Hub чипы не раскрываются");
}

/// Esc, снявший фокус с текстового поля мира, popup не закрывает; следующий
/// Esc (фокуса ни у кого и не было) — закрывает.
#[test]
fn escape_that_unfocuses_world_text_field_does_not_close_popup() {
    let rig = rig();
    let p = Pop::new();
    let text = RefCell::new(String::new());
    let field = Cell::new(None::<Id>);
    let mut inner = p.frame(|o| o.focus(egui_radial::Focus::Off));
    let mut f = |ui: &mut Ui| {
        let r = ui.text_edit_singleline(&mut *text.borrow_mut());
        field.set(Some(r.id));
        inner(ui);
    };
    open_settled(&rig, &p, &mut f);
    rig.ctx()
        .memory_mut(|m| m.request_focus(field.get().unwrap()));
    rig.settle(2, &mut f);
    assert!(rig.ctx().egui_wants_keyboard_input(), "поле в фокусе");

    rig.frame(ev::key(Key::Escape, M), &mut f);
    assert!(
        !rig.ctx().egui_wants_keyboard_input(),
        "Esc снял фокус с поля"
    );
    assert_eq!(closed(&p.seen.borrow().events), 0, "и popup не закрыл");
    rig.settle(2, &mut f);
    rig.frame(ev::key(Key::Escape, M), &mut f);
    assert_eq!(
        closed(&p.seen.borrow().events),
        1,
        "второй Esc закрыл popup"
    );
}

/// Путь Esc «был в фокусе, теперь ни у кого»: Esc сразу в кадре после Tab
/// (фильтр фокуса ещё не встал, egui снял фокус в `begin_pass`) всё равно
/// закрывает чипы и возвращает фокус хабу.
#[test]
fn escape_in_first_focus_frame_closes_chips_and_keeps_focus() {
    let rig = rig();
    let st = RefCell::new(RadialState::default());
    let focused = Cell::new(false);
    let mut f = |ui: &mut Ui| {
        let out = Orbit::new("tab")
            .style(style(FILL_A))
            .size(Size::Fixed(480.0))
            .show_in(
                ui,
                Rect::from_center_size(C, Vec2::splat(480.0)),
                &radial(0),
                &mut st.borrow_mut(),
            );
        focused.set(out.focused);
    };
    rig.settle(2, &mut f);
    rig.frame(ev::click(node(2), M), &mut f);
    rig.settle(2, &mut f);
    assert!(st.borrow().open.is_some(), "чипы раскрыты");
    rig.frame(ev::key(Key::Tab, M), &mut f);
    assert!(focused.get(), "хаб получил фокус по Tab");
    rig.frame(ev::key(Key::Escape, M), &mut f);
    assert_eq!(st.borrow().open, None, "Esc закрыл чипы");
    rig.settle(1, &mut f);
    assert!(focused.get(), "фокус вернулся хабу");
}

// ---------------------------------------------------------------------------
// A8: HUD под `TSTransform` слоя — явные системы координат.
//
// Экран 800 × 600, HUD 480 pt с центром (400, 300) в координатах слоя;
// преобразование слоя `T(p) = s·p + t` (масштаб вокруг центра и сдвиг).
// Оракул — экранные точки, посчитанные независимо: `T(локальная)`.
// Матрица: плотность пикселей 1 / 1,25 / 1,5 / 2 × масштаб 0,5 / 1 / 1,25 /
// 1,5 / 2, сдвиг (37, −21).

const A8_PPP: [f32; 4] = [1.0, 1.25, 1.5, 2.0];
const A8_SCALE: [f32; 5] = [0.5, 1.0, 1.25, 1.5, 2.0];

fn a8_t(s: f32, shift: Vec2) -> egui::emath::TSTransform {
    egui::emath::TSTransform::new(C.to_vec2() * (1.0 - s) + shift, s)
}

fn a8_hud_layer(id: Id) -> LayerId {
    LayerId::new(egui::Order::Foreground, id)
}

/// Стенд с плотностью `ppp` (родная плотность окна) и своими часами.
struct A8Rig {
    rig: Rig,
    ppp: f32,
    time: Cell<f64>,
}

impl A8Rig {
    fn new(ppp: f32) -> Self {
        Self {
            rig: rig(),
            ppp,
            time: Cell::new(0.0),
        }
    }

    fn frame(&self, events: Vec<Event>, f: impl FnMut(&mut Ui)) -> FrameOutput {
        self.time.set(self.time.get() + 1.0 / 60.0);
        let mut input = self.rig.input_at(Some(self.time.get()), events);
        if let Some(v) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
            v.native_pixels_per_point = Some(self.ppp);
        }
        self.rig.run(input, f)
    }
}

/// HUD-сцена A8: мир-холст, HUD `movable` под преобразованием `t`.
struct A8Hud<'a> {
    radial: Radial<'a, u32>,
    size: f32,
    anchor: Pos2,
    t: Cell<egui::emath::TSTransform>,
    state: RefCell<RadialState>,
    events: RefCell<Vec<RadialEvent<u32>>>,
    out: RefCell<Option<RadialOutput<u32>>>,
    world: Cell<bool>,
}

impl<'a> A8Hud<'a> {
    fn new(radial: Radial<'a, u32>, size: f32, anchor: Pos2, t: egui::emath::TSTransform) -> Self {
        Self {
            radial,
            size,
            anchor,
            t: Cell::new(t),
            state: RefCell::default(),
            events: RefCell::default(),
            out: RefCell::default(),
            world: Cell::new(false),
        }
    }

    fn draw(&self, ui: &mut Ui) {
        let w = ui.interact(
            ui.max_rect(),
            Id::unique("a8-world"),
            Sense::click_and_drag(),
        );
        self.world.set(self.world.get() | w.clicked());
        let ctx = ui.ctx().clone();
        let id = Id::unique("a8-hud");
        ctx.set_transform_layer(a8_hud_layer(id), self.t.get());
        let mut st = style(FILL_A);
        st.node_bg_hover = FILL_POP;
        let out = Orbit::new("a8")
            .style(st)
            .size(Size::Fixed(self.size))
            .anchor(self.anchor)
            .movable(true)
            .selection(Selection::Momentary)
            .show_hud(&ctx, id, &self.radial, &mut self.state.borrow_mut());
        self.events.borrow_mut().extend(out.events.iter().cloned());
        *self.out.borrow_mut() = Some(out);
    }

    fn take(&self) -> Vec<RadialEvent<u32>> {
        std::mem::take(&mut self.events.borrow_mut())
    }

    /// Центр квадрата панели (координаты слоя).
    fn center(&self) -> Pos2 {
        self.out.borrow().as_ref().expect("кадр").used_rect.center()
    }
}

/// Клик по узлу и перенос хаба под преобразованием слоя: точка захвата
/// остаётся под указателем (`grab_l = T⁻¹·p_нажатия − c`, `c = T⁻¹·p − grab_l`
/// на каждом кадре), без двойного обращения `interact_pointer_pos`; смена
/// преобразования посреди тяги — по новому `T`; `Moved` — в координатах
/// рамки.
#[test]
fn a8_hud_click_and_drag_follow_layer_transform_matrix() {
    for ppp in A8_PPP {
        for s in A8_SCALE {
            let t = a8_t(s, vec2(37.0, -21.0));
            let h = A8Hud::new(radial(0), 480.0, C, t);
            let r = A8Rig::new(ppp);
            for _ in 0..3 {
                let _ = r.frame(vec![], |ui| h.draw(ui));
            }
            let ctx = format!("ppp {ppp}, масштаб {s}");
            // Клик по узлу «Два» (справа) — по его экранной точке.
            let p = t * node(1);
            let _ = r.frame(vec![Event::PointerMoved(p)], |ui| h.draw(ui));
            let _ = r.frame(ev::click(p, M), |ui| h.draw(ui));
            assert_eq!(actions(&h.take()), [2], "{ctx}: клик по узлу");
            // Тяга хаба: захват в (10, 5) от центра в координатах слоя.
            let grab_l = vec2(10.0, 5.0);
            let p0 = t * (C + grab_l);
            let _ = r.frame(vec![Event::PointerMoved(p0)], |ui| h.draw(ui));
            let _ = r.frame(ev::press(p0, M), |ui| h.draw(ui));
            let mut p = p0;
            for k in 1..=4 {
                p = p0 + vec2(8.0, 5.0) * k as f32;
                let _ = r.frame(vec![Event::PointerMoved(p)], |ui| h.draw(ui));
                let want = t.inverse() * p - grab_l;
                assert!(
                    h.center().distance(want) < 1e-2,
                    "{ctx}, шаг {k}: центр {:?}, ждали {want:?}",
                    h.center()
                );
            }
            // Смена преобразования посреди тяги: центр — по новому `T`.
            let t2 = a8_t(s * 1.2, vec2(-15.0, 9.0));
            h.t.set(t2);
            p += vec2(6.0, 4.0);
            let _ = r.frame(vec![Event::PointerMoved(p)], |ui| h.draw(ui));
            let _ = r.frame(vec![], |ui| h.draw(ui));
            let want = t2.inverse() * p - grab_l;
            assert!(
                h.center().distance(want) < 1e-2,
                "{ctx}: после смены T центр {:?}, ждали {want:?}",
                h.center()
            );
            let _ = r.frame(ev::release(p, M), |ui| h.draw(ui));
            let moved: Vec<Pos2> = h
                .take()
                .iter()
                .filter_map(|e| match e {
                    RadialEvent::Moved(m) => Some(*m),
                    _ => None,
                })
                .collect();
            assert_eq!(moved.len(), 1, "{ctx}: один Moved");
            assert!(moved[0].distance(want) < 1e-2, "{ctx}: Moved {moved:?}");
            assert!(!h.world.get(), "{ctx}: миру ни клика, ни тяги");
        }
    }
}

/// Узел-список класса `Tiny` (три ребёнка) и пустой узел.
fn a8_tiny() -> Radial<'static, u32> {
    Radial::new()
        .node(
            Node::container("Список")
                .id("a8-list")
                .child(Child::new("Раз", 10))
                .child(Child::new("Два", 11))
                .child(Child::new("Три", 12)),
        )
        .node(Node::new("Пусто", 1))
}

/// Экранный прямоугольник текста `s` кадра.
fn a8_text(out: &FrameOutput, s: &str) -> Option<Rect> {
    out.flat().into_iter().find_map(|sh| match sh {
        Shape::Text(t) if t.galley.text() == s => Some(t.visual_bounding_rect()),
        _ => None,
    })
}

/// Список детей класса `Tiny` под преобразованным HUD — экранное меню
/// неизменного кегля у преобразованного узла: строки одной высоты при любом
/// масштабе, меню рядом с узлом на экране и целиком на экране (узел у края —
/// меню по другую сторону или прижато), клик и наведение строки — по её
/// экранной точке.
#[test]
fn a8_tiny_list_is_screen_menu_at_transformed_anchor() {
    for ppp in [1.0, 1.5] {
        // Высота строки — общая для всех масштабов при этой плотности.
        let mut row_h = None;
        for s in A8_SCALE {
            // Якорь — точка экрана (центр и у правого края) в координатах слоя.
            for at in [C, pos2(700.0, 300.0)] {
                let t = a8_t(s, vec2(37.0, -21.0));
                let anchor = t.inverse() * at;
                let h = A8Hud::new(a8_tiny(), 180.0, anchor, t);
                let r = A8Rig::new(ppp);
                let mut out = r.frame(vec![], |ui| h.draw(ui));
                for _ in 0..3 {
                    out = r.frame(vec![], |ui| h.draw(ui));
                }
                let ctx = format!("ppp {ppp}, масштаб {s}, якорь {anchor:?}");
                assert_eq!(h.out.borrow().as_ref().map(|o| o.class), Some(Class::Tiny));
                // Узел «Список» — первый круг узла на экране (не в центре хаба).
                let hub = t * h.center();
                let node = out
                    .flat()
                    .into_iter()
                    .filter_map(|sh| match sh {
                        Shape::Circle(c) if c.center.distance(hub) > 5.0 && c.fill.a() > 0 => {
                            Some(c)
                        }
                        _ => None,
                    })
                    .min_by(|a, b| a.center.y.total_cmp(&b.center.y))
                    .expect("узел");
                let _ = r.frame(vec![Event::PointerMoved(node.center)], |ui| h.draw(ui));
                let _ = r.frame(ev::click(node.center, M), |ui| h.draw(ui));
                for _ in 0..40 {
                    out = r.frame(vec![], |ui| h.draw(ui));
                }
                assert_eq!(
                    h.state.borrow().open,
                    Some(egui_radial::RadialId::new("a8-list").value()),
                    "{ctx}: список открыт"
                );
                let row = a8_text(&out, "Два").expect("строка «Два»");
                // Кегль меню не зависит от масштаба слоя.
                let hgt = *row_h.get_or_insert(row.height());
                assert!(
                    (row.height() - hgt).abs() < 0.6,
                    "{ctx}: высота строки {}",
                    row.height()
                );
                // Меню на экране и рядом с узлом (по вертикали — в его полосе
                // с запасом строк, по горизонтали — не дальше квадрата).
                let shown = screen().shrink(1.0);
                assert!(shown.contains_rect(row), "{ctx}: строка на экране {row:?}");
                let node_scr = Rect::from_center_size(node.center, Vec2::splat(2.0 * node.radius));
                // Меню — за краем экранного квадрата панели (полуширина 90·s),
                // строка — не дальше ширины меню (~200 pt) за ним.
                let near = (row.center().y - node_scr.center().y).abs() < 80.0
                    && (row.center().x - node_scr.center().x).abs() < 90.0 * s + 240.0;
                assert!(near, "{ctx}: строка {row:?} у узла {node_scr:?}");
                // Наведение — строка под указателем подсвечена.
                let _ = r.frame(vec![Event::PointerMoved(row.center())], |ui| h.draw(ui));
                let out = r.frame(vec![], |ui| h.draw(ui));
                assert!(
                    out.rects_with_fill(FILL_POP)
                        .iter()
                        .any(|rr| rr.rect.contains(row.center())),
                    "{ctx}: наведённая строка подсвечена"
                );
                // Клик по строке — действие ребёнка.
                h.take();
                let _ = r.frame(ev::click(row.center(), M), |ui| h.draw(ui));
                assert_eq!(actions(&h.take()), [11], "{ctx}: клик по строке");
            }
        }
    }
}

/// Недопустимое преобразование слоя (нулевой, отрицательный или не
/// конечный масштаб, бесконечный сдвиг по любой оси) — безопасный отказ:
/// ни паники, ни действий, `RadialOutput::bad_transform`; допустимое снова
/// — ввод вернулся. Сдвиг NaN сюда не доходит: `set_transform_layer` egui
/// 0.37 в отладочной сборке сам паникует на сравнении NaN-вектора (проверка
/// обеих осей — модульный тест `valid_transform_checks_both_axes`).
#[test]
fn a8_invalid_layer_transform_refuses_input_safely() {
    use egui::emath::TSTransform;
    let bad = [
        TSTransform::new(vec2(0.0, 0.0), 0.0),
        TSTransform::new(vec2(0.0, 0.0), -1.0),
        TSTransform::new(vec2(0.0, 0.0), f32::NAN),
        TSTransform::new(vec2(0.0, 0.0), f32::INFINITY),
        TSTransform::new(vec2(f32::INFINITY, 0.0), 1.0),
        TSTransform::new(vec2(0.0, f32::INFINITY), 1.0),
        TSTransform::new(vec2(0.0, f32::NEG_INFINITY), 1.0),
    ];
    for t in bad {
        let h = A8Hud::new(radial(0), 480.0, C, TSTransform::IDENTITY);
        let r = A8Rig::new(1.0);
        for _ in 0..2 {
            let _ = r.frame(vec![], |ui| h.draw(ui));
        }
        h.t.set(t);
        for p in [node(1), C] {
            let _ = r.frame(vec![Event::PointerMoved(p)], |ui| h.draw(ui));
            let _ = r.frame(ev::click(p, M), |ui| h.draw(ui));
        }
        let _ = r.frame(ev::press(C, M), |ui| h.draw(ui));
        let _ = r.frame(vec![Event::PointerMoved(C + vec2(40.0, 0.0))], |ui| {
            h.draw(ui)
        });
        let _ = r.frame(ev::release(C + vec2(40.0, 0.0), M), |ui| h.draw(ui));
        let evs = h.take();
        assert!(
            !evs.iter().any(|e| matches!(
                e,
                RadialEvent::Action(_) | RadialEvent::Collapsed(_) | RadialEvent::Moved(_)
            )),
            "{t:?}: {evs:?}"
        );
        assert!(
            h.out.borrow().as_ref().expect("кадр").bad_transform,
            "{t:?}"
        );
        h.t.set(TSTransform::IDENTITY);
        let _ = r.frame(vec![Event::PointerMoved(node(1))], |ui| h.draw(ui));
        let _ = r.frame(ev::click(node(1), M), |ui| h.draw(ui));
        assert_eq!(actions(&h.take()), [2], "{t:?}: ввод вернулся");
        assert!(!h.out.borrow().as_ref().expect("кадр").bad_transform);
    }
}

// ---------------------------------------------------------------------------
// Касание (NEXT.md, п. 2): тап по узлу popup и HUD, как шлёт `egui-winit`
// (`Event::Touch`, `PointerMoved` + нажатие; конец — отпускание и
// `PointerGone`), в разных кадрах и в одном.

#[test]
fn touch_tap_selects_node_in_popup_and_hud() {
    for same_frame in [false, true] {
        let tap = |rig: &Rig, p: Pos2, f: &mut dyn FnMut(&mut Ui)| {
            rig.frame(vec![Event::PointerMoved(p)], &mut *f);
            if same_frame {
                rig.frame(ev::tap(p, M), &mut *f);
            } else {
                rig.frame(ev::touch_start(p, M), &mut *f);
                rig.frame(ev::touch_end(p, M), &mut *f);
            }
            rig.frame(vec![], &mut *f);
        };
        // Popup.
        let rig = rig();
        let p = Pop::new();
        let mut f = p.frame(|o| o);
        open_settled(&rig, &p, &mut f);
        tap(&rig, node(1), &mut f);
        let seen = p.seen.borrow();
        assert_eq!(
            actions(&seen.events),
            [22],
            "popup, same_frame={same_frame}"
        );
        assert_eq!(closed(&seen.events), 1, "popup закрыт действием");
        drop(seen);
        // HUD.
        let rig = self::rig();
        let (w, st, seen) = (RefCell::default(), RefCell::default(), RefCell::default());
        let mut f = scene(&w, &st, &seen, |o| o);
        rig.settle(2, &mut f);
        tap(&rig, node(1), &mut f);
        assert_eq!(
            actions(&seen.borrow().events),
            [2],
            "HUD, same_frame={same_frame}: {:?}",
            seen.borrow().events
        );
    }
}

// ---------------------------------------------------------------------------
// Вкладки (`session`): одно место на роль панели — постоянный `Id`, данные
// вкладки — её `RadialState`, ключ вкладки — `session(..)`.

/// Вкладка приложения: свои `RadialState` и флаг открытия колеса.
#[derive(Clone, Debug, Default, PartialEq)]
struct Tab {
    id: u64,
    wheel_open: bool,
    wheel: RadialState,
    hud: RadialState,
}

impl Tab {
    fn new(id: u64) -> Self {
        Self {
            id,
            ..Self::default()
        }
    }
}

/// Как приложение переключает место на другую вкладку.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Switch {
    /// `session(tab.id)` (рекомендация).
    Session,
    /// Прежняя рекомендация: `Orbit::forget(hud_id)` в кадре смены.
    Forget,
}

/// Удержание у узла «Один».
const TAB_HOLD: Duration = Duration::from_millis(600);

/// Модель HUD вкладки: действия `base + 1 ..= base + 4`, у «Один» —
/// удержание, у «Три» — два ребёнка.
fn tab_radial(base: u32) -> Radial<'static, u32> {
    Radial::new()
        .node(
            Node::new("Один", base + 1)
                .id("t.one")
                .hold_to_confirm(TAB_HOLD),
        )
        .node(Node::new("Два", base + 2).id("t.two"))
        .node(
            Node::new("Три", base + 3)
                .id("t.three")
                .child(Child::new("Альфа", base + 31).id("t.alpha"))
                .child(Child::new("Бета", base + 32).id("t.beta")),
        )
        .node(Node::new("Четыре", base + 4).id("t.four"))
}

/// Модель колеса: восемь секторов `W0..W7`, у `W2` — три ребёнка `Wk*`.
fn tab_wheel_model() -> Radial<'static, u32> {
    let mut r = Radial::new();
    for i in 0..8u32 {
        let mut n = Node::new(format!("W{i}"), 1000 + i).id(("w", i));
        if i == 2 {
            for j in 0..3u32 {
                n = n.child(Child::new(format!("Wk{j}"), 1100 + j).id(("wk", j)));
            }
        }
        r.push(n);
    }
    r
}

/// Середина сектора `k` колеса с центром `C` (`k = 1`: апофемы 58 и 132).
fn wheel_sector(k: usize) -> Pos2 {
    let a = (-90.0 + 45.0 * k as f32).to_radians();
    C + 95.0 * vec2(a.cos(), a.sin())
}

/// HUD места вкладки `tab` (база действий — `100 · id`).
fn tab_hud(ctx: &egui::Context, tab: &mut Tab, session: bool) -> RadialOutput<u32> {
    let mut o = hud().movable(true);
    if session {
        o = o.session(tab.id);
    }
    let base = u32::try_from(tab.id).expect("id") * 100;
    o.show_hud(ctx, hud_id(), &tab_radial(base), &mut tab.hud)
}

/// Кадр места HUD вкладки `tab` (`switched` — первый кадр после смены).
fn tab_hud_frame(
    rig: &Rig,
    tab: &mut Tab,
    how: Switch,
    switched: bool,
    evs: Vec<Event>,
) -> (FrameOutput, RadialOutput<u32>) {
    let mut out = None;
    let fo = rig.frame(evs, |ui| {
        let ctx = ui.ctx().clone();
        if how == Switch::Forget && switched {
            Orbit::forget(&ctx, hud_id());
        }
        out = Some(tab_hud(&ctx, tab, how == Switch::Session));
    });
    (fo, out.expect("кадр"))
}

/// Кадр места колеса вкладки `tab`; по `Closed` вкладка закрывает колесо.
fn tab_wheel_frame(
    rig: &Rig,
    tab: &mut Tab,
    session: bool,
    evs: Vec<Event>,
) -> (FrameOutput, RadialOutput<u32>) {
    let mut out = None;
    let fo = rig.frame(evs, |ui| {
        let ctx = ui.ctx().clone();
        let mut w = Wheel::new("tabs.wheel");
        if session {
            w = w.session(tab.id);
        }
        let o = w.show_popup(&ctx, C, tab.wheel_open, &tab_wheel_model(), &mut tab.wheel);
        if closed(&o.events) > 0 {
            tab.wheel_open = false;
        }
        out = Some(o);
    });
    (fo, out.expect("кадр"))
}

/// В кадре нарисован хоть один сектор колеса.
fn has_w(fo: &FrameOutput) -> bool {
    fo.texts().iter().any(|t| t.starts_with('W'))
}

/// Плитки детей горячего сектора нарисованы: значков «W» больше, чем
/// секторов (у плиток подписей нет — только первая буква).
fn tiles_shown(fo: &FrameOutput) -> bool {
    fo.texts().iter().filter(|t| *t == "W").count() > 8
}

/// Кадры колеса вкладки `tab` без событий до покоя; кадр покоя.
fn wheel_calm(rig: &Rig, tab: &mut Tab) -> FrameOutput {
    for _ in 0..120 {
        let f = tab_wheel_frame(rig, tab, true, vec![]).0;
        if f.repaint_delay() == Duration::MAX {
            return f;
        }
    }
    panic!("колесо не успокоилось");
}

/// Колесо открыто во вкладке A (горячий сектор с плитками, фокус у хаба),
/// место переключилось на B, где колесо закрыто: в первом же кадре ничего
/// не рисуется, событий нет, фокус отдан, кадров не просит. Вернулись в A
/// (её флаг открытия — у приложения, `true`): колесо стоит открытым сразу,
/// без анимации и захвата фокуса, горячий сектор прошлого показа сброшен,
/// `RadialState` обеих вкладок не тронуты.
#[test]
fn session_switch_hides_other_tabs_popup_silently() {
    let rig = rig();
    let (mut a, mut b) = (Tab::new(1), Tab::new(2));
    a.wheel_open = true;
    let _ = tab_wheel_frame(&rig, &mut a, true, vec![]);
    let _ = tab_wheel_frame(
        &rig,
        &mut a,
        true,
        vec![Event::PointerMoved(wheel_sector(2))],
    );
    let fo = wheel_calm(&rig, &mut a);
    assert!(
        tiles_shown(&fo),
        "в A горячий сектор с плитками: {:?}",
        fo.texts()
    );
    assert!(
        rig.ctx().memory(|m| m.focused()).is_some(),
        "фокус у колеса A"
    );
    let (saved_a, saved_b) = (a.clone(), b.clone());

    let (fo, out) = tab_wheel_frame(&rig, &mut b, true, vec![]);
    assert!(out.events.is_empty(), "без событий: {:?}", out.events);
    assert!(!has_w(&fo), "колесо A в B не рисуется: {:?}", fo.texts());
    assert_eq!(
        fo.repaint_delay(),
        Duration::MAX,
        "кадр смены не просит кадров"
    );
    assert_eq!(rig.ctx().memory(|m| m.focused()), None, "фокус отдан");
    assert_eq!(b, saved_b);
    let (fo, _) = tab_wheel_frame(&rig, &mut b, true, vec![]);
    assert!(!has_w(&fo) && fo.repaint_delay() == Duration::MAX);

    let (fo, out) = tab_wheel_frame(&rig, &mut a, true, vec![]);
    assert!(out.events.is_empty(), "{:?}", out.events);
    assert!(fo.has_text("W0"), "открытое колесо A — сразу");
    // «W2» в центре — имя горячего сектора: остаётся только подпись сектора.
    let w2 = fo.texts().iter().filter(|t| *t == "W2").count();
    assert!(
        !tiles_shown(&fo) && w2 == 1,
        "горячий сектор прошлого показа сброшен: {:?}",
        fo.texts()
    );
    assert!(!out.focused && rig.ctx().memory(|m| m.focused()).is_none());
    assert_eq!(fo.repaint_delay(), Duration::MAX, "без анимации открытия");
    assert_eq!(a, saved_a, "RadialState A цел");
    // Неподвижный указатель (он так и стоит над сектором 2) горячего не
    // выбирает и кадров не просит — сектор раскрывается, только когда
    // указатель сдвинется.
    assert!(!tiles_shown(&wheel_calm(&rig, &mut a)));
    let _ = tab_wheel_frame(
        &rig,
        &mut a,
        true,
        vec![Event::PointerMoved(wheel_sector(2) + vec2(4.0, 4.0))],
    );
    assert!(tiles_shown(&wheel_calm(&rig, &mut a)));
}

/// Контроль (поведение без `session`): тот же `Id` без ключа — закрытие
/// колеса A доигрывается в B (кадры с секторами A) и просит кадры.
#[test]
fn without_session_popup_of_previous_tab_bleeds() {
    let rig = rig();
    let (mut a, mut b) = (Tab::new(1), Tab::new(2));
    a.wheel_open = true;
    for _ in 0..60 {
        let _ = tab_wheel_frame(&rig, &mut a, false, vec![]);
    }
    let (fo, _) = tab_wheel_frame(&rig, &mut b, false, vec![]);
    assert!(has_w(&fo), "колесо A закрывается в B");
    assert!(fo.repaint_delay() < Duration::MAX);
}

/// Нажатие на узел в A, смена вкладки, отпускание там же в B: действия нет
/// ни у B, ни у A (и с прежней рекомендацией — `Orbit::forget` при смене:
/// у свежего экземпляра нет снимка целей для клика).
#[test]
fn session_switch_mid_press_does_not_click_in_new_tab() {
    for how in [Switch::Session, Switch::Forget] {
        let rig = rig();
        let (mut a, mut b) = (Tab::new(1), Tab::new(2));
        for _ in 0..3 {
            let _ = tab_hud_frame(&rig, &mut a, how, false, vec![]);
        }
        let p = node(1);
        let _ = tab_hud_frame(&rig, &mut a, how, false, vec![Event::PointerMoved(p)]);
        let (_, o) = tab_hud_frame(&rig, &mut a, how, false, ev::press(p, M));
        assert!(o.events.is_empty());
        let mut events = Vec::new();
        let (_, o) = tab_hud_frame(&rig, &mut b, how, true, vec![]);
        events.extend(o.events);
        let (_, o) = tab_hud_frame(&rig, &mut b, how, false, ev::release(p, M));
        events.extend(o.events);
        for _ in 0..3 {
            events.extend(tab_hud_frame(&rig, &mut b, how, false, vec![]).1.events);
        }
        assert!(events.is_empty(), "{how:?}: без клика в B: {events:?}");
        if how == Switch::Session {
            // Следующий клик в B — обычный.
            let (_, o) = tab_hud_frame(&rig, &mut b, how, false, ev::click(p, M));
            let o2 = tab_hud_frame(&rig, &mut b, how, false, vec![]).1;
            let all: Vec<_> = o.events.into_iter().chain(o2.events).collect();
            assert_eq!(actions(&all), [202], "{all:?}");
        }
    }
}

/// Удержание в A, смена вкладки с зажатой кнопкой: ни хода, ни отмены, ни
/// действия — ни в B (дольше срока удержания), ни после отпускания, ни в A
/// по возвращении. Потом — простой.
#[test]
fn session_switch_mid_hold_is_silent() {
    let rig = rig();
    let (mut a, mut b) = (Tab::new(1), Tab::new(2));
    let s = Switch::Session;
    let p = node(0);
    for _ in 0..3 {
        let _ = tab_hud_frame(&rig, &mut a, s, false, vec![]);
    }
    let _ = tab_hud_frame(&rig, &mut a, s, false, vec![Event::PointerMoved(p)]);
    let _ = tab_hud_frame(&rig, &mut a, s, false, ev::press(p, M));
    let mut a_events = Vec::new();
    for _ in 0..5 {
        a_events.extend(tab_hud_frame(&rig, &mut a, s, false, vec![]).1.events);
    }
    assert!(
        a_events
            .iter()
            .any(|e| matches!(e, RadialEvent::HoldProgress { .. })),
        "удержание в A идёт: {a_events:?}"
    );
    let mut events = Vec::new();
    for _ in 0..60 {
        events.extend(tab_hud_frame(&rig, &mut b, s, false, vec![]).1.events);
    }
    events.extend(
        tab_hud_frame(&rig, &mut b, s, false, ev::release(p, M))
            .1
            .events,
    );
    for _ in 0..3 {
        events.extend(tab_hud_frame(&rig, &mut a, s, false, vec![]).1.events);
    }
    assert!(events.is_empty(), "{events:?}");
    let calm = (0..10).any(|_| {
        tab_hud_frame(&rig, &mut a, s, false, vec![])
            .0
            .repaint_delay()
            == Duration::MAX
    });
    assert!(calm, "простой");
}

/// Тяга хаба HUD в A, смена вкладки посреди тяги: B не двигается и не
/// получает `Moved`, положение A — то, что записала тяга до смены.
#[test]
fn session_switch_mid_drag_does_not_move_new_tab() {
    let rig = rig();
    let (mut a, mut b) = (Tab::new(1), Tab::new(2));
    let s = Switch::Session;
    for _ in 0..3 {
        let _ = tab_hud_frame(&rig, &mut a, s, false, vec![]);
    }
    let _ = tab_hud_frame(&rig, &mut a, s, false, vec![Event::PointerMoved(C)]);
    let _ = tab_hud_frame(&rig, &mut a, s, false, ev::press(C, M));
    for i in 1..=6 {
        let at = C + vec2(10.0 * i as f32, 0.0);
        let _ = tab_hud_frame(&rig, &mut a, s, false, vec![Event::PointerMoved(at)]);
    }
    let moved_a = a.hud.placement;
    assert!(moved_a.is_some(), "A двигалась");
    let mut events = Vec::new();
    for i in 7..=12 {
        let at = C + vec2(10.0 * i as f32, 0.0);
        let (_, o) = tab_hud_frame(&rig, &mut b, s, false, vec![Event::PointerMoved(at)]);
        events.extend(o.events);
    }
    let (_, o) = tab_hud_frame(&rig, &mut b, s, false, ev::release(C + vec2(120.0, 0.0), M));
    events.extend(o.events);
    assert!(events.is_empty(), "{events:?}");
    assert_eq!(b.hud.placement, None, "B на месте");
    assert_eq!(a.hud.placement, moved_a);
    assert!(rig.ctx().dragged_id().is_none(), "тяга egui снята");
}

/// Фокус у панели вкладки A (popup с захватом и встроенная по
/// `request_focus`): смена ключа отдаёт фокус в том же кадре; B его не
/// получает и не закрывается.
#[test]
fn session_switch_releases_focus_held_by_previous_tab() {
    // Popup: у обеих вкладок колесо открыто.
    let rig = rig();
    let (mut a, mut b) = (Tab::new(1), Tab::new(2));
    a.wheel_open = true;
    b.wheel_open = true;
    for _ in 0..3 {
        let (_, o) = tab_wheel_frame(&rig, &mut a, true, vec![]);
        assert!(o.events.is_empty());
    }
    assert!(rig.ctx().memory(|m| m.focused()).is_some());
    let (fo, o) = tab_wheel_frame(&rig, &mut b, true, vec![]);
    assert!(o.events.is_empty() && !o.focused);
    assert!(has_w(&fo));
    assert_eq!(rig.ctx().memory(|m| m.focused()), None);
    assert!(b.wheel_open, "B не закрыта");
    // Esc без фокуса у кого-либо по-прежнему закрывает popup B (его правило).
    let (_, o) = tab_wheel_frame(&rig, &mut b, true, ev::key(Key::Escape, M));
    assert_eq!(closed(&o.events), 1);

    // Контроль — прежняя рекомендация (`forget` при смене, `Id` виджетов
    // те же): фокус, захваченный колесом A, достаётся колесу B.
    let rig = self::rig();
    let (mut a, mut b) = (Tab::new(1), Tab::new(2));
    a.wheel_open = true;
    b.wheel_open = true;
    let mut inst = Id::NULL;
    for _ in 0..3 {
        inst = tab_wheel_frame(&rig, &mut a, false, vec![]).1.instance;
    }
    Wheel::forget(rig.ctx(), inst);
    let (_, o) = tab_wheel_frame(&rig, &mut b, false, vec![]);
    assert!(o.focused, "контроль: фокус A у B");

    // Встроенная панель, `Focus::Tab` по умолчанию.
    let rig = self::rig();
    let f = |rig: &Rig, tab: u64, request: bool| {
        let mut focused = false;
        let _ = rig.frame(vec![], |ui| {
            let o = Orbit::new("inline")
                .size(Size::Fixed(240.0))
                .session(tab)
                .request_focus(request)
                .show_in(
                    ui,
                    Rect::from_center_size(C, Vec2::splat(240.0)),
                    &radial(0),
                    &mut RadialState::default(),
                );
            focused = o.focused;
        });
        focused
    };
    let _ = f(&rig, 1, true);
    assert!(f(&rig, 1, false), "A в фокусе");
    assert!(!f(&rig, 2, false), "B без фокуса");
    assert_eq!(rig.ctx().memory(|m| m.focused()), None);
}

/// Нажатие и отпускание в самом кадре смены: egui решает попадание по
/// виджетам прошлого кадра (они — вкладки A), так что клик не достаётся
/// никому — ни A, ни B; следующий клик — B.
#[test]
fn session_switch_same_frame_click_goes_nowhere_then_works() {
    let rig = rig();
    let (mut a, mut b) = (Tab::new(1), Tab::new(2));
    let s = Switch::Session;
    let p = node(1);
    let _ = tab_hud_frame(&rig, &mut a, s, false, vec![Event::PointerMoved(p)]);
    let _ = tab_hud_frame(&rig, &mut a, s, false, vec![]);
    let mut events = tab_hud_frame(&rig, &mut b, s, true, ev::click(p, M))
        .1
        .events;
    events.extend(tab_hud_frame(&rig, &mut b, s, false, vec![]).1.events);
    assert!(events.is_empty(), "{events:?}");
    let mut events = tab_hud_frame(&rig, &mut b, s, false, ev::click(p, M))
        .1
        .events;
    events.extend(tab_hud_frame(&rig, &mut b, s, false, vec![]).1.events);
    assert_eq!(actions(&events), [202], "{events:?}");
}

/// Вкладка с раскрытыми чипами (`RadialState::open`) после смены ключа —
/// сразу в покое: кадр смены рисует чипы и кадров не просит. Первый показ
/// (свежий экземпляр) — как раньше: чипы вылетают.
#[test]
fn session_switch_shows_resting_pose_first_show_still_animates() {
    let rig = rig();
    let (mut a, mut b) = (Tab::new(1), Tab::new(2));
    let s = Switch::Session;
    // B: раскрыть «Три» кликом, дождаться покоя.
    let _ = tab_hud_frame(&rig, &mut b, s, false, vec![]);
    let _ = tab_hud_frame(&rig, &mut b, s, false, ev::click(node(2), M));
    let _ = run_until_idle(&rig, |ui| {
        let _ = tab_hud(&ui.ctx().clone(), &mut b, true);
    });
    assert!(b.hud.open.is_some(), "чипы B раскрыты");
    // A, затем обратно в B.
    let _ = run_until_idle(&rig, |ui| {
        let _ = tab_hud(&ui.ctx().clone(), &mut a, true);
    });
    let (fo, o) = tab_hud_frame(&rig, &mut b, s, false, vec![]);
    assert!(o.events.is_empty());
    assert!(fo.has_text("Альфа"), "чипы B — сразу");
    assert_eq!(fo.repaint_delay(), Duration::MAX, "без вылета чипов");

    // Первый показ на свежем контексте с тем же состоянием: чипы вылетают.
    let fresh = self::rig();
    let mut b2 = b.clone();
    let first = fresh.frame(vec![], |ui| {
        let _ = tab_hud(&ui.ctx().clone(), &mut b2, true);
    });
    assert!(
        first.repaint_delay() < Duration::MAX,
        "первый показ — как раньше"
    );
}

/// 300 смен вкладки в одном месте (HUD и колесо): записей крейта и слоёв
/// egui не прибавляется (`egui_radial::stats`).
#[test]
fn session_switches_add_no_layers_or_instances() {
    let rig = rig();
    let mut tabs: Vec<Tab> = (1..=30).map(Tab::new).collect();
    for t in tabs.iter_mut().step_by(3) {
        t.wheel_open = true;
    }
    let mut after_first = None;
    for i in 0..300 {
        let t = &mut tabs[(i * 7) % 30];
        let (_, h) = tab_hud_frame(&rig, t, Switch::Session, false, vec![]);
        assert!(h.events.is_empty());
        let (_, w) = tab_wheel_frame(&rig, t, true, vec![]);
        assert!(w.events.is_empty());
        let s = egui_radial::stats(rig.ctx());
        if i == 30 {
            after_first = Some(s);
        }
        if let Some(f) = after_first {
            assert_eq!(s.egui_layers, f.egui_layers, "слоёв не прибавляется");
        }
        assert!(s.instances <= 2 && s.huds <= 1 && s.popups <= 1, "{s:?}");
    }
}
