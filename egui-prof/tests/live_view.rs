//! Живой вид «ничего не ускользает» (аудит UI, этап 1): модель
//! Following / Held / Detached, полоса кадров по номерам кадров,
//! устойчивые шкалы Y, файл — вся история, событийность замершего вида.
//!
//! Первые тесты — доказательные тесты аудита (`slip.rs`: D1, D2, D4, D5,
//! D6) с обращёнными утверждениями: теперь они доказывают отсутствие
//! дефекта.

mod common;

use std::time::Duration;

use common::{Live, Slots, ctrl, frame, hover, manual, zone};
use egui::{Event, Id, Modifiers, Pos2, pos2, vec2};
use egui_prof::{
    FrameBarScale, LiveView, PlotScale, ProfConfig, ProfPanel, ProfState, ProfTheme, ProfView,
};
use egui_test_rig::{FrameOutput, Rig, ev};
use prof_core::format::{AllocRecord, BlockWriter};
use prof_core::{Capture, LiveCollector, Location, LocationId, Retention, TimeRange};

const MS: u64 = 1_000_000;

fn draw(
    rig: &Rig,
    events: Vec<Event>,
    live: &Live,
    cfg: &ProfConfig,
    st: &mut ProfState,
) -> (FrameOutput, egui_prof::ProfEvents) {
    frame(rig, events, live.cap(), cfg, st)
}

fn row_y(st: &ProfState, cap: &Capture, cfg: &ProfConfig, depth: usize) -> f32 {
    let tid = cap.lanes().next().unwrap().thread_id();
    st.lane_top(tid).unwrap() + cfg.lane_header_h + depth as f32 * cfg.row_h + cfg.row_h / 2.0
}

fn click_at(
    rig: &Rig,
    p: Pos2,
    live: &Live,
    cfg: &ProfConfig,
    st: &mut ProfState,
) -> egui_prof::ProfEvents {
    let _ = draw(rig, hover(p), live, cfg, st);
    draw(rig, ev::click(p, Modifiers::NONE), live, cfg, st).1
}

fn tail_gap(st: &ProfState, cap: &Capture) -> f64 {
    let (s, span) = st.window_f64();
    (s + span - (cap.last_event_ns() + 1) as f64).abs()
}

// ── Обращённые тесты аудита ─────────────────────────────────────────────

/// D1: клик по зоне в живом режиме отцепляет вид — выбранная зона не
/// уезжает, окно стоит, запись идёт.
#[test]
fn d1_selected_zone_stays_in_view_while_recording() {
    let mut live = Live::new();
    live.frames(20);
    let cfg = ProfConfig::default();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    assert_eq!(st.live_view(), LiveView::Following);
    let body = st.timeline_rect();
    let y = row_y(&st, live.cap(), &cfg, 0);
    let mut p = pos2(0.0, y);
    for k in 1..40 {
        p = pos2(body.left() + body.width() * k as f32 / 40.0, y);
        let _ = draw(&rig, hover(p), &live, &cfg, &mut st);
        if st.hovered_zone().is_some() {
            break;
        }
    }
    assert!(st.hovered_zone().is_some(), "зона под курсором");
    let (_, e) = draw(&rig, ev::click(p, Modifiers::NONE), &live, &cfg, &mut st);
    let z = st.selected_zone().expect("выбрали зону кликом");
    assert_eq!(st.live_view(), LiveView::Detached, "выбор отцепил вид");
    assert_eq!(e.live_view_changed, Some(LiveView::Detached));
    let w = st.window_f64();
    let zones = live.cap().zone_count();
    live.frames(10); // +160 мс записи
    let _ = draw(&rig, vec![Event::PointerGone], &live, &cfg, &mut st);
    assert!(live.cap().zone_count() > zones, "запись идёт");
    assert_eq!(st.window_f64(), w, "окно стоит");
    let (_, zz) = live.cap().find(z).expect("зона в истории");
    let end = zz.end_or(live.cap().last_event_ns()) as f64;
    assert!(
        end > w.0 && (z.start_ns as f64) < w.0 + w.1,
        "выбранная зона в окне"
    );
    assert_eq!(st.selected_zone(), Some(z));
}

/// D2: курсор над таймлайном удерживает окно — под неподвижным курсором
/// та же зона, хотя данные приходят; уход курсора — снова к хвосту.
#[test]
fn d2_hover_holds_the_window_and_leaving_resumes_following() {
    let mut live = Live::new();
    live.frames(20);
    let cfg = ProfConfig::default();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    let body = st.timeline_rect();
    let p = pos2(
        body.left() + body.width() * 0.4,
        row_y(&st, live.cap(), &cfg, 1),
    );
    let _ = draw(&rig, hover(p), &live, &cfg, &mut st);
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    let before = st.hovered_zone().expect("зона под курсором");
    assert_eq!(st.live_view(), LiveView::Held);
    let w = st.window_f64();
    for _ in 0..5 {
        live.frames(1);
        let _ = draw(&rig, vec![], &live, &cfg, &mut st);
        assert_eq!(st.hovered_zone(), Some(before), "та же зона под курсором");
        assert_eq!(st.window_f64(), w, "окно удержано");
        assert!(
            st.live_view() != LiveView::Detached,
            "удержание — не отцепление"
        );
    }
    let out = draw(&rig, vec![], &live, &cfg, &mut st).0;
    assert!(
        out.has_text(&ProfTheme::dark().strings.live_held),
        "пилюля «удержано»"
    );
    // Курсор ушёл — окно к хвосту в том же кадре.
    let (_, e) = draw(&rig, vec![Event::PointerGone], &live, &cfg, &mut st);
    assert_eq!(st.live_view(), LiveView::Following);
    assert_eq!(e.live_view_changed, Some(LiveView::Following));
    assert!(tail_gap(&st, live.cap()) < 1.0, "правый край — хвост");
}

/// D4: полоса кадров привязана к номерам кадров — та же точка после новых
/// кадров даёт тот же кадр (и в отцеплённом виде, и при следовании).
#[test]
fn d4_frame_bar_does_not_shift_under_the_cursor() {
    let mut live = Live::new();
    live.frames(50);
    let cfg = ProfConfig::default();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    let fb = st.frame_bar_rect();
    let p = pos2(fb.left() + 20.0 * cfg.frame_bar_px + 1.5, fb.center().y);
    let a = click_at(&rig, p, &live, &cfg, &mut st)
        .frame_selected
        .expect("кадр");
    assert_eq!(
        st.live_view(),
        LiveView::Detached,
        "выбор кадра отцепил вид"
    );
    live.frames(3);
    let b = click_at(&rig, p, &live, &cfg, &mut st)
        .frame_selected
        .expect("кадр");
    assert_eq!(a, b, "отцеплено: та же точка — тот же кадр");

    // При следовании полоса вписывает историю от первого кадра: новые
    // кадры встают справа и столбцы не сдвигают.
    st.go_live();
    let _ = draw(&rig, vec![Event::PointerGone], &live, &cfg, &mut st);
    live.frames(3);
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    assert_eq!(st.live_view(), LiveView::Following);
    let c = click_at(&rig, p, &live, &cfg, &mut st)
        .frame_selected
        .expect("кадр");
    assert_eq!(a, c, "следование: та же точка — тот же кадр");
}

/// D11: сжатая полоса (кадров больше, чем пикселей) — столбцы по номерам
/// кадров: новый кадр не меняет «худший» кадр столбца под курсором.
#[test]
fn compressed_frame_bar_columns_are_stable_by_frame_number() {
    let mut live = Live::new();
    live.frames(3000);
    let cfg = ProfConfig::default();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    let fb = st.frame_bar_rect();
    let p = pos2(fb.left() + fb.width() * 0.3 + 0.5, fb.center().y);
    let a = click_at(&rig, p, &live, &cfg, &mut st)
        .frame_selected
        .expect("столбец");
    for _ in 0..3 {
        st.go_live();
        let _ = draw(&rig, vec![Event::PointerGone], &live, &cfg, &mut st);
        live.frames(1);
        let _ = draw(&rig, vec![], &live, &cfg, &mut st);
        let b = click_at(&rig, p, &live, &cfg, &mut st)
            .frame_selected
            .expect("столбец");
        assert_eq!(a, b, "худший кадр столбца под курсором тот же");
    }
}

/// D9 (в `slip.rs` — `d5`): файл открывается всей историей, без
/// следования.
#[test]
fn d9_file_opens_fitted_to_the_whole_history() {
    let mut live = Live::new();
    live.frames(200); // 3.2 с
    let cfg = ProfConfig {
        live: false,
        ..ProfConfig::default()
    };
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    let cap = live.cap();
    assert_eq!(st.window(), cap.time_range());
    assert!(
        st.live_view() == LiveView::Detached,
        "файл не следует за хвостом"
    );
}

/// D6: масштаб отцепляет вид заметно — плашка «К живому +Δ»; клик по ней
/// или End — снова к хвосту.
#[test]
fn d6_zoom_detaches_with_indicator_and_end_or_pill_goes_live() {
    let mut live = Live::new();
    live.frames(30);
    let cfg = ProfConfig::default();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    let p = st.timeline_rect().center();
    let _ = draw(
        &rig,
        vec![
            Event::ModifiersChanged(ctrl()),
            Event::PointerMoved(p),
            ev::wheel(vec2(0.0, 3.0), ctrl()),
        ],
        &live,
        &cfg,
        &mut st,
    );
    let _ = draw(
        &rig,
        vec![Event::ModifiersChanged(Modifiers::NONE)],
        &live,
        &cfg,
        &mut st,
    );
    assert_eq!(st.live_view(), LiveView::Detached);
    // Масштаб анимирован — дождаться цели.
    let _ = common::finish(&rig, live.cap(), &cfg, &mut st);
    let w = st.window_f64();
    live.frames(30);
    let (out, _) = draw(&rig, vec![], &live, &cfg, &mut st);
    assert_eq!(st.window_f64(), w, "окно стоит");
    let pill = out
        .find_text(&theme.strings.go_live)
        .expect("плашка «К живому»");
    assert!(
        out.texts().iter().any(|t| t.starts_with('+')),
        "насколько запись ушла вперёд: {:?}",
        out.texts()
    );
    // Клик по плашке — к живому.
    let at = pill.pos + pill.galley.size() / 2.0;
    let _ = click_at(&rig, at, &live, &cfg, &mut st);
    // Окно едет к хвосту анимированно (со следующего кадра); курсор всё
    // ещё над таймлайном, но «к живому» удержание снимает.
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    assert!(st.is_animating(), "переход «к живому» анимирован");
    let _ = common::finish(&rig, live.cap(), &cfg, &mut st);
    assert_eq!(
        st.live_view(),
        LiveView::Following,
        "под курсором — не удержано"
    );
    assert!(tail_gap(&st, live.cap()) < 1.0);
    live.frames(2);
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    assert!(tail_gap(&st, live.cap()) < 1.0, "и едет дальше");

    // Отцепить кнопкой «Заморозить вид» в карточке и вернуть клавишей End.
    let (out, _) = draw(&rig, vec![Event::PointerGone], &live, &cfg, &mut st);
    let btn = out
        .find_text(&theme.strings.workspace_freeze)
        .expect("кнопка «Заморозить вид»");
    let at = btn.pos + btn.galley.size() / 2.0;
    let _ = click_at(&rig, at, &live, &cfg, &mut st);
    assert_eq!(st.live_view(), LiveView::Detached, "заморозить вид");
    let w = st.window_f64();
    live.frames(5);
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    assert_eq!(st.window_f64(), w);
    let _ = draw(&rig, hover(p), &live, &cfg, &mut st);
    let _ = draw(
        &rig,
        ev::key(egui::Key::End, Modifiers::NONE),
        &live,
        &cfg,
        &mut st,
    );
    let _ = common::finish(&rig, live.cap(), &cfg, &mut st);
    assert_eq!(st.live_view(), LiveView::Following);
    assert!(tail_gap(&st, live.cap()) < 1.0);
}

// ── Удержание истории ───────────────────────────────────────────────────

/// Окно, из-под которого удержание выбросило данные, — плашка «окно вне
/// хранимой истории» с «К живому» и «Вся история».
#[test]
fn evicted_window_shows_banner_and_goes_live() {
    let mut live = Live::new();
    live.c.set_retention(Retention {
        max_age_ns: Some(100 * MS),
        max_zones: None,
    });
    live.frames(10);
    let cfg = ProfConfig::default();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    st.detach();
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    assert!(!st.window_evicted());
    live.frames(20); // +320 мс: окно целиком старше удержания
    let (out, _) = draw(&rig, vec![], &live, &cfg, &mut st);
    assert!(st.window_evicted());
    assert!(
        out.has_text(&theme.strings.window_evicted),
        "{:?}",
        out.texts()
    );
    assert!(out.has_text(&theme.strings.fit));
    let hits: Vec<_> = out
        .text_hits()
        .into_iter()
        .filter(|h| h.text == theme.strings.go_live.as_ref())
        .collect();
    assert_eq!(hits.len(), 1, "одна кнопка «К живому» — в плашке");
    let at = hits[0].pos + hits[0].galley.size() / 2.0;
    let _ = click_at(&rig, at, &live, &cfg, &mut st);
    assert_eq!(st.live_view(), LiveView::Following);
    let (out, _) = draw(&rig, vec![Event::PointerGone], &live, &cfg, &mut st);
    assert!(!st.window_evicted());
    assert!(!out.has_text(&theme.strings.window_evicted));
}

// ── Событийность ────────────────────────────────────────────────────────

fn quiet_frames(rig: &Rig, live: &Live, cfg: &ProfConfig, st: &mut ProfState) -> FrameOutput {
    let mut out = draw(rig, vec![], live, cfg, st).0;
    for _ in 0..40 {
        if out.repaint_delay() == Duration::MAX {
            break;
        }
        out = draw(rig, vec![], live, cfg, st).0;
    }
    out
}

/// D8: опроса нет вовсе. Без событий данных не заказывается ни кадра:
/// ни при следовании, ни в отцеплённом окне, ни для файла.
#[test]
fn d8_no_polling_when_following_detached_or_file() {
    let mut live = Live::new();
    live.frames(40);
    let cfg = ProfConfig::default();
    assert!(cfg.live);
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let out = quiet_frames(&rig, &live, &cfg, &mut st);
    assert_eq!(st.live_view(), LiveView::Following);
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "следование без событий данных — без опроса"
    );
    let cap = live.cap();
    st.set_window(TimeRange::new(cap.start_ns(), cap.start_ns() + 50 * MS));
    let out = quiet_frames(&rig, &live, &cfg, &mut st);
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "окно в прошлом — без опроса"
    );
    // Файл, отцеплённый вид — тоже ни одного кадра.
    let file = ProfConfig {
        live: false,
        ..ProfConfig::default()
    };
    let mut st = ProfState::new();
    let out = quiet_frames(&rig, &live, &file, &mut st);
    assert_eq!(out.repaint_delay(), Duration::MAX);
}

/// D10: у стоящего окна в «осевшей» истории нижние виды не
/// пересчитываются от записи за его краем; при следовании — пересчёт.
#[test]
fn d10_views_of_a_frozen_window_do_not_rebuild_from_new_data() {
    let mut live = Live::new();
    live.frames(250); // 4 с — окно в начале «осело» (дальше settle_ns)
    let cfg = ProfConfig::default();
    let rig = Rig::new([1200.0, 800.0]);
    for view in [ProfView::Flame, ProfView::Stats, ProfView::CallTree] {
        let mut st = ProfState::new();
        st.set_view(view);
        let cap = live.cap();
        st.set_window(TimeRange::new(cap.start_ns(), cap.start_ns() + 100 * MS));
        let rebuilds = |st: &ProfState| {
            let d = st.debug();
            d.flame_rebuilds + d.stats_rebuilds + d.tree_rebuilds
        };
        let _ = rig.frame_dt(1.0, vec![], |ui| {
            let _ = common::show_id(
                ui,
                Id::unique("prof"),
                live.cap(),
                &cfg,
                &ProfTheme::dark(),
                &mut st,
            );
        });
        let _ = common::settle(&rig, live.cap(), &cfg, &mut st);
        let n0 = rebuilds(&st);
        assert!(n0 > 0, "{view:?} посчитан");
        for _ in 0..5 {
            live.frames(3);
            let _ = rig.frame_dt(0.5, vec![], |ui| {
                let _ = common::show_id(
                    ui,
                    Id::unique("prof"),
                    live.cap(),
                    &cfg,
                    &ProfTheme::dark(),
                    &mut st,
                );
            });
            let _ = common::settle(&rig, live.cap(), &cfg, &mut st);
        }
        assert_eq!(
            rebuilds(&st),
            n0,
            "{view:?}: запись за краем окна — без пересчёта"
        );
        // Следование — пересчёт по новым данным (с троттлингом).
        st.go_live();
        for _ in 0..3 {
            live.frames(3);
            let _ = rig.frame_dt(0.5, vec![], |ui| {
                let _ = common::show_id(
                    ui,
                    Id::unique("prof"),
                    live.cap(),
                    &cfg,
                    &ProfTheme::dark(),
                    &mut st,
                );
            });
            let _ = common::settle(&rig, live.cap(), &cfg, &mut st);
        }
        assert!(rebuilds(&st) > n0 + 1, "{view:?}: следование пересчитывает");
    }
}

/// Замерший живой вид при идущей записи (`ProfPanel::with_live`):
/// кадры — только по событиям новых данных, после них панель затихает;
/// нижний вид по окну не пересчитывается.
#[test]
fn frozen_live_panel_repaints_only_on_data_and_goes_quiet() {
    let p = manual();
    let mut s = Slots::default();
    let fid = s.id("frame");
    // Синк — до записи: слив не воспроизводит события для будущих подписчиков.
    let live = LiveCollector::new(p.clone()).expect("поток приёма");
    for _ in 0..250 {
        p.frame(fid);
        zone(&p, &mut s, "work", 16 * MS);
    }
    live.flush();
    let mut panel = ProfPanel::new(Id::unique("frozen")).with_live(live);
    panel.state.set_view(ProfView::Stats);
    let rig = Rig::new([1200.0, 800.0]);
    let show = |panel: &mut ProfPanel, dt: f64| {
        rig.frame_dt(dt, vec![], |ui| {
            let _ = panel.show(ui);
        })
    };
    let _ = show(&mut panel, 1.0 / 60.0);
    let cap_start = panel.live().unwrap().read().start_ns();
    panel
        .state
        .set_window(TimeRange::new(cap_start, cap_start + 100 * MS));
    let _ = show(&mut panel, 1.0);
    let out = common::settle_panel(&rig, &mut panel);
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "отцеплено, данных нет — тихо"
    );
    let stats0 = panel.state.debug().stats_rebuilds;
    let w = panel.state.window();
    assert!(
        stats0 > 0,
        "baseline — принятые данные, а не ожидающий первый worker"
    );
    let (_, accepted_range) = panel
        .state
        .analysis_result_context(ProfView::Stats)
        .expect("фоновая статистика принята до записи вне окна");
    assert_eq!(
        accepted_range,
        Some(w),
        "baseline относится к замершему окну"
    );
    for round in 0..5 {
        // Запись другого потока — событие, кадр заказан.
        let q = p.clone();
        std::thread::spawn(move || {
            let mut s = Slots::default();
            zone(&q, &mut s, "worker", MS);
        })
        .join()
        .unwrap();
        panel.live().unwrap().flush();
        // Событие приёма заказывает кадр (возможно, чуть позже `flush`).
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while !rig.ctx().has_requested_repaint() {
            assert!(
                std::time::Instant::now() < deadline,
                "раунд {round}: данные — событие"
            );
            std::thread::yield_now();
        }
        let mut out = show(&mut panel, 1.0 / 30.0);
        let mut frames = 1;
        while out.repaint_delay() != Duration::MAX {
            frames += 1;
            assert!(
                frames < 10,
                "замерший вид крутит кадры: {:?}",
                out.repaint_delay()
            );
            out = show(
                &mut panel,
                out.repaint_delay().as_secs_f64().max(1.0 / 60.0),
            );
        }
    }
    let out = common::settle_panel(&rig, &mut panel);
    assert_eq!(out.repaint_delay(), Duration::MAX, "панель снова затихла");
    assert!(panel.state.analysis_error(ProfView::Stats).is_none());
    assert_eq!(
        panel
            .state
            .analysis_result_context(ProfView::Stats)
            .unwrap()
            .1,
        Some(w),
        "конечная статистика относится к замершему окну"
    );
    assert_eq!(panel.state.window(), w, "окно стоит");
    assert_eq!(panel.state.live_view(), LiveView::Detached);
    assert_eq!(
        panel.state.debug().stats_rebuilds,
        stats0,
        "статистика окна не пересчитывается от записи за его краем"
    );
}

// ── Устойчивые шкалы Y ──────────────────────────────────────────────────

/// Захват с учётом памяти: 1 МБ занят с начала, на середине ещё 2 МБ
/// (×3); кадры по 16 мс, зона на кадр.
fn memory_capture() -> Capture {
    let mut cap = Capture::new();
    cap.set_settle_ns(0);
    let mut sys = BlockWriter::new();
    sys.begin(Vec::new(), 0, 0, 0);
    let frame_loc =
        Location::new("frame", "live_view.rs", 1, "live").with_role(prof_core::Role::Frame);
    sys.def_callsite(LocationId::from_raw(1), &frame_loc);
    sys.def_callsite(
        LocationId::from_raw(2),
        &Location::new("work", "live_view.rs", 2, "live"),
    );
    sys.def_thread(1, 100, "main");
    cap.ingest_block(&sys.finish());
    let mut w = BlockWriter::new();
    w.begin(Vec::new(), 1, 0, 0);
    let alloc = |ptr, size| AllocRecord {
        ptr,
        size,
        align: 8,
        ..AllocRecord::default()
    };
    for f in 0..200u64 {
        let t = 1_000_000 + f * 16 * MS;
        w.frame_mark(t, LocationId::from_raw(1));
        w.zone_begin(t + 100, LocationId::from_raw(2));
        if f == 0 {
            w.mem_alloc(t + 200, &alloc(0x10_0000, 1_000_000));
        }
        if f == 100 {
            w.mem_alloc(t + 200, &alloc(0x90_0000, 2_000_000));
        }
        w.zone_end(t + 10 * MS, false);
    }
    w.frame_mark(1_000_000 + 200 * 16 * MS, LocationId::from_raw(1));
    let mut snap = prof_core::Snapshot::new();
    snap.blocks.push(prof_core::WireBlock {
        stream_id: 1,
        bytes: w.finish(),
        ..prof_core::WireBlock::default()
    });
    cap.ingest(&snap);
    cap
}

#[test]
fn memory_lane_scale_is_stable_grows_at_once_and_shrinks_after_hold() {
    let cap = memory_capture();
    assert!(!cap.mem().is_empty(), "учёт памяти в захвате");
    let cfg = ProfConfig {
        live: false,
        ..ProfConfig::default()
    };
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let theme = ProfTheme::dark();
    let step = |st: &mut ProfState, dt: f64| {
        rig.frame_dt(dt, vec![], |ui| {
            let _ = common::show_id(ui, Id::unique("prof"), &cap, &cfg, &theme, st);
        })
    };
    let t0 = cap.start_ns();
    let early = TimeRange::new(t0 + 100 * MS, t0 + 600 * MS);
    st.set_window(early);
    let _ = step(&mut st, 1.0 / 60.0);
    let s_early = st.debug().mem_scale;
    assert!(
        (1_000_000..3_000_000).contains(&s_early),
        "шкала 1 МБ: {s_early}"
    );
    // Пан на пиксель (и на пол-окна) шкалу не меняет.
    let px = (early.len() as f64 / f64::from(st.timeline_rect().width())) as u64;
    for shift in [px, early.len() / 2] {
        st.set_window(TimeRange::new(early.start_ns + shift, early.end_ns + shift));
        let _ = step(&mut st, 1.0 / 60.0);
        assert_eq!(st.debug().mem_scale, s_early, "пан на {shift} нс");
    }
    // Рост ×3 — в том же кадре.
    let late = TimeRange::new(t0 + 2000 * MS, t0 + 2500 * MS);
    st.set_window(late);
    let _ = step(&mut st, 1.0 / 60.0);
    let s_late = st.debug().mem_scale;
    assert!(s_late >= 3_000_000, "шкала выросла сразу: {s_late}");
    // Назад к 1 МБ (ниже 40 %) — сжатие только после задержки.
    st.set_window(early);
    let _ = step(&mut st, 0.5);
    assert_eq!(st.debug().mem_scale, s_late, "сразу не сжимается");
    let _ = step(&mut st, 1.0);
    assert_eq!(st.debug().mem_scale, s_late);
    let _ = step(&mut st, 1.2);
    assert_eq!(
        st.debug().mem_scale,
        s_early,
        "после axis_shrink_ms — сжалась"
    );
    // Подпись оси — верх шкалы.
    let out = step(&mut st, 1.0 / 60.0);
    assert!(
        out.has_text(&egui_prof::fmt::bytes(s_early)),
        "{:?}",
        out.texts()
    );
}

/// Полоса кадров: по умолчанию шкала — 2 × бюджет (выброс её не
/// меняет, столбик выше — обрезан); `Auto` — по видимым столбикам.
#[test]
fn frame_bar_scale_is_budget_based_and_ignores_outliers() {
    let build = |outlier: bool| {
        let p = manual();
        let mut s = Slots::default();
        let fid = s.id("frame");
        for i in 0..40 {
            p.frame(fid);
            let d = if outlier && i == 20 {
                200 * MS
            } else {
                10 * MS
            };
            zone(&p, &mut s, "work", d);
        }
        p.frame(fid);
        common::collect(&p).capture().clone()
    };
    let rig = Rig::new([1200.0, 600.0]);
    let cfg = ProfConfig::default();
    let budget = (f64::from(cfg.frame_budget_ms) * 1e6) as u64;
    for outlier in [false, true] {
        let cap = build(outlier);
        let mut st = ProfState::new();
        let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
        assert_eq!(
            st.debug().frame_bar_scale_ns,
            2 * budget,
            "выброс: {outlier}"
        );
        let mut s = String::new();
        egui_prof::fmt::write_duration(&mut s, budget);
        assert!(out.has_text(&s), "подпись бюджета: {:?}", out.texts());
    }
    // `Auto` — по данным.
    let cap = build(true);
    let auto = ProfConfig {
        frame_bar_scale: FrameBarScale::Auto,
        ..ProfConfig::default()
    };
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &auto, &mut st);
    assert!(st.debug().frame_bar_scale_ns >= 200 * MS);
}

/// Графики: по умолчанию шкала — по окну (выброс вне окна не сплющивает
/// график); `PlotScale::History` — по всей истории.
#[test]
fn plot_scale_follows_the_window_and_history_mode_is_available() {
    let p = manual();
    let mut s = Slots::default();
    let plot = s.id("load");
    for i in 0..200u64 {
        let v = if i == 5 { 1e6 } else { (i % 10) as f64 + 1.0 };
        p.plot(plot, v);
        p.advance(MS);
    }
    let cap = common::collect(&p).capture().clone();
    assert_eq!(cap.series().len(), 1);
    let rig = Rig::new([1200.0, 600.0]);
    let late = TimeRange::new(cap.start_ns() + 100 * MS, cap.end_ns());
    let top_labels = |scale: PlotScale| {
        let cfg = ProfConfig {
            live: false,
            plot_scale: scale,
            ..ProfConfig::default()
        };
        let mut st = ProfState::new();
        st.set_window(late);
        let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
        out.texts()
    };
    let window = top_labels(PlotScale::Window);
    assert!(!window.iter().any(|t| t == "1000000"), "{window:?}");
    assert!(
        window.iter().any(|t| t == "10"),
        "верх шкалы окна: {window:?}"
    );
    let history = top_labels(PlotScale::History);
    assert!(history.iter().any(|t| t == "1000000"), "{history:?}");
    let fixed = top_labels(PlotScale::Fixed(-5.0, 50.0));
    assert!(
        fixed.iter().any(|t| t == "50") && fixed.iter().any(|t| t == "-5"),
        "{fixed:?}"
    );
}

// ── Аннотация из будущего: «сейчас» — последнее событие ─────────────────

const HOUR: u64 = 3_600_000 * MS;

/// Аннотация программы от «сейчас» на `ahead` нс вперёд.
fn annotate_ahead(live: &mut Live, ahead: u64) {
    let now = live.p.now_ticks();
    live.p.annotate(now, now + ahead, None, "план");
    let _ = live.c.update();
}

/// Зона «open» открыта 500 мс (последнее событие — конец вложенной
/// «tick»), аннотация кончается ещё через `ahead` нс.
fn open_zone_with_annotation(ahead: u64) -> (Capture, prof_core::ZoneRef, LocationId) {
    let p = manual();
    let mut s = Slots::default();
    let id = s.id("open");
    let mut col = prof_core::Collector::new(p.clone());
    let guard = p.zone_id(id);
    p.advance(499 * MS);
    zone(&p, &mut s, "tick", MS);
    let now = p.now_ticks();
    p.annotate(now, now + ahead, None, "план");
    let _ = col.update();
    let cap = col.capture().clone();
    drop(guard);
    let (lane, depth, z) = cap.open_zones().next().expect("открытая зона");
    assert_eq!(cap.last_event_ns() - z.start_ns, 500 * MS);
    assert_eq!(cap.end_ns() - cap.last_event_ns(), ahead);
    let zone = prof_core::ZoneRef {
        thread_id: lane.thread_id(),
        depth: u16::try_from(depth).unwrap(),
        start_ns: z.start_ns,
    };
    (cap, zone, id)
}

fn file_cfg() -> ProfConfig {
    ProfConfig {
        live: false,
        ..ProfConfig::default()
    }
}

/// Окно в секунду от начала открытой зоны: её конец — на середине.
fn second_from(zone: prof_core::ZoneRef) -> TimeRange {
    TimeRange::new(zone.start_ns, zone.start_ns + 1000 * MS)
}

/// Навести и подержать указатель дольше задержки подсказки.
fn hold(rig: &Rig, at: Pos2, cap: &Capture, cfg: &ProfConfig, st: &mut ProfState) -> FrameOutput {
    let _ = frame(rig, hover(at), cap, cfg, st);
    rig.set_dt(0.6);
    let _ = frame(rig, vec![], cap, cfg, st);
    let (out, _) = frame(rig, vec![], cap, cfg, st);
    rig.set_dt(1.0 / 60.0);
    out
}

/// Клик по надписи `text` (последней из одинаковых).
fn click_text(rig: &Rig, text: &str, cap: &Capture, cfg: &ProfConfig, st: &mut ProfState) {
    let (out, _) = frame(rig, vec![], cap, cfg, st);
    let hit = out
        .text_hits()
        .into_iter()
        .rfind(|h| h.text == text)
        .unwrap_or_else(|| panic!("нет «{text}»: {:?}", out.texts()));
    let at = hit.pos + hit.galley.rect.center().to_vec2();
    let _ = frame(rig, hover(at), cap, cfg, st);
    let _ = frame(rig, ev::click(at, Modifiers::NONE), cap, cfg, st);
}

/// Статистика, дерево, «Найти зону», подсказка и карточка объекта дают
/// открытой зоне 500 мс, а не час до конца аннотации.
#[test]
fn future_annotation_does_not_stretch_an_open_zone() {
    let (cap, zone, id) = open_zone_with_annotation(HOUR);
    let cfg = file_cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1500.0, 1000.0]);
    let state = |view| {
        let mut st = ProfState::new();
        st.set_view(view);
        st.set_window(second_from(zone));
        st.set_selection(Some(cap.time_range()));
        st.set_stats_scope(egui_prof::ViewScope::Selection);
        st.set_tree_scope(egui_prof::ViewScope::Selection);
        st.set_find_scope(egui_prof::ViewScope::Selection);
        st
    };

    let mut st = state(ProfView::Stats);
    let _ = common::settle(&rig, &cap, &cfg, &mut st);
    let row = st.stats_rows().find(|r| r.location == id).expect("строка");
    assert_eq!(row.total_ns, 500 * MS, "статистика");

    let mut st = state(ProfView::CallTree);
    let out = common::settle(&rig, &cap, &cfg, &mut st);
    let detail = st.detail_rect();
    let cells: Vec<_> = out
        .text_hits()
        .into_iter()
        .filter(|h| detail.contains(h.pos + h.galley.rect.center().to_vec2()))
        .collect();
    let name = cells.iter().find(|h| h.text == "open").expect("узел open");
    assert!(
        cells
            .iter()
            .any(|h| h.text == "500 ms" && (h.pos.y - name.pos.y).abs() < 8.0),
        "дерево: {:?}",
        out.texts()
    );

    let mut st = state(ProfView::FindZone);
    st.select_location(Some(id));
    let _ = common::settle(&rig, &cap, &cfg, &mut st);
    let hits = &st.find_result().expect("поиск").hits;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].duration_ns, 500 * MS, "поиск");

    // Подсказка над зоной и карточка выбранной.
    let mut st = state(ProfView::Timeline);
    st.select_zone(Some(zone));
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let body = st.timeline_rect();
    let y = row_y(&st, &cap, &cfg, 0);
    let at = pos2(body.left() + body.width() * 0.25, y);
    let texts = hold(&rig, at, &cap, &cfg, &mut st).texts();
    let s = &theme.strings;
    let tip = format!("{} 500 ms · {} 499 ms", s.total, s.self_time);
    assert!(texts.iter().any(|t| t.starts_with(&tip)), "{texts:?}");
    let has = |want: &str| texts.iter().any(|t| t == want);
    assert!(
        has(&format!("{}: 500 ms", s.workspace_inclusive)),
        "{texts:?}"
    );
    assert!(
        has(&format!("{}: 499 ms", s.workspace_self_time)),
        "{texts:?}"
    );
    assert!(
        has(&format!("{}: 0.000000 s – 0.500000 s", s.workspace_range)),
        "{texts:?}"
    );

    // На таймлайне правее последнего события зоны нет.
    let after = pos2(body.left() + body.width() * 0.75, y);
    let _ = frame(&rig, hover(after), &cap, &cfg, &mut st);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert_eq!(st.hovered_zone(), None, "зона кончилась на середине окна");
    let _ = frame(&rig, hover(at), &cap, &cfg, &mut st);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert_eq!(st.hovered_zone(), Some(zone));
}

/// Все пути «приблизить зону» показывают её, а не час пустоты.
#[test]
fn zooming_to_an_open_zone_stops_at_the_last_event() {
    let (cap, zone, id) = open_zone_with_annotation(HOUR);
    let cfg = file_cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1500.0, 1000.0]);
    // Зону выбираем до замера: её карточка сдвигает таймлайн вниз.
    let start = |selected| {
        let mut st = ProfState::new();
        st.set_window(second_from(zone));
        st.select_zone(selected);
        let _ = frame(&rig, vec![Event::PointerGone], &cap, &cfg, &mut st);
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        let body = st.timeline_rect();
        let at = pos2(body.left() + body.width() * 0.25, row_y(&st, &cap, &cfg, 0));
        (st, at)
    };
    let check = |st: &mut ProfState, what: &str| {
        let _ = common::finish(&rig, &cap, &cfg, st);
        let w = st.window();
        assert!(
            w.start_ns <= zone.start_ns && w.end_ns >= cap.last_event_ns(),
            "{what}: зона в окне {w:?}"
        );
        assert!(w.len() <= 1001 * MS, "{what}: окно {w:?}");
    };

    let (mut st, at) = start(Some(zone));
    let _ = frame(&rig, hover(at), &cap, &cfg, &mut st);
    assert_eq!(st.hovered_zone(), Some(zone), "курсор на зоне");
    let key = ev::key(egui::Key::F, Modifiers::NONE);
    let _ = frame(&rig, key, &cap, &cfg, &mut st);
    check(&mut st, "клавиша F");
    assert!(st.window().len() < 600 * MS, "F вписал зону");

    let (mut st, at) = start(None);
    let _ = frame(&rig, hover(at), &cap, &cfg, &mut st);
    let events = ev::double_click(at, Modifiers::NONE);
    let _ = frame(&rig, events, &cap, &cfg, &mut st);
    check(&mut st, "двойной клик");
    assert!(st.window().len() < 600 * MS, "двойной клик вписал зону");

    let (mut st, at) = start(None);
    let _ = frame(&rig, hover(at), &cap, &cfg, &mut st);
    let events = ev::right_click(at, Modifiers::NONE);
    let _ = frame(&rig, events, &cap, &cfg, &mut st);
    click_text(&rig, &theme.strings.zoom_to, &cap, &cfg, &mut st);
    check(&mut st, "меню зоны");
    assert!(st.window().len() < 600 * MS, "меню вписало зону");

    // F3: зона помещается в окно — окно той же длины, зона посередине.
    let (mut st, at) = start(None);
    st.set_search("open");
    let _ = common::settle(&rig, &cap, &cfg, &mut st);
    let _ = frame(&rig, hover(at), &cap, &cfg, &mut st);
    let key = ev::key(egui::Key::F3, Modifiers::NONE);
    let _ = frame(&rig, key, &cap, &cfg, &mut st);
    let _ = common::settle(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.selected_zone(), Some(zone), "поиск нашёл зону");
    check(&mut st, "следующее совпадение");

    // «Найти зону»: предыдущий экземпляр от середины окна.
    let (mut st, _) = start(None);
    st.set_view(ProfView::FindZone);
    st.select_location(Some(id));
    let _ = common::settle(&rig, &cap, &cfg, &mut st);
    let prev = egui_icons::icons::ICON_CHEVRON_LEFT.codepoint;
    click_text(&rig, prev, &cap, &cfg, &mut st);
    assert_eq!(st.selected_zone(), Some(zone), "переход к экземпляру");
    check(&mut st, "«Найти зону»");
    assert!(st.window().len() < 600 * MS, "переход вписал зону");

    // Кнопка «К зоне» блока навигации.
    let (mut st, _) = start(Some(zone));
    common::open_navigation(&rig, &cap, &cfg, &mut st);
    click_text(&rig, &theme.strings.fit_selection, &cap, &cfg, &mut st);
    check(&mut st, "кнопка «К зоне»");
    assert!(st.window().len() < 600 * MS, "кнопка вписала зону");
}

/// Живой вид стоит у последнего события, а не у конца аннотации; «+Δ»
/// отцеплённого вида — насколько ушла запись.
#[test]
fn following_and_lag_ignore_a_future_annotation() {
    let mut live = Live::new();
    live.frames(20);
    annotate_ahead(&mut live, HOUR);
    let cfg = ProfConfig::default();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    for _ in 0..3 {
        let _ = draw(&rig, vec![], &live, &cfg, &mut st);
        assert_eq!(st.live_view(), LiveView::Following);
        assert!(tail_gap(&st, live.cap()) < 1.0, "{:?}", st.window());
        assert!(st.debug().bars > 0, "новые кадры видны");
        live.frames(5);
    }
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    st.detach();
    live.frames(10); // +160 мс
    let (out, _) = draw(&rig, vec![], &live, &cfg, &mut st);
    assert!(out.has_text("+160 ms"), "{:?}", out.texts());
}

/// Стоящее окно, чьи данные ещё приходят, не считается осевшим из-за
/// аннотации в будущем: статистика окна и выделения обновляется.
#[test]
fn future_annotation_does_not_freeze_unfinished_views() {
    use egui_prof::ViewScope;
    for scope in [ViewScope::Window, ViewScope::Selection] {
        let mut live = Live::new();
        let work = live.s.id("work");
        live.frames(20); // 320 мс
        annotate_ahead(&mut live, HOUR);
        let cfg = ProfConfig::default();
        let rig = Rig::new([1200.0, 800.0]).dt(0.5);
        let mut st = ProfState::new();
        st.set_view(ProfView::Stats);
        st.set_stats_scope(scope);
        let start = live.cap().start_ns();
        let range = TimeRange::new(start, start + 1000 * MS);
        if scope == ViewScope::Window {
            st.set_window(range);
        } else {
            // Окно — другое: обновиться должно само выделение.
            st.set_window(TimeRange::new(start, start + MS));
            st.set_selection(Some(range));
        }
        let count = |st: &ProfState| {
            let row = st.stats_rows().find(|r| r.location == work);
            row.map(|r| r.count)
        };
        let _ = common::settle(&rig, live.cap(), &cfg, &mut st);
        assert_eq!(count(&st), Some(20), "{scope:?}");
        live.frames(10);
        for _ in 0..2 {
            let _ = draw(&rig, vec![], &live, &cfg, &mut st);
            let _ = common::settle(&rig, live.cap(), &cfg, &mut st);
        }
        assert_eq!(st.live_view(), LiveView::Detached);
        assert_eq!(count(&st), Some(30), "{scope:?}: новые данные учтены");
    }
}

/// До аннотации можно дойти: «вся история» всеми способами включает её,
/// миникарта доходит до неё, а окно у неё не «вне истории».
#[test]
fn future_annotation_stays_reachable() {
    let (cap, zone, _) = open_zone_with_annotation(HOUR);
    let theme = ProfTheme::dark();
    let rig = Rig::new([1200.0, 700.0]);
    let all = cap.time_range();
    assert_eq!(all.end_ns, cap.end_ns() + 1, "конец входит");

    // Файл открывается всей историей; End — к её концу.
    let cfg = file_cfg();
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert_eq!(st.window(), all, "файл — вся история");
    st.set_window(second_from(zone));
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let _ = frame(
        &rig,
        hover(st.timeline_rect().center()),
        &cap,
        &cfg,
        &mut st,
    );
    let key = ev::key(egui::Key::End, Modifiers::NONE);
    let _ = frame(&rig, key, &cap, &cfg, &mut st);
    let _ = common::finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.window().end_ns, all.end_ns, "End");

    let cfg = ProfConfig::default();
    let start = || {
        let mut st = ProfState::new();
        st.set_window(second_from(zone));
        let _ = frame(&rig, vec![Event::PointerGone], &cap, &cfg, &mut st);
        st
    };
    let mut st = start();
    let _ = frame(
        &rig,
        hover(st.timeline_rect().center()),
        &cap,
        &cfg,
        &mut st,
    );
    let key = ev::key(egui::Key::Z, Modifiers::NONE);
    let _ = frame(&rig, key, &cap, &cfg, &mut st);
    let _ = common::finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.window(), all, "Z");

    let mut st = start();
    common::open_navigation(&rig, &cap, &cfg, &mut st);
    click_text(&rig, &theme.strings.fit, &cap, &cfg, &mut st);
    let _ = common::finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.window(), all, "кнопка «Вся история»");

    // Область «История» карточки — вместе с аннотацией.
    let mut st = start();
    st.set_view(ProfView::Stats);
    st.set_stats_scope(egui_prof::ViewScope::History);
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    let range = &theme.strings.workspace_range;
    let label = format!("{range}: 0.000000 s – 3600.500000 s");
    assert!(out.has_text(&label), "{:?}", out.texts());

    // Миникарта: край — время аннотации, щелчок ведёт к ней, двойной —
    // вся история.
    let mut st = start();
    let map = st.minimap_rect();
    let edge = pos2(map.right() - 1.0, map.center().y);
    let near = all.len() as f64 / 300.0;
    let _ = frame(&rig, hover(edge), &cap, &cfg, &mut st);
    let t = st.hover_time().expect("курсор над миникартой");
    assert!((all.end_ns as f64 - t).abs() < near, "курсор у края: {t}");
    let events = ev::click(edge, Modifiers::NONE);
    let _ = frame(&rig, events, &cap, &cfg, &mut st);
    let _ = common::finish(&rig, &cap, &cfg, &mut st);
    let (s, l) = st.window_f64();
    assert!((all.end_ns as f64 - (s + l / 2.0)).abs() < near, "щелчок");
    let mut st = start();
    let events = ev::double_click(edge, Modifiers::NONE);
    let _ = frame(&rig, events, &cap, &cfg, &mut st);
    let _ = common::finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.window(), all, "двойной щелчок по миникарте");

    // Окно между последним событием и концом аннотации — в истории, и
    // перетаскивание не возвращает его к последнему событию.
    let mut st = ProfState::new();
    let late = TimeRange::new(all.end_ns - 1000 * MS, all.end_ns);
    st.set_window(late);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert!(!st.window_evicted(), "до аннотации дойти можно");
    let from = st.timeline_rect().center();
    let _ = rig.drag(from, from + vec2(20.0, 0.0), 30, Modifiers::NONE, |ui| {
        let _ = common::show(ui, &cap, &cfg, &mut st);
    });
    let _ = common::finish(&rig, &cap, &cfg, &mut st);
    let w = st.window();
    assert!(
        w.start_ns.abs_diff(late.start_ns) < 1000 * MS,
        "окно осталось у аннотации: {w:?}"
    );

    // Позже аннотации истории нет; «Вся история» плашки включает её.
    let mut st = ProfState::new();
    let past = TimeRange::new(all.end_ns + 1000 * MS, all.end_ns + 2000 * MS);
    st.set_window(past);
    let _ = frame(&rig, vec![Event::PointerGone], &cap, &cfg, &mut st);
    assert!(st.window_evicted());
    click_text(&rig, &theme.strings.fit, &cap, &cfg, &mut st);
    let _ = common::finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.window(), all, "«Вся история» плашки");
}

/// Возраст живого выделения («≥») — до последнего события.
#[test]
fn age_of_a_live_allocation_ignores_a_future_annotation() {
    let mut w = BlockWriter::new();
    w.begin(Vec::new(), 1, 0, 0);
    w.zone_begin(0, LocationId::from_raw(1));
    let record = AllocRecord {
        ptr: 0x10_0000,
        size: 1024,
        align: 8,
        ..AllocRecord::default()
    };
    w.mem_alloc(MS, &record);
    w.zone_end(501 * MS, false);
    w.annotation(501 * MS, 501 * MS + HOUR, None, "план");
    let mut snap = prof_core::Snapshot::new();
    snap.blocks.push(prof_core::WireBlock {
        stream_id: 1,
        bytes: w.finish(),
        ..prof_core::WireBlock::default()
    });
    let mut cap = Capture::new();
    cap.set_settle_ns(0);
    cap.ingest(&snap);
    assert_eq!(cap.end_ns() - cap.last_event_ns(), HOUR);
    let cfg = file_cfg();
    let rig = Rig::new([1500.0, 1000.0]);
    let mut st = ProfState::new();
    st.set_view(ProfView::Memory);
    st.set_memory_tab(egui_prof::MemoryTab::Allocations);
    let out = common::settle(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.memory_alloc_count(), Some(1));
    assert!(out.has_text("≥500 ms"), "{:?}", out.texts());
}

/// Событие в самый последний момент истории — внутри «всей истории»: и
/// окно открытого файла, и `End` его захватывают.
#[test]
fn whole_history_window_holds_the_last_event() {
    let mut w = BlockWriter::new();
    let id = LocationId::from_raw(1);
    w.begin(Vec::new(), 1, 0, 0);
    for t in [0, 500 * MS] {
        w.zone_begin(t, id);
        w.zone_end(t, false);
    }
    let mut cap = Capture::new();
    cap.ingest_block(&w.finish());
    assert_eq!(cap.end_ns(), 500 * MS);
    let (cfg, rig) = (file_cfg(), Rig::new([1200.0, 700.0]));
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert_eq!(cap.stats(st.window())[0].count, 2, "файл");

    st.set_window(TimeRange::new(0, 10 * MS));
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let at = st.timeline_rect().center();
    let _ = frame(&rig, hover(at), &cap, &cfg, &mut st);
    let key = ev::key(egui::Key::End, Modifiers::NONE);
    let _ = frame(&rig, key, &cap, &cfg, &mut st);
    let _ = common::finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(cap.stats(st.window())[0].count, 1, "End");
}

/// Живой вид за хвостом, а программа замолчала: последнее событие в окне,
/// и пауза его не теряет. Окно при этом стоит, а с новыми событиями едет
/// ровно на прошедшее время, не меняя ширины.
#[test]
fn following_window_holds_the_last_event() {
    let mut w = BlockWriter::new();
    let id = LocationId::from_raw(1);
    w.begin(Vec::new(), 1, 0, 0);
    for t in [499 * MS, 500 * MS] {
        w.zone_begin(t, id);
        w.zone_end(t, false);
    }
    let mut cap = Capture::new();
    cap.ingest_block(&w.finish());
    let (cfg, rig) = (ProfConfig::default(), Rig::new([1200.0, 700.0]));
    let mut st = ProfState::new();
    let _ = common::settle(&rig, &cap, &cfg, &mut st);
    let shown = st.window_f64();
    for _ in 0..5 {
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        assert_eq!(st.live_view(), LiveView::Following);
        assert_eq!(st.window_f64(), shown, "тишина");
        assert_eq!(cap.stats(st.window())[0].count, 2, "тишина");
    }
    for (seq, t) in [(1, 501 * MS), (2, 501 * MS + 1), (3, 520 * MS)] {
        w.begin(Vec::new(), 1, seq, 0);
        w.zone_begin(t, id);
        w.zone_end(t, false);
        cap.ingest_block(&w.finish());
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        let moved = (t - 500 * MS) as f64;
        assert_eq!(st.window_f64(), (shown.0 + moved, shown.1), "{t}");
        assert_eq!(cap.stats(st.window())[0].count, 2 + seq, "{t}");
    }
    let shown = st.window_f64();
    st.set_paused(true);
    for _ in 0..5 {
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        assert_eq!(st.window_f64(), shown, "пауза");
        assert_eq!(cap.stats(st.window())[0].count, 5, "пауза");
    }
}

/// История длиннее `max_span_ns` (сутки против часа) видна целиком: и
/// «вся история», и отъезд колесом; следующий жест не прыгает, а
/// наносекунды в конце суток стоят на своих пикселях.
#[test]
fn history_longer_than_max_span_is_shown_whole() {
    let mut w = BlockWriter::new();
    let id = LocationId::from_raw(1);
    let day = 24 * HOUR;
    w.begin(Vec::new(), 1, 0, 0);
    w.zone_begin(0, id);
    w.zone_end(MS, false);
    w.zone_begin(day - 1000, id);
    w.zone_end(day, false);
    let mut cap = Capture::new();
    cap.ingest_block(&w.finish());
    let all = TimeRange::new(0, day + 1);
    assert_eq!(cap.time_range(), all);
    let rig = Rig::new([1200.0, 700.0]);

    // Файл открывается целиком, и второй кадр окно не сжимает.
    let mut st = ProfState::new();
    for _ in 0..2 {
        let _ = frame(&rig, vec![], &cap, &file_cfg(), &mut st);
        assert_eq!(st.window(), all, "файл");
    }

    let cfg = ProfConfig::default();
    assert!(cfg.max_span_ns < day as f64);
    let mut st = ProfState::new();
    st.set_window(TimeRange::new(day / 2, day / 2 + MS));
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let at = st.timeline_rect().center();
    let _ = frame(&rig, hover(at), &cap, &cfg, &mut st);
    let key = ev::key(egui::Key::Z, Modifiers::NONE);
    let _ = frame(&rig, key, &cap, &cfg, &mut st);
    let _ = common::finish(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.window(), all, "Z");

    // Один щелчок колеса — плавно от суток, а не прыжок к часу.
    let wheel = |st: &mut ProfState, dy: f32| {
        let e = ev::wheel(vec2(0.0, dy), Modifiers::NONE);
        let _ = frame(&rig, vec![e], &cap, &cfg, st);
        let _ = common::finish(&rig, &cap, &cfg, st);
        st.window_f64().1
    };
    let near = wheel(&mut st, 50.0);
    assert!(near < day as f64 && near > day as f64 * 0.5, "{near}");
    for _ in 0..20 {
        let _ = wheel(&mut st, 200.0);
    }
    assert!(st.window_f64().1 < cfg.max_span_ns);
    for _ in 0..40 {
        let _ = wheel(&mut st, -200.0);
    }
    assert!(
        (st.window_f64().1 - all.len() as f64).abs() < 1.0,
        "колесо вернуло сутки"
    );

    // Микросекунда в конце суток: края зоны — с точностью до пикселя.
    st.set_window(TimeRange::new(day - 2000, day));
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let r = st.timeline_rect();
    let x = st.x_at_time((day - 1000) as f64).expect("в окне");
    assert!(
        (x - r.center().x).abs() < 0.5,
        "{x} против {}",
        r.center().x
    );
    let t = st.time_at_x(r.center().x).expect("в окне");
    assert!((t - (day - 1000) as f64).abs() < 1.0, "{t}");
    let y = row_y(&st, &cap, &cfg, 0);
    let mut hit = |x: f32| {
        let _ = frame(&rig, hover(pos2(x, y)), &cap, &cfg, &mut st);
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        st.hovered_zone().map(|z| z.start_ns)
    };
    assert_eq!(hit(r.center().x - 2.0), None);
    assert_eq!(hit(r.center().x + 2.0), Some(day - 1000));
}

/// Удержание срезало историю посреди перехода «вся история»: окно доезжает
/// до показанного и не сжимается, пока масштаб не сменит пользователь.
#[test]
fn eviction_does_not_shrink_the_shown_window() {
    let mut live = Live::new();
    live.c.set_retention(Retention {
        max_age_ns: None,
        max_zones: None,
    });
    for _ in 0..3 {
        live.frames(1);
        live.p.advance(HOUR);
    }
    live.frames(1);
    let all = live.cap().time_range();
    assert!(all.len() > 3 * HOUR);
    let cfg = ProfConfig::default();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    st.set_window(TimeRange::new(all.end_ns - 1000 * MS, all.end_ns));
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    let at = st.timeline_rect().center();
    let _ = draw(&rig, hover(at), &live, &cfg, &mut st);
    let key = ev::key(egui::Key::Z, Modifiers::NONE);
    let _ = draw(&rig, key, &live, &cfg, &mut st);
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    assert!(st.is_animating());

    live.c.set_retention(Retention {
        max_age_ns: Some(3 * HOUR / 2),
        max_zones: None,
    });
    live.frames(1);
    let left = live.cap().time_range().len();
    assert!(left > HOUR && left < 2 * HOUR, "срезано: {left}");
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    assert!(st.is_animating(), "переход продолжается");
    let _ = common::finish(&rig, live.cap(), &cfg, &mut st);
    assert_eq!(st.window(), all, "показано то, что просили");
    live.frames(1);
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    assert_eq!(st.window(), all, "и стоит дальше");

    // Пользователь приблизил и отъехал: предел — нынешняя история.
    let left = live.cap().time_range().len();
    for dy in [600.0, -200.0, -200.0, -200.0, -200.0, -200.0, -200.0] {
        let e = ev::wheel(vec2(0.0, dy), Modifiers::NONE);
        let _ = draw(&rig, vec![e], &live, &cfg, &mut st);
        let _ = common::finish(&rig, live.cap(), &cfg, &mut st);
    }
    let len = st.window_f64().1;
    assert!((len - left as f64).abs() < 1.0, "{len} против {left}");
}

/// «Назад» к окну «вся история», которую с тех пор срезало удержание, —
/// снова вся нынешняя история, с хвостом.
#[test]
fn going_back_to_the_whole_history_shows_all_that_is_left() {
    let mut live = Live::new();
    let retention = |max_age_ns| Retention {
        max_age_ns,
        max_zones: None,
    };
    live.c.set_retention(retention(None));
    for _ in 0..3 {
        live.frames(1);
        live.p.advance(HOUR);
    }
    live.frames(1);
    let all = live.cap().time_range();
    let cfg = ProfConfig::default();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    st.set_window(all);
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    st.set_window(all);
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    assert_eq!(st.window(), all);

    live.c.set_retention(retention(Some(3 * HOUR / 2)));
    live.frames(1);
    let at = st.timeline_rect().center();
    let _ = draw(&rig, hover(at), &live, &cfg, &mut st);
    let e = ev::wheel(vec2(0.0, 600.0), Modifiers::NONE);
    let _ = draw(&rig, vec![e], &live, &cfg, &mut st);
    let _ = common::finish(&rig, live.cap(), &cfg, &mut st);
    assert!(st.window().len() < HOUR, "приблизили");

    let left = live.cap().time_range();
    assert!(left.start_ns > all.start_ns && left.len() < 2 * HOUR);
    let key = ev::key(egui::Key::ArrowLeft, Modifiers::ALT);
    let _ = draw(&rig, key, &live, &cfg, &mut st);
    let _ = common::finish(&rig, live.cap(), &cfg, &mut st);
    assert_eq!(st.window(), left, "вся нынешняя история");
}

/// Другой, короткий захват в том же состоянии: предел окна — его, а не
/// прежней суточной истории.
#[test]
fn another_capture_does_not_keep_the_long_window() {
    let mut w = BlockWriter::new();
    w.begin(Vec::new(), 1, 0, 0);
    w.zone_begin(0, LocationId::from_raw(1));
    w.zone_end(24 * HOUR, false);
    let mut long = Capture::new();
    long.ingest_block(&w.finish());
    let (short, _, _) = open_zone_with_annotation(MS);
    let cfg = file_cfg();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let _ = frame(&rig, vec![], &long, &cfg, &mut st);
    assert_eq!(st.window(), long.time_range());
    st.invalidate();
    let _ = frame(&rig, vec![], &short, &cfg, &mut st);
    let len = st.window_f64().1;
    assert!(len <= cfg.max_span_ns, "{len}");
}

/// Окно целиком правее последнего события: открытой зоны (и контура
/// выбранной) в нём нет, даже полоской у края.
#[test]
fn window_after_the_last_event_shows_no_open_zone() {
    let (cap, zone, id) = open_zone_with_annotation(HOUR);
    let cfg = file_cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1200.0, 700.0]);
    let outlined = |out: &FrameOutput, color| {
        out.rects()
            .iter()
            .any(|r| r.stroke.color == color && r.stroke.width > 0.0)
    };
    let now = cap.last_event_ns();
    for (from, visible) in [(now - MS, true), (now, false), (now + 100 * MS, false)] {
        for by_location in [false, true] {
            let mut st = ProfState::new();
            st.set_window(TimeRange::new(from, from + 1000 * MS));
            if by_location {
                st.select_location(Some(id));
            } else {
                st.select_zone(Some(zone));
            }
            let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
            let y = row_y(&st, &cap, &cfg, 0);
            let left = pos2(st.timeline_rect().left() + 0.5, y);
            let _ = frame(&rig, hover(left), &cap, &cfg, &mut st);
            let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
            let what = format!("окно с {from}, по колсайту: {by_location}");
            assert_eq!(st.debug().bars > 0, visible, "{what}");
            assert_eq!(st.hovered_zone(), visible.then_some(zone), "{what}");
            let color = if by_location {
                theme.location_outline
            } else {
                theme.selected_outline
            };
            assert_eq!(outlined(&out, color), visible, "{what}: контур");
        }
    }
}

/// Событий ещё нет, есть только аннотации: живой вид показывает их, а
/// виды, меряющие «сейчас», не ломаются.
#[test]
fn a_record_of_annotations_only_is_shown() {
    let mut w = BlockWriter::new();
    w.begin(Vec::new(), 1, 0, 0);
    w.annotation(10_000 * MS, 10_050 * MS, None, "план");
    let mut cap = Capture::new();
    cap.ingest_block(&w.finish());
    assert!(!cap.is_empty());
    assert_eq!((cap.last_event_ns(), cap.end_ns()), (0, 10_050 * MS));
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let cfg = ProfConfig::default();
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert_eq!(st.live_view(), LiveView::Following);
    assert_eq!(st.window().end_ns, 10_050 * MS + 1, "аннотация в окне");
    // Первое событие: вид идёт за записью, а не за аннотацией.
    let mut later = cap.clone();
    w.begin(Vec::new(), 1, 0, 0);
    w.zone_begin(5_000 * MS, LocationId::from_raw(1));
    w.zone_end(5_010 * MS, false);
    later.ingest_block(&w.finish());
    assert_eq!(later.last_event_ns(), 5_010 * MS);
    let _ = frame(&rig, vec![], &later, &cfg, &mut st);
    assert_eq!(st.live_view(), LiveView::Following);
    assert!(tail_gap(&st, &later) < 1.0, "{:?}", st.window());
    // Дорожка потока раскрывается с анимацией.
    let _ = common::settle(&rig, &later, &cfg, &mut st);
    assert!(st.debug().bars > 0, "событие видно");
    for view in ProfView::ALL {
        let mut st = ProfState::new();
        st.set_view(view);
        let _ = common::settle(&rig, &cap, &file_cfg(), &mut st);
        assert_eq!(st.window(), cap.time_range(), "{view:?}");
    }
}
