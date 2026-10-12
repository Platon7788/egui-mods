//! Регрессии аудита 2026-10-12: баги и производительность `egui-vtable`.

use std::cmp::Ordering;

use eframe::egui::{self, Id, Modifiers, Pos2, Vec2};
use egui_test_rig::{Rig, ev};
use egui_vtable::{ColumnDef, TableConfig, TableRow, TableState, TableTheme, virtual_table};

struct Row(usize);

impl TableRow for Row {
    fn cell(&self, _col: usize, out: &mut String) {
        use std::fmt::Write;
        out.clear();
        let _ = write!(out, "row{}", self.0);
    }
    fn compare(&self, o: &Self, _c: usize) -> Ordering {
        self.0.cmp(&o.0)
    }
    fn matches(&self, n: &str) -> bool {
        format!("row{}", self.0).contains(n)
    }
    fn key(&self) -> Option<u64> {
        Some(self.0 as u64)
    }
}

fn rows(n: usize) -> Vec<Row> {
    (0..n).map(Row).collect()
}

fn cols() -> Vec<ColumnDef> {
    vec![ColumnDef::new("name").fixed(200.0)]
}

// ─── B7: колесо над таблицей внутри ScrollArea ────────────────────────

fn nested_frame(rig: &Rig, rows: &[Row], state: &mut TableState, events: Vec<egui::Event>) -> f32 {
    let (cols, theme, cfg) = (cols(), TableTheme::default(), TableConfig::default());
    let mut offset = 0.0;
    rig.frame(events, |ui| {
        let out = egui::ScrollArea::vertical()
            .id_salt("parent")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.allocate_ui(Vec2::new(380.0, 200.0), |ui| {
                    virtual_table(ui, Id::new("nested"), rows, 0, &cols, &cfg, &theme, state);
                });
                ui.add_space(800.0);
            });
        offset = out.state.offset.y;
    });
    offset
}

#[test]
fn wheel_over_table_scrolls_the_table_and_leftover_at_the_edge_goes_to_the_parent() {
    let rig = Rig::new(Vec2::new(400.0, 300.0)).warmed_up().dt(1.0);
    let rows = rows(100);
    let mut state = TableState::new();
    let over = Pos2::new(100.0, 100.0);
    nested_frame(
        &rig,
        &rows,
        &mut state,
        vec![egui::Event::PointerMoved(over)],
    );
    nested_frame(
        &rig,
        &rows,
        &mut state,
        vec![ev::wheel(Vec2::new(0.0, -60.0), Modifiers::NONE)],
    );
    let mut parent = 0.0;
    for _ in 0..8 {
        parent = nested_frame(&rig, &rows, &mut state, vec![]);
    }
    assert!(state.scroll_row_debug() > 0.0, "таблица прокрутилась");
    assert_eq!(parent, 0.0, "родитель не двигается, пока таблица может");
    for _ in 0..40 {
        parent = nested_frame(
            &rig,
            &rows,
            &mut state,
            vec![ev::wheel(Vec2::new(0.0, -400.0), Modifiers::NONE)],
        );
    }
    for _ in 0..8 {
        parent = nested_frame(&rig, &rows, &mut state, vec![]);
    }
    assert!(state.scroll_row_debug() >= 85.0, "таблица упёрлась в конец");
    assert!(parent > 0.0, "у края таблицы колесо прокручивает родителя");
}

// ─── B1: Ctrl+C не просматривает вид после последней выделенной строки ─

#[test]
fn copy_of_one_selected_row_stops_scanning_after_it_in_a_sorted_table() {
    use egui::Key;
    use egui_test_rig::ModifierSync;
    use egui_vtable::{CopyLimits, TableEvents};
    let rig = Rig::new([500., 300.])
        .sync_modifiers(ModifierSync::FromKeys)
        .warmed_up();
    let rows = rows(5_000);
    let (cols, theme) = (cols(), TableTheme::default());
    let cfg = TableConfig {
        copy_limits: CopyLimits {
            max_scan_rows: 100,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut state = TableState::new();
    state.set_sort(Some((0, false)));
    state.select(4_999); // при убывающей сортировке — первая в виде
    let id = Id::new("b1");
    let mut event = TableEvents::default();
    let mut frame = |events: Vec<egui::Event>| {
        rig.frame(events, |ui| {
            event = virtual_table(ui, id, &rows, 0, &cols, &cfg, &theme, &mut state);
        })
    };
    frame(vec![]);
    rig.ctx().memory_mut(|m| m.request_focus(id));
    let mods = Modifiers {
        ctrl: true,
        ..Default::default()
    };
    frame(vec![ev::key_event(Key::C, false, mods)]);
    let out = frame(ev::key(Key::C, mods));
    assert!(event.copy_rejected.is_none(), "{:?}", event.copy_rejected);
    assert_eq!(out.copied_text().as_deref(), Some("row4999\n"));
}
