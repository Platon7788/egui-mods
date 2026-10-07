//! Настоящий UI проверяет display/raw разделение и ленивый rich hover.
use egui::{Color32, Event, Id, Pos2, Rect, TextureId};
use egui_test_rig::{FrameOutput, Rig};
use egui_vtable::{
    CellTextLayout, CellTextSpan, ColumnDef, StreamSource, TableConfig, TableRow, TableState,
    TableTheme,
};
use std::{
    cell::{Cell, RefCell},
    cmp::Ordering,
    rc::Rc,
};

#[derive(Default)]
struct Probe {
    displays: RefCell<Vec<(f32, String)>>,
    raw: Cell<usize>,
    hover: Cell<usize>,
}
struct Row {
    raw: String,
    probe: Rc<Probe>,
    icon: bool,
}
impl Row {
    fn new(raw: &str) -> Self {
        Self {
            raw: raw.into(),
            probe: Rc::default(),
            icon: false,
        }
    }
}
impl TableRow for Row {
    fn cell(&self, _: usize, out: &mut String) {
        self.probe.raw.set(self.probe.raw.get() + 1);
        out.clear();
        out.push_str(&self.raw);
    }
    fn compare(&self, other: &Self, _: usize) -> Ordering {
        self.raw.cmp(&other.raw)
    }
    fn matches(&self, needle: &str) -> bool {
        self.raw.contains(needle)
    }
    fn cell_display(&self, _: usize, layout: &CellTextLayout<'_>, out: &mut String) {
        assert!(layout.available_width.is_finite() && layout.available_width >= 0.0);
        out.clear();
        let mut width = 0.0;
        for ch in self.raw.chars().take(16) {
            let advance = layout.glyph_width(ch);
            assert!(advance.is_finite() && advance >= 0.0);
            if width + advance > layout.available_width {
                break;
            }
            out.push(ch);
            width += advance;
        }
        self.probe
            .displays
            .borrow_mut()
            .push((layout.available_width, out.clone()));
    }
    fn cell_display_spans(&self, _: usize, _: &CellTextLayout<'_>, out: &mut Vec<CellTextSpan>) {
        out.clear();
        out.push(CellTextSpan {
            range: 0.."é".len(),
            color: Some(Color32::RED),
        });
    }
    fn cell_texture(&self, _: usize) -> Option<TextureId> {
        self.icon.then_some(TextureId::User(73))
    }
    fn cell_editable(&self, _: usize) -> bool {
        true
    }
    fn has_hover_ui(&self, _: usize) -> bool {
        true
    }
    fn hover_ui(&self, _: usize, ui: &mut egui::Ui) {
        self.probe.hover.set(self.probe.hover.get() + 1);
        ui.colored_label(Color32::GREEN, format!("rich:{}", self.raw));
    }
}
fn frame(
    rig: &Rig,
    source: &StreamSource<Row>,
    state: &mut TableState,
    width: f32,
    clip: Option<f32>,
    input: Vec<Event>,
    editable: bool,
) -> FrameOutput {
    rig.frame(input, |ui| {
        if let Some(right) = clip {
            ui.set_clip_rect(Rect::from_min_max(
                ui.clip_rect().min,
                Pos2::new(right, ui.clip_rect().bottom()),
            ));
        }
        egui_vtable::virtual_table_source(
            ui,
            Id::new("display"),
            source,
            0,
            &[ColumnDef::new("value").fixed(width).min(0.0)],
            &TableConfig {
                text_editable: editable,
                ..Default::default()
            },
            &TableTheme::default(),
            state,
        );
    })
}
fn source(row: Row) -> StreamSource<Row> {
    let mut source = StreamSource::new(1, 1);
    source.push(row).unwrap_or_else(|_| panic!("push"));
    source
}

#[test]
fn display_width_uses_effective_clip_and_leading_texture_insets() {
    let mut widths = Vec::new();
    for (width, clip, icon) in [
        (240.0, None, false),
        (70.0, None, false),
        (240.0, Some(85.0), false),
        (240.0, None, true),
    ] {
        let rig = Rig::new([400.0, 180.0]).warmed_up();
        let mut row = Row::new("é🦀abcdefghijklmnopqrstuv");
        row.icon = icon;
        let probe = row.probe.clone();
        let src = source(row);
        let mut state = TableState::new();
        let output = frame(&rig, &src, &mut state, width, clip, vec![], false);
        let recorded = probe.displays.borrow();
        let (available, preview) = recorded.last().unwrap();
        widths.push(*available);
        assert!(preview.chars().count() <= 16);
        assert_eq!(
            probe.raw.get(),
            0,
            "display не вызывает полный raw formatter"
        );
        if !preview.is_empty() {
            let hit = output.find_text(preview).unwrap();
            assert!(hit.clip.right() <= clip.unwrap_or(400.0));
        }
    }
    assert!(widths[0] > widths[1]);
    assert!(widths[0] > widths[2]);
    assert!(widths[0] > widths[3]);
}

#[test]
fn utf8_preview_colors_do_not_truncate_raw_clipboard_or_editor() {
    let rig = Rig::new([400.0, 200.0]).warmed_up();
    let raw = format!("é🦀{}", "full-data-".repeat(40));
    let row = Row::new(&raw);
    let probe = row.probe.clone();
    let src = source(row);
    let mut state = TableState::new();
    state.select(0);
    let output = frame(&rig, &src, &mut state, 150.0, None, vec![], true);
    let preview = probe.displays.borrow().last().unwrap().1.clone();
    assert_ne!(preview, raw);
    let hit = output.find_text(&preview).unwrap();
    assert!(
        hit.galley
            .job
            .sections
            .iter()
            .any(|section| section.format.color == Color32::RED)
    );
    rig.ctx()
        .memory_mut(|memory| memory.request_focus(Id::new("display")));
    let copy = frame(&rig, &src, &mut state, 150.0, None, vec![Event::Copy], true);
    assert_eq!(copy.copied_text(), Some(format!("{raw}\n")));
    assert!(state.start_editing(0, 0, raw.clone()));
    let edit = frame(&rig, &src, &mut state, 150.0, None, vec![], true);
    assert!(edit.has_text(&raw), "редактор получает полный raw текст");
    assert_eq!(state.editing_cell(), Some((0, 0)));
}

#[test]
fn offscreen_rows_do_not_invoke_display_formatter() {
    let rig = Rig::new([400.0, 120.0]).warmed_up();
    let mut src = StreamSource::new(1000, 1000);
    let probes: Vec<_> = (0..1000).map(|_| Rc::new(Probe::default())).collect();
    for (index, probe) in probes.iter().enumerate() {
        src.push(Row {
            raw: format!("é-row-{index}"),
            probe: probe.clone(),
            icon: false,
        })
        .unwrap_or_else(|_| panic!("push"));
    }
    frame(
        &rig,
        &src,
        &mut TableState::new(),
        180.0,
        None,
        vec![],
        false,
    );
    assert!(!probes[0].displays.borrow().is_empty());
    assert_eq!(probes[999].displays.borrow().len(), 0);
    assert!(
        probes
            .iter()
            .all(|probe| probe.raw.get() == 0 && probe.hover.get() == 0)
    );
}

#[test]
fn rich_hover_is_delayed_unclipped_and_does_not_reuse_evicted_identity() {
    let rig = Rig::new([500.0, 220.0]).warmed_up();
    rig.ctx().global_style_mut(|style| {
        style.interaction.tooltip_delay = 0.5;
        style.interaction.tooltip_grace_time = 0.0;
    });
    let old = Row::new("é-old-full-tooltip");
    let old_probe = old.probe.clone();
    let mut src = source(old);
    let mut state = TableState::new();
    let output = frame(&rig, &src, &mut state, 90.0, None, vec![], false);
    let preview = old_probe.displays.borrow().last().unwrap().1.clone();
    let pointer = output.find_text(&preview).unwrap().pos + egui::vec2(3.0, 3.0);
    rig.set_dt(0.05);
    for _ in 0..2 {
        frame(
            &rig,
            &src,
            &mut state,
            90.0,
            None,
            vec![Event::PointerMoved(pointer)],
            false,
        );
    }
    assert_eq!(old_probe.hover.get(), 0);
    rig.set_dt(0.6);
    let mut tooltip = None;
    for _ in 0..3 {
        let output = frame(&rig, &src, &mut state, 90.0, None, vec![], false);
        if let Some(hit) = output.find_text("rich:é-old-full-tooltip") {
            tooltip = Some(hit);
        }
    }
    let tooltip = tooltip.expect("rich tooltip открылся после задержки");
    assert!(old_probe.hover.get() > 0);
    assert!(
        tooltip
            .galley
            .job
            .sections
            .iter()
            .any(|section| section.format.color == Color32::GREEN)
    );
    assert!(
        tooltip.clip.right() > 100.0,
        "tooltip не наследует cell clip"
    );
    let new = Row::new("é-new-full-tooltip");
    let new_probe = new.probe.clone();
    src.push(new).unwrap_or_else(|_| panic!("push"));
    let before = old_probe.hover.get();
    let mut seen_new = false;
    for frame_index in 0..4 {
        let output = frame(
            &rig,
            &src,
            &mut state,
            90.0,
            None,
            if frame_index == 0 {
                vec![Event::PointerMoved(pointer)]
            } else {
                vec![]
            },
            false,
        );
        assert!(!output.has_text("rich:é-old-full-tooltip"));
        seen_new |= output.has_text("rich:é-new-full-tooltip");
    }
    assert_eq!(old_probe.hover.get(), before);
    assert!(seen_new && new_probe.hover.get() > 0);
}
