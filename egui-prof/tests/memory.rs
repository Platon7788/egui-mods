//! Память в панели: вид «Память» (расчёт в фоне, сводка, зоны, утечки со
//! стеком, churn по кадрам, пулы, переходы на таймлайн и в «Найти зону»),
//! переход из «Выводов» по стеку, дорожки памяти на таймлайне
//! (`O(пикселей)`), событийность (после расчёта — ни одного кадра).
//!
//! Захват — синтетика `prof_core` с учётом памяти: churn в `physics`
//! (стек 2), утечка 1 КиБ на кадр в `ai` (стек 1), текстура пула
//! `textures` в `decode` рабочего потока (стек 3), модули `synth.exe` и
//! `ntdll.dll`.

mod common;

use std::time::{Duration, Instant};

use common::frame;
use egui::{Modifiers, Pos2};
use egui_prof::{MemoryTab, ProfConfig, ProfState, ProfTheme, ProfView};
use egui_test_rig::{FrameOutput, Rig, TextHit, ev};
use prof_core::analysis::synth::{SynthConfig, synth_capture};
use prof_core::insights::{AllocBudget, Budgets};
use prof_core::{Capture, LocationId, TimeRange};

fn cap(frames: u32) -> Capture {
    synth_capture(&SynthConfig {
        frames,
        memory: true,
        ..SynthConfig::default()
    })
}

fn cfg() -> ProfConfig {
    ProfConfig {
        live: false,
        timeline_fraction: 0.3,
        ..ProfConfig::default()
    }
}

fn settle(rig: &Rig, cap: &Capture, cfg: &ProfConfig, st: &mut ProfState) -> FrameOutput {
    let deadline = Instant::now() + Duration::from_secs(30);
    let _ = frame(rig, vec![], cap, cfg, st);
    while st.analysis_busy() || !st.analysis_quiescent() {
        assert!(Instant::now() < deadline, "фоновый расчёт завис");
        std::thread::sleep(Duration::from_millis(5));
        let _ = frame(rig, vec![], cap, cfg, st);
    }
    frame(rig, vec![], cap, cfg, st).0
}

/// Середина надписи по чернилам: у надписей в строке с переносом
/// (`horizontal_wrapped`) галлея начинается от края строки.
fn center(h: &TextHit) -> Pos2 {
    h.pos + h.galley.mesh_bounds.center().to_vec2()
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

/// Текст внутри нижнего вида (не на таймлайне и не в полосах сверху).
fn hit_in_detail(out: &FrameOutput, st: &ProfState, f: impl Fn(&str) -> bool) -> Option<TextHit> {
    let r = st.detail_rect();
    out.text_hits()
        .into_iter()
        .find(|h| f(&h.text) && r.contains(center(h)))
}

fn location(cap: &Capture, name: &str) -> LocationId {
    let i = cap
        .locations()
        .iter()
        .position(|l| l.name == name)
        .unwrap_or_else(|| panic!("колсайт {name}"));
    LocationId::from_raw(u32::try_from(i + 1).unwrap())
}

fn memory_state() -> ProfState {
    let mut st = ProfState::new();
    st.set_paused(true);
    st.set_view(ProfView::Memory);
    st
}

#[test]
fn memory_view_computes_in_background_and_shows_summary_and_callsites() {
    let cap = cap(120);
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1500.0, 1000.0]);
    let mut st = memory_state();
    let out = settle(&rig, &cap, &cfg, &mut st);
    let r = st.memory_report().expect("отчёт посчитан");
    // Вся история (область по умолчанию): churn 24 пары на кадр, утечка
    // 1 КиБ на кадр, текстуры.
    assert!(!st.memory_window_only());
    assert_eq!(r.leaks.iter().map(|g| g.count).sum::<u64>(), 120 + 1);
    assert_eq!(r.summary.live_end, 120 * 1024 + (256 << 10));
    assert!(r.summary.allocs >= 120 * 25);
    // Сводка: занятая память и пик — текстом, пик — ссылкой.
    let texts = out.texts();
    let live = format!(
        "{}: {}",
        theme.s_mem_live,
        egui_prof::fmt::bytes(r.summary.live_end)
    );
    assert!(texts.contains(&live), "сводка: {texts:?}");
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with(theme.s_mem_peak.as_ref())),
        "пик: {texts:?}"
    );
    // Зоны: `physics` (churn) и `ai` (утечка) — строками таблицы.
    for name in ["physics", "ai", "decode"] {
        assert!(
            hit_in_detail(&out, &st, |t| t == name).is_some(),
            "строка {name}: {texts:?}"
        );
    }
    // Событийность: расчёт принят — кадров больше не просим.
    assert_eq!(out.repaint_delay(), Duration::MAX, "простой после расчёта");
    let again = frame(&rig, vec![], &cap, &cfg, &mut st).0;
    assert_eq!(again.repaint_delay(), Duration::MAX);
    assert!(!st.analysis_busy(), "без пересчёта на пустом кадре");
}

#[test]
fn callsite_row_leads_to_find_zone_and_selection_survives_recompute() {
    let cap = cap(60);
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1500.0, 1000.0]);
    let mut st = memory_state();
    let out = settle(&rig, &cap, &cfg, &mut st);
    let physics = location(&cap, "physics");
    let row = hit_in_detail(&out, &st, |t| t == "physics").expect("строка physics");
    let _ = click(&rig, &cap, &cfg, &mut st, center(&row));
    assert_eq!(st.selected_memory_callsite(), Some(physics));
    // Пересчёт (другая область) — выделение по ключу остаётся.
    st.set_memory_window_only(true);
    st.set_window(TimeRange::new(cap.start_ns(), cap.end_ns()));
    let out = settle(&rig, &cap, &cfg, &mut st);
    assert_eq!(st.selected_memory_callsite(), Some(physics));
    let find = hit_in_detail(&out, &st, |t| t == theme.s_view_find.as_ref())
        .expect("кнопка «Найти зону» у выбранной зоны");
    let ev = click(&rig, &cap, &cfg, &mut st, center(&find));
    assert_eq!(ev.view_changed, Some(ProfView::FindZone));
    assert_eq!(st.view(), ProfView::FindZone);
    assert_eq!(st.selected_location(), Some(physics));
    let out = settle(&rig, &cap, &cfg, &mut st);
    let r = st.find_result().expect("«Найти зону» посчитана");
    assert_eq!(r.hits.len(), 60, "все экземпляры physics");
    assert_eq!(out.repaint_delay(), Duration::MAX);
}

#[test]
fn peak_link_moves_the_window_to_the_peak() {
    let cap = cap(60);
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1500.0, 1000.0]);
    let mut st = memory_state();
    let out = settle(&rig, &cap, &cfg, &mut st);
    let (_, peak_t) = st
        .memory_report()
        .and_then(|r| r.summary.peak)
        .expect("пик окна");
    let link = hit_in_detail(&out, &st, |t| t.starts_with(theme.s_mem_peak.as_ref()))
        .expect("ссылка на пик");
    let ev = click(&rig, &cap, &cfg, &mut st, center(&link));
    assert!(ev.window_changed.is_some(), "переход по ссылке");
    let w = st.window();
    assert!(
        w.start_ns <= peak_t && peak_t < w.end_ns,
        "{w:?} ∌ {peak_t}"
    );
    // Окно — кадр с пиком, а не вся история.
    assert!(w.len() < 40_000_000, "окно на кадр: {w:?}");
}

#[test]
fn churn_frame_click_sets_window_to_the_frame() {
    let cap = cap(40);
    let cfg = cfg();
    let rig = Rig::new([1500.0, 1000.0]);
    let mut st = memory_state();
    st.set_memory_tab(MemoryTab::Frames);
    let _ = settle(&rig, &cap, &cfg, &mut st);
    let r = st.memory_report().expect("отчёт");
    assert_eq!(r.frames.len(), 40);
    // Столбики кадров — по всей ширине нижнего вида: середина — кадр ~20.
    let d = st.detail_rect();
    let at = Pos2::new(d.center().x, d.bottom() - 30.0);
    let ev = click(&rig, &cap, &cfg, &mut st, at);
    let number = ev.frame_selected.expect("кадр выбран");
    let fs = cap.main_frames().expect("кадры");
    let i = usize::try_from(number - fs.frame_number(0)).unwrap();
    let f = fs.frame(i).expect("кадр");
    let w = st.window();
    assert!(
        w.start_ns <= f.start_ns && w.end_ns >= f.end_ns && w.len() <= f.len() + 2,
        "окно на кадр #{number}: {w:?} vs {f:?}"
    );
    assert!((15..=25).contains(&i), "кадр под курсором: {i}");
}

#[test]
fn pool_filter_limits_the_report_to_the_pool() {
    let cap = cap(50);
    let cfg = cfg();
    let rig = Rig::new([1500.0, 1000.0]);
    let mut st = memory_state();
    let _ = settle(&rig, &cap, &cfg, &mut st);
    let all = st.memory_report().expect("отчёт").summary;
    let textures = cap
        .mem()
        .pools()
        .iter()
        .map(prof_core::PoolTrack::id)
        .find(|&id| id != 0)
        .expect("пул textures");
    st.set_memory_pool(Some(textures));
    st.set_memory_tab(MemoryTab::Pools);
    let out = settle(&rig, &cap, &cfg, &mut st);
    let r = st.memory_report().expect("отчёт по пулу");
    assert!(r.pools.iter().all(|p| p.pool == textures), "{:?}", r.pools);
    assert_eq!(r.summary.allocs, 50, "одна текстура на кадр");
    assert_eq!(r.summary.live_end, 256 << 10, "жива последняя");
    assert!(r.summary.allocs < all.allocs);
    assert!(
        hit_in_detail(&out, &st, |t| t == "textures").is_some(),
        "пул строкой: {:?}",
        out.texts()
    );
    // Снять фильтр — снова все пулы.
    st.set_memory_pool(None);
    let _ = settle(&rig, &cap, &cfg, &mut st);
    assert_eq!(
        st.memory_report().expect("отчёт").summary.allocs,
        all.allocs
    );
}

#[test]
fn leak_group_shows_its_stack_as_module_offsets_and_copies_it() {
    let cap = cap(30);
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1500.0, 1000.0]);
    let mut st = memory_state();
    st.set_memory_tab(MemoryTab::Leaks);
    let out = settle(&rig, &cap, &cfg, &mut st);
    // Группа по стеку: верхний кадр `модуль+смещение` и глубина.
    let row = hit_in_detail(&out, &st, |t| t.starts_with("synth.exe+0x12340"))
        .unwrap_or_else(|| panic!("группа утечки со стеком: {:?}", out.texts()));
    assert!(row.text.ends_with("(4)"), "{}", row.text);
    let _ = click(&rig, &cap, &cfg, &mut st, center(&row));
    assert_eq!(st.selected_memory_leak_stack(), Some(1));
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    for line in [
        "synth.exe+0x12340",
        "synth.exe+0x20010",
        "ntdll.dll+0x51234",
    ] {
        assert!(
            hit_in_detail(&out, &st, |t| t.ends_with(line)).is_some(),
            "кадр стека {line}: {:?}",
            out.texts()
        );
    }
    let copy = hit_in_detail(&out, &st, |t| t == theme.s_copy_stack.as_ref()).expect("копировать");
    let _ = frame(&rig, common::hover(center(&copy)), &cap, &cfg, &mut st);
    let copied = rig.frame(ev::click(center(&copy), Modifiers::NONE), |ui| {
        let _ = egui_prof::prof_view(ui, egui::Id::new("prof"), &cap, &cfg, &theme, &mut st);
    });
    assert_eq!(
        copied.copied_text().as_deref(),
        Some("synth.exe+0x12340\nsynth.exe+0x20010\nsynth.exe+0x30100\nntdll.dll+0x51234")
    );
    // Группы по зоне: та же утечка — строкой зоны `ai`.
    let by_zone = hit_in_detail(&out, &st, |t| t == theme.s_group_callsite.as_ref())
        .expect("группировка по зоне");
    let _ = click(&rig, &cap, &cfg, &mut st, center(&by_zone));
    let out = settle(&rig, &cap, &cfg, &mut st);
    let r = st.memory_report().expect("отчёт");
    let ai = location(&cap, "ai");
    assert!(
        r.leaks.iter().any(|g| g.callsite == ai && g.count == 30),
        "{:?}",
        r.leaks
    );
    assert!(hit_in_detail(&out, &st, |t| t == "ai").is_some());
}

#[test]
fn callstack_evidence_in_insights_opens_the_leak_in_memory_view() {
    let cap = cap(150);
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1500.0, 1000.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    st.set_budgets(Budgets {
        alloc: Some(AllocBudget {
            leak_min_bytes: Some(16 << 10),
            ..AllocBudget::default()
        }),
        ..Budgets::default()
    });
    st.set_view(ProfView::Insights);
    let out = settle(&rig, &cap, &cfg, &mut st);
    let row = hit_in_detail(&out, &st, |t| t == "alloc.leak")
        .unwrap_or_else(|| panic!("вывод alloc.leak: {:?}", out.texts()));
    let _ = click(&rig, &cap, &cfg, &mut st, center(&row));
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    let link = hit_in_detail(&out, &st, |t| t.starts_with("synth.exe+0x12340 ←"))
        .unwrap_or_else(|| panic!("стек в доказательствах: {:?}", out.texts()));
    let ev = click(&rig, &cap, &cfg, &mut st, center(&link));
    assert_eq!(ev.view_changed, Some(ProfView::Memory));
    assert_eq!(st.view(), ProfView::Memory);
    assert_eq!(st.memory_tab(), MemoryTab::Leaks);
    let out = settle(&rig, &cap, &cfg, &mut st);
    assert_eq!(
        st.selected_memory_leak_stack(),
        Some(1),
        "группа стека выбрана"
    );
    assert!(
        hit_in_detail(&out, &st, |t| t.ends_with("ntdll.dll+0x51234")).is_some(),
        "подробности со стеком: {:?}",
        out.texts()
    );
    let _ = theme;
}

#[test]
fn memory_lanes_cost_pixels_not_events_and_are_opt_out() {
    let small = cap(40);
    let big = cap(400);
    let cfg = ProfConfig {
        live: false,
        ..ProfConfig::default()
    };
    let rig = Rig::new([1200.0, 900.0]);
    let run = |cap: &Capture, cfg: &ProfConfig| {
        let mut st = ProfState::new();
        st.set_paused(true);
        st.set_window(cap.time_range());
        let _ = frame(&rig, vec![], cap, cfg, &mut st);
        let (out, _) = frame(&rig, vec![], cap, cfg, &mut st);
        (st.debug().mem_buckets, st.timeline_rect().width(), out)
    };
    let (a, width, out) = run(&small, &cfg);
    let (b, _, _) = run(&big, &cfg);
    // Два пула (куча и textures) и «вся память» — три дорожки по корзине
    // на пиксель, сколько бы событий ни было.
    let lanes = 3;
    let per_lane = width.ceil() as usize;
    assert_eq!(a, lanes * per_lane, "корзин: {a}");
    assert_eq!(b, a, "в 10 раз больше событий — те же корзины");
    let theme = ProfTheme::dark();
    assert!(
        out.has_text(theme.s_mem_total.as_ref()),
        "{:?}",
        out.texts()
    );
    assert!(out.has_text("textures"));
    assert!(out.has_text(theme.s_heap.as_ref()));
    // Выключено — дорожек нет.
    let off = ProfConfig {
        show_memory: false,
        ..cfg
    };
    let (n, _, out) = run(&big, &off);
    assert_eq!(n, 0);
    assert!(!out.has_text(theme.s_mem_total.as_ref()));
    // Захват без памяти — дорожек нет и при включённой настройке.
    let plain = synth_capture(&SynthConfig {
        frames: 40,
        ..SynthConfig::default()
    });
    let (n, _, _) = run(&plain, &cfg);
    assert_eq!(n, 0);
}

#[test]
fn capture_without_memory_shows_hint_and_submits_nothing() {
    let cap = synth_capture(&SynthConfig {
        frames: 20,
        ..SynthConfig::default()
    });
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1400.0, 900.0]);
    let mut st = memory_state();
    // Первые кадры — раскладка списков выбора (проход измерения egui).
    for _ in 0..2 {
        let _ = frame(&rig, vec![], &cap, &cfg, &mut st);
    }
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    assert!(
        out.has_text(theme.s_no_memory.as_ref()),
        "{:?}",
        out.texts()
    );
    assert!(!st.analysis_busy(), "расчёт не нужен");
    assert_eq!(out.repaint_delay(), Duration::MAX);
}
