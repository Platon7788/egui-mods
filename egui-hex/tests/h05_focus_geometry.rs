//! Фокус/курсор/контур выделения: линии внутри своих ячеек (`Inside`),
//! цифры под курсором — свой цвет `cursor_text`.

mod common;

use common::{Rig, key, text};
use egui::epaint::{RectShape, StrokeKind};
use egui::{Color32, Key, Modifiers, Rect, Shape, Vec2};
use egui_hex::HexState;

fn stroke_outer(r: &RectShape) -> Rect {
    let w = r.stroke.width;
    match r.stroke_kind {
        StrokeKind::Inside => r.rect,
        StrokeKind::Middle => r.rect.expand(w * 0.5),
        StrokeKind::Outside => r.rect.expand(w),
    }
}

fn path_outer(points: &[egui::Pos2], w: f32) -> Rect {
    Rect::from_points(points).expand(w * 0.5)
}

fn focused(source: &[u8], theme_tweak: impl FnOnce(&mut Rig)) -> (Rig, HexState) {
    let mut rig = Rig::new(Vec2::new(900.0, 400.0));
    theme_tweak(&mut rig);
    let mut state = HexState::new();
    rig.frame(&source, &mut state, vec![]);
    rig.focus(&source, &mut state);
    state.set_cursor_offset(0);
    (rig, state)
}

#[test]
fn edit_caret_is_one_pixel_inside_the_cell() {
    let source = vec![0x12u8; 256];
    let (rig, mut state) = focused(&source, |_| {});
    let out = rig.frame(&source, &mut state, key(Key::F2, Modifiers::NONE));
    assert!(state.is_editing());
    let g = state.geometry().unwrap().clone();
    let (first, frac) = state.drawn_scroll();
    let cell = g.cell_rect(g.row_y(first, frac, 0), 0);
    let accent = rig.theme.accent;
    let carets: Vec<_> = out
        .rects()
        .into_iter()
        .filter(|r| r.stroke.color == accent && r.stroke.width > 0.0 && r.rect.height() < 100.0)
        .collect();
    assert!(!carets.is_empty(), "каретка правки нарисована");
    for c in carets {
        assert_eq!(c.stroke_kind, StrokeKind::Inside, "{c:?}");
        assert_eq!(c.stroke.width, 1.0);
        assert!(
            cell.expand(0.01).contains_rect(stroke_outer(&c)),
            "каретка {c:?} вышла за ячейку {cell:?}"
        );
    }
}

#[test]
fn selection_outline_stays_inside_the_cells() {
    let source = vec![0x12u8; 512];
    let (rig, mut state) = focused(&source, |_| {});
    state.select_offsets(3..40);
    let out = rig.frame(&source, &mut state, vec![]);
    let g = state.geometry().unwrap().clone();
    let color = rig.theme.selection_outline;
    let body = g.body.expand(0.01);
    let mut seen = 0;
    for s in out.flat() {
        match s {
            Shape::Rect(r) if r.stroke.color == color && r.stroke.width > 0.0 => {
                seen += 1;
                assert_eq!(r.stroke_kind, StrokeKind::Inside, "{r:?}");
                assert!(body.contains_rect(stroke_outer(&r)), "{r:?}");
            }
            Shape::Path(p) if p.stroke.color == egui::epaint::ColorMode::Solid(color) => {
                seen += 1;
                assert!(
                    body.contains_rect(path_outer(&p.points, p.stroke.width.max(0.0))),
                    "контур вышел из тела"
                );
            }
            Shape::LineSegment { points, stroke } if stroke.color == color => {
                seen += 1;
                assert!(body.contains_rect(path_outer(&points, stroke.width)));
            }
            _ => {}
        }
    }
    assert!(seen > 0, "контур выделения нарисован");
}

#[test]
fn digits_under_the_cursor_use_cursor_text_color() {
    let source = vec![0x12u8; 256];
    let marker = Color32::from_rgb(1, 2, 3);
    let (rig, mut state) = focused(&source, |r| r.theme.cursor_text = marker);
    let out = rig.frame(&source, &mut state, vec![]);
    let marked = out
        .flat()
        .into_iter()
        .filter(|s| matches!(s, Shape::Text(t) if t.override_text_color == Some(marker)))
        .count();
    assert_eq!(marked, 1, "ровно одна ячейка под курсором");
    // Во время правки — акцент, не cursor_text.
    rig.frame(&source, &mut state, key(Key::F2, Modifiers::NONE));
    let out = rig.frame(&source, &mut state, text("A"));
    let marked = out
        .flat()
        .into_iter()
        .filter(|s| matches!(s, Shape::Text(t) if t.override_text_color == Some(marker)))
        .count();
    assert_eq!(marked, 0, "при правке cursor_text не используется");
}
