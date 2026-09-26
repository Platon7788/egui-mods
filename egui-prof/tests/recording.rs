//! Ограничения записи (SPEC §4.6) в панели: сводка полосы инструментов с
//! подсказкой, пометка строки статистики, подсказка зоны на таймлайне.
//!
//! Состояние колсайтов — общее для процесса, и преамбула позднего синка
//! честно отдаёт все ограничения процесса. Поэтому тесты файла идут по
//! одному (мьютекс), а состояние возвращается и при панике (`Drop`).

mod common;

use std::sync::{Mutex, MutexGuard, PoisonError};

use common::{Slots, collect, frame, hover, manual, zone};
use egui::{Pos2, pos2};
use egui_prof::{ProfConfig, ProfState, ProfTheme, ProfView};
use egui_test_rig::{FrameOutput, Rig};
use prof_core::{CallsiteState, Capture, LocationId, TimeRange, set_callsite_state};

const US: u64 = 1_000;

static SERIAL: Mutex<()> = Mutex::new(());

/// Захват с ограничениями; пока жив — тест единственный, при сбросе
/// колсайт снова «вкл».
struct Restricted {
    cap: Capture,
    sampled: LocationId,
    leaf: LocationId,
    _serial: MutexGuard<'static, ()>,
}

impl Drop for Restricted {
    fn drop(&mut self) {
        set_callsite_state(self.sampled, CallsiteState::On);
    }
}

/// Корень с листьями: `slow` (длинный, пишется), `leaf` (короткий,
/// выбрасывается фильтром `min_zone_ns`); колсайт `sampled` записан, потом
/// прорежен до 1/4.
fn restricted(names: [&'static str; 4]) -> Restricted {
    let serial = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
    let [root, slow, leaf, sampled] = names;
    let p = manual();
    p.set_min_zone_ns(100);
    let mut s = Slots::default();
    let sampled_id = s.id(sampled);
    let leaf_id = s.id(leaf);
    {
        let _r = p.zone_id(s.id(root));
        for _ in 0..3 {
            zone(&p, &mut s, leaf, 10);
        }
        zone(&p, &mut s, slow, 50 * US);
        zone(&p, &mut s, sampled, 20 * US);
    }
    let mut col = collect(&p);
    set_callsite_state(sampled_id, CallsiteState::Sampled(4));
    p.advance(US);
    let _ = col.update();
    Restricted {
        cap: col.capture().clone(),
        sampled: sampled_id,
        leaf: leaf_id,
        _serial: serial,
    }
}

fn fit(st: &mut ProfState, cap: &Capture) {
    st.set_window(TimeRange::new(cap.start_ns(), cap.end_ns()));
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

#[test]
fn toolbar_summary_counts_restrictions_and_explains_on_hover() {
    let r = restricted(["bar.root", "bar.slow", "bar.leaf", "bar.sampled"]);
    let cap = &r.cap;
    assert_eq!(cap.callsite_state(r.sampled), CallsiteState::Sampled(4));
    assert_eq!(cap.filtered_zones(r.leaf).map(|f| f.count), Some(3));
    let cfg = ProfConfig::default();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1400.0, 700.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    let _ = frame(&rig, vec![], cap, &cfg, &mut st);
    let (out, _) = frame(&rig, vec![], cap, &cfg, &mut st);
    let summary = out
        .text_hits()
        .into_iter()
        .find(|h| h.text.contains(theme.strings.restricted.as_ref()))
        .unwrap_or_else(|| panic!("сводка с ограничениями: {:?}", out.texts()));
    assert!(
        summary.text.ends_with(" · 1 огранич. · отфильтровано 3"),
        "{}",
        summary.text
    );

    // Подержать указатель — подсказка с колсайтом, причиной и фильтром.
    // Метка выровнена вправо: раскладка сдвинута от якоря (`galley.rect`).
    let at = summary.pos + summary.galley.rect.center().to_vec2();
    let out = hold(&rig, at, cap, &cfg, &mut st);
    let texts = out.texts();
    let has = |needle: &str| texts.iter().any(|t| t == needle);
    assert!(has(&theme.strings.restricted_title), "{texts:?}");
    assert!(has("bar.sampled — выборка 1/4 · вручную"), "{texts:?}");
    assert!(has("Короткие зоны не записаны (< 100 ns)"), "{texts:?}");
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("bar.leaf — отфильтровано 3 · ")),
        "{texts:?}"
    );
}

#[test]
fn stats_row_of_a_sampled_callsite_is_marked() {
    let r = restricted(["stats.root", "stats.slow", "stats.leaf", "stats.sampled"]);
    let cap = &r.cap;
    let cfg = ProfConfig::default();
    let rig = Rig::new([1200.0, 800.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    st.set_view(ProfView::Stats);
    fit(&mut st, cap);
    let _ = frame(&rig, vec![], cap, &cfg, &mut st);
    let (out, _) = frame(&rig, vec![], cap, &cfg, &mut st);
    let texts = out.texts();
    assert!(
        texts.iter().any(|t| t == "stats.sampled · выборка 1/4"),
        "пометка у имени: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t == "stats.slow"),
        "обычный колсайт без пометки: {texts:?}"
    );
}

#[test]
fn zone_tooltip_says_the_callsite_is_sampled() {
    let r = restricted(["tip.root", "tip.slow", "tip.leaf", "tip.sampled"]);
    let cap = &r.cap;
    let cfg = ProfConfig::default();
    let rig = Rig::new([1000.0, 500.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    fit(&mut st, cap);
    let _ = frame(&rig, vec![], cap, &cfg, &mut st);
    let lane = cap.lanes().next().expect("дорожка");
    let z = lane
        .zones(1)
        .iter()
        .find(|z| z.location == r.sampled)
        .copied()
        .expect("зона sampled на глубине 1");
    let x = st
        .x_at_time((z.start_ns + z.end_ns) as f64 / 2.0)
        .expect("зона в окне");
    let y = st.lane_top(lane.thread_id()).unwrap() + cfg.lane_header_h + cfg.row_h * 1.5;
    let out = hold(&rig, pos2(x, y), cap, &cfg, &mut st);
    let texts = out.texts();
    assert!(
        texts.iter().any(|t| t == "выборка 1/4 · вручную"),
        "подсказка зоны говорит о выборке: {texts:?}"
    );
}
