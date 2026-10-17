//! Журнал сообщений на `egui-vtable`: время от начала захвата, поток,
//! уровень (бейдж цвета уровня), текст. Фильтр — строка поиска панели.
//! Клик по строке центрирует окно на сообщении. Строки пересобираются при
//! смене версии сообщений, в фоне, не чаще `ProfConfig::stats_throttle_ms`.
//!
//! Если в захвате есть стеки (фаза 5b), выбранное сообщение показывается
//! подробно: текст и стек места сообщения с именами функций (символы —
//! [`crate::ProfState::set_symbols`]), переход в «Стек / Исходник» и к
//! горячим стекам сообщений этого колсайта.

use std::cmp::Ordering;

use egui::{Id, Rect, RichText, ScrollArea, Ui, UiBuilder, pos2};
use egui_vtable::{
    Align, CellKind, ColumnDef, Selection, TableConfig, TableRowCtx, TableState, virtual_table_with,
};
use prof_core::{CallstackId, Capture, Level, MessageRef, MessageSnapshot, TextStatus};

use crate::config::ProfConfig;
use crate::events::ProfEvents;
use crate::fmt::write_timestamp;
use crate::range_jobs::{Output, Slot, Task};
use crate::state::ProfState;
use crate::theme::ProfTheme;

#[derive(Copy, Clone, Debug)]
pub(crate) struct MsgRow {
    time_ns: u64,
    thread: u32,
    index: usize,
    level: Level,
}

type MessageKey = Vec<(u32, (u64, u64))>;

#[cfg(test)]
fn message_key(cap: &Capture) -> MessageKey {
    let mut key = Vec::new();
    message_key_into(cap, &mut key);
    key
}
fn message_key_into(cap: &Capture, key: &mut MessageKey) {
    key.clear();
    key.extend(
        cap.lanes()
            .map(|lane| (lane.thread_id(), lane.messages_revision())),
    );
}
fn same_messages(a: &MessageSnapshot, b: &Capture) -> bool {
    a.lanes()
        .map(|lane| (lane.thread_id(), lane.messages_revision()))
        .eq(b
            .lanes()
            .map(|lane| (lane.thread_id(), lane.messages_revision())))
}

#[derive(Debug, Default)]
pub(crate) struct MsgView {
    rows: Vec<MsgRow>,
    key: Option<MessageKey>,
    requested_query: String,
    requested_sort: Option<(usize, bool)>,
    applied_query: String,
    applied_sort: Option<(usize, bool)>,
    observed_key: MessageKey,
    pending: Option<u64>,
    retired: Option<Box<crate::calltree::TreeGarbage>>,
    deferred: bool,
    #[cfg(test)]
    retire_probe: Option<std::sync::Arc<std::sync::Mutex<Option<std::thread::ThreadId>>>>,
    error: Option<String>,
    capture: Option<MessageSnapshot>,
    last: f64,
    version: u64,
    table: TableState,
    cols: Vec<ColumnDef>,
    /// Точный экземпляр; одинаковые ticks не объединяют сообщения.
    selected: Option<MessageRef>,
}

impl MsgView {
    pub(crate) fn pending(&self, query: &str) -> bool {
        self.pending.is_some()
            || self.retired.is_some()
            || self.deferred
            || (self.error.is_none()
                && self.capture.is_some()
                && (self.applied_query != query || self.applied_sort != self.table.sort()))
    }
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    pub(crate) fn context(&self) -> Option<(u64, Option<prof_core::TimeRange>)> {
        self.capture.as_ref().map(|cap| (cap.generation(), None))
    }

    pub(crate) fn stale(&self, cap: &Capture, query: &str) -> bool {
        self.capture.is_some()
            && (self
                .capture
                .as_ref()
                .is_some_and(|snapshot| !same_messages(snapshot, cap))
                || self.error.is_some()
                || self.applied_query != query
                || self.applied_sort != self.table.sort())
    }

    pub fn invalidate(&mut self) {
        self.key = None;
        self.requested_query.clear();
        self.applied_query.clear();
        self.requested_sort = None;
        self.applied_sort = None;
        self.observed_key.clear();
        self.pending = None;
        self.retired = None;
        self.deferred = false;
        self.capture = None;
        self.selected = None;
        self.rows.clear();
        self.error = None;
        self.last = f64::NEG_INFINITY;
    }
}

/// Один прежний принятый journal: владение передаётся existing range-worker.
/// Source reset/invalidate остаётся отдельной lifecycle границей UI Drop.
#[derive(Debug)]
pub(crate) struct MessageGarbage {
    _rows: Vec<MsgRow>,
    _capture: Option<MessageSnapshot>,
    _query: String,
    #[cfg(test)]
    probe: Option<std::sync::Arc<std::sync::Mutex<Option<std::thread::ThreadId>>>>,
}

#[cfg(test)]
impl Drop for MessageGarbage {
    fn drop(&mut self) {
        if let Some(probe) = &self.probe {
            *probe.lock().unwrap() = Some(std::thread::current().id());
        }
    }
}

/// Фоновый индекс: позиции всегда читаются из его собственного снимка.
#[derive(Debug)]
pub(crate) struct MessageIndex {
    rows: Vec<MsgRow>,
    capture: MessageSnapshot,
    query: String,
    sort: Option<(usize, bool)>,
    selected: Option<MessageRef>,
    selected_row: Option<usize>,
}

/// Все данные запроса принадлежат только журналу, без зон и памяти захвата.
#[derive(Debug)]
pub(crate) struct MessageRequest {
    pub snapshot: MessageSnapshot,
    pub query: String,
    pub sort: Option<(usize, bool)>,
    pub selected: Option<MessageRef>,
}

#[cfg(test)]
fn build_index(cap: &Capture, current: &dyn Fn() -> bool) -> Option<MessageIndex> {
    let snapshot = cap.message_snapshot_while(current)?;
    build_snapshot_index(
        &MessageRequest {
            snapshot,
            query: String::new(),
            sort: None,
            selected: None,
        },
        current,
    )
}

pub(crate) fn build_snapshot_index(
    request: &MessageRequest,
    current: &dyn Fn() -> bool,
) -> Option<MessageIndex> {
    let snapshot = &request.snapshot;
    let mut rows = Vec::new();
    for lane in snapshot.lanes() {
        for (i, m) in lane.messages().iter().enumerate() {
            if i.is_multiple_of(256) && !current() {
                return None;
            }
            let row = MsgRow {
                time_ns: m.time_ns,
                thread: lane.thread_id(),
                index: i,
                level: m.level,
            };
            if request.query.is_empty()
                || row.matches_snapshot_while(snapshot, &request.query, current)?
            {
                rows.push(row);
            }
        }
    }
    if !current() {
        return None;
    }
    rows.sort_by_key(|row| (row.time_ns, row.thread));
    if let Some((col, ascending)) = request.sort {
        // Такой же устойчивый порядок равных строк, как у vtable.
        rows.sort_by(|a, b| {
            let order = a.compare_snapshot(snapshot, b, col);
            if ascending { order } else { order.reverse() }
        });
    }
    if !current() {
        return None;
    }
    let selected_row = request.selected.and_then(|selected| {
        rows.iter().position(|row| {
            snapshot
                .lane(row.thread)
                .and_then(|lane| lane.message_ref(row.index))
                == Some(selected)
        })
    });
    Some(MessageIndex {
        rows,
        capture: snapshot.clone(),
        query: request.query.clone(),
        sort: request.sort,
        selected: request.selected,
        selected_row,
    })
}

struct Ctx<'a> {
    cap: Option<&'a MessageSnapshot>,
    theme: &'a ProfTheme,
}

/// Точная семантика contains_ci, с проверками отмены внутри одного длинного
/// сообщения и needle. Начало совпадения — граница исходного символа,
/// поэтому Unicode lowercase expansion не создаёт новых начал совпадения.
fn contains_ci_while(hay: &str, needle: &str, current: &dyn Fn() -> bool) -> Option<bool> {
    if needle.is_empty() {
        return Some(true);
    }
    let mut operations = 0usize;
    for (offset, _) in hay.char_indices() {
        let mut chars = hay[offset..].chars().flat_map(char::to_lowercase);
        let mut matched = true;
        for expected in needle.chars() {
            operations += 1;
            if operations.is_multiple_of(1024) && !current() {
                return None;
            }
            if chars.next() != Some(expected) {
                matched = false;
                break;
            }
        }
        if matched {
            return Some(true);
        }
    }
    Some(false)
}

impl MsgRow {
    fn compare_snapshot(&self, snapshot: &MessageSnapshot, other: &Self, col: usize) -> Ordering {
        match col {
            1 => {
                let name = |row: &Self| snapshot.lane(row.thread).map_or("", |lane| lane.name());
                name(self).cmp(name(other))
            }
            2 => (self.level as u8).cmp(&(other.level as u8)),
            3 => self.text(Some(snapshot)).cmp(other.text(Some(snapshot))),
            _ => Ordering::Equal,
        }
        .then(self.time_ns.cmp(&other.time_ns))
    }

    fn matches_snapshot_while(
        &self,
        snapshot: &MessageSnapshot,
        needle: &str,
        current: &dyn Fn() -> bool,
    ) -> Option<bool> {
        if contains_ci_while(self.text(Some(snapshot)), needle, current)?
            || contains_ci_while(level_name(self.level), needle, current)?
        {
            return Some(true);
        }
        contains_ci_while(
            snapshot.lane(self.thread).map_or("", |lane| lane.name()),
            needle,
            current,
        )
    }

    fn text<'a>(&self, cap: Option<&'a MessageSnapshot>) -> &'a str {
        cap.and_then(|cap| cap.lane(self.thread))
            .and_then(|l| l.messages().get(self.index).map(|m| l.message_text(m)))
            .unwrap_or("")
    }
}

/// Preview ограничен шириной и числом символов: combining/zero-width
/// последовательности не превращают узкую ячейку в полный проход текста.
pub(crate) fn text_preview(text: &str, layout: &egui_vtable::CellTextLayout<'_>, out: &mut String) {
    const MAX_CHARS: usize = 512;
    let available = layout.available_width.max(0.0);
    let mut width = 0.0;
    let mut truncated = false;
    for (i, ch) in text.chars().enumerate() {
        let display = if matches!(ch, '\n' | '\r' | '\t') {
            ' '
        } else {
            ch
        };
        let glyph = layout.glyph_width(display).max(0.0);
        if i >= MAX_CHARS || width + glyph > available {
            truncated = true;
            break;
        }
        out.push(display);
        width += glyph;
    }
    if truncated {
        out.push('…');
    }
}

/// Явная подпись корректного пустого текста и недоступных данных.
pub(crate) fn text_display_hint<'a>(
    status: TextStatus,
    text: &str,
    theme: &'a ProfTheme,
) -> Option<&'a str> {
    if status == TextStatus::Available && text.is_empty() {
        Some(theme.strings.text_empty.as_ref())
    } else {
        text_status_hint(status, theme)
    }
}

/// Статус — только подпись представления, не часть исходного текста.
pub(crate) fn text_status_hint(status: TextStatus, theme: &ProfTheme) -> Option<&str> {
    match status {
        TextStatus::Available => None,
        TextStatus::Unavailable => Some(theme.strings.text_unavailable.as_ref()),
        TextStatus::Incomplete => Some(theme.strings.text_incomplete.as_ref()),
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
            0 => write_timestamp(
                out,
                self.time_ns
                    .saturating_sub(ctx.cap.map_or(self.time_ns, |cap| cap.start_ns())),
            ),
            1 => out.push_str(
                ctx.cap
                    .and_then(|cap| cap.lane(self.thread))
                    .map_or("?", |l| l.name()),
            ),
            2 => out.push_str(level_name(self.level)),
            3 => out.push_str(self.text(ctx.cap)),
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
        if col == 1 {
            out.clear();
            text_preview(
                ctx.cap
                    .and_then(|cap| cap.lane(self.thread))
                    .map_or("?", |l| l.name()),
                layout,
                out,
            );
        } else if col == 3 {
            out.clear();
            let text = self.text(ctx.cap);
            let status = ctx
                .cap
                .and_then(|cap| cap.lane(self.thread))
                .and_then(|lane| {
                    lane.messages()
                        .get(self.index)
                        .map(|m| lane.message_text_status(m))
                })
                .unwrap_or(TextStatus::Unavailable);
            if let Some(hint) = text_display_hint(status, text, ctx.theme) {
                out.push_str(hint);
                if !text.is_empty() {
                    out.push_str(" · ");
                }
            }
            text_preview(text, layout, out);
        } else {
            self.cell(ctx, col, out);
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
        ctx.cap.map_or(Ordering::Equal, |snapshot| {
            self.compare_snapshot(snapshot, other, col)
        })
    }

    fn matches(&self, ctx: &Ctx<'_>, needle: &str) -> bool {
        ctx.cap.is_some_and(|snapshot| {
            self.matches_snapshot_while(snapshot, needle, &|| true)
                .unwrap_or(false)
        })
    }

    fn has_hover_ui(&self, _ctx: &Ctx<'_>, col: usize) -> bool {
        col == 3
    }

    fn hover_ui(&self, ctx: &Ctx<'_>, col: usize, ui: &mut Ui) {
        if col != 3 {
            return;
        }
        let text = self.text(ctx.cap);
        let status = ctx
            .cap
            .and_then(|cap| cap.lane(self.thread))
            .and_then(|lane| {
                lane.messages()
                    .get(self.index)
                    .map(|m| lane.message_text_status(m))
            })
            .unwrap_or(TextStatus::Unavailable);
        if let Some(hint) = text_display_hint(status, text, ctx.theme) {
            ui.label(hint);
        }
        let mut end = text.len().min(8192);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        if end > 0 {
            ui.monospace(&text[..end]);
        }
        if end < text.len() {
            ui.label(ctx.theme.strings.message_open_detail.as_ref());
        }
    }
}

fn columns(theme: &ProfTheme) -> Vec<ColumnDef> {
    vec![
        ColumnDef::new(theme.strings.col_time.as_ref())
            .fixed(110.0)
            .mono(true)
            .align(Align::Right),
        ColumnDef::new(theme.strings.col_thread.as_ref()).fixed(120.0),
        ColumnDef::new(theme.strings.col_level.as_ref())
            .fixed(70.0)
            .align(Align::Center),
        ColumnDef::new(theme.strings.col_text.as_ref())
            .stretch(1.0)
            .min(120.0),
    ]
    .into_iter()
    .map(|column| column.sort_external(true))
    .collect()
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
    if let Some(retired) = mv.retired.take()
        && let Err(retired) = st.range_jobs.retire_tree(ui.ctx(), retired)
    {
        mv.retired = Some(retired);
    }
    let can_update = mv.retired.is_none() && st.range_jobs.can_update_tree();
    mv.deferred = false;
    // Меняются сообщения, а не любое зонное поколение: только O(дорожек).
    message_key_into(cap, &mut mv.observed_key);
    let requested_sort = mv.table.sort();
    let requested_query = &st.search_lower;
    let controls_changed =
        mv.requested_query != *requested_query || mv.requested_sort != requested_sort;
    if mv.key.as_ref() != Some(&mv.observed_key) || controls_changed {
        let elapsed = st.now_time - mv.last;
        if !can_update {
            mv.deferred = true;
        } else if controls_changed
            || mv.key.is_none()
            || (mv.pending.is_none() && elapsed >= throttle - crate::state::WAKE_SLACK)
        {
            mv.pending = Some(
                st.range_jobs.submit(
                    ui.ctx(),
                    cap,
                    Slot::Messages,
                    Task::Messages(MessageRequest {
                        snapshot: cap
                            .message_snapshot_while(|| true)
                            .expect("uncancelled message projection"),
                        query: requested_query.clone(),
                        sort: requested_sort,
                        selected: mv.selected,
                    }),
                ),
            );
            mv.key = Some(mv.observed_key.clone());
            mv.requested_query = requested_query.clone();
            mv.requested_sort = requested_sort;
            mv.last = st.now_time;
            mv.error = None;
        } else if mv.pending.is_none() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(
                    (throttle - elapsed).max(0.0),
                ));
        }
    }
    if can_update
        && let Some(id) = mv.pending
        && let Some(output) = st.range_jobs.take(Slot::Messages, id)
    {
        mv.pending = None;
        match output {
            Output::Messages(index) => {
                mv.table.clear_selection();
                if index.selected == mv.selected
                    && let Some(row) = index.selected_row
                {
                    mv.table.select(row);
                }
                let old = MessageGarbage {
                    _rows: std::mem::replace(&mut mv.rows, index.rows),
                    _capture: mv.capture.replace(index.capture),
                    _query: std::mem::replace(&mut mv.applied_query, index.query),
                    #[cfg(test)]
                    probe: mv.retire_probe.take(),
                };
                mv.applied_sort = index.sort;
                if old._capture.is_some() || !old._rows.is_empty() {
                    let retired = Box::new(crate::calltree::TreeGarbage::Messages(Box::new(old)));
                    if let Err(retired) = st.range_jobs.retire_tree(ui.ctx(), retired) {
                        mv.retired = Some(retired);
                    }
                }
                mv.version += 1;
                st.debug.message_rebuilds += 1;
            }
            Output::Failed(error) => mv.error = Some(error),
            _ => unreachable!("слот сообщений"),
        }
    }
    let mut content_rect = rect;
    if let Some(error) = &mv.error {
        ui.label(
            RichText::new(format!(
                "{}: {error} · {}",
                theme.strings.job_failed, theme.strings.result_stale
            ))
            .color(theme.msg_error),
        );
        if ui.button(theme.strings.recompute.as_ref()).clicked() {
            mv.key = None;
        }
        // Таблица не перекрывает notice и рабочую кнопку повторного расчёта.
        content_rect.min.y = ui.cursor().top().clamp(rect.top(), rect.bottom());
    }
    let rect = content_rect;
    let mask_ready = st.search_mask_ready();
    let mv = &mut st.msgs;
    if mv.cols.is_empty() || mv.cols[3].name != theme.strings.col_text.as_ref() {
        mv.cols = columns(theme);
    }
    mv.table.set_filter("");
    let row_actions_ready =
        mv.applied_query == st.search_lower && mv.applied_sort == mv.table.sort() && mask_ready;
    mv.table.set_accepted_external_sort(mv.applied_sort);
    mv.table.set_prepared_interactions_ready(row_actions_ready);
    let tcfg = TableConfig {
        selection: Selection::Single,
        auto_scroll_on_append: true,
        ..TableConfig::default()
    };
    let ctx = Ctx {
        cap: mv.capture.as_ref(),
        theme,
    };
    // Подробности открываются явно: полный текст полезен и без стеков.
    // Если экземпляр вытеснен, не подменяем его первым сообщением того же tick.
    let selected = mv.selected.and_then(|reference| {
        cap.find_message_ref(reference)
            .map(|(lane, message)| (reference, lane.thread_id(), *message))
    });
    let selected_missing = mv.selected.is_some() && selected.is_none();
    let detail_h = if mv.selected.is_some() {
        (rect.height() * 0.42)
            .clamp(80.0, 260.0)
            .min(rect.height().max(0.0))
    } else {
        0.0
    };
    let table_rect = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - detail_h));
    let events = ui
        .scope_builder(UiBuilder::new().max_rect(table_rect), |ui| {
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
    if events.sort_changed {
        ui.ctx().request_repaint();
    }
    if let Some(i) = events.clicked.or(events.activated)
        && let Some(row) = mv.rows.get(i).copied()
    {
        mv.selected = mv
            .capture
            .as_ref()
            .and_then(|snapshot| snapshot.lane(row.thread))
            .and_then(|lane| lane.message_ref(row.index));
        // Сообщение — в середину окна той же длины (анимированный переход).
        let half = (st.cam.goal().1 / 2.0).max(1.0) as u64;
        st.fit(
            row.time_ns.saturating_sub(half),
            row.time_ns.saturating_add(half),
            0.0,
            cfg,
        );
        ev.window_changed = Some(st.window_target());
        ui.ctx().request_repaint();
    }
    if let Some((reference, thread, m)) = selected {
        let detail = Rect::from_min_max(pos2(rect.left(), table_rect.bottom()), rect.max);
        ui.painter().rect_filled(detail, 0.0, theme.strip_bg);
        let mut open = None;
        ui.scope_builder(UiBuilder::new().max_rect(detail.shrink(6.0)), |ui| {
            open = detail_ui(ui, id, cap, theme, st, thread, &m);
        });
        if let Some(hot) = open {
            let subject = crate::StackSubject::MessageInstance(reference);
            let hot = hot.then_some(crate::HotStacksQuery::Messages {
                min_level: Level::Trace,
                callsite: Some(m.location),
            });
            crate::nav::open_stack(st, ev, Some(subject), hot);
        }
    } else if selected_missing {
        let detail = Rect::from_min_max(pos2(rect.left(), table_rect.bottom()), rect.max);
        ui.scope_builder(UiBuilder::new().max_rect(detail.shrink(6.0)), |ui| {
            ui.label(RichText::new(theme.strings.message_expired.as_ref()).color(theme.msg_warn));
        });
    }
}

/// Подробности сообщения: текст и стек. `Some(false)` — открыть стек в
/// «Стек / Исходник», `Some(true)` — горячие стеки сообщений колсайта.
fn detail_ui(
    ui: &mut Ui,
    id: Id,
    cap: &Capture,
    theme: &ProfTheme,
    st: &ProfState,
    thread: u32,
    m: &prof_core::MessageEvent,
) -> Option<bool> {
    let mut open = None;
    let names =
        crate::symbols::Names::new(cap, st.symbols.as_deref()).show_internal(st.show_internal);
    ScrollArea::vertical()
        .id_salt(id.with("msg-detail"))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut head = String::new();
                write_timestamp(&mut head, m.time_ns.saturating_sub(cap.start_ns()));
                head.push_str(" · ");
                head.push_str(level_name(m.level));
                head.push_str(" · ");
                head.push_str(cap.lane(thread).map_or("?", |l| l.name()));
                ui.label(
                    RichText::new(head)
                        .strong()
                        .color(theme.level_color(m.level)),
                );
                if m.callstack != CallstackId::NONE
                    && ui.button(theme.strings.open_stack.as_ref()).clicked()
                {
                    open = Some(false);
                }
                if ui
                    .button(format!("{}…", theme.strings.hot_messages))
                    .clicked()
                {
                    open = Some(true);
                }
            });
            if let Some(lane) = cap.lane(thread) {
                let text = lane.message_text(m);
                ui.label(RichText::new(text).color(theme.text));
                if let Some(hint) = text_display_hint(lane.message_text_status(m), text, theme) {
                    ui.label(RichText::new(hint).color(theme.msg_warn));
                }
            }
            if m.callstack == CallstackId::NONE {
                ui.label(RichText::new(theme.strings.msg_no_stack.as_ref()).color(theme.text_weak));
                return;
            }
            if crate::symbols::stack_lines_ui(ui, &names, theme, m.callstack.raw(), 24).is_some() {
                open = Some(false);
            }
        });
    open
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_tick_second_row_selects_exact_payload_and_stack_then_expires() {
        use egui_test_rig::{Rig, ev};
        use prof_core::{LocationId, format::BlockWriter};
        let mut cap = Capture::new();
        let mut writer = BlockWriter::new();
        writer.begin(Vec::new(), 1, 0, 0);
        writer.message_stacked(
            10,
            Level::Info,
            None,
            LocationId::from_raw(1),
            "first payload",
            1,
        );
        writer.message_stacked(
            10,
            Level::Warn,
            None,
            LocationId::from_raw(1),
            "second payload",
            2,
        );
        cap.ingest_block(&writer.finish());
        let exact = cap.lane(1).unwrap().message_ref(1).unwrap();
        let old_snapshot = cap.message_snapshot_while(|| true).unwrap();
        let cfg = ProfConfig {
            live: false,
            animate: false,
            ..ProfConfig::default()
        };
        let theme = ProfTheme::dark().english();
        let rig = Rig::new([1200.0, 800.0]);
        let mut st = ProfState::new();
        st.set_view(crate::ProfView::Messages);
        let draw = |events, cap: &Capture, st: &mut ProfState| {
            rig.frame_dt(0.0, events, |ui| {
                let _ =
                    crate::widget::render(ui, Id::unique("exact-messages"), cap, &cfg, &theme, st);
            })
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut out = draw(vec![], &cap, &mut st);
        while st.msgs.capture.is_none() || st.analysis_busy() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(2));
            out = draw(vec![], &cap, &mut st);
        }
        let hit = out.find_text("second payload").unwrap();
        let at = hit.pos + hit.galley.size() / 2.0;
        drop(draw(vec![egui::Event::PointerMoved(at)], &cap, &mut st));
        drop(draw(ev::click(at, egui::Modifiers::NONE), &cap, &mut st));
        assert_eq!(st.msgs.selected, Some(exact));
        let out = draw(vec![], &cap, &mut st);
        assert!(
            out.text_hits()
                .iter()
                .any(|hit| hit.text == "second payload" && hit.pos.y > 500.0),
            "детали именно второй строки"
        );
        let open = out
            .text_hits()
            .into_iter()
            .find(|hit| hit.text == theme.strings.open_stack.as_ref() && hit.pos.y > 500.0)
            .expect("кнопка в подробностях сообщения");
        let at = open.pos + open.galley.size() / 2.0;
        drop(draw(vec![egui::Event::PointerMoved(at)], &cap, &mut st));
        drop(draw(ev::click(at, egui::Modifiers::NONE), &cap, &mut st));
        assert_eq!(
            st.stack_subject(),
            Some(crate::StackSubject::MessageInstance(exact))
        );
        cap.retain_since(11);
        assert!(cap.find_message_ref(exact).is_none());
        assert_eq!(old_snapshot.lane(1).unwrap().message_ref(1), Some(exact));
        st.set_view(crate::ProfView::Messages);
        let out = draw(vec![], &cap, &mut st);
        assert!(
            out.has_text(theme.strings.message_expired.as_ref()),
            "вытесненный экземпляр не заменяется соседним"
        );
    }

    #[test]
    fn unicode_message_preview_has_fixed_utf8_budget_and_preserves_raw_payload() {
        let text = "🙂İж\n".repeat(20_000);
        let theme = ProfTheme::dark();
        let mut out = String::new();
        let rig = egui_test_rig::Rig::new([900.0, 500.0]);
        drop(rig.frame_dt(0.0, vec![], |ui| {
            text_preview(
                &text,
                &egui_vtable::CellTextLayout::new(ui, 100_000.0, &theme.font_ui),
                &mut out,
            );
        }));
        assert!(out.len() <= 512 * 4 + '…'.len_utf8());
        assert!(out.ends_with('…'));
        assert!(!out.contains('\n'));
        assert_eq!(text.len(), 180_000);
    }

    #[test]
    fn native_missing_and_empty_messages_keep_distinct_display_and_raw_copy_filter() {
        use prof_core::{LocationId, format::BlockWriter};
        let mut cap = Capture::new();
        let mut writer = BlockWriter::new();
        writer.begin(Vec::new(), 1, 0, 0);
        writer
            .message_stacked_status(
                1,
                Level::Warn,
                None,
                LocationId::from_raw(1),
                "",
                0,
                TextStatus::Unavailable,
            )
            .unwrap();
        writer.message(2, Level::Info, None, LocationId::from_raw(1), "");
        writer.message(
            3,
            Level::Info,
            None,
            LocationId::from_raw(1),
            "actual payload",
        );
        cap.ingest_block(&writer.finish());
        let index = build_index(&cap, &|| true).unwrap();
        cap.clear();
        let theme = ProfTheme::dark().english();
        let ctx = Ctx {
            cap: Some(&index.capture),
            theme: &theme,
        };
        let mut raw = String::new();
        index.rows[0].cell(&ctx, 3, &mut raw);
        assert!(raw.is_empty(), "copy не выдумывает отсутствующие байты");
        assert!(
            !index.rows[0].matches(&ctx, "text unavailable"),
            "подпись не часть поискового текста"
        );
        index.rows[1].cell(&ctx, 3, &mut raw);
        assert!(raw.is_empty());
        index.rows[2].cell(&ctx, 3, &mut raw);
        assert_eq!(
            raw, "actual payload",
            "снимок журнала независим от clear захвата"
        );
        let rig = egui_test_rig::Rig::new([1100.0, 500.0]);
        let mut state = TableState::default();
        let cols = columns(&theme);
        let draw = || {
            rig.frame_dt(0.0, vec![], |ui| {
                let _ = virtual_table_with(
                    ui,
                    Id::unique("message-status"),
                    &index.rows,
                    &ctx,
                    1,
                    &cols,
                    &TableConfig::default(),
                    &theme.table,
                    &mut state,
                );
            })
        };
        let mut draw = draw;
        let _ = draw();
        let out = draw();
        assert!(out.has_text(theme.strings.text_unavailable.as_ref()));
        assert!(out.has_text(theme.strings.text_empty.as_ref()));
        assert!(out.has_text("actual payload"));
    }

    #[test]
    fn worker_filter_and_sort_preserve_exact_vtable_oracle_and_selected_identity() {
        use prof_core::{LocationId, format::BlockWriter};
        let mut cap = Capture::new();
        let mut writer = BlockWriter::new();
        writer.begin(Vec::new(), 1, 0, 0);
        for (time, level, text) in [
            (1, Level::Info, "beta"),
            (1, Level::Warn, "alpha"),
            (2, Level::Debug, "İж payload"),
            (3, Level::Error, "beta"),
        ] {
            writer.message(time, level, None, LocationId::from_raw(1), text);
        }
        cap.ingest_block(&writer.finish());
        let original = build_index(&cap, &|| true).unwrap();
        let selected = original.capture.lane(1).unwrap().message_ref(1).unwrap();
        let theme = ProfTheme::dark();
        let ctx = Ctx {
            cap: Some(&original.capture),
            theme: &theme,
        };
        let cols = columns(&theme)
            .into_iter()
            .map(|column| column.sort_external(false))
            .collect::<Vec<_>>();
        for query in ["", "beta", "warn", "ж", "i", "\u{307}", "missing"] {
            for sort in [
                None,
                Some((0, true)),
                Some((1, false)),
                Some((2, true)),
                Some((3, true)),
                Some((3, false)),
            ] {
                let mut table = TableState::default();
                table.set_filter(query);
                table.set_sort(sort);
                table.filtered_len_with(&original.rows, &ctx, 1, &cols);
                let oracle = table
                    .view()
                    .iter()
                    .map(|&i| original.rows[i].index)
                    .collect::<Vec<_>>();
                let result = build_snapshot_index(
                    &MessageRequest {
                        snapshot: original.capture.clone(),
                        query: query.into(),
                        sort,
                        selected: Some(selected),
                    },
                    &|| true,
                )
                .unwrap();
                assert_eq!(
                    result.rows.iter().map(|row| row.index).collect::<Vec<_>>(),
                    oracle,
                    "{query:?} {sort:?}"
                );
                assert_eq!(
                    result.selected_row,
                    result.rows.iter().position(|row| row.index == 1)
                );
            }
        }
        assert!(
            build_snapshot_index(
                &MessageRequest {
                    snapshot: original.capture,
                    query: "beta".into(),
                    sort: None,
                    selected: None
                },
                &|| false
            )
            .is_none()
        );
    }

    #[test]
    fn worker_case_insensitive_scan_keeps_unicode_boundaries_and_cancels_long_text() {
        for hay in ["İ", "StraßeİЖ🙂", "prefixalphaALPHA", ""] {
            for query in ["", "i", "i\u{307}", "\u{307}", "ж", "alpha", "absent"] {
                assert_eq!(
                    contains_ci_while(hay, query, &|| true),
                    Some(crate::fmt::contains_ci(hay, query))
                );
            }
        }
        let calls = std::cell::Cell::new(0);
        assert_eq!(
            contains_ci_while(&"a".repeat(100_000), "missing", &|| {
                calls.set(calls.get() + 1);
                calls.get() < 3
            }),
            None
        );
        assert_eq!(calls.get(), 3);
    }

    #[test]
    fn failed_query_is_terminal_preserves_old_rows_and_explicit_retry_succeeds() {
        use prof_core::{LocationId, format::BlockWriter};
        use std::time::{Duration, Instant};
        let mut cap = Capture::new();
        let mut writer = BlockWriter::new();
        writer.begin(Vec::new(), 1, 0, 0);
        writer.message(1, Level::Info, None, LocationId::from_raw(1), "alpha");
        writer.message(2, Level::Info, None, LocationId::from_raw(1), "beta");
        cap.ingest_block(&writer.finish());
        let old = build_snapshot_index(
            &MessageRequest {
                snapshot: cap.message_snapshot_while(|| true).unwrap(),
                query: "alpha".into(),
                sort: None,
                selected: None,
            },
            &|| true,
        )
        .unwrap();
        let cfg = ProfConfig {
            stats_throttle_ms: 0.0,
            ..ProfConfig::default()
        };
        let theme = ProfTheme::dark().english();
        let rig = egui_test_rig::Rig::new([1100.0, 90.0]);
        let mut state = ProfState::new();
        state.msgs.selected = cap.lane(1).unwrap().message_ref(0);
        state.msgs.rows = old.rows;
        state.msgs.capture = Some(old.capture);
        state.msgs.applied_query = old.query;
        state.msgs.requested_query = "beta".into();
        state.search_lower = "beta".into();
        state.msgs.key = Some(message_key(&cap));
        state.msgs.pending = Some(state.range_jobs.submit(
            rig.ctx(),
            &cap,
            Slot::Messages,
            Task::Panic,
        ));
        let frame = |events, state: &mut ProfState| {
            rig.frame_dt(0.0, events, |ui| {
                state.now_time += 0.001;
                state.poll_jobs();
                let rect = ui.available_rect_before_wrap();
                show(
                    ui,
                    Id::unique("messages-terminal-error"),
                    rect,
                    &cap,
                    &cfg,
                    &theme,
                    state,
                    &mut ProfEvents::default(),
                );
            })
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut out = frame(vec![], &mut state);
        while state.msgs.error.is_none() {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
            out = frame(vec![], &mut state);
        }
        assert!(!state.msgs.pending("beta"));
        assert!(state.msgs.stale(&cap, "beta"));
        assert_eq!(state.msgs.applied_query, "alpha");
        for _ in 0..5 {
            drop(frame(vec![], &mut state));
        }
        assert_eq!(
            state.debug.message_rebuilds, 0,
            "terminal error never resubmits implicitly"
        );
        let retry = out
            .find_text(theme.strings.recompute.as_ref())
            .expect("explicit retry");
        let point = retry.pos + retry.galley.size() / 2.0;
        drop(frame(vec![egui::Event::PointerMoved(point)], &mut state));
        drop(frame(
            egui_test_rig::ev::click(point, egui::Modifiers::NONE),
            &mut state,
        ));
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            drop(frame(vec![], &mut state));
            if state.msgs.applied_query == "beta" && state.range_jobs.quiescent() {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert!(state.msgs.error.is_none());
        assert!(!state.msgs.pending("beta"));
        assert_eq!(state.msgs.rows.len(), 1);
        assert_eq!(state.debug.message_rebuilds, 1);
    }

    #[test]
    fn accepted_messages_retire_on_worker_and_shared_gate_resumes_latest_without_mouse() {
        use prof_core::{LocationId, format::BlockWriter};
        use std::sync::{Arc, Barrier, Mutex};
        use std::time::{Duration, Instant};
        let mut cap = Capture::new();
        let mut writer = BlockWriter::new();
        writer.begin(Vec::new(), 1, 0, 0);
        for (time, text) in [(1, "alpha"), (2, "beta"), (3, "gamma")] {
            writer.message(time, Level::Info, None, LocationId::from_raw(1), text);
        }
        cap.ingest_block(&writer.finish());
        let selected = cap.lane(1).unwrap().message_ref(2).unwrap();
        let cfg = ProfConfig {
            stats_throttle_ms: 0.0,
            ..ProfConfig::default()
        };
        let theme = ProfTheme::dark();
        let rig = egui_test_rig::Rig::new([1100.0, 700.0]);
        let mut state = ProfState::new();
        let frame = |state: &mut ProfState, cap: &Capture| {
            rig.frame_dt(0.0, vec![], |ui| {
                state.now_time += 0.001;
                state.poll_jobs();
                let rect = ui.available_rect_before_wrap();
                show(
                    ui,
                    Id::unique("retire-messages-gate"),
                    rect,
                    cap,
                    &cfg,
                    &theme,
                    state,
                    &mut ProfEvents::default(),
                );
            })
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            drop(frame(&mut state, &cap));
            if state.msgs.capture.is_some() && state.range_jobs.quiescent() {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert_eq!(state.msgs.rows.len(), 3);
        state.msgs.selected = Some(selected);
        let probe = Arc::new(Mutex::new(None));
        state.msgs.retire_probe = Some(probe.clone());
        // Общий слот занят освобождением Tree; Messages не создаёт второй
        // disposal queue и сохраняет последнее намерение без нового ввода.
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        state.range_jobs.submit(
            rig.ctx(),
            &Capture::new(),
            Slot::RetireTree,
            Task::Block {
                entered: entered.clone(),
                release: release.clone(),
            },
        );
        entered.wait();
        cap.retain_since(2);
        state.search_lower = "beta".into();
        drop(frame(&mut state, &cap));
        state.search_lower = "gamma".into();
        for _ in 0..3 {
            drop(frame(&mut state, &cap));
        }
        let bounded = state.msgs.deferred
            && state.msgs.pending.is_none()
            && state.msgs.retired.is_none()
            && state.msgs.rows.len() == 3
            && state.msgs.pending("gamma")
            && probe.lock().unwrap().is_none();
        release.wait();
        assert!(
            bounded,
            "busy shared retirement defers dispatch and keeps one accepted owner"
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            drop(frame(&mut state, &cap));
            if state.msgs.applied_query == "gamma"
                && state.range_jobs.quiescent()
                && !state.msgs.deferred
                && state.msgs.retired.is_none()
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "retirement wake must resume latest query"
            );
            std::thread::yield_now();
        }
        assert_eq!(state.msgs.rows.len(), 1);
        let row = state.msgs.rows[0];
        assert_eq!(
            state
                .msgs
                .capture
                .as_ref()
                .unwrap()
                .lane(row.thread)
                .unwrap()
                .message_ref(row.index),
            Some(selected)
        );
        assert_eq!(state.msgs.selected, Some(selected));
        assert_eq!(state.debug.message_rebuilds, 2);
        assert_ne!(
            probe.lock().unwrap().expect("old owner disposed"),
            std::thread::current().id(),
            "accepted journal is destroyed on range worker"
        );
    }

    #[test]
    #[ignore = "last-owner Drop и live adoption: --ignored --nocapture, до 1.3 GiB payload"]
    fn message_last_owner_retirement_pilot() {
        use prof_core::{LocationId, format::BlockWriter};
        use std::time::{Duration, Instant};
        for (rows, bytes, extra_owner) in [
            (20_000usize, 64usize, true),
            (100_000, 64, true),
            (20_000, 64_000, true),
            (20_000, 64_000, false),
        ] {
            let payload = "p".repeat(bytes);
            let mut cap = Capture::new();
            let mut writer = BlockWriter::new();
            for i in 0..rows {
                writer.begin(Vec::new(), 1, i as u64, 0);
                writer.message(
                    i as u64 + 1,
                    Level::Info,
                    None,
                    LocationId::from_raw(1),
                    &payload,
                );
                cap.ingest_block(&writer.finish());
            }
            let snapshot = cap.message_snapshot_while(|| true).unwrap();
            assert_eq!(snapshot.lane(1).unwrap().messages().len(), rows);
            assert_eq!(
                snapshot
                    .lane(1)
                    .unwrap()
                    .message_text(snapshot.lane(1).unwrap().messages().last().unwrap())
                    .len(),
                bytes
            );
            let shared = snapshot.clone();
            let t = Instant::now();
            drop(shared);
            let held_owner_drop = t.elapsed();
            let theme = ProfTheme::dark();
            let cfg = ProfConfig {
                live: false,
                animate: false,
                stats_throttle_ms: 0.0,
                ..ProfConfig::default()
            };
            let rig = egui_test_rig::Rig::new([1100.0, 700.0]);
            let mut state = ProfState::new();
            let old = build_snapshot_index(
                &MessageRequest {
                    snapshot,
                    query: String::new(),
                    sort: None,
                    selected: None,
                },
                &|| true,
            )
            .unwrap();
            state.msgs.rows = old.rows;
            state.msgs.capture = Some(old.capture);
            state.msgs.key = Some(message_key(&cap));
            let draw = |state: &mut ProfState| {
                rig.frame_dt(0.0, vec![], |ui| {
                    state.sync(&cap, &cfg, &theme, 0.0, None);
                    state.poll_jobs();
                    state.prepare_search_mask(ui.ctx(), &cap);
                    let rect = ui.available_rect_before_wrap();
                    show(
                        ui,
                        Id::unique("msg-retirement"),
                        rect,
                        &cap,
                        &cfg,
                        &theme,
                        state,
                        &mut ProfEvents::default(),
                    );
                })
            };
            drop(draw(&mut state));
            drop(draw(&mut state));
            cap.retain_since(rows as u64);
            assert_eq!(cap.lane(1).unwrap().messages().len(), 1);
            let last_owner = extra_owner.then(|| state.msgs.capture.as_ref().unwrap().clone());
            // Отдельный владелец сохраняет большую projection, чтобы сравнить
            // реальный import при shared owner и затем разрушение последнего.
            let deadline = Instant::now() + Duration::from_secs(20);
            let mut adoption_frame = None;
            while adoption_frame.is_none() {
                assert!(Instant::now() < deadline);
                let t = Instant::now();
                drop(rig.frame_dt(0.0, vec![], |ui| {
                    state.sync(&cap, &cfg, &theme, 0.0, None);
                    state.poll_jobs();
                    state.prepare_search_mask(ui.ctx(), &cap);
                    let rect = ui.available_rect_before_wrap();
                    show(
                        ui,
                        Id::unique("msg-retirement"),
                        rect,
                        &cap,
                        &cfg,
                        &theme,
                        &mut state,
                        &mut ProfEvents::default(),
                    );
                }));
                if state.debug.message_rebuilds == 1 {
                    adoption_frame = Some(t.elapsed());
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(state.msgs.rows.len(), 1);
            assert_eq!(
                state
                    .msgs
                    .capture
                    .as_ref()
                    .unwrap()
                    .lane(1)
                    .unwrap()
                    .messages()
                    .len(),
                1
            );
            let cleanup = Instant::now();
            while !state.range_jobs.quiescent() {
                state.poll_jobs();
                assert!(cleanup.elapsed() < Duration::from_secs(20));
                std::thread::sleep(Duration::from_millis(1));
            }
            let retirement_completion = cleanup.elapsed();
            let t = Instant::now();
            drop(last_owner);
            let last_owner_drop = t.elapsed();
            eprintln!(
                "message-retirement-pilot rows={rows} text_bytes={bytes} held_owner_drop={held_owner_drop:?} extra_owner={extra_owner} actual_UI_accept={adoption_frame:?} retirement_completion={retirement_completion:?} isolated_extra_owner_drop={last_owner_drop:?}"
            );
        }
    }

    #[test]
    #[ignore = "диагностический замер фильтра сообщений: --ignored --nocapture"]
    fn message_filter_100k_pilot() {
        use prof_core::{LocationId, format::BlockWriter};
        use std::time::Instant;
        let mut cap = Capture::new();
        let mut writer = BlockWriter::new();
        for batch in 0..100 {
            writer.begin(Vec::new(), 1, batch, batch * 1000);
            for i in 0..1000 {
                writer.message(
                    batch * 1000 + i,
                    Level::Info,
                    None,
                    LocationId::from_raw(1),
                    "payload server alpha beta gamma delta epsilon omega",
                );
            }
            cap.ingest_block(&writer.finish());
        }
        let index = build_index(&cap, &|| true).unwrap();
        assert_eq!(index.rows.len(), 100_000);
        let theme = ProfTheme::dark();
        let ctx = Ctx {
            cap: Some(&index.capture),
            theme: &theme,
        };
        let cols = columns(&theme);
        for query in ["omega", "missing"] {
            let mut table = TableState::default();
            table.set_filter(query);
            let before = Instant::now();
            let count = table.filtered_len_with(&index.rows, &ctx, 1, &cols);
            let elapsed = before.elapsed();
            assert_eq!(count, if query == "omega" { 100_000 } else { 0 });
            eprintln!(
                "message-filter-pilot rows=100000 bytes_per_text=50 query={query} UI_filter={elapsed:?}"
            );
            let before = Instant::now();
            let prepared = build_snapshot_index(
                &MessageRequest {
                    snapshot: index.capture.clone(),
                    query: query.into(),
                    sort: None,
                    selected: None,
                },
                &|| true,
            )
            .unwrap();
            let worker_elapsed = before.elapsed();
            let mut prepared_table = TableState::default();
            prepared_table.set_accepted_external_sort(None);
            let before = Instant::now();
            let prepared_count = prepared_table.filtered_len_with(
                &prepared.rows,
                &Ctx {
                    cap: Some(&prepared.capture),
                    theme: &theme,
                },
                2,
                &cols,
            );
            let ui_accept = before.elapsed();
            assert_eq!(prepared_count, count);
            eprintln!(
                "message-filter-pilot rows=100000 query={query} worker_compute={worker_elapsed:?} prepared_UI_index={ui_accept:?}"
            );
        }
    }

    #[test]
    fn key_ignores_zone_generations_but_tracks_message_stream_and_source() {
        let p = prof_core::Profiler::manual();
        p.set_enabled(true);
        let id = prof_core::intern(prof_core::Location::new(
            "message cache",
            file!(),
            line!(),
            "tests",
        ));
        p.message(id, Level::Info, "first");
        let mut cap = Capture::new();
        cap.ingest(&p.sync());
        let key = message_key(&cap);
        let generation = cap.generation();
        {
            let _zone = p.zone_id(id);
            p.advance(10);
        }
        cap.ingest(&p.sync());
        assert_ne!(generation, cap.generation());
        assert_eq!(
            key,
            message_key(&cap),
            "зоны не пересортировывают сообщения"
        );
        p.message(id, Level::Info, "second");
        p.message(id, Level::Info, "same timestamp");
        cap.ingest(&p.sync());
        assert_ne!(key, message_key(&cap));
        let index = build_index(&cap, &|| true).unwrap();
        assert_eq!(index.rows.len(), 3);
        cap.retain_since(10);
        assert_eq!(
            index.rows[0].text(Some(&index.capture)),
            "first",
            "индекс держит свой снимок после retention"
        );
        assert!(
            build_index(&cap, &|| false).is_none(),
            "заменённый запрос прерывается"
        );
        let previous = message_key(&cap);
        cap.clear();
        p.message(id, Level::Info, "new source");
        cap.ingest(&p.sync());
        assert_ne!(previous, message_key(&cap));
    }
}
