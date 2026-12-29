//! `layout_changed`, `drawn_rect`/`layer_id` и `fit_restored` (заявка VectRE UI-7).

use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Vec2};
use egui_test_rig::{Rig, ev};
use egui_window::{WindowPanel, WindowResponse, WindowState};

/// Свернуть / развернуть окно снаружи: свёрнутость живёт только в `WindowState`.
fn set_collapsed(ctx: &egui::Context, salt: &str, on: bool) {
    let mut s = WindowPanel::state(ctx, salt).unwrap_or_default();
    s.collapsed = on;
    WindowPanel::set_state(ctx, salt, s);
}

fn rig(size: [f32; 2]) -> Rig {
    Rig::new(size).dt(1.).warmed_up()
}

fn show(rig: &Rig, events: Vec<Event>) -> WindowResponse<()> {
    let mut response = None;
    rig.frame(events, |ui| {
        response = Some(
            WindowPanel::new("lay")
                .open(&mut true)
                .maximizable(true)
                .default_pos([100., 100.])
                .default_size([300., 200.])
                .show(ui.ctx(), |_| {}),
        );
    });
    response.unwrap()
}

fn settle(rig: &Rig) -> WindowResponse<()> {
    for _ in 0..3 {
        show(rig, vec![]);
    }
    show(rig, vec![])
}

fn release(pos: Pos2) -> Vec<Event> {
    vec![ev::pointer_button(
        pos,
        PointerButton::Primary,
        false,
        Modifiers::NONE,
    )]
}

#[test]
fn layout_changed_on_drag_finish_only() {
    let rig = rig([800., 600.]);
    assert!(!settle(&rig).layout_changed);
    let p = Pos2::new(150., 110.);
    assert!(!show(&rig, ev::press(p, Modifiers::NONE)).layout_changed);
    let mid = show(&rig, vec![Event::PointerMoved(Pos2::new(200., 120.))]);
    assert!(
        mid.dragged && !mid.layout_changed,
        "промежуточный кадр тяги"
    );
    let end = show(&rig, release(Pos2::new(200., 120.)));
    assert!(end.drag_finished && end.layout_changed);
    assert!(!show(&rig, vec![]).layout_changed, "один кадр");
}

#[test]
fn layout_changed_on_resize_finish() {
    let rig = rig([800., 600.]);
    settle(&rig);
    show(&rig, ev::press(Pos2::new(398., 298.), Modifiers::NONE));
    let mid = show(&rig, vec![Event::PointerMoved(Pos2::new(430., 330.))]);
    assert!(mid.resized && !mid.layout_changed);
    let end = show(&rig, release(Pos2::new(430., 330.)));
    assert!(end.resize_finished && end.layout_changed);
    assert!(!show(&rig, vec![]).layout_changed);
}

#[test]
fn layout_changed_on_resize_cancel() {
    let rig = rig([800., 600.]);
    settle(&rig);
    show(&rig, ev::press(Pos2::new(398., 298.), Modifiers::NONE));
    assert!(show(&rig, vec![Event::PointerMoved(Pos2::new(430., 330.))]).resized);
    let mut input = rig.input_at(None, vec![]);
    input.focused = false;
    let mut response = None;
    rig.run(input, |ui| {
        response = Some(WindowPanel::new("lay").show(ui.ctx(), |_| {}));
    });
    let r = response.unwrap();
    assert!(r.resize_cancelled && !r.resize_finished && r.layout_changed);
    assert!(!show(&rig, vec![]).layout_changed);
}

#[test]
fn layout_changed_on_drag_cancel() {
    let rig = rig([800., 600.]);
    settle(&rig);
    show(&rig, ev::press(Pos2::new(150., 110.), Modifiers::NONE));
    assert!(show(&rig, vec![Event::PointerMoved(Pos2::new(200., 120.))]).dragged);
    let mut input = rig.input_at(None, vec![]);
    input.focused = false;
    let mut response = None;
    rig.run(input, |ui| {
        response = Some(WindowPanel::new("lay").show(ui.ctx(), |_| {}));
    });
    let r = response.unwrap();
    assert!(r.drag_cancelled && r.layout_changed);
}

fn click(rig: &Rig, at: Pos2) -> (WindowResponse<()>, bool) {
    // Короткий клик: шаг часов меньше порога долгого нажатия.
    rig.set_dt(0.05);
    let a = show(rig, ev::press(at, Modifiers::NONE)).layout_changed;
    let b = show(rig, release(at)).layout_changed;
    let r = show(rig, vec![]);
    rig.set_dt(1.0);
    // Клик читается в начале кадра отпускания — флаг ровно в нём.
    let raised = !a && b && !r.layout_changed;
    (r, raised)
}

#[test]
fn layout_changed_on_collapse_and_maximize_toggle() {
    let rig = rig([800., 600.]);
    let base = settle(&rig).rect;
    // [collapse][maximize][close] справа налево.
    let collapse = Pos2::new(base.right() - 67., base.top() + 13.);
    let maximize = Pos2::new(base.right() - 43., base.top() + 13.);

    let (r, changed) = click(&rig, collapse);
    assert!(r.collapsed, "свернули");
    assert!(changed, "свернули");
    assert!(!show(&rig, vec![]).layout_changed);
    let (r, changed) = click(&rig, collapse);
    assert!(!r.collapsed && changed, "развернули");
    assert!(!show(&rig, vec![]).layout_changed);

    let (r, changed) = click(&rig, maximize);
    assert!(r.maximized && changed, "на весь экран");
    assert!(!show(&rig, vec![]).layout_changed);
    let max = r.rect;
    let (r, changed) = click(&rig, Pos2::new(max.right() - 43., max.top() + 13.));
    assert!(!r.maximized && changed, "восстановили");
    assert!(!show(&rig, vec![]).layout_changed);
}

#[test]
fn set_state_is_not_a_layout_change() {
    let rig = rig([800., 600.]);
    settle(&rig);
    WindowPanel::set_state(
        rig.ctx(),
        "lay",
        WindowState {
            pos: Some(Pos2::new(300., 200.)),
            size: Some(Vec2::new(250., 150.)),
            collapsed: true,
            maximized: false,
            ..Default::default()
        },
    );
    let applied = show(&rig, vec![]);
    assert!(applied.collapsed, "состояние применено");
    assert_eq!(applied.rect.min, Pos2::new(300., 200.));
    assert!(!applied.layout_changed, "set_state не считается");
    assert!(!show(&rig, vec![]).layout_changed);
}

#[test]
fn drawn_rect_matches_actual_rect() {
    let rig = rig([800., 600.]);
    assert_eq!(WindowPanel::drawn_rect(rig.ctx(), "lay"), None);
    let r = settle(&rig);
    assert_eq!(WindowPanel::drawn_rect(rig.ctx(), "lay"), Some(r.rect));
    assert_eq!(
        rig.ctx()
            .memory(|m| m.area_rect(WindowPanel::layer_id(rig.ctx(), "lay").id)),
        Some(r.rect)
    );
    // Свёрнутое окно — полоса заголовка.
    set_collapsed(rig.ctx(), "lay", true);
    let r = show(&rig, vec![]);
    assert!(r.collapsed);
    assert_eq!(WindowPanel::drawn_rect(rig.ctx(), "lay"), Some(r.rect));
    // После перетаскивания.
    set_collapsed(rig.ctx(), "lay", false);
    show(&rig, ev::press(Pos2::new(150., 110.), Modifiers::NONE));
    show(&rig, vec![Event::PointerMoved(Pos2::new(250., 160.))]);
    let r = show(&rig, release(Pos2::new(250., 160.)));
    assert_eq!(WindowPanel::drawn_rect(rig.ctx(), "lay"), Some(r.rect));
    // Забытое окно — без устаревшего прямоугольника памяти egui.
    WindowPanel::forget(rig.ctx(), "lay");
    assert_eq!(WindowPanel::drawn_rect(rig.ctx(), "lay"), None);
}

#[test]
fn layout_changed_on_close_and_not_on_set_state() {
    let rig = rig([800., 600.]);
    let base = settle(&rig).rect;
    set_collapsed(rig.ctx(), "lay", true);
    let r = show(&rig, vec![]);
    assert!(r.collapsed && !r.layout_changed, "set_state не считается");
    set_collapsed(rig.ctx(), "lay", false);
    show(&rig, vec![]);
    let close = Pos2::new(base.right() - 19., base.top() + 13.);
    rig.set_dt(0.05);
    let a = show(&rig, ev::press(close, Modifiers::NONE));
    let b = show(&rig, release(close));
    rig.set_dt(1.0);
    assert!(!a.layout_changed);
    assert!(
        !b.still_open && b.layout_changed,
        "закрытие × — точка сохранения"
    );
    assert!(b.requested_state.was_closed);
}

fn show_fit(rig: &Rig, fit: bool, events: Vec<Event>) -> WindowResponse<()> {
    let mut response = None;
    rig.frame(events, |ui| {
        response = Some(
            WindowPanel::new("fit")
                .fit_restored(fit)
                .show(ui.ctx(), |_| {}),
        );
    });
    response.unwrap()
}

fn restore(rig: &Rig, pos: [f32; 2], size: [f32; 2]) {
    WindowPanel::set_state(
        rig.ctx(),
        "fit",
        WindowState {
            pos: Some(pos.into()),
            size: Some(size.into()),
            ..Default::default()
        },
    );
}

#[test]
fn fit_restored_moves_offscreen_window_fully_inside() {
    let rig = rig([800., 600.]);
    show_fit(&rig, true, vec![]);
    restore(&rig, [700., 500.], [300., 200.]);
    let r = show_fit(&rig, true, vec![]);
    let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 600.));
    assert!(area.contains_rect(r.rect), "{:?}", r.rect);
    assert_eq!(r.rect.size(), Vec2::new(300., 200.), "размер не тронут");
    assert_eq!(r.rect.max, Pos2::new(796., 596.));
    // Запрошенное не перезаписано и держится в следующих кадрах.
    assert_eq!(r.requested_state.pos, Some(Pos2::new(700., 500.)));
    let r2 = show_fit(&rig, true, vec![]);
    assert_eq!(r2.rect, r.rect);
    assert!(!r2.layout_changed);
    assert_eq!(
        WindowPanel::state(rig.ctx(), "fit").unwrap().pos,
        Some(Pos2::new(700., 500.))
    );
}

#[test]
fn fit_restored_shrinks_only_oversized_window() {
    let rig = rig([800., 600.]);
    show_fit(&rig, true, vec![]);
    restore(&rig, [-500., 900.], [3000., 2000.]);
    let r = show_fit(&rig, true, vec![]);
    assert_eq!(
        r.rect,
        Rect::from_min_max(Pos2::new(4., 4.), Pos2::new(796., 596.))
    );
    assert_eq!(
        r.requested_state.size,
        Some(Vec2::new(3000., 2000.)),
        "запрошенный размер цел"
    );
}

#[test]
fn fit_restored_off_keeps_soft_clamp() {
    let rig = rig([800., 600.]);
    show_fit(&rig, false, vec![]);
    restore(&rig, [700., 500.], [300., 200.]);
    let r = show_fit(&rig, false, vec![]);
    assert!(r.rect.right() > 800., "окно по-прежнему частично за краем");
    assert_eq!(r.rect.left(), 800. - 4. - 96.);
}

#[test]
fn fit_restored_stops_after_user_moves_window() {
    let rig = rig([800., 600.]);
    show_fit(&rig, true, vec![]);
    restore(&rig, [700., 500.], [300., 200.]);
    let r = show_fit(&rig, true, vec![]);
    let grab = r.rect.min + Vec2::new(50., 10.);
    show_fit(&rig, true, ev::press(grab, Modifiers::NONE));
    show_fit(
        &rig,
        true,
        vec![Event::PointerMoved(grab + Vec2::new(-20., -20.))],
    );
    let end = show_fit(&rig, true, release(grab + Vec2::new(-20., -20.)));
    assert!(end.layout_changed);
    assert_eq!(end.rect.min, r.rect.min - Vec2::splat(20.));
    assert_eq!(end.requested_state.pos, Some(end.rect.min));
    // Дальше обычный кламп, без подгонки.
    restore_free(&rig);
}

#[test]
fn fit_restored_window_does_not_jump_when_one_edge_is_dragged() {
    let rig = rig([800., 600.]);
    show_fit(&rig, true, vec![]);
    restore(&rig, [700., 500.], [300., 200.]);
    let start = show_fit(&rig, true, vec![]).rect;
    let edge = Pos2::new(start.right(), start.center().y);
    show_fit(&rig, true, ev::press(edge, Modifiers::NONE));
    let to = edge - Vec2::new(40., 0.);
    show_fit(&rig, true, vec![Event::PointerMoved(to)]);
    show_fit(&rig, true, release(to));
    let end = show_fit(&rig, true, vec![]).rect;
    assert_eq!(end.min, start.min);
    assert_eq!(end.width(), start.width() - 40.);
}

/// Метка снята: сдвигаем позицию записью состояния без `set_state`-метки
/// нельзя, поэтому проверяем лишь, что следующий кадр не прыгает.
fn restore_free(rig: &Rig) {
    let a = show_fit(rig, true, vec![]);
    let b = show_fit(rig, true, vec![]);
    assert_eq!(a.rect, b.rect);
}

#[test]
fn fit_restored_requests_no_repaint_when_idle() {
    let rig = rig([800., 600.]);
    show_fit(&rig, true, vec![]);
    restore(&rig, [700., 500.], [300., 200.]);
    for _ in 0..4 {
        show_fit(&rig, true, vec![]);
    }
    let mut delay = None;
    let out = rig.frame(vec![], |ui| {
        WindowPanel::new("fit")
            .fit_restored(true)
            .show(ui.ctx(), |_| {});
    });
    delay.get_or_insert(out.repaint_delay());
    assert!(
        delay.unwrap() >= std::time::Duration::from_secs(1),
        "простой без перерисовок: {delay:?}"
    );
}
