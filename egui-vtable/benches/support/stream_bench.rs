//! Whole-frame FIFO против корректной materialized-slice ветки того же renderer.
#![deny(unsafe_code)]
use current_table::{
    ColumnDef, StreamQueue, StreamSource, TableConfig, TableRow, TableState, TableTheme,
};
use egui::Id;
use egui_mods_core::RingBuffer;
use egui_test_rig::{FrameOutput, Rig};
use std::{hint::black_box, sync::Arc, time::Instant};

mod allocation {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::Relaxed};
    // Включается один раз до первого Context; выключается до teardown main.
    static MEMORY: AtomicBool = AtomicBool::new(false);
    static LIVE: AtomicI64 = AtomicI64::new(0);
    static ENABLED: AtomicBool = AtomicBool::new(false);
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static BYTES: AtomicU64 = AtomicU64::new(0);
    struct Counter;
    #[global_allocator]
    static GLOBAL: Counter = Counter;
    fn record(bytes: usize) {
        if ENABLED.load(Relaxed) {
            CALLS.fetch_add(1, Relaxed);
            BYTES.fetch_add(bytes as u64, Relaxed);
        }
    }
    // SAFETY: аргументы, ownership и alignment без изменений передаются System.
    // Счётчики не аллоцируют; освобождение всегда выполняет исходный allocator.
    #[allow(unsafe_code)]
    unsafe impl GlobalAlloc for Counter {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            record(layout.size());
            let ptr = unsafe { System.alloc(layout) };
            if !ptr.is_null() && MEMORY.load(Relaxed) {
                LIVE.fetch_add(layout.size() as i64, Relaxed);
            }
            ptr
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            record(layout.size());
            let ptr = unsafe { System.alloc_zeroed(layout) };
            if !ptr.is_null() && MEMORY.load(Relaxed) {
                LIVE.fetch_add(layout.size() as i64, Relaxed);
            }
            ptr
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            if MEMORY.load(Relaxed) {
                LIVE.fetch_sub(layout.size() as i64, Relaxed);
            }
            unsafe { System.dealloc(ptr, layout) }
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            record(size);
            let result = unsafe { System.realloc(ptr, layout, size) };
            // При отказе прежний блок остаётся жив: ledger не меняется.
            if !result.is_null() && MEMORY.load(Relaxed) {
                LIVE.fetch_add(size as i64 - layout.size() as i64, Relaxed);
            }
            result
        }
    }
    pub fn memory_start() {
        assert!(!MEMORY.swap(true, Relaxed));
    }
    pub fn live() -> i64 {
        LIVE.load(Relaxed)
    }
    pub fn memory_finish() {
        MEMORY.store(false, Relaxed);
    }
    pub fn start() {
        CALLS.store(0, Relaxed);
        BYTES.store(0, Relaxed);
        ENABLED.store(true, Relaxed);
    }
    pub fn finish() -> (u64, u64) {
        ENABLED.store(false, Relaxed);
        (CALLS.load(Relaxed), BYTES.load(Relaxed))
    }
}

#[derive(Clone, Debug)]
struct Row {
    id: u64,
    text: Arc<str>,
}
impl TableRow for Row {
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        if col == 0 {
            use std::fmt::Write;
            write!(out, "{}", self.id).unwrap();
        } else {
            out.push_str(&self.text);
        }
    }
    fn compare(&self, rhs: &Self, _: usize) -> std::cmp::Ordering {
        self.id.cmp(&rhs.id)
    }
    fn matches(&self, _: &str) -> bool {
        self.id.is_multiple_of(2)
    }
    fn key(&self) -> Option<u64> {
        Some(self.id)
    }
}

#[derive(Clone, Copy)]
struct Scene {
    capacity: usize,
    batch: usize,
    focused: bool,
    mode: &'static str,
}
impl Scene {
    fn name(self) -> String {
        format!(
            "c{}-b{}-{}-{}",
            self.capacity,
            self.batch,
            if self.focused { "focused" } else { "unfocused" },
            self.mode
        )
    }
}
fn scenes() -> Vec<Scene> {
    let mut result = Vec::new();
    for capacity in [100_000, 1_000_000] {
        for batch in [1_667, 8_333, 16_667] {
            for focused in [false, true] {
                result.push(Scene {
                    capacity,
                    batch,
                    focused,
                    mode: "short",
                });
            }
        }
    }
    for mode in ["filtered", "sorted", "long"] {
        for focused in [false, true] {
            result.push(Scene {
                capacity: 100_000,
                batch: 1_667,
                focused,
                mode,
            });
        }
    }
    // Bulk — отдельная нагрузка: remap материализованного selection включён в кадр.
    result.push(Scene {
        capacity: 100_000,
        batch: 8_333,
        focused: true,
        mode: "bulk",
    });
    result
}

enum Storage {
    Fifo(StreamSource<Row>),
    Slice {
        ring: RingBuffer<Row>,
        snapshot: Vec<Row>,
        revision: u64,
    },
}
struct Arm {
    scene: Scene,
    storage: Storage,
    rig: Rig,
    queue: StreamQueue<Row>,
    state: TableState,
    ingress: Vec<Row>,
    next: u64,
    text: Arc<str>,
    cols: [ColumnDef; 2],
    cfg: TableConfig,
    theme: TableTheme,
    selected_keys: Vec<u64>,
}
impl Arm {
    fn new(scene: Scene, fifo: bool) -> Self {
        let text: Arc<str> = if scene.mode == "long" {
            "профиль::нагрузка 🦀 日本語 ".repeat(100).into()
        } else {
            Arc::from("профиль::нагрузка 🦀")
        };
        let rows = (0..scene.capacity as u64).map(|id| Row {
            id,
            text: text.clone(),
        });
        let storage = if fifo {
            let mut source = StreamSource::new(scene.capacity, scene.capacity.max(scene.batch));
            source.push_batch(rows.collect()).unwrap();
            Storage::Fifo(source)
        } else {
            let mut ring = RingBuffer::new(scene.capacity);
            for row in rows {
                ring.push(row);
            }
            let snapshot = ring.iter().cloned().collect();
            Storage::Slice {
                ring,
                snapshot,
                revision: 0,
            }
        };
        let rig = Rig::new([800., 500.]).warmed_up();
        rig.set_focused(scene.focused);
        let queue = StreamQueue::new(rig.ctx().clone(), scene.batch);
        let mut state = TableState::new();
        if scene.mode == "filtered" {
            state.set_filter("even");
        }
        if scene.mode == "sorted" {
            state.set_sort(Some((0, false)));
        }
        let mut arm = Self {
            scene,
            storage,
            rig,
            queue,
            state,
            ingress: Vec::with_capacity(scene.batch),
            next: scene.capacity as u64,
            text,
            cols: [
                ColumnDef::new("Id").fixed(90.),
                ColumnDef::new("Name").stretch(1.),
            ],
            cfg: TableConfig::default(),
            theme: TableTheme::default(),
            selected_keys: Vec::new(),
        };
        // Первичное построение, font atlas и фокус — вне steady-state замера.
        for _ in 0..3 {
            drop(arm.render());
        }
        if scene.focused {
            arm.rig
                .ctx()
                .memory_mut(|m| m.request_focus(Id::new("stream-bench")));
        }
        let indices = if scene.mode == "bulk" {
            (0..scene.capacity).collect::<Vec<_>>()
        } else {
            vec![scene.capacity / 2, scene.capacity - 1]
        };
        arm.selected_keys = indices.iter().map(|&i| i as u64).collect();
        arm.state.replace_selection(indices);
        for _ in 0..3 {
            drop(arm.render());
        }
        arm
    }
    fn render(&mut self) -> FrameOutput {
        let mut shown = 0;
        let output = self.rig.frame(Vec::new(), |ui| {
            shown = match &self.storage {
                Storage::Fifo(source) => {
                    current_table::virtual_table_source(
                        ui,
                        Id::new("stream-bench"),
                        source,
                        0,
                        &self.cols,
                        &self.cfg,
                        &self.theme,
                        &mut self.state,
                    )
                    .shown
                }
                Storage::Slice {
                    snapshot, revision, ..
                } => {
                    current_table::virtual_table(
                        ui,
                        Id::new("stream-bench"),
                        snapshot,
                        *revision,
                        &self.cols,
                        &self.cfg,
                        &self.theme,
                        &mut self.state,
                    )
                    .shown
                }
            };
        });
        let expected = if self.scene.mode == "filtered" {
            // capacity чётная, поэтому чётных sequence всегда ровно половина.
            self.scene.capacity / 2
        } else {
            self.scene.capacity
        };
        assert_eq!(black_box(shown), expected);
        output
    }
    fn advance(&mut self) -> FrameOutput {
        for id in self.next..self.next + self.scene.batch as u64 {
            self.queue
                .send(Row {
                    id,
                    text: self.text.clone(),
                })
                .unwrap();
        }
        // Одинаковый bounded ingress протокол обеих ветвей: send/coalesced wake
        // и перенос в reusable Vec входят в whole-frame CPU/traffic интервал.
        assert_eq!(
            self.queue
                .drain_into(self.scene.batch, &mut self.ingress)
                .unwrap(),
            self.scene.batch
        );
        self.next += self.scene.batch as u64;
        match &mut self.storage {
            Storage::Fifo(source) => {
                source.push_batch_from(&mut self.ingress).unwrap();
            }
            Storage::Slice {
                ring,
                snapshot,
                revision,
            } => {
                // Reference обязан сохранять объект верхней строки, а не только
                // selection. view() здесь читается только для уже mapped sort/filter:
                // identity иначе материализовал бы лишние N индексов для capture.
                let old_scroll = self.state.scroll_row_debug();
                let mapped = matches!(self.scene.mode, "sorted" | "filtered");
                let old_top = mapped
                    .then(|| self.state.view().get(old_scroll.floor() as usize).copied())
                    .flatten();
                for row in self.ingress.drain(..) {
                    ring.push(row);
                }
                let evicted = self.scene.batch;
                self.state.remap_selection(|i| i.checked_sub(evicted));
                // Явный host contract: новый slice snapshot имеет новую версию.
                *revision += 1;
                *snapshot = ring.iter().cloned().collect();
                if mapped {
                    if let Some(anchor) = old_top.and_then(|i| i.checked_sub(evicted)) {
                        // Полный корректный fallback по новому snapshot; lookup по
                        // rebuilt view входит в измерение reference adapter.
                        self.state.filtered_len(snapshot, *revision, &self.cols);
                        if let Some(pos) = self.state.view().iter().position(|&i| i == anchor) {
                            self.state
                                .set_scroll_row_debug(pos as f64 + old_scroll.fract());
                        } else {
                            self.state.set_scroll_row_debug(old_scroll.fract());
                        }
                    } else {
                        // Filter-only FIFO теряет весь прежний visible prefix;
                        // sorted fallback при удалении anchor сохраняет прежнюю
                        // display позицию и затем клампится общей геометрией.
                        self.state
                            .set_scroll_row_debug(if self.scene.mode == "sorted" {
                                old_scroll
                            } else {
                                old_scroll.fract()
                            });
                    }
                } else {
                    // Снимаем только целые удалённые строки над top. Даже когда
                    // сам top вытеснен, дробный внутристрочный offset сохраняется.
                    let above = evicted.min(old_scroll.floor() as usize);
                    self.state
                        .set_scroll_row_debug((old_scroll - above as f64).max(0.0));
                }
            }
        }
        self.render()
    }
    fn step(&mut self) {
        drop(self.advance());
    }
    fn verify(&self) {
        assert_eq!(
            self.queue.pending().unwrap(),
            0,
            "ingress tail was not drained"
        );
        let first = self.next - self.scene.capacity as u64;
        let get = |i| match &self.storage {
            Storage::Fifo(source) => source.get(i).unwrap(),
            Storage::Slice { snapshot, .. } => &snapshot[i],
        };
        for i in 0..self.scene.capacity {
            let row = get(i);
            assert_eq!(row.id, first + i as u64);
            assert_eq!(row.text.as_ref(), self.text.as_ref());
        }
        let keys: Vec<_> = self.state.selected().map(|i| get(i).id).collect();
        let expected: Vec<_> = self
            .selected_keys
            .iter()
            .copied()
            .filter(|&id| id >= first)
            .collect();
        assert_eq!(keys, expected);
    }
}
fn compare_step(scene: Scene, fifo: &mut Arm, slice: &mut Arm) {
    // Никакой giant diagnostic/сравнения atlas texture IDs независимых Context:
    // проверяем фактический текст, положение, clip, цвет и layout геометрию.
    let signature = |frame: FrameOutput| {
        frame
            .text_hits()
            .into_iter()
            .map(|hit| {
                (
                    hit.text,
                    hit.pos,
                    hit.clip,
                    hit.color,
                    hit.galley.rect,
                    hit.galley.elided,
                )
            })
            .collect::<Vec<_>>()
    };
    let a = signature(fifo.advance());
    let b = signature(slice.advance());
    assert!(
        a == b,
        "text/geometry paint oracle differs: {}",
        scene.name()
    );
    assert_eq!(
        fifo.state.scroll_row_debug(),
        slice.state.scroll_row_debug(),
        "scroll policy differs: {}",
        scene.name()
    );
}
fn oracle(scene: Scene) {
    {
        let mut fifo = Arm::new(scene, true);
        let mut slice = Arm::new(scene, false);
        fifo.verify();
        slice.verify();
        // Каждый measured repetition заново создаёт arms: lifetime = 16 CPU
        // +4 allocation frames, не 8*20 непрерывных updates. Paint проверяется
        // после каждого шага, полный retained snapshot — до/после lifetime.
        for _ in 0..20 {
            compare_step(scene, &mut fifo, &mut slice);
        }
        fifo.verify();
        slice.verify();
    }
    {
        // Отдельный edge: следующий prefix удалит top в каждом representation.
        // Для descending sort source(batch-1) находится на display(cap-batch).
        let mut fifo = Arm::new(scene, true);
        let mut slice = Arm::new(scene, false);
        let top = match scene.mode {
            "sorted" => (scene.capacity - scene.batch) as f64,
            "filtered" => 0.0,
            _ => 1.0,
        } + 0.25;
        fifo.state.set_scroll_row_debug(top);
        slice.state.set_scroll_row_debug(top);
        drop(fifo.render());
        drop(slice.render());
        compare_step(scene, &mut fifo, &mut slice);
        fifo.verify();
        slice.verify();
    }
}
// Отдельный процесс: никакие CPU/alloc интервалы здесь не исполняются.
// Args/scenes созданы до ledger и живут до его выключения; Context впервые
// создаётся после включения. stdout прогрет до baseline каждого Arm.
fn memory_mode(all: &[Scene], selected: &[&str], control: bool) {
    use std::io::Write;
    allocation::memory_start();
    println!(
        "scene,arm,seed_live_bytes,steady_live_bytes,observed_frame_peak_bytes,after_drop_delta"
    );
    std::io::stdout().flush().unwrap();
    for &scene in all {
        let name = scene.name();
        if !selected.is_empty() && !selected.contains(&name.as_str()) {
            continue;
        }
        for (label, candidate) in [("baseline", false), ("candidate", !control)] {
            let baseline = allocation::live();
            let mut arm = Arm::new(scene, candidate);
            let seed = allocation::live() - baseline;
            let mut peak = seed;
            for _ in 0..20 {
                arm.step();
                // FrameOutput уже уничтожен: наблюдаем только межкадровый live.
                peak = peak.max(allocation::live() - baseline);
            }
            let steady = allocation::live() - baseline;
            arm.verify();
            drop(arm);
            let released = allocation::live() - baseline;
            assert!(
                seed >= 0 && steady >= 0 && peak >= 0,
                "invalid memory ledger"
            );
            println!("{name},{label},{seed},{steady},{peak},{released}");
            std::io::stdout().flush().unwrap();
        }
    }
    allocation::memory_finish();
}
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let all = scenes();
    if args == ["--list"] {
        for scene in all {
            println!("{}", scene.name());
        }
        return;
    }
    let control = args.iter().any(|a| a == "--control");
    assert!(
        args.iter().all(|a| a == "--control"
            || a == "--memory"
            || a == "--oracle-only"
            || a.starts_with("--scene=")),
        "unknown benchmark argument"
    );
    let selected: Vec<_> = args
        .iter()
        .filter_map(|a| a.strip_prefix("--scene="))
        .collect();
    for name in &selected {
        assert!(
            all.iter().any(|scene| scene.name() == *name),
            "unknown scene: {name}"
        );
    }
    let oracle_only = args.iter().any(|a| a == "--oracle-only");
    let memory = args.iter().any(|a| a == "--memory");
    assert!(
        !(memory && oracle_only),
        "memory/oracle-only are separate modes"
    );
    if oracle_only {
        for scene in all {
            if selected.is_empty() || selected.iter().any(|name| scene.name() == *name) {
                oracle(scene);
                println!("ORACLE_PASS {}", scene.name());
            }
        }
        return;
    }
    if memory {
        memory_mode(&all, &selected, control);
        return;
    }
    println!("scene,rep,order,arm,kind,frame,ns,alloc_calls,requested_bytes");
    for scene in all {
        if !selected.is_empty() && !selected.iter().any(|name| scene.name() == *name) {
            continue;
        }
        oracle(scene);
        for rep in 0..8 {
            // Обе ветви начинают с одинакового окна в каждой паре; seed вне clock.
            let mut baseline = Arm::new(scene, false);
            let mut candidate = Arm::new(scene, !control);
            for (slot, candidate_first) in (if rep % 2 == 0 {
                [false, true]
            } else {
                [true, false]
            })
            .into_iter()
            .enumerate()
            {
                let arm = if candidate_first {
                    &mut candidate
                } else {
                    &mut baseline
                };
                let name = if candidate_first {
                    "candidate"
                } else {
                    "baseline"
                };
                for frame in 0..16 {
                    let start = Instant::now();
                    arm.step();
                    let ns = start.elapsed().as_nanos();
                    println!("{},{rep},{slot},{name},cpu,{frame},{ns},0,0", scene.name());
                }
                arm.verify();
                for frame in 0..4 {
                    allocation::start();
                    arm.step();
                    let (calls, bytes) = allocation::finish();
                    println!(
                        "{},{rep},{slot},{name},allocation,{frame},0,{calls},{bytes}",
                        scene.name()
                    );
                }
                arm.verify();
            }
        }
    }
}
