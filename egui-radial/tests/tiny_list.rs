//! Список детей класса `Tiny` (Task 21 B, спека §4.3, §7.5): свой слой
//! `Tooltip` у раскрытого узла вместо чипов по дуге.
//!
//! Сцена: экран 1000 × 700; мир — холст `CLICK | DRAG` на весь экран (под
//! панелью, считает клики) и кнопка «Мир»; панель `show_in` в узкой
//! док-полосе 170 pt слева (`Size::Fit` → `Tiny`), либо HUD `show_hud`
//! 180 pt. Узлы и строки ищутся по дереву AccessKit (подпись → границы),
//! подложка списка — по своему цвету `RadialStyle::bg`.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use egui::accesskit::{self, Action, NodeId, Role, Toggled};
use egui::{Color32, Event, Id, Key, Modifiers, Pos2, Rect, Sense, Ui, Vec2, Visuals, pos2, vec2};
use egui_radial::{
    Badge, Child, Class, Focus, Glyph, Host, Node, Orbit, Radial, RadialEvent, RadialId,
    RadialState, RadialStyle,
};
use egui_test_rig::{FrameOutput, Rig, ev};

const M: Modifiers = Modifiers::NONE;
const SCREEN: [f32; 2] = [1000.0, 700.0];
/// Цвет подложки списка (и площади): свой, чтобы найти подложку в фигурах.
const LIST_BG: Color32 = Color32::from_rgb(7, 8, 9);
const HUD_BG: Color32 = Color32::from_rgb(70, 8, 9);
const HOLD: Duration = Duration::from_millis(300);

fn style() -> RadialStyle {
    let mut s = RadialStyle::from_visuals(&Visuals::dark());
    s.bg = LIST_BG;
    s.fill_opacity = 1.0;
    s
}

/// Модель сцены.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Model {
    /// «Список» с `n` детьми-действиями `100 + j` («Пункт j»), «А», «Б».
    Plain(usize),
    /// Дети всех видов (паритет с чипами, G5).
    Parity,
    /// Два контейнера по 3 ребёнка (быстрая смена A → B).
    Two,
    /// Дети с мусором: NaN, пустые подписи.
    Junk,
}

fn radial(m: Model, gauge: f32, thr: f32, on: bool) -> Radial<'static, u32> {
    let mut list = Node::container("Список").id("list");
    match m {
        Model::Plain(n) => {
            for j in 0..n {
                list.push_child(Child::new(format!("Пункт {j}"), 100 + j as u32).id(("c", j)));
            }
        }
        Model::Parity => {
            list = list
                .child(Child::toggle("Свет", on).id("light"))
                .child(
                    Child::stepper("Порог", thr, 0.0..=1.0, 0.1)
                        .id("thr")
                        .wheel_step(true),
                )
                .child(Child::gauge("Уровень", gauge).id("gauge"))
                .child(
                    Child::new("Почта", 201)
                        .id("mail")
                        .badge(Badge::count(7))
                        .progress(0.3)
                        .glyph(Glyph::new("\u{2605}")),
                )
                .child(Child::new("Огонь", 202).id("fire").hold_to_confirm(HOLD))
                .child(Child::new("Нельзя", 203).id("off").enabled(false));
        }
        Model::Two => {
            for j in 0..3 {
                list.push_child(Child::new(format!("Пункт {j}"), 100 + j).id(("c", j)));
            }
        }
        Model::Junk => {
            list = list
                .child(Child::new("", 301).id("empty"))
                .child(Child::gauge("Ничто", f32::NAN).id("nan"))
                .child(Child::stepper("Шаг", f32::NAN, f32::NAN..=f32::INFINITY, f32::NAN).id("s"))
                .child(
                    Child::new("x".repeat(500), 302)
                        .id("long")
                        .progress(f32::INFINITY),
                );
        }
    }
    let mut r = Radial::new().node(list);
    if m == Model::Two {
        let mut b = Node::container("Второй").id("two");
        for j in 0..3 {
            b.push_child(Child::new(format!("Второй {j}"), 400 + j).id(("d", j)));
        }
        r.push(b);
    }
    r = r
        .node(Node::new("А", 1).id("a"))
        .node(Node::new("Б", 2).id("b"));
    // Ещё узлы — у `Tiny` в кольце мест мало, страниц больше одной.
    for i in 0..8u32 {
        r.push(Node::new(format!("Н{i}"), 10 + i).id(("n", i)));
    }
    r
}

/// Где показана панель.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Where {
    /// `show_in` в прямоугольнике (док-полоса по умолчанию).
    Inline(Rect),
    /// `show_hud` 180 pt с центром в точке, рамка `host`.
    Hud(Pos2, Host),
}

fn dock() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(170.0, 700.0))
}

struct Scene {
    rig: Rig,
    model: Cell<Model>,
    place: Cell<Where>,
    state: RefCell<RadialState>,
    events: RefCell<Vec<RadialEvent<u32>>>,
    world_clicks: Cell<usize>,
    /// Прокрутка, оставшаяся миру после панели.
    world_wheel: Cell<Vec2>,
    button: Cell<Option<Id>>,
    class: Cell<Option<Class>>,
    focused: Cell<bool>,
    gauge: Cell<f32>,
    thr: Cell<f32>,
    light: Cell<bool>,
    /// Второй HUD с подложкой поверх списка (показан с какого-то кадра).
    cover: Cell<Option<Rect>>,
    cover_state: RefCell<RadialState>,
    /// Режим фокуса панели (`None` — умолчание размещения).
    focus: Cell<Option<Focus>>,
    /// Esc этого кадра дошёл до мира (панель его не съела).
    world_esc: Cell<bool>,
}

impl Scene {
    fn new(model: Model) -> Self {
        Self {
            rig: Rig::new(SCREEN).with_accesskit().warmed_up(),
            model: Cell::new(model),
            place: Cell::new(Where::Inline(dock())),
            state: RefCell::default(),
            events: RefCell::default(),
            world_clicks: Cell::new(0),
            world_wheel: Cell::new(Vec2::ZERO),
            button: Cell::new(None),
            class: Cell::new(None),
            focused: Cell::new(false),
            gauge: Cell::new(0.42),
            thr: Cell::new(0.5),
            light: Cell::new(true),
            cover: Cell::new(None),
            cover_state: RefCell::default(),
            focus: Cell::new(None),
            world_esc: Cell::new(false),
        }
    }

    fn draw(&self, ui: &mut Ui) {
        let w = ui.interact(
            ui.max_rect(),
            Id::unique("tl-world"),
            Sense::CLICK | Sense::DRAG,
        );
        if w.clicked() {
            self.world_clicks.set(self.world_clicks.get() + 1);
        }
        let r = radial(
            self.model.get(),
            self.gauge.get(),
            self.thr.get(),
            self.light.get(),
        );
        let mut o = Orbit::new("tiny").style(style());
        if let Some(f) = self.focus.get() {
            o = o.focus(f);
        }
        let out = match self.place.get() {
            Where::Inline(rect) => o.show_in(ui, rect, &r, &mut self.state.borrow_mut()),
            Where::Hud(at, host) => {
                let ctx = ui.ctx().clone();
                o.size(egui_radial::Size::Fixed(180.0))
                    .anchor(at)
                    .host(host)
                    .show_hud(&ctx, Id::unique("tl-hud"), &r, &mut self.state.borrow_mut())
            }
        };
        self.class.set(Some(out.class));
        self.focused.set(out.focused);
        for e in &out.events {
            match *e {
                RadialEvent::Toggled { id, on } if id == RadialId::new("light") => {
                    self.light.set(on);
                }
                RadialEvent::Stepped { id, value } if id == RadialId::new("thr") => {
                    self.thr.set(value);
                }
                _ => {}
            }
        }
        self.events.borrow_mut().extend(out.events);
        if let Some(rect) = self.cover.get() {
            // HUD, впервые показанный при открытом списке, с подложкой.
            let ctx = ui.ctx().clone();
            let mut s = style();
            s.bg = HUD_BG;
            let one = Radial::new().node(Node::new("Покрышка", 9u32));
            let _ = Orbit::new("cover")
                .style(s)
                .size(egui_radial::Size::Fixed(rect.width()))
                .anchor(rect.center())
                .backdrop(true)
                .show_hud(
                    &ctx,
                    Id::unique("tl-cover"),
                    &one,
                    &mut self.cover_state.borrow_mut(),
                );
        }
        // Кнопка мира — после панели (в порядке Tab панель первая).
        let b = ui.put(
            Rect::from_min_size(pos2(880.0, 10.0), vec2(100.0, 24.0)),
            egui::Button::new("Мир"),
        );
        self.button.set(Some(b.id));
        self.world_wheel.set(ui.input(|i| i.smooth_scroll_delta));
        self.world_esc.set(ui.input(|i| i.key_pressed(Key::Escape)));
    }

    fn frame(&self, events: Vec<Event>) -> FrameOutput {
        self.rig.frame(events, |ui| self.draw(ui))
    }

    fn idle(&self) -> FrameOutput {
        self.frame(vec![])
    }

    fn click(&self, p: Pos2) -> FrameOutput {
        let _ = self.frame(vec![Event::PointerMoved(p)]);
        self.frame(ev::click(p, M))
    }

    fn key(&self, k: Key) -> FrameOutput {
        self.frame(ev::key(k, M))
    }

    fn take(&self) -> Vec<RadialEvent<u32>> {
        std::mem::take(&mut self.events.borrow_mut())
    }

    fn open(&self) -> Option<u64> {
        self.state.borrow().open
    }

    /// Открыть список «Список» кликом по узлу; кадры до покоя.
    fn open_list(&self) {
        let out = self.idle();
        let p = rect_of(&out, "Список").center();
        let _ = self.click(p);
        self.settle();
        assert_eq!(self.open(), Some(RadialId::new("list").0), "список открыт");
    }

    fn settle(&self) {
        for _ in 0..90 {
            if self.idle().repaint_delay() == Duration::MAX {
                return;
            }
        }
    }
}

/// Фокус клавиатуры на «Список» и раскрытие Enter (после Tab — кадр: фильтр
/// фокуса egui встаёт со следующего кадра, иначе стрелку забирает
/// пространственная навигация).
fn open_by_keys(s: &Scene) {
    let _ = s.key(Key::Tab);
    let _ = s.idle();
    assert!(s.focused.get(), "фокус у панели");
    let _ = s.key(Key::ArrowRight);
    let _ = s.key(Key::Enter);
    s.settle();
    assert_eq!(
        s.open(),
        Some(RadialId::new("list").0),
        "Enter раскрыл список"
    );
}

fn ak_node<'o>(out: &'o FrameOutput, label: &str) -> Option<(NodeId, &'o accesskit::Node)> {
    out.accesskit_update()?
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some(label))
        .map(|(id, n)| (*id, n))
}

fn ak_rect(n: &accesskit::Node) -> Rect {
    let b = n.bounds().expect("границы узла");
    Rect::from_min_max(
        pos2(b.x0 as f32, b.y0 as f32),
        pos2(b.x1 as f32, b.y1 as f32),
    )
}

fn rect_of(out: &FrameOutput, label: &str) -> Rect {
    let (_, n) = ak_node(out, label).unwrap_or_else(|| panic!("узел «{label}» в AccessKit"));
    ak_rect(n)
}

/// Подложка списка: прямоугольник цвета `LIST_BG` со скруглением (площадь
/// панели подложки не рисует — `backdrop` выключен).
fn card(out: &FrameOutput) -> Option<Rect> {
    out.rects_with_fill(LIST_BG).first().map(|r| r.rect)
}

fn ak_action(s: &Scene, label: &str, action: Action) {
    let out = s.idle();
    let (id, _) = ak_node(&out, label).expect("узел AccessKit");
    let _ = s.frame(vec![Event::AccessKitActionRequest(
        accesskit::ActionRequest {
            action,
            target_tree: accesskit::TreeId::ROOT,
            target_node: id,
            data: None,
        },
    )]);
}

fn has(evs: &[RadialEvent<u32>], f: impl Fn(&RadialEvent<u32>) -> bool) -> bool {
    evs.iter().any(f)
}

// ---------------------------------------------------------------------------
// G1, G6 (U7): список у узла, вне узкой док-полосы.

#[test]
fn list_opens_beside_node_outside_narrow_dock() {
    let s = Scene::new(Model::Plain(32));
    let _ = s.idle();
    assert_eq!(s.class.get(), Some(Class::Tiny));
    s.open_list();
    let out = s.idle();
    let card = card(&out).expect("подложка списка нарисована");
    let node = rect_of(&out, "Список");
    assert!(
        card.left() >= node.right(),
        "справа от узла: {card:?} / {node:?}"
    );
    assert!(
        card.right() > dock().right(),
        "не обрезан док-полосой: {card:?}"
    );
    let screen = Rect::from_min_size(Pos2::ZERO, SCREEN.into());
    assert!(screen.contains_rect(card), "в окне: {card:?}");
    // Все 32 строки в дереве AccessKit — пункты меню под меню.
    let upd = out.accesskit_update().expect("AccessKit");
    let rows: Vec<_> = (0..32)
        .map(|j| {
            ak_node(&out, &format!("Пункт {j}"))
                .expect("строка в AccessKit")
                .1
        })
        .collect();
    assert!(rows.iter().all(|n| n.role() == Role::MenuItem));
    assert_eq!(rows[5].size_of_set(), Some(32));
    assert!(
        upd.nodes.iter().any(|(_, n)| n.role() == Role::Menu),
        "меню списка"
    );
    // Подложка — на уровне узла (длинный список — не выше 12 строк).
    assert!(card.top() <= node.center().y && node.center().y <= card.bottom());
    assert!(card.height() <= 12.0 * 28.0 + 8.0 + 0.5, "{card:?}");
}

#[test]
fn keyboard_reaches_all_32_rows_and_scrolls_them_into_view() {
    let s = Scene::new(Model::Plain(32));
    let _ = s.idle();
    open_by_keys(&s);
    let card = card(&s.idle()).expect("подложка");
    for j in 1..32 {
        let out = s.key(Key::ArrowDown);
        let row = rect_of(&out, &format!("Пункт {j}"));
        assert!(
            card.expand(0.5).contains_rect(row),
            "строка {j} видна после ↓: {row:?} / {card:?}"
        );
    }
    let _ = s.take();
    let _ = s.key(Key::Enter);
    assert!(has(&s.take(), |e| matches!(e, RadialEvent::Action(131))));
    let out = s.key(Key::Home);
    assert!(card.contains_rect(rect_of(&out, "Пункт 0")));
    let out = s.key(Key::End);
    assert!(card.expand(0.5).contains_rect(rect_of(&out, "Пункт 31")));
    // Esc — закрыть и вернуть фокус родителю (Esc съеден панелью).
    let _ = s.key(Key::Escape);
    assert!(!s.world_esc.get(), "Esc панели в фокусе — не миру");
    s.settle();
    assert_eq!(s.open(), None);
    assert!(s.focused.get(), "фокус остался у панели");
    let out = s.idle();
    assert!(card_absent(&out), "список закрыт сразу");
}

/// Esc и открытый список (A4): право на Esc даёт только фокус панели (или
/// явное правило popup), а не сам открытый список. Таблица: размещение ×
/// режим фокуса × чей фокус.
#[test]
fn esc_with_open_list_belongs_to_focus_owner() {
    let hud = Where::Hud(pos2(500.0, 350.0), Host::Screen);
    // (размещение, режим, открыть клавиатурой, Esc съеден панелью)
    let table = [
        (Where::Inline(dock()), None, false, false),
        (Where::Inline(dock()), Some(Focus::Manual), false, false),
        (Where::Inline(dock()), Some(Focus::Off), false, false),
        (hud, Some(Focus::Off), false, false),
        (hud, None, false, false),
        (Where::Inline(dock()), None, true, true),
    ];
    for (place, focus, by_keys, eaten) in table {
        let s = Scene::new(Model::Plain(4));
        s.place.set(place);
        s.focus.set(focus);
        let _ = s.idle();
        if by_keys {
            open_by_keys(&s);
        } else {
            s.open_list();
        }
        let case = format!("{place:?} {focus:?} клавиатурой={by_keys}");
        let _ = s.key(Key::Escape);
        assert_eq!(!s.world_esc.get(), eaten, "{case}: Esc съеден");
        assert_eq!(s.open().is_none(), eaten, "{case}: список закрыт");
    }

    // Чужое текстовое поле в фокусе: Esc снимает фокус с него (egui), а
    // список не закрывает и панели не достаётся.
    let s = Scene::new(Model::Plain(4));
    s.open_list();
    let b = s.button.get().expect("кнопка мира");
    s.rig.ctx().memory_mut(|m| m.request_focus(b));
    let _ = s.idle();
    let _ = s.key(Key::Escape);
    assert!(s.open().is_some(), "Esc у чужого фокуса список не закрыл");

    // Режим сменился на `Off` в кадре Esc: панель в фокусе была, но Esc уже
    // не её — он миру (фокус панель отдаёт сама).
    let s = Scene::new(Model::Plain(4));
    open_by_keys(&s);
    s.focus.set(Some(Focus::Off));
    let _ = s.key(Key::Escape);
    assert!(s.world_esc.get(), "Esc после перехода в Off — миру");
    assert!(!s.focused.get());
}

fn card_absent(out: &FrameOutput) -> bool {
    card(out).is_none()
}

#[test]
fn wheel_scrolls_list_and_mouse_reaches_last_row() {
    let s = Scene::new(Model::Plain(32));
    s.open_list();
    let out = s.idle();
    let r0 = rect_of(&out, "Пункт 0");
    let _ = s.frame(vec![Event::PointerMoved(r0.center())]);
    let out = s.frame(vec![ev::wheel(vec2(0.0, -10_000.0), M)]);
    assert_eq!(
        s.world_wheel.get(),
        Vec2::ZERO,
        "колесо над списком миру не ушло"
    );
    let last = rect_of(&out, "Пункт 31");
    let card = card(&out).expect("подложка");
    assert!(
        card.expand(0.5).contains_rect(last),
        "прокручен к концу: {last:?}"
    );
    assert!(
        rect_of(&out, "Пункт 0").top() < card.top(),
        "первая строка ушла вверх"
    );
    let _ = s.take();
    let _ = s.click(last.center());
    assert!(has(&s.take(), |e| matches!(e, RadialEvent::Action(131))));
    assert_eq!(s.world_clicks.get(), 0);
    // Колесо мимо списка — миру.
    let _ = s.frame(vec![Event::PointerMoved(pos2(700.0, 650.0))]);
    let _ = s.frame(vec![ev::wheel(vec2(0.0, -30.0), M)]);
    assert_ne!(s.world_wheel.get(), Vec2::ZERO, "мимо списка колесо у мира");
}

#[test]
fn accesskit_reaches_offscreen_rows() {
    let s = Scene::new(Model::Plain(32));
    s.open_list();
    let _ = s.take();
    ak_action(&s, "Пункт 25", Action::Click);
    assert!(has(&s.take(), |e| matches!(e, RadialEvent::Action(125))));
    ak_action(&s, "Пункт 30", Action::Focus);
    let out = s.idle();
    let card = card(&out).expect("подложка");
    assert!(
        card.expand(0.5).contains_rect(rect_of(&out, "Пункт 30")),
        "Focus прокрутил к строке"
    );
    assert!(s.focused.get());
}

// ---------------------------------------------------------------------------
// G2: проницаемость; G4: порядок и первый кадр.

#[test]
fn hud_list_passes_clicks_around_and_absorbs_on_card() {
    let s = Scene::new(Model::Plain(5));
    s.place.set(Where::Hud(pos2(500.0, 350.0), Host::Screen));
    let _ = s.idle();
    assert_eq!(s.class.get(), Some(Class::Tiny));
    s.open_list();
    let out = s.idle();
    let card = card(&out).expect("подложка");
    // Подложка между строками и под последней поглощает.
    let pad = pos2(card.center().x, card.bottom() - 1.5);
    let _ = s.click(pad);
    assert_eq!(s.world_clicks.get(), 0, "подложка поглощает");
    assert_eq!(
        s.open(),
        Some(RadialId::new("list").0),
        "и список не закрывает"
    );
    // Строка — действие.
    let _ = s.take();
    let _ = s.click(rect_of(&s.idle(), "Пункт 2").center());
    assert!(has(&s.take(), |e| matches!(e, RadialEvent::Action(102))));
    assert_eq!(s.world_clicks.get(), 0);
    assert!(
        s.rig.ctx().is_pointer_over_egui(),
        "над строкой указатель над egui"
    );
    // Рядом с подложкой — пусто: клик уходит миру и закрывает список.
    let near = pos2(card.right() + 6.0, card.center().y);
    let _ = s.click(near);
    assert_eq!(
        s.world_clicks.get(),
        1,
        "пустое место вокруг списка прозрачно"
    );
    assert_eq!(s.open(), None, "клик вне закрыл список");
}

#[test]
fn list_is_painted_on_first_frame_and_stays_above_later_hud() {
    let s = Scene::new(Model::Plain(8));
    let out = s.idle();
    let p = rect_of(&out, "Список").center();
    let _ = s.frame(vec![Event::PointerMoved(p)]);
    let first = s.frame(ev::click(p, M));
    assert!(card(&first).is_some(), "подложка — в кадре открытия");
    s.settle();
    let card_r = card(&s.idle()).expect("подложка");
    // HUD с подложкой, впервые показанный поверх списка.
    s.cover.set(Some(Rect::from_center_size(
        card_r.center(),
        Vec2::splat(200.0),
    )));
    let out = s.idle();
    let flat = out.flat();
    let list_i = flat
        .iter()
        .position(|sh| matches!(sh, egui::Shape::Rect(r) if r.fill == LIST_BG));
    let hud_i = flat
        .iter()
        .position(|sh| matches!(sh, egui::Shape::Circle(c) if c.fill == HUD_BG));
    assert!(
        hud_i.is_some() && list_i > hud_i,
        "список выше нового HUD: {hud_i:?} {list_i:?}"
    );
    let _ = s.take();
    let _ = s.click(rect_of(&s.idle(), "Пункт 3").center());
    assert!(
        has(&s.take(), |e| matches!(e, RadialEvent::Action(103))),
        "клик — строке, не HUD под ней"
    );
}

// ---------------------------------------------------------------------------
// G6: края окна и рамки Host.

#[test]
fn list_stays_inside_screen_and_host_at_every_edge() {
    let screen = Rect::from_min_size(Pos2::ZERO, SCREEN.into());
    let host = Rect::from_min_size(pos2(250.0, 150.0), vec2(420.0, 300.0));
    let mut places = Vec::new();
    for (x, y) in [
        (0.0, 0.0),
        (830.0, 0.0),
        (0.0, 520.0),
        (830.0, 520.0),
        (415.0, 260.0),
    ] {
        places.push((
            Where::Inline(Rect::from_min_size(pos2(x, y), vec2(170.0, 180.0))),
            screen,
        ));
    }
    for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let at = pos2(
            host.left() + host.width() * x,
            host.top() + host.height() * y,
        );
        places.push((Where::Hud(at, Host::Rect(host)), host));
    }
    for (place, bounds) in places {
        let s = Scene::new(Model::Plain(32));
        s.place.set(place);
        s.open_list();
        let out = s.idle();
        let c = card(&out).expect("подложка");
        assert!(bounds.contains_rect(c), "{place:?}: {c:?} вне {bounds:?}");
        let node = rect_of(&out, "Список");
        assert!(
            c.left() >= node.right() - 0.5 || c.right() <= node.left() + 0.5,
            "{place:?}: список сбоку от узла {node:?}: {c:?}"
        );
        // Последняя строка достижима: колесо над списком прокручивает к ней.
        let _ = s.frame(vec![Event::PointerMoved(c.center())]);
        let out = s.frame(vec![ev::wheel(vec2(0.0, -10_000.0), M)]);
        let c = card(&out).expect("подложка после прокрутки");
        assert!(
            c.expand(0.5).contains_rect(rect_of(&out, "Пункт 31")),
            "{place:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// G7: закрытие.

#[test]
fn list_closes_by_outside_click_page_and_focus_loss() {
    // Нажатие вне.
    let s = Scene::new(Model::Plain(4));
    s.open_list();
    let _ = s.click(pos2(600.0, 600.0));
    assert_eq!(s.open(), None, "нажатие вне");

    // Esc без фокуса панели — миру (A4): открытый список права на Esc не
    // даёт; закрывает его фокус и клик вне.
    s.open_list();
    assert!(!s.focused.get());
    let _ = s.key(Key::Escape);
    assert!(s.world_esc.get(), "Esc без фокуса остался миру");
    assert!(s.open().is_some(), "Esc без фокуса список не закрыл");
    let _ = s.click(pos2(600.0, 600.0));
    assert_eq!(s.open(), None);

    // Смена страницы приложением.
    s.open_list();
    s.state.borrow_mut().set_page(1);
    let _ = s.idle();
    let _ = s.idle();
    assert_eq!(s.open(), None, "смена страницы");

    // Потеря фокуса окна. Страница 0 вылетает заново — клик по узлу только
    // после вылета (A1: не показанное не цель).
    s.state.borrow_mut().set_page(0);
    s.settle();
    s.open_list();
    let _ = s.frame(vec![Event::WindowFocused(false)]);
    assert_eq!(s.open(), None, "потеря фокуса окна");
    let _ = s.frame(vec![Event::WindowFocused(true)]);

    // Фокус клавиатуры ушёл с панели к виджету мира.
    s.open_list();
    let _ = s.key(Key::Tab);
    let _ = s.idle();
    assert!(s.focused.get());
    let b = s.button.get().expect("кнопка мира");
    s.rig.ctx().memory_mut(|m| m.request_focus(b));
    let _ = s.idle();
    let _ = s.idle();
    assert_eq!(s.open(), None, "фокус ушёл к миру");
}

// ---------------------------------------------------------------------------
// G5: паритет с чипами.

#[test]
fn list_rows_have_chip_parity() {
    let s = Scene::new(Model::Parity);
    s.open_list();
    let out = s.idle();
    let texts = out.texts();
    for t in ["42 %", "0.5", "Почта", "Свет", "7"] {
        assert!(texts.iter().any(|x| x == t), "«{t}» в строках: {texts:?}");
    }
    let light = ak_node(&out, "Свет").expect("переключатель").1;
    assert_eq!(light.role(), Role::MenuItemCheckBox);
    assert_eq!(light.toggled(), Some(Toggled::True));
    assert_eq!(
        ak_node(&out, "Порог").expect("шаг").1.role(),
        Role::SpinButton
    );
    assert!(
        ak_node(&out, "Нельзя")
            .expect("выключенный")
            .1
            .is_disabled()
    );

    // Переключатель.
    let _ = s.take();
    let _ = s.click(rect_of(&out, "Свет").center());
    assert!(has(&s.take(), |e| matches!(
        e,
        RadialEvent::Toggled { on: false, .. }
    )));
    // Шаг: правая половина — «+».
    let thr = rect_of(&s.idle(), "Порог");
    let _ = s.click(pos2(thr.right() - 6.0, thr.center().y));
    assert!((s.thr.get() - 0.6).abs() < 1e-4, "шаг +: {}", s.thr.get());
    // Колесо над шагом с `wheel_step` — шаг, не прокрутка.
    let _ = s.frame(vec![Event::PointerMoved(thr.center())]);
    let _ = s.frame(vec![ev::wheel(vec2(0.0, 1.0), M)]);
    assert!(
        (s.thr.get() - 0.7).abs() < 1e-4,
        "колесо шага: {}",
        s.thr.get()
    );
    // Выключенный — без события.
    let _ = s.take();
    let _ = s.click(rect_of(&s.idle(), "Нельзя").center());
    assert!(s.take().is_empty(), "выключенный молчит");
    // Удержание.
    let fire = rect_of(&s.idle(), "Огонь").center();
    let _ = s.frame(vec![Event::PointerMoved(fire)]);
    let _ = s.frame(vec![ev::pointer_button(
        fire,
        egui::PointerButton::Primary,
        true,
        M,
    )]);
    for _ in 0..30 {
        let _ = s.idle();
    }
    let _ = s.frame(vec![ev::pointer_button(
        fire,
        egui::PointerButton::Primary,
        false,
        M,
    )]);
    let evs = s.take();
    assert!(has(&evs, |e| matches!(e, RadialEvent::HoldProgress { .. })));
    assert!(
        has(&evs, |e| matches!(e, RadialEvent::Action(202))),
        "{evs:?}"
    );
    // Живое значение: смена доли индикатора анимируется и затихает.
    s.settle();
    s.gauge.set(0.9);
    let out = s.idle();
    assert_eq!(out.repaint_delay(), Duration::ZERO, "развёртка доли идёт");
    s.settle();
    assert!(s.idle().texts().iter().any(|t| t == "90 %"));
    assert_eq!(s.idle().repaint_delay(), Duration::MAX, "и затихает");
}

// ---------------------------------------------------------------------------
// Числа детей, мусор, быстрые A → B.

#[test]
fn degenerate_counts_junk_and_fast_switch() {
    // 0 детей: контейнер без детей — списка нет.
    let s = Scene::new(Model::Plain(0));
    let out = s.idle();
    let _ = s.click(rect_of(&out, "Список").center());
    s.settle();
    assert!(card(&s.idle()).is_none(), "без детей списка нет");

    // 1 ребёнок.
    let s = Scene::new(Model::Plain(1));
    s.open_list();
    let out = s.idle();
    let c = card(&out).expect("подложка");
    assert!(c.contains_rect(rect_of(&out, "Пункт 0")));

    // 1000 детей: End — к последней, кадр не взрывается.
    let s = Scene::new(Model::Plain(1000));
    let _ = s.idle();
    open_by_keys(&s);
    let out = s.key(Key::End);
    let c = card(&out).expect("подложка");
    assert!(c.expand(0.5).contains_rect(rect_of(&out, "Пункт 999")));
    assert!(
        ak_node(&out, "Пункт 500").is_none(),
        "в дереве — только видимые строки"
    );
    assert!(out.flat().len() < 600, "фигур: {}", out.flat().len());

    // Мусор в детях.
    let s = Scene::new(Model::Junk);
    s.open_list();
    let out = s.idle();
    for (_, sh) in out.flat_clipped() {
        assert!(
            sh.visual_bounding_rect().is_finite() || sh.visual_bounding_rect() == Rect::NOTHING
        );
    }

    // Быстрые A → B: клик по A и в следующем кадре приложение раскрывает B
    // (узел B может лежать под списком A — тогда клик по нему поглощает
    // подложка, как у меню).
    let s = Scene::new(Model::Two);
    let out = s.idle();
    let a = rect_of(&out, "Список").center();
    let _ = s.frame(vec![Event::PointerMoved(a)]);
    let _ = s.frame(ev::click(a, M));
    s.state.borrow_mut().set_open(Some(RadialId::new("two")));
    let _ = s.idle();
    s.settle();
    let out = s.idle();
    assert_eq!(s.open(), Some(RadialId::new("two").0));
    assert!(ak_node(&out, "Второй 1").is_some() && ak_node(&out, "Пункт 1").is_none());
    let rects = out.rects_with_fill(LIST_BG);
    assert_eq!(rects.len(), 1, "одна подложка");
}

#[test]
fn hidden_focus_off_hud_list_keeps_world_keyboard() {
    // HUD (Focus::Off): открытый список не берёт фокус клавиатуры.
    let s = Scene::new(Model::Plain(4));
    s.place.set(Where::Hud(pos2(500.0, 350.0), Host::Screen));
    s.open_list();
    assert!(!s.rig.ctx().egui_wants_keyboard_input());
}

/// B3: затухание у края со скрытыми строками — один четырёхугольник с
/// градиентом на край (вершины цвета подложки ×0,92 у края и прозрачные на
/// глубине `min(20, H/4)`), без полос-прямоугольников; прокручен к концу —
/// затухание сверху, в начале — снизу.
#[test]
fn list_fade_is_one_gradient_quad_per_edge() {
    let s = Scene::new(Model::Plain(32));
    s.open_list();
    let solid = LIST_BG.gamma_multiply(0.92);
    let quads = |out: &FrameOutput| -> Vec<(f32, f32)> {
        // (y края, y прозрачной кромки) каждого четырёхугольника.
        out.flat()
            .into_iter()
            .filter_map(|sh| match sh {
                egui::Shape::Mesh(m) => Some(m),
                _ => None,
            })
            .flat_map(|m| {
                m.vertices
                    .chunks(4)
                    .filter(|q| {
                        q.len() == 4
                            && q[0].color == solid
                            && q[1].color == solid
                            && q[2].color == Color32::TRANSPARENT
                            && q[3].color == Color32::TRANSPARENT
                    })
                    .map(|q| (q[0].pos.y, q[2].pos.y))
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    let stripes = |out: &FrameOutput| {
        out.flat()
            .into_iter()
            .filter(|sh| {
                matches!(sh, egui::Shape::Rect(r)
                    if r.fill.a() < 255 && r.fill.a() > 0 && r.fill.to_opaque() != Color32::BLACK
                        && r.corner_radius == egui::CornerRadius::ZERO)
            })
            .count()
    };
    let out = s.idle();
    let card = card(&out).expect("подложка");
    let q = quads(&out);
    assert_eq!(q.len(), 1, "в начале — затухание только снизу: {q:?}");
    let (edge, inner) = q[0];
    assert!(edge > inner, "снизу: край ниже кромки");
    assert!((edge - inner - 20.0).abs() < 0.01, "глубина 20: {q:?}");
    assert!(edge <= card.bottom() + 0.01);
    assert_eq!(stripes(&out), 0, "полос нет");
    // К концу — затухание сверху.
    let r0 = rect_of(&out, "Пункт 0");
    let _ = s.frame(vec![Event::PointerMoved(r0.center())]);
    let _ = s.frame(vec![ev::wheel(vec2(0.0, -10_000.0), M)]);
    let out = s.idle();
    let q = quads(&out);
    assert_eq!(q.len(), 1, "в конце — только сверху: {q:?}");
    assert!(q[0].0 < q[0].1, "сверху: край выше кромки");
    assert_eq!(stripes(&out), 0);
}
