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
    a.config.max_height = 100.0;
    b.config.max_height = 100.0;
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
    editor.config.max_height = f32::INFINITY;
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
