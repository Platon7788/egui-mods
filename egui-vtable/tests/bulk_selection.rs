//! Display-диапазоны, буквальный Ctrl и авторитетная позиция drop.
use egui::{Id, Key, Modifiers, Pos2};
use egui_test_rig::{Rig, ev};
use egui_vtable::{ColumnDef, TableConfig, TableEvents, TableRow, TableState, TableTheme};

struct Row(usize);
impl TableRow for Row {
    fn cell(&self, _: usize, out: &mut String) {
        out.clear();
        out.push_str(if self.0 % 2 == 1 { "yes" } else { "no" });
    }
    fn matches(&self, _: &str) -> bool {
        self.0 % 2 == 1
    }
    fn compare(&self, other: &Self, _: usize) -> std::cmp::Ordering {
        self.0.cmp(&other.0)
    }
}
fn frame(
    rig: &Rig,
    rows: &[Row],
    state: &mut TableState,
    cfg: &TableConfig,
    input: Vec<egui::Event>,
) -> TableEvents {
    let mut event = TableEvents::default();
    rig.frame(input, |ui| {
        event = egui_vtable::virtual_table(
            ui,
            Id::unique("bulk-table"),
            rows,
            1,
            &[ColumnDef::new("name").fixed(220.)],
            cfg,
            &TableTheme::default(),
            state,
        );
    });
    event
}
fn click(
    rig: &Rig,
    rows: &[Row],
    state: &mut TableState,
    cfg: &TableConfig,
    display: usize,
    mods: Modifiers,
) {
    let rect = rig
        .ctx()
        .read_response(Id::unique("bulk-table"))
        .unwrap()
        .rect;
    // Высота заголовка совпадает с row_h; проверяется фактическое clicked ниже.
    let p = Pos2::new(rect.left() + 80., rect.top() + 30. + display as f32 * 20.);
    let e = frame(rig, rows, state, cfg, ev::click(p, mods));
    assert!(e.clicked.is_some(), "нажатие действительно попало в строку");
}
fn selected(state: &TableState) -> Vec<usize> {
    state.selected().collect()
}
fn ctrl() -> Modifiers {
    Modifiers {
        ctrl: true,
        ..Default::default()
    }
}

#[test]
fn ctrl_a_on_empty_filtered_view_clears_hidden_selection_once() {
    let rig = rig();
    let rows = [Row(0)];
    let mut state = TableState::new();
    state.select(0);
    state.set_filter("yes");
    let cfg = TableConfig {
        keyboard_nav: false,
        ..Default::default()
    };
    frame(&rig, &rows, &mut state, &cfg, vec![]);
    rig.ctx()
        .memory_mut(|m| m.request_focus(Id::unique("bulk-table")));
    assert!(frame(&rig, &rows, &mut state, &cfg, ev::key(Key::A, ctrl())).selection_changed);
    assert_eq!(state.selection_len(), 0);
    assert!(!frame(&rig, &rows, &mut state, &cfg, ev::key(Key::A, ctrl())).selection_changed);
}
fn shift() -> Modifiers {
    Modifiers {
        shift: true,
        ..Default::default()
    }
}
fn ctrl_shift() -> Modifiers {
    Modifiers {
        ctrl: true,
        shift: true,
        ..Default::default()
    }
}
fn rig() -> Rig {
    Rig::new([500., 300.])
        .dt(1.)
        .sync_modifiers(egui_test_rig::ModifierSync::FromKeysAndPointer)
        .warmed_up()
}

#[test]
fn pointer_ctrl_shift_unions_display_interval_and_plain_shift_replaces() {
    let rig = rig();
    let rows: Vec<_> = (0..10).map(Row).collect();
    let cfg = TableConfig::default();
    let mut state = TableState::new();
    state.set_filter("yes");
    frame(&rig, &rows, &mut state, &cfg, vec![]);
    frame(&rig, &rows, &mut state, &cfg, vec![]);
    assert_eq!(state.view(), &[1, 3, 5, 7, 9]);
    click(&rig, &rows, &mut state, &cfg, 0, Modifiers::NONE);
    click(&rig, &rows, &mut state, &cfg, 3, ctrl());
    assert_eq!(selected(&state), [1, 7]);
    assert_eq!(state.selection_anchor(), Some(7));
    click(&rig, &rows, &mut state, &cfg, 1, ctrl_shift());
    assert_eq!(selected(&state), [1, 3, 5, 7]);
    assert_eq!(state.selection_anchor(), Some(7));
    click(&rig, &rows, &mut state, &cfg, 4, shift());
    assert_eq!(selected(&state), [7, 9]);
}

#[test]
fn hidden_anchor_adds_only_target_then_establishes_visible_anchor() {
    let rig = rig();
    let rows: Vec<_> = (0..10).map(Row).collect();
    let cfg = TableConfig::default();
    let mut state = TableState::new();
    state.set_filter("yes");
    state.select(0);
    frame(&rig, &rows, &mut state, &cfg, vec![]);
    frame(&rig, &rows, &mut state, &cfg, vec![]);
    click(&rig, &rows, &mut state, &cfg, 3, ctrl_shift());
    assert_eq!(selected(&state), [0, 7]);
    assert_eq!(state.selection_anchor(), Some(7));
    click(&rig, &rows, &mut state, &cfg, 4, shift());
    assert_eq!(selected(&state), [7, 9]);
}

#[test]
fn keyboard_literal_ctrl_shift_unions_and_ctrl_a_is_idempotent_without_navigation() {
    let rig = rig();
    let rows: Vec<_> = (0..1000).map(Row).collect();
    let mut cfg = TableConfig::default();
    let mut state = TableState::new();
    state.set_filter("yes");
    frame(&rig, &rows, &mut state, &cfg, vec![]);
    state.select(1);
    let _ = state.toggle_selection(7);
    rig.ctx()
        .memory_mut(|m| m.request_focus(Id::unique("bulk-table")));
    let e = frame(
        &rig,
        &rows,
        &mut state,
        &cfg,
        ev::key(Key::ArrowDown, ctrl_shift()),
    );
    assert!(e.selection_changed);
    assert_eq!(selected(&state), [1, 7, 9]);
    cfg.keyboard_nav = false;
    assert!(!ctrl().command, "проверяется буквальный Windows Ctrl");
    let e = frame(&rig, &rows, &mut state, &cfg, ev::key(Key::A, ctrl()));
    assert!(e.selection_changed);
    assert_eq!(selected(&state), (1..1000).step_by(2).collect::<Vec<_>>());
    let e = frame(&rig, &rows, &mut state, &cfg, ev::key(Key::A, ctrl()));
    assert!(!e.selection_changed, "повтор не сообщает ложное изменение");
}

#[test]
fn drop_release_inside_survives_later_hover_outside_but_cut_corner_and_secondary_cancel() {
    let rig = rig();
    let rows = [Row(1)];
    let mut state = TableState::new();
    let cfg = TableConfig {
        accept_drops: true,
        corner_radius: 24.,
        ..Default::default()
    };
    frame(&rig, &rows, &mut state, &cfg, vec![]);
    frame(&rig, &rows, &mut state, &cfg, vec![]);
    let rect = rig
        .ctx()
        .read_response(Id::unique("bulk-table"))
        .unwrap()
        .rect;
    let inside = Pos2::new(rect.left() + 80., rect.top() + 30.);
    let outside = rect.right_bottom() + egui::vec2(30., 30.);
    let corner = Pos2::new(rect.left() + 0.5, rect.bottom() - 0.5);
    assert!(rect.contains(corner));
    assert!(!egui_vtable::layout::rounded_contains(
        rect,
        cfg.corner_radius,
        corner
    ));
    let install = || {
        egui::DragAndDrop::set_payload(
            rig.ctx(),
            egui_vtable::RowDragPayload {
                source: Id::unique("external"),
                items: egui_vtable::DragItems::Rows(vec![99]),
            },
        )
    };
    let release = |p, button| ev::pointer_button(p, button, false, Modifiers::NONE);
    install();
    let e = frame(
        &rig,
        &rows,
        &mut state,
        &cfg,
        vec![
            release(inside, egui::PointerButton::Primary),
            egui::Event::PointerMoved(outside),
        ],
    );
    assert!(e.dropped);
    assert_eq!(e.dropped_on, Some(0));
    install();
    let e = frame(
        &rig,
        &rows,
        &mut state,
        &cfg,
        vec![
            release(corner, egui::PointerButton::Primary),
            egui::Event::PointerMoved(inside),
        ],
    );
    assert!(
        !e.dropped && !e.drop_allowed(),
        "hover не перенаправляет release из вырезанного угла"
    );
    install();
    let e = frame(
        &rig,
        &rows,
        &mut state,
        &cfg,
        vec![
            release(inside, egui::PointerButton::Secondary),
            release(inside, egui::PointerButton::Primary),
        ],
    );
    assert!(!e.dropped && !e.drop_allowed());
}
