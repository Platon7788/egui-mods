//! Спайк этапа 0: допущения §7.9 спецификации egui-radial на настоящем
//! egui 0.37, без виджета — голый egui-код. Каждый тест утверждает
//! **наблюдаемое** поведение и остаётся стражем регрессии: если egui
//! изменит хит-тест, слои или фокус, тест упадёт раньше виджета.
//! Итоги и разбор механизмов — `docs/RADIAL-SPIKE.md`.
//!
//! Сцена: экран 400 × 400, квадрат панели 100..300, четыре узла 40 × 40 по
//! сторонам света вокруг центра (200, 200); центр — пустое место панели.
//! Тесты `s2_*` — спайк этапа 2 (соты), `s3_*` — этапа 3 (веер), `s4_*` — этапа 4 (колесо); сцены
//! описаны у их разделов.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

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

// ===========================================================================
// Этап 3: веер (`Fan`). Итоги — `docs/RADIAL-SPIKE.md`, раздел «Этап 3:
// веер».
//
// Голый egui-код, формы — копии формул утверждённого макета v7
// (`v5_core.js`: `rayChord`, `facetQuad`, `fanPlate`, `hubPoly`;
// `v7_build.py`: `bevelSel` — углы подложки «ровный отступ»). Веер строится
// в локальной четверти (φ = 0 — вдоль горизонтального края, 90 — вдоль
// вертикального), экран = хаб + (sx·x, sy·y); угол `BottomRight` —
// (−1, −1). Ячейки — четырёхугольники (трапеции без срезов), хаб —
// правильный восьмиугольник, подложка — оффсет-многоугольник, невыпуклый
// (вырез вокруг хаба), с покрытием выпуклыми частями: клинья между
// лучами-швами из вершины (лучи границ ячеек и лучи через вершины выреза).
// Регистрация — ограничивающие прямоугольники (`ui.interact`), цель —
// `resolve` по точным формам; холст мира `CLICK | DRAG` в корне, HUD с
// `Areas::set_state` или тот же слой (`show_in`).

/// Зазор между формами и отступ подложки от форм, pt при `k = 1`; `m` —
/// отступ боковых сторон подложки от крайних лучей (`p − g/2`).
const F_G: f32 = 4.0;
const F_P: f32 = 6.0;
const F_M: f32 = F_P - 0.5 * F_G;
/// Внутренняя и внешняя хорды ячеек (`fanDims5`: 142 и 142 + 54).
const F_A0: f32 = 142.0;
const F_A1: f32 = 196.0;
/// Апофема хаба-восьмиугольника и отступ его центра от угла квадрата.
const F_HUB_A: f32 = 26.0;
const F_HUB_INSET: f32 = 38.0;
/// Малый срез `c` (карточка, скошенные плашки).
const F_CUT: f32 = 3.0;
/// Угол `BottomRight`: знаки отражения локальной четверти.
const F_BR: Vec2 = Vec2::new(-1.0, -1.0);
/// Вершин у выпуклой части с запасом (без выделений в рисовании).
const PART_MAX: usize = 16;

fn u_deg(deg: f32) -> Vec2 {
    Vec2::angled(deg.to_radians())
}

fn cross(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

/// `rayChord`: точка на прямой, параллельной лучу `b` и сдвинутой по его
/// нормали на `h`, чья проекция на направление `f` равна `a`.
fn ray_chord(b: f32, h: f32, f: f32, a: f32) -> Vec2 {
    let (ub, n, uf) = (u_deg(b), u_deg(b + 90.0), u_deg(f));
    let t = (a - h * n.dot(uf)) / ub.dot(uf);
    ub * t + n * h
}

/// `lineX`: пересечение прямых `v·u(fa) = aa` и `v·u(fb) = ab`.
fn line_x(fa: f32, aa: f32, fb: f32, ab: f32) -> Vec2 {
    let (a, b) = (u_deg(fa), u_deg(fb));
    let det = cross(a, b);
    Vec2::new((aa * b.y - ab * a.y) / det, (a.x * ab - b.x * aa) / det)
}

/// `facetQuad`: четырёхугольник клина `[b0, b1]` — стороны параллельны
/// лучам и сдвинуты внутрь на `g/2`, хорды перпендикулярны `f` на `a0`, `a1`.
fn facet_quad(b0: f32, b1: f32, f: f32, a0: f32, a1: f32, g: f32) -> [Vec2; 4] {
    let h = 0.5 * g;
    [
        ray_chord(b0, h, f, a0),
        ray_chord(b0, h, f, a1),
        ray_chord(b1, -h, f, a1),
        ray_chord(b1, -h, f, a0),
    ]
}

/// Правильный восьмиугольник с апофемой `a`, стороны — к осям и диагоналям
/// (`hubPoly('oct', a, 45)`: вершины на 67,5° + 45°·i).
fn octagon(a: f32) -> [Vec2; 8] {
    let r = a / 22.5_f32.to_radians().cos();
    std::array::from_fn(|i| u_deg(67.5 + 45.0 * i as f32) * r)
}

/// `lineConvex`: выход прямой `p0 + t·d` из выпуклого многоугольника.
fn line_convex(poly: &[Vec2], p0: Vec2, d: Vec2) -> Vec2 {
    let mut tb = f32::NEG_INFINITY;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let e = b - a;
        let den = cross(d, e);
        if den.abs() < 1e-12 {
            continue;
        }
        let w = a - p0;
        let (t, s) = (cross(w, e) / den, cross(w, d) / den);
        if (-1e-9..=1.0 + 1e-9).contains(&s) && t > tb {
            tb = t;
        }
    }
    p0 + d * tb
}

/// `bevelSel` (v7, «ровный отступ»): выпуклая вершина маски заменяется
/// фаской, стоящей ровно в `p` от вершины формы внутри.
fn bevel_sel(pts: &[Vec2], mask: &[bool], p: f32) -> Vec<Vec2> {
    let n = pts.len();
    let mut out = Vec::with_capacity(2 * n);
    for (i, &v) in pts.iter().enumerate() {
        if !mask[i] {
            out.push(v);
            continue;
        }
        let (a, b) = (pts[(i + n - 1) % n], pts[(i + 1) % n]);
        let (la, lb) = ((a - v).length(), (b - v).length());
        let (ua, ub) = ((a - v) / la, (b - v) / lb);
        let h = ua.dot(ub).clamp(-1.0, 1.0).acos() * 0.5;
        if h > 75_f32.to_radians() {
            out.push(v);
            continue;
        }
        let leg = ((p / h.sin() - p) / h.cos()).min(la * 0.4).min(lb * 0.4);
        out.push(v + ua * leg);
        out.push(v + ub * leg);
    }
    out
}

/// Прямоугольник со срезом `c` на всех углах (8 вершин).
fn chamfer_rect(r: Rect, c: f32) -> [Pos2; 8] {
    let (a, b) = (r.min, r.max);
    [
        Pos2::new(a.x + c, a.y),
        Pos2::new(b.x - c, a.y),
        Pos2::new(b.x, a.y + c),
        Pos2::new(b.x, b.y - c),
        Pos2::new(b.x - c, b.y),
        Pos2::new(a.x + c, b.y),
        Pos2::new(a.x, b.y - c),
        Pos2::new(a.x, a.y + c),
    ]
}

/// Удвоенная ориентированная площадь.
fn area2(pts: &[Pos2]) -> f32 {
    (0..pts.len())
        .map(|i| cross(pts[i].to_vec2(), pts[(i + 1) % pts.len()].to_vec2()))
        .sum()
}

/// Попадание в выпуклый многоугольник полуплоскостями (граница включена) —
/// копия будущего `Shape::Poly::contains` (R-C1).
fn convex_contains(pts: &[Pos2], p: Pos2) -> bool {
    let s = area2(pts).signum();
    (0..pts.len()).all(|i| {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        s * cross(b - a, p - a) >= 0.0
    })
}

/// Оракул: точка в многоугольнике по чётности пересечений (`pip` макета).
fn parity_contains(pts: &[Pos2], p: Pos2) -> bool {
    let mut inside = false;
    let mut j = pts.len() - 1;
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn edge_dist(pts: &[Pos2], p: Pos2) -> f32 {
    (0..pts.len())
        .map(|i| seg_dist(p, pts[i], pts[(i + 1) % pts.len()]))
        .fold(f32::INFINITY, f32::min)
}

fn bbox(pts: &[Pos2]) -> Rect {
    Rect::from_points(pts)
}

/// Отсечение многоугольника полуплоскостью `d(v) ≥ 0` (Сазерленд — Ходжмен).
/// Точки с `|d| ≤ ε` — на прямой (копируются как есть); пересечение —
/// только при строгой смене знака. Соседний клин считает ту же точку шва с
/// `−d` и получает её побитово той же (`(−x)/(−y) = x/y`).
fn clip_half(poly: &[Vec2], d: impl Fn(Vec2) -> f32) -> Vec<Vec2> {
    const EPS: f32 = 1e-3;
    let mut out = Vec::with_capacity(poly.len() + 2);
    for i in 0..poly.len() {
        let (a, b) = (poly[(i + poly.len() - 1) % poly.len()], poly[i]);
        let (da, db) = (d(a), d(b));
        let cut = |da: f32, db: f32| a + (b - a) * (da / (da - db));
        if db >= -EPS {
            if da < -EPS && db > EPS {
                out.push(cut(da, db));
            }
            out.push(b);
        } else if da > EPS {
            out.push(cut(da, db));
        }
    }
    out
}

/// Выпуклая часть подложки: вершины на экране и маска рёбер (`true` —
/// ребро `i → i+1` лежит на контуре подложки, `false` — внутренний шов).
#[derive(Clone, Debug)]
struct Part {
    pts: Vec<Pos2>,
    edge: Vec<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FanHit {
    Cell(usize),
    Hub,
    /// Подложка: индекс выпуклой части.
    Plate(usize),
}

/// Виджет регистрации веера.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FanW {
    Part(usize),
    /// Подложка одним прямоугольником.
    Plate,
    Hub,
    Cell(usize),
}

impl FanW {
    fn id(self) -> Id {
        match self {
            Self::Part(i) => Id::unique(("s3_part", i)),
            Self::Plate => Id::unique("s3_plate"),
            Self::Hub => Id::unique("s3_hub"),
            Self::Cell(j) => Id::unique(("s3_cell", j)),
        }
    }
}

/// Веер в координатах слоя (копии формул макета v7).
#[derive(Clone, Debug)]
struct Fan3 {
    hub: Pos2,
    sign: Vec2,
    /// Нарисованные ячейки: четырёхугольник с зазором `g`.
    cells: Vec<[Pos2; 4]>,
    /// Хит ячейки — вся клетка полярного разбиения (R-C3): между её лучами
    /// от `a0 − p` до внешнего края подложки `a1 + p`.
    hits: Vec<[Pos2; 4]>,
    hub_poly: [Pos2; 8],
    plate: Vec<Pos2>,
    parts: Vec<Part>,
    /// Вынос подложки от хаба по осям четверти (`E` макета).
    extent: f32,
}

impl Fan3 {
    fn new(n: usize, hub: Pos2, sign: Vec2) -> Self {
        let sg = 90.0 / n as f32;
        let to_s = |v: Vec2| hub + Vec2::new(sign.x * v.x, sign.y * v.y);
        let cells = (0..n)
            .map(|j| {
                let b0 = j as f32 * sg;
                facet_quad(b0, b0 + sg, b0 + 0.5 * sg, F_A0, F_A1, F_G).map(to_s)
            })
            .collect();
        let hits = (0..n)
            .map(|j| {
                let b0 = j as f32 * sg;
                facet_quad(b0, b0 + sg, b0 + 0.5 * sg, F_A0 - F_P, F_A1 + F_P, 0.0).map(to_s)
            })
            .collect();

        // Контур подложки (`fanPlate` без второго ряда, `bevelSel`).
        let (m, a) = (F_M, F_A1 + F_P);
        let cut = octagon(F_HUB_A + F_G);
        let mut pts = vec![line_convex(&cut, Vec2::new(0.0, -m), Vec2::X)];
        let mut mask = vec![false];
        pts.push(ray_chord(0.0, -m, 0.5 * sg, a));
        mask.push(true);
        for j in 0..n - 1 {
            let f = (j as f32 + 0.5) * sg;
            pts.push(line_x(f, a, f + sg, a));
            mask.push(true);
        }
        pts.push(ray_chord(90.0, m, 90.0 - 0.5 * sg, a));
        mask.push(true);
        pts.push(line_convex(&cut, Vec2::new(-m, 0.0), Vec2::Y));
        mask.push(false);
        let mut inner: Vec<Vec2> = cut
            .iter()
            .copied()
            .filter(|v| v.x > -m + 0.01 && v.y > -m + 0.01)
            .collect();
        inner.sort_by(|p, q| q.y.atan2(q.x).total_cmp(&p.y.atan2(p.x)));
        mask.extend(inner.iter().map(|_| false));
        pts.extend(inner);
        let local = bevel_sel(&pts, &mask, F_P);

        // Швы — лучи границ ячеек и лучи через вершины выреза (луч из центра
        // правильного восьмиугольника через вершину — биссектриса её угла):
        // у вершины контура шов делит угол пополам, иначе контур в точке шва
        // прямой — внутренняя вершина полосы растушёвки у обеих частей одна.
        let mut seams: Vec<f32> = (1..n).map(|j| j as f32 * sg).collect();
        seams.extend([22.5, 67.5]);
        seams.sort_by(f32::total_cmp);
        seams.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        let mut bounds = vec![-45.0];
        bounds.extend(seams.iter().copied());
        bounds.push(135.0);
        // Шов, на котором лежит точка (ребро-шов — оба конца на одном луче).
        let on_seam = |v: Vec2| {
            seams.iter().position(|&s| {
                let u = u_deg(s);
                cross(u, v).abs() <= 1e-2 && u.dot(v) > 0.0
            })
        };
        let mut parts = Vec::new();
        for w in bounds.windows(2) {
            let (ua, ub) = (u_deg(w[0]), u_deg(w[1]));
            let p1 = clip_half(&local, |v| cross(ua, v));
            let p2 = clip_half(&p1, |v| -cross(ub, v));
            if p2.len() < 3 {
                continue;
            }
            let edge = (0..p2.len())
                .map(|i| {
                    let a = on_seam(p2[i]);
                    a.is_none() || a != on_seam(p2[(i + 1) % p2.len()])
                })
                .collect();
            parts.push(Part {
                pts: p2.into_iter().map(to_s).collect(),
                edge,
            });
        }
        let half = 0.5 * sg;
        let extent = (a + m * half.to_radians().sin()) / half.to_radians().cos();
        Self {
            hub,
            sign,
            cells,
            hits,
            hub_poly: octagon(F_HUB_A).map(to_s),
            plate: local.into_iter().map(to_s).collect(),
            parts,
            extent,
        }
    }

    /// Квадрат веера: от хаба на `inset` назад и на `E + 4` вперёд по осям.
    fn square(&self) -> Rect {
        let span = |c: f32, s: f32| {
            let (a, b) = (c - s * F_HUB_INSET, c + s * (self.extent + 4.0));
            (a.min(b), a.max(b))
        };
        let (x0, x1) = span(self.hub.x, self.sign.x);
        let (y0, y1) = span(self.hub.y, self.sign.y);
        Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1))
    }

    /// Точный `resolve`: хит ячеек, хаб, части подложки.
    fn resolve(&self, p: Pos2) -> Option<FanHit> {
        if let Some(j) = self.hits.iter().position(|h| convex_contains(h, p)) {
            return Some(FanHit::Cell(j));
        }
        if convex_contains(&self.hub_poly, p) {
            return Some(FanHit::Hub);
        }
        self.parts
            .iter()
            .position(|q| convex_contains(&q.pts, p))
            .map(FanHit::Plate)
    }

    fn hit_rect(&self, h: FanHit) -> Rect {
        match h {
            FanHit::Cell(j) => bbox(&self.hits[j]),
            FanHit::Hub => bbox(&self.hub_poly),
            FanHit::Plate(i) => bbox(&self.parts[i].pts),
        }
    }

    /// Виджеты в порядке регистрации: подложка (частями или одним
    /// прямоугольником), хаб, ячейки.
    fn widgets(&self, one_rect: bool) -> Vec<(FanW, Rect)> {
        let mut w = Vec::new();
        if one_rect {
            w.push((FanW::Plate, bbox(&self.plate)));
        } else {
            w.extend(
                self.parts
                    .iter()
                    .enumerate()
                    .map(|(i, q)| (FanW::Part(i), bbox(&q.pts))),
            );
        }
        w.push((FanW::Hub, bbox(&self.hub_poly)));
        w.extend(
            self.hits
                .iter()
                .enumerate()
                .map(|(j, h)| (FanW::Cell(j), bbox(h))),
        );
        w
    }
}

#[derive(Clone, Copy)]
struct FanSetup {
    t: Option<TSTransform>,
    same_layer: bool,
    one_rect: bool,
    /// «Прокол»: если `resolve` точки наведения пуст и кнопки отпущены,
    /// виджеты, чей прямоугольник её содержит, регистрируются пустым
    /// прямоугольником (`Rect::NOTHING` — хит-тест его пропускает,
    /// hit_test.rs:68).
    punch: bool,
}

impl FanSetup {
    fn hud() -> Self {
        Self {
            t: None,
            same_layer: false,
            one_rect: false,
            punch: false,
        }
    }
}

#[derive(Default, Debug)]
struct FanSeen {
    canvas_clicked: bool,
    clicked: Vec<FanW>,
    click_pos: Vec<Pos2>,
    contains: Vec<FanW>,
}

fn fan_body(
    ui: &mut Ui,
    fan: &Fan3,
    setup: FanSetup,
    hover: Option<Pos2>,
    seen: &RefCell<FanSeen>,
) {
    let punch = setup.punch
        && !ui.input(|i| i.pointer.any_down())
        && hover.is_some_and(|p| fan.resolve(p).is_none());
    let mut s = seen.borrow_mut();
    s.contains.clear();
    for (w, rect) in fan.widgets(setup.one_rect) {
        let rect = if punch && hover.is_some_and(|p| rect.contains(p)) {
            Rect::NOTHING
        } else {
            rect
        };
        let r = ui.interact(rect, w.id(), node_sense());
        if r.clicked() {
            s.clicked.push(w);
            s.click_pos.extend(r.interact_pointer_pos());
        }
        if r.contains_pointer() {
            s.contains.push(w);
        }
    }
}

/// Кадр сцены веера: холст мира, затем веер в слое HUD (`set_state` —
/// прямоугольник формы под курсором по `resolve`) или в том же слое.
fn fan_scene<'a>(
    fan: &'a Fan3,
    setup: FanSetup,
    seen: &'a RefCell<FanSeen>,
) -> impl FnMut(&mut Ui) + 'a {
    move |ui: &mut Ui| {
        let ctx = ui.ctx().clone();
        let r = ui.interact(
            ui.max_rect(),
            Id::unique("s3_canvas"),
            Sense::click_and_drag(),
        );
        seen.borrow_mut().canvas_clicked |= r.clicked();
        if setup.same_layer {
            fan_body(ui, fan, setup, hover_pos(&ctx), seen);
            return;
        }
        if let Some(t) = setup.t {
            ctx.set_transform_layer(hud_layer(), t);
        }
        let from = ctx
            .layer_transform_from_global(hud_layer())
            .unwrap_or(TSTransform::IDENTITY);
        let hover = hover_pos(&ctx).map(|p| from * p);
        let _ = show_hud(&ctx, hud_layer(), |hud| {
            fan_body(hud, fan, setup, hover, seen)
        });
        let hot = hover.and_then(|p| fan.resolve(p)).map(|h| fan.hit_rect(h));
        set_hud_state(&ctx, hud_layer(), hot);
    }
}

// ---------------------------------------------------------------------------
// (а) Попадание в повёрнутые четырёхугольники и огранённые формы.

/// Слой HUD ×1,5 со сдвигом; хаб веера — в точке слоя (300, 300), на экране
/// (370, 370); веер `BottomRight` занимает на экране ~60..430.
fn s3_layer_t() -> TSTransform {
    TSTransform {
        scaling: 1.5,
        translation: Vec2::new(-80.0, -80.0),
    }
}

const S3_HUB_L: Pos2 = Pos2::new(300.0, 300.0);

/// Формы проверки (а) в координатах слоя: имя, вершины, выпуклая ли.
fn s3_shapes(fan: &Fan3) -> Vec<(String, Vec<Pos2>, bool)> {
    let mut v: Vec<(String, Vec<Pos2>, bool)> = Vec::new();
    for (j, c) in fan.cells.iter().enumerate() {
        v.push((format!("ячейка {j}"), c.to_vec(), true));
    }
    for (j, c) in fan.hits.iter().enumerate() {
        v.push((format!("хит {j}"), c.to_vec(), true));
    }
    v.push(("хаб".into(), fan.hub_poly.to_vec(), true));
    let card = Rect::from_center_size(fan.hub - Vec2::splat(70.0), Vec2::new(84.0, 36.0));
    v.push(("карточка".into(), chamfer_rect(card, F_CUT).to_vec(), true));
    let chip = Rect::from_center_size(Pos2::new(130.0, 330.0), Vec2::new(124.0, 24.0));
    v.push(("плашка".into(), chamfer_rect(chip, F_CUT).to_vec(), true));
    for (i, q) in fan.parts.iter().enumerate() {
        v.push((format!("часть {i}"), q.pts.clone(), true));
    }
    v.push(("подложка".into(), fan.plate.clone(), false));
    v
}

/// (1) Сетка 0,5 pt по экрану: попадание полуплоскостями в координатах слоя
/// (через обратное преобразование egui) = оракул чётности по образам вершин
/// на экране, для каждой формы вне полосы ±0,5 pt у её рёбер; подложка —
/// объединение выпуклых частей. (2) Кадры с указателем в центрах пикселей:
/// `contains_pointer` виджета цели `resolve`, `is_pointer_over_egui` ровно
/// над формами (`set_state` по `resolve`).
#[test]
fn s3_rotated_trapezoid_hit_matches_oracle() {
    let TSTransform {
        scaling,
        translation,
    } = s3_layer_t();
    assert_eq!((scaling, translation), (1.5, Vec2::new(-80.0, -80.0)));
    let fan = Fan3::new(7, S3_HUB_L, F_BR);
    let shapes = s3_shapes(&fan);
    for (name, pts, convex) in &shapes {
        if *convex {
            let s = area2(pts).signum();
            let n = pts.len();
            assert!(
                (0..n).all(|i| s * cross(
                    pts[(i + 1) % n] - pts[i],
                    pts[(i + 2) % n] - pts[(i + 1) % n]
                ) >= -1e-3),
                "{name}: выпуклая"
            );
        }
    }
    assert_eq!(fan.cells[0].len(), 4, "ячейка — четырёхугольник без срезов");
    assert!(
        fan.plate.len() <= 24,
        "подложка ≤ PLATE_MAX: {}",
        fan.plate.len()
    );
    assert!(
        fan.parts.iter().all(|q| q.pts.len() <= 8),
        "часть ≤ POLY_MAX"
    );

    let rig = Rig::new([480.0, 480.0]).warmed_up();
    let seen = RefCell::new(FanSeen::default());
    let setup = FanSetup {
        t: Some(s3_layer_t()),
        ..FanSetup::hud()
    };
    let mut f = fan_scene(&fan, setup, &seen);
    rig.settle(3, &mut f);
    let t = s3_layer_t();
    let from = rig
        .ctx()
        .layer_transform_from_global(hud_layer())
        .expect("преобразование слоя");
    assert_eq!(from, t.inverse());
    let screen: Vec<(Vec<Pos2>, Rect)> = shapes
        .iter()
        .map(|(_, pts, _)| {
            let s: Vec<Pos2> = pts.iter().map(|&p| t * p).collect();
            let b = bbox(&s).expand(1.0);
            (s, b)
        })
        .collect();
    let field = screen
        .iter()
        .fold(Rect::NOTHING, |a, (_, b)| a.union(*b))
        .expand(2.0);
    let (mut checked, mut y) = (0usize, field.min.y);
    while y <= field.max.y {
        let mut x = field.min.x;
        while x <= field.max.x {
            let p = Pos2::new(x, y);
            let lp = from * p;
            for (k, (name, pts, convex)) in shapes.iter().enumerate() {
                let (sp, sb) = &screen[k];
                if !sb.contains(p) || edge_dist(sp, p) < 0.5 {
                    continue;
                }
                let oracle = parity_contains(sp, p);
                let hp = if *convex {
                    convex_contains(pts, lp)
                } else {
                    fan.parts.iter().any(|q| convex_contains(&q.pts, lp))
                };
                assert_eq!(hp, oracle, "{name}: p={p:?}");
                checked += 1;
            }
            x += 0.5;
        }
        y += 0.5;
    }

    // (2) Кадры: центры пикселей с шагом 6 pt по вееру.
    let fan_screen = t * bbox(&fan.plate).union(bbox(&fan.hub_poly));
    let mut frames = 0usize;
    let mut y = fan_screen.min.y;
    while y <= fan_screen.max.y {
        let mut x = fan_screen.min.x;
        while x <= fan_screen.max.x {
            let p = Pos2::new(x.floor() + 0.5, y.floor() + 0.5);
            rig.frame(vec![Event::PointerMoved(p)], &mut f);
            frames += 1;
            let lp = from * p;
            let near = screen
                .iter()
                .any(|(sp, sb)| sb.contains(p) && edge_dist(sp, p) < 0.5);
            if !near {
                let ctx = rig.ctx();
                assert_eq!(hover_pos(ctx), Some(p), "InputState — экранные координаты");
                let target = fan.resolve(lp);
                let w = match target {
                    Some(FanHit::Cell(j)) => Some(FanW::Cell(j)),
                    Some(FanHit::Hub) => Some(FanW::Hub),
                    Some(FanHit::Plate(i)) => Some(FanW::Part(i)),
                    None => None,
                };
                if let Some(w) = w {
                    assert!(
                        seen.borrow().contains.contains(&w),
                        "p={p:?}: {w:?} содержит указатель"
                    );
                }
                assert_eq!(
                    ctx.is_pointer_over_egui(),
                    target.is_some(),
                    "p={p:?}: set_state"
                );
            }
            x += 6.0;
        }
        y += 6.0;
    }
    println!(
        "s3 (а): форм {}, проверок сетки {checked}, кадров {frames}, вершин подложки {}, частей {}",
        shapes.len(),
        fan.plate.len(),
        fan.parts.len()
    );
    assert!(checked > 300_000 && frames > 2_000);
}

/// Точка в ограничивающем прямоугольнике ячейки A (зарегистрирована позже) и
/// внутри формы B: egui называет A (последний из прямых попаданий,
/// hit_test.rs:430), `resolve` по точной форме — B.
#[test]
fn s3_bbox_corner_of_neighbor_resolves_by_shape() {
    let fan = Fan3::new(7, S3_HUB_L, F_BR);
    let t = s3_layer_t();
    // Ищем точку: форма B, прямоугольник A > B, вдали от рёбер.
    let mut found = None;
    'search: for a in 1..fan.hits.len() {
        let ra = bbox(&fan.hits[a]);
        for b in 0..a {
            let mut y = ra.min.y + 2.0;
            while y < ra.max.y - 2.0 {
                let mut x = ra.min.x + 2.0;
                while x < ra.max.x - 2.0 {
                    let p = Pos2::new(x, y);
                    if convex_contains(&fan.hits[b], p) && edge_dist(&fan.hits[b], p) > 2.0 {
                        found = Some((a, b, p));
                        break 'search;
                    }
                    x += 1.0;
                }
                y += 1.0;
            }
        }
    }
    let (a, b, lp) = found.expect("прямоугольник соседа накрывает чужую форму");
    assert_eq!(fan.resolve(lp), Some(FanHit::Cell(b)));
    let rig = Rig::new([480.0, 480.0]).warmed_up();
    let seen = RefCell::new(FanSeen::default());
    let setup = FanSetup {
        t: Some(t),
        ..FanSetup::hud()
    };
    let mut f = fan_scene(&fan, setup, &seen);
    rig.settle(2, &mut f);
    let _ = click_at(&rig, &mut f, t * lp);
    let s = seen.borrow();
    println!(
        "s3 (а) угол: точка {lp:?} в форме {b}, в прямоугольнике {a}; egui: {:?}",
        s.clicked
    );
    assert_eq!(
        s.clicked,
        [FanW::Cell(a)],
        "egui: последний зарегистрированный"
    );
    let target = s.click_pos.first().and_then(|&p| fan.resolve(p));
    assert_eq!(target, Some(FanHit::Cell(b)), "resolve по форме — B");
    assert!(!s.canvas_clicked);
}

/// R-C2: части подложки точно покрывают контур — растр 0,25 pt: точка в
/// контуре по чётности ⇔ точка в объединении частей (вне полосы 0,05 pt у
/// контура); сумма площадей частей = площадь контура; части выпуклые, у
/// каждого шва — двойник в соседней части с побитово теми же концами (нет
/// Т-стыков). Для 3–7 ячеек.
#[test]
fn s3_plate_parts_cover_contour() {
    for n in 3..=7 {
        let fan = Fan3::new(n, Pos2::new(330.0, 330.0), F_BR);
        let total: f32 = fan.parts.iter().map(|q| area2(&q.pts).abs()).sum();
        let whole = area2(&fan.plate).abs();
        assert!(
            (total - whole).abs() < 1e-3 * whole,
            "n={n}: {total} / {whole}"
        );
        for (i, q) in fan.parts.iter().enumerate() {
            let k = q.pts.len();
            for e in 0..k {
                if q.edge[e] {
                    continue;
                }
                let (a, b) = (q.pts[e], q.pts[(e + 1) % k]);
                let twin = fan.parts.iter().enumerate().any(|(j, r)| {
                    j != i
                        && (0..r.pts.len()).any(|g| {
                            !r.edge[g] && r.pts[g] == b && r.pts[(g + 1) % r.pts.len()] == a
                        })
                });
                assert!(twin, "n={n}: шов {i}:{e} без двойника");
            }
        }
        let b = bbox(&fan.plate).expand(1.0);
        let (mut y, mut checked) = (b.min.y, 0usize);
        while y <= b.max.y {
            let mut x = b.min.x;
            while x <= b.max.x {
                let p = Pos2::new(x, y);
                if edge_dist(&fan.plate, p) > 0.05 {
                    let union = fan.parts.iter().any(|q| convex_contains(&q.pts, p));
                    assert_eq!(union, parity_contains(&fan.plate, p), "n={n} p={p:?}");
                    checked += 1;
                }
                x += 0.25;
            }
            y += 0.25;
        }
        println!(
            "s3 R-C2 n={n}: вершин контура {}, частей {}, вершин в части ≤ {}, точек {checked}",
            fan.plate.len(),
            fan.parts.len(),
            fan.parts.iter().map(|q| q.pts.len()).max().unwrap_or(0)
        );
    }
}

// ---------------------------------------------------------------------------
// (б) Сквозной ввод подложки.

/// Веер `BottomRight` с хабом в (330, 330) на экране 400 × 400, без
/// преобразования слоя.
fn s3_fan_b() -> Fan3 {
    Fan3::new(7, Pos2::new(330.0, 330.0), F_BR)
}

/// Расстояние от точки до границы прямоугольника.
fn rect_edge_dist(r: Rect, p: Pos2) -> f32 {
    if r.contains(p) {
        (p.x - r.min.x)
            .min(r.max.x - p.x)
            .min(p.y - r.min.y)
            .min(r.max.y - p.y)
    } else {
        r.distance_to_pos(p)
    }
}

fn over_egui_at(rig: &Rig, f: &mut impl FnMut(&mut Ui), p: Pos2) -> bool {
    rig.frame(vec![Event::PointerMoved(p)], &mut *f);
    rig.ctx().is_pointer_over_egui()
}

/// HUD с `set_state` по `resolve`, подложка частями. Внутри контура —
/// поглощено; в прямоугольнике подложки вне всех прямоугольников частей —
/// миру; в прямоугольнике части вне контура — **поглощено** (egui видит
/// прямоугольник, `set_state` хит-тест не фильтрует, hit_test.rs:62–80), хотя
/// `is_pointer_over_egui` там ложен. «Прокол» чинит это для мыши; нажатие с
/// прыжком указателя в том же кадре (тап) — поглощено.
#[test]
fn s3_plate_parts_absorb_hud_passes_outside() {
    let fan = s3_fan_b();
    let rects: Vec<Rect> = fan.widgets(false).iter().map(|w| w.1).collect();
    let p_in = fan.hub - Vec2::splat(64.0);
    assert!(
        matches!(fan.resolve(p_in), Some(FanHit::Plate(_))),
        "p_in — подложка"
    );
    let p_far = fan.hub - Vec2::splat(190.0);
    assert!(bbox(&fan.plate).contains(p_far) && fan.resolve(p_far).is_none());
    assert!(
        rects
            .iter()
            .all(|r| rect_edge_dist(*r, p_far) > 6.0 && !r.contains(p_far))
    );
    // Точка в прямоугольнике части, вне контура, вдали от всех краёв.
    let sq = fan.square();
    let mut p_slop = None;
    let mut y = sq.min.y;
    'find: while y < sq.max.y {
        let mut x = sq.min.x;
        while x < sq.max.x {
            let p = Pos2::new(x, y);
            let in_part = fan.parts.iter().any(|q| bbox(&q.pts).contains(p));
            if in_part
                && fan.resolve(p).is_none()
                && rects.iter().all(|r| rect_edge_dist(*r, p) > 6.0)
                && edge_dist(&fan.plate, p) > 6.0
            {
                p_slop = Some(p);
                break 'find;
            }
            x += 1.0;
        }
        y += 1.0;
    }
    let p_slop = p_slop.expect("угол прямоугольника части вне контура");

    let run = |punch: bool| {
        let rig = rig();
        let seen = RefCell::new(FanSeen::default());
        let setup = FanSetup {
            punch,
            ..FanSetup::hud()
        };
        let mut f = fan_scene(&fan, setup, &seen);
        rig.settle(2, &mut f);
        let mut click = |p: Pos2| {
            *seen.borrow_mut() = FanSeen::default();
            let _ = click_at(&rig, &mut f, p);
            let s = seen.borrow();
            (s.canvas_clicked, s.clicked.clone())
        };
        let r_in = click(p_in);
        let r_far = click(p_far);
        let r_slop = click(p_slop);
        let over = (
            over_egui_at(&rig, &mut f, p_in),
            over_egui_at(&rig, &mut f, p_slop),
        );
        // Прыжок: наведение над подложкой, затем в одном кадре — сдвиг в
        // p_slop, нажатие и отпускание (тап, быстрый клик).
        rig.frame(vec![Event::PointerMoved(p_in)], &mut f);
        *seen.borrow_mut() = FanSeen::default();
        rig.frame(ev::click(p_slop, M), &mut f);
        let r_jump = {
            let s = seen.borrow();
            (s.canvas_clicked, s.clicked.clone())
        };
        (r_in, r_far, r_slop, over, r_jump)
    };

    let (r_in, r_far, r_slop, over, _) = run(false);
    println!(
        "s3 (б) HUD без прокола: in {r_in:?}, far {r_far:?}, slop {p_slop:?} {r_slop:?}, over_egui {over:?}"
    );
    assert!(
        !r_in.0 && matches!(r_in.1[..], [FanW::Part(_)]),
        "внутри — поглощено"
    );
    assert!(r_far.0 && r_far.1.is_empty(), "вне прямоугольников — миру");
    assert!(
        !r_slop.0 && !r_slop.1.is_empty(),
        "прямоугольник части вне контура — поглощено"
    );
    assert_eq!(over, (true, false), "is_pointer_over_egui по set_state");

    let (r_in, r_far, r_slop, over, r_jump) = run(true);
    println!(
        "s3 (б) HUD с проколом: in {r_in:?}, far {r_far:?}, slop {r_slop:?}, over_egui {over:?}, прыжок {r_jump:?}"
    );
    assert!(!r_in.0 && matches!(r_in.1[..], [FanW::Part(_)]));
    assert!(r_far.0 && r_far.1.is_empty());
    assert!(
        r_slop.0 && r_slop.1.is_empty(),
        "прокол: вне контура — миру"
    );
    assert_eq!(over, (true, false));
    assert!(
        !r_jump.0 && !r_jump.1.is_empty(),
        "прыжок в кадре нажатия — поглощено"
    );
}

/// `show_in` (тот же слой): доля площади квадрата «поглощено, но вне формы»
/// при регистрации подложки одним прямоугольником и частями (сетка 0,5 pt);
/// egui подтверждает на сетке 8 pt (точки дальше 6 pt от краёв
/// прямоугольников): клик миру ⇔ точка вне всех прямоугольников; с проколом
/// (мышь, наведение до нажатия) — ⇔ вне форм.
#[test]
fn s3_show_in_plate_slop_area() {
    let fan = s3_fan_b();
    let sq = fan.square();
    let slop = |one_rect: bool| {
        let rects: Vec<Rect> = fan.widgets(one_rect).iter().map(|w| w.1).collect();
        let (mut n, mut total, mut y) = (0usize, 0usize, sq.min.y + 0.25);
        while y < sq.max.y {
            let mut x = sq.min.x + 0.25;
            while x < sq.max.x {
                let p = Pos2::new(x, y);
                total += 1;
                if rects.iter().any(|r| r.contains(p)) && fan.resolve(p).is_none() {
                    n += 1;
                }
                x += 0.5;
            }
            y += 0.5;
        }
        n as f32 / total as f32
    };
    let (one, parts) = (slop(true), slop(false));
    println!(
        "s3 (б) show_in: квадрат {:.0}×{:.0}, «поглощено вне формы» — одним прямоугольником {:.1} %, частями {:.1} %",
        sq.width(),
        sq.height(),
        one * 100.0,
        parts * 100.0
    );
    assert!(parts <= 0.05, "частями ≤ 5 %: {parts}");
    assert!(one > parts);

    for (one_rect, punch) in [(true, false), (false, false), (false, true)] {
        let rects: Vec<Rect> = fan.widgets(one_rect).iter().map(|w| w.1).collect();
        let rig = rig();
        let seen = RefCell::new(FanSeen::default());
        let setup = FanSetup {
            same_layer: true,
            one_rect,
            punch,
            ..FanSetup::hud()
        };
        let mut f = fan_scene(&fan, setup, &seen);
        rig.settle(2, &mut f);
        let (mut checked, mut y) = (0usize, sq.min.y + 4.0);
        while y < sq.max.y {
            let mut x = sq.min.x + 4.0;
            while x < sq.max.x {
                let p = Pos2::new(x, y);
                x += 8.0;
                if rects.iter().any(|r| rect_edge_dist(*r, p) <= 6.0) {
                    continue;
                }
                let absorbed = if punch {
                    fan.resolve(p).is_some()
                } else {
                    rects.iter().any(|r| r.contains(p))
                };
                *seen.borrow_mut() = FanSeen::default();
                rig.frame(vec![Event::PointerMoved(p)], &mut f);
                rig.frame(ev::click(p, M), &mut f);
                let s = seen.borrow();
                assert_eq!(
                    s.canvas_clicked, !absorbed,
                    "one_rect={one_rect} punch={punch} p={p:?}: {:?}",
                    s.clicked
                );
                assert_eq!(s.clicked.is_empty(), !absorbed);
                checked += 1;
            }
            y += 8.0;
        }
        println!("s3 (б) show_in egui: one_rect={one_rect} punch={punch}, точек {checked}");
        assert!(checked > 200);
    }
}

// ---------------------------------------------------------------------------
// (в) Меш подложки без швов: растушёвка только по контуру.

const PLATE_FILL: Color32 = Color32::from_rgb(71, 72, 73);
const CELL_FILL: Color32 = Color32::from_rgb(81, 82, 83);

/// Внутренний многоугольник части: рёбра маски сдвинуты внутрь на `f`,
/// швы — на месте; вершина — пересечение соседних сдвинутых прямых.
fn inner_poly(pts: &[Pos2], mask: &[bool], f: f32) -> [Pos2; PART_MAX] {
    let n = pts.len();
    let s = area2(pts).signum();
    let mut q = [Pos2::ZERO; PART_MAX];
    for (i, qi) in q.iter_mut().enumerate().take(n) {
        let ip = (i + n - 1) % n;
        let (p0, p1, p2) = (pts[ip], pts[i], pts[(i + 1) % n]);
        let (d0, d1) = ((p1 - p0).normalized(), (p2 - p1).normalized());
        // Левая нормаль (−y, x): при положительной `area2` — внутрь.
        let left = |d: Vec2| Vec2::new(-d.y, d.x);
        let (n0, n1) = (s * left(d0), s * left(d1));
        let (o0, o1) = (
            if mask[ip] { f } else { 0.0 },
            if mask[i] { f } else { 0.0 },
        );
        let (a0, a1) = (p1 + n0 * o0, p1 + n1 * o1);
        let c = cross(d0, d1);
        *qi = if c.abs() < 1e-6 {
            a1
        } else {
            a0 + d0 * (cross(a1 - a0, d1) / c)
        };
    }
    q
}

/// Сдвинутая внутрь на `f` прямая ребра `a → b` многоугольника с
/// ориентацией `s` (знак `area2`): точка и направление.
fn offset_line(a: Pos2, b: Pos2, s: f32, f: f32) -> (Pos2, Vec2) {
    let d = (b - a).normalized();
    (a + s * Vec2::new(-d.y, d.x) * f, d)
}

/// Пересечение прямых `a0 + t·d0` и `a1 + u·d1` (не параллельных).
fn line_meet((a0, d0): (Pos2, Vec2), (a1, d1): (Pos2, Vec2)) -> Pos2 {
    let c = cross(d0, d1);
    if c.abs() < 1e-6 {
        a1
    } else {
        a0 + d0 * (cross(a1 - a0, d1) / c)
    }
}

/// Внутренние вершины полосы растушёвки части подложки — **общие** для
/// частей у шва (одни и те же входы и порядок операций, побитово равны):
/// вершина контура — пересечение сдвинутых прямых двух рёбер контура
/// (у неё шов — биссектриса, точка лежит на шве); точка шва на прямом ребре
/// контура — пересечение сдвинутой прямой этого ребра с лучом шва из хаба;
/// внутренняя точка (оба ребра — швы) — на месте. Без выделений.
fn plate_inner(fan: &Fan3, part: &Part, f: f32) -> [Pos2; PART_MAX] {
    let (c, k) = (&fan.plate, fan.plate.len());
    let s = area2(c).signum();
    let n = part.pts.len();
    let mut q = [Pos2::ZERO; PART_MAX];
    for (i, qi) in q.iter_mut().enumerate().take(n) {
        let v = part.pts[i];
        *qi = if !part.edge[(i + n - 1) % n] && !part.edge[i] {
            v
        } else if let Some(j) = c.iter().position(|&w| w == v) {
            line_meet(
                offset_line(c[(j + k - 1) % k], v, s, f),
                offset_line(v, c[(j + 1) % k], s, f),
            )
        } else {
            let e = (0..k)
                .min_by(|&a, &b| {
                    let da = seg_dist(v, c[a], c[(a + 1) % k]);
                    da.total_cmp(&seg_dist(v, c[b], c[(b + 1) % k]))
                })
                .unwrap_or(0);
            line_meet(
                offset_line(c[e], c[(e + 1) % k], s, f),
                (v, (v - fan.hub).normalized()),
            )
        };
    }
    q
}

/// R-C2: выпуклая часть в меш — непрозрачный внутренний многоугольник `q`
/// веером и полоса растушёвки у каждого ребра маски: внешний край — само
/// ребро (α = 0), внутренний — сдвинутое на `f` (α = 1). Полоса целиком
/// внутри части; у шва растушёвки нет.
fn fill_convex_masked(mesh: &mut Mesh, pts: &[Pos2], mask: &[bool], q: &[Pos2], color: Color32) {
    let n = pts.len();
    let base = mesh.vertices.len() as u32;
    for &v in &q[..n] {
        mesh.colored_vertex(v, color);
    }
    for i in 1..n as u32 - 1 {
        mesh.add_triangle(base, base + i, base + i + 1);
    }
    for i in 0..n {
        if !mask[i] {
            continue;
        }
        let j = (i + 1) % n;
        let b = mesh.vertices.len() as u32;
        mesh.colored_vertex(pts[i], Color32::TRANSPARENT);
        mesh.colored_vertex(pts[j], Color32::TRANSPARENT);
        mesh.add_triangle(b, b + 1, base + j as u32);
        mesh.add_triangle(b, base + j as u32, base + i as u32);
    }
}

/// Меш `i` пула, пустой, с прежней ёмкостью (как `paint::hex::pool_mesh`).
fn s3_pool_mesh(pool: &mut Vec<Arc<Mesh>>, i: usize) -> &mut Mesh {
    while pool.len() <= i {
        pool.push(Arc::new(Mesh::default()));
    }
    if Arc::get_mut(&mut pool[i]).is_none() {
        pool[i] = Arc::new(Mesh::default());
    }
    let m = Arc::get_mut(&mut pool[i]).expect("единственная ссылка");
    m.indices.clear();
    m.vertices.clear();
    m
}

/// Подложка (меш 0 пула) и ячейки с хабом (меш 1) веера.
fn paint_fan(painter: &egui::Painter, pool: &mut Vec<Arc<Mesh>>, fan: &Fan3, f: f32) {
    let m = s3_pool_mesh(pool, 0);
    for q in &fan.parts {
        let inner = plate_inner(fan, q, f);
        fill_convex_masked(m, &q.pts, &q.edge, &inner, PLATE_FILL);
    }
    let m = s3_pool_mesh(pool, 1);
    for c in &fan.cells {
        fill_convex_masked(m, c, &[true; 4], &inner_poly(c, &[true; 4], f), CELL_FILL);
    }
    let hub = inner_poly(&fan.hub_poly, &[true; 8], f);
    fill_convex_masked(m, &fan.hub_poly, &[true; 8], &hub, CELL_FILL);
    for m in pool.iter().take(2) {
        painter.add(Shape::Mesh(Arc::clone(m)));
    }
}

/// Для сравнения: части через `Path::fill` egui — растушёвка по всем
/// рёбрам, полосой по обе стороны ребра (`0,5·f` наружу,
/// epaint tessellator.rs:913).
fn naive_plate_mesh(fan: &Fan3, f: f32) -> Mesh {
    let (mut path, mut mesh) = (Path::default(), Mesh::default());
    for q in &fan.parts {
        path.clear();
        path.add_line_loop(&q.pts);
        path.fill(f, PLATE_FILL, &mut mesh);
    }
    mesh
}

fn write_tri(path: &std::path::Path, mesh: &Mesh) {
    use std::fmt::Write as _;
    let mut s = String::new();
    for t in mesh.triangles() {
        for i in t {
            let v = mesh.vertices[i as usize];
            let [r, g, b, a] = v.color.to_array();
            let _ = write!(s, "{} {} {r} {g} {b} {a} ", v.pos.x, v.pos.y);
        }
        s.push('\n');
    }
    std::fs::write(path, s).expect("запись .tri");
}

fn write_geo(path: &std::path::Path, fan: &Fan3) {
    use std::fmt::Write as _;
    let mut s = String::from("C");
    for p in &fan.plate {
        let _ = write!(s, " {} {}", p.x, p.y);
    }
    for q in &fan.parts {
        s.push_str("\nP");
        for p in &q.pts {
            let _ = write!(s, " {} {}", p.x, p.y);
        }
        s.push_str(" ;");
        for &e in &q.edge {
            s.push_str(if e { " 1" } else { " 0" });
        }
    }
    s.push('\n');
    std::fs::write(path, s).expect("запись .geo");
}

/// Кадр: рисование веера пулом; возвращает (выделений рисования, выделений
/// кадра целиком с тесселяцией) в установившемся режиме и меш подложки
/// последнего кадра (как его отдаёт `FrameOutput`: тесселятор копирует
/// `Shape::Mesh` как есть, epaint tessellator.rs:1597).
fn fan_paint_frames(n: usize, ppp: f32) -> (u64, u64, Mesh) {
    let rig = rig();
    rig.ctx().set_pixels_per_point(ppp);
    let fan = s3_fan_b();
    let fan = if n == 7 {
        fan
    } else {
        Fan3::new(n, fan.hub, F_BR)
    };
    let pool = RefCell::new(Vec::<Arc<Mesh>>::new());
    let draw = Cell::new(0u64);
    let measure_draw = Cell::new(true);
    let mut f = |ui: &mut Ui| {
        let feather = 1.0 / ui.ctx().pixels_per_point();
        let painter = ui.painter();
        let paint = || paint_fan(painter, &mut pool.borrow_mut(), &fan, feather);
        if measure_draw.get() {
            draw.set(alloc_count::count(paint).1);
        } else {
            paint();
        }
    };
    for _ in 0..5 {
        let out = rig.frame(vec![], &mut f);
        let _ = rig.ctx().tessellate(out.shapes, ppp);
    }
    measure_draw.set(false);
    let (_, whole) = alloc_count::count(|| {
        let out = rig.frame(vec![], &mut f);
        rig.ctx().tessellate(out.shapes, ppp).len()
    });
    let out = rig.frame(vec![], &mut f);
    let plate = out
        .flat()
        .into_iter()
        .find_map(|s| match s {
            Shape::Mesh(m) if m.vertices.first().is_some_and(|v| v.color == PLATE_FILL) => {
                Some((*m).clone())
            }
            _ => None,
        })
        .expect("меш подложки");
    (draw.get(), whole, plate)
}

/// R-C2: подложка из выпуклых частей с растушёвкой только по контуру через
/// меш пула. Проверки здесь — геометрия (вершины полосы внутри контура,
/// внутренние вершины полосы у шва совпадают у обеих частей) и выделения
/// (не зависят от числа ячеек); покрытие растра — `scratchpad/p34_raster.py`
/// по выгрузке (`RADIAL_SPIKE_DUMP=<папка>`): треугольники меша при ppp 1 /
/// 1,25 / 1,5 / 2, для сравнения — те же части через `Path::fill`.
#[test]
fn s3_plate_selective_feather_mesh() {
    let dump = std::env::var_os("RADIAL_SPIKE_DUMP").map(std::path::PathBuf::from);
    let mut allocs = Vec::new();
    for n in [3, 7] {
        let fan = Fan3::new(n, s3_fan_b().hub, F_BR);
        for ppp in [1.0_f32, 1.25, 1.5, 2.0] {
            let f = 1.0 / ppp;
            let (draw, whole, plate) = fan_paint_frames(n, ppp);
            if ppp == 1.0 {
                allocs.push((n, draw, whole));
            }
            // Ничего не выходит за контур: все вершины меша — в контуре.
            for v in &plate.vertices {
                assert!(
                    parity_contains(&fan.plate, v.pos) || edge_dist(&fan.plate, v.pos) < 1e-3,
                    "n={n} ppp={ppp}: вершина {:?} вне контура",
                    v.pos
                );
            }
            // Швы: внутренняя вершина полосы у конца шва на контуре — побитово
            // та же у обеих частей (общее ребро без Т-стыка, растушёвка вдоль
            // шва совпадает).
            let inners: Vec<[Pos2; PART_MAX]> =
                fan.parts.iter().map(|q| plate_inner(&fan, q, f)).collect();
            let mut seams = 0;
            for (i, q) in fan.parts.iter().enumerate() {
                let k = q.pts.len();
                for e in 0..k {
                    if q.edge[e] {
                        continue;
                    }
                    for (end, &v) in [(e, &q.pts[e]), ((e + 1) % k, &q.pts[(e + 1) % k])] {
                        let on_contour = q.edge[(end + k - 1) % k] || q.edge[end];
                        if !on_contour {
                            continue;
                        }
                        for (j, r) in fan.parts.iter().enumerate() {
                            if j == i {
                                continue;
                            }
                            if let Some(g) = r.pts.iter().position(|&w| w == v) {
                                assert_eq!(
                                    inners[i][end], inners[j][g],
                                    "n={n} ppp={ppp}: шов {i}/{j} у {v:?}"
                                );
                                seams += 1;
                            }
                        }
                    }
                }
            }
            assert!(
                seams >= 2 * (n - 1),
                "n={n}: концов швов на контуре {seams}"
            );
            if let Some(dir) = &dump {
                let tag = (ppp * 100.0).round() as u32;
                write_tri(&dir.join(format!("p34_plate_{n}_{tag}.tri")), &plate);
                write_tri(
                    &dir.join(format!("p34_naive_{n}_{tag}.tri")),
                    &naive_plate_mesh(&fan, f),
                );
                write_geo(&dir.join(format!("p34_geo_{n}.txt")), &fan);
            }
        }
    }
    println!("s3 (в) выделения (n, рисование, кадр+тесселяция): {allocs:?}");
    assert_eq!(
        allocs[0].1, allocs[1].1,
        "рисование не растёт с числом ячеек"
    );
    assert_eq!(allocs[0].1, 0, "меш пула — без выделений");
    assert_eq!(allocs[0].2, allocs[1].2, "кадр целиком не растёт");
}

// ---------------------------------------------------------------------------
// (г) Тяга HUD с захватом относительно хаба (R-F5).

/// Сторона квадрата веера при `k = 1` (`FAN_BASE`) и полоса гистерезиса
/// ориентации.
const S3_SIDE: f32 = 317.0;
const S3_HYST: f32 = 16.0;

/// Ориентация `Auto` по положению хаба относительно центра рамки:
/// знаки четверти, куда раскрывается веер, с гистерезисом.
fn s3_orient(hub: Pos2, c: Pos2, prev: Vec2) -> Vec2 {
    let axis = |h: f32, c: f32, p: f32| {
        if h > c + S3_HYST {
            -1.0
        } else if h < c - S3_HYST {
            1.0
        } else {
            p
        }
    };
    Vec2::new(axis(hub.x, c.x, prev.x), axis(hub.y, c.y, prev.y))
}

/// `hub_offset`: хаб − центр квадрата (хаб — в углу, противоположном
/// раскрытию, на `inset` от его краёв).
fn s3_hub_offset(sign: Vec2) -> Vec2 {
    -sign * (0.5 * S3_SIDE - F_HUB_INSET)
}

#[derive(Default)]
struct GrabState {
    /// Захват в координатах слоя: относительно хаба и относительно центра
    /// (в кадре нажатия); тянет один из них.
    grab: Option<(Vec2, Vec2)>,
    dragging: bool,
    hub: Pos2,
    sign: Vec2,
    center: Pos2,
}

#[derive(Default, Debug)]
struct GrabFrame {
    /// Экранная точка захваченной точки хаба (`T·(хаб + grab_хаба)`) и
    /// указатель.
    grabbed: Option<Pos2>,
    pointer: Option<Pos2>,
    dragged: bool,
    decided: bool,
    sign: Vec2,
    center: Pos2,
}

/// Тяга хаба веера в HUD ×1,25. `rebase`: хаб = `T⁻¹·p − grab_хаба`,
/// центр = хаб − `hub_offset(ориентация)`; иначе (как сейчас `place::hud`)
/// центр = `T⁻¹·p − grab_центра`, хаб = центр + `hub_offset`.
fn grab_run(rebase: bool) -> Vec<GrabFrame> {
    let t = TSTransform {
        scaling: 1.25,
        translation: Vec2::new(40.0, 30.0),
    };
    let rig = Rig::new([1000.0, 800.0]).warmed_up();
    let host = t.inverse() * rig.screen_rect();
    let start = Pos2::new(host.min.x + 120.0, host.min.y + 120.0);
    let st = RefCell::new(GrabState {
        hub: start,
        sign: s3_orient(start, host.center(), Vec2::splat(1.0)),
        ..GrabState::default()
    });
    let log = RefCell::new(Vec::<GrabFrame>::new());
    let hub_id = Id::unique("s3_drag_hub");
    let mut f = |ui: &mut Ui| {
        let ctx = ui.ctx().clone();
        ctx.set_transform_layer(hud_layer(), t);
        let from = ctx
            .layer_transform_to_global(hud_layer())
            .map_or(TSTransform::IDENTITY, |g| g.inverse());
        let (down, decided, latest) = ctx.input(|i| {
            (
                i.pointer.primary_down(),
                i.pointer.is_decidedly_dragging(),
                i.pointer.latest_pos(),
            )
        });
        let mut s = st.borrow_mut();
        // Перенос — до регистрации (как `place::hud::drag`).
        if let (Some(g), Some(p)) = (s.grab, latest)
            && (decided || s.dragging)
        {
            s.dragging = true;
            let lp = from * p;
            if rebase {
                s.hub = lp - g.0;
            } else {
                let center = lp - g.1;
                s.hub = center + s3_hub_offset(s.sign);
            }
        }
        s.sign = s3_orient(s.hub, host.center(), s.sign);
        s.center = s.hub - s3_hub_offset(s.sign);
        let hub = s.hub;
        let mut dragged = false;
        let _ = show_hud(&ctx, hud_layer(), |hud| {
            let r = hud.interact(
                Rect::from_center_size(hub, Vec2::splat(2.0 * F_HUB_A)),
                hub_id,
                node_sense(),
            );
            dragged = r.dragged();
            if s.grab.is_none()
                && r.is_pointer_button_down_on()
                && let Some(o) = ctx.input(|i| i.pointer.press_origin())
            {
                let o = from * o;
                s.grab = Some((o - hub, o - s.center));
            }
        });
        set_hud_state(
            &ctx,
            hud_layer(),
            Some(Rect::from_center_size(hub, Vec2::splat(2.0 * F_HUB_A))),
        );
        let grabbed = s.grab.map(|g| t * (s.hub + g.0));
        log.borrow_mut().push(GrabFrame {
            grabbed: grabbed.filter(|_| s.dragging),
            pointer: latest,
            dragged,
            decided,
            sign: s.sign,
            center: s.center,
        });
        if !down {
            s.grab = None;
            s.dragging = false;
        }
    };
    rig.settle(2, &mut f);
    // Нажатие в стороне от центра хаба, путь через центр рамки по диагонали
    // и назад; шаг 7 pt экрана.
    let p0 = t * (start + Vec2::new(6.0, -4.0));
    rig.frame(vec![Event::PointerMoved(p0)], &mut f);
    rig.frame(ev::press(p0, M), &mut f);
    log.borrow_mut().clear();
    let end = t * (host.max - Vec2::splat(140.0));
    let steps = ((end - p0).length() / 7.0).ceil() as usize;
    let mut path: Vec<Pos2> = (1..=steps)
        .map(|i| p0 + (end - p0) * (i as f32 / steps as f32))
        .collect();
    let back: Vec<Pos2> = path.iter().rev().skip(1).copied().collect();
    path.extend(back);
    for p in &path {
        rig.frame(vec![Event::PointerMoved(*p)], &mut f);
    }
    let last = *path.last().expect("путь");
    rig.frame(ev::release(last, M), &mut f);
    log.into_inner()
}

/// R-F5: при смене ориентации посреди тяги центр квадрата пересчитывается от
/// хаба, захват — относительно хаба: захваченная точка хаба под указателем
/// на каждом кадре после решения тяги (± 0,5 pt), egui не теряет тягу
/// (`dragged()` каждый кадр), указатель `latest_pos` — экранный, перевод в
/// слой — `T⁻¹`. Захват относительно центра (как `place::hud` сейчас)
/// уводит хаб из-под указателя на вектор смены `hub_offset`.
#[test]
fn s3_hud_drag_grab_rebase_keeps_point_under_pointer() {
    let frames = grab_run(true);
    let decided_at = frames.iter().position(|g| g.decided).expect("тяга решена");
    let mut flips = 0;
    let mut max_err = 0.0_f32;
    let mut max_jump = 0.0_f32;
    for w in frames.windows(2) {
        if w[1].sign != w[0].sign {
            flips += 1;
            max_jump = max_jump.max(w[1].center.distance(w[0].center));
        }
    }
    for (k, g) in frames.iter().enumerate().take(frames.len() - 1) {
        if k < decided_at {
            continue;
        }
        let (Some(a), Some(p)) = (g.grabbed, g.pointer) else {
            panic!("кадр {k}: нет захвата или указателя: {g:?}");
        };
        max_err = max_err.max(a.distance(p));
        assert!(a.distance(p) <= 0.5, "кадр {k}: {a:?} / {p:?}");
        assert!(g.dragged, "кадр {k}: egui держит тягу");
    }
    assert!(flips >= 2, "ориентация менялась туда и обратно: {flips}");
    assert!(
        max_jump > 200.0,
        "центр квадрата прыгает на смене: {max_jump}"
    );

    let naive = grab_run(false);
    let mut naive_err = 0.0_f32;
    let mut naive_dragged = true;
    for g in naive.iter().take(naive.len() - 1).skip(decided_at) {
        if let (Some(a), Some(p)) = (g.grabbed, g.pointer) {
            naive_err = naive_err.max(a.distance(p));
        }
        naive_dragged &= g.dragged;
    }
    println!(
        "s3 (г): кадров {}, решение тяги на {decided_at}, смен ориентации {flips}, прыжок центра {max_jump:.1} pt слоя, \
         ошибка точки хаба {max_err:.3} pt; захват центра — точка хаба уходит на {naive_err:.1} pt экрана, dragged каждый кадр {naive_dragged}",
        frames.len()
    );
    assert!(max_err <= 0.5);
    assert!(naive_err > 100.0, "захват центра уводит хаб: {naive_err}");
    assert!(
        naive_dragged,
        "egui держит тягу и когда виджет ушёл из-под указателя"
    );
}

// ===========================================================================
// Этап 4: колесо (`Wheel`). Тесты `s4_*`. Сцена 400 × 400: мир — холст
// `CLICK | DRAG` на весь экран (`Plain`), `ScrollArea` или `Scene`; «колесо» —
// слой `Foreground` без `Area` (как у HUD), открываемый кодом теста в кадре
// нажатия, как это сделает приложение; площадь жеста `Sense::drag()` на
// `content_rect`, захват тяги — `ctx.set_dragged_id` (context.rs:4776).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum W4 {
    Plain,
    Scroll,
    Scene,
}

/// Что видел код за один кадр.
#[derive(Clone, Copy, Debug, Default)]
struct F4 {
    clicked: bool,
    secondary: bool,
    menu: bool,
    canvas_dragged: bool,
    canvas_started: bool,
    area_dragged: bool,
    area_started: bool,
    area_stopped: bool,
    any_down: bool,
    focused: bool,
    has_pos: bool,
    over_egui: bool,
    closed: bool,
}

struct S4 {
    world: W4,
    /// Захватывать ли тягу в кадре открытия (иначе — контроль).
    capture: bool,
    /// Открывать ли колесо по `any_pressed` (иначе — по `any_down`).
    by_pressed: bool,
    /// Закрывать ли по нажатию вне egui (с защитой кадра открытия или без).
    close_rule: Cell<Option<bool>>,
    open: Cell<bool>,
    opened_with_down: Cell<Option<bool>>,
    offset: Cell<Vec2>,
    scene: Cell<Rect>,
    moved: Cell<bool>,
    last: Cell<F4>,
}

impl S4 {
    fn new(world: W4, capture: bool) -> Self {
        Self {
            world,
            capture,
            by_pressed: false,
            close_rule: Cell::new(None),
            open: Cell::new(false),
            opened_with_down: Cell::new(None),
            offset: Cell::new(Vec2::ZERO),
            scene: Cell::new(Rect::from_min_size(Pos2::ZERO, Vec2::splat(400.0))),
            moved: Cell::new(false),
            last: Cell::new(F4::default()),
        }
    }

    fn body(&self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let mut f = F4::default();
        let (any_down, pressed, focused, pos) = ctx.input(|i| {
            (
                i.pointer.any_down(),
                i.pointer.any_pressed(),
                i.focused,
                i.pointer.hover_pos(),
            )
        });
        f.any_down = any_down;
        f.focused = focused;
        f.has_pos = pos.is_some();
        match self.world {
            W4::Plain => {
                let r = ui.interact(
                    ctx.content_rect(),
                    Id::unique("s4_canvas"),
                    Sense::click_and_drag(),
                );
                f.clicked = r.clicked();
                f.secondary = r.secondary_clicked();
                f.canvas_dragged = r.dragged();
                f.canvas_started = r.drag_started();
                let mut menu = false;
                r.context_menu(|_| menu = true);
                f.menu = menu;
            }
            W4::Scroll => {
                let out = ScrollArea::both()
                    .scroll_source(egui::scroll_area::ScrollSource::ALL)
                    .id_salt("s4_scroll")
                    .show(ui, |ui| {
                        ui.allocate_exact_size(Vec2::splat(4000.0), Sense::hover());
                    });
                let off = out.state.clamped_offset();
                self.moved
                    .set(self.moved.get() | (off != self.offset.get()));
                self.offset.set(off);
            }
            W4::Scene => {
                let mut r = self.scene.get();
                let _ = egui::Scene::new().show(ui, &mut r, |ui| {
                    ui.label("мир");
                });
                self.moved.set(self.moved.get() | (r != self.scene.get()));
                self.scene.set(r);
            }
        }
        let trigger = if self.by_pressed { pressed } else { any_down };
        let first = !self.open.get() && trigger;
        if first {
            self.open.set(true);
            self.opened_with_down.set(Some(any_down));
        }
        if self.open.get() {
            let layer = LayerId::new(Order::Foreground, Id::unique("s4_wheel"));
            let gid = Id::unique("s4_gesture");
            let rect = ctx.content_rect();
            show_hud(&ctx, layer, |hud| {
                if first && self.capture && any_down {
                    ctx.set_dragged_id(gid);
                }
                let r = hud.interact(rect, gid, Sense::drag());
                f.area_dragged = r.dragged();
                f.area_started = r.drag_started();
                f.area_stopped = r.drag_stopped();
            });
            // Правило закрытия смотрит состояние слоёв **до** `set_state` этого
            // кадра: слой открытия ещё не в `Areas`.
            let over_before = ctx.is_pointer_over_egui();
            if let Some(guard) = self.close_rule.get()
                && pressed
                && !over_before
                && !(guard && first)
            {
                self.open.set(false);
                f.closed = true;
            }
            set_hud_state(&ctx, layer, Some(rect));
            f.over_egui = ctx.is_pointer_over_egui();
        }
        self.last.set(f);
    }
}

const S4_P: Pos2 = Pos2::new(200.0, 200.0);

fn s4_run(st: &S4, rig: &Rig, events: Vec<Event>) -> F4 {
    let _ = rig.frame(events, |ui| st.body(ui));
    st.last.get()
}

/// Нажатие, `steps` движений до `to`, отпускание; журнал кадров.
fn s4_gesture(st: &S4, rig: &Rig, to: Pos2, steps: usize) -> Vec<F4> {
    let mut log = vec![s4_run(st, rig, ev::press(S4_P, M))];
    for i in 1..=steps {
        let p = S4_P + (to - S4_P) * (i as f32 / steps as f32);
        log.push(s4_run(st, rig, vec![Event::PointerMoved(p)]));
    }
    log.push(s4_run(st, rig, ev::release(to, M)));
    log
}

fn s4_ready(st: &S4) -> Rig {
    let rig = rig();
    for _ in 0..3 {
        s4_run(st, &rig, Vec::new());
    }
    s4_run(st, &rig, vec![Event::PointerMoved(S4_P)]);
    rig
}

/// (а) Захват тяги в кадре нажатия: холст не получает ни `drag_started`, ни
/// `dragged` ни в одном кадре, площадь — `dragged()` до отпускания и
/// `drag_stopped()` в кадре отпускания. Контроль без захвата: холст тянется.
#[test]
fn s4_set_dragged_id_in_press_frame_blocks_world_drag() {
    let st = S4::new(W4::Plain, true);
    let rig = s4_ready(&st);
    let log = s4_gesture(&st, &rig, S4_P + Vec2::new(60.0, -40.0), 8);
    assert!(st.open.get() && st.opened_with_down.get() == Some(true));
    for (k, f) in log.iter().enumerate() {
        assert!(!f.canvas_dragged && !f.canvas_started, "кадр {k}: {f:?}");
    }
    let n = log.len();
    for (k, f) in log.iter().enumerate().take(n - 1).skip(1) {
        assert!(f.area_dragged, "кадр {k}: площадь тянется: {f:?}");
    }
    assert!(log[n - 1].area_stopped, "отпускание: {:?}", log[n - 1]);
    assert!(!log[n - 1].clicked);

    let st = S4::new(W4::Plain, false);
    let rig = s4_ready(&st);
    let log = s4_gesture(&st, &rig, S4_P + Vec2::new(60.0, -40.0), 8);
    assert!(
        log.iter().any(|f| f.canvas_dragged),
        "контроль: без захвата тянется холст"
    );
}

/// Сдвиг больше `max_click_dist` (6 pt): холст не получает клик ни с
/// захватом, ни без.
#[test]
fn s4_release_after_move_no_world_click() {
    for capture in [true, false] {
        let st = S4::new(W4::Plain, capture);
        let rig = s4_ready(&st);
        let log = s4_gesture(&st, &rig, S4_P + Vec2::new(30.0, 0.0), 3);
        assert!(!log.iter().any(|f| f.clicked), "capture={capture}");
    }
}

/// Без сдвига холст получает `clicked()` (interaction.rs:174: клик решается
/// по `potential_click_id`, взятому при нажатии, до кода колеса; захват тяги
/// его не снимает) — R-W9 в силе. То же для вторичной кнопки: холст получает
/// `secondary_clicked()` и открывает своё `context_menu`.
#[test]
fn s4_release_without_move_world_click() {
    let st = S4::new(W4::Plain, true);
    let rig = s4_ready(&st);
    let log = s4_gesture(&st, &rig, S4_P, 0);
    println!("s4 без сдвига, первичная: {:?}", log.last());
    assert!(log.last().unwrap().clicked, "R-W9: холст получает клик");

    let st = S4::new(W4::Plain, true);
    let rig = s4_ready(&st);
    let _ = s4_run(
        &st,
        &rig,
        vec![
            Event::PointerMoved(S4_P),
            ev::pointer_button(S4_P, PointerButton::Secondary, true, M),
        ],
    );
    let f = s4_run(
        &st,
        &rig,
        vec![ev::pointer_button(S4_P, PointerButton::Secondary, false, M)],
    );
    println!("s4 без сдвига, вторичная: {f:?}");
    assert!(f.secondary, "вторичный клик достаётся холсту");
    let f = s4_run(&st, &rig, Vec::new());
    assert!(f.menu, "context_menu холста открыт: {f:?}");
}

/// (б) Указатель ушёл за рамку: площадь по-прежнему `dragged()`, отпускание
/// где угодно — `drag_stopped()`.
#[test]
fn s4_gesture_widget_dragged_outside_rect() {
    let st = S4::new(W4::Plain, true);
    let rig = s4_ready(&st);
    let out = Pos2::new(-60.0, 520.0);
    let log = s4_gesture(&st, &rig, out, 4);
    let n = log.len();
    for (k, f) in log.iter().enumerate().take(n - 1).skip(1) {
        assert!(f.area_dragged, "кадр {k}: {f:?}");
    }
    assert!(log[n - 1].area_stopped);
}

/// Esc (interaction.rs:137) снимает тягу: площадь больше не `dragged()` и
/// не тянется заново, пока кнопка зажата; `any_down` остаётся — отмену
/// действия по отпусканию колесо делает само.
#[test]
fn s4_escape_aborts_gesture() {
    let st = S4::new(W4::Plain, true);
    let rig = s4_ready(&st);
    let _ = s4_run(&st, &rig, ev::press(S4_P, M));
    let _ = s4_run(
        &st,
        &rig,
        vec![Event::PointerMoved(S4_P + Vec2::new(40.0, 0.0))],
    );
    let f = s4_run(&st, &rig, ev::key(Key::Escape, M));
    assert!(f.area_stopped && !f.area_dragged, "{f:?}");
    assert!(f.any_down, "кнопка всё ещё зажата");
    for dx in [50.0, 60.0] {
        let f = s4_run(
            &st,
            &rig,
            vec![Event::PointerMoved(S4_P + Vec2::new(dx, 0.0))],
        );
        assert!(!f.area_dragged && !f.area_started, "{f:?}");
    }
}

/// `WindowFocused(false)`: egui не отпускает кнопку (input_state/mod.rs:443
/// чистит только клавиши и модификаторы) — `any_down` и тяга остаются, но
/// `InputState::focused` становится ложным: отмена колеса — по `!focused`.
#[test]
fn s4_focus_lost_mid_gesture() {
    let st = S4::new(W4::Plain, true);
    let rig = s4_ready(&st);
    let _ = s4_run(&st, &rig, ev::press(S4_P, M));
    let _ = s4_run(
        &st,
        &rig,
        vec![Event::PointerMoved(S4_P + Vec2::new(40.0, 0.0))],
    );
    rig.set_focused(false);
    let f = s4_run(&st, &rig, vec![Event::WindowFocused(false)]);
    println!("s4 потеря фокуса: {f:?}");
    assert!(!f.focused, "{f:?}");
    assert!(f.any_down && f.area_dragged, "кнопка и тяга живы: {f:?}");
}

/// `PointerGone`: позиции нет, `any_down` и тяга остаются (input_state/
/// mod.rs:1219 — не отпускание); отмена колеса — по `hover_pos == None`.
#[test]
fn s4_pointer_gone_mid_gesture() {
    let st = S4::new(W4::Plain, true);
    let rig = s4_ready(&st);
    let _ = s4_run(&st, &rig, ev::press(S4_P, M));
    let _ = s4_run(
        &st,
        &rig,
        vec![Event::PointerMoved(S4_P + Vec2::new(40.0, 0.0))],
    );
    let f = s4_run(&st, &rig, vec![Event::PointerGone]);
    println!("s4 PointerGone: {f:?}");
    assert!(!f.has_pos, "{f:?}");
    assert!(f.any_down && f.area_dragged, "{f:?}");
}

/// (в) W8: `ScrollArea` и `Scene` под колесом не двигаются за весь жест;
/// контроль без захвата — мир едет. Колесо мыши во время жеста над слоем
/// колеса миру не уходит.
#[test]
fn s4_scroll_area_and_scene_not_panned_during_gesture() {
    for world in [W4::Scroll, W4::Scene] {
        let st = S4::new(world, true);
        let rig = s4_ready(&st);
        st.moved.set(false);
        let log = s4_gesture(&st, &rig, S4_P + Vec2::new(-80.0, -90.0), 8);
        assert!(!st.moved.get(), "{world:?}: мир не должен двигаться");
        assert!(log[1].area_dragged);

        let st = S4::new(world, false);
        let rig = s4_ready(&st);
        st.moved.set(false);
        let _ = s4_gesture(&st, &rig, S4_P + Vec2::new(-80.0, -90.0), 8);
        assert!(st.moved.get(), "{world:?}: контроль — без захвата мир едет");

        // Колесо мыши посреди жеста (кнопка зажата).
        let st = S4::new(world, true);
        let rig = s4_ready(&st);
        let _ = s4_run(&st, &rig, ev::press(S4_P, M));
        st.moved.set(false);
        for _ in 0..3 {
            let _ = s4_run(
                &st,
                &rig,
                vec![
                    Event::PointerMoved(S4_P),
                    ev::wheel(Vec2::new(0.0, -120.0), M),
                ],
            );
        }
        println!(
            "s4 колесо мыши во время жеста, {world:?}: мир сдвинут = {}",
            st.moved.get()
        );
        assert!(!st.moved.get(), "{world:?}: колесо мыши миру не уходит");
    }
}

/// (г) Нажатие кадра открытия не закрывает колесо: в этом кадре слой ещё не
/// в `Areas`, `is_pointer_over_egui` ложен — правило «закрыть по нажатию вне»
/// без защиты кадра открытия закрыло бы его (контроль), с защитой — нет, и
/// дальше нажатия попадают на слой.
#[test]
fn s4_open_frame_press_not_close() {
    let st = S4::new(W4::Plain, true);
    st.close_rule.set(Some(false));
    let rig = s4_ready(&st);
    let f = s4_run(&st, &rig, ev::press(S4_P, M));
    assert!(
        f.closed && f.over_egui,
        "контроль: без защиты закрыло бы; после set_state того же кадра слой уже над указателем: {f:?}"
    );

    let st = S4::new(W4::Plain, true);
    st.close_rule.set(Some(true));
    let rig = s4_ready(&st);
    let f = s4_run(&st, &rig, ev::press(S4_P, M));
    assert!(!f.closed && st.open.get(), "{f:?}");
    let _ = s4_run(&st, &rig, ev::release(S4_P, M));
    let f = s4_run(&st, &rig, ev::click(S4_P, M));
    assert!(
        f.over_egui && !f.closed,
        "следующее нажатие — над слоем: {f:?}"
    );
}

/// Нажатие и отпускание в одном кадре: `any_down` ложен — открытие по
/// `any_down` не случается; открытие по «нажатию» видит `any_down == false`,
/// значит жеста нет (режим «щелчком»), тяга не захватывается; мир получает
/// свой клик этого кадра.
#[test]
fn s4_press_release_same_frame() {
    let st = S4::new(W4::Plain, true);
    let rig = s4_ready(&st);
    let f = s4_run(&st, &rig, ev::click(S4_P, M));
    assert!(!f.any_down && !st.open.get(), "{f:?}");

    let mut st = S4::new(W4::Plain, true);
    st.by_pressed = true;
    let rig = s4_ready(&st);
    let f = s4_run(&st, &rig, ev::click(S4_P, M));
    assert!(st.open.get() && st.opened_with_down.get() == Some(false));
    assert!(f.clicked, "мир получил свой клик: {f:?}");
    let f = s4_run(&st, &rig, Vec::new());
    assert!(!f.area_dragged, "жеста нет: {f:?}");
}

/// (д) Восьмиугольные сектора под преобразованием слоя (`scaling` 1,5,
/// `ppp` 1,25/1,5/2): `hover_pos` слоя = `T⁻¹·p`, регистрация габаритом
/// сектора + `contains_pointer` и полуплоскости формы в координатах слоя
/// дают тот же сектор, что оракул в глобальных (через `T`).
#[test]
fn s4_octagon_sectors_hit_under_transform() {
    let t = TSTransform {
        scaling: 1.5,
        translation: Vec2::new(30.0, 20.0),
    };
    let c = Pos2::new(160.0, 160.0);
    // Сектор k: четырёхугольник между восьмиугольниками апофем 58 и 132;
    // вершины на лучах ±22,5°: r / cos 22,5°.
    let sector = |k: usize| -> [Pos2; 4] {
        let u = |deg: f32| Vec2::angled(deg.to_radians());
        let mid = -90.0 + 45.0 * k as f32;
        let rr = |r: f32| r / 22.5_f32.to_radians().cos();
        [
            c + u(mid - 22.5) * rr(58.0),
            c + u(mid - 22.5) * rr(132.0),
            c + u(mid + 22.5) * rr(132.0),
            c + u(mid + 22.5) * rr(58.0),
        ]
    };
    let inside = |q: &[Pos2; 4], p: Pos2| {
        let mut sign = 0.0_f32;
        for i in 0..4 {
            let (a, b) = (q[i], q[(i + 1) % 4]);
            let cr = (b - a).x * (p - a).y - (b - a).y * (p - a).x;
            if cr.abs() > 1e-4 {
                if sign == 0.0 {
                    sign = cr.signum();
                } else if sign != cr.signum() {
                    return false;
                }
            }
        }
        true
    };
    let find = |p: Pos2| (0..8).find(|&k| inside(&sector(k), p));
    let mut checked = 0;
    for ppp in [1.25_f32, 1.5, 2.0] {
        let rig = Rig::new([400.0, 400.0]).warmed_up();
        rig.ctx().set_pixels_per_point(ppp);
        let hit = Cell::new((None::<usize>, None::<Pos2>));
        let mut f = |ui: &mut Ui| {
            let ctx = ui.ctx().clone();
            ctx.set_transform_layer(hud_layer(), t);
            let from = ctx
                .layer_transform_to_global(hud_layer())
                .map_or(TSTransform::IDENTITY, |g| g.inverse());
            let mut found = None;
            let mut lp = None;
            show_hud(&ctx, hud_layer(), |hud| {
                for k in 0..8 {
                    let q = sector(k);
                    let bb = Rect::from_points(&q);
                    let r =
                        hud.interact(bb, Id::unique(("s4_sector", k)), Sense::CLICK | Sense::DRAG);
                    if let Some(p) = r.hover_pos() {
                        lp = Some(p);
                    }
                    let g = ctx.input(|i| i.pointer.hover_pos().unwrap_or_default());
                    if r.contains_pointer() && inside(&q, from * g) {
                        found = Some(k);
                    }
                }
            });
            set_hud_state(
                &ctx,
                hud_layer(),
                Some(Rect::from_center_size(c, Vec2::splat(320.0))),
            );
            hit.set((found, lp));
        };
        rig.settle(3, &mut f);
        let mut y = 20.0;
        while y < 380.0 {
            let mut x = 20.0;
            while x < 380.0 {
                let p = Pos2::new(x, y);
                rig.frame(vec![Event::PointerMoved(p)], &mut f);
                let local = t.inverse() * p;
                let (found, lp) = hit.get();
                assert_eq!(found, find(local), "ppp={ppp} p={p:?}");
                if let Some(lp) = lp {
                    assert!(
                        lp.distance(local) < 1e-2,
                        "ppp={ppp}: hover_pos {lp:?} / {local:?}"
                    );
                }
                checked += 1;
                x += 9.7;
            }
            y += 9.7;
        }
    }
    println!("s4 (д): точек {checked}");
    assert!(checked > 3 * 1000);
}
