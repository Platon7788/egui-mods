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

use std::time::Duration;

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
        ..ProfConfig::default()
    }
}

fn settle(rig: &Rig, cap: &Capture, cfg: &ProfConfig, st: &mut ProfState) -> FrameOutput {
    common::settle(rig, cap, cfg, st)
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
    let ev = frame(rig, ev::click(at, Modifiers::NONE), cap, cfg, st).1;
    // Переход окна анимирован — дождаться цели.
    let _ = common::finish(rig, cap, cfg, st);
    ev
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
        theme.strings.mem_live,
        egui_prof::fmt::bytes(r.summary.live_end)
    );
    assert!(texts.contains(&live), "сводка: {texts:?}");
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with(theme.strings.mem_peak.as_ref())),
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
    let find = hit_in_detail(&out, &st, |t| t == theme.strings.view_find.as_ref())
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
    let link = hit_in_detail(&out, &st, |t| {
        t.starts_with(theme.strings.mem_peak.as_ref())
    })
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
    let copy =
        hit_in_detail(&out, &st, |t| t == theme.strings.copy_stack.as_ref()).expect("копировать");
    let _ = frame(&rig, common::hover(center(&copy)), &cap, &cfg, &mut st);
    let copied = rig.frame(ev::click(center(&copy), Modifiers::NONE), |ui| {
        let _ = common::show_id(ui, egui::Id::unique("prof"), &cap, &cfg, &theme, &mut st);
    });
    assert_eq!(
        copied.copied_text().as_deref(),
        Some("synth.exe+0x12340\nsynth.exe+0x20010\nsynth.exe+0x30100\nntdll.dll+0x51234")
    );
    // Группы по зоне: та же утечка — строкой зоны `ai`.
    let by_zone = hit_in_detail(&out, &st, |t| t == theme.strings.group_callsite.as_ref())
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
    let link = hit_in_detail(&out, &st, |t| t.starts_with("synth.exe+0x12340 ‹"))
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
    // сетки на 1–2 пикселя (ширина корзины — степень двойки нс, не меньше
    // окна / ширины), сколько бы событий ни было.
    let lanes = 3;
    let per_lane = width.ceil() as usize;
    for n in [a, b] {
        assert!(
            n <= lanes * (per_lane + 1) && n >= lanes * per_lane / 2,
            "корзин: {n} на {lanes} × {per_lane} px"
        );
    }
    let theme = ProfTheme::dark();
    assert!(
        out.has_text(theme.strings.mem_total.as_ref()),
        "{:?}",
        out.texts()
    );
    assert!(out.has_text("textures"));
    assert!(out.has_text(theme.strings.heap.as_ref()));
    // Выключено — дорожек нет.
    let off = ProfConfig {
        show_memory: false,
        ..cfg
    };
    let (n, _, out) = run(&big, &off);
    assert_eq!(n, 0);
    assert!(!out.has_text(theme.strings.mem_total.as_ref()));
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
        out.has_text(theme.strings.no_memory.as_ref()),
        "{:?}",
        out.texts()
    );
    assert!(!st.analysis_busy(), "расчёт не нужен");
    assert_eq!(out.repaint_delay(), Duration::MAX);
}

// ── Паритет с Tracy: дерево стеков и список выделений ─────────────────

#[test]
fn stacks_tab_builds_tree_both_directions_and_goes_idle() {
    let cap = cap(40);
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1500.0, 1000.0]);
    let mut st = memory_state();
    st.set_memory_tab(MemoryTab::Stacks);
    let out = settle(&rig, &cap, &cfg, &mut st);
    let r = st.memory_report().expect("отчёт");
    let t = st.memory_stack_tree().expect("дерево стеков посчитано");
    assert!(!t.options().bottom_up);
    // Сумма корней = итоги окна (каждый стек — в одном корне).
    let roots: u64 = t
        .roots()
        .iter()
        .map(|&i| t.node(i).expect("корень").mem.alloc_bytes)
        .sum();
    assert_eq!(roots, r.summary.alloc_bytes);
    assert_eq!(t.total().alloc_bytes, r.summary.alloc_bytes);
    // Сверху вниз: корень — внешний кадр `ntdll.dll+…`, раскрыт горячий
    // путь до кадров `synth.exe`.
    assert!(
        hit_in_detail(&out, &st, |s| s.starts_with("ntdll.dll+0x")).is_some(),
        "корень: {:?}",
        out.texts()
    );
    assert!(
        hit_in_detail(&out, &st, |s| s.starts_with("synth.exe+0x")).is_some(),
        "горячий путь раскрыт: {:?}",
        out.texts()
    );
    assert!(out.has_text(theme.strings.col_frame.as_ref()));
    // Событийность: дерево принято — простой.
    assert_eq!(out.repaint_delay(), Duration::MAX, "простой после расчёта");
    // Снизу вверх: корни — места выделения, пересчёт сразу.
    let up =
        hit_in_detail(&out, &st, |s| s == theme.strings.bottom_up.as_ref()).expect("снизу вверх");
    let _ = click(&rig, &cap, &cfg, &mut st, center(&up));
    let out = settle(&rig, &cap, &cfg, &mut st);
    let t = st.memory_stack_tree().expect("дерево");
    assert!(t.options().bottom_up);
    let leak_site = t
        .roots()
        .iter()
        .filter_map(|&i| t.node(i))
        .find(|n| n.frame == 0x1_4001_2340 || n.stack == 1);
    assert!(leak_site.is_some(), "место утечки — корень снизу вверх");
    assert_eq!(out.repaint_delay(), Duration::MAX);
    // Только живые: итог — живые байты окна.
    st.set_memory_stacks_live(true);
    let _ = settle(&rig, &cap, &cfg, &mut st);
    let t = st.memory_stack_tree().expect("дерево");
    let r = st.memory_report().expect("отчёт");
    assert!(t.options().live_only);
    assert_eq!(t.total().live_bytes, r.leak_bytes_total);
}

#[test]
fn allocations_tab_lists_filters_jumps_and_draws_only_visible_rows() {
    let cap = cap(120);
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1500.0, 1000.0]);
    let mut st = memory_state();
    st.set_memory_tab(MemoryTab::Allocations);
    let out = settle(&rig, &cap, &cfg, &mut st);
    let allocs = cap.mem().events().iter().filter(|e| e.is_alloc()).count();
    assert!(allocs > 3000, "{allocs}");
    assert_eq!(st.memory_alloc_count(), Some(allocs));
    // Кадр рисует только видимые строки: ячейки — десятки строк × 9
    // колонок, а не тысячи выделений.
    let cells = st.debug().mem_list_cells;
    assert!(cells > 0 && cells < 60 * 9, "ячеек за кадр: {cells}");
    assert_eq!(out.repaint_delay(), Duration::MAX, "простой после расчёта");
    // Живые: столько же, сколько утечек отчёта.
    st.set_memory_allocs_live(true);
    let _ = settle(&rig, &cap, &cfg, &mut st);
    let r = st.memory_report().expect("отчёт");
    assert_eq!(
        st.memory_alloc_count().map(|n| n as u64),
        Some(r.leak_count_total)
    );
    // Мин. размер: только текстуры пула (256 КиБ).
    st.set_memory_allocs_live(false);
    st.set_memory_allocs_min_size(128 << 10);
    let out = settle(&rig, &cap, &cfg, &mut st);
    let big = cap
        .mem()
        .events()
        .iter()
        .filter(|e| e.is_alloc() && e.size >= 128 << 10)
        .count();
    assert!(big > 0);
    assert_eq!(st.memory_alloc_count(), Some(big));
    // Строка → подробности: к моменту на таймлайне и к стеку в дереве.
    let row = hit_in_detail(&out, &st, |s| {
        s == theme.strings.alloc_live.as_ref() || s == theme.strings.alloc_freed.as_ref()
    })
    .unwrap_or_else(|| panic!("строка выделения: {:?}", out.texts()));
    let _ = click(&rig, &cap, &cfg, &mut st, center(&row));
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    let moment = hit_in_detail(&out, &st, |s| s == theme.strings.goto_moment.as_ref())
        .unwrap_or_else(|| panic!("к моменту: {:?}", out.texts()));
    let before = st.window();
    let ev = click(&rig, &cap, &cfg, &mut st, center(&moment));
    assert!(ev.window_changed.is_some(), "окно — на момент выделения");
    assert_ne!(st.window(), before);
    let (out, _) = frame(&rig, vec![], &cap, &cfg, &mut st);
    let to_tree = hit_in_detail(&out, &st, |s| s == theme.strings.stack_in_tree.as_ref())
        .unwrap_or_else(|| panic!("стек в дереве: {:?}", out.texts()));
    let _ = click(&rig, &cap, &cfg, &mut st, center(&to_tree));
    assert_eq!(st.memory_tab(), MemoryTab::Stacks);
    let out = settle(&rig, &cap, &cfg, &mut st);
    assert!(st.memory_stack_tree().is_some());
    // Стек текстуры (3): путь раскрыт до места выделения.
    assert!(
        hit_in_detail(&out, &st, |s| s.starts_with("synth.exe+0x")).is_some(),
        "{:?}",
        out.texts()
    );
    assert_eq!(out.repaint_delay(), Duration::MAX);
}

#[test]
fn leak_totals_show_all_groups_before_truncation() {
    let cap = cap(30);
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1500.0, 1000.0]);
    let mut st = memory_state();
    st.set_memory_tab(MemoryTab::Leaks);
    let out = settle(&rig, &cap, &cfg, &mut st);
    let r = st.memory_report().expect("отчёт");
    assert!(r.leak_groups_total >= 1);
    assert_eq!(r.leak_groups_total, r.leaks.len(), "меньше предела — все");
    let want = format!(
        "{} {}, {}",
        r.leak_groups_total,
        theme.strings.leak_groups,
        egui_prof::fmt::bytes(r.leak_bytes_total)
    );
    assert!(out.has_text(&want), "{want}: {:?}", out.texts());
}

#[test]
fn transport_loss_is_shown_as_unknown_fate_in_summary() {
    use prof_core::format::{AllocRecord, BlockWriter};
    let mut c = Capture::new();
    let mut w = BlockWriter::new();
    let alloc = |ptr: u64, size: u64| AllocRecord {
        ptr,
        size,
        align: 8,
        ..AllocRecord::default()
    };
    w.begin(Vec::new(), 1, 0, 0);
    w.mem_alloc(100, &alloc(0x10, 100));
    w.mem_alloc(110, &alloc(0x20, 50));
    c.ingest_block(&w.finish());
    w.begin(Vec::new(), 2, 0, 0);
    w.mem_alloc(120, &alloc(0x30, 7));
    c.ingest_block(&w.finish());
    // Блок 1 потока 1 потерян (разрыв `seq`).
    w.begin(Vec::new(), 1, 2, 0);
    w.mem_alloc(310, &alloc(0x50, 1));
    c.ingest_block(&w.finish());
    // Конец партии: отложенные события применены.
    c.set_settle_ns(0);
    c.begin_batch();
    let lost = c.mem().lost();
    assert!(lost.0 > 0, "потеря учтена: {lost:?}");
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1500.0, 1000.0]);
    let mut st = memory_state();
    let out = settle(&rig, &c, &cfg, &mut st);
    let r = st.memory_report().expect("отчёт");
    assert_eq!(r.summary.lost, lost);
    let want = format!(
        "{} {} ({})",
        theme.strings.mem_lost,
        lost.0,
        egui_prof::fmt::bytes(lost.1)
    );
    assert!(out.has_text(&want), "{want}: {:?}", out.texts());
    // Не утечки: только известной судьбы.
    assert!(r.leak_bytes_total <= c.mem().live_bytes());
    assert!(
        r.leak_bytes_total < 150,
        "блоки потока с потерей — не утечки"
    );
}

#[test]
fn incomplete_memory_recording_is_warned_in_summary_and_leaks() {
    use prof_core::format::{AllocRecord, BlockWriter};
    let mut c = Capture::new();
    let mut w = BlockWriter::new();
    let alloc = |ptr: u64, size: u64| AllocRecord {
        ptr,
        size,
        align: 8,
        ..AllocRecord::default()
    };
    w.begin(Vec::new(), 1, 0, 0);
    w.mem_alloc(100, &alloc(0x10, 100));
    c.ingest_block(&w.finish());
    // Кольцо потока переполнилось: 1234 события потеряны после начала
    // учёта (освобождение 0x10 могло быть среди них).
    w.begin(Vec::new(), 1, 1, 1234);
    w.mem_alloc(300, &alloc(0x20, 10));
    c.ingest_block(&w.finish());
    c.set_settle_ns(0);
    c.begin_batch();
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1500.0, 1000.0]);
    let mut st = memory_state();
    let out = settle(&rig, &c, &cfg, &mut st);
    let head = format!(
        "{} {} 1234",
        egui_icons::icons::ICON_WARNING.codepoint,
        theme.strings.mem_incomplete
    );
    let warned = |out: &FrameOutput| {
        out.texts().into_iter().find(|t| {
            t.starts_with(&head) && t.contains(theme.strings.mem_incomplete_note.as_ref())
        })
    };
    assert!(warned(&out).is_some(), "сводка: {:?}", out.texts());
    // И прямо над утечками.
    st.set_memory_tab(MemoryTab::Leaks);
    let out = settle(&rig, &c, &cfg, &mut st);
    let n = out.texts().iter().filter(|t| t.starts_with(&head)).count();
    assert_eq!(n, 2, "сводка и утечки: {:?}", out.texts());

    // Полная запись — без предупреждения.
    let full = cap(10);
    let mut st = memory_state();
    let out = settle(&rig, &full, &cfg, &mut st);
    assert!(warned(&out).is_none(), "{:?}", out.texts());
}

#[test]
fn thinned_memory_and_lost_blocks_are_warned_once_each() {
    use prof_core::format::{AllocRecord, BlockWriter};
    let alloc = |ptr: u64| AllocRecord {
        ptr,
        size: 16,
        align: 8,
        ..AllocRecord::default()
    };
    let mut c = Capture::new();
    let mut w = BlockWriter::new();
    // Зоны с 50, память — только с 400: «память с T».
    w.begin(Vec::new(), 1, 0, 0);
    w.zone_begin(50, prof_core::LocationId::from_raw(1));
    w.zone_end(60, false);
    w.mem_alloc(400, &alloc(0x10));
    c.ingest_block(&w.finish());
    // Блок 1 потерян (разрыв seq), в блоке 2 память прорежена.
    w.begin(Vec::new(), 1, 2, 0);
    w.mem_alloc(500, &alloc(0x20));
    w.mem_loss(600, 77);
    c.ingest_block(&w.finish());
    c.set_settle_ns(0);
    c.begin_batch();
    let cfg = cfg();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1500.0, 1000.0]);
    let mut st = memory_state();
    let out = settle(&rig, &c, &cfg, &mut st);
    // Считаем надписи самого вида «Память»: карточка источника выше него
    // показывает «Пропуск в истории» сама (общая сводка источника).
    let detail = st.detail_rect();
    let count = |needle: &str| {
        out.text_hits()
            .into_iter()
            .filter(|h| h.pos.y >= detail.top() && h.text.contains(needle))
            .count()
    };
    assert_eq!(
        count(theme.strings.mem_thinned.as_ref()),
        1,
        "{:?}",
        out.texts()
    );
    assert!(out.texts().iter().any(|t| t.contains("77")));
    // Потерянный блок — одно число: в предупреждении памяти, без второго
    // «пропуска в истории».
    assert_eq!(
        count(theme.strings.history_gap.as_ref()),
        0,
        "{:?}",
        out.texts()
    );
    assert_eq!(count(theme.strings.mem_lost_blocks.as_ref()), 1);
    // Память начинается позже зон.
    assert_eq!(
        count(theme.strings.mem_since.as_ref()),
        1,
        "{:?}",
        out.texts()
    );
    // Это не потеря кольцами: подсказка про размер кольца не нужна — а
    // предупреждения о таблице стеков у внешней истории нет.
    assert_eq!(count(theme.strings.mem_stacks_dropped.as_ref()), 0);
}
