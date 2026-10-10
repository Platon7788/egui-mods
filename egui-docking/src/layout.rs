//! Снимок раскладки: только структура и id панелей — без данных `T`.

use std::collections::{HashMap, HashSet, VecDeque};

use egui::{Pos2, Rect, Vec2};
use egui_mods_core::sanitize::clamp_or;
use egui_tabs::TabItem;

use crate::state::{DockState, Floating, sanitize_float_rect};
use crate::tree::{Group, Node};
use crate::types::{DockPanel, GroupId, PanelId, SplitAxis};

/// Версия формата для данных без поля `version` (снимки 0.1).
#[cfg(feature = "serde")]
fn legacy_version() -> u32 {
    1
}

/// Раскладка дока: дерево сплитов с группами (списки [`PanelId`]),
/// плавающие окна и развёрнутая группа.
///
/// Снимок — [`DockState::layout`]; восстановление —
/// [`DockState::from_layout`] (панели создаёт приложение по id) или
/// [`DockState::apply_layout`] (переставить существующие панели). С фичей
/// `serde` — `Serialize`/`Deserialize`; отсутствующие поля берутся по
/// умолчанию, а отсутствующая `version` означает формат 1 (снимки 0.1).
///
/// Структура `#[non_exhaustive]`: собирайте её через [`Self::new`] и
/// сеттер [`Self::with_maximized`] либо читайте из сериализованных данных; поля
/// остаются публичными для чтения и присваивания.
///
/// # Версии формата
/// - `1` — 0.1: `root`, `floating` (группа и геометрия), `maximized`.
/// - `2` — 0.2: `version`; у окон `collapsed` и `home`; окна идут в порядке
///   слоёв от заднего к переднему.
///
/// Версия `0` и версия новее [`Self::VERSION`] отвергаются
/// ([`LayoutError::UnsupportedVersion`]).
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default)
)]
#[non_exhaustive]
pub struct DockLayout {
    /// Версия формата ([`Self::VERSION`] при сохранении; `1`, если
    /// сериализованные данные её не содержат).
    #[cfg_attr(feature = "serde", serde(default = "legacy_version"))]
    pub version: u32,
    /// Дерево (`None` — пустой док).
    pub root: Option<LayoutNode>,
    /// Плавающие окна от заднего к переднему по порядку слоёв.
    pub floating: Vec<FloatingLayout>,
    /// Развёрнутая группа — по любой её панели.
    pub maximized: Option<PanelId>,
}

impl Default for DockLayout {
    fn default() -> Self {
        Self::new(None, Vec::new())
    }
}

impl DockLayout {
    /// Текущая версия формата снимка.
    pub const VERSION: u32 = 2;

    /// Снимок текущей версии без развёрнутой группы.
    #[must_use]
    pub fn new(root: Option<LayoutNode>, floating: Vec<FloatingLayout>) -> Self {
        Self {
            version: Self::VERSION,
            root,
            floating,
            maximized: None,
        }
    }

    /// Развернуть группу, содержащую панель `panel`.
    #[must_use]
    pub fn with_maximized(mut self, panel: PanelId) -> Self {
        self.maximized = Some(panel);
        self
    }
}

/// Бюджет восстановленной раскладки. Ограничение глубины защищает
/// рекурсивные операции и Drop; размер входного JSON ограничивает приложение
/// ещё до десериализации.
///
/// Структура `#[non_exhaustive]`: создавайте её через [`Self::default`]
/// (128 / 4096 / 100 000) или [`Self::new`] и меняйте сеттерами
/// ([`Self::max_depth`], [`Self::max_nodes`], [`Self::max_panels`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

/// Отказ восстановления раскладки. Ошибки версии и бюджета возникают до
/// передачи существующих владельцев и до вызовов фабрики: при ошибке
/// `apply_layout*` прежнее состояние не меняется.
///
/// Исключение — [`Self::FactoryIdMismatch`]: она обнаруживается **после**
/// вызовов фабрики. `from_layout*` возвращает созданные панели в
/// [`RestoreError`].
///
/// Перечисление `#[non_exhaustive]`: в `match` нужна ветка `_`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LayoutError {
    /// Дерево глубже [`LayoutLimits::max_depth`].
    DepthLimit,
    /// Узлов больше [`LayoutLimits::max_nodes`].
    NodeLimit,
    /// Вхождений панелей больше [`LayoutLimits::max_panels`].
    PanelLimit,
    /// Неподдерживаемая версия формата: `0` либо новее
    /// [`DockLayout::VERSION`] (значение — `version` снимка).
    UnsupportedVersion(u32),
    /// Фабрика `make(requested)` вернула панель с другим id (`returned`):
    /// это создало бы дубликат живого [`PanelId`] или потеряло бы место в
    /// раскладке. `from_layout*` отказывает целиком, созданные панели
    /// возвращаются в [`RestoreError`].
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
            Self::UnsupportedVersion(v) => write!(
                f,
                "dock layout rejected: unsupported format version {v} (supported 1..={})",
                DockLayout::VERSION
            ),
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
    /// Проверить версию формата и бюджет `limits`. Итеративная проверка
    /// без обхода стека Rust. Повторы panel id считаются в бюджете; при
    /// восстановлении используется первое вхождение.
    ///
    /// # Errors
    /// [`LayoutError::UnsupportedVersion`] — версия `0` или новее
    /// [`Self::VERSION`]; иначе превышен один из пределов `limits`.
    pub fn validate(&self, limits: LayoutLimits) -> Result<(), LayoutError> {
        if self.version == 0 || self.version > Self::VERSION {
            return Err(LayoutError::UnsupportedVersion(self.version));
        }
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
///
/// Перечисление `#[non_exhaustive]`: в `match` нужна ветка `_`. Собирайте
/// узлы через [`Self::split`] и `From<GroupLayout>`.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum LayoutNode {
    /// Сплит: `ratio` — доля `a` (`0..=1`; при восстановлении NaN — 0.5).
    Split {
        /// Ось разделения.
        axis: SplitAxis,
        /// Доля первого ребёнка `a`.
        ratio: f32,
        /// Первый ребёнок (слева / сверху).
        a: Box<LayoutNode>,
        /// Второй ребёнок (справа / снизу).
        b: Box<LayoutNode>,
    },
    /// Группа вкладок.
    Group(GroupLayout),
}

impl LayoutNode {
    /// Сплит двух узлов; `ratio` — доля `a`.
    #[must_use]
    pub fn split(axis: SplitAxis, ratio: f32, a: impl Into<Self>, b: impl Into<Self>) -> Self {
        Self::Split {
            axis,
            ratio,
            a: Box::new(a.into()),
            b: Box::new(b.into()),
        }
    }
}

impl From<GroupLayout> for LayoutNode {
    fn from(g: GroupLayout) -> Self {
        Self::Group(g)
    }
}

/// Группа: панели в порядке ленты и активная.
///
/// Структура `#[non_exhaustive]`: собирайте через [`Self::new`] и
/// [`Self::with_active`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default)
)]
#[non_exhaustive]
pub struct GroupLayout {
    /// Панели в порядке ленты.
    pub panels: Vec<PanelId>,
    /// Активная панель (`None` — первая добавленная).
    pub active: Option<PanelId>,
}

impl GroupLayout {
    /// Группа из панелей в порядке ленты, без явной активной.
    #[must_use]
    pub fn new(panels: impl IntoIterator<Item = PanelId>) -> Self {
        Self {
            panels: panels.into_iter().collect(),
            active: None,
        }
    }

    /// Назначить активную панель.
    #[must_use]
    pub fn with_active(mut self, panel: PanelId) -> Self {
        self.active = Some(panel);
        self
    }
}

/// Плавающее окно: группа, прямоугольник и состояние окна.
///
/// Структура `#[non_exhaustive]`: собирайте через [`Self::new`] и сеттеры
/// ([`Self::with_collapsed`], [`Self::with_home`]).
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default)
)]
#[non_exhaustive]
pub struct FloatingLayout {
    /// Группа окна.
    pub group: GroupLayout,
    /// Левый верхний угол, экранные точки.
    pub pos: [f32; 2],
    /// Размер окна.
    pub size: [f32; 2],
    /// Окно свёрнуто до заголовка (формат 2; в старых данных `false`).
    pub collapsed: bool,
    /// Панель-«якорь» группы дерева, откуда окно было вынесено (формат 2).
    /// При восстановлении «вернуть в док» ведёт в **текущую** группу этой
    /// панели; если её нет в дереве — в первую группу.
    pub home: Option<PanelId>,
}

impl Default for FloatingLayout {
    fn default() -> Self {
        Self {
            group: GroupLayout::default(),
            pos: [80.0, 80.0],
            size: [360.0, 260.0],
            collapsed: false,
            home: None,
        }
    }
}

impl FloatingLayout {
    /// Окно в прямоугольнике `rect` с группой `group`: развёрнуто, без
    /// «дома».
    #[must_use]
    pub fn new(rect: Rect, group: GroupLayout) -> Self {
        Self {
            group,
            pos: [rect.min.x, rect.min.y],
            size: [rect.width(), rect.height()],
            collapsed: false,
            home: None,
        }
    }

    /// Свернуть окно до заголовка.
    #[must_use]
    pub fn with_collapsed(mut self, collapsed: bool) -> Self {
        self.collapsed = collapsed;
        self
    }

    /// Панель-якорь группы, куда вернёт «вернуть в док».
    #[must_use]
    pub fn with_home(mut self, anchor: PanelId) -> Self {
        self.home = Some(anchor);
        self
    }
}

/// Отказ [`DockState::from_layout_with`]: причина и **все панели,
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
    /// случился до первого вызова: версия или бюджет).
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
    /// Снимок раскладки текущей версии ([`DockLayout::VERSION`]).
    ///
    /// Плавающие окна идут от заднего к переднему по порядку слоёв egui на
    /// последнем кадре (пока окна не показывались — в порядке хранения).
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
            let mut layout = GroupLayout::new(g.tabs.iter().map(|(_, p)| p.id()));
            layout.active = g.active_panel();
            layout
        }
        // Окна без записи в кэше (ещё не показаны) — поверх, в порядке хранения.
        let z = &self.cache.z_order;
        let mut order: Vec<&Floating<T>> = self.floating.iter().collect();
        if z.len() > 1 {
            order.sort_by_key(|f| {
                z.iter()
                    .position(|&g| g == f.group.id)
                    .unwrap_or(usize::MAX)
            });
        }
        let floating = order
            .into_iter()
            .map(|f| FloatingLayout {
                group: group(&f.group),
                // Геометрия копируется как есть: пересчёт через `Rect`
                // искажал бы размер на ULP.
                pos: [f.pos.x, f.pos.y],
                size: [f.size.x, f.size.y],
                collapsed: f.collapsed,
                home: f
                    .home
                    .and_then(|h| self.root.as_ref().and_then(|r| r.find(h)))
                    .and_then(|g| {
                        g.active_panel()
                            .or_else(|| g.tabs.iter().next().map(|(_, p)| p.id()))
                    }),
            })
            .collect();
        let mut layout = DockLayout::new(self.root.as_ref().map(node), floating);
        layout.maximized = self
            .maximized
            .and_then(|g| self.group(g))
            .and_then(|g| g.active_panel());
        layout
    }

    /// Док из снимка со стандартным бюджетом [`LayoutLimits::default`].
    /// Сокращение [`Self::from_layout_with`].
    ///
    /// # Errors
    /// Как у [`Self::from_layout_with`].
    pub fn from_layout(
        layout: &DockLayout,
        make: impl FnMut(PanelId) -> Option<DockPanel<T>>,
    ) -> Result<Self, RestoreError<T>> {
        Self::from_layout_with(layout, LayoutLimits::default(), make)
    }

    /// Двухфазное восстановление дока из снимка с бюджетом `limits`.
    ///
    /// Версия и бюджет проверяются до первого вызова `make`. Фаза 1:
    /// `make(id)` вызывается по всем id раскладки в порядке обхода;
    /// `None` — панели больше нет, она **молча пропускается** (это не
    /// ошибка), иначе её id должен совпасть с запрошенным. Фаза 2: строится
    /// дерево. Повторы id берутся один раз, опустевшие группы и сплиты
    /// схлопываются, `ratio` и геометрия окон нормализуются; окна встают в
    /// порядке снимка (последнее — поверх), `home` окон разрешается в
    /// текущую группу панели-якоря.
    ///
    /// # Errors
    /// [`RestoreError`] несёт причину ([`LayoutError`]) и **все** уже
    /// созданные фабрикой панели (`into_panels()`), ни одна не уничтожена:
    /// - версия снимка новее поддерживаемой, бюджет превышен (фабрика не
    ///   вызывалась);
    /// - фабрика вернула панель с id, отличным от запрошенного
    ///   ([`LayoutError::FactoryIdMismatch`]); вызовы прекращаются.
    pub fn from_layout_with(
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
        // Несколько окон поднимаются по очереди (по кадру на окно): порядок
        // слоёв = порядок снимка, даже если в памяти egui лежат старые слои.
        let stacked = layout.floating.len() > 1;
        for f in &layout.floating {
            if let Some(group) = s.build_group(&f.group, pool) {
                let rect = Rect::from_min_size(
                    Pos2::new(f.pos[0], f.pos[1]),
                    Vec2::new(f.size[0], f.size[1]),
                );
                let (pos, size) = sanitize_float_rect(rect);
                let home: Option<GroupId> = f
                    .home
                    .and_then(|anchor| s.root.as_ref().and_then(|r| r.find_panel(anchor)))
                    .map(|(g, _)| g);
                let mut window = Floating::new(group, pos, size, home);
                window.pending_front = false;
                window.collapsed = f.collapsed;
                s.floating.push(window);
            }
        }
        s.maximized = layout
            .maximized
            .and_then(|p| s.root.as_ref().and_then(|r| r.find_panel(p)))
            .map(|(g, _)| g);
        // Подъём окон по одному за кадр — не действие пользователя: порядок
        // слоёв после него становится базой без `layout_changed`.
        if stacked && s.floating.len() > 1 {
            s.cache.z_rebase = 1;
            s.cache.z_queue = s.floating.iter().map(|f| f.group.id).collect();
        }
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

    /// Переставить существующие панели по снимку со стандартным бюджетом
    /// [`LayoutLimits::default`]. Сокращение [`Self::apply_layout_with`].
    ///
    /// # Errors
    /// Как у [`Self::apply_layout_with`].
    pub fn apply_layout(&mut self, layout: &DockLayout) -> Result<(), LayoutError> {
        self.apply_layout_with(layout, LayoutLimits::default())
    }

    /// Переставить существующих владельцев по снимку без вызовов
    /// `TabItem`, после проверки версии и бюджета `limits`. Панели, которых
    /// нет в снимке, добавляются в конец первой группы (или в новый корень);
    /// id из снимка без панели пропускаются. Флаги и данные панелей не
    /// меняются.
    ///
    /// # Errors
    /// Версия снимка новее поддерживаемой или превышен бюджет `limits`;
    /// существующий док, владельцы и UI-состояние при этом не меняются.
    pub fn apply_layout_with(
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
