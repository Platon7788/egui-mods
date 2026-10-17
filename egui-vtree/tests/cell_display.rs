//! Tree parity: display ширина учитывает nesting, raw сохраняется вне paint.
use egui::{Color32, Event, Id, Pos2, Rect, TextureId};
use egui_test_rig::{FrameOutput, Rig};
use egui_vtree::{
    CellTextLayout, CellTextSpan, ColumnDef, TableTheme, TreeArena, TreeConfig, TreeNode, TreeState,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
#[derive(Default)]
struct Probe {
    widths: RefCell<Vec<(f32, String)>>,
    raw: Cell<usize>,
    hover: Cell<usize>,
}
struct N {
    raw: String,
    probe: Rc<Probe>,
    icon: bool,
}
impl N {
    fn new(raw: &str) -> Self {
        Self {
            raw: raw.into(),
            probe: Rc::default(),
            icon: false,
        }
    }
}
impl TreeNode for N {
    fn cell(&self, _: usize, out: &mut String) {
        self.probe.raw.set(self.probe.raw.get() + 1);
        out.clear();
        out.push_str(&self.raw);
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
            .widths
            .borrow_mut()
            .push((layout.available_width, out.clone()));
    }
    fn cell_display_spans(&self, _: usize, _: &CellTextLayout<'_>, out: &mut Vec<CellTextSpan>) {
        out.clear();
        out.push(CellTextSpan {
            range: 0..2,
            color: Some(Color32::RED),
        });
    }
    fn cell_texture(&self, _: usize) -> Option<TextureId> {
        self.icon.then_some(TextureId::User(74))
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
    arena: &mut TreeArena<N>,
    state: &mut TreeState,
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
        egui_vtree::virtual_tree(
            ui,
            Id::unique("tree-display"),
            arena,
            &[ColumnDef::new("value").fixed(width).min(0.0)],
            &TreeConfig {
                text_editable: editable,
                ..Default::default()
            },
            &TableTheme::default(),
            state,
        );
    })
}
#[test]
fn nesting_texture_and_effective_clip_reduce_display_budget() {
    let mut roots = Vec::new();
    for (width, clip, icon) in [
        (260.0, None, false),
        (80.0, None, false),
        (260.0, Some(110.0), false),
        (260.0, None, true),
    ] {
        let rig = Rig::new([420.0, 180.0]).warmed_up();
        let mut arena = TreeArena::new();
        let mut root = N::new("é🦀rootabcdefghijklmnopqrst");
        root.icon = icon;
        let rp = root.probe.clone();
        let root = arena.add_root(root);
        let child = N::new("é🦀childabcdefghijklmnopqrst");
        let cp = child.probe.clone();
        arena.add_child(root, child).unwrap();
        assert!(arena.set_expanded(root, true));
        frame(
            &rig,
            &mut arena,
            &mut TreeState::new(),
            width,
            clip,
            vec![],
            false,
        );
        let rw = rp.widths.borrow().last().unwrap().0;
        let cw = cp.widths.borrow().last().unwrap().0;
        roots.push(rw);
        if !icon {
            assert!(rw > cw, "indent должен уменьшить доступную ширину");
        }
        assert_eq!((rp.raw.get(), cp.raw.get()), (0, 0));
    }
    assert!(roots[0] > roots[1] && roots[0] > roots[2] && roots[0] > roots[3]);
}
#[test]
fn colored_utf8_preview_preserves_full_raw_copy_and_editor() {
    let rig = Rig::new([420.0, 200.0]).warmed_up();
    let mut arena = TreeArena::new();
    let raw = format!("é🦀{}", "raw-data-".repeat(40));
    let node = N::new(&raw);
    let probe = node.probe.clone();
    let node = arena.add_root(node);
    let mut state = TreeState::new();
    state.select(node);
    let output = frame(&rig, &mut arena, &mut state, 160.0, None, vec![], true);
    let preview = probe.widths.borrow().last().unwrap().1.clone();
    assert_ne!(preview, raw);
    assert!(
        output
            .find_text(&preview)
            .unwrap()
            .galley
            .job
            .sections
            .iter()
            .any(|section| section.format.color == Color32::RED)
    );
    rig.ctx()
        .memory_mut(|memory| memory.request_focus(Id::unique("tree-display")));
    let output = frame(
        &rig,
        &mut arena,
        &mut state,
        160.0,
        None,
        vec![Event::Copy],
        true,
    );
    assert_eq!(output.copied_text(), Some(format!("{raw}\n")));
    assert!(state.start_editing(node, 0, raw.clone()));
    let output = frame(&rig, &mut arena, &mut state, 160.0, None, vec![], true);
    assert!(output.has_text(&raw));
    assert_eq!(state.editing_cell(), Some((node, 0)));
}
#[test]
fn collapsed_and_offscreen_nodes_do_not_format_display_or_rich_hover() {
    let rig = Rig::new([420.0, 120.0]).warmed_up();
    let mut arena = TreeArena::new();
    let root = arena.add_root(N::new("é-visible"));
    let child = N::new("é-collapsed");
    let collapsed = child.probe.clone();
    arena.add_child(root, child).unwrap();
    let mut last = None;
    for _ in 0..1000 {
        let row = N::new("é-offscreen");
        last = Some(row.probe.clone());
        arena.add_root(row);
    }
    frame(
        &rig,
        &mut arena,
        &mut TreeState::new(),
        180.0,
        None,
        vec![],
        false,
    );
    for probe in [collapsed, last.unwrap()] {
        assert!(probe.widths.borrow().is_empty());
        assert_eq!((probe.raw.get(), probe.hover.get()), (0, 0));
    }
}
#[test]
fn tree_rich_hover_opens_only_after_delay_without_cell_clip() {
    let rig = Rig::new([500.0, 220.0]).warmed_up();
    rig.ctx().global_style_mut(|style| {
        style.interaction.tooltip_delay = 0.5;
        style.interaction.tooltip_grace_time = 0.0;
    });
    let mut arena = TreeArena::new();
    let node = N::new("é-tree-full-tooltip");
    let probe = node.probe.clone();
    arena.add_root(node);
    let mut state = TreeState::new();
    let output = frame(&rig, &mut arena, &mut state, 110.0, None, vec![], false);
    let preview = probe.widths.borrow().last().unwrap().1.clone();
    let pointer = output.find_text(&preview).unwrap().pos + egui::vec2(3.0, 3.0);
    rig.set_dt(0.05);
    for _ in 0..2 {
        frame(
            &rig,
            &mut arena,
            &mut state,
            110.0,
            None,
            vec![Event::PointerMoved(pointer)],
            false,
        );
    }
    assert_eq!(probe.hover.get(), 0);
    rig.set_dt(0.6);
    let mut tooltip = None;
    for _ in 0..3 {
        let output = frame(&rig, &mut arena, &mut state, 110.0, None, vec![], false);
        if let Some(hit) = output.find_text("rich:é-tree-full-tooltip") {
            tooltip = Some(hit);
        }
    }
    let tooltip = tooltip.expect("rich tree tooltip после задержки");
    assert!(probe.hover.get() > 0);
    assert!(
        tooltip
            .galley
            .job
            .sections
            .iter()
            .any(|section| section.format.color == Color32::GREEN)
    );
    assert!(tooltip.clip.right() > 120.0);
}
