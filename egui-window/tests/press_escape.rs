use egui::{Event, Id, Key, LayerId, Modifiers, Order, Pos2};
use egui_test_rig::{Rig, ev};
use egui_window::{WindowPanel, WindowResponse};

#[derive(Clone, Copy, Debug)]
enum Guard {
    None,
    Consume,
    Editor,
    PlainArea,
    Modal,
    Popup,
    PopupMemory,
}

fn guarded_frame(
    rig: &Rig,
    events: Vec<Event>,
    open: &mut [bool; 2],
    order: [usize; 2],
    guard: Guard,
    text: &mut String,
    consumed: &std::cell::Cell<bool>,
) -> [WindowResponse<()>; 2] {
    let mut responses: [Option<WindowResponse<()>>; 2] = [None, None];
    rig.frame(events, |ui| {
        match guard {
            Guard::PlainArea => {
                egui::Area::new(Id::unique("ordinary-press-area"))
                    .fixed_pos([50., 350.])
                    .show(ui.ctx(), |ui| {
                        ui.set_min_size(egui::vec2(200., 100.));
                    });
            }
            Guard::Popup | Guard::PopupMemory => {
                let trigger = ui.button("popup trigger");
                let popup = egui::Popup::menu(&trigger);
                let popup = if matches!(guard, Guard::PopupMemory) {
                    popup.open_memory(egui::SetOpenCommand::Bool(true))
                } else {
                    popup.open(true)
                };
                popup.show(|ui| {
                    ui.label("popup guard");
                });
            }
            Guard::Modal => {
                egui::Modal::new(Id::unique("press-escape-modal")).show(ui.ctx(), |ui| {
                    ui.label("modal guard");
                });
            }
            _ => {}
        }
        for index in order {
            let (name, x) = if index == 0 {
                ("press-escape-a", 100.)
            } else {
                ("press-escape-b", 420.)
            };
            responses[index] = Some(
                WindowPanel::new(name)
                    .title(name)
                    .open(&mut open[index])
                    .default_pos([x, 100.])
                    .default_size([250., 200.])
                    .close_on_escape(true)
                    .show(ui.ctx(), |ui| {
                        if index == 0 {
                            match guard {
                                Guard::Consume => {
                                    if ui.input_mut(|input| {
                                        input.consume_key(Modifiers::NONE, Key::Escape)
                                    }) {
                                        consumed.set(true);
                                    }
                                }
                                Guard::Editor => {
                                    ui.add(
                                        egui::TextEdit::singleline(text)
                                            .id(Id::unique("press-escape-editor")),
                                    );
                                }
                                _ => {}
                            }
                        }
                        ui.label("body");
                    }),
            );
        }
    });
    responses.map(Option::unwrap)
}

fn frame(
    rig: &Rig,
    events: Vec<Event>,
    open: &mut [bool; 2],
    order: [usize; 2],
) -> [WindowResponse<()>; 2] {
    guarded_frame(
        rig,
        events,
        open,
        order,
        Guard::None,
        &mut String::new(),
        &std::cell::Cell::new(false),
    )
}

// Оракул не использует порядок callback как порядок слоёв: B явно прогрет
// сверху, primary нажимается в открытой области A до Escape этого же кадра.
fn assert_pressed_window_receives_escape(order: [usize; 2]) {
    let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
    let mut open = [true, true];
    for _ in 0..3 {
        frame(&rig, vec![], &mut open, [0, 1]);
    }
    WindowPanel::bring_to_front(rig.ctx(), "press-escape-b");
    frame(&rig, vec![], &mut open, [0, 1]);
    let prior = frame(&rig, vec![], &mut open, [0, 1]);
    assert!(
        !prior[0].is_top && prior[1].is_top,
        "B must be the established top window"
    );
    assert_eq!(open, [true, true]);
    let press = Pos2::new(130., 160.);
    assert!(prior[0].rect.contains(press));
    assert!(!prior[1].rect.contains(press));
    assert_eq!(
        rig.ctx().layer_id_at(press),
        Some(LayerId::new(
            Order::Middle,
            Id::unique(("egui-window", "press-escape-a"))
                .with(("viewport", egui::ViewportId::ROOT))
        )),
        "the exposed body belongs to A, no foreign overlay"
    );
    let mut events = ev::press(press, Modifiers::NONE);
    events.extend(ev::key(Key::Escape, Modifiers::NONE));
    let response = frame(&rig, events, &mut open, order);
    assert_eq!(
        open,
        [false, true],
        "Escape after primary press must close the pressed A, not previously top B; callback order {order:?}"
    );
    assert!(!response[0].still_open && response[1].still_open);
    assert!(response[0].requested_state.was_closed);
    assert!(!response[1].requested_state.was_closed);
}

#[test]
fn pressed_lower_window_receives_same_frame_escape_when_shown_first() {
    assert_pressed_window_receives_escape([0, 1]);
}

#[test]
fn pressed_lower_window_receives_same_frame_escape_when_shown_last() {
    assert_pressed_window_receives_escape([1, 0]);
}

#[test]
fn escape_before_press_keeps_the_previous_top_target() {
    for order in [[0, 1], [1, 0]] {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        let mut open = [true, true];
        for _ in 0..3 {
            frame(&rig, vec![], &mut open, [0, 1]);
        }
        let mut events = ev::key(Key::Escape, Modifiers::NONE);
        events.extend(ev::press(Pos2::new(130., 160.), Modifiers::NONE));
        frame(&rig, events, &mut open, order);
        assert_eq!(
            open,
            [true, false],
            "later press cannot redirect earlier Escape: {order:?}"
        );
    }
}

#[test]
fn unsupported_control_escape_does_not_end_the_prefix_of_later_plain_escape() {
    for order in [[0, 1], [1, 0]] {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        let mut open = [true, true];
        for _ in 0..3 {
            frame(&rig, vec![], &mut open, [0, 1]);
        }
        let mut events = ev::key(Key::Escape, Modifiers::CTRL);
        events.extend(ev::press(Pos2::new(130., 160.), Modifiers::NONE));
        events.extend(ev::key(Key::Escape, Modifiers::NONE));
        frame(&rig, events, &mut open, order);
        assert_eq!(open, [false, true]);
    }
}

#[test]
fn secondary_press_does_not_redirect_escape() {
    for order in [[0, 1], [1, 0]] {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        let mut open = [true, true];
        for _ in 0..3 {
            frame(&rig, vec![], &mut open, [0, 1]);
        }
        let mut events = vec![
            Event::PointerMoved(Pos2::new(130., 160.)),
            ev::pointer_button(
                Pos2::new(130., 160.),
                egui::PointerButton::Secondary,
                true,
                Modifiers::NONE,
            ),
        ];
        events.extend(ev::key(Key::Escape, Modifiers::NONE));
        frame(&rig, events, &mut open, order);
        assert_eq!(open, [true, false]);
    }
}

#[test]
fn hidden_pressed_target_does_not_transfer_escape_to_a_different_window() {
    for order in [[0, 1], [1, 0]] {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        let mut open = [true, true];
        for _ in 0..3 {
            frame(&rig, vec![], &mut open, [0, 1]);
        }
        open[0] = false;
        let mut events = ev::press(Pos2::new(130., 160.), Modifiers::NONE);
        events.extend(ev::key(Key::Escape, Modifiers::NONE));
        frame(&rig, events, &mut open, order);
        assert_eq!(open, [false, true]);
    }
}

#[test]
fn body_consumption_editor_focus_modal_and_ordinary_area_keep_their_escape_contracts() {
    for order in [[0, 1], [1, 0]] {
        for guard in [
            Guard::Consume,
            Guard::Editor,
            Guard::Modal,
            Guard::Popup,
            Guard::PopupMemory,
            Guard::PlainArea,
        ] {
            let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
            let mut open = [true, true];
            let mut text = String::from("draft");
            let consumed = std::cell::Cell::new(false);
            for _ in 0..3 {
                guarded_frame(&rig, vec![], &mut open, [0, 1], guard, &mut text, &consumed);
            }
            if matches!(guard, Guard::Editor) {
                rig.ctx()
                    .memory_mut(|memory| memory.request_focus(Id::unique("press-escape-editor")));
                guarded_frame(&rig, vec![], &mut open, [0, 1], guard, &mut text, &consumed);
                assert!(
                    rig.ctx()
                        .memory(|memory| memory.has_focus(Id::unique("press-escape-editor")))
                );
            }
            if matches!(guard, Guard::Modal) {
                assert!(
                    rig.ctx()
                        .memory(|memory| memory.top_modal_layer())
                        .is_some()
                );
            }
            if matches!(guard, Guard::Popup | Guard::PopupMemory) {
                assert!(rig.ctx().any_popup_open());
            }
            let press = if matches!(guard, Guard::PlainArea) {
                Pos2::new(100., 380.)
            } else {
                Pos2::new(130., 160.)
            };
            if matches!(guard, Guard::PlainArea) {
                assert_eq!(
                    rig.ctx().layer_id_at(press),
                    Some(LayerId::new(
                        Order::Middle,
                        Id::unique("ordinary-press-area")
                    ))
                );
            }
            let mut events = ev::press(press, Modifiers::NONE);
            events.extend(ev::key(Key::Escape, Modifiers::NONE));
            guarded_frame(&rig, events, &mut open, order, guard, &mut text, &consumed);
            if matches!(guard, Guard::PlainArea) {
                assert_eq!(open, [true, false]);
            } else {
                assert_eq!(
                    open,
                    [true, true],
                    "guard {guard:?}, callback order {order:?}"
                );
            }
            if matches!(guard, Guard::Consume) {
                assert!(consumed.get());
            }
            if matches!(guard, Guard::PopupMemory) {
                assert!(
                    !egui::Popup::is_any_open(rig.ctx()),
                    "popup really handled Escape before listing callbacks"
                );
            }
            assert_eq!(text, "draft");
        }
    }
}

#[test]
fn own_close_does_not_transfer_the_same_escape_to_another_window() {
    for order in [[0, 1], [1, 0]] {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        let mut open = [true, true];
        for _ in 0..3 {
            frame(&rig, vec![], &mut open, [0, 1]);
        }
        let close = rig
            .ctx()
            .read_response(
                Id::unique(("egui-window", "press-escape-a"))
                    .with(("viewport", egui::ViewportId::ROOT))
                    .with("close"),
            )
            .unwrap()
            .rect
            .center();
        let mut events = ev::click(close, Modifiers::NONE);
        events.extend(ev::key(Key::Escape, Modifiers::NONE));
        frame(&rig, events, &mut open, order);
        assert_eq!(open, [false, true]);
    }
}

#[test]
fn most_recent_primary_press_before_escape_selects_the_target() {
    for order in [[0, 1], [1, 0]] {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        let mut open = [true, true];
        for _ in 0..3 {
            frame(&rig, vec![], &mut open, [0, 1]);
        }
        let mut events = ev::click(Pos2::new(130., 160.), Modifiers::NONE);
        events.extend(ev::press(Pos2::new(450., 160.), Modifiers::NONE));
        events.extend(ev::key(Key::Escape, Modifiers::NONE));
        frame(&rig, events, &mut open, order);
        assert_eq!(open, [true, false]);
    }
}

#[test]
fn escape_closes_the_actual_overflow_menu_before_its_window() {
    let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
    let mut open = true;
    let mut response = None;
    let mut draw = |events| {
        rig.frame(events, |ui| {
            response = Some(
                WindowPanel::new("overflow-escape-guard")
                    .open(&mut open)
                    .maximizable(true)
                    .close_on_escape(true)
                    .default_pos([100., 100.])
                    .default_size([50., 200.])
                    .min_size([1., 50.])
                    .show(ui.ctx(), |_| {}),
            );
        });
        response.take().unwrap()
    };
    for _ in 0..3 {
        draw(vec![]);
    }
    let trigger = Id::unique(("egui-window", "overflow-escape-guard"))
        .with(("viewport", egui::ViewportId::ROOT))
        .with("overflow");
    rig.ctx().memory_mut(|memory| memory.request_focus(trigger));
    draw(vec![]);
    draw(ev::key(Key::Enter, Modifiers::NONE));
    assert!(
        egui::Popup::is_any_open(rig.ctx()),
        "actual own menu opened by keyboard"
    );
    let menu_close = draw(ev::key(Key::Escape, Modifiers::NONE));
    assert!(
        !egui::Popup::is_any_open(rig.ctx()),
        "first Escape closed its menu"
    );
    assert!(menu_close.still_open && !menu_close.requested_state.was_closed);
    let window_close = draw(ev::key(Key::Escape, Modifiers::NONE));
    assert!(!window_close.still_open && window_close.requested_state.was_closed);
}
