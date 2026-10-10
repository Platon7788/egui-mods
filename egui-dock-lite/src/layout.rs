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
///
/// Структура `#[non_exhaustive]`: создавайте её через [`Self::default`]
/// (128 / 4096 / 100 000) или [`Self::new`] и меняйте сеттерами
/// ([`Self::max_depth`], [`Self::max_nodes`], [`Self::max_panels`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LayoutLimits {
    /// Наибольшая глубина дерева (корень — глубина 1). Больше —
    /// [`LayoutError::DepthLimit`].
    pub max_depth: usize,
    /// Наибольшее число узлов: сплиты, группы дерева и плавающие группы.
    /// Больше — [`LayoutError::NodeLimit`].
    pub max_nodes: usize,
    /// Наибольшее число вхождений id панелей (повторы считаются). Больше —
    /// [`LayoutError::PanelLimit`].
    pub max_panels: usize,
}

impl LayoutLimits {
    /// Бюджет с явными значениями.
    #[must_use]
    pub const fn new(max_depth: usize, max_nodes: usize, max_panels: usize) -> Self {
        Self {
            max_depth,
            max_nodes,
            max_panels,
        }
    }

    /// Изменить [`Self::max_depth`].
    #[must_use]
    pub const fn max_depth(mut self, max_depth: usize) -> Self {
        self.max_depth = max_depth;
        self
    }

    /// Изменить [`Self::max_nodes`].
    #[must_use]
    pub const fn max_nodes(mut self, max_nodes: usize) -> Self {
        self.max_nodes = max_nodes;
        self
    }

    /// Изменить [`Self::max_panels`].
    #[must_use]
    pub const fn max_panels(mut self, max_panels: usize) -> Self {
        self.max_panels = max_panels;
        self
    }
}

impl Default for LayoutLimits {
    fn default() -> Self {
        Self::new(128, 4096, 100_000)
    }
}

/// Отказ восстановления раскладки. Ошибки бюджета возникают до передачи
/// существующих владельцев и до вызовов фабрики: при ошибке `try_apply_layout*`
/// прежнее состояние не меняется.
///
/// Исключение — [`Self::FactoryIdMismatch`]: она обнаруживается **после**
/// вызовов фабрики. `try_from_layout_with` возвращает созданные панели в
/// [`RestoreError`]; `try_from_layout` их уничтожает.
///
/// Перечисление `#[non_exhaustive]`: в `match` нужна ветка `_`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LayoutError {
    /// Дерево глубже [`LayoutLimits::max_depth`].
    DepthLimit,
    /// Узлов больше [`LayoutLimits::max_nodes`].
    NodeLimit,
    /// Вхождений панелей больше [`LayoutLimits::max_panels`].
    PanelLimit,
    /// Фабрика `make(requested)` вернула панель с другим id (`returned`):
    /// это создало бы дубликат живого [`PanelId`] или потеряло бы место в
    /// раскладке. `try_from_layout*` отказывает целиком (панели возвращает
    /// только `try_from_layout_with`); совместимый вариант
    /// [`DockState::from_layout`] пропускает только такую панель, и она
    /// уничтожается.
    FactoryIdMismatch {
        /// Id, запрошенный раскладкой.
        requested: PanelId,
        /// Id, который вернула фабрика.
        returned: PanelId,
    },
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DepthLimit => f.write_str("dock layout rejected: depth limit exceeded"),
            Self::NodeLimit => f.write_str("dock layout rejected: node limit exceeded"),
            Self::PanelLimit => f.write_str("dock layout rejected: panel limit exceeded"),
            Self::FactoryIdMismatch {
                requested,
                returned,
            } => write!(
                f,
                "dock layout rejected: factory returned panel {} for requested {}",
                returned.0, requested.0
            ),
        }
    }
}
impl std::error::Error for LayoutError {}

impl DockLayout {
    /// Проверить бюджет `limits`. Итеративная проверка без обхода стека
    /// Rust. Повторы panel id считаются в бюджете; при восстановлении
    /// используется первое вхождение.
    ///
    /// # Errors
    /// Превышен один из пределов `limits`.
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

/// Отказ [`DockState::try_from_layout_with`]: причина и **все панели,
/// созданные фабрикой до отказа** (включая панель с чужим id). Ни одна из них
/// не уничтожена: приложение забирает владение через [`Self::into_panels`].
pub struct RestoreError<T: TabItem> {
    error: LayoutError,
    panels: Vec<DockPanel<T>>,
}

impl<T: TabItem> RestoreError<T> {
    /// Причина отказа.
    #[must_use]
    pub fn error(&self) -> LayoutError {
        self.error
    }

    /// Созданные фабрикой панели в порядке вызовов (пусто, если отказ
    /// случился до первого вызова: превышен бюджет).
    #[must_use]
    pub fn panels(&self) -> &[DockPanel<T>] {
        &self.panels
    }

    /// Забрать панели (иначе они уничтожатся вместе с ошибкой).
    #[must_use]
    pub fn into_panels(self) -> Vec<DockPanel<T>> {
        self.panels
    }
}

impl<T: TabItem> std::fmt::Debug for RestoreError<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RestoreError")
            .field("error", &self.error)
            .field("panels", &self.panels.len())
            .finish()
    }
}

impl<T: TabItem> std::fmt::Display for RestoreError<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.error.fmt(f)
    }
}

impl<T: TabItem> std::error::Error for RestoreError<T> {}

/// Id раскладки в порядке обхода (дерево: `a` перед `b`, затем окна), без
/// повторов.
fn layout_ids(layout: &DockLayout) -> Vec<PanelId> {
    fn walk(n: &LayoutNode, out: &mut Vec<PanelId>) {
        match n {
            LayoutNode::Group(g) => out.extend_from_slice(&g.panels),
            LayoutNode::Split { a, b, .. } => {
                walk(a, out);
                walk(b, out);
            }
        }
    }
    let mut all = Vec::new();
    if let Some(n) = &layout.root {
        walk(n, &mut all);
    }
    for f in &layout.floating {
        all.extend_from_slice(&f.group.panels);
    }
    let mut seen = HashSet::new();
    all.retain(|id| seen.insert(*id));
    all
}

type Pool<T> = HashMap<PanelId, DockPanel<T>>;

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
    ///
    /// Совместимый вариант без ошибок: раскладка, не прошедшая стандартный
    /// бюджет [`LayoutLimits::default`], даёт **пустой** док (фабрика не
    /// вызывается), а панель, чей id отличается от запрошенного, не
    /// вставляется и **уничтожается** (остальные панели сохраняются).
    /// Причину отказа и возврат панелей даёт [`Self::try_from_layout_with`].
    pub fn from_layout(
        layout: &DockLayout,
        mut make: impl FnMut(PanelId) -> Option<DockPanel<T>>,
    ) -> Self {
        if layout.validate(LayoutLimits::default()).is_err() {
            return Self::default();
        }
        let mut pool = Pool::new();
        for id in layout_ids(layout) {
            if let Some(p) = make(id)
                && p.id() == id
            {
                pool.insert(id, p);
            }
        }
        Self::build_from_pool(layout, &mut pool, 1)
    }

    /// Проверить стандартный бюджет до фабрики. Ошибка бюджета не вызывает
    /// `make`. Созданные до отказа панели **уничтожаются**; чтобы получить их
    /// обратно, используйте [`Self::try_from_layout_with`].
    ///
    /// # Errors
    /// Бюджет [`LayoutLimits::default`] превышен, либо фабрика вернула
    /// панель с чужим id ([`LayoutError::FactoryIdMismatch`]).
    pub fn try_from_layout(
        layout: &DockLayout,
        make: impl FnMut(PanelId) -> Option<DockPanel<T>>,
    ) -> Result<Self, LayoutError> {
        Self::try_from_layout_with(layout, LayoutLimits::default(), make).map_err(|e| e.error)
    }

    /// Двухфазное строгое восстановление с собственным бюджетом `limits`.
    /// Бюджет проверяется до первого вызова `make`. Фаза 1: `make` вызывается
    /// по всем id раскладки в порядке обхода, id каждой панели должен
    /// совпасть с запрошенным. Фаза 2: строится дерево. Если фабрика вернула
    /// чужой id, вызовы прекращаются, и **все** уже созданные панели
    /// возвращаются в [`RestoreError`] без уничтожения.
    ///
    /// # Errors
    /// Бюджет превышен, либо фабрика вернула панель с id, отличным от
    /// запрошенного ([`LayoutError::FactoryIdMismatch`]; в том числе id
    /// другой панели раскладки, дубликатов `PanelId` не возникает).
    pub fn try_from_layout_with(
        layout: &DockLayout,
        limits: LayoutLimits,
        mut make: impl FnMut(PanelId) -> Option<DockPanel<T>>,
    ) -> Result<Self, RestoreError<T>> {
        layout.validate(limits).map_err(|error| RestoreError {
            error,
            panels: Vec::new(),
        })?;
        let mut made = Vec::new();
        for id in layout_ids(layout) {
            let Some(p) = make(id) else { continue };
            let returned = p.id();
            made.push(p);
            if returned != id {
                return Err(RestoreError {
                    error: LayoutError::FactoryIdMismatch {
                        requested: id,
                        returned,
                    },
                    panels: made,
                });
            }
        }
        let mut pool: Pool<T> = made.into_iter().map(|p| (p.id(), p)).collect();
        Ok(Self::build_from_pool(layout, &mut pool, 1))
    }

    /// Построить док из готового пула (не более одной панели на id).
    fn build_from_pool(layout: &DockLayout, pool: &mut Pool<T>, first_id: u64) -> Self {
        let mut s = Self::empty_from(first_id);
        s.root = layout.root.as_ref().and_then(|n| s.build_node(n, pool));
        for f in &layout.floating {
            if let Some(group) = s.build_group(&f.group, pool) {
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
                    title: String::new(),
                });
            }
        }
        s.maximized = layout
            .maximized
            .and_then(|p| s.root.as_ref().and_then(|r| r.find_panel(p)))
            .map(|(g, _)| g);
        s
    }

    fn build_node(&mut self, n: &LayoutNode, pool: &mut Pool<T>) -> Option<Node<T>> {
        match n {
            LayoutNode::Group(g) => self.build_group(g, pool).map(Node::leaf),
            LayoutNode::Split { axis, ratio, a, b } => {
                let a = self.build_node(a, pool);
                let b = self.build_node(b, pool);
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

    /// Группа из пула: каждый id берётся один раз (повтор уже изъят).
    fn build_group(&mut self, g: &GroupLayout, pool: &mut Pool<T>) -> Option<Group<T>> {
        let mut group = self.new_group();
        for &id in &g.panels {
            if let Some(p) = pool.remove(&id) {
                let active = Some(id) == g.active;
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
    ///
    /// Совместимый вариант без ошибок: раскладка, не прошедшая стандартный
    /// бюджет [`LayoutLimits::default`], **оставляет состояние без
    /// изменений** (молча). Причину отказа сообщает
    /// [`Self::try_apply_layout`].
    pub fn apply_layout(&mut self, layout: &DockLayout) {
        let _ = self.try_apply_layout(layout);
    }

    /// Переставить владельцев без вызовов `TabItem`, после проверки бюджета.
    /// При ошибке существующий док, владельцы и UI-состояние не меняются.
    ///
    /// # Errors
    /// Раскладка превышает бюджет [`LayoutLimits::default`].
    pub fn try_apply_layout(&mut self, layout: &DockLayout) -> Result<(), LayoutError> {
        self.try_apply_layout_with(layout, LayoutLimits::default())
    }

    /// [`Self::try_apply_layout`] с собственным бюджетом `limits`.
    ///
    /// # Errors
    /// Раскладка превышает `limits`; состояние при этом не меняется.
    pub fn try_apply_layout_with(
        &mut self,
        layout: &DockLayout,
        limits: LayoutLimits,
    ) -> Result<(), LayoutError> {
        layout.validate(limits)?;
        let mut old: Vec<_> = self.take_all_panels().into_iter().map(Some).collect();
        let mut indices: HashMap<PanelId, VecDeque<usize>> = HashMap::new();
        for (i, p) in old.iter().enumerate() {
            if let Some(p) = p {
                indices.entry(p.id()).or_default().push_back(i);
            }
        }
        // Пул по id раскладки: панель берётся строго по запрошенному id.
        let mut pool = Pool::new();
        for id in layout_ids(layout) {
            if let Some(p) = indices
                .get_mut(&id)
                .and_then(VecDeque::pop_front)
                .and_then(|i| old[i].take())
            {
                pool.insert(id, p);
            }
        }
        let mut next = Self::build_from_pool(layout, &mut pool, self.next_id);
        // Не попавшие в снимок — в конец первой группы, без активации.
        for p in old.into_iter().flatten() {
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
