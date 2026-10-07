//! Изолированный headless pilot: виртуальная подача не доказывает native/network rate.
#![deny(unsafe_code)]
use current_table::{
    ColumnDef, StreamQueue, StreamSource, TableConfig, TableRowCtx, TableState, TableTheme,
    virtual_table_source_with,
};
use egui_test_rig::Rig;
use std::{
    cell::Cell,
    cmp::Ordering,
    fmt::Write,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering as AtomicOrdering},
    },
    time::Instant,
};

const QUEUE: usize = 1024;
const PER_TAB_BUDGET: usize = 64;
const TICKS: usize = 600;

// Размер измеряется в отчёте; None не выделяет payload и не моделирует его расходы.
#[derive(Debug)]
struct PacketRow {
    sequence: u64,
    bytes: u32,
    protocol: u16,
    flags: u16,
    payload: Option<Box<Payload>>,
}
#[derive(Debug, Default)]
struct Ownership {
    created: AtomicU64,
    dropped: AtomicU64,
}
#[derive(Debug)]
struct Payload {
    bytes: Box<[u8]>,
    owners: Arc<Ownership>,
}
impl Drop for Payload {
    fn drop(&mut self) {
        self.owners.dropped.fetch_add(1, AtomicOrdering::Relaxed);
    }
}
impl PacketRow {
    fn new(sequence: u64, payload_bytes: usize, owners: &Arc<Ownership>) -> Self {
        let payload = (payload_bytes > 0).then(|| {
            owners.created.fetch_add(1, AtomicOrdering::Relaxed);
            Box::new(Payload {
                bytes: vec![(sequence % 251) as u8; payload_bytes].into_boxed_slice(),
                owners: owners.clone(),
            })
        });
        Self {
            sequence,
            bytes: if payload_bytes == 0 {
                (sequence % 1500) as u32
            } else {
                payload_bytes as u32
            },
            protocol: (sequence % 3) as u16,
            flags: (sequence % 2) as u16,
            payload,
        }
    }
}
#[derive(Default)]
struct Callbacks {
    cells: Cell<u64>,
    matches: Cell<u64>,
    compares: Cell<u64>,
}
impl Callbacks {
    fn reset(&self) {
        self.cells.set(0);
        self.matches.set(0);
        self.compares.set(0);
    }
    fn counts(&self) -> [u64; 3] {
        [self.cells.get(), self.matches.get(), self.compares.get()]
    }
}
impl TableRowCtx<Callbacks> for PacketRow {
    fn cell(&self, ctx: &Callbacks, col: usize, out: &mut String) {
        ctx.cells.set(ctx.cells.get() + 1);
        out.clear();
        match col {
            0 => write!(out, "{}", self.sequence).unwrap(),
            1 => out.push_str(if self.flags == 0 { "RX" } else { "TX" }),
            2 => {
                write!(out, "P{}", self.protocol).unwrap();
                if let Some(payload) = &self.payload {
                    for byte in payload.bytes.iter().take(32) {
                        write!(out, " {byte:02X}").unwrap();
                    }
                }
            }
            3 => write!(out, "{}", self.bytes).unwrap(),
            _ => {}
        }
    }
    fn matches(&self, ctx: &Callbacks, needle: &str) -> bool {
        ctx.matches.set(ctx.matches.get() + 1);
        needle == "even" && self.sequence.is_multiple_of(2)
    }
    fn compare(&self, ctx: &Callbacks, other: &Self, _: usize) -> Ordering {
        ctx.compares.set(ctx.compares.get() + 1);
        self.bytes
            .cmp(&other.bytes)
            .then(self.sequence.cmp(&other.sequence))
    }
}
struct Tab {
    source: StreamSource<PacketRow>,
    queue: StreamQueue<PacketRow>,
    scratch: Vec<PacketRow>,
    state: TableState,
    callbacks: Callbacks,
    next: u64,
    offered: u64,
    accepted: u64,
    capacity: usize,
    payload_bytes: usize,
    owners: Arc<Ownership>,
}
impl Tab {
    fn new(rig: &Rig, capacity: usize, payload_bytes: usize) -> Self {
        let owners = Arc::new(Ownership::default());
        let mut source = StreamSource::new(capacity, capacity.max(PER_TAB_BUDGET));
        source
            .push_batch(
                (0..capacity as u64)
                    .map(|sequence| PacketRow::new(sequence, payload_bytes, &owners))
                    .collect(),
            )
            .unwrap();
        Self {
            source,
            queue: StreamQueue::new(rig.ctx().clone(), QUEUE),
            scratch: Vec::with_capacity(PER_TAB_BUDGET),
            state: TableState::new(),
            callbacks: Callbacks::default(),
            next: capacity as u64,
            offered: 0,
            accepted: 0,
            capacity,
            payload_bytes,
            owners,
        }
    }
    fn offer(&mut self, count: usize) {
        for _ in 0..count {
            self.offered += 1;
            self.queue
                .send(PacketRow::new(self.next, self.payload_bytes, &self.owners))
                .expect("без overflow в данной сцене");
            self.accepted += 1;
            self.next += 1;
        }
    }
    fn verify(&self) {
        assert_eq!(self.source.len(), self.capacity);
        assert_eq!(self.source.next_sequence(), self.next);
        assert_eq!(
            self.source.first_sequence(),
            self.next - self.capacity as u64
        );
        assert_eq!(self.queue.pending().unwrap(), 0);
        assert!(self.scratch.is_empty());
        assert_eq!(self.offered, self.accepted);
        for index in 0..self.capacity {
            let row = self.source.get(index).unwrap();
            let sequence = self.next - self.capacity as u64 + index as u64;
            assert_eq!(row.sequence, sequence);
            assert_eq!(row.protocol, (sequence % 3) as u16);
            assert_eq!(row.flags, (sequence % 2) as u16);
            if self.payload_bytes == 0 {
                assert_eq!(row.bytes, (sequence % 1500) as u32);
                assert!(row.payload.is_none());
            } else {
                assert_eq!(row.bytes as usize, self.payload_bytes);
                let payload = row.payload.as_ref().unwrap();
                assert_eq!(payload.bytes.len(), self.payload_bytes);
                assert_eq!(payload.bytes[0], (sequence % 251) as u8);
                assert_eq!(*payload.bytes.last().unwrap(), (sequence % 251) as u8);
            }
        }
        let created = self.owners.created.load(AtomicOrdering::Relaxed);
        let dropped = self.owners.dropped.load(AtomicOrdering::Relaxed);
        assert_eq!(
            created - dropped,
            if self.payload_bytes == 0 {
                0
            } else {
                self.capacity as u64
            }
        );
    }
}
fn render(rig: &Rig, tab: &mut Tab, tab_id: usize, cols: &[ColumnDef]) {
    drop(rig.frame(vec![], |ui| {
        // rows_version остаётся постоянным: StreamSource сертификат описывает append/eviction.
        let _ = virtual_table_source_with(
            ui,
            egui::Id::new(("scale", tab_id)),
            &tab.source,
            &tab.callbacks,
            0,
            cols,
            &TableConfig::default(),
            &TableTheme::default(),
            &mut tab.state,
        );
    }));
}
fn tick(rig: &Rig, tabs: &mut [Tab], tick: usize, ingest: bool, cols: &[ColumnDef]) {
    if ingest {
        // За каждые три виртуальных 60 Hz tick: 16+17+17 = 50 пакетов/таб.
        let count = if tick.is_multiple_of(3) { 16 } else { 17 };
        for tab in tabs.iter_mut() {
            tab.offer(count);
        }
        let mut remaining = tabs.len().checked_mul(PER_TAB_BUDGET).unwrap();
        for tab in tabs.iter_mut() {
            let budget = PER_TAB_BUDGET.min(remaining);
            assert!(budget > 0);
            let drained = tab.queue.drain_into(budget, &mut tab.scratch).unwrap();
            remaining -= drained;
            tab.source.push_batch_from(&mut tab.scratch).unwrap();
        }
    }
    // Все скрытые источники обслужены; единственный widget принадлежит tab0.
    render(rig, &mut tabs[0], 0, cols);
}
fn summary(
    tabs: usize,
    capacity: usize,
    payload_bytes: usize,
    phase: &str,
    mut samples: Vec<u128>,
    callbacks: [u64; 3],
) {
    samples.sort_unstable();
    let percentile = |n: usize| samples[(samples.len() * n).div_ceil(100).saturating_sub(1)];
    println!(
        "{tabs},{capacity},{payload_bytes},{phase},{},{},{},{},{},{},{},{}",
        samples.len(),
        percentile(50),
        percentile(95),
        percentile(99),
        samples.last().unwrap(),
        callbacks[0],
        callbacks[1],
        callbacks[2]
    );
}
fn scenario(tab_count: usize, capacity: usize, payload_bytes: usize) {
    let rig = Rig::new([800.0, 480.0]);
    let cols = [
        ColumnDef::new("Time (synthetic)").fixed(140.0),
        ColumnDef::new("Direction").fixed(70.0),
        ColumnDef::new("Data (32-byte preview)").stretch(1.0),
        ColumnDef::new("Size").fixed(90.0),
    ];
    let seed_started = Instant::now();
    let mut tabs: Vec<_> = (0..tab_count)
        .map(|_| Tab::new(&rig, capacity, payload_bytes))
        .collect();
    let seed_ns = seed_started.elapsed().as_nanos();
    // Привязать state без show: identity index не вызывает callbacks и не рисует скрытые табы.
    for tab in &mut tabs {
        assert_eq!(
            tab.state
                .filtered_len_source_with(&tab.source, &tab.callbacks, 0, &cols),
            capacity
        );
        tab.state.replace_selection([0, capacity - 1]);
    }
    for _ in 0..3 {
        render(&rig, &mut tabs[0], 0, &cols);
    }
    for tab in &tabs {
        tab.callbacks.reset();
    }
    let mut samples = Vec::with_capacity(TICKS);
    for index in 0..TICKS {
        let started = Instant::now();
        tick(&rig, &mut tabs, index, true, &cols);
        samples.push(started.elapsed().as_nanos());
    }
    summary(
        tab_count,
        capacity,
        payload_bytes,
        "active_identity",
        samples,
        tabs[0].callbacks.counts(),
    );
    eprintln!(
        "SEED tabs={tab_count} capacity={capacity} payload_bytes={payload_bytes} ns={seed_ns} row_bytes={} retained_rows={} virtual_seconds=10 offered_per_tab=10000 queue_capacity={QUEUE} per_tab_budget={PER_TAB_BUDGET} total_guard={}",
        size_of::<PacketRow>(),
        tab_count * capacity,
        tab_count * PER_TAB_BUDGET
    );
    for tab in tabs.iter().skip(1) {
        assert_eq!(
            tab.callbacks.counts(),
            [0; 3],
            "скрытая таба вызвала row callback"
        );
    }
    for (index, tab) in tabs.iter_mut().enumerate() {
        tab.verify();
        assert_eq!(tab.offered, 10_000);
        // Возврат скрытой табы: skipped batches синхронизируются один раз.
        render(&rig, tab, index, &cols);
        let selected: Vec<_> = tab.state.selected().collect();
        if capacity > 10_000 {
            assert_eq!(selected, [capacity - 1 - 10_000]);
            assert_eq!(
                tab.source.get(selected[0]).unwrap().sequence,
                capacity as u64 - 1
            );
        } else {
            assert!(selected.is_empty());
        }
    }
    for (phase, filter, sort, active) in [
        ("idle_identity", "", None, false),
        ("idle_filter", "even", None, false),
        ("active_filter", "even", None, true),
        ("idle_sorted", "", Some((3, true)), false),
        ("active_sorted", "", Some((3, true)), true),
    ] {
        tabs[0].state.set_filter(filter);
        tabs[0].state.set_sort(sort);
        // Первичная перестройка фильтра/сортировки измеряется отдельно, не прячется в idle.
        tabs[0].callbacks.reset();
        let started = Instant::now();
        render(&rig, &mut tabs[0], 0, &cols);
        summary(
            tab_count,
            capacity,
            payload_bytes,
            &format!("{phase}_prepare"),
            vec![started.elapsed().as_nanos()],
            tabs[0].callbacks.counts(),
        );
        for tab in &tabs {
            tab.callbacks.reset();
        }
        let mut samples = Vec::with_capacity(60);
        for index in 0..60 {
            let started = Instant::now();
            tick(&rig, &mut tabs, index, active, &cols);
            samples.push(started.elapsed().as_nanos());
        }
        summary(
            tab_count,
            capacity,
            payload_bytes,
            phase,
            samples,
            tabs[0].callbacks.counts(),
        );
        let counts = tabs[0].callbacks.counts();
        if !active {
            assert_eq!(
                [counts[1], counts[2]],
                [0, 0],
                "idle выполняет filter/sort callbacks"
            );
        }
        if active && filter == "even" {
            assert_eq!(
                counts[1],
                (20 * (16.min(capacity) + 2 * 17.min(capacity))) as u64,
                "FIFO filter должен проверить только новый retained tail"
            );
        }
        if active && sort.is_some() && capacity > 1 {
            assert!(counts[2] > 0, "active sort не пересобран");
        }
        for tab in tabs.iter().skip(1) {
            assert_eq!(tab.callbacks.counts(), [0; 3]);
        }
        for tab in &tabs {
            tab.verify();
        }
    }
    eprintln!(
        "ORACLE_PASS tabs={tab_count} capacity={capacity} payload_bytes={payload_bytes} hidden_callbacks=0 fifo_all_rows=verified selection_catchup=verified evicted_selection=removed"
    );
    let ledgers: Vec<_> = tabs.iter().map(|tab| tab.owners.clone()).collect();
    drop(tabs);
    for ledger in ledgers {
        assert_eq!(
            ledger.created.load(AtomicOrdering::Relaxed),
            ledger.dropped.load(AtomicOrdering::Relaxed),
            "payload owner не освобождён после tab drop"
        );
    }
    eprintln!(
        "DROP_PASS tabs={tab_count} capacity={capacity} payload_bytes={payload_bytes} owned_payloads_all_released=true"
    );
}
fn main() {
    println!(
        "tabs,capacity,payload_bytes,phase,samples,p50_ns,p95_ns,p99_ns,observed_worst_ns,cell_calls,match_calls,compare_calls"
    );
    let mut tabs = None;
    let mut capacity = None;
    let mut payload_bytes = 0;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let value = args
            .next()
            .expect("параметр требует значение")
            .parse::<usize>()
            .expect("целое значение");
        match arg.as_str() {
            "--tabs" => tabs = Some(value),
            "--capacity" => capacity = Some(value),
            "--payload-bytes" => payload_bytes = value,
            _ => panic!("неизвестный параметр {arg}"),
        }
    }
    assert!(payload_bytes <= 65_536);
    assert!(
        payload_bytes == 0 || (tabs.is_some() && capacity.is_some()),
        "payload run требует явных tabs/capacity после оценки памяти"
    );
    let counts = tabs.map_or_else(
        || vec![1],
        |n| {
            assert!((1..=100).contains(&n));
            vec![n]
        },
    );
    let capacities = capacity.map_or_else(
        || vec![22_000, 100_000],
        |n| {
            assert!((1..=100_000).contains(&n));
            vec![n]
        },
    );
    for cap in capacities {
        for &count in &counts {
            scenario(count, cap, payload_bytes);
        }
    }
}
