//! Реальный Ctrl+C: display-порядок, видимые колонки и атомарные бюджеты.
use egui::{Id, Key, Modifiers};
use egui_test_rig::{ModifierSync, Rig, ev};
use egui_vtable::{
    ColumnDef, CopyColumns, CopyLimitKind, CopyLimits, CopyOverflow, TableConfig, TableEvents,
    TableRow, TableState, TableTheme,
};

struct Row {
    label: &'static str,
    value: &'static str,
    visible: bool,
}
impl TableRow for Row {
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        out.push_str(match col {
            0 => "SECRET",
            1 => self.label,
            _ => self.value,
        });
    }
    fn cell_editable(&self, col: usize) -> bool {
        col == 1
    }
    fn compare(&self, other: &Self, _: usize) -> std::cmp::Ordering {
        self.value.cmp(other.value)
    }
    fn matches(&self, _: &str) -> bool {
        self.visible
    }
}
fn columns() -> [ColumnDef; 3] {
    [
        ColumnDef::new("hidden").hideable(true).fixed(60.),
        ColumnDef::new("label").fixed(180.),
        ColumnDef::new("value").fixed(70.),
    ]
}
fn frame(
    rig: &Rig,
    rows: &[Row],
    state: &mut TableState,
    cfg: &TableConfig,
    input: Vec<egui::Event>,
) -> (Option<String>, TableEvents) {
    let mut event = TableEvents::default();
    let output = rig.frame(input, |ui| {
        event = egui_vtable::virtual_table(
            ui,
            Id::unique("clipboard-table"),
            rows,
            1,
            &columns(),
            cfg,
            &TableTheme::default(),
            state,
        );
    });
    (output.copied_text(), event)
}
fn rig() -> Rig {
    Rig::new([500., 300.])
        .sync_modifiers(ModifierSync::FromKeys)
        .warmed_up()
}
fn copy(
    rig: &Rig,
    rows: &[Row],
    state: &mut TableState,
    cfg: &TableConfig,
) -> (Option<String>, TableEvents) {
    let mods = Modifiers {
        ctrl: true,
        ..Default::default()
    };
    rig.ctx()
        .memory_mut(|m| m.request_focus(Id::unique("clipboard-table")));
    frame(
        rig,
        rows,
        state,
        cfg,
        vec![ev::key_event(Key::C, false, mods)],
    );
    frame(rig, rows, state, cfg, ev::key(Key::C, mods))
}
fn rows() -> [Row; 3] {
    [
        Row {
            label: "β\tB",
            value: "20",
            visible: true,
        },
        Row {
            label: "FILTERED",
            value: "00",
            visible: false,
        },
        Row {
            label: "а\nA",
            value: "10",
            visible: true,
        },
    ]
}
fn state() -> TableState {
    let mut state = TableState::new();
    state.replace_selection([0, 1, 2]);
    state.set_filter("visible");
    state.set_sort(Some((2, true)));
    assert!(state.set_column_hidden(0, true));
    state
}

#[test]
fn visible_and_first_visible_follow_sorted_view_without_exporting_hidden_selection() {
    let rig = rig();
    let rows = rows();
    let mut state = state();
    let mut cfg = TableConfig {
        keyboard_nav: false,
        ..Default::default()
    };
    frame(&rig, &rows, &mut state, &cfg, vec![]);
    assert_eq!(state.view(), &[2, 0]);
    for (mode, expected) in [
        (CopyColumns::Visible, "а A\t10\nβ B\t20\n"),
        (CopyColumns::FirstVisible, "а A\nβ B\n"),
    ] {
        cfg.copy_columns = mode;
        let (text, event) = copy(&rig, &rows, &mut state, &cfg);
        assert_eq!(text.as_deref(), Some(expected));
        assert!(event.copy_rejected.is_none());
        assert_eq!(state.selected().collect::<Vec<_>>(), [0, 1, 2]);
        assert!(
            state.is_selected(1),
            "скрытая строка сохранена, но не экспортирована"
        );
    }
}

#[test]
fn row_byte_cell_and_scan_limits_refuse_entire_clipboard_command_and_report_once() {
    let rig = rig();
    let rows = rows();
    let mut state = state();
    let mut cfg = TableConfig::default();
    frame(&rig, &rows, &mut state, &cfg, vec![]);
    let full = "а A\t10\nβ B\t20\n";
    assert!(
        full.len() > full.chars().count(),
        "байтовый oracle содержит UTF-8"
    );
    for (limits, reason) in [
        (
            CopyLimits {
                max_rows: 1,
                ..Default::default()
            },
            CopyLimitKind::Rows,
        ),
        (
            CopyLimits {
                max_bytes: full.len() - 1,
                ..Default::default()
            },
            CopyLimitKind::Bytes,
        ),
        (
            CopyLimits {
                max_cells: 3,
                ..Default::default()
            },
            CopyLimitKind::Cells,
        ),
        (
            CopyLimits {
                max_scan_rows: 1,
                ..Default::default()
            },
            CopyLimitKind::ScanRows,
        ),
    ] {
        cfg.copy_limits = limits;
        let (text, event) = copy(&rig, &rows, &mut state, &cfg);
        assert!(
            text.is_none(),
            "частичный clipboard запрещён при {reason:?}"
        );
        let rejection = event.copy_rejected.expect("отказ явно сообщён");
        assert_eq!(rejection.reason, reason);
        assert!(rejection.required_at_least > rejection.limit);
        let (text, idle) = frame(&rig, &rows, &mut state, &cfg, vec![]);
        assert!(text.is_none() && idle.copy_rejected.is_none());
        assert_eq!(state.selected().collect::<Vec<_>>(), [0, 1, 2]);
    }
    cfg.copy_limits = CopyLimits {
        max_rows: 2,
        max_cells: 4,
        max_scan_rows: 2,
        max_bytes: full.len(),
    };
    let (text, event) = copy(&rig, &rows, &mut state, &cfg);
    assert_eq!(
        text.as_deref(),
        Some(full),
        "точно достаточные границы принимаются"
    );
    assert!(event.copy_rejected.is_none());
}

#[test]
fn sorted_unselected_prefix_consumes_scan_budget_without_output() {
    let rig = rig();
    let rows = rows();
    let mut state = state();
    state.select(0);
    let cfg = TableConfig {
        copy_limits: CopyLimits {
            max_scan_rows: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    frame(&rig, &rows, &mut state, &cfg, vec![]);
    assert_eq!(state.view(), &[2, 0]);
    let (text, event) = copy(&rig, &rows, &mut state, &cfg);
    assert!(text.is_none());
    assert_eq!(event.copy_rejected.unwrap().reason, CopyLimitKind::ScanRows);
    assert_eq!(state.selected().collect::<Vec<_>>(), [0]);
}

// Возвращаем весь platform output: copied_text() не доказывает отсутствие дублей.
fn semantic_frame(
    rig: &Rig,
    rows: &[Row],
    state: &mut TableState,
    cfg: &TableConfig,
    input: Vec<egui::Event>,
    enabled: bool,
) -> (egui_test_rig::FrameOutput, TableEvents) {
    let mut events = TableEvents::default();
    let output = rig.frame(input, |ui| {
        ui.add_enabled_ui(enabled, |ui| {
            events = egui_vtable::virtual_table(
                ui,
                Id::unique("clipboard-table"),
                rows,
                1,
                &columns(),
                cfg,
                &TableTheme::default(),
                state,
            );
        });
    });
    (output, events)
}
fn copy_commands(output: &egui_test_rig::FrameOutput) -> usize {
    output
        .commands()
        .iter()
        .filter(|c| matches!(c, egui::OutputCommand::CopyText(_)))
        .count()
}
#[test]
fn semantic_copy_without_key_and_duplicate_shortcut_emit_one_exact_command() {
    for duplicate in [false, true] {
        let rig = rig();
        let rows = rows();
        let mut state = state();
        let cfg = TableConfig::default();
        frame(&rig, &rows, &mut state, &cfg, vec![]);
        rig.ctx()
            .memory_mut(|m| m.request_focus(Id::unique("clipboard-table")));
        let mut input = vec![egui::Event::Copy];
        if duplicate {
            input.extend(ev::key(
                Key::C,
                Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
            ));
        }
        let (output, event) = semantic_frame(&rig, &rows, &mut state, &cfg, input, true);
        assert_eq!(copy_commands(&output), 1);
        assert_eq!(output.copied_text().as_deref(), Some("а A\t10\nβ B\t20\n"));
        assert!(event.copy_rejected.is_none());
        if !duplicate {
            assert_eq!(rig.ctx().input(|i| i.modifiers), Modifiers::NONE);
        }
        let (idle, event) = semantic_frame(&rig, &rows, &mut state, &cfg, vec![], true);
        assert_eq!(copy_commands(&idle), 0);
        assert!(event.copy_rejected.is_none());
    }
}
#[test]
fn semantic_copy_obeys_policy_widget_and_native_focus_and_disabled_ui() {
    for case in 0..4 {
        let rig = rig();
        let rows = rows();
        let mut state = state();
        let mut cfg = TableConfig::default();
        frame(&rig, &rows, &mut state, &cfg, vec![]);
        let focus = if case == 1 {
            Id::unique("foreign-focus")
        } else {
            Id::unique("clipboard-table")
        };
        rig.ctx().memory_mut(|m| m.request_focus(focus));
        if case == 0 {
            cfg.copy_to_clipboard = false;
        }
        if case == 2 {
            rig.set_focused(false);
        }
        let (output, events) = semantic_frame(
            &rig,
            &rows,
            &mut state,
            &cfg,
            vec![egui::Event::Copy],
            case != 3,
        );
        assert_eq!(copy_commands(&output), 0, "case {case}");
        assert!(events.copy_rejected.is_none());
        assert_eq!(state.selected().collect::<Vec<_>>(), [0, 1, 2]);
    }
}
#[test]
fn semantic_copy_budget_refusal_is_atomic_and_altgr_is_not_fallback_copy() {
    let rig = rig();
    let rows = rows();
    let mut state = state();
    let cfg = TableConfig {
        copy_limits: CopyLimits {
            max_bytes: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    frame(&rig, &rows, &mut state, &cfg, vec![]);
    rig.ctx()
        .memory_mut(|m| m.request_focus(Id::unique("clipboard-table")));
    let (output, event) =
        semantic_frame(&rig, &rows, &mut state, &cfg, vec![egui::Event::Copy], true);
    assert_eq!(copy_commands(&output), 0);
    assert_eq!(event.copy_rejected.unwrap().reason, CopyLimitKind::Bytes);
    let (idle, event) = semantic_frame(&rig, &rows, &mut state, &cfg, vec![], true);
    assert_eq!(copy_commands(&idle), 0);
    assert!(event.copy_rejected.is_none());
    let altgr = Modifiers {
        ctrl: true,
        alt: true,
        ..Default::default()
    };
    let (output, event) =
        semantic_frame(&rig, &rows, &mut state, &cfg, ev::key(Key::C, altgr), true);
    assert_eq!(copy_commands(&output), 0);
    assert!(
        event.copy_rejected.is_none(),
        "AltGr не запускает даже refused table export"
    );
}
#[test]
fn focused_cell_editor_owns_semantic_copy_without_table_export() {
    let rig = rig();
    let rows = rows();
    let mut state = state();
    let cfg = TableConfig {
        text_editable: true,
        ..Default::default()
    };
    frame(&rig, &rows, &mut state, &cfg, vec![]);
    assert!(state.start_editing(0, 1, "editor draft 🦀".into()));
    for _ in 0..2 {
        frame(&rig, &rows, &mut state, &cfg, vec![]);
    }
    let editor = Id::unique("clipboard-table").with(("edit-session", 1_u64));
    assert!(
        rig.ctx().memory(|m| m.has_focus(editor)),
        "настоящий TextEdit владеет focus"
    );
    frame(
        &rig,
        &rows,
        &mut state,
        &cfg,
        ev::key(
            Key::A,
            Modifiers {
                ctrl: true,
                command: true,
                ..Default::default()
            },
        ),
    );
    let (output, event) =
        semantic_frame(&rig, &rows, &mut state, &cfg, vec![egui::Event::Copy], true);
    assert_eq!(copy_commands(&output), 1);
    assert_eq!(output.copied_text().as_deref(), Some("editor draft 🦀"));
    assert!(event.copy_rejected.is_none() && event.cell_edit_committed.is_none());
    assert!(rig.ctx().memory(|m| m.has_focus(editor)));
    assert_eq!(state.selected().collect::<Vec<_>>(), [0, 1, 2]);
}

// ─── CopyColumns::Set и CopyOverflow::Truncate (VectRE UI-4 №1–2) ───────

#[test]
fn copy_columns_set_uses_given_order_and_ignores_hidden_flag() {
    let rig = rig();
    let rows = rows();
    let mut state = state();
    let cfg = TableConfig {
        copy_columns: CopyColumns::Set(&[2, 1]),
        ..Default::default()
    };
    frame(&rig, &rows, &mut state, &cfg, vec![]);
    let (text, event) = copy(&rig, &rows, &mut state, &cfg);
    // View отсортирован по колонке 2: сначала «10», затем «20».
    assert_eq!(text.as_deref(), Some("10\tа A\n20\tβ B\n"));
    assert!(event.copy_rejected.is_none() && event.copy_truncated.is_none());
    // Скрытая колонка 0 копируется, если хост назвал её явно (канонический cell).
    let cfg = TableConfig {
        copy_columns: CopyColumns::Set(&[0]),
        ..Default::default()
    };
    let (text, _) = copy(&rig, &rows, &mut state, &cfg);
    assert_eq!(text.as_deref(), Some("SECRET\nSECRET\n"));
    // Пустой набор не копирует ничего и не ломает ввод.
    let cfg = TableConfig {
        copy_columns: CopyColumns::Set(&[]),
        ..Default::default()
    };
    let (text, event) = copy(&rig, &rows, &mut state, &cfg);
    assert!(text.is_none() && event.copy_rejected.is_none());
}

#[test]
fn truncate_copies_head_and_reports_copied_of_total() {
    let rig = rig();
    let rows = rows();
    let mut state = state();
    let full_row = "а A\t10\n".len();
    let limits = CopyLimits {
        max_bytes: full_row + 3,
        ..Default::default()
    };
    // По умолчанию — отказ целиком, буфер не меняется.
    let mut cfg = TableConfig {
        copy_limits: limits,
        ..Default::default()
    };
    frame(&rig, &rows, &mut state, &cfg, vec![]);
    let (text, event) = copy(&rig, &rows, &mut state, &cfg);
    assert!(text.is_none());
    assert_eq!(event.copy_rejected.unwrap().reason, CopyLimitKind::Bytes);
    assert!(event.copy_truncated.is_none());
    // Truncate: первая строка влезает целиком, недописанная вторая отброшена.
    cfg.copy_overflow = CopyOverflow::Truncate;
    let (text, event) = copy(&rig, &rows, &mut state, &cfg);
    assert_eq!(text.as_deref(), Some("а A\t10\n"));
    assert!(event.copy_rejected.is_none());
    let t = event.copy_truncated.expect("уведомление об обрыве");
    assert_eq!(
        (t.copied, t.total),
        (1, Some(2)),
        "скрытая фильтром строка не в счёт"
    );
    assert_eq!(t.reason.reason, CopyLimitKind::Bytes);
    // Следующий кадр события не повторяет.
    let (_, idle) = frame(&rig, &rows, &mut state, &cfg, vec![]);
    assert!(idle.copy_truncated.is_none());
    // Не влезла уже первая строка — обычный отказ, буфер не тронут.
    cfg.copy_limits.max_bytes = 3;
    let (text, event) = copy(&rig, &rows, &mut state, &cfg);
    assert!(text.is_none() && event.copy_truncated.is_none());
    assert_eq!(event.copy_rejected.unwrap().reason, CopyLimitKind::Bytes);
    // Всё влезло — truncate не срабатывает.
    cfg.copy_limits = CopyLimits::default();
    let (text, event) = copy(&rig, &rows, &mut state, &cfg);
    assert_eq!(text.as_deref(), Some("а A\t10\nβ B\t20\n"));
    assert!(event.copy_truncated.is_none() && event.copy_rejected.is_none());
}

#[test]
fn copy_columns_set_skips_out_of_range_indices() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static MAX_COL: AtomicUsize = AtomicUsize::new(0);
    struct Strict;
    impl TableRow for Strict {
        fn cell(&self, col: usize, out: &mut String) {
            MAX_COL.fetch_max(col, Ordering::Relaxed);
            out.clear();
            out.push('x');
        }
        fn compare(&self, _: &Self, _: usize) -> std::cmp::Ordering {
            std::cmp::Ordering::Equal
        }
        fn matches(&self, _: &str) -> bool {
            true
        }
    }
    let rig = rig();
    let rows = [Strict, Strict];
    let mut state = TableState::new();
    state.select(0);
    let _ = state.toggle_selection(1);
    let cfg = TableConfig {
        copy_columns: CopyColumns::Set(&[0, 9, usize::MAX]),
        ..Default::default()
    };
    let cols = columns();
    let mut run = |input: Vec<egui::Event>| {
        rig.frame(input, |ui| {
            egui_vtable::virtual_table(
                ui,
                Id::unique("clipboard-table"),
                &rows,
                1,
                &cols,
                &cfg,
                &TableTheme::default(),
                &mut state,
            );
        })
        .copied_text()
    };
    run(vec![]);
    rig.ctx()
        .memory_mut(|m| m.request_focus(Id::unique("clipboard-table")));
    let text = run(vec![egui::Event::Copy]);
    assert_eq!(text.as_deref(), Some("x\t\t\nx\t\t\n"));
    assert!(MAX_COL.load(Ordering::Relaxed) <= 2);
}

#[test]
fn truncate_by_scan_budget_reports_unknown_total() {
    let rig = rig();
    let rows = rows();
    let mut state = state();
    let cfg = TableConfig {
        copy_overflow: CopyOverflow::Truncate,
        copy_limits: CopyLimits {
            max_scan_rows: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    frame(&rig, &rows, &mut state, &cfg, vec![]);
    let (text, event) = copy(&rig, &rows, &mut state, &cfg);
    assert_eq!(text.as_deref(), Some("а A\t10\n"));
    let t = event.copy_truncated.expect("обрыв");
    assert_eq!(
        (t.copied, t.total, t.reason.reason),
        (1, None, CopyLimitKind::ScanRows)
    );
}
