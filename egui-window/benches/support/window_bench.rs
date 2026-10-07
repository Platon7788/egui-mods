//! Standalone old/current benchmark: запуск через setup_window_bench.py.
//! CPU включает Rig.run и уничтожение вывода, но исключает GPU/tessellation.
//! Аллокации — число вызовов alloc/realloc и сумма запрошенных байтов,
//! а не retained heap/RSS. Сцены и порядок AB/BA фиксируются до результатов.

#![deny(unsafe_code)]

use egui::{Id, LayerId, Order, Pos2, Vec2};
use egui_test_rig::{Rig, ev};
use std::hint::black_box;
use std::time::{Duration, Instant};

// Делегирование System необходимо только для измерения вызовов аллокатора.
mod allocation {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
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
    // SAFETY: каждый вызов передаёт исходный Layout/ptr в System без изменений;
    // счётчики атомарны, не выделяют память и не читают выделенный блок.
    #[allow(unsafe_code)]
    unsafe impl GlobalAlloc for Counter {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            record(layout.size());
            // SAFETY: контракт GlobalAlloc предоставляет корректный Layout.
            unsafe { System.alloc(layout) }
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            record(layout.size());
            // SAFETY: исходный Layout делегируется System без изменений.
            unsafe { System.alloc_zeroed(layout) }
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            // SAFETY: блок создан System; исходные ptr и Layout не меняются.
            unsafe { System.dealloc(ptr, layout) }
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            record(size);
            // SAFETY: ptr/Layout/size получены по контракту GlobalAlloc.
            unsafe { System.realloc(ptr, layout, size) }
        }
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

#[derive(Clone, Copy)]
enum Version {
    Old,
    Current,
}
impl Version {
    fn name(self) -> &'static str {
        match self {
            Self::Old => "old",
            Self::Current => "current",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum PlainStack {
    Normal,
    MiddleAbove,
    ForegroundAbove,
}
impl PlainStack {
    fn order(self) -> Order {
        if self == Self::ForegroundAbove {
            Order::Foreground
        } else {
            Order::Middle
        }
    }
    fn suffix(self) -> &'static str {
        match self {
            Self::Normal => "",
            Self::MiddleAbove => "-middle-above",
            Self::ForegroundAbove => "-foreground-above",
        }
    }
}
// Проверка реального порядка после end_pass, вне CPU/alloc измерений.
fn assert_plain_above(
    ctx: &egui::Context,
    n: usize,
    plain: usize,
    prefix: &str,
    stack: PlainStack,
) {
    if stack == PlainStack::Normal {
        return;
    }
    ctx.memory(|m| {
        let layers: Vec<_> = m.layer_ids().collect();
        let last_window = (0..n)
            .map(|i| {
                layers
                    .iter()
                    .position(|l| {
                        // WindowPanel добавляет свой namespace к salt; primitive использует raw Id.
                        let id = if prefix == "plain-bench" {
                            Id::new(("egui-window", ("window-bench", i, 0usize)))
                        } else {
                            window_id(i, 0)
                        };
                        *l == LayerId::new(Order::Middle, id)
                    })
                    .expect("window must remain in physical ordering")
            })
            .max()
            .unwrap();
        for i in 0..plain {
            let layer = LayerId::new(stack.order(), Id::new((prefix, i)));
            let position = layers
                .iter()
                .position(|l| *l == layer)
                .expect("plain Area layer exists");
            assert!(m.areas().is_visible(&layer), "plain Area stays visible");
            assert!(
                position > last_window,
                "mixed-stack oracle requires ALL plain Areas above windows"
            );
        }
    });
}
#[derive(Clone, Copy)]
struct Scene {
    n: usize,
    shadow: bool,
    focused: bool,
    hidden: bool,
    drag: bool,
    plain: usize,
    dynamic: bool,
    stack: PlainStack,
}
impl Scene {
    fn name(self) -> String {
        format!(
            "n{}-shadow{}-focus{}-hidden{}-drag{}-plain{}-dynamic{}{}",
            self.n,
            self.shadow as u8,
            self.focused as u8,
            self.hidden as u8,
            self.drag as u8,
            self.plain,
            self.dynamic as u8,
            self.stack.suffix()
        )
    }
}
fn position(i: usize) -> Pos2 {
    Pos2::new(
        40.0 + (i % 10) as f32 * 220.0,
        40.0 + (i / 10) as f32 * 130.0,
    )
}
fn window_id(i: usize, generation: usize) -> Id {
    Id::new(("window-bench", i, generation))
}

struct Runner {
    rig: Rig,
    scene: Scene,
    version: Version,
    tick: usize,
    last_delay: Duration,
    observed_focus: bool,
    drag_frames: usize,
    drag_origin: Option<Pos2>,
    last_window_rect: Option<egui::Rect>,
}
impl Runner {
    fn new(scene: Scene, version: Version) -> Self {
        Self {
            rig: Rig::new([4096.0, 2160.0]),
            scene,
            version,
            tick: 0,
            last_delay: Duration::ZERO,
            observed_focus: !scene.focused,
            drag_frames: 0,
            drag_origin: None,
            last_window_rect: None,
        }
    }
    fn step(&mut self, press: bool) {
        let scene = self.scene;
        let mut events = Vec::new();
        if scene.drag && (press || self.drag_origin.is_some()) {
            let origin = *self.drag_origin.get_or_insert_with(|| {
                self.last_window_rect
                    .expect("warm scene has a real last-window rectangle")
                    .min
                    + Vec2::new(40.0, 13.0)
            });
            let pointer = origin + Vec2::new((self.tick % 20) as f32 * 2.5, 0.0);
            events = if press {
                ev::press(origin, egui::Modifiers::NONE)
            } else {
                vec![egui::Event::PointerMoved(pointer)]
            };
        }
        let generation = if scene.dynamic { self.tick % 8 } else { 0 };
        let mut input = self.rig.input_at(Some(self.tick as f64 / 60.0), events);
        input.focused = scene.focused;
        self.tick += 1;
        let version = self.version;
        let mut focus = false;
        let mut dragged = false;
        let mut last_window_rect = None;
        let out = self.rig.run(input, |ui| {
            focus = ui.ctx().input(|i| i.focused);
            for i in 0..scene.plain {
                egui::Area::new(Id::new(("plain-bench", i)))
                    .order(scene.stack.order())
                    .fixed_pos([3000.0, 40.0 + (i % 100) as f32])
                    .show(ui.ctx(), |ui| {
                        ui.allocate_space(Vec2::splat(2.0));
                    });
            }
            for i in 0..scene.n {
                let mut open = !scene.hidden;
                macro_rules! show {
                    ($panel:path) => {{
                        let response = <$panel>::new(("window-bench", i, generation))
                            .title("Window benchmark")
                            .open(&mut open)
                            .default_pos(position(i))
                            .default_size([200.0, 100.0])
                            .min_size([180.0, 60.0])
                            .shadow(scene.shadow)
                            .snap(if scene.drag { 8.0 } else { 0.0 })
                            .show(ui.ctx(), |ui| {
                                ui.label("Stable body");
                            });
                        dragged |= response.dragged;
                        last_window_rect = Some(response.rect);
                        black_box(response.rect);
                        black_box(response.is_top);
                    }};
                }
                match version {
                    Version::Old => show!(old::WindowPanel),
                    Version::Current => show!(current::WindowPanel),
                }
            }
            if scene.stack != PlainStack::Normal {
                for i in 0..scene.plain {
                    ui.ctx().move_to_top(LayerId::new(
                        scene.stack.order(),
                        Id::new(("plain-bench", i)),
                    ));
                }
            }
        });
        self.last_window_rect = last_window_rect;
        self.observed_focus = focus;
        self.drag_frames += usize::from(dragged);
        self.last_delay = out.repaint_delay();
        black_box(out.shapes.len());
        drop(out);
    }
    fn warm(&mut self, count: usize) {
        for _ in 0..count {
            self.step(false);
        }
        assert_plain_above(
            self.rig.ctx(),
            self.scene.n,
            self.scene.plain,
            "plain-bench",
            self.scene.stack,
        );
        assert_eq!(
            self.observed_focus, self.scene.focused,
            "actual viewport focus"
        );
        if self.scene.drag {
            self.step(true);
            for _ in 0..5 {
                self.step(false);
            }
            assert!(
                self.drag_frames > 0,
                "active snap scene must actually drag: version={}, origin={:?}, rect={:?}",
                self.version.name(),
                self.drag_origin,
                self.last_window_rect
            );
        } else if !self.scene.dynamic {
            assert_ne!(
                self.last_delay,
                Duration::ZERO,
                "warm idle must not request immediate repaint"
            );
        }
    }
    fn sample(&mut self, frames: usize) -> Sample {
        let begin = Instant::now();
        for _ in 0..frames {
            self.step(false);
        }
        let elapsed = begin.elapsed();
        // CPU и подсчёт аллокаций — разные проходы одинаковой сцены.
        allocation::start();
        for _ in 0..frames {
            self.step(false);
        }
        let (calls, bytes) = allocation::finish();
        Sample {
            ns: elapsed.as_nanos() as f64 / frames as f64,
            calls: calls as f64 / frames as f64,
            bytes: bytes as f64 / frames as f64,
        }
    }
}
#[derive(Clone, Copy)]
struct Sample {
    ns: f64,
    calls: f64,
    bytes: f64,
}
fn quantile(values: &mut [f64], q: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    values[((values.len() - 1) as f64 * q).round() as usize]
}
fn report(kind: &str, scene: &str, version: Version, samples: &[Sample]) {
    let mut times: Vec<_> = samples.iter().map(|s| s.ns).collect();
    let p95 = quantile(&mut times, 0.95);
    let median = quantile(&mut times, 0.5);
    let min = times[0];
    let max = times[times.len() - 1];
    let mut calls: Vec<_> = samples.iter().map(|s| s.calls).collect();
    let mut bytes: Vec<_> = samples.iter().map(|s| s.bytes).collect();
    println!(
        "summary,{kind},{scene},{},{median:.2},{p95:.2},{min:.2},{max:.2},{:.2},{:.2}",
        version.name(),
        quantile(&mut calls, 0.5),
        quantile(&mut bytes, 0.5)
    );
}

// Все request-order изменения проходят end_pass вне измеряемого участка.
fn primitive_pass(
    rig: &Rig,
    version: Version,
    n: usize,
    plain: usize,
    tick: usize,
    top: Option<usize>,
    sublayer: bool,
    stack: PlainStack,
) {
    let mut input = rig.input_at(Some(tick as f64 / 60.0), Vec::new());
    input.focused = false;
    drop(rig.run(input, |ui| {
        assert!(!ui.ctx().input(|i| i.focused));
        for i in 0..n {
            let id = window_id(i, 0);
            match version {
                Version::Old => old::bench_register(ui.ctx(), id),
                Version::Current => probe::bench_register(ui.ctx(), id),
            }
            egui::Area::new(id)
                .order(Order::Middle)
                .fixed_pos(position(i))
                .show(ui.ctx(), |ui| {
                    ui.allocate_space([20.0, 20.0].into());
                });
        }
        for i in 0..plain {
            egui::Area::new(Id::new(("primitive-plain", i)))
                .order(stack.order())
                .fixed_pos([3000.0, 40.0])
                .show(ui.ctx(), |ui| {
                    ui.allocate_space([20.0, 20.0].into());
                });
        }
        if sublayer {
            ui.ctx().set_sublayer(
                LayerId::new(Order::Middle, window_id(0, 0)),
                LayerId::new(Order::Middle, window_id(1, 0)),
            );
        }
        if let Some(top) = top {
            ui.ctx()
                .move_to_top(LayerId::new(Order::Middle, window_id(top, 0)));
        }
        if stack != PlainStack::Normal {
            for i in 0..plain {
                ui.ctx()
                    .move_to_top(LayerId::new(stack.order(), Id::new(("primitive-plain", i))));
            }
        }
    }));
}
fn sublayer_oracle(warm: usize, control: bool) {
    for version in [
        Version::Old,
        if control {
            Version::Old
        } else {
            Version::Current
        },
    ] {
        let rig = Rig::new([4096.0, 2160.0]);
        for tick in 0..warm {
            primitive_pass(&rig, version, 2, 3, tick, Some(0), true, PlainStack::Normal);
        }
        let query = |i| {
            let layer = LayerId::new(Order::Middle, window_id(i, 0));
            match version {
                Version::Old => old::bench_is_top(rig.ctx(), layer),
                Version::Current => probe::bench_is_top(rig.ctx(), layer),
            }
        };
        // Canonical physical order включает child; top_layer_id исключает sublayer.
        assert!(
            !query(0),
            "registered parent must not outrank its registered child"
        );
        assert!(
            query(1),
            "registered child is canonical last physical window layer"
        );
        println!("oracle,sublayer,{},child_is_top=true", version.name());
    }
}
// Primitive query измеряется отдельно: регистрация/Area/Rig.run вне таймера.
// Одна серия — запросы к тому же актуальному ordering, с проверкой каждого слоя.
fn primitive(
    n: usize,
    plain: usize,
    stack: PlainStack,
    frames: usize,
    reps: usize,
    warm: usize,
    control: bool,
    oracle_only: bool,
) {
    let setup = |version: Version| {
        let rig = Rig::new([4096.0, 2160.0]);
        for tick in 0..warm {
            primitive_pass(&rig, version, n, plain, tick, None, false, stack);
        }
        rig
    };
    let old = setup(Version::Old);
    let new_version = if control {
        Version::Old
    } else {
        Version::Current
    };
    let new = setup(new_version);
    let sample = |rig: &Rig, version: Version, top: usize, rep: usize| {
        // move_to_top только ставит намерение; физический порядок обновляет end_pass.
        primitive_pass(rig, version, n, plain, warm + rep, Some(top), false, stack);
        assert_plain_above(rig.ctx(), n, plain, "primitive-plain", stack);
        let query = |layer| match version {
            Version::Old => old::bench_is_top(rig.ctx(), layer),
            Version::Current => probe::bench_is_top(rig.ctx(), layer),
        };
        for i in 0..n {
            assert_eq!(
                query(LayerId::new(Order::Middle, window_id(i, 0))),
                i == top
            );
        }
        if oracle_only {
            return Sample {
                ns: 0.0,
                calls: 0.0,
                bytes: 0.0,
            };
        }
        let begin = Instant::now();
        for _ in 0..frames {
            for i in 0..n {
                black_box(query(LayerId::new(Order::Middle, window_id(i, 0))));
            }
        }
        let elapsed = begin.elapsed();
        allocation::start();
        for _ in 0..frames {
            for i in 0..n {
                black_box(query(LayerId::new(Order::Middle, window_id(i, 0))));
            }
        }
        let (calls, bytes) = allocation::finish();
        let queries = (frames * n) as f64;
        Sample {
            ns: elapsed.as_nanos() as f64 / queries,
            calls: calls as f64 / queries,
            bytes: bytes as f64 / queries,
        }
    };
    let scene = format!("n{n}-plain{plain}-hot-order{}", stack.suffix());
    let mut a = Vec::new();
    let mut b = Vec::new();
    for rep in 0..reps {
        if rep % 2 == 0 {
            a.push(sample(&old, Version::Old, rep % n, rep));
            b.push(sample(&new, new_version, rep % n, rep));
        } else {
            b.push(sample(&new, new_version, rep % n, rep));
            a.push(sample(&old, Version::Old, rep % n, rep));
        }
        if !oracle_only {
            let x = a.last().unwrap();
            let y = b.last().unwrap();
            println!(
                "raw,{scene},{rep},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2}",
                x.ns, y.ns, x.calls, y.calls, x.bytes, y.bytes
            );
        }
    }
    if oracle_only {
        println!("oracle,primitive,{scene},ordering_rotations={reps},old_current_passed=true");
    } else {
        report("is_top_query", &scene, Version::Old, &a);
        report("is_top_query", &scene, Version::Current, &b);
    }
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let number = |flag: &str, default| {
        args.iter()
            .position(|s| s == flag)
            .map(|i| args[i + 1].parse::<usize>().expect("positive integer"))
            .unwrap_or(default)
    };
    let control = args.iter().any(|s| s == "--old-old");
    let oracle_only = args.iter().any(|s| s == "--oracle-only");
    let frames = number("--frames", 200);
    let reps = number("--reps", 10);
    let warm = number("--warm", 200);
    assert!(frames > 0 && reps > 0 && warm >= 3);
    println!(
        "config,baseline=92b6f49,frames={frames},reps={reps},warm={warm},order=AB-BA,renderer=headless,old_old_control={control},oracle_only={oracle_only},alloc=separate-pass-gross-requested-not-retained"
    );
    println!(
        "columns,kind,scene,version,median_ns,p95_rep_ns,min_rep_ns,max_rep_ns,alloc_calls,requested_bytes"
    );
    let filter = args
        .iter()
        .position(|s| s == "--filter")
        .map(|i| args[i + 1].as_str());
    let mut scenes = Vec::new();
    for n in [1, 10, 50, 100] {
        for shadow in [false, true] {
            for focused in [false, true] {
                scenes.push(Scene {
                    n,
                    shadow,
                    focused,
                    hidden: false,
                    drag: false,
                    plain: 0,
                    dynamic: false,
                    stack: PlainStack::Normal,
                });
            }
        }
        scenes.push(Scene {
            n,
            shadow: false,
            focused: false,
            hidden: true,
            drag: false,
            plain: 0,
            dynamic: false,
            stack: PlainStack::Normal,
        });
    }
    for n in [10, 100] {
        scenes.push(Scene {
            n,
            shadow: false,
            focused: true,
            hidden: false,
            drag: true,
            plain: 0,
            dynamic: false,
            stack: PlainStack::Normal,
        });
    }
    for (n, plain, dynamic) in [(1, 500, false), (100, 500, false), (100, 0, true)] {
        scenes.push(Scene {
            n,
            shadow: false,
            focused: false,
            hidden: false,
            drag: false,
            plain,
            dynamic,
            stack: PlainStack::Normal,
        });
    }
    for n in [1, 100] {
        for stack in [PlainStack::MiddleAbove, PlainStack::ForegroundAbove] {
            scenes.push(Scene {
                n,
                shadow: false,
                focused: false,
                hidden: false,
                drag: false,
                plain: 500,
                dynamic: false,
                stack,
            });
        }
    }
    for scene in scenes {
        let name = scene.name();
        if filter.is_some_and(|f| !name.contains(f)) {
            continue;
        }
        let mut old = Runner::new(scene, Version::Old);
        let mut new = Runner::new(
            scene,
            if control {
                Version::Old
            } else {
                Version::Current
            },
        );
        old.warm(warm);
        new.warm(warm);
        println!(
            "oracle,{name},focus_verified={},idle_old={:?},idle_current={:?},drag_old={},drag_current={}",
            scene.focused, old.last_delay, new.last_delay, old.drag_frames, new.drag_frames
        );
        if oracle_only {
            continue;
        }
        let mut a = Vec::new();
        let mut b = Vec::new();
        for rep in 0..reps {
            let (old_sample, new_sample) = if rep % 2 == 0 {
                (old.sample(frames), new.sample(frames))
            } else {
                let new_sample = new.sample(frames);
                (old.sample(frames), new_sample)
            };
            println!(
                "raw,{name},{rep},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2}",
                old_sample.ns,
                new_sample.ns,
                old_sample.calls,
                new_sample.calls,
                old_sample.bytes,
                new_sample.bytes
            );
            a.push(old_sample);
            b.push(new_sample);
        }
        report("whole_frame", &name, Version::Old, &a);
        report("whole_frame", &name, Version::Current, &b);
    }
    if filter.is_none() || filter.is_some_and(|f| f == "primitive" || f.starts_with("primitive:")) {
        sublayer_oracle(warm, control);
        let selected = |n, plain, stack: PlainStack| {
            filter.is_none()
                || filter == Some("primitive")
                || filter
                    == Some(
                        format!("primitive:n{n}-plain{plain}-hot-order{}", stack.suffix()).as_str(),
                    )
        };
        for n in [1, 10, 50, 100] {
            for plain in [0, 500] {
                if !selected(n, plain, PlainStack::Normal) {
                    continue;
                }
                primitive(
                    n,
                    plain,
                    PlainStack::Normal,
                    frames * 10,
                    reps,
                    warm,
                    control,
                    oracle_only,
                );
            }
        }
        for n in [1, 100] {
            for stack in [PlainStack::MiddleAbove, PlainStack::ForegroundAbove] {
                if !selected(n, 500, stack) {
                    continue;
                }
                primitive(n, 500, stack, frames * 10, reps, warm, control, oracle_only);
            }
        }
    }
}
