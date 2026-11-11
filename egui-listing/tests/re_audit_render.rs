//! Повторный аудит: непрерывное наведение и viewport-границы выделения.

use egui::{Event, Id, Pos2};
use egui_listing::{
    CharSelection, KeyMap, LineBuilder, LineKind, ListingConfig, ListingSource, ListingState,
    ListingTheme, Mark, listing,
};
use egui_test_rig::{FrameOutput, Rig};

struct CommentSource(String);

impl ListingSource for CommentSource {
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
        out.address(0x1000).kind(LineKind::Comment).comment(&self.0);
    }
}

fn frame(
    rig: &Rig,
    source: &CommentSource,
    config: &ListingConfig,
    state: &mut ListingState,
    events: Vec<Event>,
) -> FrameOutput {
    rig.frame(events, |ui| {
        listing(
            ui,
            Id::unique("re-audit-render"),
            source,
            config,
            &ListingTheme::dark(),
            &KeyMap::default(),
            state,
        );
    })
}

#[test]
fn annotation_tooltip_requires_a_new_continuous_hover_after_leaving() {
    let rig = Rig::new([540.0, 260.0]).dt(0.1);
    let source = CommentSource("short".into());
    let config = ListingConfig {
        tooltip_delay: 0.4,
        ..ListingConfig::default()
    };
    let mut state = ListingState::new();
    let original = "Оригинал длинной подписи — ".repeat(20);
    let color = egui::Color32::from_rgb(21, 183, 153);
    state.marks.set(
        0x1000,
        Mark {
            color,
            label: original.clone().into(),
        },
    );
    let mut output = FrameOutput::default();
    for _ in 0..5 {
        output = frame(&rig, &source, &config, &mut state, vec![]);
    }
    let edge = output
        .rects_with_fill(color)
        .into_iter()
        .find(|shape| shape.rect.width() == 3.0)
        .expect("реальная полоса маркера")
        .rect
        .center();
    output = frame(
        &rig,
        &source,
        &config,
        &mut state,
        vec![Event::PointerMoved(edge)],
    );
    assert!(!output.has_text(&original));
    for _ in 0..7 {
        output = frame(&rig, &source, &config, &mut state, vec![]);
    }
    assert!(output.has_text(&original), "первое непрерывное наведение");

    // После ухода тот же адрес не владеет временем прошлого наведения.
    output = frame(
        &rig,
        &source,
        &config,
        &mut state,
        vec![Event::PointerMoved(Pos2::new(530.0, 250.0))],
    );
    assert!(!output.has_text(&original));
    for _ in 0..7 {
        frame(&rig, &source, &config, &mut state, vec![]);
    }
    output = frame(
        &rig,
        &source,
        &config,
        &mut state,
        vec![Event::PointerMoved(edge)],
    );
    assert!(
        !output.has_text(&original),
        "возврат требует новой задержки, а не времени первого наведения"
    );
    for _ in 0..7 {
        output = frame(&rig, &source, &config, &mut state, vec![]);
    }
    assert!(output.has_text(&original), "новая задержка завершилась");
}

#[test]
fn wrapped_character_selection_emits_only_viewport_rectangles_without_truncation() {
    for words in [1_000, 100_000] {
        let rig = Rig::new([540.0, 260.0]);
        let source = CommentSource("word ".repeat(words));
        let config = ListingConfig {
            wrap_comments: true,
            snap_scroll: false,
            row_h: 20.0,
            ..ListingConfig::default()
        };
        let mut state = ListingState::new();
        state.hide_addr = true;
        state.hide_bytes = true;
        for _ in 0..5 {
            frame(&rig, &source, &config, &mut state, vec![]);
        }
        let expected = format!("; {}", source.0);
        let (_, code) = state.visible_line(0).expect("строка построена");
        assert_eq!(code.unwrapped(), expected);
        assert!(state.visual_rows_of(0) > 20, "строка выше viewport");
        state.set_char_selection(Some(CharSelection {
            line: 0,
            start: 0,
            end: usize::MAX,
        }));
        let limit = (260.0 / config.row_height(config.font_size)).ceil() as usize + 2;
        for (name, position) in [("top", 0.0), ("middle", 0.5), ("tail", 1.0)] {
            state.scroll_row = position;
            let output = frame(&rig, &source, &config, &mut state, vec![]);
            let rectangles: Vec<_> = output
                .flat_clipped()
                .into_iter()
                .filter_map(|(clip, shape)| match shape {
                    egui::Shape::Rect(shape)
                        if shape.fill == ListingTheme::dark().char_selection =>
                    {
                        Some((clip, shape.rect))
                    }
                    _ => None,
                })
                .collect();
            assert!(!rectangles.is_empty(), "видимое выделение {words}/{name}");
            assert!(
                rectangles.len() <= limit,
                "{words}/{name}: {} фигур выделения, viewport допускает {limit}",
                rectangles.len()
            );
            assert!(
                rectangles
                    .iter()
                    .all(|(clip, rect)| rect.intersect(*clip).is_positive()),
                "невидимые прямоугольники не должны добавляться в paint list"
            );
            assert_eq!(state.visible_line(0).unwrap().1.unwrapped(), expected);
            if name == "middle" {
                assert_eq!(state.scroll_row, 0.5, "проверена середина visual span");
            } else if name == "tail" {
                let body = output
                    .rects_with_fill(ListingTheme::dark().bg)
                    .into_iter()
                    .map(|shape| shape.rect)
                    .max_by(|a, b| a.area().total_cmp(&b.area()))
                    .expect("фактическая область листинга");
                let bottom = body.top() as f64
                    + (1.0 - state.scroll_row)
                        * state.visual_rows_of(0) as f64
                        * config.row_height(config.font_size) as f64;
                assert!(
                    (bottom - body.bottom() as f64).abs() < 0.125,
                    "точный хвост находится у нижней границы viewport"
                );
            }
        }
    }
}

struct TwoComments;

impl ListingSource for TwoComments {
    fn line_count(&self) -> usize {
        2
    }
    fn version(&self) -> u64 {
        1
    }
    fn find_by_address(&self, address: u64) -> Option<usize> {
        [0x1000, 0x1004].iter().position(|&a| a == address)
    }
    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>) {
        out.address(0x1000 + 4 * index as u64)
            .kind(LineKind::Comment)
            .comment("short");
    }
}

/// `Id` подсказки аннотации — роль, а не (строка, тег): egui не освобождает
/// слои, и прежний `Id` из номера строки заводил новый слой подсказки на
/// каждую наведённую строку.
#[test]
fn annotation_tooltips_of_different_lines_share_one_layer() {
    let rig = Rig::new([540.0, 260.0]).dt(0.1);
    let config = ListingConfig {
        tooltip_delay: 0.2,
        ..ListingConfig::default()
    };
    let mut state = ListingState::new();
    let color = egui::Color32::from_rgb(21, 183, 153);
    for addr in [0x1000, 0x1004] {
        state.marks.set(
            addr,
            Mark {
                color,
                label: format!("mark {addr:X}").into(),
            },
        );
    }
    let run = |state: &mut ListingState, events: Vec<Event>| {
        rig.frame(events, |ui| {
            listing(
                ui,
                Id::unique("two-annotations"),
                &TwoComments,
                &config,
                &ListingTheme::dark(),
                &KeyMap::default(),
                state,
            );
        })
    };
    let mut output = FrameOutput::default();
    for _ in 0..5 {
        output = run(&mut state, vec![]);
    }
    let mut edges: Vec<Pos2> = output
        .rects_with_fill(color)
        .into_iter()
        .filter(|shape| shape.rect.width() == 3.0)
        .map(|shape| shape.rect.center())
        .collect();
    edges.sort_by(|a, b| a.y.total_cmp(&b.y));
    assert_eq!(edges.len(), 2, "две полосы маркеров");
    for (edge, label) in edges.iter().zip(["mark 1000", "mark 1004"]) {
        let _ = run(&mut state, vec![Event::PointerMoved(*edge)]);
        let mut seen = false;
        for _ in 0..6 {
            seen |= run(&mut state, vec![]).has_text(label);
        }
        assert!(seen, "подсказка {label}");
    }
    let tooltip_layers = rig.ctx().memory(|m| {
        m.layer_ids()
            .filter(|l| l.order == egui::Order::Tooltip)
            .count()
    });
    assert_eq!(tooltip_layers, 1, "слой подсказки на каждую строку");
}
