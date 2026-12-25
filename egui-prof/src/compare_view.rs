//! Вид «Сравнение» (SPEC §5.8, §8.2): история против базы — строка
//! кадров (среднее, p95, фризы) и таблица колсайтов на `egui-vtable`
//! (база, сейчас, Δ, Δ %, Δ вызовов, вывод бейджем). База — загруженный
//! захват ([`ProfState::replace_baseline`], запрос
//! [`ProfEvents::baseline_requested`]) или **текущая история** одной
//! кнопкой: снимок почти бесплатен, так что «до / после» сравнивается
//! прямо в живой сессии. Расчёт — в фоне ([`crate::jobs`]).

use std::cmp::Ordering;
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Duration;

use egui::{Color32, Id, Rect, RichText, Ui, UiBuilder, pos2, vec2};
use egui_vtable::{
    Align, CellKind, ColumnDef, Selection, TableConfig, TableRowCtx, TableState, virtual_table_with,
};
use prof_core::Capture;
use prof_core::analysis::{CaptureDiff, CompareMetric, DiffRow, Verdict};

use crate::config::ProfConfig;
use crate::events::ProfEvents;
use crate::fmt::{write_duration, write_duration_f};
use crate::insights_view::placeholder;
use crate::jobs::{Kind, Request};
use crate::nav;
use crate::state::ProfState;
use crate::theme::ProfTheme;

/// Состояние вида.
#[derive(Debug, Default)]
pub(crate) struct CompareView {
    diff: Option<CaptureDiff>,
    took: Duration,
    /// `(поколение истории, версия базы)` последнего запроса.
    requested: Option<(u64, u64)>,
    requested_at: f64,
    rows: Vec<usize>,
    version: u64,
    table: TableState,
    cols: Vec<ColumnDef>,
}

impl CompareView {
    pub fn accept(&mut self, diff: CaptureDiff, took: Duration) {
        self.rows = (0..diff.rows.len()).collect();
        self.diff = Some(diff);
        self.took = took;
        self.version += 1;
    }

    /// Забыть результат, запрос и выделение (другая база, другой захват).
    pub fn reset(&mut self) {
        self.diff = None;
        self.requested = None;
        self.rows.clear();
        self.version += 1;
        self.table.clear_selection();
    }

    pub fn diff(&self) -> Option<&CaptureDiff> {
        self.diff.as_ref()
    }
}

struct Ctx<'a> {
    diff: &'a CaptureDiff,
    theme: &'a ProfTheme,
}

fn verdict_text(theme: &ProfTheme, v: Verdict) -> &str {
    match v {
        Verdict::Regression => &theme.strings.verdict_regression,
        Verdict::Improvement => &theme.strings.verdict_improvement,
        Verdict::Unchanged => &theme.strings.verdict_unchanged,
        Verdict::Added => &theme.strings.verdict_added,
        Verdict::Removed => &theme.strings.verdict_removed,
    }
}

fn verdict_color(theme: &ProfTheme, v: Verdict) -> Color32 {
    match v {
        Verdict::Regression | Verdict::Added => theme.frame_over_budget,
        Verdict::Improvement | Verdict::Removed => theme.frame_normal,
        Verdict::Unchanged => theme.text_weak,
    }
}

fn row<'a>(ctx: &'a Ctx<'_>, i: usize) -> Option<&'a DiffRow> {
    ctx.diff.rows.get(i)
}

impl TableRowCtx<Ctx<'_>> for usize {
    fn cell(&self, ctx: &Ctx<'_>, col: usize, out: &mut String) {
        out.clear();
        let Some(r) = row(ctx, *self) else { return };
        match col {
            0 => out.push_str(&r.key.name),
            1 => {
                if r.base.is_some() {
                    write_duration_f(out, r.base_value);
                }
            }
            2 => {
                if r.new.is_some() {
                    write_duration_f(out, r.new_value);
                }
            }
            3 => {
                if r.delta >= 0.0 {
                    out.push('+');
                } else {
                    out.push('-');
                }
                write_duration_f(out, r.delta.abs());
            }
            4 => {
                if r.rel.is_finite() {
                    let _ = write!(out, "{:+.1}%", r.rel * 100.0);
                }
            }
            5 => {
                let _ = write!(out, "{:+}", r.delta_count);
            }
            6 => out.push_str(verdict_text(ctx.theme, r.verdict)),
            _ => {}
        }
    }

    fn cell_kind(&self, ctx: &Ctx<'_>, col: usize) -> CellKind {
        match row(ctx, *self) {
            Some(r) if col == 6 => CellKind::Badge {
                fg: ctx.theme.msg_badge_ink,
                bg: verdict_color(ctx.theme, r.verdict),
                corner_radius: Some(3.0),
            },
            _ => CellKind::Text,
        }
    }

    fn cell_style(&self, ctx: &Ctx<'_>, col: usize) -> Option<egui_vtable::CellStyle> {
        let r = row(ctx, *self)?;
        (matches!(col, 3 | 4) && r.significant).then(|| egui_vtable::CellStyle {
            fg: Some(verdict_color(ctx.theme, r.verdict)),
            ..Default::default()
        })
    }

    fn compare(&self, ctx: &Ctx<'_>, other: &Self, col: usize) -> Ordering {
        let (Some(a), Some(b)) = (row(ctx, *self), row(ctx, *other)) else {
            return Ordering::Equal;
        };
        let f = |x: f64, y: f64| x.partial_cmp(&y).unwrap_or(Ordering::Equal);
        match col {
            0 => a.key.name.cmp(&b.key.name),
            1 => f(a.base_value, b.base_value),
            2 => f(a.new_value, b.new_value),
            3 => f(a.delta, b.delta),
            4 => f(a.rel, b.rel),
            5 => a.delta_count.cmp(&b.delta_count),
            6 => a.verdict.cmp(&b.verdict),
            _ => Ordering::Equal,
        }
        .then(self.cmp(other))
    }

    fn matches(&self, ctx: &Ctx<'_>, needle: &str) -> bool {
        row(ctx, *self).is_some_and(|r| crate::fmt::contains_ci(&r.key.name, needle))
    }

    fn key(&self, ctx: &Ctx<'_>) -> Option<u64> {
        let r = row(ctx, *self)?;
        Some(
            crate::theme::fnv1a(r.key.name.as_bytes())
                ^ crate::theme::fnv1a(r.key.function.as_bytes()).rotate_left(17),
        )
    }

    fn hover_text(&self, ctx: &Ctx<'_>, col: usize) -> Option<String> {
        let r = row(ctx, *self)?;
        (col == 0).then(|| {
            let mut s = format!("{}\n{}", r.key.function, r.key.file);
            let side = |s: &mut String, label: &str, v: Option<&prof_core::analysis::SideStats>| {
                if let Some(v) = v {
                    let _ = write!(s, "\n{label}: {} ×, mean ", v.count);
                    write_duration_f(s, v.mean_ns);
                    s.push_str(", p95 ");
                    write_duration(s, v.p95_ns);
                }
            };
            side(&mut s, "base", r.base.as_ref());
            side(&mut s, "new", r.new.as_ref());
            let _ = write!(s, "\nz = {:.1}", r.z);
            s
        })
    }
}

fn columns(theme: &ProfTheme, metric: CompareMetric) -> Vec<ColumnDef> {
    let num = |s: &str| ColumnDef::new(s).fixed(88.0).align(Align::Right).mono(true);
    let metric_name = match metric {
        CompareMetric::MeanPerCall => theme.strings.metric_per_call.as_ref(),
        CompareMetric::TimePerFrame => theme.strings.metric_per_frame.as_ref(),
    };
    vec![
        ColumnDef::new(format!("{} ({metric_name})", theme.strings.col_name))
            .stretch(1.0)
            .min(140.0),
        num(&theme.strings.col_base),
        num(&theme.strings.col_new),
        num("Δ"),
        num("Δ %").fixed(70.0),
        num(&theme.strings.col_calls_delta),
        ColumnDef::new(theme.strings.col_verdict.as_ref())
            .fixed(80.0)
            .align(Align::Center),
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
    let busy = st.jobs.busy(Kind::Compare);
    let status = crate::jobs::job_status(
        theme,
        busy,
        st.job_error(Kind::Compare),
        st.compare.diff.is_some(),
    );
    let mut take_current = false;
    let mut recompute = false;
    ui.scope_builder(
        UiBuilder::new().max_rect(head.shrink2(vec2(6.0, 2.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                if ui.button(theme.strings.baseline_current.as_ref()).clicked() {
                    take_current = true;
                }
                if ui.button(theme.strings.baseline_load.as_ref()).clicked() {
                    ev.baseline_requested = true;
                }
                if st.baseline.is_some() {
                    if ui.button(theme.strings.recompute.as_ref()).clicked() {
                        recompute = true;
                    }
                    if ui.button(theme.strings.baseline_clear.as_ref()).clicked() {
                        st.set_baseline_retiring(ui.ctx(), None);
                    }
                }
                ui.separator();
                let mut s = String::new();
                if let Some((_, name)) = &st.baseline {
                    let _ = write!(s, "{}: {name}", theme.strings.col_base);
                }
                // Идёт расчёт или он упал — вместо сводки подпись ниже.
                if status.is_none()
                    && let Some(d) = &st.compare.diff
                {
                    let regress = d.regressions().count();
                    let improve = d.improvements().count();
                    let _ = write!(
                        s,
                        " · {regress} {} · {improve} {} · {} ",
                        theme.strings.verdict_regression,
                        theme.strings.verdict_improvement,
                        theme.strings.took
                    );
                    write_duration(
                        &mut s,
                        u64::try_from(st.compare.took.as_nanos()).unwrap_or(0),
                    );
                }
                ui.label(RichText::new(s).color(theme.text_weak));
                if let Some((s, color)) = status {
                    ui.label(RichText::new(s).color(color));
                }
            });
        },
    );
    if take_current && !cap.is_empty() {
        let label = format!(
            "{} ({})",
            theme.strings.baseline_snapshot,
            // Записанное время: аннотация из будущего его не удлиняет.
            crate::fmt::duration(cap.last_event_ns().saturating_sub(cap.start_ns()))
        );
        st.set_baseline_retiring(ui.ctx(), Some((Arc::new(cap.clone()), label)));
    }
    let body = Rect::from_min_max(pos2(rect.left(), head.bottom()), rect.max);
    let Some(base_version) = st.baseline.as_ref().map(|_| st.baseline_version) else {
        placeholder(ui, body, theme, &theme.strings.baseline_prompt);
        return;
    };
    let key = (cap.generation(), base_version);
    let cv = &mut st.compare;
    let first = cv.requested.is_none_or(|(_, b)| b != base_version);
    let stale = crate::jobs::throttle(
        ui.ctx(),
        cfg.analysis_refresh_ms,
        now,
        cv.requested_at,
        cv.requested != Some(key) && !busy,
    );
    if recompute || first || stale {
        cv.requested = Some(key);
        cv.requested_at = now;
        if let Some((base, _)) = &st.baseline {
            let base = Arc::clone(base);
            st.submit_job(ui.ctx(), cap, Request::Compare(base, Box::default()));
        }
    }
    let busy = st.jobs.busy(Kind::Compare);
    let failed = st.job_error(Kind::Compare).map(str::to_owned);
    let cv = &mut st.compare;
    let Some(diff) = cv.diff.as_ref() else {
        placeholder(
            ui,
            body,
            theme,
            &crate::jobs::pending_text(theme, failed.as_deref(), busy),
        );
        return;
    };
    // Кадры.
    let line_h = 20.0;
    let frames = Rect::from_min_max(body.min, pos2(body.right(), body.top() + line_h));
    if let Some(f) = &diff.frames {
        // Стрелки «было → стало» — из egui-icons: во встроенных шрифтах egui
        // 0.37 «→» нет.
        let to = format!(" {} ", egui_icons::icons::ICON_ARROW_FORWARD.codepoint);
        let mut s = format!(
            "{} {}: ",
            theme.strings.frame_set,
            theme.strings.quoted(&f.name)
        );
        write_duration_f(&mut s, f.base.mean_ns);
        s.push_str(&to);
        write_duration_f(&mut s, f.new.mean_ns);
        s.push_str(" · p95 ");
        write_duration(&mut s, f.base.p95_ns);
        s.push_str(&to);
        write_duration(&mut s, f.new.p95_ns);
        let _ = write!(
            s,
            " · {} {}{to}{}",
            theme.strings.hitches, f.base_hitches, f.new_hitches
        );
        let color = if f.delta_mean_ns() > 0.0 {
            theme.frame_over_budget
        } else {
            theme.frame_normal
        };
        ui.painter().text(
            frames.left_center() + vec2(6.0, 0.0),
            egui::Align2::LEFT_CENTER,
            s,
            theme.font_small.clone(),
            color,
        );
    }
    let table_rect = Rect::from_min_max(
        pos2(
            body.left(),
            if diff.frames.is_some() {
                frames.bottom()
            } else {
                body.top()
            },
        ),
        body.max,
    );
    if cv.cols.len() != 7 || cv.cols[1].name != theme.strings.col_base.as_ref() {
        cv.cols = columns(theme, diff.metric);
    }
    cv.table.set_filter(&st.search_lower);
    let tcfg = TableConfig {
        selection: Selection::Single,
        ..TableConfig::default()
    };
    let ctx = Ctx { diff, theme };
    let events = ui
        .scope_builder(UiBuilder::new().max_rect(table_rect), |ui| {
            virtual_table_with(
                ui,
                id.with("compare"),
                &cv.rows,
                &ctx,
                cv.version,
                &cv.cols,
                &tcfg,
                &theme.table,
                &mut cv.table,
            )
        })
        .inner;
    let pick = events
        .clicked
        .or(events.activated)
        .and_then(|i| cv.rows.get(i))
        .and_then(|&r| diff.rows.get(r))
        .and_then(|r| r.new.as_ref())
        .and_then(|s| s.locations.first().copied());
    if let Some(location) = pick {
        nav::select_location(st, ev, location);
    }
}
