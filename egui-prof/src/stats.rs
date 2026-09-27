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
use prof_core::{Capture, ScopeStats, StatsOrder, StatsQuery, StatsScratch, TimeRange};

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
    scratch: StatsScratch,
    key: Option<Key>,
    /// Маска поиска, по которой отфильтрованы строки.
    mask: Option<u64>,
    /// Задача статистики выделения в фоне (id).
    pending: Option<u64>,
    last: f64,
    version: u64,
    pub table: TableState,
    cols: Vec<ColumnDef>,
    pub scope: ViewScope,
    pub thread: Option<u32>,
    synced: Option<Option<prof_core::LocationId>>,
}

impl StatsView {
    pub fn invalidate(&mut self) {
        self.key = None;
        self.mask = None;
        self.pending = None;
        self.last = f64::NEG_INFINITY;
        self.synced = None;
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
    let mut refilter = st.stats.mask != Some(mask);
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
        // Допуск — кадр (см. `ProfState::wake_slack`).
        if urgent || elapsed >= throttle - st.wake_slack {
            sv.pending = None;
            match (scope, range) {
                (ViewScope::Selection, Some(range)) => {
                    // Выделение может накрывать миллионы зон — в фоне;
                    // таблица показывает прежние строки до результата.
                    let task = Task::Stats {
                        range,
                        thread: key.thread,
                    };
                    sv.pending = Some(st.range_jobs.submit(ui.ctx(), cap, Slot::Stats, task));
                }
                (ViewScope::Selection, None) => {
                    sv.raw.clear();
                    refilter = true;
                }
                (_, Some(range)) => {
                    let q = StatsQuery {
                        range,
                        thread: key.thread,
                        include_open: true,
                        now_ns: cap.end_ns(),
                        order: StatsOrder::SelfDesc,
                    };
                    cap.stats_into(&q, &mut sv.scratch, &mut sv.raw);
                    refilter = true;
                }
                (_, None) => {
                    sv.raw = cap.history_stats(StatsOrder::SelfDesc);
                    refilter = true;
                }
            }
            sv.key = Some(key);
            sv.last = st.now_time;
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(
                    (throttle - elapsed).max(0.0),
                ));
        }
    }
    if let Some(id) = sv.pending
        && let Some(Output::Stats(raw)) = st.range_jobs.take(Slot::Stats, id)
    {
        sv.raw = raw;
        sv.pending = None;
        refilter = true;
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
