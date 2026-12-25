//! Дерево вызовов окна на `egui-vtree`: сверху вниз (`CallTree`
//! prof-core) или снизу вверх (`CallTree::build_bottom_up`). Арена
//! пересобирается только при смене ключа `(поколение, окно, поток,
//! направление)` и не чаще `ProfConfig::stats_throttle_ms`; раскрытие
//! узлов переживает пересборку — оно хранится по хэшу пути колсайтов.
//! Это прежняя приближённая идентичность: коллизия объединяет состояние
//! разных путей; bucket сохраняет поведение всех узлов, не делает хэш точным.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use egui::{Id, Rect, Ui, UiBuilder};
use egui_vtree::{
    Align, ColumnDef, FlatRequest, NodeId, PreparedTree as TreeSnapshot, Selection, TreeArena,
    TreeConfig, TreeNodeCtx, TreeState, virtual_tree_with,
};
use prof_core::{CallTree, Capture, LocationId, NO_NODE, TimeRange};

use crate::config::ProfConfig;
use crate::events::{ProfEvents, ViewScope};
use crate::flame::window_or_selection;
use crate::fmt::write_duration;
use crate::range_jobs::{Output, Slot, Task};
use crate::state::ProfState;
use crate::theme::ProfTheme;
use crate::timeline::{label_text, source_link, write_count};

/// Строка дерева.
#[derive(Clone, Debug)]
pub(crate) struct CallRow {
    location: LocationId,
    count: u64,
    total_ns: u64,
    self_ns: u64,
    path: u64,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Key {
    generation: u64,
    range: TimeRange,
    thread: Option<u32>,
    bottom_up: bool,
    scope: ViewScope,
}

#[derive(Default)]
pub(crate) struct TreeView {
    arena: TreeArena<CallRow>,
    snapshot: Option<TreeSnapshot<CallRow>>,
    flat_pending: Option<(u64, FlatRequest)>,
    visibility_pending: bool,
    visibility_error: Option<String>,
    /// Новая числовая модель не вытесняет арену до первого готового вида.
    has_visible: bool,
    /// Узлы арены в порядке сборки (поиск узла колсайта для синхронизации).
    first_location: HashMap<LocationId, NodeId>,
    path_nodes: HashMap<u64, PathBucket>,
    retired: Option<Box<TreeGarbage>>,
    deferred_query: bool,
    key: Option<Key>,
    result_key: Option<Key>,
    /// Дерево выделения в фоне (id задачи).
    pending: Option<u64>,
    error: Option<String>,
    pending_context: Option<(u64, Option<TimeRange>)>,
    result_context: Option<(u64, Option<TimeRange>)>,
    last: f64,
    pub bottom_up: bool,
    pub thread: Option<u32>,
    state: TreeState,
    /// Пути, чьё раскрытие отличается от умолчания (корни раскрыты).
    toggled: HashSet<u64>,
    cols: Vec<ColumnDef>,
    total_ns: u64,
    synced: Option<Option<LocationId>>,
    /// Счётчик пересборок арены — часть ключа маски поиска.
    built: u64,
}

impl std::fmt::Debug for TreeView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TreeView")
            .field("nodes", &self.arena.len())
            .field("bottom_up", &self.bottom_up)
            .finish_non_exhaustive()
    }
}

impl TreeView {
    pub(crate) fn result_thread(&self) -> Option<Option<u32>> {
        self.result_key.map(|key| key.thread)
    }

    pub(crate) fn status(&self) -> crate::range_jobs::AnalysisStatus<'_> {
        (
            self.pending.is_some() || self.deferred_query || self.visibility_pending,
            self.error.as_deref().or(self.visibility_error.as_deref()),
            self.result_context,
        )
    }

    pub(crate) fn stale(&self, st: &ProfState, cap: &Capture) -> bool {
        let scope = st.tree_scope;
        let range = st
            .scope_range(scope)
            .or_else(|| (scope == ViewScope::History).then(|| cap.time_range()));
        let expected = range.map(|range| Key {
            generation: st.scope_gen(cap, scope),
            range,
            thread: self.thread,
            scope,
            bottom_up: self.bottom_up,
        });
        self.result_key.is_some()
            && (self.result_key != expected
                || self.pending.is_some()
                || self.deferred_query
                || self.visibility_pending
                || self.error.is_some()
                || self.visibility_error.is_some())
    }

    pub fn invalidate(&mut self) {
        self.key = None;
        self.result_key = None;
        self.pending = None;
        self.deferred_query = false;
        self.error = None;
        self.flat_pending = None;
        self.visibility_pending = self.snapshot.is_some();
        self.visibility_error = None;
        self.pending_context = None;
        self.result_context = None;
        self.last = f64::NEG_INFINITY;
        self.synced = None;
    }

    fn accept(&mut self, mut prepared: PreparedTree) -> RetiredTree {
        // Пользователь мог раскрыть узлы, пока считался снимок. Исправляем лишь
        // изменённые пути; все узлы с одинаковым хэшем получают прежнюю семантику.
        for path in self.toggled.symmetric_difference(&prepared.toggled) {
            if let Some(nodes) = prepared.path_nodes.get(path) {
                for &(id, default_open) in nodes.nodes() {
                    let _ = prepared
                        .arena
                        .set_expanded(id, default_open != self.toggled.contains(path));
                }
            }
        }
        let retired = RetiredTree {
            #[cfg(test)]
            drop_probe: None,
            arena: std::mem::replace(&mut self.arena, prepared.arena),
            snapshot: std::mem::replace(&mut self.snapshot, prepared.snapshot),
            first_location: std::mem::replace(&mut self.first_location, prepared.first_location),
            path_nodes: std::mem::replace(&mut self.path_nodes, prepared.path_nodes),
        };
        self.total_ns = prepared.total_ns;
        self.built = self.built.wrapping_add(1);
        self.synced = None;
        self.flat_pending = None;
        self.visibility_pending = true;
        self.visibility_error = None;
        self.has_visible = false;
        retired
    }
}

/// Один retirement payload: либо прежняя принятая арена, либо до двух
/// устаревших готовых результатов (localready + mailboxready).
#[derive(Debug)]
pub(crate) enum TreeGarbage {
    Arena(Box<RetiredTree>),
    Messages(Box<crate::messages::MessageGarbage>),
    Obsolete([Option<Box<PreparedTree>>; 2]),
    Flat(Box<egui_vtree::RetiredFlat>),
    ObsoleteFlat([Option<Box<egui_vtree::PreparedFlat>>; 2]),
}
impl TreeGarbage {
    pub(crate) fn arena(tree: RetiredTree) -> Box<Self> {
        Box::new(Self::Arena(Box::new(tree)))
    }

    pub(crate) fn dispose(self) {
        match self {
            Self::Arena(arena) => drop(arena),
            Self::Messages(messages) => drop(messages),
            Self::Obsolete(results) => drop(results),
            Self::Flat(flat) => drop(flat),
            Self::ObsoleteFlat(results) => drop(results),
        }
    }
}

/// Прежняя арена освобождается существующим рабочим потоком. Это один
/// ограниченный retirement-слот; принятие следующей арены ждёт его освобождения.
#[derive(Debug)]
pub(crate) struct RetiredTree {
    #[cfg(test)]
    drop_probe: Option<Arc<std::sync::Mutex<Option<std::thread::ThreadId>>>>,
    arena: TreeArena<CallRow>,
    snapshot: Option<TreeSnapshot<CallRow>>,
    first_location: HashMap<LocationId, NodeId>,
    path_nodes: HashMap<u64, PathBucket>,
}
impl RetiredTree {
    pub(crate) fn is_empty(&self) -> bool {
        self.arena.is_empty()
            && self.snapshot.is_none()
            && self.first_location.is_empty()
            && self.path_nodes.is_empty()
    }
}

#[cfg(test)]
impl Drop for RetiredTree {
    fn drop(&mut self) {
        if let Some(probe) = &self.drop_probe {
            *probe.lock().unwrap() = Some(std::thread::current().id());
        }
    }
}
#[cfg(test)]
pub(crate) fn retirement_probe_fixture(
    probe: Arc<std::sync::Mutex<Option<std::thread::ThreadId>>>,
) -> Box<RetiredTree> {
    Box::new(RetiredTree {
        drop_probe: Some(probe),
        arena: TreeArena::default(),
        snapshot: None,
        first_location: HashMap::new(),
        path_nodes: HashMap::new(),
    })
}

#[cfg(test)]
#[derive(Debug)]
struct TreeDropProbe(Arc<std::sync::Mutex<Option<std::thread::ThreadId>>>);
#[cfg(test)]
impl Drop for TreeDropProbe {
    fn drop(&mut self) {
        *self.0.lock().unwrap() = Some(std::thread::current().id());
    }
}
#[cfg(test)]
pub(crate) fn prepared_probe_fixture(
    probe: Arc<std::sync::Mutex<Option<std::thread::ThreadId>>>,
) -> Box<PreparedTree> {
    Box::new(PreparedTree {
        _drop_probe: Some(TreeDropProbe(probe)),
        arena: TreeArena::default(),
        snapshot: None,
        first_location: HashMap::new(),
        path_nodes: HashMap::new(),
        toggled: HashSet::new(),
        total_ns: 0,
        #[cfg(test)]
        mask: None,
    })
}

/// Обычный путь не создаёт отдельный Vec на каждый узел; редкая коллизия
/// сохраняет все связанные узлы и прежнюю общую семантику раскрытия.
#[derive(Debug)]
enum PathBucket {
    Single([(NodeId, bool); 1]),
    Collision(Vec<(NodeId, bool)>),
}
impl PathBucket {
    fn nodes(&self) -> &[(NodeId, bool)] {
        match self {
            Self::Single(node) => node,
            Self::Collision(nodes) => nodes,
        }
    }
    fn push(&mut self, node: (NodeId, bool)) {
        match self {
            Self::Single(first) => *self = Self::Collision(vec![first[0], node]),
            Self::Collision(nodes) => nodes.push(node),
        }
    }
}

/// Готовая арена только выбранного направления: тяжёлая подготовка не идёт в UI.
#[derive(Debug)]
pub(crate) struct PreparedTree {
    #[cfg(test)]
    _drop_probe: Option<TreeDropProbe>,
    arena: TreeArena<CallRow>,
    snapshot: Option<TreeSnapshot<CallRow>>,
    first_location: HashMap<LocationId, NodeId>,
    path_nodes: HashMap<u64, PathBucket>,
    toggled: HashSet<u64>,
    total_ns: u64,
    #[cfg(test)]
    pub(crate) mask: Option<(u64, Arc<[bool]>)>,
}

#[cfg(test)]
impl PreparedTree {
    /// Время под корнями.
    pub(crate) fn total_ns(&self) -> u64 {
        self.total_ns
    }
}

pub(crate) fn prepare_tree(
    top: CallTree,
    bottom_up: bool,
    toggled: HashSet<u64>,
    mask: Option<(u64, Arc<Vec<bool>>)>,
    current: &dyn Fn() -> bool,
) -> Option<PreparedTree> {
    let tree = if bottom_up {
        let mut bottom = CallTree::default();
        bottom.build_bottom_up(&top);
        drop(top);
        bottom
    } else {
        top
    };
    let mut out = PreparedTree {
        #[cfg(test)]
        _drop_probe: None,
        arena: TreeArena::default(),
        snapshot: None,
        first_location: HashMap::new(),
        path_nodes: HashMap::new(),
        toggled,
        total_ns: tree.total_ns(),
        #[cfg(test)]
        mask: None,
    };
    let mut stack = Vec::new();
    for &r in tree.roots().iter().rev() {
        stack.push((r, None, 0));
    }
    let mut visited = 0usize;
    while let Some((i, parent, parent_path)) = stack.pop() {
        if visited.is_multiple_of(256) && !current() {
            return None;
        }
        visited += 1;
        let Some(n) = tree.node(i) else { continue };
        let path = mix(parent_path, n.location.raw());
        let row = CallRow {
            location: n.location,
            count: n.count,
            total_ns: n.total_ns,
            self_ns: n.self_ns,
            path,
        };
        let id = match parent {
            None => out.arena.add_root(row),
            Some(p) => out.arena.add_child(p, row)?,
        };
        let default_open = n.parent == NO_NODE;
        let children = tree.children(i);
        if !children.is_empty() {
            let _ = out.arena.set_expandable(id, true);
            let _ = out
                .arena
                .set_expanded(id, default_open != out.toggled.contains(&path));
        }
        out.first_location.entry(n.location).or_insert(id);
        // Листья не раскрываются: path-index нужен только для настоящих
        // родителей, иначе плоская таблица создавала бы лишнюю карту на все строки.
        if !children.is_empty() {
            out.path_nodes
                .entry(path)
                .and_modify(|bucket| bucket.push((id, default_open)))
                .or_insert(PathBucket::Single([(id, default_open)]));
        }
        for &c in children.iter().rev() {
            stack.push((c, Some(id), path));
        }
    }
    #[cfg(not(test))]
    let _ = mask;
    #[cfg(test)]
    if let Some((revision, mask)) = mask {
        out.mask = Some((
            revision,
            out.arena.mask_where(|_, row| {
                row.location
                    .index()
                    .and_then(|i| mask.get(i).copied())
                    .unwrap_or(false)
            }),
        ));
    }
    if !current() {
        return None;
    }
    // Снимок топологии создаётся один раз в worker; очередные фильтры
    // разделяют его Arc и собственные страницы состояния раскрытия.
    out.snapshot = Some(out.arena.prepared_snapshot());
    current().then_some(out)
}

/// Хэш пути: родитель + колсайт.
fn mix(parent: u64, loc: u32) -> u64 {
    let mut h = parent ^ (u64::from(loc).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^ (h >> 29)
}

struct Ctx<'a> {
    cap: &'a Capture,
    total: u64,
}

/// Worker нужны только числовые строки и принятая маска колсайтов.
/// Имена, тема и полный Capture не удерживаются задачей видимости.
#[derive(Clone, Debug)]
pub(crate) struct WorkerCtx {
    pub(crate) mask: Option<Arc<Vec<bool>>>,
}

impl TreeNodeCtx<WorkerCtx> for CallRow {
    fn cell(&self, _ctx: &WorkerCtx, _col: usize, out: &mut String) {
        // Подготовка flat не вызывает форматирование ячеек.
        out.clear();
    }

    fn compare(&self, _ctx: &WorkerCtx, other: &Self, col: usize) -> Ordering {
        compare_rows(self, other, col)
    }

    fn matches(&self, ctx: &WorkerCtx, _needle: &str) -> bool {
        ctx.mask.as_ref().is_none_or(|mask| {
            self.location
                .index()
                .and_then(|i| mask.get(i).copied())
                .unwrap_or(false)
        })
    }
}

fn compare_rows(a: &CallRow, b: &CallRow, col: usize) -> Ordering {
    match col {
        1 | 4 => a.total_ns.cmp(&b.total_ns),
        2 => a.self_ns.cmp(&b.self_ns),
        3 => a.count.cmp(&b.count),
        _ => Ordering::Equal,
    }
}

impl TreeNodeCtx<Ctx<'_>> for CallRow {
    fn cell(&self, ctx: &Ctx<'_>, col: usize, out: &mut String) {
        out.clear();
        match col {
            0 => out.push_str(
                ctx.cap
                    .location(self.location)
                    .map_or("?", |l| label_text(&l.name, &l.function)),
            ),
            1 => write_duration(out, self.total_ns),
            2 => write_duration(out, self.self_ns),
            3 => write_count(out, usize::try_from(self.count).unwrap_or(usize::MAX)),
            4 => {
                use std::fmt::Write as _;
                let pct = self.total_ns as f64 / ctx.total.max(1) as f64 * 100.0;
                let _ = write!(out, "{pct:.1}%");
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
        if col == 0 {
            out.clear();
            let name = ctx.cap.location(self.location).map_or("?", |location| {
                label_text(&location.name, &location.function)
            });
            crate::messages::text_preview(name, layout, out);
        } else {
            self.cell(ctx, col, out);
        }
    }

    fn compare(&self, _ctx: &Ctx<'_>, other: &Self, col: usize) -> Ordering {
        compare_rows(self, other, col)
    }

    fn hover_text(&self, ctx: &Ctx<'_>, col: usize) -> Option<String> {
        (col == 0).then(|| {
            let l = ctx.cap.location(self.location)?;
            Some(format!("{}\n{}:{}", l.name, l.file, l.line))
        })?
    }
}

fn columns(theme: &ProfTheme) -> Vec<ColumnDef> {
    let num = |s: &str| ColumnDef::new(s).fixed(80.0).align(Align::Right).mono(true);
    vec![
        ColumnDef::new(theme.strings.col_name.as_ref())
            .stretch(1.0)
            .min(160.0)
            .sortable(false),
        num(&theme.strings.col_total),
        num(&theme.strings.col_self),
        num(&theme.strings.col_count),
        num(&theme.strings.col_pct).fixed(64.0),
    ]
}

/// Только снимок управляющего состояния и проверенный импорт выполняются
/// в UI. Маска колсайтов проверяется каноническим DFS в worker, без
/// промежуточного линейного arena.mask_where в кадре.
fn prepare_visibility(ui: &Ui, cap: &Capture, st: &mut ProfState) {
    let active_search = !st.search_lower.is_empty();
    let mask_ready = st.search_mask_ready();
    let mask_revision = st.mask_rev;
    let mask = active_search.then(|| st.mask.clone());
    let tv = &mut st.tree;
    tv.state.set_prepared_visibility(true);
    tv.state
        .set_filter(if active_search { "search" } else { "" });
    tv.state.set_node_mask(None);
    if tv.snapshot.is_none() {
        tv.visibility_pending = false;
        tv.state.set_prepared_interactions_ready(false);
        return;
    }
    let current = tv
        .state
        .prepared_flat_is_current(&tv.arena, &tv.cols, tv.built, mask_revision);
    tv.state.set_prepared_interactions_ready(
        current && mask_ready && tv.pending.is_none() && !tv.deferred_query,
    );
    if current {
        tv.visibility_pending = false;
        return;
    }
    tv.visibility_pending = tv.visibility_error.is_none();
    if tv.retired.is_some() || !st.range_jobs.can_update_tree() {
        return;
    }
    let Some(snapshot) = &tv.snapshot else {
        return;
    };
    let request = tv
        .state
        .flat_request(&tv.arena, &tv.cols, tv.built, mask_revision);
    if !tv
        .flat_pending
        .as_ref()
        .is_some_and(|(_, old)| old.same_request(&request))
    {
        tv.flat_pending = None;
        tv.visibility_error = None;
        tv.visibility_pending = true;
        if let Some(garbage) = st.range_jobs.cancel_flat_take_ready() {
            if let Err(garbage) = st.range_jobs.retire_tree(ui.ctx(), garbage) {
                tv.retired = Some(garbage);
            }
            return;
        }
        let id = st.range_jobs.submit(
            ui.ctx(),
            cap,
            Slot::Flat,
            Task::Flat {
                snapshot: snapshot.clone(),
                request: request.clone(),
                ctx: WorkerCtx { mask },
            },
        );
        tv.flat_pending = Some((id, request));
    }
    let Some((id, _)) = &tv.flat_pending else {
        return;
    };
    let Some(output) = st.range_jobs.take(Slot::Flat, *id) else {
        return;
    };
    match output {
        Output::Flat(Ok(flat)) => {
            match tv
                .state
                .adopt_prepared_flat(&tv.arena, &tv.cols, tv.built, mask_revision, *flat)
            {
                Ok(retired) => {
                    tv.flat_pending = None;
                    tv.visibility_error = None;
                    tv.visibility_pending = false;
                    tv.has_visible = true;
                    tv.state.set_prepared_interactions_ready(
                        mask_ready && tv.pending.is_none() && !tv.deferred_query,
                    );
                    if let Err(retired) = st
                        .range_jobs
                        .retire_tree(ui.ctx(), Box::new(TreeGarbage::Flat(Box::new(retired))))
                    {
                        tv.retired = Some(retired);
                    }
                }
                Err(obsolete) => {
                    tv.flat_pending = None;
                    if let Err(retired) = st.range_jobs.retire_tree(
                        ui.ctx(),
                        Box::new(TreeGarbage::ObsoleteFlat([Some(Box::new(obsolete)), None])),
                    ) {
                        tv.retired = Some(retired);
                    }
                }
            }
        }
        Output::Flat(Err(error)) => {
            tv.visibility_error = Some(format!("tree visibility: {error:?}"));
            tv.visibility_pending = false;
        }
        Output::Failed(error) => {
            tv.visibility_error = Some(error);
            tv.visibility_pending = false;
        }
        _ => unreachable!("слот видимости дерева"),
    }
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
    let head_h = 24.0;
    let head = Rect::from_min_max(rect.min, egui::pos2(rect.right(), rect.top() + head_h));
    ui.painter().rect_filled(head, 0.0, theme.strip_bg);
    let busy = st.tree.status().0 || st.search_mask_pending();
    ui.scope_builder(
        UiBuilder::new().max_rect(head.shrink2(egui::vec2(6.0, 2.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                crate::flame::scope_switch(ui, theme, &mut st.tree_scope);
                ui.separator();
                let tv = &mut st.tree;
                ui.selectable_value(&mut tv.bottom_up, false, theme.strings.top_down.as_ref());
                ui.selectable_value(&mut tv.bottom_up, true, theme.strings.bottom_up.as_ref());
                ui.separator();
                crate::stats::thread_combo(ui, id.with("tree-thread"), cap, theme, &mut tv.thread);
                if let Some(error) = tv.error.as_ref().or(tv.visibility_error.as_ref()) {
                    ui.label(
                        egui::RichText::new(format!(
                            "{}: {error} · {}",
                            theme.strings.job_failed,
                            if tv.result_context.is_some() {
                                theme.strings.result_stale.as_ref()
                            } else {
                                ""
                            }
                        ))
                        .color(theme.msg_error),
                    );
                    if ui.button(theme.strings.recompute.as_ref()).clicked() {
                        tv.key = None;
                        tv.flat_pending = None;
                        tv.visibility_error = None;
                    }
                }
                if busy {
                    ui.separator();
                    ui.label(
                        egui::RichText::new(theme.strings.computing.as_ref())
                            .color(theme.text_weak),
                    );
                }
            });
        },
    );
    let body = Rect::from_min_max(egui::pos2(rect.left(), head.bottom()), rect.max);

    if st.tree.thread.is_some_and(|t| cap.lane(t).is_none()) {
        st.tree.thread = None;
    }
    let scope = window_or_selection(st.tree_scope);
    let range = st
        .scope_range(scope)
        .or_else(|| (scope == ViewScope::History).then(|| cap.time_range()));
    let key = range.map(|range| Key {
        generation: st.scope_gen(cap, scope),
        range,
        thread: st.tree.thread,
        bottom_up: st.tree.bottom_up,
        scope,
    });
    let throttle = f64::from(cfg.stats_throttle_ms) / 1000.0;
    let tv = &mut st.tree;
    if let Some(retired) = tv.retired.take()
        && let Err(retired) = st.range_jobs.retire_tree(ui.ctx(), retired)
    {
        tv.retired = Some(retired);
    }
    if scope == ViewScope::Selection && range.is_none() {
        tv.result_key = None;
        tv.result_context = None;
        tv.visibility_pending = false;
    }
    tv.deferred_query = tv.key != key;
    if tv.key != key && tv.retired.is_none() && st.range_jobs.can_update_tree() {
        let elapsed = st.now_time - tv.last;
        let urgent = match (tv.key, key) {
            (Some(a), Some(b)) => {
                a.thread != b.thread
                    || a.bottom_up != b.bottom_up
                    || a.scope != b.scope
                    || (scope == ViewScope::Selection && a.range != b.range)
            }
            _ => true,
        };
        // Допуск — `state::WAKE_SLACK` (дрожание таймера).
        if urgent || (tv.pending.is_none() && elapsed >= throttle - crate::state::WAKE_SLACK) {
            let garbage = st.range_jobs.cancel_tree_take_ready();
            tv.pending = None;
            if let Some(garbage) = garbage {
                if let Err(garbage) = st.range_jobs.retire_tree(ui.ctx(), garbage) {
                    tv.retired = Some(garbage);
                }
            } else {
                tv.pending_context = Some((
                    cap.generation(),
                    if scope == ViewScope::History {
                        None
                    } else {
                        range
                    },
                ));
                match key {
                    Some(k) => {
                        let task = Task::PreparedTree {
                            range: k.range,
                            thread: k.thread,
                            bottom_up: k.bottom_up,
                            toggled: Arc::new(tv.toggled.clone()),
                            // Маска колсайтов читается при подготовке flat,
                            // отдельная линейная маска узлов больше не нужна.
                            mask: None,
                        };
                        tv.pending = Some(st.range_jobs.submit(ui.ctx(), cap, Slot::Tree, task));
                    }
                    None => {
                        tv.result_context = None;
                        tv.result_key = None;
                        tv.pending_context = None;
                        // Без выделения старый результат скрыт, но не уничтожается
                        // линейным Drop в кадре; следующая арена вытеснит его в фоне.
                        tv.total_ns = 0;
                        tv.visibility_pending = false;
                        tv.built = tv.built.wrapping_add(1);
                        tv.synced = None;
                        st.debug.tree_rebuilds += 1;
                    }
                }
                tv.error = None;
                tv.key = key;
                tv.last = st.now_time;
                tv.deferred_query = false;
            }
        } else if tv.pending.is_none() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(
                    (throttle - elapsed).max(0.0),
                ));
        }
    }
    // Готовый вид принятой арены имеет приоритет перед её заменой.
    // Новое поколение поступает хоть каждый кадр: это не запрещает
    // подготовку stale числовой модели и не откладывает первый показ вечно.
    if tv.cols.is_empty() || tv.cols[0].name != theme.strings.col_name.as_ref() {
        tv.cols = columns(theme);
    }
    prepare_visibility(ui, cap, st);
    let tv = &mut st.tree;
    let first_visible_ready =
        tv.snapshot.is_none() || tv.has_visible || tv.visibility_error.is_some();
    // До замены snapshot отменяем его ожидающих читателей. Сам snapshot
    // ещё принадлежит tv, поэтому удаление pending не освобождает топологию.
    // Ready flat может быть большим: его Drop проходит общий retirement gate.
    if tv
        .pending
        .is_some_and(|id| st.range_jobs.has_ready(Slot::Tree, id))
        && first_visible_ready
        && tv.retired.is_none()
        && st.range_jobs.can_update_tree()
    {
        tv.flat_pending = None;
        if let Some(garbage) = st.range_jobs.cancel_flat_take_ready()
            && let Err(garbage) = st.range_jobs.retire_tree(ui.ctx(), garbage)
        {
            tv.retired = Some(garbage);
        }
    }
    if let Some(id) = tv.pending
        && first_visible_ready
        && tv.retired.is_none()
        && !st.range_jobs.busy(Slot::RetireTree)
        && let Some(output) = st.range_jobs.take(Slot::Tree, id)
    {
        tv.pending = None;
        match output {
            Output::PreparedTree(tree) => {
                tv.result_context = tv.pending_context.take();
                tv.result_key = tv.key;
                tv.error = None;
                let retired = tv.accept(*tree);
                if !retired.is_empty()
                    && let Err(retired) = st
                        .range_jobs
                        .retire_tree(ui.ctx(), TreeGarbage::arena(retired))
                {
                    tv.retired = Some(retired);
                }
                st.debug.tree_rebuilds += 1;
            }
            Output::Failed(error) => tv.error = Some(error),
            _ => unreachable!("слот дерева"),
        }
    }
    if scope == ViewScope::Selection && range.is_none() {
        ui.painter().text(
            body.center(),
            egui::Align2::CENTER_CENTER,
            theme.strings.no_selection.as_ref(),
            theme.font_ui.clone(),
            theme.text_weak,
        );
        return;
    }
    let tv = &mut st.tree;
    if tv.cols.is_empty() || tv.cols[0].name != theme.strings.col_name.as_ref() {
        tv.cols = columns(theme);
    }
    prepare_visibility(ui, cap, st);
    let tv = &mut st.tree;
    if tv.synced != Some(st.selected_location) {
        tv.synced = Some(st.selected_location);
        if let Some(&node) = st.selected_location.and_then(|l| tv.first_location.get(&l)) {
            tv.state.select(node);
            tv.state.scroll_to_node(node);
        } else {
            tv.state.clear_selection();
        }
    }
    let tcfg = TreeConfig {
        selection: Selection::Single,
        ..TreeConfig::default()
    };
    // Контекст читает только захват — арена и состояние берутся из `st`
    // напрямую, без временного выноса.
    let tv = &mut st.tree;
    let ctx = Ctx {
        cap,
        total: tv.total_ns,
    };
    let controls_before = tv
        .state
        .flat_request(&tv.arena, &tv.cols, tv.built, st.mask_rev);
    let events = ui
        .scope_builder(UiBuilder::new().max_rect(body), |ui| {
            virtual_tree_with(
                ui,
                id.with("call-tree"),
                &mut tv.arena,
                &ctx,
                &tv.cols,
                &tcfg,
                &theme.table,
                &mut tv.state,
            )
        })
        .inner;
    let arena = &tv.arena;
    if let Some(n) = events.toggled_expand
        && let Some(node) = arena.get(n)
    {
        let path = node.data().path;
        if !tv.toggled.remove(&path) {
            tv.toggled.insert(path);
        }
    }
    // Header и клавиатура могут изменить управление после снятия запроса.
    // Не ждём движения мыши, чтобы начать подготовку следующего flat.
    let controls_after = tv
        .state
        .flat_request(&tv.arena, &tv.cols, tv.built, st.mask_rev);
    if !controls_before.same_request(&controls_after) {
        tv.visibility_pending = true;
        ui.ctx().request_repaint();
    }
    let clicked = events
        .clicked
        .or(events.activated)
        .and_then(|n| arena.get(n))
        .map(|n| n.data().location);
    let double = events
        .double_clicked
        .and_then(|n| arena.get(n))
        .map(|n| n.data().location);
    if let Some(loc) = clicked {
        st.tree.synced = Some(Some(loc));
        st.pick_location(Some(loc), ev);
        ui.ctx().request_repaint();
    }
    if let Some(loc) = double {
        ev.go_to_source = source_link(cap, loc);
    }
}

#[cfg(test)]
mod pilot_tests {
    use super::*;

    #[test]
    fn changing_capture_cannot_starve_first_visible_tree() {
        use std::sync::Barrier;
        use std::time::{Duration, Instant};
        let p = prof_core::Profiler::manual();
        p.set_enabled(true);
        let loc = prof_core::intern(prof_core::Location::new(
            "stream-tree",
            file!(),
            line!(),
            "test",
        ));
        let append = |cap: &mut Capture| {
            {
                let _zone = p.zone_id(loc);
                p.advance(100);
            }
            cap.ingest(&p.sync());
        };
        let mut cap = Capture::new();
        append(&mut cap);
        let cfg = ProfConfig {
            live: false,
            animate: false,
            stats_throttle_ms: 0.0,
            ..ProfConfig::default()
        };
        let theme = ProfTheme::dark();
        let rig = egui_test_rig::Rig::new([1200.0, 800.0]);
        let mut state = ProfState::new();
        state.set_view(crate::ProfView::CallTree);
        state.set_tree_scope(ViewScope::History);
        let frame = |cap: &Capture, state: &mut ProfState| {
            rig.frame_dt(0.0, vec![], |ui| {
                let _ =
                    crate::widget::render(ui, Id::unique("stream-tree"), cap, &cfg, &theme, state);
            })
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            drop(frame(&cap, &mut state));
            if state.tree.has_visible && !state.analysis_busy() && state.analysis_quiescent() {
                break;
            }
            assert!(Instant::now() < deadline, "initial tree did not settle");
            std::thread::yield_now();
        }
        // Моделируем принятие следующей числовой арены до её первого flat.
        let mut tree = CallTree::default();
        cap.call_tree_into(
            &prof_core::TreeQuery {
                range: cap.time_range(),
                thread: None,
                include_open: true,
                now_ns: cap.last_event_ns(),
            },
            &mut tree,
        );
        let next = prepare_tree(tree, false, HashSet::new(), None, &|| true).unwrap();
        drop(state.tree.accept(next));
        let arena = state.tree.arena.instance_id();
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        state.range_jobs.submit(
            rig.ctx(),
            &Capture::new(),
            Slot::Stats,
            Task::Block {
                entered: entered.clone(),
                release: release.clone(),
            },
        );
        entered.wait();
        drop(frame(&cap, &mut state));
        let flat_id = state.tree.flat_pending.as_ref().unwrap().0;
        let mut preserved = true;
        for _ in 0..3 {
            append(&mut cap);
            drop(frame(&cap, &mut state));
            preserved &= state.tree.arena.instance_id() == arena
                && state
                    .tree
                    .flat_pending
                    .as_ref()
                    .is_some_and(|(id, _)| *id == flat_id);
        }
        // Освобождаем barrier до утверждений: RED не оставляет worker зависшим.
        release.wait();
        assert!(preserved, "new generations cancelled the first flat");
        let tree_id = state.tree.pending.unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            state.range_jobs.poll();
            if state.range_jobs.has_ready(Slot::Tree, tree_id)
                && state.range_jobs.has_ready(Slot::Flat, flat_id)
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "queued tree/flat did not complete"
            );
            std::thread::yield_now();
        }
        append(&mut cap);
        drop(frame(&cap, &mut state));
        assert_eq!(
            state.tree.arena.instance_id(),
            arena,
            "ready flat must be shown first"
        );
        assert!(state.tree.has_visible);
        assert!(state.tree.state.visible_len() > 0);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            append(&mut cap);
            drop(frame(&cap, &mut state));
            if state.tree.arena.instance_id() != arena && state.tree.has_visible {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "continuous capture starved tree replacement"
            );
            std::thread::yield_now();
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            drop(frame(&cap, &mut state));
            if !state.analysis_busy()
                && state.analysis_quiescent()
                && !state.analysis_pending(crate::ProfView::CallTree)
            {
                break;
            }
            assert!(Instant::now() < deadline, "paused stream did not settle");
            std::thread::yield_now();
        }
        assert!(!state.analysis_result_stale(crate::ProfView::CallTree, &cap));
    }

    #[test]
    fn visibility_worker_matches_node_mask_oracle_and_rejects_new_context() {
        let cols = columns(&ProfTheme::dark());
        for bottom_up in [false, true] {
            for filtered in [false, true] {
                let prepared =
                    prepare_tree(sample_tree(), bottom_up, HashSet::new(), None, &|| true).unwrap();
                let max = prepared
                    .first_location
                    .keys()
                    .filter_map(|location| location.index())
                    .max()
                    .unwrap();
                let mask = filtered.then(|| {
                    Arc::new(
                        (0..=max)
                            .map(|index| index.is_multiple_of(2))
                            .collect::<Vec<_>>(),
                    )
                });
                let mut oracle = TreeState::new();
                oracle.set_node_mask(mask.as_ref().map(|mask| {
                    prepared.arena.mask_where(|_, row| {
                        row.location
                            .index()
                            .and_then(|index| mask.get(index).copied())
                            .unwrap_or(false)
                    })
                }));
                let expected =
                    oracle.filtered_len_with(&prepared.arena, &WorkerCtx { mask: None }, &cols);
                let mut state = TreeState::new();
                state.set_prepared_visibility(true);
                state.set_filter(if filtered { "search" } else { "" });
                let request = state.flat_request(&prepared.arena, &cols, 7, 11);
                let snapshot = prepared.snapshot.as_ref().unwrap();
                let flat = snapshot
                    .prepare_flat(&request, &WorkerCtx { mask }, || true)
                    .unwrap();
                assert_eq!(flat.len(), expected);
                let stale = snapshot
                    .prepare_flat(&request, &WorkerCtx { mask: None }, || true)
                    .unwrap();
                drop(
                    state
                        .adopt_prepared_flat(&prepared.arena, &cols, 7, 11, flat)
                        .unwrap(),
                );
                assert!(state.prepared_flat_is_current(&prepared.arena, &cols, 7, 11));
                assert!(!state.prepared_flat_is_current(&prepared.arena, &cols, 7, 12));
                assert!(
                    state
                        .adopt_prepared_flat(&prepared.arena, &cols, 7, 12, stale)
                        .is_err()
                );
                // Иной ctx не запускает новый DFS в opt-in режиме.
                assert_eq!(
                    state.filtered_len_with(
                        &prepared.arena,
                        &WorkerCtx {
                            mask: Some(Arc::new(vec![false; max + 1]))
                        },
                        &cols,
                    ),
                    expected
                );
                assert!(
                    snapshot
                        .prepare_flat(&request, &WorkerCtx { mask: None }, || false)
                        .is_err()
                );
            }
        }
    }

    fn sample_tree() -> CallTree {
        let cap =
            prof_core::analysis::synth::synth_capture(&prof_core::analysis::synth::SynthConfig {
                frames: 8,
                workers: 2,
                memory: false,
                ..Default::default()
            });
        let mut tree = CallTree::default();
        cap.call_tree_into(
            &prof_core::TreeQuery {
                range: cap.time_range(),
                thread: None,
                include_open: true,
                now_ns: cap.last_event_ns(),
            },
            &mut tree,
        );
        tree
    }

    #[test]
    fn deferred_scope_and_missing_selection_resume_latest_without_mouse() {
        use std::sync::Barrier;
        let cap =
            prof_core::analysis::synth::synth_capture(&prof_core::analysis::synth::SynthConfig {
                frames: 8,
                workers: 1,
                memory: false,
                ..Default::default()
            });
        let cfg = ProfConfig {
            live: false,
            animate: false,
            ..Default::default()
        };
        let theme = ProfTheme::dark();
        let rig = egui_test_rig::Rig::new([1200.0, 800.0]);
        let mut state = ProfState::new();
        state.set_view(crate::ProfView::CallTree);
        let frame = |state: &mut ProfState| {
            rig.frame_dt(0.0, vec![], |ui| {
                let _ = crate::widget::render(
                    ui,
                    Id::unique("deferred-tree"),
                    &cap,
                    &cfg,
                    &theme,
                    state,
                );
            })
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let _ = frame(&mut state);
            if state.tree.result_context.is_some()
                && !state.analysis_busy()
                && state.analysis_quiescent()
            {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        state.range_jobs.submit(
            &egui::Context::default(),
            &Capture::new(),
            Slot::RetireTree,
            Task::Block {
                entered: entered.clone(),
                release: release.clone(),
            },
        );
        entered.wait();
        state.set_tree_scope(ViewScope::Selection);
        state.selection = None;
        let no_selection = frame(&mut state);
        let hidden = no_selection.has_text(theme.strings.no_selection.as_ref());
        let context_cleared = state
            .analysis_result_context(crate::ProfView::CallTree)
            .is_none();
        let deferred = state.analysis_pending(crate::ProfView::CallTree);
        // Промежуточный пользовательский scope не должен стать последним запросом.
        state.set_tree_scope(ViewScope::Window);
        let _ = frame(&mut state);
        state.set_tree_scope(ViewScope::History);
        state.tree.bottom_up = true;
        for _ in 0..3 {
            let _ = frame(&mut state);
        }
        let latest_deferred =
            state.tree.deferred_query && state.analysis_pending(crate::ProfView::CallTree);
        release.wait();
        assert!(hidden && context_cleared && deferred && latest_deferred);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let _ = frame(&mut state);
            if !state.analysis_busy() && state.analysis_quiescent() && !state.tree.deferred_query {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "completion wake resumes deferred query"
            );
            std::thread::yield_now();
        }
        let accepted = state.tree.result_key.unwrap();
        assert_eq!(accepted.scope, ViewScope::History);
        assert!(accepted.bottom_up);
        assert_eq!(
            state.analysis_result_context(crate::ProfView::CallTree),
            Some((cap.generation(), None))
        );
        assert!(!state.analysis_result_stale(crate::ProfView::CallTree, &cap));
    }

    #[test]
    fn prepared_orientations_preserve_core_rows_paths_filters_and_first_selection() {
        for bottom_up in [false, true] {
            let top = sample_tree();
            let mut oriented = CallTree::default();
            let tree = if bottom_up {
                oriented.build_bottom_up(&top);
                &oriented
            } else {
                &top
            };
            let mut expected = Vec::new();
            let mut stack = tree
                .roots()
                .iter()
                .rev()
                .map(|&i| (i, 0))
                .collect::<Vec<_>>();
            while let Some((i, parent_path)) = stack.pop() {
                let node = tree.node(i).unwrap();
                let path = mix(parent_path, node.location.raw());
                expected.push((node.location, node.count, node.total_ns, node.self_ns, path));
                for &child in tree.children(i).iter().rev() {
                    stack.push((child, path));
                }
            }
            let expected_total = tree.total_ns();
            let mask = Arc::new(vec![true; 100_000]);
            let prepared =
                prepare_tree(top, bottom_up, HashSet::new(), Some((42, mask)), &|| true).unwrap();
            assert_eq!(prepared.total_ns, expected_total);
            let mut actual = Vec::new();
            let mut stack = prepared
                .arena
                .roots()
                .iter()
                .rev()
                .copied()
                .collect::<Vec<_>>();
            while let Some(id) = stack.pop() {
                let node = prepared.arena.get(id).unwrap();
                let row = node.data();
                actual.push((row.location, row.count, row.total_ns, row.self_ns, row.path));
                for &child in node.children().iter().rev() {
                    stack.push(child);
                }
            }
            assert_eq!(
                actual, expected,
                "порядок, пути и счётчики совпадают с core"
            );
            let (rev, node_mask) = prepared.mask.as_ref().unwrap();
            assert_eq!(*rev, 42);
            assert!(node_mask.iter().all(|hit| *hit));
            for (location, ..) in &expected {
                let first = expected.iter().position(|row| row.0 == *location).unwrap();
                let id = prepared.first_location[location];
                assert_eq!(
                    prepared.arena.get(id).unwrap().data().path,
                    expected[first].4
                );
            }
        }
        assert!(prepare_tree(sample_tree(), false, HashSet::new(), None, &|| false).is_none());
    }

    #[test]
    fn accept_preserves_expansion_changed_during_work_and_all_colliding_paths() {
        let mut prepared =
            prepare_tree(sample_tree(), false, HashSet::new(), None, &|| true).unwrap();
        let roots = prepared.arena.roots().to_vec();
        assert!(roots.len() >= 2);
        // Моделируем коллизию хэша: не теряем второй узел в path-index.
        let path = 777;
        prepared.path_nodes.insert(
            path,
            PathBucket::Collision(vec![(roots[0], true), (roots[1], true)]),
        );
        let mut view = TreeView::default();
        view.toggled.insert(path);
        drop(view.accept(prepared));
        assert!(!view.arena.get(roots[0]).unwrap().expanded());
        assert!(!view.arena.get(roots[1]).unwrap().expanded());
        let tree = sample_tree();
        let original = prepare_tree(tree, false, view.toggled.clone(), None, &|| true).unwrap();
        let path = original
            .arena
            .get(original.arena.roots()[0])
            .unwrap()
            .data()
            .path;
        view.toggled.insert(path);
        drop(view.accept(original));
        let root = view.arena.roots()[0];
        assert!(
            !view.arena.get(root).unwrap().expanded(),
            "поздний ответ не отменяет новый collapse"
        );
    }

    #[test]
    #[ignore = "замер query и postprocessing: --release --ignored --nocapture"]
    fn tree_postprocessing_pilot() {
        for (unique, nested) in [(64u32, false), (25_000, false), (25_000, true)] {
            let p = prof_core::Profiler::manual();
            p.set_enabled(true);
            let mut cap = Capture::new();
            let mut parent = None;
            for i in 0..unique {
                let id =
                    prof_core::intern(prof_core::Location::new("tree pilot", file!(), i, "pilot"));
                if nested && i.is_multiple_of(2) {
                    parent = Some(p.zone_id(id));
                    p.advance(10);
                } else {
                    {
                        let _zone = p.zone_id(id);
                        p.advance(10);
                    }
                    drop(parent.take());
                }
                if i.is_multiple_of(256) {
                    cap.ingest(&p.sync());
                }
            }
            drop(parent);
            cap.ingest(&p.sync());
            let query = prof_core::TreeQuery {
                range: cap.time_range(),
                thread: None,
                include_open: true,
                now_ns: cap.last_event_ns(),
            };
            for bottom_up in [false, true] {
                let t = std::time::Instant::now();
                let mut top = CallTree::default();
                cap.call_tree_into(&query, &mut top);
                let query_time = t.elapsed();
                let t = std::time::Instant::now();
                let prepared =
                    prepare_tree(top, bottom_up, HashSet::new(), None, &|| true).unwrap();
                let prepare_time = t.elapsed();
                let nodes = prepared.arena.len();
                let mut view = TreeView::default();
                let t = std::time::Instant::now();
                let retired = view.accept(prepared);
                let accept_initial = t.elapsed();
                drop(retired);
                let mut top = CallTree::default();
                cap.call_tree_into(&query, &mut top);
                let next = prepare_tree(top, bottom_up, HashSet::new(), None, &|| true).unwrap();
                let t = std::time::Instant::now();
                let retired = view.accept(next);
                eprintln!(
                    "tree-pilot unique={unique} nested={nested} bottom_up={bottom_up} query={query_time:?} prepare_bg={prepare_time:?} ui_accept_initial={accept_initial:?} ui_accept_replace={:?} arena={nodes}",
                    t.elapsed(),
                );
                drop(retired);
                let locations = cap.locations().len();
                let mut longest_mask = std::time::Duration::ZERO;
                let mut longest_filter = std::time::Duration::ZERO;
                let rig = egui_test_rig::Rig::new([1200.0, 800.0]);
                let columns = columns(&ProfTheme::dark());
                // Шрифты, атлас и первоначальная геометрия — до замера фильтра.
                for _ in 0..3 {
                    let _ = rig.frame_dt(0.0, vec![], |ui| {
                        let _ = virtual_tree_with(
                            ui,
                            Id::unique("mask-pilot"),
                            &mut view.arena,
                            &Ctx {
                                cap: &cap,
                                total: view.total_ns,
                            },
                            &columns,
                            &TreeConfig::default(),
                            &ProfTheme::dark().table,
                            &mut view.state,
                        );
                    });
                }
                for rev in 0..8usize {
                    let mask = (0..locations)
                        .map(|i| (i + rev).is_multiple_of(3))
                        .collect::<Vec<_>>();
                    let t = std::time::Instant::now();
                    let node_mask = view.arena.mask_where(|_, row| {
                        row.location
                            .index()
                            .and_then(|i| mask.get(i).copied())
                            .unwrap_or(false)
                    });
                    longest_mask = longest_mask.max(t.elapsed());
                    view.state.set_node_mask(Some(node_mask));
                    let t = std::time::Instant::now();
                    let _ = rig.frame_dt(0.0, vec![], |ui| {
                        let _ = virtual_tree_with(
                            ui,
                            Id::unique("mask-pilot"),
                            &mut view.arena,
                            &Ctx {
                                cap: &cap,
                                total: view.total_ns,
                            },
                            &columns,
                            &TreeConfig::default(),
                            &ProfTheme::dark().table,
                            &mut view.state,
                        );
                    });
                    longest_filter = longest_filter.max(t.elapsed());
                }
                // Маска и арена неизменны: повторные кадры должны использовать кэш видимости.
                let mut longest_unchanged = std::time::Duration::ZERO;
                for _ in 0..8 {
                    let t = std::time::Instant::now();
                    let _ = rig.frame_dt(0.0, vec![], |ui| {
                        let _ = virtual_tree_with(
                            ui,
                            Id::unique("mask-pilot"),
                            &mut view.arena,
                            &Ctx {
                                cap: &cap,
                                total: view.total_ns,
                            },
                            &columns,
                            &TreeConfig::default(),
                            &ProfTheme::dark().table,
                            &mut view.state,
                        );
                    });
                    longest_unchanged = longest_unchanged.max(t.elapsed());
                }
                eprintln!(
                    "tree-mask-pilot nodes={nodes} mask_build_max={longest_mask:?} rig_changed_filtered_frame_max={longest_filter:?} rig_unchanged_filtered_frame_max={longest_unchanged:?}"
                );
                assert!(view.arena.len() >= usize::try_from(unique).unwrap());
            }
        }
    }
}
