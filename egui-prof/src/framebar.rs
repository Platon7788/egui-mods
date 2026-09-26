//! Полоса кадров: гистограмма длительностей кадров выбранного набора
//! (`Capture::main_frames` по умолчанию), клик выбирает кадр и подгоняет
//! окно, перетаскивание — диапазон кадров.
//!
//! # Привязка к номерам кадров
//!
//! Столбец — диапазон **номеров** кадров (`FrameSet::frame_number`, не
//! сдвигается удержанием истории): уровень `0` — кадр на столбец шириной
//! `ProfConfig::frame_bar_px`, уровень `j ≥ 1` — `2^(j-1)` кадров на
//! столбец в 1 px (столбец `floor(номер / кадров_на_столбец)`, LOD —
//! максимум столбца). Новый кадр не меняет ни границ столбцов, ни того,
//! какой кадр под курсором: столбцы стоят от левого края.
//!
//! Пока живой вид следует за хвостом ([`crate::LiveView::Following`]) или
//! показан файл, полоса вписывает всю хранимую историю: уровень растёт
//! сразу (история удвоилась), падает — когда история поместится с
//! запасом; левый край — первый хранимый кадр. Удержано или отцеплено —
//! уровень и положение стоят (новые кадры уходят за правый край), пока
//! окно таймлайна не окажется целиком вне полосы (переход пользователя):
//! тогда полоса встаёт на окно.
//!
//! Уровень и левый край — упрощённая камера оси в домене номеров кадров:
//! этап 2 (плавная камера, `camera.rs`) заменит их `AxisCamera` с зумом
//! и паном, не трогая привязку к номерам и модель живого вида.
//!
//! Шкала по вертикали — [`crate::FrameBarScale`]: по умолчанию
//! неизменная `2 ×` бюджет, выше — столбик до верха с засечкой
//! «обрезано»; подписи — бюджет и верх шкалы.

use std::fmt::Write as _;
use std::sync::Arc;

use egui::epaint::{Galley, Mesh};
use egui::{
    Color32, Id, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, WidgetType, pos2,
};
use prof_core::{Capture, FrameSet, LocationId};

use crate::config::{FrameBarScale, ProfConfig};
use crate::events::{LiveView, ProfEvents};
use crate::fmt::write_duration;
use crate::state::{ProfState, take_mesh};
use crate::theme::ProfTheme;
use crate::timeline::Xf;
use crate::yscale::YScale;

/// Столбец полосы: кадры `[first, last]` (индексы в наборе) и самый
/// длинный из них.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Col {
    max: u64,
    worst: u32,
    first: u32,
    last: u32,
}

/// Ключ столбцов: поколение, набор, ширина, число кадров, уровень, левый
/// столбец.
type Key = (u64, LocationId, u32, usize, u32, i64);

#[derive(Debug, Default)]
pub(crate) struct FrameBar {
    /// Видимые столбцы слева направо (`None` — кадров в столбце нет).
    cols: Vec<Option<Col>>,
    key: Option<Key>,
    /// Уровень LOD (см. модуль).
    level: u32,
    /// Номер столбца у левого края.
    left_col: i64,
    /// Уровень и положение заданы.
    placed: bool,
    /// Шкала [`FrameBarScale::Auto`].
    y_scale: YScale,
    mesh: Option<Arc<Mesh>>,
    /// Начало перетаскивания: номер столбца.
    drag_from: Option<i64>,
    /// Выбранный диапазон: номера кадров с начала записи.
    selected: Option<(u64, u64)>,
    /// Подписи оси: бюджет и верх шкалы — `(значение, галлея)`.
    labels: [Option<(u64, Arc<Galley>)>; 2],
}

/// Кадров на столбец и ширина столбца, px, уровня `level`.
fn geometry(level: u32, bar_px: f32) -> (u64, f32) {
    if level == 0 {
        (1, bar_px)
    } else {
        (1u64 << (level - 1).min(62), 1.0)
    }
}

impl FrameBar {
    pub fn invalidate(&mut self) {
        self.key = None;
        self.placed = false;
        self.selected = None;
        self.drag_from = None;
        self.y_scale = YScale::default();
    }

    /// Отметить выбранные кадры `[a, b]` (номера с начала записи) — выбор
    /// кадра из другого вида («Память», churn по кадрам).
    pub fn select(&mut self, a: u64, b: u64) {
        self.selected = Some((a.min(b), a.max(b)));
    }

    /// Уровень и левый край: вписать всю историю (`fit`) или оставить
    /// как есть, но показать кадры окна `win` (индексы набора), если они
    /// целиком вне полосы.
    fn place(&mut self, fs: &FrameSet, width: f32, bar_px: f32, fit: bool, win: (usize, usize)) {
        let n = fs.len();
        if n == 0 {
            return;
        }
        let (first, last) = (fs.frame_number(0), fs.frame_number(n - 1));
        let span_cols = |level: u32| {
            let (fpc, _) = geometry(level, bar_px);
            last / fpc - first / fpc + 1
        };
        let vis = |level: u32| {
            let (_, w) = geometry(level, bar_px);
            (width / w).floor().max(1.0) as u64
        };
        if fit || !self.placed {
            let mut needed = 0;
            while needed < 62 && span_cols(needed) > vis(needed) {
                needed += 1;
            }
            // Рост — сразу, спад — когда история помещается с запасом
            // (иначе полоса прыгала бы туда-сюда на границе).
            if !self.placed
                || needed > self.level
                || (needed < self.level && span_cols(needed) * 4 <= vis(needed) * 3)
            {
                self.level = needed;
            }
            let (fpc, _) = geometry(self.level, bar_px);
            self.left_col = i64::try_from(first / fpc).unwrap_or(i64::MAX);
            self.placed = true;
            return;
        }
        // Стоящая полоса: окно таймлайна целиком вне её — встать на окно.
        let (a, b) = win;
        if a >= b {
            return;
        }
        let (fpc, _) = geometry(self.level, bar_px);
        let col = |i: usize| i64::try_from(fs.frame_number(i) / fpc).unwrap_or(i64::MAX);
        let right = self.left_col + i64::try_from(vis(self.level)).unwrap_or(i64::MAX);
        if col(b - 1) < self.left_col || col(a) >= right {
            let v = i64::try_from(vis(self.level)).unwrap_or(1);
            self.left_col = (col(a) + col(b - 1)) / 2 - v / 2;
        }
    }

    fn rebuild(&mut self, fs: &FrameSet, width: f32, bar_px: f32) {
        self.cols.clear();
        let n = fs.len();
        if n == 0 {
            return;
        }
        let (fpc, w) = geometry(self.level, bar_px);
        let vis = (width / w).floor().max(1.0) as usize;
        let first = fs.frame_number(0);
        let dur = |i: usize| fs.duration(i).unwrap_or(0);
        let to32 = |i: usize| u32::try_from(i).unwrap_or(u32::MAX);
        for s in 0..vis {
            let c = self.left_col + s as i64;
            let Ok(c) = u64::try_from(c) else {
                self.cols.push(None);
                continue;
            };
            let a = c.saturating_mul(fpc).max(first);
            let b = c
                .saturating_add(1)
                .saturating_mul(fpc)
                .min(first + n as u64);
            if a >= b {
                self.cols.push(None);
                continue;
            }
            let (ia, ib) = ((a - first) as usize, (b - first) as usize);
            let mut col = Col {
                max: 0,
                worst: to32(ia),
                first: to32(ia),
                last: to32(ib - 1),
            };
            for i in ia..ib {
                let d = dur(i);
                if d > col.max {
                    col.max = d;
                    col.worst = to32(i);
                }
            }
            self.cols.push(Some(col));
        }
    }

    /// Подпись оси `slot` для `ns` (галлея — заново, только при смене).
    fn label(
        &mut self,
        painter: &egui::Painter,
        theme: &ProfTheme,
        slot: usize,
        ns: u64,
    ) -> Arc<Galley> {
        match &self.labels[slot] {
            Some((v, g)) if *v == ns => Arc::clone(g),
            _ => {
                let mut s = String::new();
                write_duration(&mut s, ns);
                let g = painter.layout_no_wrap(s, theme.font_small.clone(), Color32::PLACEHOLDER);
                self.labels[slot] = Some((ns, Arc::clone(&g)));
                g
            }
        }
    }
}

fn budget_ns(cfg: &ProfConfig) -> u64 {
    (f64::from(cfg.frame_budget_ms) * 1e6).max(1.0) as u64
}

#[allow(clippy::too_many_lines)]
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
    st.debug.frame_bar_scale_ns = 0;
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
    let win = Xf::new(rect, st.start_ns, st.span_ns).range();
    let in_win = fs.range_in(win);
    // Живой вид следует за хвостом или показан файл — вписать историю;
    // удержано / отцеплено — полоса стоит.
    let fit = !cfg.live || st.live_view() == LiveView::Following;
    st.frames.place(
        fs,
        rect.width(),
        cfg.frame_bar_px,
        fit,
        (in_win.start, in_win.end),
    );
    let key = (
        cap.generation(),
        fs.location(),
        rect.width().to_bits(),
        fs.len(),
        st.frames.level,
        st.frames.left_col,
    );
    if st.frames.key != Some(key) {
        st.frames.key = Some(key);
        st.frames.rebuild(fs, rect.width(), cfg.frame_bar_px);
        st.debug.frame_bar_rebuilds += 1;
    }
    if st.frames.cols.is_empty() {
        return;
    }
    let (_, bar_w) = geometry(st.frames.level, cfg.frame_bar_px);
    let n_cols = st.frames.cols.len();
    let budget = budget_ns(cfg);
    let y_max = match cfg.frame_bar_scale {
        FrameBarScale::Budget(k) => (budget as f64 * f64::from(k)).max(1.0) as u64,
        FrameBarScale::Auto => {
            let seen = st.frames.cols.iter().flatten().map(|c| c.max).max();
            let hold = f64::from(cfg.axis_shrink_ms) / 1000.0;
            let (_, hi) = match seen {
                Some(m) => st.frames.y_scale.update(0.0, m as f64, st.now_time, hold),
                None => st.frames.y_scale.current(),
            };
            (hi.max(1.0) as u64).max(1)
        }
    };
    st.debug.frame_bar_scale_ns = y_max;
    let inner = rect.shrink2(egui::vec2(0.0, 2.0));
    let y_of = |d: u64| -> f32 {
        let f = (d as f64 / y_max as f64).min(1.0) as f32;
        inner.bottom() - f * inner.height()
    };
    let x0 = rect.left();
    let slot_at = |x: f32| -> Option<usize> {
        let c = ((x - x0) / bar_w).floor();
        (c >= 0.0 && (c as usize) < n_cols).then_some(c as usize)
    };
    let hover_slot = resp
        .hover_pos()
        .and_then(|p| slot_at(p.x))
        .filter(|&s| st.frames.cols[s].is_some());

    // Перетаскивание — диапазон кадров, клик — один кадр.
    let mut pick: Option<(usize, usize)> = None;
    {
        let fb = &mut st.frames;
        let left = fb.left_col;
        // Столбец (абсолютный) под x, прижатый к занятым столбцам.
        let abs_at = |x: f32| -> i64 {
            let s = ((x - x0) / bar_w).floor().clamp(0.0, (n_cols - 1) as f32) as i64;
            left + s
        };
        if resp.drag_started()
            && let Some(p) = ui
                .input(|i| i.pointer.press_origin())
                .or_else(|| resp.interact_pointer_pos())
        {
            fb.drag_from = Some(abs_at(p.x));
        }
        if let (Some(a), Some(p)) = (fb.drag_from, resp.interact_pointer_pos()) {
            let b = abs_at(p.x);
            let (lo, hi) = (a.min(b), a.max(b));
            // Крайние занятые столбцы диапазона (в видимых).
            let slot = |c: i64| usize::try_from(c - left).ok().filter(|&s| s < n_cols);
            let occupied: Vec<usize> = (lo..=hi)
                .filter_map(slot)
                .filter(|&s| fb.cols[s].is_some())
                .collect();
            if let (Some(&sa), Some(&sb)) = (occupied.first(), occupied.last()) {
                if resp.dragged()
                    && let (Some(ca), Some(cb)) = (fb.cols[sa], fb.cols[sb])
                {
                    fb.selected = Some((
                        fs.frame_number(ca.first as usize),
                        fs.frame_number(cb.last as usize),
                    ));
                }
                if resp.drag_stopped() {
                    pick = Some((sa, sb));
                }
            }
            if resp.drag_stopped() {
                fb.drag_from = None;
            }
        }
        if resp.clicked()
            && let Some(s) = hover_slot
        {
            pick = Some((s, s));
        }
    }
    if let Some((lo, hi)) = pick
        && let (Some(ca), Some(cb)) = (st.frames.cols[lo], st.frames.cols[hi])
    {
        let (first, last) = if lo == hi {
            let w = ca.worst as usize;
            (w, w)
        } else {
            (ca.first as usize, cb.last as usize)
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
    let mut win_x: Option<(f32, f32)> = None;
    let mut mesh_arc = fb.mesh.take().unwrap_or_default();
    {
        let mesh = take_mesh(&mut mesh_arc);
        let gap = if bar_w >= 3.0 { 1.0 } else { 0.0 };
        for (s, col) in fb.cols.iter().enumerate() {
            let Some(col) = col else { continue };
            let xa = x0 + s as f32 * bar_w;
            let xb = (xa + bar_w - gap).max(xa + 0.5);
            let (f, l) = (col.first as usize, col.last as usize);
            let in_window = f < in_win.end && l >= in_win.start;
            if in_window {
                win_x = Some(win_x.map_or((xa, xa + bar_w), |(a, _)| (a, xa + bar_w)));
            }
            let color = if sel.is_some_and(|(a, b)| f <= b && l >= a) {
                theme.frame_selected
            } else if in_window {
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
            if col.max > y_max {
                // Выше шкалы: засечка «обрезано» у верха.
                mesh.add_colored_rect(
                    Rect::from_min_max(pos2(xa, inner.top()), pos2(xb, inner.top() + 2.0)),
                    theme.frame_clipped,
                );
            }
        }
    }
    painter.add(Shape::mesh(Arc::clone(&mesh_arc)));
    fb.mesh = Some(mesh_arc);
    // Окно таймлайна — рамкой.
    if let Some((a, b)) = win_x {
        painter.rect_stroke(
            Rect::from_min_max(pos2(a, rect.top() + 0.5), pos2(b, rect.bottom() - 0.5)),
            0.0,
            Stroke::new(1.0, theme.minimap_window_stroke),
            StrokeKind::Inside,
        );
    }
    // Ось: бюджет — линия и подпись, верх шкалы — подпись.
    let label_x = |g: &Arc<Galley>| rect.right() - 4.0 - g.size().x;
    let top_g = fb.label(&painter, theme, 1, y_max);
    painter.galley(
        pos2(label_x(&top_g), rect.top() + 1.0),
        Arc::clone(&top_g),
        theme.axis_text,
    );
    if budget <= y_max {
        let yb = y_of(budget);
        painter.hline(rect.x_range(), yb, Stroke::new(1.0, theme.budget_line));
        let g = fb.label(&painter, theme, 0, budget);
        let y = yb - g.size().y - 1.0;
        if y > rect.top() + top_g.size().y {
            painter.galley(pos2(label_x(&g), y), g, theme.axis_text);
        }
    }
    if let Some(s) = hover_slot
        && let Some(col) = fb.cols[s]
    {
        let xa = x0 + s as f32 * bar_w;
        painter.rect_stroke(
            Rect::from_min_max(pos2(xa, inner.top()), pos2(xa + bar_w, inner.bottom())),
            0.0,
            Stroke::new(1.0, theme.hover_outline),
            StrokeKind::Inside,
        );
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
