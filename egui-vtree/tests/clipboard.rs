//! Атомарный отказ TSV проверяется через настоящий Ctrl+C общего Rig.
use egui::{Id, Key, Modifiers};
use egui_test_rig::{ModifierSync, Rig, ev};
use egui_vtree::{
    ColumnDef, CopyLimitKind, CopyLimits, TableTheme, TreeArena, TreeConfig, TreeEvents, TreeNode,
    TreeState,
};
struct N(&'static str);
impl TreeNode for N {
    fn cell(&self, col: usize, out: &mut String) {
        MAX_COL.fetch_max(col, std::sync::atomic::Ordering::Relaxed);
        out.clear();
        out.push_str(if col == 0 { self.0 } else { "7" });
    }
    fn cell_editable(&self, _: usize) -> bool {
        true
    }
}

fn platform_copy_fixture() -> (Rig, TreeArena<N>, TreeState, Id) {
    let rig = Rig::new([400.0, 200.0])
        .sync_modifiers(ModifierSync::FromKeys)
        .warmed_up();
    let mut arena = TreeArena::new();
    let root = arena.add_root(N("выбранный узел 🦀"));
    let mut state = TreeState::new();
    state.select(root);
    let id = Id::unique("platform-copy");
    platform_copy_frame(
        &rig,
        &mut arena,
        &mut state,
        id,
        &TreeConfig::default(),
        vec![],
    );
    rig.ctx().memory_mut(|memory| memory.request_focus(id));
    (rig, arena, state, id)
}

fn platform_copy_frame(
    rig: &Rig,
    arena: &mut TreeArena<N>,
    state: &mut TreeState,
    id: Id,
    cfg: &TreeConfig,
    input: Vec<egui::Event>,
) -> egui_test_rig::FrameOutput {
    rig.frame(input, |ui| {
        egui_vtree::virtual_tree(
            ui,
            id,
            arena,
            &[ColumnDef::new("name")],
            cfg,
            &TableTheme::default(),
            state,
        );
    })
}

#[test]
fn platform_copy_event_without_key_or_modifiers_copies_focused_tree() {
    let (rig, mut arena, mut state, id) = platform_copy_fixture();
    let output = platform_copy_frame(
        &rig,
        &mut arena,
        &mut state,
        id,
        &TreeConfig::default(),
        vec![egui::Event::Copy],
    );
    assert_eq!(output.copied_text().as_deref(), Some("выбранный узел 🦀\n"));
}

#[test]
fn duplicate_platform_copy_and_ctrl_c_emit_one_clipboard_command() {
    let (rig, mut arena, mut state, id) = platform_copy_fixture();
    let mut input = ev::key(
        Key::C,
        Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        },
    );
    input.insert(0, egui::Event::Copy);
    let output = platform_copy_frame(
        &rig,
        &mut arena,
        &mut state,
        id,
        &TreeConfig::default(),
        input,
    );
    assert_eq!(output.copied_text().as_deref(), Some("выбранный узел 🦀\n"));
    assert_eq!(
        output
            .platform_output
            .commands
            .iter()
            .filter(|command| { matches!(command, egui::OutputCommand::CopyText(_)) })
            .count(),
        1
    );
}

#[test]
fn disabled_unfocused_and_native_unfocused_tree_do_not_steal_platform_copy() {
    for mode in 0..3 {
        let (rig, mut arena, mut state, id) = platform_copy_fixture();
        let cfg = TreeConfig {
            copy_to_clipboard: mode != 0,
            ..Default::default()
        };
        if mode == 1 {
            rig.ctx().memory_mut(|memory| memory.surrender_focus(id));
        }
        if mode == 2 {
            rig.set_focused(false);
        }
        let mut copy_remains = false;
        let output = rig.frame(vec![egui::Event::Copy], |ui| {
            egui_vtree::virtual_tree(
                ui,
                id,
                &mut arena,
                &[ColumnDef::new("name")],
                &cfg,
                &TableTheme::default(),
                &mut state,
            );
            copy_remains = ui.input(|input| {
                input
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Copy))
            });
        });
        assert!(output.copied_text().is_none(), "mode {mode}");
        assert!(copy_remains, "чужой Copy должен остаться: mode {mode}");
    }
}

#[test]
fn altgr_c_does_not_invoke_tree_copy_fallback() {
    let (rig, mut arena, mut state, id) = platform_copy_fixture();
    let output = platform_copy_frame(
        &rig,
        &mut arena,
        &mut state,
        id,
        &TreeConfig::default(),
        ev::key(
            Key::C,
            Modifiers {
                ctrl: true,
                alt: true,
                ..Default::default()
            },
        ),
    );
    assert!(output.copied_text().is_none());
}

#[test]
fn inline_editor_owns_platform_copy_instead_of_tree_selection() {
    let (rig, mut arena, mut state, id) = platform_copy_fixture();
    let cfg = TreeConfig {
        text_editable: true,
        ..Default::default()
    };
    assert!(state.start_editing(arena.roots()[0], 0, "полный draft редактора".into()));
    for _ in 0..3 {
        platform_copy_frame(&rig, &mut arena, &mut state, id, &cfg, vec![]);
    }
    let modifiers = Modifiers {
        ctrl: true,
        command: true,
        ..Default::default()
    };
    platform_copy_frame(
        &rig,
        &mut arena,
        &mut state,
        id,
        &cfg,
        ev::key(Key::A, modifiers),
    );
    let output = platform_copy_frame(
        &rig,
        &mut arena,
        &mut state,
        id,
        &cfg,
        vec![egui::Event::Copy],
    );
    assert!(state.is_editing());
    assert_eq!(
        output.copied_text().as_deref(),
        Some("полный draft редактора")
    );
    assert_eq!(state.selection_len(), 1);
}
#[test]
fn copy_refuses_partial_output_and_reports_byte_limit() {
    let rig = Rig::new([400.0, 200.0])
        .sync_modifiers(ModifierSync::FromKeys)
        .warmed_up();
    let mut arena = TreeArena::new();
    let a = arena.add_root(N("a"));
    let b = arena.add_root(N("b"));
    let mut state = TreeState::new();
    state.replace_selection([a, b]);
    let id = Id::unique("copy-budget");
    let mut cfg = TreeConfig {
        keyboard_nav: false,
        copy_limits: CopyLimits {
            max_bytes: 3,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut event = TreeEvents::default();
    let output = {
        let mut run = |input, cfg: &TreeConfig| {
            rig.frame(input, |ui| {
                event = egui_vtree::virtual_tree(
                    ui,
                    id,
                    &mut arena,
                    &[ColumnDef::new("n")],
                    cfg,
                    &TableTheme::default(),
                    &mut state,
                )
            })
        };
        run(vec![], &cfg);
        rig.ctx().memory_mut(|m| m.request_focus(id));
        let modifiers = Modifiers {
            command: true,
            ctrl: true,
            ..Default::default()
        };
        run(ev::key(Key::C, modifiers), &cfg)
    };
    assert!(output.copied_text().is_none());
    assert_eq!(event.copy_rejected.unwrap().reason, CopyLimitKind::Bytes);
    cfg.copy_limits.max_bytes = 4;
    let modifiers = Modifiers {
        command: true,
        ctrl: true,
        ..Default::default()
    };
    rig.frame(vec![ev::key_event(Key::C, false, modifiers)], |ui| {
        egui_vtree::virtual_tree(
            ui,
            id,
            &mut arena,
            &[ColumnDef::new("n")],
            &cfg,
            &TableTheme::default(),
            &mut state,
        );
    });
    let output = rig.frame(ev::key(Key::C, modifiers), |ui| {
        event = egui_vtree::virtual_tree(
            ui,
            id,
            &mut arena,
            &[ColumnDef::new("n")],
            &cfg,
            &TableTheme::default(),
            &mut state,
        )
    });
    assert_eq!(output.copied_text().as_deref(), Some("a\nb\n"));
    assert!(event.copy_rejected.is_none());
}

#[test]
fn indentation_and_unselected_scan_are_budgeted() {
    let rig = Rig::new([400.0, 200.0])
        .sync_modifiers(ModifierSync::FromKeys)
        .warmed_up();
    let mut arena = TreeArena::new();
    let root = arena.add_root(N("root"));
    let mut child = root;
    for _ in 0..20 {
        let next = arena.add_child(child, N("x")).unwrap();
        assert!(arena.set_expanded(child, true));
        child = next;
    }
    let mut state = TreeState::new();
    state.select(child);
    let id = Id::unique("indent-budget");
    let cfg = TreeConfig {
        copy_limits: CopyLimits {
            max_bytes: 16,
            ..Default::default()
        },
        ..Default::default()
    };
    let cols = [ColumnDef::new("n")];
    let theme = TableTheme::default();
    rig.frame(vec![], |ui| {
        egui_vtree::virtual_tree(ui, id, &mut arena, &cols, &cfg, &theme, &mut state);
    });
    rig.ctx().memory_mut(|m| m.request_focus(id));
    let modifiers = Modifiers {
        command: true,
        ctrl: true,
        ..Default::default()
    };
    let mut event = TreeEvents::default();
    let output = rig.frame(ev::key(Key::C, modifiers), |ui| {
        event = egui_vtree::virtual_tree(ui, id, &mut arena, &cols, &cfg, &theme, &mut state)
    });
    assert_eq!(event.copy_rejected.unwrap().reason, CopyLimitKind::Bytes);
    assert!(output.copied_text().is_none());
    let cfg = TreeConfig {
        copy_limits: CopyLimits {
            max_scan_rows: 2,
            ..Default::default()
        },
        ..Default::default()
    };
    rig.frame(vec![ev::key_event(Key::C, false, modifiers)], |ui| {
        egui_vtree::virtual_tree(ui, id, &mut arena, &cols, &cfg, &theme, &mut state);
    });
    let output = rig.frame(ev::key(Key::C, modifiers), |ui| {
        event = egui_vtree::virtual_tree(ui, id, &mut arena, &cols, &cfg, &theme, &mut state)
    });
    assert_eq!(event.copy_rejected.unwrap().reason, CopyLimitKind::ScanRows);
    assert!(output.copied_text().is_none());
}

#[test]
fn structured_flat_and_label_only_copy_have_explicit_visible_scope() {
    use egui_vtree::{CopyColumns, TreeCopyFormat};
    let rig = Rig::new([400.0, 200.0])
        .sync_modifiers(ModifierSync::FromKeys)
        .warmed_up();
    let mut arena = TreeArena::new();
    let root = arena.add_root(N("根"));
    let child = arena.add_child(root, N("дочерний\tузел")).unwrap();
    let hidden = arena.add_child(child, N("not implicitly copied")).unwrap();
    assert!(arena.set_expanded(root, true));
    let mut state = TreeState::new();
    state.replace_selection([root, child, hidden]);
    let id = Id::unique("copy-formats");
    let cols = [
        ColumnDef::new("name").fixed(180.0),
        ColumnDef::new("value").fixed(60.0),
    ];
    let theme = TableTheme::default();
    let mut cfg = TreeConfig::default();
    rig.frame(vec![], |ui| {
        egui_vtree::virtual_tree(ui, id, &mut arena, &cols, &cfg, &theme, &mut state);
    });
    let modifiers = Modifiers {
        ctrl: true,
        command: true,
        ..Default::default()
    };
    for (format, columns, expected) in [
        (
            TreeCopyFormat::Indented,
            CopyColumns::Visible,
            "根\t7\n  дочерний узел\t7\n",
        ),
        (
            TreeCopyFormat::Flat,
            CopyColumns::Visible,
            "根\t7\nдочерний узел\t7\n",
        ),
        (
            TreeCopyFormat::Flat,
            CopyColumns::FirstVisible,
            "根\nдочерний узел\n",
        ),
    ] {
        cfg.copy_format = format;
        cfg.copy_columns = columns;
        rig.ctx().memory_mut(|m| m.request_focus(id));
        rig.frame(vec![ev::key_event(Key::C, false, modifiers)], |ui| {
            egui_vtree::virtual_tree(ui, id, &mut arena, &cols, &cfg, &theme, &mut state);
        });
        let output = rig.frame(ev::key(Key::C, modifiers), |ui| {
            egui_vtree::virtual_tree(ui, id, &mut arena, &cols, &cfg, &theme, &mut state);
        });
        assert_eq!(output.copied_text().as_deref(), Some(expected));
        assert!(
            state.is_selected(hidden),
            "copy не меняет retained hidden selection"
        );
    }
}

// ─── CopyColumns::Set и CopyOverflow::Truncate (VectRE UI-4 №1–2) ───────

fn multi_fixture() -> (Rig, TreeArena<N>, TreeState, Id) {
    let rig = Rig::new([400.0, 200.0])
        .sync_modifiers(ModifierSync::FromKeys)
        .warmed_up();
    let mut arena = TreeArena::new();
    let a = arena.add_root(N("aa"));
    let b = arena.add_root(N("bb"));
    let c = arena.add_root(N("cc"));
    let mut state = TreeState::new();
    state.replace_selection([a, b, c]);
    let id = Id::unique("tree-copy-multi");
    let cols = [ColumnDef::new("name"), ColumnDef::new("v")];
    let cfg = TreeConfig::default();
    rig.frame(vec![], |ui| {
        egui_vtree::virtual_tree(
            ui,
            id,
            &mut arena,
            &cols,
            &cfg,
            &TableTheme::default(),
            &mut state,
        );
    });
    rig.ctx().memory_mut(|m| m.request_focus(id));
    (rig, arena, state, id)
}

fn copy_multi(
    rig: &Rig,
    arena: &mut TreeArena<N>,
    state: &mut TreeState,
    id: Id,
    cfg: &TreeConfig,
) -> (Option<String>, TreeEvents) {
    let cols = [ColumnDef::new("name"), ColumnDef::new("v")];
    let mut events = TreeEvents::default();
    let out = rig.frame(vec![egui::Event::Copy], |ui| {
        events = egui_vtree::virtual_tree(ui, id, arena, &cols, cfg, &TableTheme::default(), state);
    });
    (out.copied_text(), events)
}

static MAX_COL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[test]
fn tree_copy_columns_set_orders_columns() {
    let (rig, mut arena, mut state, id) = multi_fixture();
    let cfg = TreeConfig {
        copy_format: egui_vtree::TreeCopyFormat::Flat,
        copy_columns: egui_vtree::CopyColumns::Set(&[1, 0]),
        ..Default::default()
    };
    let (text, _) = copy_multi(&rig, &mut arena, &mut state, id, &cfg);
    assert_eq!(text.as_deref(), Some("7\taa\n7\tbb\n7\tcc\n"));
}

#[test]
fn tree_truncate_copies_head_and_reports() {
    let (rig, mut arena, mut state, id) = multi_fixture();
    let mut cfg = TreeConfig {
        copy_format: egui_vtree::TreeCopyFormat::Flat,
        copy_columns: egui_vtree::CopyColumns::FirstVisible,
        copy_limits: CopyLimits {
            max_rows: 2,
            ..Default::default()
        },
        ..Default::default()
    };
    let (text, e) = copy_multi(&rig, &mut arena, &mut state, id, &cfg);
    assert!(text.is_none());
    assert_eq!(e.copy_rejected.unwrap().reason, CopyLimitKind::Rows);
    cfg.copy_overflow = egui_vtree::CopyOverflow::Truncate;
    let (text, e) = copy_multi(&rig, &mut arena, &mut state, id, &cfg);
    assert_eq!(text.as_deref(), Some("aa\nbb\n"));
    assert!(e.copy_rejected.is_none());
    let t = e.copy_truncated.expect("обрыв");
    assert_eq!(
        (t.copied, t.total, t.reason.reason),
        (2, Some(3), CopyLimitKind::Rows)
    );
}

#[test]
fn tree_copy_columns_set_skips_out_of_range_indices() {
    let (rig, mut arena, mut state, id) = multi_fixture();
    let cfg = TreeConfig {
        copy_format: egui_vtree::TreeCopyFormat::Flat,
        copy_columns: egui_vtree::CopyColumns::Set(&[0, 7, usize::MAX]),
        ..Default::default()
    };
    let (text, _) = copy_multi(&rig, &mut arena, &mut state, id, &cfg);
    // Две колонки в дереве: индексы 7 и MAX дают пустые ячейки, `cell` не зовут.
    assert_eq!(text.as_deref(), Some("aa\t\t\nbb\t\t\ncc\t\t\n"));
    assert!(MAX_COL.load(std::sync::atomic::Ordering::Relaxed) <= 1);
}

#[test]
fn tree_truncate_by_scan_budget_reports_unknown_total() {
    let (rig, mut arena, mut state, id) = multi_fixture();
    let cfg = TreeConfig {
        copy_format: egui_vtree::TreeCopyFormat::Flat,
        copy_columns: egui_vtree::CopyColumns::FirstVisible,
        copy_overflow: egui_vtree::CopyOverflow::Truncate,
        copy_limits: CopyLimits {
            max_scan_rows: 2,
            ..Default::default()
        },
        ..Default::default()
    };
    let (text, e) = copy_multi(&rig, &mut arena, &mut state, id, &cfg);
    assert_eq!(text.as_deref(), Some("aa\nbb\n"));
    let t = e.copy_truncated.expect("обрыв");
    assert_eq!(
        (t.copied, t.total, t.reason.reason),
        (2, None, CopyLimitKind::ScanRows),
        "полный подсчёт не делается"
    );
}
