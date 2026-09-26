//! Живой вид «ничего не ускользает» (аудит UI, этап 1): модель
//! Following / Held / Detached, полоса кадров по номерам кадров,
//! устойчивые шкалы Y, файл — вся история, событийность замершего вида.
//!
//! Первые тесты — доказательные тесты аудита (`slip.rs`: D1, D2, D4, D5,
//! D6) с обращёнными утверждениями: теперь они доказывают отсутствие
//! дефекта.

mod common;

use std::collections::HashMap;
use std::time::Duration;

use common::{Slots, ctrl, frame, hover, manual, zone};
use egui::{Event, Id, Modifiers, Pos2, pos2, vec2};
use egui_prof::{
    FrameBarScale, LiveView, PlotScale, ProfConfig, ProfPanel, ProfState, ProfTheme, ProfView,
};
use egui_test_rig::{FrameOutput, Rig, ev};
use prof_core::format::{AllocRecord, BlockWriter};
use prof_core::{
    Capture, Collector, Location, LocationId, LocationSlot, Profiler, Retention, TimeRange,
};

const MS: u64 = 1_000_000;

#[derive(Default)]
struct Names(HashMap<&'static str, Box<LocationSlot>>);

impl Names {
    fn id(&mut self, name: &'static str) -> LocationId {
        self.0
            .entry(name)
            .or_insert_with(|| Box::new(LocationSlot::new()))
            .get_or_intern(|| Location::new(name, "live_view.rs", 1, "live"))
    }
}

/// Живая запись на ручных часах: кадр 16 мс = frame { work 10 ms }.
struct Live {
    p: Profiler,
    c: Collector,
    s: Names,
}

impl Live {
    fn new() -> Self {
        let p = manual();
        let c = Collector::new(p.clone());
        Self {
            p,
            c,
            s: Names::default(),
        }
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            let f = self.s.id("frame");
            let w = self.s.id("work");
            self.p.frame(f);
            {
                let _g = self.p.zone_id(f);
                self.p.advance(MS);
                {
                    let _w = self.p.zone_id(w);
                    self.p.advance(10 * MS);
                }
                self.p.advance(5 * MS);
            }
        }
        self.p.frame(self.s.id("frame"));
        let _ = self.c.update();
    }

    fn cap(&self) -> &Capture {
        self.c.capture()
    }
}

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
    (s + span - cap.end_ns() as f64).abs()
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
    assert!(!st.is_following());
    assert_eq!(e.live_view_changed, Some(LiveView::Detached));
    let w = st.window_f64();
    let zones = live.cap().zone_count();
    live.frames(10); // +160 мс записи
    let _ = draw(&rig, vec![Event::PointerGone], &live, &cfg, &mut st);
    assert!(live.cap().zone_count() > zones, "запись идёт");
    assert_eq!(st.window_f64(), w, "окно стоит");
    let (_, zz) = live.cap().find(z).expect("зона в истории");
    let end = zz.end_or(live.cap().end_ns()) as f64;
    assert!(
        end > w.0 && (z.start_ns as f64) < w.0 + w.1,
        "выбранная зона в окне"
    );
    assert_eq!(st.selected_zone(), Some(z));

    // Прежнее поведение — одним полем.
    let mut live = Live::new();
    live.frames(20);
    let cfg = ProfConfig {
        detach_on_select: false,
        live_hold_on_hover: false,
        ..ProfConfig::default()
    };
    // Новый стенд: клик в ту же точку сразу после прежнего был бы двойным.
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    let body = st.timeline_rect();
    let y = row_y(&st, live.cap(), &cfg, 0);
    for k in 1..40 {
        p = pos2(body.left() + body.width() * k as f32 / 40.0, y);
        let _ = draw(&rig, hover(p), &live, &cfg, &mut st);
        if st.hovered_zone().is_some() {
            break;
        }
    }
    let _ = draw(&rig, ev::click(p, Modifiers::NONE), &live, &cfg, &mut st);
    assert!(st.selected_zone().is_some());
    assert_eq!(st.live_view(), LiveView::Following);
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
        assert!(st.is_following(), "удержание — не отцепление");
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

    // `live_hold_on_hover: false` — окно едет и под курсором.
    let cfg = ProfConfig {
        live_hold_on_hover: false,
        ..ProfConfig::default()
    };
    let _ = draw(&rig, hover(p), &live, &cfg, &mut st);
    live.frames(1);
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    assert_eq!(st.live_view(), LiveView::Following);
    assert!(tail_gap(&st, live.cap()) < 1.0);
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
    assert_eq!(st.window(), TimeRange::new(cap.start_ns(), cap.end_ns()));
    assert!(!st.is_following(), "файл не следует за хвостом");

    // Прежнее поведение — `fit_on_open: false`.
    let cfg = ProfConfig {
        live: false,
        fit_on_open: false,
        ..ProfConfig::default()
    };
    let mut st = ProfState::new();
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    let (_, span) = st.window_f64();
    assert!(span < (cap.end_ns() - cap.start_ns()) as f64 / 10.0);
    assert!(tail_gap(&st, cap) < 1.0);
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
    // Окно встаёт к хвосту со следующего кадра; курсор всё ещё над
    // таймлайном, но «к живому» удержание снимает.
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    assert_eq!(
        st.live_view(),
        LiveView::Following,
        "под курсором — не удержано"
    );
    assert!(tail_gap(&st, live.cap()) < 1.0);
    live.frames(2);
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
    assert!(tail_gap(&st, live.cap()) < 1.0, "и едет дальше");

    // Отцепить кнопкой «Живой» на панели и вернуть клавишей End.
    let (out, _) = draw(&rig, vec![Event::PointerGone], &live, &cfg, &mut st);
    let btn = out
        .find_text(&theme.strings.follow)
        .expect("кнопка «Живой»");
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
    let _ = draw(&rig, vec![], &live, &cfg, &mut st);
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
    st.set_following(false);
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

/// D8: опрос живой записи — только пока новые данные видны. Отцеплённое
/// окно в прошлом кадров не заказывает; следование — заказывает.
#[test]
fn d8_detached_window_in_the_past_does_not_poll() {
    let mut live = Live::new();
    live.frames(40);
    let cfg = ProfConfig::default();
    assert!(cfg.live && cfg.poll_repaint);
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    let out = quiet_frames(&rig, &live, &cfg, &mut st);
    assert!(
        out.repaint_delay() < Duration::from_secs(1),
        "следование опрашивает"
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
    let cfg = ProfConfig {
        timeline_fraction: 0.4,
        ..ProfConfig::default()
    };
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
            let _ = egui_prof::prof_view(
                ui,
                Id::new("prof"),
                live.cap(),
                &cfg,
                &ProfTheme::dark(),
                &mut st,
            );
        });
        let n0 = rebuilds(&st);
        assert!(n0 > 0, "{view:?} посчитан");
        for _ in 0..5 {
            live.frames(3);
            let _ = rig.frame_dt(0.5, vec![], |ui| {
                let _ = egui_prof::prof_view(
                    ui,
                    Id::new("prof"),
                    live.cap(),
                    &cfg,
                    &ProfTheme::dark(),
                    &mut st,
                );
            });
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
                let _ = egui_prof::prof_view(
                    ui,
                    Id::new("prof"),
                    live.cap(),
                    &cfg,
                    &ProfTheme::dark(),
                    &mut st,
                );
            });
        }
        assert!(rebuilds(&st) > n0 + 1, "{view:?}: следование пересчитывает");
    }
}

/// Замерший живой вид при идущей записи (`ProfPanel::with_collector`):
/// кадры — только по событиям новых данных, после них панель затихает;
/// нижний вид по окну не пересчитывается.
#[test]
fn frozen_live_panel_repaints_only_on_data_and_goes_quiet() {
    let p = manual();
    let mut s = Slots::default();
    let fid = s.id("frame");
    for _ in 0..250 {
        p.frame(fid);
        zone(&p, &mut s, "work", 16 * MS);
    }
    let mut panel = ProfPanel::new(Id::new("frozen")).with_collector(Collector::new(p.clone()));
    panel.state.set_view(ProfView::Stats);
    let rig = Rig::new([1200.0, 800.0]);
    let show = |panel: &mut ProfPanel, dt: f64| {
        rig.frame_dt(dt, vec![], |ui| {
            let _ = panel.show(ui);
        })
    };
    let _ = show(&mut panel, 1.0 / 60.0);
    let cap_start = panel.collector().unwrap().capture().start_ns();
    panel
        .state
        .set_window(TimeRange::new(cap_start, cap_start + 100 * MS));
    let mut out = show(&mut panel, 1.0);
    for _ in 0..40 {
        if out.repaint_delay() == Duration::MAX {
            break;
        }
        out = show(
            &mut panel,
            out.repaint_delay().as_secs_f64().max(1.0 / 60.0),
        );
    }
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "отцеплено, данных нет — тихо"
    );
    let stats0 = panel.state.debug().stats_rebuilds;
    let w = panel.state.window();
    for round in 0..5 {
        // Запись другого потока — событие, кадр заказан.
        let q = p.clone();
        std::thread::spawn(move || {
            let mut s = Slots::default();
            zone(&q, &mut s, "worker", MS);
        })
        .join()
        .unwrap();
        assert!(
            rig.ctx().has_requested_repaint(),
            "раунд {round}: данные — событие"
        );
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
            let _ = egui_prof::prof_view(ui, Id::new("prof"), &cap, &cfg, &theme, st);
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
    // Прежний «авто» — по данным.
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
/// график); `PlotScale::History` — прежняя, по всей истории.
#[test]
fn plot_scale_follows_the_window_and_history_mode_is_kept() {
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
