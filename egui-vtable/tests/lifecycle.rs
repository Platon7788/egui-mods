//! Headless-регрессии аудита 23.09.2026: жизненный цикл инлайн-редактора,
//! Ctrl+C без скрытых колонок, прокрутка после выселения, Shift-диапазон.
//!
//! Как и в `basic.rs`, кадры гоняет `egui_test_rig`: дельты текстур
//! сброшены до `assert!`.

#![allow(deprecated)] // тесты прежнего ручного выселения (`shift_indices_for_eviction`)
use std::cmp::Ordering;

use eframe::egui::{self, Event, Id, Key, Modifiers, Pos2, Vec2};
use egui_test_rig::ev;
use egui_vtable::{
    ColumnDef, Selection, TableConfig, TableEvents, TableRow, TableState, TableTheme, virtual_table,
};

// ─── Данные ────────────────────────────────────────────────────────────

/// Колонка 0 — номер, колонка 1 — имя (редактируемое, по нему фильтр и
/// сортировка).
struct Row(usize, String);

impl TableRow for Row {
    fn cell(&self, col: usize, out: &mut String) {
        use std::fmt::Write;
        out.clear();
        match col {
            0 => {
                let _ = write!(out, "{}", self.0);
            }
            _ => out.push_str(&self.1),
        }
    }
    fn cell_editable(&self, col: usize) -> bool {
        col == 1
    }
    fn compare(&self, o: &Self, _c: usize) -> Ordering {
        self.1.cmp(&o.1)
    }
    fn matches(&self, n: &str) -> bool {
        self.1.contains(n)
    }
}

fn rows(n: usize) -> Vec<Row> {
    (0..n).map(|i| Row(i, format!("e{i:03}"))).collect()
}

fn cols() -> Vec<ColumnDef> {
    vec![
        ColumnDef::new("id").fixed(60.0),
        ColumnDef::new("name").fixed(200.0),
    ]
}

fn edit_cfg() -> TableConfig {
    TableConfig {
        text_editable: true,
        selection: Selection::Multi,
        ..Default::default()
    }
}

// ─── Стенд ─────────────────────────────────────────────────────────────

/// Стенд: прогревочный кадр и часы по секунде на кадр.
struct Rig {
    rig: egui_test_rig::Rig,
}

impl Rig {
    fn new(size: Vec2) -> Self {
        Self {
            rig: egui_test_rig::Rig::new(size).warmed_up().dt(1.0),
        }
    }

    /// Кадр таблицы; возвращает события и текст из Ctrl+C (если был).
    fn table(
        &self,
        rows: &[Row],
        cols: &[ColumnDef],
        cfg: &TableConfig,
        state: &mut TableState,
        events: Vec<Event>,
    ) -> (TableEvents, Option<String>) {
        let theme = TableTheme::default();
        let mut ev = TableEvents::default();
        let mut copied = None;
        let _ = self.rig.frame(events, |ui| {
            ev = virtual_table(ui, Id::new("t"), rows, 0, cols, cfg, &theme, state);
            copied = ui.ctx().output(|o| {
                o.commands.iter().find_map(|c| match c {
                    egui::OutputCommand::CopyText(t) => Some(t.clone()),
                    _ => None,
                })
            });
        });
        (ev, copied)
    }
}

fn click_at(pos: Pos2) -> Vec<Event> {
    ev::click(pos, Modifiers::NONE)
}

/// `ModifiersChanged` + нажатие клавиши (без отпускания).
fn key(key: Key, modifiers: Modifiers) -> Vec<Event> {
    vec![
        Event::ModifiersChanged(modifiers),
        ev::key_event(key, true, modifiers),
    ]
}

const CMD: Modifiers = Modifiers {
    alt: false,
    ctrl: false,
    shift: false,
    mac_cmd: false,
    command: true,
};

/// Открыть редактор на `(0, 1)` и дописать `X`.
fn open_and_type(rig: &Rig, rows: &[Row], cols: &[ColumnDef], state: &mut TableState) {
    let cfg = edit_cfg();
    let _ = state.start_editing(0, 1, "e000".into());
    rig.table(rows, cols, &cfg, state, vec![]); // фокус запрошен
    rig.table(rows, cols, &cfg, state, vec![]);
    rig.table(rows, cols, &cfg, state, vec![Event::Text("X".into())]);
    assert!(state.is_editing(), "редактор открыт");
}

// ─── Редактор ──────────────────────────────────────────────────────────

#[test]
fn editor_commits_when_scrolled_out_of_view() {
    let rig = Rig::new(Vec2::new(400.0, 200.0));
    let (rows, cols, cfg) = (rows(200), cols(), edit_cfg());
    let mut state = TableState::new();
    open_and_type(&rig, &rows, &cols, &mut state);
    state.scroll_to_row(150);
    let (ev, _) = rig.table(&rows, &cols, &cfg, &mut state, vec![]);
    assert!(!state.is_editing(), "редактор за экраном не висит");
    let (row, col, v) = ev.cell_edit_committed.expect("уход с экрана — коммит");
    assert_eq!((row, col), (0, 1));
    assert!(v.contains('X'), "{v:?}");
    // Редактор не «застрял»: новый открывается.
    let _ = state.start_editing(150, 1, "x".into());
    rig.table(&rows, &cols, &cfg, &mut state, vec![]);
    assert_eq!(state.editing_cell(), Some((150, 1)));
}

#[test]
fn editor_commits_when_column_hidden() {
    let rig = Rig::new(Vec2::new(400.0, 200.0));
    let (rows, cols, cfg) = (rows(10), cols(), edit_cfg());
    let mut state = TableState::new();
    open_and_type(&rig, &rows, &cols, &mut state);
    let _ = state.set_column_hidden(1, true);
    let (ev, _) = rig.table(&rows, &cols, &cfg, &mut state, vec![]);
    assert!(!state.is_editing());
    assert!(ev.cell_edit_committed.is_some(), "скрытая колонка — коммит");
}

#[test]
fn editor_commits_when_row_filtered_out() {
    let rig = Rig::new(Vec2::new(400.0, 200.0));
    let (rows, cols, cfg) = (rows(10), cols(), edit_cfg());
    let mut state = TableState::new();
    open_and_type(&rig, &rows, &cols, &mut state);
    state.set_filter("e005");
    let (ev, _) = rig.table(&rows, &cols, &cfg, &mut state, vec![]);
    assert!(!state.is_editing());
    let (row, _, _) = ev
        .cell_edit_committed
        .expect("строку убрал фильтр — коммит");
    assert_eq!(row, 0);
}

#[test]
fn clicking_another_row_commits_instead_of_cancelling() {
    let rig = Rig::new(Vec2::new(400.0, 200.0));
    let (rows, cols, cfg) = (rows(10), cols(), edit_cfg());
    let mut state = TableState::new();
    open_and_type(&rig, &rows, &cols, &mut state);
    // Строка 4: заголовок 20 px + 4.5 × 20.
    let mut committed = None;
    for ev in [click_at(Pos2::new(30.0, 110.0)), vec![], vec![]] {
        let (e, _) = rig.table(&rows, &cols, &cfg, &mut state, ev);
        committed = committed.or(e.cell_edit_committed);
    }
    assert!(!state.is_editing());
    let (_, _, v) = committed.expect("клик по другой строке — коммит, текст не теряется");
    assert!(v.contains('X'), "{v:?}");
    assert_eq!(state.selected().next(), Some(4));
}

#[test]
fn escape_cancels_edit_without_event() {
    let rig = Rig::new(Vec2::new(400.0, 200.0));
    let (rows, cols, cfg) = (rows(10), cols(), edit_cfg());
    let mut state = TableState::new();
    open_and_type(&rig, &rows, &cols, &mut state);
    let (ev, _) = rig.table(
        &rows,
        &cols,
        &cfg,
        &mut state,
        key(Key::Escape, Modifiers::NONE),
    );
    assert!(!state.is_editing());
    assert!(ev.cell_edit_committed.is_none());
}

#[test]
fn programmatic_edit_offscreen_scrolls_and_invalid_is_cancelled() {
    let rig = Rig::new(Vec2::new(400.0, 200.0));
    let (rows, cols, cfg) = (rows(300), cols(), edit_cfg());
    let mut state = TableState::new();
    // За экраном — таблица докручивает, редактор открывается.
    let _ = state.start_editing(250, 1, "e250".into());
    rig.table(&rows, &cols, &cfg, &mut state, vec![]);
    rig.table(&rows, &cols, &cfg, &mut state, vec![]);
    assert_eq!(state.editing_cell(), Some((250, 1)));
    assert!(state.scroll_row() > 200.0);
    state.stop_editing();
    // Нередактируемая колонка, строка/колонка вне диапазона — отмена.
    for (r, c) in [(1, 0), (999, 1), (1, 7)] {
        let _ = state.start_editing(r, c, String::new());
        let (ev, _) = rig.table(&rows, &cols, &cfg, &mut state, vec![]);
        assert!(!state.is_editing(), "({r},{c}) отменён");
        assert!(ev.cell_edit_committed.is_none());
    }
    // `text_editable = false` — тоже отмена.
    let _ = state.start_editing(1, 1, String::new());
    rig.table(&rows, &cols, &TableConfig::default(), &mut state, vec![]);
    assert!(!state.is_editing());
}

// ─── Ctrl+C / Shift / выселение ────────────────────────────────────────

#[test]
fn ctrl_c_skips_hidden_columns_and_keeps_display_order() {
    let rig = Rig::new(Vec2::new(500.0, 400.0));
    let (rows, cols) = (rows(50), cols());
    let cfg = TableConfig::default();
    let mut state = TableState::new();
    let _ = state.set_column_hidden(0, true);
    state.set_sort(Some((1, false))); // по убыванию имени
    rig.table(&rows, &cols, &cfg, &mut state, vec![]);
    // Фокус кликом по верхней строке (e049), затем набор выделения.
    rig.table(
        &rows,
        &cols,
        &cfg,
        &mut state,
        click_at(Pos2::new(100.0, 30.0)),
    );
    state.replace_selection([3usize, 40, 7]);
    let (_, copied) = rig.table(&rows, &cols, &cfg, &mut state, key(Key::C, CMD));
    assert_eq!(
        copied.as_deref(),
        Some("e040\ne007\ne003\n"),
        "только видимая колонка, порядок отображения"
    );
    // Без сортировки (порядок источника) и с отфильтрованной строкой.
    state.set_sort(None);
    state.set_filter("e0");
    let _ = state.set_column_hidden(0, false);
    state.replace_selection([7usize, 3]);
    let (_, copied) = rig.table(&rows, &cols, &cfg, &mut state, key(Key::C, CMD));
    assert_eq!(copied.as_deref(), Some("3\te003\n7\te007\n"));
}

#[test]
fn ctrl_a_selects_whole_view() {
    let rig = Rig::new(Vec2::new(400.0, 300.0));
    let (rows, cols) = (rows(100), cols());
    let cfg = TableConfig::default();
    let mut state = TableState::new();
    rig.table(
        &rows,
        &cols,
        &cfg,
        &mut state,
        click_at(Pos2::new(100.0, 30.0)),
    );
    rig.table(&rows, &cols, &cfg, &mut state, key(Key::A, CMD));
    assert_eq!(state.selection_len(), 100, "identity — весь диапазон");
    state.set_filter("e00");
    rig.table(&rows, &cols, &cfg, &mut state, key(Key::A, CMD));
    assert_eq!(state.selection_len(), 10, "только прошедшие фильтр");
}

#[test]
fn scroll_row_after_eviction_keeps_top_row_under_filter() {
    let rig = Rig::new(Vec2::new(400.0, 200.0));
    let (mut rows, cols) = (rows(300), cols());
    let cfg = TableConfig::default();
    let mut state = TableState::new();
    state.set_filter("e"); // все строки, но отображение Mapped
    state.set_scroll_row(100.0);
    rig.table(&rows, &cols, &cfg, &mut state, vec![]);
    assert_eq!(state.scroll_row(), 100.0);
    let top = rows[state.view()[100]].0;
    // FIFO: выселяем 10 старейших.
    for _ in 0..10 {
        rows.remove(0);
        state.shift_indices_for_eviction();
    }
    rig.table(&rows, &cols, &cfg, &mut state, vec![]);
    let d = state.scroll_row() as usize;
    assert_eq!(rows[state.view()[d]].0, top, "верхняя строка на месте");
    assert_eq!(d, 90);
}

#[test]
fn scroll_row_after_eviction_identity_is_immediate() {
    let (rows, cols) = (rows(300), cols());
    let mut state = TableState::new();
    let _ = state.filtered_len(&rows, 0, &cols);
    state.set_scroll_row(100.0);
    for _ in 0..5 {
        state.shift_indices_for_eviction();
    }
    assert_eq!(state.scroll_row(), 95.0);
}

#[test]
fn shift_arrow_extends_range_from_anchor() {
    let rig = Rig::new(Vec2::new(400.0, 300.0));
    let (rows, cols) = (rows(50), cols());
    let cfg = TableConfig::default();
    let mut state = TableState::new();
    rig.table(&rows, &cols, &cfg, &mut state, vec![]);
    rig.table(
        &rows,
        &cols,
        &cfg,
        &mut state,
        click_at(Pos2::new(100.0, 70.0)),
    ); // строка 2
    let shift = Modifiers {
        shift: true,
        ..Default::default()
    };
    for _ in 0..3 {
        rig.table(&rows, &cols, &cfg, &mut state, key(Key::ArrowDown, shift));
    }
    assert_eq!(state.selected().collect::<Vec<_>>(), vec![2, 3, 4, 5]);
    assert_eq!(state.selection_anchor(), Some(2));
    assert_eq!(state.cursor(), Some(5));
}

#[test]
fn remap_selection_moves_anchor_for_next_shift_click() {
    let mut state = TableState::new();
    state.select(10);
    // Список перевернули: 10 → 0.
    let _ = state.remap_selection(|i| 19usize.checked_sub(i));
    assert_eq!(state.selection_anchor(), Some(9));
    assert_eq!(state.cursor(), Some(9));
}

#[test]
fn start_editing_on_offscreen_row_requests_a_repaint_for_the_deferred_scroll() {
    // B2: `scroll_to` ставился в конце кадра без запроса кадра — таблица
    // «замирала» до движения мыши и редактор не открывался.
    let rig = Rig::new(Vec2::new(400.0, 200.0));
    let (rows, cols, cfg) = (rows(200), cols(), edit_cfg());
    let theme = TableTheme::default();
    let mut state = TableState::new();
    let frame = |state: &mut TableState| {
        rig.rig
            .frame(vec![], |ui| {
                virtual_table(ui, Id::new("t"), &rows, 0, &cols, &cfg, &theme, state);
            })
            .repaint_delay()
    };
    for _ in 0..4 {
        frame(&mut state);
    }
    assert_eq!(frame(&mut state), std::time::Duration::MAX, "покой");
    assert!(state.start_editing(150, 1, "x".into()));
    assert_eq!(
        frame(&mut state),
        std::time::Duration::ZERO,
        "отложенный scroll_to просит следующий кадр"
    );
    for _ in 0..4 {
        frame(&mut state);
    }
    assert_eq!(state.editing_cell(), Some((150, 1)));
    let idle = frame(&mut state);
    assert!(
        idle > std::time::Duration::ZERO,
        "дальше только мигание курсора, не спин"
    );
}

#[test]
fn start_editing_on_a_row_clipped_by_the_parent_does_not_spin() {
    // Ревью B2: строка в видимом диапазоне таблицы, но её срезал клип
    // родителя — редактор не рисуется, `scroll_to` ничего не двигает. Запрос
    // кадра на каждом таком кадре крутил бы приложение в простое.
    let rig = Rig::new(Vec2::new(400.0, 400.0));
    let (rows, cols, cfg) = (rows(200), cols(), edit_cfg());
    let theme = TableTheme::default();
    let mut state = TableState::new();
    let frame = |state: &mut TableState| {
        rig.rig
            .frame(vec![], |ui| {
                // Родитель показывает только верхние ~60 px таблицы.
                let clip = ui.max_rect().with_max_y(ui.max_rect().top() + 60.0);
                ui.set_clip_rect(clip);
                virtual_table(ui, Id::new("t"), &rows, 0, &cols, &cfg, &theme, state);
            })
            .repaint_delay()
    };
    for _ in 0..4 {
        frame(&mut state);
    }
    assert!(state.start_editing(10, 1, "x".into()));
    for _ in 0..3 {
        frame(&mut state);
    }
    assert_eq!(
        frame(&mut state),
        std::time::Duration::MAX,
        "срезанная родителем строка не крутит кадры"
    );
}

// ─── Оракул бывших audit-probes: редактор не заходит под шапку ─────────

#[test]
fn editor_clip_stays_below_the_header_at_fractional_scroll() {
    use egui_vtable::{ColumnDef, TableConfig, TableState, TableTheme, virtual_table};
    struct Cell;
    impl egui_vtable::TableRow for Cell {
        fn cell(&self, _: usize, out: &mut String) {
            out.clear();
            out.push('A');
        }
        fn cell_editable(&self, _: usize) -> bool {
            true
        }
        fn compare(&self, _: &Self, _: usize) -> Ordering {
            Ordering::Equal
        }
        fn matches(&self, _: &str) -> bool {
            true
        }
    }
    let rig = egui_test_rig::Rig::new([400.0, 200.0]).warmed_up();
    let rows: Vec<_> = (0..100).map(|_| Cell).collect();
    let cols = [ColumnDef::new("name").fixed(200.0)];
    let cfg = TableConfig {
        text_editable: true,
        snap_scroll: false,
        ..Default::default()
    };
    let mut state = TableState::new();
    assert!(state.start_editing(0, 0, "unique-draft".into()));
    let mut body_top = 0.0;
    let mut frame = |state: &mut TableState| {
        rig.frame(vec![], |ui| {
            body_top = ui.cursor().min.y + cfg.row_h;
            let _ = virtual_table(
                ui,
                Id::new("clip"),
                &rows,
                0,
                &cols,
                &cfg,
                &TableTheme::default(),
                state,
            );
        })
    };
    frame(&mut state);
    frame(&mut state);
    state.set_scroll_row(0.5);
    let output = frame(&mut state);
    let hit = output
        .text_hits()
        .into_iter()
        .find(|t| t.text == "unique-draft")
        .expect("редактор должен рисоваться");
    assert!(
        hit.clip.top() >= body_top,
        "clip редактора {:?} заходит под шапку (тело начинается с {body_top})",
        hit.clip
    );
}
