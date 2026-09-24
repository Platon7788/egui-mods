//! Модель графа: узлы с телом, рёбра с портами и семантикой, версия.
//!
//! Граф — данные потребителя; виджет его не мутирует. Любое изменение
//! увеличивает `version`, по которой виджет пересобирает раскладку и кэши.

use egui::{Color32, Pos2};
use smol_str::SmolStr;

use crate::body::Body;
use crate::ids::{EdgeId, NodeId, Slab};

/// Вид узла → цвет шапки из темы.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum NodeKind {
    /// Обычный блок.
    #[default]
    Block,
    /// Вход (функции / потока).
    Entry,
    /// Выход (ret / терминальная задача).
    Exit,
    /// Пользовательский класс — цвет `theme.custom[i % 8]`.
    Custom(u8),
}

/// Семантика ребра → цвет и порядок ветвей в раскладке.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum EdgeKind {
    /// Единственный преемник / безусловный переход.
    #[default]
    Flow,
    /// Ветвь «условие истинно» (в раскладке — левее).
    True,
    /// Ветвь «условие ложно».
    False,
    /// Пользовательский класс — цвет `theme.edge_custom[i % 8]`.
    Custom(u8),
}

impl EdgeKind {
    /// Порядок ветвей при обходе: `True` левее `False` левее остальных.
    #[must_use]
    pub fn order(self) -> u8 {
        match self {
            Self::True => 0,
            Self::False => 1,
            Self::Flow => 2,
            Self::Custom(c) => 3u8.saturating_add(c),
        }
    }
}

/// Узел графа.
#[derive(Clone, Debug)]
pub struct Node<N> {
    /// Данные потребителя (id блока, задача…).
    pub payload: N,
    /// Заголовок шапки.
    pub title: SmolStr,
    /// Подзаголовок справа в шапке (приглушённо).
    pub subtitle: Option<SmolStr>,
    pub kind: NodeKind,
    /// Явная тонировка шапки; перекрывает `kind`.
    pub color: Option<Color32>,
    pub body: Body,
    /// Позиция левого-верхнего угла (графовые единицы) для `LayoutKind::Manual`.
    pub pos: Option<Pos2>,
    /// Число входных портов; `0` — по числу входящих рёбер.
    pub ports_in: u8,
    /// Число выходных портов; `0` — по числу исходящих рёбер.
    pub ports_out: u8,
}

impl<N> Node<N> {
    /// Узел с заголовком и пустым телом.
    pub fn new(payload: N, title: impl Into<SmolStr>) -> Self {
        Self {
            payload,
            title: title.into(),
            subtitle: None,
            kind: NodeKind::Block,
            color: None,
            body: Body::new(),
            pos: None,
            ports_in: 0,
            ports_out: 0,
        }
    }
}

/// Ребро графа.
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub from: NodeId,
    pub to: NodeId,
    /// Индекс выходного порта у `from` (для порядка выходов).
    pub from_port: u8,
    /// Индекс входного порта у `to`.
    pub to_port: u8,
    pub kind: EdgeKind,
    /// Подпись у начала ребра (`cfg.edge_labels`).
    pub label: Option<SmolStr>,
    /// Явный цвет; перекрывает `kind`.
    pub color: Option<Color32>,
}

impl Edge {
    #[must_use]
    pub fn new(from: NodeId, to: NodeId, kind: EdgeKind) -> Self {
        Self {
            from,
            to,
            from_port: 0,
            to_port: 0,
            kind,
            label: None,
            color: None,
        }
    }
    #[must_use]
    pub fn ports(mut self, from_port: u8, to_port: u8) -> Self {
        self.from_port = from_port;
        self.to_port = to_port;
        self
    }
    #[must_use]
    pub fn label(mut self, label: impl Into<SmolStr>) -> Self {
        self.label = Some(label.into());
        self
    }
    #[must_use]
    pub fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }
}

/// Граф: slab узлов + slab рёбер + версия.
///
/// `instance` — уникален для каждого `Graph::new()` **и каждого клона**:
/// виджет различает *разные* графы с совпавшей `version` (два CFG по 12
/// блоков и 15 рёбер дали бы одинаковый счётчик операций). Клон получает
/// свой `instance` намеренно: undo по снимкам (клон при `v`, правка → `v+1`,
/// откат к снимку, другая правка → снова `v+1`) иначе дал бы пару
/// «экземпляр + версия», совпавшую с кэшем раскладки *другого* содержимого.
/// Следствие: клон, подаваемый в виджет каждый кадр, каждый кадр
/// пересобирает раскладку — отдавайте виджету сам граф, а не его копию.
#[derive(Debug)]
pub struct Graph<N = ()> {
    nodes: Slab<NodeId, Node<N>>,
    edges: Slab<EdgeId, Edge>,
    entry: Option<NodeId>,
    version: u64,
    /// Версия только содержимого тел (`node_body_mut`): виджет перемеряет
    /// узлы, но при неизменных размерах раскладку не пересобирает.
    content_version: u64,
    instance: u64,
}

impl<N: Clone> Clone for Graph<N> {
    fn clone(&self) -> Self {
        Self {
            nodes: self.nodes.clone(),
            edges: self.edges.clone(),
            entry: self.entry,
            version: self.version,
            content_version: self.content_version,
            // Свой экземпляр: см. доку типа (undo по снимкам).
            instance: next_instance(),
        }
    }
}

static NEXT_INSTANCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_instance() -> u64 {
    NEXT_INSTANCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl<N> Default for Graph<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<N> Graph<N> {
    #[must_use]
    pub fn new() -> Self {
        Self {
            nodes: Slab::default(),
            edges: Slab::default(),
            entry: None,
            version: 1,
            content_version: 0,
            instance: next_instance(),
        }
    }

    /// Уникальный идентификатор экземпляра графа (см. доку типа).
    #[must_use]
    pub fn instance_id(&self) -> u64 {
        self.instance
    }

    /// Добавить узел. Первый добавленный становится `entry`, если вход не задан.
    pub fn add_node(&mut self, node: Node<N>) -> NodeId {
        let id = self.nodes.insert(node);
        if self.entry.is_none() {
            self.entry = Some(id);
        }
        self.version += 1;
        id
    }

    /// Билдер узла: `graph.node_builder(payload).title("..").body(|b| ..).finish()`.
    pub fn node_builder(&mut self, payload: N) -> NodeBuilder<'_, N> {
        NodeBuilder {
            graph: self,
            node: Node::new(payload, ""),
        }
    }

    /// Удалить узел вместе с инцидентными рёбрами.
    ///
    /// O(E): инцидентные рёбра ищутся проходом по всем рёбрам — списков
    /// смежности граф не держит (`edge_mut` вправе переписать `from`/`to`,
    /// и индекс молча разошёлся бы с рёбрами). Для пакетного удаления —
    /// [`Self::remove_nodes`]: один проход на весь пакет.
    pub fn remove_node(&mut self, id: NodeId) -> Option<Node<N>> {
        let node = self.nodes.remove(id)?;
        let dead: Vec<EdgeId> = self
            .edges
            .iter()
            .filter(|(_, e)| e.from == id || e.to == id)
            .map(|(k, _)| k)
            .collect();
        for e in dead {
            self.edges.remove(e);
        }
        if self.entry == Some(id) {
            self.entry = None;
        }
        self.version += 1;
        Some(node)
    }

    /// Удалить несколько узлов вместе с инцидентными рёбрами за
    /// O(k + E + слоты) — один проход по рёбрам вместо `k` проходов
    /// `remove_node`. Мёртвые и повторные id пропускаются. Возвращает число
    /// реально удалённых узлов; `version` растёт, только если оно не ноль.
    pub fn remove_nodes(&mut self, ids: impl IntoIterator<Item = NodeId>) -> usize {
        // Поколение удалённого узла по слоту (`0` — слот не тронут):
        // ребро инцидентно, если его конец — ровно этот `NodeId`.
        let mut dead = vec![0u32; self.nodes.capacity_slots()];
        let mut removed = 0usize;
        for id in ids {
            if self.nodes.remove(id).is_some() {
                dead[id.slot() as usize] = id.generation();
                removed += 1;
                if self.entry == Some(id) {
                    self.entry = None;
                }
            }
        }
        if removed == 0 {
            return 0;
        }
        let is_dead = |n: NodeId| dead.get(n.slot() as usize) == Some(&n.generation());
        let doomed: Vec<EdgeId> = self
            .edges
            .iter()
            .filter(|(_, e)| is_dead(e.from) || is_dead(e.to))
            .map(|(k, _)| k)
            .collect();
        for e in doomed {
            self.edges.remove(e);
        }
        self.version += 1;
        removed
    }

    #[must_use]
    pub fn node(&self, id: NodeId) -> Option<&Node<N>> {
        self.nodes.get(id)
    }

    /// Изменяемый доступ; считается изменением (`version += 1`) — полная
    /// перераскладка. Правка только тела — [`Self::node_body_mut`].
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut Node<N>> {
        let n = self.nodes.get_mut(id)?;
        self.version += 1;
        Some(n)
    }

    /// Изменяемый доступ только к телу узла: `content_version += 1`, а не
    /// `version`. Виджет перемеряет узлы и, если размеры не изменились,
    /// оставляет раскладку (ранги, порядок, координаты, маршруты, ручные
    /// перемещения) как есть — перестраиваются только галлеи. Изменился
    /// размер хоть одного узла — полная перераскладка, как после `node_mut`.
    pub fn node_body_mut(&mut self, id: NodeId) -> Option<&mut Body> {
        let n = self.nodes.get_mut(id)?;
        self.content_version += 1;
        Some(&mut n.body)
    }

    /// Добавить ребро. `None`, если один из узлов не существует.
    pub fn add_edge(&mut self, edge: Edge) -> Option<EdgeId> {
        if !self.nodes.contains(edge.from) || !self.nodes.contains(edge.to) {
            return None;
        }
        let id = self.edges.insert(edge);
        self.version += 1;
        Some(id)
    }

    /// Короткая форма `add_edge(Edge::new(from, to, kind))`.
    pub fn connect(&mut self, from: NodeId, to: NodeId, kind: EdgeKind) -> Option<EdgeId> {
        self.add_edge(Edge::new(from, to, kind))
    }

    pub fn remove_edge(&mut self, id: EdgeId) -> Option<Edge> {
        let e = self.edges.remove(id)?;
        self.version += 1;
        Some(e)
    }

    #[must_use]
    pub fn edge(&self, id: EdgeId) -> Option<&Edge> {
        self.edges.get(id)
    }

    /// Изменяемый доступ к ребру; `version += 1`.
    pub fn edge_mut(&mut self, id: EdgeId) -> Option<&mut Edge> {
        let e = self.edges.get_mut(id)?;
        self.version += 1;
        Some(e)
    }

    /// Узлы в порядке слотов.
    pub fn nodes(&self) -> impl Iterator<Item = (NodeId, &Node<N>)> + '_ {
        self.nodes.iter()
    }

    /// Все узлы изменяемо (одно `version += 1`).
    pub fn nodes_mut(&mut self) -> impl Iterator<Item = (NodeId, &mut Node<N>)> + '_ {
        self.version += 1;
        self.nodes.iter_mut()
    }

    pub fn edges(&self) -> impl Iterator<Item = (EdgeId, &Edge)> + '_ {
        self.edges.iter()
    }

    #[must_use]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    #[must_use]
    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.len() == 0
    }

    #[must_use]
    pub fn contains(&self, id: NodeId) -> bool {
        self.nodes.contains(id)
    }

    /// Удалить всё; старые id становятся невалидными.
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.edges.clear();
        self.entry = None;
        self.version += 1;
    }

    /// Входной узел (корень раскладки).
    pub fn set_entry(&mut self, id: Option<NodeId>) {
        if let Some(i) = id
            && !self.nodes.contains(i)
        {
            return;
        }
        if self.entry != id {
            self.entry = id;
            self.version += 1;
        }
    }

    #[must_use]
    pub fn entry(&self) -> Option<NodeId> {
        self.entry
    }

    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Версия содержимого тел (растёт от [`Self::node_body_mut`]).
    #[must_use]
    pub fn content_version(&self) -> u64 {
        self.content_version
    }

    /// Принудительно пометить граф изменённым (перераскладка).
    pub fn bump_version(&mut self) {
        self.version += 1;
    }

    /// Первый узел, удовлетворяющий предикату (в порядке слотов).
    pub fn find(&self, mut pred: impl FnMut(&Node<N>) -> bool) -> Option<NodeId> {
        self.nodes.iter().find(|(_, n)| pred(n)).map(|(k, _)| k)
    }

    // ── Внутреннее: доступ по слотам для раскладки/состояния ────────────

    pub(crate) fn node_slots(&self) -> usize {
        self.nodes.capacity_slots()
    }

    pub(crate) fn edge_slots(&self) -> usize {
        self.edges.capacity_slots()
    }

    pub(crate) fn node_by_slot(&self, slot: u32) -> Option<&Node<N>> {
        self.nodes.by_slot(slot)
    }

    pub(crate) fn node_id_of_slot(&self, slot: u32) -> Option<NodeId> {
        self.nodes.key_of_slot(slot)
    }

    pub(crate) fn edge_by_slot(&self, slot: u32) -> Option<&Edge> {
        self.edges.by_slot(slot)
    }

    pub(crate) fn edge_id_of_slot(&self, slot: u32) -> Option<EdgeId> {
        self.edges.key_of_slot(slot)
    }
}

/// Билдер узла (см. [`Graph::node_builder`]).
pub struct NodeBuilder<'g, N> {
    graph: &'g mut Graph<N>,
    node: Node<N>,
}

impl<N> NodeBuilder<'_, N> {
    #[must_use]
    pub fn title(mut self, title: impl Into<SmolStr>) -> Self {
        self.node.title = title.into();
        self
    }
    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<SmolStr>) -> Self {
        self.node.subtitle = Some(subtitle.into());
        self
    }
    #[must_use]
    pub fn kind(mut self, kind: NodeKind) -> Self {
        self.node.kind = kind;
        self
    }
    #[must_use]
    pub fn color(mut self, color: Color32) -> Self {
        self.node.color = Some(color);
        self
    }
    #[must_use]
    pub fn pos(mut self, pos: Pos2) -> Self {
        self.node.pos = Some(pos);
        self
    }
    #[must_use]
    pub fn ports(mut self, ports_in: u8, ports_out: u8) -> Self {
        self.node.ports_in = ports_in;
        self.node.ports_out = ports_out;
        self
    }
    /// Заполнить тело.
    #[must_use]
    pub fn body(mut self, f: impl FnOnce(&mut Body)) -> Self {
        f(&mut self.node.body);
        self
    }
    /// Вставить узел в граф.
    pub fn finish(self) -> NodeId {
        self.graph.add_node(self.node)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_remove_bumps_version_and_cleans_edges() {
        let mut g: Graph<u32> = Graph::new();
        let v0 = g.version();
        let a = g.node_builder(1).title("a").finish();
        let b = g.node_builder(2).title("b").kind(NodeKind::Exit).finish();
        assert_eq!(g.entry(), Some(a), "первый узел — вход");
        let e = g.connect(a, b, EdgeKind::True).unwrap();
        assert!(g.version() > v0);
        assert_eq!(g.edge_count(), 1);
        assert!(
            g.connect(
                a,
                NodeId {
                    slot: 9,
                    generation: 1
                },
                EdgeKind::Flow
            )
            .is_none()
        );
        let v1 = g.version();
        g.remove_node(b);
        assert!(g.version() > v1);
        assert_eq!(g.edge_count(), 0, "ребро удалено вместе с узлом");
        assert!(g.edge(e).is_none());
        assert_eq!(g.node_count(), 1);
        g.remove_node(a);
        assert_eq!(g.entry(), None, "вход сброшен");
        assert!(g.is_empty());
    }

    #[test]
    fn find_and_node_mut() {
        let mut g: Graph<&str> = Graph::new();
        let a = g.node_builder("x").title("first").finish();
        let _ = g.node_builder("y").title("second").finish();
        assert_eq!(g.find(|n| n.payload == "y").map(|i| i.slot()), Some(1));
        let v = g.version();
        g.node_mut(a).unwrap().title = "renamed".into();
        assert_eq!(g.node(a).unwrap().title, "renamed");
        assert_eq!(g.version(), v + 1);
        g.set_entry(Some(NodeId {
            slot: 5,
            generation: 1,
        }));
        assert_eq!(g.entry(), Some(a), "невалидный вход игнорируется");
    }

    #[test]
    fn clone_gets_fresh_instance_but_same_content() {
        let mut g: Graph<u32> = Graph::new();
        let a = g.node_builder(1).title("a").finish();
        let c = g.clone();
        assert_ne!(c.instance_id(), g.instance_id(), "клон — другой экземпляр");
        assert_eq!(c.version(), g.version());
        assert_eq!(c.node(a).map(|n| n.title.as_str()), Some("a"));
        let mut c2 = Graph::new();
        c2.clone_from(&g);
        assert_ne!(c2.instance_id(), g.instance_id(), "clone_from — тоже");
    }

    #[test]
    fn node_body_mut_bumps_content_not_version() {
        let mut g: Graph<u32> = Graph::new();
        let a = g.node_builder(1).title("a").finish();
        let (v, cv) = (g.version(), g.content_version());
        g.node_body_mut(a)
            .unwrap()
            .line(0)
            .mono("x", Color32::WHITE);
        assert_eq!(g.version(), v, "структура не менялась");
        assert_eq!(g.content_version(), cv + 1);
        assert_eq!(g.node(a).unwrap().body.line_count(), 1);
        let dead = NodeId {
            slot: 7,
            generation: 1,
        };
        assert!(g.node_body_mut(dead).is_none());
        assert_eq!(
            g.content_version(),
            cv + 1,
            "мёртвый id не считается правкой"
        );
    }

    #[test]
    fn remove_nodes_drops_exactly_incident_edges() {
        let mut g: Graph<u32> = Graph::new();
        let ids: Vec<NodeId> = (0..6).map(|i| g.node_builder(i).finish()).collect();
        for w in ids.windows(2) {
            g.connect(w[0], w[1], EdgeKind::Flow);
        }
        g.connect(ids[5], ids[0], EdgeKind::Flow);
        let v = g.version();
        // Повтор и мёртвый id не считаются.
        let n = g.remove_nodes([ids[0], ids[3], ids[3]]);
        assert_eq!(n, 2);
        assert!(g.version() > v);
        assert_eq!(g.node_count(), 4);
        assert_eq!(g.entry(), None, "вход удалён");
        // Остались 1→2 и 4→5.
        let mut left: Vec<(u32, u32)> = g
            .edges()
            .map(|(_, e)| (e.from.slot(), e.to.slot()))
            .collect();
        left.sort_unstable();
        assert_eq!(left, vec![(1, 2), (4, 5)]);
        // Новый узел в слоте удалённого: старые id его рёбра не задевают.
        let fresh = g.node_builder(9).finish();
        assert_eq!(fresh.slot(), ids[3].slot());
        g.connect(fresh, ids[1], EdgeKind::Flow);
        let v = g.version();
        assert_eq!(g.remove_nodes([ids[3]]), 0, "устаревший id — не узел");
        assert_eq!(g.version(), v, "ничего не удалено — версия та же");
        assert_eq!(g.edge_count(), 3);
    }

    #[test]
    fn graph_node_body_are_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Graph<u64>>();
        assert_send_sync::<Node<u64>>();
        assert_send_sync::<Body>();
    }
}
