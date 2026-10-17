//! Независимые geometry/input oracles общего слоя таблицы и дерева.
use egui::{Color32, Event, FontId, Id, Modifiers, PointerButton, Pos2, Rect};
use egui_test_rig::Rig;
use egui_vtable::{
    Align, CellKind, CellTextSpan, ColumnDef, MeterColors, MeterState, MeterValue, TableTheme,
};

#[test]
fn unequal_huge_stretch_weights_preserve_ratios_and_scale() {
    let rig = Rig::new([400.0, 200.0]);
    let theme = TableTheme::default();
    let mut result = Vec::new();
    rig.frame(vec![], |ui| {
        for (a, b) in [(100.0, 1.0), (1.0e8, 1.0e6), (f32::MAX, f32::MAX / 100.0)] {
            result.push(egui_vtable::layout::compute_widths(
                &[0, 1],
                &[
                    ColumnDef::new("A").stretch(a).min(0.0),
                    ColumnDef::new("B").stretch(b).min(0.0),
                ],
                &[],
                303.0,
                &theme,
                ui,
            ));
        }
    });
    for widths in result {
        assert!((widths[0] - 300.0).abs() < 0.001);
        assert!((widths[1] - 3.0).abs() < 0.001);
    }
    assert_eq!(
        egui_vtable::layout::accumulate_xs(-100.0, &[20.0, 30.0]),
        vec![-100.0, -80.0, -50.0]
    );
}

#[test]
fn rounded_segments_and_cut_corner_input_share_geometry() {
    let outer = Rect::from_min_max(Pos2::ZERO, Pos2::new(100.0, 100.0));
    assert!(!egui_vtable::layout::rounded_contains(
        outer,
        20.0,
        Pos2::new(1.0, 1.0)
    ));
    assert!(egui_vtable::layout::rounded_contains(
        outer,
        20.0,
        Pos2::new(20.0, 0.0)
    ));
    let line = Rect::from_min_max(Pos2::new(0.0, 5.0), Pos2::new(100.0, 5.0));
    let clip = egui_vtable::layout::rounded_clip_rect(line, outer, 20.0);
    assert!(clip.left() > 0.0 && clip.right() < 100.0);
    let bar = Rect::from_min_max(Pos2::new(88.0, 0.0), Pos2::new(100.0, 100.0));
    let clip = egui_vtable::layout::rounded_vertical_clip_rect(bar, outer, 20.0);
    assert_eq!(clip.width(), 12.0);
    assert_eq!((clip.top(), clip.bottom()), (20.0, 80.0));
    assert_eq!(
        egui_vtable::layout::normalized_corner_radius(outer, f32::NAN),
        0.0
    );
    assert_eq!(
        egui_vtable::layout::normalized_corner_radius(outer, 1000.0),
        50.0
    );
}

#[test]
fn rich_unicode_keeps_canonical_text_and_limits_actual_clip() {
    let rig = Rig::new([400.0, 200.0]).warmed_up();
    let text = "Aé🚀e\u{301}ΩZ";
    let rect = Rect::from_min_max(Pos2::new(10.0, 20.0), Pos2::new(70.0, 40.0));
    let spans = [
        CellTextSpan {
            range: 1..3,
            color: Some(Color32::RED),
        },
        CellTextSpan {
            range: 3..7,
            color: Some(Color32::BLUE),
        },
    ];
    let out = rig.frame(vec![], |ui| {
        egui_vtable::paint::draw_cell_spans_with_tooltip(
            ui,
            ui.painter(),
            Id::unique("rich"),
            CellKind::Text,
            text,
            None,
            rect.left(),
            rect.right(),
            rect,
            20.0,
            Align::Left,
            &FontId::proportional(13.0),
            Color32::WHITE,
            &TableTheme::default(),
            false,
            &spans,
            true,
            &egui_vtable::AccessLabels::EN,
        );
    });
    let hit = out
        .text_hits()
        .into_iter()
        .find(|hit| hit.text == text)
        .unwrap();
    assert_eq!(hit.galley.job.text, text);
    assert_eq!(hit.galley.rows.len(), 1);
    assert!(hit.clip.left() >= rect.left() && hit.clip.right() <= rect.right());
    assert!(
        hit.galley
            .job
            .sections
            .iter()
            .any(|s| s.format.color == Color32::RED)
    );
    assert!(
        hit.galley
            .job
            .sections
            .iter()
            .any(|s| s.format.color == Color32::BLUE)
    );
}

#[test]
fn meter_uses_one_label_layout_with_two_clipped_colors_and_no_idle_wake() {
    let rig = Rig::new([400.0, 200.0]).warmed_up();
    let theme = TableTheme::default();
    let rect = Rect::from_min_max(Pos2::new(10.0, 20.0), Pos2::new(130.0, 40.0));
    let colors = MeterColors {
        fill: Color32::BLUE,
        track: Color32::BLACK,
        filled_text: Color32::WHITE,
        unfilled_text: Color32::YELLOW,
    };
    let draw = |ui: &mut egui::Ui| {
        egui_vtable::paint::draw_meter(
            ui.painter(),
            rect,
            "50% Ω🚀",
            MeterValue::Fraction(0.5),
            None,
            Some(colors),
            &FontId::proportional(13.0),
            theme.fg,
            &theme,
        )
    };
    rig.settle(8, draw);
    for _ in 0..3 {
        let out = rig.frame(vec![], draw);
        let hits: Vec<_> = out
            .text_hits()
            .into_iter()
            .filter(|hit| hit.text == "50% Ω🚀")
            .collect();
        assert_eq!(hits.len(), 2);
        assert!(std::sync::Arc::ptr_eq(&hits[0].galley, &hits[1].galley));
        for hit in &hits {
            assert!(hit.clip.left() >= rect.left() && hit.clip.right() <= rect.right());
        }
        assert_eq!(out.repaint_delay(), std::time::Duration::MAX);
    }
    // Положительный контроль: oracle обязан видеть явно запрошенный repaint.
    let active = rig.frame(vec![], |ui| {
        draw(ui);
        ui.ctx().request_repaint();
    });
    assert_eq!(active.repaint_delay(), std::time::Duration::ZERO);
    assert_eq!(
        MeterValue::Range {
            value: 0.0,
            min: -f64::MAX,
            max: f64::MAX
        }
        .normalized(),
        MeterState::Fraction(0.5)
    );
}

#[test]
fn meter_accessibility_distinguishes_unknown_invalid_and_finite_value() {
    let unknown = egui_vtable::paint::meter_widget_info(MeterValue::Unknown, "load", true);
    let invalid =
        egui_vtable::paint::meter_widget_info(MeterValue::Fraction(f64::NAN), "load", true);
    assert_ne!(unknown.label, invalid.label);
    assert_eq!(unknown.value, None);
    assert_eq!(invalid.value, None);
    let finite = egui_vtable::paint::meter_widget_info(MeterValue::Fraction(0.25), "load", true);
    assert_eq!(finite.role, egui::Role::ProgressIndicator);
    assert_eq!(finite.value, Some(0.25));
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}
#[test]
fn resize_last_primary_release_motion_is_applied_once() {
    let rig = Rig::new([400.0, 200.0]).warmed_up();
    let theme = TableTheme::default();
    let cols = [
        ColumnDef::new("A").fixed(100.0),
        ColumnDef::new("B").fixed(200.0),
    ];
    let mut width = 100.0;
    let mut hidden = Vec::new();
    let mut frame = |input| {
        rig.frame(input, |ui| {
            let rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(300.0, 20.0));
            let p = ui.painter_at(rect);
            let out = egui_vtable::paint::draw_header_rounded(
                ui,
                Id::unique("resize-final"),
                &p,
                rect,
                &[0, 1],
                &[width, 200.0],
                &[0.0, width, width + 200.0],
                &cols,
                true,
                "columns",
                &theme,
                None,
                &mut hidden,
                rect,
                0.0,
            );
            if let Some((_, w)) = out.resized {
                width = w;
            }
        });
        width
    };
    let a = Pos2::new(100.0, 10.0);
    let b = Pos2::new(110.0, 10.0);
    let c = Pos2::new(130.0, 10.0);
    frame(vec![]);
    frame(vec![Event::PointerMoved(a), button(a, true)]);
    assert_eq!(frame(vec![Event::PointerMoved(b)]), 110.0);
    assert_eq!(
        frame(vec![
            Event::PointerMoved(c),
            button(c, false),
            Event::PointerMoved(Pos2::new(180.0, 10.0))
        ]),
        130.0
    );
    assert_eq!(frame(vec![]), 130.0);
}

// ─── Оракулы бывших audit-probes (перенесены из docs/audit-probes) ─────

#[test]
fn infinite_fixed_and_enormous_stretch_widths_stay_finite_and_non_negative() {
    let rig = Rig::new([400.0, 200.0]).warmed_up();
    let theme = TableTheme::default();
    let mut result = Vec::new();
    rig.frame(vec![], |ui| {
        for col in [
            ColumnDef::new("x").fixed(f32::INFINITY),
            ColumnDef::new("x").fixed(f32::NAN),
            ColumnDef::new("x").stretch(f32::MAX),
        ] {
            result.push(egui_vtable::layout::compute_widths(
                &[0],
                &[col],
                &[],
                300.0,
                &theme,
                ui,
            ));
        }
    });
    for widths in result {
        assert!(
            widths.iter().all(|w| w.is_finite() && *w >= 0.0),
            "{widths:?}"
        );
    }
}
