//! Отрисовка дока за кадр: сплиты, группы, окна, перетаскивание и цели.

use egui::{
    Align, Align2, CornerRadius, CursorIcon, EventFilter, Id, Key, LayerId, Layout, Margin,
    Modifiers, Order, PointerButton, Popup, PopupAnchor, Pos2, Rect, Sense, SetOpenCommand, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2,
};
use egui_popup::SkinPopupExt as _;
use egui_tabs::{TabAction, TabControlConfig, TabId, TabItem};
use egui_window::{WindowPanel, WindowState};

use crate::config::{DockConfig, KEYBOARD_FINE_STEP, KEYBOARD_STEP, Metrics};
use crate::state::{DockState, DragOp, Fracs, FrameCache, GroupHit};
use crate::targets;
use crate::theme::DockTheme;
use crate::tree::{Group, Node, clamp_ratio, split_rects};
use crate::types::{DockEvent, DockEvents, DockTarget, DropZone, GroupId, PanelCtx, PanelId};
use crate::viewer::{DockViewer, FnViewer, TabMenuAction};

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
    area_layer: LayerId,
    cfg: &'a DockConfig,
    tabs_cfg: &'a TabControlConfig,
    theme: &'a DockTheme,
    m: Metrics,
    docking: bool,
    /// Видимая часть области: область дока ∩ clip-прямоугольник `ui`. Цели
    /// сброса рисуются и проверяются только в ней (док в `ScrollArea` не
    /// принимает сброс в невидимые места).
    visible: Rect,
    focused: Option<GroupId>,
    shortcut_owner: Option<GroupId>,
    maximized: Option<GroupId>,
}

/// Изменяемые накопители кадра.
struct Sink<'a, V: ?Sized> {
    viewer: &'a mut V,
    ops: Vec<Op>,
    ev: DockEvents,
    cache: &'a mut FrameCache,
    /// Двойной клик этого кадра уже занят разделителем (сбрасывает ровно один).
    double_click_taken: bool,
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
///
/// Клавиатура: лента с клавиатурным фокусом (Tab) сама обрабатывает свои
/// клавиши, а при `tabs.keyboard_shortcuts` глобальные сочетания получает
/// одна группа (кликнутая в этом кадре, иначе с клавиатурным фокусом, иначе
/// сфокусированная, иначе корень). Редкий случай: если egui настроен снимать
/// фокус по клику (`SurrenderFocusOn::Clicks`), `Ctrl+W` в кадре клика по
/// телу другой группы может уйти прежней сфокусированной ленте, потому что
/// egui снимает клавиатурный фокус кадром позже.
pub fn dock_area<T: TabItem, F: FnMut(&mut Ui, &mut T, &PanelCtx)>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    state: &mut DockState<T>,
    config: &DockConfig,
    theme: &DockTheme,
    add_contents: F,
) -> DockEvents {
    dock_area_with(
        ui,
        id_salt,
        state,
        config,
        theme,
        &mut FnViewer(add_contents),
    )
}

/// [`dock_area`] с вьюером: кроме тела панели ([`DockViewer::ui`]) вьюер
/// добавляет свои пункты в контекстное меню вкладки
/// ([`DockViewer::context_menu`]; меню показывает
/// [`DockConfig::context_menu`]). Без своих пунктов поведение совпадает с
/// [`dock_area`].
pub fn dock_area_with<T: TabItem, V: DockViewer<T> + ?Sized>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    state: &mut DockState<T>,
    config: &DockConfig,
    theme: &DockTheme,
    viewer: &mut V,
) -> DockEvents {
    let area_id = ui.make_persistent_id(id_salt);
    let focused_before = state.focused_panel();
    let splits_enabled = config.resizable_splits && splits_input_ready(ui);
    let release = primary_release(ui.ctx());
    if splits_enabled && let Some(owner) = state.cache.split_owner {
        restore_owner_after_secondary_release(ui.ctx(), owner, release);
    }
    let cancelled = state.cache.split_owner.is_some_and(|owner| {
        !splits_enabled
            || (ui.ctx().dragged_id() != Some(owner)
                && !(ui.ctx().dragged_id().is_none()
                    && release.is_some()
                    && ui.ctx().drag_stopped_id() == Some(owner)))
            || (release.is_none()
                && ui.input(|i| !i.pointer.primary_down() || i.pointer.interact_pos().is_none()))
    });
    let cancelled_dirty = cancelled && std::mem::take(&mut state.cache.split_dirty);
    if cancelled {
        if ui.ctx().dragged_id() == state.cache.split_owner {
            ui.ctx().stop_dragging();
        }
        state.cache.split_owner = None;
        state.cache.split_origin = None;
    }
    for gid in state.retired_windows.drain(..) {
        WindowPanel::forget(ui.ctx(), (area_id, "dock-float", gid.0));
    }
    let rect = ui.available_rect_before_wrap();
    let area = ui.allocate_rect(rect, Sense::hover());
    ui.ctx().accesskit_node_builder(area.id, |n| {
        n.set_role(egui::accesskit::Role::Group);
    });
    ui.painter().rect_filled(rect, 0.0, theme.bg);

    let docking = config.docking_enabled;
    if !docking {
        if let Some(op) = state.drag.take()
            && op.owner.is_some()
            && ui.ctx().dragged_id() == op.owner
        {
            ui.ctx().stop_dragging();
        }
        state.drag_panels.clear();
    }
    if let Some(mx) = state.maximized
        && state.root.as_ref().and_then(|r| r.find(mx)).is_none()
    {
        state.maximized = None;
    }
    let mut tabs_cache = state
        .tab_config_cache
        .take()
        .unwrap_or_else(|| (config.tabs.clone(), docking, config.tabs.clone()));
    if tabs_cache.0 != config.tabs || tabs_cache.1 != docking {
        tabs_cache.0.clone_from(&config.tabs);
        tabs_cache.1 = docking;
        tabs_cache.2.clone_from(&config.tabs);
    }
    // Закрытие решает док: лента только сообщает о запросе.
    tabs_cache.2.defer_close = true;
    // Отрыв вкладки начинается с drag-а ленты — без него докинга нет.
    tabs_cache.2.drag_reorder |= docking;
    // Назначение клавиатуры учитывает press текущего кадра, прежде чем
    // первая нарисованная лента сможет потребить сочетание.
    let pressed = ui.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                ..
            } => Some(*pos),
            _ => None,
        })
    });
    // Нажатие в обрезанной (невидимой) части не фокусирует скрытую группу.
    let visible = rect.intersect(ui.clip_rect());
    let clicked_owner = pressed
        .and_then(|p| {
            let top = ui.ctx().layer_id_at(p);
            if top == Some(ui.layer_id()) || top.is_none() {
                state
                    .cache
                    .groups
                    .iter()
                    .find(|g| !g.floating && g.rect.intersect(visible).contains(p))
                    .map(|g| g.id)
            } else {
                state
                    .cache
                    .windows
                    .iter()
                    .find(|&&(_, rect, layer)| rect.contains(p) && Some(layer) == top)
                    .map(|&(gid, _, _)| gid)
            }
        })
        .filter(|&gid| state.group(gid).is_some());
    // Клавиатурный фокус ленты: док следует за ним, а группа с фокусом
    // получает клавиши (иначе лента в фокусе молчала бы).
    let kb_group = keyboard_focus_group(ui.ctx(), state);
    if kb_group != state.cache.kb_focus {
        state.cache.kb_focus = kb_group;
        if let Some(g) = kb_group {
            state.focused = Some(g);
            // Фокус клавиатуры в плавающем окне поднимает его, как и клик.
            if let Some(f) = state.floating.iter_mut().find(|f| f.group.id == g) {
                f.pending_front = true;
            }
        }
    }
    let env = Env {
        area_id,
        area_layer: ui.layer_id(),
        cfg: config,
        tabs_cfg: &tabs_cache.2,
        theme,
        m: Metrics::new(config),
        docking,
        visible,
        focused: state.focused_group(),
        // Клик этого кадра снимает фокус с чужой ленты (egui), поэтому он
        // первый; далее лента с клавиатурным фокусом, затем запасные.
        shortcut_owner: clicked_owner.or(kb_group).or_else(|| {
            state
                .focused_group()
                .or_else(|| state.root_group())
                .or_else(|| state.floating.first().map(|f| f.group.id))
        }),
        maximized: state.maximized,
    };
    state.cache.area = rect;
    state.cache.groups.clear();
    state.cache.windows.clear();
    state.cache.splitters.clear();
    if let Some(root) = state.root.as_mut() {
        root.refresh_min_size(env.m.min_size, env.m.splitter);
    }
    let mut sink = Sink {
        viewer,
        ops: Vec::new(),
        ev: DockEvents::default(),
        cache: &mut state.cache,
        double_click_taken: false,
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
    // Восстановленные окна поднимаются по одному за кадр.
    while !sink.cache.z_queue.is_empty() {
        let gid = sink.cache.z_queue.remove(0);
        if let Some(f) = state.floating.iter_mut().find(|f| f.group.id == gid) {
            f.pending_front = true;
            break;
        }
    }
    for f in &mut state.floating {
        show_floating(ui, f, &env, &mut sink, dragging_before);
    }
    // Нажатие кнопки поднимает окно кликом (egui применяет подъём в конце
    // прохода): порядок слоёв виден кадром позже, поэтому просим ровно один.
    let z_changed = update_z_order(ui.ctx(), sink.cache, pressed.is_some());

    let Sink {
        ops, mut ev, cache, ..
    } = sink;
    if release.is_some() && cache.split_owner.take().is_some() {
        ev.layout_changed |= std::mem::take(&mut cache.split_dirty);
        cache.split_origin = None;
    }
    ev.layout_changed |= cancelled_dirty | z_changed;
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
        if let Some(op) = state.drag {
            state.drag_panels = match op.panel {
                Some(pid) => vec![pid],
                None => state.group_panels(op.source).collect(),
            };
        }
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
    state.tab_config_cache = Some(tabs_cache);
    if std::mem::take(&mut state.cache.restored) && state.maximized.is_none() {
        ev.push(DockEvent::MaximizeToggled(None));
    }
    let focused = state.focused_panel();
    if focused != focused_before {
        ev.push(DockEvent::FocusChanged(focused));
    }
    ev
}

/// Порядок плавающих окон (от заднего к переднему) по слоям egui. Возвращает
/// `true`, если тот же набор окон поменял порядок — это изменение снимка
/// (пользователь поднял окно). Появление и исчезновение окон — не перестановка.
///
/// egui применяет подъём слоя в конце прохода, поэтому порядок после подъёма
/// виден только на следующем кадре. Если в этом кадре подъём выдан (запрос
/// `pending_front` или нажатие кнопки при ≥ 2 окнах), просим один дополнительный
/// кадр — иначе `layout()` и `layout_changed` отстали бы до следующего ввода.
/// Это разовая реакция на событие, не цикл: в следующем кадре подъёма нет.
fn update_z_order(ctx: &egui::Context, cache: &mut FrameCache, pressed: bool) -> bool {
    let issued = std::mem::take(&mut cache.z_raise);
    let stacked = cache.windows.len() > 1;
    if (issued || pressed) && stacked {
        ctx.request_repaint();
    }
    let mut order = std::mem::take(&mut cache.z_scratch);
    order.clear();
    if stacked {
        ctx.memory(|m| {
            for layer in m.layer_ids() {
                if let Some(&(gid, ..)) = cache.windows.iter().find(|w| w.2 == layer) {
                    order.push(gid);
                }
            }
        });
    } else {
        order.extend(cache.windows.iter().map(|w| w.0));
    }
    // После восстановления раскладки в живом контексте в памяти egui могут
    // лежать старые слои с теми же id: порядок принимается без события —
    // и в кадре подъёма (база устарела), и в следующем (подъём применён).
    let rebase = match cache.z_rebase {
        2 => {
            cache.z_rebase = 0;
            true
        }
        1 => {
            // Очередь опустела: подъём последнего окна виден кадром позже.
            if cache.z_queue.is_empty() {
                cache.z_rebase = 2;
            }
            true
        }
        _ => false,
    };
    let changed = if order == cache.z_order || rebase {
        false
    } else {
        order.len() == cache.z_order.len() && order.iter().all(|g| cache.z_order.contains(g))
    };
    std::mem::swap(&mut cache.z_order, &mut order);
    cache.z_scratch = order;
    changed
}

/// Ввод доступен для жестов дока: `Ui` включён, окно в фокусе, Escape не
/// нажат, нет модального слоя поверх.
fn splits_input_ready(ui: &Ui) -> bool {
    ui.is_enabled()
        && ui.input(|i| i.raw.focused && !i.key_pressed(Key::Escape))
        && ui.ctx().memory(|m| m.is_above_modal_layer(ui.layer_id()))
}

/// egui 0.37 (как и 0.36) завершает drag при release любой кнопки. Возвращаем
/// доказанного прежнего владельца, пока Primary ещё зажата.
fn restore_owner_after_secondary_release(ctx: &egui::Context, owner: Id, release: Option<Pos2>) {
    if release.is_none()
        && ctx.dragged_id().is_none()
        && ctx.drag_stopped_id() == Some(owner)
        && ctx.input(|i| {
            i.pointer.primary_down()
                && i.events.iter().any(|e| {
                    matches!(e, egui::Event::PointerButton { button, pressed: false, .. }
                if *button != PointerButton::Primary)
                })
        })
    {
        ctx.set_dragged_id(owner);
    }
}

/// Зона захвата разделителя: полоса `sr`, расширенная поперёк до `splitter_hit`.
fn splitter_hit_rect(sr: Rect, horizontal: bool, m: &Metrics) -> Rect {
    let grow = ((m.splitter_hit - m.splitter) * 0.5).max(0.0);
    if horizontal {
        sr.expand2(Vec2::new(grow, 0.0))
    } else {
        sr.expand2(Vec2::new(0.0, grow))
    }
}

/// Новая доля после ввода разделителя: клавиши (только при фокусе) и запросы
/// AccessKit (всегда, они адресованы узлу). Стрелки вдоль оси — 10 px, с
/// `Shift` — 1 px; `Home` / `End` — к краям (при обеих в одном кадре
/// побеждает `End`, она обрабатывается последней); `Increment` /
/// `Decrement` — шаг 10 px; `SetValue` — доля в процентах. Клавиши
/// потребляются.
fn splitter_input_ratio(
    ui: &Ui,
    id: Id,
    horizontal: bool,
    focused: bool,
    current: f32,
    avail: f32,
) -> f32 {
    use egui::accesskit::{Action, ActionData};
    let (dec, inc) = if horizontal {
        (Key::ArrowLeft, Key::ArrowRight)
    } else {
        (Key::ArrowUp, Key::ArrowDown)
    };
    let mut next = current;
    ui.input(|i| {
        let up = i.num_accesskit_action_requests(id, Action::Increment) as f32;
        let down = i.num_accesskit_action_requests(id, Action::Decrement) as f32;
        next += (up - down) * KEYBOARD_STEP / avail;
        for request in i.accesskit_action_requests(id, Action::SetValue) {
            if let Some(ActionData::NumericValue(percent)) = request.data
                && percent.is_finite()
            {
                next = (percent / 100.0).clamp(0.0, 1.0) as f32;
            }
        }
    });
    if !focused {
        return next;
    }
    ui.input_mut(|i| {
        // Сначала `Shift`: логическое сопоставление без него поймало бы и
        // клавиши с `Shift`.
        for (mods, px) in [
            (Modifiers::SHIFT, KEYBOARD_FINE_STEP),
            (Modifiers::NONE, KEYBOARD_STEP),
        ] {
            let down = i.count_and_consume_key(mods, dec) as f32;
            let up = i.count_and_consume_key(mods, inc) as f32;
            next += (up - down) * px / avail;
        }
        if i.consume_key(Modifiers::NONE, Key::Home) {
            next = 0.0;
        }
        if i.consume_key(Modifiers::NONE, Key::End) {
            next = 1.0;
        }
    });
    next
}

/// Группа, чья лента сейчас держит клавиатурный фокус egui (по ленте
/// прошлого кадра; фокус одновременно только у одного виджета).
fn keyboard_focus_group<T: TabItem>(ctx: &egui::Context, state: &DockState<T>) -> Option<GroupId> {
    // Нет клавиатурного фокуса — нет работы; иначе один проход по группам
    // без поиска каждой в дереве.
    let focused = ctx.memory(|m| m.focused())?;
    state
        .root
        .iter()
        .flat_map(Node::group_iter)
        .chain(state.floating.iter().map(|f| &f.group))
        .find(|g| g.tabs.strip_id() == Some(focused))
        .map(|g| g.id)
}

/// Рекурсивная раскладка узла: дети, затем разделитель (он регистрируется
/// последним — его зона захвата перекрывает края детей).
fn layout_node<T: TabItem, V: DockViewer<T> + ?Sized>(
    ui: &mut Ui,
    node: &mut Node<T>,
    rect: Rect,
    env: &Env<'_>,
    sink: &mut Sink<'_, V>,
) {
    match node {
        Node::Leaf(g) => show_group(ui, g, rect, false, env, sink),
        Node::Split {
            id,
            axis,
            ratio,
            a,
            b,
            ..
        } => {
            let m = &env.m;
            let horizontal = *axis == crate::SplitAxis::Horizontal;
            let extent = if horizontal {
                rect.width()
            } else {
                rect.height()
            };
            let avail = (extent - m.splitter).max(0.0);
            let min_a = a.min_extent(*axis, m.min_size);
            let min_b = b.min_extent(*axis, m.min_size);
            let splitter_id = env.area_id.with(("dock-split", *id));
            // egui вычисляет взаимодействие по геометрии предыдущего кадра.
            // Читаем его до детей, но регистрируем splitter после них:
            // геометрия актуальна уже сейчас, приоритет захвата сохранён.
            if env.cfg.resizable_splits
                && splits_input_ready(ui)
                && let Some(resp) = ui.ctx().read_response(splitter_id)
                && (resp.dragged_by(PointerButton::Primary)
                    || resp.drag_stopped_by(PointerButton::Primary))
                && (ui.ctx().dragged_id() == Some(splitter_id)
                    || (sink.cache.split_owner == Some(splitter_id)
                        && ui.ctx().dragged_id().is_none()
                        && ui.ctx().drag_stopped_id() == Some(splitter_id)
                        && primary_release(ui.ctx()).is_some()))
                && let Some(p) =
                    primary_release(ui.ctx()).or_else(|| ui.input(|i| i.pointer.interact_pos()))
                && avail > 0.0
            {
                let axis_pos = |q: Pos2| {
                    if horizontal {
                        q.x - rect.left()
                    } else {
                        q.y - rect.top()
                    }
                };
                // Начало жеста: доля до него (двойной клик сравнивает итог с
                // ней) и смещение точки захвата от центра полосы, чтобы
                // простое нажатие без движения не сдвигало разделитель.
                if sink
                    .cache
                    .split_origin
                    .is_none_or(|(id, ..)| id != splitter_id)
                {
                    let press = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
                    let centre =
                        clamp_ratio(*ratio, avail, min_a, min_b) * avail + m.splitter * 0.5;
                    sink.cache.split_origin = Some((splitter_id, *ratio, axis_pos(press) - centre));
                }
                let grab = sink.cache.split_origin.map_or(0.0, |(.., g)| g);
                let along = axis_pos(p) - grab - m.splitter * 0.5;
                let next = clamp_ratio(along / avail, avail, min_a, min_b);
                if *ratio != next {
                    *ratio = next;
                    sink.cache.split_dirty = true;
                }
            }
            // Двойной клик по разделителю возвращает долю 50 % (с учётом минимумов).
            if env.cfg.resizable_splits
                && splits_input_ready(ui)
                && ui.input(|i| i.pointer.button_double_clicked(PointerButton::Primary))
                && let Some(p) =
                    primary_release(ui.ctx()).or_else(|| ui.input(|i| i.pointer.interact_pos()))
                && env.visible.contains(p)
                && ui.ctx().layer_id_at(p).is_none_or(|l| l == ui.layer_id())
            {
                let current = clamp_ratio(*ratio, avail, min_a, min_b);
                let (_, shown, _) = split_rects(rect, *axis, current, m.splitter);
                // Родитель обходится раньше детей и регистрируется поверх них:
                // в Т-образном стыке жест принадлежит ему (как и drag), ребёнок
                // уже не сбрасывается.
                if !sink.double_click_taken && splitter_hit_rect(shown, horizontal, m).contains(p) {
                    sink.double_click_taken = true;
                    let next = clamp_ratio(0.5, avail, min_a, min_b);
                    // Итог сравнивается с долей ДО жеста (включая дрожание
                    // между кликами), а не с промежуточной: возврат в исходное
                    // положение не публикуется как изменение.
                    let origin = sink
                        .cache
                        .split_origin
                        .filter(|&(id, ..)| id == splitter_id)
                        .map_or(*ratio, |(_, r, _)| r);
                    *ratio = next;
                    if (next - origin).abs() > 1e-4 {
                        sink.ev.layout_changed = true;
                    } else {
                        sink.cache.split_dirty = false;
                    }
                }
            }
            // Клавиатура (opt-in): сдвиг делает фокусированный разделитель по
            // состоянию фокуса прошлого кадра — до раскладки детей, чтобы
            // новая доля применилась в этом же кадре.
            if env.cfg.keyboard_splitters
                && env.cfg.resizable_splits
                && avail > 0.0
                && splits_input_ready(ui)
            {
                let focused = ui.ctx().memory(|mem| mem.has_focus(splitter_id));
                let before = clamp_ratio(*ratio, avail, min_a, min_b);
                let next =
                    splitter_input_ratio(ui, splitter_id, horizontal, focused, before, avail);
                let next = clamp_ratio(next, avail, min_a, min_b);
                if (next - before).abs() > 1e-6 {
                    *ratio = next;
                    sink.ev.layout_changed = true;
                }
            }
            let r = clamp_ratio(*ratio, avail, min_a, min_b);
            let (ra, sr, rb) = split_rects(rect, *axis, r, m.splitter);
            layout_node(ui, a, ra, env, sink);
            layout_node(ui, b, rb, env, sink);

            sink.cache.splitters.push(sr);
            let hit = splitter_hit_rect(sr, horizontal, m);
            let mut color = env.theme.splitter;
            if env.cfg.resizable_splits && hit.is_positive() {
                let keyboard = env.cfg.keyboard_splitters;
                // `Sense::drag()` в egui сразу фокусируемый; без клавиатурного
                // режима разделитель не должен быть «мёртвой» остановкой Tab.
                let sense = if keyboard { Sense::drag() } else { Sense::DRAG };
                let resp = ui.interact(hit, splitter_id, sense);
                if resp.dragged_by(PointerButton::Primary)
                    && ui.ctx().dragged_id() == Some(splitter_id)
                {
                    sink.cache.split_owner = Some(splitter_id);
                }
                if keyboard && resp.has_focus() {
                    // Стрелки принадлежат разделителю, а не навигации фокуса.
                    // Фильтр действует со следующего кадра, поэтому при
                    // получении фокуса просим ровно один кадр (разовая
                    // реакция на событие, не опрос).
                    ui.memory_mut(|mem| {
                        mem.set_focus_lock_filter(
                            splitter_id,
                            EventFilter {
                                tab: false,
                                horizontal_arrows: true,
                                vertical_arrows: true,
                                escape: false,
                            },
                        );
                    });
                    if resp.gained_focus() {
                        ui.ctx().request_repaint();
                    }
                }
                let label = env.cfg.labels.splitter.as_str();
                let percent = f64::from(r) * 100.0;
                ui.ctx().accesskit_node_builder(resp.id, |n| {
                    n.set_role(egui::accesskit::Role::Splitter);
                    n.set_label(label);
                    if keyboard {
                        n.set_min_numeric_value(0.0);
                        n.set_max_numeric_value(100.0);
                        n.set_numeric_value(percent);
                        n.add_action(egui::accesskit::Action::Increment);
                        n.add_action(egui::accesskit::Action::Decrement);
                        n.add_action(egui::accesskit::Action::SetValue);
                    }
                });
                if resp.hovered() || resp.dragged() {
                    ui.ctx().set_cursor_icon(if horizontal {
                        CursorIcon::ResizeHorizontal
                    } else {
                        CursorIcon::ResizeVertical
                    });
                }
                color = if resp.dragged() || resp.has_focus() {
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
fn show_group<T: TabItem, V: DockViewer<T> + ?Sized>(
    ui: &mut Ui,
    g: &mut Group<T>,
    rect: Rect,
    floating: bool,
    env: &Env<'_>,
    sink: &mut Sink<'_, V>,
) {
    let gid = g.id;
    let mut gui = ui.new_child(
        UiBuilder::new()
            // Id не зависит от места в дереве: группа, вынесенная в окно и
            // возвращённая, сохраняет состояние ленты и прокрутки.
            .scope_id(env.area_id.with(("dock-group", gid.0)))
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    gui.set_clip_rect(rect.intersect(ui.clip_rect()));
    // Копируем только изменившееся: сравнение дешевле клонирования строк
    // конфигурации и темы каждый кадр.
    if g.tabs.config != *env.tabs_cfg {
        g.tabs.config.clone_from(env.tabs_cfg);
    }
    // Линия-акцент активной вкладки гаснет в группах без фокуса (пока фокуса
    // нет нигде — не гасим). Копируем только изменившееся.
    let accent_a = if env.focused.is_none() || env.focused == Some(gid) {
        env.theme.tabs.active_accent_alpha
    } else {
        env.theme.tabs.active_accent_alpha * env.theme.unfocused_accent_alpha.clamp(0.0, 1.0)
    };
    let mut want = env.theme.tabs.clone();
    want.active_accent_alpha = accent_a;
    if g.tabs.theme != want {
        g.tabs.theme = want;
    }
    let resp = g
        .tabs
        .show_with_shortcut_owner(&mut gui, env.shortcut_owner == Some(gid));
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
            owner: ui.ctx().dragged_id(),
        }));
    }

    // Фокус: нажатие внутри группы, не перекрытой другим слоем.
    if ui.input(|i| i.pointer.primary_pressed())
        && let Some(p) = ui.input(|i| i.pointer.interact_pos())
        && rect.contains(p)
        && (floating || env.visible.contains(p))
        && ui.ctx().layer_id_at(p).is_none_or(|l| l == gui.layer_id())
    {
        sink.ops.push(Op::Focus(gid));
    }

    let body = Rect::from_min_max(
        Pos2::new(rect.left(), strip.bottom().clamp(rect.top(), rect.bottom())),
        rect.max,
    );
    // Контекстное меню вкладки.
    if env.cfg.context_menu {
        context_menu(&gui, g, &resp, floating, body, env, sink);
    }

    // Тело активной панели.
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
                .scope_id(env.area_id.with(("dock-panel", pid.0)))
                .max_rect(body)
                .layout(Layout::top_down(Align::Min)),
        );
        cui.set_clip_rect(body.intersect(gui.clip_rect()));
        let pctx = panel_ctx(pid, gid, floating, body, env);
        sink.viewer.ui(&mut cui, &mut p.value, &pctx);
    }
}

/// Контекст панели для вьюера.
fn panel_ctx(pid: PanelId, gid: GroupId, floating: bool, body: Rect, env: &Env<'_>) -> PanelCtx {
    PanelCtx {
        panel: pid,
        group: gid,
        floating,
        focused: env.focused == Some(gid),
        maximized: env.maximized == Some(gid),
        rect: body,
    }
}

/// Вкладка открытого меню и его якорь (`None` — у курсора).
type MenuAt = (TabId, Option<Rect>);

/// Контекстное меню вкладки в скине `DockTheme::overlay` (своя `Popup`, чтобы
/// пункты видели флаги панели без копирования).
fn context_menu<T: TabItem, V: DockViewer<T> + ?Sized>(
    gui: &Ui,
    g: &mut Group<T>,
    resp: &egui_tabs::TabResponse,
    floating: bool,
    body: Rect,
    env: &Env<'_>,
    sink: &mut Sink<'_, V>,
) {
    let ctx = gui.ctx();
    let popup_id = env.area_id.with(("dock-menu", g.id.0));
    let requested = resp.context_menu_requested();
    let mem_id = popup_id.with("tab");
    if let Some(t) = requested {
        ctx.data_mut(|d| d.insert_temp::<MenuAt>(mem_id, (t, resp.context_menu_anchor())));
    }
    let open = ctx
        .data(|d| d.get_temp::<MenuAt>(mem_id))
        .filter(|&(t, _)| g.tabs.get(t).is_some());
    let Some((tab, anchor)) = open else {
        ctx.data_mut(|d| d.remove::<MenuAt>(mem_id));
        Popup::close_id(ctx, popup_id);
        return;
    };
    let gid = g.id;
    let strip = g.tabs.strip_id();
    let Some(p) = g.tabs.get_mut(tab) else {
        return;
    };
    let pid = p.id();
    let (can_float, can_dock, can_close) = (p.can_float(), p.can_dock(), p.can_close());
    let pctx = panel_ctx(pid, gid, floating, body, env);
    let is_max = env.maximized == Some(gid);
    let labels = &env.cfg.labels;
    let mut popup = Popup::new(
        popup_id,
        ctx.clone(),
        anchor.map_or(PopupAnchor::PointerFixed, PopupAnchor::ParentRect),
        gui.layer_id(),
    )
    .skin_menu(&env.theme.overlay)
    .open_memory(requested.map(|_| SetOpenCommand::Bool(true)));
    // Меню с клавиатуры: фокус — на первый пункт, по Esc — обратно ленте.
    let owner = strip.filter(|_| anchor.is_some());
    if let Some(owner) = owner {
        popup = egui_tabs::menu_focus::enter(popup, owner, requested.is_some());
    }
    let shown = popup.show(|ui| {
        // Свои пункты вьюера — перед встроенными; разделитель только если
        // вьюер что-то добавил.
        let before = ui.min_rect();
        let viewer_action = sink.viewer.context_menu(ui, &mut p.value, &pctx);
        if ui.min_rect() != before {
            ui.separator();
        }
        let mut cmd = viewer_action.and_then(|a| match a {
            TabMenuAction::Float => {
                (env.docking && can_dock && can_float && !floating).then_some(MenuCmd::Float)
            }
            TabMenuAction::DockBack => {
                (env.docking && can_dock && floating).then_some(MenuCmd::DockBack)
            }
            TabMenuAction::ToggleMaximize => (!floating).then_some(MenuCmd::ToggleMax),
            TabMenuAction::Close => can_close.then_some(MenuCmd::Close),
        });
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
        // Запрос вьюера закрывает меню, даже если действие недоступно.
        if cmd.is_some() || viewer_action.is_some() {
            ui.close();
        }
        cmd
    });
    if let Some(owner) = owner {
        egui_tabs::menu_focus::leave(ctx, popup_id, owner);
    }
    match shown {
        None => ctx.data_mut(|d| d.remove::<MenuAt>(mem_id)),
        Some(r) => match r.inner {
            Some(MenuCmd::Float) => sink.ops.push(Op::Float(pid)),
            Some(MenuCmd::DockBack) => sink.ops.push(Op::DockBack(pid)),
            Some(MenuCmd::ToggleMax) => sink.ops.push(Op::ToggleMax(gid)),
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
fn show_floating<T: TabItem, V: DockViewer<T> + ?Sized>(
    ui: &Ui,
    f: &mut crate::state::Floating<T>,
    env: &Env<'_>,
    sink: &mut Sink<'_, V>,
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
                collapsed: f.collapsed,
                ..WindowState::default()
            },
        );
    }
    if std::mem::take(&mut f.pending_front) {
        WindowPanel::bring_to_front(&ctx, wid);
        sink.cache.z_raise = true;
    }
    // Заголовок копируется в буфер окна только при смене: без выделения
    // строки на каждом кадре.
    let active_title = f
        .group
        .tabs
        .active()
        .and_then(|t| f.group.tabs.get(t))
        .map_or("", |p| p.value.title());
    if f.title != active_title {
        f.title.clear();
        f.title.push_str(active_title);
    }
    let closable = f.group.tabs.iter().all(|(_, p)| p.can_close());
    let mut open = true;
    let mut w = WindowPanel::new(wid)
        .title(f.title.as_str())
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
        if let Some(title) = &r.title {
            sink.cache.windows.push((gid, r.rect, title.layer_id));
        }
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
    // Свёрнутость входит в снимок: смена — повод его сохранить.
    if r.collapsed != f.collapsed {
        f.collapsed = r.collapsed;
        sink.ev.layout_changed = true;
    }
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
            owner: ui.ctx().dragged_id(),
        }));
    }
}

/// Цель под курсором и прямоугольник её превью.
fn hover_target<T: TabItem>(
    ctx: &egui::Context,
    state: &DockState<T>,
    op: DragOp,
    p: Pos2,
    env: &Env<'_>,
) -> Option<(DockTarget, Rect)> {
    let cache = &state.cache;
    let whole = op.panel.is_none();
    let src_len = state.group(op.source).map_or(0, |g| g.tabs.len());
    // Плавающие окна поверх дока: сброс в окно — вкладкой.
    let floating = ctx.memory(|m| {
        let mut front = None;
        for layer in m.layer_ids() {
            if let Some(&(gid, r, layer)) = cache.windows.iter().find(|&&(gid, r, own_layer)| {
                gid != op.source && own_layer == layer && r.contains(p)
            }) {
                front = Some((gid, r, layer));
            }
        }
        front
    });
    let top = ctx.layer_id_at(p);
    let source_layer = source_window_layer(cache, op.source);
    // Одиночная вкладка над телом своего же окна: под ней цели нет (окно за
    // курсором не едет). Целое окно, наоборот, пропускает hit-test насквозь.
    if over_own_window(ctx, cache, op, p) {
        return None;
    }
    if let Some((gid, r, layer)) = floating {
        if top.is_none_or(|top| top == layer || Some(top) == source_layer) {
            return Some((DockTarget::Group(gid, DropZone::Center), r));
        }
        return None;
    }
    if top.is_some_and(|top| top != env.area_layer && Some(top) != source_layer) {
        return None;
    }
    // Цели живут только в видимой части области (за clip-ом их не видно).
    let visible = env.visible;
    if !visible.is_positive() {
        return None;
    }
    if state.root.is_none() {
        return visible
            .contains(p)
            .then_some((DockTarget::Root(DropZone::Center), visible));
    }
    // Кнопки у краёв всей области (при развёрнутой группе — нет).
    if env.maximized.is_none() {
        for (z, r) in targets::edge_buttons(visible, env.m.target) {
            if r.contains(p) {
                return Some((DockTarget::Root(z), z.part_of(visible, env.m.edge_frac)));
            }
        }
    }
    let (gh, grect) = group_hit_at(cache, visible, p)?;
    let own = gh.id == op.source;
    if own && (whole || src_len <= 1) {
        return None;
    }
    for (z, r) in targets::compass(grect, env.m.target) {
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
                zone.part_of(grect, env.m.group_frac),
            ));
        }
    }
    (!own && gh.strip.intersect(visible).contains(p))
        .then_some((DockTarget::Group(gh.id, DropZone::Center), grect))
}

/// Слой окна-источника (если источник плавающий).
fn source_window_layer(cache: &FrameCache, source: GroupId) -> Option<LayerId> {
    cache
        .windows
        .iter()
        .find(|&&(gid, _, _)| gid == source)
        .map(|&(_, _, layer)| layer)
}

/// Одиночная вкладка над телом своего окна: цели под окном скрыты, их нельзя
/// ни выбрать, ни рисовать (`hover_target` и отрисовка используют это условие).
fn over_own_window(ctx: &egui::Context, cache: &FrameCache, op: DragOp, p: Pos2) -> bool {
    let layer = source_window_layer(cache, op.source);
    op.panel.is_some() && layer.is_some() && ctx.layer_id_at(p) == layer
}

/// Докнутая (не плавающая) группа под `p` и её видимая часть: цели группы
/// строятся по ней, а не по полному прямоугольнику.
fn group_hit_at(cache: &FrameCache, visible: Rect, p: Pos2) -> Option<(&GroupHit, Rect)> {
    cache.groups.iter().find_map(|g| {
        let shown = g.rect.intersect(visible);
        (!g.floating && shown.contains(p)).then_some((g, shown))
    })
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
        None => {
            state.is_floating(op.source)
                && state
                    .group_panels(op.source)
                    .eq(state.drag_panels.iter().copied())
        }
    };
    let permitted = match op.panel {
        Some(pid) => state.panel(pid).is_some_and(crate::DockPanel::can_dock),
        None => state.group(op.source).is_some_and(Group::all_can_dock),
    };
    let release = primary_release(&ctx);
    // egui 0.37 (как и 0.36) завершает drag при release любой кнопки. Восстанавливаем
    // только доказанного прежнего владельца, пока Primary ещё зажата.
    if let Some(owner) = op.owner {
        restore_owner_after_secondary_release(&ctx, owner, release);
    }
    let owner_alive = op.owner.is_none_or(|owner| {
        ctx.dragged_id() == Some(owner)
            || (ctx.dragged_id().is_none()
                && ctx.drag_stopped_id() == Some(owner)
                && release.is_some())
    });
    if !alive
        || !owner_alive
        || !permitted
        || !ui.is_enabled()
        || !ctx.input(|i| i.raw.focused)
        || !ctx.memory(|m| m.is_above_modal_layer(ui.layer_id()))
        || ctx.input(|i| i.key_pressed(Key::Escape))
    {
        if op.owner.is_some() && ctx.dragged_id() == op.owner {
            ctx.stop_dragging();
        }
        state.drag = None;
        return;
    }
    let Some(p) = release.or_else(|| ctx.input(|i| i.pointer.interact_pos())) else {
        if op.owner.is_some() && ctx.dragged_id() == op.owner {
            ctx.stop_dragging();
        }
        state.drag = None;
        return;
    };
    ev.dragging = true;
    let target = hover_target(&ctx, state, op, p, env);
    let released = release.is_some();
    if !released && !ctx.input(|i| i.pointer.primary_down()) {
        if op.owner.is_some() && ctx.dragged_id() == op.owner {
            ctx.stop_dragging();
        }
        state.drag = None;
        return;
    }

    // Вынос в окно: панель можно вынести и курсор не над своей группой.
    let src_rect = state.group_rect(op.source);
    let can_float = op.panel.is_some_and(|pid| {
        state.panel(pid).is_some_and(crate::DockPanel::can_float)
            && !src_rect.is_some_and(|r| r.contains(p))
            && ctx.layer_id_at(p).is_none_or(|layer| {
                layer == env.area_layer
                    || state
                        .cache
                        .windows
                        .iter()
                        .any(|&(_, _, own_layer)| own_layer == layer)
            })
    });
    let float_rect = Rect::from_min_size(p - Vec2::new(60.0, 12.0), env.m.float_size);

    if released {
        state.drag = None;
        let source_was_floating = state.is_floating(op.source);
        let event = match (op.panel, target) {
            (Some(pid), Some((t, _))) => state.move_panel_with(pid, t, fracs).ok().map(|(_, e)| e),
            (Some(pid), None) if can_float => state
                .move_panel_with(pid, DockTarget::Float(float_rect), fracs)
                .ok()
                .map(|(_, e)| e),
            (None, Some((t, _))) => {
                let panels: Vec<_> = state.group_panels(op.source).collect();
                state
                    .dock_floating_with(op.source, t, fracs)
                    .ok()
                    .and_then(|()| panels.first().map(|&p| DockEvent::Docked(p)))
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
    // Цели под своим окном скрыты: не рисуем то, что нельзя выбрать.
    if over_own_window(&ctx, &state.cache, op, p) {
        return;
    }
    // Кнопки у краёв области.
    if state.root.is_some() && env.maximized.is_none() {
        for (z, r) in targets::edge_buttons(env.visible, env.m.target) {
            paint_target(&painter, r, z, hovered == Some(DockTarget::Root(z)), t);
        }
    }
    // Компас над группой под курсором.
    let whole = op.panel.is_none();
    let src_len = state.group(op.source).map_or(0, |g| g.tabs.len());
    if let Some((gh, grect)) = group_hit_at(&state.cache, env.visible, p) {
        let own = gh.id == op.source;
        if !(own && (whole || src_len <= 1)) {
            for (z, r) in targets::compass(grect, env.m.target) {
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

/// Завершающая координата принадлежит событию отпускания, а не hover
/// после него (включая `PointerGone` в том же пакете событий).
fn primary_release(ctx: &egui::Context) -> Option<Pos2> {
    ctx.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                ..
            } => Some(*pos),
            _ => None,
        })
    })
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
        // Группу могла убрать операция этого же кадра (закрыли последнюю
        // вкладку): фокус на пустоту перетёр бы живой.
        Op::Focus(g) => {
            if state.group(g).is_some() {
                state.focused = Some(g);
            }
        }
        Op::Close(pid) => {
            if state.panel(pid).is_some_and(crate::DockPanel::can_close)
                && state.remove_panel(pid).is_some()
            {
                ev.push(DockEvent::Closed(pid));
            }
        }
        Op::CloseWindow(g) => {
            let panels: Vec<_> = state.group_panels(g).collect();
            for pid in panels {
                if env.cfg.defer_close {
                    ev.push(DockEvent::CloseRequested(pid));
                } else if state.remove_panel(pid).is_some() {
                    ev.push(DockEvent::Closed(pid));
                }
            }
        }
        Op::ToggleMax(g) => {
            if state.toggle_maximize(g).is_ok() {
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
            if let Ok((_, e)) = state.move_panel_with(pid, DockTarget::Float(rect), fracs) {
                ev.push(e);
            }
        }
        Op::DockBack(pid) => {
            if env.docking
                && let Ok(e) = state.dock_back_with(pid, fracs)
            {
                ev.push(e);
            }
        }
        // Уже учтено до обработки перетаскивания.
        Op::StartDrag(_) => {}
    }
}
