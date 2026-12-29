//! Headless-тесты `egui-window` по замечаниям VectRE (A9):
//! clip тела, auto_height, кламп под viewport без сохранения, свёрнутость
//! снаружи, фиксированные оси ресайза, разворот при повторном открытии.

use eframe::egui::{
    self, Color32, Id, Modifiers, PointerButton, Pos2, Rect, Vec2, epaint::ClippedShape,
};
use egui_test_rig::{FrameOutput, TextHit, ev};
use egui_window::WindowPanel;

/// Свернуть / развернуть окно снаружи: свёрнутость живёт только в `WindowState`.
fn set_collapsed(ctx: &egui::Context, salt: &str, on: bool) {
    let mut s = WindowPanel::state(ctx, salt).unwrap_or_default();
    s.collapsed = on;
    WindowPanel::set_state(ctx, salt, s);
}

/// Стенд `egui_test_rig` с прогревочным кадром и часами по секунде на
/// кадр, чтобы fade-in новой Area (~0.1 с) успевал завершиться и цвета
/// фигур были без примеси α. Для double-click и короткого клика шаг
/// уменьшают через `set_dt` (< 0.3 с). Окна рисуются через `Context`.
struct Rig(egui_test_rig::Rig);

impl std::ops::Deref for Rig {
    type Target = egui_test_rig::Rig;
    fn deref(&self) -> &egui_test_rig::Rig {
        &self.0
    }
}

impl Rig {
    fn new(size: Vec2) -> Self {
        Self(egui_test_rig::Rig::new(size).dt(1.0).warmed_up())
    }

    /// Стенд с тем же контекстом и часами, но другим размером экрана.
    fn resized(&self, size: Vec2) -> Self {
        Self(self.0.resized(size))
    }

    fn frame<F: FnMut(&egui::Context)>(&self, f: F) -> Vec<ClippedShape> {
        self.frame_ev(Vec::new(), f)
    }

    /// Кадр с событиями ввода. Взаимодействие egui считает по прямоугольникам
    /// **прошлого** кадра, поэтому нажатие и движение — всегда разные кадры.
    fn frame_ev<F: FnMut(&egui::Context)>(
        &self,
        events: Vec<egui::Event>,
        f: F,
    ) -> Vec<ClippedShape> {
        self.frame_full(events, f).shapes
    }

    /// Кадр с полным выводом (события вывода, задержка перерисовки).
    fn frame_full<F: FnMut(&egui::Context)>(
        &self,
        events: Vec<egui::Event>,
        mut f: F,
    ) -> FrameOutput {
        self.0.frame(events, |ui| f(ui.ctx()))
    }
}

fn press(pos: Pos2) -> Vec<egui::Event> {
    ev::press(pos, Modifiers::NONE)
}

/// Отпускание без `PointerMoved` — указатель уже на месте.
fn release(pos: Pos2) -> Vec<egui::Event> {
    vec![ev::pointer_button(
        pos,
        PointerButton::Primary,
        false,
        Modifiers::NONE,
    )]
}

fn move_to(pos: Pos2) -> Vec<egui::Event> {
    vec![egui::Event::PointerMoved(pos)]
}

/// Только нажатие клавиши (без отпускания).
fn key(k: egui::Key) -> Vec<egui::Event> {
    vec![ev::key_event(k, true, Modifiers::NONE)]
}

/// Вывод кадра из готовых фигур — для запросов `egui_test_rig`.
fn output(shapes: &[ClippedShape]) -> FrameOutput {
    FrameOutput {
        shapes: shapes.to_vec(),
        ..Default::default()
    }
}

/// Все текстовые фигуры кадра.
fn texts(shapes: &[ClippedShape]) -> Vec<TextHit> {
    output(shapes).text_hits()
}

const MARK: Color32 = Color32::from_rgb(7, 77, 177);

/// Прямоугольник цвета `MARK` (то, что нарисовало содержимое) и его clip.
fn marked(shapes: &[ClippedShape]) -> Option<(Rect, Rect)> {
    output(shapes)
        .flat_clipped()
        .into_iter()
        .find_map(|(clip, s)| match s {
            egui::Shape::Rect(r) if r.fill == MARK => Some((r.rect, clip)),
            _ => None,
        })
}

#[test]
fn body_content_is_clipped_to_window() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut rect = Rect::ZERO;
    for _ in 0..3 {
        let shapes = rig.frame(|ctx| {
            let r = WindowPanel::new("clip")
                .title("t")
                .default_pos([100.0, 100.0])
                .default_size([200.0, 150.0])
                .show(ctx, |ui| {
                    // Шире и выше тела — должно обрезаться.
                    let (rr, _) =
                        ui.allocate_exact_size(Vec2::new(900.0, 700.0), egui::Sense::hover());
                    ui.painter().rect_filled(rr, 0.0, MARK);
                });
            rect = r.rect;
        });
        if let Some((_, clip)) = marked(&shapes) {
            assert!(
                clip.right() <= rect.right() + 0.5 && clip.bottom() <= rect.bottom() + 0.5,
                "clip {clip:?} выходит за окно {rect:?}"
            );
        }
    }
    let shapes = rig.frame(|ctx| {
        WindowPanel::new("clip")
            .title("t")
            .default_pos([100.0, 100.0])
            .default_size([200.0, 150.0])
            .show(ctx, |ui| {
                let (rr, _) = ui.allocate_exact_size(Vec2::new(900.0, 700.0), egui::Sense::hover());
                ui.painter().rect_filled(rr, 0.0, MARK);
            });
    });
    let kinds: Vec<String> = shapes
        .iter()
        .map(|cs| format!("{:?}@{:?}", std::mem::discriminant(&cs.shape), cs.clip_rect))
        .collect();
    assert!(
        marked(&shapes).is_some(),
        "содержимое нарисовано: {kinds:?}"
    );
}

#[test]
fn auto_height_follows_content() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut rect = Rect::ZERO;
    for _ in 0..4 {
        rig.frame(|ctx| {
            let r = WindowPanel::new("ah")
                .title("t")
                .default_size([300.0, 360.0])
                .auto_height(true)
                .show(ctx, |ui| {
                    ui.label("one");
                    ui.label("two");
                });
            rect = r.rect;
        });
    }
    assert!(
        rect.height() < 120.0 && rect.height() > 40.0,
        "высота по содержимому, а не 360: {}",
        rect.height()
    );
    // Больше контента — выше.
    let before = rect.height();
    for _ in 0..3 {
        rig.frame(|ctx| {
            let r = WindowPanel::new("ah")
                .title("t")
                .auto_height(true)
                .show(ctx, |ui| {
                    for i in 0..8 {
                        ui.label(format!("line {i}"));
                    }
                });
            rect = r.rect;
        });
    }
    assert!(
        rect.height() > before + 40.0,
        "{} > {before}",
        rect.height()
    );
}

#[test]
fn viewport_clamp_is_not_persisted() {
    let small = Rig::new(Vec2::new(300.0, 200.0));
    let mut rect = Rect::ZERO;
    for _ in 0..3 {
        small.frame(|ctx| {
            rect = WindowPanel::new("vp")
                .default_pos([0.0, 0.0])
                .default_size([500.0, 400.0])
                .show(ctx, |_ui| {})
                .rect;
        });
    }
    assert!(
        rect.width() <= 300.0,
        "на маленьком экране окно урезано: {rect:?}"
    );
    // Тот же контекст, экран вырос — запрошенный размер вернулся.
    let big = small.resized(Vec2::new(1000.0, 800.0));
    for _ in 0..3 {
        big.frame(|ctx| {
            rect = WindowPanel::new("vp")
                .default_size([500.0, 400.0])
                .show(ctx, |_ui| {})
                .rect;
        });
    }
    assert_eq!(
        rect.size(),
        Vec2::new(500.0, 400.0),
        "кламп не сохранился: {rect:?}"
    );
}

#[test]
fn collapsed_controlled_through_state() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut out_collapsed = false;
    let mut rect = Rect::ZERO;
    let show = |ctx: &egui::Context| {
        let r = WindowPanel::new("col")
            .title("t")
            .default_size([200.0, 150.0])
            .show(ctx, |ui| {
                ui.label("body");
            });
        (r.collapsed, r.rect)
    };
    rig.frame(|ctx| {
        (out_collapsed, rect) = show(ctx);
    });
    assert!(!out_collapsed);
    set_collapsed(rig.ctx(), "col", true);
    rig.frame(|ctx| {
        (out_collapsed, rect) = show(ctx);
    });
    assert!(out_collapsed, "свёрнуто через set_state");
    assert!(rect.height() < 40.0, "видна одна полоса: {rect:?}");
    set_collapsed(rig.ctx(), "col", false);
    rig.frame(|ctx| {
        (out_collapsed, rect) = show(ctx);
    });
    assert!(!out_collapsed);
    assert!(rect.height() > 100.0);
    assert_eq!(
        WindowPanel::state(rig.ctx(), "col").map(|s| s.collapsed),
        Some(false)
    );
}

#[test]
fn fixed_axis_has_no_handle() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    for _ in 0..3 {
        rig.frame(|ctx| {
            WindowPanel::new("fx")
                .default_size([300.0, 200.0])
                .min_size([300.0, 100.0])
                .max_size([300.0, 500.0])
                .show(ctx, |_| {});
        });
    }
    let id = Id::unique(("egui-window", "fx")).with(("viewport", egui::ViewportId::ROOT));
    for h in ["l", "r"] {
        assert!(
            rig.ctx().read_response(id.with(("resize", h))).is_none(),
            "грань {h} не регистрируется при min.x == max.x"
        );
    }
    for h in ["nw", "ne", "sw", "se"] {
        assert!(
            rig.ctx().read_response(id.with(("resize", h))).is_none(),
            "угол {h} не регистрируется, если одна ось фиксирована"
        );
    }
    for h in ["t", "b"] {
        assert!(
            rig.ctx().read_response(id.with(("resize", h))).is_some(),
            "грань {h} — свободна"
        );
    }
}

#[test]
fn all_edges_and_corners_are_registered_when_free() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    for _ in 0..3 {
        rig.frame(|ctx| {
            WindowPanel::new("free")
                .default_pos([100.0, 100.0])
                .default_size([300.0, 200.0])
                .show(ctx, |_| {});
        });
    }
    let id = Id::unique(("egui-window", "free")).with(("viewport", egui::ViewportId::ROOT));
    for h in ["l", "r", "t", "b", "nw", "ne", "sw", "se"] {
        assert!(
            rig.ctx().read_response(id.with(("resize", h))).is_some(),
            "хэндл {h} должен быть зарегистрирован"
        );
    }
}

#[test]
fn left_edge_resize_anchors_right_and_stops_at_min_width() {
    // Тянем левую грань вправо сильнее, чем позволяет min_size: ширина
    // упирается в минимум, а правая грань остаётся на месте — окно не
    // продолжает ехать вбок.
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let run = |events: Vec<egui::Event>| -> Rect {
        let mut rect = Rect::ZERO;
        rig.frame_ev(events, |ctx| {
            rect = WindowPanel::new("anchor")
                .default_pos([100.0, 100.0])
                .default_size([300.0, 200.0])
                .min_size([200.0, 100.0])
                .show(ctx, |_| {})
                .rect;
        });
        rect
    };
    run(vec![]);
    let rect = run(vec![]);
    let right_before = rect.right();
    assert!((right_before - 400.0).abs() < 1.0, "{rect:?}");

    // На левой грани, ниже title bar.
    let grab = Pos2::new(100.0, 160.0);
    run(vec![
        egui::Event::PointerMoved(grab),
        egui::Event::PointerButton {
            pos: grab,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    // Сдвиг на 200 px вправо: 300 → 100, но минимум 200.
    run(vec![egui::Event::PointerMoved(Pos2::new(300.0, 160.0))]);
    let rect = run(vec![]);

    assert!(
        (rect.width() - 200.0).abs() < 1.0,
        "ширина упирается в min_size: {rect:?}"
    );
    assert!(
        (rect.right() - right_before).abs() < 1.0,
        "правая грань — якорь: было {right_before}, стало {}",
        rect.right()
    );
}

#[test]
fn centered_default_position() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut rect = Rect::ZERO;
    for _ in 0..2 {
        rig.frame(|ctx| {
            rect = WindowPanel::new("cen")
                .default_size([300.0, 200.0])
                .default_pos_centered()
                .show(ctx, |_| {})
                .rect;
        });
    }
    assert!(
        (rect.center().x - 400.0).abs() < 1.0 && (rect.center().y - 300.0).abs() < 1.0,
        "окно по центру viewport-а: {rect:?}"
    );
}

#[test]
fn reopen_expands_collapsed_window() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut open = true;
    let run = |open: &mut bool| -> bool {
        let mut c = false;
        rig.frame(|ctx| {
            c = WindowPanel::new("re")
                .default_size([200.0, 150.0])
                .open(open)
                .show(ctx, |_| {})
                .collapsed;
        });
        c
    };
    run(&mut open);
    set_collapsed(rig.ctx(), "re", true);
    assert!(run(&mut open));
    open = false;
    run(&mut open);
    open = true;
    let out_c = run(&mut open);
    assert!(
        !out_c,
        "после закрытия свёрнутым окно открывается развёрнутым"
    );
    assert_eq!(
        WindowPanel::state(rig.ctx(), "re").map(|s| s.collapsed),
        Some(false)
    );
}

// ─── Аудит: кламп, состояние, auto_height, новые возможности ──────────

fn win_id(salt: &str) -> Id {
    Id::unique(("egui-window", salt)).with(("viewport", egui::ViewportId::ROOT))
}

#[test]
fn drag_past_edge_and_back_follows_cursor_without_dead_zone() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let run = |events: Vec<egui::Event>| -> Rect {
        let mut rect = Rect::ZERO;
        rig.frame_ev(events, |ctx| {
            rect = WindowPanel::new("dz")
                .default_pos([100.0, 100.0])
                .default_size([200.0, 150.0])
                .show(ctx, |_| {})
                .rect;
        });
        rect
    };
    run(vec![]);
    run(vec![]);
    // За title bar, в 50 px от левого края окна.
    run(press(Pos2::new(150.0, 110.0)));
    run(move_to(Pos2::new(160.0, 110.0)));
    run(move_to(Pos2::new(3000.0, 110.0)));
    let at_edge = run(vec![]);
    // Далеко за правым краем: на экране остаётся полоса заголовка.
    assert!(
        at_edge.left() < 800.0 - 60.0 && at_edge.left() > 600.0,
        "окно у края, частично за ним: {at_edge:?}"
    );
    let stored = WindowPanel::state(rig.ctx(), "dz").and_then(|s| s.pos);
    assert_eq!(
        stored,
        Some(at_edge.min),
        "сохранённая позиция == нарисованной"
    );
    // Назад: окно сразу под курсором (курсор в 50 px от левого края).
    run(move_to(Pos2::new(400.0, 110.0)));
    let back = run(vec![]);
    assert!(
        (back.left() - 350.0).abs() < 1.0,
        "без мёртвой зоны: окно следует за курсором: {back:?}"
    );
    run(release(Pos2::new(400.0, 110.0)));
    let after = run(vec![]);
    assert_eq!(after.min, back.min, "после отпускания окно не прыгает");
}

#[test]
fn drag_cursor_is_grabbing_while_dragging() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let show = |ctx: &egui::Context| {
        WindowPanel::new("cur")
            .default_pos([100.0, 100.0])
            .default_size([200.0, 150.0])
            .show(ctx, |_| {});
    };
    rig.frame(show);
    rig.frame(show);
    let hover = rig.frame_full(move_to(Pos2::new(150.0, 110.0)), show);
    assert_eq!(hover.platform_output.cursor_icon, egui::CursorIcon::Grab);
    rig.frame_ev(press(Pos2::new(150.0, 110.0)), show);
    let dragging = rig.frame_full(move_to(Pos2::new(180.0, 120.0)), show);
    assert_eq!(
        dragging.platform_output.cursor_icon,
        egui::CursorIcon::Grabbing
    );
}

#[test]
fn drag_does_not_persist_screen_clamped_size() {
    let small = Rig::new(Vec2::new(300.0, 200.0));
    let show = |ctx: &egui::Context| {
        WindowPanel::new("dsz")
            .default_pos([0.0, 0.0])
            .default_size([500.0, 400.0])
            .show(ctx, |_| {});
    };
    small.frame(show);
    small.frame(show);
    small.frame_ev(press(Pos2::new(40.0, 12.0)), show);
    small.frame_ev(move_to(Pos2::new(60.0, 30.0)), show);
    small.frame_ev(release(Pos2::new(60.0, 30.0)), show);
    let st = WindowPanel::state(small.ctx(), "dsz").expect("состояние есть");
    assert_eq!(
        st.size,
        Some(Vec2::new(500.0, 400.0)),
        "перетаскивание сохраняет только позицию"
    );
}

#[test]
fn title_is_truncated_with_ellipsis_before_buttons() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut open = true;
    let mut rect = Rect::ZERO;
    let mut shapes = Vec::new();
    for _ in 0..3 {
        shapes = rig.frame(|ctx| {
            rect = WindowPanel::new("trunc")
                .title("Очень длинный заголовок окна, который никак не влезает в title bar")
                .open(&mut open)
                .default_pos([100.0, 100.0])
                .default_size([200.0, 150.0])
                .min_size([100.0, 60.0])
                .show(ctx, |_| {})
                .rect;
        });
    }
    let title = texts(&shapes)
        .into_iter()
        .find(|t| t.galley.elided)
        .expect("заголовок обрезан с многоточием");
    // Кнопки: [collapse 18][gap 6][close 18][pad 10] + зазор 6 до текста.
    let limit = rect.right() - 10.0 - 18.0 - 6.0 - 18.0 - 6.0;
    let right = title.pos.x + title.galley.rect.right();
    assert!(
        right <= limit + 0.5,
        "текст {right} заходит на кнопки {limit}"
    );
    assert_eq!(title.galley.rows.len(), 1, "одна строка");
}

#[test]
fn closed_at_startup_stores_no_geometry_and_centers_on_current_screen() {
    let small = Rig::new(Vec2::new(400.0, 300.0));
    let mut open = false;
    for _ in 0..2 {
        small.frame(|ctx| {
            WindowPanel::new("late")
                .open(&mut open)
                .default_size([200.0, 100.0])
                .default_pos_centered()
                .show(ctx, |_| {});
        });
    }
    let st = WindowPanel::state(small.ctx(), "late").expect("was_closed записан");
    assert!(st.was_closed);
    assert_eq!(st.pos, None, "позиция закрытого окна не застолблена");
    assert_eq!(st.size, None);

    let big = small.resized(Vec2::new(1000.0, 800.0));
    open = true;
    let mut rect = Rect::ZERO;
    for _ in 0..2 {
        big.frame(|ctx| {
            rect = WindowPanel::new("late")
                .open(&mut open)
                .default_size([200.0, 100.0])
                .default_pos_centered()
                .show(ctx, |_| {})
                .rect;
        });
    }
    assert!(
        (rect.center().x - 500.0).abs() < 1.0 && (rect.center().y - 400.0).abs() < 1.0,
        "по центру текущего экрана: {rect:?}"
    );
}

#[test]
fn auto_height_on_tiny_screen_is_positive_and_does_not_repaint_forever() {
    let rig = Rig::new(Vec2::new(10.0, 10.0));
    let show = |ctx: &egui::Context, rect: &mut Rect| {
        *rect = WindowPanel::new("tiny")
            .auto_height(true)
            .show(ctx, |ui| {
                for i in 0..20 {
                    ui.label(format!("line {i}"));
                }
            })
            .rect;
    };
    let mut rect = Rect::ZERO;
    for _ in 0..5 {
        rig.frame(|ctx| show(ctx, &mut rect));
    }
    let out = rig.frame_full(Vec::new(), |ctx| show(ctx, &mut rect));
    assert!(
        rect.height().is_finite() && rect.height() >= 26.0,
        "высота не меньше title bar: {rect:?}"
    );
    let delay = out.repaint_delay();
    assert!(
        delay > std::time::Duration::ZERO,
        "нет перерисовки каждый кадр"
    );
    let st = WindowPanel::state(rig.ctx(), "tiny").unwrap();
    assert!(st.size.unwrap().y > 26.0, "сохранена запрошенная высота");
}

#[test]
fn auto_height_does_not_persist_screen_clamped_width() {
    let small = Rig::new(Vec2::new(300.0, 500.0));
    // Высота содержимого растёт каждый кадр.
    for lines in 2..8 {
        small.frame(|ctx| {
            WindowPanel::new("ahw")
                .default_size([500.0, 100.0])
                .auto_height(true)
                .show(ctx, |ui| {
                    for i in 0..lines {
                        ui.label(format!("line {i}"));
                    }
                });
        });
    }
    let st = WindowPanel::state(small.ctx(), "ahw").unwrap();
    assert_eq!(
        st.size.unwrap().x,
        500.0,
        "ширина — запрошенная, не урезанная"
    );
}

#[test]
fn auto_height_body_available_height_is_finite() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut avail = f32::NAN;
    for _ in 0..3 {
        rig.frame(|ctx| {
            WindowPanel::new("avail")
                .default_pos([100.0, 100.0])
                .auto_height(true)
                .show(ctx, |ui| avail = ui.available_height());
        });
    }
    assert!(
        avail.is_finite() && avail > 0.0 && avail <= 600.0,
        "available_height ограничена экраном: {avail}"
    );
}

#[test]
fn close_button_exists_only_with_open_binding() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut open = true;
    for _ in 0..2 {
        rig.frame(|ctx| {
            WindowPanel::new("nobind").show(ctx, |_| {});
            WindowPanel::new("bind").open(&mut open).show(ctx, |_| {});
        });
    }
    assert!(
        rig.ctx()
            .read_response(win_id("nobind").with("close"))
            .is_none(),
        "× без .open() ничего не делает — его нет"
    );
    assert!(
        rig.ctx()
            .read_response(win_id("bind").with("close"))
            .is_some()
    );
}

#[test]
fn close_button_click_reports_accesskit_label() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut open = true;
    let mut rect = Rect::ZERO;
    for _ in 0..2 {
        rig.frame(|ctx| {
            rect = WindowPanel::new("ak")
                .open(&mut open)
                .default_pos([100.0, 100.0])
                .default_size([200.0, 150.0])
                .show(ctx, |_| {})
                .rect;
        });
    }
    let close = Pos2::new(rect.right() - 10.0 - 9.0, rect.top() + 13.0);
    // Клик — короче max_click_duration: шаг часов 0.05 с.
    rig.set_dt(0.05);
    rig.frame_ev(press(close), |ctx| {
        WindowPanel::new("ak").open(&mut open).show(ctx, |_| {});
    });
    let out = rig.frame_full(release(close), |ctx| {
        WindowPanel::new("ak").open(&mut open).show(ctx, |_| {});
    });
    assert!(!open, "× закрыл окно");
    let labels: Vec<_> = out
        .platform_output
        .events
        .iter()
        .filter_map(|e| e.widget_info().label.clone())
        .collect();
    assert!(labels.iter().any(|l| l == "Закрыть"), "{labels:?}");
}

#[test]
fn escape_closes_only_top_window_when_enabled() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let (mut a, mut b, mut c) = (true, true, true);
    let mut run = |events: Vec<egui::Event>| {
        rig.frame_ev(events, |ctx| {
            WindowPanel::new("esc-off")
                .open(&mut c)
                .default_pos([500.0, 300.0])
                .show(ctx, |_| {});
            WindowPanel::new("esc-a")
                .open(&mut a)
                .close_on_escape(true)
                .default_pos([50.0, 50.0])
                .show(ctx, |_| {});
            WindowPanel::new("esc-b")
                .open(&mut b)
                .close_on_escape(true)
                .default_pos([100.0, 100.0])
                .show(ctx, |_| {});
        });
        (a, b, c)
    };
    run(vec![]);
    run(vec![]);
    assert_eq!(
        run(key(egui::Key::Escape)),
        (true, false, true),
        "закрыто верхнее"
    );
    run(vec![]);
    assert_eq!(
        run(key(egui::Key::Escape)),
        (false, false, true),
        "затем следующее"
    );
    run(vec![]);
    assert_eq!(
        run(key(egui::Key::Escape)),
        (false, false, true),
        "без close_on_escape Esc не закрывает"
    );
}

#[test]
fn snap_aligns_to_neighbour_edge_only_when_enabled() {
    for (snap, want) in [(8.0, 300.0), (0.0, 305.0)] {
        let rig = Rig::new(Vec2::new(1000.0, 800.0));
        let run = |events: Vec<egui::Event>| -> Rect {
            let mut rect = Rect::ZERO;
            rig.frame_ev(events, |ctx| {
                WindowPanel::new("snap-a")
                    .default_pos([100.0, 100.0])
                    .default_size([200.0, 150.0])
                    .show(ctx, |_| {});
                rect = WindowPanel::new("snap-b")
                    .default_pos([400.0, 100.0])
                    .default_size([200.0, 150.0])
                    .snap(snap)
                    .show(ctx, |_| {})
                    .rect;
            });
            rect
        };
        run(vec![]);
        run(vec![]);
        run(press(Pos2::new(450.0, 110.0)));
        run(move_to(Pos2::new(430.0, 110.0)));
        // Сырая позиция 305 — в 5 px от правой грани соседа (300).
        run(move_to(Pos2::new(355.0, 110.0)));
        let r = run(vec![]);
        assert!(
            (r.left() - want).abs() < 0.5,
            "snap={snap}: left {} ≠ {want}",
            r.left()
        );
        run(release(Pos2::new(355.0, 110.0)));
    }
}

#[test]
fn double_click_title_toggles_collapse_and_grip_resets_size() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let run = |events: Vec<egui::Event>| -> (Rect, bool) {
        let mut r = (Rect::ZERO, false);
        rig.frame_ev(events, |ctx| {
            let w = WindowPanel::new("dbl")
                .default_pos([100.0, 100.0])
                .default_size([200.0, 150.0])
                .show(ctx, |_| {});
            r = (w.rect, w.collapsed);
        });
        r
    };
    let double_click = |p: Pos2| {
        rig.set_dt(0.05);
        run(press(p));
        run(release(p));
        run(press(p));
        run(release(p));
        run(vec![]);
        rig.set_dt(1.0);
    };
    run(vec![]);
    run(vec![]);
    // Растянуть за SE-угол.
    run(press(Pos2::new(298.0, 248.0)));
    run(move_to(Pos2::new(340.0, 290.0)));
    run(move_to(Pos2::new(378.0, 328.0)));
    run(release(Pos2::new(378.0, 328.0)));
    let (big, _) = run(vec![]);
    assert!(big.width() > 250.0 && big.height() > 200.0, "{big:?}");
    // Double-click по штриховке — к default_size.
    double_click(Pos2::new(big.right() - 2.0, big.bottom() - 2.0));
    let (reset, _) = run(vec![]);
    assert_eq!(reset.size(), Vec2::new(200.0, 150.0), "размер сброшен");
    // Double-click по заголовку — свернуть.
    double_click(Pos2::new(150.0, 110.0));
    let (_, collapsed) = run(vec![]);
    assert!(collapsed, "двойной клик по title bar сворачивает");
}

#[test]
fn bring_to_front_makes_window_top_and_reports_is_top() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let run = || {
        let (mut a, mut b) = (false, false);
        rig.frame(|ctx| {
            a = WindowPanel::new("z-a").show(ctx, |_| {}).is_top;
            b = WindowPanel::new("z-b").show(ctx, |_| {}).is_top;
        });
        (a, b)
    };
    run();
    assert_eq!(run(), (false, true), "показанное позже — сверху");
    WindowPanel::bring_to_front(rig.ctx(), "z-a");
    run();
    assert_eq!(run(), (true, false), "bring_to_front поднял окно");
}

#[test]
fn hovered_reflects_pointer_over_window() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let run = |events: Vec<egui::Event>| -> bool {
        let mut h = false;
        rig.frame_ev(events, |ctx| {
            h = WindowPanel::new("hov")
                .default_pos([100.0, 100.0])
                .default_size([200.0, 150.0])
                .show(ctx, |_| {})
                .hovered;
        });
        h
    };
    run(vec![]);
    run(vec![]);
    assert!(run(move_to(Pos2::new(200.0, 200.0))));
    assert!(!run(move_to(Pos2::new(600.0, 500.0))));
}

#[test]
fn set_state_restores_layout_and_state_reads_it_back() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut want = egui_window::WindowState::default();
    want.pos = Some(Pos2::new(321.0, 123.0));
    want.size = Some(Vec2::new(250.0, 180.0));
    WindowPanel::set_state(rig.ctx(), "st", want);
    assert_eq!(WindowPanel::state(rig.ctx(), "st"), Some(want));
    let mut rect = Rect::ZERO;
    for _ in 0..2 {
        rig.frame(|ctx| {
            rect = WindowPanel::new("st").show(ctx, |_| {}).rect;
        });
    }
    assert_eq!(
        rect,
        Rect::from_min_size(want.pos.unwrap(), want.size.unwrap())
    );
    // Мусор (NaN, нулевой размер) читается как «не задано».
    want.pos = Some(Pos2::new(f32::NAN, 0.0));
    want.size = Some(Vec2::ZERO);
    WindowPanel::set_state(rig.ctx(), "st2", want);
    let got = WindowPanel::state(rig.ctx(), "st2").unwrap();
    assert_eq!((got.pos, got.size), (None, None));
}

#[test]
fn theme_colors_are_applied() {
    fn has_fill(s: &egui::Shape, c: Color32) -> bool {
        match s {
            egui::Shape::Rect(r) => r.fill == c,
            egui::Shape::Vec(v) => v.iter().any(|s| has_fill(s, c)),
            _ => false,
        }
    }
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let theme = egui_window::WindowTheme {
        body_bg: Some(Color32::from_rgb(1, 2, 3)),
        ..Default::default()
    };
    let mut shapes = Vec::new();
    for _ in 0..3 {
        shapes = rig.frame(|ctx| {
            WindowPanel::new("th").theme(&theme).show(ctx, |_| {});
        });
    }
    assert!(
        shapes
            .iter()
            .any(|cs| has_fill(&cs.shape, Color32::from_rgb(1, 2, 3))),
        "фон тела из темы"
    );
}

// ─── Второй проход аудита ─────────────────────────────────────────────

fn press_btn(pos: Pos2, button: PointerButton) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        ev::pointer_button(pos, button, true, Modifiers::NONE),
    ]
}

/// Все прямоугольные фигуры кадра.
fn rects(shapes: &[ClippedShape]) -> Vec<egui::epaint::RectShape> {
    output(shapes).rects()
}

#[test]
fn escape_in_focused_text_edit_only_unfocuses_then_closes_window() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let te = Id::unique("search-field");
    let mut open = true;
    let mut text = String::new();
    let mut run = |events: Vec<egui::Event>| {
        rig.frame_ev(events, |ctx| {
            WindowPanel::new("esc-te")
                .open(&mut open)
                .close_on_escape(true)
                .show(ctx, |ui| {
                    ui.add(egui::TextEdit::singleline(&mut text).id(te));
                });
        });
        open
    };
    run(vec![]);
    rig.ctx().memory_mut(|m| m.request_focus(te));
    run(vec![]);
    run(vec![]);
    assert!(rig.ctx().memory(|m| m.has_focus(te)), "поле в фокусе");
    assert!(run(key(egui::Key::Escape)), "первый Esc только снял фокус");
    run(vec![]);
    assert!(!run(key(egui::Key::Escape)), "второй Esc закрыл окно");
}

#[test]
fn escape_under_modal_does_not_close_window() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut open = true;
    let mut run = |events: Vec<egui::Event>| {
        rig.frame_ev(events, |ctx| {
            WindowPanel::new("esc-modal")
                .open(&mut open)
                .close_on_escape(true)
                .show(ctx, |_| {});
            egui::Modal::new(Id::unique("modal")).show(ctx, |ui| {
                ui.label("modal");
            });
        });
        open
    };
    run(vec![]);
    run(vec![]);
    assert!(run(key(egui::Key::Escape)), "Esc — модалке, окно открыто");
}

#[test]
fn escape_consumed_by_content_does_not_close_window() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut open = true;
    let mut run = |events: Vec<egui::Event>| {
        rig.frame_ev(events, |ctx| {
            WindowPanel::new("esc-content")
                .open(&mut open)
                .close_on_escape(true)
                .show(ctx, |ui| {
                    // Содержимое отменяет своё (выделение, поиск) по Esc.
                    ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                });
        });
        open
    };
    run(vec![]);
    run(vec![]);
    assert!(run(key(egui::Key::Escape)), "Esc достался содержимому");
}

#[test]
fn plain_middle_area_does_not_steal_is_top_or_escape() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut open = true;
    let mut top = false;
    let mut run = |events: Vec<egui::Event>| {
        rig.frame_ev(events, |ctx| {
            top = WindowPanel::new("under-hud")
                .open(&mut open)
                .close_on_escape(true)
                .show(ctx, |_| {})
                .is_top;
            // HUD — обычная `Area` того же `Order::Middle`, показана позже.
            egui::Area::new(Id::unique("hud")).show(ctx, |ui| {
                ui.label("hud");
            });
        });
        (open, top)
    };
    run(vec![]);
    assert_eq!(run(vec![]), (true, true), "HUD не отнимает is_top");
    assert!(!run(key(egui::Key::Escape)).0, "Esc работает");
}

#[test]
fn left_edge_follows_cursor_back_after_hitting_min_width() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let run = |events: Vec<egui::Event>| -> Rect {
        let mut rect = Rect::ZERO;
        rig.frame_ev(events, |ctx| {
            rect = WindowPanel::new("edge-back")
                .default_pos([100.0, 100.0])
                .default_size([300.0, 200.0])
                .min_size([200.0, 100.0])
                .show(ctx, |_| {})
                .rect;
        });
        rect
    };
    run(vec![]);
    run(vec![]);
    run(press(Pos2::new(100.0, 160.0)));
    run(move_to(Pos2::new(120.0, 160.0)));
    run(move_to(Pos2::new(350.0, 160.0)));
    let at_min = run(vec![]);
    assert_eq!(
        (at_min.left(), at_min.right()),
        (200.0, 400.0),
        "упёрлись в min"
    );
    // Назад: грань снова под курсором, без отставания.
    run(move_to(Pos2::new(150.0, 160.0)));
    let back = run(vec![]);
    assert_eq!((back.left(), back.right()), (150.0, 400.0), "{back:?}");
    run(release(Pos2::new(150.0, 160.0)));
    let id = win_id("edge-back");
    assert!(
        rig.ctx()
            .data(|d| d.get_temp::<Rect>(id.with("resize_start")))
            .is_none(),
        "временное начало ресайза убрано"
    );
}

#[test]
fn nw_corner_resize_anchors_se_corner() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let run = |events: Vec<egui::Event>| -> Rect {
        let mut rect = Rect::ZERO;
        rig.frame_ev(events, |ctx| {
            rect = WindowPanel::new("nw")
                .default_pos([200.0, 200.0])
                .default_size([300.0, 200.0])
                .max_size([350.0, 600.0])
                .show(ctx, |_| {})
                .rect;
        });
        rect
    };
    run(vec![]);
    let before = run(vec![]);
    run(press(Pos2::new(201.0, 201.0)));
    run(move_to(Pos2::new(190.0, 190.0)));
    run(move_to(Pos2::new(101.0, 151.0)));
    let r = run(vec![]);
    assert_eq!(r.max, before.max, "SE-угол — якорь");
    assert_eq!(r.width(), 350.0, "упёрлись в max_size.x");
    assert_eq!(r.top(), 150.0, "верх под курсором");
}

#[test]
fn constrain_to_limits_clamp_and_centering() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let area = Rect::from_min_max(Pos2::new(100.0, 100.0), Pos2::new(500.0, 400.0));
    let run = |events: Vec<egui::Event>| -> Rect {
        let mut rect = Rect::ZERO;
        rig.frame_ev(events, |ctx| {
            rect = WindowPanel::new("ct")
                .default_size([200.0, 100.0])
                .default_pos_centered()
                .constrain_to(area)
                .show(ctx, |_| {})
                .rect;
        });
        rect
    };
    run(vec![]);
    let r = run(vec![]);
    assert_eq!(r.center(), area.center(), "центр области, а не экрана");
    run(press(Pos2::new(r.left() + 40.0, r.top() + 10.0)));
    run(move_to(Pos2::new(r.left() + 60.0, r.top() + 10.0)));
    run(move_to(Pos2::new(790.0, 590.0)));
    let r = run(vec![]);
    assert!(
        r.left() <= 500.0 - 4.0 - 96.0 + 0.5,
        "кламп по области: {r:?}"
    );
    assert!(r.top() <= 400.0 - 4.0 - 26.0 + 0.5, "{r:?}");
}

#[test]
fn bring_to_front_on_closed_window_does_not_steal_top() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut closed = false;
    let mut run = || {
        let mut top = false;
        rig.frame(|ctx| {
            top = WindowPanel::new("vis").show(ctx, |_| {}).is_top;
            WindowPanel::new("hidden")
                .open(&mut closed)
                .show(ctx, |_| {});
        });
        top
    };
    run();
    run();
    WindowPanel::bring_to_front(rig.ctx(), "hidden");
    for i in 0..3 {
        assert!(run(), "кадр {i}: видимое окно осталось верхним");
    }
}

#[test]
fn invalid_limits_are_normalized_in_show() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut rect = Rect::ZERO;
    for _ in 0..3 {
        rig.frame(|ctx| {
            rect = WindowPanel::new("lim")
                .default_pos([100.0, 100.0])
                .default_size([f32::NAN, -3.0])
                // Перевёрнутые и отрицательные: max < min, min.y < заголовка.
                .max_size([100.0, 5.0])
                .min_size([300.0, -5.0])
                .show(ctx, |_| {})
                .rect;
        });
    }
    assert!(rect.is_finite(), "{rect:?}");
    assert_eq!(rect.width(), 300.0, "max подтянут к min");
    assert!(rect.height() > 26.0, "тело не отрицательное: {rect:?}");
}

#[test]
fn auto_height_growth_draws_frame_and_area_at_new_height_same_frame() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let theme = egui_window::WindowTheme {
        body_bg: Some(MARK),
        ..Default::default()
    };
    let show = |ctx: &egui::Context, lines: usize| {
        WindowPanel::new("grow")
            .default_pos([100.0, 50.0])
            .theme(&theme)
            .auto_height(true)
            .show(ctx, |ui| {
                for i in 0..lines {
                    ui.label(format!("line {i}"));
                }
            })
            .rect
    };
    let mut small = Rect::ZERO;
    for _ in 0..3 {
        rig.frame(|ctx| small = show(ctx, 2));
    }
    let mut big = Rect::ZERO;
    let shapes = rig.frame(|ctx| big = show(ctx, 20));
    assert!(big.height() > small.height() + 100.0, "{small:?} → {big:?}");
    let bg = rects(&shapes)
        .into_iter()
        .find(|r| r.fill == MARK)
        .expect("фон тела");
    assert_eq!(
        bg.rect, big,
        "фон нарисован по новой высоте в этом же кадре"
    );
    let area = rig.ctx().memory(|m| m.area_rect(win_id("grow")));
    assert_eq!(area, Some(big), "hit-rect Area совпадает с рамкой");
}

#[test]
fn drag_start_temp_is_removed_after_release() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut response = None;
    let mut show = |ctx: &egui::Context| {
        response = Some(
            WindowPanel::new("tmp")
                .default_pos([100.0, 100.0])
                .show(ctx, |_| {}),
        );
    };
    rig.frame(&mut show);
    rig.frame(&mut show);
    rig.frame_ev(press(Pos2::new(150.0, 110.0)), &mut show);
    rig.frame_ev(move_to(Pos2::new(180.0, 120.0)), &mut show);
    rig.frame_ev(release(Pos2::new(180.0, 120.0)), &mut show);
    assert!(response.take().unwrap().drag_finished);
    rig.frame(|ctx| response = Some(WindowPanel::new("tmp").show(ctx, |_| {})));
    let idle = response.unwrap();
    assert!(!idle.dragged && !idle.drag_finished && !idle.drag_cancelled);
    assert_eq!(idle.requested_state.pos, Some(Pos2::new(130.0, 110.0)));
}

#[test]
fn state_collapsed_set_before_first_show_applies_on_first_show() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut s = WindowPanel::state(rig.ctx(), "later").unwrap_or_default();
    s.collapsed = true;
    s.pos = None;
    WindowPanel::set_state(rig.ctx(), "later", s);
    let mut c = false;
    rig.frame(|ctx| c = WindowPanel::new("later").show(ctx, |_| {}).collapsed);
    assert!(c, "collapsed из set_state применился при первом показе");
    assert_eq!(
        WindowPanel::state(rig.ctx(), "later")
            .filter(|s| s.pos.is_some())
            .map(|s| s.collapsed),
        Some(true)
    );
}

#[test]
fn titles_with_and_without_descenders_share_baseline() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut shapes = Vec::new();
    for _ in 0..3 {
        shapes = rig.frame(|ctx| {
            WindowPanel::new("bl-a")
                .title("Graph")
                .default_pos([50.0, 100.0])
                .default_size([200.0, 100.0])
                .show(ctx, |_| {});
            WindowPanel::new("bl-b")
                .title("Окна")
                .default_pos([300.0, 100.0])
                .default_size([200.0, 100.0])
                .show(ctx, |_| {});
        });
    }
    let y = |t: &str| {
        texts(&shapes)
            .into_iter()
            .find(|s| s.galley.text() == t)
            .map(|s| s.pos.y)
            .expect(t)
    };
    assert_eq!(y("Graph"), y("Окна"), "общая базовая линия");
}

#[test]
fn shadow_is_single_blurred_rect() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut shapes = Vec::new();
    for _ in 0..3 {
        shapes = rig.frame(|ctx| {
            WindowPanel::new("sh").show(ctx, |_| {});
        });
    }
    let blurred = rects(&shapes)
        .into_iter()
        .filter(|r| r.blur_width > 0.0)
        .count();
    assert_eq!(blurred, 1, "одна размытая тень вместо стопки слоёв");
}

#[test]
fn custom_labels_and_window_role_reach_accesskit() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.ctx().enable_accesskit();
    let labels = egui_window::WindowLabels {
        close: "Close".into(),
        ..Default::default()
    };
    let mut open = true;
    let mut update = None;
    for _ in 0..3 {
        let mut out = rig.frame_full(Vec::new(), |ctx| {
            WindowPanel::new("ak2")
                .title("Окно A")
                .labels(&labels)
                .open(&mut open)
                .show(ctx, |_| {});
        });
        update = out.platform_output.accesskit_update.take();
    }
    let update = update.expect("дерево AccessKit");
    let has = |role, label: &str| {
        update
            .nodes
            .iter()
            .any(|(_, n)| n.role() == role && n.label() == Some(label))
    };
    assert!(has(egui::accesskit::Role::Window, "Окно A"), "узел окна");
    assert!(
        has(egui::accesskit::Role::Button, "Close"),
        "своя подпись ×"
    );
}

#[test]
fn keyboard_focused_close_button_draws_focus_ring() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let theme = egui_window::WindowTheme {
        focus: Some(MARK),
        ..Default::default()
    };
    let mut open = true;
    let mut shapes = Vec::new();
    let close = win_id("fr").with("close");
    for i in 0..4 {
        if i == 1 {
            rig.ctx().memory_mut(|m| m.request_focus(close));
        }
        shapes = rig.frame(|ctx| {
            WindowPanel::new("fr")
                .theme(&theme)
                .open(&mut open)
                .show(ctx, |_| {});
        });
    }
    assert!(
        rects(&shapes).iter().any(|r| r.stroke.color == MARK),
        "рамка фокуса у ×"
    );
}

#[test]
fn title_bar_extra_gets_clicks_and_title_truncates_before_it() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.set_dt(0.05);
    use std::cell::Cell;
    let clicked = Cell::new(false);
    let extra = Cell::new(Rect::NOTHING);
    let rect = Cell::new(Rect::ZERO);
    let has_title_resp = Cell::new(false);
    let run = |events: Vec<egui::Event>| {
        rig.frame_ev(events, |ctx| {
            let r = WindowPanel::new("extra")
                .title("Очень длинный заголовок, который упирается в кнопку")
                .default_pos([100.0, 100.0])
                .default_size([260.0, 150.0])
                .title_bar_extra(|ui| {
                    let b = ui.button("⚙");
                    extra.set(b.rect);
                    clicked.set(clicked.get() | b.clicked());
                })
                .show(ctx, |_| {});
            rect.set(r.rect);
            has_title_resp.set(r.title.is_some());
        })
    };
    run(vec![]);
    run(vec![]);
    let shapes = run(vec![]);
    assert!(has_title_resp.get(), "Response заголовка в ответе");
    let title = texts(&shapes)
        .into_iter()
        .find(|t| t.galley.elided)
        .expect("заголовок обрезан");
    assert!(
        title.pos.x + title.galley.rect.right() <= extra.get().left() + 0.5,
        "текст до своей кнопки"
    );
    let c = extra.get().center();
    run(press(c));
    run(release(c));
    let before = rect.get();
    run(vec![]);
    assert!(clicked.get(), "клик дошёл до своей кнопки");
    assert_eq!(rect.get(), before, "окно не сдвинулось и не свернулось");
}

#[test]
fn scroll_wraps_body_in_scroll_area() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut first = Rect::NOTHING;
    let mut run = |events: Vec<egui::Event>| {
        rig.frame_ev(events, |ctx| {
            WindowPanel::new("scroll")
                .default_pos([100.0, 100.0])
                .default_size([220.0, 150.0])
                .scroll(true)
                .show(ctx, |ui| {
                    for i in 0..50 {
                        let r = ui.label(format!("line {i}")).rect;
                        if i == 0 {
                            first = r;
                        }
                    }
                });
        });
        first
    };
    run(vec![]);
    let top0 = run(vec![]).top();
    let mut ev = move_to(Pos2::new(200.0, 180.0));
    ev.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, -120.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    run(ev);
    for _ in 0..3 {
        run(vec![]);
    }
    let top1 = run(vec![]).top();
    assert!(
        top1 < top0 - 50.0,
        "содержимое прокрутилось: {top0} → {top1}"
    );
}

#[test]
fn maximize_fills_area_and_restore_returns_previous_rect() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    rig.set_dt(0.05);
    let mut open = true;
    let mut out = (Rect::ZERO, false);
    let mut run = |events: Vec<egui::Event>| {
        rig.frame_ev(events, |ctx| {
            let r = WindowPanel::new("max")
                .open(&mut open)
                .maximizable(true)
                .default_pos([100.0, 100.0])
                .default_size([300.0, 200.0])
                .show(ctx, |_| {});
            out = (r.rect, r.maximized);
        });
        out
    };
    run(vec![]);
    let (normal, _) = run(vec![]);
    // [collapse][max][close]: центр «во весь экран» — right - 10 - 18 - 6 - 9.
    let btn = |r: Rect| Pos2::new(r.right() - 43.0, r.top() + 13.0);
    run(press(btn(normal)));
    run(release(btn(normal)));
    let (max, is_max) = run(vec![]);
    assert!(is_max);
    assert_eq!(
        max,
        Rect::from_min_max(Pos2::new(4.0, 4.0), Pos2::new(796.0, 596.0))
    );
    let st = WindowPanel::state(rig.ctx(), "max").unwrap();
    assert_eq!(
        (st.pos, st.size),
        (Some(normal.min), Some(normal.size())),
        "прежний прямоугольник сохранён"
    );
    run(press(btn(max)));
    run(release(btn(max)));
    let (restored, is_max) = run(vec![]);
    assert!(!is_max);
    assert_eq!(restored, normal, "вернулись к прежнему");
}

#[test]
fn resize_edge_snaps_to_neighbour_when_snap_enabled() {
    let rig = Rig::new(Vec2::new(1000.0, 800.0));
    let run = |events: Vec<egui::Event>| -> Rect {
        let mut rect = Rect::ZERO;
        rig.frame_ev(events, |ctx| {
            WindowPanel::new("rs-a")
                .default_pos([100.0, 100.0])
                .default_size([200.0, 150.0])
                .show(ctx, |_| {});
            rect = WindowPanel::new("rs-b")
                .default_pos([400.0, 100.0])
                .default_size([200.0, 150.0])
                .snap(8.0)
                .show(ctx, |_| {})
                .rect;
        });
        rect
    };
    run(vec![]);
    run(vec![]);
    run(press(Pos2::new(400.0, 180.0)));
    run(move_to(Pos2::new(390.0, 180.0)));
    // Сырая левая грань 305 — в 5 px от правой грани соседа.
    run(move_to(Pos2::new(305.0, 180.0)));
    let r = run(vec![]);
    assert_eq!((r.left(), r.right()), (300.0, 600.0), "{r:?}");
}

#[test]
fn off_screen_pos_is_restored_after_viewport_shrinks_and_grows() {
    let big = Rig::new(Vec2::new(1200.0, 900.0));
    let show = |ctx: &egui::Context, rect: &mut Rect| {
        *rect = WindowPanel::new("off")
            .default_pos([900.0, 700.0])
            .default_size([250.0, 150.0])
            .show(ctx, |_| {})
            .rect;
    };
    let mut rect = Rect::ZERO;
    for _ in 0..2 {
        big.frame(|ctx| show(ctx, &mut rect));
    }
    let small = big.resized(Vec2::new(600.0, 400.0));
    for _ in 0..2 {
        small.frame(|ctx| show(ctx, &mut rect));
    }
    assert!(
        rect.left() <= 600.0 - 4.0 - 96.0 + 0.5 && rect.top() <= 400.0 - 4.0 - 26.0 + 0.5,
        "окно вернулось на экран: {rect:?}"
    );
    assert_eq!(
        WindowPanel::state(small.ctx(), "off").unwrap().pos,
        Some(Pos2::new(900.0, 700.0)),
        "запрошенная позиция не перезаписана"
    );
    let big2 = small.resized(Vec2::new(1200.0, 900.0));
    for _ in 0..2 {
        big2.frame(|ctx| show(ctx, &mut rect));
    }
    assert_eq!(rect.min, Pos2::new(900.0, 700.0));
}

#[test]
fn snap_ignores_closed_neighbour() {
    let rig = Rig::new(Vec2::new(1000.0, 800.0));
    let mut a_open = true;
    let run = |events: Vec<egui::Event>, a_open: &mut bool| -> Rect {
        let mut rect = Rect::ZERO;
        rig.frame_ev(events, |ctx| {
            WindowPanel::new("gone-a")
                .open(a_open)
                .default_pos([100.0, 100.0])
                .default_size([200.0, 150.0])
                .show(ctx, |_| {});
            rect = WindowPanel::new("gone-b")
                .default_pos([400.0, 100.0])
                .default_size([200.0, 150.0])
                .snap(8.0)
                .show(ctx, |_| {})
                .rect;
        });
        rect
    };
    run(vec![], &mut a_open);
    run(vec![], &mut a_open);
    a_open = false;
    for _ in 0..3 {
        run(vec![], &mut a_open);
    }
    run(press(Pos2::new(450.0, 110.0)), &mut a_open);
    run(move_to(Pos2::new(430.0, 110.0)), &mut a_open);
    run(move_to(Pos2::new(355.0, 110.0)), &mut a_open);
    let r = run(vec![], &mut a_open);
    assert_eq!(r.left(), 305.0, "к закрытому окну не прилипаем");
}

#[test]
fn middle_button_drag_does_not_move_window() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let run = |events: Vec<egui::Event>| -> Rect {
        let mut rect = Rect::ZERO;
        rig.frame_ev(events, |ctx| {
            rect = WindowPanel::new("mid")
                .default_pos([100.0, 100.0])
                .show(ctx, |_| {})
                .rect;
        });
        rect
    };
    run(vec![]);
    let before = run(vec![]);
    run(press_btn(
        Pos2::new(150.0, 110.0),
        egui::PointerButton::Middle,
    ));
    run(move_to(Pos2::new(200.0, 160.0)));
    run(move_to(Pos2::new(300.0, 260.0)));
    assert_eq!(run(vec![]), before, "средняя кнопка окно не тянет");
}

#[cfg(feature = "serde")]
#[test]
fn window_state_json_roundtrip_and_old_format_reads() {
    use egui_window::WindowState;
    let mut s = WindowState::default();
    s.pos = Some(Pos2::new(12.0, 34.0));
    s.size = Some(Vec2::new(300.0, 200.0));
    s.collapsed = true;
    s.maximized = true;
    let json = serde_json::to_string(&s).unwrap();
    let back: WindowState = serde_json::from_str(&json).unwrap();
    assert_eq!(back, s, "roundtrip");
    // Старый формат — без поля `maximized`.
    let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
    v.as_object_mut().unwrap().remove("maximized");
    let old: WindowState = serde_json::from_value(v).unwrap();
    assert_eq!((old.pos, old.size, old.collapsed), (s.pos, s.size, true));
    assert!(!old.maximized, "новое поле — по умолчанию");
}

/// `body_margin`: по умолчанию тело с отступом 10×8, `Margin::ZERO` —
/// содержимое вплотную к рамке и заголовку (лента вкладок в окне дока).
#[test]
fn body_margin_controls_content_inset() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let content_min = |margin: Option<egui::Margin>, salt: &str| {
        let mut min = Pos2::ZERO;
        let mut rect = Rect::ZERO;
        for _ in 0..3 {
            rig.frame(|ctx| {
                let mut w = WindowPanel::new(salt)
                    .title("t")
                    .default_pos([100.0, 100.0])
                    .default_size([200.0, 150.0]);
                if let Some(m) = margin {
                    w = w.body_margin(m);
                }
                let r = w.show(ctx, |ui| min = ui.max_rect().min);
                rect = r.rect;
            });
        }
        (min - rect.min, rect)
    };
    let (d, _) = content_min(None, "margin-default");
    assert_eq!(d.x, 10.0, "{d:?}");
    let (d, r) = content_min(Some(egui::Margin::ZERO), "margin-zero");
    assert_eq!(d.x, 0.0, "{d:?}");
    assert!(d.y > 0.0 && d.y < 30.0, "сразу под заголовком: {d:?} {r:?}");
}

// ─── Радиус окна в публичном API (E-NxT #5) ──────────────────────────

fn corner_frame(theme: &egui_window::WindowTheme) -> Vec<egui::epaint::RectShape> {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut shapes = Vec::new();
    for _ in 0..3 {
        shapes = rig.frame(|ctx| {
            WindowPanel::new("corner").theme(theme).show(ctx, |_| {});
        });
    }
    rects(&shapes)
}

#[test]
fn default_corner_radius_is_the_public_constant_six() {
    assert_eq!(egui_window::CORNER_RADIUS, 6);
    assert_eq!(egui_window::WindowTheme::default().corner_radius, 6);
    assert_eq!(egui_window::WindowTheme::DEFAULT.corner_radius, 6);
    let theme = egui_window::WindowTheme {
        body_bg: Some(Color32::from_rgb(1, 2, 3)),
        title_bg: Some(Color32::from_rgb(4, 5, 6)),
        ..Default::default()
    };
    let rs = corner_frame(&theme);
    let body = rs.iter().find(|r| r.fill == Color32::from_rgb(1, 2, 3));
    assert_eq!(
        body.expect("тело окна").corner_radius,
        egui::CornerRadius::same(6)
    );
}

#[test]
fn theme_corner_radius_rounds_body_border_title_and_shadow() {
    let theme = egui_window::WindowTheme {
        body_bg: Some(Color32::from_rgb(1, 2, 3)),
        title_bg: Some(Color32::from_rgb(4, 5, 6)),
        border: Some(Color32::from_rgb(7, 8, 9)),
        corner_radius: 10,
        ..Default::default()
    };
    let rs = corner_frame(&theme);
    let find = |c| rs.iter().find(|r| r.fill == c || r.stroke.color == c);
    assert_eq!(
        find(Color32::from_rgb(1, 2, 3)).unwrap().corner_radius,
        egui::CornerRadius::same(10),
        "тело"
    );
    assert_eq!(
        find(Color32::from_rgb(7, 8, 9)).unwrap().corner_radius,
        egui::CornerRadius::same(10),
        "обводка"
    );
    let title = find(Color32::from_rgb(4, 5, 6)).unwrap().corner_radius;
    assert_eq!((title.nw, title.ne, title.sw, title.se), (10, 10, 0, 0));
    // Тень — размытый прямоугольник с тем же радиусом.
    let shadow = rs.iter().find(|r| r.blur_width > 0.0).expect("тень окна");
    assert_eq!(shadow.corner_radius, egui::CornerRadius::same(10));
}

#[test]
fn oversized_corner_radius_is_clamped_to_half_title_height() {
    let theme = egui_window::WindowTheme {
        body_bg: Some(Color32::from_rgb(1, 2, 3)),
        corner_radius: 200,
        ..Default::default()
    };
    let rs = corner_frame(&theme);
    let body = rs.iter().find(|r| r.fill == Color32::from_rgb(1, 2, 3));
    assert_eq!(
        body.expect("тело окна").corner_radius,
        egui::CornerRadius::same(13),
        "потолок — половина высоты заголовка (26 / 2)"
    );
}

#[test]
fn body_frame_corner_radius_stays_independent() {
    let theme = egui_window::WindowTheme {
        corner_radius: 10,
        ..Default::default()
    };
    assert_eq!(theme.body_frame_corner_radius, 4);
}

/// Кадры окна с `auto_height` высотой содержимого `h`; возвращает итог.
fn grow_frames(rig: &Rig, h: f32, n: usize) -> Rect {
    let mut rect = Rect::ZERO;
    for _ in 0..n {
        rig.frame(|ctx| {
            rect = WindowPanel::new("grow_edge")
                .default_pos([100.0, 480.0])
                .default_size([300.0, 80.0])
                .snap(0.0)
                .auto_height(true)
                .show(ctx, |ui| {
                    ui.allocate_space(Vec2::new(50.0, h));
                })
                .rect;
        });
    }
    rect
}

#[test]
fn auto_height_growth_past_the_bottom_edge_shifts_the_window_up() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let small = grow_frames(&rig, 30.0, 3);
    assert_eq!(small.top(), 480.0);
    let big = grow_frames(&rig, 300.0, 3);
    assert!(big.height() > 300.0);
    assert!(big.bottom() <= 600.0, "выросшее окно за краем: {big:?}");
    // Содержимое сжалось — окно возвращается туда, где его поставили.
    let back = grow_frames(&rig, 30.0, 3);
    assert_eq!(back, small);
    // Повторы не уводят окно.
    for _ in 0..3 {
        assert_eq!(grow_frames(&rig, 300.0, 3), big);
        assert_eq!(grow_frames(&rig, 30.0, 3), small);
    }
}

#[test]
fn auto_height_window_dragged_partly_off_screen_stays_there() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let start = grow_frames(&rig, 100.0, 3);
    let grab = start.min + Vec2::new(60.0, 10.0);
    let mut last = start;
    for events in [
        press(grab),
        move_to(grab + Vec2::new(0.0, 60.0)),
        move_to(grab + Vec2::new(0.0, 90.0)),
        release(grab + Vec2::new(0.0, 90.0)),
        Vec::new(),
        Vec::new(),
    ] {
        rig.frame_ev(events, |ctx| {
            last = WindowPanel::new("grow_edge")
                .snap(0.0)
                .auto_height(true)
                .show(ctx, |ui| {
                    ui.allocate_space(Vec2::new(50.0, 100.0));
                })
                .rect;
        });
    }
    assert_eq!(last.top(), start.top() + 90.0);
    assert!(last.bottom() > 600.0, "перенос за край разрешён: {last:?}");
    // Рост поднимает только на прирост: видимый край остаётся на месте.
    let grown = grow_frames(&rig, 140.0, 3);
    assert_eq!(grown.bottom(), last.bottom());
}

#[test]
fn resizing_one_edge_keeps_the_requested_size_of_the_other_axis() {
    let rig = Rig::new(Vec2::new(600.0, 300.0));
    let mut rect = Rect::ZERO;
    let mut show = |ctx: &egui::Context| {
        rect = WindowPanel::new("axis")
            .default_pos([50.0, 20.0])
            .default_size([300.0, 500.0])
            .snap(0.0)
            .show(ctx, |_| {})
            .rect;
    };
    rig.frame(&mut show);
    rig.frame(&mut show);
    let edge = Pos2::new(350.0, 150.0);
    rig.frame_ev(press(edge), &mut show);
    rig.frame_ev(move_to(edge + Vec2::new(40.0, 0.0)), &mut show);
    rig.frame_ev(release(edge + Vec2::new(40.0, 0.0)), &mut show);
    assert!(rect.height() < 300.0, "на экране высота урезана");
    let st = WindowPanel::state(rig.ctx(), "axis").unwrap();
    assert_eq!(st.size, Some(Vec2::new(340.0, 500.0)));
}

#[test]
fn auto_height_window_first_shown_past_the_bottom_opens_fully_inside() {
    for (h, default_h) in [(280.0, 360.0), (380.0, 360.0), (300.0, 80.0)] {
        let rig = Rig::new(Vec2::new(800.0, 600.0));
        let mut rect = Rect::ZERO;
        for _ in 0..3 {
            rig.frame(|ctx| {
                rect = WindowPanel::new("first")
                    .default_pos([100.0, 400.0])
                    .default_size([300.0, default_h])
                    .snap(0.0)
                    .auto_height(true)
                    .show(ctx, |ui| {
                        ui.allocate_space(Vec2::new(50.0, h));
                    })
                    .rect;
            });
        }
        assert!(rect.height() > h);
        assert!(rect.bottom() <= 600.0, "{h}/{default_h}: {rect:?}");
    }
}

#[test]
fn escape_that_cancels_a_window_drag_does_not_close_it() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut open = true;
    let mut run = |events| {
        let mut out = (Rect::ZERO, false);
        rig.frame_ev(events, |ctx| {
            let r = WindowPanel::new("esc-drag")
                .open(&mut open)
                .close_on_escape(true)
                .default_pos([100.0, 100.0])
                .show(ctx, |_| {});
            out = (r.rect, r.drag_cancelled);
        });
        (out, open)
    };
    run(vec![]);
    let grab = run(vec![]).0.0.min + Vec2::new(60.0, 10.0);
    run(press(grab));
    run(move_to(grab + Vec2::new(40.0, 40.0)));
    let ((_, cancelled), open) = run(key(egui::Key::Escape));
    assert!(cancelled && open, "Esc только отменил перенос");
    run(release(grab + Vec2::new(40.0, 40.0)));
    assert!(!run(key(egui::Key::Escape)).1, "следующий Esc закрывает");
}
