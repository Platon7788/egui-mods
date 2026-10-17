//! Регрессии аудита 2026-10-12: баги и производительность `egui-vtree`.

use std::time::Duration;

use eframe::egui::{self, Id, Modifiers, Pos2, Vec2};
use egui_test_rig::{Rig, ev};
use egui_vtable::{ColumnDef, Selection, TableTheme};
use egui_vtree::{TreeArena, TreeConfig, TreeNode, TreeState, virtual_tree};

struct Item(String);

impl TreeNode for Item {
    fn cell(&self, _col: usize, out: &mut String) {
        out.clear();
        out.push_str(&self.0);
    }
    fn cell_editable(&self, _col: usize) -> bool {
        true
    }
    fn matches(&self, needle: &str) -> bool {
        self.0.contains(needle)
    }
}

fn arena(n: usize) -> TreeArena<Item> {
    let mut a = TreeArena::new();
    for i in 0..n {
        a.add_root(Item(format!("node_{i}")));
    }
    a
}

fn cols() -> Vec<ColumnDef> {
    vec![ColumnDef::new("name").fixed(200.0)]
}

// ─── B2: start_editing на строке за экраном ────────────────────────────

#[test]
fn start_editing_on_offscreen_node_requests_a_repaint_for_the_deferred_scroll() {
    let rig = Rig::new(Vec2::new(400.0, 200.0)).warmed_up().untimed();
    let mut arena = arena(200);
    let (cols, theme) = (cols(), TableTheme::default());
    let cfg = TreeConfig {
        text_editable: true,
        ..Default::default()
    };
    let mut state = TreeState::new();
    let mut frame = |state: &mut TreeState| {
        rig.frame(vec![], |ui| {
            virtual_tree(ui, Id::unique("t"), &mut arena, &cols, &cfg, &theme, state);
        })
        .repaint_delay()
    };
    for _ in 0..4 {
        frame(&mut state);
    }
    assert_eq!(frame(&mut state), Duration::MAX, "покой");
    let node = {
        let n = state.view().nth(150).expect("узел 150 в плоском виде");
        n
    };
    assert!(state.start_editing(node, 0, "x".into()));
    assert_eq!(
        frame(&mut state),
        Duration::ZERO,
        "отложенный scroll_to просит следующий кадр"
    );
    for _ in 0..4 {
        frame(&mut state);
    }
    assert_eq!(state.editing_cell(), Some((node, 0)));
}

// ─── B3: «N из M» догоняет число строк ────────────────────────────────

#[test]
fn changed_visible_len_requests_one_repaint_for_count_shown_before_tree() {
    let rig = Rig::new(Vec2::new(400.0, 300.0)).warmed_up().dt(1.0);
    let mut arena = arena(100);
    let (cols, theme) = (cols(), TableTheme::default());
    let cfg = TreeConfig::default();
    let mut state = TreeState::new();
    let mut shown = Vec::new();
    let mut frame = |state: &mut TreeState, shown: &mut Vec<usize>| {
        rig.frame(vec![], |ui| {
            shown.push(state.visible_len());
            virtual_tree(ui, Id::unique("c"), &mut arena, &cols, &cfg, &theme, state);
        })
        .repaint_delay()
    };
    for _ in 0..4 {
        frame(&mut state, &mut shown);
    }
    assert_eq!(frame(&mut state, &mut shown), Duration::MAX, "покой");
    state.set_filter("node_1");
    assert_eq!(
        frame(&mut state, &mut shown),
        Duration::ZERO,
        "число строк изменилось — один кадр"
    );
    // egui на каждый `request_repaint` даёт два кадра.
    assert_eq!(frame(&mut state, &mut shown), Duration::ZERO);
    assert_eq!(frame(&mut state, &mut shown), Duration::MAX, "счёт догнал");
    assert_eq!(shown[shown.len() - 4..], [100, 100, 11, 11]);
}

// ─── B7: колесо над деревом внутри ScrollArea ─────────────────────────

fn nested_frame(
    rig: &Rig,
    arena: &mut TreeArena<Item>,
    state: &mut TreeState,
    events: Vec<egui::Event>,
) -> f32 {
    let (cols, theme, cfg) = (cols(), TableTheme::default(), TreeConfig::default());
    let mut offset = 0.0;
    rig.frame(events, |ui| {
        let out = egui::ScrollArea::vertical()
            .id_salt("parent")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.allocate_ui(Vec2::new(380.0, 200.0), |ui| {
                    virtual_tree(ui, Id::unique("nested"), arena, &cols, &cfg, &theme, state);
                });
                ui.add_space(800.0);
            });
        offset = out.state.clamped_offset().y;
    });
    offset
}

#[test]
fn wheel_over_tree_scrolls_the_tree_and_leftover_at_the_edge_goes_to_the_parent() {
    let rig = Rig::new(Vec2::new(400.0, 300.0)).warmed_up().dt(1.0);
    let mut arena = arena(100);
    let mut state = TreeState::new();
    let over = Pos2::new(100.0, 100.0);
    nested_frame(
        &rig,
        &mut arena,
        &mut state,
        vec![egui::Event::PointerMoved(over)],
    );
    // Умеренная прокрутка: дерево забирает всё, родитель стоит.
    let mut parent = 0.0;
    nested_frame(
        &rig,
        &mut arena,
        &mut state,
        vec![ev::wheel(Vec2::new(0.0, -60.0), Modifiers::NONE)],
    );
    for _ in 0..8 {
        parent = nested_frame(&rig, &mut arena, &mut state, vec![]);
    }
    assert!(state.scroll_row() > 0.0, "дерево прокрутилось");
    assert_eq!(parent, 0.0, "родитель не двигается, пока дерево может");
    // Докрутить дерево до конца: остаток отдаётся родителю.
    for _ in 0..40 {
        parent = nested_frame(
            &rig,
            &mut arena,
            &mut state,
            vec![ev::wheel(Vec2::new(0.0, -400.0), Modifiers::NONE)],
        );
    }
    for _ in 0..8 {
        parent = nested_frame(&rig, &mut arena, &mut state, vec![]);
    }
    let end = state.scroll_row();
    assert!(end >= 90.0, "дерево упёрлось в конец: {end}");
    assert!(parent > 0.0, "у края дерева колесо прокручивает родителя");
}

#[allow(dead_code)]
fn _unused(_: Selection) {}

// ─── B1: Ctrl+C не просматривает вид после последнего выделенного узла ─

#[test]
fn copy_of_one_selected_node_stops_scanning_after_it() {
    use egui::Key;
    use egui_test_rig::ModifierSync;
    use egui_vtable::CopyLimits;
    let rig = Rig::new([500., 300.])
        .sync_modifiers(ModifierSync::FromKeys)
        .warmed_up();
    let mut arena = arena(5_000);
    let (cols, theme) = (cols(), TableTheme::default());
    let cfg = TreeConfig {
        copy_limits: CopyLimits {
            max_scan_rows: 100,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut state = TreeState::new();
    let first = arena.roots()[2];
    state.select(first);
    let id = Id::unique("b1-tree");
    let mut rejected = None;
    let mut frame = |events: Vec<egui::Event>| {
        rig.frame(events, |ui| {
            rejected =
                virtual_tree(ui, id, &mut arena, &cols, &cfg, &theme, &mut state).copy_rejected;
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
    assert!(rejected.is_none(), "{rejected:?}");
    assert_eq!(out.copied_text().as_deref(), Some("node_2\n"));
}
