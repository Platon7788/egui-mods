//! Состояние одного вызова `show` для дерева строк: обход модели по id и
//! применение клика/клавиатуры к `NavState`. Общее для `Sidebar` (строки
//! всего `Nav` в режиме вида) и панели дерева `Rail` (строки одного
//! раздела).

use crate::model::NavId;
use crate::rows::{Row, RowKind, section_rows, visible_rows};
use crate::state::{NavMode, NavState};

use super::{activate, lookup::Lookup};

/// Команда списку детей строки рейки `Sidebar` (`Mini`), решённая до
/// рисования.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PopupCmd {
    /// Открыть список строки и перевести фокус в первый пункт.
    Open(NavId),
    /// Закрыть открытый список.
    Close,
}

/// Откуда берутся строки.
#[derive(Clone, Debug)]
enum Source {
    /// Весь `Nav` в режиме вида (`Sidebar`).
    View(NavMode),
    /// Дети одной группы (`Rail`: дерево активного раздела); `None` — нет
    /// раздела, строк нет.
    Section(Option<NavId>),
}

/// Состояние одного вызова `show`: строки, состояние приложения, действие.
/// Обход модели (`Lookup`) — общий на весь кадр вида: `Nav` обходится один
/// раз.
pub(crate) struct Session<'l, 'n, 's, A> {
    source: Source,
    pub(crate) lookup: &'l Lookup<'n, A>,
    pub(crate) state: &'s mut NavState,
    /// Режим строк: у дерева раздела — всегда `Expanded`.
    pub(crate) mode: NavMode,
    pub(crate) rows: Vec<Row>,
    pub(crate) action: Option<A>,
    /// Команда списку детей (рейка `Sidebar`), решённая клавиатурой.
    pub(crate) popup: Option<PopupCmd>,
    /// `state` изменён (выбор, раскрытие) с последнего сброса флага: по нему
    /// вид просит кадр, не сравнивая копию `NavState`.
    pub(crate) changed: bool,
}

impl<'l, 'n, 's, A: Clone> Session<'l, 'n, 's, A> {
    /// Строки всего `Nav` в режиме `mode` (`Sidebar`).
    pub(crate) fn new(lookup: &'l Lookup<'n, A>, state: &'s mut NavState, mode: NavMode) -> Self {
        Self::with_source(lookup, state, Source::View(mode))
    }

    /// Строки детей группы `group` (`Rail`); `None` — пустое дерево.
    pub(crate) fn section(
        lookup: &'l Lookup<'n, A>,
        state: &'s mut NavState,
        group: Option<&NavId>,
    ) -> Self {
        Self::with_source(lookup, state, Source::Section(group.cloned()))
    }

    fn with_source(lookup: &'l Lookup<'n, A>, state: &'s mut NavState, source: Source) -> Self {
        let mode = match source {
            Source::View(m) => m,
            Source::Section(_) => NavMode::Expanded,
        };
        let mut s = Self {
            source,
            lookup,
            state,
            mode,
            rows: Vec::new(),
            action: None,
            popup: None,
            changed: false,
        };
        s.rows = s.build_rows();
        s
    }

    fn build_rows(&self) -> Vec<Row> {
        let nodes = self.lookup.nodes();
        match &self.source {
            Source::View(mode) => visible_rows(nodes, self.state, *mode),
            Source::Section(Some(g)) => section_rows(nodes, self.state, g),
            Source::Section(None) => Vec::new(),
        }
    }

    /// Выбрать узел и вернуть его действие (выключенный и без действия — нет).
    pub(crate) fn activate(&mut self, id: &NavId) {
        let is = |s: &NavState| s.selected() == Some(id);
        let was = is(self.state);
        if let Some(a) = activate(self.lookup, self.state, id) {
            self.action = Some(a);
            self.changed |= was != is(self.state);
        }
    }

    /// Раскрыть или свернуть строку (группу или пункт с детьми).
    pub(crate) fn set_expanded(&mut self, id: &NavId, open: bool) {
        let Some(row) = self.rows.iter().find(|r| &r.id == id) else {
            return;
        };
        if !row.expandable || row.expanded == open {
            return;
        }
        match row.kind {
            RowKind::GroupHeader => self.state.set_group_open(id, open),
            RowKind::Item => self.state.set_open(id, open),
        }
        self.changed = true;
        self.rows = self.build_rows();
    }

    /// Есть ли у включённой строки рейки список детей.
    pub(crate) fn has_popup(&self, id: &NavId) -> bool {
        self.mode == NavMode::Mini
            && self.rows.iter().any(|r| &r.id == id && r.enabled)
            && self.lookup.has_children(id)
    }

    /// Клик по строке: пункт с действием выбирается, строка с детьми
    /// раскрывается/сворачивается (контейнер — только это). В рейке список
    /// детей переключает сама строка (`mini::popup`).
    pub(crate) fn click(&mut self, id: &NavId) {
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

    /// Ближайшая к узлу `id` (он сам или предок) включённая строка; узла в
    /// модели нет — `None`. Для возврата фокуса, когда строка с ним пропала.
    pub(crate) fn nearest_row(&self, id: &NavId) -> Option<&NavId> {
        self.lookup
            .self_and_ancestors(id)
            .find(|a| self.rows.iter().any(|r| &r.id == *a && r.enabled))
    }
}
