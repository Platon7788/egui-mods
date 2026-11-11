//! Тесты `egui-popup` через `egui_test_rig`: положение карточек, закрытие
//! панелей, геометрия кнопки заголовка, простой, скин.

use std::cell::Cell;
use std::time::Duration;

use egui::{Color32, Id, Key, Modifiers, Pos2, Rect, Shape, StrokeKind, Vec2, pos2, vec2};
use egui_mods_core::overlay::{OverlayMetrics, OverlaySkin};
use egui_popup::{Card, CardStack, Popup, PopupAnchor, header};
use egui_test_rig::{FrameOutput, Rig, ev};

const SCREEN: Vec2 = Vec2::new(800.0, 600.0);
const NONE: Modifiers = Modifiers::NONE;

fn rig() -> Rig {
    let rig = Rig::new(SCREEN).dt(0.1).warmed_up();
    let _ = rig.frame(vec![], |_| {});
    rig
}

/// Скин с заведомо различимыми цветами.
fn skin() -> OverlaySkin {
    OverlaySkin {
        bg: Color32::from_rgb(11, 22, 33),
        fg: Color32::from_rgb(250, 240, 230),
        ..OverlaySkin::dark()
    }
}

fn region() -> Rect {
    Rect::from_min_size(pos2(100.0, 50.0), vec2(600.0, 400.0))
}

/// Карточка с заголовком; `closed` взводится крестиком.
fn card_frame(
    rig: &Rig,
    id: &str,
    region: Rect,
    closed: &Cell<bool>,
    ev: Vec<egui::Event>,
) -> Rect {
    let skin = skin();
    let rect = Cell::new(Rect::NOTHING);
    let _ = rig.frame(ev, |ui| {
        let out = Card::new(Id::unique(id), &skin)
            .region(region)
            .show(ui.ctx(), |ui| {
                if header(ui, &skin, "Title", "Close", "Close tip") {
                    closed.set(true);
                }
                ui.label("body");
            });
        rect.set(out.response.rect);
    });
    rect.get()
}

fn settled_card(rig: &Rig, region: Rect) -> Rect {
    let closed = Cell::new(false);
    let mut r = Rect::NOTHING;
    for _ in 0..4 {
        r = card_frame(rig, "c", region, &closed, vec![]);
    }
    r
}

#[test]
fn card_sits_in_top_right_corner() {
    let rig = rig();
    let m = OverlayMetrics::default();
    let r = settled_card(&rig, region());
    assert_eq!(r.width(), m.card_width);
    assert_eq!(r.right(), region().right() - m.margin);
    assert_eq!(r.top(), region().top() + m.margin);
    assert!(region().contains_rect(r));
}

#[test]
fn card_in_narrow_region_does_not_go_left() {
    let rig = rig();
    let narrow = Rect::from_min_size(pos2(300.0, 50.0), vec2(200.0, 300.0));
    let r = settled_card(&rig, narrow);
    assert!(r.left() >= narrow.left(), "левее региона: {r:?}");
}

#[test]
fn card_stays_inside_constrain_rect() {
    let rig = rig();
    let skin = skin();
    let bound = Rect::from_min_size(pos2(100.0, 50.0), vec2(300.0, 200.0));
    let rect = Cell::new(Rect::NOTHING);
    for _ in 0..4 {
        let _ = rig.frame(vec![], |ui| {
            let out = Card::new(Id::unique("c"), &skin)
                .region(region())
                .constrain_to(bound)
                .metrics(OverlayMetrics {
                    card_width: 200.0,
                    ..OverlayMetrics::default()
                })
                .show(ui.ctx(), |ui| {
                    ui.label("body");
                });
            rect.set(out.response.rect);
        });
    }
    assert!(
        bound.contains_rect(rect.get()),
        "{:?} вне {bound:?}",
        rect.get()
    );
}

#[test]
fn stack_puts_second_card_under_first_plus_gap() {
    let rig = rig();
    let skin = skin();
    let m = OverlayMetrics::default();
    let rects = Cell::new((Rect::NOTHING, Rect::NOTHING));
    let next = Cell::new(f32::NAN);
    for _ in 0..4 {
        let _ = rig.frame(vec![], |ui| {
            let mut stack = CardStack::new(region().top() + m.margin, m);
            let a = stack.push(
                ui.ctx(),
                Card::new(Id::unique("a"), &skin).region(region()),
                |ui| {
                    ui.label("first");
                },
            );
            let b = stack.push(
                ui.ctx(),
                Card::new(Id::unique("b"), &skin).region(region()),
                |ui| {
                    ui.label("second\nsecond");
                },
            );
            rects.set((a.response.rect, b.response.rect));
            // Вариант «по памяти»: следующий Y под первой областью.
            next.set(stack.next_y(ui.ctx(), Id::unique("a"), -1.0));
        });
    }
    let (a, b) = rects.get();
    assert_eq!(b.top(), a.bottom() + m.gap);
    assert_eq!(b.right(), a.right());
    assert_eq!(next.get(), a.bottom() + m.gap);
}

#[test]
fn stack_next_y_falls_back_without_area() {
    let ctx = egui::Context::default();
    let stack = CardStack::new(0.0, OverlayMetrics::default());
    assert_eq!(stack.next_y(&ctx, egui::Id::unique("nope"), 42.0), 42.0);
}

/// Центр крестика карточки: правый край минус отступ с рамкой и полкнопки.
fn close_center(card: Rect) -> Pos2 {
    pos2(card.right() - 18.0, card.top() + 18.0)
}

#[test]
fn header_close_button_click_returns_true() {
    let rig = rig();
    let closed = Cell::new(false);
    let mut card = Rect::NOTHING;
    for _ in 0..4 {
        card = card_frame(&rig, "c", region(), &closed, vec![]);
    }
    assert!(!closed.get());
    let p = close_center(card);
    let _ = card_frame(&rig, "c", region(), &closed, ev::press(p, NONE));
    assert!(!closed.get(), "закрытие — по отпусканию");
    let _ = card_frame(&rig, "c", region(), &closed, ev::release(p, NONE));
    assert!(closed.get());
}

#[test]
fn header_click_beside_close_does_nothing() {
    let rig = rig();
    let closed = Cell::new(false);
    let mut card = Rect::NOTHING;
    for _ in 0..4 {
        card = card_frame(&rig, "c", region(), &closed, vec![]);
    }
    let p = close_center(card) - vec2(40.0, 0.0);
    let _ = card_frame(&rig, "c", region(), &closed, ev::press(p, NONE));
    let _ = card_frame(&rig, "c", region(), &closed, ev::release(p, NONE));
    assert!(!closed.get());
}

#[test]
fn header_exposes_accessible_button_name() {
    let rig = Rig::new(SCREEN).dt(0.1).warmed_up().with_accesskit();
    let closed = Cell::new(false);
    let mut out = FrameOutput::default();
    let skin = skin();
    for _ in 0..4 {
        out = rig.frame(vec![], |ui| {
            Card::new(Id::unique("c"), &skin)
                .region(region())
                .show(ui.ctx(), |ui| {
                    if header(ui, &skin, "Title", "Close panel", "") {
                        closed.set(true);
                    }
                });
        });
    }
    let update = out.accesskit_update().expect("AccessKit включён");
    let named = update.nodes.iter().any(|(_, n)| {
        n.label() == Some("Close panel") && n.role() == egui::accesskit::Role::Button
    });
    assert!(named, "у крестика нет подписи роли Button");
}

/// Диагональные отрезки кадра (крестик; разделитель — горизонталь).
fn diagonals(out: &FrameOutput) -> Vec<[Pos2; 2]> {
    out.flat()
        .iter()
        .filter_map(|s| match s {
            Shape::LineSegment { points, .. }
                if points[0].x != points[1].x && points[0].y != points[1].y =>
            {
                Some(*points)
            }
            _ => None,
        })
        .collect()
}

fn inside(r: Rect, p: Pos2) -> bool {
    r.expand(0.01).contains(p)
}

#[test]
fn header_button_shapes_stay_inside_its_rect() {
    let skin = skin();
    let rig = rig();
    let closed = Cell::new(false);
    let mut card = Rect::NOTHING;
    for _ in 0..4 {
        card = card_frame(&rig, "c", region(), &closed, vec![]);
    }
    // Оценка по краям карточки (строка заголовка может быть выше кнопки на
    // пиксель); точный rect берётся из подложки наведения ниже.
    let btn_est = Rect::from_center_size(close_center(card), Vec2::splat(18.0)).expand(2.0);
    let btn = btn_est;

    // Покой: только крестик.
    let out = rig.frame(vec![], |ui| {
        Card::new(Id::unique("c"), &skin)
            .region(region())
            .show(ui.ctx(), |ui| {
                header(ui, &skin, "Title", "Close", "");
                ui.label("body");
            });
    });
    let segs = diagonals(&out);
    assert_eq!(segs.len(), 2, "крестик — две диагонали");
    assert!(segs.iter().flatten().all(|p| inside(btn, *p)));

    // Наведение: подложка hover_bg равна rect кнопки, акцентной заливки нет.
    let mut out = FrameOutput::default();
    for _ in 0..3 {
        out = rig.frame(vec![egui::Event::PointerMoved(btn.center())], |ui| {
            Card::new(Id::unique("c"), &skin)
                .region(region())
                .show(ui.ctx(), |ui| {
                    header(ui, &skin, "Title", "Close", "");
                    ui.label("body");
                });
        });
    }
    let hover: Vec<_> = out.rects_with_fill(skin.hover_bg);
    assert_eq!(hover.len(), 1, "подложка hover: {hover:?}");
    let btn = hover[0].rect;
    assert_eq!(btn.size(), Vec2::splat(18.0));
    assert!(btn_est.contains_rect(btn));
    assert!(
        out.rects_with_fill(skin.accent).is_empty(),
        "акцентной заливки быть не должно"
    );
    assert!(diagonals(&out).iter().flatten().all(|p| inside(btn, *p)));
}

#[test]
fn header_keyboard_focus_ring_is_inside_stroke_in_button_rect() {
    let skin = skin();
    let rig = rig();
    let scene = |ui: &mut egui::Ui| {
        Card::new(Id::unique("c"), &skin)
            .region(region())
            .show(ui.ctx(), |ui| {
                header(ui, &skin, "Title", "Close", "");
            });
    };
    for _ in 0..3 {
        let _ = rig.frame(vec![], scene);
    }
    let _ = rig.frame(ev::key(Key::Tab, NONE), scene);
    let out = rig.frame(vec![], scene);
    let rings: Vec<_> = out
        .rects()
        .into_iter()
        .filter(|r| r.stroke.color == skin.accent && r.stroke.width == 1.0)
        .collect();
    assert_eq!(rings.len(), 1, "рамка фокуса: {rings:?}");
    let r = &rings[0];
    assert_eq!(r.stroke_kind, StrokeKind::Inside);
    assert_eq!(r.rect.size(), Vec2::splat(18.0));
    assert!(diagonals(&out).iter().flatten().all(|p| inside(r.rect, *p)));
}

fn popup_scene(rig: &Rig, outside: bool, events: Vec<egui::Event>) -> Option<bool> {
    let skin = skin();
    let anchor = Rect::from_min_size(pos2(300.0, 200.0), vec2(80.0, 20.0));
    let closed = Cell::new(None);
    let _ = rig.frame(events, |ui| {
        if let Some(out) = Popup::new(Id::unique("p"), &skin)
            .anchor(PopupAnchor::ParentRect(anchor))
            .title("T")
            .dismiss_on_outside_click(outside)
            .show(ui.ctx(), |ui| {
                ui.label("popup body");
            })
        {
            closed.set(Some(closed.get().unwrap_or(false) || out.closed));
        }
    });
    closed.get()
}

fn open_popup(rig: &Rig, outside: bool) {
    for _ in 0..4 {
        assert_eq!(popup_scene(rig, outside, vec![]), Some(false));
    }
}

#[test]
fn popup_escape_closes() {
    let rig = rig();
    open_popup(&rig, false);
    assert_eq!(
        popup_scene(&rig, false, ev::key(Key::Escape, NONE)),
        Some(true)
    );
}

#[test]
fn popup_outside_click_does_not_close_by_default() {
    let rig = rig();
    open_popup(&rig, false);
    let far = pos2(700.0, 500.0);
    assert_eq!(popup_scene(&rig, false, ev::press(far, NONE)), Some(false));
    assert_eq!(
        popup_scene(&rig, false, ev::release(far, NONE)),
        Some(false)
    );
}

#[test]
fn popup_outside_click_closes_when_enabled() {
    let rig = rig();
    open_popup(&rig, true);
    let far = pos2(700.0, 500.0);
    assert_eq!(popup_scene(&rig, true, ev::press(far, NONE)), Some(false));
    assert_eq!(popup_scene(&rig, true, ev::release(far, NONE)), Some(true));
}

#[test]
fn popup_inside_click_does_not_close_even_when_enabled() {
    let rig = rig();
    open_popup(&rig, true);
    // Тело панели под якорем: (300.., 220..).
    let inside = pos2(320.0, 240.0);
    assert_eq!(
        popup_scene(&rig, true, ev::press(inside, NONE)),
        Some(false)
    );
    assert_eq!(
        popup_scene(&rig, true, ev::release(inside, NONE)),
        Some(false)
    );
}

#[test]
fn popup_close_button_closes() {
    let rig = rig();
    open_popup(&rig, false);
    let skin = skin();
    let anchor = Rect::from_min_size(pos2(300.0, 200.0), vec2(80.0, 20.0));
    let rect = Cell::new(Rect::NOTHING);
    let _ = rig.frame(vec![], |ui| {
        let out = Popup::new(Id::unique("p"), &skin)
            .anchor(PopupAnchor::ParentRect(anchor))
            .title("T")
            .show(ui.ctx(), |_| {})
            .unwrap();
        rect.set(out.response.rect);
    });
    let p = close_center(rect.get());
    assert_eq!(popup_scene(&rig, false, ev::press(p, NONE)), Some(false));
    assert_eq!(popup_scene(&rig, false, ev::release(p, NONE)), Some(true));
}

#[test]
fn popup_is_constrained_to_screen_not_to_a_region() {
    // У `egui::Popup` нет `constrain_to`: у края экрана панель сдвигается
    // внутрь экрана (так делает `Area`), но произвольного региона не знает.
    let rig = rig();
    let skin = skin();
    let anchor = Rect::from_min_size(pos2(780.0, 100.0), vec2(10.0, 20.0));
    let rect = Cell::new(Rect::NOTHING);
    for _ in 0..4 {
        let _ = rig.frame(vec![], |ui| {
            let out = Popup::new(Id::unique("edge"), &skin)
                .anchor(PopupAnchor::ParentRect(anchor))
                .width(200.0)
                .show(ui.ctx(), |ui| {
                    ui.set_min_width(200.0);
                    ui.label("x");
                })
                .unwrap();
            rect.set(out.response.rect);
        });
    }
    let screen = Rect::from_min_size(Pos2::ZERO, SCREEN);
    assert!(screen.contains_rect(rect.get()), "{:?}", rect.get());
}

#[test]
fn popup_falls_back_to_alternative_side() {
    let rig = rig();
    let skin = skin();
    // Внизу экрана: BOTTOM_START не помещается, берётся TOP_START.
    let anchor = Rect::from_min_size(pos2(300.0, 570.0), vec2(80.0, 20.0));
    let alts = [egui::RectAlign::TOP_START];
    let rect = Cell::new(Rect::NOTHING);
    for _ in 0..4 {
        let _ = rig.frame(vec![], |ui| {
            let out = Popup::new(Id::unique("alt"), &skin)
                .anchor(PopupAnchor::ParentRect(anchor))
                .align(egui::RectAlign::BOTTOM_START)
                .align_alternatives(&alts)
                .show(ui.ctx(), |ui| {
                    ui.label("a\nb\nc\nd");
                })
                .unwrap();
            rect.set(out.response.rect);
        });
    }
    assert!(
        rect.get().bottom() <= anchor.top() + 0.5,
        "{:?}",
        rect.get()
    );
}

#[test]
fn popup_idle_requests_no_repaint() {
    let rig = rig();
    open_popup(&rig, false);
    let skin = skin();
    let anchor = Rect::from_min_size(pos2(300.0, 200.0), vec2(80.0, 20.0));
    let mut delay = Duration::ZERO;
    for _ in 0..6 {
        let out = rig.frame(vec![], |ui| {
            let _ = Popup::new(Id::unique("p"), &skin)
                .anchor(PopupAnchor::ParentRect(anchor))
                .title("T")
                .show(ui.ctx(), |ui| {
                    ui.label("popup body");
                });
        });
        delay = out.repaint_delay();
    }
    assert_eq!(delay, Duration::MAX);
}

#[test]
fn card_idle_requests_no_repaint() {
    let rig = rig();
    let skin = skin();
    let mut delay = Duration::ZERO;
    for _ in 0..6 {
        let out = rig.frame(vec![], |ui| {
            Card::new(Id::unique("c"), &skin)
                .region(region())
                .show(ui.ctx(), |ui| {
                    header(ui, &skin, "T", "Close", "tip");
                });
        });
        delay = out.repaint_delay();
    }
    assert_eq!(delay, Duration::MAX);
}

#[test]
fn skin_is_applied_to_card_and_popup_and_does_not_leak() {
    let rig = rig();
    let skin = skin();
    let before = rig.ctx().global_style();
    let anchor = Rect::from_min_size(pos2(300.0, 200.0), vec2(80.0, 20.0));
    let mut out = FrameOutput::default();
    for _ in 0..4 {
        out = rig.frame(vec![], |ui| {
            Card::new(Id::unique("c"), &skin)
                .region(region())
                .show(ui.ctx(), |ui| {
                    ui.label("card text");
                });
            let _ = Popup::new(Id::unique("p"), &skin)
                .anchor(PopupAnchor::ParentRect(anchor))
                .show(ui.ctx(), |ui| {
                    ui.label("popup text");
                });
        });
    }
    // Фон: рамка и там и там — ровно skin.bg (две панели).
    assert!(out.rects_with_fill(skin.bg).len() >= 2);
    for text in ["card text", "popup text"] {
        let hit = out
            .find_text(text)
            .unwrap_or_else(|| panic!("нет «{text}»"));
        assert_eq!(hit.color, skin.fg, "цвет текста «{text}»");
    }
    assert_eq!(
        *before,
        *rig.ctx().global_style(),
        "скин протёк в Style контекста"
    );
}

#[test]
fn context_menu_uses_skin_and_opens_on_secondary_click() {
    let rig = rig();
    let skin = skin();
    let target = pos2(10.0, 10.0);
    let frameless = Cell::new(false);
    let hover_fill = Cell::new(egui::Color32::TRANSPARENT);
    let scene = |ui: &mut egui::Ui| {
        let (rect, r) = ui.allocate_exact_size(vec2(120.0, 30.0), egui::Sense::click());
        let _ = rect;
        egui_popup::context_menu(&r, &skin, |ui| {
            ui.label("menu item");
            // Пункты меню без рамки: скин не должен возвращать контур покоя.
            let w = &ui.style().visuals.widgets;
            frameless.set(
                w.inactive.bg_stroke == egui::Stroke::NONE
                    && w.hovered.bg_stroke == egui::Stroke::NONE,
            );
            hover_fill.set(w.hovered.weak_bg_fill);
        });
    };
    for _ in 0..2 {
        let _ = rig.frame(vec![], scene);
    }
    let _ = rig.frame(ev::right_click(target + vec2(5.0, 5.0), NONE), scene);
    let mut out = FrameOutput::default();
    for _ in 0..3 {
        out = rig.frame(vec![], scene);
    }
    let hit = out.find_text("menu item").expect("меню открыто");
    assert_eq!(hit.color, skin.fg);
    assert!(!out.rects_with_fill(skin.bg).is_empty());
    assert!(frameless.get(), "пункты меню получили рамку скина");
    assert_eq!(hover_fill.get(), skin.hover_bg);
}

#[test]
fn bad_metrics_are_sanitized() {
    let rig = rig();
    let skin = skin();
    let bad = OverlayMetrics {
        padding: f32::NAN,
        gap: f32::INFINITY,
        card_width: f32::NAN,
        hint_max_width: -1.0,
        margin: f32::NEG_INFINITY,
    };
    let rect = Cell::new(Rect::NOTHING);
    for _ in 0..4 {
        let _ = rig.frame(vec![], |ui| {
            let out = Card::new(Id::unique("c"), &skin)
                .region(region())
                .metrics(bad)
                .show(ui.ctx(), |ui| {
                    ui.label("x");
                });
            rect.set(out.response.rect);
        });
    }
    let d = OverlayMetrics::default();
    assert_eq!(rect.get().width(), d.card_width);
    assert!(region().contains_rect(rect.get()));
}

/// Нефинитные `pos`/`region`/`constrain_to` и вывернутый или нулевой регион
/// не роняют egui (`debug_assert!` на NaN-прямоугольниках) и не уводят
/// карточку в NaN.
#[test]
fn card_with_bad_geometry_stays_finite() {
    let nan = f32::NAN;
    let inf = f32::INFINITY;
    let cases: [(Option<Pos2>, Rect, Option<Rect>); 5] = [
        (Some(pos2(nan, inf)), region(), None),
        (
            None,
            Rect::from_min_max(pos2(nan, 0.0), pos2(400.0, inf)),
            None,
        ),
        (
            None,
            region(),
            Some(Rect::from_min_max(pos2(nan, nan), pos2(nan, nan))),
        ),
        (
            None,
            Rect::from_min_max(pos2(500.0, 400.0), pos2(100.0, 50.0)),
            None,
        ),
        (
            None,
            Rect::from_min_size(pos2(200.0, 100.0), Vec2::ZERO),
            None,
        ),
    ];
    for (i, (pos, reg, bound)) in cases.into_iter().enumerate() {
        let rig = rig();
        let skin = skin();
        let rect = Cell::new(Rect::NOTHING);
        for _ in 0..4 {
            let _ = rig.frame(vec![], |ui| {
                let mut card = Card::new(Id::unique("bad"), &skin).region(reg);
                if let Some(p) = pos {
                    card = card.pos(p);
                }
                if let Some(b) = bound {
                    card = card.constrain_to(b);
                }
                let out = card.show(ui.ctx(), |ui| {
                    ui.label("x");
                });
                rect.set(out.response.rect);
            });
        }
        let r = rect.get();
        assert!(r.is_finite(), "случай {i}: {r:?}");
        let screen = Rect::from_min_size(Pos2::ZERO, SCREEN);
        assert!(screen.contains(r.min), "случай {i}: {r:?} вне экрана");
    }
}

/// Нефинитный якорь `Popup` не роняет egui и не даёт NaN-прямоугольник.
#[test]
fn popup_with_non_finite_anchor_stays_finite() {
    let rig = rig();
    let skin = skin();
    let rect = Cell::new(Rect::NOTHING);
    for _ in 0..4 {
        let _ = rig.frame(vec![], |ui| {
            if let Some(out) = Popup::new(Id::unique("nan"), &skin)
                .anchor(PopupAnchor::Position(pos2(f32::NAN, f32::INFINITY)))
                .width(f32::NAN)
                .gap(f32::NAN)
                .show(ui.ctx(), |ui| {
                    ui.label("x");
                })
            {
                rect.set(out.response.rect);
            }
        });
    }
    let r = rect.get();
    assert!(r == Rect::NOTHING || r.is_finite(), "{r:?}");
}

/// `Card::enabled(false)`: карточка видна, но крестик заголовка не нажимается.
#[test]
fn disabled_card_ignores_close_click() {
    let rig = rig();
    let skin = skin();
    let closed = Cell::new(false);
    let rect = Cell::new(Rect::NOTHING);
    let frame = |events: Vec<egui::Event>| {
        let out = rig.frame(events, |ui| {
            let out = Card::new(Id::unique("off"), &skin)
                .region(region())
                .enabled(false)
                .show(ui.ctx(), |ui| {
                    if header(ui, &skin, "Title", "Close", "") {
                        closed.set(true);
                    }
                });
            rect.set(out.response.rect);
        });
        out
    };
    for _ in 0..4 {
        let _ = frame(vec![]);
    }
    let shown = frame(vec![]);
    assert!(shown.has_text("Title"), "карточка не видна");
    let p = close_center(rect.get());
    let _ = frame(ev::press(p, NONE));
    let _ = frame(ev::release(p, NONE));
    assert!(!closed.get(), "выключенная карточка закрылась");
}

/// Длинный заголовок обрезается, а не выталкивает крестик: ширина карточки
/// прежняя, крестик внутри неё, текст заголовка не заходит на кнопку.
#[test]
fn header_long_title_keeps_close_button_inside() {
    let rig = rig();
    let skin = skin();
    let long = "Very long panel title ".repeat(20);
    let rect = Cell::new(Rect::NOTHING);
    let closed = Cell::new(false);
    let scene = |ui: &mut egui::Ui| {
        let out = Card::new(Id::unique("long"), &skin)
            .region(region())
            .show(ui.ctx(), |ui| {
                if header(ui, &skin, &long, "Close", "") {
                    closed.set(true);
                }
            });
        rect.set(out.response.rect);
    };
    let mut out = FrameOutput::default();
    for _ in 0..4 {
        out = rig.frame(vec![], scene);
    }
    let card = rect.get();
    assert_eq!(card.width(), OverlayMetrics::default().card_width);
    let segs = diagonals(&out);
    assert_eq!(segs.len(), 2, "крестик — две диагонали");
    assert!(
        segs.iter().flatten().all(|p| inside(card, *p)),
        "крестик вне карточки {card:?}: {segs:?}"
    );
    let cross_left = segs
        .iter()
        .flatten()
        .map(|p| p.x)
        .fold(f32::INFINITY, f32::min);
    let (pos, title) = out
        .galleys()
        .into_iter()
        .find(|(_, g)| g.text().starts_with("Very long"))
        .expect("заголовок");
    let title_right = pos.x + title.size().x;
    assert!(title_right <= cross_left, "{title_right} > {cross_left}");
    assert!(title.elided, "заголовок не обрезан");
    // Крестик по-прежнему нажимается.
    let p = close_center(card);
    let _ = rig.frame(ev::press(p, NONE), scene);
    let _ = rig.frame(ev::release(p, NONE), scene);
    assert!(closed.get());
}

/// Сцена: фоновый виджет с подсказкой egui и открытая `Popup` (через
/// `show` или `show_in`). `true` — подсказка фона появилась.
fn background_tip_shown_with_popup(show_in: bool) -> bool {
    let rig = rig();
    let skin = skin();
    let anchor = Rect::from_min_size(pos2(300.0, 200.0), vec2(80.0, 20.0));
    let widget = Cell::new(Rect::NOTHING);
    let scene = |ui: &mut egui::Ui| {
        let (r, resp) = ui.allocate_exact_size(vec2(120.0, 30.0), egui::Sense::click());
        widget.set(r);
        resp.on_hover_text("background tip");
        let popup = Popup::new(Id::unique("bg"), &skin)
            .anchor(PopupAnchor::ParentRect(anchor))
            .title("T");
        let _ = if show_in {
            popup.show_in(ui, |ui| ui.label("popup body"))
        } else {
            popup.show(ui.ctx(), |ui| ui.label("popup body"))
        };
    };
    for _ in 0..3 {
        let _ = rig.frame(vec![], scene);
    }
    let _ = rig.frame(
        vec![egui::Event::PointerMoved(widget.get().center())],
        scene,
    );
    let mut any = false;
    for _ in 0..20 {
        any |= rig.frame(vec![], scene).has_text("background tip");
    }
    any
}

/// `egui::Popup` прячет подсказки слоя-родителя. Постоянная `Popup::show`
/// не должна гасить подсказки приложения, `show_in` — гасит, как меню.
#[test]
fn popup_show_keeps_background_hints_show_in_hides_them() {
    assert!(
        background_tip_shown_with_popup(false),
        "Popup::show погасила подсказки фона"
    );
    assert!(
        !background_tip_shown_with_popup(true),
        "Popup::show_in должна прятать подсказки своего слоя"
    );
}

/// `ComboBox` внутри карточки: открывается поверх неё, выбор пункта
/// закрывает список и меняет значение, карточка остаётся.
#[test]
fn combo_box_inside_card_opens_selects_and_closes() {
    let rig = rig();
    let skin = skin();
    let value = Cell::new(0u8);
    let combo = Cell::new(Rect::NOTHING);
    let scene = |ui: &mut egui::Ui| {
        Card::new(Id::unique("combo-card"), &skin)
            .region(region())
            .show(ui.ctx(), |ui| {
                ui.label("card body");
                let mut v = value.get();
                let r = egui::ComboBox::from_id_salt("combo")
                    .selected_text(format!("item {v}"))
                    .show_ui(ui, |ui| {
                        for i in 0..3u8 {
                            ui.selectable_value(&mut v, i, format!("choice {i}"));
                        }
                    });
                combo.set(r.response.rect);
                value.set(v);
            });
    };
    for _ in 0..3 {
        let _ = rig.frame(vec![], scene);
    }
    let c = combo.get().center();
    let _ = rig.frame(ev::press(c, NONE), scene);
    let _ = rig.frame(ev::release(c, NONE), scene);
    let mut out = FrameOutput::default();
    for _ in 0..2 {
        out = rig.frame(vec![], scene);
    }
    let item = out.find_text("choice 2").expect("список ComboBox открыт");
    let p = item.pos + item.galley.size() / 2.0;
    let _ = rig.frame(ev::press(p, NONE), scene);
    let _ = rig.frame(ev::release(p, NONE), scene);
    let mut out = FrameOutput::default();
    for _ in 0..2 {
        out = rig.frame(vec![], scene);
    }
    assert_eq!(value.get(), 2, "выбор не применился");
    assert!(!out.has_text("choice 0"), "список не закрылся");
    assert!(out.has_text("card body"), "карточка пропала");
    assert!(out.has_text("item 2"));
}

/// При `pixels_per_point` ≠ 1 карточка и панель с заголовком сохраняют
/// ширину в точках и остаются в регионе/на экране.
#[test]
fn geometry_holds_at_fractional_pixels_per_point() {
    let rig = rig();
    rig.ctx().set_pixels_per_point(1.5);
    let skin = skin();
    let m = OverlayMetrics::default();
    let anchor = Rect::from_min_size(pos2(100.0, 100.0), vec2(80.0, 20.0));
    let rects = Cell::new((Rect::NOTHING, Rect::NOTHING));
    let mut ppp = 0.0;
    for _ in 0..4 {
        let out = rig.frame(vec![], |ui| {
            let screen = ui.ctx().content_rect();
            let region = Rect::from_min_size(screen.min, screen.size() * 0.9);
            let card = Card::new(Id::unique("dpi-card"), &skin)
                .region(region)
                .show(ui.ctx(), |ui| {
                    header(ui, &skin, "Title", "Close", "");
                });
            let popup = Popup::new(Id::unique("dpi-popup"), &skin)
                .anchor(PopupAnchor::ParentRect(anchor))
                .title("T")
                .show(ui.ctx(), |ui| ui.label("x"))
                .map_or(Rect::NOTHING, |o| o.response.rect);
            assert!(region.contains_rect(card.response.rect));
            rects.set((card.response.rect, popup));
        });
        ppp = out.pixels_per_point;
    }
    assert_eq!(ppp, 1.5);
    let (card, popup) = rects.get();
    assert!((card.width() - m.card_width).abs() < 0.5, "{card:?}");
    assert!((popup.width() - m.card_width).abs() < 0.5, "{popup:?}");
}
