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

struct ComboRow {
    key: u64,
    choice: std::cell::Cell<usize>,
    rect: std::cell::Cell<egui::Rect>,
    calls: std::cell::Cell<usize>,
}
impl TableRow for ComboRow {
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        out.push_str(if col == 2 {
            "canonical-policy"
        } else {
            "process"
        });
    }
    fn compare(&self, other: &Self, _: usize) -> std::cmp::Ordering {
        self.key.cmp(&other.key)
    }
    fn matches(&self, _: &str) -> bool {
        true
    }
    fn key(&self) -> Option<u64> {
        Some(self.key)
    }
    fn cell_ui(&self, col: usize, ui: &mut egui::Ui) -> bool {
        if col != 2 {
            return false;
        }
        self.calls.set(self.calls.get() + 1);
        assert!(ui.clip_rect().is_positive());
        assert!(
            ui.max_rect().width() > 120.0,
            "full content width, not the clipped sliver"
        );
        let mut choice = self.choice.get();
        let response = egui::ComboBox::from_id_salt("policy")
            .selected_text(["Direct", "Tunnel B"][choice])
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut choice, 0, "Direct");
                ui.selectable_value(&mut choice, 1, "Tunnel B");
            });
        self.rect.set(response.response.rect);
        self.choice.set(choice);
        true
    }
}
#[test]
fn custom_cell_native_combo_keeps_keyed_popup_and_canonical_copy() {
    let rig = Rig::new([400.0, 160.0]).warmed_up();
    let mut rows: Vec<_> = (0..100)
        .map(|key| ComboRow {
            key,
            choice: std::cell::Cell::new(0),
            rect: std::cell::Cell::new(egui::Rect::NOTHING),
            calls: std::cell::Cell::new(0),
        })
        .collect();
    let cols = [
        ColumnDef::new("Name").fixed(100.0),
        ColumnDef::new("PID").fixed(60.0),
        ColumnDef::new("Policy").fixed(180.0),
    ];
    let mut state = TableState::new();
    state.select(1);
    let id = Id::unique("native-combo-table");
    let cfg = TableConfig::default();
    let theme = TableTheme::default();
    let draw = |ui: &mut egui::Ui, rows: &Vec<ComboRow>, version, state: &mut TableState| {
        virtual_table(ui, id, rows, version, &cols, &cfg, &theme, state)
    };
    for _ in 0..3 {
        rig.frame(vec![], |ui| {
            draw(ui, &rows, 1, &mut state);
        });
    }
    assert!(rows[0].calls.get() > 0, "real custom widget was invoked");
    assert_eq!(
        rows[99].calls.get(),
        0,
        "offscreen rows must not construct controls"
    );
    let out = rig.frame(vec![], |ui| {
        draw(ui, &rows, 1, &mut state);
    });
    assert!(
        !out.has_text("canonical-policy"),
        "custom cell replaces fallback painter"
    );
    let hit = rows[0].rect.get().center();
    rig.frame(ev::click(hit, Modifiers::NONE), |ui| {
        draw(ui, &rows, 1, &mut state);
    });
    assert_eq!(
        state.selected().collect::<Vec<_>>(),
        vec![1],
        "combo owns the click, not its row"
    );
    rig.settle(3, |ui| {
        draw(ui, &rows, 1, &mut state);
    });
    for key in [Key::ArrowDown, Key::Enter, Key::Escape] {
        let mut activated = None;
        rig.frame(ev::key(key, Modifiers::NONE), |ui| {
            activated = draw(ui, &rows, 1, &mut state).activated;
        });
        assert_eq!(
            state.selected().collect::<Vec<_>>(),
            vec![1],
            "popup owns navigation keys"
        );
        assert!(
            activated.is_none(),
            "popup Enter must not activate table row"
        );
    }
    rig.settle(3, |ui| {
        draw(ui, &rows, 1, &mut state);
    });
    assert!(
        !rig.frame(vec![], |ui| {
            draw(ui, &rows, 1, &mut state);
        })
        .has_text("Tunnel B"),
        "Esc closes native popup"
    );
    rig.frame(
        ev::click(rows[0].rect.get().center(), Modifiers::NONE),
        |ui| {
            draw(ui, &rows, 1, &mut state);
        },
    );
    rows.swap(0, 1);
    let out = rig.settle(4, |ui| {
        draw(ui, &rows, 2, &mut state);
    });
    let option = out
        .find_text("Tunnel B")
        .expect("real ComboBox popup survives keyed reorder");
    let at = option.pos + egui::vec2(4.0, 4.0);
    rig.frame(ev::click(at, Modifiers::NONE), |ui| {
        draw(ui, &rows, 2, &mut state);
    });
    assert_eq!(
        rows[1].choice.get(),
        1,
        "selection belongs to original keyed process"
    );
    assert_eq!(rows[0].choice.get(), 0);
    rig.ctx().memory_mut(|m| m.request_focus(id));
    let copied = rig.frame(vec![egui::Event::Copy], |ui| {
        draw(ui, &rows, 2, &mut state);
    });
    assert_eq!(
        copied.copied_text().as_deref(),
        Some("process\tprocess\tcanonical-policy\n")
    );
}

#[test]
fn custom_context_cell_is_clipped_disabled_and_not_called_for_hidden_columns() {
    use egui_vtable::{TableRowCtx, virtual_table_with};
    struct Context {
        calls: std::cell::RefCell<Vec<usize>>,
        enabled: std::cell::Cell<bool>,
        rect: std::cell::Cell<egui::Rect>,
    }
    struct ContextRow;
    impl TableRowCtx<Context> for ContextRow {
        fn cell(&self, _: &Context, _: usize, out: &mut String) {
            out.clear();
            out.push_str("fallback");
        }
        fn compare(&self, _: &Context, _: &Self, _: usize) -> std::cmp::Ordering {
            std::cmp::Ordering::Equal
        }
        fn matches(&self, _: &Context, _: &str) -> bool {
            true
        }
        fn cell_enabled(&self, ctx: &Context, _: usize) -> bool {
            ctx.enabled.get()
        }
        fn cell_ui(&self, ctx: &Context, col: usize, ui: &mut egui::Ui) -> bool {
            ctx.calls.borrow_mut().push(col);
            if col != 2 {
                return false;
            }
            assert_eq!(ui.is_enabled(), ctx.enabled.get());
            assert!(
                ui.max_rect().width() > 120.0,
                "layout keeps full content rect"
            );
            assert!(
                ui.clip_rect().width() < ui.max_rect().width(),
                "partially visible cell is clipped"
            );
            let response = egui::ComboBox::from_id_salt("context-combo")
                .selected_text("Choose")
                .show_ui(ui, |ui| {
                    let _ = ui.button("Context option");
                });
            ctx.rect.set(response.response.rect);
            true
        }
    }
    let rig = Rig::new([240.0, 140.0]).warmed_up();
    let ctx = Context {
        calls: Default::default(),
        enabled: std::cell::Cell::new(false),
        rect: std::cell::Cell::new(egui::Rect::NOTHING),
    };
    let cols = [100.0, 60.0, 180.0, 100.0].map(|w| ColumnDef::new("Column").fixed(w));
    let mut state = TableState::new();
    let mut draw = |ui: &mut egui::Ui| {
        virtual_table_with(
            ui,
            Id::unique("custom-context"),
            &[ContextRow],
            &ctx,
            1,
            &cols,
            &TableConfig::default(),
            &TableTheme::default(),
            &mut state,
        );
    };
    rig.settle(3, &mut draw);
    assert!(ctx.calls.borrow().contains(&2));
    assert!(
        !ctx.calls.borrow().contains(&3),
        "fully clipped columns never invoke custom UI"
    );
    rig.frame(
        ev::click(
            egui::pos2(190.0, ctx.rect.get().center().y),
            Modifiers::NONE,
        ),
        &mut draw,
    );
    assert!(
        !rig.settle(3, &mut draw).has_text("Context option"),
        "disabled widget cannot open a popup"
    );
}
