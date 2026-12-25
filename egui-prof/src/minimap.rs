//! Миникарта всей хранимой истории: активность потоков по столбцам
//! (доля потоков с зоной глубины 0 в столбце) и рамка текущего окна —
//! «brush»: тело рамки тянется (сдвиг окна), края растягиваются (длина
//! окна, другой край стоит), клик вне рамки ведёт окно туда
//! анимированно, перетаскивание вне рамки ставит центр окна под курсор.
//! Колесо над миникартой — масштаб окна таймлайна (к курсору, если он в
//! рамке, иначе к середине окна), Shift+колесо — сдвиг; двойной клик —
//! вся история.
//!
//! Активность считается LOD-проходом глубины 0 (`Lane::skip_until`) —
//! `O(потоки × ширина)` — и только при смене поколения захвата или
//! ширины, не чаще `ProfConfig::stats_throttle_ms`.

use std::sync::Arc;

use egui::epaint::Mesh;
use egui::{CursorIcon, Id, Rect, Role, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, pos2};
use prof_core::{Capture, TimeRange};

use crate::camera::{Wheel, consume_scroll};
use crate::config::ProfConfig;
use crate::events::ProfEvents;
use crate::state::{ProfState, take_mesh};
use crate::theme::ProfTheme;
use crate::timeline::Xf;

/// Ширина захвата края рамки, px.
const EDGE_GRAB: f32 = 5.0;

/// Что тянут в миникарте.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Grab {
    /// Тело рамки: `(момент под курсором − начало окна)` при нажатии.
    Body(f64),
    /// Левый край (правый стоит).
    Left,
    /// Правый край (левый стоит).
    Right,
    /// Вне рамки: центр окна под курсор.
    Center,
}

#[derive(Debug, Default)]
pub(crate) struct Minimap {
    cols: Vec<f32>,
    key: Option<(u64, u32)>,
    last: f64,
    mesh: Option<Arc<Mesh>>,
    grab: Option<Grab>,
}

impl Minimap {
    pub fn invalidate(&mut self) {
        self.key = None;
        self.last = f64::NEG_INFINITY;
    }

    fn rebuild(&mut self, cap: &Capture, full: TimeRange, width: f32) {
        let n = (width.floor() as usize).max(1);
        self.cols.clear();
        self.cols.resize(n, 0.0);
        let xf = Xf::new(
            Rect::from_min_max(pos2(0.0, 0.0), pos2(n as f32, 1.0)),
            full.start_ns as f64,
            full.len().max(1) as f64,
        );
        let now = cap.last_event_ns();
        let mut lanes = 0usize;
        for lane in cap.lanes() {
            let zones = lane.zones(0);
            if zones.is_empty() {
                continue;
            }
            lanes += 1;
            let r = lane.zone_range(0, full);
            let mut i = r.start;
            let mut last_col = usize::MAX;
            while i < r.end {
                let z = &zones[i];
                let c0 = xf.x(z.start_ns).floor().max(0.0) as usize;
                let x1 = xf.x(z.end_or(now));
                let c1 = (x1.ceil().max(1.0) as usize).min(n);
                let start = c0.max(if last_col == usize::MAX {
                    0
                } else {
                    last_col + 1
                });
                if start < c1 {
                    for v in &mut self.cols[start..c1] {
                        *v += 1.0;
                    }
                    last_col = c1 - 1;
                }
                // Следующая зона, кончающаяся правее этого столбца.
                let next_t = xf.t_ceil(x1.floor() + 1.0);
                i = lane.skip_until(0, i + 1, next_t).max(i + 1);
            }
        }
        if lanes > 0 {
            let k = 1.0 / lanes as f32;
            for c in &mut self.cols {
                *c = (*c * k).min(1.0);
            }
        }
    }
}

pub(crate) fn show(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
    ev: &mut ProfEvents,
) {
    st.minimap_rect = rect;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme.minimap_bg);
    if rect.width() < 4.0 || rect.height() < 4.0 || cap.is_empty() {
        return;
    }
    let resp = ui.interact(rect, id.with("minimap"), Sense::click_and_drag());
    resp.widget_info(|| {
        WidgetInfo::labeled(Role::Canvas, true, theme.strings.a11y_minimap.as_ref())
    });
    let full = TimeRange::new(cap.start_ns(), cap.end_ns().max(cap.start_ns() + 1));
    let xf = Xf::new(rect, full.start_ns as f64, full.len() as f64);

    let key = (cap.generation(), rect.width().to_bits());
    let throttle = f64::from(cfg.stats_throttle_ms) / 1000.0;
    let mm = &mut st.minimap;
    if mm.key != Some(key) {
        // Допуск — `state::WAKE_SLACK` (дрожание таймера).
        if mm.key.is_none() || st.now_time - mm.last >= throttle - crate::state::WAKE_SLACK {
            mm.rebuild(cap, full, rect.width());
            mm.key = Some(key);
            mm.last = st.now_time;
            st.debug.minimap_rebuilds += 1;
        } else {
            let wait = throttle - (st.now_time - mm.last);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(wait.max(0.0)));
        }
    }

    // ── Рамка окна (brush) ──────────────────────────────────────────────
    let (ws, wl) = (st.cam.start, st.cam.span);
    let (bx0, bx1) = (xf.xf(ws), xf.xf(ws + wl));
    let edges = bx1 - bx0 >= 3.0 * EDGE_GRAB;
    let grab_at = |x: f32| -> Grab {
        if edges && (x - bx0).abs() <= EDGE_GRAB {
            Grab::Left
        } else if edges && (x - bx1).abs() <= EDGE_GRAB {
            Grab::Right
        } else if x >= bx0 && x <= bx1 {
            Grab::Body(xf.t(x) - ws)
        } else {
            Grab::Center
        }
    };
    if let Some(p) = resp.hover_pos() {
        let icon = match st.minimap.grab.unwrap_or_else(|| grab_at(p.x)) {
            Grab::Left | Grab::Right => CursorIcon::ResizeHorizontal,
            Grab::Body(_) if resp.dragged() => CursorIcon::Grabbing,
            Grab::Body(_) => CursorIcon::Grab,
            Grab::Center => CursorIcon::PointingHand,
        };
        ui.ctx().set_cursor_icon(icon);
    }
    let p = st.cam_params;
    let min_span = st.cam.min_span;
    let mut moved = false;
    if resp.drag_started()
        && let Some(o) = ui
            .input(|i| i.pointer.press_origin())
            .or_else(|| resp.interact_pointer_pos())
    {
        // Начало жеста — в историю окон.
        st.remember();
        st.minimap.grab = Some(grab_at(o.x));
    }
    if resp.dragged()
        && let (Some(g), Some(pos)) = (st.minimap.grab, resp.interact_pointer_pos())
    {
        let t = xf.t(pos.x.clamp(rect.left(), rect.right()));
        let (gs, gl) = st.cam.goal();
        match g {
            Grab::Body(off) => st.set_start(t - off),
            Grab::Center => st.set_start(t - gl / 2.0),
            Grab::Left => {
                let end = gs + gl;
                let a = t.min(end - min_span);
                st.cam.set(a, end - a);
                st.detach();
            }
            Grab::Right => {
                let b = t.max(gs + min_span);
                st.cam.set(gs, b - gs);
                st.detach();
            }
        }
        moved = true;
    }
    if resp.drag_stopped() {
        st.minimap.grab = None;
    }
    if resp.clicked()
        && let Some(pos) = resp.interact_pointer_pos()
        && grab_at(pos.x) == Grab::Center
    {
        // Клик вне рамки — окно туда, анимированно.
        let t = xf.t(pos.x.clamp(rect.left(), rect.right()));
        let gl = st.cam.goal().1;
        st.remember();
        st.cam.fit_exact(t - gl / 2.0, gl, true, &p);
        st.detach();
        moved = true;
    }
    if resp.double_clicked() {
        st.fit(cap.start_ns(), cap.end_ns(), 0.0, cfg);
        moved = true;
    }
    if resp.contains_pointer() {
        let w = Wheel::read(ui);
        if w.any() {
            consume_scroll(ui);
            // Масштаб окна: к моменту под курсором, если он в рамке.
            let frac = resp
                .hover_pos()
                .map(|q| xf.t(q.x))
                .filter(|&t| t >= ws && t <= ws + wl)
                .map_or(0.5, |t| (t - ws) / wl);
            let factor =
                (-f64::from(w.plain_y) * f64::from(cfg.wheel_zoom_speed)).exp() * w.ctrl_factor();
            if (factor - 1.0).abs() > 1e-9 || w.pan_x != 0.0 {
                // Серия шагов колеса — одна запись истории окон.
                st.nav_step(cfg);
            }
            if (factor - 1.0).abs() > 1e-9 {
                st.zoom_at_frac(factor, frac);
                moved = true;
            }
            if w.pan_x != 0.0 {
                // Как на таймлайне: содержимое таймлайна едет на столько же px.
                let bw = f64::from(st.body_rect.width().max(1.0));
                let d = -f64::from(w.pan_x) / bw * st.cam.span;
                st.pan(d, w.pan_animated());
                moved = true;
            }
        }
    }
    if moved {
        st.window_init = true;
        ev.window_changed = Some(st.window_target());
    }

    let mm = &mut st.minimap;
    let mut mesh_arc = mm.mesh.take().unwrap_or_default();
    {
        let mesh = take_mesh(&mut mesh_arc);
        let h = rect.height() - 2.0;
        let scale = rect.width() / mm.cols.len().max(1) as f32;
        for (c, &a) in mm.cols.iter().enumerate() {
            if a <= 0.0 {
                continue;
            }
            let x = rect.left() + c as f32 * scale;
            let top = rect.bottom() - 1.0 - (a * h).max(1.0);
            mesh.add_colored_rect(
                Rect::from_min_max(pos2(x, top), pos2(x + scale.max(1.0), rect.bottom() - 1.0)),
                theme.minimap_activity,
            );
        }
    }
    painter.add(Shape::mesh(Arc::clone(&mesh_arc)));
    mm.mesh = Some(mesh_arc);

    let x0 = xf.xf(st.cam.start).max(rect.left());
    let x1 = xf.xf(st.cam.start + st.cam.span).min(rect.right());
    let w = Rect::from_min_max(
        pos2(x0.min(x1 - 2.0), rect.top()),
        pos2(x1.max(x0 + 2.0), rect.bottom()),
    );
    painter.rect_filled(w, 0.0, theme.minimap_window);
    painter.rect_stroke(
        w,
        0.0,
        Stroke::new(1.0, theme.minimap_window_stroke),
        StrokeKind::Inside,
    );
    // Выделенный диапазон времени и общий курсор времени.
    if let Some(r) = st.selection {
        let (a, b) = (
            xf.x(r.start_ns).max(rect.left()),
            xf.x(r.end_ns).min(rect.right()),
        );
        if b >= a {
            let band = Rect::from_x_y_ranges(a..=b.max(a + 1.0), rect.y_range());
            painter.rect_filled(band, 0.0, theme.selection_fill);
            painter.vline(a, rect.y_range(), Stroke::new(1.0, theme.selection_edge));
            painter.vline(b, rect.y_range(), Stroke::new(1.0, theme.selection_edge));
        }
    }
    if let Some(t) = st.hover_time {
        let x = xf.xf(t);
        if rect.x_range().contains(x) {
            painter.vline(x, rect.y_range(), Stroke::new(1.0, theme.cursor_line));
        }
    }
    // Ручки краёв рамки (если рамка не слишком узкая).
    if w.width() >= 3.0 * EDGE_GRAB {
        let hh = (rect.height() * 0.5).max(4.0);
        for x in [w.left() + 1.5, w.right() - 1.5] {
            painter.rect_filled(
                Rect::from_center_size(pos2(x, rect.center().y), egui::vec2(3.0, hh)),
                1.0,
                theme.minimap_handle,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Миникарта доходит до аннотации из будущего, но активность открытой
    /// зоны кончается последним событием.
    #[test]
    fn open_zone_does_not_fill_the_map_up_to_a_future_annotation() {
        use prof_core::LocationId;
        const MS: u64 = 1_000_000;
        let mut w = prof_core::format::BlockWriter::new();
        w.begin(Vec::new(), 1, 0, 0);
        w.zone_begin(0, LocationId::from_raw(1));
        w.zone_begin(499 * MS, LocationId::from_raw(2));
        w.zone_end(500 * MS, false);
        w.annotation(500 * MS, 100_000 * MS, None, "план");
        let mut cap = Capture::new();
        cap.ingest_block(&w.finish());
        let mut map = Minimap::default();
        map.rebuild(&cap, cap.time_range(), 100.0);
        assert!(map.cols[0] > 0.0, "зона видна");
        assert!(map.cols[1..].iter().all(|&c| c == 0.0), "{:?}", map.cols);
    }
}
