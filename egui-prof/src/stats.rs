//! Таблица статистики колсайтов на `egui-vtable`: окно, выделенный
//! диапазон (расчёт в фоне, [`crate::range_jobs`]) или вся история, все
//! потоки или один, фильтр — маской поиска. Строки пересчитываются только
//! при смене ключа `(поколение, область, диапазон, поток)` и не чаще
//! `ProfConfig::stats_throttle_ms`, смена поиска — только фильтр готовых
//! строк; ячейки пишутся в буфер таблицы без аллокаций. Выделение
//! синхронно с таймлайном в обе стороны.

use std::cmp::Ordering;

use egui::{Id, Rect, RichText, Ui, UiBuilder};
use egui_vtable::{
    Align, ColumnDef, RowStyle, Selection, TableConfig, TableRowCtx, TableState, virtual_table_with,
};
use prof_core::{Capture, ScopeStats, TimeRange};

use crate::config::ProfConfig;
use crate::events::{ProfEvents, ViewScope};
use crate::fmt::write_duration;
use crate::range_jobs::{Output, Slot, Task};
use crate::recording;
use crate::state::ProfState;
use crate::theme::ProfTheme;
use crate::timeline::{label_text, source_link, write_count};

#[derive(Clone, Debug)]
pub(crate) struct StatRow {
    pub stats: ScopeStats,
    pub pct: f32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Key {
    generation: u64,
    range: Option<TimeRange>,
    thread: Option<u32>,
    scope: ViewScope,
}

#[derive(Debug, Default)]
pub(crate) struct StatsView {
    pub rows: Vec<StatRow>,
    raw: Vec<ScopeStats>,
    key: Option<Key>,
    result_key: Option<Key>,
    /// Маска поиска, по которой отфильтрованы строки.
    mask: Option<u64>,
    /// Задача статистики выделения в фоне (id).
    pending: Option<u64>,
    error: Option<String>,
    pending_context: Option<(u64, Option<TimeRange>)>,
    result_context: Option<(u64, Option<TimeRange>)>,
    last: f64,
    version: u64,
    metadata_revision: Option<(u64, u64)>,
    pub table: TableState,
    cols: Vec<ColumnDef>,
    pub scope: ViewScope,
    pub thread: Option<u32>,
    synced: Option<Option<prof_core::LocationId>>,
}

impl StatsView {
    pub(crate) fn result_thread(&self) -> Option<Option<u32>> {
        self.result_key.map(|key| key.thread)
    }

    pub(crate) fn status(&self) -> crate::range_jobs::AnalysisStatus<'_> {
        (
            self.pending.is_some(),
            self.error.as_deref(),
            self.result_context,
        )
    }

    pub(crate) fn stale(&self, st: &ProfState, cap: &Capture) -> bool {
        self.result_key.is_some_and(|key| {
            key != Key {
                generation: st.scope_gen(cap, self.scope),
                range: st.scope_range(self.scope),
                thread: self.thread,
                scope: self.scope,
            }
        }) || (self.result_key.is_some() && (self.pending.is_some() || self.error.is_some()))
    }

    pub fn invalidate(&mut self) {
        self.key = None;
        self.result_key = None;
        self.mask = None;
        self.pending = None;
        self.error = None;
        self.pending_context = None;
        self.result_context = None;
        self.last = f64::NEG_INFINITY;
        self.synced = None;
        self.metadata_revision = None;
    }
}

struct Ctx<'a> {
    cap: &'a Capture,
    theme: &'a ProfTheme,
}

impl TableRowCtx<Ctx<'_>> for StatRow {
    fn cell(&self, ctx: &Ctx<'_>, col: usize, out: &mut String) {
        out.clear();
        let s = &self.stats;
        match col {
            0 => {
                out.push_str(
                    ctx.cap
                        .location(s.location)
                        .map_or("?", |l| label_text(&l.name, &l.function)),
                );
                // Колсайт пишется не целиком — пометка у имени.
                let state = ctx.cap.callsite_state(s.location);
                if state != prof_core::CallsiteState::On {
                    out.push_str(" · ");
                    recording::write_state(out, ctx.theme, state);
                }
            }
            1 => write_count(out, usize::try_from(s.count).unwrap_or(usize::MAX)),
            2 => write_duration(out, s.total_ns),
            3 => write_duration(out, s.self_ns),
            4 => {
                use std::fmt::Write as _;
                let _ = write!(out, "{:.1}%", self.pct);
            }
            5 => write_duration(out, s.mean_ns()),
            6 => write_duration(out, s.min_ns),
            7 => write_duration(out, s.max_ns),
            8 => write_duration(out, s.p95_ns),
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
        if col != 0 {
            self.cell(ctx, col, out);
            return;
        }
        let name = ctx
            .cap
            .location(self.stats.location)
            .map_or("?", |location| {
                label_text(&location.name, &location.function)
            });
        crate::messages::text_preview(name, layout, out);
        let state = ctx.cap.callsite_state(self.stats.location);
        if state != prof_core::CallsiteState::On {
            out.push_str(" · ");
            recording::write_state(out, ctx.theme, state);
        }
    }

    fn compare(&self, ctx: &Ctx<'_>, other: &Self, col: usize) -> Ordering {
        let (a, b) = (&self.stats, &other.stats);
        match col {
            0 => {
                let n =
                    |s: &ScopeStats| ctx.cap.location(s.location).map_or("", |l| l.name.as_ref());
                n(a).cmp(n(b))
            }
            1 => a.count.cmp(&b.count),
            2 => a.total_ns.cmp(&b.total_ns),
            3 | 4 => a.self_ns.cmp(&b.self_ns),
            5 => a.mean_ns().cmp(&b.mean_ns()),
            6 => a.min_ns.cmp(&b.min_ns),
            7 => a.max_ns.cmp(&b.max_ns),
            8 => a.p95_ns.cmp(&b.p95_ns),
            _ => Ordering::Equal,
        }
        .then_with(|| a.location.cmp(&b.location))
    }

    fn compare_dir(&self, ctx: &Ctx<'_>, other: &Self, col: usize, asc: bool) -> Ordering {
        let o = self.compare(ctx, other, col);
        if asc { o } else { o.reverse() }
    }

    fn matches(&self, _ctx: &Ctx<'_>, _needle: &str) -> bool {
        // Фильтр — маской поиска при сборке строк.
        true
    }

    fn key(&self, _ctx: &Ctx<'_>) -> Option<u64> {
        Some(u64::from(self.stats.location.raw()))
    }

    fn row_style(&self, ctx: &Ctx<'_>) -> Option<RowStyle> {
        // Данные неполные намеренно — цветом ограничений.
        let id = self.stats.location;
        (recording::is_restricted(ctx.cap, id) || ctx.cap.filtered_zones(id).is_some()).then(|| {
            RowStyle {
                fg: Some(ctx.theme.restricted),
                ..RowStyle::default()
            }
        })
    }

    fn hover_text(&self, ctx: &Ctx<'_>, col: usize) -> Option<String> {
        (col == 0).then(|| {
            let id = self.stats.location;
            let l = ctx.cap.location(id)?;
            let mut s = format!("{}\n{}:{}", l.name, l.file, l.line);
            let mut note = String::new();
            if recording::write_control(&mut note, ctx.theme, ctx.cap, id) {
                s.push('\n');
                s.push_str(&note);
            }
            note.clear();
            if recording::write_filtered(&mut note, ctx.theme, ctx.cap, id) {
                s.push('\n');
                s.push_str(&note);
            }
            Some(s)
        })?
    }
}

fn columns(theme: &ProfTheme) -> Vec<ColumnDef> {
    let num = |s: &str| ColumnDef::new(s).fixed(76.0).align(Align::Right).mono(true);
    vec![
        ColumnDef::new(theme.strings.col_name.as_ref())
            .stretch(1.0)
            .min(120.0),
        num(&theme.strings.col_count),
        num(&theme.strings.col_total),
        num(&theme.strings.col_self),
        num(&theme.strings.col_pct).fixed(64.0),
        num(&theme.strings.col_mean),
        num(&theme.strings.col_min),
        num(&theme.strings.col_max),
        num(&theme.strings.col_p95),
    ]
}

fn columns_stale(cols: &[ColumnDef], theme: &ProfTheme) -> bool {
    let names = [
        &theme.strings.col_name,
        &theme.strings.col_count,
        &theme.strings.col_total,
        &theme.strings.col_self,
        &theme.strings.col_pct,
        &theme.strings.col_mean,
        &theme.strings.col_min,
        &theme.strings.col_max,
        &theme.strings.col_p95,
    ];
    cols.len() != names.len() || cols.iter().zip(names).any(|(c, n)| c.name != n.as_ref())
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
    // Шапка: область и поток.
    let head_h = 24.0;
    let head = Rect::from_min_max(rect.min, egui::pos2(rect.right(), rect.top() + head_h));
    ui.painter().rect_filled(head, 0.0, theme.strip_bg);
    let busy = st.range_jobs.busy(Slot::Stats) && st.stats.pending.is_some();
    ui.scope_builder(
        UiBuilder::new().max_rect(head.shrink2(egui::vec2(6.0, 2.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                let sv = &mut st.stats;
                for (scope, label) in [
                    (ViewScope::Window, &theme.strings.scope_window),
                    (ViewScope::Selection, &theme.strings.scope_selection),
                    (ViewScope::History, &theme.strings.scope_history),
                ] {
                    ui.selectable_value(&mut sv.scope, scope, label.as_ref());
                }
                if sv.scope != ViewScope::History {
                    ui.separator();
                    thread_combo(ui, id.with("stats-thread"), cap, theme, &mut sv.thread);
                }
                if let Some(error) = &sv.error {
                    ui.label(
                        RichText::new(format!(
                            "{}: {error} · {}",
                            theme.strings.job_failed,
                            if sv.result_context.is_some() {
                                theme.strings.result_stale.as_ref()
                            } else {
                                ""
                            }
                        ))
                        .color(theme.msg_error),
                    );
                    if ui.button(theme.strings.recompute.as_ref()).clicked() {
                        sv.key = None;
                    }
                }
                if busy {
                    ui.separator();
                    ui.label(
                        RichText::new(theme.strings.computing.as_ref()).color(theme.text_weak),
                    );
                }
            });
        },
    );
    let body = Rect::from_min_max(egui::pos2(rect.left(), head.bottom()), rect.max);

    // Имена сортируются через текущие определения. Их смена обновляет
    // только кэш таблицы, не числовой расчёт принятой области.
    let definitions = cap.locations_revision();
    if st.stats.metadata_revision != Some(definitions) {
        st.stats.metadata_revision = Some(definitions);
        st.stats.version += 1;
    }

    // Пересборка строк по ключу и троттлингу.
    if st.stats.thread.is_some_and(|t| cap.lane(t).is_none()) {
        st.stats.thread = None;
    }
    let scope = st.stats.scope;
    let range = st.scope_range(scope);
    let key = Key {
        generation: st.scope_gen(cap, scope),
        range,
        thread: st.stats.thread,
        scope,
    };
    let mask = if st.search_lower.is_empty() {
        0
    } else {
        st.mask_rev
    };
    let throttle = f64::from(cfg.stats_throttle_ms) / 1000.0;
    // До первого принятого результата raw — placeholder, а не пустая статистика.
    // Не пересобираем его только из-за первоначальной маски; ответ worker
    // ниже всегда запускает фильтрацию, включая корректный результат без строк.
    let mut refilter = st.stats.result_context.is_some() && st.stats.mask != Some(mask);
    let sv = &mut st.stats;
    if sv.key != Some(key) {
        let elapsed = st.now_time - sv.last;
        // Смена по воле пользователя (область, поток, выделение) — сразу;
        // поток данных и следующее за хвостом окно — с троттлингом.
        let urgent = sv.key.is_none_or(|k| {
            k.thread != key.thread
                || k.scope != key.scope
                || (scope == ViewScope::Selection && k.range != key.range)
        });
        // Допуск — `state::WAKE_SLACK` (дрожание таймера).
        if urgent || (sv.pending.is_none() && elapsed >= throttle - crate::state::WAKE_SLACK) {
            sv.pending = None;
            sv.pending_context = Some((cap.generation(), range));
            match (scope, range) {
                (_, Some(range)) => {
                    let task = Task::Stats {
                        range,
                        thread: key.thread,
                    };
                    sv.pending = Some(st.range_jobs.submit(ui.ctx(), cap, Slot::Stats, task));
                }
                (ViewScope::Selection, None) => {
                    st.range_jobs.cancel(Slot::Stats);
                    sv.result_context = None;
                    sv.result_key = None;
                    sv.pending_context = None;
                    sv.raw.clear();
                    refilter = true;
                }
                (_, None) if key.thread.is_some() => {
                    sv.pending = Some(st.range_jobs.submit(
                        ui.ctx(),
                        cap,
                        Slot::Stats,
                        Task::Stats {
                            range: cap.time_range(),
                            thread: key.thread,
                        },
                    ));
                }
                (_, None) => {
                    sv.pending =
                        Some(
                            st.range_jobs
                                .submit(ui.ctx(), cap, Slot::Stats, Task::HistoryStats),
                        );
                }
            }
            sv.error = None;
            sv.key = Some(key);
            sv.last = st.now_time;
        } else if sv.pending.is_none() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(
                    (throttle - elapsed).max(0.0),
                ));
        }
    }
    if let Some(id) = sv.pending
        && let Some(output) = st.range_jobs.take(Slot::Stats, id)
    {
        sv.pending = None;
        match output {
            Output::Stats(raw) => {
                sv.result_context = sv.pending_context.take();
                sv.result_key = sv.key;
                sv.raw = raw;
                refilter = true;
                sv.error = None;
            }
            Output::Failed(error) => sv.error = Some(error),
            _ => unreachable!("слот статистики"),
        }
    }
    if refilter {
        let search = !st.search_lower.is_empty();
        let sum: u64 = sv.raw.iter().map(|s| s.self_ns).sum::<u64>().max(1);
        sv.rows.clear();
        for s in &sv.raw {
            let pass = !search
                || s.location
                    .index()
                    .and_then(|i| st.mask.get(i).copied())
                    .unwrap_or(false);
            if pass {
                sv.rows.push(StatRow {
                    stats: s.clone(),
                    pct: (s.self_ns as f64 / sum as f64 * 100.0) as f32,
                });
            }
        }
        sv.mask = Some(mask);
        sv.version += 1;
        sv.synced = None;
        st.debug.stats_rebuilds += 1;
    }
    if scope == ViewScope::Selection && range.is_none() {
        // Выделения нет — подсказка, как выделить.
        ui.painter().text(
            body.center(),
            egui::Align2::CENTER_CENTER,
            theme.strings.no_selection.as_ref(),
            theme.font_ui.clone(),
            theme.text_weak,
        );
        return;
    }
    let sv = &mut st.stats;
    if sv.cols.is_empty() || columns_stale(&sv.cols, theme) {
        sv.cols = columns(theme);
    }
    // Выделение из таймлайна → строка (один раз на смену).
    if sv.synced != Some(st.selected_location) {
        sv.synced = Some(st.selected_location);
        match st
            .selected_location
            .and_then(|l| sv.rows.iter().position(|r| r.stats.location == l))
        {
            Some(i) => {
                sv.table.select(i);
                sv.table.scroll_to_row(i);
            }
            None => sv.table.clear_selection(),
        }
    }
    let tcfg = TableConfig {
        selection: Selection::Single,
        ..TableConfig::default()
    };
    let ctx = Ctx { cap, theme };
    let events = ui
        .scope_builder(UiBuilder::new().max_rect(body), |ui| {
            virtual_table_with(
                ui,
                id.with("stats-table"),
                &sv.rows,
                &ctx,
                sv.version,
                &sv.cols,
                &tcfg,
                &theme.table,
                &mut sv.table,
            )
        })
        .inner;
    if let Some(i) = events.clicked.or(events.activated)
        && let Some(row) = sv.rows.get(i)
    {
        let loc = row.stats.location;
        sv.synced = Some(Some(loc));
        st.pick_location(Some(loc), ev);
        ui.ctx().request_repaint();
    }
    if let Some(i) = events.double_clicked
        && let Some(row) = st.stats.rows.get(i)
    {
        ev.go_to_source = source_link(cap, row.stats.location);
    }
}

/// Выбор потока: «все» или один.
pub(crate) fn thread_combo(
    ui: &mut Ui,
    id: Id,
    cap: &Capture,
    theme: &ProfTheme,
    thread: &mut Option<u32>,
) {
    let current = thread
        .and_then(|t| cap.lane(t))
        .map_or(theme.strings.all_threads.as_ref(), |l| l.name());
    egui::ComboBox::from_id_salt(id)
        .selected_text(current)
        .show_ui(ui, |ui| {
            ui.selectable_value(thread, None, theme.strings.all_threads.as_ref());
            for lane in cap.lanes() {
                ui.selectable_value(thread, Some(lane.thread_id()), lane.name());
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_test_rig::Rig;
    use prof_core::analysis::synth::{SynthConfig, synth_capture};
    use prof_core::{StatsOrder, StatsQuery, StatsScratch};

    #[test]
    fn pending_initial_query_does_not_rebuild_unaccepted_empty_rows() {
        use std::sync::{Arc, Barrier};
        let cap = synth_capture(&SynthConfig {
            frames: 4,
            workers: 1,
            memory: false,
            ..SynthConfig::default()
        });
        let rig = Rig::new([1200.0, 800.0]);
        let cfg = ProfConfig {
            live: false,
            stats_throttle_ms: 10_000.0,
            ..ProfConfig::default()
        };
        let theme = ProfTheme::dark();
        let mut st = ProfState::new();
        st.set_view(crate::ProfView::Stats);
        st.set_stats_scope(ViewScope::History);
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        st.range_jobs.submit(
            &egui::Context::default(),
            &Capture::new(),
            Slot::Tree,
            Task::Block {
                entered: entered.clone(),
                release: release.clone(),
            },
        );
        entered.wait();
        for _ in 0..4 {
            let _ = rig.frame_dt(0.0, vec![], |ui| {
                let _ = crate::widget::render(
                    ui,
                    Id::unique("initial-stats"),
                    &cap,
                    &cfg,
                    &theme,
                    &mut st,
                );
            });
        }
        let initial_rebuilds = st.debug.stats_rebuilds;
        let initially_unknown = st.stats.result_context.is_none();
        // Освобождаем worker до assert: RED не оставляет зависший поток.
        release.wait();
        assert!(initially_unknown);
        assert_eq!(
            initial_rebuilds, 0,
            "неполученные строки ещё не фильтруются"
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while st.stats.result_context.is_none() || st.analysis_busy() {
            let _ = rig.frame_dt(0.0, vec![], |ui| {
                let _ = crate::widget::render(
                    ui,
                    Id::unique("initial-stats"),
                    &cap,
                    &cfg,
                    &theme,
                    &mut st,
                );
            });
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert!(!st.stats.raw.is_empty());
        assert_eq!(st.debug.stats_rebuilds, 1);
        for _ in 0..10 {
            let _ = rig.frame_dt(0.0, vec![], |ui| {
                let _ = crate::widget::render(
                    ui,
                    Id::unique("initial-stats"),
                    &cap,
                    &cfg,
                    &theme,
                    &mut st,
                );
            });
        }
        assert_eq!(
            st.debug.stats_rebuilds, 1,
            "тот же ключ не пересобирает строки"
        );
    }

    #[test]
    fn history_with_selected_thread_matches_exact_query_and_context() {
        let cap = synth_capture(&SynthConfig {
            frames: 12,
            workers: 2,
            memory: false,
            ..SynthConfig::default()
        });
        let thread = cap.lanes().nth(1).unwrap().thread_id();
        let query = StatsQuery {
            range: cap.time_range(),
            thread: Some(thread),
            include_open: true,
            now_ns: cap.last_event_ns(),
            order: StatsOrder::SelfDesc,
        };
        let mut expected = Vec::new();
        cap.stats_into(&query, &mut StatsScratch::new(), &mut expected);
        let rig = Rig::new([1200.0, 800.0]);
        let cfg = ProfConfig {
            live: false,
            ..ProfConfig::default()
        };
        let theme = ProfTheme::dark();
        let mut st = ProfState::new();
        st.set_view(crate::ProfView::Stats);
        st.set_stats_scope(ViewScope::History);
        st.stats.thread = Some(thread);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let _ = rig.frame_dt(0.0, vec![], |ui| {
                let _ = crate::widget::render(
                    ui,
                    Id::unique("history-thread"),
                    &cap,
                    &cfg,
                    &theme,
                    &mut st,
                );
            });
            if st.stats.result_context.is_some() && !st.analysis_busy() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "ожидание фоновой статистики"
            );
            std::thread::yield_now();
        }
        let summary = |rows: &[ScopeStats]| {
            rows.iter()
                .map(|r| (r.location, r.count, r.total_ns, r.self_ns))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            summary(&st.stats.raw),
            summary(&expected),
            "History сохраняет выбранный поток"
        );
        assert_eq!(
            st.analysis_result_context(crate::ProfView::Stats),
            Some((cap.generation(), None))
        );
        assert!(!st.analysis_result_stale(crate::ProfView::Stats, &cap));
        st.stats.thread = None;
        assert!(
            st.analysis_result_stale(crate::ProfView::Stats, &cap),
            "другой поток требует новый результат"
        );
    }
}
