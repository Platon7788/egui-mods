//! Oracle плоского readonly дерева: реальные listing frames через общий Rig.

use std::cell::Cell;

use egui::{Id, Rect, Vec2, accesskit};
use egui_listing::{
    Cursor, KeyMap, LineBuilder, LineContext, LineMark, LineTag, ListingConfig, ListingSource,
    ListingState, ListingTheme, Mark, TagKind, listing,
};
use egui_test_rig::{FrameOutput, Rig};

struct Source {
    count: usize,
    builds: Cell<usize>,
    duplicate_addresses: bool,
    long_comment: bool,
    header: bool,
    text: &'static str,
}

impl Source {
    fn new(count: usize) -> Self {
        Self {
            count,
            builds: Cell::new(0),
            duplicate_addresses: false,
            long_comment: false,
            header: false,
            text: "CODE_A",
        }
    }
}

impl ListingSource for Source {
    fn line_count(&self) -> usize {
        self.count
    }

    fn version(&self) -> u64 {
        1
    }

    fn find_by_address(&self, address: u64) -> Option<usize> {
        address.checked_sub(0x1000).map(|offset| offset as usize)
    }

    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>) {
        self.builds.set(self.builds.get() + 1);
        out.address(
            0x1000
                + if self.duplicate_addresses {
                    0
                } else {
                    index as u64
                },
        );
        if self.long_comment {
            out.kind(egui_listing::LineKind::Comment)
                .comment(&"wrapped comment ".repeat(80));
        } else {
            out.mnemonic(self.text);
        }
    }

    fn line_tag(&self, _: &LineContext<'_>) -> Option<LineTag> {
        Some(LineTag {
            text: "TAG".into(),
            kind: TagKind::Warning,
        })
    }

    fn function_header_line(&self, _: usize) -> Option<usize> {
        self.header.then_some(0)
    }

    fn line_mark(&self, _: usize) -> Option<LineMark> {
        Some(LineMark {
            color: egui::Color32::RED,
            glyph: None,
        })
    }
}

fn frame(
    rig: &Rig,
    id: Id,
    source: &Source,
    cfg: &ListingConfig,
    state: &mut ListingState,
) -> FrameOutput {
    rig.frame(vec![], |ui| {
        listing(
            ui,
            id,
            source,
            cfg,
            &ListingTheme::default(),
            &KeyMap::default(),
            state,
        );
    })
}

fn rows(output: &FrameOutput) -> Vec<(accesskit::NodeId, accesskit::Node)> {
    output
        .accesskit_update()
        .expect("AccessKit включён")
        .nodes
        .iter()
        .filter(|(_, node)| {
            node.value()
                .is_some_and(|value| value.starts_with("Строка "))
        })
        .cloned()
        .collect()
}

fn assert_readonly_bounds(nodes: &[(accesskit::NodeId, accesskit::Node)], clip: Rect) {
    for (_, node) in nodes {
        assert_eq!(node.role(), accesskit::Role::Label);
        assert!(!node.supports_action(accesskit::Action::Click));
        assert!(!node.supports_action(accesskit::Action::Focus));
        let bounds = node.bounds().unwrap();
        assert!(bounds.x0 >= f64::from(clip.left()));
        assert!(bounds.y0 >= f64::from(clip.top()));
        assert!(bounds.x1 <= f64::from(clip.right()));
        assert!(bounds.y1 <= f64::from(clip.bottom()));
        assert!(bounds.x1 > bounds.x0 && bounds.y1 > bounds.y0);
        assert!(node.value().unwrap().chars().count() <= 1024);
    }
}

#[test]
fn million_rows_are_bounded_stable_and_readonly_with_no_idle_source_builds() {
    let rig = Rig::new([700.0, 300.0]).with_accesskit();
    let source = Source::new(1_000_000);
    let id = Id::unique("million-accessibility");
    let cfg = ListingConfig {
        sticky_header: false,
        ..Default::default()
    };
    let mut state = ListingState::new();
    let first = rows(&frame(&rig, id, &source, &cfg, &mut state));
    assert!(!first.is_empty());
    assert!(first.len() <= 32, "{} visible nodes", first.len());
    assert!(
        source.builds.get() < 150,
        "{} source builds",
        source.builds.get()
    );
    assert_readonly_bounds(&first, rig.screen_rect());
    let builds = source.builds.get();
    let second = rows(&frame(&rig, id, &source, &cfg, &mut state));
    assert_eq!(source.builds.get(), builds);
    let mut first_ids = first.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    let mut second_ids = second.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    first_ids.sort();
    second_ids.sort();
    assert_eq!(first_ids, second_ids);
    assert!(
        second
            .iter()
            .any(|(node_id, _)| *node_id == id.with(("a11y-row", 0_usize)).accesskit_id())
    );
}

#[test]
fn partially_visible_wrapped_row_has_one_node_and_scroll_removes_old_rows() {
    let rig = Rig::new([420.0, 200.0]).with_accesskit();
    let mut source = Source::new(1_000_000);
    source.long_comment = true;
    let cfg = ListingConfig {
        wrap_comments: true,
        sticky_header: true,
        ..Default::default()
    };
    let id = Id::unique("wrapped-accessibility");
    let mut state = ListingState::new();
    frame(&rig, id, &source, &cfg, &mut state);
    assert!(
        state.visible_line(0).unwrap().1.is_wrapped(),
        "fixture must exercise a real multi-row comment"
    );
    state.scroll_row = 0.5;
    let partial = rows(&frame(&rig, id, &source, &cfg, &mut state));
    let first_id = id.with(("a11y-row", 0_usize)).accesskit_id();
    assert_eq!(partial.iter().filter(|(id, _)| *id == first_id).count(), 1);
    assert_readonly_bounds(&partial, rig.screen_rect());
    state.scroll_row = 100_000.5;
    let moved = rows(&frame(&rig, id, &source, &cfg, &mut state));
    assert!(!moved.is_empty());
    assert!(moved.iter().all(|(id, _)| *id != first_id));
    assert_readonly_bounds(&moved, rig.screen_rect());
}

#[test]
fn duplicate_addresses_have_distinct_index_nodes_and_reset_publishes_fresh_text() {
    let rig = Rig::new([700.0, 300.0]).with_accesskit();
    let mut source = Source::new(20);
    source.duplicate_addresses = true;
    let id = Id::unique("duplicate-accessibility");
    let cfg = ListingConfig {
        sticky_header: false,
        ..Default::default()
    };
    let mut state = ListingState::new();
    let nodes = rows(&frame(&rig, id, &source, &cfg, &mut state));
    for index in [0_usize, 1] {
        assert!(nodes.iter().any(|(node_id, node)| *node_id
            == id.with(("a11y-row", index)).accesskit_id()
            && node.value().unwrap().contains("0x1000")));
    }
    source.text = "CODE_B";
    let _ = state.reset_document();
    let fresh = rows(&frame(&rig, id, &source, &cfg, &mut state));
    assert!(
        fresh
            .iter()
            .all(|(_, node)| node.value().unwrap().contains("CODE_B"))
    );
    assert!(
        fresh
            .iter()
            .all(|(_, node)| !node.value().unwrap().contains("CODE_A"))
    );
}

#[test]
fn sticky_header_does_not_publish_an_offscreen_duplicate() {
    let rig = Rig::new([700.0, 300.0]).with_accesskit();
    let mut source = Source::new(100);
    source.header = true;
    let id = Id::unique("sticky-accessibility");
    let cfg = ListingConfig {
        sticky_header: true,
        ..Default::default()
    };
    let mut state = ListingState::new();
    frame(&rig, id, &source, &cfg, &mut state);
    state.scroll_row = 5.0;
    let nodes = rows(&frame(&rig, id, &source, &cfg, &mut state));
    assert!(!nodes.is_empty());
    assert!(
        nodes
            .iter()
            .all(|(node_id, _)| *node_id != id.with(("a11y-row", 0_usize)).accesskit_id())
    );
    let mut ids = nodes
        .iter()
        .map(|(node_id, _)| *node_id)
        .collect::<Vec<_>>();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), nodes.len());
}

#[test]
fn cursor_selection_bookmark_and_mark_are_text_without_interactive_actions() {
    let rig = Rig::new([700.0, 300.0]).with_accesskit();
    let source = Source::new(10);
    let id = Id::unique("status-accessibility");
    let cfg = ListingConfig {
        sticky_header: false,
        line_tags: true,
        ..Default::default()
    };
    let mut state = ListingState::new();
    frame(&rig, id, &source, &cfg, &mut state);
    state.cursor = Some(Cursor {
        line: 0,
        address: Some(0x1000),
    });
    state.selection.replace_range(0..1);
    state.bookmarks.toggle(0x1000, "bookmark");
    state.marks.set(
        0x1000,
        Mark {
            color: egui::Color32::RED,
            label: "😀".repeat(10_000).into(),
        },
    );
    let nodes = rows(&frame(&rig, id, &source, &cfg, &mut state));
    let node = &nodes
        .iter()
        .find(|(node_id, _)| *node_id == id.with(("a11y-row", 0_usize)).accesskit_id())
        .unwrap()
        .1;
    let value = node.value().unwrap();
    for status in [
        "курсор",
        "выделено",
        "закладка",
        "метка источника",
        "маркер:",
        "тег: TAG",
        "код: CODE_A",
        "…",
    ] {
        assert!(value.contains(status), "{status}: {value}");
    }
    assert_readonly_bounds(&nodes, rig.screen_rect());
}

#[test]
fn two_panels_use_disjoint_ids_and_disabled_accesskit_has_no_tree() {
    let source = Source::new(10);
    let cfg = ListingConfig {
        sticky_header: false,
        ..Default::default()
    };
    let mut left = ListingState::new();
    let mut right = ListingState::new();
    let rig = Rig::new([750.0, 300.0]).with_accesskit();
    let output = rig.frame(vec![], |ui| {
        ui.horizontal(|ui| {
            for (name, state) in [("left-a11y", &mut left), ("right-a11y", &mut right)] {
                ui.allocate_ui(Vec2::new(350.0, 250.0), |ui| {
                    listing(
                        ui,
                        Id::unique(name),
                        &source,
                        &cfg,
                        &ListingTheme::default(),
                        &KeyMap::default(),
                        state,
                    );
                });
            }
        });
    });
    let nodes = rows(&output);
    for name in ["left-a11y", "right-a11y"] {
        assert!(
            nodes.iter().any(|(node_id, _)| *node_id
                == Id::unique(name).with(("a11y-row", 0_usize)).accesskit_id())
        );
    }
    let mut ids = nodes.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), nodes.len());
    let disabled = Rig::new([700.0, 300.0]);
    let mut state = ListingState::new();
    assert!(
        frame(
            &disabled,
            Id::unique("disabled-a11y"),
            &source,
            &cfg,
            &mut state
        )
        .accesskit_update()
        .is_none()
    );
}
