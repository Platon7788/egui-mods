//! Вид «Блокировки» (SPEC §5.5, §8.2): сводка `prof_core::sync` на
//! `egui-vtable` — захваты, доля конкуренции, ожидание и удержание (сумма,
//! максимум); подробности выбранной — худшее ожидание (кто ждал, кто
//! держал, где), самое долгое удержание, места захвата, блокировщики, со
//! ссылками на таймлайн. Расчёт — в фоне на снимке ([`crate::jobs`]).

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::time::Duration;

use egui::{Id, Rect, RichText, ScrollArea, Ui, UiBuilder, pos2, vec2};
use egui_vtable::{
    Align, ColumnDef, Selection, TableConfig, TableRowCtx, TableState, virtual_table_with,
};
use prof_core::analysis::{LockSummary, lock_report};
use prof_core::{Capture, LocationId, LockKey, TimeRange};

use crate::config::ProfConfig;
use crate::events::ProfEvents;
use crate::fmt::write_duration;
use crate::insights_view::placeholder;
use crate::jobs::{Kind, Request};
use crate::nav;
use crate::state::ProfState;
use crate::theme::ProfTheme;

/// Строк в списках подробностей; остальное — одной строкой «ещё».
const DETAIL_ROWS: usize = 8;

/// Расчёт вида (поток задач).
#[derive(Debug)]
pub(crate) struct LockReport {
    summaries: Vec<LockSummary>,
    details: HashMap<LockKey, WaitDetails>,
}

/// Ожидания: счёт — как в сводке ([`LockSummary::contended`] и
/// [`LockSummary::ongoing_waits`]), время — в окне.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
struct WaitCount {
    /// Закончившихся в окне.
    finished: u64,
    /// Идущих.
    ongoing: u64,
    /// Время в окне, нс.
    ns: u64,
}

/// Чего нет в [`LockSummary`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct WaitDetails {
    /// Держатель неизвестен: в [`LockSummary::blockers`] их нет.
    unknown: WaitCount,
    /// Идущие ожидания по местам: [`LockSummary::sites`] считает только
    /// закончившиеся.
    ongoing_sites: HashMap<LocationId, u64>,
}

/// Сводка блокировок и подробности ожиданий за окно.
pub(crate) fn lock_job(cap: &Capture, range: TimeRange, by_name: bool) -> LockReport {
    LockReport {
        summaries: lock_report(cap, range, by_name),
        details: wait_details(cap, range, by_name),
    }
}

/// Подробности ожиданий по ключам сводки. Отбор, счёт и время — как у
/// [`lock_report`]: неизвестные вместе с `blockers` дают `wait_total_ns`.
fn wait_details(cap: &Capture, range: TimeRange, by_name: bool) -> HashMap<LockKey, WaitDetails> {
    let now = cap.last_event_ns();
    let mut out: HashMap<LockKey, WaitDetails> = HashMap::new();
    for track in cap.locks() {
        let key = LockKey {
            instance: if by_name { 0 } else { track.key().instance },
            ..track.key()
        };
        let ongoing = track
            .ongoing_waits()
            .iter()
            .filter(|w| w.start_ns <= range.end_ns);
        for w in track.waits_in(range).iter().chain(ongoing) {
            let end = w.start_ns + w.duration_or(now);
            let ns = end
                .min(range.end_ns)
                .saturating_sub(w.start_ns.max(range.start_ns));
            let ongoing = w.is_ongoing();
            let finished = !ongoing && range.contains(end);
            // Нулевой длины: мгновенное в окне или идущее, начатое в самом
            // конце истории. Кончившееся ровно в начале окна — не в счёт.
            let touches =
                (end == w.start_ns && range.contains(end)) || (ongoing && end >= range.start_ns);
            if ns == 0 && !touches {
                continue;
            }
            if ongoing && let Some(site) = w.site {
                let sites = &mut out.entry(key).or_default().ongoing_sites;
                *sites.entry(site).or_default() += 1;
            }
            if w.holder.is_none() {
                let u = &mut out.entry(key).or_default().unknown;
                u.finished += u64::from(finished);
                u.ongoing += u64::from(ongoing);
                u.ns += ns;
            }
        }
    }
    out
}

/// Дописать «, идущих: N», если они есть: закончившиеся и идущие ожидания
/// таблица и оба списка подробностей считают порознь и одинаково.
fn write_ongoing(out: &mut String, label: &str, ongoing: u64) {
    if ongoing > 0 {
        let _ = write!(out, ", {label}: {ongoing}");
    }
}

/// Состояние вида.
#[derive(Debug, Default)]
pub(crate) struct LocksView {
    report: Option<Vec<LockSummary>>,
    /// Подробности ожиданий — по ключам `report`.
    details: HashMap<LockKey, WaitDetails>,
    took: Duration,
    /// Сводка по экземплярам (иначе — по имени).
    pub(crate) per_instance: bool,
    /// Только окно (иначе вся история).
    pub(crate) window_only: bool,
    requested: Option<(u64, Option<TimeRange>, bool)>,
    requested_at: f64,
    rows: Vec<usize>,
    version: u64,
    table: TableState,
    cols: Vec<ColumnDef>,
    /// Выбранная блокировка — по ключу: порядок строк после пересчёта
    /// может смениться.
    selected: Option<LockKey>,
}

impl LocksView {
    pub fn accept(&mut self, report: LockReport, took: Duration) {
        self.rows = (0..report.summaries.len()).collect();
        self.report = Some(report.summaries);
        self.details = report.details;
        self.took = took;
        self.version += 1;
    }

    /// Забыть результат, запрос и выделение (другой захват); область и
    /// группировка остаются.
    pub fn reset(&mut self) {
        self.report = None;
        self.details.clear();
        self.took = Duration::ZERO;
        self.requested = None;
        self.rows.clear();
        self.version += 1;
        self.table.clear_selection();
        self.selected = None;
    }

    /// Ключ выбранной блокировки.
    pub fn selected(&self) -> Option<LockKey> {
        self.selected
    }

    pub fn report(&self) -> Option<&[LockSummary]> {
        self.report.as_deref()
    }
}

struct Ctx<'a> {
    cap: &'a Capture,
    report: &'a [LockSummary],
    /// Подпись числа идущих ожиданий.
    ongoing: &'a str,
}

fn name(cap: &Capture, s: &LockSummary) -> String {
    let n = cap.location(s.key.lock).map_or("?", |l| l.name.as_ref());
    if s.key.instance == 0 {
        if s.instances > 1 {
            format!("{n} ×{}", s.instances)
        } else {
            n.to_owned()
        }
    } else {
        format!("{n} #{}", s.key.instance)
    }
}

impl TableRowCtx<Ctx<'_>> for usize {
    fn cell(&self, ctx: &Ctx<'_>, col: usize, out: &mut String) {
        out.clear();
        let Some(s) = ctx.report.get(*self) else {
            return;
        };
        match col {
            0 => out.push_str(&name(ctx.cap, s)),
            1 => {
                let _ = write!(out, "{}", s.acquisitions);
            }
            2 => {
                let _ = write!(
                    out,
                    "{} ({:.1}%)",
                    s.contended,
                    s.contention_ratio() * 100.0
                );
                write_ongoing(out, ctx.ongoing, s.ongoing_waits);
            }
            3 => write_duration(out, s.wait_total_ns),
            4 => write_duration(out, s.wait_max_ns),
            5 => write_duration(out, s.hold_total_ns),
            6 => write_duration(out, s.hold_max_ns),
            _ => {}
        }
    }

    fn compare(&self, ctx: &Ctx<'_>, other: &Self, col: usize) -> Ordering {
        let (Some(a), Some(b)) = (ctx.report.get(*self), ctx.report.get(*other)) else {
            return Ordering::Equal;
        };
        match col {
            0 => name(ctx.cap, a).cmp(&name(ctx.cap, b)),
            1 => a.acquisitions.cmp(&b.acquisitions),
            2 => a
                .contended
                .cmp(&b.contended)
                .then(a.ongoing_waits.cmp(&b.ongoing_waits)),
            3 => a.wait_total_ns.cmp(&b.wait_total_ns),
            4 => a.wait_max_ns.cmp(&b.wait_max_ns),
            5 => a.hold_total_ns.cmp(&b.hold_total_ns),
            6 => a.hold_max_ns.cmp(&b.hold_max_ns),
            _ => Ordering::Equal,
        }
        .then(self.cmp(other))
    }

    fn matches(&self, ctx: &Ctx<'_>, needle: &str) -> bool {
        ctx.report
            .get(*self)
            .is_some_and(|s| crate::fmt::contains_ci(&name(ctx.cap, s), needle))
    }

    fn key(&self, ctx: &Ctx<'_>) -> Option<u64> {
        let s = ctx.report.get(*self)?;
        Some(u64::from(s.key.lock.raw()) << 32 | u64::from(s.key.instance))
    }
}

fn columns(theme: &ProfTheme) -> Vec<ColumnDef> {
    let num = |s: &str| ColumnDef::new(s).fixed(96.0).align(Align::Right).mono(true);
    vec![
        ColumnDef::new(theme.strings.col_lock.as_ref())
            .stretch(1.0)
            .min(140.0),
        num(&theme.strings.col_acquisitions),
        num(&theme.strings.col_contended).fixed(170.0),
        num(&theme.strings.col_wait_total),
        num(&theme.strings.col_wait_max),
        num(&theme.strings.col_hold_total),
        num(&theme.strings.col_hold_max),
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
    let head_h = 26.0;
    let head = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + head_h));
    ui.painter().rect_filled(head, 0.0, theme.strip_bg);
    let busy = st.jobs.busy(Kind::Locks);
    let window = st.window();
    let status = crate::jobs::job_status(
        theme,
        busy,
        st.job_error(Kind::Locks),
        st.locks.report.is_some(),
    );
    ui.scope_builder(
        UiBuilder::new().max_rect(head.shrink2(vec2(6.0, 2.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                let v = &mut st.locks;
                ui.selectable_value(
                    &mut v.window_only,
                    true,
                    theme.strings.scope_window.as_ref(),
                );
                ui.selectable_value(
                    &mut v.window_only,
                    false,
                    theme.strings.scope_history.as_ref(),
                );
                ui.separator();
                ui.selectable_value(&mut v.per_instance, false, theme.strings.by_name.as_ref());
                ui.selectable_value(
                    &mut v.per_instance,
                    true,
                    theme.strings.by_instance.as_ref(),
                );
                ui.separator();
                if let Some((s, color)) = status {
                    ui.label(RichText::new(s).color(color));
                    return;
                }
                let mut s = String::new();
                if let Some(r) = &v.report {
                    let contended = r
                        .iter()
                        .filter(|s| s.contended > 0 || s.ongoing_waits > 0)
                        .count();
                    let _ = write!(
                        s,
                        "{} · {contended} {} · {} ",
                        r.len(),
                        theme.strings.with_contention,
                        theme.strings.took
                    );
                    write_duration(&mut s, u64::try_from(v.took.as_nanos()).unwrap_or(0));
                }
                ui.label(RichText::new(s).color(theme.text_weak));
            });
        },
    );
    let body = Rect::from_min_max(pos2(rect.left(), head.bottom()), rect.max);
    if cap.locks().is_empty() {
        placeholder(ui, body, theme, &theme.strings.no_locks);
        return;
    }
    // Запрос: смена области / группировки — сразу, данные — с троттлингом;
    // пока тянут окно — после отпускания.
    let data_gen = st.data_gen(cap, st.locks.window_only);
    let dragging = ui.ctx().input(|i| i.pointer.any_down()) || st.cam.is_animating();
    let v = &mut st.locks;
    let key = (data_gen, v.window_only.then_some(window), v.per_instance);
    let changed = v.requested.is_none_or(|(_, w, p)| {
        w.is_some() != key.1.is_some() || p != key.2 || (w != key.1 && !st.follow && !dragging)
    });
    let stale = crate::jobs::throttle(
        ui.ctx(),
        cfg.analysis_refresh_ms,
        now,
        v.requested_at,
        v.requested != Some(key) && !busy && !dragging,
    );
    if changed || stale {
        v.requested = Some(key);
        v.requested_at = now;
        let range = key.1.unwrap_or_else(|| cap.time_range());
        st.submit_job(
            ui.ctx(),
            cap,
            Request::Locks {
                range,
                by_name: !key.2,
            },
        );
    }
    let busy = st.jobs.busy(Kind::Locks);
    let failed = st.job_error(Kind::Locks).map(str::to_owned);
    let v = &mut st.locks;
    let Some(report) = v.report.as_deref() else {
        placeholder(
            ui,
            body,
            theme,
            &crate::jobs::pending_text(theme, failed.as_deref(), busy),
        );
        return;
    };
    let selected = v.selected.and_then(|k| report.iter().find(|s| s.key == k));
    let detail_h = if selected.is_some() {
        (body.height() * 0.42).clamp(80.0, 260.0)
    } else {
        0.0
    };
    let table_rect = Rect::from_min_max(body.min, pos2(body.right(), body.bottom() - detail_h));
    if v.cols.is_empty() || v.cols[0].name != theme.strings.col_lock.as_ref() {
        v.cols = columns(theme);
    }
    v.table.set_filter(&st.search_lower);
    let tcfg = TableConfig {
        selection: Selection::Single,
        ..TableConfig::default()
    };
    let ctx = Ctx {
        cap,
        report,
        ongoing: &theme.strings.ongoing_waits,
    };
    let events = ui
        .scope_builder(UiBuilder::new().max_rect(table_rect), |ui| {
            virtual_table_with(
                ui,
                id.with("locks"),
                &v.rows,
                &ctx,
                v.version,
                &v.cols,
                &tcfg,
                &theme.table,
                &mut v.table,
            )
        })
        .inner;
    if let Some(i) = events.clicked.or(events.activated) {
        v.selected = v.rows.get(i).and_then(|&r| report.get(r)).map(|s| s.key);
    }
    let mut jump: Option<Jump> = None;
    if let Some(s) = selected {
        let detail = Rect::from_min_max(pos2(body.left(), table_rect.bottom()), body.max);
        ui.painter().rect_filled(detail, 0.0, theme.strip_bg);
        let names =
            crate::symbols::Names::new(cap, st.symbols.as_deref()).show_internal(st.show_internal);
        ui.scope_builder(UiBuilder::new().max_rect(detail.shrink(6.0)), |ui| {
            let waits = v.details.get(&s.key).cloned().unwrap_or_default();
            jump = detail_ui(ui, id, cap, theme, &names, s, &waits);
        });
    }
    match jump {
        Some(Jump::Range(a, b)) => nav::goto_range(st, cfg, ev, a, b),
        Some(Jump::Stack(subject, hot)) => nav::open_stack(st, ev, subject, hot),
        None => {}
    }
}

/// Объект «Стек / Исходник» для ожидания сводки: у сводки по имени
/// (`instance == 0`) экземпляр ожидания неизвестен — стек по id.
fn wait_subject(key: LockKey, w: &prof_core::LockWaitSpan) -> crate::StackSubject {
    if key.instance == 0 {
        crate::StackSubject::Stack(w.callstack.raw())
    } else {
        crate::StackSubject::LockWait {
            key,
            thread_id: w.thread_id,
            start_ns: w.start_ns,
        }
    }
}

/// Переход из подробностей блокировки.
enum Jump {
    /// Окно на отрезок.
    Range(u64, u64),
    /// «Стек / Исходник»: стек ожидания и (или) горячие стеки ожиданий.
    Stack(Option<crate::StackSubject>, Option<crate::HotStacksQuery>),
}

fn detail_ui(
    ui: &mut Ui,
    id: Id,
    cap: &Capture,
    theme: &ProfTheme,
    names: &crate::symbols::Names<'_>,
    s: &LockSummary,
    waits: &WaitDetails,
) -> Option<Jump> {
    let lane = |t: u32| {
        cap.lane(t)
            .map_or_else(|| format!("#{t}"), |l| l.name().to_owned())
    };
    let mut jump = None;
    ScrollArea::vertical()
        .id_salt(id.with("lock-detail"))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(name(cap, s)).strong().color(theme.text));
                if crate::timeline::has_stacks(cap)
                    && ui.button(format!("{}…", theme.strings.hot_waits)).clicked()
                {
                    let subject = s.worst_wait.map(|w| wait_subject(s.key, &w));
                    jump = Some(Jump::Stack(
                        subject,
                        Some(crate::HotStacksQuery::LockWaits { lock: Some(s.key) }),
                    ));
                }
            });
            if let Some(w) = s.worst_wait {
                let mut t = format!("{}: ", theme.strings.worst_wait);
                // У идущего конца нет (`OPEN`): длительность — из сводки, до
                // последнего события.
                write_duration(&mut t, s.wait_max_ns);
                if w.is_ongoing() {
                    let _ = write!(t, " · {}", theme.strings.ongoing);
                }
                let _ = write!(t, " · {} {}", theme.strings.thread, lane(w.thread_id));
                if let Some(h) = w.holder {
                    let _ = write!(t, " · {} {}", theme.strings.held_by, lane(h));
                }
                if let Some(site) = w.site.and_then(|x| cap.location(x)) {
                    let _ = write!(t, " · {}:{}", site.file, site.line);
                }
                if ui.link(RichText::new(t).color(theme.lock_wait)).clicked() {
                    jump = Some(Jump::Range(w.start_ns, w.start_ns + s.wait_max_ns));
                }
                // Стек места ожидания (фаза 5b): имена функций.
                if w.callstack != prof_core::CallstackId::NONE {
                    let open = ui.button(theme.strings.stack_of_wait.as_ref()).clicked()
                        | crate::symbols::stack_lines_ui(ui, names, theme, w.callstack.raw(), 8)
                            .is_some();
                    if open {
                        jump = Some(Jump::Stack(Some(wait_subject(s.key, &w)), None));
                    }
                }
            }
            if let Some(h) = s.longest_hold {
                let mut t = format!("{}: ", theme.strings.longest_hold);
                write_duration(&mut t, s.hold_max_ns);
                if h.end_ns == prof_core::OPEN {
                    let _ = write!(t, " · {}", theme.strings.ongoing);
                }
                let _ = write!(t, " · {} {}", theme.strings.thread, lane(h.thread_id));
                if ui.link(t).clicked() {
                    jump = Some(Jump::Range(h.start_ns, h.start_ns + s.hold_max_ns));
                }
            }
            if !s.sites.is_empty() {
                ui.label(
                    RichText::new(theme.strings.wait_sites.as_ref())
                        .strong()
                        .color(theme.text),
                );
                let ongoing = |site| waits.ongoing_sites.get(site).copied().unwrap_or(0);
                for (site, n, ns) in s.sites.iter().take(DETAIL_ROWS) {
                    let place = cap.location(*site).map_or_else(
                        || format!("#{}", site.raw()),
                        |l| format!("{}:{}", l.file, l.line),
                    );
                    let mut t = format!("{place} — {n}×");
                    write_ongoing(&mut t, &theme.strings.ongoing_waits, ongoing(site));
                    t.push_str(" · ");
                    write_duration(&mut t, *ns);
                    ui.label(RichText::new(t).color(theme.text_weak));
                }
                let rest = s.sites.get(DETAIL_ROWS..).unwrap_or_default();
                if !rest.is_empty() {
                    let n: u64 = rest.iter().map(|r| r.1).sum();
                    let mut t = format!("{}: {} — {n}×", theme.strings.more_wait_sites, rest.len());
                    let going = rest.iter().map(|r| ongoing(&r.0)).sum();
                    write_ongoing(&mut t, &theme.strings.ongoing_waits, going);
                    t.push_str(" · ");
                    write_duration(&mut t, rest.iter().map(|r| r.2).sum());
                    ui.label(RichText::new(t).color(theme.text_weak));
                }
            }
            let unknown = waits.unknown;
            let has_unknown = unknown != WaitCount::default();
            if !s.blockers.is_empty() || has_unknown {
                ui.label(
                    RichText::new(theme.strings.blockers.as_ref())
                        .strong()
                        .color(theme.text),
                );
                for (t, ns) in s.blockers.iter().take(DETAIL_ROWS) {
                    let mut line = format!("{} — ", lane(*t));
                    write_duration(&mut line, *ns);
                    ui.label(RichText::new(line).color(theme.text_weak));
                }
                let rest = s.blockers.get(DETAIL_ROWS..).unwrap_or_default();
                if !rest.is_empty() {
                    let mut line = format!("{}: {} — ", theme.strings.more_blockers, rest.len());
                    write_duration(&mut line, rest.iter().map(|r| r.1).sum());
                    ui.label(RichText::new(line).color(theme.text_weak));
                }
                if has_unknown {
                    let mut line =
                        format!("{} — {}×", theme.strings.unknown_holder, unknown.finished);
                    write_ongoing(&mut line, &theme.strings.ongoing_waits, unknown.ongoing);
                    line.push_str(" · ");
                    write_duration(&mut line, unknown.ns);
                    ui.label(RichText::new(line).color(theme.text_weak));
                }
            }
        });
    jump
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Держатель известен только у первого ожидания (10 мс); у второго
    /// (30 мс) и у идущего (40 мс к последнему событию) — нет. Известные и
    /// неизвестные вместе дают всё ожидание сводки в любом окне.
    #[test]
    fn unknown_holders_complete_the_blockers() {
        use prof_core::format::{BlockWriter, LockOp};
        const MS: u64 = 1_000_000;
        let lock = LocationId::from_raw(1);
        let obtain = LockOp::Obtain { shared: false };
        let mut cap = Capture::new();
        let mut w = BlockWriter::new();
        w.begin(Vec::new(), 2, 0, 0);
        w.lock(obtain, 0, lock, 1);
        w.lock(LockOp::Release, 11 * MS, lock, 1);
        cap.ingest_block(&w.finish());
        w.begin(Vec::new(), 1, 0, 0);
        w.lock(LockOp::Wait, MS, lock, 1);
        w.lock(obtain, 11 * MS, lock, 1);
        w.lock(LockOp::Release, 12 * MS, lock, 1);
        w.lock(LockOp::Wait, 20 * MS, lock, 2);
        w.lock(obtain, 50 * MS, lock, 2);
        w.lock(LockOp::Release, 51 * MS, lock, 2);
        w.lock(LockOp::Wait, 60 * MS, lock, 2);
        cap.ingest_block(&w.finish());
        w.begin(Vec::new(), 3, 0, 0);
        w.zone_begin(0, LocationId::from_raw(2));
        w.zone_end(100 * MS, false);
        w.annotation(100 * MS, 3_600_000 * MS, None, "план");
        cap.ingest_block(&w.finish());

        let by_name = LockKey { lock, instance: 0 };
        let of = |from: u64, to: u64| {
            let r = lock_job(&cap, TimeRange::new(from * MS, to * MS), true);
            let u = r
                .details
                .get(&by_name)
                .map_or_else(WaitCount::default, |d| d.unknown);
            (u.finished, u.ongoing, u.ns / MS)
        };
        assert_eq!(of(0, 200), (1, 1, 70));
        assert_eq!(of(35, 80), (1, 1, 35), "обрезано окном");
        assert_eq!(of(0, 15), (0, 0, 0), "держатель известен");
        assert_eq!(of(25, 40), (0, 0, 15), "кончилось после окна");
        assert_eq!(of(50, 58), (0, 0, 0), "кончилось в начале окна");
        for (from, to) in [
            (0, 200),
            (35, 80),
            (0, 15),
            (5, 25),
            (50, 58),
            (55, 58),
            (99, 100),
        ] {
            for names in [false, true] {
                let r = lock_job(&cap, TimeRange::new(from * MS, to * MS), names);
                for s in &r.summaries {
                    let known: u64 = s.blockers.iter().map(|b| b.1).sum();
                    let unknown = r.details.get(&s.key).cloned().unwrap_or_default().unknown;
                    let what = format!("{from}..{to}: {s:?}");
                    assert_eq!(known + unknown.ns, s.wait_total_ns, "{what}");
                    // Держатель известен у одного — кончилось в 11 мс.
                    let first = s.key.instance != 2 && (from..to).contains(&11);
                    assert_eq!(unknown.finished + u64::from(first), s.contended, "{what}");
                    assert_eq!(unknown.ongoing, s.ongoing_waits, "{what}");
                }
            }
        }
    }

    /// Ожидания нулевой длины — мгновенное и начатое последним событием —
    /// посчитаны, как в сводке; окно правее последнего события их не видит.
    #[test]
    fn zero_length_waits_are_counted_like_the_summary() {
        use prof_core::format::{BlockWriter, LockOp};
        let (lock, site) = (LocationId::from_raw(1), LocationId::from_raw(3));
        let mut w = BlockWriter::new();
        w.begin(Vec::new(), 1, 0, 0);
        w.lock(LockOp::Wait, 10, lock, 1);
        w.lock(LockOp::Obtain { shared: false }, 10, lock, 1);
        w.lock(LockOp::Release, 20, lock, 1);
        w.lock(LockOp::Wait, 100, lock, 1);
        w.lock(LockOp::Mark { site }, 100, lock, 1);
        let mut cap = Capture::new();
        cap.ingest_block(&w.finish());
        assert_eq!(cap.last_event_ns(), 100);
        let of = |from, to| {
            let r = lock_job(&cap, TimeRange::new(from, to), true);
            let s = r.summaries.first();
            let d = r.details.values().next().cloned().unwrap_or_default();
            if let Some(s) = s {
                assert_eq!(
                    (d.unknown.finished, d.unknown.ongoing, d.unknown.ns),
                    (s.contended, s.ongoing_waits, s.wait_total_ns),
                    "{from}..{to}"
                );
            }
            (
                d.unknown.finished,
                d.unknown.ongoing,
                d.ongoing_sites.get(&site).copied(),
            )
        };
        assert_eq!(of(0, 200), (1, 1, Some(1)));
        assert_eq!(of(5, 15), (1, 0, None), "мгновенное");
        assert_eq!(
            of(50, 100),
            (0, 1, Some(1)),
            "последнее событие — край окна"
        );
        assert_eq!(of(101, 200), (0, 0, None), "окно правее");
    }
}
