//! Вид «Найти зону» (SPEC §5.8, §8.2): все экземпляры колсайта (или
//! колсайтов с подстрокой в имени) — сводка с перцентилями,
//! лог-гистограмма длительностей с выбором диапазона (перетаскиванием) и
//! таблица экземпляров на `egui-vtable` (клик — к зоне на таймлайне).
//! Поиск — в фоне на снимке истории ([`crate::jobs`]).

use std::cmp::Ordering;
use std::fmt::Write as _;
use std::time::Duration;

use egui::{Id, Rect, RichText, Sense, Stroke, TextEdit, Ui, UiBuilder, pos2, vec2};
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
    /// Прямоугольник гистограммы последнего кадра (тесты).
    hist_rect: Option<Rect>,
    rows: Vec<usize>,
    version: u64,
    table: TableState,
    cols: Vec<ColumnDef>,
}

impl FindView {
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
                let fv = &mut st.find;
                ui.selectable_value(
                    &mut fv.window_only,
                    true,
                    theme.strings.scope_window.as_ref(),
                );
                ui.selectable_value(
                    &mut fv.window_only,
                    false,
                    theme.strings.scope_history.as_ref(),
                );
                ui.separator();
                thread_combo(ui, id.with("find-thread"), cap, theme, &mut fv.thread);
                ui.separator();
                if ui
                    .button("◀")
                    .on_hover_text(theme.strings.prev.as_ref())
                    .clicked()
                {
                    step = Some(false);
                }
                if ui
                    .button("▶")
                    .on_hover_text(theme.strings.next.as_ref())
                    .clicked()
                {
                    step = Some(true);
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
    let key = Key {
        target: target.clone(),
        window: st.find.window_only.then(|| st.window()),
        thread: st.find.thread,
    };
    let busy = st.jobs.busy(Kind::Find);
    let data_gen = st.data_gen(cap, st.find.window_only);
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
    if changed_query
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
    let selection_changed = histogram(ui, id, hist, cfg, theme, fv, anim);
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
    let ctx = Ctx { cap, result };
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

/// Лог-гистограмма длительностей; перетаскивание выбирает диапазон,
/// клик без перетаскивания — сбрасывает; колесо — масштаб оси к курсору,
/// Shift+колесо и средняя кнопка — сдвиг, двойной клик — весь результат.
/// `true` — диапазон сменился.
fn histogram(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    fv: &mut FindView,
    anim: Anim,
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
    let lo = h.min_bound().max(1) as f64;
    let hi = (h.max_bound().max(h.min_bound() + 1)) as f64;
    let (llo, lhi) = (lo.ln(), hi.ln().max(lo.ln() + 1e-9));
    let resp = ui.interact(rect, id.with("find-hist"), Sense::click_and_drag());
    fv.hist_rect = Some(rect);
    // Камера оси в логарифме длительности.
    chart_axis(
        ui,
        &resp,
        rect,
        &mut fv.hist_cam,
        &mut fv.hist_manual,
        ChartAxis {
            bounds: (llo, lhi),
            auto: (llo, lhi - llo),
            min_span: 0.05,
            drag: DragMode::Custom,
            zoom_speed: cfg.wheel_zoom_speed,
        },
        anim,
    );
    let (cs, cl) = (fv.hist_cam.start, fv.hist_cam.span.max(1e-9));
    let p = p.with_clip_rect(rect.intersect(p.clip_rect()));
    let x_of = |ns: f64| rect.left() + ((ns.max(1.0).ln() - cs) / cl) as f32 * rect.width();
    let ns_of = |x: f32| ((cs + f64::from((x - rect.left()) / rect.width()) * cl).exp()) as u64;
    let max_count = h.buckets().map(|b| b.2).max().unwrap_or(1).max(1) as f32;
    for (low, width, count) in h.buckets() {
        let x0 = x_of(low as f64);
        let x1 = x_of((low + width) as f64).max(x0 + 1.0);
        let y = rect.bottom() - (count as f32 / max_count) * (rect.height() - 4.0);
        let in_range = fv.range.is_none_or(|(a, b)| low + width > a && low <= b);
        let color = if in_range {
            theme.accent
        } else {
            theme.text_weak.gamma_multiply(0.4)
        };
        p.rect_filled(
            Rect::from_min_max(pos2(x0, y), pos2(x1, rect.bottom())),
            0.0,
            color,
        );
    }
    for (v, c) in [
        (result.summary.p50_ns, theme.text),
        (result.summary.p95_ns, theme.msg_warn),
        (result.summary.p99_ns, theme.msg_error),
    ] {
        let x = x_of(v as f64);
        p.vline(x, rect.y_range(), Stroke::new(1.0, c));
    }
    if let Some((a, b)) = fv.range {
        let r = Rect::from_min_max(
            pos2(x_of(a as f64), rect.top()),
            pos2(x_of(b as f64), rect.bottom()),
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
