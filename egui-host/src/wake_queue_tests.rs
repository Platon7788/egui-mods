//! Оракулы закрытия transport-очереди, без окна и ожиданий.
use super::*;

struct Payload(Option<Box<dyn FnOnce() + Send>>);
impl Drop for Payload {
    fn drop(&mut self) {
        if let Some(callback) = self.0.take() {
            callback();
        }
    }
}

#[test]
fn receiver_drop_releases_payload_outside_lock_and_closes_admission() {
    let state = WakeState::new(Arc::new(|| {}));
    let (sender, inbox) = channel::<Payload>(&state);
    let queue = sender.queue.clone();
    let freed = Arc::new(AtomicBool::new(false));
    let freed_drop = freed.clone();
    sender
        .send(Payload(Some(Box::new(move || {
            assert!(
                queue.try_lock().is_ok(),
                "payload Drop cannot run under queue lock"
            );
            freed_drop.store(true, Ordering::SeqCst);
        }))))
        .unwrap();
    drop(inbox);
    assert!(freed.load(Ordering::SeqCst));
    assert!(
        !state.closed.load(Ordering::Acquire),
        "test receiver flag independently from WakeState"
    );
    assert!(sender.send(Payload(None)).is_err());
}

#[test]
fn sender_blocked_on_queue_cannot_append_after_receiver_closes() {
    let state = WakeState::new(Arc::new(|| {}));
    let (sender, inbox) = channel::<u32>(&state);
    // Приёмник владеет mutex и закрывает admission до того, как producer
    // сможет записать. Producer может пройти внешний atomic check раньше
    // или позже; результат под mutex в обоих случаях одинаков.
    let mut queue = lock(&sender.queue);
    let producer = sender.clone();
    let thread = std::thread::spawn(move || producer.send(7));
    queue.closed = true;
    drop(queue);
    assert!(matches!(thread.join().unwrap(), Err(Closed(7))));
    assert!(inbox.drain().is_empty());
}
