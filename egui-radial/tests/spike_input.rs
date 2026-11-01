//! Спайк этапа 0: допущения §7.9 спецификации egui-radial на настоящем
//! egui 0.37, без виджета — голый egui-код. Каждый тест утверждает
//! **наблюдаемое** поведение и остаётся стражем регрессии: если egui
//! изменит хит-тест, слои или фокус, тест упадёт раньше виджета.
//! Итоги и разбор механизмов — `docs/RADIAL-SPIKE.md`.
//!
//! Сцена: экран 400 × 400, квадрат панели 100..300, четыре узла 40 × 40 по
//! сторонам света вокруг центра (200, 200); центр — пустое место панели.

use std::cell::{Cell, RefCell};

use egui::accesskit::{self, Action, NodeId, Role};
use egui::{
    Align2, Area, AreaState, Color32, Context, Event, EventFilter, Id, Key, LayerId, Modifiers,
    Order, PointerButton, Pos2, Rect, ScrollArea, Sense, Shape, TouchDeviceId, TouchId, TouchPhase,
    Ui, UiBuilder, Vec2, WidgetInfo,
};
use egui_test_rig::{FrameOutput, Rig, ev};

const M: Modifiers = Modifiers::NONE;
/// Пустое место в квадрате панели (узлов под ним нет).
const EMPTY: Pos2 = Pos2::new(200.0, 200.0);
const SQUARE: Rect = Rect {
    min: Pos2::new(100.0, 100.0),
    max: Pos2::new(300.0, 300.0),
};
const NODES: [Pos2; 4] = [
    Pos2::new(200.0, 130.0),
    Pos2::new(270.0, 200.0),
    Pos2::new(200.0, 270.0),
    Pos2::new(130.0, 200.0),
];
const NODE_SIZE: f32 = 40.0;
const HUD_FILL: Color32 = Color32::from_rgb(11, 12, 13);
const POPUP_FILL: Color32 = Color32::from_rgb(21, 22, 23);
const HUD_B_FILL: Color32 = Color32::from_rgb(31, 32, 33);

fn rig() -> Rig {
    Rig::new([400.0, 400.0]).warmed_up()
}

fn hud_layer() -> LayerId {
    LayerId::new(Order::Foreground, Id::unique("spike_hud"))
}

fn node_rect(i: usize) -> Rect {
    Rect::from_center_size(NODES[i], Vec2::splat(NODE_SIZE))
}

fn node_id(i: usize) -> Id {
    Id::unique(("spike_node", i))
}

/// Точный оракул формы: круг, вписанный в прямоугольник узла.
fn resolve(p: Pos2) -> Option<usize> {
    (0..NODES.len()).find(|&i| NODES[i].distance(p) <= NODE_SIZE * 0.5)
}

/// Чувство узла по §7.9: клик и тяга, **без** `FOCUSABLE` (фокус egui узлы
/// не получают — roving-фокус движка).
fn node_sense() -> Sense {
    Sense::CLICK | Sense::DRAG
}

/// Слой HUD без `Area`: корневой `Ui` на своём `LayerId`, ничего не
/// выделяющий. Возвращает `min_rect` после содержимого.
fn show_hud(ctx: &Context, layer: LayerId, add: impl FnOnce(&mut Ui)) -> Rect {
    let mut ui = Ui::new(
        ctx.clone(),
        layer.id,
        UiBuilder::new()
            .layer_id(layer)
            .max_rect(ctx.content_rect()),
    );
    add(&mut ui);
    ui.min_rect()
}

/// Прямоугольник, который никогда не содержит указатель.
fn off_rect() -> Rect {
    Rect::from_min_size(Pos2::new(-10_000.0, -10_000.0), Vec2::ZERO)
}

/// Рецепт К1/К3: слой в `Areas` (порядок) с прямоугольником узла под
/// курсором либо пустым, чтобы `layer_id_at` видел HUD только над узлом.
fn set_hud_state(ctx: &Context, layer: LayerId, hot: Option<Rect>) {
    let r = hot.unwrap_or_else(off_rect);
    ctx.memory_mut(|m| {
        m.areas_mut().set_state(
            layer,
            AreaState {
                pivot_pos: Some(r.min),
                pivot: Align2::LEFT_TOP,
                size: Some(r.size()),
                interactable: true,
                last_became_visible_at: None,
            },
        );
    });
}

fn hover_pos(ctx: &Context) -> Option<Pos2> {
    ctx.input(|i| i.pointer.hover_pos())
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

/// Тап пальцем так, как его шлёт egui-winit: касание + эмуляция указателя,
/// без предварительного наведения; всё в одном кадре.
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

/// Индекс первой фигуры-прямоугольника с заливкой `fill` в порядке отрисовки.
fn paint_index(out: &FrameOutput, fill: Color32) -> Option<usize> {
    out.flat()
        .iter()
        .position(|s| matches!(s, Shape::Rect(r) if r.fill == fill))
}

// ---------------------------------------------------------------------------
// Общая сцена: холст на `Background` + HUD с узлами.

#[derive(Clone, Copy, PartialEq, Eq)]
enum Nodes {
    /// Все видимые узлы — отдельные виджеты (рецепт §7.9).
    All,
    /// Только узел под курсором текущего кадра (отвергнутая схема C1/К4).
    Resolved,
}

#[derive(Clone, Copy)]
struct Setup {
    canvas: Option<Sense>,
    nodes: Nodes,
    sense: Sense,
    set_state: bool,
}

impl Setup {
    fn recipe() -> Self {
        Self {
            canvas: Some(Sense::click_and_drag()),
            nodes: Nodes::All,
            sense: node_sense(),
            set_state: true,
        }
    }
}

#[derive(Default, Debug, Clone, Copy)]
struct Seen {
    canvas_clicked: bool,
    canvas_dragged: bool,
    canvas_contains_pointer: bool,
    node_clicked: Option<usize>,
    node_dragged: Option<usize>,
    hud_min_rect: Option<Rect>,
}

/// Кадр сцены: копит события в `seen` (клики — за все кадры).
fn scene<'a>(setup: Setup, seen: &'a RefCell<Seen>) -> impl FnMut(&mut Ui) + 'a {
    move |ui: &mut Ui| {
        let ctx = ui.ctx().clone();
        if let Some(sense) = setup.canvas {
            let r = ui.interact(ui.max_rect(), Id::unique("canvas"), sense);
            let mut s = seen.borrow_mut();
            s.canvas_clicked |= r.clicked();
            s.canvas_dragged |= r.dragged();
            s.canvas_contains_pointer = r.contains_pointer();
        }
        let hot = hover_pos(&ctx).and_then(resolve);
        let min = show_hud(&ctx, hud_layer(), |hud| {
            for (i, &center) in NODES.iter().enumerate() {
                if setup.nodes == Nodes::Resolved && hot != Some(i) {
                    continue;
                }
                hud.painter()
                    .circle_filled(center, NODE_SIZE * 0.5, HUD_FILL);
                let r = hud.interact(node_rect(i), node_id(i), setup.sense);
                let mut s = seen.borrow_mut();
                if r.clicked() {
                    s.node_clicked = Some(i);
                }
                if r.dragged() {
                    s.node_dragged = Some(i);
                }
            }
        });
        seen.borrow_mut().hud_min_rect = Some(min);
        if setup.set_state {
            set_hud_state(&ctx, hud_layer(), hot.map(node_rect));
        }
    }
}

// ---------------------------------------------------------------------------
// 1. Слой без `Area` интерактивен.

#[test]
fn hud_layer_without_area_receives_input_on_registered_widget() {
    let rig = rig();
    let clicked = Cell::new(false);
    let f = |ui: &mut Ui| {
        show_hud(ui.ctx(), hud_layer(), |hud| {
            let r = hud.put(node_rect(0), egui::Button::new("Огонь"));
            clicked.set(clicked.get() | r.clicked());
        });
    };
    rig.frame(vec![], f);
    rig.frame(ev::click(NODES[0], M), f);
    assert!(
        clicked.get(),
        "кнопка в голом слое Foreground получила клик"
    );
    assert!(
        AreaState::load(rig.ctx(), hud_layer().id).is_none(),
        "у слоя нет AreaState — он вне Areas"
    );
}

// ---------------------------------------------------------------------------
// 2. Пустое место HUD пропускает ввод к миру.

#[test]
fn empty_space_of_hud_passes_click_to_canvas_below() {
    let rig = rig();
    let seen = RefCell::new(Seen::default());
    let mut f = scene(Setup::recipe(), &seen);
    rig.frame(vec![], &mut f);
    rig.frame(ev::click(EMPTY, M), &mut f);
    let s = *seen.borrow();
    assert!(s.canvas_clicked, "клик по пустому месту ушёл холсту");
    assert_eq!(s.node_clicked, None);

    // И наоборот: клик по узлу холст не получает.
    *seen.borrow_mut() = Seen::default();
    rig.frame(ev::click(NODES[1], M), &mut f);
    let s = *seen.borrow();
    assert_eq!(s.node_clicked, Some(1));
    assert!(!s.canvas_clicked, "узел поглотил клик");
}

#[test]
fn small_middle_widget_inside_square_gets_click_through_hud() {
    let rig = rig();
    let seen = RefCell::new(Seen::default());
    let button = Cell::new(false);
    let mut hud = scene(Setup::recipe(), &seen);
    let mut f = |ui: &mut Ui| {
        // Окно мира (Middle) — маленькая кнопка целиком внутри квадрата панели.
        Area::new(Id::unique("world_window"))
            .order(Order::Middle)
            .fixed_pos(EMPTY - Vec2::splat(12.0))
            .show(ui.ctx(), |ui| {
                let (_, r) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                button.set(button.get() | r.clicked());
            });
        hud(ui);
    };
    rig.settle(3, &mut f);
    rig.frame(ev::click(EMPTY, M), &mut f);
    assert!(button.get(), "кнопка Middle под пустым местом HUD нажата");
    assert!(!seen.borrow().canvas_clicked);
}

/// Колесо над пустым местом идёт `ScrollArea` под HUD; над узлом при
/// `set_state` — нет (как над любым окном egui), без `set_state` — идёт.
#[test]
fn scroll_area_under_empty_space_gets_wheel_but_not_under_node_with_set_state() {
    fn offset_after_wheel(at: Pos2, set_state: bool) -> f32 {
        let rig = rig();
        let offset = Cell::new(0.0f32);
        let seen = RefCell::new(Seen::default());
        let setup = Setup {
            canvas: None,
            set_state,
            ..Setup::recipe()
        };
        let mut hud = scene(setup, &seen);
        let mut f = |ui: &mut Ui| {
            let out = ScrollArea::vertical()
                .id_salt("world_scroll")
                .show(ui, |ui| {
                    ui.allocate_exact_size(Vec2::new(380.0, 4000.0), Sense::hover());
                });
            offset.set(out.state.clamped_offset().y);
            hud(ui);
        };
        rig.frame(vec![Event::PointerMoved(at)], &mut f);
        rig.frame(
            vec![
                Event::PointerMoved(at),
                ev::wheel(Vec2::new(0.0, -120.0), M),
            ],
            &mut f,
        );
        rig.settle(10, &mut f);
        offset.get()
    }
    assert!(offset_after_wheel(EMPTY, true) > 0.0, "пустое место");
    assert_eq!(offset_after_wheel(NODES[0], true), 0.0, "узел + set_state");
    assert!(
        offset_after_wheel(NODES[0], false) > 0.0,
        "узел без set_state: layer_id_at не видит HUD, колесо уходит миру"
    );
}

/// `show` в потоке: квадрат выделен `allocate_rect` в том же слое, что и
/// холст. Виджет `hover` того же слоя холст не прячет.
#[test]
fn allocated_square_in_same_layer_does_not_block_canvas() {
    let rig = rig();
    let canvas = Cell::new(false);
    let f = |ui: &mut Ui| {
        let c = ui.interact(ui.max_rect(), Id::unique("canvas"), Sense::click_and_drag());
        canvas.set(canvas.get() | c.clicked());
        ui.allocate_rect(SQUARE, Sense::hover());
    };
    rig.frame(vec![], f);
    rig.frame(ev::click(EMPTY, M), f);
    assert!(canvas.get());
}

// ---------------------------------------------------------------------------
// 3. Выделение места в слое HUD блокирует мир (К2).

#[test]
fn hud_without_allocation_keeps_min_rect_empty() {
    let rig = rig();
    let seen = RefCell::new(Seen::default());
    rig.settle(2, scene(Setup::recipe(), &seen));
    let min = seen.borrow().hud_min_rect.unwrap();
    assert_eq!(
        min.size(),
        Vec2::ZERO,
        "interact и painter min_rect не растят"
    );
    assert!(!min.intersects(SQUARE));
}

#[test]
fn allocated_square_blocks_canvas_below() {
    let rig = rig();
    let canvas = Cell::new(false);
    let button = Cell::new(false);
    let f = |ui: &mut Ui| {
        let c = ui.interact(ui.max_rect(), Id::unique("canvas"), Sense::click_and_drag());
        canvas.set(canvas.get() | c.clicked());
        Area::new(Id::unique("world_window"))
            .order(Order::Middle)
            .fixed_pos(EMPTY - Vec2::splat(12.0))
            .show(ui.ctx(), |ui| {
                let (_, r) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                button.set(button.get() | r.clicked());
            });
        show_hud(ui.ctx(), hud_layer(), |hud| {
            hud.allocate_rect(SQUARE, Sense::hover());
        });
    };
    rig.settle(3, f);
    rig.frame(ev::click(EMPTY, M), f);
    assert!(!canvas.get(), "hover-квадрат HUD перекрыл холст");
    assert!(!button.get(), "и спрятал кнопку Middle внутри квадрата");
}

/// Панель внутри `Area` (запасной путь К25) блокирует так же: `Area`
/// регистрирует виджет `Sense::click` на весь свой прямоугольник.
#[test]
fn area_panel_blocks_canvas_below() {
    let rig = rig();
    let canvas = Cell::new(false);
    let f = |ui: &mut Ui| {
        let c = ui.interact(ui.max_rect(), Id::unique("canvas"), Sense::click_and_drag());
        canvas.set(canvas.get() | c.clicked());
        Area::new(Id::unique("panel_area"))
            .order(Order::Foreground)
            .fixed_pos(SQUARE.min)
            .show(ui.ctx(), |ui| {
                ui.set_min_size(SQUARE.size());
            });
    };
    rig.settle(3, f);
    rig.frame(ev::click(EMPTY, M), f);
    assert!(!canvas.get());
}

// ---------------------------------------------------------------------------
// 4. Порядок слоёв (К3).

/// Всплывающее окно egui (`Area` в `Foreground`, как у `Popup`) поверх узла 0.
fn popup(ctx: &Context, clicked: &Cell<bool>) {
    Area::new(Id::unique("spike_popup"))
        .order(Order::Foreground)
        .fixed_pos(node_rect(0).min - Vec2::splat(10.0))
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(60.0), Sense::click());
            ui.painter().rect_filled(r, 0.0, POPUP_FILL);
            clicked.set(clicked.get() | resp.clicked());
        });
}

/// HUD с одним узлом 0 (под popup), залитым прямоугольником `HUD_FILL`.
fn hud_node0(ctx: &Context, set_state: bool, clicked: &Cell<bool>) {
    show_hud(ctx, hud_layer(), |hud| {
        hud.painter().rect_filled(node_rect(0), 0.0, HUD_FILL);
        let r = hud.interact(node_rect(0), node_id(0), node_sense());
        clicked.set(clicked.get() | r.clicked());
    });
    if set_state {
        let hot = hover_pos(ctx).and_then(resolve).map(node_rect);
        set_hud_state(ctx, hud_layer(), hot);
    }
}

#[test]
fn layer_without_set_state_draws_above_but_hits_below_popup() {
    let rig = rig().dt(0.25);
    let (pop, node) = (Cell::new(false), Cell::new(false));
    let f = |ui: &mut Ui| {
        popup(ui.ctx(), &pop);
        hud_node0(ui.ctx(), false, &node);
    };
    let out = rig.settle(4, f);
    let (p, h) = (
        paint_index(&out, POPUP_FILL).unwrap(),
        paint_index(&out, HUD_FILL).unwrap(),
    );
    assert!(
        h > p,
        "голый слой рисуется ПОВЕРХ popup (страховочная сетка)"
    );
    rig.frame(ev::click(NODES[0], M), f);
    assert!(pop.get(), "…а клик получает popup");
    assert!(!node.get(), "узел, нарисованный сверху, клика не получил");
}

#[test]
fn set_state_puts_layer_in_order() {
    let rig = rig().dt(0.25);
    let (pop, node) = (Cell::new(false), Cell::new(false));
    let open_popup = Cell::new(false);
    let f = |ui: &mut Ui| {
        hud_node0(ui.ctx(), true, &node);
        if open_popup.get() {
            popup(ui.ctx(), &pop);
        }
    };
    // HUD показан раньше popup; popup открыт позже — `Area` при появлении
    // делает `move_to_top` и встаёт выше HUD.
    rig.settle(2, f);
    open_popup.set(true);
    let out = rig.settle(4, f);
    let (p, h) = (
        paint_index(&out, POPUP_FILL).unwrap(),
        paint_index(&out, HUD_FILL).unwrap(),
    );
    assert!(p > h, "popup рисуется над HUD");
    rig.frame(ev::click(NODES[0], M), f);
    assert!(
        pop.get() && !node.get(),
        "и клик получает popup — порядки совпали"
    );

    // HUD наверх явным `move_to_top`: снова согласованно.
    pop.set(false);
    rig.ctx().move_to_top(hud_layer());
    let out = rig.settle(2, f);
    let (p, h) = (
        paint_index(&out, POPUP_FILL).unwrap(),
        paint_index(&out, HUD_FILL).unwrap(),
    );
    assert!(h > p, "после move_to_top HUD рисуется сверху");
    rig.frame(ev::click(NODES[0], M), f);
    assert!(node.get() && !pop.get(), "и получает клик");
}

/// Два HUD с `set_state`: порядок — по первому появлению, `move_to_top`
/// меняет его согласованно для отрисовки и попадания.
#[test]
fn two_huds_with_set_state_have_deterministic_order() {
    let rig = rig();
    let a_layer = hud_layer();
    let b_layer = LayerId::new(Order::Foreground, Id::unique("spike_hud_b"));
    let (a, b) = (Cell::new(false), Cell::new(false));
    let f = |ui: &mut Ui| {
        let ctx = ui.ctx().clone();
        let hot = hover_pos(&ctx).filter(|p| node_rect(0).contains(*p));
        for (layer, fill, hit) in [(a_layer, HUD_FILL, &a), (b_layer, HUD_B_FILL, &b)] {
            show_hud(&ctx, layer, |hud| {
                hud.painter().rect_filled(node_rect(0), 0.0, fill);
                let r = hud.interact(node_rect(0), layer.id.with("n"), node_sense());
                hit.set(hit.get() | r.clicked());
            });
            set_hud_state(&ctx, layer, hot.map(|_| node_rect(0)));
        }
    };
    let out = rig.settle(2, f);
    assert!(paint_index(&out, HUD_B_FILL) > paint_index(&out, HUD_FILL));
    rig.frame(ev::click(NODES[0], M), f);
    assert!(b.get() && !a.get(), "B выше A в обоих порядках");

    b.set(false);
    rig.ctx().move_to_top(a_layer);
    let out = rig.settle(2, f);
    assert!(paint_index(&out, HUD_FILL) > paint_index(&out, HUD_B_FILL));
    rig.frame(ev::click(NODES[0], M), f);
    assert!(a.get() && !b.get(), "после move_to_top(A) — A выше");
}

// ---------------------------------------------------------------------------
// 5. `is_pointer_over_egui` (К1).

#[test]
fn is_pointer_over_egui_true_over_node_false_over_empty_with_set_state() {
    fn probe(at: Pos2, set_state: bool) -> (bool, bool) {
        let rig = rig();
        let seen = RefCell::new(Seen::default());
        let setup = Setup {
            set_state,
            ..Setup::recipe()
        };
        let mut f = scene(setup, &seen);
        rig.frame(vec![], &mut f);
        rig.frame(vec![Event::PointerMoved(at)], &mut f);
        let ctx = rig.ctx();
        (ctx.is_pointer_over_egui(), ctx.egui_wants_pointer_input())
    }
    assert_eq!(probe(NODES[2], true), (true, true), "узел + set_state");
    assert_eq!(
        probe(EMPTY, true),
        (false, false),
        "пустое место + set_state"
    );
    assert_eq!(
        probe(NODES[2], false),
        (false, false),
        "без set_state HUD для layer_id_at не существует — над узлом ложь (К1)"
    );
}

// ---------------------------------------------------------------------------
// 6. Тап без hover, перескок курсора, отпускание на соседе (К4).

#[test]
fn all_nodes_registered_give_click_on_first_frame_of_press() {
    let rig = rig();
    let seen = RefCell::new(Seen::default());
    let mut f = scene(Setup::recipe(), &seen);
    rig.frame(vec![], &mut f); // указателя нет вовсе
    rig.frame(tap(NODES[3]), &mut f);
    let s = *seen.borrow();
    assert_eq!(s.node_clicked, Some(3), "тап без hover попал в узел");
    assert!(!s.canvas_clicked, "и не ушёл миру");
}

#[test]
fn only_resolved_node_registered_misses_touch_tap() {
    let rig = rig();
    let seen = RefCell::new(Seen::default());
    let setup = Setup {
        nodes: Nodes::Resolved,
        ..Setup::recipe()
    };
    let mut f = scene(setup, &seen);
    rig.frame(vec![], &mut f);
    rig.frame(tap(NODES[3]), &mut f);
    let s = *seen.borrow();
    assert_eq!(s.node_clicked, None, "узла не было в прошлом проходе");
    assert!(
        s.canvas_clicked,
        "тап ушёл миру — схема «только под курсором» негодна"
    );

    // Мышью то же: перескок с узла 0 на узел 2 и клик в одном пакете.
    *seen.borrow_mut() = Seen::default();
    rig.frame(vec![Event::PointerMoved(NODES[0])], &mut f);
    rig.frame(ev::click(NODES[2], M), &mut f);
    let s = *seen.borrow();
    assert_eq!(s.node_clicked, None);
    assert!(
        s.canvas_clicked,
        "быстрый клик после перескока тоже ушёл миру"
    );
}

#[test]
fn press_right_after_cursor_jump_hits_new_node() {
    let rig = rig();
    let seen = RefCell::new(Seen::default());
    let mut f = scene(Setup::recipe(), &seen);
    rig.frame(vec![Event::PointerMoved(NODES[0])], &mut f);
    // Перескок на узел 2 и клик в одном пакете событий.
    rig.frame(ev::click(NODES[2], M), &mut f);
    assert_eq!(seen.borrow().node_clicked, Some(2));
}

#[test]
fn release_on_neighbour_node_is_not_a_click() {
    let rig = rig();
    let seen = RefCell::new(Seen::default());
    let mut f = scene(Setup::recipe(), &seen);
    rig.frame(vec![], &mut f);
    rig.drag(NODES[0], NODES[1], 4, M, &mut f);
    let s = *seen.borrow();
    assert_eq!(s.node_clicked, None, "ни A, ни B клика не получили");
    assert_eq!(s.node_dragged, Some(0), "тяга закреплена за узлом нажатия");
    assert!(!s.canvas_dragged && !s.canvas_clicked);
}

/// Узел, пропавший из регистрации хотя бы на кадр между нажатием и
/// отпусканием, клик теряет (interaction.rs:119–124) — отсюда правило
/// «узел с `Pressed` закреплён до отпускания».
#[test]
fn pressed_node_unregistered_for_one_frame_loses_click() {
    let rig = rig();
    let hide = Cell::new(false);
    let clicked = Cell::new(false);
    let f = |ui: &mut Ui| {
        show_hud(ui.ctx(), hud_layer(), |hud| {
            if !hide.get() {
                let r = hud.interact(node_rect(0), node_id(0), node_sense());
                clicked.set(clicked.get() | r.clicked());
            }
        });
    };
    rig.frame(vec![], f);
    rig.frame(ev::press(NODES[0], M), f);
    hide.set(true);
    rig.frame(vec![], f);
    hide.set(false);
    rig.frame(vec![], f);
    rig.frame(ev::release(NODES[0], M), f);
    assert!(!clicked.get(), "клик потерян");

    // Контроль: без пропуска тот же жест — клик.
    rig.frame(ev::press(NODES[0], M), f);
    rig.frame(vec![], f);
    rig.frame(ev::release(NODES[0], M), f);
    assert!(clicked.get());
}

// ---------------------------------------------------------------------------
// 7. Тяга с узла и панорама мира (К12).

fn drag_from_node(sense: Sense, same_layer: bool) -> Seen {
    let rig = rig();
    let seen = RefCell::new(Seen::default());
    let f = |ui: &mut Ui| {
        let c = ui.interact(ui.max_rect(), Id::unique("canvas"), Sense::click_and_drag());
        let node = |ui: &mut Ui| {
            let r = ui.interact(node_rect(1), node_id(1), sense);
            if r.dragged() {
                seen.borrow_mut().node_dragged = Some(1);
            }
            if r.clicked() {
                seen.borrow_mut().node_clicked = Some(1);
            }
        };
        if same_layer {
            node(ui);
        } else {
            show_hud(ui.ctx(), hud_layer(), node);
        }
        let mut s = seen.borrow_mut();
        s.canvas_dragged |= c.dragged();
        s.canvas_clicked |= c.clicked();
    };
    rig.frame(vec![], f);
    rig.drag(NODES[1], NODES[1] + Vec2::new(20.0, 0.0), 4, M, f);
    *seen.borrow()
}

#[test]
fn node_with_click_and_drag_blocks_canvas_pan() {
    for same_layer in [false, true] {
        let s = drag_from_node(node_sense(), same_layer);
        assert!(!s.canvas_dragged, "same_layer={same_layer}");
        assert_eq!(s.node_dragged, Some(1), "same_layer={same_layer}");
    }
}

/// К12 подтверждается только в **том же** слое (`show`/`show_in`). В слое
/// HUD узел, накрывающий круг поиска, отсекает нижние слои целиком, и даже
/// узел `Sense::click` панораму не пропускает.
#[test]
fn node_with_click_only_lets_canvas_pan_only_in_same_layer() {
    let s = drag_from_node(Sense::click(), true);
    assert!(s.canvas_dragged, "тот же слой: клик — узлу, тяга — холсту");
    let s = drag_from_node(Sense::click(), false);
    assert!(
        !s.canvas_dragged,
        "слой HUD: холст отсечён (hit_test.rs:120–129)"
    );
}

/// …но у края узла (ближе `interact_radius` к границе) круг поиска узлом не
/// накрыт, холст остаётся в списке, и узел `Sense::click` отдаёт тягу миру.
/// `CLICK | DRAG` забирает тягу и здесь.
#[test]
fn near_node_edge_click_only_node_lets_canvas_pan_in_hud_layer() {
    fn edge_drag(sense: Sense) -> (bool, bool) {
        let rig = rig();
        let (canvas, node) = (Cell::new(false), Cell::new(false));
        let f = |ui: &mut Ui| {
            let c = ui.interact(ui.max_rect(), Id::unique("canvas"), Sense::click_and_drag());
            show_hud(ui.ctx(), hud_layer(), |hud| {
                let r = hud.interact(node_rect(1), node_id(1), sense);
                node.set(node.get() | r.dragged());
            });
            canvas.set(canvas.get() | c.dragged());
        };
        rig.frame(vec![], f);
        let from = Pos2::new(node_rect(1).max.x - 2.0, NODES[1].y);
        rig.drag(from, from + Vec2::new(0.0, 20.0), 4, M, f);
        (canvas.get(), node.get())
    }
    assert_eq!(
        edge_drag(Sense::click()),
        (true, false),
        "click: мир панорамируется"
    );
    assert_eq!(
        edge_drag(node_sense()),
        (false, true),
        "click|drag: тяга у узла"
    );
}

/// К11: отключённому виджету egui снимает CLICK/DRAG (hit_test.rs:131–139).
/// В слое HUD он всё равно отсекает нижние слои, так что клик не достаётся
/// **никому** — ни узлу, ни миру. У края — уходит миру.
#[test]
fn disabled_node_swallows_click_inside_and_leaks_it_near_edge() {
    fn click_disabled(at: Pos2) -> bool {
        let rig = rig();
        let canvas = Cell::new(false);
        let f = |ui: &mut Ui| {
            let c = ui.interact(ui.max_rect(), Id::unique("canvas"), Sense::click_and_drag());
            show_hud(ui.ctx(), hud_layer(), |hud| {
                hud.disable();
                hud.interact(node_rect(1), node_id(1), node_sense());
            });
            canvas.set(canvas.get() | c.clicked());
        };
        rig.frame(vec![], f);
        rig.frame(ev::click(at, M), f);
        canvas.get()
    }
    assert!(!click_disabled(NODES[1]), "центр: клик пропал");
    assert!(
        click_disabled(Pos2::new(node_rect(1).max.x - 2.0, NODES[1].y)),
        "край: клик ушёл миру"
    );
}

/// `AreaState::interactable = false` убирает слой из хит-теста следующего
/// прохода целиком (context.rs:518–523): «пустое» состояние так задавать нельзя.
#[test]
fn set_state_interactable_false_makes_whole_hud_click_through() {
    let rig = rig();
    let (canvas, node) = (Cell::new(false), Cell::new(false));
    let f = |ui: &mut Ui| {
        let c = ui.interact(ui.max_rect(), Id::unique("canvas"), Sense::click_and_drag());
        show_hud(ui.ctx(), hud_layer(), |hud| {
            let r = hud.interact(node_rect(1), node_id(1), node_sense());
            node.set(node.get() | r.clicked());
        });
        ui.memory_mut(|m| {
            m.areas_mut().set_state(
                hud_layer(),
                AreaState {
                    interactable: false,
                    ..Default::default()
                },
            );
        });
        canvas.set(canvas.get() | c.clicked());
    };
    rig.frame(vec![], f);
    rig.frame(ev::click(NODES[1], M), f);
    assert!(!node.get(), "узел не получил клик");
    assert!(canvas.get(), "клик прошёл сквозь узел в мир");
}

// ---------------------------------------------------------------------------
// 8. Фокус и клавиатура (К7).

const FILTER: EventFilter = EventFilter {
    tab: false,
    horizontal_arrows: true,
    vertical_arrows: true,
    escape: true,
};

fn hub_id() -> Id {
    Id::unique("spike_hub")
}

fn hub_rect() -> Rect {
    Rect::from_center_size(EMPTY, Vec2::splat(NODE_SIZE))
}

#[derive(Default)]
struct KeyProbe {
    request: Cell<bool>,
    lock: Cell<bool>,
    hub_clicked: Cell<bool>,
    arrow_seen: Cell<bool>,
    escape_seen: Cell<bool>,
}

/// Хаб в слое HUD + обычная кнопка мира справа (цель пространственной
/// навигации стрелками).
fn focus_scene<'a>(p: &'a KeyProbe, hub_sense: Sense) -> impl FnMut(&mut Ui) + 'a {
    move |ui: &mut Ui| {
        ui.put(
            Rect::from_center_size(Pos2::new(360.0, 200.0), Vec2::splat(30.0)),
            egui::Button::new("Мир"),
        );
        show_hud(ui.ctx(), hud_layer(), |hud| {
            let r = hud.interact(hub_rect(), hub_id(), hub_sense);
            if p.request.take() {
                r.request_focus();
            }
            if p.lock.get() && r.has_focus() {
                hud.memory_mut(|m| m.set_focus_lock_filter(hub_id(), FILTER));
            }
            if r.has_focus() {
                hud.input(|i| {
                    p.arrow_seen
                        .set(p.arrow_seen.get() | i.key_pressed(Key::ArrowRight));
                    p.escape_seen
                        .set(p.escape_seen.get() | i.key_pressed(Key::Escape));
                });
            }
            p.hub_clicked.set(p.hub_clicked.get() | r.clicked());
        });
    }
}

fn focused(rig: &Rig) -> Option<Id> {
    rig.ctx().memory(|m| m.focused())
}

#[test]
fn arrows_and_escape_without_filter_take_focus_from_hub() {
    let rig = rig();
    let p = KeyProbe::default();
    let mut f = focus_scene(&p, Sense::click());
    rig.frame(vec![], &mut f);
    p.request.set(true);
    rig.settle(2, &mut f);
    assert_eq!(focused(&rig), Some(hub_id()));
    rig.frame(ev::key(Key::ArrowRight, M), &mut f);
    assert_ne!(focused(&rig), Some(hub_id()), "стрелка увела фокус (К7b)");
    assert!(focused(&rig).is_some(), "к кнопке мира справа");

    p.request.set(true);
    rig.settle(2, &mut f);
    rig.frame(ev::key(Key::Escape, M), &mut f);
    assert_eq!(focused(&rig), None, "Esc снял фокус в begin_pass (К7c)");
    assert!(!p.escape_seen.get(), "движок Esc так и не увидел");
}

#[test]
fn focus_lock_filter_keeps_arrows_and_escape_for_widget() {
    let rig = rig();
    let p = KeyProbe::default();
    p.lock.set(true);
    let mut f = focus_scene(&p, Sense::click());
    rig.frame(vec![], &mut f);
    p.request.set(true);
    rig.settle(2, &mut f); // кадр получения + кадр установки фильтра
    rig.frame(ev::key(Key::ArrowRight, M), &mut f);
    assert_eq!(focused(&rig), Some(hub_id()), "стрелка фокус не увела");
    assert!(p.arrow_seen.get(), "и дошла до движка");
    rig.frame(ev::key(Key::Escape, M), &mut f);
    assert_eq!(focused(&rig), Some(hub_id()), "Esc фокус не снял");
    assert!(p.escape_seen.get(), "и дошёл до движка");
}

#[test]
fn focus_lock_filter_has_one_frame_delay() {
    let rig = rig();
    let p = KeyProbe::default();
    p.lock.set(true);
    let mut f = focus_scene(&p, Sense::click());
    rig.frame(vec![], &mut f);
    p.request.set(true);
    rig.frame(vec![], &mut f); // кадр получения фокуса
    assert_eq!(focused(&rig), Some(hub_id()));
    rig.frame(ev::key(Key::ArrowRight, M), &mut f); // фильтр ставится здесь же — поздно
    assert_ne!(
        focused(&rig),
        Some(hub_id()),
        "первый кадр после фокуса не защищён"
    );
}

#[test]
fn enter_on_focused_hub_is_hub_click() {
    let rig = rig();
    let p = KeyProbe::default();
    p.lock.set(true);
    let mut f = focus_scene(&p, Sense::click());
    rig.frame(vec![], &mut f);
    p.request.set(true);
    rig.settle(2, &mut f);
    p.hub_clicked.set(false);
    rig.frame(ev::key(Key::Enter, M), &mut f);
    assert!(p.hub_clicked.get(), "Enter = клик хаба (К7d)");
}

#[test]
fn unfocused_hub_keeps_wants_keyboard_input_false() {
    let rig = rig();
    let p = KeyProbe::default();
    let mut f = focus_scene(&p, node_sense());
    rig.frame(vec![], &mut f);
    rig.frame(ev::click(EMPTY, M), &mut f);
    assert!(p.hub_clicked.get(), "хаб без FOCUSABLE кликается");
    assert_eq!(focused(&rig), None, "клик фокуса не дал");
    assert!(!rig.ctx().egui_wants_keyboard_input());
    // Tab хаб пропускает.
    rig.frame(ev::key(Key::Tab, M), &mut f);
    rig.frame(vec![], &mut f);
    assert_ne!(focused(&rig), Some(hub_id()));
    // Клавиши мира (WASD) egui не съедает.
    let mut w = false;
    rig.frame(ev::key(Key::W, M), |ui| {
        f(ui);
        w = ui.input(|i| i.key_pressed(Key::W));
    });
    assert!(w);
}

#[test]
fn focusable_hub_takes_tab_focus_but_not_click_focus() {
    let rig = rig();
    let p = KeyProbe::default();
    let mut f = focus_scene(&p, Sense::click());
    rig.frame(vec![], &mut f);
    rig.frame(ev::click(EMPTY, M), &mut f);
    assert_eq!(focused(&rig), None, "клик мышью фокус в egui 0.37 не даёт");
    // Tab: первым фокус берёт кнопка мира (порядок регистрации), вторым — хаб.
    rig.frame(ev::key(Key::Tab, M), &mut f);
    rig.frame(vec![], &mut f);
    rig.frame(ev::key(Key::Tab, M), &mut f);
    rig.frame(vec![], &mut f);
    assert_eq!(
        focused(&rig),
        Some(hub_id()),
        "FOCUSABLE-хаб — остановка Tab"
    );
    assert!(
        rig.ctx().egui_wants_keyboard_input(),
        "и мир теряет клавиатуру (К7a)"
    );
}

// ---------------------------------------------------------------------------
// 9. AccessKit (К9).

fn parents(out: &FrameOutput) -> (NodeId, std::collections::HashMap<NodeId, NodeId>) {
    let update = out.accesskit_update().expect("AccessKit включён");
    let root = update.tree.as_ref().expect("полное дерево").root;
    let mut parent = std::collections::HashMap::new();
    for (id, node) in &update.nodes {
        for child in node.children() {
            let prev = parent.insert(*child, *id);
            assert!(prev.is_none(), "у узла {child:?} два родителя");
        }
    }
    let known: std::collections::HashSet<NodeId> = update.nodes.iter().map(|(id, _)| *id).collect();
    for (id, _) in &update.nodes {
        if *id != root {
            assert!(parent.contains_key(id), "узел {id:?} не подвешен");
        }
    }
    for child in parent.keys() {
        assert!(known.contains(child), "ребёнок {child:?} без узла");
    }
    (root, parent)
}

fn node_by_id(out: &FrameOutput, id: Id) -> Option<accesskit::Node> {
    out.accesskit_update()?
        .nodes
        .iter()
        .find(|(n, _)| *n == id.accesskit_id())
        .map(|(_, n)| n.clone())
}

fn action(target: Id, action: Action) -> Event {
    Event::AccessKitActionRequest(accesskit::ActionRequest {
        action,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target.accesskit_id(),
        data: None,
    })
}

#[derive(Default)]
struct A11yProbe {
    clicked: Cell<bool>,
    increment: Cell<bool>,
    focus_request: Cell<bool>,
}

/// Панель в потоке: кнопка-владелец меню, дочерний `Ui` с ролью `Menu` и
/// `accessibility_parent` = кнопка; узлы — `ui.interact` внутри.
fn a11y_scene<'a>(p: &'a A11yProbe) -> impl FnMut(&mut Ui) + 'a {
    move |ui: &mut Ui| {
        let owner = ui.button("Меню").id;
        let menu = ui.new_child(
            UiBuilder::new()
                .id_salt("radial_menu")
                .max_rect(SQUARE)
                .accessibility_parent(owner)
                .accessibility_role(Role::Menu)
                .accessibility_label("Действия"),
        );
        let r0 = menu.interact(node_rect(0), node_id(0), node_sense());
        r0.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Огонь"));
        menu.ctx().accesskit_node_builder(node_id(0), |n| {
            n.set_role(Role::MenuItem);
            n.add_action(Action::Focus);
        });
        p.clicked.set(p.clicked.get() | r0.clicked());

        let _r1 = menu.interact(node_rect(1), node_id(1), node_sense());
        menu.ctx().accesskit_node_builder(node_id(1), |n| {
            n.set_role(Role::SpinButton);
            n.set_label("Громкость");
            n.set_numeric_value(0.5);
            n.set_min_numeric_value(0.0);
            n.set_max_numeric_value(1.0);
            n.set_numeric_value_step(0.1);
            n.add_action(Action::Increment);
            n.add_action(Action::Decrement);
        });
        menu.input(|i| {
            p.increment.set(
                p.increment.get() | i.has_accesskit_action_request(node_id(1), Action::Increment),
            );
            p.focus_request.set(
                p.focus_request.get() | i.has_accesskit_action_request(node_id(0), Action::Focus),
            );
        });
        // Голый узел без виджета — для сравнения (К9).
        menu.ctx()
            .accesskit_node_builder(Id::unique("bare_node"), |n| {
                n.set_role(Role::MenuItem);
            });
    }
}

#[test]
fn child_ui_with_accessibility_parent_builds_valid_tree() {
    let rig = Rig::new([400.0, 400.0]).with_accesskit().warmed_up();
    let p = A11yProbe::default();
    let mut f = a11y_scene(&p);
    rig.frame(vec![], &mut f);
    let out = rig.frame(vec![], &mut f);
    let (root, parent) = parents(&out);

    let menu_node = parent[&node_id(0).accesskit_id()];
    let menu = out
        .accesskit_update()
        .unwrap()
        .nodes
        .iter()
        .find(|(id, _)| *id == menu_node)
        .map(|(_, n)| n.clone())
        .unwrap();
    assert_eq!(menu.role(), Role::Menu);
    assert_eq!(
        parent[&node_id(1).accesskit_id()],
        menu_node,
        "оба узла в меню"
    );
    let owner = parent[&menu_node];
    assert_ne!(owner, root, "меню подвешено к кнопке-владельцу, не к корню");
    assert_eq!(node_by_id(&out, node_id(0)).unwrap().role(), Role::MenuItem);
    let spin = node_by_id(&out, node_id(1)).unwrap();
    assert_eq!(spin.role(), Role::SpinButton);
    assert_eq!(spin.numeric_value(), Some(0.5));
    // Голый `accesskit_node_builder` без виджета — ребёнок корня окна.
    assert_eq!(parent[&Id::unique("bare_node").accesskit_id()], root);

    // Click через AccessKit = клик виджета узла.
    rig.frame(vec![action(node_id(0), Action::Click)], &mut f);
    assert!(p.clicked.get(), "Click дошёл до Response::clicked");
    // Increment — запросом в InputState.
    rig.frame(vec![action(node_id(1), Action::Increment)], &mut f);
    assert!(p.increment.get());
    // Focus на не-FOCUSABLE узел egui игнорирует, но движок видит запрос.
    rig.frame(vec![action(node_id(0), Action::Focus)], &mut f);
    assert!(p.focus_request.get());
    assert_eq!(focused(&rig), None, "egui фокус не-FOCUSABLE узлу не дал");
}

/// Слой HUD: корень `Ui::new` с ролью `Toolbar` — ребёнок корня окна, узлы
/// `interact` — его дети.
#[test]
fn hud_root_ui_with_role_parents_its_nodes() {
    let rig = Rig::new([400.0, 400.0]).with_accesskit().warmed_up();
    let f = |ui: &mut Ui| {
        let hud = Ui::new(
            ui.ctx().clone(),
            hud_layer().id,
            UiBuilder::new()
                .layer_id(hud_layer())
                .max_rect(ui.ctx().content_rect())
                .accessibility_role(Role::Toolbar)
                .accessibility_label("HUD"),
        );
        for i in 0..NODES.len() {
            let r = hud.interact(node_rect(i), node_id(i), node_sense());
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{i}")));
        }
    };
    rig.frame(vec![], f);
    let out = rig.frame(vec![], f);
    let (root, parent) = parents(&out);
    let hud = hud_layer().id.accesskit_id();
    for i in 0..NODES.len() {
        assert_eq!(parent[&node_id(i).accesskit_id()], hud);
    }
    assert_eq!(parent[&hud], root);
    let hud_node = out
        .accesskit_update()
        .unwrap()
        .nodes
        .iter()
        .find(|(id, _)| *id == hud)
        .map(|(_, n)| n.clone())
        .unwrap();
    assert_eq!(hud_node.role(), Role::Toolbar);
}

// ---------------------------------------------------------------------------
// 10. `interact_radius` (5 pt) и промахи рядом с узлом.

/// Кто получает клик в `d` pt правее правого края узла 1, при разных мирах.
fn near_miss(d: f32, canvas: Option<Sense>) -> (Option<usize>, bool) {
    let rig = rig();
    let seen = RefCell::new(Seen::default());
    let setup = Setup {
        canvas,
        ..Setup::recipe()
    };
    let mut f = scene(setup, &seen);
    rig.frame(vec![], &mut f);
    let at = Pos2::new(node_rect(1).max.x + d, NODES[1].y);
    rig.frame(ev::click(at, M), &mut f);
    let s = *seen.borrow();
    (s.node_clicked, s.canvas_clicked)
}

#[test]
fn interact_radius_attributes_near_miss_to_nearest_widget() {
    let radius = Context::default()
        .global_style()
        .interaction
        .interact_radius;
    assert_eq!(radius, 5.0);
    // Мир вне egui (холста нет): промах ≤ 5 pt — узлу, дальше — никому.
    assert_eq!(near_miss(4.0, None), (Some(1), false));
    assert_eq!(near_miss(6.0, None), (None, false));
    // Холст click_and_drag: прямое попадание в холст побеждает близкий узел.
    assert_eq!(near_miss(2.0, Some(Sense::click_and_drag())), (None, true));
    // Холст только drag (Scene с `Sense::drag`): egui «помогает попасть» в
    // маленький узел на большом фоне — клик узлу.
    assert_eq!(near_miss(4.0, Some(Sense::drag())), (Some(1), false));
    assert_eq!(near_miss(6.0, Some(Sense::drag())), (None, false));
    // Угол ограничивающего квадрата круглого узла: egui отдаёт узлу, `resolve`
    // говорит «ничего» — движок поглощает без действия.
    let corner = node_rect(1).max - Vec2::splat(2.0);
    assert_eq!(resolve(corner), None);
}

// ---------------------------------------------------------------------------
// T21: спайк списка детей класса `Tiny` (кандидат 3 — свой слой `Tooltip`).
//
// Один прогон «движка»: узел панели — в слое HUD (`Foreground`), строки
// списка и его подложка — в своём слое `Tooltip` (корневой `Ui` без `Area`,
// `set_state` с прямоугольником подложки и `move_to_top` каждый кадр).
// Цель нажатия решает один оракул по объединению форм обоих слоёв
// (`resolve` — строки поверх узлов, подложка списка закрывает узлы под
// собой). Проверяется: строка над узлом получает клик, узел — нет; подложка
// поглощает; мимо подложки — миру; HUD, впервые показанный при открытом
// списке, рисуется и кликается ниже списка; список виден с первого кадра.

const LIST_FILL: Color32 = Color32::from_rgb(41, 42, 43);
const ROW_FILL: Color32 = Color32::from_rgb(51, 52, 53);
/// Подложка списка заходит на правую часть узла 0 (180..220 × 110..150).
const CARD: Rect = Rect {
    min: Pos2::new(195.0, 105.0),
    max: Pos2::new(335.0, 255.0),
};

fn list_layer() -> LayerId {
    LayerId::new(Order::Tooltip, Id::unique("spike_list"))
}

fn row_rect(j: usize) -> Rect {
    Rect::from_min_size(
        Pos2::new(CARD.min.x + 4.0, CARD.min.y + 4.0 + 28.0 * j as f32),
        Vec2::new(CARD.width() - 8.0, 26.0),
    )
}

/// Оракул по объединению: строки (поверх), подложка закрывает узлы.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Row(usize),
    Card,
    Node(usize),
}

fn resolve_union(p: Pos2, rows: usize) -> Option<Hit> {
    if let Some(j) = (0..rows).find(|&j| row_rect(j).contains(p)) {
        return Some(Hit::Row(j));
    }
    if CARD.contains(p) {
        return Some(Hit::Card);
    }
    resolve(p).map(Hit::Node)
}

#[derive(Default, Debug)]
struct ListSeen {
    canvas: bool,
    clicked: Vec<Hit>,
}

/// Кадр: холст, HUD с узлами, список (если открыт), второй HUD (если
/// показан) — он регистрируется **после** списка, как HUD, впервые
/// показанный при открытом списке.
fn list_scene<'a>(
    open: &'a Cell<bool>,
    hud_b: &'a Cell<bool>,
    seen: &'a RefCell<ListSeen>,
) -> impl FnMut(&mut Ui) + 'a {
    move |ui: &mut Ui| {
        let ctx = ui.ctx().clone();
        let r = ui.interact(
            ui.max_rect(),
            Id::unique("list_canvas"),
            Sense::click_and_drag(),
        );
        seen.borrow_mut().canvas |= r.clicked();
        let rows = if open.get() { 5 } else { 0 };
        let press = |r: &egui::Response| r.clicked();
        let target = |seen: &RefCell<ListSeen>, r: &egui::Response| {
            if press(r)
                && let Some(p) = r.interact_pointer_pos()
                && let Some(h) = resolve_union(p, rows)
            {
                seen.borrow_mut().clicked.push(h);
            }
        };
        let _ = show_hud(&ctx, hud_layer(), |hud| {
            for (i, &c) in NODES.iter().enumerate() {
                hud.painter().circle_filled(c, NODE_SIZE * 0.5, HUD_FILL);
                let r = hud.interact(node_rect(i), node_id(i), node_sense());
                target(seen, &r);
            }
        });
        set_hud_state(
            &ctx,
            hud_layer(),
            hover_pos(&ctx).and_then(resolve).map(node_rect),
        );
        if open.get() {
            let lui = Ui::new(
                ctx.clone(),
                list_layer().id,
                UiBuilder::new()
                    .layer_id(list_layer())
                    .max_rect(ctx.content_rect()),
            );
            lui.painter().rect_filled(CARD, 6.0, LIST_FILL);
            let r = lui.interact(CARD, Id::unique("spike_card"), node_sense());
            target(seen, &r);
            for j in 0..rows {
                lui.painter().rect_filled(row_rect(j), 13.0, ROW_FILL);
                let r = lui.interact(row_rect(j), Id::unique(("spike_row", j)), node_sense());
                target(seen, &r);
            }
            ctx.memory_mut(|m| {
                m.areas_mut().set_state(
                    list_layer(),
                    AreaState {
                        pivot_pos: Some(CARD.min),
                        pivot: Align2::LEFT_TOP,
                        size: Some(CARD.size()),
                        interactable: true,
                        last_became_visible_at: None,
                    },
                );
            });
            ctx.move_to_top(list_layer());
        }
        if hud_b.get() {
            let layer = LayerId::new(Order::Foreground, Id::unique("spike_hud_b"));
            let _ = show_hud(&ctx, layer, |hud| {
                hud.painter()
                    .rect_filled(CARD.shrink(20.0), 0.0, HUD_B_FILL);
                let _ = hud.interact(CARD.shrink(20.0), Id::unique("spike_hud_b_w"), node_sense());
            });
            set_hud_state(&ctx, layer, Some(CARD.shrink(20.0)));
            ctx.move_to_top(layer);
        }
    }
}

fn click_at(rig: &Rig, f: &mut impl FnMut(&mut Ui), p: Pos2) -> FrameOutput {
    let _ = rig.frame(vec![Event::PointerMoved(p)], &mut *f);
    let out = rig.frame(ev::click(p, M), &mut *f);
    let _ = rig.frame(vec![], &mut *f);
    out
}

#[test]
fn t21_list_layer_over_hud_routes_clicks_by_union_resolve() {
    let rig = rig();
    let (open, hud_b, seen) = (
        Cell::new(true),
        Cell::new(false),
        RefCell::new(ListSeen::default()),
    );
    let mut f = list_scene(&open, &hud_b, &seen);
    // Первый кадр списка: нарисован поверх HUD (без мигания).
    let first = rig.frame(vec![], &mut f);
    let (hud_i, list_i) = (
        first
            .flat()
            .iter()
            .position(|s| matches!(s, Shape::Circle(c) if c.fill == HUD_FILL)),
        paint_index(&first, LIST_FILL),
    );
    assert!(
        list_i > hud_i,
        "список выше HUD с первого кадра: {hud_i:?} / {list_i:?}"
    );

    // Строка над узлом 0 (перекрытие): клик — строке.
    let over_node = Pos2::new(205.0, 120.0);
    assert_eq!(resolve(over_node), Some(0), "точка над узлом 0");
    let _ = click_at(&rig, &mut f, over_node);
    assert_eq!(seen.borrow().clicked, [Hit::Row(0)]);
    assert!(!seen.borrow().canvas);

    // Подложка между строками и под ними поглощает (без действия).
    seen.borrow_mut().clicked.clear();
    let _ = click_at(&rig, &mut f, Pos2::new(300.0, 250.0));
    assert_eq!(seen.borrow().clicked, [Hit::Card]);
    assert!(!seen.borrow().canvas, "подложка не пропускает клик миру");

    // Мимо подложки — миру.
    seen.borrow_mut().clicked.clear();
    let _ = click_at(&rig, &mut f, Pos2::new(360.0, 360.0));
    assert!(seen.borrow().clicked.is_empty());
    assert!(seen.borrow().canvas, "пустое место вокруг списка прозрачно");

    // HUD, впервые показанный при открытом списке: ниже списка и в
    // отрисовке, и в попадании (дефект штатного `Popup` не повторяется).
    hud_b.set(true);
    seen.borrow_mut().clicked.clear();
    let out = rig.frame(vec![], &mut f);
    assert!(
        paint_index(&out, LIST_FILL) > paint_index(&out, HUD_B_FILL),
        "список выше нового HUD"
    );
    let _ = click_at(&rig, &mut f, row_rect(2).center());
    assert_eq!(
        seen.borrow().clicked,
        [Hit::Row(2)],
        "клик — строке, не HUD"
    );
}
