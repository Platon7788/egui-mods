//! Блокировки в панели: полоса ожиданий в заголовке дорожки потока (клик —
//! окно на ожидание) и вид «Блокировки» (сводка в фоне, подробности со
//! ссылкой на худшее ожидание). Захват — настоящий, с конкуренцией на
//! `prof_core::sync::Mutex`; отдельный бинарь: `install` — один на процесс.

mod common;

use std::sync::Arc;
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
    let m = Arc::new(Mutex::named("assets", 0u64));
    let held = Arc::new(AtomicBool::new(false));
    let holder = {
        let (m, held) = (Arc::clone(&m), Arc::clone(&held));
        std::thread::Builder::new()
            .name("holder".into())
            .spawn(move || {
                let _zone = profile_scope!("load");
                let mut g = m.lock().unwrap();
                held.store(true, Ordering::Release);
                std::thread::sleep(Duration::from_millis(30));
                *g += 1;
            })
            .unwrap()
    };
    while !held.load(Ordering::Acquire) {
        std::thread::yield_now();
    }
    {
        let _zone = profile_scope!("use");
        *m.lock().unwrap() += 1;
    }
    holder.join().unwrap();
    let mut c = Capture::new();
    c.ingest(&p.sync());
    c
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
    let deadline = Instant::now() + Duration::from_secs(20);
    let _ = frame(rig, vec![], cap, cfg, st);
    while st.analysis_busy() {
        assert!(Instant::now() < deadline, "фоновый расчёт завис");
        std::thread::sleep(Duration::from_millis(5));
        let _ = frame(rig, vec![], cap, cfg, st);
    }
    frame(rig, vec![], cap, cfg, st).0
}

fn click(
    rig: &Rig,
    cap: &Capture,
    cfg: &ProfConfig,
    st: &mut ProfState,
    at: Pos2,
) -> egui_prof::ProfEvents {
    let _ = frame(rig, common::hover(at), cap, cfg, st);
    frame(rig, ev::click(at, Modifiers::NONE), cap, cfg, st).1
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
    assert!(s.wait_max_ns >= 15_000_000, "ждали держателя: {s:?}");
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
        .find(|h| h.text.starts_with(theme.s_worst_wait.as_ref()))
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
        out.texts().iter().any(|t| t == theme.s_no_locks.as_ref()),
        "подсказка: {:?}",
        out.texts()
    );
    assert!(!st.analysis_busy(), "без блокировок — без расчёта");
}
