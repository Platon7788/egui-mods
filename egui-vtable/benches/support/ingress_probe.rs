//! Конечный headless burst: lag очереди, cold/steady кадры и editor eviction.
use current_table::{
    CellEditInterruptionReason, ColumnDef, StreamQueue, StreamSendError, StreamSource, TableConfig,
    TableEvents, TableRow, TableState, TableTheme,
};
use egui::Id;
use egui_test_rig::Rig;
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    time::Instant,
};

#[derive(Debug)]
struct Item {
    id: usize,
    sent: Instant,
}
#[derive(Debug)]
struct Row {
    id: usize,
}
impl TableRow for Row {
    fn compare(&self, other: &Self, _: usize) -> std::cmp::Ordering {
        self.id.cmp(&other.id)
    }
    fn matches(&self, needle: &str) -> bool {
        format!("row{}", self.id).contains(needle)
    }
    fn cell(&self, _: usize, out: &mut String) {
        use std::fmt::Write;
        out.clear();
        write!(out, "row{}", self.id).unwrap();
    }
    fn cell_editable(&self, _: usize) -> bool {
        true
    }
}
fn render(rig: &Rig, source: &StreamSource<Row>, state: &mut TableState) -> (TableEvents, u128) {
    let start = Instant::now();
    let mut event = TableEvents::default();
    let output = rig.frame(Vec::new(), |ui| {
        event = current_table::virtual_table_source(
            ui,
            Id::new("ingress"),
            source,
            0,
            &[ColumnDef::new("row").fixed(260.)],
            &TableConfig {
                text_editable: true,
                ..Default::default()
            },
            &TableTheme::default(),
            state,
        );
    });
    drop(output);
    (event, start.elapsed().as_nanos())
}
fn percentile(sorted: &[u128], percent: usize) -> u128 {
    sorted[(sorted.len() * percent).div_ceil(100).saturating_sub(1)]
}
fn probe(capacity: usize, budget: usize, focused: bool) {
    let scene = format!(
        "burst{capacity}-budget{budget}-{}",
        if focused { "focused" } else { "unfocused" }
    );
    let rig = Rig::new([600., 320.]);
    rig.set_focused(focused);
    let wakes = Arc::new(AtomicUsize::new(0));
    let callback = wakes.clone();
    rig.ctx().set_request_repaint_callback(move |_| {
        callback.fetch_add(1, Relaxed);
    });
    let queue = StreamQueue::new(rig.ctx().clone(), capacity);
    let mut source = StreamSource::new(capacity, budget);
    source.push(Row { id: usize::MAX }).unwrap();
    let mut state = TableState::new();
    let (event, cold) = render(&rig, &source, &mut state);
    assert_eq!(event.shown, 1);
    println!("{scene},cold_frame,0,{cold},0,0,0,0");
    for _ in 0..3 {
        render(&rig, &source, &mut state);
    }
    assert!(state.start_editing(0, 0, "retained draft 🦀".into()));
    for _ in 0..3 {
        let (event, _) = render(&rig, &source, &mut state);
        assert!(event.cell_edit_committed.is_none() && event.cell_edit_interrupted.is_none());
    }
    let (_, steady) = render(&rig, &source, &mut state);
    println!("{scene},steady_frame,0,{steady},0,0,0,0");

    let wake_before = wakes.load(Relaxed);
    queue
        .send(Item {
            id: 0,
            sent: Instant::now(),
        })
        .unwrap();
    let first_wake = wakes.load(Relaxed);
    assert!(first_wake - wake_before <= 1);
    for id in 1..capacity {
        queue
            .send(Item {
                id,
                sent: Instant::now(),
            })
            .unwrap();
    }
    assert_eq!(
        wakes.load(Relaxed),
        first_wake,
        "burst должен coalesce wake"
    );
    let rejected = Item {
        id: capacity,
        sent: Instant::now(),
    };
    let rejected_sent = rejected.sent;
    match queue.send(rejected) {
        Err(StreamSendError::Full(item)) => {
            assert_eq!(item.id, capacity);
            assert_eq!(item.sent, rejected_sent);
        }
        other => panic!("ожидался Full с владением: {other:?}"),
    }
    assert_eq!(queue.pending().unwrap(), capacity);
    let mut pending_max = capacity;
    let mut ingress = Vec::with_capacity(budget);
    let mut rows = Vec::with_capacity(budget);
    let mut lag = Vec::with_capacity(capacity);
    let mut delivered = 0;
    let mut frames = 0;
    let mut interruptions = 0;
    while queue.pending().unwrap() > 0 {
        assert!(frames < capacity.div_ceil(budget));
        let start = Instant::now();
        let transferred = queue.drain_into(budget, &mut ingress).unwrap();
        assert!(transferred > 0 && transferred <= budget);
        for item in ingress.drain(..) {
            assert_eq!(item.id, delivered, "каждый принятый id ровно один раз");
            delivered += 1;
            lag.push(item.sent.elapsed().as_nanos());
            rows.push(Row { id: item.id });
        }
        source.push_batch_from(&mut rows).unwrap();
        let (event, _) = render(&rig, &source, &mut state);
        assert!(event.cell_edit_committed.is_none());
        let interrupted = event.cell_edit_interrupted.is_some();
        if let Some(draft) = event.cell_edit_interrupted {
            interruptions += 1;
            assert_eq!(draft.reason, CellEditInterruptionReason::MissingCell);
            assert_eq!(draft.original, format!("row{}", usize::MAX));
            assert_eq!(draft.draft, "retained draft 🦀");
            assert_eq!(draft.key, Some(0));
            assert_eq!(state.take_edit_draft(), Some(draft));
        }
        let elapsed = start.elapsed().as_nanos();
        let pending = queue.pending().unwrap();
        pending_max = pending_max.max(pending);
        assert!(pending_max <= capacity);
        let kind = if interrupted {
            "drain_edit_eviction_frame"
        } else {
            "drain_frame"
        };
        println!("{scene},{kind},{frames},{elapsed},0,0,0,{pending}");
        frames += 1;
    }
    assert_eq!(delivered, capacity);
    assert_eq!(frames, capacity.div_ceil(budget));
    assert_eq!(source.len(), capacity);
    for index in 0..capacity {
        assert_eq!(source.get(index).unwrap().id, index);
    }
    assert_eq!(interruptions, 1);
    let (idle, _) = render(&rig, &source, &mut state);
    assert!(idle.cell_edit_interrupted.is_none() && idle.cell_edit_committed.is_none());
    // Не привязываем callback к каждому request: egui может уже иметь repaint.
    // Но прогресс требует настоящего wake без mouse/keyboard событий.
    assert!(wakes.load(Relaxed) > wake_before);
    lag.sort_unstable();
    println!(
        "{scene},artificial_burst_queue_lag,0,0,{},{},{},{pending_max}",
        percentile(&lag, 50),
        percentile(&lag, 95),
        percentile(&lag, 99)
    );
}
fn main() {
    // Lag включает ожидание вручную исполняемых предыдущих UI кадров.
    // Это не native event-loop latency, real-time throughput или worker benchmark.
    println!("scene,kind,frame,elapsed_ns,lag_p50_ns,lag_p95_ns,lag_p99_ns,pending");
    for focused in [false, true] {
        for (capacity, budget) in [(64, 16), (1024, 128)] {
            probe(capacity, budget, focused);
        }
    }
}
