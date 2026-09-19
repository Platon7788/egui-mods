//! Headless-регрессии `egui-vtree` (из аудита egui-listing, 19.09.2026):
//! фокус держится между кадрами, Enter коммитит инлайн-правку.

use eframe::egui::{self, Id, Pos2, RawInput, Rect, Vec2};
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
}

struct Rig {
    ctx: egui::Context,
    size: Vec2,
}

impl Rig {
    fn new(size: Vec2) -> Self {
        let ctx = egui::Context::default();
        let mut raw = RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, size));
        ctx.run_ui(raw, |_ui| {}).drop_without_applying_deltas();
        Self { ctx, size }
    }

    fn frame<F: FnMut(&mut egui::Ui)>(&self, events: Vec<egui::Event>, mut ui_fn: F) {
        let mut raw = RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, self.size));
        raw.events = events;
        self.ctx
            .run_ui(raw, |ui| ui_fn(ui))
            .drop_without_applying_deltas();
    }
}

fn click_at(pos: Pos2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        },
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        },
    ]
}

fn key_press(key: egui::Key) -> Vec<egui::Event> {
    vec![
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        },
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        },
    ]
}

fn arena(n: usize) -> TreeArena<Item> {
    let mut a = TreeArena::new();
    for i in 0..n {
        a.add_root(Item(format!("node_{i}")));
    }
    a
}

#[test]
fn keyboard_nav_keeps_focus_across_frames() {
    let rig = Rig::new(Vec2::new(400.0, 300.0));
    let mut arena = arena(30);
    let cols = vec![ColumnDef::new("name").fixed(200.0)];
    let cfg = TreeConfig {
        selection: Selection::Single,
        ..Default::default()
    };
    let theme = TableTheme::default();
    let mut state = TreeState::new();
    let roots: Vec<_> = arena.roots().to_vec();
    let mut run = |ev: Vec<egui::Event>, state: &mut TreeState, arena: &mut TreeArena<Item>| {
        rig.frame(ev, |ui| {
            let _ = virtual_tree(ui, Id::new("k"), arena, &cols, &cfg, &theme, state);
        });
    };
    run(vec![], &mut state, &mut arena);
    // Заголовок 20 px, строки 20 px → строка 2 ≈ y 70.
    run(click_at(Pos2::new(100.0, 70.0)), &mut state, &mut arena);
    assert_eq!(state.selected().next(), Some(roots[2]));
    for _ in 0..3 {
        run(key_press(egui::Key::ArrowDown), &mut state, &mut arena);
    }
    assert_eq!(
        state.selected().next(),
        Some(roots[5]),
        "три ↓ подряд — три строки, фокус не потерян"
    );
}

#[test]
fn inline_edit_commits_on_enter() {
    let rig = Rig::new(Vec2::new(400.0, 200.0));
    let mut arena = arena(3);
    let cols = vec![ColumnDef::new("name").fixed(200.0)];
    let cfg = TreeConfig {
        selection: Selection::Single,
        text_editable: true,
        ..Default::default()
    };
    let theme = TableTheme::default();
    let mut state = TreeState::new();
    let mut last: Option<String> = None;
    let mut run = |ev: Vec<egui::Event>,
                   state: &mut TreeState,
                   arena: &mut TreeArena<Item>,
                   last: &mut Option<String>| {
        rig.frame(ev, |ui| {
            let e = virtual_tree(ui, Id::new("e"), arena, &cols, &cfg, &theme, state);
            if let Some((_, _, v)) = e.cell_edit_committed {
                *last = Some(v);
            }
        });
    };
    run(vec![], &mut state, &mut arena, &mut last);
    run(
        click_at(Pos2::new(100.0, 30.0)),
        &mut state,
        &mut arena,
        &mut last,
    );
    assert!(state.selected().next().is_some());
    run(key_press(egui::Key::F2), &mut state, &mut arena, &mut last);
    assert!(state.is_editing(), "F2 открывает редактор (фокус у дерева)");
    run(vec![], &mut state, &mut arena, &mut last);
    run(
        vec![egui::Event::Text("X".into())],
        &mut state,
        &mut arena,
        &mut last,
    );
    run(
        key_press(egui::Key::Enter),
        &mut state,
        &mut arena,
        &mut last,
    );
    assert!(!state.is_editing());
    let v = last.expect("Enter → cell_edit_committed");
    assert!(v.contains('X'), "{v:?}");
}
