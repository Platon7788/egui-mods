//! Состояние дока: дерево, плавающие группы, фокус, разворот и
//! программные операции (перенос, сплит, вынос, возврат, удаление).

use egui::{Pos2, Rect, Vec2};
use egui_tabs::TabItem;

use crate::tree::{self, Group, Node};
use crate::types::{DockEvent, DockPanel, DockTarget, DropZone, GroupId, PanelId};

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

    /// Группы дерева в порядке обхода (слева направо, сверху вниз).
    #[must_use]
    pub fn docked_groups(&self) -> Vec<GroupId> {
        let mut v = Vec::new();
        if let Some(r) = &self.root {
            r.groups(&mut v);
        }
        v.into_iter().map(|g| g.id).collect()
    }

    /// Группы плавающих окон.
    #[must_use]
    pub fn floating_groups(&self) -> Vec<GroupId> {
        self.floating.iter().map(|f| f.group.id).collect()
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

    /// Панели группы в порядке ленты (пусто — группы нет).
    #[must_use]
    pub fn group_panels(&self, gid: GroupId) -> Vec<PanelId> {
        self.group(gid)
            .map(|g| g.tabs.iter().map(|(_, p)| p.id()).collect())
            .unwrap_or_default()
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

    // ─── Построение и программные операции ───────────────────────────
    //
    // Программные операции — решение приложения: флаги панелей
    // (`allow_docking`/`allow_float`/`closable`) и `docking_enabled` на
    // них не влияют.

    /// Разделить группу `gid`: новая группа из `panels` встаёт со стороны
    /// `zone` и занимает долю `fraction` (NaN — 0.5). `Center` или пустой
    /// `panels` — `None`; у плавающей группы сплита нет — `None`.
    ///
    /// **Отказ поглощает `panels`:** при `None` переданные панели уже
    /// уничтожены. Если их нельзя терять, используйте [`Self::try_split`],
    /// который возвращает их в `Err`.
    #[must_use = "при отказе (None) панели уничтожены; try_split возвращает их"]
    pub fn split(
        &mut self,
        gid: GroupId,
        zone: DropZone,
        fraction: f32,
        panels: impl IntoIterator<Item = DockPanel<T>>,
    ) -> Option<GroupId> {
        self.try_split(gid, zone, fraction, panels).ok()
    }

    /// Вариант `split` с сохранением входных владельцев при отказе.
    /// `Err` возвращает панели в исходном порядке: неверная группа/зона,
    /// пустой набор или структурный бюджет. Старое состояние неизменно.
    pub fn try_split(
        &mut self,
        gid: GroupId,
        zone: DropZone,
        fraction: f32,
        panels: impl IntoIterator<Item = DockPanel<T>>,
    ) -> Result<GroupId, Vec<DockPanel<T>>> {
        let panels: Vec<_> = panels.into_iter().collect();
        let Some((axis, new_first)) = zone.split() else {
            return Err(panels);
        };
        if panels.is_empty()
            || !self
                .root
                .as_ref()
                .is_some_and(|root| root.find(gid).is_some() && root.can_split())
        {
            return Err(panels);
        }
        let mut g = self.new_group();
        for p in panels {
            g.tabs.add(p);
        }
        let new_id = g.id;
        let frac = egui_mods_core::sanitize::clamp_or(fraction, 0.0, 1.0, 0.5);
        let sid = self.alloc_id();
        let mut slot = Some(Node::leaf(g));
        let root = self
            .root
            .take()
            .expect("дерево проверено до передачи панелей");
        self.root = Some(tree::split_group(
            root, gid, axis, new_first, frac, sid, &mut slot,
        ));
        debug_assert!(slot.is_none());
        Ok(new_id)
    }

    /// Добавить панель в конец группы и сделать активной. Группы нет —
    /// панель возвращается в `Err`.
    pub fn add_to_group(&mut self, gid: GroupId, panel: DockPanel<T>) -> Result<(), DockPanel<T>> {
        match self.group_mut(gid) {
            Some(g) => {
                g.push_active(panel);
                Ok(())
            }
            None => Err(panel),
        }
    }

    /// Добавить панель: в группу фокуса, иначе в первую группу, иначе
    /// создать корень.
    pub fn push(&mut self, panel: DockPanel<T>) -> GroupId {
        let target = self
            .focused_group()
            .or_else(|| self.root_group())
            .map_or(DockTarget::Root(DropZone::Center), |g| {
                DockTarget::Group(g, DropZone::Center)
            });
        match self.insert(panel, target, DEFAULT_FRACS, None) {
            Ok(g) => g,
            Err(p) => {
                // Сюда не попадаем: корень/первая группа есть всегда.
                let mut g = self.new_group();
                let id = g.id;
                g.tabs.add(p);
                self.floating.push(Floating {
                    group: g,
                    pos: Pos2::new(80.0, 80.0),
                    size: Vec2::new(360.0, 260.0),
                    home: None,
                    pending_geometry: true,
                    pending_front: true,
                    title: String::new(),
                });
                id
            }
        }
    }

    /// Новое плавающее окно с панелями `panels` в прямоугольнике `rect`.
    /// Пустой `panels` — `None`.
    pub fn add_floating(
        &mut self,
        panels: impl IntoIterator<Item = DockPanel<T>>,
        rect: Rect,
    ) -> Option<GroupId> {
        let mut g = self.new_group();
        for p in panels {
            g.tabs.add(p);
        }
        if g.tabs.is_empty() {
            return None;
        }
        let id = g.id;
        let (pos, size) = sanitize_float_rect(rect);
        self.floating.push(Floating {
            group: g,
            pos,
            size,
            home: None,
            pending_geometry: true,
            pending_front: true,
            title: String::new(),
        });
        Some(id)
    }

    /// Перенести панель (см. [`DockTarget`]). `false` — панели или цели
    /// нет, либо перенос бессмыслен (в свою же группу, сплит группы из
    /// одной этой панели).
    pub fn move_panel(&mut self, pid: PanelId, target: DockTarget) -> bool {
        self.move_panel_with(pid, target, DEFAULT_FRACS).is_some()
    }

    pub(crate) fn move_panel_with(
        &mut self,
        pid: PanelId,
        target: DockTarget,
        fracs: Fracs,
    ) -> Option<DockEvent> {
        let adds_split = match target {
            DockTarget::Root(zone) => zone.split().is_some(),
            DockTarget::Group(gid, zone) => !self.is_floating(gid) && zone.split().is_some(),
            DockTarget::Float(_) => false,
        };
        if adds_split && self.root.as_ref().is_some_and(|root| !root.can_split()) {
            return None;
        }
        let (src, tab) = self.locate(pid)?;
        let src_floating = self.is_floating(src);
        if let DockTarget::Group(tg, zone) = target {
            let tg_floating = self.is_floating(tg);
            self.group(tg)?;
            if tg == src {
                let len = self.group(src).map_or(0, |g| g.tabs.len());
                if zone == DropZone::Center || tg_floating || len <= 1 {
                    return None;
                }
            }
        }
        let panel = self.group_mut(src)?.tabs.remove(tab)?;
        let home = (!src_floating).then_some(src);
        self.prune(src);
        let (gid, event) = match self.insert(panel, target, fracs, home) {
            Ok(g) => {
                let ev = if matches!(target, DockTarget::Float(_)) {
                    DockEvent::Floated(pid)
                } else if src_floating && !self.is_floating(g) {
                    DockEvent::Docked(pid)
                } else {
                    DockEvent::Moved(pid)
                };
                (g, ev)
            }
            Err(p) => {
                // Цель исчезла вместе с источником — кладём в док.
                let g = self.push(p);
                (g, DockEvent::Moved(pid))
            }
        };
        self.focused = Some(gid);
        Some(event)
    }

    /// Вставить панель в цель; `Err` — цели нет.
    fn insert(
        &mut self,
        panel: DockPanel<T>,
        target: DockTarget,
        fracs: Fracs,
        home: Option<GroupId>,
    ) -> Result<GroupId, DockPanel<T>> {
        match target {
            DockTarget::Group(tg, zone) => {
                let side = zone.split().filter(|_| !self.is_floating(tg));
                match side {
                    None => match self.group_mut(tg) {
                        Some(g) => {
                            g.push_active(panel);
                            Ok(tg)
                        }
                        None => Err(panel),
                    },
                    Some((axis, new_first)) => {
                        if self.root.as_ref().is_some_and(|root| !root.can_split()) {
                            return Err(panel);
                        }
                        let Some(root) = self.root.take() else {
                            return Err(panel);
                        };
                        let mut g = self.new_group();
                        let id = g.id;
                        g.tabs.add(panel);
                        let sid = self.alloc_id();
                        let mut slot = Some(Node::leaf(g));
                        self.root = Some(tree::split_group(
                            root,
                            tg,
                            axis,
                            new_first,
                            fracs.group,
                            sid,
                            &mut slot,
                        ));
                        match slot {
                            None => Ok(id),
                            Some(Node::Leaf(mut g)) => {
                                let t = g.tabs.order().next();
                                Err(t
                                    .and_then(|t| g.tabs.remove(t))
                                    .expect("панель только что добавлена"))
                            }
                            Some(Node::Split { .. }) => unreachable!("в слоте только лист"),
                        }
                    }
                }
            }
            DockTarget::Root(zone) => {
                if zone.split().is_some()
                    && self.root.as_ref().is_some_and(|root| !root.can_split())
                {
                    return Err(panel);
                }
                let mut g = self.new_group();
                let id = g.id;
                match (self.root.take(), zone.split()) {
                    (None, _) => {
                        g.tabs.add(panel);
                        self.root = Some(Node::leaf(g));
                        Ok(id)
                    }
                    (Some(root), None) => {
                        let first = root.first_group().id;
                        self.root = Some(root);
                        self.group_mut(first)
                            .expect("первая группа дерева")
                            .push_active(panel);
                        Ok(first)
                    }
                    (Some(root), Some((axis, new_first))) => {
                        g.tabs.add(panel);
                        let sid = self.alloc_id();
                        self.root = Some(tree::wrap(
                            root,
                            Node::leaf(g),
                            axis,
                            new_first,
                            fracs.edge,
                            sid,
                        ));
                        Ok(id)
                    }
                }
            }
            DockTarget::Float(rect) => {
                let mut g = self.new_group();
                let id = g.id;
                g.tabs.add(panel);
                let (pos, size) = sanitize_float_rect(rect);
                self.floating.push(Floating {
                    group: g,
                    pos,
                    size,
                    home,
                    pending_geometry: true,
                    pending_front: true,
                    title: String::new(),
                });
                Ok(id)
            }
        }
    }

    /// Вернуть плавающую группу `gid` в дерево целиком (`Float` и сама
    /// группа как цель — `false`).
    pub fn dock_floating(&mut self, gid: GroupId, target: DockTarget) -> bool {
        self.dock_floating_with(gid, target, DEFAULT_FRACS)
    }

    pub(crate) fn dock_floating_with(
        &mut self,
        gid: GroupId,
        target: DockTarget,
        fracs: Fracs,
    ) -> bool {
        let Some(i) = self.floating.iter().position(|f| f.group.id == gid) else {
            return false;
        };
        match target {
            DockTarget::Float(_) => return false,
            DockTarget::Group(tg, _) if tg == gid || self.group(tg).is_none() => return false,
            _ => {}
        }
        let adds_split = match target {
            DockTarget::Root(zone) => zone.split().is_some(),
            DockTarget::Group(tg, zone) => !self.is_floating(tg) && zone.split().is_some(),
            DockTarget::Float(_) => false,
        };
        if adds_split && self.root.as_ref().is_some_and(|root| !root.can_split()) {
            return false;
        }
        let mut g = self.floating.remove(i).group;
        self.retired_windows.push(gid);
        let into_group = |s: &mut Self, tg: GroupId, g: &mut Group<T>| {
            let active = g.active_panel();
            let dst = s.group_mut(tg).expect("цель проверена");
            for p in g.drain() {
                let is_active = Some(p.id()) == active;
                let t = dst.tabs.add(p);
                if is_active {
                    dst.tabs.set_active(t);
                }
            }
            s.focused = Some(tg);
        };
        match target {
            DockTarget::Group(tg, zone) => match zone.split().filter(|_| !self.is_floating(tg)) {
                None => into_group(self, tg, &mut g),
                Some((axis, new_first)) => {
                    let id = g.id;
                    let sid = self.alloc_id();
                    let mut slot = Some(Node::leaf(g));
                    let root = self.root.take().expect("группа дерева проверена");
                    self.root = Some(tree::split_group(
                        root,
                        tg,
                        axis,
                        new_first,
                        fracs.group,
                        sid,
                        &mut slot,
                    ));
                    debug_assert!(slot.is_none());
                    self.focused = Some(id);
                }
            },
            DockTarget::Root(zone) => match (self.root.take(), zone.split()) {
                (None, _) => {
                    self.focused = Some(g.id);
                    self.root = Some(Node::leaf(g));
                }
                (Some(root), None) => {
                    let first = root.first_group().id;
                    self.root = Some(root);
                    into_group(self, first, &mut g);
                }
                (Some(root), Some((axis, new_first))) => {
                    self.focused = Some(g.id);
                    let sid = self.alloc_id();
                    self.root = Some(tree::wrap(
                        root,
                        Node::leaf(g),
                        axis,
                        new_first,
                        fracs.edge,
                        sid,
                    ));
                }
            },
            DockTarget::Float(_) => unreachable!("отсечено выше"),
        }
        true
    }

    /// Вынести панель в плавающее окно `rect` (сокращение
    /// [`Self::move_panel`] с [`DockTarget::Float`]).
    pub fn float_panel(&mut self, pid: PanelId, rect: Rect) -> bool {
        self.move_panel(pid, DockTarget::Float(rect))
    }

    /// Вернуть панель плавающего окна в док: в группу, откуда её вынесли
    /// (если она жива), иначе в первую группу дерева. Панель не в окне —
    /// `false`.
    pub fn dock_panel_back(&mut self, pid: PanelId) -> bool {
        self.dock_back_with(pid, DEFAULT_FRACS).is_some()
    }

    pub(crate) fn dock_back_with(&mut self, pid: PanelId, fracs: Fracs) -> Option<DockEvent> {
        let (src, _) = self.locate(pid)?;
        let f = self.floating.iter().find(|f| f.group.id == src)?;
        let target = match f.home {
            Some(h) if self.root.as_ref().and_then(|r| r.find(h)).is_some() => {
                DockTarget::Group(h, DropZone::Center)
            }
            _ => DockTarget::Root(DropZone::Center),
        };
        self.move_panel_with(pid, target, fracs)
    }

    /// Удалить панель и вернуть её. Опустевшая группа убирается.
    /// Отброшенное значение уничтожает панель.
    #[must_use = "удалённая панель уничтожается, если её не сохранить"]
    pub fn remove_panel(&mut self, pid: PanelId) -> Option<DockPanel<T>> {
        let (g, t) = self.locate(pid)?;
        let p = self.group_mut(g)?.tabs.remove(t);
        self.prune(g);
        p
    }

    /// Сделать панель активной в её группе и группу — фокусной; окно
    /// поднимается при ближайшем показе. `false` — панели нет.
    pub fn set_active(&mut self, pid: PanelId) -> bool {
        let Some((g, t)) = self.locate(pid) else {
            return false;
        };
        if let Some(grp) = self.group_mut(g) {
            grp.tabs.set_active(t);
        }
        self.focused = Some(g);
        if let Some(f) = self.floating.iter_mut().find(|f| f.group.id == g) {
            f.pending_front = true;
        }
        true
    }

    /// Развернуть группу дерева на всю область (`None` — восстановить).
    /// Плавающую или несуществующую группу развернуть нельзя — `false`.
    pub fn set_maximized(&mut self, gid: Option<GroupId>) -> bool {
        match gid {
            None => {
                self.maximized = None;
                true
            }
            Some(g) if self.root.as_ref().and_then(|r| r.find(g)).is_some() => {
                self.maximized = Some(g);
                true
            }
            Some(_) => false,
        }
    }

    /// Переключить разворот группы.
    pub fn toggle_maximize(&mut self, gid: GroupId) -> bool {
        if self.maximized == Some(gid) {
            self.set_maximized(None)
        } else {
            self.set_maximized(Some(gid))
        }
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
