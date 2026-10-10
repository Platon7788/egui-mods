//! Дерево раскладки: бинарные сплиты и листья-группы вкладок.
//!
//! Деревья дока маленькие (единицы–десятки групп), поэтому операции —
//! простые рекурсивные преобразования по значению: без арены, без
//! «дыр» и индексов, которые надо поддерживать.

use egui::{Rect, Vec2};
use egui_tabs::{TabControl, TabId, TabItem};

use crate::types::{DockPanel, GroupId, PanelId, SplitAxis};

/// Группа вкладок: лист дерева или содержимое плавающего окна.
pub(crate) struct Group<T: TabItem> {
    pub id: GroupId,
    pub tabs: TabControl<DockPanel<T>>,
}

impl<T: TabItem> Group<T> {
    pub fn new(id: GroupId) -> Self {
        Self {
            id,
            tabs: TabControl::new(format!("dock-group-{}", id.0)),
        }
    }

    /// Вкладка панели `pid` в этой группе.
    pub fn tab_of(&self, pid: PanelId) -> Option<TabId> {
        self.tabs.find_id(|p| p.id() == pid)
    }

    /// Панель активной вкладки.
    pub fn active_panel(&self) -> Option<PanelId> {
        self.tabs
            .active()
            .and_then(|t| self.tabs.get(t))
            .map(DockPanel::id)
    }

    /// Добавить панель в конец и сделать активной.
    pub fn push_active(&mut self, p: DockPanel<T>) -> TabId {
        let t = self.tabs.add(p);
        self.tabs.set_active(t);
        t
    }

    /// Забрать все панели в порядке хранения ленты.
    pub fn drain(&mut self) -> Vec<DockPanel<T>> {
        self.tabs.take_all_items()
    }

    /// Все панели группы разрешают докинг.
    pub fn all_can_dock(&self) -> bool {
        self.tabs.iter().all(|(_, p)| p.can_dock())
    }
}

impl<T: TabItem + std::fmt::Debug> std::fmt::Debug for Group<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Group")
            .field("id", &self.id)
            .field("tabs", &self.tabs)
            .finish()
    }
}

/// Узел дерева.
///
/// Крупный TabControl хранится отдельно: рекурсивные преобразования
/// перемещают компактные узлы, не копии максимального enum на стеке.
pub(crate) enum Node<T: TabItem> {
    Leaf(Box<Group<T>>),
    Split {
        /// Стабильный (в пределах состояния) id — ключ `egui::Id`
        /// разделителя.
        id: u64,
        axis: SplitAxis,
        /// Доля первого ребёнка, `0..=1` (нормализуется при раскладке).
        ratio: f32,
        /// Производный минимум: обновляется одним postorder обходом на кадр.
        min_size: Vec2,
        a: Box<Node<T>>,
        b: Box<Node<T>>,
    },
}

impl<T: TabItem + std::fmt::Debug> std::fmt::Debug for Node<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Leaf(g) => g.fmt(f),
            Self::Split {
                axis, ratio, a, b, ..
            } => f
                .debug_struct("Split")
                .field("axis", axis)
                .field("ratio", ratio)
                .field("a", a)
                .field("b", b)
                .finish(),
        }
    }
}

impl<T: TabItem> Node<T> {
    pub fn leaf(group: Group<T>) -> Self {
        Self::Leaf(Box::new(group))
    }
    /// Холодный путь структурной операции: не допускаем дерево глубже
    /// стандартного бюджета восстановления и рекурсивного Drop.
    pub fn can_split(&self) -> bool {
        fn size<T: TabItem>(node: &Node<T>) -> (usize, usize) {
            match node {
                Node::Leaf(_) => (1, 1),
                Node::Split { a, b, .. } => {
                    let (da, na) = size(a);
                    let (db, nb) = size(b);
                    (1 + da.max(db), 1 + na + nb)
                }
            }
        }
        let (depth, nodes) = size(self);
        let limits = crate::LayoutLimits::default();
        depth < limits.max_depth && nodes.saturating_add(2) <= limits.max_nodes
    }
    /// Число панелей во всех листьях.
    pub fn panel_count(&self) -> usize {
        match self {
            Self::Leaf(g) => g.tabs.len(),
            Self::Split { a, b, .. } => a.panel_count() + b.panel_count(),
        }
    }

    /// Ленивый обход групп слева направо / сверху вниз.
    pub fn group_iter(&self) -> GroupIter<'_, T> {
        GroupIter { stack: vec![self] }
    }

    /// Группы слева направо / сверху вниз.
    pub fn groups<'a>(&'a self, out: &mut Vec<&'a Group<T>>) {
        match self {
            Self::Leaf(g) => out.push(g),
            Self::Split { a, b, .. } => {
                a.groups(out);
                b.groups(out);
            }
        }
    }

    pub fn first_group(&self) -> &Group<T> {
        match self {
            Self::Leaf(g) => g,
            Self::Split { a, .. } => a.first_group(),
        }
    }

    pub fn first_group_mut(&mut self) -> &mut Group<T> {
        match self {
            Self::Leaf(g) => g,
            Self::Split { a, .. } => a.first_group_mut(),
        }
    }

    pub fn find(&self, gid: GroupId) -> Option<&Group<T>> {
        match self {
            Self::Leaf(g) => (g.id == gid).then_some(g),
            Self::Split { a, b, .. } => a.find(gid).or_else(|| b.find(gid)),
        }
    }

    pub fn find_mut(&mut self, gid: GroupId) -> Option<&mut Group<T>> {
        match self {
            Self::Leaf(g) => (g.id == gid).then_some(g),
            Self::Split { a, b, .. } => a.find_mut(gid).or_else(|| b.find_mut(gid)),
        }
    }

    /// Группа, где лежит панель.
    pub fn find_panel(&self, pid: PanelId) -> Option<(GroupId, TabId)> {
        match self {
            Self::Leaf(g) => g.tab_of(pid).map(|t| (g.id, t)),
            Self::Split { a, b, .. } => a.find_panel(pid).or_else(|| b.find_panel(pid)),
        }
    }

    /// Минимальная протяжённость узла по оси `axis`.
    pub fn min_extent(&self, axis: SplitAxis, min: Vec2) -> f32 {
        match self {
            Self::Leaf(_) => match axis {
                SplitAxis::Horizontal => min.x,
                SplitAxis::Vertical => min.y,
            },
            Self::Split { min_size, .. } => match axis {
                SplitAxis::Horizontal => min_size.x,
                SplitAxis::Vertical => min_size.y,
            },
        }
    }

    /// Все минимумы за O(числа узлов), включая сильно перекошенное дерево.
    pub fn refresh_min_size(&mut self, min: Vec2, splitter: f32) -> Vec2 {
        match self {
            Self::Leaf(_) => min,
            Self::Split {
                axis,
                min_size,
                a,
                b,
                ..
            } => {
                let a = a.refresh_min_size(min, splitter);
                let b = b.refresh_min_size(min, splitter);
                *min_size = match axis {
                    SplitAxis::Horizontal => Vec2::new(a.x + b.x + splitter, a.y.max(b.y)),
                    SplitAxis::Vertical => Vec2::new(a.x.max(b.x), a.y + b.y + splitter),
                };
                *min_size
            }
        }
    }
}

/// Ленивый обход групп дерева ([`Node::group_iter`]).
pub(crate) struct GroupIter<'a, T: TabItem> {
    stack: Vec<&'a Node<T>>,
}

impl<'a, T: TabItem> Iterator for GroupIter<'a, T> {
    type Item = &'a Group<T>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            match self.stack.pop()? {
                Node::Leaf(g) => return Some(g),
                Node::Split { a, b, .. } => {
                    self.stack.push(b);
                    self.stack.push(a);
                }
            }
        }
    }
}

/// Убрать лист `gid`: родительский сплит заменяется вторым ребёнком.
/// Возвращает новый узел (`None` — удалён весь узел) и снятую группу.
pub(crate) fn remove_group<T: TabItem>(
    node: Node<T>,
    gid: GroupId,
) -> (Option<Node<T>>, Option<Group<T>>) {
    match node {
        Node::Leaf(g) if g.id == gid => (None, Some(*g)),
        leaf @ Node::Leaf(_) => (Some(leaf), None),
        Node::Split {
            id,
            axis,
            ratio,
            a,
            b,
            ..
        } => {
            let (na, ga) = remove_group(*a, gid);
            if ga.is_some() {
                let node = match na {
                    Some(na) => rebuild(id, axis, ratio, na, *b),
                    None => *b,
                };
                return (Some(node), ga);
            }
            let na = na.expect("лист без совпадения остаётся на месте");
            let (nb, gb) = remove_group(*b, gid);
            let node = match nb {
                Some(nb) => rebuild(id, axis, ratio, na, nb),
                None => na,
            };
            (Some(node), gb)
        }
    }
}

fn rebuild<T: TabItem>(id: u64, axis: SplitAxis, ratio: f32, a: Node<T>, b: Node<T>) -> Node<T> {
    Node::Split {
        id,
        axis,
        ratio,
        min_size: Vec2::ZERO,
        a: Box::new(a),
        b: Box::new(b),
    }
}

/// Заменить лист `gid` сплитом «лист + `new`». `new_first` — новая часть
/// слева / сверху; `frac` — её доля. Если листа нет, `new` остаётся в
/// `slot` (вызывающий решит, что с ним делать).
pub(crate) fn split_group<T: TabItem>(
    node: Node<T>,
    gid: GroupId,
    axis: SplitAxis,
    new_first: bool,
    frac: f32,
    split_id: u64,
    slot: &mut Option<Node<T>>,
) -> Node<T> {
    match node {
        Node::Leaf(g) if g.id == gid => match slot.take() {
            Some(new) => wrap(Node::Leaf(g), new, axis, new_first, frac, split_id),
            None => Node::Leaf(g),
        },
        leaf @ Node::Leaf(_) => leaf,
        Node::Split {
            id,
            axis: ax,
            ratio,
            a,
            b,
            ..
        } => {
            let a = split_group(*a, gid, axis, new_first, frac, split_id, slot);
            let b = split_group(*b, gid, axis, new_first, frac, split_id, slot);
            rebuild(id, ax, ratio, a, b)
        }
    }
}

/// Сплит из старого узла и новой части.
pub(crate) fn wrap<T: TabItem>(
    old: Node<T>,
    new: Node<T>,
    axis: SplitAxis,
    new_first: bool,
    frac: f32,
    split_id: u64,
) -> Node<T> {
    if new_first {
        rebuild(split_id, axis, frac, new, old)
    } else {
        rebuild(split_id, axis, 1.0 - frac, old, new)
    }
}

/// Прямоугольники детей сплита и разделителя. `ratio` уже нормализован.
pub(crate) fn split_rects(rect: Rect, axis: SplitAxis, ratio: f32, sw: f32) -> (Rect, Rect, Rect) {
    match axis {
        SplitAxis::Horizontal => {
            let avail = (rect.width() - sw).max(0.0);
            let x = rect.left() + (avail * ratio).round();
            let sw = sw.min(rect.width());
            (
                Rect::from_min_max(rect.min, egui::pos2(x, rect.bottom())),
                Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2(x + sw, rect.bottom())),
                Rect::from_min_max(egui::pos2(x + sw, rect.top()), rect.max),
            )
        }
        SplitAxis::Vertical => {
            let avail = (rect.height() - sw).max(0.0);
            let y = rect.top() + (avail * ratio).round();
            let sw = sw.min(rect.height());
            (
                Rect::from_min_max(rect.min, egui::pos2(rect.right(), y)),
                Rect::from_min_max(egui::pos2(rect.left(), y), egui::pos2(rect.right(), y + sw)),
                Rect::from_min_max(egui::pos2(rect.left(), y + sw), rect.max),
            )
        }
    }
}

/// Доля первого ребёнка с учётом минимальных размеров: `ratio` (NaN — 0.5)
/// зажимается так, чтобы оба ребёнка были не меньше своих минимумов; если
/// места на оба не хватает — делится пропорционально минимумам.
pub(crate) fn clamp_ratio(ratio: f32, avail: f32, min_a: f32, min_b: f32) -> f32 {
    let r = egui_mods_core::sanitize::clamp_or(ratio, 0.0, 1.0, 0.5);
    if avail.is_nan() || avail <= 0.0 {
        return r;
    }
    if min_a + min_b >= avail {
        let sum = min_a + min_b;
        return if sum > 0.0 { min_a / sum } else { r };
    }
    r.clamp(min_a / avail, 1.0 - min_b / avail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_ratio_respects_minimums_and_nan() {
        assert_eq!(clamp_ratio(f32::NAN, 100.0, 0.0, 0.0), 0.5);
        assert_eq!(clamp_ratio(0.0, 100.0, 20.0, 30.0), 0.2);
        assert_eq!(clamp_ratio(1.0, 100.0, 20.0, 30.0), 0.7);
        // Не хватает места на оба минимума — пропорционально им.
        assert!((clamp_ratio(0.9, 40.0, 30.0, 10.0) - 0.75).abs() < 1e-6);
        // Вырожденная область — без деления на ноль.
        assert_eq!(clamp_ratio(0.3, 0.0, 10.0, 10.0), 0.3);
        assert_eq!(clamp_ratio(0.3, f32::NAN, 10.0, 10.0), 0.3);
    }

    #[test]
    fn split_rects_cover_the_rect() {
        let r = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(204.0, 100.0));
        let (a, s, b) = split_rects(r, SplitAxis::Horizontal, 0.5, 4.0);
        assert_eq!(a.width(), 100.0);
        assert_eq!(s.width(), 4.0);
        assert_eq!(b.width(), 100.0);
        assert_eq!(b.right(), r.right());
    }
}
