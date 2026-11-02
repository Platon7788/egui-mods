//! Спайк этапа 0: допущения §7.9 спецификации egui-radial на настоящем
//! egui 0.37, без виджета — голый egui-код. Каждый тест утверждает
//! **наблюдаемое** поведение и остаётся стражем регрессии: если egui
//! изменит хит-тест, слои или фокус, тест упадёт раньше виджета.
//! Итоги и разбор механизмов — `docs/RADIAL-SPIKE.md`.
//!
//! Сцена: экран 400 × 400, квадрат панели 100..300, четыре узла 40 × 40 по
//! сторонам света вокруг центра (200, 200); центр — пустое место панели.
//! Тесты `s2_*` — спайк этапа 2 (соты), сцена описана у их раздела.

use std::cell::{Cell, RefCell};

use egui::accesskit::{self, Action, NodeId, Role};
use egui::emath::TSTransform;
use egui::epaint::tessellator::Path;
use egui::epaint::{ColorMode, Mesh, PathStroke, StrokeKind};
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

// ===========================================================================
// Этап 2: соты (`HexOrbit`, `HexField`). Итоги — `docs/RADIAL-SPIKE.md`,
// раздел «Этап 2: соты».
//
// Сцена та же: экран 400 × 400, квадрат панели 100..300, холст мира
// `click_and_drag` в корне. «Соты» — `ring(0..=1)` (7 клеток острием вверх,
// `S = 24`) вокруг (200, 200): каждая клетка — `ui.interact` ограничивающего
// прямоугольника плитки (`S·√3 × 2S`) с `CLICK | DRAG`; картинка — 93 %
// клетки, у «поднятой» лупой — ×1,55. Площадь тяги (`HexField::pan(true)`) —
// `CLICK | DRAG` на квадрат, регистрируется первой. Слой HUD с `set_state`
// либо тот же слой, что и холст (`show_in`).

const SQRT_3: f32 = 1.732_050_8;
/// Радиус описанной окружности клетки; плитка — вся клетка без зазоров.
const HEX_S: f32 = 24.0;
/// Нарисованная сота — 93 % клетки.
const PICTURE: f32 = 0.93;
/// Масштаб картинки под лупой при `g = 1`: `1 + 0,55·g`.
const LENS: f32 = 1.55;
/// `ring(0..=1)` в осевых координатах: 0 — центр, 1 — СВ, 2 — В, 3 — ЮВ,
/// 4 — ЮЗ, 5 — З, 6 — СЗ.
const AXIAL: [(i32, i32); 7] = [(0, 0), (1, -1), (1, 0), (0, 1), (-1, 1), (-1, 0), (0, -1)];
const CELLS: usize = AXIAL.len();
/// Точка квадрата вне сот — «пустое место» площади тяги.
const AREA_SPOT: Pos2 = Pos2::new(110.0, 110.0);

fn axial_at(c: Pos2, s: f32, i: usize) -> Pos2 {
    let (q, r) = AXIAL[i];
    let (q, r) = (q as f32, r as f32);
    c + Vec2::new(s * SQRT_3 * (q + r * 0.5), 1.5 * s * r)
}

fn cell_center(i: usize, pan: Vec2) -> Pos2 {
    axial_at(EMPTY + pan, HEX_S, i)
}

fn hex_bounds(c: Pos2, s: f32) -> Rect {
    Rect::from_center_size(c, Vec2::new(SQRT_3 * s, 2.0 * s))
}

fn cell_bounds(i: usize, pan: Vec2) -> Rect {
    hex_bounds(cell_center(i, pan), HEX_S)
}

fn cell_id(i: usize) -> Id {
    Id::unique(("s2_cell", i))
}

fn area_id() -> Id {
    Id::unique("s2_area")
}

/// Копия `geom::Shape::Hex::contains` (крейт держит её `pub(crate)`).
fn hex_contains(c: Pos2, s: f32, p: Pos2) -> bool {
    if !p.x.is_finite() || !p.y.is_finite() {
        return false;
    }
    let d = p - c;
    let (dx, dy) = (d.x.abs(), d.y.abs());
    dx <= SQRT_3 * 0.5 * s && dy <= s - dx / SQRT_3
}

/// Вершины шестигранника острием вверх, по часовой на экране (y вниз).
fn hex_points(c: Pos2, s: f32) -> [Pos2; 6] {
    let (h, w) = (s * 0.5, s * SQRT_3 * 0.5);
    [
        c + Vec2::new(0.0, -s),
        c + Vec2::new(w, -h),
        c + Vec2::new(w, h),
        c + Vec2::new(0.0, s),
        c + Vec2::new(-w, h),
        c + Vec2::new(-w, -h),
    ]
}

/// Точный `resolve` движка по плиткам (неподвижным формам клеток).
fn resolve_hex(p: Pos2, pan: Vec2) -> Option<usize> {
    (0..CELLS).find(|&i| hex_contains(cell_center(i, pan), HEX_S, p))
}

/// Что слой HUD сообщает `Areas::set_state`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HexState {
    /// Прямоугольник клетки под курсором по `resolve`, иначе вне экрана
    /// (рецепт этапа 1).
    Hot,
    /// Квадрат поля целиком (рецепт `pan(true)`, R5/R6).
    Square,
}

#[derive(Clone, Copy)]
struct HexSetup {
    canvas: bool,
    /// Площадь тяги `CLICK | DRAG` на квадрат, первой (ниже сот).
    area: bool,
    /// `show_in`: соты в том же слое, что и холст.
    same_layer: bool,
    state: HexState,
    /// Клетка, нарисованная лупой ×1,55.
    lens_on: Option<usize>,
}

impl HexSetup {
    fn field() -> Self {
        Self {
            canvas: true,
            area: false,
            same_layer: false,
            state: HexState::Hot,
            lens_on: None,
        }
    }

    fn pan() -> Self {
        Self {
            area: true,
            state: HexState::Square,
            ..Self::field()
        }
    }
}

#[derive(Default, Debug, Clone)]
struct HexSeen {
    /// Клетки, которым egui выдал `clicked()` (как есть, до фильтра).
    clicked: Vec<usize>,
    /// Точка клика (`interact_pointer_pos`) у каждого `clicked`.
    click_pos: Vec<Pos2>,
    double: Vec<usize>,
    dragged: Vec<usize>,
    /// Расстояние от точки нажатия в кадре `drag_started` клетки.
    drag_started_dist: Option<f32>,
    /// Сумма `drag_delta` по кадрам тяги клеток и последний `total_drag_delta`.
    drag_delta_sum: Vec2,
    total_drag: Option<Vec2>,
    long_touched: Vec<usize>,
    hovered: [bool; CELLS],
    contains: [bool; CELLS],
    area_clicked: bool,
    area_double: bool,
    area_dragged: bool,
    area_hovered: bool,
    canvas_clicked: bool,
    canvas_dragged: bool,
    canvas_contains_pointer: bool,
}

fn push_once(v: &mut Vec<usize>, i: usize) {
    if !v.contains(&i) {
        v.push(i);
    }
}

/// Тело панели сот: площадь (по выбору), картинки и клетки.
fn hex_body(ui: &mut Ui, setup: HexSetup, pan: Vec2, seen: &RefCell<HexSeen>) {
    if setup.area {
        let r = ui.interact(SQUARE, area_id(), node_sense());
        let mut s = seen.borrow_mut();
        s.area_clicked |= r.clicked();
        s.area_double |= r.double_clicked();
        s.area_dragged |= r.dragged();
        s.area_hovered = r.hovered();
    }
    for i in 0..CELLS {
        let c = cell_center(i, pan);
        let k = if setup.lens_on == Some(i) { LENS } else { 1.0 };
        ui.painter().add(Shape::convex_polygon(
            hex_points(c, HEX_S * PICTURE * k).to_vec(),
            HUD_FILL,
            egui::Stroke::NONE,
        ));
        let r = ui.interact(cell_bounds(i, pan), cell_id(i), node_sense());
        let mut s = seen.borrow_mut();
        if r.clicked() {
            s.clicked.push(i);
            s.click_pos.extend(r.interact_pointer_pos());
        }
        if r.double_clicked() {
            push_once(&mut s.double, i);
        }
        if r.long_touched() {
            push_once(&mut s.long_touched, i);
        }
        if r.drag_started() {
            s.drag_started_dist = ui.input(|inp| {
                let p = &inp.pointer;
                Some(p.press_origin()?.distance(p.latest_pos()?))
            });
        }
        if r.dragged() {
            push_once(&mut s.dragged, i);
            s.drag_delta_sum += r.drag_delta();
            s.total_drag = r.total_drag_delta();
        }
        s.hovered[i] = r.hovered();
        s.contains[i] = r.contains_pointer();
    }
}

/// Кадр сцены сот; `pan` — сдвиг поля этого кадра.
fn hex_scene<'a>(
    setup: HexSetup,
    pan: &'a Cell<Vec2>,
    seen: &'a RefCell<HexSeen>,
) -> impl FnMut(&mut Ui) + 'a {
    move |ui: &mut Ui| {
        let ctx = ui.ctx().clone();
        if setup.canvas {
            let r = ui.interact(
                ui.max_rect(),
                Id::unique("s2_canvas"),
                Sense::click_and_drag(),
            );
            let mut s = seen.borrow_mut();
            s.canvas_clicked |= r.clicked();
            s.canvas_dragged |= r.dragged();
            s.canvas_contains_pointer = r.contains_pointer();
        }
        let pan = pan.get();
        if setup.same_layer {
            hex_body(ui, setup, pan, seen);
        } else {
            let _ = show_hud(&ctx, hud_layer(), |hud| hex_body(hud, setup, pan, seen));
            let hot = match setup.state {
                HexState::Hot => hover_pos(&ctx)
                    .and_then(|p| resolve_hex(p, pan))
                    .map(|i| cell_bounds(i, pan)),
                HexState::Square => Some(SQUARE),
            };
            set_hud_state(&ctx, hud_layer(), hot);
        }
    }
}

fn hex_state() -> (Rig, Cell<Vec2>, RefCell<HexSeen>) {
    (
        rig(),
        Cell::new(Vec2::ZERO),
        RefCell::new(HexSeen::default()),
    )
}

// ---------------------------------------------------------------------------
// (а) Картинка отдельно от хита.

/// Лупа рисует клетку A ×1,55 поверх соседей; хит — неподвижные плитки.
/// Клик в соседа B внутри картинки A получает B. В углах ограничивающих
/// прямоугольников (у диагональных соседей они перекрываются) egui называет
/// последнего зарегистрированного (hit_test.rs:430), цель решает `resolve`.
#[test]
fn s2_enlarged_picture_over_neighbor_does_not_steal_click() {
    let (rig, pan, seen) = hex_state();
    let setup = HexSetup {
        lens_on: Some(0),
        ..HexSetup::field()
    };
    let mut f = hex_scene(setup, &pan, &seen);
    rig.frame(vec![], &mut f);

    // 1. Восточный сосед: точка в его плитке и в картинке A, вне прямоугольника A.
    let p = EMPTY + Vec2::new(SQRT_3 * 0.5 * HEX_S + 4.0, 0.0);
    assert!(
        hex_contains(EMPTY, HEX_S * PICTURE * LENS, p),
        "внутри картинки A"
    );
    assert!(
        !cell_bounds(0, Vec2::ZERO).contains(p),
        "вне прямоугольника A"
    );
    assert_eq!(resolve_hex(p, Vec2::ZERO), Some(2));
    let _ = click_at(&rig, &mut f, p);
    {
        let s = seen.borrow();
        assert_eq!(s.clicked, [2], "клик у B, картинка A его не крадёт");
        assert!(!s.canvas_clicked);
    }

    // 2. Угол: точка в плитке СВ-соседа, в прямоугольниках A и СВ.
    let corner = EMPTY + Vec2::new(15.0, -20.0);
    assert!(
        cell_bounds(0, Vec2::ZERO).contains(corner) && cell_bounds(1, Vec2::ZERO).contains(corner)
    );
    assert_eq!(resolve_hex(corner, Vec2::ZERO), Some(1));
    *seen.borrow_mut() = HexSeen::default();
    let _ = click_at(&rig, &mut f, corner);
    assert_eq!(
        seen.borrow().clicked,
        [1],
        "egui: последний зарегистрированный"
    );

    // 3. Точка в плитке A, но и в прямоугольнике СВ: egui называет СВ (выше
    //    по регистрации), `resolve` — A. Фильтр `resolve` обязателен.
    let in_a = EMPTY + Vec2::new(15.0, -14.0);
    assert!(cell_bounds(1, Vec2::ZERO).contains(in_a));
    assert_eq!(resolve_hex(in_a, Vec2::ZERO), Some(0));
    *seen.borrow_mut() = HexSeen::default();
    let _ = click_at(&rig, &mut f, in_a);
    let s = seen.borrow();
    assert_eq!(s.clicked, [1], "egui назвал соседа");
    let target = s
        .click_pos
        .first()
        .and_then(|&p| resolve_hex(p, Vec2::ZERO));
    assert_eq!(target, Some(0), "фильтр resolve отдаёт клик A");
}

/// Сдвиг клеток между кадрами (анимация `pan`): egui решает нажатие по
/// прямоугольникам **прошлого** прохода — по картинке, которую пользователь
/// видел в момент нажатия. «Свежие» формы кадра нажатия называют другую
/// клетку: фильтр `resolve` должен брать сдвиг прошлого (показанного)
/// прохода, а не свежий.
#[test]
fn s2_rect_moved_between_frames_hit_uses_previous_pass() {
    let (rig, pan, seen) = hex_state();
    let mut f = hex_scene(HexSetup::field(), &pan, &seen);
    let shift = Vec2::new(30.0, 0.0);
    let p = cell_center(0, shift);
    assert_eq!(
        resolve_hex(p, Vec2::ZERO),
        Some(2),
        "в показанном кадре там B"
    );
    assert_eq!(resolve_hex(p, shift), Some(0), "в свежем кадре там A");

    // Нажатие в кадре сдвига, отпускание в следующем.
    rig.frame(vec![Event::PointerMoved(Pos2::new(50.0, 50.0))], &mut f);
    pan.set(shift);
    rig.frame(ev::press(p, M), &mut f);
    rig.frame(ev::release(p, M), &mut f);
    assert_eq!(
        seen.borrow().clicked,
        [2],
        "egui: прямоугольники прошлого прохода"
    );

    // Клик целиком в кадре сдвига — то же.
    pan.set(Vec2::ZERO);
    rig.settle(2, &mut f);
    *seen.borrow_mut() = HexSeen::default();
    pan.set(shift);
    rig.frame(ev::click(p, M), &mut f);
    assert_eq!(seen.borrow().clicked, [2]);
}

/// `set_state` по `resolve` неподвижных плиток: над увеличенной картинкой вне
/// всех прямоугольников регистрации `is_pointer_over_egui` ложен и клик
/// уходит миру; над плиткой — истинен.
#[test]
fn s2_set_state_hot_rect_is_hit_rect_not_picture() {
    let (rig, pan, seen) = hex_state();
    let setup = HexSetup {
        lens_on: Some(2),
        ..HexSetup::field()
    };
    let mut f = hex_scene(setup, &pan, &seen);
    let outside = Pos2::new(cell_bounds(2, Vec2::ZERO).max.x + 5.0, EMPTY.y);
    assert!(hex_contains(
        cell_center(2, Vec2::ZERO),
        HEX_S * PICTURE * LENS,
        outside
    ));
    assert!((0..CELLS).all(|i| !cell_bounds(i, Vec2::ZERO).contains(outside)));

    let mut probe = |p: Pos2| {
        rig.frame(vec![], &mut f);
        rig.frame(vec![Event::PointerMoved(p)], &mut f);
        let ctx = rig.ctx();
        (ctx.is_pointer_over_egui(), ctx.egui_wants_pointer_input())
    };
    assert_eq!(probe(outside), (false, false), "картинка вне хита");
    assert_eq!(probe(cell_center(2, Vec2::ZERO)), (true, true), "плитка");
    rig.frame(ev::click(outside, M), &mut f);
    let s = seen.borrow();
    assert!(s.canvas_clicked && s.clicked.is_empty(), "клик ушёл миру");
}

// ---------------------------------------------------------------------------
// (б) Тяга против клика.

fn max_click_dist(rig: &Rig) -> f32 {
    rig.ctx().options(|o| o.input_options.max_click_dist)
}

/// Нажатие на соту и сдвиг на `max_click_dist − 1` — клик, не тяга.
#[test]
fn s2_press_on_node_move_below_click_dist_is_click_not_pan() {
    let (rig, pan, seen) = hex_state();
    let mut f = hex_scene(HexSetup::pan(), &pan, &seen);
    rig.frame(vec![], &mut f);
    let d = max_click_dist(&rig);
    assert_eq!(d, 6.0, "InputOptions::max_click_dist");
    let p = cell_center(2, Vec2::ZERO);
    rig.drag(p, p + Vec2::new(d - 1.0, 0.0), 5, M, &mut f);
    let s = seen.borrow();
    assert_eq!(s.clicked, [2]);
    assert!(s.dragged.is_empty(), "тяги нет");
    assert!(!s.area_dragged && !s.area_clicked && !s.canvas_dragged && !s.canvas_clicked);
}

/// Сдвиг на `max_click_dist + 1` — тяга соты без клика. Тяга решается в
/// кадре, где расстояние от нажатия впервые больше порога; `drag_delta`
/// кадров до решения потерян — сдвиг поля считать от точки нажатия
/// (`total_drag_delta`).
#[test]
fn s2_press_on_node_move_beyond_click_dist_is_drag_not_click() {
    let (rig, pan, seen) = hex_state();
    let mut f = hex_scene(HexSetup::pan(), &pan, &seen);
    rig.frame(vec![], &mut f);
    let d = max_click_dist(&rig);
    let p = cell_center(2, Vec2::ZERO);
    let to = p + Vec2::new(d + 1.0, 0.0);
    rig.frame(ev::press(p, M), &mut f);
    for k in 1..=7 {
        rig.frame(
            vec![Event::PointerMoved(p + Vec2::new(k as f32, 0.0))],
            &mut f,
        );
    }
    {
        let s = seen.borrow();
        assert_eq!(s.dragged, [2], "тяга у соты");
        let at = s.drag_started_dist.expect("drag_started");
        assert!(at > d, "тяга решена после порога: {at}");
        assert_eq!(
            s.drag_delta_sum,
            Vec2::new(1.0, 0.0),
            "сумма drag_delta — только кадр решения"
        );
        assert_eq!(
            s.total_drag,
            Some(Vec2::new(d + 1.0, 0.0)),
            "total_drag_delta — от нажатия"
        );
    }
    rig.frame(ev::release(to, M), &mut f);
    let s = seen.borrow();
    assert!(s.clicked.is_empty(), "клика нет");
    assert!(
        !s.area_dragged && !s.canvas_dragged,
        "площадь и мир тяги не получили"
    );
}

/// Нажатие у края соты с уходом из её прямоугольника в пределах
/// `max_click_dist`: egui решает тягу сразу (указатель вне виджета,
/// interaction.rs:197–217) и при отпускании **ещё и** кликает. Отсюда
/// условие R5 «и указатель дальше `max_click_dist`», а не голый `dragged()`.
#[test]
fn s2_press_near_edge_leaving_rect_within_click_dist_is_drag_and_click() {
    let (rig, pan, seen) = hex_state();
    let mut f = hex_scene(HexSetup::pan(), &pan, &seen);
    rig.frame(vec![], &mut f);
    // Восточный край восточной соты: снаружи — площадь.
    let edge = Pos2::new(cell_bounds(2, Vec2::ZERO).max.x - 1.0, EMPTY.y);
    rig.drag(edge, edge + Vec2::new(3.0, 0.0), 3, M, &mut f);
    let s = seen.borrow();
    assert_eq!(s.dragged, [2], "тяга решена по уходу из прямоугольника");
    assert_eq!(s.clicked, [2], "и клик тоже");
    assert!(!s.area_dragged && !s.area_clicked);
}

/// Неподвижное удержание дольше `max_click_duration` (0,8 с): мышью egui
/// решает тягу по времени, сдвиг 0, клика нет (R5: тяга требует
/// расстояния). Пальцем то же удержание — `long_touched` (контекстное
/// меню), цели нажатия сняты, последующее движение тягу не начинает.
#[test]
fn s2_long_still_hold_is_drag_by_time_but_not_moved() {
    let (rig, pan, seen) = hex_state();
    let mut f = hex_scene(HexSetup::pan(), &pan, &seen);
    rig.frame(vec![], &mut f);
    let p = cell_center(2, Vec2::ZERO);
    rig.frame(ev::press(p, M), &mut f);
    for _ in 0..4 {
        rig.frame_dt(0.3, vec![], &mut f);
    }
    {
        let s = seen.borrow();
        assert_eq!(s.dragged, [2], "тяга по времени");
        assert_eq!(s.total_drag, Some(Vec2::ZERO), "без сдвига");
    }
    rig.frame(ev::release(p, M), &mut f);
    assert!(seen.borrow().clicked.is_empty(), "клика нет");

    // Палец.
    *seen.borrow_mut() = HexSeen::default();
    rig.settle(2, &mut f);
    rig.frame(
        vec![
            touch(TouchPhase::Start, p),
            Event::PointerMoved(p),
            ev::pointer_button(p, PointerButton::Primary, true, M),
        ],
        &mut f,
    );
    for _ in 0..4 {
        rig.frame_dt(0.3, vec![touch(TouchPhase::Move, p)], &mut f);
    }
    for k in 1..=5 {
        let q = p + Vec2::new(4.0 * k as f32, 0.0);
        rig.frame(
            vec![touch(TouchPhase::Move, q), Event::PointerMoved(q)],
            &mut f,
        );
    }
    let q = p + Vec2::new(20.0, 0.0);
    rig.frame(
        vec![
            touch(TouchPhase::End, q),
            ev::pointer_button(q, PointerButton::Primary, false, M),
            Event::PointerGone,
        ],
        &mut f,
    );
    let s = seen.borrow();
    assert_eq!(s.long_touched, [2], "долгое касание");
    assert!(s.dragged.is_empty(), "тяги нет: цели нажатия сняты");
    assert!(s.clicked.is_empty() && !s.area_dragged && !s.canvas_dragged);
}

/// Двойной клик по пустому месту площади получает площадь; по соте — сота.
#[test]
fn s2_double_click_on_area_reaches_area_not_node() {
    let (rig, pan, seen) = hex_state();
    let mut f = hex_scene(HexSetup::pan(), &pan, &seen);
    rig.frame(vec![], &mut f);
    rig.frame(ev::double_click(AREA_SPOT, M), &mut f);
    {
        let s = seen.borrow();
        assert!(s.area_double, "площадь");
        assert!(s.double.is_empty() && s.clicked.is_empty() && !s.canvas_clicked);
    }
    *seen.borrow_mut() = HexSeen::default();
    rig.frame_dt(1.0, vec![], &mut f);
    rig.frame(ev::double_click(cell_center(2, Vec2::ZERO), M), &mut f);
    let s = seen.borrow();
    assert_eq!(s.double, [2]);
    assert!(!s.area_double);
}

/// В слое HUD площадь `CLICK | DRAG` забирает тягу и клик у мира.
#[test]
fn s2_area_drag_blocks_canvas_in_hud_layer() {
    let (rig, pan, seen) = hex_state();
    let mut f = hex_scene(HexSetup::pan(), &pan, &seen);
    rig.frame(vec![], &mut f);
    rig.drag(AREA_SPOT, AREA_SPOT + Vec2::new(40.0, 0.0), 4, M, &mut f);
    rig.frame(ev::click(AREA_SPOT, M), &mut f);
    let s = seen.borrow();
    assert!(s.area_dragged && s.area_clicked);
    assert!(!s.canvas_dragged && !s.canvas_clicked);
}

/// `show_in` (тот же слой, что и холст): площадь, зарегистрированная после
/// холста, сверху и получает клик и тягу; холст при этом
/// `contains_pointer` (слой не отсекается) — мир вида `Scene` получит
/// колесо, см. `s2_wheel_over_area_and_over_node`.
#[test]
fn s2_area_in_same_layer_click_goes_to() {
    let (rig, pan, seen) = hex_state();
    let setup = HexSetup {
        same_layer: true,
        ..HexSetup::pan()
    };
    let mut f = hex_scene(setup, &pan, &seen);
    rig.frame(vec![], &mut f);
    rig.frame(ev::click(AREA_SPOT, M), &mut f);
    rig.drag(AREA_SPOT, AREA_SPOT + Vec2::new(40.0, 0.0), 4, M, &mut f);
    rig.frame(ev::click(cell_center(0, Vec2::ZERO), M), &mut f);
    rig.frame(vec![Event::PointerMoved(AREA_SPOT)], &mut f);
    rig.frame(vec![], &mut f);
    let s = seen.borrow();
    assert!(s.area_clicked && s.area_dragged, "клик и тяга — площади");
    assert_eq!(s.clicked, [0], "сота над площадью");
    assert!(
        !s.canvas_clicked && !s.canvas_dragged,
        "холст ничего не получил"
    );
    assert!(s.canvas_contains_pointer, "но указатель «над» холстом");
}

/// Во время тяги с соты соседи не наведены (наведён только тянущийся,
/// interaction.rs:257–262); `contains_pointer` у соседа под курсором истинен.
#[test]
fn s2_other_widgets_not_hovered_while_dragging() {
    let (rig, pan, seen) = hex_state();
    let mut f = hex_scene(HexSetup::pan(), &pan, &seen);
    rig.frame(vec![], &mut f);
    let (from, to) = (cell_center(2, Vec2::ZERO), cell_center(0, Vec2::ZERO));
    rig.frame(ev::press(from, M), &mut f);
    for k in 1..=6 {
        let p = from + (to - from) * (k as f32 / 6.0);
        rig.frame(vec![Event::PointerMoved(p)], &mut f);
    }
    rig.frame(vec![], &mut f);
    {
        let s = seen.borrow();
        assert_eq!(s.dragged, [2]);
        assert!(s.hovered[2], "тянущийся наведён");
        assert!(!s.hovered[0], "сосед под курсором не наведён");
        assert!(s.contains[0], "…хотя содержит указатель");
        assert!((0..CELLS).filter(|&i| i != 2).all(|i| !s.hovered[i]));
        assert!(!s.area_hovered);
    }
    rig.frame(ev::release(to, M), &mut f);
    rig.frame(vec![Event::PointerMoved(to)], &mut f);
    rig.frame(vec![], &mut f);
    let s = seen.borrow();
    assert!(
        s.hovered[0] && !s.hovered[2],
        "после отпускания наведение вернулось"
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum World {
    Scroll,
    Scene,
}

/// Сдвинулся ли мир под панелью от колеса в `at`. `consume` — панель гасит
/// колесо над квадратом (`input_mut`); имеет смысл в том же слое.
fn world_moved_by_wheel(world: World, setup: HexSetup, at: Pos2, consume: bool) -> bool {
    let rig = rig();
    let pan = Cell::new(Vec2::ZERO);
    let seen = RefCell::new(HexSeen::default());
    let setup = HexSetup {
        canvas: false,
        ..setup
    };
    let mut panel = hex_scene(setup, &pan, &seen);
    let offset = Cell::new(0.0f32);
    let scene_rect = Cell::new(Rect::from_min_size(Pos2::ZERO, Vec2::splat(400.0)));
    let mut body = move |ui: &mut Ui| {
        panel(ui);
        if consume && ui.rect_contains_pointer(SQUARE) {
            ui.ctx().input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
        }
    };
    let mut f = |ui: &mut Ui| match world {
        World::Scroll => {
            let out = ScrollArea::vertical().id_salt("s2_scroll").show(ui, |ui| {
                if setup.same_layer {
                    body(ui);
                }
                ui.allocate_exact_size(Vec2::new(380.0, 4000.0), Sense::hover());
            });
            offset.set(out.state.clamped_offset().y);
            if !setup.same_layer {
                body(ui);
            }
        }
        World::Scene => {
            // `show_in` в мире `Scene` — панель внутри её содержимого (тот
            // же слой, что и виджет панорамы `Scene`).
            let mut r = scene_rect.get();
            let _ = egui::Scene::new().show(ui, &mut r, |ui| {
                ui.label("мир");
                if setup.same_layer {
                    body(ui);
                }
            });
            scene_rect.set(r);
            if !setup.same_layer {
                body(ui);
            }
        }
    };
    rig.settle(3, &mut f);
    rig.frame(vec![Event::PointerMoved(at)], &mut f);
    let before = (offset.get(), scene_rect.get());
    rig.frame(
        vec![
            Event::PointerMoved(at),
            ev::wheel(Vec2::new(0.0, -120.0), M),
        ],
        &mut f,
    );
    rig.settle(10, &mut f);
    (offset.get(), scene_rect.get()) != before
}

/// Куда уходит колесо над площадью и над сотой при `pan(true)`.
#[test]
fn s2_wheel_over_area_and_over_node() {
    let node = cell_center(2, Vec2::ZERO);
    let away = Pos2::new(50.0, 350.0);
    for world in [World::Scroll, World::Scene] {
        // HUD, set_state = квадрат (рецепт pan(true)): колесо миру не идёт.
        for at in [AREA_SPOT, node] {
            assert!(
                !world_moved_by_wheel(world, HexSetup::pan(), at, false),
                "{world:?} {at:?}: квадрат"
            );
        }
        // Контроль: вне квадрата мир крутится.
        assert!(
            world_moved_by_wheel(world, HexSetup::pan(), away, false),
            "{world:?}: вне"
        );
    }
    // HUD с set_state по соте (рецепт этапа 1) при площади: над пустым
    // местом площади ScrollArea крутится (layer_id_at видит фон), Scene —
    // нет (площадь отсекает слой мира). Несогласованно → при pan(true)
    // set_state = квадрат.
    let hot = HexSetup {
        state: HexState::Hot,
        ..HexSetup::pan()
    };
    assert!(
        world_moved_by_wheel(World::Scroll, hot, AREA_SPOT, false),
        "утечка в ScrollArea"
    );
    assert!(!world_moved_by_wheel(World::Scene, hot, AREA_SPOT, false));
    // show_in (тот же слой): колесо над площадью и над сотой уходит и
    // родительской ScrollArea, и Scene-соседу.
    let same = HexSetup {
        same_layer: true,
        ..HexSetup::pan()
    };
    for at in [AREA_SPOT, node] {
        assert!(
            world_moved_by_wheel(World::Scroll, same, at, false),
            "show_in ScrollArea {at:?}"
        );
        assert!(
            world_moved_by_wheel(World::Scene, same, at, false),
            "show_in Scene {at:?}"
        );
    }
    // Погасить колесо над квадратом (`input_mut`) спасает от родительской
    // ScrollArea (она читает ввод после содержимого), но не от Scene (её
    // `register_pan_and_zoom` идёт раньше панели).
    assert!(
        !world_moved_by_wheel(World::Scroll, same, AREA_SPOT, true),
        "погашено"
    );
    assert!(
        world_moved_by_wheel(World::Scene, same, AREA_SPOT, true),
        "Scene раньше панели"
    );
}

// ---------------------------------------------------------------------------
// (в) Попадание в шестигранник под преобразованием слоя и дробным `ppp`.

/// Центр поля в координатах слоя и преобразование слоя HUD (×1,5 и сдвиг):
/// на экране центр поля — (190, 180), клетка `S = 36` pt.
const T_LOCAL_C: Pos2 = Pos2::new(80.0, 80.0);

fn layer_t() -> TSTransform {
    TSTransform {
        scaling: 1.5,
        translation: Vec2::new(70.0, 60.0),
    }
}

fn local_center(i: usize) -> Pos2 {
    axial_at(T_LOCAL_C, HEX_S, i)
}

/// `resolve` движка в координатах слоя.
fn resolve_local(p: Pos2) -> Option<usize> {
    (0..CELLS).find(|&i| hex_contains(local_center(i), HEX_S, p))
}

fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// Оракул в экранных координатах: шестиугольники — образы вершин под
/// преобразованием, «внутри» — по полуплоскостям всех шести рёбер; второе
/// число — расстояние до ближайшего ребра любой клетки.
fn oracle_global(t: TSTransform, p: Pos2) -> (Option<usize>, f32) {
    let mut hit = None;
    let mut dist = f32::INFINITY;
    for i in 0..CELLS {
        let v = hex_points(local_center(i), HEX_S).map(|v| t * v);
        let mut inside = true;
        for k in 0..6 {
            let (a, b) = (v[k], v[(k + 1) % 6]);
            let (e, d) = (b - a, p - a);
            inside &= e.x * d.y - e.y * d.x >= 0.0;
            dist = dist.min(seg_dist(p, a, b));
        }
        if inside && hit.is_none() {
            hit = Some(i);
        }
    }
    (hit, dist)
}

#[derive(Default)]
struct TSeen {
    contains: [bool; CELLS],
    hover_pos: [Option<Pos2>; CELLS],
}

/// Слой HUD с преобразованием; клетки регистрируются в координатах слоя,
/// `set_state` — прямоугольник клетки под курсором (тоже в координатах
/// слоя; `Areas::layer_id_at` сам переводит его на экран,
/// memory/mod.rs:1294–1298).
fn transformed_hex_scene(seen: &RefCell<TSeen>) -> impl FnMut(&mut Ui) + '_ {
    move |ui: &mut Ui| {
        let ctx = ui.ctx().clone();
        ctx.set_transform_layer(hud_layer(), layer_t());
        let _ = show_hud(&ctx, hud_layer(), |hud| {
            let mut s = seen.borrow_mut();
            for i in 0..CELLS {
                let r = hud.interact(hex_bounds(local_center(i), HEX_S), cell_id(i), node_sense());
                s.contains[i] = r.contains_pointer();
                s.hover_pos[i] = r.hover_pos();
            }
        });
        let from_global = ctx.layer_transform_from_global(hud_layer());
        let hot = hover_pos(&ctx)
            .zip(from_global)
            .and_then(|(p, t)| resolve_local(t * p))
            .map(|i| hex_bounds(local_center(i), HEX_S));
        set_hud_state(&ctx, hud_layer(), hot);
    }
}

/// Проверка при `ppp`: (1) плотная сетка полупикселей по всему полю —
/// `resolve` в координатах слоя (через обратное преобразование, взятое у
/// egui) совпадает с оракулом вне полосы ±0,5 px у рёбер; (2) кадры с
/// указателем в центрах пикселей — `InputState` отдаёт экранную точку
/// (egui сам **не** переводит), `Response::hover_pos` — точку слоя
/// (response.rs:629–639), клетка оракула `contains_pointer`,
/// `is_pointer_over_egui` — ровно над сотами.
fn sweep_hex_under_transform(ppp: f32) -> (usize, usize) {
    let rig = rig();
    rig.ctx().set_pixels_per_point(ppp);
    let seen = RefCell::new(TSeen::default());
    let mut f = transformed_hex_scene(&seen);
    rig.settle(3, &mut f);
    assert_eq!(rig.ctx().pixels_per_point(), ppp);
    let t = layer_t();
    let from_global = rig
        .ctx()
        .layer_transform_from_global(hud_layer())
        .expect("преобразование слоя");
    assert_eq!(from_global, t.inverse());
    let band = 0.5 / ppp;

    // (1) Плотная сетка: шаг полпикселя по ограничивающему прямоугольнику поля.
    let field = (0..CELLS)
        .map(|i| t * hex_bounds(local_center(i), HEX_S))
        .fold(Rect::NOTHING, |a, b| a.union(b))
        .expand(4.0);
    let step = 0.5 / ppp;
    let (mut checked, mut y) = (0usize, field.min.y);
    while y <= field.max.y {
        let mut x = field.min.x;
        while x <= field.max.x {
            let p = Pos2::new(x, y);
            let (oracle, dist) = oracle_global(t, p);
            if dist >= band {
                assert_eq!(resolve_local(from_global * p), oracle, "ppp={ppp} p={p:?}");
                checked += 1;
            }
            x += step;
        }
        y += step;
    }

    // (2) Кадры: центры пикселей с шагом ~1,5 pt в окне вокруг центра поля.
    let center = t * T_LOCAL_C;
    let px = 1.0 / ppp;
    let stride = (1.5 / px).round().max(1.0) * px;
    let mut frames = 0usize;
    let mut y = center.y - 45.0;
    while y <= center.y + 45.0 {
        let mut x = center.x - 45.0;
        while x <= center.x + 45.0 {
            // Центр пикселя, как его отдаёт бэкенд: (i + 0,5) / ppp.
            let p = Pos2::new(((x / px).floor() + 0.5) * px, ((y / px).floor() + 0.5) * px);
            rig.frame(vec![Event::PointerMoved(p)], &mut f);
            frames += 1;
            let ctx = rig.ctx();
            assert_eq!(hover_pos(ctx), Some(p), "InputState — экранные координаты");
            let (oracle, dist) = oracle_global(t, p);
            let local = from_global * p;
            let s = seen.borrow();
            for i in 0..CELLS {
                if let Some(h) = s.hover_pos[i] {
                    assert!(
                        h.distance(local) < 1e-3,
                        "hover_pos в координатах слоя: {h:?} / {local:?}"
                    );
                }
            }
            if dist >= band {
                assert_eq!(resolve_local(local), oracle, "ppp={ppp} p={p:?}");
                if let Some(i) = oracle {
                    assert!(
                        s.contains[i],
                        "ppp={ppp} p={p:?}: клетка {i} содержит указатель"
                    );
                }
                assert_eq!(
                    ctx.is_pointer_over_egui(),
                    oracle.is_some(),
                    "ppp={ppp} p={p:?}: set_state в координатах слоя"
                );
            }
            x += stride;
        }
        y += stride;
    }
    (checked, frames)
}

/// Слой HUD ×1,5 со сдвигом: попадание в шестигранник по обратному
/// преобразованию совпадает с оракулом. `TSTransform` egui 0.37 — только
/// масштаб и сдвиг (ts_transform.rs:11–17): вращения слоёв нет, шестигранник
/// всегда острием вверх (разбор без `..` упадёт при сборке, если поле
/// вращения появится).
#[test]
fn s2_hex_hit_under_layer_transform_matches_oracle() {
    let TSTransform {
        scaling,
        translation,
    } = layer_t();
    assert_eq!((scaling, translation), (1.5, Vec2::new(70.0, 60.0)));
    let (checked, frames) = sweep_hex_under_transform(1.0);
    println!("s2 transform ppp=1: точек сетки {checked}, кадров {frames}");
    assert!(checked > 100_000 && frames > 2_000);
}

#[test]
fn s2_hex_hit_at_fractional_pixels_per_point() {
    for ppp in [1.25, 1.5, 2.0] {
        let (checked, frames) = sweep_hex_under_transform(ppp);
        println!("s2 transform ppp={ppp}: точек сетки {checked}, кадров {frames}");
        assert!(checked > 100_000 && frames > 2_000);
    }
}

// ---------------------------------------------------------------------------
// (г) Невидимый фокус-хаб `HexField`.

/// Хаб `click() | DRAG` (фокусируемый) на прямоугольнике центральной клетки,
/// зарегистрирован раньше клетки `CLICK | DRAG`: мышь — клетке (при равных
/// прямоугольниках egui берёт последнего, hit_test.rs:430), Tab — хабу,
/// Enter и Space — `clicked()` хаба (context.rs:1758–1765); дерево
/// AccessKit валидно.
#[test]
fn s2_focus_hub_under_center_cell_click_goes_to_cell() {
    let rig = Rig::new([400.0, 400.0]).with_accesskit().warmed_up();
    let hub = Id::unique("s2_focus_hub");
    let hub_clicked = Cell::new(0u32);
    let cells = RefCell::new(Vec::<usize>::new());
    let f = |ui: &mut Ui| {
        let ctx = ui.ctx().clone();
        let hud = Ui::new(
            ctx.clone(),
            hud_layer().id,
            UiBuilder::new()
                .layer_id(hud_layer())
                .max_rect(ctx.content_rect())
                .accessibility_role(Role::Toolbar)
                .accessibility_label("Соты"),
        );
        let h = hud.interact(
            cell_bounds(0, Vec2::ZERO),
            hub,
            Sense::click() | Sense::DRAG,
        );
        h.widget_info(|| WidgetInfo::labeled(Role::Group, true, "Поле"));
        if h.gained_focus() {
            ctx.request_repaint();
        }
        if h.has_focus() {
            hud.memory_mut(|m| m.set_focus_lock_filter(hub, FILTER));
        }
        if h.clicked() {
            hub_clicked.set(hub_clicked.get() + 1);
        }
        for i in 0..CELLS {
            let r = hud.interact(cell_bounds(i, Vec2::ZERO), cell_id(i), node_sense());
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Сота {i}")));
            if r.clicked() {
                cells.borrow_mut().push(i);
            }
        }
        let hot = hover_pos(&ctx)
            .and_then(|p| resolve_hex(p, Vec2::ZERO))
            .map(|i| cell_bounds(i, Vec2::ZERO));
        set_hud_state(&ctx, hud_layer(), hot);
    };
    rig.frame(vec![], f);
    rig.frame(ev::click(EMPTY, M), f);
    assert_eq!(*cells.borrow(), [0], "мышь — клетке");
    assert_eq!(hub_clicked.get(), 0);
    assert_eq!(focused(&rig), None, "клик фокуса не даёт");

    rig.frame(ev::key(Key::Tab, M), f);
    rig.frame(vec![], f);
    assert_eq!(focused(&rig), Some(hub), "Tab — хабу");
    rig.frame(ev::key(Key::Enter, M), f);
    assert_eq!(hub_clicked.get(), 1, "Enter — clicked() хаба");
    rig.frame(ev::key(Key::Space, M), f);
    assert_eq!(hub_clicked.get(), 2, "Space — тоже");
    assert_eq!(*cells.borrow(), [0], "клетке Enter не достался");

    // Клик мышью по клетке при хабе в фокусе — клетке; хаб фокус теряет:
    // нажатие не над ним (наведена клетка сверху), `surrender_focus_on`
    // по умолчанию — нажатия (context.rs:1843–1852).
    rig.frame(ev::click(EMPTY, M), f);
    assert_eq!(*cells.borrow(), [0, 0]);
    assert_eq!(hub_clicked.get(), 2);
    assert_eq!(focused(&rig), None, "клик по клетке снял фокус с хаба");

    let out = rig.frame(vec![], f);
    let (_root, parent) = parents(&out);
    let hud_node = hud_layer().id.accesskit_id();
    assert_eq!(
        parent[&hub.accesskit_id()],
        hud_node,
        "хаб — ребёнок корня HUD"
    );
    for i in 0..CELLS {
        assert_eq!(parent[&cell_id(i).accesskit_id()], hud_node);
    }
    assert_eq!(node_by_id(&out, hub).map(|n| n.role()), Some(Role::Group));
}

// ---------------------------------------------------------------------------
// (д) Рисование сот без аллокаций на соту.

/// Счётчик выделений **текущего потока**: тесты этого файла идут
/// параллельно, глобальный счётчик ловил бы чужие кадры. `thread_local!` с
/// `const`-инициализацией и без `Drop` память не выделяет.
mod alloc_count {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static ON: Cell<bool> = const { Cell::new(false) };
        static CALLS: Cell<u64> = const { Cell::new(0) };
    }

    fn bump() {
        if ON.try_with(Cell::get).unwrap_or(false) {
            let _ = CALLS.try_with(|c| c.set(c.get() + 1));
        }
    }

    pub struct Counter;

    // SAFETY: аргументы, владение и выравнивание без изменений передаются
    // System; счётчики — поточные `Cell` без выделений и деструкторов.
    #[allow(unsafe_code)]
    unsafe impl GlobalAlloc for Counter {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            bump();
            // SAFETY: `layout` от вызывающего, контракт `GlobalAlloc::alloc` тот же.
            unsafe { System.alloc(layout) }
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            // SAFETY: `ptr` выделен этим же аллокатором (то есть System) с `layout`.
            unsafe { System.dealloc(ptr, layout) }
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            bump();
            // SAFETY: `ptr`/`layout` — от System через этот аллокатор, `new_size`
            // проверен вызывающим по контракту `GlobalAlloc::realloc`.
            unsafe { System.realloc(ptr, layout, new_size) }
        }
    }

    /// Число выделений (и перевыделений) этого потока внутри `f`.
    pub fn count<R>(f: impl FnOnce() -> R) -> (R, u64) {
        CALLS.with(|c| c.set(0));
        ON.with(|o| o.set(true));
        let r = f();
        ON.with(|o| o.set(false));
        (r, CALLS.with(Cell::get))
    }
}

#[global_allocator]
static GLOBAL: alloc_count::Counter = alloc_count::Counter;

const HEX_STROKE: Color32 = Color32::from_rgb(61, 62, 63);

fn hex_grid(n: usize) -> Vec<Pos2> {
    (0..n)
        .map(|k| Pos2::new(40.0 + 45.0 * (k % 7) as f32, 40.0 + 48.0 * (k / 7) as f32))
        .collect()
}

fn hex_stroke(ppp: f32) -> PathStroke {
    PathStroke {
        width: 1.0 / ppp,
        color: ColorMode::Solid(HEX_STROKE),
        kind: StrokeKind::Inside,
    }
}

/// Вершин и треугольников на соту (заливка + контур внутри, с растушёвкой).
fn hex_mesh_per_cell(feathering: f32, stroke: &PathStroke) -> (usize, usize) {
    let (mut path, mut mesh) = (Path::default(), Mesh::default());
    path.add_line_loop(&hex_points(Pos2::new(50.0, 50.0), HEX_S * PICTURE));
    path.fill_and_stroke(feathering, HUD_FILL, stroke, &mut mesh);
    (mesh.vertices.len(), mesh.indices.len() / 3)
}

/// R15: все соты — в один `Mesh` кадра через переиспользуемый `Path`.
fn paint_hexes_one_mesh(
    painter: &egui::Painter,
    path: &mut Path,
    centers: &[Pos2],
    per_cell: (usize, usize),
    feathering: f32,
    stroke: &PathStroke,
) {
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(centers.len() * per_cell.0);
    mesh.reserve_triangles(centers.len() * per_cell.1);
    for &c in centers {
        path.clear();
        path.add_line_loop(&hex_points(c, HEX_S * PICTURE));
        path.fill_and_stroke(feathering, HUD_FILL, stroke, &mut mesh);
    }
    debug_assert_eq!(mesh.vertices.len(), centers.len() * per_cell.0);
    painter.add(Shape::mesh(mesh));
}

/// Для сравнения: `PathShape::convex_polygon` на соту.
fn paint_hexes_polygons(painter: &egui::Painter, centers: &[Pos2], stroke: &PathStroke) {
    for &c in centers {
        painter.add(Shape::convex_polygon(
            hex_points(c, HEX_S * PICTURE).to_vec(),
            HUD_FILL,
            stroke.clone(),
        ));
    }
}

/// Выделения за кадр: (рисование сот, кадр egui целиком + тесселяция).
fn hex_paint_allocs(n: usize, one_mesh: bool) -> (u64, u64) {
    let rig = rig();
    let centers = hex_grid(n);
    let path = RefCell::new(Path::default());
    let draw = Cell::new(0u64);
    // Счётчик не вложенный: рисование меряется только вне замера кадра.
    let measure_draw = Cell::new(true);
    let mut f = |ui: &mut Ui| {
        let ppp = ui.ctx().pixels_per_point();
        let feathering = 1.0 / ppp;
        let stroke = hex_stroke(ppp);
        let per_cell = hex_mesh_per_cell(feathering, &stroke);
        let painter = ui.painter();
        let paint = || {
            if one_mesh {
                paint_hexes_one_mesh(
                    painter,
                    &mut path.borrow_mut(),
                    &centers,
                    per_cell,
                    feathering,
                    &stroke,
                );
            } else {
                paint_hexes_polygons(painter, &centers, &stroke);
            }
        };
        if measure_draw.get() {
            draw.set(alloc_count::count(paint).1);
        } else {
            paint();
        }
    };
    for _ in 0..5 {
        let out = rig.frame(vec![], &mut f);
        let _ = rig.ctx().tessellate(out.shapes, 1.0);
    }
    measure_draw.set(false);
    let (_, whole) = alloc_count::count(|| {
        let out = rig.frame(vec![], &mut f);
        rig.ctx().tessellate(out.shapes, 1.0).len()
    });
    (draw.get(), whole)
}

/// R15: заливка и контур 12 и 49 сот в один `Mesh` через переиспользуемый
/// `epaint::tessellator::Path` — число выделений рисования за кадр не
/// зависит от числа сот (вершины и индексы сетки + `Arc` фигуры).
/// `convex_polygon` на соту — `Vec` точек на каждую.
#[test]
fn s2_hex_mesh_via_reused_path_allocs_constant() {
    let (m12, w12) = hex_paint_allocs(12, true);
    let (m49, w49) = hex_paint_allocs(49, true);
    let (p12, pw12) = hex_paint_allocs(12, false);
    let (p49, pw49) = hex_paint_allocs(49, false);
    println!(
        "s2 alloc: один Mesh — рисование {m12}/{m49}, кадр+тесселяция {w12}/{w49}; \
         convex_polygon — рисование {p12}/{p49}, кадр+тесселяция {pw12}/{pw49} (12/49 сот)"
    );
    assert_eq!(m12, m49, "рисование одним Mesh не растёт с числом сот");
    assert!(m49 <= 3, "Mesh: вершины, индексы, Arc фигуры — {m49}");
    assert!(p49 >= p12 + 37, "convex_polygon — выделение на соту");
    assert_eq!(w12, w49, "кадр целиком с тесселяцией тоже не растёт");
    assert!(pw49 > pw12, "у convex_polygon кадр растёт");
}
