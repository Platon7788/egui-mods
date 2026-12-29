//! Полоса меню: клики, переполнение, клавиатура, Alt, сочетания, простой.

use std::time::Duration;

use egui::accesskit::{Role, Toggled};
use egui::{Color32, Event, Id, Key, KeyboardShortcut, Modifiers, Popup, Pos2, Rect, RichText};
use egui_menu::{Badge, Item, Menu, MenuBar, MenuOutput, Overflow};
use egui_mods_core::overlay::OverlaySkin;
use egui_test_rig::{Rig, ev};

/// Полоса для тестов клавиатуры: касание Alt включено явно (по умолчанию выкл.).
fn bar() -> MenuBar {
    MenuBar::new("t").alt_activation(true)
}

#[derive(Clone, Debug, PartialEq)]
enum Act {
    Copy,
    New,
    Open,
    Nested,
    Exit,
    Undo,
    Hidden,
}

fn menus() -> Vec<Menu<Act>> {
    vec![
        Menu::new("File")
            .item(
                Item::new("New", Act::New).shortcut(KeyboardShortcut::new(Modifiers::CTRL, Key::N)),
            )
            .item(
                Item::new("Open", Act::Open)
                    .shortcut(KeyboardShortcut::new(Modifiers::CTRL, Key::O)),
            )
            .separator()
            .submenu(Menu::new("Recent").item(Item::new("Nested", Act::Nested)))
            .item(Item::new("Exit", Act::Exit)),
        Menu::new("Edit")
            .item(Item::new("Undo", Act::Undo))
            .item(
                Item::new("Copy", Act::Copy)
                    .shortcut(KeyboardShortcut::new(Modifiers::COMMAND, Key::C)),
            )
            .item(
                Item::new("Disabled", Act::Hidden)
                    .enabled(false)
                    .shortcut(KeyboardShortcut::new(Modifiers::CTRL, Key::H)),
            ),
        Menu::new("View").item(Item::new("Zoom", Act::Hidden)),
    ]
}

struct Stand {
    rig: Rig,
    menus: Vec<Menu<Act>>,
    last: MenuOutput<Act>,
}

impl Stand {
    fn new(width: f32) -> Self {
        // Без синхронизации модификаторов: она шлёт `ModifiersChanged` каждый
        // кадр, а это ввод — egui просит перерисовку.
        let rig = Rig::new([width, 300.0]).warmed_up();
        let mut s = Self {
            rig,
            menus: menus(),
            last: MenuOutput {
                action: None,
                used_width: 0.0,
                overflow: Overflow::None,
                active: false,
            },
        };
        s.frame(vec![]);
        s.frame(vec![]);
        s
    }

    fn frame(&mut self, events: Vec<Event>) -> egui_test_rig::FrameOutput {
        let menus = &self.menus;
        let last = &mut self.last;
        self.rig.frame(events, |ui| {
            *last = bar().show(ui, menus);
            // Посторонний виджет, который может держать фокус.
            ui.interact(
                Rect::from_min_size(Pos2::new(0.0, 100.0), egui::vec2(50.0, 20.0)),
                Id::unique("other"),
                egui::Sense::click(),
            );
        })
    }

    /// Несколько кадров подряд: egui отдаёт фокус и открытие с запозданием.
    fn settle(&mut self, events: Vec<Event>) -> egui_test_rig::FrameOutput {
        let mut out = self.frame(events);
        for _ in 0..3 {
            out = self.frame(vec![]);
        }
        out
    }

    fn center_of(&mut self, text: &str) -> Pos2 {
        let out = self.frame(vec![]);
        let hit = out.find_text(text).unwrap_or_else(|| panic!("нет {text}"));
        Rect::from_min_size(hit.pos, hit.galley.size()).center()
    }

    fn click(&mut self, text: &str) {
        let p = self.center_of(text);
        self.settle(ev::click(p, Modifiers::NONE));
    }

    fn focused(&self) -> Option<Id> {
        self.rig.ctx().memory(|m| m.focused())
    }

    fn open(&self) -> bool {
        Popup::is_any_open(self.rig.ctx())
    }

    /// Касание Alt так, как его отдаёт настоящий бэкенд (egui-winit 0.37):
    /// `ModifiersChanged` и физическая клавиша `AltLeft`.
    fn tap_alt(&mut self) {
        self.settle(vec![
            Event::ModifiersChanged(Modifiers::ALT),
            ev::key_event(Key::AltLeft, true, Modifiers::ALT),
        ]);
        self.settle(vec![
            ev::key_event(Key::AltLeft, false, Modifiers::ALT),
            Event::ModifiersChanged(Modifiers::NONE),
        ]);
    }

    fn key(&mut self, key: Key) -> egui_test_rig::FrameOutput {
        self.settle(ev::key(key, Modifiers::NONE))
    }
}

#[test]
fn click_opens_menu_and_item_returns_action() {
    let mut s = Stand::new(400.0);
    s.click("File");
    assert!(s.open());
    let p = s.center_of("Open");
    let mut got = None;
    let events = ev::click(p, Modifiers::NONE);
    let menus = menus();
    s.rig.frame(events, |ui| {
        got = bar().show(ui, &menus).action.or(got.take());
    });
    for _ in 0..3 {
        s.rig.frame(vec![], |ui| {
            got = bar().show(ui, &menus).action.or(got.take());
        });
    }
    assert_eq!(got, Some(Act::Open));
    assert!(!s.open(), "выбор пункта закрывает меню");
}

#[test]
fn submenu_item_is_reachable() {
    let mut s = Stand::new(400.0);
    s.click("File");
    let p = s.center_of("Recent");
    s.settle(ev::click(p, Modifiers::NONE));
    let out = s.frame(vec![]);
    assert!(out.has_text("Nested"), "подменю раскрылось");
}

#[test]
fn shortcut_fires_with_closed_menu_and_only_once() {
    let mut s = Stand::new(400.0);
    s.frame(ev::key(Key::N, Modifiers::CTRL));
    assert_eq!(s.last.action, Some(Act::New));
    s.frame(vec![]);
    assert_eq!(s.last.action, None);
}

#[test]
fn disabled_item_shortcut_does_not_fire() {
    let mut s = Stand::new(400.0);
    s.frame(ev::key(Key::H, Modifiers::CTRL));
    assert_eq!(s.last.action, None);
}

#[test]
fn shortcut_works_for_item_hidden_in_overflow() {
    // 60 px: ни одно меню не влезло, всё в гамбургере.
    let mut s = Stand::new(30.0);
    assert_eq!(s.last.overflow, Overflow::Hamburger);
    s.frame(ev::key(Key::O, Modifiers::CTRL));
    assert_eq!(s.last.action, Some(Act::Open));
}

#[test]
fn overflow_dots_and_hamburger() {
    let wide = Stand::new(400.0);
    assert_eq!(wide.last.overflow, Overflow::None);
    // Узко: влезает часть.
    let mut mid = Stand::new(70.0);
    assert_eq!(mid.last.overflow, Overflow::Dots, "{}", mid.last.used_width);
    assert!(mid.last.used_width <= 70.0 + 0.01);
    // Спрятанное меню доступно через «…»: открываем его кликом по правому краю.
    let y = 14.0;
    let x = mid.last.used_width - 8.0;
    mid.settle(ev::click(Pos2::new(x, y), Modifiers::NONE));
    assert!(mid.open(), "кнопка «…» открывает список");
    let tiny = Stand::new(20.0);
    assert_eq!(tiny.last.overflow, Overflow::Hamburger);
}

#[test]
fn alt_tap_focuses_bar_and_second_tap_leaves() {
    let mut s = Stand::new(400.0);
    assert_eq!(s.focused(), None);
    s.tap_alt();
    assert!(s.focused().is_some(), "фокус на первом меню");
    assert!(s.last.active);
    s.tap_alt();
    assert_eq!(s.focused(), None, "повторное касание снимает фокус");
    assert!(!s.last.active);
}

#[test]
fn alt_chord_does_not_activate() {
    let mut s = Stand::new(400.0);
    let alt = Modifiers {
        alt: true,
        ..Modifiers::NONE
    };
    s.settle(vec![
        Event::ModifiersChanged(alt),
        ev::key_event(Key::AltLeft, true, alt),
    ]);
    s.settle(ev::key(Key::F, alt));
    s.settle(vec![
        ev::key_event(Key::AltLeft, false, alt),
        Event::ModifiersChanged(Modifiers::NONE),
    ]);
    assert_eq!(s.focused(), None);
}

#[test]
fn alt_with_shift_layout_switch_does_not_activate() {
    let mut s = Stand::new(400.0);
    let alt_shift = Modifiers {
        alt: true,
        shift: true,
        ..Modifiers::NONE
    };
    s.settle(vec![
        Event::ModifiersChanged(Modifiers::ALT),
        ev::key_event(Key::AltLeft, true, Modifiers::ALT),
    ]);
    s.settle(vec![
        Event::ModifiersChanged(alt_shift),
        ev::key_event(Key::ShiftLeft, true, alt_shift),
    ]);
    s.settle(vec![
        ev::key_event(Key::ShiftLeft, false, alt_shift),
        ev::key_event(Key::AltLeft, false, alt_shift),
        Event::ModifiersChanged(Modifiers::NONE),
    ]);
    assert_eq!(s.focused(), None);
}

#[test]
fn alt_activation_is_off_by_default() {
    let rig = Rig::new([400.0, 300.0]).warmed_up();
    let m = menus();
    let frame = |ev: Vec<Event>| {
        rig.frame(ev, |ui| {
            MenuBar::new("t").show(ui, &m);
        });
    };
    frame(vec![]);
    frame(vec![Event::ModifiersChanged(Modifiers::ALT)]);
    frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    frame(vec![]);
    assert_eq!(rig.ctx().memory(|m| m.focused()), None);
}

#[test]
fn left_right_switch_between_menus_and_wrap() {
    let mut s = Stand::new(400.0);
    s.tap_alt();
    s.key(Key::Enter);
    assert!(s.open(), "Enter открывает меню");
    assert!(s.frame(vec![]).has_text("Exit"), "открыто File");
    s.key(Key::ArrowRight);
    assert!(s.frame(vec![]).has_text("Undo"), "Right — Edit");
    s.key(Key::ArrowRight);
    assert!(s.frame(vec![]).has_text("Zoom"), "Right — View");
    s.key(Key::ArrowRight);
    assert!(
        s.frame(vec![]).has_text("Exit"),
        "по кругу вернулись к File"
    );
    s.key(Key::ArrowLeft);
    assert!(
        s.frame(vec![]).has_text("Zoom"),
        "Left от File — к последнему"
    );
    s.key(Key::ArrowLeft);
    assert!(s.frame(vec![]).has_text("Undo"), "Left — Edit");
    assert!(s.open());
}

#[test]
fn right_from_item_inside_open_menu_switches_menu() {
    let mut s = Stand::new(400.0);
    s.click("File");
    s.key(Key::ArrowDown); // в первый пункт
    let item = s.focused().unwrap();
    s.key(Key::ArrowRight);
    assert_ne!(s.focused(), Some(item));
    let out = s.frame(vec![]);
    assert!(out.has_text("Undo"), "открылось Edit");
}

#[test]
fn esc_closes_menu_then_returns_focus_to_previous_widget() {
    let mut s = Stand::new(400.0);
    // Фокус был на постороннем виджете.
    let other = Id::unique("other");
    s.rig.ctx().memory_mut(|m| m.request_focus(other));
    s.settle(vec![]);
    s.tap_alt();
    let top = s.focused().unwrap();
    assert_ne!(top, other);
    s.key(Key::Enter);
    assert!(s.open());
    s.key(Key::Escape);
    assert!(!s.open(), "Esc закрыл меню");
    assert_eq!(s.focused(), Some(top), "фокус на кнопке меню");
    s.key(Key::Escape);
    assert_eq!(s.focused(), Some(other), "второй Esc вернул прежний фокус");
}

#[test]
fn mouse_hover_switches_open_menu_only_when_pointer_moves() {
    let mut s = Stand::new(400.0);
    s.click("File");
    let edit = s.center_of("Edit");
    s.settle(vec![Event::PointerMoved(edit)]);
    let out = s.frame(vec![]);
    assert!(out.has_text("Undo"), "наведение на Edit открыло его");
}

#[test]
fn idle_bar_asks_for_no_repaint() {
    let mut s = Stand::new(400.0);
    // Дать закончиться плавной смене цвета.
    for _ in 0..30 {
        s.rig.frame_dt(0.1, vec![], |ui| {
            s.last = bar().show(ui, &s.menus);
        });
    }
    let out = s.rig.frame_dt(0.1, vec![], |ui| {
        s.last = bar().show(ui, &s.menus);
    });
    assert_eq!(out.repaint_delay(), Duration::MAX);
    // И с закрытым после использования меню.
    s.click("File");
    s.key(Key::Escape);
    s.click("Edit");
    s.key(Key::Escape);
    for _ in 0..30 {
        s.rig.frame_dt(0.1, vec![], |ui| {
            s.last = bar().show(ui, &s.menus);
        });
    }
    let out = s.rig.frame_dt(0.1, vec![], |ui| {
        s.last = bar().show(ui, &s.menus);
    });
    assert_eq!(out.repaint_delay(), Duration::MAX);
}

// ---- Находки ревью ----

#[test]
fn leaving_the_bar_by_focus_ends_keyboard_mode() {
    let mut s = Stand::new(400.0);
    s.tap_alt();
    assert!(s.last.active);
    // Пользователь кликнул/перешёл в постороннее поле.
    let other = Id::unique("other");
    s.rig.ctx().memory_mut(|m| m.request_focus(other));
    s.settle(vec![]);
    assert!(!s.last.active, "режим клавиатуры закончился");
    assert_eq!(s.focused(), Some(other), "фокус пользователя не тронут");
    // Следующее касание Alt снова активирует, а не «выключает».
    s.tap_alt();
    assert!(s.last.active);
    assert_ne!(s.focused(), Some(other));
}

#[test]
fn alt_tab_focus_loss_does_not_activate() {
    let mut s = Stand::new(400.0);
    s.settle(vec![
        Event::ModifiersChanged(Modifiers::ALT),
        ev::key_event(Key::AltLeft, true, Modifiers::ALT),
    ]);
    s.settle(vec![
        Event::WindowFocused(false),
        Event::ModifiersChanged(Modifiers::NONE),
    ]);
    assert_eq!(s.focused(), None);
    assert!(!s.last.active);
}

#[test]
fn alt_with_wheel_does_not_activate() {
    let mut s = Stand::new(400.0);
    s.settle(vec![
        Event::ModifiersChanged(Modifiers::ALT),
        ev::key_event(Key::AltLeft, true, Modifiers::ALT),
    ]);
    s.settle(vec![ev::wheel(egui::vec2(0.0, 20.0), Modifiers::ALT)]);
    s.settle(vec![
        ev::key_event(Key::AltLeft, false, Modifiers::ALT),
        Event::ModifiersChanged(Modifiers::NONE),
    ]);
    assert!(!s.last.active);
}

#[test]
fn alt_press_and_release_in_one_frame_still_activates() {
    let mut s = Stand::new(400.0);
    s.settle(vec![
        Event::ModifiersChanged(Modifiers::ALT),
        ev::key_event(Key::AltLeft, true, Modifiers::ALT),
        ev::key_event(Key::AltLeft, false, Modifiers::ALT),
        Event::ModifiersChanged(Modifiers::NONE),
    ]);
    assert!(s.last.active, "тяжёлый кадр не теряет касание");
}

#[test]
fn alt_tap_while_ctrl_is_held_does_not_activate() {
    let mut s = Stand::new(400.0);
    s.settle(vec![Event::ModifiersChanged(Modifiers::CTRL)]);
    let ctrl_alt = Modifiers {
        ctrl: true,
        alt: true,
        ..Modifiers::NONE
    };
    s.settle(vec![
        Event::ModifiersChanged(ctrl_alt),
        ev::key_event(Key::AltLeft, true, ctrl_alt),
    ]);
    s.settle(vec![
        ev::key_event(Key::AltLeft, false, ctrl_alt),
        Event::ModifiersChanged(Modifiers::CTRL),
    ]);
    assert!(!s.last.active);
}

#[test]
fn f10_needs_a_clean_non_repeated_press() {
    let mut s = Stand::new(400.0);
    s.settle(ev::key(Key::F10, Modifiers::SHIFT));
    assert!(!s.last.active, "Shift+F10 — контекстное меню, не полоса");
    // Чистое нажатие активирует; удержание (автоповтор после нажатия) не
    // «выключает» и не переключает снова.
    s.settle(vec![ev::key_event(Key::F10, true, Modifiers::NONE)]);
    assert!(s.last.active);
    s.settle(vec![Event::Key {
        key: Key::F10,
        physical_key: None,
        pressed: true,
        repeat: true,
        modifiers: Modifiers::NONE,
    }]);
    assert!(s.last.active, "автоповтор не выключает полосу");
}

#[test]
fn down_on_bar_button_opens_menu_and_enters_first_item() {
    let mut s = Stand::new(400.0);
    s.tap_alt();
    assert!(!s.open());
    let top = s.focused().unwrap();
    s.key(Key::ArrowDown);
    assert!(s.open(), "Down открыл меню");
    let item = s.focused().unwrap();
    assert_ne!(item, top, "фокус сразу в первом пункте, как в меню Windows");
    s.key(Key::ArrowRight);
    let out = s.frame(vec![]);
    assert!(out.has_text("Undo"), "Right из пункта — на соседнее меню");
}

#[test]
fn copy_paste_events_trigger_clipboard_shortcuts() {
    // egui-winit превращает Ctrl+C в Event::Copy и Key не шлёт.
    let mut s = Stand::new(400.0);
    s.frame(vec![Event::Copy]);
    assert_eq!(s.last.action, Some(Act::Copy));
}

#[test]
fn shortcuts_do_not_steal_keys_from_a_focused_text_edit() {
    let menus = vec![
        Menu::new("Edit")
            .item(
                Item::new("Undo", Act::Undo)
                    .shortcut(KeyboardShortcut::new(Modifiers::CTRL, Key::Z)),
            )
            .item(
                Item::new("Refresh", Act::Open)
                    .shortcut(KeyboardShortcut::new(Modifiers::NONE, Key::F5)),
            )
            .item(
                Item::new("Save", Act::New)
                    .shortcut(KeyboardShortcut::new(Modifiers::CTRL, Key::S)),
            ),
    ];
    let rig = Rig::new([400.0, 200.0]).warmed_up();
    let mut text = String::new();
    let mut got = vec![];
    let mut run = |events: Vec<Event>, focus_text: bool| {
        let mut r = None;
        rig.frame(events, |ui| {
            let te = ui.text_edit_singleline(&mut text);
            if focus_text {
                te.request_focus();
            }
            r = bar().show(ui, &menus).action;
        });
        r
    };
    run(vec![], true);
    run(vec![], true);
    // Ctrl+Z при вводе в поле — его, не меню.
    got.push(run(ev::key(Key::Z, Modifiers::CTRL), true));
    assert_eq!(got, vec![None]);
    // F5 текста не вводит — меню работает и при вводе.
    let refresh = run(ev::key(Key::F5, Modifiers::NONE), true);
    assert_eq!(refresh, Some(Act::Open));
    // Ctrl+S поле не использует — меню работает и при вводе.
    assert_eq!(run(ev::key(Key::S, Modifiers::CTRL), true), Some(Act::New));
}

#[test]
fn save_does_not_shadow_save_as() {
    let menus = vec![
        Menu::new("File")
            .item(
                Item::new("Save", Act::New)
                    .shortcut(KeyboardShortcut::new(Modifiers::COMMAND, Key::S)),
            )
            .item(
                Item::new("Save as", Act::Open).shortcut(KeyboardShortcut::new(
                    Modifiers::COMMAND | Modifiers::SHIFT,
                    Key::S,
                )),
            ),
    ];
    let rig = Rig::new([400.0, 200.0]).warmed_up();
    let run = |events: Vec<Event>| {
        let mut r = None;
        rig.frame(events, |ui| r = bar().show(ui, &menus).action);
        r
    };
    run(vec![]);
    assert_eq!(
        run(ev::key(Key::S, Modifiers::COMMAND | Modifiers::SHIFT)),
        Some(Act::Open)
    );
    assert_eq!(run(ev::key(Key::S, Modifiers::COMMAND)), Some(Act::New));
}

#[test]
fn hovering_a_disabled_menu_keeps_the_open_one() {
    let mut s = Stand::new(400.0);
    s.menus[1].enabled = false; // Edit
    s.click("File");
    assert!(s.open());
    let edit = s.center_of("Edit");
    s.settle(vec![Event::PointerMoved(edit)]);
    assert!(s.open(), "File остаётся открытым");
    let out = s.frame(vec![]);
    assert!(out.has_text("Exit"), "содержимое File на месте");
    assert!(!out.has_text("Undo"));
}

#[test]
fn open_menu_stays_the_same_when_a_menu_is_inserted_before_it() {
    let mut s = Stand::new(500.0);
    s.click("Edit");
    assert!(s.frame(vec![]).has_text("Undo"));
    s.menus.insert(
        0,
        Menu::new("Extra").item(Item::new("Extra item", Act::Hidden)),
    );
    let out = s.settle(vec![]);
    assert!(out.has_text("Undo"), "Edit остался открытым");
    assert!(!out.has_text("Extra item"));
}

/// Стенд со своими меню и полосой.
struct Scene {
    rig: Rig,
    bar: MenuBar,
    menus: Vec<Menu<Act>>,
    action: Option<Act>,
}

impl Scene {
    fn new(width: f32, bar: MenuBar, menus: Vec<Menu<Act>>) -> Self {
        let rig = Rig::new([width, 300.0])
            .instant_animations()
            .warmed_up()
            .with_accesskit();
        let mut s = Self {
            rig,
            bar,
            menus,
            action: None,
        };
        s.settle(vec![]);
        s
    }

    fn frame(&mut self, events: Vec<Event>) -> egui_test_rig::FrameOutput {
        let (bar, menus, action) = (&self.bar, &self.menus, &mut self.action);
        self.rig.frame(events, |ui| {
            *action = bar.show(ui, menus).action;
        })
    }

    /// Кадр с событиями и три пустых; действие — первое из полученных.
    fn settle(&mut self, events: Vec<Event>) -> egui_test_rig::FrameOutput {
        let mut out = self.frame(events);
        let mut got = self.action.take();
        for _ in 0..3 {
            out = self.frame(vec![]);
            got = got.or(self.action.take());
        }
        self.action = got;
        out
    }

    fn center_of(&mut self, text: &str) -> Pos2 {
        let hit = self.frame(vec![]).find_text(text);
        let hit = hit.unwrap_or_else(|| panic!("нет {text}"));
        Rect::from_min_size(hit.pos, hit.galley.size()).center()
    }

    fn click(&mut self, text: &str) -> egui_test_rig::FrameOutput {
        let p = self.center_of(text);
        self.settle(ev::click(p, Modifiers::NONE))
    }

    fn focused(&self) -> Option<Id> {
        self.rig.ctx().memory(|m| m.focused())
    }

    /// Доступное имя узла в фокусе.
    fn focused_label(&mut self) -> String {
        let out = self.frame(vec![]);
        let update = out.accesskit_update().expect("дерево AccessKit");
        let node = update.nodes.iter().find(|(id, _)| *id == update.focus);
        node.and_then(|(_, n)| n.label().map(str::to_owned))
            .unwrap_or_default()
    }
}

fn left_of(out: &egui_test_rig::FrameOutput, text: &str) -> f32 {
    let hit = out.find_text(text).unwrap_or_else(|| panic!("нет {text}"));
    hit.pos.x
}

/// Цвет, которым нарисован текст: свой цвет секции или цвет, заданный
/// рисованию галереи.
fn color_of(out: &egui_test_rig::FrameOutput, text: &str) -> Color32 {
    out.flat()
        .into_iter()
        .find_map(|s| match s {
            egui::Shape::Text(t) if t.galley.text() == text => {
                let own = t.galley.job.sections[0].format.color;
                Some(if own == Color32::PLACEHOLDER {
                    t.fallback_color
                } else {
                    own
                })
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("нет {text}"))
}

#[test]
fn checked_and_radio_items_report_their_state_and_return_actions() {
    let menus = vec![
        Menu::new("View")
            .item(Item::new("Log", Act::Open).checked(true))
            .item(Item::new("Graph", Act::New).checked(false))
            .item(Item::new("Dark", Act::Copy).radio(true))
            .item(Item::new("Light", Act::Undo).radio(false))
            .item(Item::new("Plain", Act::Exit))
            .submenu(Menu::new("More").item(Item::new("Nested", Act::Nested))),
    ];
    let mut s = Scene::new(400.0, MenuBar::new("t"), menus);
    let out = s.click("View");
    let update = out.accesskit_update().expect("дерево AccessKit");
    let node = |label: &str| {
        let found = update.nodes.iter().find(|(_, n)| n.label() == Some(label));
        let n = &found.unwrap_or_else(|| panic!("нет узла {label}")).1;
        (n.role(), n.toggled())
    };
    assert_eq!(node("Log"), (Role::MenuItemCheckBox, Some(Toggled::True)));
    assert_eq!(
        node("Graph"),
        (Role::MenuItemCheckBox, Some(Toggled::False))
    );
    assert_eq!(node("Dark"), (Role::MenuItemRadio, Some(Toggled::True)));
    assert_eq!(node("Light"), (Role::MenuItemRadio, Some(Toggled::False)));
    assert_eq!(node("Plain").1, None);
    // Подписи всех строк, и подменю тоже, на одной оси.
    let x = left_of(&out, "Log");
    for text in ["Graph", "Dark", "Light", "Plain", "More"] {
        assert_eq!(left_of(&out, text), x, "{text}");
    }
    // Галочка — незамкнутая ломаная, только у включённого флажка.
    let checks = out.paths().into_iter().filter(|p| !p.closed);
    assert_eq!(checks.count(), 1);
    s.click("Graph");
    assert_eq!(s.action, Some(Act::New));
}

#[test]
fn plain_menu_keeps_its_layout_without_leading_columns() {
    let plain = |item: Item<Act>| vec![Menu::new("View").item(item)];
    let mut a = Scene::new(400.0, MenuBar::new("t"), plain(Item::new("Log", Act::Open)));
    let without = left_of(&a.click("View"), "Log");
    let mut b = Scene::new(
        400.0,
        MenuBar::new("t"),
        plain(Item::new("Log", Act::Open).checked(false)),
    );
    let with = left_of(&b.click("View"), "Log");
    // Кнопка пункта — от левого края меню, подпись — на отступе кнопки.
    assert!(without < 20.0, "{without}");
    assert!(with > without + 8.0, "{with} и {without}");
}

#[test]
fn icon_is_painted_left_of_the_label_and_stays_out_of_the_accessible_name() {
    let menus = vec![
        Menu::new("File")
            .item(Item::new("Save", Act::Open).icon("S*"))
            .item(Item::new("Red", Act::New).icon(RichText::new("R*").color(Color32::RED)))
            .item(Item::new("Off", Act::Exit).icon("O*").enabled(false)),
    ];
    let mut s = Scene::new(400.0, MenuBar::new("t"), menus);
    let out = s.click("File");
    assert!(left_of(&out, "S*") < left_of(&out, "Save"));
    assert_eq!(color_of(&out, "R*"), Color32::RED, "свой цвет сохранён");
    assert_eq!(color_of(&out, "S*"), color_of(&out, "Save"));
    assert_eq!(color_of(&out, "O*"), color_of(&out, "Off"));
    let update = out.accesskit_update().expect("дерево AccessKit");
    assert!(update.nodes.iter().any(|(_, n)| n.label() == Some("Save")));
}

#[test]
fn badge_shows_the_count_in_its_tone_before_the_shortcut() {
    let ctrl_d = KeyboardShortcut::new(Modifiers::COMMAND, Key::D);
    let menus = vec![
        Menu::new("View")
            .item(
                Item::new("Diagnostics", Act::Open)
                    .badge(Badge::count(12).warning())
                    .shortcut(ctrl_d),
            )
            .item(Item::new("Errors", Act::New).badge(Badge::count(100).critical()))
            .item(Item::new("Notes", Act::Copy).badge(7)),
    ];
    let mut s = Scene::new(400.0, MenuBar::new("t"), menus);
    let out = s.click("View");
    let v = s.rig.ctx().global_style().visuals.clone();
    assert_eq!(color_of(&out, "12"), v.warn_fg_color);
    assert_eq!(color_of(&out, "99+"), v.error_fg_color);
    assert_eq!(color_of(&out, "7"), v.weak_text_color());
    let badge = out.find_text("12").unwrap();
    let gap = left_of(&out, "Ctrl+D") - (badge.pos.x + badge.galley.size().x);
    assert!((0.0..12.0).contains(&gap), "счётчик у сочетания: {gap}");
}

#[test]
fn hint_appears_on_hover_of_enabled_and_disabled_items() {
    let skin = OverlaySkin {
        fg: Color32::from_rgb(1, 200, 3),
        ..OverlaySkin::dark()
    };
    let menus = vec![
        Menu::new("View")
            .item(Item::new("Log", Act::Open).hint("Shows the log"))
            .item(
                Item::new("Graph", Act::New)
                    .enabled(false)
                    .hint("No function here"),
            ),
    ];
    let mut s = Scene::new(400.0, MenuBar::new("t").skin(&skin), menus);
    s.click("View");
    for (item, hint) in [("Log", "Shows the log"), ("Graph", "No function here")] {
        let p = s.center_of(item);
        s.frame(vec![Event::PointerMoved(p)]);
        assert!(!s.frame(vec![]).has_text(hint), "до задержки подсказки нет");
        s.rig.set_dt(1.0);
        let out = s.settle(vec![]);
        s.rig.set_dt(1.0 / 60.0);
        assert!(out.has_text(hint), "{item}");
        assert_eq!(color_of(&out, hint), skin.fg, "подсказка в скине полосы");
    }
}

#[test]
fn shortcut_label_can_be_custom_and_shown_without_triggering() {
    let f3 = KeyboardShortcut::new(Modifiers::NONE, Key::F3);
    let menus = vec![
        Menu::new("View")
            .item(
                Item::new("Graph", Act::Open)
                    .shortcut(f3)
                    .shortcut_active(false),
            )
            .item(
                Item::new("Console", Act::New)
                    .shortcut(KeyboardShortcut::new(Modifiers::COMMAND, Key::Backtick))
                    .shortcut_text("Ctrl+Ё"),
            )
            .item(
                Item::new("Settings", Act::Copy)
                    .shortcut(KeyboardShortcut::new(Modifiers::COMMAND, Key::Comma)),
            ),
    ];
    let mut s = Scene::new(400.0, MenuBar::new("t"), menus);
    let mut left = false;
    let (bar, menus) = (&s.bar, &s.menus);
    s.rig.frame(ev::key(Key::F3, Modifiers::NONE), |ui| {
        assert_eq!(bar.show(ui, menus).action, None, "клавиша не срабатывает");
        left = ui.input(|i| i.key_pressed(Key::F3));
    });
    assert!(left, "и остаётся виджету в фокусе");
    s.settle(ev::key(Key::Backtick, Modifiers::COMMAND));
    assert_eq!(
        s.action,
        Some(Act::New),
        "своя подпись клавишу не отключает"
    );
    let out = s.click("View");
    for text in ["F3", "Ctrl+Ё", "Ctrl+,"] {
        assert!(out.has_text(text), "{text}: {:?}", out.texts());
    }
    assert!(!out.has_text("Ctrl+Comma"));
}

#[test]
fn skin_paints_dropdowns_and_submenus() {
    let skin = OverlaySkin {
        bg: Color32::from_rgb(11, 22, 33),
        border: Color32::from_rgb(44, 55, 66),
        ..OverlaySkin::dark()
    };
    // Рамка панели: фон и обводка скина (у пунктов обводки нет).
    let panels = |out: &egui_test_rig::FrameOutput| {
        let rects = out.rects_with_fill(skin.bg).into_iter();
        rects.filter(|r| r.stroke.color == skin.border).count()
    };
    let mut s = Scene::new(400.0, MenuBar::new("t").skin(&skin), menus());
    assert_eq!(panels(&s.click("File")), 1);
    let out = s.click("Recent");
    assert!(out.has_text("Nested"));
    assert_eq!(panels(&out), 2, "меню и подменю");
    // Без `skin` — прежний вид.
    let mut plain = Scene::new(400.0, MenuBar::new("t"), menus());
    let fill = plain.rig.ctx().global_style().visuals.window_fill;
    let out = plain.click("File");
    assert!(out.rects_with_fill(skin.bg).is_empty());
    assert!(!out.rects_with_fill(fill).is_empty());
}

#[test]
fn keyboard_entry_reaches_submenus_at_the_edges() {
    let menus = vec![
        Menu::new("File")
            .submenu(Menu::new("Off").enabled(false))
            .submenu(Menu::new("Recent").item(Item::new("Nested", Act::Nested)))
            .item(Item::new("Open", Act::Open))
            .submenu(Menu::new("Export").item(Item::new("Copy", Act::Copy))),
    ];
    for (key, expected) in [(Key::ArrowDown, "Recent"), (Key::ArrowUp, "Export")] {
        let mut s = Scene::new(400.0, MenuBar::new("t").alt_activation(true), menus.clone());
        s.settle(ev::key(Key::F10, Modifiers::NONE));
        s.settle(ev::key(key, Modifiers::NONE));
        assert!(s.focused_label().starts_with(expected), "{key:?}");
    }
}

#[test]
fn keyboard_entry_works_in_the_overflow_menu() {
    let mut all = menus();
    all[0].enabled = false;
    // Ни одно меню не влезло: в гамбургере только подменю.
    let mut s = Scene::new(30.0, MenuBar::new("t").alt_activation(true), all);
    s.settle(ev::key(Key::F10, Modifiers::NONE));
    let top = s.focused();
    assert!(top.is_some());
    s.settle(ev::key(Key::ArrowDown, Modifiers::NONE));
    assert_ne!(s.focused(), top);
    assert!(
        s.focused_label().starts_with("Edit"),
        "первое включённое, а не «File»"
    );
}

#[test]
fn shortcut_wins_over_a_click_in_the_same_frame() {
    let mut s = Scene::new(400.0, MenuBar::new("t"), menus());
    s.click("File");
    let p = s.center_of("Exit");
    s.settle(ev::press(p, Modifiers::NONE));
    let mut events = ev::key(Key::N, Modifiers::CTRL);
    events.extend(ev::release(p, Modifiers::NONE));
    s.settle(events);
    assert_eq!(s.action, Some(Act::New));
}

/// Меню выше окна: нижний пункт доступен колесом и с клавиатуры.
#[test]
fn tall_menu_scrolls_to_the_last_item() {
    let tall = || {
        let mut m = Menu::new("Files");
        for i in 0..60 {
            m = m.item(Item::new(format!("file {i}"), Act::Hidden));
        }
        vec![m.item(Item::new("the last", Act::Exit))]
    };
    let mut s = Stand::new(400.0);
    s.menus = tall();
    s.click("Files");
    let screen = s.rig.screen_rect();
    let visible = |out: &egui_test_rig::FrameOutput| {
        out.find_text("the last")
            .is_some_and(|h| screen.contains_rect(Rect::from_min_size(h.pos, h.galley.size())))
    };
    assert!(!visible(&s.frame(vec![])));
    let over = s.center_of("file 3");
    s.settle(vec![
        Event::PointerMoved(over),
        ev::wheel(egui::vec2(0.0, -5000.0), Modifiers::NONE),
    ]);
    for _ in 0..30 {
        s.frame(vec![]);
    }
    assert!(visible(&s.frame(vec![])), "колесо докрутило до конца");
    let at = s.center_of("the last");
    s.frame(ev::click(at, Modifiers::NONE));
    assert_eq!(s.last.action, Some(Act::Exit));

    // С клавиатуры: фокус сам прокручивает меню к пункту.
    let mut s = Stand::new(400.0);
    s.menus = tall();
    s.settle(vec![]);
    s.tap_alt();
    s.key(Key::ArrowDown);
    let mut steps = 0;
    while !visible(&s.frame(vec![])) && steps < 80 {
        let before = s.focused();
        s.key(Key::ArrowDown);
        assert_ne!(s.focused(), before, "стрелка застряла на шаге {steps}");
        steps += 1;
    }
    assert!(steps < 80, "стрелки не дошли до конца");
}

/// Вставка пункта и подменю выше открытого подменю его не закрывает.
#[test]
fn open_submenu_survives_an_insertion_above_it() {
    let mut s = Stand::new(500.0);
    s.click("File");
    s.click("Recent");
    // Указатель — в подменю: иначе он окажется над другим пунктом, и egui закроет
    // подменю по наведению.
    let inside = s.center_of("Nested");
    s.settle(vec![Event::PointerMoved(inside)]);
    assert!(s.frame(vec![]).has_text("Nested"));
    s.menus[0].entries.splice(
        0..0,
        [
            egui_menu::Entry::Item(Item::new("Inserted", Act::Hidden)),
            egui_menu::Entry::Submenu(Menu::new("More").item(Item::new("Alien", Act::Hidden))),
        ],
    );
    let out = s.settle(vec![]);
    assert!(out.has_text("Inserted"));
    assert!(out.has_text("Nested"), "подменю осталось открытым");
    assert!(!out.has_text("Alien"));
}

/// Стрелки в обычном меню не двигают прокрутку приложения: цель прокрутки в
/// egui общая на весь кадр.
#[test]
fn arrows_in_a_short_menu_leave_the_app_scroll_alone() {
    let rig = Rig::new([400.0, 300.0]).instant_animations().warmed_up();
    let items = |m: Menu<Act>| {
        (0..5).fold(m, |m, i| {
            m.item(Item::new(format!("item {i}"), Act::Hidden))
        })
    };
    let menus = vec![items(Menu::new("File"))];
    let bar = MenuBar::new("short");
    let mut want = Some(700.0);
    let mut frame = |events: Vec<Event>| {
        let mut offset = 0.0;
        let out = rig.frame(events, |ui| {
            // Меню — внутри области (её конец забирает цель после пунктов) и
            // свисает ниже неё.
            let mut area = egui::ScrollArea::vertical().max_height(80.0);
            if let Some(y) = want.take() {
                area = area.vertical_scroll_offset(y);
            }
            offset = area
                .show(ui, |ui| {
                    ui.add_space(750.0);
                    bar.show(ui, &menus);
                    ui.add_space(2000.0);
                })
                .state
                .unclamped_offset()
                .y;
        });
        (offset, out)
    };
    for _ in 0..3 {
        frame(vec![]);
    }
    let (before, out) = frame(vec![]);
    let hit = out.find_text("File").expect("полоса видна");
    let at = Rect::from_min_size(hit.pos, hit.galley.size()).center();
    frame(ev::click(at, Modifiers::NONE));
    for _ in 0..3 {
        frame(vec![]);
    }
    for _ in 0..4 {
        frame(ev::key(Key::ArrowDown, Modifiers::NONE));
        let (after, out) = frame(vec![]);
        assert!(out.has_text("item 4"), "меню открыто");
        assert_eq!(after, before);
    }
    for _ in 0..30 {
        assert_eq!(frame(vec![]).0, before);
    }
}
