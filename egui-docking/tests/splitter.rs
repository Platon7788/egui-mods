//! Standalone разделитель: геометрия release, владение, клавиатура и покой.
use egui::{Event, Id, Key, Modifiers, PointerButton, Rect, pos2, vec2};
use egui_docking::{DockTheme, SplitAxis, SplitterConfig, SplitterResponse, splitter};
use egui_test_rig::{ModifierSync, Rig, ev};

fn cfg() -> SplitterConfig {
    SplitterConfig {
        min: 80.0,
        max: 400.0,
        default_size: 200.0,
        resizable: true,
        ..Default::default()
    }
}

fn frame(
    rig: &Rig,
    size: &mut f32,
    cfg: &SplitterConfig,
    axis: SplitAxis,
    events: Vec<Event>,
) -> SplitterResponse {
    let mut response = None;
    rig.frame(events, |ui| {
        let rect = match axis {
            SplitAxis::Horizontal => Rect::from_center_size(pos2(*size, 150.0), vec2(4.0, 280.0)),
            SplitAxis::Vertical => Rect::from_center_size(pos2(150.0, *size), vec2(280.0, 4.0)),
        };
        response = Some(splitter(
            ui,
            Id::unique("split"),
            axis,
            size,
            rect,
            cfg,
            &DockTheme::default(),
        ));
    });
    response.unwrap()
}

#[test]
fn release_applies_final_coordinate_and_commits_once_on_both_axes() {
    for axis in [SplitAxis::Horizontal, SplitAxis::Vertical] {
        let rig = Rig::new([600.0, 600.0]).warmed_up();
        let mut size = 200.0;
        let cfg = cfg();
        let p = |v| {
            if axis == SplitAxis::Horizontal {
                pos2(v, 150.0)
            } else {
                pos2(150.0, v)
            }
        };
        frame(&rig, &mut size, &cfg, axis, vec![]);
        frame(
            &rig,
            &mut size,
            &cfg,
            axis,
            ev::press(p(201.0), Modifiers::NONE),
        );
        assert_eq!(size, 200.0, "смещение захвата не меняет размер");
        let out = frame(
            &rig,
            &mut size,
            &cfg,
            axis,
            vec![Event::PointerMoved(p(241.0))],
        );
        assert!(out.dragged);
        assert_eq!(size, 240.0);
        assert!(!out.committed);
        let out = frame(
            &rig,
            &mut size,
            &cfg,
            axis,
            ev::release(p(291.0), Modifiers::NONE),
        );
        assert_eq!(
            size, 290.0,
            "последняя координата применяется до раскладки соседей"
        );
        assert!(out.changed && out.committed && out.drag_stopped);
        let out = frame(&rig, &mut size, &cfg, axis, vec![]);
        assert!(!out.changed && !out.committed && !out.drag_stopped);
    }
}

#[test]
fn secondary_release_does_not_take_the_primary_gesture() {
    let rig = Rig::new([600.0, 600.0]).warmed_up();
    let mut size = 200.0;
    let cfg = cfg();
    let axis = SplitAxis::Horizontal;
    frame(&rig, &mut size, &cfg, axis, vec![]);
    frame(
        &rig,
        &mut size,
        &cfg,
        axis,
        ev::press(pos2(200.0, 150.0), Modifiers::NONE),
    );
    frame(
        &rig,
        &mut size,
        &cfg,
        axis,
        vec![Event::PointerMoved(pos2(240.0, 150.0))],
    );
    let out = frame(
        &rig,
        &mut size,
        &cfg,
        axis,
        vec![
            ev::pointer_button(
                pos2(240.0, 150.0),
                PointerButton::Secondary,
                true,
                Modifiers::NONE,
            ),
            ev::pointer_button(
                pos2(260.0, 150.0),
                PointerButton::Secondary,
                false,
                Modifiers::NONE,
            ),
        ],
    );
    assert!(out.dragged && !out.drag_stopped && !out.committed);
    assert_eq!(size, 260.0);
    let out = frame(
        &rig,
        &mut size,
        &cfg,
        axis,
        ev::release(pos2(280.0, 150.0), Modifiers::NONE),
    );
    assert_eq!(size, 280.0);
    assert!(out.committed);
}

#[test]
fn first_movement_and_release_in_one_frame_are_not_lost() {
    for keyboard in [false, true] {
        let rig = Rig::new([600.0, 600.0]).warmed_up();
        let mut size = 200.0;
        let config = SplitterConfig {
            keyboard_splitters: keyboard,
            ..cfg()
        };
        frame(&rig, &mut size, &config, SplitAxis::Horizontal, vec![]);
        frame(
            &rig,
            &mut size,
            &config,
            SplitAxis::Horizontal,
            ev::press(pos2(200.0, 150.0), Modifiers::NONE),
        );
        let out = frame(
            &rig,
            &mut size,
            &config,
            SplitAxis::Horizontal,
            ev::release(pos2(300.0, 150.0), Modifiers::NONE),
        );
        assert_eq!(size, 300.0);
        assert!(out.drag_stopped && out.committed);
    }
}

#[test]
fn unowned_input_batch_does_not_invent_drag_ownership() {
    let rig = Rig::new([600.0, 600.0]).warmed_up();
    let mut size = 200.0;
    let config = cfg();
    frame(&rig, &mut size, &config, SplitAxis::Horizontal, vec![]);
    let mut events = ev::press(pos2(200.0, 150.0), Modifiers::NONE);
    events.extend(ev::release(pos2(300.0, 150.0), Modifiers::NONE));
    let out = frame(&rig, &mut size, &config, SplitAxis::Horizontal, events);
    // egui не назначает владельца, когда press+release вне hit проходят до
    // единственного UI pass. Ручной hit-test здесь украл бы ввод у overlay.
    assert_eq!(size, 200.0);
    assert!(!out.drag_stopped && !out.committed);
}

#[test]
fn permissions_and_escape_cancel_without_resuming_a_held_drag() {
    for escape in [false, true] {
        let rig = Rig::new([600.0, 600.0]).warmed_up();
        let mut size = 200.0;
        let mut cfg = cfg();
        let axis = SplitAxis::Horizontal;
        frame(&rig, &mut size, &cfg, axis, vec![]);
        frame(
            &rig,
            &mut size,
            &cfg,
            axis,
            ev::press(pos2(200.0, 150.0), Modifiers::NONE),
        );
        frame(
            &rig,
            &mut size,
            &cfg,
            axis,
            vec![Event::PointerMoved(pos2(240.0, 150.0))],
        );
        if !escape {
            cfg.resizable = false;
        }
        let events = if escape {
            ev::key(Key::Escape, Modifiers::NONE)
        } else {
            vec![]
        };
        let out = frame(&rig, &mut size, &cfg, axis, events);
        assert!(out.drag_stopped && out.committed);
        cfg.resizable = true;
        let out = frame(
            &rig,
            &mut size,
            &cfg,
            axis,
            vec![Event::PointerMoved(pos2(300.0, 150.0))],
        );
        assert_eq!(size, 240.0);
        assert!(!out.dragged && !out.committed);
    }
}

#[test]
fn double_click_resets_with_bounds_and_noop_does_not_commit() {
    let rig = Rig::new([600.0, 600.0]).warmed_up();
    let mut size = 300.0;
    let cfg = cfg();
    let axis = SplitAxis::Horizontal;
    frame(&rig, &mut size, &cfg, axis, vec![]);
    let out = frame(
        &rig,
        &mut size,
        &cfg,
        axis,
        ev::double_click(pos2(300.0, 150.0), Modifiers::NONE),
    );
    assert_eq!(size, 200.0);
    assert!(out.committed);
    rig.set_dt(1.0);
    frame(&rig, &mut size, &cfg, axis, vec![]);
    rig.set_dt(1.0 / 60.0);
    let out = frame(
        &rig,
        &mut size,
        &cfg,
        axis,
        ev::double_click(pos2(200.0, 150.0), Modifiers::NONE),
    );
    assert!(!out.changed && !out.committed);
}

#[test]
fn keyboard_is_opt_in_and_uses_pixel_bounds_and_shift() {
    for axis in [SplitAxis::Horizontal, SplitAxis::Vertical] {
        let rig = Rig::new([600.0, 600.0])
            .sync_modifiers(ModifierSync::FromKeys)
            .warmed_up();
        let mut size = 200.0;
        let mut cfg = cfg();
        frame(&rig, &mut size, &cfg, axis, vec![]);
        frame(
            &rig,
            &mut size,
            &cfg,
            axis,
            ev::key(Key::Tab, Modifiers::NONE),
        );
        assert_ne!(rig.ctx().memory(|m| m.focused()), Some(Id::unique("split")));
        cfg.keyboard_splitters = true;
        frame(&rig, &mut size, &cfg, axis, vec![]);
        frame(
            &rig,
            &mut size,
            &cfg,
            axis,
            ev::key(Key::Tab, Modifiers::NONE),
        );
        assert_eq!(rig.ctx().memory(|m| m.focused()), Some(Id::unique("split")));
        frame(&rig, &mut size, &cfg, axis, vec![]);
        let key = if axis == SplitAxis::Horizontal {
            Key::ArrowRight
        } else {
            Key::ArrowDown
        };
        assert!(frame(&rig, &mut size, &cfg, axis, ev::key(key, Modifiers::NONE)).committed);
        assert_eq!(size, 210.0);
        frame(&rig, &mut size, &cfg, axis, ev::key(key, Modifiers::SHIFT));
        assert_eq!(size, 211.0);
        frame(
            &rig,
            &mut size,
            &cfg,
            axis,
            ev::key(Key::Home, Modifiers::NONE),
        );
        assert_eq!(size, cfg.min);
        frame(
            &rig,
            &mut size,
            &cfg,
            axis,
            ev::key(Key::End, Modifiers::NONE),
        );
        assert_eq!(size, cfg.max);
    }
}

#[test]
fn numeric_garbage_and_small_container_never_escape_bounds() {
    let rig = Rig::new([600.0, 600.0]).warmed_up();
    for input in [f32::NAN, f32::INFINITY, -1.0, 1e9] {
        let mut size = input;
        let config = SplitterConfig {
            min: 100.0,
            max: 40.0,
            width: f32::NAN,
            active_width: f32::INFINITY,
            splitter_hit: -10.0,
            ..cfg()
        };
        frame(&rig, &mut size, &config, SplitAxis::Horizontal, vec![]);
        assert_eq!(size, 40.0);
    }
}

#[test]
fn accesskit_exposes_pixel_values_and_actions_and_idle_has_no_repaint() {
    use egui::accesskit::{Action, ActionData, ActionRequest, Role};
    let rig = Rig::new([600.0, 600.0]).with_accesskit().warmed_up();
    let mut size = 200.0;
    let config = SplitterConfig {
        keyboard_splitters: true,
        ..cfg()
    };
    let mut out = None;
    let result = rig.frame(vec![], |ui| {
        out = Some(splitter(
            ui,
            Id::unique("split"),
            SplitAxis::Horizontal,
            &mut size,
            Rect::from_center_size(pos2(200.0, 150.0), vec2(4.0, 280.0)),
            &config,
            &DockTheme::default(),
        ));
    });
    let update = result.accesskit_update().unwrap();
    let node = update
        .nodes
        .iter()
        .map(|(_, n)| n)
        .find(|n| n.role() == Role::Splitter)
        .unwrap();
    assert_eq!(node.numeric_value(), Some(200.0));
    assert_eq!(node.min_numeric_value(), Some(80.0));
    assert_eq!(node.max_numeric_value(), Some(400.0));
    assert!(node.supports_action(Action::SetValue));
    let request = Event::AccessKitActionRequest(ActionRequest {
        action: Action::SetValue,
        target_tree: egui::accesskit::TreeId::ROOT,
        target_node: Id::unique("split").accesskit_id(),
        data: Some(ActionData::NumericValue(321.0)),
    });
    assert!(
        frame(
            &rig,
            &mut size,
            &config,
            SplitAxis::Horizontal,
            vec![request]
        )
        .committed
    );
    assert_eq!(size, 321.0);
    let idle = rig.settle(20, |ui| {
        let _ = splitter(
            ui,
            Id::unique("split"),
            SplitAxis::Horizontal,
            &mut size,
            Rect::from_center_size(pos2(321.0, 150.0), vec2(4.0, 280.0)),
            &config,
            &DockTheme::default(),
        );
    });
    assert_eq!(idle.repaint_delay(), std::time::Duration::MAX);
}

#[test]
fn focus_loss_cancels_once_and_focused_keyboard_stays_idle() {
    let rig = Rig::new([600.0, 600.0]).warmed_up();
    let mut size = 200.0;
    let config = SplitterConfig {
        keyboard_splitters: true,
        ..cfg()
    };
    let axis = SplitAxis::Horizontal;
    frame(&rig, &mut size, &config, axis, vec![]);
    frame(
        &rig,
        &mut size,
        &config,
        axis,
        ev::press(pos2(200.0, 150.0), Modifiers::NONE),
    );
    frame(
        &rig,
        &mut size,
        &config,
        axis,
        vec![Event::PointerMoved(pos2(240.0, 150.0))],
    );
    rig.set_focused(false);
    assert!(frame(&rig, &mut size, &config, axis, vec![]).committed);
    assert!(!frame(&rig, &mut size, &config, axis, vec![]).drag_stopped);
    rig.set_focused(true);
    frame(
        &rig,
        &mut size,
        &config,
        axis,
        ev::release(pos2(240.0, 150.0), Modifiers::NONE),
    );
    rig.ctx()
        .memory_mut(|m| m.request_focus(Id::unique("split")));
    let idle = rig.settle(20, |ui| {
        let _ = splitter(
            ui,
            Id::unique("split"),
            axis,
            &mut size,
            Rect::from_center_size(pos2(240.0, 150.0), vec2(4.0, 280.0)),
            &config,
            &DockTheme::default(),
        );
    });
    assert_eq!(idle.repaint_delay(), std::time::Duration::MAX);
}

#[test]
fn invalid_or_clipped_rect_and_disabled_by_default_ignore_input() {
    let rig = Rig::new([600.0, 600.0]).warmed_up();
    let mut size = 200.0;
    for rect in [
        Rect::NOTHING,
        Rect::from_min_max(pos2(f32::NAN, 0.0), pos2(1.0, 1.0)),
        Rect::from_min_max(pos2(700.0, 0.0), pos2(704.0, 400.0)),
    ] {
        rig.frame(
            ev::double_click(pos2(200.0, 150.0), Modifiers::NONE),
            |ui| {
                let out = splitter(
                    ui,
                    Id::unique("invalid"),
                    SplitAxis::Horizontal,
                    &mut size,
                    rect,
                    &cfg(),
                    &DockTheme::default(),
                );
                assert!(!out.changed && !out.committed && !out.dragged);
            },
        );
    }
    let config = SplitterConfig::default();
    assert!(!config.resizable && !config.keyboard_splitters);
    frame(&rig, &mut size, &config, SplitAxis::Horizontal, vec![]);
    frame(
        &rig,
        &mut size,
        &config,
        SplitAxis::Horizontal,
        ev::press(pos2(200.0, 150.0), Modifiers::NONE),
    );
    let out = frame(
        &rig,
        &mut size,
        &config,
        SplitAxis::Horizontal,
        vec![Event::PointerMoved(pos2(240.0, 150.0))],
    );
    assert_eq!(size, 200.0);
    assert!(!out.dragged && !out.changed);
}

#[test]
fn independent_instances_do_not_consume_each_others_keys_or_actions() {
    use egui::accesskit::{Action, ActionRequest, TreeId};
    let rig = Rig::new([600.0, 600.0]).warmed_up();
    let mut sizes = [200.0, 300.0];
    let config = SplitterConfig {
        keyboard_splitters: true,
        ..cfg()
    };
    let mut render = |ui: &mut egui::Ui| {
        for (index, size) in sizes.iter_mut().enumerate() {
            let rect = Rect::from_center_size(pos2(*size, 150.0), vec2(4.0, 280.0));
            let _ = splitter(
                ui,
                Id::unique(index),
                SplitAxis::Horizontal,
                size,
                rect,
                &config,
                &DockTheme::default(),
            );
        }
    };
    rig.frame(vec![], &mut render);
    rig.ctx()
        .memory_mut(|m| m.request_focus(Id::unique(1usize)));
    rig.frame(vec![], &mut render);
    rig.frame(ev::key(Key::ArrowRight, Modifiers::NONE), &mut render);
    rig.frame(
        vec![Event::AccessKitActionRequest(ActionRequest {
            action: Action::Increment,
            target_tree: TreeId::ROOT,
            target_node: Id::unique(0usize).accesskit_id(),
            data: None,
        })],
        &mut render,
    );
    assert_eq!(sizes, [210.0, 310.0]);
}
