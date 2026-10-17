use egui::{Event, FontFamily, FontId, Id, Key, Modifiers, PointerButton, Pos2, Rect};
use egui_test_rig::{Rig, ev};
use egui_window::{WindowPanel, WindowResponse};

/// Свернуть / развернуть окно снаружи: свёрнутость живёт только в `WindowState`.
fn set_collapsed(ctx: &egui::Context, salt: &str, on: bool) {
    let mut s = WindowPanel::state(ctx, salt).unwrap_or_default();
    s.collapsed = on;
    WindowPanel::set_state(ctx, salt, s);
}

fn frame(rig: &Rig, events: Vec<Event>, movable: bool) -> WindowResponse<Rect> {
    let mut response = None;
    rig.frame(events, |ui| {
        response = Some(
            WindowPanel::new("contract")
                .default_pos([100., 100.])
                .default_size([300., 200.])
                .snap(0.)
                .draggable(movable)
                .show(ui.ctx(), |ui| ui.max_rect()),
        );
    });
    response.unwrap()
}

#[test]
fn every_resize_handle_finishes_at_primary_release_before_later_hover() {
    let cases = [
        ([100., 100.], [-40., -30.]),
        ([250., 100.], [0., -30.]),
        ([400., 100.], [40., -30.]),
        ([100., 200.], [-40., 0.]),
        ([400., 200.], [40., 0.]),
        ([100., 300.], [-40., 30.]),
        ([250., 300.], [0., 30.]),
        ([400., 300.], [40., 30.]),
    ];
    for (start, delta) in cases {
        let rig = Rig::new([1000., 800.]).dt(1.).warmed_up();
        for _ in 0..3 {
            frame(&rig, vec![], true);
        }
        let start = Pos2::from(start);
        let delta = egui::Vec2::from(delta);
        frame(&rig, ev::press(start, Modifiers::NONE), true);
        let active = frame(&rig, vec![Event::PointerMoved(start + delta * 0.5)], true);
        assert!(active.resized, "{start:?}");
        let end = start + delta;
        let result = frame(
            &rig,
            vec![
                ev::pointer_button(end, PointerButton::Primary, false, Modifiers::NONE),
                Event::PointerMoved(Pos2::new(750., 650.)),
            ],
            true,
        );
        assert!(result.resize_finished, "{start:?}");
        assert!(!result.resized && !result.resize_cancelled);
        let expected = Rect::from_min_max(
            Pos2::new(
                if start.x == 100. {
                    100. + delta.x
                } else {
                    100.
                },
                if start.y == 100. {
                    100. + delta.y
                } else {
                    100.
                },
            ),
            Pos2::new(
                if start.x == 400. {
                    400. + delta.x
                } else {
                    400.
                },
                if start.y == 300. {
                    300. + delta.y
                } else {
                    300.
                },
            ),
        );
        assert_eq!(result.rect, expected);
        assert_eq!(result.requested_state.pos, Some(expected.min));
        assert_eq!(result.requested_state.size, Some(expected.size()));
        let content = result.inner.unwrap();
        assert_eq!(
            content,
            Rect::from_min_max(
                expected.min + egui::vec2(10., 34.),
                expected.max - egui::vec2(10., 8.)
            )
        );
        let idle = frame(&rig, vec![], true);
        assert!(!idle.resize_finished && !idle.resize_cancelled && !idle.resized);
    }
}

#[test]
fn focus_loss_cancels_once_and_keeps_latest_requested_geometry() {
    let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
    for _ in 0..3 {
        frame(&rig, vec![], true);
    }
    frame(
        &rig,
        ev::press(Pos2::new(400., 200.), Modifiers::NONE),
        true,
    );
    let active = frame(&rig, vec![Event::PointerMoved(Pos2::new(450., 200.))], true);
    assert!(active.resized);
    let mut input = rig.input_at(None, vec![]);
    input.focused = false;
    let mut result = None;
    rig.run(input, |ctx| {
        result = Some(WindowPanel::new("contract").show(ctx.ctx(), |_| {}))
    });
    let result = result.unwrap();
    assert!(result.resize_cancelled);
    assert!(!result.resize_finished && !result.resized);
    assert_eq!(result.requested_state.size.unwrap().x, 350.);
    let idle = frame(&rig, vec![], true);
    assert!(!idle.resize_cancelled && !idle.resize_finished);
}

#[test]
fn title_extra_preserves_actual_editor_focus_cursor_and_undo() {
    let rig = Rig::new([800., 600.]).dt(0.1).warmed_up();
    let mut text = String::from("seed");
    let mut editor_id = Id::NULL;
    let mut editor_rect = Rect::NOTHING;
    let mut draw = |events, extra| {
        rig.frame(events, |ui| {
            let mut panel = WindowPanel::new("editor")
                .default_pos([100., 100.])
                .default_size([300., 200.]);
            if extra {
                panel = panel.title_bar_extra(|ui| {
                    ui.label("extra");
                });
            }
            panel.show(ui.ctx(), |ui| {
                let response = ui.add(egui::TextEdit::singleline(&mut text));
                editor_id = response.id;
                editor_rect = response.rect;
            });
        });
        (editor_id, editor_rect, text.clone())
    };
    let (id, rect, _) = draw(vec![], false);
    draw(vec![], false);
    draw(ev::click(rect.center(), Modifiers::NONE), false);
    let mut typing = ev::key(Key::End, Modifiers::NONE);
    typing.push(Event::Text("A".into()));
    draw(typing, false);
    let before = egui::TextEdit::load_state(rig.ctx(), id)
        .unwrap()
        .cursor
        .char_range();
    let (same, _, _) = draw(vec![], true);
    assert_eq!(same, id);
    assert!(rig.ctx().memory(|m| m.has_focus(id)));
    assert_eq!(
        egui::TextEdit::load_state(rig.ctx(), id)
            .unwrap()
            .cursor
            .char_range(),
        before
    );
    let (_, _, typed) = draw(vec![Event::Text("B".into())], false);
    assert_eq!(typed, "seedAB");
    let command = Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    };
    let (_, _, undone) = draw(ev::key(Key::Z, command), true);
    assert_ne!(undone, typed);
    assert!("seedAB".starts_with(&undone));
    assert!(rig.ctx().memory(|m| m.has_focus(id)));
}

#[test]
fn title_extra_and_collapse_preserve_actual_scroll_offset() {
    let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
    let seed_scroll = std::cell::Cell::new(true);
    let draw = |events, extra| {
        let mut offset = None;
        rig.frame(events, |ui| {
            let mut panel = WindowPanel::new("scroll-contract")
                .default_pos([100., 100.])
                .default_size([300., 200.]);
            if extra {
                panel = panel.title_bar_extra(|ui| {
                    ui.label("extra");
                });
            }
            panel.show(ui.ctx(), |ui| {
                let mut area = egui::ScrollArea::vertical().id_salt("list");
                if seed_scroll.get() {
                    area = area.vertical_scroll_offset(400.);
                }
                let result = area.show(ui, |ui| {
                    for n in 0..100 {
                        ui.label(format!("row {n}"));
                    }
                });
                offset = Some(result.state.clamped_offset().y);
            });
        });
        offset
    };
    for _ in 0..3 {
        draw(vec![], false);
    }
    seed_scroll.set(false);
    let offset = draw(vec![], false).unwrap();
    assert!(offset > 100., "actual scroll offset {offset}");
    assert_eq!(draw(vec![], true), Some(offset));
    set_collapsed(rig.ctx(), "scroll-contract", true);
    assert_eq!(draw(vec![], false), None);
    set_collapsed(rig.ctx(), "scroll-contract", false);
    assert_eq!(draw(vec![], true), Some(offset));
}

#[test]
fn hostile_icon_fonts_are_finite_bounded_and_keep_the_registered_family() {
    for size in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -1.,
        0.,
        f32::MAX,
        16.,
    ] {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        let mut result = None;
        let show = |ui: &mut egui::Ui| {
            result = Some(
                WindowPanel::new("font-contract")
                    .title("title")
                    .icon("x")
                    .icon_font(FontId::new(size, FontFamily::Monospace))
                    .show(ui.ctx(), |_| {}),
            );
        };
        rig.frame(vec![], show);
        let out = rig.frame(vec![], |ui| {
            WindowPanel::new("font-contract")
                .title("title")
                .icon("x")
                .icon_font(FontId::new(size, FontFamily::Monospace))
                .show(ui.ctx(), |_| {});
        });
        assert!(result.unwrap().rect.is_finite());
        let hits = out.text_hits();
        let icon = hits
            .iter()
            .find(|hit| hit.text == "x")
            .expect("icon really painted");
        for section in &icon.galley.job.sections {
            assert_eq!(section.format.font_id.family, FontFamily::Monospace);
            assert!((1. ..=128.).contains(&section.format.font_id.size));
        }
        assert!(icon.galley.rect.is_finite());
    }
}

#[test]
fn viewport_qualified_snapshots_and_forget_do_not_touch_other_viewports() {
    let rig = Rig::new([1000., 800.]).dt(1.).warmed_up();
    let secondary = egui::ViewportId::from_hash_of("secondary");
    let run = |viewport, initialize, forget| {
        let mut input = rig.input_at(None, vec![]);
        input.viewport_id = viewport;
        input.viewports.entry(viewport).or_default();
        let mut snapshot = None;
        rig.run(input, |ui| {
            if initialize {
                WindowPanel::set_state(
                    ui.ctx(),
                    "shared",
                    egui_window::WindowState {
                        pos: Some(Pos2::new(
                            if viewport == egui::ViewportId::ROOT {
                                100.
                            } else {
                                350.
                            },
                            100.,
                        )),
                        size: Some(egui::vec2(300., 200.)),
                        ..Default::default()
                    },
                );
            }
            if forget {
                assert!(WindowPanel::forget(ui.ctx(), "shared").is_some());
                assert!(WindowPanel::state(ui.ctx(), "shared").is_none());
            } else {
                snapshot = Some(
                    WindowPanel::new("shared")
                        .show(ui.ctx(), |_| {})
                        .requested_state,
                );
            }
        });
        snapshot
    };
    let root = run(egui::ViewportId::ROOT, true, false).unwrap();
    let other = run(secondary, true, false).unwrap();
    assert_ne!(root.pos, other.pos);
    assert_eq!(run(egui::ViewportId::ROOT, false, false), Some(root));
    run(secondary, false, true);
    assert_eq!(run(egui::ViewportId::ROOT, false, false), Some(root));
}

#[test]
fn optional_body_frame_normalizes_hostile_padding_and_never_inverts_content() {
    use egui_window::WindowTheme;
    for extent in [40., 80., 300.] {
        for bad in [f32::NAN, f32::INFINITY, -1., f32::MAX] {
            let rig = Rig::new([extent, extent]).dt(1.).warmed_up();
            let theme = WindowTheme {
                body_frame_inset: bad,
                body_frame_padding: bad,
                body_frame_stroke: Some(egui::Stroke::new(bad, egui::Color32::RED)),
                body_frame_fill: Some(egui::Color32::DARK_BLUE),
                ..WindowTheme::DEFAULT
            };
            for _ in 0..3 {
                let mut result = None;
                let out = rig.frame(vec![], |ui| {
                    result = Some(
                        WindowPanel::new("body-frame")
                            .theme(&theme)
                            .body_frame(true)
                            .default_pos([0., 0.])
                            .default_size([extent, extent])
                            .min_size([1., 1.])
                            .body_margin(egui::Margin::same(127))
                            .show(ui.ctx(), |ui| ui.max_rect()),
                    );
                });
                let result = result.unwrap();
                assert!(result.rect.is_finite());
                if let Some(content) = result.inner {
                    assert!(content.is_finite());
                    assert!(
                        content.width() >= 0. && content.height() >= 0.,
                        "{extent} {bad} {content:?}"
                    );
                }
                for hit in out.text_hits() {
                    assert!(hit.pos.x.is_finite() && hit.pos.y.is_finite());
                }
            }
        }
    }
}

#[test]
fn inner_body_frame_clips_oversized_content_inside_padding() {
    let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
    let marker = egui::Color32::from_rgb(1, 231, 79);
    let mut content_rect = Rect::NOTHING;
    let draw = |ui: &mut egui::Ui, content_rect: &mut Rect| {
        WindowPanel::new("clipped-frame")
            .default_pos([100., 100.])
            .default_size([300., 200.])
            .body_frame(true)
            .show(ui.ctx(), |ui| {
                *content_rect = ui.max_rect();
                ui.painter().rect_filled(
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(800., 600.)),
                    0.,
                    marker,
                );
            });
    };
    rig.frame(vec![], |ui| draw(ui, &mut content_rect));
    let out = rig.frame(vec![], |ui| draw(ui, &mut content_rect));
    let clip = out
        .flat_clipped()
        .into_iter()
        .find_map(|(clip, shape)| {
            if let egui::Shape::Rect(rect) = shape
                && rect.fill == marker
            {
                Some(clip)
            } else {
                None
            }
        })
        .expect("oversized content is painted");
    assert!(
        content_rect.contains_rect(clip),
        "content {content_rect:?}, clip {clip:?}"
    );
}

#[test]
fn small_header_overflow_actions_update_geometry_before_content() {
    let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
    let mut open = true;
    let mut response = None;
    let mut draw = |events| {
        let out = rig.frame(events, |ui| {
            response = Some(
                WindowPanel::new("overflow-contract")
                    .open(&mut open)
                    .maximizable(true)
                    .default_pos([100., 100.])
                    .default_size([50., 200.])
                    .min_size([1., 50.])
                    .show(ui.ctx(), |ui| ui.max_rect()),
            );
        });
        (out, response.take().unwrap())
    };
    for _ in 0..3 {
        draw(vec![]);
    }
    let id = Id::unique(("egui-window", "overflow-contract"))
        .with(("viewport", egui::ViewportId::ROOT))
        .with("overflow");
    let trigger = rig
        .ctx()
        .read_response(id)
        .expect("overflow control")
        .rect
        .center();
    draw(ev::click(trigger, Modifiers::NONE));
    let (out, _) = draw(vec![]);
    let target = out
        .text_hits()
        .into_iter()
        .find(|hit| hit.text == "Во весь экран")
        .expect("accessible maximize action");
    let (_, result) = draw(ev::click(
        target.pos + target.galley.rect.center().to_vec2(),
        Modifiers::NONE,
    ));
    assert!(result.maximized);
    assert!(result.rect.width() > 700.);
    let body = result.inner.unwrap();
    assert_eq!(body.left(), result.rect.left() + 10.);
    assert_eq!(body.right(), result.rect.right() - 10.);
}

#[test]
fn disabling_drag_cancels_once_without_success_finish() {
    let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
    for _ in 0..3 {
        frame(&rig, vec![], true);
    }
    frame(
        &rig,
        ev::press(Pos2::new(150., 110.), Modifiers::NONE),
        true,
    );
    let active = frame(&rig, vec![Event::PointerMoved(Pos2::new(200., 110.))], true);
    assert!(active.dragged);
    let cancelled = frame(&rig, vec![], false);
    assert!(cancelled.drag_cancelled && !cancelled.drag_finished && !cancelled.dragged);
    assert_eq!(cancelled.requested_state.pos, active.requested_state.pos);
    let released = frame(
        &rig,
        ev::release(Pos2::new(230., 110.), Modifiers::NONE),
        false,
    );
    assert!(!released.drag_cancelled && !released.drag_finished);
}

#[cfg(feature = "serde")]
#[test]
fn extended_theme_and_labels_accept_old_snapshots_and_roundtrip() {
    let old: egui_window::WindowTheme = serde_json::from_str("{}").unwrap();
    assert_eq!(old, egui_window::WindowTheme::DEFAULT);
    let labels: egui_window::WindowLabels = serde_json::from_str("{}").unwrap();
    assert_eq!(labels, egui_window::WindowLabels::DEFAULT);
    let theme = egui_window::WindowTheme {
        body_frame_fill: Some(egui::Color32::DARK_GREEN),
        body_frame_stroke: Some(egui::Stroke::new(2., egui::Color32::RED)),
        body_frame_inset: 4.,
        body_frame_padding: 10.,
        ..old
    };
    assert_eq!(
        serde_json::from_str::<egui_window::WindowTheme>(&serde_json::to_string(&theme).unwrap())
            .unwrap(),
        theme
    );
}

#[test]
fn small_header_overflow_menu_is_keyboard_accessible() {
    let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
    let mut open = true;
    let mut draw = |events| {
        rig.frame(events, |ui| {
            WindowPanel::new("keyboard-overflow")
                .open(&mut open)
                .maximizable(true)
                .default_pos([100., 100.])
                .default_size([50., 200.])
                .min_size([1., 50.])
                .show(ui.ctx(), |_| {});
        })
    };
    for _ in 0..3 {
        draw(vec![]);
    }
    let trigger = Id::unique(("egui-window", "keyboard-overflow"))
        .with(("viewport", egui::ViewportId::ROOT))
        .with("overflow");
    rig.ctx().memory_mut(|m| m.request_focus(trigger));
    draw(vec![]);
    assert!(rig.ctx().memory(|m| m.has_focus(trigger)));
    draw(ev::key(Key::Enter, Modifiers::NONE));
    let out = draw(vec![]);
    assert!(out.has_text("Закрыть") && out.has_text("Во весь экран") && out.has_text("Свернуть"));
}

#[test]
fn auto_height_body_frame_clips_paint_to_the_measured_frame() {
    for scroll in [false, true] {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        let marker = egui::Color32::from_rgb(1, 231, 79);
        let fill = egui::Color32::from_rgb(20, 21, 22);
        let theme = egui_window::WindowTheme {
            body_frame_fill: Some(fill),
            ..Default::default()
        };
        let draw = |ui: &mut egui::Ui| {
            WindowPanel::new("auto-frame-clip")
                .theme(&theme)
                .default_pos([100., 100.])
                .body_frame(true)
                .auto_height(true)
                .scroll(scroll)
                .show(ui.ctx(), |ui| {
                    ui.allocate_space(egui::vec2(20., 20.));
                    ui.painter().rect_filled(
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(800., 600.)),
                        0.,
                        marker,
                    );
                });
        };
        rig.frame(vec![], draw);
        let out = rig.frame(vec![], draw);
        let mut clip = None;
        let mut actual_frame = None;
        for (bounds, shape) in out.flat_clipped() {
            if let egui::Shape::Rect(rect) = shape {
                if rect.fill == marker {
                    clip = Some(bounds);
                }
                if rect.fill == fill {
                    actual_frame = Some(rect.rect);
                }
            }
        }
        let clip = clip.expect("content paint");
        let actual_frame = actual_frame.expect("inner frame paint");
        assert!(
            actual_frame.contains_rect(clip),
            "frame {actual_frame:?}, clip {clip:?}"
        );
    }
}

#[test]
fn frameless_auto_height_clips_paint_to_the_final_body_without_changing_padding() {
    for scroll in [false, true] {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        let marker = egui::Color32::from_rgb(1, 231, 79);
        let mut rect = Rect::NOTHING;
        let mut draw = |ui: &mut egui::Ui| {
            rect = WindowPanel::new("auto-body-clip")
                .default_pos([100., 100.])
                .auto_height(true)
                .scroll(scroll)
                .show(ui.ctx(), |ui| {
                    ui.allocate_space(egui::vec2(20., 20.));
                    ui.painter().rect_filled(
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(800., 600.)),
                        0.,
                        marker,
                    );
                })
                .rect;
        };
        rig.frame(vec![], &mut draw);
        let out = rig.frame(vec![], &mut draw);
        let clip = out
            .flat_clipped()
            .into_iter()
            .find_map(|(clip, shape)| {
                if let egui::Shape::Rect(rect) = shape
                    && rect.fill == marker
                {
                    Some(clip)
                } else {
                    None
                }
            })
            .expect("content paint");
        let body = Rect::from_min_max(rect.min + egui::vec2(0., 26.), rect.max);
        assert!(body.contains_rect(clip), "body {body:?}, clip {clip:?}");
        // Frameless painter по-прежнему может рисовать в обычном padding.
        let original_scroll_margin = if scroll { 10. } else { 0. };
        assert_eq!(clip.left(), body.left() + original_scroll_margin);
        assert_eq!(clip.right(), body.right() - original_scroll_margin);
    }
}
