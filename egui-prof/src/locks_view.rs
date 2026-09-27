//! Вид «Блокировки» (SPEC §5.5, §8.2): сводка `prof_core::sync` на
//! `egui-vtable` — захваты, доля конкуренции, ожидание и удержание (сумма,
//! максимум); подробности выбранной — худшее ожидание (кто ждал, кто
//! держал, где), самое долгое удержание, места захвата, блокировщики, со
//! ссылками на таймлайн. Расчёт — в фоне на снимке ([`crate::jobs`]).

use std::cmp::Ordering;
use std::fmt::Write as _;
use std::time::Duration;

use egui::{Id, Rect, RichText, ScrollArea, Ui, UiBuilder, pos2, vec2};
use egui_vtable::{
    Align, ColumnDef, Selection, TableConfig, TableRowCtx, TableState, virtual_table_with,
};
use prof_core::analysis::LockSummary;
use prof_core::{Capture, LockKey, TimeRange};

use crate::config::ProfConfig;
use crate::events::ProfEvents;
use crate::fmt::write_duration;
use crate::insights_view::placeholder;
use crate::jobs::{Kind, Request};
use crate::nav;
use crate::state::ProfState;
use crate::theme::ProfTheme;

/// Состояние вида.
#[derive(Debug, Default)]
pub(crate) struct LocksView {
    report: Option<Vec<LockSummary>>,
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
    pub fn accept(&mut self, report: Vec<LockSummary>, took: Duration) {
        self.rows = (0..report.len()).collect();
        self.report = Some(report);
        self.took = took;
        self.version += 1;
    }

    /// Забыть результат, запрос и выделение (другой захват); область и
    /// группировка остаются.
    pub fn reset(&mut self) {
        self.report = None;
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
            2 => a.contended.cmp(&b.contended),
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
        num(&theme.strings.col_contended).fixed(110.0),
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
                    let contended = r.iter().filter(|s| s.contended > 0).count();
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
    let ctx = Ctx { cap, report };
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
            jump = detail_ui(ui, id, cap, theme, &names, s);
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
                write_duration(&mut t, w.duration());
                let _ = write!(t, " · {} {}", theme.strings.thread, lane(w.thread_id));
                if let Some(h) = w.holder {
                    let _ = write!(t, " · {} {}", theme.strings.held_by, lane(h));
                }
                if let Some(site) = w.site.and_then(|x| cap.location(x)) {
                    let _ = write!(t, " · {}:{}", site.file, site.line);
                }
                if ui.link(RichText::new(t).color(theme.lock_wait)).clicked() {
                    jump = Some(Jump::Range(w.start_ns, w.end_ns));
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
                for (site, n, ns) in s.sites.iter().take(8) {
                    let place = cap.location(*site).map_or_else(
                        || format!("#{}", site.raw()),
                        |l| format!("{}:{}", l.file, l.line),
                    );
                    let mut t = format!("{place} — {n}× · ");
                    write_duration(&mut t, *ns);
                    ui.label(RichText::new(t).color(theme.text_weak));
                }
            }
            if !s.blockers.is_empty() {
                ui.label(
                    RichText::new(theme.strings.blockers.as_ref())
                        .strong()
                        .color(theme.text),
                );
                for (t, ns) in s.blockers.iter().take(8) {
                    let mut line = format!("{} — ", lane(*t));
                    write_duration(&mut line, *ns);
                    ui.label(RichText::new(line).color(theme.text_weak));
                }
            }
        });
    jump
}
