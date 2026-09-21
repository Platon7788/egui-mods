//! Арена узлов дерева с генерационными идентификаторами.
//!
//! `NodeId` — пара `(index, generation)`. Удаление узла помечает слот
//! свободным и инкрементирует `generation`, поэтому старый `NodeId` уже
//! *не найдёт* новый узел — это защищает от «висячих» ссылок в UI-состоянии
//! (выделение, курсор), когда структура меняется под ногами. Аналогично
//! `slotmap`, но без внешней зависимости и с минимально нужным API.

use std::num::NonZeroU32;

/// Данные пользователя в узле дерева. Ограничение — только `Send + 'static`
/// не требуется; храним что угодно.
pub trait TreeNode {
    /// Записать текст ячейки в буфер (`out.clear()` в начале — обязательное).
    fn cell(&self, col: usize, out: &mut String);
    /// Стиль строки. `None` — оставляем настройки темы.
    fn row_style(&self) -> Option<egui_vtable::RowStyle> {
        None
    }
    /// Стиль отдельной ячейки — приоритетнее `row_style`.
    fn cell_style(&self, _col: usize) -> Option<egui_vtable::CellStyle> {
        None
    }
    /// Тип содержимого ячейки — Text/Icon/Checkbox/Button. По умолчанию текст.
    fn cell_kind(&self, _col: usize) -> egui_vtable::CellKind {
        egui_vtable::CellKind::Text
    }
    /// Разрешено ли редактирование этой ячейки. Требует
    /// `TreeConfig::text_editable = true` для включения UI.
    fn cell_editable(&self, _col: usize) -> bool {
        false
    }
    /// Регистронезависимый поиск (для фильтрации). По умолчанию — не совпадает
    /// (потребитель включает поиск сам).
    fn matches(&self, _needle: &str) -> bool {
        false
    }
    /// Текст подсказки при наведении на ячейку `col` (виджет покажет
    /// tooltip).
    fn hover_text(&self, _col: usize) -> Option<String> {
        None
    }

    /// Иконка-текстура ячейки — значок exe, миниатюра, аватар процесса.
    ///
    /// В [`egui_vtable::CellKind::Text`] рисуется слева от текста, в
    /// [`egui_vtable::CellKind::Icon`] — вместо глифа. Полный контракт —
    /// [`egui_vtable::TableRow::cell_texture`].
    fn cell_texture(&self, _col: usize) -> Option<egui::TextureId> {
        None
    }
}

/// Идентификатор узла в арене. Копируемый, стабильный до удаления самого узла.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId {
    pub(crate) index: u32,
    pub(crate) generation: NonZeroU32,
}

impl NodeId {
    /// Упаковка в `u64` для использования в `BTreeSet` выделения и т.п.
    #[must_use]
    pub fn to_u64(self) -> u64 {
        (u64::from(self.index) << 32) | u64::from(self.generation.get())
    }
    /// Обратная упаковка. `None`, если generation = 0.
    #[must_use]
    pub fn from_u64(v: u64) -> Option<Self> {
        let generation = NonZeroU32::new(v as u32)?;
        Some(Self {
            index: (v >> 32) as u32,
            generation,
        })
    }
}

pub struct Node<T> {
    pub(crate) data: T,
    pub(crate) parent: Option<NodeId>,
    pub(crate) children: Vec<NodeId>,
    pub(crate) expanded: bool,
    /// Узел раскрываемый, даже если детей ещё нет: ленивое дерево
    /// материализует их только после первого раскрытия.
    pub(crate) expandable: bool,
}

impl<T> Node<T> {
    pub fn data(&self) -> &T {
        &self.data
    }
    pub fn data_mut(&mut self) -> &mut T {
        &mut self.data
    }
    pub fn parent(&self) -> Option<NodeId> {
        self.parent
    }
    pub fn children(&self) -> &[NodeId] {
        &self.children
    }
    pub fn expanded(&self) -> bool {
        self.expanded
    }
    /// Показывать ли треугольник раскрытия (учитывает ленивых родителей).
    pub fn expandable(&self) -> bool {
        self.expandable || !self.children.is_empty()
    }
}

enum Slot<T> {
    Occupied {
        generation: NonZeroU32,
        node: Node<T>,
    },
    Free {
        generation: NonZeroU32,
        next_free: Option<u32>,
    },
}

/// Арена узлов + корень.
pub struct TreeArena<T> {
    slots: Vec<Slot<T>>,
    free_head: Option<u32>,
    roots: Vec<NodeId>,
    /// Монотонно растёт при каждой структурной правке: `add`, `remove`, а
    /// также `toggle_expand`. Служит ключом кэша плоских строк виджета.
    version: u64,
}

impl<T> Default for TreeArena<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free_head: None,
            roots: Vec::new(),
            version: 0,
        }
    }
}

impl<T: TreeNode> TreeArena<T> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Число живых узлов (без слотов в free-list).
    #[must_use]
    pub fn len(&self) -> usize {
        self.slots
            .iter()
            .filter(|s| matches!(s, Slot::Occupied { .. }))
            .count()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Текущий номер версии — растёт при любом структурном изменении.
    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Корневые узлы (в порядке добавления).
    pub fn roots(&self) -> &[NodeId] {
        &self.roots
    }

    /// Данные узла (или `None`, если id устарел).
    #[must_use]
    pub fn get(&self, id: NodeId) -> Option<&Node<T>> {
        match self.slots.get(id.index as usize) {
            Some(Slot::Occupied { generation, node }) if *generation == id.generation => Some(node),
            _ => None,
        }
    }

    /// Мутабельный доступ к данным узла.
    pub fn get_mut(&mut self, id: NodeId) -> Option<&mut Node<T>> {
        match self.slots.get_mut(id.index as usize) {
            Some(Slot::Occupied { generation, node }) if *generation == id.generation => Some(node),
            _ => None,
        }
    }

    /// Добавить корневой узел.
    pub fn add_root(&mut self, data: T) -> NodeId {
        let id = self.alloc(Node {
            data,
            parent: None,
            children: Vec::new(),
            expanded: false,
            expandable: false,
        });
        self.roots.push(id);
        self.version = self.version.wrapping_add(1);
        id
    }

    /// Добавить ребёнка к существующему узлу.
    ///
    /// Возвращает `None`, если `parent` мёртв (был удалён или его слот
    /// пересоздан — поколение не совпадает). В этом случае ни узел не
    /// создаётся, ни `version` не бампится. Игнорирование `None` — тихая
    /// ошибка «узел пропал», отсюда `#[must_use]`.
    #[must_use = "None — parent мёртв; узел не добавлен"]
    pub fn add_child(&mut self, parent: NodeId, data: T) -> Option<NodeId> {
        self.get(parent)?;
        let id = self.alloc(Node {
            data,
            parent: Some(parent),
            children: Vec::new(),
            expanded: false,
            expandable: false,
        });
        if let Some(p) = self.get_mut(parent) {
            p.children.push(id);
        }
        self.version = self.version.wrapping_add(1);
        Some(id)
    }

    /// Удалить узел и всех потомков.
    #[must_use = "false — id уже мёртв; ничего не удалено"]
    pub fn remove(&mut self, id: NodeId) -> bool {
        if self.get(id).is_none() {
            return false;
        }
        // Сначала — отвязать от родителя, ПОКА узел жив (иначе `parent_of`
        // после `free_slot` вернёт `None`, и мы оставим висячий id в детях).
        let parent = self.parent_of(id);
        if let Some(parent_id) = parent {
            if let Some(p) = self.get_mut(parent_id) {
                p.children.retain(|&c| c != id);
            }
        } else {
            self.roots.retain(|&c| c != id);
        }
        // Теперь собираем поддерево и освобождаем все слоты.
        let mut stack = vec![id];
        while let Some(cur) = stack.pop() {
            if let Some(n) = self.get(cur) {
                stack.extend(n.children.iter().copied());
            }
            self.free_slot(cur);
        }
        self.version = self.version.wrapping_add(1);
        true
    }

    /// Родитель узла — снимок без заимствования `Node`.
    fn parent_of(&self, id: NodeId) -> Option<NodeId> {
        self.get(id).and_then(|n| n.parent)
    }

    /// Переключить развёрнутость узла. Возвращает новое значение.
    #[must_use = "None — id мёртв; ничего не переключено"]
    pub fn toggle_expand(&mut self, id: NodeId) -> Option<bool> {
        let n = self.get_mut(id)?;
        n.expanded = !n.expanded;
        let v = n.expanded;
        self.version = self.version.wrapping_add(1);
        Some(v)
    }

    /// Программно задать флаг развёрнутости.
    #[must_use = "false — id мёртв; ничего не изменено"]
    pub fn set_expanded(&mut self, id: NodeId, expanded: bool) -> bool {
        let Some(n) = self.get_mut(id) else {
            return false;
        };
        if n.expanded != expanded {
            n.expanded = expanded;
            self.version = self.version.wrapping_add(1);
        }
        true
    }

    /// Пометить узел раскрываемым, не создавая детей, — для ленивых
    /// деревьев (children приедут в обработчике `expanded`).
    ///
    /// Треугольник рисуется при `expandable || !children.is_empty()`.
    #[must_use = "false — id мёртв; ничего не изменено"]
    pub fn set_expandable(&mut self, id: NodeId, expandable: bool) -> bool {
        let Some(n) = self.get_mut(id) else {
            return false;
        };
        if n.expandable != expandable {
            n.expandable = expandable;
            self.version = self.version.wrapping_add(1);
        }
        true
    }

    // ─── Внутренние ─────────────────────────────────────────────────

    fn alloc(&mut self, node: Node<T>) -> NodeId {
        if let Some(idx) = self.free_head {
            // Переиспользуем свободный слот, поднимая generation.
            let Slot::Free {
                generation,
                next_free,
            } = &self.slots[idx as usize]
            else {
                unreachable!("free_head указывает на не-Free слот");
            };
            let next_free = *next_free;
            let generation = NonZeroU32::new(generation.get().wrapping_add(1))
                .unwrap_or(NonZeroU32::new(1).unwrap());
            self.slots[idx as usize] = Slot::Occupied { generation, node };
            self.free_head = next_free;
            NodeId {
                index: idx,
                generation,
            }
        } else {
            let idx = self.slots.len() as u32;
            let generation = NonZeroU32::new(1).unwrap();
            self.slots.push(Slot::Occupied { generation, node });
            NodeId {
                index: idx,
                generation,
            }
        }
    }

    fn free_slot(&mut self, id: NodeId) {
        let Some(slot) = self.slots.get_mut(id.index as usize) else {
            return;
        };
        let generation = match slot {
            Slot::Occupied { generation, .. } => *generation,
            Slot::Free { .. } => return,
        };
        *slot = Slot::Free {
            generation,
            next_free: self.free_head,
        };
        self.free_head = Some(id.index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct S(String);
    impl TreeNode for S {
        fn cell(&self, _c: usize, out: &mut String) {
            out.clear();
            out.push_str(&self.0);
        }
    }

    #[test]
    fn generation_prevents_stale_ids() {
        let mut a: TreeArena<S> = TreeArena::new();
        let r = a.add_root(S("root".into()));
        assert!(a.get(r).is_some());
        let _ = a.remove(r);
        assert!(a.get(r).is_none(), "старый id не находит узел");
        // Новый узел получает тот же index, но другой generation.
        let r2 = a.add_root(S("root2".into()));
        assert_eq!(r2.index, r.index);
        assert_ne!(r2.generation, r.generation);
        assert!(a.get(r).is_none(), "старый id по-прежнему промахивается");
        assert!(a.get(r2).is_some());
    }

    #[test]
    fn children_and_removal() {
        let mut a: TreeArena<S> = TreeArena::new();
        let r = a.add_root(S("r".into()));
        let c1 = a.add_child(r, S("c1".into())).unwrap();
        let _c11 = a.add_child(c1, S("c11".into())).unwrap();
        let c2 = a.add_child(r, S("c2".into())).unwrap();
        assert_eq!(a.get(r).unwrap().children.len(), 2);
        assert!(a.remove(c1));
        assert_eq!(a.get(r).unwrap().children, vec![c2]);
    }

    #[test]
    fn version_bumps() {
        let mut a: TreeArena<S> = TreeArena::new();
        let v0 = a.version();
        let r = a.add_root(S("r".into()));
        assert!(a.version() > v0);
        let v1 = a.version();
        let _ = a.toggle_expand(r);
        assert!(a.version() > v1);
    }

    #[test]
    fn set_expandable_marks_empty_parent() {
        let mut a: TreeArena<S> = TreeArena::new();
        let r = a.add_root(S("r".into()));
        assert!(!a.get(r).unwrap().expandable());
        assert!(a.set_expandable(r, true));
        assert!(a.get(r).unwrap().expandable());
        let _ = a.add_child(r, S("c".into())).unwrap();
        assert!(a.get(r).unwrap().expandable());
    }
}
