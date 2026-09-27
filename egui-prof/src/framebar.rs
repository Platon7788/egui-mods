//! Полоса кадров: гистограмма длительностей кадров выбранного набора
//! (`Capture::main_frames` по умолчанию), клик выбирает кадр и подгоняет
//! окно; колесо — масштаб полосы к курсору, перетаскивание — сдвиг с
//! броском, Shift+перетаскивание — диапазон кадров
//! ([`crate::FrameBarDrag`] меняет их местами), двойной клик — снова вся
//! история.
//!
//! # Камера в домене номеров кадров
//!
//! Ось полосы — своя [`AxisCamera`] в домене **номеров** кадров
//! (`FrameSet::frame_number`, не сдвигается удержанием истории): окно
//! `[start, start + span)` номеров, ширина кадра `ширина / span` px.
//! Столбец — диапазон номеров: при кадре уже пикселя кадры группируются
//! по `2^k` на столбец (столбец `floor(номер / кадров_на_столбец)`, LOD —
//! максимум столбца), так что новый кадр не меняет ни границ столбцов, ни
//! того, какой кадр под курсором.
//!
//! Пока пользователь полосу не трогал, она «авто»: живой вид следует за
//! хвостом ([`crate::LiveView::Following`]) или показан файл — полоса
//! вписывает всю хранимую историю от первого кадра (уровень `0` — кадр в
//! `ProfConfig::frame_bar_px`, уровень `j ≥ 1` — `2^(j-1)` кадров в
//! столбце в 1 px; уровень растёт сразу, падает — когда история
//! поместится с запасом); удержано или отцеплено — стоит. Масштаб или
//! сдвиг полосы делают её «ручной»: при следовании она едет за последним
//! кадром, только если её правый край у последнего кадра. Когда окно
//! таймлайна по действию пользователя уходит с полосы целиком, полоса
//! анимированно подъезжает к нему.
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
use prof_core::{Capture, FrameSet, LocationId, TimeRange};

use crate::camera::{AxisCamera, Bins, DragMode, axis_input};
use crate::config::{FrameBarDrag, FrameBarScale, ProfConfig};
use crate::events::{LiveView, ProfEvents};
use crate::fmt::write_duration;
use crate::state::{ProfState, take_mesh};
use crate::theme::ProfTheme;
use crate::yscale::YScale;

/// Наибольшая ширина кадра при масштабе полосы, px.
const MAX_BAR_PX: f32 = 32.0;

/// Столбец полосы: кадры `[first, last]` (индексы в наборе) и самый
/// длинный из них.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Col {
    max: u64,
    worst: u32,
    first: u32,
    last: u32,
}

/// Ключ столбцов: поколение, набор, число кадров, кадров на столбец,
/// первый столбец, число столбцов.
type Key = (u64, LocationId, usize, u64, i64, usize);

#[derive(Debug, Default)]
pub(crate) struct FrameBar {
    /// Видимые столбцы слева направо (`None` — кадров в столбце нет).
    cols: Vec<Option<Col>>,
    key: Option<Key>,
    /// Камера оси (номера кадров).
    cam: AxisCamera,
    /// Пользователь масштабировал или сдвигал полосу (не «авто»).
    manual: bool,
    /// Уровень LOD «авто» (см. модуль).
    level: u32,
    /// Положение задано.
    placed: bool,
    /// Окно таймлайна прошлого кадра (номера кадров) — подъезд полосы к
    /// окну только при его смене.
    last_win: Option<(u64, u64)>,
    /// Конец истории (последний номер + 1) прошлого кадра.
    prev_end: f64,
    /// Шкала [`FrameBarScale::Auto`].
    y_scale: YScale,
    mesh: Option<Arc<Mesh>>,
    /// Начало перетаскивания диапазона: номер столбца.
    drag_from: Option<i64>,
    /// Жест перетаскивания — сдвиг (иначе диапазон).
    drag_pans: bool,
    /// Выбранный диапазон: номера кадров с начала записи.
    selected: Option<(u64, u64)>,
    /// Края окна таймлайна на полосе последнего кадра, x (ручки).
    win_edges: Option<(f32, f32)>,
    /// Тянется ручка окна: `true` — левая (начало), `false` — правая.
    edge: Option<bool>,
    /// Подписи оси: бюджет и верх шкалы — `(значение, галлея)`.
    labels: [Option<(u64, Arc<Galley>)>; 2],
}

/// Кадров на столбец и ширина столбца, px, уровня «авто» `level`.
/// Ручка окна на полосе кадров ловит перетаскивание ближе стольких px.
const EDGE_GRAB: f32 = 5.0;
/// Высота ушка ручки окна у верха полосы кадров, px.
const HANDLE_H: f32 = 10.0;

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
        self.manual = false;
        self.cam.stop();
        self.last_win = None;
        self.selected = None;
        self.drag_from = None;
        self.y_scale = YScale::default();
    }

    /// Полоса не нарисована (нет кадров, скрыта): её камера не шагает —
    /// остановить, чтобы не заказывать кадры впустую.
    pub fn hidden(&mut self) {
        self.cam.stop();
    }

    /// Камера полосы движется (анимация или бросок).
    pub fn is_animating(&self) -> bool {
        self.cam.is_animating()
    }

    /// Окно камеры полосы: `(первый номер кадра, число кадров)`.
    pub fn view(&self) -> (f64, f64) {
        (self.cam.start, self.cam.span)
    }

    /// Отметить выбранные кадры `[a, b]` (номера с начала записи) — выбор
    /// кадра из другого вида («Память», churn по кадрам).
    pub fn select(&mut self, a: u64, b: u64) {
        self.selected = Some((a.min(b), a.max(b)));
    }

    /// «Авто»: вписать всю историю (уровень с гистерезисом, левый край —
    /// первый кадр). Возвращает окно камеры.
    fn auto_view(&mut self, fs: &FrameSet, width: f32, bar_px: f32) -> (f64, f64) {
        let n = fs.len();
        let (first, last) = (fs.frame_number(0), fs.frame_number(n - 1));
        let span_cols = |level: u32| {
            let (fpc, _) = geometry(level, bar_px);
            last / fpc - first / fpc + 1
        };
        let vis = |level: u32| {
            let (_, w) = geometry(level, bar_px);
            (width / w).floor().max(1.0) as u64
        };
        let mut needed = 0;
        while needed < 62 && span_cols(needed) > vis(needed) {
            needed += 1;
        }
        // Рост — сразу, спад — когда история помещается с запасом (иначе
        // полоса прыгала бы туда-сюда на границе).
        if !self.placed
            || needed > self.level
            || (needed < self.level && span_cols(needed) * 4 <= vis(needed) * 3)
        {
            self.level = needed;
        }
        let (fpc, w) = geometry(self.level, bar_px);
        let start = (first / fpc * fpc) as f64;
        (start, f64::from(width) / f64::from(w) * fpc as f64)
    }

    fn rebuild(&mut self, fs: &FrameSet, g: &Bins, n_cols: usize) {
        self.cols.clear();
        let n = fs.len();
        if n == 0 {
            return;
        }
        let first = fs.frame_number(0);
        let dur = |i: usize| fs.duration(i).unwrap_or(0);
        let to32 = |i: usize| u32::try_from(i).unwrap_or(u32::MAX);
        for s in 0..n_cols {
            let c = g.c_first + s as i64;
            let Ok(c) = u64::try_from(c) else {
                self.cols.push(None);
                continue;
            };
            let a = c.saturating_mul(g.fpc).max(first);
            let b = c
                .saturating_add(1)
                .saturating_mul(g.fpc)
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

/// Момент под `x` полосы кадров с окном камеры `view` (номера кадров):
/// кадр под `x` и доля внутри него (за краями истории — край).
pub(crate) fn time_at(fs: &FrameSet, view: (f64, f64), rect: Rect, x: f32) -> Option<f64> {
    let n = fs.len();
    if n == 0 || !rect.is_positive() {
        return None;
    }
    let first = fs.frame_number(0) as f64;
    let num = view.0 + f64::from((x - rect.left()) / rect.width()) * view.1;
    let rel = (num - first).clamp(0.0, n as f64 - 1e-9);
    let i = rel.floor() as usize;
    let f = fs.frame(i.min(n - 1))?;
    Some(f.start_ns as f64 + (rel - i as f64) * f.len() as f64)
}

/// Экранная `x` момента `t` на полосе кадров с окном `view`: номер кадра
/// с `t` и доля внутри него (между кадрами — начало следующего).
pub(crate) fn x_of_time(fs: &FrameSet, view: (f64, f64), rect: Rect, t: f64) -> Option<f32> {
    let n = fs.len();
    if n == 0 || !t.is_finite() || !rect.is_positive() || view.1 <= 0.0 {
        return None;
    }
    let tu = t.max(0.0) as u64;
    let num = match fs.index_at(tu) {
        Some(i) => {
            let f = fs.frame(i)?;
            let frac = ((t - f.start_ns as f64) / f.len().max(1) as f64).clamp(0.0, 1.0);
            fs.frame_number(i) as f64 + frac
        }
        None => {
            let from = fs.range_in(TimeRange::new(tu, tu.saturating_add(1))).start;
            if from < n {
                fs.frame_number(from) as f64
            } else {
                fs.frame_number(n - 1) as f64 + 1.0
            }
        }
    };
    Some(rect.left() + ((num - view.0) / view.1 * f64::from(rect.width())) as f32)
}

fn budget_ns(cfg: &ProfConfig) -> u64 {
    (f64::from(cfg.frame_budget_ms) * 1e6).max(1.0) as u64
}

/// Положение камеры полосы на этот кадр: шаг анимации, «авто», следование
/// за последним кадром, подъезд к окну таймлайна.
fn place(rect: Rect, fs: &FrameSet, cfg: &ProfConfig, st: &mut ProfState) {
    let width = rect.width().max(1.0);
    let n = fs.len();
    let first = fs.frame_number(0) as f64;
    let end = fs.frame_number(n - 1) as f64 + 1.0;
    let following = st.live_view() == LiveView::Following;
    let fit = !cfg.live || following;
    let win = fs.range_in(st.window_target());
    let win_nums = (win.start < win.end)
        .then(|| (fs.frame_number(win.start), fs.frame_number(win.end - 1) + 1));
    let p = st.cam_params;
    let dt = st.frame_dt;
    let fb = &mut st.frames;
    let auto = fb.auto_view(fs, width, cfg.frame_bar_px);
    fb.cam.set_limits(
        f64::from(width / MAX_BAR_PX),
        auto.1
            .max((end - first) * 1.25)
            .max(f64::from(width / cfg.frame_bar_px)),
    );
    fb.cam.bounds = Some((first, end));
    fb.cam.tick(dt, width, &p);
    if !fb.manual && (fit || !fb.placed) {
        if fb.cam.is_animating() && fb.placed {
            fb.cam.retarget(auto.0, auto.1, &p);
        } else {
            fb.cam.set(auto.0, auto.1);
        }
        fb.placed = true;
    } else if fb.manual
        && following
        && !fb.cam.is_animating()
        && end > fb.prev_end
        && fb.cam.start + fb.cam.span >= fb.prev_end - 0.5
    {
        // Ручная полоса у последнего кадра — едет за новыми кадрами.
        let (s, l) = (fb.cam.start + (end - fb.prev_end), fb.cam.span);
        fb.cam.set(s, l);
    }
    // Окно таймлайна сменилось по действию пользователя и целиком вне
    // полосы — подъехать к нему.
    if !fit
        && win_nums != fb.last_win
        && let Some((a, b)) = win_nums
    {
        let (gs, gl) = fb.cam.goal();
        if (b as f64) <= gs || (a as f64) >= gs + gl {
            let c = (a as f64 + b as f64) / 2.0;
            fb.cam.fit_exact(c - gl / 2.0, gl, true, &p);
        }
    }
    fb.last_win = win_nums;
    fb.prev_end = end;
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
        st.frames.hidden();
        return;
    }
    let resp = ui.interact(rect, id.with("framebar"), Sense::click_and_drag());
    resp.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Other, true, theme.strings.a11y_frames.as_ref())
    });
    let Some(fs) = st.frames_of(cap).filter(|f| !f.is_empty()) else {
        st.frames.hidden();
        return;
    };
    place(rect, fs, cfg, st);

    // ── Ручки окна таймлайна: край рамки тянет начало или конец окна ────
    let edges = st.frames.win_edges.filter(|_| cfg.frame_bar_handles);
    // Ручки — ушки у верха полосы: ниже перетаскивание сдвигает полосу.
    let tab = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + HANDLE_H));
    let near_edge = |p: egui::Pos2| -> Option<bool> {
        let (a, b) = edges?;
        if !tab.expand2(egui::vec2(0.0, 2.0)).y_range().contains(p.y) {
            return None;
        }
        let x = p.x;
        if (x - a).abs() <= EDGE_GRAB && (x - a).abs() <= (x - b).abs() {
            Some(true)
        } else if (x - b).abs() <= EDGE_GRAB {
            Some(false)
        } else {
            None
        }
    };
    if resp.drag_started() {
        let origin = ui
            .input(|i| i.pointer.press_origin())
            .or_else(|| resp.interact_pointer_pos());
        st.frames.edge = origin
            .filter(|_| resp.dragged_by(egui::PointerButton::Primary))
            .and_then(near_edge);
        if st.frames.edge.is_some() {
            // Окно до правки ручкой — в историю (Alt+←).
            st.remember();
        }
    }
    if let Some(left) = st.frames.edge {
        if resp.dragged()
            && let Some(ptr) = resp.interact_pointer_pos()
            && let Some(t) = time_at(fs, (st.frames.cam.start, st.frames.cam.span), rect, ptr.x)
        {
            let (s0, l0) = st.cam.goal();
            let (a, b) = (s0, s0 + l0);
            let min = cfg.min_span_ns;
            let (na, nb) = if left {
                (t.min(b - min).max(0.0), b)
            } else {
                (a, t.max(a + min))
            };
            st.set_window(TimeRange::new(
                na as u64,
                (nb.ceil() as u64).max(na as u64 + 1),
            ));
            ev.window_changed = Some(st.window_target());
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    } else if resp
        .hover_pos()
        .is_some_and(|h| near_edge(h).is_some() && !resp.dragged())
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    let edge_drag = st.frames.edge.is_some();
    if resp.drag_stopped() {
        st.frames.edge = None;
    }

    // ── Ввод камеры: колесо, сдвиг, бросок, двойной клик ────────────────
    let p = st.cam_params;
    if resp.drag_started() {
        let shift = ui.input(|i| i.modifiers.shift);
        st.frames.drag_pans = !edge_drag
            && match cfg.frame_bar_drag {
                FrameBarDrag::Pan => !shift,
                FrameBarDrag::Select => shift,
            };
    }
    let mode = if st.frames.drag_pans {
        DragMode::Pan
    } else {
        DragMode::Custom
    };
    let input = axis_input(
        ui,
        &resp,
        rect,
        &mut st.frames.cam,
        mode,
        cfg.wheel_zoom_speed,
        &p,
    );
    if input.moved {
        st.frames.manual = true;
    }
    if input.fit_all {
        // Снова «авто»: вся история (анимированно).
        let fb = &mut st.frames;
        fb.manual = false;
        let (s, l) = fb.auto_view(fs, rect.width().max(1.0), cfg.frame_bar_px);
        fb.cam.fit_exact(s, l, true, &p);
    }

    let g = Bins::new(&st.frames.cam, rect);
    let col_w = g.col_w();
    let n_cols = g.n_cols;
    let key = (
        cap.generation(),
        fs.location(),
        fs.len(),
        g.fpc,
        g.c_first,
        n_cols,
    );
    if st.frames.key != Some(key) {
        st.frames.key = Some(key);
        st.frames.rebuild(fs, &g, n_cols);
        st.debug.frame_bar_rebuilds += 1;
    }
    if st.frames.cols.is_empty() {
        return;
    }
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
    let n_vis = st.frames.cols.len();
    let slot_of =
        |c: i64| -> Option<usize> { usize::try_from(c - g.c_first).ok().filter(|&s| s < n_vis) };
    let hover_slot = resp
        .hover_pos()
        .filter(|p| rect.contains(*p))
        .and_then(|p| slot_of(g.col_at(p.x)))
        .filter(|&s| st.frames.cols[s].is_some());

    // Диапазон кадров — перетаскиванием (по схеме), клик — один кадр.
    let mut pick: Option<(usize, usize)> = None;
    {
        let fb = &mut st.frames;
        // Столбец (абсолютный) под x, прижатый к видимым столбцам.
        let abs_at = |x: f32| -> i64 { g.col_at(x).clamp(g.c_first, g.c_first + n_vis as i64 - 1) };
        if resp.drag_started()
            && !fb.drag_pans
            && !edge_drag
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
            let occupied: Vec<usize> = (lo..=hi)
                .filter_map(slot_of)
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
        }
        if resp.drag_stopped() {
            fb.drag_from = None;
            fb.drag_pans = false;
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
            ev.window_changed = Some(st.window_target());
        }
    }

    // Отрисовка.
    let in_win = fs.range_in(st.window());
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
        let gap = if col_w >= 3.0 { 1.0 } else { 0.0 };
        for (s, col) in fb.cols.iter().enumerate() {
            let Some(col) = col else { continue };
            let xa = g.x(g.c_first + s as i64);
            if xa > rect.right() || xa + col_w < rect.left() {
                continue;
            }
            let xb = (xa + col_w - gap).max(xa + 0.5);
            let (f, l) = (col.first as usize, col.last as usize);
            let in_window = f < in_win.end && l >= in_win.start;
            if in_window {
                win_x = Some(win_x.map_or((xa, xa + col_w), |(a, _)| (a, xa + col_w)));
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
    // Ручки окна — у точных краёв окна (тянутся, см. ввод).
    let view = (fb.cam.start, fb.cam.span);
    let (ws, wl) = st.cam.goal();
    fb.win_edges = x_of_time(fs, view, rect, ws)
        .zip(x_of_time(fs, view, rect, ws + wl))
        .filter(|&(a, b)| b >= rect.left() && a <= rect.right());
    if let Some((a, b)) = fb.win_edges.filter(|_| cfg.frame_bar_handles) {
        for x in [a, b] {
            if rect.x_range().contains(x) {
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(x - 2.0, rect.top()),
                        pos2(x + 2.0, rect.top() + HANDLE_H),
                    ),
                    1.0,
                    theme.minimap_handle,
                );
            }
        }
    }
    // Выделенный диапазон времени — полосой, общий курсор времени — линией.
    if let Some(r) = st.selection
        && let (Some(a), Some(b)) = (
            x_of_time(fs, view, rect, r.start_ns as f64),
            x_of_time(fs, view, rect, r.end_ns as f64),
        )
    {
        let (a, b) = (a.max(rect.left()), b.min(rect.right()));
        if b >= a {
            let band = Rect::from_x_y_ranges(a..=b.max(a + 1.0), rect.y_range());
            painter.rect_filled(band, 0.0, theme.selection_fill);
            painter.vline(a, rect.y_range(), Stroke::new(1.0, theme.selection_edge));
            painter.vline(b, rect.y_range(), Stroke::new(1.0, theme.selection_edge));
        }
    }
    if let Some(t) = st.hover_time
        && let Some(x) = x_of_time(fs, view, rect, t)
        && rect.x_range().contains(x)
    {
        painter.vline(x, rect.y_range(), Stroke::new(1.0, theme.cursor_line));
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
        && !resp.dragged()
    {
        let xa = g.x(g.c_first + s as i64);
        painter.rect_stroke(
            Rect::from_min_max(pos2(xa, inner.top()), pos2(xa + col_w, inner.bottom())),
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
