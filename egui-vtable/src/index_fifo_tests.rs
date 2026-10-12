//! Медленная Vec-модель проверяет абсолютный FIFO индекс и panic retry.
use super::*;
use crate::{FifoWindow, TableRow, TableSource};
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
struct Metrics {
    matches: Cell<usize>,
    gets: Cell<usize>,
    compares: Cell<usize>,
    panic_sequence: Cell<Option<u64>>,
}
struct Row {
    sequence: u64,
    visible: bool,
    weight: u64,
    metrics: Rc<Metrics>,
}
impl TableRow for Row {
    fn cell(&self, _: usize, _: &mut String) {}
    fn compare(&self, other: &Self, col: usize) -> std::cmp::Ordering {
        self.metrics.compares.set(self.metrics.compares.get() + 1);
        if col == 1 {
            return self.weight.cmp(&other.weight);
        }
        self.sequence.cmp(&other.sequence)
    }
    fn matches(&self, filter: &str) -> bool {
        self.metrics.matches.set(self.metrics.matches.get() + 1);
        if self.metrics.panic_sequence.get() == Some(self.sequence) {
            self.metrics.panic_sequence.set(None);
            panic!("однократный отказ callback");
        }
        filter == "all" || self.visible
    }
}
struct Source {
    rows: Vec<Row>,
    first: u64,
    next: u64,
    revision: u64,
    metrics: Rc<Metrics>,
}
impl Source {
    fn new(first: u64, len: usize) -> Self {
        let mut source = Self {
            rows: Vec::new(),
            first,
            next: first,
            revision: 0,
            metrics: Rc::new(Metrics::default()),
        };
        source.append(len, len.max(1));
        source
    }
    fn append(&mut self, count: usize, capacity: usize) {
        for _ in 0..count {
            let sequence = self.next;
            self.next = self.next.checked_add(1).unwrap();
            self.rows.push(Row {
                sequence,
                visible: sequence.is_multiple_of(2),
                weight: sequence.wrapping_mul(2_654_435_761) % 997,
                metrics: self.metrics.clone(),
            });
        }
        if self.rows.len() > capacity {
            self.rows.drain(..self.rows.len() - capacity);
        }
        self.first = self.next - self.rows.len() as u64;
    }
    fn reset_counters(&self) {
        self.metrics.compares.set(0);
        self.metrics.matches.set(0);
        self.metrics.gets.set(0);
    }
    fn oracle(&self, filter: &str) -> Vec<usize> {
        self.rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| (filter == "all" || row.visible).then_some(i))
            .collect()
    }
}
impl TableSource for Source {
    type Row = Row;
    fn len(&self) -> usize {
        self.rows.len()
    }
    fn get(&self, index: usize) -> Option<&Row> {
        self.metrics.gets.set(self.metrics.gets.get() + 1);
        self.rows.get(index)
    }
    fn source_id(&self) -> Option<u64> {
        Some(1)
    }
    fn fifo_window(&self) -> Option<FifoWindow> {
        Some(FifoWindow {
            source_id: 1,
            first_sequence: self.first,
            next_sequence: self.next,
            content_revision: self.revision,
        })
    }
}

#[test]
fn fifo_wrap_bursts_near_max_match_vec_oracle_and_only_visit_new_retained_tail() {
    let mut source = Source::new(u64::MAX - 100_000, 32);
    let mut cache = IndexCache::default();
    cache.ensure(&source, &(), 0, "even", None, false, None);
    for step in 0..2500 {
        let batch = if step % 43 == 0 { 100 } else { step % 17 + 1 };
        source.append(batch, 32);
        source.reset_counters();
        let view = cache.ensure(&source, &(), 0, "even", None, false, None);
        let expected = source.oracle("even");
        assert_eq!(view.iter().collect::<Vec<_>>(), expected);
        for (display, &src) in expected.iter().enumerate() {
            assert_eq!(view.get(display), Some(src));
            assert_eq!(view.position(src), Some(display));
        }
        assert_eq!(view.position(usize::MAX), None);
        assert_eq!(source.metrics.matches.get(), batch.min(32));
        assert_eq!(source.metrics.gets.get(), batch.min(32));
        assert_eq!(cache.view(), expected);
        source.reset_counters();
        cache.ensure(&source, &(), 0, "even", None, false, None);
        assert_eq!(source.metrics.matches.get(), 0);
        assert_eq!(source.metrics.gets.get(), 0);
    }
    let ViewRepr::Fifo { sequences, .. } = &cache.repr else {
        panic!("FIFO specialization")
    };
    assert!(
        sequences.len() < 1024 + 3 * 32,
        "мёртвый prefix ограничен амортизированной compaction"
    );
}

fn sorted_oracle(source: &Source, filter: &str, asc: bool) -> Vec<usize> {
    let mut v = source.oracle(filter);
    v.sort_by(|&a, &b| {
        let o = source.rows[a].weight.cmp(&source.rows[b].weight);
        (if asc { o } else { o.reverse() }).then(a.cmp(&b))
    });
    v
}

#[test]
fn sorted_fifo_append_and_eviction_do_not_resort_everything() {
    // P1: certified FIFO под сортировкой раньше пересортировывался целиком.
    for (filter, asc) in [("all", true), ("all", false), ("even", true)] {
        let mut source = Source::new(1_000, 2_000);
        let mut cache = IndexCache::default();
        let sort = Some((1, asc));
        cache.ensure(&source, &(), 0, filter, sort, false, None);
        for step in 0..60_usize {
            let batch = if step % 13 == 0 { 3_000 } else { step % 9 + 1 };
            source.append(batch, 2_000);
            source.reset_counters();
            let view = cache.ensure(&source, &(), 0, filter, sort, false, None);
            assert_eq!(
                view.iter().collect::<Vec<_>>(),
                sorted_oracle(&source, filter, asc),
                "{filter} asc={asc} step={step}"
            );
            if batch < 2_000 {
                let used = source.metrics.compares.get();
                assert!(used < 600, "step {step}: {used} compare, Δ={batch}, n=2000");
            }
        }
        source.reset_counters();
        cache.ensure(&source, &(), 0, filter, sort, false, None);
        assert_eq!(
            source.metrics.compares.get(),
            0,
            "без изменений — без compare"
        );
    }
}

#[test]
fn interrupted_fifo_tail_rebuilds_instead_of_appending_duplicate_on_retry() {
    let mut source = Source::new(0, 4);
    let mut cache = IndexCache::default();
    cache.ensure(&source, &(), 0, "all", None, false, None);
    source.append(2, 5); // [1,6): seq4 успевает добавиться до panic на seq5.
    source.metrics.panic_sequence.set(Some(5));
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            cache.ensure(&source, &(), 0, "all", None, false, None);
        }))
        .is_err()
    );
    assert!(cache.invalidated);
    let expected = source.oracle("all");
    assert_eq!(
        cache
            .ensure(&source, &(), 0, "all", None, false, None)
            .iter()
            .collect::<Vec<_>>(),
        expected
    );
    assert_eq!(cache.view(), expected);
    assert!(!cache.invalidated);
}

#[test]
fn content_revision_sort_mask_and_caller_revision_force_canonical_fallback() {
    let mut source = Source::new(10, 8);
    let mut cache = IndexCache::default();
    cache.ensure(&source, &(), 0, "even", None, false, None);
    source.rows[0].visible = false;
    source.revision += 1;
    source.reset_counters();
    assert_eq!(
        cache
            .ensure(&source, &(), 0, "even", None, false, None)
            .iter()
            .collect::<Vec<_>>(),
        source.oracle("even")
    );
    assert_eq!(source.metrics.matches.get(), 8);
    source.reset_counters();
    cache.ensure(&source, &(), 1, "even", None, false, None);
    assert_eq!(source.metrics.matches.get(), 8);
    let expected: Vec<_> = source.oracle("even").into_iter().rev().collect();
    assert_eq!(
        cache
            .ensure(&source, &(), 1, "even", Some((0, false)), false, None)
            .iter()
            .collect::<Vec<_>>(),
        expected
    );
    let mask: Arc<[bool]> = Arc::from([false, false, true, false, false, false, true, false]);
    assert_eq!(
        cache
            .ensure(&source, &(), 1, "even", None, false, Some(&mask))
            .iter()
            .collect::<Vec<_>>(),
        [2, 6]
    );
    assert!(matches!(cache.repr, ViewRepr::Mapped { .. }));
}
