//! Переходы из видов анализа на таймлайн: окно, зона, колсайт, поток.

use prof_core::insights::Evidence;
use prof_core::{Capture, LocationId, ZoneRef};

use crate::config::ProfConfig;
use crate::events::ProfEvents;
use crate::state::ProfState;

/// Показать окно `[t0, t1]` с полями 5 % (переход запоминается в истории
/// окон).
pub(crate) fn goto_range(
    st: &mut ProfState,
    cfg: &ProfConfig,
    ev: &mut ProfEvents,
    t0: u64,
    t1: u64,
) {
    st.fit(t0, t1.max(t0 + 1), 0.05, cfg);
    ev.window_changed = Some(st.window_target());
}

/// Выделить зону (и её колсайт) и показать её.
pub(crate) fn goto_zone(
    cap: &Capture,
    st: &mut ProfState,
    cfg: &ProfConfig,
    ev: &mut ProfEvents,
    zone: ZoneRef,
) {
    let (location, end) = cap.find(zone).map_or((None, zone.start_ns), |(_, z)| {
        (Some(z.location), z.end_or(cap.last_event_ns()))
    });
    if let Some(prefs) = st.lane(zone.thread_id)
        && prefs.hidden
    {
        st.set_lane_hidden(zone.thread_id, false);
    }
    st.pick_zone(Some(zone), location, ev);
    goto_range(st, cfg, ev, zone.start_ns, end);
}

/// Выделить колсайт (контуры на таймлайне, строка статистики).
pub(crate) fn select_location(st: &mut ProfState, ev: &mut ProfEvents, location: LocationId) {
    st.pick_location(Some(location), ev);
}

/// Открыть вид «Стек / Исходник» со стеком объекта и (если задано)
/// горячими стеками.
pub(crate) fn open_stack(
    st: &mut ProfState,
    ev: &mut ProfEvents,
    subject: Option<crate::StackSubject>,
    hot: Option<crate::HotStacksQuery>,
) {
    let before = st.view();
    if let Some(s) = subject {
        st.show_stack(s);
    }
    if let Some(q) = hot {
        st.show_hot_stacks(q);
    }
    if st.view() != before {
        ev.view_changed = Some(crate::ProfView::Source);
    }
}

/// Перейти по ссылке вывода insights.
pub(crate) fn goto_evidence(
    cap: &Capture,
    st: &mut ProfState,
    cfg: &ProfConfig,
    ev: &mut ProfEvents,
    evidence: &Evidence,
) {
    match evidence {
        Evidence::Range { start_ns, end_ns }
        | Evidence::Frame {
            start_ns, end_ns, ..
        } => goto_range(st, cfg, ev, *start_ns, *end_ns),
        Evidence::Callsite { id, .. } => select_location(st, ev, LocationId::from_raw(*id)),
        Evidence::Zone {
            thread_id,
            depth,
            start_ns,
        } => goto_zone(
            cap,
            st,
            cfg,
            ev,
            ZoneRef {
                thread_id: *thread_id,
                depth: *depth,
                start_ns: *start_ns,
            },
        ),
        Evidence::Thread { id, .. } => {
            st.set_lane_hidden(*id, false);
            st.set_lane_collapsed(*id, false);
            st.set_lane_pinned(*id, true);
        }
        // Стек выделения — группа утечек с этим стеком в виде «Память».
        Evidence::Callstack { id, .. } => {
            st.show_memory_stack(*id);
            ev.view_changed = Some(crate::ProfView::Memory);
        }
    }
}
