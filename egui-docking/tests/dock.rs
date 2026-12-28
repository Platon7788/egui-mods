//! Headless-тесты дока на `egui-test-rig`.

use egui::{Event, Modifiers, Pos2, Rect, Vec2};
use egui_docking::{
    DockConfig, DockError, DockEvent, DockEvents, DockLayout, DockPanel, DockState, DockTarget,
    DockTheme, DockViewer, DropZone, GroupId, LayoutNode, PanelCtx, PanelId, SplitAxis,
    TabMenuAction, dock_area, dock_area_with, targets,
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

/// Меню вкладки и разворот двойным кликом — opt-in, без докинга.
fn menu_cfg() -> DockConfig {
    DockConfig {
        context_menu: true,
        maximize_on_double_click: true,
        ..DockConfig::default()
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
    assert!(h.dock.floating_groups().next().is_none());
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
    h.dock.set_active(pid("b1")).unwrap();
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
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        d.apply_layout(&saved).unwrap()
    }));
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
    h.dock.set_active(pid("old")).unwrap();
    h.settle(3);
    let from = first_tab(&h, a);
    let to = h.dock.group_rect(old).unwrap().center();
    establish_drag(&mut h, from, to);
    h.frame(ev::release(to, Modifiers::NONE));
    assert_eq!(h.dock.group_of(pid("a1")), Some(old));
}

#[test]
fn modern_invalid_layout_is_rejected_before_factory_or_owner_transfer() {
    use egui_docking::{GroupLayout, LayoutError, LayoutLimits};
    let mut root = LayoutNode::Group(GroupLayout::default());
    for _ in 0..128 {
        root = LayoutNode::Split {
            axis: SplitAxis::Horizontal,
            ratio: 0.5,
            a: Box::new(root),
            b: Box::new(LayoutNode::Group(GroupLayout::default())),
        };
    }
    let layout = DockLayout::new(Some(root), Vec::new());
    assert_eq!(
        layout.validate(LayoutLimits::default()),
        Err(LayoutError::DepthLimit)
    );
    let mut calls = 0;
    let result = DockState::<View>::from_layout(&layout, |_| {
        calls += 1;
        None
    });
    assert!(matches!(&result, Err(e) if e.error() == LayoutError::DepthLimit));
    assert_eq!(calls, 0);
    let mut state = DockState::new([panel("keep")]);
    let original = state.layout();
    assert_eq!(state.apply_layout(&layout), Err(LayoutError::DepthLimit));
    assert_eq!(state.layout(), original);
    assert!(state.contains(pid("keep")));
    assert_eq!(
        original.validate(LayoutLimits::default().max_panels(0)),
        Err(LayoutError::PanelLimit)
    );
    assert_eq!(
        original.validate(LayoutLimits::default().max_nodes(0)),
        Err(LayoutError::NodeLimit)
    );
}

#[test]
fn modern_split_returns_rejected_owners_and_bounds_runtime_depth() {
    let mut dock = DockState::new([panel("keep")]);
    let gid = dock.root_group().unwrap();
    let rejected = dock
        .split(gid, DropZone::Center, 0.5, [panel("return")])
        .unwrap_err();
    assert_eq!(rejected.error(), DockError::InvalidTarget);
    assert_eq!(rejected.panels().len(), 1);
    assert_eq!(rejected.panels()[0].id(), pid("return"));
    assert_eq!(dock.panel_count(), 1);
    let mut count = 0;
    for i in 0..200 {
        match dock.split(gid, DropZone::Right, 0.5, [panel(&format!("added-{i}"))]) {
            Ok(_) => count += 1,
            Err(rejected) => {
                assert_eq!(rejected.error(), DockError::SplitBudget);
                let panels = rejected.into_panels();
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
            .validate(egui_docking::LayoutLimits::default())
            .is_ok()
    );
}

#[test]
fn modern_permission_change_cancels_active_drag() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let from = first_tab(&h, a);
    let to = compass(&h, b, DropZone::Center);
    establish_drag(&mut h, from, to);
    h.dock.panel_mut(pid("a1")).unwrap().set_allow_dock(false);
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
    assert!(h.dock.floating_groups().next().is_none());
    // Меню и программное API остаются у приложения: раскладка из кода
    // меняется и без флага.
    assert!(
        h.dock
            .move_panel(pid("a1"), DockTarget::Group(b, DropZone::Center))
            .is_ok()
    );
    assert_eq!(h.dock.group_of(pid("a1")), Some(b));
}

#[test]
fn drag_tab_between_groups() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let evs = h.drag(first_tab(&h, a), compass(&h, b, DropZone::Center), 8);
    assert!(h.was_dragging);
    assert!(evs.contains(&DockEvent::Moved(pid("a1"))), "{evs:?}");
    assert_eq!(
        h.dock.group_panels(b).collect::<Vec<_>>(),
        vec![pid("b1"), pid("a1")]
    );
    assert_eq!(h.dock.active_panel(b), Some(pid("a1")));
    assert_eq!(h.dock.group_panels(a).collect::<Vec<_>>(), vec![pid("a2")]);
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
    let groups = h.dock.docked_groups().collect::<Vec<_>>();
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
    let floats = h.dock.floating_groups().collect::<Vec<_>>();
    assert_eq!(floats.len(), 1);
    let f = floats[0];
    assert!(h.dock.is_floating(f));
    assert_eq!(h.dock.group_panels(f).collect::<Vec<_>>(), vec![pid("a1")]);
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
    assert!(h.dock.floating_groups().next().is_none());
    assert!(egui_window::WindowPanel::state(h.rig.ctx(), wid).is_none());
    assert_eq!(h.dock.group_of(pid("a1")), Some(a));

    // Меню «открепить» → окно, «вернуть в док» → домой.
    assert!(
        h.dock
            .float_panel(
                pid("b1"),
                Rect::from_min_size(Pos2::new(50.0, 50.0), Vec2::splat(200.0))
            )
            .is_ok()
    );
    assert_eq!(h.dock.docked_groups().collect::<Vec<_>>(), vec![a]);
    assert!(h.dock.dock_panel_back(pid("b1")).is_ok());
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
    assert_eq!(h.dock.group_panels(f).collect::<Vec<_>>(), vec![pid("f2")]);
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
    let mut window = egui_docking::FloatingLayout::new(
        Rect::NOTHING,
        egui_docking::GroupLayout::new([pid("f1")]),
    );
    window.pos = [f32::NAN, f32::INFINITY];
    window.size = [-5.0, f32::NAN];
    let layout = DockLayout::new(
        Some(LayoutNode::split(
            SplitAxis::Vertical,
            f32::NAN,
            egui_docking::GroupLayout::new([pid("a1")]),
            egui_docking::GroupLayout::new([pid("b1"), pid("gone")]).with_active(pid("b1")),
        )),
        vec![window],
    );
    let dock = DockState::from_layout(&layout, |id| {
        ["a1", "b1", "f1"]
            .into_iter()
            .find(|n| pid(n) == id)
            .map(panel)
    })
    .expect("раскладка в пределах бюджета");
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
    for g in h.dock.docked_groups().collect::<Vec<_>>() {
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
        panel("a1").allow_dock(false),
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
    h.dock.set_active(pid("a2")).unwrap();
    assert!(h.dock.panel(pid("a1")).is_some_and(|p| !p.can_dock()));
    let second = {
        let s = h.dock.strip_rect(a).unwrap();
        // Первый drag мог переставить a1 за a2 (перестановка внутри ленты
        // разрешена). Вторая вкладка — правее первой на ширину (≥ 72 px).
        let idx = h.dock.group_panels(a).position(|p| p == pid("a2"));
        Pos2::new(s.left() + 34.0 + 72.0 * idx.unwrap() as f32, s.top() + 12.0)
    };
    let rb = h.dock.group_rect(b).unwrap();
    let evs = h.drag(second, Pos2::new(rb.left() + 60.0, rb.bottom() - 40.0), 8);
    assert!(h.was_dragging, "a2 докинг разрешён");
    assert!(
        !evs.iter().any(|e| matches!(e, DockEvent::Floated(_))),
        "{evs:?}"
    );
    assert!(h.dock.floating_groups().next().is_none());
    let evs = h.drag(second, compass(&h, b, DropZone::Center), 8);
    assert!(evs.contains(&DockEvent::Moved(pid("a2"))), "{evs:?}");
}

#[test]
fn close_and_defer_close() {
    let (mut h, a, b) = Harness::two_columns(menu_cfg());
    // Программное удаление: опустевшая группа схлопывается.
    assert!(h.dock.remove_panel(pid("b1")).is_some());
    assert_eq!(h.dock.docked_groups().collect::<Vec<_>>(), vec![a]);
    assert!(h.dock.group_rect(b).is_some(), "кэш прошлого кадра");
    h.settle(1);
    assert!(h.dock.group_rect(b).is_none());
    assert!(h.dock.splitter_rects().is_empty());

    // Панель с запретом закрытия не закрывается и из меню.
    h.dock.panel_mut(pid("a1")).unwrap().set_allow_close(false);
    assert!(!h.dock.panel(pid("a1")).unwrap().can_close());

    // defer_close: только запрос.
    h.cfg.defer_close = true;
    h.dock.set_active(pid("a2")).unwrap();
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
    let (mut h, a, b) = Harness::two_columns(menu_cfg());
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
fn double_click_and_menu_are_off_by_default() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::default());
    h.rig.set_dt(0.05);
    let e = h.frame(ev::double_click(first_tab(&h, b), Modifiers::NONE));
    // Только фокус: клик пришёлся в другую группу.
    assert_eq!(e.events(), [DockEvent::FocusChanged(Some(pid("b1")))]);
    assert!(!e.layout_changed());
    assert_eq!(h.dock.maximized(), None);
    // Правый клик не открывает меню: в кадре нет его пунктов.
    h.rig.set_dt(0.5);
    h.settle(2);
    let tab = first_tab(&h, a);
    h.frame(ev::right_click(tab, Modifiers::NONE));
    let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
    let out = h.rig.frame(vec![], |ui| {
        dock_area(ui, "dock", dock, cfg, theme, |ui, v, _| {
            ui.label(v.title.as_str());
        });
    });
    assert!(
        !out.texts().iter().any(|t| t == &cfg.labels.maximize),
        "меню не открыто: {:?}",
        out.texts()
    );
}

#[test]
fn layout_is_stable_across_frames() {
    let (mut h, _a, _b) = Harness::two_columns(DockConfig::docking());
    let layout = h.dock.layout();
    let rects = |h: &Harness| {
        h.dock
            .docked_groups()
            .collect::<Vec<_>>()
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
            .is_ok()
    );
    assert!(
        h.dock
            .float_panel(
                pid("a2"),
                Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::splat(150.0))
            )
            .is_ok()
    );
    assert_ne!(h.dock.layout(), saved);
    h.dock.apply_layout(&saved).unwrap();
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
    h.dock.set_active(pid("a2")).unwrap();
    h.dock.set_maximized(Some(a)).unwrap();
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
    })
    .unwrap();
    assert_eq!(restored.layout(), layout);
    assert_eq!(restored.focused_panel(), None);
    assert_eq!(
        restored.active_panel(restored.group_of(pid("a1")).unwrap()),
        Some(pid("a2"))
    );
    // `version` обязателен; остальные поля при отсутствии берутся по умолчанию.
    assert!(
        serde_json::from_str::<DockLayout>("{}").is_err(),
        "version обязателен"
    );
    let empty: DockLayout = serde_json::from_str(r#"{"version":2}"#).unwrap();
    assert_eq!(empty.version, 2);
    assert!(empty.root.is_none() && empty.floating.is_empty() && empty.maximized.is_none());
}

/// Состав групп дерева (без порядка внутри ленты) и число окон.
fn members(h: &Harness) -> (Vec<Vec<PanelId>>, usize) {
    let groups = h
        .dock
        .docked_groups()
        .collect::<Vec<_>>()
        .into_iter()
        .map(|g| {
            let mut v = h.dock.group_panels(g).collect::<Vec<_>>();
            v.sort();
            v
        })
        .collect();
    (groups, h.dock.floating_groups().len())
}

// ─── Клавиатура: владелец — группа с клавиатурным фокусом ленты ─────────

const CTRL: Modifiers = Modifiers {
    alt: false,
    ctrl: true,
    shift: false,
    mac_cmd: false,
    command: true,
};

/// A = [a1, a2] (активна a1), B = [b1, b2] (активна b1); фокус дока — на A.
fn keyboard_harness(cfg: DockConfig) -> (Harness, GroupId, GroupId) {
    let (mut h, a, b) = Harness::two_columns(cfg);
    h.rig = Rig::new([800.0, 600.0])
        .sync_modifiers(egui_test_rig::ModifierSync::FromKeys)
        .warmed_up();
    h.dock.add_to_group(b, panel("b2")).unwrap();
    h.dock.set_active(pid("b1")).unwrap();
    h.dock.set_active(pid("a1")).unwrap();
    h.settle(3);
    assert_eq!(h.dock.focused_group(), Some(a));
    (h, a, b)
}

/// Переводит клавиатурный фокус Tab-ом, пока фокус дока не придёт в `target`.
fn tab_into(h: &mut Harness, target: GroupId) {
    for _ in 0..12 {
        h.frame(ev::key(egui::Key::Tab, Modifiers::NONE));
        h.settle(1);
        if h.dock.focused_group() == Some(target) {
            return;
        }
    }
    panic!("Tab не довёл клавиатурный фокус до {target:?}");
}

#[test]
fn keyboard_focus_in_second_strip_handles_arrows_there() {
    let (mut h, a, b) = keyboard_harness(DockConfig::default());
    tab_into(&mut h, b);
    let e = h.frame(ev::key(egui::Key::ArrowRight, Modifiers::NONE));
    assert_eq!(h.dock.active_panel(b), Some(pid("b2")));
    assert_eq!(h.dock.active_panel(a), Some(pid("a1")), "A не тронута");
    assert_eq!(e.activated(), Some(pid("b2")));
    h.frame(ev::key(egui::Key::Home, Modifiers::NONE));
    assert_eq!(h.dock.active_panel(b), Some(pid("b1")));
    h.frame(ev::key(egui::Key::End, Modifiers::NONE));
    assert_eq!(h.dock.active_panel(b), Some(pid("b2")));
    assert_eq!(h.dock.active_panel(a), Some(pid("a1")));
}

#[test]
fn keyboard_focus_in_second_strip_ctrl_w_closes_only_there() {
    // Глобальные сочетания выключены: Ctrl+W работает по фокусу ленты.
    let (mut h, a, b) = keyboard_harness(DockConfig::default());
    tab_into(&mut h, b);
    let e = h.frame(ev::key(egui::Key::W, CTRL));
    assert_eq!(e.closed().collect::<Vec<_>>(), vec![pid("b1")]);
    assert!(h.dock.contains(pid("a1")) && h.dock.contains(pid("a2")));
    assert_eq!(h.dock.group_panels(a).count(), 2);
    assert_eq!(h.dock.group_panels(b).collect::<Vec<_>>(), vec![pid("b2")]);
}

#[test]
fn global_shortcuts_go_to_the_keyboard_focused_strip_not_the_root_fallback() {
    let mut cfg = DockConfig::default();
    cfg.tabs.keyboard_shortcuts = true;
    let (mut h, _, b) = keyboard_harness(cfg);
    tab_into(&mut h, b);
    let e = h.frame(ev::key(egui::Key::W, CTRL));
    assert_eq!(e.closed().collect::<Vec<_>>(), vec![pid("b1")], "ровно раз");
    assert!(h.dock.contains(pid("a1")) && h.dock.contains(pid("a2")));
    assert!(h.dock.contains(pid("b2")));
}

#[test]
fn keyboard_focus_in_floating_strip_handles_keys_there() {
    let mut cfg = DockConfig::docking();
    cfg.tabs.keyboard_shortcuts = true;
    let (mut h, a, _) = keyboard_harness(cfg);
    let f = h
        .dock
        .add_floating(
            [panel("f1"), panel("f2")],
            Rect::from_min_size(Pos2::new(300.0, 300.0), Vec2::new(300.0, 200.0)),
        )
        .unwrap();
    h.dock.set_active(pid("a1")).unwrap();
    h.settle(4);
    tab_into(&mut h, f);
    assert_eq!(h.dock.focused_group(), Some(f));
    h.frame(ev::key(egui::Key::ArrowRight, Modifiers::NONE));
    assert_eq!(h.dock.active_panel(f), Some(pid("f2")));
    assert_eq!(h.dock.active_panel(a), Some(pid("a1")));
    let e = h.frame(ev::key(egui::Key::W, CTRL));
    assert_eq!(e.closed().collect::<Vec<_>>(), vec![pid("f2")]);
    assert_eq!(h.dock.group_panels(a).count(), 2);
}

#[test]
fn text_edit_focus_is_not_stolen_by_dock_shortcuts() {
    let mut cfg = DockConfig::default();
    cfg.tabs.keyboard_shortcuts = true;
    let (mut h, _, _) = keyboard_harness(cfg);
    let id = egui::Id::unique("edit");
    let mut text = String::new();
    // Один кадр с TextEdit в теле панели и фокусом на нём.
    let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
    h.rig.ctx().memory_mut(|m| m.request_focus(id));
    for events in [vec![], ev::key(egui::Key::W, CTRL)] {
        h.rig.frame(events, |ui| {
            dock_area(ui, "dock", dock, cfg, theme, |ui, v, _| {
                if v.title == "a1" {
                    ui.add(egui::TextEdit::singleline(&mut text).id(id));
                }
            });
        });
    }
    assert!(h.dock.contains(pid("a1")) && h.dock.contains(pid("b1")));
    assert!(
        h.rig.ctx().memory(|m| m.has_focus(id)),
        "TextEdit сохранил фокус, док его не забрал"
    );
    assert!(h.rig.ctx().text_edit_focused());
}

#[test]
fn click_elsewhere_in_same_frame_still_wins_over_stale_strip_focus() {
    let mut cfg = DockConfig::default();
    cfg.tabs.keyboard_shortcuts = true;
    let (mut h, a, b) = keyboard_harness(cfg);
    tab_into(&mut h, b);
    let mut events = ev::click(first_tab(&h, a), Modifiers::NONE);
    events.extend(ev::key(egui::Key::W, CTRL));
    let e = h.frame(events);
    assert_eq!(e.closed().count(), 1, "ровно одно закрытие");
    assert!(h.dock.contains(pid("b1")) && h.dock.contains(pid("b2")));
    assert_eq!(h.dock.group_panels(a).count(), 1);
}

// ─── Цели сброса и обрезка (clip rect) ──────────────────────────────────

/// Кадр дока внутри дочернего `Ui`, видимого только в `clip`
/// (имитация `ScrollArea`: область шире видимой части).
fn clipped_frame(h: &mut Harness, events: Vec<Event>, clip: Rect) -> DockEvents {
    let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
    let mut out = DockEvents::default();
    h.rig.frame(events, |ui| {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()));
        child.set_clip_rect(clip);
        out = dock_area(&mut child, "dock", dock, cfg, theme, |ui, v, _| {
            ui.label(v.title.as_str());
        });
    });
    out
}

fn clipped_drag(h: &mut Harness, from: Pos2, to: Pos2, clip: Rect) {
    // Id в дочернем Ui новые: виджеты узнаются по прямоугольникам прошлого кадра.
    for _ in 0..3 {
        clipped_frame(h, vec![], clip);
    }
    clipped_frame(h, ev::press(from, Modifiers::NONE), clip);
    for i in 1..=8 {
        let p = from + (to - from) * (i as f32 / 8.0);
        clipped_frame(h, vec![Event::PointerMoved(p)], clip);
    }
    clipped_frame(h, vec![Event::PointerMoved(to)], clip);
    clipped_frame(h, ev::release(to, Modifiers::NONE), clip);
    clipped_frame(h, vec![], clip);
}

#[test]
fn drop_targets_outside_clip_rect_are_ignored() {
    let clip = Rect::from_min_max(Pos2::ZERO, Pos2::new(400.0, 600.0));
    // Компас невидимой группы B.
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let to = compass(&h, b, DropZone::Center);
    assert!(!clip.contains(to));
    let from = first_tab(&h, a);
    clipped_drag(&mut h, from, to, clip);
    assert_ne!(h.dock.group_of(pid("a1")), Some(b), "компас вне clip");
    assert_eq!(h.dock.docked_groups().count(), 2);

    // Кнопка правого края всей области (она вне видимой части).
    let (mut h, a, _) = Harness::two_columns(DockConfig::docking());
    let right = targets::edge_buttons(h.dock.area_rect(), h.cfg.drop_target_size)
        .into_iter()
        .find(|(z, _)| *z == DropZone::Right)
        .unwrap()
        .1
        .center();
    assert!(!clip.contains(right));
    let from = first_tab(&h, a);
    clipped_drag(&mut h, from, right, clip);
    assert_eq!(h.dock.docked_groups().count(), 2, "корневого сплита нет");
}

#[test]
fn drop_targets_follow_the_visible_part_of_the_area() {
    // Видимая часть — левая половина: кнопка «справа» теперь у её края.
    let clip = Rect::from_min_max(Pos2::ZERO, Pos2::new(400.0, 600.0));
    let (mut h, a, _) = Harness::two_columns(DockConfig::docking());
    let visible_right = targets::edge_buttons(clip, h.cfg.drop_target_size)
        .into_iter()
        .find(|(z, _)| *z == DropZone::Right)
        .unwrap()
        .1
        .center();
    let from = first_tab(&h, a);
    clipped_drag(&mut h, from, visible_right, clip);
    assert_eq!(h.dock.docked_groups().count(), 3, "видимая кнопка работает");
}

// ─── Перетаскивание из плавающего окна поверх него самого ───────────────

/// Окно F = [w1, w2] поверх центра компаса группы A.
fn window_over_group_a() -> (Harness, GroupId, GroupId, Pos2) {
    let (mut h, a, _) = Harness::two_columns(DockConfig::docking());
    let target = compass(&h, a, DropZone::Center);
    let f = h
        .dock
        .add_floating(
            [panel("w1"), panel("w2")],
            Rect::from_center_size(target, Vec2::new(300.0, 300.0)),
        )
        .unwrap();
    h.settle(5);
    (h, a, f, target)
}

#[test]
fn single_tab_dragged_over_its_own_window_has_no_dock_target() {
    let (mut h, a, f, target) = window_over_group_a();
    let from = first_tab(&h, f);
    let body = h.dock.group_rect(f).unwrap();
    assert!(body.contains(target), "цель под телом своего окна");
    h.drag(from, target, 8);
    assert!(h.was_dragging, "вкладку оторвали");
    assert_eq!(h.dock.group_of(pid("w1")), Some(f), "осталась в окне");
    assert_eq!(
        h.dock.group_panels(a).collect::<Vec<_>>(),
        vec![pid("a1"), pid("a2")]
    );
    assert!(!h.dock.group_panels(a).any(|p| p == pid("w1")));
}

#[test]
fn whole_window_dragged_over_a_group_still_docks_there() {
    let (mut h, a, f, _) = window_over_group_a();
    let body = h.dock.group_rect(f).unwrap();
    let title = Pos2::new(body.left() + 30.0, body.top() - 12.0);
    // Окно едет за курсором и оказывается над центром компаса A.
    let evs = h.drag(title, compass(&h, a, DropZone::Center), 10);
    assert!(
        evs.contains(&DockEvent::Docked(pid("w1"))),
        "целое окно: прежнее поведение, {evs:?}"
    );
    assert_eq!(h.dock.group_of(pid("w1")), Some(a));
}

// ─── Двойной клик по разделителю ────────────────────────────────────────

#[test]
fn splitter_double_click_resets_ratio_to_half_once() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::default());
    let s = h.dock.splitter_rects()[0];
    h.drag(s.center(), Pos2::new(250.0, s.center().y), 6);
    let (ra, rb) = (h.dock.group_rect(a).unwrap(), h.dock.group_rect(b).unwrap());
    assert!(
        ra.width() < rb.width() - 100.0,
        "доля сдвинута: {ra:?} {rb:?}"
    );
    h.rig.set_dt(0.05);
    let s = h.dock.splitter_rects()[0];
    let e = h.frame(ev::double_click(s.center(), Modifiers::NONE));
    let (ra, rb) = (h.dock.group_rect(a).unwrap(), h.dock.group_rect(b).unwrap());
    h.settle(2);
    let (ra2, rb2) = (h.dock.group_rect(a).unwrap(), h.dock.group_rect(b).unwrap());
    assert!(
        (ra2.width() - rb2.width()).abs() <= 1.5,
        "по 50 %: {ra:?} {rb:?} -> {ra2:?} {rb2:?}"
    );
    assert!(e.layout_changed(), "двойной клик меняет раскладку");
    assert!(!h.frame(vec![]).layout_changed(), "ровно один раз");
    match h.dock.layout().root {
        Some(LayoutNode::Split { ratio, .. }) => assert!((ratio - 0.5).abs() < 0.01, "{ratio}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn splitter_double_click_is_ignored_when_resize_is_off() {
    let cfg = DockConfig {
        resizable_splits: false,
        ..DockConfig::default()
    };
    let (mut h, _, _) = Harness::two_columns(cfg);
    h.dock
        .apply_layout(&{
            let mut l = h.dock.layout();
            if let Some(LayoutNode::Split { ratio, .. }) = l.root.as_mut() {
                *ratio = 0.3;
            }
            l
        })
        .unwrap();
    h.settle(3);
    let a = h.dock.docked_groups().next().unwrap();
    let before = h.dock.group_rect(a).unwrap();
    let s = h.dock.splitter_rects()[0];
    let e = h.frame(ev::double_click(s.center(), Modifiers::NONE));
    h.settle(2);
    assert_eq!(h.dock.group_rect(a).unwrap(), before);
    assert!(!e.layout_changed());
}

// ─── Восстановление раскладки: бюджет и целостность id ──────────────────

fn three_panel_layout() -> DockLayout {
    let (h, _, _) = Harness::two_columns(DockConfig::default());
    h.dock.layout()
}

#[test]
fn custom_limits_apply_to_from_and_apply() {
    use egui_docking::{LayoutError, LayoutLimits};
    let layout = three_panel_layout();
    let tight = LayoutLimits::new(128, 4096, 2);
    let mut calls = 0;
    let r = DockState::<View>::from_layout_with(&layout, tight, |id| {
        calls += 1;
        Some(DockPanel::new(
            id,
            View {
                title: String::new(),
            },
        ))
    });
    assert!(matches!(r, Err(e) if e.error() == LayoutError::PanelLimit));
    assert_eq!(calls, 0, "бюджет проверен до фабрики");
    assert!(
        DockState::<View>::from_layout_with(&layout, LayoutLimits::default(), |id| {
            Some(DockPanel::new(
                id,
                View {
                    title: String::new(),
                },
            ))
        })
        .is_ok()
    );

    let mut state = DockState::new([panel("keep")]);
    let before = state.layout();
    assert_eq!(
        state.apply_layout_with(&layout, tight),
        Err(LayoutError::PanelLimit)
    );
    assert_eq!(state.layout(), before);
    assert!(state.contains(pid("keep")));
    assert_eq!(
        state.apply_layout_with(&layout, LayoutLimits::default().max_nodes(1)),
        Err(LayoutError::NodeLimit)
    );
}

#[test]
fn factory_with_foreign_or_duplicate_id_never_makes_duplicate_panel_ids() {
    use egui_docking::LayoutError;
    let layout = three_panel_layout();
    // Фабрика всегда отдаёт одну и ту же панель «x».
    let e = DockState::from_layout(&layout, |_| Some(panel("x"))).unwrap_err();
    match e.error() {
        LayoutError::FactoryIdMismatch {
            requested,
            returned,
        } => {
            assert_eq!(returned, pid("x"));
            assert_ne!(requested, returned);
        }
        other => panic!("{other:?}"),
    }
    assert!(e.to_string().contains("factory returned panel"));
    let _: &dyn std::error::Error = &e;
    assert_eq!(e.into_panels().len(), 1, "вызовы прекращены на первой");

    // Честные панели рядом с одной «чужой»: отказ целиком, все панели
    // (включая честные) возвращены, дубликатов id нет.
    let e = DockState::from_layout(&layout, |id| {
        if id == pid("b1") {
            Some(panel("other"))
        } else {
            ["a1", "a2"].into_iter().find(|n| pid(n) == id).map(panel)
        }
    })
    .unwrap_err();
    let mut ids: Vec<_> = e.panels().iter().map(DockPanel::id).collect();
    assert_eq!(ids.len(), 3);
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 3);
    assert!(ids.contains(&pid("other")));
}

#[test]
fn rejected_restore_leaves_state_untouched_and_calls_no_factory() {
    use egui_docking::LayoutLimits;
    let layout = three_panel_layout();
    let tight = LayoutLimits::default().max_panels(0);
    assert!(layout.validate(tight).is_err());
    // `apply_layout` при слишком большой раскладке не меняет состояние.
    let mut deep = layout.clone();
    for _ in 0..200 {
        deep.root = Some(LayoutNode::Split {
            axis: SplitAxis::Vertical,
            ratio: 0.5,
            a: Box::new(deep.root.take().unwrap()),
            b: Box::new(LayoutNode::Group(egui_docking::GroupLayout::default())),
        });
    }
    let mut state = DockState::new([panel("keep")]);
    let before = state.layout();
    assert_eq!(
        state.apply_layout(&deep),
        Err(egui_docking::LayoutError::DepthLimit)
    );
    assert_eq!(state.layout(), before);
    // `from_layout` — ошибка, фабрика не вызывалась.
    let mut calls = 0;
    let r = DockState::<View>::from_layout(&deep, |_| {
        calls += 1;
        None
    });
    assert!(matches!(&r, Err(e) if e.error() == egui_docking::LayoutError::DepthLimit));
    assert_eq!(calls, 0);
}

// ─── DockViewer: свои пункты контекстного меню вкладки ──────────────────

#[derive(Default)]
struct Rec {
    add_item: bool,
    request: Option<TabMenuAction>,
    clicked: Vec<PanelId>,
    menu_calls: usize,
    /// Число фигур последнего кадра `viewer_frame`.
    shapes: usize,
}

impl DockViewer<View> for Rec {
    fn ui(&mut self, ui: &mut egui::Ui, panel: &mut View, _ctx: &PanelCtx) {
        ui.label(panel.title.as_str());
    }

    fn context_menu(
        &mut self,
        ui: &mut egui::Ui,
        panel: &mut View,
        ctx: &PanelCtx,
    ) -> Option<TabMenuAction> {
        self.menu_calls += 1;
        if self.add_item && ui.button("Дублировать").clicked() {
            self.clicked.push(ctx.panel);
            panel.title.push('*');
            ui.close();
        }
        self.request
    }
}

fn viewer_frame(h: &mut Harness, v: &mut Rec, events: Vec<Event>) -> (DockEvents, Vec<String>) {
    let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
    let mut ev = DockEvents::default();
    let out = h.rig.frame(events, |ui| {
        ev = dock_area_with(ui, "dock", dock, cfg, theme, v);
    });
    v.shapes = out.flat().len();
    (ev, out.texts())
}

/// Открывает меню правым кликом по первой вкладке `g` и возвращает тексты.
fn open_menu(h: &mut Harness, v: &mut Rec, g: GroupId) -> Vec<String> {
    let tab = first_tab(h, g);
    viewer_frame(h, v, ev::right_click(tab, Modifiers::NONE));
    viewer_frame(h, v, vec![]).1
}

fn click_text(h: &mut Harness, v: &mut Rec, text: &str) -> DockEvents {
    let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
    let out = h.rig.frame(vec![], |ui| {
        dock_area_with(ui, "dock", dock, cfg, theme, v);
    });
    let item = out
        .find_text(text)
        .unwrap_or_else(|| panic!("нет «{text}»"));
    viewer_frame(
        h,
        v,
        ev::click(item.pos + item.galley.size() * 0.5, Modifiers::NONE),
    )
    .0
}

#[test]
fn viewer_custom_menu_item_is_shown_and_called_with_the_right_panel() {
    let (mut h, a, _) = Harness::two_columns(menu_cfg());
    let mut v = Rec {
        add_item: true,
        ..Rec::default()
    };
    let texts = open_menu(&mut h, &mut v, a);
    let i_custom = texts
        .iter()
        .position(|t| t == "Дублировать")
        .expect("пункт");
    let i_max = texts
        .iter()
        .position(|t| t == &h.cfg.labels.maximize)
        .expect("встроенный пункт остался");
    assert!(
        i_custom < i_max,
        "свои пункты — перед встроенными: {texts:?}"
    );
    click_text(&mut h, &mut v, "Дублировать");
    assert_eq!(v.clicked, vec![pid("a1")], "панель той вкладки, где меню");
    assert_eq!(
        h.dock.panel(pid("a1")).unwrap().value.title,
        "a1*",
        "панель доступна мутабельно"
    );
    // Меню закрыто (ui.close()): пункта больше нет, панель не тронута.
    let (_, texts) = viewer_frame(&mut h, &mut v, vec![]);
    assert!(!texts.iter().any(|t| t == "Дублировать"));
    assert!(h.dock.contains(pid("a1")));
}

#[test]
fn viewer_without_items_leaves_the_menu_unchanged() {
    let (mut h, a, _) = Harness::two_columns(menu_cfg());
    // Эталон: замыкание `dock_area`.
    let tab = first_tab(&h, a);
    h.frame(ev::right_click(tab, Modifiers::NONE));
    let (base, base_shapes) = {
        let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
        let out = h.rig.frame(vec![], |ui| {
            dock_area(ui, "dock", dock, cfg, theme, |ui, v, _| {
                ui.label(v.title.as_str());
            });
        });
        (out.texts(), out.flat().len())
    };
    // Тот же сценарий в свежем стенде (клик мимо поменял бы полосу фокуса).
    let (mut h, a, _) = Harness::two_columns(menu_cfg());
    let mut v = Rec::default();
    let with_viewer = open_menu(&mut h, &mut v, a);
    assert_eq!(with_viewer, base, "тексты меню без своих пунктов те же");
    assert_eq!(v.shapes, base_shapes, "и разделителя нет");
    assert!(v.menu_calls > 0, "вьюер спрошен, пока меню открыто");
}

#[test]
fn viewer_menu_is_not_asked_while_the_menu_is_closed() {
    let (mut h, _, _) = Harness::two_columns(DockConfig::default());
    let mut v = Rec {
        add_item: true,
        ..Rec::default()
    };
    for _ in 0..3 {
        viewer_frame(&mut h, &mut v, vec![]);
    }
    assert_eq!(v.menu_calls, 0);
}

#[test]
fn viewer_can_request_builtin_close() {
    let (mut h, a, _) = Harness::two_columns(DockConfig::docking());
    let mut v = Rec::default();
    open_menu(&mut h, &mut v, a);
    // Запрос вьюера исполняется сам, как встроенный пункт.
    v.request = Some(TabMenuAction::Close);
    let e = viewer_frame(&mut h, &mut v, vec![]).0;
    assert!(e.closed().any(|p| p == pid("a1")), "{e:?}");
    assert!(!h.dock.contains(pid("a1")));
    // Запрещённое действие игнорируется (allow_close(false)).
    h.dock.panel_mut(pid("a2")).unwrap().set_allow_close(false);
    v.request = None;
    open_menu(&mut h, &mut v, a);
    v.request = Some(TabMenuAction::Close);
    let e = viewer_frame(&mut h, &mut v, vec![]).0;
    assert_eq!(e.closed().count(), 0);
    assert!(h.dock.contains(pid("a2")));
}

#[test]
fn menu_disabled_by_config_never_asks_the_viewer() {
    let cfg = DockConfig {
        context_menu: false,
        ..DockConfig::default()
    };
    let (mut h, a, _) = Harness::two_columns(cfg);
    let mut v = Rec {
        add_item: true,
        ..Rec::default()
    };
    let texts = open_menu(&mut h, &mut v, a);
    assert!(!texts.iter().any(|t| t == "Дублировать"));
    assert_eq!(v.menu_calls, 0);
}

// ─── Мелкие внутренние контракты (стоимость кадра) ──────────────────────

#[test]
fn panels_iterates_tree_then_windows_and_count_matches() {
    let (mut h, _, _) = Harness::two_columns(DockConfig::default());
    h.dock
        .add_floating(
            [panel("f1"), panel("f2")],
            Rect::from_min_size(Pos2::new(40.0, 40.0), Vec2::new(300.0, 200.0)),
        )
        .unwrap();
    let ids: Vec<_> = h.dock.panels().map(DockPanel::id).collect();
    assert_eq!(
        ids,
        vec![pid("a1"), pid("a2"), pid("b1"), pid("f1"), pid("f2")]
    );
    assert_eq!(h.dock.panel_count(), 5);
    assert_eq!(DockState::<View>::default().panels().count(), 0);
    assert_eq!(DockState::<View>::default().panel_count(), 0);
}

#[test]
fn floating_window_title_follows_the_active_tab() {
    let (mut h, _, _) = Harness::two_columns(DockConfig::default());
    let f = h
        .dock
        .add_floating(
            [panel("f1"), panel("f2")],
            Rect::from_min_size(Pos2::new(40.0, 40.0), Vec2::new(300.0, 200.0)),
        )
        .unwrap();
    h.settle(5);
    let count = |h: &mut Harness, name: &str| {
        let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
        h.rig
            .frame(vec![], |ui| {
                dock_area(ui, "dock", dock, cfg, theme, |_, _, _| {});
            })
            .texts()
            .iter()
            .filter(|t| t.as_str() == name)
            .count()
    };
    let before = count(&mut h, "f2");
    h.dock.set_active(pid("f2")).unwrap();
    h.settle(2);
    assert_eq!(h.dock.active_panel(f), Some(pid("f2")));
    assert_eq!(count(&mut h, "f2"), before + 1, "заголовок окна сменился");
}

// ─── Правки ревью: окно над собой — без отрисовки целей ─────────────────

impl Harness {
    /// Кадр с числом фигур всех слоёв (для сравнения отрисовки).
    fn frame_shapes(&mut self, events: Vec<Event>) -> usize {
        let (dock, cfg, theme) = (&mut self.dock, &self.cfg, &self.theme);
        self.rig
            .frame(events, |ui| {
                dock_area(ui, "dock", dock, cfg, theme, |ui, v, _| {
                    ui.label(v.title.as_str());
                });
            })
            .flat()
            .len()
    }

    /// Оторвать первую вкладку и держать курсор на `to`; число фигур
    /// последнего кадра удержания.
    fn hold_drag_shapes(&mut self, from: Pos2, to: Pos2) -> usize {
        self.frame(ev::press(from, Modifiers::NONE));
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            self.frame(vec![Event::PointerMoved(from + (to - from) * t)]);
        }
        self.frame(vec![Event::PointerMoved(to)]);
        self.frame_shapes(vec![])
    }
}

#[test]
fn targets_hidden_behind_the_source_window_are_not_painted() {
    let (mut h, _, f, own) = window_over_group_a();
    let from = first_tab(&h, f);
    let body = h.dock.group_rect(f).unwrap();
    assert!(body.contains(own));
    let over_own = h.hold_drag_shapes(from, own);
    h.frame(ev::release(own, Modifiers::NONE));
    h.settle(3);
    // Контроль: тот же жест над чужой докнутой группой рисует компас.
    let (mut h2, _, f2, _) = window_over_group_a();
    let b_center = Pos2::new(650.0, 400.0);
    assert!(!h2.dock.group_rect(f2).unwrap().contains(b_center));
    let over_group = h2.hold_drag_shapes(first_tab(&h2, f2), b_center);
    assert!(
        over_own + 8 <= over_group,
        "под своим окном цели не рисуются: {over_own} vs {over_group}"
    );
}

// ─── Двойной клик: Т-стык и минимумы ────────────────────────────────────

fn split_ratios(h: &Harness) -> (f32, f32) {
    match h.dock.layout().root {
        Some(LayoutNode::Split { ratio, b, .. }) => match *b {
            LayoutNode::Split { ratio: inner, .. } => (ratio, inner),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

#[test]
fn double_click_at_t_junction_resets_exactly_one_splitter() {
    let (mut h, _, b) = Harness::two_columns(DockConfig::default());
    h.dock
        .split(b, DropZone::Bottom, 0.5, [panel("c1")])
        .expect("сплит");
    h.settle(4);
    let bars = h.dock.splitter_rects();
    assert_eq!(bars.len(), 2, "{bars:?}");
    let root = *bars.iter().find(|r| r.height() > r.width()).unwrap();
    // Двигаем оба разделителя в нецентральные доли.
    h.drag(root.center(), Pos2::new(300.0, root.center().y), 6);
    let inner = *h
        .dock
        .splitter_rects()
        .iter()
        .find(|r| r.width() > r.height())
        .unwrap();
    h.drag(
        Pos2::new(inner.right() - 40.0, inner.center().y),
        Pos2::new(inner.right() - 40.0, inner.center().y + 120.0),
        6,
    );
    h.rig.set_dt(0.05);
    let (r0, i0) = split_ratios(&h);
    assert!(
        (r0 - 0.5).abs() > 0.1 && (i0 - 0.5).abs() > 0.1,
        "{r0} {i0}"
    );
    // Стык: правый край корневого разделителя на высоте внутреннего.
    let root = *h
        .dock
        .splitter_rects()
        .iter()
        .find(|r| r.height() > r.width())
        .unwrap();
    let inner = *h
        .dock
        .splitter_rects()
        .iter()
        .find(|r| r.width() > r.height())
        .unwrap();
    let junction = Pos2::new(root.right() + 1.0, inner.center().y);
    h.frame(ev::double_click(junction, Modifiers::NONE));
    h.settle(3);
    let (r1, i1) = split_ratios(&h);
    assert!((r1 - 0.5).abs() < 0.02, "родитель сброшен: {r1}");
    assert!((i1 - i0).abs() < 0.01, "ребёнок не тронут: {i0} -> {i1}");
}

#[test]
fn double_click_reset_respects_group_minimums() {
    let cfg = DockConfig {
        min_group_size: Vec2::new(200.0, 60.0),
        ..DockConfig::default()
    };
    let (mut h, a, _) = Harness::two_columns(cfg);
    // Левая сторона — два столбца: её минимум 2 * 200 + разделитель > 50 %.
    h.dock
        .split(a, DropZone::Right, 0.5, [panel("a3")])
        .expect("сплит");
    h.settle(4);
    let root = *h
        .dock
        .splitter_rects()
        .iter()
        .max_by(|x, y| x.center().x.total_cmp(&y.center().x))
        .unwrap();
    h.drag(root.center(), Pos2::new(640.0, root.center().y), 6);
    h.rig.set_dt(0.05);
    let root = *h
        .dock
        .splitter_rects()
        .iter()
        .max_by(|x, y| x.center().x.total_cmp(&y.center().x))
        .unwrap();
    h.frame(ev::double_click(root.center(), Modifiers::NONE));
    h.settle(3);
    let left = h.dock.group_rect(a).unwrap().union(
        h.dock
            .group_rect(h.dock.group_of(pid("a3")).unwrap())
            .unwrap(),
    );
    let right = h
        .dock
        .group_rect(h.dock.group_of(pid("b1")).unwrap())
        .unwrap();
    assert!(left.width() >= 399.0, "минимум левой стороны: {left:?}");
    assert!(right.width() >= 199.0, "минимум правой: {right:?}");
    assert!(
        left.width() > right.width() + 5.0,
        "ровно 50 % недопустимо: {left:?} {right:?}"
    );
}

#[test]
fn double_click_at_t_junction_does_not_reset_child_when_parent_is_centered() {
    let (mut h, _, b) = Harness::two_columns(DockConfig::default());
    h.dock
        .split(b, DropZone::Bottom, 0.5, [panel("c1")])
        .expect("сплит");
    h.settle(4);
    // Сдвигаем только внутренний разделитель; корневой остаётся на 50 %.
    let inner = *h
        .dock
        .splitter_rects()
        .iter()
        .find(|r| r.width() > r.height())
        .unwrap();
    h.drag(
        Pos2::new(inner.right() - 40.0, inner.center().y),
        Pos2::new(inner.right() - 40.0, inner.center().y + 120.0),
        6,
    );
    h.rig.set_dt(0.05);
    let (r0, i0) = split_ratios(&h);
    assert!(
        (r0 - 0.5).abs() < 0.01 && (i0 - 0.5).abs() > 0.1,
        "{r0} {i0}"
    );
    let bars = h.dock.splitter_rects();
    let root = *bars.iter().find(|r| r.height() > r.width()).unwrap();
    let inner = *bars.iter().find(|r| r.width() > r.height()).unwrap();
    // Зона захвата корня шире полосы и перекрывает начало внутренней полосы.
    let junction = Pos2::new(root.right() + 1.0, inner.center().y);
    let e = h.frame(ev::double_click(junction, Modifiers::NONE));
    h.settle(3);
    let (r1, i1) = split_ratios(&h);
    assert!(
        (r1 - r0).abs() < 0.01 && (i1 - i0).abs() < 0.01,
        "{i0} -> {i1}"
    );
    assert!(
        !e.layout_changed(),
        "жест принадлежит родителю, он уже на 50 %"
    );
}

#[test]
fn press_in_the_clipped_part_does_not_focus_the_hidden_group() {
    let clip = Rect::from_min_max(Pos2::ZERO, Pos2::new(400.0, 600.0));
    let (mut h, a, b) = Harness::two_columns(DockConfig::default());
    for _ in 0..3 {
        clipped_frame(&mut h, vec![], clip);
    }
    let in_a = Pos2::new(100.0, 300.0);
    clipped_frame(&mut h, ev::click(in_a, Modifiers::NONE), clip);
    assert_eq!(
        h.dock.focused_group(),
        Some(a),
        "видимая группа берёт фокус"
    );
    // Нажатие в видимой части B... которой нет: B целиком за clip-ом.
    let hidden = h.dock.group_rect(b).unwrap().center();
    assert!(!clip.contains(hidden));
    clipped_frame(&mut h, ev::click(hidden, Modifiers::NONE), clip);
    clipped_frame(&mut h, vec![], clip);
    assert_eq!(
        h.dock.focused_group(),
        Some(a),
        "скрытая группа не в фокусе"
    );
}

#[test]
fn dyn_and_borrowed_viewers_are_accepted() {
    let (mut h, a, _) = Harness::two_columns(menu_cfg());
    let mut rec = Rec {
        add_item: true,
        ..Rec::default()
    };
    h.frame(ev::right_click(first_tab(&h, a), Modifiers::NONE));
    for _ in 0..2 {
        let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
        let viewer: &mut dyn DockViewer<View> = &mut rec;
        h.rig.frame(vec![], |ui| {
            dock_area_with(ui, "dock", dock, cfg, theme, viewer);
        });
    }
    assert!(rec.menu_calls > 0, "dyn-вьюер спрошен");
    let before = rec.menu_calls;
    let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
    h.rig.frame(vec![], |ui| {
        // `&mut Rec` сам является вьюером (blanket impl).
        dock_area_with(ui, "dock", dock, cfg, theme, &mut &mut rec);
    });
    assert!(rec.menu_calls > before);
}

#[test]
fn keyboard_focus_moving_into_a_floating_window_raises_it() {
    let (mut h, _, _) = keyboard_harness(DockConfig::docking());
    let low = h
        .dock
        .add_floating(
            [panel("f1")],
            Rect::from_min_size(Pos2::new(300.0, 250.0), Vec2::new(300.0, 220.0)),
        )
        .unwrap();
    let high = h
        .dock
        .add_floating(
            [panel("g1")],
            Rect::from_min_size(Pos2::new(380.0, 300.0), Vec2::new(300.0, 220.0)),
        )
        .unwrap();
    h.settle(6);
    let overlap = Pos2::new(480.0, 400.0);
    for g in [low, high] {
        assert!(h.dock.group_rect(g).unwrap().contains(overlap));
    }
    let before = h.rig.ctx().layer_id_at(overlap);
    assert!(before.is_some());
    tab_into(&mut h, low);
    h.settle(3);
    let after = h.rig.ctx().layer_id_at(overlap);
    assert_ne!(before, after, "окно с фокусом клавиатуры поднято наверх");
}

// ─── Двойной клик покадрово, clip и запросы вьюера ──────────────────────

/// Настоящий двойной клик: press / release / press / (дрожание) / release по
/// кадрам. Возвращает конечную долю корня и были ли `layout_changed` в
/// каких-либо кадрах жеста.
fn real_double_click(h: &mut Harness, at: Pos2, jitter: f32) -> bool {
    h.rig.set_dt(0.05);
    let moved = at + Vec2::new(jitter, 0.0);
    let mut changed = false;
    let mut steps = vec![
        ev::press(at, Modifiers::NONE),
        ev::release(at, Modifiers::NONE),
        ev::press(at, Modifiers::NONE),
    ];
    if jitter != 0.0 {
        steps.push(vec![Event::PointerMoved(moved)]);
    }
    steps.push(ev::release(moved, Modifiers::NONE));
    for events in steps {
        changed |= h.frame(events).layout_changed();
    }
    changed |= h.frame(vec![]).layout_changed();
    changed
}

fn root_ratio(h: &Harness) -> f32 {
    match h.dock.layout().root {
        Some(LayoutNode::Split { ratio, .. }) => ratio,
        other => panic!("{other:?}"),
    }
}

#[test]
fn per_frame_double_click_resets_to_half_even_with_jitter() {
    for jitter in [0.0, 2.0, 5.0] {
        let (mut h, _, _) = Harness::two_columns(DockConfig::default());
        let s = h.dock.splitter_rects()[0];
        h.drag(s.center(), Pos2::new(250.0, s.center().y), 6);
        let off = root_ratio(&h);
        assert!((off - 0.5).abs() > 0.1);
        let c = h.dock.splitter_rects()[0].center();
        let changed = real_double_click(&mut h, c, jitter);
        h.settle(2);
        assert!((root_ratio(&h) - 0.5).abs() < 0.005, "jitter {jitter}");
        assert!(changed, "доля изменилась относительно исходной: {jitter}");
    }
}

#[test]
fn per_frame_double_click_on_a_centered_splitter_reports_no_change() {
    for jitter in [0.0, 2.0, 5.0] {
        let (mut h, _, _) = Harness::two_columns(DockConfig::default());
        let c = h.dock.splitter_rects()[0].center();
        assert!((root_ratio(&h) - 0.5).abs() < 0.005);
        let changed = real_double_click(&mut h, c, jitter);
        h.settle(2);
        assert!((root_ratio(&h) - 0.5).abs() < 0.005, "jitter {jitter}");
        assert!(!changed, "ничего не изменилось, jitter {jitter}");
    }
}

fn nested(h: &mut Harness, b: GroupId) {
    h.dock
        .split(b, DropZone::Bottom, 0.5, [panel("c1")])
        .expect("сплит");
    h.settle(4);
}

fn bars(h: &Harness) -> (Rect, Rect) {
    let v = h.dock.splitter_rects();
    (
        *v.iter().find(|r| r.height() > r.width()).unwrap(),
        *v.iter().find(|r| r.width() > r.height()).unwrap(),
    )
}

#[test]
fn per_frame_double_click_at_t_junction_parent_centered_changes_nothing() {
    for jitter in [0.0, 3.0] {
        let (mut h, _, b) = Harness::two_columns(DockConfig::default());
        nested(&mut h, b);
        let (_, inner) = bars(&h);
        h.drag(
            Pos2::new(inner.right() - 40.0, inner.center().y),
            Pos2::new(inner.right() - 40.0, inner.center().y + 120.0),
            6,
        );
        let (r0, i0) = split_ratios(&h);
        let (root, inner) = bars(&h);
        let junction = Pos2::new(root.right() + 1.0, inner.center().y);
        let changed = real_double_click(&mut h, junction, jitter);
        h.settle(2);
        let (r1, i1) = split_ratios(&h);
        assert!((r1 - r0).abs() < 0.005, "родитель на 50 %: {r0} -> {r1}");
        assert!((i1 - i0).abs() < 0.01, "ребёнок не тронут: {i0} -> {i1}");
        assert!(!changed, "изменений нет, jitter {jitter}");
    }
}

#[test]
fn per_frame_double_click_at_t_junction_resets_only_the_parent() {
    let (mut h, _, b) = Harness::two_columns(DockConfig::default());
    nested(&mut h, b);
    let (root, _) = bars(&h);
    h.drag(root.center(), Pos2::new(300.0, root.center().y), 6);
    let (_, inner) = bars(&h);
    h.drag(
        Pos2::new(inner.right() - 40.0, inner.center().y),
        Pos2::new(inner.right() - 40.0, inner.center().y + 120.0),
        6,
    );
    let (r0, i0) = split_ratios(&h);
    assert!((r0 - 0.5).abs() > 0.1);
    let (root, inner) = bars(&h);
    let junction = Pos2::new(root.right() + 1.0, inner.center().y);
    let changed = real_double_click(&mut h, junction, 3.0);
    h.settle(2);
    let (r1, i1) = split_ratios(&h);
    assert!((r1 - 0.5).abs() < 0.005, "{r1}");
    assert!((i1 - i0).abs() < 0.01, "{i0} -> {i1}");
    assert!(changed);
}

#[test]
fn double_click_on_a_clipped_away_splitter_does_nothing() {
    let clip = Rect::from_min_max(Pos2::ZERO, Pos2::new(300.0, 600.0));
    let (mut h, _, _) = Harness::two_columns(DockConfig::default());
    let mut layout = h.dock.layout();
    if let Some(LayoutNode::Split { ratio, .. }) = layout.root.as_mut() {
        *ratio = 0.7;
    }
    h.dock.apply_layout(&layout).unwrap();
    for _ in 0..4 {
        clipped_frame(&mut h, vec![], clip);
    }
    let bar = h.dock.splitter_rects()[0];
    assert!(!clip.contains(bar.center()), "разделитель за clip-ом");
    h.rig.set_dt(0.05);
    let e = clipped_frame(
        &mut h,
        ev::double_click(bar.center(), Modifiers::NONE),
        clip,
    );
    clipped_frame(&mut h, vec![], clip);
    assert!((root_ratio(&h) - 0.7).abs() < 0.005, "{}", root_ratio(&h));
    assert!(!e.layout_changed());
}

#[test]
fn press_in_clipped_part_plus_ctrl_w_does_not_close_in_the_hidden_group() {
    let clip = Rect::from_min_max(Pos2::ZERO, Pos2::new(400.0, 600.0));
    let mut cfg = DockConfig::default();
    cfg.tabs.keyboard_shortcuts = true;
    let (mut h, a, b) = keyboard_harness(cfg);
    for _ in 0..3 {
        clipped_frame(&mut h, vec![], clip);
    }
    let hidden = h.dock.group_rect(b).unwrap().center();
    assert!(!clip.contains(hidden));
    let mut events = ev::click(hidden, Modifiers::NONE);
    events.extend(ev::key(egui::Key::W, CTRL));
    clipped_frame(&mut h, events, clip);
    assert!(
        h.dock.contains(pid("b1")) && h.dock.contains(pid("b2")),
        "скрытая группа не закрыта"
    );
    let _ = a;
}

#[test]
fn disallowed_viewer_request_still_closes_the_menu() {
    // Докинг выключен: «в окно» недоступно, действие игнорируется.
    let (mut h, a, _) = Harness::two_columns(menu_cfg());
    let mut v = Rec::default();
    let open = open_menu(&mut h, &mut v, a);
    assert!(
        open.iter().any(|t| t == "Закрыть"),
        "меню открыто: {open:?}"
    );
    v.request = Some(TabMenuAction::Float);
    let (e, _) = viewer_frame(&mut h, &mut v, vec![]);
    assert!(e.events().is_empty() && h.dock.floating_groups().next().is_none());
    v.request = None;
    let after = viewer_frame(&mut h, &mut v, vec![]).1;
    assert!(
        !after.iter().any(|t| t == "Закрыть"),
        "меню закрыто: {after:?}"
    );
}

/// Меню вкладки окрашено скином `DockTheme::overlay`: фон, цвет пунктов,
/// пункты вьюера доступны, клик и закрытие работают как прежде.
#[test]
fn tab_menu_uses_overlay_skin() {
    let (mut h, a, _) = Harness::two_columns(menu_cfg());
    let mut skin = egui_mods_core::overlay::OverlaySkin::dark();
    skin.bg = egui::Color32::from_rgb(11, 22, 33);
    skin.fg = egui::Color32::from_rgb(201, 211, 221);
    skin.border = egui::Color32::from_rgb(77, 66, 55);
    h.theme.overlay = skin;
    let mut v = Rec {
        add_item: true,
        ..Rec::default()
    };
    let tab = first_tab(&h, a);
    viewer_frame(&mut h, &mut v, ev::right_click(tab, Modifiers::NONE));
    // Меню egui появляется плавно: ждём полной непрозрачности.
    for _ in 0..30 {
        viewer_frame(&mut h, &mut v, vec![]);
    }
    let out = {
        let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
        h.rig.frame(vec![], |ui| {
            dock_area_with(ui, "dock", dock, cfg, theme, &mut v);
        })
    };
    assert!(
        out.rects().iter().any(|r| r.fill == skin.bg),
        "фон меню не skin.bg"
    );
    // Рамка скина — только у панели меню: пункты без контура (скин
    // применяется до `menu_style`, иначе `bg_stroke` покоя обводит каждый).
    let outlined = out
        .rects()
        .into_iter()
        .filter(|r| r.stroke.color == skin.border && r.stroke.width > 0.0)
        .count();
    assert_eq!(outlined, 1, "контур skin.border у пунктов меню");
    for text in ["Дублировать", h.cfg.labels.maximize.as_str()] {
        let hit = out
            .find_text(text)
            .unwrap_or_else(|| panic!("нет «{text}»"));
        let colors: Vec<_> = hit
            .galley
            .job
            .sections
            .iter()
            .map(|s| s.format.color)
            .collect();
        assert!(
            colors.contains(&skin.fg) || hit.color == skin.fg,
            "«{text}» не в skin.fg: {colors:?} {:?}",
            hit.color
        );
    }
    // Контекст egui не перекрашен скином.
    assert_ne!(h.rig.ctx().global_style().visuals.window_fill, skin.bg);
    // Пункт вьюера кликается, меню закрывается.
    click_text(&mut h, &mut v, "Дублировать");
    assert_eq!(v.clicked, vec![pid("a1")]);
    let (_, texts) = viewer_frame(&mut h, &mut v, vec![]);
    assert!(!texts.iter().any(|t| t == "Дублировать"));
}

// ─── Фокус, разворот и меню с клавиатуры ────────────────────────────────

#[test]
fn set_active_in_another_group_restores_the_maximized_layout() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::default());
    h.dock.set_maximized(Some(b)).unwrap();
    h.settle(2);
    // Панель самой развёрнутой группы разворот не снимает.
    h.dock.set_active(pid("b1")).unwrap();
    assert_eq!(h.dock.maximized(), Some(b));
    h.dock.set_active(pid("a2")).unwrap();
    let e = h.frame(vec![]);
    assert_eq!(h.dock.maximized(), None);
    assert!(e.events().contains(&DockEvent::MaximizeToggled(None)));
    assert!(h.dock.group_rect(a).is_some(), "группа снова видна");
    assert!(h.frame(vec![]).events().is_empty(), "событие одно");
}

#[test]
fn dock_back_into_a_hidden_group_restores_the_maximized_layout() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let at = Rect::from_min_size(Pos2::new(200.0, 200.0), Vec2::new(250.0, 200.0));
    h.dock.float_panel(pid("a1"), at).unwrap();
    h.dock.set_maximized(Some(b)).unwrap();
    h.settle(4);
    let f = h.dock.group_of(pid("a1")).unwrap();
    h.frame(ev::right_click(first_tab(&h, f), Modifiers::NONE));
    let out = {
        let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
        h.rig.frame(vec![], |ui| {
            dock_area(ui, "dock", dock, cfg, theme, |_, _, _| {});
        })
    };
    let item = out.find_text("Вернуть в док").expect("пункт меню");
    let p = item.pos + item.galley.size() * 0.5;
    let e = h.frame(ev::click(p, Modifiers::NONE));
    assert!(e.events().contains(&DockEvent::Docked(pid("a1"))), "{e:?}");
    assert!(
        e.events().contains(&DockEvent::MaximizeToggled(None)),
        "{e:?}"
    );
    assert_eq!(h.dock.group_of(pid("a1")), Some(a));
    assert_eq!(h.dock.maximized(), None);
}

#[test]
fn focus_change_is_reported_once_and_does_not_touch_the_layout() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::default());
    h.dock.set_active(pid("a1")).unwrap();
    assert!(
        h.frame(vec![]).events().is_empty(),
        "смена приложением между кадрами не сообщается"
    );
    let body = h.dock.group_rect(b).unwrap().center();
    let e = h.frame(ev::click(body, Modifiers::NONE));
    assert_eq!(e.events(), [DockEvent::FocusChanged(Some(pid("b1")))]);
    assert!(!e.layout_changed());
    assert!(h.frame(vec![]).events().is_empty());
    let e = h.frame(ev::click(first_tab(&h, a), Modifiers::NONE));
    assert_eq!(
        e.events().last(),
        Some(&DockEvent::FocusChanged(Some(pid("a1"))))
    );
}

#[test]
fn closing_the_last_tab_of_a_group_does_not_focus_the_removed_group() {
    let mut cfg = DockConfig::default();
    cfg.tabs.close_on_hover_only = false;
    let (mut h, _, b) = Harness::two_columns(cfg);
    h.dock.set_active(pid("a1")).unwrap();
    h.settle(2);
    // Средняя кнопка закрывает; основная в том же кадре фокусирует группу.
    let tab = first_tab(&h, b);
    let mut events = ev::press(tab, Modifiers::NONE);
    events.extend(ev::release(tab, Modifiers::NONE));
    for pressed in [true, false] {
        events.push(ev::pointer_button(
            tab,
            egui::PointerButton::Middle,
            pressed,
            Modifiers::NONE,
        ));
    }
    let e = h.frame(events);
    assert!(e.events().contains(&DockEvent::Closed(pid("b1"))), "{e:?}");
    assert_eq!(h.dock.focused_panel(), Some(pid("a1")), "{e:?}");
}

#[test]
fn shift_f10_opens_the_dock_tab_menu_under_the_tab() {
    let (mut h, a, _) = Harness::two_columns(menu_cfg());
    // Tab доводит фокус до первой ленты.
    let mut found = None;
    for _ in 0..12 {
        h.frame(ev::key(egui::Key::Tab, Modifiers::NONE));
        h.frame(ev::key(egui::Key::F10, Modifiers::SHIFT));
        let out = {
            let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
            h.rig.frame(vec![], |ui| {
                dock_area(ui, "dock", dock, cfg, theme, |_, _, _| {});
            })
        };
        if let Some(t) = out.find_text(&h.cfg.labels.maximize) {
            found = Some(t.pos);
            break;
        }
    }
    let pos = found.expect("меню открыто с клавиатуры");
    let g = h.dock.focused_group().unwrap();
    assert_eq!(g, a);
    let strip = h.dock.strip_rect(g).unwrap();
    assert!(pos.y > strip.top() + 10.0 && pos.y < strip.bottom() + 40.0);
    assert!(pos.x < strip.left() + 60.0, "у вкладки: {pos:?} {strip:?}");
}

#[test]
fn keyboard_dock_menu_is_usable_and_escape_returns_focus_to_the_strip() {
    let (mut h, a, _) = Harness::two_columns(menu_cfg());
    let focused = |h: &Harness| h.rig.ctx().memory(|m| m.focused());
    h.frame(ev::key(egui::Key::Tab, Modifiers::NONE));
    h.settle(1);
    let strip = focused(&h).expect("лента в фокусе");
    let open = |h: &mut Harness| {
        h.frame(ev::key(egui::Key::F10, Modifiers::SHIFT));
        h.settle(3);
        let item = focused(h).expect("пункт в фокусе");
        assert_ne!(item, strip);
        item
    };
    let first = open(&mut h);
    h.frame(ev::key(egui::Key::ArrowDown, Modifiers::NONE));
    h.settle(1);
    let second = focused(&h).unwrap();
    assert!(second != first && second != strip);
    h.frame(ev::key(egui::Key::Escape, Modifiers::NONE));
    h.settle(1);
    assert_eq!(focused(&h), Some(strip));
    // Первый пункт встроенного меню (без докинга) — «развернуть».
    assert_eq!(open(&mut h), first);
    let e = h.frame(ev::key(egui::Key::Enter, Modifiers::NONE));
    assert!(
        e.events().contains(&DockEvent::MaximizeToggled(Some(a))),
        "{e:?}"
    );
}
