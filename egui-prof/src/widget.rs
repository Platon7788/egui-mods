//! Точка входа: [`prof_view`] раскладывает панель и зовёт виды.

use std::time::Duration;

use egui::{Id, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use prof_core::Capture;

use crate::config::ProfConfig;
use crate::events::{ProfEvents, ProfView};
use crate::state::ProfState;
use crate::theme::ProfTheme;
use crate::{calltree, flame, framebar, messages, minimap, stats, timeline, toolbar};

/// Размер панели, если родитель не ограничил её (например, внутри
/// `ScrollArea` доступная высота бесконечна).
const FALLBACK: egui::Vec2 = vec2(800.0, 480.0);
/// Толщина разделителя таймлайна и нижнего вида, px.
const SPLITTER_H: f32 = 5.0;

/// Нарисовать панель профайлера во всё доступное место `ui`.
///
/// `capture` — живая история (`Collector::capture`) или загруженный файл.
/// Панель ничего не меняет в захвате и в коллекторе: пауза, очистка,
/// сохранение приходят запросами в [`ProfEvents`]. Один `Collector` на
/// приложение сливает профайлер раз в кадр — сколько угодно панелей
/// читают один `&Capture` (у каждой свой [`ProfState`] и свой `id`).
///
/// `id` — явный и глобальный (`UiBuilder::id`): две панели с разными
/// `id` не делят состояние egui, где бы они ни стояли.
pub fn prof_view(
    ui: &mut Ui,
    id: Id,
    capture: &Capture,
    config: &ProfConfig,
    theme: &ProfTheme,
    state: &mut ProfState,
) -> ProfEvents {
    render(ui, id, capture, config, theme, state, false)
}

/// Выбранный инструмент занимает всю рабочую область без постоянного таймлайна.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render(
    ui: &mut Ui,
    id: Id,
    capture: &Capture,
    config: &ProfConfig,
    theme: &ProfTheme,
    state: &mut ProfState,
    focused: bool,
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
        if focused {
            state.frame_bar_rect = Rect::NOTHING;
            state.frames.hidden();
            state.minimap_rect = Rect::NOTHING;
            if state.view == ProfView::Timeline {
                state.detail_rect = Rect::NOTHING;
                let rest = context_strips(ui, id, rect, capture, &cfg, theme, state, &mut ev);
                timeline::show(ui, id, rest, capture, &cfg, theme, state, &mut ev);
            } else {
                state.gesture = None;
                state.body_rect = Rect::NOTHING;
                state.timeline_area = Rect::NOTHING;
                state.detail_rect = rect;
                detail(ui, id, rect, capture, &cfg, theme, state, &mut ev);
            }
        } else {
            body(ui, id, rect, capture, &cfg, theme, state, &mut ev);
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

    // Перерисовка опросом: только пока идёт запись и новые данные видны —
    // окно едет за хвостом или стоит на самом хвосте (растут открытые
    // зоны). Стоящее окно в прошлом (удержано, отцеплено) опроса не
    // требует: кадры — только по вводу. Новые данные — с частотой
    // `repaint_fps`; простой — редкий опрос; пауза — никакой.
    let tail_visible =
        live_view == crate::LiveView::Following || state.window().end_ns >= capture.end_ns();
    if cfg.live && cfg.poll_repaint && !state.paused && tail_visible {
        let idle = time - state.last_change_time > f64::from(cfg.idle_after_ms) / 1000.0;
        let secs = if idle {
            f64::from(cfg.idle_repaint_ms) / 1000.0
        } else {
            cfg.repaint_interval_secs()
        };
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(secs));
    }
    ev
}

#[allow(clippy::too_many_arguments)]
fn body(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
    ev: &mut ProfEvents,
) {
    // Полоса инструментов; фон — заглушкой до содержимого, размер
    // известен после раскладки.
    let bg_idx = ui.painter().add(egui::Shape::Noop);
    let bar = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom()));
    let used = ui
        .scope_builder(
            UiBuilder::new().max_rect(bar.shrink2(vec2(6.0, 3.0))),
            |ui| toolbar::show(ui, id, cap, cfg, theme, st, ev),
        )
        .response
        .rect;
    let mut y = (used.bottom() + 3.0).min(rect.bottom());
    ui.painter().set(
        bg_idx,
        egui::Shape::rect_filled(
            Rect::from_min_max(rect.min, pos2(rect.right(), y)),
            0.0,
            theme.strip_bg,
        ),
    );

    let strips = context_strips(
        ui,
        id,
        Rect::from_min_max(pos2(rect.left(), y), rect.max),
        cap,
        cfg,
        theme,
        st,
        ev,
    );
    y = strips.top();

    // Переключатель видов.
    for (tab_id, view) in st.tab_ids.into_iter().zip(ProfView::ALL) {
        let want = match view {
            ProfView::Timeline => &theme.strings.view_timeline,
            ProfView::Flame => &theme.strings.view_flame,
            ProfView::Stats => &theme.strings.view_stats,
            ProfView::CallTree => &theme.strings.view_tree,
            ProfView::Messages => &theme.strings.view_messages,
            ProfView::Insights => &theme.strings.view_insights,
            ProfView::FindZone => &theme.strings.view_find,
            ProfView::Compare => &theme.strings.view_compare,
            ProfView::Locks => &theme.strings.view_locks,
            ProfView::Memory => &theme.strings.view_memory,
            ProfView::Source => &theme.strings.view_source,
        };
        if let Some(t) = st.tabs.get_mut(tab_id)
            && t.title != want.as_ref()
        {
            t.title.clear();
            t.title.push_str(want);
        }
    }
    st.tabs.theme.clone_from(&theme.tabs);
    let strip = Rect::from_min_max(pos2(rect.left(), y), rect.max);
    let tabs = ui
        .scope_builder(UiBuilder::new().max_rect(strip), |ui| st.tabs.show(ui))
        .inner;
    if let Some(v) = tabs
        .activated()
        .and_then(|t| st.tabs.get(t))
        .map(|t| t.view)
        && v != st.view
    {
        st.view = v;
        ev.view_changed = Some(v);
    }
    y = tabs.strip_rect().bottom().max(y).min(rect.bottom());

    // Таймлайн и нижний вид.
    let rest = Rect::from_min_max(pos2(rect.left(), y), rect.max);
    if st.view == ProfView::Timeline || rest.height() < SPLITTER_H + 24.0 {
        st.detail_rect = Rect::NOTHING;
        timeline::show(ui, id, rest, cap, cfg, theme, st, ev);
        return;
    }
    let frac = st
        .split
        .filter(|f| f.is_finite())
        .unwrap_or(cfg.timeline_fraction)
        .clamp(0.1, 0.95);
    let split_y = rest.top() + (rest.height() - SPLITTER_H) * frac;
    let top = Rect::from_min_max(rest.min, pos2(rest.right(), split_y));
    let splitter = Rect::from_min_max(
        pos2(rest.left(), split_y),
        pos2(rest.right(), split_y + SPLITTER_H),
    );
    let bottom = Rect::from_min_max(pos2(rest.left(), splitter.bottom()), rest.max);
    timeline::show(ui, id, top, cap, cfg, theme, st, ev);

    let sresp = ui.interact(splitter, id.with("splitter"), Sense::drag());
    let color = if sresp.hovered() || sresp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        theme.accent
    } else {
        theme.splitter
    };
    ui.painter().rect_filled(splitter, 0.0, theme.strip_bg);
    ui.painter().hline(
        splitter.x_range(),
        splitter.center().y,
        Stroke::new(1.0, color),
    );
    if sresp.dragged() && rest.height() > SPLITTER_H {
        let f = frac + sresp.drag_delta().y / (rest.height() - SPLITTER_H);
        st.split = Some(f.clamp(0.1, 0.95));
    }

    st.detail_rect = bottom;
    if bottom.height() < 8.0 || bottom.width() < 8.0 {
        return;
    }
    detail(ui, id, bottom, cap, cfg, theme, st, ev);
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

/// Полоса кадров и миникарта доступны в focused-таймлайне и legacy.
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
