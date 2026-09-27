//! Дерево вызовов окна на `egui-vtree`: сверху вниз (`CallTree`
//! prof-core) или снизу вверх (`CallTree::build_bottom_up`). Арена
//! пересобирается только при смене ключа `(поколение, окно, поток,
//! направление)` и не чаще `ProfConfig::stats_throttle_ms`; раскрытие
//! узлов переживает пересборку — оно хранится по хэшу пути колсайтов.

use std::cmp::Ordering;
use std::collections::HashSet;

use egui::{Id, Rect, Ui, UiBuilder};
use egui_vtree::{
    Align, ColumnDef, NodeId, Selection, TreeArena, TreeConfig, TreeNodeCtx, TreeState,
    virtual_tree_with,
};
use prof_core::{CallTree, Capture, LocationId, NO_NODE, TimeRange, TreeQuery};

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
    top: CallTree,
    bottom: CallTree,
    arena: TreeArena<CallRow>,
    /// Узлы арены в порядке сборки (поиск узла колсайта для синхронизации).
    ids: Vec<(NodeId, LocationId)>,
    stack: Vec<(u32, Option<NodeId>, u64)>,
    key: Option<Key>,
    /// Дерево выделения в фоне (id задачи).
    pending: Option<u64>,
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
    /// `(built, mask_rev)`, по которому собрана маска узлов; `None` — без
    /// маски (пустой поиск).
    mask_key: Option<(u64, u64)>,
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
    pub fn invalidate(&mut self) {
        self.key = None;
        self.pending = None;
        self.last = f64::NEG_INFINITY;
        self.synced = None;
    }

    /// Готово дерево сверху вниз `top`: снизу вверх (если нужно) и арена.
    fn finish_rebuild(&mut self) {
        if self.bottom_up {
            self.bottom.build_bottom_up(&self.top);
        }
        self.rebuild();
        self.synced = None;
    }

    fn rebuild(&mut self) {
        self.built = self.built.wrapping_add(1);
        let tree = if self.bottom_up {
            &self.bottom
        } else {
            &self.top
        };
        self.arena.clear();
        self.ids.clear();
        self.stack.clear();
        self.total_ns = tree.total_ns();
        for &r in tree.roots().iter().rev() {
            self.stack.push((r, None, 0));
        }
        while let Some((i, parent, parent_path)) = self.stack.pop() {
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
                None => self.arena.add_root(row),
                Some(p) => match self.arena.add_child(p, row) {
                    Some(id) => id,
                    None => continue,
                },
            };
            let default_open = n.parent == NO_NODE;
            let open = default_open != self.toggled.contains(&path);
            let children = tree.children(i);
            if !children.is_empty() {
                let _ = self.arena.set_expandable(id, true);
                let _ = self.arena.set_expanded(id, open);
            }
            self.ids.push((id, n.location));
            for &c in children.iter().rev() {
                self.stack.push((c, Some(id), path));
            }
        }
    }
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

    fn compare(&self, _ctx: &Ctx<'_>, other: &Self, col: usize) -> Ordering {
        match col {
            1 | 4 => self.total_ns.cmp(&other.total_ns),
            2 => self.self_ns.cmp(&other.self_ns),
            3 => self.count.cmp(&other.count),
            _ => Ordering::Equal,
        }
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
    let busy = st.range_jobs.busy(Slot::Tree) && st.tree.pending.is_some();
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
    let range = st.scope_range(scope);
    let key = range.map(|range| Key {
        generation: st.scope_gen(cap, scope),
        range,
        thread: st.tree.thread,
        bottom_up: st.tree.bottom_up,
        scope,
    });
    let throttle = f64::from(cfg.stats_throttle_ms) / 1000.0;
    let tv = &mut st.tree;
    if tv.key != key {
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
        // Допуск — кадр (см. `ProfState::wake_slack`).
        if urgent || elapsed >= throttle - st.wake_slack {
            tv.pending = None;
            match key {
                Some(k) if scope == ViewScope::Selection => {
                    // Выделение — в фоне; дерево прежнее до результата.
                    let task = Task::Tree {
                        range: k.range,
                        thread: k.thread,
                    };
                    tv.pending = Some(st.range_jobs.submit(ui.ctx(), cap, Slot::Tree, task));
                }
                Some(k) => {
                    let q = TreeQuery {
                        range: k.range,
                        thread: k.thread,
                        include_open: true,
                        now_ns: cap.end_ns(),
                    };
                    cap.call_tree_into(&q, &mut tv.top);
                    tv.finish_rebuild();
                    st.debug.tree_rebuilds += 1;
                }
                None => {
                    tv.top = CallTree::default();
                    tv.finish_rebuild();
                    st.debug.tree_rebuilds += 1;
                }
            }
            tv.key = key;
            tv.last = st.now_time;
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(
                    (throttle - elapsed).max(0.0),
                ));
        }
    }
    if let Some(id) = tv.pending
        && let Some(Output::Tree(tree)) = st.range_jobs.take(Slot::Tree, id)
    {
        tv.top = tree;
        tv.pending = None;
        tv.finish_rebuild();
        st.debug.tree_rebuilds += 1;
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
    // Поиск: маска узлов из маски колсайтов (предков совпадений оставляет
    // vtree). Пересобирается при новой арене или новой маске поиска
    // (`mask_rev` растёт и с приходом новых колсайтов).
    let mask_key = (!st.search_lower.is_empty()).then_some((st.tree.built, st.mask_rev));
    if st.tree.mask_key != mask_key {
        let mask = mask_key.map(|_| st.tree.arena.mask_where(|_, r| st.matches(r.location)));
        st.tree.state.set_node_mask(mask);
        st.tree.mask_key = mask_key;
    }
    let tv = &mut st.tree;
    if tv.synced != Some(st.selected_location) {
        tv.synced = Some(st.selected_location);
        if let Some(&(node, _)) = st
            .selected_location
            .and_then(|l| tv.ids.iter().find(|(_, loc)| *loc == l))
        {
            tv.state.select(node);
            tv.state.scroll_to(node);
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
