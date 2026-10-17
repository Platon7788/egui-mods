use egui::{Id, Pos2};
use egui_test_rig::{Rig, ev};
use egui_window::WindowPanel;

#[test]
fn imported_closed_state_still_unregisters_and_closes_own_popup() {
    let rig = Rig::new([800., 600.]).warmed_up();
    for _ in 0..3 {
        rig.frame(vec![], |ui| {
            WindowPanel::new("lower")
                .default_pos([420., 100.])
                .show(ui.ctx(), |_| {});
            WindowPanel::new("hidden")
                .default_pos([100., 100.])
                .show(ui.ctx(), |_| {});
        });
    }
    let mut snapshot = WindowPanel::state(rig.ctx(), "hidden").unwrap();
    snapshot.was_closed = true;
    snapshot.collapsed = true;
    WindowPanel::set_state(rig.ctx(), "hidden", snapshot);
    let popup = Id::unique(("egui-window", "hidden"))
        .with(("viewport", egui::ViewportId::ROOT))
        .with("overflow")
        .with("popup");
    for _ in 0..100 {
        rig.frame(vec![], |ui| {
            egui::Popup::open_id(ui.ctx(), popup);
            let mut open = false;
            let hidden = WindowPanel::new("hidden")
                .open(&mut open)
                .show(ui.ctx(), |_| panic!("hidden content"));
            assert!(!hidden.still_open && hidden.inner.is_none());
            assert_eq!(hidden.requested_state, snapshot);
            assert!(!hidden.drag_cancelled && !hidden.resize_cancelled);
            assert!(!egui::Popup::is_id_open(ui.ctx(), popup));
            let lower = WindowPanel::new("lower")
                .default_pos([420., 100.])
                .show(ui.ctx(), |_| {});
            assert!(lower.is_top, "hidden physical layer must not stay live");
        });
    }
    assert_eq!(WindowPanel::forget(rig.ctx(), "hidden"), Some(snapshot));
    assert!(WindowPanel::state(rig.ctx(), "hidden").is_none());
}

#[test]
fn first_hide_cancels_once_and_preserves_pending_front_request() {
    let rig = Rig::new([800., 600.]).dt(1.).warmed_up();
    let frame = |events, open: bool| {
        let mut result = None;
        rig.frame(events, |ui| {
            let mut open = open;
            result = Some(
                WindowPanel::new("hide-drag")
                    .default_pos([100., 100.])
                    .default_size([300., 200.])
                    .open(&mut open)
                    .show(ui.ctx(), |_| {}),
            );
        });
        result.unwrap()
    };
    for _ in 0..3 {
        frame(vec![], true);
    }
    frame(
        ev::press(Pos2::new(150., 110.), egui::Modifiers::NONE),
        true,
    );
    let active = frame(vec![egui::Event::PointerMoved(Pos2::new(200., 110.))], true);
    assert!(active.dragged);
    WindowPanel::bring_to_front(rig.ctx(), "hide-drag");
    let hidden = frame(vec![], false);
    assert!(hidden.drag_cancelled && !hidden.drag_finished);
    assert_eq!(hidden.requested_state.pos, active.requested_state.pos);
    let front = Id::unique(("egui-window", "hide-drag"))
        .with(("viewport", egui::ViewportId::ROOT))
        .with("bring_to_front");
    // Проверяется собственный temp intent: скрытие не должно его потреблять.
    assert!(
        rig.ctx()
            .data(|d| d.get_temp::<bool>(front))
            .unwrap_or(false)
    );
    let idle = frame(vec![], false);
    assert!(!idle.drag_cancelled && !idle.drag_finished);
    frame(
        ev::release(Pos2::new(200., 110.), egui::Modifiers::NONE),
        true,
    );
    assert!(rig.ctx().data(|d| d.get_temp::<bool>(front)).is_none());
}
