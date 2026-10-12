//! Явный FIFO целых корневых поддеревьев. Обычные методы арены ничего не вытесняют.
use crate::{NodeId, TreeArena};
use std::collections::{BinaryHeap, HashSet};

/// Плоское входящее поддерево: parent всегда предшествует ребёнку.
/// Нет рекурсивных владельцев, поэтому Drop очень глубокого дерева не рекурсивен.
#[derive(Debug)]
pub struct TreeSubtree<T> {
    nodes: Vec<Incoming<T>>,
}
#[derive(Debug)]
struct Incoming<T> {
    data: T,
    parent: Option<usize>,
    expanded: bool,
    expandable: bool,
}
impl<T> TreeSubtree<T> {
    #[must_use]
    pub fn new(data: T) -> Self {
        Self {
            nodes: vec![Incoming {
                data,
                parent: None,
                expanded: false,
                expandable: false,
            }],
        }
    }
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    /// Невалидный parent не меняет staging и возвращает владельцу данные.
    pub fn add_child(&mut self, parent: usize, data: T) -> Result<usize, T> {
        if parent >= self.nodes.len() {
            return Err(data);
        }
        let index = self.nodes.len();
        self.nodes.push(Incoming {
            data,
            parent: Some(parent),
            expanded: false,
            expandable: false,
        });
        Ok(index)
    }
    pub fn set_expanded(&mut self, index: usize, expanded: bool) -> bool {
        let Some(node) = self.nodes.get_mut(index) else {
            return false;
        };
        node.expanded = expanded;
        true
    }
    /// Сохраняет lazy triangle без материализации неизвестных детей.
    pub fn set_expandable(&mut self, index: usize, expandable: bool) -> bool {
        let Some(node) = self.nodes.get_mut(index) else {
            return false;
        };
        node.expandable = expandable;
        true
    }
}

/// Отказ происходит до удаления/добавления узлов.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeRetentionError {
    IncomingTooLarge,
    ProtectedRoots,
    IndexLimit,
    SequenceExhausted,
    RevisionExhausted,
}
/// При отказе входящие данные остаются у вызывающего.
#[derive(Debug)]
pub struct TreeAdmissionError<T> {
    pub reason: TreeRetentionError,
    pub incoming: TreeSubtree<T>,
}
/// Стабильные удалённые NodeId квалифицированы экземпляром арены.
#[derive(Clone, Debug)]
pub struct TreeRetentionReport {
    pub(crate) arena: u64,
    pub(crate) removed: Vec<NodeId>,
    pub(crate) roots: Vec<NodeId>,
}
impl TreeRetentionReport {
    pub fn arena_instance(&self) -> u64 {
        self.arena
    }
    pub fn removed(&self) -> &[NodeId] {
        &self.removed
    }
    pub fn removed_roots(&self) -> &[NodeId] {
        &self.roots
    }
    pub fn is_empty(&self) -> bool {
        self.removed.is_empty()
    }
}
/// Mapping staging-index → новый NodeId; root имеет индекс 0.
#[derive(Debug)]
pub struct TreeAdmission {
    pub nodes: Vec<NodeId>,
    pub retention: TreeRetentionReport,
}

/// Mapping каждого входящего поддерева в том же порядке и один общий отчёт.
#[derive(Debug)]
pub struct TreeBatchAdmission {
    pub nodes: Vec<Vec<NodeId>>,
    pub retention: TreeRetentionReport,
}
/// Отказ не принимает ни одного поддерева и возвращает весь исходный batch.
#[derive(Debug)]
pub struct TreeBatchAdmissionError<T> {
    pub reason: TreeRetentionError,
    pub incoming: Vec<TreeSubtree<T>>,
}

/// Preview не является применённым отчётом: нельзя передать apply_retention.
#[derive(Clone, Debug)]
pub struct TreeRetentionPreview {
    report: TreeRetentionReport,
}
impl TreeRetentionPreview {
    pub fn removed(&self) -> &[NodeId] {
        self.report.removed()
    }
    pub fn removed_roots(&self) -> &[NodeId] {
        self.report.removed_roots()
    }
    pub fn is_empty(&self) -> bool {
        self.report.is_empty()
    }
}

/// Opt-in лимит живых узлов. None (default) выключает вытеснение, Some(0)
/// допускает только пустую арену и отвергает любой входящий root.
/// FIFO — монотонный возраст появления root, независимо от sorting/reorder.
#[derive(Clone, Copy, Debug, Default)]
pub struct TreeRetention {
    capacity: Option<usize>,
}
impl TreeRetention {
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity: Some(capacity),
        }
    }
    pub fn capacity(&self) -> Option<usize> {
        self.capacity
    }
    /// Только сменить политику. Уменьшение применяется явным enforce_capacity.
    pub fn set_capacity(&mut self, capacity: Option<usize>) {
        self.capacity = capacity;
    }

    /// Preview whole-root victims; protected содержит root IDs, не детей.
    /// NodeId в protected обязан относиться к явно переданной арене;
    /// локальные IDs другой арены не являются сертификатом identity.
    /// Защиту edited roots выбирает потребитель.
    pub fn preview<T>(
        &self,
        arena: &TreeArena<T>,
        incoming: usize,
        protected: &[NodeId],
    ) -> Result<TreeRetentionPreview, TreeRetentionError> {
        self.plan(arena, incoming, protected)
            .map(|report| TreeRetentionPreview { report })
    }

    fn plan<T>(
        &self,
        arena: &TreeArena<T>,
        incoming: usize,
        protected: &[NodeId],
    ) -> Result<TreeRetentionReport, TreeRetentionError> {
        let mut report = TreeRetentionReport {
            arena: arena.instance_id(),
            removed: Vec::new(),
            roots: Vec::new(),
        };
        let Some(cap) = self.capacity else {
            return Ok(report);
        };
        if incoming > cap {
            return Err(TreeRetentionError::IncomingTooLarge);
        }
        let allowed_old = cap - incoming;
        let mut remaining = arena.len();
        if remaining <= allowed_old {
            return Ok(report);
        }
        let protected: HashSet<_, foldhash::fast::RandomState> =
            protected.iter().copied().collect();
        let mut stack = Vec::new();
        // Каждый root содержит хотя бы один узел: deficit старейших доступных
        // roots достаточно даже при неизвестных размерах поддеревьев. Не копируем
        // и не сортируем все roots ради малого batch; heap хранит только кандидатов.
        let limit = (remaining - allowed_old).min(arena.roots().len());
        let mut oldest = BinaryHeap::with_capacity(limit);
        for &root in arena.roots() {
            if protected.contains(&root) {
                continue;
            }
            let candidate = (arena.get(root).expect("live root").birth, root);
            if oldest.len() < limit {
                oldest.push(candidate);
            } else if oldest.peek().is_some_and(|&newest| candidate < newest) {
                *oldest.peek_mut().expect("nonempty bounded heap") = candidate;
            }
        }
        // FIFO возраст уникален; NodeId — только стабильный tie-break ключ heap.
        let mut roots = oldest.into_vec();
        roots.sort_unstable();
        for (_, root) in roots {
            report.roots.push(root);
            stack.push(root);
            while let Some(id) = stack.pop() {
                let node = arena.get(id).expect("reachable root subtree");
                report.removed.push(id);
                stack.extend(node.children().iter().rev().copied());
                remaining -= 1;
            }
            if remaining <= allowed_old {
                return Ok(report);
            }
        }
        Err(TreeRetentionError::ProtectedRoots)
    }

    /// План проверяется целиком до mutation. Incoming не клонируется.
    /// При panic в пользовательском Drop уже опубликованная арена остаётся
    /// связной; rollback пользовательских деструкторов не обещается.
    pub fn admit_root<T>(
        &self,
        arena: &mut TreeArena<T>,
        incoming: TreeSubtree<T>,
        protected: &[NodeId],
    ) -> Result<TreeAdmission, TreeAdmissionError<T>> {
        self.admit_roots(arena, vec![incoming], protected)
            .map(|mut result| TreeAdmission {
                nodes: result.nodes.pop().expect("one staged subtree"),
                retention: result.retention,
            })
            .map_err(|mut error| TreeAdmissionError {
                reason: error.reason,
                incoming: error.incoming.pop().expect("one staged subtree"),
            })
    }

    /// Атомарный batch: суммарный incoming обязан помещаться целиком. Ни одно
    /// входящее поддерево не вытесняется своим же batch. Пустой batch — no-op;
    /// уменьшение cap применяйте enforce_capacity. При отказе возвращается
    /// исходный Vec в прежнем порядке. Все roots опубликованы до Drop жертв.
    pub fn admit_roots<T>(
        &self,
        arena: &mut TreeArena<T>,
        incoming: Vec<TreeSubtree<T>>,
        protected: &[NodeId],
    ) -> Result<TreeBatchAdmission, TreeBatchAdmissionError<T>> {
        if incoming.is_empty() {
            return Ok(TreeBatchAdmission {
                nodes: Vec::new(),
                retention: TreeRetentionReport {
                    arena: arena.instance_id(),
                    roots: Vec::new(),
                    removed: Vec::new(),
                },
            });
        }
        let Some(total) = incoming
            .iter()
            .try_fold(0usize, |n, tree| n.checked_add(tree.len()))
        else {
            return Err(TreeBatchAdmissionError {
                reason: TreeRetentionError::IndexLimit,
                incoming,
            });
        };
        // Консервативно не полагаемся на reuse slots при проверке u32 index.
        let index_room = arena
            .slot_count()
            .checked_add(total)
            .is_some_and(|n| n <= u32::MAX as usize);
        if !arena.birth_room(total) {
            return Err(TreeBatchAdmissionError {
                reason: TreeRetentionError::SequenceExhausted,
                incoming,
            });
        }
        let report = match self.plan(arena, total, protected) {
            Ok(report) if index_room => report,
            Ok(_) => {
                return Err(TreeBatchAdmissionError {
                    reason: TreeRetentionError::IndexLimit,
                    incoming,
                });
            }
            Err(reason) => return Err(TreeBatchAdmissionError { reason, incoming }),
        };
        let revisions = incoming.iter().flat_map(|tree| &tree.nodes).try_fold(
            usize::from(!report.is_empty()),
            |count, node| {
                count.checked_add(1 + usize::from(node.expanded) + usize::from(node.expandable))
            },
        );
        if !revisions.is_some_and(|count| arena.revision_room(count)) {
            return Err(TreeBatchAdmissionError {
                reason: TreeRetentionError::RevisionExhausted,
                incoming,
            });
        }
        // Все mapping buffers выделяются до detach, один на входящее поддерево.
        let mut mappings: Vec<Vec<NodeId>> = incoming
            .iter()
            .map(|tree| Vec::with_capacity(tree.len()))
            .collect();
        let retired = arena.detach_retention(&report.roots, &report.removed);
        for (tree, nodes) in incoming.into_iter().zip(&mut mappings) {
            for staged in tree.nodes {
                let id = match staged.parent {
                    None => arena.add_root(staged.data),
                    Some(parent) => arena
                        .add_child(nodes[parent], staged.data)
                        .expect("staged parent inserted"),
                };
                let _ = arena.set_expanded(id, staged.expanded);
                let _ = arena.set_expandable(id, staged.expandable);
                nodes.push(id);
            }
        }
        drop(retired);
        Ok(TreeBatchAdmission {
            nodes: mappings,
            retention: report,
        })
    }

    /// Применить уменьшенный cap отдельно; отказ не удаляет ни одного root.
    pub fn enforce_capacity<T>(
        &self,
        arena: &mut TreeArena<T>,
        protected: &[NodeId],
    ) -> Result<TreeRetentionReport, TreeRetentionError> {
        let report = self.plan(arena, 0, protected)?;
        if !report.is_empty() && !arena.revision_room(1) {
            return Err(TreeRetentionError::RevisionExhausted);
        }
        let retired = arena.detach_retention(&report.roots, &report.removed);
        drop(retired);
        Ok(report)
    }
}
