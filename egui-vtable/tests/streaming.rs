//! StreamSource против простой Vec модели, ingress/wake без input.
use egui_test_rig::Rig;
use egui_vtable::{StreamDrainError, StreamQueue, StreamRefusal, StreamSendError, StreamSource};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
#[test]
fn randomized_fifo_batches_match_vec_and_stable_sequences() {
    for capacity in [1, 2, 7, 128] {
        let mut src = StreamSource::new(capacity, 300);
        let mut model = Vec::new();
        let mut seed = 7u64;
        let mut sequence = 0;
        for round in 0..3000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let count = (seed % 25) as usize;
            let incoming: Vec<_> = (0..count).map(|i| (round * 100 + i) as u64).collect();
            let before = src.len();
            let before_rev = src.revision();
            let batch = src.push_batch(incoming.clone()).unwrap();
            model.extend(incoming);
            if model.len() > capacity {
                model.drain(..model.len() - capacity);
            }
            sequence += count as u64;
            assert_eq!(batch.appended, count);
            assert_eq!(batch.evicted, before + count - model.len());
            assert_eq!(batch.from_revision, before_rev);
            assert_eq!(src.revision(), before_rev + count as u64);
            assert_eq!(src.next_sequence(), sequence);
            assert_eq!(src.first_sequence(), sequence - model.len() as u64);
            assert_eq!(src.len(), model.len());
            for (i, value) in model.iter().enumerate() {
                assert_eq!(src.get(i), Some(value));
                assert_eq!(src.key(i), Some(sequence - model.len() as u64 + i as u64));
            }
            assert!(src.get(model.len()).is_none());
            assert!(src.key(model.len()).is_none());
        }
    }
}
#[test]
fn admission_failure_returns_all_input_and_semantic_mutation_rotates_revision() {
    let mut src = StreamSource::new(2, 2);
    src.push_batch(vec![10, 20]).unwrap();
    let rev = src.revision();
    assert_eq!(
        src.push_batch(vec![1, 2, 3]),
        Err((StreamRefusal::BatchLimit, vec![1, 2, 3]))
    );
    assert_eq!(src.revision(), rev);
    assert_eq!(src.get(0), Some(&10));
    let old_content = src.content_revision();
    *src.get_mut(0).unwrap() = 11;
    assert_eq!(src.content_revision(), old_content + 1);
    let old_id = src.source_id();
    src.clear();
    assert_ne!(src.source_id(), old_id);
    assert_eq!(src.first_sequence(), 0);
    assert_eq!(src.next_sequence(), 0);
    assert!(src.is_empty());
}
#[test]
fn panic_in_evicted_drop_keeps_source_window_and_retained_payload_consistent() {
    struct Item(bool);
    impl Drop for Item {
        fn drop(&mut self) {
            if self.0 {
                self.0 = false;
                panic!("test drop");
            }
        }
    }
    let mut src = StreamSource::new(1, 2);
    assert!(src.push(Item(true)).is_ok());
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = src.push(Item(false));
    }));
    assert!(result.is_err());
    assert_eq!(src.len(), 1);
    assert_eq!(src.first_sequence(), 1);
    assert_eq!(src.next_sequence(), 2);
    assert!(!src.get(0).unwrap().0);
}
#[test]
fn bounded_queue_wakes_without_mouse_and_finishes_idle() {
    let rig = Rig::new([300., 100.]).warmed_up();
    rig.settle(8, |ui| {
        ui.label("ready");
    });
    rig.set_focused(false);
    rig.settle(8, |ui| {
        ui.label("ready");
    });
    let wakes = Arc::new(AtomicUsize::new(0));
    let observe = wakes.clone();
    rig.ctx().set_request_repaint_callback(move |_| {
        observe.fetch_add(1, Ordering::Relaxed);
    });
    let queue = StreamQueue::new(rig.ctx().clone(), 3);
    let producer = queue.clone();
    std::thread::spawn(move || {
        producer.send(10).unwrap();
        producer.send(20).unwrap();
        producer.send(30).unwrap();
    })
    .join()
    .unwrap();
    assert!(wakes.load(Ordering::Relaxed) > 0);
    assert!(matches!(queue.send(40), Err(StreamSendError::Full(40))));
    let mut output = Vec::new();
    assert_eq!(
        queue.drain_into(0, &mut output),
        Err(StreamDrainError::ZeroBudget)
    );
    assert_eq!(queue.drain_into(2, &mut output), Ok(2));
    assert_eq!(queue.pending(), Ok(1));
    assert_eq!(queue.drain_into(2, &mut output), Ok(1));
    assert_eq!(output, [10, 20, 30]);
    assert_eq!(queue.pending(), Ok(0));
    let mut src = StreamSource::new(8, 8);
    src.push_batch(output).unwrap();
    let show = |ui: &mut egui::Ui| {
        ui.label(format!("received {}", src.len()));
    };
    assert!(rig.frame(vec![], show).has_text("received 3"));
    rig.settle(8, show);
    assert_eq!(
        rig.frame(vec![], show).repaint_delay(),
        std::time::Duration::MAX
    );
}
