//! Slice oracle и `StreamSource` используют общий renderer без Clone строк.
use egui::{Id, Key, Modifiers};
use egui_test_rig::{ModifierSync, Rig, ev};
use egui_vtable::{
    ColumnDef, StreamSource, TableConfig, TableEvents, TableRow, TableSource, TableState,
    TableTheme,
};
use std::{cell::Cell, sync::Arc};

// Намеренно не Clone: адаптер не может собрать полную копию источника.
struct Row(u64);
impl TableRow for Row {
    fn cell(&self, _: usize, out: &mut String) {
        use std::fmt::Write;
        out.clear();
        write!(out, "row{}", self.0).unwrap();
    }
    fn matches(&self, _: &str) -> bool {
        self.0.is_multiple_of(2)
    }
    fn compare(&self, other: &Self, _: usize) -> std::cmp::Ordering {
        self.0.cmp(&other.0)
    }
    fn cell_editable(&self, _: usize) -> bool {
        true
    }
}
fn frame<S: TableSource<Row = Row> + ?Sized>(
    rig: &Rig,
    rows: &S,
    version: u64,
    state: &mut TableState,
    cfg: &TableConfig,
    input: Vec<egui::Event>,
) -> (Option<String>, TableEvents) {
    let mut events = TableEvents::default();
    let output = rig.frame(input, |ui| {
        events = egui_vtable::virtual_table(
            ui,
            Id::unique("source-table"),
            rows,
            version,
            &[ColumnDef::new("name").fixed(220.)],
            cfg,
            &TableTheme::default(),
            state,
        );
    });
    (output.copied_text(), events)
}

#[test]
fn wrapped_stream_filter_sort_mask_and_clipboard_match_slice_oracle() {
    let rig = Rig::new([500., 300.])
        .sync_modifiers(ModifierSync::FromKeys)
        .warmed_up();
    // Обёрнутое FIFO-окно: удержаны строки 3..10.
    let mut ring = StreamSource::new(7, 100);
    for i in 0..10 {
        assert!(ring.push(Row(i)).is_ok());
    }
    let oracle: Vec<_> = (3..10).map(Row).collect();
    assert_eq!(
        TableSource::iter(&ring).map(|r| r.0).collect::<Vec<_>>(),
        [3, 4, 5, 6, 7, 8, 9]
    );
    let mut state = TableState::new();
    state.set_filter("even");
    state.set_sort(Some((0, false)));
    state.set_row_mask(Some(Arc::from([
        true, true, false, true, false, true, true,
    ])));
    state.replace_selection(0..7);
    let cfg = TableConfig::default();
    frame(&rig, &ring, 1, &mut state, &cfg, vec![]);
    assert_eq!(state.view(), &[5, 3, 1]);
    let mut slice_state = TableState::new();
    slice_state.set_filter("even");
    slice_state.set_sort(Some((0, false)));
    slice_state.set_row_mask(state.row_mask().cloned());
    assert_eq!(
        slice_state.filtered_len(&oracle, 1, &[ColumnDef::new("name")]),
        3
    );
    assert_eq!(state.view(), slice_state.view());
    rig.ctx()
        .memory_mut(|m| m.request_focus(Id::unique("source-table")));
    let (text, event) = frame(
        &rig,
        &ring,
        1,
        &mut state,
        &cfg,
        ev::key(
            Key::C,
            Modifiers {
                ctrl: true,
                ..Default::default()
            },
        ),
    );
    assert_eq!(text.as_deref(), Some("row8\nrow6\nrow4\n"));
    assert!(event.copy_rejected.is_none());
}

struct Counted {
    rows: Vec<Row>,
    gets: Cell<usize>,
}
impl TableSource for Counted {
    type Row = Row;
    fn len(&self) -> usize {
        self.rows.len()
    }
    fn get(&self, index: usize) -> Option<&Row> {
        self.gets.set(self.gets.get() + 1);
        self.rows.get(index)
    }
}
#[test]
fn steady_identity_source_looks_up_only_viewport_without_full_materialization() {
    let rig = Rig::new([500., 240.]).warmed_up();
    let rows: Vec<Row> = (0..100_000).map(Row).collect();
    let source = Counted {
        rows,
        gets: Cell::new(0),
    };
    let mut state = TableState::new();
    let cfg = TableConfig::default();
    frame(&rig, &source, 1, &mut state, &cfg, vec![]);
    source.gets.set(0);
    frame(&rig, &source, 1, &mut state, &cfg, vec![]);
    assert!(
        source.gets.get() > 0 && source.gets.get() < 100,
        "нет обхода N retained rows в idle"
    );
    assert_eq!(
        state.filtered_len(&source, 1, &[ColumnDef::new("name")]),
        100_000
    );
    assert!(
        source.gets.get() < 100,
        "filtered_len использует уже готовый Identity"
    );
}

struct Keyed(Vec<Row>);
impl TableSource for Keyed {
    type Row = Row;
    fn len(&self) -> usize {
        self.0.len()
    }
    fn get(&self, index: usize) -> Option<&Row> {
        self.0.get(index)
    }
    fn key(&self, index: usize) -> Option<u64> {
        self.0.get(index).map(|r| r.0)
    }
}
#[test]
fn source_owned_keys_preserve_editor_and_selection_when_rows_have_no_keys() {
    let rig = Rig::new([500., 240.]).warmed_up();
    let mut source = Keyed(vec![Row(10), Row(20)]);
    let mut state = TableState::new();
    state.select(0);
    let cfg = TableConfig {
        text_editable: true,
        ..Default::default()
    };
    frame(&rig, &source, 1, &mut state, &cfg, vec![]);
    assert!(state.start_editing(0, 0, "draft-ten".into()));
    frame(&rig, &source, 1, &mut state, &cfg, vec![]);
    frame(&rig, &source, 1, &mut state, &cfg, vec![]);
    source.0.swap(0, 1);
    frame(&rig, &source, 2, &mut state, &cfg, vec![]);
    assert_eq!(state.selected().collect::<Vec<_>>(), [1]);
    let (_, event) = frame(
        &rig,
        &source,
        2,
        &mut state,
        &cfg,
        ev::key(Key::Enter, Modifiers::NONE),
    );
    assert_eq!(event.cell_edit_committed, Some((1, 0, "draft-ten".into())));
    assert!(event.cell_edit_interrupted.is_none());
}
