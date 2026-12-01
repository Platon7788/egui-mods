//! Таймлайн: масштаб, прокрутка колесом, попадание, LOD, поиск, открытые
//! зоны, устойчивый порядок дорожек, крайние размеры.

mod common;

use common::{Slots, collect, ctrl, finish, frame, hover, manual, nest, settle, zone};
use egui::{Event, Id, Modifiers, Pos2, Rect, UiBuilder, Vec2, pos2, vec2};
use egui_prof::{LiveView, ProfConfig, ProfState, ProfTheme, WheelMode};
use egui_test_rig::{Rig, ev};
use prof_core::{Capture, TimeRange};

const MS: u64 = 1_000_000;

/// Поток: frame { alpha 5 ms, beta 3 ms } ×2.
fn simple() -> Capture {
    let p = manual();
    let mut s = Slots::default();
    for _ in 0..2 {
        nest(
            &p,
            &mut s,
            "frame",
            &[("alpha", 5 * MS), ("beta", 3 * MS)],
            100_000,
        );
    }
    collect(&p).capture().clone()
}

fn fit_all(st: &mut ProfState, cap: &Capture) {
    st.set_window(TimeRange::new(cap.start_ns(), cap.end_ns()));
}

/// Центр строки глубины `depth` первой дорожки.
fn row_y(st: &ProfState, cap: &Capture, cfg: &ProfConfig, depth: usize) -> f32 {
    let tid = cap.lanes().next().expect("дорожка").thread_id();
    st.lane_top(tid).expect("дорожка видна")
        + cfg.lane_header_h
        + depth as f32 * cfg.row_h
        + cfg.row_h / 2.0
}

#[test]
fn ctrl_wheel_zoom_keeps_time_under_cursor() {
    let cap = simple();
    let cfg = ProfConfig::default();
    let rig = Rig::new([1000.0, 700.0]);
    let mut st = ProfState::new();
    fit_all(&mut st, &cap);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let body = st.timeline_rect();
    let p = pos2(body.left() + body.width() * 0.3, body.center().y);
    let _ = frame(&rig, hover(p), &cap, &cfg, &mut st);
    let t_before = st.time_at_x(p.x).unwrap();
    let span_before = st.window_f64().1;
    let _ = frame(
        &rig,
        vec![
            Event::ModifiersChanged(ctrl()),
            Event::PointerMoved(p),
            ev::wheel(vec2(0.0, 5.0), ctrl()),
        ],
        &cap,
        &cfg,
        &mut st,
    );
    for _ in 0..30 {
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    }
    let span_after = st.window_f64().1;
    assert!(
        span_after < span_before * 0.99,
        "приблизили: {span_before} -> {span_after}"
    );
    let t_after = st.time_at_x(p.x).unwrap();
    assert!(
        (t_after - t_before).abs() <= span_before * 1e-9,
        "момент под курсором: {t_before} -> {t_after}"
    );
    assert!(
        st.live_view() == LiveView::Detached,
        "ручной масштаб снимает следование"
    );
}

#[test]
fn wheel_zoom_is_frame_rate_independent_and_anchored() {
    let cap = simple();
    let cfg = ProfConfig {
        wheel_mode: WheelMode::Zoom,
        ..ProfConfig::default()
    };
    let run = |chunks: &[f32]| {
        let rig = Rig::new([1000.0, 700.0]);
        let mut st = ProfState::new();
        fit_all(&mut st, &cap);
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        let body = st.timeline_rect();
        let p = pos2(body.left() + body.width() * 0.7, body.center().y);
        let _ = frame(&rig, hover(p), &cap, &cfg, &mut st);
        let t0 = st.time_at_x(p.x).unwrap();
        for &d in chunks {
            let _ = frame(
                &rig,
                vec![ev::wheel(vec2(0.0, d), Modifiers::NONE)],
                &cap,
                &cfg,
                &mut st,
            );
        }
        for _ in 0..60 {
            let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        }
        (st.window_f64().1, st.time_at_x(p.x).unwrap() - t0)
    };
    let (one, drift1) = run(&[6.0]);
    let (two, drift2) = run(&[3.0, 3.0]);
    let (many, _) = run(&[1.0; 6]);
    assert!((one / two - 1.0).abs() < 1e-9, "{one} vs {two}");
    assert!((one / many - 1.0).abs() < 1e-9, "{one} vs {many}");
    assert!(drift1.abs() < 1e-3 && drift2.abs() < 1e-3);
}

#[test]
fn wheel_in_parent_scroll_area_is_consumed() {
    let cap = simple();
    let cfg = ProfConfig::default();
    let theme = ProfTheme::dark();
    // Карточка источника занимает верх панели: области панели и родителя
    // больше, чем у прежней раскладки.
    let rig = Rig::new([800.0, 1000.0]);
    let mut st = ProfState::new();
    fit_all(&mut st, &cap);
    let spacer = std::cell::Cell::new(Rect::NOTHING);
    let draw = |events: Vec<Event>, st: &mut ProfState| {
        rig.frame(events, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("outer")
                .show(ui, |ui| {
                    ui.allocate_ui(vec2(700.0, 700.0), |ui| {
                        let _ = common::show_id(ui, Id::unique("nested"), &cap, &cfg, &theme, st);
                    });
                    spacer.set(ui.allocate_space(vec2(700.0, 2000.0)).1);
                });
        })
    };
    let _ = draw(vec![], &mut st);
    let _ = draw(vec![], &mut st);
    let top0 = st.timeline_rect().top();
    let p = st.timeline_rect().center();
    for _ in 0..3 {
        let _ = draw(
            vec![
                Event::PointerMoved(p),
                ev::wheel(vec2(0.0, -6.0), Modifiers::NONE),
            ],
            &mut st,
        );
    }
    for _ in 0..20 {
        let _ = draw(vec![], &mut st);
    }
    assert_eq!(st.timeline_rect().top(), top0, "родитель не прокрутился");
    // Контроль: колесо над разделителем прокручивает родителя.
    let q = pos2(spacer.get().center().x, 850.0);
    for _ in 0..3 {
        let _ = draw(
            vec![
                Event::PointerMoved(q),
                ev::wheel(vec2(0.0, -6.0), Modifiers::NONE),
            ],
            &mut st,
        );
    }
    for _ in 0..20 {
        let _ = draw(vec![], &mut st);
    }
    assert!(
        st.timeline_rect().top() < top0,
        "вне панели родитель прокручивается"
    );
}

#[test]
fn hit_test_excludes_ruler() {
    let cap = simple();
    let cfg = ProfConfig::default();
    let rig = Rig::new([1000.0, 700.0]);
    let mut st = ProfState::new();
    fit_all(&mut st, &cap);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let body = st.timeline_rect();
    let x = st
        .x_at_time(cap.start_ns() as f64 + 2.0 * MS as f64)
        .unwrap();
    // Глубина 0 — первая строка под заголовком дорожки: зона «frame».
    let y = row_y(&st, &cap, &cfg, 0);
    let _ = frame(&rig, hover(pos2(x, y)), &cap, &cfg, &mut st);
    assert!(st.hovered_zone().is_some(), "в теле — попадание");
    // Линейка над телом: та же x, зона под ней в строке не лежит, но
    // даже при прокрутке содержимого под линейку попадания нет.
    let _ = frame(&rig, hover(pos2(x, body.top() - 5.0)), &cap, &cfg, &mut st);
    assert!(st.hovered_zone().is_none(), "линейка не попадает");
}

#[test]
fn hit_test_under_ruler_after_scroll_is_filtered() {
    // Много потоков — содержимое выше тела, прокручиваем вниз: строки
    // первых дорожек уезжают под линейку.
    let cap = {
        let p = manual();
        std::thread::scope(|s| {
            for _ in 0..12 {
                let p = p.clone();
                s.spawn(move || {
                    let mut sl = Slots::default();
                    nest(&p, &mut sl, "outer", &[("inner", MS)], 1000);
                });
            }
        });
        collect(&p).capture().clone()
    };
    let cfg = ProfConfig::default();
    let rig = Rig::new([900.0, 420.0]);
    let mut st = ProfState::new();
    fit_all(&mut st, &cap);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let body = st.timeline_rect();
    // Прокрутка дорожек Alt+колесом (колесо по умолчанию — масштаб).
    let _ = frame(
        &rig,
        vec![
            Event::ModifiersChanged(Modifiers::ALT),
            // Тело ниже края окна стенда (420): указатель — в видимую часть.
            Event::PointerMoved(pos2(body.center().x, body.top() + 30.0)),
            ev::wheel(vec2(0.0, -7.0), Modifiers::ALT),
        ],
        &cap,
        &cfg,
        &mut st,
    );
    for _ in 0..20 {
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    }
    assert!(st.scroll_y() > 0.0, "прокрутили");
    // Пиксель над телом (в линейке): что бы ни лежало «под» ним, мимо.
    for x in [body.left() + 20.0, body.center().x, body.right() - 20.0] {
        let _ = frame(&rig, hover(pos2(x, body.top() - 2.0)), &cap, &cfg, &mut st);
        assert!(st.hovered_zone().is_none() && st.hovered_run_len().is_none());
    }
}

#[test]
fn lod_visits_are_bounded_by_pixels_for_1m_zones() {
    let p = manual();
    let mut s = Slots::default();
    let parent = s.id("parent");
    let tiny = s.id("tiny");
    let mut col = prof_core::Collector::new(p.clone());
    {
        let _g = p.zone_id(parent);
        for i in 0..1_000_000u32 {
            let _z = p.zone_id(tiny);
            p.advance(7 + u64::from(i % 5));
            // Кольцо потока — 256 КиБ: сливаем чаще, чем оно заполнится.
            if i % 5_000 == 4_999 {
                let _ = col.update();
            }
        }
    }
    let _ = col.update();
    let cap = col.capture();
    assert!(cap.zone_count() >= 1_000_001);
    let cfg = ProfConfig::default();
    let rig = Rig::new([1200.0, 500.0]);
    let mut st = ProfState::new();
    fit_all(&mut st, cap);
    let t = std::time::Instant::now();
    let _ = frame(&rig, vec![], cap, &cfg, &mut st);
    let _ = frame(&rig, vec![], cap, &cfg, &mut st);
    let elapsed = t.elapsed();
    let d = *st.debug();
    let width = st.timeline_rect().width();
    let bound = (width / cfg.lod_px) as usize * 2 * 3 + 64;
    assert!(
        d.visited_zones <= bound,
        "просмотрено {} зон при ширине {width} (граница {bound})",
        d.visited_zones
    );
    assert!(d.merged_runs > 0, "субпиксельные зоны слиты");
    assert!(d.merged_runs + d.bars < width as usize * 2);
    // Производительность (без release): два кадра над 1M зон — с большим
    // запасом укладываются в секунды, а не в минуты полного прохода.
    assert!(elapsed.as_secs_f64() < 5.0, "два кадра заняли {elapsed:?}");

    // Приближение: зоны видны отдельно, визитов по-прежнему мало.
    let mid = cap.start_ns() + (cap.end_ns() - cap.start_ns()) / 2;
    st.set_window(TimeRange::new(mid, mid + 2_000));
    let _ = frame(&rig, vec![], cap, &cfg, &mut st);
    let d = *st.debug();
    assert!(
        d.bars > 50,
        "в окне 2 µs зоны рисуются по одной: {}",
        d.bars
    );
    assert!(d.visited_zones < 2_000);
}

#[test]
fn merged_run_is_interactive_tooltip_and_click_zooms() {
    let p = manual();
    let mut s = Slots::default();
    let parent = s.id("parent");
    let tiny = s.id("tiny");
    let mut col = prof_core::Collector::new(p.clone());
    {
        let _g = p.zone_id(parent);
        for _ in 0..20_000 {
            let _z = p.zone_id(tiny);
            p.advance(50);
        }
    }
    let _ = col.update();
    let cap = col.capture();
    let cfg = ProfConfig::default();
    let rig = Rig::new([1000.0, 500.0]);
    let mut st = ProfState::new();
    fit_all(&mut st, cap);
    let _ = frame(&rig, vec![], cap, &cfg, &mut st);
    let body = st.timeline_rect();
    let y = row_y(&st, cap, &cfg, 1);
    let pt = pos2(body.left() + body.width() * 0.5, y);
    let (out, _) = frame(&rig, hover(pt), cap, &cfg, &mut st);
    let n = st.hovered_run_len().expect("под курсором пачка");
    assert!(n > 1);
    let _ = out;
    let span0 = st.window_f64().1;
    let _ = frame(&rig, ev::click(pt, Modifiers::NONE), cap, &cfg, &mut st);
    let _ = finish(&rig, cap, &cfg, &mut st);
    assert!(
        st.window_f64().1 < span0 / 10.0,
        "клик по пачке приближает к ней"
    );
}

#[test]
fn search_dims_after_async_mask_acceptance_without_mouse_while_paused() {
    let cap = simple();
    let cfg = ProfConfig::default();
    let rig = Rig::new([1000.0, 700.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    fit_all(&mut st, &cap);
    common::open_navigation(&rig, &cap, &cfg, &mut st);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert_eq!(st.debug().dimmed_bars, 0);
    let search = st.search_rect();
    assert!(search.is_positive());
    let _ = frame(
        &rig,
        ev::click(search.center(), Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    // Ввод запрашивает фоновые данные; до принятия виден прежний контекст.
    let (out, _) = frame(&rig, ev::text("alp"), &cap, &cfg, &mut st);
    assert_eq!(st.search(), "alp");
    if st.search_mask_pending() {
        assert_eq!(st.applied_search(), "");
        assert_eq!(st.debug().dimmed_bars, 0, "pending сохраняет прежнюю маску");
    }
    assert!(out.repaint_delay() < std::time::Duration::from_secs(1));
    drop(settle(&rig, &cap, &cfg, &mut st));
    assert_eq!(st.search(), "alp");
    assert_eq!(st.applied_search(), "alp");
    assert!(!st.search_mask_pending());
    assert!(st.debug().dimmed_bars > 0, "принятая alp гасит beta/frame");
    let _ = frame(
        &rig,
        ev::key(egui::Key::Backspace, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    assert_eq!(st.search(), "al");
    if st.search_mask_pending() {
        assert_eq!(st.applied_search(), "alp");
    }
    drop(settle(&rig, &cap, &cfg, &mut st));
    assert_eq!(st.search(), "al");
    assert_eq!(st.applied_search(), "al");
    assert!(!st.search_mask_pending());
    assert!(st.debug().dimmed_bars > 0, "принятая al гасит beta/frame");
    assert!(st.is_paused(), "ожидание маски не меняет паузу приёма");
}

#[test]
fn open_zone_extends_to_capture_end() {
    let p = manual();
    let mut s = Slots::default();
    let outer = s.id("outer-open");
    let mut col = prof_core::Collector::new(p.clone());
    let g = p.zone_id(outer);
    p.advance(1000);
    for _ in 0..10 {
        zone(&p, &mut s, "step", MS);
        p.advance(10_000);
    }
    let _ = col.update();
    let cap = col.capture().clone();
    assert_eq!(cap.open_zones().count(), 1);
    let cfg = ProfConfig::default();
    let rig = Rig::new([1000.0, 500.0]);
    let mut st = ProfState::new();
    fit_all(&mut st, &cap);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let x_end = st.x_at_time(cap.end_ns() as f64).unwrap();
    let y = row_y(&st, &cap, &cfg, 0);
    let _ = frame(&rig, hover(pos2(x_end - 3.0, y)), &cap, &cfg, &mut st);
    let hz = st.hovered_zone().expect("открытая зона тянется до конца");
    let (_, z) = cap.find(hz).unwrap();
    assert!(z.is_open());
    drop(g);
}

#[test]
fn empty_capture_shows_placeholder() {
    let cap = Capture::new();
    let cfg = ProfConfig::default();
    let rig = Rig::new([800.0, 500.0]);
    let mut st = ProfState::new();
    let (out, ev) = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert!(out.has_text(&ProfTheme::dark().strings.empty));
    assert_eq!(ev, egui_prof::ProfEvents::default());
    let _ = frame(&rig, hover(pos2(400.0, 300.0)), &cap, &cfg, &mut st);
}

#[test]
fn tiny_and_zero_size_ui_do_not_panic() {
    let cap = simple();
    let theme = ProfTheme::dark();
    let bad = ProfConfig {
        row_h: f32::NAN,
        min_span_ns: f64::INFINITY,
        lod_px: 0.0,
        ..ProfConfig::default()
    };
    for cfg in [ProfConfig::default(), bad] {
        for size in [
            vec2(0.0, 0.0),
            vec2(1.0, 1.0),
            vec2(5.0, 3.0),
            vec2(40.0, 30.0),
            vec2(300.0, 60.0),
        ] {
            let rig = Rig::new([800.0, 600.0]);
            let mut st = ProfState::new();
            for events in [
                vec![],
                hover(pos2(2.0, 2.0)),
                ev::click(pos2(3.0, 20.0), Modifiers::NONE),
            ] {
                rig.frame(events, |ui| {
                    let r = Rect::from_min_size(Pos2::ZERO, size);
                    ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
                        let _ =
                            common::show_id(ui, Id::unique("tiny"), &cap, &cfg, &theme, &mut st);
                    });
                });
            }
        }
    }
}

#[test]
fn lane_order_is_stable_when_a_lane_goes_idle_and_pin_moves_it_up() {
    let p = manual();
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<()>();
    // Поток A пишет один раз и засыпает; поток B пишет дальше.
    let pa = p.clone();
    let a = std::thread::spawn(move || {
        let mut s = Slots::default();
        zone(&pa, &mut s, "a-work", MS);
        prof_core::current_thread_id()
    });
    let a_id = a.join().unwrap();
    let pb = p.clone();
    let b = std::thread::spawn(move || {
        let mut s = Slots::default();
        zone(&pb, &mut s, "b-work", MS);
        ready_tx.send(()).unwrap();
        rx.recv().unwrap();
        for _ in 0..5 {
            zone(&pb, &mut s, "b-work", MS);
        }
        prof_core::current_thread_id()
    });
    ready_rx.recv().unwrap();
    let mut col = prof_core::Collector::new(p.clone());
    let _ = col.update();
    let cfg = ProfConfig::default();
    let rig = Rig::new([1000.0, 600.0]);
    let mut st = ProfState::new();
    fit_all(&mut st, col.capture());
    let _ = frame(&rig, vec![], col.capture(), &cfg, &mut st);
    let order0 = st.lane_order().to_vec();
    assert_eq!(order0.len(), 2);
    assert_eq!(order0[0], a_id, "первым появился A");
    tx.send(()).unwrap();
    let b_id = b.join().unwrap();
    let _ = col.update();
    fit_all(&mut st, col.capture());
    let _ = frame(&rig, vec![], col.capture(), &cfg, &mut st);
    assert_eq!(
        st.lane_order(),
        &[a_id, b_id],
        "A простаивает, но остаётся первым"
    );
    assert!(st.lane_top(a_id).unwrap() < st.lane_top(b_id).unwrap());
    st.set_lane_pinned(b_id, true);
    let _ = frame(&rig, vec![], col.capture(), &cfg, &mut st);
    assert_eq!(st.lane_order(), &[b_id, a_id], "закреплённый — сверху");
    st.set_lane_hidden(a_id, true);
    let _ = frame(&rig, vec![], col.capture(), &cfg, &mut st);
    assert_eq!(st.lane_order(), &[b_id]);
}

#[test]
fn lane_height_comes_from_history_max_depth() {
    let p = manual();
    // Поток 1: глубокая зона в начале, потом только плоские. Поток 2 —
    // под ним; его верх не должен прыгать, когда глубокие зоны уходят из
    // окна.
    let p1 = p.clone();
    let t1 = std::thread::spawn(move || {
        let mut s = Slots::default();
        nest(&p1, &mut s, "deep", &[("d1", MS)], 1000);
        for _ in 0..5 {
            zone(&p1, &mut s, "flat", MS);
        }
        prof_core::current_thread_id()
    })
    .join()
    .unwrap();
    let p2 = p.clone();
    let t2 = std::thread::spawn(move || {
        let mut s = Slots::default();
        zone(&p2, &mut s, "other", 10 * MS);
        prof_core::current_thread_id()
    })
    .join()
    .unwrap();
    let cap = collect(&p).capture().clone();
    let cfg = ProfConfig::default();
    let rig = Rig::new([1000.0, 600.0]);
    let mut st = ProfState::new();
    fit_all(&mut st, &cap);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let gap = st.lane_top(t2).unwrap() - st.lane_top(t1).unwrap();
    assert_eq!(
        gap,
        cfg.lane_header_h + 2.0 * cfg.row_h + cfg.lane_gap,
        "высота — по наибольшей глубине"
    );
    // Окно только над плоскими зонами: высота дорожки та же.
    let end = cap.lane(t1).unwrap().last_ns();
    st.set_window(TimeRange::new(end - 2 * MS, end));
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert_eq!(st.lane_top(t2).unwrap() - st.lane_top(t1).unwrap(), gap);
    let _ = Vec2::ZERO;
}

#[test]
fn keyboard_zoom_pan_escape_and_f() {
    let cap = simple();
    let cfg = ProfConfig::default();
    let rig = Rig::new([1000.0, 700.0]);
    let mut st = ProfState::new();
    fit_all(&mut st, &cap);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let body = st.timeline_rect();
    let x = st
        .x_at_time(cap.start_ns() as f64 + 2.0 * MS as f64)
        .unwrap();
    let y = row_y(&st, &cap, &cfg, 1);
    let _ = frame(&rig, hover(pos2(x, y)), &cap, &cfg, &mut st);
    let (_, ev) = frame(
        &rig,
        ev::click(pos2(x, y), Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    assert!(ev.zone_selection_changed && ev.location_selection_changed);
    let sel = st.selected_zone().expect("выделено");
    let span0 = st.window_f64().1;
    let _ = frame(
        &rig,
        ev::key(egui::Key::F, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    let (_, z) = cap.find(sel).unwrap();
    let span_f = st.window_f64().1;
    assert!(span_f < span0 && span_f >= (z.end_ns - z.start_ns) as f64);
    let s0 = st.window_f64().0;
    let _ = frame(
        &rig,
        ev::key(egui::Key::ArrowRight, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert!(st.window_f64().0 > s0, "→ сдвигает вправо");
    let _ = frame(
        &rig,
        ev::key(egui::Key::ArrowUp, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = finish(&rig, &cap, &cfg, &mut st);
    assert!(st.window_f64().1 < span_f, "↑ приближает");
    // Выбор добавил в карточку блок объекта и сдвинул таймлайн: курсор — на
    // его новое место.
    let _ = frame(
        &rig,
        hover(st.timeline_rect().center()),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = frame(
        &rig,
        ev::key(egui::Key::Escape, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    assert!(st.selected_zone().is_none(), "Esc снимает выделение");
    let _ = body;
}

#[test]
fn double_click_zooms_to_zone_and_click_empty_clears() {
    let cap = simple();
    let cfg = ProfConfig::default();
    let rig = Rig::new([1000.0, 700.0]).dt(0.05);
    let mut st = ProfState::new();
    fit_all(&mut st, &cap);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let x = st
        .x_at_time(cap.start_ns() as f64 + 2.0 * MS as f64)
        .unwrap();
    let y = row_y(&st, &cap, &cfg, 1);
    let _ = frame(&rig, hover(pos2(x, y)), &cap, &cfg, &mut st);
    let _ = frame(
        &rig,
        ev::double_click(pos2(x, y), Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    let sel = st.selected_zone().expect("клик выделил");
    let _ = finish(&rig, &cap, &cfg, &mut st);
    let (_, z) = cap.find(sel).unwrap();
    let (s, span) = st.window_f64();
    assert!(s <= z.start_ns as f64 && s + span >= z.end_ns as f64);
    assert!(
        span < 1.2 * (z.end_ns - z.start_ns) as f64,
        "двойной клик — окно по зоне"
    );
    // Клик по пустому месту (заголовок дорожки — сворачивает; пусто — ниже
    // всех строк).
    let body = st.timeline_rect();
    let empty = pos2(body.center().x, body.bottom() - 3.0);
    let _ = frame(&rig, hover(empty), &cap, &cfg, &mut st);
    let _ = frame(&rig, ev::click(empty, Modifiers::NONE), &cap, &cfg, &mut st);
    assert!(st.selected_zone().is_none());
}
