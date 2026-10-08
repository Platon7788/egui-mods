#![cfg(all(windows, feature = "testing"))]

use egui_host::{Frame, HostApp, Presence, testing::Harness};
use std::time::Duration;

#[derive(Default)]
struct Probe {
    samples: Vec<(bool, bool, bool, Presence)>,
}
impl HostApp for Probe {
    type Msg = ();
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        self.samples
            .push(ui.input(|i| (frame.focused(), i.focused, i.raw.focused, frame.presence())));
        ui.label("focus parity");
    }
}
fn probe() -> Harness<Probe> {
    let mut h = Harness::new(|_, _, _| Probe::default());
    h.advance(Duration::from_secs(1));
    h
}
fn latest(h: &Harness<Probe>) -> (bool, bool, bool, Presence) {
    *h.app().samples.last().expect("actual UI frame")
}

#[test]
fn initial_focused_harness_matches_frame_and_egui_input() {
    let h = probe();
    assert_eq!(latest(&h), (true, true, true, Presence::Focused));
}

#[test]
fn native_focus_loss_and_restore_reach_both_frame_and_egui() {
    let mut h = probe();
    let before = h.app().samples.len();
    h.set_focused(false);
    h.advance(Duration::from_secs(1));
    assert!(
        h.app().samples.len() > before,
        "focus transition needs actual UI"
    );
    assert_eq!(latest(&h), (false, false, false, Presence::Background));
    let before = h.app().samples.len();
    h.set_focused(true);
    h.advance(Duration::from_secs(1));
    assert!(h.app().samples.len() > before);
    assert_eq!(latest(&h), (true, true, true, Presence::Focused));
}

#[test]
fn restore_same_size_restores_native_focus_without_input() {
    let mut h = probe();
    h.minimize_like_windows();
    h.advance(Duration::from_secs(1));
    let before = h.app().samples.len();
    h.restore_same_size();
    h.advance(Duration::from_secs(1));
    assert!(h.app().samples.len() > before);
    assert_eq!(latest(&h), (true, true, true, Presence::Focused));
}
