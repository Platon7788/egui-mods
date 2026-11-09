//! Рамка `Host`, положение относительно рамки, закрепление и открепление
//! (Task 11b, спека §6.1).
//!
//! Фикстура: экран 800 × 600, HUD `Size::Fixed(240)` с `movable(true)`;
//! хаб в центре квадрата, тяга начинается в центре (смещение захвата
//! нулевое). Призраки якорей узнаются по цвету контура: обычный —
//! `LINE × 0.35`, ближайший в пределах порога — `HOT` (`focus_ring`; у HUD
//! `Focus::Off`, своего контура фокуса панель не рисует).

use std::cell::{Cell, RefCell};
use std::time::Duration;

use egui::{
    Color32, Event, Id, Key, KeyboardShortcut, LayerId, Modifiers, Order, Pos2, Rect, Shape, Ui,
    Vec2, Visuals, pos2, vec2,
};
use egui_radial::pin::{self, Anchor, Anchors, Host, Pinning, Placement};
use egui_radial::{Node, Orbit, Radial, RadialEvent, RadialOutput, RadialState, RadialStyle, Size};
use egui_test_rig::{FrameOutput, Rig, ev};

const M: Modifiers = Modifiers::NONE;
const D: f32 = 240.0;
const MARGIN: f32 = pin::DEFAULT_MARGIN;
const C: Pos2 = Pos2::new(400.0, 300.0);
const LINE: Color32 = Color32::from_rgb(90, 91, 92);
const HOT: Color32 = Color32::from_rgb(201, 202, 203);

fn screen() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))
}

fn rig() -> Rig {
    Rig::new([800.0, 600.0]).warmed_up()
}

fn style() -> RadialStyle {
    let mut s = RadialStyle::from_visuals(&Visuals::dark());
    s.line = LINE;
    s.focus_ring = HOT;
    s
}

fn radial() -> Radial<'static, u32> {
    Radial::new()
        .node(Node::new("Один", 1))
        .node(Node::new("Два", 2))
        .node(Node::new("Три", 3))
        .node(Node::new("Четыре", 4))
}

#[derive(Default)]
struct Seen {
    events: Vec<RadialEvent<u32>>,
    used_rect: Option<Rect>,
    layer: Option<LayerId>,
    pointer_over: bool,
}

impl Seen {
    fn take(&mut self, out: RadialOutput<u32>) {
        self.events.extend(out.events);
        self.used_rect = Some(out.used_rect);
        self.layer = out.layer;
        self.pointer_over = out.pointer_over;
    }
}

/// Один HUD: состояние, рамка (меняется между кадрами), что видели.
struct Fx {
    id: Id,
    st: RefCell<RadialState>,
    seen: RefCell<Seen>,
    host: Cell<Host>,
    /// Вкладка показана (иначе `show_hud` не вызывается).
    shown: Cell<bool>,
}

impl Fx {
    fn new(name: &str, host: Host) -> Self {
        Self {
            id: Id::unique(name),
            st: RefCell::default(),
            seen: RefCell::default(),
            host: Cell::new(host),
            shown: Cell::new(true),
        }
    }

    fn center(&self) -> Pos2 {
        self.seen.borrow().used_rect.expect("кадр был").center()
    }

    fn events(&self) -> Vec<RadialEvent<u32>> {
        self.seen.borrow().events.clone()
    }

    fn clear(&self) {
        self.seen.borrow_mut().events.clear();
    }

    fn show(&self, ctx: &egui::Context, cfg: &dyn Fn(Orbit<'static>) -> Orbit<'static>) {
        if !self.shown.get() {
            return;
        }
        let o = Orbit::new("hud")
            .style(style())
            .size(Size::Fixed(D))
            .movable(true)
            .host(self.host.get());
        let out = cfg(o).show_hud(ctx, self.id, &radial(), &mut self.st.borrow_mut());
        self.seen.borrow_mut().take(out);
    }
}

fn snap(o: Orbit<'static>) -> Orbit<'static> {
    o.pinning(Pinning::snap())
}

fn scene<'a>(
    fxs: &'a [&'a Fx],
    cfg: impl Fn(Orbit<'static>) -> Orbit<'static> + 'a,
) -> impl FnMut(&mut Ui) + 'a {
    move |ui: &mut Ui| {
        let ctx = ui.ctx().clone();
        for fx in fxs {
            fx.show(&ctx, &cfg);
        }
    }
}

/// Призраки кадра: центры (округлённые) и «горячий» ли.
fn ghosts(out: &FrameOutput) -> Vec<(Pos2, bool)> {
    let cold = LINE.gamma_multiply(0.35);
    let mut v: Vec<(Pos2, bool)> = Vec::new();
    for s in out.flat() {
        if let Shape::Circle(c) = s
            && c.fill == Color32::TRANSPARENT
            && (c.stroke.color == cold || c.stroke.color == HOT)
        {
            let p = pos2(c.center.x.round(), c.center.y.round());
            let hot = c.stroke.color == HOT;
            if !v.iter().any(|(q, _)| *q == p) {
                v.push((p, hot));
            }
        }
    }
    v
}

fn hot_ghosts(out: &FrameOutput) -> Vec<Pos2> {
    ghosts(out)
        .into_iter()
        .filter(|(_, h)| *h)
        .map(|(p, _)| p)
        .collect()
}

fn mv(rig: &Rig, p: Pos2, f: &mut impl FnMut(&mut Ui)) -> FrameOutput {
    rig.frame(vec![Event::PointerMoved(p)], f)
}

fn close(a: Pos2, b: Pos2) -> bool {
    a.distance(b) < 1e-3
}

fn anchor_c(a: Anchor, host: Rect) -> Pos2 {
    pin::anchor_point(a, host, D, MARGIN)
}

fn count<F: Fn(&RadialEvent<u32>) -> bool>(ev: &[RadialEvent<u32>], f: F) -> usize {
    ev.iter().filter(|e| f(e)).count()
}

fn tab_a() -> Rect {
    Rect::from_min_max(pos2(100.0, 100.0), pos2(700.0, 500.0))
}

/// Тяга от центра панели в `to` с отпусканием (шагами).
fn drag_to(rig: &Rig, from: Pos2, to: Pos2, f: &mut impl FnMut(&mut Ui)) -> FrameOutput {
    rig.drag(from, to, 6, M, f)
}

// ---------------------------------------------------------------------------

#[test]
fn placement_survives_host_resize_floating_and_pinned() {
    let rig = rig();
    let fx = Fx::new("t", Host::Rect(tab_a()));
    fx.st.borrow_mut().placement = Some(Placement::Floating {
        frac: vec2(0.25, 0.75),
        offset: Vec2::ZERO,
    });
    let fxs = [&fx];
    let mut f = scene(&fxs, |o| o);
    rig.settle(2, &mut f);
    // Ход 600 − 240 = 360 и 400 − 240 = 160.
    assert!(close(
        fx.center(),
        pos2(100.0 + 120.0 + 90.0, 100.0 + 120.0 + 120.0)
    ));
    let saved = fx.st.borrow().placement;

    // Рамка уменьшилась: доля хода та же, квадрат в рамке, состояние не тронуто.
    let small = Rect::from_min_max(pos2(100.0, 100.0), pos2(500.0, 400.0));
    fx.host.set(Host::Rect(small));
    let out = rig.settle(2, &mut f);
    assert!(
        close(fx.center(), pos2(220.0 + 40.0, 220.0 + 45.0)),
        "{:?}",
        fx.center()
    );
    assert!(small.contains_rect(fx.seen.borrow().used_rect.unwrap()));
    assert_eq!(fx.st.borrow().placement, saved);
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "изменение рамки — не анимация"
    );

    // Тяга в большой рамке, затем изменение размера: доля сохраняется.
    fx.host.set(Host::Rect(tab_a()));
    rig.settle(2, &mut f);
    let start = fx.center();
    drag_to(&rig, start, pos2(560.0, 200.0), &mut f);
    let Some(Placement::Floating { frac, .. }) = fx.st.borrow().placement else {
        panic!("свободная");
    };
    assert!(
        close(fx.center(), pos2(560.0, 220.0)),
        "прижата к верху рамки"
    );
    fx.host.set(Host::Rect(small));
    rig.settle(2, &mut f);
    let want = pos2(220.0 + frac.x * 160.0, 220.0 + frac.y * 60.0);
    assert!(close(fx.center(), want), "{:?} {want:?}", fx.center());

    // Закреплённая: прижата к своему углу при любом размере.
    fx.st.borrow_mut().placement = Some(Placement::Pinned {
        anchor: Anchor::BottomRight,
        margin: MARGIN,
    });
    for host in [tab_a(), small, screen()] {
        fx.host.set(Host::Rect(host));
        rig.settle(2, &mut f);
        let want = host.max - Vec2::splat(MARGIN + D * 0.5);
        assert!(close(fx.center(), want), "{host:?}: {:?}", fx.center());
    }
}

#[test]
fn pinned_follows_host_edges_when_host_changes() {
    let rig = rig();
    let fx = Fx::new("t", Host::Rect(tab_a()));
    let fxs = [&fx];
    let mut f = scene(&fxs, snap);
    rig.settle(2, &mut f);
    // Закрепить тягой у левого верхнего угла.
    let tl = anchor_c(Anchor::TopLeft, tab_a());
    drag_to(&rig, fx.center(), tl + vec2(8.0, 6.0), &mut f);
    assert_eq!(
        fx.st.borrow().placement,
        Some(Placement::Pinned {
            anchor: Anchor::TopLeft,
            margin: MARGIN
        })
    );
    for host in [
        Rect::from_min_max(pos2(50.0, 40.0), pos2(400.0, 420.0)),
        Rect::from_min_max(pos2(300.0, 200.0), pos2(790.0, 590.0)),
        Rect::from_min_max(pos2(0.0, 0.0), pos2(260.0, 300.0)),
        tab_a(),
    ] {
        fx.host.set(Host::Rect(host));
        rig.settle(2, &mut f);
        let want = host.min
            + Vec2::splat(D * 0.5)
            + vec2(
                MARGIN.min((host.width() - D) * 0.5),
                MARGIN.min((host.height() - D) * 0.5),
            );
        assert!(
            close(fx.center(), want),
            "{host:?}: {:?} {want:?}",
            fx.center()
        );
        assert!(host.contains_rect(fx.seen.borrow().used_rect.unwrap()));
    }
    assert!(
        fx.events()
            .iter()
            .all(|e| !matches!(e, RadialEvent::Unpinned)),
        "рамка двигалась — открепления нет"
    );
}

#[test]
fn drag_shows_ghost_anchors_and_snaps_within_threshold() {
    let rig = rig();
    let fx = Fx::new("s", Host::Screen);
    let fxs = [&fx];
    let mut f = scene(&fxs, snap);
    let rest = rig.settle(2, &mut f);
    assert!(ghosts(&rest).is_empty(), "в покое призраков нет");
    assert_eq!(fx.center(), C);

    rig.frame(ev::press(C, M), &mut f);
    let far = pos2(300.0, 250.0);
    let out = mv(&rig, far, &mut f);
    let g = ghosts(&out);
    assert_eq!(g.len(), 9, "{g:?}");
    for a in Anchor::ALL {
        let p = anchor_c(a, screen());
        assert!(
            g.iter().any(|(q, _)| q.distance(p) < 1.0),
            "призрак у {a:?}"
        );
    }
    assert!(
        hot_ghosts(&out).is_empty(),
        "далеко от якорей — без подсветки"
    );
    assert_eq!(fx.center(), far, "свободно под указателем");

    // В пределах порога (18 < 28) — магнит к углу и подсветка.
    let tl = anchor_c(Anchor::TopLeft, screen());
    let out = mv(&rig, tl + vec2(15.0, 10.0), &mut f);
    assert_eq!(fx.center(), tl, "прилипла к якорю");
    assert_eq!(hot_ghosts(&out), vec![tl]);

    // Дальше порога (36 > 28) — снова свободно.
    let p = tl + vec2(30.0, 20.0);
    let out = mv(&rig, p, &mut f);
    assert_eq!(fx.center(), p);
    assert!(hot_ghosts(&out).is_empty());
    let out = rig.frame(ev::release(p, M), &mut f);
    assert!(ghosts(&out).is_empty(), "после отпускания призраков нет");

    // Только углы.
    let fx = Fx::new("c", Host::Screen);
    let fxs = [&fx];
    let mut f = scene(&fxs, |o| {
        o.pinning(Pinning::Snap {
            threshold: 28.0,
            unpin_distance: 40.0,
            margin: MARGIN,
            anchors: Anchors::Corners,
        })
    });
    rig.settle(2, &mut f);
    rig.frame(ev::press(C, M), &mut f);
    let out = mv(&rig, far, &mut f);
    assert_eq!(ghosts(&out).len(), 4);
    // Центр не разрешён — у центра нет магнита.
    let out = mv(&rig, C + vec2(10.0, 0.0), &mut f);
    assert_eq!(fx.center(), C + vec2(10.0, 0.0));
    assert!(hot_ghosts(&out).is_empty());
    rig.frame(ev::release(C + vec2(10.0, 0.0), M), &mut f);
}

#[test]
fn release_near_anchor_emits_pinned_and_state_is_pinned() {
    let rig = rig();
    let fx = Fx::new("s", Host::Screen);
    let fxs = [&fx];
    let mut f = scene(&fxs, snap);
    rig.settle(2, &mut f);
    let tl = anchor_c(Anchor::TopLeft, screen());
    drag_to(&rig, C, tl + vec2(8.0, -7.0), &mut f);
    let ev = fx.events();
    let moved = ev.iter().position(|e| *e == RadialEvent::Moved(tl));
    let pinned = ev
        .iter()
        .position(|e| *e == RadialEvent::Pinned(Anchor::TopLeft));
    assert!(moved.is_some() && pinned.is_some(), "{ev:?}");
    assert!(moved < pinned, "Moved, затем Pinned");
    assert_eq!(count(&ev, |e| matches!(e, RadialEvent::Pinned(_))), 1);
    assert_eq!(
        fx.st.borrow().placement,
        Some(Placement::Pinned {
            anchor: Anchor::TopLeft,
            margin: MARGIN
        })
    );
    let out = rig.settle(2, &mut f);
    assert_eq!(fx.center(), tl);
    assert_eq!(out.repaint_delay(), Duration::MAX);

    // Отпускание вдали от якорей — свободная, без `Pinned`.
    fx.clear();
    let p = pos2(300.0, 260.0);
    drag_to(&rig, tl, p, &mut f);
    let ev = fx.events();
    assert_eq!(
        count(&ev, |e| matches!(e, RadialEvent::Pinned(_))),
        0,
        "{ev:?}"
    );
    assert!(ev.contains(&RadialEvent::Moved(p)));
    assert!(matches!(
        fx.st.borrow().placement,
        Some(Placement::Floating { .. })
    ));
}

#[test]
fn drag_beyond_unpin_distance_emits_unpinned_and_goes_floating() {
    let rig = rig();
    let fx = Fx::new("s", Host::Screen);
    fx.st.borrow_mut().placement = Some(Placement::Pinned {
        anchor: Anchor::BottomRight,
        margin: MARGIN,
    });
    let fxs = [&fx];
    let mut f = scene(&fxs, snap);
    rig.settle(2, &mut f);
    let br = anchor_c(Anchor::BottomRight, screen());
    assert_eq!(fx.center(), br);

    // Короткая тяга в пределах открепления — стоит у якоря, событий нет.
    drag_to(&rig, br, br - vec2(30.0, 0.0), &mut f);
    assert_eq!(fx.center(), br);
    assert!(fx.events().is_empty(), "{:?}", fx.events());
    assert_eq!(
        fx.st.borrow().placement.and_then(Placement::pinned),
        Some(Anchor::BottomRight)
    );

    rig.frame(ev::press(br, M), &mut f);
    let out = mv(&rig, br - vec2(30.0, 0.0), &mut f);
    assert_eq!(fx.center(), br, "в пределах 40 — у якоря");
    assert_eq!(hot_ghosts(&out), vec![br], "свой якорь подсвечен");
    assert!(fx.events().is_empty());
    let p = br - vec2(50.0, 0.0);
    mv(&rig, p, &mut f);
    assert_eq!(fx.events(), vec![RadialEvent::Unpinned], "в кадре тяги");
    assert_eq!(fx.center(), p, "дальше — под указателем");
    assert!(matches!(
        fx.st.borrow().placement,
        Some(Placement::Floating { .. })
    ));
    let q = br - vec2(120.0, 30.0);
    mv(&rig, q, &mut f);
    rig.frame(ev::release(q, M), &mut f);
    let ev = fx.events();
    assert_eq!(count(&ev, |e| *e == RadialEvent::Unpinned), 1, "{ev:?}");
    assert_eq!(count(&ev, |e| matches!(e, RadialEvent::Pinned(_))), 0);
    assert!(ev.contains(&RadialEvent::Moved(q)));
    assert!(matches!(
        fx.st.borrow().placement,
        Some(Placement::Floating { .. })
    ));
}

#[test]
fn host_rect_clips_panel_and_clamps_drag() {
    let rig = rig();
    let host = Rect::from_min_max(pos2(100.0, 100.0), pos2(500.0, 400.0));
    let fx = Fx::new("t", Host::Rect(host));
    let fxs = [&fx];
    let mut f = scene(&fxs, |o| o);
    let out = rig.settle(2, &mut f);
    assert_eq!(fx.center(), host.center());
    let clips = out.clip_rects();
    assert!(!clips.is_empty());
    for c in &clips {
        assert!(host.contains_rect(*c), "обрезка {c:?} в рамке");
    }
    // Тяга за рамку — прижата к рамке; `Moved` в координатах рамки.
    let out = drag_to(&rig, host.center(), pos2(790.0, 590.0), &mut f);
    assert_eq!(fx.center(), pos2(380.0, 280.0));
    assert!(
        fx.events()
            .contains(&RadialEvent::Moved(pos2(280.0, 180.0)))
    );
    for c in out.clip_rects() {
        assert!(host.contains_rect(c));
    }

    // Панель больше рамки — по центру и обрезана рамкой.
    let fx = Fx::new("big", Host::Rect(host));
    let fxs = [&fx];
    let mut f = scene(&fxs, |o| o.size(Size::Fixed(480.0)));
    let out = rig.settle(2, &mut f);
    assert_eq!(fx.center(), host.center());
    for (clip, _) in out.flat_clipped() {
        assert!(host.contains_rect(clip), "{clip:?}");
    }
}

#[test]
fn hidden_parent_keeps_state_when_not_called() {
    let rig = rig();
    let fx = Fx::new("t", Host::Rect(tab_a()));
    let fxs = [&fx];
    let mut f = scene(&fxs, snap);
    rig.settle(2, &mut f);
    let tl = anchor_c(Anchor::TopLeft, tab_a());
    drag_to(&rig, fx.center(), tl + vec2(5.0, 5.0), &mut f);
    let saved = fx.st.borrow().clone();
    assert_eq!(
        saved.placement.and_then(Placement::pinned),
        Some(Anchor::TopLeft)
    );

    fx.shown.set(false);
    fx.clear();
    for i in 0..5 {
        let out = rig.frame(vec![], &mut f);
        assert!(out.flat().is_empty(), "скрыта — ничего не рисуется");
        if i > 0 {
            assert_eq!(out.repaint_delay(), Duration::MAX, "кадр {i}");
        }
    }
    // Вкладка скрыта, рамка изменилась.
    fx.host.set(Host::Rect(screen()));
    assert_eq!(*fx.st.borrow(), saved);
    fx.shown.set(true);
    rig.settle(2, &mut f);
    assert_eq!(fx.center(), anchor_c(Anchor::TopLeft, screen()));
    assert!(fx.events().is_empty());
}

#[test]
fn two_tabs_two_placements_independent() {
    let rig = rig();
    let a = Fx::new("tab-a", Host::Rect(tab_a()));
    let b = Fx::new("tab-b", Host::Rect(tab_a()));
    b.shown.set(false);
    let fxs = [&a, &b];
    let mut f = scene(&fxs, snap);
    rig.settle(2, &mut f);
    let tl = anchor_c(Anchor::TopLeft, tab_a());
    drag_to(&rig, a.center(), tl, &mut f);
    assert_eq!(
        a.st.borrow().placement.and_then(Placement::pinned),
        Some(Anchor::TopLeft)
    );

    // Переключение на B: своё начальное положение, своё закрепление.
    a.shown.set(false);
    b.shown.set(true);
    rig.settle(2, &mut f);
    assert_eq!(b.center(), tab_a().center());
    assert_eq!(b.st.borrow().placement, None);
    let br = anchor_c(Anchor::BottomRight, tab_a());
    drag_to(&rig, b.center(), br, &mut f);
    assert_eq!(
        b.st.borrow().placement.and_then(Placement::pinned),
        Some(Anchor::BottomRight)
    );
    assert!(
        a.events()
            .iter()
            .all(|e| !matches!(e, RadialEvent::Pinned(Anchor::BottomRight)))
    );

    // Обратно на A: на месте.
    b.shown.set(false);
    a.shown.set(true);
    rig.settle(2, &mut f);
    assert_eq!(a.center(), tl);
    assert_eq!(
        a.st.borrow().placement.and_then(Placement::pinned),
        Some(Anchor::TopLeft)
    );
    assert_ne!(a.seen.borrow().layer, b.seen.borrow().layer, "свои слои");
}

#[test]
fn pinning_off_by_default_no_ghosts_no_events() {
    let rig = rig();
    let fx = Fx::new("s", Host::Screen);
    let fxs = [&fx];
    let mut f = scene(&fxs, |o| o);
    rig.settle(2, &mut f);
    let tl = anchor_c(Anchor::TopLeft, screen());
    let p = tl + vec2(8.0, 6.0);
    rig.frame(ev::press(C, M), &mut f);
    for i in 1..=4 {
        let out = mv(&rig, C + (p - C) * (i as f32 / 4.0), &mut f);
        assert!(ghosts(&out).is_empty(), "без закрепления призраков нет");
    }
    assert_eq!(fx.center(), p, "без магнита");
    rig.frame(ev::release(p, M), &mut f);
    assert_eq!(fx.events(), vec![RadialEvent::Moved(p)]);
    assert!(matches!(
        fx.st.borrow().placement,
        Some(Placement::Floating { .. })
    ));

    // Без `movable` закрепление ничего не делает.
    let fx = Fx::new("m", Host::Screen);
    let fxs = [&fx];
    let mut f = scene(&fxs, |o| snap(o).movable(false));
    rig.settle(2, &mut f);
    rig.frame(ev::press(C, M), &mut f);
    let out = mv(&rig, p, &mut f);
    assert!(ghosts(&out).is_empty());
    rig.frame(ev::release(p, M), &mut f);
    assert_eq!(fx.center(), C);
    assert!(fx.events().is_empty());
    assert_eq!(fx.st.borrow().placement, None);
}

// ---------------------------------------------------------------------------
// Чистая математика: оракул.

/// Простой генератор (детерминированный).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 40) as f32) / ((1u64 << 24) as f32)
    }
}

/// Оракул прижима: квадрат `d` в обычной (конечной, неотрицательной) рамке.
fn oracle_clamp(c: Pos2, d: f32, h: Rect) -> Pos2 {
    let ax = |v: f32, lo: f32, hi: f32| {
        if hi - lo < d {
            (lo + hi) / 2.0
        } else {
            v.max(lo + d / 2.0).min(hi - d / 2.0)
        }
    };
    pos2(ax(c.x, h.min.x, h.max.x), ax(c.y, h.min.y, h.max.y))
}

fn finite(p: Pos2) -> bool {
    p.x.is_finite() && p.y.is_finite()
}

#[test]
fn pin_math_oracle_roundtrip_with_degenerate_hosts() {
    let mut rng = Lcg(7);
    // Обычные рамки: оракул и туда-обратно.
    for _ in 0..500 {
        let x0 = rng.next() * 500.0 - 100.0;
        let y0 = rng.next() * 500.0 - 100.0;
        let h = Rect::from_min_size(pos2(x0, y0), vec2(rng.next() * 900.0, rng.next() * 700.0));
        let d = rng.next() * 400.0;
        let c = pos2(rng.next() * 1400.0 - 300.0, rng.next() * 1200.0 - 300.0);
        let want = oracle_clamp(c, d, h);
        let got = pin::clamp_to_host(c, d, h);
        assert!(got.distance(want) < 1e-3, "{c:?} {d} {h:?}");
        let back = pin::to_abs(pin::to_rel(c, h, d), h, d);
        assert!(
            back.distance(want) < 1e-2,
            "туда-обратно {c:?} {d} {h:?}: {back:?}"
        );
        // Свободная доля: центр = min + d/2 + f·ход, прижат.
        let fr = vec2(rng.next(), rng.next());
        let p = pin::to_abs(
            Placement::Floating {
                frac: fr,
                offset: Vec2::ZERO,
            },
            h,
            d,
        );
        let o = oracle_clamp(
            pos2(
                h.min.x + d / 2.0 + fr.x * (h.width() - d),
                h.min.y + d / 2.0 + fr.y * (h.height() - d),
            ),
            d,
            h,
        );
        assert!(p.distance(o) < 1e-2, "{p:?} {o:?}");
        // Якоря: в рамке, ближайший к своей точке — он сам (если точки различны).
        let pts = pin::anchor_points(h, d, MARGIN);
        for (i, a) in Anchor::ALL.into_iter().enumerate() {
            assert!(pts[i].distance(oracle_clamp(pts[i], d, h)) < 1e-3);
            let unique = pts.iter().filter(|q| q.distance(pts[i]) < 1e-3).count() == 1;
            if unique {
                assert_eq!(
                    pin::nearest_anchor(pts[i], h, d, MARGIN, &Anchor::ALL, 1.0),
                    Some(a)
                );
            }
            let pl = Placement::Pinned {
                anchor: a,
                margin: MARGIN,
            };
            assert!(pin::to_abs(pl, h, d).distance(pts[i]) < 1e-3);
        }
        // Порядок якорей по осям сохраняется.
        assert!(pts[0].x <= pts[1].x + 1e-3 && pts[1].x <= pts[2].x + 1e-3);
        assert!(pts[0].y <= pts[3].y + 1e-3 && pts[3].y <= pts[6].y + 1e-3);
    }

    // Вырожденные рамки: 0, 1 pt, огромная, NaN, отрицательный размер.
    let content = screen();
    let hosts = [
        Rect::from_min_size(pos2(100.0, 100.0), Vec2::ZERO),
        Rect::from_min_size(pos2(100.0, 100.0), Vec2::splat(1.0)),
        Rect::from_min_max(pos2(-1e30, -1e30), pos2(1e30, 1e30)),
        Rect::from_min_max(pos2(f32::NAN, 0.0), pos2(10.0, f32::INFINITY)),
        Rect::from_min_max(pos2(300.0, 300.0), pos2(100.0, 100.0)),
        Rect::EVERYTHING,
        Rect::NOTHING,
    ];
    let sizes = [0.0, 1.0, 240.0, 1e7, f32::NAN, -5.0, f32::INFINITY];
    let points = [
        C,
        pos2(f32::NAN, 1.0),
        pos2(1e30, -1e30),
        pos2(f32::INFINITY, 0.0),
    ];
    for raw in hosts {
        for host in [raw, pin::host_rect(Host::Rect(raw), content)] {
            for d in sizes {
                for c in points {
                    let p = pin::clamp_to_host(c, d, host);
                    assert!(finite(p), "{c:?} {d} {host:?}");
                    let rel = pin::to_rel(c, host, d);
                    let Placement::Floating { frac, offset } = rel else {
                        panic!()
                    };
                    assert!(frac.is_finite() && offset.is_finite());
                    let back = pin::to_abs(rel, host, d);
                    assert!(finite(back));
                    // Точность `f32` у огромной рамки (±1e6) — доли pt.
                    let sh = pin::sanitize_rect(host, Rect::ZERO);
                    let tol = 1e-2 + 1e-6 * (sh.width() + sh.height());
                    assert!(back.distance(p) < tol, "{back:?} {p:?} {host:?}");
                    assert!(finite(pin::snap_to_grid(c, d, host, 25.0)));
                    for q in pin::anchor_points(host, d, f32::NAN) {
                        assert!(finite(q));
                    }
                    let _ = pin::nearest_anchor(c, host, d, MARGIN, &Anchor::ALL, f32::INFINITY);
                }
            }
            let hr = pin::host_rect(Host::Rect(raw), content);
            assert!(hr.min.is_finite() && hr.max.is_finite());
            assert!(
                content.expand(1e-3).contains_rect(hr) || hr.size() == Vec2::ZERO,
                "{hr:?}"
            );
        }
    }
    // Мусор в положении — середина хода и нулевые добавки.
    let h = screen();
    let p = pin::to_abs(
        Placement::Floating {
            frac: vec2(f32::NAN, f32::INFINITY),
            offset: vec2(f32::NAN, 1e30),
        },
        h,
        D,
    );
    assert!(finite(p) && h.contains(p), "{p:?}");
}

// ---------------------------------------------------------------------------

/// Кадры без событий, пока egui просит перерисовку (не больше одного
/// «хвоста» за вводом); вывод последнего — уже без запроса.
fn still(rig: &Rig, f: &mut impl FnMut(&mut Ui)) -> FrameOutput {
    let mut out = rig.frame(vec![], &mut *f);
    let mut n = 0;
    while out.repaint_delay() != Duration::MAX {
        n += 1;
        assert!(n < 2, "кадры просятся дальше хвоста ввода");
        out = rig.frame(vec![], &mut *f);
    }
    out
}

#[test]
fn ghosts_request_frames_only_while_dragging() {
    let rig = rig();
    let fx = Fx::new("s", Host::Screen);
    let fxs = [&fx];
    let mut f = scene(&fxs, snap);
    let out = rig.settle(3, &mut f);
    assert_eq!(out.repaint_delay(), Duration::MAX);
    rig.frame(ev::press(C, M), &mut f);
    let out = mv(&rig, pos2(300.0, 250.0), &mut f);
    assert_eq!(ghosts(&out).len(), 9);
    // Указатель стоит: призраки рисуются, но кадров сами не просят (egui
    // после кадра с вводом сам просит один следующий — его и допускаем).
    let out = still(&rig, &mut f);
    assert_eq!(ghosts(&out).len(), 9);
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "призраки не просят кадры"
    );
    // Магнит тоже.
    let tl = anchor_c(Anchor::TopLeft, screen());
    mv(&rig, tl + vec2(5.0, 5.0), &mut f);
    let out = still(&rig, &mut f);
    assert_eq!(hot_ghosts(&out), vec![tl]);
    assert_eq!(out.repaint_delay(), Duration::MAX);
    // После отпускания — без призраков и без кадров.
    let out = rig.frame(ev::release(tl + vec2(5.0, 5.0), M), &mut f);
    assert!(ghosts(&out).is_empty());
    let mut extra = 0;
    while rig.frame(vec![], &mut f).repaint_delay() != Duration::MAX {
        extra += 1;
        assert!(extra < 3, "после отпускания кадры не просятся");
    }
    let out = rig.frame(vec![], &mut f);
    assert!(ghosts(&out).is_empty());
    assert_eq!(out.repaint_delay(), Duration::MAX);
}

#[test]
fn host_screen_is_content_rect_and_order_middle_for_tab_scope() {
    let rig = rig();
    let content = rig.ctx().content_rect();
    let s = Fx::new("screen", Host::Screen);
    let t = Fx::new("tab", Host::Rect(tab_a()));
    let o = Fx::new("tab-fg", Host::Rect(tab_a()));
    let (fs, ft) = ([&s, &t], [&o]);
    let mut f = scene(&fs, |o| o);
    let mut g = scene(&ft, |o| o.order(Order::Foreground));
    rig.frame(vec![], |ui| {
        f(ui);
        g(ui);
    });
    assert_eq!(s.center(), content.center(), "Screen — content_rect");
    assert_eq!(s.seen.borrow().layer.unwrap().order, Order::Foreground);
    assert_eq!(t.center(), tab_a().center());
    assert_eq!(
        t.seen.borrow().layer.unwrap().order,
        Order::Middle,
        "вкладка — Middle"
    );
    assert_eq!(
        o.seen.borrow().layer.unwrap().order,
        Order::Foreground,
        "order() главнее"
    );
}

#[test]
fn grid_snap_when_enabled_only() {
    let rig = rig();
    let fx = Fx::new("g", Host::Screen);
    let fxs = [&fx];
    let mut f = scene(&fxs, |o| o.pinning(Pinning::Grid { step: 50.0 }));
    rig.settle(2, &mut f);
    let p = C + vec2(37.0, 12.0);
    rig.frame(ev::press(C, M), &mut f);
    let out = mv(&rig, p, &mut f);
    // Угол (317, 192) → (300, 200).
    assert_eq!(fx.center(), pos2(420.0, 320.0));
    assert!(ghosts(&out).is_empty(), "у сетки призраков нет");
    rig.frame(ev::release(p, M), &mut f);
    assert_eq!(fx.events(), vec![RadialEvent::Moved(pos2(420.0, 320.0))]);
    assert!(matches!(
        fx.st.borrow().placement,
        Some(Placement::Floating { .. })
    ));

    // Без сетки — точно под указателем.
    let fx = Fx::new("n", Host::Screen);
    let fxs = [&fx];
    let mut f = scene(&fxs, |o| o);
    rig.settle(2, &mut f);
    drag_to(&rig, C, p, &mut f);
    assert_eq!(fx.center(), p);
}

#[test]
fn dock_request_key_is_opt_in() {
    let rig = rig();
    let key = KeyboardShortcut::new(Modifiers::CTRL, Key::D);
    let fx = Fx::new("s", Host::Screen);
    let fxs = [&fx];
    let mut f = scene(&fxs, |o| o);
    rig.settle(2, &mut f);
    rig.frame(ev::key(Key::D, Modifiers::CTRL), &mut f);
    assert!(fx.events().is_empty(), "по умолчанию нет");

    let fx = Fx::new("k", Host::Screen);
    let fxs = [&fx];
    let mut f = scene(&fxs, move |o| o.dock_request_key(Some(key)));
    rig.settle(2, &mut f);
    rig.frame(ev::key(Key::D, Modifiers::CTRL), &mut f);
    assert_eq!(fx.events(), vec![RadialEvent::DockRequested]);
    rig.frame(ev::key(Key::D, M), &mut f);
    assert_eq!(
        fx.events(),
        vec![RadialEvent::DockRequested],
        "без Ctrl — нет"
    );
}

#[cfg(feature = "serde")]
#[test]
fn placement_serde_roundtrip() {
    for p in [
        Placement::Floating {
            frac: vec2(0.25, 1.0),
            offset: vec2(-16.0, 3.5),
        },
        Placement::floating_at(Anchor::BottomRight, vec2(-12.0, -12.0)),
    ]
    .into_iter()
    .chain(Anchor::ALL.map(|anchor| Placement::Pinned {
        anchor,
        margin: 12.0,
    })) {
        let json = serde_json::to_string(&p).unwrap();
        let back: Placement = serde_json::from_str(&json).unwrap();
        assert_eq!(back, p, "{json}");
    }
    let mut s = RadialState::default();
    s.placement = Some(Placement::Pinned {
        anchor: Anchor::Left,
        margin: 4.0,
    });
    let json = serde_json::to_string(&s).unwrap();
    let back: RadialState = serde_json::from_str(&json).unwrap();
    assert_eq!(back, s);
    let old: RadialState = serde_json::from_str(r#"{"selected": 1}"#).unwrap();
    assert_eq!(old.placement, None);
}

/// Свёрнутый HUD занимает только хаб: закреплённый у угла стоит хабом в
/// углу (с отступом), свободный прижимается к рамке по хабу; раскрытие
/// возвращает положение по всему квадрату (ревью T17, п. 24).
#[test]
fn collapsed_hud_is_placed_and_clamped_by_hub_footprint() {
    // Хаб при 240 pt: 60 · 240/480 = 30 pt.
    const HUB: f32 = 30.0;
    let rig = rig();
    let fx = Fx::new("collapsed-corner", Host::Screen);
    {
        let mut st = fx.st.borrow_mut();
        st.collapsed = true;
        st.placement = Some(Placement::Pinned {
            anchor: Anchor::TopLeft,
            margin: MARGIN,
        });
    }
    let fxs = [&fx];
    let mut f = scene(&fxs, |o| o);
    let _ = rig.settle(3, &mut f);
    let want = pos2(MARGIN + HUB * 0.5, MARGIN + HUB * 0.5);
    assert!(close(fx.center(), want), "{:?} vs {want:?}", fx.center());

    // Свободный у правого нижнего края — тоже хабом в углу.
    fx.st.borrow_mut().placement = Some(Placement::floating_at(Anchor::BottomRight, Vec2::ZERO));
    let _ = rig.settle(3, &mut f);
    let want = pos2(800.0 - HUB * 0.5, 600.0 - HUB * 0.5);
    assert!(close(fx.center(), want), "{:?} vs {want:?}", fx.center());

    // Якорь у самого края прижимается по хабу, а не по квадрату.
    fx.st.borrow_mut().placement = None;
    let fx2 = Fx::new("collapsed-anchor", Host::Screen);
    fx2.st.borrow_mut().collapsed = true;
    let fxs2 = [&fx2];
    let mut f2 = scene(&fxs2, |o| o.anchor(pos2(3.0, 3.0)));
    let _ = rig.settle(3, &mut f2);
    let want = pos2(HUB * 0.5, HUB * 0.5);
    assert!(close(fx2.center(), want), "{:?} vs {want:?}", fx2.center());

    // Раскрыт — тот же якорь по всему квадрату.
    fx.st.borrow_mut().placement = Some(Placement::Pinned {
        anchor: Anchor::TopLeft,
        margin: MARGIN,
    });
    fx.st.borrow_mut().collapsed = false;
    // Перелёт центра идёт `anim_secs` (0,55 с); 60 кадров по 1/60 — с запасом.
    let _ = rig.settle(60, &mut f);
    let c = fx.seen.borrow().used_rect.expect("кадр").center();
    let want = pos2(MARGIN + D * 0.5, MARGIN + D * 0.5);
    assert!(close(c, want), "{c:?} vs {want:?}");
}

/// Клик по хабу закреплённого в углу HUD: хаб не прыгает из-под указателя в
/// угол на `(d − хаб)/2`, а плавно идёт туда за `anim_secs`, затем простой;
/// раскрытие — так же обратно (приёмка T19, реальное окно).
#[test]
fn collapse_in_corner_glides_hub_without_jump() {
    const HUB: f32 = 30.0;
    let rig = rig();
    let fx = Fx::new("collapse-glide", Host::Screen);
    fx.st.borrow_mut().placement = Some(Placement::Pinned {
        anchor: Anchor::TopLeft,
        margin: MARGIN,
    });
    let fxs = [&fx];
    let mut f = scene(&fxs, |o| o);
    let _ = rig.settle(3, &mut f);
    let open = pos2(MARGIN + D * 0.5, MARGIN + D * 0.5);
    let folded = pos2(MARGIN + HUB * 0.5, MARGIN + HUB * 0.5);
    assert!(close(fx.center(), open), "{:?}", fx.center());

    for (from, to, want_collapsed) in [(open, folded, true), (folded, open, false)] {
        let _ = rig.frame(ev::click(from, M), &mut f);
        assert_eq!(fx.st.borrow().collapsed, want_collapsed);
        // Кадр клика рисует прежнее положение.
        assert!(close(fx.center(), from), "{:?} vs {from:?}", fx.center());
        let mut prev = from;
        let mut max_step = 0.0_f32;
        let mut frames = 0;
        loop {
            let out = rig.frame(Vec::new(), &mut f);
            let c = fx.center();
            max_step = max_step.max(c.distance(prev));
            prev = c;
            frames += 1;
            if out.repaint_delay() == Duration::MAX || frames > 120 {
                break;
            }
        }
        assert!(close(prev, to), "{prev:?} vs {to:?}");
        // Путь ≈ 148 pt за ≈ 33 кадра (cubic_in_out, пик скорости ×3 ≈ 13 pt
        // на кадр); без перелёта — один скачок на все 148 pt.
        assert!(max_step < 20.0, "скачок {max_step} pt");
        assert!(frames > 10 && frames <= 60, "кадров {frames}");
    }
}

// ---------------------------------------------------------------------------
// A9: форма призрака — от раскладки вида.

/// Контур призрака: центр, внешний край (радиус до внешней кромки
/// сглаживания), число вершин (0 — круг), ширина линии, «горячий».
#[derive(Clone, Copy, Debug)]
struct Outline {
    c: Pos2,
    reach: f32,
    sides: usize,
    width: f32,
}

/// Контуры призраков кадра. Круг — `CircleShape` без заливки; шестигранник —
/// замкнутый `PathShape` из шести точек без заливки. Внешний край — осевая
/// линия плюс `b/2 + f/2` (у шестигранника по описанной окружности — делить
/// на `cos 30°`).
fn ghost_outlines(out: &FrameOutput, ppp: f32) -> Vec<Outline> {
    let cold = LINE.gamma_multiply(0.35);
    let ours = |c: Color32| c == cold || c == HOT;
    let f = 1.0 / ppp;
    let cos30 = 30f32.to_radians().cos();
    let mut v = Vec::new();
    for s in out.flat() {
        match s {
            Shape::Circle(c) if c.fill == Color32::TRANSPARENT && ours(c.stroke.color) => {
                let w = c.stroke.width;
                v.push(Outline {
                    c: c.center,
                    // Штрих круга в epaint 0.37 — снаружи радиуса.
                    reach: c.radius + w + 0.5 * f,
                    sides: 0,
                    width: w,
                });
            }
            Shape::Path(p)
                if p.closed
                    && p.fill == Color32::TRANSPARENT
                    && p.points.len() == 6
                    && matches!(p.stroke.color, egui::epaint::ColorMode::Solid(col) if ours(col)) =>
            {
                let c = (p.points.iter().fold(Vec2::ZERO, |a, q| a + q.to_vec2()) / 6.0).to_pos2();
                let r = p.points.iter().map(|q| q.distance(c)).fold(0.0, f32::max);
                let w = p.stroke.width;
                v.push(Outline {
                    c,
                    reach: r + 0.5 * (w + f) / cos30,
                    sides: 6,
                    width: w,
                });
            }
            _ => {}
        }
    }
    v
}

/// Апофема шестигранника «гранью вверх», описанного около 12 нарисованных
/// клеток `HexOrbit` (`ring(2)`, сторона клетки `s`): `max(n·c) + s_d` по
/// нормалям 30° + 60°·k (у клетки «острием вверх» это направления вершин).
fn hexorbit_envelope_apothem(s: f32) -> f32 {
    let sd = s * 0.93;
    let sq3 = 3f32.sqrt();
    let cells = [
        (1, -2),
        (2, -2),
        (2, -1),
        (2, 0),
        (1, 1),
        (0, 2),
        (-1, 2),
        (-2, 2),
        (-2, 1),
        (-2, 0),
        (-1, -1),
        (0, -2),
    ];
    let mut apo: f32 = 0.0;
    for k in 0..6 {
        let a = (30.0 + 60.0 * k as f32).to_radians();
        let n = vec2(a.cos(), a.sin());
        for &(q, r) in &cells {
            let (q, r) = (q as f32, r as f32);
            let c = vec2(s * sq3 * (q + r * 0.5), 1.5 * s * r);
            apo = apo.max(n.dot(c) + sd);
        }
    }
    apo
}

/// Призрак повторяет хаб и занятое вида (A9): `Orbit` — круг хаба (в
/// раскрытом — и внешний круг), `HexOrbit` — шестигранник нарисованной
/// карточки (0,93 клетки) «острием вверх», в раскрытом — внешний
/// шестигранник «гранью вверх», описанный около 12 нарисованных клеток.
/// Контур — 1 физический пиксель, внешняя кромка сглаживания — ровно край
/// формы; призраки у всех девяти якорей по занятому (свёрнутая — хаб), в
/// экране и в уменьшенной рамке.
#[test]
fn ghost_outline_follows_view_hub_and_footprint() {
    use egui_radial::HexOrbit;
    let cos30 = 30f32.to_radians().cos();
    let small = Rect::from_min_max(pos2(150.0, 120.0), pos2(650.0, 520.0));
    let cases = [
        (1.0, Host::Screen),
        (2.0, Host::Screen),
        (1.5, Host::Rect(small)),
    ];
    for hex in [false, true] {
        for collapsed in [true, false] {
            for (ppp, host) in cases {
                let case = format!("hex={hex} collapsed={collapsed} ppp={ppp} {host:?}");
                let rig = rig();
                rig.ctx().set_pixels_per_point(ppp);
                let host_rect = pin::host_rect(host, screen());
                let st = RefCell::new(RadialState::default());
                st.borrow_mut().collapsed = collapsed;
                let used = Cell::new(Rect::NOTHING);
                let start = host_rect.center();
                let mut f = |ui: &mut Ui| {
                    let ctx = ui.ctx().clone();
                    let st = &mut st.borrow_mut();
                    let id = Id::unique("ghost-hud");
                    let out = if hex {
                        HexOrbit::new("g")
                            .style(style())
                            .size(Size::Fixed(D))
                            .anchor(start)
                            .host(host)
                            .movable(true)
                            .pinning(Pinning::snap())
                            .animate(false)
                            .show_hud(&ctx, id, &radial(), st)
                    } else {
                        Orbit::new("g")
                            .style(style())
                            .size(Size::Fixed(D))
                            .anchor(start)
                            .host(host)
                            .movable(true)
                            .pinning(Pinning::snap())
                            .animate(false)
                            .show_hud(&ctx, id, &radial(), st)
                    };
                    used.set(out.used_rect);
                };
                rig.settle(3, &mut f);
                // Занятое: свёрнутая — хаб вида, раскрытая — квадрат.
                let fd = used.get().size().max_elem();
                let c0 = used.get().center();
                rig.frame(ev::press(c0, M), &mut f);
                let _ = mv(&rig, c0 + vec2(-40.0, -30.0), &mut f);
                let out = mv(&rig, c0 + vec2(-41.0, -30.0), &mut f);
                let g = ghost_outlines(&out, ppp);
                rig.frame(ev::release(c0 + vec2(-41.0, -30.0), M), &mut f);

                let per = if collapsed { 1 } else { 2 };
                assert_eq!(g.len(), 9 * per, "{case}: только призраки якорей: {g:?}");
                for &a in Anchor::ALL.iter() {
                    let w = pin::anchor_point(a, host_rect, fd, MARGIN);
                    let at: Vec<Outline> = g
                        .iter()
                        .copied()
                        .filter(|o| o.c.distance(w) < 0.01)
                        .collect();
                    assert_eq!(at.len(), per, "{case}: призрак у {a:?} {w:?}: {g:?}");
                    for o in &at {
                        assert!((o.width - 1.0 / ppp).abs() < 1e-4, "{case}: 1 px: {o:?}");
                        assert_eq!(o.sides, if hex { 6 } else { 0 }, "{case}: форма: {o:?}");
                        assert!(o.reach <= fd * 0.5 + 0.01, "{case}: в занятом: {o:?}");
                    }
                    let hub = at.iter().map(|o| o.reach).fold(f32::INFINITY, f32::min);
                    if collapsed {
                        // Свёрнутая: занятое — хаб; у карточки — высота 2·s.
                        let want = if hex { 0.5 * fd * 0.93 } else { 0.5 * fd };
                        assert!((hub - want).abs() < 0.01, "{case}: хаб {hub} ≠ {want}");
                    }
                    if !collapsed && hex {
                        let outer = at.iter().map(|o| o.reach).fold(0.0, f32::max);
                        let s = hub / 0.93 / 1.75;
                        let want = hexorbit_envelope_apothem(s) / cos30;
                        assert!(
                            (outer - want).abs() < 0.05,
                            "{case}: внешний {outer} ≠ {want}"
                        );
                        // «Гранью вверх»: вершина строго справа от центра.
                        let right = out.flat().into_iter().any(|s| match s {
                            Shape::Path(p) => p.points.iter().any(|q| {
                                (q.y - w.y).abs() < 1e-3 && (q.x - w.x - (outer - 0.5)).abs() < 1.5
                            }),
                            _ => false,
                        });
                        assert!(right, "{case}: вершина внешнего справа");
                    }
                }
            }
        }
    }
}

/// Веер в HUD (R-F5, R-F6): положение — хаб. Закреплённый у угла остаётся у
/// угла своей ориентацией при любом размере рамки; свободный держит долю
/// хода хаба (мера — хаб 52 pt) и разворачивается по хабу.
#[test]
fn fan_hud_hub_placement_follows_host() {
    use egui_radial::{Corner, Fan};
    const SIDE: f32 = 303.961_3;
    const INSET: f32 = 38.0;
    let rig = rig();
    let host = Cell::new(tab_a());
    let st = RefCell::new(RadialState::default());
    let used = Cell::new(Rect::NOTHING);
    let events = RefCell::new(Vec::new());
    let mut f = |ui: &mut Ui| {
        let ctx = ui.ctx().clone();
        let out = Fan::new("fan")
            .style(style())
            .size(Size::Fixed(480.0))
            .corner(Corner::BottomRight)
            .host(Host::Rect(host.get()))
            .movable(true)
            .pinning(Pinning::snap())
            .animate(false)
            .show_hud(&ctx, Id::unique("fan-pin"), &radial(), &mut st.borrow_mut());
        used.set(out.used_rect);
        events.borrow_mut().extend(out.events);
    };
    // Ориентация нарисованного и ввода: клик в центр ячейки 0 из 4 (клин
    // 22,5°, середина хорд 169) у хаба `hub` в четверти `(sx, sy)` — действие 1.
    fn cell0(
        rig: &Rig,
        f: &mut impl FnMut(&mut Ui),
        events: &RefCell<Vec<RadialEvent<u32>>>,
        (hub, sx, sy): (Pos2, f32, f32),
    ) {
        let a = 11.25_f32.to_radians();
        let p = hub + vec2(sx * a.cos(), sy * a.sin()) * 169.0;
        rig.frame(vec![Event::PointerMoved(p)], &mut *f);
        events.borrow_mut().clear();
        rig.frame(ev::click(p, M), &mut *f);
        rig.frame(vec![], &mut *f);
        let ev = std::mem::take(&mut *events.borrow_mut());
        assert!(
            ev.contains(&RadialEvent::Action(1)),
            "{hub:?} ({sx}, {sy}): {ev:?}"
        );
    }
    // Хаб угла `(sx, sy)` квадрата.
    let hub_at = |r: Rect, sx: f32, sy: f32| {
        pos2(
            if sx > 0.0 {
                r.left() + INSET
            } else {
                r.right() - INSET
            },
            if sy > 0.0 {
                r.top() + INSET
            } else {
                r.bottom() - INSET
            },
        )
    };
    st.borrow_mut().placement = Some(Placement::Pinned {
        anchor: Anchor::TopLeft,
        margin: MARGIN,
    });
    let small = Rect::from_min_max(pos2(100.0, 100.0), pos2(500.0, 450.0));
    for h in [tab_a(), small, screen()] {
        host.set(h);
        rig.settle(2, &mut f);
        let u = used.get();
        assert!((u.width() - SIDE).abs() < 0.01, "{u:?}");
        let want = h.min + Vec2::splat(MARGIN + INSET);
        assert!(close(hub_at(u, 1.0, 1.0), want), "{h:?}: {u:?}");
        cell0(&rig, &mut f, &events, (want, 1.0, 1.0));
    }
    // Свободный хаб в правой нижней четверти — веер раскрыт к центру.
    host.set(tab_a());
    st.borrow_mut().placement = Some(Placement::Floating {
        frac: vec2(0.9, 0.8),
        offset: Vec2::ZERO,
    });
    for h in [tab_a(), screen()] {
        host.set(h);
        rig.settle(2, &mut f);
        let want = pin::to_abs(st.borrow().placement.unwrap(), h, 52.0);
        let u = used.get();
        assert!(
            hub_at(u, -1.0, -1.0).distance(want) < 0.01,
            "{h:?}: {u:?} {want:?}"
        );
        assert!(h.contains_rect(u));
        cell0(&rig, &mut f, &events, (want, -1.0, -1.0));
    }
}

/// Меши, целиком из цветов призрака (обычный или «горячий») и прозрачной
/// растушёвки: контуры призраков полосой в меш.
fn ghost_meshes(out: &FrameOutput) -> Vec<Vec<Pos2>> {
    let cold = LINE.gamma_multiply(0.35);
    let ours = |c: Color32| c == cold || c == HOT;
    out.flat()
        .into_iter()
        .filter_map(|s| match s {
            Shape::Mesh(m)
                if m.vertices.iter().any(|v| ours(v.color))
                    && m.vertices
                        .iter()
                        .all(|v| v.color == Color32::TRANSPARENT || ours(v.color)) =>
            {
                Some(m.vertices.iter().map(|v| v.pos).collect())
            }
            _ => None,
        })
        .collect()
}

/// Колесо в HUD без подложки (A9, только прямые): призрак — восьмиугольник
/// хаба и внешний восьмиугольник `R1·k` вокруг центра якоря, без кругов; все
/// вершины призраков — в рамке и в занятом квадрате своего якоря.
#[test]
fn wheel_hud_ghost_is_octagons_inside_host() {
    use egui_radial::Wheel;
    for host in [Host::Screen, Host::Rect(tab_a())] {
        let rig = rig();
        let host_rect = pin::host_rect(host, screen());
        let st = RefCell::new(RadialState::default());
        let used = Cell::new(Rect::NOTHING);
        let start = host_rect.center();
        let mut f = |ui: &mut Ui| {
            let ctx = ui.ctx().clone();
            let out = Wheel::new("w")
                .style(style())
                .size(Size::Fixed(D))
                .plate(false)
                .anchor(start)
                .host(host)
                .movable(true)
                .pinning(Pinning::snap())
                .animate(false)
                .show_hud(
                    &ctx,
                    Id::unique("wheel-ghost"),
                    &radial(),
                    &mut st.borrow_mut(),
                );
            used.set(out.used_rect);
        };
        rig.settle(3, &mut f);
        let fd = used.get().size().max_elem();
        let c0 = used.get().center();
        rig.frame(ev::press(c0, M), &mut f);
        let _ = mv(&rig, c0 + vec2(-40.0, -30.0), &mut f);
        let out = mv(&rig, c0 + vec2(-41.0, -30.0), &mut f);
        rig.frame(ev::release(c0 + vec2(-41.0, -30.0), M), &mut f);
        let cold = LINE.gamma_multiply(0.35);
        assert!(
            !out.flat().iter().any(|s| matches!(s,
                Shape::Circle(c) if c.stroke.color == cold || c.stroke.color == HOT)),
            "{host:?}: призрак колеса — без кругов"
        );
        let g = ghost_meshes(&out);
        assert_eq!(g.len(), 9, "{host:?}: призрак у каждого якоря");
        // Масштаб колеса: квадрат 364·k.
        let k = fd / 364.0;
        let r1 = 132.0 * k;
        for &a in Anchor::ALL.iter() {
            let w = pin::anchor_point(a, host_rect, fd, MARGIN);
            let mid = |m: &Vec<Pos2>| {
                (m.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2()) / m.len() as f32).to_pos2()
            };
            let mesh = g
                .iter()
                .find(|m| mid(m).distance(w) < 0.5)
                .unwrap_or_else(|| panic!("{host:?}: нет призрака у {a:?}"));
            let far = mesh.iter().map(|p| p.distance(w)).fold(0.0, f32::max);
            // Внешний контур — восьмиугольник апофемы R1·k: вершины на
            // радиусе R1·k / cos 22,5°.
            let want = r1 / 22.5_f32.to_radians().cos();
            assert!((far - want).abs() < 0.6, "{host:?} {a:?}: {far} ≠ {want}");
            for p in mesh {
                assert!(
                    host_rect.expand(0.01).contains(*p),
                    "{host:?} {a:?}: {p:?} вне рамки"
                );
                let sq = Rect::from_center_size(w, Vec2::splat(fd)).expand(0.01);
                assert!(sq.contains(*p), "{host:?} {a:?}: {p:?} вне занятого");
            }
        }
    }
}

/// Колесо в HUD с подложкой (умолчание): призрак — контур подложки
/// (восьмиугольник апофемы `R1·k + 6` с фаской «ровный отступ»: дальние
/// точки — концы фасок) и хаб, без кругов; девять призраков, все в рамке.
/// Закреплённое у угла колесо целиком в рамке вместе с подложкой.
#[test]
fn wheel_hud_ghost_is_plate_outline_inside_host() {
    use egui_radial::Wheel;
    for host in [Host::Screen, Host::Rect(tab_a())] {
        let rig = rig();
        let host_rect = pin::host_rect(host, screen());
        let st = RefCell::new(RadialState::default());
        let used = Cell::new(Rect::NOTHING);
        let start = host_rect.center();
        let mut f = |ui: &mut Ui| {
            let ctx = ui.ctx().clone();
            let out = Wheel::new("w")
                .style(style())
                .size(Size::Fixed(D))
                .anchor(start)
                .host(host)
                .movable(true)
                .pinning(Pinning::snap())
                .animate(false)
                .show_hud(
                    &ctx,
                    Id::unique("wheel-plate-ghost"),
                    &radial(),
                    &mut st.borrow_mut(),
                );
            used.set(out.used_rect);
        };
        rig.settle(3, &mut f);
        let c0 = used.get().center();
        let k = used.get().width() / 364.0;
        rig.frame(ev::press(c0, M), &mut f);
        let _ = mv(&rig, c0 + vec2(-40.0, -30.0), &mut f);
        let out = mv(&rig, c0 + vec2(-41.0, -30.0), &mut f);
        rig.frame(ev::release(c0 + vec2(-41.0, -30.0), M), &mut f);
        let g = ghost_meshes(&out);
        assert_eq!(g.len(), 9, "{host:?}: призрак у каждого якоря");
        // Конец фаски: апофема `A`, катет `(6/sin 67,5° − 6)/cos 67,5°`.
        let a = 132.0 * k + 6.0;
        let h = 67.5_f32.to_radians();
        let leg = (6.0 / h.sin() - 6.0) / h.cos();
        let want = (a * a + (a * 22.5_f32.to_radians().tan() - leg).powi(2)).sqrt();
        for mesh in &g {
            let c = (mesh.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2()) / mesh.len() as f32)
                .to_pos2();
            let far = mesh.iter().map(|p| p.distance(c)).fold(0.0, f32::max);
            // Привязка осевых рёбер к сетке пикселей сдвигает вершины до
            // половины пикселя по каждой оси.
            assert!((far - want).abs() < 1.0, "{host:?}: {far} ≠ {want}");
            for p in mesh {
                assert!(
                    host_rect.expand(0.01).contains(*p),
                    "{host:?}: {p:?} вне рамки"
                );
            }
        }
    }
}

/// Якорь далеко за рамкой (±1e4) — панель прижата к рамке целиком у всех
/// видов, числа конечны, призраки тяги — в рамке.
#[test]
fn far_anchor_is_clamped_into_host() {
    use egui_radial::{Fan, HexOrbit, Wheel};
    let host_rect = tab_a();
    for at in [
        pos2(1e4, 1e4),
        pos2(-1e4, 300.0),
        pos2(400.0, -1e4),
        pos2(-1e4, -1e4),
    ] {
        for view in 0..4 {
            let rig = rig();
            let st = RefCell::new(RadialState::default());
            let used = Cell::new(Rect::NOTHING);
            let mut f = |ui: &mut Ui| {
                let ctx = ui.ctx().clone();
                let id = Id::unique("far");
                let host = Host::Rect(host_rect);
                let st = &mut st.borrow_mut();
                let r = radial();
                let out = match view {
                    0 => Orbit::new("o")
                        .style(style())
                        .size(Size::Fixed(D))
                        .anchor(at)
                        .host(host)
                        .movable(true)
                        .pinning(Pinning::snap())
                        .show_hud(&ctx, id, &r, st),
                    1 => HexOrbit::new("h")
                        .style(style())
                        .size(Size::Fixed(D))
                        .anchor(at)
                        .host(host)
                        .movable(true)
                        .pinning(Pinning::snap())
                        .show_hud(&ctx, id, &r, st),
                    2 => Fan::new("f")
                        .style(style())
                        .size(Size::Fixed(D))
                        .anchor(at)
                        .host(host)
                        .movable(true)
                        .pinning(Pinning::snap())
                        .show_hud(&ctx, id, &r, st),
                    _ => Wheel::new("w")
                        .style(style())
                        .size(Size::Fixed(D))
                        .anchor(at)
                        .host(host)
                        .movable(true)
                        .pinning(Pinning::snap())
                        .show_hud(&ctx, id, &r, st),
                };
                used.set(out.used_rect);
            };
            let out = rig.settle(3, &mut f);
            let u = used.get();
            assert!(u.is_finite() && u.is_positive(), "{view} {at:?}: {u:?}");
            assert!(
                host_rect.expand(0.01).contains_rect(u),
                "{view} {at:?}: {u:?}"
            );
            for s in out.flat() {
                if let Shape::Mesh(m) = s {
                    assert!(
                        m.vertices.iter().all(|v| v.pos.is_finite()),
                        "{view} {at:?}"
                    );
                }
            }
        }
    }
}

/// Колесо в HUD переносится тягой хаба и закрепляется у якоря (`Pinned`),
/// без действия сектора и без `Closed`; после — стоит у якоря.
#[test]
fn wheel_hud_moves_and_pins() {
    use egui_radial::Wheel;
    let rig = rig();
    let host = tab_a();
    let st = RefCell::new(RadialState::default());
    let used = Cell::new(Rect::NOTHING);
    let events = RefCell::new(Vec::new());
    let mut f = |ui: &mut Ui| {
        let ctx = ui.ctx().clone();
        let out = Wheel::new("w")
            .style(style())
            .size(Size::Fixed(D))
            .plate(false)
            .anchor(host.center())
            .host(Host::Rect(host))
            .movable(true)
            .pinning(Pinning::snap())
            .animate(false)
            .show_hud(
                &ctx,
                Id::unique("wheel-pin"),
                &radial(),
                &mut st.borrow_mut(),
            );
        used.set(out.used_rect);
        events.borrow_mut().extend(out.events);
    };
    rig.settle(3, &mut f);
    let fd = used.get().width();
    let c0 = used.get().center();
    let want = pin::anchor_point(Anchor::TopLeft, host, fd, MARGIN);
    events.borrow_mut().clear();
    drag_to(&rig, c0, want + vec2(6.0, 4.0), &mut f);
    rig.settle(2, &mut f);
    let evs = std::mem::take(&mut *events.borrow_mut());
    assert_eq!(
        count(&evs, |e| matches!(e, RadialEvent::Pinned(Anchor::TopLeft))),
        1,
        "{evs:?}"
    );
    assert_eq!(
        count(&evs, |e| matches!(e, RadialEvent::Action(_))),
        0,
        "{evs:?}"
    );
    assert_eq!(
        count(&evs, |e| matches!(e, RadialEvent::Closed)),
        0,
        "{evs:?}"
    );
    assert_eq!(
        st.borrow().placement,
        Some(Placement::Pinned {
            anchor: Anchor::TopLeft,
            margin: MARGIN
        })
    );
    assert!(
        used.get().center().distance(want) < 0.5,
        "{:?} ≠ {want:?}",
        used.get()
    );
    assert!(host.contains_rect(used.get()));
}
