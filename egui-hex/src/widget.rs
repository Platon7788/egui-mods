//! Реализация [`hex_view`] — алгоритм кадра (спека §3).
//!
//! Порядок сверху вниз: (0) площадь, (1) шрифт/геометрия, (2) смена
//! источника, (3) отложенный переход, (4) колесо, (5) диапазон, (9) ввод,
//! (5') диапазон после ввода, (6) окно, (7) детект, (8) стили,
//! (10) отрисовка, (12) overlays, (13) задачи с бюджетом, (14) события.

use std::time::Duration;

use egui::{CornerRadius, Id, Sense, Ui, Vec2};
use egui_mods_core::sanitize::non_negative_or;
use egui_mods_core::text::zoomed_font_size;
use egui_mods_core::visible_rows;

use crate::config::{HexConfig, OverviewMode};
use crate::events::HexEvents;
use crate::input::{self, FrameCtx};
use crate::keymap::KeyMap;
use crate::layout::{FONT_MAX, FONT_MIN, Geometry, Hit, compute_geometry};
use crate::regions::HexRegions;
use crate::render::{self, RenderCtx};
use crate::scroll::ScrollPos;
use crate::search::Pattern;
use crate::source::HexSource;
use crate::state::{
    HexState, Pending, SCROLL_ANIM_DUR, SEL_OCC_MAX, ScrollAlign, ScrollAnim, current_anim_value,
};
use crate::style::{StyleCtx, compute_styles};
use crate::theme::HexTheme;
use crate::view::HexView;

/// Запас байт вокруг окна для детекта строк/указателей через границу.
pub(crate) const WINDOW_MARGIN: usize = 64;

/// Смещение начала строки `row` (насыщающе: строка `total_rows` у
/// источника 2⁶⁴ байт — ровно за `u64::MAX`).
#[inline]
pub(crate) fn row_start(row: u64, bpr: usize) -> u64 {
    row.saturating_mul(bpr as u64)
}

/// Отрисовать hex-просмотр и обработать ввод. Возвращает события за кадр.
///
/// Не паникует: пустой источник, нулевая площадь, смещения за границей,
/// источник длиной `u64::MAX`, NaN/∞ в конфиге — всё обрабатывается.
#[allow(clippy::too_many_arguments)]
pub fn hex_view(
    ui: &mut Ui,
    id: Id,
    source: &dyn HexSource,
    regions: &HexRegions,
    cfg: &HexConfig,
    theme: &HexTheme,
    keymap: &KeyMap,
    state: &mut HexState,
    view: &dyn HexView,
) -> HexEvents {
    let mut events = HexEvents::default();

    // ── (0) Площадь. ────────────────────────────────────────────────────
    let outer_size = ui.available_size_before_wrap().max(Vec2::new(80.0, 24.0));
    let (_, outer) = ui.allocate_space(outer_size);
    if outer.width() < 2.0 || outer.height() < 2.0 {
        return events;
    }
    // Interact под НАШИМ id — dead-man switch фокуса egui.
    let resp = ui.interact(outer, id, Sense::click_and_drag());
    let painter = ui.painter_at(outer);
    painter.rect_filled(outer, CornerRadius::ZERO, theme.bg);

    let len = source.len();
    let base = source.base();
    let now = ui.input(|i| i.time);
    let input_allowed = ui.is_enabled()
        && ui.input(|i| i.focused)
        && ui.memory(|m| m.allows_interaction(ui.layer_id()));

    // ── (1) Шрифт и геометрия. ──────────────────────────────────────────
    let cfg_font = cfg.font_size_px();
    if input_allowed && cfg.font_zoom && ui.rect_contains_pointer(outer) {
        let z = ui.input(|i| i.zoom_delta());
        let cur = state.font_size.unwrap_or(cfg_font);
        if let Some(next) = zoomed_font_size(cur, z, FONT_MIN, FONT_MAX) {
            state.font_size = Some(next);
        }
    }
    let font_size = state
        .font_size
        .filter(|f| f.is_finite())
        .map_or(cfg_font, |f| f.clamp(FONT_MIN, FONT_MAX));
    let g = compute_geometry(&painter, outer, cfg, theme, font_size, len, base);
    state.rows_fitting = g.rows_fitting;

    // ── (2) Смена источника. ────────────────────────────────────────────
    state.undo.set_cap(cfg.undo_depth);
    state.undo.set_byte_cap(cfg.undo_bytes);
    let seen = (len, source.version(), base);
    // Сверяем draft до смены seen_source и до зажима курсора: событие
    // сохраняет исходную цель и версию, а не уже обновлённые metadata.
    input::reconcile_edit(source, cfg, state, &mut events);
    if state.seen_source != Some(seen) {
        if let Some((old_len, _, old_base)) = state.seen_source {
            // Живая память поменялась на месте — по желанию потребителя
            // сверяем оригиналы патчей с новым содержимым.
            if cfg.refresh_originals
                && old_len == len
                && old_base == base
                && state.patches.refresh_originals(source)
            {
                events.patches_changed = true;
            }
            state.invalidate_caches();
        }
        state.seen_source = Some(seen);
    }
    if len == 0 {
        state.cursor = 0;
        state.anchor = 0;
        state.sel = None;
        state.editing = None;
    } else {
        if state.cursor >= len {
            state.cursor = len - 1;
            events.cursor_moved = Some(base.wrapping_add(state.cursor));
        }
        state.anchor = state.anchor.min(len - 1);
        if let Some((lo, hi)) = state.sel {
            let hi = hi.min(len);
            if hi <= lo {
                state.sel = None;
                events.selection_changed = true;
            } else if hi != state.sel.map_or(0, |s| s.1) {
                state.sel = Some((lo, hi));
                events.selection_changed = true;
            }
        }
    }
    // Смена bpr — сохранить верхний адрес окна.
    if state.last_bpr != 0 && state.last_bpr != g.bpr {
        state.scroll = ScrollPos::at_row(state.top_offset / g.bpr as u64);
        state.scroll_anim = None;
    }
    state.last_bpr = g.bpr;

    let total_rows = g.total_rows;
    let max_scroll = ScrollPos::max_for(total_rows, g.rows_fitting);

    // ── (3) Отложенный переход. ─────────────────────────────────────────
    if let Some(p) = state.pending.take() {
        apply_pending(p, &g, cfg, state, &mut events, len, base, max_scroll, now);
    }

    // ── (4) Колесо. ─────────────────────────────────────────────────────
    let outer_hovered = ui.rect_contains_pointer(outer);
    if input_allowed && outer_hovered && !state.overlay_open() && !ui.input(|i| i.modifiers.command)
    {
        let d = ui.input(|i| i.smooth_scroll_delta);
        if d.y.abs() > 0.0 {
            state.scroll_anim = None;
            // Сдвиг — малая величина в `f64`, позиция — точная строка.
            state.scroll = state.scroll.add_rows(-f64::from(d.y / g.row_h));
        }
    }

    // ── (5) Диапазон. ───────────────────────────────────────────────────
    if let Some(a) = state.scroll_anim {
        state.scroll = current_anim_value(&a, now);
        if now - a.t0 >= f64::from(a.dur) {
            state.scroll_anim = None;
        } else {
            ui.ctx().request_repaint();
        }
    }
    state.scroll = state.scroll.min(max_scroll);
    let (first, frac, last) = row_range(&g, state.scroll, total_rows, cfg.snap_scroll);

    // ── (9) Фокус и ввод. ───────────────────────────────────────────────
    if input_allowed && (resp.clicked() || resp.secondary_clicked() || resp.drag_started()) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let body_hovered = ui.rect_contains_pointer(g.body);
    if input_allowed && cfg.auto_focus && body_hovered && !state.overlay_open() {
        let focused_none = ui.memory(|m| m.focused().is_none());
        let moving = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
        if focused_none || (moving && !ui.ctx().text_edit_focused()) {
            ui.memory_mut(|m| m.request_focus(id));
        }
    }
    let has_focus = ui.memory(|m| m.has_focus(id));
    state.has_focus = has_focus;
    if has_focus {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            );
        });
    }
    let mut fctx = FrameCtx {
        g: &g,
        cfg,
        theme,
        keymap,
        source,
        regions,
        view,
        len,
        base,
        now,
        first,
        frac,
        last,
        max_scroll,
        rows_fitting: g.rows_fitting,
    };
    if input_allowed {
        input::handle_pointer(ui, &resp, &fctx, state, &mut events);
    } else {
        state.drag = None;
        state.hover = None;
    }
    if input_allowed && has_focus && !state.overlay_open() && !ui.ctx().text_edit_focused() {
        input::handle_keyboard(ui, &fctx, state, &mut events);
    }

    // ── (5') Диапазон после ввода. ──────────────────────────────────────
    if let Some(p) = state.pending.take() {
        apply_pending(p, &g, cfg, state, &mut events, len, base, max_scroll, now);
    }
    if let Some(a) = state.scroll_anim {
        state.scroll = current_anim_value(&a, now);
    }
    state.scroll = state.scroll.min(max_scroll);
    let (first, frac, last) = row_range(&g, state.scroll, total_rows, cfg.snap_scroll);
    fctx.first = first;
    fctx.frac = frac;
    fctx.last = last;
    state.drawn = (first, frac);
    let rows_off = row_start(first, g.bpr).min(len);
    let rows_end = row_start(last, g.bpr).min(len);
    state.top_offset = rows_off;
    let count = usize::try_from(rows_end - rows_off).unwrap_or(usize::MAX);
    state.viewport = (count > 0).then_some(rows_off..rows_end);

    // ── (6) Окно данных. ────────────────────────────────────────────────
    let margin = if cfg.detect.any() { WINDOW_MARGIN } else { 0 };
    let win_start = rows_off.saturating_sub(margin as u64);
    let win_len = usize::try_from(
        rows_end
            .saturating_add(margin as u64)
            .min(len)
            .saturating_sub(win_start),
    )
    .unwrap_or(usize::MAX);
    state
        .window
        .ensure(source, &state.patches, win_start, win_len);
    state.palette.ensure(theme, cfg);
    state.glyphs.begin_frame(
        glyph_fingerprint(theme, &g),
        crate::glyphs::atlas_probe(&painter, &g.font),
    );

    // ── (7) Детект. ─────────────────────────────────────────────────────
    let rows_visible = usize::try_from(last - first).unwrap_or(usize::MAX);
    if cfg.detect.any() {
        state.detected.ensure(
            &state.window,
            &cfg.detect,
            cfg.endian,
            view,
            base..base.wrapping_add(len),
            base,
            rows_off,
            rows_visible,
            g.bpr,
        );
    } else {
        state.detected.spans.clear();
        state.detected.entropy.clear();
        state.detected.invalidate();
    }

    // Вхождения выделения в окне.
    update_selection_occurrences(state, cfg);

    // ── (8) Стили. ──────────────────────────────────────────────────────
    let hover_off = match state.hover {
        Some(Hit::Cell { offset, .. }) if !state.overlay_open() => Some(offset),
        _ => None,
    };
    {
        let search_current = state.search.current_offset();
        let ctx = StyleCtx {
            cfg,
            theme,
            palette: &state.palette,
            regions,
            base,
            patches: &state.patches,
            detected: &state.detected,
            search: &state.search.results,
            search_len: state.search.pattern.len(),
            search_current,
            selection: state.sel,
            linked: state.linked,
            cursor: (len > 0).then_some(state.cursor - state.cursor % g.unit_bytes as u64),
            unit_bytes: g.unit_bytes,
            hover: hover_off.map(|h| h - h % g.unit_bytes as u64),
            sel_occ: &state.sel_occ,
            sel_len: state
                .sel
                .map_or(0, |(lo, hi)| usize::try_from(hi - lo).unwrap_or(usize::MAX)),
        };
        let mut styles = std::mem::take(&mut state.styles);
        compute_styles(&state.window, rows_off, count, &ctx, &mut styles);
        state.styles = styles;
    }

    // ── (10) Отрисовка. ─────────────────────────────────────────────────
    let body_painter = painter.with_clip_rect(g.body);
    let rctx = RenderCtx {
        g: &g,
        cfg,
        theme,
        painter: &body_painter,
        first,
        frac,
        last,
        rows_off,
        len,
        base,
        now,
        view,
    };
    render::paint_rows(&rctx, state);
    render::paint_selection_outline(&rctx, state);
    render::paint_flash(&rctx, state);
    render::paint_gutter(&rctx, state);
    render::paint_dividers(&rctx, &painter);
    render::paint_header(&rctx, &painter, state);
    if g.scroll.is_some() {
        let sb_hovered = g.scroll.is_some_and(|r| ui.rect_contains_pointer(r));
        let active = matches!(state.drag, Some(crate::state::Drag::Scrollbar(_)));
        render::paint_scrollbar(
            &painter,
            &g,
            theme,
            state.scroll,
            max_scroll,
            active,
            sb_hovered,
        );
    }
    if let Some(ov) = g.overview {
        let buckets = ov.height().max(0.0) as usize;
        state.overview.ensure(
            len,
            base,
            regions,
            cfg.overview,
            buckets,
            source.version(),
            &state.patches,
            theme,
        );
        state.overview.paint(
            &painter,
            ov,
            theme,
            cfg.overview,
            state.viewport.clone().map(|r| (r.start, r.end)),
            &state.search.results,
            &state.bookmarks,
            base,
        );
    }
    if state.flash.is_some() || state.editing.is_some() {
        ui.ctx().request_repaint_after(Duration::from_millis(40));
    }

    // ── (12) Overlays. ──────────────────────────────────────────────────
    crate::popups::show_overlays(ui, id, &fctx, state, &mut events);

    // ── (13) Задачи с бюджетом. ─────────────────────────────────────────
    let budget = cfg.search.budget();
    if state.search.running() {
        if state.search.tick(source, &state.patches, budget) {
            events.search_finished = true;
        }
        ui.ctx().request_repaint();
    } else if cfg.overview != OverviewMode::Off && state.overview.needs_work(cfg.overview) {
        state.overview.step(source, &state.patches, budget);
        ui.ctx().request_repaint();
    }

    // ── (14) События. ───────────────────────────────────────────────────
    let vp = (first, last, g.bpr);
    if state.last_viewport != Some(vp) {
        if state.last_viewport.is_some() {
            events.viewport_changed =
                Some(base.wrapping_add(rows_off)..base.wrapping_add(rows_end));
        }
        state.last_viewport = Some(vp);
    }
    if let Some(Hit::Cell { offset, .. }) = state.hover
        && !state.overlay_open()
    {
        events.hovered = Some(base.wrapping_add(offset));
    }
    events.shown_rows = rows_visible.min(usize::try_from(total_rows - first).unwrap_or(usize::MAX));
    // AccessKit/скринридеры: что это за виджет и где курсор. Строка
    // собирается, только если egui её запросит.
    {
        let st: &HexState = state;
        resp.widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(
                egui::WidgetType::Other,
                true,
                format!(
                    "Hex-просмотр, {len} байт, курсор 0x{:X}{}",
                    base.wrapping_add(st.cursor),
                    if st.editing.is_some() {
                        ", правка"
                    } else {
                        ""
                    }
                ),
            );
            let byte = (len > 0).then(|| st.byte_at(source, st.cursor)).flatten();
            info.current_text_value =
                Some(byte.map_or_else(|| "??".to_owned(), |b| format!("{b:02X}")));
            info
        });
    }
    state.glyphs.end_frame();
    state.geometry = Some(g);
    events
}

/// Отпечаток шрифта для кэша галлей.
fn glyph_fingerprint(theme: &HexTheme, g: &Geometry) -> u64 {
    use std::hash::{BuildHasher, Hash, Hasher};
    let mut h = foldhash::fast::FixedState::with_seed(0x47_4C).build_hasher();
    g.font.size.to_bits().hash(&mut h);
    match &theme.font_family {
        egui::FontFamily::Monospace => 0u8.hash(&mut h),
        egui::FontFamily::Proportional => 1u8.hash(&mut h),
        egui::FontFamily::Name(n) => n.hash(&mut h),
    }
    h.finish()
}

/// `(first, frac, last)` видимых строк по позиции прокрутки. При `snap`
/// кадр рисуется от целой строки — дробная позиция копится внутри
/// состояния.
pub(crate) fn row_range(
    g: &Geometry,
    scroll: ScrollPos,
    total_rows: u64,
    snap: bool,
) -> (u64, f32, u64) {
    let pos = if snap { scroll.round() } else { scroll };
    let first = pos.row;
    let frac = pos.frac.clamp(0.0, 1.0) as f32;
    let remaining = total_rows.saturating_sub(first);
    let r = visible_rows(
        frac * g.row_h,
        g.body.height(),
        g.row_h,
        usize::try_from(remaining).unwrap_or(usize::MAX),
    );
    let last = first.saturating_add(r.last as u64);
    (first, frac, last)
}

/// Позиция прокрутки, при которой строка видна по `align`.
pub(crate) fn scroll_target(
    state: &HexState,
    rows_fitting: f32,
    row: u64,
    align: ScrollAlign,
    max_scroll: ScrollPos,
) -> ScrollPos {
    let fit = f64::from(non_negative_or(rows_fitting, 0.0));
    let cur = state.scroll;
    let target = match align {
        ScrollAlign::Top => ScrollPos::at_row(row),
        ScrollAlign::Center => ScrollPos::at_row(row).add_rows(-(fit - 1.0) * 0.5),
        ScrollAlign::Nearest => {
            let bottom = ScrollPos::at_row(row.saturating_add(1)).add_rows(-fit.floor());
            if row < cur.ceil_row() {
                ScrollPos::at_row(row)
            } else if bottom > cur {
                bottom
            } else {
                cur
            }
        }
    };
    target.min(max_scroll)
}

/// Начать прокрутку к `target` (с анимацией или мгновенно).
pub(crate) fn scroll_to_row(state: &mut HexState, cfg: &HexConfig, target: ScrollPos, now: f64) {
    let dist = target.rows_since(state.scroll).abs();
    if dist < 1e-6 {
        return;
    }
    if cfg.smooth_scroll && dist <= 2000.0 {
        state.scroll_anim = Some(ScrollAnim {
            from: state.scroll,
            to: target,
            t0: now,
            dur: SCROLL_ANIM_DUR,
        });
    } else {
        state.scroll_anim = None;
        state.scroll = target;
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_pending(
    p: Pending,
    g: &Geometry,
    cfg: &HexConfig,
    state: &mut HexState,
    events: &mut HexEvents,
    len: u64,
    base: u64,
    max_scroll: ScrollPos,
    now: f64,
) {
    match p {
        Pending::Goto {
            offset,
            push_history,
            select_len,
            flash,
            align,
        } => {
            if len == 0 {
                return;
            }
            if offset >= len {
                events.goto_out_of_range = Some(base.wrapping_add(offset));
                return;
            }
            if push_history {
                let a = state.anchor_now(base, g.bpr);
                state.history.push(a);
            }
            state.cursor = offset;
            state.anchor = offset;
            state.editing = None;
            state.undo.break_coalescing();
            state.sel = select_len
                .filter(|&n| n > 0)
                .map(|n| (offset, offset.saturating_add(n).min(len)));
            events.selection_changed = true;
            events.cursor_moved = Some(base.wrapping_add(offset));
            events.navigated = Some(base.wrapping_add(offset));
            let row = offset / g.bpr as u64;
            let target = scroll_target(state, g.rows_fitting, row, align, max_scroll);
            scroll_to_row(state, cfg, target, now);
            if flash && cfg.flash_on_goto {
                let hi = select_len.map_or_else(
                    || offset.saturating_add(g.unit_bytes as u64),
                    |n| offset.saturating_add(n.max(1)),
                );
                state.flash = Some(crate::state::Flash {
                    lo: offset,
                    hi: hi.min(len),
                    t0: now,
                });
            }
        }
        Pending::Scroll { offset, align } => {
            if len == 0 {
                return;
            }
            let row = offset.min(len - 1) / g.bpr as u64;
            let target = scroll_target(state, g.rows_fitting, row, align, max_scroll);
            scroll_to_row(state, cfg, target, now);
        }
    }
}

/// Вхождения выделенного фрагмента в окне (≤ `SEL_OCC_MAX` байт).
fn update_selection_occurrences(state: &mut HexState, cfg: &HexConfig) {
    let Some((lo, hi)) = state.sel.filter(|_| cfg.highlight_selection) else {
        state.sel_occ.clear();
        state.sel_occ_key = None;
        return;
    };
    let n = hi - lo;
    if n == 0 || n > SEL_OCC_MAX {
        state.sel_occ.clear();
        state.sel_occ_key = None;
        return;
    }
    // Поколение вида окна меняется при любой перечитке и при смене патчей.
    let key = (lo, hi, state.window.start, state.window.generation);
    if state.sel_occ_key == Some(key) {
        return;
    }
    state.sel_occ_key = Some(key);
    state.sel_occ.clear();
    // Байты выделения — из окна (если внутри) или патчей/источника не
    // читаем: подсветка нужна только когда выделение видно или рядом.
    let Some(bytes) = state.window.slice(lo, n as usize) else {
        return;
    };
    if !state.window.all_valid(lo, n as usize) {
        return;
    }
    let pat = Pattern {
        bytes: bytes.to_vec(),
        mask: vec![0xFF; n as usize],
    };
    let start = state.window.start;
    let mut occ = Vec::new();
    pat.find_all(&state.window.bytes, |i| {
        let off = start + i as u64;
        if off != lo {
            occ.push(off);
        }
        true
    });
    state.sel_occ = occ;
}
