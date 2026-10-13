//! Раскладка выбранного инструмента: таймлайн с полосами или другой вид.

use egui::{Id, Rect, Ui, UiBuilder, pos2, vec2};
use prof_core::Capture;

use crate::config::ProfConfig;
use crate::events::{ProfEvents, ProfView};
use crate::state::ProfState;
use crate::theme::ProfTheme;
use crate::{calltree, flame, framebar, messages, minimap, stats, timeline};

/// Размер панели, если родитель не ограничил её (например, внутри
/// `ScrollArea` доступная высота бесконечна).
const FALLBACK: egui::Vec2 = vec2(800.0, 480.0);

/// Выбранный инструмент занимает всю рабочую область без постоянного таймлайна.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render(
    ui: &mut Ui,
    id: Id,
    capture: &Capture,
    config: &ProfConfig,
    theme: &ProfTheme,
    state: &mut ProfState,
) -> ProfEvents {
    // Выделения панели — не память программы: без этого кадр панели
    // писал бы в учёт памяти свои строки, сетки и снимки (`prof-alloc`),
    // а при живой записи ещё и порождал бы новые события на каждый кадр.
    let _quiet = prof_core::mem::quiet();
    let sanitized = theme.sanitized();
    let theme = sanitized.as_ref();
    let mut ev = ProfEvents::default();
    // Плотность, выбранная в меню панели, — вместо плотности конфига (до
    // санитизации: пресеты считаются от полей конфига).
    let cfg = match state.density {
        Some(density) => ProfConfig { density, ..*config }.sanitized(),
        None => config.sanitized(),
    };
    let avail = ui.available_rect_before_wrap();
    let w = if avail.width().is_finite() {
        avail.width()
    } else {
        FALLBACK.x
    };
    let h = if avail.height().is_finite() {
        avail.height()
    } else {
        FALLBACK.y
    };
    let rect = Rect::from_min_size(avail.min, vec2(w.max(0.0), h.max(0.0)));
    let (time, pointer, predicted) = ui.input(|i| (i.time, i.pointer.hover_pos(), i.predicted_dt));
    state.wake_slack = f64::from(predicted).clamp(1e-3, 0.1);
    // Хвост кадра (тесселяция после прохода) — в учёт по правилам панели.
    crate::frame_tail::mark(ui.ctx(), cfg.own_viewport);
    state.sync(capture, &cfg, theme, time, pointer);
    state.poll_jobs();
    state.flush_retire(ui.ctx());
    state.prepare_search_mask(ui.ctx(), capture);
    crate::search_nav::poll(ui.ctx(), capture, state, &mut ev);
    // Символы будят вьюпорт панели событием «готовы» (без таймера).
    if let Some(s) = &state.symbols {
        s.watch(ui.ctx());
    }
    if !(rect.is_finite() && rect.width() >= 1.0 && rect.height() >= 1.0) {
        return ev;
    }
    ui.scope_builder(UiBuilder::new().id(id).max_rect(rect), |ui| {
        ui.expand_to_include_rect(rect);
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        ui.painter().rect_filled(rect, 0.0, theme.bg);
        crate::help::keys(ui, rect, state);
        if state.view == ProfView::Timeline {
            // Полоса кадров и миникарта сами скрываются, когда их нет;
            // камера полосы живёт между кадрами.
            state.detail_rect = Rect::NOTHING;
            let rest = context_strips(ui, id, rect, capture, &cfg, theme, state, &mut ev);
            timeline::show(ui, id, rest, capture, &cfg, theme, state, &mut ev);
        } else {
            state.frame_bar_rect = Rect::NOTHING;
            state.frames.hidden();
            state.minimap_rect = Rect::NOTHING;
            state.gesture = None;
            state.body_rect = Rect::NOTHING;
            state.timeline_area = Rect::NOTHING;
            state.detail_rect = rect;
            detail(ui, id, rect, capture, &cfg, theme, state, &mut ev);
        }
        crate::help::show(ui, id, rect, theme, state);
    });

    // Выделение и флажки — событиями (любая правка: жест, меню, клавиши,
    // API).
    if state.selection != state.prev_selection {
        state.prev_selection = state.selection;
        ev.selection_changed = Some(state.selection);
    }
    if state.flags_rev != state.prev_flags_rev {
        state.prev_flags_rev = state.flags_rev;
        ev.flags_changed = true;
    }

    // Анимация камер — единственный источник кадров без событий: только
    // пока они движутся; по окончании — ни одного.
    ev.window_animating = state.is_animating();
    if ev.window_animating {
        ui.ctx().request_repaint();
    }

    let live_view = state.live_view();
    if live_view != state.prev_live_view {
        state.prev_live_view = live_view;
        if cfg.live {
            ev.live_view_changed = Some(live_view);
        }
    }
    ev
}

#[allow(clippy::too_many_arguments)]
fn detail(
    ui: &mut Ui,
    id: Id,
    bottom: Rect,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
    ev: &mut ProfEvents,
) {
    match st.view {
        ProfView::Timeline => {}
        ProfView::Flame => flame::show(ui, id, bottom, cap, cfg, theme, st, ev),
        ProfView::Stats => stats::show(ui, id, bottom, cap, cfg, theme, st, ev),
        ProfView::CallTree => calltree::show(ui, id, bottom, cap, cfg, theme, st, ev),
        ProfView::Messages => messages::show(ui, id, bottom, cap, cfg, theme, st, ev),
        ProfView::Insights => {
            crate::insights_view::show(ui, id, bottom, cap, cfg, theme, st, ev);
        }
        ProfView::FindZone => crate::find_view::show(ui, id, bottom, cap, cfg, theme, st, ev),
        ProfView::Compare => crate::compare_view::show(ui, id, bottom, cap, cfg, theme, st, ev),
        ProfView::Locks => crate::locks_view::show(ui, id, bottom, cap, cfg, theme, st, ev),
        ProfView::Memory => crate::memory_view::show(ui, id, bottom, cap, cfg, theme, st, ev),
        ProfView::Source => crate::source_view::show(ui, id, bottom, cap, cfg, theme, st, ev),
    }
}

/// Полоса кадров и миникарта над таймлайном.
#[allow(clippy::too_many_arguments)]
fn context_strips(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
    ev: &mut ProfEvents,
) -> Rect {
    let mut y = rect.top();
    // Полоса кадров и миникарта.
    let has_frames = st.frames_of(cap).is_some_and(|f| !f.is_empty());
    if cfg.frame_bar_h > 0.0 && has_frames {
        let r = Rect::from_min_max(
            pos2(rect.left(), y),
            pos2(rect.right(), (y + cfg.frame_bar_h).min(rect.bottom())),
        );
        framebar::show(ui, id, r, cap, cfg, theme, st, ev);
        y = (r.bottom() + 1.0).min(rect.bottom());
    } else {
        st.frame_bar_rect = Rect::NOTHING;
        st.frames.hidden();
    }
    if cfg.minimap_h > 0.0 && !cap.is_empty() {
        let r = Rect::from_min_max(
            pos2(rect.left(), y),
            pos2(rect.right(), (y + cfg.minimap_h).min(rect.bottom())),
        );
        minimap::show(ui, id, r, cap, cfg, theme, st, ev);
        y = (r.bottom() + 1.0).min(rect.bottom());
    } else {
        st.minimap_rect = Rect::NOTHING;
    }

    Rect::from_min_max(pos2(rect.left(), y), rect.max)
}
