//! Регрессии редактора через общий egui-test-rig.

use code_editor::{
    CodeEditor, Language, LineMarker, LineState, MarkerKind, SyntaxDefinition,
    token::{Token, TokenKind},
};
use egui::{Event, Key, Modifiers};
use egui_test_rig::{ModifierSync, Rig, ev};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

const COMMAND: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

#[test]
fn crlf_lexical_views_keep_exact_document_bytes_and_clean_state() {
    for (language, source) in [
        (
            Language::Yaml,
            "key: |\r\n\r\n  Привет\r\n\r\n  世界\r\nnext: 2\r\n",
        ),
        (
            Language::Markdown,
            "```rust\r\nfn main() {}\r\n```\r\n---\r\nplain\r\n",
        ),
        (Language::Ini, "path=first\\\r\n second\r\nenabled=true\r\n"),
    ] {
        let rig = rig();
        let mut editor = CodeEditor::new(source);
        editor.config.language = language;
        editor.config.read_only = true;
        for _ in 0..3 {
            rig.frame(vec![], |ui| {
                let output = editor.show(ui, "editor");
                assert!(!output.changed);
                assert_eq!(output.invalid_tokens, 0);
            });
        }
        assert_eq!(editor.text(), source);
        assert!(!editor.is_modified());
    }
}

#[test]
fn uppercase_modes_keep_paste_ime_loaded_bytes_and_undo_exact() {
    use code_editor::UppercaseMode;
    let rig = rig();
    let mut editor = CodeEditor::new("lower ");
    editor.config.uppercase = UppercaseMode::All;
    editor.goto(0, 6);
    focus(&rig, &mut editor);
    rig.frame(ev::text("ßяa"), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "lower SSЯA");
    assert_eq!(editor.cursor(), (0, 10));
    rig.frame_dt(2.0, vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(vec![Event::Paste(" abc".into())], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "lower SSЯA abc");
    rig.frame(ev::key(Key::Z, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "lower SSЯA");
    rig.frame(ev::key(Key::Z, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "lower ");
    editor.config.uppercase = UppercaseMode::HexOnly;
    editor.config.language = Language::Rust;
    rig.frame(ev::text("abz"), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "lower abz");
    editor.config.language = Language::Hex;
    rig.frame(ev::text("abfxyzé"), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "lower abzABFxyzé");
    rig.frame(
        vec![Event::Text("ab".into()), Event::Paste("cd".into())],
        |ui| {
            editor.show(ui, "editor");
        },
    );
    assert!(editor.text().ends_with("abcd"));
    rig.frame(
        vec![Event::Ime(egui::ImeEvent::Commit("ef".into()))],
        |ui| {
            editor.show(ui, "editor");
        },
    );
    assert!(editor.text().ends_with("ef"));
}

#[test]
fn explicit_uppercase_selection_is_one_undo_and_read_only_is_enforced() {
    let rig = rig();
    let mut editor = CodeEditor::new("ab ßé");
    focus(&rig, &mut editor);
    rig.frame(ev::key(Key::A, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.uppercase_selection(false), Ok(true));
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "AB SSÉ");
    assert_eq!(editor.selected_text(), "AB SSÉ");
    rig.frame(ev::key(Key::Z, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "ab ßé");
    rig.frame(ev::key(Key::A, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.uppercase_selection(true), Ok(true));
    assert_eq!(editor.text(), "AB ßé");
    editor.config.read_only = true;
    assert_eq!(
        editor.uppercase_selection(false),
        Err(code_editor::EditError::ReadOnly)
    );
}

#[test]
fn document_reset_and_programmatic_edit_clear_stale_composition_state() {
    let rig = rig();
    let mut editor = CodeEditor::new("");
    editor.config.uppercase = code_editor::UppercaseMode::All;
    focus(&rig, &mut editor);
    let preedit = || {
        vec![Event::Ime(egui::ImeEvent::Preedit {
            text: "abc".into(),
            active_range_chars: Some(0..3),
        })]
    };
    rig.frame(preedit(), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "abc");
    editor.set_text("fresh");
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(ev::text("d"), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "Dfresh");
    editor.set_text("");
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(preedit(), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.edit(0..3, "loaded"), Ok(true));
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(ev::text("e"), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "loadedE");
}

#[test]
fn hidden_editor_does_not_retain_a_stale_ime_input_policy() {
    let rig = rig();
    let mut editor = CodeEditor::new("");
    editor.config.uppercase = code_editor::UppercaseMode::All;
    let id = focus(&rig, &mut editor);
    rig.frame(
        vec![Event::Ime(egui::ImeEvent::Preedit {
            text: "abc".into(),
            active_range_chars: Some(0..3),
        })],
        |ui| {
            editor.show(ui, "editor");
        },
    );
    rig.frame(vec![], |_| {});
    rig.ctx().memory_mut(|m| m.request_focus(id));
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(ev::text("d"), |ui| {
        editor.show(ui, "editor");
    });
    assert!(editor.text().ends_with('D'));
}

#[test]
fn normal_input_ends_composition_without_waiting_for_commit() {
    let rig = rig();
    let mut editor = CodeEditor::new("");
    editor.config.uppercase = code_editor::UppercaseMode::All;
    focus(&rig, &mut editor);
    rig.frame(
        vec![Event::Ime(egui::ImeEvent::Preedit {
            text: "abc".into(),
            active_range_chars: Some(0..3),
        })],
        |ui| {
            editor.show(ui, "editor");
        },
    );
    rig.frame(ev::text("d"), |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(ev::text("e"), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "dE");
}

#[test]
fn accesskit_replace_selected_text_ends_composition() {
    let rig = rig();
    let mut editor = CodeEditor::new("");
    editor.config.uppercase = code_editor::UppercaseMode::All;
    let id = focus(&rig, &mut editor);
    rig.frame(
        vec![Event::Ime(egui::ImeEvent::Preedit {
            text: "abc".into(),
            active_range_chars: Some(0..3),
        })],
        |ui| {
            editor.show(ui, "editor");
        },
    );
    rig.frame(
        vec![Event::AccessKitActionRequest(
            egui::accesskit::ActionRequest {
                action: egui::accesskit::Action::ReplaceSelectedText,
                target_node: id.accesskit_id(),
                target_tree: egui::accesskit::TreeId::ROOT,
                data: Some(egui::accesskit::ActionData::Value("d".into())),
            },
        )],
        |ui| {
            editor.show(ui, "editor");
        },
    );
    rig.frame(ev::text("e"), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "dE");
}

#[test]
fn programmatic_edits_after_undo_discard_the_old_redo_branch() {
    let rig = rig();
    let mut editor = CodeEditor::new("A");
    editor.goto(0, 1);
    focus(&rig, &mut editor);
    rig.frame(ev::text("B"), |ui| {
        editor.show(ui, "editor");
    });
    rig.frame_dt(2.0, vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(ev::key(Key::Z, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "A");
    assert_eq!(editor.edit(1..1, "C"), Ok(true));
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(ev::key(Key::Y, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "AC");
    rig.frame(ev::key(Key::Z, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "A");
    rig.frame(ev::key(Key::Y, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "AC");
}

#[test]
fn hex_spacing_middle_edits_selection_delete_and_exact_undo() {
    let rig = rig();
    let mut editor = CodeEditor::new("");
    editor.config.language = Language::Hex;
    editor.config.uppercase = code_editor::UppercaseMode::HexOnly;
    editor.config.hex_auto_space = true;
    focus(&rig, &mut editor);
    for input in ["a", "b", "c", "d"] {
        rig.frame(ev::text(input), |ui| {
            editor.show(ui, "editor");
        });
    }
    assert_eq!(editor.text(), "AB CD ");
    rig.frame_dt(2.0, vec![], |ui| {
        editor.show(ui, "editor");
    });
    editor.goto(0, 1);
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(ev::text("f"), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "AF B CD ");
    assert_eq!(editor.cursor(), (0, 3));
    rig.frame_dt(2.0, vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(ev::key(Key::Z, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "AB CD ");
    rig.frame(ev::key(Key::Y, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "AF B CD ");
    editor.set_text("AB CD");
    editor.goto(0, 2);
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(ev::key(Key::Backspace, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "A CD");
    rig.frame(ev::text("f"), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "AF CD");
    assert_eq!(editor.cursor(), (0, 3));
    // Удаление separator — буквальное; последующий hex-ввод форматирует run.
    rig.frame(ev::key(Key::Backspace, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "AFCD");
    rig.frame(ev::key(Key::A, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(ev::text("01234"), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "01 23 4");
    rig.frame_dt(2.0, vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(vec![Event::Paste("deadbeef".into())], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "01 23 4deadbeef");
    rig.frame(ev::key(Key::Z, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "01 23 4");
}

fn rig() -> Rig {
    Rig::new([700.0, 450.0])
        .warmed_up()
        .sync_modifiers(ModifierSync::FromKeysAndPointer)
}

fn focus(rig: &Rig, editor: &mut CodeEditor) -> egui::Id {
    let mut id = None;
    rig.frame(vec![], |ui| {
        id = Some(editor.show(ui, "editor").response.id);
    });
    let id = id.unwrap();
    rig.ctx().memory_mut(|m| m.request_focus(id));
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    id
}

#[test]
fn bytes_crlf_and_final_empty_line_survive_viewing() {
    let text = "Привет\r\n世界\r\n";
    let mut editor = CodeEditor::new(text);
    let rig = rig();
    for _ in 0..3 {
        rig.frame(vec![], |ui| {
            let output = editor.show(ui, "editor");
            let lines: Vec<_> = output
                .visible_rows
                .iter()
                .filter(|r| !r.continuation)
                .map(|r| r.line)
                .collect();
            assert_eq!(lines, vec![0, 1, 2]);
            assert!(!output.changed);
        });
    }
    assert_eq!(editor.text(), text);
    assert_eq!(editor.line_count(), 3);
    assert!(!editor.is_modified());
}

#[test]
fn unicode_typing_paste_and_undo_redo() {
    let mut editor = CodeEditor::new("");
    let rig = rig();
    focus(&rig, &mut editor);
    rig.frame(ev::text("Привет"), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "Привет");
    assert!(editor.is_modified());
    // Зафиксировать паузу между операциями штатного undo.
    rig.frame_dt(2.0, vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(vec![Event::Paste("\n世界".into())], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "Привет\n世界");
    rig.frame(ev::key(Key::Z, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "Привет");
    rig.frame(
        ev::key(
            Key::Z,
            Modifiers {
                shift: true,
                ..COMMAND
            },
        ),
        |ui| {
            editor.show(ui, "editor");
        },
    );
    assert_eq!(editor.text(), "Привет\n世界");
}

#[test]
fn read_only_retains_selection_and_copy_but_refuses_all_edits() {
    let mut editor = CodeEditor::new("read-only ✓");
    editor.config.read_only = true;
    let rig = rig();
    focus(&rig, &mut editor);
    rig.frame(ev::key(Key::A, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.selected_text(), "read-only ✓");
    let output = rig.frame(vec![Event::Copy], |ui| {
        editor.show(ui, "editor");
    });
    assert!(
        output
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c,egui::OutputCommand::CopyText(s) if s == "read-only ✓"))
    );
    rig.frame(
        vec![
            Event::Text("bad".into()),
            Event::Paste("bad".into()),
            Event::Cut,
        ],
        |ui| {
            editor.show(ui, "editor");
        },
    );
    editor.search.query = "read".into();
    editor.search.replacement = "bad".into();
    assert_eq!(editor.replace_all(), 0);
    assert!(!editor.replace_current());
    assert_eq!(editor.text(), "read-only ✓");
}

#[test]
fn replace_all_is_one_undo_operation_and_restores_saved_state() {
    let mut editor = CodeEditor::new("тест TEST test");
    let rig = rig();
    focus(&rig, &mut editor);
    editor.search.query = "test".into();
    editor.search.replacement = "✓".into();
    editor.search.max_matches = 1;
    assert_eq!(editor.replace_all(), 2);
    rig.frame(vec![], |ui| {
        assert!(editor.show(ui, "editor").changed);
    });
    assert_eq!(editor.text(), "тест ✓ ✓");
    rig.frame(ev::key(Key::Z, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "тест TEST test");
    assert!(!editor.is_modified());
    rig.frame(
        ev::key(
            Key::Z,
            Modifiers {
                shift: true,
                ..COMMAND
            },
        ),
        |ui| {
            editor.show(ui, "editor");
        },
    );
    assert_eq!(editor.text(), "тест ✓ ✓");
}

#[test]
fn replacing_document_clears_stale_undo_cursor_and_markers() {
    let mut editor = CodeEditor::new("old");
    let rig = rig();
    focus(&rig, &mut editor);
    rig.frame(ev::text("x"), |ui| {
        editor.show(ui, "editor");
    });
    editor.set_markers(vec![LineMarker {
        line: 0,
        kind: MarkerKind::Error,
        message: "old error".into(),
    }]);
    editor.set_text("new");
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(ev::key(Key::Z, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "new");
    assert_eq!(editor.cursor(), (0, 0));
    assert!(editor.markers().is_empty());
}

#[test]
fn wrapping_numbers_logical_lines_and_goto_clamps_unicode_column() {
    let mut editor = CodeEditor::new(format!("{}\nПривет\n", "long ".repeat(60)));
    editor.config.word_wrap = true;
    let rig = Rig::new([240.0, 450.0]).warmed_up();
    rig.frame(vec![], |ui| {
        let output = editor.show(ui, "editor");
        assert!(
            output
                .visible_rows
                .iter()
                .any(|r| r.line == 0 && r.continuation)
        );
        assert!(
            output
                .visible_rows
                .iter()
                .any(|r| r.line == 1 && !r.continuation)
        );
    });
    editor.goto(1, usize::MAX);
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.cursor(), (1, 6));
    editor.goto(usize::MAX, usize::MAX);
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.cursor(), (2, 0));
}

struct CountingSyntax(Arc<AtomicUsize>);
impl SyntaxDefinition for CountingSyntax {
    fn name(&self) -> &str {
        "Counting"
    }
    fn tokenize_line(&self, line: &str, state: LineState) -> (Vec<Token>, LineState) {
        self.0.fetch_add(1, Ordering::Relaxed);
        (
            vec![Token {
                start: 0,
                len: line.len(),
                kind: TokenKind::Identifier,
            }],
            state,
        )
    }
}

#[test]
fn idle_frames_do_not_tokenize_again_and_custom_identity_is_reflexive() {
    let count = Arc::new(AtomicUsize::new(0));
    let mut editor = CodeEditor::new("hello\nworld");
    let language = Language::Custom(Arc::new(CountingSyntax(count.clone())));
    assert_eq!(language, language.clone());
    editor.config.language = language;
    let rig = rig();
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    let before = count.load(Ordering::Relaxed);
    for _ in 0..30 {
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
    }
    assert_eq!(count.load(Ordering::Relaxed), before);
    assert_eq!(editor.highlight_builds(), 1);
    editor.invalidate_highlighting();
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(count.load(Ordering::Relaxed), before * 2);
}

#[test]
fn inserted_and_deleted_line_preserves_unmodified_suffix_tokens() {
    let count = Arc::new(AtomicUsize::new(0));
    let mut editor = CodeEditor::new("a\nb\nc");
    editor.config.language = Language::Custom(Arc::new(CountingSyntax(count.clone())));
    let rig = rig();
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(count.load(Ordering::Relaxed), 3);
    editor.edit(0..0, "new\n").unwrap();
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(count.load(Ordering::Relaxed), 4);
    editor.edit(0..4, "").unwrap();
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(count.load(Ordering::Relaxed), 4);
    assert_eq!(editor.text(), "a\nb\nc");
}

struct BadSyntax;
impl SyntaxDefinition for BadSyntax {
    fn name(&self) -> &str {
        "Invalid ranges"
    }
    fn tokenize_line(&self, _: &str, state: LineState) -> (Vec<Token>, LineState) {
        (
            vec![
                Token {
                    start: 1,
                    len: 1,
                    kind: TokenKind::Keyword,
                },
                Token {
                    start: usize::MAX,
                    len: 1,
                    kind: TokenKind::Keyword,
                },
            ],
            state,
        )
    }
}

#[test]
fn invalid_custom_tokens_are_reported_and_do_not_change_text() {
    let mut editor = CodeEditor::new("✓");
    editor.config.language = Language::Custom(Arc::new(BadSyntax));
    let rig = rig();
    rig.frame(vec![], |ui| {
        assert_eq!(editor.show(ui, "editor").invalid_tokens, 2);
    });
    assert_eq!(editor.text(), "✓");
}

#[test]
fn shortcuts_are_scoped_to_focused_document() {
    let mut a = CodeEditor::new("A");
    let mut b = CodeEditor::new("B");
    a.config.height = 100.0;
    b.config.height = 100.0;
    let rig = rig();
    let mut a_id = None;
    rig.frame(vec![], |ui| {
        a_id = Some(a.show(ui, "a").response.id);
        b.show(ui, "b");
    });
    rig.ctx().memory_mut(|m| m.request_focus(a_id.unwrap()));
    rig.frame(ev::key(Key::F, COMMAND), |ui| {
        a.show(ui, "a");
        b.show(ui, "b");
    });
    assert!(a.search.open);
    assert!(!b.search.open);
}

#[test]
fn hostile_numeric_config_is_sanitized() {
    let mut editor = CodeEditor::new("x");
    editor.config.font_size = f32::NAN;
    editor.config.height = f32::INFINITY;
    let rig = rig();
    rig.frame(vec![], |ui| {
        let output = editor.show(ui, "editor");
        assert!(output.text_rect.is_finite());
        assert!(output.gutter_rect.is_finite());
    });
}

#[test]
fn long_document_gutter_only_reports_visible_rows_and_external_goto_works() {
    let mut editor = CodeEditor::new(
        (0..10_000)
            .map(|i| format!("let value_{i} = {i};\n"))
            .collect::<String>(),
    );
    let rig = rig();
    rig.frame(vec![], |ui| {
        assert!(editor.show(ui, "editor").visible_rows.len() < 40);
    });
    editor.goto(9500, 0);
    for _ in 0..3 {
        rig.frame_dt(0.3, vec![], |ui| {
            editor.show(ui, "editor");
        });
    }
    rig.frame(vec![], |ui| {
        let output = editor.show(ui, "editor");
        assert!(output.visible_rows.iter().any(|r| r.line == 9500));
        assert!(output.visible_rows.len() < 40);
    });
}

#[test]
fn opt_in_indentation_tab_and_unindent_share_native_undo() {
    let mut editor = CodeEditor::new("fn main() {");
    editor.config.auto_indent = true;
    editor.config.insert_spaces = true;
    editor.config.tab_size = 2;
    let rig = rig();
    focus(&rig, &mut editor);
    editor.goto(0, usize::MAX);
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(ev::key(Key::Enter, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "fn main() {\n  ");
    rig.frame(ev::key(Key::Tab, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "fn main() {\n    ");
    rig.frame(ev::key(Key::Tab, Modifiers::SHIFT), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "fn main() {\n  ");
}

#[test]
fn auto_indent_does_not_rewrite_paste_or_undo_snapshots() {
    let mut editor = CodeEditor::new("  line");
    editor.config.auto_indent = true;
    editor.config.insert_spaces = true;
    let rig = rig();
    focus(&rig, &mut editor);
    editor.goto(0, usize::MAX);
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(vec![Event::Paste("\n".into())], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "  line\n");
    rig.frame(ev::key(Key::Z, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "  line");
}

#[test]
fn external_edit_checks_utf8_and_batches_undo() {
    use code_editor::EditError;
    let mut editor = CodeEditor::new("✓xy");
    assert_eq!(editor.edit(1..2, "bad"), Err(EditError::InvalidRange));
    assert_eq!(editor.edit(9..10, "bad"), Err(EditError::InvalidRange));
    let rig = rig();
    focus(&rig, &mut editor);
    assert_eq!(editor.edit(3..4, "a"), Ok(true));
    assert_eq!(editor.edit(4..5, "b"), Ok(true));
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(ev::key(Key::Z, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "✓xy");
    editor.config.read_only = true;
    assert_eq!(editor.edit(0..3, "z"), Err(EditError::ReadOnly));
}

#[test]
fn unfocused_idle_does_not_request_continuous_repaint() {
    let mut editor = CodeEditor::new("hello");
    // ModifierSync добавляет событие каждый кадр, что само будит egui.
    let rig = Rig::new([700.0, 450.0]).warmed_up();
    for _ in 0..30 {
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
    }
    let output = rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert!(
        output.repaint_delay() > std::time::Duration::from_secs(1),
        "delay={:?}, focus={:?}, causes={:?}",
        output.repaint_delay(),
        rig.ctx().memory(|m| m.focused()),
        rig.ctx().repaint_causes()
    );
}

#[test]
fn breakpoint_click_is_opt_in_and_returns_host_event() {
    let mut editor = CodeEditor::new("one\ntwo");
    let rig = rig();
    let mut point = None;
    rig.frame(vec![], |ui| {
        point = Some(editor.show(ui, "editor").visible_rows[1].rect.center());
    });
    rig.frame(ev::click(point.unwrap(), Modifiers::NONE), |ui| {
        assert_eq!(editor.show(ui, "editor").breakpoint_clicked, None);
    });
    editor.config.breakpoint_clicks = true;
    rig.frame(vec![], |ui| {
        point = Some(editor.show(ui, "editor").visible_rows[1].rect.center());
    });
    rig.frame(ev::click(point.unwrap(), Modifiers::NONE), |ui| {
        assert_eq!(editor.show(ui, "editor").breakpoint_clicked, Some(1));
    });
    assert_eq!(editor.text(), "one\ntwo");
}

#[test]
fn click_into_focused_editor_completes_frame_and_keeps_focus() {
    // Регрессия: `Response::clicked` внутри `ui.input` повторно захватывал
    // блокировку контекста, и кадр с кликом по полю в фокусе зависал.
    let mut editor = CodeEditor::new("de ad be ef");
    editor.config.language = Language::Hex;
    let rig = rig();
    let id = focus(&rig, &mut editor);
    let mut point = None;
    rig.frame(vec![], |ui| {
        point = Some(editor.show(ui, "editor").response.rect.center());
    });
    let mut clicked = false;
    rig.frame(ev::click(point.unwrap(), Modifiers::NONE), |ui| {
        clicked = editor.show(ui, "editor").response.clicked();
    });
    assert!(clicked);
    assert!(rig.ctx().memory(|m| m.has_focus(id)));
    assert_eq!(editor.text(), "de ad be ef");
}

#[test]
fn enter_in_find_field_selects_source_match_and_escape_returns_focus() {
    let mut editor = CodeEditor::new("one two one");
    let rig = rig();
    let id = focus(&rig, &mut editor);
    editor.search.query = "one".into();
    rig.frame(ev::key(Key::F, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(ev::key(Key::Enter, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.selected_text(), "one");
    rig.frame(ev::key(Key::Escape, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    assert!(!editor.search.open);
    assert!(rig.ctx().memory(|m| m.has_focus(id)));
}

/// Тексты всех `Shape::Text` кадра.
fn painted_texts(out: &egui_test_rig::FrameOutput) -> Vec<String> {
    out.flat()
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

#[test]
fn hint_text_is_painted_only_for_empty_document() {
    let rig = rig();
    let mut editor = CodeEditor::new("");
    editor.config.hint_text = Some("Payload hex без opcode".into());
    let out = rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert!(
        painted_texts(&out)
            .iter()
            .any(|t| t == "Payload hex без opcode")
    );
    editor.set_text("de ad");
    let out = rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert!(!painted_texts(&out).iter().any(|t| t.contains("Payload")));
    // По умолчанию подсказки нет.
    let mut plain = CodeEditor::new("");
    let out = rig.frame(vec![], |ui| {
        plain.show(ui, "plain");
    });
    assert!(painted_texts(&out).iter().all(|t| !t.contains("Payload")));
}

#[test]
fn max_len_refuses_whole_edit_without_painting_or_undo_entry() {
    let rig = rig();
    let mut editor = CodeEditor::new("abcdef");
    editor.config.max_len = Some(8);
    editor.goto(0, 6);
    focus(&rig, &mut editor);
    // В пределе — принимается.
    rig.frame(ev::text("gh"), |ui| {
        let out = editor.show(ui, "editor");
        assert!(out.changed && !out.edit_refused);
    });
    assert_eq!(editor.text(), "abcdefgh");
    rig.frame_dt(2.0, vec![], |ui| {
        editor.show(ui, "editor");
    });
    // Сверх предела — отказ целиком: ни текста, ни кадра с ним, ни changed.
    let mut refused = false;
    let out = rig.frame(ev::text("i"), |ui| {
        let out = editor.show(ui, "editor");
        refused = out.edit_refused;
        assert!(!out.changed && !out.response.changed());
    });
    assert!(refused);
    assert_eq!(editor.text(), "abcdefgh");
    assert!(painted_texts(&out).iter().all(|t| !t.contains("abcdefghi")));
    // Следующий кадр — без отказа.
    rig.frame(vec![], |ui| {
        assert!(!editor.show(ui, "editor").edit_refused);
    });
    // Вставка поверх выделения, которая перерастает предел: выделенное не
    // удаляется частично, выделение остаётся.
    rig.frame(ev::key(Key::A, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.selected_text(), "abcdefgh");
    rig.frame(vec![Event::Paste("0123456789".into())], |ui| {
        assert!(editor.show(ui, "editor").edit_refused);
    });
    assert_eq!(editor.text(), "abcdefgh");
    // Выделение живёт в состоянии TextEdit: проверяем и кадр спустя.
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.selected_text(), "abcdefgh");
    // Вставка в пределе поверх выделения — принимается.
    rig.frame(vec![Event::Paste("01234567".into())], |ui| {
        assert!(!editor.show(ui, "editor").edit_refused);
    });
    assert_eq!(editor.text(), "01234567");
    // История undo не проходит через отказ: шаг назад — к тексту до вставки.
    rig.frame_dt(2.0, ev::key(Key::Z, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "abcdefgh");
}

#[test]
fn max_len_counts_utf8_bytes_and_allows_shrinking_oversized_document() {
    let rig = rig();
    // 6 байт при пределе 4: документ хоста больше предела.
    let mut editor = CodeEditor::new("ééé");
    editor.config.max_len = Some(4);
    editor.goto(0, 3);
    focus(&rig, &mut editor);
    rig.frame(ev::text("a"), |ui| {
        assert!(editor.show(ui, "editor").edit_refused);
    });
    assert_eq!(editor.text(), "ééé");
    rig.frame(ev::key(Key::Backspace, Modifiers::NONE), |ui| {
        assert!(!editor.show(ui, "editor").edit_refused);
    });
    assert_eq!(editor.text(), "éé");
    // 4 байта ровно — в пределе; ещё один — нет.
    rig.frame(ev::text("x"), |ui| {
        assert!(editor.show(ui, "editor").edit_refused);
    });
    rig.frame(ev::key(Key::Backspace, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(ev::text("x"), |ui| {
        assert!(!editor.show(ui, "editor").edit_refused);
    });
    assert_eq!(editor.text(), "éx");
}

#[test]
fn max_len_refuses_programmatic_edits_and_replace_all() {
    use code_editor::EditError;
    let rig = rig();
    let mut editor = CodeEditor::new("a a a");
    editor.config.max_len = Some(6);
    assert_eq!(editor.edit(0..1, "bbb"), Err(EditError::TooLong));
    assert_eq!(editor.edit(0..1, "bb"), Ok(true));
    assert_eq!(editor.text(), "bb a a");
    editor.search.query = "a".into();
    editor.search.replacement = "cc".into();
    assert_eq!(editor.replace_all(), 0);
    assert_eq!(editor.text(), "bb a a");
    rig.frame(vec![], |ui| {
        assert!(editor.show(ui, "editor").edit_refused);
    });
    rig.frame(vec![], |ui| {
        assert!(!editor.show(ui, "editor").edit_refused);
    });
}

#[test]
fn reserved_marker_gutter_keeps_text_in_place_when_marker_appears() {
    let rig = rig();
    let mut editor = CodeEditor::new("one\ntwo");
    editor.config.line_numbers = false;
    let text_left = |editor: &mut CodeEditor| {
        let mut left = 0.0;
        rig.frame(vec![], |ui| {
            left = editor.show(ui, "editor").text_rect.left();
        });
        left
    };
    // По умолчанию гаттер появляется вместе с маркером (прежнее поведение).
    let bare = text_left(&mut editor);
    editor.set_markers(vec![LineMarker {
        line: 1,
        kind: MarkerKind::Error,
        message: "x".into(),
    }]);
    assert!(text_left(&mut editor) > bare);
    // С резервом место под маркеры есть всегда: текст не прыгает.
    editor.config.reserve_marker_gutter = true;
    editor.set_markers(Vec::new());
    let reserved = text_left(&mut editor);
    assert!(reserved > bare);
    editor.set_markers(vec![LineMarker {
        line: 0,
        kind: MarkerKind::Warning,
        message: "y".into(),
    }]);
    assert_eq!(text_left(&mut editor), reserved);
}

#[test]
fn max_len_refusal_keeps_redo_history() {
    let rig = rig();
    let mut editor = CodeEditor::new("abcdef");
    editor.config.max_len = Some(8);
    editor.goto(0, 6);
    focus(&rig, &mut editor);
    rig.frame(ev::text("gh"), |ui| {
        editor.show(ui, "editor");
    });
    rig.frame_dt(2.0, ev::key(Key::Z, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "abcdef");
    // Отказ не трогает историю: redo по-прежнему возвращает «gh». (Смену
    // выделения egui сам считает новым состоянием и сбрасывает redo — это
    // штатное поведение TextEdit, не отказа.)
    rig.frame_dt(2.0, ev::text("xyz"), |ui| {
        assert!(editor.show(ui, "editor").edit_refused);
    });
    rig.frame_dt(2.0, ev::key(Key::Y, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "abcdefgh");
}

#[test]
fn max_len_refused_ime_commit_drops_the_preedit() {
    let rig = rig();
    let mut editor = CodeEditor::new("abcdef");
    editor.config.max_len = Some(8);
    editor.goto(0, 6);
    focus(&rig, &mut editor);
    // Латинский preedit помещается…
    rig.frame(
        vec![Event::Ime(egui::ImeEvent::Preedit {
            text: "ni".into(),
            active_range_chars: Some(0..2),
        })],
        |ui| {
            editor.show(ui, "editor");
        },
    );
    assert_eq!(editor.text(), "abcdefni");
    // …а commit — нет: композиция закончена, preedit в документе не остаётся.
    rig.frame(
        vec![Event::Ime(egui::ImeEvent::Commit("你好".into()))],
        |ui| {
            let out = editor.show(ui, "editor");
            assert!(out.edit_refused && out.changed);
        },
    );
    assert_eq!(editor.text(), "abcdef");
    assert_eq!(editor.cursor(), (0, 6));
    // Обычный ввод после этого — в пределе и без следов композиции.
    rig.frame(ev::text("z"), |ui| {
        assert!(!editor.show(ui, "editor").edit_refused);
    });
    assert_eq!(editor.text(), "abcdefz");
}

fn find_and_select(editor: &mut CodeEditor, query: &str) -> std::ops::Range<usize> {
    editor.search.query = query.into();
    editor.find_next(false).expect("совпадение")
}

#[test]
fn selection_and_uppercase_selection_are_exact_for_multibyte_and_crlf() {
    let rig = rig();
    let text = "Привет\r\nмир ßx\r\n世界 end\r\n";
    let mut editor = CodeEditor::new(text);
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    for (query, selected, cursor) in [
        ("мир", "мир", (1, 3)),
        ("世界", "世界", (2, 2)),
        ("end", "end", (2, 6)),
        ("Привет", "Привет", (0, 6)),
    ] {
        let range = find_and_select(&mut editor, query);
        assert_eq!(&text[range], selected);
        assert_eq!(editor.selected_text(), selected);
        assert_eq!(editor.cursor(), cursor, "{query}");
    }
    find_and_select(&mut editor, "ßx");
    assert_eq!(editor.uppercase_selection(false), Ok(true));
    assert_eq!(editor.text(), "Привет\r\nмир SSX\r\n世界 end\r\n");
    assert_eq!(editor.selected_text(), "SSX");
    assert_eq!(editor.cursor(), (1, 7));
    // Индекс строк после правки точен и для последней (пустой) строки.
    assert_eq!(editor.line_count(), 4);
    editor.goto(3, 5);
    assert_eq!(editor.cursor(), (3, 0));
    editor.goto(2, 99);
    assert_eq!(editor.cursor(), (2, 6));
}

#[test]
fn selection_queries_do_not_scan_the_document_from_the_start() {
    let text = "let value = 1; // Привет\n".repeat(40_000);
    let mut editor = CodeEditor::new(text);
    editor.goto(39_990, 4);
    editor.search.query = "value".into();
    let start = std::time::Instant::now();
    for _ in 0..300 {
        assert_eq!(editor.cursor(), (39_990, 4));
        assert_eq!(editor.selected_text(), "");
    }
    assert!(
        start.elapsed() < std::time::Duration::from_secs(2),
        "selected_text/cursor must be O(line), took {:?}",
        start.elapsed()
    );
}

#[test]
fn shift_enter_gets_the_same_auto_indent_as_enter() {
    // TextEdit вставляет "\n" и для Shift+Enter (matches_logically).
    let rig = rig();
    let mut editor = CodeEditor::new("    foo");
    editor.config.auto_indent = true;
    editor.goto(0, 7);
    focus(&rig, &mut editor);
    rig.frame(ev::key(Key::Enter, Modifiers::SHIFT), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "    foo\n    ");
    rig.frame(ev::key(Key::Enter, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "    foo\n    \n    ");
}

#[test]
fn max_len_refuses_indentation_expansion_that_crosses_the_limit() {
    let rig = rig();
    // "\n" поместился бы (2 байта), "\n\t" после '{' — нет.
    let mut editor = CodeEditor::new("{");
    editor.config.auto_indent = true;
    editor.config.max_len = Some(2);
    editor.goto(0, 1);
    focus(&rig, &mut editor);
    rig.frame(ev::key(Key::Enter, Modifiers::NONE), |ui| {
        assert!(editor.show(ui, "editor").edit_refused);
    });
    assert_eq!(editor.text(), "{");
    // Tab, раскрытый в пробелы: штатный "\t" поместился бы (3 байта <= 4).
    let rig = self::rig();
    let mut editor = CodeEditor::new("ab");
    editor.config.insert_spaces = true;
    editor.config.tab_size = 4;
    editor.config.max_len = Some(4);
    editor.goto(0, 2);
    focus(&rig, &mut editor);
    rig.frame(ev::key(Key::Tab, Modifiers::NONE), |ui| {
        assert!(editor.show(ui, "editor").edit_refused);
    });
    assert_eq!(editor.text(), "ab");
}

#[test]
fn replace_current_refused_by_max_len_is_reported_by_the_next_frame() {
    let rig = rig();
    let mut editor = CodeEditor::new("aaaa");
    editor.config.max_len = Some(4);
    editor.search.query = "a".into();
    editor.search.replacement = "bb".into();
    assert_eq!(editor.find_next(false), Some(0..1));
    assert!(!editor.replace_current());
    rig.frame(vec![], |ui| {
        assert!(editor.show(ui, "editor").edit_refused);
    });
    assert_eq!(editor.text(), "aaaa");
    rig.frame(vec![], |ui| {
        assert!(!editor.show(ui, "editor").edit_refused);
    });
}

#[test]
fn find_next_wraps_in_both_directions_over_a_truncated_result_list() {
    let mut editor = CodeEditor::new("a a a a");
    editor.search.query = "a".into();
    editor.search.max_matches = 2;
    assert_eq!(editor.find_next(true), Some(2..3));
    assert!(editor.search.truncated());
    assert_eq!(editor.find_next(true), Some(0..1));
    assert_eq!(editor.find_next(true), Some(2..3));
    assert_eq!(editor.find_next(false), Some(0..1));
    assert_eq!(editor.selected_text(), "a");
}

#[test]
fn markers_beyond_the_document_and_several_per_line_are_safe() {
    let rig = rig();
    let mut editor = CodeEditor::new("one\ntwo");
    editor.config.breakpoint_clicks = true;
    let marker = |line, kind, message: &str| LineMarker {
        line,
        kind,
        message: message.into(),
    };
    editor.set_markers(vec![
        marker(99, MarkerKind::Error, "far"),
        marker(0, MarkerKind::Warning, "w"),
        marker(0, MarkerKind::Breakpoint, "b"),
    ]);
    let lines: Vec<_> = editor.markers().iter().map(|m| m.line).collect();
    assert_eq!(lines, [0, 0, 99]);
    let mut point = None;
    rig.frame(vec![], |ui| {
        point = Some(editor.show(ui, "editor").visible_rows[0].rect.center());
    });
    rig.frame(ev::click(point.unwrap(), Modifiers::NONE), |ui| {
        assert_eq!(editor.show(ui, "editor").breakpoint_clicked, Some(0));
    });
}

#[test]
fn shrinking_the_window_rewraps_one_logical_line_into_more_rows() {
    let rig = rig();
    let mut editor = CodeEditor::new("word ".repeat(120));
    editor.config.word_wrap = true;
    let mut wide = 0;
    rig.frame(vec![], |ui| {
        wide = editor.show(ui, "editor").visible_rows.len();
    });
    rig.set_size([260.0, 450.0]);
    rig.frame(vec![], |ui| {
        let rows = editor.show(ui, "editor").visible_rows;
        assert!(rows.len() > wide, "{} <= {wide}", rows.len());
        assert!(rows.iter().all(|row| row.line == 0));
        assert!(!rows[0].continuation && rows[1..].iter().all(|row| row.continuation));
    });
}

#[test]
fn search_highlights_cover_exactly_the_matched_non_ascii_glyphs() {
    for wrap in [false, true] {
        let rig = rig();
        let mut editor = CodeEditor::new("Привет мир привет");
        editor.config.word_wrap = wrap;
        editor.search.open = true;
        editor.search.query = "привет".into();
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        let out = rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        let rects = out.rects_with_fill(editor.theme.search_match);
        assert_eq!(rects.len(), 2, "wrap = {wrap}");
        let glyph = rects[0].rect.width() / 6.0;
        assert!(glyph > 4.0);
        // Позиции глифов округляются до пикселя: допуск 1.5 px.
        assert!((rects[1].rect.width() - 6.0 * glyph).abs() < 1.5);
        // 11 символов от начала первого до начала второго совпадения.
        let step = rects[1].rect.min.x - rects[0].rect.min.x;
        assert!(
            (step - 11.0 * glyph).abs() < 1.5,
            "step {step}, glyph {glyph}"
        );
    }
}

#[test]
fn search_panel_uses_runtime_labels_including_the_case_toggle() {
    let rig = rig();
    let mut editor = CodeEditor::new("text");
    editor.search.open = true;
    editor.labels.find = String::from("Поиск").into();
    editor.labels.case = String::from("Рег").into();
    editor.labels.word = "Слово".into();
    let out = rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    let texts = painted_texts(&out);
    for label in ["Поиск", "Рег", "Слово"] {
        assert!(texts.iter().any(|t| t == label), "{label}: {texts:?}");
    }
    assert!(texts.iter().all(|t| t != "Aa"));
}

#[test]
fn public_types_are_debuggable_and_tokens_are_exported_at_the_root() {
    let token = code_editor::Token {
        start: 0,
        len: 2,
        kind: code_editor::TokenKind::Keyword,
    };
    assert_eq!(token.kind, code_editor::token::TokenKind::Keyword);
    let rig = rig();
    let mut editor = CodeEditor::new("a\nb\nc");
    let debug = format!("{editor:?}");
    assert!(
        debug.contains("CodeEditor") && debug.contains("lines: 3"),
        "{debug}"
    );
    assert!(!debug.contains("a\\nb"), "text must not be dumped: {debug}");
    rig.frame(vec![], |ui| {
        let output = editor.show(ui, "editor");
        let debug = format!("{output:?}");
        assert!(debug.contains("edit_refused") && debug.contains("visible_rows"));
    });
    // Перечисления не исчерпывающие: внешний match требует ветку по умолчанию.
    let message = match code_editor::EditError::TooLong {
        code_editor::EditError::ReadOnly => "ro",
        code_editor::EditError::TooLong => "long",
        _ => "other",
    };
    assert_eq!(message, "long");
}

#[test]
fn viewport_blank_space_accepts_focus_and_typing_for_empty_and_short_documents() {
    for initial in ["", "AA BB"] {
        for right in [false, true] {
            let rig = rig();
            let mut editor = CodeEditor::new(initial);
            editor.config.height = 180.0;
            editor.config.language = Language::Hex;
            editor.config.word_wrap = true;
            let mut bounds = egui::Rect::NOTHING;
            for _ in 0..2 {
                rig.frame(vec![], |ui| {
                    bounds = editor.show(ui, "editor").text_rect;
                });
            }
            let at = egui::pos2(
                if right {
                    bounds.right() - 8.0
                } else {
                    bounds.center().x
                },
                bounds.bottom() - 12.0,
            );
            rig.frame(ev::click(at, Modifiers::NONE), |ui| {
                editor.show(ui, "editor");
            });
            rig.frame(ev::text("FF"), |ui| {
                editor.show(ui, "editor");
            });
            assert!(
                editor.text().contains("FF"),
                "click in blank viewport: {initial:?}, {at:?}"
            );
        }
    }
}

#[test]
fn domain_admission_partial_paste_is_one_undo_and_refusal_restores_selection() {
    struct Lines;
    impl code_editor::EditAdmission for Lines {
        fn admit(
            &self,
            text: &str,
            range: std::ops::Range<usize>,
            replacement: &str,
            partial: bool,
        ) -> Option<usize> {
            if replacement.is_empty() {
                return Some(0);
            }
            if text.len() - range.len() + replacement.len() <= 12 {
                return Some(replacement.len());
            }
            if !partial {
                return None;
            }
            let mut end = 0;
            for line in replacement.split_inclusive('\n') {
                if !line.ends_with('\n') || text.len() - range.len() + end + line.len() > 12 {
                    break;
                }
                end += line.len();
            }
            (end > 0).then_some(end)
        }
    }
    let rig = rig();
    let mut editor = CodeEditor::new("AA\nZZ\n");
    editor.set_admission(Some(Arc::new(Lines)));
    editor.goto(1, 0);
    focus(&rig, &mut editor);
    rig.frame(vec![Event::Paste("BB\nCC\nDD\n".into())], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "AA\nBB\nCC\nZZ\n");
    rig.frame(ev::key(Key::Z, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "AA\nZZ\n");
    rig.frame(
        ev::key(
            Key::Z,
            Modifiers {
                shift: true,
                ..COMMAND
            },
        ),
        |ui| {
            editor.show(ui, "editor");
        },
    );
    assert_eq!(editor.text(), "AA\nBB\nCC\nZZ\n");
    rig.frame(ev::key(Key::A, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    let selected = editor.selected_text().to_owned();
    rig.frame(vec![Event::Paste("no newline long text".into())], |ui| {
        let o = editor.show(ui, "editor");
        assert!(o.edit_refused);
    });
    assert_eq!(editor.text(), "AA\nBB\nCC\nZZ\n");
    assert_eq!(editor.selected_text(), selected);
    assert_eq!(
        editor.edit(0..0, "XX"),
        Err(code_editor::EditError::Admission)
    );
    editor.search.query = "AA".into();
    editor.search.replacement = "too long replacement".into();
    assert_eq!(editor.replace_all(), 0);
}

#[test]
fn admission_refusal_undo_matches_native_selection_history_oracle() {
    struct RejectLong;
    impl code_editor::EditAdmission for RejectLong {
        fn admit(
            &self,
            text: &str,
            range: std::ops::Range<usize>,
            replacement: &str,
            _partial: bool,
        ) -> Option<usize> {
            (text.len() - range.len() + replacement.len() <= 12).then_some(replacement.len())
        }
    }
    fn scenario(refuse: bool) -> Vec<String> {
        let rig = rig();
        let mut editor = CodeEditor::new("AA\nZZ\n");
        editor.set_admission(Some(Arc::new(RejectLong)));
        editor.goto(1, 0);
        focus(&rig, &mut editor);
        rig.frame(vec![Event::Paste("BB\nCC\n".into())], |ui| {
            editor.show(ui, "editor");
        });
        rig.frame(ev::key(Key::Z, COMMAND), |ui| {
            editor.show(ui, "editor");
        });
        rig.frame(
            ev::key(
                Key::Z,
                Modifiers {
                    shift: true,
                    ..COMMAND
                },
            ),
            |ui| {
                editor.show(ui, "editor");
            },
        );
        rig.frame(ev::key(Key::A, COMMAND), |ui| {
            editor.show(ui, "editor");
        });
        let selected = editor.selected_text().to_owned();
        rig.frame(
            if refuse {
                vec![Event::Paste("no newline long text".into())]
            } else {
                vec![]
            },
            |ui| {
                let out = editor.show(ui, "editor");
                assert_eq!(out.edit_refused, refuse);
            },
        );
        assert_eq!(editor.selected_text(), selected);
        let mut trace = vec![editor.text().to_owned()];
        for _ in 0..3 {
            rig.frame(ev::key(Key::Z, COMMAND), |ui| {
                editor.show(ui, "editor");
            });
            trace.push(editor.text().to_owned());
        }
        trace
    }
    assert_eq!(
        scenario(true),
        scenario(false),
        "refused edit must preserve the native undo sequence, including cursor-only snapshots"
    );
}

#[test]
fn every_token_class_has_its_own_syntax_color_and_dim_is_readable() {
    use code_editor::EditorTheme;
    use egui_mods_core::color::contrast_ratio;

    for theme in [EditorTheme::dark(), EditorTheme::light()] {
        let s = &theme.syntax;
        for (kind, color) in [
            (TokenKind::Function, s.function),
            (TokenKind::Import, s.import),
            (TokenKind::Global, s.global),
            (TokenKind::Local, s.local),
            (TokenKind::Param, s.param),
            (TokenKind::Preprocessor, s.preprocessor),
            (TokenKind::Label, s.label),
            (TokenKind::Dim, s.dim),
        ] {
            assert_eq!(s.color(kind), color, "{kind:?}");
            assert_ne!(color, s.plain, "{kind:?} неотличим от обычного текста");
        }
        // Классы листинга-близнеца различимы между собой (кроме функции и
        // глобала у светлого пресета: у листинга это один цвет).
        let distinct = [s.import, s.local, s.param, s.preprocessor, s.label, s.dim];
        for (i, a) in distinct.iter().enumerate() {
            for b in &distinct[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert!(
            contrast_ratio(s.dim, theme.background) >= 3.0,
            "dim на фоне: {}",
            contrast_ratio(s.dim, theme.background)
        );
        // Приглушённый текст остаётся приглушённым: слабее обычного.
        assert!(
            contrast_ratio(s.dim, theme.background) < contrast_ratio(s.plain, theme.background)
        );
    }
}

#[test]
fn c_language_highlights_and_matches_extensions() {
    assert_eq!(Language::from_extension("c"), Some(Language::C));
    assert_eq!(Language::from_extension("h"), Some(Language::C));
    let (tokens, _) =
        code_editor::lang::tokenize_line("#include <a.h> // x", &Language::C, LineState::Code);
    let kinds: Vec<_> = tokens.iter().map(|t| t.kind).collect();
    assert_eq!(
        kinds,
        [
            TokenKind::Preprocessor,
            TokenKind::String,
            TokenKind::Comment
        ]
    );
}

/// Однострочное поле в фокусе, со следующим за ним виджетом.
fn single_line(text: &str) -> (Rig, CodeEditor) {
    let rig = rig();
    let mut editor = CodeEditor::new(text);
    editor.config.single_line = true;
    editor.config.language = Language::Hex;
    focus(&rig, &mut editor);
    (rig, editor)
}

fn show_frame(rig: &Rig, editor: &mut CodeEditor, events: Vec<Event>) -> code_editor::EditorOutput {
    let mut out = None;
    rig.frame(events, |ui| out = Some(editor.show(ui, "editor")));
    out.expect("кадр отработал")
}

#[test]
fn single_line_enter_submits_instead_of_inserting() {
    let (rig, mut editor) = single_line("");
    // Адрес вводится слитно: разбивка на пары — отдельная опция.
    for c in "6CD0000".chars() {
        show_frame(&rig, &mut editor, ev::text(&c.to_string()));
    }
    assert_eq!(editor.text(), "6CD0000");
    // Выделение Enter не стирает.
    show_frame(&rig, &mut editor, ev::key(Key::A, COMMAND));
    let out = show_frame(&rig, &mut editor, ev::key(Key::Enter, Modifiers::NONE));
    assert!(out.submitted && !out.changed);
    assert!(out.response.has_focus());
    assert_eq!(editor.text(), "6CD0000");
    assert_eq!(editor.selected_text(), "6CD0000");
    assert!(
        !show_frame(&rig, &mut editor, vec![]).submitted,
        "один кадр"
    );
    assert!(show_frame(&rig, &mut editor, ev::key(Key::Enter, Modifiers::SHIFT)).submitted);
    // Автоповтор (клавиша не отпущена) поглощается, но не подтверждает.
    let press = || vec![ev::key_event(Key::Enter, true, Modifiers::NONE)];
    assert!(show_frame(&rig, &mut editor, press()).submitted);
    assert!(!show_frame(&rig, &mut editor, press()).submitted);
    assert_eq!(editor.text(), "6CD0000");
    // Без режима Enter вставляется, как раньше.
    editor.config.single_line = false;
    let out = show_frame(&rig, &mut editor, ev::key(Key::Enter, Modifiers::NONE));
    assert!(!out.submitted);
    assert_eq!(editor.text(), "\n");
}

#[test]
fn single_line_ime_enter_commits_without_submitting() {
    let (rig, mut editor) = single_line("");
    let preedit = Event::Ime(egui::ImeEvent::Preedit {
        text: "ab".into(),
        active_range_chars: Some(0..2),
    });
    show_frame(&rig, &mut editor, vec![preedit]);
    let mut events = vec![Event::Ime(egui::ImeEvent::Commit("ab".into()))];
    events.extend(ev::key(Key::Enter, Modifiers::NONE));
    assert!(!show_frame(&rig, &mut editor, events).submitted);
    assert_eq!(editor.text(), "ab");
    assert!(show_frame(&rig, &mut editor, ev::key(Key::Enter, Modifiers::NONE)).submitted);
}

#[test]
fn single_line_paste_never_brings_line_breaks() {
    let (rig, mut editor) = single_line("");
    show_frame(
        &rig,
        &mut editor,
        vec![Event::Paste("48 8B\r\n05\n".into())],
    );
    assert_eq!(editor.text(), "48 8B 05");
}

#[test]
fn single_line_is_one_row_without_gutter_search_or_wrap() {
    let long = "48 ".repeat(200);
    let (rig, mut editor) = single_line(&long);
    editor.config.word_wrap = true;
    editor.config.breakpoint_clicks = true;
    let out = show_frame(&rig, &mut editor, ev::key(Key::F, COMMAND));
    let row = rig
        .ctx()
        .fonts_mut(|f| f.row_height(&egui::FontId::monospace(14.0)));
    assert!((out.text_rect.height() - row).abs() < 1.0);
    assert_eq!(out.gutter_rect.width(), 0.0);
    assert_eq!(out.visible_rows.len(), 1, "без переноса");
    assert!(!editor.search.open);
    // Поле прокручивается за кареткой.
    show_frame(&rig, &mut editor, ev::key(Key::End, Modifiers::NONE));
    for _ in 0..30 {
        show_frame(&rig, &mut editor, vec![]);
    }
    let end = editor.geometry().offset_to_rect(long.len());
    let x = end.expect("каретка видна").left();
    assert!(x <= out.text_rect.right() + 1.0 && x > out.text_rect.left());
    // И `Virtual` в этом режиме не включается.
    editor.config.read_only = true;
    editor.config.view = code_editor::ViewMode::Virtual;
    let out = show_frame(&rig, &mut editor, vec![]);
    assert_eq!(out.view, code_editor::ViewMode::TextEdit);
}

#[test]
fn single_line_tab_moves_the_focus_on() {
    let (rig, mut editor) = single_line("48");
    let next = egui::Id::unique("next");
    let mut frame = |events| {
        rig.frame(events, |ui| {
            editor.show(ui, "editor");
            ui.interact(
                egui::Rect::from_min_size(egui::pos2(0.0, 200.0), egui::vec2(20.0, 20.0)),
                next,
                egui::Sense::click(),
            );
        });
    };
    frame(vec![]);
    frame(ev::key(Key::Tab, Modifiers::NONE));
    frame(vec![]);
    assert_eq!(rig.ctx().memory(|m| m.focused()), Some(next));
    assert_eq!(editor.text(), "48");
}
