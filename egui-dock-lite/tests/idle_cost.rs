//! Парный headless cost probe: CPU всего кадра, без native renderer/FPS обещаний.
use egui_dock_lite::{
    DockConfig, DockLayout, DockPanel, DockState, DockTheme, GroupLayout, LayoutNode, PanelId,
    SplitAxis, dock_area,
};
use egui_tabs::TabItem;
use egui_test_rig::Rig;
use std::{
    hint::black_box,
    time::{Duration, Instant},
};

struct View;
impl TabItem for View {
    fn title(&self) -> &str {
        "Panel"
    }
}

fn tree(first: u64, count: u64, balanced: bool, level: usize) -> LayoutNode {
    if count == 1 {
        return LayoutNode::Group(GroupLayout {
            panels: vec![PanelId(first)],
            active: Some(PanelId(first)),
        });
    }
    let left = if balanced { count / 2 } else { 1 };
    LayoutNode::Split {
        axis: if level.is_multiple_of(2) {
            SplitAxis::Horizontal
        } else {
            SplitAxis::Vertical
        },
        ratio: 0.5,
        a: Box::new(tree(first, left, balanced, level + 1)),
        b: Box::new(tree(first + left, count - left, balanced, level + 1)),
    }
}

#[test]
#[ignore = "Парный CPU probe запускается явно без параллельной компиляции"]
fn idle_cost_probe() {
    for count in [1, 10, 50] {
        for balanced in [true, false] {
            for focused in [true, false] {
                for content in [false, true] {
                    let rig = Rig::new([1600.0, 1000.0]).warmed_up();
                    rig.set_focused(focused);
                    let layout = DockLayout {
                        root: Some(tree(1, count, balanced, 0)),
                        ..DockLayout::default()
                    };
                    let mut dock =
                        DockState::from_layout(&layout, |id| Some(DockPanel::new(id, View)));
                    let config = DockConfig::default();
                    let theme = DockTheme::default();
                    let mut frame = || {
                        rig.frame(vec![], |ui| {
                            black_box(dock_area(
                                ui,
                                "cost",
                                &mut dock,
                                &config,
                                &theme,
                                |ui, _, _| {
                                    if content {
                                        ui.label("Content");
                                    }
                                },
                            ));
                        })
                    };
                    for _ in 0..60 {
                        black_box(frame());
                    }
                    let mut samples = Vec::with_capacity(400);
                    let mut wake_frames = 0;
                    for _ in 0..400 {
                        let now = Instant::now();
                        let output = frame();
                        samples.push(now.elapsed().as_secs_f64() * 1e6);
                        wake_frames += usize::from(output.repaint_delay() != Duration::MAX);
                        black_box(output);
                    }
                    samples.sort_by(f64::total_cmp);
                    println!(
                        "DOCK_COST groups={count} balanced={balanced} focused={focused} content={content} samples=400 p50_us={:.3} p95_us={:.3} p99_us={:.3} wake_frames={wake_frames}",
                        samples[200], samples[380], samples[396]
                    );
                }
            }
        }
    }
}
