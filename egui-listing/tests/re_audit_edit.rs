//! Повторный аудит: редактор не должен перекрывать закрытую sticky строку.

use egui::{Event, Id, Key, Modifiers, Rect, Vec2, accesskit};
use egui_listing::{
    EditInterruptionReason, EditableRole, KeyMap, LineBuilder, LineId, LineKind, ListingConfig,
    ListingEvents, ListingSource, ListingState, ListingTheme, listing,
};
use egui_test_rig::{FrameOutput, Rig, ev};

struct StickySource {
    wrapped: bool,
    commentless: bool,
}

impl ListingSource for StickySource {
    fn line_count(&self) -> usize {
        100
    }
    fn version(&self) -> u64 {
        1
    }
    fn line_id(&self, index: usize) -> Option<LineId> {
        Some(LineId(index as u64))
    }
    fn find_by_address(&self, address: u64) -> Option<usize> {
        let index = usize::try_from(address.checked_sub(0x1000)?).ok()?;
        (index < 100).then_some(index)
    }
    fn function_header_line(&self, _: usize) -> Option<usize> {
        Some(0)
    }
    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>) {
        out.address(0x1000 + index as u64);
        if index == 0 {
            out.kind(LineKind::FunctionHeader)
                .plain("STICKY_EDIT_HEADER");
        } else if index == 1 && self.wrapped {
            out.kind(LineKind::Comment)
                .comment(&"WRAPPED_EDIT_LONG_WORD ".repeat(40));
        } else {
            out.mnemonic("nop");
            if !self.commentless {
                out.comment("original comment");
            }
        }
    }
}

fn frame(
    rig: &Rig,
    source: &StickySource,
    cfg: &ListingConfig,
    state: &mut ListingState,
) -> (ListingEvents, FrameOutput) {
    frame_with_input(rig, source, cfg, state, vec![])
}

fn frame_with_input(
    rig: &Rig,
    source: &StickySource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    input: Vec<Event>,
) -> (ListingEvents, FrameOutput) {
    let mut events = ListingEvents::default();
    let output = rig.frame(input, |ui| {
        events = listing(
            ui,
            Id::unique("re-audit-editor"),
            source,
            cfg,
            &ListingTheme::default(),
            &KeyMap::default(),
            state,
        );
    });
    (events, output)
}

fn assert_covered_first_row_interrupts(wrapped: bool) {
    let rig = Rig::new([700.0, 600.0]).with_accesskit();
    let source = StickySource {
        wrapped,
        commentless: false,
    };
    let cfg = ListingConfig {
        row_h: 20.0,
        sticky_header: true,
        snap_scroll: false,
        wrap_comments: true,
        editable: true,
        ..Default::default()
    };
    let mut state = ListingState::new();
    state.hide_addr = true;
    state.hide_bytes = true;
    frame(&rig, &source, &cfg, &mut state);
    assert!(state.begin_edit(&source, &cfg, 1, EditableRole::Comment, None));
    let (warm, _) = frame(&rig, &source, &cfg, &mut state);
    assert!(warm.edit_interrupted.is_none());
    assert!(state.edit_context().is_some());
    let draft = "  Черновик 😀 e\u{301}  ";
    *state.edit_buffer_mut().unwrap() = draft.into();
    if wrapped {
        let (_, code) = state.visible_line(1).unwrap();
        assert!(code.is_wrapped());
        assert!(code.text.lines().count() >= 3);
    }
    let wanted_scroll = 1.0 + 0.5 / f64::from(state.visual_rows_of(1));
    state.scroll_row = wanted_scroll;
    let (events, output) = frame(&rig, &source, &cfg, &mut state);
    assert_eq!(
        state.scroll_row, wanted_scroll,
        "document must allow actual scrolling"
    );
    assert!(
        output.has_text("STICKY_EDIT_HEADER"),
        "actual sticky is painted"
    );
    // First visual row лежит от -10 до +10; sticky занимает 0..20.
    // При wrap continuation остаётся в окне, но сам editor row полностью закрыт.
    if wrapped {
        let visible = output
            .accesskit_update()
            .unwrap()
            .nodes
            .iter()
            .find(|(id, node)| {
                *id == Id::unique("re-audit-editor")
                    .with(("a11y-row", 1_usize))
                    .accesskit_id()
                    && node.role() == accesskit::Role::Label
            })
            .expect("logical continuation remains genuinely visible");
        assert!(visible.1.bounds().unwrap().y0 >= 20.0);
    }
    assert!(events.comment_edited.is_none());
    assert!(events.symbol_renamed.is_none());
    let interrupted = events
        .edit_interrupted
        .expect("covered editor must interrupt");
    assert_eq!(interrupted.reason, EditInterruptionReason::Offscreen);
    assert_eq!(interrupted.draft.buffer, draft, "draft remains lossless");
    assert_eq!(interrupted.draft.line, 1);
    assert_eq!(interrupted.draft.address, Some(0x1001));
    assert!(state.edit_context().is_none());
    let (idle, _) = frame(&rig, &source, &cfg, &mut state);
    assert!(
        idle.edit_interrupted.is_none(),
        "draft is delivered exactly once"
    );
    assert!(idle.comment_edited.is_none());
}

#[test]
fn editor_first_row_covered_by_sticky_interrupts_without_commit() {
    assert_covered_first_row_interrupts(false);
}

#[test]
fn wrapped_editor_first_row_covered_by_sticky_returns_draft_despite_visible_continuation() {
    assert_covered_first_row_interrupts(true);
}

fn popup_frame_with_external_field(
    rig: &Rig,
    before: bool,
    source: &StickySource,
    state: &mut ListingState,
    external: &mut String,
    input: Vec<Event>,
) -> (ListingEvents, Rect) {
    let mut events = ListingEvents::default();
    let mut field_rect = Rect::NOTHING;
    rig.frame(input, |ui| {
        let mut field = |ui: &mut egui::Ui| {
            field_rect = ui
                .add(
                    egui::TextEdit::singleline(external)
                        .id(Id::unique("re-audit-external"))
                        .desired_width(300.0),
                )
                .rect;
        };
        if before {
            field(ui);
        }
        ui.allocate_ui(Vec2::new(700.0, 450.0), |ui| {
            events = listing(
                ui,
                Id::unique("re-audit-popup"),
                source,
                &ListingConfig::default(),
                &ListingTheme::default(),
                &KeyMap::default(),
                state,
            );
        });
        if !before {
            field(ui);
        }
    });
    (events, field_rect)
}

fn assert_foreign_enter_does_not_submit_popup(mark: bool) {
    for before in [true, false] {
        let rig = Rig::new([900.0, 600.0]);
        let source = StickySource {
            wrapped: false,
            commentless: false,
        };
        let mut state = ListingState::new();
        let mut external = String::new();
        let mut run = |state: &mut ListingState, input: Vec<Event>| {
            popup_frame_with_external_field(&rig, before, &source, state, &mut external, input)
        };
        state.scroll_to_line(1);
        run(&mut state, vec![]);
        rig.ctx()
            .memory_mut(|m| m.request_focus(Id::unique("re-audit-popup")));
        run(&mut state, vec![]);
        if mark {
            run(&mut state, ev::key(Key::M, Modifiers::NONE));
            assert!(state.mark_popup().is_some());
            state.set_mark_popup_label("popup draft");
        } else {
            state.open_goto();
            state.goto.as_mut().unwrap().buffer = "1003".into();
        }
        let mut field_rect = Rect::NOTHING;
        for _ in 0..4 {
            field_rect = run(&mut state, vec![]).1;
        }
        let edit_id =
            Id::unique("re-audit-popup").with(if mark { "mark_edit" } else { "goto_edit" });
        assert!(
            rig.ctx().memory(|m| m.has_focus(edit_id)),
            "popup owns focus before handoff"
        );
        let (click_events, _) = run(&mut state, ev::click(field_rect.center(), Modifiers::NONE));
        assert!(click_events.mark_changed.is_none());
        assert!(
            rig.ctx()
                .memory(|m| m.has_focus(Id::unique("re-audit-external"))),
            "actual external TextEdit owns focus"
        );
        let (enter_events, _) = run(&mut state, ev::key(Key::Enter, Modifiers::NONE));
        assert!(
            enter_events.mark_changed.is_none(),
            "foreign Enter cannot apply popup marks"
        );
        assert!(
            enter_events.bulk_completed.is_empty(),
            "foreign Enter cannot start a mark job"
        );
        assert!(enter_events.navigated.is_none());
        assert!(state.marks.is_empty());
        assert_eq!(state.cursor_line(), Some(1));
        if mark {
            assert_eq!(
                state
                    .mark_popup()
                    .expect("foreign Enter keeps mark popup")
                    .label,
                "popup draft"
            );
        } else {
            assert_eq!(
                state
                    .goto
                    .as_ref()
                    .expect("foreign Enter keeps goto popup")
                    .buffer,
                "1003"
            );
        }
        assert!(
            !rig.ctx()
                .memory(|m| m.has_focus(Id::unique("re-audit-popup"))),
            "popup must not return foreign focus to listing"
        );
        let (idle, _) = run(&mut state, vec![]);
        assert!(idle.mark_changed.is_none() && idle.bulk_completed.is_empty());
        assert!(idle.navigated.is_none());
        assert_eq!(state.cursor_line(), Some(1));
    }
}

#[test]
fn foreign_enter_after_focus_handoff_does_not_submit_goto_popup() {
    assert_foreign_enter_does_not_submit_popup(false);
}

#[test]
fn foreign_enter_after_focus_handoff_does_not_apply_mark_popup() {
    assert_foreign_enter_does_not_submit_popup(true);
}

#[test]
fn popup_owned_enter_still_submits_goto_and_applies_mark() {
    for mark in [false, true] {
        let rig = Rig::new([900.0, 600.0]);
        let source = StickySource {
            wrapped: false,
            commentless: false,
        };
        let mut state = ListingState::new();
        let mut external = String::new();
        let mut run = |state: &mut ListingState, input| {
            popup_frame_with_external_field(&rig, true, &source, state, &mut external, input)
        };
        state.scroll_to_line(1);
        run(&mut state, vec![]);
        rig.ctx()
            .memory_mut(|m| m.request_focus(Id::unique("re-audit-popup")));
        run(&mut state, vec![]);
        if mark {
            run(&mut state, ev::key(Key::M, Modifiers::NONE));
            state.set_mark_popup_label("own Enter");
        } else {
            state.open_goto();
            state.goto.as_mut().unwrap().buffer = "1003".into();
        }
        for _ in 0..4 {
            run(&mut state, vec![]);
        }
        let edit_id =
            Id::unique("re-audit-popup").with(if mark { "mark_edit" } else { "goto_edit" });
        assert!(rig.ctx().memory(|m| m.has_focus(edit_id)));
        let (events, _) = run(&mut state, ev::key(Key::Enter, Modifiers::NONE));
        if mark {
            assert!(state.mark_popup().is_none());
            let change = events.mark_changed.expect("own Enter applies mark");
            assert_eq!(change.addresses, [0x1001]);
            assert_eq!(change.mark.unwrap().label, "own Enter");
            assert!(state.marks.contains(0x1001));
        } else {
            assert!(state.goto.is_none());
            let (next, _) = run(&mut state, vec![]);
            assert_eq!(next.navigated, Some(0x1003));
            assert_eq!(state.cursor_line(), Some(3));
        }
    }
}

#[test]
fn token_context_menu_copy_respects_clipboard_policy_and_enabled_copy_still_works() {
    for enabled in [false, true] {
        let rig = Rig::new([900.0, 600.0]);
        let source = StickySource {
            wrapped: false,
            commentless: false,
        };
        let cfg = ListingConfig {
            copy_to_clipboard: enabled,
            context_menu: true,
            editable: true,
            ..Default::default()
        };
        let mut state = ListingState::new();
        let (_, initial) = frame(&rig, &source, &cfg, &mut state);
        let code = initial
            .text_hits()
            .into_iter()
            .find(|hit| hit.text.starts_with("nop"))
            .unwrap();
        frame_with_input(
            &rig,
            &source,
            &cfg,
            &mut state,
            ev::right_click(code.pos + Vec2::new(5.0, 5.0), Modifiers::NONE),
        );
        let mut menu = frame(&rig, &source, &cfg, &mut state).1;
        for _ in 0..3 {
            menu = frame(&rig, &source, &cfg, &mut state).1;
        }
        assert!(
            menu.has_text("Комментарий…  ;"),
            "actual token context menu is open"
        );
        let button = menu
            .text_hits()
            .into_iter()
            .find(|hit| hit.text == "Копировать «nop»");
        if enabled {
            let button = button.expect("enabled token copy must be available");
            let (events, output) = frame_with_input(
                &rig,
                &source,
                &cfg,
                &mut state,
                ev::click(button.pos + Vec2::new(8.0, 6.0), Modifiers::NONE),
            );
            assert_eq!(output.copied_text().as_deref(), Some("nop"));
            assert_eq!(events.copied, Some(egui_listing::CopyFormat::Code));
        } else {
            assert!(
                button.is_none(),
                "disabled clipboard policy removes token copy action"
            );
            assert!(menu.copied_text().is_none());
            let (events, output) = frame_with_input(
                &rig,
                &source,
                &cfg,
                &mut state,
                ev::key(Key::C, Modifiers::CTRL),
            );
            assert!(events.copied.is_none());
            assert!(output.copied_text().is_none());
        }
    }
}

#[test]
fn edit_box_frame_stays_inside_its_row() {
    use egui::epaint::StrokeKind;
    let rig = Rig::new([700.0, 600.0]);
    let source = StickySource {
        wrapped: false,
        commentless: false,
    };
    let cfg = ListingConfig {
        row_h: 20.0,
        snap_scroll: false,
        editable: true,
        ..Default::default()
    };
    let mut state = ListingState::new();
    frame(&rig, &source, &cfg, &mut state);
    assert!(state.begin_edit(&source, &cfg, 2, EditableRole::Comment, None));
    frame(&rig, &source, &cfg, &mut state);
    let (_, output) = frame(&rig, &source, &cfg, &mut state);
    let accent = ListingTheme::default().accent;
    let frames: Vec<_> = output
        .rects()
        .into_iter()
        .filter(|r| r.stroke.color == accent && r.stroke.width == 1.0 && r.rect.height() < 30.0)
        .collect();
    assert!(!frames.is_empty(), "рамка редактора нарисована");
    for f in frames {
        assert_eq!(f.stroke_kind, StrokeKind::Inside, "{f:?}");
        assert!(
            f.rect.top() >= 40.0 - 0.01 && f.rect.bottom() <= 60.0 + 0.01,
            "рамка вышла за строку 40..60: {f:?}"
        );
    }
}

#[test]
fn partially_sticky_covered_editor_keeps_draft_and_clips_its_text_to_visible_rows() {
    let rig = Rig::new([700.0, 600.0]);
    let source = StickySource {
        wrapped: false,
        commentless: false,
    };
    let cfg = ListingConfig {
        row_h: 20.0,
        sticky_header: true,
        snap_scroll: false,
        editable: true,
        ..Default::default()
    };
    let mut state = ListingState::new();
    state.hide_addr = true;
    state.hide_bytes = true;
    frame(&rig, &source, &cfg, &mut state);
    assert!(state.begin_edit(&source, &cfg, 2, EditableRole::Comment, None));
    frame(&rig, &source, &cfg, &mut state);
    let draft = "partial draft";
    *state.edit_buffer_mut().unwrap() = draft.into();
    state.scroll_row = 1.5;
    let (events, output) = frame(&rig, &source, &cfg, &mut state);
    assert_eq!(state.scroll_row, 1.5);
    assert!(output.has_text("STICKY_EDIT_HEADER"));
    assert!(events.edit_interrupted.is_none());
    assert!(events.comment_edited.is_none());
    assert_eq!(state.edit_context().unwrap().buffer, draft);
    let text = output
        .text_hits()
        .into_iter()
        .find(|hit| hit.text == draft)
        .unwrap();
    // Row 2 занимает 10..30, sticky — 0..20: glyph действительно пересекает
    // покрытую область, поэтому oracle проверяет clip, а не только presence.
    assert!(text.pos.y < 20.0);
    assert!(text.clip.top() >= 20.0);
    assert!(
        text.clip
            .intersect(text.galley.rect.translate(text.pos.to_vec2()))
            .is_positive()
    );
    assert!(rig.screen_rect().contains_rect(text.clip));
}

#[test]
fn new_comment_editor_fully_outside_horizontal_viewport_interrupts_losslessly() {
    let rig = Rig::new([700.0, 600.0]);
    let source = StickySource {
        wrapped: false,
        commentless: true,
    };
    let cfg = ListingConfig {
        comment_column: 4096,
        editable: true,
        ..Default::default()
    };
    let mut state = ListingState::new();
    frame(&rig, &source, &cfg, &mut state);
    assert!(state.visible_line(1).unwrap().0.comment.is_none());
    assert!(state.begin_edit(&source, &cfg, 1, EditableRole::Comment, None));
    let draft = " horizontal 😀 draft ";
    *state.edit_buffer_mut().unwrap() = draft.into();
    let (events, output) = frame(&rig, &source, &cfg, &mut state);
    assert!(
        output
            .text_hits()
            .iter()
            .any(|hit| hit.text.starts_with("nop"))
    );
    assert!(events.comment_edited.is_none());
    let interrupted = events
        .edit_interrupted
        .expect("offscreen token editor must not keep invisible focus");
    assert_eq!(interrupted.reason, EditInterruptionReason::Offscreen);
    assert_eq!(interrupted.draft.buffer, draft);
    assert!(state.edit_context().is_none());
    assert!(!output.has_text(draft));
    let (idle, _) = frame(&rig, &source, &cfg, &mut state);
    assert!(idle.edit_interrupted.is_none());
}
