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
    common::settle(rig, cap, cfg, st)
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
        .find(|h| h.text.starts_with(theme.strings.frame.as_ref()) && h.text.contains('#'))
        .unwrap_or_else(|| panic!("ссылка на кадр: {:?}", out.texts()));
    let before = st.window();
    let at = link.pos + link.galley.rect.center().to_vec2();
    let _ = frame(&rig, common::hover(at), &cap, &cfg, &mut st);
    let (_, ev) = frame(&rig, ev::click(at, Modifiers::NONE), &cap, &cfg, &mut st);
    assert!(ev.window_changed.is_some(), "переход по ссылке");
    let _ = common::finish(&rig, &cap, &cfg, &mut st);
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
    let ev = click_text(
        &rig,
        &cap,
        &cfg,
        &mut st,
        egui_icons::icons::ICON_CHEVRON_RIGHT.codepoint,
    );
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
            .any(|t| t == theme.strings.baseline_prompt.as_ref()),
        "без базы — подсказка"
    );
    let _ = st.replace_baseline(Some((Arc::new(base), "base".into())));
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
            .any(|t| t == theme.strings.verdict_regression.as_ref())
    );

    // «Текущая как база»: сравнение с самим собой — без регрессий.
    let _ = click_text(&rig, &cap, &cfg, &mut st, &theme.strings.baseline_current);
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
            .any(|t| t == theme.strings.callsite_off.as_ref());
        assert_eq!(has, live, "управление записью — только для живых данных");
        if live {
            let ev = click_text(&rig, &cap, &cfg, &mut st, &theme.strings.callsite_off);
            let (_, state) = ev.callsite_state.expect("запрос управления");
            assert_eq!(state, CallsiteState::Off);
        }
    }
}

#[test]
fn new_data_within_the_throttle_schedules_one_wakeup_not_silence() {
    let mut cap = small(8, false);
    let cfg = cfg();
    let rig = Rig::new([1400.0, 900.0]);
    let mut st = ProfState::new();
    st.set_view(ProfView::Insights);
    let _ = settle(&rig, &cap, &cfg, &mut st);
    assert!(st.insights_report().is_some());
    // Новые данные сразу после расчёта: пересчёт рано (троттлинг), но
    // событийная панель не должна замолчать — разовый будильник.
    cap.add_annotation(prof_core::Annotation {
        start_ns: cap.start_ns(),
        end_ns: cap.start_ns() + 1,
        color: None,
        text: "mark".into(),
        thread_id: 0,
        user: true,
    });
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert!(!st.analysis_busy(), "рано — не считаем");
    let d = out.repaint_delay();
    assert!(
        d > Duration::ZERO && d <= Duration::from_millis(u64::from(cfg.analysis_refresh_ms as u32)),
        "будильник к концу троттлинга: {d:?}"
    );
}

#[test]
fn invalidate_drops_analysis_of_the_previous_capture() {
    let cap = small(9, false);
    let cfg = cfg();
    let rig = Rig::new([1400.0, 900.0]);
    let mut st = ProfState::new();
    st.set_view(ProfView::Insights);
    let _ = settle(&rig, &cap, &cfg, &mut st);
    assert!(st.insights_report().is_some());
    st.invalidate();
    assert!(
        st.insights_report().is_none(),
        "отчёт прежнего захвата сброшен"
    );
    assert!(!st.analysis_busy());
}

/// Бюджеты с двумя нарушенными порогами колсайта `draw`.
fn draw_budgets() -> prof_core::insights::Budgets {
    let mut b = prof_core::insights::Budgets::default();
    b.zone.insert(
        "draw".into(),
        prof_core::insights::ZoneBudget {
            mean_us: Some(0.001),
            p95_us: Some(0.001),
            ..Default::default()
        },
    );
    b
}

#[test]
fn set_budgets_every_frame_with_same_budgets_lets_insights_finish() {
    let cap = small(10, false);
    let cfg = cfg();
    let rig = Rig::new([1400.0, 900.0]);
    let mut st = ProfState::new();
    st.set_view(ProfView::Insights);
    let deadline = Instant::now() + Duration::from_secs(20);
    // Приложение отдаёт бюджеты каждый кадр (из своего конфига).
    loop {
        st.set_budgets(draw_budgets());
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
        if st.insights_report().is_some() && !st.analysis_busy() {
            break;
        }
        assert!(Instant::now() < deadline, "«Выводы» не досчитались");
        std::thread::sleep(Duration::from_millis(2));
    }
    let r = st.insights_report().unwrap();
    assert!(r.of_kind(InsightKind::ZoneBudget).count() >= 2);
    // Другие бюджеты — пересчёт.
    st.set_budgets(prof_core::insights::Budgets::default());
    assert!(
        st.insights_report().is_none(),
        "смена бюджетов — сброс отчёта"
    );
}

/// После расчёта при неизменных данных панель не заказывает кадров.
fn assert_idle_after_settle(view: ProfView, prepare: impl FnOnce(&mut ProfState, &Capture)) {
    let cap = small(11, false);
    let cfg = cfg();
    let rig = Rig::new([1400.0, 900.0]);
    let mut st = ProfState::new();
    st.set_view(view);
    prepare(&mut st, &cap);
    let _ = settle(&rig, &cap, &cfg, &mut st);
    assert!(!st.analysis_busy());
    let out = frame(&rig, vec![], &cap, &cfg, &mut st).0;
    assert_eq!(
        out.repaint_delay(),
        Duration::MAX,
        "{view:?}: кадр в простое после расчёта"
    );
    assert!(!st.analysis_busy(), "{view:?}: без нового расчёта");
}

#[test]
fn analysis_views_are_idle_after_computing() {
    assert_idle_after_settle(ProfView::Insights, |_, _| {});
    assert_idle_after_settle(ProfView::FindZone, |st, cap| {
        st.select_location(Some(id_of(cap, "draw")));
    });
    assert_idle_after_settle(ProfView::Compare, |st, _| {
        let _ = st.replace_baseline(Some((Arc::new(small(12, false)), "base".into())));
    });
}

#[test]
fn insight_selection_survives_recompute_with_new_numbers() {
    let cap = small(13, false);
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1400.0, 900.0]);
    let mut st = ProfState::new();
    st.set_budgets(draw_budgets());
    st.set_view(ProfView::Insights);
    let _ = settle(&rig, &cap, &cfg, &mut st);
    let report = st.insights_report().unwrap().clone();
    // Два вывода zone.budget одного колсайта (mean и p95): разные ключи.
    let draw: Vec<&prof_core::insights::Insight> = report
        .of_kind(InsightKind::ZoneBudget)
        .filter(|i| i.title.starts_with("draw:"))
        .collect();
    assert_eq!(draw.len(), 2, "{draw:#?}");
    assert_ne!(draw[0].key(), draw[1].key());
    // Выбрать второй — подробности именно его.
    let second = draw[1].clone();
    let _ = click_text(&rig, &cap, &cfg, &mut st, &second.title);
    assert_eq!(st.selected_insight(), Some(&second.key()));
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    let shown = out.texts().iter().filter(|t| **t == second.title).count();
    assert_eq!(shown, 2, "строка таблицы и заголовок подробностей");

    // Новая история с другими числами (draw медленнее): пересчёт. Поколение
    // не меньше прежнего — это продолжение записи, а не другой захват.
    let mut grown = small(13, true);
    while grown.generation() <= cap.generation() {
        grown.add_annotation(prof_core::Annotation {
            start_ns: grown.start_ns(),
            end_ns: grown.start_ns() + 1,
            color: None,
            text: "mark".into(),
            thread_id: 0,
            user: true,
        });
    }
    let _ = frame(&rig, vec![], &grown, &cfg, &mut st);
    let _ = click_text(&rig, &grown, &cfg, &mut st, &theme.strings.recompute);
    let out = settle(&rig, &grown, &cfg, &mut st);
    let fresh = st
        .insights_report()
        .unwrap()
        .insights
        .iter()
        .find(|i| i.key() == second.key())
        .expect("тот же вывод в новом отчёте")
        .clone();
    assert_ne!(fresh.title, second.title, "числа изменились");
    assert_eq!(
        st.selected_insight(),
        Some(&second.key()),
        "выделение осталось"
    );
    let shown = out.texts().iter().filter(|t| **t == fresh.title).count();
    assert_eq!(shown, 2, "подробности — того же вывода: {:?}", out.texts());
}

/// Подпись снимка-базы — сколько записано, а не сколько до конца
/// аннотации из будущего.
#[test]
fn baseline_label_ignores_a_future_annotation() {
    use prof_core::LocationId;
    let mut w = prof_core::format::BlockWriter::new();
    w.begin(Vec::new(), 1, 0, 0);
    w.zone_begin(0, LocationId::from_raw(1));
    w.zone_end(500_000_000, false);
    w.annotation(500_000_000, 3_600_500_000_000, None, "план");
    let mut cap = Capture::new();
    cap.ingest_block(&w.finish());
    let (cfg, theme) = (cfg(), ProfTheme::dark());
    let rig = Rig::new([1400.0, 900.0]);
    let mut st = ProfState::new();
    st.set_view(ProfView::Compare);
    let _ = click_text(&rig, &cap, &cfg, &mut st, &theme.strings.baseline_current);
    let out = settle(&rig, &cap, &cfg, &mut st);
    let want = format!("{} (500 ms)", theme.strings.baseline_snapshot);
    assert!(
        out.texts().iter().any(|t| t.contains(&want)),
        "{:?}",
        out.texts()
    );
}
