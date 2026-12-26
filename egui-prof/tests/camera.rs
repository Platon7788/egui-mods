//! Камера (аудит UI, этап 2): анимированный масштаб к курсору без дрейфа,
//! событийность анимации, инерция броска, мягкие границы, колесо по
//! умолчанию — масштаб, полоса кадров, миникарта-brush, гистограммы
//! «Памяти» и «Найти зону», связь с живым видом.
//!
//! Первый тест схемы колеса — доказательный тест аудита `d3` из
//! `slip.rs` с обращённым утверждением.

mod common;

use std::time::Duration;

use common::{Live, finish, frame, hover};
use egui::{CursorIcon, Event, FontId, Id, Modifiers, Pos2, pos2, vec2};
use egui_prof::{LiveView, MemoryTab, ProfConfig, ProfState, ProfTheme, ProfView, WheelMode};
use egui_test_rig::{FrameOutput, Rig, ev};
use prof_core::analysis::synth::{SynthConfig, synth_capture};
use prof_core::{Capture, TimeRange};

const MS: u64 = 1_000_000;

fn file_cfg() -> ProfConfig {
    ProfConfig {
        live: false,
        ..ProfConfig::default()
    }
}

/// Живая запись `n` кадров и её снимок.
fn recorded(n: usize) -> Capture {
    let mut live = Live::new();
    live.frames(n);
    live.cap().clone()
}

/// Окно `[a, b)` долей истории.
fn part(cap: &Capture, a: f64, b: f64) -> TimeRange {
    let len = (cap.end_ns() - cap.start_ns()) as f64;
    TimeRange::new(
        cap.start_ns() + (a * len) as u64,
        cap.start_ns() + (b * len) as u64,
    )
}

fn wheel_at(p: Pos2, dy: f32, m: Modifiers) -> Vec<Event> {
    vec![
        Event::ModifiersChanged(m),
        Event::PointerMoved(p),
        ev::wheel(vec2(0.0, dy), m),
    ]
}

/// Перетаскивание медленно (без броска): 30 кадров по 1–2 px.
fn slow_drag(
    rig: &Rig,
    from: Pos2,
    to: Pos2,
    m: Modifiers,
    cap: &Capture,
    cfg: &ProfConfig,
    st: &mut ProfState,
) {
    let theme = ProfTheme::dark();
    let _ = rig.drag(from, to, 30, m, |ui| {
        let _ = common::show_id(ui, Id::unique("prof"), cap, cfg, &theme, st);
    });
}

fn tail_gap(st: &ProfState, cap: &Capture) -> f64 {
    let (s, span) = st.window_f64();
    (s + span - (cap.last_event_ns() + 1) as f64).abs()
}

// ── Колесо ──────────────────────────────────────────────────────────────

/// D3 (обращён): обычное колесо по умолчанию масштабирует время к
/// курсору (SPEC §8.3); прежняя схема — `WheelMode::ScrollLanes`.
#[test]
fn d3_plain_wheel_zooms_by_default() {
    let cap = recorded(20);
    let cfg = file_cfg();
    assert_eq!(cfg.wheel_mode, WheelMode::Zoom);
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let p = st.timeline_rect().center();
    let span0 = st.window_f64().1;
    let _ = frame(
        &rig,
        vec![
            Event::PointerMoved(p),
            ev::wheel(vec2(0.0, 5.0), Modifiers::NONE),
        ],
        &cap,
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert!(st.window_f64().1 < span0, "колесо приблизило");

    // Прежняя схема — одним полем.
    let old = ProfConfig {
        wheel_mode: WheelMode::ScrollLanes,
        ..file_cfg()
    };
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &old, &mut st);
    let span0 = st.window_f64().1;
    let _ = frame(
        &rig,
        vec![
            Event::PointerMoved(p),
            ev::wheel(vec2(0.0, 5.0), Modifiers::NONE),
        ],
        &cap,
        &old,
        &mut st,
    );
    let _ = finish(&rig, &cap, &old, &mut st);
    assert_eq!(
        st.window_f64().1,
        span0,
        "ScrollLanes: колесо не масштабирует"
    );
}

/// Прокрутка дорожек при колесе-масштабе: Alt+колесо и колесо над полосой
/// прокрутки; Shift+колесо — сдвиг времени; `ScrollLanes` — как прежде.
#[test]
fn lanes_scroll_with_alt_or_over_the_scrollbar_and_shift_pans() {
    let cap = {
        let p = common::manual();
        std::thread::scope(|s| {
            for _ in 0..12 {
                let p = p.clone();
                s.spawn(move || {
                    let mut sl = common::Slots::default();
                    common::nest(&p, &mut sl, "outer", &[("inner", MS)], 1000);
                });
            }
        });
        common::collect(&p).capture().clone()
    };
    let cfg = file_cfg();
    let rig = Rig::new([900.0, 420.0]);
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let body = st.timeline_rect();
    let (s0, span0) = st.window_f64();

    // Alt+колесо — дорожки.
    let _ = frame(
        &rig,
        wheel_at(body.center(), -7.0, Modifiers::ALT),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert!(st.scroll_y() > 0.0, "Alt+колесо листает дорожки");
    assert_eq!(st.window_f64(), (s0, span0), "и не трогает время");

    // Колесо над полосой прокрутки — дорожки при любой схеме.
    let y0 = st.scroll_y();
    let sb = pos2(body.right() + 4.0, body.center().y);
    let _ = frame(
        &rig,
        wheel_at(sb, -7.0, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert!(st.scroll_y() > y0, "колесо над полосой прокрутки");
    assert_eq!(st.window_f64(), (s0, span0));

    // Shift+колесо — сдвиг времени (щелчок колеса — анимированно).
    let _ = frame(
        &rig,
        wheel_at(body.center(), -40.0, Modifiers::SHIFT),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    let (s1, span1) = st.window_f64();
    assert!(s1 != s0, "Shift+колесо сдвинуло окно");
    assert_eq!(span1, span0, "длина та же");

    // Прежняя схема: колесо — дорожки, Ctrl+колесо — масштаб.
    let old = ProfConfig {
        wheel_mode: WheelMode::ScrollLanes,
        ..file_cfg()
    };
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &old, &mut st);
    let span0 = st.window_f64().1;
    let _ = frame(
        &rig,
        wheel_at(body.center(), -7.0, Modifiers::NONE),
        &cap,
        &old,
        &mut st,
    );
    let _ = finish(&rig, &cap, &old, &mut st);
    assert!(st.scroll_y() > 0.0);
    assert_eq!(st.window_f64().1, span0);
    let _ = frame(
        &rig,
        wheel_at(body.center(), 5.0, common::ctrl()),
        &cap,
        &old,
        &mut st,
    );
    let _ = finish(&rig, &cap, &old, &mut st);
    assert!(st.window_f64().1 < span0, "Ctrl+колесо — масштаб");
}

// ── Масштаб без дрейфа, событийность ────────────────────────────────────

/// Точка под курсором неподвижна на **каждом** кадре анимации масштаба;
/// итог один и тот же при 30/60/144 Гц и любом разбиении прокрутки.
#[test]
fn wheel_zoom_keeps_the_point_under_the_cursor_on_every_animation_frame() {
    let cap = recorded(60);
    let cfg = file_cfg();
    let run = |dt: f64, chunks: &[f32]| -> (f64, usize) {
        let rig = Rig::new([1200.0, 700.0]).dt(dt);
        let mut st = ProfState::new();
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        let span0 = st.window_f64().1;
        let body = st.timeline_rect();
        let p = pos2(body.left() + body.width() * 0.3, body.center().y);
        let _ = frame(&rig, hover(p), &cap, &cfg, &mut st);
        let t0 = st.time_at_x(p.x).unwrap();
        let check = |st: &ProfState| {
            let span = st.window_f64().1;
            let t = st.time_at_x(p.x).unwrap();
            assert!(
                (t - t0).abs() <= span * 1e-9,
                "дрейф {} нс при окне {span} (dt {dt})",
                t - t0
            );
        };
        for &d in chunks {
            let _ = frame(
                &rig,
                vec![ev::wheel(vec2(0.0, d), Modifiers::NONE)],
                &cap,
                &cfg,
                &mut st,
            );
            check(&st);
        }
        let mut animated = 0;
        while st.is_animating() {
            let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
            check(&st);
            animated += 1;
            assert!(animated < 200, "анимация конечна");
        }
        let span = st.window_f64().1;
        assert!(span < span0, "приблизили");
        (span, animated)
    };
    let (base, frames) = run(1.0 / 60.0, &[6.0]);
    assert!(frames >= 3, "масштаб анимирован: {frames} кадров");
    for (dt, chunks) in [
        (1.0 / 30.0, &[6.0][..]),
        (1.0 / 144.0, &[6.0][..]),
        (1.0 / 60.0, &[3.0, 3.0][..]),
        (1.0 / 144.0, &[1.0; 6][..]),
        (1.0 / 30.0, &[2.0, 4.0][..]),
    ] {
        let (span, _) = run(dt, chunks);
        assert!(
            (span / base - 1.0).abs() < 1e-9,
            "итог не зависит от частоты кадров и разбиения: {span} vs {base}"
        );
    }
    // Без анимации — сразу, прежнее поведение.
    let instant = ProfConfig {
        animate: false,
        ..file_cfg()
    };
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &instant, &mut st);
    let p = st.timeline_rect().center();
    let span0 = st.window_f64().1;
    let _ = frame(
        &rig,
        wheel_at(p, 6.0, Modifiers::NONE),
        &cap,
        &instant,
        &mut st,
    );
    assert!(!st.is_animating(), "animate: false — мгновенно");
    assert!(st.window_f64().1 < span0, "масштаб — в том же кадре");
}

/// Анимация — единственный источник кадров без событий: пока идёт,
/// `request_repaint` (и `ProfEvents::window_animating`); за конечное число
/// кадров кончается, после — `repaint_delay() == MAX`. Для масштаба
/// колесом, перехода и полосы кадров.
#[test]
fn camera_animation_is_finite_and_quiet_afterwards() {
    let cap = recorded(120);
    let cfg = file_cfg();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let quiet = |st: &mut ProfState, what: &str| {
        let mut n = 0;
        loop {
            let (out, e) = frame(&rig, vec![], &cap, &cfg, st);
            if st.is_animating() {
                assert!(e.window_animating, "{what}: событие анимации");
                assert!(
                    out.repaint_delay() < Duration::from_millis(1),
                    "{what}: кадр заказан"
                );
                n += 1;
                assert!(n <= 40, "{what}: анимация конечна");
                continue;
            }
            assert!(!e.window_animating);
            // Анимация кончилась — панель кадров больше не просит (egui
            // отдаёт запрошенное ещё одним кадром; таймеры подсказок egui
            // после наведения — не панель: их причина — `tooltip.rs`).
            let mut out = frame(&rig, vec![], &cap, &cfg, st).0;
            for _ in 0..30 {
                let causes = format!("{:?}", rig.ctx().repaint_causes());
                assert!(
                    !causes.contains("egui-prof"),
                    "{what}: панель просит кадры после анимации: {causes}"
                );
                if out.repaint_delay() == Duration::MAX {
                    break;
                }
                out = frame(&rig, vec![], &cap, &cfg, st).0;
            }
            assert_eq!(out.repaint_delay(), Duration::MAX, "{what}: тишина");
            return n;
        }
    };
    // Масштаб колесом.
    let p = st.timeline_rect().center();
    let _ = frame(&rig, wheel_at(p, 6.0, Modifiers::NONE), &cap, &cfg, &mut st);
    let _ = frame(&rig, vec![Event::PointerGone], &cap, &cfg, &mut st);
    let n = quiet(&mut st, "масштаб");
    assert!(n > 0);
    // Анимированный переход.
    st.set_window_animated(part(&cap, 0.2, 0.25));
    let n = quiet(&mut st, "переход");
    assert!(n > 0);
    assert_eq!(st.window(), part(&cap, 0.2, 0.25), "пришли точно в цель");
    // Полоса кадров: масштаб колесом.
    let bar = st.frame_bar_rect();
    let _ = frame(
        &rig,
        wheel_at(bar.center(), 30.0, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = frame(&rig, vec![Event::PointerGone], &cap, &cfg, &mut st);
    let n = quiet(&mut st, "полоса кадров");
    assert!(n > 0);
}

// ── Бросок и границы ────────────────────────────────────────────────────

fn fling_from(
    rig: &Rig,
    from: Pos2,
    v: f32,
    cap: &Capture,
    cfg: &ProfConfig,
    st: &mut ProfState,
) -> FrameOutput {
    let theme = ProfTheme::dark();
    rig.fling(from, vec2(v, 0.0), 6, Modifiers::NONE, |ui| {
        let _ = common::show_id(ui, Id::unique("prof"), cap, cfg, &theme, st);
    })
}

/// Бросок: окно продолжает движение и затухает; путь ≈ v · τ (±10 %);
/// нажатие ловит окно сразу; перетаскивание с остановкой перед
/// отпусканием броска не даёт.
#[test]
fn fling_continues_decays_stops_and_a_press_catches_it() {
    let cap = recorded(200);
    let cfg = file_cfg();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    st.set_window(part(&cap, 0.4, 0.5));
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let body = st.timeline_rect();
    let from = pos2(body.center().x - 200.0, body.center().y);
    let _ = frame(&rig, hover(from), &cap, &cfg, &mut st);
    let _ = fling_from(&rig, from, 2000.0, &cap, &cfg, &mut st);
    assert!(st.is_animating(), "отпускание на скорости — бросок");
    let (s_rel, span) = st.window_f64();
    let mut prev = s_rel;
    let mut n = 0;
    while st.is_animating() {
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        let s = st.window_f64().0;
        assert!(s <= prev, "едет в сторону броска");
        prev = s;
        n += 1;
        assert!(n < 300, "бросок останавливается");
    }
    assert_eq!(st.window_f64().1, span, "бросок длину не меняет");
    let px = (s_rel - prev) / span * f64::from(body.width());
    let want = 2000.0 * f64::from(cfg.fling_decay_ms) / 1000.0;
    assert!(
        (px - want).abs() <= want * 0.1,
        "путь броска {px:.1} px ≈ v·τ = {want} px"
    );
    assert!(n > 10, "затухание плавное: {n} кадров");

    // Нажатие ловит брошенное окно.
    let _ = fling_from(&rig, from, 2000.0, &cap, &cfg, &mut st);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let _ = frame(&rig, ev::press(from, Modifiers::NONE), &cap, &cfg, &mut st);
    let s1 = st.window_f64().0;
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert_eq!(st.window_f64().0, s1, "нажатие остановило бросок");
    assert!(!st.is_animating());
    let _ = frame(
        &rig,
        ev::release(from, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );

    // Остановились перед отпусканием — броска нет.
    let theme = ProfTheme::dark();
    let draw = |events: Vec<Event>, st: &mut ProfState| {
        rig.frame(events, |ui| {
            let _ = common::show_id(ui, Id::unique("prof"), &cap, &cfg, &theme, st);
        })
    };
    let _ = draw(ev::press(from, Modifiers::NONE), &mut st);
    for i in 1..=6 {
        let _ = draw(
            vec![Event::PointerMoved(from + vec2(33.0 * i as f32, 0.0))],
            &mut st,
        );
    }
    for _ in 0..12 {
        let _ = draw(vec![], &mut st);
    }
    let _ = draw(
        ev::release(from + vec2(198.0, 0.0), Modifiers::NONE),
        &mut st,
    );
    let s = st.window_f64().0;
    let _ = draw(vec![], &mut st);
    assert!(!st.is_animating(), "без скорости — без броска");
    assert_eq!(st.window_f64().0, s);

    // Без анимации инерции нет.
    let still = ProfConfig {
        animate: false,
        ..file_cfg()
    };
    let _ = fling_from(&rig, from, 2000.0, &cap, &still, &mut st);
    let s = st.window_f64().0;
    let _ = frame(&rig, vec![], &cap, &still, &mut st);
    assert_eq!(st.window_f64().0, s, "animate: false — окно встаёт");
}

/// Мягкие границы: бросок в пустоту не уводит окно дальше полуокна за
/// край истории, затем окно анимированно возвращается к краю данных.
#[test]
fn fling_into_emptiness_stops_at_half_a_window_and_springs_back() {
    let cap = recorded(200);
    let cfg = file_cfg();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    st.set_window(part(&cap, 0.0, 0.1));
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let body = st.timeline_rect();
    let from = pos2(body.left() + 100.0, body.center().y);
    let _ = frame(&rig, hover(from), &cap, &cfg, &mut st);
    let _ = fling_from(&rig, from, 4000.0, &cap, &cfg, &mut st);
    let span = st.window_f64().1;
    let lo = cap.start_ns() as f64;
    let mut min = st.window_f64().0;
    let mut n = 0;
    while st.is_animating() {
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        min = min.min(st.window_f64().0);
        n += 1;
        assert!(n < 400);
    }
    assert!(min >= lo - span / 2.0 - 1.0, "не дальше полуокна: {min}");
    assert!(min < lo - span * 0.25, "бросок уходил за край");
    assert!(
        (st.window_f64().0 - lo).abs() < 1.0,
        "вернулось к краю данных"
    );
    assert_eq!(st.window_f64().1, span);
}

// ── Полоса кадров ───────────────────────────────────────────────────────

fn frames_view(st: &ProfState) -> ((f64, f64), egui::Rect) {
    st.axis_view("frames").expect("полоса кадров")
}

fn frame_at(st: &ProfState, x: f32) -> f64 {
    let ((s, l), r) = frames_view(st);
    s + f64::from((x - r.left()) / r.width()) * l
}

/// Колесо над полосой кадров масштабирует её вокруг кадра под курсором
/// (номер под курсором стоит на каждом кадре анимации); перетаскивание —
/// сдвиг; двойной клик — снова вся история.
#[test]
fn frame_bar_wheel_zooms_around_the_frame_under_the_cursor_and_drag_pans() {
    let cap = recorded(150);
    let cfg = file_cfg();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let ((s0, l0), bar) = frames_view(&st);
    assert!(
        (l0 - f64::from(bar.width() / cfg.frame_bar_px)).abs() < 1e-6,
        "вся история, кадр в frame_bar_px"
    );
    let p = pos2(bar.left() + 20.5 * cfg.frame_bar_px, bar.center().y);
    let n0 = frame_at(&st, p.x);
    let _ = frame(&rig, hover(p), &cap, &cfg, &mut st);
    let _ = frame(
        &rig,
        wheel_at(p, 300.0, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    let mut n = 0;
    loop {
        assert!(
            (frame_at(&st, p.x) - n0).abs() < 1e-6,
            "кадр под курсором стоит"
        );
        if !st.is_animating() {
            break;
        }
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        n += 1;
        assert!(n < 100);
    }
    let ((_, l1), _) = frames_view(&st);
    assert!(l1 < l0 * 0.5 && l1 < 150.0, "приблизили: {l0} → {l1}");
    // Клик — тот же кадр, что был под курсором.
    let (_, e) = frame(&rig, ev::click(p, Modifiers::NONE), &cap, &cfg, &mut st);
    let fs = cap.main_frames().unwrap();
    assert_eq!(
        e.frame_selected,
        Some(fs.frame_number(0) + (n0.floor() as u64 - fs.frame_number(0)))
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    // Перетаскивание влево на 30 px — сдвиг на 30 px кадров.
    let ((s1, l1), _) = frames_view(&st);
    slow_drag(
        &rig,
        p,
        p - vec2(30.0, 0.0),
        Modifiers::NONE,
        &cap,
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    let ((s2, l2), _) = frames_view(&st);
    let want = 30.0 * l1 / f64::from(bar.width());
    assert_eq!(l2, l1);
    assert!(
        ((s2 - s1) - want).abs() < want * 0.05,
        "{} vs {want}",
        s2 - s1
    );
    // Двойной клик — снова вся история.
    let _ = frame(
        &rig,
        ev::double_click(p, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    let ((s3, l3), _) = frames_view(&st);
    assert!((s3 - s0).abs() < 1e-6 && (l3 - l0).abs() < 1e-6);
}

/// При следовании полоса, которую увели от последнего кадра, не
/// сдвигается новыми кадрами; у последнего кадра — едет за ним.
#[test]
fn following_frame_bar_stays_away_from_the_edge_and_rides_it_at_the_edge() {
    let mut live = Live::new();
    live.frames(150);
    let cfg = ProfConfig::default();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], live.cap(), &cfg, &mut st);
    let ((_, _), bar) = frames_view(&st);
    let p = pos2(bar.left() + bar.width() * 0.05, bar.center().y);
    let _ = frame(&rig, hover(p), live.cap(), &cfg, &mut st);
    let _ = frame(
        &rig,
        wheel_at(p, 300.0, Modifiers::NONE),
        live.cap(),
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, live.cap(), &cfg, &mut st);
    let _ = frame(&rig, vec![Event::PointerGone], live.cap(), &cfg, &mut st);
    assert_eq!(st.live_view(), LiveView::Following);
    let v = frames_view(&st).0;
    live.frames(5);
    let _ = frame(&rig, vec![], live.cap(), &cfg, &mut st);
    assert_eq!(frames_view(&st).0, v, "ушли от края — полоса стоит");

    // К краю (Shift+колесо — сдвиг до мягкой границы): едет за кадрами.
    let _ = frame(&rig, hover(p), live.cap(), &cfg, &mut st);
    let _ = frame(
        &rig,
        wheel_at(p, -4000.0, Modifiers::SHIFT),
        live.cap(),
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, live.cap(), &cfg, &mut st);
    let _ = frame(&rig, vec![Event::PointerGone], live.cap(), &cfg, &mut st);
    let ((s, l), _) = frames_view(&st);
    let fs = live.cap().main_frames().unwrap();
    let end = (fs.frame_number(fs.len() - 1) + 1) as f64;
    assert!(s + l >= end - 0.5, "правый край у последнего кадра");
    live.frames(3);
    let _ = frame(&rig, vec![], live.cap(), &cfg, &mut st);
    let ((s2, l2), _) = frames_view(&st);
    let fs = live.cap().main_frames().unwrap();
    let end2 = (fs.frame_number(fs.len() - 1) + 1) as f64;
    assert!(end2 > end);
    assert_eq!(l2, l);
    assert!(
        (s2 - s - (end2 - end)).abs() < 1e-9,
        "едет за новыми кадрами"
    );
}

// ── Миникарта ───────────────────────────────────────────────────────────

/// Рамка окна на миникарте — brush: край меняет длину (другой край
/// стоит), тело — только начало; клик вне рамки ведёт окно туда
/// анимированно; двойной клик — вся история.
#[test]
fn minimap_brush_edges_resize_body_moves_and_click_outside_animates() {
    let cap = recorded(200);
    let cfg = file_cfg();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    st.set_window(part(&cap, 0.4, 0.5));
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let mm = st.minimap_rect();
    let len = (cap.end_ns() - cap.start_ns()) as f64;
    let x_of = |t: f64| mm.left() + ((t - cap.start_ns() as f64) / len) as f32 * mm.width();
    let (s0, l0) = st.window_f64();
    let (x0, x1) = (x_of(s0), x_of(s0 + l0));
    // Над краем — курсор «растянуть».
    let (out, _) = frame(
        &rig,
        hover(pos2(x1 - 1.0, mm.center().y)),
        &cap,
        &cfg,
        &mut st,
    );
    assert_eq!(out.cursor_icon(), CursorIcon::ResizeHorizontal);
    // Правый край на +60 px: начало стоит, длина растёт.
    slow_drag(
        &rig,
        pos2(x1 - 1.0, mm.center().y),
        pos2(x1 + 59.0, mm.center().y),
        Modifiers::NONE,
        &cap,
        &cfg,
        &mut st,
    );
    let (s1, l1) = st.window_f64();
    assert_eq!(s1, s0, "левый край стоит");
    let grew = f64::from(60.0 / mm.width()) * len;
    assert!(
        ((l1 - l0) - grew).abs() < grew * 0.05,
        "{} vs {grew}",
        l1 - l0
    );
    // Левый край на −30 px: правый край стоит.
    slow_drag(
        &rig,
        pos2(x0 + 1.0, mm.center().y),
        pos2(x0 - 29.0, mm.center().y),
        Modifiers::NONE,
        &cap,
        &cfg,
        &mut st,
    );
    let (s2, l2) = st.window_f64();
    assert!(((s2 + l2) - (s1 + l1)).abs() < 1.0, "правый край стоит");
    assert!(s2 < s1);
    // Тело на −100 px: длина та же, начало раньше.
    let c = (x_of(s2) + x_of(s2 + l2)) / 2.0;
    slow_drag(
        &rig,
        pos2(c, mm.center().y),
        pos2(c - 100.0, mm.center().y),
        Modifiers::NONE,
        &cap,
        &cfg,
        &mut st,
    );
    let (s3, l3) = st.window_f64();
    assert_eq!(l3, l2, "тело — только сдвиг");
    let moved = f64::from(100.0 / mm.width()) * len;
    assert!(((s2 - s3) - moved).abs() < moved * 0.05);
    // Клик вне рамки — окно туда (анимированно).
    let q = pos2(mm.left() + mm.width() * 0.9, mm.center().y);
    let _ = frame(&rig, hover(q), &cap, &cfg, &mut st);
    let _ = frame(&rig, ev::click(q, Modifiers::NONE), &cap, &cfg, &mut st);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert!(st.is_animating(), "переход анимирован");
    let _ = finish(&rig, &cap, &cfg, &mut st);
    let (s4, l4) = st.window_f64();
    let want = cap.start_ns() as f64 + 0.9 * len;
    assert!((s4 + l4 / 2.0 - want).abs() < len / 500.0);
    // Двойной клик — вся история.
    let _ = frame(
        &rig,
        ev::double_click(q, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.window(), cap.time_range());
}

// ── Гистограммы «Памяти» и «Найти зону» ─────────────────────────────────

fn memory_cap() -> Capture {
    synth_capture(&SynthConfig {
        frames: 120,
        memory: true,
        ..SynthConfig::default()
    })
}

/// Кадры с шагом часов, пока окно оси графика меняется (камеры графиков
/// видов не входят в `is_animating`: их кадры заказывает сам вид).
fn settle_axis(rig: &Rig, cap: &Capture, cfg: &ProfConfig, st: &mut ProfState, axis: &str) {
    let mut last = st.axis_view(axis).unwrap().0;
    for _ in 0..120 {
        let (out, _) = frame(rig, vec![], cap, cfg, st);
        let now = st.axis_view(axis).unwrap().0;
        if now == last && out.repaint_delay() > Duration::from_millis(1) {
            return;
        }
        last = now;
    }
    panic!("{axis}: анимация оси не кончилась");
}

fn chart_zoom_pan_fit(axis: &str, tab: MemoryTab) {
    let cap = memory_cap();
    let cfg = ProfConfig { ..file_cfg() };
    let rig = Rig::new([1500.0, 1000.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    st.set_view(ProfView::Memory);
    st.set_memory_tab(tab);
    let _ = common::settle(&rig, &cap, &cfg, &mut st);
    let ((s0, l0), r) = st.axis_view(axis).unwrap();
    assert!(r.is_positive(), "{axis}: график нарисован");
    let at = |st: &ProfState, x: f32| {
        let ((s, l), r) = st.axis_view(axis).unwrap();
        s + f64::from((x - r.left()) / r.width()) * l
    };
    let p = pos2(r.left() + r.width() * 0.4, r.center().y);
    let a0 = at(&st, p.x);
    let _ = frame(&rig, hover(p), &cap, &cfg, &mut st);
    let _ = frame(
        &rig,
        wheel_at(p, 120.0, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    settle_axis(&rig, &cap, &cfg, &mut st, axis);
    let ((_, l1), _) = st.axis_view(axis).unwrap();
    assert!(l1 < l0, "{axis}: колесо приблизило ({l0} → {l1})");
    assert!((at(&st, p.x) - a0).abs() < 1e-6, "{axis}: к курсору");
    let ((s1, _), _) = st.axis_view(axis).unwrap();
    slow_drag(
        &rig,
        p,
        p - vec2(40.0, 0.0),
        Modifiers::NONE,
        &cap,
        &cfg,
        &mut st,
    );
    settle_axis(&rig, &cap, &cfg, &mut st, axis);
    let ((s2, _), _) = st.axis_view(axis).unwrap();
    assert!(s2 > s1, "{axis}: перетаскивание сдвинуло");
    let _ = frame(
        &rig,
        ev::double_click(p, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    settle_axis(&rig, &cap, &cfg, &mut st, axis);
    let ((s3, l3), _) = st.axis_view(axis).unwrap();
    assert!(
        (s3 - s0).abs() < 1e-9 && (l3 - l0).abs() < 1e-9,
        "{axis}: двойной клик — всё: ({s3}, {l3}) vs ({s0}, {l0})"
    );
}

#[test]
fn memory_churn_chart_zooms_pans_and_double_click_fits() {
    chart_zoom_pan_fit("churn", MemoryTab::Frames);
}

#[test]
fn memory_size_histogram_zooms_pans_and_double_click_fits() {
    chart_zoom_pan_fit("sizes", MemoryTab::Sizes);
}

/// Гистограмма «Найти зону»: колесо масштабирует ось, выбранный диапазон
/// длительностей и масштаб переживают пересчёт результата (новые данные).
#[test]
fn find_histogram_zooms_and_keeps_the_range_across_recompute() {
    let mut live = Live::new();
    let record = |live: &mut Live, n: u64| {
        let f = live.s.id("frame");
        let w = live.s.id("work");
        for i in 0..n {
            live.p.frame(f);
            let _g = live.p.zone_id(f);
            {
                let _w = live.p.zone_id(w);
                live.p.advance((1 + i % 20) * MS);
            }
            live.p.advance(MS);
        }
        live.p.frame(f);
        let _ = live.c.update();
    };
    record(&mut live, 200);
    let work = live.s.id("work");
    let cfg = ProfConfig::default();
    let rig = Rig::new([1400.0, 900.0]);
    let mut st = ProfState::new();
    st.select_location(Some(work));
    st.set_view(ProfView::FindZone);
    st.detach();
    let _ = common::settle(&rig, live.cap(), &cfg, &mut st);
    let hits0 = st.find_result().expect("поиск").hits.len();
    let ((_, l0), r) = st.axis_view("find").unwrap();
    assert!(r.is_positive());
    // Диапазон — перетаскиванием.
    slow_drag(
        &rig,
        pos2(r.left() + r.width() * 0.3, r.center().y),
        pos2(r.left() + r.width() * 0.6, r.center().y),
        Modifiers::NONE,
        live.cap(),
        &cfg,
        &mut st,
    );
    let range = st.find_duration_range().expect("диапазон выбран");
    // Колесо — масштаб оси (диапазон тот же).
    let p = pos2(r.left() + r.width() * 0.5, r.center().y);
    let _ = frame(&rig, hover(p), live.cap(), &cfg, &mut st);
    let _ = frame(
        &rig,
        wheel_at(p, 120.0, Modifiers::NONE),
        live.cap(),
        &cfg,
        &mut st,
    );
    settle_axis(&rig, live.cap(), &cfg, &mut st, "find");
    let v1 = st.axis_view("find").unwrap().0;
    assert!(v1.1 < l0, "ось приближена");
    assert_eq!(st.find_duration_range(), Some(range));
    // Новые данные — пересчёт (не чаще analysis_refresh_ms).
    record(&mut live, 50);
    let _ = rig.frame_dt(
        f64::from(cfg.analysis_refresh_ms) / 1000.0 + 0.1,
        vec![Event::PointerGone],
        |ui| {
            let _ = common::show_id(
                ui,
                Id::unique("prof"),
                live.cap(),
                &cfg,
                &ProfTheme::dark(),
                &mut st,
            );
        },
    );
    let _ = common::settle(&rig, live.cap(), &cfg, &mut st);
    assert!(
        st.find_result().unwrap().hits.len() > hits0,
        "результат пересчитан"
    );
    assert_eq!(
        st.find_duration_range(),
        Some(range),
        "диапазон пережил пересчёт"
    );
    assert_eq!(st.axis_view("find").unwrap().0, v1, "масштаб оси тоже");
}

// ── Живой вид и панель ──────────────────────────────────────────────────

/// Любое действие камеры отцепляет живой вид; «К живому» (End) —
/// анимированный переход к хвосту, после которого окно снова едет.
#[test]
fn every_camera_action_detaches_and_go_live_animates_to_the_tail() {
    let mut live = Live::new();
    live.frames(60);
    let cfg = ProfConfig::default();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], live.cap(), &cfg, &mut st);
    let reset = |st: &mut ProfState, live: &Live| {
        st.go_live();
        let _ = frame(&rig, vec![Event::PointerGone], live.cap(), &cfg, st);
        let _ = finish(&rig, live.cap(), &cfg, st);
        assert_eq!(st.live_view(), LiveView::Following);
        assert!(tail_gap(st, live.cap()) < 1.0);
    };
    let body = st.timeline_rect();
    let c = body.center();
    type Action<'a> = Box<dyn Fn(&mut ProfState, &Live) + 'a>;
    let actions: Vec<(&str, Action<'_>)> = vec![
        (
            "колесо",
            Box::new(|st, live| {
                let _ = frame(
                    &rig,
                    wheel_at(c, 6.0, Modifiers::NONE),
                    live.cap(),
                    &cfg,
                    st,
                );
            }),
        ),
        (
            "перетаскивание",
            Box::new(|st, live| {
                slow_drag(
                    &rig,
                    c,
                    c + vec2(40.0, 0.0),
                    Modifiers::NONE,
                    live.cap(),
                    &cfg,
                    st,
                );
            }),
        ),
        (
            "бросок",
            Box::new(|st, live| {
                let _ = fling_from(&rig, c, 2000.0, live.cap(), &cfg, st);
            }),
        ),
        (
            "клавиша →",
            Box::new(|st, live| {
                let _ = frame(&rig, hover(c), live.cap(), &cfg, st);
                let _ = frame(
                    &rig,
                    ev::key(egui::Key::ArrowRight, Modifiers::NONE),
                    live.cap(),
                    &cfg,
                    st,
                );
            }),
        ),
        (
            "колесо над миникартой",
            Box::new(|st, live| {
                let mm = st.minimap_rect();
                let _ = frame(
                    &rig,
                    wheel_at(mm.center(), 6.0, Modifiers::NONE),
                    live.cap(),
                    &cfg,
                    st,
                );
            }),
        ),
        (
            "API zoom_out",
            Box::new(|st, _| {
                st.zoom_out();
            }),
        ),
    ];
    for (what, act) in &actions {
        reset(&mut st, &live);
        act(&mut st, &live);
        assert_eq!(st.live_view(), LiveView::Detached, "{what} отцепляет");
    }
    // Кнопка «+» в блоке навигации карточки.
    reset(&mut st, &live);
    common::open_navigation(&rig, live.cap(), &cfg, &mut st);
    let (out, _) = frame(&rig, vec![], live.cap(), &cfg, &mut st);
    let plus = out.find_text("+").expect("кнопка «+»");
    let at = plus.pos + plus.galley.rect.center().to_vec2();
    let _ = frame(&rig, hover(at), live.cap(), &cfg, &mut st);
    let span = st.window_f64().1;
    let (_, e) = frame(
        &rig,
        ev::click(at, Modifiers::NONE),
        live.cap(),
        &cfg,
        &mut st,
    );
    assert_eq!(st.live_view(), LiveView::Detached);
    let w = e.window_changed.expect("окно сменилось");
    assert!((w.len() as f64) < span * 0.7, "«+» приближает в 1.5 раза");
    let _ = finish(&rig, live.cap(), &cfg, &mut st);

    // End — «к живому» анимированно.
    live.frames(30);
    let _ = frame(&rig, hover(c), live.cap(), &cfg, &mut st);
    let _ = frame(
        &rig,
        ev::key(egui::Key::End, Modifiers::NONE),
        live.cap(),
        &cfg,
        &mut st,
    );
    let _ = frame(&rig, vec![], live.cap(), &cfg, &mut st);
    assert_eq!(st.live_view(), LiveView::Following);
    assert!(st.is_animating(), "переход к хвосту анимирован");
    assert!(tail_gap(&st, live.cap()) > 1.0, "ещё в пути");
    let _ = finish(&rig, live.cap(), &cfg, &mut st);
    assert!(tail_gap(&st, live.cap()) < 1.0, "пришли к хвосту");
    live.frames(2);
    let _ = frame(&rig, vec![Event::PointerGone], live.cap(), &cfg, &mut st);
    assert!(tail_gap(&st, live.cap()) < 1.0, "и едем за ним");

    // Длина окна из меню — при следовании правый край у хвоста.
    st.set_window_len(1e9);
    let _ = finish(&rig, live.cap(), &cfg, &mut st);
    assert_eq!(st.live_view(), LiveView::Following);
    assert!((st.window_f64().1 - 1e9).abs() < 1.0);
    assert!(tail_gap(&st, live.cap()) < 1.0);
    let _ = theme;
}

/// Блок навигации: кнопки «−» / «+», «К зоне», индикатор длины окна; глифы есть
/// в шрифте; английская тема — английские подписи.
#[test]
fn navigation_shows_zoom_buttons_and_the_window_length() {
    let cap = recorded(30);
    let cfg = file_cfg();
    let rig = Rig::new([1400.0, 700.0]);
    common::open_navigation(&rig, &cap, &cfg, &mut ProfState::new());
    for theme in [ProfTheme::dark(), ProfTheme::dark().english()] {
        let mut st = ProfState::new();
        st.set_window(TimeRange::new(cap.start_ns(), cap.start_ns() + 16 * MS));
        for _ in 0..2 {
            let _ = rig.frame(vec![], |ui| {
                let _ = common::show_id(ui, Id::unique("prof"), &cap, &cfg, &theme, &mut st);
            });
        }
        let out2 = rig.frame(vec![], |ui| {
            let _ = common::show_id(ui, Id::unique("prof"), &cap, &cfg, &theme, &mut st);
        });
        assert!(out2.has_text("\u{2212}") && out2.has_text("+"));
        assert!(out2.has_text(&theme.strings.fit_selection));
        let len = out2
            .texts()
            .into_iter()
            .find(|t| t.starts_with(theme.strings.window_len.as_ref()))
            .unwrap_or_else(|| panic!("индикатор длины окна: {:?}", out2.texts()));
        assert!(len.contains("16"), "длина окна в индикаторе: {len}");
    }
    let font = FontId::proportional(14.0);
    for c in ['\u{2212}', '+'] {
        let ok = rig.ctx().fonts_mut(|f| f.has_glyph(&font, c));
        assert!(ok, "глиф {c:?} есть в шрифте");
    }
}

/// «К живому» на паузе записи (или без данных) перехода не начинает и
/// кадров не заказывает.
#[test]
fn go_live_while_paused_does_not_spin() {
    let mut live = Live::new();
    live.frames(20);
    let cfg = ProfConfig::default();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    st.detach();
    let _ = frame(&rig, vec![Event::PointerGone], live.cap(), &cfg, &mut st);
    st.go_live();
    let mut out = frame(&rig, vec![], live.cap(), &cfg, &mut st).0;
    for _ in 0..3 {
        out = frame(&rig, vec![], live.cap(), &cfg, &mut st).0;
    }
    assert!(!st.is_animating());
    assert_eq!(out.repaint_delay(), Duration::MAX);
}
