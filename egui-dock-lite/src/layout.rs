//! Снимок раскладки: только структура и id панелей — без данных `T`.

use std::collections::{HashMap, HashSet, VecDeque};

use egui::{Pos2, Rect, Vec2};
use egui_mods_core::sanitize::clamp_or;
use egui_tabs::TabItem;

use crate::state::{DockState, Floating, sanitize_float_rect};
use crate::tree::{Group, Node};
use crate::types::{DockPanel, PanelId, SplitAxis};

/// Раскладка дока: дерево сплитов с группами (списки [`PanelId`]),
/// плавающие окна и развёрнутая группа.
///
/// Снимок — [`DockState::layout`]; восстановление —
/// [`DockState::from_layout`] (панели создаёт приложение по id) или
/// [`DockState::apply_layout`] (переставить существующие панели). С фичей
/// `serde` — `Serialize`/`Deserialize`; отсутствующие поля берутся по
/// умолчанию.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default)
)]
pub struct DockLayout {
    /// Дерево (`None` — пустой док).
    pub root: Option<LayoutNode>,
    /// Плавающие окна.
    pub floating: Vec<FloatingLayout>,
    /// Развёрнутая группа — по любой её панели.
    pub maximized: Option<PanelId>,
}

/// Бюджет восстановленной раскладки. Ограничение глубины защищает
/// рекурсивные операции и Drop; размер входного JSON ограничивает приложение
/// ещё до десериализации.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutLimits {
    pub max_depth: usize,
    pub max_nodes: usize,
    pub max_panels: usize,
}

impl Default for LayoutLimits {
    fn default() -> Self {
        Self {
            max_depth: 128,
            max_nodes: 4096,
            max_panels: 100_000,
        }
    }
}

/// Отказ до вызовов фабрики и до передачи существующих владельцев.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    DepthLimit,
    NodeLimit,
    PanelLimit,
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Dock layout rejected: {self:?}")
    }
}
impl std::error::Error for LayoutError {}

impl DockLayout {
    /// Итеративная проверка без обхода стека Rust. Повторы panel id
    /// считаются в бюджете; при восстановлении используется первое вхождение.
    pub fn validate(&self, limits: LayoutLimits) -> Result<(), LayoutError> {
        let mut nodes = 0_usize;
        let mut panels = 0_usize;
        let mut pending = Vec::new();
        if let Some(root) = &self.root {
            pending.push((root, 1_usize));
        }
        for floating in &self.floating {
            nodes = nodes.saturating_add(1);
            panels = panels.saturating_add(floating.group.panels.len());
        }
        if nodes > limits.max_nodes {
            return Err(LayoutError::NodeLimit);
        }
        if panels > limits.max_panels {
            return Err(LayoutError::PanelLimit);
        }
        while let Some((node, depth)) = pending.pop() {
            if depth > limits.max_depth {
                return Err(LayoutError::DepthLimit);
            }
            nodes = nodes.saturating_add(1);
            if nodes > limits.max_nodes {
                return Err(LayoutError::NodeLimit);
            }
            match node {
                LayoutNode::Group(g) => {
                    panels = panels.saturating_add(g.panels.len());
                    if panels > limits.max_panels {
                        return Err(LayoutError::PanelLimit);
                    }
                }
                LayoutNode::Split { a, b, .. } => {
                    pending.push((b, depth.saturating_add(1)));
                    pending.push((a, depth.saturating_add(1)));
                }
            }
        }
        Ok(())
    }
}

/// Узел дерева раскладки.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum LayoutNode {
    /// Сплит: `ratio` — доля `a` (`0..=1`; при восстановлении NaN — 0.5).
    Split {
        axis: SplitAxis,
        ratio: f32,
        a: Box<LayoutNode>,
        b: Box<LayoutNode>,
    },
    /// Группа вкладок.
    Group(GroupLayout),
}

/// Группа: панели в порядке ленты и активная.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default)
)]
pub struct GroupLayout {
    pub panels: Vec<PanelId>,
    pub active: Option<PanelId>,
}

/// Плавающее окно: группа и прямоугольник окна.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default)
)]
pub struct FloatingLayout {
    pub group: GroupLayout,
    /// Левый верхний угол, экранные точки.
    pub pos: [f32; 2],
    /// Размер окна.
    pub size: [f32; 2],
}

impl Default for FloatingLayout {
    fn default() -> Self {
        Self {
            group: GroupLayout::default(),
            pos: [80.0, 80.0],
            size: [360.0, 260.0],
        }
    }
}

impl<T: TabItem> DockState<T> {
    /// Снимок раскладки.
    #[must_use]
    pub fn layout(&self) -> DockLayout {
        fn node<T: TabItem>(n: &Node<T>) -> LayoutNode {
            match n {
                Node::Leaf(g) => LayoutNode::Group(group(g)),
                Node::Split {
                    axis, ratio, a, b, ..
                } => LayoutNode::Split {
                    axis: *axis,
                    ratio: clamp_or(*ratio, 0.0, 1.0, 0.5),
                    a: Box::new(node(a)),
                    b: Box::new(node(b)),
                },
            }
        }
        fn group<T: TabItem>(g: &Group<T>) -> GroupLayout {
            GroupLayout {
                panels: g.tabs.iter().map(|(_, p)| p.id()).collect(),
                active: g.active_panel(),
            }
        }
        DockLayout {
            root: self.root.as_ref().map(node),
            floating: self
                .floating
                .iter()
                .map(|f| FloatingLayout {
                    group: group(&f.group),
                    pos: [f.pos.x, f.pos.y],
                    size: [f.size.x, f.size.y],
                })
                .collect(),
            maximized: self
                .maximized
                .and_then(|g| self.group(g))
                .and_then(|g| g.active_panel()),
        }
    }

    /// Док из снимка. `make(id)` создаёт панель по id (`None` — панели
    /// больше нет, она пропускается). Повторы id берутся один раз,
    /// опустевшие группы и сплиты схлопываются, `ratio` и геометрия окон
    /// нормализуются.
    pub fn from_layout(
        layout: &DockLayout,
        make: impl FnMut(PanelId) -> Option<DockPanel<T>>,
    ) -> Self {
        Self::try_from_layout(layout, make).unwrap_or_default()
    }

    /// Проверить стандартный бюджет до фабрики. Ошибка не вызывает `make`.
    pub fn try_from_layout(
        layout: &DockLayout,
        make: impl FnMut(PanelId) -> Option<DockPanel<T>>,
    ) -> Result<Self, LayoutError> {
        layout.validate(LayoutLimits::default())?;
        Ok(Self::from_layout_at(layout, make, 1))
    }

    fn from_layout_at(
        layout: &DockLayout,
        mut make: impl FnMut(PanelId) -> Option<DockPanel<T>>,
        first_id: u64,
    ) -> Self {
        let mut s = Self::empty_from(first_id);
        let mut seen = HashSet::new();
        s.root = layout
            .root
            .as_ref()
            .and_then(|n| s.build_node(n, &mut make, &mut seen));
        for f in &layout.floating {
            if let Some(group) = s.build_group(&f.group, &mut make, &mut seen) {
                let rect = Rect::from_min_size(
                    Pos2::new(f.pos[0], f.pos[1]),
                    Vec2::new(f.size[0], f.size[1]),
                );
                let (pos, size) = sanitize_float_rect(rect);
                s.floating.push(Floating {
                    group,
                    pos,
                    size,
                    home: None,
                    pending_geometry: true,
                    pending_front: false,
                });
            }
        }
        s.maximized = layout
            .maximized
            .and_then(|p| s.root.as_ref().and_then(|r| r.find_panel(p)))
            .map(|(g, _)| g);
        s
    }

    fn build_node(
        &mut self,
        n: &LayoutNode,
        make: &mut impl FnMut(PanelId) -> Option<DockPanel<T>>,
        seen: &mut HashSet<PanelId>,
    ) -> Option<Node<T>> {
        match n {
            LayoutNode::Group(g) => self.build_group(g, make, seen).map(Node::leaf),
            LayoutNode::Split { axis, ratio, a, b } => {
                let a = self.build_node(a, make, seen);
                let b = self.build_node(b, make, seen);
                match (a, b) {
                    (Some(a), Some(b)) => Some(Node::Split {
                        id: self.alloc_id(),
                        axis: *axis,
                        ratio: clamp_or(*ratio, 0.0, 1.0, 0.5),
                        min_size: Vec2::ZERO,
                        a: Box::new(a),
                        b: Box::new(b),
                    }),
                    (a, b) => a.or(b),
                }
            }
        }
    }

    fn build_group(
        &mut self,
        g: &GroupLayout,
        make: &mut impl FnMut(PanelId) -> Option<DockPanel<T>>,
        seen: &mut HashSet<PanelId>,
    ) -> Option<Group<T>> {
        let mut group = self.new_group();
        for &id in &g.panels {
            if !seen.insert(id) {
                continue;
            }
            if let Some(p) = make(id) {
                let active = Some(p.id()) == g.active;
                let t = group.tabs.add(p);
                if active {
                    group.tabs.set_active(t);
                }
            }
        }
        (!group.tabs.is_empty()).then_some(group)
    }

    /// Переставить существующие панели по снимку. Панели, которых нет в
    /// снимке, добавляются в первую группу (или в новый корень); id из
    /// снимка без панели пропускаются. Флаги и данные панелей не меняются.
    pub fn apply_layout(&mut self, layout: &DockLayout) {
        let _ = self.try_apply_layout(layout);
    }

    /// Переставить владельцев без вызовов `TabItem`, после проверки бюджета.
    /// При ошибке существующий док, владельцы и UI-состояние не меняются.
    pub fn try_apply_layout(&mut self, layout: &DockLayout) -> Result<(), LayoutError> {
        layout.validate(LayoutLimits::default())?;
        let mut pool: Vec<_> = self.take_all_panels().into_iter().map(Some).collect();
        let mut indices: HashMap<PanelId, VecDeque<usize>> = HashMap::new();
        for (i, p) in pool.iter().enumerate() {
            if let Some(p) = p {
                indices.entry(p.id()).or_default().push_back(i);
            }
        }
        let mut next = Self::from_layout_at(
            layout,
            |id| {
                indices
                    .get_mut(&id)
                    .and_then(VecDeque::pop_front)
                    .and_then(|i| pool[i].take())
            },
            self.next_id,
        );
        // Не попавшие в снимок — в конец первой группы, без активации.
        for p in pool.into_iter().flatten() {
            if let Some(r) = next.root.as_mut() {
                r.first_group_mut().tabs.add(p);
            } else {
                let mut g = next.new_group();
                g.tabs.add(p);
                next.root = Some(Node::leaf(g));
            }
        }
        next.retired_windows = std::mem::take(&mut self.retired_windows);
        *self = next;
        Ok(())
    }
}
