//! Клавиатурная активация кнопок заголовка и ввод chrome.
use super::*;
use crate::ctl::{Command, WindowState};
use egui_test_rig::{Rig, ev};
use std::time::Duration;

#[test]
fn focused_close_rejects_modified_and_repeated_activation() {
    for key in [egui::Key::Enter, egui::Key::Space] {
        for (modifiers, repeat) in [
            (egui::Modifiers::CTRL, false),
            (egui::Modifiers::SHIFT, false),
            (egui::Modifiers::ALT, false),
            (egui::Modifiers::NONE, true),
        ] {
            let rig = Rig::new([400.0, 300.0]).warmed_up();
            let style = ChromeStyle::default();
            let mut frame = Frame::new(WindowState::default());
            let mut close = Id::NULL;
            let mut draw = |ui: &mut Ui| {
                close = ui.scope_id().with("egui_host_titlebar").with("close");
                title_bar(
                    ui,
                    &mut frame,
                    &TitleBar {
                        title: "focused close",
                        icon: None,
                        style: &style,
                        minimize: MinimizeAction::Minimize,
                        labels: ChromeLabels::default(),
                    },
                );
            };
            for _ in 0..3 {
                rig.frame(vec![], &mut draw);
            }
            if repeat {
                // Начальный press не активирует disabled кнопку, но реально
                // попадает в keys_down; следующий press должен быть repeat.
                rig.frame(
                    vec![ev::key_event(key, true, egui::Modifiers::NONE)],
                    |ui| {
                        ui.disable();
                        draw(ui);
                    },
                );
            }
            assert!(frame.take_commands().is_empty());
            rig.ctx().memory_mut(|m| m.request_focus(close));
            let draw = |ui: &mut Ui, frame: &mut Frame| {
                title_bar(
                    ui,
                    frame,
                    &TitleBar {
                        title: "focused close",
                        icon: None,
                        style: &style,
                        minimize: MinimizeAction::Minimize,
                        labels: ChromeLabels::default(),
                    },
                );
            };
            rig.frame(vec![], |ui| draw(ui, &mut frame));
            assert!(rig.ctx().memory(|m| m.has_focus(close)));
            rig.frame(vec![ev::key_event(key, true, modifiers)], |ui| {
                let before = ui.input(|i| i.events.clone());
                assert!(before.iter().any(|event| matches!(event,
                    egui::Event::Key { key: actual, pressed: true, repeat: actual_repeat, modifiers: actual_modifiers, .. }
                    if *actual == key && *actual_repeat == repeat && *actual_modifiers == modifiers)));
                draw(ui, &mut frame);
                assert_eq!(ui.input(|i| i.events.clone()), before, "чужой chord/repeat не потребляется");
            });
            assert!(
                frame.take_commands().is_empty(),
                "{key:?}, {modifiers:?}, repeat={repeat}"
            );
            assert!(rig.ctx().memory(|m| m.has_focus(close)));
        }
    }
}

#[test]
fn resize_press_origin_survives_later_pointer_move_in_same_frame() {
    let rig = Rig::new([400.0, 300.0]).warmed_up();
    let style = ChromeStyle::default();
    let rect = rig.screen_rect();
    let origin = pos2(2.0, 150.0);
    let mut frame = Frame::new(WindowState::default());
    for _ in 0..3 {
        rig.frame(vec![egui::Event::PointerMoved(origin)], |ui| {
            resize_zones(ui, &mut frame, rect, &style)
        });
    }
    let mut events = ev::press(origin, egui::Modifiers::NONE);
    events.push(egui::Event::PointerMoved(rect.center()));
    rig.frame(events, |ui| resize_zones(ui, &mut frame, rect, &style));
    assert_eq!(
        frame.take_commands(),
        vec![Command::BeginResize(ResizeDir::West)]
    );
}

#[test]
fn hostile_chrome_numbers_do_not_poison_geometry() {
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, f32::MAX] {
        for field in 0..7 {
            let rig = Rig::new([400.0, 300.0]).warmed_up();
            let mut style = ChromeStyle::default();
            match field {
                0 => style.height = value,
                1 => style.button_width = value,
                2 => style.hover_fade = value,
                3 => style.edge = value,
                4 => style.corner = value,
                5 => style.icon_radius = value,
                _ => style.hover_zoom = value,
            }
            let mut frame = Frame::new(WindowState::default());
            let out = rig.frame(vec![], |ui| {
                let response = title_bar(
                    ui,
                    &mut frame,
                    &TitleBar {
                        title: "hostile",
                        icon: None,
                        style: &style,
                        minimize: MinimizeAction::Minimize,
                        labels: ChromeLabels::default(),
                    },
                );
                assert!(response.rect.is_finite());
                resize_zones(ui, &mut frame, rig.screen_rect(), &style);
            });
            for (_, shape) in out.flat_clipped() {
                if !matches!(shape, egui::Shape::Noop) {
                    assert!(
                        shape.visual_bounding_rect().is_finite(),
                        "field={field}, value={value:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn native_blur_cannot_activate_focused_window_close_button() {
    for key in [egui::Key::Enter, egui::Key::Space] {
        let rig = Rig::new([400.0, 300.0]).warmed_up();
        let style = ChromeStyle::default();
        let mut frame = Frame::new(WindowState::default());
        let mut close = Id::NULL;
        for _ in 0..3 {
            rig.frame(vec![], |ui| {
                close = ui.scope_id().with("egui_host_titlebar").with("close");
                title_bar(
                    ui,
                    &mut frame,
                    &TitleBar {
                        title: "focused close",
                        icon: None,
                        style: &style,
                        minimize: MinimizeAction::Minimize,
                        labels: ChromeLabels::default(),
                    },
                );
            });
        }
        rig.ctx().memory_mut(|m| m.request_focus(close));
        rig.frame(vec![], |ui| {
            title_bar(
                ui,
                &mut frame,
                &TitleBar {
                    title: "focused close",
                    icon: None,
                    style: &style,
                    minimize: MinimizeAction::Minimize,
                    labels: ChromeLabels::default(),
                },
            );
        });
        assert!(
            rig.ctx().memory(|m| m.has_focus(close)),
            "actual close focus"
        );
        assert!(frame.take_commands().is_empty());
        rig.set_focused(false);
        rig.frame(
            vec![ev::key_event(key, true, egui::Modifiers::NONE)],
            |ui| {
                title_bar(
                    ui,
                    &mut frame,
                    &TitleBar {
                        title: "focused close",
                        icon: None,
                        style: &style,
                        minimize: MinimizeAction::Minimize,
                        labels: ChromeLabels::default(),
                    },
                );
            },
        );
        assert!(
            frame.take_commands().is_empty(),
            "native blur + {key:?} must not close"
        );
        assert!(
            rig.ctx().memory(|m| m.has_focus(close)),
            "blur retains logical focus"
        );
    }
}

#[test]
fn normalization_preserves_default_colors_zero_and_is_idempotent() {
    let ordinary = ChromeStyle::default();
    assert_eq!(ordinary.normalized(), ordinary);
    let mut zero = ordinary.clone();
    zero.height = 0.0;
    zero.button_width = 0.0;
    zero.hover_fade = 0.0;
    zero.edge = 0.0;
    zero.corner = 0.0;
    zero.icon_radius = 0.0;
    zero.hover_zoom = 0.0;
    zero.bg = Color32::from_rgb(17, 33, 71);
    assert_eq!(zero.normalized(), zero);
    let mut hostile = ordinary;
    hostile.icon_radius = f32::MAX;
    hostile.hover_zoom = f32::INFINITY;
    let normalized = hostile.normalized();
    assert_eq!(normalized.normalized(), normalized);
    assert_eq!(normalized.bg, hostile.bg);
}

#[test]
fn independent_accesskit_close_survives_native_blur() {
    let rig = Rig::new([400.0, 300.0]).warmed_up().with_accesskit();
    let style = ChromeStyle::default();
    let mut frame = Frame::new(WindowState::default());
    let mut close = Id::NULL;
    for _ in 0..3 {
        rig.frame(vec![], |ui| {
            close = ui.scope_id().with("egui_host_titlebar").with("close");
            title_bar(
                ui,
                &mut frame,
                &TitleBar {
                    title: "accessible close",
                    icon: None,
                    style: &style,
                    minimize: MinimizeAction::Minimize,
                    labels: ChromeLabels::default(),
                },
            );
        });
    }
    rig.set_focused(false);
    let action = egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Click,
        target_node: close.accesskit_id(),
        target_tree: egui::accesskit::TreeId::ROOT,
        data: None,
    };
    rig.frame(vec![egui::Event::AccessKitActionRequest(action)], |ui| {
        title_bar(
            ui,
            &mut frame,
            &TitleBar {
                title: "accessible close",
                icon: None,
                style: &style,
                minimize: MinimizeAction::Minimize,
                labels: ChromeLabels::default(),
            },
        );
    });
    assert_eq!(frame.take_commands(), vec![Command::Close]);
}

#[test]
fn tiny_hovered_chrome_finishes_animation_and_keeps_finite_geometry() {
    let rig = Rig::new([20.0, 18.0]).dt(1.0).warmed_up();
    let mut style = ChromeStyle::default();
    style.height = f32::MAX;
    style.button_width = f32::MAX;
    style.icon_radius = f32::MAX;
    style.hover_zoom = f32::MAX;
    style.hover_fade = f32::MAX;
    let mut frame = Frame::new(WindowState::default());
    let mut close = Id::NULL;
    for _ in 0..3 {
        rig.frame(vec![], |ui| {
            close = ui.scope_id().with("egui_host_titlebar").with("close");
            title_bar(
                ui,
                &mut frame,
                &TitleBar {
                    title: "tiny",
                    icon: None,
                    style: &style,
                    minimize: MinimizeAction::Minimize,
                    labels: ChromeLabels::default(),
                },
            );
        });
    }
    let point = rig.ctx().read_response(close).unwrap().rect.center();
    let mut delay = Duration::ZERO;
    for pass in 0..20 {
        let events = if pass == 0 {
            vec![egui::Event::PointerMoved(point)]
        } else {
            vec![]
        };
        let out = rig.frame(events, |ui| {
            let available = ui.available_size().max(Vec2::ZERO);
            let response = title_bar(
                ui,
                &mut frame,
                &TitleBar {
                    title: "tiny",
                    icon: None,
                    style: &style,
                    minimize: MinimizeAction::Minimize,
                    labels: ChromeLabels::default(),
                },
            );
            assert!(response.rect.is_finite());
            assert!(response.rect.width() <= available.x && response.rect.height() <= available.y);
        });
        for (_, shape) in out.flat_clipped() {
            if !matches!(shape, egui::Shape::Noop) {
                assert!(shape.visual_bounding_rect().is_finite());
            }
        }
        delay = out.repaint_delay();
    }
    assert_eq!(
        delay,
        Duration::MAX,
        "bounded fade returns to steady hover idle"
    );
}

/// Заголовок с кнопкой в слоте меню; возвращает прямоугольник кнопки.
fn slot_bar(ui: &mut Ui, frame: &mut Frame, style: &ChromeStyle, clicked: &mut bool) -> Rect {
    let mut rect = Rect::NOTHING;
    title_bar_with(
        ui,
        frame,
        &TitleBar::new("Slot", style),
        TitleLayout::default(),
        |slots| {
            slots.menu(|ui| {
                let r = ui.button("Menu");
                *clicked |= r.clicked();
                rect = r.rect;
            });
        },
    );
    rect
}

#[test]
fn slot_gets_clicks_and_does_not_start_window_drag() {
    let rig = Rig::new([500.0, 200.0]).warmed_up();
    let style = ChromeStyle::default();
    let mut frame = Frame::new(WindowState::default());
    let mut clicked = false;
    let mut rect = Rect::NOTHING;
    for _ in 0..3 {
        rig.frame(vec![], |ui| {
            rect = slot_bar(ui, &mut frame, &style, &mut clicked)
        });
    }
    assert!(rect.is_positive(), "слот получил место: {rect:?}");
    assert!(
        rect.min.x > 8.0 + 20.0,
        "слот правее названия, а не поверх него: {rect:?}"
    );
    rig.frame(ev::click(rect.center(), egui::Modifiers::NONE), |ui| {
        slot_bar(ui, &mut frame, &style, &mut clicked);
    });
    assert!(clicked);
    rig.frame(
        ev::double_click(rect.center(), egui::Modifiers::NONE),
        |ui| {
            slot_bar(ui, &mut frame, &style, &mut clicked);
        },
    );
    assert!(
        frame.take_commands().is_empty(),
        "слот не отдаёт клики окну"
    );
    rig.drag(
        rect.center(),
        rect.center() + vec2(30.0, 0.0),
        3,
        egui::Modifiers::NONE,
        |ui| {
            slot_bar(ui, &mut frame, &style, &mut clicked);
        },
    );
    assert!(
        !frame.take_commands().contains(&Command::BeginDrag),
        "перенос с кнопки слота не начинается"
    );
}

#[test]
fn drag_zones_left_and_right_of_slot_still_move_the_window() {
    let rig = Rig::new([500.0, 200.0]).warmed_up();
    let style = ChromeStyle::default();
    let mut frame = Frame::new(WindowState::default());
    let mut clicked = false;
    let mut rect = Rect::NOTHING;
    for _ in 0..3 {
        rig.frame(vec![], |ui| {
            rect = slot_bar(ui, &mut frame, &style, &mut clicked)
        });
    }
    let y = rect.center().y;
    let right = pos2(rect.right() + 40.0, y);
    rig.drag(
        right,
        right + vec2(20.0, 0.0),
        3,
        egui::Modifiers::NONE,
        |ui| {
            slot_bar(ui, &mut frame, &style, &mut clicked);
        },
    );
    assert_eq!(
        frame.take_commands(),
        vec![Command::BeginDrag],
        "правая зона"
    );
    let left = pos2(rect.left() - 14.0, y);
    rig.drag(
        left,
        left + vec2(20.0, 0.0),
        3,
        egui::Modifiers::NONE,
        |ui| {
            slot_bar(ui, &mut frame, &style, &mut clicked);
        },
    );
    assert_eq!(
        frame.take_commands(),
        vec![Command::BeginDrag],
        "левая зона"
    );
    rig.frame(ev::double_click(right, egui::Modifiers::NONE), |ui| {
        slot_bar(ui, &mut frame, &style, &mut clicked);
    });
    assert_eq!(frame.take_commands(), vec![Command::ToggleMaximize]);
}

#[test]
fn slot_limits_title_to_its_share_of_the_row() {
    let rig = Rig::new([500.0, 200.0]).warmed_up();
    let style = ChromeStyle::default();
    let mut frame = Frame::new(WindowState::default());
    let long = "Очень длинное название окна, которое должно целиком влезать в полосу";
    let plain = rig.frame(vec![], |ui| {
        title_bar(ui, &mut frame, &TitleBar::new(long, &style));
    });
    let plain_w = plain.find_text(long).map(|h| h.galley.size().x);
    let with = rig.frame(vec![], |ui| {
        title_bar_with(
            ui,
            &mut frame,
            &TitleBar::new(long, &style),
            TitleLayout::default(),
            |slots| {
                slots.menu(|ui| {
                    let _ = ui.button("Menu");
                });
            },
        );
    });
    let with_w = with.find_text(long).map(|h| h.galley.size().x);
    assert!(
        with_w.is_some() && plain_w.is_some(),
        "название нарисовано и со слотом, и без"
    );
    assert!(
        with_w.unwrap_or(0.0) < plain_w.unwrap_or(f32::MAX),
        "со слотом название уже: {with_w:?} против {plain_w:?}"
    );
}

#[test]
fn hostile_layout_keeps_geometry_finite() {
    for value in [f32::NAN, f32::INFINITY, -5.0, 0.0, 1e9] {
        let rig = Rig::new([300.0, 100.0]).warmed_up();
        let style = ChromeStyle::default();
        let mut frame = Frame::new(WindowState::default());
        let out = rig.frame(vec![], |ui| {
            title_bar_with(
                ui,
                &mut frame,
                &TitleBar::new("hostile", &style),
                TitleLayout {
                    title_share: value,
                    gap: value,
                    ..TitleLayout::default()
                },
                |slots| {
                    slots.menu(|ui| {
                        let _ = ui.button("x");
                    });
                    slots.trailing(|ui| {
                        let _ = IconButton::new("⚙", "x").show(ui, &style);
                    });
                },
            );
        });
        for (_, shape) in out.flat_clipped() {
            if !matches!(shape, egui::Shape::Noop) {
                assert!(shape.visual_bounding_rect().is_finite(), "value={value:?}");
            }
        }
    }
}

#[test]
fn long_title_never_squeezes_the_slot_to_nothing() {
    let rig = Rig::new([260.0, 100.0]).warmed_up();
    let style = ChromeStyle::default();
    let mut frame = Frame::new(WindowState::default());
    let long = "Очень-очень длинное название окна, которое не помещается";
    let mut rect = Rect::NOTHING;
    for _ in 0..3 {
        rig.frame(vec![], |ui| {
            title_bar_with(
                ui,
                &mut frame,
                &TitleBar::new(long, &style),
                TitleLayout {
                    title_share: 1.0,
                    ..TitleLayout::default()
                },
                |slots| {
                    slots.menu(|ui| {
                        rect = ui
                            .allocate_exact_size(vec2(style.height, 10.0), Sense::click())
                            .0
                    });
                },
            );
        });
    }
    assert!(
        rect.width() >= style.height - 0.5,
        "меню осталось не меньше квадрата высоты полосы: {rect:?}"
    );
}

// ---- Набор кнопок системы и слот справа ----

fn button_id(ui: &Ui, name: &str) -> Id {
    ui.scope_id().with("egui_host_titlebar").with(name)
}

fn layout_frame(
    rig: &Rig,
    frame: &mut Frame,
    style: &ChromeStyle,
    layout: TitleLayout,
    events: Vec<egui::Event>,
) -> (Vec<Id>, Vec<Rect>) {
    let mut ids = vec![];
    let mut rects = vec![];
    rig.frame(events, |ui| {
        ids = ["close", "max", "min"]
            .iter()
            .map(|n| button_id(ui, n))
            .collect();
        title_bar_with(ui, frame, &TitleBar::new("T", style), layout, |slots| {
            slots.trailing(|ui| {
                let a = IconButton::new("A", "Первая").show(ui, style);
                let b = IconButton::new("B", "Вторая").show(ui, style);
                rects = vec![a.rect, b.rect];
            });
        });
    });
    (ids, rects)
}

#[test]
fn disabled_window_buttons_are_not_drawn_and_the_rest_hug_the_edge() {
    let rig = Rig::new([400.0, 100.0]).warmed_up();
    let style = ChromeStyle::default();
    let mut frame = Frame::new(WindowState::default());
    let layout = TitleLayout {
        buttons: WindowButtons::CLOSE_ONLY,
        ..TitleLayout::default()
    };
    for _ in 0..3 {
        layout_frame(&rig, &mut frame, &style, layout, vec![]);
    }
    let (ids, _) = layout_frame(&rig, &mut frame, &style, layout, vec![]);
    let (close, max, min) = (ids[0], ids[1], ids[2]);
    let r = rig.ctx().read_response(close).expect("close нарисована");
    assert!(
        (r.rect.right() - 400.0).abs() < 0.5,
        "«закрыть» у самого края: {:?}",
        r.rect
    );
    assert!(rig.ctx().read_response(max).is_none(), "«развернуть» нет");
    assert!(rig.ctx().read_response(min).is_none(), "«свернуть» нет");
    // Клик по месту, где была «развернуть», не разворачивает.
    let p = pos2(400.0 - style.button_width * 1.5, style.height / 2.0);
    layout_frame(
        &rig,
        &mut frame,
        &style,
        layout,
        ev::click(p, egui::Modifiers::NONE),
    );
    assert!(!frame.take_commands().contains(&Command::ToggleMaximize));
}

#[test]
fn no_system_buttons_at_all_is_valid() {
    let rig = Rig::new([300.0, 100.0]).warmed_up();
    let style = ChromeStyle::default();
    let mut frame = Frame::new(WindowState::default());
    let layout = TitleLayout {
        buttons: WindowButtons::NONE,
        ..TitleLayout::default()
    };
    for _ in 0..3 {
        layout_frame(&rig, &mut frame, &style, layout, vec![]);
    }
    let (_, rects) = layout_frame(&rig, &mut frame, &style, layout, vec![]);
    assert!(
        (rects[0].right() - 300.0).abs() < 0.5,
        "значки у самого края: {rects:?}"
    );
}

#[test]
fn double_click_follows_the_maximize_button_unless_overridden() {
    let style = ChromeStyle::default();
    let run = |buttons: WindowButtons, dc: Option<bool>| {
        let rig = Rig::new([400.0, 100.0]).warmed_up();
        let mut frame = Frame::new(WindowState::default());
        let layout = TitleLayout {
            buttons,
            double_click_maximize: dc,
            ..TitleLayout::default()
        };
        let draw = |ui: &mut Ui, frame: &mut Frame| {
            title_bar_with(ui, frame, &TitleBar::new("T", &style), layout, |_| {});
        };
        for _ in 0..3 {
            rig.frame(vec![], |ui| draw(ui, &mut frame));
        }
        let p = pos2(200.0, style.height / 2.0);
        rig.frame(ev::double_click(p, egui::Modifiers::NONE), |ui| {
            draw(ui, &mut frame)
        });
        frame.take_commands().contains(&Command::ToggleMaximize)
    };
    assert!(run(WindowButtons::ALL, None), "по умолчанию разворачивает");
    assert!(
        !run(WindowButtons::CLOSE_ONLY, None),
        "без кнопки «развернуть» — не разворачивает"
    );
    assert!(run(WindowButtons::CLOSE_ONLY, Some(true)), "явное «да»");
    assert!(!run(WindowButtons::ALL, Some(false)), "явное «нет»");
}

#[test]
fn trailing_icons_stack_right_to_left_and_get_the_clicks() {
    let rig = Rig::new([500.0, 100.0]).warmed_up();
    let style = ChromeStyle::default();
    let mut frame = Frame::new(WindowState::default());
    let layout = TitleLayout::default();
    let mut rects = vec![];
    for _ in 0..3 {
        (_, rects) = layout_frame(&rig, &mut frame, &style, layout, vec![]);
    }
    let (a, b) = (rects[0], rects[1]);
    assert!(
        a.left() > b.left(),
        "первая добавленная — правее: {rects:?}"
    );
    assert!(
        a.right() <= 500.0 - 3.0 * style.button_width + 0.5,
        "значки левее кнопок системы: {a:?}"
    );
    // Двойной клик по значку окно не трогает.
    layout_frame(
        &rig,
        &mut frame,
        &style,
        layout,
        ev::double_click(a.center(), egui::Modifiers::NONE),
    );
    assert!(frame.take_commands().is_empty());
    // Левее значков перенос работает.
    let free = pos2(b.left() - 20.0, a.center().y);
    rig.drag(
        free,
        free + vec2(10.0, 0.0),
        3,
        egui::Modifiers::NONE,
        |ui| {
            title_bar_with(ui, &mut frame, &TitleBar::new("T", &style), layout, |s| {
                s.trailing(|ui| {
                    let _ = IconButton::new("A", "Первая").show(ui, &style);
                    let _ = IconButton::new("B", "Вторая").show(ui, &style);
                });
            });
        },
    );
    assert_eq!(frame.take_commands(), vec![Command::BeginDrag]);
}

#[test]
fn trailing_slot_has_priority_over_the_menu() {
    let rig = Rig::new([300.0, 100.0]).warmed_up();
    let style = ChromeStyle::default();
    let mut frame = Frame::new(WindowState::default());
    let mut menu_right = 0.0;
    let mut icon_left = f32::MAX;
    for _ in 0..3 {
        rig.frame(vec![], |ui| {
            title_bar_with(
                ui,
                &mut frame,
                &TitleBar::new("Заголовок", &style),
                TitleLayout::default(),
                |slots| {
                    slots.menu(|ui| {
                        // Меню, жадное до места: его обрезает клип.
                        ui.allocate_exact_size(vec2(1000.0, 10.0), Sense::hover());
                        menu_right = ui.clip_rect().right();
                    });
                    slots.trailing(|ui| {
                        icon_left = IconButton::new("A", "A").show(ui, &style).rect.left();
                    });
                },
            );
        });
    }
    assert!(
        menu_right <= icon_left,
        "меню не заходит на значки: меню до {menu_right}, значок с {icon_left}"
    );
}

#[test]
fn icon_button_click_hover_and_accessible_name() {
    let rig = Rig::new([400.0, 100.0]).warmed_up().with_accesskit();
    let style = ChromeStyle::default();
    let clicked = std::cell::Cell::new(0);
    let rect_cell = std::cell::Cell::new(Rect::NOTHING);
    let draw = |ui: &mut Ui| {
        let r = IconButton::new("⚙", "Настройки").show(ui, &style);
        rect_cell.set(r.rect);
        if r.clicked() {
            clicked.set(clicked.get() + 1);
        }
    };
    for _ in 0..3 {
        rig.frame(vec![], draw);
    }
    let rect = rect_cell.get();
    rig.frame(ev::click(rect.center(), egui::Modifiers::NONE), draw);
    assert_eq!(clicked.get(), 1);
    // Высота — полоса, ширина — кнопка системы.
    assert!((rect.height() - style.height).abs() < 0.5, "{rect:?}");
    assert!((rect.width() - style.button_width).abs() < 0.5, "{rect:?}");
    let out = rig.frame(vec![], draw);
    let tree = out.accesskit_update().expect("accesskit включён");
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Настройки")),
        "доступное имя «Настройки»"
    );
}

#[test]
fn disabled_icon_button_does_not_click_and_idle_costs_nothing() {
    let rig = Rig::new([400.0, 100.0]).dt(0.1).warmed_up();
    let style = ChromeStyle::default();
    let clicked = std::cell::Cell::new(false);
    let rect_cell = std::cell::Cell::new(Rect::NOTHING);
    let draw = |ui: &mut Ui| {
        let r = IconButton::new("⚙", "x").enabled(false).show(ui, &style);
        rect_cell.set(r.rect);
        if r.clicked() {
            clicked.set(true);
        }
    };
    for _ in 0..3 {
        rig.frame(vec![], draw);
    }
    let rect = rect_cell.get();
    rig.frame(ev::click(rect.center(), egui::Modifiers::NONE), draw);
    assert!(!clicked.get());
    let mut out = rig.frame(vec![], draw);
    for _ in 0..20 {
        out = rig.frame(vec![], draw);
    }
    assert_eq!(out.repaint_delay(), Duration::MAX, "простой — 0 кадров");
}

#[test]
fn icon_glyph_is_never_larger_than_16() {
    let rig = Rig::new([400.0, 100.0]).warmed_up();
    let style = ChromeStyle::default();
    for requested in [18.0, 40.0, 1e9, f32::INFINITY, f32::NAN] {
        let out = rig.frame(vec![], |ui| {
            let font = egui::FontId::proportional(requested);
            let _ = IconButton::new("Q", "q").font(font).show(ui, &style);
        });
        let hit = out.find_text("Q").expect("глиф нарисован");
        let size = hit.galley.job.sections[0].format.font_id.size;
        assert!(
            (1.0..=IconButton::MAX_GLYPH_SIZE).contains(&size),
            "запрошено {requested}, нарисовано {size}"
        );
    }
    // Меньше — как просили.
    let out = rig.frame(vec![], |ui| {
        let _ = IconButton::new("Q", "q")
            .font(egui::FontId::proportional(12.0))
            .show(ui, &style);
    });
    let hit = out.find_text("Q").unwrap();
    assert_eq!(hit.galley.job.sections[0].format.font_id.size, 12.0);
}

#[test]
fn drag_zones_are_not_tab_stops() {
    let rig = Rig::new([500.0, 200.0]).warmed_up();
    let style = ChromeStyle::default();
    let mut frame = Frame::new(WindowState::default());
    let mut clicked = false;
    let mut stops = Vec::new();
    for i in 0..9 {
        let events = if i < 3 {
            vec![]
        } else {
            ev::key(egui::Key::Tab, egui::Modifiers::NONE)
        };
        rig.frame(events, |ui| {
            slot_bar(ui, &mut frame, &style, &mut clicked);
        });
        if i >= 3 {
            stops.extend(rig.ctx().memory(|m| m.focused()));
        }
    }
    stops.sort_by_key(|id| id.value());
    stops.dedup();
    assert_eq!(stops.len(), 4, "меню и три кнопки окна, без зон переноса");
}

#[test]
fn restore_glyph_differs_from_maximize_by_a_visible_bar() {
    let fills = |maximized: bool| {
        let rig = Rig::new([500.0, 200.0]).warmed_up();
        let style = ChromeStyle::default();
        let mut frame = Frame::new(WindowState {
            maximized,
            ..WindowState::default()
        });
        let mut out = None;
        for _ in 0..3 {
            out = Some(rig.frame(vec![], |ui| {
                title_bar(ui, &mut frame, &TitleBar::new("t", &style));
            }));
        }
        // Полоса: закрашенный прямоугольник без контура уже кнопки.
        out.unwrap()
            .rects()
            .into_iter()
            .filter(|r| r.fill.a() > 0 && r.rect.width() < 20.0)
            .map(|r| r.rect)
            .collect::<Vec<_>>()
    };
    assert!(fills(false).is_empty(), "«развернуть» — только контур");
    let bars = fills(true);
    assert_eq!(bars.len(), 1);
    let bar = bars[0];
    assert!(
        bar.height() >= 3.0 - 1e-3,
        "полоса видна при 100 %: {bar:?}"
    );
    assert!(
        bar.height() < bar.width() * 0.7,
        "под полосой есть поле окна"
    );
}
