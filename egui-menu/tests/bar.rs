//! Полоса меню: клики, переполнение, клавиатура, Alt, сочетания, простой.

use std::time::Duration;

use egui::{Event, Id, Key, KeyboardShortcut, Modifiers, Popup, Pos2, Rect};
use egui_menu::{Item, Menu, MenuBar, MenuOutput, Overflow};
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
    // Ctrl+Z и F5 при вводе в поле — поле их, не меню.
    got.push(run(ev::key(Key::Z, Modifiers::CTRL), true));
    got.push(run(ev::key(Key::F5, Modifiers::NONE), true));
    assert_eq!(got, vec![None, None]);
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
