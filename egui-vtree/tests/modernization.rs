use egui::{Id, Key, Modifiers, Pos2};
use egui_test_rig::{Rig, ev};
use egui_vtree::{ColumnDef, TableTheme, TreeArena, TreeConfig, TreeEvents, TreeNode, TreeState};

#[derive(Clone)]
struct N(&'static str);
impl TreeNode for N {
    fn cell(&self, _: usize, out: &mut String) {
        out.clear();
        out.push_str(self.0);
    }
    fn matches(&self, needle: &str) -> bool {
        self.0.contains(needle)
    }
    fn compare(&self, other: &Self, _: usize) -> std::cmp::Ordering {
        self.0.cmp(other.0)
    }
    fn cell_editable(&self, _: usize) -> bool {
        true
    }
}
fn frame(
    rig: &Rig,
    arena: &mut TreeArena<N>,
    state: &mut TreeState,
    input: Vec<egui::Event>,
) -> TreeEvents {
    let mut event = TreeEvents::default();
    rig.frame(input, |ui| {
        event = egui_vtree::virtual_tree(
            ui,
            Id::unique("tree-modern"),
            arena,
            &[ColumnDef::new("name").fixed(180.0)],
            &TreeConfig {
                text_editable: true,
                ..Default::default()
            },
            &TableTheme::default(),
            state,
        );
    });
    event
}
#[test]
fn editor_keeps_focus_and_draft_across_accesskit_scope_switches() {
    let rig = Rig::new([500., 300.]).warmed_up();
    let mut arena = TreeArena::new();
    let node = arena.add_root(N("original"));
    let mut state = TreeState::new();
    frame(&rig, &mut arena, &mut state, vec![]);
    assert!(state.start_editing(node, 0, String::new()));
    frame(&rig, &mut arena, &mut state, vec![]);
    frame(
        &rig,
        &mut arena,
        &mut state,
        vec![egui::Event::Text("A".into())],
    );
    rig.ctx().enable_accesskit();
    frame(
        &rig,
        &mut arena,
        &mut state,
        vec![egui::Event::Text("B".into())],
    );
    rig.ctx().disable_accesskit();
    frame(
        &rig,
        &mut arena,
        &mut state,
        vec![egui::Event::Text("C".into())],
    );
    let event = frame(
        &rig,
        &mut arena,
        &mut state,
        ev::key(Key::Enter, Modifiers::NONE),
    );
    assert_eq!(event.cell_edit_committed, Some((node, 0, "ABC".into())));
}
#[test]
fn mutable_data_refreshes_filter_and_sorted_order() {
    let mut a = TreeArena::new();
    let x = a.add_root(N("z"));
    let y = a.add_root(N("b"));
    let cols = [ColumnDef::new("name")];
    let mut s = TreeState::new();
    s.set_sort(Some((0, true)));
    assert_eq!(s.filtered_len(&a, &cols), 2);
    assert_eq!(s.view().collect::<Vec<_>>(), [y, x]);
    a.get_mut(x).unwrap().data_mut().0 = "a";
    assert_eq!(s.filtered_len(&a, &cols), 2);
    assert_eq!(s.view().collect::<Vec<_>>(), [x, y]);
    s.set_filter("a");
    assert_eq!(s.filtered_len(&a, &cols), 1);
    a.update_data(x, |n| n.0 = "q");
    assert_eq!(s.filtered_len(&a, &cols), 0);
}
struct ContextNode;
impl egui_vtree::TreeNodeCtx<bool> for ContextNode {
    fn cell(&self, _: &bool, _: usize, out: &mut String) {
        out.clear();
        out.push('x');
    }
    fn matches(&self, ctx: &bool, _: &str) -> bool {
        *ctx
    }
}
#[test]
fn explicit_context_invalidation_refreshes_same_arena() {
    let mut a = TreeArena::new();
    a.add_root(ContextNode);
    let mut s = TreeState::new();
    s.set_filter("active");
    let cols = [ColumnDef::new("name")];
    assert_eq!(s.filtered_len_with(&a, &true, &cols), 1);
    s.invalidate_view();
    assert_eq!(s.filtered_len_with(&a, &false, &cols), 0);
}
#[test]
fn replacement_preserves_draft_once_and_refuses_overwrite() {
    let rig = Rig::new([400.0, 200.0]).warmed_up();
    let mut a = TreeArena::new();
    let n = a.add_root(N("A"));
    let mut s = TreeState::new();
    frame(&rig, &mut a, &mut s, vec![]);
    assert!(s.start_editing(n, 0, "draft-A".into()));
    frame(&rig, &mut a, &mut s, vec![]);
    frame(&rig, &mut a, &mut s, vec![]);
    let mut b = TreeArena::new();
    let foreign = b.add_root(N("B"));
    assert_eq!(n, foreign);
    s.select(n);
    let e = frame(&rig, &mut b, &mut s, vec![]);
    assert!(e.selection_changed && !s.is_selected(foreign));
    let interrupted = e.cell_edit_interrupted.expect("lossless interruption");
    assert_eq!(interrupted.original, "A");
    assert_eq!(interrupted.draft, "draft-A");
    assert!(!s.start_editing(foreign, 0, "replacement".into()));
    assert!(
        frame(&rig, &mut b, &mut s, vec![])
            .cell_edit_interrupted
            .is_none()
    );
    assert_eq!(s.take_edit_draft().unwrap().draft, "draft-A");
    assert!(s.start_editing(foreign, 0, "B".into()));
}
#[test]
fn explicit_remap_preserves_actual_editor_focus_and_commits_to_target() {
    let rig = Rig::new([400.0, 200.0]).warmed_up();
    let mut a = TreeArena::new();
    let n = a.add_root(N("A"));
    let mut s = TreeState::new();
    frame(&rig, &mut a, &mut s, vec![]);
    assert!(s.start_editing(n, 0, "draft".into()));
    frame(&rig, &mut a, &mut s, vec![]);
    frame(&rig, &mut a, &mut s, vec![]);
    let focus = rig.ctx().memory(|m| m.focused());
    assert!(focus.is_some());
    let mut b = TreeArena::new();
    b.add_root(N("other"));
    let target = b.add_root(N("A"));
    let _ = s.remap_selection(&b, |old| (old == n).then_some(target));
    assert!(
        frame(&rig, &mut b, &mut s, vec![])
            .cell_edit_interrupted
            .is_none()
    );
    assert_eq!(rig.ctx().memory(|m| m.focused()), focus);
    frame(&rig, &mut b, &mut s, vec![egui::Event::Text("X".into())]);
    let e = frame(
        &rig,
        &mut b,
        &mut s,
        vec![ev::key_event(Key::Enter, true, Modifiers::NONE)],
    );
    let (row, col, value) = e.cell_edit_committed.expect("own Enter commits");
    assert_eq!((row, col), (target, 0));
    assert!(value.contains('X'));
}
#[test]
fn matching_lazy_filter_requests_load_without_mutating_expansion() {
    let rig = Rig::new([400.0, 200.0]).dt(1.0).warmed_up();
    let mut a = TreeArena::new();
    let n = a.add_root(N("A"));
    assert!(a.set_expandable(n, true));
    let mut s = TreeState::new();
    s.set_filter("A");
    frame(&rig, &mut a, &mut s, vec![]);
    frame(&rig, &mut a, &mut s, vec![]);
    let version = a.version();
    let e = frame(
        &rig,
        &mut a,
        &mut s,
        ev::click(Pos2::new(13.0, 30.0), Modifiers::NONE),
    );
    assert_eq!(e.load_requested, Some(n));
    assert!(e.toggled_expand.is_none());
    assert_eq!(a.version(), version);
    assert!(!a.get(n).unwrap().expanded());
}
#[test]
fn shift_from_hidden_child_resolves_visible_parent() {
    let rig = Rig::new([400.0, 200.0]).dt(1.0).warmed_up();
    let mut a = TreeArena::new();
    let p = a.add_root(N("parent"));
    let c = a.add_child(p, N("child")).unwrap();
    let q = a.add_root(N("next"));
    let mut s = TreeState::new();
    s.select(c);
    frame(&rig, &mut a, &mut s, vec![]);
    frame(&rig, &mut a, &mut s, vec![]);
    let mods = Modifiers {
        shift: true,
        ..Default::default()
    };
    let mut input = vec![egui::Event::ModifiersChanged(mods)];
    input.extend(ev::click(Pos2::new(100.0, 50.0), mods));
    frame(&rig, &mut a, &mut s, input);
    assert!(s.is_selected(p) && s.is_selected(q));
    assert!(!s.is_selected(c));
    assert_eq!(s.selection_anchor(), Some(p));
}

#[test]
fn arrow_right_reaches_child_beyond_u16_depth() {
    let rig = Rig::new([400.0, 200.0]).warmed_up();
    let mut a = TreeArena::new();
    let mut current = a.add_root(N("deep"));
    for _ in 0..65535 {
        assert!(a.set_expanded(current, true));
        current = a.add_child(current, N("deep")).unwrap();
    }
    let parent = current;
    let child = a.add_child(parent, N("child")).unwrap();
    assert!(a.set_expanded(parent, true));
    let mut state = TreeState::new();
    state.select(parent);
    state.scroll_to_node(parent);
    frame(&rig, &mut a, &mut state, vec![]);
    rig.ctx()
        .memory_mut(|m| m.request_focus(Id::unique("tree-modern")));
    frame(
        &rig,
        &mut a,
        &mut state,
        vec![ev::key_event(Key::ArrowRight, true, Modifiers::NONE)],
    );
    assert_eq!(state.cursor(), Some(child));
}

#[test]
fn home_then_append_does_not_restore_tail_follow() {
    let rig = Rig::new([400.0, 200.0]).warmed_up();
    let mut a = TreeArena::new();
    let mut last = a.add_root(N("row"));
    for _ in 1..100 {
        last = a.add_root(N("row"));
    }
    let mut s = TreeState::new();
    s.scroll_to_node(last);
    let run = |a: &mut TreeArena<N>, s: &mut TreeState, events| {
        rig.frame(events, |ui| {
            egui_vtree::virtual_tree(
                ui,
                Id::unique("follow"),
                a,
                &[ColumnDef::new("name")],
                &TreeConfig {
                    auto_scroll_on_append: true,
                    ..Default::default()
                },
                &TableTheme::default(),
                s,
            );
        });
    };
    run(&mut a, &mut s, vec![]);
    assert!(s.scroll_row() > 0.0);
    rig.ctx()
        .memory_mut(|m| m.request_focus(Id::unique("follow")));
    run(
        &mut a,
        &mut s,
        vec![ev::key_event(Key::Home, true, Modifiers::NONE)],
    );
    assert_eq!(s.scroll_row(), 0.0);
    a.add_root(N("new"));
    run(&mut a, &mut s, vec![]);
    assert_eq!(s.scroll_row(), 0.0);
}
#[test]
fn rounded_outer_shape_and_cut_corner_ignore_click() {
    let rig = Rig::new([400.0, 200.0]).warmed_up();
    let mut a = TreeArena::new();
    a.add_root(N("row"));
    let mut s = TreeState::new();
    let mut event = TreeEvents::default();
    let mut theme = TableTheme::default();
    theme.bg = egui::Color32::from_rgb(3, 5, 7);
    let cfg = TreeConfig {
        corner_radius: 20.0,
        ..Default::default()
    };
    let mut run = |input| {
        rig.frame(input, |ui| {
            event = egui_vtree::virtual_tree(
                ui,
                Id::unique("rounded"),
                &mut a,
                &[ColumnDef::new("name").fixed(180.0)],
                &cfg,
                &theme,
                &mut s,
            );
        })
    };
    let output = run(vec![]);
    assert!(
        output
            .rects_with_fill(theme.bg)
            .iter()
            .any(|r| r.corner_radius.nw == 20 && r.corner_radius.sw == 20)
    );
    run(vec![]);
    run(ev::click(Pos2::new(0.5, 0.5), Modifiers::NONE));
    assert!(!event.sort_changed && event.clicked.is_none());
    assert!(!rig.ctx().memory(|m| m.has_focus(Id::unique("rounded"))));
}

#[test]
fn take_active_draft_before_document_close_is_lossless_and_one_shot() {
    let rig = Rig::new([400., 200.]).warmed_up();
    let mut arena = TreeArena::new();
    let node = arena.add_root(N("original"));
    let mut state = TreeState::new();
    assert!(state.start_editing(node, 0, "draft".into()));
    frame(&rig, &mut arena, &mut state, vec![]);
    let draft = state
        .take_edit_draft()
        .expect("active tree draft before close");
    assert_eq!(draft.row, node);
    assert_eq!(draft.original, "original");
    assert_eq!(draft.draft, "draft");
    assert_eq!(
        draft.reason,
        egui_vtree::CellEditInterruptionReason::ExplicitReset
    );
    assert!(state.take_edit_draft().is_none());
    assert!(state.editing_cell().is_none());
    assert!(
        frame(&rig, &mut arena, &mut state, vec![])
            .cell_edit_committed
            .is_none()
    );
    assert!(state.start_editing(node, 0, "next".into()));
}

/// Ленивый узел под фильтром раскрывается с первого клика: дети пришли —
/// они на экране.
#[test]
fn lazy_node_opened_under_a_filter_shows_children_when_they_arrive() {
    let rig = Rig::new([400.0, 200.0]).dt(1.0).warmed_up();
    let mut a = TreeArena::new();
    let n = a.add_root(N("A"));
    assert!(a.set_expandable(n, true));
    let mut s = TreeState::new();
    s.set_filter("A");
    frame(&rig, &mut a, &mut s, vec![]);
    frame(&rig, &mut a, &mut s, vec![]);
    let click = || ev::click(Pos2::new(13.0, 30.0), Modifiers::NONE);
    assert_eq!(frame(&rig, &mut a, &mut s, click()).load_requested, Some(n));
    let child = a.add_child(n, N("A child")).unwrap();
    frame(&rig, &mut a, &mut s, vec![]);
    assert!(s.view_rows().iter().any(|r| r.node == child));
}

#[test]
fn collapsing_a_node_that_is_still_loading_does_not_request_it_again() {
    let rig = Rig::new([400.0, 200.0]).dt(1.0).warmed_up();
    let mut a = TreeArena::new();
    let n = a.add_root(N("A"));
    assert!(a.set_expandable(n, true));
    let mut s = TreeState::new();
    frame(&rig, &mut a, &mut s, vec![]);
    frame(&rig, &mut a, &mut s, vec![]);
    let click = || ev::click(Pos2::new(13.0, 30.0), Modifiers::NONE);
    assert_eq!(frame(&rig, &mut a, &mut s, click()).load_requested, Some(n));
    assert!(a.get(n).unwrap().expanded());
    assert_eq!(frame(&rig, &mut a, &mut s, click()).load_requested, None);
    assert!(!a.get(n).unwrap().expanded());
}
