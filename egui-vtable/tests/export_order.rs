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
        stale(&state, &[Row(1, true), Row(2, true), Row(3, true)], 7),
        "длина источника"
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
