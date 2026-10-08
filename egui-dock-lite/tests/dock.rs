//! Headless-тесты дока на `egui-test-rig`.

use egui::{Event, Modifiers, Pos2, Rect, Vec2};
use egui_dock_lite::{
    DockConfig, DockEvent, DockEvents, DockLayout, DockPanel, DockState, DockTarget, DockTheme,
    DropZone, GroupId, LayoutNode, PanelId, SplitAxis, dock_area, targets,
};
use egui_tabs::TabItem;
use egui_test_rig::{Rig, ev};

// Регрессии модернизации используют тот же Harness и общие часы Rig.

#[derive(Debug)]
struct View {
    title: String,
}

impl TabItem for View {
    fn title(&self) -> &str {
        &self.title
    }
}

fn panel(name: &str) -> DockPanel<View> {
    DockPanel::new(
        name,
        View {
            title: name.to_owned(),
        },
    )
}

fn pid(name: &str) -> PanelId {
    PanelId::named(name)
}

fn establish_drag(h: &mut Harness, from: Pos2, to: Pos2) {
    h.frame(ev::press(from, Modifiers::NONE));
    for i in 1..=8 {
        h.frame(vec![Event::PointerMoved(
            from + (to - from) * (i as f32 / 8.0),
        )]);
    }
    assert!(h.frame(vec![Event::PointerMoved(to)]).is_dragging());
}

#[test]
fn modern_release_position_precedes_later_hover() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let from = first_tab(&h, a);
    let to = compass(&h, b, DropZone::Center);
    establish_drag(&mut h, from, to);
    let mut release = ev::release(to, Modifiers::NONE);
    release.push(Event::PointerMoved(Pos2::new(900.0, 700.0)));
    h.frame(release);
    assert_eq!(h.dock.group_of(pid("a1")), Some(b));
    assert!(h.dock.floating_groups().is_empty());
}

#[test]
fn modern_release_before_pointer_gone_finishes_once() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let from = first_tab(&h, a);
    let to = compass(&h, b, DropZone::Center);
    establish_drag(&mut h, from, to);
    let mut release = ev::release(to, Modifiers::NONE);
    release.push(Event::PointerGone);
    let events = h.frame(release);
    assert_eq!(h.dock.group_of(pid("a1")), Some(b));
    assert!(!h.dock.is_dragging());
    assert!(events.layout_changed());
    assert!(!h.frame(vec![]).layout_changed());
}

#[test]
fn modern_native_focus_loss_cancels_without_stale_drop() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let from = first_tab(&h, a);
    let to = compass(&h, b, DropZone::Center);
    establish_drag(&mut h, from, to);
    h.rig.set_focused(false);
    assert!(!h.frame(vec![]).is_dragging());
    assert!(!h.dock.is_dragging());
    h.rig.set_focused(true);
    h.frame(ev::release(to, Modifiers::NONE));
    assert_eq!(h.dock.group_of(pid("a1")), Some(a));
}

#[test]
fn modern_active_snapshot_reports_save_signal() {
    let (mut h, a, _) = Harness::two_columns(DockConfig::default());
    let s = h.dock.strip_rect(a).unwrap();
    let e = h.frame(ev::click(
        Pos2::new(s.left() + 105.0, s.top() + 12.0),
        Modifiers::NONE,
    ));
    assert_eq!(h.dock.active_panel(a), Some(pid("a2")));
    assert_eq!(e.activated(), Some(pid("a2")));
    assert!(e.layout_changed());
    assert!(!h.frame(vec![]).layout_changed());
}

#[test]
fn modern_keyboard_close_targets_focused_group() {
    let mut cfg = DockConfig::default();
    cfg.tabs.keyboard_shortcuts = true;
    let (mut h, _, b) = Harness::two_columns(cfg);
    h.rig = Rig::new([800.0, 600.0])
        .sync_modifiers(egui_test_rig::ModifierSync::FromKeys)
        .warmed_up();
    h.dock.set_active(pid("b1"));
    h.settle(2);
    assert_eq!(h.dock.focused_group(), Some(b));
    h.frame(ev::key(
        egui::Key::W,
        Modifiers {
            ctrl: true,
            command: true,
            ..Modifiers::NONE
        },
    ));
    assert!(h.dock.contains(pid("a1")));
    assert!(!h.dock.contains(pid("b1")));
}

#[test]
fn modern_click_and_shortcut_in_same_frame_targets_new_group() {
    let mut cfg = DockConfig::default();
    cfg.tabs.keyboard_shortcuts = true;
    let (mut h, _, b) = Harness::two_columns(cfg);
    h.rig = Rig::new([800.0, 600.0])
        .sync_modifiers(egui_test_rig::ModifierSync::FromKeys)
        .warmed_up();
    h.settle(3);
    let mut events = ev::click(first_tab(&h, b), Modifiers::NONE);
    events.extend(ev::key(
        egui::Key::W,
        Modifiers {
            ctrl: true,
            command: true,
            ..Modifiers::NONE
        },
    ));
    h.frame(events);
    assert!(h.dock.contains(pid("a1")));
    assert!(!h.dock.contains(pid("b1")));
}

#[test]
fn modern_lost_owner_cannot_finish_or_restart_held_drag() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let from = first_tab(&h, a);
    let to = compass(&h, b, DropZone::Center);
    establish_drag(&mut h, from, to);
    h.rig.ctx().stop_dragging();
    h.frame(vec![Event::PointerMoved(to)]);
    assert!(!h.dock.is_dragging());
    h.frame(ev::release(to, Modifiers::NONE));
    assert_eq!(h.dock.group_of(pid("a1")), Some(a));
}

#[test]
fn modern_owner_cancel_before_release_frame_cannot_finish_drag() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let from = first_tab(&h, a);
    let to = compass(&h, b, DropZone::Center);
    establish_drag(&mut h, from, to);
    h.rig.ctx().stop_dragging();
    let ev = h.frame(ev::release(to, Modifiers::NONE));
    assert_eq!(h.dock.group_of(pid("a1")), Some(a));
    assert!(!ev.layout_changed());
    assert!(!h.dock.is_dragging());
}

#[test]
fn modern_secondary_release_does_not_finish_primary_drag() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let from = first_tab(&h, a);
    let to = compass(&h, b, DropZone::Center);
    establish_drag(&mut h, from, to);
    h.frame(vec![Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Secondary,
        pressed: false,
        modifiers: Modifiers::NONE,
    }]);
    assert!(h.dock.is_dragging());
    assert_eq!(h.dock.group_of(pid("a1")), Some(a));
    h.frame(ev::release(to, Modifiers::NONE));
    assert_eq!(h.dock.group_of(pid("a1")), Some(b));
}

#[test]
fn modern_stationary_drag_does_not_poll_for_repaint() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let from = first_tab(&h, a);
    let to = compass(&h, b, DropZone::Center);
    establish_drag(&mut h, from, to);
    for n in 0..30 {
        let output = h.rig.frame(vec![], |ui| {
            dock_area(ui, "dock", &mut h.dock, &h.cfg, &h.theme, |_, _, _| {});
        });
        assert!(h.dock.is_dragging());
        if n >= 27 {
            assert_eq!(output.repaint_delay(), std::time::Duration::MAX);
        }
    }
}

#[test]
fn modern_apply_layout_does_not_call_panel_callbacks_during_transfer() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    struct PanicView(Arc<AtomicBool>);
    impl TabItem for PanicView {
        fn title(&self) -> &str {
            "panic"
        }
        fn is_pinned(&self) -> bool {
            assert!(
                !self.0.load(Ordering::Relaxed),
                "Недопустимый callback при переносе владельца"
            );
            false
        }
    }
    let flag = Arc::new(AtomicBool::new(false));
    let mut d = DockState::new([DockPanel::new("panic", PanicView(flag.clone()))]);
    let saved = d.layout();
    flag.store(true, Ordering::Relaxed);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| d.apply_layout(&saved)));
    assert!(result.is_ok());
    assert_eq!(d.panel_count(), 1);
    assert!(d.contains(pid("panic")));
}

#[test]
fn modern_splitter_release_applies_final_geometry_before_drawing() {
    let (mut h, a, _) = Harness::two_columns(DockConfig::default());
    let from = h.dock.splitter_rects()[0].center();
    h.frame(ev::press(from, Modifiers::NONE));
    h.frame(vec![Event::PointerMoved(from + Vec2::new(30.0, 0.0))]);
    let before = h.dock.layout();
    let e = h.frame(ev::release(from + Vec2::new(80.0, 0.0), Modifiers::NONE));
    assert!(e.layout_changed());
    assert_ne!(h.dock.layout(), before);
    let drawn = h.dock.group_rect(a).unwrap();
    assert!((drawn.right() - (from.x + 80.0 - h.cfg.splitter_width * 0.5)).abs() < 1.0);
    assert!(!h.frame(vec![]).layout_changed());
}

#[test]
fn modern_splitter_notifies_persistence_once_on_completion() {
    let (mut h, _, _) = Harness::two_columns(DockConfig::default());
    let from = h.dock.splitter_rects()[0].center();
    h.frame(ev::press(from, Modifiers::NONE));
    let before = h.dock.layout();
    let live = h.frame(vec![Event::PointerMoved(from + Vec2::new(30.0, 0.0))]);
    assert_ne!(h.dock.layout(), before);
    assert!(
        !live.layout_changed(),
        "Сохранение выполняется по завершению жеста"
    );
    assert!(
        h.frame(ev::release(from + Vec2::new(80.0, 0.0), Modifiers::NONE))
            .layout_changed()
    );
    assert!(!h.frame(vec![]).layout_changed());
}

#[test]
fn modern_splitter_native_cancel_commits_once_without_held_resume() {
    let (mut h, _, _) = Harness::two_columns(DockConfig::default());
    let from = h.dock.splitter_rects()[0].center();
    h.frame(ev::press(from, Modifiers::NONE));
    h.frame(vec![Event::PointerMoved(from + Vec2::new(30.0, 0.0))]);
    let live = h.dock.layout();
    h.rig.set_focused(false);
    assert!(
        h.frame(vec![Event::PointerMoved(from + Vec2::new(80.0, 0.0))])
            .layout_changed()
    );
    assert_eq!(h.dock.layout(), live);
    h.rig.set_focused(true);
    assert!(
        !h.frame(vec![Event::PointerMoved(from + Vec2::new(100.0, 0.0))])
            .layout_changed()
    );
    h.frame(ev::release(from + Vec2::new(100.0, 0.0), Modifiers::NONE));
    assert_eq!(h.dock.layout(), live);
}

#[test]
fn modern_forget_ui_state_stops_owned_splitter_without_losing_panels() {
    let (mut h, _, _) = Harness::two_columns(DockConfig::default());
    let from = h.dock.splitter_rects()[0].center();
    h.frame(ev::press(from, Modifiers::NONE));
    h.frame(vec![Event::PointerMoved(from + Vec2::new(30.0, 0.0))]);
    assert!(h.rig.ctx().dragged_id().is_some());
    let saved = h.dock.layout();
    h.rig.frame(vec![], |ui| h.dock.forget_ui_state(ui, "dock"));
    assert!(h.rig.ctx().dragged_id().is_none());
    assert_eq!(h.dock.layout(), saved);
    assert_eq!(h.dock.panel_count(), 3);
}

#[test]
fn modern_splitter_secondary_release_keeps_primary_owner() {
    let (mut h, _, _) = Harness::two_columns(DockConfig::default());
    let from = h.dock.splitter_rects()[0].center();
    h.frame(ev::press(from, Modifiers::NONE));
    h.frame(vec![Event::PointerMoved(from + Vec2::new(30.0, 0.0))]);
    assert!(
        !h.frame(vec![Event::PointerButton {
            pos: from + Vec2::new(30.0, 0.0),
            button: egui::PointerButton::Secondary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }])
        .layout_changed()
    );
    let before = h.dock.layout();
    assert!(
        h.frame(ev::release(from + Vec2::new(80.0, 0.0), Modifiers::NONE))
            .layout_changed()
    );
    assert_ne!(h.dock.layout(), before);
}

#[test]
fn modern_tiny_targets_fit_or_are_hidden() {
    let r = Rect::from_min_size(Pos2::ZERO, Vec2::splat(20.0));
    for (_, button) in targets::compass(r, 30.0)
        .into_iter()
        .chain(targets::edge_buttons(r, 30.0))
    {
        assert!(!button.is_positive() || r.contains_rect(button));
    }
}

#[test]
fn modern_overlapping_windows_use_actual_front_order() {
    let (mut h, a, _) = Harness::two_columns(DockConfig::docking());
    let rect = Rect::from_min_size(Pos2::new(180.0, 130.0), Vec2::new(350.0, 260.0));
    let old = h.dock.add_floating([panel("old")], rect).unwrap();
    h.dock.add_floating([panel("new")], rect).unwrap();
    h.settle(3);
    h.dock.set_active(pid("old"));
    h.settle(3);
    let from = first_tab(&h, a);
    let to = h.dock.group_rect(old).unwrap().center();
    establish_drag(&mut h, from, to);
    h.frame(ev::release(to, Modifiers::NONE));
    assert_eq!(h.dock.group_of(pid("a1")), Some(old));
}

#[test]
fn modern_invalid_layout_is_rejected_before_factory_or_owner_transfer() {
    use egui_dock_lite::{GroupLayout, LayoutError, LayoutLimits};
    let mut root = LayoutNode::Group(GroupLayout::default());
    for _ in 0..128 {
        root = LayoutNode::Split {
            axis: SplitAxis::Horizontal,
            ratio: 0.5,
            a: Box::new(root),
            b: Box::new(LayoutNode::Group(GroupLayout::default())),
        };
    }
    let layout = DockLayout {
        root: Some(root),
        ..DockLayout::default()
    };
    assert_eq!(
        layout.validate(LayoutLimits::default()),
        Err(LayoutError::DepthLimit)
    );
    let mut calls = 0;
    let result = DockState::<View>::try_from_layout(&layout, |_| {
        calls += 1;
        None
    });
    assert!(matches!(result, Err(LayoutError::DepthLimit)));
    assert_eq!(calls, 0);
    let mut state = DockState::new([panel("keep")]);
    let original = state.layout();
    assert_eq!(
        state.try_apply_layout(&layout),
        Err(LayoutError::DepthLimit)
    );
    assert_eq!(state.layout(), original);
    assert!(state.contains(pid("keep")));
    assert_eq!(
        original.validate(LayoutLimits {
            max_panels: 0,
            ..LayoutLimits::default()
        }),
        Err(LayoutError::PanelLimit)
    );
    assert_eq!(
        original.validate(LayoutLimits {
            max_nodes: 0,
            ..LayoutLimits::default()
        }),
        Err(LayoutError::NodeLimit)
    );
}

#[test]
fn modern_try_split_returns_rejected_owners_and_bounds_runtime_depth() {
    let mut dock = DockState::new([panel("keep")]);
    let gid = dock.root_group().unwrap();
    let rejected = dock
        .try_split(gid, DropZone::Center, 0.5, [panel("return")])
        .unwrap_err();
    assert_eq!(rejected.len(), 1);
    assert_eq!(rejected[0].id(), pid("return"));
    assert_eq!(dock.panel_count(), 1);
    let mut count = 0;
    for i in 0..200 {
        match dock.try_split(gid, DropZone::Right, 0.5, [panel(&format!("added-{i}"))]) {
            Ok(_) => count += 1,
            Err(panels) => {
                assert_eq!(panels.len(), 1);
                assert!(!dock.contains(panels[0].id()));
                break;
            }
        }
    }
    assert_eq!(count, 127);
    assert_eq!(dock.panel_count(), count + 1);
    assert!(
        dock.layout()
            .validate(egui_dock_lite::LayoutLimits::default())
            .is_ok()
    );
}

#[test]
fn modern_permission_change_cancels_active_drag() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let from = first_tab(&h, a);
    let to = compass(&h, b, DropZone::Center);
    establish_drag(&mut h, from, to);
    h.dock
        .panel_mut(pid("a1"))
        .unwrap()
        .set_allow_docking(false);
    h.frame(ev::release(to, Modifiers::NONE));
    assert_eq!(h.dock.group_of(pid("a1")), Some(a));
    assert!(!h.dock.is_dragging());
}

#[test]
fn modern_programmatic_remove_frees_retired_window_state() {
    let (mut h, _, _) = Harness::two_columns(DockConfig::default());
    let gid = h
        .dock
        .add_floating(
            [panel("temp")],
            Rect::from_min_size(Pos2::new(100.0, 100.0), Vec2::new(300.0, 200.0)),
        )
        .unwrap();
    h.settle(3);
    let wid = (h.area_id, "dock-float", gid.get());
    assert!(egui_window::WindowPanel::state(h.rig.ctx(), wid).is_some());
    drop(h.dock.remove_panel(pid("temp")));
    h.settle(3);
    assert!(!h.dock.is_floating(gid));
    assert!(egui_window::WindowPanel::state(h.rig.ctx(), wid).is_none());
}

struct Harness {
    rig: Rig,
    dock: DockState<View>,
    cfg: DockConfig,
    theme: DockTheme,
    was_dragging: bool,
    area_id: egui::Id,
}

impl Harness {
    /// Два столбца: A = [a1, a2] слева, B = [b1] справа.
    fn two_columns(cfg: DockConfig) -> (Self, GroupId, GroupId) {
        let mut dock = DockState::new([panel("a1"), panel("a2")]);
        let a = dock.root_group().unwrap();
        let b = dock
            .split(a, DropZone::Right, 0.5, [panel("b1")])
            .expect("сплит");
        let mut h = Self {
            rig: Rig::new([800.0, 600.0]).warmed_up(),
            dock,
            cfg,
            theme: DockTheme::default(),
            was_dragging: false,
            area_id: egui::Id::NULL,
        };
        h.settle(3);
        (h, a, b)
    }

    fn frame(&mut self, events: Vec<Event>) -> DockEvents {
        let (dock, cfg, theme) = (&mut self.dock, &self.cfg, &self.theme);
        let mut out = DockEvents::default();
        self.rig.frame(events, |ui| {
            self.area_id = ui.make_persistent_id("dock");
            out = dock_area(ui, "dock", dock, cfg, theme, |ui, v, _ctx| {
                ui.label(v.title.as_str());
            });
        });
        out
    }

    fn settle(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(vec![]);
        }
    }

    /// Перетаскивание основной кнопкой; события всех кадров.
    fn drag(&mut self, from: Pos2, to: Pos2, steps: usize) -> Vec<DockEvent> {
        let mut all = Vec::new();
        let mut dragging = false;
        all.extend_from_slice(self.frame(ev::press(from, Modifiers::NONE)).events());
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let e = self.frame(vec![Event::PointerMoved(from + (to - from) * t)]);
            dragging |= e.is_dragging();
            all.extend_from_slice(e.events());
        }
        // Кадр «постоять» над целью: превью строится по прошлому кадру.
        let e = self.frame(vec![Event::PointerMoved(to)]);
        dragging |= e.is_dragging();
        all.extend_from_slice(e.events());
        all.extend_from_slice(self.frame(ev::release(to, Modifiers::NONE)).events());
        self.settle(2);
        self.was_dragging = dragging;
        all
    }
}

/// Точка на первой вкладке группы (трапеция: скос слева).
fn first_tab(h: &Harness, g: GroupId) -> Pos2 {
    let s = h.dock.strip_rect(g).expect("лента");
    Pos2::new(s.left() + 34.0, s.top() + 12.0)
}

fn compass(h: &Harness, g: GroupId, z: DropZone) -> Pos2 {
    let r = h.dock.group_rect(g).expect("группа");
    targets::compass(r, h.cfg.drop_target_size)
        .into_iter()
        .find(|(zz, _)| *zz == z)
        .unwrap()
        .1
        .center()
}

#[test]
fn disabled_mode_ignores_drags() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::default());
    assert!(!h.cfg.docking_enabled, "докинг выключен по умолчанию");
    let members_before = members(&h);
    let from = first_tab(&h, a);
    let to = compass(&h, b, DropZone::Center);
    let evs = h.drag(from, to, 8);
    assert!(!h.was_dragging, "целей докинга нет");
    assert!(
        !evs.iter().any(|e| matches!(
            e,
            DockEvent::Moved(_) | DockEvent::Floated(_) | DockEvent::Docked(_)
        )),
        "{evs:?}"
    );
    assert_eq!(
        members(&h),
        members_before,
        "перестановка внутри ленты допустима, состав групп — нет"
    );
    assert!(h.dock.floating_groups().is_empty());
    // Меню и программное API остаются у приложения: раскладка из кода
    // меняется и без флага.
    assert!(
        h.dock
            .move_panel(pid("a1"), DockTarget::Group(b, DropZone::Center))
    );
    assert_eq!(h.dock.group_of(pid("a1")), Some(b));
}

#[test]
fn drag_tab_between_groups() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let evs = h.drag(first_tab(&h, a), compass(&h, b, DropZone::Center), 8);
    assert!(h.was_dragging);
    assert!(evs.contains(&DockEvent::Moved(pid("a1"))), "{evs:?}");
    assert_eq!(h.dock.group_panels(b), vec![pid("b1"), pid("a1")]);
    assert_eq!(h.dock.active_panel(b), Some(pid("a1")));
    assert_eq!(h.dock.group_panels(a), vec![pid("a2")]);
    assert_eq!(h.dock.focused_group(), Some(b));
}

#[test]
fn tab_dropped_on_other_strip_joins_group() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    // Сначала уводим вниз (отрыв), затем на ленту B.
    let from = first_tab(&h, a);
    let strip_b = h.dock.strip_rect(b).unwrap();
    let mid = Pos2::new(from.x, 300.0);
    h.frame(ev::press(from, Modifiers::NONE));
    for p in [
        from + Vec2::new(0.0, 20.0),
        mid,
        strip_b.center() + Vec2::new(40.0, 0.0),
    ] {
        h.frame(vec![Event::PointerMoved(p)]);
    }
    let to = strip_b.center() + Vec2::new(60.0, 0.0);
    h.frame(vec![Event::PointerMoved(to)]);
    let e = h.frame(ev::release(to, Modifiers::NONE));
    assert!(e.events().contains(&DockEvent::Moved(pid("a1"))), "{e:?}");
    assert_eq!(h.dock.group_of(pid("a1")), Some(b));
}

#[test]
fn split_via_edge_drop() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let rb = h.dock.group_rect(b).unwrap();
    let evs = h.drag(first_tab(&h, a), compass(&h, b, DropZone::Bottom), 8);
    assert!(evs.contains(&DockEvent::Moved(pid("a1"))), "{evs:?}");
    let groups = h.dock.docked_groups();
    assert_eq!(groups.len(), 3);
    let new = h.dock.group_of(pid("a1")).unwrap();
    assert!(new != a && new != b);
    let (nb, nn) = (
        h.dock.group_rect(b).unwrap(),
        h.dock.group_rect(new).unwrap(),
    );
    assert!(
        nn.top() > nb.bottom() - 1.0,
        "новая группа под B: {nb:?} {nn:?}"
    );
    assert!((nb.height() + nn.height() - rb.height()).abs() < h.cfg.splitter_width + 1.0);
    assert!(evs.iter().any(|e| matches!(e, DockEvent::Moved(_))));

    // Край всей области: слева от всего дерева.
    let area = h.dock.area_rect();
    let left = targets::edge_buttons(area, h.cfg.drop_target_size)[0];
    assert_eq!(left.0, DropZone::Left);
    let evs = h.drag(first_tab(&h, b), left.1.center(), 8);
    assert!(evs.contains(&DockEvent::Moved(pid("b1"))), "{evs:?}");
    let g = h.dock.group_of(pid("b1")).unwrap();
    let r = h.dock.group_rect(g).unwrap();
    assert!((r.left() - area.left()).abs() < 1.0);
    assert!((r.height() - area.height()).abs() < 1.0, "во всю высоту");
    match h.dock.layout().root {
        Some(LayoutNode::Split { axis, .. }) => assert_eq!(axis, SplitAxis::Horizontal),
        other => panic!("{other:?}"),
    }
}

#[test]
fn float_out_and_redock() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    // Мимо целей (угол группы B, не компас) — вынос в окно.
    let rb = h.dock.group_rect(b).unwrap();
    let to = Pos2::new(rb.left() + 60.0, rb.bottom() - 40.0);
    let evs = h.drag(first_tab(&h, a), to, 8);
    assert!(evs.contains(&DockEvent::Floated(pid("a1"))), "{evs:?}");
    let floats = h.dock.floating_groups();
    assert_eq!(floats.len(), 1);
    let f = floats[0];
    assert!(h.dock.is_floating(f));
    assert_eq!(h.dock.group_panels(f), vec![pid("a1")]);
    // Окно появилось с fade-in: даём ему несколько кадров.
    h.settle(4);
    let body = h.dock.group_rect(f).expect("окно показано");
    let wid = (h.area_id, "dock-float", f.get());
    assert!(egui_window::WindowPanel::state(h.rig.ctx(), wid).is_some());

    // Тянем окно за заголовок на центр группы A — возврат в док.
    let title = Pos2::new(body.left() + 30.0, body.top() - 12.0);
    let evs = h.drag(title, compass(&h, a, DropZone::Center), 10);
    assert!(h.was_dragging);
    assert!(evs.contains(&DockEvent::Docked(pid("a1"))), "{evs:?}");
    assert!(h.dock.floating_groups().is_empty());
    assert!(egui_window::WindowPanel::state(h.rig.ctx(), wid).is_none());
    assert_eq!(h.dock.group_of(pid("a1")), Some(a));

    // Меню «открепить» → окно, «вернуть в док» → домой.
    assert!(h.dock.float_panel(
        pid("b1"),
        Rect::from_min_size(Pos2::new(50.0, 50.0), Vec2::splat(200.0))
    ));
    assert_eq!(h.dock.docked_groups(), vec![a]);
    assert!(h.dock.dock_panel_back(pid("b1")));
    assert_eq!(
        h.dock.group_of(pid("b1")),
        Some(a),
        "группа B исчезла — в первую"
    );
}

#[test]
fn context_menu_floats_and_docks_back() {
    let (mut h, a, _b) = Harness::two_columns(DockConfig::docking());
    let tab = first_tab(&h, a);
    h.frame(ev::right_click(tab, Modifiers::NONE));
    let out = {
        let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
        h.rig.frame(vec![], |ui| {
            dock_area(ui, "dock", dock, cfg, theme, |_, _, _| {});
        })
    };
    let item = out.find_text("Открепить в окно").expect("пункт меню");
    let p = item.pos + item.galley.size() * 0.5;
    let e = h.frame(ev::click(p, Modifiers::NONE));
    assert!(e.events().contains(&DockEvent::Floated(pid("a1"))), "{e:?}");
    let f = h.dock.group_of(pid("a1")).unwrap();
    assert!(h.dock.is_floating(f));
    h.settle(4);
    let wid = (h.area_id, "dock-float", f.get());
    assert!(egui_window::WindowPanel::state(h.rig.ctx(), wid).is_some());
    h.frame(ev::right_click(first_tab(&h, f), Modifiers::NONE));
    let out = {
        let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
        h.rig.frame(vec![], |ui| {
            dock_area(ui, "dock", dock, cfg, theme, |_, _, _| {});
        })
    };
    let item = out
        .find_text("Вернуть в док")
        .expect("возврат доступен в меню");
    let e = h.frame(ev::click(
        item.pos + item.galley.size() * 0.5,
        Modifiers::NONE,
    ));
    assert!(e.events().contains(&DockEvent::Docked(pid("a1"))), "{e:?}");
    assert!(egui_window::WindowPanel::state(h.rig.ctx(), wid).is_none());
    assert_eq!(
        h.dock.group_of(pid("a1")),
        Some(a),
        "домой — в исходную группу"
    );
}

#[test]
fn splitter_resize_respects_min_sizes() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::default());
    let s = h.dock.splitter_rects()[0];
    let min = h.cfg.min_group_size.x;
    // Разделители тянутся и без докинга.
    h.drag(s.center(), Pos2::new(2.0, s.center().y), 6);
    let ra = h.dock.group_rect(a).unwrap();
    assert!(ra.width() >= min - 0.5, "{ra:?}");
    assert!(ra.width() <= min + 1.5, "упёрлись в минимум: {ra:?}");
    let s = h.dock.splitter_rects()[0];
    let evs = h.drag(s.center(), Pos2::new(798.0, s.center().y), 6);
    let rb = h.dock.group_rect(b).unwrap();
    assert!(rb.width() >= min - 0.5, "{rb:?}");
    let _ = evs;
    // Серединка — снова пропорционально.
    let s = h.dock.splitter_rects()[0];
    h.drag(s.center(), Pos2::new(300.0, s.center().y), 6);
    let ra = h.dock.group_rect(a).unwrap();
    assert!((ra.right() - 300.0).abs() < 4.0, "{ra:?}");
}

#[test]
fn floating_panel_transfer_keeps_remaining_window_until_last_tab_closes() {
    let (mut h, a, _) = Harness::two_columns(DockConfig::docking());
    let f = h
        .dock
        .add_floating(
            [panel("f1"), panel("f2")],
            Rect::from_min_size(Pos2::new(50.0, 50.0), Vec2::new(300.0, 200.0)),
        )
        .unwrap();
    h.settle(4);
    let wid = (h.area_id, "dock-float", f.get());
    let events = h.drag(first_tab(&h, f), compass(&h, a, DropZone::Center), 8);
    assert!(events.contains(&DockEvent::Docked(pid("f1"))), "{events:?}");
    assert_eq!(h.dock.group_panels(f), vec![pid("f2")]);
    assert!(egui_window::WindowPanel::state(h.rig.ctx(), wid).is_some());
    h.frame(ev::right_click(first_tab(&h, f), Modifiers::NONE));
    let out = {
        let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
        h.rig.frame(vec![], |ui| {
            dock_area(ui, "dock", dock, cfg, theme, |_, _, _| {});
        })
    };
    let item = out.find_text("Закрыть").expect("закрытие вкладки доступно");
    let events = h.frame(ev::click(
        item.pos + item.galley.size() * 0.5,
        Modifiers::NONE,
    ));
    assert!(
        events.events().contains(&DockEvent::Closed(pid("f2"))),
        "{events:?}"
    );
    assert!(!h.dock.is_floating(f));
    assert!(egui_window::WindowPanel::state(h.rig.ctx(), wid).is_none());
}

#[test]
fn nan_config_and_layout_do_not_panic() {
    let layout = DockLayout {
        root: Some(LayoutNode::Split {
            axis: SplitAxis::Vertical,
            ratio: f32::NAN,
            a: Box::new(LayoutNode::Group(egui_dock_lite::GroupLayout {
                panels: vec![pid("a1")],
                active: None,
            })),
            b: Box::new(LayoutNode::Group(egui_dock_lite::GroupLayout {
                panels: vec![pid("b1"), pid("gone")],
                active: Some(pid("b1")),
            })),
        }),
        floating: vec![egui_dock_lite::FloatingLayout {
            group: egui_dock_lite::GroupLayout {
                panels: vec![pid("f1")],
                active: None,
            },
            pos: [f32::NAN, f32::INFINITY],
            size: [-5.0, f32::NAN],
        }],
        maximized: None,
    };
    let dock = DockState::from_layout(&layout, |id| {
        ["a1", "b1", "f1"]
            .into_iter()
            .find(|n| pid(n) == id)
            .map(panel)
    });
    assert_eq!(dock.panel_count(), 3, "неизвестный id пропущен");
    match dock.layout().root {
        Some(LayoutNode::Split { ratio, .. }) => assert_eq!(ratio, 0.5),
        other => panic!("{other:?}"),
    }
    let fl = &dock.layout().floating[0];
    assert!(fl.pos.iter().chain(&fl.size).all(|v| v.is_finite()));

    let cfg = DockConfig {
        docking_enabled: true,
        splitter_width: f32::NAN,
        min_group_size: Vec2::new(f32::NAN, f32::INFINITY),
        tear_off_distance: -1.0,
        drop_target_size: f32::NAN,
        edge_drop_fraction: f32::NAN,
        group_drop_fraction: -3.0,
        float_size: Vec2::splat(f32::NAN),
        ..DockConfig::default()
    };
    let mut h = Harness {
        rig: Rig::new([400.0, 300.0]).warmed_up(),
        dock,
        cfg,
        theme: DockTheme::default(),
        was_dragging: false,
        area_id: egui::Id::NULL,
    };
    h.settle(3);
    for g in h.dock.docked_groups() {
        let r = h.dock.group_rect(g).unwrap();
        assert!(r.min.is_finite() && r.max.is_finite(), "{r:?}");
    }
    let s = h.dock.splitter_rects()[0];
    h.drag(s.center(), Pos2::new(200.0, f32::MAX), 3);
    h.settle(2);
    // Крошечная область: минимумы не помещаются — без паники.
    h.rig.set_size([20.0, 10.0]);
    h.settle(2);
}

#[test]
fn per_panel_deny() {
    let mut dock = DockState::new([
        panel("a1").allow_docking(false),
        panel("a2").allow_float(false),
    ]);
    let a = dock.root_group().unwrap();
    let b = dock.split(a, DropZone::Right, 0.5, [panel("b1")]).unwrap();
    let mut h = Harness {
        rig: Rig::new([800.0, 600.0]).warmed_up(),
        dock,
        cfg: DockConfig::docking(),
        theme: DockTheme::default(),
        was_dragging: false,
        area_id: egui::Id::NULL,
    };
    h.settle(3);
    let members_before = members(&h);
    // a1 запретила докинг — перетаскивание не отрывает её от ленты.
    let evs = h.drag(first_tab(&h, a), compass(&h, b, DropZone::Center), 8);
    assert!(!h.was_dragging);
    assert!(
        !evs.iter().any(|e| matches!(e, DockEvent::Moved(_))),
        "{evs:?}"
    );
    assert_eq!(members(&h), members_before);

    // a2 можно переносить, но не выносить в окно: сброс мимо целей —
    // отмена.
    h.dock.set_active(pid("a2"));
    assert!(h.dock.panel(pid("a1")).is_some_and(|p| !p.can_dock()));
    let second = {
        let s = h.dock.strip_rect(a).unwrap();
        // Первый drag мог переставить a1 за a2 (перестановка внутри ленты
        // разрешена). Вторая вкладка — правее первой на ширину (≥ 72 px).
        let idx = h.dock.group_panels(a).iter().position(|&p| p == pid("a2"));
        Pos2::new(s.left() + 34.0 + 72.0 * idx.unwrap() as f32, s.top() + 12.0)
    };
    let rb = h.dock.group_rect(b).unwrap();
    let evs = h.drag(second, Pos2::new(rb.left() + 60.0, rb.bottom() - 40.0), 8);
    assert!(h.was_dragging, "a2 докинг разрешён");
    assert!(
        !evs.iter().any(|e| matches!(e, DockEvent::Floated(_))),
        "{evs:?}"
    );
    assert!(h.dock.floating_groups().is_empty());
    let evs = h.drag(second, compass(&h, b, DropZone::Center), 8);
    assert!(evs.contains(&DockEvent::Moved(pid("a2"))), "{evs:?}");
}

#[test]
fn close_and_defer_close() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::default());
    // Программное удаление: опустевшая группа схлопывается.
    assert!(h.dock.remove_panel(pid("b1")).is_some());
    assert_eq!(h.dock.docked_groups(), vec![a]);
    assert!(h.dock.group_rect(b).is_some(), "кэш прошлого кадра");
    h.settle(1);
    assert!(h.dock.group_rect(b).is_none());
    assert!(h.dock.splitter_rects().is_empty());

    // Панель с запретом закрытия не закрывается и из меню.
    h.dock.panel_mut(pid("a1")).unwrap().set_closable(false);
    assert!(!h.dock.panel(pid("a1")).unwrap().can_close());

    // defer_close: только запрос.
    h.cfg.defer_close = true;
    h.dock.set_active(pid("a2"));
    h.settle(1);
    let tab = h.dock.strip_rect(a).unwrap();
    h.frame(ev::right_click(
        Pos2::new(tab.left() + 34.0 + 72.0, tab.top() + 12.0),
        Modifiers::NONE,
    ));
    let out = {
        let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
        h.rig.frame(vec![], |ui| {
            dock_area(ui, "dock", dock, cfg, theme, |_, _, _| {});
        })
    };
    let item = out.find_text("Закрыть").expect("пункт «Закрыть»");
    let e = h.frame(ev::click(
        item.pos + item.galley.size() * 0.5,
        Modifiers::NONE,
    ));
    assert!(
        e.events().contains(&DockEvent::CloseRequested(pid("a2"))),
        "{e:?}"
    );
    assert!(h.dock.contains(pid("a2")));
    assert!(!e.layout_changed());
}

#[test]
fn maximize_toggles_on_double_click() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::default());
    h.rig.set_dt(0.05);
    let e = h.frame(ev::double_click(first_tab(&h, b), Modifiers::NONE));
    assert!(
        e.events().contains(&DockEvent::MaximizeToggled(Some(b))),
        "{e:?}"
    );
    // Пауза длиннее окна двойного клика — следующий будет новым.
    h.rig.set_dt(0.5);
    h.settle(2);
    h.rig.set_dt(0.05);
    assert_eq!(h.dock.maximized(), Some(b));
    assert_eq!(h.dock.group_rect(b), Some(h.dock.area_rect()));
    assert!(h.dock.group_rect(a).is_none(), "остальные скрыты");
    let e = h.frame(ev::double_click(first_tab(&h, b), Modifiers::NONE));
    assert!(
        e.events().contains(&DockEvent::MaximizeToggled(None)),
        "{e:?}"
    );
    h.settle(1);
    assert!(h.dock.group_rect(a).is_some());
}

#[test]
fn layout_is_stable_across_frames() {
    let (mut h, _a, _b) = Harness::two_columns(DockConfig::docking());
    let layout = h.dock.layout();
    let rects = |h: &Harness| {
        h.dock
            .docked_groups()
            .into_iter()
            .map(|g| h.dock.group_rect(g).unwrap())
            .collect::<Vec<_>>()
    };
    let first = rects(&h);
    for _ in 0..5 {
        let e = h.frame(vec![]);
        assert!(!e.layout_changed());
        assert!(e.events().is_empty());
        assert_eq!(rects(&h), first);
    }
    assert_eq!(h.dock.layout(), layout);
}

#[test]
fn apply_layout_rearranges_existing_panels() {
    let (mut h, _a, _b) = Harness::two_columns(DockConfig::default());
    let saved = h.dock.layout();
    assert!(
        h.dock
            .move_panel(pid("b1"), DockTarget::Root(DropZone::Top))
    );
    assert!(h.dock.float_panel(
        pid("a2"),
        Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::splat(150.0))
    ));
    assert_ne!(h.dock.layout(), saved);
    h.dock.apply_layout(&saved);
    assert_eq!(h.dock.layout(), saved);
    assert_eq!(h.dock.panel_count(), 3);
    h.settle(2);
}

#[test]
fn accesskit_roles() {
    use egui::accesskit::Role;
    let (mut h, _a, _b) = Harness::two_columns(DockConfig::default());
    h.rig.ctx().enable_accesskit();
    h.settle(1);
    let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
    let out = h.rig.frame(vec![], |ui| {
        dock_area(ui, "dock", dock, cfg, theme, |ui, v, _| {
            ui.label(v.title.as_str());
        });
    });
    let update = out.accesskit_update().expect("AccessKit");
    let roles: Vec<Role> = update.nodes.iter().map(|(_, n)| n.role()).collect();
    for r in [Role::Splitter, Role::TabList, Role::Tab, Role::TabPanel] {
        assert!(roles.contains(&r), "нет {r:?}: {roles:?}");
    }
    let panels = update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::TabPanel)
        .count();
    assert_eq!(panels, 2, "тело активной панели в каждой группе");
}

#[cfg(feature = "serde")]
#[test]
fn serde_round_trip() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::default());
    h.dock
        .split(b, DropZone::Bottom, 0.3, [panel("c1")])
        .unwrap();
    h.dock
        .add_floating(
            [panel("f1"), panel("f2")],
            Rect::from_min_size(Pos2::new(40.0, 50.0), Vec2::new(300.0, 200.0)),
        )
        .unwrap();
    h.dock.set_active(pid("a2"));
    h.dock.set_maximized(Some(a));
    let layout = h.dock.layout();
    let json = serde_json::to_string(&layout).unwrap();
    let back: DockLayout = serde_json::from_str(&json).unwrap();
    assert_eq!(back, layout);
    // Id панели — число (стабильно между запусками).
    assert!(json.contains(&pid("a1").0.to_string()));
    let restored = DockState::from_layout(&back, |id| {
        ["a1", "a2", "b1", "c1", "f1", "f2"]
            .into_iter()
            .find(|n| pid(n) == id)
            .map(panel)
    });
    assert_eq!(restored.layout(), layout);
    assert_eq!(restored.focused_panel(), None);
    assert_eq!(
        restored.active_panel(restored.group_of(pid("a1")).unwrap()),
        Some(pid("a2"))
    );
    // Старый/чужой снимок без полей читается.
    let empty: DockLayout = serde_json::from_str("{}").unwrap();
    assert_eq!(empty, DockLayout::default());
}

/// Состав групп дерева (без порядка внутри ленты) и число окон.
fn members(h: &Harness) -> (Vec<Vec<PanelId>>, usize) {
    let groups = h
        .dock
        .docked_groups()
        .into_iter()
        .map(|g| {
            let mut v = h.dock.group_panels(g);
            v.sort();
            v
        })
        .collect();
    (groups, h.dock.floating_groups().len())
}
