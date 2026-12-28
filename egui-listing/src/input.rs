//! Ввод: мышь (клики, drag char-selection, hover-подсветка) и клавиатура
//! (навигация, шорткаты `KeyMap`). Переходы, история, копирование и
//! закладки — здесь же: это всё «действия», а не «рендер».
//!
//! Порядок проверки шорткатов — от специфичных к общим (см. `keymap.rs`).

use crate::compose::TokenRef;
use crate::config::{ListingConfig, Selection};
use crate::events::ListingEvents;
use crate::keymap::{KeyMap, SLOT_KEYS};
use crate::source::ListingSource;
use crate::state::{CharSelection, ContextTarget, ListingState, XrefPopup};
use crate::theme::ListingTheme;
use crate::types::{EditableRole, LinkTarget};
use crate::widget::{Geometry, line_address};
use crate::xref_status::XrefAvailability;
use egui::epaint::text::cursor::CCursor;
use egui::{CursorIcon, Id, KeyboardShortcut, Modifiers, PointerButton, Pos2, Response, Ui};
use egui_mods_core::history::Anchor;

// ─── Переходы ─────────────────────────────────────────────────────────

/// Снять строковое выделение, если режим запрещает его. Символьное
/// выделение независимо от режима строк и сохраняется.
pub(crate) fn clear_disabled_selection(
    state: &mut ListingState,
    mode: Selection,
    events: &mut ListingEvents,
) {
    if mode == Selection::None {
        events.selection_changed |= !state.selection.is_empty();
        state.selection.clear();
    }
}

/// Политика выделения при переходе: одиночная строка либо пустое множество.
/// Переход, как и раньше, завершает символьное выделение.
fn select_on_navigation(
    state: &mut ListingState,
    mode: Selection,
    line: usize,
    events: &mut ListingEvents,
) {
    if mode == Selection::None {
        clear_disabled_selection(state, mode, events);
    } else {
        events.selection_changed |= state.selection.single(line);
    }
    state.char_selection_origin = None;
    state.char_sel = None;
}

/// Перейти к строке: курсор, выделение по режиму, прокрутка так, чтобы
/// строка оказалась в верхней трети окна (как в IDA). `push_history` —
/// запомнить текущую позицию в истории.
pub(crate) fn navigate_to_line(
    state: &mut ListingState,
    line: usize,
    address: Option<u64>,
    rows_fitting: f32,
    push_history: bool,
    mode: Selection,
    events: &mut ListingEvents,
) {
    if push_history && let Some(a) = current_anchor(state) {
        state.history.push(a);
    }
    state.set_cursor(line, address);
    select_on_navigation(state, mode, line, events);
    let third = (rows_fitting / 3.0).floor();
    state.scroll_row = line as f64;
    state.navigation_viewport = Some((line, f64::from(third)));
}

/// Прибавка скорости автопрокрутки за каждую строку расстояния до края
/// (строк/с); множитель — не больше пяти.
const AUTOSCROLL_STEP_RPS: f64 = 60.0;

/// Шаг по истории: ближайшая точка, адрес которой есть в источнике.
/// Недоступные пропускаются, но не теряются. Если не подошла ни одна,
/// история не меняется, а хост получает `follow_failed` с ближайшей.
fn history_step(
    source: &dyn ListingSource,
    mode: Selection,
    state: &mut ListingState,
    n: usize,
    events: &mut ListingEvents,
    back: bool,
) {
    let Some(cur) = current_anchor(state) else {
        return;
    };
    let line_of = |a: &Anchor| source.find_by_address(a.address).filter(|&l| l < n);
    let step = if back {
        state.history.back_resolved(cur, line_of)
    } else {
        state.history.forward_resolved(cur, line_of)
    };
    if let Some((a, line)) = step {
        restore_anchor(mode, state, a, line, events);
        return;
    }
    let nearest = if back {
        state.history.peek_back()
    } else {
        state.history.peek_forward()
    };
    if let Some(a) = nearest {
        events.follow_failed = Some(LinkTarget::Address(a.address));
    }
}

/// Восстановить позицию из якоря истории: та же строка на том же месте
/// окна.
fn restore_anchor(
    mode: Selection,
    state: &mut ListingState,
    a: Anchor,
    line: usize,
    events: &mut ListingEvents,
) {
    state.set_cursor(line, Some(a.address));
    select_on_navigation(state, mode, line, events);
    state.scroll_row = line as f64;
    state.navigation_viewport = Some((line, a.viewport_offset as f64));
    events.navigated = Some(a.address);
    events.cursor_moved = Some(line);
}

fn current_anchor(state: &ListingState) -> Option<Anchor> {
    let address = state.cursor_address()?;
    let line = state.cursor_line()?;
    let top = state.scroll_row.floor() as usize;
    let offset = if state.cache.slot(line).is_some() && state.cache.slot(top).is_some() {
        line as f64 - top as f64 + f64::from(state.cache.extra_rows_before(line))
            - f64::from(state.cache.extra_rows_before(top))
            - (state.scroll_row - top as f64) * f64::from(state.cache.row_span_of(top))
    } else {
        // Вне кэша сохраняем прежнее приближение без построения строк.
        line as f64 - state.scroll_row
    };
    Some(Anchor {
        address,
        viewport_offset: offset.max(0.0) as usize,
    })
}

/// Перейти по ссылке токена. `text` нужен для `LinkTarget::Symbol`.
pub(crate) fn follow(
    target: LinkTarget,
    text: &str,
    source: &dyn ListingSource,
    mode: Selection,
    state: &mut ListingState,
    events: &mut ListingEvents,
    rows_fitting: f32,
    n: usize,
) -> bool {
    let addr = match target {
        LinkTarget::Address(a) | LinkTarget::StringLit(a) => Some(a),
        LinkTarget::Symbol(_) => source.resolve_symbol(text),
        LinkTarget::XrefList(a) => {
            open_xrefs(a, source, state, events);
            return true;
        }
    };
    match addr.and_then(|a| source.find_by_address(a).map(|l| (a, l))) {
        Some((a, l)) if l < n => {
            navigate_to_line(state, l, Some(a), rows_fitting, true, mode, events);
            events.navigated = Some(a);
            events.cursor_moved = Some(l);
            true
        }
        _ => {
            events.follow_failed = Some(target);
            false
        }
    }
}

/// Открыть панель xref-ов для адреса (повторный вызов на том же адресе —
/// закрыть). Секции берутся из источника (`xrefs_to`/`xrefs_from`) либо
/// запрашиваются управляемо при `Pending`.
pub(crate) fn open_xrefs(
    addr: u64,
    source: &dyn ListingSource,
    state: &mut ListingState,
    events: &mut ListingEvents,
) {
    let toggle_close = state.xrefs_popup().is_some_and(|p| p.addr == addr);
    state.close_xrefs();
    if toggle_close {
        return;
    }
    fetch_xrefs(addr, source, state, events, false);
    events.xrefs_shown = Some(addr);
}

/// Исполнить `ListingState::open_xrefs`: панель открывается (не переключается)
/// для `addr`; заголовок и секция «из строки» берутся по токенам строки, как у
/// клавиши `X`, даже если строки нет в кэше окна.
pub(crate) fn open_xrefs_requested(
    addr: u64,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    events: &mut ListingEvents,
) {
    state.close_xrefs();
    let probed = match source.find_by_address(addr) {
        Some(line) if state.cache.get(line).is_none() => {
            state.probe(source, line, cfg);
            true
        }
        _ => false,
    };
    fetch_xrefs(addr, source, state, events, probed);
    events.xrefs_shown = Some(addr);
}

/// Явное обновление не зависит от line_count и не запускается в idle.
pub(crate) fn refresh_xrefs(
    source: &dyn ListingSource,
    state: &mut ListingState,
    events: &mut ListingEvents,
) {
    if let Some(addr) = state.xrefs_popup().map(|p| p.addr) {
        fetch_xrefs(addr, source, state, events, false);
    }
}

fn fetch_xrefs(
    addr: u64,
    source: &dyn ListingSource,
    state: &mut ListingState,
    events: &mut ListingEvents,
    probed: bool,
) {
    let version = source.version();
    let availability = source.xrefs_availability(addr);
    let mut to = std::mem::take(&mut state.xref_scratch);
    to.clear();
    let mut from = Vec::new();
    if availability != XrefAvailability::Pending {
        source.xrefs_to(addr, &mut to);
        source.xrefs_from(addr, &mut from);
    }
    let mut title = state
        .xrefs_popup()
        .map_or_else(String::new, |p| p.title.clone());
    // `probed`: строка адреса только что построена в probe-скретч (её нет в кэше).
    let view = source.find_by_address(addr).and_then(|line| {
        state
            .cache
            .get(line)
            .map(|(l, c, _, _)| (l, c))
            .or_else(|| probed.then_some((&state.probe_line, &state.probe_code)))
    });
    if let Some((l, c)) = view {
        title = l
            .label_token()
            .map_or_else(|| c.code_only().to_owned(), |t| t.text.to_string());
    }
    let popup = XrefPopup {
        addr,
        title,
        to,
        from,
    };
    match availability {
        XrefAvailability::Pending => {
            // Refresh сохраняет прежние списки как явно Loading, не выдаёт
            // их за новый Ready. Первый запрос открывает пустой popup.
            let request = if state.xrefs_popup().is_some() {
                state.refresh_xrefs_request(version)
            } else {
                state.begin_xrefs_request(addr, popup.title, version)
            };
            if let Ok(token) = request {
                if source.version() == version {
                    events.xrefs_requested.push(token);
                } else {
                    state.invalidate_xrefs(source.version());
                }
            }
        }
        XrefAvailability::Ready => {
            state.set_xrefs_ready(popup, version);
            state.invalidate_xrefs(source.version());
        }
    }
}

/// Открыть popup маркера для строки курсора (или всего выделения, если в
/// нём больше одной строки с адресом).
pub(crate) fn open_mark_popup(
    ui: &Ui,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    events: &mut ListingEvents,
) {
    crate::bulk::start_gather(ui, source, cfg, state, events);
}

/// Первый токен строки со ссылкой — цель для Enter/двойного клика, когда
/// конкретный токен не указан.
fn first_link_in_line(state: &ListingState, line: usize) -> Option<(LinkTarget, TokenRef)> {
    let (l, _, _, _) = state.cache.get(line)?;
    l.operands
        .iter()
        .enumerate()
        .find_map(|(i, t)| t.link.map(|lk| (lk, TokenRef::Operand(i))))
}

fn token_text(state: &ListingState, line: usize, r: TokenRef) -> Option<smol_str::SmolStr> {
    let (l, c, _, _) = state.cache.get(line)?;
    c.token(l, r).map(|t| t.text.clone())
}

// ─── Хит-тест ─────────────────────────────────────────────────────────

/// Char-индекс **под** указателем (не ближайшая граница) в код-галлее
/// строки, если указатель в пределах текста.
fn char_under(
    g: &Geometry,
    state: &ListingState,
    scroll_y: f32,
    line: usize,
    pos: Pos2,
) -> Option<usize> {
    let k = state.cache.slot(line)?;
    let galley = state.cache.galleys[k].as_ref()?;
    // Левее колонки кода (адрес/байты) токенов нет — даже если текст
    // прокручен под них.
    if pos.x < g.code_x {
        return None;
    }
    // Тот же якорь, что у отрисовки (`paint_row`): первая visual-строка.
    let origin = Pos2::new(
        g.code_origin_x(),
        g.anchor_y(scroll_y, line, &state.cache) - g.text_dy,
    );
    let rel = pos - origin;
    if rel.x < 0.0 || rel.x > galley.rect.width() {
        return None;
    }
    let ci = galley.cursor_from_pos(rel).index.0;
    let xi = galley.pos_from_cursor(CCursor::new(ci)).min.x;
    let idx = if rel.x < xi { ci.checked_sub(1)? } else { ci };
    (idx < state.cache.codes[k].chars).then_some(idx)
}

/// Ближайшая граница символов (для drag-выделения). Вне текста —
/// 0 или конец.
fn char_boundary(
    g: &Geometry,
    state: &ListingState,
    scroll_y: f32,
    line: usize,
    pos: Pos2,
) -> Option<usize> {
    let k = state.cache.slot(line)?;
    let galley = state.cache.galleys[k].as_ref()?;
    let origin = Pos2::new(
        g.code_origin_x(),
        g.anchor_y(scroll_y, line, &state.cache) - g.text_dy,
    );
    let rel = pos - origin;
    if rel.x < 0.0 {
        return Some(0);
    }
    Some(
        galley
            .cursor_from_pos(rel)
            .index
            .0
            .min(state.cache.codes[k].chars),
    )
}

/// Токен под указателем.
pub(crate) fn hit_token(
    g: &Geometry,
    state: &ListingState,
    scroll_y: f32,
    pos: Pos2,
) -> Option<(usize, TokenRef)> {
    let line = g.line_at_y(scroll_y, pos.y, &state.cache)?;
    let ch = char_under(g, state, scroll_y, line, pos)?;
    let k = state.cache.slot(line)?;
    let span = state.cache.codes[k].span_at(ch)?;
    Some((line, span.token))
}

// ─── Мышь ─────────────────────────────────────────────────────────────

pub(crate) fn handle_pointer(
    ui: &mut Ui,
    _id: Id,
    g: &Geometry,
    base: &Response,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    _theme: &ListingTheme,
    state: &mut ListingState,
    events: &mut ListingEvents,
    scroll_y: f32,
    n: usize,
    max_scroll_row: f64,
) {
    let overlay = state.overlay_open();
    let hover_pos = ui.input(|i| i.pointer.hover_pos());
    let modifiers = ui.input(|i| i.modifiers);

    // Hover: symbol-highlight и курсор «рука» над ссылкой. Проверка через
    // `rect_contains_pointer` — учитывает слои: панель поверх строк
    // перекрывает hover, sticky header — тоже (он вне `rows_rect`).
    state.highlight.hover = None;
    if !overlay
        && ui.rect_contains_pointer(g.rows_rect())
        && let Some(p) = hover_pos
        && let Some((line, tr)) = hit_token(g, state, scroll_y, p)
        && line < n
        && let Some((l, c, _, _)) = state.cache.get(line)
        && let Some(tok) = c.token(l, tr)
    {
        state.highlight.hover = tok.highlight_key;
        events.hovered_token = Some((line, tr));
        if tok.link.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        } else if state.drag_anchor.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Text);
        }
    }

    // Drag: внутри одной строки — char-selection, через границу строк —
    // выделение диапазона строк (как выделение текста в редакторе).
    if base.drag_started_by(PointerButton::Primary)
        && let Some(p) = ui
            .input(|i| i.pointer.press_origin())
            .or_else(|| base.interact_pointer_pos())
        && p.y >= g.body.top() + g.sticky_h
        && let Some(line) = g.line_at_y(scroll_y, p.y, &state.cache).filter(|&l| l < n)
    {
        // Якорь — точка нажатия, а не позиция после порога drag: иначе
        // быстрый drag «теряет» первую строку.
        close_popups(state);
        let ch = char_boundary(g, state, scroll_y, line, p)
            .unwrap_or_else(|| state.cache.get(line).map_or(0, |(_, c, _, _)| c.chars));
        state.drag_anchor = Some((line, ch));
        state.drag_lines = false;
        let addr = line_address(source, line, state);
        if state.set_cursor(line, addr) {
            events.cursor_moved = Some(line);
        }
        if cfg.selection != Selection::None && state.selection.single(line) {
            events.selection_changed = true;
        }
        state.char_selection_origin = None;
        state.char_sel = Some(CharSelection {
            line,
            start: ch,
            end: ch,
        });
    }
    if base.dragged_by(PointerButton::Primary)
        && let Some((line, start)) = state.drag_anchor
        && let Some(p) = ui.input(|i| i.pointer.latest_pos())
        && n > 0
    {
        // Авто-прокрутка у краёв body: чем дальше указатель — тем быстрее.
        let edge = if p.y < g.body.top() {
            -((g.body.top() - p.y) / g.row_h).ceil().min(5.0)
        } else if p.y > g.body.bottom() {
            ((p.y - g.body.bottom()) / g.row_h).ceil().min(5.0)
        } else {
            0.0
        };
        if edge != 0.0 {
            let before = state.scroll_row;
            state.scroll_by_visual(
                source,
                cfg,
                g.code_width_chars,
                n,
                egui_mods_core::scroll::autoscroll_rows(ui, f64::from(edge) * AUTOSCROLL_STEP_RPS),
                max_scroll_row,
            );
            // У предела кадры не просим: тянуть больше некуда.
            if state.scroll_row != before {
                ui.ctx().request_repaint();
            }
        }
        let cur = g
            .line_at_y(
                scroll_y,
                p.y.clamp(g.body.top(), g.body.bottom() - 0.01),
                &state.cache,
            )
            .unwrap_or(line)
            .min(n - 1);
        if cur != line {
            state.drag_lines = true;
        }
        if state.drag_lines && cfg.selection == Selection::Multi {
            state.selection.set_anchor(Some(line));
            if state.selection.range_to(cur) {
                events.selection_changed = true;
            }
            let addr = line_address(source, cur, state);
            if state.set_cursor(cur, addr) {
                events.cursor_moved = Some(cur);
            }
            state.char_selection_origin = None;
            state.char_sel = None;
        } else {
            let end = match g.line_at_y(scroll_y, p.y, &state.cache) {
                Some(l) if l == line => char_boundary(g, state, scroll_y, line, p).unwrap_or(start),
                Some(l) if l < line => 0,
                Some(_) => state.cache.get(line).map_or(start, |(_, c, _, _)| c.chars),
                None if p.y < g.body.top() => 0,
                None => state.cache.get(line).map_or(start, |(_, c, _, _)| c.chars),
            };
            state.char_selection_origin = None;
            state.char_sel = Some(CharSelection { line, start, end });
            ui.ctx().set_cursor_icon(CursorIcon::Text);
        }
    }
    if base.drag_stopped() {
        state.drag_anchor = None;
        state.drag_lines = false;
        if state.char_sel.is_some_and(|s| s.is_empty()) {
            state.char_selection_origin = None;
            state.char_sel = None;
        }
    }

    // Клик — выделение строки.
    if base.clicked()
        && let Some(p) = base.interact_pointer_pos()
    {
        close_popups(state);
        state.char_selection_origin = None;
        state.char_sel = None;
        if let Some(line) = g.line_at_y(scroll_y, p.y, &state.cache).filter(|&l| l < n) {
            click_select(state, cfg.selection, line, modifiers, events);
            let addr = line_address(source, line, state);
            if state.set_cursor(line, addr) {
                events.cursor_moved = Some(line);
            }
            events.clicked = Some(line);
        }
    }

    // Двойной клик — переход по ссылке.
    if base.double_clicked()
        && let Some(p) = base.interact_pointer_pos()
        && let Some(line) = g.line_at_y(scroll_y, p.y, &state.cache).filter(|&l| l < n)
    {
        events.double_clicked = Some(line);
        if cfg.follow_on_double_click {
            let target = hit_token(g, state, scroll_y, p)
                .and_then(|(l, tr)| {
                    let (ln, c, _, _) = state.cache.get(l)?;
                    c.token(ln, tr).and_then(|t| t.link).map(|lk| (lk, tr))
                })
                .or_else(|| first_link_in_line(state, line));
            if let Some((lk, tr)) = target {
                let text = token_text(state, line, tr).unwrap_or_default();
                follow(
                    lk,
                    &text,
                    source,
                    cfg.selection,
                    state,
                    events,
                    g.rows_fitting,
                    n,
                );
            }
        }
    }

    // Правый клик — цель контекстного меню + выделение строки.
    if base.secondary_clicked()
        && let Some(p) = base.interact_pointer_pos()
    {
        close_popups(state);
        match g.line_at_y(scroll_y, p.y, &state.cache).filter(|&l| l < n) {
            Some(line) => {
                state.ctx_target = Some(match hit_token(g, state, scroll_y, p) {
                    Some((l, tr)) => ContextTarget::Token { line: l, token: tr },
                    None => ContextTarget::Line(line),
                });
                if !state.is_selected(line) && cfg.selection != Selection::None {
                    state.selection.single(line);
                    events.selection_changed = true;
                }
                let addr = line_address(source, line, state);
                if state.set_cursor(line, addr) {
                    events.cursor_moved = Some(line);
                }
                events.context = Some((line, p));
            }
            None => state.ctx_target = Some(ContextTarget::Empty),
        }
    }
}

/// Закрыть «временные» overlay (goto, меню, маркер) — клик по листингу их
/// отменяет. Панели-списки (xrefs/закладки/маркеры) живут, пока их не
/// закроют явно.
fn close_popups(state: &mut ListingState) {
    state.goto = None;
    state.copy_as_menu = false;
    state.mark_popup = None;
    state.mark_popup_source = None;
    state.mark_popup_original_color = None;
}

fn close_panels(state: &mut ListingState) {
    state.close_xrefs();
    state.bookmark_popup = false;
    state.mark_list_popup = false;
}

fn click_select(
    state: &mut ListingState,
    mode: Selection,
    line: usize,
    modifiers: Modifiers,
    events: &mut ListingEvents,
) {
    let changed = match mode {
        Selection::None => false,
        Selection::Single => state.selection.single(line),
        Selection::Multi => {
            if modifiers.shift && modifiers.command {
                state.selection.range_add(line)
            } else if modifiers.shift {
                state.selection.range_to(line)
            } else if modifiers.command {
                state.selection.toggle(line)
            } else {
                state.selection.single(line)
            }
        }
    };
    if changed {
        events.selection_changed = true;
    }
}

// ─── Клавиатура ───────────────────────────────────────────────────────

fn pressed(ui: &mut Ui, s: &KeyboardShortcut) -> bool {
    ui.input_mut(|i| i.consume_shortcut(s))
}

/// Сколько раз нажата (включая автоповтор) — чтобы при медленном кадре
/// и быстром автоповторе курсор шёл на столько строк, сколько событий.
fn pressed_count(ui: &mut Ui, s: &KeyboardShortcut) -> usize {
    ui.input_mut(|i| i.count_and_consume_key(s.modifiers, s.logical_key))
}

pub(crate) fn handle_keyboard(
    ui: &mut Ui,
    _id: Id,
    g: &Geometry,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    _theme: &ListingTheme,
    km: &KeyMap,
    state: &mut ListingState,
    events: &mut ListingEvents,
    n: usize,
    max_scroll_row: f64,
    scroll_y: f32,
) {
    // Overlay с текстовым полем/меню: Esc закрывает, остальное — их дело.
    if state.overlay_open() {
        if pressed(ui, &km.back) {
            close_popups(state);
            crate::edit::cancel_edit(state);
        }
        return;
    }
    // Панели-списки: Esc закрывает их (а не идёт по истории).
    if state.panel_open() && pressed(ui, &km.back) {
        close_panels(state);
        return;
    }
    let page = g.rows_fitting.max(1.0) as usize;
    // Sticky header накрывает верхнюю строку окна — курсор под него не
    // прячем.
    let sticky = usize::from(g.sticky_h > 0.0);
    let view = View::of_frame(g, max_scroll_row, scroll_y);

    // ── Специфичные (с модификаторами) — первыми. ──────────────────────
    if cfg.copy_to_clipboard && pressed(ui, &km.copy_as) {
        state.copy_as_menu = true;
        return;
    }
    if pressed(ui, &km.toggle_highlight) {
        toggle_highlight(state);
    }
    if pressed(ui, &km.doc_home) && n > 0 {
        move_cursor(source, state, cfg, 0, false, view, events);
        state.scroll_row = 0.0;
        state.navigation_viewport = None;
    }
    if pressed(ui, &km.doc_end) && n > 0 {
        move_cursor(source, state, cfg, n - 1, false, view, events);
        state.scroll_row = max_scroll_row;
        state.navigation_viewport = None;
    }
    if pressed(ui, &km.scroll_up) {
        state.scroll_by_visual(source, cfg, g.code_width_chars, n, -1.0, max_scroll_row);
    }
    if pressed(ui, &km.scroll_down) {
        state.scroll_by_visual(source, cfg, g.code_width_chars, n, 1.0, max_scroll_row);
    }
    if pressed(ui, &km.history_back) {
        history_step(source, cfg.selection, state, n, events, true);
    }
    if pressed(ui, &km.history_forward) {
        history_step(source, cfg.selection, state, n, events, false);
    }
    if pressed(ui, &km.goto) {
        state.open_goto();
        return;
    }
    if pressed(ui, &km.find) {
        events.find_requested = true;
    }
    if pressed(ui, &km.select_all) && cfg.selection == Selection::Multi {
        // Сплошной диапазон не разворачивается в отдельные индексы.
        let changed = state.selection.ranges().next() != (n > 0).then_some(0..n)
            || state.selection.ranges().nth(1).is_some();
        state.selection.replace_range(0..n);
        events.selection_changed |= changed;
    }
    if cfg.copy_to_clipboard && pressed(ui, &km.copy) {
        copy_selection(ui, source, cfg, state, events, cfg.default_copy);
    }
    if pressed(ui, &km.bookmark_toggle) {
        toggle_bookmark(source, cfg, state, events);
    }
    if pressed(ui, &km.bookmark_list) {
        state.bookmark_popup = !state.bookmark_popup;
    }
    if pressed(ui, &km.mark_list) {
        state.mark_list_popup = !state.mark_list_popup;
    }
    if cfg.font_zoom && pressed(ui, &km.font_reset) {
        state.font_size = None;
    }
    for (i, key) in SLOT_KEYS.iter().enumerate() {
        let slot = (i + 1) as u8;
        if ui.input_mut(|inp| {
            egui_mods_core::input::consume_digit_exact(inp, km.bookmark_slot_set, *key)
        }) {
            set_bookmark_slot(source, cfg, state, events, slot);
        } else if ui.input_mut(|inp| {
            egui_mods_core::input::consume_digit_exact(inp, km.bookmark_slot_goto, *key)
        }) && let Some(a) = state.bookmarks.slot(slot)
        {
            state.goto_address(a);
        }
    }

    // ── Навигация. ─────────────────────────────────────────────────────
    let shift = ui.input(|i| i.modifiers.shift);
    let cur = state.cursor_line();
    let down = pressed_count(ui, &km.down);
    if down > 0 && n > 0 {
        // saturating_add: при застрявшем autorepeat `down` может быть
        // очень большим — обычное сложение переполнит usize.
        let next = cur.map_or(0, |c| c.saturating_add(down).min(n - 1));
        move_cursor(source, state, cfg, next, shift, view, events);
    }
    let up = pressed_count(ui, &km.up);
    if up > 0 && n > 0 {
        let next = cur.map_or(0, |c| c.saturating_sub(up));
        move_cursor(source, state, cfg, next, shift, view, events);
    }
    let pd = pressed_count(ui, &km.page_down);
    if pd > 0 && n > 0 {
        let step = page.saturating_mul(pd);
        let next = cur.map_or(0, |c| c.saturating_add(step).min(n - 1));
        move_cursor(source, state, cfg, next, shift, view, events);
    }
    let pu = pressed_count(ui, &km.page_up);
    if pu > 0 && n > 0 {
        let next = cur.map_or(0, |c| c.saturating_sub(page * pu));
        move_cursor(source, state, cfg, next, shift, view, events);
    }
    if pressed(ui, &km.home) && n > 0 {
        // Home/End — в пределах видимого окна (как PgUp/PgDn по IDA).
        let first = (state.cache.first + sticky).min(n - 1);
        move_cursor(source, state, cfg, first, shift, view, events);
    }
    if pressed(ui, &km.end) && n > 0 {
        let last = last_visible_line(state, cfg, page, scroll_y, g.row_h).min(n - 1);
        move_cursor(source, state, cfg, last, shift, view, events);
    }

    // ── Действия по строке курсора. ────────────────────────────────────
    if pressed(ui, &km.follow) || pressed(ui, &km.follow_alt) {
        if let Some(line) = state.cursor_line()
            && let Some((lk, tr)) = first_link_in_line(state, line)
        {
            let text = token_text(state, line, tr).unwrap_or_default();
            follow(
                lk,
                &text,
                source,
                cfg.selection,
                state,
                events,
                g.rows_fitting,
                n,
            );
        }
    }
    if pressed(ui, &km.back) || pressed(ui, &km.back_alt) {
        history_step(source, cfg.selection, state, n, events, true);
    }
    // Прерванный черновик уже занимает единственное событие этого кадра.
    // Новую сессию разрешаем со следующего кадра, чтобы не потерять первый ввод.
    if events.edit_interrupted.is_none() && pressed(ui, &km.rename) {
        if let Some(line) = state.cursor_line() {
            let tr = hovered_symbol_token(ui, g, state, line, scroll_y)
                .or_else(|| first_symbol_token(state, line));
            if let Some(tr) = tr {
                crate::edit::begin_edit(source, cfg, state, line, EditableRole::Label, Some(tr));
            }
        }
    }
    if events.edit_interrupted.is_none()
        && (pressed(ui, &km.comment) || pressed(ui, &km.comment_alt))
    {
        if let Some(line) = state.cursor_line() {
            crate::edit::begin_edit(source, cfg, state, line, EditableRole::Comment, None);
        }
    }
    if pressed(ui, &km.xrefs) {
        if let Some(a) = state.cursor_address() {
            open_xrefs(a, source, state, events);
        }
    }
    if pressed(ui, &km.mark) {
        open_mark_popup(ui, source, cfg, state, events);
    }
    // `Shift+F3` — раньше `F3`: consume_shortcut игнорирует лишний Shift.
    if pressed(ui, &km.find_prev) {
        events.find_prev_requested = true;
    } else if pressed(ui, &km.find_next) {
        events.find_next_requested = true;
    }
    if pressed(ui, &km.goto_alt) {
        state.open_goto();
    }
}

/// Символ под указателем на строке `line`. `scroll_y` — та же
/// (с `snap_scroll` — округлённая) прокрутка, что у отрисовки кадра: по
/// сырому `scroll_row` хит-тест промахивался на долю строки.
fn hovered_symbol_token(
    ui: &Ui,
    g: &Geometry,
    state: &ListingState,
    line: usize,
    scroll_y: f32,
) -> Option<TokenRef> {
    let p = ui.input(|i| i.pointer.hover_pos())?;
    let (l, tr) = hit_token(g, state, scroll_y, p)?;
    if l != line {
        return None;
    }
    let (ln, c, _, _) = state.cache.get(l)?;
    c.token(ln, tr).filter(|t| t.symbol.is_some()).map(|_| tr)
}

fn first_symbol_token(state: &ListingState, line: usize) -> Option<TokenRef> {
    let (l, _, _, _) = state.cache.get(line)?;
    l.operands
        .iter()
        .position(|t| t.symbol.is_some() && t.editable == EditableRole::Label)
        .map(TokenRef::Operand)
}

fn toggle_highlight(state: &mut ListingState) {
    if state.highlight.locked.is_some() {
        state.highlight.locked = None;
        return;
    }
    let key = state.highlight.hover.or_else(|| {
        let line = state.cursor_line()?;
        let (l, _, _, _) = state.cache.get(line)?;
        l.operands.iter().find_map(|t| t.highlight_key)
    });
    state.highlight.locked = key;
}

/// Окно для клавиатурной навигации: сколько visual-строк влезает, сколько
/// накрыто sticky header, предел прокрутки, ширина переноса.
#[derive(Copy, Clone, Debug)]
pub(crate) struct View {
    pub page_rows: usize,
    pub sticky_rows: usize,
    pub max_scroll_row: f64,
    pub code_width_chars: usize,
    pub origin: usize,
    pub visual_offset: f64,
    pub viewport_rows: f64,
}

impl View {
    /// Окно по геометрии кадра (общее для клавиатуры и `reveal_line`).
    pub(crate) fn of_frame(g: &Geometry, max_scroll_row: f64, scroll_y: f32) -> Self {
        Self {
            page_rows: g.rows_fitting.max(1.0) as usize,
            // Sticky header накрывает верхнюю строку окна — курсор под него
            // не прячем.
            sticky_rows: usize::from(g.sticky_h > 0.0),
            max_scroll_row,
            code_width_chars: g.code_width_chars,
            origin: g.origin,
            visual_offset: f64::from(scroll_y / g.row_h),
            viewport_rows: f64::from(g.body.height() / g.row_h),
        }
    }
}

/// `ListingState::reveal_line`: прокрутить, только если строка вне окна.
/// Рядом с окном — минимальный сдвиг, далеко — строка в верхней трети (как
/// после перехода). Курсор, выделение и события не трогаются. Возвращает
/// `true`, если прокрутка изменилась.
pub(crate) fn reveal_line_in_view(
    source: &dyn ListingSource,
    state: &mut ListingState,
    cfg: &ListingConfig,
    line: usize,
    view: View,
) -> bool {
    let before = state.scroll_row;
    if view.viewport_rows < 1.0 {
        scroll_into_view(source, state, cfg, line, view);
        return state.scroll_row != before;
    }
    let distance = line as f64 - view.origin as f64
        + f64::from(state.cache.extra_rows_before(line))
        - f64::from(state.cache.extra_rows_before(view.origin))
        - view.visual_offset;
    let span = f64::from(state.line_span(source, cfg, view.code_width_chars, line));
    let page = view.page_rows.max(1) as f64;
    if distance >= view.sticky_rows as f64 && distance + span <= page {
        return false;
    }
    if distance < -page || distance > 2.0 * page {
        let n = source.line_count();
        state.scroll_row = line as f64;
        state.scroll_by_visual(
            source,
            cfg,
            view.code_width_chars,
            n,
            -(page / 3.0).floor(),
            n as f64,
        );
        state.scroll_row = state.scroll_row.clamp(0.0, view.max_scroll_row);
    } else {
        scroll_into_view(source, state, cfg, line, view);
    }
    state.navigation_viewport = None;
    state.scroll_row != before
}

/// Переместить курсор клавиатурой: выделение (Shift — растянуть),
/// прокрутка «догоняет» курсор минимально.
///
/// «Влезает ли строка в окно» считается в visual-строках: перенесённый
/// комментарий (`wrap_comments`) занимает несколько `row_h`, и счёт по
/// одной строке на индекс уводил курсор за нижний край.
pub(crate) fn move_cursor(
    source: &dyn ListingSource,
    state: &mut ListingState,
    cfg: &ListingConfig,
    line: usize,
    extend: bool,
    view: View,
    events: &mut ListingEvents,
) {
    state.navigation_viewport = None;
    if extend && cfg.selection == Selection::Multi {
        events.selection_changed |= state.selection.range_to(line);
        state.char_selection_origin = None;
        state.char_sel = None;
    } else {
        select_on_navigation(state, cfg.selection, line, events);
    }
    let addr = line_address(source, line, state);
    if state.set_cursor(line, addr) {
        events.cursor_moved = Some(line);
    }
    scroll_into_view(source, state, cfg, line, view);
}

/// Минимально прокрутить так, чтобы строка `line` была видна целиком (под
/// sticky header не прячется). Курсор и выделение не трогает.
pub(crate) fn scroll_into_view(
    source: &dyn ListingSource,
    state: &mut ListingState,
    cfg: &ListingConfig,
    line: usize,
    view: View,
) {
    let View {
        page_rows,
        sticky_rows,
        max_scroll_row,
        code_width_chars,
        origin,
        visual_offset,
        viewport_rows,
    } = view;
    if viewport_rows < 1.0 {
        let span = f64::from(state.line_span(source, cfg, code_width_chars, line));
        state.scroll_row =
            (line as f64 + (1.0 - viewport_rows) * 0.5 / span).clamp(0.0, max_scroll_row);
        return;
    }
    // Видимое окно для курсора: без строк под sticky header.
    let n = source.line_count();
    let distance = line as f64 - origin as f64 + f64::from(state.cache.extra_rows_before(line))
        - f64::from(state.cache.extra_rows_before(origin))
        - visual_offset;
    if distance < sticky_rows as f64 {
        state.scroll_row = line as f64;
        state.scroll_by_visual(
            source,
            cfg,
            code_width_chars,
            n,
            -(sticky_rows as f64),
            n as f64,
        );
        state.scroll_row = state.scroll_row.clamp(0.0, max_scroll_row);
        return;
    }
    // Минимальная верхняя строка, при которой `line` видна целиком: идём
    // от неё вверх, пока суммарная высота помещается в страницу. Без
    // переноса — ровно `line - (page_rows - 1)`.
    let span = state.line_span(source, cfg, code_width_chars, line);
    if distance + f64::from(span) > page_rows.max(1) as f64 {
        state.scroll_row = line as f64;
        let before = page_rows.max(1).saturating_sub(span as usize);
        state.scroll_by_visual(source, cfg, code_width_chars, n, -(before as f64), n as f64);
        state.scroll_row = state.scroll_row.clamp(0.0, max_scroll_row);
    }
}

/// Последняя строка, чья первая visual-строка видна в окне кэша (`End`):
/// с переносом комментариев кэш окна длиннее видимой части.
fn last_visible_line(
    state: &ListingState,
    cfg: &ListingConfig,
    page_rows: usize,
    scroll_y: f32,
    row_h: f32,
) -> usize {
    let c = &state.cache;
    let end = c.range().end.saturating_sub(1);
    if !cfg.wrap_comments {
        return end;
    }
    let mut acc = -f64::from(scroll_y / row_h);
    let mut last = c.first;
    for k in 0..c.len() {
        if acc >= page_rows.max(1) as f64 {
            break;
        }
        last = c.first + k;
        acc += f64::from(c.row_span(k));
    }
    last.min(end)
}

// ─── Копирование и закладки ───────────────────────────────────────────

/// Скопировать выделение (char-selection приоритетнее строк) в буфер
/// обмена в формате `format`.
pub(crate) fn copy_selection(
    ui: &Ui,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    events: &mut ListingEvents,
    format: crate::config::CopyFormat,
) {
    crate::bulk::start_copy(ui, source, cfg, state, events, format);
}

fn cursor_label(
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    line: usize,
) -> String {
    if state.cache.slot(line).is_none() {
        state.probe(source, line, cfg);
    }
    // Логический текст: подпись закладки не зависит от ширины окна.
    match state.cache.get(line) {
        Some((_, c, _, _)) => c.unwrapped().trim().to_owned(),
        None => state.probe_code.unwrapped().trim().to_owned(),
    }
}

fn toggle_bookmark(
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    events: &mut ListingEvents,
) {
    let Some(line) = state.cursor_line() else {
        return;
    };
    let Some(addr) = state.cursor_address() else {
        return;
    };
    let label = cursor_label(source, cfg, state, line);
    toggle_bookmark_at(state, events, addr, &label);
}

/// Переключить закладку адреса и сообщить приложению.
pub(crate) fn toggle_bookmark_at(
    state: &mut ListingState,
    events: &mut ListingEvents,
    addr: u64,
    label: &str,
) {
    let added = state.bookmarks.toggle(addr, label);
    events.bookmark_toggled = Some((addr, added));
    push_bookmark_change(state, events, addr);
}

/// Удалить закладку адреса и сообщить приложению.
pub(crate) fn remove_bookmark_at(state: &mut ListingState, events: &mut ListingEvents, addr: u64) {
    if state.bookmarks.remove(addr) {
        events.bookmark_toggled = Some((addr, false));
        push_bookmark_change(state, events, addr);
    }
}

fn push_bookmark_change(state: &ListingState, events: &mut ListingEvents, addr: u64) {
    events.bookmark_changes.push(crate::events::BookmarkChange {
        addr,
        entry: state.bookmarks.get(addr).cloned(),
    });
}

fn set_bookmark_slot(
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    events: &mut ListingEvents,
    slot: u8,
) {
    let Some(line) = state.cursor_line() else {
        return;
    };
    let Some(addr) = state.cursor_address() else {
        return;
    };
    let label = cursor_label(source, cfg, state, line);
    let previous = state.bookmarks.slot(slot);
    if previous == Some(addr) {
        return;
    }
    let added = !state.bookmarks.contains(addr);
    state.bookmarks.set_slot(slot, addr, &label);
    if added {
        events.bookmark_toggled = Some((addr, true));
    }
    if let Some(previous) = previous {
        push_bookmark_change(state, events, previous);
    }
    push_bookmark_change(state, events, addr);
}
