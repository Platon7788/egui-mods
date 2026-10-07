//! Resize-хэндлы: таблица граней/углов, их зоны и чистый пересчёт
//! прямоугольника от начала тяги.

use egui::{CursorIcon, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::geom::max_visible;
use crate::theme::Palette;
use crate::{RESIZE_HANDLE, TITLE_H, VIEWPORT_MARGIN};

/// Какие грани двигает хэндл. Угол — две грани.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Edges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl Edges {
    const fn new(left: bool, right: bool, top: bool, bottom: bool) -> Self {
        Self {
            left,
            right,
            top,
            bottom,
        }
    }
    fn horizontal(self) -> bool {
        self.left || self.right
    }
    fn vertical(self) -> bool {
        self.top || self.bottom
    }
    fn is_corner(self) -> bool {
        self.horizontal() && self.vertical()
    }
}

struct Handle {
    /// Часть id хэндла: `id.with(("resize", name))`.
    name: &'static str,
    edges: Edges,
    cursor: CursorIcon,
}

/// Зоны не пересекаются: грани уступают углам `corner_gap` px на концах
/// (при фиксированной оси углов нет и уступать некому).
const HANDLES: [Handle; 8] = [
    Handle {
        name: "nw",
        edges: Edges::new(true, false, true, false),
        cursor: CursorIcon::ResizeNwSe,
    },
    Handle {
        name: "ne",
        edges: Edges::new(false, true, true, false),
        cursor: CursorIcon::ResizeNeSw,
    },
    Handle {
        name: "sw",
        edges: Edges::new(true, false, false, true),
        cursor: CursorIcon::ResizeNeSw,
    },
    Handle {
        name: "se",
        edges: Edges::new(false, true, false, true),
        cursor: CursorIcon::ResizeNwSe,
    },
    Handle {
        name: "l",
        edges: Edges::new(true, false, false, false),
        cursor: CursorIcon::ResizeHorizontal,
    },
    Handle {
        name: "r",
        edges: Edges::new(false, true, false, false),
        cursor: CursorIcon::ResizeHorizontal,
    },
    Handle {
        name: "t",
        edges: Edges::new(false, false, true, false),
        cursor: CursorIcon::ResizeVertical,
    },
    Handle {
        name: "b",
        edges: Edges::new(false, false, false, true),
        cursor: CursorIcon::ResizeVertical,
    },
];

/// ID допустимых handles: общий порядок для preflight и регистрации Ui.
pub(crate) fn candidates(
    id: Id,
    fixed_x: bool,
    fixed_y: bool,
) -> impl Iterator<Item = (Id, Edges)> {
    HANDLES
        .iter()
        .filter(move |h| !(h.edges.horizontal() && fixed_x || h.edges.vertical() && fixed_y))
        .map(move |h| (id.with(("resize", h.name)), h.edges))
}

/// Зона хэндла. Снаружи окна — 3 px; внутрь — [`RESIZE_HANDLE`] у углов,
/// 3 px у граней (верхняя — 2 px: она лежит на title bar-е, за который
/// окно таскают). Боковые грани не заходят на title bar.
fn handle_rect(e: Edges, rect: Rect, corner_gap: f32) -> Rect {
    let inward = if e.is_corner() { RESIZE_HANDLE } else { 3.0 };
    let (x0, x1) = if e.left {
        (rect.left() - 3.0, rect.left() + inward)
    } else if e.right {
        (rect.right() - inward, rect.right() + 3.0)
    } else {
        let a = rect.left() + corner_gap;
        (a, (rect.right() - corner_gap).max(a + 1.0))
    };
    let (y0, y1) = if e.top {
        (
            rect.top() - 3.0,
            rect.top() + if e.is_corner() { inward } else { 2.0 },
        )
    } else if e.bottom {
        (rect.bottom() - inward, rect.bottom() + 3.0)
    } else {
        let a = rect.top() + TITLE_H;
        (a, (rect.bottom() - corner_gap).max(a + 1.0))
    };
    Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1))
}

/// Ввод с хэндлов за кадр.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ResizeInput {
    /// Какие грани тянут и полный сдвиг указателя от нажатия.
    pub active: Option<(Edges, Vec2)>,
    /// Тягу начали в этом кадре.
    pub started: bool,
    /// Тягу закончили в этом кадре.
    pub stopped: bool,
    /// Double-click по SE-углу — вернуть `default_size`.
    pub reset: bool,
}

/// Зарегистрировать хэндлы свободных осей и нарисовать штриховку SE-угла.
/// Ось с `min == max` (или высота при `auto_height`) не получает ни
/// хэндла, ни курсора.
pub(crate) fn interact(
    ui: &Ui,
    id: Id,
    rect: Rect,
    pal: &Palette,
    fixed_x: bool,
    fixed_y: bool,
) -> ResizeInput {
    let mut out = ResizeInput::default();
    let corner_gap = if fixed_x || fixed_y {
        0.0
    } else {
        RESIZE_HANDLE
    };
    for h in &HANDLES {
        if (h.edges.horizontal() && fixed_x) || (h.edges.vertical() && fixed_y) {
            continue;
        }
        let is_grip = h.name == "se";
        // Не `Sense::drag()`: он делает хэндл фокусируемым, и Tab
        // останавливался бы на невидимых полосках.
        let sense = if is_grip {
            Sense::CLICK | Sense::DRAG
        } else {
            Sense::DRAG
        };
        let zone = handle_rect(h.edges, rect, corner_gap);
        let r = ui.interact(zone, id.with(("resize", h.name)), sense);
        if r.hovered() || r.dragged() {
            ui.ctx().set_cursor_icon(h.cursor);
        }
        out.started |= r.drag_started_by(egui::PointerButton::Primary);
        out.stopped |= r.drag_stopped_by(egui::PointerButton::Primary);
        if r.dragged_by(egui::PointerButton::Primary) {
            out.active = Some((h.edges, r.total_drag_delta().unwrap_or_default()));
        }
        if is_grip {
            out.reset |= r.double_clicked();
            let color = if r.hovered() {
                pal.resize_grip_hover
            } else {
                pal.resize_grip
            };
            let (cx, cy) = (rect.right() - 2.0, rect.bottom() - 2.0);
            for i in 0..3 {
                let off = i as f32 * 3.0;
                ui.painter().line_segment(
                    [Pos2::new(cx - off, cy), Pos2::new(cx, cy - off)],
                    Stroke::new(1.0, color),
                );
            }
        }
    }
    out
}

/// Одна ось: длина под min/max и под экран (экран сильнее min — как при
/// отрисовке).
fn fit_axis(len: f32, min: f32, max: f32, screen: f32) -> f32 {
    len.max(min).min(max).min(screen)
}

/// Прямоугольник после тяги `edges` на `delta` от `start` — прямоугольника
/// на момент нажатия. Считается от начала, а не накоплением за кадры,
/// поэтому упёршись в min/max/край и вернувшись, грань снова под курсором.
/// Противоположная грань — якорь. `snap` двигает только тянущиеся грани.
pub(crate) fn resize_rect(
    start: Rect,
    e: Edges,
    delta: Vec2,
    min: Vec2,
    max: Option<Vec2>,
    bounds: Rect,
    snap: impl FnOnce(Rect) -> Rect,
) -> Rect {
    let mut r = start;
    if e.left {
        r.min.x += delta.x;
    } else if e.right {
        r.max.x += delta.x;
    }
    if e.top {
        r.min.y += delta.y;
    } else if e.bottom {
        r.max.y += delta.y;
    }
    r = snap(r);
    let screen = max_visible(bounds);
    let max = max.unwrap_or(Vec2::INFINITY);
    if e.horizontal() {
        let w = fit_axis(r.width(), min.x, max.x, screen.x);
        if e.left {
            r.min.x = r.max.x - w;
        } else {
            r.max.x = r.min.x + w;
        }
    }
    if e.vertical() {
        let mut h = fit_axis(r.height(), min.y, max.y, screen.y);
        if e.top {
            // Верх не выше экрана: иначе кламп позиции сдвинул бы окно и
            // нижняя грань «поехала» бы.
            let top_limit = bounds.top() + VIEWPORT_MARGIN;
            h = h.min((r.max.y - top_limit).max(min.y));
            r.min.y = r.max.y - h;
        } else {
            r.max.y = r.min.y + h;
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Rect = Rect {
        min: Pos2::new(100.0, 100.0),
        max: Pos2::new(400.0, 300.0),
    };

    fn vp() -> Rect {
        Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))
    }

    fn run(e: Edges, d: Vec2) -> Rect {
        resize_rect(
            START,
            e,
            d,
            Vec2::new(200.0, 100.0),
            Some(Vec2::new(500.0, 400.0)),
            vp(),
            |r| r,
        )
    }

    #[test]
    fn every_handle_is_distinct_and_edges_match_name() {
        for h in &HANDLES {
            let e = h.edges;
            assert_eq!(h.name.contains('n') || h.name == "t", e.top, "{}", h.name);
            assert_eq!(
                h.name.contains('s') || h.name == "b",
                e.bottom,
                "{}",
                h.name
            );
            assert_eq!(h.name.contains('w') || h.name == "l", e.left, "{}", h.name);
            assert_eq!(h.name.contains('e') || h.name == "r", e.right, "{}", h.name);
        }
    }

    #[test]
    fn resize_from_start_returns_edge_under_cursor_after_hitting_min() {
        let l = Edges::new(true, false, false, false);
        // Далеко за минимум: ширина 200, правая грань на месте.
        let r = run(l, Vec2::new(250.0, 0.0));
        assert_eq!((r.left(), r.right()), (200.0, 400.0));
        // Назад: грань ровно под курсором (100 + 50).
        let r = run(l, Vec2::new(50.0, 0.0));
        assert_eq!(r.left(), 150.0);
    }

    #[test]
    fn corners_anchor_opposite_corner_and_respect_max() {
        let nw = run(
            Edges::new(true, false, true, false),
            Vec2::new(-500.0, -50.0),
        );
        assert_eq!(nw.max, START.max, "NW: якорь — SE-угол");
        assert_eq!(nw.width(), 500.0, "max_size.x");
        let ne = run(Edges::new(false, true, true, false), Vec2::new(40.0, 30.0));
        assert_eq!((ne.left(), ne.bottom()), (100.0, 300.0));
        assert_eq!((ne.right(), ne.top()), (440.0, 130.0));
        let sw = run(
            Edges::new(true, false, false, true),
            Vec2::new(-20.0, 500.0),
        );
        assert_eq!((sw.right(), sw.top()), (400.0, 100.0));
        assert_eq!(sw.height(), 400.0, "max_size.y");
    }

    #[test]
    fn top_edge_stops_at_screen_top_keeping_bottom() {
        let r = run(
            Edges::new(false, false, true, false),
            Vec2::new(0.0, -300.0),
        );
        assert_eq!(r.top(), VIEWPORT_MARGIN);
        assert_eq!(r.bottom(), START.bottom());
    }
}
