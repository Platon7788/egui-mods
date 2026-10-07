//! Headless-тесты дока на `egui-test-rig`.

use egui::{Event, Modifiers, Pos2, Rect, Vec2};
use egui_dock_lite::{
    DockConfig, DockEvent, DockEvents, DockLayout, DockPanel, DockState, DockTarget, DockTheme,
    DropZone, GroupId, LayoutNode, PanelId, SplitAxis, dock_area, targets,
};
use egui_tabs::TabItem;
use egui_test_rig::{Rig, ev};

#[derive(Debug)]
struct View {
    title: String,
}

impl TabItem for View {
    fn title(&self) -> &str {
        &self.title
    }
}

fn panel(name: &str) -> DockPanel<View> {
    DockPanel::new(
        name,
        View {
            title: name.to_owned(),
        },
    )
}

fn pid(name: &str) -> PanelId {
    PanelId::named(name)
}

struct Harness {
    rig: Rig,
    dock: DockState<View>,
    cfg: DockConfig,
    theme: DockTheme,
    was_dragging: bool,
    area_id: egui::Id,
}

impl Harness {
    /// Два столбца: A = [a1, a2] слева, B = [b1] справа.
    fn two_columns(cfg: DockConfig) -> (Self, GroupId, GroupId) {
        let mut dock = DockState::new([panel("a1"), panel("a2")]);
        let a = dock.root_group().unwrap();
        let b = dock
            .split(a, DropZone::Right, 0.5, [panel("b1")])
            .expect("сплит");
        let mut h = Self {
            rig: Rig::new([800.0, 600.0]).warmed_up(),
            dock,
            cfg,
            theme: DockTheme::default(),
            was_dragging: false,
            area_id: egui::Id::NULL,
        };
        h.settle(3);
        (h, a, b)
    }

    fn frame(&mut self, events: Vec<Event>) -> DockEvents {
        let (dock, cfg, theme) = (&mut self.dock, &self.cfg, &self.theme);
        let mut out = DockEvents::default();
        self.rig.frame(events, |ui| {
            self.area_id = ui.make_persistent_id("dock");
            out = dock_area(ui, "dock", dock, cfg, theme, |ui, v, _ctx| {
                ui.label(v.title.as_str());
            });
        });
        out
    }

    fn settle(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(vec![]);
        }
    }

    /// Перетаскивание основной кнопкой; события всех кадров.
    fn drag(&mut self, from: Pos2, to: Pos2, steps: usize) -> Vec<DockEvent> {
        let mut all = Vec::new();
        let mut dragging = false;
        all.extend_from_slice(self.frame(ev::press(from, Modifiers::NONE)).events());
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let e = self.frame(vec![Event::PointerMoved(from + (to - from) * t)]);
            dragging |= e.is_dragging();
            all.extend_from_slice(e.events());
        }
        // Кадр «постоять» над целью: превью строится по прошлому кадру.
        let e = self.frame(vec![Event::PointerMoved(to)]);
        dragging |= e.is_dragging();
        all.extend_from_slice(e.events());
        all.extend_from_slice(self.frame(ev::release(to, Modifiers::NONE)).events());
        self.settle(2);
        self.was_dragging = dragging;
        all
    }
}

/// Точка на первой вкладке группы (трапеция: скос слева).
fn first_tab(h: &Harness, g: GroupId) -> Pos2 {
    let s = h.dock.strip_rect(g).expect("лента");
    Pos2::new(s.left() + 34.0, s.top() + 12.0)
}

fn compass(h: &Harness, g: GroupId, z: DropZone) -> Pos2 {
    let r = h.dock.group_rect(g).expect("группа");
    targets::compass(r, h.cfg.drop_target_size)
        .into_iter()
        .find(|(zz, _)| *zz == z)
        .unwrap()
        .1
        .center()
}

#[test]
fn disabled_mode_ignores_drags() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::default());
    assert!(!h.cfg.docking_enabled, "докинг выключен по умолчанию");
    let members_before = members(&h);
    let from = first_tab(&h, a);
    let to = compass(&h, b, DropZone::Center);
    let evs = h.drag(from, to, 8);
    assert!(!h.was_dragging, "целей докинга нет");
    assert!(
        !evs.iter().any(|e| matches!(
            e,
            DockEvent::Moved(_) | DockEvent::Floated(_) | DockEvent::Docked(_)
        )),
        "{evs:?}"
    );
    assert_eq!(
        members(&h),
        members_before,
        "перестановка внутри ленты допустима, состав групп — нет"
    );
    assert!(h.dock.floating_groups().is_empty());
    // Меню и программное API остаются у приложения: раскладка из кода
    // меняется и без флага.
    assert!(
        h.dock
            .move_panel(pid("a1"), DockTarget::Group(b, DropZone::Center))
    );
    assert_eq!(h.dock.group_of(pid("a1")), Some(b));
}

#[test]
fn drag_tab_between_groups() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let evs = h.drag(first_tab(&h, a), compass(&h, b, DropZone::Center), 8);
    assert!(h.was_dragging);
    assert!(evs.contains(&DockEvent::Moved(pid("a1"))), "{evs:?}");
    assert_eq!(h.dock.group_panels(b), vec![pid("b1"), pid("a1")]);
    assert_eq!(h.dock.active_panel(b), Some(pid("a1")));
    assert_eq!(h.dock.group_panels(a), vec![pid("a2")]);
    assert_eq!(h.dock.focused_group(), Some(b));
}

#[test]
fn tab_dropped_on_other_strip_joins_group() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    // Сначала уводим вниз (отрыв), затем на ленту B.
    let from = first_tab(&h, a);
    let strip_b = h.dock.strip_rect(b).unwrap();
    let mid = Pos2::new(from.x, 300.0);
    h.frame(ev::press(from, Modifiers::NONE));
    for p in [
        from + Vec2::new(0.0, 20.0),
        mid,
        strip_b.center() + Vec2::new(40.0, 0.0),
    ] {
        h.frame(vec![Event::PointerMoved(p)]);
    }
    let to = strip_b.center() + Vec2::new(60.0, 0.0);
    h.frame(vec![Event::PointerMoved(to)]);
    let e = h.frame(ev::release(to, Modifiers::NONE));
    assert!(e.events().contains(&DockEvent::Moved(pid("a1"))), "{e:?}");
    assert_eq!(h.dock.group_of(pid("a1")), Some(b));
}

#[test]
fn split_via_edge_drop() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    let rb = h.dock.group_rect(b).unwrap();
    let evs = h.drag(first_tab(&h, a), compass(&h, b, DropZone::Bottom), 8);
    assert!(evs.contains(&DockEvent::Moved(pid("a1"))), "{evs:?}");
    let groups = h.dock.docked_groups();
    assert_eq!(groups.len(), 3);
    let new = h.dock.group_of(pid("a1")).unwrap();
    assert!(new != a && new != b);
    let (nb, nn) = (
        h.dock.group_rect(b).unwrap(),
        h.dock.group_rect(new).unwrap(),
    );
    assert!(
        nn.top() > nb.bottom() - 1.0,
        "новая группа под B: {nb:?} {nn:?}"
    );
    assert!((nb.height() + nn.height() - rb.height()).abs() < h.cfg.splitter_width + 1.0);
    assert!(evs.iter().any(|e| matches!(e, DockEvent::Moved(_))));

    // Край всей области: слева от всего дерева.
    let area = h.dock.area_rect();
    let left = targets::edge_buttons(area, h.cfg.drop_target_size)[0];
    assert_eq!(left.0, DropZone::Left);
    let evs = h.drag(first_tab(&h, b), left.1.center(), 8);
    assert!(evs.contains(&DockEvent::Moved(pid("b1"))), "{evs:?}");
    let g = h.dock.group_of(pid("b1")).unwrap();
    let r = h.dock.group_rect(g).unwrap();
    assert!((r.left() - area.left()).abs() < 1.0);
    assert!((r.height() - area.height()).abs() < 1.0, "во всю высоту");
    match h.dock.layout().root {
        Some(LayoutNode::Split { axis, .. }) => assert_eq!(axis, SplitAxis::Horizontal),
        other => panic!("{other:?}"),
    }
}

#[test]
fn float_out_and_redock() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::docking());
    // Мимо целей (угол группы B, не компас) — вынос в окно.
    let rb = h.dock.group_rect(b).unwrap();
    let to = Pos2::new(rb.left() + 60.0, rb.bottom() - 40.0);
    let evs = h.drag(first_tab(&h, a), to, 8);
    assert!(evs.contains(&DockEvent::Floated(pid("a1"))), "{evs:?}");
    let floats = h.dock.floating_groups();
    assert_eq!(floats.len(), 1);
    let f = floats[0];
    assert!(h.dock.is_floating(f));
    assert_eq!(h.dock.group_panels(f), vec![pid("a1")]);
    // Окно появилось с fade-in: даём ему несколько кадров.
    h.settle(4);
    let body = h.dock.group_rect(f).expect("окно показано");
    let wid = (h.area_id, "dock-float", f.get());
    assert!(egui_window::WindowPanel::state(h.rig.ctx(), wid).is_some());

    // Тянем окно за заголовок на центр группы A — возврат в док.
    let title = Pos2::new(body.left() + 30.0, body.top() - 12.0);
    let evs = h.drag(title, compass(&h, a, DropZone::Center), 10);
    assert!(h.was_dragging);
    assert!(evs.contains(&DockEvent::Docked(pid("a1"))), "{evs:?}");
    assert!(h.dock.floating_groups().is_empty());
    assert!(egui_window::WindowPanel::state(h.rig.ctx(), wid).is_none());
    assert_eq!(h.dock.group_of(pid("a1")), Some(a));

    // Меню «открепить» → окно, «вернуть в док» → домой.
    assert!(h.dock.float_panel(
        pid("b1"),
        Rect::from_min_size(Pos2::new(50.0, 50.0), Vec2::splat(200.0))
    ));
    assert_eq!(h.dock.docked_groups(), vec![a]);
    assert!(h.dock.dock_panel_back(pid("b1")));
    assert_eq!(
        h.dock.group_of(pid("b1")),
        Some(a),
        "группа B исчезла — в первую"
    );
}

#[test]
fn context_menu_floats_and_docks_back() {
    let (mut h, a, _b) = Harness::two_columns(DockConfig::docking());
    let tab = first_tab(&h, a);
    h.frame(ev::right_click(tab, Modifiers::NONE));
    let out = {
        let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
        h.rig.frame(vec![], |ui| {
            dock_area(ui, "dock", dock, cfg, theme, |_, _, _| {});
        })
    };
    let item = out.find_text("Открепить в окно").expect("пункт меню");
    let p = item.pos + item.galley.size() * 0.5;
    let e = h.frame(ev::click(p, Modifiers::NONE));
    assert!(e.events().contains(&DockEvent::Floated(pid("a1"))), "{e:?}");
    let f = h.dock.group_of(pid("a1")).unwrap();
    assert!(h.dock.is_floating(f));
    h.settle(4);
    let wid = (h.area_id, "dock-float", f.get());
    assert!(egui_window::WindowPanel::state(h.rig.ctx(), wid).is_some());
    h.frame(ev::right_click(first_tab(&h, f), Modifiers::NONE));
    let out = {
        let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
        h.rig.frame(vec![], |ui| {
            dock_area(ui, "dock", dock, cfg, theme, |_, _, _| {});
        })
    };
    let item = out
        .find_text("Вернуть в док")
        .expect("возврат доступен в меню");
    let e = h.frame(ev::click(
        item.pos + item.galley.size() * 0.5,
        Modifiers::NONE,
    ));
    assert!(e.events().contains(&DockEvent::Docked(pid("a1"))), "{e:?}");
    assert!(egui_window::WindowPanel::state(h.rig.ctx(), wid).is_none());
    assert_eq!(
        h.dock.group_of(pid("a1")),
        Some(a),
        "домой — в исходную группу"
    );
}

#[test]
fn splitter_resize_respects_min_sizes() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::default());
    let s = h.dock.splitter_rects()[0];
    let min = h.cfg.min_group_size.x;
    // Разделители тянутся и без докинга.
    h.drag(s.center(), Pos2::new(2.0, s.center().y), 6);
    let ra = h.dock.group_rect(a).unwrap();
    assert!(ra.width() >= min - 0.5, "{ra:?}");
    assert!(ra.width() <= min + 1.5, "упёрлись в минимум: {ra:?}");
    let s = h.dock.splitter_rects()[0];
    let evs = h.drag(s.center(), Pos2::new(798.0, s.center().y), 6);
    let rb = h.dock.group_rect(b).unwrap();
    assert!(rb.width() >= min - 0.5, "{rb:?}");
    let _ = evs;
    // Серединка — снова пропорционально.
    let s = h.dock.splitter_rects()[0];
    h.drag(s.center(), Pos2::new(300.0, s.center().y), 6);
    let ra = h.dock.group_rect(a).unwrap();
    assert!((ra.right() - 300.0).abs() < 4.0, "{ra:?}");
}

#[test]
fn floating_panel_transfer_keeps_remaining_window_until_last_tab_closes() {
    let (mut h, a, _) = Harness::two_columns(DockConfig::docking());
    let f = h
        .dock
        .add_floating(
            [panel("f1"), panel("f2")],
            Rect::from_min_size(Pos2::new(50.0, 50.0), Vec2::new(300.0, 200.0)),
        )
        .unwrap();
    h.settle(4);
    let wid = (h.area_id, "dock-float", f.get());
    let events = h.drag(first_tab(&h, f), compass(&h, a, DropZone::Center), 8);
    assert!(events.contains(&DockEvent::Docked(pid("f1"))), "{events:?}");
    assert_eq!(h.dock.group_panels(f), vec![pid("f2")]);
    assert!(egui_window::WindowPanel::state(h.rig.ctx(), wid).is_some());
    h.frame(ev::right_click(first_tab(&h, f), Modifiers::NONE));
    let out = {
        let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
        h.rig.frame(vec![], |ui| {
            dock_area(ui, "dock", dock, cfg, theme, |_, _, _| {});
        })
    };
    let item = out.find_text("Закрыть").expect("закрытие вкладки доступно");
    let events = h.frame(ev::click(
        item.pos + item.galley.size() * 0.5,
        Modifiers::NONE,
    ));
    assert!(
        events.events().contains(&DockEvent::Closed(pid("f2"))),
        "{events:?}"
    );
    assert!(!h.dock.is_floating(f));
    assert!(egui_window::WindowPanel::state(h.rig.ctx(), wid).is_none());
}

#[test]
fn nan_config_and_layout_do_not_panic() {
    let layout = DockLayout {
        root: Some(LayoutNode::Split {
            axis: SplitAxis::Vertical,
            ratio: f32::NAN,
            a: Box::new(LayoutNode::Group(egui_dock_lite::GroupLayout {
                panels: vec![pid("a1")],
                active: None,
            })),
            b: Box::new(LayoutNode::Group(egui_dock_lite::GroupLayout {
                panels: vec![pid("b1"), pid("gone")],
                active: Some(pid("b1")),
            })),
        }),
        floating: vec![egui_dock_lite::FloatingLayout {
            group: egui_dock_lite::GroupLayout {
                panels: vec![pid("f1")],
                active: None,
            },
            pos: [f32::NAN, f32::INFINITY],
            size: [-5.0, f32::NAN],
        }],
        maximized: None,
    };
    let dock = DockState::from_layout(&layout, |id| {
        ["a1", "b1", "f1"]
            .into_iter()
            .find(|n| pid(n) == id)
            .map(panel)
    });
    assert_eq!(dock.panel_count(), 3, "неизвестный id пропущен");
    match dock.layout().root {
        Some(LayoutNode::Split { ratio, .. }) => assert_eq!(ratio, 0.5),
        other => panic!("{other:?}"),
    }
    let fl = &dock.layout().floating[0];
    assert!(fl.pos.iter().chain(&fl.size).all(|v| v.is_finite()));

    let cfg = DockConfig {
        docking_enabled: true,
        splitter_width: f32::NAN,
        min_group_size: Vec2::new(f32::NAN, f32::INFINITY),
        tear_off_distance: -1.0,
        drop_target_size: f32::NAN,
        edge_drop_fraction: f32::NAN,
        group_drop_fraction: -3.0,
        float_size: Vec2::splat(f32::NAN),
        ..DockConfig::default()
    };
    let mut h = Harness {
        rig: Rig::new([400.0, 300.0]).warmed_up(),
        dock,
        cfg,
        theme: DockTheme::default(),
        was_dragging: false,
        area_id: egui::Id::NULL,
    };
    h.settle(3);
    for g in h.dock.docked_groups() {
        let r = h.dock.group_rect(g).unwrap();
        assert!(r.min.is_finite() && r.max.is_finite(), "{r:?}");
    }
    let s = h.dock.splitter_rects()[0];
    h.drag(s.center(), Pos2::new(200.0, f32::MAX), 3);
    h.settle(2);
    // Крошечная область: минимумы не помещаются — без паники.
    h.rig.set_size([20.0, 10.0]);
    h.settle(2);
}

#[test]
fn per_panel_deny() {
    let mut dock = DockState::new([
        panel("a1").allow_docking(false),
        panel("a2").allow_float(false),
    ]);
    let a = dock.root_group().unwrap();
    let b = dock.split(a, DropZone::Right, 0.5, [panel("b1")]).unwrap();
    let mut h = Harness {
        rig: Rig::new([800.0, 600.0]).warmed_up(),
        dock,
        cfg: DockConfig::docking(),
        theme: DockTheme::default(),
        was_dragging: false,
        area_id: egui::Id::NULL,
    };
    h.settle(3);
    let members_before = members(&h);
    // a1 запретила докинг — перетаскивание не отрывает её от ленты.
    let evs = h.drag(first_tab(&h, a), compass(&h, b, DropZone::Center), 8);
    assert!(!h.was_dragging);
    assert!(
        !evs.iter().any(|e| matches!(e, DockEvent::Moved(_))),
        "{evs:?}"
    );
    assert_eq!(members(&h), members_before);

    // a2 можно переносить, но не выносить в окно: сброс мимо целей —
    // отмена.
    h.dock.set_active(pid("a2"));
    assert!(h.dock.panel(pid("a1")).is_some_and(|p| !p.can_dock()));
    let second = {
        let s = h.dock.strip_rect(a).unwrap();
        // Первый drag мог переставить a1 за a2 (перестановка внутри ленты
        // разрешена). Вторая вкладка — правее первой на ширину (≥ 72 px).
        let idx = h.dock.group_panels(a).iter().position(|&p| p == pid("a2"));
        Pos2::new(s.left() + 34.0 + 72.0 * idx.unwrap() as f32, s.top() + 12.0)
    };
    let rb = h.dock.group_rect(b).unwrap();
    let evs = h.drag(second, Pos2::new(rb.left() + 60.0, rb.bottom() - 40.0), 8);
    assert!(h.was_dragging, "a2 докинг разрешён");
    assert!(
        !evs.iter().any(|e| matches!(e, DockEvent::Floated(_))),
        "{evs:?}"
    );
    assert!(h.dock.floating_groups().is_empty());
    let evs = h.drag(second, compass(&h, b, DropZone::Center), 8);
    assert!(evs.contains(&DockEvent::Moved(pid("a2"))), "{evs:?}");
}

#[test]
fn close_and_defer_close() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::default());
    // Программное удаление: опустевшая группа схлопывается.
    assert!(h.dock.remove_panel(pid("b1")).is_some());
    assert_eq!(h.dock.docked_groups(), vec![a]);
    assert!(h.dock.group_rect(b).is_some(), "кэш прошлого кадра");
    h.settle(1);
    assert!(h.dock.group_rect(b).is_none());
    assert!(h.dock.splitter_rects().is_empty());

    // Панель с запретом закрытия не закрывается и из меню.
    h.dock.panel_mut(pid("a1")).unwrap().set_closable(false);
    assert!(!h.dock.panel(pid("a1")).unwrap().can_close());

    // defer_close: только запрос.
    h.cfg.defer_close = true;
    h.dock.set_active(pid("a2"));
    h.settle(1);
    let tab = h.dock.strip_rect(a).unwrap();
    h.frame(ev::right_click(
        Pos2::new(tab.left() + 34.0 + 72.0, tab.top() + 12.0),
        Modifiers::NONE,
    ));
    let out = {
        let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
        h.rig.frame(vec![], |ui| {
            dock_area(ui, "dock", dock, cfg, theme, |_, _, _| {});
        })
    };
    let item = out.find_text("Закрыть").expect("пункт «Закрыть»");
    let e = h.frame(ev::click(
        item.pos + item.galley.size() * 0.5,
        Modifiers::NONE,
    ));
    assert!(
        e.events().contains(&DockEvent::CloseRequested(pid("a2"))),
        "{e:?}"
    );
    assert!(h.dock.contains(pid("a2")));
    assert!(!e.layout_changed());
}

#[test]
fn maximize_toggles_on_double_click() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::default());
    h.rig.set_dt(0.05);
    let e = h.frame(ev::double_click(first_tab(&h, b), Modifiers::NONE));
    assert!(
        e.events().contains(&DockEvent::MaximizeToggled(Some(b))),
        "{e:?}"
    );
    // Пауза длиннее окна двойного клика — следующий будет новым.
    h.rig.set_dt(0.5);
    h.settle(2);
    h.rig.set_dt(0.05);
    assert_eq!(h.dock.maximized(), Some(b));
    assert_eq!(h.dock.group_rect(b), Some(h.dock.area_rect()));
    assert!(h.dock.group_rect(a).is_none(), "остальные скрыты");
    let e = h.frame(ev::double_click(first_tab(&h, b), Modifiers::NONE));
    assert!(
        e.events().contains(&DockEvent::MaximizeToggled(None)),
        "{e:?}"
    );
    h.settle(1);
    assert!(h.dock.group_rect(a).is_some());
}

#[test]
fn layout_is_stable_across_frames() {
    let (mut h, _a, _b) = Harness::two_columns(DockConfig::docking());
    let layout = h.dock.layout();
    let rects = |h: &Harness| {
        h.dock
            .docked_groups()
            .into_iter()
            .map(|g| h.dock.group_rect(g).unwrap())
            .collect::<Vec<_>>()
    };
    let first = rects(&h);
    for _ in 0..5 {
        let e = h.frame(vec![]);
        assert!(!e.layout_changed());
        assert!(e.events().is_empty());
        assert_eq!(rects(&h), first);
    }
    assert_eq!(h.dock.layout(), layout);
}

#[test]
fn apply_layout_rearranges_existing_panels() {
    let (mut h, _a, _b) = Harness::two_columns(DockConfig::default());
    let saved = h.dock.layout();
    assert!(
        h.dock
            .move_panel(pid("b1"), DockTarget::Root(DropZone::Top))
    );
    assert!(h.dock.float_panel(
        pid("a2"),
        Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::splat(150.0))
    ));
    assert_ne!(h.dock.layout(), saved);
    h.dock.apply_layout(&saved);
    assert_eq!(h.dock.layout(), saved);
    assert_eq!(h.dock.panel_count(), 3);
    h.settle(2);
}

#[test]
fn accesskit_roles() {
    use egui::accesskit::Role;
    let (mut h, _a, _b) = Harness::two_columns(DockConfig::default());
    h.rig.ctx().enable_accesskit();
    h.settle(1);
    let (dock, cfg, theme) = (&mut h.dock, &h.cfg, &h.theme);
    let out = h.rig.frame(vec![], |ui| {
        dock_area(ui, "dock", dock, cfg, theme, |ui, v, _| {
            ui.label(v.title.as_str());
        });
    });
    let update = out.accesskit_update().expect("AccessKit");
    let roles: Vec<Role> = update.nodes.iter().map(|(_, n)| n.role()).collect();
    for r in [Role::Splitter, Role::TabList, Role::Tab, Role::TabPanel] {
        assert!(roles.contains(&r), "нет {r:?}: {roles:?}");
    }
    let panels = update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::TabPanel)
        .count();
    assert_eq!(panels, 2, "тело активной панели в каждой группе");
}

#[cfg(feature = "serde")]
#[test]
fn serde_round_trip() {
    let (mut h, a, b) = Harness::two_columns(DockConfig::default());
    h.dock
        .split(b, DropZone::Bottom, 0.3, [panel("c1")])
        .unwrap();
    h.dock
        .add_floating(
            [panel("f1"), panel("f2")],
            Rect::from_min_size(Pos2::new(40.0, 50.0), Vec2::new(300.0, 200.0)),
        )
        .unwrap();
    h.dock.set_active(pid("a2"));
    h.dock.set_maximized(Some(a));
    let layout = h.dock.layout();
    let json = serde_json::to_string(&layout).unwrap();
    let back: DockLayout = serde_json::from_str(&json).unwrap();
    assert_eq!(back, layout);
    // Id панели — число (стабильно между запусками).
    assert!(json.contains(&pid("a1").0.to_string()));
    let restored = DockState::from_layout(&back, |id| {
        ["a1", "a2", "b1", "c1", "f1", "f2"]
            .into_iter()
            .find(|n| pid(n) == id)
            .map(panel)
    });
    assert_eq!(restored.layout(), layout);
    assert_eq!(restored.focused_panel(), None);
    assert_eq!(
        restored.active_panel(restored.group_of(pid("a1")).unwrap()),
        Some(pid("a2"))
    );
    // Старый/чужой снимок без полей читается.
    let empty: DockLayout = serde_json::from_str("{}").unwrap();
    assert_eq!(empty, DockLayout::default());
}

/// Состав групп дерева (без порядка внутри ленты) и число окон.
fn members(h: &Harness) -> (Vec<Vec<PanelId>>, usize) {
    let groups = h
        .dock
        .docked_groups()
        .into_iter()
        .map(|g| {
            let mut v = h.dock.group_panels(g);
            v.sort();
            v
        })
        .collect();
    (groups, h.dock.floating_groups().len())
}
