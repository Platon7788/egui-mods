//! Проверенный opt-in worker путь; импорт не вызывает DFS или пользовательские методы.
use crate::flags::Flags;
use crate::state::FlatCache;
use crate::{ColumnDef, TreeArena, TreeNodeCtx, TreeState};
use std::sync::Arc;

/// Ошибка подготовки: отмена или снимок другой топологии/данных.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrepareFlatError {
    Cancelled,
    StaleSnapshot,
}

#[derive(Clone, Debug)]
pub(crate) struct RequestKey {
    arena: u64,
    topology: u64,
    data: u64,
    expansion: u64,
    filter: Arc<str>,
    mask: Option<Arc<[bool]>>,
    sort: Option<(usize, bool)>,
    external: bool,
    collapse: u64,
    view: u64,
    source: u64,
    context: u64,
}
impl RequestKey {
    fn same(&self, b: &Self) -> bool {
        self.arena == b.arena
            && self.topology == b.topology
            && self.data == b.data
            && self.expansion == b.expansion
            && (Arc::ptr_eq(&self.filter, &b.filter) || self.filter == b.filter)
            && egui_mods_core::mask::same_mask(self.mask.as_ref(), b.mask.as_ref())
            && self.sort == b.sort
            && self.external == b.external
            && self.collapse == b.collapse
            && self.view == b.view
            && self.source == b.source
            && self.context == b.context
    }
}

/// Закрытый запрос: Arc маски и флагов, без клона арены или множества узлов.
/// Source/context — точные ревизии потребителя, не адреса и не lossy hash.
#[derive(Clone, Debug)]
pub struct FlatRequest {
    key: RequestKey,
    expanded: Flags,
    collapsed: Flags,
}
impl FlatRequest {
    /// Проверка совпадения запроса без обхода узлов/маски.
    pub fn same_request(&self, other: &Self) -> bool {
        self.key.same(&other.key)
    }
}

/// Снимок топологии и данных; копируется одна Arc. Создание исходного снимка O(N).
/// T/ctx с interior mutability не должны меняться во время задачи. Владелец
/// меняет data/context revision перед публикацией новой семантики.
#[derive(Debug)]
pub struct PreparedTree<T> {
    arena: Arc<TreeArena<T>>,
}
impl<T> Clone for PreparedTree<T> {
    fn clone(&self) -> Self {
        Self {
            arena: self.arena.clone(),
        }
    }
}
impl<T> PreparedTree<T> {
    pub(crate) fn from_arena(arena: TreeArena<T>) -> Self {
        Self {
            arena: Arc::new(arena),
        }
    }
    /// В worker: канонический DFS; отмена между узлами и фазами. Одна
    /// сортировка братьев не прерывается внутри std::sort_by.
    pub fn prepare_flat<C: ?Sized>(
        &self,
        request: &FlatRequest,
        ctx: &C,
        mut current: impl FnMut() -> bool,
    ) -> Result<PreparedFlat, PrepareFlatError>
    where
        T: TreeNodeCtx<C>,
    {
        if !current() {
            return Err(PrepareFlatError::Cancelled);
        }
        let k = &request.key;
        if self.arena.instance_id() != k.arena
            || self.arena.topology_version() != k.topology
            || self.arena.data_version() != k.data
        {
            return Err(PrepareFlatError::StaleSnapshot);
        }
        let mut flat = FlatCache::default();
        let sort = if k.external { None } else { k.sort };
        let ok = if k.filter.is_empty() && k.mask.is_none() {
            flat.rebuild_plain(
                &self.arena,
                ctx,
                sort,
                Some(&request.expanded),
                &mut current,
            )
        } else {
            flat.rebuild_filtered(
                &self.arena,
                ctx,
                &k.filter,
                k.mask.as_deref(),
                sort,
                &request.collapsed,
                false,
                &mut current,
            )
        };
        if !ok {
            return Err(PrepareFlatError::Cancelled);
        }
        Ok(PreparedFlat {
            inner: Box::new(PreparedData {
                key: k.clone(),
                flat,
            }),
        })
    }
}
/// Только worker-конструктор создаёт этот результат; поля закрыты.
#[derive(Debug)]
pub struct PreparedFlat {
    inner: Box<PreparedData>,
}
#[derive(Debug)]
struct PreparedData {
    key: RequestKey,
    flat: FlatCache,
}
impl PreparedFlat {
    /// Число подготовленных строк.
    #[must_use]
    pub fn len(&self) -> usize {
        self.inner.flat.rows.len()
    }
    /// Подготовлен пустой вид.
    pub fn is_empty(&self) -> bool {
        self.inner.flat.rows.is_empty()
    }
}
/// Весь прежний кэш, scratch и ключ для освобождения в bounded worker очереди.
/// Drop может быть O(N); владелец не должен выполнять его в интерактивном кадре.
#[derive(Debug)]
pub struct RetiredFlat {
    _flat: FlatCache,
    _key: Option<RequestKey>,
}

impl TreeState {
    /// Opt-in: во время ожидания сохраняет последний принятый плоский вид;
    /// новый экземпляр арены показывает пустой вид, пока нет валидного результата.
    /// Синхронный DFS не вызывается. Pending/stale подпись рисует потребитель.
    pub fn set_prepared_visibility(&mut self, enabled: bool) {
        self.prepared_visibility = enabled;
    }
    /// Снять запрос той же арены: filter/flags/mask — только Arc.
    /// Cold rebind может очистить O(выделения/текста draft); это не steady path.
    pub fn flat_request<T>(
        &mut self,
        arena: &TreeArena<T>,
        cols: &[ColumnDef],
        source_revision: u64,
        context_revision: u64,
    ) -> FlatRequest {
        // Та же identity-политика, что перед paint: новый экземпляр не получает
        // collapse/selection старой арены, даже если slot/generation совпали.
        // Прерванный редактор сохраняется как draft для события следующего widget.
        self.bind_instance(arena.instance_id());
        self.sort = self.sort.filter(|&(c, _)| c < cols.len());
        self.capture_flat_request(arena, cols, source_revision, context_revision)
    }
    fn capture_flat_request<T>(
        &self,
        arena: &TreeArena<T>,
        cols: &[ColumnDef],
        source_revision: u64,
        context_revision: u64,
    ) -> FlatRequest {
        let sort = self.sort.filter(|&(c, _)| c < cols.len());
        let external = sort.is_some_and(|(c, _)| cols[c].sort_external);
        FlatRequest {
            key: RequestKey {
                arena: arena.instance_id(),
                topology: arena.topology_version(),
                data: arena.data_version(),
                expansion: arena.expansion_revision,
                filter: self.filter.clone(),
                mask: self.node_mask.clone(),
                sort,
                external,
                collapse: self.filter_collapsed_gen,
                view: self.view_revision,
                source: source_revision,
                context: context_revision,
            },
            expanded: arena.expanded_flags.clone(),
            collapsed: self.filter_collapsed.clone(),
        }
    }
    /// Принят ли точный текущий запрос? Сравнение маски по Arc, не по содержимому.
    pub fn prepared_flat_is_current<T>(
        &self,
        arena: &TreeArena<T>,
        cols: &[ColumnDef],
        source_revision: u64,
        context_revision: u64,
    ) -> bool {
        if !self.prepared_cache_valid || self.bound_arena != Some(arena.instance_id()) {
            return false;
        }
        let req = self.capture_flat_request(arena, cols, source_revision, context_revision);
        self.prepared_key.as_ref().is_some_and(|k| k.same(&req.key))
    }
    /// Импорт только точного результата; ошибка возвращает входной owner.
    /// Старый owner всегда возвращается, включая scratch/Arc ключа; selection,
    /// scroll/editor сохраняются. Никакого скрытого большого Drop или DFS.
    pub fn adopt_prepared_flat<T>(
        &mut self,
        arena: &TreeArena<T>,
        cols: &[ColumnDef],
        source_revision: u64,
        context_revision: u64,
        result: PreparedFlat,
    ) -> Result<RetiredFlat, PreparedFlat> {
        let req = self.flat_request(arena, cols, source_revision, context_revision);
        if !result.inner.key.same(&req.key) {
            return Err(result);
        }
        let PreparedData {
            key: incoming_key,
            mut flat,
        } = *result.inner;
        flat.generation = self.flat.generation.wrapping_add(1);
        flat.taken = false;
        let old = std::mem::replace(&mut self.flat, flat);
        let key = self.prepared_key.replace(incoming_key);
        self.cursor_disp = None;
        self.prepared_cache_valid = true;
        Ok(RetiredFlat {
            _flat: old,
            _key: key,
        })
    }
    /// Caller guard для ещё не отражённых в generic controls pending mask/source/context.
    /// false запрещает действия над строками, но сохраняет paint/wheel/scrollbar.
    /// Default true; собственные generic stale keys проверяются независимо после header.
    /// Как `TableState::set_prepared_interactions_ready`, но у дерева гейт
    /// действует только при `set_prepared_visibility(true)` (у таблицы — после
    /// `set_accepted_external_sort`): механизмы принятого порядка у них разные.
    pub fn set_prepared_interactions_ready(&mut self, ready: bool) {
        self.prepared_actions_blocked = !ready;
    }
    pub(crate) fn prepared_actions_ready<T>(
        &self,
        arena: &TreeArena<T>,
        cols: &[ColumnDef],
    ) -> bool {
        if !self.prepared_visibility {
            return true;
        }
        if self.prepared_actions_blocked {
            return false;
        }
        let Some(k) = self.prepared_key.as_ref() else {
            return false;
        };
        self.prepared_flat_is_current(arena, cols, k.source, k.context)
    }
    pub(crate) fn prepared_rows_renderable<T>(&self, arena: &TreeArena<T>) -> bool {
        !self.prepared_visibility
            || (self.prepared_cache_valid
                && self
                    .prepared_key
                    .as_ref()
                    .is_some_and(|k| k.arena == arena.instance_id()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NodeId, TreeNode};
    use std::collections::HashSet;
    use std::time::Instant;
    #[derive(Clone, Debug)]
    struct Item(usize);
    impl TreeNode for Item {
        fn cell(&self, _: usize, out: &mut String) {
            out.clear();
        }
        fn cell_editable(&self, _: usize) -> bool {
            true
        }
        fn matches(&self, q: &str) -> bool {
            match q {
                "all" => true,
                "third" => self.0.is_multiple_of(3),
                "leaf" => self.0 == 99_999,
                _ => false,
            }
        }
        fn compare(&self, b: &Self, _: usize) -> std::cmp::Ordering {
            (self.0 % 7).cmp(&(b.0 % 7))
        }
    }
    fn model(n: usize, shape: usize) -> (TreeArena<Item>, Vec<NodeId>) {
        let mut a = TreeArena::new();
        let mut ids = Vec::with_capacity(n);
        for i in 0..n {
            let id = match (shape, i) {
                (1, i) if i % 10 != 0 => a.add_child(ids[i / 10 * 10], Item(i)).unwrap(),
                (2, i) if i > 0 => a.add_child(ids[i - 1], Item(i)).unwrap(),
                _ => a.add_root(Item(i)),
            };
            let _ = a.set_expanded(id, true);
            ids.push(id);
        }
        (a, ids)
    }
    // Независимый oracle: сначала set оставленных предков, затем DFS.
    fn oracle(a: &TreeArena<Item>, s: &TreeState) -> Vec<(NodeId, usize, bool, bool)> {
        let filtering = !s.filter.is_empty() || s.node_mask.is_some();
        let mut keep = HashSet::new();
        let mut visit = a.roots().to_vec();
        while let Some(id) = visit.pop() {
            let n = a.get(id).unwrap();
            visit.extend(n.children());
            if filtering
                && s.node_mask
                    .as_ref()
                    .is_none_or(|m| m.get(id.slot()).copied().unwrap_or(false))
                && (s.filter.is_empty() || TreeNode::matches(n.data(), &s.filter))
            {
                let mut p = Some(id);
                while let Some(id) = p {
                    if !keep.insert(id) {
                        break;
                    }
                    p = a.get(id).unwrap().parent();
                }
            }
        }
        let sorted = |ids: &[NodeId]| {
            let mut ids: Vec<_> = ids
                .iter()
                .copied()
                .filter(|id| !filtering || keep.contains(id))
                .collect();
            if let Some((col, asc)) = s.sort {
                ids.sort_by(|x, y| {
                    TreeNode::compare_dir(
                        a.get(*x).unwrap().data(),
                        a.get(*y).unwrap().data(),
                        col,
                        asc,
                    )
                });
            }
            ids
        };
        let mut todo: Vec<_> = sorted(a.roots())
            .into_iter()
            .rev()
            .map(|id| (id, 0))
            .collect();
        let mut rows = Vec::new();
        while let Some((id, d)) = todo.pop() {
            let n = a.get(id).unwrap();
            let expandable = if filtering {
                n.expandable || n.children().iter().any(|c| keep.contains(c))
            } else {
                n.expandable()
            };
            let expanded = if filtering {
                expandable && !n.children().is_empty() && !s.filter_collapsed.contains(&id)
            } else {
                n.expanded()
            };
            rows.push((id, d, expandable, expanded));
            if expanded {
                todo.extend(sorted(n.children()).into_iter().rev().map(|id| (id, d + 1)));
            }
        }
        rows
    }
    fn rows(flat: &PreparedFlat) -> Vec<(NodeId, usize, bool, bool)> {
        flat.inner
            .flat
            .rows
            .iter()
            .map(|r| (r.node, r.depth, r.expandable, r.expanded))
            .collect()
    }
    #[test]
    fn worker_matches_independent_oracle_plain_masks_filter_collapse_and_stable_sort() {
        let cols = [ColumnDef::new("x")];
        for shape in 0..3 {
            let (a, ids) = model(1024, shape);
            let snap = a.prepared_snapshot();
            for q in ["", "none", "all", "third"] {
                for sorted in [false, true] {
                    let mut s = TreeState::new();
                    s.set_filter(q);
                    if sorted {
                        s.set_sort(Some((0, true)));
                    }
                    if !q.is_empty() {
                        s.toggle_filter_collapse(ids[0]);
                    }
                    let req = s.flat_request(&a, &cols, 10, 20);
                    let flat = snap.prepare_flat(&req, &(), || true).unwrap();
                    assert_eq!(rows(&flat), oracle(&a, &s));
                }
            }
            let mut s = TreeState::new();
            s.set_node_mask(Some(a.mask_where(|_, v| v.0.is_multiple_of(3))));
            let flat = snap
                .prepare_flat(&s.flat_request(&a, &cols, 10, 20), &(), || true)
                .unwrap();
            assert_eq!(rows(&flat), oracle(&a, &s));
        }
    }
    #[test]
    fn stale_arena_data_topology_expansion_mask_sort_collapse_source_context_are_refused() {
        let cols = [ColumnDef::new("x")];
        for case in 0..10 {
            let (mut a, ids) = model(20, 1);
            let snap = a.prepared_snapshot();
            let mut s = TreeState::new();
            s.set_filter("all");
            let req = s.flat_request(&a, &cols, 1, 2);
            let flat = snap.prepare_flat(&req, &(), || true).unwrap();
            let mut source = 1;
            let mut context = 2;
            let mut cols = cols.clone();
            match case {
                0 => a = a.clone(),
                1 => {
                    a.update_data(ids[0], |n| n.0 += 1);
                }
                2 => {
                    a.add_root(Item(0));
                }
                3 => {
                    let _ = a.toggle_expand(ids[0]);
                }
                4 => s.set_node_mask(Some(a.mask_where(|_, _| true))),
                5 => s.set_sort(Some((0, false))),
                6 => {
                    s.toggle_filter_collapse(ids[0]);
                }
                7 => source = 3,
                8 => context = 4,
                9 => {
                    cols[0].sort_external = true;
                    s.set_sort(Some((0, true)));
                }
                _ => unreachable!(),
            }
            assert!(
                s.adopt_prepared_flat(&a, &cols, source, context, flat)
                    .is_err(),
                "case {case}"
            );
        }
    }
    #[test]
    fn snapshot_reuses_topology_for_expansion_filter_clear_and_slot_reuse_is_protected() {
        let cols = [ColumnDef::new("x")];
        let (mut a, ids) = model(20, 1);
        let snap = a.prepared_snapshot();
        let topology = a.topology_version();
        let _ = a.set_expanded(ids[0], false);
        assert_eq!(a.topology_version(), topology);
        let mut s = TreeState::new();
        s.set_prepared_visibility(true);
        s.set_filter("all");
        s.toggle_filter_collapse(ids[0]);
        let req = s.flat_request(&a, &cols, 1, 1);
        let flat = snap.prepare_flat(&req, &(), || true).unwrap();
        s.set_filter("none");
        s.set_filter("all");
        assert!(s.adopt_prepared_flat(&a, &cols, 1, 1, flat).is_err());
        s.set_filter("");
        let flat = snap
            .prepare_flat(&s.flat_request(&a, &cols, 1, 1), &(), || true)
            .unwrap();
        assert_eq!(rows(&flat), oracle(&a, &s));
        let old = s.adopt_prepared_flat(&a, &cols, 1, 1, flat).unwrap();
        drop(old);
        assert!(s.prepared_flat_is_current(&a, &cols, 1, 1));
        assert!(a.remove(ids[19]));
        let new = a.add_child(ids[10], Item(999)).unwrap();
        assert_eq!(new.slot(), ids[19].slot());
        let mut flags = Flags::default();
        flags.insert(ids[19]);
        assert!(!flags.contains(&new));
        let req = s.flat_request(&a, &cols, 1, 1);
        assert!(matches!(
            snap.prepare_flat(&req, &(), || true),
            Err(PrepareFlatError::StaleSnapshot)
        ));
    }
    #[test]
    fn cancellation_is_explicit_and_pending_never_runs_synchronous_fallback() {
        let cols = [ColumnDef::new("x")];
        let (a, _) = model(1024, 0);
        let snap = a.prepared_snapshot();
        let mut s = TreeState::new();
        s.set_filter("all");
        let mut ticks = 0;
        assert!(matches!(
            snap.prepare_flat(&s.flat_request(&a, &cols, 1, 1), &(), || {
                ticks += 1;
                ticks < 30
            }),
            Err(PrepareFlatError::Cancelled)
        ));
        s.set_prepared_visibility(true);
        assert_eq!(s.filtered_len(&a, &cols), 0);
        let flat = snap
            .prepare_flat(&s.flat_request(&a, &cols, 1, 1), &(), || true)
            .unwrap();
        let retired = s.adopt_prepared_flat(&a, &cols, 1, 1, flat).unwrap();
        drop(retired);
        s.set_filter("none");
        assert_eq!(s.filtered_len(&a, &cols), 1024);
        assert!(!s.prepared_flat_is_current(&a, &cols, 1, 1));
        assert!(!s.prepared_rows_renderable(&a.clone()));
        s.set_prepared_visibility(false);
        assert_eq!(s.filtered_len(&a, &cols), 0);
        assert!(!s.prepared_flat_is_current(&a, &cols, 1, 1));
        s.set_filter("all");
        s.set_prepared_visibility(true);
        assert!(
            !s.prepared_flat_is_current(&a, &cols, 1, 1),
            "sync cache не старый prepared A"
        );
        assert!(!s.prepared_rows_renderable(&a));
    }
    #[test]
    fn flags_cow_preserves_all_pages_and_old_snapshots_across_toggle_and_generation() {
        let (a, ids) = model(1024, 0);
        let mut flags = Flags::default();
        for &id in &ids {
            flags.insert(id);
        }
        let old = flags.clone();
        assert!(flags.remove(&ids[0]));
        assert!(flags.contains(&ids[1023]));
        assert!(old.contains(&ids[0]));
        assert!(!flags.contains(&NodeId::from_u64(ids[0].to_u64() + 1).unwrap()));
        drop(a);
    }
    #[test]
    fn request_binds_replacement_before_first_widget_and_preserves_editor_interruption() {
        let cols = [ColumnDef::new("x")];
        let (a, ids) = model(20, 1);
        let mut s = TreeState::new();
        s.set_prepared_visibility(true);
        s.set_filter("all");
        let _ = s.flat_request(&a, &cols, 1, 1);
        s.toggle_filter_collapse(ids[0]);
        s.select(ids[0]);
        assert!(s.start_editing(ids[0], 0, "draft".to_owned()));
        let (b, new) = model(20, 1);
        assert_eq!(ids[0], new[0]);
        let snapshot = b.prepared_snapshot();
        let request = s.flat_request(&b, &cols, 2, 1);
        assert!(!s.filter_collapsed.contains(&new[0]));
        assert_eq!(s.selected().count(), 0);
        assert!(s.pending_edit.is_some(), "draft не потерян при раннем bind");
        let flat = snapshot.prepare_flat(&request, &(), || true).unwrap();
        let retired = s.adopt_prepared_flat(&b, &cols, 2, 1, flat).unwrap();
        drop(retired);
        assert!(s.prepared_flat_is_current(&b, &cols, 2, 1));
        let rig = egui_test_rig::Rig::new([700.0, 480.0]).warmed_up();
        let mut b = b;
        let mut events = None;
        rig.frame(vec![], |ui| {
            events = Some(crate::virtual_tree(
                ui,
                egui::Id::unique("early-bind"),
                &mut b,
                &cols,
                &crate::TreeConfig::default(),
                &crate::TableTheme::default(),
                &mut s,
            ));
        });
        assert!(events.unwrap().cell_edit_interrupted.is_some());
        assert!(s.prepared_flat_is_current(&b, &cols, 2, 1));
        assert_eq!(s.flat.rows.len(), 20);
    }
    #[test]
    fn request_reuses_filter_arc_and_import_returns_entire_old_cache_preserving_ui_state() {
        let cols = [ColumnDef::new("x")];
        let (a, ids) = model(20, 1);
        let snap = a.prepared_snapshot();
        let mut s = TreeState::new();
        s.set_filter("all");
        let req = s.flat_request(&a, &cols, 1, 1);
        let same = s.flat_request(&a, &cols, 1, 1);
        assert!(Arc::ptr_eq(&req.key.filter, &same.key.filter));
        assert!(req.same_request(&same));
        s.select(ids[2]);
        s.scroll_row = 4.25;
        let flat = snap.prepare_flat(&req, &(), || true).unwrap();
        let retired = s.adopt_prepared_flat(&a, &cols, 1, 1, flat).unwrap();
        drop(retired);
        let generation = s.flat.generation;
        let before = s.flat.rows.clone();
        s.cursor_disp = Some((ids[2], generation, 2));
        let flat = snap.prepare_flat(&same, &(), || true).unwrap();
        let retired = s.adopt_prepared_flat(&a, &cols, 1, 1, flat).unwrap();
        assert_eq!(retired._flat.rows, before);
        assert!(retired._key.is_some());
        assert_eq!(s.flat.generation, generation + 1);
        assert!(s.cursor_disp.is_none());
        assert_eq!(s.scroll_row, 4.25);
        assert_eq!(s.selected().collect::<Vec<_>>(), vec![ids[2]]);
        s.set_filter("none");
        assert!(!s.prepared_flat_is_current(&a, &cols, 1, 1));
        assert_eq!(
            retired._flat.rows, before,
            "старый payload не изменён controls"
        );
    }
    #[test]
    fn equal_content_new_mask_arc_external_sort_and_explicit_invalidation_are_stale() {
        let mut cols = [ColumnDef::new("x")];
        let (a, _) = model(100, 0);
        let snap = a.prepared_snapshot();
        let mut s = TreeState::new();
        s.set_node_mask(Some(a.mask_where(|_, _| true)));
        s.set_sort(Some((0, true)));
        let req = s.flat_request(&a, &cols, 1, 1);
        let flat = snap.prepare_flat(&req, &(), || true).unwrap();
        s.set_node_mask(Some(a.mask_where(|_, _| true)));
        assert!(s.adopt_prepared_flat(&a, &cols, 1, 1, flat).is_err());
        let req = s.flat_request(&a, &cols, 1, 1);
        let flat = snap.prepare_flat(&req, &(), || true).unwrap();
        cols[0].sort_external = true;
        assert!(s.adopt_prepared_flat(&a, &cols, 1, 1, flat).is_err());
        let req = s.flat_request(&a, &cols, 1, 1);
        let flat = snap.prepare_flat(&req, &(), || true).unwrap();
        s.invalidate_view();
        assert!(s.adopt_prepared_flat(&a, &cols, 1, 1, flat).is_err());
    }
    #[test]
    fn pending_rows_block_actions_but_keep_paint_and_wheel_and_header_guard() {
        use egui_test_rig::{Rig, ev};
        let cols = [ColumnDef::new("x").fixed(200.0)];
        let (mut a, ids) = model(100, 1);
        let snap = a.prepared_snapshot();
        let mut s = TreeState::new();
        s.set_prepared_visibility(true);
        s.set_filter("all");
        let flat = snap
            .prepare_flat(&s.flat_request(&a, &cols, 1, 1), &(), || true)
            .unwrap();
        drop(s.adopt_prepared_flat(&a, &cols, 1, 1, flat).unwrap());
        s.select(ids[0]);
        let cfg = crate::TreeConfig {
            selection: crate::Selection::Multi,
            ..Default::default()
        };
        let theme = crate::TableTheme::default();
        let rig = Rig::new([400.0, 300.0])
            .sync_modifiers(egui_test_rig::ModifierSync::FromKeys)
            .warmed_up();
        let id = egui::Id::unique("pending-guard");
        let mut run = |input, s: &mut TreeState| {
            let mut events = None;
            let out = rig.frame(input, |ui| {
                events = Some(crate::virtual_tree(ui, id, &mut a, &cols, &cfg, &theme, s))
            });
            (events.unwrap(), out)
        };
        run(vec![], &mut s);
        rig.ctx().memory_mut(|m| m.request_focus(id));
        s.set_filter("");
        assert!(!s.prepared_actions_ready(&snap.arena, &cols));
        let before = s.filter_collapsed.clone();
        let (events, _) = run(
            ev::click(egui::pos2(10.0, 30.0), egui::Modifiers::NONE),
            &mut s,
        );
        assert!(events.clicked.is_none());
        assert!(events.toggled_expand.is_none());
        assert_eq!(s.selected().collect::<Vec<_>>(), vec![ids[0]]);
        assert_eq!(
            s.filter_collapsed.contains(&ids[0]),
            before.contains(&ids[0])
        );
        let (events, _) = run(ev::key(egui::Key::A, egui::Modifiers::CTRL), &mut s);
        assert!(!events.selection_changed);
        assert_eq!(s.selected().count(), 1);
        let (events, _) = run(ev::key(egui::Key::ArrowDown, egui::Modifiers::NONE), &mut s);
        assert!(!events.selection_changed);
        let (_, output) = run(vec![egui::Event::Copy], &mut s);
        assert!(output.copied_text().is_none());
        assert!(s.start_editing(ids[0], 0, "pending draft".into()));
        let (events, _) = run(ev::key(egui::Key::Enter, egui::Modifiers::NONE), &mut s);
        assert!(events.cell_edit_committed.is_none());
        assert!(s.editing.is_some(), "pending не завершает editor");
        let scroll = s.scroll_row;
        run(
            vec![
                egui::Event::PointerMoved(egui::pos2(100.0, 90.0)),
                ev::wheel(egui::vec2(0.0, -60.0), egui::Modifiers::NONE),
            ],
            &mut s,
        );
        assert!(s.scroll_row > scroll, "pending paint сохраняет wheel");
        s.set_filter("all");
        assert!(
            !s.prepared_actions_ready(&snap.arena, &cols),
            "clear отменил collapse revision"
        );
        let flat = snap
            .prepare_flat(&s.flat_request(&snap.arena, &cols, 1, 1), &(), || true)
            .unwrap();
        drop(
            s.adopt_prepared_flat(&snap.arena, &cols, 1, 1, flat)
                .unwrap(),
        );
        assert!(s.prepared_actions_ready(&snap.arena, &cols));
        s.set_prepared_interactions_ready(false);
        assert!(!s.prepared_actions_ready(&snap.arena, &cols));
        s.set_prepared_interactions_ready(true);
        s.stop_editing();
        let mut input = ev::click(egui::pos2(100.0, 10.0), egui::Modifiers::NONE);
        input.extend(ev::key(egui::Key::A, egui::Modifiers::CTRL));
        let (events, _) = run(input, &mut s);
        assert!(events.sort_changed, "header меняет sort в этом кадре");
        assert!(
            !events.selection_changed,
            "Ctrl+A после header не применяет старый flat"
        );
        assert_eq!(s.selected().count(), 1);
        assert!(!s.prepared_actions_ready(&snap.arena, &cols));
        s.set_prepared_visibility(false);
        assert!(
            s.prepared_actions_ready(&snap.arena, &cols),
            "синхронный режим не gated"
        );
    }
    #[test]
    fn same_frame_expansion_blocks_remaining_prepared_commands_and_keeps_sync() {
        use egui_test_rig::{Rig, ev};
        for prepared in [false, true] {
            for (triangle, f2) in [(false, false), (true, false), (false, true)] {
                let cols = [ColumnDef::new("x").fixed(200.0)];
                let (mut a, ids) = model(20, 1);
                let snapshot = a.prepared_snapshot();
                let mut state = TreeState::new();
                state.set_prepared_visibility(prepared);
                if prepared {
                    let flat = snapshot
                        .prepare_flat(&state.flat_request(&a, &cols, 1, 1), &(), || true)
                        .unwrap();
                    drop(state.adopt_prepared_flat(&a, &cols, 1, 1, flat).unwrap());
                }
                state.select(ids[0]);
                state.cursor = Some(ids[0]);
                let rig = Rig::new([400.0, 300.0])
                    .sync_modifiers(egui_test_rig::ModifierSync::FromKeys)
                    .warmed_up();
                let id = egui::Id::unique(("expansion-commands", prepared, triangle));
                let cfg = crate::TreeConfig {
                    selection: crate::Selection::Multi,
                    text_editable: true,
                    ..Default::default()
                };
                let theme = crate::TableTheme::default();
                rig.frame(vec![], |ui| {
                    crate::virtual_tree(ui, id, &mut a, &cols, &cfg, &theme, &mut state);
                });
                rig.ctx().memory_mut(|m| m.request_focus(id));
                let mut input = if triangle {
                    ev::click(egui::pos2(10.0, 30.0), egui::Modifiers::NONE)
                } else {
                    ev::key(egui::Key::ArrowLeft, egui::Modifiers::NONE)
                };
                input.extend(ev::key(egui::Key::Enter, egui::Modifiers::NONE));
                if f2 {
                    input.extend(ev::key(egui::Key::F2, egui::Modifiers::NONE));
                }
                // FromKeys синхронизирует только ПЕРВУЮ клавишу кадра.
                // Реальный переход после Left/Enter явно приходит от backend.
                input.push(egui::Event::ModifiersChanged(egui::Modifiers::CTRL));
                input.extend(ev::key(egui::Key::A, egui::Modifiers::CTRL));
                input.push(egui::Event::Copy);
                let mut events = None;
                let out = rig.frame(input, |ui| {
                    events = Some(crate::virtual_tree(
                        ui, id, &mut a, &cols, &cfg, &theme, &mut state,
                    ))
                });
                let events = events.unwrap();
                assert_eq!(events.toggled_expand, Some(ids[0]), "triangle={triangle}");
                if prepared {
                    assert!(events.activated.is_none());
                    assert!(state.editing.is_none());
                    assert!(!events.selection_changed);
                    assert_eq!(state.selected().count(), 1);
                    assert!(out.copied_text().is_none());
                    assert!(!state.prepared_actions_ready(&a, &cols));
                } else {
                    assert_eq!(events.activated, Some(ids[0]));
                    if f2 {
                        assert!(state.editing.is_some());
                        assert_eq!(state.selected().count(), 1);
                        assert!(out.copied_text().is_none());
                    } else {
                        assert_eq!(
                            state.selected().count(),
                            20,
                            "prepared={prepared} triangle={triangle} f2={f2}"
                        );
                        assert!(out.copied_text().is_some());
                    }
                }
            }
        }
    }
    #[test]
    #[ignore = "100k differential/performance pilot, explicit run on one host"]
    fn prepared_visibility_100k_differential_and_cost_pilot() {
        let cols = [ColumnDef::new("x")];
        for shape in 0..3 {
            let (a, ids) = model(100_000, shape);
            let at = Instant::now();
            let snap = a.prepared_snapshot();
            let snapshot = at.elapsed();
            for q in ["", "none", "all", "third", "leaf"] {
                let mut s = TreeState::new();
                s.set_filter(q);
                let at = Instant::now();
                let req = s.flat_request(&a, &cols, 1, 1);
                let request = at.elapsed();
                let at = Instant::now();
                let flat = snap.prepare_flat(&req, &(), || true).unwrap();
                let build = at.elapsed();
                assert_eq!(rows(&flat), oracle(&a, &s));
                let at = Instant::now();
                let retired = s.adopt_prepared_flat(&a, &cols, 1, 1, flat).unwrap();
                let adopt = at.elapsed();
                drop(retired);
                let replacement = snap
                    .prepare_flat(&s.flat_request(&a, &cols, 1, 1), &(), || true)
                    .unwrap();
                let at = Instant::now();
                let retired = s.adopt_prepared_flat(&a, &cols, 1, 1, replacement).unwrap();
                let replace = at.elapsed();
                let at = Instant::now();
                drop(retired);
                let drop_old = at.elapsed();
                let mut timings = Vec::new();
                for round in 0..4 {
                    let mut sync = TreeState::new();
                    sync.set_filter(q);
                    let req = s.flat_request(&a, &cols, 1, 1);
                    let mut pair = [std::time::Duration::ZERO; 2];
                    for worker in if round % 2 == 0 {
                        [false, true]
                    } else {
                        [true, false]
                    } {
                        let at = Instant::now();
                        if worker {
                            drop(snap.prepare_flat(&req, &(), || true).unwrap());
                        } else {
                            assert_eq!(sync.filtered_len(&a, &cols), s.flat.rows.len());
                        }
                        pair[usize::from(worker)] = at.elapsed();
                    }
                    timings.push(pair);
                }
                eprintln!("replace={replace:?} interleaved_sync_worker={timings:?}");
                eprintln!(
                    "shape={shape} q={q:?} snapshot={snapshot:?} request={request:?} build={build:?} adopt={adopt:?} retired_drop={drop_old:?}"
                );
            }
            for k in [0, 1, 100_000] {
                let mut s = TreeState::new();
                s.set_filter("all");
                for &id in ids.iter().take(k) {
                    s.toggle_filter_collapse(id);
                }
                let at = Instant::now();
                let held = s.flat_request(&a, &cols, 1, 1);
                let request = at.elapsed();
                let filtered = snap.prepare_flat(&held, &(), || true).unwrap();
                assert_eq!(rows(&filtered), oracle(&a, &s));
                let at = Instant::now();
                s.toggle_filter_collapse(ids[0]);
                let toggle = at.elapsed();
                let at = Instant::now();
                s.set_filter("");
                let clear = at.elapsed();
                let cleared = snap
                    .prepare_flat(&s.flat_request(&a, &cols, 1, 1), &(), || true)
                    .unwrap();
                assert_eq!(rows(&cleared), oracle(&a, &s));
                let at = Instant::now();
                drop(held);
                let drop_old = at.elapsed();
                let mut unshared = Flags::default();
                for &id in ids.iter().take(k) {
                    unshared.insert(id);
                }
                let at = Instant::now();
                unshared.clear();
                let last_owner_clear = at.elapsed();
                eprintln!("shape={shape} collapse={k} last_owner_flags_clear={last_owner_clear:?}");
                eprintln!(
                    "shape={shape} collapse={k} request={request:?} toggle_cow={toggle:?} clear={clear:?} held_drop={drop_old:?}"
                );
            }
        }
    }
}
