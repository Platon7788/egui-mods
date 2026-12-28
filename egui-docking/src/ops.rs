//! Программные операции дока: построение, сплит, перенос, вынос в окно,
//! возврат, удаление, активация и разворот.
//!
//! Это решение приложения: флаги панелей (`allow_dock` / `allow_float` /
//! `allow_close`) и [`crate::DockConfig::docking_enabled`] на них не влияют.
//! Событий [`crate::DockEvent`] программные операции не порождают — они
//! возникают из действий пользователя в [`crate::dock_area`]. Но изменение
//! снимка видно в ближайшем кадре как `layout_changed`: например,
//! [`DockState::set_active`] на окне поднимает его, и перестановка слоёв
//! (часть снимка) сообщается кадром позже.
//!
//! Правило владения: операция, принимающая панели `T`, при отказе возвращает
//! их в [`Rejected`]; операция, принимающая лишь id, отдаёт [`DockError`].
//! При отказе состояние дока не меняется.

use egui::{Pos2, Rect, Vec2};
use egui_tabs::TabItem;

use crate::error::{DockError, Rejected};
use crate::state::{DEFAULT_FRACS, DockState, Floating, Fracs, sanitize_float_rect};
use crate::tree::{self, Group, Node};
use crate::types::{DockEvent, DockPanel, DockTarget, DropZone, GroupId, PanelId};

impl<T: TabItem> DockState<T> {
    /// Разделить группу дерева `gid`: новая группа из `panels` встаёт со
    /// стороны `zone` и занимает долю `fraction` (`0..=1`, NaN — 0.5).
    /// Возвращает id новой группы.
    ///
    /// # Errors
    /// Панели возвращаются в [`Rejected`] в исходном порядке, док не
    /// меняется:
    /// - [`DockError::InvalidTarget`] — `zone` это `Center` (сплита нет);
    /// - [`DockError::EmptyPanels`] — `panels` пуст;
    /// - [`DockError::NotDocked`] — `gid` это плавающее окно;
    /// - [`DockError::UnknownGroup`] — такой группы нет;
    /// - [`DockError::SplitBudget`] — дерево достигло структурного предела.
    #[must_use = "при отказе панели возвращаются в Err; Ok несёт id новой группы"]
    pub fn split(
        &mut self,
        gid: GroupId,
        zone: DropZone,
        fraction: f32,
        panels: impl IntoIterator<Item = DockPanel<T>>,
    ) -> Result<GroupId, Rejected<T>> {
        let panels: Vec<_> = panels.into_iter().collect();
        let Some((axis, new_first)) = zone.split() else {
            return Err(Rejected::new(DockError::InvalidTarget, panels));
        };
        if panels.is_empty() {
            return Err(Rejected::new(DockError::EmptyPanels, panels));
        }
        if self.is_floating(gid) {
            return Err(Rejected::new(DockError::NotDocked(gid), panels));
        }
        let Some(root) = self.root.as_ref().filter(|root| root.find(gid).is_some()) else {
            return Err(Rejected::new(DockError::UnknownGroup(gid), panels));
        };
        if !root.can_split() {
            return Err(Rejected::new(DockError::SplitBudget, panels));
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

    /// Добавить панель в конец группы `gid` (дерево или окно) и сделать её
    /// активной.
    ///
    /// # Errors
    /// [`DockError::UnknownGroup`] — группы нет; панель возвращается в
    /// [`Rejected`].
    #[must_use = "при отказе панель возвращается в Err"]
    pub fn add_to_group(&mut self, gid: GroupId, panel: DockPanel<T>) -> Result<(), Rejected<T>> {
        match self.group_mut(gid) {
            Some(g) => {
                g.push_active(panel);
                Ok(())
            }
            None => Err(Rejected::new(DockError::UnknownGroup(gid), vec![panel])),
        }
    }

    /// Добавить панель: в группу фокуса, иначе в первую группу, иначе
    /// создать корень. Не отказывает; возвращает группу, куда легла панель.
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
                self.floating.push(Floating::new(
                    g,
                    Pos2::new(80.0, 80.0),
                    Vec2::new(360.0, 260.0),
                    None,
                ));
                id
            }
        }
    }

    /// Новое плавающее окно с панелями `panels` в прямоугольнике `rect`
    /// (неконечные числа заменяются значениями по умолчанию). Окно
    /// поднимается над остальными при ближайшем показе.
    ///
    /// # Errors
    /// [`DockError::EmptyPanels`] — `panels` пуст (терять нечего: владельцев
    /// нет).
    pub fn add_floating(
        &mut self,
        panels: impl IntoIterator<Item = DockPanel<T>>,
        rect: Rect,
    ) -> Result<GroupId, DockError> {
        // Сначала проверка, потом выдача id: отказ не расходует счётчик.
        let panels: Vec<_> = panels.into_iter().collect();
        if panels.is_empty() {
            return Err(DockError::EmptyPanels);
        }
        let mut g = self.new_group();
        for p in panels {
            g.tabs.add(p);
        }
        let id = g.id;
        let (pos, size) = sanitize_float_rect(rect);
        self.floating.push(Floating::new(g, pos, size, None));
        Ok(id)
    }

    /// Перенести панель (см. [`DockTarget`]). Перенос активирует панель и
    /// фокусирует её новую группу.
    ///
    /// # Errors
    /// - [`DockError::UnknownPanel`] — панели нет;
    /// - [`DockError::UnknownGroup`] — целевой группы нет;
    /// - [`DockError::InvalidTarget`] — перенос бессмыслен: в свою же группу
    ///   центром или в окно, либо сплит группы из одной этой панели;
    /// - [`DockError::SplitBudget`] — сплит превысил предел дерева.
    pub fn move_panel(&mut self, pid: PanelId, target: DockTarget) -> Result<(), DockError> {
        self.move_panel_with(pid, target, DEFAULT_FRACS).map(|_| ())
    }

    pub(crate) fn move_panel_with(
        &mut self,
        pid: PanelId,
        target: DockTarget,
        fracs: Fracs,
    ) -> Result<(GroupId, DockEvent), DockError> {
        let (src, tab) = self.locate(pid).ok_or(DockError::UnknownPanel(pid))?;
        let src_floating = self.is_floating(src);
        if let DockTarget::Group(tg, zone) = target {
            let tg_floating = self.is_floating(tg);
            self.group(tg).ok_or(DockError::UnknownGroup(tg))?;
            if tg == src {
                let len = self.group(src).map_or(0, |g| g.tabs.len());
                if zone == DropZone::Center || tg_floating || len <= 1 {
                    return Err(DockError::InvalidTarget);
                }
            }
        }
        if self.adds_split(target) && self.root.as_ref().is_some_and(|root| !root.can_split()) {
            return Err(DockError::SplitBudget);
        }
        let panel = self
            .group_mut(src)
            .and_then(|g| g.tabs.remove(tab))
            .ok_or(DockError::UnknownPanel(pid))?;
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
        Ok((gid, event))
    }

    /// Цель добавит новый сплит в дерево.
    fn adds_split(&self, target: DockTarget) -> bool {
        match target {
            DockTarget::Root(zone) => zone.split().is_some(),
            DockTarget::Group(gid, zone) => !self.is_floating(gid) && zone.split().is_some(),
            DockTarget::Float(_) => false,
        }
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
                self.floating.push(Floating::new(g, pos, size, home));
                Ok(id)
            }
        }
    }

    /// Вернуть плавающую группу `gid` в дерево целиком. Активная вкладка
    /// сохраняется.
    ///
    /// # Errors
    /// - [`DockError::UnknownGroup`] — группы `gid` (или целевой) нет;
    /// - [`DockError::NotFloating`] — `gid` уже лежит в дереве;
    /// - [`DockError::InvalidTarget`] — цель `Float` или сама группа `gid`;
    /// - [`DockError::SplitBudget`] — сплит превысил предел дерева.
    pub fn dock_floating(&mut self, gid: GroupId, target: DockTarget) -> Result<(), DockError> {
        self.dock_floating_with(gid, target, DEFAULT_FRACS)
    }

    pub(crate) fn dock_floating_with(
        &mut self,
        gid: GroupId,
        target: DockTarget,
        fracs: Fracs,
    ) -> Result<(), DockError> {
        let Some(i) = self.floating.iter().position(|f| f.group.id == gid) else {
            return Err(if self.group(gid).is_some() {
                DockError::NotFloating(gid)
            } else {
                DockError::UnknownGroup(gid)
            });
        };
        match target {
            DockTarget::Float(_) => return Err(DockError::InvalidTarget),
            DockTarget::Group(tg, _) if tg == gid => return Err(DockError::InvalidTarget),
            DockTarget::Group(tg, _) if self.group(tg).is_none() => {
                return Err(DockError::UnknownGroup(tg));
            }
            _ => {}
        }
        if self.adds_split(target) && self.root.as_ref().is_some_and(|root| !root.can_split()) {
            return Err(DockError::SplitBudget);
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
        Ok(())
    }

    /// Вынести панель в новое плавающее окно `rect` (сокращение
    /// [`Self::move_panel`] с [`DockTarget::Float`]). Возвращает группу
    /// нового окна.
    ///
    /// # Errors
    /// [`DockError::UnknownPanel`] — панели нет.
    pub fn float_panel(&mut self, pid: PanelId, rect: Rect) -> Result<GroupId, DockError> {
        self.move_panel_with(pid, DockTarget::Float(rect), DEFAULT_FRACS)
            .map(|(g, _)| g)
    }

    /// Вернуть панель плавающего окна в док: в группу, откуда её вынесли
    /// (если она ещё в дереве), иначе в первую группу дерева (в пустом доке —
    /// в новый корень). «Откуда» восстанавливается и после
    /// [`crate::DockState::from_layout`] (см. [`crate::FloatingLayout::home`]).
    ///
    /// # Errors
    /// - [`DockError::UnknownPanel`] — панели нет;
    /// - [`DockError::NotFloating`] — панель не в плавающем окне.
    pub fn dock_panel_back(&mut self, pid: PanelId) -> Result<(), DockError> {
        self.dock_back_with(pid, DEFAULT_FRACS).map(|_| ())
    }

    pub(crate) fn dock_back_with(
        &mut self,
        pid: PanelId,
        fracs: Fracs,
    ) -> Result<DockEvent, DockError> {
        let (src, _) = self.locate(pid).ok_or(DockError::UnknownPanel(pid))?;
        let f = self
            .floating
            .iter()
            .find(|f| f.group.id == src)
            .ok_or(DockError::NotFloating(src))?;
        let target = match f.home {
            Some(h) if self.root.as_ref().and_then(|r| r.find(h)).is_some() => {
                DockTarget::Group(h, DropZone::Center)
            }
            _ => DockTarget::Root(DropZone::Center),
        };
        let (gid, ev) = self.move_panel_with(pid, target, fracs)?;
        self.reveal(gid);
        Ok(ev)
    }

    /// Группу `gid` дерева закрывает другая развёрнутая группа — снять
    /// разворот: иначе панель, которую просят показать, осталась бы невидимой.
    fn reveal(&mut self, gid: GroupId) {
        if self.maximized.is_some_and(|m| m != gid)
            && self.root.as_ref().and_then(|r| r.find(gid)).is_some()
        {
            self.maximized = None;
            self.cache.restored = true;
        }
    }

    /// Удалить панель и вернуть её. Опустевшая группа убирается.
    /// Отброшенное значение уничтожает панель; `None` — такой панели нет.
    #[must_use = "удалённая панель уничтожается, если её не сохранить"]
    pub fn remove_panel(&mut self, pid: PanelId) -> Option<DockPanel<T>> {
        let (g, t) = self.locate(pid)?;
        let p = self.group_mut(g)?.tabs.remove(t);
        self.prune(g);
        p
    }

    /// Сделать панель активной в её группе и группу — фокусной; окно
    /// поднимается при ближайшем показе (перестановка слоёв даёт
    /// `layout_changed` в следующем кадре). Операция идемпотентна: для уже
    /// активной панели это `Ok` без структурных изменений. Если панель в
    /// дереве скрыта другой развёрнутой группой, разворот снимается, а
    /// ближайший кадр сообщает [`DockEvent::MaximizeToggled`]`(None)`.
    ///
    /// # Errors
    /// [`DockError::UnknownPanel`] — панели нет.
    pub fn set_active(&mut self, pid: PanelId) -> Result<(), DockError> {
        let (g, t) = self.locate(pid).ok_or(DockError::UnknownPanel(pid))?;
        if let Some(grp) = self.group_mut(g) {
            grp.tabs.set_active(t);
        }
        self.focused = Some(g);
        self.reveal(g);
        if let Some(f) = self.floating.iter_mut().find(|f| f.group.id == g) {
            f.pending_front = true;
        }
        Ok(())
    }

    /// Развернуть группу дерева на всю область (`None` — восстановить;
    /// без развёрнутой группы это `Ok` без изменений).
    ///
    /// # Errors
    /// - [`DockError::UnknownGroup`] — группы нет;
    /// - [`DockError::NotDocked`] — группа это плавающее окно.
    pub fn set_maximized(&mut self, gid: Option<GroupId>) -> Result<(), DockError> {
        match gid {
            None => {
                self.maximized = None;
                Ok(())
            }
            Some(g) if self.root.as_ref().and_then(|r| r.find(g)).is_some() => {
                self.maximized = Some(g);
                Ok(())
            }
            Some(g) if self.is_floating(g) => Err(DockError::NotDocked(g)),
            Some(g) => Err(DockError::UnknownGroup(g)),
        }
    }

    /// Переключить разворот группы. `Ok(true)` — группа теперь развёрнута,
    /// `Ok(false)` — восстановлена.
    ///
    /// # Errors
    /// Как у [`Self::set_maximized`] при разворачивании.
    pub fn toggle_maximize(&mut self, gid: GroupId) -> Result<bool, DockError> {
        if self.maximized == Some(gid) {
            self.set_maximized(None)?;
            Ok(false)
        } else {
            self.set_maximized(Some(gid))?;
            Ok(true)
        }
    }
}
