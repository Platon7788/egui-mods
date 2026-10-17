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
                    virtual_table(
                        ui,
                        Id::unique("nested"),
                        rows,
                        0,
                        &cols,
                        &cfg,
                        &theme,
                        state,
                    );
                });
                ui.add_space(800.0);
            });
        offset = out.state.clamped_offset().y;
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
    assert!(state.scroll_row() > 0.0, "таблица прокрутилась");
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
    assert!(state.scroll_row() >= 85.0, "таблица упёрлась в конец");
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
    let id = Id::unique("b1");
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

// ─── B4 / P7: перенос выделения по ключам ──────────────────────────────

thread_local!(static KEY_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

struct KRow(usize);
impl TableRow for KRow {
    fn cell(&self, _col: usize, out: &mut String) {
        use std::fmt::Write;
        out.clear();
        let _ = write!(out, "k{}", self.0);
    }
    fn cell_editable(&self, _col: usize) -> bool {
        true
    }
    fn compare(&self, o: &Self, _c: usize) -> Ordering {
        self.0.cmp(&o.0)
    }
    fn matches(&self, _n: &str) -> bool {
        true
    }
    fn key(&self) -> Option<u64> {
        KEY_CALLS.with(|c| c.set(c.get() + 1));
        Some(self.0 as u64)
    }
}

fn krows(n: usize) -> Vec<KRow> {
    (0..n).map(KRow).collect()
}

fn kframe(
    rig: &Rig,
    rows: &[KRow],
    version: u64,
    cfg: &TableConfig,
    state: &mut TableState,
) -> egui_vtable::TableEvents {
    let (cols, theme) = (cols(), TableTheme::default());
    let mut events = egui_vtable::TableEvents::default();
    rig.frame(vec![], |ui| {
        events = virtual_table(
            ui,
            Id::unique("keys"),
            rows,
            version,
            &cols,
            cfg,
            &theme,
            state,
        );
    });
    events
}

#[test]
fn programmatic_select_between_frames_is_not_overwritten_by_the_old_key_snapshot() {
    // B4: remap_by_keys заменял новый `select()` старыми ключами.
    let rig = Rig::new([400., 300.]).warmed_up();
    let rows = krows(100);
    let cfg = TableConfig::default();
    let mut state = TableState::new();
    state.select(10);
    kframe(&rig, &rows, 0, &cfg, &mut state);
    kframe(&rig, &rows, 0, &cfg, &mut state);
    state.select(50);
    kframe(&rig, &rows, 1, &cfg, &mut state);
    assert_eq!(state.selected().collect::<Vec<_>>(), [50]);
    assert_eq!(state.selection_anchor(), Some(50));
}

#[test]
fn version_bump_with_unchanged_rows_reports_no_selection_change() {
    let rig = Rig::new([400., 300.]).warmed_up();
    let rows = krows(100);
    let cfg = TableConfig::default();
    let mut state = TableState::new();
    state.select(10);
    for v in 0..3 {
        kframe(&rig, &rows, v, &cfg, &mut state);
    }
    for v in 3..8 {
        let e = kframe(&rig, &rows, v, &cfg, &mut state);
        assert!(!e.selection_changed, "версия {v}: выделение то же");
    }
    assert_eq!(state.selected().collect::<Vec<_>>(), [10]);
}

#[test]
fn version_bump_remap_is_o_k_when_selected_rows_did_not_move() {
    // P7: раньше полный проход по источнику на каждую смену версии.
    let rig = Rig::new([400., 300.]).warmed_up();
    let rows = krows(20_000);
    let cfg = TableConfig::default();
    let mut state = TableState::new();
    state.replace_selection([3, 4, 5]);
    for v in 0..3 {
        kframe(&rig, &rows, v, &cfg, &mut state);
    }
    KEY_CALLS.with(|c| c.set(0));
    kframe(&rig, &rows, 10, &cfg, &mut state);
    let calls = KEY_CALLS.with(std::cell::Cell::get);
    assert!(calls < 200, "{calls} вызовов key() при 20 000 строк");
    assert_eq!(state.selected().collect::<Vec<_>>(), [3, 4, 5]);
}

#[test]
fn version_bump_remap_follows_keys_when_rows_moved() {
    let rig = Rig::new([400., 300.]).warmed_up();
    let mut rows = krows(50);
    let cfg = TableConfig::default();
    let mut state = TableState::new();
    state.replace_selection([3, 4]);
    for v in 0..3 {
        kframe(&rig, &rows, v, &cfg, &mut state);
    }
    rows.reverse(); // ключ 3 теперь на индексе 46, ключ 4 — на 45
    let e = kframe(&rig, &rows, 10, &cfg, &mut state);
    assert_eq!(state.selected().collect::<Vec<_>>(), [45, 46]);
    assert!(e.selection_changed);
}

// ─── B5: нельзя потерять меню колонок ──────────────────────────────────

fn hideable_cols() -> Vec<ColumnDef> {
    vec![
        ColumnDef::new("alpha").fixed(120.0).hideable(true),
        ColumnDef::new("beta").fixed(120.0).hideable(true),
    ]
}

#[test]
fn context_menu_stays_reachable_when_every_column_is_hidden() {
    let rig = Rig::new([400., 300.]).warmed_up().dt(1.0);
    let rows = rows(5);
    let (cols, theme, cfg) = (
        hideable_cols(),
        TableTheme::default(),
        TableConfig::default(),
    );
    let mut state = TableState::new();
    let _ = state.set_column_hidden(0, true);
    let _ = state.set_column_hidden(1, true);
    let frame = |events: Vec<egui::Event>, state: &mut TableState| {
        rig.frame(events, |ui| {
            virtual_table(ui, Id::unique("b5"), &rows, 0, &cols, &cfg, &theme, state);
        })
    };
    frame(vec![], &mut state);
    let at = Pos2::new(100.0, 10.0);
    frame(ev::right_click(at, Modifiers::NONE), &mut state);
    let out = frame(vec![], &mut state);
    let out2 = frame(vec![], &mut state);
    let texts: Vec<String> = out.texts().into_iter().chain(out2.texts()).collect();
    assert!(
        texts.iter().any(|t| t == "alpha") && texts.iter().any(|t| t == "beta"),
        "меню колонок открылось на пустой шапке: {texts:?}"
    );
}

#[test]
fn menu_refuses_to_hide_the_last_visible_column() {
    let rig = Rig::new([400., 300.]).warmed_up().dt(1.0);
    let rows = rows(5);
    let (cols, theme, cfg) = (
        hideable_cols(),
        TableTheme::default(),
        TableConfig::default(),
    );
    let mut state = TableState::new();
    let _ = state.set_column_hidden(0, true);
    let frame = |events: Vec<egui::Event>, state: &mut TableState| {
        rig.frame(events, |ui| {
            virtual_table(ui, Id::unique("b5b"), &rows, 0, &cols, &cfg, &theme, state);
        })
    };
    frame(vec![], &mut state);
    frame(
        ev::right_click(Pos2::new(60.0, 10.0), Modifiers::NONE),
        &mut state,
    );
    frame(vec![], &mut state);
    let out = frame(vec![], &mut state);
    let beta = out
        .text_hits()
        .into_iter()
        .rfind(|t| t.text == "beta")
        .expect("пункт меню beta");
    // Клик по пункту единственной видимой колонки ничего не скрывает.
    let at = beta.pos + Vec2::new(4.0, 4.0);
    frame(ev::click(at, Modifiers::NONE), &mut state);
    frame(vec![], &mut state);
    assert!(!state.is_column_hidden(1), "последняя видимая колонка цела");
}
