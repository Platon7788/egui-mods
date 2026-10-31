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

/// Заголовок с кнопкой в слоте; возвращает прямоугольник кнопки.
fn slot_bar(ui: &mut Ui, frame: &mut Frame, style: &ChromeStyle, clicked: &mut bool) -> Rect {
    let mut rect = Rect::NOTHING;
    title_bar_with(
        ui,
        frame,
        &TitleBar::new("Slot", style),
        MenuSlot::default(),
        |ui| {
            let r = ui.button("Menu");
            *clicked |= r.clicked();
            rect = r.rect;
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
    // Клик по кнопке слота: кнопка нажата, окно не двигается и не
    // разворачивается двойным кликом.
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
    // Нажатие и движение на кнопке — тоже не перенос окна.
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
    // Правее слота: пустая полоса до кнопок системы.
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
    // Левее слота: на самом названии.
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
    // Двойной клик справа разворачивает окно, как без слота.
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
    // Без слота название занимает всё место до кнопок.
    let long = "Очень длинное название окна, которое должно целиком влезать в полосу";
    let plain = rig.frame(vec![], |ui| {
        title_bar(ui, &mut frame, &TitleBar::new(long, &style));
    });
    let plain_w = plain.find_text(long).map(|h| h.galley.size().x);
    // Со слотом название ограничено долей полосы и усекается.
    let with = rig.frame(vec![], |ui| {
        title_bar_with(
            ui,
            &mut frame,
            &TitleBar::new(long, &style),
            MenuSlot::default(),
            |ui| {
                let _ = ui.button("Menu");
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
fn hostile_slot_config_keeps_geometry_finite() {
    for value in [f32::NAN, f32::INFINITY, -5.0, 0.0, 1e9] {
        let rig = Rig::new([300.0, 100.0]).warmed_up();
        let style = ChromeStyle::default();
        let mut frame = Frame::new(WindowState::default());
        let out = rig.frame(vec![], |ui| {
            title_bar_with(
                ui,
                &mut frame,
                &TitleBar::new("hostile", &style),
                MenuSlot {
                    title_share: value,
                    gap: value,
                },
                |ui| {
                    let _ = ui.button("x");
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
                // Название хочет всё место.
                MenuSlot {
                    title_share: 1.0,
                    gap: 6.0,
                },
                |ui| {
                    rect = ui
                        .allocate_exact_size(vec2(style.height, 10.0), Sense::click())
                        .0
                },
            );
        });
    }
    assert!(
        rect.width() >= style.height - 0.5,
        "слоту осталось не меньше квадрата высоты полосы: {rect:?}"
    );
}
