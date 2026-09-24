//! Виды анализа: «Выводы», «Найти зону», «Сравнение» — расчёт в фоне на
//! снимке истории, переходы на таймлайн, база сравнения, управление
//! записью колсайта из контекстного меню.

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::frame;
use egui::{Modifiers, Pos2, pos2};
use egui_prof::{ProfConfig, ProfState, ProfTheme, ProfView};
use egui_test_rig::{FrameOutput, Rig, ev};
use prof_core::analysis::Verdict;
use prof_core::analysis::synth::{SynthConfig, synth_capture};
use prof_core::insights::InsightKind;
use prof_core::{CallsiteState, Capture, LocationId, TimeRange};

fn small(seed: u64, slow_draw: bool) -> Capture {
    synth_capture(&SynthConfig {
        seed,
        frames: 200,
        slow: if slow_draw {
            vec![("draw".into(), 1.6)]
        } else {
            Vec::new()
        },
        ..SynthConfig::default()
    })
}

fn id_of(cap: &Capture, name: &str) -> LocationId {
    cap.locations()
        .iter()
        .position(|l| l.name == name)
        .map(|i| LocationId::from_raw(u32::try_from(i + 1).unwrap()))
        .expect("колсайт есть")
}

fn cfg() -> ProfConfig {
    ProfConfig {
        live: false,
        ..ProfConfig::default()
    }
}

/// Кадры, пока фоновые расчёты не закончатся (и ещё один — принять).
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

fn click_text(
    rig: &Rig,
    cap: &Capture,
    cfg: &ProfConfig,
    st: &mut ProfState,
    text: &str,
) -> egui_prof::ProfEvents {
    let (out, _) = frame(rig, vec![], cap, cfg, st);
    let h = out
        .text_hits()
        .into_iter()
        .rfind(|h| h.text == text)
        .unwrap_or_else(|| panic!("нет «{text}»: {:?}", out.texts()));
    let at: Pos2 = h.pos + h.galley.rect.center().to_vec2();
    let _ = frame(rig, common::hover(at), cap, cfg, st);
    frame(rig, ev::click(at, Modifiers::NONE), cap, cfg, st).1
}

#[test]
fn insights_view_computes_in_background_and_links_jump() {
    let cap = small(1, false);
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1400.0, 900.0]);
    let mut st = ProfState::new();
    st.set_view(ProfView::Insights);
    let out = settle(&rig, &cap, &cfg, &mut st);
    let report = st.insights_report().expect("отчёт посчитан").clone();
    let hitch = report
        .insights
        .iter()
        .find(|i| i.kind == InsightKind::FrameHitch)
        .expect("фризы синтетики найдены");
    assert!(
        out.texts().iter().any(|t| t == &hitch.title),
        "строка вывода в таблице: {:?}",
        out.texts()
    );
    // Выбрать строку — подробности со ссылками; ссылка-кадр — окно на кадр.
    let _ = click_text(&rig, &cap, &cfg, &mut st, &hitch.title);
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    let link = out
        .text_hits()
        .into_iter()
        .find(|h| h.text.starts_with(theme.s_frame.as_ref()) && h.text.contains('#'))
        .unwrap_or_else(|| panic!("ссылка на кадр: {:?}", out.texts()));
    let before = st.window();
    let at = link.pos + link.galley.rect.center().to_vec2();
    let _ = frame(&rig, common::hover(at), &cap, &cfg, &mut st);
    let (_, ev) = frame(&rig, ev::click(at, Modifiers::NONE), &cap, &cfg, &mut st);
    assert!(ev.window_changed.is_some(), "переход по ссылке");
    assert_ne!(st.window(), before);
    assert!(
        st.window().len() < cap.time_range().len() / 10,
        "окно — кадр"
    );
}

#[test]
fn find_zone_view_lists_every_instance_and_jumps() {
    let cap = small(2, false);
    let draw = id_of(&cap, "draw");
    let expected = cap.history_stats_for(draw).expect("draw").count;
    let cfg = cfg();
    let rig = Rig::new([1400.0, 900.0]);
    let mut st = ProfState::new();
    st.select_location(Some(draw));
    st.set_view(ProfView::FindZone);
    st.set_window(cap.time_range());
    let _ = settle(&rig, &cap, &cfg, &mut st);
    // По умолчанию — вся история.
    let r = st.find_result().expect("поиск готов");
    assert_eq!(r.hits.len() as u64, expected, "все экземпляры draw");
    assert_eq!(r.summary.count as u64, expected);
    assert!(r.summary.p50_ns <= r.summary.p95_ns && r.summary.p95_ns <= r.summary.max_ns);

    // «Следующий» — к зоне после середины окна, выделение и окно на неё.
    st.set_window(TimeRange::new(cap.start_ns(), cap.start_ns() + 100_000_000));
    let ev = click_text(&rig, &cap, &cfg, &mut st, "▶");
    assert!(ev.window_changed.is_some());
    let z = st.selected_zone().expect("зона выделена");
    assert_eq!(cap.find(z).map(|(_, z)| z.location), Some(draw));
    assert!(
        z.start_ns > cap.start_ns() + 50_000_000,
        "после середины прежнего окна"
    );
}

#[test]
fn compare_view_finds_the_slowed_callsite_and_takes_current_as_baseline() {
    let base = small(3, false);
    let cap = small(4, true);
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1400.0, 900.0]);
    let mut st = ProfState::new();
    st.set_view(ProfView::Compare);
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert!(
        out.texts()
            .iter()
            .any(|t| t == theme.s_baseline_prompt.as_ref()),
        "без базы — подсказка"
    );
    st.set_baseline(Some((Arc::new(base), "base".into())));
    let out = settle(&rig, &cap, &cfg, &mut st);
    let diff = st.compare_diff().expect("сравнение готово");
    let draw = diff.row("draw").expect("draw в сравнении");
    assert_eq!(
        draw.verdict,
        Verdict::Regression,
        "draw замедлен в 1.6 раза"
    );
    assert!(
        out.texts()
            .iter()
            .any(|t| t == theme.s_verdict_regression.as_ref())
    );

    // «Текущая как база»: сравнение с самим собой — без регрессий.
    let _ = click_text(&rig, &cap, &cfg, &mut st, &theme.s_baseline_current);
    assert!(st.baseline().is_some());
    let _ = settle(&rig, &cap, &cfg, &mut st);
    let diff = st.compare_diff().expect("пересчитано");
    assert_eq!(diff.regressions().count(), 0, "с собой — без регрессий");
}

#[test]
fn zone_menu_offers_callsite_control_only_for_live_data() {
    let cap = small(5, false);
    let theme = ProfTheme::dark();
    let rig = Rig::new([1400.0, 700.0]);
    for live in [true, false] {
        let cfg = ProfConfig {
            live,
            ..ProfConfig::default()
        };
        let mut st = ProfState::new();
        st.set_paused(true);
        // Окно — первый кадр: зоны главного потока крупные.
        st.set_window(TimeRange::new(cap.start_ns(), cap.start_ns() + 16_000_000));
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        let tid = cap.lanes().next().unwrap().thread_id();
        let y = st.lane_top(tid).unwrap() + cfg.lane_header_h + cfg.row_h * 0.5;
        let x = st.timeline_rect().left() + 40.0;
        let at = pos2(x, y);
        let _ = frame(&rig, common::hover(at), &cap, &cfg, &mut st);
        let _ = frame(
            &rig,
            ev::right_click(at, Modifiers::NONE),
            &cap,
            &cfg,
            &mut st,
        );
        let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
        let has = out
            .texts()
            .iter()
            .any(|t| t == theme.s_callsite_off.as_ref());
        assert_eq!(has, live, "управление записью — только для живых данных");
        if live {
            let ev = click_text(&rig, &cap, &cfg, &mut st, &theme.s_callsite_off);
            let (_, state) = ev.callsite_state.expect("запрос управления");
            assert_eq!(state, CallsiteState::Off);
        }
    }
}
