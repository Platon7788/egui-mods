// Диагностические пробы аудита: утверждают наблюдаемые дефекты, а не желаемый контракт.
#[test]
fn audit_release_position_is_overwritten() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let from = first_tab(&h, a);
    let to = compass(&h, b, DropZone::Center);
    h.frame(ev::press(from, Modifiers::NONE));
    for i in 1..=8 {
        h.frame(vec![Event::PointerMoved(
            from + (to - from) * (i as f32 / 8.0),
        )]);
    }
    assert!(h.frame(vec![Event::PointerMoved(to)]).is_dragging());
    let mut release = ev::release(to, Modifiers::NONE);
    release.push(Event::PointerMoved(Pos2::new(900.0, 700.0)));
    h.frame(release);
    let g = h.dock.group_of(pid("a1")).unwrap();
    assert_ne!(g, b, "Цель отпускания ошибочно заменена поздним движением");
    assert!(h.dock.floating_groups().contains(&g));
}

#[test]
fn audit_active_snapshot_has_no_save_signal() {
    let (mut h, a, _) = Harness::two_columns(DockConfig::default());
    assert_eq!(h.dock.active_panel(a), Some(pid("a1")));
    let s = h.dock.strip_rect(a).unwrap();
    let e = h.frame(ev::click(
        Pos2::new(s.left() + 105.0, s.top() + 12.0),
        Modifiers::NONE,
    ));
    assert_eq!(h.dock.active_panel(a), Some(pid("a2")));
    assert_eq!(e.activated(), Some(pid("a2")));
    assert!(
        !e.layout_changed(),
        "README предлагает сохранять только по этому сигналу"
    );
}

#[test]
fn audit_keyboard_close_uses_first_group() {
    let mut cfg = DockConfig::default();
    cfg.tabs.keyboard_shortcuts = true;
    let (mut h, a, b) = Harness::two_columns(cfg);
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
    assert!(
        !h.dock.contains(pid("a1")),
        "Закрылась вкладка первой группы"
    );
    assert!(
        h.dock.contains(pid("b1")),
        "Сфокусированная группа не получила Ctrl+W"
    );
    assert!(h.dock.group_panels(a).contains(&pid("a2")));
}

#[test]
fn audit_apply_layout_panic_loses_owners() {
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
                "Контролируемая паника callback"
            );
            false
        }
    }
    let flag = Arc::new(AtomicBool::new(false));
    let mut d = DockState::new([DockPanel::new("panic", PanicView(flag.clone()))]);
    let saved = d.layout();
    flag.store(true, Ordering::Relaxed);
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| d.apply_layout(&saved))).is_err()
    );
    assert!(
        d.is_empty(),
        "После перехваченной паники владение уже потеряно"
    );
}

#[test]
fn audit_splitter_release_drops_final_position() {
    let (mut h, _, _) = Harness::two_columns(DockConfig::default());
    let from = h.dock.splitter_rects()[0].center();
    h.frame(ev::press(from, Modifiers::NONE));
    h.frame(vec![Event::PointerMoved(from + Vec2::new(30.0, 0.0))]);
    let before = h.dock.layout();
    let e = h.frame(ev::release(from + Vec2::new(80.0, 0.0), Modifiers::NONE));
    assert!(e.layout_changed());
    assert_eq!(
        h.dock.layout(),
        before,
        "Последние 50 px отпускания не применены"
    );
}

#[test]
fn audit_compass_escapes_tiny_group() {
    let r = Rect::from_min_size(Pos2::ZERO, Vec2::splat(20.0));
    assert!(
        targets::compass(r, 30.0)
            .iter()
            .any(|(_, button)| !r.contains_rect(*button))
    );
}

#[test]
fn audit_permission_change_is_ignored_during_drag() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let from = first_tab(&h, a);
    let to = compass(&h, b, DropZone::Center);
    h.frame(ev::press(from, Modifiers::NONE));
    for i in 1..=8 {
        h.frame(vec![Event::PointerMoved(
            from + (to - from) * (i as f32 / 8.0),
        )]);
    }
    assert!(h.frame(vec![Event::PointerMoved(to)]).is_dragging());
    h.dock
        .panel_mut(pid("a1"))
        .unwrap()
        .set_allow_docking(false);
    h.frame(ev::release(to, Modifiers::NONE));
    assert_eq!(h.dock.group_of(pid("a1")), Some(b));
}

#[test]
fn audit_programmatic_remove_retains_window_state() {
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
    assert!(egui_window::WindowPanel::state(h.rig.ctx(), wid).is_some());
}
