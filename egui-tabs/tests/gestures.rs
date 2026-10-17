//! Оракулы authoritative release и отмены standalone drag ленты.
use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_tabs::{TabAction, TabControl, TabId, TabItem, TabResponse};
use egui_test_rig::{Rig, ev};

struct Tab(&'static str);
impl TabItem for Tab {
    fn title(&self) -> &str {
        self.0
    }
}

fn frame(rig: &Rig, tabs: &mut TabControl<Tab>, events: Vec<Event>, enabled: bool) -> TabResponse {
    let mut response = TabResponse::default();
    rig.frame(events, |ui| {
        ui.add_enabled_ui(enabled, |ui| response = tabs.show(ui));
    });
    response
}

fn established() -> (Rig, TabControl<Tab>, Vec<TabId>) {
    let rig = Rig::new([600.0, 300.0]).warmed_up();
    let mut tabs = TabControl::new("owned-gesture");
    tabs.config.drag_reorder = true;
    let ids = ["a", "b", "c", "d"]
        .into_iter()
        .map(|s| tabs.add(Tab(s)))
        .collect::<Vec<_>>();
    frame(&rig, &mut tabs, vec![], true);
    let start = Pos2::new(30.0, 12.0);
    frame(&rig, &mut tabs, ev::press(start, Modifiers::NONE), true);
    let moving = frame(
        &rig,
        &mut tabs,
        vec![Event::PointerMoved(Pos2::new(55.0, 12.0))],
        true,
    );
    assert_eq!(
        moving.dragging(),
        Some(ids[0]),
        "жест действительно установлен"
    );
    (rig, tabs, ids)
}

#[test]
fn primary_release_uses_release_position_before_later_hover() {
    let (reference_rig, mut reference, _) = established();
    let release = Pos2::new(450.0, 12.0);
    let normal = frame(
        &reference_rig,
        &mut reference,
        ev::release(release, Modifiers::NONE),
        true,
    );
    assert!(
        normal
            .actions()
            .iter()
            .any(|a| matches!(a, TabAction::Reordered(_)))
    );
    let expected = reference.iter().map(|(_, item)| item.0).collect::<Vec<_>>();
    assert_eq!(expected, vec!["b", "c", "d", "a"]);
    let (rig, mut tabs, ids) = established();
    let mut events = ev::release(release, Modifiers::NONE);
    events.push(Event::PointerMoved(Pos2::new(5.0, 12.0)));
    let response = frame(&rig, &mut tabs, events, true);
    assert_eq!(
        tabs.iter().map(|(_, item)| item.0).collect::<Vec<_>>(),
        expected
    );
    assert!(response.actions().contains(&TabAction::Reordered(ids[0])));
    assert_eq!(response.dragging(), None);
    assert!(
        frame(&rig, &mut tabs, vec![], true)
            .actions()
            .iter()
            .all(|a| !matches!(a, TabAction::Reordered(_)))
    );
}

#[test]
fn secondary_release_does_not_finish_owned_primary_drag() {
    let (rig, mut tabs, ids) = established();
    let p = Pos2::new(450.0, 12.0);
    frame(
        &rig,
        &mut tabs,
        vec![ev::pointer_button(
            p,
            PointerButton::Secondary,
            true,
            Modifiers::NONE,
        )],
        true,
    );
    let response = frame(
        &rig,
        &mut tabs,
        vec![ev::pointer_button(
            p,
            PointerButton::Secondary,
            false,
            Modifiers::NONE,
        )],
        true,
    );
    assert_eq!(response.dragging(), Some(ids[0]));
    assert!(
        !response
            .actions()
            .iter()
            .any(|a| matches!(a, TabAction::Reordered(_)))
    );
    assert_eq!(tabs.order().collect::<Vec<_>>(), ids);
    let finished = frame(&rig, &mut tabs, ev::release(p, Modifiers::NONE), true);
    assert!(finished.actions().contains(&TabAction::Reordered(ids[0])));
}

fn assert_cancelled(rig: &Rig, tabs: &mut TabControl<Tab>, ids: &[TabId], enabled: bool) {
    let cancelled = frame(
        rig,
        tabs,
        vec![Event::PointerMoved(Pos2::new(450.0, 12.0))],
        enabled,
    );
    assert_eq!(cancelled.dragging(), None);
    assert!(
        !cancelled
            .actions()
            .iter()
            .any(|a| matches!(a, TabAction::Reordered(_)))
    );
    assert_eq!(tabs.order().collect::<Vec<_>>(), ids);
    let held = frame(
        rig,
        tabs,
        vec![Event::PointerMoved(Pos2::new(460.0, 12.0))],
        true,
    );
    assert_eq!(
        held.dragging(),
        None,
        "отмена не возобновляет жест при удерживаемой кнопке"
    );
    let released = frame(
        rig,
        tabs,
        ev::release(Pos2::new(460.0, 12.0), Modifiers::NONE),
        true,
    );
    assert!(
        !released
            .actions()
            .iter()
            .any(|a| matches!(a, TabAction::Reordered(_)))
    );
    assert_eq!(tabs.order().collect::<Vec<_>>(), ids);
}

#[test]
fn native_blur_cancels_without_reorder() {
    let (rig, mut tabs, ids) = established();
    rig.set_focused(false);
    assert_cancelled(&rig, &mut tabs, &ids, true);
}

#[test]
fn disabled_ui_cancels_without_reorder() {
    let (rig, mut tabs, ids) = established();
    assert_cancelled(&rig, &mut tabs, &ids, false);
}

#[test]
fn explicit_drag_ownership_loss_cancels_without_reorder() {
    let (rig, mut tabs, ids) = established();
    rig.ctx().stop_dragging();
    assert_cancelled(&rig, &mut tabs, &ids, true);
}
#[test]
fn stationary_held_drag_has_no_repaint_timer_after_animations_settle() {
    let (rig, mut tabs, ids) = established();
    for _ in 0..90 {
        let response = frame(&rig, &mut tabs, vec![], true);
        assert_eq!(response.dragging(), Some(ids[0]));
    }
    for _ in 0..3 {
        let output = rig.frame(vec![], |ui| {
            ui.add_enabled_ui(true, |ui| {
                let response = tabs.show(ui);
                assert_eq!(response.dragging(), Some(ids[0]));
            });
        });
        assert_eq!(output.repaint_delay(), std::time::Duration::MAX);
    }
    assert_eq!(tabs.order().collect::<Vec<_>>(), ids);
    assert_eq!(tabs.drag_source(), Some(ids[0]));
}

#[test]
fn modal_blocks_and_cancels_existing_drag_without_reorder() {
    let (rig, mut tabs, ids) = established();
    // Modal ownership в egui double-buffered: сначала открываем после
    // still-owned ленты; следующий кадр доказывает реальную блокировку.
    let mut prime = TabResponse::default();
    rig.frame(vec![], |ui| {
        ui.add_enabled_ui(true, |ui| prime = tabs.show(ui));
        egui::Modal::new(egui::Id::unique("drag-blocker")).show(ui.ctx(), |ui| {
            ui.label("Modal blocker");
        });
    });
    assert_eq!(prime.dragging(), Some(ids[0]));
    let mut response = TabResponse::default();
    rig.frame(vec![Event::PointerMoved(Pos2::new(450.0, 12.0))], |ui| {
        egui::Modal::new(egui::Id::unique("drag-blocker")).show(ui.ctx(), |ui| {
            ui.label("Modal blocker");
        });
        assert!(
            !ui.ctx()
                .memory(|memory| memory.is_above_modal_layer(ui.layer_id())),
            "лента действительно ниже modal"
        );
        ui.add_enabled_ui(true, |ui| response = tabs.show(ui));
    });
    assert_eq!(response.dragging(), None);
    assert!(
        !response
            .actions()
            .iter()
            .any(|a| matches!(a, TabAction::Reordered(_)))
    );
    assert_eq!(tabs.order().collect::<Vec<_>>(), ids);
    assert_cancelled(&rig, &mut tabs, &ids, true);
}
#[test]
fn explicit_stop_immediately_before_release_does_not_complete_drag() {
    let (reference_rig, mut reference, reference_ids) = established();
    let release = Pos2::new(450.0, 12.0);
    let ordinary = frame(
        &reference_rig,
        &mut reference,
        ev::release(release, Modifiers::NONE),
        true,
    );
    assert!(
        ordinary
            .actions()
            .contains(&TabAction::Reordered(reference_ids[0]))
    );
    let (rig, mut tabs, ids) = established();
    assert!(
        rig.ctx().dragged_id().is_some(),
        "owner установлен до явной отмены"
    );
    rig.ctx().stop_dragging();
    let cancelled = frame(&rig, &mut tabs, ev::release(release, Modifiers::NONE), true);
    assert!(
        !cancelled
            .actions()
            .iter()
            .any(|action| matches!(action, TabAction::Reordered(_)))
    );
    assert_eq!(cancelled.dragging(), None);
    assert_eq!(tabs.drag_source(), None);
    assert_eq!(tabs.order().collect::<Vec<_>>(), ids);
    assert!(
        frame(&rig, &mut tabs, vec![], true)
            .actions()
            .iter()
            .all(|action| !matches!(action, TabAction::Reordered(_)))
    );
}
fn overflow_fixture() -> (Rig, TabControl<Tab>, Vec<TabId>, egui_test_rig::FrameOutput) {
    let rig = Rig::new([300.0, 100.0]).warmed_up();
    let mut tabs = TabControl::new("overflow-bound");
    tabs.config.drag_reorder = true;
    tabs.config.scroll_buttons = true;
    let mut ids = vec![tabs.add(Tab("first"))];
    ids.extend((1..20).map(|_| tabs.add(Tab("extra"))));
    for _ in 0..90 {
        frame(&rig, &mut tabs, vec![], true);
    }
    let output = rig.frame(vec![], |ui| {
        ui.add_enabled_ui(true, |ui| {
            tabs.show(ui);
        });
    });
    assert!(
        output.has_text("‹") && output.has_text("›"),
        "реальный overflow: {:?}",
        output.texts()
    );
    assert!(output.has_text("first"), "первая вкладка на левой границе");
    (rig, tabs, ids, output)
}

#[test]
fn stationary_drag_at_autoscroll_left_bound_has_no_repaint_timer() {
    let (rig, mut tabs, ids, output) = overflow_fixture();
    let first = output
        .text_hits()
        .into_iter()
        .find(|hit| hit.text == "first")
        .unwrap();
    let press = first.pos + first.galley.rect.center().to_vec2();
    frame(&rig, &mut tabs, ev::press(press, Modifiers::NONE), true);
    let active = frame(
        &rig,
        &mut tabs,
        vec![Event::PointerMoved(press + egui::Vec2::new(20.0, 0.0))],
        true,
    );
    assert_eq!(active.dragging(), Some(ids[0]));
    // Край именно области обычных вкладок, а не скос/кнопка прокрутки.
    let edge = Pos2::new(first.clip.left() + 1.0, press.y);
    frame(&rig, &mut tabs, vec![Event::PointerMoved(edge)], true);
    for _ in 0..90 {
        assert_eq!(
            frame(&rig, &mut tabs, vec![], true).dragging(),
            Some(ids[0])
        );
    }
    let idle = rig.frame(vec![], |ui| {
        ui.add_enabled_ui(true, |ui| {
            assert_eq!(tabs.show(ui).dragging(), Some(ids[0]));
        });
    });
    assert_eq!(tabs.order().collect::<Vec<_>>(), ids);
    assert_eq!(idle.repaint_delay(), std::time::Duration::MAX);
}

#[test]
fn held_left_scroll_arrow_at_bound_has_no_repaint_timer() {
    let (rig, mut tabs, ids, output) = overflow_fixture();
    rig.set_dt(1.0 / 600.0);
    let arrow = output
        .text_hits()
        .into_iter()
        .find(|hit| hit.text == "‹")
        .unwrap();
    let press = arrow.pos + arrow.galley.rect.center().to_vec2();
    let mut button_id = egui::Id::NULL;
    rig.frame(ev::press(press, Modifiers::NONE), |ui| {
        ui.add_enabled_ui(true, |ui| {
            button_id = ui.make_persistent_id("overflow-bound").with("scroll_left");
            tabs.show(ui);
        });
    });
    assert!(
        rig.ctx()
            .read_response(button_id)
            .unwrap()
            .is_pointer_button_down_on(),
        "удерживается реальная кнопка"
    );
    // До egui long-press передачи outer strip: стрелка реально владеет
    // кликом; её фон не анимируется, а input repaint успевает затухнуть.
    for _ in 0..10 {
        frame(&rig, &mut tabs, vec![], true);
    }
    let idle = rig.frame(vec![], |ui| {
        ui.add_enabled_ui(true, |ui| {
            tabs.show(ui);
        });
    });
    assert!(
        rig.ctx()
            .read_response(button_id)
            .unwrap()
            .is_pointer_button_down_on(),
        "held arrow owner after settle: dragged={:?}, stopped={:?}, source={:?}, delay={:?}",
        rig.ctx().dragged_id(),
        rig.ctx().drag_stopped_id(),
        tabs.drag_source(),
        idle.repaint_delay()
    );
    assert_eq!(tabs.order().collect::<Vec<_>>(), ids);
    assert!(idle.has_text("first"));
    assert_eq!(idle.repaint_delay(), std::time::Duration::MAX);
}
#[test]
fn native_blur_cancels_before_edge_autoscroll_changes_viewport() {
    let (rig, mut tabs, ids, output) = overflow_fixture();
    let first = output
        .text_hits()
        .into_iter()
        .find(|hit| hit.text == "first")
        .unwrap();
    let press = first.pos + first.galley.rect.center().to_vec2();
    frame(&rig, &mut tabs, ev::press(press, Modifiers::NONE), true);
    let active = frame(
        &rig,
        &mut tabs,
        vec![Event::PointerMoved(press + egui::Vec2::new(20.0, 0.0))],
        true,
    );
    assert_eq!(active.dragging(), Some(ids[0]));
    rig.set_focused(false);
    let cancelled = frame(
        &rig,
        &mut tabs,
        vec![Event::PointerMoved(Pos2::new(
            first.clip.right() - 1.0,
            press.y,
        ))],
        true,
    );
    assert_eq!(cancelled.dragging(), None);
    for _ in 0..90 {
        frame(&rig, &mut tabs, vec![], true);
    }
    let settled = rig.frame(vec![], |ui| {
        ui.add_enabled_ui(true, |ui| {
            tabs.show(ui);
        });
    });
    let current = settled
        .text_hits()
        .into_iter()
        .find(|hit| hit.text == "first")
        .unwrap();
    assert_eq!(
        current.pos, first.pos,
        "отменённый drag не прокрутил viewport даже на один кадр"
    );
    assert_eq!(tabs.order().collect::<Vec<_>>(), ids);
}
#[test]
fn long_hold_scroll_arrow_keeps_child_owner() {
    let (rig, mut tabs, ids, output) = overflow_fixture();
    let arrow = output
        .text_hits()
        .into_iter()
        .find(|hit| hit.text == "‹")
        .unwrap();
    let press = arrow.pos + arrow.galley.rect.center().to_vec2();
    let mut button_id = egui::Id::NULL;
    rig.frame(ev::press(press, Modifiers::NONE), |ui| {
        ui.add_enabled_ui(true, |ui| {
            button_id = ui.make_persistent_id("overflow-bound").with("scroll_left");
            tabs.show(ui);
        });
    });
    assert!(
        rig.ctx()
            .read_response(button_id)
            .unwrap()
            .is_pointer_button_down_on()
    );
    for _ in 0..90 {
        frame(&rig, &mut tabs, vec![], true);
    }
    let idle = rig.frame(vec![], |ui| {
        ui.add_enabled_ui(true, |ui| {
            tabs.show(ui);
        });
    });
    assert!(rig.ctx().input(|input| input.pointer.primary_down()));
    assert!(
        rig.ctx()
            .read_response(button_id)
            .unwrap()
            .is_pointer_button_down_on(),
        "child arrow сохраняет долгий hold; owner={:?}",
        rig.ctx().dragged_id()
    );
    assert_eq!(tabs.drag_source(), None, "стрелка не стала tab reorder");
    assert_eq!(tabs.order().collect::<Vec<_>>(), ids);
    assert!(idle.has_text("first"));
    assert_eq!(idle.repaint_delay(), std::time::Duration::MAX);
}

#[test]
fn long_hold_right_arrow_scrolls_to_end_and_remains_owned() {
    let (rig, mut tabs, ids, output) = overflow_fixture();
    let arrow = output
        .text_hits()
        .into_iter()
        .find(|hit| hit.text == "›")
        .unwrap();
    let press = arrow.pos + arrow.galley.rect.center().to_vec2();
    let mut button_id = egui::Id::NULL;
    rig.frame(ev::press(press, Modifiers::NONE), |ui| {
        ui.add_enabled_ui(true, |ui| {
            button_id = ui.make_persistent_id("overflow-bound").with("scroll_right");
            tabs.show(ui);
        });
    });
    assert!(
        rig.ctx()
            .read_response(button_id)
            .unwrap()
            .is_pointer_button_down_on()
    );
    for _ in 0..240 {
        frame(&rig, &mut tabs, vec![], true);
    }
    let idle = rig.frame(vec![], |ui| {
        ui.add_enabled_ui(true, |ui| {
            tabs.show(ui);
        });
    });
    assert!(
        rig.ctx()
            .read_response(button_id)
            .unwrap()
            .is_pointer_button_down_on(),
        "child arrow продолжает hold после longpress"
    );
    assert!(
        !idle.has_text("first"),
        "удержание реально прокрутило overflow"
    );
    assert_eq!(tabs.drag_source(), None);
    assert_eq!(tabs.order().collect::<Vec<_>>(), ids);
    assert_eq!(
        idle.repaint_delay(),
        std::time::Duration::MAX,
        "на конечной границе таймер больше не нужен"
    );
}
#[test]
fn overflow_release_then_edge_hover_matches_ordinary_release_viewport() {
    fn arm(later_hover: bool) -> (Vec<&'static str>, Pos2) {
        let (rig, mut tabs, ids, output) = overflow_fixture();
        let first = output
            .text_hits()
            .into_iter()
            .find(|hit| hit.text == "first")
            .unwrap();
        let edge_x = output
            .text_hits()
            .into_iter()
            .filter(|hit| hit.text == "first" || hit.text == "extra")
            .map(|hit| hit.clip.right())
            .fold(f32::NEG_INFINITY, f32::max)
            - 1.0;
        assert!(
            edge_x > first.clip.right() + 28.0,
            "правый край всей области, а не первой вкладки"
        );
        let press = first.pos + first.galley.rect.center().to_vec2();
        let release = press + egui::Vec2::new(20.0, 0.0);
        frame(&rig, &mut tabs, ev::press(press, Modifiers::NONE), true);
        let active = frame(&rig, &mut tabs, vec![Event::PointerMoved(release)], true);
        assert_eq!(active.dragging(), Some(ids[0]));
        let mut events = ev::release(release, Modifiers::NONE);
        if later_hover {
            events.push(Event::PointerMoved(Pos2::new(edge_x, release.y)));
        }
        let finished = frame(&rig, &mut tabs, events, true);
        assert_eq!(finished.dragging(), None);
        assert_eq!(tabs.drag_source(), None);
        for _ in 0..90 {
            frame(&rig, &mut tabs, vec![], true);
        }
        let settled = rig.frame(vec![], |ui| {
            ui.add_enabled_ui(true, |ui| {
                tabs.show(ui);
            });
        });
        let first_position = settled
            .text_hits()
            .into_iter()
            .find(|hit| hit.text == "first")
            .expect("первая вкладка остаётся видимой для сравнения scroll")
            .pos;
        (
            tabs.iter().map(|(_, item)| item.0).collect(),
            first_position,
        )
    }
    let ordinary = arm(false);
    let later_hover = arm(true);
    assert_eq!(
        later_hover.0, ordinary.0,
        "hover после release не меняет insertion"
    );
    assert_eq!(
        later_hover.1, ordinary.1,
        "hover после release не меняет viewport"
    );
}
