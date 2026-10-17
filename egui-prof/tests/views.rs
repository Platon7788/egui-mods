//! Виды и панель целиком: две панели, синхронизация таблицы и таймлайна,
//! полоса кадров, пауза коллектора, флейм-граф, дерево, сообщения,
//! перерисовка, AccessKit.

mod common;

use std::time::Duration;

use common::{Slots, collect, frame, hover, manual, nest, zone};
use egui::{Id, Modifiers, Rect, UiBuilder, pos2, vec2};
use egui_prof::{LiveView, ProfConfig, ProfPanel, ProfState, ProfTheme, ProfView};
use egui_test_rig::{Rig, ev};
use prof_core::{Capture, Level, LiveCollector, TimeRange};

const MS: u64 = 1_000_000;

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

fn row_y(st: &ProfState, cap: &Capture, cfg: &ProfConfig, depth: usize) -> f32 {
    let tid = cap.lanes().next().expect("дорожка").thread_id();
    st.lane_top(tid).expect("дорожка видна")
        + cfg.lane_header_h
        + depth as f32 * cfg.row_h
        + cfg.row_h / 2.0
}

#[test]
fn two_panels_with_different_ids_do_not_collide() {
    let cap = simple();
    let cfg = ProfConfig::default();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1400.0, 600.0]);
    let mut a = ProfState::new();
    let mut b = ProfState::new();
    fit_all(&mut a, &cap);
    fit_all(&mut b, &cap);
    let draw = |events, a: &mut ProfState, b: &mut ProfState| {
        rig.frame(events, |ui| {
            let left = Rect::from_min_size(pos2(0.0, 0.0), vec2(700.0, 600.0));
            let right = Rect::from_min_size(pos2(700.0, 0.0), vec2(700.0, 600.0));
            ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
                let _ = common::show_id(ui, Id::unique("panel-a"), &cap, &cfg, &theme, a);
            });
            ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
                let _ = common::show_id(ui, Id::unique("panel-b"), &cap, &cfg, &theme, b);
            });
        })
    };
    let _ = draw(vec![], &mut a, &mut b);
    let out = draw(vec![], &mut a, &mut b);
    assert!(
        !out.texts().iter().any(|t| t.contains('🔥')),
        "egui не сообщает о коллизии id"
    );
    let x = a
        .x_at_time(cap.start_ns() as f64 + 2.0 * MS as f64)
        .unwrap();
    let y = row_y(&a, &cap, &cfg, 1);
    let _ = draw(common::hover(pos2(x, y)), &mut a, &mut b);
    let _ = draw(ev::click(pos2(x, y), Modifiers::NONE), &mut a, &mut b);
    assert!(a.selected_zone().is_some(), "клик выделил в панели A");
    assert!(b.selected_zone().is_none(), "панель B не затронута");
    assert!(a.timeline_rect().right() <= 700.0 && b.timeline_rect().left() >= 700.0);
}

#[test]
fn stats_table_and_timeline_selection_are_synced_both_ways() {
    let cap = simple();
    let cfg = ProfConfig::default();
    let rig = Rig::new([1000.0, 800.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    fit_all(&mut st, &cap);
    // Один инструмент за раз: сначала таймлайн (шаг «Область»), без вида
    // рядом.
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let _ = common::settle(&rig, &cap, &cfg, &mut st);
    assert!(st.timeline_rect().is_positive());
    assert!(!st.detail_rect().is_positive(), "вид не рядом с таймлайном");

    // Таймлайн → таблица: клик по alpha выделяет колсайт alpha.
    let x = st
        .x_at_time(cap.start_ns() as f64 + 2.0 * MS as f64)
        .unwrap();
    let y = row_y(&st, &cap, &cfg, 1);
    let _ = frame(&rig, hover(pos2(x, y)), &cap, &cfg, &mut st);
    let (_, ev1) = frame(
        &rig,
        ev::click(pos2(x, y), Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    assert!(ev1.location_selection_changed);
    let alpha = st.selected_location().expect("колсайт выделен");
    // Вид «Статистика» занимает всю область, выбор виден в её таблице.
    st.set_view(ProfView::Stats);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let out = common::settle(&rig, &cap, &cfg, &mut st);
    assert!(st.detail_rect().is_positive());
    assert!(!st.timeline_rect().is_positive(), "таймлайна рядом нет");
    assert_eq!(st.stats_rows().len(), 3, "frame, alpha, beta");
    let sel: Vec<usize> = st.stats_table().selected().collect();
    assert_eq!(sel.len(), 1);
    let row = st.stats_rows().nth(sel[0]).unwrap();
    assert_eq!(row.location, alpha, "строка таблицы — та же зона");

    // Таблица → таймлайн: клик по строке beta.
    let detail = st.detail_rect();
    let beta_hit = out
        .text_hits()
        .into_iter()
        .find(|h| h.text == "beta" && h.pos.y > detail.top())
        .expect("строка beta в таблице");
    let p = beta_hit.pos + vec2(4.0, beta_hit.galley.size().y / 2.0);
    let _ = frame(&rig, hover(p), &cap, &cfg, &mut st);
    let (_, ev2) = frame(&rig, ev::click(p, Modifiers::NONE), &cap, &cfg, &mut st);
    assert!(ev2.location_selection_changed);
    let beta = st.selected_location().unwrap();
    assert_ne!(beta, alpha);
    assert_eq!(cap.location(beta).unwrap().name, "beta");

    // Двойной клик — к исходнику.
    let rig2 = Rig::new([1000.0, 800.0]).dt(0.05);
    let _ = frame(&rig2, vec![], &cap, &cfg, &mut st);
    let _ = frame(&rig2, hover(p), &cap, &cfg, &mut st);
    let (_, ev3) = frame(
        &rig2,
        ev::double_click(p, Modifiers::NONE),
        &cap,
        &cfg,
        &mut st,
    );
    let link = ev3.go_to_source.expect("go_to_source");
    assert_eq!(link.location, beta);
    assert_eq!(link.file, "tests/view.rs");
}

#[test]
fn stats_are_throttled_and_keyed() {
    let cap = simple();
    let cfg = ProfConfig {
        stats_throttle_ms: 10_000.0,
        ..ProfConfig::default()
    };
    let rig = Rig::new([1000.0, 800.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    st.set_view(ProfView::Stats);
    fit_all(&mut st, &cap);
    for _ in 0..10 {
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    }
    // Готовность async-ответа не зависит от количества UI-кадров.
    let _ = common::settle(&rig, &cap, &cfg, &mut st);
    assert_eq!(
        st.debug().stats_rebuilds,
        1,
        "ключ не менялся — один пересчёт"
    );
    // Окно поменялось — пересчёт не раньше троттлинга.
    st.set_window(TimeRange::new(cap.start_ns(), cap.start_ns() + 4 * MS));
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert_eq!(st.debug().stats_rebuilds, 1);
    assert!(
        out.repaint_delay() <= Duration::from_secs(10),
        "дозапрошен кадр после троттлинга"
    );
}

#[test]
fn frame_bar_click_selects_frame_and_fits_window() {
    let p = manual();
    let mut s = Slots::default();
    let fid = s.id("frame");
    for i in 0..10u64 {
        p.frame(fid);
        zone(&p, &mut s, "work", (i + 1) * MS);
    }
    p.frame(fid);
    let cap = collect(&p).capture().clone();
    let fs = cap.main_frames().expect("кадры");
    assert_eq!(fs.len(), 10);
    let cfg = ProfConfig::default();
    let rig = Rig::new([1000.0, 600.0]);
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let bar = st.frame_bar_rect();
    assert!(bar.is_positive(), "полоса кадров есть");
    // Столбики стоят от левого края (по номерам кадров), по
    // `frame_bar_px` на кадр.
    let k = 6usize;
    let x = bar.left() + k as f32 * cfg.frame_bar_px + cfg.frame_bar_px / 2.0;
    let pt = pos2(x, bar.bottom() - 3.0);
    let _ = frame(&rig, hover(pt), &cap, &cfg, &mut st);
    let (_, ev) = frame(&rig, ev::click(pt, Modifiers::NONE), &cap, &cfg, &mut st);
    assert_eq!(ev.frame_selected, Some(fs.frame_number(k)));
    assert_eq!(
        ev.window_changed,
        Some(fs.frame(k).unwrap()),
        "цель перехода"
    );
    let _ = common::finish(&rig, &cap, &cfg, &mut st);
    let want = fs.frame(k).unwrap();
    assert_eq!(st.window(), want, "окно — ровно кадр");
    assert!(st.live_view() == LiveView::Detached);
}

#[test]
fn paused_panel_pauses_collector_and_history_does_not_grow() {
    let p = manual();
    let mut s = Slots::default();
    let live = LiveCollector::new(p.clone()).expect("поток приёма");
    let mut panel = ProfPanel::new(Id::unique("panel")).with_live(live);
    let rig = Rig::new([1000.0, 600.0]);
    // Синк должен существовать до записи: слив не воспроизводит события
    // для будущих подписчиков.
    zone(&p, &mut s, "work", MS);
    panel.live().unwrap().flush();
    let _ = rig.frame(vec![], |ui| {
        let _ = panel.show(ui);
    });
    let out = rig.frame(vec![], |ui| {
        let _ = panel.show(ui);
    });
    let zones0 = panel.live().unwrap().read().zone_count();
    assert_eq!(zones0, 1);
    let pause = out
        .find_text(&panel.theme.strings.workspace_pause)
        .expect("кнопка паузы");
    let at = pause.pos + pause.galley.size() / 2.0;
    let mut paused = None;
    let out = rig.frame(ev::click(at, Modifiers::NONE), |ui| {
        paused = panel.show(ui).pause_requested;
    });
    assert_eq!(paused, Some(true));
    assert!(panel.live().unwrap().is_paused());
    assert!(panel.state.is_paused());
    let _ = out;
    // Кадр клика egui ещё дорисовывает (анимация кнопки); дальше — тишина.
    let mut out = rig.frame(vec![], |ui| {
        let _ = panel.show(ui);
    });
    for _ in 0..30 {
        out = rig.frame(vec![], |ui| {
            let _ = panel.show(ui);
        });
    }
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "на паузе перерисовки нет"
    );
    for _ in 0..5 {
        for _ in 0..100 {
            zone(&p, &mut s, "work", 1000);
        }
        let _ = rig.frame(vec![], |ui| {
            let _ = panel.show(ui);
        });
    }
    let c = panel.live().unwrap();
    c.flush();
    assert_eq!(c.read().zone_count(), zones0, "история заморожена");
    assert!(
        c.stats().discarded_bytes > 0,
        "профайлер сливается и выбрасывается"
    );
    assert_eq!(
        p.recorder_stats().dropped_events,
        0,
        "буферы производителей не копятся"
    );
}

#[test]
fn no_polling_without_events() {
    let cap = simple();
    let rig = Rig::new([800.0, 500.0]);
    let mut st = ProfState::new();
    let live = ProfConfig::default();
    assert!(live.live);
    // Живой вид без событий данных: после затухания первых анимаций кадров
    // не заказывается вовсе — ни частотой записи, ни редким опросом.
    let mut out = frame(&rig, vec![], &cap, &live, &mut st).0;
    for _ in 0..120 {
        out = frame(&rig, vec![], &cap, &live, &mut st).0;
    }
    assert_eq!(out.repaint_delay(), Duration::MAX, "запись без событий");
    assert!(!st.is_animating());
    for _ in 0..30 {
        out = frame(&rig, vec![], &cap, &live, &mut st).0;
        assert_eq!(out.repaint_delay(), Duration::MAX, "и дальше ни кадра");
    }
    st.set_paused(true);
    let (out, _) = frame(&rig, vec![], &cap, &live, &mut st);
    assert_eq!(out.repaint_delay(), Duration::MAX);
    // Файл открывается в своём состоянии: после первых анимаций — только
    // по вводу.
    let file = ProfConfig {
        live: false,
        ..ProfConfig::default()
    };
    let mut fresh = ProfState::new();
    let mut out = frame(&rig, vec![], &cap, &file, &mut fresh).0;
    for _ in 0..120 {
        out = frame(&rig, vec![], &cap, &file, &mut fresh).0;
    }
    assert_eq!(out.repaint_delay(), Duration::MAX, "файл — только по вводу");
}

#[test]
fn flame_tree_and_messages_views_render_and_select() {
    let p = manual();
    let mut s = Slots::default();
    let msg = s.id("message");
    for i in 0..3 {
        nest(
            &p,
            &mut s,
            "root",
            &[("child", 2 * MS), ("other", MS)],
            1000,
        );
        p.message(
            msg,
            if i == 1 { Level::Warn } else { Level::Info },
            format_args!("msg {i}"),
        );
    }
    let cap = collect(&p).capture().clone();
    let cfg = ProfConfig::default();
    let rig = Rig::new([1100.0, 800.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    fit_all(&mut st, &cap);

    st.set_view(ProfView::Flame);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let out = common::settle(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.debug().flame_rebuilds, 1);
    let detail = st.detail_rect();
    let child = out
        .text_hits()
        .into_iter()
        .find(|h| h.text == "child" && h.pos.y > detail.top())
        .expect("узел child во флейм-графе");
    let pt = child.pos + vec2(2.0, 4.0);
    let _ = frame(&rig, hover(pt), &cap, &cfg, &mut st);
    let (_, ev) = frame(&rig, ev::click(pt, Modifiers::NONE), &cap, &cfg, &mut st);
    assert!(ev.location_selection_changed);
    assert_eq!(
        cap.location(st.selected_location().unwrap()).unwrap().name,
        "child"
    );

    st.set_view(ProfView::CallTree);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let out = common::settle(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.debug().tree_rebuilds, 1);
    assert!(out.has_text("root"), "корень дерева");
    assert!(out.has_text("child"), "корни раскрыты по умолчанию");

    st.set_view(ProfView::Messages);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let out = common::settle(&rig, &cap, &cfg, &mut st);
    assert!(out.has_text("msg 1") && out.has_text("WARN"));
    // Клик по сообщению центрирует окно на нём.
    let m = out.find_text("msg 2").unwrap();
    let pt = m.pos + vec2(3.0, 3.0);
    let _ = frame(&rig, hover(pt), &cap, &cfg, &mut st);
    let (_, ev) = frame(&rig, ev::click(pt, Modifiers::NONE), &cap, &cfg, &mut st);
    assert!(ev.window_changed.is_some());
    let _ = common::finish(&rig, &cap, &cfg, &mut st);
    let t = cap.lanes().next().unwrap().messages()[2].time_ns as f64;
    let (s0, span) = st.window_f64();
    assert!((s0 + span / 2.0 - t).abs() < 1.0);
}

#[test]
fn source_card_requests_pause_save_export_clear_and_view_switch() {
    let cap = simple();
    let cfg = ProfConfig::default();
    let theme = ProfTheme::dark();
    let s = &theme.strings;
    let rig = Rig::new([1300.0, 900.0]);
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    // Клик по `n`-й (сверху вниз) надписи `text` карточки.
    let click = |text: &str, nth: usize, st: &mut ProfState| {
        let (out, _) = frame(&rig, vec![], &cap, &cfg, st);
        let mut hits: Vec<_> = out
            .text_hits()
            .into_iter()
            .filter(|h| h.text == text)
            .collect();
        hits.sort_by(|a, b| a.pos.y.total_cmp(&b.pos.y));
        let h = hits
            .get(nth)
            .unwrap_or_else(|| panic!("нет «{text}» №{nth}: {:?}", out.texts()));
        let at = h.pos + h.galley.size() / 2.0;
        let _ = frame(&rig, hover(at), &cap, &cfg, st);
        frame(&rig, ev::click(at, Modifiers::NONE), &cap, &cfg, st).1
    };
    let ev = click(&s.workspace_pause, 0, &mut st);
    assert_eq!(ev.pause_requested, Some(true));
    assert!(st.is_paused());
    let ev = click(&s.workspace_resume, 0, &mut st);
    assert_eq!(ev.pause_requested, Some(false));
    assert!(click(&s.workspace_save, 0, &mut st).save_requested);
    assert!(click(&s.workspace_export, 0, &mut st).export_requested);
    // Очистка — с подтверждением: первая кнопка только спрашивает, вторая
    // (в строке вопроса, ниже первой) очищает.
    assert!(!click(&s.workspace_clear, 0, &mut st).clear_requested);
    assert!(click(&s.workspace_clear, 1, &mut st).clear_requested);
    // Вид переключается экспертным списком инструментов.
    let _ = click(&s.view_timeline, 0, &mut st);
    let ev = click(&s.view_stats, 0, &mut st);
    assert_eq!(ev.view_changed, Some(ProfView::Stats));
    assert_eq!(st.view(), ProfView::Stats);
}

#[test]
fn accesskit_labels_timeline() {
    let cap = simple();
    let cfg = ProfConfig::default();
    let rig = Rig::new([900.0, 600.0]).with_accesskit();
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    let update = out.accesskit_update().expect("AccessKit");
    let label = ProfTheme::dark().strings.a11y_timeline.to_string();
    assert!(
        update
            .nodes
            .iter()
            .any(|(_, n)| n.label().is_some_and(|l| l == label)),
        "узел таймлайна с подписью"
    );
}

#[test]
fn minimap_click_centers_window_and_frame_bar_drag_selects_range() {
    let p = manual();
    let mut s = Slots::default();
    let fid = s.id("frame");
    for _ in 0..40u64 {
        p.frame(fid);
        zone(&p, &mut s, "work", MS);
    }
    p.frame(fid);
    let cap = collect(&p).capture().clone();
    let cfg = ProfConfig::default();
    let rig = Rig::new([1000.0, 600.0]);
    let mut st = ProfState::new();
    st.set_window(TimeRange::new(cap.start_ns(), cap.start_ns() + 4 * MS));
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let mm = st.minimap_rect();
    assert!(mm.is_positive());
    let pt = pos2(mm.left() + mm.width() * 0.75, mm.center().y);
    let _ = frame(&rig, hover(pt), &cap, &cfg, &mut st);
    let (_, ev) = frame(&rig, ev::click(pt, Modifiers::NONE), &cap, &cfg, &mut st);
    assert!(ev.window_changed.is_some());
    let _ = common::finish(&rig, &cap, &cfg, &mut st);
    let (s0, span) = st.window_f64();
    let want = cap.start_ns() as f64 + 0.75 * (cap.end_ns() - cap.start_ns()) as f64;
    assert!((s0 + span / 2.0 - want).abs() < (cap.end_ns() - cap.start_ns()) as f64 / 500.0);
    assert!((span - 4.0 * MS as f64).abs() < 1.0, "длина окна сохранена");

    // Shift+перетаскивание по полосе кадров: диапазон кадров 10..=19
    // (без Shift — сдвиг полосы).
    let bar = st.frame_bar_rect();
    let fs = cap.main_frames().unwrap();
    let x_of = |k: usize| bar.left() + k as f32 * cfg.frame_bar_px + 1.0;
    let (a, b) = (
        pos2(x_of(10), bar.bottom() - 4.0),
        pos2(x_of(19), bar.bottom() - 4.0),
    );
    let _ = frame(&rig, hover(a), &cap, &cfg, &mut st);
    let theme = ProfTheme::dark();
    let mut last = egui_prof::ProfEvents::default();
    let _ = rig.drag(a, b, 4, Modifiers::SHIFT, |ui| {
        last = common::show_id(ui, Id::unique("prof"), &cap, &cfg, &theme, &mut st);
    });
    assert_eq!(last.frame_selected, Some(fs.frame_number(10)));
    let _ = common::finish(&rig, &cap, &cfg, &mut st);
    let w = st.window();
    assert_eq!(w.start_ns, fs.frame(10).unwrap().start_ns);
    assert_eq!(w.end_ns, fs.frame(19).unwrap().end_ns);
}

#[test]
fn window_history_back_and_forward() {
    let p = manual();
    let mut s = Slots::default();
    let fid = s.id("frame");
    for i in 0..10u64 {
        p.frame(fid);
        zone(&p, &mut s, "work", (i + 1) * MS);
    }
    p.frame(fid);
    let cap = collect(&p).capture().clone();
    let cfg = ProfConfig::default();
    let rig = Rig::new([1000.0, 600.0]);
    let mut st = ProfState::new();
    fit_all(&mut st, &cap);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let before = st.window();
    let bar = st.frame_bar_rect();
    let pt = pos2(
        bar.left() + 9.0 * cfg.frame_bar_px + 1.5,
        bar.bottom() - 3.0,
    );
    let _ = frame(&rig, hover(pt), &cap, &cfg, &mut st);
    let _ = frame(&rig, ev::click(pt, Modifiers::NONE), &cap, &cfg, &mut st);
    let _ = common::finish(&rig, &cap, &cfg, &mut st);
    let framed = st.window();
    assert_ne!(framed, before);
    let body = st.timeline_rect();
    let _ = frame(&rig, hover(body.center()), &cap, &cfg, &mut st);
    let _ = frame(
        &rig,
        ev::key(egui::Key::ArrowLeft, Modifiers::ALT),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = common::finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.window(), before, "Alt+← — прежнее окно");
    let _ = frame(
        &rig,
        ev::key(egui::Key::ArrowRight, Modifiers::ALT),
        &cap,
        &cfg,
        &mut st,
    );
    let _ = common::finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.window(), framed, "Alt+→ — снова кадр");
}

#[test]
fn live_panel_reads_background_ingest_pauses_and_clears() {
    use prof_core::LiveCollector;
    let p = manual();
    let mut s = Slots::default();
    let live = LiveCollector::new(p.clone()).expect("поток приёма");
    // Синк должен существовать до записи: слив не воспроизводит события
    // для будущих подписчиков, фоновый поток может опередить их подключение.
    zone(&p, &mut s, "work", MS);
    live.flush();
    let mut panel = ProfPanel::new(Id::unique("live-panel")).with_live(live);
    let rig = Rig::new([1000.0, 600.0]);
    let _ = rig.frame(vec![], |ui| {
        let _ = panel.show(ui);
    });
    let out = rig.frame(vec![], |ui| {
        let _ = panel.show(ui);
    });
    assert_eq!(panel.live().unwrap().read().zone_count(), 1);

    // Пауза панели — пауза живого коллектора: новые зоны выбрасываются.
    let pause = out
        .find_text(&panel.theme.strings.workspace_pause)
        .expect("кнопка паузы");
    let at = pause.pos + pause.galley.size() / 2.0;
    let mut paused = None;
    let _ = rig.frame(ev::click(at, Modifiers::NONE), |ui| {
        paused = panel.show(ui).pause_requested;
    });
    assert_eq!(paused, Some(true));
    assert!(panel.live().unwrap().is_paused());
    for _ in 0..50 {
        zone(&p, &mut s, "work", 1000);
    }
    panel.live().unwrap().flush();
    assert_eq!(
        panel.live().unwrap().read().zone_count(),
        1,
        "история заморожена"
    );

    // Запись и очистка из панели.
    panel.state.set_paused(false);
    let out = rig.frame(vec![], |ui| {
        let _ = panel.show(ui);
    });
    assert!(!panel.live().unwrap().is_paused());
    zone(&p, &mut s, "work", 1000);
    panel.live().unwrap().flush();
    assert_eq!(panel.live().unwrap().read().zone_count(), 2);
    let clear = out
        .find_text(&panel.theme.strings.workspace_clear)
        .expect("кнопка очистки");
    let at = clear.pos + clear.galley.size() / 2.0;
    let _ = rig.frame(ev::click(at, Modifiers::NONE), |ui| {
        let _ = panel.show(ui);
    });
    // Очистка — с подтверждением: вторая кнопка («Очистить» в строке
    // вопроса) очищает.
    let out = rig.frame(vec![], |ui| {
        let _ = panel.show(ui);
    });
    let confirm = out
        .text_hits()
        .into_iter()
        .filter(|h| h.text == panel.theme.strings.workspace_clear.as_ref())
        .max_by(|a, b| a.pos.y.total_cmp(&b.pos.y))
        .expect("подтверждение очистки");
    let at = confirm.pos + confirm.galley.size() / 2.0;
    let mut cleared = false;
    let _ = rig.frame(ev::click(at, Modifiers::NONE), |ui| {
        cleared = panel.show(ui).clear_requested;
    });
    assert!(cleared);
    assert_eq!(panel.live().unwrap().read().zone_count(), 0);
}

#[test]
fn live_panel_repaints_on_data_events_not_on_a_timer() {
    use prof_core::LiveCollector;
    let p = manual();
    let mut s = Slots::default();
    let live = LiveCollector::new(p.clone()).expect("поток приёма");
    // Синк должен существовать до записи: слив не воспроизводит события
    // для будущих подписчиков, фоновый поток может опередить их подключение.
    zone(&p, &mut s, "work", MS);
    live.flush();
    let mut panel = ProfPanel::new(Id::unique("event-panel")).with_live(live);
    let rig = Rig::new([1000.0, 600.0]);
    let mut out = rig.frame(vec![], |ui| {
        let _ = panel.show(ui);
    });
    for _ in 0..30 {
        out = rig.frame(vec![], |ui| {
            let _ = panel.show(ui);
        });
    }
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "нет новых данных — ни одного запланированного кадра"
    );
    // Новые данные — событие «история изменилась» заказывает кадр. Зона —
    // в рабочем потоке: записи потока UI панели (этого) кадр не заказывают
    // (самопрофилирование кадра не крутит кадры, см. tests/panel_events.rs).
    assert!(!rig.ctx().has_requested_repaint(), "до данных — тишина");
    {
        let p = p.clone();
        std::thread::spawn(move || {
            let mut s = Slots::default();
            zone(&p, &mut s, "work", 1000);
        })
        .join()
        .unwrap();
    }
    panel.live().unwrap().flush();
    // `flush` принимает всё записанное, но обработчик «история
    // изменилась» мог в этот момент выполняться в потоке приёма (он забрал
    // данные раньше) — тогда кадр заказывает он, чуть позже. Ждём события
    // (с пределом), не кадр по таймеру.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !rig.ctx().has_requested_repaint() && std::time::Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert!(
        rig.ctx().has_requested_repaint(),
        "данные пришли — кадр заказан событием, без таймера"
    );
}
