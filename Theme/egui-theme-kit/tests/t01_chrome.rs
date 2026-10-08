#![cfg(all(feature = "chrome", feature = "packs"))]

use egui_test_rig::{Rig, ev};
use egui_theme_kit::chrome::{TITLE_BAR_HEIGHT, TitleBar, title_bar};

#[test]
fn t01_focused_close_rejects_modified_and_repeated_activation() {
    for key in [egui::Key::Enter, egui::Key::Space] {
        for (modifiers, repeat) in [
            (egui::Modifiers::CTRL, false),
            (egui::Modifiers::SHIFT, false),
            (egui::Modifiers::ALT, false),
            (egui::Modifiers::NONE, true),
        ] {
            let rig = Rig::new([800.0, 600.0]).warmed_up();
            let spec = TitleBar::new("Application");
            let close = egui::Id::new("chrome_close");
            for _ in 0..3 {
                rig.frame(vec![], |ui| {
                    let _ = title_bar(ui, &egui_theme_kit::default_pack().palette, &spec);
                });
            }
            if repeat {
                // Настоящее зажатие на disabled UI: egui вычисляет repeat
                // по keys_down, поэтому одного входного repeat:true мало.
                rig.frame(
                    vec![ev::key_event(key, true, egui::Modifiers::NONE)],
                    |ui| {
                        ui.disable();
                        assert!(
                            !title_bar(ui, &egui_theme_kit::default_pack().palette, &spec)
                                .close_clicked
                        );
                    },
                );
            }
            rig.ctx().memory_mut(|m| m.request_focus(close));
            rig.frame(vec![], |ui| {
                let _ = title_bar(ui, &egui_theme_kit::default_pack().palette, &spec);
            });
            assert!(rig.ctx().memory(|m| m.has_focus(close)));
            let mut closed = false;
            rig.frame(vec![ev::key_event(key, true, modifiers)], |ui| {
                let before = ui.input(|i| i.events.clone());
                assert!(before.iter().any(|event| matches!(event,
                    egui::Event::Key { key: actual, pressed: true, repeat: actual_repeat, modifiers: actual_modifiers, .. }
                    if *actual == key && *actual_repeat == repeat && *actual_modifiers == modifiers)));
                closed = title_bar(ui, &egui_theme_kit::default_pack().palette, &spec).close_clicked;
                assert_eq!(ui.input(|i| i.events.clone()), before, "чужой chord/repeat не потребляется");
            });
            assert!(!closed, "{key:?}, {modifiers:?}, repeat={repeat}");
            assert!(rig.ctx().memory(|m| m.has_focus(close)));
        }
    }
}

#[test]
fn t01_finite_extreme_height_has_bounded_render_geometry() {
    let rig = Rig::new([800.0, 600.0]).warmed_up();
    let mut spec = TitleBar::plain("");
    spec.height = f32::MAX;
    let mut height = 0.0;
    let out = rig.frame(vec![], |ui| {
        let top = ui.cursor().min.y;
        let spacing = ui.spacing().item_spacing.y;
        let _ = title_bar(ui, &egui_theme_kit::default_pack().palette, &spec);
        height = ui.cursor().min.y - top - spacing;
    });
    assert!(
        height.is_finite() && (16.0..=4096.0).contains(&height),
        "height={height}"
    );
    for (_, shape) in out.flat_clipped() {
        let bounds = shape.visual_bounding_rect();
        if bounds.is_positive() {
            assert!(bounds.is_finite() && bounds.height() <= 4096.0);
        }
    }
}

#[test]
fn t01_tiny_title_visible_ink_stays_inside_bar() {
    for width in [4.0, 8.0, 12.0, 20.0, 48.0] {
        let rig = Rig::new([100.0, 100.0]).warmed_up();
        let title = "A long title must not escape its narrow bar";
        let mut bar = egui::Rect::NOTHING;
        let out = rig.frame(vec![], |ui| {
            ui.set_max_width(width);
            bar = egui::Rect::from_min_size(
                ui.cursor().min,
                egui::vec2(ui.available_width(), TITLE_BAR_HEIGHT),
            );
            let _ = title_bar(
                ui,
                &egui_theme_kit::default_pack().palette,
                &TitleBar::new(title),
            );
        });
        for (clip, shape) in out.flat_clipped() {
            if let egui::epaint::Shape::Text(text) = shape {
                if text.galley.job.text == title {
                    let visible = text.visual_bounding_rect().intersect(clip);
                    assert!(
                        !visible.is_positive() || bar.contains_rect(visible),
                        "width={width}, visible={visible:?}, bar={bar:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn t01_close_glyph_uses_configured_danger_palette() {
    let rig = Rig::new([800.0, 600.0]).warmed_up();
    let mut palette = egui_theme_kit::default_pack().palette;
    palette.danger = egui_theme::Rgba8::rgb(13, 197, 109);
    let mut spec = TitleBar::plain("");
    spec.close = true;
    spec.separator = false;
    let out = rig.frame(vec![], |ui| {
        let _ = title_bar(ui, &palette, &spec);
    });
    let colors: Vec<_> = out
        .flat_clipped()
        .into_iter()
        .filter_map(|(_, shape)| {
            if let egui::epaint::Shape::LineSegment { stroke, .. } = shape {
                Some(stroke.color)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(colors.len(), 2, "exactly two Close glyph strokes");
    assert!(
        colors
            .iter()
            .all(|color| *color == palette.danger.to_color32()),
        "colors={colors:?}"
    );
}

#[test]
fn t01_native_blur_does_not_activate_focused_close() {
    for key in [egui::Key::Enter, egui::Key::Space] {
        let rig = Rig::new([800.0, 600.0]).warmed_up();
        let spec = TitleBar::new("Application");
        let close = egui::Id::new("chrome_close");
        for _ in 0..3 {
            rig.frame(vec![], |ui| {
                let _ = title_bar(ui, &egui_theme_kit::default_pack().palette, &spec);
            });
        }
        rig.ctx().memory_mut(|m| m.request_focus(close));
        rig.frame(vec![], |ui| {
            let _ = title_bar(ui, &egui_theme_kit::default_pack().palette, &spec);
        });
        assert!(rig.ctx().memory(|m| m.has_focus(close)));
        rig.set_focused(false);
        let mut closed = false;
        let out = rig.frame(
            vec![ev::key_event(key, true, egui::Modifiers::NONE)],
            |ui| {
                assert!(!ui.input(|i| i.focused));
                closed =
                    title_bar(ui, &egui_theme_kit::default_pack().palette, &spec).close_clicked;
            },
        );
        assert!(!closed, "native blur + {key:?} must not activate Close");
        assert!(rig.ctx().memory(|m| m.has_focus(close)));
        assert!(out.viewport_output.values().all(|v| v.commands.is_empty()));
    }
}

#[test]
fn t01_public_height_mutation_keeps_geometry_finite_and_usable() {
    for height in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0] {
        let rig = Rig::new([800.0, 600.0]).warmed_up();
        let mut spec = TitleBar::plain("");
        spec.height = height;
        let mut used = 0.0;
        let out = rig.frame(vec![], |ui| {
            let top = ui.cursor().min.y;
            let _ = title_bar(ui, &egui_theme_kit::default_pack().palette, &spec);
            used = ui.cursor().min.y - top;
        });
        assert!(
            used.is_finite() && (16.0..=64.0).contains(&used),
            "height={height:?}, used={used:?}"
        );
        for (clip, shape) in out.flat_clipped() {
            assert!(!clip.any_nan());
            let bounds = shape.visual_bounding_rect();
            assert!(!bounds.any_nan(), "height={height:?}: {shape:?}");
        }
    }
}

#[test]
fn t01_height_builder_normalizes_nonfinite_values() {
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(TitleBar::plain("").height(invalid).height, TITLE_BAR_HEIGHT);
    }
    assert_eq!(TitleBar::plain("").height(-1.0).height, 16.0);
    assert_eq!(TitleBar::plain("").height(0.0).height, 16.0);
    assert_eq!(TitleBar::plain("").height(48.0).height, 48.0);
}

#[test]
fn t01_chrome_buttons_have_accessible_roles_and_action_names() {
    for maximized in [false, true] {
        let rig = Rig::new([800.0, 600.0]).with_accesskit();
        let out = rig.frame(vec![], |ui| {
            ui.input_mut(|i| {
                i.raw
                    .viewports
                    .entry(egui::ViewportId::ROOT)
                    .or_default()
                    .maximized = Some(maximized);
            });
            let _ = title_bar(
                ui,
                &egui_theme_kit::default_pack().palette,
                &TitleBar::new("Application"),
            );
        });
        let update = out.accesskit_update().expect("AccessKit активен");
        for label in [
            "Minimize",
            if maximized { "Restore" } else { "Maximize" },
            "Close",
        ] {
            assert!(
                update.nodes.iter().any(|(_, node)| {
                    node.role() == egui::accesskit::Role::Button && node.label() == Some(label)
                }),
                "{label}: доступная роль Button и имя действия"
            );
        }
    }
}

#[test]
fn t01_close_click_remains_reported_without_executing_close() {
    let rig = Rig::new([800.0, 600.0]).with_accesskit();
    let spec = TitleBar::new("Application");
    for _ in 0..3 {
        let _ = rig.frame(vec![], |ui| {
            let _ = title_bar(ui, &egui_theme_kit::default_pack().palette, &spec);
        });
    }
    let mut closed = false;
    let out = rig.frame(
        ev::click(egui::pos2(780.0, 14.0), egui::Modifiers::NONE),
        |ui| {
            closed |= title_bar(ui, &egui_theme_kit::default_pack().palette, &spec).close_clicked;
        },
    );
    assert!(closed, "кнопка по-прежнему сообщает о закрытии");
    assert!(
        !out.viewport_output
            .values()
            .flat_map(|v| &v.commands)
            .any(|c| matches!(c, egui::ViewportCommand::Close)),
        "решение о закрытии остаётся хосту"
    );
}

#[test]
fn t01_accessible_action_names_can_be_localized_without_changing_identity() {
    let rig = Rig::new([800.0, 600.0]).with_accesskit();
    let mut spec = TitleBar::new("Application");
    spec.labels.minimize = "Свернуть".into();
    spec.labels.maximize = "Развернуть".into();
    spec.labels.close = "Закрыть".into();
    let out = rig.frame(vec![], |ui| {
        let _ = title_bar(ui, &egui_theme_kit::default_pack().palette, &spec);
    });
    let update = out.accesskit_update().expect("AccessKit активен");
    for (salt, label) in [
        ("chrome_min", "Свернуть"),
        ("chrome_max", "Развернуть"),
        ("chrome_close", "Закрыть"),
    ] {
        assert!(
            update.nodes.iter().any(|(id, node)| {
                *id == egui::Id::new(salt).accesskit_id()
                    && node.role() == egui::accesskit::Role::Button
                    && node.label() == Some(label)
            }),
            "имя меняется независимо от identity кнопки"
        );
    }
}
