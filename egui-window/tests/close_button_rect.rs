//! `WindowPanel::close_button_rect` (заявка VectRE ADOPT-1 №3): прямоугольник
//! крестика по итогам последнего кадра, как `Modal::close_button_rect`.

use egui::{Modifiers, Rect, Shape};
use egui_test_rig::{FrameOutput, Rig, ev};
use egui_window::WindowPanel;

fn rig() -> Rig {
    Rig::new([800., 600.]).dt(1.0).warmed_up()
}

fn frame(rig: &Rig, open: &mut bool, events: Vec<egui::Event>, closable: bool) -> FrameOutput {
    rig.frame(events, |ui| {
        WindowPanel::new("w")
            .default_pos([100., 80.])
            .default_size([300., 200.])
            .closable(closable)
            .open(open)
            .show(ui.ctx(), |_| {});
    })
}

/// Границы всех отрезков, целиком лежащих в `area`.
fn segments_bounds(out: &FrameOutput, area: Rect) -> Rect {
    let mut b = Rect::NOTHING;
    for s in out.flat() {
        if let Shape::LineSegment { points, .. } = s
            && points.iter().all(|p| area.contains(*p))
        {
            for p in points {
                b.extend_with(p);
            }
        }
    }
    b
}

#[test]
fn rect_matches_painted_cross_and_click_closes() {
    let rig = rig();
    let mut open = true;
    let mut out = frame(&rig, &mut open, vec![], true);
    for _ in 0..3 {
        out = frame(&rig, &mut open, vec![], true);
    }
    let r = WindowPanel::close_button_rect(rig.ctx(), "w").expect("крестик нарисован");
    let win = WindowPanel::drawn_rect(rig.ctx(), "w").unwrap();
    assert!(win.contains_rect(r));
    let bounds = segments_bounds(&out, r);
    assert!(bounds.is_positive(), "диагонали крестика внутри rect");
    assert!((bounds.center() - r.center()).length() < 1.0);
    rig.set_dt(0.05); // клик короче max_click_duration
    frame(
        &rig,
        &mut open,
        vec![egui::Event::PointerMoved(r.center())],
        true,
    );
    frame(
        &rig,
        &mut open,
        ev::press(r.center(), Modifiers::NONE),
        true,
    );
    frame(
        &rig,
        &mut open,
        ev::release(r.center(), Modifiers::NONE),
        true,
    );
    frame(&rig, &mut open, vec![], true);
    assert!(!open, "клик по центру публичного rect закрывает окно");
}

#[test]
fn rect_none_without_cross_and_unknown() {
    let rig = rig();
    let mut open = true;
    for _ in 0..3 {
        frame(&rig, &mut open, vec![], false);
    }
    assert_eq!(
        WindowPanel::close_button_rect(rig.ctx(), "w"),
        None,
        "closable(false)"
    );
    assert_eq!(WindowPanel::close_button_rect(rig.ctx(), "nope"), None);
}

#[test]
fn rect_none_when_hidden() {
    let rig = rig();
    let mut open = true;
    for _ in 0..3 {
        frame(&rig, &mut open, vec![], true);
    }
    assert!(WindowPanel::close_button_rect(rig.ctx(), "w").is_some());
    open = false;
    frame(&rig, &mut open, vec![], true);
    assert_eq!(
        WindowPanel::close_button_rect(rig.ctx(), "w"),
        None,
        "скрытое окно"
    );
}
