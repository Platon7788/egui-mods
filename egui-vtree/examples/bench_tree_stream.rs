//! Whole-frame whole-root retention против creation-FIFO reference.
#![deny(unsafe_code)]
use egui::Id;
use egui_test_rig::{FrameOutput, Rig};
use egui_vtable::{ColumnDef, TableTheme};
use egui_vtree::{NodeId, TreeArena, TreeConfig, TreeNode, TreeRetention, TreeState, TreeSubtree};
use std::{collections::VecDeque, hint::black_box, time::Instant};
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

#[derive(Debug)]
struct Row(u64);
impl TreeNode for Row {
    fn cell(&self, _: usize, out: &mut String) {
        use std::fmt::Write;
        out.clear();
        write!(out, "узел {} 🦀", self.0).unwrap();
    }
}
#[derive(Clone, Copy)]
struct Scene {
    roots: usize,
    group: usize,
}
impl Scene {
    fn name(self) -> String {
        format!("tree-r{}-g{}-b100", self.roots, self.group)
    }
}
fn scenes() -> Vec<Scene> {
    [10_000, 100_000]
        .into_iter()
        .flat_map(|roots| [1, 3].map(|group| Scene { roots, group }))
        .collect()
}
struct Arm {
    scene: Scene,
    batched: bool,
    arena: TreeArena<Row>,
    fifo: VecDeque<NodeId>,
    policy: TreeRetention,
    state: TreeState,
    rig: Rig,
    cols: [ColumnDef; 1],
    cfg: TreeConfig,
    theme: TableTheme,
    next: u64,
    selected: u64,
}
impl Arm {
    fn manual_insert(&mut self, rows: Vec<Row>) -> NodeId {
        let mut rows = rows.into_iter();
        let root = self.arena.add_root(rows.next().unwrap());
        for row in rows {
            self.arena.add_child(root, row).unwrap();
        }
        assert!(self.arena.set_expanded(root, true));
        root
    }
    fn new(scene: Scene, batched: bool) -> Self {
        let mut arm = Self {
            scene,
            batched,
            arena: TreeArena::new(),
            fifo: VecDeque::with_capacity(scene.roots),
            policy: TreeRetention::with_capacity(scene.roots * scene.group),
            state: TreeState::new(),
            rig: Rig::new([800., 500.]).warmed_up(),
            cols: [ColumnDef::new("Node").stretch(1.)],
            cfg: TreeConfig::default(),
            theme: TableTheme::default(),
            next: scene.roots as u64,
            selected: (scene.roots - 1) as u64 * scene.group as u64,
        };
        for root in 0..scene.roots as u64 {
            let rows = (0..scene.group as u64)
                .map(|n| Row(root * scene.group as u64 + n))
                .collect();
            let id = arm.manual_insert(rows);
            arm.fifo.push_back(id);
        }
        // Сортировка меняет UI порядок, но не arrival age корней.
        arm.arena.sort_children(None, |a, b| b.0.cmp(&a.0));
        arm.rig.set_focused(true);
        for _ in 0..3 {
            drop(arm.render());
        }
        arm.rig
            .ctx()
            .memory_mut(|m| m.request_focus(Id::unique("tree-stream")));
        arm.state.select(*arm.fifo.back().unwrap());
        for _ in 0..3 {
            drop(arm.render());
        }
        arm
    }
    fn render(&mut self) -> FrameOutput {
        let mut shown = 0;
        let output = self.rig.frame(Vec::new(), |ui| {
            shown = egui_vtree::virtual_tree(
                ui,
                Id::unique("tree-stream"),
                &mut self.arena,
                &self.cols,
                &self.cfg,
                &self.theme,
                &mut self.state,
            )
            .shown;
        });
        assert_eq!(black_box(shown), self.scene.roots * self.scene.group);
        output
    }
    fn advance(&mut self) -> FrameOutput {
        // Общее staging содержимое; преобразование в admission API включено в clock.
        let groups: Vec<Vec<Row>> = (self.next..self.next + 100)
            .map(|root| {
                (0..self.scene.group as u64)
                    .map(|n| Row(root * self.scene.group as u64 + n))
                    .collect()
            })
            .collect();
        self.next += 100;
        if self.batched {
            let incoming = groups
                .into_iter()
                .map(|group| {
                    let mut rows = group.into_iter();
                    let mut subtree = TreeSubtree::new(rows.next().unwrap());
                    for row in rows {
                        subtree.add_child(0, row).unwrap();
                    }
                    subtree.set_expanded(0, true);
                    subtree
                })
                .collect();
            let report = self
                .policy
                .admit_roots(&mut self.arena, incoming, &[])
                .unwrap();
            assert!(self.state.apply_retention(&report.retention));
            // FIFO model нужен только reference; candidate не ведёт вторую membership копию.
        } else {
            // Явная корректная, но дорогая reference: удаляем целые старые корни.
            for _ in 0..100 {
                let root = self.fifo.pop_front().unwrap();
                assert!(self.arena.remove(root));
            }
            let arena = &self.arena;
            let _ = self
                .state
                .remap_selection(arena, |id| arena.contains(id).then_some(id));
            for group in groups {
                let root = self.manual_insert(group);
                self.fifo.push_back(root);
            }
        }
        self.render()
    }
    fn step(&mut self) {
        drop(self.advance());
    }
    fn verify(&self) {
        assert_eq!(self.arena.len(), self.scene.roots * self.scene.group);
        assert_eq!(self.arena.roots().len(), self.scene.roots);
        let mut actual = Vec::with_capacity(self.scene.roots);
        for &root in self.arena.roots() {
            let node = self.arena.get(root).unwrap();
            assert!(node.parent().is_none());
            assert_eq!(node.children().len(), self.scene.group - 1);
            let value = node.data().0;
            assert!(value.is_multiple_of(self.scene.group as u64));
            actual.push(value / self.scene.group as u64);
            for (n, &child) in node.children().iter().enumerate() {
                let child = self.arena.get(child).unwrap();
                assert_eq!(child.parent(), Some(root));
                assert_eq!(child.data().0, value + n as u64 + 1);
                assert!(child.children().is_empty());
            }
        }
        actual.sort_unstable();
        assert!(
            actual
                .into_iter()
                .eq(self.next - self.scene.roots as u64..self.next),
            "birth FIFO differs"
        );
        let selected: Vec<_> = self
            .state
            .selected()
            .map(|id| self.arena.get(id).unwrap().data().0)
            .collect();
        assert_eq!(selected, [self.selected]);
    }
}
/// Один timing rep проходит 16 CPU + 4 allocator ticks от одинакового seed.
/// Oracle покрывает весь этот путь; полный обход membership вынесен из frames.
fn oracle(scene: Scene) {
    let mut candidate = Arm::new(scene, true);
    let mut reference = Arm::new(scene, false);
    candidate.verify();
    reference.verify();
    for tick in 0..20 {
        // Texture IDs независимых Context не входят в смысловой paint контракт.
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
        assert!(
            signature(candidate.advance()) == signature(reference.advance()),
            "tree text/geometry oracle differs: {}, tick {tick}",
            scene.name()
        );
        assert_eq!(
            candidate.state.scroll_row(),
            reference.state.scroll_row(),
            "tree scroll policy differs: {}, tick {tick}",
            scene.name()
        );
    }
    candidate.verify();
    reference.verify();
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
    assert!(
        args.iter().all(|a| a == "--control"
            || a == "--memory"
            || a == "--oracle-only"
            || a.starts_with("--scene=")),
        "unknown argument"
    );
    let control = args.iter().any(|a| a == "--control");
    let selected: Vec<_> = args
        .iter()
        .filter_map(|a| a.strip_prefix("--scene="))
        .collect();
    for name in &selected {
        assert!(
            all.iter().any(|scene| scene.name() == *name),
            "unknown scene"
        );
    }
    let memory = args.iter().any(|a| a == "--memory");
    let oracle_only = args.iter().any(|a| a == "--oracle-only");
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
            let mut baseline = Arm::new(scene, false);
            let mut candidate = Arm::new(scene, !control);
            baseline.verify();
            candidate.verify();
            for (slot, current) in (if rep % 2 == 0 {
                [false, true]
            } else {
                [true, false]
            })
            .into_iter()
            .enumerate()
            {
                let arm = if current {
                    &mut candidate
                } else {
                    &mut baseline
                };
                let name = if current { "candidate" } else { "baseline" };
                for frame in 0..16 {
                    let start = Instant::now();
                    arm.step();
                    let ns = start.elapsed().as_nanos();
                    println!("{},{rep},{slot},{name},cpu,{frame},{ns},0,0", scene.name());
                }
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
