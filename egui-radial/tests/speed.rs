//! Скорость анимаций (`RadialStyle::anim_speed`, `Orbit::animation_speed`):
//! делит времена анимаций, не трогает смысловые длительности
//! (`hold_to_confirm`), простой после анимации — `Duration::MAX`.
//!
//! Стенд с шагом часов 1/60 с: раскрытие из свёрнутой нажатием хаба,
//! считаются кадры до простоя.

use std::cell::RefCell;
use std::time::Duration;

use egui::{Modifiers, Pos2, Rect, Ui, Vec2, Visuals, vec2};
use egui_radial::{Child, Node, Orbit, Radial, RadialEvent, RadialState, RadialStyle, Size};
use egui_test_rig::{Rig, ev};

const M: Modifiers = Modifiers::NONE;
const C: Pos2 = Pos2::new(300.0, 300.0);
const DT: f64 = 1.0 / 60.0;

fn square() -> Rect {
    Rect::from_center_size(C, Vec2::splat(480.0))
}

fn radial() -> Radial<'static, u32> {
    Radial::new()
        .node(Node::container("Режим").child(Child::new("Атака", 9)))
        .node(Node::new("Два", 2).badge(egui_radial::Badge::count(1)))
        .node(Node::new("Три", 3))
        .node(Node::new("Огонь", 4).hold_to_confirm(Duration::from_millis(600)))
}

/// Как задать скорость.
#[derive(Clone, Copy)]
enum Speed {
    /// Не задавать (умолчание 1).
    Default,
    /// Полем стиля.
    Style(f32),
    /// Билдером.
    Builder(f32),
}

/// Кадров анимации раскрытия до простоя (и проверка простоя после).
fn expand_frames(speed: Speed, animate: bool) -> usize {
    let rig = Rig::new([600.0, 600.0]).dt(DT).warmed_up();
    let mut st = RadialState::default();
    st.collapsed = true;
    let state = RefCell::new(st);
    let mut f = |ui: &mut Ui| {
        let mut style = RadialStyle::from_visuals(&Visuals::dark());
        let mut o = Orbit::new("o");
        match speed {
            Speed::Default => {}
            Speed::Style(s) => style.anim_speed = s,
            Speed::Builder(s) => o = o.animation_speed(s),
        }
        let _ = o
            .style(style)
            .size(Size::Fixed(480.0))
            .animate(animate)
            .show_in(ui, square(), &radial(), &mut state.borrow_mut());
    };
    let out = rig.settle(2, &mut f);
    assert_eq!(out.repaint_delay(), Duration::MAX, "свёрнутая в покое");
    rig.frame(ev::click(C, M), &mut f);
    assert!(!state.borrow().collapsed, "раскрыта");
    let mut busy = 0;
    loop {
        let out = rig.frame(vec![], &mut f);
        if out.repaint_delay() == Duration::MAX {
            break;
        }
        busy += 1;
        assert!(busy < 2000, "анимация не кончается");
    }
    for _ in 0..3 {
        assert_eq!(
            rig.frame(vec![], &mut f).repaint_delay(),
            Duration::MAX,
            "простой после анимации"
        );
    }
    busy
}

fn ratio(a: usize, b: usize) -> f32 {
    a as f32 / b as f32
}

#[test]
fn speed_scales_expand_duration() {
    let base = expand_frames(Speed::Default, true);
    assert!(base > 30, "анимация при 1×: {base} кадров");
    for (s, want) in [(2.0, 0.5), (0.25, 4.0)] {
        for (how, n) in [
            ("стиль", expand_frames(Speed::Style(s), true)),
            ("билдер", expand_frames(Speed::Builder(s), true)),
        ] {
            let r = ratio(n, base);
            assert!(
                (r - want).abs() <= want * 0.15,
                "{how} {s}×: {n} кадров против {base} (доля {r:.2}, ждали {want})"
            );
        }
    }
}

#[test]
fn garbage_speed_falls_back_to_one() {
    let base = expand_frames(Speed::Default, true);
    for s in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0] {
        assert_eq!(expand_frames(Speed::Builder(s), true), base, "билдер {s}");
        assert_eq!(expand_frames(Speed::Style(s), true), base, "стиль {s}");
    }
}

#[test]
fn animate_false_ignores_speed() {
    for s in [0.1, 0.25, 1.0, 5.0] {
        let n = expand_frames(Speed::Builder(s), false);
        assert!(n <= 2, "animate(false) при {s}×: {n} кадров");
    }
}

/// Удержание — смысловое время: срок тот же при любой скорости.
#[test]
fn hold_duration_ignores_speed() {
    let fire = C + 124.0 * vec2(-1.0, 0.0); // узел 3 из 4 — слева
    for s in [0.25, 1.0, 5.0] {
        let rig = Rig::new([600.0, 600.0]).dt(0.05).warmed_up();
        let state = RefCell::new(RadialState::default());
        let events = RefCell::new(Vec::new());
        let mut f = |ui: &mut Ui| {
            let out = Orbit::new("o")
                .style(RadialStyle::from_visuals(&Visuals::dark()))
                .size(Size::Fixed(480.0))
                .animation_speed(s)
                .show_in(ui, square(), &radial(), &mut state.borrow_mut());
            events.borrow_mut().extend(out.events);
        };
        rig.settle(2, &mut f);
        rig.frame(ev::press(fire, M), &mut f);
        let t0 = rig.time();
        let fired = loop {
            rig.frame(vec![], &mut f);
            if events
                .borrow()
                .iter()
                .any(|e| matches!(e, RadialEvent::Action(4)))
            {
                break rig.time();
            }
            assert!(rig.time() - t0 < 1.0, "{s}×: удержание не кончилось");
        };
        let held = fired - t0;
        assert!(
            (0.6 - 1e-6..0.6 + 0.05 + 1e-6).contains(&held),
            "{s}×: удержание {held:.3} с"
        );
        rig.frame(ev::release(fire, M), &mut f);
    }
}

/// Колесо (спека §5.2): сектора — 0,45 с вместо 0,55 с у узлов, ступенька
/// 22 мс; кольца у колеса нет, и раскрытие не ждёт его 0,9 с. Восемь
/// секторов: `0,45 + 7·0,022 ≈ 0,604` с — около 36 кадров по 1/60 с.
#[test]
fn wheel_expand_takes_sector_time() {
    use egui_radial::Wheel;
    let rig = Rig::new([600.0, 600.0]).dt(DT).warmed_up();
    let mut st = RadialState::default();
    st.collapsed = true;
    let state = RefCell::new(st);
    let r = {
        let mut r = Radial::new();
        for i in 0..8u32 {
            r.push(Node::new(format!("С{i}"), i));
        }
        r
    };
    let mut f = |ui: &mut Ui| {
        let _ = Wheel::new("w")
            .style(RadialStyle::from_visuals(&Visuals::dark()))
            .size(Size::Fixed(480.0))
            .show_in(ui, square(), &r, &mut state.borrow_mut());
    };
    let out = rig.settle(2, &mut f);
    assert_eq!(out.repaint_delay(), Duration::MAX, "свёрнутое в покое");
    rig.frame(ev::click(C, M), &mut f);
    assert!(!state.borrow().collapsed, "раскрыто");
    let mut busy = 0;
    while rig.frame(vec![], &mut f).repaint_delay() != Duration::MAX {
        busy += 1;
        assert!(busy < 2000, "анимация не кончается");
    }
    let want = (0.45 + 7.0 * 0.022) * 60.0;
    assert!(
        (busy as f32 - want).abs() <= 4.0,
        "раскрытие колеса: {busy} кадров, ждали ≈ {want:.0}"
    );
}
