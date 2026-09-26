//! Миникарта всей хранимой истории: активность потоков по столбцам
//! (доля потоков с зоной глубины 0 в столбце) и рамка текущего окна.
//! Клик и перетаскивание ставят центр окна под курсор.
//!
//! Активность считается LOD-проходом глубины 0 (`Lane::skip_until`) —
//! `O(потоки × ширина)` — и только при смене поколения захвата или
//! ширины, не чаще `ProfConfig::stats_throttle_ms`.

use std::sync::Arc;

use egui::epaint::Mesh;
use egui::{Id, Rect, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, WidgetType, pos2};
use prof_core::{Capture, TimeRange};

use crate::config::ProfConfig;
use crate::events::ProfEvents;
use crate::state::{ProfState, take_mesh};
use crate::theme::ProfTheme;
use crate::timeline::Xf;

#[derive(Debug, Default)]
pub(crate) struct Minimap {
    cols: Vec<f32>,
    key: Option<(u64, u32)>,
    last: f64,
    mesh: Option<Arc<Mesh>>,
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
        let now = cap.end_ns();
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
                for c in c0.max(if last_col == usize::MAX {
                    0
                } else {
                    last_col + 1
                })..c1
                {
                    self.cols[c] += 1.0;
                    last_col = c;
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
        WidgetInfo::labeled(WidgetType::Other, true, theme.strings.a11y_minimap.as_ref())
    });
    let full = TimeRange::new(cap.start_ns(), cap.end_ns().max(cap.start_ns() + 1));
    let xf = Xf::new(rect, full.start_ns as f64, full.len() as f64);

    let key = (cap.generation(), rect.width().to_bits());
    let throttle = f64::from(cfg.stats_throttle_ms) / 1000.0;
    let mm = &mut st.minimap;
    if mm.key != Some(key) {
        if mm.key.is_none() || st.now_time - mm.last >= throttle {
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

    // Навигация: центр окна — под курсор (начало жеста — в историю).
    if resp.clicked() || resp.drag_started() {
        st.remember();
    }
    if (resp.clicked() || resp.dragged())
        && let Some(p) = resp.interact_pointer_pos()
    {
        let t = xf.t(p.x.clamp(rect.left(), rect.right()));
        st.start_ns = t - st.span_ns / 2.0;
        st.follow = false;
        ev.window_changed = Some(st.window());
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

    let x0 = xf.xf(st.start_ns).max(rect.left());
    let x1 = xf.xf(st.start_ns + st.span_ns).min(rect.right());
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
}
