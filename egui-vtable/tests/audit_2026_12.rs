//! Ошибки аудита 2026-12-29: клик по строке без ключа, payload чужого окна,
//! пробуждение окна очередью.
use egui::{DragAndDrop, Id, Modifiers, PointerButton, Pos2, ViewportId, ViewportInfo};
use egui_test_rig::{Rig, ev};
use egui_vtable::{
    ColumnDef, DragItems, RowDragPayload, StreamQueue, TableConfig, TableEvents, TableRow,
    TableState, TableTheme,
};

#[derive(Debug)]
struct Row(usize);
impl TableRow for Row {
    fn cell(&self, _: usize, out: &mut String) {
        use std::fmt::Write;
        out.clear();
        write!(out, "row{}", self.0).unwrap();
    }
    fn matches(&self, _: &str) -> bool {
        true
    }
    fn compare(&self, other: &Self, _: usize) -> std::cmp::Ordering {
        self.0.cmp(&other.0)
    }
}

fn show(ui: &mut egui::Ui, rows: &[Row], state: &mut TableState) -> TableEvents {
    egui_vtable::virtual_table(
        ui,
        Id::unique("audit"),
        rows,
        0,
        &[ColumnDef::new("name").fixed(200.0)],
        &TableConfig {
            drag_rows: true,
            ..Default::default()
        },
        &TableTheme::default(),
        state,
    )
}

fn click_with_change(change: impl Fn(&mut Vec<Row>, usize)) -> Option<usize> {
    let rig = Rig::new([400.0, 300.0]).warmed_up();
    let mut rows: Vec<Row> = (0..5).map(Row).collect();
    let mut state = TableState::new();
    let p = Pos2::new(50.0, 50.0);
    let button = |pressed| ev::pointer_button(p, PointerButton::Primary, pressed, Modifiers::NONE);
    let mut clicked = None;
    for (step, events) in [
        vec![],
        vec![egui::Event::PointerMoved(p)],
        vec![button(true)],
        vec![],
        vec![button(false)],
    ]
    .into_iter()
    .enumerate()
    {
        change(&mut rows, step);
        rig.frame(events, |ui| {
            clicked = show(ui, &rows, &mut state).clicked;
        });
    }
    clicked
}

/// Дописанный хвост не двигает прежние строки: клик по строке без ключа цел.
#[test]
fn append_between_press_and_release_keeps_the_click_of_an_unkeyed_row() {
    let still = click_with_change(|_, _| {});
    assert!(still.is_some());
    let streamed = click_with_change(|rows, step| {
        if step >= 3 {
            rows.push(Row(100 + step));
        }
    });
    assert_eq!(streamed, still);
}

/// Усечение и дорастание могли подменить запись под курсором.
#[test]
fn truncation_between_press_and_release_still_cancels_the_click() {
    let clicked = click_with_change(|rows, step| match step {
        3 => rows.truncate(1),
        4 => rows.extend((0..4).map(|i| Row(100 + i))),
        _ => {}
    });
    assert_eq!(clicked, None);
}

#[test]
fn a_table_in_an_unfocused_window_keeps_a_drag_started_elsewhere() {
    let payload = |source| RowDragPayload {
        source: Id::unique(source),
        items: DragItems::Rows(vec![0]),
    };
    for (source, other_focused, kept) in [
        ("other", true, true),
        // Фокус ушёл из приложения совсем или тащили отсюда — отмена.
        ("other", false, false),
        ("audit", true, false),
    ] {
        let rig = Rig::new([400.0, 300.0]).warmed_up();
        let rows: Vec<Row> = (0..5).map(Row).collect();
        let mut state = TableState::new();
        rig.frame(vec![], |ui| {
            show(ui, &rows, &mut state);
        });
        DragAndDrop::set_payload(rig.ctx(), payload(source));
        let mut input = rig.input_at(None, vec![]);
        input.focused = false;
        input.viewports.insert(
            ViewportId::from_hash_of("other window"),
            ViewportInfo {
                focused: Some(other_focused),
                ..Default::default()
            },
        );
        rig.run(input, |ui| {
            show(ui, &rows, &mut state);
        });
        assert_eq!(
            DragAndDrop::has_payload_of_type::<RowDragPayload>(rig.ctx()),
            kept,
            "{source} {other_focused}"
        );
    }
}

#[test]
fn stream_queue_wakes_the_window_that_drains_it() {
    use std::sync::{Arc, Mutex};
    let ctx = egui::Context::default();
    let woken = Arc::new(Mutex::new(Vec::new()));
    let log = woken.clone();
    ctx.set_request_repaint_callback(move |info| log.lock().unwrap().push(info.viewport_id));
    let child = ViewportId::from_hash_of("child");
    let queue = StreamQueue::new(ctx, 4).for_viewport(child);
    let producer = queue.clone();
    std::thread::spawn(move || {
        producer.send(1).unwrap();
        producer.send(2).unwrap();
    })
    .join()
    .unwrap();
    queue.drain_into(1, &mut Vec::new()).unwrap();
    let woken = woken.lock().unwrap();
    assert!(
        !woken.is_empty() && woken.iter().all(|v| *v == child),
        "{woken:?}"
    );
}

struct Plain<const UI: bool>(usize);
impl<const UI: bool> TableRow for Plain<UI> {
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        out.push_str(&format!("{} {col}", self.0));
    }
    fn matches(&self, _: &str) -> bool {
        true
    }
    fn compare(&self, o: &Self, _: usize) -> std::cmp::Ordering {
        self.0.cmp(&o.0)
    }
    fn has_cell_ui(&self, _: usize) -> bool {
        UI
    }
}

/// `cargo test -p egui-vtable --release --test audit_2026_12 -- --ignored --nocapture`
#[test]
#[ignore = "замер, запускать вручную в release"]
fn bench_text_table_with_and_without_cell_ui() {
    fn run<const UI: bool>(rig: &egui_test_rig::Rig) -> f64 {
        let rows: Vec<_> = (0..1000).map(Plain::<UI>).collect();
        let cols: Vec<_> = (0..12)
            .map(|i| egui_vtable::ColumnDef::new(["a", "b", "c"][i % 3]).fixed(100.0))
            .collect();
        let mut state = egui_vtable::TableState::new();
        let mut best = f64::MAX;
        for _ in 0..300 {
            let t = std::time::Instant::now();
            rig.frame(vec![], |ui| {
                egui_vtable::virtual_table(
                    ui,
                    egui::Id::unique("bench"),
                    &rows,
                    0,
                    &cols,
                    &egui_vtable::TableConfig::default(),
                    &egui_vtable::TableTheme::default(),
                    &mut state,
                );
            });
            best = best.min(t.elapsed().as_secs_f64() * 1e6);
        }
        best
    }
    let rig = egui_test_rig::Rig::new([1300.0, 1000.0]).warmed_up();
    eprintln!(
        "frame: with cell_ui {:.0} µs, without {:.0} µs",
        run::<true>(&rig),
        run::<false>(&rig)
    );
}
