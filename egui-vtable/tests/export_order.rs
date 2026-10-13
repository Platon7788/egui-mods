//! `TableState::export_order`: порядок показа для экспорта + отметка свежести.
use egui::Id;
use egui_test_rig::Rig;
use egui_vtable::{
    ColumnDef, FifoWindow, TableConfig, TableRow, TableSource, TableState, TableTheme,
    virtual_table,
};

struct Row(u32, bool);
impl TableRow for Row {
    fn cell(&self, _col: usize, out: &mut String) {
        out.clear();
        out.push_str(&self.0.to_string());
    }
    fn compare(&self, other: &Self, _col: usize) -> std::cmp::Ordering {
        self.0.cmp(&other.0)
    }
    fn matches(&self, _needle: &str) -> bool {
        self.1
    }
}

fn cols() -> [ColumnDef; 3] {
    [
        ColumnDef::new("a").hideable(true).fixed(60.),
        ColumnDef::new("b").fixed(60.),
        ColumnDef::new("c").fixed(60.),
    ]
}

#[test]
fn export_order_follows_filter_sort_and_hidden_columns() {
    let rows = [Row(30, true), Row(10, true), Row(20, false), Row(5, true)];
    let cols = cols();
    let mut state = TableState::new();
    let v = state.export_order(&rows, 1, &cols);
    assert_eq!(v.order, [0, 1, 2, 3]);
    assert_eq!(v.columns, [0, 1, 2]);

    state.set_filter("x");
    state.set_sort(Some((0, true)));
    assert!(state.set_column_hidden(0, true));
    let v = state.export_order(&rows, 1, &cols);
    assert_eq!(v.order, [3, 1, 0], "фильтр + сортировка, как view()");
    assert_eq!(v.columns, [1, 2], "скрытая колонка не экспортируется");
    // Тот же ключ — без пересборки, результат тот же и совпадает с filtered_len.
    assert_eq!(state.filtered_len(&rows, 1, &cols), v.order.len());
    assert_eq!(state.export_order(&rows, 1, &cols), v);

    // Нисходящая сортировка.
    state.set_sort(Some((0, false)));
    assert_eq!(state.export_order(&rows, 1, &cols).order, [0, 1, 3]);
}

#[test]
fn stamp_detects_every_kind_of_staleness() {
    let rows = [Row(1, true), Row(2, true)];
    let cols = cols();
    let mut state = TableState::new();
    let view = state.export_order(&rows, 7, &cols);
    let stale = |s: &TableState, rows: &[Row], ver: u64| view.is_stale(s, rows, ver, &cols);
    assert!(!stale(&state, &rows, 7));
    assert!(stale(&state, &rows, 8), "версия строк");
    assert!(
        stale(&state, &[Row(1, true)], 7),
        "источник стал короче: захваченные индексы могут выйти за него"
    );
    assert!(
        !stale(&state, &[Row(1, true), Row(2, true), Row(3, true)], 7),
        "дописывание в хвост не сдвигает захваченные индексы"
    );
    let mut s = state.clone();
    s.set_filter("q");
    assert!(stale(&s, &rows, 7), "фильтр");
    let mut s = state.clone();
    s.set_sort(Some((1, true)));
    assert!(stale(&s, &rows, 7), "сортировка");
    let mut s = state.clone();
    assert!(s.set_column_hidden(0, true));
    assert!(stale(&s, &rows, 7), "набор колонок");
    let mut s = state.clone();
    s.set_row_mask(Some(vec![true, false].into()));
    assert!(stale(&s, &rows, 7), "маска");
    // Выделение, прокрутка и ширины на экспорт не влияют.
    state.select(1);
    state.scroll_to_row(1);
    assert!(state.set_column_width(1, 90.0));
    assert!(!stale(&state, &rows, 7));
}

#[test]
fn export_order_agrees_with_the_drawn_view() {
    let rows = [Row(3, true), Row(1, false), Row(2, true)];
    let cols = cols();
    let rig = Rig::new([400., 200.]).warmed_up();
    let mut state = TableState::new();
    state.set_filter("x");
    state.set_sort(Some((0, true)));
    rig.frame(vec![], |ui| {
        virtual_table(
            ui,
            Id::new("t"),
            &rows,
            1,
            &cols,
            &TableConfig::default(),
            &TableTheme::default(),
            &mut state,
        );
    });
    let drawn = state.view().to_vec();
    assert_eq!(state.export_order(&rows, 1, &cols).order, drawn);
}

#[test]
fn stamp_detects_mask_replacement_even_with_equal_content() {
    let rows = [Row(1, true), Row(2, true)];
    let cols = cols();
    let mut state = TableState::new();
    state.set_row_mask(Some(vec![true, true].into()));
    let view = state.export_order(&rows, 1, &cols);
    assert!(!view.is_stale(&state, &rows, 1, &cols));
    // Новая маска с тем же содержимым — другой Arc: снимок считается устаревшим
    // (ложноположительное безопасно, ложноотрицательное из-за ABA — нет).
    state.set_row_mask(Some(vec![true, true].into()));
    assert!(view.is_stale(&state, &rows, 1, &cols));
}

#[test]
fn stamp_detects_external_sort_flag_and_invalidate_view() {
    let rows = [Row(1, true), Row(2, true)];
    let mut state = TableState::new();
    state.set_sort(Some((0, true)));
    let plain = cols();
    let view = state.export_order(&rows, 1, &plain);
    let external = [
        ColumnDef::new("a")
            .hideable(true)
            .fixed(60.)
            .sort_external(true),
        ColumnDef::new("b").fixed(60.),
        ColumnDef::new("c").fixed(60.),
    ];
    assert!(
        view.is_stale(&state, &rows, 1, &external),
        "флаг sort_external"
    );
    assert!(!view.is_stale(&state, &rows, 1, &plain));
    state.invalidate_view();
    assert!(
        view.is_stale(&state, &rows, 1, &plain),
        "контекст matches/compare"
    );
}

/// Скользящее FIFO-окно: длина и `rows_version` постоянны, голова уезжает.
struct Fifo {
    rows: Vec<Row>,
    first: u64,
    revision: u64,
}
impl TableSource for Fifo {
    type Row = Row;
    fn len(&self) -> usize {
        self.rows.len()
    }
    fn get(&self, i: usize) -> Option<&Row> {
        self.rows.get(i)
    }
    fn source_id(&self) -> Option<u64> {
        Some(9)
    }
    fn fifo_window(&self) -> Option<FifoWindow> {
        Some(FifoWindow {
            source_id: 9,
            content_revision: self.revision,
            first_sequence: self.first,
            next_sequence: self.first + self.rows.len() as u64,
        })
    }
}

#[test]
fn stamp_detects_sliding_fifo_window_with_constant_len_and_version() {
    let cols = cols();
    let mut src = Fifo {
        rows: vec![Row(1, true), Row(2, true), Row(3, true)],
        first: 0,
        revision: 0,
    };
    let mut state = TableState::new();
    let view = state.export_order_source_with(&src, &(), 1, &cols);
    assert!(!view.is_stale(&state, &src, 1, &cols));
    // Выселили голову, добавили хвост: len и rows_version те же.
    src.rows.remove(0);
    src.rows.push(Row(4, true));
    src.first = 1;
    assert!(
        view.is_stale(&state, &src, 1, &cols),
        "first_sequence сдвинулся"
    );
    let view = state.export_order_source_with(&src, &(), 1, &cols);
    src.revision = 1;
    assert!(view.is_stale(&state, &src, 1, &cols), "content_revision");
}

// ───────────────────── разделение: данные и представление ─────────────────────

#[test]
fn view_changes_do_not_make_data_stale() {
    let rows = [Row(1, true), Row(2, true), Row(3, true)];
    let plain = cols();
    let mut state = TableState::new();
    let view = state.export_order(&rows, 1, &plain);
    let probe = |s: &TableState, cols: &[ColumnDef], what: &str| {
        assert!(!view.data_stale(s, &rows, 1), "{what}: данные те же");
        assert!(view.view_changed(s, cols), "{what}: представление другое");
        assert!(view.is_stale(s, &rows, 1, cols), "{what}: is_stale");
    };
    let mut s = state.clone();
    s.set_filter("q");
    probe(&s, &plain, "фильтр");
    let mut s = state.clone();
    s.set_sort(Some((1, true)));
    probe(&s, &plain, "сортировка");
    let mut s = state.clone();
    assert!(s.set_column_hidden(1, true));
    probe(&s, &plain, "колонки");
    let mut s = state.clone();
    s.set_row_mask(Some(vec![true, false, true].into()));
    probe(&s, &plain, "маска");
    let mut s = state.clone();
    s.set_sort(Some((0, true)));
    let sorted = s.export_order(&rows, 1, &plain);
    let external = [
        ColumnDef::new("a").fixed(60.).sort_external(true),
        ColumnDef::new("b").fixed(60.),
        ColumnDef::new("c").fixed(60.),
    ];
    assert!(!sorted.data_stale(&s, &rows, 1));
    assert!(sorted.view_changed(&s, &external), "флаг sort_external");
    // Ничего не менялось.
    assert!(!view.data_stale(&state, &rows, 1));
    assert!(!view.view_changed(&state, &plain));
    state.select(1);
    assert!(!view.view_changed(&state, &plain), "выделение не в счёт");
}

#[test]
fn data_changes_make_data_stale() {
    let rows = [Row(1, true), Row(2, true), Row(3, true)];
    let cols = cols();
    let mut state = TableState::new();
    let view = state.export_order(&rows, 4, &cols);
    assert!(!view.data_stale(&state, &rows, 4));
    assert!(view.data_stale(&state, &rows, 5), "rows_version");
    assert!(view.data_stale(&state, &rows[..2], 4), "усечение");
    assert!(
        view.data_stale(&state, &[Row(1, true)][..], 4),
        "усечение сильнее"
    );
    // invalidate_view: «данные той же длины могли поменяться молча» — данные.
    state.invalidate_view();
    assert!(view.data_stale(&state, &rows, 4), "invalidate_view");
    assert!(
        !view.view_changed(&state, &cols),
        "представление не менялось"
    );
}

#[test]
fn pure_growth_keeps_export_valid_and_reports_source_len() {
    let mut rows = vec![Row(1, true), Row(2, true), Row(3, true)];
    let cols = cols();
    let mut state = TableState::new();
    state.set_sort(Some((0, false)));
    let view = state.export_order(&rows, 1, &cols);
    assert_eq!(view.order, [2, 1, 0]);
    assert_eq!(view.source_len(), 3);
    rows.push(Row(9, true));
    rows.push(Row(0, true));
    assert!(!view.data_stale(&state, rows.as_slice(), 1), "рост ≠ смена");
    assert!(!view.is_stale(&state, rows.as_slice(), 1, &cols));
    // Захваченные индексы по-прежнему указывают на те же строки.
    let cell = |i: usize| {
        let mut s = String::new();
        rows[i].cell(0, &mut s);
        s
    };
    let exported: Vec<_> = view.order.iter().map(|&i| cell(i)).collect();
    assert_eq!(exported, ["3", "2", "1"]);
    assert!(view.source_len() < rows.len(), "хост видит рост");
}

#[test]
fn view_edits_mid_export_do_not_corrupt_the_captured_order() {
    let rows = [Row(30, true), Row(10, true), Row(20, true), Row(5, true)];
    let cols = cols();
    let mut state = TableState::new();
    state.set_sort(Some((0, true)));
    let view = state.export_order(&rows, 1, &cols);
    let render = |view: &egui_vtable::ExportView| -> Vec<String> {
        view.order
            .iter()
            .map(|&i| {
                let mut s = String::new();
                rows[i].cell(0, &mut s);
                s
            })
            .collect()
    };
    let before = render(&view);
    // Пользователь меняет фильтр/сортировку/колонки в разгар экспорта.
    state.set_filter("x");
    state.set_sort(Some((0, false)));
    assert!(state.set_column_hidden(1, true));
    assert!(!view.data_stale(&state, &rows, 1), "экспорт продолжается");
    assert_eq!(render(&view), before);
    assert_eq!(view.columns, [0, 1, 2], "колонки захвачены");
}

#[test]
fn fifo_eviction_is_data_but_pure_fifo_growth_is_not() {
    let cols = cols();
    let mut src = Fifo {
        rows: vec![Row(1, true), Row(2, true), Row(3, true)],
        first: 0,
        revision: 0,
    };
    let mut state = TableState::new();
    let view = state.export_order_source_with(&src, &(), 1, &cols);
    // Дописали в хвост, голова на месте: индексы верны.
    src.rows.push(Row(4, true));
    assert!(!view.data_stale(&state, &src, 1), "рост окна без выселения");
    // Выселение с головы при том же размере: индексы сдвинулись.
    src.rows.remove(0);
    src.first = 1;
    assert!(view.data_stale(&state, &src, 1), "голова сдвинулась");
    // Выселение + рост — длина больше исходной, но голова ушла.
    src.rows.push(Row(5, true));
    src.rows.push(Row(6, true));
    assert!(view.data_stale(&state, &src, 1), "выселение с ростом");
    // content_revision.
    let view = state.export_order_source_with(&src, &(), 1, &cols);
    src.revision = 1;
    assert!(view.data_stale(&state, &src, 1), "content_revision");
}

#[test]
fn source_identity_change_is_data_stale() {
    struct Id(u64, Vec<Row>);
    impl TableSource for Id {
        type Row = Row;
        fn len(&self) -> usize {
            self.1.len()
        }
        fn get(&self, i: usize) -> Option<&Row> {
            self.1.get(i)
        }
        fn source_id(&self) -> Option<u64> {
            Some(self.0)
        }
    }
    let cols = cols();
    let mut state = TableState::new();
    let a = Id(1, vec![Row(1, true), Row(2, true)]);
    let view = state.export_order_source_with(&a, &(), 1, &cols);
    assert!(!view.data_stale(&state, &a, 1));
    // `clear()` у стримингового источника создаёт новую identity — даже с
    // бо́льшей длиной это другие данные.
    let b = Id(2, vec![Row(7, true), Row(8, true), Row(9, true)]);
    assert!(view.data_stale(&state, &b, 1));
}

#[test]
fn truncate_then_regrow_with_a_frame_between_is_data_stale() {
    let mut rows = vec![Row(1, true), Row(2, true), Row(3, true)];
    let cols = cols();
    let rig = Rig::new([400., 200.]).warmed_up();
    let mut state = TableState::new();
    let draw = |state: &mut TableState, rows: &[Row]| {
        rig.frame(vec![], |ui| {
            virtual_table(
                ui,
                Id::new("t"),
                rows,
                1,
                &cols,
                &TableConfig::default(),
                &TableTheme::default(),
                state,
            );
        });
    };
    draw(&mut state, &rows);
    let view = state.export_order(&rows, 1, &cols);
    // Кадр без изменений и чистый рост — снимок верен.
    draw(&mut state, &rows);
    rows.push(Row(4, true));
    draw(&mut state, &rows);
    assert!(!view.data_stale(&state, rows.as_slice(), 1), "рост ≠ смена");
    // Усечение (законно без новой `rows_version`), кадр его видит...
    rows.truncate(1);
    draw(&mut state, &rows);
    // ...и дорастание до бо́льшей длины тем же `rows_version` уже не
    // возвращает снимок к жизни: строки на захваченных индексах другие.
    rows.extend([Row(7, true), Row(8, true), Row(9, true), Row(10, true)]);
    draw(&mut state, &rows);
    assert!(rows.len() > view.source_len());
    assert!(view.data_stale(&state, rows.as_slice(), 1), "усечение было");
    // Свежий снимок после усечения снова верен.
    let fresh = state.export_order(&rows, 1, &cols);
    assert!(!fresh.data_stale(&state, rows.as_slice(), 1));
}

#[test]
fn columns_valid_catches_shrunk_column_defs() {
    let rows = [Row(1, true), Row(2, true)];
    let cols = cols();
    let mut state = TableState::new();
    let view = state.export_order(&rows, 1, &cols);
    assert_eq!(view.columns, [0, 1, 2]);
    assert!(view.columns_valid(&cols));
    assert!(view.columns_valid(&[
        cols[0].clone(),
        cols[1].clone(),
        cols[2].clone(),
        ColumnDef::new("d")
    ]));
    // Определения сократились: данные те же, но писать по захваченным
    // колонкам нельзя.
    assert!(!view.data_stale(&state, &rows[..], 1));
    assert!(!view.columns_valid(&cols[..2]));
    assert!(!view.columns_valid(&[]));
    // Скрытие колонки — представление, захваченные индексы по-прежнему в `cols`.
    assert!(state.set_column_hidden(0, true));
    assert!(view.columns_valid(&cols));
}
