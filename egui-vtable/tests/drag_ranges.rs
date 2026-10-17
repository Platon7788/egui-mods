//! Перетаскивание большого выделения: payload несёт отрезки индексов, а не
//! вектор на миллион строк (аудит 2026-10-12, P8). Полный список индексов — только
//! по запросу через `RowDragPayload::rows_iter()`.

use std::cmp::Ordering;

use eframe::egui::{DragAndDrop, Event, Id, Modifiers, Pos2, Rect, UiBuilder};
use egui_test_rig::{Rig, ev};
use egui_vtable::{
    ColumnDef, DragItems, RowDragPayload, TableConfig, TableEvents, TableRow, TableState,
    TableTheme, virtual_table,
};

struct R(u32);
impl TableRow for R {
    fn cell(&self, _col: usize, out: &mut String) {
        out.clear();
        out.push_str(&self.0.to_string());
    }
    fn compare(&self, other: &Self, _col: usize) -> Ordering {
        self.0.cmp(&other.0)
    }
    fn matches(&self, _needle: &str) -> bool {
        true
    }
}

const TABLE: Rect = Rect {
    min: Pos2::new(0.0, 0.0),
    max: Pos2::new(300.0, 200.0),
};

fn row_center(i: usize) -> Pos2 {
    Pos2::new(100.0, 30.0 + 20.0 * i as f32)
}

struct H {
    rows: Vec<R>,
    cols: Vec<ColumnDef>,
    cfg: TableConfig,
    theme: TableTheme,
    state: TableState,
}

impl H {
    fn new(n: usize) -> Self {
        Self {
            rows: (0..n as u32).map(R).collect(),
            cols: vec![ColumnDef::new("a").fixed(80.0)],
            cfg: TableConfig {
                drag_rows: true,
                accept_drops: true,
                ..TableConfig::default()
            },
            theme: TableTheme::default(),
            state: TableState::new(),
        }
    }

    fn step(&mut self, rig: &Rig, events: Vec<Event>) -> TableEvents {
        let mut out = TableEvents::default();
        let _ = rig.frame(events, |ui| {
            out = ui
                .scope_builder(UiBuilder::new().max_rect(TABLE), |ui| {
                    virtual_table(
                        ui,
                        Id::unique("t"),
                        &self.rows,
                        0,
                        &self.cols,
                        &self.cfg,
                        &self.theme,
                        &mut self.state,
                    )
                })
                .inner;
        });
        out
    }

    fn drag_from(&mut self, rig: &Rig, row: usize) -> TableEvents {
        let from = row_center(row);
        let to = from + eframe::egui::Vec2::new(0.0, 40.0);
        let _ = self.step(rig, ev::press(from, Modifiers::NONE));
        let _ = self.step(rig, vec![Event::PointerMoved(from + (to - from) * 0.5)]);
        self.step(rig, vec![Event::PointerMoved(to)])
    }
}

fn rig() -> Rig {
    Rig::new([400.0, 300.0]).warmed_up()
}

fn payload(rig: &Rig) -> RowDragPayload {
    (*DragAndDrop::payload::<RowDragPayload>(rig.ctx()).expect("payload")).clone()
}

#[test]
fn a_huge_selection_travels_as_ranges() {
    let rig = rig();
    let mut h = H::new(1_000_000);
    h.state.replace_selection(3..900_000);
    h.step(&rig, vec![]);
    let _ = h.drag_from(&rig, 5);
    let p = payload(&rig);
    let DragItems::RowRanges(ranges) = &p.items else {
        panic!("ожидались отрезки, а не вектор: {:?}", p.items);
    };
    let want = 3..900_000;
    assert_eq!(ranges.ranges(), std::slice::from_ref(&want));
    assert_eq!(p.len(), 899_997);
    assert!(p.contains_row(3) && p.contains_row(899_999) && !p.contains_row(900_000));
    assert!(!p.contains_row(2));
    assert_eq!(p.row_ranges(), Some(std::slice::from_ref(&want)));
    assert_eq!(p.node_bits(), None);
    assert_eq!(
        p.rows_iter().unwrap().take(3).collect::<Vec<_>>(),
        [3, 4, 5]
    );
    // Полная материализация через итератор совпадает с отрезками.
    let rows: Vec<usize> = p.rows_iter().expect("rows_iter").collect();
    assert_eq!(rows.len(), 899_997);
    assert_eq!((rows[0], rows[rows.len() - 1]), (3, 899_999));
}

#[test]
fn own_rows_are_not_drop_targets_for_a_ranged_drag() {
    let rig = rig();
    let mut h = H::new(50_000);
    h.state.replace_selection(3..40_000);
    h.step(&rig, vec![]);
    let _ = h.drag_from(&rig, 5);
    assert!(matches!(payload(&rig).items, DragItems::RowRanges(_)));
    // Строка 1 вне выделения — цель; строка 6 в выделении — нет.
    let e = h.step(&rig, vec![Event::PointerMoved(row_center(1))]);
    assert_eq!(e.drop_hover.map(|x| x.0), Some(1));
    let e = h.step(&rig, vec![Event::PointerMoved(row_center(6))]);
    assert_eq!(e.drop_hover, None);
}

#[test]
fn a_small_selection_keeps_the_vector_payload() {
    let rig = rig();
    let mut h = H::new(1000);
    h.state.replace_selection(3..100);
    h.step(&rig, vec![]);
    let _ = h.drag_from(&rig, 5);
    let p = payload(&rig);
    assert_eq!(p.items, DragItems::Rows((3..100).collect()));
    assert_eq!(p.row_ranges(), None);
    assert!(p.contains_row(50) && !p.contains_row(100));
}

#[test]
fn a_sorted_view_keeps_the_vector_payload() {
    // Порядок отображения не совпадает с порядком источника — отрезки
    // индексов его не выразят.
    let rig = rig();
    let mut h = H::new(10_000);
    h.state.set_sort(Some((0, false)));
    h.state.replace_selection(3..8000);
    h.step(&rig, vec![]);
    let _ = h.drag_from(&rig, 5);
    assert!(matches!(payload(&rig).items, DragItems::Rows(_)));
}

#[test]
fn row_ranges_normalize_and_answer_membership() {
    use egui_vtable::RowRanges;
    let r = RowRanges::new([10..12, 3..3, 0..5, 4..8, 20..21]);
    assert_eq!(r.ranges(), &[0..8, 10..12, 20..21]);
    assert_eq!(r.len(), 11);
    assert!(!r.is_empty() && RowRanges::new([]).is_empty());
    for (row, want) in [
        (0, true),
        (7, true),
        (8, false),
        (9, false),
        (11, true),
        (12, false),
        (20, true),
    ] {
        assert_eq!(r.contains(row), want, "{row}");
    }
    assert_eq!(
        r.iter().collect::<Vec<_>>(),
        [0, 1, 2, 3, 4, 5, 6, 7, 10, 11, 20]
    );
    assert_eq!(r.clone(), r);
    // Точная длина по ходу обхода, без аллокаций и после исчерпания.
    let mut it = r.iter();
    assert_eq!(it.len(), 11);
    assert_eq!(it.nth(8), Some(10));
    assert_eq!(it.len(), 2);
    assert_eq!(it.by_ref().collect::<Vec<_>>(), [11, 20]);
    assert_eq!((it.len(), it.next()), (0, None));
}

#[test]
fn rows_iter_is_exact_for_vector_and_ranges_and_none_for_nodes() {
    let rows = RowDragPayload {
        source: Id::unique("t"),
        items: DragItems::Rows(vec![5, 1, 3]),
    };
    let it = rows.rows_iter().expect("строки таблицы");
    assert_eq!(it.len(), 3);
    assert_eq!(it.collect::<Vec<_>>(), [5, 1, 3], "порядок показа");
    let ranges = RowDragPayload {
        source: Id::unique("t"),
        items: DragItems::RowRanges(egui_vtable::RowRanges::new([0..2, 4..5])),
    };
    let it = ranges.rows_iter().expect("отрезки");
    assert_eq!(it.len(), 3);
    assert_eq!(it.collect::<Vec<_>>(), [0, 1, 4]);
    let nodes = RowDragPayload {
        source: Id::unique("t"),
        items: DragItems::Nodes(vec![1]),
    };
    assert!(nodes.rows_iter().is_none());
}

/// Стенд: `cargo test -p egui-vtable --release --test drag_ranges --
/// --ignored --nocapture perf_drag`. Кадр начала перетаскивания выделения на
/// 1 млн строк.
#[test]
#[ignore = "стенд"]
fn perf_drag_start_of_a_million_rows() {
    let rig = rig();
    let mut h = H::new(1_000_000);
    h.state.replace_selection(0..1_000_000);
    h.step(&rig, vec![]);
    let from = row_center(5);
    let _ = h.step(&rig, ev::press(from, Modifiers::NONE));
    let mut ms = 0.0_f64;
    let mut started = None;
    for dy in [12.0, 40.0] {
        let t = std::time::Instant::now();
        let e = h.step(
            &rig,
            vec![Event::PointerMoved(from + eframe::egui::Vec2::new(0.0, dy))],
        );
        ms = ms.max(t.elapsed().as_secs_f64() * 1000.0);
        started = started.or(e.drag_started);
    }
    let p = payload(&rig);
    println!(
        "perf_drag: start frame {ms:.3} ms, payload {} rows, started {started:?}",
        p.len()
    );
    assert_eq!(p.len(), 1_000_000);
}
