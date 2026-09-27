//! Приёмка производительности SPEC §8.4: 10 млн зон, 16 потоков, 1080p.
//!
//! Замер, а не проверка поведения — только в release и по запросу:
//!
//! ```text
//! cargo test -p egui-prof --release --test perf -- --ignored --nocapture
//! ```
//!
//! Время кадра — `Context::run` панели (раскладка, отрисовка в список
//! фигур); тесселяция и GPU — забота приложения и в замер не входят.
//!
//! Замеры идут строго по одному (общий замок [`serial`]): параллельно
//! (по умолчанию тесты одного бинарника идут в несколько потоков) они
//! делят ядра и память и показывают в разы худшие числа — так однажды
//! «приём 7 с» и «таймлайн 6 мс» приняли за регрессию, хотя по одному
//! было ≈ 1,2 с и ≈ 0,6 мс.

mod common;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use common::frame;
use egui_prof::{ProfConfig, ProfState, ProfView};
use egui_test_rig::Rig;
use prof_core::format::{BlockWriter, MAX_BLOCK_BYTES};
use prof_core::{Capture, Location, LocationId, TimeRange};

const FRAME_NS: u64 = 16_666_667;

/// Генератор: `threads` потоков, каждый занят весь кадр; вложенность 4:
/// `job` (кадр) → 16 `task` → по `leaves / 16` листьев `leaf` (часть с
/// детьми `micro`). Длительности детерминированно «дрожат».
fn busy_capture(threads: u32, frames: u32, leaves_per_frame: u32) -> Capture {
    let mut cap = Capture::new();
    let names = ["job", "task", "leaf", "micro"];
    let mut sys = BlockWriter::new();
    sys.begin(Vec::new(), 0, 0, 0);
    for (i, n) in names.iter().enumerate() {
        let loc = Location::new(n, "bench.rs", 10 + i as u32, n);
        sys.def_callsite(LocationId::from_raw(i as u32 + 1), &loc);
    }
    for t in 0..threads {
        sys.def_thread(t + 1, u64::from(t) + 100, &format!("worker {t}"));
    }
    cap.ingest_block(&sys.finish());
    let id = |i: u32| LocationId::from_raw(i);
    let mut rng = 0x9E37_79B9_7F4A_7C15u64;
    let mut jitter = move |base: u64| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        base / 2 + rng % base.max(1)
    };
    for t in 0..threads {
        let stream = t + 1;
        let mut w = BlockWriter::new();
        let mut seq = 0;
        w.begin(Vec::new(), stream, seq, 0);
        let tasks = 16u32;
        let per_task = leaves_per_frame / tasks;
        for f in 0..frames {
            let f0 = 1_000_000 + u64::from(f) * FRAME_NS;
            let mut now = f0 + u64::from(t) * 1_000;
            w.zone_begin(now, id(1));
            let budget = (FRAME_NS - 50_000) / u64::from(tasks);
            for _ in 0..tasks {
                let task_end = now + budget;
                w.zone_begin(now, id(2));
                now += 500;
                let leaf = (budget - 1_000) / u64::from(per_task.max(1));
                for k in 0..per_task {
                    let d = jitter(leaf).min(leaf);
                    w.zone_begin(now, id(3));
                    if k % 8 == 0 && d > 200 {
                        w.zone_begin(now + 20, id(4));
                        w.zone_end(now + d / 2, false);
                    }
                    now += d;
                    w.zone_end(now, false);
                    now += leaf - d;
                    if w.len() > MAX_BLOCK_BYTES - 4096 {
                        cap.ingest_block(&w.finish());
                        seq += 1;
                        w.begin(Vec::new(), stream, seq, 0);
                    }
                }
                now = now.max(task_end - 100);
                w.zone_end(now, false);
                now += 100;
            }
            w.zone_end(now, false);
        }
        cap.ingest_block(&w.finish());
    }
    cap
}

/// Один поток, все зоны — плотные листья под одним корнем.
fn hot_thread(zones: u32) -> Capture {
    let mut cap = Capture::new();
    let mut sys = BlockWriter::new();
    sys.begin(Vec::new(), 0, 0, 0);
    for (i, n) in ["root", "hot"].iter().enumerate() {
        let loc = Location::new(n, "bench.rs", 1, n);
        sys.def_callsite(LocationId::from_raw(i as u32 + 1), &loc);
    }
    sys.def_thread(1, 1, "hot");
    cap.ingest_block(&sys.finish());
    let mut w = BlockWriter::new();
    let mut seq = 0;
    w.begin(Vec::new(), 1, seq, 0);
    let mut now = 1_000u64;
    w.zone_begin(now, LocationId::from_raw(1));
    for i in 0..zones {
        w.zone_begin(now, LocationId::from_raw(2));
        now += 40 + u64::from(i % 13) * 5;
        w.zone_end(now, false);
        now += 10;
        if w.len() > MAX_BLOCK_BYTES - 4096 {
            cap.ingest_block(&w.finish());
            seq += 1;
            w.begin(Vec::new(), 1, seq, 0);
        }
    }
    w.zone_end(now, false);
    cap.ingest_block(&w.finish());
    cap
}

/// Замок замеров: держится весь тест, чтобы замеры не шли параллельно.
fn serial() -> MutexGuard<'static, ()> {
    static SERIAL: Mutex<()> = Mutex::new(());
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

fn median(mut v: Vec<Duration>) -> Duration {
    v.sort_unstable();
    v[v.len() / 2]
}

/// Память истории на зону (SPEC §8.4: ≤ 40 байт/зону во вьюере).
fn memory(label: &str, cap: &Capture) {
    let m = cap.memory();
    let per = |b: usize| b as f64 / cap.zone_count() as f64;
    println!(
        "{label}: память {:.1} МиБ = {:.1} Б/зону (зоны {:.1}, индексы {:.1}, LOD {:.2}, текст {:.2}, прочее {:.2})",
        m.total() as f64 / (1024.0 * 1024.0),
        per(m.total()),
        per(m.zones),
        per(m.indexes),
        per(m.lod),
        per(m.text),
        per(m.other)
    );
}

fn run(label: &str, cap: &Capture) {
    memory(label, cap);
    let t = Instant::now();
    let snap = cap.clone();
    println!(
        "{label}: снимок истории (clone) {:?} для {} зон",
        t.elapsed(),
        snap.zone_count()
    );
    drop(snap);
    let cfg = ProfConfig::default();
    let rig = Rig::new([1920.0, 1080.0]);
    let (start, end) = (cap.start_ns(), cap.end_ns());
    let span = end - start;
    for view in [
        ProfView::Timeline,
        ProfView::Stats,
        ProfView::Flame,
        ProfView::CallTree,
    ] {
        let mut st = ProfState::new();
        st.set_paused(true);
        st.set_view(view);
        let report = |what: &str, st: &mut ProfState, windows: &[TimeRange]| {
            for w in windows.iter().take(3) {
                st.set_window(*w);
                let _ = frame(&rig, vec![], cap, &cfg, st);
            }
            let mut times = Vec::with_capacity(windows.len());
            let (mut visited, mut bars, mut runs) = (0, 0, 0);
            for w in windows {
                st.set_window(*w);
                let t = Instant::now();
                let _ = frame(&rig, vec![], cap, &cfg, st);
                times.push(t.elapsed());
                let d = *st.debug();
                visited = visited.max(d.visited_zones);
                bars = bars.max(d.bars);
                runs = runs.max(d.merged_runs);
            }
            let max = *times.iter().max().unwrap();
            println!(
                "{label} · {view:?} · {what}: медиана {:?}, макс {max:?}; визитов ≤ {visited}, полос ≤ {bars}, пачек ≤ {runs}",
                median(times),
            );
        };
        let all: Vec<_> = (0..20).map(|_| TimeRange::new(start, end)).collect();
        report("вся история", &mut st, &all);
        let w = span / 100;
        let pan: Vec<_> = (0..40)
            .map(|i| {
                let a = start + (span - w) * i / 39;
                TimeRange::new(a, a + w)
            })
            .collect();
        report("прокрутка 1 %", &mut st, &pan);
        let mid = start + span / 2;
        let zoom: Vec<_> = (0..20)
            .map(|i| TimeRange::new(mid + i * 10_000, mid + i * 10_000 + 1_000_000))
            .collect();
        report("окно 1 мс", &mut st, &zoom);
    }
}

#[test]
#[ignore = "замер: release, --ignored --nocapture"]
fn ten_million_zones_sixteen_busy_threads_1080p() {
    let _serial = serial();
    let t = Instant::now();
    let cap = busy_capture(16, 60, 10_000);
    println!(
        "16 потоков: {} зон, глубина {}, приём {:?}",
        cap.zone_count(),
        cap.max_depth(),
        t.elapsed()
    );
    run("16 потоков", &cap);
}

#[test]
#[ignore = "замер: release, --ignored --nocapture"]
fn ten_million_zones_in_one_hot_thread_1080p() {
    let _serial = serial();
    let t = Instant::now();
    let cap = hot_thread(10_000_000);
    println!("1 поток: {} зон, приём {:?}", cap.zone_count(), t.elapsed());
    run("1 поток", &cap);
}

/// Живая сессия в установившемся режиме: каждый кадр UI — приём порции
/// (16 потоков × 1 кадр работы ≈ 160 тыс. зон) и удержание по числу зон.
/// Меряется «приём + удержание» на кадр — то, что `Collector::update`
/// делает в UI-потоке.
#[test]
#[ignore = "замер: release, --ignored --nocapture"]
fn live_ingest_with_retention_per_frame() {
    let _serial = serial();
    use prof_core::Retention;
    let threads = 16u32;
    let leaves = 10_000u32;
    let mut cap = Capture::new();
    let retention = Retention {
        max_age_ns: None,
        max_zones: Some(8_000_000),
    };
    let mut times = Vec::new();
    let mut ingest = Vec::new();
    let mut src = busy_blocks(threads, leaves);
    for f in 0..160u32 {
        let blocks = src(f);
        let t = Instant::now();
        for b in &blocks {
            cap.ingest_block(b);
        }
        let ti = t.elapsed();
        let _ = cap.enforce(&retention);
        times.push((f, t.elapsed(), cap.zone_count()));
        ingest.push(ti);
    }
    println!(
        "живая: из них приём — медиана {:?} ({} зон/кадр)",
        median(ingest.iter().skip(60).copied().collect()),
        threads * (leaves + leaves / 8 + 17)
    );
    let steady: Vec<Duration> = times.iter().skip(60).map(|x| x.1).collect();
    let max = times.iter().max_by_key(|x| x.1).unwrap();
    println!(
        "живая: медиана кадра (после заполнения) {:?}, худший {:?} на кадре {} ({} зон)",
        median(steady),
        max.1,
        max.0,
        max.2
    );
    let m = cap.memory();
    println!(
        "живая: память {:.1} Б/зону при {} зонах",
        m.total() as f64 / cap.zone_count() as f64,
        cap.zone_count()
    );
}

/// Блоки одного кадра всех потоков (как `busy_capture`, порциями).
fn busy_blocks(threads: u32, leaves_per_frame: u32) -> impl FnMut(u32) -> Vec<Vec<u8>> {
    let names = ["job", "task", "leaf", "micro"];
    let mut defs_sent = false;
    let mut seqs = vec![0u64; threads as usize];
    move |f| {
        let mut out = Vec::new();
        let id = |i: u32| LocationId::from_raw(i);
        if !defs_sent {
            defs_sent = true;
            let mut sys = BlockWriter::new();
            sys.begin(Vec::new(), 0, 0, 0);
            for (i, n) in names.iter().enumerate() {
                let loc = Location::new(n, "bench.rs", 10 + i as u32, n);
                sys.def_callsite(LocationId::from_raw(i as u32 + 1), &loc);
            }
            for t in 0..threads {
                sys.def_thread(t + 1, u64::from(t) + 100, &format!("worker {t}"));
            }
            out.push(sys.finish());
        }
        for t in 0..threads {
            let stream = t + 1;
            let seq = &mut seqs[t as usize];
            let mut w = BlockWriter::new();
            w.begin(Vec::new(), stream, *seq, 0);
            *seq += 1;
            let tasks = 16u32;
            let per_task = leaves_per_frame / tasks;
            let f0 = 1_000_000 + u64::from(f) * FRAME_NS;
            let mut now = f0 + u64::from(t) * 1_000;
            w.zone_begin(now, id(1));
            let budget = (FRAME_NS - 50_000) / u64::from(tasks);
            for _ in 0..tasks {
                let task_end = now + budget;
                w.zone_begin(now, id(2));
                now += 500;
                let leaf = (budget - 1_000) / u64::from(per_task);
                for k in 0..per_task {
                    w.zone_begin(now, id(3));
                    if k % 8 == 0 {
                        w.zone_begin(now + 20, id(4));
                        w.zone_end(now + leaf / 3, false);
                    }
                    now += leaf * 3 / 4;
                    w.zone_end(now, false);
                    now += leaf / 4;
                    if w.len() > MAX_BLOCK_BYTES - 4096 {
                        out.push(w.finish());
                        w.begin(Vec::new(), stream, *seq, 0);
                        *seq += 1;
                    }
                }
                now = now.max(task_end - 100);
                w.zone_end(now, false);
                now += 100;
            }
            w.zone_end(now, false);
            out.push(w.finish());
        }
        out
    }
}

/// Сквозной живой замер: настоящий профайлер с фоновым коллектором,
/// 8 потоков пишут вложенные зоны на пределе, `LiveCollector` принимает в
/// своём потоке, UI 60 Гц: ожидание блокировки чтения и кадр панели.
#[test]
#[ignore = "замер: release, --ignored --nocapture"]
fn live_collector_keeps_ui_frames_short_under_load() {
    let _serial = serial();
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use prof_core::{LiveCollector, LocationSlot, Profiler, Retention};

    let p = Profiler::new();
    p.set_enabled(true);
    p.start_collector(Duration::from_millis(1));
    let live = LiveCollector::new(p.clone()).expect("поток приёма");
    live.set_retention(Retention {
        max_age_ns: Some(10_000_000_000),
        max_zones: Some(8_000_000),
    });
    let stop = Arc::new(AtomicBool::new(false));
    let producers: Vec<_> = (0..8)
        .map(|t| {
            let p = p.clone();
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                let (outer, inner, leaf) = (
                    LocationSlot::new(),
                    LocationSlot::new(),
                    LocationSlot::new(),
                );
                let at = |n: &'static str| Location::new(n, "live.rs", t, n);
                while !stop.load(Ordering::Relaxed) {
                    let _o = p.zone(&outer, at("outer"));
                    for _ in 0..32 {
                        let _i = p.zone(&inner, at("inner"));
                        for _ in 0..32 {
                            let _l = p.zone(&leaf, at("leaf"));
                            std::hint::black_box(0u64);
                        }
                    }
                }
            })
        })
        .collect();
    let cfg = ProfConfig {
        live: true,
        ..ProfConfig::default()
    };
    let rig = Rig::new([1920.0, 1080.0]);
    let mut st = ProfState::new();
    let (mut waits, mut frames) = (Vec::new(), Vec::new());
    let started = Instant::now();
    let v0 = live.version();
    while started.elapsed() < Duration::from_secs(4) {
        let t = Instant::now();
        let cap = live.read();
        let wait = t.elapsed();
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        drop(cap);
        let total = t.elapsed();
        waits.push(wait);
        frames.push(total);
        std::thread::sleep(Duration::from_millis(16).saturating_sub(total));
    }
    stop.store(true, Ordering::Relaxed);
    for t in producers {
        t.join().unwrap();
    }
    let zones = live.read().zone_count();
    let rec = p.recorder_stats();
    let stats = live.stats();
    println!(
        "живой коллектор: кадров {}, ожидание чтения медиана {:?} / макс {:?}, кадр панели медиана {:?} / макс {:?}",
        frames.len(),
        median(waits.clone()),
        waits.iter().max().unwrap(),
        median(frames.clone()),
        frames.iter().max().unwrap()
    );
    println!(
        "живой коллектор: в истории {zones} зон, принято {:.1} МБ за 4 с, версий {}, потеряно событий {}, выброшено блоков бэклога {}",
        stats.bytes as f64 / 1e6,
        live.version() - v0,
        rec.dropped_events,
        stats.backlog_dropped_blocks
    );
    println!(
        "живой коллектор: публикаций {}, последний снимок {:.2} мс, приём {:.0} мс за 4 с",
        stats.publishes,
        stats.last_publish_ns as f64 / 1e6,
        stats.ingest_ns as f64 / 1e6
    );
}

/// Учёт памяти: `threads` потоков, в каждом кадре — зоны `parse` / `mesh`
/// / `cache` с `per_frame` выделениями (размеры 16 Б–4 КиБ, стеки по
/// кругу из 8), три четверти освобождаются в следующем кадре, четверть
/// живёт до конца (утечка); кадры — отметками первого потока. Партия
/// приёма — кадр: блоки всех потоков одним снимком, как слив коллектора
/// (`Capture::ingest` сортирует партию по времени).
fn memory_capture(threads: u32, frames: u32, per_frame: u32) -> Capture {
    use prof_core::format::AllocRecord;
    let mut cap = Capture::new();
    let names = ["frame", "parse", "mesh", "cache"];
    let mut sys = BlockWriter::new();
    sys.begin(Vec::new(), 0, 0, 0);
    for (i, n) in names.iter().enumerate() {
        let mut loc = Location::new(n, "bench.rs", 10 + i as u32, n);
        if i == 0 {
            loc = loc.with_role(prof_core::Role::Frame);
        }
        sys.def_callsite(LocationId::from_raw(i as u32 + 1), &loc);
    }
    for t in 0..threads {
        sys.def_thread(t + 1, u64::from(t) + 100, &format!("worker {t}"));
    }
    let base = 0x7FF6_0000_0000u64;
    sys.def_module(1, base, 0x100_0000, r"C:\bench\app.exe");
    for s in 0..8u64 {
        sys.def_callstack(
            s as u32 + 1,
            &[
                base + 0x1000 + s * 0x100,
                base + 0x2000 + s * 0x40,
                base + 0x3000,
            ],
        );
    }
    cap.ingest_block(&sys.finish());
    let id = |i: u32| LocationId::from_raw(i);
    let mut seq = vec![0u64; threads as usize];
    // Освободить в следующем кадре: по потокам.
    let mut pending: Vec<Vec<u64>> = vec![Vec::new(); threads as usize];
    let mut next_ptr = 0x10_0000u64;
    for f in 0..frames {
        let f0 = 1_000_000 + u64::from(f) * FRAME_NS;
        let mut snap = prof_core::Snapshot::new();
        for t in 0..threads {
            let ti = t as usize;
            let mut w = BlockWriter::new();
            w.begin(Vec::new(), t + 1, seq[ti], 0);
            seq[ti] += 1;
            let mut now = f0 + u64::from(t) * 1_000;
            if t == 0 {
                w.frame_mark(f0, id(1));
            }
            for p in pending[ti].drain(..) {
                w.mem_free(now, p, 0, 0);
                now += 50;
            }
            let per_zone = per_frame / 3;
            for z in 0..3u32 {
                w.zone_begin(now, id(2 + z));
                for k in 0..per_zone {
                    let size = 16u64 << (k % 9);
                    let ptr = next_ptr;
                    next_ptr += 0x1000;
                    now += 100;
                    w.mem_alloc(
                        now,
                        &AllocRecord {
                            ptr,
                            size,
                            align: 8,
                            callstack: (k % 8) + 1,
                            ..AllocRecord::default()
                        },
                    );
                    if k % 4 != 0 {
                        pending[ti].push(ptr);
                    }
                }
                now += 100;
                w.zone_end(now, false);
            }
            snap.blocks.push(prof_core::WireBlock {
                stream_id: t + 1,
                bytes: w.finish(),
                ..prof_core::WireBlock::default()
            });
        }
        cap.ingest(&snap);
    }
    cap
}

#[test]
#[ignore = "замер: release, --ignored --nocapture"]
fn memory_view_on_two_million_events_1080p() {
    let _serial = serial();
    let t = Instant::now();
    let cap = memory_capture(4, 600, 480);
    let m = cap.mem();
    println!(
        "память: {} событий, живых {}, пулов {}, приём {:?}",
        m.events().len(),
        m.live_len(),
        m.pools().len(),
        t.elapsed()
    );
    let t = Instant::now();
    let r = prof_core::analysis::memory_report(
        &cap,
        &prof_core::analysis::MemoryQuery::new(cap.time_range()),
    );
    println!(
        "memory_report по всей истории: {:?} (зон {}, групп утечек {}, кадров {})",
        t.elapsed(),
        r.callsites.len(),
        r.leaks.len(),
        r.frames.len()
    );
    let cfg = ProfConfig {
        live: false,
        ..ProfConfig::default()
    };
    let rig = Rig::new([1920.0, 1080.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    st.set_view(ProfView::Memory);
    st.set_window(cap.time_range());
    // Расчёт в фоне: от запроса до принятого отчёта (кадры идут, UI не
    // ждёт).
    let t = Instant::now();
    let mut frames = 0;
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    while st.analysis_busy() || !st.analysis_quiescent() {
        std::thread::sleep(Duration::from_millis(1));
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        frames += 1;
    }
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    println!(
        "вид «Память»: отчёт в фоне за {:?} ({frames} кадров UI за это время)",
        t.elapsed()
    );
    assert!(st.memory_report().is_some());
    for tab in egui_prof::MemoryTab::ALL {
        st.set_memory_tab(tab);
        // Дерево стеков и список выделений — фоновым расчётом раздела.
        let t = Instant::now();
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        while st.analysis_busy() || !st.analysis_quiescent() {
            std::thread::sleep(Duration::from_millis(1));
            let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        }
        let job = t.elapsed();
        for _ in 0..3 {
            let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        }
        match tab {
            egui_prof::MemoryTab::Stacks => println!(
                "вид «Память» · стеки: расчёт с отчётом {job:?}, узлов {}, досчёт {:?}",
                st.memory_stack_tree()
                    .map_or(0, prof_core::analysis::StackTree::len),
                st.memory_cache_stats()
            ),
            egui_prof::MemoryTab::Allocations => println!(
                "вид «Память» · выделения: расчёт с отчётом {job:?}, строк {:?}, ячеек за кадр {}",
                st.memory_alloc_count(),
                st.debug().mem_list_cells
            ),
            _ => {}
        }
        let mut times = Vec::new();
        for _ in 0..20 {
            let t = Instant::now();
            let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
            times.push(t.elapsed());
        }
        let max = *times.iter().max().unwrap();
        println!(
            "вид «Память» · {tab:?}: кадр медиана {:?}, макс {max:?}",
            median(times)
        );
        if tab == egui_prof::MemoryTab::Allocations {
            let cells = st.debug().mem_list_cells;
            assert!(cells > 0 && cells < 100 * 9, "O(видимых строк): {cells}");
        }
    }
    // Таймлайн с дорожками памяти: вся история и прокрутка 1 %.
    st.set_view(ProfView::Timeline);
    let (start, end) = (cap.start_ns(), cap.end_ns());
    let span = end - start;
    for (what, windows) in [
        ("вся история", vec![TimeRange::new(start, end); 20]),
        (
            "прокрутка 1 %",
            (0..40)
                .map(|i| {
                    let a = start + (span - span / 100) * i / 39;
                    TimeRange::new(a, a + span / 100)
                })
                .collect(),
        ),
    ] {
        let mut times = Vec::new();
        let mut buckets = 0;
        for w in &windows {
            st.set_window(*w);
            let t = Instant::now();
            let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
            times.push(t.elapsed());
            buckets = buckets.max(st.debug().mem_buckets);
        }
        let max = *times.iter().max().unwrap();
        println!(
            "таймлайн с памятью · {what}: кадр медиана {:?}, макс {max:?}; корзин ≤ {buckets}",
            median(times)
        );
    }
}

/// Анимированный масштаб колесом (камера, аудит UI этап 2) на ~1 млн зон,
/// 16 потоков, 1080p: кадры анимации не дороже кадра без неё (LOD —
/// `O(пикселей)` на каждом промежуточном окне), число кадров конечно.
#[test]
#[ignore = "замер: release, --ignored --nocapture"]
fn animated_zoom_on_a_million_zones_1080p() {
    let _serial = serial();
    let cap = busy_capture(16, 6, 10_000);
    let cfg = ProfConfig::default();
    let rig = Rig::new([1920.0, 1080.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    st.set_window(TimeRange::new(cap.start_ns(), cap.end_ns()));
    for _ in 0..3 {
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    }
    let mut still = Vec::new();
    for _ in 0..20 {
        let t = Instant::now();
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        still.push(t.elapsed());
    }
    let p = st.timeline_rect().center();
    let (mut anim, mut visited, mut rounds_frames) = (Vec::new(), 0, Vec::new());
    for round in 0..8 {
        // Щелчки колеса: четыре раза ближе, затем обратно.
        let dy = if round < 4 { 120.0 } else { -120.0 };
        let _ = frame(
            &rig,
            vec![
                egui::Event::PointerMoved(p),
                egui_test_rig::ev::wheel(egui::vec2(0.0, dy), egui::Modifiers::NONE),
            ],
            &cap,
            &cfg,
            &mut st,
        );
        let mut n = 0;
        while st.is_animating() {
            let t = Instant::now();
            let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
            anim.push(t.elapsed());
            visited = visited.max(st.debug().visited_zones);
            n += 1;
            assert!(n < 120, "анимация конечна");
        }
        rounds_frames.push(n);
    }
    let (still_med, anim_med) = (median(still), median(anim.clone()));
    let anim_max = *anim.iter().max().unwrap();
    println!(
        "анимированный масштаб: {} зон, кадр без анимации медиана {still_med:?}, \
         анимации медиана {anim_med:?} / макс {anim_max:?}; кадров на щелчок {rounds_frames:?}; \
         визитов ≤ {visited}",
        cap.zone_count()
    );
    // O(пикселей): столбцы × глубины × потоки (с запасом вдвое).
    let bound = (1920.0 / cfg.lod_px) as usize * 4 * 16 * 2;
    assert!(visited <= bound, "визитов {visited} > {bound}");
    assert!(
        anim_med <= still_med * 3 + Duration::from_millis(1),
        "кадр анимации дороже прежнего бюджета: {anim_med:?} vs {still_med:?}"
    );
}

/// Виды по выделению (аудит UI, этап 3) на ~1 млн зон, 16 потоков,
/// 1080p: статистика, флейм-граф и дерево вызовов выделения считаются в
/// фоне — кадры UI за время расчёта не ждут его (для сравнения —
/// тот же расчёт в кадре).
#[test]
#[ignore = "замер: release, --ignored --nocapture"]
fn selection_views_on_a_million_zones_in_background() {
    use egui_prof::ViewScope;
    let _serial = serial();
    let cap = busy_capture(16, 6, 10_000);
    let range = TimeRange::new(cap.start_ns(), cap.end_ns());
    let t = Instant::now();
    let rows = cap.stats(range);
    let sync_stats = t.elapsed();
    let t = Instant::now();
    let mut tree = prof_core::CallTree::default();
    cap.call_tree_into(
        &prof_core::TreeQuery {
            range,
            thread: None,
            include_open: true,
            now_ns: cap.end_ns(),
        },
        &mut tree,
    );
    let sync_tree = t.elapsed();
    println!(
        "выделение: {} зон; тот же расчёт в кадре — статистика {sync_stats:?} ({} строк), дерево {sync_tree:?}",
        cap.zone_count(),
        rows.len()
    );
    let cfg = ProfConfig {
        timeline_fraction: 0.5,
        ..ProfConfig::default()
    };
    let rig = Rig::new([1920.0, 1080.0]);
    for view in [ProfView::Stats, ProfView::Flame, ProfView::CallTree] {
        let mut st = ProfState::new();
        st.set_paused(true);
        st.set_view(view);
        st.set_stats_scope(ViewScope::Selection);
        st.set_flame_scope(ViewScope::Selection);
        st.set_tree_scope(ViewScope::Selection);
        st.set_window(range);
        for _ in 0..3 {
            let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        }
        st.set_selection(Some(range));
        let started = Instant::now();
        let mut times = Vec::new();
        loop {
            let t = Instant::now();
            let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
            times.push(t.elapsed());
            if !st.analysis_busy() && st.analysis_quiescent() {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(30), "расчёт завис");
            std::thread::sleep(Duration::from_millis(1));
        }
        let t = Instant::now();
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        let accept = t.elapsed();
        let total = started.elapsed();
        let max = *times.iter().max().unwrap();
        println!(
            "выделение · {view:?}: в фоне {total:?} ({} кадров UI, кадр медиана {:?} / макс {max:?}); кадр с готовым результатом {accept:?}",
            times.len(),
            median(times.clone())
        );
        // Кадры во время расчёта не ждут его: не дольше кадра 60 Гц.
        assert!(
            max < Duration::from_millis(16),
            "{view:?}: кадр ждал расчёта ({max:?})"
        );
    }
}

/// Графики на огибающей ядра (аудит UI, этап 4): 4 графика по 2,5 млн
/// точек (10 млн всего) и счётчик, 1080p — кадр таймлайна со всеми
/// дорожками графиков на всей истории, прокрутке и приближении
/// укладывается в бюджет SPEC §8.4 (≤ 4 мс); корзин — `O(пикселей)`,
/// сколько бы точек ни было в окне.
#[test]
#[ignore = "замер: release, --ignored --nocapture"]
fn plots_on_ten_million_samples_1080p() {
    let _serial = serial();
    let t = Instant::now();
    let mut cap = Capture::new();
    let mut sys = BlockWriter::new();
    sys.begin(Vec::new(), 0, 0, 0);
    for (i, name) in ["plot0", "plot1", "plot2", "plot3", "counter"]
        .into_iter()
        .enumerate()
    {
        let loc = Location::new(name, "bench.rs", 1, "bench");
        sys.def_callsite(LocationId::from_raw(i as u32 + 1), &loc);
    }
    sys.def_thread(1, 1, "main");
    cap.ingest_block(&sys.finish());
    let per = 2_500_000u64;
    let mut w = BlockWriter::new();
    let mut seq = 0;
    w.begin(Vec::new(), 1, seq, 0);
    let mut rng = 0x2545_F491_4F6C_DD1Du64;
    for k in 0..per {
        let now = 1_000 + k * 100;
        for p in 0..4u32 {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let v = (k % 1000) as f64 + (rng % 50) as f64 + f64::from(p) * 10.0;
            w.plot(now + u64::from(p), LocationId::from_raw(p + 1), v, false);
        }
        if k % 16 == 0 {
            w.plot(now, LocationId::from_raw(5), 1.0, true);
        }
        if w.len() > MAX_BLOCK_BYTES - 4096 {
            cap.ingest_block(&w.finish());
            seq += 1;
            w.begin(Vec::new(), 1, seq, 0);
        }
    }
    cap.ingest_block(&w.finish());
    let points: usize = cap.series().iter().map(|s| s.points().len()).sum();
    println!(
        "графики: {} рядов, {points} точек, приём {:?}",
        cap.series().len(),
        t.elapsed()
    );
    let cfg = ProfConfig {
        plot_h: 60.0,
        ..ProfConfig::default()
    };
    let rig = Rig::new([1920.0, 1080.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    let (start, end) = (cap.start_ns(), cap.end_ns());
    let span = end - start;
    let report = |what: &str, st: &mut ProfState, windows: &[TimeRange]| {
        for w in windows.iter().take(3) {
            st.set_window(*w);
            let _ = frame(&rig, vec![], &cap, &cfg, st);
        }
        let mut times = Vec::new();
        let mut buckets = 0;
        for w in windows {
            st.set_window(*w);
            let t = Instant::now();
            let _ = frame(&rig, vec![], &cap, &cfg, st);
            times.push(t.elapsed());
            buckets = buckets.max(st.debug().plot_buckets);
        }
        let med = median(times.clone());
        let max = *times.iter().max().unwrap();
        println!("графики · {what}: медиана {med:?}, макс {max:?}; корзин ≤ {buckets}");
        let width = st.timeline_rect().width().ceil() as usize;
        assert!(buckets <= 5 * (width + 3), "корзин {buckets}: O(пикселей)");
        assert!(
            med < Duration::from_millis(4),
            "кадр в бюджете SPEC §8.4: {med:?}"
        );
    };
    let all: Vec<_> = (0..20).map(|_| TimeRange::new(start, end)).collect();
    report("вся история", &mut st, &all);
    // Окно стоит — огибающая из кэша; здесь окно каждый кадр другое на
    // 1 нс: огибающая всей истории считается заново на каждом кадре.
    let moving: Vec<_> = (0..20)
        .map(|i| TimeRange::new(start, end - i % 2))
        .collect();
    report("вся история, пересчёт каждый кадр", &mut st, &moving);
    let w = span / 100;
    let pan: Vec<_> = (0..40)
        .map(|i| {
            let a = start + (span - w) * i / 39;
            TimeRange::new(a, a + w)
        })
        .collect();
    report("прокрутка 1 %", &mut st, &pan);
    let mid = start + span / 2;
    let zoom: Vec<_> = (0..20)
        .map(|i| TimeRange::new(mid + i * 7_919, mid + i * 7_919 + 200_000))
        .collect();
    report("окно 200 мкс", &mut st, &zoom);
}
