//! Клавиатурное управление разделителями (`DockConfig::keyboard_splitters`):
//! фокус по Tab, стрелки, Home / End, минимумы, AccessKit, выключено по
//! умолчанию.

use egui::{Event, Key, Modifiers};
use egui_dock_lite::{
    DockConfig, DockEvents, DockPanel, DockState, DockTheme, DropZone, LayoutNode, SplitAxis,
    dock_area,
};
use egui_tabs::TabItem;
use egui_test_rig::{Rig, ev};

#[derive(Debug)]
struct View(&'static str);

impl TabItem for View {
    fn title(&self) -> &str {
        self.0
    }
}

struct Harness {
    rig: Rig,
    dock: DockState<View>,
    cfg: DockConfig,
    area_id: egui::Id,
}

impl Harness {
    /// A | B (горизонтальный сплит 50/50) в области 800x600.
    fn new(cfg: DockConfig, zone: DropZone) -> Self {
        let mut dock = DockState::new([DockPanel::new("a", View("a"))]);
        let a = dock.root_group().unwrap();
        dock.split(a, zone, 0.5, [DockPanel::new("b", View("b"))])
            .unwrap();
        let mut h = Self {
            rig: Rig::new([800.0, 600.0]).warmed_up(),
            dock,
            cfg,
            area_id: egui::Id::NULL,
        };
        h.settle(3);
        h
    }

    fn frame(&mut self, events: Vec<Event>) -> DockEvents {
        let (dock, cfg) = (&mut self.dock, &self.cfg);
        let theme = DockTheme::default();
        let mut out = DockEvents::default();
        self.rig.frame(events, |ui| {
            self.area_id = ui.make_persistent_id("dock");
            out = dock_area(ui, "dock", dock, cfg, &theme, |ui, v, _| {
                ui.label(v.0);
            });
        });
        out
    }

    fn settle(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(vec![]);
        }
    }

    fn key(&mut self, key: Key, mods: Modifiers) -> DockEvents {
        let e = self.frame(ev::key(key, mods));
        self.settle(1);
        e
    }

    fn ratio(&self) -> f32 {
        match self.dock.layout().root {
            Some(LayoutNode::Split { ratio, .. }) => ratio,
            other => panic!("{other:?}"),
        }
    }

    /// Ширина (или высота) за вычетом разделителя — база доли.
    fn avail(&self, horizontal: bool) -> f32 {
        let area = self.dock.area_rect();
        let along = if horizontal {
            area.width()
        } else {
            area.height()
        };
        along - self.cfg.splitter_width
    }

    /// Разделитель держит клавиатурный фокус egui.
    fn splitter_focused(&self) -> bool {
        let focused = self.rig.ctx().memory(|m| m.focused());
        (1..16).any(|k| focused == Some(self.area_id.with(("dock-split", k as u64))))
    }

    /// Tab, пока фокус не придёт на разделитель (не более `limit` раз).
    fn tab_to_splitter(&mut self, limit: usize) -> bool {
        for _ in 0..limit {
            if self.splitter_focused() {
                return true;
            }
            self.frame(ev::key(Key::Tab, Modifiers::NONE));
            self.settle(2);
        }
        self.splitter_focused()
    }
}

fn keyboard() -> DockConfig {
    DockConfig {
        keyboard_splitters: true,
        ..DockConfig::default()
    }
}

#[test]
fn disabled_by_default_splitter_is_not_focusable() {
    assert!(!DockConfig::default().keyboard_splitters);
    let mut h = Harness::new(DockConfig::default(), DropZone::Right);
    assert!(
        !h.tab_to_splitter(12),
        "без флага разделитель не в порядке Tab"
    );
    let before = h.ratio();
    // Стрелки без фокуса на разделителе его не двигают.
    for key in [Key::ArrowRight, Key::ArrowLeft, Key::Home, Key::End] {
        h.key(key, Modifiers::NONE);
    }
    assert_eq!(h.ratio(), before);
}

#[test]
fn enabled_splitter_takes_focus_by_tab() {
    let mut h = Harness::new(keyboard(), DropZone::Right);
    assert!(h.tab_to_splitter(12), "Tab доходит до разделителя");
}

#[test]
fn arrows_move_by_step_once_per_key_and_report_layout_changed() {
    let mut h = Harness::new(keyboard(), DropZone::Right);
    assert!(h.tab_to_splitter(12));
    let avail = h.avail(true);
    let start = h.ratio();
    let e = h.frame(ev::key(Key::ArrowRight, Modifiers::NONE));
    assert!(e.layout_changed(), "изменение доли сообщается");
    let after = h.ratio();
    assert!(
        (after - start - 10.0 / avail).abs() < 1e-4,
        "шаг 10 px: {start} -> {after} при avail {avail}"
    );
    assert!(
        !h.frame(vec![]).layout_changed(),
        "ровно один раз на нажатие"
    );
    // Влево — обратно.
    let e = h.frame(ev::key(Key::ArrowLeft, Modifiers::NONE));
    assert!(e.layout_changed());
    assert!((h.ratio() - start).abs() < 1e-4);
    // Фокус остался на разделителе (стрелки не ушли в навигацию).
    h.settle(1);
    assert!(h.splitter_focused());
}

#[test]
fn shift_arrow_is_a_fine_step() {
    let mut h = Harness::new(keyboard(), DropZone::Right);
    assert!(h.tab_to_splitter(12));
    let avail = h.avail(true);
    let start = h.ratio();
    h.key(Key::ArrowRight, Modifiers::SHIFT);
    assert!((h.ratio() - start - 1.0 / avail).abs() < 1e-4);
}

#[test]
fn home_and_end_go_to_the_minimum_and_maximum_respecting_minima() {
    let mut h = Harness::new(keyboard(), DropZone::Right);
    assert!(h.tab_to_splitter(12));
    let avail = h.avail(true);
    let min = h.cfg.min_group_size.x;
    let e = h.frame(ev::key(Key::Home, Modifiers::NONE));
    assert!(e.layout_changed());
    assert!(
        (h.ratio() - min / avail).abs() < 1e-3,
        "Home: левая группа = минимум"
    );
    let e = h.frame(ev::key(Key::End, Modifiers::NONE));
    assert!(e.layout_changed());
    assert!(
        (h.ratio() - (1.0 - min / avail)).abs() < 1e-3,
        "End: правая группа = минимум"
    );
    // На границе дальнейший шаг не меняет долю и не шумит.
    let e = h.frame(ev::key(Key::ArrowRight, Modifiers::NONE));
    assert!(!e.layout_changed());
    assert!((h.ratio() - (1.0 - min / avail)).abs() < 1e-3);
}

#[test]
fn many_presses_never_cross_the_minimum() {
    let mut h = Harness::new(keyboard(), DropZone::Right);
    assert!(h.tab_to_splitter(12));
    let avail = h.avail(true);
    let min = h.cfg.min_group_size.x;
    for _ in 0..200 {
        h.frame(ev::key(Key::ArrowLeft, Modifiers::NONE));
    }
    assert!(h.ratio() >= min / avail - 1e-4, "{}", h.ratio());
}

#[test]
fn vertical_split_uses_up_and_down_and_ignores_the_other_axis() {
    let mut h = Harness::new(keyboard(), DropZone::Bottom);
    assert!(matches!(
        h.dock.layout().root,
        Some(LayoutNode::Split {
            axis: SplitAxis::Vertical,
            ..
        })
    ));
    assert!(h.tab_to_splitter(12));
    let avail = h.avail(false);
    let start = h.ratio();
    // Поперечная ось ничего не двигает.
    let e = h.frame(ev::key(Key::ArrowRight, Modifiers::NONE));
    assert!(!e.layout_changed());
    assert_eq!(h.ratio(), start);
    h.settle(1);
    assert!(h.splitter_focused());
    let e = h.frame(ev::key(Key::ArrowDown, Modifiers::NONE));
    assert!(e.layout_changed());
    assert!((h.ratio() - start - 10.0 / avail).abs() < 1e-4);
}

#[test]
fn keyboard_requires_resizable_splits() {
    let mut cfg = keyboard();
    cfg.resizable_splits = false;
    let mut h = Harness::new(cfg, DropZone::Right);
    assert!(
        !h.tab_to_splitter(12),
        "без resizable_splits не фокусируется"
    );
}

#[test]
fn accesskit_exposes_the_ratio_as_a_numeric_value_only_when_enabled() {
    use egui::accesskit::Role;
    for (cfg, expect_value) in [(keyboard(), true), (DockConfig::default(), false)] {
        let mut h = Harness::new(cfg, DropZone::Right);
        h.rig.ctx().enable_accesskit();
        h.settle(1);
        let (dock, cfg) = (&mut h.dock, &h.cfg);
        let theme = DockTheme::default();
        let out = h.rig.frame(vec![], |ui| {
            dock_area(ui, "dock", dock, cfg, &theme, |ui, v, _| {
                ui.label(v.0);
            });
        });
        let update = out.accesskit_update().expect("AccessKit");
        let node = update
            .nodes
            .iter()
            .map(|(_, n)| n)
            .find(|n| n.role() == Role::Splitter)
            .expect("разделитель");
        match (expect_value, node.numeric_value()) {
            (true, Some(v)) => assert!((v - 50.0).abs() < 1.0, "{v}"),
            (false, None) => {}
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn an_idle_focused_splitter_requests_no_repaint() {
    let mut h = Harness::new(keyboard(), DropZone::Right);
    assert!(h.tab_to_splitter(12));
    h.settle(3);
    let (dock, cfg) = (&mut h.dock, &h.cfg);
    let theme = DockTheme::default();
    let out = h.rig.frame(vec![], |ui| {
        dock_area(ui, "dock", dock, cfg, &theme, |ui, v, _| {
            ui.label(v.0);
        });
    });
    assert_eq!(
        out.repaint_delay(),
        std::time::Duration::MAX,
        "событийная модель"
    );
}

// ─── Действия AccessKit (как у egui::Slider) ─────────────────────────────

/// Запросы AT ко всем возможным id разделителя: чужие id игнорируются.
fn at_request(
    h: &Harness,
    action: egui::accesskit::Action,
    data: Option<egui::accesskit::ActionData>,
) -> Vec<Event> {
    (1..16)
        .map(|k| {
            Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
                action,
                target_tree: egui::accesskit::TreeId::ROOT,
                target_node: h.area_id.with(("dock-split", k as u64)).accesskit_id(),
                data: data.clone(),
            })
        })
        .collect()
}

#[test]
fn accesskit_increment_decrement_and_set_value_move_the_splitter() {
    use egui::accesskit::{Action, ActionData};
    let mut h = Harness::new(keyboard(), DropZone::Right);
    let avail = h.avail(true);
    let start = h.ratio();
    // Без клавиатурного фокуса: действие адресовано узлу.
    let e = h.frame(at_request(&h, Action::Increment, None));
    assert!(e.layout_changed());
    assert!((h.ratio() - start - 10.0 / avail).abs() < 1e-4);
    assert!(!h.frame(vec![]).layout_changed(), "ровно один раз");
    let e = h.frame(at_request(&h, Action::Decrement, None));
    assert!(e.layout_changed());
    assert!((h.ratio() - start).abs() < 1e-4);
    // SetValue — доля в процентах.
    let e = h.frame(at_request(
        &h,
        Action::SetValue,
        Some(ActionData::NumericValue(30.0)),
    ));
    assert!(e.layout_changed());
    assert!((h.ratio() - 0.3).abs() < 1e-3, "{}", h.ratio());
    // Значение вне допустимого зажимается минимумами групп.
    let min = h.cfg.min_group_size.x;
    h.frame(at_request(
        &h,
        Action::SetValue,
        Some(ActionData::NumericValue(0.0)),
    ));
    assert!((h.ratio() - min / avail).abs() < 1e-3);
    h.frame(at_request(
        &h,
        Action::SetValue,
        Some(ActionData::NumericValue(1.0e9)),
    ));
    assert!((h.ratio() - (1.0 - min / avail)).abs() < 1e-3);
    // Мусор (NaN) игнорируется.
    let before = h.ratio();
    let e = h.frame(at_request(
        &h,
        Action::SetValue,
        Some(ActionData::NumericValue(f64::NAN)),
    ));
    assert!(!e.layout_changed());
    assert_eq!(h.ratio(), before);
}

#[test]
fn accesskit_node_advertises_the_actions_only_when_enabled() {
    use egui::accesskit::{Action, Role};
    for (cfg, expect) in [(keyboard(), true), (DockConfig::default(), false)] {
        let mut h = Harness::new(cfg, DropZone::Right);
        h.rig.ctx().enable_accesskit();
        h.settle(1);
        let (dock, cfg) = (&mut h.dock, &h.cfg);
        let theme = DockTheme::default();
        let out = h.rig.frame(vec![], |ui| {
            dock_area(ui, "dock", dock, cfg, &theme, |ui, v, _| {
                ui.label(v.0);
            });
        });
        let update = out.accesskit_update().expect("AccessKit");
        let node = update
            .nodes
            .iter()
            .map(|(_, n)| n)
            .find(|n| n.role() == Role::Splitter)
            .expect("разделитель");
        for action in [Action::Increment, Action::Decrement, Action::SetValue] {
            assert_eq!(node.supports_action(action), expect, "{action:?}");
        }
    }
}

#[test]
fn accesskit_actions_are_ignored_when_keyboard_splitters_are_off() {
    use egui::accesskit::Action;
    let mut h = Harness::new(DockConfig::default(), DropZone::Right);
    let before = h.ratio();
    let e = h.frame(at_request(&h, Action::Increment, None));
    assert!(!e.layout_changed());
    assert_eq!(h.ratio(), before);
}

#[test]
fn home_and_end_in_one_frame_end_wins() {
    let mut h = Harness::new(keyboard(), DropZone::Right);
    assert!(h.tab_to_splitter(12));
    let avail = h.avail(true);
    let min = h.cfg.min_group_size.x;
    let mut events = ev::key(Key::Home, Modifiers::NONE);
    events.extend(ev::key(Key::End, Modifiers::NONE));
    h.frame(events);
    assert!((h.ratio() - (1.0 - min / avail)).abs() < 1e-3);
}
