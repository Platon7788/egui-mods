//! Недоверенные FIFO сертификаты сбрасывают identity, сохраняя черновик.
use egui_test_rig::Rig;
use egui_vtable::{
    CellEditInterruptionReason, ColumnDef, FifoWindow, SourceResetReason, SourceSync, StreamSource,
    TableConfig, TableEvents, TableRow, TableSource, TableState, TableTheme,
};
use std::sync::Arc;

#[derive(Debug)]
struct Row(u64);
impl TableRow for Row {
    fn cell(&self, _: usize, out: &mut String) {
        out.clear();
        out.push_str(&self.0.to_string());
    }
    fn compare(&self, other: &Self, _: usize) -> std::cmp::Ordering {
        self.0.cmp(&other.0)
    }
    fn matches(&self, _: &str) -> bool {
        true
    }
    fn cell_editable(&self, _: usize) -> bool {
        true
    }
}
struct Certified {
    rows: Vec<Row>,
    identity: Option<u64>,
    window: Option<FifoWindow>,
}
fn certified(first: u64, next: u64, len: usize) -> Certified {
    Certified {
        rows: (0..len).map(|i| Row(i as u64)).collect(),
        identity: Some(7),
        window: Some(FifoWindow {
            source_id: 7,
            content_revision: 0,
            first_sequence: first,
            next_sequence: next,
        }),
    }
}
impl TableSource for Certified {
    type Row = Row;
    fn len(&self) -> usize {
        self.rows.len()
    }
    fn get(&self, i: usize) -> Option<&Row> {
        self.rows.get(i)
    }
    fn key(&self, i: usize) -> Option<u64> {
        (i < self.rows.len()).then_some(i as u64)
    }
    fn source_id(&self) -> Option<u64> {
        self.identity
    }
    fn fifo_window(&self) -> Option<FifoWindow> {
        self.window
    }
}
fn frame<S: TableSource<Row = Row> + ?Sized>(
    rig: &Rig,
    source: &S,
    state: &mut TableState,
) -> TableEvents {
    let mut event = TableEvents::default();
    rig.frame(vec![], |ui| {
        event = egui_vtable::virtual_table_source(
            ui,
            egui::Id::new("source-contract"),
            source,
            0,
            &[ColumnDef::new("name")],
            &TableConfig {
                text_editable: true,
                ..Default::default()
            },
            &TableTheme::default(),
            state,
        );
    });
    event
}

#[test]
fn invalid_windows_clear_intents_and_masks_but_keep_original_and_full_draft() {
    let mut missing = certified(100, 103, 3);
    missing.window = None;
    let mut mismatched_identity = certified(100, 103, 3);
    mismatched_identity.window.as_mut().unwrap().source_id = 8;
    for bad in [
        certified(103, 100, 3),
        certified(100, 104, 3),
        certified(0, u64::MAX, 3),
        certified(u64::MAX - 1, u64::MAX, 3),
        mismatched_identity,
        missing,
    ] {
        let rig = Rig::new([400., 200.]).warmed_up();
        let valid = certified(100, 103, 3);
        let mut state = TableState::new();
        state.set_row_mask(Some(Arc::from([true, true, true])));
        frame(&rig, &valid, &mut state);
        state.select(1);
        assert!(state.start_editing(1, 0, "полный черновик 🦀".into()));
        frame(&rig, &valid, &mut state);
        let event = frame(&rig, &bad, &mut state);
        assert_eq!(
            event.source_sync,
            Some(SourceSync::Reset(SourceResetReason::InvalidWindow))
        );
        assert_eq!(state.selection_len(), 0);
        assert_eq!(state.cursor(), None);
        assert!(state.row_mask().unwrap().is_empty());
        let interrupted = event.cell_edit_interrupted.unwrap();
        assert_eq!(
            interrupted.reason,
            CellEditInterruptionReason::IdentityChanged
        );
        assert_eq!(interrupted.original, "1");
        assert_eq!(interrupted.draft, "полный черновик 🦀");
        assert!(
            frame(&rig, &bad, &mut state)
                .cell_edit_interrupted
                .is_none()
        );
        assert_eq!(state.take_edit_draft().unwrap().draft, "полный черновик 🦀");
    }
}

#[test]
fn regressions_of_either_fifo_boundary_reset_without_reusing_local_indices() {
    for bad in [
        certified(99, 102, 3),
        certified(99, 104, 5),
        certified(100, 102, 2),
    ] {
        let rig = Rig::new([400., 200.]).warmed_up();
        let mut state = TableState::new();
        frame(&rig, &certified(100, 103, 3), &mut state);
        state.select(1);
        let event = frame(&rig, &bad, &mut state);
        assert_eq!(
            event.source_sync,
            Some(SourceSync::Reset(SourceResetReason::NonMonotonicWindow))
        );
        assert_eq!(state.selection_len(), 0);
        assert_eq!(state.cursor(), None);
        assert_eq!(frame(&rig, &bad, &mut state).source_sync, None);
    }
}

#[test]
fn fifo_certificate_without_matching_source_identity_is_rejected() {
    for identity in [None, Some(8)] {
        let rig = Rig::new([400., 200.]).warmed_up();
        let mut bad = certified(100, 103, 3);
        bad.identity = identity;
        let mut state = TableState::new();
        state.select(1);
        assert_eq!(
            frame(&rig, &bad, &mut state).source_sync,
            Some(SourceSync::Reset(SourceResetReason::InvalidWindow))
        );
        assert_eq!(state.selection_len(), 0);
    }
}

#[derive(Debug)]
struct Empty;
impl TableRow for Empty {
    fn cell(&self, _: usize, out: &mut String) {
        out.clear();
    }
    fn compare(&self, _: &Self, _: usize) -> std::cmp::Ordering {
        std::cmp::Ordering::Equal
    }
    fn matches(&self, _: &str) -> bool {
        true
    }
}
#[test]
fn zero_sized_stream_payload_keeps_bounded_window_and_distinct_sequences() {
    assert_eq!(std::mem::size_of::<Empty>(), 0);
    let mut source = StreamSource::new(3, 8);
    source.push_batch((0..8).map(|_| Empty).collect()).unwrap();
    assert_eq!(source.len(), 3);
    assert_eq!(source.first_sequence(), 5);
    assert_eq!(source.next_sequence(), 8);
    assert_eq!(
        (0..3).map(|i| source.key(i).unwrap()).collect::<Vec<_>>(),
        [5, 6, 7]
    );
    assert!(source.get(3).is_none());
    let content = source.content_revision();
    assert!(source.get_mut(1).is_some());
    assert_eq!(source.content_revision(), content + 1);
    assert_eq!(
        TableSource::fifo_window(&source).unwrap().checked_len(),
        Some(3)
    );
}

#[test]
fn repeated_fifo_sync_before_frame_preserves_surviving_anchor_then_handles_its_eviction() {
    exercise_pending_anchor(false);
}

#[test]
fn cache_invalidation_between_batches_keeps_pending_anchor_identity() {
    exercise_pending_anchor(true);
}

fn exercise_pending_anchor(invalidate_between_batches: bool) {
    let rig = Rig::new([400., 200.]).warmed_up();
    let mut source = StreamSource::new(100, 100);
    source.push_batch((0..100).map(Row).collect()).unwrap();
    let mut state = TableState::new();
    state.set_filter("all");
    frame(&rig, &source, &mut state);
    state.set_scroll_row_debug(50.);
    state.select(50);
    source.push_batch((100..125).map(Row).collect()).unwrap();
    assert_eq!(
        state.filtered_len_source(&source, 0, &[ColumnDef::new("name")]),
        100
    );
    if invalidate_between_batches {
        state.invalidate_view();
    }
    source.push_batch((125..151).map(Row).collect()).unwrap();
    assert_eq!(
        state.filtered_len_source(&source, 0, &[ColumnDef::new("name")]),
        100
    );
    let event = frame(&rig, &source, &mut state);
    assert_eq!(state.scroll_row_debug(), 0.);
    assert_eq!(state.selection_len(), 0);
    assert_eq!(
        event.source_sync,
        Some(SourceSync::Fifo {
            appended: 51,
            evicted: 51,
            mask_requires_remap: false,
        })
    );
    assert_eq!(frame(&rig, &source, &mut state).source_sync, None);
}
