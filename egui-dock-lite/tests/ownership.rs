//! Владение панелями: ни одна операция не роняет (`Drop`) панель, кроме явно
//! удалённой, и не теряет и не дублирует `PanelId`.

use std::{cell::RefCell, collections::HashSet, rc::Rc};

use egui::{Pos2, Rect, Vec2};
use egui_dock_lite::{
    DockError, DockEvent, DockLayout, DockPanel, DockState, DockTarget, DropZone, GroupId,
    LayoutError, LayoutLimits, PanelId,
};
use egui_tabs::TabItem;

type Log = Rc<RefCell<Vec<&'static str>>>;

/// Панель, записывающая своё уничтожение.
struct Counted {
    name: &'static str,
    log: Log,
}

impl TabItem for Counted {
    fn title(&self) -> &str {
        self.name
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.log.borrow_mut().push(self.name);
    }
}

fn panel(log: &Log, name: &'static str) -> DockPanel<Counted> {
    DockPanel::new(
        name,
        Counted {
            name,
            log: log.clone(),
        },
    )
}

fn pid(name: &str) -> PanelId {
    PanelId::named(name)
}

/// A = [a1, a2], B = [b1] справа, окно F = [f1, f2].
fn dock(log: &Log) -> (DockState<Counted>, GroupId, GroupId, GroupId) {
    let mut d = DockState::new([panel(log, "a1"), panel(log, "a2")]);
    let a = d.root_group().unwrap();
    let b = d
        .split(a, DropZone::Right, 0.5, [panel(log, "b1")])
        .unwrap();
    let f = d
        .add_floating(
            [panel(log, "f1"), panel(log, "f2")],
            Rect::from_min_size(Pos2::new(50.0, 50.0), Vec2::new(300.0, 200.0)),
        )
        .unwrap();
    (d, a, b, f)
}

const ALL: [&str; 5] = ["a1", "a2", "b1", "f1", "f2"];

/// Все id на месте ровно по разу и ничего не уничтожено.
#[track_caller]
fn assert_intact(d: &DockState<Counted>, log: &Log) {
    assert!(log.borrow().is_empty(), "лишний Drop: {:?}", log.borrow());
    let ids: Vec<_> = d.panels().map(DockPanel::id).collect();
    assert_eq!(ids.len(), ALL.len(), "{ids:?}");
    assert_eq!(ids.iter().copied().collect::<HashSet<_>>().len(), ids.len());
    assert_eq!(d.panel_count(), ALL.len());
    for n in ALL {
        assert!(d.contains(pid(n)), "потеряна {n}");
    }
}

#[test]
fn rejected_apply_layout_drops_nothing() {
    let log = Log::default();
    let (mut d, ..) = dock(&log);
    let before = d.layout();
    let mut deep = before.clone();
    for _ in 0..200 {
        deep.root = Some(egui_dock_lite::LayoutNode::Split {
            axis: egui_dock_lite::SplitAxis::Vertical,
            ratio: 0.5,
            a: Box::new(deep.root.take().unwrap()),
            b: Box::new(egui_dock_lite::LayoutNode::Group(
                egui_dock_lite::GroupLayout::default(),
            )),
        });
    }
    assert_eq!(d.apply_layout(&deep), Err(LayoutError::DepthLimit));
    assert!(d.apply_layout(&deep).is_err());
    assert_eq!(
        d.apply_layout_with(&before, LayoutLimits::default().max_panels(1)),
        Err(LayoutError::PanelLimit)
    );
    assert_eq!(d.layout(), before);
    assert_intact(&d, &log);
}

#[test]
fn apply_layout_reorder_keeps_every_owner() {
    let log = Log::default();
    let (mut d, ..) = dock(&log);
    let saved = d.layout();
    assert!(
        d.move_panel(pid("b1"), DockTarget::Root(DropZone::Top))
            .is_ok()
    );
    assert!(
        d.float_panel(
            pid("a2"),
            Rect::from_min_size(Pos2::ZERO, Vec2::splat(120.0))
        )
        .is_ok()
    );
    let first = d.root_group().unwrap();
    assert!(
        d.move_panel(pid("a1"), DockTarget::Group(first, DropZone::Bottom))
            .is_ok()
    );
    d.apply_layout(&saved).unwrap();
    assert_eq!(d.layout(), saved);
    assert_intact(&d, &log);
    // Панели вне снимка не теряются: уходят в первую группу.
    let mut partial = DockLayout::default();
    partial.root = saved.root.clone();
    partial.floating.clear();
    d.apply_layout(&partial).unwrap();
    assert_intact(&d, &log);
}

#[test]
fn rejected_split_hands_panels_back_without_dropping() {
    let log = Log::default();
    let (mut d, a, ..) = dock(&log);
    // Center — не сплит.
    let back = d
        .split(
            a,
            DropZone::Center,
            0.5,
            [panel(&log, "x1"), panel(&log, "x2")],
        )
        .unwrap_err();
    assert_eq!(back.error(), DockError::InvalidTarget);
    assert_eq!(back.panels().len(), 2);
    assert!(
        log.borrow().is_empty(),
        "владельцы возвращены, не уничтожены"
    );
    let order: Vec<_> = back.panels().iter().map(DockPanel::id).collect();
    assert_eq!(order, vec![pid("x1"), pid("x2")], "порядок сохранён");
    drop(back);
    assert_eq!(
        *log.borrow(),
        vec!["x1", "x2"],
        "ушли только по нашему drop"
    );
    log.borrow_mut().clear();
    // Плавающая группа сплита не имеет.
    let f = d.floating_groups().next().unwrap();
    let back = d
        .split(f, DropZone::Right, 0.5, [panel(&log, "y1")])
        .unwrap_err();
    assert_eq!(back.error(), DockError::NotDocked(f));
    assert_eq!(back.panels().len(), 1);
    assert!(log.borrow().is_empty());
    drop(back);
    log.borrow_mut().clear();
    // Пустой набор: терять нечего, но причина точная.
    let back = d
        .split(a, DropZone::Right, 0.5, Vec::<DockPanel<Counted>>::new())
        .unwrap_err();
    assert_eq!(back.error(), DockError::EmptyPanels);
    assert!(back.into_panels().is_empty());
    assert_intact(&d, &log);
}

#[test]
fn rejected_add_to_group_hands_the_panel_back() {
    let log = Log::default();
    let (mut d, ..) = dock(&log);
    let ghost = {
        let a = d.root_group().unwrap();
        let g = d
            .split(a, DropZone::Bottom, 0.5, [panel(&log, "g1")])
            .unwrap();
        drop(d.remove_panel(pid("g1")));
        g
    };
    log.borrow_mut().clear();
    let back = d.add_to_group(ghost, panel(&log, "z1")).unwrap_err();
    assert_eq!(back.error(), DockError::UnknownGroup(ghost));
    assert!(log.borrow().is_empty(), "панель не уничтожена");
    let panels = back.into_panels();
    assert_eq!(panels.len(), 1);
    assert_eq!(panels[0].id(), pid("z1"));
    assert!(!d.contains(pid("z1")));
    drop(panels);
    assert_eq!(*log.borrow(), vec!["z1"]);
    log.borrow_mut().clear();
    assert_intact(&d, &log);
}

#[test]
fn programmatic_moves_never_drop_panels() {
    let log = Log::default();
    let (mut d, _, b, f) = dock(&log);
    assert!(
        d.move_panel(pid("a1"), DockTarget::Group(b, DropZone::Center))
            .is_ok()
    );
    assert!(
        d.move_panel(pid("a2"), DockTarget::Group(b, DropZone::Bottom))
            .is_ok()
    );
    assert!(
        d.move_panel(pid("b1"), DockTarget::Root(DropZone::Left))
            .is_ok()
    );
    assert!(
        d.float_panel(
            pid("a1"),
            Rect::from_min_size(Pos2::ZERO, Vec2::splat(150.0))
        )
        .is_ok()
    );
    assert!(d.dock_panel_back(pid("a1")).is_ok());
    let fl = d.group_of(pid("f1")).unwrap();
    assert_eq!(fl, f);
    assert!(
        d.dock_floating(f, DockTarget::Root(DropZone::Right))
            .is_ok()
    );
    assert!(d.set_active(pid("a2")).is_ok());
    assert!(d.set_maximized(d.root_group()).is_ok());
    assert!(d.set_maximized(None).is_ok());
    assert_intact(&d, &log);
    // Перенос в несуществующую цель падает назад в док, не теряя панель.
    // Группа существовала и исчезла вместе с последней панелью: её id мёртв
    // (GroupId — счётчик конкретного дока, чужой док дал бы живой id).
    let a = d.root_group().unwrap();
    let ghost = d
        .split(a, DropZone::Bottom, 0.5, [panel(&log, "g1")])
        .unwrap();
    drop(d.remove_panel(pid("g1")));
    log.borrow_mut().clear();
    assert!(d.group_panels(ghost).next().is_none(), "группы больше нет");
    let before = d.layout();
    for zone in [DropZone::Center, DropZone::Left] {
        assert!(
            d.move_panel(pid("b1"), DockTarget::Group(ghost, zone))
                .is_err()
        );
    }
    assert_eq!(d.layout(), before, "отказ ничего не меняет");
    assert_intact(&d, &log);
}

#[test]
fn only_explicitly_removed_panel_is_dropped() {
    let log = Log::default();
    let (mut d, ..) = dock(&log);
    let removed = d.remove_panel(pid("b1")).expect("панель");
    assert!(
        log.borrow().is_empty(),
        "возвращена владельцу, не уничтожена"
    );
    assert!(!d.contains(pid("b1")));
    assert_eq!(d.panel_count(), ALL.len() - 1);
    drop(removed);
    assert_eq!(*log.borrow(), vec!["b1"]);
    log.borrow_mut().clear();
    // Последняя панель окна: окно исчезает, остальное цело.
    drop(d.remove_panel(pid("f1")));
    drop(d.remove_panel(pid("f2")));
    assert_eq!(*log.borrow(), vec!["f1", "f2"]);
    assert!(d.floating_groups().next().is_none());
    for n in ["a1", "a2"] {
        assert!(d.contains(pid(n)));
    }
}

#[test]
fn factory_with_wrong_id_drops_only_its_own_output() {
    let log = Log::default();
    let (d, ..) = dock(&log);
    let layout = d.layout();
    drop(d);
    log.borrow_mut().clear();
    // Ошибка целиком: панель фабрики возвращена в `RestoreError`, а не
    // уничтожена; в доке ничего живого не остаётся, дубликатов нет.
    let r = DockState::from_layout(&layout, |_| Some(panel(&log, "x")));
    let e = r.err().expect("ожидалась ошибка");
    assert!(matches!(e.error(), LayoutError::FactoryIdMismatch { .. }));
    assert!(log.borrow().is_empty(), "владелец возвращён, не уничтожен");
    assert_eq!(e.into_panels().len(), 1);
    assert_eq!(*log.borrow(), vec!["x"], "ушла только по нашему drop");
    log.borrow_mut().clear();
    // Честная фабрика: ничего не уничтожено.
    let names: Vec<&'static str> = ALL.to_vec();
    let d = DockState::from_layout(&layout, |id| {
        names.iter().find(|n| pid(n) == id).map(|n| panel(&log, n))
    })
    .unwrap();
    assert_intact(&d, &log);
}

#[test]
fn ui_close_through_the_dock_drops_exactly_the_closed_panel() {
    use egui::Modifiers;
    use egui_dock_lite::{DockConfig, DockTheme, dock_area};
    use egui_test_rig::{Rig, ev};
    let log = Log::default();
    let (mut d, a, ..) = dock(&log);
    let rig = Rig::new([800.0, 600.0]).warmed_up();
    let (cfg, theme) = (DockConfig::default(), DockTheme::default());
    let frame = |d: &mut DockState<Counted>, events| {
        let mut out = egui_dock_lite::DockEvents::default();
        rig.frame(events, |ui| {
            out = dock_area(ui, "own", d, &cfg, &theme, |ui, v, _| {
                ui.label(v.name);
            });
        });
        out
    };
    for _ in 0..4 {
        frame(&mut d, vec![]);
    }
    let strip = d.strip_rect(a).unwrap();
    // Закрыть крестик первой вкладки: средняя кнопка по вкладке.
    let tab = Pos2::new(strip.left() + 34.0, strip.top() + 12.0);
    let e = frame(
        &mut d,
        ev::click_button(tab, egui::PointerButton::Middle, Modifiers::NONE),
    );
    let closed: Vec<_> = e.closed().collect();
    assert_eq!(closed, vec![pid("a1")], "{e:?}");
    assert!(matches!(e.events()[0], DockEvent::Closed(_)));
    assert_eq!(*log.borrow(), vec!["a1"], "уничтожена только закрытая");
    for n in ["a2", "b1", "f1", "f2"] {
        assert!(d.contains(pid(n)));
    }
}

/// Фабрика по именам; на запросе с номером `bad_at` отдаёт чужую панель `wrong`.
fn lying_factory(
    log: &Log,
    bad_at: usize,
    wrong: &'static str,
) -> impl FnMut(PanelId) -> Option<DockPanel<Counted>> {
    let log = log.clone();
    let mut n = 0;
    move |id| {
        n += 1;
        if n == bad_at {
            return Some(panel(&log, wrong));
        }
        ALL.iter().find(|x| pid(x) == id).map(|x| panel(&log, x))
    }
}

#[test]
fn mismatch_on_third_call_returns_every_made_panel_without_dropping() {
    let log = Log::default();
    let (d, ..) = dock(&log);
    let layout = d.layout();
    drop(d);
    log.borrow_mut().clear();
    // Третий запрос (b1) получает чужую "x".
    let err = DockState::from_layout_with(
        &layout,
        LayoutLimits::default(),
        lying_factory(&log, 3, "x"),
    )
    .map(|_| ())
    .unwrap_err();
    assert!(
        log.borrow().is_empty(),
        "ничего не уничтожено: {:?}",
        log.borrow()
    );
    assert!(matches!(
        err.error(),
        LayoutError::FactoryIdMismatch { requested, returned }
            if requested == pid("b1") && returned == pid("x")
    ));
    let names: Vec<_> = err.panels().iter().map(|p| p.value.name).collect();
    assert_eq!(names, vec!["a1", "a2", "x"], "вызовы прекращены на отказе");
    // Приложение забирает владение; уничтожение только по его drop.
    let back = err.into_panels();
    assert!(log.borrow().is_empty());
    drop(back);
    assert_eq!(log.borrow().len(), 3);
}

#[test]
fn duplicate_returned_id_is_rejected_and_nothing_dropped() {
    let log = Log::default();
    let (d, ..) = dock(&log);
    let layout = d.layout();
    drop(d);
    log.borrow_mut().clear();
    // На запрос b1 фабрика возвращает вторую "a1": дубликат живого id.
    let err = DockState::from_layout_with(
        &layout,
        LayoutLimits::default(),
        lying_factory(&log, 3, "a1"),
    )
    .map(|_| ())
    .unwrap_err();
    assert!(matches!(
        err.error(),
        LayoutError::FactoryIdMismatch { requested, returned }
            if requested == pid("b1") && returned == pid("a1")
    ));
    assert!(log.borrow().is_empty());
    assert_eq!(err.into_panels().len(), 3);
}

#[test]
fn budget_error_calls_no_factory_and_returns_no_panels() {
    let log = Log::default();
    let (d, ..) = dock(&log);
    let layout = d.layout();
    let mut calls = 0;
    let err =
        DockState::<Counted>::from_layout_with(&layout, LayoutLimits::new(128, 4096, 1), |_| {
            calls += 1;
            None
        })
        .map(|_| ())
        .unwrap_err();
    assert_eq!(calls, 0);
    assert_eq!(err.error(), LayoutError::PanelLimit);
    assert!(err.panels().is_empty());
}

#[test]
fn from_layout_mismatch_hands_back_every_made_panel_and_drops_none() {
    let log = Log::default();
    let (d, ..) = dock(&log);
    let layout = d.layout();
    drop(d);
    log.borrow_mut().clear();
    let err = DockState::from_layout(&layout, lying_factory(&log, 3, "x"))
        .err()
        .expect("ожидалась ошибка");
    assert!(matches!(err.error(), LayoutError::FactoryIdMismatch { .. }));
    assert!(log.borrow().is_empty(), "ни одна панель не уничтожена");
    assert_eq!(err.into_panels().len(), 3);
    assert_eq!(log.borrow().len(), 3, "уничтожены лишь по нашему drop");
}
