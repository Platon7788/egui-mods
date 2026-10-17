//! Внутренние scope не меняют identity и фокус следующего host-редактора.
use egui::{Id, Rect, TextEdit, pos2, vec2};
use egui_test_rig::Rig;
use egui_vtree::{ColumnDef, TableTheme, TreeArena, TreeConfig, TreeNode, TreeState};

struct Row;
impl TreeNode for Row {
    fn cell(&self, _: usize, out: &mut String) {
        out.push_str("узел");
    }
}

#[test]
fn optional_internal_scopes_preserve_implicit_host_editor_identity_and_focus() {
    let rig = Rig::new([400.0, 320.0]).warmed_up();
    let mut arena = TreeArena::new();
    arena.add_root(Row);
    let mut state = TreeState::new();
    let mut draft = String::from("host");
    let mut expected = None;
    // Переход AccessKit проверяется отдельным кадром до реального ввода.
    for (editable, accessibility) in [
        (false, false),
        (true, false),
        (false, false),
        (false, true),
        (true, true),
        (false, false),
    ] {
        if accessibility {
            rig.ctx().enable_accesskit();
        } else {
            rig.ctx().disable_accesskit();
        }
        for typing in [false, true] {
            let input = if typing {
                vec![egui::Event::Text("🦀".into())]
            } else {
                vec![]
            };
            let before = draft.clone();
            rig.frame(input, |ui| {
                egui_vtree::virtual_tree(
                    ui,
                    Id::unique("host-scope-tree"),
                    &mut arena,
                    &[ColumnDef::new("name").fixed(200.0)],
                    &TreeConfig {
                        text_editable: editable,
                        ..Default::default()
                    },
                    &TableTheme::default(),
                    &mut state,
                );
                // Прямой parent Ui, без явного editor ID: child Ui в тесте
                // скрыл бы ошибку счётчика auto-ID вызывающей стороны.
                let response = ui.put(
                    Rect::from_min_size(pos2(20.0, 270.0), vec2(300.0, 26.0)),
                    TextEdit::singleline(&mut draft),
                );
                if let Some(id) = expected {
                    assert_eq!(
                        response.id, id,
                        "editable={editable}, AccessKit={accessibility}"
                    );
                    assert!(response.has_focus(), "host-редактор сохраняет фокус");
                } else {
                    expected = Some(response.id);
                    response.request_focus();
                }
            });
            if typing {
                assert_eq!(draft, format!("{before}🦀"));
            } else {
                assert_eq!(draft, before);
            }
        }
    }
}
