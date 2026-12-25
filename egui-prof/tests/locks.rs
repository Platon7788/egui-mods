//! Блокировки в панели: полоса ожиданий в заголовке дорожки потока (клик —
//! окно на ожидание) и вид «Блокировки» (сводка в фоне, подробности со
//! ссылкой на худшее ожидание). Захват — настоящий, с конкуренцией на
//! `prof_core::sync::Mutex`; отдельный бинарь: `install` — один на процесс.

mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use common::frame;
use egui::{Modifiers, Pos2, pos2};
use egui_prof::{ProfConfig, ProfState, ProfTheme, ProfView};
use egui_test_rig::{FrameOutput, Rig, ev};
use prof_core::sync::Mutex;
use prof_core::{Capture, Profiler, TimeRange, install, profile_scope};

/// Захват: поток «holder» держит «assets» 30 мс, главный поток ждёт.
fn contended_capture() -> Capture {
    let mut c = Capture::new();
    contend(&mut c);
    c
}

/// Ещё одна конкуренция за «assets» — в историю `c`.
fn contend(c: &mut Capture) {
    static P: std::sync::OnceLock<Profiler> = std::sync::OnceLock::new();
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let p = P.get_or_init(|| {
        let p = Profiler::new();
        p.set_enabled(true);
        install(p).expect("install")
    });
    let _ = p.sync();
    let m = Mutex::named("assets", 0u64);
    let held = AtomicBool::new(false);
    // Прежде «holder» держал блокировку фиксированные 30 мс: если главный
    // поток вытесняли дольше между «захвачено» и своим `lock` (параллельные
    // тесты, загруженная машина), `try_lock` проходил без ожидания — в
    // истории не было ни одного ожидания (флак). Теперь «holder» отпускает
    // блокировку только после того, как ожидание главного потока уже
    // записано (идущее ожидание в истории), и ещё через 30 мс.
    std::thread::scope(|s| {
        let holder = std::thread::Builder::new()
            .name("holder".into())
            .spawn_scoped(s, || {
                let _zone = profile_scope!("load");
                let mut g = m.lock().unwrap();
                held.store(true, Ordering::Release);
                let deadline = Instant::now() + Duration::from_secs(30);
                while !waiting_on_assets(c) {
                    assert!(Instant::now() < deadline, "ожидание не записано");
                    std::thread::sleep(Duration::from_millis(1));
                    c.ingest(&p.sync());
                }
                // Ожидание уже идёт: ещё 30 мс — его длительность в
                // проверках не зависит от планировщика (≥ 30 мс).
                std::thread::sleep(Duration::from_millis(30));
                *g += 1;
            })
            .unwrap();
        while !held.load(Ordering::Acquire) {
            std::thread::yield_now();
        }
        {
            let _zone = profile_scope!("use");
            *m.lock().unwrap() += 1;
        }
        holder.join().unwrap();
    });
    c.ingest(&p.sync());
}

/// В истории есть идущее ожидание блокировки «assets».
fn waiting_on_assets(c: &Capture) -> bool {
    c.locks().iter().any(|t| {
        !t.ongoing_waits().is_empty()
            && c.location(t.key().lock).is_some_and(|l| l.name == "assets")
    })
}

fn cfg() -> ProfConfig {
    ProfConfig {
        live: false,
        ..ProfConfig::default()
    }
}

fn wait_span(cap: &Capture) -> (u32, TimeRange) {
    let track = cap
        .locks()
        .iter()
        .find(|t| {
            cap.location(t.key().lock)
                .is_some_and(|l| l.name == "assets")
        })
        .expect("блокировка в истории");
    let w = track.waits().first().copied().expect("ожидание записано");
    (w.thread_id, TimeRange::new(w.start_ns, w.end_ns))
}

fn settle(rig: &Rig, cap: &Capture, cfg: &ProfConfig, st: &mut ProfState) -> FrameOutput {
    common::settle(rig, cap, cfg, st)
}

fn click(
    rig: &Rig,
    cap: &Capture,
    cfg: &ProfConfig,
    st: &mut ProfState,
    at: Pos2,
) -> egui_prof::ProfEvents {
    let _ = frame(rig, common::hover(at), cap, cfg, st);
    let ev = frame(rig, ev::click(at, Modifiers::NONE), cap, cfg, st).1;
    // Переход окна анимирован — дождаться цели.
    let _ = common::finish(rig, cap, cfg, st);
    ev
}

#[test]
fn lock_wait_band_in_lane_header_zooms_to_the_wait() {
    let cap = contended_capture();
    let (tid, wait) = wait_span(&cap);
    let cfg = cfg();
    let rig = Rig::new([1400.0, 800.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    // Окно шире ожидания: полоса — средняя треть.
    let pad = wait.len();
    st.set_window(TimeRange::new(
        wait.start_ns.saturating_sub(pad),
        wait.end_ns + pad,
    ));
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let r = st.timeline_rect();
    let x = r.left() + r.width() * 0.5;
    let y = st.lane_top(tid).expect("дорожка ждавшего") + cfg.lane_header_h - 1.5;
    let ev = click(&rig, &cap, &cfg, &mut st, pos2(x, y));
    assert!(ev.window_changed.is_some(), "клик по полосе — окно");
    let w = st.window();
    assert!(
        w.start_ns <= wait.start_ns && w.end_ns >= wait.end_ns,
        "окно накрывает ожидание: {w:?} ⊇ {wait:?}"
    );
    assert!(w.len() < wait.len() * 3 / 2, "и не шире с запасом: {w:?}");
}

#[test]
fn locks_view_summarizes_in_background_and_links_worst_wait() {
    let cap = contended_capture();
    let (_, wait) = wait_span(&cap);
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1400.0, 900.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    st.set_view(ProfView::Locks);
    // Окно — вся история: по умолчанию сводка по окну.
    st.set_window(cap.time_range());
    let out = settle(&rig, &cap, &cfg, &mut st);
    let s = st
        .lock_summaries()
        .expect("сводка посчитана")
        .iter()
        .find(|s| cap.location(s.key.lock).is_some_and(|l| l.name == "assets"))
        .expect("assets в сводке");
    assert!(s.acquisitions >= 2 && s.contended >= 1, "{s:?}");
    // Держатель отпускает блокировку через 30 мс после того, как ожидание
    // записано (см. `contend`): ожидание не короче 30 мс, держатель —
    // второй поток.
    assert!(
        s.wait_max_ns >= 30_000_000 && !s.blockers.is_empty(),
        "ждали держателя: {s:?}"
    );
    let row = out
        .text_hits()
        .into_iter()
        .rfind(|h| h.text == "assets")
        .unwrap_or_else(|| panic!("строка в таблице: {:?}", out.texts()));
    let _ = click(
        &rig,
        &cap,
        &cfg,
        &mut st,
        row.pos + row.galley.rect.center().to_vec2(),
    );
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    let link = out
        .text_hits()
        .into_iter()
        .find(|h| h.text.starts_with(theme.strings.worst_wait.as_ref()))
        .unwrap_or_else(|| panic!("худшее ожидание в подробностях: {:?}", out.texts()));
    assert!(
        link.text.contains("holder"),
        "держатель назван: {}",
        link.text
    );
    let ev = click(
        &rig,
        &cap,
        &cfg,
        &mut st,
        link.pos + link.galley.rect.center().to_vec2(),
    );
    assert!(ev.window_changed.is_some(), "переход по ссылке");
    let w = st.window();
    assert!(
        w.start_ns <= wait.start_ns && w.end_ns >= wait.end_ns && w.len() < wait.len() * 3 / 2,
        "окно — на ожидание: {w:?}"
    );
}

#[test]
fn locks_view_without_locks_shows_hint() {
    let cap = prof_core::analysis::synth::synth_capture(&prof_core::analysis::synth::SynthConfig {
        frames: 20,
        ..Default::default()
    });
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1200.0, 700.0]);
    let mut st = ProfState::new();
    st.set_view(ProfView::Locks);
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert!(
        out.texts()
            .iter()
            .any(|t| t == theme.strings.no_locks.as_ref()),
        "подсказка: {:?}",
        out.texts()
    );
    assert!(!st.analysis_busy(), "без блокировок — без расчёта");
}

/// История: поток 1 миллион раз ждёт одну блокировку (ожидание 30–36 нс,
/// шаг 100 нс), блоками по 10 000.
fn million_waits() -> Capture {
    use prof_core::LocationId;
    use prof_core::format::{BlockWriter, LockOp};
    let lock = LocationId::from_raw(20);
    let zone = LocationId::from_raw(1);
    let mut c = Capture::new();
    let mut w = BlockWriter::new();
    for seq in 0..100u64 {
        w.begin(Vec::new(), 1, seq, 0);
        let t0 = seq * 1_000_000;
        w.zone_begin(t0, zone);
        for k in 0..10_000u64 {
            let t = t0 + k * 100;
            w.lock(LockOp::Wait, t, lock, 1);
            w.lock(LockOp::Obtain { shared: false }, t + 30 + k % 7, lock, 1);
            w.lock(LockOp::Release, t + 40, lock, 1);
        }
        w.zone_end(t0 + 999_950, false);
        c.ingest_block(&w.finish());
    }
    c
}

#[test]
fn lock_wait_band_costs_pixels_not_waits_for_1m_waits() {
    let cap = million_waits();
    assert_eq!(cap.thread_waits(1).len(), 1_000_000);
    let cfg = cfg();
    let rig = Rig::new([1200.0, 500.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    st.set_window(cap.time_range());
    let t = Instant::now();
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let elapsed = t.elapsed();
    let width = st.timeline_rect().width();
    let steps = st.debug().lock_wait_steps;
    // Каждые два шага участок растёт больше чем на `lod_px`.
    let bound = (width / cfg.lod_px) as usize * 2 + 8;
    assert!(steps > 0, "полоса нарисована");
    assert!(
        steps <= bound,
        "шагов обхода {steps} при ширине {width} (граница {bound})"
    );
    // Без release: два кадра над миллионом ожиданий — доли секунды, а не
    // полный проход.
    assert!(elapsed.as_secs_f64() < 5.0, "два кадра заняли {elapsed:?}");

    // Наведение на полосу — участок; клик — окно на него.
    let r = st.timeline_rect();
    let y = st.lane_top(1).expect("дорожка") + cfg.lane_header_h - 1.5;
    let at = pos2(r.left() + r.width() * 0.3, y);
    let ev = click(&rig, &cap, &cfg, &mut st, at);
    assert!(ev.window_changed.is_some(), "клик по полосе — окно");

    // Приближение: промежутки шире `lod_px` — участки по одному ожиданию,
    // шагов — не больше двух на участок.
    let mid = cap.start_ns() + 50_000_000;
    st.set_window(TimeRange::new(mid, mid + 20_000));
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let steps = st.debug().lock_wait_steps;
    assert!(steps > 0 && steps <= 2 * 201 + 2, "шагов {steps}");
}

#[test]
fn locks_view_is_idle_after_computing_and_keeps_selection_on_recompute() {
    let cap = contended_capture();
    let cfg = cfg();
    let rig = Rig::new([1400.0, 800.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    st.set_view(ProfView::Locks);
    let _ = settle(&rig, &cap, &cfg, &mut st);
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert_eq!(out.repaint_delay(), Duration::MAX, "простой после расчёта");
    assert!(!st.analysis_busy());

    // Выбрать «assets».
    let hit = out
        .text_hits()
        .into_iter()
        .find(|h| h.text == "assets")
        .unwrap_or_else(|| panic!("строка блокировки: {:?}", out.texts()));
    let _ = click(
        &rig,
        &cap,
        &cfg,
        &mut st,
        hit.pos + hit.galley.rect.center().to_vec2(),
    );
    let key = st.selected_lock().expect("блокировка выбрана");
    let acquisitions = |st: &ProfState| {
        st.lock_summaries()
            .and_then(|r| r.iter().find(|s| s.key == key))
            .map(|s| s.acquisitions)
    };
    let before = acquisitions(&st).unwrap();

    // История выросла (ещё одна конкуренция): пересчёт с новыми числами
    // (шаг часов — дольше троттлинга перезапроса).
    let mut grown = cap.clone();
    contend(&mut grown);
    assert!(grown.generation() > cap.generation());
    rig.set_dt(f64::from(cfg.analysis_refresh_ms) / 1000.0 + 0.1);
    let out = settle(&rig, &grown, &cfg, &mut st);
    assert!(acquisitions(&st).unwrap() > before, "числа пересчитаны");
    assert_eq!(st.selected_lock(), Some(key), "выделение осталось");
    let names = out
        .texts()
        .iter()
        .filter(|t| t.starts_with("assets"))
        .count();
    assert_eq!(names, 2, "строка таблицы и подробности: {:?}", out.texts());
}

/// Поток 1 ждёт «assets» с 1 мс и до сих пор; последнее событие — 501 мс,
/// аннотация программы кончается через час.
fn ongoing_wait() -> Capture {
    use prof_core::format::{BlockWriter, LockOp};
    use prof_core::{Location, LocationId};
    const MS: u64 = 1_000_000;
    let (lock, zone) = (LocationId::from_raw(1), LocationId::from_raw(2));
    let mut c = Capture::new();
    let mut w = BlockWriter::new();
    w.begin(Vec::new(), 0, 0, 0);
    w.def_callsite(lock, &Location::new("assets", "locks.rs", 1, "locks"));
    w.def_callsite(zone, &Location::new("use", "locks.rs", 2, "locks"));
    c.ingest_block(&w.finish());
    w.begin(Vec::new(), 1, 0, 0);
    w.zone_begin(0, zone);
    w.lock(LockOp::Wait, MS, lock, 1);
    c.ingest_block(&w.finish());
    w.begin(Vec::new(), 2, 0, 0);
    w.zone_begin(0, zone);
    w.zone_end(501 * MS, false);
    w.annotation(501 * MS, 3_600_501 * MS, None, "план");
    c.ingest_block(&w.finish());
    assert_eq!(c.locks()[0].ongoing_waits().len(), 1);
    assert_eq!(c.last_event_ns(), 501 * MS);
    c
}

/// Идущее ожидание тянется до последнего события: и в подсказке полосы, и
/// в «худшем ожидании», а переход по нему — окно на ожидание, не на век.
#[test]
fn ongoing_wait_lasts_until_the_last_event() {
    let cap = ongoing_wait();
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1400.0, 900.0]);
    let second = TimeRange::new(0, 1_000_000_000);
    let want = format!("500 ms · {}", theme.strings.ongoing);

    let mut st = ProfState::new();
    st.set_window(second);
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let r = st.timeline_rect();
    let y = st.lane_top(1).expect("дорожка ждущего") + cfg.lane_header_h - 1.5;
    let at = pos2(r.left() + r.width() * 0.25, y);
    let _ = frame(&rig, common::hover(at), &cap, &cfg, &mut st);
    rig.set_dt(0.6); // дольше задержки подсказки
    let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    rig.set_dt(1.0 / 60.0);
    let texts = out.texts();
    assert!(texts.iter().any(|t| t.ends_with(&want)), "{texts:?}");

    let mut st = ProfState::new();
    st.set_view(ProfView::Locks);
    st.set_window(second);
    let out = settle(&rig, &cap, &cfg, &mut st);
    let head = format!("1 · 1 {} · ", theme.strings.with_contention);
    assert!(
        out.texts().iter().any(|t| t.starts_with(&head)),
        "шапка: {:?}",
        out.texts()
    );
    let center = |h: &egui_test_rig::TextHit| h.pos + h.galley.rect.center().to_vec2();
    let row = out
        .text_hits()
        .into_iter()
        .rfind(|h| h.text == "assets")
        .unwrap_or_else(|| panic!("строка в таблице: {:?}", out.texts()));
    let _ = click(&rig, &cap, &cfg, &mut st, center(&row));
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    let link = out
        .text_hits()
        .into_iter()
        .find(|h| h.text.starts_with(theme.strings.worst_wait.as_ref()))
        .unwrap_or_else(|| panic!("худшее ожидание: {:?}", out.texts()));
    assert!(link.text.contains(&want), "{}", link.text);
    // Держателя не видно — это сказано, а не пропущено.
    assert!(out.has_text(&theme.strings.blockers), "{:?}", out.texts());
    let going = &theme.strings.ongoing_waits;
    let unknown = format!("{} — 0×, {going}: 1 · 500 ms", theme.strings.unknown_holder);
    assert!(out.has_text(&unknown), "{:?}", out.texts());
    let _ = click(&rig, &cap, &cfg, &mut st, center(&link));
    let w = st.window();
    assert!(w.end_ns >= 501_000_000 && w.len() < 600_000_000, "{w:?}");
}

/// Окно целиком правее последнего события: идущего ожидания в нём нет —
/// ни полоски у края, ни подсказки, ни перехода по щелчку.
#[test]
fn window_after_the_last_event_shows_no_ongoing_wait() {
    let cap = ongoing_wait();
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1400.0, 900.0]);
    let now = cap.last_event_ns();
    for (from, visible) in [
        (now - 1_000_000, true),
        (now, false),
        (now + 99_000_000, false),
    ] {
        let window = TimeRange::new(from, from + 1_000_000_000);
        let mut st = ProfState::new();
        st.set_window(window);
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        let y = st.lane_top(1).expect("дорожка ждущего") + cfg.lane_header_h - 1.5;
        let at = pos2(st.timeline_rect().left() + 1.0, y);
        let _ = frame(&rig, common::hover(at), &cap, &cfg, &mut st);
        rig.set_dt(0.6);
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
        rig.set_dt(1.0 / 60.0);
        let texts = out.texts();
        let tip = texts
            .iter()
            .any(|t| t.ends_with(theme.strings.ongoing.as_ref()));
        assert_eq!(tip, visible, "подсказка, окно с {from}: {texts:?}");
        let _ = click(&rig, &cap, &cfg, &mut st, at);
        assert_eq!(st.window() != window, visible, "щелчок, окно с {from}");
    }
}

/// «assets»: поток 1 ждал десять раз (1…10 мс) в десяти местах из-за десяти
/// потоков; с 400 мс блокировку держит поток 30, и поток 1 ждёт её с
/// 401 мс в десятом месте до сих пор (последнее событие — 501 мс).
fn crowded() -> Capture {
    use prof_core::format::{BlockWriter, LockOp};
    use prof_core::{Location, LocationId};
    const MS: u64 = 1_000_000;
    let lock = LocationId::from_raw(1);
    let site = |i: u32| LocationId::from_raw(10 + i);
    let obtain = LockOp::Obtain { shared: false };
    let mut c = Capture::new();
    let mut w = BlockWriter::new();
    w.begin(Vec::new(), 0, 0, 0);
    w.def_callsite(lock, &Location::new("assets", "locks.rs", 1, "locks"));
    for i in 0..10 {
        w.def_callsite(site(i), &Location::new("wait", "wait.rs", 1 + i, "locks"));
    }
    c.ingest_block(&w.finish());
    for i in 0..10u32 {
        let at = u64::from(i) * 20 * MS;
        w.begin(Vec::new(), 11 + i, 0, 0);
        w.lock(obtain, at, lock, 1);
        w.lock(LockOp::Release, at + MS + u64::from(i + 1) * MS, lock, 1);
        c.ingest_block(&w.finish());
    }
    w.begin(Vec::new(), 30, 0, 0);
    w.lock(obtain, 400 * MS, lock, 1);
    c.ingest_block(&w.finish());
    w.begin(Vec::new(), 1, 0, 0);
    for i in 0..10u32 {
        let at = u64::from(i) * 20 * MS + MS;
        w.lock(LockOp::Wait, at, lock, 1);
        w.lock(LockOp::Mark { site: site(i) }, at, lock, 1);
        w.lock(obtain, at + u64::from(i + 1) * MS, lock, 1);
        w.lock(LockOp::Release, at + u64::from(i + 1) * MS, lock, 1);
    }
    w.lock(LockOp::Wait, 401 * MS, lock, 1);
    w.lock(LockOp::Mark { site: site(9) }, 401 * MS, lock, 1);
    c.ingest_block(&w.finish());
    w.begin(Vec::new(), 2, 0, 0);
    w.zone_begin(500 * MS, LocationId::from_raw(2));
    w.zone_end(501 * MS, false);
    c.ingest_block(&w.finish());
    c
}

/// Таблица, «Где ждали» и «Из-за кого ждали» считают ожидания одинаково
/// (закончившиеся и отдельно идущие), длинные списки кончаются остатком, а
/// идущее удержание помечено.
#[test]
fn lock_details_count_alike_and_say_what_is_left_out() {
    let cap = crowded();
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let s = &theme.strings;
    let rig = Rig::new([1400.0, 900.0]);
    let mut st = ProfState::new();
    st.set_view(ProfView::Locks);
    st.set_window(TimeRange::new(0, 1_000_000_000));
    let out = settle(&rig, &cap, &cfg, &mut st);
    let row = out
        .text_hits()
        .into_iter()
        .rfind(|h| h.text == "assets")
        .unwrap_or_else(|| panic!("строка в таблице: {:?}", out.texts()));
    let at = row.pos + row.galley.rect.center().to_vec2();
    let _ = click(&rig, &cap, &cfg, &mut st, at);
    // Подробности выше своей области: собрать надписи, прокручивая.
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    let mut texts = out.texts();
    let bottom = st.detail_rect().center_bottom() - egui::vec2(0.0, 40.0);
    let _ = frame(&rig, common::hover(bottom), &cap, &cfg, &mut st);
    for _ in 0..40 {
        let e = ev::wheel(egui::vec2(0.0, -40.0), Modifiers::NONE);
        texts.extend(frame(&rig, vec![e], &cap, &cfg, &mut st).0.texts());
    }
    let has = |want: &str| assert!(texts.iter().any(|t| t == want), "нет «{want}»: {texts:?}");
    let going = &s.ongoing_waits;
    let report = prof_core::analysis::lock_report(&cap, TimeRange::new(0, 1_000_000_000), true);
    assert_eq!((report[0].contended, report[0].ongoing_waits), (10, 1));
    let ratio = report[0].contention_ratio() * 100.0;
    has(&format!("10 ({ratio:.1}%), {going}: 1"));
    has(&format!("wait.rs:10 — 1×, {going}: 1 · 110 ms"));
    has("wait.rs:9 — 1× · 9.00 ms");
    has(&format!("{}: 2 — 2× · 3.00 ms", s.more_wait_sites));
    has("thread 30 — 100 ms");
    has(&format!("{}: 3 — 6.00 ms", s.more_blockers));
    let unknown = texts
        .iter()
        .any(|t| t.starts_with(s.unknown_holder.as_ref()));
    assert!(!unknown, "все держатели известны: {texts:?}");
    let hold = format!("{}: 101 ms · {}", s.longest_hold, s.ongoing);
    assert!(
        texts.iter().any(|t| t.starts_with(&hold)),
        "нет «{hold}»: {texts:?}"
    );
}
