//! Append-follow не отменяет колесо/scroll_to того же кадра.
use egui::{Id, Key, Modifiers};
use egui_test_rig::{FrameOutput, Rig, ev};
use egui_vtable::{ColumnDef, StreamSource, TableConfig, TableRow, TableState, TableTheme};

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
fn frame(
    rig: &Rig,
    rows: &StreamSource<Row>,
    state: &mut TableState,
    input: Vec<egui::Event>,
) -> FrameOutput {
    rig.frame(input, |ui| {
        egui_vtable::virtual_table(
            ui,
            Id::unique("follow-input"),
            rows,
            0,
            &[ColumnDef::new("name").fixed(200.)],
            &TableConfig {
                auto_scroll_on_append: true,
                snap_scroll: false,
                ..Default::default()
            },
            &TableTheme::default(),
            state,
        );
    })
}
#[test]
fn tail_survives_viewport_shrink_but_manual_position_is_not_taken_back() {
    let rig = Rig::new([400.0, 2200.0]).warmed_up();
    let mut rows = StreamSource::new(1000, 1000);
    rows.push_batch((0..80).map(Row).collect()).unwrap();
    let mut state = TableState::new();
    frame(&rig, &rows, &mut state, vec![]);
    assert_eq!(state.scroll_row(), 0.0, "all rows fit");
    let small = rig.resized([400.0, 240.0]);
    let out = frame(&small, &rows, &mut state, vec![]);
    assert!(state.scroll_row() > 60.0);
    assert!(out.has_text("row79"), "shrink keeps newest visible");
    state.scroll_to_row(0);
    frame(&small, &rows, &mut state, vec![]);
    let smaller = small.resized([400.0, 180.0]);
    frame(&smaller, &rows, &mut state, vec![]);
    assert_eq!(state.scroll_row(), 0.0, "manual position survives resize");
}

#[test]
fn same_frame_append_respects_wheel_scroll_to_and_home_and_idle_append_still_follows() {
    for action in 0..4 {
        let rig = Rig::new([400., 240.]).dt(1.).warmed_up();
        let mut rows = StreamSource::new(1000, 1000);
        rows.push_batch((0..100).map(Row).collect()).unwrap();
        let mut state = TableState::new();
        state.scroll_to_row(99);
        frame(&rig, &rows, &mut state, vec![]);
        frame(&rig, &rows, &mut state, vec![]);
        let before = state.scroll_row();
        assert!(before > 80., "исходный viewport действительно на дне");
        let rect = rig
            .ctx()
            .read_response(Id::unique("follow-input"))
            .unwrap()
            .rect;
        rows.push(Row(100)).unwrap();
        let input = match action {
            0 => vec![],
            1 => vec![
                egui::Event::PointerMoved(rect.center()),
                ev::wheel(egui::vec2(0., 300.), Modifiers::NONE),
            ],
            2 => {
                state.scroll_to_row(0);
                vec![]
            }
            _ => {
                rig.ctx()
                    .memory_mut(|m| m.request_focus(Id::unique("follow-input")));
                ev::key(Key::Home, Modifiers::NONE)
            }
        };
        let output = frame(&rig, &rows, &mut state, input);
        let after = state.scroll_row();
        match action {
            0 => assert_eq!(after, before + 1., "idle append сохраняет follow"),
            1 => assert!(after < before, "wheel-up не перезаписан append-follow"),
            _ => assert_eq!(after, 0., "явный target имеет приоритет"),
        }
        if action == 2 {
            assert!(
                output.has_text("row0"),
                "scroll_to отражён в фактическом paint"
            );
        }
        rows.push(Row(101)).unwrap();
        let next = frame(&rig, &rows, &mut state, vec![]);
        if action == 0 {
            assert_eq!(state.scroll_row(), after + 1.);
        } else {
            assert!(
                state.scroll_row() <= after,
                "ручной выход из дна выключил follow"
            );
        }
        if action >= 2 {
            assert!(next.has_text("row0"));
        }
    }
}

/// Один щелчок колеса на 144 Гц при потоке строк в каждом кадре: egui
/// растягивает его на кадры, и первый сдвиг меньше половины строки.
#[test]
fn a_single_wheel_notch_leaves_the_tail_of_a_busy_log() {
    let rig = Rig::new([400., 240.]).dt(1. / 144.).warmed_up();
    let mut rows = StreamSource::new(10_000, 10_000);
    rows.push_batch((0..100).map(Row).collect()).unwrap();
    let mut state = TableState::new();
    state.scroll_to_row(99);
    frame(&rig, &rows, &mut state, vec![]);
    frame(&rig, &rows, &mut state, vec![]);
    assert!(state.is_at_bottom());
    let at = rig
        .ctx()
        .read_response(Id::unique("follow-input"))
        .unwrap()
        .rect
        .center();
    let before = state.scroll_row();
    let mut next = 100;
    let mut step = |state: &mut TableState, input| {
        rows.push(Row(next)).unwrap();
        next += 1;
        frame(&rig, &rows, state, input);
    };
    step(
        &mut state,
        vec![
            egui::Event::PointerMoved(at),
            ev::wheel(egui::vec2(0., 40.), Modifiers::NONE),
        ],
    );
    for _ in 0..60 {
        step(&mut state, vec![]);
    }
    assert!(state.scroll_row() < before, "{}", state.scroll_row());
    assert!(!state.is_at_bottom());

    // Возврат в самый низ снова цепляет конец.
    for _ in 0..60 {
        step(
            &mut state,
            vec![ev::wheel(egui::vec2(0., -400.), Modifiers::NONE)],
        );
    }
    assert!(state.is_at_bottom());
    let tail = state.scroll_row();
    step(&mut state, vec![]);
    assert_eq!(state.scroll_row(), tail + 1.);
}
