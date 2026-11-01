//! Узлы обхода модели по id: предок верхнего уровня, группа, поддерево.
//! Общий для `Sidebar` и `Rail`.

use std::collections::HashMap;

use crate::model::{Nav, NavId, NavNode};

/// Есть ли у узла видимые дети. `subtree` — потомки узла в порядке обхода.
pub(crate) fn has_children<A>(subtree: &[NavNode<'_, A>], depth: usize) -> bool {
    subtree.iter().any(|n| !n.hidden && n.depth == depth + 1)
}

/// Узлы обхода по id, с предком верхнего уровня и группой.
pub(crate) struct Lookup<'n, A> {
    nodes: Vec<NavNode<'n, A>>,
    index: HashMap<NavId, usize>,
    /// Индекс предка верхнего уровня (глубина 1; у такого пункта — он сам).
    top: Vec<Option<usize>>,
    /// Индекс группы узла (глубина 0; у группы — она сама).
    group: Vec<usize>,
}

impl<'n, A> Lookup<'n, A> {
    pub(crate) fn new(nav: &'n Nav<A>) -> Self {
        let nodes = nav.walk();
        let index = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.clone(), i))
            .collect();
        let (mut top, mut group) = (Vec::with_capacity(nodes.len()), Vec::new());
        let (mut cur_top, mut cur_group) = (None, 0usize);
        for (i, n) in nodes.iter().enumerate() {
            match n.depth {
                0 => {
                    cur_group = i;
                    cur_top = None;
                }
                1 => cur_top = Some(i),
                _ => {}
            }
            top.push(cur_top);
            group.push(cur_group);
        }
        Self {
            nodes,
            index,
            top,
            group,
        }
    }

    /// Все узлы в порядке обхода (`Nav::walk`).
    pub(crate) fn nodes(&self) -> &[NavNode<'n, A>] {
        &self.nodes
    }

    pub(crate) fn get(&self, id: &NavId) -> Option<&NavNode<'n, A>> {
        self.index.get(id).map(|&i| &self.nodes[i])
    }

    /// Id предка верхнего уровня (для группы — `None`).
    pub(crate) fn top_of(&self, id: &NavId) -> Option<&NavId> {
        let i = *self.index.get(id)?;
        self.top[i].map(|t| &self.nodes[t].id)
    }

    /// Номер группы узла: равен у узлов одной группы.
    pub(crate) fn group_of(&self, id: &NavId) -> Option<usize> {
        self.index.get(id).map(|&i| self.group[i])
    }

    /// Группа узла (у группы — она сама).
    pub(crate) fn group_node(&self, id: &NavId) -> Option<&NavNode<'n, A>> {
        self.group_of(id).map(|g| &self.nodes[g])
    }

    /// Потомки узла в порядке обхода (идут сразу за ним).
    pub(crate) fn subtree(&self, id: &NavId) -> &[NavNode<'n, A>] {
        let Some(&i) = self.index.get(id) else {
            return &[];
        };
        let d = self.nodes[i].depth;
        let len = self.nodes[i + 1..]
            .iter()
            .take_while(|n| n.depth > d)
            .count();
        &self.nodes[i + 1..i + 1 + len]
    }

    /// Сам узел и его предки от ближайшего к группе (пусто, если узла нет).
    /// Предок — ближайший раньше в обходе узел меньшей глубины.
    pub(crate) fn self_and_ancestors<'s>(&'s self, id: &NavId) -> impl Iterator<Item = &'s NavId> {
        let start = self.index.get(id).copied();
        let mut depth = start.map_or(0, |i| self.nodes[i].depth + 1);
        let upto = start.map_or(0, |i| i + 1);
        self.nodes[..upto]
            .iter()
            .rev()
            .filter(move |n| {
                let up = n.depth < depth;
                if up {
                    depth = n.depth;
                }
                up
            })
            .map(|n| &n.id)
    }

    /// Есть ли у узла видимые дети.
    pub(crate) fn has_children(&self, id: &NavId) -> bool {
        self.get(id)
            .is_some_and(|n| has_children(self.subtree(id), n.depth))
    }
}
