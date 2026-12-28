//! Перенос selection/cursor запрашивает только нужные уникальные ключи.
use egui::Id;
use egui_test_rig::Rig;
use egui_vtable::{ColumnDef, TableConfig, TableRow, TableState, TableTheme};

#[derive(Clone)]
struct Row(u64);
impl TableRow for Row {
    fn matches(&self, needle: &str) -> bool {
        "item".contains(needle)
    }
    fn cell(&self, _: usize, out: &mut String) {
        out.clear();
        out.push_str("item");
    }
    fn key(&self) -> Option<u64> {
        Some(self.0)
    }
    fn compare(&self, other: &Self, _: usize) -> std::cmp::Ordering {
        self.0.cmp(&other.0)
    }
}
fn frame(rig: &Rig, rows: &[Row], version: u64, state: &mut TableState) {
    rig.frame(vec![], |ui| {
        egui_vtable::virtual_table(
            ui,
            Id::unique("sparse-key-remap"),
            rows,
            version,
            &[ColumnDef::new("name").fixed(220.)],
            &TableConfig::default(),
            &TableTheme::default(),
            state,
        );
    });
}

#[test]
fn sparse_unique_selection_and_cursor_follow_reordered_objects() {
    let rig = Rig::new([400., 200.]).warmed_up();
    let mut rows: Vec<_> = (0..1000).map(Row).collect();
    let mut state = TableState::new();
    state.replace_selection([1, 998]);
    frame(&rig, &rows, 1, &mut state);
    assert_eq!(state.cursor(), Some(998));
    rows.swap(1, 401);
    rows.swap(998, 5);
    frame(&rig, &rows, 2, &mut state);
    assert_eq!(state.selected().collect::<Vec<_>>(), [5, 401]);
    assert_eq!(state.cursor(), Some(5));
    assert_eq!(
        state.selection_anchor(),
        Some(401),
        "якорь — первая строка набора и едет вместе с ней"
    );
    frame(&rig, &rows, 2, &mut state);
    assert_eq!(state.selected().collect::<Vec<_>>(), [5, 401]);
}

#[test]
fn ambiguous_requested_key_is_removed_and_never_resurrected_on_later_revision() {
    let rig = Rig::new([400., 200.]).warmed_up();
    let mut rows = vec![Row(10), Row(20), Row(30), Row(40)];
    let mut state = TableState::new();
    state.replace_selection([0, 1]);
    frame(&rig, &rows, 1, &mut state);
    rows = vec![Row(20), Row(10), Row(20), Row(40)];
    frame(&rig, &rows, 2, &mut state);
    assert_eq!(state.selected().collect::<Vec<_>>(), [1]);
    assert_eq!(
        state.cursor(),
        None,
        "не выбирать произвольный экземпляр key=20"
    );
    rows[2] = Row(30);
    frame(&rig, &rows, 3, &mut state);
    assert_eq!(state.selected().collect::<Vec<_>>(), [1]);
    assert_eq!(state.cursor(), None);
}

#[test]
fn unrelated_duplicate_keys_do_not_damage_unique_requested_key() {
    let rig = Rig::new([400., 200.]).warmed_up();
    let mut rows = vec![Row(10), Row(20), Row(30)];
    let mut state = TableState::new();
    state.select(0);
    frame(&rig, &rows, 1, &mut state);
    rows = vec![Row(20), Row(20), Row(10)];
    frame(&rig, &rows, 2, &mut state);
    assert_eq!(state.selected().collect::<Vec<_>>(), [2]);
    assert_eq!(state.cursor(), Some(2));
    assert_eq!(state.selection_anchor(), Some(2));
}

#[test]
fn shift_anchor_follows_its_row_and_falls_back_to_the_cursor() {
    use egui::{Key, Modifiers};
    use egui_test_rig::ev;
    let rig = Rig::new([400., 400.])
        .sync_modifiers(egui_test_rig::ModifierSync::FromKeysAndPointer)
        .warmed_up();
    let cfg = TableConfig {
        selection: egui_vtable::Selection::Multi,
        ..TableConfig::default()
    };
    let show = |rows: &[Row], version, state: &mut TableState, input| {
        let mut changed = false;
        rig.frame(input, |ui| {
            changed = egui_vtable::virtual_table(
                ui,
                Id::unique("anchor-remap"),
                rows,
                version,
                &[ColumnDef::new("name").fixed(220.)],
                &cfg,
                &TableTheme::default(),
                state,
            )
            .selection_changed;
        });
        changed
    };
    let mut rows: Vec<_> = (0..10).map(Row).collect();
    let mut state = TableState::new();
    show(&rows, 1, &mut state, vec![]);
    // Клик по строке 2, Shift+↓ дважды: якорь 2, курсор 4.
    let row_y = 24.0 + 2.5 * 22.0;
    show(
        &rows,
        1,
        &mut state,
        ev::click(egui::pos2(50., row_y), Modifiers::NONE),
    );
    let first = state.cursor().expect("клик по строке");
    for _ in 0..2 {
        show(
            &rows,
            1,
            &mut state,
            ev::key(Key::ArrowDown, Modifiers::SHIFT),
        );
    }
    assert_eq!(state.selection_anchor(), Some(first));
    assert_eq!(state.cursor(), Some(first + 2));

    // Сверху вставили строку: всё едет на одну вниз, якорь — тоже.
    rows.insert(0, Row(100));
    assert!(show(&rows, 2, &mut state, vec![]));
    assert_eq!(state.selection_anchor(), Some(first + 1));
    assert_eq!(state.cursor(), Some(first + 3));
    show(
        &rows,
        2,
        &mut state,
        ev::key(Key::ArrowDown, Modifiers::SHIFT),
    );
    assert_eq!(
        state.selected().collect::<Vec<_>>(),
        (first + 1..=first + 4).collect::<Vec<_>>(),
        "диапазон продолжен от прежней строки"
    );

    // Строка-якорь исчезла — якорь на курсоре.
    rows.remove(first + 1);
    show(&rows, 3, &mut state, vec![]);
    assert_eq!(state.selection_anchor(), state.cursor());
    assert_eq!(state.cursor(), Some(first + 3));
}

#[test]
fn growing_a_large_selection_asks_keys_only_for_new_rows() {
    use std::cell::Cell;
    thread_local!(static ASKED: Cell<usize> = const { Cell::new(0) });
    struct Counted(u64);
    impl TableRow for Counted {
        fn matches(&self, _: &str) -> bool {
            true
        }
        fn cell(&self, _: usize, out: &mut String) {
            out.clear();
        }
        fn key(&self) -> Option<u64> {
            ASKED.set(ASKED.get() + 1);
            Some(self.0)
        }
        fn compare(&self, other: &Self, _: usize) -> std::cmp::Ordering {
            self.0.cmp(&other.0)
        }
    }
    let rig = Rig::new([400., 200.]).warmed_up();
    let rows: Vec<_> = (0..20_000).map(Counted).collect();
    let mut state = TableState::new();
    let show = |state: &mut TableState| {
        ASKED.set(0);
        rig.frame(vec![], |ui| {
            egui_vtable::virtual_table(
                ui,
                Id::unique("key-cost"),
                &rows,
                1,
                &[ColumnDef::new("name").fixed(220.)],
                &TableConfig {
                    selection: egui_vtable::Selection::Multi,
                    ..TableConfig::default()
                },
                &TableTheme::default(),
                state,
            );
        });
        ASKED.get()
    };
    state.replace_selection(0..10_000);
    assert!(show(&mut state) >= 10_000, "первый снимок — все строки");
    state.replace_selection(0..10_001);
    let asked = show(&mut state);
    assert!(asked < 200, "одна новая строка, а запросов {asked}");
}
