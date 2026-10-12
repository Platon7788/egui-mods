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
use crate::state::{LineAnchor, ListingState, PendingGoto, SelRun};
use crate::theme::ListingTheme;
use crate::types::{HintKind, Line, LineContext, LineKind, LineMark, TagKind};
use crate::xref::assign_lanes_into;
use egui::epaint::Galley;
use egui::epaint::text::{LayoutJob, TextFormat};
use egui::{Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use egui_mods_core::clipper::VisibleRange;
use egui_mods_core::color::blend_opaque;
use egui_mods_core::sanitize::{clamp_or, finite_or, non_negative_or};
use egui_mods_core::text::{ink_center_y, zoomed_font_size};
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
/// `line * row_h`. При включённом — консультируются с префиксными суммами
/// [`crate::state::LineCache::row_spans`] на видимом окне (O(1) / O(log k)):
/// строка [`crate::LineKind::Comment`] может занимать несколько базовых
/// `row_h` подряд. Строки вне кэша ведут себя как span-1 (fallback),
/// стрелки xref с концами за клипом приемлемо теряют пиксель-точность.
///
/// Якорь многострочной строки — её **первая** visual-строка: там центр
/// для текста колонок, гаттера, пилюли, тега, стрелок и хит-теста;
/// продолжение комментария идёт вниз с шагом `row_h`.
///
/// Вся Y-математика — относительно [`Geometry::origin`] (верхней строки
/// окна): аргумент `scroll_y` — смещение верха body от верха строки
/// `origin` в px (доля строки × `row_h`), а не от начала документа. В
/// координатах всего документа f32 на десятках миллионов строк
/// квантует Y шагом в десятки–сотни px, и строки ложились группами на
/// один Y (VECTRE-FEEDBACK 2026-09-24). Так на экране только малые числа
/// при любой длине документа.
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
    /// Верхняя строка окна — начало отсчёта Y (см. докстринг типа).
    /// Выставляется, когда известна прокрутка кадра; до того — 0.
    pub origin: usize,
    /// Гарнитуры, зарегистрированные в шрифтах egui на этот кадр: токен с
    /// неизвестной `FontFamily::Name` рисуется основной (иначе паника epaint).
    pub families: Vec<egui::FontFamily>,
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
    /// окна до `line` (префиксная сумма, O(1)). Для строк ВЫШЕ кэша —
    /// линейный fallback, НИЖЕ — линейный с учётом всех лишних строк
    /// кэша; на клипе это невидимо.
    #[inline]
    pub fn row_y(&self, scroll_y: f32, line: usize, cache: &crate::state::LineCache) -> f32 {
        // Знаковая разность в целых: точна при любой длине документа.
        // Далёкие строки (концы стрелок за клипом) получают большой, но
        // невидимый Y.
        let rel = if line >= self.origin {
            (line - self.origin) as f32
        } else {
            -((self.origin - line) as f32)
        };
        let base = self.body.top() + rel * self.row_h - scroll_y;
        base + cache.extra_rows_before(line) as f32 * self.row_h
    }

    /// Центр по Y первой visual-строки `line` — общий якорь текста,
    /// гаттера, стрелок и хит-теста.
    #[inline]
    pub fn anchor_y(&self, scroll_y: f32, line: usize, cache: &crate::state::LineCache) -> f32 {
        self.row_y(scroll_y, line, cache) + self.row_h * 0.5
    }

    /// Индекс логической строки под координатой `y` (без проверки на `n`).
    ///
    /// При wrapping ищет по префиксным суммам кэша (O(log k)) — клик по
    /// любой visual-строке wrapped-комментария попадает в его логическую
    /// строку.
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
        if rel < 0.0 || self.row_h <= 0.0 {
            return None;
        }
        // Visual-строка документа в линейной модели (от `origin` — в малых
        // числах, см. докстринг типа).
        let v = self
            .origin
            .saturating_add((rel / self.row_h).floor() as usize);
        let first = cache.first;
        let Some(vr) = v.checked_sub(first) else {
            // Выше кэша — линейно.
            return Some(v);
        };
        let len = cache.row_spans.len();
        // Visual-строка, с которой начинается слот k: k + лишние до него.
        let top_of = |k: usize| k + cache.row_extra.get(k).copied().unwrap_or(0) as usize;
        // Последний слот k ∈ [0, len], начинающийся не ниже vr: бинарный
        // поиск по монотонной `top_of` (top_of(0) = 0 ≤ vr всегда).
        let (mut lo, mut hi) = (0usize, len + 1);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if top_of(mid) <= vr {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let k = lo.saturating_sub(1);
        if k < len {
            Some(first + k)
        } else {
            // За пределами кэша — как обычные строки того же row_h.
            Some(first + len + (vr - top_of(len)))
        }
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

    /// Прямоугольник только первой visual-строки `line` (высота `row_h`) —
    /// для однострочных overlay (редактор).
    #[inline]
    pub fn first_row_rect(
        &self,
        scroll_y: f32,
        line: usize,
        cache: &crate::state::LineCache,
    ) -> Rect {
        let y0 = self.row_y(scroll_y, line, cache);
        Rect::from_min_max(
            Pos2::new(self.body.left(), y0),
            Pos2::new(self.body.right(), y0 + self.row_h),
        )
    }
}

/// Размер шрифта по умолчанию, если в конфиге/состоянии не число.
const FONT_FALLBACK: f32 = 13.0;

/// Эффективный размер шрифта: пользовательский (Ctrl+wheel) приоритетнее
/// конфига; NaN/∞ не проходят (`f32::clamp` пропускает NaN насквозь —
/// дальше NaN-геометрия и пустой кадр).
fn effective_font_size(state: &ListingState, cfg: &ListingConfig) -> f32 {
    let f = state
        .font_size
        .map_or(cfg.font_size, |f| finite_or(f, cfg.font_size));
    clamp_or(f, FONT_MIN, FONT_MAX, FONT_FALLBACK)
}

/// Замыкание хоста для пунктов во встроенном контекстном меню: рисует свои
/// виджеты после встроенных (через разделитель) и возвращает id действия,
/// когда пункт нажат. Вызывается каждый кадр, пока меню открыто.
pub type ExtraMenu<'a> = dyn FnMut(&mut Ui, &crate::state::ContextInfo) -> Option<u64> + 'a;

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
    listing_impl(ui, id, source, cfg, theme, keymap, state, None)
}

/// [`listing`] с пунктами приложения во встроенном контекстном меню
/// (`ListingConfig::context_menu`). `extra_menu` рисует свои пункты после
/// встроенных; возвращённый id выставляется в
/// [`ListingEvents::context_action`] вместе с [`crate::ContextInfo`], меню
/// закрывается. Замыкание не хранится в конфиге, поэтому `ListingConfig`
/// остаётся `Clone + 'static` без параметра времени жизни.
#[allow(clippy::too_many_arguments)]
pub fn listing_with_menu(
    ui: &mut Ui,
    id: Id,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    theme: &ListingTheme,
    keymap: &KeyMap,
    state: &mut ListingState,
    extra_menu: &mut ExtraMenu<'_>,
) -> ListingEvents {
    listing_impl(ui, id, source, cfg, theme, keymap, state, Some(extra_menu))
}

#[allow(clippy::too_many_arguments)]
fn listing_impl(
    ui: &mut Ui,
    id: Id,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    theme: &ListingTheme,
    keymap: &KeyMap,
    state: &mut ListingState,
    extra_menu: Option<&mut ExtraMenu<'_>>,
) -> ListingEvents {
    let mut events = ListingEvents::default();
    state.mark_palette = theme.mark_palette.map(|(_, color)| color);
    // Проверка до ранних возвратов: закрытый/заменённый popup и новая
    // версия источника должны отзывать capability даже без видимого body.
    state.validate_xrefs_source(source);
    // Публичные метаданные проверяем до переноса индекса: чужой контекст
    // не должен получить идентичность штатной сессии при version bump.
    if state.editing.is_none() {
        state.edit_origin = None;
    } else if let Err(reason) = crate::edit::validate_edit_origin(state) {
        crate::edit::interrupt_edit(state, &mut events, reason);
    }
    let normalized_cfg = cfg.normalized();
    let cfg = &normalized_cfg;
    crate::bulk::capture_char_selection(source, cfg, state);
    if let Some(interval) = cfg.source_poll_interval {
        // egui вычитает predicted_dt из delayed repaint. Компенсируем
        // его тем же преобразованием, чтобы даже минимум не стал loop.
        let predicted = ui
            .input(|i| std::time::Duration::try_from_secs_f32(i.predicted_dt).unwrap_or_default());
        ui.ctx()
            .request_repaint_after(interval.saturating_add(predicted));
    }
    crate::bulk::drain_events(state, &mut events);
    state.history.set_capacity(cfg.history_cap);
    crate::input::clear_disabled_selection(state, cfg.selection, &mut events);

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

    // Публичная прокрутка должна быть конечной до любой геометрии и ввода.
    state.scroll_x = non_negative_or(state.scroll_x, 0.0);

    // ── (1) Шрифт и геометрия. ──────────────────────────────────────────
    // Масштаб применяем ДО расчёта геометрии, чтобы кадр был согласован.
    if cfg.font_zoom && ui.rect_contains_pointer(outer_rect) {
        let z = ui.input(|i| i.zoom_delta());
        let cur = effective_font_size(state, cfg);
        if let Some(next) = zoomed_font_size(cur, z, FONT_MIN, FONT_MAX) {
            state.font_size = Some(next);
        }
    }
    let font_size = effective_font_size(state, cfg);
    let font = theme.font(font_size);
    // Пересоздание атласа глифов epaint делает UV кэшированных галлей
    // чужими — сбрасываем кэши по зонду. До геометрии: метрики шрифта
    // кэшируются с отпечатком атласа (смена шрифтов пересоздаёт атлас).
    let atlas = egui_mods_core::atlas_probe(&painter, &font);
    if state.atlas_fp != atlas {
        state.atlas_fp = atlas;
        state.cache.invalidate_galleys();
        if let Some(s) = state.sticky_scratch.as_mut() {
            s.keys = [0; 3];
        }
        state.aux.pills.clear();
        state.aux.glyphs.clear();
        state.metrics = None;
    }
    // Ожидающий `select_addresses` в ногу с выделением: перенос и отбраковка
    // ниже (наши, не пользовательские правки) его не отменяют.
    let pending_in_sync = crate::addr_select::pending_in_sync(state);
    // ── (2) Смена версии источника: перенос курсора/прокрутки по адресам.
    let ver = source.version();
    if state.seen_version != Some(ver) {
        state.cache.advance_version(source, cfg, ver, n);
        state.semantic_gen = state.semantic_gen.wrapping_add(1);
        if state.seen_version.is_some() {
            crate::bulk::invalidate_char_selection(state);
            on_version_bump(source, state, n, &mut events);
        }
        state.seen_version = Some(ver);
        // advance_version оставляет только проверенные неизменные строки
        // по прежним индексам; остальные недоступны до пересборки.
        if let Some(s) = state.sticky_scratch.as_mut() {
            s.keys = [0; 3];
        }
        // Подсказка собрана по строке прежней версии.
        state.hint_for = None;
    }
    let mut g = compute_geometry(ui, &painter, outer_rect, cfg, state, n, font, font_size);
    // Семантический слой (`knowledge`: язык, ABI, подробность) поменялся —
    // теги и подсказка пересчитываются.
    if semantic_changed(cfg, state) {
        state.semantic_gen = state.semantic_gen.wrapping_add(1);
        state.hint_for = None;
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
    if pending_in_sync {
        crate::addr_select::resync_pending(state);
    }
    if state.char_sel.is_some_and(|s| s.line >= n) {
        state.char_sel = None;
    }
    if state.editing.as_ref().is_some_and(|e| e.line >= n) {
        crate::edit::interrupt_edit(
            state,
            &mut events,
            crate::events::EditInterruptionReason::TargetMissing,
        );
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
                // Переход по адресу — курсор на этом адресе (как `follow`),
                // а не на адресе строки, найденной по нему.
                let addr = match p {
                    PendingGoto::Address(a) => Some(a),
                    PendingGoto::Line(_) => line_address(source, l, state),
                };
                crate::input::navigate_to_line(
                    state,
                    l,
                    addr,
                    g.rows_fitting,
                    push,
                    cfg.selection,
                    &mut events,
                );
                events.navigated = addr;
                events.cursor_moved = Some(l);
            }
            None => {
                if let PendingGoto::Address(a) = p {
                    events.follow_failed = Some(crate::types::LinkTarget::Address(a));
                }
            }
        }
    }

    // ── (3б) Выделение по адресам (`select_addresses`). ─────────────────
    crate::addr_select::apply_pending(source, cfg, state, &mut events);

    // ── (4) Колесо: вертикаль — по строкам, Shift+wheel (egui отдаёт как
    //       `smooth_scroll_delta.x`) — горизонталь код-части. Работает и над
    //       полосой прокрутки, а не только над строками.
    let outer_hovered = ui.rect_contains_pointer(outer_rect);
    let mut wheel_rows = 0.0;
    if outer_hovered && !state.overlay_open_blocking_scroll() {
        let d = ui.input(|i| i.smooth_scroll_delta);
        if d.y.abs() > 0.0 {
            wheel_rows = -f64::from(d.y / g.row_h);
        }
        if cfg.horizontal_scroll && d.x.abs() > 0.0 {
            state.scroll_x -= d.x;
        }
    }

    // ── (5) Диапазон. ───────────────────────────────────────────────────
    let mut max_scroll_row = max_scroll_row(source, cfg, &g, state, n, ver);
    if max_scroll_row > 0.0 && !g.need_bar {
        update_scrollbar_space(&mut g, outer_rect, true);
        max_scroll_row = self::max_scroll_row(source, cfg, &g, state, n, ver);
    }
    let auto_bottom = cfg.auto_scroll_on_append && state.at_bottom && n > state.last_line_count;
    if auto_bottom {
        state.scroll_row = max_scroll_row;
    }
    let scroll_baseline = finite_or(state.scroll_row, 0.0);
    let navigation = state.navigation_viewport.take();
    let (mut scroll_y, mut range) = scroll_viewport(source, cfg, &mut g, state, n, max_scroll_row);
    state.at_bottom = state.scroll_row >= max_scroll_row;
    state.last_line_count = n;

    // ── (6) Кэш строк + галлеи. ─────────────────────────────────────────
    update_stripe_base(state, range.first);
    state.cache.rebuild_trusted(
        source,
        range.first..range.last,
        cfg,
        ver,
        g.code_width_chars,
    );
    compute_stripes(state);
    let fingerprint = galley_fingerprint(theme, g.font.size, g.row_h, cfg);
    let aux_key = fingerprint ^ state.atlas_fp.rotate_left(17);
    if state.aux.key != aux_key {
        state.aux.key = aux_key;
        state.aux.pills.clear();
        state.aux.glyphs.clear();
    }
    // Колонки, wrap, точный хвост и origin согласуются до рисования/hit-test.
    let mut stable = false;
    for _ in 0..4 {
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
        build_address_galleys(&painter, &g, theme, state, fingerprint);
        let width = g.code_width_chars;
        finalize_address_columns(&mut g, state);
        if cfg.wrap_comments && width != g.code_width_chars {
            state.cache.rebuild_trusted(
                source,
                range.first..range.last,
                cfg,
                ver,
                g.code_width_chars,
            );
        }
        max_scroll_row = self::max_scroll_row(source, cfg, &g, state, n, ver);
        // При wrap место под полосу резервируется монотонно в этом кадре:
        // исчезновение полосы могло бы снова поменять wrap и вернуть её.
        if max_scroll_row > 0.0 && !g.need_bar {
            update_scrollbar_space(&mut g, outer_rect, true);
            state.cache.rebuild_trusted(
                source,
                range.first..range.last,
                cfg,
                ver,
                g.code_width_chars,
            );
            continue;
        }
        apply_frame_scroll(
            source,
            cfg,
            state,
            n,
            &g,
            max_scroll_row,
            scroll_baseline,
            navigation,
            auto_bottom,
            wheel_rows,
        );
        let (next_y, next_range) = scroll_viewport(source, cfg, &mut g, state, n, max_scroll_row);
        scroll_y = next_y;
        if next_range.first == range.first && next_range.last == range.last {
            stable = true;
            break;
        }
        update_stripe_base(state, next_range.first);
        range = next_range;
        state.cache.rebuild_trusted(
            source,
            range.first..range.last,
            cfg,
            ver,
            g.code_width_chars,
        );
    }
    if !stable {
        update_scrollbar_space(&mut g, outer_rect, true);
        // Ограниченный fallback: более узкий перенос остаётся корректным,
        // не зависит от новых сегментов и не теряет логический текст.
        // Возможен лишь один переход 4 → 0 при отсутствии места под код.
        let mut width = if g.code_width_chars >= 4 { 4 } else { 0 };
        for _ in 0..2 {
            g.code_width_chars = width;
            state
                .cache
                .rebuild_trusted(source, range.first..range.last, cfg, ver, width);
            max_scroll_row = self::max_scroll_row(source, cfg, &g, state, n, ver);
            apply_frame_scroll(
                source,
                cfg,
                state,
                n,
                &g,
                max_scroll_row,
                scroll_baseline,
                navigation,
                auto_bottom,
                wheel_rows,
            );
            let (next_y, next_range) =
                scroll_viewport(source, cfg, &mut g, state, n, max_scroll_row);
            scroll_y = next_y;
            update_stripe_base(state, next_range.first);
            range = next_range;
            state
                .cache
                .rebuild_trusted(source, range.first..range.last, cfg, ver, width);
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
            build_address_galleys(&painter, &g, theme, state, fingerprint);
            finalize_address_columns(&mut g, state);
            let next_width = width.min(if g.code_width_chars >= 4 { 4 } else { 0 });
            g.code_width_chars = width;
            if next_width == width {
                break;
            }
            width = next_width;
        }
    }
    compute_stripes(state);
    state.at_bottom = state.scroll_row >= max_scroll_row;
    build_galleys(&painter, &g, cfg, theme, state, fingerprint);
    if cfg.line_tags {
        compute_tags(source, cfg, state);
        build_tag_galleys(&painter, &g, theme, state, fingerprint);
    }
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

    // `ListingState::open_xrefs`: кэш кадра уже построен, строка адреса
    // (после возможного goto в этом же кадре) доступна для заголовка.
    if let Some(addr) = state.pending_open_xrefs.take() {
        crate::input::open_xrefs_requested(addr, source, cfg, state, &mut events);
    }

    // ── (7) Стрелки. ────────────────────────────────────────────────────
    state.arrows.clear();
    if range.first < range.last {
        // Окно адресов — из уже построенного кэша строк, лишних вызовов
        // источника нет.
        let bounds =
            state
                .cache
                .lines
                .iter()
                .filter_map(|l| l.address)
                .fold(None, |bounds, address| match bounds {
                    None => Some((address, address)),
                    Some((lo, hi)) => Some((lo.min(address), hi.max(address))),
                });
        let window = crate::types::VisibleLines {
            lines: range.first..range.last,
            addresses: bounds.map(|(lo, hi)| lo..=hi),
        };
        source.line_arrows(&window, &mut state.arrows);
    }
    update_arrow_lanes(state, cfg.arrow_lanes);

    // ── (8) Фокус + ввод мышью. ─────────────────────────────────────────
    let body_hovered = ui.rect_contains_pointer(g.body);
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
    crate::bulk::remap_char_selection(state);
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

    crate::bulk::capture_char_selection(source, cfg, state);

    // ── (9) Отрисовка строк. ────────────────────────────────────────────
    let body_painter = painter.with_clip_rect(g.body);
    let row_painter = body_painter.with_clip_rect(g.rows_rect());
    let active_highlight = state
        .highlight
        .locked
        .map(|key| (key, theme.highlight_locked))
        .or_else(|| state.highlight.hover.map(|key| (key, theme.highlight)));
    // Заголовок функции и её первая инструкция делят адрес — пилюлю
    // маркера показываем один раз, на первой реально видимой pill адреса.
    state.pill_addresses.clear();
    let mut annotation_hover = None;
    for k in 0..state.cache.len() {
        let line_idx = state.cache.first + k;
        let row = g.row_rect(scroll_y, line_idx, &state.cache);
        if !row.intersect(row_painter.clip_rect()).is_positive() {
            continue;
        }
        let mark = if cfg.show_gutter_marks {
            source.line_mark(line_idx)
        } else {
            None
        };
        let addr = state.cache.lines[k].address;
        let user_mark = addr.and_then(|a| state.marks.get(a)).cloned();
        let show_pill =
            user_mark.is_some() && addr.is_some_and(|a| !state.pill_addresses.contains(&a));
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
            span_rows: &mut state.cache.span_rows[k],
            code: state.cache.galleys[k].as_ref(),
            addr: state.cache.addr_galleys[k].as_ref(),
            bytes: state.cache.bytes_galleys[k].as_ref(),
            tag: state.cache.tag_galleys.get(k).and_then(|g| g.as_ref()),
        };
        crate::accessibility::publish_row(
            ui.ctx(),
            id.with(("a11y-row", line_idx)),
            row.intersect(g.rows_rect()).intersect(ui.clip_rect()),
            line_idx,
            line,
            code,
            &flags,
        );
        let annotations = paint_row(
            &row_painter,
            &g,
            theme,
            row,
            line,
            code,
            galleys,
            flags,
            active_highlight,
            char_sel,
            &mut state.aux,
        );
        // Закрытая sticky или не поместившаяся pill не занимает адрес:
        // следующая реально видимая строка того же адреса ещё имеет шанс.
        if annotations.pill.is_some()
            && let Some(address) = addr
        {
            state.pill_addresses.insert(address);
        }
        if hover_line == Some(line_idx)
            && let Some(pointer) = ui.input(|input| input.pointer.hover_pos())
        {
            let on_pill = annotations.pill.is_some_and(|rect| rect.contains(pointer));
            let on_mark_edge = pointer.x < row.left() + 3.0;
            if (on_pill || on_mark_edge)
                && let Some(mark) = addr.and_then(|a| state.marks.get(a))
                && !mark.label.is_empty()
            {
                annotation_hover = Some((line_idx, false, mark.label.clone()));
            } else if annotations.tag.is_some_and(|rect| rect.contains(pointer))
                && let Some(tag) = &state.cache.tags[k]
            {
                annotation_hover = Some((line_idx, true, tag.text.clone()));
            }
        }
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
            cfg,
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
            scroll_y,
        );
    }

    // `reveal_line`: показать строку, только если она вне окна. Курсор и
    // события не трогаем; после кадра нужен ещё один, чтобы показать сдвиг.
    if let Some(line) = state.pending_reveal.take()
        && line < n
        && crate::input::reveal_line_in_view(
            source,
            state,
            cfg,
            line,
            crate::input::View::of_frame(&g, max_scroll_row, scroll_y),
        )
    {
        ui.ctx().request_repaint();
    }

    // ── (12) Overlays: редактор, popups, контекстное меню. ──────────────
    crate::edit::show_editor(ui, id, &g, scroll_y, source, cfg, theme, state, &mut events);
    crate::popups::show_popups(ui, id, &g, source, cfg, theme, state, &mut events);
    if annotation_hover.is_some() {
        state.hover_track = None;
        show_annotation_tooltip(ui, id, cfg, theme, state, annotation_hover);
    } else {
        state.annotation_hover_track = None;
        show_tooltip(ui, id, source, cfg, theme, state, &events);
    }
    if cfg.context_menu {
        crate::popups::context_menu(
            ui,
            &base_resp,
            &g,
            source,
            cfg,
            theme,
            state,
            &mut events,
            extra_menu,
        );
    }
    crate::bulk::show_progress(ui, id, &g, theme, state);
    // Намерение отменить уже показанную работу имеет приоритет перед
    // последней порцией и публикацией результата этого кадра.
    crate::bulk::run(ui, source, cfg, state, &mut events);
    crate::bulk::drain_events(state, &mut events);

    // ── (13) Якоря позиции и выделения — для переноса при смене версии
    //       (источник ещё в той версии, в которой построены индексы).
    // Поздние writers (клавиатура, scrollbar, меню) уже выбрали новую
    // позицию; следующий append не должен отменить этот выбор.
    state.at_bottom = state.navigation_viewport.is_none() && state.scroll_row >= max_scroll_row;
    refresh_anchors(source, state, n, ver);
    if state.sel_snapshot_gen != Some(state.selection.generation()) {
        snapshot_selection(source, state);
    }

    crate::bulk::remap_char_selection(state);
    crate::bulk::capture_char_selection(source, cfg, state);
    events
}

/// Якорь строки `line` в текущей версии источника: адрес самой строки,
/// а без него — ближайшей строки с адресом (сначала выше, потом ниже по
/// кэшу окна), плюс смещение от строки, которую источник возвращает по
/// этому адресу. Строка вне кэша строится в probe-скретч (одна).
pub(crate) fn line_anchor(
    source: &dyn ListingSource,
    state: &mut ListingState,
    line: usize,
) -> Option<LineAnchor> {
    let addr = match state.cache.slot(line) {
        Some(k) => {
            let ls = &state.cache.lines;
            ls[..=k]
                .iter()
                .rev()
                .chain(&ls[k + 1..])
                .find_map(|l| l.address)
        }
        None => line_address(source, line, state),
    }?;
    anchor_for(source, addr, line)
}

/// Якорь строки `line` по известному адресу `addr`.
fn anchor_for(source: &dyn ListingSource, addr: u64, line: usize) -> Option<LineAnchor> {
    let base = source.find_by_address(addr)?;
    Some(LineAnchor {
        addr,
        // Непредставимое смещение нельзя превращать в другой signed offset.
        // Без адресного якоря caller использует обычное ограничение индекса.
        offset: isize::try_from(line as i128 - base as i128).ok()?,
    })
}

/// Снять якоря курсора, редактора и верхней строки окна. Каждый
/// пересчитывается, только если сменился его предмет или версия: в
/// статичном кадре — ни одного обращения к источнику.
fn refresh_anchors(source: &dyn ListingSource, state: &mut ListingState, n: usize, ver: u64) {
    let fresh = state.anchors.version == Some(ver);
    if !fresh {
        state.anchors = crate::state::Anchors {
            version: Some(ver),
            ..Default::default()
        };
    }
    // Курсор: по его адресу, а без адреса — по ближайшей строке с ним.
    match state.cursor {
        Some(c) if state.anchors.cursor.map(|(ac, _)| ac) != Some(c) => {
            let a = match c.address {
                Some(addr) => anchor_for(source, addr, c.line),
                None => None,
            }
            .or_else(|| line_anchor(source, state, c.line));
            state.anchors.cursor = a.map(|a| (c, a));
        }
        Some(_) => {}
        None => state.anchors.cursor = None,
    }
    // Редактор: по адресу строки (без адреса — переносится по индексу).
    match state.editing.as_ref().map(|e| (e.line, e.address)) {
        Some((line, addr)) => {
            let session = state.edit_session;
            if state
                .anchors
                .editor
                .is_none_or(|(s, l, _)| s != session || l != line)
            {
                state.anchors.editor = addr
                    .and_then(|a| anchor_for(source, a, line))
                    .map(|a| (session, line, a));
            }
        }
        None => state.anchors.editor = None,
    }
    // Прокрутка: строка, которая будет верхней в следующем кадре.
    if n == 0 {
        state.anchors.top = None;
        state.top_address = None;
        return;
    }
    let top_f = state.scroll_row.floor();
    let top = (top_f.max(0.0) as usize).min(n - 1);
    state.anchors.top_delta = state.scroll_row - top as f64;
    if state.anchors.top.map(|(l, _)| l) != Some(top) {
        state.anchors.top = line_anchor(source, state, top).map(|a| (top, a));
    }
    state.top_address = state.anchors.top.map(|(_, a)| a.addr);
}

/// Снять отрезки выделения с якорями концов. Вызывается лишь при
/// изменении состава выделения. Непрерывное выделение (drag, Shift,
/// Ctrl+A) — один отрезок; обход снимка — O(k) по числу отрезков;
/// источник строит не больше двух строк на отрезок (а не каждую
/// выделенную, как раньше: Ctrl+A на 200k строк — 200k `build_line`).
fn snapshot_selection(source: &dyn ListingSource, state: &mut ListingState) {
    state.sel_snapshot_gen = Some(state.selection.generation());
    let mut runs = std::mem::take(&mut state.sel_runs);
    runs.clear();
    for range in state.selection.ranges() {
        if !range.is_empty() {
            runs.push(SelRun {
                lo: range.start,
                hi: range.end - 1,
                lo_anchor: None,
                hi_anchor: None,
            });
        }
    }
    for r in &mut runs {
        r.lo_anchor = line_anchor(source, state, r.lo);
        r.hi_anchor = if r.hi == r.lo {
            r.lo_anchor
        } else {
            line_anchor(source, state, r.hi)
        };
    }
    state.sel_runs = runs;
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
        theme.prefix,
        // Приглушение смешивает с фоном; теги кэшируются по этому же
        // отпечатку.
        theme.bg,
        theme.tag,
        theme.tag_boundary,
        theme.tag_warning,
    ] {
        c.to_array().hash(&mut h);
    }
    theme.dim_mix.to_bits().hash(&mut h);
    theme.font_family.hash(&mut h);
    theme.mnemonic_flow.to_array().hash(&mut h);
    h.finish()
}

/// Отпечаток для галлей с учётом высоты строки (шаг visual-строк
/// перенесённого комментария) и `knowledge` (раскраска мнемоник по
/// категории меняет цвета при том же тексте).
fn galley_fingerprint(
    theme: &ListingTheme,
    font_size: f32,
    row_h: f32,
    cfg: &ListingConfig,
) -> u64 {
    let base = theme_fingerprint(theme, font_size) ^ u64::from(row_h.to_bits()).rotate_left(29);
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

/// Ключ галлеи код-части: текст + всё, от чего зависит раскраска
/// токенов (класс, роль, явный цвет — один текст может токенизироваться
/// и раскрашиваться по-разному) + отпечаток. Без явного цвета в ключе
/// смена одного `Token::color` оставляла старую галлею (sticky header
/// переживает и смену версии).
pub(crate) fn code_content_key(code: &CodeText, line: &Line) -> u64 {
    #[cfg(test)]
    CONTENT_HASH_CALLS.with(|calls| calls.set(calls.get() + 1));
    if code.text.is_empty() {
        return 0;
    }
    use std::hash::{BuildHasher, Hash, Hasher};
    let mut h = foldhash::fast::FixedState::with_seed(0xC0DE).build_hasher();
    (line.kind as u8).hash(&mut h);
    line.dim.hash(&mut h);
    code.text.hash(&mut h);
    for sp in &code.spans {
        sp.start.hash(&mut h);
        sp.end.hash(&mut h);
        sp.byte_start.hash(&mut h);
        sp.byte_end.hash(&mut h);
        sp.token.hash(&mut h);
        if let Some(t) = code.token(line, sp.token) {
            (t.class as u8).hash(&mut h);
            t.editable.hash(&mut h);
            t.color.map(|c| c.to_array()).hash(&mut h);
            t.font_family.hash(&mut h);
        }
    }
    // 0 зарезервирован под «нет галлеи».
    h.finish().max(1)
}

pub(crate) fn text_content_key(text: &str) -> u64 {
    #[cfg(test)]
    CONTENT_HASH_CALLS.with(|calls| calls.set(calls.get() + 1));
    use std::hash::BuildHasher;
    if text.is_empty() {
        return 0;
    }
    foldhash::fast::FixedState::with_seed(0x7E47)
        .hash_one(text)
        .max(1)
}

/// Нулевое содержимое остается пустым при любом стиле.
fn styled_key(content: u64, fingerprint: u64) -> u64 {
    use std::hash::{BuildHasher, Hash, Hasher};
    if content == 0 {
        return 0;
    }
    let mut h = foldhash::fast::FixedState::with_seed(0x57A1).build_hasher();
    content.hash(&mut h);
    fingerprint.hash(&mut h);
    h.finish().max(1)
}

pub(crate) fn tag_content_key(tag: Option<&crate::types::LineTag>) -> u64 {
    #[cfg(test)]
    CONTENT_HASH_CALLS.with(|calls| calls.set(calls.get() + 1));
    use std::hash::{BuildHasher, Hash, Hasher};
    let Some(tag) = tag else {
        return 0;
    };
    let mut h = foldhash::fast::FixedState::with_seed(0xA6C).build_hasher();
    (tag.kind as u8).hash(&mut h);
    tag.text.hash(&mut h);
    h.finish().max(1)
}

#[cfg(test)]
thread_local! {
    static CONTENT_HASH_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn take_content_hash_calls() -> usize {
    CONTENT_HASH_CALLS.with(|calls| calls.replace(0))
}

// ─── Геометрия ────────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
fn compute_geometry(
    ui: &Ui,
    painter: &egui::Painter,
    outer: Rect,
    cfg: &ListingConfig,
    state: &mut ListingState,
    n: usize,
    font: FontId,
    font_size: f32,
) -> Geometry {
    let row_h = cfg.row_height(font_size);

    // Ширина символа и общий вертикальный сдвиг — по эталонной галлее, а
    // не по каждой строке: у mono-листинга одна базовая линия на все
    // колонки, иначе `0x1000` (без нижних выносных) и `sub_ppq` «прыгают».
    // Зонд раскладывается только при смене шрифта, DPI или атласа.
    let metrics_key = {
        use std::hash::{BuildHasher, Hash, Hasher};
        let mut h = foldhash::fast::FixedState::with_seed(0x3E7).build_hasher();
        font.size.to_bits().hash(&mut h);
        font.family.hash(&mut h);
        ui.ctx().pixels_per_point().to_bits().hash(&mut h);
        state.atlas_fp.hash(&mut h);
        h.finish()
    };
    let (char_w, text_dy) = match state.metrics {
        Some((k, w, dy)) if k == metrics_key => (w, dy),
        _ => {
            let probe = painter.layout_no_wrap("Xg".to_owned(), font.clone(), Color32::PLACEHOLDER);
            let m = (probe.rect.width() * 0.5, ink_center_y(&probe));
            state.metrics = Some((metrics_key, m.0, m.1));
            m
        }
    };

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
    let addr_chars = address_width_chars(0, cfg.addr_format, 0);
    if state.addr_fmt_seen != Some(cfg.addr_format) {
        // Смена формата — прежний максимум не про этот формат.
        state.addr_fmt_seen = Some(cfg.addr_format);
        state.addr_chars_hwm = 0;
        state.addr_width_hwm = 0.0;
    }
    if state.addr_metrics_seen != Some(metrics_key) {
        state.addr_metrics_seen = Some(metrics_key);
        state.addr_width_hwm = 0.0;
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
        (addr_chars as f32 * char_w).max(state.addr_width_hwm) + COL_PAD
    };
    let bytes_x = addr_x + addr_w;
    let bytes_w = if state.hide_bytes || cfg.bytes_max == 0 {
        0.0
    } else {
        bytes_width_chars(cfg.bytes_max) as f32 * char_w + COL_PAD * 2.0
    };
    let code_x = bytes_x + bytes_w;
    let rows_fitting = (body.height() / row_h).floor().max(0.0);
    // Полезная ширина code-области в моно-символах для wrap_comments:
    // от колонки кода до правого края body минус отступ `COL_PAD` (запас
    // на округление ширины глифов). Полоса прокрутки уже вне body.
    let code_width_px = (body.right() - code_x - COL_PAD).max(0.0);
    let code_width_chars = if char_w > 0.0 {
        (code_width_px / char_w).floor().max(0.0) as usize
    } else {
        0
    };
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
        origin: 0,
        families: painter.ctx().fonts(|f| f.families()),
    }
}

/// Источник стрелок опрашивается каждый кадр; только неизменная математическая
/// раскладка сохраняется. Цвет, направление и геометрия рисуются из свежих данных.
fn update_arrow_lanes(state: &mut ListingState, limit: usize) -> bool {
    let limit = limit.clamp(1, u8::MAX as usize);
    let same = state.packed_lane_limit == Some(limit)
        && state.packed_intervals.len() == state.arrows.len()
        && state
            .packed_intervals
            .iter()
            .zip(&state.arrows)
            .all(|(&(lo, hi), arrow)| (lo, hi) == (arrow.lo(), arrow.hi()));
    if same {
        return false;
    }
    assign_lanes_into(
        &state.arrows,
        limit,
        &mut state.lane_scratch,
        &mut state.lanes,
    );
    state.packed_intervals.clear();
    state
        .packed_intervals
        .extend(state.arrows.iter().map(|arrow| (arrow.lo(), arrow.hi())));
    state.packed_lane_limit = Some(limit);
    true
}

// ─── Version bump ─────────────────────────────────────────────────────

/// Смена версии источника: всё, что было по индексам, переразрешаем по
/// адресам — курсор, прокрутку, выделение, редактор. Так живой анализ
/// (version bump каждый кадр) не мешает работать с листингом.
///
/// Всё переносится по якорям ([`LineAnchor`]: адрес + смещение от строки,
/// которую источник возвращает по адресу), снятым в конце прошлого кадра:
/// курсор на заголовке функции, делящем адрес с первой инструкцией, не
/// сползает на неё, а верхняя строка без адреса не дёргает прокрутку.
fn on_version_bump(
    source: &dyn ListingSource,
    state: &mut ListingState,
    n: usize,
    events: &mut ListingEvents,
) {
    let old_cursor_line = state.cursor_line();
    // Якоря валидны, только если сняты в прошлой версии (виджет рисовался
    // каждый кадр) и предмет не менялся между кадрами (приложение могло
    // поставить курсор/прокрутку само).
    let anchors = state.anchors;
    let valid = anchors.version.is_some() && anchors.version == state.seen_version;
    // Курсор. Адрес исчез (функция удалена) — курсор снимаем, а не
    // оставляем на чужой строке.
    if let Some(c) = state.cursor {
        let anchor = anchors
            .cursor
            .filter(|(ac, _)| valid && *ac == c)
            .map(|(_, a)| a);
        state.cursor = match (anchor, c.address) {
            (Some(a), _) => a
                .resolve(source, n)
                .map(|line| crate::state::Cursor { line, ..c })
                .or_else(|| (c.address.is_none() && c.line < n).then_some(c)),
            (None, Some(a)) => source
                .find_by_address(a)
                .filter(|&l| l < n)
                .map(|line| crate::state::Cursor { line, ..c }),
            (None, None) => (c.line < n).then_some(c),
        };
    }
    if let Some(l) = state.cursor_line()
        && Some(l) != old_cursor_line
    {
        events.cursor_moved = Some(l);
    }
    if let Some((target, offset)) = state.navigation_viewport {
        state.navigation_viewport = if Some(target) == old_cursor_line {
            state.cursor_line().map(|line| (line, offset))
        } else {
            None
        };
    }
    // Прокрутка — по якорю верхней строки, с сохранением доли строки.
    if valid
        && let Some((_, a)) = anchors.top
        && let Some(l) = a.resolve(source, n)
    {
        state.scroll_row = (l as f64 + anchors.top_delta).max(0.0);
    }
    // Выделение — из снимка отрезков. Снимок устарел (приложение меняло
    // выделение между кадрами) — индексы как есть.
    if state.sel_snapshot_gen == Some(state.selection.generation()) {
        let runs = std::mem::take(&mut state.sel_runs);
        let mut moved = false;
        let mut ranges = std::mem::take(&mut state.sel_remap_ranges);
        ranges.clear();
        for r in &runs {
            let lo = r.lo_anchor.and_then(|a| a.resolve(source, n));
            let hi = r.hi_anchor.and_then(|a| a.resolve(source, n));
            let range = match (lo, hi) {
                (Some(a), Some(b)) => (a.min(b), a.max(b)),
                (Some(a), None) | (None, Some(a)) => (a, a),
                (None, None) => {
                    moved = true;
                    continue;
                }
            };
            moved |= range != (r.lo, r.hi);
            ranges.push(range);
        }
        // Ничего не сдвинулось (live-анализ без вставок) — множество не
        // пересобираем: live-анализ без вставок не меняет поколение множества.
        if moved {
            events.selection_changed |= state
                .selection
                .replace_ranges(ranges.iter().map(|&(a, b)| a..b.saturating_add(1)));
        }
        state.sel_runs = runs;
        ranges.clear();
        state.sel_remap_ranges = ranges;
    }
    if let Some(c) = state.cursor {
        state.selection.set_anchor(Some(c.line));
    }
    // Снимок — заново под новую версию (дёшево: по две строки на отрезок).
    state.sel_snapshot_gen = None;
    // Char-selection ездит вместе с курсором, если была на его строке.
    state.char_sel = match (state.char_sel, old_cursor_line, state.cursor_line()) {
        (Some(cs), Some(old), Some(new)) if cs.line == old => {
            Some(crate::state::CharSelection { line: new, ..cs })
        }
        _ => None,
    };
    // Редактор — по якорю строки; адрес исчез — отмена.
    if let Some(ed) = state.editing.as_mut() {
        let anchor = anchors
            .editor
            .filter(|&(s, l, _)| valid && s == state.edit_session && l == ed.line)
            .map(|(_, _, a)| a);
        let line = match (anchor, ed.address) {
            (Some(a), _) => a.resolve(source, n),
            (None, Some(a)) => source.find_by_address(a).filter(|&l| l < n),
            (None, None) => (ed.line < n).then_some(ed.line),
        };
        match line {
            Some(l) => {
                ed.line = l;
                if let Some(origin) = state.edit_origin.as_mut() {
                    origin.tracked_line = l;
                }
            }
            None => crate::edit::interrupt_edit(
                state,
                events,
                crate::events::EditInterruptionReason::TargetMissing,
            ),
        }
    }
    state.drag_anchor = None;
    state.drag_lines = false;
    state.stripe_base = false;
}

/// Изменился ли семантический конфиг (`knowledge`) с прошлого кадра.
fn semantic_changed(cfg: &ListingConfig, state: &mut ListingState) -> bool {
    #[cfg(feature = "knowledge")]
    {
        let now = Some(cfg.knowledge);
        if state.knowledge_seen == now {
            return false;
        }
        let first = state.knowledge_seen.is_none();
        state.knowledge_seen = now;
        !first
    }
    #[cfg(not(feature = "knowledge"))]
    {
        let _ = (cfg, state);
        false
    }
}

/// Предел прокрутки: верхняя строка, при которой последняя строка
/// документа видна целиком. Без `wrap_comments` — `n - rows_fitting`.
/// С переносом хвост может занимать больше visual-строк, чем строк, —
/// линейный предел оставлял последние строки недостижимыми. Считается
/// обходом хвоста снизу (≤ `rows_fitting` строк) и кэшируется по версии,
/// раскладке и ширине.
fn max_scroll_row(
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    g: &Geometry,
    state: &mut ListingState,
    n: usize,
    ver: u64,
) -> f64 {
    let linear = (n as f64 - f64::from(g.rows_fitting)).max(0.0);
    if !cfg.wrap_comments || n == 0 {
        return linear;
    }
    let page = f64::from(g.body.height() / g.row_h).max(f64::EPSILON);
    let key = {
        use std::hash::{BuildHasher, Hash, Hasher};
        let mut h = foldhash::fast::FixedState::with_seed(0x7A11).build_hasher();
        ver.hash(&mut h);
        n.hash(&mut h);
        page.to_bits().hash(&mut h);
        g.code_width_chars.hash(&mut h);
        crate::state::layout_key(cfg).hash(&mut h);
        h.finish()
    };
    let t = match state.tail_fit {
        Some((k, t)) if k == key => t,
        _ => {
            let mut t = n;
            let mut remaining = page;
            while t > 0 {
                t -= 1;
                let span = f64::from(state.line_span(source, cfg, g.code_width_chars, t));
                if span >= remaining {
                    let position = t as f64 + (span - remaining) / span;
                    state.tail_fit = Some((key, position));
                    return position;
                }
                remaining -= span;
            }
            state.tail_fit = Some((key, 0.0));
            0.0
        }
    };
    t
}

/// Согласовать полосу и доступную code-ширину, не меняя адресные максимумы.
fn update_scrollbar_space(g: &mut Geometry, outer: Rect, need_bar: bool) {
    g.need_bar = need_bar;
    let width = if need_bar { SCROLLBAR_W } else { 0.0 };
    g.body.max.x = (outer.right() - width).max(outer.left());
    g.scroll = Rect::from_min_max(Pos2::new(g.body.right(), outer.top()), outer.right_bottom());
    g.code_width_chars = if g.char_w > 0.0 {
        ((g.body.right() - g.code_x - COL_PAD).max(0.0) / g.char_w).floor() as usize
    } else {
        0
    };
}

/// Применить ввод заново от исходной позиции после уточнения ширины и высот.
/// Повторная раскладка не должна повторно прибавлять движение.
#[allow(clippy::too_many_arguments)]
fn apply_frame_scroll(
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    n: usize,
    g: &Geometry,
    limit: f64,
    baseline: f64,
    navigation: Option<(usize, f64)>,
    auto_bottom: bool,
    wheel_rows: f64,
) {
    if let Some((line, offset)) = navigation.filter(|&(line, _)| line < n) {
        state.scroll_row = line as f64;
        // Ограничиваем visual-смещение высотой окна, чтобы цель перехода
        // оставалась видимой даже после смены высот строк.
        let offset = offset.min(f64::from(g.rows_fitting).max(1.0) - 1.0);
        let page = f64::from(g.body.height() / g.row_h);
        if page < 1.0 {
            // Высокая строка: показываем центр её первой visual row,
            // иначе переход поместил бы весь текст ниже маленького окна.
            let span = f64::from(state.line_span(source, cfg, g.code_width_chars, line));
            state.scroll_row += (1.0 - page) * 0.5 / span;
        } else {
            state.scroll_by_visual(source, cfg, g.code_width_chars, n, -offset, n as f64);
        }
    } else {
        state.scroll_row = if auto_bottom { limit } else { baseline };
    }
    if wheel_rows != 0.0 {
        state.scroll_by_visual(source, cfg, g.code_width_chars, n, wheel_rows, limit);
    }
}

/// Округление относится только к рисованию; raw-дробь накапливает smooth-ввод.
fn scroll_viewport(
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    g: &mut Geometry,
    state: &mut ListingState,
    n: usize,
    limit: f64,
) -> (f32, VisibleRange) {
    let position = finite_or(state.scroll_row, 0.0).clamp(0.0, limit);
    state.scroll_row = position;
    if n == 0 {
        state.scroll_row = 0.0;
        g.origin = 0;
        return (0.0, VisibleRange { first: 0, last: 0 });
    }
    let mut line = (position.floor() as usize).min(n - 1);
    let span = f64::from(state.line_span(source, cfg, g.code_width_chars, line));
    let mut offset = (position - line as f64) * span;
    // Точный конец и окно ниже одной строки важнее округления: иначе
    // последняя галлея обрезается или текст высокой строки недостижим.
    if cfg.snap_scroll && g.rows_fitting >= 1.0 && position < limit {
        offset = snapped_visual_offset(position, span);
        if line == limit.floor() as usize {
            offset = offset.min((limit - line as f64) * span);
        } else if offset >= span {
            line += 1;
            offset = 0.0;
        }
    }
    g.origin = line;
    // Малую локальную величину не кодируем обратно в большой индекс:
    // это повторно внесло бы погрешность хранения weighted coordinate.
    let scroll_y = (offset * f64::from(g.row_h)) as f32;
    let count = (g.body.height() / g.row_h).ceil().max(0.0) as usize;
    (
        scroll_y,
        VisibleRange {
            first: line,
            last: line.saturating_add(count.saturating_add(1)).min(n),
        },
    )
}

/// Округление half-up с допуском неопределенности weighted coordinate.
/// Допуск ограничен: экстремальные ULP × span требуют иной модели позиции.
fn snapped_visual_offset(position: f64, span: f64) -> f64 {
    let offset = position.fract() * span;
    let uncertainty =
        ((position.next_up() - position) * span + f64::EPSILON * offset.abs()).min(1e-3);
    (offset + uncertainty).round()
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

/// Собрать `LayoutJob` код-части: секция на токен, цвета — публичным
/// API [`crate::color`] (тем же, что у мостов вроде `egui-graph`).
///
/// Перенесённый комментарий (`wrap_comments`) — единственный текст с
/// `\n`: его visual-строки идут с шагом `row_h` (`line_height`), первая
/// стоит там же, где текст однострочной строки. У прочих строк переводы
/// строки не уважаются вовсе — однострочный слот не получит галлею на
/// две строки, даже если источник обошёл санитизацию билдера.
///
/// `known_families` — гарнитуры, известные шрифтам egui (`None` — все):
/// токен с другой `FontFamily` рисуется основной гарнитурой.
pub(crate) fn code_layout_job(
    code: &CodeText,
    line: &Line,
    font: &FontId,
    theme: &ListingTheme,
    cfg: &ListingConfig,
    row_h: f32,
    known_families: Option<&[egui::FontFamily]>,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let wrapped = code.is_wrapped();
    job.break_on_newline = wrapped;
    job.wrap.max_width = f32::INFINITY;
    let mut pos = 0usize;
    let base = TextFormat {
        font_id: font.clone(),
        color: crate::color::gap_color(line, theme),
        line_height: wrapped.then_some(row_h),
        ..Default::default()
    };
    for span in &code.spans {
        if span.byte_start > pos {
            job.append(&code.text[pos..span.byte_start], 0.0, base.clone());
        }
        let mut fmt = base.clone();
        fmt.color = crate::color::token_color(line, span.token, theme, cfg);
        if let Some(u) = crate::color::token_underline(line, span.token, theme) {
            fmt.underline = u;
        }
        // Незарегистрированная гарнитура паникует в epaint — тогда основная.
        if let Some(family) = crate::color::token_family(line, span.token)
            && known_families.is_none_or(|k| k.contains(family))
        {
            fmt.font_id = FontId::new(font.size, family.clone());
        }
        job.append(&code.text[span.byte_start..span.byte_end], 0.0, fmt);
        pos = span.byte_end;
    }
    if pos < code.text.len() {
        job.append(&code.text[pos..], 0.0, base);
    }
    job
}

/// Адресные галлеи нужны до окончательной раскладки остальных колонок.
fn build_address_galleys(
    painter: &egui::Painter,
    g: &Geometry,
    theme: &ListingTheme,
    state: &mut ListingState,
    fingerprint: u64,
) {
    for k in 0..state.cache.len() {
        let cache = &mut state.cache;
        let line = &cache.lines[k];
        let fp = if line.dim {
            fingerprint ^ 0x00D1_DEED_u64
        } else {
            fingerprint
        };
        let key = styled_key(cache.content_keys[k][1], fp);
        if key != cache.keys[k][1] {
            let c = crate::color::dim_color(theme.addr, line, theme);
            cache.addr_galleys[k] = (key != 0)
                .then(|| painter.layout_no_wrap(cache.addrs[k].clone(), g.font.clone(), c));
            cache.keys[k][1] = key;
        }
    }
}

/// Обновить только горизонтальные колонки после получения свежих адресов.
/// Origin, прокрутка и вертикальная геометрия остаются прежними.
fn finalize_address_columns(g: &mut Geometry, state: &mut ListingState) {
    for (chars, galley) in state.cache.addr_chars.iter().zip(&state.cache.addr_galleys) {
        state.addr_chars_hwm = state.addr_chars_hwm.max(*chars);
        if let Some(galley) = galley {
            state.addr_width_hwm = state.addr_width_hwm.max(galley.rect.width());
        }
    }
    if state.sticky_line.is_some()
        && let Some(scratch) = state.sticky_scratch.as_ref()
    {
        state.addr_chars_hwm = state.addr_chars_hwm.max(scratch.addr_chars);
        if let Some(galley) = scratch.addr_galley.as_ref() {
            state.addr_width_hwm = state.addr_width_hwm.max(galley.rect.width());
        }
    }
    g.addr_w = if state.hide_addr {
        0.0
    } else {
        (state.addr_chars_hwm.max(4) as f32 * g.char_w).max(state.addr_width_hwm) + COL_PAD
    };
    g.bytes_x = g.addr_x + g.addr_w;
    g.code_x = g.bytes_x + g.bytes_w;
    g.code_width_chars = if g.char_w > 0.0 {
        ((g.body.right() - g.code_x - COL_PAD).max(0.0) / g.char_w).floor() as usize
    } else {
        0
    };
}

/// Галлеи колонок пересобираются только при смене ключа текста/оформления.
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
        // Приглушение строки входит в отпечаток соседних колонок: иначе
        // адрес и байты остались бы яркими после смены флага.
        let fp = if line.dim {
            fingerprint ^ 0x00D1_DEED_u64
        } else {
            fingerprint
        };
        let want: GalleyKeys = [
            styled_key(cache.content_keys[k][0], fingerprint),
            // Адресная галлея и ее ключ уже согласованы до колонок.
            cache.keys[k][1],
            styled_key(cache.content_keys[k][2], fp),
        ];
        let have = cache.keys[k];
        // Раскраска (в т.ч. lookup мнемоники в `knowledge`) — только при
        // промахе ключа: в статичном кадре здесь нет ни одного lookup-а.
        if want[0] != have[0] {
            cache.galleys[k] = (want[0] != 0).then(|| {
                painter.layout_job(code_layout_job(
                    code,
                    line,
                    &g.font,
                    theme,
                    cfg,
                    g.row_h,
                    Some(&g.families),
                ))
            });
        }
        if want[2] != have[2] {
            let c = crate::color::dim_color(theme.bytes, line, theme);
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
    let n = state.cache.len();
    if state.cache.tag_galleys.len() != n {
        state.cache.tag_galleys.resize_with(n, || None);
        state.cache.tag_galley_keys.resize(n, 0);
    }
    for k in 0..n {
        let want = styled_key(state.cache.tag_content_keys[k], fingerprint);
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
                &crate::annotations::preview(&tag.text),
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

/// Inlay-теги видимых строк: источник, затем `knowledge`. Ключ — ревизии
/// трёх соседних строк, их индексы, версия и семантический конфиг (язык, ABI):
/// тег пересчитывается только при их смене (смена версии сбрасывает
/// ключи целиком).
fn compute_tags(source: &dyn ListingSource, cfg: &ListingConfig, state: &mut ListingState) {
    let n = state.cache.len();
    let semantic = state.semantic_gen;
    for k in 0..n {
        let revisions = &state.cache.line_revisions;
        let key = {
            use std::hash::{BuildHasher, Hash, Hasher};
            let mut h = foldhash::fast::FixedState::with_seed(0x7A6).build_hasher();
            semantic.hash(&mut h);
            (state.cache.first + k).hash(&mut h);
            state.seen_version.hash(&mut h);
            k.checked_sub(1).map(|prev| revisions[prev]).hash(&mut h);
            revisions[k].hash(&mut h);
            revisions.get(k + 1).hash(&mut h);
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
            // `LineKind::Text` — не ассемблер: ни источник, ни knowledge тегов не дают.
            let from_source = (lines[k].kind != LineKind::Text)
                .then(|| source.line_tag(&ctx))
                .flatten();
            #[cfg(feature = "knowledge")]
            let tag = from_source.or_else(|| {
                cfg.knowledge
                    .as_ref()
                    .filter(|_| lines[k].kind != LineKind::Text)
                    .and_then(|kn| kn.tag(&ctx))
            });
            #[cfg(not(feature = "knowledge"))]
            let tag = {
                let _ = cfg;
                from_source
            };
            tag
        };
        state.cache.tags[k] = tag;
        state.cache.tag_content_keys[k] = tag_content_key(state.cache.tags[k].as_ref());
        if state.cache.tags[k].is_none() {
            state.cache.tag_galleys[k] = None;
        }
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
    // Заголовок не должен занимать всё окно: оставляем место хотя бы
    // одной полной строке тела, особенно при пользовательском row_h.
    if !cfg.sticky_header || first == 0 || g.body.height() < 2.0 * g.row_h {
        return;
    }
    let Some(h) = source.function_header_line(first) else {
        return;
    };
    if h >= first {
        return;
    }
    let scratch = state.sticky_scratch.get_or_insert_with(Default::default);
    let source_key = (source.version(), h);
    if scratch.source_key != Some(source_key) {
        let mut b = crate::builder::LineBuilder::new(&mut scratch.line);
        source.build_line(h, &mut b);
        scratch.source_key = Some(source_key);
        scratch.compose_key = None;
    }
    let compose_key = crate::state::layout_key(cfg);
    if scratch.compose_key != Some(compose_key) {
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
        scratch.compose_key = Some(compose_key);
        scratch.content_keys = [
            code_content_key(&scratch.code, &scratch.line),
            text_content_key(&scratch.addr),
            text_content_key(&scratch.bytes),
        ];
        scratch.addr_chars = scratch.addr.chars().count();
        // После инвалидирования ключ 0 мог уже стоять у старой галлеи;
        // пустая новая колонка должна убрать и саму галлею.
        if scratch.code.text.is_empty() {
            scratch.galley = None;
        }
        if scratch.addr.is_empty() {
            scratch.addr_galley = None;
        }
        if scratch.bytes.is_empty() {
            scratch.bytes_galley = None;
        }
    }
    // Как у строк тела: приглушение входит в ключ соседних колонок.
    let column_fingerprint = if scratch.line.dim {
        fingerprint ^ 0x00D1_DEED_u64
    } else {
        fingerprint
    };
    let want: GalleyKeys = [
        styled_key(scratch.content_keys[0], fingerprint),
        styled_key(scratch.content_keys[1], column_fingerprint),
        styled_key(scratch.content_keys[2], column_fingerprint),
    ];
    if want[0] != scratch.keys[0] {
        scratch.galley = (want[0] != 0).then(|| {
            painter.layout_job(code_layout_job(
                &scratch.code,
                &scratch.line,
                &g.font,
                theme,
                cfg,
                g.row_h,
                Some(&g.families),
            ))
        });
    }
    if want[1] != scratch.keys[1] {
        scratch.addr_galley = (want[1] != 0).then(|| {
            painter.layout_no_wrap(
                scratch.addr.clone(),
                g.font.clone(),
                crate::color::dim_color(theme.addr, &scratch.line, theme),
            )
        });
    }
    if want[2] != scratch.keys[2] {
        scratch.bytes_galley = (want[2] != 0).then(|| {
            painter.layout_no_wrap(
                scratch.bytes.clone(),
                g.font.clone(),
                crate::color::dim_color(theme.bytes, &scratch.line, theme),
            )
        });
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
    let Some(s) = state.sticky_scratch.as_mut() else {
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
            span_rows: &mut s.span_rows,
            code: s.galley.as_ref(),
            addr: s.addr_galley.as_ref(),
            bytes: s.bytes_galley.as_ref(),
            // Sticky-строка не рисует свой inlay-тег (шапка функции).
            tag: None,
        },
        flags,
        None,
        None,
        &mut state.aux,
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
pub(crate) struct RowGalleys<'a> {
    pub span_rows: &'a mut crate::span_rects::GalleyRows,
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
    active_highlight: Option<(u32, Color32)>,
    char_sel: Option<(usize, usize)>,
    aux: &mut crate::state::AuxGalleys,
) -> crate::annotations::PaintedAnnotations {
    // Якорь — первая visual-строка: у перенесённого комментария `row` —
    // весь блок, но текст колонок, гаттер, пилюля и тег стоят на первой
    // строке (там же, где хит-тест и стрелки), продолжение идёт вниз.
    let cy = row.top() + g.row_h * 0.5;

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
        // Ромб — квадрат с полудиагональю `r`, повёрнутый на 45°: без
        // `Vec` точек на каждую строку каждого кадра.
        let c = Pos2::new(g.gutter_x + 5.0, cy);
        let r = (g.row_h * 0.22).clamp(3.0, 4.5);
        let side = r * std::f32::consts::SQRT_2;
        p.add(
            egui::epaint::RectShape::filled(
                Rect::from_center_size(c, Vec2::splat(side)),
                CornerRadius::ZERO,
                theme.bookmark,
            )
            .with_angle(std::f32::consts::FRAC_PI_4),
        );
    }
    if let Some(m) = flags.mark {
        let c = Pos2::new(g.gutter_x + GUTTER_W - 5.0, cy);
        match m.glyph {
            Some(ch) => {
                let gl = aux_glyph(aux, p, &g.font, ch);
                let w = gl.rect.width();
                let dy = ink_center_y(&gl);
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
        return crate::annotations::paint(p, g, theme, row, g.code_x, &flags, galleys.tag, aux);
    };
    let code_pos = Pos2::new(g.code_origin_x(), ty);
    // Код-часть режется по своей колонке: при горизонтальной прокрутке
    // текст не должен заезжать на байты/адрес.
    let code_clip = Rect::from_min_max(Pos2::new(g.code_x, row.top()), row.right_bottom());
    let cp = p.with_clip_rect(code_clip.intersect(p.clip_rect()));

    let span_geometry = crate::span_rects::SpanGeometry {
        pos: code_pos,
        row,
        row_h: g.row_h,
        clip: cp.clip_rect(),
    };

    // Symbol-highlight под токенами.
    if let Some((key, color)) = active_highlight {
        let color = crate::color::dim_color(color, line, theme);
        for span in &code.spans {
            let Some(tok) = code.token(line, span.token) else {
                continue;
            };
            if tok.highlight_key == Some(key) {
                galleys.span_rows.for_each_span_rect(
                    galley,
                    span_geometry,
                    span.start..span.end,
                    |r| {
                        cp.rect_filled(r, CornerRadius::same(2), color);
                    },
                );
            }
        }
    }
    // Char-selection.
    if let Some((a, b)) = char_sel {
        galleys
            .span_rows
            .for_each_span_rect(galley, span_geometry, a..b, |r| {
                cp.rect_filled(r, CornerRadius::ZERO, theme.char_selection);
            });
    }
    cp.galley(code_pos, galley.clone(), theme.fg);

    crate::annotations::paint(
        p,
        g,
        theme,
        row,
        code_pos.x + galley.rect.width(),
        &flags,
        galleys.tag,
        aux,
    )
}

/// Галлея глифа гаттера из кэша (цвет — при отрисовке).
fn aux_glyph(
    aux: &mut crate::state::AuxGalleys,
    p: &egui::Painter,
    font: &FontId,
    ch: char,
) -> Arc<Galley> {
    if let Some((_, gl)) = aux.glyphs.iter().find(|(c, _)| *c == ch) {
        return gl.clone();
    }
    let gl = p.layout_no_wrap(ch.to_string(), font.clone(), Color32::PLACEHOLDER);
    if aux.glyphs.len() >= AUX_CACHE_MAX {
        aux.glyphs.clear();
    }
    aux.glyphs.push((ch, gl.clone()));
    gl
}

/// Предел мелких кэшей галлей (пилюли, глифы): разных подписей на экране
/// единицы; переполнение — просто сброс.
const AUX_CACHE_MAX: usize = 64;

/// Прямоугольник под char-диапазоном `[a, b)` однострочной галлеи,
/// растянутый на высоту строки (с отступом 1 px).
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
    cfg: &ListingConfig,
    total_rows: usize,
    theme: &ListingTheme,
    state: &mut ListingState,
    max_scroll_row: f64,
) {
    let rect = g.scroll;
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        blend_opaque(theme.bg, Color32::from_black_alpha(30)),
    );
    if total_rows == 0 || max_scroll_row <= 0.0 {
        return;
    }
    let track_h = rect.height();
    let thumb_ratio =
        ((total_rows as f64 - max_scroll_row) / total_rows as f64).clamp(0.05, 0.95) as f32;
    let thumb_h = (track_h * thumb_ratio).max(24.0).min(track_h * 0.95);
    // Доля — в `f64` (строки документа), на экран — уже малое `f32`.
    let progress = (state.scroll_row / max_scroll_row) as f32;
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
        blend_opaque(theme.fg_dim, Color32::from_white_alpha(60))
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
            let pixels_per_row = f64::from(track_h - thumb_h) / max_scroll_row;
            if pixels_per_row > 0.0 {
                state.scroll_row =
                    (state.scroll_row + f64::from(dy) / pixels_per_row).clamp(0.0, max_scroll_row);
            }
        }
    }
    let track_resp = ui.interact(rect, id.with("scrolltrack"), Sense::click());
    if track_resp.clicked()
        && let Some(p) = track_resp.interact_pointer_pos()
        && !thumb_rect.contains(p)
    {
        let dir = if p.y < thumb_top { -1.0 } else { 1.0 };
        state.scroll_by_visual(
            source,
            cfg,
            g.code_width_chars,
            total_rows,
            dir * f64::from(g.rows_fitting),
            max_scroll_row,
        );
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
        blend_opaque(theme.bg, Color32::from_black_alpha(40)),
    );
    let color = if resp.dragged() {
        theme.accent
    } else if active {
        blend_opaque(theme.fg_dim, Color32::from_white_alpha(60))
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

fn show_annotation_tooltip(
    ui: &mut Ui,
    id: Id,
    cfg: &ListingConfig,
    theme: &ListingTheme,
    state: &mut ListingState,
    hovered: Option<(usize, bool, smol_str::SmolStr)>,
) {
    if !cfg.tooltips
        || state.overlay_open()
        || state.drag_anchor.is_some()
        || ui.input(|input| input.pointer.any_down() || !input.keys_down.is_empty())
    {
        state.annotation_hover_track = None;
        return;
    }
    let Some((line, tag, label)) = hovered else {
        return;
    };
    let now = ui.input(|input| input.time);
    let since = match state.annotation_hover_track {
        Some((previous, was_tag, since)) if previous == line && was_tag == tag => since,
        _ => {
            state.annotation_hover_track = Some((line, tag, now));
            now
        }
    };
    let elapsed = non_negative_or(now - since, 0.0);
    let delay = f64::from(cfg.tooltip_delay);
    if elapsed < delay {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(delay - elapsed));
        return;
    }
    // Полный оригинал раскладывается только по явному наведению; idle
    // preview ограничен. Никаких Source callback или новых interactions.
    let mut style = ui.style().as_ref().clone();
    crate::theme::popup_style(&mut style, theme);
    let mut tooltip = egui::Tooltip::always_open(
        ui.ctx().clone(),
        ui.layer_id(),
        id.with(("annotation-hint", line, tag)),
        egui::PopupAnchor::Pointer,
    );
    // Frame создается до content; локальный Style нужен уже при открытии.
    tooltip.popup = tooltip.popup.frame(egui::Frame::popup(&style)).style(style);
    tooltip.show(|ui| {
        ui.set_max_width(460.0);
        ui.label(
            egui::RichText::new(label.as_str())
                .monospace()
                .color(theme.fg),
        );
    });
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
    // NaN/∞/отрицательная задержка — не паника `Duration::from_secs_f64`.
    let delay = non_negative_or(f64::from(cfg.tooltip_delay), 0.4);
    let elapsed = non_negative_or(now - since, 0.0);
    if elapsed < delay {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(delay - elapsed));
        return;
    }
    // Кэш подсказки — по (строка, токен); смена версии и семантического
    // конфига сбрасывает `hint_for` (см. шаг 2 `listing`).
    if state.hint_for != Some((line, tr)) {
        let Some(k) = state.cache.slot(line) else {
            return;
        };
        state.hint_for = Some((line, tr));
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
        if let Some(kn) = cfg.knowledge.as_ref().filter(|_| l.kind != LineKind::Text) {
            kn.hint(&ctx, hint);
        }
        // Значок предупреждения — один раз при сборке, а не `format!` в
        // каждом кадре показа.
        for l in &mut hint.lines {
            if l.kind == HintKind::Warning {
                l.text.insert_str(0, "⚠ ");
            }
        }
    }
    if state.hint_buf.is_empty() {
        return;
    }
    let hint = &state.hint_buf;
    let mut style = ui.style().as_ref().clone();
    crate::theme::popup_style(&mut style, theme);
    let mut tooltip = egui::Tooltip::always_open(
        ui.ctx().clone(),
        ui.layer_id(),
        id.with("hint"),
        egui::PopupAnchor::Pointer,
    );
    tooltip.popup = tooltip.popup.frame(egui::Frame::popup(&style)).style(style);
    tooltip.show(|ui| {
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
                    ui.colored_label(theme.tag_warning, &l.text);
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
        blend_opaque(theme.bg, Color32::from_white_alpha(20)),
    );
    let fill = Rect::from_min_max(
        track.left_top(),
        Pos2::new(track.left() + track.width() * frac, track.bottom()),
    );
    painter.rect_filled(fill, CornerRadius::ZERO, theme.progress);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::LineBuilder;

    #[test]
    fn anchor_offset_is_exact_or_explicitly_unavailable() {
        struct Source;
        impl ListingSource for Source {
            fn line_count(&self) -> usize {
                usize::MAX
            }
            fn version(&self) -> u64 {
                1
            }
            fn find_by_address(&self, address: u64) -> Option<usize> {
                usize::try_from(address).ok()
            }
            fn build_line(&self, _: usize, _: &mut LineBuilder<'_>) {}
        }
        for base in [0, 4, isize::MAX as usize, usize::MAX - 1] {
            for line in [0, 3, isize::MAX as usize, usize::MAX - 1] {
                let expected = isize::try_from(line as i128 - base as i128).ok();
                let anchor = anchor_for(&Source, base as u64, line);
                assert_eq!(anchor.map(|a| a.offset), expected);
                if let Some(anchor) = anchor {
                    assert_eq!(anchor.resolve(&Source, usize::MAX), Some(line));
                }
            }
        }
    }

    #[test]
    fn arrow_packing_cache_tracks_order_endpoints_and_normalized_limit() {
        let mut state = ListingState::new();
        let arrow = |from_line, to_line| crate::JumpArrow {
            from_line,
            to_line,
            kind: crate::ArrowKind::Direct,
        };
        state.arrows = vec![arrow(0, 10), arrow(2, 4), arrow(20, 30)];
        assert!(update_arrow_lanes(&mut state, 4));
        assert_eq!(state.lanes, vec![1, 0, 0]);
        assert!(!update_arrow_lanes(&mut state, 4));
        state.arrows[0].kind = crate::ArrowKind::Conditional;
        let first = &mut state.arrows[0];
        std::mem::swap(&mut first.from_line, &mut first.to_line);
        assert!(!update_arrow_lanes(&mut state, 4));
        state.arrows.swap(0, 1);
        assert!(update_arrow_lanes(&mut state, 4));
        assert_eq!(state.lanes, vec![0, 1, 0]);
        state.arrows[2].from_line = 3;
        assert!(update_arrow_lanes(&mut state, 4));
        assert_eq!(state.lanes, crate::xref::assign_lanes(&state.arrows, 4));
        assert!(update_arrow_lanes(&mut state, 0));
        assert_eq!(state.lanes, vec![0, 0, 0]);
        assert!(!update_arrow_lanes(&mut state, 1));
        state.arrows.clear();
        assert!(update_arrow_lanes(&mut state, 1));
        assert!(state.lanes.is_empty());
        assert!(!update_arrow_lanes(&mut state, 1));
        let _ = state.reset_document();
        assert!(update_arrow_lanes(&mut state, 1));
    }

    #[test]
    fn tag_context_tracks_source_index_neighbors_and_semantics_but_not_style() {
        struct Source {
            version: std::cell::Cell<u64>,
            calls: std::cell::Cell<usize>,
        }
        impl ListingSource for Source {
            fn version(&self) -> u64 {
                self.version.get()
            }
            fn line_count(&self) -> usize {
                10
            }
            fn find_by_address(&self, _: u64) -> Option<usize> {
                None
            }
            fn build_line(&self, index: usize, out: &mut LineBuilder<'_>) {
                out.address(index as u64).mnemonic("ret");
            }
            fn line_tag(&self, context: &LineContext<'_>) -> Option<crate::LineTag> {
                self.calls.set(self.calls.get() + 1);
                Some(crate::LineTag {
                    kind: TagKind::Info,
                    text: format!(
                        "v{} index{} prev{:?} next{:?}",
                        self.version(),
                        context.index,
                        context.prev.and_then(|line| line.address),
                        context.next.and_then(|line| line.address)
                    )
                    .into(),
                })
            }
        }
        let source = Source {
            version: std::cell::Cell::new(0),
            calls: std::cell::Cell::new(0),
        };
        let cfg = ListingConfig::default();
        let mut state = ListingState::new();
        state.seen_version = Some(0);
        state.cache.rebuild_trusted(&source, 0..3, &cfg, 0, 80);
        compute_tags(&source, &cfg, &mut state);
        assert_eq!(
            state.cache.tags[1].as_ref().unwrap().text,
            "v0 index1 prevSome(0) nextSome(2)"
        );
        assert_eq!(source.calls.get(), 3);
        state.cache.invalidate_galleys();
        take_content_hash_calls();
        compute_tags(&source, &cfg, &mut state);
        assert_eq!(source.calls.get(), 3, "оформление не меняет LineContext");
        assert_eq!(take_content_hash_calls(), 0);
        state.cache.rebuild_trusted(&source, 1..4, &cfg, 0, 80);
        compute_tags(&source, &cfg, &mut state);
        assert_eq!(
            state.cache.tags[0].as_ref().unwrap().text,
            "v0 index1 prevNone nextSome(2)"
        );
        source.version.set(1);
        state.seen_version = Some(1);
        state.semantic_gen += 1;
        state.cache.rebuild_trusted(&source, 1..4, &cfg, 1, 80);
        compute_tags(&source, &cfg, &mut state);
        assert_eq!(
            state.cache.tags[0].as_ref().unwrap().text,
            "v1 index1 prevNone nextSome(2)"
        );
        let before = source.calls.get();
        state.semantic_gen += 1;
        compute_tags(&source, &cfg, &mut state);
        assert_eq!(
            source.calls.get(),
            before + 3,
            "семантический конфиг вызывает hook при прежнем тексте"
        );
    }

    /// Прежний полный ключ: oracle классов эквивалентности, а не
    /// обещание сохранить конкретные численные значения внутренних хэшей.
    fn full_code_key(code: &CodeText, line: &Line, style: u64) -> u64 {
        use std::hash::{BuildHasher, Hash, Hasher};
        if code.text.is_empty() {
            return 0;
        }
        let mut h = foldhash::fast::FixedState::with_seed(0xC0DE).build_hasher();
        style.hash(&mut h);
        (line.kind as u8).hash(&mut h);
        line.dim.hash(&mut h);
        code.text.hash(&mut h);
        for span in &code.spans {
            span.start.hash(&mut h);
            if let Some(token) = code.token(line, span.token) {
                (token.class as u8).hash(&mut h);
                token.editable.hash(&mut h);
                token.color.map(|color| color.to_array()).hash(&mut h);
            }
        }
        h.finish().max(1)
    }

    #[test]
    fn split_keys_match_full_hash_identity_oracle_for_rendered_metadata_and_style() {
        let cfg = ListingConfig::default();
        let mut base = Line::default();
        LineBuilder::new(&mut base)
            .mnemonic("mov")
            .register("Ж")
            .comment("long text");
        let mut variants = vec![base.clone(), base.clone()];
        let mut altered = base.clone();
        altered.dim = true;
        variants.push(altered);
        let mut altered = base.clone();
        altered.kind = crate::LineKind::FunctionHeader;
        variants.push(altered);
        let mut altered = base.clone();
        altered.operands[0].class = crate::TokenClass::Symbol;
        variants.push(altered);
        let mut altered = base.clone();
        altered.operands[0].editable = crate::EditableRole::Label;
        variants.push(altered);
        let mut altered = base.clone();
        altered.operands[0].color = Some(Color32::RED);
        variants.push(altered);
        let mut altered = base.clone();
        altered.operands[0].text = "Ω".into();
        variants.push(altered);
        variants.push(Line::default());
        let mut full = Vec::new();
        let mut split = Vec::new();
        for line in &variants {
            let mut code = CodeText::default();
            crate::compose::compose_code(line, &cfg, &mut code);
            let content = code_content_key(&code, line);
            for style in [0, 1, u64::MAX] {
                full.push(full_code_key(&code, line, style));
                split.push(styled_key(content, style));
            }
        }
        for i in 0..full.len() {
            for j in 0..full.len() {
                assert_eq!(full[i] == full[j], split[i] == split[j], "identity {i}/{j}");
            }
        }
        let mut code = CodeText::default();
        crate::compose::compose_code(&base, &cfg, &mut code);
        let before = code_content_key(&code, &base);
        code.spans[0].byte_end -= 1;
        assert_ne!(
            code_content_key(&code, &base),
            before,
            "границы секций участвуют в ключе"
        );
        assert_eq!(styled_key(text_content_key(""), u64::MAX), 0);
        assert_eq!(styled_key(tag_content_key(None), u64::MAX), 0);
        assert_ne!(
            styled_key(text_content_key("Ж"), 1),
            styled_key(text_content_key("Ж"), 2)
        );
    }

    #[test]
    fn sticky_idle_and_style_changes_do_not_hash_content_or_build_source() {
        struct Source(std::cell::Cell<usize>);
        impl ListingSource for Source {
            fn version(&self) -> u64 {
                0
            }
            fn line_count(&self) -> usize {
                10
            }
            fn find_by_address(&self, _: u64) -> Option<usize> {
                None
            }
            fn function_header_line(&self, _: usize) -> Option<usize> {
                Some(0)
            }
            fn build_line(&self, _: usize, out: &mut LineBuilder<'_>) {
                self.0.set(self.0.get() + 1);
                out.address(0)
                    .bytes(&[255])
                    .mnemonic("ret")
                    .comment(&"Ж".repeat(100));
            }
        }
        let source = Source(std::cell::Cell::new(0));
        let cfg = ListingConfig::default();
        let theme = ListingTheme::default();
        let mut state = ListingState::new();
        let rig = egui_test_rig::Rig::new([400.0, 400.0]);
        rig.frame(vec![], |ui| {
            prepare_sticky(
                ui.painter(),
                &geometry(20.0),
                &source,
                &cfg,
                &theme,
                &mut state,
                2,
                1,
            )
        });
        take_content_hash_calls();
        for style in [1, 2, 3] {
            rig.frame(vec![], |ui| {
                prepare_sticky(
                    ui.painter(),
                    &geometry(20.0),
                    &source,
                    &cfg,
                    &theme,
                    &mut state,
                    2,
                    style,
                )
            });
            assert_eq!(take_content_hash_calls(), 0);
        }
        assert_eq!(source.0.get(), 1);
    }

    #[test]
    fn snap_tolerates_storage_uncertainty_without_widening_real_half_boundary() {
        let base = 100_000_000.0;
        let span = 150.0;
        let position = base + 0.65;
        assert_eq!(snapped_visual_offset(position, span), 98.0);
        let next = position + 1.0 / span;
        assert_eq!(snapped_visual_offset(next, span), 99.0);
        assert_eq!(snapped_visual_offset(next - 1.0 / span, span), 98.0);
        for offset in [97.49, 97.499, 97.501, 97.51] {
            assert_eq!(
                snapped_visual_offset(base + offset / span, span),
                offset.round()
            );
        }
        assert_eq!(snapped_visual_offset(0.49, 1.0), 0.0);
        assert_eq!(snapped_visual_offset(0.5, 1.0), 1.0);
        assert_eq!(snapped_visual_offset(0.51, 1.0), 1.0);
    }

    fn geometry(row_h: f32) -> Geometry {
        Geometry {
            body: Rect::from_min_size(Pos2::new(0.0, 10.0), Vec2::new(500.0, 400.0)),
            scroll: Rect::NOTHING,
            gutter_x: 0.0,
            arrows_end: 0.0,
            addr_x: 0.0,
            addr_w: 0.0,
            bytes_x: 0.0,
            bytes_w: 0.0,
            code_x: 0.0,
            row_h,
            font: FontId::monospace(12.0),
            char_w: 7.0,
            text_dy: 0.0,
            rows_fitting: 20.0,
            need_bar: false,
            scroll_x: 0.0,
            sticky_h: 0.0,
            code_width_chars: 60,
            origin: 0,
            families: vec![egui::FontFamily::Monospace],
        }
    }

    #[test]
    fn row_y_and_line_at_y_agree_with_naive_span_sums() {
        // Префиксные суммы (O(1)/O(log k)) дают те же Y, что прежний
        // линейный проход по `row_spans`, и `line_at_y` обратна `row_y`
        // на каждой visual-строке, в т.ч. выше и ниже кэша.
        let g = geometry(20.0);
        let mut c = crate::state::LineCache::default();
        c.first = 7;
        c.row_spans = vec![1, 3, 1, 1, 4, 2, 1];
        c.row_extra = std::iter::once(0)
            .chain(c.row_spans.iter().scan(0u32, |acc, &s| {
                *acc += s - 1;
                Some(*acc)
            }))
            .collect();
        let scroll_y = 7.0 * 20.0;
        let naive = |line: usize| -> f32 {
            let mut y = g.body.top() + line as f32 * 20.0 - scroll_y;
            if line >= c.first {
                let stop = (line - c.first).min(c.row_spans.len());
                y += c.row_spans[..stop].iter().map(|s| s - 1).sum::<u32>() as f32 * 20.0;
            }
            y
        };
        for line in 0..20 {
            assert_eq!(g.row_y(scroll_y, line, &c), naive(line), "строка {line}");
        }
        for line in 7..20 {
            let top = g.row_y(scroll_y, line, &c);
            let span = c.row_spans.get(line - 7).copied().unwrap_or(1);
            for v in 0..span {
                let y = top + v as f32 * 20.0 + 10.0;
                if y >= g.body.top() && y < g.body.bottom() {
                    assert_eq!(g.line_at_y(scroll_y, y, &c), Some(line), "y {y}");
                }
            }
        }
        // Выше кэша — линейно.
        assert_eq!(g.line_at_y(3.0 * 20.0, g.body.top() + 5.0, &c), Some(3));
    }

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
            code_layout_job(&code, &line, &font, &theme, &cfg, 19.0, None)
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
