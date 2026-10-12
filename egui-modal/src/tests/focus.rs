//! Фокус — 1 px внутри формы виджета, ничего за её границей.

use super::chrome::{modal_theme, short_body, shot};
use super::*;
use egui::{Shape, Stroke, StrokeKind, Visuals};

const FOCUS: Color32 = Color32::from_rgb(1, 200, 3);

/// Прямоугольники кнопок фокус-диалога и фигуры последнего кадра.
fn focus_frame() -> (Rect, Rect, egui_test_rig::FrameOutput) {
    let ctx = Context::default();
    let mut theme = modal_theme();
    theme.focus_ring = Stroke::new(1.5, FOCUS);
    let mut open = true;
    let (mut cancel, mut danger) = (Rect::NOTHING, Rect::NOTHING);
    let mut out = None;
    for _ in 0..5 {
        out = Some(shot(&ctx, |ui| {
            let _ = Modal::decision("foc")
                .title("Т")
                .theme(&theme)
                .open(&mut open)
                .show(ui.ctx(), |ui, m| {
                    ui.label("тело");
                    m.footer(
                        ui,
                        |ui, s| cancel = s.button(ui, "Отмена", ButtonKind::Default).cancel().rect,
                        |ui, s| {
                            danger = s.button(ui, "Удалить", ButtonKind::Danger).primary().rect;
                        },
                    );
                });
        }));
    }
    (cancel, danger, out.unwrap())
}

#[test]
fn focused_button_ring_is_one_px_inside() {
    let (cancel, _danger, out) = focus_frame();
    let mut rings = Vec::new();
    for s in out.flat() {
        if let Shape::Rect(r) = s
            && r.stroke.color == FOCUS
        {
            assert_eq!(r.stroke_kind, StrokeKind::Inside, "кольцо только Inside");
            assert_eq!(r.stroke.width, 1.0, "ширина кольца 1 px");
            rings.push(r.rect);
        }
    }
    assert_eq!(
        rings,
        vec![cancel],
        "кольцо ровно на сфокусированной кнопке"
    );
}

#[test]
fn button_shapes_never_leave_the_button_rect() {
    let (cancel, danger, out) = focus_frame();
    for s in out.flat() {
        let Shape::Rect(r) = s else { continue };
        for b in [cancel, danger] {
            // Фигуры кнопки: пересекают её и не карточка/подложка.
            if b.contains(r.rect.center()) && r.rect.width() < 200.0 {
                let outer = match r.stroke_kind {
                    StrokeKind::Outside => r.rect.expand(r.stroke.width),
                    _ => r.rect,
                };
                assert!(
                    b.expand(0.01).contains_rect(outer),
                    "фигура вылезла за кнопку: {r:?} vs {b:?}"
                );
            }
        }
    }
}

#[test]
fn focused_close_cross_has_inside_ring_in_both_headers() {
    for window in [false, true] {
        let ctx = Context::default();
        let mut theme = modal_theme();
        theme.focus_ring = Stroke::new(1.0, FOCUS);
        let mut open = true;
        let mut out = None;
        for i in 0..6 {
            out = Some(shot(&ctx, |ui| {
                if i == 3 {
                    ui.memory_mut(|m| m.request_focus(Modal::close_button_id("cc")));
                }
                let _ = Modal::new("cc")
                    .title("Т")
                    .close_button(true)
                    .initial_focus(InitialFocus::None)
                    .window_header(window)
                    .theme(&theme)
                    .open(&mut open)
                    .show(ui.ctx(), short_body);
            }));
        }
        let cross = Modal::close_button_rect(&ctx, "cc").unwrap();
        let ring = out.unwrap().flat().into_iter().find_map(|s| match s {
            Shape::Rect(r) if r.stroke.color == FOCUS => Some(r),
            _ => None,
        });
        let ring = ring.unwrap_or_else(|| panic!("кольца нет (window={window})"));
        assert_eq!(ring.rect, cross);
        assert_eq!(ring.stroke_kind, StrokeKind::Inside);
        assert_eq!(ring.stroke.width, 1.0);
    }
}

#[test]
fn default_focus_ring_is_one_px() {
    assert_eq!(
        ModalTheme::from_visuals(&Visuals::dark()).focus_ring.width,
        1.0
    );
}
