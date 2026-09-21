//! Headless-тесты `egui-window` по замечаниям VectRE (A9):
//! clip тела, auto_height, кламп под viewport без сохранения, свёрнутость
//! снаружи, фиксированные оси ресайза, разворот при повторном открытии.

use eframe::egui::{self, Color32, Id, Pos2, RawInput, Rect, Vec2, epaint::ClippedShape};
use egui_window::WindowPanel;

struct Rig {
    ctx: egui::Context,
    size: Vec2,
    /// Часы кадров: по секунде на кадр, чтобы fade-in новой Area (~0.1 с)
    /// успевал завершиться и цвета фигур были без примеси α.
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

    fn frame<F: FnMut(&egui::Context)>(&self, f: F) -> Vec<ClippedShape> {
        self.frame_ev(Vec::new(), f)
    }

    /// Кадр с событиями ввода. Взаимодействие egui считает по прямоугольникам
    /// **прошлого** кадра, поэтому нажатие и движение — всегда разные кадры.
    fn frame_ev<F: FnMut(&egui::Context)>(
        &self,
        events: Vec<egui::Event>,
        mut f: F,
    ) -> Vec<ClippedShape> {
        self.time.set(self.time.get() + 1.0);
        let mut raw = RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, self.size));
        raw.time = Some(self.time.get());
        raw.events = events;
        let mut out = self.ctx.run_ui(raw, |ui| f(ui.ctx()));
        let shapes = std::mem::take(&mut out.shapes);
        out.drop_without_applying_deltas();
        shapes
    }
}

const MARK: Color32 = Color32::from_rgb(7, 77, 177);

/// Прямоугольник цвета `MARK` (то, что нарисовало содержимое) и его clip.
fn marked(shapes: &[ClippedShape]) -> Option<(Rect, Rect)> {
    fn find(s: &egui::Shape) -> Option<Rect> {
        match s {
            egui::Shape::Rect(r) if r.fill == MARK => Some(r.rect),
            egui::Shape::Vec(v) => v.iter().find_map(find),
            _ => None,
        }
    }
    shapes
        .iter()
        .find_map(|cs| find(&cs.shape).map(|r| (r, cs.clip_rect)))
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
    let big = Rig {
        ctx: small.ctx.clone(),
        size: Vec2::new(1000.0, 800.0),
        time: std::cell::Cell::new(small.time.get()),
    };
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
fn collapsed_controlled_from_outside() {
    let rig = Rig::new(Vec2::new(800.0, 600.0));
    let mut collapsed = false;
    let mut out_collapsed = false;
    let mut rect = Rect::ZERO;
    let show = |ctx: &egui::Context, collapsed: &mut bool| {
        let r = WindowPanel::new("col")
            .title("t")
            .default_size([200.0, 150.0])
            .collapsed(collapsed)
            .show(ctx, |ui| {
                ui.label("body");
            });
        (r.collapsed, r.rect)
    };
    rig.frame(|ctx| {
        (out_collapsed, rect) = show(ctx, &mut collapsed);
    });
    assert!(!out_collapsed);
    collapsed = true;
    rig.frame(|ctx| {
        (out_collapsed, rect) = show(ctx, &mut collapsed);
    });
    assert!(out_collapsed, "свёрнуто по флагу приложения");
    assert!(rect.height() < 40.0, "видна одна полоса: {rect:?}");
    collapsed = false;
    rig.frame(|ctx| {
        (out_collapsed, rect) = show(ctx, &mut collapsed);
    });
    assert!(!out_collapsed);
    assert!(rect.height() > 100.0);

    // Статический сеттер без &mut bool.
    let mut c2 = false;
    rig.frame(|ctx| {
        WindowPanel::new("col2")
            .default_size([200.0, 150.0])
            .show(ctx, |_| {});
    });
    WindowPanel::set_collapsed(&rig.ctx, "col2", true);
    assert_eq!(WindowPanel::is_collapsed(&rig.ctx, "col2"), Some(true));
    rig.frame(|ctx| {
        c2 = WindowPanel::new("col2")
            .default_size([200.0, 150.0])
            .show(ctx, |_| {})
            .collapsed;
    });
    assert!(c2, "set_collapsed подействовал со следующего кадра");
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
    let id = Id::new(("egui-window", "fx"));
    for h in ["l", "r"] {
        assert!(
            rig.ctx.read_response(id.with(("resize", h))).is_none(),
            "грань {h} не регистрируется при min.x == max.x"
        );
    }
    for h in ["nw", "ne", "sw", "se"] {
        assert!(
            rig.ctx.read_response(id.with(("resize", h))).is_none(),
            "угол {h} не регистрируется, если одна ось фиксирована"
        );
    }
    for h in ["t", "b"] {
        assert!(
            rig.ctx.read_response(id.with(("resize", h))).is_some(),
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
    let id = Id::new(("egui-window", "free"));
    for h in ["l", "r", "t", "b", "nw", "ne", "sw", "se"] {
        assert!(
            rig.ctx.read_response(id.with(("resize", h))).is_some(),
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
    let mut collapsed = false;
    let run = |open: &mut bool, collapsed: &mut bool| -> bool {
        let mut c = false;
        rig.frame(|ctx| {
            c = WindowPanel::new("re")
                .default_size([200.0, 150.0])
                .open(open)
                .collapsed(collapsed)
                .show(ctx, |_| {})
                .collapsed;
        });
        c
    };
    run(&mut open, &mut collapsed);
    collapsed = true;
    assert!(run(&mut open, &mut collapsed));
    open = false;
    run(&mut open, &mut collapsed);
    open = true;
    let out_c = run(&mut open, &mut collapsed);
    assert!(
        !out_c,
        "после закрытия свёрнутым окно открывается развёрнутым"
    );
    assert!(!collapsed, "флаг приложения синхронизирован");
}
