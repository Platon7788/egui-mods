//! Конкурентный ingress сохраняет владение и порядок каждого producer.
use egui_test_rig::Rig;
use egui_vtable::{StreamQueue, StreamSendError, StreamSource};
use std::sync::{
    Arc, Barrier,
    atomic::{AtomicUsize, Ordering},
};

#[test]
fn concurrent_producers_and_bounded_drains_deliver_each_item_once() {
    const PRODUCERS: usize = 4;
    const ITEMS: usize = 500;
    let queue = StreamQueue::new(egui::Context::default(), 7);
    let barrier = Arc::new(Barrier::new(PRODUCERS + 1));
    let finished = Arc::new(AtomicUsize::new(0));
    let handles: Vec<_> = (0..PRODUCERS)
        .map(|producer| {
            let queue = queue.clone();
            let barrier = barrier.clone();
            let finished = finished.clone();
            std::thread::spawn(move || {
                barrier.wait();
                for sequence in 0..ITEMS {
                    let mut item = (producer, sequence);
                    loop {
                        match queue.send(item) {
                            Ok(()) => break,
                            Err(StreamSendError::Full(returned)) => {
                                item = returned;
                                std::thread::yield_now();
                            }
                            Err(StreamSendError::Poisoned(_)) => panic!("очередь отравлена"),
                        }
                    }
                }
                finished.fetch_add(1, Ordering::Release);
            })
        })
        .collect();
    barrier.wait();
    let mut output = Vec::new();
    while finished.load(Ordering::Acquire) != PRODUCERS || queue.pending().unwrap() != 0 {
        assert!(queue.drain_into(3, &mut output).unwrap() <= 3);
        std::thread::yield_now();
    }
    for handle in handles {
        handle.join().unwrap();
    }
    assert_eq!(output.len(), PRODUCERS * ITEMS);
    let mut expected = [0; PRODUCERS];
    for (producer, sequence) in output {
        assert_eq!(sequence, expected[producer], "FIFO каждого producer");
        expected[producer] += 1;
    }
    assert_eq!(expected, [ITEMS; PRODUCERS]);
    assert_eq!(queue.pending(), Ok(0));
}

struct Owned {
    drops: Arc<AtomicUsize>,
}
impl Drop for Owned {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn refused_items_and_queue_clones_keep_unambiguous_ownership() {
    let drops = Arc::new(AtomicUsize::new(0));
    let item = || Owned {
        drops: drops.clone(),
    };
    let queue = StreamQueue::new(egui::Context::default(), 1);
    assert!(queue.send(item()).is_ok());
    let refused = match queue.send(item()) {
        Err(StreamSendError::Full(value)) => value,
        _ => panic!("полная очередь обязана вернуть item"),
    };
    assert_eq!(drops.load(Ordering::Relaxed), 0);
    drop(refused);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    let clone = queue.clone();
    drop(queue);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    let mut output = vec![item()];
    assert_eq!(clone.drain_into(1, &mut output), Ok(1));
    assert_eq!(output.len(), 2);
    drop(clone);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    drop(output);
    assert_eq!(drops.load(Ordering::Relaxed), 3);
}

#[test]
fn clear_publishes_empty_epoch_before_panicking_old_drop() {
    struct PanicsOnce(bool);
    impl Drop for PanicsOnce {
        fn drop(&mut self) {
            if self.0 {
                self.0 = false;
                panic!("паника старого payload");
            }
        }
    }
    let mut source = StreamSource::new(2, 2);
    assert!(source.push(PanicsOnce(true)).is_ok());
    let old_id = source.source_id();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| source.clear()));
    assert!(result.is_err());
    assert_ne!(source.source_id(), old_id);
    assert!(source.is_empty());
    assert_eq!(source.first_sequence(), 0);
    assert_eq!(source.next_sequence(), 0);
    assert_eq!(source.revision(), 0);
    assert!(source.push(PanicsOnce(false)).is_ok());
    assert_eq!(source.key(0), Some(0));
}

#[test]
fn remaining_ingress_schedules_each_frame_and_empty_queue_rearms() {
    let rig = Rig::new([300., 100.]).warmed_up();
    let queue = StreamQueue::new(rig.ctx().clone(), 4);
    let mut received = Vec::new();
    rig.set_focused(false);
    rig.settle(8, |ui| {
        ui.label("stream");
    });
    for item in 0..4 {
        queue.send(item).unwrap();
    }
    for remaining in (1..4).rev() {
        let frame = rig.frame(vec![], |ui| {
            assert_eq!(queue.drain_into(1, &mut received), Ok(1));
            ui.label("stream");
        });
        assert_eq!(queue.pending(), Ok(remaining));
        assert_eq!(frame.repaint_delay(), std::time::Duration::ZERO);
    }
    rig.frame(vec![], |ui| {
        assert_eq!(queue.drain_into(1, &mut received), Ok(1));
        ui.label("stream");
    });
    assert_eq!(received, [0, 1, 2, 3]);
    rig.settle(8, |ui| {
        ui.label("stream");
    });
    assert_eq!(
        rig.frame(vec![], |ui| {
            ui.label("stream");
        })
        .repaint_delay(),
        std::time::Duration::MAX
    );
    queue.send(4).unwrap();
    let frame = rig.frame(vec![], |ui| {
        assert_eq!(queue.drain_into(1, &mut received), Ok(1));
        ui.label("stream");
    });
    assert_eq!(received, [0, 1, 2, 3, 4]);
    assert_eq!(frame.repaint_delay(), std::time::Duration::ZERO);
}
