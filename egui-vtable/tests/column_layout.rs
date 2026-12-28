//! Плотные колонки: независимая шапка, отступы, resize и границы ширины.
use egui::{Event, Id, Modifiers, Pos2};
use egui_test_rig::{Rig, ev};
use egui_vtable::{Align, ColumnDef, TableConfig, TableRow, TableState, TableTheme, virtual_table};

struct Row;
impl TableRow for Row {
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        out.push_str(if col == 0 { "7A 00" } else { "payload" });
    }
    fn compare(&self, _: &Self, _: usize) -> std::cmp::Ordering {
        std::cmp::Ordering::Equal
    }
    fn matches(&self, _: &str) -> bool {
        true
    }
}

#[test]
fn compact_menu_reports_visibility_and_keeps_hidden_columns_reachable() {
    let rig = Rig::new([400.0, 240.0]).warmed_up();
    let cols =
        ["Time", "Name", "Data"].map(|name| ColumnDef::new(name).fixed(100.0).resizable(false));
    let mut state = TableState::default();
    let _ = state.set_column_hidden(1, true);
    let mut frame = |events| {
        rig.frame(events, |ui| {
            virtual_table(
                ui,
                Id::unique("compact-menu"),
                &[Row],
                0,
                &cols,
                &TableConfig::default(),
                &TableTheme::default(),
                &mut state,
            );
        })
    };
    frame(vec![]);
    frame(ev::right_click(Pos2::new(45.0, 10.0), Modifiers::NONE));
    frame(vec![]);
    let out = frame(vec![]);
    assert!(out.find_text("2/3").is_some());
    let name = out.find_text("Name").expect("hidden Name is in menu");
    let at = name.pos + egui::vec2(3.0, 3.0);
    let time = out
        .text_hits()
        .into_iter()
        .rfind(|hit| hit.text == "Time")
        .unwrap();
    let data = out
        .text_hits()
        .into_iter()
        .rfind(|hit| hit.text == "Data")
        .unwrap();
    let count = out.find_text("2/3").unwrap();
    assert!(
        count.pos.x - time.pos.x < 160.0,
        "menu stays compact horizontally"
    );
    assert!(
        (time.pos.x - name.pos.x).abs() < 1.0,
        "menu labels align left"
    );
    assert!(data.pos.y - time.pos.y <= 48.0, "three compact menu rows");
    frame(ev::click(at, Modifiers::NONE));
    frame(vec![]);
    assert!(!state.is_column_hidden(1));
}

#[test]
fn dense_header_is_centered_without_changing_body_alignment_or_eliding_id2() {
    let rig = Rig::new([400.0, 180.0]).warmed_up();
    let cols = [
        ColumnDef::new("ID2")
            .fixed(38.0)
            .min(38.0)
            .sortable(false)
            .header_align(Align::Center)
            .padding_x(1.0)
            .mono(true),
        ColumnDef::new("Name")
            .fixed(160.0)
            .sortable(false)
            .header_align(Align::Center),
        ColumnDef::new("Data").stretch(1.0),
    ];
    let mut state = TableState::default();
    let theme = TableTheme {
        font_ui: egui::FontId::proportional(12.0),
        font_mono: egui::FontId::monospace(12.0),
        ..Default::default()
    };
    let out = rig.frame(vec![], |ui| {
        virtual_table(
            ui,
            Id::unique("dense"),
            &[Row],
            1,
            &cols,
            &TableConfig::default(),
            &theme,
            &mut state,
        );
    });
    let header = out.find_text("ID2").unwrap();
    assert!(!header.galley.elided);
    assert!((header.pos.x + header.galley.rect.width() * 0.5 - 19.0).abs() < 0.1);
    assert!((header.pos.y + egui_mods_core::text::ink_center_y(&header.galley) - 10.0).abs() < 0.1);
    let value = out.find_text("7A 00").unwrap();
    assert!(!value.galley.elided);
    assert!((value.pos.x - 1.0).abs() < 0.1);
    let name = out.find_text("Name").unwrap();
    assert!((name.pos.x + name.galley.rect.width() * 0.5 - 118.0).abs() < 0.1);
    let body = out
        .text_hits()
        .into_iter()
        .find(|t| t.text == "payload" && t.pos.x < 198.0)
        .unwrap();
    assert!((body.pos.x - 44.0).abs() < 0.1);
}

#[test]
fn fixed_column_cannot_resize_and_name_stops_at_maximum() {
    let rig = Rig::new([480.0, 180.0]).warmed_up();
    let cols = [
        ColumnDef::new("Time").fixed(80.0).resizable(false),
        ColumnDef::new("Name").fixed(160.0).min(40.0).max(200.0),
        ColumnDef::new("Data").stretch(1.0).resizable(false),
    ];
    let mut state = TableState::default();
    let mut frame = |input: Vec<Event>| {
        rig.frame(input, |ui| {
            virtual_table(
                ui,
                Id::unique("resize-limits"),
                &[Row],
                1,
                &cols,
                &TableConfig::default(),
                &TableTheme::default(),
                &mut state,
            );
        });
        (
            state.column_width_override(0),
            state.column_width_override(1),
        )
    };
    frame(vec![]);
    frame(ev::press(Pos2::new(80.0, 10.0), Modifiers::NONE));
    frame(vec![Event::PointerMoved(Pos2::new(110.0, 10.0))]);
    assert_eq!(
        frame(ev::release(Pos2::new(110.0, 10.0), Modifiers::NONE)).0,
        None
    );
    frame(ev::press(Pos2::new(240.0, 10.0), Modifiers::NONE));
    frame(vec![Event::PointerMoved(Pos2::new(360.0, 10.0))]);
    assert_eq!(
        frame(ev::release(Pos2::new(360.0, 10.0), Modifiers::NONE)).1,
        Some(200.0)
    );
}

#[test]
fn width_limits_apply_to_fixed_stretch_and_state_overrides_and_sanitize_bad_numbers() {
    let rig = Rig::new([400.0, 180.0]).warmed_up();
    let cols = [
        ColumnDef::new("Fixed").fixed(500.0).min(26.0).max(80.0),
        ColumnDef::new("Stretch").stretch(1.0).min(10.0).max(50.0),
        ColumnDef::new("Override").fixed(20.0).min(26.0).max(38.0),
    ];
    rig.frame(vec![], |ui| {
        let widths = egui_vtable::layout::compute_widths(
            &[0, 1, 2],
            &cols,
            &[None, None, Some(999.0)],
            400.0,
            &TableTheme::default(),
            ui,
        );
        assert_eq!(widths, [80.0, 50.0, 38.0]);
    });
    let bad = ColumnDef::new("Bad")
        .min(f32::NAN)
        .max(f32::INFINITY)
        .padding_x(f32::NAN);
    let (min, max) = bad.width_bounds();
    assert!(min.is_finite() && max.is_finite() && max >= min);
    assert_eq!(bad.content_padding(10.0), 5.0);
    assert_eq!(
        ColumnDef::new("Conflict")
            .min(80.0)
            .max(20.0)
            .width_bounds(),
        (80.0, 80.0)
    );
}

#[test]
fn columns_changed_fires_once_per_resize_and_on_menu_toggle() {
    let rig = Rig::new([480.0, 180.0]).warmed_up();
    let cols = [
        ColumnDef::new("Name").fixed(160.0),
        ColumnDef::new("Data").stretch(1.0),
    ];
    let mut state = TableState::default();
    let mut frame = |input: Vec<Event>| {
        let mut changed = false;
        let out = rig.frame(input, |ui| {
            changed = virtual_table(
                ui,
                Id::unique("columns-changed"),
                &[Row],
                1,
                &cols,
                &TableConfig::default(),
                &TableTheme::default(),
                &mut state,
            )
            .columns_changed;
        });
        (changed, out)
    };
    let at = |x| Pos2::new(x, 10.0);
    assert!(!frame(vec![]).0);
    assert!(!frame(ev::press(at(160.0), Modifiers::NONE)).0);
    assert!(!frame(vec![Event::PointerMoved(at(180.0))]).0, "ещё тянут");
    assert!(!frame(vec![Event::PointerMoved(at(200.0))]).0);
    assert!(frame(ev::release(at(200.0), Modifiers::NONE)).0);
    assert!(!frame(vec![]).0, "одно событие на жест");
    // Клик по разделителю без движения ширину не меняет.
    frame(ev::press(at(200.0), Modifiers::NONE));
    assert!(!frame(ev::release(at(200.0), Modifiers::NONE)).0);

    // Меню шапки: скрыть «Data».
    assert!(!frame(ev::right_click(at(60.0), Modifiers::NONE)).0);
    frame(vec![]);
    let (_, out) = frame(vec![]);
    let item = out
        .text_hits()
        .into_iter()
        .filter(|t| t.text == "Data")
        .max_by(|a, b| a.pos.y.total_cmp(&b.pos.y))
        .expect("пункт меню");
    let p = item.pos + egui::vec2(5.0, 5.0);
    frame(vec![Event::PointerMoved(p)]);
    assert!(frame(ev::click(p, Modifiers::NONE)).0);
    assert!(!frame(vec![]).0);
    assert!(state.is_column_hidden(1));
}
