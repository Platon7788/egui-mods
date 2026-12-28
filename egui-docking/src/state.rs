//! Состояние дока: дерево, плавающие группы, фокус, разворот и
//! программные операции (перенос, сплит, вынос, возврат, удаление).

use egui::{Pos2, Rect, Vec2};
use egui_tabs::TabItem;

use crate::tree::{self, Group, Node};
use crate::types::{DockPanel, GroupId, PanelId};

/// Доля новой части по умолчанию для программных операций (совпадает с
/// `DockConfig::default()`).
pub(crate) const DEFAULT_FRACS: Fracs = Fracs {
    group: 0.5,
    edge: 0.25,
};

/// Доли новой части при сплите: у группы и у края области.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Fracs {
    pub group: f32,
    pub edge: f32,
}

/// Группа в плавающем окне.
pub(crate) struct Floating<T: TabItem> {
    pub group: Group<T>,
    /// Левый верхний угол окна (экранные точки).
    pub pos: Pos2,
    /// Размер окна.
    pub size: Vec2,
    /// Группа дерева, откуда панель вынесли (для «вернуть в док»).
    pub home: Option<GroupId>,
    /// Записать `pos`/`size` в состояние `egui-window` перед показом
    /// (новое окно, восстановленная раскладка).
    pub pending_geometry: bool,
    /// Поднять окно над остальными при ближайшем показе.
    pub pending_front: bool,
    /// Заголовок окна: перезаписывается только при смене (без выделения
    /// строки на каждом кадре).
    pub title: String,
    /// Окно свёрнуто до заголовка (по результату показа; при восстановлении
    /// раскладки — запрошенное состояние).
    pub collapsed: bool,
}

impl<T: TabItem> Floating<T> {
    /// Новое окно: геометрия записывается в `egui-window` и окно
    /// поднимается при ближайшем показе.
    pub fn new(group: Group<T>, pos: Pos2, size: Vec2, home: Option<GroupId>) -> Self {
        Self {
            group,
            pos,
            size,
            home,
            pending_geometry: true,
            pending_front: true,
            title: String::new(),
            collapsed: false,
        }
    }
}

/// Прямоугольники кадра — для hit-test целей сброса и запросов API.
#[derive(Clone, Debug)]
pub(crate) struct FrameCache {
    pub area: Rect,
    /// Группы: id, весь прямоугольник, лента вкладок, плавающая ли.
    pub groups: Vec<GroupHit>,
    /// Плавающие окна целиком (с заголовком).
    pub windows: Vec<(GroupId, Rect, egui::LayerId)>,
    pub splitters: Vec<Rect>,
    pub split_owner: Option<egui::Id>,
    /// Изменённая геометрия публикуется для сохранения при завершении жеста.
    pub split_dirty: bool,
    /// Начало жеста разделителя: (id, доля до жеста, смещение захвата от центра полосы).
    pub split_origin: Option<(egui::Id, f32, f32)>,
    /// Группа, чья лента держала клавиатурный фокус на прошлом кадре: фокус
    /// дока следует за переходом, а не перетирает позднейший клик.
    pub kb_focus: Option<GroupId>,
    /// Разворот снят, чтобы показать панель другой группы
    /// (`DockState::reveal`): ближайший кадр сообщит `MaximizeToggled(None)`.
    pub restored: bool,
    /// Плавающие окна от заднего к переднему по порядку слоёв egui на
    /// последнем кадре (пусто, пока окна не показывались).
    pub z_order: Vec<GroupId>,
    /// Буфер для нового порядка окон (без выделения на каждом кадре).
    pub z_scratch: Vec<GroupId>,
    /// В этом кадре окну выдан запрос «поднять» (`pending_front`): egui
    /// применяет его в конце прохода, порядок слоёв виден кадром позже.
    pub z_raise: bool,
    /// Перебазирование порядка после восстановления раскладки: `1` — ждём
    /// кадра, где выдан подъём; `2` — подъём выдан, следующий кадр принимает
    /// порядок слоёв как базу без события (старые слои с теми же id в
    /// памяти egui давали бы ложную перестановку).
    pub z_rebase: u8,
    /// Окна, которые восстановленная раскладка поднимает по одному за кадр
    /// (от заднего к переднему). egui при нескольких подъёмах в одном кадре
    /// сохраняет прежний относительный порядок слоёв, поэтому подъём
    /// последовательный.
    pub z_queue: Vec<GroupId>,
}

impl Default for FrameCache {
    fn default() -> Self {
        Self {
            area: Rect::NOTHING,
            groups: Vec::new(),
            windows: Vec::new(),
            splitters: Vec::new(),
            split_owner: None,
            split_dirty: false,
            split_origin: None,
            kb_focus: None,
            restored: false,
            z_order: Vec::new(),
            z_scratch: Vec::new(),
            z_raise: false,
            z_rebase: 0,
            z_queue: Vec::new(),
        }
    }
}

#[derive(Copy, Clone, Debug)]
pub(crate) struct GroupHit {
    pub id: GroupId,
    pub rect: Rect,
    pub strip: Rect,
    pub floating: bool,
}

/// Идёт перетаскивание: вкладка (`panel`) или плавающее окно целиком.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct DragOp {
    pub source: GroupId,
    pub panel: Option<PanelId>,
    pub owner: Option<egui::Id>,
}

/// Состояние дока: дерево сплитов с группами вкладок, плавающие окна,
/// фокус и развёрнутая группа.
///
/// Храните его у себя между кадрами и отдавайте в [`crate::dock_area`].
/// Раскладку сохраняет [`Self::layout`] / восстанавливает
/// [`Self::from_layout`] (фича `serde` — `Serialize`/`Deserialize` для
/// [`crate::DockLayout`]).
pub struct DockState<T: TabItem> {
    pub(crate) root: Option<Node<T>>,
    pub(crate) floating: Vec<Floating<T>>,
    pub(crate) next_id: u64,
    pub(crate) maximized: Option<GroupId>,
    pub(crate) focused: Option<GroupId>,
    pub(crate) drag: Option<DragOp>,
    pub(crate) cache: FrameCache,
    /// Окончательно удалённые окна: очистить память egui при следующем показе.
    pub(crate) retired_windows: Vec<GroupId>,
    pub(crate) drag_panels: Vec<PanelId>,
    pub(crate) tab_config_cache: Option<(
        egui_tabs::TabControlConfig,
        bool,
        egui_tabs::TabControlConfig,
    )>,
}

impl<T: TabItem + std::fmt::Debug> std::fmt::Debug for DockState<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DockState")
            .field("root", &self.root)
            .field(
                "floating",
                &self.floating.iter().map(|f| &f.group).collect::<Vec<_>>(),
            )
            .field("maximized", &self.maximized)
            .field("focused", &self.focused)
            .field("dragging", &self.drag.is_some())
            .finish_non_exhaustive()
    }
}

impl<T: TabItem> Default for DockState<T> {
    fn default() -> Self {
        Self::empty_from(1)
    }
}

impl<T: TabItem> DockState<T> {
    pub(crate) fn empty_from(next_id: u64) -> Self {
        Self {
            root: None,
            floating: Vec::new(),
            next_id: next_id.max(1),
            maximized: None,
            focused: None,
            drag: None,
            cache: FrameCache::default(),
            retired_windows: Vec::new(),
            drag_panels: Vec::new(),
            tab_config_cache: None,
        }
    }

    /// Док с одной группой из `panels` (пустой итератор — пустой док).
    pub fn new(panels: impl IntoIterator<Item = DockPanel<T>>) -> Self {
        let mut s = Self::default();
        let mut g = s.new_group();
        for p in panels {
            g.tabs.add(p);
        }
        if !g.tabs.is_empty() {
            s.root = Some(Node::leaf(g));
        }
        s
    }

    pub(crate) fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    pub(crate) fn new_group(&mut self) -> Group<T> {
        let id = GroupId(self.alloc_id());
        Group::new(id)
    }

    // ─── Запросы ──────────────────────────────────────────────────────

    /// Первая (левая верхняя) группа дерева.
    #[must_use]
    pub fn root_group(&self) -> Option<GroupId> {
        self.root.as_ref().map(|r| r.first_group().id)
    }

    /// Группы дерева в порядке обхода (слева направо, сверху вниз). Ленивый
    /// обход без выделения памяти под список.
    pub fn docked_groups(&self) -> impl Iterator<Item = GroupId> + '_ {
        self.root.iter().flat_map(Node::group_iter).map(|g| g.id)
    }

    /// Группы плавающих окон в порядке хранения (порядок слоёв на экране —
    /// в [`Self::layout`]: окна там от заднего к переднему).
    pub fn floating_groups(&self) -> impl ExactSizeIterator<Item = GroupId> + '_ {
        self.floating.iter().map(|f| f.group.id)
    }

    pub(crate) fn group(&self, gid: GroupId) -> Option<&Group<T>> {
        self.root
            .as_ref()
            .and_then(|r| r.find(gid))
            .or_else(|| self.floating.iter().map(|f| &f.group).find(|g| g.id == gid))
    }

    pub(crate) fn group_mut(&mut self, gid: GroupId) -> Option<&mut Group<T>> {
        if let Some(g) = self.root.as_mut().and_then(|r| r.find_mut(gid)) {
            return Some(g);
        }
        self.floating
            .iter_mut()
            .map(|f| &mut f.group)
            .find(|g| g.id == gid)
    }

    /// Панели группы в порядке ленты (пусто — группы нет). Итератор
    /// заимствует док: чтобы менять док в цикле, соберите id в `Vec`.
    pub fn group_panels(&self, gid: GroupId) -> impl Iterator<Item = PanelId> + '_ {
        self.group(gid)
            .into_iter()
            .flat_map(|g| g.tabs.iter().map(|(_, p)| p.id()))
    }

    /// Активная панель группы.
    #[must_use]
    pub fn active_panel(&self, gid: GroupId) -> Option<PanelId> {
        self.group(gid).and_then(Group::active_panel)
    }

    /// Группа, где лежит панель.
    #[must_use]
    pub fn group_of(&self, pid: PanelId) -> Option<GroupId> {
        self.locate(pid).map(|(g, _)| g)
    }

    pub(crate) fn locate(&self, pid: PanelId) -> Option<(GroupId, egui_tabs::TabId)> {
        self.root
            .as_ref()
            .and_then(|r| r.find_panel(pid))
            .or_else(|| {
                self.floating
                    .iter()
                    .find_map(|f| f.group.tab_of(pid).map(|t| (f.group.id, t)))
            })
    }

    /// Группа — плавающее окно.
    #[must_use]
    pub fn is_floating(&self, gid: GroupId) -> bool {
        self.floating.iter().any(|f| f.group.id == gid)
    }

    /// Панель по id.
    #[must_use]
    pub fn panel(&self, pid: PanelId) -> Option<&DockPanel<T>> {
        let (g, t) = self.locate(pid)?;
        self.group(g)?.tabs.get(t)
    }

    /// Панель по id (мутабельно: данные и флаги).
    pub fn panel_mut(&mut self, pid: PanelId) -> Option<&mut DockPanel<T>> {
        let (g, t) = self.locate(pid)?;
        self.group_mut(g)?.tabs.get_mut(t)
    }

    /// Все панели: дерево (по группам и порядку лент), затем окна. Группы
    /// обходятся лениво, без промежуточного списка всех групп.
    pub fn panels(&self) -> impl Iterator<Item = &DockPanel<T>> {
        self.root
            .iter()
            .flat_map(Node::group_iter)
            .chain(self.floating.iter().map(|f| &f.group))
            .flat_map(|g| g.tabs.iter().map(|(_, p)| p))
    }

    /// Число панелей (без выделения памяти).
    #[must_use]
    pub fn panel_count(&self) -> usize {
        self.root.as_ref().map_or(0, Node::panel_count)
            + self
                .floating
                .iter()
                .map(|f| f.group.tabs.len())
                .sum::<usize>()
    }

    /// Есть ли панель.
    #[must_use]
    pub fn contains(&self, pid: PanelId) -> bool {
        self.locate(pid).is_some()
    }

    /// Док пуст (ни дерева, ни окон).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.root.is_none() && self.floating.is_empty()
    }

    /// Группа в фокусе (последняя, где нажимали мышью / активировали).
    #[must_use]
    pub fn focused_group(&self) -> Option<GroupId> {
        self.focused.filter(|&g| self.group(g).is_some())
    }

    /// Активная панель группы в фокусе.
    #[must_use]
    pub fn focused_panel(&self) -> Option<PanelId> {
        self.focused_group().and_then(|g| self.active_panel(g))
    }

    /// Развёрнутая на всю область группа.
    #[must_use]
    pub fn maximized(&self) -> Option<GroupId> {
        self.maximized
    }

    /// Прямоугольник группы на прошлом кадре (для окна — его тело).
    #[must_use]
    pub fn group_rect(&self, gid: GroupId) -> Option<Rect> {
        self.cache
            .groups
            .iter()
            .find(|g| g.id == gid)
            .map(|g| g.rect)
    }

    /// Лента вкладок группы на прошлом кадре.
    #[must_use]
    pub fn strip_rect(&self, gid: GroupId) -> Option<Rect> {
        self.cache
            .groups
            .iter()
            .find(|g| g.id == gid)
            .map(|g| g.strip)
    }

    /// Вся область дока на прошлом кадре.
    #[must_use]
    pub fn area_rect(&self) -> Rect {
        self.cache.area
    }

    /// Разделители сплитов на прошлом кадре (в порядке обхода).
    #[must_use]
    pub fn splitter_rects(&self) -> &[Rect] {
        &self.cache.splitters
    }

    /// Идёт перетаскивание панели или окна по целям докинга.
    #[must_use]
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Забыть UI-память плавающих окон перед окончательным удалением дока.
    /// Вызывать в том же `Ui` и с тем же `id_salt`, что `dock_area`.
    /// Данные панелей сохраняются; временное скрытие не требует очистки.
    pub fn forget_ui_state(
        &mut self,
        ui: &egui::Ui,
        id_salt: impl std::hash::Hash + std::fmt::Debug,
    ) {
        let area_id = ui.make_persistent_id(id_salt);
        for gid in self
            .floating
            .iter()
            .map(|f| f.group.id)
            .chain(self.retired_windows.iter().copied())
        {
            egui_window::WindowPanel::forget(ui.ctx(), (area_id, "dock-float", gid.0));
        }
        if let Some(op) = self.drag.take()
            && op.owner.is_some()
            && ui.ctx().dragged_id() == op.owner
        {
            ui.ctx().stop_dragging();
        }
        if self.cache.split_owner.is_some() && ui.ctx().dragged_id() == self.cache.split_owner {
            ui.ctx().stop_dragging();
        }
        self.retired_windows.clear();
        self.drag_panels.clear();
        self.cache = FrameCache::default();
    }

    /// Убрать опустевшую группу (из дерева или окно).
    pub(crate) fn prune(&mut self, gid: GroupId) {
        if self.group(gid).is_some_and(|g| !g.tabs.is_empty()) {
            return;
        }
        if let Some(i) = self.floating.iter().position(|f| f.group.id == gid) {
            self.floating.remove(i);
            self.retired_windows.push(gid);
        } else if let Some(root) = self.root.take() {
            self.root = tree::remove_group(root, gid).0;
        }
        if self.maximized == Some(gid) {
            self.maximized = None;
        }
        if self.focused == Some(gid) {
            self.focused = None;
        }
        if self.drag.is_some_and(|d| d.source == gid) {
            self.drag = None;
        }
    }

    /// Забрать все панели (дерево по порядку обхода, затем окна); док
    /// остаётся пустым.
    pub(crate) fn take_all_panels(&mut self) -> Vec<DockPanel<T>> {
        let mut out = Vec::new();
        fn walk<T: TabItem>(n: Node<T>, out: &mut Vec<DockPanel<T>>) {
            match n {
                Node::Leaf(mut g) => out.extend(g.drain()),
                Node::Split { a, b, .. } => {
                    walk(*a, out);
                    walk(*b, out);
                }
            }
        }
        if let Some(r) = self.root.take() {
            walk(r, &mut out);
        }
        for mut f in std::mem::take(&mut self.floating) {
            self.retired_windows.push(f.group.id);
            out.extend(f.group.drain());
        }
        self.maximized = None;
        self.focused = None;
        self.drag = None;
        out
    }
}

/// Позиция и размер окна из `rect`: неконечное — по умолчанию.
pub(crate) fn sanitize_float_rect(rect: Rect) -> (Pos2, Vec2) {
    use egui_mods_core::sanitize::{finite_or, is_positive_size};
    let pos = Pos2::new(finite_or(rect.min.x, 80.0), finite_or(rect.min.y, 80.0));
    let size = if is_positive_size(rect.size()) {
        rect.size()
    } else {
        Vec2::new(360.0, 260.0)
    };
    (pos, size)
}
