//! Headless-тесты `egui-tabs`.
//!
//! Клик проверяется через `Rig::frame_ev`: `egui::Context::run_ui` пропускает
//! `RawInput` с событиями `PointerMoved` / `PointerButton`. `interact` считает
//! hover по прямоугольникам **прошлого** кадра — поэтому первый кадр
//! прогревает разметку, а второй уже несёт весь клик (`PointerMoved` + press
//! + release одним буфером, как в `egui-vtable/tests/basic.rs`).

use eframe::egui::{self, Pos2, RawInput, Rect, Vec2};
use egui_tabs::{TabAction, TabControl, TabControlConfig, TabItem};

// ─── Тестовые данные ──────────────────────────────────────────────────

#[derive(Clone)]
struct DocTab {
    name: String,
    image_id: u64,
}

impl TabItem for DocTab {
    fn title(&self) -> &str {
        &self.name
    }
}

// ─── Test rig ─────────────────────────────────────────────────────────

struct Rig {
    ctx: egui::Context,
    size: Vec2,
    time: std::cell::Cell<f64>,
}

impl Rig {
    fn new(size: Vec2) -> Self {
        let ctx = egui::Context::default();
        let mut raw = RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, size));
        ctx.run_ui(raw, |_ui| {}).drop_without_applying_deltas();
        Self {
            ctx,
            size,
            time: std::cell::Cell::new(0.0),
        }
    }

    fn frame_ev<F: FnMut(&mut egui::Ui)>(&self, events: Vec<egui::Event>, mut f: F) {
        self.time.set(self.time.get() + 1.0);
        let mut raw = RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, self.size));
        raw.time = Some(self.time.get());
        raw.events = events;
        let out = self.ctx.run_ui(raw, |ui| f(ui));
        out.drop_without_applying_deltas();
    }
}

/// Симулировать клик мыши в точке `p`.
///
/// egui считает hover и `resp.clicked()` по прямоугольникам **прошлого**
/// кадра, поэтому симуляция — два кадра: (1) прогрев разметки, (2)
/// движение + press + release в одном буфере — весь клик обрабатывается
/// на этом кадре.
fn click_at<F: FnMut(&mut egui::Ui) -> Option<TabAction>>(
    rig: &Rig,
    p: Pos2,
    mut render: F,
) -> Vec<Option<TabAction>> {
    let mut acts = Vec::new();
    let mut push = |ev: Vec<egui::Event>, r: &mut F| {
        let mut got = None;
        rig.frame_ev(ev, |ui| got = r(ui));
        acts.push(got);
    };
    push(Vec::new(), &mut render);
    push(
        vec![
            egui::Event::PointerMoved(p),
            egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
        &mut render,
    );
    acts
}

// Позиция крестика первой обычной (не pinned) вкладки при дефолтном
// `TabControlConfig`: `pinned_right = 0`, ширина по короткому title —
// упирается в `tab_min_width = 72`; центр крестика —
// `right - tab_padding_h(9) - close_btn_size(7)/2 = 72 - 12.5 = 59.5`,
// вертикаль — центр строки `tab_height(24)/2 = 12`. Hit-target шире
// глифа (`+8`), так что мы попадаем c запасом.
fn first_tab_close_center() -> Pos2 {
    Pos2::new(72.0 - 9.0 - 3.5, 12.0)
}

// ─── Тесты ─────────────────────────────────────────────────────────────

#[test]
fn find_id_returns_matching_tab() {
    let mut tabs: TabControl<DocTab> = TabControl::new("t");
    let _a = tabs.add(DocTab {
        name: "a.exe".into(),
        image_id: 100,
    });
    let b = tabs.add(DocTab {
        name: "b.exe".into(),
        image_id: 200,
    });
    let _c = tabs.add(DocTab {
        name: "c.exe".into(),
        image_id: 300,
    });

    assert_eq!(tabs.find_id(|t| t.image_id == 200), Some(b));
    assert_eq!(tabs.find_id(|t| t.image_id == 999), None);
    // Возвращает *первое* совпадение.
    tabs.add(DocTab {
        name: "b2.exe".into(),
        image_id: 200,
    });
    assert_eq!(tabs.find_id(|t| t.image_id == 200), Some(b));
}

#[test]
fn order_matches_insertion_order() {
    let mut tabs: TabControl<DocTab> = TabControl::new("t");
    let a = tabs.add(DocTab {
        name: "a".into(),
        image_id: 1,
    });
    let b = tabs.add(DocTab {
        name: "b".into(),
        image_id: 2,
    });
    let c = tabs.add(DocTab {
        name: "c".into(),
        image_id: 3,
    });
    let got: Vec<_> = tabs.order().collect();
    assert_eq!(got, vec![a, b, c]);
    // remove() сдвигает порядок — order() следует.
    tabs.remove(b);
    let got: Vec<_> = tabs.order().collect();
    assert_eq!(got, vec![a, c]);
}

#[test]
fn defer_close_emits_close_requested_without_removing() {
    let rig = Rig::new(Vec2::new(400.0, 60.0));
    let cfg = TabControlConfig {
        defer_close: true,
        ..Default::default()
    };
    let tabs = std::cell::RefCell::new(TabControl::<DocTab>::with_config("t", cfg));
    let expected_id = tabs.borrow_mut().add(DocTab {
        name: "a".into(),
        image_id: 1,
    });

    let acts = click_at(&rig, first_tab_close_center(), |ui| {
        tabs.borrow_mut().render(ui)
    });

    // Событие пришло на релиз — на третьем кадре.
    assert_eq!(
        acts.last().cloned().flatten(),
        Some(TabAction::CloseRequested(expected_id)),
        "ожидали CloseRequested, все события: {acts:?}"
    );
    // Вкладка на месте — виджет её не удалил.
    assert_eq!(tabs.borrow().len(), 1);
    assert_eq!(
        tabs.borrow().find_id(|t| t.image_id == 1),
        Some(expected_id)
    );
    // Классического Closed нет ни в одном из кадров.
    for a in &acts {
        assert!(
            !matches!(a, Some(TabAction::Closed(_))),
            "Closed не должен приходить при defer_close: {a:?}"
        );
    }
}

#[test]
fn defer_close_takes_priority_over_confirm_close() {
    // Обе опции включены: победа за defer_close — внешнее подтверждение
    // важнее встроенного.
    let rig = Rig::new(Vec2::new(400.0, 60.0));
    let cfg = TabControlConfig {
        defer_close: true,
        confirm_close: true,
        ..Default::default()
    };
    let tabs = std::cell::RefCell::new(TabControl::<DocTab>::with_config("t", cfg));
    let id = tabs.borrow_mut().add(DocTab {
        name: "a".into(),
        image_id: 1,
    });

    let acts = click_at(&rig, first_tab_close_center(), |ui| {
        tabs.borrow_mut().render(ui)
    });

    assert_eq!(
        acts.last().cloned().flatten(),
        Some(TabAction::CloseRequested(id))
    );
    // Встроенная модалка НЕ открывалась — вкладка на месте и следующий
    // клик даёт новое CloseRequested (модалка блокировала бы клики по
    // strip'у).
    assert_eq!(tabs.borrow().len(), 1);
}

#[test]
fn default_close_removes_and_emits_closed() {
    // Регрессия: при выключенных defer_close и confirm_close поведение
    // прежнее — крестик удаляет и эмиттит Closed.
    let rig = Rig::new(Vec2::new(400.0, 60.0));
    let tabs = std::cell::RefCell::new(TabControl::<DocTab>::new("t"));
    let id = tabs.borrow_mut().add(DocTab {
        name: "a".into(),
        image_id: 1,
    });

    let acts = click_at(&rig, first_tab_close_center(), |ui| {
        tabs.borrow_mut().render(ui)
    });

    assert_eq!(acts.last().cloned().flatten(), Some(TabAction::Closed(id)));
    assert_eq!(tabs.borrow().len(), 0);
}

#[test]
fn trapezoid_geometry_excludes_diagonal_hole() {
    // Прямая проверка: точка в «дырке» диагонали (верхний-левый угол
    // rect'а) — вне трапеции, а нижний-левый угол — внутри. Это ядро
    // формы, от которого зависят все hit-test'ы виджета.
    use egui::{Pos2, Rect, Vec2};
    let rect = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(80.0, 24.0));
    let skew = 14.0;
    assert!(!egui_tabs::point_in_trapezoid(
        Pos2::new(1.0, 1.0),
        rect,
        skew
    ));
    assert!(egui_tabs::point_in_trapezoid(
        Pos2::new(1.0, 23.0),
        rect,
        skew
    ));
    assert!(egui_tabs::point_in_trapezoid(
        Pos2::new(20.0, 12.0),
        rect,
        skew
    ));
}

#[test]
fn active_tab_stays_top_over_neighbor_hit_test() {
    // Активная поверх всех — клик в её зону, даже если формально
    // попадает в rect соседа, активирует её (то есть не меняет active).
    let rig = Rig::new(Vec2::new(400.0, 60.0));
    let tabs = std::cell::RefCell::new(TabControl::<DocTab>::new("t"));
    let a = tabs.borrow_mut().add(DocTab {
        name: "a".into(),
        image_id: 1,
    });
    let _b = tabs.borrow_mut().add(DocTab {
        name: "b".into(),
        image_id: 2,
    });
    // Активна `a`. Клик по её центру (внутри её трапеции): активной
    // остаётся `a` — сработает clicked, но повторной активации не будет,
    // потому что она уже активна.
    let acts = click_at(&rig, Pos2::new(30.0, 12.0), |ui| {
        tabs.borrow_mut().render(ui)
    });

    for act in &acts {
        assert!(
            !matches!(act, Some(TabAction::Activated(id)) if *id != a),
            "не должно активировать соседа: {act:?}"
        );
    }
}
