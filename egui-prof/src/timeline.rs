//! Таймлайн: линейка, дорожки потоков с LOD, отметки кадров, маркеры
//! сообщений, дорожки графиков; ввод (колесо, щипок, перетаскивание,
//! клавиши), попадание курсором, подсказки, контекстное меню.
//!
//! # LOD
//!
//! На каждой дорожке и глубине — двоичный поиск видимого диапазона
//! (`Lane::zone_range`), затем проход слева направо. Зона уже
//! `ProfConfig::lod_px` открывает «пачку»: `Lane::skip_until` одним
//! галопирующим поиском перепрыгивает все зоны, кончившиеся до следующей
//! границы в `lod_px`; пачка растёт, пока следующая зона тоже мелкая и
//! начинается в пределах `lod_px`. Каждый шаг сдвигает правый край минимум
//! на `lod_px`, поэтому число просмотренных зон — порядка
//! `ширина / lod_px` на глубину, независимо от числа зон в окне
//! (счётчик — [`crate::DebugStats::visited_zones`]).
//!
//! Полоса ожиданий блокировок в заголовке дорожки — так же `O(пикселей)`:
//! индекс ожиданий потока ([`prof_core::Capture::thread_waits`]) обходится
//! с перескоком ([`prof_core::ThreadWaits::runs`]) — участок растёт
//! двоичным поиском последнего ожидания в пределах `lod_px` от его конца,
//! шагов порядка `ширина / lod_px` на дорожку, сколько бы ожиданий ни было
//! в окне (счётчик — [`crate::DebugStats::lock_wait_steps`]).
//!
//! Дорожки памяти (`ProfConfig::show_memory`, только при учёте памяти в
//! захвате) — тоже `O(пикселей)`: огибающая ряда занятой памяти
//! (`MemSeries::envelope_aligned_into`) на одну корзину на пиксель ширины,
//! каждая — `O(log n)` по пирамиде min/max ряда, сколько бы событий ни было
//! в окне (счётчик — [`crate::DebugStats::mem_buckets`]); пик — маркером.
//!
//! Графики и счётчики — так же: огибающая `Series::envelope_into`
//! (min/max, первая и последняя точка корзины; счётчик —
//! [`crate::DebugStats::plot_buckets`]), линия — одна `PathShape`, размах
//! корзин и заливка под линией — в общей сетке кадра. Корзины обеих
//! огибающих — сетка времени шириной степень двойки нс: граница корзины
//! не зависит от начала окна, поэтому при прокрутке пик в одну точку не
//! пропадает и линия не мерцает (фаза окна относительно точек не влияет
//! на корзины; ширина корзины меняется ступенями ×2 только при масштабе).
//!
//! # Колесо и камера
//!
//! Схема — [`crate::WheelMode`]. Прокрутка над таймлайном потребляется
//! (`InputState::smooth_scroll_delta` обнуляется, как это делает
//! `ScrollArea`), поэтому родительская `ScrollArea` не прокручивается.
//! Окно — камера оси ([`crate::camera::AxisCamera`]): масштаб — множитель
//! окна `exp(-dy × k)` по сырым событиям колеса (сглаживает только
//! камера), копится в цели и анимируется к ней; момент под курсором стоит
//! под курсором на каждом кадре анимации. Перетаскивание сдвигает окно
//! 1:1, бросок продолжает движение с затуханием; сдвиг пользователем не
//! уводит окно дальше полуокна за край истории.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;

use egui::epaint::{Galley, Mesh};
use egui::{
    Align2, Color32, CursorIcon, Id, Key, PointerButton, Pos2, Rect, RichText, Role, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use egui_mods_core::text::{elided_job, ink_center_y, line_center_y};
use prof_core::{
    CallsiteState, Capture, Lane, LocationId, LockKey, MemBucket, MemSeries, SeriesBucket,
    SeriesKind, TimeRange, Zone, ZoneRef,
};

use crate::camera::{Wheel, consume_scroll, drag_step};
use crate::config::{Density, PlotScale, ProfConfig, RulerMode, WheelMode};
use crate::events::{ProfEvents, ProfView, SourceLink, ViewScope};
use crate::fmt::{nice_step, tick_unit, write_duration, write_offset, write_timestamp};
use crate::state::{Hit, LabelCache, LocInfo, ProfState, take_mesh};
use crate::theme::ProfTheme;
use crate::yscale::YScale;
use crate::{HotStacksQuery, LiveView, StackSubject};

/// Ширина полосы прокрутки дорожек, px.
pub(crate) const SCROLLBAR_W: f32 = 8.0;
/// Отступ подписи внутри зоны, px.
const LABEL_PAD: f32 = 3.0;
/// Ведро ширины подписи, px: ширины квантуются, чтобы кэш галлей
/// попадал между кадрами при плавном масштабе.
const LABEL_BUCKET: f32 = 8.0;
/// За столько секунд удержания W/S/A/D скорость доходит до ×4.
const KEY_RAMP_S: f64 = 0.5;
/// Наибольшая ширина одной пачки слитых зон, px: сплошной поток мелких
/// зон рисуется цепочкой пачек, и клик по пачке приближает в десятки раз,
/// а не ко всему окну.
const MAX_RUN_PX: f32 = 24.0;

/// Флажок на линейке ловит клик ближе стольких пикселей.
const FLAG_GRAB: f32 = 6.0;
/// Рамка масштаба уже стольких пикселей — не масштаб (случайный жест).
const MIN_BOX_PX: f32 = 4.0;

/// Жест перетаскивания таймлайна (выбирается в начале касания).
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) enum Gesture {
    /// Сдвиг окна (и дорожек), бросок.
    Pan,
    /// Выделение диапазона от момента нажатия `t0`.
    Select { t0: f64 },
    /// Рамка масштаба от момента нажатия `t0`.
    ZoomBox { t0: f64 },
    /// Перенос дорожки `thread` за заголовок ([`ProfConfig::lane_drag`]):
    /// куда встанет — рядом с дорожкой `drop.0` (после неё — `drop.1`).
    LaneMove {
        thread: u32,
        drop: Option<(u32, bool)>,
    },
}

/// Дорожка потока, чей заголовок под точкой `p` (строки — в координатах
/// содержимого, до прокрутки).
fn header_at(st: &ProfState, cfg: &ProfConfig, body: Rect, p: Pos2) -> Option<u32> {
    if !body.contains(p) {
        return None;
    }
    let y = p.y - body.top() + st.scroll_y;
    st.timeline
        .rows
        .iter()
        .find(|r| r.thread.is_some() && y >= r.top && y < r.top + cfg.lane_header_h)
        .and_then(|r| r.thread)
}

/// Куда встанет переносимая дорожка `thread` под точкой `p`: рядом с
/// дорожкой своей группы (закреплённые / остальные) под курсором — перед
/// ней в верхней половине, после — в нижней.
fn lane_drop(st: &ProfState, body: Rect, thread: u32, p: Pos2) -> Option<(u32, bool)> {
    let pinned = st.lane(thread)?.pinned;
    let y = p.y - body.top() + st.scroll_y;
    let rows = st.timeline.rows.iter().filter(|r| {
        r.thread
            .is_some_and(|t| st.lane(t).is_some_and(|q| q.pinned == pinned))
    });
    let mut last = None;
    for r in rows {
        let t = r.thread?;
        if y < r.top + r.height * 0.5 {
            return (t != thread).then_some((t, false));
        }
        last = Some(t);
    }
    last.filter(|&t| t != thread).map(|t| (t, true))
}

/// Дорожка памяти: сумма пулов или один пул.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum MemRow {
    /// Вся память (есть, только когда пулов несколько).
    Total,
    /// Пул (id колсайта пула; 0 — общий пул кучи).
    Pool(u32),
}

/// Строка раскладки: дорожка потока, график или память.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Row {
    pub thread: Option<u32>,
    pub series: Option<usize>,
    pub mem: Option<MemRow>,
    /// Экранный верх (после прокрутки).
    pub top: f32,
    pub height: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct LaneHeader {
    name: Arc<Galley>,
    count: Arc<Galley>,
    count_value: usize,
    at: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct PlotHeader {
    name: Arc<Galley>,
    value: Option<Arc<Galley>>,
    value_bits: u64,
    at: f64,
}

/// Кэши таймлайна: раскладка строк, сетка столбиков, галлеи заголовков и
/// линейки.
#[derive(Debug, Default)]
pub(crate) struct TimelineCache {
    pub rows: Vec<Row>,
    mesh: Option<Arc<Mesh>>,
    headers: HashMap<u32, LaneHeader>,
    plots: Vec<Option<PlotHeader>>,
    mem_headers: HashMap<MemRow, PlotHeader>,
    /// Огибающая ряда памяти текущей дорожки (буфер на кадр).
    mem_env: Vec<MemBucket>,
    /// Огибающие графиков по индексу ряда и их ключи `(поколение
    /// захвата, окно, корзин)`: окно и данные стоят — огибающая та же.
    plot_envs: Vec<(PlotEnvKey, Vec<SeriesBucket>)>,
    /// Галлеи длительностей подписей зон (по длительности, округлённой
    /// до трёх значащих цифр); сбрасываются вместе с кэшем подписей.
    durations: HashMap<u64, Arc<Galley>>,
    /// Анимация высоты дорожек потоков.
    lane_heights: HashMap<u32, LaneAnim>,
    ticks: Vec<Option<Arc<Galley>>>,
    tick_key: (u64, usize),
    anchor: Option<(u64, Arc<Galley>)>,
    /// Галлеи отдельных символов абсолютных подписей линейки.
    glyphs: GlyphCache,
    /// Плашка «К живому +Δ»: подпись, галлеи символов шрифта панели и
    /// «+Δ» по округлённому значению.
    go_live: Option<Arc<Galley>>,
    pill_glyphs: GlyphCache,
    pill_ahead: Option<(u64, Arc<Galley>)>,
    /// Буфер текста подписи.
    label_buf: String,
    /// Абсолютные подписи линейки по номеру отметки (`t / шаг`); ключ —
    /// шаг, режим, единица, база стенных часов.
    abs_ticks: HashMap<i64, Arc<Galley>>,
    abs_key: (u64, u8, bool, i128),
    frame_labels: HashMap<u64, Arc<Galley>>,
    /// Устойчивые шкалы дорожек памяти и графиков.
    mem_scales: HashMap<MemRow, YScale>,
    plot_scales: Vec<YScale>,
    /// Подписи осей Y: `(дорожка, край) → (значение, галлея)`.
    axis_labels: HashMap<(AxisRow, bool), (u64, Arc<Galley>)>,
}

/// Высота дорожки потока: от `from` к `to` с момента `t0` (часы
/// панели); `cur` — на этом кадре.
#[derive(Copy, Clone, Debug)]
struct LaneAnim {
    from: f32,
    to: f32,
    t0: f64,
    cur: f32,
}

/// Ключ огибающей графика: поколение захвата, окно, корзин.
type PlotEnvKey = (u64, u64, u64, usize);

/// Дорожка с осью Y (ключ кэша подписей).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
enum AxisRow {
    Mem(MemRow),
    Plot(usize),
}

impl TimelineCache {
    /// Подпись оси `(row, top)` для значения `bits` (галлея — заново,
    /// только когда значение сменилось).
    fn axis_label(
        &mut self,
        painter: &egui::Painter,
        theme: &ProfTheme,
        row: AxisRow,
        top: bool,
        bits: u64,
        text: impl FnOnce() -> String,
    ) -> Arc<Galley> {
        let e = self.axis_labels.entry((row, top)).or_insert_with(|| {
            (
                bits ^ 1,
                painter.layout_no_wrap(
                    String::new(),
                    theme.font_small.clone(),
                    Color32::PLACEHOLDER,
                ),
            )
        });
        if e.0 != bits {
            *e = (
                bits,
                painter.layout_no_wrap(text(), theme.font_small.clone(), Color32::PLACEHOLDER),
            );
        }
        Arc::clone(&e.1)
    }
}

/// Отображение время ↔ x.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Xf {
    pub left: f32,
    pub width: f32,
    pub start: f64,
    pub span: f64,
}

impl Xf {
    pub fn new(rect: Rect, start: f64, span: f64) -> Self {
        Self {
            left: rect.left(),
            width: rect.width().max(1.0),
            start,
            span: span.max(1e-9),
        }
    }

    #[inline]
    pub fn xf(&self, t: f64) -> f32 {
        let v = (t - self.start) / self.span * f64::from(self.width);
        (f64::from(self.left) + v.clamp(-1e7, 1e7)) as f32
    }

    #[inline]
    pub fn x(&self, t: u64) -> f32 {
        self.xf(t as f64)
    }

    #[inline]
    pub fn t(&self, x: f32) -> f64 {
        self.start + f64::from(x - self.left) / f64::from(self.width) * self.span
    }

    /// Момент под `x`, округлённый вверх до целых нс (≥ 0).
    #[inline]
    pub fn t_ceil(&self, x: f32) -> u64 {
        let t = self.t(x);
        if t <= 0.0 {
            0
        } else if t >= u64::MAX as f64 {
            u64::MAX
        } else {
            t.ceil() as u64
        }
    }

    /// Окно запросов.
    pub fn range(&self) -> TimeRange {
        let s = self.start.max(0.0).floor() as u64;
        let e = (self.start + self.span).max(0.0).ceil() as u64;
        TimeRange::new(s, e.max(s).saturating_add(1))
    }
}

/// Нарисовать таймлайн в `rect`.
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
    st.hover = None;
    st.debug.lanes_animating = 0;
    st.debug.visited_zones = 0;
    st.debug.lock_wait_steps = 0;
    st.debug.mem_buckets = 0;
    st.debug.plot_buckets = 0;
    st.debug.duration_labels = 0;
    st.debug.bars = 0;
    st.debug.merged_runs = 0;
    st.debug.dimmed_bars = 0;
    st.debug.label_layouts = 0;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme.lane_bg);
    if rect.width() < 4.0 || rect.height() < cfg.ruler_h + 2.0 {
        st.body_rect = Rect::NOTHING;
        st.timeline_area = Rect::NOTHING;
        return;
    }
    st.timeline_area = rect;
    let ruler = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + cfg.ruler_h));
    let body = Rect::from_min_max(
        pos2(rect.left(), ruler.bottom()),
        pos2(rect.right() - SCROLLBAR_W, rect.bottom()),
    );
    let sb = Rect::from_min_max(pos2(body.right(), body.top()), rect.max);
    st.body_rect = body;

    // ── Раскладка строк (в координатах содержимого) ────────────────────
    let total_h = layout_rows(cap, cfg, st);
    let max_scroll = (total_h - body.height()).max(0.0);
    // Переход к зоне (поиск ▲▼): её строка — в видимой части дорожек.
    if let Some((tid, depth)) = st.scroll_to.take()
        && let Some(row) = st.timeline.rows.iter().find(|r| r.thread == Some(tid))
    {
        let y = row.top + cfg.lane_header_h + f32::from(depth) * cfg.row_h;
        if y - cfg.lane_header_h < st.scroll_y {
            st.scroll_y = y - cfg.lane_header_h;
        } else if y + cfg.row_h > st.scroll_y + body.height() {
            st.scroll_y = y + cfg.row_h - body.height() + 4.0;
        }
    }

    // ── Ввод ────────────────────────────────────────────────────────────
    let area = Rect::from_min_max(rect.min, pos2(body.right(), rect.bottom()));
    let resp = ui.interact(area, id.with("timeline"), Sense::click_and_drag());
    resp.widget_info(|| {
        WidgetInfo::labeled(Role::Canvas, true, theme.strings.a11y_timeline.as_ref())
    });
    let window_before = st.cam.goal();
    handle_input(ui, &resp, body, cfg, st, ev);
    st.debug.mem_scale = 0;
    st.scroll_y = st.scroll_y.clamp(0.0, max_scroll);
    scrollbar(ui, id, sb, body, total_h, theme, st);
    st.scroll_y = st.scroll_y.clamp(0.0, max_scroll);
    for row in &mut st.timeline.rows {
        row.top += body.top() - st.scroll_y;
    }
    if st.cam.goal() != window_before {
        ev.window_changed = Some(st.window_target());
    }

    let xf = Xf::new(body, st.cam.start, st.cam.span);
    let win = xf.range();
    let now = cap.end_ns();
    let pointer = resp
        .hover_pos()
        .filter(|p| body.contains(*p) && !resp.dragged());

    // ── Фон, сетка, линейка ────────────────────────────────────────────
    let body_painter = painter.with_clip_rect(body);
    for (i, row) in st.timeline.rows.iter().enumerate() {
        let r = Rect::from_min_size(pos2(body.left(), row.top), vec2(body.width(), row.height));
        if r.bottom() < body.top() || r.top() > body.bottom() {
            continue;
        }
        let bg = if i % 2 == 0 {
            theme.lane_bg
        } else {
            theme.lane_bg_alt
        };
        body_painter.rect_filled(r, 0.0, bg);
    }
    ruler_and_grid(&painter, ruler, body, &xf, cap, cfg, theme, st);
    detached_bands(&body_painter, body, &xf, cap, theme);
    frame_markers(&body_painter, body, &xf, cap, theme, st, false);

    // ── Зоны ────────────────────────────────────────────────────────────
    let mesh_idx = body_painter.add(Shape::Noop);
    let mut mesh_arc = st.timeline.mesh.take().unwrap_or_default();
    {
        let mesh = take_mesh(&mut mesh_arc);
        let font_label = cfg.density.label_font(&theme.font_label);
        if st
            .labels
            .validate(&painter, &font_label, cfg.max_label_cache)
            || st.timeline.durations.len() > cfg.max_label_cache
        {
            st.timeline.durations.clear();
        }
        let c = Ctx {
            painter: &body_painter,
            body,
            xf,
            win,
            now,
            pointer,
            cfg,
            theme,
            font_label,
        };
        let mut selected_rect = None;
        for ri in 0..st.timeline.rows.len() {
            let row = st.timeline.rows[ri];
            if row.top > body.bottom() || row.top + row.height < body.top() {
                continue;
            }
            if let Some(tid) = row.thread
                && let Some(lane) = cap.lane(tid)
            {
                draw_lane(&c, cap, lane, row, mesh, st, &mut selected_rect);
            } else if let Some(si) = row.series {
                draw_plot(&c, cap, si, row, mesh, st);
            } else if let Some(m) = row.mem {
                draw_mem(&c, cap, m, row, mesh, st);
            }
        }
        if let Some(r) = selected_rect {
            body_painter.rect_stroke(
                r,
                f32::from(theme.bar_rounding),
                Stroke::new(2.0, theme.selected_outline),
                StrokeKind::Outside,
            );
        }
        if let Some(Hit::Zone { rect: r, .. } | Hit::Run { rect: r, .. }) = st.hover {
            body_painter.rect_stroke(
                r,
                f32::from(theme.bar_rounding),
                Stroke::new(1.0, theme.hover_outline),
                StrokeKind::Outside,
            );
        }
    }
    body_painter.set(mesh_idx, Shape::mesh(Arc::clone(&mesh_arc)));
    st.timeline.mesh = Some(mesh_arc);
    frame_markers(&body_painter, body, &xf, cap, theme, st, true);
    // Перенос дорожки: линия места вставки.
    if let Some(Gesture::LaneMove {
        drop: Some((t, after)),
        ..
    }) = st.gesture
        && let Some(r) = st.timeline.rows.iter().find(|r| r.thread == Some(t))
    {
        let y = if after {
            r.top + r.height + cfg.lane_gap * 0.5
        } else {
            r.top - cfg.lane_gap * 0.5
        };
        body_painter.hline(body.x_range(), y, Stroke::new(2.0, theme.selection_edge));
    }
    // Линейка под курсором — флажки и меню линейки.
    if st.hover.is_none()
        && !resp.dragged()
        && let Some(p) = resp.hover_pos()
        && ruler.contains(p)
        && p.x <= body.right()
    {
        st.hover = Some(Hit::Ruler { t: xf.t_ceil(p.x) });
    }
    overlays(&painter, ruler, body, &xf, cap, cfg, theme, st);

    if cap.is_empty() {
        painter.text(
            body.center(),
            Align2::CENTER_CENTER,
            if cfg.live {
                theme.strings.empty.as_ref()
            } else {
                theme.strings.empty_snapshot.as_ref()
            },
            theme.font_ui.clone(),
            theme.text_weak,
        );
    }
    if resp.has_focus() {
        painter.rect_stroke(
            area.shrink(1.0),
            0.0,
            Stroke::new(1.0, theme.accent),
            StrokeKind::Inside,
        );
    }

    // ── Живой вид: плашки «К живому» / «удержано», «окно вне истории» ─
    live_overlay(ui, id, body, cap, cfg, theme, st, ev);

    // ── Клики, подсказки, меню ─────────────────────────────────────────
    handle_clicks(ui, &resp, body, cap, cfg, theme, st, ev);
}

/// Раскладка строк в координатах содержимого; возвращает высоту.
fn layout_rows(cap: &Capture, cfg: &ProfConfig, st: &mut ProfState) -> f32 {
    let rows = &mut st.timeline.rows;
    rows.clear();
    // Высота дорожки доезжает до цели за `lane_anim_ms` (замедление к
    // концу): свернуть / развернуть, новая глубина, смена плотности.
    let dur = if cfg.animate {
        f64::from(cfg.lane_anim_ms) / 1000.0
    } else {
        0.0
    };
    let now = st.now_time;
    let heights = &mut st.timeline.lane_heights;
    let mut animating = 0;
    let mut y = 0.0;
    for &tid in &st.order {
        let Some(lane) = cap.lane(tid) else { continue };
        let collapsed = st
            .lane_index
            .get(&tid)
            .is_some_and(|&i| st.lanes[i].collapsed);
        let depth_h = if collapsed {
            0.0
        } else {
            lane.max_depth().max(lane.depth_count()) as f32 * cfg.row_h
        };
        let target = cfg.lane_header_h + depth_h;
        let a = heights.entry(tid).or_insert(LaneAnim {
            from: target,
            to: target,
            t0: now,
            cur: target,
        });
        if a.to != target {
            *a = LaneAnim {
                from: a.cur,
                to: target,
                t0: now,
                cur: a.cur,
            };
        }
        let s = if dur > 0.0 { (now - a.t0) / dur } else { 1.0 };
        if s >= 1.0 || (a.to - a.from).abs() < 0.5 {
            a.cur = a.to;
            a.from = a.to;
        } else {
            a.cur = a.from + (a.to - a.from) * crate::camera::ease_out(s) as f32;
            animating += 1;
        }
        let h = a.cur;
        rows.push(Row {
            thread: Some(tid),
            series: None,
            mem: None,
            top: y,
            height: h,
        });
        y += h + cfg.lane_gap;
    }
    if cfg.show_plots {
        for si in 0..cap.series().len() {
            rows.push(Row {
                thread: None,
                series: Some(si),
                mem: None,
                top: y,
                height: cfg.plot_h,
            });
            y += cfg.plot_h + cfg.lane_gap;
        }
    }
    let m = cap.mem();
    if cfg.show_memory && !m.is_empty() {
        let total = (m.pools().len() > 1).then_some(MemRow::Total);
        let pools = m.pools().iter().map(|p| MemRow::Pool(p.id()));
        for mem in total.into_iter().chain(pools) {
            rows.push(Row {
                thread: None,
                series: None,
                mem: Some(mem),
                top: y,
                height: cfg.memory_h,
            });
            y += cfg.memory_h + cfg.lane_gap;
        }
    }
    st.debug.lanes_animating = animating;
    y
}

#[allow(clippy::too_many_lines)]
fn handle_input(
    ui: &Ui,
    resp: &egui::Response,
    body: Rect,
    cfg: &ProfConfig,
    st: &mut ProfState,
    ev: &mut ProfEvents,
) {
    let width = body.width().max(1.0);
    let p = st.cam_params;
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let anchor_x = pointer
        .filter(|p| body.x_range().contains(p.x))
        .map_or(body.center().x, |p| p.x);
    let frac = f64::from((anchor_x - body.left()) / width);

    if resp.contains_pointer() {
        let wheel = Wheel::read(ui);
        let (smooth, mods) = ui.input(|i| (i.smooth_scroll_delta, i.modifiers));
        // Прокрутка дорожек — сглаженной дельтой egui (Alt+колесо egui
        // сам делает вертикальным).
        // Колесо над заголовком дорожки листает дорожки при любой схеме.
        let plain = !(mods.ctrl || mods.command || mods.shift);
        let over_header = plain && pointer.is_some_and(|p| header_at(st, cfg, body, p).is_some());
        let lanes = mods.alt || over_header || (cfg.wheel_mode == WheelMode::ScrollLanes && plain);
        if lanes {
            st.scroll_y -= smooth.y;
        }
        let mut factor = wheel.ctrl_factor();
        if cfg.wheel_mode == WheelMode::Zoom && !over_header {
            factor *= (-f64::from(wheel.plain_y) * f64::from(cfg.wheel_zoom_speed)).exp();
        }
        if wheel.pan_x != 0.0 || (factor - 1.0).abs() > 1e-9 {
            // Серия шагов колеса — одна запись истории окон.
            st.nav_step(cfg);
        }
        if wheel.pan_x != 0.0 {
            let d = -f64::from(wheel.pan_x) / f64::from(width) * st.cam.span;
            st.pan(d, wheel.pan_animated());
        }
        if (factor - 1.0).abs() > 1e-9 {
            st.zoom_at_frac(factor, frac);
        }
        if wheel.any() || smooth != Vec2::ZERO {
            // Как `ScrollArea`: родитель эту прокрутку уже не получит.
            consume_scroll(ui);
        }
        if ui.input(|i| i.pointer.any_pressed()) {
            // Нажатие ловит брошенное окно.
            st.cam.stop_fling();
        }
    }

    // Жест перетаскивания — по кнопке, модификаторам и месту нажатия:
    // рамка масштаба (средняя кнопка, Ctrl), выделение диапазона (Shift,
    // линейка), иначе сдвиг.
    let t_at = |st: &ProfState, x: f32| {
        let x = x.clamp(body.left(), body.right());
        st.cam.start + f64::from((x - body.left()) / width) * st.cam.span
    };
    if resp.drag_started() {
        let origin = ui
            .input(|i| i.pointer.press_origin())
            .or_else(|| resp.interact_pointer_pos());
        let mods = ui.input(|i| i.modifiers);
        let t0 = origin.map_or(st.cam.start, |o| t_at(st, o.x));
        let on_ruler = origin.is_some_and(|o| o.y < body.top());
        let middle = resp.dragged_by(PointerButton::Middle);
        let header = origin
            .filter(|_| cfg.lane_drag && !middle && !mods.any())
            .and_then(|o| header_at(st, cfg, body, o));
        st.gesture = Some(if let Some(thread) = header {
            Gesture::LaneMove { thread, drop: None }
        } else if middle || mods.ctrl || mods.command {
            Gesture::ZoomBox { t0 }
        } else if !middle && (mods.shift || on_ruler) {
            Gesture::Select { t0 }
        } else {
            Gesture::Pan
        });
        if st.gesture == Some(Gesture::Pan) {
            st.nav_step(cfg);
        }
    }
    let dragging =
        resp.dragged_by(PointerButton::Primary) || resp.dragged_by(PointerButton::Middle);
    let at = resp.interact_pointer_pos();
    match st.gesture {
        Some(Gesture::Select { t0 }) if dragging => {
            if let Some(p) = at {
                let t = t_at(st, p.x);
                let (a, b) = (t0.min(t).max(0.0), t0.max(t).max(0.0));
                let (a, b) = (a.floor() as u64, b.ceil() as u64);
                st.set_selection(Some(TimeRange::new(a, b.max(a + 1))));
                if cfg.live {
                    st.detach();
                }
            }
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        Some(Gesture::ZoomBox { t0 }) if dragging => {
            if let Some(p) = at {
                let t = t_at(st, p.x);
                st.zoom_box = Some((t0.min(t), t0.max(t)));
            }
            ui.ctx().set_cursor_icon(CursorIcon::ZoomIn);
        }
        Some(Gesture::LaneMove { thread, .. }) if dragging => {
            let drop = at.and_then(|p| lane_drop(st, body, thread, p));
            st.gesture = Some(Gesture::LaneMove { thread, drop });
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        _ if dragging => {
            let d = drag_step(ui, resp);
            if d.x != 0.0 {
                st.pan(-f64::from(d.x) / f64::from(width) * st.cam.span, false);
            }
            st.scroll_y -= d.y;
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        _ => {}
    }
    if resp.drag_stopped_by(PointerButton::Primary) || resp.drag_stopped_by(PointerButton::Middle) {
        match st.gesture.take() {
            Some(Gesture::ZoomBox { .. }) => {
                if let Some((a, b)) = st.zoom_box.take()
                    && ((b - a) / st.cam.span * f64::from(width)) as f32 >= MIN_BOX_PX
                {
                    st.fit_raw(a.max(0.0) as u64, b.max(0.0).ceil() as u64, 0.0);
                    ev.window_changed = Some(st.window_target());
                }
            }
            Some(Gesture::Select { .. }) => {}
            Some(Gesture::LaneMove { thread, drop }) => {
                if let Some((target, after)) = drop {
                    st.move_lane_to(thread, target, after);
                }
            }
            Some(Gesture::Pan) | None => {
                // Бросок: скорость отпускания; иначе — мягкая граница.
                let v = ui.input(|i| i.pointer.velocity()).x;
                st.cam.fling(v, width, &p);
            }
        }
    }
    if resp.clicked() || resp.drag_started() {
        resp.request_focus();
    }
    if resp.has_focus() {
        // Стрелки — сдвиг и масштаб окна, а не переход фокуса к соседним
        // виджетам панели (кнопки над таймлайном). Фильтр действует со
        // следующего кадра после получения фокуса; в этом кадре переход,
        // уже назначенный egui, отменяется.
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                resp.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..egui::EventFilter::default()
                },
            );
        });
        let arrow = ui.input(|i| {
            [
                Key::ArrowUp,
                Key::ArrowDown,
                Key::ArrowLeft,
                Key::ArrowRight,
            ]
            .iter()
            .any(|&k| i.key_pressed(k))
        });
        if arrow {
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
    }
    // Кнопки мыши «назад/вперёд» — история окон.
    if resp.clicked_by(PointerButton::Extra1) {
        st.navigate(true);
    }
    if resp.clicked_by(PointerButton::Extra2) {
        st.navigate(false);
    }

    let keys_active =
        resp.has_focus() || (resp.contains_pointer() && !ui.ctx().egui_wants_keyboard_input());
    if !keys_active {
        st.key_hold = 0.0;
        return;
    }
    let (back, fwd) = ui.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::ALT, Key::ArrowLeft),
            i.consume_key(egui::Modifiers::ALT, Key::ArrowRight),
        )
    });
    if back {
        st.navigate(true);
    }
    if fwd {
        st.navigate(false);
    }
    let (dt, w, s, a, d, left, right, up, down) = ui.input(|i| {
        (
            i.stable_dt.clamp(0.0, 0.1),
            i.key_down(Key::W),
            i.key_down(Key::S),
            i.key_down(Key::A),
            i.key_down(Key::D),
            i.key_pressed(Key::ArrowLeft),
            i.key_pressed(Key::ArrowRight),
            i.key_pressed(Key::ArrowUp),
            i.key_pressed(Key::ArrowDown),
        )
    });
    let dt = f64::from(dt);
    if w != s || a != d || left || right || up || down {
        // Серия шагов клавишами — одна запись истории окон.
        st.nav_step(cfg);
    }
    // W/S/A/D (как в Tracy) — с разгоном: ×1 … ×4 за полсекунды
    // удержания.
    let mut held = false;
    let boost = 1.0 + 3.0 * (st.key_hold / KEY_RAMP_S).min(1.0);
    if w != s {
        let sign = if w { -1.0 } else { 1.0 };
        st.zoom_at_frac(
            (sign * f64::from(cfg.key_zoom_rate) * boost * dt).exp(),
            frac,
        );
        held = true;
    }
    if a != d {
        let sign = if a { -1.0 } else { 1.0 };
        st.pan(
            sign * f64::from(cfg.key_pan_rate) * boost * dt * st.cam.span,
            false,
        );
        held = true;
    }
    st.key_hold = if held { st.key_hold + dt } else { 0.0 };
    // Стрелки — шагами, анимированно.
    if left {
        st.pan(-0.1 * st.cam.goal().1, true);
    }
    if right {
        st.pan(0.1 * st.cam.goal().1, true);
    }
    if up || down {
        st.zoom_at_frac(if up { 0.8 } else { 1.25 }, 0.5);
    }
    if held {
        ui.ctx().request_repaint();
    }
}

fn scrollbar(
    ui: &Ui,
    id: Id,
    sb: Rect,
    body: Rect,
    total_h: f32,
    theme: &ProfTheme,
    st: &mut ProfState,
) {
    let painter = ui.painter_at(sb);
    painter.rect_filled(sb, 0.0, theme.scroll_track);
    if total_h <= body.height() || sb.height() < 4.0 {
        return;
    }
    let ratio = body.height() / total_h;
    let thumb_h = (sb.height() * ratio).max(16.0).min(sb.height());
    let travel = (sb.height() - thumb_h).max(1.0);
    let max_scroll = (total_h - body.height()).max(1.0);
    let resp = ui.interact(sb, id.with("vscroll"), Sense::click_and_drag());
    if resp.contains_pointer() {
        // Колесо над полосой прокрутки листает дорожки при любой схеме.
        let d = ui.input(|i| i.smooth_scroll_delta.y);
        if d != 0.0 {
            st.scroll_y -= d;
            consume_scroll(ui);
        }
    }
    if resp.dragged() {
        st.scroll_y += resp.drag_delta().y * max_scroll / travel;
    } else if resp.clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        let f = ((p.y - sb.top() - thumb_h / 2.0) / travel).clamp(0.0, 1.0);
        st.scroll_y = f * max_scroll;
    }
    let y = sb.top() + (st.scroll_y / max_scroll).clamp(0.0, 1.0) * travel;
    let thumb = Rect::from_min_size(pos2(sb.left() + 1.0, y), vec2(sb.width() - 2.0, thumb_h));
    let color = if resp.hovered() || resp.dragged() {
        theme.accent
    } else {
        theme.scroll_thumb
    };
    painter.rect_filled(thumb, 3.0, color);
}

// ── Линейка и сетка ─────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn ruler_and_grid(
    painter: &egui::Painter,
    ruler: Rect,
    body: Rect,
    xf: &Xf,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
) {
    painter.rect_filled(ruler, 0.0, theme.ruler_bg);
    painter.hline(
        ruler.x_range(),
        ruler.bottom() - 0.5,
        Stroke::new(1.0, theme.separator),
    );
    let min_step = xf.span / f64::from(xf.width) * f64::from(cfg.min_tick_px);
    let step = nice_step(min_step);
    let unit = tick_unit(step);
    let clock = RulerClock::of(cap, cfg, st);
    let tl = &mut st.timeline;
    let key = (step.to_bits(), unit.decimals);
    if tl.tick_key != key {
        tl.tick_key = key;
        tl.ticks.clear();
    }
    let big = clock.big(xf);
    // Абсолютные подписи — кэш по номеру отметки (`t / шаг`): подпись
    // не зависит от окна. Новая подпись собирается из галлей отдельных
    // символов (кэш по символу) без раскладки текста — сколько бы новых
    // отметок ни въехало в окно (сдвиг, бросок, скачок окна).
    let absolute = clock.mode != RulerMode::Offsets;
    if absolute {
        let stale = tl.glyphs.validate(painter, &theme.font_small);
        let abs_key = (step.to_bits(), clock.mode as u8, big, clock.base());
        if stale || tl.abs_key != abs_key || tl.abs_ticks.len() > 512 {
            // Шаг, режим, атлас или шрифт сменились — подписи заново.
            tl.abs_key = abs_key;
            tl.abs_ticks.clear();
        }
    }
    let mut buf = std::mem::take(&mut tl.label_buf);
    let anchor = (xf.start / step).floor() * step;
    let px_step = step / xf.span * f64::from(xf.width);
    let minor = if px_step >= 40.0 { 5 } else { 1 };
    let right = f64::from(ruler.right());
    let grid = Stroke::new(1.0, theme.grid);
    let tick = Stroke::new(1.0, theme.ruler_tick);
    let label_y = |g: &Galley| ruler.top() + (ruler.height() - 9.0) / 2.0 - line_center_y(g);
    let body_painter = painter.with_clip_rect(body);
    // Правый край последней подписи: подписи не наползают друг на друга.
    let mut last_right = f32::NEG_INFINITY;
    let mut k = 0usize;
    loop {
        let t = anchor + k as f64 * step;
        let x = xf.xf(t);
        if f64::from(x) > right || k > 10_000 {
            break;
        }
        for m in 1..minor {
            let xm = xf.xf(t + step * m as f64 / minor as f64);
            if xm >= ruler.left() && xm <= ruler.right() {
                painter.vline(xm, (ruler.bottom() - 4.0)..=ruler.bottom(), tick);
            }
        }
        if x >= ruler.left() {
            painter.vline(x, (ruler.bottom() - 9.0)..=ruler.bottom(), tick);
            body_painter.vline(x, body.y_range(), grid);
            if absolute {
                // Номер отметки на оси: подпись не зависит от окна.
                let n = (t / step).round();
                let g = match tl.abs_ticks.get(&(n as i64)) {
                    Some(g) => Arc::clone(g),
                    None => {
                        buf.clear();
                        clock.write(&mut buf, n * step, step, big);
                        let g = tl.glyphs.compose(painter, &theme.font_small, &buf);
                        tl.abs_ticks.insert(n as i64, Arc::clone(&g));
                        g
                    }
                };
                let w = g.size().x;
                if x + 3.0 + w < ruler.right() && x + 3.0 >= last_right + 6.0 {
                    last_right = x + 3.0 + w;
                    let y = label_y(&g);
                    painter.galley(pos2(x + 3.0, y), g, theme.ruler_text);
                }
            } else if k > 0 {
                while tl.ticks.len() <= k {
                    tl.ticks.push(None);
                }
                let g = tl.ticks[k].get_or_insert_with(|| {
                    let mut s = String::new();
                    write_offset(&mut s, k as f64 * step, unit);
                    painter.layout_no_wrap(s, theme.font_small.clone(), Color32::PLACEHOLDER)
                });
                let g = Arc::clone(g);
                if x + 3.0 + g.size().x < ruler.right() {
                    let y = label_y(&g);
                    painter.galley(pos2(x + 3.0, y), g, theme.ruler_text);
                }
            }
        }
        k += 1;
    }
    tl.label_buf = buf;
    if absolute {
        return;
    }
    // Абсолютное начало отсчёта подписей — слева.
    let anchor_ns = anchor.max(0.0) as u64;
    let rel = anchor_ns.saturating_sub(cap.start_ns().min(anchor_ns));
    let g = match &tl.anchor {
        Some((a, g)) if *a == rel => Arc::clone(g),
        _ => {
            let mut s = String::new();
            write_timestamp(&mut s, rel);
            let g = painter.layout_no_wrap(s, theme.font_small.clone(), Color32::PLACEHOLDER);
            tl.anchor = Some((rel, Arc::clone(&g)));
            g
        }
    };
    let r = Rect::from_min_size(ruler.min, vec2(g.size().x + 8.0, ruler.height() - 9.0));
    painter.rect_filled(r, 0.0, theme.ruler_bg);
    let y = r.center().y - line_center_y(&g);
    painter.galley(pos2(r.left() + 4.0, y), g, theme.frame_label);
}

/// Галлеи отдельных символов (подписи линейки из символов): ASCII — по
/// индексу, прочие (`µ`, `–`) — по символу; сбрасываются вместе с
/// атласом глифов, шрифтом и масштабом.
#[derive(Debug, Default)]
pub(crate) struct GlyphCache {
    check: LabelCache,
    ascii: Vec<Option<Arc<Galley>>>,
    other: HashMap<char, Arc<Galley>>,
}

impl GlyphCache {
    /// Сверить с атласом и шрифтом; `true` — кэш сброшен.
    fn validate(&mut self, painter: &egui::Painter, font: &egui::FontId) -> bool {
        let stale = self.check.validate(painter, font, usize::MAX) || self.ascii.is_empty();
        if stale {
            self.ascii.clear();
            self.ascii.resize(128, None);
            self.other.clear();
        }
        stale
    }

    fn get(&mut self, painter: &egui::Painter, font: &egui::FontId, c: char) -> &Arc<Galley> {
        let make = || painter.layout_no_wrap(c.to_string(), font.clone(), Color32::PLACEHOLDER);
        match usize::try_from(u32::from(c)).ok().filter(|&i| i < 128) {
            Some(i) => self.ascii[i].get_or_insert_with(make),
            None => self.other.entry(c).or_insert_with(make),
        }
    }

    /// Галлея текста из галлей отдельных символов — без раскладки
    /// текста: строки символов со сдвигом (до целого пикселя, как у
    /// отдельной галлеи в тесселяторе egui) в копии галлеи первого символа.
    fn compose(&mut self, painter: &egui::Painter, font: &egui::FontId, text: &str) -> Arc<Galley> {
        let ppp = painter.pixels_per_point();
        let first = text.chars().next().unwrap_or(' ');
        let mut g: Galley = (**self.get(painter, font, first)).clone();
        g.rows.clear();
        let (mut x, mut h) = (0.0f32, 0.0f32);
        let (mut nv, mut ni) = (0, 0);
        let mut bounds = Rect::NOTHING;
        for c in text.chars() {
            let cg = self.get(painter, font, c);
            let dx = (x * ppp).round() / ppp;
            if c != ' ' {
                for r in &cg.rows {
                    let mut pr = r.clone();
                    pr.pos.x += dx;
                    bounds = bounds.union(r.visuals.mesh_bounds.translate(pr.pos.to_vec2()));
                    nv += r.visuals.mesh.vertices.len();
                    ni += r.visuals.mesh.indices.len();
                    g.rows.push(pr);
                }
            }
            x += cg.size().x;
            h = h.max(cg.size().y);
        }
        g.rect = Rect::from_min_size(Pos2::ZERO, vec2(x, h));
        g.mesh_bounds = bounds;
        g.num_vertices = nv;
        g.num_indices = ni;
        g.job = Arc::new(egui::text::LayoutJob::simple_singleline(
            text.to_owned(),
            font.clone(),
            Color32::PLACEHOLDER,
        ));
        Arc::new(g)
    }
}

/// Часы линейки: режим подписей и база стенных часов.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct RulerClock {
    pub mode: RulerMode,
    /// Стенные часы: настенное время нуля оси, нс от UNIX-эпохи, и сдвиг
    /// от UTC, мин.
    wall: Option<(u64, i32)>,
}

impl RulerClock {
    /// Режим панели (меню линейки) или конфига; стенные часы без
    /// настенного времени записи — время от начала.
    pub fn of(cap: &Capture, cfg: &ProfConfig, st: &ProfState) -> Self {
        let mode = st.ruler_mode.unwrap_or(cfg.ruler_mode);
        let wall = cap
            .info()
            .map(|i| i.wall_unix_ns)
            .filter(|&w| w > 0)
            .map(|w| (w, cfg.wall_clock_utc_offset_min));
        match (mode, wall) {
            (RulerMode::WallClock, None) => Self {
                mode: RulerMode::FromStart,
                wall: None,
            },
            _ => Self { mode, wall },
        }
    }

    /// Ключ базы (для кэша подписей).
    fn base(&self) -> i128 {
        match (self.mode, self.wall) {
            (RulerMode::WallClock, Some((w, off))) => {
                i128::from(w) + i128::from(off) * 60_000_000_000
            }
            _ => 0,
        }
    }

    /// Подписи окна в секундах (иначе — в единицах шага).
    pub fn big(&self, xf: &Xf) -> bool {
        xf.start.abs().max((xf.start + xf.span).abs()) >= 1e9
    }

    /// Дописать момент `t` (нс оси захвата) с точностью шага `step`:
    /// время от начала записи (ноль оси) — `12.34 s` / `250 ms`, стенные
    /// часы — `14:03:12.25`. Смещения — как время от начала.
    pub fn write(&self, out: &mut String, t: f64, step: f64, big: bool) {
        if let (RulerMode::WallClock, Some(_)) = (self.mode, self.wall) {
            let ns = self.base() + t.round() as i128;
            let tod = ns.rem_euclid(86_400_000_000_000) as u64;
            let d = frac_digits(step);
            let div = 10u64.pow(9 - d as u32);
            let units = tod / div;
            let per_sec = 10u64.pow(d as u32);
            let secs = units / per_sec;
            let _ = write!(
                out,
                "{:02}:{:02}:{:02}",
                secs / 3600,
                (secs / 60) % 60,
                secs % 60
            );
            if d > 0 {
                let _ = write!(out, ".{:0d$}", units % per_sec);
            }
            return;
        }
        let (div, d, suffix) = if big {
            (1e9, frac_digits(step), "s")
        } else {
            let u = tick_unit(step);
            (u.div, u.decimals, u.suffix)
        };
        // Целыми: число в единицах последнего знака — без форматирования
        // дробных (подписи линейки пишутся на каждом кадре).
        let scaled = t / div * 10f64.powi(d as i32);
        if scaled.is_finite() && scaled.abs() < 9e15 {
            write_fixed(out, scaled.round() as i64, d);
            out.push(' ');
            out.push_str(suffix);
        } else {
            let _ = write!(out, "{:.d$} {suffix}", t / div);
        }
    }
}

/// Целое `v` в единицах `10^-d` — десятичной записью с `d` знаками после
/// точки (`write_fixed(1234, 2)` → `12.34`).
fn write_fixed(out: &mut String, v: i64, d: usize) {
    if v < 0 {
        out.push('-');
    }
    let mut a = v.unsigned_abs();
    let mut buf = [b'0'; 24];
    let mut i = buf.len();
    let mut digits = 0;
    while a > 0 || digits <= d {
        if digits == d && d > 0 {
            i -= 1;
            buf[i] = b'.';
        }
        i -= 1;
        buf[i] = b'0' + (a % 10) as u8;
        a /= 10;
        digits += 1;
    }
    out.extend(buf[i..].iter().map(|&b| char::from(b)));
}

/// Знаков после запятой в секундах для шага `step_ns` (0…9).
fn frac_digits(step_ns: f64) -> usize {
    if !step_ns.is_finite() || step_ns >= 1e9 * (1.0 - 1e-9) {
        0
    } else {
        (-(step_ns.max(1.0) / 1e9).log10() - 1e-9)
            .ceil()
            .clamp(0.0, 9.0) as usize
    }
}

/// Разрывы «история отсоединена» (`LiveCollector::detach`, аннотация
/// [`prof_core::LiveCollector::DETACHED_ANNOTATION`]): приглушённая полоса
/// во всю высоту с подписью — пропуск осознанный, не потеря данных.
fn detached_bands(painter: &egui::Painter, body: Rect, xf: &Xf, cap: &Capture, theme: &ProfTheme) {
    let end = xf.start + xf.span;
    for a in cap.annotations() {
        if a.user || a.text != prof_core::LiveCollector::DETACHED_ANNOTATION {
            continue;
        }
        if (a.end_ns as f64) < xf.start || (a.start_ns as f64) > end {
            continue;
        }
        let (l, r) = (
            xf.x(a.start_ns).max(body.left()),
            xf.x(a.end_ns).min(body.right()),
        );
        // Узкий разрыв — хотя бы линия.
        let band = Rect::from_x_y_ranges(l..=r.max(l + 2.0), body.y_range());
        painter.rect_filled(
            band,
            0.0,
            egui_mods_core::color::with_alpha(theme.text_weak, 36),
        );
        let g = painter.layout_no_wrap(
            theme.strings.detached.to_string(),
            theme.font_small.clone(),
            theme.text_weak,
        );
        if g.size().x + 8.0 <= band.width() {
            painter.galley(
                pos2(band.left() + 4.0, body.top() + 2.0),
                g,
                theme.text_weak,
            );
        }
    }
}

/// Отметки кадров: `labels == false` — линии (под зонами), `true` —
/// подписи «#n · длительность» у широких кадров (поверх дорожек).
fn frame_markers(
    painter: &egui::Painter,
    body: Rect,
    xf: &Xf,
    cap: &Capture,
    theme: &ProfTheme,
    st: &mut ProfState,
    labels: bool,
) {
    let Some(fs) = st.frames_of(cap) else { return };
    // Отметки есть только у непрерывного набора; разрывный рисует полоса
    // кадров.
    let marks = fs.marks();
    if marks.is_empty() {
        return;
    }
    let stroke = Stroke::new(1.0, theme.frame_marker);
    // С предыдущей отметки: кадр, начатый левее окна, тоже подписывается.
    let mut i = marks
        .partition_point(|&m| (m as f64) < xf.start)
        .saturating_sub(usize::from(labels));
    let end = xf.start + xf.span;
    let cache = &mut st.timeline.frame_labels;
    if cache.len() > 512 {
        cache.clear();
    }
    while i < marks.len() && (marks[i] as f64) <= end {
        let x = xf.x(marks[i]);
        if !labels {
            painter.vline(x, body.y_range(), stroke);
        } else if let Some(&next) = marks.get(i + 1) {
            let x_next = xf.x(next);
            let (l, r) = (x.max(body.left()), x_next.min(body.right()));
            if r - l >= 90.0 {
                let n = fs.frame_number(i);
                let g = cache.entry(n).or_insert_with(|| {
                    let mut s = String::new();
                    let _ = write!(s, "#{n} · ");
                    write_duration(&mut s, next - marks[i]);
                    painter.layout_no_wrap(s, theme.font_small.clone(), Color32::PLACEHOLDER)
                });
                if g.size().x + 10.0 < r - l {
                    let at = pos2(l + 4.0, body.top() + 1.0);
                    let bg = Rect::from_min_size(at - vec2(2.0, 0.0), g.size() + vec2(4.0, 0.0));
                    painter.rect_filled(
                        bg,
                        2.0,
                        egui_mods_core::color::with_alpha(theme.ruler_bg, 200),
                    );
                    painter.galley(at, Arc::clone(g), theme.frame_label);
                }
            }
        }
        // LOD: следующая отметка — не ближе 3 px (подписи — не ближе 90).
        let t_next = xf.t(x + if labels { 90.0 } else { 3.0 });
        let j = i + marks.tail(i).partition_point(|&m| (m as f64) < t_next);
        i = j.max(i + 1);
    }
}

// ── Дорожки ─────────────────────────────────────────────────────────────

struct Ctx<'a> {
    painter: &'a egui::Painter,
    body: Rect,
    xf: Xf,
    win: TimeRange,
    now: u64,
    pointer: Option<Pos2>,
    cfg: &'a ProfConfig,
    theme: &'a ProfTheme,
    /// Шрифт подписей зон (плотность строк).
    font_label: egui::FontId,
}

fn draw_lane(
    c: &Ctx<'_>,
    cap: &Capture,
    lane: &Lane,
    row: Row,
    mesh: &mut Mesh,
    st: &mut ProfState,
    selected_rect: &mut Option<Rect>,
) {
    let tid = lane.thread_id();
    let header = Rect::from_min_size(
        pos2(c.body.left(), row.top),
        vec2(c.body.width(), c.cfg.lane_header_h),
    );
    let collapsed = st
        .lane_index
        .get(&tid)
        .is_some_and(|&i| st.lanes[i].collapsed);
    if header.bottom() >= c.body.top() {
        c.painter.rect_filled(header, 0.0, c.theme.lane_header_bg);
        draw_lane_header(c, lane, header, collapsed, st);
        if c.cfg.show_messages {
            draw_messages(c, lane, header, mesh, st);
        }
        // Ожидания блокировок этим потоком — полоса внизу заголовка.
        let band = Rect::from_min_max(
            pos2(header.left(), header.bottom() - 3.0),
            header.right_bottom(),
        );
        draw_lock_waits(c, cap, tid, band, header.bottom(), mesh, st);
        if st.hover.is_none() && c.pointer.is_some_and(|p| header.contains(p)) {
            st.hover = Some(Hit::LaneHeader { thread: tid });
        }
    }
    // Свёрнута (и анимация сворачивания кончилась) — только заголовок.
    let lane_bottom = row.top + row.height;
    if collapsed && lane_bottom <= header.bottom() + 0.5 {
        return;
    }
    let depths = lane.depth_count();
    for depth in 0..depths {
        let y0 = header.bottom() + depth as f32 * c.cfg.row_h;
        // Высота дорожки анимируется — строки, ещё не вошедшие целиком,
        // не рисуются (дорожки ниже едут плавно, строки появляются по одной).
        if y0 > c.body.bottom() || y0 + c.cfg.row_h > lane_bottom + 0.5 {
            break;
        }
        if y0 + c.cfg.row_h < c.body.top() {
            continue;
        }
        walk_depth(c, cap, lane, depth, y0, mesh, st, selected_rect);
    }
}

fn draw_lane_header(c: &Ctx<'_>, lane: &Lane, header: Rect, collapsed: bool, st: &mut ProfState) {
    let tid = lane.thread_id();
    let throttle = f64::from(c.cfg.stats_throttle_ms) / 1000.0;
    let now = st.now_time;
    let font = &c.theme.font_ui;
    let entry = st.timeline.headers.entry(tid);
    let h = match entry {
        std::collections::hash_map::Entry::Occupied(o) => {
            let h = o.into_mut();
            if h.name.job.text != lane.name() {
                h.name = c.painter.layout_no_wrap(
                    lane.name().to_owned(),
                    font.clone(),
                    Color32::PLACEHOLDER,
                );
            }
            if h.count_value != lane.zone_count() && now - h.at >= throttle {
                h.count = count_galley(c, lane.zone_count());
                h.count_value = lane.zone_count();
                h.at = now;
            }
            h
        }
        std::collections::hash_map::Entry::Vacant(v) => v.insert(LaneHeader {
            name: c.painter.layout_no_wrap(
                lane.name().to_owned(),
                font.clone(),
                Color32::PLACEHOLDER,
            ),
            count: count_galley(c, lane.zone_count()),
            count_value: lane.zone_count(),
            at: now,
        }),
    };
    // Треугольник свёрнутости.
    let cy = header.center().y;
    let x = header.left() + 8.0;
    let tri = if collapsed {
        [
            pos2(x - 2.0, cy - 4.0),
            pos2(x - 2.0, cy + 4.0),
            pos2(x + 3.0, cy),
        ]
    } else {
        [
            pos2(x - 4.0, cy - 2.0),
            pos2(x + 4.0, cy - 2.0),
            pos2(x, cy + 3.0),
        ]
    };
    let stroke = Stroke::new(1.2, c.theme.text_weak);
    c.painter.line_segment([tri[0], tri[1]], stroke);
    c.painter.line_segment([tri[1], tri[2]], stroke);
    c.painter.line_segment([tri[2], tri[0]], stroke);
    let name_x = header.left() + 18.0;
    let y = cy - line_center_y(&h.name);
    let name_w = h.name.size().x;
    let color = if lane.is_exited() {
        c.theme.text_weak
    } else {
        c.theme.text
    };
    c.painter
        .galley(pos2(name_x, y), Arc::clone(&h.name), color);
    let y = cy - line_center_y(&h.count);
    c.painter.galley(
        pos2(name_x + name_w + 8.0, y),
        Arc::clone(&h.count),
        c.theme.text_weak,
    );
}

fn count_galley(c: &Ctx<'_>, n: usize) -> Arc<Galley> {
    let mut s = String::new();
    write_count(&mut s, n);
    s.push(' ');
    s.push_str(&c.theme.strings.zones);
    c.painter
        .layout_no_wrap(s, c.theme.font_small.clone(), Color32::PLACEHOLDER)
}

/// Число с разделителями разрядов: `12 345 678`.
pub(crate) fn write_count(out: &mut String, n: usize) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    let mut v = n;
    loop {
        i -= 1;
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    let digits = &buf[i..];
    for (k, d) in digits.iter().enumerate() {
        if k > 0 && (digits.len() - k) % 3 == 0 {
            out.push('\u{202F}');
        }
        out.push(char::from(*d));
    }
}

fn draw_messages(c: &Ctx<'_>, lane: &Lane, header: Rect, mesh: &mut Mesh, st: &mut ProfState) {
    let all = lane.messages();
    let from = all.partition_point(|m| m.time_ns < c.win.start_ns);
    let to = from + all.tail(from).partition_point(|m| m.time_ns < c.win.end_ns);
    let bottom = header.bottom() - 1.0;
    let mut i = from;
    while i < to {
        let m = &all[i];
        let x = c.xf.x(m.time_ns);
        let color = c.theme.level_color(m.level);
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(x - 4.0, bottom - 7.0), color);
        mesh.colored_vertex(pos2(x + 4.0, bottom - 7.0), color);
        mesh.colored_vertex(pos2(x, bottom), color);
        mesh.add_triangle(base, base + 1, base + 2);
        if let Some(p) = c.pointer
            && (p.x - x).abs() <= 4.0
            && p.y >= header.top()
            && p.y <= header.bottom()
        {
            st.hover = lane
                .message_ref(i)
                .map(|reference| Hit::Message { reference });
        }
        // LOD: следующий маркер — не ближе 3 px.
        let t_next = c.xf.t(x + 3.0);
        let j = i + all
            .slice(i..to)
            .partition_point(|m| (m.time_ns as f64) < t_next);
        i = j.max(i + 1);
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_depth(
    c: &Ctx<'_>,
    cap: &Capture,
    lane: &Lane,
    depth: usize,
    y0: f32,
    mesh: &mut Mesh,
    st: &mut ProfState,
    selected_rect: &mut Option<Rect>,
) {
    let zones = lane.zones(depth);
    let r = lane.zone_range(depth, c.win);
    if r.is_empty() {
        return;
    }
    // Крупный масштаб: слитые участки из LOD-пирамиды `prof-core`.
    let max_merged = (f64::from(c.cfg.lod_px) * c.xf.span / f64::from(c.xf.width)) as u64;
    if let Some(runs) = lane.lod_runs(depth, c.win, max_merged) {
        walk_runs(c, cap, lane, depth, runs, y0, mesh, st, selected_rect);
        return;
    }
    let y1 = y0 + c.cfg.row_h - 1.0;
    let hover_row = c.pointer.filter(|p| p.y >= y0 && p.y < y1);
    let lod = c.cfg.lod_px;
    let depth16 = u16::try_from(depth).unwrap_or(u16::MAX);
    let tid = lane.thread_id();
    let search = !st.search_lower.is_empty();
    let clip_l = c.body.left() - 2.0;
    let clip_r = c.body.right() + 2.0;
    // Зоны окна читаются почти подряд: курсор держит текущий кусок
    // хранилища и не спускается по очереди кусков на каждую зону.
    let mut cur = zones.cursor();
    let mut i = r.start;
    let mut visited = 0usize;
    while i < r.end {
        let Some(z) = cur.get(i) else { break };
        visited += 1;
        let end = z.end_or(c.now);
        let x0 = c.xf.x(z.start_ns);
        let x1 = c.xf.x(end);
        if x1 - x0 >= lod {
            draw_zone(
                c,
                cap,
                lane,
                z,
                i,
                depth16,
                x0,
                x1,
                y0,
                y1,
                hover_row,
                mesh,
                st,
                selected_rect,
            );
            i += 1;
            continue;
        }
        // Пачка субпиксельных зон.
        let from = i;
        let mut run_end = end;
        let mut j = i;
        loop {
            let limit_x = c.xf.x(run_end).max(x0) + lod;
            let limit_t = c.xf.t_ceil(limit_x);
            // Тот же курсор: галоп и следующая зона — без нового поиска части.
            let k = Lane::skip_until_with(&mut cur, j, limit_t).min(r.end);
            visited += 1;
            if k > j {
                if let Some(last) = cur.get(k - 1) {
                    run_end = run_end.max(last.end_or(c.now));
                }
                j = k;
            }
            if j >= r.end || c.xf.x(run_end) - x0 >= MAX_RUN_PX {
                break;
            }
            let Some(n) = cur.get(j) else { break };
            visited += 1;
            let n_end = n.end_or(c.now);
            if n.start_ns <= limit_t && c.xf.x(n_end) - c.xf.x(n.start_ns) < lod {
                run_end = run_end.max(n_end);
                j += 1;
                continue;
            }
            break;
        }
        if j == from {
            j = from + 1;
        }
        if j - from == 1 {
            draw_zone(
                c,
                cap,
                lane,
                z,
                from,
                depth16,
                x0,
                x1,
                y0,
                y1,
                hover_row,
                mesh,
                st,
                selected_rect,
            );
        } else {
            let rx0 = x0.max(clip_l);
            let rx1 = c.xf.x(run_end).max(x0 + 1.0).min(clip_r).max(rx0 + 1.0);
            let rect = Rect::from_min_max(pos2(rx0, y0), pos2(rx1, y1));
            let dimmed = search && !st.matches(z.location);
            let fill = if dimmed {
                egui_mods_core::color::mix_toward(c.theme.bar_merged, c.theme.lane_bg, 0.6)
            } else {
                c.theme.bar_merged
            };
            mesh.add_colored_rect(rect, fill);
            st.debug.merged_runs += 1;
            if dimmed {
                st.debug.dimmed_bars += 1;
            }
            if let Some(p) = hover_row
                && p.x >= rect.left()
                && p.x < rect.right()
            {
                st.hover = Some(Hit::Run {
                    thread: tid,
                    depth: depth16,
                    from,
                    to: j,
                    t0: z.start_ns,
                    t1: run_end,
                    rect,
                });
            }
        }
        i = j;
    }
    st.debug.visited_zones += visited;
}

/// Обход глубины по участкам LOD-пирамиды: длинная или одиночная зона —
/// как есть, слитые — одним прямоугольником. Последовательное чтение
/// пирамиды, к зонам — только за длинными (их на ряд не больше
/// `ширина / lod_px`) и за первой зоной пачки при активном поиске. Пачка
/// под курсором делится на куски по [`MAX_RUN_PX`]; зоны куска (для
/// подсказки и клика) ищутся лениво — один раз за кадр.
#[allow(clippy::too_many_arguments)]
fn walk_runs(
    c: &Ctx<'_>,
    cap: &Capture,
    lane: &Lane,
    depth: usize,
    runs: impl Iterator<Item = prof_core::LodRun>,
    y0: f32,
    mesh: &mut Mesh,
    st: &mut ProfState,
    selected_rect: &mut Option<Rect>,
) {
    let zones = lane.zones(depth);
    let y1 = y0 + c.cfg.row_h - 1.0;
    let hover_row = c.pointer.filter(|p| p.y >= y0 && p.y < y1);
    let depth16 = u16::try_from(depth).unwrap_or(u16::MAX);
    let tid = lane.thread_id();
    let search = !st.search_lower.is_empty();
    let clip_l = c.body.left() - 2.0;
    let clip_r = c.body.right() + 2.0;
    // Участки идут по возрастанию номеров зон: курсор (см. `walk_depth`).
    let mut cur = zones.cursor();
    let mut visited = 0usize;
    let mut last = 0usize;
    for run in runs {
        visited += 1;
        last = run.zones.end;
        let x0 = c.xf.x(run.start_ns);
        let x1 = c.xf.x(run.end_ns);
        if run.long || run.zones.len() == 1 {
            let i = run.zones.start;
            if let Some(z) = cur.get(i) {
                draw_zone(
                    c,
                    cap,
                    lane,
                    z,
                    i,
                    depth16,
                    x0,
                    x1,
                    y0,
                    y1,
                    hover_row,
                    mesh,
                    st,
                    selected_rect,
                );
            }
            continue;
        }
        let rx0 = x0.max(clip_l);
        let rx1 = x1.max(x0 + 1.0).min(clip_r).max(rx0 + 1.0);
        let rect = Rect::from_min_max(pos2(rx0, y0), pos2(rx1, y1));
        let dimmed = search
            && cur
                .get(run.zones.start)
                .is_some_and(|z| !st.matches(z.location));
        let fill = if dimmed {
            egui_mods_core::color::mix_toward(c.theme.bar_merged, c.theme.lane_bg, 0.6)
        } else {
            c.theme.bar_merged
        };
        mesh.add_colored_rect(rect, fill);
        st.debug.merged_runs += 1;
        if dimmed {
            st.debug.dimmed_bars += 1;
        }
        if let Some(p) = hover_row
            && p.x >= rect.left()
            && p.x < rect.right()
        {
            // Кусок пачки ≤ MAX_RUN_PX под курсором и его зоны.
            let k = ((p.x - x0.max(clip_l)) / MAX_RUN_PX).floor().max(0.0);
            let cx0 = x0.max(clip_l) + k * MAX_RUN_PX;
            let cx1 = (cx0 + MAX_RUN_PX).min(rx1);
            let t0 = c.xf.t_ceil(cx0).max(run.start_ns);
            let t1 = c.xf.t_ceil(cx1).min(run.end_ns);
            let from = lane
                .skip_until(depth, run.zones.start, t0)
                .clamp(run.zones.start, run.zones.end - 1);
            let to = zones
                .slice(from..run.zones.end)
                .partition_point(|z| z.start_ns < t1)
                .saturating_add(from)
                .max(from + 1)
                .min(run.zones.end);
            let (a, b) = (
                zones.get(from).map_or(t0, |z| z.start_ns),
                zones.get(to - 1).map_or(t1, |z| z.end_ns),
            );
            st.hover = Some(Hit::Run {
                thread: tid,
                depth: depth16,
                from,
                to,
                t0: a,
                t1: b,
                rect: Rect::from_min_max(pos2(cx0, y0), pos2(cx1.max(cx0 + 1.0), y1)),
            });
        }
    }
    // Открытая зона (всегда последняя) в пирамиду не входит.
    if let Some(z) = zones.last().filter(|z| z.is_open())
        && zones.len() > last
        && z.start_ns < c.win.end_ns
    {
        let i = zones.len() - 1;
        let x0 = c.xf.x(z.start_ns);
        let x1 = c.xf.x(z.end_or(c.now));
        draw_zone(
            c,
            cap,
            lane,
            z,
            i,
            depth16,
            x0,
            x1,
            y0,
            y1,
            hover_row,
            mesh,
            st,
            selected_rect,
        );
        visited += 1;
    }
    st.debug.visited_zones += visited;
}

#[allow(clippy::too_many_arguments)]
fn draw_zone(
    c: &Ctx<'_>,
    cap: &Capture,
    lane: &Lane,
    z: &Zone,
    index: usize,
    depth: u16,
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    hover_row: Option<Pos2>,
    mesh: &mut Mesh,
    st: &mut ProfState,
    selected_rect: &mut Option<Rect>,
) {
    let clip_l = c.body.left() - 2.0;
    let clip_r = c.body.right() + 2.0;
    let rx0 = x0.max(clip_l);
    let mut rx1 = x1.max(x0 + 1.0).min(clip_r).max(rx0 + 1.0);
    let full = Rect::from_min_max(pos2(rx0, y0), pos2(rx1, y1));
    // Соседние зоны встык разделяет волосяной зазор.
    if rx1 - rx0 >= 4.0 {
        rx1 -= 1.0;
    }
    let rect = Rect::from_min_max(pos2(rx0, y0), pos2(rx1, y1));
    let end_ns = z.end_or(c.now);
    let dimmed = !st.search_lower.is_empty() && !st.matches(z.location);
    let info = st.loc(cap, c.theme, z.location);
    let (fill, ink) = match info {
        Some(LocInfo {
            color,
            dim,
            ink,
            dim_ink,
            ..
        }) => {
            if dimmed {
                (*dim, *dim_ink)
            } else {
                (*color, *ink)
            }
        }
        None => (c.theme.bar_unknown, c.theme.text_on_light),
    };
    fill_bar(mesh, rect, f32::from(c.theme.bar_rounding), fill);
    st.debug.bars += 1;
    if dimmed {
        st.debug.dimmed_bars += 1;
    }
    if z.is_open() && x1 <= clip_r {
        let m = Rect::from_min_max(pos2((rx1 - 2.0).max(rx0), y0), pos2(rx1, y1));
        mesh.add_colored_rect(m, c.theme.open_marker);
    }
    let zref = ZoneRef {
        thread_id: lane.thread_id(),
        depth,
        start_ns: z.start_ns,
    };
    if st.selected_zone == Some(zref) {
        *selected_rect = Some(full);
    }
    if st.selected_location == Some(z.location) && st.selected_zone != Some(zref) {
        c.painter.rect_stroke(
            full,
            f32::from(c.theme.bar_rounding),
            Stroke::new(1.0, c.theme.location_outline),
            StrokeKind::Inside,
        );
    }
    if let Some(p) = hover_row
        && p.x >= full.left()
        && p.x < full.right()
    {
        st.hover = Some(Hit::Zone {
            zone: zref,
            index,
            rect: full,
        });
    }
    // Подпись.
    let vis_l = rx0.max(c.body.left());
    let vis_r = rx1.min(c.body.right());
    let avail = vis_r - vis_l - 2.0 * LABEL_PAD;
    // Строка обрезана (анимация высоты дорожки) — без подписи.
    let full_row = y1 - y0 >= c.cfg.row_h - 1.5;
    if vis_r - vis_l >= c.cfg.min_label_px && avail > 6.0 && full_row {
        let name = cap
            .location(z.location)
            .map_or("?", |l| label_text(&l.name, &l.function));
        if let Some((g, whole)) = label_galley_full(
            c.painter,
            &mut st.labels,
            &mut st.debug.label_layouts,
            z.location,
            name,
            avail,
            &c.font_label,
        ) {
            let y = (y0 + y1) * 0.5 - ink_center_y(&g);
            let name_w = g.size().x;
            c.painter.galley(pos2(vis_l + LABEL_PAD, y), g, ink);
            // Длительность — после имени, если имя целиком и место есть
            // («имя  1.23 ms», как в Tracy и Perfetto).
            if whole && avail - name_w > DURATION_GAP + 16.0 {
                let d = duration_galley(
                    c.painter,
                    &mut st.timeline.durations,
                    &c.font_label,
                    end_ns.saturating_sub(z.start_ns),
                );
                if name_w + DURATION_GAP + d.size().x <= avail {
                    let y = (y0 + y1) * 0.5 - ink_center_y(&d);
                    c.painter
                        .galley(pos2(vis_l + LABEL_PAD + name_w + DURATION_GAP, y), d, ink);
                    st.debug.duration_labels += 1;
                }
            }
        }
    }
}

/// Зоны уже стольких px — без скругления углов.
const ROUND_MIN_PX: f32 = 32.0;

/// Зазор между именем и длительностью в подписи зоны, px.
const DURATION_GAP: f32 = 6.0;

/// Галлея длительности подписи зоны из кэша: длительность округлена до
/// трёх значащих цифр (как её пишет [`write_duration`]), ключ — это
/// округлённое значение: раскладка — только для новых значений.
fn duration_galley(
    painter: &egui::Painter,
    cache: &mut HashMap<u64, Arc<Galley>>,
    font: &egui::FontId,
    ns: u64,
) -> Arc<Galley> {
    let q = round_sig3(ns);
    Arc::clone(cache.entry(q).or_insert_with(|| {
        let mut s = String::new();
        write_duration(&mut s, q);
        painter.layout_no_wrap(s, font.clone(), Color32::PLACEHOLDER)
    }))
}

/// Округление до трёх значащих цифр (целые нс).
pub(crate) fn round_sig3(ns: u64) -> u64 {
    if ns < 1000 {
        return ns;
    }
    let mut p = 1u64;
    while ns / p >= 1000 {
        p *= 10;
    }
    // Половина — вверх; перенос в новый разряд (999.6 → 1000) даёт 1000·p.
    (ns + p / 2) / p * p
}

/// Залить прямоугольник зоны в сетку: со скруглением `r` (фаской углов —
/// 8 вершин), если зона шире [`ROUND_MIN_PX`] (у узкой скругление не
/// видно, а вершин вдвое больше), иначе — обычный прямоугольник. Слитые
/// пачки LOD рисуются прямоугольниками.
#[inline]
pub(crate) fn fill_bar(mesh: &mut Mesh, rect: Rect, r: f32, color: Color32) {
    if r < 0.5 || rect.width() < ROUND_MIN_PX.max(4.0 * r) || rect.height() < 2.0 * r + 2.0 {
        mesh.add_colored_rect(rect, color);
        return;
    }
    let (l, t, rr, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let base = mesh.vertices.len() as u32;
    for p in [
        pos2(l + r, t),
        pos2(rr - r, t),
        pos2(rr, t + r),
        pos2(rr, b - r),
        pos2(rr - r, b),
        pos2(l + r, b),
        pos2(l, b - r),
        pos2(l, t + r),
    ] {
        mesh.colored_vertex(p, color);
    }
    for k in 1..7 {
        mesh.add_triangle(base, base + k, base + k + 1);
    }
}

/// Подпись колсайта: для `profile_function!` (имя = путь функции) —
/// короткое имя `Type::method`.
pub(crate) fn label_text<'a>(name: &'a str, function: &str) -> &'a str {
    if name == function {
        prof_core::short_function_name(name)
    } else {
        name
    }
}

/// Галлея подписи шириной не больше `avail`: целиком, если влезает, иначе
/// с многоточием по ведру ширины. `None` — места нет даже на «x…».
pub(crate) fn label_galley(
    painter: &egui::Painter,
    cache: &mut LabelCache,
    layouts: &mut usize,
    loc: LocationId,
    text: &str,
    avail: f32,
    font: &egui::FontId,
) -> Option<Arc<Galley>> {
    label_galley_full(painter, cache, layouts, loc, text, avail, font).map(|(g, _)| g)
}

/// [`label_galley`] и признак «подпись целиком» (без многоточия).
pub(crate) fn label_galley_full(
    painter: &egui::Painter,
    cache: &mut LabelCache,
    layouts: &mut usize,
    loc: LocationId,
    text: &str,
    avail: f32,
    font: &egui::FontId,
) -> Option<(Arc<Galley>, bool)> {
    let full = cache
        .map
        .entry((loc.raw(), u16::MAX))
        .or_insert_with(|| {
            *layouts += 1;
            painter.layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER)
        })
        .clone();
    if full.size().x <= avail {
        return Some((full, true));
    }
    let bucket = (avail / LABEL_BUCKET).floor();
    if bucket < 2.0 {
        return None;
    }
    let key = (loc.raw(), bucket.min(f32::from(u16::MAX - 1)) as u16);
    let g = cache.map.entry(key).or_insert_with(|| {
        *layouts += 1;
        let fmt = egui::TextFormat::simple(font.clone(), Color32::PLACEHOLDER);
        painter.layout_job(elided_job(text, fmt, bucket * LABEL_BUCKET))
    });
    Some((Arc::clone(g), false))
}

// ── Графики ─────────────────────────────────────────────────────────────

/// Дорожка графика или счётчика: огибающая ряда по корзинам сетки
/// (`Series::envelope_into`, корзина на пиксель) — линия одной
/// `PathShape` через первую и последнюю точку каждой корзины, размах
/// корзины (min…max) и заливка под линией — в общей сетке кадра. Границы
/// корзин не зависят от начала окна: пик в одну точку виден при любом
/// сдвиге и масштабе, линия не мерцает при прокрутке. `O(пикселей ×
/// log n)`, сколько бы точек ни было в окне.
#[allow(clippy::too_many_lines)]
fn draw_plot(c: &Ctx<'_>, cap: &Capture, si: usize, row: Row, mesh: &mut Mesh, st: &mut ProfState) {
    let Some(series) = cap.series().get(si) else {
        return;
    };
    let rect = Rect::from_min_size(
        pos2(c.body.left(), row.top),
        vec2(c.body.width(), row.height),
    );
    let color = match series.kind() {
        SeriesKind::Plot => c.theme.plot_line,
        SeriesKind::Counter => c.theme.counter_line,
    };
    let columns = (rect.width().ceil() as usize).max(1);
    let envs = &mut st.timeline.plot_envs;
    if envs.len() <= si {
        envs.resize_with(si + 1, Default::default);
    }
    let (key, mut env) = std::mem::take(&mut envs[si]);
    let want = (cap.generation(), c.win.start_ns, c.win.end_ns, columns);
    if key != want || env.is_empty() {
        series.envelope_into(c.win, columns, &mut env);
    }
    st.debug.plot_buckets += env.len();
    let (mut vmin, mut vmax) = match st.plot_scale_of(si, c.cfg) {
        PlotScale::History => series.value_range().unwrap_or((0.0, 1.0)),
        PlotScale::Fixed(lo, hi) => (lo, hi),
        PlotScale::Window => {
            // Видимые корзины → устойчивая шкала: рост сразу, сжатие с
            // задержкой. Корзины — те же при любом сдвиге окна.
            let mut obs: Option<(f64, f64)> = None;
            for b in &env {
                if b.end_ns <= c.win.start_ns || b.start_ns >= c.win.end_ns || b.min.is_nan() {
                    continue;
                }
                obs = Some(obs.map_or((b.min, b.max), |(a, z)| (a.min(b.min), z.max(b.max))));
            }
            let scales = &mut st.timeline.plot_scales;
            if scales.len() <= si {
                scales.resize(si + 1, YScale::default());
            }
            let hold = f64::from(c.cfg.axis_shrink_ms) / 1000.0;
            match obs {
                Some((a, b)) => scales[si].update(a, b, st.now_time, hold),
                None => scales[si].current(),
            }
        }
    };
    if (vmax - vmin).abs() < f64::EPSILON {
        let pad = vmin.abs().max(1.0) * 0.1;
        vmin -= pad;
        vmax += pad;
    }
    let top = rect.top() + 3.0;
    let bottom = rect.bottom() - 2.0;
    let y_of = |v: f64| -> f32 {
        let f = if v.is_finite() {
            ((v - vmin) / (vmax - vmin)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        bottom - f as f32 * (bottom - top)
    };
    // Ось: края шкалы — линии сетки и подписи справа.
    let grid = Stroke::new(1.0, c.theme.axis_grid);
    c.painter.hline(rect.x_range(), top, grid);
    c.painter.hline(rect.x_range(), bottom, grid);
    for (edge_top, v) in [(true, vmax), (false, vmin)] {
        let g = st.timeline.axis_label(
            c.painter,
            c.theme,
            AxisRow::Plot(si),
            edge_top,
            v.to_bits(),
            || Compact(v).to_string(),
        );
        let y = if edge_top {
            rect.top() + 2.0
        } else {
            bottom - g.size().y
        };
        c.painter.galley(
            pos2(rect.right() - 4.0 - g.size().x, y),
            g,
            c.theme.axis_text,
        );
    }
    // Линия: точные x (f64) с отсечением по краям дорожки — соседние
    // корзины за окном дают наклон у края, а не зажатую координату.
    let step = series.kind() == SeriesKind::Counter;
    let x_of = |t: u64| -> f64 {
        f64::from(c.xf.left) + (t as f64 - c.xf.start) / c.xf.span * f64::from(c.xf.width)
    };
    let mut line = ClipLine::new(
        f64::from(rect.left()) - 2.0,
        f64::from(rect.right()) + 2.0,
        env.len() * 2 + 4,
    );
    let mut prev_y: Option<f32> = None;
    for b in &env {
        let (x0, y0) = (x_of(b.first.0), y_of(b.first.1));
        if step && let Some(py) = prev_y {
            line.push(x0, py);
        }
        line.push(x0, y0);
        let (x1, y1) = (x_of(b.last.0), y_of(b.last.1));
        if b.count > 1 {
            line.push(x1, y1);
            // Размах корзины (min…max), не тоньше полутора пикселей; у
            // корзины из двух точек размах — сама линия.
            if b.count > 2
                && b.min < b.max
                && x1 >= f64::from(rect.left()) - 2.0
                && x0 <= f64::from(rect.right()) + 2.0
            {
                let xa = x0.max(f64::from(rect.left()) - 2.0) as f32;
                let xb = (x1.min(f64::from(rect.right()) + 2.0) as f32).max(xa + 1.0);
                mesh.add_colored_rect(
                    Rect::from_min_max(pos2(xa, y_of(b.max) - 0.75), pos2(xb, y_of(b.min) + 0.75)),
                    color,
                );
            }
        }
        prev_y = Some(y1);
    }
    if step && let Some(py) = prev_y {
        // Счётчик держит значение до конца истории.
        line.push(x_of(c.now).min(f64::from(rect.right())), py);
    }
    let points = line.finish();
    // Заливка под линией — полоса трапеций до низа дорожки: по две
    // вершины на точку линии (общие у соседних трапеций).
    let fill = c.theme.plot_fill;
    let base = mesh.vertices.len() as u32;
    mesh.reserve_vertices(points.len() * 2);
    mesh.reserve_triangles(points.len().saturating_sub(1) * 2);
    for (k, p) in points.iter().enumerate() {
        mesh.colored_vertex(*p, fill);
        mesh.colored_vertex(pos2(p.x, bottom), fill);
        if k > 0 {
            let (a, b) = (base + 2 * (k as u32 - 1), base + 2 * k as u32);
            mesh.add_triangle(a, b, b + 1);
            mesh.add_triangle(a, b + 1, a + 1);
        }
    }
    if points.len() >= 2 {
        c.painter.add(Shape::line(points, Stroke::new(1.5, color)));
    }
    // Значение под курсором: точка на линии и подсказка.
    if st.hover.is_none()
        && let Some(p) = c.pointer
        && rect.contains(p)
    {
        let t = c.xf.t_ceil(p.x);
        if let Some((pt, v)) = series_value_at(series, t) {
            let x = c.xf.x(pt).clamp(rect.left(), rect.right());
            c.painter.circle_filled(pos2(x, y_of(v)), 3.0, color);
        }
        st.hover = Some(Hit::Plot { series: si, t });
    }
    // Заголовок: имя и последнее значение в окне.
    let last = env
        .iter()
        .rev()
        .find(|b| b.first.0 < c.win.end_ns)
        .map(|b| {
            if b.last.0 < c.win.end_ns {
                b.last.1
            } else {
                b.first.1
            }
        });
    st.timeline.plot_envs[si] = (want, env);
    let throttle = f64::from(c.cfg.stats_throttle_ms) / 1000.0;
    let now = st.now_time;
    let plots = &mut st.timeline.plots;
    if plots.len() <= si {
        plots.resize(si + 1, None);
    }
    let h = plots[si].get_or_insert_with(|| PlotHeader {
        name: c.painter.layout_no_wrap(
            cap.location(series.location())
                .map_or_else(|| "?".to_owned(), |l| l.name.to_string()),
            c.theme.font_small.clone(),
            Color32::PLACEHOLDER,
        ),
        value: None,
        value_bits: u64::MAX,
        at: f64::NEG_INFINITY,
    });
    let bits = last.map_or(u64::MAX - 1, f64::to_bits);
    if bits != h.value_bits && now - h.at >= throttle {
        h.value_bits = bits;
        h.at = now;
        h.value = last.map(|v| {
            let mut s = String::new();
            let _ = write!(s, "{}", Compact(v));
            c.painter
                .layout_no_wrap(s, c.theme.font_small.clone(), Color32::PLACEHOLDER)
        });
    }
    let y = rect.top() + 2.0;
    c.painter.galley(
        pos2(rect.left() + 6.0, y),
        Arc::clone(&h.name),
        c.theme.text_weak,
    );
    if let Some(v) = &h.value {
        c.painter.galley(
            pos2(rect.left() + 12.0 + h.name.size().x, y),
            Arc::clone(v),
            color,
        );
    }
}

/// Последняя точка ряда не позже `t`: `(время, значение)`.
pub(crate) fn series_value_at(series: &prof_core::Series, t: u64) -> Option<(u64, f64)> {
    let pts = series.points();
    let i = pts.partition_point(|p| p.0 <= t).checked_sub(1)?;
    pts.get(i).copied()
}

/// Ломаная, отсечённая по вертикальным краям `[l, r]` (x по порядку):
/// отрезок, выходящий за край, обрезается в точке пересечения — наклон
/// у края дорожки верный, координаты не уходят в миллионы пикселей.
struct ClipLine {
    l: f64,
    r: f64,
    prev: Option<(f64, f32)>,
    out: Vec<Pos2>,
}

impl ClipLine {
    fn new(l: f64, r: f64, cap: usize) -> Self {
        Self {
            l,
            r,
            prev: None,
            out: Vec::with_capacity(cap),
        }
    }

    fn put(&mut self, x: f64, y: f64) {
        let p = pos2(x as f32, y as f32);
        if self.out.last() != Some(&p) {
            self.out.push(p);
        }
    }

    fn push(&mut self, x: f64, y: f32) {
        let Some((px, py)) = self.prev.replace((x, y)) else {
            if (self.l..=self.r).contains(&x) {
                self.put(x, f64::from(y));
            }
            return;
        };
        let (py, y) = (f64::from(py), f64::from(y));
        let dx = x - px;
        if dx.abs() < 1e-9 {
            if (self.l..=self.r).contains(&x) {
                self.put(px, py);
                self.put(x, y);
            }
            return;
        }
        // Параметры входа и выхода отрезка в полосу [l, r].
        let (ta, tb) = ((self.l - px) / dx, (self.r - px) / dx);
        let t0 = ta.min(tb).max(0.0);
        let t1 = ta.max(tb).min(1.0);
        if t0 > t1 {
            return;
        }
        let at = |t: f64| (px + dx * t, py + (y - py) * t);
        let (ax, ay) = at(t0);
        let (bx, by) = at(t1);
        self.put(ax, ay);
        self.put(bx, by);
    }

    fn finish(self) -> Vec<Pos2> {
        self.out
    }
}

// Ряд и цвет дорожки памяти.
fn mem_series<'a>(
    cap: &'a Capture,
    theme: &ProfTheme,
    which: MemRow,
) -> Option<(&'a MemSeries, Color32)> {
    let m = cap.mem();
    match which {
        MemRow::Total => Some((m.total(), theme.mem_line)),
        MemRow::Pool(id) => {
            let i = m.pools().iter().position(|p| p.id() == id)?;
            Some((m.pools()[i].series(), theme.pool_color(i)))
        }
    }
}

fn mem_row_name(cap: &Capture, theme: &ProfTheme, which: MemRow) -> String {
    match which {
        MemRow::Total => theme.strings.mem_total.to_string(),
        MemRow::Pool(id) => crate::memory_view::pool_label(cap, theme, id),
    }
}

/// Дорожка занятой памяти: огибающая на пиксель (min…max столбиком,
/// заливка под максимумом), маркер пика, заголовок с именем и значением
/// на конец окна. `O(пикселей × log n)`.
fn draw_mem(
    c: &Ctx<'_>,
    cap: &Capture,
    which: MemRow,
    row: Row,
    mesh: &mut Mesh,
    st: &mut ProfState,
) {
    let Some((series, color)) = mem_series(cap, c.theme, which) else {
        return;
    };
    let rect = Rect::from_min_size(
        pos2(c.body.left(), row.top),
        vec2(c.body.width(), row.height),
    );
    // Одна корзина на пиксель по сетке времени (границы не зависят от
    // начала окна — пик не мерцает при прокрутке); правее конца истории
    // данных нет.
    let columns = (rect.width().ceil() as usize).max(1);
    let mut env = std::mem::take(&mut st.timeline.mem_env);
    series.envelope_aligned_into(c.win, columns, &mut env);
    st.debug.mem_buckets += env.len();
    let observed = env
        .iter()
        .filter(|b| b.start_ns <= c.now)
        .map(|b| b.max)
        .max();
    // Устойчивая шкала: пан, следование и выброс, мелькнувший в окне,
    // её не дёргают (рост — сразу, сжатие — с задержкой).
    let hold = f64::from(c.cfg.axis_shrink_ms) / 1000.0;
    let now_t = st.now_time;
    let scale = st.timeline.mem_scales.entry(which).or_default();
    let (_, hi) = match observed {
        Some(m) => scale.update(0.0, m as f64, now_t, hold),
        None => scale.current(),
    };
    let vmax = (hi.max(1.0) as u64).max(1);
    if st.debug.mem_scale == 0 {
        st.debug.mem_scale = vmax;
    }
    let top = rect.top() + 14.0;
    let bottom = rect.bottom() - 2.0;
    // Ось: верх шкалы и середина — линии сетки, верх подписан справа.
    let grid = Stroke::new(1.0, c.theme.axis_grid);
    c.painter.hline(rect.x_range(), top, grid);
    c.painter.hline(rect.x_range(), (top + bottom) * 0.5, grid);
    let g = st
        .timeline
        .axis_label(c.painter, c.theme, AxisRow::Mem(which), true, vmax, || {
            crate::fmt::bytes(vmax)
        });
    c.painter.galley(
        pos2(rect.right() - 4.0 - g.size().x, rect.top() + 2.0),
        g,
        c.theme.axis_text,
    );
    let y_of = |v: u64| -> f32 {
        let f = (v as f64 / vmax as f64).min(1.0) as f32;
        bottom - f * (bottom - top).max(1.0)
    };
    let x_end = c.xf.x(c.now).min(rect.right());
    for b in &env {
        let xa = c.xf.x(b.start_ns).max(rect.left());
        if xa >= x_end || b.start_ns > c.now {
            break;
        }
        let xb = c.xf.x(b.end_ns).min(x_end).max(xa + 0.5);
        let (y_max, y_min) = (y_of(b.max), y_of(b.min));
        if b.max > 0 {
            mesh.add_colored_rect(
                Rect::from_min_max(pos2(xa, y_max), pos2(xb, bottom)),
                c.theme.mem_fill,
            );
        }
        // Размах корзины (min…max), не тоньше полутора пикселей.
        mesh.add_colored_rect(
            Rect::from_min_max(pos2(xa, y_max - 0.75), pos2(xb, y_min.max(y_max) + 0.75)),
            color,
        );
    }
    st.timeline.mem_env = env;
    // Пик за всё время — маркер, если он в окне.
    if let Some((peak, t)) = series.peak()
        && t >= c.win.start_ns
        && t < c.win.end_ns
    {
        let x = c.xf.x(t);
        c.painter.vline(
            x,
            rect.top()..=rect.bottom(),
            Stroke::new(1.0, c.theme.mem_peak),
        );
        let y = y_of(peak);
        c.painter.add(Shape::convex_polygon(
            vec![pos2(x - 4.0, y - 6.0), pos2(x + 4.0, y - 6.0), pos2(x, y)],
            c.theme.mem_peak,
            Stroke::NONE,
        ));
    }
    // Заголовок: имя и занято на конец окна (не дальше конца истории).
    let throttle = f64::from(c.cfg.stats_throttle_ms) / 1000.0;
    let now = st.now_time;
    let value = series.value_at(c.win.end_ns.min(c.now));
    let h = st
        .timeline
        .mem_headers
        .entry(which)
        .or_insert_with(|| PlotHeader {
            name: c.painter.layout_no_wrap(
                mem_row_name(cap, c.theme, which),
                c.theme.font_small.clone(),
                Color32::PLACEHOLDER,
            ),
            value: None,
            value_bits: u64::MAX,
            at: f64::NEG_INFINITY,
        });
    if value != h.value_bits && now - h.at >= throttle {
        h.value_bits = value;
        h.at = now;
        h.value = Some(c.painter.layout_no_wrap(
            crate::fmt::bytes(value),
            c.theme.font_small.clone(),
            Color32::PLACEHOLDER,
        ));
    }
    let y = rect.top() + 2.0;
    c.painter.galley(
        pos2(rect.left() + 6.0, y),
        Arc::clone(&h.name),
        c.theme.text_weak,
    );
    if let Some(v) = &h.value {
        c.painter.galley(
            pos2(rect.left() + 12.0 + h.name.size().x, y),
            Arc::clone(v),
            color,
        );
    }
    if st.hover.is_none()
        && let Some(p) = c.pointer
        && rect.contains(p)
    {
        st.hover = Some(Hit::Memory {
            row: which,
            t: c.xf.t_ceil(p.x),
        });
    }
}

/// Значение графика: целые без дробной части, остальное — 4 значащие.
struct Compact(f64);

impl std::fmt::Display for Compact {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let v = self.0;
        if v.fract() == 0.0 && v.abs() < 1e15 {
            write!(f, "{v:.0}")
        } else if v.abs() >= 1e4 || (v != 0.0 && v.abs() < 1e-3) {
            write!(f, "{v:.3e}")
        } else {
            write!(f, "{v:.4}")
        }
    }
}

// ── Клики, подсказки, меню ─────────────────────────────────────────────

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn handle_clicks(
    ui: &Ui,
    resp: &egui::Response,
    body: Rect,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
    ev: &mut ProfEvents,
) {
    let hover = st.hover;
    // Момент под курсором (двойной клик по выделению или пустому месту).
    let pointer_t = resp
        .interact_pointer_pos()
        .or_else(|| resp.hover_pos())
        .and_then(|p| st.time_at_x(p.x));
    if resp.clicked() {
        match hover {
            Some(Hit::Zone { zone, .. }) => {
                let loc = cap.find(zone).map(|(_, z)| z.location);
                st.pick_zone(Some(zone), loc, ev);
                // Выбранная зона не уезжает: вид отцепляется от хвоста.
                if cfg.live {
                    st.detach();
                }
            }
            Some(Hit::Run { t0, t1, .. } | Hit::LockWait { t0, t1, .. }) => {
                st.fit(t0, t1, 0.05, cfg);
                ev.window_changed = Some(st.window_target());
            }
            Some(Hit::LaneHeader { thread }) => {
                let c = st.lane(thread).is_some_and(|p| p.collapsed);
                st.set_lane_collapsed(thread, !c);
            }
            Some(Hit::Ruler { .. }) => {
                // Клик по флажку — к нему.
                if let Some(i) = flag_at(st, resp, body) {
                    st.go_to_flag(i);
                    ev.window_changed = Some(st.window_target());
                }
            }
            Some(Hit::Message { .. } | Hit::Memory { .. } | Hit::Plot { .. }) => {}
            None => st.pick_zone(None, None, ev),
        }
    }
    if resp.double_clicked() {
        let in_selection = st
            .selection
            .zip(pointer_t)
            .is_some_and(|(r, t)| t >= r.start_ns as f64 && t <= r.end_ns as f64);
        match hover {
            Some(Hit::Zone { zone, .. }) => {
                if let Some((_, z)) = cap.find(zone) {
                    st.fit(z.start_ns, z.end_or(cap.end_ns()), 0.05, cfg);
                    ev.window_changed = Some(st.window_target());
                }
            }
            Some(Hit::Run { t0, t1, .. }) => {
                // Пачка — вписать (первый клик уже приблизил к ней; второй
                // вписывает пачку точно, а не кусок под курсором).
                st.fit(t0, t1, 0.05, cfg);
                ev.window_changed = Some(st.window_target());
            }
            Some(Hit::LaneHeader { .. } | Hit::Message { .. }) => {}
            _ if in_selection => {
                st.fit_selection();
                ev.window_changed = Some(st.window_target());
            }
            None | Some(Hit::Ruler { .. }) => {
                // Пустое место — отдалить в 4 раза вокруг курсора.
                let frac = pointer_t.map_or(0.5, |t| {
                    let (s, l) = (st.cam.start, st.cam.span);
                    ((t - s) / l).clamp(0.0, 1.0)
                });
                st.remember();
                st.zoom_at_frac(4.0, frac);
                ev.window_changed = Some(st.window_target());
            }
            Some(_) => {}
        }
    }
    let keys =
        resp.has_focus() || (resp.contains_pointer() && !ui.ctx().egui_wants_keyboard_input());
    if keys {
        timeline_keys(ui, cap, cfg, st, ev);
    }
    if resp.secondary_clicked() {
        st.menu_target = hover;
    }
    if hover.is_some_and(|h| !matches!(h, Hit::Ruler { .. })) && !resp.dragged() {
        let resp = resp.clone();
        let _ = resp.on_hover_ui_at_pointer(|ui| tooltip(ui, cap, theme, st));
    }
    let _ = resp.context_menu(|ui| context_menu(ui, cap, cfg, theme, st, ev));
}

/// Флажок под курсором на линейке (ближе [`FLAG_GRAB`] px).
fn flag_at(st: &ProfState, resp: &egui::Response, body: Rect) -> Option<usize> {
    let p = resp.interact_pointer_pos().or_else(|| resp.hover_pos())?;
    let (s, l) = (st.cam.start, st.cam.span);
    let w = f64::from(body.width().max(1.0));
    st.flags
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let x = body.left() + ((f.time_ns as f64 - s) / l * w) as f32;
            (i, (x - p.x).abs())
        })
        .filter(|&(_, d)| d <= FLAG_GRAB)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Клавиши таймлайна (фокус или курсор над ним): F, Esc, Home/End,
/// `[`/`]`, M, Z, F3.
fn timeline_keys(
    ui: &Ui,
    cap: &Capture,
    cfg: &ProfConfig,
    st: &mut ProfState,
    ev: &mut ProfEvents,
) {
    let (f, esc, home, end, prev, next, m, z, shift_z, f3, shift) = ui.input(|i| {
        (
            i.key_pressed(Key::F),
            i.key_pressed(Key::Escape),
            i.key_pressed(Key::Home),
            i.key_pressed(Key::End),
            i.key_pressed(Key::OpenBracket),
            i.key_pressed(Key::CloseBracket),
            key_press(i, Key::M).is_some_and(|m| !m.any()),
            key_press(i, Key::Z).is_some_and(|m| !m.any()),
            key_press(i, Key::Z).is_some_and(|m| m.shift_only()),
            i.key_pressed(Key::F3),
            key_press(i, Key::F3).is_some_and(|m| m.shift) || i.modifiers.shift,
        )
    });
    if f {
        if let Some(zone) = st.selected_zone
            && let Some((_, z)) = cap.find(zone)
        {
            st.fit(z.start_ns, z.end_or(cap.end_ns()), 0.05, cfg);
            ev.window_changed = Some(st.window_target());
        } else if st.fit_selection() {
            ev.window_changed = Some(st.window_target());
        }
    }
    if esc {
        st.pick_zone(None, None, ev);
        st.set_selection(None);
        st.gesture = None;
        st.zoom_box = None;
    }
    if home && !cap.is_empty() {
        let span = st.cam.goal().1;
        st.center_on(cap.start_ns() as f64 + span / 2.0);
        ev.window_changed = Some(st.window_target());
    }
    if end && !cap.is_empty() {
        if cfg.live {
            st.go_live();
        } else {
            let span = st.cam.goal().1;
            st.center_on(cap.end_ns() as f64 - span / 2.0);
            ev.window_changed = Some(st.window_target());
        }
    }
    if prev || next {
        step_frame(cap, cfg, st, ev, if next { 1 } else { -1 });
    }
    if m {
        let t = st
            .hover_time
            .unwrap_or_else(|| st.cam.start + st.cam.span / 2.0)
            .max(0.0);
        st.add_flag(t.round() as u64, String::new());
    }
    if z && !cap.is_empty() {
        st.fit(cap.start_ns(), cap.end_ns(), 0.0, cfg);
        ev.window_changed = Some(st.window_target());
    }
    // Shift+Z — прежнее окно (история окон назад, как Alt+←).
    if shift_z && st.navigate(true) {
        ev.window_changed = Some(st.window_target());
    }
    if f3 && crate::search_nav::step(cap, st, ev, !shift).is_some() {
        ev.window_changed = Some(st.window_target());
    }
}

/// Модификаторы нажатия клавиши `key` в этом кадре — из самого события
/// (как их прислал бэкенд вместе с клавишей); `None` — не нажата.
pub(crate) fn key_press(i: &egui::InputState, key: Key) -> Option<egui::Modifiers> {
    i.events.iter().find_map(|e| match e {
        egui::Event::Key {
            key: k,
            pressed: true,
            modifiers,
            ..
        } if *k == key => Some(*modifiers),
        _ => None,
    })
}

/// Предыдущий (`dir < 0`) или следующий кадр выбранного набора: окно —
/// кадр. От окна, равного кадру, — соседний; иначе — кадр посередине
/// окна.
fn step_frame(cap: &Capture, cfg: &ProfConfig, st: &mut ProfState, ev: &mut ProfEvents, dir: i64) {
    let Some(fs) = st.frames_of(cap).filter(|f| !f.is_empty()) else {
        return;
    };
    let n = fs.len();
    let (s, l) = st.cam.goal();
    let mid = (s + l / 2.0).max(0.0) as u64;
    let target = match fs.index_at(mid) {
        Some(i) => {
            let f = fs.frame(i).unwrap_or(TimeRange::new(0, 1));
            let tol = (f.len() as f64 * 0.01).max(1.0);
            let exact = (s - f.start_ns as f64).abs() <= tol && (l - f.len() as f64).abs() <= tol;
            if exact { i as i64 + dir } else { i as i64 }
        }
        None => {
            let from = fs.range_in(TimeRange::new(mid, mid + 1)).start as i64;
            if dir > 0 { from } else { from - 1 }
        }
    };
    let Ok(i) = usize::try_from(target.clamp(0, n as i64 - 1)) else {
        return;
    };
    let Some(f) = fs.frame(i) else { return };
    let number = fs.frame_number(i);
    st.frames.select(number, number);
    ev.frame_selected = Some(number);
    st.fit(f.start_ns, f.end_ns, 0.0, cfg);
    ev.window_changed = Some(st.window_target());
}

/// Поверх дорожек и линейки: флажки, выделенный диапазон с измерением,
/// рамка масштаба, общий курсор времени с подписью на линейке.
#[allow(clippy::too_many_arguments)]
fn overlays(
    painter: &egui::Painter,
    ruler: Rect,
    body: Rect,
    xf: &Xf,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
) {
    let bp = painter.with_clip_rect(body);
    let rp = painter.with_clip_rect(ruler);
    let clock = RulerClock::of(cap, cfg, st);
    let big = clock.big(xf);
    // Точность подписей моментов — на разряд мельче шага линейки.
    let fine = nice_step(xf.span / f64::from(xf.width) * f64::from(cfg.min_tick_px)) / 10.0;
    let small =
        |s: String| painter.layout_no_wrap(s, theme.font_small.clone(), Color32::PLACEHOLDER);
    let visible = |x: f32| x >= body.left() - 1.0 && x <= body.right() + 1.0;

    // Флажки: линия через дорожки, значок и подпись на линейке.
    let flag_line = Stroke::new(1.0, egui_mods_core::color::with_alpha(theme.flag, 120));
    for f in &st.flags {
        let x = xf.x(f.time_ns);
        if !visible(x) {
            continue;
        }
        bp.vline(x, body.y_range(), flag_line);
        let top = ruler.top() + 2.0;
        rp.vline(x, top..=ruler.bottom(), Stroke::new(1.5, theme.flag));
        rp.add(Shape::convex_polygon(
            vec![pos2(x, top), pos2(x + 8.0, top + 4.0), pos2(x, top + 8.0)],
            theme.flag,
            Stroke::NONE,
        ));
        let g = small(f.label.clone());
        let at = pos2(x + 10.0, top - 1.0);
        rp.rect_filled(
            Rect::from_min_size(at - vec2(2.0, 0.0), g.size() + vec2(4.0, 0.0)),
            2.0,
            theme.ruler_bg,
        );
        rp.galley(at, g, theme.flag);
    }

    // Выделенный диапазон: заливка, края, измерение.
    if let Some(r) = st.selection {
        let (a, b) = (xf.x(r.start_ns), xf.x(r.end_ns));
        if b >= body.left() && a <= body.right() {
            let (ca, cb) = (
                a.max(body.left()),
                b.min(body.right()).max(a.max(body.left()) + 1.0),
            );
            bp.rect_filled(
                Rect::from_x_y_ranges(ca..=cb, body.y_range()),
                0.0,
                theme.selection_fill,
            );
            rp.rect_filled(
                Rect::from_x_y_ranges(ca..=cb, ruler.y_range()),
                0.0,
                theme.selection_fill,
            );
            let edge = Stroke::new(1.0, theme.selection_edge);
            for x in [a, b] {
                if visible(x) {
                    painter.vline(x, ruler.top()..=body.bottom(), edge);
                }
            }
            let (zones, frames) = st.selection_summary(cap, r);
            let mut s = String::new();
            write_duration(&mut s, r.len());
            let dur = small(std::mem::take(&mut s));
            clock.write(&mut s, r.start_ns as f64, fine, big);
            s.push_str(" – ");
            clock.write(&mut s, r.end_ns as f64, fine, big);
            let span = small(std::mem::take(&mut s));
            write_count(&mut s, zones);
            let _ = write!(s, " {}", theme.strings.zones);
            if st.frames_of(cap).is_some() {
                let _ = write!(s, " · ");
                write_count(&mut s, frames);
                let _ = write!(s, " {}", theme.strings.frames_suffix);
            }
            let counts = small(s);
            let parts = [dur, span, counts];
            let size = pill_size(&parts, false);
            let cx = ((ca + cb) / 2.0 - size.x / 2.0)
                .min(body.right() - size.x - 4.0)
                .max(body.left() + 4.0);
            let _ = pill(
                &bp,
                pos2(cx, (body.bottom() - size.y - 6.0).max(body.top() + 4.0)),
                false,
                &parts,
                false,
                theme.lane_header_bg,
                theme.text,
                edge,
            );
        }
    }

    // Рамка масштаба (средняя кнопка, Ctrl+перетаскивание).
    if let Some((a, b)) = st.zoom_box {
        let (xa, xb) = (xf.xf(a), xf.xf(b));
        let r = Rect::from_x_y_ranges(xa..=xb.max(xa + 1.0), ruler.top()..=body.bottom());
        painter.with_clip_rect(ruler.union(body)).rect(
            r,
            0.0,
            theme.selection_fill,
            Stroke::new(1.0, theme.selection_edge),
            StrokeKind::Inside,
        );
    }

    // Общий курсор времени: линия через дорожки и момент на линейке.
    if let Some(t) = st.hover_time {
        let x = xf.xf(t);
        if body.x_range().contains(x) {
            bp.vline(x, body.y_range(), Stroke::new(1.0, theme.cursor_line));
            let mut s = String::new();
            clock.write(&mut s, t, fine, big);
            let g = small(s);
            let size = g.size() + vec2(8.0, 2.0);
            let left = (x - size.x / 2.0)
                .min(ruler.right() - size.x)
                .max(ruler.left());
            let r = Rect::from_min_size(pos2(left, ruler.top() + 1.0), size);
            rp.rect(
                r,
                2.0,
                theme.ruler_bg,
                Stroke::new(1.0, theme.cursor_line),
                StrokeKind::Inside,
            );
            let y = r.center().y - line_center_y(&g);
            rp.galley(pos2(r.left() + 4.0, y), g, theme.text);
        }
    }
}

const PILL_PAD: f32 = 8.0;
const PILL_GAP: f32 = 5.0;
const PILL_DOT: f32 = 7.0;

/// Размер плашки [`pill`].
fn pill_size(parts: &[Arc<Galley>], dot: bool) -> Vec2 {
    let h = parts
        .iter()
        .map(|g| g.size().y)
        .fold(0.0f32, f32::max)
        .max(PILL_DOT)
        + 6.0;
    let text_w: f32 = parts.iter().map(|g| g.size().x).sum::<f32>()
        + PILL_GAP * parts.len().saturating_sub(1) as f32;
    let w = PILL_PAD * 2.0 + text_w + if dot { PILL_DOT + PILL_GAP } else { 0.0 };
    vec2(w, h)
}

/// Плашка-кнопка: скруглённый прямоугольник, необязательная точка и
/// части текста. Возвращает прямоугольник.
fn pill(
    painter: &egui::Painter,
    at: Pos2,
    right_aligned: bool,
    parts: &[Arc<Galley>],
    dot: bool,
    fill: Color32,
    ink: Color32,
    stroke: Stroke,
) -> Rect {
    let Vec2 { x: w, y: h } = pill_size(parts, dot);
    let min = if right_aligned {
        pos2(at.x - w, at.y)
    } else {
        at
    };
    let r = Rect::from_min_size(min, vec2(w, h));
    painter.rect(r, h / 2.0, fill, stroke, StrokeKind::Inside);
    let mut x = r.left() + PILL_PAD;
    let cy = r.center().y;
    if dot {
        painter.circle_filled(pos2(x + PILL_DOT / 2.0, cy), PILL_DOT / 2.0, ink);
        x += PILL_DOT + PILL_GAP;
    }
    for g in parts {
        painter.galley(pos2(x, cy - line_center_y(g)), Arc::clone(g), ink);
        x += g.size().x + PILL_GAP;
    }
    r
}

/// Живой вид поверх дорожек: в отцеплённом — плашка «К живому +Δ»
/// (клик — к хвосту), удержанном — «Живой — удержано»; окно целиком вне
/// хранимой истории — плашка с «К живому» и «Вся история».
#[allow(clippy::too_many_arguments)]
fn live_overlay(
    ui: &Ui,
    id: Id,
    body: Rect,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
    ev: &mut ProfEvents,
) {
    if cap.is_empty() || body.width() < 80.0 || body.height() < 30.0 {
        return;
    }
    let painter = ui.painter_at(body);
    let text = |s: String| painter.layout_no_wrap(s, theme.font_ui.clone(), Color32::PLACEHOLDER);
    let corner = pos2(body.right() - 8.0, body.top() + 6.0);
    if cfg.live && !st.evicted {
        match st.live_view() {
            LiveView::Detached => {
                // Подпись — из кэша, «+Δ» — из галлей символов (без
                // раскладки текста: при прокрутке Δ меняется каждый кадр).
                let tl = &mut st.timeline;
                let go = match &tl.go_live {
                    Some(g) if g.job.text == theme.strings.go_live.as_ref() => Arc::clone(g),
                    _ => {
                        let g = text(theme.strings.go_live.to_string());
                        tl.go_live = Some(Arc::clone(&g));
                        g
                    }
                };
                let mut parts = vec![go];
                let ahead = cap.end_ns().saturating_sub(st.window().end_ns);
                if ahead > 0 {
                    let tl = &mut st.timeline;
                    let stale = tl.pill_glyphs.validate(&painter, &theme.font_ui);
                    let q = round_sig3(ahead);
                    let g = match &tl.pill_ahead {
                        Some((v, g)) if *v == q && !stale => Arc::clone(g),
                        _ => {
                            tl.label_buf.clear();
                            tl.label_buf.push('+');
                            write_duration(&mut tl.label_buf, q);
                            let g = tl
                                .pill_glyphs
                                .compose(&painter, &theme.font_ui, &tl.label_buf);
                            tl.pill_ahead = Some((q, Arc::clone(&g)));
                            g
                        }
                    };
                    parts.push(g);
                }
                let r = pill(
                    &painter,
                    corner,
                    true,
                    &parts,
                    true,
                    theme.live_badge,
                    theme.live_badge_ink,
                    Stroke::NONE,
                );
                let resp = ui
                    .interact(r, id.with("go-live"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(theme.strings.go_live_hint.as_ref());
                if resp.clicked() {
                    st.go_live();
                }
            }
            LiveView::Held => {
                let parts = [text(theme.strings.live_held.to_string())];
                let _ = pill(
                    &painter,
                    corner,
                    true,
                    &parts,
                    true,
                    theme.live_badge,
                    theme.live_badge_ink,
                    Stroke::NONE,
                );
            }
            LiveView::Following => {}
        }
    }
    if !st.evicted {
        return;
    }
    // Окно вне хранимой истории: пояснение и два выхода.
    let msg = text(theme.strings.window_evicted.to_string());
    let live_g = cfg.live.then(|| text(theme.strings.go_live.to_string()));
    let fit_g = text(theme.strings.fit.to_string());
    let h = msg.size().y + 44.0;
    let w = msg
        .size()
        .x
        .max(live_g.as_ref().map_or(0.0, |g| g.size().x + 40.0) + fit_g.size().x + 40.0)
        + 32.0;
    let panel = Rect::from_center_size(body.center(), vec2(w, h));
    painter.rect(
        panel,
        6.0,
        theme.lane_header_bg,
        Stroke::new(1.0, theme.separator),
        StrokeKind::Inside,
    );
    painter.galley(
        pos2(panel.center().x - msg.size().x / 2.0, panel.top() + 8.0),
        Arc::clone(&msg),
        theme.text,
    );
    let row_y = panel.top() + 14.0 + msg.size().y;
    let mut x = panel.center().x
        - (live_g.as_ref().map_or(0.0, |g| g.size().x + 23.0 + 8.0) + fit_g.size().x + 16.0) / 2.0;
    if let Some(g) = live_g {
        let r = pill(
            &painter,
            pos2(x, row_y),
            false,
            &[g],
            true,
            theme.live_badge,
            theme.live_badge_ink,
            Stroke::NONE,
        );
        x = r.right() + 8.0;
        let resp = ui
            .interact(r, id.with("evicted-live"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if resp.clicked() {
            st.go_live();
        }
    }
    let r = pill(
        &painter,
        pos2(x, row_y),
        false,
        &[fit_g],
        false,
        theme.strip_bg,
        theme.text,
        Stroke::new(1.0, theme.separator),
    );
    let resp = ui
        .interact(r, id.with("evicted-fit"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        st.fit(cap.start_ns(), cap.end_ns(), 0.0, cfg);
        ev.window_changed = Some(st.window_target());
    }
}

fn tooltip(ui: &mut Ui, cap: &Capture, theme: &ProfTheme, st: &ProfState) {
    let now = cap.end_ns();
    let mut s = String::new();
    match st.hover {
        Some(Hit::Zone { zone, .. }) => {
            let Some((lane, z)) = cap.find(zone) else {
                return;
            };
            zone_tooltip(ui, cap, theme, st, lane, z, now);
        }
        Some(Hit::Run {
            thread,
            depth,
            from,
            to,
            t0,
            t1,
            ..
        }) => {
            let Some(lane) = cap.lane(thread) else { return };
            let n = to - from;
            // Точная сумма за O(64): префиксные суммы `Lane::duration_sum`.
            let sum = lane.duration_sum(usize::from(depth), from..to, now);
            let _ = write!(s, "{n} {} · {} ", theme.strings.merged, theme.strings.sum);
            write_duration(&mut s, sum);
            ui.label(RichText::new(s.as_str()).strong());
            s.clear();
            write_duration(&mut s, t1.saturating_sub(t0));
            let _ = write!(s, " · {} {}", theme.strings.thread, lane.name());
            ui.label(RichText::new(s.as_str()).color(theme.text_weak));
        }
        Some(Hit::LockWait {
            thread,
            key,
            start_ns,
            count,
            ..
        }) => lock_wait_tooltip(ui, cap, theme, st, thread, key, start_ns, count),
        Some(Hit::Message { reference }) => {
            let Some((lane, m)) = cap.find_message_ref(reference) else {
                ui.label(theme.strings.message_expired.as_ref());
                return;
            };
            write_timestamp(&mut s, m.time_ns.saturating_sub(cap.start_ns()));
            let _ = write!(s, " · {:?} · {}", m.level, lane.name());
            ui.label(RichText::new(s.as_str()).color(theme.level_color(m.level)));
            let text = lane.message_text(m);
            if !text.is_empty() {
                ui.label(text);
            }
            if let Some(hint) =
                crate::messages::text_display_hint(lane.message_text_status(m), text, theme)
            {
                ui.label(RichText::new(hint).color(theme.text_weak));
            }
            stack_tooltip_line(ui, cap, theme, st, m.callstack);
        }
        Some(Hit::Memory { row, t }) => {
            let Some((series, color)) = mem_series(cap, theme, row) else {
                return;
            };
            let t = t.min(now);
            s.push_str(&mem_row_name(cap, theme, row));
            s.push_str(": ");
            crate::fmt::write_bytes(&mut s, series.value_at(t));
            ui.label(RichText::new(s.as_str()).strong().color(color));
            s.clear();
            write_timestamp(&mut s, t.saturating_sub(cap.start_ns()));
            if let Some((peak, at)) = series.peak() {
                let _ = write!(s, " · {} ", theme.strings.mem_peak_all);
                crate::fmt::write_bytes(&mut s, peak);
                s.push_str(" @ ");
                write_timestamp(&mut s, at.saturating_sub(cap.start_ns()));
            }
            ui.label(RichText::new(s.as_str()).color(theme.text_weak));
        }
        Some(Hit::Plot { series, t }) => {
            let Some(ser) = cap.series().get(series) else {
                return;
            };
            let color = match ser.kind() {
                SeriesKind::Plot => theme.plot_line,
                SeriesKind::Counter => theme.counter_line,
            };
            if let Some(l) = cap.location(ser.location()) {
                s.push_str(&l.name);
                s.push_str(": ");
            }
            let at = match series_value_at(ser, t) {
                Some((at, v)) => {
                    let _ = write!(s, "{}", Compact(v));
                    at
                }
                None => {
                    s.push('\u{2014}');
                    t
                }
            };
            ui.label(RichText::new(s.as_str()).strong().color(color));
            s.clear();
            write_timestamp(&mut s, at.saturating_sub(cap.start_ns()));
            ui.label(RichText::new(s.as_str()).color(theme.text_weak));
        }
        Some(Hit::LaneHeader { thread }) => {
            let Some(lane) = cap.lane(thread) else { return };
            let _ = write!(s, "{} · #{} · ", lane.name(), lane.thread_id());
            write_count(&mut s, lane.zone_count());
            let _ = write!(s, " {}", theme.strings.zones);
            if lane.dropped_events() > 0 {
                let _ = write!(s, " · {} {}", theme.strings.dropped, lane.dropped_events());
            }
            ui.label(s.as_str());
        }
        Some(Hit::Ruler { .. }) | None => {}
    }
}

/// Полоса ожиданий потока `tid` в `band`: участки индекса ожиданий
/// потока, слитые ближе `lod_px`, — обход с перескоком, `O(пикселей)`
/// (см. модуль).
fn draw_lock_waits(
    c: &Ctx<'_>,
    cap: &Capture,
    tid: u32,
    band: Rect,
    bottom: f32,
    mesh: &mut Mesh,
    st: &mut ProfState,
) {
    let waits = cap.thread_waits(tid);
    if waits.is_empty() {
        return;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let merge_ns = (f64::from(c.cfg.lod_px) * c.xf.span / f64::from(c.xf.width)) as u64;
    let mut runs = waits.runs(c.win, merge_ns);
    for run in runs.by_ref() {
        // Идущее ожидание (взаимоблокировка, долгая конкуренция) — до
        // конца истории.
        let end_ns = run.end_ns.min(c.now);
        let x0 = c.xf.x(run.start_ns).max(band.left());
        let x1 = c.xf.x(end_ns).min(band.right()).max(x0 + 2.0);
        let r = Rect::from_min_max(pos2(x0, band.top()), pos2(x1, band.bottom()));
        mesh.add_colored_rect(r, c.theme.lock_wait);
        if c.pointer.is_some_and(|p| {
            p.x >= r.left() - 2.0 && p.x <= r.right() + 2.0 && p.y >= r.top() - 4.0 && p.y <= bottom
        }) && let Some(w) = waits.get(run.longest)
        {
            st.hover = Some(Hit::LockWait {
                thread: tid,
                key: w.key,
                start_ns: w.start_ns,
                count: u32::try_from(run.count()).unwrap_or(u32::MAX),
                t0: run.start_ns,
                t1: end_ns.max(run.start_ns + 1),
            });
        }
    }
    st.debug.lock_wait_steps += runs.steps();
}

/// Строка подсказки «стек: верхний кадр · ещё N» (имя — из кэша символов
/// или очереди: плейсхолдер `модуль+смещение` подменится по событию).
fn stack_tooltip_line(
    ui: &mut Ui,
    cap: &Capture,
    theme: &ProfTheme,
    st: &ProfState,
    stack: prof_core::CallstackId,
) {
    if stack == prof_core::CallstackId::NONE {
        return;
    }
    let names =
        crate::symbols::Names::new(cap, st.symbols.as_deref()).show_internal(st.show_internal);
    let Some(top) = names.frames(stack.raw()).first().copied() else {
        return;
    };
    let Some(text) = names.top_text(theme, stack.raw()) else {
        return;
    };
    let color = if names.lookup(top).frame().is_some() {
        theme.text
    } else {
        theme.stack_unresolved
    };
    ui.label(RichText::new(format!("{}: {text}", theme.strings.stack)).color(color));
}

#[allow(clippy::too_many_arguments)]
fn lock_wait_tooltip(
    ui: &mut Ui,
    cap: &Capture,
    theme: &ProfTheme,
    st: &ProfState,
    thread: u32,
    key: LockKey,
    start_ns: u64,
    count: u32,
) {
    // Устойчивая ссылка: экземпляр + поток + начало (индексы в треке
    // сдвигаются при удержании истории).
    let Some(t) = cap.lock_track(key) else {
        return;
    };
    let Some(w) = crate::source_view::find_wait(cap, key, thread, start_ns) else {
        return;
    };
    let name = cap.location(t.key().lock).map_or("?", |l| l.name.as_ref());
    let mut s = format!(
        "{} {} #{} · ",
        theme.strings.lock_wait,
        theme.strings.quoted(name),
        t.key().instance
    );
    write_duration(&mut s, w.duration_or(cap.end_ns()));
    if w.is_ongoing() {
        let _ = write!(s, " · {}", theme.strings.ongoing);
    }
    ui.label(RichText::new(s).strong().color(theme.lock_wait));
    let lane_name = |tid: u32| {
        cap.lane(tid)
            .map_or_else(|| format!("#{tid}"), |l| l.name().to_owned())
    };
    ui.label(
        RichText::new(format!("{} {}", theme.strings.thread, lane_name(thread)))
            .color(theme.text_weak),
    );
    if let Some(h) = w.holder {
        ui.label(
            RichText::new(format!("{}: {}", theme.strings.held_by, lane_name(h))).color(theme.text),
        );
    }
    if let Some(site) = w.site.and_then(|s| cap.location(s)) {
        ui.label(RichText::new(format!("{}:{}", site.file, site.line)).color(theme.text_weak));
    }
    stack_tooltip_line(ui, cap, theme, st, w.callstack);
    if count > 1 {
        ui.label(
            RichText::new(format!(
                "{} {count} · {}",
                theme.strings.merged_waits, theme.strings.click_to_zoom
            ))
            .color(theme.text_weak),
        );
    }
}

fn zone_tooltip(
    ui: &mut Ui,
    cap: &Capture,
    theme: &ProfTheme,
    st: &ProfState,
    lane: &Lane,
    z: &Zone,
    now: u64,
) {
    let loc = cap.location(z.location);
    let mut s = String::new();
    ui.label(
        RichText::new(loc.map_or("?", |l| l.name.as_ref()))
            .strong()
            .color(theme.text),
    );
    let dur = z.duration_or(now);
    let _ = write!(s, "{} ", theme.strings.total);
    write_duration(&mut s, dur);
    let _ = write!(s, " · {} ", theme.strings.self_time);
    write_duration(&mut s, z.self_ns(now));
    // Доля кадра (если зона внутри кадра выбранного набора) или окна.
    let frame = st.frames_of(cap).and_then(|fs| {
        let i = fs.index_at(z.start_ns)?;
        fs.duration(i)
    });
    let (denom, what) = match frame {
        Some(f) if f > 0 => (f as f64, &theme.strings.of_frame),
        _ => (st.cam.span, &theme.strings.of_window),
    };
    let _ = write!(s, " · {:.1}% {what}", dur as f64 / denom * 100.0);
    ui.label(s.as_str());
    if let Some(arg) = lane.arg(z) {
        ui.label(RichText::new(format!("{}: {arg}", theme.strings.arg)).color(theme.text_weak));
    }
    if let Some(status) = lane.arg_status(z) {
        if let Some(hint) =
            crate::messages::text_display_hint(status, lane.arg(z).unwrap_or(""), theme)
        {
            ui.label(RichText::new(hint).color(theme.text_weak));
        }
    } else {
        ui.label(RichText::new(theme.strings.arg_absent.as_ref()).color(theme.text_weak));
    }
    if let Some(l) = loc {
        let fun = if l.function != l.name {
            l.function.as_ref()
        } else {
            ""
        };
        let text = if fun.is_empty() {
            format!("{}:{}", l.file, l.line)
        } else {
            format!("{}:{} · {fun}", l.file, l.line)
        };
        ui.label(RichText::new(text).color(theme.text_weak));
        if !l.category.is_empty() {
            ui.label(RichText::new(l.category.as_ref()).color(theme.text_weak));
        }
    }
    crate::recording::callsite_notes(ui, theme, cap, z.location);
    stack_tooltip_line(
        ui,
        cap,
        theme,
        st,
        lane.zone_callstack(z).unwrap_or_default(),
    );
    ui.label(
        RichText::new(format!(
            "{} {} (#{})",
            theme.strings.thread,
            lane.name(),
            lane.thread_id()
        ))
        .color(theme.text_weak),
    );
    let flags = [
        (z.is_open(), &theme.strings.open),
        (z.is_orphan(), &theme.strings.orphan),
        (z.is_recursive(), &theme.strings.recursive),
        (z.crossed_gap(), &theme.strings.gap),
    ];
    for (on, text) in flags {
        if on {
            ui.label(RichText::new(text.as_ref()).color(theme.open_marker));
        }
    }
}

fn context_menu(
    ui: &mut Ui,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
    ev: &mut ProfEvents,
) {
    match st.menu_target {
        Some(Hit::Zone { zone, .. }) => {
            let Some((_, z)) = cap.find(zone) else {
                ui.close();
                return;
            };
            let z = *z;
            if ui.button(theme.strings.zoom_to.as_ref()).clicked() {
                st.fit(z.start_ns, z.end_or(cap.end_ns()), 0.05, cfg);
                ev.window_changed = Some(st.window_target());
                ui.close();
            }
            if ui.button(theme.strings.select_location.as_ref()).clicked() {
                st.pick_zone(Some(zone), Some(z.location), ev);
                ui.close();
            }
            if ui.button(theme.strings.go_to_source.as_ref()).clicked() {
                ev.go_to_source = source_link(cap, z.location);
                ui.close();
            }
            if ui.button(theme.strings.find_all.as_ref()).clicked() {
                st.pick_zone(Some(zone), Some(z.location), ev);
                st.find_by_selection();
                if st.view != ProfView::FindZone {
                    st.set_view(ProfView::FindZone);
                    ev.view_changed = Some(ProfView::FindZone);
                }
                ui.close();
            }
            // Стеки: стек этой зоны и «откуда вызывается» колсайт.
            if cap.zone_callstack(zone).is_some()
                && ui.button(theme.strings.stack_of_zone.as_ref()).clicked()
            {
                st.pick_zone(Some(zone), Some(z.location), ev);
                crate::nav::open_stack(st, ev, Some(StackSubject::Zone(zone)), None);
                ui.close();
            }
            if has_stacks(cap)
                && ui
                    .button(format!("{}…", theme.strings.hot_stacks))
                    .clicked()
            {
                st.pick_zone(Some(zone), Some(z.location), ev);
                crate::nav::open_stack(
                    st,
                    ev,
                    Some(StackSubject::Zone(zone)),
                    Some(HotStacksQuery::Zone(z.location)),
                );
                ui.close();
            }
            // Управление записью — только живой записи этого процесса.
            if cfg.live {
                ui.separator();
                let state = cap.callsite_state(z.location);
                let items = [
                    (CallsiteState::Off, &theme.strings.callsite_off),
                    (CallsiteState::Sampled(10), &theme.strings.callsite_sample),
                    (CallsiteState::On, &theme.strings.callsite_on),
                ];
                for (target, label) in items {
                    if target != state
                        && ui
                            .button(label.as_ref())
                            .on_hover_text(theme.strings.callsite_control_persistence.as_ref())
                            .clicked()
                    {
                        ev.callsite_state = Some((z.location, target));
                        ui.close();
                    }
                }
            }
            ui.separator();
            lane_menu(ui, theme, st, zone.thread_id);
        }
        Some(Hit::Run { t0, t1, thread, .. }) => {
            if ui.button(theme.strings.zoom_to.as_ref()).clicked() {
                st.fit(t0, t1, 0.05, cfg);
                ev.window_changed = Some(st.window_target());
                ui.close();
            }
            ui.separator();
            lane_menu(ui, theme, st, thread);
        }
        Some(Hit::Message { reference }) => {
            let thread = reference.thread_id();
            if let Some((_, m)) = cap.find_message_ref(reference) {
                let m = *m;
                let subject = StackSubject::MessageInstance(reference);
                if m.callstack != prof_core::CallstackId::NONE
                    && ui.button(theme.strings.stack_of_message.as_ref()).clicked()
                {
                    crate::nav::open_stack(st, ev, Some(subject), None);
                    ui.close();
                }
                if has_stacks(cap)
                    && ui
                        .button(format!("{}…", theme.strings.hot_messages))
                        .clicked()
                {
                    let hot = HotStacksQuery::Messages {
                        min_level: prof_core::Level::Trace,
                        callsite: Some(m.location),
                    };
                    crate::nav::open_stack(st, ev, Some(subject), Some(hot));
                    ui.close();
                }
                if has_stacks(cap) {
                    ui.separator();
                }
            }
            if cap.find_message_ref(reference).is_none() {
                ui.label(theme.strings.message_expired.as_ref());
            }
            lane_menu(ui, theme, st, thread);
        }
        Some(Hit::LockWait {
            thread,
            key,
            start_ns,
            ..
        }) => {
            let subject = StackSubject::LockWait {
                key,
                thread_id: thread,
                start_ns,
            };
            let has_own = crate::source_view::find_wait(cap, key, thread, start_ns)
                .is_some_and(|w| w.callstack != prof_core::CallstackId::NONE);
            if has_own && ui.button(theme.strings.stack_of_wait.as_ref()).clicked() {
                crate::nav::open_stack(st, ev, Some(subject), None);
                ui.close();
            }
            if has_stacks(cap) && ui.button(format!("{}…", theme.strings.hot_waits)).clicked() {
                let hot = HotStacksQuery::LockWaits { lock: Some(key) };
                crate::nav::open_stack(st, ev, Some(subject), Some(hot));
                ui.close();
            }
            if has_stacks(cap) {
                ui.separator();
            }
            lane_menu(ui, theme, st, thread);
        }
        Some(Hit::LaneHeader { thread }) => {
            lane_menu(ui, theme, st, thread);
        }
        Some(Hit::Memory { row, .. }) => {
            if ui.button(theme.strings.open_memory.as_ref()).clicked() {
                st.set_memory_pool(match row {
                    MemRow::Total => None,
                    MemRow::Pool(id) => Some(id),
                });
                if st.view != ProfView::Memory {
                    st.set_view(ProfView::Memory);
                    ev.view_changed = Some(ProfView::Memory);
                }
                ui.close();
            }
            if let Some((series, _)) = mem_series(cap, theme, row)
                && let Some((_, t)) = series.peak()
                && ui.button(theme.strings.mem_peak_all.as_ref()).clicked()
            {
                let half = (st.cam.goal().1 / 2.0).max(1.0) as u64;
                st.fit(t.saturating_sub(half), t.saturating_add(half), 0.0, cfg);
                ev.window_changed = Some(st.window_target());
                ui.close();
            }
        }
        Some(Hit::Plot { series, .. }) => {
            // Шкала Y этой дорожки: по окну или по всей истории.
            let current = st.plot_scale_of(series, cfg);
            for (scale, label) in [
                (PlotScale::Window, &theme.strings.plot_scale_window),
                (PlotScale::History, &theme.strings.plot_scale_history),
            ] {
                if ui.radio(current == scale, label.as_ref()).clicked() {
                    st.set_plot_scale(series, Some(scale));
                    ui.close();
                }
            }
            if st.selection.is_some() {
                ui.separator();
                selection_menu(ui, st, ev, theme);
            }
        }
        Some(Hit::Ruler { t }) => {
            // Подписи линейки, флажок, выделение.
            let current = RulerClock::of(cap, cfg, st).mode;
            for (mode, label) in [
                (RulerMode::FromStart, &theme.strings.ruler_from_start),
                (RulerMode::WallClock, &theme.strings.ruler_wall_clock),
                (RulerMode::Offsets, &theme.strings.ruler_offsets),
            ] {
                if ui.radio(current == mode, label.as_ref()).clicked() {
                    st.set_ruler_mode(Some(mode));
                    ui.close();
                }
            }
            ui.separator();
            if ui.button(theme.strings.flag_here.as_ref()).clicked() {
                st.add_flag(t, String::new());
                ui.close();
            }
            if st.selection.is_some() {
                ui.separator();
                selection_menu(ui, st, ev, theme);
            }
        }
        None => {
            if st.selection.is_some() {
                selection_menu(ui, st, ev, theme);
                ui.separator();
            }
            density_menu(ui, cfg, theme, st);
        }
    }
}

/// Пункты меню выделенного диапазона: приблизить, виды по выделению,
/// снять.
fn selection_menu(ui: &mut Ui, st: &mut ProfState, ev: &mut ProfEvents, theme: &ProfTheme) {
    if ui
        .button(theme.strings.zoom_to_selection.as_ref())
        .clicked()
    {
        st.fit_selection();
        ev.window_changed = Some(st.window_target());
        ui.close();
    }
    let views = [
        (ProfView::Stats, &theme.strings.stats_of_selection),
        (ProfView::Flame, &theme.strings.flame_of_selection),
        (ProfView::CallTree, &theme.strings.tree_of_selection),
    ];
    for (view, label) in views {
        if ui.button(label.as_ref()).clicked() {
            match view {
                ProfView::Stats => st.set_stats_scope(ViewScope::Selection),
                ProfView::Flame => st.set_flame_scope(ViewScope::Selection),
                _ => st.set_tree_scope(ViewScope::Selection),
            }
            if st.view != view {
                st.set_view(view);
                ev.view_changed = Some(view);
            }
            ui.close();
        }
    }
    if ui
        .button(theme.strings.find_in_selection.as_ref())
        .clicked()
    {
        st.set_find_scope(ViewScope::Selection);
        if st.view != ProfView::FindZone {
            st.set_view(ProfView::FindZone);
            ev.view_changed = Some(ProfView::FindZone);
        }
        ui.close();
    }
    if ui.button(theme.strings.clear_selection.as_ref()).clicked() {
        st.set_selection(None);
        ui.close();
    }
}

/// Пункты плотности строк (меню пустого места таймлайна).
fn density_menu(ui: &mut Ui, cfg: &ProfConfig, theme: &ProfTheme, st: &mut ProfState) {
    ui.label(RichText::new(theme.strings.density.as_ref()).color(theme.text_weak));
    for (d, label) in Density::ALL.into_iter().zip([
        &theme.strings.density_compact,
        &theme.strings.density_normal,
        &theme.strings.density_comfortable,
    ]) {
        if ui.radio(cfg.density == d, label.as_ref()).clicked() {
            st.set_density(Some(d));
            ui.close();
        }
    }
}

fn lane_menu(ui: &mut Ui, theme: &ProfTheme, st: &mut ProfState, thread: u32) {
    let p = st.lane(thread).unwrap_or(crate::LanePrefs {
        thread_id: thread,
        collapsed: false,
        hidden: false,
        pinned: false,
    });
    let collapse = if p.collapsed {
        &theme.strings.expand
    } else {
        &theme.strings.collapse
    };
    if ui.button(collapse.as_ref()).clicked() {
        st.set_lane_collapsed(thread, !p.collapsed);
        ui.close();
    }
    let pin = if p.pinned {
        &theme.strings.unpin
    } else {
        &theme.strings.pin
    };
    if ui.button(pin.as_ref()).clicked() {
        st.set_lane_pinned(thread, !p.pinned);
        ui.close();
    }
    if ui.button(theme.strings.hide.as_ref()).clicked() {
        st.set_lane_hidden(thread, true);
        ui.close();
    }
    ui.horizontal(|ui| {
        for (up, icon, label) in [
            (
                true,
                egui_icons::icons::ICON_ARROW_UPWARD,
                &theme.strings.lane_up,
            ),
            (
                false,
                egui_icons::icons::ICON_ARROW_DOWNWARD,
                &theme.strings.lane_down,
            ),
        ] {
            let resp = ui.button(format!("{} {label}", icon.codepoint));
            // Имя для диктора — без символа значка.
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            if resp.clicked() {
                st.move_lane(thread, up);
            }
        }
    });
    ui.separator();
    if ui.button(theme.strings.collapse_all.as_ref()).clicked() {
        st.set_all_lanes_collapsed(true);
        ui.close();
    }
    if ui.button(theme.strings.expand_all.as_ref()).clicked() {
        st.set_all_lanes_collapsed(false);
        ui.close();
    }
}

/// В захвате есть стеки (`DefCallstack`): пункты «Стеки…» имеют смысл.
pub(crate) fn has_stacks(cap: &Capture) -> bool {
    cap.mem().callstack_count() > 0
}

/// Ссылка на исходник колсайта.
pub(crate) fn source_link(cap: &Capture, location: LocationId) -> Option<SourceLink> {
    let l = cap.location(location)?;
    Some(SourceLink {
        location,
        file: l.file.clone(),
        line: l.line,
        function: l.function.clone(),
    })
}

#[cfg(test)]
mod message_identity_tests {
    use super::*;
    use egui_test_rig::{Rig, ev};

    #[test]
    fn open_message_menu_keeps_original_instance_across_retention() {
        let mut cap = Capture::new();
        let mut writer = prof_core::format::BlockWriter::new();
        writer.begin(Vec::new(), 1, 0, 0);
        for (tick, text, stack) in [(10, "first", 1), (20, "second", 2), (30, "third", 3)] {
            writer.message_stacked(
                tick,
                prof_core::Level::Info,
                None,
                prof_core::LocationId::NONE,
                text,
                stack,
            );
        }
        cap.ingest_block(&writer.finish());
        let reference = cap.lane(1).unwrap().message_ref(1).unwrap();
        let mut st = ProfState::new();
        st.menu_target = Some(Hit::Message { reference });
        // Меню уже открыто: второй экземпляр сдвинулся с index1 на index0.
        cap.retain_since(15);
        assert_eq!(cap.lane(1).unwrap().message_ref(0), Some(reference));
        let rig = Rig::new([700.0, 400.0]);
        let cfg = ProfConfig::default();
        let theme = ProfTheme::dark().english();
        let draw = |events, cap: &Capture, st: &mut ProfState| {
            rig.frame_dt(0.0, events, |ui| {
                let mut events = ProfEvents::default();
                context_menu(ui, cap, &cfg, &theme, st, &mut events);
            })
        };
        drop(draw(vec![], &cap, &mut st));
        let out = draw(vec![], &cap, &mut st);
        let hit = out
            .find_text(theme.strings.stack_of_message.as_ref())
            .unwrap();
        let at = hit.pos + hit.galley.size() / 2.0;
        drop(draw(ev::click(at, egui::Modifiers::NONE), &cap, &mut st));
        assert_eq!(
            st.stack_subject(),
            Some(StackSubject::MessageInstance(reference))
        );
        cap.retain_since(25);
        let out = draw(vec![], &cap, &mut st);
        assert!(out.has_text(theme.strings.message_expired.as_ref()));
        assert!(!out.has_text(theme.strings.stack_of_message.as_ref()));
        assert_eq!(
            st.stack_subject(),
            Some(StackSubject::MessageInstance(reference)),
            "истёкшее меню не открывает третий экземпляр"
        );
    }
}
