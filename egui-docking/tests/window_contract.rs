//! Контракт плавающих окон: запрошенная геометрия и окончание жеста.

use egui::{Event, Modifiers, PointerButton, Pos2, Rect};
#[cfg(feature = "serde")]
use egui_docking::DockLayout;
use egui_docking::{DockConfig, DockEvent, DockPanel, DockState, DockTheme, dock_area};
use egui_tabs::TabItem;
use egui_test_rig::{Rig, ev};

/// Свернуть / развернуть окно снаружи через `WindowState`.
fn set_collapsed(ctx: &egui::Context, id: impl std::hash::Hash + std::fmt::Debug + Copy, on: bool) {
    let mut s = egui_window::WindowPanel::state(ctx, id).unwrap_or_default();
    s.collapsed = on;
    egui_window::WindowPanel::set_state(ctx, id, s);
}

#[derive(Debug)]
struct View;

impl TabItem for View {
    fn title(&self) -> &str {
        "View"
    }
}

fn floating(size: [f32; 2]) -> DockState<View> {
    let mut dock = DockState::new([]);
    dock.add_floating(
        [DockPanel::new("view", View)],
        Rect::from_min_size(Pos2::new(100.0, 100.0), size.into()),
    )
    .expect("непустая группа");
    dock
}

fn frame(rig: &Rig, dock: &mut DockState<View>, events: Vec<Event>) -> bool {
    let mut changed = false;
    rig.frame(events, |ui| {
        changed = dock_area(
            ui,
            "window-contract",
            dock,
            &DockConfig::default(),
            &DockTheme::default(),
            |ui, _, _| {
                ui.label("Body");
            },
        )
        .layout_changed();
    });
    changed
}

#[test]
fn floating_resize_completion_emits_layout_changed_once() {
    let rig = Rig::new([800.0, 600.0]).dt(1.0).warmed_up();
    let mut dock = floating([300.0, 200.0]);
    for _ in 0..3 {
        frame(&rig, &mut dock, vec![]);
    }
    assert!(!frame(
        &rig,
        &mut dock,
        ev::press(Pos2::new(400.0, 200.0), Modifiers::NONE),
    ));
    assert!(!frame(
        &rig,
        &mut dock,
        vec![Event::PointerMoved(Pos2::new(450.0, 200.0))],
    ));
    let finished = frame(
        &rig,
        &mut dock,
        vec![ev::pointer_button(
            Pos2::new(450.0, 200.0),
            PointerButton::Primary,
            false,
            Modifiers::NONE,
        )],
    );
    assert_eq!(dock.layout().floating[0].size, [350.0, 200.0]);
    assert!(finished, "consumer обязан увидеть окончание resize");
    assert!(!frame(&rig, &mut dock, vec![]), "idle без новых изменений");
}

#[test]
fn shrinking_viewport_does_not_modify_snapshot() {
    let rig = Rig::new([800.0, 600.0]).dt(1.0).warmed_up();
    let mut dock = floating([600.0, 400.0]);
    for _ in 0..3 {
        frame(&rig, &mut dock, vec![]);
    }
    let original = dock.layout();
    rig.set_size([300.0, 200.0]);
    for _ in 0..3 {
        assert!(!frame(&rig, &mut dock, vec![]));
        assert_eq!(dock.layout(), original);
    }
}

#[test]
fn layout_saved_on_small_viewport_restores_requested_geometry_in_new_context() {
    let rig = Rig::new([800.0, 600.0]).dt(1.0).warmed_up();
    let mut dock = floating([600.0, 400.0]);
    for _ in 0..3 {
        frame(&rig, &mut dock, vec![]);
    }
    rig.set_size([300.0, 200.0]);
    frame(&rig, &mut dock, vec![]);
    let snapshot = dock.layout();
    #[cfg(feature = "serde")]
    let snapshot: DockLayout =
        serde_json::from_str(&serde_json::to_string(&snapshot).expect("сериализация снимка"))
            .expect("снимок читается");
    let mut restored = DockState::from_layout(&snapshot, |_| Some(DockPanel::new("view", View)))
        .expect("раскладка в пределах бюджета");
    let new_rig = Rig::new([800.0, 600.0]).dt(1.0).warmed_up();
    for _ in 0..3 {
        frame(&new_rig, &mut restored, vec![]);
    }
    assert_eq!(restored.layout().floating[0].pos, [100.0, 100.0]);
    assert_eq!(restored.layout().floating[0].size, [600.0, 400.0]);
}

#[test]
fn release_frame_move_updates_the_snapshot_before_completion_event() {
    let rig = Rig::new([800.0, 600.0]).dt(1.0).warmed_up();
    let mut dock = floating([300.0, 200.0]);
    for _ in 0..3 {
        frame(&rig, &mut dock, vec![]);
    }
    frame(
        &rig,
        &mut dock,
        ev::press(Pos2::new(400.0, 200.0), Modifiers::NONE),
    );
    frame(
        &rig,
        &mut dock,
        vec![Event::PointerMoved(Pos2::new(450.0, 200.0))],
    );
    let finished = frame(
        &rig,
        &mut dock,
        vec![
            Event::PointerMoved(Pos2::new(480.0, 200.0)),
            ev::pointer_button(
                Pos2::new(480.0, 200.0),
                PointerButton::Primary,
                false,
                Modifiers::NONE,
            ),
        ],
    );
    assert!(finished);
    assert_eq!(dock.layout().floating[0].size, [380.0, 200.0]);
}

#[test]
fn interrupted_resize_keeps_geometry_and_emits_one_save_event() {
    let rig = Rig::new([800.0, 600.0]).dt(1.0).warmed_up();
    let mut dock = floating([300.0, 200.0]);
    for _ in 0..3 {
        frame(&rig, &mut dock, vec![]);
    }
    frame(
        &rig,
        &mut dock,
        ev::press(Pos2::new(400.0, 200.0), Modifiers::NONE),
    );
    frame(
        &rig,
        &mut dock,
        vec![Event::PointerMoved(Pos2::new(450.0, 200.0))],
    );
    let mut input = rig.input_at(Some(rig.time() + 0.1), vec![]);
    input.focused = false;
    let mut interrupted_save = false;
    rig.run(input, |ui| {
        assert!(!ui.input(|i| i.focused), "реальная потеря фокуса кадра");
        interrupted_save = dock_area(
            ui,
            "window-contract",
            &mut dock,
            &DockConfig::default(),
            &DockTheme::default(),
            |ui, _, _| {
                ui.label("Body");
            },
        )
        .layout_changed();
    });
    assert!(
        interrupted_save,
        "последняя геометрия не должна остаться несохранённой"
    );
    assert_eq!(dock.layout().floating[0].size, [350.0, 200.0]);
    assert!(
        !frame(&rig, &mut dock, vec![]),
        "отмена не повторяется в idle"
    );
}

#[test]
fn permanent_close_forgets_window_but_deferred_close_preserves_it() {
    for defer_close in [false, true] {
        let rig = Rig::new([800.0, 600.0]).dt(1.0).warmed_up();
        let mut dock = floating([300.0, 200.0]);
        let gid = dock.floating_groups().next().unwrap();
        let pid = dock.group_panels(gid).next().unwrap();
        let config = DockConfig {
            defer_close,
            ..DockConfig::default()
        };
        let mut area_id = egui::Id::NULL;
        for _ in 0..3 {
            rig.frame(vec![], |ui| {
                area_id = ui.make_persistent_id("window-contract");
                dock_area(
                    ui,
                    "window-contract",
                    &mut dock,
                    &config,
                    &DockTheme::default(),
                    |_, _, _| {},
                );
            });
        }
        let wid = (area_id, "dock-float", gid.get());
        assert!(egui_window::WindowPanel::state(rig.ctx(), wid).is_some());
        let mut events = Vec::new();
        rig.frame(ev::click(Pos2::new(381.0, 113.0), Modifiers::NONE), |ui| {
            events = dock_area(
                ui,
                "window-contract",
                &mut dock,
                &config,
                &DockTheme::default(),
                |_, _, _| {},
            )
            .events()
            .to_vec();
        });
        assert_eq!(dock.is_floating(gid), defer_close);
        assert_eq!(
            egui_window::WindowPanel::state(rig.ctx(), wid).is_some(),
            defer_close
        );
        let expected = if defer_close {
            DockEvent::CloseRequested(pid)
        } else {
            DockEvent::Closed(pid)
        };
        assert!(events.contains(&expected), "{events:?}");
    }
}

#[test]
fn deferred_close_request_does_not_reopen_or_expand_a_collapsed_window() {
    let rig = Rig::new([800.0, 600.0]).dt(1.0).warmed_up();
    let mut dock = floating([300.0, 200.0]);
    let gid = dock.floating_groups().next().unwrap();
    let config = DockConfig {
        defer_close: true,
        ..DockConfig::default()
    };
    let mut area_id = egui::Id::NULL;
    rig.frame(vec![], |ui| {
        area_id = ui.make_persistent_id("window-contract");
        dock_area(
            ui,
            "window-contract",
            &mut dock,
            &config,
            &DockTheme::default(),
            |_, _, _| {},
        );
    });
    let wid = (area_id, "dock-float", gid.get());
    set_collapsed(rig.ctx(), wid, true);
    for _ in 0..3 {
        rig.frame(vec![], |ui| {
            dock_area(
                ui,
                "window-contract",
                &mut dock,
                &config,
                &DockTheme::default(),
                |_, _, _| {},
            );
        });
    }
    let before = egui_window::WindowPanel::state(rig.ctx(), wid).unwrap();
    assert!(before.collapsed);
    rig.frame(ev::click(Pos2::new(381.0, 113.0), Modifiers::NONE), |ui| {
        let events = dock_area(
            ui,
            "window-contract",
            &mut dock,
            &config,
            &DockTheme::default(),
            |_, _, _| {},
        );
        assert!(events.events().contains(&DockEvent::CloseRequested(
            dock.group_panels(gid).next().unwrap()
        )));
    });
    rig.frame(vec![], |ui| {
        dock_area(
            ui,
            "window-contract",
            &mut dock,
            &config,
            &DockTheme::default(),
            |_, _, _| {},
        );
    });
    assert_eq!(
        egui_window::WindowPanel::state(rig.ctx(), wid),
        Some(before),
        "запрос закрытия не означает принятие запроса владельцем"
    );
}
