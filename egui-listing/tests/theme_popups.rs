//! Тема popup проверяется по реальным фигурам и сохраненным маркерам.

use egui::{Color32, Event, Id, Key, Modifiers, Pos2};
use egui_listing::{
    BulkFailure, BulkKind, BulkOutcome, BulkStage, BulkStatus, CopyFormat, KeyMap, LineBuilder,
    ListingConfig, ListingEvents, ListingSource, ListingState, ListingTheme, Mark, listing,
};
use egui_mods_core::overlay::OverlaySkin;
use egui_test_rig::{FrameOutput, ModifierSync, Rig, ev};

struct Source(usize);
impl ListingSource for Source {
    fn line_count(&self) -> usize {
        self.0
    }
    fn version(&self) -> u64 {
        1
    }
    fn find_by_address(&self, address: u64) -> Option<usize> {
        address
            .checked_sub(0x1000)
            .map(|offset| (offset / 4) as usize)
            .filter(|&index| index < self.0)
    }
    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>) {
        out.address(0x1000 + index as u64 * 4).mnemonic("nop");
    }
}

fn frame(
    rig: &Rig,
    source: &dyn ListingSource,
    state: &mut ListingState,
    cfg: &ListingConfig,
    theme: &ListingTheme,
    input: Vec<Event>,
) -> (ListingEvents, FrameOutput) {
    let mut events = ListingEvents::default();
    let output = rig.frame(input, |ui| {
        ui.label("Foreign UI");
        events = listing(
            ui,
            Id::unique("theme_listing"),
            source,
            cfg,
            theme,
            &KeyMap::default(),
            state,
        );
    });
    (events, output)
}

fn warm(
    rig: &Rig,
    source: &dyn ListingSource,
    state: &mut ListingState,
    cfg: &ListingConfig,
    theme: &ListingTheme,
) {
    for _ in 0..3 {
        frame(rig, source, state, cfg, theme, vec![]);
    }
}

fn text_color(output: &FrameOutput, text: &str, color: Color32) -> bool {
    output.find_text(text).is_some_and(|hit| {
        hit.galley.job.sections.iter().any(|section| {
            if section.format.color == Color32::PLACEHOLDER {
                hit.color == color
            } else {
                section.format.color == color
            }
        })
    })
}

fn button_center(output: &FrameOutput, text: &str) -> Pos2 {
    let hit = output
        .find_text(text)
        .unwrap_or_else(|| panic!("нет кнопки {text:?}: {:?}", output.texts()));
    hit.pos + hit.galley.rect.center().to_vec2()
}

/// Подпись кнопки «Поставить» в окне маркера: значок Enter — из egui-icons.
fn set_label() -> String {
    format!(
        "Поставить  {}",
        egui_icons::icons::ICON_KEYBOARD_RETURN.codepoint
    )
}

#[test]
fn popup_close_error_frame_and_context_menu_use_local_roles_without_global_style_changes() {
    // Проверяем окончательные цвета после Area fade-in, а не их прозрачный переход.
    let rig = Rig::new([900.0, 600.0]).dt(0.1);
    let foreign = Color32::from_rgb(7, 245, 13);
    let mut visuals = egui::Visuals::light();
    visuals.override_text_color = Some(foreign);
    visuals.window_fill = Color32::from_rgb(230, 17, 150);
    visuals.text_edit_bg_color = Some(Color32::from_rgb(230, 17, 150));
    rig.ctx().set_visuals(visuals.clone());
    let theme = ListingTheme {
        overlay: OverlaySkin {
            close: Color32::from_rgb(12, 210, 230),
            danger: Color32::from_rgb(225, 35, 178),
            bg: Color32::from_rgb(32, 37, 44),
            ..OverlaySkin::dark()
        },
        ..ListingTheme::dark()
    };
    let cfg = ListingConfig::default();
    let source = Source(20);
    let mut state = ListingState::new();
    warm(&rig, &source, &mut state, &cfg, &theme);
    state.open_goto();
    state.goto.as_mut().unwrap().error = Some("Invalid address".into());
    let mut output = FrameOutput::default();
    for _ in 0..3 {
        output = frame(&rig, &source, &mut state, &cfg, &theme, vec![]).1;
    }
    assert!(has_line_color(&output, theme.overlay.close));
    assert!(text_color(&output, "Invalid address", theme.overlay.danger));
    assert!(text_color(&output, "Foreign UI", foreign));
    assert!(!output.rects_with_fill(theme.overlay.bg).is_empty());
    assert_eq!(rig.ctx().global_style().visuals, visuals);
    state.close_overlays();
    frame(&rig, &source, &mut state, &cfg, &theme, vec![]);
    frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        &theme,
        ev::right_click(Pos2::new(450.0, 100.0), Modifiers::NONE),
    );
    for _ in 0..3 {
        output = frame(&rig, &source, &mut state, &cfg, &theme, vec![]).1;
    }
    assert!(output.has_text("Перейти к адресу…  Ctrl+G"));
    assert!(!output.rects_with_fill(theme.overlay.bg).is_empty());
    assert_eq!(rig.ctx().global_style().visuals, visuals);
}

#[test]
fn mark_picker_color_is_the_applied_color_including_public_out_of_range_index() {
    let rig = Rig::new([900.0, 600.0]).dt(0.1);
    let mut theme = ListingTheme::dark();
    theme.mark_palette[5] = ("custom", Color32::from_rgb(19, 217, 143));
    let cfg = ListingConfig::default();
    let source = Source(20);
    let mut state = ListingState::new();
    warm(&rig, &source, &mut state, &cfg, &theme);
    state.open_mark_popup_for(vec![0x1000], "label", usize::MAX);
    let mut output = FrameOutput::default();
    for _ in 0..3 {
        output = frame(&rig, &source, &mut state, &cfg, &theme, vec![]).1;
    }
    assert_eq!(state.mark_popup().unwrap().color_idx, 5);
    assert!(!output.rects_with_fill(theme.mark_palette[5].1).is_empty());
    let click = ev::click(button_center(&output, &set_label()), Modifiers::NONE);
    let (events, _) = frame(&rig, &source, &mut state, &cfg, &theme, click);
    let change = events.mark_changed.expect("применен маркер");
    assert_eq!(change.mark.unwrap().color, theme.mark_palette[5].1);
    assert_eq!(
        state.marks.get(0x1000).unwrap().color,
        theme.mark_palette[5].1
    );
}

#[test]
fn delayed_gather_preserves_existing_color_across_theme_change_until_explicit_palette_click() {
    let rig = Rig::new([900.0, 600.0])
        .dt(0.1)
        .sync_modifiers(ModifierSync::FromKeys);
    let source = Source(20);
    let mut cfg = ListingConfig::default();
    cfg.bulk_limits.rows_per_frame = 2;
    cfg.bulk_limits.millis_per_frame = 16.0;
    let mut theme = ListingTheme::dark();
    let original = theme.mark_palette[4].1;
    let replacement = Color32::from_rgb(11, 213, 193);
    let mut state = ListingState::new();
    state.marks.set(
        0x1000,
        Mark {
            color: original,
            label: "old".into(),
        },
    );
    warm(&rig, &source, &mut state, &cfg, &theme);
    state.selection.replace_range(0..20);
    rig.ctx()
        .memory_mut(|memory| memory.request_focus(Id::unique("theme_listing")));
    frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        &theme,
        ev::key(Key::M, Modifiers::NONE),
    );
    assert!(state.mark_popup().is_none(), "Gather еще продолжается");
    theme.mark_palette[4] = ("replacement", replacement);
    let mut output = FrameOutput::default();
    for _ in 0..30 {
        output = frame(&rig, &source, &mut state, &cfg, &theme, vec![]).1;
        if state.mark_popup().is_some() {
            break;
        }
    }
    assert!(state.mark_popup().is_some());
    state.set_mark_popup_label("new");
    for _ in 0..3 {
        output = frame(&rig, &source, &mut state, &cfg, &theme, vec![]).1;
    }
    assert!(
        !output.rects_with_fill(original).is_empty(),
        "исходный цвет виден отдельным swatch"
    );
    frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        &theme,
        ev::click(button_center(&output, &set_label()), Modifiers::NONE),
    );
    for _ in 0..20 {
        frame(&rig, &source, &mut state, &cfg, &theme, vec![]);
    }
    assert_eq!(state.marks.get(0x1000).unwrap().color, original);
    assert_eq!(state.marks.get(0x1000).unwrap().label, "new");
    state.selection.clear();
    state.cursor = Some(egui_listing::Cursor {
        line: 0,
        address: Some(0x1000),
    });
    rig.ctx()
        .memory_mut(|memory| memory.request_focus(Id::unique("theme_listing")));
    frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        &theme,
        ev::key(Key::M, Modifiers::NONE),
    );
    for _ in 0..3 {
        output = frame(&rig, &source, &mut state, &cfg, &theme, vec![]).1;
    }
    let swatch = output
        .rects_with_fill(replacement)
        .into_iter()
        .find(|rect| rect.rect.width() == 18.0)
        .expect("новый слот палитры виден");
    frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        &theme,
        ev::click(swatch.rect.center(), Modifiers::NONE),
    );
    output = frame(&rig, &source, &mut state, &cfg, &theme, vec![]).1;
    frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        &theme,
        ev::click(button_center(&output, &set_label()), Modifiers::NONE),
    );
    assert_eq!(state.marks.get(0x1000).unwrap().color, replacement);

    // Публичное поле также является выбором палитры: иной индекс должен
    // отменить managed сохранение исходного цвета без нажатия swatch.
    rig.ctx()
        .memory_mut(|memory| memory.request_focus(Id::unique("theme_listing")));
    frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        &theme,
        ev::key(Key::M, Modifiers::NONE),
    );
    assert_eq!(state.mark_popup().unwrap().color_idx, 4);
    state.select_mark_popup_color(0);
    for _ in 0..3 {
        output = frame(&rig, &source, &mut state, &cfg, &theme, vec![]).1;
    }
    frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        &theme,
        ev::click(button_center(&output, &set_label()), Modifiers::NONE),
    );
    assert_eq!(
        state.marks.get(0x1000).unwrap().color,
        theme.mark_palette[0].1
    );

    // MAX — явное присваивание, даже когда нормализация снова даст слот 5.
    state.marks.set(
        0x1000,
        Mark {
            color: theme.mark_palette[5].1,
            label: "old slot 5".into(),
        },
    );
    rig.ctx()
        .memory_mut(|memory| memory.request_focus(Id::unique("theme_listing")));
    frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        &theme,
        ev::key(Key::M, Modifiers::NONE),
    );
    assert_eq!(state.mark_popup().unwrap().color_idx, 5);
    theme.mark_palette[5].1 = Color32::from_rgb(217, 129, 17);
    state.select_mark_popup_color(usize::MAX);
    for _ in 0..3 {
        output = frame(&rig, &source, &mut state, &cfg, &theme, vec![]).1;
    }
    assert_eq!(state.mark_popup().unwrap().color_idx, 5);
    frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        &theme,
        ev::click(button_center(&output, &set_label()), Modifiers::NONE),
    );
    assert_eq!(
        state.marks.get(0x1000).unwrap().color,
        theme.mark_palette[5].1
    );
}

#[test]
fn error_roles_cover_xref_and_bulk_status_and_do_not_invalidate_body_galleys() {
    let rig = Rig::new([900.0, 600.0]).dt(0.1);
    let source = Source(20);
    let cfg = ListingConfig::default();
    let mut theme = ListingTheme::dark();
    let mut state = ListingState::new();
    warm(&rig, &source, &mut state, &cfg, &theme);
    let before = frame(&rig, &source, &mut state, &cfg, &theme, vec![])
        .1
        .find_text("nop")
        .unwrap()
        .galley;
    theme.overlay.close = Color32::from_rgb(23, 228, 111);
    theme.overlay.danger = Color32::from_rgb(238, 20, 164);
    theme.mark_palette[0].1 = Color32::from_rgb(19, 210, 210);
    let after = frame(&rig, &source, &mut state, &cfg, &theme, vec![])
        .1
        .find_text("nop")
        .unwrap()
        .galley;
    assert!(std::sync::Arc::ptr_eq(&before, &after));
    let token = state.begin_xrefs_request(0x1000, String::new(), 1).unwrap();
    state
        .apply_xrefs_reply(&token, 1, Err("xref failed".into()))
        .unwrap();
    let mut output = FrameOutput::default();
    for _ in 0..3 {
        output = frame(&rig, &source, &mut state, &cfg, &theme, vec![]).1;
    }
    assert!(
        output
            .find_text("Ошибка: xref failed")
            .is_some_and(|hit| hit.color == theme.overlay.danger)
    );
    state.close_xrefs();
    state.bulk_status = Some(BulkStatus {
        kind: BulkKind::Copy(CopyFormat::Line),
        stage: BulkStage::Copy,
        processed: 0,
        total: 20,
        applied: 0,
        outcome: Some(BulkOutcome::Failed(BulkFailure::OutputLimit)),
    });
    for _ in 0..3 {
        output = frame(&rig, &source, &mut state, &cfg, &theme, vec![]).1;
    }
    assert!(text_color(
        &output,
        "Слишком большой результат копирования",
        theme.overlay.danger
    ));
}

#[test]
fn presets_and_pack_bridges_keep_categorical_palette_and_map_new_roles() {
    for theme in [
        ListingTheme::dark(),
        ListingTheme::light(),
        ListingTheme::ida(),
    ] {
        assert_eq!(theme.mark_palette, egui_listing::MARK_PALETTE);
        assert_eq!(theme.overlay.close.a(), 255);
        assert_eq!(theme.overlay.danger.a(), 255);
    }
    for pack in egui_theme_kit::packs() {
        let theme = egui_theme_kit::widgets::listing_theme(&pack.palette);
        assert_eq!(
            theme.overlay,
            egui_theme_kit::widgets::overlay_skin(&pack.palette)
        );
        assert_eq!(theme.mark_palette, egui_listing::MARK_PALETTE);
    }
}

#[test]
fn token_and_original_annotation_tooltips_use_local_theme_without_global_changes() {
    struct Hints(std::cell::Cell<usize>);
    impl ListingSource for Hints {
        fn line_count(&self) -> usize {
            1
        }
        fn version(&self) -> u64 {
            1
        }
        fn find_by_address(&self, address: u64) -> Option<usize> {
            (address == 0x1000).then_some(0)
        }
        fn build_line(&self, _: usize, out: &mut LineBuilder<'_>) {
            out.address(0x1000).mnemonic("nop");
        }
        fn hint(&self, _: &egui_listing::LineContext<'_>, hint: &mut egui_listing::Hint) -> bool {
            self.0.set(self.0.get() + 1);
            hint.title("Hint title")
                .push(egui_listing::HintKind::Text, "Hint text")
                .push(egui_listing::HintKind::Dim, "Hint dim")
                .push(egui_listing::HintKind::Warning, "Hint warning");
            true
        }
    }
    let rig = Rig::new([900.0, 600.0]).dt(0.1);
    let foreign = Color32::from_rgb(7, 245, 13);
    let mut visuals = egui::Visuals::light();
    visuals.override_text_color = Some(foreign);
    visuals.window_fill = Color32::from_rgb(230, 17, 150);
    rig.ctx().set_visuals(visuals.clone());
    let theme = ListingTheme {
        overlay: OverlaySkin {
            close: Color32::from_rgb(12, 210, 230),
            danger: Color32::from_rgb(225, 35, 178),
            bg: Color32::from_rgb(32, 37, 44),
            ..OverlaySkin::dark()
        },
        ..ListingTheme::dark()
    };
    let cfg = ListingConfig {
        tooltip_delay: 0.2,
        ..ListingConfig::default()
    };
    let source = Hints(std::cell::Cell::new(0));
    let mut state = ListingState::new();
    warm(&rig, &source, &mut state, &cfg, &theme);
    let output = frame(&rig, &source, &mut state, &cfg, &theme, vec![]).1;
    let token = button_center(&output, "nop");
    let (events, output) = frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        &theme,
        vec![Event::PointerMoved(token)],
    );
    assert!(events.hovered_token.is_some());
    assert!(
        !output.has_text("Hint text"),
        "подсказка соблюдает задержку"
    );
    let mut output = output;
    for _ in 0..6 {
        output = frame(&rig, &source, &mut state, &cfg, &theme, vec![]).1;
    }
    let warning = format!("{} Hint warning", egui_icons::icons::ICON_WARNING.codepoint);
    for (text, color) in [
        ("Hint title", theme.overlay.fg),
        ("Hint text", theme.overlay.fg),
        ("Hint dim", theme.overlay.fg_dim),
        (warning.as_str(), theme.overlay.warn),
        ("Foreign UI", foreign),
    ] {
        assert!(
            text_color(&output, text, color),
            "неверный цвет {text}: {:?}",
            output.text_hits()
        );
    }
    assert!(!output.rects_with_fill(theme.overlay.bg).is_empty());
    assert_eq!(source.0.get(), 1, "idle не пересобирает hint");
    assert_eq!(rig.ctx().global_style().visuals, visuals);

    let original = "Полная исходная подпись — ".repeat(20);
    let mark_color = Color32::from_rgb(21, 183, 153);
    state.marks.set(
        0x1000,
        Mark {
            color: mark_color,
            label: original.clone().into(),
        },
    );
    output = frame(&rig, &source, &mut state, &cfg, &theme, vec![]).1;
    let edge = output
        .rects_with_fill(mark_color)
        .into_iter()
        .find(|rect| rect.rect.width() == 3.0)
        .expect("полоса метки")
        .rect
        .center();
    let (_, output) = frame(
        &rig,
        &source,
        &mut state,
        &cfg,
        &theme,
        vec![Event::PointerMoved(edge)],
    );
    assert!(!output.has_text(&original));
    let mut output = output;
    for _ in 0..6 {
        output = frame(&rig, &source, &mut state, &cfg, &theme, vec![]).1;
    }
    assert!(
        text_color(&output, &original, theme.overlay.fg),
        "показывается полный оригинал"
    );
    assert!(!output.rects_with_fill(theme.overlay.bg).is_empty());
    assert!(text_color(&output, "Foreign UI", foreign));
    assert_eq!(source.0.get(), 1, "annotation не запрашивает Source hint");
    assert_eq!(rig.ctx().global_style().visuals, visuals);
}

/// Крестик заголовка рисуется линиями (не глифом): ищем отрезок цвета `color`.
fn has_line_color(output: &FrameOutput, color: Color32) -> bool {
    output
        .flat()
        .into_iter()
        .any(|s| matches!(s, egui::Shape::LineSegment { stroke, .. } if stroke.color == color))
}

/// Скины оверлеев пресетов читаемы: текст ≥ 4.5:1 на фоне панели и на
/// подложке строки под курсором (и акцент — подпись под курсором и
/// текущая строка), приглушённый (`weak`, неинтерактивный) —
/// на фоне, предупреждение/ошибка/крестик ≥ 3:1.
#[test]
fn preset_overlay_skins_are_readable() {
    use egui_mods_core::color::contrast_ratio;
    for (name, t) in [
        ("dark", ListingTheme::dark()),
        ("light", ListingTheme::light()),
        ("ida", ListingTheme::ida()),
    ] {
        let s = &t.overlay;
        let r = contrast_ratio(s.fg_dim, s.bg);
        assert!(r >= 4.5, "{name}: fg_dim {r:.2}");
        for bg in [s.bg, s.hover_bg] {
            for (what, c) in [("fg", s.fg), ("accent", s.accent)] {
                let r = contrast_ratio(c, bg);
                assert!(r >= 4.5, "{name}: {what} на {bg:?} {r:.2}");
            }
            for (what, c) in [("warn", s.warn), ("danger", s.danger), ("close", s.close)] {
                let r = contrast_ratio(c, bg);
                assert!(r >= 3.0, "{name}: {what} на {bg:?} {r:.2}");
            }
        }
    }
}
