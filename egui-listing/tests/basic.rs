//! Headless-тесты: виджет рендерится без паник на пустом и большом
//! источнике, кэширует только видимое, переносит курсор при смене версии.

use egui::{Event, Id, Key, Modifiers, Pos2, Vec2};
use egui_listing::{
    ArrowKind, JumpArrow, KeyMap, LineBuilder, LineKind, ListingConfig, ListingSource,
    ListingState, ListingTheme, SymbolId, listing,
};
use egui_test_rig::{FrameOutput, ModifierSync, Rig as TestRig, ev};

/// Синтетический источник: `n` строк, адрес = base + 4*i, каждая 10-я —
/// заголовок функции, каждая 5-я — jcc на +3.
struct Fake {
    n: usize,
    base: u64,
    version: u64,
    /// Сколько раз виджет спросил `build_line`.
    builds: std::cell::Cell<usize>,
    /// Строки помечаются `dim()` (проверка приглушения).
    dim: bool,
    /// Последнее окно, отданное в `line_arrows`.
    last_window: std::cell::RefCell<Option<egui_listing::VisibleLines>>,
    /// Строка 2 получает комментарий на 200 символов (для h-scroll).
    long_comment: bool,
}

/// Xrefs hooks считаем отдельно от Source rows; Pending не имеет права их вызвать.
struct ManagedXrefsSource {
    base: Fake,
    version: std::cell::Cell<u64>,
    availability: std::cell::Cell<egui_listing::XrefAvailability>,
    calls: std::cell::Cell<usize>,
    drift: std::cell::Cell<bool>,
}

impl ManagedXrefsSource {
    fn new(availability: egui_listing::XrefAvailability) -> Self {
        Self {
            base: Fake::new(100, 0x1000),
            version: std::cell::Cell::new(1),
            availability: std::cell::Cell::new(availability),
            calls: std::cell::Cell::new(0),
            drift: std::cell::Cell::new(false),
        }
    }
}

impl ListingSource for ManagedXrefsSource {
    fn line_count(&self) -> usize {
        self.base.n
    }
    fn version(&self) -> u64 {
        self.version.get()
    }
    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>) {
        self.base.build_line(index, out);
    }
    fn find_by_address(&self, address: u64) -> Option<usize> {
        self.base.find_by_address(address)
    }
    fn xrefs_availability(&self, _: u64) -> egui_listing::XrefAvailability {
        self.availability.get()
    }
    fn xrefs_to(&self, _: u64, _: &mut Vec<egui_listing::Xref>) {
        self.calls.set(self.calls.get() + 1);
        if self.drift.replace(false) {
            self.version.set(self.version.get() + 1);
        }
    }
    fn xrefs_from(&self, _: u64, _: &mut Vec<egui_listing::Xref>) {
        self.calls.set(self.calls.get() + 1);
    }
}

#[test]
fn managed_xrefs_show_loading_error_stale_and_authoritative_empty() {
    use egui_listing::{XrefAvailability, XrefReply, XrefStatus};
    let source = ManagedXrefsSource::new(XrefAvailability::Pending);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut state = ListingState::new();
    rig.frame(&source, &mut state, vec![]);
    state.goto_address(0x1014);
    rig.frame(&source, &mut state, vec![]);
    rig.rig
        .ctx()
        .memory_mut(|m| m.request_focus(Id::unique("t")));
    let events = rig
        .frame(&source, &mut state, key(Key::X, Modifiers::NONE))
        .0;
    assert_eq!(events.xrefs_shown, Some(0x1014));
    assert_eq!(events.xrefs_requested.len(), 1);
    let token = events.xrefs_requested[0].clone();
    assert_eq!(source.calls.get(), 0);
    assert_eq!(state.xrefs_status(), Some(&XrefStatus::Loading));
    for _ in 0..10 {
        let (events, _, texts) = rig.frame_full(&source, &mut state, vec![]);
        assert!(events.xrefs_requested.is_empty());
        assert!(texts.iter().any(|s| s.contains("Загрузка")), "{texts:?}");
        assert!(!texts.iter().any(|s| s.contains("никто не ссылается")));
        assert!(!texts.iter().any(|s| s.contains("строка никуда")));
    }
    state
        .apply_xrefs_reply(
            &token,
            source.version(),
            Err("worker unavailable\nretry".into()),
        )
        .unwrap();
    let (_, _, texts) = rig.frame_full(&source, &mut state, vec![]);
    assert!(texts.iter().any(|s| s.contains("Ошибка")));
    assert!(!texts.iter().any(|s| s.contains("никто не ссылается")));

    // Настоящая кнопка Refresh создаёт ровно новый request, без закрытия панели.
    rig.frame(&source, &mut state, vec![]);
    let (_, out) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    let refresh_pos = out
        .galleys()
        .into_iter()
        .find(|(_, galley)| galley.text() == "Обновить ссылки")
        .unwrap()
        .0
        + Vec2::new(6.0, 6.0);
    let area_before = rig
        .rig
        .ctx()
        .memory(|m| m.area_rect(Id::unique("t").with("xrefs")))
        .unwrap();
    let events = rig.frame(&source, &mut state, click(refresh_pos)).0;
    assert_eq!(events.xrefs_requested.len(), 1);
    let retry = events.xrefs_requested[0].clone();
    assert_ne!(retry, token);
    assert!(
        state
            .apply_xrefs_reply(
                &token,
                source.version(),
                Ok(XrefReply {
                    to: vec![],
                    from: vec![]
                })
            )
            .is_err()
    );
    state
        .apply_xrefs_reply(
            &retry,
            source.version(),
            Ok(XrefReply {
                to: vec![],
                from: vec![],
            }),
        )
        .unwrap();
    let (_, _, texts) = rig.frame_full(&source, &mut state, vec![]);
    assert_eq!(state.xrefs_status(), Some(&XrefStatus::Ready));
    assert!(texts.iter().any(|s| s.contains("никто не ссылается")));
    assert!(texts.iter().any(|s| s.contains("строка никуда")));
    assert!(
        state.xrefs_popup().unwrap().from.is_empty(),
        "Ready empty не получает jz fallback"
    );
    let area_after = rig
        .rig
        .ctx()
        .memory(|m| m.area_rect(Id::unique("t").with("xrefs")))
        .unwrap();
    assert_eq!(area_before.min, area_after.min);
    source.version.set(9);
    let (events, _, texts) = rig.frame_full(&source, &mut state, vec![]);
    assert!(events.xrefs_requested.is_empty());
    assert_eq!(state.xrefs_status(), Some(&XrefStatus::Stale));
    assert!(texts.iter().any(|s| s.contains("устарели")));
    assert!(!texts.iter().any(|s| s.contains("никто не ссылается")));
    assert_eq!(source.calls.get(), 0);
    rig.frame(&source, &mut state, key(Key::Escape, Modifiers::NONE));
    assert!(state.xrefs_popup().is_none());
    assert!(state.xrefs_status().is_none());
    assert!(
        state
            .apply_xrefs_reply(
                &retry,
                9,
                Ok(XrefReply {
                    to: vec![],
                    from: vec![]
                })
            )
            .is_err()
    );
}

#[test]
fn synchronous_xrefs_ready_empty_and_version_drift() {
    use egui_listing::{XrefAvailability, XrefStatus};
    {
        let source = ManagedXrefsSource::new(XrefAvailability::Ready);
        let rig = Rig::new(Vec2::new(900.0, 600.0));
        let mut state = ListingState::new();
        rig.frame(&source, &mut state, vec![]);
        state.goto_address(0x1014);
        rig.frame(&source, &mut state, vec![]);
        rig.rig
            .ctx()
            .memory_mut(|m| m.request_focus(Id::unique("t")));
        let events = rig
            .frame(&source, &mut state, key(Key::X, Modifiers::NONE))
            .0;
        assert!(events.xrefs_requested.is_empty());
        assert_eq!(source.calls.get(), 2);
        assert!(
            state.xrefs_popup().unwrap().from.is_empty(),
            "Ready: пустой хук — ссылок нет, без fallback по токенам"
        );
        assert_eq!(state.xrefs_status(), Some(&XrefStatus::Ready));
        rig.frame(&source, &mut state, key(Key::X, Modifiers::NONE));
        assert!(state.xrefs_popup().is_none());
        assert!(state.xrefs_status().is_none());
        source.drift.set(true);
        rig.frame(&source, &mut state, key(Key::X, Modifiers::NONE));
        assert_eq!(state.xrefs_status(), Some(&XrefStatus::Stale));
        assert!(state.xrefs_request().is_none());
        let calls = source.calls.get();
        for _ in 0..10 {
            rig.frame(&source, &mut state, vec![]);
        }
        assert_eq!(calls, source.calls.get());
    }
}

#[test]
fn managed_xrefs_refresh_preserves_deep_scroll_and_shrinking_reply_clamps() {
    use egui_listing::{XrefAvailability, XrefKind, XrefReply};
    let source = ManagedXrefsSource::new(XrefAvailability::Pending);
    let rig = Rig::new(Vec2::new(1100.0, 700.0));
    let mut state = ListingState::new();
    let reply = |count: usize| XrefReply {
        to: (0..count)
            .map(|i| egui_listing::Xref {
                addr: 0x1000 + i as u64 * 4,
                kind: XrefKind::Jump,
                label: format!("MANAGED_ROW_{i:06}").into(),
            })
            .collect(),
        from: vec![],
    };
    let token = state
        .begin_xrefs_request(0x1000, "scroll".into(), 1)
        .unwrap();
    state.apply_xrefs_reply(&token, 1, Ok(reply(1000))).unwrap();
    for _ in 0..4 {
        rig.frame(&source, &mut state, vec![]);
    }
    let (_, out) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    let pointer = out
        .text_hits()
        .into_iter()
        .find(|hit| hit.text.contains("MANAGED_ROW_"))
        .unwrap()
        .clip
        .center();
    rig.frame(
        &source,
        &mut state,
        vec![
            Event::PointerMoved(pointer),
            Event::MouseWheel {
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -1_000_000_000.0),
                modifiers: Modifiers::NONE,
            },
        ],
    );
    for _ in 0..120 {
        rig.frame(&source, &mut state, vec![]);
    }
    let (_, out) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    let mut before: Vec<_> = out
        .texts()
        .into_iter()
        .filter(|text| text.contains("MANAGED_ROW_"))
        .collect();
    // Hover может дополнительно нарисовать полную подпись в tooltip.
    before.sort();
    before.dedup();
    assert!(
        before
            .iter()
            .any(|text| text.contains("MANAGED_ROW_000999")),
        "{before:?}"
    );
    let refresh_pos = out
        .galleys()
        .into_iter()
        .find(|(_, galley)| galley.text() == "Обновить ссылки")
        .unwrap()
        .0
        + Vec2::new(6.0, 6.0);
    let events = rig.frame(&source, &mut state, click(refresh_pos)).0;
    assert_eq!(events.xrefs_requested.len(), 1);
    let token = events.xrefs_requested[0].clone();
    state.apply_xrefs_reply(&token, 1, Ok(reply(1000))).unwrap();
    let (_, _, texts) = rig.frame_full(&source, &mut state, vec![]);
    let mut after: Vec<_> = texts
        .into_iter()
        .filter(|text| text.contains("MANAGED_ROW_"))
        .collect();
    after.sort();
    after.dedup();
    assert_eq!(after, before, "same address/rows не сбрасывают scroll");
    let token = state.refresh_xrefs_request(1).unwrap();
    state.apply_xrefs_reply(&token, 1, Ok(reply(3))).unwrap();
    for _ in 0..4 {
        rig.frame(&source, &mut state, vec![]);
    }
    let (_, _, texts) = rig.frame_full(&source, &mut state, vec![]);
    assert!(
        texts.iter().any(|text| text.contains("MANAGED_ROW_000002")),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text.contains("MANAGED_ROW_000999")));
    assert_eq!(source.calls.get(), 0);
}

struct AnnotationSource {
    text: String,
    tag: String,
    duplicate: bool,
    version: u64,
    kind: LineKind,
}

impl ListingSource for AnnotationSource {
    fn find_by_address(&self, address: u64) -> Option<usize> {
        let index = usize::try_from(address.checked_sub(0x4000)?).ok()?;
        (index < if self.duplicate { 2 } else { 3 }).then_some(index)
    }
    fn line_count(&self) -> usize {
        3
    }
    fn version(&self) -> u64 {
        self.version
    }
    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>) {
        out.address(
            0x4000
                + if self.duplicate {
                    (index % 2) as u64
                } else {
                    index as u64
                },
        )
        .kind(self.kind);
        if index == 0 {
            out.block_start();
        }
        if self.kind == LineKind::Comment {
            out.comment(&self.text);
        } else if !self.text.is_empty() {
            out.plain(&self.text);
        }
    }
    fn line_tag(&self, _: &egui_listing::LineContext<'_>) -> Option<egui_listing::LineTag> {
        Some(egui_listing::LineTag {
            text: self.tag.clone().into(),
            kind: egui_listing::TagKind::Info,
        })
    }
}

#[test]
fn sticky_hidden_mark_pills_do_not_suppress_lower_visible_duplicate_address() {
    struct StickySource {
        wrapped: bool,
    }
    impl ListingSource for StickySource {
        fn line_count(&self) -> usize {
            100
        }
        fn version(&self) -> u64 {
            1
        }
        fn find_by_address(&self, address: u64) -> Option<usize> {
            match address {
                0x4000 => Some(1),
                0x4001 => Some(2),
                _ => None,
            }
        }
        fn function_header_line(&self, _: usize) -> Option<usize> {
            Some(0)
        }
        fn build_line(&self, index: usize, out: &mut LineBuilder<'_>) {
            out.address(match index {
                1 | 3 => 0x4000,
                2 => 0x4001,
                _ => 0x5000 + index as u64,
            });
            match index {
                0 => {
                    out.kind(LineKind::FunctionHeader).plain("STICKY_HEADER");
                }
                1 if self.wrapped => {
                    out.kind(LineKind::Comment)
                        .comment(&"WRAPPED_A_LONG_WORD ".repeat(20));
                }
                1 => {
                    out.plain("HIDDEN_A");
                }
                2 => {
                    out.plain("BETWEEN_B");
                }
                3 => {
                    out.plain("LOWER_VISIBLE_A");
                }
                _ => {
                    out.plain("OTHER_ROW");
                }
            }
        }
    }
    for wrapped in [false, true] {
        let source = StickySource { wrapped };
        let mut rig = Rig::new(Vec2::new(600.0, 800.0));
        rig.cfg.sticky_header = true;
        rig.cfg.snap_scroll = false;
        rig.cfg.wrap_comments = true;
        let mut state = ListingState::new();
        state.hide_addr = true;
        state.hide_bytes = true;
        let color = egui::Color32::from_rgb(201, 89, 73);
        state.marks.set(
            0x4000,
            egui_listing::Mark {
                color,
                label: "VISIBLE_PILL_A".into(),
            },
        );
        let (_, initial) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
        if wrapped {
            let (_, code) = state.visible_line(1).unwrap();
            assert!(code.is_wrapped());
            assert!(code.text.lines().count() >= 3);
            let initial_pill = initial
                .rects_with_fill(color)
                .into_iter()
                .map(|shape| shape.rect)
                .find(|rect| rect.width() > 3.0)
                .expect("wrapped fixture must have a usable annotation tail");
            assert!(
                initial_pill.top() < 3.0 * rig.cfg.row_height(rig.cfg.font_size),
                "initial pill must belong to the first A, not the lower duplicate"
            );
        }
        state.scroll_row = 1.5;
        let (_, out) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
        assert_eq!(state.scroll_row, 1.5, "fixture must allow real scrolling");
        let pills: Vec<_> = out
            .rects_with_fill(color)
            .into_iter()
            .map(|shape| shape.rect)
            .filter(|rect| rect.width() > 3.0)
            .collect();
        assert_eq!(pills.len(), 1, "wrapped={wrapped}");
        let lower = out
            .text_hits()
            .into_iter()
            .find(|hit| hit.text == "LOWER_VISIBLE_A")
            .unwrap();
        let lower_center = lower.pos.y + lower.galley.rect.center().y;
        let header = out
            .text_hits()
            .into_iter()
            .find(|hit| hit.text == "STICKY_HEADER")
            .expect("fixture must paint the actual sticky header");
        assert!(
            lower.clip.top() >= header.pos.y + header.galley.rect.bottom(),
            "row clip must exclude the sticky header glyphs"
        );
        assert!(
            (pills[0].center().y - lower_center).abs() < rig.cfg.row_height(rig.cfg.font_size),
            "pill must belong to the lower visible A, wrapped={wrapped}"
        );
        let pill_text = out
            .text_hits()
            .into_iter()
            .find(|hit| hit.text == "VISIBLE_PILL_A")
            .unwrap();
        assert!(pill_text.clip.contains_rect(pills[0]));
        assert!(rig.rig.screen_rect().contains_rect(pills[0]));
        assert!(
            pills[0].top() >= pill_text.clip.top(),
            "pill stays below the sticky-covered region"
        );
    }
}

#[test]
fn annotations_use_free_tail_single_line_clips_width_keys_and_original_hover() {
    let mut source = AnnotationSource {
        text: "CODE".into(),
        tag: "TAG\nDETAIL".into(),
        duplicate: true,
        version: 1,
        kind: LineKind::Instruction,
    };
    let mut rig = Rig::new(Vec2::new(1200.0, 350.0));
    rig.rig = rig.rig.dt(0.1);
    rig.cfg.tooltip_delay = 0.0;
    let mut state = ListingState::new();
    state.hide_addr = true;
    state.hide_bytes = true;
    let color = egui::Color32::from_rgb(230, 100, 80);
    let label = "MARK_я界\n\t".repeat(300);
    state.marks.set(
        0x4000,
        egui_listing::Mark {
            color,
            label: label.clone().into(),
        },
    );
    state.marks.set(
        0x4001,
        egui_listing::Mark {
            color: egui::Color32::BLUE,
            label: "OTHER".into(),
        },
    );
    let (_, out) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    let pills: Vec<_> = out
        .rects_with_fill(color)
        .into_iter()
        .map(|shape| shape.rect)
        .filter(|rect| rect.width() > 3.0)
        .collect();
    assert_eq!(pills.len(), 1, "duplicate address paints one pill");
    let hit = out
        .text_hits()
        .into_iter()
        .find(|hit| hit.text.starts_with("MARK_"))
        .unwrap();
    assert!(hit.galley.elided);
    assert_eq!(hit.galley.rows.len(), 1);
    assert!(hit.text.chars().count() <= 257);
    assert!(!hit.text.chars().any(char::is_control));
    assert_eq!(hit.color, egui_mods_core::color::contrast_ink(color));
    let code = out
        .text_hits()
        .into_iter()
        .find(|hit| hit.text == "CODE")
        .unwrap();
    let code_right = code.pos.x + code.galley.rect.right();
    assert!(pills[0].left() >= code_right + 16.0);
    assert!(rig.rig.screen_rect().contains_rect(pills[0]));
    assert!(hit.clip.contains_rect(pills[0]));
    let old_galley = hit.galley.clone();
    rig.rig = rig.rig.resized([320.0, 350.0]);
    rig.size.x = 320.0;
    let (_, small) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    let small_hit = small
        .text_hits()
        .into_iter()
        .find(|hit| hit.text.starts_with("MARK_"))
        .unwrap();
    assert!(
        !std::sync::Arc::ptr_eq(&old_galley, &small_hit.galley),
        "available width is part of the cache key"
    );
    let pill = small
        .rects_with_fill(color)
        .into_iter()
        .map(|shape| shape.rect)
        .find(|rect| rect.width() > 3.0)
        .unwrap();
    assert!(rig.rig.screen_rect().contains_rect(pill));
    let _ = rig.frame_out(
        Id::unique("t"),
        &source,
        &mut state,
        vec![Event::PointerMoved(pill.center())],
    );
    for _ in 0..3 {
        rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    }
    let (_, hover) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    assert!(
        hover.has_text(&label),
        "hover retains the complete original"
    );

    source.text = "LONG_CODE_".repeat(300);
    source.version += 1;
    let (_, full) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    assert!(
        full.rects_with_fill(color)
            .into_iter()
            .map(|shape| shape.rect)
            .all(|rect| rect.width() <= 3.0),
        "no free tail must omit pill"
    );
    let _ = rig.frame_out(
        Id::unique("t"),
        &source,
        &mut state,
        vec![Event::PointerMoved(Pos2::new(
            1.5,
            rig.cfg.row_height(rig.cfg.font_size) * 0.5,
        ))],
    );
    for _ in 0..3 {
        rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    }
    let (_, hover) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    assert!(
        hover.has_text(&label),
        "omitted pill is still inspectable at mark edge"
    );
    state.scroll_x = 10000.0;
    let (_, scrolled) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    for rect in scrolled
        .rects_with_fill(color)
        .into_iter()
        .map(|shape| shape.rect)
        .filter(|rect| rect.width() > 3.0)
    {
        assert!(rig.rig.screen_rect().contains_rect(rect));
    }
    source.kind = LineKind::Comment;
    source.text = "wrapped comment ".repeat(200);
    source.version += 1;
    rig.cfg.wrap_comments = true;
    state.scroll_x = 0.0;
    let (_, wrapped) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    assert!(state.visible_line(0).unwrap().1.is_wrapped());
    let wrapped_code = wrapped
        .text_hits()
        .into_iter()
        .find(|hit| hit.text.contains("wrapped comment"))
        .unwrap();
    assert!(wrapped_code.galley.rows.len() > 1);
    let wrapped_code_right = wrapped_code.pos.x + wrapped_code.galley.rect.right();
    let wrapped_pills: Vec<_> = wrapped
        .rects_with_fill(color)
        .into_iter()
        .map(|shape| shape.rect)
        .filter(|rect| rect.width() > 3.0)
        .collect();
    // Перенос слов оставляет свободный хвост; пилюля может быть безопасно видна.
    assert!(
        !wrapped_pills.is_empty(),
        "fixture has a usable tail after wrapped code"
    );
    for pill in wrapped_pills {
        assert!(pill.left() >= wrapped_code_right + 16.0);
        assert!(wrapped_code.clip.contains_rect(pill));
        assert!(rig.rig.screen_rect().contains_rect(pill));
        let preview = wrapped
            .text_hits()
            .into_iter()
            .find(|hit| hit.text.starts_with("MARK_") && pill.contains(hit.pos))
            .unwrap();
        assert_eq!(preview.galley.rows.len(), 1);
        assert!(preview.text.chars().count() <= 257);
    }
    // Когда tag не влез, его оригинал доступен в правой ячейке гаттера.
    let dot = wrapped
        .flat()
        .into_iter()
        .find_map(|shape| match shape {
            egui::Shape::Circle(circle) if circle.fill == rig.theme.tag => Some(circle.center),
            _ => None,
        })
        .unwrap();
    let _ = rig.frame_out(
        Id::unique("t"),
        &source,
        &mut state,
        vec![Event::PointerMoved(dot)],
    );
    for _ in 0..3 {
        rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    }
    let (_, tag_hover) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    assert!(tag_hover.has_text(&source.tag));
    source.kind = LineKind::Instruction;
    source.text.clear();
    source.version += 1;
    state.scroll_x = 0.0;
    let (_, empty) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    assert!(
        empty
            .rects_with_fill(color)
            .into_iter()
            .map(|shape| shape.rect)
            .any(|rect| rect.width() > 3.0),
        "empty code still has an annotation tail"
    );
}

#[test]
fn tag_annotations_are_single_line_and_never_cover_code_or_marker_pill() {
    let source = AnnotationSource {
        text: "CODE".into(),
        tag: "TAG\nDETAIL\t界".into(),
        duplicate: false,
        version: 1,
        kind: LineKind::Instruction,
    };
    let mut rig = Rig::new(Vec2::new(1200.0, 350.0));
    rig.rig = rig.rig.dt(0.1);
    rig.cfg.tooltip_delay = 0.0;
    let mut state = ListingState::new();
    state.hide_addr = true;
    state.hide_bytes = true;
    let mark_color = egui::Color32::from_rgb(70, 170, 110);
    state.marks.set(
        0x4000,
        egui_listing::Mark {
            color: mark_color,
            label: "MARK".into(),
        },
    );
    let (_, out) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    let hits = out.text_hits();
    let tag = hits.iter().find(|hit| hit.text.starts_with("TAG")).unwrap();
    let code = hits.iter().find(|hit| hit.text == "CODE").unwrap();
    let pill = out
        .rects_with_fill(mark_color)
        .into_iter()
        .map(|shape| shape.rect)
        .find(|rect| rect.width() > 3.0)
        .unwrap();
    assert_eq!(tag.galley.rows.len(), 1);
    assert_eq!(tag.text, "TAG DETAIL 界");
    assert!(tag.pos.x >= code.pos.x + code.galley.rect.right() + 16.0);
    let tag_bounds = tag
        .galley
        .rect
        .translate(tag.pos.to_vec2())
        .intersect(tag.clip);
    assert!(tag_bounds.right() <= pill.left() - 8.0);
    let _ = rig.frame_out(
        Id::unique("t"),
        &source,
        &mut state,
        vec![Event::PointerMoved(tag_bounds.center())],
    );
    for _ in 0..3 {
        rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    }
    let (_, hover) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    assert!(hover.has_text(&source.tag));
}

#[test]
fn annotation_text_contrast_accounts_for_alpha_and_all_row_background_layers() {
    use egui_mods_core::color::{AA_TEXT, contrast_ink, contrast_ratio, readable_on};
    let source = AnnotationSource {
        text: "CODE".into(),
        tag: String::new(),
        duplicate: false,
        version: 1,
        kind: LineKind::Instruction,
    };
    for alpha in [0, 110, 255] {
        for (cursor, selected) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut rig = Rig::new(Vec2::new(900.0, 350.0));
            rig.theme.bg = egui::Color32::from_gray(120);
            rig.theme.block_alt = egui::Color32::from_rgba_unmultiplied(10, 60, 220, 24);
            let mut state = ListingState::new();
            state.hide_addr = true;
            state.hide_bytes = true;
            let color = if alpha == 255 {
                egui::Color32::from_gray(120)
            } else {
                egui::Color32::from_rgba_unmultiplied(240, 70, 110, alpha)
            };
            state.marks.set(
                0x4000,
                egui_listing::Mark {
                    color,
                    label: "ALPHA".into(),
                },
            );
            if cursor {
                state.cursor = Some(egui_listing::Cursor {
                    line: 0,
                    address: Some(0x4000),
                });
            }
            if selected {
                state.selection.replace_range(0..1);
            }
            let (_, out) = rig.frame_out(
                Id::unique("t"),
                &source,
                &mut state,
                vec![Event::PointerMoved(Pos2::new(
                    100.0,
                    rig.cfg.row_height(rig.cfg.font_size) * 0.5,
                ))],
            );
            let hit = out
                .text_hits()
                .into_iter()
                .find(|hit| hit.text == "ALPHA")
                .unwrap();
            let mut surface = rig.theme.bg.blend(rig.theme.block_alt).blend(
                egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 44),
            );
            if !selected {
                surface = surface.blend(rig.theme.hover);
            }
            if cursor {
                surface = surface.blend(rig.theme.cursor_line);
            }
            if selected {
                surface = surface.blend(rig.theme.selection);
            }
            surface = surface.blend(color);
            let expected = readable_on(
                surface,
                contrast_ink(surface),
                AA_TEXT,
                egui::Color32::BLACK,
                egui::Color32::WHITE,
            );
            assert_eq!(
                hit.color, expected,
                "alpha={alpha}, cursor={cursor}, selected={selected}"
            );
            assert!(
                contrast_ratio(hit.color, surface) >= AA_TEXT,
                "opaque theme background must meet AA"
            );
        }
    }
}

impl Fake {
    fn new(n: usize, base: u64) -> Self {
        Self {
            n,
            base,
            version: 1,
            long_comment: false,
            builds: std::cell::Cell::new(0),
            dim: false,
            last_window: std::cell::RefCell::new(None),
        }
    }
}

impl ListingSource for Fake {
    fn line_count(&self) -> usize {
        self.n
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        self.builds.set(self.builds.get() + 1);
        let addr = self.base + (i as u64) * 4;
        if self.dim {
            out.dim();
        }
        out.address(addr)
            .segment(".text")
            .bytes(&[0x90, 0x90, 0x90, 0x90]);
        if i.is_multiple_of(10) {
            out.kind(LineKind::FunctionHeader)
                .label(&format!("sub_{addr:X}"), SymbolId(i as u64))
                .keyword(" proc near")
                .block_start();
        } else if i.is_multiple_of(5) {
            out.mnemonic("jz")
                .address_ref(&format!("loc_{:X}", addr + 12), addr + 12);
        } else if self.long_comment && i == 2 {
            out.mnemonic("mov")
                .register("rax")
                .punct(", ")
                .register("rbx")
                .comment(&"long ".repeat(40));
        } else {
            out.mnemonic("mov")
                .register("rax")
                .punct(", ")
                .register("rbx")
                .comment("x");
        }
    }
    fn find_by_address(&self, addr: u64) -> Option<usize> {
        let off = addr.checked_sub(self.base)?;
        let i = (off / 4) as usize;
        (i < self.n).then_some(i)
    }
    fn version(&self) -> u64 {
        self.version
    }
    fn line_arrows(&self, visible: &egui_listing::VisibleLines, out: &mut Vec<JumpArrow>) {
        *self.last_window.borrow_mut() = Some(visible.clone());
        for i in visible.lines.clone() {
            if i.is_multiple_of(5) && !i.is_multiple_of(10) && i + 3 < self.n {
                out.push(JumpArrow {
                    from_line: i,
                    to_line: i + 3,
                    kind: ArrowKind::Conditional,
                });
            }
        }
    }
    fn function_header_line(&self, line: usize) -> Option<usize> {
        Some(line - line % 10)
    }
    fn xrefs_from(&self, addr: u64, out: &mut Vec<egui_listing::Xref>) {
        // Исходящая ссылка `jz`-строк (каждая пятая, кроме заголовков).
        let Some(i) = self.find_by_address(addr) else {
            return;
        };
        if i.is_multiple_of(5) && !i.is_multiple_of(10) {
            out.push(egui_listing::Xref {
                addr: addr + 12,
                kind: egui_listing::XrefKind::Jump,
                label: format!("loc_{:X}", addr + 12).into(),
            });
        }
    }
}

/// Стенд: `egui_test_rig::Rig` (часы 1/60 с, `ModifiersChanged` из первой
/// клавиши кадра — как у настоящего бэкенда) + конфиг листинга. Возвращает
/// команды платформы (в т.ч. `CopyText`).
struct Rig {
    rig: TestRig,
    size: Vec2,
    cfg: ListingConfig,
    theme: ListingTheme,
    keymap: KeyMap,
    /// Чекбокс над листингом — имитация тулбара приложения.
    toolbar: bool,
    toolbar_flag: std::cell::Cell<bool>,
    /// Внешнее текстовое поле до/после листинга для проверки передачи фокуса.
    external_before: Option<bool>,
    external_text: std::cell::RefCell<String>,
    external_rect: std::cell::Cell<Option<egui::Rect>>,
}

/// Высота имитации тулбара (checkbox + отступы).
const TOOLBAR_H: f32 = 30.0;

impl Rig {
    fn new(size: Vec2) -> Self {
        Self {
            rig: TestRig::new(size).sync_modifiers(ModifierSync::FromKeys),
            size,
            // Редактирование — opt-in; большинство тестов этого файла его используют.
            cfg: ListingConfig {
                editable: true,
                ..ListingConfig::default()
            },
            theme: ListingTheme::default(),
            keymap: KeyMap::default(),
            toolbar: false,
            toolbar_flag: std::cell::Cell::new(false),
            external_before: None,
            external_text: Default::default(),
            external_rect: Default::default(),
        }
    }

    /// Кадр листинга с id `id`: (тулбар) + `listing`.
    fn frame_out<S: ListingSource>(
        &self,
        id: Id,
        src: &S,
        state: &mut ListingState,
        events: Vec<Event>,
    ) -> (egui_listing::ListingEvents, FrameOutput) {
        let mut ev = egui_listing::ListingEvents::default();
        let out = self.rig.frame(events, |ui| {
            if self.toolbar {
                let mut f = self.toolbar_flag.get();
                ui.allocate_ui(Vec2::new(self.size.x, TOOLBAR_H), |ui| {
                    ui.checkbox(&mut f, "toolbar");
                });
                self.toolbar_flag.set(f);
            }
            if self.external_before == Some(true) {
                self.external_field(ui);
            }
            if self.external_before == Some(false) {
                ui.allocate_ui(Vec2::new(self.size.x, self.size.y - TOOLBAR_H), |ui| {
                    ev = listing(ui, id, src, &self.cfg, &self.theme, &self.keymap, state);
                });
                self.external_field(ui);
            } else {
                ev = listing(ui, id, src, &self.cfg, &self.theme, &self.keymap, state);
            }
        });
        (ev, out)
    }

    fn external_field(&self, ui: &mut egui::Ui) {
        let mut text = self.external_text.borrow_mut();
        let response = ui.add(
            egui::TextEdit::singleline(&mut *text)
                .id(Id::unique("external-field"))
                .desired_width(300.0),
        );
        self.external_rect.set(Some(response.rect));
    }

    fn frame<S: ListingSource>(
        &self,
        src: &S,
        state: &mut ListingState,
        events: Vec<Event>,
    ) -> (egui_listing::ListingEvents, Vec<egui::OutputCommand>) {
        let (ev, out) = self.frame_out(Id::unique("t"), src, state, events);
        (ev, out.platform_output.commands)
    }

    /// Как `frame`, но ещё и все тексты кадра (для проверки, что popup
    /// реально нарисован).
    fn frame_full<S: ListingSource>(
        &self,
        src: &S,
        state: &mut ListingState,
        events: Vec<Event>,
    ) -> (
        egui_listing::ListingEvents,
        Vec<egui::OutputCommand>,
        Vec<String>,
    ) {
        let (ev, out) = self.frame_out(Id::unique("t"), src, state, events);
        let texts = out.texts();
        (ev, out.platform_output.commands, texts)
    }

    /// Семантические copy-тесты ожидают terminal output, а не длительность
    /// scheduler slice на нагруженном хосте. Budget/cancel проверяют frame отдельно.
    fn copy_frame<S: ListingSource>(
        &self,
        src: &S,
        state: &mut ListingState,
        events: Vec<Event>,
    ) -> (egui_listing::ListingEvents, Vec<egui::OutputCommand>) {
        let mut frame = self.frame(src, state, events);
        for continuation in 0..=128 {
            if frame
                .1
                .iter()
                .any(|command| matches!(command, egui::OutputCommand::CopyText(_)))
            {
                return frame;
            }
            assert!(
                state
                    .bulk_status
                    .is_some_and(|status| status.outcome.is_none()),
                "copy did not start or failed: {:?}",
                state.bulk_status
            );
            if continuation == 128 {
                break;
            }
            frame = self.frame(src, state, vec![]);
        }
        panic!(
            "copy did not complete after 128 frames: {:?}",
            state.bulk_status
        );
    }

    /// Кадр + все текстовые галлеи с позициями (для проверки раскладки).
    fn frame_galleys<S: ListingSource>(
        &self,
        src: &S,
        state: &mut ListingState,
        events: Vec<Event>,
    ) -> (
        egui_listing::ListingEvents,
        Vec<(Pos2, std::sync::Arc<egui::Galley>)>,
    ) {
        let (ev, out) = self.frame_out(Id::unique("t"), src, state, events);
        (ev, out.galleys())
    }
}

fn copied_text(cmds: &[egui::OutputCommand]) -> String {
    cmds.iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .expect("CopyText")
}

#[test]
fn navigation_panels_virtualize_large_lists_and_keep_single_line_previews() {
    for count in [1_000, 100_000] {
        for panel in 0..3 {
            let source = Fake::new(count, 0x1000);
            let rig = Rig::new(Vec2::new(900.0, 600.0));
            if count == 100_000 {
                let mut style = (*rig.rig.ctx().style_of(egui::Theme::Dark)).clone();
                style.spacing.interact_size.y = 32.0;
                style
                    .text_styles
                    .insert(egui::TextStyle::Monospace, egui::FontId::monospace(24.0));
                rig.rig.ctx().set_style_of(egui::Theme::Dark, style.clone());
                rig.rig.ctx().set_style_of(egui::Theme::Light, style);
            }
            let mut state = ListingState::new();
            for i in 0..count {
                let addr = 0x1000 + 4 * i as u64;
                let label = format!("PANEL_ROW_{i:06}\nЮникод\t{}", "длинный ".repeat(12));
                match panel {
                    0 => state.marks.set(
                        addr,
                        egui_listing::Mark {
                            color: egui::Color32::YELLOW,
                            label: label.into(),
                        },
                    ),
                    1 => {
                        state.bookmarks.toggle(addr, &label);
                    }
                    _ => {}
                }
            }
            match panel {
                0 => state.mark_list_popup = true,
                1 => state.bookmark_popup = true,
                _ => state.set_xrefs_ready(
                    egui_listing::XrefPopup {
                        addr: 0x1000,
                        title: String::new(),
                        to: (0..count)
                            .map(|i| egui_listing::Xref {
                                addr: 0x1000 + 4 * i as u64,
                                kind: egui_listing::XrefKind::Call,
                                label: format!("PANEL_ROW_{i:06}\nЮникод").into(),
                            })
                            .collect(),
                        from: (0..count)
                            .map(|i| egui_listing::Xref {
                                addr: 0x1000 + 4 * i as u64,
                                kind: egui_listing::XrefKind::Read,
                                label: format!("PANEL_ROW_{i:06}\nЮникод").into(),
                            })
                            .collect(),
                    },
                    source.version(),
                ),
            }
            for _ in 0..3 {
                rig.frame(&source, &mut state, vec![]);
            }
            let (_, output) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
            let panel_rect = rig.rig.ctx().memory(|memory| {
                memory
                    .area_rect(Id::unique("t").with(["marks", "bookmarks", "xrefs"][panel]))
                    .expect("открытая навигационная панель")
            });
            let rows: Vec<_> = output
                .text_hits()
                .into_iter()
                .filter(|hit| {
                    // Подписи меток основного listing тоже могут лежать справа;
                    // считаем только физически видимые строки самой панели.
                    hit.text.contains("PANEL_ROW_")
                        && hit.clip.is_positive()
                        && panel_rect.contains_rect(hit.clip)
                })
                .collect();
            assert!(!rows.is_empty(), "panel {panel}");
            assert!(
                rows.len() <= 24,
                "panel {panel}: {} painted rows",
                rows.len()
            );
            for row in &rows {
                assert_eq!(row.galley.rows.len(), 1);
                assert!(!row.text.contains(['\n', '\t']));
            }
            // Настоящее колесо внутри панели: выборка должна уйти далеко
            // от начала, сохраняя ограниченное число нарисованных строк.
            let pointer = rows[0].clip.center();
            rig.frame(
                &source,
                &mut state,
                vec![
                    Event::PointerMoved(pointer),
                    Event::MouseWheel {
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        unit: egui::MouseWheelUnit::Point,
                        delta: Vec2::new(0.0, -1_000_000_000.0),
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
            for _ in 0..120 {
                rig.frame(&source, &mut state, vec![]);
            }
            let (_, output) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
            let panel_rect = rig.rig.ctx().memory(|memory| {
                memory
                    .area_rect(Id::unique("t").with(["marks", "bookmarks", "xrefs"][panel]))
                    .expect("открытая навигационная панель")
            });
            let rows: Vec<_> = output
                .text_hits()
                .into_iter()
                .filter(|hit| {
                    // Подписи меток основного listing тоже могут лежать справа;
                    // считаем только физически видимые строки самой панели.
                    hit.text.contains("PANEL_ROW_")
                        && hit.clip.is_positive()
                        && panel_rect.contains_rect(hit.clip)
                })
                .collect();
            assert!(!rows.is_empty());
            assert!(rows.len() <= 24);
            assert!(
                rows.iter()
                    .any(|row| row.text.contains(&format!("PANEL_ROW_{:06}", count - 1)))
            );
            assert!(
                rows.iter()
                    .all(|row| !row.text.contains("PANEL_ROW_000000"))
            );
            let row = rows
                .iter()
                .find(|row| row.clip.contains(row.pos + Vec2::new(8.0, 7.0)))
                .unwrap();
            let marker = row.text.find("PANEL_ROW_").unwrap() + "PANEL_ROW_".len();
            let expected = row.text[marker..marker + 6].parse::<usize>().unwrap();
            rig.frame(&source, &mut state, click(row.pos + Vec2::new(8.0, 7.0)));
            rig.frame(&source, &mut state, vec![]);
            assert_eq!(state.cursor_line(), Some(expected), "panel {panel}");
            assert!(state.panel_open());
            if panel == 1 {
                let (_, output) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
                let row = output
                    .text_hits()
                    .into_iter()
                    .find(|row| {
                        row.text.contains(&format!("PANEL_ROW_{expected:06}"))
                            && row.clip.is_positive()
                            && panel_rect.contains_rect(row.clip)
                    })
                    .unwrap();
                rig.frame(
                    &source,
                    &mut state,
                    click(Pos2::new(row.clip.right() + 13.0, row.pos.y + 7.0)),
                );
                assert!(!state.bookmarks.contains(0x1000 + 4 * expected as u64));
                assert_eq!(state.bookmarks.len(), count - 1);
                assert!(state.bookmark_popup);
            }
        }
    }
}

#[test]
fn navigation_panel_store_replacement_and_value_changes_are_visible() {
    let source = Fake::new(32, 0x1000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut state = ListingState::new();
    state.mark_list_popup = true;
    state.marks.set(
        0x1004,
        egui_listing::Mark {
            color: egui::Color32::YELLOW,
            label: "OLD_VALUE".into(),
        },
    );
    for _ in 0..3 {
        rig.frame(&source, &mut state, vec![]);
    }
    state.marks.set(
        0x1004,
        egui_listing::Mark {
            color: egui::Color32::GREEN,
            label: "UPDATED_VALUE".into(),
        },
    );
    let (_, _, text) = rig.frame_full(&source, &mut state, vec![]);
    assert!(text.iter().any(|text| text.contains("UPDATED_VALUE")));
    let mut replacement = egui_listing::Marks::new();
    replacement.set(
        0x1008,
        egui_listing::Mark {
            color: egui::Color32::BLUE,
            label: "REPLACED_STORE".into(),
        },
    );
    state.marks = replacement;
    let (_, _, text) = rig.frame_full(&source, &mut state, vec![]);
    assert!(
        text.iter()
            .any(|text| text.contains("0x1008  REPLACED_STORE"))
    );
    assert!(!text.iter().any(|text| text.contains("UPDATED_VALUE")));
    state.mark_list_popup = false;
    state.bookmark_popup = true;
    state.bookmarks.toggle(0x1004, "OLD_BOOKMARK");
    for _ in 0..3 {
        rig.frame(&source, &mut state, vec![]);
    }
    state.bookmarks.set_slot(2, 0x1004, "SLOT_UPDATED");
    let (_, _, text) = rig.frame_full(&source, &mut state, vec![]);
    assert!(
        text.iter()
            .any(|text| text.contains("[2] 0x1004  OLD_BOOKMARK"))
    );
    let mut replacement = egui_listing::Bookmarks::new();
    replacement.toggle(0x100C, "BOOKMARK_REPLACED");
    state.bookmarks = replacement;
    let (_, _, text) = rig.frame_full(&source, &mut state, vec![]);
    assert!(
        text.iter()
            .any(|text| text.contains("0x100C  BOOKMARK_REPLACED"))
    );
    assert!(!text.iter().any(|text| text.contains("OLD_BOOKMARK")));
}

/// Источник для экспорта: версия может измениться прямо в callback;
/// большая строка находится вне обычного viewport.
struct BulkFixture {
    n: usize,
    version: std::cell::Cell<u64>,
    builds: std::cell::Cell<usize>,
    mutate_at: Option<usize>,
    large_at: Option<usize>,
    duplicate_addresses: bool,
    cheap_addresses: bool,
}

struct ProgressFixture {
    n: usize,
    progress: std::cell::Cell<Option<(u64, u64)>>,
    version: std::cell::Cell<u64>,
}

impl ListingSource for ProgressFixture {
    fn line_count(&self) -> usize {
        self.n
    }
    fn version(&self) -> u64 {
        self.version.get()
    }
    fn find_by_address(&self, address: u64) -> Option<usize> {
        (address == 0 && self.n > 0).then_some(0)
    }
    fn build_line(&self, _: usize, out: &mut LineBuilder<'_>) {
        out.address(0).mnemonic(if self.version.get() == 1 {
            "before"
        } else {
            "after"
        });
    }
    fn analysis_progress(&self) -> Option<(u64, u64)> {
        self.progress.get()
    }
}

#[test]
fn analysis_progress_is_event_driven_and_idle_widget_does_not_poll() {
    fn idle_rig() -> Rig {
        let mut rig = Rig::new(Vec2::new(900.0, 500.0));
        // ModifierSync::FromKeys посылает событие даже без клавиш:
        // это уже ввод и отдельная причина repaint, а не idle oracle.
        rig.rig = TestRig::new([900.0, 500.0]).sync_modifiers(ModifierSync::Off);
        rig
    }
    for (n, progress) in [
        (1, None),
        (1, Some((1, 100))),
        (1, Some((100, 100))),
        (1, Some((0, 0))),
        (0, None),
    ] {
        let source = ProgressFixture {
            n,
            progress: std::cell::Cell::new(progress),
            version: std::cell::Cell::new(1),
        };
        let rig = idle_rig();
        let mut state = ListingState::new();
        for _ in 0..20 {
            rig.frame(&source, &mut state, vec![]);
        }
        let (_, output) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
        assert!(
            !output.repaint_delay().is_zero(),
            "stationary progress {progress:?} must not repaint continuously"
        );
    }
    let source = ProgressFixture {
        n: 1,
        progress: std::cell::Cell::new(None),
        version: std::cell::Cell::new(1),
    };
    let rig = idle_rig();
    let mut state = ListingState::new();
    for _ in 0..20 {
        rig.frame(&source, &mut state, vec![]);
    }
    let wakes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let capture = std::sync::Arc::clone(&wakes);
    rig.rig.ctx().set_request_repaint_callback(move |_| {
        capture.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    });
    // Публикация предшествует wake: без ввода следующий кадр видит новые данные.
    source.version.set(2);
    source.progress.set(Some((1, 2)));
    rig.rig.ctx().request_repaint();
    assert!(wakes.load(std::sync::atomic::Ordering::Relaxed) > 0);
    let (_, output) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    assert!(output.texts().iter().any(|text| text.contains("after")));
    for _ in 0..20 {
        rig.frame(&source, &mut state, vec![]);
    }
    let (_, output) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    assert!(!output.repaint_delay().is_zero());
}

impl BulkFixture {
    fn new(n: usize) -> Self {
        Self {
            n,
            version: std::cell::Cell::new(1),
            builds: Default::default(),
            mutate_at: None,
            large_at: None,
            duplicate_addresses: false,
            cheap_addresses: false,
        }
    }
}

impl ListingSource for BulkFixture {
    fn line_count(&self) -> usize {
        self.n
    }
    fn version(&self) -> u64 {
        self.version.get()
    }
    fn find_by_address(&self, addr: u64) -> Option<usize> {
        let i = usize::try_from(addr.checked_sub(0x1000)? / 4).ok()?;
        let i = if self.duplicate_addresses { i * 2 } else { i };
        (i < self.n).then_some(i)
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        self.builds.set(self.builds.get() + 1);
        if self.mutate_at == Some(i) {
            self.version.set(2);
        }
        let index = if self.duplicate_addresses { i / 2 } else { i };
        out.address(0x1000 + 4 * index as u64)
            .bytes(&[1, 0xAB, 0xFE])
            .mnemonic("mov")
            .register("rax")
            .punct(", ")
            .immediate(&i.to_string());
        if self.large_at == Some(i) {
            out.comment(&"Ж".repeat(32_768));
        } else {
            out.comment("Юникод");
        }
    }
    fn mark_address(&self, i: usize) -> egui_listing::MarkAddress {
        if self.cheap_addresses {
            let index = if self.duplicate_addresses { i / 2 } else { i };
            egui_listing::MarkAddress::At(0x1000 + 4 * index as u64)
        } else {
            egui_listing::MarkAddress::Unknown
        }
    }
}

#[test]
fn bulk_copy_all_formats_match_model_across_frame_boundaries() {
    for format in egui_listing::CopyFormat::ALL {
        let source = BulkFixture::new(97);
        let mut rig = Rig::new(Vec2::new(900.0, 500.0));
        rig.cfg.default_copy = format;
        rig.cfg.bulk_limits.rows_per_frame = 8;
        rig.cfg.bulk_limits.bytes_per_frame = 512;
        let mut state = ListingState::new();
        for _ in 0..3 {
            rig.frame(&source, &mut state, vec![]);
        }
        state.selection.replace_ranges(std::iter::once(0..source.n));
        rig.rig
            .ctx()
            .memory_mut(|m| m.request_focus(Id::unique("t")));
        let mut commands = Vec::new();
        let (event, out) = rig.frame_out(
            Id::unique("t"),
            &source,
            &mut state,
            key(Key::C, Modifiers::COMMAND),
        );
        commands.extend(out.platform_output.commands);
        let mut copied = usize::from(event.copied.is_some());
        let mut terminals = event.bulk_completed.len();
        for _ in 0..100 {
            if state
                .bulk_status
                .as_ref()
                .is_some_and(|s| s.outcome.is_some())
            {
                break;
            }
            let (event, out) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
            commands.extend(out.platform_output.commands);
            copied += usize::from(event.copied.is_some());
            terminals += event.bulk_completed.len();
        }
        assert_eq!(
            state.bulk_status.as_ref().unwrap().outcome,
            Some(egui_listing::BulkOutcome::Completed)
        );
        assert_eq!(copied, 1);
        assert_eq!(terminals, 1);
        let mut expected = String::new();
        let mut writer = egui_listing::CopyWriter::new(
            format,
            4,
            egui_listing::compose::bytes_width_chars(rig.cfg.bytes_max),
            &mut expected,
        );
        for i in 0..source.n {
            let mut line = egui_listing::Line::default();
            source.build_line(i, &mut LineBuilder::new(&mut line));
            let mut code = egui_listing::CodeText::default();
            egui_listing::compose_code(&line, &rig.cfg, &mut code);
            let mut address = String::new();
            egui_listing::format_address(
                "",
                line.address.unwrap(),
                rig.cfg.addr_format,
                &mut address,
            );
            let mut bytes = String::new();
            egui_listing::format_bytes(&line.bytes, rig.cfg.bytes_max, &mut bytes);
            writer.push(egui_listing::CopyRow {
                line: &line,
                code: &code,
                addr: &address,
                bytes: &bytes,
            });
        }
        assert_eq!(copied_text(&commands), expected, "{format:?}");
        assert_eq!(
            commands
                .iter()
                .filter(|c| matches!(c, egui::OutputCommand::CopyText(_)))
                .count(),
            1
        );
    }
}

#[test]
fn bulk_copy_of_200k_plus_rows_is_complete_and_each_frame_is_bounded() {
    let source = BulkFixture::new(200_017);
    let mut rig = Rig::new(Vec2::new(900.0, 500.0));
    rig.cfg.default_copy = egui_listing::CopyFormat::Address;
    rig.cfg.bulk_limits.rows_per_frame = 512;
    rig.cfg.bulk_limits.millis_per_frame = 10.0;
    let mut state = ListingState::new();
    for _ in 0..3 {
        rig.frame(&source, &mut state, vec![]);
    }
    state.selection.replace_ranges(std::iter::once(0..source.n));
    rig.rig
        .ctx()
        .memory_mut(|m| m.request_focus(Id::unique("t")));
    let mut copied = None;
    let mut terminals = 0;
    for frame in 0..2_000 {
        let before = source.builds.get();
        let input = if frame == 0 {
            key(Key::C, Modifiers::COMMAND)
        } else {
            vec![]
        };
        let (event, output) = rig.frame_out(Id::unique("t"), &source, &mut state, input);
        assert!(
            source.builds.get() - before <= 514,
            "unbounded frame {frame}"
        );
        terminals += event.bulk_completed.len();
        for command in output.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = command {
                assert!(copied.replace(text).is_none(), "clipboard repeated");
            }
        }
        if state
            .bulk_status
            .as_ref()
            .is_some_and(|s| s.outcome.is_some())
        {
            break;
        }
    }
    assert_eq!(
        state.bulk_status.as_ref().unwrap().outcome,
        Some(egui_listing::BulkOutcome::Completed)
    );
    assert_eq!(terminals, 1);
    let text = copied.expect("full clipboard result");
    assert_eq!(text.lines().count(), source.n);
    let mut address = String::new();
    egui_listing::format_address(
        "",
        0x1000 + 4 * (source.n - 1) as u64,
        rig.cfg.addr_format,
        &mut address,
    );
    assert_eq!(text.lines().next_back().unwrap(), address);
}

#[test]
fn bulk_copy_failure_and_cancellation_never_publish_partial_clipboard() {
    for reason in [
        egui_listing::BulkFailure::OutputLimit,
        egui_listing::BulkFailure::SourceChanged,
        egui_listing::BulkFailure::Cancelled,
    ] {
        let mut source = BulkFixture::new(200);
        let mut rig = Rig::new(Vec2::new(900.0, 500.0));
        rig.cfg.bulk_limits.rows_per_frame = 8;
        if reason == egui_listing::BulkFailure::OutputLimit {
            rig.cfg.bulk_limits.max_output_bytes = 1_024;
            source.large_at = Some(70);
        }
        if reason == egui_listing::BulkFailure::SourceChanged {
            source.mutate_at = Some(70);
        }
        let mut state = ListingState::new();
        for _ in 0..3 {
            rig.frame(&source, &mut state, vec![]);
        }
        state.selection.replace_ranges(std::iter::once(0..source.n));
        rig.rig
            .ctx()
            .memory_mut(|m| m.request_focus(Id::unique("t")));
        let mut completions = Vec::new();
        for frame in 0..100 {
            let input = if frame == 0 {
                key(Key::C, Modifiers::COMMAND)
            } else {
                vec![]
            };
            if frame == 1 && reason == egui_listing::BulkFailure::Cancelled {
                state.cancel_bulk();
            }
            let (event, output) = rig.frame_out(Id::unique("t"), &source, &mut state, input);
            assert!(event.copied.is_none());
            assert!(
                !output
                    .platform_output
                    .commands
                    .iter()
                    .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(_)))
            );
            completions.extend(event.bulk_completed);
            if state
                .bulk_status
                .as_ref()
                .is_some_and(|s| s.outcome.is_some())
            {
                break;
            }
        }
        assert_eq!(completions.len(), 1, "{reason:?}");
        let outcome = state.bulk_status.as_ref().unwrap().outcome.unwrap();
        assert!(
            matches!(outcome, egui_listing::BulkOutcome::Failed(r) | egui_listing::BulkOutcome::Cancelled(r) if r == reason),
            "{outcome:?}"
        );
    }
}

#[test]
fn bulk_mark_deduplicates_and_reports_every_applied_batch_and_partial_cancel() {
    for cancel_during_apply in [false, true] {
        let mut source = BulkFixture::new(200);
        source.duplicate_addresses = true;
        let mut rig = Rig::new(Vec2::new(900.0, 500.0));
        rig.cfg.bulk_limits.rows_per_frame = 8;
        let mut state = ListingState::new();
        for _ in 0..3 {
            rig.frame(&source, &mut state, vec![]);
        }
        state.selection.replace_ranges(std::iter::once(0..source.n));
        rig.rig
            .ctx()
            .memory_mut(|m| m.request_focus(Id::unique("t")));
        for frame in 0..100 {
            let before = source.builds.get();
            let input = if frame == 0 {
                key(Key::M, Modifiers::NONE)
            } else {
                vec![]
            };
            rig.frame(&source, &mut state, input);
            assert!(source.builds.get() - before <= 10);
            if state.mark_popup().is_some() {
                break;
            }
        }
        let popup = state.mark_popup().expect("gather completed");
        assert_eq!(popup.addresses.len(), 100);
        assert_eq!(
            popup
                .addresses
                .iter()
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            100
        );
        let before = source.builds.get();
        for _ in 0..10 {
            rig.frame(&source, &mut state, vec![]);
        }
        assert_eq!(
            source.builds.get(),
            before,
            "idle popup must not rebuild source"
        );
        let mut observed = std::collections::BTreeSet::new();
        let mut terminal = None;
        for frame in 0..100 {
            let input = if frame == 0 {
                key(Key::Enter, Modifiers::NONE)
            } else {
                vec![]
            };
            if frame == 1 && cancel_during_apply {
                state.cancel_bulk();
            }
            let (event, _) = rig.frame(&source, &mut state, input);
            if let Some(change) = event.mark_changed {
                assert!(change.addresses.len() <= 8);
                assert!(change.mark.is_some());
                for address in change.addresses {
                    assert!(observed.insert(address), "duplicate event address");
                }
            }
            for status in event.bulk_completed {
                terminal = status.outcome;
            }
            if terminal.is_some() {
                break;
            }
        }
        assert_eq!(
            state.marks.len(),
            observed.len(),
            "every change must have an event"
        );
        for address in &observed {
            assert!(state.marks.contains(*address));
        }
        if cancel_during_apply {
            assert!(!observed.is_empty() && observed.len() < 100);
            assert_eq!(
                terminal,
                Some(egui_listing::BulkOutcome::Partial(
                    egui_listing::BulkFailure::Cancelled
                ))
            );
        } else {
            assert_eq!(observed.len(), 100);
            assert_eq!(terminal, Some(egui_listing::BulkOutcome::Completed));
        }
        assert!(state.mark_popup().is_none());
    }
}

#[test]
fn bulk_copy_sparse_snapshot_keeps_original_selection_and_rejects_range_overflow() {
    for refuse in [false, true] {
        let source = BulkFixture::new(120);
        let mut rig = Rig::new(Vec2::new(900.0, 500.0));
        rig.cfg.default_copy = egui_listing::CopyFormat::Address;
        rig.cfg.bulk_limits.rows_per_frame = 2;
        if refuse {
            rig.cfg.bulk_limits.max_ranges = 2;
        }
        let mut state = ListingState::new();
        for _ in 0..3 {
            rig.frame(&source, &mut state, vec![]);
        }
        state.selection.replace_ranges([0..3, 50..55, 110..115]);
        rig.rig
            .ctx()
            .memory_mut(|m| m.request_focus(Id::unique("t")));
        let mut commands = vec![];
        let mut completions = vec![];
        for frame in 0..30 {
            if frame == 1 {
                state.selection.single(119);
            }
            let input = if frame == 0 {
                key(Key::C, Modifiers::COMMAND)
            } else {
                vec![]
            };
            let (event, output) = rig.frame_out(Id::unique("t"), &source, &mut state, input);
            commands.extend(output.platform_output.commands);
            completions.extend(event.bulk_completed);
            if state
                .bulk_status
                .as_ref()
                .is_some_and(|s| s.outcome.is_some())
            {
                break;
            }
        }
        assert_eq!(completions.len(), 1);
        if refuse {
            assert_eq!(
                state.bulk_status.as_ref().unwrap().outcome,
                Some(egui_listing::BulkOutcome::Failed(
                    egui_listing::BulkFailure::RangeLimit
                ))
            );
            assert!(
                !commands
                    .iter()
                    .any(|command| matches!(command, egui::OutputCommand::CopyText(_)))
            );
        } else {
            let text = copied_text(&commands);
            let expected: Vec<_> = [0..3, 50..55, 110..115]
                .into_iter()
                .flatten()
                .map(|i| {
                    let mut address = String::new();
                    egui_listing::format_address(
                        "",
                        0x1000 + 4 * i as u64,
                        rig.cfg.addr_format,
                        &mut address,
                    );
                    address
                })
                .collect();
            assert_eq!(text.lines().collect::<Vec<_>>(), expected);
        }
    }
}

#[test]
fn bulk_mark_address_hook_avoids_building_source_rows() {
    let mut source = BulkFixture::new(200);
    source.cheap_addresses = true;
    let mut rig = Rig::new(Vec2::new(900.0, 500.0));
    rig.cfg.bulk_limits.rows_per_frame = 8;
    let mut state = ListingState::new();
    for _ in 0..3 {
        rig.frame(&source, &mut state, vec![]);
    }
    state.selection.replace_ranges(std::iter::once(0..source.n));
    // Снимок выделения — отдельная работа, не сборщик адресов маркера.
    rig.frame(&source, &mut state, vec![]);
    let before = source.builds.get();
    rig.rig
        .ctx()
        .memory_mut(|m| m.request_focus(Id::unique("t")));
    for frame in 0..100 {
        let input = if frame == 0 {
            key(Key::M, Modifiers::NONE)
        } else {
            vec![]
        };
        rig.frame(&source, &mut state, input);
        if state.mark_popup().is_some() {
            break;
        }
    }
    assert_eq!(state.mark_popup().unwrap().addresses.len(), 200);
    assert_eq!(source.builds.get(), before);
}

#[test]
fn bulk_cancel_button_precedes_final_copy_or_mark_batch() {
    for mark in [false, true] {
        let source = BulkFixture::new(6);
        let mut rig = Rig::new(Vec2::new(900.0, 500.0));
        rig.cfg.bulk_limits.rows_per_frame = 2;
        let mut state = ListingState::new();
        for _ in 0..3 {
            rig.frame(&source, &mut state, vec![]);
        }
        state.selection.replace_ranges(std::iter::once(0..source.n));
        rig.rig
            .ctx()
            .memory_mut(|m| m.request_focus(Id::unique("t")));
        if mark {
            rig.frame(&source, &mut state, key(Key::M, Modifiers::NONE));
            for _ in 0..10 {
                rig.frame(&source, &mut state, vec![]);
                if state.mark_popup().is_some() {
                    break;
                }
            }
            assert!(state.mark_popup().is_some());
            rig.frame(&source, &mut state, vec![]);
        }
        let input = if mark {
            key(Key::Enter, Modifiers::NONE)
        } else {
            key(Key::C, Modifiers::COMMAND)
        };
        rig.frame(&source, &mut state, input);
        let (_, output) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
        assert_eq!(state.bulk_status.as_ref().unwrap().processed, 4);
        let cancel = output.find_text("Отменить").expect("visible cancel button");
        let pos = cancel.pos + cancel.galley.rect.size() * 0.5;
        let (event, output) = rig.frame_out(Id::unique("t"), &source, &mut state, click(pos));
        assert!(event.copied.is_none());
        assert!(
            !output
                .platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(_)))
        );
        assert!(
            event.mark_changed.is_none(),
            "no additional marks on the cancel frame"
        );
        assert_eq!(event.bulk_completed.len(), 1);
        let expected = if mark {
            egui_listing::BulkOutcome::Partial(egui_listing::BulkFailure::Cancelled)
        } else {
            egui_listing::BulkOutcome::Cancelled(egui_listing::BulkFailure::Cancelled)
        };
        assert_eq!(event.bulk_completed[0].outcome, Some(expected));
        assert_eq!(event.bulk_completed[0].processed, 4);
        if mark {
            assert_eq!(state.marks.len(), 4);
        }
    }
}

#[test]
fn bulk_mark_batch_budget_includes_shared_label_and_addresses() {
    let source = BulkFixture::new(6);
    let mut rig = Rig::new(Vec2::new(900.0, 500.0));
    rig.cfg.bulk_limits.bytes_per_frame = 16;
    rig.cfg.bulk_limits.rows_per_frame = 8;
    let mut state = ListingState::new();
    for _ in 0..3 {
        rig.frame(&source, &mut state, vec![]);
    }
    state.open_mark_popup_for((0..6).map(|i| 0x1000 + i * 4).collect(), "label", 0);
    for _ in 0..3 {
        rig.frame(&source, &mut state, vec![]);
    }
    let mut observed = 0;
    for frame in 0..20 {
        let input = if frame == 0 {
            key(Key::Enter, Modifiers::NONE)
        } else {
            vec![]
        };
        let (event, _) = rig.frame(&source, &mut state, input);
        if let Some(change) = event.mark_changed {
            let bytes = change.addresses.len() * 8 + change.mark.as_ref().unwrap().label.len();
            assert!(bytes <= 16);
            observed += change.addresses.len();
        }
        if state
            .bulk_status
            .as_ref()
            .is_some_and(|s| s.outcome.is_some())
        {
            break;
        }
    }
    assert_eq!(observed, 6);
    assert_eq!(state.marks.len(), 6);
}

/// Клик с модификаторами: явный `ModifiersChanged(modifiers)` перед
/// кликом (синхронизация стенда по клавишам его не выставит).
fn click_with(pos: Pos2, modifiers: Modifiers) -> Vec<Event> {
    let mut v = vec![Event::ModifiersChanged(modifiers)];
    v.extend(ev::click(pos, modifiers));
    v
}

fn run_frames<S: ListingSource>(src: &S, state: &mut ListingState, frames: usize, size: Vec2) {
    let rig = Rig::new(size);
    for _ in 0..frames {
        rig.frame(src, state, vec![]);
    }
}

fn click(pos: Pos2) -> Vec<Event> {
    ev::click(pos, Modifiers::NONE)
}

fn key(k: Key, modifiers: Modifiers) -> Vec<Event> {
    ev::key(k, modifiers)
}

#[test]
fn empty_source_does_not_panic() {
    let src = Fake::new(0, 0x1000);
    let mut st = ListingState::new();
    run_frames(&src, &mut st, 3, Vec2::new(800.0, 600.0));
    assert!(st.visible_range().is_empty());
}

#[test]
fn million_lines_caches_only_visible() {
    let src = Fake::new(1_000_000, 0x1_4000_0000);
    let mut st = ListingState::new();
    run_frames(&src, &mut st, 2, Vec2::new(900.0, 600.0));
    let r = st.visible_range();
    assert!(!r.is_empty());
    assert!(r.len() < 200, "видимых строк {}, ожидалось < 200", r.len());
}

#[test]
fn scroll_to_line_and_goto_address() {
    let src = Fake::new(10_000, 0x1000);
    let mut st = ListingState::new();
    st.scroll_to_line(5000);
    run_frames(&src, &mut st, 2, Vec2::new(900.0, 600.0));
    assert_eq!(st.cursor_line(), Some(5000));
    assert!(st.visible_range().contains(&5000));
    assert_eq!(st.cursor_address(), Some(0x1000 + 5000 * 4));

    st.goto_address(0x1000 + 100 * 4);
    run_frames(&src, &mut st, 2, Vec2::new(900.0, 600.0));
    assert_eq!(st.cursor_line(), Some(100));
    assert!(st.history.can_back(), "goto записал историю");
}

#[test]
fn version_bump_keeps_cursor_by_address() {
    let mut src = Fake::new(10_000, 0x1000);
    let mut st = ListingState::new();
    st.scroll_to_line(500);
    run_frames(&src, &mut st, 2, Vec2::new(900.0, 600.0));
    let addr = st.cursor_address().unwrap();
    // «Переанализ»: базовый адрес тот же, но строк стало на 1000 больше
    // в начале — сдвигаем базу, чтобы адрес курсора теперь был на другой
    // строке.
    src.base -= 1000 * 4;
    src.n += 1000;
    src.version = 2;
    run_frames(&src, &mut st, 2, Vec2::new(900.0, 600.0));
    assert_eq!(st.cursor_address(), Some(addr));
    assert_eq!(st.cursor_line(), Some(1500));
    assert!(
        st.visible_range().contains(&1500),
        "прокрутка догнала адрес"
    );
}

#[test]
fn click_keyboard_and_copy() {
    let src = Fake::new(1000, 0x1000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    // Клик по 4-й строке (индекс 3) — в колонке кода.
    let pos = Pos2::new(400.0, 3.5 * row_h);
    let (ev, _) = rig.frame(&src, &mut st, click(pos));
    assert_eq!(ev.clicked, Some(3));
    assert_eq!(st.cursor_line(), Some(3));
    assert!(st.is_selected(3));

    // ↓ ↓ → курсор 5; Shift+↓ → выделение 5..=6.
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::NONE));
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(st.cursor_line(), Some(5));
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::SHIFT));
    assert!(st.is_selected(5) && st.is_selected(6));
    assert_eq!(st.selection.len(), 2);

    // Ctrl+C — две строки в буфер обмена, формат Line.
    let (ev, cmds) = rig.copy_frame(&src, &mut st, key(Key::C, Modifiers::COMMAND));
    assert_eq!(ev.copied, Some(egui_listing::CopyFormat::Line));
    let text = cmds
        .iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .expect("CopyText");
    assert_eq!(text.lines().count(), 2);
    assert!(text.contains("0x1014"), "адрес строки 5: {text}");
    assert!(text.contains("jz"), "строка 5 — jz: {text}");

    // ↑ — курсор обратно на 5; Enter на `jz loc_…` — переход на +3,
    // история записана.
    rig.frame(&src, &mut st, key(Key::ArrowUp, Modifiers::NONE));
    assert_eq!(st.cursor_line(), Some(5));
    let (ev, _) = rig.frame(&src, &mut st, key(Key::Enter, Modifiers::NONE));
    assert_eq!(ev.navigated, Some(0x1000 + 5 * 4 + 12));
    assert_eq!(st.cursor_line(), Some(8));
    assert!(st.history.can_back());
    // Esc — назад.
    rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));
    assert_eq!(st.cursor_line(), Some(5));

    // Ctrl+B — закладка на адресе курсора.
    let (ev, _) = rig.frame(&src, &mut st, key(Key::B, Modifiers::COMMAND));
    assert_eq!(ev.bookmark_toggled, Some((0x1014, true)));
    assert!(st.bookmarks.contains(0x1014));

    // Ctrl+End — конец документа.
    rig.frame(&src, &mut st, key(Key::End, Modifiers::COMMAND));
    assert_eq!(st.cursor_line(), Some(999));
    // Клавиатура обрабатывается после сборки кадра — прокрутка видна со
    // следующего кадра.
    rig.frame(&src, &mut st, vec![]);
    assert!(st.visible_range().contains(&999));
}

#[test]
fn navigation_respects_none_selection_and_keeps_cursor_copy() {
    use egui_listing::Selection;
    let source = Fake::new(1000, 0x1000);
    for mode in [Selection::None, Selection::Single, Selection::Multi] {
        let mut rig = Rig::new(Vec2::new(900.0, 600.0));
        rig.cfg.selection = mode;
        let mut state = ListingState::new();
        state.scroll_to_line(5);
        let (events, _) = rig.frame(&source, &mut state, vec![]);
        assert_eq!(state.cursor_line(), Some(5));
        assert_eq!(state.selection.len(), usize::from(mode != Selection::None));
        assert_eq!(events.selection_changed, mode != Selection::None);
        state.scroll_to_line(5);
        let (events, _) = rig.frame(&source, &mut state, vec![]);
        assert!(
            !events.selection_changed,
            "повторный goto не меняет множество"
        );
        rig.rig
            .ctx()
            .memory_mut(|m| m.request_focus(Id::unique("t")));
        for (hotkey, modifiers, expected) in [
            (Key::Enter, Modifiers::NONE, 8),
            (Key::ArrowLeft, Modifiers::ALT, 5),
            (Key::ArrowRight, Modifiers::ALT, 8),
        ] {
            let (events, _) = rig.frame(&source, &mut state, key(hotkey, modifiers));
            assert_eq!(state.cursor_line(), Some(expected));
            assert_eq!(events.navigated, Some(0x1000 + expected as u64 * 4));
            assert_eq!(state.selection.len(), usize::from(mode != Selection::None));
            assert_eq!(events.selection_changed, mode != Selection::None);
        }
        state.goto_address(0x1000 + 11 * 4);
        rig.frame(&source, &mut state, vec![]);
        assert_eq!(state.cursor_line(), Some(11));
        assert_eq!(state.selection.len(), usize::from(mode != Selection::None));
        let (_, commands) = rig.copy_frame(&source, &mut state, key(Key::C, Modifiers::COMMAND));
        let text = copied_text(&commands);
        assert_eq!(text.lines().count(), 1);
        assert!(text.contains("0x102C"), "copy cursor: {text}");
        // Слот закладки проходит через тот же follow/history путь.
        rig.frame(
            &source,
            &mut state,
            key(Key::Num1, Modifiers::COMMAND | Modifiers::ALT),
        );
        state.scroll_to_line(20);
        rig.frame(&source, &mut state, vec![]);
        rig.frame(&source, &mut state, key(Key::Num1, Modifiers::ALT));
        rig.frame(&source, &mut state, vec![]);
        assert_eq!(state.cursor_line(), Some(11));
        assert_eq!(state.selection.len(), usize::from(mode != Selection::None));
        // Смена режима очищает старое выделение один раз, курсор сохраняется.
        state.selection.replace(3..7);
        rig.cfg.selection = Selection::None;
        let (events, _) = rig.frame(&source, &mut state, vec![]);
        assert!(state.selection.is_empty());
        assert!(events.selection_changed);
        assert_eq!(state.cursor_line(), Some(11));
        let (events, _) = rig.frame(&source, &mut state, vec![]);
        assert!(!events.selection_changed);
        state.set_char_selection(Some(egui_listing::CharSelection {
            line: 11,
            start: 0,
            end: 3,
        }));
        rig.frame(&source, &mut state, vec![]);
        assert!(
            state.char_selection().is_some(),
            "режим строк не запрещает отдельное текстовое выделение"
        );
    }
}

#[test]
fn disabling_line_selection_during_version_bump_does_not_restore_snapshot() {
    let mut source = Fake::new(100, 0x1000);
    let mut rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut state = ListingState::new();
    state.scroll_to_line(5);
    rig.frame(&source, &mut state, vec![]);
    state.selection.replace(3..10);
    rig.frame(&source, &mut state, vec![]);
    source.base -= 4;
    source.n += 1;
    source.version += 1;
    rig.cfg.selection = egui_listing::Selection::None;
    let (events, _) = rig.frame(&source, &mut state, vec![]);
    assert!(state.selection.is_empty());
    assert!(events.selection_changed);
    assert_eq!(state.cursor_line(), Some(6));
    assert_eq!(state.cursor_address(), Some(0x1014));
    let (events, _) = rig.frame(&source, &mut state, vec![]);
    assert!(state.selection.is_empty());
    assert!(!events.selection_changed);
}

#[test]
fn letter_hotkeys_open_popups() {
    let src = Fake::new(1000, 0x1000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    rig.frame(&src, &mut st, click(Pos2::new(400.0, 5.5 * row_h)));
    assert_eq!(st.cursor_line(), Some(5));

    // X — xrefs popup на адрес курсора.
    let (ev, _, texts) = rig.frame_full(&src, &mut st, key(Key::X, Modifiers::NONE));
    assert_eq!(ev.xrefs_shown, Some(0x1000 + 5 * 4));
    assert!(st.xrefs_popup().is_some());
    let drawn_now = texts.iter().any(|t| t.starts_with("Xrefs"));
    let (_, _, texts2) = rig.frame_full(&src, &mut st, vec![]);
    let drawn_next = texts2.iter().any(|t| t.starts_with("Xrefs"));
    eprintln!(
        "popup drawn: now={drawn_now} next={drawn_next} open={}",
        st.xrefs_popup().is_some()
    );
    assert!(drawn_next, "popup нарисован на следующем кадре");
    // Esc — закрыть.
    rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]);
    assert!(st.xrefs_popup().is_none());

    // Ctrl+G — goto popup.
    rig.frame(&src, &mut st, key(Key::G, Modifiers::COMMAND));
    assert!(st.goto.is_some(), "Ctrl+G открывает goto");
    rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]);
    assert!(st.goto.is_none());

    // G без модификатора — тоже goto.
    rig.frame(&src, &mut st, key(Key::G, Modifiers::NONE));
    assert!(st.goto.is_some());
    rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));

    // Ctrl+K — закладки.
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, key(Key::K, Modifiers::COMMAND));
    assert!(st.bookmark_popup);
}

#[test]
fn xref_popup_survives_hover_frames() {
    let src = Fake::new(1000, 0x1000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    let hover = Pos2::new(400.0, 5.5 * row_h);
    // Только hover (auto_focus), без клика.
    for _ in 0..3 {
        rig.frame(&src, &mut st, vec![Event::PointerMoved(hover)]);
    }
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(st.cursor_line(), Some(0), "auto_focus + ↓ ставит курсор");
    let mut ev = key(Key::X, Modifiers::NONE);
    ev.insert(0, Event::PointerMoved(hover));
    rig.frame(&src, &mut st, ev);
    assert!(st.xrefs_popup().is_some());
    for i in 0..10 {
        let (_, _, texts) = rig.frame_full(&src, &mut st, vec![Event::PointerMoved(hover)]);
        assert!(st.xrefs_popup().is_some(), "popup закрылся на кадре {i}");
        if i > 0 {
            assert!(
                texts.iter().any(|t| t.starts_with("Xrefs")),
                "не нарисован на кадре {i}"
            );
        }
    }
}

fn press(pos: Pos2) -> Vec<Event> {
    ev::press(pos, Modifiers::NONE)
}

fn release(pos: Pos2) -> Vec<Event> {
    ev::release(pos, Modifiers::NONE)
}

#[test]
fn drag_across_rows_selects_line_range() {
    let src = Fake::new(1000, 0x1000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    let y = |line: f32| (line + 0.5) * row_h;
    rig.frame(&src, &mut st, press(Pos2::new(400.0, y(3.0))));
    // Движение через несколько кадров — egui распознаёт drag после порога.
    for l in [3.5, 4.0, 5.0, 7.0] {
        rig.frame(
            &src,
            &mut st,
            vec![Event::PointerMoved(Pos2::new(420.0, y(l)))],
        );
    }
    rig.frame(&src, &mut st, release(Pos2::new(420.0, y(7.0))));
    assert_eq!(st.selection.len(), 5, "строки 3..=7");
    assert!(st.is_selected(3) && st.is_selected(7));
    assert_eq!(st.cursor_line(), Some(7));
    assert!(
        st.char_selection().is_none(),
        "диапазон строк — не char-selection"
    );

    // Ctrl+C копирует все 5 строк.
    let (_, cmds) = rig.copy_frame(&src, &mut st, key(Key::C, Modifiers::COMMAND));
    let text = cmds
        .iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .expect("CopyText");
    assert_eq!(text.lines().count(), 5);
}

#[test]
fn mark_via_m_and_enter() {
    use egui_listing::{BulkKind, BulkOutcome, BulkStage};

    let src = Fake::new(1000, 0x1000);
    let mut rig = Rig::new(Vec2::new(900.0, 600.0));
    // Намеренно несколько кадров: семантический oracle не зависит от
    // cooperative time budget и нагрузки параллельного test runner.
    rig.cfg.bulk_limits.rows_per_frame = 1;
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    rig.frame(&src, &mut st, click(Pos2::new(400.0, 4.5 * row_h)));
    // Shift+↓ ×2 → 3 строки; M → popup на 3 адреса.
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::SHIFT));
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::SHIFT));
    let (mut event, _) = rig.frame(&src, &mut st, key(Key::M, Modifiers::NONE));
    assert!(
        st.mark_popup().is_none(),
        "gather must span multiple frames"
    );
    let mut gathered = Vec::new();
    for _ in 0..128 {
        assert!(event.mark_changed.is_none(), "gather cannot apply marks");
        gathered.extend(event.bulk_completed);
        if st.mark_popup().is_some() {
            break;
        }
        let status = st.bulk_status.expect("gather unexpectedly inactive");
        assert_eq!(status.kind, BulkKind::Mark);
        assert_eq!(status.stage, BulkStage::Gather);
        assert_eq!(status.outcome, None, "gather failed: {status:?}");
        event = rig.frame(&src, &mut st, vec![]).0;
    }
    let p = st.mark_popup().expect("mark popup");
    let expected = [0x1010, 0x1014, 0x1018];
    assert_eq!(p.addresses, expected);
    assert_eq!(gathered.len(), 1);
    assert_eq!(gathered[0].kind, BulkKind::Mark);
    assert_eq!(gathered[0].stage, BulkStage::Gather);
    assert_eq!(gathered[0].outcome, Some(BulkOutcome::Completed));
    assert!(st.marks.is_empty());
    let (focused, _) = rig.frame(&src, &mut st, vec![]); // TextEdit получает фокус
    assert!(focused.mark_changed.is_none());
    assert!(focused.bulk_completed.is_empty());
    assert!(st.marks.is_empty());
    let (mut event, _) = rig.frame(&src, &mut st, key(Key::Enter, Modifiers::NONE));
    assert!(st.mark_popup().is_none());
    let mut addresses = Vec::new();
    let mut completions = Vec::new();
    let mut batches = 0;
    for _ in 0..128 {
        if let Some(change) = event.mark_changed {
            assert!(change.mark.is_some());
            assert_eq!(change.addresses.len(), 1, "one address per portion");
            addresses.extend(change.addresses);
            batches += 1;
        }
        completions.extend(event.bulk_completed);
        if !completions.is_empty() {
            break;
        }
        let status = st.bulk_status.expect("application unexpectedly inactive");
        assert_eq!(status.kind, BulkKind::Mark);
        assert_eq!(status.stage, BulkStage::Apply);
        assert_eq!(status.outcome, None, "application failed: {status:?}");
        // M/Enter не повторяются: продолжаем только уже запущенное действие.
        event = rig.frame(&src, &mut st, vec![]).0;
    }
    assert_eq!(
        completions.len(),
        1,
        "application must finish within drain bound"
    );
    assert_eq!(completions[0].kind, BulkKind::Mark);
    assert_eq!(completions[0].stage, BulkStage::Apply);
    assert_eq!(completions[0].outcome, Some(BulkOutcome::Completed));
    assert_eq!(completions[0].applied, 3);
    assert_eq!(batches, 3);
    addresses.sort_unstable();
    assert_eq!(
        addresses, expected,
        "all emitted targets, without duplicate batches"
    );
    addresses.dedup();
    assert_eq!(addresses.len(), 3);
    assert_eq!(st.marks.len(), 3);
    for address in expected {
        assert!(st.marks.contains(address));
    }
    let (idle, _) = rig.frame(&src, &mut st, vec![]);
    assert!(idle.mark_changed.is_none());
    assert!(idle.bulk_completed.is_empty());
}

#[test]
fn xref_panel_survives_body_click() {
    let src = Fake::new(1000, 0x1000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    rig.frame(&src, &mut st, click(Pos2::new(400.0, 5.5 * row_h)));
    rig.frame(&src, &mut st, key(Key::X, Modifiers::NONE));
    let p = st.xrefs_popup().expect("panel");
    // Строка 5 — `jz loc_…` → секция «из строки» собрана из токенов.
    assert_eq!(p.from.len(), 1);
    assert_eq!(p.from[0].addr, 0x1000 + 5 * 4 + 12);
    // Клик по листингу панель не закрывает; переход через goto — тоже.
    rig.frame(&src, &mut st, click(Pos2::new(400.0, 2.5 * row_h)));
    assert!(st.xrefs_popup().is_some());
    st.goto_address(0x1000 + 100 * 4);
    rig.frame(&src, &mut st, vec![]);
    assert!(st.xrefs_popup().is_some());
    assert_eq!(st.cursor_line(), Some(100));
    // Повторный X на другом адресе — переоткрывает; Esc — закрывает.
    rig.frame(&src, &mut st, key(Key::X, Modifiers::NONE));
    assert_eq!(st.xrefs_popup().unwrap().addr, 0x1000 + 100 * 4);
    rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));
    assert!(st.xrefs_popup().is_none());
}

fn text_event(t: &str) -> Vec<Event> {
    ev::text(t)
}

fn wheel(delta: Vec2, modifiers: Modifiers) -> Vec<Event> {
    vec![
        Event::ModifiersChanged(modifiers),
        ev::wheel(delta, modifiers),
    ]
}

#[test]
fn comment_and_rename_commit_on_enter() {
    let src = Fake::new(1000, 0x1000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    rig.frame(&src, &mut st, click(Pos2::new(400.0, 4.5 * row_h)));
    // `;` → редактор с текстом «x»; заменяем на «hello» и Enter.
    rig.frame(&src, &mut st, key(Key::Semicolon, Modifiers::NONE));
    assert!(st.edit_context().is_some());
    rig.frame(&src, &mut st, vec![]); // фокус в TextEdit
    rig.frame(&src, &mut st, text_event("hello"));
    let (ev, _) = rig.frame(&src, &mut st, key(Key::Enter, Modifiers::NONE));
    let c = ev.comment_edited.expect("Enter коммитит комментарий");
    assert_eq!(c.line, 4);
    assert_eq!(c.address, Some(0x1000 + 16));
    assert_eq!(c.text, "hello");
    assert!(st.edit_context().is_none());
    // Esc — отмена без события.
    rig.frame(&src, &mut st, key(Key::Semicolon, Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]);
    let (ev, _) = rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));
    assert!(ev.comment_edited.is_none());
    assert!(st.edit_context().is_none());

    // N на строке 10 (заголовок sub_1028) → rename.
    st.scroll_to_line(10);
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_line(), Some(10));
    rig.frame(&src, &mut st, key(Key::N, Modifiers::NONE));
    assert!(st.edit_context().is_some());
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, text_event("main"));
    let (ev, _) = rig.frame(&src, &mut st, key(Key::Enter, Modifiers::NONE));
    let r = ev.symbol_renamed.expect("Enter коммитит rename");
    assert_eq!(r.symbol, SymbolId(10));
    assert_eq!(r.old, "sub_1028");
    assert_eq!(r.new, "main");
}

/// Редактирование — opt-in: при `ListingConfig::default()` виджет ведёт себя
/// как read-only (ни хоткеев, ни пунктов меню, ни программного открытия).
#[test]
fn editing_is_opt_in_by_default() {
    let src = Fake::new(1000, 0x1000);
    assert!(!ListingConfig::default().editable);
    let row_h = {
        let c = ListingConfig::default();
        c.row_height(c.font_size)
    };
    for enabled in [false, true] {
        let mut rig = Rig::new(Vec2::new(900.0, 600.0));
        rig.cfg = ListingConfig {
            editable: enabled,
            ..ListingConfig::default()
        };
        let mut st = ListingState::new();
        rig.frame(&src, &mut st, vec![]);
        rig.frame(&src, &mut st, click(Pos2::new(400.0, 4.5 * row_h)));
        let mut opened = false;
        for line in [4usize, 10] {
            st.scroll_to_line(line);
            rig.frame(&src, &mut st, vec![]);
            rig.frame(&src, &mut st, vec![]);
            for hotkey in [Key::Semicolon, Key::N] {
                let (events, _) = rig.frame(&src, &mut st, key(hotkey, Modifiers::NONE));
                opened |= st.edit_context().is_some();
                assert!(events.comment_edited.is_none() && events.symbol_renamed.is_none());
                if st.edit_context().is_some() {
                    st.cancel_edit();
                }
            }
            // `:` — не хоткей редактирования ни в каком режиме.
            rig.frame(&src, &mut st, key(Key::Colon, Modifiers::NONE));
            opened |= st.edit_context().is_some();
            let (events, _) = rig.frame(
                &src,
                &mut st,
                ev::double_click(Pos2::new(250.0, 1.5 * row_h), Modifiers::NONE),
            );
            assert!(events.comment_edited.is_none() && events.symbol_renamed.is_none());
            if st.edit_context().is_some() {
                st.cancel_edit();
            }
        }
        // Контекстное меню строки с комментарием.
        st.scroll_to_line(4);
        rig.frame(&src, &mut st, vec![]);
        rig.frame(&src, &mut st, vec![]);
        rig.frame(
            &src,
            &mut st,
            ev::right_click(Pos2::new(400.0, 4.5 * row_h), Modifiers::NONE),
        );
        let mut texts = Vec::new();
        for _ in 0..3 {
            texts = rig.frame_full(&src, &mut st, vec![]).2;
        }
        let has_edit_entries = texts
            .iter()
            .any(|t| t.contains("Комментарий") || t.contains("Переименовать"));
        if enabled {
            assert!(opened, "с editable: true хоткеи открывают редактор");
            assert!(has_edit_entries, "с editable: true меню содержит пункты");
        } else {
            assert!(!opened, "по умолчанию редактор не открывается");
            assert!(!has_edit_entries, "в меню нет пунктов редактирования");
            assert!(
                !st.begin_edit(&src, &rig.cfg, 4, egui_listing::EditableRole::Comment, None),
                "begin_edit отказывает при editable: false"
            );
            assert!(st.edit_context().is_none());
        }
    }
}

#[test]
fn editing_hotkeys_respect_roles_and_source_policy() {
    use egui_listing::{EditableRole, Token, TokenClass};
    struct PolicySource;
    impl ListingSource for PolicySource {
        fn line_count(&self) -> usize {
            4
        }
        fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
            out.address(0x1000 + i as u64).mnemonic("mov");
            match i {
                0 => {
                    out.token(Token::new("readonly", TokenClass::Symbol).with_symbol(SymbolId(7)));
                }
                1 => {
                    out.token(Token::new("readonly", TokenClass::Symbol).with_symbol(SymbolId(7)))
                        .space()
                        .token(
                            Token::new("editable", TokenClass::Symbol)
                                .with_symbol(SymbolId(9))
                                .with_editable(EditableRole::Label),
                        );
                }
                2 => {
                    out.line_mut().comment =
                        Some(Token::new("readonly comment", TokenClass::Comment));
                }
                _ => {}
            }
        }
        fn find_by_address(&self, address: u64) -> Option<usize> {
            address
                .checked_sub(0x1000)
                .filter(|&i| i < 4)
                .map(|i| i as usize)
        }
        fn version(&self) -> u64 {
            1
        }
        fn can_edit_comment(&self, i: usize) -> bool {
            i != 3
        }
    }
    // Заимствованный источник должен сохранять политику исходного объекта.
    let source = &PolicySource;
    for (line, hotkey, permitted) in [
        (0, Key::N, false),
        (1, Key::N, true),
        (0, Key::Semicolon, true),
        (2, Key::Semicolon, false),
        (3, Key::Semicolon, false),
    ] {
        for enabled in [false, true] {
            let mut rig = Rig::new(Vec2::new(900.0, 400.0));
            rig.cfg.editable = enabled;
            let mut state = ListingState::new();
            state.scroll_to_line(line);
            rig.frame(&source, &mut state, vec![]);
            rig.rig
                .ctx()
                .memory_mut(|m| m.request_focus(Id::unique("t")));
            let (events, _) = rig.frame(&source, &mut state, key(hotkey, Modifiers::NONE));
            assert_eq!(
                state.edit_context().is_some(),
                enabled && permitted,
                "line={line}, key={hotkey:?}"
            );
            assert!(events.symbol_renamed.is_none() && events.comment_edited.is_none());
            if hotkey == Key::N && enabled && permitted {
                assert_eq!(state.edit_context().unwrap().symbol, Some(SymbolId(9)));
            }
        }
    }
    // Прицельное наведение на readonly не выбирает другой символ той же строки.
    let rig = Rig::new(Vec2::new(900.0, 400.0));
    let mut state = ListingState::new();
    state.scroll_to_line(1);
    rig.frame(&source, &mut state, vec![]);
    let pointer = hover_token_on_line(
        &rig,
        &source,
        &mut state,
        1.5 * rig.cfg.row_height(rig.cfg.font_size),
        |(line, token)| line == 1 && token == egui_listing::TokenRef::Operand(0),
    );
    rig.frame(&source, &mut state, vec![Event::PointerMoved(pointer)]);
    rig.rig
        .ctx()
        .memory_mut(|m| m.request_focus(Id::unique("t")));
    rig.frame(&source, &mut state, key(Key::N, Modifiers::NONE));
    assert!(
        state.edit_context().is_none(),
        "hover readonly не перенаправляет rename"
    );
}

#[test]
fn editor_hands_focus_to_external_field_without_committing_draft() {
    let source = Fake::new(100, 0x1000);
    for before in [false, true] {
        for action in [None, Some(Key::Enter), Some(Key::Escape)] {
            let mut rig = Rig::new(Vec2::new(900.0, 600.0));
            rig.external_before = Some(before);
            let mut state = ListingState::new();
            state.scroll_to_line(4);
            rig.frame(&source, &mut state, vec![]);
            rig.rig
                .ctx()
                .memory_mut(|m| m.request_focus(Id::unique("t")));
            rig.frame(&source, &mut state, key(Key::Semicolon, Modifiers::NONE));
            assert!(state.edit_context().is_some());
            rig.frame(&source, &mut state, vec![]);
            rig.frame(&source, &mut state, text_event("unsaved-draft"));
            assert_eq!(state.edit_context().unwrap().buffer, "unsaved-draft");
            let (events, _) = rig.frame(
                &source,
                &mut state,
                click(rig.external_rect.get().unwrap().center()),
            );
            assert!(events.comment_edited.is_none() && events.symbol_renamed.is_none());
            assert!(
                rig.rig
                    .ctx()
                    .memory(|m| m.has_focus(Id::unique("external-field")))
            );
            let input = if let Some(action) = action {
                key(action, Modifiers::NONE)
            } else {
                text_event("external-input")
            };
            let (events, _) = rig.frame(&source, &mut state, input);
            assert!(events.comment_edited.is_none() && events.symbol_renamed.is_none());
            assert!(
                state.edit_context().is_none(),
                "внешний фокус завершает редактор"
            );
            assert!(!rig.rig.ctx().memory(|m| m.has_focus(Id::unique("t"))));
            if action.is_none() {
                assert_eq!(&*rig.external_text.borrow(), "external-input");
                assert!(
                    rig.rig
                        .ctx()
                        .memory(|m| m.has_focus(Id::unique("external-field")))
                );
            }
        }
    }
}

#[test]
fn reset_document_refreshes_same_version_data_and_returns_draft() {
    struct Document {
        name: &'static str,
        byte: u8,
        builds: std::cell::Cell<usize>,
    }
    impl ListingSource for Document {
        fn line_count(&self) -> usize {
            5
        }
        fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
            self.builds.set(self.builds.get() + 1);
            out.address(0x1000 + i as u64 * 4)
                .segment(self.name)
                .bytes(&[self.byte])
                .mnemonic(self.name)
                .comment(self.name);
        }
        fn find_by_address(&self, address: u64) -> Option<usize> {
            address
                .checked_sub(0x1000)
                .map(|n| (n / 4) as usize)
                .filter(|&n| n < 5)
        }
        fn version(&self) -> u64 {
            7
        }
    }
    let source_a = Document {
        name: "DOC_A",
        byte: 0xAA,
        builds: Default::default(),
    };
    let source_b = Document {
        name: "DOC_B",
        byte: 0xBB,
        builds: Default::default(),
    };
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut state = ListingState::new();
    state.font_size = Some(17.0);
    state.hide_addr = true;
    state.hide_bytes = true;
    state.scroll_to_line(2);
    rig.frame(&source_a, &mut state, vec![]);
    rig.rig
        .ctx()
        .memory_mut(|m| m.request_focus(Id::unique("t")));
    rig.frame(&source_a, &mut state, key(Key::Semicolon, Modifiers::NONE));
    rig.frame(&source_a, &mut state, vec![]);
    rig.frame(&source_a, &mut state, text_event("preserve-this-draft"));
    state.selection.replace_range(1..4);
    state.set_char_selection(Some(egui_listing::CharSelection {
        line: 2,
        start: 1,
        end: 3,
    }));
    state.highlight.locked = Some(17);
    state.bookmarks.toggle(0x1008, "old bookmark");
    state.marks.set(
        0x1008,
        egui_listing::Mark {
            color: egui::Color32::RED,
            label: "old mark".into(),
        },
    );
    state.history.push(egui_mods_core::history::Anchor {
        address: 0x1008,
        viewport_offset: 2,
    });
    state.open_goto();
    state.bookmark_popup = true;
    state.mark_list_popup = true;
    state.goto_address(0x1010);
    let draft = state
        .reset_document()
        .expect("draft returned to application");
    assert_eq!(draft.buffer, "preserve-this-draft");
    assert_eq!(draft.old, "DOC_A");
    assert_eq!(state.font_size, Some(17.0));
    assert!(state.hide_addr && state.hide_bytes);
    assert!(state.cached_lines().is_empty() && state.visible_range().is_empty());
    assert!(
        state.cursor.is_none() && state.char_selection().is_none() && state.selection.is_empty()
    );
    assert!(state.history.is_empty() && state.bookmarks.is_empty() && state.marks.is_empty());
    assert!(state.highlight.active().is_none());
    assert!(!state.overlay_open() && !state.panel_open());
    let (events, output) = rig.frame_out(Id::unique("t"), &source_b, &mut state, vec![]);
    assert!(events.comment_edited.is_none() && events.navigated.is_none());
    assert!(state.cursor.is_none(), "old pending goto cleared");
    assert_eq!(source_b.builds.get(), 5);
    let texts = output.texts();
    assert!(texts.iter().any(|s| s.contains("DOC_B")));
    assert!(
        !texts
            .iter()
            .any(|s| s.contains("DOC_A") || s.starts_with("0x") || s == "BB")
    );
    let (line, code) = state.visible_line(2).unwrap();
    assert_eq!(line.segment, "DOC_B");
    assert_eq!(line.bytes.as_slice(), &[0xBB]);
    assert!(code.text.contains("DOC_B"));
    rig.frame(&&source_b, &mut state, vec![]);
    assert_eq!(
        source_b.builds.get(),
        5,
        "source wrapper identity is irrelevant"
    );
    rig.frame(
        &source_b,
        &mut state,
        click(Pos2::new(400.0, 2.5 * rig.cfg.row_height(17.0))),
    );
    rig.frame(&source_b, &mut state, key(Key::Semicolon, Modifiers::NONE));
    rig.frame(&source_b, &mut state, vec![]);
    assert_eq!(state.edit_context().unwrap().old, "DOC_B");
    rig.frame(&source_b, &mut state, text_event("fresh-draft"));
    assert_eq!(state.edit_context().unwrap().buffer, "fresh-draft");
    assert_eq!(state.reset_document().unwrap().buffer, "fresh-draft");
    assert!(state.reset_document().is_none());
}

#[test]
fn editor_interruptions_preserve_draft_without_mutation_events() {
    use egui_listing::EditInterruptionReason as Reason;
    for case in 0..15 {
        let mut source = EditingDocument::new();
        let mut rig = Rig::new(Vec2::new(900.0, 600.0));
        rig.cfg.sticky_header = false;
        let mut state = ListingState::new();
        let comment_case = case >= 10;
        if case == 12 {
            source.comment = None;
        }
        open_test_draft(&rig, &&source, &mut state, comment_case);
        let expected = match case {
            0 => {
                source.symbol = SymbolId(9);
                Reason::IdentityChanged
            }
            1 => {
                source.name = "changed_name";
                Reason::TextConflict
            }
            2 => {
                source.label_editable = false;
                Reason::PermissionDenied
            }
            3 => {
                source.duplicate = true;
                Reason::AmbiguousTarget
            }
            4 => {
                source.kind = LineKind::FunctionHeader;
                Reason::IdentityChanged
            }
            5 => {
                source.identity += 1;
                Reason::IdentityChanged
            }
            6 => {
                source.missing_address = true;
                Reason::TargetMissing
            }
            7 => {
                source.n = 1;
                Reason::TargetMissing
            }
            8 => {
                state.scroll_row = 80.0;
                Reason::Offscreen
            }
            9 => {
                rig.cfg.editable = false;
                Reason::PermissionDenied
            }
            10 => {
                source.comment_allowed = false;
                Reason::PermissionDenied
            }
            11 | 12 => {
                source.comment = Some("changed comment");
                Reason::TextConflict
            }
            13 => {
                source.comment = None;
                Reason::TextConflict
            }
            14 => {
                source.comment_editable = false;
                Reason::PermissionDenied
            }
            _ => unreachable!(),
        };
        // Dynamic permission hooks и cfg действуют даже без version bump.
        if !matches!(case, 8..=10) {
            source.version += 1;
        }
        let (events, _) = rig.frame(&&source, &mut state, vec![]);
        let interrupted = events.edit_interrupted.expect("draft must be reported");
        assert_eq!(interrupted.reason, expected, "case={case}");
        assert_eq!(
            interrupted.draft.buffer, " draft Δ  ",
            "lossless draft case={case}"
        );
        assert!(events.comment_edited.is_none() && events.symbol_renamed.is_none());
        assert!(state.edit_context().is_none());
        let (events, _) = rig.frame(&&source, &mut state, key(Key::Enter, Modifiers::NONE));
        assert!(
            events.edit_interrupted.is_none(),
            "interruption emitted once"
        );
        assert!(events.comment_edited.is_none() && events.symbol_renamed.is_none());
    }
}

/// Источник с независимой идентичностью строки, символом и политикой редактора.
struct EditingDocument {
    version: u64,
    n: usize,
    identity: u64,
    symbol: SymbolId,
    name: &'static str,
    comment: Option<&'static str>,
    label_editable: bool,
    comment_editable: bool,
    comment_allowed: bool,
    duplicate: bool,
    other_symbol: bool,
    relocate: bool,
    missing_address: bool,
    kind: LineKind,
}

impl EditingDocument {
    fn new() -> Self {
        Self {
            version: 1,
            n: 100,
            identity: 42,
            symbol: SymbolId(7),
            name: "alpha",
            comment: Some("old comment"),
            label_editable: true,
            comment_editable: true,
            comment_allowed: true,
            duplicate: false,
            other_symbol: false,
            relocate: false,
            missing_address: false,
            kind: LineKind::Instruction,
        }
    }
}

impl ListingSource for EditingDocument {
    fn line_count(&self) -> usize {
        self.n
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        let address = if i == 2 && self.missing_address {
            0x2000
        } else {
            0x1000 + i as u64 * 4
        };
        out.address(address).mnemonic("mov");
        if i != 2 {
            return;
        }
        out.kind(self.kind);
        if self.relocate {
            out.register("rax").space();
        }
        out.symbol_ref(self.name, self.symbol, None);
        if !self.label_editable {
            out.line_mut().operands.last_mut().unwrap().editable = egui_listing::EditableRole::None;
        }
        if self.duplicate {
            out.space().symbol_ref(self.name, self.symbol, None);
        }
        if self.other_symbol {
            out.space().symbol_ref("beta", SymbolId(9), None);
        }
        if let Some(comment) = self.comment {
            out.comment(comment);
            if !self.comment_editable {
                out.line_mut().comment.as_mut().unwrap().editable =
                    egui_listing::EditableRole::None;
            }
        }
    }
    fn find_by_address(&self, address: u64) -> Option<usize> {
        if address == 0x2000 && self.missing_address {
            return (self.n > 2).then_some(2);
        }
        let index = (address.checked_sub(0x1000)? / 4) as usize;
        (index < self.n && !(index == 2 && self.missing_address)).then_some(index)
    }
    fn version(&self) -> u64 {
        self.version
    }
    fn can_edit_comment(&self, _: usize) -> bool {
        self.comment_allowed
    }
    fn line_id(&self, index: usize) -> Option<egui_listing::LineId> {
        Some(egui_listing::LineId(if index == 2 {
            self.identity
        } else {
            1000 + index as u64
        }))
    }
}

fn open_test_draft<S: ListingSource>(
    rig: &Rig,
    source: &S,
    state: &mut ListingState,
    comment: bool,
) {
    state.scroll_to_line(2);
    rig.frame(source, state, vec![]);
    rig.rig
        .ctx()
        .memory_mut(|m| m.request_focus(Id::unique("t")));
    rig.frame(
        source,
        state,
        key(
            if comment { Key::Semicolon } else { Key::N },
            Modifiers::NONE,
        ),
    );
    assert!(state.edit_context().is_some());
    rig.frame(source, state, vec![]);
    rig.frame(source, state, text_event(" draft Δ  "));
    assert_eq!(state.edit_context().unwrap().buffer, " draft Δ  ");
}

#[test]
fn editor_retains_unique_symbol_after_reorder_and_live_bump() {
    for relocate in [false, true] {
        let mut source = EditingDocument::new();
        let rig = Rig::new(Vec2::new(900.0, 600.0));
        let mut state = ListingState::new();
        open_test_draft(&rig, &source, &mut state, false);
        source.version += 1;
        source.relocate = relocate;
        let (events, _) = rig.frame(&source, &mut state, vec![]);
        assert!(events.edit_interrupted.is_none());
        assert_eq!(
            state.edit_context().unwrap().token,
            Some(egui_listing::TokenRef::Operand(if relocate {
                2
            } else {
                0
            }))
        );
        rig.frame(&source, &mut state, text_event("!"));
        assert_eq!(state.edit_context().unwrap().buffer, " draft Δ  !");
        let (events, _) = rig.frame(&source, &mut state, key(Key::Enter, Modifiers::NONE));
        assert!(events.edit_interrupted.is_none());
        let rename = events.symbol_renamed.unwrap();
        assert_eq!(rename.symbol, SymbolId(7));
        assert_eq!(rename.old, "alpha");
        assert_eq!(rename.new, "draft Δ  !");
    }
}

#[test]
fn editor_rejects_mid_frame_version_change() {
    use egui_listing::EditInterruptionReason as Reason;
    struct UnstableVersion {
        source: EditingDocument,
        reads: std::cell::Cell<usize>,
        bump_at: std::cell::Cell<Option<usize>>,
    }
    impl ListingSource for UnstableVersion {
        fn line_count(&self) -> usize {
            self.source.line_count()
        }
        fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
            self.source.build_line(i, out);
        }
        fn find_by_address(&self, a: u64) -> Option<usize> {
            self.source.find_by_address(a)
        }
        fn line_id(&self, i: usize) -> Option<egui_listing::LineId> {
            self.source.line_id(i)
        }
        fn can_edit_comment(&self, i: usize) -> bool {
            self.source.can_edit_comment(i)
        }
        fn version(&self) -> u64 {
            let read = self.reads.get();
            self.reads.set(read + 1);
            self.source.version + u64::from(self.bump_at.get().is_some_and(|limit| read >= limit))
        }
    }
    let source = UnstableVersion {
        source: EditingDocument::new(),
        reads: Default::default(),
        bump_at: Default::default(),
    };
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut state = ListingState::new();
    open_test_draft(&rig, &source, &mut state, false);
    source.bump_at.set(Some(source.reads.get() + 1));
    let (events, _) = rig.frame(&source, &mut state, key(Key::Enter, Modifiers::NONE));
    let interrupted = events.edit_interrupted.unwrap();
    assert_eq!(interrupted.reason, Reason::DataChanged);
    assert_eq!(interrupted.draft.buffer, " draft Δ  ");
    assert!(events.symbol_renamed.is_none() && events.comment_edited.is_none());
}

#[test]
fn programmatic_editor_requires_fresh_cache_and_keeps_active_draft() {
    use egui_listing::{EditableRole, TokenRef};
    let mut source = EditingDocument::new();
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut state = ListingState::new();
    assert!(!state.begin_edit(
        &source,
        &rig.cfg,
        2,
        EditableRole::Label,
        Some(TokenRef::Operand(0))
    ));
    rig.frame(&source, &mut state, vec![]);
    assert!(!state.begin_edit(&source, &rig.cfg, 80, EditableRole::Comment, None));
    assert!(state.begin_edit(
        &source,
        &rig.cfg,
        2,
        EditableRole::Label,
        Some(TokenRef::Operand(0))
    ));
    *state.edit_buffer_mut().unwrap() = "programmatic draft".into();
    assert!(!state.begin_edit(&source, &rig.cfg, 2, EditableRole::Comment, None));
    assert_eq!(state.edit_context().unwrap().buffer, "programmatic draft");
    let (events, _) = rig.frame(&source, &mut state, vec![]);
    assert!(events.edit_interrupted.is_none());
    state.close_overlays();
    source.version += 1;
    assert!(!state.begin_edit(&source, &rig.cfg, 2, EditableRole::Comment, None));
    rig.frame(&source, &mut state, vec![]);
    let disabled = ListingConfig {
        editable: false,
        ..rig.cfg.clone()
    };
    assert!(!state.begin_edit(&source, &disabled, 2, EditableRole::Comment, None));
    assert!(state.begin_edit(&source, &rig.cfg, 2, EditableRole::Comment, None));
}

#[test]
fn interrupted_draft_blocks_same_frame_editor_reopening() {
    use egui_listing::EditInterruptionReason;
    for hotkey in [Key::N, Key::Semicolon] {
        let mut source = EditingDocument::new();
        let rig = Rig::new(Vec2::new(900.0, 600.0));
        let mut state = ListingState::new();
        open_test_draft(&rig, &source, &mut state, false);
        // Законная причина прерывания: у строки сменилась идентичность.
        source.identity += 1;
        source.version += 1;
        rig.rig
            .ctx()
            .memory_mut(|m| m.request_focus(Id::unique("t")));
        let (events, _) = rig.frame(&source, &mut state, key(hotkey, Modifiers::NONE));
        let interrupted = events.edit_interrupted.expect("first draft retained");
        assert_eq!(interrupted.reason, EditInterruptionReason::IdentityChanged);
        assert_eq!(interrupted.draft.buffer, " draft Δ  ");
        assert!(
            state.edit_context().is_none(),
            "same-frame reopening: {hotkey:?}"
        );
        assert!(events.symbol_renamed.is_none() && events.comment_edited.is_none());
        rig.frame(&source, &mut state, key(hotkey, Modifiers::NONE));
        assert!(
            state.edit_context().is_some(),
            "next frame permits reopening"
        );
    }
}

#[test]
fn editor_own_enter_and_escape_return_focus_to_navigation() {
    let source = Fake::new(100, 0x1000);
    for action in [Key::Enter, Key::Escape] {
        let rig = Rig::new(Vec2::new(900.0, 600.0));
        let mut state = ListingState::new();
        state.scroll_to_line(4);
        rig.frame(&source, &mut state, vec![]);
        rig.rig
            .ctx()
            .memory_mut(|m| m.request_focus(Id::unique("t")));
        rig.frame(&source, &mut state, key(Key::Semicolon, Modifiers::NONE));
        rig.frame(&source, &mut state, vec![]);
        rig.frame(&source, &mut state, text_event("own-draft"));
        let (events, _) = rig.frame(&source, &mut state, key(action, Modifiers::NONE));
        assert_eq!(events.comment_edited.is_some(), action == Key::Enter);
        assert!(state.edit_context().is_none());
        assert!(rig.rig.ctx().memory(|m| m.has_focus(Id::unique("t"))));
        rig.frame(&source, &mut state, key(Key::ArrowDown, Modifiers::NONE));
        assert_eq!(state.cursor_line(), Some(5));
    }
}

#[test]
fn hotkeys_survive_panel_click_and_toolbar_focus() {
    let src = Fake::new(1000, 0x1000);
    let mut rig = Rig::new(Vec2::new(900.0, 600.0));
    rig.toolbar = true;
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    let y = |line: f32| TOOLBAR_H + (line + 0.5) * row_h;
    rig.frame(&src, &mut st, click(Pos2::new(400.0, y(5.0))));
    assert_eq!(st.cursor_line(), Some(5));

    // Клик по чекбоксу тулбара — фокус уходит ему.
    rig.frame(&src, &mut st, click(Pos2::new(20.0, 12.0)));
    rig.frame(&src, &mut st, vec![]);
    assert!(rig.toolbar_flag.get(), "чекбокс кликнут");
    // Движение мыши над листингом возвращает фокус → ↓ работает.
    rig.frame(
        &src,
        &mut st,
        vec![Event::PointerMoved(Pos2::new(400.0, y(8.0)))],
    );
    rig.frame(
        &src,
        &mut st,
        vec![Event::PointerMoved(Pos2::new(402.0, y(8.0)))],
    );
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(st.cursor_line(), Some(6), "фокус вернулся после тулбара");

    // Панель xrefs на строке 5 (`jz`): секция «из строки» — одна ссылка.
    rig.frame(&src, &mut st, key(Key::ArrowUp, Modifiers::NONE));
    assert_eq!(st.cursor_line(), Some(5));
    rig.frame(&src, &mut st, key(Key::X, Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]);
    let p = st.xrefs_popup().unwrap();
    assert_eq!(p.from.len(), 1);
    let area = rig
        .rig
        .ctx()
        .memory(|m| m.area_rect(Id::unique("t").with("xrefs")))
        .expect("панель нарисована");
    // Ищем кнопку-строку кликами сверху вниз внутри панели.
    let mut navigated = false;
    let mut yy = area.top() + 30.0;
    while yy < area.bottom() - 4.0 && !navigated {
        let (ev, _) = rig.frame(&src, &mut st, click(Pos2::new(area.center().x, yy)));
        let (ev2, _) = rig.frame(&src, &mut st, vec![]);
        navigated = ev.navigated.is_some() || ev2.navigated.is_some();
        yy += 6.0;
    }
    assert!(navigated, "клик по строке панели → переход");
    assert!(st.xrefs_popup().is_some(), "панель осталась открытой");
    assert_eq!(st.cursor_line(), Some(8));
    // Фокус у листинга: ↓ двигает курсор.
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(
        st.cursor_line(),
        Some(9),
        "хоткеи живы после клика в панели"
    );
}

#[test]
fn selection_and_editor_survive_version_bump() {
    let mut src = Fake::new(10_000, 0x1000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    rig.frame(&src, &mut st, click(Pos2::new(400.0, 4.5 * row_h)));
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::SHIFT));
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::SHIFT));
    assert_eq!(st.selection.len(), 3);
    rig.frame(&src, &mut st, key(Key::Semicolon, Modifiers::NONE));
    assert!(st.edit_context().is_some());
    rig.frame(&src, &mut st, vec![]);
    // «Стриминг»: 1000 строк добавилось в начало.
    src.base -= 1000 * 4;
    src.n += 1000;
    src.version = 2;
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_line(), Some(1006));
    assert_eq!(st.selection.len(), 3, "выделение перенесено по адресам");
    assert!(st.is_selected(1004) && st.is_selected(1006));
    assert_eq!(
        st.edit_context().map(|e| e.line),
        Some(1006),
        "редактор переехал вместе со строкой"
    );
    // Ещё bump без сдвига — ничего не ломается, редактор жив.
    src.version = 3;
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.selection.len(), 3);
    assert!(st.edit_context().is_some());
}

#[test]
fn cursor_not_hidden_under_sticky_header() {
    let src = Fake::new(1000, 0x1000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    // Внутри функции 20..29 (заголовок 20), заголовок выше окна → sticky.
    st.scroll_to_line(25);
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, vec![]);
    st.scroll_row = 23.0;
    // Фокус — через наведение (auto_focus), как у пользователя.
    rig.frame(
        &src,
        &mut st,
        vec![Event::PointerMoved(Pos2::new(400.0, 200.0))],
    );
    rig.frame(
        &src,
        &mut st,
        vec![Event::PointerMoved(Pos2::new(401.0, 200.0))],
    );
    assert!(st.visible_range().start >= 21, "заголовок 20 вне окна");
    // Курсор 25 → ↑↑ = 23 — строка под sticky; прокрутка должна уйти
    // так, чтобы 23 была видна ниже sticky.
    rig.frame(&src, &mut st, key(Key::ArrowUp, Modifiers::NONE));
    rig.frame(&src, &mut st, key(Key::ArrowUp, Modifiers::NONE));
    assert_eq!(st.cursor_line(), Some(23));
    rig.frame(&src, &mut st, vec![]);
    assert!(
        st.scroll_row <= 22.0,
        "scroll_row={} — курсор спрятался под sticky",
        st.scroll_row
    );
}

#[test]
fn hostile_config_keeps_frame_finite_and_tooltip_delay_safe() {
    let src = Fake::new(32, 0x1000);
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, f32::MAX] {
        let mut rig = Rig::new(Vec2::new(600.0, 400.0));
        rig.cfg.row_h = value;
        rig.cfg.font_size = value;
        rig.cfg.arrow_lanes = usize::MAX;
        rig.cfg.arrow_lane_w = value;
        rig.cfg.bytes_max = usize::MAX;
        rig.cfg.mnemonic_width = usize::MAX;
        rig.cfg.comment_column = usize::MAX;
        rig.cfg.tooltip_delay = value;
        let mut st = ListingState::new();
        for _ in 0..3 {
            let (_, galleys) = rig.frame_galleys(&src, &mut st, vec![]);
            assert!(
                !galleys.is_empty(),
                "value={value}: текст не должен исчезать"
            );
            assert!(st.scroll_row.is_finite() && st.scroll_x.is_finite());
            assert!(galleys.iter().all(|(pos, _)| pos.is_finite()));
        }
    }
    // Hover действительно проходит путь request_repaint_after с огромной задержкой.
    let mut rig = Rig::new(Vec2::new(600.0, 400.0));
    rig.cfg.tooltip_delay = f32::MAX;
    let mut st = ListingState::new();
    for _ in 0..3 {
        rig.frame(&src, &mut st, vec![]);
    }
    let (_, galleys) = rig.frame_galleys(&src, &mut st, vec![]);
    let (pos, galley) = galleys
        .iter()
        .find(|(_, g)| g.text().starts_with("mov"))
        .unwrap();
    let hover = *pos + Vec2::new(2.0, galley.rect.center().y);
    let (events, _) = rig.frame(&src, &mut st, vec![Event::PointerMoved(hover)]);
    assert!(
        events.hovered_token.is_some(),
        "hover обязан попасть в токен"
    );
    rig.frame(&src, &mut st, vec![]);
}

#[test]
fn horizontal_scroll_rejects_non_finite_public_state() {
    let mut src = Fake::new(1000, 0x1000);
    src.long_comment = true;
    for enabled in [true, false] {
        let mut rig = Rig::new(Vec2::new(600.0, 400.0));
        rig.cfg.horizontal_scroll = enabled;
        let mut st = ListingState::new();
        for _ in 0..3 {
            rig.frame(&src, &mut st, vec![]);
        }
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -17.0] {
            st.scroll_x = bad;
            let (_, galleys) = rig.frame_galleys(&src, &mut st, vec![]);
            assert_eq!(st.scroll_x, 0.0, "enabled={enabled}, input={bad}");
            assert!(!galleys.is_empty(), "текст не должен исчезать");
            assert!(galleys.iter().all(|(pos, _)| pos.is_finite()));
        }
        st.scroll_x = f32::MAX;
        let (_, galleys) = rig.frame_galleys(&src, &mut st, vec![]);
        assert!(st.scroll_x.is_finite() && st.scroll_x >= 0.0);
        assert!(!galleys.is_empty(), "текст не должен исчезать");
        assert!(galleys.iter().all(|(pos, _)| pos.is_finite()));
        if enabled {
            assert!(st.scroll_x > 0.0, "широкая строка доступна до правого края");
        } else {
            assert_eq!(st.scroll_x, 0.0);
        }
    }
}

/// То же, что по вертикали: горизонтальное колесо двигает листинг, а у края
/// остаётся внешней прокрутке.
#[test]
fn horizontal_wheel_scrolls_the_listing_or_the_parent_but_not_both() {
    let mut src = Fake::new(1000, 0x1000);
    src.long_comment = true;
    let rig = Rig::new(Vec2::new(600.0, 400.0));
    let mut st = ListingState::new();
    let show = |st: &mut ListingState, events: Vec<Event>| {
        let mut outer = 0.0;
        rig.rig.frame(events, |ui| {
            outer = egui::ScrollArea::horizontal()
                .animated(false)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.allocate_ui(Vec2::new(500.0, 300.0), |ui| {
                            listing(
                                ui,
                                Id::unique("wheel-x"),
                                &src,
                                &rig.cfg,
                                &rig.theme,
                                &rig.keymap,
                                st,
                            );
                        });
                        ui.allocate_space(Vec2::new(2000.0, 10.0));
                    });
                })
                .state
                .clamped_offset()
                .x;
        });
        outer
    };
    let wheel = |st: &mut ListingState| {
        let mut outer = show(
            st,
            vec![
                Event::PointerMoved(Pos2::new(300.0, 100.0)),
                ev::wheel(Vec2::new(-60.0, 0.0), Modifiers::NONE),
            ],
        );
        for _ in 0..30 {
            outer = show(st, vec![]);
        }
        outer
    };
    show(&mut st, vec![]);
    show(&mut st, vec![]);
    let outer = wheel(&mut st);
    assert!(st.scroll_x > 30.0, "листинг прокрутился: {}", st.scroll_x);
    assert_eq!(outer, 0.0, "родитель стоит");
    // У правого края колесо остаётся родителю.
    st.scroll_x = f32::MAX;
    show(&mut st, vec![]);
    let right = st.scroll_x;
    let outer = wheel(&mut st);
    assert_eq!(st.scroll_x, right);
    assert!(outer > 30.0, "{outer}");
}

#[test]
fn horizontal_scroll_and_copy_without_selection() {
    let mut src = Fake::new(1000, 0x1000);
    src.long_comment = true;
    let rig = Rig::new(Vec2::new(600.0, 400.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.scroll_x, 0.0);
    // Shift+wheel → egui превращает в горизонтальную прокрутку.
    let hover = Pos2::new(300.0, 100.0);
    rig.frame(&src, &mut st, vec![Event::PointerMoved(hover)]);
    for _ in 0..5 {
        rig.frame(
            &src,
            &mut st,
            wheel(Vec2::new(0.0, -60.0), Modifiers::SHIFT),
        );
    }
    rig.frame(&src, &mut st, vec![]);
    assert!(st.scroll_x > 0.0, "scroll_x={}", st.scroll_x);
    // Обычное колесо — вертикаль.
    let before = st.scroll_row;
    rig.frame(&src, &mut st, wheel(Vec2::new(0.0, -60.0), Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]);
    assert!(st.scroll_row > before);

    // Ctrl+C без выделения — строка курсора.
    st.scroll_row = 0.0;
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, click(Pos2::new(300.0, 1.5 * row_h)));
    st.selection.clear();
    let (ev, cmds) = rig.copy_frame(&src, &mut st, key(Key::C, Modifiers::COMMAND));
    assert!(ev.copied.is_some());
    let text = cmds
        .iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .expect("CopyText");
    assert_eq!(text.lines().count(), 1);
    // Точная строка зависит от остаточной инерции smooth-scroll egui —
    // сверяем с адресом курсора.
    let cur = st.cursor_line().expect("курсор после клика");
    assert!(
        text.starts_with(&format!("0x{:X}", 0x1000 + cur as u64 * 4)),
        "{text:?}"
    );
}

#[cfg(feature = "knowledge")]
#[test]
fn knowledge_tags_and_tooltip() {
    use egui_listing::knowledge::{Knowledge, Locale};
    /// push rbp / mov rbp, rsp / … — пролог распознаётся детектором.
    struct Prolog;
    impl ListingSource for Prolog {
        fn line_count(&self) -> usize {
            3
        }
        fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
            out.address(0x1000 + i as u64);
            match i {
                0 => {
                    out.mnemonic("push").register("rbp");
                }
                1 => {
                    out.mnemonic("mov")
                        .register("rbp")
                        .punct(", ")
                        .register("rsp");
                }
                _ => {
                    out.mnemonic("ret");
                }
            }
        }
        fn find_by_address(&self, a: u64) -> Option<usize> {
            a.checked_sub(0x1000).map(|d| d as usize).filter(|&i| i < 3)
        }
        fn version(&self) -> u64 {
            1
        }
    }
    let mut rig = Rig::new(Vec2::new(900.0, 400.0));
    rig.cfg.knowledge = Some(Knowledge {
        locale: Locale::En,
        ..Knowledge::default()
    });
    rig.cfg.tooltip_delay = 0.1;
    let mut st = ListingState::new();
    let src = Prolog;
    // Отдельный id виджета («k»); тулбара нет — синхронизация стенда по
    // клавишам даёт тот же `ModifiersChanged(NONE)`, что и раньше.
    let frame = |st: &mut ListingState, events: Vec<Event>| {
        let (ev_out, out) = rig.frame_out(Id::unique("k"), &src, st, events);
        (ev_out, out.texts())
    };
    frame(&mut st, vec![]);
    frame(&mut st, vec![]);
    // Тег пролога на строке 0 или 1.
    let tagged = (0..2).filter_map(|l| st.visible_tag(l)).count();
    assert!(tagged >= 1, "детектор пролога дал тег");

    // Наведение на `rbp` в строке 1 → через задержку тултип с «mov».
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    // Колонка кода начинается после адреса/байтов; ищем x перебором.
    let mut hovered = None;
    for x in (150..700).step_by(8) {
        let p = Pos2::new(x as f32, 1.5 * row_h);
        let (ev, _) = frame(&mut st, vec![Event::PointerMoved(p)]);
        if ev.hovered_token.is_some() {
            hovered = Some(p);
            break;
        }
    }
    let p = hovered.expect("токен под мышью найден");
    let mut shown = false;
    for _ in 0..30 {
        let (_, texts) = frame(&mut st, vec![Event::PointerMoved(p)]);
        if texts.iter().any(|t| t.starts_with("mov")) && texts.iter().any(|t| t.len() > 40) {
            shown = true;
            break;
        }
    }
    assert!(shown, "тултип с описанием мнемоники показан после задержки");
}

#[test]
fn lines_are_built_once_and_reused_between_frames() {
    // Раньше `build_line` звался на каждую видимую строку каждый кадр.
    // Теперь — только на строки, въехавшие в окно, и на смену версии.
    let rig = Rig::new(Vec2::new(900.0, 400.0));
    let mut src = Fake::new(10_000, 0x1000);
    let mut state = ListingState::new();

    rig.frame(&src, &mut state, vec![]);
    let after_first = src.builds.get();
    assert!(after_first > 5, "первый кадр строит окно: {after_first}");

    for _ in 0..5 {
        rig.frame(&src, &mut state, vec![]);
    }
    assert_eq!(
        src.builds.get(),
        after_first,
        "статичные кадры источник не трогают"
    );

    // Прокрутка колесом на пару строк — строятся только въехавшие.
    let window = state.visible_range().len();
    rig.frame(
        &src,
        &mut state,
        vec![Event::PointerMoved(Pos2::new(300.0, 200.0))],
    );
    let before = src.builds.get();
    rig.frame(
        &src,
        &mut state,
        wheel(Vec2::new(0.0, -30.0), Modifiers::NONE),
    );
    rig.frame(&src, &mut state, vec![]);
    let scrolled = src.builds.get() - before;
    assert!(
        scrolled > 0 && scrolled * 3 < window,
        "прокрутка строит единицы строк, а не окно ({window}): {scrolled}"
    );

    // Смена версии — окно перестраивается целиком.
    let before = src.builds.get();
    src.version += 1;
    rig.frame(&src, &mut state, vec![]);
    assert!(
        src.builds.get() - before > 5,
        "после version() кэш сбрасывается"
    );
}

#[test]
fn line_arrows_window_carries_addresses() {
    let rig = Rig::new(Vec2::new(900.0, 400.0));
    let src = Fake::new(1000, 0x1000);
    let mut state = ListingState::new();
    rig.frame(&src, &mut state, vec![]);
    let w = src.last_window.borrow().clone().expect("окно передано");
    let r = w.addresses.clone().expect("адреса видимых строк");
    assert_eq!(*r.start(), 0x1000, "первая видимая строка");
    assert!(*r.end() > *r.start(), "окно не вырождено: {r:?}");
    assert!(w.contains_address(*r.end()));
    assert!(!w.contains_address(r.end() + 4));
}

// ─── wrap_comments ────────────────────────────────────────────────────

#[test]
fn address_columns_do_not_overlap_on_first_frame_or_version_change() {
    struct WideAddress {
        address: u64,
        segment: String,
        version: u64,
    }
    impl ListingSource for WideAddress {
        fn line_count(&self) -> usize {
            3
        }
        fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
            out.address(self.address - i as u64)
                .bytes(&[0x90])
                .mnemonic("wide_probe");
            // Escape hatch обязан иметь ту же безопасную раскладку.
            out.line_mut().segment = self.segment.as_str().into();
        }
        fn find_by_address(&self, address: u64) -> Option<usize> {
            self.address
                .checked_sub(address)
                .filter(|&i| i < 3)
                .map(|i| i as usize)
        }
        fn version(&self) -> u64 {
            self.version
        }
    }
    for format in [
        egui_listing::AddrFormat::Compact,
        egui_listing::AddrFormat::SegOffset { hex_digits: 8 },
        egui_listing::AddrFormat::Suffix,
    ] {
        let mut rig = Rig::new(Vec2::new(1400.0, 500.0));
        rig.cfg.addr_format = format;
        rig.cfg.bytes_max = 1;
        let mut state = ListingState::new();
        let mut source = WideAddress {
            address: u64::MAX,
            segment: "数据\n段\t長い".into(),
            version: 1,
        };
        let mut column_before = None;
        for (address, segment) in [
            (u64::MAX, "数据\n段\t長い"),
            (0xFFF, "short"),
            (u64::MAX, "segment_with_a_much_longer_name"),
        ] {
            source.address = address;
            source.segment = segment.into();
            source.version += 1;
            let (_, galleys) = rig.frame_galleys(&source, &mut state, vec![]);
            let bytes_x = galleys
                .iter()
                .filter(|(_, g)| g.text() == "90")
                .map(|(p, _)| p.x)
                .reduce(f32::min)
                .expect("bytes painted");
            let code_x = galleys
                .iter()
                .filter(|(_, g)| g.text().contains("wide_probe"))
                .map(|(p, _)| p.x)
                .reduce(f32::min)
                .expect("code painted");
            for (position, galley) in &galleys {
                if galley.text() == "90" || galley.text().contains("wide_probe") {
                    continue;
                }
                assert!(
                    !galley.text().chars().any(char::is_control),
                    "address controls"
                );
                assert!(
                    position.x + galley.rect.max.x <= bytes_x + 0.5,
                    "address overlaps: {:?} {:?}, bytes={bytes_x}",
                    galley.text(),
                    galley.rect
                );
            }
            assert!(bytes_x < code_x);
            if let Some(previous) = column_before {
                assert!(bytes_x >= previous, "HWM does not shrink");
            }
            column_before = Some(bytes_x);
        }
        let mut large_font_x = None;
        for font_size in [24.0, 9.0] {
            state.font_size = Some(font_size);
            let (_, galleys) = rig.frame_galleys(&source, &mut state, vec![]);
            let bytes_x = galleys
                .iter()
                .filter(|(_, g)| g.text() == "90")
                .map(|(p, _)| p.x)
                .reduce(f32::min)
                .unwrap();
            for (position, galley) in &galleys {
                if galley.text() == "90" || galley.text().contains("wide_probe") {
                    continue;
                }
                assert!(position.x + galley.rect.max.x <= bytes_x + 0.5);
            }
            if let Some(previous) = large_font_x {
                assert!(
                    bytes_x < previous,
                    "pixel HWM пересматривается под меньший шрифт"
                );
            }
            large_font_x = Some(bytes_x);
        }
    }
}

#[test]
fn arrow_address_window_bounds_all_rows_without_extra_builds() {
    struct Addresses {
        values: Vec<Option<u64>>,
        builds: std::cell::Cell<usize>,
        window: std::cell::RefCell<Option<egui_listing::VisibleLines>>,
    }
    impl ListingSource for Addresses {
        fn line_count(&self) -> usize {
            self.values.len()
        }
        fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
            self.builds.set(self.builds.get() + 1);
            out.mnemonic("nop");
            if let Some(address) = self.values[i] {
                out.address(address);
            }
        }
        fn find_by_address(&self, address: u64) -> Option<usize> {
            self.values.iter().position(|&a| a == Some(address))
        }
        fn version(&self) -> u64 {
            1
        }
        fn line_arrows(&self, window: &egui_listing::VisibleLines, _: &mut Vec<JumpArrow>) {
            *self.window.borrow_mut() = Some(window.clone());
        }
    }
    for values in [
        vec![Some(1000), Some(9000), Some(1002)],
        vec![Some(1000), Some(0), Some(u64::MAX), None, Some(1002)],
        vec![None, Some(7), None, Some(7), None],
        vec![None, None, None],
    ] {
        let source = Addresses {
            values,
            builds: std::cell::Cell::new(0),
            window: Default::default(),
        };
        let rig = Rig::new(Vec2::new(900.0, 600.0));
        let mut state = ListingState::new();
        rig.frame(&source, &mut state, vec![]);
        let actual = source.window.borrow().clone().unwrap();
        let mut expected: Vec<_> = source.values.iter().flatten().copied().collect();
        expected.sort_unstable();
        assert_eq!(
            actual.addresses,
            expected.first().zip(expected.last()).map(|(&a, &b)| a..=b)
        );
        assert_eq!(source.builds.get(), source.values.len());
        rig.frame(&source, &mut state, vec![]);
        assert_eq!(
            source.builds.get(),
            source.values.len(),
            "cache-only bounds"
        );
        for address in expected {
            assert!(actual.contains_address(address));
        }
    }
}

/// Источник с одной баннерной строкой на 500 символов сверху и
/// N инструкций дальше. Возвращает `LineKind::Comment` для строки 0.
struct BannerFake {
    n: usize,
    banner: String,
    build_calls: std::cell::Cell<usize>,
}

impl BannerFake {
    fn new(n: usize, banner: &str) -> Self {
        Self {
            n,
            banner: banner.to_owned(),
            build_calls: std::cell::Cell::new(0),
        }
    }
}

impl ListingSource for BannerFake {
    fn line_count(&self) -> usize {
        self.n
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        self.build_calls.set(self.build_calls.get() + 1);
        if i == 0 {
            out.kind(LineKind::Comment).comment(&self.banner);
            return;
        }
        let addr = 0x4000 + (i as u64) * 4;
        out.address(addr)
            .segment(".text")
            .bytes(&[0x90])
            .mnemonic("nop");
    }
    fn find_by_address(&self, addr: u64) -> Option<usize> {
        addr.checked_sub(0x4000)
            .map(|o| (o / 4) as usize)
            .filter(|&i| i < self.n)
    }
    fn version(&self) -> u64 {
        1
    }
}

#[test]
fn wrap_comments_flag_wraps_banner_and_keeps_other_lines_intact() {
    let mut rig = Rig::new(Vec2::new(500.0, 400.0));
    rig.cfg.wrap_comments = true;
    let banner = "PE0064 scanned data section vtable recovery ".repeat(6);
    let src = BannerFake::new(200, &banner);
    let mut state = ListingState::new();
    rig.frame(&src, &mut state, vec![]);
    rig.frame(&src, &mut state, vec![]);

    // Строка 0 (баннер) — visual span > 1 после wrap.
    let span0 = state.visual_rows_of(0);
    assert!(
        span0 >= 2,
        "баннер должен занимать >1 визуальной строки: {span0}"
    );
    // Остальные строки — 1.
    for line in state.cached_lines().skip(1) {
        assert_eq!(
            state.visual_rows_of(line),
            1,
            "инструкция {line} не должна wrap-иться"
        );
    }
}

#[test]
fn snap_carry_reuses_offscreen_span_probe_and_invalidates_on_width_change() {
    let source = BannerFake::new(1000, &"alpha beta gamma delta ".repeat(80));
    let mut rig = Rig::new(Vec2::new(900.0, 300.0));
    rig.cfg.wrap_comments = true;
    rig.cfg.sticky_header = false;
    let mut state = ListingState::new();
    for _ in 0..4 {
        rig.frame(&source, &mut state, vec![]);
    }
    let span = state.visible_line(0).unwrap().1.text.lines().count();
    assert!(span > 1);
    state.scroll_row = (span as f64 - 0.1) / span as f64;
    for _ in 0..4 {
        rig.frame(&source, &mut state, vec![]);
    }
    assert_eq!(
        state.visible_range().start,
        1,
        "snap carried beyond raw row"
    );
    let previous = source.build_calls.get();
    for _ in 0..20 {
        rig.frame(&source, &mut state, vec![]);
    }
    assert_eq!(
        source.build_calls.get(),
        previous,
        "idle must not probe raw row again"
    );
    rig.cfg.font_size = 20.0;
    rig.frame(&source, &mut state, vec![]);
    assert!(
        source.build_calls.get() > previous,
        "width change must refresh span"
    );
}

#[test]
fn wrap_comments_off_is_bitwise_default_behavior() {
    let rig = Rig::new(Vec2::new(500.0, 400.0));
    // rig.cfg.wrap_comments по умолчанию false.
    let banner = "very long banner line ".repeat(20);
    let src = BannerFake::new(50, &banner);
    let mut state = ListingState::new();
    rig.frame(&src, &mut state, vec![]);

    // Без флага все строки — span 1.
    for line in state.cached_lines() {
        assert_eq!(state.visual_rows_of(line), 1);
    }
}

#[test]
fn wrap_comments_click_on_wrapped_line_selects_it() {
    let mut rig = Rig::new(Vec2::new(420.0, 300.0));
    rig.cfg.wrap_comments = true;
    let banner = "word ".repeat(80);
    let src = BannerFake::new(30, &banner);
    let mut state = ListingState::new();
    // 2 кадра: стенд как в других тестах — первый кадр раскачивает scroll.
    rig.frame(&src, &mut state, vec![]);
    rig.frame(&src, &mut state, vec![]);
    let span0 = state.visual_rows_of(0);
    assert!(span0 >= 2, "wrap ожидается: {span0}");

    // Клик по СЕРЕДИНЕ второй visual-строки баннера (внутри строки 0).
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    let y_second_visual = row_h * 1.5; // сразу под первой визуальной строкой
    rig.frame(&src, &mut state, click(Pos2::new(220.0, y_second_visual)));
    assert_eq!(
        state.cursor_line(),
        Some(0),
        "клик по visual-продолжению баннера должен попасть в строку 0"
    );
}

#[test]
fn wrap_comments_next_line_stays_below_wrapped_banner() {
    // Высокий body — чтобы даже перенесённый на 10+ строк баннер уместился.
    let mut rig = Rig::new(Vec2::new(420.0, 600.0));
    rig.cfg.wrap_comments = true;
    let banner = "payload ".repeat(30);
    let src = BannerFake::new(30, &banner);
    let mut state = ListingState::new();
    rig.frame(&src, &mut state, vec![]);
    rig.frame(&src, &mut state, vec![]);
    let span0 = state.visual_rows_of(0);
    assert!(span0 >= 2, "span0={span0}");

    // Y-центр строки 1 должен быть НИЖЕ визуального конца баннера.
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    let y_row1 = span0 as f32 * row_h + row_h * 0.5;
    assert!(y_row1 < 600.0, "тест плохо параметризован: y_row1={y_row1}");
    rig.frame(&src, &mut state, click(Pos2::new(220.0, y_row1)));
    assert_eq!(state.cursor_line(), Some(1));
}

#[test]
fn wrap_comments_survives_million_lines_stability() {
    // Стресс: миллион строк, каждая 1000-я — баннер. Проверяем что
    // виджет не паникует, а row_spans для видимых баннеров > 1.
    let mut rig = Rig::new(Vec2::new(500.0, 400.0));
    rig.cfg.wrap_comments = true;
    let banner = "banner text section ".repeat(15);
    // Класс-переходник: строит и баннер, и инструкции.
    struct Mixed {
        banner: String,
    }
    impl ListingSource for Mixed {
        fn line_count(&self) -> usize {
            1_000_000
        }
        fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
            if i.is_multiple_of(1000) {
                out.kind(LineKind::Comment).comment(&self.banner);
                return;
            }
            let addr = 0x4000 + (i as u64) * 4;
            out.address(addr)
                .segment(".text")
                .bytes(&[0x90])
                .mnemonic("nop");
        }
        fn find_by_address(&self, addr: u64) -> Option<usize> {
            addr.checked_sub(0x4000)
                .map(|o| (o / 4) as usize)
                .filter(|&i| i < 1_000_000)
        }
        fn version(&self) -> u64 {
            1
        }
    }
    let src = Mixed {
        banner: banner.clone(),
    };
    let mut state = ListingState::new();
    // Начало.
    rig.frame(&src, &mut state, vec![]);
    // Прокрутка на строку с баннером (по модулю 1000 с запасом).
    state.scroll_row = 999.0;
    rig.frame(&src, &mut state, vec![]);
    rig.frame(&src, &mut state, vec![]);
    // Ищем баннер в кэше: строка с индексом кратным 1000.
    let mut banner_span = None;
    for line in state.cached_lines() {
        if line.is_multiple_of(1000) {
            banner_span = Some(state.visual_rows_of(line));
            break;
        }
    }
    let sp = banner_span.expect("хотя бы один баннер должен быть виден");
    assert!(sp >= 2, "баннер занимает >1 визуальной строки: {sp}");

    // Крутанём на середину и на конец — виджет не паникует.
    state.scroll_row = 500_000.0;
    rig.frame(&src, &mut state, vec![]);
    state.scroll_row = 999_990.0;
    rig.frame(&src, &mut state, vec![]);
}

// ─── Регрессии аудита ─────────────────────────────────────────────────

/// Блоки по 10 строк: 0 — разделитель без адреса, 1 — заголовок функции,
/// делящий адрес с первой инструкцией (строка 2), 2..9 — инструкции.
/// `find_by_address` возвращает инструкцию (как у реальных баз). Перед
/// блоками — `prefix` строк-«вставок» с адресами ниже.
struct Shared {
    n: usize,
    prefix: usize,
    version: u64,
}

impl Shared {
    fn addr_of(&self, i: usize) -> Option<u64> {
        if i < self.prefix {
            return Some(0x100 + i as u64 * 4);
        }
        let j = i - self.prefix;
        match j % 10 {
            0 => None,
            1 => Some(0x10000 + (j as u64 + 1) * 4),
            _ => Some(0x10000 + j as u64 * 4),
        }
    }
}

impl ListingSource for Shared {
    fn line_count(&self) -> usize {
        self.n
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        if let Some(a) = self.addr_of(i) {
            out.address(a);
        }
        let j = i.wrapping_sub(self.prefix);
        if i >= self.prefix && j.is_multiple_of(10) {
            out.kind(LineKind::Separator);
        } else if i >= self.prefix && j % 10 == 1 {
            out.kind(LineKind::FunctionHeader)
                .label(&format!("fn_{j}"), SymbolId(j as u64))
                .keyword(" proc near");
        } else {
            out.mnemonic("nop");
        }
    }
    fn find_by_address(&self, a: u64) -> Option<usize> {
        let i = if a < 0x10000 {
            let i = (a.checked_sub(0x100)? / 4) as usize;
            (i < self.prefix).then_some(i)?
        } else {
            let j = ((a - 0x10000) / 4) as usize;
            if j % 10 < 2 {
                return None;
            }
            self.prefix + j
        };
        (i < self.n).then_some(i)
    }
    fn version(&self) -> u64 {
        self.version
    }
}

#[test]
fn version_bump_keeps_cursor_on_header_sharing_address_with_first_instruction() {
    let mut src = Shared {
        n: 1000,
        prefix: 0,
        version: 1,
    };
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    st.scroll_to_line(11);
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_line(), Some(11), "курсор на заголовке");
    for v in 2..5 {
        src.version = v;
        let (ev, _) = rig.frame(&src, &mut st, vec![]);
        assert_eq!(
            st.cursor_line(),
            Some(11),
            "версия {v}: курсор сполз с заголовка"
        );
        assert_eq!(ev.cursor_moved, None, "строка не менялась — события нет");
    }
    // Сдвиг: курсор едет вместе с заголовком и сообщает об этом.
    src.prefix = 10;
    src.n += 10;
    src.version = 9;
    let (ev, _) = rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_line(), Some(21));
    assert_eq!(ev.cursor_moved, Some(21), "перенос курсора — событие");
}

#[test]
fn version_bump_keeps_scroll_when_top_line_has_no_address() {
    let mut src = Shared {
        n: 1000,
        prefix: 0,
        version: 1,
    };
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    // Верхняя строка окна — разделитель 20 (без адреса), под ним
    // заголовок с адресом строки 22.
    st.scroll_row = 20.0;
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.visible_range().start, 20);
    src.prefix = 10;
    src.n += 10;
    src.version = 2;
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.scroll_row, 30.0, "прокрутка прыгнула мимо разделителя");
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.visible_range().start, 30);
}

#[test]
fn pending_goto_after_version_bump_uses_fresh_line_address() {
    let mut src = Fake::new(1000, 0x1000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    // Кэш окна — строки версии 1; в том же кадре, где видна версия 2,
    // выполняется отложенный переход.
    src.base = 0x9000;
    src.version = 2;
    st.scroll_to_line(5);
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_line(), Some(5));
    assert_eq!(
        st.cursor_address(),
        Some(0x9000 + 5 * 4),
        "адрес взят из устаревшего кэша"
    );
    // Переход по адресу внутри инструкции — курсор на этом адресе.
    let a = 0x9000 + 7 * 4 + 2;
    st.goto_address(a);
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_line(), Some(7));
    assert_eq!(st.cursor_address(), Some(a));
}

/// Источник с подсказкой, зависящей от версии.
struct HintSrc {
    inner: Fake,
}

impl ListingSource for HintSrc {
    fn line_count(&self) -> usize {
        self.inner.line_count()
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        self.inner.build_line(i, out);
    }
    fn find_by_address(&self, a: u64) -> Option<usize> {
        self.inner.find_by_address(a)
    }
    fn version(&self) -> u64 {
        self.inner.version
    }
    fn hint(&self, _: &egui_listing::LineContext<'_>, out: &mut egui_listing::Hint) -> bool {
        out.title(format!("hint-v{}", self.inner.version));
        out.warning("careful");
        true
    }
}

/// Найти x над токеном строки `line` (колонка кода после адреса/байтов).
fn hover_token_on_line<S: ListingSource>(
    rig: &Rig,
    src: &S,
    st: &mut ListingState,
    y: f32,
    want: impl Fn((usize, egui_listing::TokenRef)) -> bool,
) -> Pos2 {
    for x in (100..900).step_by(4) {
        let p = Pos2::new(x as f32, y);
        let (ev, _) = rig.frame(src, st, vec![Event::PointerMoved(p)]);
        if ev.hovered_token.is_some_and(&want) {
            return p;
        }
    }
    panic!("токен под указателем не найден (y = {y})");
}

#[test]
fn tooltip_is_rebuilt_after_version_bump() {
    let mut rig = Rig::new(Vec2::new(900.0, 400.0));
    rig.cfg.tooltip_delay = 0.05;
    let mut src = HintSrc {
        inner: Fake::new(100, 0x1000),
    };
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    let p = hover_token_on_line(&rig, &src, &mut st, 1.5 * row_h, |(l, _)| l == 1);
    let shown = |rig: &Rig, src: &HintSrc, st: &mut ListingState, want: &str| {
        (0..30).any(|_| {
            let (_, _, texts) = rig.frame_full(src, st, vec![Event::PointerMoved(p)]);
            texts.iter().any(|t| t == want)
        })
    };
    assert!(shown(&rig, &src, &mut st, "hint-v1"));
    src.inner.version = 2;
    assert!(
        shown(&rig, &src, &mut st, "hint-v2"),
        "подсказка осталась от прежней версии"
    );
    // Значок предупреждения добавлен один раз (не копится по кадрам).
    let (_, _, texts) = rig.frame_full(&src, &mut st, vec![Event::PointerMoved(p)]);
    let careful = format!("{} careful", egui_icons::icons::ICON_WARNING.codepoint);
    assert!(texts.contains(&careful), "{texts:?}");
}

#[test]
fn editor_keeps_focus_and_input_across_version_bump() {
    let mut src = Fake::new(10_000, 0x1000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    rig.frame(&src, &mut st, click(Pos2::new(400.0, 4.5 * row_h)));
    rig.frame(&src, &mut st, key(Key::Semicolon, Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]); // фокус в TextEdit
    // Строка редактора переезжает: 1000 строк вставлено в начало.
    src.base -= 1000 * 4;
    src.n += 1000;
    src.version = 2;
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.edit_context().map(|e| e.line), Some(1004));
    rig.frame(&src, &mut st, text_event("abc"));
    let (ev, _) = rig.frame(&src, &mut st, key(Key::Enter, Modifiers::NONE));
    let c = ev
        .comment_edited
        .expect("ввод после смены версии дошёл до редактора");
    assert_eq!(c.text, "abc");
    assert_eq!(c.line, 1004);
    assert!(st.edit_context().is_none());
}

/// Все строки, кроме последней, — длинные комментарии; последняя —
/// инструкция с меткой `LAST`.
struct WrappedTail {
    n: usize,
}

impl ListingSource for WrappedTail {
    fn line_count(&self) -> usize {
        self.n
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        if i + 1 == self.n {
            out.address(0x4000 + i as u64)
                .mnemonic("nop")
                .comment("LAST");
        } else {
            out.kind(LineKind::Comment)
                .comment(&format!("{i} {}", "wrapped words here ".repeat(8)));
        }
    }
    fn find_by_address(&self, a: u64) -> Option<usize> {
        a.checked_sub(0x4000)
            .map(|d| d as usize)
            .filter(|&i| i < self.n)
    }
    fn version(&self) -> u64 {
        1
    }
}

struct OversizedDocument {
    n: usize,
    large: usize,
    base: u64,
    version: u64,
    segment: String,
    banner: String,
    builds: std::cell::Cell<usize>,
}

impl ListingSource for OversizedDocument {
    fn line_count(&self) -> usize {
        self.n
    }
    fn version(&self) -> u64 {
        self.version
    }
    fn find_by_address(&self, address: u64) -> Option<usize> {
        usize::try_from(address.checked_sub(self.base)?)
            .ok()
            .filter(|&i| i < self.n)
    }
    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>) {
        self.builds.set(self.builds.get() + 1);
        out.address(self.base + index as u64).segment(&self.segment);
        if index == self.large {
            out.kind(LineKind::Comment).comment(&self.banner);
        } else {
            out.mnemonic("nop");
        }
    }
}

#[test]
fn oversized_anchor_survives_live_insert_at_large_logical_index() {
    for snap in [true, false] {
        let mut rig = Rig::new(Vec2::new(500.0, 220.0));
        rig.cfg.wrap_comments = true;
        rig.cfg.sticky_header = false;
        rig.cfg.snap_scroll = snap;
        let mut source = OversizedDocument {
            n: 100_000_050,
            large: 100_000_000,
            base: 0x1000,
            version: 1,
            segment: "short".into(),
            banner: "live oversized ".repeat(150),
            builds: Default::default(),
        };
        let mut state = ListingState::new();
        state.scroll_row = source.large as f64 + 0.65;
        rig.frame(&source, &mut state, vec![]);
        let (_, before) = rig.frame_galleys(&source, &mut state, vec![]);
        let (before_pos, _) = before
            .iter()
            .find(|(_, g)| g.text().contains("live oversized"))
            .unwrap();
        let before_y = before_pos.y;
        assert!(before_y < -rig.size.y);
        source.base -= 7;
        source.large += 7;
        source.n += 7;
        source.version += 1;
        let (_, after) = rig.frame_galleys(&source, &mut state, vec![]);
        let (after_pos, _) = after
            .iter()
            .find(|(_, g)| g.text().contains("live oversized"))
            .unwrap();
        assert!(
            (after_pos.y - before_y).abs() < 0.03,
            "snap={snap}: {before_y} -> {}",
            after_pos.y
        );
        assert_eq!(state.visible_range().start, source.large);
        rig.rig
            .ctx()
            .memory_mut(|m| m.request_focus(Id::unique("t")));
        rig.frame(&source, &mut state, key(Key::ArrowDown, Modifiers::COMMAND));
        let (_, stepped) = rig.frame_galleys(&source, &mut state, vec![]);
        let (position, _) = stepped
            .iter()
            .find(|(_, g)| g.text().contains("live oversized"))
            .unwrap();
        let row_h = rig.cfg.row_height(rig.cfg.font_size);
        assert!(
            (after_pos.y - position.y - row_h).abs() < 0.04,
            "large-index precision: snap={snap}, before_y={}, step_y={}, row_h={row_h}, scroll={}, span={}",
            after_pos.y,
            position.y,
            state.scroll_row,
            state.visual_rows_of(source.large)
        );
        assert!(source.builds.get() < 100, "must not scan huge document");
    }
}

#[test]
fn final_address_width_reflow_clamps_oversized_viewport_same_frame() {
    let mut rig = Rig::new(Vec2::new(500.0, 220.0));
    rig.cfg.wrap_comments = true;
    rig.cfg.sticky_header = false;
    rig.cfg.addr_format = egui_listing::AddrFormat::seg_offset();
    let mut source = OversizedDocument {
        n: 1,
        large: 0,
        base: 0x1000,
        version: 1,
        segment: "s".into(),
        banner: "long wrapped ".repeat(150),
        builds: Default::default(),
    };
    let mut state = ListingState::new();
    state.scroll_row = 0.75;
    rig.frame(&source, &mut state, vec![]);
    assert!(state.visual_rows_of(0) > 30);
    source.segment = "wide_segment_".repeat(12);
    source.version += 1;
    rig.frame(&source, &mut state, vec![]);
    assert_eq!(
        state.visual_rows_of(0),
        1,
        "width below four disables wrapping"
    );
    assert_eq!(state.scroll_row, 0.0, "reflow must clamp this frame");
    assert_eq!(state.visible_range(), 0..1);
    rig.frame(&source, &mut state, vec![]);
    assert_eq!(state.scroll_row, 0.0);
}

#[test]
fn oversized_scroll_crosses_boundaries_against_full_visual_oracle() {
    let mut rig = Rig::new(Vec2::new(500.0, 220.0));
    rig.cfg.wrap_comments = true;
    rig.cfg.sticky_header = false;
    let source = BannerFake::new(1_000_000, &"boundary word ".repeat(100));
    let mut state = ListingState::new();
    rig.frame(&source, &mut state, vec![]);
    let (_, galleys) = rig.frame_galleys(&source, &mut state, vec![]);
    let (position, galley) = galleys
        .iter()
        .find(|(_, g)| g.text().starts_with("; boundary"))
        .unwrap();
    let wrapped_rows = galley.rows.len();
    assert!(wrapped_rows > 30);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    // Независимая модель: сначала все visual rows комментария, затем
    // по одной на логическую строку. Проходим границу и ещё 14 строк,
    // не доходя до fractional endpoint (он проверяется отдельно).
    let last_start = wrapped_rows + 14;
    for visual_start in 0..=last_start {
        let expected_line = if visual_start < wrapped_rows {
            0
        } else {
            visual_start - wrapped_rows + 1
        };
        rig.frame(
            &source,
            &mut state,
            click(Pos2::new(position.x + 2.0, 0.5 * row_h)),
        );
        assert_eq!(
            state.cursor_line(),
            Some(expected_line),
            "down visual={visual_start}, initial_span={wrapped_rows}, current_span={}, scroll={}",
            state.visual_rows_of(0),
            state.scroll_row
        );
        if visual_start < last_start {
            rig.frame(&source, &mut state, key(Key::ArrowDown, Modifiers::COMMAND));
            rig.frame(&source, &mut state, vec![]);
        }
    }
    for visual_start in (0..last_start).rev() {
        rig.frame(&source, &mut state, key(Key::ArrowUp, Modifiers::COMMAND));
        rig.frame(&source, &mut state, vec![]);
        let expected_line = if visual_start < wrapped_rows {
            0
        } else {
            visual_start - wrapped_rows + 1
        };
        rig.frame(
            &source,
            &mut state,
            click(Pos2::new(position.x + 2.0, 0.5 * row_h)),
        );
        assert_eq!(
            state.cursor_line(),
            Some(expected_line),
            "up visual={visual_start}"
        );
    }
    assert!(state.scroll_row.abs() < 0.001);
    assert!(
        source.build_calls.get() < 256,
        "builds={}",
        source.build_calls.get()
    );
}

#[test]
fn viewport_shorter_than_one_row_can_pan_to_its_text() {
    for n in [1, 2] {
        let mut rig = Rig::new(Vec2::new(600.0, 220.0));
        rig.cfg.row_h = 1_000.0;
        rig.cfg.wrap_comments = true;
        rig.cfg.snap_scroll = true;
        // При n=2 function header находится выше окна; он не должен
        // перекрывать всё тело даже при включённом sticky.
        rig.cfg.sticky_header = true;
        let source = Fake::new(n, 0x1000);
        let mut state = ListingState::new();
        state.scroll_row = (n - 1) as f64 + 0.39;
        let (_, galleys) = rig.frame_galleys(&source, &mut state, vec![]);
        let (position, galley) = galleys
            .iter()
            .find(|(_, g)| g.text().contains(if n == 1 { "sub_1000" } else { "mov" }))
            .expect("sub-row viewport must permit reaching centered text");
        assert!(position.y >= 0.0 && position.y + galley.rect.max.y <= rig.size.y);
        assert!((state.scroll_row - ((n - 1) as f64 + 0.39)).abs() < 0.001);
        state.scroll_to_line(n - 1);
        let (_, galleys) = rig.frame_galleys(&source, &mut state, vec![]);
        let (position, galley) = galleys
            .iter()
            .find(|(_, g)| g.text().contains(if n == 1 { "sub_1000" } else { "mov" }))
            .expect("goto must expose text in a sub-row viewport");
        assert!(position.y >= 0.0 && position.y + galley.rect.max.y <= rig.size.y);
        rig.rig
            .ctx()
            .memory_mut(|m| m.request_focus(Id::unique("t")));
        rig.frame(&source, &mut state, vec![]);
        rig.frame(&source, &mut state, key(Key::ArrowUp, Modifiers::NONE));
        let (_, galleys) = rig.frame_galleys(&source, &mut state, vec![]);
        let (position, galley) = galleys
            .iter()
            .find(|(_, g)| g.text().contains("sub_1000"))
            .expect("keyboard must expose text in a sub-row viewport");
        assert!(position.y >= 0.0 && position.y + galley.rect.max.y <= rig.size.y);
    }
}

#[test]
fn leaving_tail_by_keyboard_disables_append_follow_immediately() {
    for action in [Key::Home, Key::ArrowUp] {
        let mut rig = Rig::new(Vec2::new(500.0, 220.0));
        rig.cfg.wrap_comments = true;
        rig.cfg.sticky_header = false;
        rig.cfg.auto_scroll_on_append = true;
        let mut source = Fake::new(100, 0x1000);
        let mut state = ListingState::new();
        state.scroll_row = 1_000.0;
        rig.frame(&source, &mut state, vec![]);
        rig.rig
            .ctx()
            .memory_mut(|m| m.request_focus(Id::unique("t")));
        rig.frame(&source, &mut state, vec![]);
        rig.frame(&source, &mut state, key(action, Modifiers::COMMAND));
        let chosen_position = state.scroll_row;
        source.n += 20;
        source.version += 1;
        rig.frame(&source, &mut state, vec![]);
        assert!(
            (state.scroll_row - chosen_position).abs() < 0.001,
            "append overrode {action:?}: {chosen_position} -> {}",
            state.scroll_row
        );
    }
}

#[test]
fn wheel_uses_final_reflow_height_in_same_frame() {
    let mut rig = Rig::new(Vec2::new(900.0, 240.0));
    rig.cfg.wrap_comments = true;
    rig.cfg.sticky_header = false;
    rig.cfg.snap_scroll = false;
    rig.cfg.addr_format = egui_listing::AddrFormat::seg_offset();
    let mut source = OversizedDocument {
        n: 1,
        large: 0,
        base: 0x1000,
        version: 1,
        segment: "s".into(),
        banner: "wheel reflow words ".repeat(150),
        builds: Default::default(),
    };
    let mut state = ListingState::new();
    rig.frame(
        &source,
        &mut state,
        vec![Event::PointerMoved(Pos2::new(450.0, 80.0))],
    );
    let (_, before) = rig.frame_galleys(&source, &mut state, vec![]);
    let (position, _) = before
        .iter()
        .find(|(_, g)| g.text().contains("wheel reflow"))
        .unwrap();
    let before_y = position.y;
    let span_before = state.visual_rows_of(0);
    source.segment = "segment_with_a_longer_display_name".into();
    source.version += 1;
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    rig.frame(
        &source,
        &mut state,
        wheel(Vec2::new(0.0, -row_h), Modifiers::NONE),
    );
    for _ in 0..30 {
        rig.frame(&source, &mut state, vec![]);
    }
    let (_, after) = rig.frame_galleys(&source, &mut state, vec![]);
    let (position, _) = after
        .iter()
        .find(|(_, g)| g.text().contains("wheel reflow"))
        .unwrap();
    assert!(
        state.visual_rows_of(0) > span_before,
        "must actually reflow"
    );
    assert!(
        (before_y - position.y - row_h).abs() < 0.04,
        "reflow scaled wheel: before={before_y}, after={}, row_h={row_h}",
        position.y
    );
}

#[test]
fn goto_after_oversized_predecessor_shows_target_and_history_target() {
    let mut rig = Rig::new(Vec2::new(500.0, 220.0));
    rig.cfg.wrap_comments = true;
    rig.cfg.sticky_header = false;
    let source = BannerFake::new(100, &"navigation predecessor ".repeat(120));
    let mut state = ListingState::new();
    rig.frame(&source, &mut state, vec![]);
    for by_address in [false, true] {
        if by_address {
            state.goto_address(0x4004);
        } else {
            state.scroll_to_line(1);
        }
        let (_, galleys) = rig.frame_galleys(&source, &mut state, vec![]);
        let target = painted_addresses(&galleys)
            .into_iter()
            .find(|&(_, a)| a == 0x4004)
            .expect("goto target cannot remain behind oversized predecessor");
        assert!(
            target.0 >= 0.0 && target.0 < rig.size.y,
            "goto y={}",
            target.0
        );
        assert_eq!(state.cursor_line(), Some(1));
    }
    state.goto_address(0x4000 + 60 * 4);
    rig.frame(&source, &mut state, vec![]);
    rig.rig
        .ctx()
        .memory_mut(|m| m.request_focus(Id::unique("t")));
    rig.frame(&source, &mut state, vec![]);
    rig.frame(&source, &mut state, key(Key::Escape, Modifiers::NONE));
    let (_, galleys) = rig.frame_galleys(&source, &mut state, vec![]);
    assert_eq!(state.cursor_line(), Some(1));
    assert!(
        painted_addresses(&galleys)
            .into_iter()
            .any(|(y, a)| a == 0x4004 && y >= 0.0 && y < rig.size.y)
    );
}

#[test]
fn oversized_last_comment_document_end_reaches_tail() {
    for n in [1, 100] {
        let mut rig = Rig::new(Vec2::new(500.0, 220.0));
        rig.cfg.wrap_comments = true;
        rig.cfg.sticky_header = false;
        let source = OversizedDocument {
            n,
            large: n - 1,
            base: 0x1000,
            version: 1,
            segment: "s".into(),
            banner: "document tail word ".repeat(120),
            builds: Default::default(),
        };
        let mut state = ListingState::new();
        rig.frame(&source, &mut state, vec![]);
        rig.rig
            .ctx()
            .memory_mut(|m| m.request_focus(Id::unique("t")));
        rig.frame(&source, &mut state, key(Key::End, Modifiers::COMMAND));
        let (_, galleys) = rig.frame_galleys(&source, &mut state, vec![]);
        let (position, galley) = galleys
            .iter()
            .find(|(_, g)| g.text().contains("document tail"))
            .unwrap();
        let last_y = position.y + galley.rows.last().unwrap().pos.y;
        assert!(
            last_y >= 0.0 && last_y < rig.size.y,
            "n={n}: tail y={last_y}"
        );
        assert_eq!(state.cursor_line(), Some(n - 1));
        rig.frame(&source, &mut state, key(Key::Home, Modifiers::COMMAND));
        rig.frame(&source, &mut state, vec![]);
        assert_eq!(state.scroll_row, 0.0);
        assert_eq!(state.cursor_line(), Some(0));
    }
}

#[test]
fn oversized_single_comment_scrollbar_reaches_both_endpoints() {
    let mut rig = Rig::new(Vec2::new(500.0, 220.0));
    rig.cfg.wrap_comments = true;
    rig.cfg.sticky_header = false;
    let source = BannerFake::new(1, &"thumb endpoint words ".repeat(100));
    let mut state = ListingState::new();
    rig.frame(&source, &mut state, vec![]);
    let (_, output) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    let thumb = output
        .flat()
        .into_iter()
        .find_map(|shape| match shape {
            egui::Shape::Rect(r)
                if r.rect.left() > rig.size.x - 20.0
                    && r.rect.width() < 15.0
                    && r.rect.height() >= 20.0
                    && r.corner_radius.nw == 3 =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("oversized single row needs a movable scrollbar");
    assert!(thumb.height() < rig.size.y - 10.0);
    rig.frame(&source, &mut state, press(thumb.center()));
    let bottom = Pos2::new(thumb.center().x, rig.size.y + 100.0);
    rig.frame(&source, &mut state, vec![Event::PointerMoved(bottom)]);
    rig.frame(&source, &mut state, release(bottom));
    let (_, galleys) = rig.frame_galleys(&source, &mut state, vec![]);
    let (position, galley) = galleys
        .iter()
        .find(|(_, g)| g.text().contains("thumb endpoint"))
        .unwrap();
    let tail_y = position.y + galley.rows.last().unwrap().pos.y;
    assert!(
        tail_y >= 0.0 && tail_y < rig.size.y,
        "thumb tail y={tail_y}"
    );
    assert!(
        position.y + galley.rect.max.y <= rig.size.y + 0.5,
        "thumb cuts tail glyph"
    );
    state.scroll_row = 0.0;
    let (_, top) = rig.frame_galleys(&source, &mut state, vec![]);
    let (position, _) = top
        .iter()
        .find(|(_, g)| g.text().contains("thumb endpoint"))
        .unwrap();
    assert!(position.y >= 0.0 && position.y < 10.0);
}

#[test]
fn oversized_snap_accumulates_small_wheel_deltas() {
    let mut rig = Rig::new(Vec2::new(500.0, 220.0));
    rig.cfg.wrap_comments = true;
    rig.cfg.sticky_header = false;
    rig.cfg.snap_scroll = true;
    let source = BannerFake::new(1, &"tiny wheel words ".repeat(100));
    let mut state = ListingState::new();
    rig.frame(
        &source,
        &mut state,
        vec![Event::PointerMoved(Pos2::new(350.0, 80.0))],
    );
    let (_, initial) = rig.frame_galleys(&source, &mut state, vec![]);
    let (position, _) = initial
        .iter()
        .find(|(_, g)| g.text().contains("tiny wheel"))
        .unwrap();
    let initial_y = position.y;
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    for _ in 0..3 {
        rig.frame(
            &source,
            &mut state,
            wheel(Vec2::new(0.0, -row_h * 0.25), Modifiers::NONE),
        );
        for _ in 0..30 {
            rig.frame(&source, &mut state, vec![]);
        }
    }
    let (_, final_frame) = rig.frame_galleys(&source, &mut state, vec![]);
    let (position, _) = final_frame
        .iter()
        .find(|(_, g)| g.text().contains("tiny wheel"))
        .unwrap();
    assert!(
        (initial_y - position.y - row_h).abs() < 0.03,
        "small deltas lost"
    );
}

#[test]
fn oversized_single_comment_scrolls_every_visual_row_and_preserves_copy() {
    for snap in [false, true] {
        let mut rig = Rig::new(Vec2::new(500.0, 220.0));
        rig.cfg.wrap_comments = true;
        rig.cfg.sticky_header = false;
        rig.cfg.snap_scroll = snap;
        let banner = format!("{} FINAL_TAIL", "alpha beta gamma delta ".repeat(160));
        let source = BannerFake::new(1, &banner);
        let mut state = ListingState::new();
        rig.frame(&source, &mut state, vec![]);
        let (_, initial) = rig.frame_galleys(&source, &mut state, vec![]);
        let (initial_pos, initial_galley) = initial
            .iter()
            .find(|(_, g)| g.text().contains("FINAL_TAIL"))
            .unwrap();
        assert!(initial_galley.rows.len() > 40);
        let row_h = rig.cfg.row_height(rig.cfg.font_size);
        rig.frame(
            &source,
            &mut state,
            click(Pos2::new(initial_pos.x + 3.0, 0.5 * row_h)),
        );
        let (_, commands) = rig.copy_frame(&source, &mut state, key(Key::C, Modifiers::COMMAND));
        let original_copy = copied_text(&commands);
        let mut previous_y = initial_pos.y;
        let mut steps = 0;
        for _ in 0..initial_galley.rows.len() + 2 {
            rig.frame(&source, &mut state, key(Key::ArrowDown, Modifiers::COMMAND));
            let (_, galleys) = rig.frame_galleys(&source, &mut state, vec![]);
            let (position, galley) = galleys
                .iter()
                .find(|(_, g)| g.text().contains("FINAL_TAIL"))
                .expect("anchor stays cached");
            let movement = previous_y - position.y;
            if movement < 0.01 {
                let last_y = position.y + galley.rows.last().unwrap().pos.y;
                assert!(
                    last_y >= 0.0 && last_y < rig.size.y,
                    "tail y={last_y}, snap={snap}"
                );
                assert!(
                    position.y + galley.rect.max.y <= rig.size.y + 0.5,
                    "tail glyph clipped"
                );
                break;
            }
            assert!(
                movement > 0.0 && movement <= row_h + 0.02,
                "continuation skipped: {movement}, snap={snap}"
            );
            previous_y = position.y;
            steps += 1;
        }
        assert!(steps > 20, "no intra-line scrolling, snap={snap}");
        rig.frame(
            &source,
            &mut state,
            click(Pos2::new(initial_pos.x + 3.0, 2.5 * row_h)),
        );
        assert_eq!(state.cursor_line(), Some(0), "deep continuation hit");
        let (_, commands) = rig.copy_frame(&source, &mut state, key(Key::C, Modifiers::COMMAND));
        assert_eq!(copied_text(&commands), original_copy);
        let before_up = previous_y;
        rig.frame(&source, &mut state, key(Key::ArrowUp, Modifiers::COMMAND));
        let (_, galleys) = rig.frame_galleys(&source, &mut state, vec![]);
        let (position, _) = galleys
            .iter()
            .find(|(_, g)| g.text().contains("FINAL_TAIL"))
            .unwrap();
        let up_rows = (position.y - before_up) / row_h;
        // Точный fractional endpoint имеет приоритет над snap; первый шаг
        // от него возвращает сетку, без пропуска целого продолжения.
        assert!((0.5..=1.51).contains(&up_rows), "up_rows={up_rows}");
        assert!(source.build_calls.get() < 12, "idle source rebuilds");
    }
}

#[test]
fn wrap_comments_last_line_is_reachable_and_fully_visible() {
    // Ширина — чтобы каждый комментарий занял 2–4 visual-строки.
    let mut rig = Rig::new(Vec2::new(900.0, 300.0));
    rig.cfg.wrap_comments = true;
    let src = WrappedTail { n: 60 };
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    rig.frame(&src, &mut st, click(Pos2::new(200.0, 0.5 * row_h)));
    rig.frame(&src, &mut st, key(Key::End, Modifiers::COMMAND));
    assert_eq!(st.cursor_line(), Some(59));
    let (_, gl) = rig.frame_galleys(&src, &mut st, vec![]);
    let (pos, g) = gl
        .iter()
        .find(|(_, g)| g.text().contains("LAST"))
        .expect("последняя строка нарисована — предел прокрутки учёл перенос");
    assert!(
        pos.y + g.rect.max.y <= rig.size.y + 0.5,
        "последняя строка ниже окна: {} > {}",
        pos.y + g.rect.max.y,
        rig.size.y
    );
    // ↑ по перенесённым строкам: курсор всегда в окне.
    for _ in 0..10 {
        rig.frame(&src, &mut st, key(Key::ArrowUp, Modifiers::NONE));
    }
    let cur = st.cursor_line().unwrap();
    rig.frame(&src, &mut st, vec![]);
    assert!(st.visible_range().contains(&cur));
    // ↓ обратно до конца: курсор не уходит за нижний край.
    for _ in 0..10 {
        rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::NONE));
        let cur = st.cursor_line().unwrap();
        let (_, gl) = rig.frame_galleys(&src, &mut st, vec![]);
        let prefix = format!("; {cur} ");
        if let Some((pos, g)) = gl.iter().find(|(_, g)| {
            g.text().starts_with(&prefix) || (cur == 59 && g.text().contains("LAST"))
        }) {
            assert!(
                pos.y + g.rect.max.y <= rig.size.y + 0.5,
                "строка курсора {cur} за нижним краем"
            );
        } else {
            panic!(
                "строка курсора {cur} не нарисована: scroll {}, окно {:?}",
                st.scroll_row,
                st.visible_range()
            );
        }
    }
}

#[test]
fn wrap_comments_text_anchors_first_visual_row_and_steps_by_row_h() {
    let mut rig = Rig::new(Vec2::new(900.0, 400.0));
    rig.cfg.wrap_comments = true;
    let banner = "word ".repeat(60);
    let src = BannerFake::new(30, &banner);
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let (_, gl) = rig.frame_galleys(&src, &mut st, vec![]);
    let span0 = st.visual_rows_of(0);
    assert!(span0 >= 3, "span0={span0}");
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    let (bpos, bg) = gl
        .iter()
        .find(|(_, g)| g.text().starts_with("; word"))
        .expect("баннер");
    let (npos, _) = gl
        .iter()
        .find(|(_, g)| g.text() == "nop")
        .expect("строка 1");
    // Строка 1 начинается сразу под блоком баннера; текст обеих — на
    // одинаковом смещении от верха своей первой visual-строки.
    assert!(
        ((npos.y - span0 as f32 * row_h) - bpos.y).abs() < 0.51,
        "текст баннера не на первой visual-строке: {} vs {}",
        bpos.y,
        npos.y - span0 as f32 * row_h
    );
    assert_eq!(bg.rows.len(), span0 as usize);
    for w in bg.rows.windows(2) {
        assert!(
            (w[1].pos.y - w[0].pos.y - row_h).abs() < 0.51,
            "шаг visual-строк ≠ row_h"
        );
    }
    // Хит-тест по второй visual-строке попадает в текст комментария.
    let p = hover_token_on_line(&rig, &src, &mut st, 1.5 * row_h, |(l, _)| l == 0);
    assert!(p.x > 0.0);
}

#[test]
fn wrap_comments_copy_is_unwrapped_like_offscreen_line() {
    let mut rig = Rig::new(Vec2::new(420.0, 300.0));
    rig.cfg.wrap_comments = true;
    let banner = "alpha beta  gamma ".repeat(10);
    let src = BannerFake::new(30, &banner);
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    rig.frame(&src, &mut st, click(Pos2::new(200.0, 0.5 * row_h)));
    assert!(st.visual_rows_of(0) >= 2);
    let (_, cmds) = rig.copy_frame(&src, &mut st, key(Key::C, Modifiers::COMMAND));
    let visible = copied_text(&cmds);
    assert_eq!(visible.lines().count(), 1, "{visible:?}");
    assert!(visible.contains(banner.trim_end()), "{visible:?}");
    // Та же строка вне окна копируется так же (без переноса).
    st.selection.replace([0, 29]);
    st.scroll_row = 25.0;
    rig.frame(&src, &mut st, vec![]);
    let (_, cmds) = rig.copy_frame(&src, &mut st, key(Key::C, Modifiers::COMMAND));
    let offscreen = copied_text(&cmds);
    assert_eq!(offscreen.lines().next(), Some(visible.as_str()));
}

#[test]
fn selection_snapshot_does_not_build_every_selected_line() {
    let mut src = Fake::new(100_000, 0x10_0000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    rig.frame(&src, &mut st, click(Pos2::new(400.0, 3.5 * row_h)));
    let before = src.builds.get();
    rig.frame(&src, &mut st, key(Key::A, Modifiers::COMMAND));
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.selection.len(), 100_000);
    let built = src.builds.get() - before;
    assert!(built < 50, "снимок выделения построил {built} строк");
    // Выделение переезжает по адресам целиком.
    src.base -= 100 * 4;
    src.n += 100;
    src.version = 2;
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.selection.len(), 100_000);
    assert!(st.is_selected(100) && st.is_selected(100_099) && !st.is_selected(99));

    // Разрозненное выделение (Ctrl+click) — строки по отдельности.
    rig.frame(&src, &mut st, click(Pos2::new(400.0, 3.5 * row_h)));
    rig.frame(
        &src,
        &mut st,
        click_with(Pos2::new(400.0, 7.5 * row_h), Modifiers::COMMAND),
    );
    let first = st.visible_range().start;
    let picked: Vec<usize> = st.selection.iter().collect();
    assert_eq!(picked, vec![first + 3, first + 7]);
    src.base -= 1000 * 4;
    src.n += 1000;
    src.version = 3;
    let (ev, _) = rig.frame(&src, &mut st, vec![]);
    let moved: Vec<usize> = st.selection.iter().collect();
    assert_eq!(moved, vec![first + 1003, first + 1007]);
    assert!(ev.selection_changed);
}

#[test]
fn large_interval_selection_remaps_without_export_truncation() {
    for ranges in [
        std::iter::once(10..300_010).collect::<Vec<_>>(),
        vec![10..200_010, 400_000..600_000, 800_000..900_000],
    ] {
        let mut source = Fake::new(1_000_000, 0x10_0000);
        let mut rig = Rig::new(Vec2::new(900.0, 600.0));
        rig.cfg.sticky_header = false;
        let mut state = ListingState::new();
        rig.frame(&source, &mut state, vec![]);
        state.selection.replace_ranges(ranges.clone());
        let before = source.builds.get();
        rig.frame(&source, &mut state, vec![]);
        assert!(
            source.builds.get() - before <= ranges.len() * 2,
            "snapshot O(intervals)"
        );
        let before = source.builds.get();
        rig.frame(&source, &mut state, vec![]);
        assert_eq!(
            source.builds.get(),
            before,
            "unchanged snapshot reuses anchors"
        );
        source.base -= 100 * 4;
        source.n += 100;
        source.version += 1;
        let (events, _) = rig.frame(&source, &mut state, vec![]);
        assert!(events.selection_changed);
        assert_eq!(
            state.selection.ranges().collect::<Vec<_>>(),
            ranges
                .iter()
                .map(|r| r.start + 100..r.end + 100)
                .collect::<Vec<_>>()
        );
        assert_eq!(state.selection.len(), ranges.iter().map(|r| r.len()).sum());
        assert!(
            source.builds.get() - before < 100,
            "remap must not expand selected rows"
        );
    }
    let source = Fake::new(1_000_000, 0x10_0000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut state = ListingState::new();
    rig.frame(&source, &mut state, vec![]);
    rig.rig
        .ctx()
        .memory_mut(|m| m.request_focus(Id::unique("t")));
    rig.frame(&source, &mut state, key(Key::A, Modifiers::COMMAND));
    assert_eq!(state.selection.len(), 1_000_000);
    assert_eq!(
        state.selection.ranges().collect::<Vec<_>>(),
        vec![0..1_000_000]
    );
}

#[test]
fn interval_selection_endpoint_remap_matches_independent_union() {
    struct Document {
        addresses: Vec<u64>,
        version: u64,
    }
    impl ListingSource for Document {
        fn line_count(&self) -> usize {
            self.addresses.len()
        }
        fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
            out.address(self.addresses[i]).mnemonic("nop");
        }
        fn find_by_address(&self, address: u64) -> Option<usize> {
            self.addresses.iter().position(|&a| a == address)
        }
        fn version(&self) -> u64 {
            self.version
        }
    }
    let mut seed = 0x57A1_u64;
    for round in 0..24 {
        let mut source = Document {
            addresses: (1000..1032).collect(),
            version: 1,
        };
        let rig = Rig::new(Vec2::new(900.0, 800.0));
        let mut state = ListingState::new();
        rig.frame(&source, &mut state, vec![]);
        state.selection.replace_ranges([1..8, 12..19, 24..30]);
        rig.frame(&source, &mut state, vec![]);
        let old_ranges: Vec<_> = state.selection.ranges().collect();
        let old = source.addresses.clone();
        for i in (1..source.addresses.len()).rev() {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            source.addresses.swap(i, (seed as usize) % (i + 1));
        }
        source.addresses.retain(|a| (a + round) % 5 != 0);
        let mut expected = std::collections::BTreeSet::new();
        for range in old_ranges {
            let lo = source.addresses.iter().position(|&a| a == old[range.start]);
            let hi = source
                .addresses
                .iter()
                .position(|&a| a == old[range.end - 1]);
            match (lo, hi) {
                (Some(a), Some(b)) => expected.extend(a.min(b)..=a.max(b)),
                (Some(a), None) | (None, Some(a)) => {
                    expected.insert(a);
                }
                (None, None) => {}
            }
        }
        source.version += 1;
        rig.frame(&source, &mut state, vec![]);
        assert_eq!(
            state
                .selection
                .iter()
                .collect::<std::collections::BTreeSet<_>>(),
            expected,
            "round={round}"
        );
        // Неснятое новое выделение приложения не переносится старым snapshot.
        state.selection.replace_range(3..5);
        source.addresses.reverse();
        source.version += 1;
        rig.frame(&source, &mut state, vec![]);
        assert_eq!(state.selection.ranges().collect::<Vec<_>>(), vec![3..5]);
    }
    // Два отрезка меняются местами, но их объединение остается прежним.
    let mut source = Document {
        addresses: (1000..1008).collect(),
        version: 1,
    };
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut state = ListingState::new();
    rig.frame(&source, &mut state, vec![]);
    state.selection.replace_ranges([1..3, 5..7]);
    rig.frame(&source, &mut state, vec![]);
    source.addresses = vec![1000, 1005, 1006, 1003, 1004, 1001, 1002, 1007];
    source.version += 1;
    let (events, _) = rig.frame(&source, &mut state, vec![]);
    assert_eq!(
        state.selection.ranges().collect::<Vec<_>>(),
        vec![1..3, 5..7]
    );
    assert!(
        !events.selection_changed,
        "событие отражает объединение, не перестановку отрезков"
    );
}

#[test]
fn non_finite_font_and_row_height_fall_back_to_sane_geometry() {
    let mut rig = Rig::new(Vec2::new(900.0, 400.0));
    rig.cfg.font_size = f32::NAN;
    rig.cfg.row_h = f32::INFINITY;
    rig.cfg.tooltip_delay = f32::INFINITY;
    let src = Fake::new(1000, 0x1000);
    let mut st = ListingState::new();
    st.font_size = Some(f32::NAN);
    for _ in 0..3 {
        rig.frame(
            &src,
            &mut st,
            vec![Event::PointerMoved(Pos2::new(300.0, 50.0))],
        );
    }
    let r = st.visible_range();
    assert!(!r.is_empty() && r.len() < 100, "окно {r:?}");
}

/// Строки с двумя символами: `mov alpha_sym, beta_sym`.
struct TwoSyms;

impl ListingSource for TwoSyms {
    fn line_count(&self) -> usize {
        200
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        out.address(0x1000 + i as u64 * 4)
            .mnemonic("mov")
            .symbol_ref("alpha_sym", SymbolId(1), None)
            .punct(", ")
            .symbol_ref("beta_sym", SymbolId(2), None);
    }
    fn find_by_address(&self, a: u64) -> Option<usize> {
        a.checked_sub(0x1000)
            .map(|d| (d / 4) as usize)
            .filter(|&i| i < 200)
    }
    fn version(&self) -> u64 {
        1
    }
}

#[test]
fn locked_highlight_uses_its_theme_role_and_wins_over_hover() {
    struct DimSymbols(bool);
    impl ListingSource for DimSymbols {
        fn line_count(&self) -> usize {
            TwoSyms.line_count()
        }
        fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
            TwoSyms.build_line(i, out);
            if self.0 {
                out.dim();
            }
        }
        fn find_by_address(&self, a: u64) -> Option<usize> {
            TwoSyms.find_by_address(a)
        }
        fn version(&self) -> u64 {
            1
        }
    }
    for dim in [false, true] {
        let source = DimSymbols(dim);
        let mut rig = Rig::new(Vec2::new(900.0, 600.0));
        rig.theme.highlight = egui::Color32::from_rgb(19, 211, 43);
        rig.theme.highlight_locked = egui::Color32::from_rgb(231, 23, 197);
        let mut state = ListingState::new();
        rig.frame(&source, &mut state, vec![]);
        let locked_key = state.visible_line(2).unwrap().0.operands[0]
            .highlight_key
            .unwrap();
        let pointer = hover_token_on_line(
            &rig,
            &source,
            &mut state,
            2.5 * rig.cfg.row_height(rig.cfg.font_size),
            |(line, token)| line == 2 && token == egui_listing::TokenRef::Operand(2),
        );
        let effective_color = |color| {
            if dim {
                egui_mods_core::color::mix_toward(color, rig.theme.bg, rig.theme.dim_mix)
            } else {
                color
            }
        };
        state.highlight.locked = Some(locked_key);
        let (_, output) = rig.frame_out(
            Id::unique("t"),
            &source,
            &mut state,
            vec![Event::PointerMoved(pointer)],
        );
        assert_ne!(state.highlight.hover, state.highlight.locked);
        assert!(
            !output
                .rects_with_fill(effective_color(rig.theme.highlight_locked))
                .is_empty()
        );
        assert!(
            output
                .rects_with_fill(effective_color(rig.theme.highlight))
                .is_empty()
        );
        state.highlight.locked = None;
        let (_, output) = rig.frame_out(
            Id::unique("t"),
            &source,
            &mut state,
            vec![Event::PointerMoved(pointer)],
        );
        assert!(
            !output
                .rects_with_fill(effective_color(rig.theme.highlight))
                .is_empty()
        );
        assert!(
            output
                .rects_with_fill(effective_color(rig.theme.highlight_locked))
                .is_empty()
        );
    }
}

#[test]
fn history_capacity_is_applied_to_existing_state_on_each_frame() {
    use egui_mods_core::history::Anchor;
    let source = Fake::new(100, 0x1000);
    let mut rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut state = ListingState::new();
    for line in 0..6 {
        state.history.push(Anchor {
            address: 0x1000 + line * 4,
            viewport_offset: line as usize,
        });
    }
    rig.cfg.history_cap = 2;
    rig.frame(&source, &mut state, vec![]);
    assert_eq!(state.history.capacity(), 2);
    assert_eq!(state.history.len(), 2);
    let current = Anchor {
        address: 0x1100,
        viewport_offset: 0,
    };
    assert_eq!(state.history.back(current).unwrap().address, 0x1014);
    assert_eq!(state.history.back(current).unwrap().address, 0x1010);
    assert!(state.history.back(current).is_none());
    rig.cfg.history_cap = 0;
    rig.frame(&source, &mut state, vec![]);
    assert_eq!(state.history.capacity(), 1);
    assert_eq!(state.history.len(), 1);
    rig.cfg.history_cap = usize::MAX;
    rig.frame(&Fake::new(0, 0), &mut state, vec![]);
    assert_eq!(state.history.capacity(), ListingConfig::MAX_HISTORY_CAP);
    assert_eq!(state.history.len(), 1);
}

#[test]
fn rename_hotkey_uses_drawn_scroll_for_hovered_symbol() {
    // snap_scroll: прокрутка 10.6 рисуется с 11-й строки. Хит-тест `N`
    // по сырому `scroll_row` промахивался на 0.4 строки и брал соседнюю.
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let src = TwoSyms;
    let mut st = ListingState::new();
    st.scroll_row = 10.6;
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    let y = 4.2 * row_h; // верхняя часть строки 15 (15 - 11 = 4)
    let p = hover_token_on_line(&rig, &src, &mut st, y, |(l, t)| {
        l == 15 && t == egui_listing::TokenRef::Operand(2)
    });
    st.cursor = Some(egui_listing::Cursor {
        line: 15,
        address: Some(0x1000 + 15 * 4),
    });
    rig.frame(&src, &mut st, vec![Event::PointerMoved(p)]);
    let mut ev = key(Key::N, Modifiers::NONE);
    ev.insert(0, Event::PointerMoved(p));
    rig.frame(&src, &mut st, ev);
    let ed = st.edit_context().expect("rename открыт");
    assert_eq!(ed.line, 15);
    assert_eq!(
        ed.token,
        Some(egui_listing::TokenRef::Operand(2)),
        "rename взял не символ под мышью"
    );
    assert_eq!(ed.old, "beta_sym");
}

/// Заголовок функции каждые 20 строк; цвет имени зависит от версии.
struct ColorHeader {
    version: u64,
}

impl ColorHeader {
    fn color(&self) -> egui::Color32 {
        if self.version == 1 {
            egui::Color32::from_rgb(200, 10, 10)
        } else {
            egui::Color32::from_rgb(10, 200, 10)
        }
    }
}

impl ListingSource for ColorHeader {
    fn line_count(&self) -> usize {
        100
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        out.address(0x1000 + i as u64 * 4);
        if i.is_multiple_of(20) {
            out.kind(LineKind::FunctionHeader)
                .label(&format!("hdr_{i}"), SymbolId(i as u64))
                .color_last(self.color())
                .keyword(" proc near");
        } else {
            out.mnemonic("nop");
        }
    }
    fn find_by_address(&self, a: u64) -> Option<usize> {
        a.checked_sub(0x1000)
            .map(|d| (d / 4) as usize)
            .filter(|&i| i < 100)
    }
    fn version(&self) -> u64 {
        self.version
    }
    fn function_header_line(&self, line: usize) -> Option<usize> {
        Some(line - line % 20)
    }
}

#[test]
fn sticky_header_follows_token_color_change() {
    let rig = Rig::new(Vec2::new(900.0, 300.0));
    let mut src = ColorHeader { version: 1 };
    let mut st = ListingState::new();
    st.scroll_row = 5.0;
    let sticky_color = |rig: &Rig, src: &ColorHeader, st: &mut ListingState| {
        let (_, gl) = rig.frame_galleys(src, st, vec![]);
        let (_, g) = gl
            .iter()
            .find(|(_, g)| g.text().starts_with("hdr_0 "))
            .expect("sticky header нарисован");
        g.job.sections[0].format.color
    };
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(sticky_color(&rig, &src, &mut st), src.color());
    src.version = 2;
    assert_eq!(
        sticky_color(&rig, &src, &mut st),
        src.color(),
        "sticky header остался со старым цветом"
    );
}

struct CachedStickySource {
    version: u64,
    label: String,
    segment: String,
    header_builds: std::cell::Cell<usize>,
}

impl ListingSource for CachedStickySource {
    fn line_count(&self) -> usize {
        1_000
    }
    fn version(&self) -> u64 {
        self.version
    }
    fn find_by_address(&self, addr: u64) -> Option<usize> {
        let i = usize::try_from(addr.checked_sub(0x1000)? / 4).ok()?;
        (i < 1_000).then_some(i)
    }
    fn function_header_line(&self, line: usize) -> Option<usize> {
        Some(line / 100 * 100)
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        out.address(0x1000 + 4 * i as u64).bytes(&[0x90]);
        if i.is_multiple_of(100) {
            self.header_builds.set(self.header_builds.get() + 1);
            out.kind(LineKind::FunctionHeader)
                .segment(&self.segment)
                .label(&format!("{}_{i}", self.label), SymbolId(i as u64));
        } else {
            out.segment(".t").mnemonic("nop");
        }
    }
}

#[test]
fn sticky_content_cache_survives_idle_style_layout_and_resets_for_source_identity() {
    let mut source = CachedStickySource {
        version: 1,
        label: "CACHE_HEADER".to_owned(),
        segment: "長いセグメントЖЖЖЖЖЖЖ".to_owned(),
        header_builds: Default::default(),
    };
    let mut rig = Rig::new(Vec2::new(1200.0, 400.0));
    rig.cfg.addr_format = egui_listing::AddrFormat::SegOffset { hex_digits: 8 };
    let mut state = ListingState::new();
    state.scroll_row = 25.0;
    for _ in 0..3 {
        rig.frame(&source, &mut state, vec![]);
    }
    assert_eq!(source.header_builds.get(), 1);
    for _ in 0..20 {
        rig.frame(&source, &mut state, vec![]);
    }
    assert_eq!(
        source.header_builds.get(),
        1,
        "idle sticky content was rebuilt"
    );
    let (_, output) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    let sticky = output
        .text_hits()
        .into_iter()
        .find(|hit| hit.text.starts_with("CACHE_HEADER_0"))
        .unwrap();
    let address = output
        .text_hits()
        .into_iter()
        .find(|hit| hit.text.starts_with(&source.segment))
        .unwrap();
    assert!(
        address.pos.x + address.galley.rect.width() <= sticky.pos.x,
        "sticky address overlaps code"
    );
    let old = sticky.galley;
    rig.theme.function = egui::Color32::from_rgb(251, 19, 73);
    let (_, output) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    let sticky = output
        .text_hits()
        .into_iter()
        .find(|hit| hit.text.starts_with("CACHE_HEADER_0"))
        .unwrap();
    assert!(!std::sync::Arc::ptr_eq(&old, &sticky.galley));
    assert_eq!(
        sticky.galley.job.sections[0].format.color,
        rig.theme.function
    );
    assert_eq!(source.header_builds.get(), 1);
    rig.cfg.addr_format = egui_listing::AddrFormat::Suffix;
    rig.cfg.mnemonic_width = 12;
    state.font_size = Some(20.0);
    rig.rig.ctx().set_pixels_per_point(1.5);
    for _ in 0..3 {
        rig.frame(&source, &mut state, vec![]);
    }
    assert_eq!(
        source.header_builds.get(),
        1,
        "style/layout change queried source header"
    );
    source.version += 1;
    source.label = "UPDATED_HEADER".to_owned();
    let (_, _, texts) = rig.frame_full(&source, &mut state, vec![]);
    assert!(
        texts
            .iter()
            .any(|text| text.starts_with("UPDATED_HEADER_0"))
    );
    assert_eq!(source.header_builds.get(), 2);
    state.scroll_row = 125.0;
    rig.frame(&source, &mut state, vec![]);
    assert_eq!(
        source.header_builds.get(),
        3,
        "new header must be built once"
    );
    for _ in 0..5 {
        rig.frame(&source, &mut state, vec![]);
    }
    assert_eq!(source.header_builds.get(), 3);
    let _ = state.reset_document();
    source.label = "OTHER_DOCUMENT".to_owned();
    state.scroll_row = 25.0;
    let (_, _, texts) = rig.frame_full(&source, &mut state, vec![]);
    assert!(
        texts
            .iter()
            .any(|text| text.starts_with("OTHER_DOCUMENT_0"))
    );
    assert_eq!(
        source.header_builds.get(),
        4,
        "same-version document must not reuse old header"
    );
}

struct ContentKeySource {
    version: u64,
    empty: bool,
    kind: LineKind,
    class: egui_listing::TokenClass,
    editable: egui_listing::EditableRole,
    color: Option<egui::Color32>,
    dim: bool,
    text: String,
    tag: egui_listing::LineTag,
}

impl ListingSource for ContentKeySource {
    fn line_count(&self) -> usize {
        200
    }
    fn version(&self) -> u64 {
        self.version
    }
    fn find_by_address(&self, addr: u64) -> Option<usize> {
        usize::try_from(addr.checked_sub(0x4000)? / 4)
            .ok()
            .filter(|&i| i < 200)
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        if self.empty {
            out.kind(LineKind::Blank);
            return;
        }
        out.address(0x4000 + i as u64 * 4)
            .bytes(&[0xAA])
            .kind(self.kind);
        if self.dim {
            out.dim();
        }
        let mut token = egui_listing::Token::new(&self.text, self.class);
        token.editable = self.editable;
        token.color = self.color;
        out.token(token);
    }
    fn line_tag(&self, _: &egui_listing::LineContext<'_>) -> Option<egui_listing::LineTag> {
        (!self.empty).then(|| self.tag.clone())
    }
}

#[test]
fn cached_content_keys_keep_idle_galleys_and_refresh_same_text_metadata() {
    use egui_listing::{EditableRole, TagKind, TokenClass};
    let mut rig = Rig::new(Vec2::new(900.0, 300.0));
    rig.cfg.sticky_header = false;
    let mut source = ContentKeySource {
        version: 0,
        empty: false,
        kind: LineKind::FunctionHeader,
        class: TokenClass::Symbol,
        editable: EditableRole::Label,
        color: None,
        dim: false,
        text: "Ж длинный неизменный символ ".repeat(128),
        tag: egui_listing::LineTag {
            text: "KEY_TAG".into(),
            kind: TagKind::Info,
        },
    };
    let mut state = ListingState::new();
    let code_galley = |rig: &Rig, source: &ContentKeySource, state: &mut ListingState| {
        let (_, galleys) = rig.frame_galleys(source, state, vec![]);
        galleys
            .into_iter()
            .find(|(_, galley)| galley.text() == source.text)
            .unwrap()
            .1
    };
    for _ in 0..4 {
        rig.frame(&source, &mut state, vec![]);
    }
    let old = code_galley(&rig, &source, &mut state);
    for _ in 0..8 {
        assert!(std::sync::Arc::ptr_eq(
            &old,
            &code_galley(&rig, &source, &mut state)
        ));
    }
    assert_eq!(old.job.sections[0].format.color, rig.theme.function);
    assert!(old.job.sections[0].format.underline.width > 0.0);
    source.editable = EditableRole::None;
    source.version += 1;
    let new = code_galley(&rig, &source, &mut state);
    assert_eq!(new.job.sections[0].format.underline.width, 0.0);
    source.kind = LineKind::Instruction;
    source.class = TokenClass::Register;
    source.version += 1;
    assert_eq!(
        code_galley(&rig, &source, &mut state).job.sections[0]
            .format
            .color,
        rig.theme.register
    );
    source.color = Some(egui::Color32::from_rgb(27, 199, 73));
    source.version += 1;
    assert_eq!(
        code_galley(&rig, &source, &mut state).job.sections[0]
            .format
            .color,
        source.color.unwrap()
    );
    source.dim = true;
    // Тег рисуется только при свободном месте после кода.
    source.text = "META_SYMBOL".into();
    source.tag.kind = TagKind::Warning;
    source.version += 1;
    let dim = code_galley(&rig, &source, &mut state);
    assert_ne!(dim.job.sections[0].format.color, source.color.unwrap());
    let (_, galleys) = rig.frame_galleys(&source, &mut state, vec![]);
    let tag = galleys
        .iter()
        .find(|(_, galley)| galley.text() == "KEY_TAG")
        .unwrap();
    assert_eq!(tag.1.job.sections[0].format.color, rig.theme.tag_warning);
    rig.theme.dim_mix = 0.8;
    assert_ne!(
        code_galley(&rig, &source, &mut state).job.sections[0]
            .format
            .color,
        dim.job.sections[0].format.color
    );
    rig.theme.tag_warning = egui::Color32::from_rgb(181, 23, 143);
    let (_, galleys) = rig.frame_galleys(&source, &mut state, vec![]);
    assert_eq!(
        galleys
            .iter()
            .find(|(_, galley)| galley.text() == "KEY_TAG")
            .unwrap()
            .1
            .job
            .sections[0]
            .format
            .color,
        rig.theme.tag_warning
    );
    state.scroll_row = 30.0;
    code_galley(&rig, &source, &mut state);
    source.text = "REPLACEMENT_TEXT".into();
    source.version += 1;
    assert_eq!(code_galley(&rig, &source, &mut state).text(), source.text);
    source.empty = true;
    source.version += 1;
    let (_, galleys) = rig.frame_galleys(&source, &mut state, vec![]);
    for (_, galley) in galleys {
        assert!(!galley.text().contains("REPLACEMENT_TEXT"));
        assert!(!galley.text().contains("KEY_TAG"));
        assert!(!galley.text().starts_with("0x"));
        assert_ne!(galley.text(), "AA");
    }
}

#[derive(Clone)]
struct RevisionRow {
    revision: u64,
    wrapped: bool,
    text: String,
    color: egui::Color32,
    target: u64,
    comment: String,
}

struct ArrowCacheSource {
    base: Fake,
    version: u64,
    arrow: JumpArrow,
    arrow_queries: std::cell::Cell<usize>,
}

impl ListingSource for ArrowCacheSource {
    fn line_count(&self) -> usize {
        self.base.line_count()
    }
    fn version(&self) -> u64 {
        self.version
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        self.base.build_line(i, out);
    }
    fn find_by_address(&self, addr: u64) -> Option<usize> {
        self.base.find_by_address(addr)
    }
    fn line_arrows(&self, _: &egui_listing::VisibleLines, out: &mut Vec<JumpArrow>) {
        self.arrow_queries.set(self.arrow_queries.get() + 1);
        out.push(self.arrow);
    }
}

#[test]
fn cached_arrow_lanes_keep_source_queries_and_fresh_direction_color_geometry() {
    let mut source = ArrowCacheSource {
        base: Fake::new(1000, 0x1000),
        version: 0,
        arrow: JumpArrow {
            from_line: 2,
            to_line: 5,
            kind: ArrowKind::Direct,
        },
        arrow_queries: std::cell::Cell::new(0),
    };
    let mut rig = Rig::new(Vec2::new(900.0, 400.0));
    rig.cfg.sticky_header = false;
    rig.theme.arrow = egui::Color32::from_rgb(29, 171, 239);
    rig.theme.arrow_conditional = egui::Color32::from_rgb(203, 67, 149);
    let mut state = ListingState::new();
    for _ in 0..4 {
        rig.frame(&source, &mut state, vec![]);
    }
    let strokes = |out: FrameOutput, color: egui::Color32| {
        out.flat_clipped()
            .into_iter()
            .filter_map(|(_, shape)| match shape {
                egui::Shape::LineSegment { points, stroke } if stroke.color == color => {
                    Some(points)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let (_, out) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    let before = strokes(out, rig.theme.arrow);
    assert_eq!(before.len(), 3);
    let queries = source.arrow_queries.get();
    for _ in 0..20 {
        rig.frame(&source, &mut state, vec![]);
    }
    assert_eq!(
        source.arrow_queries.get(),
        queries + 20,
        "fresh arrows hook must remain live"
    );
    std::mem::swap(&mut source.arrow.from_line, &mut source.arrow.to_line);
    source.arrow.kind = ArrowKind::Conditional;
    source.version += 1;
    let (_, out) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    assert!(strokes(out.clone(), rig.theme.arrow).is_empty());
    let after = strokes(out, rig.theme.arrow_conditional);
    assert_eq!(after.len(), 3);
    let vertical = |segments: &[[Pos2; 2]]| {
        *segments
            .iter()
            .find(|points| points[0].x == points[1].x)
            .unwrap()
    };
    let a = vertical(&before);
    let b = vertical(&after);
    assert_eq!(a, [b[1], b[0]], "direction is fresh despite equal interval");
    state.scroll_row = 3.0;
    let (_, out) = rig.frame_out(Id::unique("t"), &source, &mut state, vec![]);
    assert_ne!(
        vertical(&strokes(out, rig.theme.arrow_conditional)),
        b,
        "cached lanes must not cache screen coordinates"
    );
}

#[derive(Clone)]
struct RevisionSource {
    rows: Vec<RevisionRow>,
    version: u64,
    enabled: bool,
    builds: std::cell::Cell<usize>,
}

impl RevisionSource {
    fn new(n: usize, enabled: bool, text_size: usize) -> Self {
        Self {
            rows: (0..n)
                .map(|i| RevisionRow {
                    revision: 0,
                    wrapped: false,
                    text: format!("row_{i}_{}", "Ж".repeat(text_size)),
                    color: egui::Color32::from_rgb(143, 201, 77),
                    target: 0x8000 + i as u64 * 4,
                    comment: "original".into(),
                })
                .collect(),
            version: 0,
            enabled,
            builds: std::cell::Cell::new(0),
        }
    }
    fn change(&mut self, index: usize) {
        self.version += 7;
        let row = &mut self.rows[index];
        row.revision += 1;
        row.target += 4;
        row.color = egui::Color32::from_rgb(203, 91, 177);
        row.comment = format!("changed_{}", row.revision);
    }
}

impl ListingSource for RevisionSource {
    fn line_count(&self) -> usize {
        self.rows.len()
    }
    fn version(&self) -> u64 {
        self.version
    }
    fn row_revision(&self, i: usize) -> Option<u64> {
        self.enabled.then(|| self.rows[i].revision)
    }
    fn line_id(&self, i: usize) -> Option<egui_listing::LineId> {
        Some(egui_listing::LineId(i as u64))
    }
    fn find_by_address(&self, address: u64) -> Option<usize> {
        usize::try_from(address.checked_sub(0x8000)? / 4)
            .ok()
            .filter(|&i| i < self.rows.len())
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        self.builds.set(self.builds.get() + 1);
        let row = &self.rows[i];
        if row.wrapped {
            out.kind(LineKind::Comment).comment(&row.comment);
            return;
        }
        out.address(0x8000 + i as u64 * 4)
            .bytes(&[0x90])
            .mnemonic("mov")
            .address_ref(&row.text, row.target)
            .color_last(row.color)
            .comment(&row.comment);
    }
    fn line_tag(&self, ctx: &egui_listing::LineContext<'_>) -> Option<egui_listing::LineTag> {
        Some(egui_listing::LineTag {
            kind: egui_listing::TagKind::Info,
            text: format!(
                "{}:{}:{}",
                ctx.index,
                ctx.prev
                    .and_then(|line| line.comment.as_ref())
                    .map_or("-", |t| t.text.as_str()),
                ctx.next
                    .and_then(|line| line.comment.as_ref())
                    .map_or("-", |t| t.text.as_str())
            )
            .into(),
        })
    }
}

#[test]
fn local_revisions_match_full_rebuild_for_metadata_neighbors_and_skipped_versions() {
    let mut fast = RevisionSource::new(1000, true, 8);
    let mut full = fast.clone();
    full.enabled = false;
    let mut rig = Rig::new(Vec2::new(1200.0, 700.0));
    rig.cfg.sticky_header = false;
    let mut fast_state = ListingState::new();
    let mut full_state = ListingState::new();
    for _ in 0..5 {
        rig.frame(&fast, &mut fast_state, vec![]);
        rig.frame(&full, &mut full_state, vec![]);
    }
    fast.builds.set(0);
    full.builds.set(0);
    fast.change(12);
    full.change(12);
    let (_, fast_galleys) = rig.frame_galleys(&fast, &mut fast_state, vec![]);
    let (_, full_galleys) = rig.frame_galleys(&full, &mut full_state, vec![]);
    let trace = |galleys: Vec<(Pos2, std::sync::Arc<egui::Galley>)>| {
        galleys
            .into_iter()
            .map(|(pos, galley)| {
                (
                    pos,
                    galley.text().to_owned(),
                    galley
                        .job
                        .sections
                        .iter()
                        .map(|section| (section.byte_range.clone(), section.format.clone()))
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(trace(fast_galleys), trace(full_galleys));
    assert_eq!(fast_state.visible_range(), full_state.visible_range());
    for i in fast_state.visible_range() {
        assert_eq!(fast_state.visible_line(i), full_state.visible_line(i));
        assert_eq!(fast_state.visible_tag(i), full_state.visible_tag(i));
    }
    assert!(
        fast.builds.get() <= 3,
        "local update built {} rows",
        fast.builds.get()
    );
    assert!(
        full.builds.get() >= 30,
        "fallback failed to rebuild full window"
    );
    assert!(
        fast_state
            .visible_tag(11)
            .unwrap()
            .text
            .contains("changed_1")
    );
    assert!(
        fast_state
            .visible_tag(13)
            .unwrap()
            .text
            .contains("changed_1")
    );
    fast.rows[12].comment = "wrap growth ".repeat(100);
    fast.rows[12].wrapped = true;
    full.rows[12].wrapped = true;
    full.rows[12].comment.clone_from(&fast.rows[12].comment);
    fast.rows[12].revision += 1;
    full.rows[12].revision += 1;
    fast.version += 1;
    full.version += 1;
    rig.cfg.comment_column = 12;
    rig.cfg.wrap_comments = true;
    // Измененная строка занимает несколько visual rows уже в текущем кадре.
    let (_, a) = rig.frame_galleys(&fast, &mut fast_state, vec![]);
    let (_, b) = rig.frame_galleys(&full, &mut full_state, vec![]);
    assert_eq!(trace(a), trace(b));
    fast.enabled = false;
    fast.version += 1;
    fast.builds.set(0);
    rig.frame(&fast, &mut fast_state, vec![]);
    assert!(
        fast.builds.get() >= 30,
        "Some→None must use conservative fallback"
    );
}

#[test]
#[ignore = "release pilot: two strategies in one build; run explicitly"]
fn local_revision_release_pilot() {
    use std::time::Instant;
    for size in [8, 512] {
        let mut sources = [
            RevisionSource::new(1000, false, size),
            RevisionSource::new(1000, true, size),
        ];
        let mut states = [ListingState::new(), ListingState::new()];
        // Раздельные Context исключают взаимное вытеснение font layout cache.
        let mut rigs = [
            Rig::new(Vec2::new(1200.0, 700.0)),
            Rig::new(Vec2::new(1200.0, 700.0)),
        ];
        for rig in &mut rigs {
            rig.cfg.sticky_header = false;
        }
        let mut samples = [Vec::new(), Vec::new()];
        for k in 0..2 {
            for _ in 0..5 {
                rigs[k].frame(&sources[k], &mut states[k], vec![]);
            }
        }
        for round in 0..61 {
            for offset in 0..2 {
                let k = (round + offset) % 2;
                sources[k].change(12);
                let start = Instant::now();
                std::hint::black_box(rigs[k].frame(&sources[k], &mut states[k], vec![]));
                samples[k].push(start.elapsed().as_nanos());
            }
        }
        for (k, times) in samples.iter_mut().enumerate() {
            times.sort_unstable();
            println!(
                "revision_pilot chars={size} cached={} median_ns={} p95_ns={} builds={}",
                k == 1,
                times[30],
                times[57],
                sources[k].builds.get()
            );
        }
    }
}

// ─── Огромные документы: геометрия не зависит от длины ────────────────

/// Адреса, нарисованные в колонке адреса (`AddrFormat::Compact`), по Y
/// сверху вниз.
fn painted_addresses(gl: &[(Pos2, std::sync::Arc<egui::Galley>)]) -> Vec<(f32, u64)> {
    let mut rows: Vec<(f32, u64)> = gl
        .iter()
        .filter_map(|(p, g)| {
            let hex = g.text().strip_prefix("0x")?;
            Some((p.y, u64::from_str_radix(hex.trim(), 16).ok()?))
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows
}

/// Регрессия VectRE (2026-09-24, дамп ~1 ГБ): Y строки считался в f32 в
/// пикселях всего документа (`line * row_h - scroll_y`), и на строке
/// ≈ 69 M шаг f32 (128 px) клал по 7–8 строк на один Y. Каждая видимая
/// строка обязана стоять на своём Y с шагом ровно `row_h`, колесо — на
/// любой глубине сдвигать окно, клик — попадать в нарисованную строку.
#[test]
fn huge_document_far_jump_paints_one_line_per_row() {
    const N: usize = 100_000_000;
    let src = Fake::new(N, 0);
    let mut rig = Rig::new(Vec2::new(1000.0, 700.0));
    // Sticky header рисует заголовок функции поверх первой строки — здесь
    // проверяются только строки тела.
    rig.cfg.sticky_header = false;
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    for target in [69_206_016usize, N - 5, 16_777_217, 1_000_003] {
        let mut st = ListingState::new();
        st.scroll_to_line(target);
        rig.frame(&src, &mut st, vec![]);
        let (_, gl) = rig.frame_galleys(&src, &mut st, vec![]);
        let rows = painted_addresses(&gl);
        assert!(rows.len() > 10, "{target}: мало строк: {}", rows.len());
        for w in rows.windows(2) {
            assert!(
                (w[1].0 - w[0].0 - row_h).abs() < 0.01 && w[1].1 == w[0].1 + 4,
                "{target}: строки {:?} и {:?} — шаг {} px, ждали {row_h}",
                w[0],
                w[1],
                w[1].0 - w[0].0
            );
        }
        assert!(
            rows.iter().any(|&(_, a)| a == target as u64 * 4),
            "{target}: цель не нарисована"
        );
        assert_eq!(st.cursor_line(), Some(target));
    }

    // Колесо на глубине 69 M: малый шаг не теряется (f32 `scroll_row`
    // там квантуется по 8 строк), окно сдвигается на прокрученное.
    let mut st = ListingState::new();
    st.scroll_to_line(69_206_016);
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, vec![]);
    let hover = Pos2::new(500.0, 300.0);
    rig.frame(&src, &mut st, vec![Event::PointerMoved(hover)]);
    let before = st.scroll_row;
    rig.frame(
        &src,
        &mut st,
        wheel(Vec2::new(0.0, -row_h), Modifiers::NONE),
    );
    for _ in 0..30 {
        rig.frame(&src, &mut st, vec![]);
    }
    let moved = st.scroll_row - before;
    assert!(
        moved > 0.5 && moved < 2.0,
        "колесо на 1 строку сдвинуло на {moved}"
    );
    let (_, gl) = rig.frame_galleys(&src, &mut st, vec![]);
    let rows = painted_addresses(&gl);
    for w in rows.windows(2) {
        assert!(
            (w[1].0 - w[0].0 - row_h).abs() < 0.01,
            "после колеса: {w:?}"
        );
    }

    // Клик по нарисованной строке выбирает именно её.
    let (y, addr) = rows[rows.len() / 2];
    rig.frame(&src, &mut st, click(Pos2::new(500.0, y + 1.0)));
    assert_eq!(st.cursor_line(), Some((addr / 4) as usize));
}

#[cfg(feature = "knowledge")]
#[test]
fn knowledge_locale_switch_retags_visible_lines() {
    use egui_listing::knowledge::{Knowledge, Locale};
    struct Prolog;
    impl ListingSource for Prolog {
        fn line_count(&self) -> usize {
            3
        }
        fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
            out.address(0x1000 + i as u64);
            match i {
                0 => {
                    out.mnemonic("push").register("rbp");
                }
                1 => {
                    out.mnemonic("mov")
                        .register("rbp")
                        .punct(", ")
                        .register("rsp");
                }
                _ => {
                    out.mnemonic("ret");
                }
            }
        }
        fn find_by_address(&self, a: u64) -> Option<usize> {
            a.checked_sub(0x1000).map(|d| d as usize).filter(|&i| i < 3)
        }
        fn version(&self) -> u64 {
            1
        }
    }
    let mut rig = Rig::new(Vec2::new(900.0, 400.0));
    rig.cfg.knowledge = Some(Knowledge {
        locale: Locale::En,
        ..Knowledge::default()
    });
    let mut st = ListingState::new();
    rig.frame(&Prolog, &mut st, vec![]);
    let tags = |st: &ListingState| -> Vec<String> {
        (0..3)
            .filter_map(|l| st.visible_tag(l).map(|t| t.text.to_string()))
            .collect()
    };
    let en = tags(&st);
    assert!(!en.is_empty(), "пролог распознан");
    rig.cfg.knowledge = Some(Knowledge {
        locale: Locale::Ru,
        ..Knowledge::default()
    });
    rig.frame(&Prolog, &mut st, vec![]);
    let ru = tags(&st);
    assert_eq!(ru.len(), en.len());
    assert_ne!(ru, en, "теги остались на прежнем языке");
}

#[test]
fn bookmark_slot_defaults_are_alt_goto_and_ctrl_alt_set() {
    let km = egui_listing::KeyMap::default();
    assert_eq!(km.bookmark_slot_goto, Modifiers::ALT);
    assert_eq!(km.bookmark_slot_set, Modifiers::COMMAND | Modifiers::ALT);
    let source = Fake::new(100, 0x1000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut state = ListingState::new();
    state.scroll_to_line(5);
    rig.frame(&source, &mut state, vec![]);
    rig.rig
        .ctx()
        .memory_mut(|m| m.request_focus(Id::unique("t")));
    state.goto_address(0x1000 + 11 * 4);
    rig.frame(&source, &mut state, vec![]);
    // Ctrl+цифра и Ctrl+Shift+цифра слот не назначают.
    for m in [Modifiers::COMMAND, Modifiers::COMMAND | Modifiers::SHIFT] {
        rig.frame(&source, &mut state, key(Key::Num1, m));
        assert_eq!(state.bookmarks.slot(1), None, "{m:?}");
    }
    rig.frame(
        &source,
        &mut state,
        key(Key::Num1, Modifiers::COMMAND | Modifiers::ALT),
    );
    assert_eq!(state.bookmarks.slot(1), Some(0x1000 + 11 * 4));
    state.scroll_to_line(20);
    state.goto_address(0x1000 + 20 * 4);
    rig.frame(&source, &mut state, vec![]);
    // Ctrl+1 не переходит; Alt+1 переходит.
    rig.frame(&source, &mut state, key(Key::Num1, Modifiers::COMMAND));
    rig.frame(&source, &mut state, vec![]);
    assert_eq!(state.cursor_line(), Some(20));
    rig.frame(&source, &mut state, key(Key::Num1, Modifiers::ALT));
    rig.frame(&source, &mut state, vec![]);
    assert_eq!(state.cursor_line(), Some(11));
}

/// Панели и контекстное меню красятся скином `theme.overlay`: фон — `bg`,
/// текст — `fg`; две панели стоят друг под другом (`CardStack`) у одного края.
#[test]
fn panels_and_context_menu_use_overlay_skin() {
    let source = Fake::new(100, 0x1000);
    let mut rig = Rig::new(Vec2::new(900.0, 600.0));
    rig.rig = TestRig::new(rig.size)
        .sync_modifiers(ModifierSync::FromKeys)
        .dt(0.1);
    let bg = egui::Color32::from_rgb(31, 41, 55);
    let fg = egui::Color32::from_rgb(2, 200, 150);
    rig.theme.overlay.bg = bg;
    rig.theme.overlay.fg = fg;
    let mut state = ListingState::new();
    rig.frame(&source, &mut state, vec![]);
    state.bookmark_popup = true;
    state.mark_list_popup = true;
    let mut out = FrameOutput::default();
    for _ in 0..4 {
        out = rig
            .frame_out(Id::unique("t"), &source, &mut state, vec![])
            .1;
    }
    // Текст панелей — цвета скина: заголовок (strong) — акцент, пояснение —
    // `fg_dim`; цвет секции запекается в галлею.
    let color_of = |out: &FrameOutput, text: &str| {
        out.find_text(text)
            .map(|h| h.galley.job.sections[0].format.color)
    };
    let skin = rig.theme.overlay;
    assert_eq!(color_of(&out, "Закладки  (0)"), Some(skin.accent));
    assert_eq!(color_of(&out, "Маркеры  (0)"), Some(skin.accent));
    assert_eq!(
        color_of(&out, "нет закладок — Ctrl+B на строке"),
        Some(skin.fg_dim)
    );
    let mut cards: Vec<egui::Rect> = out
        .rects_with_fill(bg)
        .into_iter()
        .map(|r| r.rect)
        .filter(|r| r.width() > 300.0)
        .collect();
    cards.sort_by(|a, b| a.top().total_cmp(&b.top()));
    assert_eq!(cards.len(), 2, "две панели в overlay.bg: {cards:?}");
    assert!((cards[0].right() - cards[1].right()).abs() < 1.0);
    assert!(
        cards[1].top() >= cards[0].bottom(),
        "панели не пересекаются: {cards:?}"
    );
    assert!(
        cards[1].top() - cards[0].bottom() < 30.0,
        "вторая сразу под первой: {cards:?}"
    );

    // Контекстное меню — в том же скине.
    state.close_overlays();
    rig.frame(&source, &mut state, vec![]);
    rig.frame(
        &source,
        &mut state,
        ev::right_click(Pos2::new(400.0, 40.0), Modifiers::NONE),
    );
    for _ in 0..3 {
        out = rig
            .frame_out(Id::unique("t"), &source, &mut state, vec![])
            .1;
    }
    assert!(out.texts().iter().any(|t| t.contains("Перейти к адресу")));
    assert!(
        out.rects_with_fill(bg)
            .iter()
            .any(|r| r.rect.width() > 100.0),
        "меню в overlay.bg"
    );
    assert_eq!(
        out.find_text("Перейти к адресу…  Ctrl+G").map(|h| h.color),
        Some(fg),
        "текст меню в overlay.fg"
    );
}

/// Каждое действие пользователя с закладкой доходит до приложения: слот
/// (со снятием с прежнего адреса), повтор без эффекта, удаление из списка.
#[test]
fn bookmark_changes_report_slots_and_list_removal() {
    let source = Fake::new(100, 0x1000);
    let mut rig = Rig::new(Vec2::new(900.0, 600.0));
    rig.rig = TestRig::new(rig.size)
        .sync_modifiers(ModifierSync::FromKeys)
        .with_accesskit();
    let mut state = ListingState::new();
    rig.frame(&source, &mut state, vec![]);
    rig.rig
        .ctx()
        .memory_mut(|m| m.request_focus(Id::unique("t")));
    let set_slot = |state: &mut ListingState, addr: u64| {
        state.goto_address(addr);
        rig.frame(&source, state, vec![]);
        rig.frame(
            &source,
            state,
            key(Key::Num1, Modifiers::COMMAND | Modifiers::ALT),
        )
        .0
    };
    let summary = |ev: &egui_listing::ListingEvents| -> Vec<(u64, Option<Option<u8>>)> {
        ev.bookmark_changes
            .iter()
            .map(|c| (c.addr, c.entry.as_ref().map(|e| e.slot)))
            .collect()
    };

    let ev = set_slot(&mut state, 0x1008);
    assert_eq!(ev.bookmark_toggled, Some((0x1008, true)));
    assert_eq!(summary(&ev), [(0x1008, Some(Some(1)))]);
    // Тот же слот на том же адресе — изменения нет.
    let ev = set_slot(&mut state, 0x1008);
    assert_eq!(ev.bookmark_toggled, None);
    assert!(ev.bookmark_changes.is_empty());
    // Перенос: прежний адрес остался закладкой без слота.
    let ev = set_slot(&mut state, 0x1010);
    assert_eq!(
        summary(&ev),
        [(0x1008, Some(None)), (0x1010, Some(Some(1)))]
    );

    state.bookmark_popup = true;
    let mut out = rig
        .frame_out(Id::unique("t"), &source, &mut state, vec![])
        .1;
    for _ in 0..3 {
        out = rig
            .frame_out(Id::unique("t"), &source, &mut state, vec![])
            .1;
    }
    let update = out.accesskit_update().expect("AccessKit");
    let bounds = update
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some("Удалить закладку"))
        .and_then(|(_, n)| n.bounds())
        .expect("крестик первой закладки");
    let at = Pos2::new(
        ((bounds.x0 + bounds.x1) / 2.0) as f32,
        ((bounds.y0 + bounds.y1) / 2.0) as f32,
    );
    let mut removed = Vec::new();
    let mut toggled = None;
    for events in [vec![Event::PointerMoved(at)], click(at), vec![]] {
        let (ev, _) = rig.frame(&source, &mut state, events);
        removed.extend(summary(&ev));
        toggled = toggled.or(ev.bookmark_toggled);
    }
    assert_eq!(removed, [(0x1008, None)]);
    assert_eq!(toggled, Some((0x1008, false)));
    assert!(!state.bookmarks.contains(0x1008));
}

#[test]
fn history_skips_missing_addresses_and_reports_when_none_resolve() {
    let mut src = Fake::new(1000, 0x1000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, click(Pos2::new(400.0, 100.0)));
    let addr = |line: u64| 0x1000 + line * 4;
    for line in [5, 900, 10] {
        st.goto_address(addr(line));
        rig.frame(&src, &mut st, vec![]);
    }
    // Строк стало меньше: 900-й больше нет.
    src.n = 100;
    src.version += 1;
    rig.frame(&src, &mut st, vec![]);
    let (ev, _) = rig.frame(&src, &mut st, key(Key::ArrowLeft, Modifiers::ALT));
    assert_eq!(ev.navigated, Some(addr(5)));
    assert!(ev.follow_failed.is_none());
    // Адрес вернулся — точка не потерялась.
    src.n = 1000;
    src.version += 1;
    rig.frame(&src, &mut st, vec![]);
    let (ev, _) = rig.frame(&src, &mut st, key(Key::ArrowRight, Modifiers::ALT));
    assert_eq!(ev.navigated, Some(addr(900)));
    // Осталась одна недоступная точка: отказ, история на месте.
    st.goto_address(addr(10));
    rig.frame(&src, &mut st, vec![]);
    st.history.retain(|a| a.address == addr(900));
    src.n = 100;
    src.version += 1;
    rig.frame(&src, &mut st, vec![]);
    for _ in 0..2 {
        let (ev, _) = rig.frame(&src, &mut st, key(Key::ArrowLeft, Modifiers::ALT));
        assert_eq!(
            ev.follow_failed,
            Some(egui_listing::LinkTarget::Address(addr(900)))
        );
        assert_eq!(st.cursor_line(), Some(10));
        assert_eq!(st.history.len(), 1);
    }
}

#[test]
fn zoom_reset_and_column_menu_report_view_changed() {
    let src = Fake::new(100, 0x1000);
    let mut rig = Rig::new(Vec2::new(900.0, 600.0));
    rig.cfg.font_zoom = true;
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let p = Pos2::new(400.0, 100.0);
    rig.frame(&src, &mut st, click(p));
    let (ev, _) = rig.frame(
        &src,
        &mut st,
        vec![Event::PointerMoved(p), Event::Zoom(1.2)],
    );
    assert!(ev.view_changed && st.font_size.is_some());
    assert!(!rig.frame(&src, &mut st, vec![]).0.view_changed);
    let (ev, _) = rig.frame(&src, &mut st, key(Key::Num0, Modifiers::COMMAND));
    assert!(ev.view_changed && st.font_size.is_none());
    // Программная смена, даже `NaN`, — не событие пользователя.
    st.font_size = Some(f32::NAN);
    assert!(!rig.frame(&src, &mut st, vec![]).0.view_changed);
    st.font_size = None;

    // Контекстное меню → «Колонки» → «Байты».
    rig.frame(&src, &mut st, ev::right_click(p, Modifiers::NONE));
    let mut changed = 0;
    for label in ["Колонки", "Байты"] {
        let mut at = None;
        for _ in 0..20 {
            let (ev, out) = rig.frame_out(Id::unique("t"), &src, &mut st, vec![]);
            assert!(!ev.view_changed);
            at = out
                .text_hits()
                .into_iter()
                .filter(|h| h.text.starts_with(label))
                .max_by(|a, b| a.pos.y.total_cmp(&b.pos.y));
        }
        let at = at.unwrap_or_else(|| panic!("нет пункта {label}")).pos + Vec2::splat(4.0);
        rig.frame(&src, &mut st, vec![Event::PointerMoved(at)]);
        changed += u32::from(rig.frame(&src, &mut st, click(at)).0.view_changed);
    }
    assert!(st.hide_bytes);
    assert_eq!(changed, 1);
}

#[test]
fn drag_autoscroll_speed_does_not_depend_on_the_frame_rate() {
    let distance = |fps: usize| {
        let src = Fake::new(10_000, 0x1000);
        let mut rig = Rig::new(Vec2::new(900.0, 300.0));
        rig.cfg.snap_scroll = false;
        let mut st = ListingState::new();
        rig.frame(&src, &mut st, vec![]);
        rig.frame(&src, &mut st, press(Pos2::new(400.0, 100.0)));
        for y in [150.0, 250.0, 320.0] {
            rig.frame(
                &src,
                &mut st,
                vec![Event::PointerMoved(Pos2::new(420.0, y))],
            );
        }
        rig.rig.set_dt(1.0 / fps as f64);
        rig.rig.set_predicted_dt(1.0 / fps as f32);
        rig.frame(&src, &mut st, vec![]);
        let start = st.scroll_row;
        for _ in 0..fps / 2 {
            rig.frame(&src, &mut st, vec![]);
        }
        st.scroll_row - start
    };
    let (slow, fast) = (distance(30), distance(240));
    assert!(slow > 20.0, "{slow}");
    assert!((slow - fast).abs() < slow * 0.05, "{slow} и {fast}");
}

#[test]
fn wheel_scrolls_the_listing_or_the_parent_but_not_both() {
    let src = Fake::new(1000, 0x1000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    let show = |st: &mut ListingState, events: Vec<Event>| {
        let mut outer = 0.0;
        rig.rig.frame(events, |ui| {
            outer = egui::ScrollArea::vertical()
                .animated(false)
                .show(ui, |ui| {
                    ui.allocate_ui(Vec2::new(700.0, 200.0), |ui| {
                        listing(
                            ui,
                            Id::unique("wheel"),
                            &src,
                            &rig.cfg,
                            &rig.theme,
                            &rig.keymap,
                            st,
                        );
                    });
                    ui.allocate_space(Vec2::new(10.0, 2000.0));
                })
                .state
                .clamped_offset()
                .y;
        });
        outer
    };
    let wheel = |st: &mut ListingState| {
        let mut outer = show(
            st,
            vec![
                Event::PointerMoved(Pos2::new(300.0, 100.0)),
                ev::wheel(Vec2::new(0.0, -60.0), Modifiers::NONE),
            ],
        );
        for _ in 0..30 {
            outer = show(st, vec![]);
        }
        outer
    };
    show(&mut st, vec![]);
    let outer = wheel(&mut st);
    assert!(st.scroll_row > 1.0);
    assert_eq!(outer, 0.0, "родитель стоит");
    // У нижнего края колесо остаётся родителю.
    st.scroll_row = f64::MAX;
    show(&mut st, vec![]);
    let bottom = st.scroll_row;
    let outer = wheel(&mut st);
    assert_eq!(st.scroll_row, bottom);
    assert!(outer > 30.0, "{outer}");
}

#[test]
fn hint_title_font_is_the_sources_choice() {
    struct Src(Fake, Option<egui_hint::HintFont>);
    impl ListingSource for Src {
        fn line_count(&self) -> usize {
            self.0.line_count()
        }
        fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
            self.0.build_line(i, out);
        }
        fn find_by_address(&self, a: u64) -> Option<usize> {
            self.0.find_by_address(a)
        }
        fn version(&self) -> u64 {
            1
        }
        fn hint(&self, _: &egui_listing::LineContext<'_>, out: &mut egui_listing::Hint) -> bool {
            if let Some(font) = self.1 {
                out.font(font);
            }
            out.title("Прокси-заголовок");
            true
        }
    }
    for (font, family) in [
        (None, egui::FontFamily::Monospace),
        (
            Some(egui_hint::HintFont::Proportional),
            egui::FontFamily::Proportional,
        ),
    ] {
        let mut rig = Rig::new(Vec2::new(900.0, 400.0));
        rig.cfg.tooltip_delay = 0.0;
        let src = Src(Fake::new(100, 0x1000), font);
        let mut st = ListingState::new();
        rig.frame(&src, &mut st, vec![]);
        let row_h = rig.cfg.row_height(rig.cfg.font_size);
        let p = hover_token_on_line(&rig, &src, &mut st, 1.5 * row_h, |(l, _)| l == 1);
        let title = (0..30)
            .find_map(|_| {
                let (_, out) =
                    rig.frame_out(Id::unique("t"), &src, &mut st, vec![Event::PointerMoved(p)]);
                out.find_text("Прокси-заголовок")
            })
            .expect("подсказка");
        assert_eq!(title.galley.job.sections[0].format.font_id.family, family);
    }
}

#[test]
fn mark_swatches_are_named_and_popup_rows_show_keyboard_focus() {
    let src = Fake::new(100, 0x1000);
    let mut rig = Rig::new(Vec2::new(900.0, 600.0));
    rig.rig = TestRig::new(rig.size)
        .sync_modifiers(ModifierSync::FromKeys)
        .with_accesskit();
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, click(Pos2::new(400.0, 100.0)));
    rig.frame(&src, &mut st, key(Key::M, Modifiers::NONE));
    let mut out = FrameOutput::default();
    for _ in 0..3 {
        out = rig.frame_out(Id::unique("t"), &src, &mut st, vec![]).1;
    }
    let update = out.accesskit_update().expect("accesskit");
    for (name, _) in rig.theme.mark_palette {
        let node = update
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(name))
            .unwrap_or_else(|| panic!("нет цвета {name}"));
        assert_eq!(node.1.role(), egui::accesskit::Role::RadioButton);
    }

    // Список закладок: Tab доходит до строки, рамка акцентом внутри неё.
    st.close_overlays();
    st.bookmarks.toggle(0x1010, "метка");
    st.bookmark_popup = true;
    let accent = rig.theme.overlay.accent;
    let ringed = |out: &FrameOutput| {
        out.rects()
            .iter()
            .any(|r| r.stroke.color == accent && r.stroke.width == 1.0 && r.rect.width() > 200.0)
    };
    rig.frame(&src, &mut st, vec![]);
    rig.rig.ctx().memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
    let mut seen = false;
    for _ in 0..12 {
        rig.frame(&src, &mut st, key(Key::Tab, Modifiers::NONE));
        out = rig.frame_out(Id::unique("t"), &src, &mut st, vec![]).1;
        seen |= ringed(&out);
    }
    assert!(seen, "фокус строки списка не виден");
}
