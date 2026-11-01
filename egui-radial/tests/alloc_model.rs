//! Бюджет выделений памяти при построении модели (спека §5.3, К17).
//!
//! Отдельный бинарник со счётчиком в глобальном аллокаторе; тест помечен
//! `#[ignore]` (глобальный аллокатор считает выделения всех потоков, поэтому
//! тест должен идти один):
//!
//! ```text
//! cargo test -p egui-radial --test alloc_model -- --ignored
//! ```

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use egui_radial::model::{Badge, Child, Glyph, Node, Radial, RadialBuffer, RadialId};

static ENABLED: AtomicBool = AtomicBool::new(false);
static CALLS: AtomicU64 = AtomicU64::new(0);

struct Counter;

#[global_allocator]
static GLOBAL: Counter = Counter;

// SAFETY: аргументы, владение и выравнивание без изменений передаются System;
// счётчики — атомики, сами не выделяют память.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if ENABLED.load(Relaxed) {
            CALLS.fetch_add(1, Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if ENABLED.load(Relaxed) {
            CALLS.fetch_add(1, Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

/// Число выделений внутри `f`.
fn count<R>(f: impl FnOnce() -> R) -> (R, u64) {
    CALLS.store(0, Relaxed);
    ENABLED.store(true, Relaxed);
    let r = f();
    ENABLED.store(false, Relaxed);
    (r, CALLS.load(Relaxed))
}

const LABELS: [&str; 8] = [
    "Обзор",
    "Карта",
    "Бой",
    "Склад",
    "Почта",
    "Задачи",
    "Лог",
    "Опции",
];
const NODES: usize = 64;

#[derive(Clone, Copy, Debug)]
struct Act(usize);

/// Кадр приложения: 64 узла, у каждого 0..=4 ребёнка разных видов, значки со
/// шрифтом, подсказки, бейджи; явные id у каждого третьего.
fn build<'a>(mut r: Radial<'a, Act>, hp: f32) -> Radial<'a, Act> {
    for i in 0..NODES {
        let mut n = match i % 4 {
            0 => Node::new(LABELS[i % 8], Act(i)),
            1 => Node::toggle(LABELS[i % 8], i % 2 == 0),
            2 => Node::stepper(LABELS[i % 8], hp, 0.0..=1.0, 0.05),
            _ => Node::container(LABELS[i % 8]),
        }
        .glyph(Glyph::new("\u{e88a}").font(egui::FontId::proportional(18.0)))
        .hint("подсказка")
        .badge(Badge::count(i as u32))
        .progress(hp);
        if i % 3 == 0 {
            n = n.id(("node", i));
        }
        for k in 0..(i % 5) {
            n = n.child(match k % 3 {
                0 => Child::new("Пункт", Act(i * 10 + k)),
                1 => Child::toggle("Флаг", k == 1),
                _ => Child::gauge("Уровень", hp),
            });
        }
        r.push(n);
    }
    r
}

/// Обход модели так, как его делает движок.
fn walk(r: &Radial<'_, Act>) -> usize {
    let mut seen = 0;
    for v in r.visit() {
        seen += v.data.label().len() + usize::from(v.depth);
        seen += v.data.action().map_or(0, |a| a.0);
    }
    seen += usize::from(r.find(RadialId::new(("node", 63usize))).is_some());
    seen + r.visible_len()
}

#[test]
#[ignore = "счётчик глобального аллокатора: запускать отдельно (--ignored)"]
fn building_model_twice_reuses_buffers_without_per_node_alloc() {
    // Кадр 1: первый рост буфера (допустим).
    let r = build(Radial::new(), 0.5);
    assert_eq!(r.len(), NODES);
    let mut buf: RadialBuffer<Act> = r.into_buffer();

    // Кадры 2..=4 на памяти прошлого кадра: ни одного выделения.
    for frame in 0..3 {
        let (b, allocs) = count(|| {
            let r = build(Radial::with_buffer(buf), 0.1 * frame as f32);
            assert!(walk(&r) > 0);
            r.into_buffer()
        });
        assert_eq!(
            allocs, 0,
            "кадр {frame}: выделения при переиспользовании буфера"
        );
        buf = b;
    }

    // Без буфера, но с известной вместимостью: ровно одно выделение на кадр,
    // сколько бы ни было узлов и детей (до 4 на узел).
    let (r, allocs) = count(|| build(Radial::with_capacity(NODES), 0.3));
    assert_eq!(allocs, 1, "with_capacity: одно выделение на кадр");
    drop(r);

    // Совсем без подготовки: только логарифмический рост одного Vec, не на узел.
    let (r, allocs) = count(|| build(Radial::new(), 0.3));
    assert!(
        allocs <= 8,
        "Radial::new: {allocs} выделений на {NODES} узлов"
    );
    drop(r);
}
