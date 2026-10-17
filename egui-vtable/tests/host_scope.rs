//! Внутренние scope не меняют identity и фокус следующего host-редактора.
use egui::{Id, Rect, TextEdit, pos2, vec2};
use egui_test_rig::Rig;
use egui_vtable::{ColumnDef, TableConfig, TableRow, TableState, TableTheme};

struct Row;
impl TableRow for Row {
    fn cell(&self, _: usize, out: &mut String) {
        out.push_str("строка");
    }
    fn compare(&self, _: &Self, _: usize) -> std::cmp::Ordering {
        std::cmp::Ordering::Equal
    }
    fn matches(&self, needle: &str) -> bool {
        "строка".contains(needle)
    }
}

#[test]
fn optional_internal_scopes_preserve_implicit_host_editor_identity_and_focus() {
    let rig = Rig::new([400.0, 320.0]).warmed_up();
    let mut state = TableState::new();
    let mut draft = String::from("host");
    let mut expected = None;
    // AccessKit действует на следующий pass; отдельный кадр без ввода
    // проверяет сам переход, затем реальный Text проверяет ownership фокуса.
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
                egui_vtable::virtual_table(
                    ui,
                    Id::unique("host-scope-table"),
                    &[Row],
                    0,
                    &[ColumnDef::new("name").fixed(200.0)],
                    &TableConfig {
                        text_editable: editable,
                        ..Default::default()
                    },
                    &TableTheme::default(),
                    &mut state,
                );
                // Не child Ui и не explicit TextEdit.id: проверяется именно
                // auto-ID исходного родителя после внутренних scope виджета.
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
