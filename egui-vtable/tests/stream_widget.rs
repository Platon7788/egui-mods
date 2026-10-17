//! Реальные FIFO кадры: sequence identity, recovery и стоимость callbacks.
use egui::{Id, Key, Modifiers};
use egui_test_rig::{ModifierSync, Rig, ev};
use egui_vtable::{
    CellEditInterruptionReason, ColumnDef, FifoWindow, SourceSync, StreamSource, TableConfig,
    TableEvents, TableRow, TableSource, TableState, TableTheme,
};
use std::{cell::Cell, rc::Rc, sync::Arc};

#[derive(Debug, Default)]
struct Counts {
    cells: Cell<usize>,
    matches: Cell<usize>,
    gets: Cell<usize>,
    keys: Cell<usize>,
}
impl Counts {
    fn reset(&self) {
        self.cells.set(0);
        self.matches.set(0);
        self.gets.set(0);
        self.keys.set(0);
    }
}
#[derive(Debug)]
struct Row {
    value: u64,
    text: String,
    counts: Rc<Counts>,
}
impl TableRow for Row {
    fn cell(&self, _: usize, out: &mut String) {
        self.counts.cells.set(self.counts.cells.get() + 1);
        out.clear();
        out.push_str(&self.text);
    }
    fn compare(&self, other: &Self, _: usize) -> std::cmp::Ordering {
        self.value.cmp(&other.value)
    }
    fn matches(&self, _: &str) -> bool {
        self.counts.matches.set(self.counts.matches.get() + 1);
        self.value.is_multiple_of(2)
    }
    fn cell_editable(&self, _: usize) -> bool {
        true
    }
    // key намеренно None: identity поставляет StreamSource, не Row.
}
fn row(value: u64, counts: &Rc<Counts>) -> Row {
    Row {
        value,
        text: format!("row{value}"),
        counts: counts.clone(),
    }
}
fn source(capacity: usize, counts: &Rc<Counts>) -> StreamSource<Row> {
    let mut source = StreamSource::new(capacity, 100_000);
    source
        .push_batch((0..capacity as u64).map(|i| row(i, counts)).collect())
        .unwrap();
    source
}
fn rig() -> Rig {
    Rig::new([500., 300.])
        .sync_modifiers(ModifierSync::FromKeys)
        .warmed_up()
}
fn frame<S: TableSource<Row = Row> + ?Sized>(
    rig: &Rig,
    source: &S,
    state: &mut TableState,
    cfg: &TableConfig,
    input: Vec<egui::Event>,
) -> TableEvents {
    let mut event = TableEvents::default();
    rig.frame(input, |ui| {
        event = egui_vtable::virtual_table(
            ui,
            Id::unique("stream-widget"),
            source,
            0,
            &[ColumnDef::new("name").fixed(220.)],
            cfg,
            &TableTheme::default(),
            state,
        );
    });
    event
}
fn editing() -> TableConfig {
    TableConfig {
        text_editable: true,
        ..Default::default()
    }
}

#[test]
fn surviving_editor_selection_cursor_and_anchor_follow_sequence_after_batch_eviction() {
    let rig = rig();
    let counts = Rc::new(Counts::default());
    let mut source = source(3, &counts);
    let mut state = TableState::new();
    let cfg = editing();
    state.replace_selection([0, 1]);
    let _ = state.toggle_selection(2);
    frame(&rig, &source, &mut state, &cfg, vec![]);
    assert_eq!(state.selection_anchor(), Some(2));
    assert!(state.start_editing(1, 0, "draft-one".into()));
    frame(&rig, &source, &mut state, &cfg, vec![]);
    frame(&rig, &source, &mut state, &cfg, vec![]);
    source.push(row(3, &counts)).unwrap();
    let event = frame(&rig, &source, &mut state, &cfg, vec![]);
    assert_eq!(
        event.source_sync,
        Some(SourceSync::Fifo {
            appended: 1,
            evicted: 1,
            mask_requires_remap: false
        })
    );
    assert_eq!(state.selected().collect::<Vec<_>>(), [0, 1]);
    assert_eq!(state.cursor(), Some(1));
    assert_eq!(state.selection_anchor(), Some(1));
    assert_eq!(state.editing_cell(), Some((0, 0)));
    assert!(event.cell_edit_interrupted.is_none());
    let event = frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        ev::key(Key::Enter, Modifiers::NONE),
    );
    assert_eq!(event.cell_edit_committed, Some((0, 0, "draft-one".into())));
    assert!(event.cell_edit_interrupted.is_none());
}

#[test]
fn evicted_editor_retains_exact_draft_and_reports_once_without_commit() {
    let rig = rig();
    let counts = Rc::new(Counts::default());
    let mut source = source(3, &counts);
    let mut state = TableState::new();
    let cfg = editing();
    frame(&rig, &source, &mut state, &cfg, vec![]);
    assert!(state.start_editing(0, 0, "нет потерь 🦀".into()));
    frame(&rig, &source, &mut state, &cfg, vec![]);
    source
        .push_batch(vec![row(3, &counts), row(4, &counts)])
        .unwrap();
    let event = frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        ev::key(Key::Enter, Modifiers::NONE),
    );
    assert!(event.cell_edit_committed.is_none());
    let interrupted = event
        .cell_edit_interrupted
        .expect("вытеснение не применяет draft к новой row0");
    assert_eq!(interrupted.reason, CellEditInterruptionReason::MissingCell);
    assert_eq!(interrupted.key, Some(0));
    assert_eq!(interrupted.original, "row0");
    assert_eq!(interrupted.draft, "нет потерь 🦀");
    assert!(!state.start_editing(0, 0, "replacement".into()));
    let idle = frame(&rig, &source, &mut state, &cfg, vec![]);
    assert!(idle.cell_edit_interrupted.is_none() && idle.cell_edit_committed.is_none());
    assert_eq!(state.take_edit_draft(), Some(interrupted));
}

#[test]
fn semantic_get_mut_change_interrupts_old_text_with_same_caller_version() {
    let rig = rig();
    let counts = Rc::new(Counts::default());
    let mut source = source(3, &counts);
    let mut state = TableState::new();
    let cfg = editing();
    frame(&rig, &source, &mut state, &cfg, vec![]);
    let _ = state.start_editing(1, 0, "draft-one".into());
    frame(&rig, &source, &mut state, &cfg, vec![]);
    source.get_mut(1).unwrap().text = "external-one".into();
    let event = frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        ev::key(Key::Enter, Modifiers::NONE),
    );
    assert!(event.cell_edit_committed.is_none());
    let interrupted = event.cell_edit_interrupted.unwrap();
    assert_eq!(
        interrupted.reason,
        CellEditInterruptionReason::SourceChanged
    );
    assert_eq!(interrupted.original, "row1");
    assert_eq!(interrupted.draft, "draft-one");
}

#[test]
fn clear_and_replacement_do_not_alias_same_sequence_or_caller_version() {
    for clear in [true, false] {
        let rig = rig();
        let counts = Rc::new(Counts::default());
        let mut source = source(3, &counts);
        let mut state = TableState::new();
        let cfg = editing();
        let _ = state.set_column_width(0, 180.);
        state.select(0);
        frame(&rig, &source, &mut state, &cfg, vec![]);
        let _ = state.start_editing(0, 0, "old-source-draft".into());
        frame(&rig, &source, &mut state, &cfg, vec![]);
        let old_id = source.source_id();
        if clear {
            source.clear();
            source.push(row(0, &counts)).unwrap();
        } else {
            source = self::source(3, &counts);
        }
        assert_ne!(source.source_id(), old_id);
        let event = frame(
            &rig,
            &source,
            &mut state,
            &cfg,
            ev::key(Key::Enter, Modifiers::NONE),
        );
        assert!(matches!(event.source_sync, Some(SourceSync::Reset(_))));
        assert_eq!(state.selection_len(), 0);
        assert_eq!(state.cursor(), None);
        assert_eq!(state.column_width_override(0), Some(180.));
        assert!(event.cell_edit_committed.is_none());
        let draft = event.cell_edit_interrupted.unwrap();
        assert_eq!(draft.reason, CellEditInterruptionReason::IdentityChanged);
        assert_eq!(draft.original, "row0");
        assert_eq!(draft.draft, "old-source-draft");
        assert_eq!(state.take_edit_draft(), Some(draft));
    }
}

#[test]
fn filtered_fifo_checks_only_new_retained_tail_sorted_tail_and_mask_fail_closed() {
    let rig = rig();
    let counts = Rc::new(Counts::default());
    let mut source = source(3, &counts);
    let mut state = TableState::new();
    let cfg = TableConfig::default();
    state.set_filter("even");
    frame(&rig, &source, &mut state, &cfg, vec![]);
    assert_eq!(state.view(), &[0, 2]);
    counts.reset();
    source.push(row(3, &counts)).unwrap();
    frame(&rig, &source, &mut state, &cfg, vec![]);
    assert_eq!(counts.matches.get(), 1);
    assert_eq!(state.view(), &[1]);
    counts.reset();
    source
        .push_batch((4..12).map(|i| row(i, &counts)).collect())
        .unwrap();
    frame(&rig, &source, &mut state, &cfg, vec![]);
    assert_eq!(
        counts.matches.get(),
        3,
        "burst проверяет только новый retained хвост"
    );
    assert_eq!(state.view(), &[1]);
    counts.reset();
    frame(&rig, &source, &mut state, &cfg, vec![]);
    assert_eq!(counts.matches.get(), 0);
    state.set_sort(Some((0, false)));
    frame(&rig, &source, &mut state, &cfg, vec![]);
    counts.reset();
    source.push(row(12, &counts)).unwrap();
    frame(&rig, &source, &mut state, &cfg, vec![]);
    assert_eq!(
        counts.matches.get(),
        1,
        "под сортировкой фильтр проверяет только новый хвост (P1)"
    );
    assert_eq!(state.view(), &[2, 0]);
    state.set_sort(None);
    state.set_row_mask(Some(Arc::from([true, true, true])));
    frame(&rig, &source, &mut state, &cfg, vec![]);
    source.push(row(13, &counts)).unwrap();
    let event = frame(&rig, &source, &mut state, &cfg, vec![]);
    assert!(matches!(
        event.source_sync,
        Some(SourceSync::Fifo {
            mask_requires_remap: true,
            ..
        })
    ));
    assert!(
        state.view().is_empty(),
        "позиционная маска не выбирает чужие строки после eviction"
    );
    state.set_row_mask(Some(Arc::from([true, true, true])));
    frame(&rig, &source, &mut state, &cfg, vec![]);
    assert_eq!(state.view(), &[1]);
}

struct Counted<'a> {
    source: &'a StreamSource<Row>,
    counts: &'a Counts,
}
impl TableSource for Counted<'_> {
    type Row = Row;
    fn len(&self) -> usize {
        self.source.len()
    }
    fn get(&self, i: usize) -> Option<&Row> {
        self.counts.gets.set(self.counts.gets.get() + 1);
        self.source.get(i)
    }
    fn key(&self, i: usize) -> Option<u64> {
        self.counts.keys.set(self.counts.keys.get() + 1);
        self.source.key(i)
    }
    fn source_id(&self) -> Option<u64> {
        Some(self.source.source_id())
    }
    fn fifo_window(&self) -> Option<FifoWindow> {
        TableSource::fifo_window(self.source)
    }
}
#[test]
fn ctrl_a_on_hundred_thousand_rows_stays_compressed_and_wrap_does_not_scan_keys() {
    let rig = rig();
    let counts = Rc::new(Counts::default());
    let mut source = source(100_000, &counts);
    let mut state = TableState::new();
    let cfg = TableConfig {
        keyboard_nav: false,
        ..Default::default()
    };
    frame(
        &rig,
        &Counted {
            source: &source,
            counts: &counts,
        },
        &mut state,
        &cfg,
        vec![],
    );
    rig.ctx()
        .memory_mut(|m| m.request_focus(Id::unique("stream-widget")));
    counts.reset();
    let event = frame(
        &rig,
        &Counted {
            source: &source,
            counts: &counts,
        },
        &mut state,
        &cfg,
        ev::key(
            Key::A,
            Modifiers {
                ctrl: true,
                ..Default::default()
            },
        ),
    );
    assert!(event.selection_changed);
    assert_eq!(state.selection_len(), 100_000);
    assert!(counts.keys.get() < 100 && counts.gets.get() < 100 && counts.cells.get() < 100);
    for batch in 0..5 {
        source
            .push_batch(
                (0..10)
                    .map(|i| row(100_000 + batch * 10 + i, &counts))
                    .collect(),
            )
            .unwrap();
        counts.reset();
        frame(
            &rig,
            &Counted {
                source: &source,
                counts: &counts,
            },
            &mut state,
            &cfg,
            vec![],
        );
        assert_eq!(state.selection_len(), 100_000 - (batch as usize + 1) * 10);
        assert!(
            counts.keys.get() < 100 && counts.gets.get() < 100 && counts.cells.get() < 100,
            "FIFO remap не разворачивает bulk selection"
        );
        assert_eq!(counts.matches.get(), 0);
    }
}

#[test]
fn source_reset_cancels_actual_own_drag_and_does_not_apply_old_indices() {
    let rig = rig();
    let counts = Rc::new(Counts::default());
    let mut source = source(3, &counts);
    let mut state = TableState::new();
    let cfg = TableConfig {
        drag_rows: true,
        accept_drops: true,
        ..Default::default()
    };
    frame(&rig, &source, &mut state, &cfg, vec![]);
    frame(&rig, &source, &mut state, &cfg, vec![]);
    let rect = rig
        .ctx()
        .read_response(Id::unique("stream-widget"))
        .unwrap()
        .rect;
    let first = rect.left_top() + egui::vec2(80., 30.);
    let second = first + egui::vec2(0., 20.);
    frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        ev::press(first, Modifiers::NONE),
    );
    let started = frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        vec![egui::Event::PointerMoved(second)],
    );
    assert_eq!(started.drag_started, Some(0));
    let payload = egui::DragAndDrop::payload::<egui_vtable::RowDragPayload>(rig.ctx())
        .expect("настоящий own drag");
    assert_eq!(payload.source, Id::unique("stream-widget"));
    assert_eq!(
        payload.rows_iter().map(Iterator::collect::<Vec<_>>),
        Some(vec![0])
    );
    source.clear();
    source
        .push_batch((100..103).map(|i| row(i, &counts)).collect())
        .unwrap();
    let reset = frame(&rig, &source, &mut state, &cfg, vec![]);
    assert!(matches!(reset.source_sync, Some(SourceSync::Reset(_))));
    assert!(!reset.dragging && !reset.drop_allowed());
    assert!(egui::DragAndDrop::payload::<egui_vtable::RowDragPayload>(rig.ctx()).is_none());
    let release = frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        ev::release(first, Modifiers::NONE),
    );
    assert!(
        !release.dropped,
        "старый индекс не применяется к row100 нового source"
    );
}

#[test]
fn source_reset_keeps_foreign_drag_payload_and_accepts_its_actual_release() {
    let rig = rig();
    let counts = Rc::new(Counts::default());
    let mut source = source(3, &counts);
    let mut state = TableState::new();
    let cfg = TableConfig {
        accept_drops: true,
        ..Default::default()
    };
    frame(&rig, &source, &mut state, &cfg, vec![]);
    frame(&rig, &source, &mut state, &cfg, vec![]);
    let rect = rig
        .ctx()
        .read_response(Id::unique("stream-widget"))
        .unwrap()
        .rect;
    let target = rect.left_top() + egui::vec2(80., 30.);
    let external = Id::unique("foreign-source");
    egui::DragAndDrop::set_payload(
        rig.ctx(),
        egui_vtable::RowDragPayload {
            source: external,
            items: egui_vtable::DragItems::Rows(vec![7]),
        },
    );
    source.clear();
    source.push(row(100, &counts)).unwrap();
    let reset = frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        vec![egui::Event::PointerMoved(target)],
    );
    assert!(matches!(reset.source_sync, Some(SourceSync::Reset(_))));
    let retained = egui::DragAndDrop::payload::<egui_vtable::RowDragPayload>(rig.ctx())
        .expect("чужое намерение принадлежит другому виджету");
    assert_eq!(retained.source, external);
    let release = frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        ev::release(target, Modifiers::NONE),
    );
    assert!(release.dropped);
    assert_eq!(release.dropped_on, Some(0));
    assert_eq!(release.drop_payload.unwrap().source, external);
}

#[test]
fn fifo_eviction_cancels_actual_own_drag_before_indices_can_alias() {
    let rig = rig();
    let counts = Rc::new(Counts::default());
    let mut source = source(3, &counts);
    let mut state = TableState::new();
    let cfg = TableConfig {
        drag_rows: true,
        accept_drops: true,
        ..Default::default()
    };
    frame(&rig, &source, &mut state, &cfg, vec![]);
    frame(&rig, &source, &mut state, &cfg, vec![]);
    let rect = rig
        .ctx()
        .read_response(Id::unique("stream-widget"))
        .unwrap()
        .rect;
    let first = rect.left_top() + egui::vec2(80., 30.);
    let second = first + egui::vec2(0., 20.);
    frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        ev::press(first, Modifiers::NONE),
    );
    let started = frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        vec![egui::Event::PointerMoved(second)],
    );
    assert_eq!(started.drag_started, Some(0));
    let payload = egui::DragAndDrop::payload::<egui_vtable::RowDragPayload>(rig.ctx())
        .expect("настоящий own drag");
    assert_eq!(payload.source, Id::unique("stream-widget"));
    assert_eq!(
        payload.rows_iter().map(Iterator::collect::<Vec<_>>),
        Some(vec![0])
    );
    source.push(row(100, &counts)).unwrap();
    let reset = frame(&rig, &source, &mut state, &cfg, vec![]);
    assert!(matches!(
        reset.source_sync,
        Some(SourceSync::Fifo { evicted: 1, .. })
    ));
    assert!(!reset.dragging && !reset.drop_allowed());
    assert!(egui::DragAndDrop::payload::<egui_vtable::RowDragPayload>(rig.ctx()).is_none());
    let release = frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        ev::release(first, Modifiers::NONE),
    );
    assert!(
        !release.dropped,
        "старый индекс не применяется к следующей строке после FIFO-вытеснения"
    );
}

#[test]
fn fifo_evicted_filtered_top_uses_first_survivor_instead_of_old_display_offset() {
    let rig = rig();
    let counts = Rc::new(Counts::default());
    let mut source = source(200, &counts);
    let mut state = TableState::new();
    state.set_filter("even");
    let cfg = TableConfig {
        auto_scroll_on_append: false,
        ..Default::default()
    };
    frame(&rig, &source, &mut state, &cfg, vec![]);
    state.set_scroll_row(40.25);
    frame(&rig, &source, &mut state, &cfg, vec![]);
    source
        .push_batch((200..300).map(|i| row(i, &counts)).collect())
        .unwrap();
    frame(&rig, &source, &mut state, &cfg, vec![]);
    assert_eq!(
        state.scroll_row(),
        0.25,
        "первая surviving even строка, сохранена дробная часть"
    );
    assert_eq!(source.first_sequence(), 100);
}

#[test]
fn fifo_eviction_in_identity_view_keeps_top_row() {
    let rig = rig();
    let counts = Rc::new(Counts::default());
    let mut source = source(300, &counts);
    let mut state = TableState::new();
    let cfg = TableConfig {
        auto_scroll_on_append: false,
        ..Default::default()
    };
    frame(&rig, &source, &mut state, &cfg, vec![]);
    state.set_scroll_row(100.0);
    frame(&rig, &source, &mut state, &cfg, vec![]);
    assert_eq!(state.scroll_row(), 100.0);
    let top = source.get(100).unwrap().value;
    source
        .push_batch((300..305).map(|i| row(i, &counts)).collect())
        .unwrap();
    frame(&rig, &source, &mut state, &cfg, vec![]);
    assert_eq!(state.scroll_row(), 95.0, "жертвы выше верхней строки");
    assert_eq!(source.get(95).unwrap().value, top);
    // Верхняя строка выселена — позиция остаётся (на её место встаёт следующая).
    state.set_scroll_row(0.0);
    frame(&rig, &source, &mut state, &cfg, vec![]);
    source.push(row(305, &counts)).unwrap();
    frame(&rig, &source, &mut state, &cfg, vec![]);
    assert_eq!(state.scroll_row(), 0.0);
}

#[test]
fn fifo_eviction_under_sort_keeps_top_source_row() {
    let rig = rig();
    let counts = Rc::new(Counts::default());
    let mut source = source(300, &counts);
    let mut state = TableState::new();
    let cfg = TableConfig {
        auto_scroll_on_append: false,
        ..Default::default()
    };
    state.set_sort(Some((0, true)));
    frame(&rig, &source, &mut state, &cfg, vec![]);
    state.set_scroll_row(100.0);
    frame(&rig, &source, &mut state, &cfg, vec![]);
    assert_eq!(state.scroll_row(), 100.0);
    let top = source.get(state.view()[100]).unwrap().value;
    source
        .push_batch((300..310).map(|i| row(i, &counts)).collect())
        .unwrap();
    frame(&rig, &source, &mut state, &cfg, vec![]);
    let d = state.scroll_row() as usize;
    assert_eq!(d, 90);
    assert_eq!(
        source.get(state.view()[d]).unwrap().value,
        top,
        "верхняя строка на месте"
    );
}

#[test]
fn fifo_eviction_moves_a_held_draft_with_its_surviving_row() {
    let rig = rig();
    let counts = Rc::new(Counts::default());
    let mut source = source(4, &counts);
    let mut state = TableState::new();
    let cfg = editing();
    frame(&rig, &source, &mut state, &cfg, vec![]);
    assert!(state.start_editing(2, 0, "draft-two".into()));
    frame(&rig, &source, &mut state, &cfg, vec![]);
    source.get_mut(2).unwrap().text = "external-two".into();
    let event = frame(&rig, &source, &mut state, &cfg, vec![]);
    let interrupted = event.cell_edit_interrupted.expect("правка извне");
    assert_eq!((interrupted.row, interrupted.key), (2, Some(2)));
    // Черновик удержан (не забран); выселяем одну строку перед ним.
    source.push(row(4, &counts)).unwrap();
    frame(&rig, &source, &mut state, &cfg, vec![]);
    let draft = state.take_edit_draft().expect("черновик удержан");
    assert_eq!(draft.row, 1, "индекс едет вместе со строкой");
    assert_eq!(draft.key, Some(2), "identity — sequence");
    assert_eq!(source.key(draft.row), draft.key);
    assert_eq!(draft.draft, "draft-two");
}
