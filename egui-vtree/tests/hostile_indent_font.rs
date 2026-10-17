//! Защитные числовые границы относятся и к маркеру обрезанного отступа.
use egui_test_rig::Rig;
use egui_vtree::{ColumnDef, TableTheme, TreeArena, TreeConfig, TreeNode, TreeState};

struct Node;
impl TreeNode for Node {
    fn cell(&self, _: usize, out: &mut String) {
        out.clear();
        out.push('x');
    }
}

#[test]
fn deep_indent_marker_normalizes_hostile_font_without_changing_depth() {
    for (size, expected) in [
        (f32::NAN, 13.),
        (f32::INFINITY, 13.),
        (-1., 1.),
        (1e8, 512.),
    ] {
        let rig = Rig::new([240., 180.]).warmed_up();
        let mut arena = TreeArena::new();
        let mut parent = arena.add_root(Node);
        let mut nodes = vec![parent];
        for _ in 0..4 {
            assert!(arena.set_expanded(parent, true));
            parent = arena.add_child(parent, Node).unwrap();
            nodes.push(parent);
        }
        let mut state = TreeState::new();
        let mut theme = TableTheme::default();
        theme.font_ui.size = size;
        let output = rig.frame(vec![], |ui| {
            egui_vtree::virtual_tree(
                ui,
                egui::Id::unique("hostile-indent"),
                &mut arena,
                &[ColumnDef::new("name").fixed(50.)],
                &TreeConfig {
                    header: false,
                    ..Default::default()
                },
                &theme,
                &mut state,
            );
        });
        let mut markers = 0;
        for shape in &output.shapes {
            assert!(shape.clip_rect.is_finite());
            if let egui::Shape::Text(text) = &shape.shape
                && text.galley.job.text == "…"
            {
                markers += 1;
                assert!(text.pos.is_finite() && text.galley.rect.is_finite());
                for section in &text.galley.job.sections {
                    assert_eq!(section.format.font_id.size, expected);
                }
            }
        }
        assert!(markers > 0, "узкая колонка действительно обрезала отступ");
        assert_eq!(state.view().collect::<Vec<_>>(), nodes);
        for pair in nodes.windows(2) {
            assert_eq!(arena.get(pair[1]).unwrap().parent(), Some(pair[0]));
        }
    }
}
