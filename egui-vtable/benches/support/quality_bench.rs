//! Парные whole-widget CPU/allocator замеры через общий Rig, без GPU.
#![deny(unsafe_code)]
use egui::Id;
use egui_test_rig::Rig;
use std::{hint::black_box, sync::Arc, time::Instant};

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
    // SAFETY: исходные Layout/ptr делегируются System; атомарные счётчики
    // не выделяют память, не читают блоки и не меняют контракт аллокатора.
    #[allow(unsafe_code)]
    unsafe impl GlobalAlloc for Counter {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            record(layout.size());
            // SAFETY: корректный Layout предоставлен контрактом GlobalAlloc.
            unsafe { System.alloc(layout) }
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            record(layout.size());
            // SAFETY: исходный Layout без изменений передаётся System.
            unsafe { System.alloc_zeroed(layout) }
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            // SAFETY: ptr/Layout относятся к созданному System блоку.
            unsafe { System.dealloc(ptr, layout) }
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            record(size);
            // SAFETY: исходный блок и новый размер удовлетворяют GlobalAlloc.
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

struct Row {
    id: u64,
    text: Arc<str>,
}
macro_rules! row {
    ($module:ident, $trait:ident, $($key:item)*) => {
        impl $module::$trait for Row {
            fn cell(&self, col:usize, out:&mut String) {
                out.clear();
                if col == 0 { use std::fmt::Write; write!(out,"{}",self.id).unwrap(); }
                else { out.push_str(&self.text); }
            }
            fn compare(&self,other:&Self,_:usize)->std::cmp::Ordering {self.id.cmp(&other.id)}
            fn matches(&self,needle:&str)->bool {self.text.contains(needle)}
            $($key)*
        }
    }
}
row!(
    old_table,
    TableRow,
    fn key(&self) -> Option<u64> {
        Some(self.id)
    }
);
row!(
    current_table,
    TableRow,
    fn key(&self) -> Option<u64> {
        Some(self.id)
    }
);
row!(old_tree, TreeNode,);
row!(current_tree, TreeNode,);

fn data(long: bool) -> Vec<Row> {
    let text: Arc<str> = if long {
        "профиль::нагрузка_日本_".repeat(100).into()
    } else {
        "профиль::нагрузка".into()
    };
    (0..100_000)
        .map(|id| Row {
            id,
            text: text.clone(),
        })
        .collect()
}
macro_rules! table_runner {
    ($name:ident,$module:ident) => {
        fn $name(long: bool, filtered: bool, focused: bool) -> Box<dyn FnMut()> {
            let rows = data(long);
            let rig = Rig::new([800.0, 500.0]).warmed_up();
            rig.set_focused(focused);
            if focused {
                rig.ctx().memory_mut(|m| m.request_focus(Id::new("bench")));
            }
            let cols = [
                $module::ColumnDef::new("Id").fixed(90.0),
                $module::ColumnDef::new("Name").stretch(1.0),
            ];
            let cfg = $module::TableConfig::default();
            let theme = $module::TableTheme::default();
            let mut state = $module::TableState::new();
            if filtered {
                state.set_filter("профиль");
                state.set_sort(Some((0, false)));
            }
            Box::new(move || {
                let mut shown = 0;
                drop(rig.frame(Vec::new(), |ui| {
                    shown = $module::virtual_table(
                        ui,
                        Id::new("bench"),
                        &rows,
                        1,
                        &cols,
                        &cfg,
                        &theme,
                        &mut state,
                    )
                    .shown
                }));
                assert_eq!(black_box(shown), 100_000);
            })
        }
    };
}
table_runner!(table_old, old_table);
table_runner!(table_current, current_table);
macro_rules! tree_runner {
    ($name:ident,$module:ident,$table:ident) => {
        fn $name(long: bool, filtered: bool, focused: bool) -> Box<dyn FnMut()> {
            let mut arena = $module::TreeArena::new();
            for row in data(long) {
                arena.add_root(row);
            }
            let rig = Rig::new([800.0, 500.0]).warmed_up();
            rig.set_focused(focused);
            if focused {
                rig.ctx().memory_mut(|m| m.request_focus(Id::new("bench")));
            }
            let cols = [
                $table::ColumnDef::new("Id").fixed(90.0),
                $table::ColumnDef::new("Name").stretch(1.0),
            ];
            let cfg = $module::TreeConfig::default();
            let theme = $table::TableTheme::default();
            let mut state = $module::TreeState::new();
            if filtered {
                state.set_filter("профиль");
                state.set_sort(Some((0, false)));
            }
            Box::new(move || {
                let mut shown = 0;
                drop(rig.frame(Vec::new(), |ui| {
                    shown = $module::virtual_tree(
                        ui,
                        Id::new("bench"),
                        &mut arena,
                        &cols,
                        &cfg,
                        &theme,
                        &mut state,
                    )
                    .shown
                }));
                assert_eq!(black_box(shown), 100_000);
            })
        }
    };
}
tree_runner!(tree_old, old_tree, old_table);
tree_runner!(tree_current, current_tree, current_table);

fn measure(frame: &mut dyn FnMut(), count: usize) -> (f64, f64, f64) {
    let start = Instant::now();
    for _ in 0..count {
        frame();
    }
    let ns = start.elapsed().as_nanos() as f64 / count as f64;
    allocation::start();
    for _ in 0..50 {
        frame();
    }
    let (calls, bytes) = allocation::finish();
    (ns, calls as f64 / 50.0, bytes as f64 / 50.0)
}
fn main() {
    if std::env::args().any(|a| a == "--layout") {
        println!("row_bytes={}", std::mem::size_of::<Row>());
        println!(
            "baseline_node_bytes={}",
            std::mem::size_of::<old_tree::Node<Row>>()
        );
        println!(
            "current_node_bytes={}",
            std::mem::size_of::<current_tree::Node<Row>>()
        );
        println!(
            "baseline_table_state_bytes={}",
            std::mem::size_of::<old_table::TableState>()
        );
        println!(
            "current_table_state_bytes={}",
            std::mem::size_of::<current_table::TableState>()
        );
        println!(
            "baseline_tree_state_bytes={}",
            std::mem::size_of::<old_tree::TreeState>()
        );
        println!(
            "current_tree_state_bytes={}",
            std::mem::size_of::<current_tree::TreeState>()
        );
        return;
    }

    let control = std::env::args().any(|s| s == "--old-old");
    let list = std::env::args().any(|s| s == "--list");
    let selected = std::env::args().find_map(|s| s.strip_prefix("--scene=").map(str::to_owned));
    let mut matched = false;
    if !list {
        println!("scene,rep,order,version,ns_frame,alloc_calls_frame,requested_bytes_frame");
    }
    for focused in [false, true] {
        for tree in [false, true] {
            for (long, filtered) in [(false, false), (true, false), (false, true)] {
                let scene = format!(
                    "{}-{}-{}",
                    if focused { "focused" } else { "unfocused" },
                    if tree { "tree" } else { "table" },
                    if long {
                        "long"
                    } else if filtered {
                        "filtered-sort"
                    } else {
                        "short"
                    }
                );
                if selected.as_ref().is_some_and(|s| s != &scene) {
                    continue;
                }
                matched = true;
                if list {
                    println!("{scene}");
                    continue;
                }
                let mut old = if tree {
                    tree_old(long, filtered, focused)
                } else {
                    table_old(long, filtered, focused)
                };
                let mut current = match (tree, control) {
                    (true, true) => tree_old(long, filtered, focused),
                    (true, false) => tree_current(long, filtered, focused),
                    (false, true) => table_old(long, filtered, focused),
                    (false, false) => table_current(long, filtered, focused),
                };
                for _ in 0..10 {
                    old();
                    current();
                }
                for rep in 0..12 {
                    let order = if rep % 2 == 0 {
                        [false, true]
                    } else {
                        [true, false]
                    };
                    for (slot, is_current) in order.into_iter().enumerate() {
                        let frame = if is_current { &mut current } else { &mut old };
                        let (ns, calls, bytes) = measure(frame.as_mut(), 1000);
                        println!(
                            "{scene},{rep},{slot},{},{ns:.1},{calls:.1},{bytes:.1}",
                            if is_current { "current" } else { "old" }
                        );
                    }
                }
            }
        }
    }
    assert!(matched, "неизвестная benchmark scene");
}
