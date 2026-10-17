//! Повторный аудит: копирование символьного выделения сохраняет выбранный текст.

use egui::{Event, Id, Key, Modifiers, Vec2};
use egui_listing::{
    KeyMap, LineBuilder, LineKind, ListingConfig, ListingSource, ListingState, ListingTheme,
    listing,
};
use egui_test_rig::{FrameOutput, Rig, ev};

struct Source {
    comment: bool,
    version: std::cell::Cell<u64>,
    builds: std::cell::Cell<usize>,
}

impl ListingSource for Source {
    fn line_count(&self) -> usize {
        200
    }
    fn version(&self) -> u64 {
        self.version.get()
    }
    fn find_by_address(&self, address: u64) -> Option<usize> {
        address
            .checked_sub(0x1000)
            .filter(|offset| offset % 4 == 0)
            .map(|offset| (offset / 4) as usize)
            .filter(|index| *index < 200)
    }
    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>) {
        self.builds.set(self.builds.get() + 1);
        out.address(0x1000 + index as u64 * 4);
        if self.comment && index == 0 {
            out.kind(LineKind::Comment).comment(
                "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega TARGET ending"
            );
        } else {
            out.mnemonic("mov").register("Жé🙂");
        }
    }
}

fn frame(
    rig: &Rig,
    source: &Source,
    cfg: &ListingConfig,
    state: &mut ListingState,
    events: Vec<Event>,
) -> FrameOutput {
    rig.frame(events, |ui| {
        listing(
            ui,
            Id::unique("audit_bulk"),
            source,
            cfg,
            &ListingTheme::dark(),
            &KeyMap::default(),
            state,
        );
    })
}

fn select_word(
    rig: &Rig,
    source: &Source,
    cfg: &ListingConfig,
    state: &mut ListingState,
    word: &str,
) {
    let output = frame(rig, source, cfg, state, vec![]);
    let hit = output
        .text_hits()
        .into_iter()
        .find(|hit| {
            hit.text
                .starts_with(if source.comment { "; alpha" } else { "mov" })
        })
        .expect("видимый код первой строки");
    let byte = hit.text.find(word).expect("выбираемое слово");
    let start = hit.text[..byte].chars().count();
    let end = start + word.chars().count();
    let at = |index| {
        let rect = hit.galley.pos_from_cursor(egui::text::CCursor::new(index));
        hit.pos + Vec2::new(rect.left() + 0.1, rect.center().y)
    };
    rig.drag(at(start), at(end), 4, Modifiers::NONE, |ui| {
        listing(
            ui,
            Id::unique("audit_bulk"),
            source,
            cfg,
            &ListingTheme::dark(),
            &KeyMap::default(),
            state,
        );
    });
    let selection = state
        .char_selection()
        .expect("настоящий drag создал char selection");
    assert_eq!(selection.line, 0);
    assert_eq!(selection.normalized(), (start, end));
    assert_eq!(
        state
            .visible_line(0)
            .unwrap()
            .1
            .logical_slice_chars(start, end),
        word
    );
}

fn copy(rig: &Rig, source: &Source, cfg: &ListingConfig, state: &mut ListingState) -> String {
    rig.ctx()
        .memory_mut(|memory| memory.request_focus(Id::unique("audit_bulk")));
    frame(rig, source, cfg, state, ev::key(Key::C, Modifiers::COMMAND))
        .copied_text()
        .expect("CopyText выбранного слова")
}

#[test]
fn selected_word_copies_identically_after_wheel_evicts_its_row() {
    let source = Source {
        comment: false,
        version: std::cell::Cell::new(1),
        builds: std::cell::Cell::new(0),
    };
    let cfg = ListingConfig::default();
    let rig = Rig::new([900.0, 300.0]);
    let mut state = ListingState::new();
    for _ in 0..3 {
        frame(&rig, &source, &cfg, &mut state, vec![]);
    }
    select_word(&rig, &source, &cfg, &mut state, "mov");
    assert_eq!(copy(&rig, &source, &cfg, &mut state), "mov");
    let selection = state
        .char_selection()
        .map(|selection| (selection.line, selection.start, selection.end));
    frame(
        &rig,
        &source,
        &cfg,
        &mut state,
        vec![
            Event::PointerMoved(egui::pos2(400.0, 150.0)),
            ev::wheel(Vec2::new(0.0, -2000.0), Modifiers::NONE),
        ],
    );
    for _ in 0..90 {
        frame(&rig, &source, &cfg, &mut state, vec![]);
    }
    assert!(
        state.visible_line(0).is_none(),
        "строка действительно вышла из кэша"
    );
    assert_eq!(
        state
            .char_selection()
            .map(|selection| (selection.line, selection.start, selection.end)),
        selection,
        "wheel сохраняет char selection"
    );
    assert_eq!(state.cursor_line(), Some(0));
    // Ожидаемое значение задается исходным выбранным словом, а не formatter.
    let builds = source.builds.get();
    for _ in 0..3 {
        frame(&rig, &source, &cfg, &mut state, vec![]);
    }
    assert_eq!(
        source.builds.get(),
        builds,
        "anchor не строит невидимую строку на idle"
    );
    assert_eq!(copy(&rig, &source, &cfg, &mut state), "mov");
    assert_eq!(
        source.builds.get(),
        builds + 1,
        "только Copy строит выбранную невидимую строку"
    );
}

#[test]
fn selected_logical_word_survives_comment_rewrap_without_source_change() {
    let source = Source {
        comment: true,
        version: std::cell::Cell::new(1),
        builds: std::cell::Cell::new(0),
    };
    let cfg = ListingConfig {
        wrap_comments: true,
        sticky_header: false,
        ..Default::default()
    };
    let rig = Rig::new([500.0, 900.0]);
    let mut state = ListingState::new();
    for _ in 0..3 {
        frame(&rig, &source, &cfg, &mut state, vec![]);
    }
    assert!(state.visible_line(0).unwrap().1.is_wrapped());
    let previous_display = state.visible_line(0).unwrap().1.text.clone();
    select_word(&rig, &source, &cfg, &mut state, "TARGET");
    assert_eq!(copy(&rig, &source, &cfg, &mut state), "TARGET");
    rig.set_size([1100.0, 900.0]);
    for _ in 0..3 {
        frame(&rig, &source, &cfg, &mut state, vec![]);
    }
    assert_ne!(
        state.visible_line(0).unwrap().1.text,
        previous_display,
        "ширина действительно изменила переносы"
    );
    assert_eq!(source.version(), 1);
    assert_eq!(copy(&rig, &source, &cfg, &mut state), "TARGET");
}

#[test]
fn backward_unicode_selection_and_byte_cap_are_exact() {
    let source = Source {
        comment: false,
        version: std::cell::Cell::new(1),
        builds: std::cell::Cell::new(0),
    };
    let mut cfg = ListingConfig::default();
    let rig = Rig::new([900.0, 300.0]);
    let mut state = ListingState::new();
    for _ in 0..3 {
        frame(&rig, &source, &cfg, &mut state, vec![]);
    }
    select_word(&rig, &source, &cfg, &mut state, "Жé🙂");
    let selection = state.char_selection().unwrap();
    // Новый public literal впервые связывается со свежей видимой строкой.
    state.set_char_selection(Some(egui_listing::CharSelection {
        start: selection.end,
        end: selection.start,
        ..selection
    }));
    assert_eq!(copy(&rig, &source, &cfg, &mut state), "Жé🙂");
    cfg.bulk_limits.max_output_bytes = "Жé🙂".len() - 1;
    rig.ctx()
        .memory_mut(|memory| memory.request_focus(Id::unique("audit_bulk")));
    let output = frame(
        &rig,
        &source,
        &cfg,
        &mut state,
        ev::key(Key::C, Modifiers::COMMAND),
    );
    assert!(output.copied_text().is_none());
    assert_eq!(
        state.bulk_status.unwrap().outcome,
        Some(egui_listing::BulkOutcome::Failed(
            egui_listing::BulkFailure::OutputLimit
        ))
    );
}

#[test]
fn source_and_code_config_changes_refuse_instead_of_rebinding() {
    for change_source in [false, true] {
        let source = Source {
            comment: false,
            version: std::cell::Cell::new(1),
            builds: std::cell::Cell::new(0),
        };
        let mut cfg = ListingConfig::default();
        let rig = Rig::new([900.0, 300.0]);
        let mut state = ListingState::new();
        for _ in 0..3 {
            frame(&rig, &source, &cfg, &mut state, vec![]);
        }
        select_word(&rig, &source, &cfg, &mut state, "mov");
        assert_eq!(copy(&rig, &source, &cfg, &mut state), "mov");
        if change_source {
            source.version.set(2);
        } else {
            cfg.mnemonic_width += 1;
        }
        rig.ctx()
            .memory_mut(|memory| memory.request_focus(Id::unique("audit_bulk")));
        let output = frame(
            &rig,
            &source,
            &cfg,
            &mut state,
            ev::key(Key::C, Modifiers::COMMAND),
        );
        assert!(
            output.copied_text().is_none(),
            "нельзя копировать другой снимок"
        );
        let reason = if change_source {
            egui_listing::BulkFailure::SourceChanged
        } else {
            egui_listing::BulkFailure::ConfigChanged
        };
        assert_eq!(
            state.bulk_status.unwrap().outcome,
            Some(egui_listing::BulkOutcome::Failed(reason))
        );
        let selection = state.char_selection();
        state.set_char_selection(selection);
        frame(&rig, &source, &cfg, &mut state, vec![]);
        assert_eq!(copy(&rig, &source, &cfg, &mut state), "mov");
    }
}

#[test]
fn unknown_offcache_public_selection_refuses_and_reset_drops_origin() {
    let source = Source {
        comment: false,
        version: std::cell::Cell::new(1),
        builds: std::cell::Cell::new(0),
    };
    let cfg = ListingConfig::default();
    let rig = Rig::new([900.0, 300.0]);
    let mut state = ListingState::new();
    for _ in 0..3 {
        frame(&rig, &source, &cfg, &mut state, vec![]);
    }
    select_word(&rig, &source, &cfg, &mut state, "mov");
    assert_eq!(copy(&rig, &source, &cfg, &mut state), "mov");
    let _ = state.reset_document();
    assert!(state.char_selection().is_none());
    state.scroll_row = 80.0;
    for _ in 0..3 {
        frame(&rig, &source, &cfg, &mut state, vec![]);
    }
    assert!(state.visible_line(0).is_none());
    state.set_char_selection(Some(egui_listing::CharSelection {
        line: 0,
        start: 0,
        end: 3,
    }));
    rig.ctx()
        .memory_mut(|memory| memory.request_focus(Id::unique("audit_bulk")));
    let output = frame(
        &rig,
        &source,
        &cfg,
        &mut state,
        ev::key(Key::C, Modifiers::COMMAND),
    );
    assert!(output.copied_text().is_none());
    assert_eq!(
        state.bulk_status.unwrap().outcome,
        Some(egui_listing::BulkOutcome::Failed(
            egui_listing::BulkFailure::SelectionUnavailable
        ))
    );
}

#[test]
fn public_max_end_preserves_clamped_full_unicode_and_empty_selection_semantics() {
    let source = Source {
        comment: false,
        version: std::cell::Cell::new(1),
        builds: std::cell::Cell::new(0),
    };
    let cfg = ListingConfig {
        mnemonic_width: 4,
        ..Default::default()
    };
    let rig = Rig::new([900.0, 300.0]);
    let mut state = ListingState::new();
    for _ in 0..3 {
        frame(&rig, &source, &cfg, &mut state, vec![]);
    }
    for (start, end) in [(0, usize::MAX), (usize::MAX, 0)] {
        state.set_char_selection(Some(egui_listing::CharSelection {
            line: 0,
            start,
            end,
        }));
        assert_eq!(copy(&rig, &source, &cfg, &mut state), "mov Жé🙂");
    }
    state.set_char_selection(Some(egui_listing::CharSelection {
        line: 0,
        start: usize::MAX,
        end: usize::MAX - 1,
    }));
    rig.ctx()
        .memory_mut(|memory| memory.request_focus(Id::unique("audit_bulk")));
    let output = frame(
        &rig,
        &source,
        &cfg,
        &mut state,
        ev::key(Key::C, Modifiers::COMMAND),
    );
    assert!(
        output.copied_text().is_none(),
        "clamped empty не превращается в row-copy"
    );
    assert_eq!(
        state.bulk_status.unwrap().outcome,
        Some(egui_listing::BulkOutcome::Completed)
    );
}

#[test]
fn set_char_selection_with_source_or_config_change_before_a_frame_is_not_rebound() {
    for source_change in [false, true] {
        let source = Source {
            comment: false,
            version: std::cell::Cell::new(1),
            builds: std::cell::Cell::new(0),
        };
        let mut cfg = ListingConfig::default();
        let rig = Rig::new([900.0, 300.0]);
        let mut state = ListingState::new();
        state.scroll_to_line(0);
        for _ in 0..3 {
            frame(&rig, &source, &cfg, &mut state, vec![]);
        }
        // Выделение задано для уже нарисованного кода и ещё не связано кадром.
        state.set_char_selection(Some(egui_listing::CharSelection {
            line: 0,
            start: 0,
            end: 3,
        }));
        if source_change {
            source.version.set(2);
        } else {
            cfg.mnemonic_width += 1;
        }
        for _ in 0..3 {
            frame(&rig, &source, &cfg, &mut state, vec![]);
        }
        rig.ctx()
            .memory_mut(|memory| memory.request_focus(Id::unique("audit_bulk")));
        let output = frame(
            &rig,
            &source,
            &cfg,
            &mut state,
            ev::key(Key::C, Modifiers::COMMAND),
        );
        assert!(output.copied_text().is_none());
        let reason = if source_change {
            egui_listing::BulkFailure::SourceChanged
        } else {
            egui_listing::BulkFailure::ConfigChanged
        };
        assert_eq!(
            state.bulk_status.unwrap().outcome,
            Some(egui_listing::BulkOutcome::Failed(reason))
        );
        // Явное новое намерение в свежей строке допустимо даже с теми же числами.
        state.set_char_selection(state.char_selection());
        assert_eq!(copy(&rig, &source, &cfg, &mut state), "mov");
    }
}

/// Источник, в начало которого вставляются строки без адреса: адреса
/// исходных строк сохраняются, индексы сдвигаются на `shift`.
struct Shifted {
    shift: std::cell::Cell<usize>,
}

impl ListingSource for Shifted {
    fn line_count(&self) -> usize {
        200 + self.shift.get()
    }
    fn version(&self) -> u64 {
        self.shift.get() as u64 + 1
    }
    fn find_by_address(&self, address: u64) -> Option<usize> {
        address
            .checked_sub(0x1000)
            .filter(|offset| offset % 4 == 0)
            .map(|offset| (offset / 4) as usize + self.shift.get())
            .filter(|index| *index < self.line_count())
    }
    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>) {
        match index.checked_sub(self.shift.get()) {
            Some(i) => {
                out.address(0x1000 + i as u64 * 4);
                out.mnemonic("mov").register("Жé🙂");
            }
            None => {
                out.kind(LineKind::Blank);
            }
        }
    }
}

/// Символьное выделение, переехавшее вместе с курсором при вставке строк
/// выше, не переинтерпретируется по новому снимку: Copy явно отказывает
/// (`SourceChanged`), буфер обмена не меняется. Новое намерение на той же
/// строке копирует штатно.
#[test]
fn char_selection_moved_by_version_bump_refuses_until_reselected() {
    let source = Shifted {
        shift: std::cell::Cell::new(0),
    };
    let cfg = ListingConfig::default();
    let rig = Rig::new([900.0, 300.0]);
    let mut state = ListingState::new();
    let run = |state: &mut ListingState, events: Vec<Event>| {
        rig.frame(events, |ui| {
            listing(
                ui,
                Id::unique("audit_bulk"),
                &source,
                &cfg,
                &ListingTheme::dark(),
                &KeyMap::default(),
                state,
            );
        })
    };
    state.scroll_to_line(0);
    for _ in 0..3 {
        run(&mut state, vec![]);
    }
    assert_eq!(state.cursor_line(), Some(0));
    state.set_char_selection(Some(egui_listing::CharSelection {
        line: 0,
        start: 0,
        end: 3,
    }));
    run(&mut state, vec![]);
    let copy = |state: &mut ListingState| {
        rig.ctx()
            .memory_mut(|memory| memory.request_focus(Id::unique("audit_bulk")));
        run(state, ev::key(Key::C, Modifiers::COMMAND))
    };
    assert_eq!(copy(&mut state).copied_text().as_deref(), Some("mov"));

    source.shift.set(2);
    run(&mut state, vec![]);
    assert_eq!(state.cursor_line(), Some(2), "курсор переехал по адресу");
    let moved = state.char_selection().expect("выделение едет с курсором");
    assert_eq!((moved.line, moved.normalized()), (2, (0, 3)));
    let output = copy(&mut state);
    assert!(
        output.copied_text().is_none(),
        "старый снимок не копируется"
    );
    assert_eq!(
        state.bulk_status.unwrap().outcome,
        Some(egui_listing::BulkOutcome::Failed(
            egui_listing::BulkFailure::SourceChanged
        ))
    );

    state.set_char_selection(Some(moved));
    run(&mut state, vec![]);
    assert_eq!(copy(&mut state).copied_text().as_deref(), Some("mov"));
}
