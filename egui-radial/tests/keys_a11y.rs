//! Клавиатура, фокус, сочетания и доступность (Task 10, спека §7.7, §7.8).
//!
//! Сцена: экран 600 × 600, кнопка мира «До» слева (раньше панели в порядке
//! Tab), панель `Orbit::show_in` в квадрате 480 с центром (300, 300), кнопка
//! мира «После» справа (позже панели; цель пространственной навигации
//! стрелкой вправо). Клавиши подаются как у настоящего бэкенда: нажатие и
//! отпускание, модификаторы — событием `ModifiersChanged` (`ModifierSync`).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use egui::accesskit::{self, Action, NodeId, Role, Toggled};
use egui::epaint::RectShape;
use egui::{
    Button, Event, Id, Key, KeyboardShortcut, Modifiers, Pos2, Rect, Shape, StrokeKind, Ui, Vec2,
    Visuals, vec2,
};
use egui_radial::{
    Child, Focus, Node, Orbit, Radial, RadialEvent, RadialId, RadialState, RadialStyle, Size,
};
use egui_test_rig::{FrameOutput, ModifierSync, Rig, ev};

const M: Modifiers = Modifiers::NONE;
/// `Ctrl`, как его отдаёт бэкенд на Windows/Linux.
const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};
const C: Pos2 = Pos2::new(300.0, 300.0);
const RING: f32 = 124.0;

/// Центр места `i` из `n` (от верха по часовой).
fn node_pos(i: usize, n: usize) -> Pos2 {
    let a = (-90.0 + 360.0 * i as f32 / n as f32).to_radians();
    C + RING * vec2(a.cos(), a.sin())
}

fn square() -> Rect {
    Rect::from_center_size(C, Vec2::splat(480.0))
}

/// Цвет контура фокуса — свой, чтобы тесты видели именно `focus_ring`.
const FOCUS_RING: egui::Color32 = egui::Color32::from_rgb(1, 200, 3);

fn style() -> RadialStyle {
    let mut s = RadialStyle::from_visuals(&Visuals::dark());
    s.focus_ring = FOCUS_RING;
    s
}

fn rig() -> Rig {
    Rig::new([600.0, 600.0])
        .sync_modifiers(ModifierSync::FromKeys)
        .warmed_up()
}

/// Действие 1, действие 2, контейнер «Режим» (дети: действия 10, 11),
/// действие 4.
fn radial4() -> Radial<'static, u32> {
    Radial::new()
        .node(Node::new("Один", 1).id("n1"))
        .node(Node::new("Два", 2).id("n2"))
        .node(
            Node::container("Режим")
                .id("mode")
                .child(Child::new("Атака", 10).id("atk"))
                .child(Child::new("Защита", 11).id("def")),
        )
        .node(Node::new("Четыре", 4).id("n4"))
}

/// Десять действий `0..10` (две страницы при вместимости 8).
fn radial10() -> Radial<'static, u32> {
    let mut r = Radial::new();
    for i in 0..10u32 {
        r.push(Node::new(format!("Узел {i}"), i).id(("n", i)));
    }
    r
}

/// Сцена с настраиваемой панелью.
struct Scene {
    rig: Rig,
    radial: fn() -> Radial<'static, u32>,
    state: RefCell<RadialState>,
    events: RefCell<Vec<RadialEvent<u32>>>,
    focus: Cell<Focus>,
    request: Cell<bool>,
    focused: Cell<bool>,
    after_id: Cell<Option<Id>>,
    /// Запросы перерисовки из кода крейта (`Context::repaint_causes`).
    repaints: Cell<usize>,
}

impl Scene {
    fn new(radial: fn() -> Radial<'static, u32>) -> Self {
        Self::with_rig(rig(), radial)
    }

    fn with_rig(rig: Rig, radial: fn() -> Radial<'static, u32>) -> Self {
        Self {
            rig,
            radial,
            state: RefCell::default(),
            events: RefCell::default(),
            focus: Cell::new(Focus::Tab),
            request: Cell::new(false),
            focused: Cell::new(false),
            after_id: Cell::new(None),
            repaints: Cell::new(0),
        }
    }

    fn draw(&self, ui: &mut Ui) {
        let ours = ui
            .ctx()
            .repaint_causes()
            .iter()
            .filter(|c| c.file.contains("egui-radial"))
            .count();
        self.repaints.set(self.repaints.get() + ours);
        ui.put(
            Rect::from_center_size(Pos2::new(25.0, 300.0), Vec2::splat(30.0)),
            Button::new("До"),
        );
        let out = Orbit::new("keys")
            .style(style())
            .size(Size::Fixed(480.0))
            .focus(self.focus.get())
            .request_focus(self.request.take())
            .show_in(ui, square(), &(self.radial)(), &mut self.state.borrow_mut());
        let after = ui.put(
            Rect::from_center_size(Pos2::new(575.0, 300.0), Vec2::splat(30.0)),
            Button::new("После"),
        );
        self.after_id.set(Some(after.id));
        self.events.borrow_mut().extend(out.events);
        self.focused.set(out.focused);
    }

    fn frame(&self, events: Vec<Event>) -> FrameOutput {
        self.rig.frame(events, |ui| self.draw(ui))
    }

    fn key(&self, k: Key) -> FrameOutput {
        self.frame(ev::key(k, M))
    }

    fn take(&self) -> Vec<RadialEvent<u32>> {
        std::mem::take(&mut self.events.borrow_mut())
    }

    fn egui_focus(&self) -> Option<Id> {
        self.rig.ctx().memory(|m| m.focused())
    }

    /// Tab до хаба («До», затем хаб) и кадр, который просит хаб.
    fn tab_to_hub(&self) {
        self.frame(vec![]);
        self.key(Key::Tab);
        self.frame(vec![]);
        self.key(Key::Tab);
        self.frame(vec![]);
        assert!(self.focused.get(), "хаб получил фокус по Tab");
        self.take();
    }
}

fn act(a: u32) -> RadialEvent<u32> {
    RadialEvent::Action(a)
}

fn actions(evs: &[RadialEvent<u32>]) -> Vec<u32> {
    evs.iter()
        .filter_map(|e| match e {
            RadialEvent::Action(a) => Some(*a),
            _ => None,
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Клавиатура и фокус

#[test]
fn arrows_do_not_leave_via_egui_spatial_nav() {
    let s = Scene::new(radial4);
    s.tab_to_hub();
    let hub = s.egui_focus();
    for k in [
        Key::ArrowRight,
        Key::ArrowDown,
        Key::ArrowRight,
        Key::ArrowUp,
        Key::ArrowLeft,
    ] {
        s.key(k);
        assert!(s.focused.get(), "{k:?} увела фокус с панели");
        assert_eq!(s.egui_focus(), hub, "{k:?}: фокус остался у хаба");
        assert_ne!(s.egui_focus(), s.after_id.get());
    }
    // Хаб → 0 → 1 → 2 → 1 → 0: roving на «Один».
    s.key(Key::Enter);
    assert_eq!(actions(&s.take()), [1]);
}

#[test]
fn escape_reaches_engine_and_closes_chips_then_returns_focus() {
    let s = Scene::new(radial4);
    s.tab_to_hub();
    for _ in 0..3 {
        s.key(Key::ArrowRight); // хаб → «Один» → «Два» → «Режим»
    }
    s.key(Key::Enter);
    assert_eq!(
        s.take(),
        [RadialEvent::Opened(RadialId::new("mode"))],
        "Enter раскрыл контейнер"
    );
    // Roving ушёл на первый чип.
    s.key(Key::Enter);
    assert_eq!(actions(&s.take()), [10], "Enter по первому чипу");
    assert_eq!(s.state.borrow().open_id(), Some(RadialId::new("mode")));

    // Первый Esc: чипы закрыты, фокус у панели, roving — на родителе.
    s.key(Key::Escape);
    assert_eq!(s.state.borrow().open, None, "Esc дошёл до движка");
    assert!(s.focused.get(), "Esc с чипами фокус не снял");
    s.key(Key::Enter);
    assert_eq!(s.take(), [RadialEvent::Opened(RadialId::new("mode"))]);

    // Esc закрывает, следующий Esc отдаёт фокус миру.
    s.key(Key::Escape);
    assert!(s.focused.get());
    s.key(Key::Escape);
    assert!(!s.focused.get(), "второй Esc отдал фокус");
    assert!(!s.rig.ctx().egui_wants_keyboard_input());
}

#[test]
fn enter_on_roving_node_is_not_a_hub_click() {
    let s = Scene::new(radial4);
    s.tab_to_hub();
    s.key(Key::ArrowRight);
    s.key(Key::Enter);
    assert_eq!(
        s.take(),
        [act(1), RadialEvent::Selected(RadialId::new("n1"))],
        "Enter — выбор roving-узла, не нажатие хаба"
    );
    assert!(!s.state.borrow().collapsed);
    s.key(Key::Space);
    assert_eq!(actions(&s.take()), [1], "Space — так же");

    // Roving на хабе (после Home/End его нет; новая сцена): Enter — хаб.
    let s = Scene::new(radial4);
    s.tab_to_hub();
    s.key(Key::Enter);
    assert_eq!(s.take(), [RadialEvent::Collapsed(true)]);
}

#[test]
fn focus_off_does_not_set_wants_keyboard_input_after_click() {
    let s = Scene::new(radial4);
    s.focus.set(Focus::Off);
    s.frame(vec![]);
    s.frame(vec![]);
    s.frame(ev::click(node_pos(0, 4), M));
    assert_eq!(actions(&s.take()), [1]);
    assert!(!s.rig.ctx().egui_wants_keyboard_input());
    // Запрос фокуса при Off игнорируется, Tab хаб пропускает.
    s.request.set(true);
    s.frame(vec![]);
    assert!(!s.focused.get());
    s.key(Key::Tab);
    s.frame(vec![]);
    s.key(Key::Tab);
    s.frame(vec![]);
    assert_eq!(s.egui_focus(), s.after_id.get(), "До → После, мимо панели");

    // Хаб был в фокусе (режим Tab), затем режим Off и клик по узлу: фокус
    // отдан, клавиатура мира свободна.
    let s = Scene::new(radial4);
    s.tab_to_hub();
    s.focus.set(Focus::Off);
    s.frame(ev::click(node_pos(1, 4), M));
    s.frame(vec![]);
    assert_eq!(actions(&s.take()), [2]);
    assert!(!s.focused.get());
    assert!(!s.rig.ctx().egui_wants_keyboard_input());
}

/// `Focus::Off` (A4): Esc панели не принадлежит — ни с открытыми мышью
/// чипами, ни в кадре, где режим сменился на `Off` у панели в фокусе.
#[test]
fn focus_off_leaves_escape_to_world() {
    let s = Scene::new(radial4);
    s.focus.set(Focus::Off);
    s.frame(vec![]);
    s.frame(vec![]);
    s.frame(ev::click(node_pos(2, 4), M));
    assert_eq!(s.state.borrow().open_id(), Some(RadialId::new("mode")));
    s.key(Key::Escape);
    assert_eq!(
        s.state.borrow().open_id(),
        Some(RadialId::new("mode")),
        "Off: Esc чипы не закрыл — он миру"
    );

    // Панель в фокусе с раскрытыми чипами, режим → Off в кадре Esc.
    let s = Scene::new(radial4);
    s.tab_to_hub();
    for _ in 0..3 {
        s.key(Key::ArrowRight);
    }
    s.key(Key::Enter);
    assert_eq!(s.state.borrow().open_id(), Some(RadialId::new("mode")));
    s.focus.set(Focus::Off);
    s.key(Key::Escape);
    assert_eq!(
        s.state.borrow().open_id(),
        Some(RadialId::new("mode")),
        "после перехода в Off Esc не панели"
    );
    assert!(!s.focused.get());
    assert!(!s.rig.ctx().egui_wants_keyboard_input());
}

#[test]
fn home_end_wrap_and_page_node_reachable() {
    let s = Scene::new(radial10);
    s.tab_to_hub();
    s.key(Key::Home);
    s.key(Key::Enter);
    assert_eq!(actions(&s.take()), [0], "Home — первый узел");
    // Назад с первого — по кругу на циклический узел «Ещё».
    s.key(Key::ArrowLeft);
    s.key(Key::Enter);
    assert_eq!(s.take(), [RadialEvent::PageChanged(1)], "циклический узел");
    // Вторая страница: Home — её первый узел (7), End — циклический.
    s.key(Key::Home);
    s.key(Key::Enter);
    assert_eq!(actions(&s.take()), [7]);
    s.key(Key::End);
    s.key(Key::ArrowRight); // с последнего вперёд — по кругу к первому
    s.key(Key::Enter);
    assert_eq!(actions(&s.take()), [7]);
    s.key(Key::End);
    s.key(Key::Enter);
    assert_eq!(s.take(), [RadialEvent::PageChanged(0)], "«К началу»");
}

#[test]
fn tab_has_single_stop() {
    let s = Scene::new(radial4);
    s.frame(vec![]);
    s.key(Key::Tab);
    s.frame(vec![]);
    assert!(!s.focused.get(), "первый Tab — «До»");
    s.key(Key::Tab);
    s.frame(vec![]);
    assert!(s.focused.get(), "второй Tab — хаб");
    s.key(Key::Tab);
    s.frame(vec![]);
    assert!(!s.focused.get());
    assert_eq!(
        s.egui_focus(),
        s.after_id.get(),
        "третий Tab — сразу «После»: узлы не остановки Tab"
    );
    // Shift+Tab возвращает на хаб.
    s.frame(ev::key(Key::Tab, Modifiers::SHIFT));
    s.frame(vec![]);
    assert!(s.focused.get());
}

#[test]
fn first_frame_after_tab_requests_repaint_and_arrow_works_on_second() {
    let s = Scene::new(radial4);
    s.frame(vec![]);
    s.key(Key::Tab);
    s.frame(vec![]);
    s.frame(vec![]);
    s.repaints.set(0);
    s.key(Key::Tab); // хаб получает фокус
    assert!(s.focused.get());
    s.frame(vec![]); // кадр, о котором попросил хаб: в нём встаёт фильтр
    assert!(s.repaints.get() >= 1, "на gained_focus хаб попросил кадр");
    s.key(Key::ArrowRight);
    assert!(s.focused.get(), "стрелка во втором кадре фокус не увела");
    s.key(Key::Enter);
    assert_eq!(actions(&s.take()), [1]);
}

#[test]
fn focus_manual_only_by_request() {
    let s = Scene::new(radial4);
    s.focus.set(Focus::Manual);
    s.frame(vec![]);
    s.key(Key::Tab);
    s.frame(vec![]);
    s.key(Key::Tab);
    s.frame(vec![]);
    assert!(!s.focused.get(), "Manual — не остановка Tab");
    assert_eq!(s.egui_focus(), s.after_id.get());
    s.request.set(true);
    s.frame(vec![]);
    assert!(s.focused.get(), "фокус по запросу");
    s.frame(vec![]);
    s.key(Key::ArrowRight);
    s.key(Key::Enter);
    assert_eq!(actions(&s.take()), [1]);
    // Tab уходит с хаба дальше.
    s.key(Key::Tab);
    s.frame(vec![]);
    assert!(!s.focused.get());
}

#[test]
fn focus_ring_is_inside_the_shape() {
    let s = Scene::new(radial4);
    let ring = |out: &FrameOutput| -> Vec<(Pos2, f32)> {
        out.flat()
            .into_iter()
            .filter_map(|sh| match sh {
                Shape::Circle(c) if c.stroke.width == 1.0 && c.stroke.color == FOCUS_RING => {
                    Some((c.center, c.radius))
                }
                _ => None,
            })
            .collect()
    };
    let labels = |out: &FrameOutput, t: &str| out.texts().iter().filter(|x| *x == t).count();
    let out = s.frame(vec![]);
    assert!(ring(&out).is_empty(), "без фокуса контура нет");
    assert_eq!(labels(&out, "Один"), 0);

    s.tab_to_hub();
    let out = s.frame(vec![]);
    // Хаб r 30: штрих 1 px снаружи радиуса 28,5 (epaint 0.37) и полпикселя
    // растушёвки — внешний край ровно 30.
    assert_eq!(ring(&out), [(C, 28.5)]);

    let out = s.key(Key::ArrowRight);
    assert_eq!(ring(&out), [(node_pos(0, 4), 23.5)], "контур у roving-узла");
    assert_eq!(labels(&out, "Один"), 2, "подпись (Auto) и строка состояния");

    // Чип в фокусе: пилюля с контуром внутрь.
    s.key(Key::ArrowRight);
    s.key(Key::ArrowRight);
    s.key(Key::Enter);
    let mut out = s.frame(vec![]);
    for _ in 0..60 {
        out = s.frame(vec![]); // чипы долетают
    }
    let pills: Vec<RectShape> = out
        .rects()
        .into_iter()
        .filter(|r| r.stroke.color == FOCUS_RING && r.stroke.width == 1.0)
        .collect();
    assert_eq!(pills.len(), 1, "контур у одного чипа");
    assert_eq!(pills[0].stroke_kind, StrokeKind::Inside);
    assert_eq!(pills[0].rect.size(), vec2(78.0, 26.0));
    assert!(ring(&out).is_empty());
}

// ---------------------------------------------------------------------------
// Сочетания

fn sc(m: Modifiers, k: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(m, k)
}

#[test]
fn shortcuts_only_when_enabled_and_first_instance_wins() {
    let ra = || Radial::new().node(Node::new("A", 1).shortcut(sc(Modifiers::COMMAND, Key::K)));
    let rb = || Radial::new().node(Node::new("B", 2).shortcut(sc(Modifiers::COMMAND, Key::K)));
    let run = |a: (bool, bool), b: bool| {
        let rig = rig();
        let (mut sa, mut sb) = (RadialState::default(), RadialState::default());
        let mut got = Vec::new();
        let mut f = |ui: &mut Ui| {
            let oa = Orbit::new("a")
                .size(Size::Fixed(240.0))
                .shortcuts(a.0)
                .enabled(a.1)
                .show_in(
                    ui,
                    Rect::from_min_size(Pos2::ZERO, Vec2::splat(240.0)),
                    &ra(),
                    &mut sa,
                );
            let ob = Orbit::new("b")
                .size(Size::Fixed(240.0))
                .shortcuts(b)
                .show_in(
                    ui,
                    Rect::from_min_size(Pos2::new(300.0, 0.0), Vec2::splat(240.0)),
                    &rb(),
                    &mut sb,
                );
            got.extend(actions(&oa.events));
            got.extend(actions(&ob.events));
        };
        rig.frame(vec![], &mut f);
        rig.frame(ev::key(Key::K, CTRL), &mut f);
        got
    };
    assert_eq!(
        run((false, true), false),
        [0u32; 0],
        "по умолчанию выключены"
    );
    assert_eq!(run((true, true), true), [1], "выигрывает вызванный первым");
    assert_eq!(run((false, true), true), [2]);
    assert_eq!(run((true, false), true), [2], "выключенный не съедает");
}

#[test]
fn shortcut_does_not_steal_from_text_edit() {
    let r = || {
        Radial::new()
            .node(Node::new("F2", 1).shortcut(sc(M, Key::F2)))
            .node(Node::new("Отмена", 2).shortcut(sc(Modifiers::COMMAND, Key::Z)))
            .node(Node::new("Сохранить", 3).shortcut(sc(Modifiers::COMMAND, Key::S)))
    };
    let rig = rig();
    let (st, mut text) = (RefCell::new(RadialState::default()), String::new());
    let got = RefCell::new(Vec::new());
    let mut f = |ui: &mut Ui| {
        ui.text_edit_singleline(&mut text).request_focus();
        let out = Orbit::new("te")
            .shortcuts(true)
            .size(Size::Fixed(300.0))
            .show_in(
                ui,
                Rect::from_min_size(Pos2::new(0.0, 50.0), Vec2::splat(300.0)),
                &r(),
                &mut st.borrow_mut(),
            );
        got.borrow_mut().extend(actions(&out.events));
    };
    rig.frame(vec![], &mut f);
    rig.frame(vec![], &mut f);
    assert!(rig.ctx().text_edit_focused());
    rig.frame(ev::key(Key::F2, M), &mut f);
    rig.frame(ev::key(Key::Z, CTRL), &mut f);
    assert!(
        got.borrow().is_empty(),
        "без модификаторов и Ctrl+Z — полю: {:?}",
        got.borrow()
    );
    rig.frame(ev::key(Key::S, CTRL), &mut f);
    assert_eq!(*got.borrow(), [3], "Ctrl+S полю не нужен");
}

#[test]
fn shortcut_works_while_collapsed_and_on_other_page() {
    let r = || {
        let mut r = Radial::new();
        for i in 0..8u32 {
            r.push(Node::new(format!("Узел {i}"), i).id(("n", i)));
        }
        r.push(
            Node::toggle("Флаг", false)
                .id("flag")
                .shortcut(sc(Modifiers::COMMAND, Key::T)),
        );
        r.push(
            Node::new("Последний", 9)
                .id("last")
                .shortcut(sc(Modifiers::COMMAND, Key::K)),
        );
        r
    };
    let rig = rig();
    let st = RefCell::new(RadialState::default());
    let got = RefCell::new(Vec::new());
    let mut f = |ui: &mut Ui| {
        let out = Orbit::new("pg")
            .shortcuts(true)
            .size(Size::Fixed(480.0))
            .show_in(ui, square(), &r(), &mut st.borrow_mut());
        got.borrow_mut().extend(out.events);
    };
    rig.frame(vec![], &mut f);
    rig.frame(ev::key(Key::K, CTRL), &mut f);
    assert_eq!(
        *got.borrow(),
        [act(9), RadialEvent::Selected(RadialId::new("last"))],
        "узел второй страницы"
    );
    assert_eq!(st.borrow().page, 0, "страница не меняется");
    got.borrow_mut().clear();
    st.borrow_mut().collapsed = true;
    rig.frame(ev::key(Key::T, CTRL), &mut f);
    assert_eq!(
        *got.borrow(),
        [RadialEvent::Toggled {
            id: RadialId::new("flag"),
            on: true
        }],
        "свёрнутая панель"
    );
    assert!(st.borrow().collapsed);
}

// ---------------------------------------------------------------------------
// AccessKit

/// Дерево кадра: узлы и родитель каждого; проверка валидности (один
/// родитель, все подвешены).
struct Tree {
    nodes: HashMap<NodeId, accesskit::Node>,
    parent: HashMap<NodeId, NodeId>,
}

impl Tree {
    fn of(out: &FrameOutput) -> Self {
        let update = out.accesskit_update().expect("AccessKit включён");
        let root = update.tree.as_ref().expect("полное дерево").root;
        let nodes: HashMap<_, _> = update.nodes.iter().cloned().collect();
        let mut parent = HashMap::new();
        for (id, node) in &nodes {
            for child in node.children() {
                assert!(
                    parent.insert(*child, *id).is_none(),
                    "два родителя у {child:?}"
                );
            }
        }
        for id in nodes.keys() {
            assert!(
                *id == root || parent.contains_key(id),
                "узел {id:?} не подвешен"
            );
        }
        Self { nodes, parent }
    }

    fn by_label(&self, label: &str) -> (NodeId, &accesskit::Node) {
        let found: Vec<_> = self
            .nodes
            .iter()
            .filter(|(_, n)| n.label() == Some(label))
            .collect();
        assert_eq!(found.len(), 1, "узел «{label}»");
        (*found[0].0, found[0].1)
    }

    fn parent_of(&self, id: NodeId) -> (NodeId, &accesskit::Node) {
        let p = self.parent[&id];
        (p, &self.nodes[&p])
    }
}

fn ak(target: NodeId, action: Action) -> Event {
    Event::AccessKitActionRequest(accesskit::ActionRequest {
        action,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: None,
    })
}

fn a11y_rig() -> Rig {
    Rig::new([600.0, 600.0])
        .sync_modifiers(ModifierSync::FromKeys)
        .with_accesskit()
        .warmed_up()
}

/// Все виды узлов: действие, переключатель, шаг, индикатор, контейнер с
/// детьми, действие с отметкой.
fn radial_kinds() -> Radial<'static, u32> {
    Radial::new()
        .node(Node::new("Один", 1).id("n1"))
        .node(Node::toggle("Флаг", true).id("flag"))
        .node(Node::stepper("Порог", 0.5, 0.0..=1.0, 0.1).id("thr"))
        .node(Node::gauge("Цель", 0.3).id("tgt"))
        .node(
            Node::container("Режим")
                .id("mode")
                .child(Child::new("Атака", 10).id("atk"))
                .child(Child::toggle("Защита", false).id("def")),
        )
        .node(Node::new("Кисть", 6).id("brush").checked(true))
}

fn near(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-6)
}

#[test]
fn a11y_roles_and_states_by_node_kind() {
    let s = Scene::with_rig(a11y_rig(), radial_kinds);
    s.state.borrow_mut().select(RadialId::new("n1"));
    s.state.borrow_mut().set_open(Some(RadialId::new("mode")));
    s.frame(vec![]);
    let out = s.frame(vec![]);
    let t = Tree::of(&out);

    let (_, one) = t.by_label("Один");
    assert_eq!(one.role(), Role::Button);
    assert!(one.is_selected() == Some(true), "выбранное действие");
    let (_, flag) = t.by_label("Флаг");
    assert_eq!(
        (flag.role(), flag.toggled()),
        (Role::CheckBox, Some(Toggled::True))
    );
    let (_, thr) = t.by_label("Порог");
    assert_eq!(thr.role(), Role::SpinButton);
    assert!(near(thr.numeric_value(), 0.5));
    assert!(near(thr.min_numeric_value(), 0.0));
    assert!(near(thr.max_numeric_value(), 1.0));
    assert!(near(thr.numeric_value_step(), f64::from(0.1f32)));
    assert!(thr.supports_action(Action::Increment) && thr.supports_action(Action::Decrement));
    let (_, tgt) = t.by_label("Цель");
    assert_eq!(tgt.role(), Role::ProgressIndicator);
    assert!(near(tgt.numeric_value(), f64::from(0.3f32)));
    let (mode_id, mode) = t.by_label("Режим");
    assert_eq!(mode.role(), Role::Button);
    assert_eq!(mode.is_expanded(), Some(true));
    assert!(mode.supports_action(Action::Collapse));
    let (_, brush) = t.by_label("Кисть");
    assert_eq!(
        (brush.role(), brush.toggled()),
        (Role::RadioButton, Some(Toggled::True))
    );

    // Чипы — как их вид, во вложенной группе под раскрытым узлом.
    let (atk_id, atk) = t.by_label("Атака");
    assert_eq!(atk.role(), Role::Button);
    let (def_id, def) = t.by_label("Защита");
    assert_eq!(
        (def.role(), def.toggled()),
        (Role::CheckBox, Some(Toggled::False))
    );
    let (group_id, group) = t.parent_of(atk_id);
    assert_eq!(group.role(), Role::Group);
    assert_eq!(t.parent_of(def_id).0, group_id);
    assert_eq!(t.parent_of(group_id).0, mode_id, "группа — под «Режимом»");

    let (_, hub) = t.by_label("Свернуть");
    assert_eq!((hub.role(), hub.is_expanded()), (Role::Button, Some(true)));
}

#[test]
fn a11y_parent_is_menu_and_click_returns_action() {
    let s = Scene::with_rig(a11y_rig(), radial4);
    s.frame(vec![]);
    let out = s.frame(vec![]);
    let t = Tree::of(&out);
    let (one, _) = t.by_label("Один");
    let (panel, root) = t.parent_of(one);
    // Корень панели — роль размещения: `show_in` — навигация (меню — у
    // `show_popup`, панель инструментов — у `show_hud`).
    assert_eq!(root.role(), Role::Navigation);
    for label in ["Два", "Режим", "Четыре", "Свернуть"] {
        assert_eq!(
            t.parent_of(t.by_label(label).0).0,
            panel,
            "«{label}» в панели"
        );
    }
    s.frame(vec![ak(one, Action::Click)]);
    assert_eq!(
        s.take(),
        [act(1), RadialEvent::Selected(RadialId::new("n1"))]
    );
}

#[test]
fn a11y_position_in_set() {
    let s = Scene::with_rig(a11y_rig(), radial4);
    s.state.borrow_mut().set_open(Some(RadialId::new("mode")));
    s.frame(vec![]);
    let out = s.frame(vec![]);
    let t = Tree::of(&out);
    for (k, label) in ["Один", "Два", "Режим", "Четыре"].iter().enumerate() {
        let (_, n) = t.by_label(label);
        assert_eq!(
            (n.position_in_set(), n.size_of_set()),
            (Some(k + 1), Some(4))
        );
    }
    for (k, label) in ["Атака", "Защита"].iter().enumerate() {
        let (_, n) = t.by_label(label);
        assert_eq!(
            (n.position_in_set(), n.size_of_set()),
            (Some(k + 1), Some(2))
        );
    }
}

#[test]
fn a11y_focus_action_moves_roving() {
    let s = Scene::with_rig(a11y_rig(), radial4);
    s.frame(vec![]);
    let out = s.frame(vec![]);
    let (two, _) = Tree::of(&out).by_label("Два");
    s.frame(vec![ak(two, Action::Focus)]);
    assert!(s.focused.get(), "Focus к узлу отдал фокус хабу");
    let out = s.frame(vec![]);
    let t = Tree::of(&out);
    let (_, hub) = t.by_label("Свернуть");
    assert_eq!(hub.active_descendant(), Some(two), "хаб указывает на узел");
    s.key(Key::Enter);
    assert_eq!(actions(&s.take()), [2]);
}

#[test]
fn a11y_increment_on_stepper_returns_stepped() {
    let s = Scene::with_rig(a11y_rig(), radial_kinds);
    s.frame(vec![]);
    let out = s.frame(vec![]);
    let t = Tree::of(&out);
    let (thr, _) = t.by_label("Порог");
    let (mode, _) = t.by_label("Режим");
    s.frame(vec![ak(thr, Action::Increment)]);
    let id = RadialId::new("thr");
    let stepped = |evs: &[RadialEvent<u32>]| -> Vec<f32> {
        evs.iter()
            .filter_map(|e| match e {
                RadialEvent::Stepped { id: i, value } if *i == id => Some(*value),
                _ => None,
            })
            .collect()
    };
    let got = stepped(&s.take());
    assert!(got.len() == 1 && (got[0] - 0.6).abs() < 1e-5, "{got:?}");
    s.frame(vec![ak(thr, Action::Decrement)]);
    let got = stepped(&s.take());
    assert!(got.len() == 1 && (got[0] - 0.4).abs() < 1e-5, "{got:?}");
    // Expand / Collapse контейнера.
    s.frame(vec![ak(mode, Action::Expand)]);
    assert_eq!(s.take(), [RadialEvent::Opened(RadialId::new("mode"))]);
    s.frame(vec![ak(mode, Action::Collapse)]);
    assert_eq!(s.state.borrow().open, None);
}

/// Статус хаба (бейдж и прогресс `Orbit::hub`) — в описании узла хаба:
/// у свёрнутой панели это всё, что видно (ревью T17, п. 11).
#[test]
fn a11y_hub_describes_badge_and_progress() {
    use egui_radial::{Badge, Hub};
    let rig = a11y_rig();
    let mut st = RadialState::default();
    st.collapsed = true;
    let state = RefCell::new(st);
    let hub = RefCell::new(Hub::new().badge(Badge::count(3)).progress(0.45));
    let mut f = |ui: &mut Ui| {
        let _ = Orbit::new("hub-ak")
            .style(style())
            .size(Size::Fixed(480.0))
            .hub(hub.borrow().clone())
            .show_in(ui, square(), &radial4(), &mut state.borrow_mut());
    };
    let _ = rig.frame(vec![], &mut f);
    let out = rig.frame(vec![], &mut f);
    let tree = Tree::of(&out);
    let (_, n) = tree.by_label("Развернуть");
    assert_eq!(n.description(), Some("Счётчик: 3, Прогресс: 45 %"));

    *hub.borrow_mut() = Hub::new().badge(Badge::Critical);
    let out = rig.frame(vec![], &mut f);
    let tree = Tree::of(&out);
    assert_eq!(
        tree.by_label("Развернуть").1.description(),
        Some("Критично")
    );

    *hub.borrow_mut() = Hub::new();
    let out = rig.frame(vec![], &mut f);
    let tree = Tree::of(&out);
    assert_eq!(tree.by_label("Развернуть").1.description(), None);
}

// ---------------------------------------------------------------------------
// Соты (этап 2, Task 5): `HexField` и `HexOrbit` на публичном API.

mod hex {
    use super::*;
    use egui_radial::{HexField, HexOrbit};

    /// Узел `i` поля — в позиции `i` (`ring(0)`, `ring(1)`, … от верха по
    /// часовой): 0 — центр, 1 — (1, −1), 2 — (1, 0), 3 — (0, 1), 5 — (−1, 0),
    /// 7 — (1, −2), 36 — (1, −3).
    fn field(n: u32) -> Radial<'static, u32> {
        let mut r = Radial::new();
        for i in 0..n {
            r.push(Node::new(format!("Сота {i}"), i).id(("h", i)));
        }
        r
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Field,
        Orbit,
    }

    struct HexScene {
        rig: Rig,
        kind: Kind,
        nodes: u32,
        slots: bool,
        state: RefCell<RadialState>,
        events: RefCell<Vec<RadialEvent<u32>>>,
        focused: Cell<bool>,
    }

    impl HexScene {
        fn new(rig: Rig, kind: Kind, nodes: u32, slots: bool) -> Self {
            Self {
                rig,
                kind,
                nodes,
                slots,
                state: RefCell::default(),
                events: RefCell::default(),
                focused: Cell::new(false),
            }
        }

        fn draw(&self, ui: &mut Ui) {
            ui.put(
                Rect::from_center_size(Pos2::new(25.0, 300.0), Vec2::splat(30.0)),
                Button::new("До"),
            );
            let r = field(self.nodes);
            let st = &mut self.state.borrow_mut();
            let out = match self.kind {
                Kind::Field => HexField::new("hex")
                    .style(style())
                    .size(Size::Fixed(480.0))
                    .slots(self.slots)
                    .show_in(ui, square(), &r, st),
                Kind::Orbit => HexOrbit::new("hex")
                    .style(style())
                    .size(Size::Fixed(480.0))
                    .slots(self.slots)
                    .show_in(ui, square(), &r, st),
            };
            self.events.borrow_mut().extend(out.events);
            self.focused.set(out.focused);
        }

        fn frame(&self, events: Vec<Event>) -> FrameOutput {
            self.rig.frame(events, |ui| self.draw(ui))
        }

        fn key(&self, k: Key) -> FrameOutput {
            self.frame(ev::key(k, M))
        }

        fn take(&self) -> Vec<RadialEvent<u32>> {
            std::mem::take(&mut self.events.borrow_mut())
        }

        fn tab_to_hub(&self) {
            self.frame(vec![]);
            self.key(Key::Tab);
            self.frame(vec![]);
            self.key(Key::Tab);
            self.frame(vec![]);
            assert!(self.focused.get(), "хаб получил фокус по Tab");
            self.take();
        }

        /// Клавиши, затем Enter: события Enter.
        fn walk(&self, keys: &[Key]) -> Vec<RadialEvent<u32>> {
            for &k in keys {
                self.key(k);
            }
            self.take();
            self.key(Key::Enter);
            self.take()
        }
    }

    use Key::{ArrowDown as D, ArrowLeft as L, ArrowRight as R, ArrowUp as U, End, Home};

    #[test]
    fn hexfield_tab_focuses_hidden_hub_and_roving_starts_at_center() {
        let s = HexScene::new(rig(), Kind::Field, 37, false);
        s.tab_to_hub();
        assert_eq!(actions(&s.walk(&[])), [0], "roving — центральная клетка");
        assert!(s.focused.get());
    }

    #[test]
    fn hexfield_enter_activates_roving_cell_not_hub() {
        let s = HexScene::new(rig(), Kind::Field, 37, false);
        s.tab_to_hub();
        let evs = s.walk(&[R]);
        assert_eq!(actions(&evs), [2], "Enter — клетка (1, 0)");
        assert!(!evs.contains(&RadialEvent::HubClicked));
        assert!(!s.state.borrow().collapsed, "поле не сворачивается (R9)");
        // Стрелки в сторону и зигзаг по столбцу.
        assert_eq!(actions(&s.walk(&[Home, U])), [1]);
        assert_eq!(actions(&s.walk(&[Home, D])), [3]);
        assert_eq!(actions(&s.walk(&[Home, L])), [5]);
        assert_eq!(actions(&s.walk(&[Home, U, U])), [7]);
    }

    #[test]
    fn hexfield_home_goes_to_center() {
        let s = HexScene::new(rig(), Kind::Field, 37, false);
        s.tab_to_hub();
        assert_eq!(actions(&s.walk(&[R, R, U, Home])), [0]);
        assert_eq!(actions(&s.walk(&[End])), [36], "End — наибольшая позиция");
    }

    #[test]
    fn hexfield_click_on_center_cell_is_cell_action() {
        let s = HexScene::new(rig(), Kind::Field, 37, false);
        s.frame(vec![]);
        s.frame(ev::click(C, M));
        s.frame(vec![]);
        let evs = s.take();
        assert_eq!(actions(&evs), [0]);
        assert!(!evs.contains(&RadialEvent::HubClicked));
    }

    #[test]
    fn hexorbit_arrows_walk_ring_like_orbit() {
        let s = HexScene::new(rig(), Kind::Orbit, 5, false);
        s.tab_to_hub();
        // Хаб → 0 → 1 → 2 → 1: как у `Orbit`.
        assert_eq!(actions(&s.walk(&[R, R, R, L])), [1]);
        assert_eq!(actions(&s.walk(&[Home, D, U])), [0], "↓ вперёд, ↑ назад");
        assert_eq!(actions(&s.walk(&[U])), [4], "назад с первого — последний");
        assert_eq!(actions(&s.walk(&[Home])), [0]);
        assert_eq!(actions(&s.walk(&[End])), [4]);
    }

    #[test]
    fn free_slot_reachable_by_arrows_and_enter_requests_slot() {
        // 36 узлов: свободна одна позиция — 36, клетка (1, −3) в верхнем ряду.
        let s = HexScene::new(rig(), Kind::Field, 36, true);
        s.tab_to_hub();
        // ↑ (1, −1), ↑ (1, −2) по столбцу, ↑ (2, −3) — ничья правее, ← (1, −3).
        let evs = s.walk(&[U, U, U, L]);
        assert_eq!(evs, [RadialEvent::SlotRequested(36)]);
    }

    #[test]
    fn a11y_free_slot_is_button_and_click_requests_slot() {
        let s = HexScene::new(a11y_rig(), Kind::Field, 36, true);
        let _ = s.frame(vec![]);
        let out = s.frame(vec![]);
        let tree = Tree::of(&out);
        let (id, slot) = tree.by_label("Свободный слот");
        assert_eq!(slot.role(), Role::Button);
        assert!(slot.supports_action(Action::Click));
        assert_eq!(slot.position_in_set(), None, "слот не в «k из n»");
        let (_, hub) = tree.by_label("Поле сот");
        assert_eq!(hub.role(), Role::Group);
        assert!(hub.description().is_some(), "подсказка клавиш");
        s.take();
        let _ = s.frame(vec![ak(id, Action::Click)]);
        let _ = s.frame(vec![]);
        assert_eq!(s.take(), [RadialEvent::SlotRequested(36)]);
    }
}

// ---------------------------------------------------------------------------
// Колесо (Task 15–16, R-W8): клавиатура и AccessKit через публичный `Wheel`.

/// Шесть действий `0..5` (`n1` — контейнер «Набор» с `kids` детьми, действия
/// детей `100 + j`).
fn wheel_model(kids: usize) -> Radial<'static, u32> {
    wheel_model_with(kids, false)
}

/// То же; `hold` — у сектора 4 удержание `hold_to_confirm`.
fn wheel_model_with(kids: usize, hold: bool) -> Radial<'static, u32> {
    let mut r = Radial::new();
    for i in 0..6u32 {
        if i == 1 {
            let mut n = Node::container("Набор").id(("w", i));
            for j in 0..kids as u32 {
                n = n.child(Child::new(format!("Дитя {j}"), 100 + j).id(("wk", j)));
            }
            r.push(n);
        } else if i == 4 && hold {
            r.push(
                Node::new(format!("Сектор {i}"), i)
                    .id(("w", i))
                    .hold_to_confirm(std::time::Duration::from_millis(600)),
            );
        } else {
            r.push(Node::new(format!("Сектор {i}"), i).id(("w", i)));
        }
    }
    r
}

struct WScene {
    rig: Rig,
    state: RefCell<RadialState>,
    kids: usize,
    children: egui_radial::ChildrenStyle,
    events: RefCell<Vec<RadialEvent<u32>>>,
    focused: Cell<bool>,
    hold: Cell<bool>,
}

impl WScene {
    fn new(rig: Rig, kids: usize, children: egui_radial::ChildrenStyle) -> Self {
        Self {
            kids,
            children,
            rig: rig.sync_modifiers(ModifierSync::FromKeys).warmed_up(),
            state: RefCell::default(),
            events: RefCell::default(),
            focused: Cell::new(false),
            hold: Cell::new(false),
        }
    }

    fn draw(&self, ui: &mut Ui) {
        ui.put(
            Rect::from_center_size(Pos2::new(25.0, 300.0), Vec2::splat(30.0)),
            Button::new("До"),
        );
        let out = egui_radial::Wheel::new("wheelkeys")
            .style(style())
            .size(Size::Fixed(600.0))
            .children(self.children)
            .show_in(
                ui,
                Rect::from_center_size(C, Vec2::splat(600.0)),
                &wheel_model_with(self.kids, self.hold.get()),
                &mut self.state.borrow_mut(),
            );
        self.events.borrow_mut().extend(out.events);
        self.focused.set(out.focused);
    }

    fn frame(&self, events: Vec<Event>) -> FrameOutput {
        self.rig.frame(events, |ui| self.draw(ui))
    }

    /// Клавиша и кадр на последствия (горячий сектор уходит в кадр ниже).
    fn key(&self, k: Key) {
        self.frame(ev::key(k, M));
        self.frame(vec![]);
    }

    fn tab_to_hub(&self) {
        self.frame(vec![]);
        self.frame(ev::key(Key::Tab, M));
        self.frame(vec![]);
        self.frame(ev::key(Key::Tab, M));
        self.frame(vec![]);
        assert!(self.focused.get(), "хаб получил фокус по Tab");
        self.events.borrow_mut().clear();
    }

    fn actions(&self) -> Vec<u32> {
        actions(&std::mem::take(&mut *self.events.borrow_mut()))
    }

    /// Клавиши, затем Enter: действие roving-цели.
    fn walk(&self, keys: &[Key]) -> Vec<u32> {
        for &k in keys {
            self.key(k);
        }
        self.key(Key::Enter);
        self.actions()
    }
}

/// W5: цифры, стрелки по кругу, ↑ в детей, ↑ дальше, ↓ назад, ↓ из детей,
/// Enter — событие ребёнка, Esc — из детей, затем фокус миру.
#[test]
fn wheel_keys_digits_arrows_into_kids() {
    use Key::{
        ArrowDown as D, ArrowLeft as L, ArrowRight as R, ArrowUp as U, Escape as Esc, Home as H,
        Num3, Num9,
    };
    let s = WScene::new(
        Rig::new([600.0, 600.0]),
        3,
        egui_radial::ChildrenStyle::Tiles,
    );
    s.tab_to_hub();
    // `3` — действие узла 2; места 9 нет — ничего.
    s.key(Num3);
    assert_eq!(s.actions(), [2]);
    s.key(Num9);
    assert!(s.actions().is_empty());
    // ←/→ по кругу, включая переход через край.
    assert_eq!(s.walk(&[R]), [3]);
    assert_eq!(s.walk(&[H, L]), [5], "← от первого — к последнему");
    assert_eq!(s.walk(&[R]), [0], "→ от последнего — к первому");
    // ↑ с контейнера (он горячий вслед за roving) — в детей.
    s.key(R);
    s.key(U);
    assert_eq!(s.walk(&[]), [100], "Enter — действие первого ребёнка");
    assert_eq!(s.walk(&[U]), [101]);
    assert_eq!(s.walk(&[U]), [102]);
    assert_eq!(s.walk(&[U]), [102], "с последнего ↑ — остаёмся");
    assert_eq!(s.walk(&[D]), [101]);
    assert_eq!(s.walk(&[D]), [100]);
    // ↓ с первого — к сектору: Enter на контейнере действия не даёт.
    s.key(D);
    s.key(Key::Enter);
    assert!(s.actions().is_empty(), "после ↓ roving — сектор");
    // Esc из детей — к сектору, затем Esc отдаёт фокус миру.
    s.key(U);
    s.key(Esc);
    assert!(s.focused.get(), "первый Esc — только из детей");
    s.key(Esc);
    s.frame(vec![]);
    assert!(!s.focused.get(), "второй Esc отдаёт фокус миру");
}

/// Дети 10: 6 и «ещё…»; Enter на «ещё…» — следующая страница детей.
#[test]
fn wheel_more_tile_pages_kids() {
    use Key::{ArrowRight as R, ArrowUp as U, Home as H};
    let s = WScene::new(
        Rig::new([600.0, 600.0]),
        10,
        egui_radial::ChildrenStyle::Tiles,
    );
    s.tab_to_hub();
    s.key(H);
    s.key(R);
    s.key(U);
    for _ in 0..6 {
        s.key(U);
    }
    s.key(Key::Enter);
    assert!(s.actions().is_empty(), "«ещё…» — не действие");
    s.key(H);
    s.key(Key::Enter);
    assert_eq!(s.actions(), [106], "вторая страница: первый — седьмой");
}

/// AccessKit: дети — кнопки во вложенной группе под сектором; «ещё…» —
/// кнопка «Ещё (стр. 1 из 2)».
#[test]
fn wheel_tiles_and_callouts_a11y() {
    for children in [
        egui_radial::ChildrenStyle::Tiles,
        egui_radial::ChildrenStyle::Callouts,
    ] {
        let s = WScene::new(Rig::new([600.0, 600.0]).with_accesskit(), 10, children);
        s.tab_to_hub();
        s.key(Key::Home);
        s.key(Key::ArrowRight);
        let out = s.frame(vec![]);
        let update = out.accesskit_update().expect("AccessKit включён");
        let nodes: HashMap<NodeId, &accesskit::Node> =
            update.nodes.iter().map(|(id, n)| (*id, n)).collect();
        let by_label = |l: &str| {
            nodes
                .iter()
                .find(|(_, n)| n.label() == Some(l))
                .map(|(id, n)| (*id, *n))
                .unwrap_or_else(|| panic!("{children:?}: нет узла «{l}»"))
        };
        let (sector, _) = by_label("Набор");
        for l in ["Дитя 0", "Дитя 5"] {
            let (id, n) = by_label(l);
            assert_eq!(n.role(), Role::Button, "{l}");
            let parent_of = |c: NodeId| {
                nodes
                    .iter()
                    .find(|(_, p)| p.children().contains(&c))
                    .map(|(pid, p)| (*pid, p.role()))
            };
            let (group, role) = parent_of(id).expect("родитель ребёнка");
            assert_eq!(role, Role::Group, "{children:?}: {l}");
            assert_eq!(
                parent_of(group).map(|(p, _)| p),
                Some(sector),
                "{children:?}: родитель группы {l} — сектор"
            );
        }
        let (_, more) = by_label("Ещё (стр. 1 из 2)");
        assert_eq!(more.role(), Role::Button);
    }
}

/// Esc у popup-колеса: первый — из детей, второй — `Closed`.
#[test]
fn wheel_popup_escape_out_of_kids_then_closed() {
    let rig = Rig::new([600.0, 600.0])
        .sync_modifiers(ModifierSync::FromKeys)
        .warmed_up();
    let state = RefCell::<RadialState>::default();
    let events = RefCell::<Vec<RadialEvent<u32>>>::default();
    let open = Cell::new(true);
    let mut f = |ui: &mut Ui| {
        let ctx = ui.ctx().clone();
        let out = egui_radial::Wheel::new("popup-keys")
            .style(style())
            .animate(false)
            .show_popup(
                &ctx,
                C,
                open.get(),
                &wheel_model(3),
                &mut state.borrow_mut(),
            );
        if out.events.iter().any(|e| matches!(e, RadialEvent::Closed)) {
            open.set(false);
        }
        events.borrow_mut().extend(out.events);
    };
    for _ in 0..5 {
        rig.frame(vec![], &mut f);
    }
    let closed = |e: &RefCell<Vec<RadialEvent<u32>>>| {
        e.borrow()
            .iter()
            .filter(|e| matches!(e, RadialEvent::Closed))
            .count()
    };
    // Фокус у popup — на хабе; → сектор 0, → «Набор», ↑ — в детей.
    for k in [Key::ArrowRight, Key::ArrowRight, Key::ArrowUp] {
        rig.frame(ev::key(k, M), &mut f);
        rig.frame(vec![], &mut f);
    }
    events.borrow_mut().clear();
    rig.frame(ev::key(Key::Escape, M), &mut f);
    rig.frame(vec![], &mut f);
    assert_eq!(closed(&events), 0, "первый Esc — только из детей");
    rig.frame(ev::key(Key::Escape, M), &mut f);
    rig.frame(vec![], &mut f);
    assert_eq!(closed(&events), 1, "второй Esc закрывает popup");
    assert!(!open.get());
}

/// Цифра не обходит `hold_to_confirm`: на секторе с удержанием она только
/// ставит фокус, действие мгновенно не шлёт (как и сочетания клавиш).
#[test]
fn wheel_digit_does_not_bypass_hold_to_confirm() {
    let s = WScene::new(
        Rig::new([600.0, 600.0]),
        0,
        egui_radial::ChildrenStyle::Tiles,
    );
    s.hold.set(true);
    s.tab_to_hub();
    s.key(Key::Num5);
    assert!(s.actions().is_empty(), "удержание обойдено цифрой");
    s.key(Key::Num4);
    assert_eq!(s.actions(), [3], "обычный сектор — по цифре");
}
