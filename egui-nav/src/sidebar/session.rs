//! Состояние одного вызова `show`: обход модели по id и применение
//! клика/клавиатуры к `NavState`.

use crate::common::{self, lookup::Lookup};
use crate::model::{Nav, NavId};
use crate::rows::{Row, RowKind, visible_rows};
use crate::state::{NavMode, NavState};

use super::mini::PopupCmd;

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
        if let Some(a) = common::activate(&self.lookup, self.state, id) {
            self.action = Some(a);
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
