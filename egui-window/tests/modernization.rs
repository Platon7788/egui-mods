#[cfg(test)]
mod tests {
    use egui::{Id, Modifiers, PointerButton, Pos2, Rect};
    use egui_test_rig::{Rig, ev};
    use egui_window::WindowPanel;

    fn frame(rig: &Rig, events: Vec<egui::Event>) -> egui_window::WindowResponse<()> {
        let mut response = None;
        rig.frame(events, |ui| {
            response = Some(
                WindowPanel::new("probe")
                    .default_pos([100., 100.])
                    .default_size([300., 200.])
                    .show(ui.ctx(), |_| {}),
            );
        });
        response.unwrap()
    }

    #[test]
    fn non_primary_resize_must_not_change_geometry() {
        for button in [PointerButton::Middle, PointerButton::Secondary] {
            let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
            for _ in 0..3 {
                frame(&rig, vec![]);
            }
            let start = WindowPanel::state(rig.ctx(), "probe").unwrap();
            let p = Pos2::new(400., 200.);
            frame(
                &rig,
                vec![
                    egui::Event::PointerMoved(p),
                    ev::pointer_button(p, button, true, Modifiers::NONE),
                ],
            );
            frame(&rig, vec![egui::Event::PointerMoved(Pos2::new(450., 200.))]);
            let end = WindowPanel::state(rig.ctx(), "probe").unwrap();
            assert_eq!(end.size, start.size, "{button:?} must not resize: {end:?}");
        }
    }

    #[test]
    fn final_pointer_move_on_resize_release_is_applied() {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        for _ in 0..3 {
            frame(&rig, vec![]);
        }
        frame(&rig, ev::press(Pos2::new(400., 200.), Modifiers::NONE));
        frame(&rig, vec![egui::Event::PointerMoved(Pos2::new(450., 200.))]);
        frame(
            &rig,
            vec![
                egui::Event::PointerMoved(Pos2::new(480., 200.)),
                ev::pointer_button(
                    Pos2::new(480., 200.),
                    PointerButton::Primary,
                    false,
                    Modifiers::NONE,
                ),
            ],
        );
        let end = WindowPanel::state(rig.ctx(), "probe").unwrap();
        assert_eq!(
            end.size.unwrap().x,
            380.,
            "release frame must retain the last 30pt move"
        );
    }

    #[test]
    fn final_pointer_move_on_title_release_is_applied() {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        for _ in 0..3 {
            frame(&rig, vec![]);
        }
        frame(&rig, ev::press(Pos2::new(150., 110.), Modifiers::NONE));
        frame(&rig, vec![egui::Event::PointerMoved(Pos2::new(200., 110.))]);
        frame(
            &rig,
            vec![
                egui::Event::PointerMoved(Pos2::new(230., 110.)),
                ev::pointer_button(
                    Pos2::new(230., 110.),
                    PointerButton::Primary,
                    false,
                    Modifiers::NONE,
                ),
            ],
        );
        let end = WindowPanel::state(rig.ctx(), "probe").unwrap();
        assert_eq!(
            end.pos.unwrap().x,
            180.,
            "release frame must retain the last 30pt move"
        );
    }

    #[test]
    fn invalid_title_font_must_produce_finite_geometry() {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        for size in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            -1.,
            0.,
            f32::MAX,
        ] {
            let out = rig.frame(vec![], |ui| {
                WindowPanel::new(("font", size.to_bits()))
                    .title("Title")
                    .title_font(egui::FontId::proportional(size))
                    .show(ui.ctx(), |_| {});
            });
            for hit in out.text_hits() {
                assert!(
                    hit.galley.rect.is_finite(),
                    "invalid public font size={size}: {:?}",
                    hit.galley.rect
                );
            }
        }
    }

    #[test]
    fn drag_response_matches_saved_position_in_same_frame() {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        for _ in 0..3 {
            frame(&rig, vec![]);
        }
        frame(&rig, ev::press(Pos2::new(150., 110.), Modifiers::NONE));
        let moving = frame(&rig, vec![egui::Event::PointerMoved(Pos2::new(200., 110.))]);
        let saved = WindowPanel::state(rig.ctx(), "probe").unwrap();
        assert_eq!(
            moving.rect.min,
            saved.pos.unwrap(),
            "drawn and stored geometry diverge"
        );
    }

    #[test]
    fn hidden_window_must_cancel_drag_scratch() {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        for _ in 0..3 {
            frame(&rig, vec![]);
        }
        frame(&rig, ev::press(Pos2::new(150., 110.), Modifiers::NONE));
        frame(&rig, vec![egui::Event::PointerMoved(Pos2::new(200., 110.))]);
        let before = WindowPanel::state(rig.ctx(), "probe").unwrap();
        assert_eq!(before.pos.unwrap().x, 150.0, "active drag oracle");
        let mut open = false;
        let mut closed = None;
        rig.frame(
            vec![ev::pointer_button(
                Pos2::new(230., 110.),
                PointerButton::Primary,
                false,
                Modifiers::NONE,
            )],
            |ui| {
                closed = Some(
                    WindowPanel::new("probe")
                        .open(&mut open)
                        .show(ui.ctx(), |_| {}),
                );
            },
        );
        let closed = closed.unwrap();
        assert!(closed.drag_cancelled);
        assert!(!closed.drag_finished);
        assert_eq!(closed.rect, Rect::ZERO);
        assert_eq!(closed.requested_state.pos, before.pos);
        let mut next = None;
        rig.frame(vec![], |ui| {
            next = Some(
                WindowPanel::new("probe")
                    .open(&mut open)
                    .show(ui.ctx(), |_| {}),
            );
        });
        assert!(!next.unwrap().drag_cancelled, "cancel is one shot");
        frame(&rig, vec![]);
        frame(&rig, ev::press(Pos2::new(200., 110.), Modifiers::NONE));
        frame(&rig, vec![egui::Event::PointerMoved(Pos2::new(225., 110.))]);
        assert_eq!(
            WindowPanel::state(rig.ctx(), "probe")
                .unwrap()
                .pos
                .unwrap()
                .x,
            175.0,
            "fresh press has its own origin"
        );
    }

    #[test]
    fn tiny_window_buttons_must_stay_inside_window() {
        let rig = Rig::new([40., 100.]).dt(1.).warmed_up();
        let mut open = true;
        let mut rect = Rect::ZERO;
        for _ in 0..3 {
            rig.frame(vec![], |ui| {
                rect = WindowPanel::new("tiny")
                    .open(&mut open)
                    .maximizable(true)
                    .show(ui.ctx(), |_| {})
                    .rect;
            });
        }
        let id = Id::unique(("egui-window", "tiny")).with(("viewport", egui::ViewportId::ROOT));
        let mut controls = 0;
        for name in ["close", "maximize", "collapse", "overflow"] {
            if let Some(response) = rig.ctx().read_response(id.with(name)) {
                controls += 1;
                assert!(
                    rect.contains_rect(response.rect),
                    "{name}: window={rect:?}, button={:?}",
                    response.rect
                );
            }
        }
        assert!(
            controls > 0,
            "tiny positive window still exposes accessible controls"
        );
    }

    #[test]
    fn close_reopen_without_closed_show_must_expand() {
        let rig = Rig::new([800., 600.]).dt(0.05).warmed_up();
        let mut open = true;
        let mut s = WindowPanel::state(rig.ctx(), "closed").unwrap_or_default();
        s.collapsed = true;
        WindowPanel::set_state(rig.ctx(), "closed", s);
        for _ in 0..4 {
            rig.frame(vec![], |ui| {
                WindowPanel::new("closed")
                    .open(&mut open)
                    .show(ui.ctx(), |_| {});
            });
        }
        let id = Id::unique(("egui-window", "closed")).with(("viewport", egui::ViewportId::ROOT));
        let p = rig
            .ctx()
            .read_response(id.with("close"))
            .unwrap()
            .rect
            .center();
        rig.frame(ev::click(p, Modifiers::NONE), |ui| {
            WindowPanel::new("closed")
                .open(&mut open)
                .show(ui.ctx(), |_| {});
        });
        assert!(!open, "close oracle");
        rig.frame(vec![], |_| {}); // Потребитель строит только открытые окна.
        open = true;
        let mut collapsed = true;
        rig.frame(vec![], |ui| {
            collapsed = WindowPanel::new("closed")
                .open(&mut open)
                .show(ui.ctx(), |_| {})
                .collapsed;
        });
        assert!(!collapsed, "close action itself never records was_closed");
    }

    #[test]
    fn ordinary_primary_resize_and_idle_are_valid_controls() {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        for _ in 0..3 {
            frame(&rig, vec![]);
        }
        frame(&rig, ev::press(Pos2::new(400., 200.), Modifiers::NONE));
        frame(&rig, vec![egui::Event::PointerMoved(Pos2::new(450., 200.))]);
        frame(
            &rig,
            vec![ev::pointer_button(
                Pos2::new(450., 200.),
                PointerButton::Primary,
                false,
                Modifiers::NONE,
            )],
        );
        assert_eq!(
            WindowPanel::state(rig.ctx(), "probe")
                .unwrap()
                .size
                .unwrap()
                .x,
            350.
        );
        for _ in 0..5 {
            frame(&rig, vec![]);
        }
        let out = rig.frame(vec![], |ui| {
            WindowPanel::new("probe").show(ui.ctx(), |_| {});
        });
        assert!(out.repaint_delay() > std::time::Duration::from_secs(10));
    }

    #[test]
    fn secondary_resize_must_not_change_geometry() {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        for _ in 0..3 {
            frame(&rig, vec![]);
        }
        let p = Pos2::new(400., 200.);
        frame(
            &rig,
            vec![
                egui::Event::PointerMoved(p),
                ev::pointer_button(p, PointerButton::Secondary, true, Modifiers::NONE),
            ],
        );
        frame(&rig, vec![egui::Event::PointerMoved(Pos2::new(450., 200.))]);
        assert_eq!(
            WindowPanel::state(rig.ctx(), "probe")
                .unwrap()
                .size
                .unwrap()
                .x,
            300.
        );
    }

    #[test]
    fn title_extra_toggle_must_preserve_body_widget_id() {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        let mut ids = Vec::new();
        for extra in [false, false, true] {
            rig.frame(vec![], |ui| {
                let mut w = WindowPanel::new("body-id");
                if extra {
                    w = w.title_bar_extra(|ui| {
                        ui.label("Extra");
                    });
                }
                w.show(ui.ctx(), |ui| {
                    ids.push(ui.button("Body").id);
                });
            });
        }
        assert_eq!(
            ids[1], ids[2],
            "optional title child shifts automatic ids of body widgets"
        );
    }

    #[test]
    fn explicitly_closed_top_must_not_block_lower_escape() {
        let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
        let mut a = true;
        let mut b = true;
        for _ in 0..3 {
            rig.frame(vec![], |ui| {
                WindowPanel::new("lower")
                    .open(&mut a)
                    .close_on_escape(true)
                    .show(ui.ctx(), |_| {});
                WindowPanel::new("upper")
                    .open(&mut b)
                    .show(ui.ctx(), |_| {});
            });
        }
        b = false;
        rig.frame(ev::key(egui::Key::Escape, Modifiers::NONE), |ui| {
            WindowPanel::new("upper")
                .open(&mut b)
                .show(ui.ctx(), |_| {});
            WindowPanel::new("lower")
                .open(&mut a)
                .close_on_escape(true)
                .show(ui.ctx(), |_| {});
        });
        assert!(
            !a,
            "an explicitly closed window remains top through last-frame Area visibility"
        );
    }
}
