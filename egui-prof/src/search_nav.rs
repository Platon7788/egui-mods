//! Обход совпадений поиска по времени (▲▼ панели, Enter / Shift+Enter в
//! поле поиска, F3 / Shift+F3): следующая или предыдущая зона, чей
//! колсайт проходит маску поиска, — по началу, затем потоку и глубине;
//! по кругу.
//!
//! Поиск идёт по видимым дорожкам: на каждой глубине — двоичный поиск
//! начала и проход до первого совпадения, но не дальше лучшего уже
//! найденного кандидата, так что работа — порядка зон между текущим
//! совпадением и следующим, а не всей истории. Счётчик «k/N»
//! ([`crate::ProfState::search_counter`]) считается в фоне
//! ([`crate::range_jobs`]).

use std::sync::Arc;

use prof_core::{Capture, ZoneRef};

use crate::events::ProfEvents;
use crate::range_jobs::{MatchKey, Slot, Task};
use crate::state::ProfState;

/// Ключ совпадения, `inclusive` — считать ли сам `pivot`.
#[derive(Copy, Clone, Debug)]
struct Pivot {
    key: MatchKey,
    inclusive: bool,
}

/// Найти совпадение после (`forward`) или до `pivot`.
fn find(cap: &Capture, st: &ProfState, pivot: Pivot, forward: bool) -> Option<MatchKey> {
    let mut best: Option<MatchKey> = None;
    for &tid in &st.order {
        let Some(lane) = cap.lane(tid) else { continue };
        for depth in 0..lane.depth_count() {
            let d16 = u16::try_from(depth).unwrap_or(u16::MAX);
            let zones = lane.zones(depth);
            let mut cur = zones.cursor();
            let key_of = |z: &prof_core::Zone| (z.start_ns, tid, d16);
            let after = |k: MatchKey| {
                if pivot.inclusive {
                    k >= pivot.key
                } else {
                    k > pivot.key
                }
            };
            let before = |k: MatchKey| {
                if pivot.inclusive {
                    k <= pivot.key
                } else {
                    k < pivot.key
                }
            };
            if forward {
                let mut i = zones.partition_point(|z| z.start_ns < pivot.key.0);
                while let Some(z) = cur.get(i) {
                    let k = key_of(z);
                    if best.is_some_and(|b| k >= b) {
                        break;
                    }
                    if after(k) && st.matches(z.location) {
                        best = Some(k);
                        break;
                    }
                    i += 1;
                }
            } else {
                let mut i = zones.partition_point(|z| z.start_ns <= pivot.key.0);
                while i > 0 {
                    i -= 1;
                    let Some(z) = cur.get(i) else { break };
                    let k = key_of(z);
                    if best.is_some_and(|b| k <= b) {
                        break;
                    }
                    if before(k) && st.matches(z.location) {
                        best = Some(k);
                        break;
                    }
                }
            }
        }
    }
    best
}

/// К следующему (`forward`) или предыдущему совпадению: зона выделяется,
/// окно анимированно показывает её (той же длины, если зона помещается),
/// дорожка прокручивается к ней, вид отцепляется от хвоста. По кругу.
pub(crate) fn step(
    cap: &Capture,
    st: &mut ProfState,
    ev: &mut ProfEvents,
    forward: bool,
) -> Option<ZoneRef> {
    if st.search_lower.is_empty() || cap.is_empty() {
        return None;
    }
    let (s, l) = st.cam.goal();
    let current = st.search_cur;
    let pivot = match current {
        Some(key) => Pivot {
            key,
            inclusive: false,
        },
        // Первый шаг — от окна: первое совпадение в нём (или после).
        None if forward => Pivot {
            key: (s.max(0.0) as u64, 0, 0),
            inclusive: true,
        },
        None => Pivot {
            key: ((s + l).max(0.0) as u64, u32::MAX, u16::MAX),
            inclusive: true,
        },
    };
    let found = find(cap, st, pivot, forward).or_else(|| {
        // По кругу: с другого края истории.
        let wrap = if forward {
            (0, 0, 0)
        } else {
            (u64::MAX, u32::MAX, u16::MAX)
        };
        find(
            cap,
            st,
            Pivot {
                key: wrap,
                inclusive: true,
            },
            forward,
        )
    })?;
    let (start_ns, thread_id, depth) = found;
    let zone = ZoneRef {
        thread_id,
        depth,
        start_ns,
    };
    let (_, z) = cap.find(zone)?;
    let (location, end) = (z.location, z.end_or(cap.end_ns()));
    st.search_cur = Some(found);
    st.pick_zone(Some(zone), Some(location), ev);
    let len = end.saturating_sub(start_ns) as f64;
    if len * 1.25 <= l {
        // Зона помещается — окно той же длины, зона посередине.
        st.center_on(start_ns as f64 + len / 2.0);
    } else {
        st.fit_raw(start_ns, end, 0.1);
    }
    if st.lane(thread_id).is_some_and(|p| p.collapsed) {
        st.set_lane_collapsed(thread_id, false);
    }
    st.scroll_to = Some((thread_id, depth));
    Some(zone)
}

/// Счётчик «k/N»: заказать пересчёт в фоне, если сменились маска поиска
/// или текущее совпадение.
pub(crate) fn sync_counter(ctx: &egui::Context, cap: &Capture, st: &mut ProfState) {
    if st.search_lower.is_empty() {
        st.search_count_key = None;
        st.search_count = None;
        return;
    }
    let key = (st.mask_rev, st.search_cur);
    if st.search_count_key == Some(key) {
        return;
    }
    st.search_count_key = Some(key);
    let mask = Arc::new(st.mask.clone());
    let lanes = Arc::new(st.order.clone());
    st.search_count_id = st.range_jobs.submit(
        ctx,
        cap,
        Slot::Search,
        Task::Search {
            mask,
            lanes,
            before: st.search_cur,
        },
    );
}
