//! Полоса кадров: гистограмма длительностей кадров выбранного набора
//! (`Capture::main_frames` по умолчанию), LOD — максимум на столбец,
//! линия бюджета, клик выбирает кадр и подгоняет окно, перетаскивание —
//! диапазон кадров.

use std::fmt::Write as _;
use std::sync::Arc;

use egui::epaint::Mesh;
use egui::{
    Id, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, WidgetType, pos2,
};
use prof_core::{Capture, FrameSet, LocationId};

use crate::config::ProfConfig;
use crate::events::ProfEvents;
use crate::fmt::write_duration;
use crate::state::{ProfState, take_mesh};
use crate::theme::ProfTheme;
use crate::timeline::Xf;

/// Столбец полосы: кадры `[first, last]` (индексы в наборе) и самый
/// длинный из них.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Col {
    max: u64,
    worst: u32,
    first: u32,
    last: u32,
}

#[derive(Debug, Default)]
pub(crate) struct FrameBar {
    cols: Vec<Col>,
    /// Ключ столбцов: поколение, набор, ширина, число кадров.
    key: Option<(u64, LocationId, u32, usize)>,
    bar_w: f32,
    y_max: u64,
    mesh: Option<Arc<Mesh>>,
    drag_from: Option<usize>,
    /// Выбранный диапазон: номера кадров с начала записи.
    selected: Option<(u64, u64)>,
}

impl FrameBar {
    pub fn invalidate(&mut self) {
        self.key = None;
        self.selected = None;
        self.drag_from = None;
    }

    /// Отметить выбранные кадры `[a, b]` (номера с начала записи) — выбор
    /// кадра из другого вида («Память», churn по кадрам).
    pub fn select(&mut self, a: u64, b: u64) {
        self.selected = Some((a.min(b), a.max(b)));
    }

    fn rebuild(&mut self, fs: &FrameSet, width: f32, cfg: &ProfConfig) {
        self.cols.clear();
        let n = fs.len();
        if n == 0 {
            return;
        }
        // Длительность через `FrameSet::duration`: у разрывного набора
        // (`frame_start!`/`frame_end!`) отметок нет, есть интервалы.
        let dur = |i: usize| fs.duration(i).unwrap_or(0);
        let to32 = |i: usize| u32::try_from(i).unwrap_or(u32::MAX);
        let fit = (width / cfg.frame_bar_px).floor().max(1.0) as usize;
        if n <= fit {
            self.bar_w = cfg.frame_bar_px;
            for i in 0..n {
                self.cols.push(Col {
                    max: dur(i),
                    worst: to32(i),
                    first: to32(i),
                    last: to32(i),
                });
            }
        } else {
            // Сжатие: столбец на пиксель, кадры поровну.
            let cols = (width.floor() as usize).max(1);
            self.bar_w = width / cols as f32;
            for c in 0..cols {
                let a = c * n / cols;
                let b = ((c + 1) * n / cols).max(a + 1).min(n);
                let mut col = Col {
                    max: 0,
                    worst: to32(a),
                    first: to32(a),
                    last: to32(b - 1),
                };
                for i in a..b {
                    let d = dur(i);
                    if d > col.max {
                        col.max = d;
                        col.worst = to32(i);
                    }
                }
                self.cols.push(col);
            }
        }
        let budget = budget_ns(cfg);
        let max = self.cols.iter().map(|c| c.max).max().unwrap_or(0);
        self.y_max = max
            .clamp(
                budget + budget / 2,
                budget.saturating_mul(4).max(budget + budget / 2),
            )
            .max(1);
    }
}

fn budget_ns(cfg: &ProfConfig) -> u64 {
    (f64::from(cfg.frame_budget_ms) * 1e6).max(1.0) as u64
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
    st.frame_bar_rect = rect;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme.frame_bar_bg);
    if rect.width() < 4.0 || rect.height() < 4.0 {
        return;
    }
    let resp = ui.interact(rect, id.with("framebar"), Sense::click_and_drag());
    resp.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Other, true, theme.strings.a11y_frames.as_ref())
    });
    let Some(fs) = st.frames_of(cap) else { return };
    let key = (
        cap.generation(),
        fs.location(),
        rect.width().to_bits(),
        fs.len(),
    );
    if st.frames.key != Some(key) {
        st.frames.key = Some(key);
        st.frames.rebuild(fs, rect.width(), cfg);
        st.debug.frame_bar_rebuilds += 1;
    }
    if st.frames.cols.is_empty() {
        return;
    }
    let (y_max, bar_w, n_cols) = (st.frames.y_max, st.frames.bar_w, st.frames.cols.len());
    let inner = rect.shrink2(egui::vec2(0.0, 2.0));
    let y_of = |d: u64| -> f32 {
        let f = (d as f64 / y_max as f64).min(1.0) as f32;
        inner.bottom() - f * inner.height()
    };
    let budget = budget_ns(cfg);
    let x0 = rect.right() - n_cols as f32 * bar_w;
    let col_at = |x: f32| -> Option<usize> {
        let c = ((x - x0) / bar_w).floor();
        (c >= 0.0 && (c as usize) < n_cols).then_some(c as usize)
    };
    let hover_col = resp.hover_pos().and_then(|p| col_at(p.x));

    // Перетаскивание — диапазон кадров, клик — один кадр.
    let mut pick: Option<(usize, usize)> = None;
    {
        let fb = &mut st.frames;
        if resp.drag_started()
            && let Some(p) = ui
                .input(|i| i.pointer.press_origin())
                .or_else(|| resp.interact_pointer_pos())
        {
            fb.drag_from = col_at(p.x);
        }
        if let (Some(a), Some(p)) = (fb.drag_from, resp.interact_pointer_pos()) {
            let b = col_at(p.x.clamp(x0, rect.right() - 0.5)).unwrap_or(a);
            let (lo, hi) = (a.min(b), a.max(b));
            if resp.dragged() {
                fb.selected = Some((
                    fs.frame_number(fb.cols[lo].first as usize),
                    fs.frame_number(fb.cols[hi].last as usize),
                ));
            }
            if resp.drag_stopped() {
                fb.drag_from = None;
                pick = Some((lo, hi));
            }
        }
        if resp.clicked()
            && let Some(c) = hover_col
        {
            pick = Some((c, c));
        }
    }
    if let Some((lo, hi)) = pick {
        let cols = &st.frames.cols;
        let (first, last) = if lo == hi {
            let w = cols[lo].worst as usize;
            (w, w)
        } else {
            (cols[lo].first as usize, cols[hi].last as usize)
        };
        if let (Some(a), Some(b)) = (fs.frame(first), fs.frame(last)) {
            st.frames.selected = Some((fs.frame_number(first), fs.frame_number(last)));
            ev.frame_selected = Some(fs.frame_number(first));
            st.fit(a.start_ns, b.end_ns, 0.0, cfg);
            ev.window_changed = Some(st.window());
        }
    }

    // Отрисовка.
    let win = Xf::new(rect, st.start_ns, st.span_ns).range();
    let in_win = fs.range_in(win);
    let first_number = fs.frame_number(0);
    let fb = &mut st.frames;
    let sel = fb.selected.map(|(a, b)| {
        (
            a.saturating_sub(first_number) as usize,
            b.saturating_sub(first_number) as usize,
        )
    });
    let mut mesh_arc = fb.mesh.take().unwrap_or_default();
    {
        let mesh = take_mesh(&mut mesh_arc);
        let gap = if bar_w >= 3.0 { 1.0 } else { 0.0 };
        for (c, col) in fb.cols.iter().enumerate() {
            let xa = x0 + c as f32 * bar_w;
            let xb = (xa + bar_w - gap).max(xa + 0.5);
            let (f, l) = (col.first as usize, col.last as usize);
            let color = if sel.is_some_and(|(a, b)| f <= b && l >= a) {
                theme.frame_selected
            } else if f < in_win.end && l >= in_win.start {
                theme.frame_in_window
            } else if col.max > budget {
                theme.frame_over_budget
            } else {
                theme.frame_normal
            };
            let top = y_of(col.max).min(inner.bottom() - 1.0);
            mesh.add_colored_rect(
                Rect::from_min_max(pos2(xa, top), pos2(xb, inner.bottom())),
                color,
            );
        }
    }
    painter.add(Shape::mesh(Arc::clone(&mesh_arc)));
    fb.mesh = Some(mesh_arc);
    painter.hline(
        rect.x_range(),
        y_of(budget),
        Stroke::new(1.0, theme.budget_line),
    );
    if let Some(c) = hover_col {
        let xa = x0 + c as f32 * bar_w;
        painter.rect_stroke(
            Rect::from_min_max(pos2(xa, inner.top()), pos2(xa + bar_w, inner.bottom())),
            0.0,
            Stroke::new(1.0, theme.hover_outline),
            StrokeKind::Inside,
        );
        let col = fb.cols[c];
        let _ = resp.on_hover_ui_at_pointer(|ui| {
            let mut s = String::new();
            let a = fs.frame_number(col.first as usize);
            if col.first == col.last {
                let _ = write!(s, "{} #{a} · ", theme.strings.frame);
            } else {
                let b = fs.frame_number(col.last as usize);
                let _ = write!(s, "{} #{a}–#{b} · max ", theme.strings.frame);
            }
            write_duration(&mut s, col.max);
            ui.label(RichText::new(s).strong());
        });
    }
}
