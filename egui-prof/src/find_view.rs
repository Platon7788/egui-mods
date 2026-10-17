//! Вид «Найти зону» (SPEC §5.8, §8.2): все экземпляры колсайта (или
//! колсайтов с подстрокой в имени) — сводка с перцентилями,
//! лог-гистограмма длительностей с выбором диапазона (перетаскиванием) и
//! таблица экземпляров на `egui-vtable` (клик — к зоне на таймлайне).
//! Поиск — в фоне на снимке истории ([`crate::jobs`]).

use std::cmp::Ordering;
use std::fmt::Write as _;
use std::time::Duration;

use egui::{Id, Rect, RichText, Sense, Stroke, TextEdit, Ui, UiBuilder, pos2, vec2};
use egui_icons::icons::{ICON_CHEVRON_LEFT, ICON_CHEVRON_RIGHT};
use egui_vtable::{
    Align, ColumnDef, Selection, TableConfig, TableRowCtx, TableState, virtual_table_with,
};
use prof_core::analysis::{FindQuery, FindResult, ZoneMatcher};
use prof_core::{Capture, LocationId, TimeRange};

use crate::camera::{Anim, AxisCamera, ChartAxis, DragMode, chart_axis};
use crate::config::ProfConfig;
use crate::events::ProfEvents;
use crate::fmt::{write_duration, write_timestamp};
use crate::insights_view::placeholder;
use crate::jobs::{Kind, Request};
use crate::nav;
use crate::state::ProfState;
use crate::stats::thread_combo;
use crate::theme::ProfTheme;
use crate::yscale::YScale;

/// Что ищем.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    Callsite(LocationId),
    Name(String),
}

/// Ключ запроса: смена — новый поиск сразу.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Key {
    target: Target,
    // Поиск по имени зависит от поздних определений даже в замершем окне.
    definitions: Option<(u64, u64)>,
    window: Option<TimeRange>,
    thread: Option<u32>,
}

/// Состояние вида.
#[derive(Debug, Default)]
pub(crate) struct FindView {
    /// Подстрока имени (когда колсайт не выбран или не «за выделением»).
    pub(crate) name: String,
    /// Искать выделенный колсайт.
    pub(crate) by_name: bool,
    /// Только окно (иначе вся история).
    pub(crate) window_only: bool,
    /// Только выделенный диапазон ([`crate::ProfState::selection`]; без
    /// выделения — как `window_only`).
    pub(crate) in_selection: bool,
    /// Гистограмма по линейной оси длительностей (иначе — логарифм).
    pub(crate) linear: bool,
    pub(crate) thread: Option<u32>,
    result: Option<FindResult>,
    result_key: Option<Key>,
    took: Duration,
    requested: Option<(Key, u64)>,
    requested_at: f64,
    /// Выбранный диапазон длительностей гистограммы.
    range: Option<(u64, u64)>,
    drag_from: Option<f32>,
    /// Камера оси гистограммы (логарифм длительности) и «пользователь её
    /// трогал» (иначе — весь результат).
    hist_cam: AxisCamera,
    hist_manual: bool,
    /// Ось камеры гистограммы — линейная (смена оси — камера заново).
    cam_linear: bool,
    /// Столбики кадра `(x0, x1, от, до, число)` (буфер).
    bars: Vec<(f32, f32, u64, u64, u64)>,
    /// Устойчивая шкала числа экземпляров и её верх на последнем кадре.
    y_scale: YScale,
    y_max: f64,
    /// Прямоугольник гистограммы последнего кадра (тесты).
    hist_rect: Option<Rect>,
    rows: Vec<usize>,
    version: u64,
    table: TableState,
    cols: Vec<ColumnDef>,
}

impl FindView {
    pub(crate) fn metadata_stale(&self, cap: &Capture) -> bool {
        self.result_key.as_ref().is_some_and(|key| {
            key.definitions
                .is_some_and(|revision| revision != cap.locations_revision())
        })
    }

    pub(crate) fn result_thread(&self) -> Option<Option<u32>> {
        self.result_key.as_ref().map(|key| key.thread)
    }

    pub fn accept(&mut self, result: FindResult, took: Duration) {
        self.result = Some(result);
        self.result_key = self.requested.as_ref().map(|r| r.0.clone());
        self.took = took;
        self.refilter();
    }

    /// Окно камеры гистограммы `(start, span)` в логарифме длительности
    /// и прямоугольник гистограммы последнего кадра.
    pub fn hist_view(&self) -> ((f64, f64), Rect) {
        (
            (self.hist_cam.start, self.hist_cam.span),
            self.hist_rect.unwrap_or(Rect::NOTHING),
        )
    }

    /// Верх шкалы Y гистограммы на последнем кадре.
    pub fn hist_scale(&self) -> f64 {
        self.y_max
    }

    /// Выбранный диапазон длительностей гистограммы, нс.
    pub fn range(&self) -> Option<(u64, u64)> {
        self.range
    }

    fn refilter(&mut self) {
        self.rows.clear();
        if let Some(r) = &self.result {
            match self.range {
                Some((lo, hi)) => self.rows.extend(r.with_duration(lo, hi)),
                None => self.rows.extend(0..r.hits.len()),
            }
        }
        self.version += 1;
    }

    /// Забыть результат, запрос, диапазон гистограммы и выделение (другой
    /// захват); цель, строка имени, область и поток остаются.
    pub fn reset(&mut self) {
        self.result = None;
        self.result_key = None;
        self.took = Duration::ZERO;
        self.requested = None;
        self.range = None;
        self.drag_from = None;
        self.rows.clear();
        self.version += 1;
        self.table.clear_selection();
    }

    pub fn by_selection(&mut self) {
        self.by_name = false;
    }

    pub fn result(&self) -> Option<&FindResult> {
        self.result.as_ref()
    }
}

struct Ctx<'a> {
    cap: &'a Capture,
    result: &'a FindResult,
    theme: &'a ProfTheme,
}

impl TableRowCtx<Ctx<'_>> for usize {
    fn cell(&self, ctx: &Ctx<'_>, col: usize, out: &mut String) {
        out.clear();
        let Some(h) = ctx.result.hits.get(*self) else {
            return;
        };
        match col {
            0 => write_timestamp(out, h.start_ns().saturating_sub(ctx.cap.start_ns())),
            1 => write_duration(out, h.duration_ns),
            2 => write_duration(out, h.self_ns),
            3 => out.push_str(ctx.cap.lane(h.zone.thread_id).map_or("?", |l| l.name())),
            4 => {
                if let Some((lane, z)) = ctx.cap.find(h.zone)
                    && let Some(arg) = lane.arg(z)
                {
                    out.push_str(arg);
                }
            }
            _ => {}
        }
    }

    fn cell_display(
        &self,
        ctx: &Ctx<'_>,
        col: usize,
        layout: &egui_vtable::CellTextLayout<'_>,
        out: &mut String,
    ) {
        if col != 4 {
            self.cell(ctx, col, out);
            return;
        }
        out.clear();
        let Some((lane, zone)) = ctx
            .result
            .hits
            .get(*self)
            .and_then(|hit| ctx.cap.find(hit.zone))
        else {
            out.push_str(ctx.theme.strings.text_unavailable.as_ref());
            return;
        };
        let text = lane.arg(zone).unwrap_or("");
        if let Some(status) = lane.arg_status(zone) {
            if let Some(hint) = crate::messages::text_display_hint(status, text, ctx.theme) {
                out.push_str(hint);
                if !text.is_empty() {
                    out.push_str(" · ");
                }
            }
            crate::messages::text_preview(text, layout, out);
        } else {
            out.push_str(ctx.theme.strings.arg_absent.as_ref());
        }
    }

    fn compare(&self, ctx: &Ctx<'_>, other: &Self, col: usize) -> Ordering {
        let (Some(a), Some(b)) = (ctx.result.hits.get(*self), ctx.result.hits.get(*other)) else {
            return Ordering::Equal;
        };
        match col {
            1 => a.duration_ns.cmp(&b.duration_ns),
            2 => a.self_ns.cmp(&b.self_ns),
            3 => a.zone.thread_id.cmp(&b.zone.thread_id),
            _ => Ordering::Equal,
        }
        .then(a.start_ns().cmp(&b.start_ns()))
    }

    fn matches(&self, _ctx: &Ctx<'_>, _needle: &str) -> bool {
        true
    }

    fn key(&self, ctx: &Ctx<'_>) -> Option<u64> {
        let h = ctx.result.hits.get(*self)?;
        Some(h.start_ns() ^ (u64::from(h.zone.thread_id) << 48) ^ (u64::from(h.zone.depth) << 40))
    }
}

fn columns(theme: &ProfTheme) -> Vec<ColumnDef> {
    let num = |s: &str| ColumnDef::new(s).fixed(92.0).align(Align::Right).mono(true);
    vec![
        num(&theme.strings.col_time).fixed(110.0),
        num(&theme.strings.col_duration),
        num(&theme.strings.col_self),
        ColumnDef::new(theme.strings.col_thread.as_ref()).fixed(120.0),
        ColumnDef::new(theme.strings.col_text.as_ref())
            .stretch(1.0)
            .min(80.0),
    ]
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
    let now = st.now_time;
    let (win_start, win_span) = st.window_f64();
    let status = crate::jobs::job_status(
        theme,
        st.jobs.busy(Kind::Find),
        st.job_error(Kind::Find),
        st.find.result.is_some(),
    );
    // Шапка: цель, область, поток, навигация, состояние расчёта.
    let head_h = 26.0;
    let head = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + head_h));
    ui.painter().rect_filled(head, 0.0, theme.strip_bg);
    let mut step: Option<bool> = None;
    ui.scope_builder(
        UiBuilder::new().max_rect(head.shrink2(vec2(6.0, 2.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                let fv = &mut st.find;
                ui.selectable_value(&mut fv.by_name, false, theme.strings.find_selected.as_ref());
                ui.selectable_value(&mut fv.by_name, true, theme.strings.find_by_name.as_ref());
                if fv.by_name {
                    ui.add(
                        TextEdit::singleline(&mut fv.name)
                            .hint_text(theme.strings.find_hint.to_string())
                            .desired_width(160.0),
                    );
                } else {
                    let name = st
                        .selected_location
                        .and_then(|l| cap.location(l))
                        .map_or(theme.strings.find_none.as_ref(), |l| l.name.as_ref());
                    ui.label(RichText::new(name).color(theme.location_outline));
                }
                ui.separator();
                let has_sel = st.selection.is_some();
                let fv = &mut st.find;
                let sel = fv.in_selection && has_sel;
                if ui
                    .selectable_label(fv.window_only && !sel, theme.strings.scope_window.as_ref())
                    .clicked()
                {
                    fv.window_only = true;
                    fv.in_selection = false;
                }
                if has_sel
                    && ui
                        .selectable_label(sel, theme.strings.scope_selection.as_ref())
                        .clicked()
                {
                    fv.in_selection = true;
                }
                if ui
                    .selectable_label(
                        !fv.window_only && !sel,
                        theme.strings.scope_history.as_ref(),
                    )
                    .clicked()
                {
                    fv.window_only = false;
                    fv.in_selection = false;
                }
                ui.separator();
                ui.checkbox(&mut fv.linear, theme.strings.hist_linear.as_ref())
                    .on_hover_text(theme.strings.hist_linear_hint.as_ref());
                ui.separator();
                thread_combo(ui, id.with("find-thread"), cap, theme, &mut fv.thread);
                ui.separator();
                for (forward, icon, hint) in [
                    (false, ICON_CHEVRON_LEFT, &theme.strings.prev),
                    (true, ICON_CHEVRON_RIGHT, &theme.strings.next),
                ] {
                    let resp = ui.button(icon.rich_text());
                    // Имя для экранного диктора — подпись, а не символ значка.
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
                    if resp.on_hover_text(hint.as_ref()).clicked() {
                        step = Some(forward);
                    }
                }
                if let Some((s, color)) = status {
                    ui.separator();
                    ui.label(RichText::new(s).color(color));
                }
            });
        },
    );

    // Запрос.
    let target = if st.find.by_name {
        let n = st.find.name.trim();
        (!n.is_empty()).then(|| Target::Name(n.to_owned()))
    } else {
        st.selected_location.map(Target::Callsite)
    };
    let body = Rect::from_min_max(pos2(rect.left(), head.bottom()), rect.max);
    let Some(target) = target else {
        placeholder(ui, body, theme, &theme.strings.find_prompt);
        return;
    };
    // Поток ушёл из истории — фильтр снимаем; пустую историю (только что
    // очищена) не считаем: поток вернётся с новыми данными.
    if !cap.is_empty() && st.find.thread.is_some_and(|t| cap.lane(t).is_none()) {
        st.find.thread = None;
    }
    // Область: выделение, окно или вся история.
    let selection = st.selection.filter(|_| st.find.in_selection);
    let key = Key {
        target: target.clone(),
        definitions: matches!(target, Target::Name(_)).then(|| cap.locations_revision()),
        window: selection.or_else(|| st.find.window_only.then(|| st.window())),
        thread: st.find.thread,
    };
    let busy = st.jobs.busy(Kind::Find);
    let data_gen = if selection.is_some() {
        st.sel_gen
    } else {
        st.data_gen(cap, st.find.window_only)
    };
    // Пока тянут окно — без пересчёта на каждый кадр: после отпускания.
    let dragging = ui.ctx().input(|i| i.pointer.any_down()) || st.cam.is_animating();
    let fv = &mut st.find;
    let (changed_query, stale_data) = match &fv.requested {
        None => (true, false),
        Some((k, g)) => (
            // Окно, которое едет за хвостом, — не смена запроса, а данные.
            k.target != key.target
                || k.thread != key.thread
                || k.window.is_some() != key.window.is_some()
                || (k.window != key.window && !st.follow && !dragging),
            k.window != key.window || *g != data_gen,
        ),
    };
    let definitions_changed = fv
        .requested
        .as_ref()
        .is_some_and(|(old, _)| old.definitions != key.definitions);
    if changed_query
        || definitions_changed
        || crate::jobs::throttle(
            ui.ctx(),
            cfg.analysis_refresh_ms,
            now,
            fv.requested_at,
            stale_data && !busy && !dragging,
        )
    {
        if changed_query {
            fv.range = None;
        }
        let matcher = match &target {
            Target::Callsite(l) => ZoneMatcher::Callsite(*l),
            Target::Name(n) => ZoneMatcher::NameContains(n.clone()),
        };
        let mut q = FindQuery::new(matcher);
        q.range = key.window.unwrap_or_else(TimeRange::all);
        q.thread = key.thread;
        q.include_open = true;
        q.now_ns = cap.end_ns();
        fv.requested = Some((key, data_gen));
        fv.requested_at = now;
        st.submit_job(ui.ctx(), cap, Request::Find(Box::new(q)));
    }
    let busy = st.jobs.busy(Kind::Find);

    let failed = st.job_error(Kind::Find).map(str::to_owned);
    let anim = Anim::of(st);
    let now_t = st.now_time;
    let fv = &mut st.find;
    let Some(result) = fv.result.as_ref() else {
        placeholder(
            ui,
            body,
            theme,
            &crate::jobs::pending_text(theme, failed.as_deref(), busy),
        );
        return;
    };
    // Сводка.
    let line_h = 20.0;
    let summary = Rect::from_min_max(body.min, pos2(body.right(), body.top() + line_h));
    let mut s = String::new();
    let sm = &result.summary;
    let _ = write!(
        s,
        "{} {} · {} ",
        sm.count, theme.strings.instances, theme.strings.sum
    );
    write_duration(&mut s, sm.total_ns);
    for (label, v) in [
        ("min", sm.min_ns),
        ("p50", sm.p50_ns),
        ("p90", sm.p90_ns),
        ("p95", sm.p95_ns),
        ("p99", sm.p99_ns),
        ("max", sm.max_ns),
    ] {
        let _ = write!(s, " · {label} ");
        write_duration(&mut s, v);
    }
    if busy {
        let _ = write!(s, " · {}", theme.strings.computing);
    }
    ui.painter().text(
        summary.left_center() + vec2(6.0, 0.0),
        egui::Align2::LEFT_CENTER,
        s,
        theme.font_small.clone(),
        theme.text,
    );
    // Гистограмма.
    let hist_h = (body.height() * 0.3).clamp(48.0, 120.0);
    let hist = Rect::from_min_max(
        pos2(body.left() + 6.0, summary.bottom()),
        pos2(body.right() - 6.0, summary.bottom() + hist_h),
    );
    let selection_changed = histogram(ui, id, hist, cfg, theme, fv, anim, now_t);
    if selection_changed {
        fv.refilter();
    }
    let fv = &mut st.find;
    let Some(result) = fv.result.as_ref() else {
        return;
    };
    // Экземпляры.
    let table_rect = Rect::from_min_max(pos2(body.left(), hist.bottom() + 4.0), body.max);
    if fv.cols.is_empty() || fv.cols[1].name != theme.strings.col_duration.as_ref() {
        fv.cols = columns(theme);
    }
    let tcfg = TableConfig {
        selection: Selection::Single,
        ..TableConfig::default()
    };
    let ctx = Ctx { cap, result, theme };
    let events = ui
        .scope_builder(UiBuilder::new().max_rect(table_rect), |ui| {
            virtual_table_with(
                ui,
                id.with("find-hits"),
                &fv.rows,
                &ctx,
                fv.version,
                &fv.cols,
                &tcfg,
                &theme.table,
                &mut fv.table,
            )
        })
        .inner;
    let mut goto = events
        .clicked
        .or(events.activated)
        .and_then(|i| fv.rows.get(i))
        .and_then(|&h| result.hits.get(h))
        .map(|h| h.zone);
    if let Some(forward) = step {
        let mid = (win_start + win_span / 2.0).max(0.0) as u64;
        let i = if forward {
            result.next_after(mid)
        } else {
            result.prev_before(mid)
        };
        goto = i.and_then(|i| result.hits.get(i)).map(|h| h.zone).or(goto);
    }
    if let Some(zone) = goto {
        nav::goto_zone(cap, st, cfg, ev, zone);
    }
}

/// Гистограмма длительностей (ось — логарифм или, по переключателю,
/// линейная); перетаскивание выбирает диапазон, клик без перетаскивания —
/// сбрасывает; колесо — масштаб оси к курсору, Shift+колесо и средняя
/// кнопка — сдвиг, двойной клик — весь результат. Ось Y — устойчивая
/// шкала числа экземпляров (рост сразу, сжатие с задержкой) с подписью
/// верха; ось X — подписи длительностей. `true` — диапазон сменился.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn histogram(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    fv: &mut FindView,
    anim: Anim,
    now: f64,
) -> bool {
    let Some(result) = &fv.result else {
        return false;
    };
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 2.0, theme.frame_bar_bg);
    let h = &result.histogram;
    if h.is_empty() {
        return false;
    }
    // Смена оси (лог ↔ линейная) — камера заново «всё».
    if fv.cam_linear != fv.linear {
        fv.cam_linear = fv.linear;
        fv.hist_manual = false;
    }
    let linear = fv.linear;
    let fwd = move |ns: f64| {
        if linear {
            ns.max(0.0)
        } else {
            ns.max(1.0).ln()
        }
    };
    let back = move |v: f64| if linear { v.max(0.0) } else { v.exp() };
    let lo = h.min_bound().max(1) as f64;
    let hi = (h.max_bound().max(h.min_bound() + 1)) as f64;
    let (llo, lhi) = if linear {
        (0.0, hi.max(1.0))
    } else {
        (lo.ln(), hi.ln().max(lo.ln() + 1e-9))
    };
    let resp = ui.interact(rect, id.with("find-hist"), Sense::click_and_drag());
    fv.hist_rect = Some(rect);
    chart_axis(
        ui,
        &resp,
        rect,
        &mut fv.hist_cam,
        &mut fv.hist_manual,
        ChartAxis {
            bounds: (llo, lhi),
            auto: (llo, lhi - llo),
            min_span: if linear { 10.0 } else { 0.05 },
            drag: DragMode::Custom,
            zoom_speed: cfg.wheel_zoom_speed,
        },
        anim,
    );
    let (cs, cl) = (fv.hist_cam.start, fv.hist_cam.span.max(1e-9));
    let p = p.with_clip_rect(rect.intersect(p.clip_rect()));
    // Место под подписи оси X снизу.
    let axis_h = 13.0;
    let plot = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - axis_h));
    let x_of = |ns: f64| plot.left() + ((fwd(ns) - cs) / cl) as f32 * plot.width();
    let ns_of = |x: f32| back(cs + f64::from((x - plot.left()) / plot.width()) * cl) as u64;
    // Столбики: лог — корзины гистограммы; линейная ось — столбцы по 3 px
    // (число экземпляров между границами столбца).
    fv.bars.clear();
    if linear {
        let cols = ((plot.width() / 3.0).floor() as usize).max(1);
        for k in 0..cols {
            let x0 = plot.left() + k as f32 * 3.0;
            let (a, b) = (ns_of(x0), ns_of(x0 + 3.0));
            if b <= a {
                continue;
            }
            let n = h.count_between(a, b.saturating_sub(1));
            if n > 0 {
                fv.bars.push((x0, x0 + 3.0, a, b, n));
            }
        }
    } else {
        for (low, width, count) in h.buckets() {
            let x0 = x_of(low as f64);
            let x1 = x_of((low + width) as f64).max(x0 + 1.0);
            if x1 < plot.left() || x0 > plot.right() {
                continue;
            }
            fv.bars.push((x0, x1, low, low + width, u64::from(count)));
        }
    }
    // Устойчивая шкала Y по видимым столбикам.
    let observed = fv.bars.iter().map(|b| b.4).max().unwrap_or(0) as f64;
    let hold = f64::from(cfg.axis_shrink_ms) / 1000.0;
    let (_, y_max) = if observed > 0.0 {
        fv.y_scale.update(0.0, observed, now, hold)
    } else {
        fv.y_scale.current()
    };
    let y_max = y_max.max(1.0);
    fv.y_max = y_max;
    let top = plot.top() + 12.0;
    let grid = Stroke::new(1.0, theme.axis_grid);
    p.hline(plot.x_range(), top, grid);
    for &(x0, x1, low, high, count) in &fv.bars {
        let y = plot.bottom() - (count as f64 / y_max).min(1.0) as f32 * (plot.bottom() - top);
        let in_range = fv.range.is_none_or(|(a, b)| high > a && low <= b);
        let color = if in_range {
            theme.accent
        } else {
            theme.text_weak.gamma_multiply(0.4)
        };
        p.rect_filled(
            Rect::from_min_max(pos2(x0, y), pos2(x1.max(x0 + 1.0), plot.bottom())),
            0.0,
            color,
        );
    }
    // Подпись верха шкалы Y — справа вверху.
    p.text(
        pos2(plot.right() - 4.0, plot.top() + 1.0),
        egui::Align2::RIGHT_TOP,
        format!("{y_max:.0}"),
        theme.font_small.clone(),
        theme.axis_text,
    );
    // Ось X: отметки длительностей (лог — степени десяти, линейная —
    // «красивый» шаг), подписи не ближе 70 px.
    let (a_ns, b_ns) = (back(cs), back(cs + cl));
    let mut ticks = [0f64; 24];
    let mut n = 0;
    if linear {
        let step = crate::yscale::nice_step((b_ns - a_ns) / 6.0).max(1.0);
        let mut t = (a_ns / step).ceil() * step;
        while t <= b_ns && n < ticks.len() {
            ticks[n] = t;
            n += 1;
            t += step;
        }
    } else {
        let mut t = 10f64.powf(a_ns.max(1.0).log10().ceil());
        while t <= b_ns && n < ticks.len() {
            ticks[n] = t;
            n += 1;
            t *= 10.0;
        }
    }
    let mut last_right = f32::NEG_INFINITY;
    for &t in &ticks[..n] {
        let x = x_of(t);
        if x < plot.left() || x > plot.right() || x < last_right + 8.0 {
            continue;
        }
        p.vline(
            x,
            plot.bottom()..=plot.bottom() + 3.0,
            Stroke::new(1.0, theme.axis_text),
        );
        let g = p.layout_no_wrap(
            crate::fmt::duration(t as u64),
            theme.font_small.clone(),
            theme.axis_text,
        );
        let gx = (x - g.size().x / 2.0).clamp(plot.left(), plot.right() - g.size().x);
        if gx < last_right + 8.0 {
            continue;
        }
        last_right = gx + g.size().x;
        p.galley(pos2(gx, plot.bottom() + 1.0), g, theme.axis_text);
    }
    for (v, c) in [
        (result.summary.p50_ns, theme.text),
        (result.summary.p95_ns, theme.msg_warn),
        (result.summary.p99_ns, theme.msg_error),
    ] {
        let x = x_of(v as f64);
        p.vline(x, plot.y_range(), Stroke::new(1.0, c));
    }
    if let Some((a, b)) = fv.range {
        let r = Rect::from_min_max(
            pos2(x_of(a as f64), plot.top()),
            pos2(x_of(b as f64), plot.bottom()),
        );
        p.rect_filled(r, 0.0, theme.range_fill);
    }
    let mut changed = false;
    if resp.drag_started()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        fv.drag_from = Some(pos.x);
    }
    if let (Some(x0), Some(pos)) = (fv.drag_from, resp.interact_pointer_pos())
        && resp.dragged()
    {
        let (a, b) = (x0.min(pos.x), x0.max(pos.x));
        let next = Some((ns_of(a), ns_of(b).max(ns_of(a))));
        if next != fv.range {
            fv.range = next;
            changed = true;
        }
    }
    if resp.drag_stopped() {
        fv.drag_from = None;
    }
    if resp.clicked() && fv.range.is_some() {
        fv.range = None;
        changed = true;
    }
    if let Some(pos) = resp.hover_pos() {
        let ns = ns_of(pos.x);
        let mut s = crate::fmt::duration(ns);
        let n = h.count_between(ns_of(pos.x - 2.0), ns_of(pos.x + 2.0));
        let _ = write!(s, " · {n}");
        resp.on_hover_text_at_pointer(s);
    }
    changed
}
