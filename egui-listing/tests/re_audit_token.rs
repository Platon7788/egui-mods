//! Контекстное копирование токена соблюдает общие clipboard бюджеты.

use egui::{Event, Id, Modifiers, Vec2};
use egui_listing::{
    BulkFailure, BulkKind, BulkOutcome, BulkStage, CopyFormat, KeyMap, LineBuilder, ListingConfig,
    ListingEvents, ListingSource, ListingState, ListingTheme, listing,
};
use egui_test_rig::{FrameOutput, Rig, ev};

struct TokenSource {
    text: String,
}

impl ListingSource for TokenSource {
    fn version(&self) -> u64 {
        1
    }
    fn line_count(&self) -> usize {
        100
    }
    fn find_by_address(&self, address: u64) -> Option<usize> {
        let index = usize::try_from(address.checked_sub(0x1000)?).ok()?;
        (index < 100).then_some(index)
    }
    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>) {
        out.address(0x1000 + index as u64);
        if index == 0 {
            out.address_ref(&self.text, 0x1005);
        } else {
            out.mnemonic("nop");
        }
    }
}

fn frame(
    rig: &Rig,
    source: &TokenSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    input: Vec<Event>,
) -> (ListingEvents, FrameOutput) {
    let mut events = ListingEvents::default();
    let output = rig.frame(input, |ui| {
        events = listing(
            ui,
            Id::unique("token-budget"),
            source,
            cfg,
            &ListingTheme::default(),
            &KeyMap::default(),
            state,
        );
    });
    (events, output)
}

fn open_menu(
    rig: &Rig,
    source: &TokenSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
) -> FrameOutput {
    state.hide_addr = true;
    state.hide_bytes = true;
    let (_, initial) = frame(rig, source, cfg, state, vec![]);
    let token = initial
        .text_hits()
        .into_iter()
        .find(|hit| hit.text.starts_with(&source.text))
        .expect("реальный видимый токен");
    frame(
        rig,
        source,
        cfg,
        state,
        ev::right_click(token.pos + Vec2::new(5.0, 5.0), Modifiers::NONE),
    );
    let mut menu = frame(rig, source, cfg, state, vec![]).1;
    for _ in 0..3 {
        menu = frame(rig, source, cfg, state, vec![]).1;
    }
    // Проверяем сами token actions, а не нижний пункт меню, который
    // прежние неограниченные кнопки могли вытеснить за пределы окна.
    let hits = menu.text_hits();
    assert!(hits.iter().any(|hit| hit.text.starts_with("Перейти  «")));
    assert!(hits.iter().any(|hit| hit.text.starts_with("Копировать «")));
    menu
}

#[test]
fn huge_unicode_token_menu_previews_are_bounded_and_link_target_is_preserved() {
    let rig = Rig::new([900.0, 600.0]);
    let source = TokenSource {
        text: "界😀я".repeat(100),
    };
    let cfg = ListingConfig::default();
    let mut state = ListingState::new();
    let menu = open_menu(&rig, &source, &cfg, &mut state);
    let hits = menu.text_hits();
    let labels: Vec<_> = hits
        .iter()
        .filter(|hit| hit.text.starts_with("Перейти  «") || hit.text.starts_with("Копировать «"))
        .collect();
    assert_eq!(labels.len(), 2, "проверяем обе отдельные кнопки");
    for label in &labels {
        assert_eq!(
            label.galley.rows.len(),
            1,
            "меню не растет по высоте от token"
        );
        assert!(
            label.galley.rect.width() <= 481.0,
            "текст укладывается в bounded кнопку"
        );
        let preview = label
            .text
            .split_once('«')
            .unwrap()
            .1
            .strip_suffix('»')
            .unwrap();
        assert!(
            preview.chars().count() <= 257,
            "неограниченный label: {} chars",
            preview.chars().count()
        );
        assert!(
            label.text.chars().count() <= 280,
            "добавлен только короткий caption"
        );
        assert!(label.text.contains('…'), "усечение обозначено явно");
        assert!(!label.text.contains(&source.text));
    }
    let follow = labels
        .iter()
        .find(|hit| hit.text.starts_with("Перейти  «"))
        .unwrap();
    let (clicked, _) = frame(
        &rig,
        &source,
        &cfg,
        &mut state,
        ev::click(follow.pos + Vec2::new(8.0, 6.0), Modifiers::NONE),
    );
    let (next, _) = frame(&rig, &source, &cfg, &mut state, vec![]);
    assert_eq!(clicked.navigated.or(next.navigated), Some(0x1005));
    assert_eq!(state.cursor_line(), Some(5), "preview не меняет LinkTarget");
}

fn assert_copy_limit(reason: BulkFailure) {
    let rig = Rig::new([900.0, 600.0]);
    let source = TokenSource {
        // Кнопка помещается в окно даже до исправления: RED доказывает
        // именно обход byte-бюджета, а не недоступность огромного меню.
        text: "界😀я".repeat(4),
    };
    let mut cfg = ListingConfig::default();
    match reason {
        BulkFailure::OutputLimit => cfg.bulk_limits.max_output_bytes = 16,
        BulkFailure::RowLimit => cfg.bulk_limits.bytes_per_frame = 16,
        _ => unreachable!(),
    }
    let mut state = ListingState::new();
    let menu = open_menu(&rig, &source, &cfg, &mut state);
    let button = menu
        .text_hits()
        .into_iter()
        .find(|hit| hit.text.starts_with("Копировать «"))
        .expect("действие копирования доступно");
    assert!(menu.copied_text().is_none());
    let (events, output) = frame(
        &rig,
        &source,
        &cfg,
        &mut state,
        ev::click(button.pos + Vec2::new(8.0, 6.0), Modifiers::NONE),
    );
    assert!(
        output.copied_text().is_none(),
        "отказ не публикует clipboard payload"
    );
    assert!(events.copied.is_none());
    assert_eq!(events.bulk_completed.len(), 1);
    let status = events.bulk_completed[0];
    assert_eq!(status.kind, BulkKind::Copy(CopyFormat::Code));
    assert_eq!(status.stage, BulkStage::Copy);
    assert_eq!(status.outcome, Some(BulkOutcome::Failed(reason)));
    assert_eq!(status.processed, 0);
    assert_eq!(state.bulk_status, Some(status));
    let (idle, output) = frame(&rig, &source, &cfg, &mut state, vec![]);
    assert!(
        idle.bulk_completed.is_empty(),
        "терминальное событие ровно одно"
    );
    assert!(idle.copied.is_none() && output.copied_text().is_none());
}

#[test]
fn token_copy_output_limit_refuses_without_touching_clipboard() {
    assert_copy_limit(BulkFailure::OutputLimit);
}

#[test]
fn token_copy_portion_limit_refuses_without_touching_clipboard() {
    assert_copy_limit(BulkFailure::RowLimit);
}

#[test]
fn ordinary_unicode_token_copy_is_exact_and_reports_one_completion() {
    let rig = Rig::new([900.0, 600.0]);
    let source = TokenSource {
        text: "символ_界😀".into(),
    };
    let cfg = ListingConfig::default();
    let mut state = ListingState::new();
    let menu = open_menu(&rig, &source, &cfg, &mut state);
    let button = menu
        .text_hits()
        .into_iter()
        .find(|hit| hit.text == format!("Копировать «{}»", source.text))
        .unwrap();
    let (events, output) = frame(
        &rig,
        &source,
        &cfg,
        &mut state,
        ev::click(button.pos + Vec2::new(8.0, 6.0), Modifiers::NONE),
    );
    assert_eq!(output.copied_text().as_deref(), Some(source.text.as_str()));
    assert_eq!(events.copied, Some(CopyFormat::Code));
    assert_eq!(events.bulk_completed.len(), 1);
    let status = events.bulk_completed[0];
    assert_eq!(status.kind, BulkKind::Copy(CopyFormat::Code));
    assert_eq!(status.outcome, Some(BulkOutcome::Completed));
    assert_eq!(status.processed, 1);
    assert_eq!(state.bulk_status, Some(status));
    let (idle, output) = frame(&rig, &source, &cfg, &mut state, vec![]);
    assert!(idle.bulk_completed.is_empty());
    assert!(idle.copied.is_none() && output.copied_text().is_none());
}
