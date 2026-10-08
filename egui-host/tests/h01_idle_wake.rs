#![cfg(all(windows, feature = "testing"))]
//! Логический профиль idle/wake с настоящим persistent focus Harness;
//! виртуальные секунды не являются замером CPU или native event-loop latency.
use egui_host::{Frame, HostApp, Presence, WindowCtl, testing::Harness};
use std::time::Duration;

#[derive(Default)]
struct Probe {
    ui: Vec<(bool, bool, bool, bool)>,
    messages: Vec<(u32, bool)>,
    background: Vec<(bool, bool, Option<bool>)>,
}
impl HostApp for Probe {
    type Msg = u32;
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        self.ui.push(ui.input(|i| {
            (
                frame.focused(),
                i.focused,
                i.raw.focused,
                i.events.is_empty(),
            )
        }));
        ui.label("idle/wake provenance");
    }
    fn on_message(&mut self, value: u32, window: &mut WindowCtl) {
        self.messages.push((value, window.focused()));
    }
    fn background(&mut self, ctx: &egui::Context, window: &mut WindowCtl) {
        self.background
            .push(ctx.input(|i| (window.focused(), i.raw.focused, i.raw.viewport().minimized)));
    }
}
fn counters(h: &Harness<Probe>) -> (u64, u64, u64, u64, u64) {
    let s = h.stats();
    (
        s.frames,
        s.wakes,
        s.posted,
        s.background_runs,
        s.timer_wakes,
    )
}

#[test]
fn no_mouse_idle_and_coalesced_queue_wake_have_correct_focus_provenance() {
    for presence in [Presence::Focused, Presence::Background, Presence::Hidden] {
        let mut h = Harness::new(|_, _, _| Probe::default());
        h.advance(Duration::from_secs(1));
        assert_eq!(h.app().ui.last(), Some(&(true, true, true, true)));
        if presence != Presence::Focused {
            h.set_focused(false);
        }
        if presence == Presence::Hidden {
            h.minimize(true);
        }
        h.advance(Duration::from_secs(1));
        assert_eq!(h.stats().presence, presence);
        if presence == Presence::Background {
            assert_eq!(h.app().ui.last(), Some(&(false, false, false, true)));
        }
        let before_idle = counters(&h);
        h.advance(Duration::from_secs(60));
        assert_eq!(counters(&h), before_idle, "{presence:?}: no idle polling");
        let before_wake = counters(&h);
        let sender = h.sender();
        for value in 0..100 {
            sender.send(value).unwrap();
        }
        h.advance(Duration::from_secs(1));
        assert_eq!(
            h.app().messages,
            (0..100)
                .map(|v| (v, presence == Presence::Focused))
                .collect::<Vec<_>>()
        );
        let after_wake = counters(&h);
        assert_eq!(
            after_wake.1 - before_wake.1,
            1,
            "{presence:?}: one transport wake"
        );
        assert_eq!(
            after_wake.2 - before_wake.2,
            1,
            "{presence:?}: burst coalesced before drain"
        );
        if presence == Presence::Hidden {
            assert_eq!(after_wake.0, before_wake.0);
            assert_eq!(after_wake.3 - before_wake.3, 1);
            assert_eq!(h.app().background.last(), Some(&(false, false, Some(true))));
        } else {
            assert!(after_wake.0 > before_wake.0);
            assert_eq!(after_wake.3, before_wake.3);
        }
        h.advance(Duration::from_secs(60));
        assert_eq!(
            counters(&h),
            after_wake,
            "{presence:?}: returns to idle after data"
        );
    }
}
