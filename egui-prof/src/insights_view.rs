//! Вид «Выводы» (insights, SPEC §6): таблица выводов правил
//! `prof_core::insights` на `egui-vtable` — уровень (бейдж), правило,
//! заголовок; под ней подробности выбранного вывода и ссылки-переходы
//! (окно, кадр, колсайт, зона, поток). Расчёт — в фоне на снимке истории
//! ([`crate::jobs`]); для живой записи — заново при новых данных, не чаще
//! `ProfConfig::analysis_refresh_ms`.

use std::cmp::Ordering;
use std::fmt::Write as _;
use std::time::Duration;

use egui::{Id, Rect, RichText, ScrollArea, Ui, UiBuilder};
use egui_vtable::{
    Align, CellKind, ColumnDef, Selection, TableConfig, TableRowCtx, TableState, virtual_table_with,
};
use prof_core::Capture;
use prof_core::insights::{Evidence, Insight, InsightKey, Report, Severity};

use crate::config::ProfConfig;
use crate::events::ProfEvents;
use crate::jobs::{Kind, Request};
use crate::nav;
use crate::state::ProfState;
use crate::theme::ProfTheme;

/// Состояние вида.
#[derive(Debug, Default)]
pub(crate) struct InsightsView {
    report: Option<Report>,
    /// Поколение истории, по которому посчитан `report`.
    generation: u64,
    took: Duration,
    /// Когда пришёл результат (время UI).
    at: f64,
    /// Когда отправлена последняя задача (время UI).
    requested_at: f64,
    pub(crate) requested_generation: Option<u64>,
    version: u64,
    rows: Vec<usize>,
    table: TableState,
    cols: Vec<ColumnDef>,
    /// Выбранный вывод — по устойчивому ключу `Insight::key` (правило +
    /// предмет, без чисел): после пересчёта порядок и числа меняются.
    selected: Option<InsightKey>,
    /// Пересчитывать при новых данных.
    pub manual: bool,
}

/// Ключ строки таблицы — хэш ключа вывода: таблица переносит подсветку
/// выделения по нему при пересчёте.
fn row_key(k: &InsightKey) -> u64 {
    crate::theme::fnv1a(k.kind.id().as_bytes())
        ^ crate::theme::fnv1a(k.subject.as_bytes()).rotate_left(29)
}

impl InsightsView {
    /// Забыть результат, запрос и выделение (другой захват, новые
    /// бюджеты); режим «авто» остаётся.
    pub fn reset(&mut self) {
        self.report = None;
        self.generation = 0;
        self.took = Duration::ZERO;
        self.requested_generation = None;
        self.rows.clear();
        self.version += 1;
        self.table.clear_selection();
        self.selected = None;
    }

    /// Ключ выбранного вывода.
    pub fn selected(&self) -> Option<&InsightKey> {
        self.selected.as_ref()
    }

    pub fn accept(&mut self, report: Report, generation: u64, took: Duration, now: f64) {
        self.rows = (0..report.insights.len()).collect();
        self.report = Some(report);
        self.generation = generation;
        self.took = took;
        self.at = now;
        self.version += 1;
    }

    pub fn report(&self) -> Option<&Report> {
        self.report.as_ref()
    }
}

struct Ctx<'a> {
    report: &'a Report,
    theme: &'a ProfTheme,
}

fn severity_label(s: Severity) -> &'static str {
    match s {
        Severity::Info => "INFO",
        Severity::Warn => "WARN",
        Severity::Error => "ERROR",
    }
}

impl TableRowCtx<Ctx<'_>> for usize {
    fn cell(&self, ctx: &Ctx<'_>, col: usize, out: &mut String) {
        out.clear();
        let Some(i) = ctx.report.insights.get(*self) else {
            return;
        };
        match col {
            0 => out.push_str(severity_label(i.severity)),
            1 => out.push_str(i.rule()),
            2 => out.push_str(&i.title),
            _ => {}
        }
    }

    fn cell_kind(&self, ctx: &Ctx<'_>, col: usize) -> CellKind {
        let Some(i) = ctx.report.insights.get(*self) else {
            return CellKind::Text;
        };
        if col == 0 {
            CellKind::Badge {
                fg: ctx.theme.msg_badge_ink,
                bg: severity_color(ctx.theme, i.severity),
                corner_radius: Some(3.0),
            }
        } else {
            CellKind::Text
        }
    }

    fn compare(&self, ctx: &Ctx<'_>, other: &Self, col: usize) -> Ordering {
        let (Some(a), Some(b)) = (
            ctx.report.insights.get(*self),
            ctx.report.insights.get(*other),
        ) else {
            return Ordering::Equal;
        };
        match col {
            0 => b.severity.cmp(&a.severity),
            1 => a.rule().cmp(b.rule()),
            2 => a.title.cmp(&b.title),
            _ => Ordering::Equal,
        }
        .then(self.cmp(other))
    }

    fn matches(&self, ctx: &Ctx<'_>, needle: &str) -> bool {
        ctx.report.insights.get(*self).is_some_and(|i| {
            crate::fmt::contains_ci(&i.title, needle) || crate::fmt::contains_ci(i.rule(), needle)
        })
    }

    fn key(&self, ctx: &Ctx<'_>) -> Option<u64> {
        ctx.report.insights.get(*self).map(|i| row_key(&i.key()))
    }

    fn hover_text(&self, ctx: &Ctx<'_>, col: usize) -> Option<String> {
        (col == 2)
            .then(|| ctx.report.insights.get(*self).map(|i| i.detail.clone()))
            .flatten()
            .filter(|d| !d.is_empty())
    }
}

pub(crate) fn severity_color(theme: &ProfTheme, s: Severity) -> egui::Color32 {
    match s {
        Severity::Info => theme.msg_info,
        Severity::Warn => theme.msg_warn,
        Severity::Error => theme.msg_error,
    }
}

fn columns(theme: &ProfTheme) -> Vec<ColumnDef> {
    vec![
        ColumnDef::new(theme.strings.col_severity.as_ref())
            .fixed(70.0)
            .align(Align::Center),
        ColumnDef::new(theme.strings.col_rule.as_ref())
            .fixed(170.0)
            .mono(true),
        ColumnDef::new(theme.strings.col_title.as_ref())
            .stretch(1.0)
            .min(160.0),
    ]
}

/// Нужен ли новый расчёт (по новым данным — с троттлингом и будильником).
fn due(
    ctx: &egui::Context,
    v: &InsightsView,
    cap: &Capture,
    cfg: &ProfConfig,
    now: f64,
    busy: bool,
) -> bool {
    if busy {
        return false;
    }
    let Some(requested) = v.requested_generation else {
        return true;
    };
    let pending = !v.manual && requested != cap.generation();
    crate::jobs::throttle(ctx, cfg.analysis_refresh_ms, now, v.requested_at, pending)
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
    let busy = st.jobs.busy(Kind::Insights);
    let mut recompute = due(ui.ctx(), &st.insights, cap, cfg, now, busy);
    let failed = st.job_error(Kind::Insights).map(str::to_owned);
    let status =
        crate::jobs::job_status(theme, busy, failed.as_deref(), st.insights.report.is_some());

    // Шапка.
    let head_h = 24.0;
    let head = Rect::from_min_max(rect.min, egui::pos2(rect.right(), rect.top() + head_h));
    ui.painter().rect_filled(head, 0.0, theme.strip_bg);
    ui.scope_builder(
        UiBuilder::new().max_rect(head.shrink2(egui::vec2(6.0, 2.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                if ui.button(theme.strings.recompute.as_ref()).clicked() {
                    recompute = true;
                }
                let mut auto = !st.insights.manual;
                if ui
                    .checkbox(&mut auto, theme.strings.auto.as_ref())
                    .changed()
                {
                    st.insights.manual = !auto;
                }
                ui.separator();
                if let Some((s, color)) = status {
                    ui.label(RichText::new(s).color(color));
                    return;
                }
                let mut s = String::new();
                if let Some(r) = &st.insights.report {
                    let _ = write!(
                        s,
                        "{} · {} {} · {} {} {:.0} {}",
                        r.insights.len(),
                        r.count(Severity::Error),
                        severity_label(Severity::Error).to_lowercase(),
                        theme.strings.took,
                        crate::fmt::duration(
                            u64::try_from(st.insights.took.as_nanos()).unwrap_or(u64::MAX)
                        ),
                        (now - st.insights.at).max(0.0),
                        theme.strings.seconds_ago
                    );
                    if r.incomplete {
                        let _ = write!(s, " · {}", theme.strings.incomplete);
                    }
                }
                ui.label(RichText::new(s).color(theme.text_weak));
            });
        },
    );
    if recompute && !cap.is_empty() {
        st.insights.requested_at = now;
        st.insights.requested_generation = Some(cap.generation());
        let budgets = Box::new(st.budgets.clone());
        st.submit_job(ui.ctx(), cap, Request::Insights(budgets));
    }

    let body = Rect::from_min_max(egui::pos2(rect.left(), head.bottom()), rect.max);
    let busy = st.jobs.busy(Kind::Insights);
    let failed = st.job_error(Kind::Insights).map(str::to_owned);
    let v = &mut st.insights;
    let Some(report) = v.report.as_ref() else {
        let text = if busy || failed.is_some() {
            crate::jobs::pending_text(theme, failed.as_deref(), busy)
        } else {
            theme.strings.empty_view.to_string()
        };
        placeholder(ui, body, theme, &text);
        return;
    };
    if report.insights.is_empty() {
        placeholder(ui, body, theme, &theme.strings.no_insights);
        return;
    }
    // Таблица сверху, подробности снизу.
    let selected = v
        .selected
        .as_ref()
        .and_then(|k| report.insights.iter().position(|i| i.key() == *k));
    let detail_h = if selected.is_some() {
        (body.height() * 0.4).clamp(60.0, 240.0)
    } else {
        0.0
    };
    let table_rect =
        Rect::from_min_max(body.min, egui::pos2(body.right(), body.bottom() - detail_h));
    if v.cols.is_empty() || v.cols[2].name != theme.strings.col_title.as_ref() {
        v.cols = columns(theme);
    }
    v.table.set_filter(&st.search_lower);
    let tcfg = TableConfig {
        selection: Selection::Single,
        ..TableConfig::default()
    };
    let ctx = Ctx { report, theme };
    let events = ui
        .scope_builder(UiBuilder::new().max_rect(table_rect), |ui| {
            virtual_table_with(
                ui,
                id.with("insights"),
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
        v.selected = v
            .rows
            .get(i)
            .and_then(|&r| report.insights.get(r))
            .map(Insight::key);
    }
    let mut jump: Option<Evidence> = None;
    let selected = v
        .selected
        .as_ref()
        .and_then(|k| report.insights.iter().find(|i| i.key() == *k));
    let mut open_stack: Option<u32> = None;
    if let Some(insight) = selected {
        let detail = Rect::from_min_max(egui::pos2(body.left(), table_rect.bottom()), body.max);
        ui.painter().rect_filled(detail, 0.0, theme.strip_bg);
        let names =
            crate::symbols::Names::new(cap, st.symbols.as_deref()).show_internal(st.show_internal);
        ui.scope_builder(UiBuilder::new().max_rect(detail.shrink(6.0)), |ui| {
            (jump, open_stack) = detail_ui(ui, id, theme, &names, insight);
        });
    }
    if let Some(e) = jump {
        nav::goto_evidence(cap, st, cfg, ev, &e);
    }
    if let Some(stack) = open_stack {
        nav::open_stack(st, ev, Some(crate::StackSubject::Stack(stack)), None);
    }
}

/// Подробности вывода: ссылки на доказательства; у стека
/// (`Evidence::Callstack`) — ещё и «Стек / Исходник».
fn detail_ui(
    ui: &mut Ui,
    id: Id,
    theme: &ProfTheme,
    names: &crate::symbols::Names<'_>,
    i: &Insight,
) -> (Option<Evidence>, Option<u32>) {
    let mut jump = None;
    let mut open_stack = None;
    ScrollArea::vertical()
        .id_salt(id.with("insight-detail"))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.label(
                RichText::new(&i.title)
                    .strong()
                    .color(severity_color(theme, i.severity)),
            );
            if !i.detail.is_empty() {
                ui.label(RichText::new(&i.detail).color(theme.text));
            }
            if let Some(t) = i.threshold {
                ui.label(RichText::new(format!("{:.3} / {t:.3}", i.metric)).color(theme.text_weak));
            }
            ui.horizontal_wrapped(|ui| {
                for e in &i.evidence {
                    if ui.link(evidence_label(theme, names, e)).clicked() {
                        jump = Some(e.clone());
                    }
                    if let Evidence::Callstack { id, .. } = e
                        && ui.small_button(theme.strings.open_stack.as_ref()).clicked()
                    {
                        open_stack = Some(*id);
                    }
                }
            });
        });
    (jump, open_stack)
}

/// Кадров стека в подписи доказательства.
const EVIDENCE_FRAMES: usize = 3;

fn evidence_label(theme: &ProfTheme, names: &crate::symbols::Names<'_>, e: &Evidence) -> String {
    match e {
        Evidence::Range { start_ns, end_ns } => format!(
            "{} {}",
            theme.strings.window,
            crate::fmt::duration(end_ns.saturating_sub(*start_ns))
        ),
        Evidence::Callsite { name, .. } => name.clone(),
        Evidence::Thread { name, .. } => format!("{} {name}", theme.strings.thread),
        Evidence::Frame {
            number,
            start_ns,
            end_ns,
            ..
        } => format!(
            "{} #{number} ({})",
            theme.strings.frame,
            crate::fmt::duration(end_ns.saturating_sub(*start_ns))
        ),
        Evidence::Zone { thread_id, .. } => format!("{} #{thread_id}", theme.strings.zone),
        // Стек выделения (prof-alloc): имена функций (символы — из кэша или
        // очереди), без символов — `модуль+0xсмещение`; стека нет в
        // захвате — текст правила.
        Evidence::Callstack { id, text } => {
            if names.frames(*id).is_empty() {
                // Текст prof-core разделяет кадры «←», которого нет во
                // встроенных шрифтах egui 0.37; «‹» — как в `chain_text`.
                text.replace('←', "‹")
            } else {
                names.chain_text(*id, EVIDENCE_FRAMES)
            }
        }
    }
}

pub(crate) fn placeholder(ui: &Ui, rect: Rect, theme: &ProfTheme, text: &str) {
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        theme.font_ui.clone(),
        theme.text_weak,
    );
}
