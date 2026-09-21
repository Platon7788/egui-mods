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
/// `instance` — уникален для каждого `Graph::new()` (и клона): виджет
/// различает *разные* графы с совпавшей `version` (два CFG по 12 блоков и
/// 15 рёбер дали бы одинаковый счётчик операций).
#[derive(Clone, Debug)]
pub struct Graph<N = ()> {
    nodes: Slab<NodeId, Node<N>>,
    edges: Slab<EdgeId, Edge>,
    entry: Option<NodeId>,
    version: u64,
    instance: u64,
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

    #[must_use]
    pub fn node(&self, id: NodeId) -> Option<&Node<N>> {
        self.nodes.get(id)
    }

    /// Изменяемый доступ; считается изменением (`version += 1`).
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut Node<N>> {
        let n = self.nodes.get_mut(id)?;
        self.version += 1;
        Some(n)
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
}
