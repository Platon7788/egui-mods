//! Журнал сообщений на `egui-vtable`: время от начала захвата, поток,
//! уровень (бейдж цвета уровня), текст. Фильтр — строка поиска панели.
//! Клик по строке центрирует окно на сообщении. Строки пересобираются при
//! смене поколения захвата, не чаще `ProfConfig::stats_throttle_ms`.

use std::cmp::Ordering;

use egui::{Id, Rect, Ui, UiBuilder};
use egui_vtable::{
    Align, CellKind, ColumnDef, Selection, TableConfig, TableRowCtx, TableState, virtual_table_with,
};
use prof_core::{Capture, Level};

use crate::config::ProfConfig;
use crate::events::ProfEvents;
use crate::fmt::{contains_ci, write_timestamp};
use crate::state::ProfState;
use crate::theme::ProfTheme;

#[derive(Copy, Clone, Debug)]
pub(crate) struct MsgRow {
    time_ns: u64,
    thread: u32,
    index: u32,
    level: Level,
}

#[derive(Debug, Default)]
pub(crate) struct MsgView {
    rows: Vec<MsgRow>,
    key: Option<u64>,
    last: f64,
    version: u64,
    table: TableState,
    cols: Vec<ColumnDef>,
}

impl MsgView {
    pub fn invalidate(&mut self) {
        self.key = None;
        self.last = f64::NEG_INFINITY;
    }
}

struct Ctx<'a> {
    cap: &'a Capture,
    theme: &'a ProfTheme,
}

impl MsgRow {
    fn text<'a>(&self, cap: &'a Capture) -> &'a str {
        cap.lane(self.thread)
            .and_then(|l| {
                l.messages()
                    .get(self.index as usize)
                    .map(|m| l.message_text(m))
            })
            .unwrap_or("")
    }
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Trace => "TRACE",
        Level::Debug => "DEBUG",
        Level::Info => "INFO",
        Level::Warn => "WARN",
        Level::Error => "ERROR",
    }
}

impl TableRowCtx<Ctx<'_>> for MsgRow {
    fn cell(&self, ctx: &Ctx<'_>, col: usize, out: &mut String) {
        out.clear();
        match col {
            0 => write_timestamp(out, self.time_ns.saturating_sub(ctx.cap.start_ns())),
            1 => out.push_str(ctx.cap.lane(self.thread).map_or("?", |l| l.name())),
            2 => out.push_str(level_name(self.level)),
            3 => out.push_str(self.text(ctx.cap)),
            _ => {}
        }
    }

    fn cell_kind(&self, ctx: &Ctx<'_>, col: usize) -> CellKind {
        if col == 2 {
            CellKind::Badge {
                fg: ctx.theme.msg_badge_ink,
                bg: ctx.theme.level_color(self.level),
                corner_radius: Some(3.0),
            }
        } else {
            CellKind::Text
        }
    }

    fn compare(&self, ctx: &Ctx<'_>, other: &Self, col: usize) -> Ordering {
        match col {
            1 => {
                let n = |r: &Self| ctx.cap.lane(r.thread).map_or("", |l| l.name());
                n(self).cmp(n(other))
            }
            2 => (self.level as u8).cmp(&(other.level as u8)),
            3 => self.text(ctx.cap).cmp(other.text(ctx.cap)),
            _ => Ordering::Equal,
        }
        .then(self.time_ns.cmp(&other.time_ns))
    }

    fn matches(&self, ctx: &Ctx<'_>, needle: &str) -> bool {
        // `needle` уже в нижнем регистре (строка поиска панели).
        contains_ci(self.text(ctx.cap), needle)
            || contains_ci(level_name(self.level), needle)
            || ctx
                .cap
                .lane(self.thread)
                .is_some_and(|l| contains_ci(l.name(), needle))
    }

    fn hover_text(&self, ctx: &Ctx<'_>, col: usize) -> Option<String> {
        (col == 3).then(|| self.text(ctx.cap).to_owned())
    }
}

fn columns(theme: &ProfTheme) -> Vec<ColumnDef> {
    vec![
        ColumnDef::new(theme.s_col_time.as_ref())
            .fixed(110.0)
            .mono(true)
            .align(Align::Right),
        ColumnDef::new(theme.s_col_thread.as_ref()).fixed(120.0),
        ColumnDef::new(theme.s_col_level.as_ref())
            .fixed(70.0)
            .align(Align::Center),
        ColumnDef::new(theme.s_col_text.as_ref())
            .stretch(1.0)
            .min(120.0),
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
    let throttle = f64::from(cfg.stats_throttle_ms) / 1000.0;
    let mv = &mut st.msgs;
    let key = cap.generation();
    if mv.key != Some(key) {
        let elapsed = st.now_time - mv.last;
        if mv.key.is_none() || elapsed >= throttle {
            mv.rows.clear();
            for lane in cap.lanes() {
                for (i, m) in lane.messages().iter().enumerate() {
                    mv.rows.push(MsgRow {
                        time_ns: m.time_ns,
                        thread: lane.thread_id(),
                        index: u32::try_from(i).unwrap_or(u32::MAX),
                        level: m.level,
                    });
                }
            }
            mv.rows.sort_by_key(|r| (r.time_ns, r.thread));
            mv.key = Some(key);
            mv.last = st.now_time;
            mv.version += 1;
            st.debug.message_rebuilds += 1;
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(
                    (throttle - elapsed).max(0.0),
                ));
        }
    }
    let mv = &mut st.msgs;
    if mv.cols.is_empty() || mv.cols[3].name != theme.s_col_text.as_ref() {
        mv.cols = columns(theme);
    }
    mv.table.set_filter(&st.search_lower);
    let tcfg = TableConfig {
        selection: Selection::Single,
        auto_scroll_on_append: true,
        ..TableConfig::default()
    };
    let ctx = Ctx { cap, theme };
    let events = ui
        .scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            virtual_table_with(
                ui,
                id.with("messages"),
                &mv.rows,
                &ctx,
                mv.version,
                &mv.cols,
                &tcfg,
                &theme.table,
                &mut mv.table,
            )
        })
        .inner;
    if let Some(i) = events.clicked.or(events.activated)
        && let Some(row) = mv.rows.get(i).copied()
    {
        st.remember();
        st.start_ns = row.time_ns as f64 - st.span_ns / 2.0;
        st.follow = false;
        ev.window_changed = Some(st.window());
        ui.ctx().request_repaint();
    }
}
