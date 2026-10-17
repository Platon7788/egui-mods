//! Выделение в отображаемом порядке, модификаторы и большой холодный набор.
use egui::{Id, Key, Modifiers, Pos2};
use egui_test_rig::{Rig, ev};
use egui_vtree::{ColumnDef, TableTheme, TreeArena, TreeConfig, TreeEvents, TreeNode, TreeState};
use std::{cell::Cell, rc::Rc};

struct Row {
    text: &'static str,
    matches: Rc<Cell<usize>>,
    cells: Rc<Cell<usize>>,
}
impl TreeNode for Row {
    fn cell(&self, _: usize, out: &mut String) {
        self.cells.set(self.cells.get() + 1);
        out.clear();
        out.push_str(self.text);
    }
    fn matches(&self, s: &str) -> bool {
        self.matches.set(self.matches.get() + 1);
        self.text.contains(s)
    }
    fn compare(&self, other: &Self, _: usize) -> std::cmp::Ordering {
        self.text.cmp(other.text)
    }
}
fn row(text: &'static str) -> Row {
    Row {
        text,
        matches: Rc::new(Cell::new(0)),
        cells: Rc::new(Cell::new(0)),
    }
}

#[test]
fn ctrl_a_on_empty_filtered_view_clears_hidden_selection_once() {
    let rig = Rig::new([400., 240.]).dt(1.).warmed_up();
    let mut arena = TreeArena::new();
    let hidden = arena.add_root(row("hidden"));
    let mut state = TreeState::new();
    state.select(hidden);
    state.set_filter("absent");
    let cfg = TreeConfig {
        keyboard_nav: false,
        ..Default::default()
    };
    frame(&rig, &mut arena, &mut state, &cfg, vec![]);
    rig.ctx()
        .memory_mut(|m| m.request_focus(Id::unique("bulk-tree")));
    let ctrl = Modifiers {
        ctrl: true,
        ..Default::default()
    };
    let input = || {
        let mut events = vec![egui::Event::ModifiersChanged(ctrl)];
        events.extend(ev::key(Key::A, ctrl));
        events
    };
    assert!(frame(&rig, &mut arena, &mut state, &cfg, input()).selection_changed);
    assert_eq!(state.selection_len(), 0);
    assert!(!frame(&rig, &mut arena, &mut state, &cfg, input()).selection_changed);
}
fn frame(
    rig: &Rig,
    a: &mut TreeArena<Row>,
    s: &mut TreeState,
    cfg: &TreeConfig,
    input: Vec<egui::Event>,
) -> TreeEvents {
    let mut event = TreeEvents::default();
    rig.frame(input, |ui| {
        event = egui_vtree::virtual_tree(
            ui,
            Id::unique("bulk-tree"),
            a,
            &[ColumnDef::new("name").fixed(200.)],
            cfg,
            &TableTheme::default(),
            s,
        );
    });
    event
}
fn click(
    rig: &Rig,
    a: &mut TreeArena<Row>,
    s: &mut TreeState,
    cfg: &TreeConfig,
    display: usize,
    mods: Modifiers,
) {
    let mut input = vec![egui::Event::ModifiersChanged(mods)];
    input.extend(ev::click(Pos2::new(100., 30. + display as f32 * 20.), mods));
    frame(rig, a, s, cfg, input);
}

#[test]
fn replace_keeps_the_old_anchor_when_it_survives() {
    // С аудита 2026-10-12 — как у таблицы (VectRE опирается на это):
    // якорь пользователя, попавший в новый набор, сохраняется, иначе —
    // первый входящий узел.
    let mut a = TreeArena::new();
    let first = a.add_root(row("a"));
    let last = a.add_root(row("z"));
    let mut s = TreeState::new();
    s.select(first);
    s.replace_selection([last, first, last]);
    assert_eq!(s.selection_anchor(), Some(first));
    assert_eq!(s.selection_len(), 2);
    assert_eq!(
        s.cursor(),
        Some(last),
        "курсор — последний входящий узел (как у таблицы)"
    );
    s.replace_selection([]);
    assert_eq!(s.selection_anchor(), None);
    assert_eq!(s.cursor(), None, "пустой набор снимает и курсор");
}

#[test]
fn real_ctrl_and_shift_clicks_follow_sorted_display_and_additive_union() {
    let rig = Rig::new([400., 240.]).dt(1.).warmed_up();
    let mut a = TreeArena::new();
    let z = a.add_root(row("z"));
    let b = a.add_root(row("b"));
    let c = a.add_root(row("c"));
    let d = a.add_root(row("d"));
    let mut s = TreeState::new();
    s.set_sort(Some((0, true)));
    let cfg = TreeConfig::default();
    frame(&rig, &mut a, &mut s, &cfg, vec![]);
    click(&rig, &mut a, &mut s, &cfg, 3, Modifiers::NONE);
    let ctrl = Modifiers {
        ctrl: true,
        ..Default::default()
    };
    click(&rig, &mut a, &mut s, &cfg, 0, ctrl);
    assert!(s.is_selected(z) && s.is_selected(b));
    let both = Modifiers {
        ctrl: true,
        shift: true,
        ..Default::default()
    };
    click(&rig, &mut a, &mut s, &cfg, 1, both);
    assert!(s.is_selected(z) && s.is_selected(b) && s.is_selected(c));
    assert!(!s.is_selected(d));
    assert_eq!(s.selection_anchor(), Some(b));
    click(
        &rig,
        &mut a,
        &mut s,
        &cfg,
        2,
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert!(s.is_selected(b) && s.is_selected(c) && s.is_selected(d));
    assert!(!s.is_selected(z), "plain Shift replaces outside selection");
    click(&rig, &mut a, &mut s, &cfg, 1, ctrl);
    assert!(!s.is_selected(c), "Ctrl deselects the clicked row");
}

#[test]
fn ctrl_a_replaces_with_only_visible_filtered_nodes_and_first_display_anchor() {
    let rig = Rig::new([400., 240.]).dt(1.).warmed_up();
    let mut a = TreeArena::new();
    let z = a.add_root(row("yes-z"));
    let child = a.add_child(z, row("yes-child")).unwrap();
    let b = a.add_root(row("yes-b"));
    let hidden = a.add_root(row("no"));
    let mut s = TreeState::new();
    s.set_sort(Some((0, true)));
    s.select(hidden);
    let cfg = TreeConfig::default();
    frame(&rig, &mut a, &mut s, &cfg, vec![]);
    rig.ctx()
        .memory_mut(|m| m.request_focus(Id::unique("bulk-tree")));
    let ctrl = Modifiers {
        ctrl: true,
        ..Default::default()
    };
    let mut input = vec![egui::Event::ModifiersChanged(ctrl)];
    input.extend(ev::key(Key::A, ctrl));
    frame(&rig, &mut a, &mut s, &cfg, input);
    assert!(s.is_selected(z) && s.is_selected(b) && s.is_selected(hidden));
    assert!(
        !s.is_selected(child),
        "collapsed descendants are not selected implicitly"
    );
    s.set_filter("yes-b");
    frame(&rig, &mut a, &mut s, &cfg, vec![]);
    let mut input = vec![egui::Event::ModifiersChanged(ctrl)];
    input.extend(ev::key(Key::A, ctrl));
    frame(&rig, &mut a, &mut s, &cfg, input);
    assert_eq!(s.selected().collect::<Vec<_>>(), [b]);
    assert_eq!(s.selection_anchor(), Some(b));
}

#[test]
fn hundred_thousand_bulk_nodes_do_not_revisit_filter_or_hidden_cell_callbacks_on_idle() {
    let matches = Rc::new(Cell::new(0));
    let cells = Rc::new(Cell::new(0));
    let mut a = TreeArena::new();
    let nodes: Vec<_> = (0..100_000)
        .map(|_| {
            a.add_root(Row {
                text: "yes",
                matches: matches.clone(),
                cells: cells.clone(),
            })
        })
        .collect();
    let mut s = TreeState::new();
    s.set_filter("yes");
    let cols = [ColumnDef::new("name")];
    assert_eq!(s.filtered_len(&a, &cols), nodes.len());
    assert_eq!(matches.get(), nodes.len());
    let visits = Cell::new(0);
    s.replace_selection(
        nodes
            .iter()
            .rev()
            .copied()
            .inspect(|_| visits.set(visits.get() + 1)),
    );
    assert_eq!(visits.get(), nodes.len());
    assert_eq!(s.selection_anchor(), nodes.last().copied());
    let rig = Rig::new([400., 240.]).warmed_up();
    let cfg = TreeConfig::default();
    frame(&rig, &mut a, &mut s, &cfg, vec![]);
    matches.set(0);
    cells.set(0);
    frame(&rig, &mut a, &mut s, &cfg, vec![]);
    assert_eq!(matches.get(), 0, "warm flat cache does not rerun filtering");
    assert!(cells.get() <= 20, "only viewport cells may be composed");
    assert_eq!(s.selection_len(), 100_000);
}

#[test]
fn primary_drop_uses_release_position_before_later_hover_and_secondary_cancels() {
    let rig = Rig::new([400., 240.]).warmed_up();
    let mut a = TreeArena::new();
    let target = a.add_root(row("target"));
    let mut s = TreeState::new();
    let cfg = TreeConfig {
        accept_drops: true,
        corner_radius: 16.,
        ..Default::default()
    };
    frame(&rig, &mut a, &mut s, &cfg, vec![]);
    let release = |button| egui::Event::PointerButton {
        pos: Pos2::new(100., 30.),
        button,
        pressed: false,
        modifiers: Modifiers::NONE,
    };
    let install = || {
        egui::DragAndDrop::set_payload(
            rig.ctx(),
            egui_vtree::RowDragPayload {
                source: Id::unique("external"),
                items: egui_vtree::DragItems::Rows(vec![9]),
            },
        )
    };
    install();
    let e = frame(
        &rig,
        &mut a,
        &mut s,
        &cfg,
        vec![
            release(egui::PointerButton::Primary),
            egui::Event::PointerMoved(Pos2::new(450., 250.)),
        ],
    );
    assert!(e.dropped);
    assert_eq!(e.dropped_on, Some(target));
    install();
    let e = frame(
        &rig,
        &mut a,
        &mut s,
        &cfg,
        vec![
            release(egui::PointerButton::Secondary),
            release(egui::PointerButton::Primary),
        ],
    );
    assert!(
        !e.dropped && !e.drop_allowed(),
        "first non-primary release cancels the payload"
    );
}
