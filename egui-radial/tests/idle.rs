//! Простой (Task 14, спека §10, §8 «Кадры в простое»): после **каждого**
//! триггера панель перестаёт просить кадры — `repaint_delay == MAX`.
//!
//! Одна таблица триггеров, каждый — на свежей сцене: подготовка, ожидание
//! покоя, триггер (кадры с событиями или смена данных приложения), затем
//! кадры без событий. Таблица прогоняется дважды:
//! - `animate(false)`: простой не позже [`EGUI_SLACK`] кадров без событий —
//!   столько egui делает сам (см. константу); панель своих не добавляет;
//! - с анимацией: у каждой строки свой бюджет — длительность самой длинной
//!   анимации, которую триггер запускает (`Row::anim`, секунды при скорости
//!   1), в кадрах по 1/60 с, плюс те же [`EGUI_SLACK`]. Конечная, но лишняя
//!   цепочка кадров (например, 60 кадров после смены бейджа) не проходит.
//!
//! В обоих случаях после простоя ещё три кадра без событий — `MAX`.
//!
//! Сцена (экран 1000 × 600): мир — холст `CLICK | DRAG` (не фокусируемый) на весь экран;
//! встроенная панель `show_in` в прямоугольнике слева (480 × 480 с центром
//! (300, 300), `Size::Fit` — сужение окна меняет класс), сочетания включены;
//! HUD `show_hud` (200 pt, `movable`) с центром (760, 480); popup
//! `show_popup` (240 pt) у (760, 180); кнопка мира для возврата фокуса.
//! Удержание во время самого удержания кадры просит по замыслу (§7.6) —
//! проверяется простой после его конца (отмена отпусканием, уходом с формы,
//! завершение).
//!
//! Список детей класса `Tiny` (§7.5, Task 21) — своя таблица на своей сцене
//! (узкая док-полоса): открытие, закрытие, колесо, Esc, смена страницы при
//! открытом списке, ввод в шаг строки, ↓ с прокруткой.
//!
//! Соты (этап 2) — таблица `idle_after_hex_triggers` на своей сцене:
//! `HexOrbit` (раскрытие, выбор, фильтр, страница, чипы, бейдж/прогресс,
//! слот, стрелки, класс) и `HexField` в HUD 300 pt (лупа вход/уход/переход,
//! тяга, двойной клик, Home, сдвиг фильтром, неподвижный указатель).

use std::cell::{Cell, RefCell};
use std::time::Duration;

use egui::accesskit::{self, Action};
use egui::{
    Event, Id, Key, KeyboardShortcut, Modifiers, PointerButton, Pos2, Rect, Sense, Ui, pos2, vec2,
};
use egui_radial::{
    Anchor, Badge, Child, ChildrenStyle, Corner, Fan, FanChildren, Hub, Node, Orbit, Pinning,
    Placement, Radial, RadialEvent, RadialId, RadialState, Selection, Size, Wheel,
};
use egui_test_rig::{FrameOutput, Rig, ev};

const M: Modifiers = Modifiers::NONE;
const C: Pos2 = Pos2::new(300.0, 300.0);
const RING: f32 = 124.0;
/// Узлов на странице 0 (вместимость 7: шесть узлов и «Ещё»).
const SLOTS: usize = 7;
const HUD_C: Pos2 = Pos2::new(760.0, 480.0);
const POP_C: Pos2 = Pos2::new(760.0, 180.0);
const WIDE: [f32; 2] = [1000.0, 600.0];
const NARROW: [f32; 2] = [700.0, 600.0];
const HOLD: Duration = Duration::from_millis(600);
/// Бюджет покоя сцены до подготовки, кадров по 1/60 с (с запасом: здесь
/// проверяется только, что сцена вообще успокоилась).
const ANIM_BUDGET: usize = 120;
/// Кадров без событий, которые egui делает **сам** после кадра с вводом или
/// с `request_repaint`: каждый запрос с нулевой задержкой (и ввод) egui 0.37
/// обслуживает **двумя** кадрами — `ViewportRepaintInfo::outstanding = 1`
/// («Each request results in two repaints, just to give some things time to
/// settle», `egui/src/context.rs`). Значит, после триггера простой (`MAX`)
/// наступает не раньше второго кадра без событий, даже если панель не
/// просила ничего. Меньше не бывает: с бюджетом 1 падают все строки, в том
/// числе те, где панель кадров не просит вовсе (проверено).
const EGUI_SLACK: usize = 2;
/// Длительности анимаций сцены при скорости 1 (стиль по умолчанию, 7 мест):
/// раскрытие — кольцо 0,9 с (узлы 0,55 + 6 · 0,04 = 0,79 с); чипы — 0,45 +
/// 0,045 с; комета — 0,8 с; живые значения — развёртка прогресса по закону
/// постоянной скорости (`live::fill_secs`: |Δ| · 1,2 с на полный круг; в
/// строке — 0,25 → 0,8, то есть 0,55 · 1,2 = 0,66 с), «подпрыгивание»
/// бейджа — 0,35 с.
const A_EXPAND: f32 = 0.9;
const A_CHIPS: f32 = 0.5;
const A_COMET: f32 = 0.8;
const A_LIVE: f32 = 0.55 * 1.2;
const A_NONE: f32 = 0.0;

const FIRE: usize = 0;
const LIGHT: usize = 1;
const THR: usize = 2;
const MODE: usize = 3;
const FIVE: usize = 4;
const SIX: usize = 5;
const NAV: usize = 6;

fn node(i: usize) -> Pos2 {
    let a = (-90.0 + 360.0 * i as f32 / SLOTS as f32).to_radians();
    C + RING * vec2(a.cos(), a.sin())
}

/// Данные приложения и всё, что оно видело.
struct Scene {
    rig: Rig,
    animate: bool,
    state: RefCell<RadialState>,
    hud_state: RefCell<RadialState>,
    pop_state: RefCell<RadialState>,
    pop_open: Cell<bool>,
    filter: RefCell<String>,
    light: Cell<bool>,
    thr: Cell<f32>,
    count: Cell<u32>,
    progress: Cell<f32>,
    events: RefCell<Vec<RadialEvent<u32>>>,
    button: Cell<Option<Id>>,
    focused: Cell<bool>,
}

fn radial(s: &Scene) -> Radial<'static, u32> {
    let mut r = Radial::new()
        .node(Node::new("Огонь", 1).id("fire").hold_to_confirm(HOLD))
        .node(Node::toggle("Свет", s.light.get()).id("light"))
        .node(
            Node::stepper("Порог", s.thr.get(), 0.0..=1.0, 0.1)
                .id("thr")
                .wheel_step(true),
        )
        .node(
            Node::new("Режим", 3)
                .id("mode")
                .badge(Badge::count(s.count.get()))
                .progress(s.progress.get())
                .child(Child::new("Альфа", 31).id("alpha"))
                .child(Child::new("Бета", 32).id("beta")),
        )
        .node(
            Node::new("Пять", 5)
                .id("five")
                .shortcut(KeyboardShortcut::new(M, Key::F2)),
        )
        .node(Node::new("Шесть", 6).id("six"));
    r.push(Node::new("Семь", 7).id("seven"));
    r.push(Node::new("Восемь", 8).id("eight"));
    r
}

fn small_radial() -> Radial<'static, u32> {
    Radial::new()
        .node(Node::new("А", 101))
        .node(Node::new("Б", 102))
        .node(Node::new("В", 103))
}

impl Scene {
    fn new(animate: bool, accesskit: bool) -> Self {
        let rig = Rig::new(WIDE);
        let rig = if accesskit { rig.with_accesskit() } else { rig };
        Self {
            rig: rig.warmed_up(),
            animate,
            state: RefCell::default(),
            hud_state: RefCell::default(),
            pop_state: RefCell::default(),
            pop_open: Cell::new(false),
            filter: RefCell::default(),
            light: Cell::new(false),
            thr: Cell::new(0.5),
            count: Cell::new(2),
            progress: Cell::new(0.25),
            events: RefCell::default(),
            button: Cell::new(None),
            focused: Cell::new(false),
        }
    }

    fn draw(&self, ui: &mut Ui) {
        let screen = ui.max_rect();
        let _ = ui.interact(screen, Id::unique("idle-world"), Sense::CLICK | Sense::DRAG);
        let area = Rect::from_min_size(
            pos2(60.0, 60.0),
            vec2((screen.width() - 520.0).max(40.0), screen.height() - 120.0),
        );
        let hub = Hub::new()
            .badge(Badge::count(self.count.get()))
            .progress(self.progress.get());
        let filter = self.filter.borrow().clone();
        let out = Orbit::new("idle-main")
            .size(Size::Fit {
                min: 160.0,
                max: 480.0,
            })
            .capacity(SLOTS)
            .filter(&filter)
            .shortcuts(true)
            .animate(self.animate)
            .hub(hub)
            .show_in(ui, area, &radial(self), &mut self.state.borrow_mut());
        self.focused.set(out.focused);
        self.apply(out.events);

        let ctx = ui.ctx().clone();
        let out = Orbit::new("idle-hud")
            .size(Size::Fixed(200.0))
            .anchor(HUD_C)
            .movable(true)
            .pinning(Pinning::snap())
            .animate(self.animate)
            .show_hud(
                &ctx,
                Id::unique("idle-hud-layer"),
                &small_radial(),
                &mut self.hud_state.borrow_mut(),
            );
        self.apply(out.events);
        let out = Orbit::new("idle-pop")
            .size(Size::Fixed(240.0))
            .selection(Selection::Momentary)
            .animate(self.animate)
            .show_popup(
                &ctx,
                POP_C,
                self.pop_open.get(),
                &small_radial(),
                &mut self.pop_state.borrow_mut(),
            );
        if out.events.contains(&RadialEvent::Closed) {
            self.pop_open.set(false);
        }
        self.apply(out.events);

        let b = ui.put(
            Rect::from_min_size(pos2(880.0, 10.0), vec2(100.0, 24.0)),
            egui::Button::new("Мир"),
        );
        self.button.set(Some(b.id));
    }

    /// Приложение применяет события переключателя и шага.
    fn apply(&self, evs: Vec<RadialEvent<u32>>) {
        for e in &evs {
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
        self.events.borrow_mut().extend(evs);
    }

    fn frame(&self, events: Vec<Event>) -> FrameOutput {
        self.rig.frame(events, |ui| self.draw(ui))
    }

    fn click(&self, p: Pos2) {
        let _ = self.frame(vec![Event::PointerMoved(p)]);
        let _ = self.frame(ev::click(p, M));
    }

    fn key(&self, k: Key) {
        let _ = self.frame(ev::key(k, M));
    }

    /// Кадры без событий до покоя (с анимацией — до бюджета); `false` — не
    /// успокоилась.
    fn calm(&self) -> bool {
        (0..=ANIM_BUDGET).any(|_| self.frame(vec![]).repaint_delay() == Duration::MAX)
    }

    fn take(&self) -> Vec<RadialEvent<u32>> {
        std::mem::take(&mut self.events.borrow_mut())
    }

    fn has(&self, f: impl Fn(&RadialEvent<u32>) -> bool) -> bool {
        self.events.borrow().iter().any(f)
    }

    /// Удержание «Огня» мышью: нажатие и `frames` кадров с зажатой кнопкой.
    fn hold(&self, frames: usize) {
        let p = node(FIRE);
        let _ = self.frame(vec![Event::PointerMoved(p)]);
        let _ = self.frame(vec![ev::pointer_button(
            p,
            egui::PointerButton::Primary,
            true,
            M,
        )]);
        for i in 0..frames {
            let out = self.frame(vec![]);
            // 30 кадров по 1/60 с — 0,5 с, удержание ещё идёт (0,6 с).
            if i >= 30 {
                continue;
            }
            assert_eq!(
                out.repaint_delay(),
                Duration::ZERO,
                "во время удержания кадры идут (§7.6)"
            );
        }
    }

    fn release_at(&self, p: Pos2) {
        let _ = self.frame(vec![ev::pointer_button(
            p,
            egui::PointerButton::Primary,
            false,
            M,
        )]);
    }

    /// AccessKit-узел с подписью `label`.
    fn ak_id(&self, label: &str) -> accesskit::NodeId {
        let out = self.frame(vec![]);
        let update = out.accesskit_update().expect("AccessKit включён");
        update
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .map(|(id, _)| *id)
            .unwrap_or_else(|| panic!("узел «{label}» в дереве AccessKit"))
    }
}

/// Строка таблицы: имя, подготовка, триггер, проверка, что триггер сработал,
/// длительность анимации, которую триггер запускает (секунды).
struct Row {
    name: &'static str,
    accesskit: bool,
    anim: f32,
    setup: fn(&Scene),
    trigger: fn(&Scene),
    done: fn(&Scene) -> bool,
}

fn nothing(_: &Scene) {}

/// Точка мира: вне панели, HUD и popup.
const WORLD: Pos2 = Pos2::new(620.0, 300.0);
/// Якорь «правый нижний» HUD 200 pt на экране 1000 × 600 с отступом 12.
const HUD_BR: Pos2 = Pos2::new(1000.0 - 12.0 - 100.0, 600.0 - 12.0 - 100.0);

fn hud_drag(s: &Scene, from: Pos2, to: Pos2) {
    let _ = s.frame(vec![Event::PointerMoved(from)]);
    let _ = s.rig.drag(from, to, 4, M, |ui| s.draw(ui));
}

fn ak_action(s: &Scene, label: &str, action: Action) {
    let id = s.ak_id(label);
    let _ = s.frame(vec![Event::AccessKitActionRequest(
        accesskit::ActionRequest {
            action,
            target_tree: accesskit::TreeId::ROOT,
            target_node: id,
            data: None,
        },
    )]);
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            name: "раскрытие",
            anim: A_EXPAND,
            accesskit: false,
            setup: |s| s.state.borrow_mut().collapsed = true,
            trigger: |s| s.click(C),
            done: |s| !s.state.borrow().collapsed,
        },
        Row {
            name: "сворачивание",
            anim: A_EXPAND,
            accesskit: false,
            setup: nothing,
            trigger: |s| s.click(C),
            done: |s| s.state.borrow().collapsed,
        },
        Row {
            name: "выбор",
            anim: A_COMET,
            accesskit: false,
            setup: nothing,
            trigger: |s| s.click(node(FIVE)),
            done: |s| s.state.borrow().selected == Some(RadialId::new("five").0),
        },
        Row {
            name: "открытие чипов",
            anim: A_CHIPS,
            accesskit: false,
            setup: nothing,
            trigger: |s| s.click(node(MODE)),
            done: |s| s.state.borrow().open == Some(RadialId::new("mode").0),
        },
        Row {
            name: "закрытие чипов",
            anim: A_CHIPS,
            accesskit: false,
            setup: |s| s.click(node(MODE)),
            trigger: |s| s.click(node(MODE)),
            done: |s| s.state.borrow().open.is_none(),
        },
        Row {
            name: "фильтр набран (автопереход страницы)",
            anim: A_COMET,
            accesskit: false,
            setup: nothing,
            trigger: |s| {
                *s.filter.borrow_mut() = "сем".to_owned();
                let _ = s.frame(ev::text("м"));
            },
            done: |s| s.state.borrow().page == 1,
        },
        Row {
            name: "фильтр очищен",
            anim: A_NONE,
            accesskit: false,
            setup: |s| *s.filter.borrow_mut() = "сем".to_owned(),
            trigger: |s| {
                s.filter.borrow_mut().clear();
                let _ = s.frame(ev::key(Key::Backspace, M));
            },
            done: |s| s.filter.borrow().is_empty(),
        },
        Row {
            name: "смена страницы",
            anim: A_COMET,
            accesskit: false,
            setup: nothing,
            trigger: |s| s.click(node(NAV)),
            done: |s| s.state.borrow().page == 1,
        },
        Row {
            name: "смена бейджа и прогресса (узел и хаб)",
            anim: A_LIVE,
            accesskit: false,
            setup: nothing,
            trigger: |s| {
                s.count.set(17);
                s.progress.set(0.8);
                let _ = s.frame(vec![]);
            },
            done: |s| s.count.get() == 17,
        },
        Row {
            name: "движение кометы",
            anim: A_COMET,
            accesskit: false,
            setup: |s| s.click(node(FIVE)),
            trigger: |s| s.click(node(SIX)),
            done: |s| s.state.borrow().selected == Some(RadialId::new("six").0),
        },
        Row {
            name: "удержание начато и отменено уходом с формы",
            anim: A_NONE,
            accesskit: false,
            setup: nothing,
            trigger: |s| {
                s.hold(5);
                let _ = s.frame(vec![Event::PointerMoved(C + vec2(0.0, 60.0))]);
            },
            done: |s| s.has(|e| matches!(e, RadialEvent::HoldCancelled { .. })),
        },
        Row {
            name: "удержание отменено отпусканием",
            anim: A_NONE,
            accesskit: false,
            setup: nothing,
            trigger: |s| {
                s.hold(5);
                s.release_at(node(FIRE));
            },
            done: |s| s.has(|e| matches!(e, RadialEvent::HoldCancelled { .. })),
        },
        Row {
            name: "удержание завершено",
            anim: A_COMET,
            accesskit: false,
            setup: nothing,
            trigger: |s| {
                s.hold(40);
                s.release_at(node(FIRE));
            },
            done: |s| s.has(|e| matches!(e, RadialEvent::Action(1))),
        },
        Row {
            name: "popup открыт",
            anim: A_EXPAND,
            accesskit: false,
            setup: nothing,
            trigger: |s| {
                s.pop_open.set(true);
                let _ = s.frame(vec![]);
            },
            done: |s| s.pop_open.get(),
        },
        Row {
            name: "popup закрыт, фокус вернулся",
            anim: A_EXPAND,
            accesskit: false,
            setup: |s| {
                let b = s.button.get().expect("кнопка мира");
                s.rig.ctx().memory_mut(|m| m.request_focus(b));
                let _ = s.frame(vec![]);
                s.pop_open.set(true);
            },
            trigger: |s| s.key(Key::Escape),
            done: |s| {
                let b = s.button.get().expect("кнопка мира");
                !s.pop_open.get() && s.rig.ctx().memory(|m| m.has_focus(b))
            },
        },
        Row {
            name: "перенос HUD",
            anim: A_NONE,
            accesskit: false,
            setup: nothing,
            trigger: |s| {
                let grab = HUD_C + vec2(5.0, 5.0);
                let _ = s.frame(vec![Event::PointerMoved(grab)]);
                let _ = s
                    .rig
                    .drag(grab, grab + vec2(-60.0, -30.0), 4, M, |ui| s.draw(ui));
            },
            done: |s| s.has(|e| matches!(e, RadialEvent::Moved(_))),
        },
        Row {
            name: "смена класса сужением окна",
            anim: A_EXPAND,
            accesskit: false,
            setup: nothing,
            trigger: |s| {
                s.rig.set_size(NARROW);
                let _ = s.frame(vec![]);
            },
            done: |s| s.rig.size().x == NARROW[0],
        },
        Row {
            name: "смена класса расширением окна",
            anim: A_EXPAND,
            accesskit: false,
            setup: |s| s.rig.set_size(NARROW),
            trigger: |s| {
                s.rig.set_size(WIDE);
                let _ = s.frame(vec![]);
            },
            done: |s| s.rig.size().x == WIDE[0],
        },
        Row {
            name: "roving клавиатурой",
            anim: A_NONE,
            accesskit: false,
            setup: |s| {
                s.key(Key::Tab);
            },
            trigger: |s| s.key(Key::ArrowRight),
            done: |s| s.focused.get(),
        },
        Row {
            name: "сочетание клавиш",
            anim: A_COMET,
            accesskit: false,
            setup: nothing,
            trigger: |s| s.key(Key::F2),
            done: |s| s.has(|e| matches!(e, RadialEvent::Action(5))),
        },
        Row {
            name: "шаг",
            anim: A_NONE,
            accesskit: false,
            setup: nothing,
            trigger: |s| s.click(node(THR) + vec2(12.0, 0.0)),
            done: |s| (s.thr.get() - 0.6).abs() < 1e-4,
        },
        Row {
            name: "переключатель",
            anim: A_NONE,
            accesskit: false,
            setup: nothing,
            trigger: |s| s.click(node(LIGHT)),
            done: |s| s.light.get(),
        },
        Row {
            name: "действие AccessKit",
            anim: A_COMET,
            accesskit: true,
            setup: nothing,
            trigger: |s| {
                let id = s.ak_id("Пять");
                let _ = s.frame(vec![Event::AccessKitActionRequest(
                    accesskit::ActionRequest {
                        action: Action::Click,
                        target_tree: accesskit::TreeId::ROOT,
                        target_node: id,
                        data: None,
                    },
                )]);
            },
            done: |s| s.has(|e| matches!(e, RadialEvent::Action(5))),
        },
        // --- Ревью T17, п. 16: строки, которых не было.
        Row {
            name: "Esc закрывает чипы (фокус у панели)",
            anim: A_CHIPS,
            accesskit: false,
            setup: |s| {
                s.click(node(MODE));
                s.key(Key::Tab);
            },
            trigger: |s| s.key(Key::Escape),
            done: |s| s.state.borrow().open.is_none() && s.focused.get(),
        },
        Row {
            name: "Esc отменяет удержание",
            anim: A_NONE,
            accesskit: false,
            setup: nothing,
            trigger: |s| {
                s.hold(5);
                s.key(Key::Escape);
            },
            done: |s| s.has(|e| matches!(e, RadialEvent::HoldCancelled { .. })),
        },
        Row {
            name: "удержание отменено потерей фокуса окна",
            anim: A_NONE,
            accesskit: false,
            setup: nothing,
            trigger: |s| {
                s.hold(5);
                let _ = s.frame(vec![Event::WindowFocused(false)]);
            },
            done: |s| s.has(|e| matches!(e, RadialEvent::HoldCancelled { .. })),
        },
        Row {
            name: "Tab — фокус хабу",
            anim: A_NONE,
            accesskit: false,
            setup: nothing,
            trigger: |s| s.key(Key::Tab),
            done: |s| s.focused.get(),
        },
        Row {
            name: "колесо над шагом",
            anim: A_NONE,
            accesskit: false,
            setup: |s| {
                let _ = s.frame(vec![Event::PointerMoved(node(THR))]);
            },
            trigger: |s| {
                let _ = s.frame(vec![ev::wheel(vec2(0.0, 1.0), M)]);
            },
            done: |s| (s.thr.get() - 0.6).abs() < 1e-4,
        },
        Row {
            name: "колесо над узлом без шага (поглощено)",
            anim: A_NONE,
            accesskit: false,
            setup: |s| {
                let _ = s.frame(vec![Event::PointerMoved(node(FIVE))]);
            },
            trigger: |s| {
                let _ = s.frame(vec![ev::wheel(vec2(0.0, 1.0), M)]);
            },
            done: |s| (s.thr.get() - 0.5).abs() < 1e-4,
        },
        Row {
            name: "чипы закрыты нажатием вне панели",
            anim: A_CHIPS,
            accesskit: false,
            setup: |s| s.click(node(MODE)),
            trigger: |s| s.click(WORLD),
            done: |s| s.state.borrow().open.is_none(),
        },
        Row {
            name: "popup закрыт нажатием вне",
            anim: A_EXPAND,
            accesskit: false,
            setup: |s| s.pop_open.set(true),
            trigger: |s| s.click(WORLD),
            done: |s| !s.pop_open.get(),
        },
        Row {
            name: "сворачивание HUD",
            anim: A_EXPAND,
            accesskit: false,
            setup: nothing,
            trigger: |s| s.click(HUD_C),
            done: |s| s.hud_state.borrow().collapsed,
        },
        Row {
            name: "закрепление HUD (тяга к якорю и отпускание)",
            anim: A_NONE,
            accesskit: false,
            setup: nothing,
            trigger: |s| {
                let grab = HUD_C + vec2(5.0, 5.0);
                hud_drag(s, grab, HUD_BR + vec2(5.0, 5.0));
            },
            done: |s| s.has(|e| matches!(e, RadialEvent::Pinned(Anchor::BottomRight))),
        },
        Row {
            name: "открепление HUD",
            anim: A_NONE,
            accesskit: false,
            setup: |s| {
                s.hud_state.borrow_mut().placement = Some(Placement::Pinned {
                    anchor: Anchor::BottomRight,
                    margin: 12.0,
                });
            },
            trigger: |s| {
                let grab = HUD_BR + vec2(5.0, 5.0);
                hud_drag(s, grab, grab + vec2(-150.0, -100.0));
            },
            done: |s| s.has(|e| matches!(e, RadialEvent::Unpinned)),
        },
        Row {
            name: "AccessKit Expand",
            anim: A_CHIPS,
            accesskit: true,
            setup: nothing,
            trigger: |s| ak_action(s, "Режим", Action::Expand),
            done: |s| s.state.borrow().open == Some(RadialId::new("mode").0),
        },
        Row {
            name: "AccessKit Focus",
            anim: A_NONE,
            accesskit: true,
            setup: nothing,
            trigger: |s| ak_action(s, "Пять", Action::Focus),
            done: |s| s.focused.get(),
        },
    ]
}

/// Прогнать таблицу: до простоя допускается [`EGUI_SLACK`] кадров без
/// событий, с анимацией — плюс кадры анимации строки.
fn run_table(animate: bool) {
    let mut fails = Vec::new();
    for row in rows() {
        let anim = if animate {
            (row.anim * 60.0).ceil() as usize
        } else {
            0
        };
        let limit = anim + EGUI_SLACK;
        let s = Scene::new(animate, row.accesskit);
        assert!(
            s.calm(),
            "«{}»: сцена не успокоилась до подготовки",
            row.name
        );
        (row.setup)(&s);
        if !s.calm() {
            fails.push(format!("«{}»: подготовка не успокоилась", row.name));
            continue;
        }
        let _ = s.take();
        (row.trigger)(&s);
        let mut idle_after = None;
        for i in 1..=limit {
            if s.frame(vec![]).repaint_delay() == Duration::MAX {
                idle_after = Some(i);
                break;
            }
        }
        assert!((row.done)(&s), "«{}»: триггер не сработал", row.name);
        match idle_after {
            None => fails.push(format!("«{}»: кадры идут дольше {limit}", row.name)),
            Some(_) => {
                for k in 0..3 {
                    if s.frame(vec![]).repaint_delay() != Duration::MAX {
                        fails.push(format!("«{}»: снова кадр через {k}", row.name));
                        break;
                    }
                }
            }
        }
    }
    assert!(fails.is_empty(), "простой нарушен:\n{}", fails.join("\n"));
}

#[test]
fn idle_after_every_trigger() {
    // Без анимации — только кадры, которые делает сам egui.
    run_table(false);
    // С анимацией — плюс длительность анимации строки.
    run_table(true);
}

// ---------------------------------------------------------------------------
// Список детей класса `Tiny` (Task 21 B): своя сцена — узкая док-полоса.

/// Сцена списка: экран 1000 × 600, мир — холст, панель `show_in` в полосе
/// 170 pt слева (`Tiny`); «Список» — 32 ребёнка (первый — шаг), ещё восемь
/// узлов (страниц больше одной).
struct TinyScene {
    rig: Rig,
    animate: bool,
    state: RefCell<RadialState>,
    thr: Cell<f32>,
    events: RefCell<Vec<RadialEvent<u32>>>,
    focused: Cell<bool>,
}

fn tiny_radial(thr: f32) -> Radial<'static, u32> {
    let mut list = Node::container("Список").id("list").child(
        Child::stepper("Порог", thr, 0.0..=1.0, 0.1)
            .id("thr")
            .wheel_step(true),
    );
    for j in 1..32u32 {
        list.push_child(Child::new(format!("Пункт {j}"), 100 + j).id(("c", j)));
    }
    let mut r = Radial::new().node(list);
    for i in 0..8u32 {
        r.push(Node::new(format!("Н{i}"), 10 + i).id(("n", i)));
    }
    r
}

impl TinyScene {
    fn new(animate: bool) -> Self {
        Self {
            rig: Rig::new(WIDE).with_accesskit().warmed_up(),
            animate,
            state: RefCell::default(),
            thr: Cell::new(0.5),
            events: RefCell::default(),
            focused: Cell::new(false),
        }
    }

    fn draw(&self, ui: &mut Ui) {
        let _ = ui.interact(
            ui.max_rect(),
            Id::unique("idle-tiny-world"),
            Sense::CLICK | Sense::DRAG,
        );
        let dock = Rect::from_min_size(Pos2::ZERO, vec2(170.0, 600.0));
        let out = Orbit::new("idle-tiny").animate(self.animate).show_in(
            ui,
            dock,
            &tiny_radial(self.thr.get()),
            &mut self.state.borrow_mut(),
        );
        self.focused.set(out.focused);
        for e in &out.events {
            if let RadialEvent::Stepped { value, .. } = *e {
                self.thr.set(value);
            }
        }
        self.events.borrow_mut().extend(out.events);
    }

    fn frame(&self, events: Vec<Event>) -> FrameOutput {
        self.rig.frame(events, |ui| self.draw(ui))
    }

    fn calm(&self) -> bool {
        (0..=ANIM_BUDGET).any(|_| self.frame(vec![]).repaint_delay() == Duration::MAX)
    }

    /// Центр узла AccessKit с подписью `label`.
    fn at(&self, label: &str) -> Pos2 {
        let out = self.frame(vec![]);
        let (_, n) = out
            .accesskit_update()
            .expect("AccessKit включён")
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .unwrap_or_else(|| panic!("узел «{label}»"));
        let b = n.bounds().expect("границы");
        pos2(((b.x0 + b.x1) * 0.5) as f32, ((b.y0 + b.y1) * 0.5) as f32)
    }

    fn click(&self, p: Pos2) {
        let _ = self.frame(vec![Event::PointerMoved(p)]);
        let _ = self.frame(ev::click(p, M));
    }

    fn open(&self) -> bool {
        self.state.borrow().open == Some(RadialId::new("list").0)
    }

    fn open_list(&self) {
        let p = self.at("Список");
        self.click(p);
    }
}

struct TinyRow {
    name: &'static str,
    anim: f32,
    /// Секунды кадров, которые просит сам egui (и без анимации панели).
    egui: f32,
    setup: fn(&TinyScene),
    trigger: fn(&TinyScene),
    done: fn(&TinyScene) -> bool,
}

/// Открытие списка: видимые строки ступенькой — 0,45 + 0,045 · 12 с.
const A_LIST: f32 = 1.0;
/// Колесо: кадры сглаживания прокрутки **самого egui** (`WheelState`: 90 %
/// за 0,1 с, пока остаток ≥ 1 pt; 200 pt — ≈ 0,25 с) — их egui просит при
/// любом колесе, панель своих не добавляет (`wheel_frames_are_eguis_own`).
const A_WHEEL: f32 = 0.3;

fn tiny_rows() -> Vec<TinyRow> {
    vec![
        TinyRow {
            name: "список: открытие",
            anim: A_LIST,
            egui: 0.0,
            setup: |_| {},
            trigger: TinyScene::open_list,
            done: TinyScene::open,
        },
        TinyRow {
            name: "список: закрытие нажатием вне",
            anim: A_NONE,
            egui: 0.0,
            setup: TinyScene::open_list,
            trigger: |s| s.click(pos2(700.0, 500.0)),
            done: |s| !s.open(),
        },
        TinyRow {
            name: "список: прокрутка колесом",
            anim: A_NONE,
            egui: A_WHEEL,
            setup: |s| {
                s.open_list();
                let p = s.at("Пункт 3");
                let _ = s.frame(vec![Event::PointerMoved(p)]);
            },
            trigger: |s| {
                let _ = s.frame(vec![ev::wheel(vec2(0.0, -200.0), M)]);
            },
            done: |s| s.open() && s.at("Пункт 3").y < 200.0,
        },
        TinyRow {
            // Esc закрывает список панели в фокусе (A4: без фокуса Esc — миру).
            name: "список: Esc",
            anim: A_NONE,
            egui: 0.0,
            setup: |s| {
                s.open_list();
                let _ = s.frame(ev::key(Key::Tab, M));
                assert!(s.open(), "Tab список не закрыл");
            },
            trigger: |s| {
                let _ = s.frame(ev::key(Key::Escape, M));
            },
            done: |s| !s.open(),
        },
        TinyRow {
            // Без фокуса Esc — миру: панель кадров не просит, список открыт.
            name: "список: Esc без фокуса",
            anim: A_NONE,
            egui: 0.0,
            setup: TinyScene::open_list,
            trigger: |s| {
                let _ = s.frame(ev::key(Key::Escape, M));
            },
            done: |s| s.open() && !s.focused.get(),
        },
        TinyRow {
            name: "список: смена страницы при открытом",
            anim: A_EXPAND,
            egui: 0.0,
            setup: TinyScene::open_list,
            trigger: |s| {
                s.state.borrow_mut().set_page(1);
                let _ = s.frame(vec![]);
            },
            done: |s| !s.open() && s.state.borrow().page == 1,
        },
        TinyRow {
            name: "список: ввод в шаг строки",
            anim: A_NONE,
            egui: 0.0,
            setup: TinyScene::open_list,
            trigger: |s| {
                let p = s.at("Порог");
                s.click(p + vec2(70.0, 0.0));
            },
            done: |s| (s.thr.get() - 0.6).abs() < 1e-4,
        },
        TinyRow {
            name: "список: ↓ прокручивает к строке",
            anim: A_NONE,
            egui: 0.0,
            setup: |s| {
                let _ = s.frame(ev::key(Key::Tab, M));
                let _ = s.frame(vec![]);
                let _ = s.frame(ev::key(Key::ArrowRight, M));
                let _ = s.frame(ev::key(Key::Enter, M));
            },
            trigger: |s| {
                for _ in 0..20 {
                    let _ = s.frame(ev::key(Key::ArrowDown, M));
                }
            },
            done: |s| s.open() && s.focused.get(),
        },
    ]
}

#[test]
fn idle_after_tiny_list_triggers() {
    let mut fails = Vec::new();
    for animate in [false, true] {
        for row in tiny_rows() {
            let anim = if animate {
                (row.anim * 60.0).ceil() as usize
            } else {
                0
            } + (row.egui * 60.0).ceil() as usize;
            let limit = anim + EGUI_SLACK;
            let s = TinyScene::new(animate);
            assert!(s.calm(), "«{}»: сцена не успокоилась", row.name);
            (row.setup)(&s);
            if !s.calm() {
                fails.push(format!("«{}»: подготовка не успокоилась", row.name));
                continue;
            }
            (row.trigger)(&s);
            let idle_after = (1..=limit).find(|_| s.frame(vec![]).repaint_delay() == Duration::MAX);
            assert!((row.done)(&s), "«{}»: триггер не сработал", row.name);
            match idle_after {
                None => fails.push(format!(
                    "«{}» (анимация {animate}): кадры идут дольше {limit}",
                    row.name
                )),
                Some(_) => {
                    if (0..3).any(|_| s.frame(vec![]).repaint_delay() != Duration::MAX) {
                        fails.push(format!("«{}»: снова кадр", row.name));
                    }
                }
            }
            let _ = s.events.take();
        }
    }
    assert!(fails.is_empty(), "простой нарушен:\n{}", fails.join("\n"));
}

// ---------------------------------------------------------------------------
// Соты (этап 2): `HexOrbit` (show_in, квадрат 480 с центром `C`) и `HexField`
// (HUD 300 pt внизу справа, лупа/тяга). Каждая строка — на свежей сцене.

/// Время включения и гашения лупы (R3), с.
const A_LENS: f32 = 0.2;
const HEX_C: Pos2 = Pos2::new(800.0, 420.0);
/// Сторона клетки поля при 300 pt (`d / (3·√3)` зажата стилем: 34·300/480).
const HEX_S: f32 = 34.0 * 300.0 / 480.0;
/// Сторона клетки `HexOrbit` при 480 pt.
const ORB_S: f32 = 34.0;
/// Возврат сдвига поля (R7), с.
const A_PAN: f32 = 0.5;
/// Раскрытие кольца 12 мест: узлы 0,55 + 11 · 0,04 с (11 узлов и «Ещё»).
const A_RING12: f32 = 0.55 + 11.0 * 0.04;
/// Пустое место поля (угол квадрата 300).
const HEX_AREA: Pos2 = Pos2::new(HEX_C.x - 125.0, HEX_C.y - 125.0);
/// Клетки позиций `HexOrbit` (осевые координаты, `ring(2)` от верха).
const ORB_CELLS: [(i32, i32); 12] = [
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
/// Клетки позиций `HexField` (`ring(0..=3)` от центра).
const FIELD_CELLS: [(i32, i32); 37] = [
    (0, 0),
    (1, -1),
    (1, 0),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (0, -1),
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
    (2, -3),
    (3, -3),
    (3, -2),
    (3, -1),
    (3, 0),
    (2, 1),
    (1, 2),
    (0, 3),
    (-1, 3),
    (-2, 3),
    (-3, 3),
    (-3, 2),
    (-3, 1),
    (-3, 0),
    (-2, -1),
    (-1, -2),
    (0, -3),
    (1, -3),
];

/// Центр клетки поля `(q, r)`.
fn hex_cell(q: f32, r: f32) -> Pos2 {
    HEX_C + vec2(HEX_S * 1.732_050_8 * (q + r * 0.5), 1.5 * HEX_S * r)
}

/// Центр клетки позиции `pos` у `HexField`.
fn field_pos(pos: usize) -> Pos2 {
    let (q, r) = FIELD_CELLS[pos];
    hex_cell(q as f32, r as f32)
}

/// Центр клетки позиции `pos` у `HexOrbit` (480 pt).
fn orb_pos(pos: usize) -> Pos2 {
    let (q, r) = ORB_CELLS[pos];
    let (q, r) = (q as f32, r as f32);
    C + vec2(ORB_S * 1.732_050_8 * (q + r * 0.5), 1.5 * ORB_S * r)
}

struct HexScene {
    rig: Rig,
    animate: bool,
    /// `HexOrbit` (иначе `HexField` в HUD).
    orbit: bool,
    /// `HexField::pan` (строки тяги включают в подготовке).
    pan: Cell<bool>,
    slots: Cell<bool>,
    /// `HexField` через `show_in` (фокус с Tab у HUD без хаба не берётся).
    inline: Cell<bool>,
    /// Узлов в радиале.
    n: Cell<u32>,
    /// Сторона квадрата вида (смена класса).
    side: Cell<f32>,
    count: Cell<u32>,
    progress: Cell<f32>,
    filter: RefCell<String>,
    state: RefCell<RadialState>,
    events: RefCell<Vec<RadialEvent<u32>>>,
    focused: Cell<bool>,
}

impl HexScene {
    fn new(animate: bool, orbit: bool) -> Self {
        Self {
            rig: Rig::new(WIDE).warmed_up(),
            animate,
            orbit,
            pan: Cell::new(false),
            slots: Cell::new(false),
            inline: Cell::new(false),
            n: Cell::new(20),
            side: Cell::new(if orbit { 480.0 } else { 300.0 }),
            count: Cell::new(2),
            progress: Cell::new(0.25),
            filter: RefCell::default(),
            state: RefCell::default(),
            events: RefCell::default(),
            focused: Cell::new(false),
        }
    }

    fn radial(&self) -> Radial<'static, u32> {
        let mut r = Radial::new();
        for i in 0..self.n.get() {
            let mut node = Node::new(format!("Сота {i}"), i).id(("hx", i));
            if i == 2 {
                node = node
                    .child(Child::new("Первый", 100).id("c1"))
                    .child(Child::new("Второй", 101).id("c2"));
            }
            if i == 4 {
                node = node
                    .badge(Badge::count(self.count.get()))
                    .progress(self.progress.get());
            }
            r.push(node);
        }
        r
    }

    fn draw(&self, ui: &mut Ui) {
        let filter = self.filter.borrow().clone();
        let _ = ui.interact(
            ui.max_rect(),
            Id::unique("idle-hex-world"),
            Sense::CLICK | Sense::DRAG,
        );
        let r = self.radial();
        let out = if self.orbit {
            let hub = Hub::new()
                .badge(Badge::count(self.count.get()))
                .progress(self.progress.get());
            egui_radial::HexOrbit::new("idle-hexorbit")
                .size(Size::Fit {
                    min: 160.0,
                    max: 640.0,
                })
                .slots(self.slots.get())
                .shortcuts(true)
                .animate(self.animate)
                .filter(&filter)
                .hub(hub)
                .show_in(
                    ui,
                    Rect::from_center_size(C, egui::Vec2::splat(self.side.get())),
                    &r,
                    &mut self.state.borrow_mut(),
                )
        } else if self.inline.get() {
            egui_radial::HexField::new("idle-hex-in")
                .size(Size::Fixed(self.side.get()))
                .animate(self.animate)
                .pan(self.pan.get())
                .filter(&filter)
                .show_in(
                    ui,
                    Rect::from_center_size(HEX_C, egui::Vec2::splat(self.side.get())),
                    &r,
                    &mut self.state.borrow_mut(),
                )
        } else {
            let ctx = ui.ctx().clone();
            egui_radial::HexField::new("idle-hex")
                .size(Size::Fixed(self.side.get()))
                .anchor(HEX_C)
                .animate(self.animate)
                .slots(self.slots.get())
                .pan(self.pan.get())
                .filter(&filter)
                .show_hud(
                    &ctx,
                    Id::unique("idle-hex-layer"),
                    &r,
                    &mut self.state.borrow_mut(),
                )
        };
        self.focused.set(out.focused);
        self.events.borrow_mut().extend(out.events);
    }

    fn frame(&self, events: Vec<Event>) -> FrameOutput {
        self.rig.frame(events, |ui| self.draw(ui))
    }

    fn calm(&self) -> bool {
        (0..=ANIM_BUDGET).any(|_| self.frame(vec![]).repaint_delay() == Duration::MAX)
    }

    fn to(&self, p: Pos2) {
        let _ = self.frame(vec![Event::PointerMoved(p)]);
    }

    fn click(&self, p: Pos2) {
        self.to(p);
        let _ = self.frame(ev::click(p, M));
    }

    fn key(&self, k: Key) {
        let _ = self.frame(ev::key(k, M));
    }

    fn has(&self, f: impl Fn(&RadialEvent<u32>) -> bool) -> bool {
        self.events.borrow().iter().any(f)
    }
}

/// Строка таблицы сот: вид (`orbit`), длительность самой длинной анимации
/// триггера (секунды при скорости 1), подготовка, триггер, проверка, что
/// триггер сработал; `still` — простой наступает сразу, на первом же кадре.
struct HexRow {
    name: &'static str,
    orbit: bool,
    anim: f32,
    still: bool,
    setup: fn(&HexScene),
    trigger: fn(&HexScene),
    done: fn(&HexScene) -> bool,
}

/// Строка без требования «сразу».
fn hrow(
    name: &'static str,
    orbit: bool,
    anim: f32,
    setup: fn(&HexScene),
    trigger: fn(&HexScene),
    done: fn(&HexScene) -> bool,
) -> HexRow {
    HexRow {
        name,
        orbit,
        anim,
        still: false,
        setup,
        trigger,
        done,
    }
}

fn hex_nothing(_: &HexScene) {}

/// Центр подписи чипа `label` в кадре (скошенные чипы сот, волна 5).
fn chip_at(s: &HexScene, label: &str) -> Pos2 {
    let out = s.frame(vec![]);
    let t = out
        .text_hits()
        .into_iter()
        .find(|t| t.text == label)
        .unwrap_or_else(|| panic!("чип «{label}»: {:?}", out.texts()));
    t.pos + t.galley.size() * 0.5
}

fn hex_rows() -> Vec<HexRow> {
    vec![
        // --- HexOrbit.
        hrow(
            "orbit_expand",
            true,
            A_RING12,
            |s| s.state.borrow_mut().collapsed = true,
            |s| s.click(C),
            |s| !s.state.borrow().collapsed,
        ),
        hrow(
            "orbit_collapse",
            true,
            A_RING12,
            hex_nothing,
            |s| s.click(C),
            |s| s.state.borrow().collapsed,
        ),
        hrow(
            "orbit_select",
            true,
            A_COMET,
            hex_nothing,
            |s| s.click(orb_pos(1)),
            |s| s.has(|e| matches!(e, RadialEvent::Action(1))),
        ),
        hrow(
            "orbit_filter",
            true,
            A_RING12,
            hex_nothing,
            |s| {
                *s.filter.borrow_mut() = "Сота 15".into();
                let _ = s.frame(ev::text("5"));
            },
            |s| s.state.borrow().page == 1,
        ),
        hrow(
            "orbit_page",
            true,
            A_RING12,
            hex_nothing,
            |s| s.click(orb_pos(11)),
            |s| s.state.borrow().page == 1,
        ),
        hrow(
            "orbit_chips_open",
            true,
            A_CHIPS,
            hex_nothing,
            |s| s.click(orb_pos(2)),
            |s| s.state.borrow().open.is_some(),
        ),
        hrow(
            "orbit_chips_close",
            true,
            A_CHIPS,
            |s| s.click(orb_pos(2)),
            |s| s.click(orb_pos(2)),
            |s| s.state.borrow().open.is_none(),
        ),
        // Скошенные чипы сот (волна 5): наведение, нажатие, указатель над
        // чипом без движения — простой.
        hrow(
            "orbit_chip_hover",
            true,
            A_NONE,
            |s| s.click(orb_pos(2)),
            |s| s.to(chip_at(s, "Первый")),
            |s| s.state.borrow().open.is_some(),
        ),
        hrow(
            "orbit_chip_action",
            true,
            A_CHIPS,
            |s| s.click(orb_pos(2)),
            |s| s.click(chip_at(s, "Второй")),
            |s| s.has(|e| matches!(e, RadialEvent::Action(101))),
        ),
        HexRow {
            name: "orbit_still_pointer_over_chip",
            orbit: true,
            anim: A_NONE,
            still: true,
            setup: |s| {
                s.click(orb_pos(2));
                let _ = s.calm();
                s.to(chip_at(s, "Первый"));
            },
            trigger: hex_nothing,
            done: |_| true,
        },
        hrow(
            "orbit_badge_progress",
            true,
            A_LIVE,
            hex_nothing,
            |s| {
                s.count.set(17);
                s.progress.set(0.8);
                let _ = s.frame(vec![]);
            },
            |s| s.count.get() == 17,
        ),
        hrow(
            "orbit_slot_requested",
            true,
            A_NONE,
            |s| {
                s.n.set(5);
                s.slots.set(true);
            },
            |s| s.click(orb_pos(7)),
            |s| s.has(|e| matches!(e, RadialEvent::SlotRequested(7))),
        ),
        hrow(
            "orbit_arrows",
            true,
            A_NONE,
            |s| s.key(Key::Tab),
            |s| s.key(Key::ArrowRight),
            |s| s.focused.get(),
        ),
        hrow(
            "orbit_class_change",
            true,
            A_EXPAND,
            hex_nothing,
            |s| {
                s.side.set(200.0);
                let _ = s.frame(vec![]);
            },
            |s| s.side.get() == 200.0,
        ),
        HexRow {
            name: "orbit_still_pointer_over_cell",
            orbit: true,
            anim: A_NONE,
            still: true,
            setup: |s| s.to(orb_pos(3)),
            trigger: hex_nothing,
            done: |_| true,
        },
        // --- HexField.
        hrow(
            "lens_enter_rest",
            false,
            A_LENS,
            |s| s.to(pos2(400.0, 300.0)),
            |s| s.to(hex_cell(1.0, 0.0)),
            |_| true,
        ),
        hrow(
            "lens_leave",
            false,
            A_LENS,
            |s| s.to(hex_cell(1.0, 0.0)),
            |s| s.to(pos2(400.0, 300.0)),
            |_| true,
        ),
        hrow(
            "lens_move_between_cells",
            false,
            A_NONE,
            |s| s.to(hex_cell(1.0, 0.0)),
            |s| {
                for p in [hex_cell(0.5, 0.0), hex_cell(0.0, 0.0), hex_cell(0.0, 1.0)] {
                    s.to(p);
                }
            },
            |_| true,
        ),
        // Тяга поля: сдвиг за рукой без анимации; после отпускания над
        // площадью возвращается лупа (её 0,2 с).
        hrow(
            "pan_drag_release",
            false,
            A_LENS,
            |s| {
                s.pan.set(true);
                s.to(HEX_AREA);
            },
            |s| {
                let _ = s.frame(ev::press(HEX_AREA, M));
                for i in 1..=6 {
                    s.to(HEX_AREA + vec2(5.0 * i as f32, 0.0));
                }
                let _ = s.frame(ev::release(HEX_AREA + vec2(30.0, 0.0), M));
            },
            |s| s.state.borrow().pan != vec2(0.0, 0.0),
        ),
        // Двойной клик по площади — возврат сдвига за 0,5 с.
        hrow(
            "pan_double_click_home",
            false,
            A_PAN,
            |s| {
                s.pan.set(true);
                s.state.borrow_mut().pan = vec2(60.0, 0.0);
                s.to(HEX_AREA);
            },
            |s| {
                let _ = s.frame(ev::click(HEX_AREA, M));
                let _ = s.frame(ev::click(HEX_AREA, M));
            },
            |s| s.state.borrow().pan.length() < 60.0,
        ),
        // Фильтр сдвигает поле к совпадению кольца 3 (0,5 с), и без `pan`.
        hrow(
            "filter_shift_field",
            false,
            A_PAN,
            |s| s.to(pos2(400.0, 300.0)),
            |s| {
                *s.filter.borrow_mut() = "Сота 19".into();
                let _ = s.frame(vec![]);
            },
            |s| s.state.borrow().pan != vec2(0.0, 0.0),
        ),
        hrow(
            "field_select",
            false,
            A_COMET,
            hex_nothing,
            |s| s.click(field_pos(8)),
            |s| s.has(|e| matches!(e, RadialEvent::Action(8))),
        ),
        hrow(
            "field_page",
            false,
            A_COMET,
            |s| s.n.set(40),
            |s| s.click(field_pos(36)),
            |s| s.state.borrow().page == 1,
        ),
        hrow(
            "field_chips_open",
            false,
            A_CHIPS,
            hex_nothing,
            |s| s.click(field_pos(2)),
            |s| s.state.borrow().open.is_some(),
        ),
        hrow(
            "field_chips_close",
            false,
            A_CHIPS,
            |s| s.click(field_pos(2)),
            |s| s.click(field_pos(2)),
            |s| s.state.borrow().open.is_none(),
        ),
        hrow(
            "field_chip_action",
            false,
            A_CHIPS,
            |s| s.click(field_pos(2)),
            |s| s.click(chip_at(s, "Первый")),
            |s| s.has(|e| matches!(e, RadialEvent::Action(100))),
        ),
        HexRow {
            name: "field_still_pointer_over_chip",
            orbit: false,
            anim: A_NONE,
            still: true,
            setup: |s| {
                s.click(field_pos(2));
                let _ = s.calm();
                s.to(chip_at(s, "Второй"));
            },
            trigger: hex_nothing,
            done: |_| true,
        },
        hrow(
            "field_badge_progress",
            false,
            A_LIVE,
            hex_nothing,
            |s| {
                s.count.set(17);
                s.progress.set(0.8);
                let _ = s.frame(vec![]);
            },
            |s| s.count.get() == 17,
        ),
        hrow(
            "field_slot_requested",
            false,
            A_LENS,
            |s| {
                s.n.set(10);
                s.slots.set(true);
            },
            |s| s.click(field_pos(12)),
            |s| s.has(|e| matches!(e, RadialEvent::SlotRequested(12))),
        ),
        hrow(
            "field_arrows",
            false,
            A_NONE,
            |s| {
                s.inline.set(true);
                s.key(Key::Tab);
            },
            |s| s.key(Key::ArrowRight),
            |s| s.focused.get(),
        ),
        hrow(
            "field_home_key",
            false,
            A_PAN,
            |s| {
                s.inline.set(true);
                s.pan.set(true);
                s.state.borrow_mut().pan = vec2(60.0, 0.0);
                s.key(Key::Tab);
            },
            |s| s.key(Key::Home),
            |s| s.state.borrow().pan.length() < 60.0,
        ),
        hrow(
            "field_class_change",
            false,
            A_EXPAND,
            hex_nothing,
            |s| {
                s.side.set(150.0);
                let _ = s.frame(vec![]);
            },
            |s| s.side.get() == 150.0,
        ),
        HexRow {
            name: "field_still_pointer_over_cell",
            orbit: false,
            anim: A_NONE,
            still: true,
            setup: |s| s.to(hex_cell(1.0, 0.0)),
            trigger: hex_nothing,
            done: |_| true,
        },
    ]
}

/// Лупа поля просит кадры только пока растёт или гаснет (0,2 с);
/// неподвижный указатель и ход по полю на полной силе — кадры самого egui.
/// Остальные строки — как у основной таблицы: бюджет по самой длинной
/// анимации триггера.
#[test]
fn idle_after_hex_triggers() {
    let mut fails = Vec::new();
    for animate in [false, true] {
        for row in hex_rows() {
            let anim = if animate {
                (row.anim * 60.0).ceil() as usize
            } else {
                0
            };
            let limit = anim + EGUI_SLACK;
            let s = HexScene::new(animate, row.orbit);
            assert!(s.calm(), "«{}»: сцена не успокоилась", row.name);
            (row.setup)(&s);
            if !s.calm() {
                fails.push(format!("«{}»: подготовка не успокоилась", row.name));
                continue;
            }
            let _ = std::mem::take(&mut *s.events.borrow_mut());
            (row.trigger)(&s);
            let idle_after = (1..=limit).find(|_| s.frame(vec![]).repaint_delay() == Duration::MAX);
            if !(row.done)(&s) {
                fails.push(format!("«{}»: триггер не сработал", row.name));
                continue;
            }
            match idle_after {
                None => fails.push(format!(
                    "«{}» (анимация {animate}): кадры идут дольше {limit}",
                    row.name
                )),
                Some(n) => {
                    if row.still && n != 1 {
                        fails.push(format!("«{}»: кадр без причины ({n})", row.name));
                    }
                    if (0..3).any(|_| s.frame(vec![]).repaint_delay() != Duration::MAX) {
                        fails.push(format!("«{}»: снова кадр", row.name));
                    }
                }
            }
        }
    }
    assert!(fails.is_empty(), "простой нарушен:\n{}", fails.join("\n"));
}

/// Кадры после колеса над списком — те же, что после колеса над пустым
/// миром (сглаживание egui): панель своих не просит.
#[test]
fn wheel_frames_are_eguis_own() {
    let frames_after = |over_list: bool| {
        let s = TinyScene::new(false);
        assert!(s.calm());
        s.open_list();
        assert!(s.calm());
        let p = if over_list {
            s.at("Пункт 3")
        } else {
            pos2(700.0, 500.0)
        };
        let _ = s.frame(vec![Event::PointerMoved(p)]);
        assert!(s.calm());
        let _ = s.frame(vec![ev::wheel(vec2(0.0, -200.0), M)]);
        (1..=120)
            .find(|_| s.frame(vec![]).repaint_delay() == Duration::MAX)
            .expect("простой")
    };
    let (list, world) = (frames_after(true), frames_after(false));
    assert!(list <= world, "над списком {list}, над миром {world}");
}

// ---------------------------------------------------------------------------
// Мусор в состоянии (A7): приложение каждый кадр заново пишет в
// `RadialState` недопустимые значения — разные, но с **одним** каноническим
// видом после приведения. Панель синхронизирует один раз, дальше своих
// кадров не просит: «вход ≠ канонический» сам по себе не источник кадров.

/// Запросы перерисовки из кода крейта за прошлый кадр
/// (`Context::repaint_causes`): задержка не годится — egui сам делает лишний
/// кадр после своего же запроса.
fn our_requests(ui: &Ui) -> usize {
    ui.ctx()
        .repaint_causes()
        .iter()
        .filter(|c| c.file.contains("egui-radial"))
        .count()
}

/// Кадры (номера) с собственными запросами крейта за `frames` кадров без
/// событий; перед каждым кадром приложение пишет `junk(i)` в состояние.
/// Первые `sync` кадров (синхронизация) не считаются.
fn junk_requests(
    frames: usize,
    sync: usize,
    junk: impl Fn(usize, &mut RadialState),
    draw: impl Fn(&mut Ui, &mut RadialState),
) -> Vec<usize> {
    let rig = Rig::new(WIDE).warmed_up();
    let state = RefCell::new(RadialState::default());
    let mut bad = Vec::new();
    for i in 0..=frames {
        let n = Cell::new(0);
        let _ = rig.frame(vec![], |ui| {
            n.set(our_requests(ui));
            let mut st = state.borrow_mut();
            junk(i, &mut st);
            draw(ui, &mut st);
        });
        // Причины кадра `i - 1` видны в кадре `i`.
        if i > sync && n.get() > 0 {
            bad.push(i - 1);
        }
    }
    bad
}

/// NaN с полезной нагрузкой `p` (разные биты — один смысл).
fn nan(p: usize) -> f32 {
    f32::from_bits(0x7fc0_0000 | (p as u32 & 0x003f_ffff))
}

fn junk_radial() -> Radial<'static, u32> {
    let mut r = Radial::new()
        .node(Node::new("А", 1).id("a"))
        .node(Node::toggle("Т", false).id("t"))
        .node(
            Node::container("М")
                .id("m")
                .child(Child::new("Ч", 2).id("c")),
        );
    for i in 0..8u32 {
        r.push(Node::new(format!("Н{i}"), 10 + i).id(("n", i)));
    }
    r
}

/// Мусор выбора/раскрытия/страницы: неизвестные id, не-действие в выборе,
/// ребёнок и узел без детей в раскрытии, страница за краем. Канонический вид
/// один: ничего не выбрано и не раскрыто, последняя страница.
fn junk_core(i: usize, s: &mut RadialState) {
    let id = |k: &str| RadialId::new(k).0;
    s.selected = match i % 4 {
        0 => Some(0xdead_0000 + i as u64),
        1 => Some(id("t")),
        2 => Some(id("m")),
        _ => None,
    };
    s.open = match i % 3 {
        0 => Some(0xbeef_0000 + i as u64),
        1 => Some(id("c")),
        _ => Some(id("a")),
    };
    s.page = usize::MAX - i;
}

/// Первые восемь номеров для сообщения.
fn head(v: &[usize]) -> &[usize] {
    &v[..v.len().min(8)]
}

#[test]
fn garbage_state_rewritten_every_frame_settles() {
    const N: usize = 10_000;
    let square = |d: f32| Rect::from_center_size(C, vec2(d, d));
    // `Orbit`: сдвиг не читается — мусор в нём тоже не источник кадров.
    let bad = junk_requests(
        N,
        1,
        |i, s| {
            junk_core(i, s);
            s.pan = vec2(nan(i), f32::NEG_INFINITY);
        },
        |ui, s| {
            let _ = Orbit::new("junk-orbit").capacity(SLOTS).show_in(
                ui,
                square(480.0),
                &junk_radial(),
                s,
            );
        },
    );
    assert!(
        bad.is_empty(),
        "Orbit: свои кадры на мусоре {:?}",
        head(&bad)
    );

    let field = |ui: &mut Ui, s: &mut RadialState| {
        let _ = egui_radial::HexField::new("junk-field")
            .size(Size::Fixed(300.0))
            .pan(true)
            .show_in(ui, square(300.0), &junk_radial(), s);
    };
    // `HexField`, канонический сдвиг — ноль: NaN с разной нагрузкой, ±∞,
    // −0,0 и честный ноль.
    let bad = junk_requests(
        N,
        1,
        |i, s| {
            junk_core(i, s);
            s.pan = match i % 5 {
                0 => vec2(nan(i), nan(i * 7 + 3)),
                1 => vec2(f32::INFINITY, f32::NEG_INFINITY),
                2 => vec2(-0.0, -0.0),
                3 => vec2(nan(i), -0.0),
                _ => vec2(0.0, 0.0),
            };
        },
        field,
    );
    assert!(
        bad.is_empty(),
        "HexField (ноль): свои кадры {:?}",
        head(&bad)
    );
    // `HexField`, канонический сдвиг — на пределе 92 по оси x: разные длины
    // одного направления, −0,0 по y.
    let bad = junk_requests(
        N,
        1,
        |i, s| {
            junk_core(i, s);
            s.pan = match i % 4 {
                0 => vec2(1000.0 + i as f32, 0.0),
                1 => vec2(f32::MAX, -0.0),
                2 => vec2(92.0, 0.0),
                _ => vec2(1.0e30, -0.0),
            };
        },
        field,
    );
    assert!(
        bad.is_empty(),
        "HexField (предел): свои кадры {:?}",
        head(&bad)
    );
    // По диагонали: зажим за кадр дважды (вход и итог) обязан совпасть по
    // битам — иначе «панель сама сдвинула» каждый кадр.
    let bad = junk_requests(
        N,
        1,
        |i, s| {
            junk_core(i, s);
            // Множитель — степень двойки: направление то же до бита.
            let m = (1u32 << (i % 4)) as f32;
            s.pan = vec2(917_754_624.0, 397_147_904.0) * m;
        },
        field,
    );
    assert!(
        bad.is_empty(),
        "HexField (диагональ): свои кадры {:?}",
        head(&bad)
    );
}

/// Один раз записанный мусор, меняющий **итог** (был выбор — стал «нет»),
/// синхронизируется одним кадром: приложение, нарисованное до панели,
/// видело старое. Смена допустимого состояния самим приложением — его дело:
/// панель кадров не просит.
#[test]
fn garbage_once_changing_effective_state_requests_one_frame() {
    let rig = Rig::new(WIDE).warmed_up();
    let state = RefCell::new(RadialState::default());
    state.borrow_mut().select(RadialId::new("a"));
    let n = Cell::new(0);
    let draw = |ui: &mut Ui| {
        n.set(n.get() + our_requests(ui));
        let _ = Orbit::new("junk-once").capacity(SLOTS).show_in(
            ui,
            Rect::from_center_size(C, vec2(480.0, 480.0)),
            &junk_radial(),
            &mut state.borrow_mut(),
        );
    };
    let _ = rig.settle(4, &draw);
    n.set(0);
    state.borrow_mut().selected = Some(0xdead_beef);
    for _ in 0..6 {
        let _ = rig.frame(vec![], &draw);
    }
    assert_eq!(state.borrow().selected, None);
    assert_eq!(n.get(), 1, "ровно один синхронизирующий кадр");

    n.set(0);
    state.borrow_mut().select(RadialId::new("a"));
    for _ in 0..6 {
        let _ = rig.frame(vec![], &draw);
    }
    assert_eq!(
        n.get(),
        0,
        "допустимое состояние приложения — без кадров панели"
    );
}

/// Событие для приложения просит кадр и тогда, когда состояние панели не
/// изменилось (переключатель: `Toggled`, выбора нет): приложение,
/// нарисованное до панели, увидит новое значение без движения мыши.
#[test]
fn semantic_event_without_state_change_requests_frame() {
    let rig = Rig::new(WIDE).warmed_up();
    let state = RefCell::new(RadialState::default());
    let on = Cell::new(false);
    let n = Cell::new(0);
    let draw = |ui: &mut Ui| {
        n.set(n.get() + our_requests(ui));
        let r = Radial::new()
            .node(Node::new("А", 1).id("a"))
            .node(Node::toggle("Т", on.get()).id("t"));
        let out = Orbit::new("junk-toggle").show_in(
            ui,
            Rect::from_center_size(C, vec2(480.0, 480.0)),
            &r,
            &mut state.borrow_mut(),
        );
        for e in out.events {
            if let RadialEvent::Toggled { on: v, .. } = e {
                on.set(v);
            }
        }
    };
    let _ = rig.settle(4, &draw);
    // Узел «Т» — второй из двух: внизу кольца.
    let p = C + vec2(0.0, RING);
    let _ = rig.frame(vec![Event::PointerMoved(p)], &draw);
    n.set(0);
    let _ = rig.frame(ev::click(p, M), &draw);
    for _ in 0..4 {
        let _ = rig.frame(vec![], &draw);
    }
    assert!(on.get(), "переключатель нажат");
    assert_eq!(n.get(), 1, "событие — один кадр панели");
}

/// Панель сама меняет состояние без события (чипы закрыты кликом мимо):
/// кадр — один, приложение до панели видело чипы открытыми.
#[test]
fn own_change_without_event_requests_frame() {
    let rig = Rig::new(WIDE).warmed_up();
    let state = RefCell::new(RadialState::default());
    state.borrow_mut().set_open(Some(RadialId::new("m")));
    let n = Cell::new(0);
    let draw = |ui: &mut Ui| {
        n.set(n.get() + our_requests(ui));
        let _ = Orbit::new("junk-close")
            .capacity(SLOTS)
            .animate(false)
            .show_in(
                ui,
                Rect::from_center_size(C, vec2(480.0, 480.0)),
                &junk_radial(),
                &mut state.borrow_mut(),
            );
    };
    let _ = rig.settle(4, &draw);
    assert!(state.borrow().open.is_some());
    let p = pos2(900.0, 560.0);
    let _ = rig.frame(vec![Event::PointerMoved(p)], &draw);
    n.set(0);
    let _ = rig.frame(ev::click(p, M), &draw);
    for _ in 0..4 {
        let _ = rig.frame(vec![], &draw);
    }
    assert_eq!(state.borrow().open, None, "клик мимо закрыл чипы");
    assert_eq!(n.get(), 1, "своя смена без события — один кадр панели");
}

// ---------------------------------------------------------------------------
// Веер (этап 3): `Fan` — `show_in` (квадрат 480, `Corner::BottomRight`) и HUD
// (`Size::Fixed(480)`, хаб в `FAN_A`, прижим включён). Каждая строка — на
// свежей сцене. Геометрия макета v7 (k = 1): хаб в 38 от угла квадрата веера,
// хорды ячеек 142 и 196, второй ряд 200..246.

/// Хаб HUD-веера до тяги.
const FAN_A: Pos2 = Pos2::new(700.0, 400.0);
/// Хаб в верхнем левом углу (строки с переворотом ориентации).
const FAN_TL: Pos2 = Pos2::new(150.0, 150.0);
/// Точка мира вне веера (и вне HUD-веера).
const FAN_WORLD: Pos2 = Pos2::new(100.0, 560.0);
const FAN_INSET: f32 = 38.0;
const FAN_A0: f32 = 142.0;
const FAN_A1: f32 = 196.0;
const FAN_KP0: f32 = 200.0;
const FAN_KP1: f32 = 246.0;
/// Раскрытие ряда из трёх и из шести детей: 0,45 + (k − 1) · 0,045 с.
const A_KIDS3: f32 = 0.45 + 2.0 * 0.045;
const A_KIDS6: f32 = 0.45 + 5.0 * 0.045;
/// Смена страницы узлов (и фильтр, сдвигающий страницу): 0,55 + 6 · 0,04 с.
const A_FAN_PAGE: f32 = 0.55 + 6.0 * 0.04;
/// Закрытие ряда детей: чипы гаснут 0,2 с.
const A_FAN_CLOSE: f32 = 0.2;
/// Рамка `show_in` веера.
fn fan_rect() -> Rect {
    Rect::from_center_size(C, egui::Vec2::splat(480.0))
}

fn fan_signs(c: Corner) -> egui::Vec2 {
    match c {
        Corner::TopLeft => vec2(1.0, 1.0),
        Corner::TopRight => vec2(-1.0, 1.0),
        Corner::BottomLeft => vec2(1.0, -1.0),
        _ => vec2(-1.0, -1.0),
    }
}

fn fan_hub(r: Rect, c: Corner) -> Pos2 {
    let s = fan_signs(c);
    let corner = pos2(
        if s.x > 0.0 { r.left() } else { r.right() },
        if s.y > 0.0 { r.top() } else { r.bottom() },
    );
    corner + s * FAN_INSET
}

fn fan_at(r: Rect, c: Corner, v: egui::Vec2) -> Pos2 {
    fan_hub(r, c) + fan_signs(c) * v
}

fn fan_u(deg: f32) -> egui::Vec2 {
    egui::Vec2::angled(deg.to_radians())
}

struct FanScene {
    rig: Rig,
    animate: bool,
    /// HUD (иначе `show_in`).
    hud: bool,
    corner: Cell<Corner>,
    children: Cell<FanChildren>,
    nodes: Cell<u32>,
    side: Cell<f32>,
    anchor: Cell<Pos2>,
    count: Cell<u32>,
    progress: Cell<f32>,
    filter: RefCell<String>,
    state: RefCell<RadialState>,
    events: RefCell<Vec<RadialEvent<u32>>>,
    /// Квадрат веера в раскрытом виде (последний, пока не свёрнут).
    geo: Cell<Rect>,
    /// Последние `repaint`-ответы холста мира.
    world_clicked: Cell<bool>,
}

impl FanScene {
    fn new(animate: bool, hud: bool) -> Self {
        Self {
            rig: Rig::new(WIDE).warmed_up(),
            animate,
            hud,
            corner: Cell::new(Corner::BottomRight),
            children: Cell::new(FanChildren::Row),
            nodes: Cell::new(6),
            side: Cell::new(480.0),
            anchor: Cell::new(FAN_A),
            count: Cell::new(2),
            progress: Cell::new(0.25),
            filter: RefCell::default(),
            state: RefCell::default(),
            events: RefCell::default(),
            geo: Cell::new(Rect::NOTHING),
            world_clicked: Cell::new(false),
        }
    }

    /// Узлы: 1 — бейдж и прогресс, 2 — три ребёнка, 3 — пять, 4 — восемь
    /// (больше страницы детей).
    fn radial(&self) -> Radial<'static, u32> {
        let mut r = Radial::new();
        for i in 0..self.nodes.get() {
            let mut node = Node::new(format!("Узел {i}"), i).id(("fn", i));
            if i == 1 {
                node = node
                    .badge(Badge::count(self.count.get()))
                    .progress(self.progress.get());
            }
            let kids = match i {
                2 => 3,
                3 => 5,
                4 => 8,
                _ => 0,
            };
            for j in 0..kids {
                node =
                    node.child(Child::new(format!("Дитя {i}.{j}"), 100 * i + j).id(("fk", i, j)));
            }
            r.push(node);
        }
        r
    }

    fn draw(&self, ui: &mut Ui) {
        let world = ui.interact(
            ui.max_rect(),
            Id::unique("idle-fan-world"),
            Sense::CLICK | Sense::DRAG,
        );
        self.world_clicked
            .set(self.world_clicked.get() | world.clicked());
        let filter = self.filter.borrow().clone();
        let r = self.radial();
        let fan = Fan::new("idle-fan")
            .size(Size::Fixed(self.side.get()))
            .corner(self.corner.get())
            .children(self.children.get())
            .filter(&filter)
            .shortcuts(true)
            .animate(self.animate);
        let out = if self.hud {
            let ctx = ui.ctx().clone();
            fan.anchor(self.anchor.get())
                .movable(true)
                .pinning(Pinning::snap())
                .show_hud(
                    &ctx,
                    Id::unique("idle-fan-layer"),
                    &r,
                    &mut self.state.borrow_mut(),
                )
        } else {
            fan.show_in(ui, fan_rect(), &r, &mut self.state.borrow_mut())
        };
        if !self.state.borrow().collapsed && self.side.get() >= 480.0 {
            self.geo.set(out.used_rect);
        }
        self.events.borrow_mut().extend(out.events);
    }

    fn frame(&self, events: Vec<Event>) -> FrameOutput {
        self.rig.frame(events, |ui| self.draw(ui))
    }

    fn calm(&self) -> bool {
        (0..=ANIM_BUDGET).any(|_| self.frame(vec![]).repaint_delay() == Duration::MAX)
    }

    fn to(&self, p: Pos2) {
        let _ = self.frame(vec![Event::PointerMoved(p)]);
    }

    fn click(&self, p: Pos2) {
        self.to(p);
        let _ = self.frame(ev::click(p, M));
    }

    fn key(&self, k: Key) {
        let _ = self.frame(ev::key(k, M));
    }

    fn has(&self, f: impl Fn(&RadialEvent<u32>) -> bool) -> bool {
        self.events.borrow().iter().any(f)
    }

    /// Хаб раскрытого веера.
    fn hub(&self) -> Pos2 {
        fan_hub(self.geo.get(), self.corner.get())
    }

    /// Центр ячейки `i` из `n` (середина оси клина между хордами).
    fn cell(&self, i: usize, n: usize) -> Pos2 {
        let w = 90.0 / n.max(3) as f32;
        fan_at(
            self.geo.get(),
            self.corner.get(),
            fan_u((i as f32 + 0.5) * w) * (0.5 * (FAN_A0 + FAN_A1)),
        )
    }

    /// Ребёнок `j` ряда у ячейки `cell`: ряд центрирован на родителе.
    fn kid(&self, cell: usize, n: usize, j: usize, kids: usize) -> Pos2 {
        let w = 90.0 / n.max(3) as f32;
        let first = ((cell as f32 + 0.5) - 0.5 * (kids as f32 - 1.0) - 0.5)
            .clamp(0.0, (n.max(3) as f32 - kids as f32).max(0.0));
        fan_at(
            self.geo.get(),
            self.corner.get(),
            fan_u((first + j as f32 + 0.5) * w) * (0.5 * (FAN_KP0 + FAN_KP1)),
        )
    }

    /// Выемка подложки между хабом и ячейками: поглощает, формой не занята.
    fn plate(&self) -> Pos2 {
        fan_at(self.geo.get(), self.corner.get(), fan_u(30.0) * 90.0)
    }

    /// Тяга хаба из `from` в `to` с отпусканием.
    fn drag(&self, from: Pos2, to: Pos2) {
        self.to(from);
        let _ = self.rig.drag(from, to, 8, M, |ui| self.draw(ui));
    }
}

struct FanRow {
    name: &'static str,
    hud: bool,
    anim: f32,
    still: bool,
    setup: fn(&FanScene),
    trigger: fn(&FanScene),
    done: fn(&FanScene) -> bool,
}

fn frow(
    name: &'static str,
    hud: bool,
    anim: f32,
    setup: fn(&FanScene),
    trigger: fn(&FanScene),
    done: fn(&FanScene) -> bool,
) -> FanRow {
    FanRow {
        name,
        hud,
        anim,
        still: false,
        setup,
        trigger,
        done,
    }
}

fn fan_nothing(_: &FanScene) {}

fn fan_rows() -> Vec<FanRow> {
    vec![
        // --- Раскрытие, выбор.
        frow(
            "in_expand",
            false,
            A_EXPAND,
            |s| s.state.borrow_mut().collapsed = true,
            |s| s.click(fan_hub(fan_rect(), Corner::BottomRight)),
            |s| !s.state.borrow().collapsed,
        ),
        frow(
            "in_collapse",
            false,
            A_EXPAND,
            fan_nothing,
            |s| s.click(s.hub()),
            |s| s.state.borrow().collapsed,
        ),
        frow(
            "in_select",
            false,
            A_NONE,
            fan_nothing,
            |s| s.click(s.cell(1, 6)),
            |s| s.has(|e| matches!(e, RadialEvent::Action(1))),
        ),
        frow(
            "hud_expand",
            true,
            A_EXPAND,
            |s| s.state.borrow_mut().collapsed = true,
            |s| s.click(FAN_A),
            |s| !s.state.borrow().collapsed,
        ),
        frow(
            "hud_collapse",
            true,
            A_EXPAND,
            fan_nothing,
            |s| s.click(s.hub()),
            |s| s.state.borrow().collapsed,
        ),
        frow(
            "hud_select",
            true,
            A_NONE,
            fan_nothing,
            |s| s.click(s.cell(1, 6)),
            |s| s.has(|e| matches!(e, RadialEvent::Action(1))),
        ),
        // --- Дети: ряд открыт/закрыт, выбор ребёнка, смена ряд <-> плашки.
        frow(
            "in_row_open",
            false,
            A_KIDS3,
            fan_nothing,
            |s| s.click(s.cell(2, 6)),
            |s| s.state.borrow().open.is_some(),
        ),
        frow(
            "in_row_close_world",
            false,
            A_FAN_CLOSE,
            |s| s.click(s.cell(2, 6)),
            |s| s.click(FAN_WORLD),
            |s| s.state.borrow().open.is_none(),
        ),
        frow(
            "in_row_close_esc",
            false,
            A_FAN_CLOSE,
            |s| {
                s.click(s.cell(2, 6));
                s.key(Key::Tab);
                s.key(Key::Tab);
            },
            |s| s.key(Key::Escape),
            |s| s.state.borrow().open.is_none(),
        ),
        frow(
            "in_row_kid_select",
            false,
            A_NONE,
            |s| s.click(s.cell(2, 6)),
            |s| s.click(s.kid(2, 6, 1, 3)),
            |s| s.has(|e| matches!(e, RadialEvent::Action(201))),
        ),
        frow(
            "hud_row_open",
            true,
            A_KIDS3,
            fan_nothing,
            |s| s.click(s.cell(2, 6)),
            |s| s.state.borrow().open.is_some(),
        ),
        frow(
            "hud_row_close_world",
            true,
            A_FAN_CLOSE,
            |s| s.click(s.cell(2, 6)),
            |s| s.click(FAN_WORLD),
            |s| s.state.borrow().open.is_none(),
        ),
        frow(
            "in_row_to_plates",
            false,
            A_NONE,
            |s| s.click(s.cell(3, 6)),
            |s| {
                s.children.set(FanChildren::Plates);
                let _ = s.frame(vec![]);
            },
            |s| s.children.get() == FanChildren::Plates,
        ),
        frow(
            "in_plates_to_row",
            false,
            A_NONE,
            |s| {
                s.children.set(FanChildren::Plates);
                s.click(s.cell(3, 6));
            },
            |s| {
                s.children.set(FanChildren::Row);
                let _ = s.frame(vec![]);
            },
            |s| s.children.get() == FanChildren::Row,
        ),
        frow(
            "hud_row_to_plates",
            true,
            A_NONE,
            |s| s.click(s.cell(3, 6)),
            |s| {
                s.children.set(FanChildren::Plates);
                let _ = s.frame(vec![]);
            },
            |s| s.children.get() == FanChildren::Plates,
        ),
        // --- Страницы: детей (больше шести) и узлов.
        frow(
            "in_kids_page",
            false,
            A_KIDS6,
            |s| s.click(s.cell(4, 6)),
            |s| s.click(s.kid(4, 6, 5, 6)),
            |s| s.state.borrow().open.is_some(),
        ),
        frow(
            "in_nodes_page",
            false,
            A_FAN_PAGE,
            |s| {
                s.nodes.set(10);
                let _ = s.frame(vec![]);
            },
            |s| s.click(s.cell(6, 7)),
            |s| s.state.borrow().page == 1,
        ),
        frow(
            "hud_nodes_page",
            true,
            A_FAN_PAGE,
            |s| {
                s.nodes.set(10);
                let _ = s.frame(vec![]);
            },
            |s| s.click(s.cell(6, 7)),
            |s| s.state.borrow().page == 1,
        ),
        // --- Фильтр, бейдж и прогресс.
        frow(
            "in_filter",
            false,
            A_FAN_PAGE,
            |s| {
                s.nodes.set(10);
                let _ = s.frame(vec![]);
            },
            |s| {
                *s.filter.borrow_mut() = "Узел 9".into();
                let _ = s.frame(ev::text("9"));
            },
            |s| s.filter.borrow().as_str() == "Узел 9",
        ),
        frow(
            "hud_filter",
            true,
            A_NONE,
            fan_nothing,
            |s| {
                *s.filter.borrow_mut() = "Узел 3".into();
                let _ = s.frame(ev::text("3"));
            },
            |s| s.filter.borrow().as_str() == "Узел 3",
        ),
        frow(
            "in_badge_progress",
            false,
            A_LIVE,
            fan_nothing,
            |s| {
                s.count.set(7);
                s.progress.set(0.8);
                let _ = s.frame(vec![]);
            },
            |s| s.count.get() == 7,
        ),
        frow(
            "hud_badge_progress",
            true,
            A_LIVE,
            fan_nothing,
            |s| {
                s.count.set(7);
                s.progress.set(0.8);
                let _ = s.frame(vec![]);
            },
            |s| s.count.get() == 7,
        ),
        // --- HUD: тяга хаба с переворотом ориентации, закрепление.
        frow(
            "hud_drag_flip_release",
            true,
            A_NONE,
            |s| {
                s.corner.set(Corner::Auto);
                s.anchor.set(FAN_TL);
            },
            |s| s.drag(FAN_TL, pos2(850.0, 490.0)),
            |s| s.state.borrow().placement.is_some(),
        ),
        frow(
            "hud_drag_stay_release",
            true,
            A_NONE,
            fan_nothing,
            |s| s.drag(FAN_A, FAN_A + vec2(-40.0, -30.0)),
            |s| s.state.borrow().placement.is_some(),
        ),
        frow(
            "hud_pin",
            true,
            A_NONE,
            fan_nothing,
            |s| {
                s.drag(
                    FAN_A,
                    pos2(1000.0 - 12.0 - 38.0 - 5.0, 600.0 - 12.0 - 38.0 - 5.0),
                )
            },
            |s| s.has(|e| matches!(e, RadialEvent::Pinned(_))),
        ),
        frow(
            "hud_unpin",
            true,
            A_NONE,
            |s| {
                s.state.borrow_mut().placement = Some(Placement::Pinned {
                    anchor: Anchor::BottomRight,
                    margin: 12.0,
                });
            },
            |s| {
                let hub = pos2(1000.0 - 12.0 - 38.0, 600.0 - 12.0 - 38.0);
                s.drag(hub, hub + vec2(-250.0, -150.0));
            },
            |s| s.has(|e| matches!(e, RadialEvent::Unpinned)),
        ),
        // --- Смена угла, размера и класса.
        frow(
            "in_corner_change",
            false,
            A_NONE,
            fan_nothing,
            |s| {
                s.corner.set(Corner::TopLeft);
                let _ = s.frame(vec![]);
            },
            |s| s.corner.get() == Corner::TopLeft,
        ),
        frow(
            "hud_corner_change",
            true,
            A_NONE,
            fan_nothing,
            |s| {
                s.corner.set(Corner::TopLeft);
                let _ = s.frame(vec![]);
            },
            |s| s.corner.get() == Corner::TopLeft,
        ),
        frow(
            "in_size_class_change",
            false,
            A_NONE,
            fan_nothing,
            |s| {
                s.side.set(150.0);
                let _ = s.frame(vec![]);
            },
            |s| s.side.get() == 150.0,
        ),
        frow(
            "hud_size_class_change",
            true,
            A_NONE,
            fan_nothing,
            |s| {
                s.side.set(150.0);
                let _ = s.frame(vec![]);
            },
            |s| s.side.get() == 150.0,
        ),
        frow(
            "hud_size_change_same_class",
            true,
            A_NONE,
            fan_nothing,
            |s| {
                s.side.set(560.0);
                let _ = s.frame(vec![]);
            },
            |s| s.side.get() == 560.0,
        ),
        // --- Неподвижный указатель над подложкой, над ячейкой.
        FanRow {
            name: "in_still_pointer_over_plate",
            hud: false,
            anim: A_NONE,
            still: true,
            setup: |s| s.to(s.plate()),
            trigger: fan_nothing,
            done: |_| true,
        },
        FanRow {
            name: "hud_still_pointer_over_plate",
            hud: true,
            anim: A_NONE,
            still: true,
            setup: |s| s.to(s.plate()),
            trigger: fan_nothing,
            done: |_| true,
        },
        FanRow {
            name: "hud_still_pointer_over_cell",
            hud: true,
            anim: A_NONE,
            still: true,
            setup: |s| s.to(s.cell(1, 6)),
            trigger: fan_nothing,
            done: |_| true,
        },
    ]
}

/// Простой после триггеров веера: `show_in` и HUD, с анимацией и без. Бюджет
/// строки — длительность самой длинной анимации триггера; неподвижный
/// указатель над подложкой и ячейкой — кадры самого egui.
#[test]
fn idle_after_fan_triggers() {
    let mut fails = Vec::new();
    for animate in [false, true] {
        for row in fan_rows() {
            let anim = if animate {
                (row.anim * 60.0).ceil() as usize
            } else {
                0
            };
            let limit = anim + EGUI_SLACK;
            let s = FanScene::new(animate, row.hud);
            assert!(s.calm(), "«{}»: сцена не успокоилась", row.name);
            (row.setup)(&s);
            if !s.calm() {
                fails.push(format!("«{}»: подготовка не успокоилась", row.name));
                continue;
            }
            let _ = std::mem::take(&mut *s.events.borrow_mut());
            (row.trigger)(&s);
            let idle_after = (1..=limit).find(|_| s.frame(vec![]).repaint_delay() == Duration::MAX);
            if !(row.done)(&s) {
                fails.push(format!("«{}»: триггер не сработал", row.name));
                continue;
            }
            match idle_after {
                None => fails.push(format!(
                    "«{}» (анимация {animate}): кадры идут дольше {limit}",
                    row.name
                )),
                Some(n) => {
                    if row.still && n != 1 {
                        fails.push(format!("«{}»: кадр без причины ({n})", row.name));
                    }
                    if (0..3).any(|_| s.frame(vec![]).repaint_delay() != Duration::MAX) {
                        fails.push(format!("«{}»: снова кадр", row.name));
                    }
                }
            }
        }
    }
    assert!(fails.is_empty(), "простой нарушен:\n{}", fails.join("\n"));
}

// ---------------------------------------------------------------------------
// Колесо (этап 4): `Wheel` — `show_popup` (открывается приложением, у жеста —
// нажатием правой кнопки по миру), `show_hud` и `show_in`. Центр колеса `WC`,
// экран 1000 × 600, масштаб 1 (апофемы секторов 58 и 132, плитки на 140..178).
// Каждая строка — на свежей сцене. Жест просит кадры только пока идёт ввод
// egui (своих таймеров нет): с зажатой неподвижной кнопкой — простой.

/// Центр колеса.
const WC: Pos2 = Pos2::new(500.0, 300.0);
const W_R0: f32 = 58.0;
const W_R1: f32 = 132.0;
const W_K_MID: f32 = 0.5 * (140.0 + 178.0);
/// Точка мира вне колеса.
const W_WORLD: Pos2 = Pos2::new(120.0, 120.0);
const W_RIGHT: PointerButton = PointerButton::Secondary;
/// Появление/уход колеса и раскрытие плиток: бюджет по самой длинной
/// анимации (раскрытие 0,9 с, плитки 0,45 + 6 · 0,045 с, страница плиток
/// 0,55 + 6 · 0,04 с — как у веера).
const A_WHEEL_OPEN: f32 = 0.9;
/// Семь плиток: 0,45 + 6 · 0,045 с.
const A_TILES7: f32 = 0.45 + 6.0 * 0.045;

#[derive(Clone, Copy, PartialEq)]
enum WMode {
    Popup,
    Hud,
    In,
}

fn w_u(deg: f32) -> egui::Vec2 {
    egui::Vec2::angled(deg.to_radians())
}

fn w_axis(k: usize) -> f32 {
    -90.0 + 45.0 * k as f32
}

/// Середина сектора `k`.
fn w_sector(k: usize) -> Pos2 {
    WC + w_u(w_axis(k)) * (0.5 * (W_R0 + W_R1))
}

/// Середина плитки `j` из `n` у сектора `k` (клин R-W4).
fn w_tile(k: usize, j: usize, n: usize) -> Pos2 {
    let w = (n as f32 * 34.0 / W_K_MID).to_degrees().clamp(41.8, 86.8);
    let a = w_axis(k) - 0.5 * w + w / n as f32 * (j as f32 + 0.5);
    WC + w_u(a) * W_K_MID
}

struct WScene {
    rig: Rig,
    animate: bool,
    mode: WMode,
    /// Popup открыт приложением.
    open: Cell<bool>,
    /// Приложение открывает popup нажатием правой кнопки на мире.
    open_on_press: Cell<bool>,
    at: Cell<Option<Pos2>>,
    children: Cell<ChildrenStyle>,
    size: Cell<f32>,
    count: Cell<u32>,
    progress: Cell<f32>,
    /// Детей у узла 5: больше семи — страницы плиток.
    kids5: Cell<u32>,
    state: RefCell<RadialState>,
    events: RefCell<Vec<RadialEvent<u32>>>,
    world_clicked: Cell<bool>,
}

impl WScene {
    fn new(animate: bool, mode: WMode) -> Self {
        Self {
            rig: Rig::new(WIDE).warmed_up(),
            animate,
            mode,
            open: Cell::new(mode != WMode::Popup),
            open_on_press: Cell::new(false),
            at: Cell::new(None),
            children: Cell::new(ChildrenStyle::Tiles),
            size: Cell::new(480.0),
            count: Cell::new(2),
            progress: Cell::new(0.25),
            kids5: Cell::new(10),
            state: RefCell::default(),
            events: RefCell::default(),
            world_clicked: Cell::new(false),
        }
    }

    /// Узлы: 2 — три ребёнка, 3 — бейдж, 5 — `kids5`, 6 — прогресс.
    fn radial(&self) -> Radial<'static, u32> {
        let mut r = Radial::new();
        for i in 0..8u32 {
            let mut node = Node::new(format!("Узел {i}"), i).id(("wn", i));
            match i {
                2 => {
                    for j in 0..3 {
                        node =
                            node.child(Child::new(format!("Дитя {j}"), 100 + j).id(("wk", i, j)));
                    }
                }
                3 => node = node.badge(Badge::count(self.count.get())),
                5 => {
                    for j in 0..self.kids5.get() {
                        node =
                            node.child(Child::new(format!("Дитя {j}"), 500 + j).id(("wk", i, j)));
                    }
                }
                6 => node = node.progress(self.progress.get()),
                _ => {}
            }
            r.push(node);
        }
        r
    }

    fn draw(&self, ui: &mut Ui) {
        let world = ui.interact(
            ui.max_rect(),
            Id::unique("idle-wheel-world"),
            Sense::CLICK | Sense::DRAG,
        );
        self.world_clicked
            .set(self.world_clicked.get() | world.clicked() | world.secondary_clicked());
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
        let r = self.radial();
        let w = Wheel::new("idle-wheel")
            .size(Size::Fixed(self.size.get()))
            .children(self.children.get())
            .shortcuts(true)
            .animate(self.animate);
        let st = &mut self.state.borrow_mut();
        let out = match self.mode {
            WMode::Popup => w.show_popup(&ctx, at, self.open.get(), &r, st),
            WMode::Hud => w
                .anchor(at)
                .show_hud(&ctx, Id::unique("idle-wheel-layer"), &r, st),
            WMode::In => w.show_in(
                ui,
                Rect::from_center_size(at, egui::Vec2::splat(480.0)),
                &r,
                st,
            ),
        };
        if out.events.iter().any(|e| matches!(e, RadialEvent::Closed)) {
            self.open.set(false);
        }
        self.events.borrow_mut().extend(out.events);
    }

    fn frame(&self, events: Vec<Event>) -> FrameOutput {
        self.rig.frame(events, |ui| self.draw(ui))
    }

    fn calm(&self) -> bool {
        (0..=ANIM_BUDGET).any(|_| self.frame(vec![]).repaint_delay() == Duration::MAX)
    }

    fn to(&self, p: Pos2) {
        let _ = self.frame(vec![Event::PointerMoved(p)]);
    }

    fn click(&self, p: Pos2) {
        self.to(p);
        // Плитки и горячий сектор — по кадру наведения (как `hover` в `wheel.rs`).
        let _ = self.frame(vec![]);
        let _ = self.frame(ev::click(p, M));
    }

    fn key(&self, k: Key) {
        let _ = self.frame(ev::key(k, M));
    }

    fn has(&self, f: impl Fn(&RadialEvent<u32>) -> bool) -> bool {
        self.events.borrow().iter().any(f)
    }

    fn acted(&self, a: u32) -> bool {
        self.has(|e| matches!(e, RadialEvent::Action(x) if *x == a))
    }

    fn closed(&self) -> bool {
        self.has(|e| matches!(e, RadialEvent::Closed))
    }

    /// Нажатие правой кнопкой по миру: popup открывается этим кадром, жест идёт.
    fn press(&self, p: Pos2) {
        self.open_on_press.set(true);
        self.press_on(p);
    }

    /// Нажатие правой кнопкой на колесе, которое уже есть (HUD, `show_in`, popup
    /// «щелчком»).
    fn press_on(&self, p: Pos2) {
        self.to(p);
        let _ = self.frame(vec![
            Event::PointerMoved(p),
            ev::pointer_button(p, W_RIGHT, true, M),
        ]);
    }

    /// Кадры движения из `from` к `to` (кнопка зажата).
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
    }
}

struct WRow {
    name: &'static str,
    mode: WMode,
    anim: f32,
    still: bool,
    setup: fn(&WScene),
    trigger: fn(&WScene),
    done: fn(&WScene) -> bool,
}

fn wrow(
    name: &'static str,
    mode: WMode,
    anim: f32,
    setup: fn(&WScene),
    trigger: fn(&WScene),
    done: fn(&WScene) -> bool,
) -> WRow {
    WRow {
        name,
        mode,
        anim,
        still: false,
        setup,
        trigger,
        done,
    }
}

fn w_nothing(_: &WScene) {}

/// Жест правой кнопкой с нажатием у `WC` и смахом к `to`; кнопка остаётся
/// зажатой.
fn w_gesture_to(s: &WScene, to: Pos2) {
    s.press(WC);
    s.swipe(WC, to, 5);
}

/// Жест к плитке 1 из 3 у сектора 2; кнопка зажата.
fn w_gesture_tile(s: &WScene) {
    s.press(WC);
    s.swipe(WC, w_sector(2), 4);
    s.swipe(w_sector(2), w_tile(2, 1, 3), 4);
}

fn wheel_rows() -> Vec<WRow> {
    use WMode::{Hud, In, Popup};
    vec![
        // --- Открытие и закрытие popup.
        wrow(
            "popup_open",
            Popup,
            A_WHEEL_OPEN,
            w_nothing,
            |s| {
                s.open.set(true);
                let _ = s.frame(vec![]);
            },
            |s| s.open.get(),
        ),
        wrow(
            "popup_close_hub",
            Popup,
            A_WHEEL_OPEN,
            |s| s.open.set(true),
            |s| s.click(WC),
            |s| !s.open.get(),
        ),
        wrow(
            "popup_close_esc",
            Popup,
            A_WHEEL_OPEN,
            |s| s.open.set(true),
            |s| s.key(Key::Escape),
            |s| !s.open.get(),
        ),
        wrow(
            "popup_click_outside_closes_and_reaches_world",
            Popup,
            A_WHEEL_OPEN,
            |s| s.open.set(true),
            |s| s.click(W_WORLD),
            |s| !s.open.get(),
        ),
        // --- Режим «щелчком»: наведение, выбор, клавиатура.
        wrow(
            "popup_click_select",
            Popup,
            A_WHEEL_OPEN,
            |s| s.open.set(true),
            |s| s.click(w_sector(4)),
            |s| s.acted(4),
        ),
        wrow(
            "popup_digit_select",
            Popup,
            A_WHEEL_OPEN,
            |s| s.open.set(true),
            |s| s.key(Key::Num3),
            |s| s.acted(2),
        ),
        wrow(
            "popup_hover_sectors",
            Popup,
            A_NONE,
            |s| s.open.set(true),
            |s| {
                s.to(w_sector(1));
                s.to(w_sector(4));
                s.to(w_sector(7));
            },
            |s| s.open.get(),
        ),
        wrow(
            "popup_hover_between_sectors",
            Popup,
            A_NONE,
            |s| s.open.set(true),
            |s| s.to(WC + w_u(w_axis(2) + 22.5) * 90.0),
            |s| s.open.get(),
        ),
        wrow(
            "popup_hover_tiles_open",
            Popup,
            A_KIDS3,
            |s| s.open.set(true),
            |s| {
                s.to(w_sector(2));
                s.to(w_tile(2, 1, 3));
            },
            |s| s.open.get(),
        ),
        wrow(
            "popup_tile_select",
            Popup,
            A_WHEEL_OPEN,
            |s| {
                s.open.set(true);
                s.to(w_sector(2));
            },
            |s| s.click(w_tile(2, 1, 3)),
            |s| s.acted(101),
        ),
        wrow(
            "popup_hover_wedge_widens",
            Popup,
            A_TILES7,
            |s| {
                s.open.set(true);
                s.to(w_sector(2));
            },
            |s| s.to(w_sector(5)),
            |s| s.open.get(),
        ),
        wrow(
            "popup_hover_leaves_tiles",
            Popup,
            A_KIDS3,
            |s| {
                s.open.set(true);
                s.to(w_sector(2));
            },
            |s| s.to(WC + w_u(w_axis(2) + 30.0) * 230.0),
            |s| s.open.get(),
        ),
        wrow(
            "popup_tiles_page",
            Popup,
            A_FAN_PAGE,
            |s| {
                s.open.set(true);
                s.to(w_sector(5));
            },
            // Седьмая плитка при десяти детях — «ещё…»: листает страницу.
            |s| s.click(w_tile(5, 6, 7)),
            |s| s.open.get(),
        ),
        wrow(
            "popup_kids_style_callouts",
            Popup,
            A_KIDS3,
            |s| {
                s.open.set(true);
                s.to(w_sector(2));
            },
            |s| {
                s.children.set(ChildrenStyle::Callouts);
                s.to(w_sector(2) + vec2(1.0, 0.0));
            },
            |s| s.children.get() == ChildrenStyle::Callouts,
        ),
        wrow(
            "popup_resize",
            Popup,
            A_NONE,
            |s| s.open.set(true),
            |s| {
                s.size.set(300.0);
                let _ = s.frame(vec![]);
            },
            |s| s.size.get() == 300.0,
        ),
        wrow(
            "popup_badge_progress_change",
            Popup,
            A_LIVE + 0.35,
            |s| s.open.set(true),
            |s| {
                s.count.set(5);
                s.progress.set(0.8);
                let _ = s.frame(vec![]);
            },
            |s| s.count.get() == 5,
        ),
        // --- Жест: нажал, смахнул, отпустил.
        wrow(
            "gesture_press_held_still",
            Popup,
            A_WHEEL_OPEN,
            w_nothing,
            |s| s.press(WC),
            |s| s.open.get(),
        ),
        wrow(
            "gesture_swipe_held_still",
            Popup,
            A_WHEEL_OPEN,
            w_nothing,
            |s| w_gesture_to(s, w_sector(4)),
            |s| s.open.get() && s.events.borrow().is_empty(),
        ),
        wrow(
            "gesture_swipe_to_tile_held_still",
            Popup,
            A_WHEEL_OPEN,
            w_nothing,
            w_gesture_tile,
            |s| s.open.get() && s.events.borrow().is_empty(),
        ),
        wrow(
            "gesture_release_select_sector",
            Popup,
            A_WHEEL_OPEN,
            |s| w_gesture_to(s, w_sector(4)),
            |s| s.release(w_sector(4)),
            |s| s.acted(4) && s.closed(),
        ),
        wrow(
            "gesture_release_select_tile",
            Popup,
            A_WHEEL_OPEN,
            w_gesture_tile,
            |s| s.release(w_tile(2, 1, 3)),
            |s| s.acted(101) && s.closed(),
        ),
        wrow(
            "gesture_release_centre_cancels",
            Popup,
            A_WHEEL_OPEN,
            |s| {
                w_gesture_to(s, w_sector(4));
                s.swipe(w_sector(4), WC + vec2(4.0, 0.0), 5);
            },
            |s| s.release(WC + vec2(4.0, 0.0)),
            |s| s.closed() && !s.has(|e| matches!(e, RadialEvent::Action(_))),
        ),
        wrow(
            "gesture_release_without_move_click_mode",
            Popup,
            A_WHEEL_OPEN,
            |s| s.press(WC),
            |s| s.release(WC),
            |s| s.open.get() && s.events.borrow().is_empty(),
        ),
        wrow(
            "gesture_release_off_target",
            Popup,
            A_WHEEL_OPEN,
            |s| w_gesture_to(s, WC + w_u(w_axis(2) + 22.5) * 100.0),
            |s| s.release(WC + w_u(w_axis(2) + 22.5) * 100.0),
            |_| true,
        ),
        wrow(
            "gesture_hysteresis",
            Popup,
            A_KIDS3,
            |s| {
                s.press(WC);
                s.swipe(WC, w_sector(2), 4);
            },
            |s| {
                let near = WC + w_u(w_axis(2) + 30.0) * 200.0;
                s.swipe(w_sector(2), near, 4);
                s.swipe(near, WC + w_u(w_axis(2) + 30.0) * 240.0, 3);
            },
            |s| s.open.get(),
        ),
        wrow(
            "gesture_wedge_widens",
            Popup,
            A_TILES7,
            |s| {
                s.press(WC);
                s.swipe(WC, w_sector(2), 4);
            },
            |s| s.swipe(w_sector(2), w_sector(5), 6),
            |s| s.open.get(),
        ),
        wrow(
            "gesture_tiles_page",
            Popup,
            A_FAN_PAGE,
            |s| {
                s.press(WC);
                s.swipe(WC, w_sector(5), 4);
            },
            |s| {
                s.swipe(w_sector(5), w_tile(5, 6, 7), 4);
                s.release(w_tile(5, 6, 7));
            },
            |s| s.open.get(),
        ),
        wrow(
            "gesture_escape",
            Popup,
            A_WHEEL_OPEN,
            |s| w_gesture_to(s, w_sector(4)),
            |s| s.key(Key::Escape),
            |s| s.closed(),
        ),
        wrow(
            "gesture_focus_lost",
            Popup,
            A_WHEEL_OPEN,
            |s| w_gesture_to(s, w_sector(4)),
            |s| {
                s.rig.set_focused(false);
                let _ = s.frame(vec![]);
                s.rig.set_focused(true);
            },
            |s| s.open.get(),
        ),
        wrow(
            "gesture_pointer_gone",
            Popup,
            A_WHEEL_OPEN,
            |s| w_gesture_to(s, w_sector(4)),
            |s| {
                let _ = s.frame(vec![Event::PointerGone]);
            },
            |s| s.open.get(),
        ),
        wrow(
            "gesture_digit",
            Popup,
            A_WHEEL_OPEN,
            |s| w_gesture_to(s, w_sector(4)),
            |s| s.key(Key::Num2),
            |s| s.acted(1),
        ),
        wrow(
            "gesture_style_change",
            Popup,
            A_KIDS3,
            |s| {
                s.press(WC);
                s.swipe(WC, w_sector(2), 4);
            },
            |s| {
                s.children.set(ChildrenStyle::Callouts);
                let _ = s.frame(vec![]);
            },
            |s| s.children.get() == ChildrenStyle::Callouts,
        ),
        wrow(
            "gesture_resize",
            Popup,
            A_NONE,
            |s| w_gesture_to(s, w_sector(4)),
            |s| {
                s.size.set(300.0);
                let _ = s.frame(vec![]);
            },
            |s| s.size.get() == 300.0,
        ),
        wrow(
            "gesture_closed_by_app_mid_gesture",
            Popup,
            A_WHEEL_OPEN,
            |s| w_gesture_to(s, w_sector(4)),
            |s| {
                s.open.set(false);
                let _ = s.frame(vec![]);
                s.release(w_sector(4));
            },
            |s| !s.open.get(),
        ),
        // --- HUD: клик, наведение, жест со своего сектора, пустое место.
        wrow(
            "hud_hover_sectors",
            Hud,
            A_NONE,
            w_nothing,
            |s| {
                s.to(w_sector(1));
                s.to(w_sector(4));
            },
            |_| true,
        ),
        wrow(
            "hud_hover_tiles_open",
            Hud,
            A_KIDS3,
            w_nothing,
            |s| {
                s.to(w_sector(2));
                s.to(w_tile(2, 1, 3));
            },
            |_| true,
        ),
        wrow(
            "hud_select",
            Hud,
            A_NONE,
            w_nothing,
            |s| s.click(w_sector(4)),
            |s| s.acted(4),
        ),
        wrow(
            "hud_tile_select",
            Hud,
            A_KIDS3,
            |s| s.to(w_sector(2)),
            |s| s.click(w_tile(2, 1, 3)),
            |s| s.acted(101),
        ),
        wrow(
            "hud_gesture_press_swipe_held",
            Hud,
            A_KIDS3,
            w_nothing,
            |s| {
                s.press_on(w_sector(2));
                s.swipe(w_sector(2), w_tile(2, 1, 3), 5);
            },
            |s| s.events.borrow().is_empty(),
        ),
        wrow(
            "hud_gesture_release_select",
            Hud,
            A_KIDS3,
            |s| {
                s.press_on(w_sector(2));
                s.swipe(w_sector(2), w_tile(2, 1, 3), 5);
            },
            |s| s.release(w_tile(2, 1, 3)),
            |s| s.acted(101),
        ),
        wrow(
            "hud_empty_space_click",
            Hud,
            A_NONE,
            w_nothing,
            |s| s.click(W_WORLD),
            |s| s.world_clicked.get(),
        ),
        wrow(
            "hud_style_callouts",
            Hud,
            A_KIDS3,
            |s| s.to(w_sector(2)),
            |s| {
                s.children.set(ChildrenStyle::Callouts);
                s.to(w_sector(2) + vec2(1.0, 0.0));
            },
            |s| s.children.get() == ChildrenStyle::Callouts,
        ),
        wrow(
            "hud_resize",
            Hud,
            A_NONE,
            w_nothing,
            |s| {
                s.size.set(300.0);
                let _ = s.frame(vec![]);
            },
            |s| s.size.get() == 300.0,
        ),
        // --- `show_in`.
        wrow(
            "in_hover_tiles_open",
            In,
            A_KIDS3,
            w_nothing,
            |s| {
                s.to(w_sector(2));
                s.to(w_tile(2, 1, 3));
            },
            |_| true,
        ),
        wrow(
            "in_select",
            In,
            A_NONE,
            w_nothing,
            |s| s.click(w_sector(4)),
            |s| s.acted(4),
        ),
        wrow(
            "in_tile_select",
            In,
            A_KIDS3,
            |s| s.to(w_sector(2)),
            |s| s.click(w_tile(2, 1, 3)),
            |s| s.acted(101),
        ),
        wrow(
            "in_gesture_release_select",
            In,
            A_KIDS3,
            |s| {
                s.press_on(w_sector(2));
                s.swipe(w_sector(2), w_tile(2, 1, 3), 5);
            },
            |s| s.release(w_tile(2, 1, 3)),
            |s| s.acted(101),
        ),
        // --- Неподвижный указатель над колесом.
        WRow {
            name: "popup_still_pointer_over_sector",
            mode: Popup,
            anim: A_NONE,
            still: true,
            setup: |s| {
                s.open.set(true);
                s.to(w_sector(4));
            },
            trigger: w_nothing,
            done: |_| true,
        },
        WRow {
            name: "hud_still_pointer_over_sector",
            mode: Hud,
            anim: A_NONE,
            still: true,
            setup: |s| s.to(w_sector(4)),
            trigger: w_nothing,
            done: |_| true,
        },
        // Подложка (§9.5, п. 11): неподвижный указатель над её полем у
        // сектора и над ступенью у плиток; нажатие на поле — поглощено без
        // события и кадров сверх одного.
        WRow {
            name: "hud_still_pointer_over_plate",
            mode: Hud,
            anim: A_NONE,
            still: true,
            setup: |s| s.to(WC + w_u(w_axis(4)) * (W_R1 + 3.0)),
            trigger: w_nothing,
            done: |_| true,
        },
        WRow {
            name: "popup_still_pointer_over_plate_step",
            mode: Popup,
            anim: A_KIDS3,
            still: true,
            setup: |s| {
                s.open.set(true);
                s.to(w_sector(2));
                s.to(WC + w_u(w_axis(2)) * (178.0 + 3.0));
            },
            trigger: w_nothing,
            done: |_| true,
        },
        wrow(
            "hud_plate_click_absorbed",
            Hud,
            A_NONE,
            w_nothing,
            |s| s.click(WC + w_u(w_axis(4)) * (W_R1 + 3.0)),
            |s| !s.world_clicked.get() && s.events.borrow().is_empty(),
        ),
        // Дети подгрузились у сектора под неподвижным указателем: горячий
        // пересчитывается (один кадр сверх), плитки открываются, затем покой.
        wrow(
            "popup_kids_load_under_still_pointer",
            Popup,
            A_KIDS3,
            |s| {
                s.kids5.set(0);
                s.open.set(true);
                s.to(w_sector(5));
            },
            |s| {
                s.kids5.set(3);
                let _ = s.frame(vec![]);
            },
            |s| s.kids5.get() == 3,
        ),
        wrow(
            "hud_kids_load_under_still_pointer",
            Hud,
            A_KIDS3,
            |s| {
                s.kids5.set(0);
                s.to(w_sector(5));
            },
            |s| {
                s.kids5.set(3);
                let _ = s.frame(vec![]);
            },
            |s| s.kids5.get() == 3,
        ),
        // Потеря и возврат фокуса окна в режиме «щелчком» (popup остаётся).
        wrow(
            "popup_focus_lost_click_mode",
            Popup,
            A_NONE,
            |s| {
                s.open.set(true);
                s.to(w_sector(4));
            },
            |s| {
                s.rig.set_focused(false);
                let _ = s.frame(vec![]);
                s.rig.set_focused(true);
                let _ = s.frame(vec![]);
            },
            |s| s.open.get(),
        ),
        // Закрыть и тут же открыть заново (команда приложения два кадра подряд).
        wrow(
            "popup_close_reopen_next_frame",
            Popup,
            A_WHEEL_OPEN,
            |s| s.open.set(true),
            |s| {
                s.open.set(false);
                let _ = s.frame(vec![]);
                s.open.set(true);
                let _ = s.frame(vec![]);
            },
            |s| s.open.get(),
        ),
        WRow {
            name: "in_still_pointer_over_centre",
            mode: In,
            anim: A_NONE,
            still: true,
            setup: |s| s.to(WC),
            trigger: w_nothing,
            done: |_| true,
        },
    ]
}

/// Простой после триггеров колеса: `show_popup`, `show_hud`, `show_in`, с
/// анимацией и без. Бюджет строки — длительность самой длинной анимации
/// триггера; жест с зажатой неподвижной кнопкой — тоже простой (кадры — только
/// пока egui получает ввод); после любого триггера `repaint_delay == MAX`.
#[test]
fn idle_after_wheel_triggers() {
    let mut fails = Vec::new();
    for animate in [false, true] {
        for row in wheel_rows() {
            let anim = if animate {
                (row.anim * 60.0).ceil() as usize
            } else {
                0
            };
            let limit = anim + EGUI_SLACK;
            let s = WScene::new(animate, row.mode);
            assert!(s.calm(), "«{}»: сцена не успокоилась", row.name);
            (row.setup)(&s);
            if !s.calm() {
                fails.push(format!("«{}»: подготовка не успокоилась", row.name));
                continue;
            }
            let _ = std::mem::take(&mut *s.events.borrow_mut());
            (row.trigger)(&s);
            let idle_after = (1..=limit).find(|_| s.frame(vec![]).repaint_delay() == Duration::MAX);
            if !(row.done)(&s) {
                fails.push(format!("«{}»: триггер не сработал", row.name));
                continue;
            }
            match idle_after {
                None => fails.push(format!(
                    "«{}» (анимация {animate}): кадры идут дольше {limit}",
                    row.name
                )),
                Some(n) => {
                    if row.still && n != 1 {
                        fails.push(format!("«{}»: кадр без причины ({n})", row.name));
                    }
                    if (0..3).any(|_| s.frame(vec![]).repaint_delay() != Duration::MAX) {
                        fails.push(format!("«{}»: снова кадр", row.name));
                    }
                }
            }
        }
    }
    assert!(fails.is_empty(), "простой нарушен:\n{}", fails.join("\n"));
}
