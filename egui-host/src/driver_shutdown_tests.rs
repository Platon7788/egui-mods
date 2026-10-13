//! Очередь сообщений при выходе: payload освобождаются, порядок FIFO.
use super::*;
use crate::wake::channel;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Payload(Arc<AtomicUsize>);
impl Drop for Payload {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
#[derive(Default)]
struct App {
    delivered: usize,
}
impl HostApp for App {
    type Msg = Payload;
    fn ui(&mut self, _: &mut egui::Ui, _: &mut Frame) {}
    fn on_message(&mut self, _: Payload, _: &mut WindowCtl) {
        self.delivered += 1;
    }
}
#[test]
fn normal_exit_releases_undelivered_payloads_with_external_sender_alive() {
    let wake = WakeState::new(Arc::new(|| {}));
    let (sender, inbox) = channel(&wake);
    let mut d = Driver::new(
        egui::Context::default(),
        wake,
        inbox,
        &PacingConfig::default(),
    );
    d.set_app(Box::<App>::default(), Instant::now());
    let drops = Arc::new(AtomicUsize::new(0));
    for _ in 0..100 {
        assert!(sender.send(Payload(drops.clone())).is_ok());
    }
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    let app = d.exit().unwrap();
    assert_eq!(
        app.delivered, 0,
        "shutdown does not invoke undelivered callbacks"
    );
    assert_eq!(
        drops.load(Ordering::SeqCst),
        100,
        "external Sender cannot retain orphan payloads"
    );
    let rejected = sender.send(Payload(drops.clone()));
    assert!(rejected.is_err(), "admission remains closed");
    assert_eq!(
        drops.load(Ordering::SeqCst),
        100,
        "Closed returns caller ownership"
    );
    drop(rejected);
    assert_eq!(drops.load(Ordering::SeqCst), 101);
    assert!(d.exit().is_none(), "idempotent exit");
}

#[test]
fn exit_releases_tail_after_partial_storm_delivery_with_sender_alive() {
    let wake = WakeState::new(Arc::new(|| {}));
    let (sender, inbox) = channel(&wake);
    let mut driver = Driver::new(
        egui::Context::default(),
        wake,
        inbox,
        &PacingConfig::default(),
    );
    let now = Instant::now();
    driver.set_app(Box::<App>::default(), now);
    let drops = Arc::new(AtomicUsize::new(0));
    for _ in 0..1000 {
        sender.send(Payload(Arc::clone(&drops))).ok().unwrap();
    }
    driver.on_wake(now);
    let delivered = driver.app().unwrap().delivered;
    assert!((1..=256).contains(&delivered));
    assert_eq!(drops.load(Ordering::SeqCst), delivered);
    let app = driver.exit().unwrap();
    assert_eq!(app.delivered, delivered);
    assert_eq!(drops.load(Ordering::SeqCst), 1000);
}
