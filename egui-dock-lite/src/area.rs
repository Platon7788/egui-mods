//! Отрисовка дока за кадр: сплиты, группы, окна, перетаскивание и цели.

use egui::containers::menu::menu_style;
use egui::{
    Align, Align2, CornerRadius, CursorIcon, Id, Key, LayerId, Layout, Margin, Order,
    PointerButton, Popup, PopupAnchor, PopupKind, Pos2, Rect, Sense, SetOpenCommand, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2,
};
use egui_tabs::{TabAction, TabControlConfig, TabId, TabItem};
use egui_window::{WindowPanel, WindowState};

use crate::config::{DockConfig, Metrics};
use crate::state::{DockState, DragOp, Fracs, FrameCache, GroupHit};
use crate::targets;
use crate::theme::DockTheme;
use crate::tree::{Group, Node, clamp_ratio, split_rects};
use crate::types::{DockEvent, DockEvents, DockTarget, DropZone, GroupId, PanelCtx, PanelId};

/// Отложенные действия кадра: применяются после отрисовки, когда дерево
/// больше не заимствовано.
#[derive(Copy, Clone, Debug)]
enum Op {
    Focus(GroupId),
    Close(PanelId),
    CloseWindow(GroupId),
    ToggleMax(GroupId),
    Float(PanelId),
    DockBack(PanelId),
    StartDrag(DragOp),
}

/// Пункт контекстного меню вкладки.
#[derive(Copy, Clone, Debug)]
enum MenuCmd {
    Float,
    DockBack,
    ToggleMax,
    Close,
}

/// Неизменное окружение кадра.
struct Env<'a> {
    area_id: Id,
    cfg: &'a DockConfig,
    tabs_cfg: &'a TabControlConfig,
    theme: &'a DockTheme,
    m: Metrics,
    docking: bool,
    focused: Option<GroupId>,
    maximized: Option<GroupId>,
}

/// Изменяемые накопители кадра.
struct Sink<'a, F> {
    add: &'a mut F,
    ops: Vec<Op>,
    ev: DockEvents,
    cache: &'a mut FrameCache,
}

/// Показать док в оставшемся месте `ui`.
///
/// `id_salt` отличает доки друг от друга (и их плавающие окна).
/// `add_contents(ui, value, ctx)` рисует тело **активной** панели каждой
/// видимой группы; `ui` уже обрезан по телу панели.
///
/// При [`DockConfig::docking_enabled`] `= false` (по умолчанию) раскладка
/// фиксирована: перетаскивания панелей, целей сброса и пунктов меню
/// «открепить / вернуть» нет; существующие плавающие окна показываются,
/// но в док не возвращаются.
pub fn dock_area<T: TabItem, F: FnMut(&mut Ui, &mut T, &PanelCtx)>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    state: &mut DockState<T>,
    config: &DockConfig,
    theme: &DockTheme,
    mut add_contents: F,
) -> DockEvents {
    let area_id = ui.make_persistent_id(id_salt);
    let rect = ui.available_rect_before_wrap();
    let area = ui.allocate_rect(rect, Sense::hover());
    ui.ctx().accesskit_node_builder(area.id, |n| {
        n.set_role(egui::accesskit::Role::Group);
    });
    ui.painter().rect_filled(rect, 0.0, theme.bg);

    let docking = config.docking_enabled;
    if !docking {
        state.drag = None;
    }
    if let Some(mx) = state.maximized
        && state.root.as_ref().and_then(|r| r.find(mx)).is_none()
    {
        state.maximized = None;
    }
    let mut tabs_cfg = config.tabs.clone();
    // Закрытие решает док: лента только сообщает о запросе.
    tabs_cfg.defer_close = true;
    // Отрыв вкладки начинается с drag-а ленты — без него докинга нет.
    tabs_cfg.drag_reorder |= docking;
    let env = Env {
        area_id,
        cfg: config,
        tabs_cfg: &tabs_cfg,
        theme,
        m: Metrics::new(config),
        docking,
        focused: state.focused,
        maximized: state.maximized,
    };
    state.cache.area = rect;
    state.cache.groups.clear();
    state.cache.windows.clear();
    state.cache.splitters.clear();
    let mut sink = Sink {
        add: &mut add_contents,
        ops: Vec::new(),
        ev: DockEvents::default(),
        cache: &mut state.cache,
    };

    // Дерево (или развёрнутая группа).
    match (state.root.as_mut(), env.maximized) {
        (Some(root), Some(mx)) => {
            if let Some(g) = root.find_mut(mx) {
                show_group(ui, g, rect, false, &env, &mut sink);
            }
        }
        (Some(root), None) => layout_node(ui, root, rect, &env, &mut sink),
        (None, _) => {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                &config.labels.empty,
                egui::FontId::proportional(13.0),
                theme.empty_text,
            );
        }
    }

    // Плавающие окна.
    let dragging_before = state.drag.is_some();
    for f in &mut state.floating {
        show_floating(ui, f, &env, &mut sink, dragging_before);
    }

    let Sink {
        ops, mut ev, cache, ..
    } = sink;
    let _ = cache;
    let fracs = Fracs {
        group: env.m.group_frac,
        edge: env.m.edge_frac,
    };

    // Начало перетаскивания (одно за кадр).
    if docking && state.drag.is_none() {
        state.drag = ops.iter().find_map(|o| match o {
            Op::StartDrag(d) => Some(*d),
            _ => None,
        });
    }
    handle_drag(ui, state, &env, fracs, &mut ev);

    for op in ops {
        // Очищаем только окно, окончательно удалённое данной UI-операцией.
        // Скрытие и defer-close сохраняют снимок для владельца раскладки.
        let source = match op {
            Op::Close(pid) | Op::DockBack(pid) | Op::Float(pid) => state.group_of(pid),
            Op::CloseWindow(gid) => Some(gid),
            _ => None,
        }
        .filter(|&gid| state.is_floating(gid));
        apply_op(state, op, &env, fracs, &mut ev);
        if let Some(gid) = source
            && !state.is_floating(gid)
        {
            WindowPanel::forget(ui.ctx(), (env.area_id, "dock-float", gid.0));
        }
    }
    ev
}

/// Рекурсивная раскладка узла: дети, затем разделитель (он регистрируется
/// последним — его зона захвата перекрывает края детей).
fn layout_node<T: TabItem, F: FnMut(&mut Ui, &mut T, &PanelCtx)>(
    ui: &mut Ui,
    node: &mut Node<T>,
    rect: Rect,
    env: &Env<'_>,
    sink: &mut Sink<'_, F>,
) {
    match node {
        Node::Leaf(g) => show_group(ui, g, rect, false, env, sink),
        Node::Split {
            id,
            axis,
            ratio,
            a,
            b,
        } => {
            let m = &env.m;
            let horizontal = *axis == crate::SplitAxis::Horizontal;
            let extent = if horizontal {
                rect.width()
            } else {
                rect.height()
            };
            let avail = (extent - m.splitter).max(0.0);
            let min_a = a.min_extent(*axis, m.min_size, m.splitter);
            let min_b = b.min_extent(*axis, m.min_size, m.splitter);
            let r = clamp_ratio(*ratio, avail, min_a, min_b);
            let (ra, sr, rb) = split_rects(rect, *axis, r, m.splitter);
            layout_node(ui, a, ra, env, sink);
            layout_node(ui, b, rb, env, sink);

            sink.cache.splitters.push(sr);
            let grow = ((m.splitter_hit - m.splitter) * 0.5).max(0.0);
            let hit = if horizontal {
                sr.expand2(Vec2::new(grow, 0.0))
            } else {
                sr.expand2(Vec2::new(0.0, grow))
            };
            let mut color = env.theme.splitter;
            if env.cfg.resizable_splits && hit.is_positive() {
                let resp = ui.interact(hit, env.area_id.with(("dock-split", *id)), Sense::drag());
                let label = env.cfg.labels.splitter.as_str();
                ui.ctx().accesskit_node_builder(resp.id, |n| {
                    n.set_role(egui::accesskit::Role::Splitter);
                    n.set_label(label);
                });
                if resp.dragged()
                    && let Some(p) = ui.input(|i| i.pointer.interact_pos())
                    && avail > 0.0
                {
                    let along = if horizontal {
                        p.x - rect.left()
                    } else {
                        p.y - rect.top()
                    } - m.splitter * 0.5;
                    *ratio = clamp_ratio(along / avail, avail, min_a, min_b);
                    ui.ctx().request_repaint();
                }
                if resp.drag_stopped() {
                    sink.ev.layout_changed = true;
                }
                if resp.hovered() || resp.dragged() {
                    ui.ctx().set_cursor_icon(if horizontal {
                        CursorIcon::ResizeHorizontal
                    } else {
                        CursorIcon::ResizeVertical
                    });
                }
                color = if resp.dragged() {
                    env.theme.splitter_active
                } else if resp.hovered() {
                    env.theme.splitter_hover
                } else {
                    env.theme.splitter
                };
            }
            ui.painter().rect_filled(sr, 0.0, color);
        }
    }
}

/// Группа: лента вкладок + тело активной панели + меню + отрыв вкладки.
fn show_group<T: TabItem, F: FnMut(&mut Ui, &mut T, &PanelCtx)>(
    ui: &mut Ui,
    g: &mut Group<T>,
    rect: Rect,
    floating: bool,
    env: &Env<'_>,
    sink: &mut Sink<'_, F>,
) {
    let gid = g.id;
    let mut gui = ui.new_child(
        UiBuilder::new()
            // Id не зависит от места в дереве: группа, вынесенная в окно и
            // возвращённая, сохраняет состояние ленты и прокрутки.
            .id(env.area_id.with(("dock-group", gid.0)))
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    gui.set_clip_rect(rect.intersect(ui.clip_rect()));
    // Копируем только изменившееся: сравнение дешевле клонирования строк
    // конфигурации и темы каждый кадр.
    if g.tabs.config != *env.tabs_cfg {
        g.tabs.config.clone_from(env.tabs_cfg);
    }
    if g.tabs.theme != env.theme.tabs {
        g.tabs.theme.clone_from(&env.theme.tabs);
    }
    let resp = g.tabs.show(&mut gui);
    let strip = resp.strip_rect();
    sink.cache.groups.push(GroupHit {
        id: gid,
        rect,
        strip,
        floating,
    });

    // Действия ленты → события и отложенные операции.
    for a in resp.actions() {
        match *a {
            TabAction::Activated(t) => {
                if let Some(p) = g.tabs.get(t) {
                    sink.ev.push(DockEvent::Activated(p.id()));
                }
                sink.ops.push(Op::Focus(gid));
            }
            TabAction::CloseRequested(t) => {
                if let Some(p) = g.tabs.get(t).filter(|p| p.can_close()) {
                    if env.cfg.defer_close {
                        sink.ev.push(DockEvent::CloseRequested(p.id()));
                    } else {
                        sink.ops.push(Op::Close(p.id()));
                    }
                }
            }
            TabAction::DoubleClicked(_) => {
                if !floating && env.cfg.maximize_on_double_click {
                    sink.ops.push(Op::ToggleMax(gid));
                }
            }
            TabAction::Reordered(_) => sink.ev.layout_changed = true,
            TabAction::AddRequested => sink.ev.push(DockEvent::AddRequested(gid)),
            // Лента с `defer_close` сама не закрывает.
            TabAction::Closed(_) => {}
        }
    }

    // Отрыв вкладки: курсор ушёл с ленты дальше порога — докинг забирает
    // перетаскивание у drag-reorder.
    if env.docking
        && let Some(t) = g.tabs.drag_source()
        && let Some(p) = g.tabs.get(t).filter(|p| p.can_dock())
        && let Some(ptr) = ui.input(|i| i.pointer.interact_pos())
        && !strip.expand(env.m.tear_off).contains(ptr)
    {
        let pid = p.id();
        g.tabs.cancel_drag();
        sink.ops.push(Op::StartDrag(DragOp {
            source: gid,
            panel: Some(pid),
        }));
    }

    // Фокус: нажатие внутри группы, не перекрытой другим слоем.
    if ui.input(|i| i.pointer.primary_pressed())
        && let Some(p) = ui.input(|i| i.pointer.interact_pos())
        && rect.contains(p)
        && ui.ctx().layer_id_at(p).is_none_or(|l| l == gui.layer_id())
    {
        sink.ops.push(Op::Focus(gid));
    }

    // Контекстное меню вкладки.
    if env.cfg.context_menu {
        context_menu(&gui, g, &resp, floating, env, sink);
    }

    // Тело активной панели.
    let body = Rect::from_min_max(
        Pos2::new(rect.left(), strip.bottom().clamp(rect.top(), rect.bottom())),
        rect.max,
    );
    let focused = env.focused == Some(gid);
    if body.is_positive() {
        gui.painter().rect_filled(body, 0.0, env.theme.content_bg);
    }
    if let Some(t) = g.tabs.active()
        && body.is_positive()
        && let Some(p) = g.tabs.get_mut(t)
    {
        let pid = p.id();
        let panel_resp = gui.interact(body, env.area_id.with(("dock-body", pid.0)), Sense::hover());
        let title = p.value.title();
        gui.ctx().accesskit_node_builder(panel_resp.id, |n| {
            n.set_role(egui::accesskit::Role::TabPanel);
            n.set_label(title);
        });
        let mut cui = gui.new_child(
            UiBuilder::new()
                .id(env.area_id.with(("dock-panel", pid.0)))
                .max_rect(body)
                .layout(Layout::top_down(Align::Min)),
        );
        cui.set_clip_rect(body.intersect(gui.clip_rect()));
        let pctx = PanelCtx {
            panel: pid,
            group: gid,
            floating,
            focused,
            maximized: env.maximized == Some(gid),
            rect: body,
        };
        (sink.add)(&mut cui, &mut p.value, &pctx);
    }

    // Полоса фокуса над лентой.
    if focused && env.theme.focus.a() > 0 && rect.is_positive() {
        let y = rect.top() + 1.0;
        gui.painter()
            .hline(rect.x_range(), y, Stroke::new(2.0, env.theme.focus));
    }
}

/// Контекстное меню вкладки (своя `Popup`, чтобы пункты видели флаги
/// панели без копирования).
fn context_menu<T: TabItem, F>(
    gui: &Ui,
    g: &mut Group<T>,
    resp: &egui_tabs::TabResponse,
    floating: bool,
    env: &Env<'_>,
    sink: &mut Sink<'_, F>,
) {
    let ctx = gui.ctx();
    let popup_id = env.area_id.with(("dock-menu", g.id.0));
    let requested = resp.context_menu_requested();
    let mem_id = popup_id.with("tab");
    if let Some(t) = requested {
        ctx.data_mut(|d| d.insert_temp(mem_id, t));
    }
    let tab: Option<TabId> = ctx
        .data(|d| d.get_temp::<TabId>(mem_id))
        .filter(|&t| g.tabs.get(t).is_some());
    let Some(tab) = tab else {
        ctx.data_mut(|d| d.remove::<TabId>(mem_id));
        Popup::close_id(ctx, popup_id);
        return;
    };
    let Some(p) = g.tabs.get(tab) else {
        return;
    };
    let pid = p.id();
    let (can_float, can_dock, can_close) = (p.can_float(), p.can_dock(), p.can_close());
    let is_max = env.maximized == Some(g.id);
    let labels = &env.cfg.labels;
    let shown = Popup::new(
        popup_id,
        ctx.clone(),
        PopupAnchor::PointerFixed,
        gui.layer_id(),
    )
    .kind(PopupKind::Menu)
    .layout(Layout::top_down_justified(Align::Min))
    .style(menu_style)
    .open_memory(requested.map(|_| SetOpenCommand::Bool(true)))
    .show(|ui| {
        let mut cmd = None;
        if env.docking && can_dock {
            if floating {
                if ui.button(labels.dock.as_str()).clicked() {
                    cmd = Some(MenuCmd::DockBack);
                }
            } else if can_float && ui.button(labels.float.as_str()).clicked() {
                cmd = Some(MenuCmd::Float);
            }
        }
        if !floating {
            let l = if is_max {
                &labels.restore
            } else {
                &labels.maximize
            };
            if ui.button(l.as_str()).clicked() {
                cmd = Some(MenuCmd::ToggleMax);
            }
        }
        if can_close && ui.button(labels.close.as_str()).clicked() {
            cmd = Some(MenuCmd::Close);
        }
        if cmd.is_some() {
            ui.close();
        }
        cmd
    });
    match shown {
        None => ctx.data_mut(|d| d.remove::<TabId>(mem_id)),
        Some(r) => match r.inner {
            Some(MenuCmd::Float) => sink.ops.push(Op::Float(pid)),
            Some(MenuCmd::DockBack) => sink.ops.push(Op::DockBack(pid)),
            Some(MenuCmd::ToggleMax) => sink.ops.push(Op::ToggleMax(g.id)),
            Some(MenuCmd::Close) => {
                if env.cfg.defer_close {
                    sink.ev.push(DockEvent::CloseRequested(pid));
                } else {
                    sink.ops.push(Op::Close(pid));
                }
            }
            None => {}
        },
    }
}

/// Плавающее окно с группой.
fn show_floating<T: TabItem, F: FnMut(&mut Ui, &mut T, &PanelCtx)>(
    ui: &Ui,
    f: &mut crate::state::Floating<T>,
    env: &Env<'_>,
    sink: &mut Sink<'_, F>,
    dragging: bool,
) {
    let ctx = ui.ctx().clone();
    let gid = f.group.id;
    let wid = (env.area_id, "dock-float", gid.0);
    if std::mem::take(&mut f.pending_geometry) {
        WindowPanel::set_state(
            &ctx,
            wid,
            WindowState {
                pos: Some(f.pos),
                size: Some(f.size),
                ..WindowState::default()
            },
        );
    }
    if std::mem::take(&mut f.pending_front) {
        WindowPanel::bring_to_front(&ctx, wid);
    }
    let title = f
        .group
        .tabs
        .active()
        .and_then(|t| f.group.tabs.get(t))
        .map(|p| p.value.title().to_owned())
        .unwrap_or_default();
    let closable = f.group.tabs.iter().all(|(_, p)| p.can_close());
    let mut open = true;
    let mut w = WindowPanel::new(wid)
        .title(title)
        .theme(&env.theme.window)
        .default_pos(f.pos)
        .default_size(f.size)
        .min_size(env.m.min_size)
        .body_margin(Margin::ZERO);
    if closable {
        w = w.open(&mut open);
    }
    let group = &mut f.group;
    let r = w.show(&ctx, |wui| {
        let rect = wui.available_rect_before_wrap();
        show_group(wui, group, rect, true, env, sink);
        wui.allocate_rect(rect, Sense::hover());
    });
    if r.rect.is_positive() {
        sink.cache.windows.push((gid, r.rect));
    }
    // Hit-test использует нарисованный rect, снимок раскладки — запрошенный.
    // Уменьшение viewport и collapse не должны портить сохранённый размер.
    let before = (f.pos, f.size);
    if let Some(pos) = r.requested_state.pos {
        f.pos = pos;
    }
    if let Some(size) = r.requested_state.size {
        f.size = size;
    }
    let geometry_changed = before != (f.pos, f.size);
    if !r.still_open {
        if env.cfg.defer_close {
            // Это лишь запрос владельцу: до его принятия окно не закрыто.
            // Иначе open_expanded развернул бы свёрнутое окно в следующем кадре.
            WindowPanel::set_state(
                &ctx,
                wid,
                WindowState {
                    was_closed: false,
                    ..r.requested_state
                },
            );
        }
        sink.ops.push(Op::CloseWindow(gid));
    }
    // Окончание primary-жеста отличается от активного drag/resize и отмены.
    // Дискретные изменения геометрии также видны потребителю в этом кадре.
    if r.drag_finished
        || r.resize_finished
        || r.drag_cancelled
        || r.resize_cancelled
        || (geometry_changed && !r.dragged && !r.resized)
    {
        sink.ev.layout_changed = true;
    }
    if env.docking
        && !dragging
        && r.title
            .as_ref()
            .is_some_and(|t| t.dragged_by(PointerButton::Primary))
        && f.group.all_can_dock()
    {
        sink.ops.push(Op::StartDrag(DragOp {
            source: gid,
            panel: None,
        }));
    }
}

/// Цель под курсором и прямоугольник её превью.
fn hover_target<T: TabItem>(
    state: &DockState<T>,
    op: DragOp,
    p: Pos2,
    env: &Env<'_>,
) -> Option<(DockTarget, Rect)> {
    let cache = &state.cache;
    let whole = op.panel.is_none();
    let src_len = state.group(op.source).map_or(0, |g| g.tabs.len());
    // Плавающие окна поверх дока: сброс в окно — вкладкой.
    for &(gid, r) in cache.windows.iter().rev() {
        if gid != op.source && r.contains(p) {
            return Some((DockTarget::Group(gid, DropZone::Center), r));
        }
    }
    if state.root.is_none() {
        return cache
            .area
            .contains(p)
            .then_some((DockTarget::Root(DropZone::Center), cache.area));
    }
    // Кнопки у краёв всей области (при развёрнутой группе — нет).
    if env.maximized.is_none() {
        for (z, r) in targets::edge_buttons(cache.area, env.m.target) {
            if r.contains(p) {
                return Some((DockTarget::Root(z), z.part_of(cache.area, env.m.edge_frac)));
            }
        }
    }
    let gh = cache
        .groups
        .iter()
        .find(|g| !g.floating && g.rect.contains(p))?;
    let own = gh.id == op.source;
    if own && (whole || src_len <= 1) {
        return None;
    }
    for (z, r) in targets::compass(gh.rect, env.m.target) {
        if r.contains(p) {
            if own && z == DropZone::Center {
                return None;
            }
            let zone = if env.maximized.is_some() {
                DropZone::Center
            } else {
                z
            };
            return Some((
                DockTarget::Group(gh.id, zone),
                zone.part_of(gh.rect, env.m.group_frac),
            ));
        }
    }
    (!own && gh.strip.contains(p)).then_some((DockTarget::Group(gh.id, DropZone::Center), gh.rect))
}

/// Перетаскивание по целям: превью, кнопки, сброс при отпускании.
fn handle_drag<T: TabItem>(
    ui: &Ui,
    state: &mut DockState<T>,
    env: &Env<'_>,
    fracs: Fracs,
    ev: &mut DockEvents,
) {
    let Some(op) = state.drag else {
        return;
    };
    let ctx = ui.ctx().clone();
    // Источник пропал (панель закрыта программно) — перетаскивания нет.
    let alive = match op.panel {
        Some(pid) => state.group_of(pid) == Some(op.source),
        None => state.is_floating(op.source),
    };
    if !alive || ctx.input(|i| i.key_pressed(Key::Escape)) {
        state.drag = None;
        return;
    }
    let Some(p) = ctx.input(|i| i.pointer.latest_pos()) else {
        return;
    };
    ev.dragging = true;
    let target = hover_target(state, op, p, env);
    let released = !ctx.input(|i| i.pointer.primary_down());

    // Вынос в окно: панель можно вынести и курсор не над своей группой.
    let src_rect = state.group_rect(op.source);
    let can_float = op.panel.is_some_and(|pid| {
        state.panel(pid).is_some_and(crate::DockPanel::can_float)
            && !src_rect.is_some_and(|r| r.contains(p))
    });
    let float_rect = Rect::from_min_size(p - Vec2::new(60.0, 12.0), env.m.float_size);

    if released {
        state.drag = None;
        let source_was_floating = state.is_floating(op.source);
        let event = match (op.panel, target) {
            (Some(pid), Some((t, _))) => state.move_panel_with(pid, t, fracs),
            (Some(pid), None) if can_float => {
                state.move_panel_with(pid, DockTarget::Float(float_rect), fracs)
            }
            (None, Some((t, _))) => {
                let panels = state.group_panels(op.source);
                state
                    .dock_floating_with(op.source, t, fracs)
                    .then(|| panels.first().map(|&p| DockEvent::Docked(p)))
                    .flatten()
                    .inspect(|_| {
                        for &p in panels.iter().skip(1) {
                            ev.push(DockEvent::Docked(p));
                        }
                    })
            }
            _ => None,
        };
        if let Some(e) = event {
            ev.push(e);
        }
        if source_was_floating && !state.is_floating(op.source) {
            WindowPanel::forget(&ctx, (env.area_id, "dock-float", op.source.0));
        }
        ev.dragging = false;
        return;
    }

    ctx.set_cursor_icon(CursorIcon::Grabbing);
    ctx.request_repaint();
    let painter = ctx.layer_painter(LayerId::new(
        Order::Foreground,
        env.area_id.with("dock-overlay"),
    ));
    let t = env.theme;
    // Превью места.
    let preview = match target {
        Some((_, r)) => Some(r),
        None if can_float => Some(float_rect),
        None => None,
    };
    if let Some(r) = preview {
        painter.rect(
            r.shrink(1.0),
            CornerRadius::same(3),
            t.drop_preview_fill,
            Stroke::new(1.5, t.drop_preview_stroke),
            StrokeKind::Inside,
        );
    }
    let hovered = target.map(|(t, _)| t);
    // Кнопки у краёв области.
    if state.root.is_some() && env.maximized.is_none() {
        for (z, r) in targets::edge_buttons(state.cache.area, env.m.target) {
            paint_target(&painter, r, z, hovered == Some(DockTarget::Root(z)), t);
        }
    }
    // Компас над группой под курсором.
    let whole = op.panel.is_none();
    let src_len = state.group(op.source).map_or(0, |g| g.tabs.len());
    if let Some(gh) = state
        .cache
        .groups
        .iter()
        .find(|g| !g.floating && g.rect.contains(p))
    {
        let own = gh.id == op.source;
        if !(own && (whole || src_len <= 1)) {
            for (z, r) in targets::compass(gh.rect, env.m.target) {
                if (own && z == DropZone::Center)
                    || (env.maximized.is_some() && z != DropZone::Center)
                {
                    continue;
                }
                let on = hovered == Some(DockTarget::Group(gh.id, z));
                paint_target(&painter, r, z, on, t);
            }
        }
    }
}

/// Кнопка цели: подложка + схема «куда ляжет панель».
fn paint_target(painter: &egui::Painter, r: Rect, z: DropZone, hovered: bool, t: &DockTheme) {
    let bg = if hovered {
        t.target_hover_bg
    } else {
        t.target_bg
    };
    painter.rect(
        r,
        CornerRadius::same(3),
        bg,
        Stroke::new(1.0, t.target_border),
        StrokeKind::Inside,
    );
    let inner = r.shrink((r.width() * 0.22).round());
    painter.rect_stroke(
        inner,
        CornerRadius::ZERO,
        Stroke::new(1.0, t.target_glyph),
        StrokeKind::Inside,
    );
    let fill = match z {
        DropZone::Center => inner.shrink(2.0),
        _ => z.part_of(inner, 0.5),
    };
    painter.rect_filled(fill, CornerRadius::ZERO, t.target_glyph);
}

/// Применить отложенную операцию.
fn apply_op<T: TabItem>(
    state: &mut DockState<T>,
    op: Op,
    env: &Env<'_>,
    fracs: Fracs,
    ev: &mut DockEvents,
) {
    match op {
        Op::Focus(g) => state.focused = Some(g),
        Op::Close(pid) => {
            if state.panel(pid).is_some_and(crate::DockPanel::can_close)
                && state.remove_panel(pid).is_some()
            {
                ev.push(DockEvent::Closed(pid));
            }
        }
        Op::CloseWindow(g) => {
            for pid in state.group_panels(g) {
                if env.cfg.defer_close {
                    ev.push(DockEvent::CloseRequested(pid));
                } else if state.remove_panel(pid).is_some() {
                    ev.push(DockEvent::Closed(pid));
                }
            }
        }
        Op::ToggleMax(g) => {
            if state.toggle_maximize(g) {
                ev.push(DockEvent::MaximizeToggled(state.maximized));
            }
        }
        Op::Float(pid) => {
            if !env.docking {
                return;
            }
            let base = state
                .group_of(pid)
                .and_then(|g| state.group_rect(g))
                .map_or(Pos2::new(80.0, 80.0), |r| r.min + Vec2::splat(32.0));
            let rect = Rect::from_min_size(base, env.m.float_size);
            if let Some(e) = state.move_panel_with(pid, DockTarget::Float(rect), fracs) {
                ev.push(e);
            }
        }
        Op::DockBack(pid) => {
            if env.docking
                && let Some(e) = state.dock_back_with(pid, fracs)
            {
                ev.push(e);
            }
        }
        // Уже учтено до обработки перетаскивания.
        Op::StartDrag(_) => {}
    }
}
