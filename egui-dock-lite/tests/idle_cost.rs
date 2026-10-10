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

// ─── Событийная модель: простой без перерисовок ─────────────────────────

mod idle {
    use super::*;
    use egui::{Event, Modifiers, Pos2, Rect, Vec2};
    use egui_dock_lite::{DockEvents, DropZone};
    use egui_test_rig::ev;

    struct Item(&'static str);
    impl TabItem for Item {
        fn title(&self) -> &str {
            self.0
        }
    }

    struct Bench {
        rig: Rig,
        dock: DockState<Item>,
        cfg: DockConfig,
        theme: DockTheme,
    }

    impl Bench {
        fn new() -> Self {
            let mut dock = DockState::new([
                DockPanel::new("a1", Item("a1")),
                DockPanel::new("a2", Item("a2")),
            ]);
            let a = dock.root_group().unwrap();
            dock.split(a, DropZone::Right, 0.5, [DockPanel::new("b1", Item("b1"))])
                .unwrap();
            dock.add_floating(
                [DockPanel::new("f1", Item("f1"))],
                Rect::from_min_size(Pos2::new(200.0, 200.0), Vec2::new(260.0, 180.0)),
            )
            .unwrap();
            let mut b = Self {
                rig: Rig::new([800.0, 600.0]).warmed_up(),
                dock,
                cfg: DockConfig::docking(),
                theme: DockTheme::default(),
            };
            // Появление окна и анимации лент затухают за конечное число кадров.
            for _ in 0..40 {
                b.frame(vec![]);
            }
            b
        }

        fn frame(&mut self, events: Vec<Event>) -> (egui_test_rig::FrameOutput, DockEvents) {
            let mut dock_events = DockEvents::default();
            let out = self.rig.frame(events, |ui| {
                dock_events = dock_area(
                    ui,
                    "idle",
                    &mut self.dock,
                    &self.cfg,
                    &self.theme,
                    |ui, v, _| {
                        ui.label(v.0);
                    },
                );
            });
            (out, dock_events)
        }
    }

    #[test]
    fn settled_dock_requests_no_repaint_and_reports_nothing() {
        let mut b = Bench::new();
        let layout = b.dock.layout();
        for n in 0..20 {
            let (out, e) = b.frame(vec![]);
            assert_eq!(
                out.repaint_delay(),
                Duration::MAX,
                "кадр {n}: док не должен будить цикл в простое"
            );
            assert!(e.events().is_empty(), "кадр {n}: {e:?}");
            assert!(!e.layout_changed() && !e.is_dragging(), "кадр {n}");
        }
        assert_eq!(b.dock.layout(), layout);
    }

    #[test]
    fn stationary_held_drag_requests_no_repaint_and_changes_nothing() {
        let mut b = Bench::new();
        let layout = b.dock.layout();
        let a = b.dock.root_group().unwrap();
        let strip = b.dock.strip_rect(a).unwrap();
        let from = Pos2::new(strip.left() + 34.0, strip.top() + 12.0);
        let to = Pos2::new(600.0, 450.0);
        b.frame(ev::press(from, Modifiers::NONE));
        for i in 1..=8 {
            b.frame(vec![Event::PointerMoved(
                from + (to - from) * (i as f32 / 8.0),
            )]);
        }
        let (_, e) = b.frame(vec![Event::PointerMoved(to)]);
        assert!(e.is_dragging(), "перетаскивание идёт");
        // Анимации превью/целей затухают, дальше — тишина.
        for _ in 0..40 {
            b.frame(vec![]);
        }
        for n in 0..20 {
            let (out, e) = b.frame(vec![]);
            assert_eq!(out.repaint_delay(), Duration::MAX, "кадр {n}");
            assert!(e.is_dragging());
            assert!(
                e.events().is_empty() && !e.layout_changed(),
                "кадр {n}: {e:?}"
            );
        }
        assert_eq!(
            b.dock.layout(),
            layout,
            "раскладка не менялась до отпускания"
        );
    }
}
