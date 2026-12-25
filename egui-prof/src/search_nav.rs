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
fn find(
    cap: &Capture,
    mask: &[bool],
    lanes: &[u32],
    pivot: Pivot,
    forward: bool,
    current: &dyn Fn() -> bool,
) -> Option<MatchKey> {
    let mut best: Option<MatchKey> = None;
    for &tid in lanes {
        if !current() {
            return None;
        }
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
                    if i.is_multiple_of(256) && !current() {
                        return None;
                    }
                    let k = key_of(z);
                    if best.is_some_and(|b| k >= b) {
                        break;
                    }
                    if after(k)
                        && z.location
                            .index()
                            .and_then(|i| mask.get(i).copied())
                            .unwrap_or(false)
                    {
                        best = Some(k);
                        break;
                    }
                    i += 1;
                }
            } else {
                let mut i = zones.partition_point(|z| z.start_ns <= pivot.key.0);
                while i > 0 {
                    if i.is_multiple_of(256) && !current() {
                        return None;
                    }
                    i -= 1;
                    let Some(z) = cur.get(i) else { break };
                    let k = key_of(z);
                    if best.is_some_and(|b| k <= b) {
                        break;
                    }
                    if before(k)
                        && z.location
                            .index()
                            .and_then(|i| mask.get(i).copied())
                            .unwrap_or(false)
                    {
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
    if st.search_mask_pending()
        || st.search_error().is_some()
        || st.search_lower.is_empty()
        || cap.is_empty()
    {
        return None;
    }
    st.detach();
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
    let ctx = st.search_navigation.ctx.clone()?;
    let id = st.range_jobs.submit(
        &ctx,
        cap,
        Slot::Navigate,
        Task::Navigate {
            mask: st.mask.clone(),
            lanes: Arc::new(st.order.clone()),
            pivot: pivot.key,
            inclusive: pivot.inclusive,
            forward,
        },
    );
    st.search_navigation.error = None;
    st.search_navigation.pending = Some(NavigationContext {
        id,
        mask: st.mask_rev,
        lanes: st.order.clone(),
        window: st.window_target(),
        search_cur: st.search_cur,
        selected: st.selected_zone,
    });
    let _ = ev;
    None
}

/// Состояние единственного запроса навигации. Камера и маска проверяются
/// перед применением; смена колсайтов или дорожек не выбирает чужой объект.
#[derive(Debug, Default)]
pub(crate) struct Navigation {
    ctx: Option<egui::Context>,
    pending: Option<NavigationContext>,
    pub(crate) error: Option<String>,
}

#[derive(Debug)]
struct NavigationContext {
    id: u64,
    mask: u64,
    lanes: Vec<u32>,
    window: prof_core::TimeRange,
    search_cur: Option<MatchKey>,
    selected: Option<ZoneRef>,
}

pub(crate) fn find_wrapped(
    cap: &Capture,
    mask: &[bool],
    lanes: &[u32],
    key: MatchKey,
    inclusive: bool,
    forward: bool,
    current: &dyn Fn() -> bool,
) -> Option<MatchKey> {
    find(cap, mask, lanes, Pivot { key, inclusive }, forward, current).or_else(|| {
        let key = if forward {
            (0, 0, 0)
        } else {
            (u64::MAX, u32::MAX, u16::MAX)
        };
        find(
            cap,
            mask,
            lanes,
            Pivot {
                key,
                inclusive: true,
            },
            forward,
            current,
        )
    })
}

/// Подписка контекста и применение законченного запроса: вызывается
/// один раз в кадре до элементов управления, никакого опроса по таймеру.
pub(crate) fn poll(ctx: &egui::Context, cap: &Capture, st: &mut ProfState, ev: &mut ProfEvents) {
    st.search_navigation.ctx = Some(ctx.clone());
    let Some(request) = &st.search_navigation.pending else {
        return;
    };
    let current = request.mask == st.mask_rev
        && request.lanes == st.order
        && request.window == st.window_target()
        && request.search_cur == st.search_cur
        && request.selected == st.selected_zone;
    if !current {
        st.range_jobs.cancel(Slot::Navigate);
        st.search_navigation.pending = None;
        return;
    }
    let Some(output) = st.range_jobs.take(Slot::Navigate, request.id) else {
        return;
    };
    st.search_navigation.pending = None;
    let found = match output {
        crate::range_jobs::Output::Navigate(Some(key)) => key,
        crate::range_jobs::Output::Navigate(None) => {
            st.search_navigation.error = None;
            return;
        }
        crate::range_jobs::Output::Failed(error) => {
            st.search_navigation.error = Some(error);
            return;
        }
        _ => unreachable!("слот навигации"),
    };
    st.search_navigation.error = None;
    let (start_ns, thread_id, depth) = found;
    let zone = ZoneRef {
        thread_id,
        depth,
        start_ns,
    };
    let Some((_, z)) = cap.find(zone) else { return };
    let (location, end) = (z.location, z.end_or(cap.last_event_ns()));
    st.search_cur = Some(found);
    st.pick_zone(Some(zone), Some(location), ev);
    let len = end.saturating_sub(start_ns) as f64;
    let (_, l) = st.cam.goal();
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
    ev.window_changed = Some(st.window_target());
}

/// Счётчик «k/N»: заказать пересчёт в фоне, если сменились маска поиска
/// или текущее совпадение.
pub(crate) fn sync_counter(ctx: &egui::Context, cap: &Capture, st: &mut ProfState) {
    if st.search_lower.is_empty() {
        if st.range_jobs.busy(Slot::Search) {
            st.range_jobs.cancel(Slot::Search);
        }
        st.search_count_error = None;
        st.search_count_key = None;
        st.search_count = None;
        return;
    }
    let key = (
        cap.generation(),
        st.mask_rev,
        st.order.clone(),
        st.search_cur,
    );
    if st.search_count_key.as_ref() == Some(&key) {
        return;
    }
    if st.range_jobs.busy(Slot::Search)
        && st
            .search_count_key
            .as_ref()
            .is_some_and(|old| old.1 == key.1 && old.2 == key.2 && old.3 == key.3)
    {
        return;
    }
    st.search_count = None;
    st.search_count_error = None;
    st.search_count_key = Some(key);
    let mask = st.mask.clone();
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

#[cfg(test)]
mod tests {
    use super::*;
    use prof_core::{Location, LocationSlot, Profiler};
    fn wait_count(ctx: &egui::Context, cap: &Capture, st: &mut ProfState) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            st.poll_jobs();
            st.prepare_search_mask(ctx, cap);
            sync_counter(ctx, cap, st);
            if st.search_mask_ready() && !st.range_jobs.busy(Slot::Search) {
                break;
            }
            assert!(std::time::Instant::now() < until, "{:?}", st.search_error());
            std::thread::yield_now();
        }
    }
    #[test]
    fn counter_refreshes_same_callsite_events_and_lane_visibility() {
        let p = Profiler::manual();
        p.set_enabled(true);
        let slot = LocationSlot::new();
        let mut cap = Capture::new();
        let emit = || {
            let _zone = p.zone(&slot, Location::new("needle", "test.rs", 1, "test"));
            p.advance(10);
        };
        emit();
        cap.ingest(&p.sync());
        let ctx = egui::Context::default();
        let cfg = crate::ProfConfig {
            live: false,
            ..Default::default()
        };
        let theme = crate::ProfTheme::dark();
        let mut st = ProfState::new();
        st.set_search("needle");
        st.sync(&cap, &cfg, &theme, 0.0, None);
        sync_counter(&ctx, &cap, &mut st);
        wait_count(&ctx, &cap, &mut st);
        assert_eq!(st.search_counter(), Some((None, 1)));
        let location = cap
            .lanes()
            .next()
            .unwrap()
            .zones(0)
            .first()
            .unwrap()
            .location;
        emit();
        cap.ingest(&p.sync());
        assert!(
            cap.lanes()
                .next()
                .unwrap()
                .zones(0)
                .iter()
                .all(|z| z.location == location)
        );
        st.sync(&cap, &cfg, &theme, 1.0, None);
        sync_counter(&ctx, &cap, &mut st);
        wait_count(&ctx, &cap, &mut st);
        assert_eq!(
            st.search_counter(),
            Some((None, 2)),
            "новые экземпляры того же колсайта"
        );
        let tid = cap.lanes().next().unwrap().thread_id();
        st.set_lane_hidden(tid, true);
        st.sync(&cap, &cfg, &theme, 2.0, None);
        sync_counter(&ctx, &cap, &mut st);
        wait_count(&ctx, &cap, &mut st);
        assert_eq!(
            st.search_counter(),
            Some((None, 0)),
            "видимые дорожки участвуют в ключе"
        );
        st.set_lane_hidden(tid, false);
        st.sync(&cap, &cfg, &theme, 3.0, None);
        sync_counter(&ctx, &cap, &mut st);
        wait_count(&ctx, &cap, &mut st);
        assert_eq!(st.search_counter(), Some((None, 2)));
    }
    #[test]
    fn navigation_wrap_matches_forward_reverse_and_empty_oracle() {
        let p = Profiler::manual();
        p.set_enabled(true);
        let slot = LocationSlot::new();
        for _ in 0..3 {
            let _zone = p.zone(&slot, Location::new("needle", "test.rs", 1, "test"));
            p.advance(10);
        }
        let mut cap = Capture::new();
        cap.ingest(&p.sync());
        let lane = cap.lanes().next().unwrap();
        let lanes = [lane.thread_id()];
        let keys: Vec<_> = lane
            .zones(0)
            .iter()
            .map(|z| (z.start_ns, lane.thread_id(), 0))
            .collect();
        let mask = vec![true; cap.locations().len()];
        let checks = std::cell::Cell::new(0);
        assert_eq!(
            find_wrapped(&cap, &mask, &lanes, keys[0], false, true, &|| {
                checks.set(checks.get() + 1);
                false
            }),
            None
        );
        assert!(checks.get() > 0, "запрос проверяет замену до обхода");
        assert_eq!(
            find_wrapped(&cap, &mask, &lanes, keys[0], false, true, &|| true),
            Some(keys[1])
        );
        assert_eq!(
            find_wrapped(&cap, &mask, &lanes, keys[2], false, true, &|| true),
            Some(keys[0])
        );
        assert_eq!(
            find_wrapped(&cap, &mask, &lanes, keys[0], false, false, &|| true),
            Some(keys[2])
        );
        assert_eq!(
            find_wrapped(&cap, &[], &lanes, keys[0], true, true, &|| true),
            None
        );
    }
}
