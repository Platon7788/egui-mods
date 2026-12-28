//! Плотные колонки в дереве: общие с vtable шапка и границы ширины плюс
//! собственный отступ колонки-дерева (глубина, треугольник, линия сброса).
use egui::{Event, Id, Modifiers, Pos2};
use egui_test_rig::{FrameOutput, Rig, ev};
use egui_vtree::{
    Align, ColumnDef, TableTheme, TreeArena, TreeConfig, TreeNode, TreeState, virtual_tree,
};

struct Item(&'static str);
impl TreeNode for Item {
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        out.push_str(if col == 0 { self.0 } else { "payload" });
    }
}

/// Корень «root» (раскрыт) → ребёнок «child».
fn nested() -> TreeArena<Item> {
    let mut a = TreeArena::new();
    let root = a.add_root(Item("root"));
    a.add_child(root, Item("child")).unwrap();
    assert!(a.set_expanded(root, true));
    a
}

fn theme() -> TableTheme {
    TableTheme {
        font_ui: egui::FontId::proportional(12.0),
        font_mono: egui::FontId::monospace(12.0),
        ..Default::default()
    }
}

fn frame(
    rig: &Rig,
    arena: &mut TreeArena<Item>,
    cols: &[ColumnDef],
    state: &mut TreeState,
    input: Vec<Event>,
) -> FrameOutput {
    rig.frame(input, |ui| {
        let _ = virtual_tree(
            ui,
            Id::unique("tree-columns"),
            arena,
            cols,
            &TreeConfig::default(),
            &theme(),
            state,
        );
    })
}

/// Отступ: `padding_x` + глубина × 16 + треугольник 14 (тело колонки-дерева).
#[test]
fn compact_padding_moves_tree_column_by_depth_and_header_align_leaves_body_alone() {
    let rig = Rig::new([400.0, 180.0]).warmed_up();
    let mut arena = nested();
    let mut state = TreeState::new();
    for (pad, root_x) in [(None, 6.0 + 14.0), (Some(1.0), 1.0 + 14.0)] {
        let mut name = ColumnDef::new("Name")
            .fixed(160.0)
            .sortable(false)
            .header_align(Align::Center);
        if let Some(p) = pad {
            name = name.padding_x(p);
        }
        let cols = [name, ColumnDef::new("Data").fixed(100.0).padding_x(2.0)];
        let out = frame(&rig, &mut arena, &cols, &mut state, vec![]);
        let root = out.find_text("root").expect("root");
        let child = out.find_text("child").expect("child");
        assert!((root.pos.x - root_x).abs() < 0.1, "{pad:?}: {}", root.pos.x);
        assert!((child.pos.x - root.pos.x - 16.0).abs() < 0.1, "глубина 1");
        let header = out.find_text("Name").unwrap();
        assert!((header.pos.x + header.galley.rect.width() * 0.5 - 80.0).abs() < 0.1);
        let data = out
            .text_hits()
            .into_iter()
            .find(|t| t.text == "payload")
            .unwrap();
        assert!((data.pos.x - 162.0).abs() < 0.1, "padding второй колонки");
    }
}

#[test]
fn locked_tree_column_does_not_resize_and_neighbour_stops_at_maximum() {
    let rig = Rig::new([480.0, 180.0]).warmed_up();
    let mut arena = nested();
    let cols = [
        ColumnDef::new("Name").fixed(120.0).resizable(false),
        ColumnDef::new("Size").fixed(100.0).max(150.0),
        ColumnDef::new("Data").stretch(1.0).resizable(false),
    ];
    let mut state = TreeState::new();
    let mut step = |input: Vec<Event>, state: &mut TreeState| {
        frame(&rig, &mut arena, &cols, state, input);
        (
            state.column_width_override(0),
            state.column_width_override(1),
        )
    };
    step(vec![], &mut state);
    step(
        ev::press(Pos2::new(120.0, 10.0), Modifiers::NONE),
        &mut state,
    );
    step(
        vec![Event::PointerMoved(Pos2::new(160.0, 10.0))],
        &mut state,
    );
    let (name, _) = step(
        ev::release(Pos2::new(160.0, 10.0), Modifiers::NONE),
        &mut state,
    );
    assert_eq!(name, None, "resizable(false) — ширина не меняется");
    step(
        ev::press(Pos2::new(220.0, 10.0), Modifiers::NONE),
        &mut state,
    );
    step(
        vec![Event::PointerMoved(Pos2::new(340.0, 10.0))],
        &mut state,
    );
    let (_, size) = step(
        ev::release(Pos2::new(340.0, 10.0), Modifiers::NONE),
        &mut state,
    );
    assert_eq!(size, Some(150.0), "max ограничивает resize");
}

#[test]
fn columns_changed_fires_once_when_the_resize_ends() {
    let rig = Rig::new([480.0, 180.0]).warmed_up();
    let mut arena = nested();
    let cols = [
        ColumnDef::new("Name").fixed(160.0),
        ColumnDef::new("Data").stretch(1.0),
    ];
    let mut state = TreeState::new();
    let mut frame = |input: Vec<Event>| {
        let mut changed = false;
        rig.frame(input, |ui| {
            changed = virtual_tree(
                ui,
                Id::unique("tree-columns-changed"),
                &mut arena,
                &cols,
                &TreeConfig::default(),
                &theme(),
                &mut state,
            )
            .columns_changed;
        });
        changed
    };
    let at = |x| Pos2::new(x, 10.0);
    frame(vec![]);
    assert!(!frame(ev::press(at(160.0), Modifiers::NONE)));
    assert!(!frame(vec![Event::PointerMoved(at(200.0))]));
    assert!(frame(ev::release(at(200.0), Modifiers::NONE)));
    assert!(!frame(vec![]));
    assert_eq!(state.column_width_override(0), Some(200.0));
}
