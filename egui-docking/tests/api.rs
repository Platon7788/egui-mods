//! Публичный API 0.2: ошибки операций, итераторы запросов, полнота и версии
//! снимка раскладки (свёрнутость окон, «дом», порядок слоёв).

use egui::{Event, Pos2, Rect, Vec2};
use egui_docking::{
    DockConfig, DockError, DockEvents, DockLayout, DockPanel, DockState, DockTarget, DockTheme,
    DropZone, FloatingLayout, GroupId, GroupLayout, LayoutError, LayoutLimits, LayoutNode, PanelId,
    SplitAxis, dock_area,
};
use egui_tabs::TabItem;
use egui_test_rig::{Rig, ev};
use std::time::Duration;

#[derive(Debug)]
struct View(String);

impl TabItem for View {
    fn title(&self) -> &str {
        &self.0
    }
}

fn panel(name: &str) -> DockPanel<View> {
    DockPanel::new(name, View(name.to_owned()))
}

fn pid(name: &str) -> PanelId {
    PanelId::named(name)
}

fn rect(x: f32, y: f32) -> Rect {
    Rect::from_min_size(Pos2::new(x, y), Vec2::new(300.0, 200.0))
}

/// Док, на который не влияют чужие тесты: ходим кадрами через общий Rig.
struct Harness {
    rig: Rig,
    dock: DockState<View>,
    cfg: DockConfig,
    area_id: egui::Id,
}

impl Harness {
    fn new(dock: DockState<View>) -> Self {
        let mut h = Self {
            rig: Rig::new([900.0, 700.0]).warmed_up(),
            dock,
            cfg: DockConfig::docking(),
            area_id: egui::Id::NULL,
        };
        // Появление окон и анимации затухают за конечное число кадров.
        h.settle(40);
        h
    }

    fn frame(&mut self, events: Vec<Event>) -> DockEvents {
        self.frame_timed(events).0
    }

    /// Кадр и запрошенная задержка следующей перерисовки.
    fn frame_timed(&mut self, events: Vec<Event>) -> (DockEvents, Duration) {
        let (dock, cfg) = (&mut self.dock, &self.cfg);
        let theme = DockTheme::default();
        let mut out = DockEvents::default();
        let frame = self.rig.frame(events, |ui| {
            self.area_id = ui.make_persistent_id("dock");
            out = dock_area(ui, "dock", dock, cfg, &theme, |ui, v, _| {
                ui.label(v.0.as_str());
            });
        });
        (out, frame.repaint_delay())
    }

    /// Порядок окон в снимке (по первой панели), от заднего к переднему.
    fn order(&self) -> Vec<PanelId> {
        self.dock
            .layout()
            .floating
            .iter()
            .map(|f| f.group.panels[0])
            .collect()
    }

    fn settle(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(vec![]);
        }
    }

    fn window_id(&self, g: GroupId) -> (egui::Id, &'static str, u64) {
        (self.area_id, "dock-float", g.get())
    }
}

/// Свернуть / развернуть окно снаружи через `WindowState`.
fn set_collapsed(ctx: &egui::Context, id: impl std::hash::Hash + std::fmt::Debug + Copy, on: bool) {
    let mut s = egui_window::WindowPanel::state(ctx, id).unwrap_or_default();
    s.collapsed = on;
    egui_window::WindowPanel::set_state(ctx, id, s);
}

/// A = [a1, a2], B = [b1, b2] справа.
fn two_groups() -> (DockState<View>, GroupId, GroupId) {
    let mut d = DockState::new([panel("a1"), panel("a2")]);
    let a = d.root_group().unwrap();
    let b = d
        .split(a, DropZone::Right, 0.5, [panel("b1"), panel("b2")])
        .unwrap();
    (d, a, b)
}

/// Группа, которой больше нет (создана и опустошена).
fn ghost_group(d: &mut DockState<View>) -> GroupId {
    let a = d.root_group().unwrap();
    let g = d.split(a, DropZone::Bottom, 0.5, [panel("ghost")]).unwrap();
    drop(d.remove_panel(pid("ghost")));
    assert!(!d.is_floating(g) && d.group_panels(g).next().is_none());
    g
}

// ─── DockError: каждый путь отказа ─────────────────────────────────────

#[test]
fn unknown_panel_everywhere() {
    let (mut d, a, _) = two_groups();
    let ghost = pid("nobody");
    let before = d.layout();
    let err = DockError::UnknownPanel(ghost);
    assert_eq!(
        d.move_panel(ghost, DockTarget::Group(a, DropZone::Center)),
        Err(err)
    );
    assert_eq!(d.float_panel(ghost, rect(0.0, 0.0)), Err(err));
    assert_eq!(d.dock_panel_back(ghost), Err(err));
    assert_eq!(d.set_active(ghost), Err(err));
    assert!(d.remove_panel(ghost).is_none());
    assert_eq!(d.layout(), before, "отказ ничего не меняет");
}

#[test]
fn unknown_group_everywhere() {
    let (mut d, ..) = two_groups();
    let g = ghost_group(&mut d);
    let before = d.layout();
    let err = DockError::UnknownGroup(g);
    assert_eq!(
        d.move_panel(pid("a1"), DockTarget::Group(g, DropZone::Center)),
        Err(err)
    );
    assert_eq!(d.set_maximized(Some(g)), Err(err));
    assert_eq!(d.toggle_maximize(g), Err(err));
    assert_eq!(
        d.dock_floating(g, DockTarget::Root(DropZone::Center)),
        Err(err)
    );
    let r = d.split(g, DropZone::Left, 0.5, [panel("x")]).unwrap_err();
    assert_eq!(r.error(), err);
    assert_eq!(r.panels().len(), 1);
    let r = d.add_to_group(g, panel("y")).unwrap_err();
    assert_eq!(r.error(), err);
    assert_eq!(r.into_panels()[0].id(), pid("y"));
    assert_eq!(d.layout(), before, "отказы ничего не меняют");
    // Неизвестная цель-окно при возврате окна в док.
    let f = d.add_floating([panel("f1")], rect(10.0, 10.0)).unwrap();
    let with_window = d.layout();
    assert_eq!(
        d.dock_floating(f, DockTarget::Group(g, DropZone::Center)),
        Err(err)
    );
    assert!(d.is_floating(f), "окно осталось окном");
    assert_eq!(d.layout(), with_window);
}

#[test]
fn floating_vs_docked_mismatches() {
    let (mut d, a, _) = two_groups();
    let f = d.add_floating([panel("f1")], rect(10.0, 10.0)).unwrap();
    let before = d.layout();
    // Операции над деревом не принимают окно.
    let r = d.split(f, DropZone::Right, 0.5, [panel("x")]).unwrap_err();
    assert_eq!(r.error(), DockError::NotDocked(f));
    assert_eq!(d.set_maximized(Some(f)), Err(DockError::NotDocked(f)));
    assert_eq!(d.toggle_maximize(f), Err(DockError::NotDocked(f)));
    // Операции над окном не принимают группу дерева.
    assert_eq!(
        d.dock_floating(a, DockTarget::Root(DropZone::Center)),
        Err(DockError::NotFloating(a))
    );
    assert_eq!(d.dock_panel_back(pid("a1")), Err(DockError::NotFloating(a)));
    assert_eq!(d.layout(), before);
}

#[test]
fn invalid_targets() {
    let (mut d, a, _) = two_groups();
    let f = d
        .add_floating([panel("f1"), panel("f2")], rect(10.0, 10.0))
        .unwrap();
    let before = d.layout();
    let r = d.split(a, DropZone::Center, 0.5, [panel("x")]).unwrap_err();
    assert_eq!(r.error(), DockError::InvalidTarget);
    // В свою же группу центром.
    assert_eq!(
        d.move_panel(pid("a1"), DockTarget::Group(a, DropZone::Center)),
        Err(DockError::InvalidTarget)
    );
    // В своё же окно.
    assert_eq!(
        d.move_panel(pid("f1"), DockTarget::Group(f, DropZone::Right)),
        Err(DockError::InvalidTarget)
    );
    // Окно как цель само для себя; `Float` как цель возврата в док.
    assert_eq!(
        d.dock_floating(f, DockTarget::Group(f, DropZone::Center)),
        Err(DockError::InvalidTarget)
    );
    assert_eq!(
        d.dock_floating(f, DockTarget::Float(rect(0.0, 0.0))),
        Err(DockError::InvalidTarget)
    );
    assert_eq!(d.layout(), before, "отказы ничего не меняют");
    // Сплит группы из одной этой панели.
    let single = d.split(a, DropZone::Bottom, 0.5, [panel("s1")]).unwrap();
    let with_single = d.layout();
    assert_eq!(
        d.move_panel(pid("s1"), DockTarget::Group(single, DropZone::Left)),
        Err(DockError::InvalidTarget)
    );
    assert_eq!(d.layout(), with_single);
}

#[test]
fn add_floating_error_does_not_consume_a_group_id() {
    let (mut d, ..) = two_groups();
    let probe = |d: &mut DockState<View>| {
        let g = d.add_floating([panel("probe")], rect(0.0, 0.0)).unwrap();
        drop(d.remove_panel(pid("probe")));
        g.get()
    };
    let first = probe(&mut d);
    assert_eq!(
        d.add_floating(Vec::<DockPanel<View>>::new(), rect(0.0, 0.0)),
        Err(DockError::EmptyPanels)
    );
    assert_eq!(probe(&mut d), first + 1, "отказ не расходует счётчик id");
}

#[test]
fn rejected_into_parts_and_error_source() {
    use std::error::Error;
    let (mut d, a, _) = two_groups();
    let r = d.split(a, DropZone::Center, 0.5, [panel("x")]).unwrap_err();
    assert_eq!(
        r.source().map(ToString::to_string),
        Some(DockError::InvalidTarget.to_string())
    );
    let (error, panels) = r.into_parts();
    assert_eq!(error, DockError::InvalidTarget);
    assert_eq!(panels[0].id(), pid("x"));
    // `Rejected` не требует `TabItem` от данных.
    struct Plain;
    fn needs_error<T>()
    where
        egui_docking::Rejected<T>: std::error::Error,
    {
    }
    needs_error::<Plain>();
}

#[test]
fn empty_panels() {
    let (mut d, a, _) = two_groups();
    let r = d
        .split(a, DropZone::Right, 0.5, Vec::<DockPanel<View>>::new())
        .unwrap_err();
    assert_eq!(r.error(), DockError::EmptyPanels);
    assert!(r.into_panels().is_empty());
    assert_eq!(
        d.add_floating(Vec::<DockPanel<View>>::new(), rect(0.0, 0.0)),
        Err(DockError::EmptyPanels)
    );
}

/// Дерево на пределе по глубине: каждый сплит ещё один уровень.
fn saturate(d: &mut DockState<View>) -> GroupId {
    let g = d.root_group().unwrap();
    let mut i = 0;
    while d
        .split(g, DropZone::Right, 0.5, [panel(&format!("s{i}"))])
        .is_ok()
    {
        i += 1;
    }
    g
}

#[test]
fn split_budget_in_move_and_dock_floating() {
    let mut d = DockState::new([panel("a1"), panel("a2")]);
    let g = saturate(&mut d);
    let f = d
        .add_floating([panel("f1"), panel("f2")], rect(10.0, 10.0))
        .unwrap();
    let before = d.layout();
    assert_eq!(
        d.move_panel(pid("a1"), DockTarget::Group(g, DropZone::Left)),
        Err(DockError::SplitBudget)
    );
    assert_eq!(
        d.move_panel(pid("f1"), DockTarget::Root(DropZone::Top)),
        Err(DockError::SplitBudget)
    );
    assert_eq!(
        d.dock_floating(f, DockTarget::Root(DropZone::Left)),
        Err(DockError::SplitBudget)
    );
    assert_eq!(d.layout(), before, "бюджетный отказ не меняет док");
    // Без нового сплита (центр) место есть.
    assert_eq!(
        d.move_panel(pid("f1"), DockTarget::Group(g, DropZone::Center)),
        Ok(())
    );
}

#[test]
fn well_defined_no_op_successes() {
    let (mut d, a, _) = two_groups();
    // Уже активная панель: Ok, структура та же.
    let active = d.active_panel(a).unwrap();
    let before = d.layout();
    assert_eq!(d.set_active(active), Ok(()));
    assert_eq!(d.set_active(active), Ok(()));
    assert_eq!(d.layout(), before);
    // Восстановление без развёрнутой группы — Ok; разворот/свёртка идемпотентны.
    assert_eq!(d.set_maximized(None), Ok(()));
    assert_eq!(d.set_maximized(Some(a)), Ok(()));
    assert_eq!(d.set_maximized(Some(a)), Ok(()));
    assert_eq!(d.maximized(), Some(a));
    assert_eq!(d.toggle_maximize(a), Ok(false));
    assert_eq!(d.maximized(), None);
    assert_eq!(d.toggle_maximize(a), Ok(true));
    assert_eq!(d.maximized(), Some(a));
}

#[test]
fn float_panel_returns_the_new_window() {
    let (mut d, ..) = two_groups();
    let g = d.float_panel(pid("a1"), rect(30.0, 40.0)).unwrap();
    assert!(d.is_floating(g));
    assert_eq!(d.group_of(pid("a1")), Some(g));
    assert_eq!(d.dock_panel_back(pid("a1")), Ok(()));
    assert!(!d.is_floating(g) && d.group_of(pid("a1")).is_some());
}

#[test]
fn errors_display_and_implement_error() {
    let (mut d, a, _) = two_groups();
    let e = DockError::UnknownPanel(pid("x"));
    assert!(e.to_string().contains("unknown panel"));
    let _: &dyn std::error::Error = &e;
    let rejected = d.split(a, DropZone::Center, 0.5, [panel("x")]).unwrap_err();
    assert_eq!(rejected.to_string(), DockError::InvalidTarget.to_string());
    assert!(format!("{rejected:?}").contains("InvalidTarget"));
    let _: &dyn std::error::Error = &rejected;
    // `DockError` — Copy + Eq + Hash: годится ключом и сравнивается.
    let copy = e;
    assert_eq!(e, copy);
}

// ─── Запросы без аллокации ──────────────────────────────────────────────

#[test]
fn query_iterators_are_lazy_and_ordered() {
    let (mut d, a, b) = two_groups();
    let f1 = d.add_floating([panel("f1")], rect(0.0, 0.0)).unwrap();
    let f2 = d.add_floating([panel("f2")], rect(50.0, 50.0)).unwrap();
    assert_eq!(d.docked_groups().collect::<Vec<_>>(), vec![a, b]);
    assert_eq!(d.floating_groups().len(), 2, "ExactSizeIterator");
    assert_eq!(d.floating_groups().collect::<Vec<_>>(), vec![f1, f2]);
    assert_eq!(
        d.group_panels(b).collect::<Vec<_>>(),
        vec![pid("b1"), pid("b2")]
    );
    let g = ghost_group(&mut d);
    assert_eq!(d.group_panels(g).count(), 0, "нет группы — пусто");
    // Ленивость: берём один элемент, не обходя остальное.
    assert_eq!(d.docked_groups().next(), Some(a));
    assert_eq!(d.group_panels(a).next(), Some(pid("a1")));
}

// ─── Снимок раскладки: полнота ──────────────────────────────────────────

fn make(names: &'static [&'static str]) -> impl FnMut(PanelId) -> Option<DockPanel<View>> {
    move |id| names.iter().find(|n| pid(n) == id).map(|n| panel(n))
}

const ALL: &[&str] = &["a1", "a2", "b1", "b2", "f1", "f2", "g1"];

#[test]
fn builders_construct_a_current_version_layout() {
    let layout = DockLayout::new(
        Some(LayoutNode::split(
            SplitAxis::Horizontal,
            0.4,
            GroupLayout::new([pid("a1"), pid("a2")]).with_active(pid("a2")),
            GroupLayout::new([pid("b1")]).with_active(pid("b1")),
        )),
        vec![
            FloatingLayout::new(
                rect(10.0, 20.0),
                GroupLayout::new([pid("f1")]).with_active(pid("f1")),
            )
            .with_collapsed(true)
            .with_home(pid("b1")),
        ],
    )
    .with_maximized(pid("a1"));
    assert_eq!(layout.version, DockLayout::VERSION);
    assert_eq!(DockLayout::VERSION, 2);
    let d = DockState::from_layout(&layout, make(ALL)).unwrap();
    assert_eq!(d.panel_count(), 4);
    let back = d.layout();
    assert_eq!(back.floating[0].pos, [10.0, 20.0]);
    assert_eq!(back.floating[0].size, [300.0, 200.0]);
    assert!(back.floating[0].collapsed);
    assert_eq!(back.floating[0].home, Some(pid("b1")));
    assert_eq!(back.maximized, Some(pid("a2")), "развёрнута группа a1/a2");
    assert_eq!(back, layout.clone().with_maximized(pid("a2")));
}

#[test]
fn newer_version_is_rejected_without_touching_anything() {
    let (mut d, ..) = two_groups();
    let mut layout = d.layout();
    layout.version = DockLayout::VERSION + 1;
    assert_eq!(
        layout.validate(LayoutLimits::default()),
        Err(LayoutError::UnsupportedVersion(3))
    );
    let before = d.layout();
    assert_eq!(
        d.apply_layout(&layout),
        Err(LayoutError::UnsupportedVersion(3))
    );
    assert_eq!(d.layout(), before);
    let mut calls = 0;
    let err = DockState::<View>::from_layout(&layout, |_| {
        calls += 1;
        None
    })
    .map(|_| ())
    .unwrap_err();
    assert_eq!(err.error(), LayoutError::UnsupportedVersion(3));
    assert_eq!(calls, 0, "фабрика не вызывалась");
    assert!(err.to_string().contains("unsupported"));
    // Другие версии (в том числе 1 и 0) отвергаются.
    layout.version = 1;
    assert_eq!(
        layout.validate(LayoutLimits::default()),
        Err(LayoutError::UnsupportedVersion(1))
    );
    layout.version = 0;
    assert_eq!(
        layout.validate(LayoutLimits::default()),
        Err(LayoutError::UnsupportedVersion(0))
    );
}

#[test]
fn collapsed_state_roundtrips_and_toggling_is_a_layout_change() {
    let mut d = DockState::new([panel("a1")]);
    let f = d.add_floating([panel("f1")], rect(100.0, 100.0)).unwrap();
    let mut h = Harness::new(d);
    assert!(!h.dock.layout().floating[0].collapsed);
    set_collapsed(h.rig.ctx(), h.window_id(f), true);
    let mut changed = 0;
    for _ in 0..3 {
        changed += usize::from(h.frame(vec![]).layout_changed());
    }
    assert_eq!(changed, 1, "смена свёрнутости — ровно одно изменение");
    let saved = h.dock.layout();
    assert!(saved.floating[0].collapsed);

    // Новый док и новый контекст: окно появляется свёрнутым.
    let restored = DockState::from_layout(&saved, make(ALL)).unwrap();
    let mut h2 = Harness::new(restored);
    let g = h2.dock.floating_groups().next().unwrap();
    assert_eq!(
        egui_window::WindowPanel::state(h2.rig.ctx(), h2.window_id(g))
            .filter(|s| s.pos.is_some())
            .map(|s| s.collapsed),
        Some(true)
    );
    assert!(h2.dock.layout().floating[0].collapsed);
    assert!(
        !h2.frame(vec![]).layout_changed(),
        "восстановление не шумит изменением"
    );
}

/// Два перекрывающихся окна и документ с окном «дома».
fn windows_dock() -> (DockState<View>, GroupId, GroupId) {
    let mut d = DockState::new([panel("a1")]);
    let f1 = d.add_floating([panel("f1")], rect(100.0, 100.0)).unwrap();
    let f2 = d.add_floating([panel("f2")], rect(140.0, 130.0)).unwrap();
    (d, f1, f2)
}

#[test]
fn floating_windows_are_saved_back_to_front_and_restored_in_that_order() {
    let (d, f1, f2) = windows_dock();
    let mut h = Harness::new(d);
    // Новое окно поднято: f1 сзади, f2 спереди.
    let order = |d: &DockState<View>| {
        d.layout()
            .floating
            .iter()
            .map(|f| f.group.panels[0])
            .collect::<Vec<_>>()
    };
    assert_eq!(order(&h.dock), vec![pid("f1"), pid("f2")]);
    // Пользователь (или код) поднимает f1.
    h.dock.set_active(pid("f1")).unwrap();
    let mut changed = false;
    for _ in 0..4 {
        changed |= h.frame(vec![]).layout_changed();
    }
    assert!(changed, "перестановка слоёв — изменение снимка");
    assert_eq!(
        order(&h.dock),
        vec![pid("f2"), pid("f1")],
        "f1 теперь спереди"
    );
    assert_eq!(h.dock.floating_groups().collect::<Vec<_>>(), vec![f1, f2]);

    let saved = h.dock.layout();
    // Без кадров порядок снимка = порядок раскладки.
    let fresh = DockState::from_layout(&saved, make(ALL)).unwrap();
    assert_eq!(order(&fresh), vec![pid("f2"), pid("f1")]);
    // После показа реальные слои совпадают с сохранённым порядком.
    let mut h2 = Harness::new(fresh);
    for _ in 0..4 {
        h2.frame(vec![]);
    }
    assert_eq!(order(&h2.dock), vec![pid("f2"), pid("f1")]);
    assert_eq!(h2.dock.layout(), saved);
}

#[test]
fn unrendered_windows_keep_storage_order() {
    let (d, ..) = windows_dock();
    let l = d.layout();
    assert_eq!(l.floating[0].group.panels, vec![pid("f1")]);
    assert_eq!(l.floating[1].group.panels, vec![pid("f2")]);
}

#[test]
fn idle_with_several_windows_reports_nothing_and_requests_no_repaint() {
    let (d, ..) = windows_dock();
    let mut h = Harness::new(d);
    for _ in 0..10 {
        let (events, delay) = h.frame_timed(vec![]);
        assert!(!events.layout_changed());
        assert_eq!(delay, Duration::MAX, "простой без перерисовок");
    }
}

#[test]
fn programmatic_raise_is_reported_after_one_requested_frame() {
    let (d, ..) = windows_dock();
    let mut h = Harness::new(d);
    h.settle(3);
    assert_eq!(h.order(), vec![pid("f1"), pid("f2")]);
    h.dock.set_active(pid("f1")).unwrap();
    // Кадр подъёма просит ровно один следующий кадр.
    let (_, delay) = h.frame_timed(vec![]);
    assert_eq!(
        delay,
        Duration::ZERO,
        "egui применил подъём в конце прохода"
    );
    // В нём порядок уже виден: layout() актуален, событие ровно одно.
    let mut changes = 0;
    let (events, _) = h.frame_timed(vec![]);
    changes += usize::from(events.layout_changed());
    assert_eq!(h.order(), vec![pid("f2"), pid("f1")]);
    // Затухание анимаций окна конечно, дальше полная тишина (не цикл).
    let mut quiet_after = None;
    for n in 0..60 {
        let (events, delay) = h.frame_timed(vec![]);
        changes += usize::from(events.layout_changed());
        if delay == Duration::MAX {
            quiet_after = Some(n);
            break;
        }
    }
    assert!(quiet_after.is_some(), "перерисовки не прекращаются");
    for _ in 0..6 {
        let (events, delay) = h.frame_timed(vec![]);
        changes += usize::from(events.layout_changed());
        assert_eq!(delay, Duration::MAX);
    }
    assert_eq!(changes, 1);
}

#[test]
fn click_raise_is_reported_without_further_input() {
    let (d, ..) = windows_dock();
    let mut h = Harness::new(d);
    h.settle(3);
    // Заголовок заднего окна f1 не перекрыт окном f2.
    let mut changes = 0;
    let (events, _) = h.frame_timed(ev::click(Pos2::new(110.0, 108.0), egui::Modifiers::NONE));
    changes += usize::from(events.layout_changed());
    for _ in 0..6 {
        let (events, delay) = h.frame_timed(vec![]);
        changes += usize::from(events.layout_changed());
        assert!(delay == Duration::MAX || delay == Duration::ZERO);
    }
    assert_eq!(h.order(), vec![pid("f2"), pid("f1")], "клик поднял f1");
    assert_eq!(changes, 1, "ровно одно изменение");
    let (_, delay) = h.frame_timed(vec![]);
    assert_eq!(delay, Duration::MAX);
}

#[test]
fn restore_into_a_used_context_does_not_fake_a_reorder() {
    let (d, ..) = windows_dock();
    let mut h = Harness::new(d);
    h.settle(2);
    let before_raise = h.dock.layout();
    h.dock.set_active(pid("f1")).unwrap();
    h.settle(5);
    assert_eq!(h.order(), vec![pid("f2"), pid("f1")]);
    // Тот же контекст, свежий док: id групп начинаются с 1, в памяти egui
    // лежат старые слои с теми же id и обратным порядком.
    h.dock = DockState::from_layout(&before_raise, make(ALL)).unwrap();
    for _ in 0..8 {
        let (events, _) = h.frame_timed(vec![]);
        assert!(
            !events.layout_changed(),
            "восстановление — не действие пользователя"
        );
    }
    let (events, delay) = h.frame_timed(vec![]);
    assert!(!events.layout_changed());
    assert_eq!(delay, Duration::MAX);
    assert_eq!(h.order(), vec![pid("f1"), pid("f2")], "порядок из снимка");
    assert_eq!(h.dock.layout(), before_raise);
    // Дальше пользовательский подъём снова замечается.
    h.dock.set_active(pid("f2")).unwrap();
    let mut changed = false;
    for _ in 0..4 {
        changed |= h.frame(vec![]).layout_changed();
    }
    assert!(!changed, "f2 и так сверху — перестановки нет");
    h.dock.set_active(pid("f1")).unwrap();
    for _ in 0..4 {
        changed |= h.frame(vec![]).layout_changed();
    }
    assert!(changed);
}

#[test]
fn dock_back_after_restore_uses_the_home_anchor() {
    let (mut d, a, b) = two_groups();
    let f = d.float_panel(pid("b2"), rect(200.0, 200.0)).unwrap();
    let saved = d.layout();
    assert_eq!(
        saved.floating[0].home,
        Some(pid("b1")),
        "якорь — панель дома"
    );
    let _ = (a, b, f);

    let mut restored = DockState::from_layout(&saved, make(ALL)).unwrap();
    restored.dock_panel_back(pid("b2")).unwrap();
    assert_eq!(
        restored.group_of(pid("b2")),
        restored.group_of(pid("b1")),
        "вернулась в группу якоря, а не в первую"
    );
    assert_ne!(restored.group_of(pid("b2")), restored.group_of(pid("a1")));
}

#[test]
fn dock_back_without_resolvable_home_falls_back_to_the_first_group() {
    let (mut d, ..) = two_groups();
    d.float_panel(pid("b2"), rect(200.0, 200.0)).unwrap();
    let saved = d.layout();
    // Якорь `b1` фабрика больше не создаёт — «дом» неразрешим.
    let mut restored = DockState::from_layout(&saved, make(&["a1", "a2", "b2"])).unwrap();
    assert_eq!(restored.layout().floating[0].home, None);
    restored.dock_panel_back(pid("b2")).unwrap();
    assert_eq!(restored.group_of(pid("b2")), restored.group_of(pid("a1")));
}

#[test]
fn home_is_dropped_when_its_group_is_gone() {
    let (mut d, ..) = two_groups();
    d.float_panel(pid("b2"), rect(200.0, 200.0)).unwrap();
    // b1 уходит из группы B: B пуста и убрана — дома больше нет.
    let _ = d.remove_panel(pid("b1"));
    assert_eq!(d.layout().floating[0].home, None);
}

#[test]
fn apply_layout_restores_collapsed_and_home_too() {
    let (mut d, ..) = two_groups();
    d.float_panel(pid("b2"), rect(200.0, 200.0)).unwrap();
    let saved = d.layout();
    d.dock_panel_back(pid("b2")).unwrap();
    d.apply_layout(&saved).unwrap();
    assert_eq!(d.layout(), saved);
    d.dock_panel_back(pid("b2")).unwrap();
    assert_eq!(d.group_of(pid("b2")), d.group_of(pid("b1")));
}

#[test]
fn restore_without_a_window_gets_no_spurious_raise_for_a_single_window() {
    // Один восстановленный документ не «поднимается» повторно: порядок
    // слоёв важен только при нескольких окнах.
    let mut d = DockState::new([panel("a1")]);
    d.add_floating([panel("f1")], rect(10.0, 10.0)).unwrap();
    let saved = d.layout();
    let mut h = Harness::new(DockState::from_layout(&saved, make(ALL)).unwrap());
    assert!(!h.frame(vec![]).layout_changed());
}

// ─── serde ──────────────────────────────────────────────────────────────

#[cfg(feature = "serde")]
mod serde_tests {
    use super::*;

    #[test]
    fn snapshot_without_version_is_rejected_by_serde() {
        // Формат 0.1: ни `version`, ни `collapsed` / `home` у окна.
        let json = r#"{
            "root": {"Split": {"axis": "Horizontal", "ratio": 0.3,
                "a": {"Group": {"panels": [1, 2], "active": 2}},
                "b": {"Group": {"panels": [3], "active": null}}}},
            "floating": [{"group": {"panels": [4], "active": null},
                          "pos": [10.0, 20.0], "size": [300.0, 200.0]}],
            "maximized": null
        }"#;
        assert!(
            serde_json::from_str::<DockLayout>(json).is_err(),
            "version обязателен"
        );
        // С явной версией 1 данные разбираются, но формат не поддерживается.
        let v1 = json.replacen('{', r#"{"version": 1,"#, 1);
        let layout: DockLayout = serde_json::from_str(&v1).expect("разбирается");
        assert_eq!(layout.version, 1);
        assert!(!layout.floating[0].collapsed);
        assert_eq!(layout.floating[0].home, None);
        let err = DockState::from_layout(&layout, |id| {
            Some(DockPanel::new(id, View(format!("p{}", id.0))))
        })
        .map(|_| ())
        .unwrap_err();
        assert_eq!(err.error(), LayoutError::UnsupportedVersion(1));
    }

    #[test]
    fn unsupported_version_in_json_is_rejected_on_restore() {
        let layout: DockLayout =
            serde_json::from_str(r#"{"version": 99, "root": null}"#).expect("разбирается");
        assert_eq!(layout.version, 99);
        let mut d = DockState::new([panel("keep")]);
        assert_eq!(
            d.apply_layout(&layout),
            Err(LayoutError::UnsupportedVersion(99))
        );
        assert!(d.contains(pid("keep")));
    }

    #[test]
    fn full_roundtrip_with_collapsed_home_and_order() {
        let (mut d, ..) = two_groups();
        d.float_panel(pid("b2"), rect(200.0, 200.0)).unwrap();
        d.add_floating([panel("f1")], rect(20.0, 30.0)).unwrap();
        let layout = d.layout();
        let json = serde_json::to_string(&layout).unwrap();
        assert!(json.contains("\"version\":2"), "{json}");
        let back: DockLayout = serde_json::from_str(&json).unwrap();
        assert_eq!(back, layout);
        assert_eq!(back.floating[0].home, Some(pid("b1")));
    }
}
