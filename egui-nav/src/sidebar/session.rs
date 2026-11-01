//! Состояние одного вызова `show`: обход модели по id и применение
//! клика/клавиатуры к `NavState`.

use std::collections::HashMap;

use crate::model::{Nav, NavId, NavNode, NodeRef};
use crate::rows::{Row, RowKind, visible_rows};
use crate::state::{NavMode, NavState};

use super::mini::{self, PopupCmd};

/// Узлы обхода по id, с предком верхнего уровня и номером группы.
pub(super) struct Lookup<'n, A> {
    nodes: Vec<NavNode<'n, A>>,
    index: HashMap<NavId, usize>,
    /// Индекс предка верхнего уровня (глубина 1; у такого пункта — он сам).
    top: Vec<Option<usize>>,
    /// Порядковый номер группы узла.
    group: Vec<usize>,
}

impl<'n, A> Lookup<'n, A> {
    pub(super) fn new(nav: &'n Nav<A>) -> Self {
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
                    cur_group += usize::from(i > 0);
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

    pub(super) fn get(&self, id: &NavId) -> Option<&NavNode<'n, A>> {
        self.index.get(id).map(|&i| &self.nodes[i])
    }

    /// Id предка верхнего уровня (для группы — `None`).
    pub(super) fn top_of(&self, id: &NavId) -> Option<&NavId> {
        let i = *self.index.get(id)?;
        self.top[i].map(|t| &self.nodes[t].id)
    }

    /// Номер группы узла.
    pub(super) fn group_of(&self, id: &NavId) -> Option<usize> {
        self.index.get(id).map(|&i| self.group[i])
    }

    /// Потомки узла в порядке обхода (идут сразу за ним).
    pub(super) fn subtree(&self, id: &NavId) -> &[NavNode<'n, A>] {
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

    /// Есть ли у узла видимые дети.
    fn has_children(&self, id: &NavId) -> bool {
        self.get(id)
            .is_some_and(|n| mini::has_children(self.subtree(id), n.depth))
    }
}

/// Состояние одного вызова `show`: строки, состояние приложения, действие.
pub(super) struct Session<'n, 's, A> {
    nav: &'n Nav<A>,
    pub(super) lookup: Lookup<'n, A>,
    pub(super) state: &'s mut NavState,
    pub(super) mode: NavMode,
    pub(super) rows: Vec<Row>,
    pub(super) action: Option<A>,
    /// Команда списку детей (рейка), решённая клавиатурой.
    pub(super) popup: Option<PopupCmd>,
}

impl<'n, 's, A: Clone> Session<'n, 's, A> {
    pub(super) fn new(nav: &'n Nav<A>, state: &'s mut NavState, mode: NavMode) -> Self {
        let rows = visible_rows(nav, state, mode);
        Self {
            nav,
            lookup: Lookup::new(nav),
            state,
            mode,
            rows,
            action: None,
            popup: None,
        }
    }

    /// Выбрать узел и вернуть его действие (выключенный и без действия — нет).
    pub(super) fn activate(&mut self, id: &NavId) {
        let Some(node) = self.lookup.get(id) else {
            return;
        };
        let (enabled, action) = match node.node {
            NodeRef::Item(i) => (i.enabled, i.action.as_ref()),
            NodeRef::Group(g) => (true, g.action.as_ref()),
        };
        if enabled && let Some(a) = action {
            self.state.select(id);
            self.action = Some(a.clone());
        }
    }

    /// Раскрыть или свернуть строку (группу или пункт с детьми).
    pub(super) fn set_expanded(&mut self, id: &NavId, open: bool) {
        let Some(row) = self.rows.iter().find(|r| &r.id == id) else {
            return;
        };
        if !row.expandable {
            return;
        }
        match row.kind {
            RowKind::GroupHeader => self.state.set_group_open(id, open),
            RowKind::Item => self.state.set_open(id, open),
        }
        self.rows = visible_rows(self.nav, self.state, self.mode);
    }

    /// Есть ли у включённой строки рейки список детей.
    pub(super) fn has_popup(&self, id: &NavId) -> bool {
        self.mode == NavMode::Mini
            && self.rows.iter().any(|r| &r.id == id && r.enabled)
            && self.lookup.has_children(id)
    }

    /// Клик по строке: пункт с действием выбирается, строка с детьми
    /// раскрывается/сворачивается (контейнер — только это). В рейке список
    /// детей переключает сама строка (`mini::popup`).
    pub(super) fn click(&mut self, id: &NavId) {
        let Some(row) = self.rows.iter().find(|r| &r.id == id).cloned() else {
            return;
        };
        if !row.enabled {
            return;
        }
        if row.has_action {
            self.activate(id);
        }
        if row.expandable {
            self.set_expanded(id, !row.expanded);
        }
    }
}
