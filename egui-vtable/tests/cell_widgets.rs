//! Actual widgets: rich text, Meter, clipboard, AccessKit и idle.
use egui::{Color32, Id, Key, Modifiers};
use egui_test_rig::{Rig, ev};
use egui_vtable::{CellKind, CellTextSpan, ColumnDef, MeterValue, TableTheme};
use egui_vtable::{TableConfig, TableRow, TableState, virtual_table};
struct Row;
impl TableRow for Row {
    fn matches(&self, needle: &str) -> bool {
        "Ωred 🚀".contains(needle)
    }
    fn compare(&self, _: &Self, _: usize) -> std::cmp::Ordering {
        std::cmp::Ordering::Equal
    }
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        out.push_str(["Ωred 🚀", "finite", "missing", "broken"][col]);
    }
    fn cell_spans(&self, col: usize, out: &mut Vec<CellTextSpan>) {
        out.clear();
        if col == 0 {
            out.push(CellTextSpan {
                range: 0..2,
                color: Some(Color32::RED),
            });
            out.push(CellTextSpan {
                range: 2..5,
                color: Some(Color32::GREEN),
            });
        }
    }
    fn cell_kind(&self, col: usize) -> CellKind {
        if col == 0 {
            return CellKind::Text;
        }
        CellKind::Meter {
            value: match col {
                1 => MeterValue::Fraction(0.5),
                2 => MeterValue::Unknown,
                _ => MeterValue::Fraction(f64::NAN),
            },
            glyph: None,
            colors: None,
        }
    }
}
#[test]
fn actual_cells_rich_clipboard_theme_and_idle() {
    let rig = Rig::new([620.0, 200.0]).warmed_up();
    let theme = TableTheme {
        meter_fill: Color32::from_rgb(1, 70, 140),
        meter_track: Color32::from_rgb(2, 30, 60),
        meter_filled_text: Color32::from_rgb(250, 240, 230),
        meter_unfilled_text: Color32::from_rgb(200, 160, 20),
        ..Default::default()
    };
    let cols: Vec<_> = (0..4)
        .map(|i| ColumnDef::new(format!("column{i}")).fixed(140.0))
        .collect();
    let id = Id::unique("actual-cells");
    let rows = [Row];
    let mut state = TableState::new();
    state.select(0);
    let cfg = TableConfig {
        keyboard_nav: false,
        ..Default::default()
    };
    let mut draw = |ui: &mut egui::Ui| {
        virtual_table(ui, id, &rows, 1, &cols, &cfg, &theme, &mut state);
    };
    let out = rig.settle(8, &mut draw);
    let rich = out.find_text("Ωred 🚀").expect("actual rich cell");
    for color in [Color32::RED, Color32::GREEN] {
        assert!(
            rich.galley
                .job
                .sections
                .iter()
                .any(|s| s.format.color == color)
        );
    }
    assert_eq!(rich.galley.rows.len(), 1);
    let hits: Vec<_> = out
        .text_hits()
        .into_iter()
        .filter(|h| h.text == "finite")
        .collect();
    assert_eq!(hits.len(), 2);
    assert!(std::sync::Arc::ptr_eq(&hits[0].galley, &hits[1].galley));
    for color in [theme.meter_filled_text, theme.meter_unfilled_text] {
        assert!(hits.iter().any(|h| h.color == color));
    }
    for color in [theme.meter_fill, theme.meter_track] {
        assert!(!out.rects_with_fill(color).is_empty());
    }
    assert!(hits.iter().all(|h| h.clip.is_positive()));
    for _ in 0..3 {
        assert_eq!(
            rig.frame(vec![], &mut draw).repaint_delay(),
            std::time::Duration::MAX
        );
    }
    let active = rig.frame(vec![], |ui| {
        draw(ui);
        ui.ctx().request_repaint();
    });
    assert_eq!(active.repaint_delay(), std::time::Duration::ZERO);
    rig.ctx().memory_mut(|m| m.request_focus(id));
    let mods = Modifiers {
        ctrl: true,
        command: true,
        ..Default::default()
    };
    rig.frame(vec![ev::key_event(Key::C, false, mods)], &mut draw);
    let mut input = vec![egui::Event::ModifiersChanged(mods)];
    input.extend(ev::key(Key::C, mods));
    let copied = rig.frame(input, &mut draw);
    assert_eq!(
        copied.copied_text().as_deref(),
        Some("Ωred 🚀\tfinite\tmissing\tbroken\n")
    );
}
#[test]
fn actual_meter_accesskit_known_unknown_invalid() {
    let rig = Rig::new([620.0, 200.0]).with_accesskit();
    let theme = TableTheme::default();
    let cols: Vec<_> = (0..4)
        .map(|i| ColumnDef::new(format!("column{i}")).fixed(140.0))
        .collect();
    let id = Id::unique("actual-cells");
    let rows = [Row];
    let mut state = TableState::new();
    state.select(0);
    let cfg = TableConfig {
        keyboard_nav: false,
        ..Default::default()
    };
    let out = rig.frame(vec![], |ui| {
        virtual_table(ui, id, &rows, 1, &cols, &cfg, &theme, &mut state);
    });
    let update = out.accesskit_update().expect("AccessKit enabled");
    for (label, expected) in [
        ("finite", Some(0.5)),
        ("missing (unknown)", None),
        ("broken (invalid)", None),
    ] {
        let node = update
            .nodes
            .iter()
            .map(|(_, n)| n)
            .find(|n| n.label() == Some(label))
            .expect(label);
        assert_eq!(format!("{:?}", node.role()), "ProgressIndicator");
        assert_eq!(node.numeric_value(), expected);
        let bounds = node.bounds().expect("cell bounds");
        assert!(bounds.x1 > bounds.x0 && bounds.y1 > bounds.y0);
    }
}
