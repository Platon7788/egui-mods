//! Реальные AccessKit строки дерева и доступные действия раскрытия.
use egui::{Id, accesskit};
use egui_test_rig::{FrameOutput, Rig};
use egui_vtree::{ColumnDef, TableTheme, TreeArena, TreeConfig, TreeNode, TreeState};

struct Row(&'static str);
impl TreeNode for Row {
    fn cell(&self, _: usize, out: &mut String) {
        out.clear();
        out.push_str(self.0);
    }
}
fn frame(rig: &Rig, arena: &mut TreeArena<Row>, state: &mut TreeState) -> FrameOutput {
    rig.frame(vec![], |ui| {
        egui_vtree::virtual_tree(
            ui,
            Id::unique("accessible-tree"),
            arena,
            &[ColumnDef::new("name").fixed(250.)],
            &TreeConfig::default(),
            &TableTheme::default(),
            state,
        );
    })
}
fn nodes(output: &FrameOutput) -> Vec<&accesskit::Node> {
    output
        .accesskit_update()
        .expect("AccessKit включён")
        .nodes
        .iter()
        .map(|(_, node)| node)
        .collect()
}

#[test]
fn parent_and_child_report_tree_levels_selection_expansion_and_button_action() {
    let rig = Rig::new([500., 240.]).with_accesskit().warmed_up();
    let mut arena = TreeArena::new();
    let parent = arena.add_root(Row("parent"));
    let child = arena.add_child(parent, Row("child")).unwrap();
    assert!(arena.set_expanded(parent, true));
    let mut state = TreeState::new();
    state.select(child);
    frame(&rig, &mut arena, &mut state);
    let output = frame(&rig, &mut arena, &mut state);
    let all = nodes(&output);
    let rows: Vec<_> = all
        .iter()
        .copied()
        .filter(|n| n.role() == accesskit::Role::Row)
        .collect();
    assert_eq!(rows.len(), 2);
    let parent_node = rows.iter().find(|n| n.label() == Some("parent")).unwrap();
    let child_node = rows.iter().find(|n| n.label() == Some("child")).unwrap();
    assert_eq!(parent_node.level(), Some(1));
    assert_eq!(parent_node.is_expanded(), Some(true));
    assert_eq!(parent_node.row_index(), Some(0));
    let tree = all
        .iter()
        .find(|n| n.role() == accesskit::Role::TreeGrid)
        .unwrap();
    assert_eq!(tree.row_count(), Some(2));
    assert_eq!(tree.column_count(), Some(1));
    assert_eq!(parent_node.position_in_set(), None);
    assert_eq!(parent_node.size_of_set(), None);
    assert_eq!(child_node.level(), Some(2));
    assert_eq!(child_node.is_expanded(), None);
    assert_eq!(child_node.is_selected(), Some(true));
    assert_eq!(child_node.row_index(), Some(1));
    assert!(child_node.supports_action(accesskit::Action::Click));
    let collapse = all
        .iter()
        .find(|n| n.role() == accesskit::Role::DisclosureTriangle && n.label() == Some("Collapse"))
        .expect("треугольник имеет доступное имя");
    assert!(collapse.supports_action(accesskit::Action::Click));

    assert!(arena.set_expanded(parent, false));
    let output = frame(&rig, &mut arena, &mut state);
    let all = nodes(&output);
    let rows: Vec<_> = all
        .iter()
        .copied()
        .filter(|n| n.role() == accesskit::Role::Row)
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].label(), Some("parent"));
    assert_eq!(rows[0].is_expanded(), Some(false));
    assert_eq!(rows[0].size_of_set(), None);
    assert_eq!(
        all.iter()
            .find(|n| n.role() == accesskit::Role::TreeGrid)
            .unwrap()
            .row_count(),
        Some(1)
    );
    let expand = all
        .iter()
        .find(|n| n.role() == accesskit::Role::DisclosureTriangle && n.label() == Some("Expand"))
        .expect("доступное действие изменилось после collapse");
    assert!(expand.supports_action(accesskit::Action::Click));
    assert!(
        state.is_selected(child),
        "скрытый selection сохраняется отдельно от доступного viewport"
    );
}
