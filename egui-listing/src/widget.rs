//! Реализация [`listing`] — геометрия, прокрутка, рендер строк, sticky
//! header, скроллбар, прогресс. Ввод — в `input.rs`, стрелки — в
//! `arrows.rs`, всплывающие элементы — в `popups.rs`, редактор — в
//! `edit.rs`.
//!
//! Порядок в теле функции — сверху вниз, как алгоритм кадра:
//! (0) площадь, (1) шрифт/геометрия, (2) version bump, (3) отложенный
//! переход, (4) колесо/масштаб, (5) диапазон, (6) кэш строк + галлеи,
//! (7) стрелки, (8) ввод мышью, (9) отрисовка, (10) скроллбар/прогресс,
//! (11) клавиатура, (12) overlays.

use crate::arrows::draw_arrows;
use crate::compose::{CodeText, address_width_chars, bytes_width_chars};
use crate::config::ListingConfig;
use crate::events::ListingEvents;
use crate::keymap::KeyMap;
use crate::source::ListingSource;
use crate::state::GalleyKeys;
use crate::state::{ListingState, PendingGoto};
use crate::theme::ListingTheme;
use crate::types::{HintKind, Line, LineContext, LineKind, LineMark, TagKind, TokenClass};
use crate::xref::assign_lanes_into;
use egui::epaint::Galley;
use egui::epaint::text::{LayoutJob, TextFormat};
use egui::{Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use egui_mods_core::visible_rows;
use std::sync::Arc;

/// Ширина полосы прокрутки.
pub(crate) const SCROLLBAR_W: f32 = 10.0;
/// Полоса слева: 0..3 — цвет маркера, 3..5 — акцент строки курсора.
pub(crate) const EDGE_W: f32 = 6.0;
/// Гаттер для закладок (слева) и `line_mark` (справа), правее `EDGE_W`.
pub(crate) const GUTTER_W: f32 = 20.0;
/// Высота тонкой горизонтальной полосы прокрутки (оверлей внизу body).
const HSCROLL_H: f32 = 6.0;
/// Место под наконечник стрелки между дорожками и адресом.
pub(crate) const ARROW_HEAD_W: f32 = 9.0;
/// Горизонтальный отступ колонок.
pub(crate) const COL_PAD: f32 = 6.0;
/// Границы масштаба шрифта.
pub(crate) const FONT_MIN: f32 = 9.0;
pub(crate) const FONT_MAX: f32 = 24.0;
/// Высота полоски прогресса.
const PROGRESS_H: f32 = 2.0;

/// Геометрия кадра — считается один раз и передаётся во все подсистемы.
///
/// Y-функции ([`Geometry::row_y`], [`Geometry::line_at_y`],
/// [`Geometry::row_rect`]) при выключенном `wrap_comments` — линейные по
/// `line * row_h`. При включённом — консультируются с
/// [`crate::state::LineCache::row_spans`] на видимом окне: строка
/// [`crate::LineKind::Comment`] может занимать несколько базовых `row_h`
/// подряд. Строки вне кэша ведут себя как span-1 (fallback), стрелки xref
/// с концами за клипом приемлемо теряют пиксель-точность.
#[derive(Clone, Debug)]
pub(crate) struct Geometry {
    pub body: Rect,
    pub scroll: Rect,
    pub gutter_x: f32,
    /// Правая граница зоны стрелок (наконечник упирается сюда).
    pub arrows_end: f32,
    pub addr_x: f32,
    pub addr_w: f32,
    pub bytes_x: f32,
    pub bytes_w: f32,
    pub code_x: f32,
    pub row_h: f32,
    pub font: FontId,
    pub char_w: f32,
    /// Смещение верха галлеи от центра строки для общей базовой линии.
    pub text_dy: f32,
    pub rows_fitting: f32,
    pub need_bar: bool,
    /// Горизонтальная прокрутка код-части (px), уже ограниченная.
    pub scroll_x: f32,
    /// Высота sticky header (0 — нет): строки под ним не «под мышью».
    pub sticky_h: f32,
    /// Полезная ширина code-области в моно-символах — под неё режется
    /// [`crate::LineKind::Comment`] при `wrap_comments`.
    pub code_width_chars: usize,
}

impl Geometry {
    /// X начала код-галлеи с учётом горизонтальной прокрутки.
    #[inline]
    pub fn code_origin_x(&self) -> f32 {
        self.code_x - self.scroll_x
    }

    /// Область строк, доступная мыши (body без sticky header).
    #[inline]
    pub fn rows_rect(&self) -> Rect {
        Rect::from_min_max(
            Pos2::new(self.body.left(), self.body.top() + self.sticky_h),
            self.body.right_bottom(),
        )
    }

    /// Y верхней грани строки `line` при данной прокрутке.
    ///
    /// При wrapping учитывает суммарный row-span всех строк от верха
    /// окна до `line`. Для строк ВНЕ кэша (курсор снаружи, поиск
    /// адреса) — линейный fallback; на клипе это невидимо.
    #[inline]
    pub fn row_y(&self, scroll_y: f32, line: usize, cache: &crate::state::LineCache) -> f32 {
        let base = self.body.top() + line as f32 * self.row_h - scroll_y;
        // Быстрая ветка: без wrapping. row_spans пустой ⇒ все =1 ⇒ delta 0.
        if cache.row_spans.is_empty() {
            return base;
        }
        let first = cache.first;
        // За пределами кэша — fallback, чтобы стрелки/скролл не паниковали.
        if line < first {
            return base;
        }
        let end = first + cache.row_spans.len();
        let stop = line.min(end);
        // Дополнительные строки, накопленные wrapped-строками от first до line-1.
        let mut extra: u32 = 0;
        for k in 0..(stop - first) {
            extra += cache.row_spans[k].saturating_sub(1);
        }
        base + extra as f32 * self.row_h
    }

    /// Индекс логической строки под координатой `y` (без проверки на `n`).
    ///
    /// При wrapping идёт по кэшу инкрементально — клик по любой visual-
    /// строке wrapped-комментария попадает в его логическую строку.
    #[inline]
    pub fn line_at_y(
        &self,
        scroll_y: f32,
        y: f32,
        cache: &crate::state::LineCache,
    ) -> Option<usize> {
        if y < self.body.top() || y >= self.body.bottom() {
            return None;
        }
        let rel = y - self.body.top() + scroll_y;
        if rel < 0.0 {
            return None;
        }
        if cache.row_spans.is_empty() {
            return Some((rel / self.row_h).floor() as usize);
        }
        // Инкрементально ищем строку, чей visual-диапазон содержит rel.
        let first = cache.first;
        let mut y0 = first as f32 * self.row_h;
        for (k, &span) in cache.row_spans.iter().enumerate() {
            let h = span.max(1) as f32 * self.row_h;
            if rel < y0 + h {
                return Some(first + k);
            }
            y0 += h;
        }
        // За пределами кэша — как обычная строка того же row_h.
        let past = ((rel - y0) / self.row_h).floor() as usize;
        Some(first + cache.row_spans.len() + past)
    }

    /// Прямоугольник строки во всю ширину body (высота = span × row_h).
    #[inline]
    pub fn row_rect(&self, scroll_y: f32, line: usize, cache: &crate::state::LineCache) -> Rect {
        let y0 = self.row_y(scroll_y, line, cache);
        let span = cache.row_span_of(line).max(1) as f32;
        Rect::from_min_max(
            Pos2::new(self.body.left(), y0),
            Pos2::new(self.body.right(), y0 + span * self.row_h),
        )
    }
}

/// Отрисовать листинг и обработать ввод. Возвращает события за кадр.
///
/// Не паникует: пустой источник, нулевая площадь, индексы за границей —
/// всё обрабатывается.
pub fn listing(
    ui: &mut Ui,
    id: Id,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    theme: &ListingTheme,
    keymap: &KeyMap,
    state: &mut ListingState,
) -> ListingEvents {
    let mut events = ListingEvents::default();

    // ── (0) Площадь. ────────────────────────────────────────────────────
    let outer_size = ui.available_size_before_wrap().max(Vec2::new(80.0, 24.0));
    let (_, outer_rect) = ui.allocate_space(outer_size);
    if outer_rect.width() < 2.0 || outer_rect.height() < 2.0 {
        return events;
    }
    // Interact под НАШИМ `id`, а не auto-id от allocate: egui снимает фокус
    // с виджета, чей id не был использован в кадре («dead-man switch»), а
    // клавиатура гейтится по `has_focus(id)`.
    let base_resp = ui.interact(outer_rect, id, Sense::click_and_drag());
    let painter = ui.painter_at(outer_rect);
    painter.rect_filled(outer_rect, CornerRadius::ZERO, theme.bg);

    let n = source.line_count();

    // ── (1) Шрифт и геометрия. ──────────────────────────────────────────
    // Масштаб применяем ДО расчёта геометрии, чтобы кадр был согласован.
    if cfg.font_zoom && ui.rect_contains_pointer(outer_rect) {
        let z = ui.input(|i| i.zoom_delta());
        if (z - 1.0).abs() > f32::EPSILON {
            let cur = state.font_size.unwrap_or(cfg.font_size);
            let next = ((cur * z) * 2.0).round() / 2.0;
            state.font_size = Some(next.clamp(FONT_MIN, FONT_MAX));
        }
    }
    let mut g = compute_geometry(ui, &painter, outer_rect, cfg, theme, state, n);
    let body_h = g.body.height();

    // ── (2) Смена версии источника: перенос курсора/прокрутки по адресам.
    let ver = source.version();
    if state.seen_version != Some(ver) {
        if state.seen_version.is_some() {
            on_version_bump(source, state, n);
        }
        state.seen_version = Some(ver);
        // Индексы строк поменялись — галлеи по слотам больше не про те
        // строки; ключи по тексту это поймают, но перестраховываемся.
        state.cache.invalidate_galleys();
    }
    // Индексы за границей (строк стало меньше) — отбраковать.
    if let Some(c) = state.cursor
        && c.line >= n
    {
        state.cursor = None;
    }
    if state.selection.retain_below(n) {
        events.selection_changed = true;
    }
    if state.char_sel.is_some_and(|s| s.line >= n) {
        state.char_sel = None;
    }
    if state.editing.as_ref().is_some_and(|e| e.line >= n) {
        state.editing = None;
    }

    // ── (3) Отложенный переход (goto/scroll_to/follow с прошлого кадра).
    if let Some(p) = state.pending.take() {
        let push = std::mem::take(&mut state.pending_push_history);
        let target = match p {
            PendingGoto::Line(l) => (l < n).then_some(l),
            PendingGoto::Address(a) => source.find_by_address(a).filter(|&l| l < n),
        };
        match target {
            Some(l) => {
                let addr = line_address(source, l, state);
                crate::input::navigate_to_line(state, l, addr, g.rows_fitting, push);
                events.navigated = addr;
                events.cursor_moved = Some(l);
                events.selection_changed = true;
            }
            None => {
                if let PendingGoto::Address(a) = p {
                    events.follow_failed = Some(crate::types::LinkTarget::Address(a));
                }
            }
        }
    }

    // ── (4) Колесо: вертикаль — по строкам, Shift+wheel (egui отдаёт как
    //       `smooth_scroll_delta.x`) — горизонталь код-части. Работает и над
    //       полосой прокрутки, а не только над строками.
    let outer_hovered = ui.rect_contains_pointer(outer_rect);
    let body_hovered = ui.rect_contains_pointer(g.body);
    if outer_hovered && !state.overlay_open_blocking_scroll() {
        let d = ui.input(|i| i.smooth_scroll_delta);
        if d.y.abs() > 0.0 {
            state.scroll_row -= d.y / g.row_h;
        }
        if cfg.horizontal_scroll && d.x.abs() > 0.0 {
            state.scroll_x -= d.x;
        }
    }

    // ── (5) Диапазон. ───────────────────────────────────────────────────
    let max_scroll_row = (n as f32 - g.rows_fitting).max(0.0);
    if cfg.auto_scroll_on_append && state.at_bottom && n > state.last_line_count {
        state.scroll_row = max_scroll_row;
    }
    state.scroll_row = state.scroll_row.clamp(0.0, max_scroll_row);
    let draw_row = if cfg.snap_scroll {
        state.scroll_row.round()
    } else {
        state.scroll_row
    };
    let scroll_y = draw_row * g.row_h;
    let range = visible_rows(scroll_y, body_h, g.row_h, n);
    state.at_bottom = state.scroll_row >= max_scroll_row - 0.5;
    state.last_line_count = n;

    // ── (6) Кэш строк + галлеи. ─────────────────────────────────────────
    update_stripe_base(state, range.first);
    state
        .cache
        .rebuild(source, range.first..range.last, cfg, ver, g.code_width_chars);
    compute_stripes(state);
    state.top_address = state.cache.lines.iter().find_map(|l| l.address);
    // Пересоздание атласа глифов epaint делает UV кэшированных галлей
    // чужими — сбрасываем кэш по зонду.
    let atlas = egui_mods_core::atlas_probe(&painter, &g.font);
    if state.atlas_fp != atlas {
        state.atlas_fp = atlas;
        state.cache.invalidate_galleys();
        if let Some(s) = state.sticky_scratch.as_mut() {
            s.keys = [0; 3];
        }
    }
    let fingerprint = galley_fingerprint(theme, g.font.size, cfg);
    build_galleys(&painter, &g, cfg, theme, state, fingerprint);
    if cfg.line_tags {
        compute_tags(source, cfg, state);
        build_tag_galleys(&painter, &g, theme, state, fingerprint);
    }
    prepare_sticky(
        &painter,
        &g,
        source,
        cfg,
        theme,
        state,
        range.first,
        fingerprint,
    );
    g.sticky_h = if state.sticky_line.is_some() {
        g.row_h
    } else {
        0.0
    };
    // Горизонтальная прокрутка: предел — самая широкая код-часть в кадре.
    let max_scroll_x = if cfg.horizontal_scroll {
        (g.code_x + state.max_code_w + COL_PAD * 2.0 - g.body.right()).max(0.0)
    } else {
        0.0
    };
    state.scroll_x = state.scroll_x.clamp(0.0, max_scroll_x);
    g.scroll_x = state.scroll_x;

    // ── (7) Стрелки. ────────────────────────────────────────────────────
    state.arrows.clear();
    if range.first < range.last {
        // Окно адресов — из уже построенного кэша строк, лишних вызовов
        // источника нет.
        let lo = state.cache.lines.iter().find_map(|l| l.address);
        let hi = state.cache.lines.iter().rev().find_map(|l| l.address);
        let window = crate::types::VisibleLines {
            lines: range.first..range.last,
            addresses: lo.zip(hi).map(|(a, b)| a.min(b)..=a.max(b)),
        };
        source.line_arrows(&window, &mut state.arrows);
    }
    assign_lanes_into(
        &state.arrows,
        cfg.arrow_lanes,
        &mut state.lane_scratch,
        &mut state.lanes,
    );

    // ── (8) Фокус + ввод мышью. ─────────────────────────────────────────
    if base_resp.clicked() || base_resp.secondary_clicked() || base_resp.drag_started() {
        ui.memory_mut(|m| m.request_focus(id));
    }
    if cfg.auto_focus && body_hovered && !state.overlay_open() {
        // Никто не в фокусе — берём сразу. Фокус у кнопки/чекбокса (после
        // клика по тулбару) — берём при движении мыши над листингом.
        // У текстового поля фокус не отбираем никогда.
        let focused_none = ui.memory(|m| m.focused().is_none());
        let moving = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
        if focused_none || (moving && !ui.ctx().text_edit_focused()) {
            ui.memory_mut(|m| m.request_focus(id));
        }
    }
    let has_focus = ui.memory(|m| m.has_focus(id));
    if has_focus {
        // Иначе egui сам «съест» стрелки (перевод фокуса) и Esc (сброс
        // фокуса) — а у нас это навигация и «назад по истории».
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    tab: false,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            );
        });
    }
    let rows_hovered = ui.rect_contains_pointer(g.rows_rect());
    let hover_line = if rows_hovered && !state.overlay_open() {
        ui.input(|i| i.pointer.hover_pos())
            .and_then(|p| g.line_at_y(scroll_y, p.y, &state.cache))
            .filter(|&l| l < n)
    } else {
        None
    };
    crate::input::handle_pointer(
        ui,
        id,
        &g,
        &base_resp,
        source,
        cfg,
        theme,
        state,
        &mut events,
        scroll_y,
        n,
        max_scroll_row,
    );

    // ── (9) Отрисовка строк. ────────────────────────────────────────────
    let body_painter = painter.with_clip_rect(g.body);
    let active_key = state.highlight.active();
    // Заголовок функции и её первая инструкция делят адрес — пилюлю
    // маркера показываем один раз, на первой строке с этим адресом.
    let mut last_pill_addr: Option<u64> = None;
    for k in 0..state.cache.len() {
        let line_idx = state.cache.first + k;
        let row = g.row_rect(scroll_y, line_idx, &state.cache);
        if row.bottom() <= g.body.top() || row.top() >= g.body.bottom() {
            continue;
        }
        let mark = if cfg.show_gutter_marks {
            source.line_mark(line_idx)
        } else {
            None
        };
        let addr = state.cache.lines[k].address;
        let user_mark = addr.and_then(|a| state.marks.get(a)).cloned();
        let show_pill = user_mark.is_some() && addr != last_pill_addr;
        if user_mark.is_some() {
            last_pill_addr = addr;
        }
        let flags = RowFlags {
            hovered: cfg.hover && hover_line == Some(line_idx),
            cursor: state.cursor_line() == Some(line_idx),
            selected: state.is_selected(line_idx),
            striped: cfg.block_striping && state.stripes.get(k).copied().unwrap_or(false),
            bookmarked: addr.is_some_and(|a| state.bookmarks.contains(a)),
            mark,
            user_mark,
            show_pill,
            tag: if cfg.line_tags {
                state.cache.tags.get(k).cloned().flatten()
            } else {
                None
            },
            sticky: false,
        };
        let line = &state.cache.lines[k];
        let code = &state.cache.codes[k];
        let char_sel = state
            .char_sel
            .filter(|s| s.line == line_idx && !s.is_empty())
            .map(|s| s.normalized());
        let galleys = RowGalleys {
            code: state.cache.galleys[k].as_ref(),
            addr: state.cache.addr_galleys[k].as_ref(),
            bytes: state.cache.bytes_galleys[k].as_ref(),
            tag: state.cache.tag_galleys.get(k).and_then(|g| g.as_ref()),
        };
        paint_row(
            &body_painter,
            &g,
            theme,
            row,
            line,
            code,
            galleys,
            flags,
            active_key,
            char_sel,
        );
    }

    // Стрелки — поверх фонов строк, под sticky header.
    draw_arrows(
        &body_painter,
        &g,
        scroll_y,
        &state.arrows,
        &state.lanes,
        state.cursor_line(),
        theme,
        cfg,
        &state.cache,
    );

    // Sticky header — поверх всего в body.
    paint_sticky(ui, id, &painter, &g, theme, state, &mut events);

    // ── (10) Скроллбары + прогресс + рамка. ─────────────────────────────
    if g.need_bar {
        draw_scrollbar(
            ui,
            id,
            &painter,
            &g,
            source,
            n,
            theme,
            state,
            max_scroll_row,
        );
    }
    if max_scroll_x > 0.0 {
        draw_hscrollbar(ui, id, &body_painter, &g, theme, state, max_scroll_x);
    }
    if let Some((done, total)) = source.analysis_progress() {
        draw_progress(&painter, &g, theme, done, total);
        ui.ctx().request_repaint();
    }
    painter.rect_stroke(
        outer_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, theme.hair),
        StrokeKind::Inside,
    );

    // ── (11) Клавиатура. ────────────────────────────────────────────────
    if has_focus && cfg.keyboard_nav {
        crate::input::handle_keyboard(
            ui,
            id,
            &g,
            source,
            cfg,
            theme,
            keymap,
            state,
            &mut events,
            n,
            max_scroll_row,
        );
    }

    // ── (12) Overlays: редактор, popups, контекстное меню. ──────────────
    crate::edit::show_editor(ui, id, &g, scroll_y, cfg, theme, state, &mut events);
    crate::popups::show_popups(ui, id, &g, source, cfg, theme, state, &mut events);
    show_tooltip(ui, id, source, cfg, theme, state, &events);
    if cfg.context_menu {
        crate::popups::context_menu(ui, &base_resp, &g, source, cfg, theme, state, &mut events);
    }

    // ── (13) Снимок адресов выделения — для переноса при смене версии.
    if state.sel_snapshot_gen != Some(state.selection.generation()) {
        snapshot_selection(source, state);
    }

    events
}

/// Запомнить адреса выделенных строк (только имеющих адрес). Вызывается
/// лишь при изменении состава выделения.
fn snapshot_selection(source: &dyn ListingSource, state: &mut ListingState) {
    state.sel_snapshot_gen = Some(state.selection.generation());
    let lines: Vec<usize> = state
        .selection
        .iter()
        .take(crate::clipboard::MAX_COPY_LINES)
        .collect();
    state.selection_addrs.clear();
    for l in lines {
        if let Some(a) = line_address(source, l, state) {
            state.selection_addrs.push(a);
        }
    }
}

/// Отпечаток темы и шрифта для ключей галлей: любая смена цвета токена
/// или размера шрифта перестраивает галлеи.
fn theme_fingerprint(theme: &ListingTheme, font_size: f32) -> u64 {
    use std::hash::{BuildHasher, Hash, Hasher};
    let mut h = foldhash::fast::FixedState::with_seed(0x7E3E).build_hasher();
    font_size.to_bits().hash(&mut h);
    for c in [
        theme.fg,
        theme.fg_dim,
        theme.addr,
        theme.bytes,
        theme.mnemonic,
        theme.register,
        theme.immediate,
        theme.address,
        theme.symbol,
        theme.label,
        theme.string,
        theme.keyword,
        theme.punct,
        theme.comment,
        theme.plain,
        theme.function,
    ] {
        c.to_array().hash(&mut h);
    }
    theme.font_family.hash(&mut h);
    theme.mnemonic_flow.to_array().hash(&mut h);
    h.finish()
}

/// Отпечаток для галлей с учётом `knowledge` (раскраска мнемоник по
/// категории меняет цвета при том же тексте).
fn galley_fingerprint(theme: &ListingTheme, font_size: f32, cfg: &ListingConfig) -> u64 {
    let base = theme_fingerprint(theme, font_size);
    #[cfg(feature = "knowledge")]
    {
        base ^ (u64::from(cfg.knowledge.is_some()) << 63)
    }
    #[cfg(not(feature = "knowledge"))]
    {
        let _ = cfg;
        base
    }
}

/// Ключ галлеи код-части: текст + классы токенов (один текст может
/// токенизироваться по-разному) + отпечаток.
fn code_key(code: &CodeText, line: &Line, fingerprint: u64) -> u64 {
    use std::hash::{BuildHasher, Hash, Hasher};
    let mut h = foldhash::fast::FixedState::with_seed(0xC0DE).build_hasher();
    fingerprint.hash(&mut h);
    (line.kind as u8).hash(&mut h);
    line.dim.hash(&mut h);
    code.text.hash(&mut h);
    for sp in &code.spans {
        sp.start.hash(&mut h);
        if let Some(t) = code.token(line, sp.token) {
            (t.class as u8).hash(&mut h);
            t.editable.hash(&mut h);
        }
    }
    // 0 зарезервирован под «нет галлеи».
    h.finish().max(1)
}

fn text_key(text: &str, fingerprint: u64) -> u64 {
    use std::hash::{BuildHasher, Hash, Hasher};
    if text.is_empty() {
        return 0;
    }
    let mut h = foldhash::fast::FixedState::with_seed(0x7E47).build_hasher();
    fingerprint.hash(&mut h);
    text.hash(&mut h);
    h.finish().max(1)
}

// ─── Геометрия ────────────────────────────────────────────────────────

fn compute_geometry(
    ui: &Ui,
    painter: &egui::Painter,
    outer: Rect,
    cfg: &ListingConfig,
    theme: &ListingTheme,
    state: &mut ListingState,
    n: usize,
) -> Geometry {
    let font_size = state
        .font_size
        .unwrap_or(cfg.font_size)
        .clamp(FONT_MIN, FONT_MAX);
    let font = theme.font(font_size);
    let row_h = cfg.row_height(font_size);

    // Ширина символа и общий вертикальный сдвиг — по эталонной галлее, а
    // не по каждой строке: у mono-листинга одна базовая линия на все
    // колонки, иначе `0x1000` (без нижних выносных) и `sub_ppq` «прыгают».
    let probe = painter.layout_no_wrap("Xg".to_owned(), font.clone(), theme.fg);
    let char_w = probe.rect.width() * 0.5;
    let text_dy = probe.mesh_bounds.center().y;

    let content_h = n as f32 * row_h;
    let need_bar = content_h > outer.height() + 0.5;
    let bar_w = if need_bar { SCROLLBAR_W } else { 0.0 };
    let inner_w = (outer.width() - bar_w).max(0.0);
    let body = Rect::from_min_max(
        outer.left_top(),
        Pos2::new(outer.left() + inner_w, outer.bottom()),
    );
    let scroll = Rect::from_min_max(
        Pos2::new(outer.left() + inner_w, outer.top()),
        outer.right_bottom(),
    );

    // Ширина адреса — high-water mark по видимым строкам: колонка не
    // «дышит» при прокрутке между сегментами/диапазонами адресов.
    let (max_addr, max_seg) = state.cache.lines.iter().fold((0u64, 0usize), |(a, s), l| {
        (
            a.max(l.address.unwrap_or(0)),
            s.max(l.segment.chars().count()),
        )
    });
    let addr_chars = address_width_chars(max_seg, cfg.addr_format, max_addr);
    if state.addr_fmt_seen != Some(cfg.addr_format) {
        // Смена формата — прежний максимум не про этот формат.
        state.addr_fmt_seen = Some(cfg.addr_format);
        state.addr_chars_hwm = 0;
    }
    state.addr_chars_hwm = state.addr_chars_hwm.max(addr_chars);
    let addr_chars = state.addr_chars_hwm.max(4);

    let gutter_x = outer.left() + EDGE_W;
    let lanes_x = gutter_x + GUTTER_W;
    let arrows_end = lanes_x + cfg.arrow_lanes as f32 * cfg.arrow_lane_w + ARROW_HEAD_W;
    let addr_x = arrows_end + COL_PAD;
    let addr_w = if state.hide_addr {
        0.0
    } else {
        addr_chars as f32 * char_w + COL_PAD
    };
    let bytes_x = addr_x + addr_w;
    let bytes_w = if state.hide_bytes || cfg.bytes_max == 0 {
        0.0
    } else {
        bytes_width_chars(cfg.bytes_max) as f32 * char_w + COL_PAD * 2.0
    };
    let code_x = bytes_x + bytes_w;
    let rows_fitting = (body.height() / row_h).floor().max(0.0);
    // Полезная ширина code-области в моно-символах для wrap_comments.
    // Резерв 2 символа под линейку скроллбара + запас на округление.
    let code_width_px = (body.right() - code_x - COL_PAD).max(0.0);
    let code_width_chars = if char_w > 0.0 {
        (code_width_px / char_w).floor().max(0.0) as usize
    } else {
        0
    };
    let _ = ui; // резерв: DPI-зависимые поправки.
    Geometry {
        body,
        scroll,
        gutter_x,
        arrows_end,
        addr_x,
        addr_w,
        bytes_x,
        bytes_w,
        code_x,
        row_h,
        font,
        char_w,
        text_dy,
        rows_fitting,
        need_bar,
        scroll_x: 0.0,
        sticky_h: 0.0,
        code_width_chars,
    }
}

// ─── Version bump ─────────────────────────────────────────────────────

/// Смена версии источника: всё, что было по индексам, переразрешаем по
/// адресам — курсор, прокрутку, выделение, редактор. Так живой анализ
/// (version bump каждый кадр) не мешает работать с листингом.
fn on_version_bump(source: &dyn ListingSource, state: &mut ListingState, n: usize) {
    let old_cursor_line = state.cursor_line();
    // Курсор — по адресу. Адрес исчез (функция удалена) — курсор снимаем,
    // а не оставляем на чужой строке.
    if let Some(c) = state.cursor {
        state.cursor = match c.address {
            Some(a) => source
                .find_by_address(a)
                .filter(|&l| l < n)
                .map(|l| crate::state::Cursor {
                    line: l,
                    address: Some(a),
                }),
            None => (c.line < n).then_some(c),
        };
    }
    // Прокрутка — по адресу верхней строки, с сохранением дробной части.
    if let Some(a) = state.top_address
        && let Some(l) = source.find_by_address(a)
    {
        state.scroll_row = l as f32 + state.scroll_row.fract();
    }
    // Выделение — из снимка адресов (строки без адреса выпадают).
    let addrs = std::mem::take(&mut state.selection_addrs);
    state.selection.replace(
        addrs
            .iter()
            .filter_map(|&a| source.find_by_address(a))
            .filter(|&l| l < n),
    );
    state.selection_addrs = addrs;
    if let Some(c) = state.cursor {
        state.selection.set_anchor(Some(c.line));
    }
    state.sel_snapshot_gen = Some(state.selection.generation());
    // Char-selection ездит вместе с курсором, если была на его строке.
    state.char_sel = match (state.char_sel, old_cursor_line, state.cursor_line()) {
        (Some(cs), Some(old), Some(new)) if cs.line == old => {
            Some(crate::state::CharSelection { line: new, ..cs })
        }
        _ => None,
    };
    // Редактор — по адресу строки; адрес исчез — отмена.
    if let Some(ed) = state.editing.as_mut() {
        match ed.address.and_then(|a| source.find_by_address(a)) {
            Some(l) if l < n => ed.line = l,
            _ => state.editing = None,
        }
    }
    state.drag_anchor = None;
    state.drag_lines = false;
    state.stripe_base = false;
}

/// Адрес строки `idx` (строит строку во временный скретч).
pub(crate) fn line_address(
    source: &dyn ListingSource,
    idx: usize,
    state: &mut ListingState,
) -> Option<u64> {
    if let Some((l, _, _, _)) = state.cache.get(idx) {
        return l.address;
    }
    let mut b = crate::builder::LineBuilder::new(&mut state.probe_line);
    source.build_line(idx, &mut b);
    drop(b);
    state.probe_line.address
}

// ─── Striping ─────────────────────────────────────────────────────────

/// Поддержать непрерывность чередования блоков при прокрутке: базовая
/// чётность переносится через границу старого/нового кэша.
fn update_stripe_base(state: &mut ListingState, new_first: usize) {
    let old_first = state.cache.first;
    let old_len = state.cache.len();
    if old_len == 0 {
        state.stripe_pending_up = 0;
        return;
    }
    if new_first >= old_first {
        let d = new_first - old_first;
        if d <= old_len {
            let flips = state.cache.lines[..d]
                .iter()
                .filter(|l| l.block_start)
                .count();
            if flips % 2 == 1 {
                state.stripe_base = !state.stripe_base;
            }
        } else {
            state.stripe_base = false;
        }
        state.stripe_pending_up = 0;
    } else {
        // Прокрутка вверх: строки [new_first, old_first) появятся в новом
        // кэше — учтём их после rebuild (см. `stripe_for`).
        state.stripe_pending_up = old_first - new_first;
    }
}

/// Чётность полосы на каждый слот кэша — один проход после пересборки.
fn compute_stripes(state: &mut ListingState) {
    if state.stripe_pending_up > 0 {
        // После прокрутки вверх строки [0, d) новые; чтобы строка d
        // сохранила прежнюю чётность, база сдвигается на число
        // block_start среди них.
        let d = state.stripe_pending_up.min(state.cache.len());
        let flips = state.cache.lines[..d]
            .iter()
            .filter(|l| l.block_start)
            .count();
        if flips % 2 == 1 {
            state.stripe_base = !state.stripe_base;
        }
        state.stripe_pending_up = 0;
    }
    let mut parity = state.stripe_base;
    state.stripes.clear();
    state.stripes.extend(state.cache.lines.iter().map(|l| {
        if l.block_start {
            parity = !parity;
        }
        parity
    }));
}

// ─── Галлеи ───────────────────────────────────────────────────────────

/// Собрать `LayoutJob` код-части: секция на токен, паддинг — `fg_dim`.
pub(crate) fn code_layout_job(
    code: &CodeText,
    line: &Line,
    font: &FontId,
    theme: &ListingTheme,
    mnemonic_color: Option<Color32>,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    // Для `wrap_comments` в текст комментария вставляются `\n; ` (см.
    // `wrap_comment_in_place`), поэтому уважаем переводы строки. У прочих
    // строк `\n` в code.text не встречается — поведение неизменно.
    job.break_on_newline = true;
    job.wrap.max_width = f32::INFINITY;
    let mut pos = 0usize;
    let mix = if line.dim { theme.dim_mix } else { 0.0 };
    let base = TextFormat {
        font_id: font.clone(),
        color: dimmed(theme.fg_dim, theme.bg, mix),
        ..Default::default()
    };
    for span in &code.spans {
        if span.byte_start > pos {
            job.append(&code.text[pos..span.byte_start], 0.0, base.clone());
        }
        let tok = code.token(line, span.token);
        let mut fmt = base.clone();
        fmt.color = match (line.kind, span.token, tok.map(|t| t.class)) {
            (_, _, _) if tok.is_some_and(|t| t.color.is_some()) => {
                tok.and_then(|t| t.color).unwrap_or(theme.fg)
            }
            (_, crate::compose::TokenRef::Mnemonic, _) if mnemonic_color.is_some() => {
                mnemonic_color.unwrap_or(theme.mnemonic)
            }
            (LineKind::FunctionHeader, _, Some(TokenClass::Symbol)) => theme.function,
            (LineKind::BlockLabel, _, Some(TokenClass::Symbol | TokenClass::Label)) => theme.label,
            (_, _, Some(c)) => theme.color_for(c),
            _ => theme.fg,
        };
        if matches!(line.kind, LineKind::FunctionHeader)
            && tok.is_some_and(|t| t.editable == crate::types::EditableRole::Label)
        {
            fmt.underline = Stroke::new(1.0, theme.function);
        }
        fmt.color = dimmed(fmt.color, theme.bg, mix);
        job.append(&code.text[span.byte_start..span.byte_end], 0.0, fmt);
        pos = span.byte_end;
    }
    if pos < code.text.len() {
        job.append(&code.text[pos..], 0.0, base);
    }
    job
}

/// Смешать цвет с фоном на долю `mix` (`0.0` — без изменений).
pub(crate) fn dimmed(c: Color32, bg: Color32, mix: f32) -> Color32 {
    if mix <= 0.0 {
        return c;
    }
    let k = mix.clamp(0.0, 1.0);
    let f = |a: u8, b: u8| (f32::from(a) * (1.0 - k) + f32::from(b) * k).round() as u8;
    Color32::from_rgba_premultiplied(f(c.r(), bg.r()), f(c.g(), bg.g()), f(c.b(), bg.b()), c.a())
}

/// Галлеи трёх колонок для слота: пересобираются только при смене ключа
/// (текст/классы/шрифт/тема) — при прокрутке и статичном кадре здесь
/// ничего не аллоцируется.
fn build_galleys(
    painter: &egui::Painter,
    g: &Geometry,
    cfg: &ListingConfig,
    theme: &ListingTheme,
    state: &mut ListingState,
    fingerprint: u64,
) {
    let mut max_w: f32 = 0.0;
    for k in 0..state.cache.len() {
        let cache = &mut state.cache;
        let line = &cache.lines[k];
        let code = &cache.codes[k];
        let mn_color = mnemonic_color(cfg, theme, line);
        let dim_mix = if line.dim { theme.dim_mix } else { 0.0 };
        // Приглушение строки входит в отпечаток соседних колонок: иначе
        // адрес и байты остались бы яркими после смены флага.
        let fp = if line.dim {
            fingerprint ^ 0x00D1_DEED_u64
        } else {
            fingerprint
        };
        let want: GalleyKeys = [
            if code.text.is_empty() {
                0
            } else {
                code_key(code, line, fingerprint)
            },
            text_key(&cache.addrs[k], fp),
            text_key(&cache.bytes[k], fp),
        ];
        let have = cache.keys[k];
        if want[0] != have[0] {
            cache.galleys[k] = (want[0] != 0)
                .then(|| painter.layout_job(code_layout_job(code, line, &g.font, theme, mn_color)));
        }
        if want[1] != have[1] {
            let c = dimmed(theme.addr, theme.bg, dim_mix);
            cache.addr_galleys[k] = (want[1] != 0)
                .then(|| painter.layout_no_wrap(cache.addrs[k].clone(), g.font.clone(), c));
        }
        if want[2] != have[2] {
            let c = dimmed(theme.bytes, theme.bg, dim_mix);
            cache.bytes_galleys[k] = (want[2] != 0)
                .then(|| painter.layout_no_wrap(cache.bytes[k].clone(), g.font.clone(), c));
        }
        cache.keys[k] = want;
        if let Some(gl) = &cache.galleys[k] {
            max_w = max_w.max(gl.rect.width());
        }
    }
    state.max_code_w = max_w;
}

/// Цвет мнемоники по категории (`knowledge`), если включено.
fn mnemonic_color(cfg: &ListingConfig, theme: &ListingTheme, line: &Line) -> Option<Color32> {
    #[cfg(feature = "knowledge")]
    {
        cfg.knowledge
            .as_ref()
            .and_then(|kn| kn.mnemonic_color(line.mnemonic_str(), theme))
    }
    #[cfg(not(feature = "knowledge"))]
    {
        let _ = (cfg, theme, line);
        None
    }
}

/// Inlay-теги видимых строк: источник, затем `knowledge`. Ключ — коды
/// трёх соседних строк: тег пересчитывается только при их смене.
/// Пересобрать галлеи inlay-тегов: только при смене текста, вида или
/// отпечатка шрифта. Раньше `LayoutJob` строился каждый кадр на каждый
/// видимый тег — на длинном листинге это заметно.
fn build_tag_galleys(
    painter: &egui::Painter,
    g: &Geometry,
    theme: &ListingTheme,
    state: &mut ListingState,
    fingerprint: u64,
) {
    use std::hash::{BuildHasher, Hash, Hasher};
    let n = state.cache.len();
    if state.cache.tag_galleys.len() != n {
        state.cache.tag_galleys.resize_with(n, || None);
        state.cache.tag_galley_keys.resize(n, 0);
    }
    for k in 0..n {
        let want = state.cache.tags[k].as_ref().map_or(0u64, |t| {
            let mut h = foldhash::fast::FixedState::with_seed(0xA6C).build_hasher();
            fingerprint.hash(&mut h);
            (t.kind as u8).hash(&mut h);
            t.text.hash(&mut h);
            h.finish().max(1)
        });
        if state.cache.tag_galley_keys[k] == want {
            continue;
        }
        state.cache.tag_galley_keys[k] = want;
        state.cache.tag_galleys[k] = state.cache.tags[k].as_ref().map(|tag| {
            let color = match tag.kind {
                TagKind::Info => theme.tag,
                TagKind::Boundary => theme.tag_boundary,
                TagKind::Warning => theme.tag_warning,
            };
            let mut job = LayoutJob::default();
            job.append(
                &tag.text,
                0.0,
                TextFormat {
                    font_id: FontId::new((g.font.size - 1.0).max(8.0), g.font.family.clone()),
                    color,
                    italics: true,
                    ..Default::default()
                },
            );
            painter.layout_job(job)
        });
    }
}

fn compute_tags(source: &dyn ListingSource, cfg: &ListingConfig, state: &mut ListingState) {
    let n = state.cache.len();
    for k in 0..n {
        let keys = &state.cache.keys;
        let key = {
            use std::hash::{BuildHasher, Hash, Hasher};
            let mut h = foldhash::fast::FixedState::with_seed(0x7A6).build_hasher();
            if k > 0 {
                keys[k - 1][0].hash(&mut h);
            }
            keys[k][0].hash(&mut h);
            if k + 1 < n {
                keys[k + 1][0].hash(&mut h);
            }
            h.finish().max(1)
        };
        if state.cache.tag_keys[k] == key {
            continue;
        }
        let tag = {
            let lines = &state.cache.lines;
            let ctx = LineContext {
                index: state.cache.first + k,
                prev: k.checked_sub(1).map(|p| &lines[p]),
                line: &lines[k],
                next: lines.get(k + 1),
                token: None,
            };
            let from_source = source.line_tag(&ctx);
            #[cfg(feature = "knowledge")]
            let tag = from_source.or_else(|| cfg.knowledge.as_ref().and_then(|kn| kn.tag(&ctx)));
            #[cfg(not(feature = "knowledge"))]
            let tag = {
                let _ = cfg;
                from_source
            };
            tag
        };
        state.cache.tags[k] = tag;
        state.cache.tag_keys[k] = key;
    }
}

// ─── Sticky header ────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
fn prepare_sticky(
    painter: &egui::Painter,
    g: &Geometry,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    theme: &ListingTheme,
    state: &mut ListingState,
    first: usize,
    fingerprint: u64,
) {
    state.sticky_line = None;
    if !cfg.sticky_header || first == 0 {
        return;
    }
    let Some(h) = source.function_header_line(first) else {
        return;
    };
    if h >= first {
        return;
    }
    let scratch = state.sticky_scratch.get_or_insert_with(Default::default);
    {
        let mut b = crate::builder::LineBuilder::new(&mut scratch.line);
        source.build_line(h, &mut b);
    }
    crate::compose::compose_code(&scratch.line, cfg, &mut scratch.code);
    match scratch.line.address {
        Some(a) => crate::compose::format_address(
            &scratch.line.segment,
            a,
            cfg.addr_format,
            &mut scratch.addr,
        ),
        None => scratch.addr.clear(),
    }
    crate::compose::format_bytes(&scratch.line.bytes, cfg.bytes_max, &mut scratch.bytes);
    let want: GalleyKeys = [
        if scratch.code.text.is_empty() {
            0
        } else {
            code_key(&scratch.code, &scratch.line, fingerprint)
        },
        text_key(&scratch.addr, fingerprint),
        text_key(&scratch.bytes, fingerprint),
    ];
    if want[0] != scratch.keys[0] {
        let mn_color = mnemonic_color(cfg, theme, &scratch.line);
        scratch.galley = (want[0] != 0).then(|| {
            painter.layout_job(code_layout_job(
                &scratch.code,
                &scratch.line,
                &g.font,
                theme,
                mn_color,
            ))
        });
    }
    if want[1] != scratch.keys[1] {
        scratch.addr_galley = (want[1] != 0)
            .then(|| painter.layout_no_wrap(scratch.addr.clone(), g.font.clone(), theme.addr));
    }
    if want[2] != scratch.keys[2] {
        scratch.bytes_galley = (want[2] != 0)
            .then(|| painter.layout_no_wrap(scratch.bytes.clone(), g.font.clone(), theme.bytes));
    }
    scratch.keys = want;
    state.sticky_line = Some(h);
}

fn paint_sticky(
    ui: &mut Ui,
    id: Id,
    painter: &egui::Painter,
    g: &Geometry,
    theme: &ListingTheme,
    state: &mut ListingState,
    events: &mut ListingEvents,
) {
    let Some(h) = state.sticky_line else {
        return;
    };
    let Some(s) = state.sticky_scratch.as_ref() else {
        return;
    };
    let row = Rect::from_min_max(
        g.body.left_top(),
        Pos2::new(g.body.right(), g.body.top() + g.row_h),
    );
    let p = painter.with_clip_rect(g.body);
    p.rect_filled(row, CornerRadius::ZERO, theme.sticky_bg);
    let flags = RowFlags {
        sticky: true,
        ..RowFlags::default()
    };
    paint_row(
        &p,
        g,
        theme,
        row,
        &s.line,
        &s.code,
        RowGalleys {
            code: s.galley.as_ref(),
            addr: s.addr_galley.as_ref(),
            bytes: s.bytes_galley.as_ref(),
            // Sticky-строка не рисует свой inlay-тег (шапка функции).
            tag: None,
        },
        flags,
        None,
        None,
    );
    p.hline(
        row.x_range(),
        row.bottom() - 0.5,
        Stroke::new(1.0, theme.hair),
    );
    // Тень под sticky, чтобы читался как «поверх».
    p.rect_filled(
        Rect::from_min_max(
            row.left_bottom(),
            Pos2::new(row.right(), row.bottom() + 3.0),
        ),
        CornerRadius::ZERO,
        Color32::from_black_alpha(40),
    );
    let resp = ui.interact(row, id.with("sticky"), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        state.scroll_to_line(h);
        events.clicked = Some(h);
    }
}

// ─── Строка ───────────────────────────────────────────────────────────

#[derive(Clone, Debug, Default)]
pub(crate) struct RowFlags {
    pub hovered: bool,
    pub cursor: bool,
    pub selected: bool,
    pub striped: bool,
    pub bookmarked: bool,
    /// Метка источника (breakpoint и т.п.) — в гаттере.
    pub mark: Option<LineMark>,
    /// Пользовательский маркер (`M`) — тонировка строки + пилюля.
    pub user_mark: Option<crate::types::Mark>,
    /// Рисовать ли пилюлю с подписью (на первой строке адреса).
    pub show_pill: bool,
    /// Inlay-тег (вычисляемый, не пользовательский).
    pub tag: Option<crate::types::LineTag>,
    pub sticky: bool,
}

/// Готовые галлеи трёх колонок строки.
#[derive(Clone, Copy)]
pub(crate) struct RowGalleys<'a> {
    pub code: Option<&'a Arc<Galley>>,
    pub addr: Option<&'a Arc<Galley>>,
    pub bytes: Option<&'a Arc<Galley>>,
    /// Готовая галлея inlay-тега строки (`flags.tag`) — уже с цветом и
    /// italics. `None` — тега нет либо ключ ещё не обновлён.
    pub tag: Option<&'a Arc<Galley>>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_row(
    p: &egui::Painter,
    g: &Geometry,
    theme: &ListingTheme,
    row: Rect,
    line: &Line,
    code: &CodeText,
    galleys: RowGalleys<'_>,
    flags: RowFlags,
    active_key: Option<u32>,
    char_sel: Option<(usize, usize)>,
) {
    let cy = row.center().y;

    // Слои фона: striping → маркер → hover → cursor → selection.
    if flags.striped && !flags.sticky {
        p.rect_filled(row, CornerRadius::ZERO, theme.block_alt);
    }
    if let Some(m) = &flags.user_mark {
        let tint = Color32::from_rgba_unmultiplied(m.color.r(), m.color.g(), m.color.b(), 44);
        p.rect_filled(row, CornerRadius::ZERO, tint);
        // Полоска цвета у левого края гаттера — видна и когда строка
        // выделена/под курсором.
        p.rect_filled(
            Rect::from_min_max(
                Pos2::new(row.left(), row.top()),
                Pos2::new(row.left() + 3.0, row.bottom()),
            ),
            CornerRadius::ZERO,
            m.color,
        );
    }
    if flags.hovered && !flags.selected {
        p.rect_filled(row, CornerRadius::ZERO, theme.hover);
    }
    if flags.cursor {
        p.rect_filled(row, CornerRadius::ZERO, theme.cursor_line);
    }
    if flags.selected {
        p.rect_filled(row, CornerRadius::ZERO, theme.selection);
    }
    // Маркер текущей строки — акцентный штрих у левого края (как в IDA
    // и редакторах): курсор виден даже при слабом контрасте заливки.
    if flags.cursor && !flags.sticky {
        p.rect_filled(
            Rect::from_min_max(
                Pos2::new(row.left() + 3.0, row.top()),
                Pos2::new(row.left() + 5.0, row.bottom()),
            ),
            CornerRadius::ZERO,
            theme.accent,
        );
    }

    // Гаттер: закладка (ромб, слева) и метка источника (справа) — в
    // разных точках, чтобы не накладывались.
    if flags.bookmarked {
        let c = Pos2::new(g.gutter_x + 5.0, cy);
        let r = (g.row_h * 0.22).clamp(3.0, 4.5);
        p.add(egui::Shape::convex_polygon(
            vec![
                Pos2::new(c.x, c.y - r),
                Pos2::new(c.x + r, c.y),
                Pos2::new(c.x, c.y + r),
                Pos2::new(c.x - r, c.y),
            ],
            theme.bookmark,
            Stroke::NONE,
        ));
    }
    if let Some(m) = flags.mark {
        let c = Pos2::new(g.gutter_x + GUTTER_W - 5.0, cy);
        match m.glyph {
            Some(ch) => {
                let gl = p.layout_no_wrap(ch.to_string(), g.font.clone(), m.color);
                let w = gl.rect.width();
                let dy = gl.mesh_bounds.center().y;
                p.galley(Pos2::new(c.x - w * 0.5, cy - dy), gl, m.color);
            }
            None => {
                let r = (g.row_h * 0.2).clamp(2.5, 4.0);
                p.circle_filled(c, r, m.color);
            }
        }
    }

    // Заголовок функции — акцентная полоса слева от адреса.
    if line.kind == LineKind::FunctionHeader {
        let bar = Rect::from_min_max(
            Pos2::new(g.addr_x - 4.0, row.top() + 2.0),
            Pos2::new(g.addr_x - 1.0, row.bottom() - 2.0),
        );
        p.rect_filled(bar, CornerRadius::same(1), theme.function);
    }
    let ty = cy - g.text_dy;
    if g.addr_w > 0.0
        && let Some(gl) = galleys.addr
    {
        p.galley(Pos2::new(g.addr_x, ty), gl.clone(), theme.addr);
    }
    if g.bytes_w > 0.0
        && let Some(gl) = galleys.bytes
    {
        p.galley(Pos2::new(g.bytes_x + COL_PAD, ty), gl.clone(), theme.bytes);
    }
    let Some(galley) = galleys.code else {
        return;
    };
    let code_pos = Pos2::new(g.code_origin_x(), ty);
    // Код-часть режется по своей колонке: при горизонтальной прокрутке
    // текст не должен заезжать на байты/адрес.
    let code_clip = Rect::from_min_max(Pos2::new(g.code_x, row.top()), row.right_bottom());
    let cp = p.with_clip_rect(code_clip.intersect(p.clip_rect()));

    // Symbol-highlight под токенами.
    if let Some(key) = active_key {
        for span in &code.spans {
            let Some(tok) = code.token(line, span.token) else {
                continue;
            };
            if tok.highlight_key == Some(key) {
                let r = span_rect(galley, code_pos, span.start, span.end, row);
                cp.rect_filled(r, CornerRadius::same(2), theme.highlight);
            }
        }
    }
    // Char-selection.
    if let Some((a, b)) = char_sel {
        let r = span_rect(galley, code_pos, a, b, row);
        cp.rect_filled(r, CornerRadius::ZERO, theme.char_selection);
    }
    cp.galley(code_pos, galley.clone(), theme.fg);

    // Правый край: [inlay-тег] [пилюля маркера]. Пилюля — поверх текста
    // (под ней обычно пустой хвост), тег — только если не наезжает на код.
    let mut right = row.right() - COL_PAD;
    if let Some(m) = &flags.user_mark
        && flags.show_pill
        && !m.label.is_empty()
    {
        let gl = p.layout_no_wrap(m.label.to_string(), g.font.clone(), Color32::BLACK);
        let w = gl.rect.width() + 12.0;
        let h = (g.row_h - 4.0).max(10.0);
        let pill = Rect::from_min_max(
            Pos2::new(right - w, cy - h * 0.5),
            Pos2::new(right, cy + h * 0.5),
        );
        // clamp: без него `(h * 0.5) as u8` при большой `row_h` тихо
        // усекался, превращая пилюлю в квадрат.
        p.rect_filled(
            pill,
            CornerRadius::same((h * 0.5).clamp(0.0, 255.0) as u8),
            m.color,
        );
        let text_color = pill_text_color(m.color);
        p.galley(
            Pos2::new(pill.left() + 6.0, cy - gl.mesh_bounds.center().y),
            gl,
            text_color,
        );
        right = pill.left() - 8.0;
    }
    if let (Some(tag), Some(gl)) = (&flags.tag, galleys.tag)
        && !tag.text.is_empty()
    {
        let color = match tag.kind {
            TagKind::Info => theme.tag,
            TagKind::Boundary => theme.tag_boundary,
            TagKind::Warning => theme.tag_warning,
        };
        let w = gl.rect.width();
        let code_end = code_pos.x + galley.rect.width();
        let x = right - w;
        if x >= code_end + 16.0 {
            p.galley(
                Pos2::new(x, cy - gl.mesh_bounds.center().y),
                gl.clone(),
                color,
            );
        }
    }
}

/// Тёмный или светлый текст на фоне цвета маркера — по яркости.
fn pill_text_color(bg: Color32) -> Color32 {
    let lum = 0.299 * bg.r() as f32 + 0.587 * bg.g() as f32 + 0.114 * bg.b() as f32;
    if lum > 150.0 {
        Color32::from_gray(20)
    } else {
        Color32::from_gray(245)
    }
}

/// Прямоугольник под char-диапазоном `[a, b)` галлеи, растянутый на
/// высоту строки (с отступом 1 px).
pub(crate) fn span_rect(galley: &Galley, pos: Pos2, a: usize, b: usize, row: Rect) -> Rect {
    use egui::epaint::text::cursor::CCursor;
    let x0 = galley.pos_from_cursor(CCursor::new(a)).min.x + pos.x;
    let x1 = galley.pos_from_cursor(CCursor::new(b)).min.x + pos.x;
    Rect::from_min_max(
        Pos2::new(x0.min(x1), row.top() + 1.0),
        Pos2::new(x0.max(x1), row.bottom() - 1.0),
    )
}

// ─── Скроллбар ────────────────────────────────────────────────────────

/// Сколько закладок/маркеров максимум размечаем на дорожке — по одному
/// `find_by_address` на каждый, каждый кадр.
const MAX_TRACK_TICKS: usize = 512;

#[allow(clippy::too_many_arguments)]
fn draw_scrollbar(
    ui: &mut Ui,
    id: Id,
    painter: &egui::Painter,
    g: &Geometry,
    source: &dyn ListingSource,
    total_rows: usize,
    theme: &ListingTheme,
    state: &mut ListingState,
    max_scroll_row: f32,
) {
    let rect = g.scroll;
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        blend(theme.bg, Color32::from_black_alpha(30)),
    );
    if total_rows == 0 || max_scroll_row <= 0.0 {
        return;
    }
    let track_h = rect.height();
    let thumb_ratio = (g.rows_fitting / total_rows as f32).clamp(0.05, 1.0);
    let thumb_h = (track_h * thumb_ratio).max(24.0);
    let progress = state.scroll_row / max_scroll_row;
    let thumb_top = rect.top() + progress * (track_h - thumb_h);
    let hit_rect = Rect::from_min_max(
        Pos2::new(rect.left() + 2.0, thumb_top),
        Pos2::new(rect.right() - 2.0, thumb_top + thumb_h),
    );
    let thumb_resp = ui.interact(hit_rect, id.with("scrollthumb"), Sense::click_and_drag());
    let focused = thumb_resp.hovered() || thumb_resp.dragged();
    let inset = if focused { 0.5 } else { 2.0 };
    let thumb_rect = Rect::from_min_max(
        Pos2::new(rect.left() + inset, thumb_top),
        Pos2::new(rect.right() - inset, thumb_top + thumb_h),
    );
    let color = if thumb_resp.dragged() {
        theme.accent
    } else if thumb_resp.hovered() {
        blend(theme.fg_dim, Color32::from_white_alpha(60))
    } else {
        theme.fg_dim
    };
    painter.rect_filled(thumb_rect, CornerRadius::same(3), color);

    // Мини-карта: риски маркеров (их цветом) и закладок на дорожке — по
    // всему документу, через `find_by_address`.
    let ticks = state.marks.len() + state.bookmarks.len();
    if ticks > 0 && ticks <= MAX_TRACK_TICKS {
        let tick = |addr: u64, color: Color32, w: f32| {
            if let Some(line) = source.find_by_address(addr) {
                let y = rect.top() + (line as f32 / total_rows as f32) * track_h;
                painter.hline(
                    egui::Rangef::new(rect.left() + 1.0, rect.right() - 1.0),
                    y.round(),
                    Stroke::new(w, color),
                );
            }
        };
        for (a, m) in state.marks.iter() {
            tick(a, m.color, 2.0);
        }
        for (a, _) in state.bookmarks.iter() {
            tick(a, theme.bookmark, 2.0);
        }
    }

    if thumb_resp.dragged() {
        let dy = thumb_resp.drag_delta().y;
        if dy.abs() > 0.0 {
            let pixels_per_row = (track_h - thumb_h) / max_scroll_row.max(1.0);
            if pixels_per_row > 0.0 {
                state.scroll_row =
                    (state.scroll_row + dy / pixels_per_row).clamp(0.0, max_scroll_row);
            }
        }
    }
    let track_resp = ui.interact(rect, id.with("scrolltrack"), Sense::click());
    if track_resp.clicked()
        && let Some(p) = track_resp.interact_pointer_pos()
        && !thumb_rect.contains(p)
    {
        let dir = if p.y < thumb_top { -1.0 } else { 1.0 };
        state.scroll_row = (state.scroll_row + dir * g.rows_fitting).clamp(0.0, max_scroll_row);
    }
}

/// Тонкая горизонтальная полоса внизу body — только когда есть что
/// прокручивать. Тянется мышью; колесо — Shift+wheel.
fn draw_hscrollbar(
    ui: &mut Ui,
    id: Id,
    painter: &egui::Painter,
    g: &Geometry,
    theme: &ListingTheme,
    state: &mut ListingState,
    max_scroll_x: f32,
) {
    let track = Rect::from_min_max(
        Pos2::new(g.code_x, g.body.bottom() - HSCROLL_H - PROGRESS_H),
        Pos2::new(g.body.right() - 2.0, g.body.bottom() - PROGRESS_H),
    );
    if track.width() < 20.0 {
        return;
    }
    let visible_w = g.body.right() - g.code_x;
    let content_w = visible_w + max_scroll_x;
    let thumb_w = (track.width() * visible_w / content_w).clamp(20.0, track.width());
    let progress = state.scroll_x / max_scroll_x;
    let thumb_x = track.left() + progress * (track.width() - thumb_w);
    let thumb = Rect::from_min_max(
        Pos2::new(thumb_x, track.top()),
        Pos2::new(thumb_x + thumb_w, track.bottom()),
    );
    let resp = ui.interact(
        thumb.expand2(Vec2::new(0.0, 3.0)),
        id.with("hthumb"),
        Sense::drag(),
    );
    let active = resp.hovered() || resp.dragged();
    painter.rect_filled(
        track,
        CornerRadius::same(3),
        blend(theme.bg, Color32::from_black_alpha(40)),
    );
    let color = if resp.dragged() {
        theme.accent
    } else if active {
        blend(theme.fg_dim, Color32::from_white_alpha(60))
    } else {
        Color32::from_rgba_unmultiplied(theme.fg_dim.r(), theme.fg_dim.g(), theme.fg_dim.b(), 170)
    };
    painter.rect_filled(thumb, CornerRadius::same(3), color);
    if resp.dragged() {
        let dx = resp.drag_delta().x;
        let px_per_unit = (track.width() - thumb_w) / max_scroll_x.max(1.0);
        if px_per_unit > 0.0 && dx.abs() > 0.0 {
            state.scroll_x = (state.scroll_x + dx / px_per_unit).clamp(0.0, max_scroll_x);
        }
    }
}

/// Подсказка при задержке наведения на токен: строки от источника
/// (`ListingSource::hint`) и, с фичей `knowledge`, от семантического
/// слоя. Собирается один раз на пару (строка, токен), показывается
/// через `cfg.tooltip_delay`, прячется при нажатии кнопки/клавиши.
fn show_tooltip(
    ui: &mut Ui,
    id: Id,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    theme: &ListingTheme,
    state: &mut ListingState,
    events: &ListingEvents,
) {
    let any_input = ui.input(|i| i.pointer.any_down() || !i.keys_down.is_empty());
    if !cfg.tooltips || state.overlay_open() || state.drag_anchor.is_some() || any_input {
        state.hover_track = None;
        return;
    }
    let Some((line, tr)) = events.hovered_token else {
        state.hover_track = None;
        return;
    };
    let now = ui.input(|i| i.time);
    let since = match state.hover_track {
        Some((l, t, s)) if l == line && t == tr => s,
        _ => {
            state.hover_track = Some((line, tr, now));
            now
        }
    };
    let delay = f64::from(cfg.tooltip_delay);
    let elapsed = now - since;
    if elapsed < delay {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(delay - elapsed));
        return;
    }
    if state.hint_for != Some((line, tr)) {
        state.hint_for = Some((line, tr));
        let Some(k) = state.cache.slot(line) else {
            return;
        };
        let cache = &state.cache;
        let hint = &mut state.hint_buf;
        hint.clear();
        let l = &cache.lines[k];
        let ctx = LineContext {
            index: line,
            prev: k.checked_sub(1).map(|p| &cache.lines[p]),
            line: l,
            next: cache.lines.get(k + 1),
            token: cache.codes[k].token(l, tr),
        };
        source.hint(&ctx, hint);
        #[cfg(feature = "knowledge")]
        if let Some(kn) = &cfg.knowledge {
            kn.hint(&ctx, hint);
        }
    }
    if state.hint_buf.is_empty() {
        return;
    }
    let hint = &state.hint_buf;
    egui::Tooltip::always_open(
        ui.ctx().clone(),
        ui.layer_id(),
        id.with("hint"),
        egui::PopupAnchor::Pointer,
    )
    .show(|ui| {
        ui.set_max_width(460.0);
        ui.spacing_mut().item_spacing.y = 3.0;
        for l in &hint.lines {
            match l.kind {
                HintKind::Title => {
                    ui.label(
                        egui::RichText::new(&l.text)
                            .strong()
                            .monospace()
                            .color(theme.fg),
                    );
                }
                HintKind::Text => {
                    ui.label(&l.text);
                }
                HintKind::Dim => {
                    ui.weak(&l.text);
                }
                HintKind::Warning => {
                    ui.colored_label(theme.tag_warning, format!("⚠ {}", l.text));
                }
            }
        }
    });
}

fn draw_progress(
    painter: &egui::Painter,
    g: &Geometry,
    theme: &ListingTheme,
    done: u64,
    total: u64,
) {
    let frac = if total == 0 {
        0.0
    } else {
        (done as f64 / total as f64).clamp(0.0, 1.0) as f32
    };
    let track = Rect::from_min_max(
        Pos2::new(g.body.left(), g.body.bottom() - PROGRESS_H),
        g.body.right_bottom(),
    );
    painter.rect_filled(
        track,
        CornerRadius::ZERO,
        blend(theme.bg, Color32::from_white_alpha(20)),
    );
    let fill = Rect::from_min_max(
        track.left_top(),
        Pos2::new(track.left() + track.width() * frac, track.bottom()),
    );
    painter.rect_filled(fill, CornerRadius::ZERO, theme.progress);
}

// ─── Утилиты ──────────────────────────────────────────────────────────

pub(crate) fn blend(base: Color32, over: Color32) -> Color32 {
    if over.a() == 0 {
        return base;
    }
    let a = over.a() as f32 / 255.0;
    let inv = 1.0 - a;
    let mix = |b: u8, o: u8| ((b as f32 * inv) + (o as f32 * a)).round() as u8;
    Color32::from_rgba_premultiplied(
        mix(base.r(), over.r()),
        mix(base.g(), over.g()),
        mix(base.b(), over.b()),
        255,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::LineBuilder;

    #[test]
    fn dim_moves_every_section_towards_background() {
        // Приглушение — не «другой цвет для всей строки», а смешение
        // каждой секции с фоном: раскраска токенов сохраняется.
        let theme = ListingTheme::default();
        let cfg = ListingConfig::default();
        let font = theme.font(12.0);
        let colors = |dim: bool| -> Vec<Color32> {
            let mut line = Line::default();
            {
                let mut b = LineBuilder::new(&mut line);
                b.mnemonic("mov").register("rax").punct(", ").immediate("1");
                if dim {
                    b.dim();
                }
            }
            let mut code = CodeText::default();
            crate::compose::compose_code(&line, &cfg, &mut code);
            code_layout_job(&code, &line, &font, &theme, None)
                .sections
                .iter()
                .map(|s| s.format.color)
                .collect()
        };
        let bright = colors(false);
        let dim = colors(true);
        assert!(bright.len() > 2);
        assert_eq!(bright.len(), dim.len(), "секции те же");
        let dist = |c: Color32| {
            let d = |a: u8, b: u8| (f32::from(a) - f32::from(b)).abs();
            d(c.r(), theme.bg.r()) + d(c.g(), theme.bg.g()) + d(c.b(), theme.bg.b())
        };
        for (b, d) in bright.iter().zip(&dim) {
            assert!(
                dist(*d) <= dist(*b) + 0.5,
                "секция приглушена: {b:?} → {d:?}"
            );
        }
        let sum_b: f32 = bright.iter().copied().map(dist).sum();
        let sum_d: f32 = dim.iter().copied().map(dist).sum();
        assert!(sum_d < sum_b * 0.8, "в сумме заметно ближе к фону");
        // Разные секции остаются разными — не схлопнулись в один цвет.
        assert!(
            dim.iter().collect::<std::collections::HashSet<_>>().len() > 1,
            "раскраска токенов сохранилась"
        );
    }
}
