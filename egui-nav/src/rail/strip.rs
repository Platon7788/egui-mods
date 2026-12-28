//! Рейка `Rail` как данные: строки разделов и закреплённого низа, активный
//! раздел, строка с меткой выбора, клик и клавиатура. Рисует `rail::show`.
//!
//! Раздел — группа `Nav` (не закреплённая). Доступен, если у него есть
//! видимый включённый пункт верхнего уровня или действие группы; иначе
//! виден, но не выбирается и не получает фокус. (Доступен и раздел, где
//! единственный пункт — контейнер с выключенными детьми: клик по нему лишь
//! делает раздел активным, выбрать в нём нечего.) Пункты верхнего уровня
//! закреплённой группы — кнопки действий, не разделы; кнопка без действия
//! (контейнер) недоступна.

use crate::common::{self, lookup::Lookup};
use crate::keys::{KeyResult, NavKey, step};
use crate::model::{NavId, NodeRef};
use crate::rows::{Row, RowKind};
use crate::state::NavState;

/// Строки рейки одного кадра и действие, выбранное в нём.
pub(super) struct Strip<'l, 'n, A> {
    /// Обход модели кадра — общий с панелью дерева.
    pub(super) lookup: &'l Lookup<'n, A>,
    /// Разделы в порядке групп.
    pub(super) sections: Vec<Row>,
    /// Кнопки закреплённого низа.
    pub(super) pinned: Vec<Row>,
    /// Действие, выбранное кликом или клавиатурой.
    pub(super) action: Option<A>,
    /// `NavState` изменён (раздел, выбор) с последнего сброса флага.
    pub(super) changed: bool,
}

impl<'l, 'n, A: Clone> Strip<'l, 'n, A> {
    pub(super) fn new(lookup: &'l Lookup<'n, A>) -> Self {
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
                    // Кнопке без действия нечего делать: не фокусируется и
                    // не нажимается.
                    pinned.push(row(&n.id, i.enabled && i.action.is_some()));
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
    /// включённый, с действием, под включёнными видимыми предками; пункт с
    /// `selectable(false)` — не цель (клик по разделу не «нажимает» кнопку).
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
            if item.action.is_some() && item.selectable {
                return Some(n.id.clone());
            }
        }
        None
    }

    /// Выбрать узел и запомнить действие.
    fn activate(&mut self, state: &mut NavState, id: &NavId) {
        let is = |s: &NavState| s.selected() == Some(id);
        let was = is(state);
        if let Some(a) = common::activate(self.lookup, state, id) {
            self.action = Some(a);
            self.changed |= was != is(state);
        }
    }

    /// Клик (или Enter/Space) по строке `id`: раздел становится активным и
    /// выбирает свой первый пункт (без пунктов — действие группы). Если
    /// выбранный пункт уже лежит в этом разделе, выбор сохраняется и
    /// действия нет (повторный клик по разделу не сбрасывает выбор в его
    /// дереве). Кнопка низа выбирает свой пункт, раздел не меняя.
    /// Недоступная строка — ничего.
    pub(super) fn click(&mut self, state: &mut NavState, key: &str, id: &NavId) {
        if self.enabled_section(id) {
            if state.section(key) != Some(id) {
                state.set_section(key, id);
                self.changed = true;
            }
            let holds = state.selected().and_then(|s| self.section_of(s)) == Some(id);
            if !holds {
                let target = self.first_target(id).unwrap_or_else(|| id.clone());
                self.activate(state, &target);
            }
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
    /// на которую перенести фокус (если она другая), и «перейти в панель»:
    /// `Right` при видимой панели дерева (`panel`) уводит фокус в неё,
    /// остальные клавиши этого кадра после него не применяются. Без панели
    /// `Right`, как и `Left`, съедается без действия — чтобы фокус не уходил
    /// пространственным переходом egui.
    pub(super) fn keys(
        &mut self,
        state: &mut NavState,
        key: &str,
        keys: &[NavKey],
        current: NavId,
        panel: bool,
    ) -> (Option<NavId>, bool) {
        let rows: Vec<Row> = self.rows().cloned().collect();
        let start = current.clone();
        let mut cur = current;
        let mut to_panel = false;
        for &k in keys {
            match k {
                NavKey::Right if panel => {
                    to_panel = true;
                    break;
                }
                NavKey::Left | NavKey::Right => continue,
                _ => {}
            }
            match step(&rows, Some(&cur), k) {
                KeyResult::Focus(id) => cur = id,
                KeyResult::Activate(id) => self.click(state, key, &id),
                KeyResult::None | KeyResult::Expand(_) | KeyResult::Collapse(_) => {}
            }
        }
        ((cur != start).then_some(cur), to_panel)
    }

    /// Точка остановки Tab рейки: строка с фокусом, иначе помеченная
    /// доступная, иначе активный раздел, иначе первая доступная.
    pub(super) fn tab_stop(
        &self,
        is_focused: impl Fn(&NavId) -> bool,
        marked: Option<&NavId>,
        active: Option<&NavId>,
    ) -> Option<NavId> {
        self.rows()
            .find(|r| is_focused(&r.id))
            .or_else(|| self.rows().find(|r| r.enabled && Some(&r.id) == marked))
            .or_else(|| self.rows().find(|r| r.enabled && Some(&r.id) == active))
            .or_else(|| self.rows().find(|r| r.enabled))
            .map(|r| r.id.clone())
    }
}

/// Включённый пункт (не группа).
fn is_enabled_item<A>(node: &NodeRef<'_, A>) -> bool {
    matches!(node, NodeRef::Item(i) if i.enabled)
}
