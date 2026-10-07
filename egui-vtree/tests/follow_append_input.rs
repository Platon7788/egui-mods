//! Дерево сохраняет тот же приоритет ручного scroll перед append-follow.
use egui::{Id, Key, Modifiers};
use egui_test_rig::{FrameOutput, Rig, ev};
use egui_vtree::{ColumnDef, TableTheme, TreeArena, TreeConfig, TreeNode, TreeState};
struct Row(usize);
impl TreeNode for Row {
    fn cell(&self, _: usize, out: &mut String) {
        use std::fmt::Write;
        out.clear();
        write!(out, "row{}", self.0).unwrap();
    }
}
fn frame(
    rig: &Rig,
    rows: &mut TreeArena<Row>,
    state: &mut TreeState,
    input: Vec<egui::Event>,
) -> FrameOutput {
    rig.frame(input, |ui| {
        egui_vtree::virtual_tree(
            ui,
            Id::new("follow-input"),
            rows,
            &[ColumnDef::new("name").fixed(200.)],
            &TreeConfig {
                auto_scroll_on_append: true,
                snap_scroll: false,
                ..Default::default()
            },
            &TableTheme::default(),
            state,
        );
    })
}
#[test]
fn same_frame_append_respects_wheel_scroll_to_and_home_and_idle_append_still_follows() {
    for action in 0..4 {
        let rig = Rig::new([400., 240.]).dt(1.).warmed_up();
        let mut rows = TreeArena::new();
        let first = rows.add_root(Row(0));
        let mut last = first;
        for i in 1..100 {
            last = rows.add_root(Row(i));
        }
        let mut state = TreeState::new();
        state.scroll_to(last);
        frame(&rig, &mut rows, &mut state, vec![]);
        frame(&rig, &mut rows, &mut state, vec![]);
        let before = state.debug_scroll_row();
        assert!(before > 80.);
        let rect = rig
            .ctx()
            .read_response(Id::new("follow-input"))
            .unwrap()
            .rect;
        rows.add_root(Row(100));
        let input = match action {
            0 => vec![],
            1 => vec![
                egui::Event::PointerMoved(rect.center()),
                ev::wheel(egui::vec2(0., 300.), Modifiers::NONE),
            ],
            2 => {
                state.scroll_to(first);
                vec![]
            }
            _ => {
                rig.ctx()
                    .memory_mut(|m| m.request_focus(Id::new("follow-input")));
                ev::key(Key::Home, Modifiers::NONE)
            }
        };
        let output = frame(&rig, &mut rows, &mut state, input);
        let after = state.debug_scroll_row();
        match action {
            0 => assert_eq!(after, before + 1.),
            1 => assert!(
                after < before,
                "wheel-up должен пережить одновременный append"
            ),
            _ => assert_eq!(after, 0.),
        }
        if action == 2 {
            assert!(output.has_text("row0"));
        }
        rows.add_root(Row(101));
        let next = frame(&rig, &mut rows, &mut state, vec![]);
        if action == 0 {
            assert_eq!(state.debug_scroll_row(), after + 1.);
        } else {
            assert!(state.debug_scroll_row() <= after);
        }
        if action >= 2 {
            assert!(next.has_text("row0"));
        }
    }
}
