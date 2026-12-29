//! AccessKit получает строки viewport, не весь большой исходник.
use egui::{Id, accesskit};
use egui_test_rig::{FrameOutput, Rig};
use egui_vtable::{ColumnDef, TableConfig, TableRow, TableState, TableTheme};
use std::cell::Cell;

struct Row<'a>(usize, &'a Cell<usize>);
impl TableRow for Row<'_> {
    fn matches(&self, _: &str) -> bool {
        true
    }
    fn cell(&self, _: usize, out: &mut String) {
        self.1.set(self.1.get() + 1);
        out.clear();
        use std::fmt::Write;
        write!(out, "row {}", self.0).unwrap();
    }
    fn compare(&self, other: &Self, _: usize) -> std::cmp::Ordering {
        self.0.cmp(&other.0)
    }
}
fn frame(rig: &Rig, rows: &[Row<'_>], state: &mut TableState) -> FrameOutput {
    rig.frame(vec![], |ui| {
        egui_vtable::virtual_table(
            ui,
            Id::unique("accessible-table"),
            rows,
            1,
            &[ColumnDef::new("name").fixed(250.)],
            &TableConfig::default(),
            &TableTheme::default(),
            state,
        );
    })
}
fn nodes(output: &FrameOutput) -> Vec<&accesskit::Node> {
    output
        .accesskit_update()
        .expect("AccessKit включён")
        .nodes
        .iter()
        .filter_map(|(_, node)| (node.role() == accesskit::Role::Row).then_some(node))
        .collect()
}

#[test]
fn hundred_thousand_rows_publish_only_visible_selection_label_position_and_click() {
    let rig = Rig::new([500., 240.]).with_accesskit().warmed_up();
    let calls = Cell::new(0);
    let rows: Vec<_> = (0..100_000).map(|i| Row(i, &calls)).collect();
    let mut state = TableState::new();
    state.select(1);
    frame(&rig, &rows, &mut state);
    calls.set(0);
    let output = frame(&rig, &rows, &mut state);
    let visible = nodes(&output);
    assert!(!visible.is_empty() && visible.len() < 30);
    assert!(
        calls.get() < 100,
        "семантика не вызывает скрытые cell callbacks"
    );
    let selected = visible
        .iter()
        .find(|node| node.label() == Some("row 1"))
        .expect("известная строка присутствует");
    assert_eq!(selected.is_selected(), Some(true));
    assert_eq!(selected.row_index(), Some(1));
    assert_eq!(selected.position_in_set(), Some(2));
    assert_eq!(selected.size_of_set(), Some(100_000));
    assert!(selected.supports_action(accesskit::Action::Click));
    assert!(
        visible
            .iter()
            .all(|node| node.size_of_set() == Some(100_000))
    );

    state.select(50_000);
    state.scroll_to_row(50_000);
    frame(&rig, &rows, &mut state);
    let output = frame(&rig, &rows, &mut state);
    let visible = nodes(&output);
    assert!(!visible.is_empty() && visible.len() < 30);
    assert!(visible.iter().all(|node| node.label() != Some("row 0")));
    let selected = visible
        .iter()
        .find(|node| node.label() == Some("row 50000"))
        .expect("прыжок действительно изменил доступный viewport");
    assert_eq!(selected.is_selected(), Some(true));
    assert_eq!(selected.row_index(), Some(50_000));
    assert_eq!(selected.position_in_set(), Some(50_001));
}

struct Pair(usize);
impl TableRow for Pair {
    fn matches(&self, _: &str) -> bool {
        true
    }
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        out.push_str(&format!("{}{}", ["name", "size"][col], self.0));
    }
    fn compare(&self, other: &Self, _: usize) -> std::cmp::Ordering {
        self.0.cmp(&other.0)
    }
}

/// Строка читается целиком, курсор клавиатуры объявлен текущей строкой, а
/// заголовок сообщает сортировку.
#[test]
fn cursor_row_columns_and_sorting_reach_a_screen_reader() {
    let rig = Rig::new([500., 240.]).with_accesskit().warmed_up();
    let rows: Vec<_> = (0..100).map(Pair).collect();
    let mut state = TableState::new();
    let id = Id::unique("pairs");
    let mut frame = |events: Vec<egui::Event>| {
        rig.frame(events, |ui| {
            egui_vtable::virtual_table(
                ui,
                id,
                &rows,
                1,
                &[
                    ColumnDef::new("name").fixed(150.),
                    ColumnDef::new("size").fixed(150.),
                ],
                &TableConfig {
                    selection: egui_vtable::Selection::Multi,
                    ..Default::default()
                },
                &TableTheme::default(),
                &mut state,
            );
        })
    };
    frame(vec![]);
    rig.ctx().memory_mut(|m| m.request_focus(id));
    let none = egui::Modifiers::NONE;
    frame(egui_test_rig::ev::key(egui::Key::ArrowDown, none));
    frame(egui_test_rig::ev::key(egui::Key::ArrowDown, none));
    let header = rig
        .ctx()
        .read_response(id.with(("hdr", 1usize)))
        .unwrap()
        .rect
        .center();
    frame(egui_test_rig::ev::click(header, none));
    let out = frame(vec![]);
    let update = out.accesskit_update().unwrap();
    let node = |id: accesskit::NodeId| &update.nodes.iter().find(|(n, _)| *n == id).unwrap().1;
    let table = node(id.accesskit_id());
    assert!(table.is_multiselectable());
    let active = node(table.active_descendant().expect("курсор виден"));
    assert_eq!(active.label(), Some("name1, size1"));
    let sorted: Vec<_> = update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::ColumnHeader)
        .map(|(_, n)| n.sort_direction())
        .collect();
    assert_eq!(sorted, [None, Some(accesskit::SortDirection::Ascending)]);
}
