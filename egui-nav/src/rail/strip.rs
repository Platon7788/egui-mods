//! Рейка `Rail` как данные: строки разделов и закреплённого низа, активный
//! раздел, строка с меткой выбора, клик и клавиатура. Рисует `rail::show`.
//!
//! Раздел — группа `Nav` (не закреплённая). Доступен, если у него есть
//! видимый включённый пункт верхнего уровня или действие группы; иначе
//! виден, но не выбирается и не получает фокус. Пункты верхнего уровня
//! закреплённой группы — кнопки действий, не разделы.

use crate::common::{self, lookup::Lookup};
use crate::keys::{KeyResult, NavKey, step};
use crate::model::{Nav, NavId, NodeRef};
use crate::rows::{Row, RowKind};
use crate::state::NavState;

/// Строки рейки одного кадра и действие, выбранное в нём.
pub(super) struct Strip<'n, A> {
    pub(super) lookup: Lookup<'n, A>,
    /// Разделы в порядке групп.
    pub(super) sections: Vec<Row>,
    /// Кнопки закреплённого низа.
    pub(super) pinned: Vec<Row>,
    /// Действие, выбранное кликом или клавиатурой.
    pub(super) action: Option<A>,
    /// Клик или клавиатура поменяли `NavState`.
    pub(super) changed: bool,
}

impl<'n, A: Clone> Strip<'n, A> {
    pub(super) fn new(nav: &'n Nav<A>) -> Self {
        let lookup = Lookup::new(nav);
        let row = |id: &NavId, enabled: bool| Row {
            id: id.clone(),
            // Одна глубина у всех строк: Left/Right `keys::step` рейка не
            // получает, а Enter даёт `Activate`.
            depth: 0,
            kind: RowKind::Item,
            enabled,
            expandable: false,
            expanded: false,
            has_action: true,
        };
        let (mut sections, mut pinned) = (Vec::new(), Vec::new());
        for n in lookup.nodes() {
            match n.node {
                NodeRef::Group(g) if !n.pinned => {
                    let enabled = g.action.is_some()
                        || lookup
                            .subtree(&n.id)
                            .iter()
                            .any(|c| c.depth == 1 && !c.hidden && is_enabled_item(&c.node));
                    sections.push(row(&n.id, enabled));
                }
                NodeRef::Item(i) if n.pinned && n.depth == 1 && !n.hidden => {
                    pinned.push(row(&n.id, i.enabled));
                }
                _ => {}
            }
        }
        Self {
            lookup,
            sections,
            pinned,
            action: None,
            changed: false,
        }
    }

    /// Все строки по порядку обхода клавиатурой: разделы, затем низ.
    pub(super) fn rows(&self) -> impl Iterator<Item = &Row> {
        self.sections.iter().chain(&self.pinned)
    }

    /// Доступный раздел с id `id`.
    fn enabled_section(&self, id: &NavId) -> bool {
        self.sections.iter().any(|r| r.enabled && &r.id == id)
    }

    /// Раздел узла `id` (группа, в которой он лежит), если он доступный
    /// раздел рейки.
    fn section_of(&self, id: &NavId) -> Option<&NavId> {
        let g = self.lookup.group_node(id)?;
        self.enabled_section(&g.id).then_some(&g.id)
    }

    /// Активный раздел вида `key`: заданный (`NavState::section`), если он
    /// доступный раздел; иначе раздел выбранного пункта; иначе первый
    /// доступный.
    pub(super) fn active(&self, state: &NavState, key: &str) -> Option<NavId> {
        state
            .section(key)
            .filter(|id| self.enabled_section(id))
            .or_else(|| state.selected().and_then(|id| self.section_of(id)))
            .or_else(|| self.sections.iter().find(|r| r.enabled).map(|r| &r.id))
            .cloned()
    }

    /// Строка с меткой выбора: раздел выбранного пункта или кнопка низа, в
    /// которой он лежит; без выбора (или с устаревшим) — активный раздел.
    pub(super) fn marked(&self, state: &NavState, active: Option<&NavId>) -> Option<NavId> {
        let sel = state.selected();
        sel.and_then(|id| self.section_of(id))
            .or_else(|| {
                sel.and_then(|id| {
                    let top = self.lookup.top_of(id)?;
                    self.pinned.iter().any(|r| &r.id == top).then_some(top)
                })
            })
            .or(active)
            .cloned()
    }

    /// Первый выбираемый пункт раздела `section` в порядке обхода: видимый,
    /// включённый, с действием, под включёнными видимыми предками.
    fn first_target(&self, section: &NavId) -> Option<NavId> {
        let mut off_below: Option<usize> = None;
        for n in self.lookup.subtree(section) {
            if let Some(d) = off_below {
                if n.depth > d {
                    continue;
                }
                off_below = None;
            }
            let NodeRef::Item(item) = n.node else {
                continue;
            };
            if n.hidden || !item.enabled {
                off_below = Some(n.depth);
                continue;
            }
            if item.action.is_some() {
                return Some(n.id.clone());
            }
        }
        None
    }

    /// Выбрать узел и запомнить действие.
    fn activate(&mut self, state: &mut NavState, id: &NavId) {
        if let Some(a) = common::activate(&self.lookup, state, id) {
            self.action = Some(a);
            self.changed = true;
        }
    }

    /// Клик (или Enter/Space) по строке `id`: раздел становится активным и
    /// выбирает свой первый пункт (без пунктов — действие группы); кнопка
    /// низа выбирает свой пункт, раздел не меняя. Недоступная строка —
    /// ничего.
    pub(super) fn click(&mut self, state: &mut NavState, key: &str, id: &NavId) {
        if self.enabled_section(id) {
            if state.section(key) != Some(id) {
                state.set_section(key, id);
                self.changed = true;
            }
            let target = self.first_target(id).unwrap_or_else(|| id.clone());
            self.activate(state, &target);
        } else if self.pinned.iter().any(|r| r.enabled && &r.id == id) {
            self.activate(state, id);
        }
    }

    /// Сочетание клавиш выбрало пункт: его раздел становится активным
    /// (пункт закреплённого низа раздел не меняет).
    pub(super) fn follow_selection(&self, state: &mut NavState, key: &str) {
        let Some(section) = state.selected().and_then(|id| self.section_of(id)) else {
            return;
        };
        if state.section(key) != Some(section) {
            let section = section.clone();
            state.set_section(key, &section);
        }
    }

    /// Клавиши навигации по рейке от строки `current`. Возвращает строку,
    /// на которую перенести фокус (если она другая). Left/Right рейка пока
    /// не обрабатывает (сворачивание панели — Задача 10), но съедает, чтобы
    /// фокус не уходил пространственным переходом egui.
    pub(super) fn keys(
        &mut self,
        state: &mut NavState,
        key: &str,
        keys: &[NavKey],
        current: NavId,
    ) -> Option<NavId> {
        let rows: Vec<Row> = self.rows().cloned().collect();
        let start = current.clone();
        let mut cur = current;
        for &k in keys {
            if matches!(k, NavKey::Left | NavKey::Right) {
                continue;
            }
            match step(&rows, Some(&cur), k) {
                KeyResult::Focus(id) => cur = id,
                KeyResult::Activate(id) => self.click(state, key, &id),
                KeyResult::None | KeyResult::Expand(_) | KeyResult::Collapse(_) => {}
            }
        }
        (cur != start).then_some(cur)
    }
}

/// Включённый пункт (не группа).
fn is_enabled_item<A>(node: &NodeRef<'_, A>) -> bool {
    matches!(node, NodeRef::Item(i) if i.enabled)
}
