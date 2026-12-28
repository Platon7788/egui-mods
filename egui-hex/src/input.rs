//! Ввод: мышь (клики, drag-выделение, скроллбар, overview), клавиатура
//! (навигация, хоткеи, правка ниблами/символами, вставка).
//!
//! Порядок проверки хоткеев — от специфичных к общим: egui
//! `consume_shortcut` игнорирует «лишние» Shift/Alt.

use egui::{Event, KeyboardShortcut, Pos2, Response, Ui};

use crate::clipboard::{CopyOutcome, CopyRejection, format_bytes_masked, parse_paste};
use crate::config::{CopyFormat, EditMode, HexConfig};
use crate::events::{
    Column, DraftReadStatus, EditInterruptReason, HexEditDraft, HexEvents, HexTarget,
    InterruptedEdit,
};
use crate::keymap::{KeyMap, SLOT_KEYS};
use crate::layout::{Geometry, Hit};
use crate::regions::HexRegions;
use crate::render::scrollbar_rects;
use crate::rowmap::{RowKind, RowMap};
use crate::scroll::ScrollPos;
use crate::source::HexSource;
use crate::state::{Drag, EditState, HexState, Pending, ScrollAlign};
use crate::theme::HexTheme;
use crate::undo::EditKind;
use crate::view::HexView;
use crate::widget::{scroll_target, scroll_to_row};

/// Контекст кадра для подсистем ввода/overlays.
pub(crate) struct FrameCtx<'a> {
    pub g: &'a Geometry,
    pub cfg: &'a HexConfig,
    pub theme: &'a HexTheme,
    pub keymap: &'a KeyMap,
    pub source: &'a dyn HexSource,
    pub regions: &'a HexRegions,
    pub view: &'a dyn HexView,
    pub len: u64,
    pub base: u64,
    pub now: f64,
    pub first: u64,
    pub frac: f32,
    pub last: u64,
    /// Карта строк режима `collapse_holes` (`None` — обычная сетка). Тогда
    /// `first`/`last` — дисплейные строки.
    pub map: Option<&'a RowMap>,
    pub max_scroll: ScrollPos,
    pub rows_fitting: f32,
}

impl FrameCtx<'_> {
    /// Шаг курсора в активной колонке.
    #[inline]
    fn step(&self, column: Column) -> u64 {
        match column {
            Column::Data => self.g.unit_bytes as u64,
            Column::Text => 1,
        }
    }

    /// Начало юнита для смещения.
    #[inline]
    fn unit_start(&self, off: u64, column: Column) -> u64 {
        let s = self.step(column);
        off - off % s
    }

    /// Hit-test с учётом сжатия дырок: дисплейные строки переводятся в
    /// строки сетки, строка-разделитель — `Hit::Empty`.
    pub(crate) fn hit(&self, p: Pos2) -> Hit {
        let Some(m) = self.map else {
            return self.g.hit(p, self.first, self.frac, self.len);
        };
        let bpr = self.g.bpr as u64;
        let grid = |row_off: u64| -> Option<(u64, u64)> {
            match m.kind(row_off / bpr)? {
                RowKind::Data(gr) => Some((gr * bpr, row_off % bpr)),
                RowKind::Gap(_) => None,
            }
        };
        // `len = u64::MAX`: отсечение и зажим по длине — после перевода.
        match self.g.hit(p, self.first, self.frac, u64::MAX) {
            Hit::Cell {
                offset,
                column,
                nibble_hi,
                exact,
            } => {
                let Some((row_off, in_row)) = grid(offset) else {
                    return Hit::Empty;
                };
                let off = row_off + in_row;
                let (offset, exact) = if off < self.len {
                    (off, exact)
                } else if column == Column::Text {
                    (self.len - 1, false)
                } else {
                    let ub = self.g.unit_bytes as u64;
                    (row_off + (self.len - 1 - row_off) / ub * ub, false)
                };
                Hit::Cell {
                    offset,
                    column,
                    nibble_hi,
                    exact,
                }
            }
            Hit::Address(row_off) => match grid(row_off) {
                Some((r, _)) if r < self.len => Hit::Address(r),
                _ => Hit::Empty,
            },
            other => other,
        }
    }

    /// Сдвиг на `rows` строк вверх/вниз с сохранением колонки (со сжатием
    /// дырок — по дисплейным строкам, разделители перешагиваются).
    /// `None` — сжатия нет, считает вызывающий.
    fn vmove(&self, cur: u64, rows: i64) -> Option<u64> {
        let m = self.map?;
        let bpr = self.g.bpr as u64;
        let d = i128::from(m.display_of(cur / bpr)) + i128::from(rows);
        let mut d = d.clamp(0, i128::from(m.total().saturating_sub(1))) as u64;
        if let Some(RowKind::Gap(_)) = m.kind(d) {
            d = if rows < 0 { d - 1 } else { d + 1 };
        }
        let Some(RowKind::Data(gr)) = m.kind(d) else {
            return Some(cur);
        };
        Some((gr * bpr + cur % bpr).min(self.len.saturating_sub(1)))
    }

    /// Адрес смещения.
    #[inline]
    pub(crate) fn addr(&self, off: u64) -> u64 {
        self.base.wrapping_add(off)
    }
}

/// Выделение от якоря `a` до цели `t` (оба — начала юнитов шага `step`),
/// включая юнит цели: `[min, max + step)`, зажатое в `len`.
#[inline]
fn span_between(a: u64, t: u64, step: u64, len: u64) -> (u64, u64) {
    if t >= a {
        (a, t.saturating_add(step).min(len))
    } else {
        (t, a.saturating_add(step).min(len))
    }
}

fn pressed(ui: &mut Ui, s: &KeyboardShortcut) -> bool {
    ui.input_mut(|i| i.consume_shortcut(s))
}

fn pressed_count(ui: &mut Ui, s: &KeyboardShortcut) -> usize {
    ui.input_mut(|i| i.count_and_consume_key(s.modifiers, s.logical_key))
}

// ─── Курсор и выделение ───────────────────────────────────────────────

/// Показать строку курсора (минимальный сдвиг).
fn ensure_cursor_visible(ctx: &FrameCtx<'_>, state: &mut HexState) {
    if ctx.len == 0 {
        return;
    }
    let row = state.cursor / ctx.g.bpr as u64;
    let target = scroll_target(
        state,
        ctx.rows_fitting,
        row,
        ScrollAlign::Nearest,
        ctx.max_scroll,
    );
    scroll_to_row(state, ctx.cfg, target, ctx.now);
}

/// Переместить курсор; `extend` — растянуть выделение от якоря.
pub(crate) fn move_cursor(
    ctx: &FrameCtx<'_>,
    state: &mut HexState,
    events: &mut HexEvents,
    target: u64,
    extend: bool,
) {
    if ctx.len == 0 {
        return;
    }
    commit_pending_nibble(ctx, state, events);
    let target = target.min(ctx.len - 1);
    // Со сжатием дырок курсор не уходит в скрытую строку: ближайшая читаемая
    // в сторону движения.
    let target = ctx.map.map_or(target, |m| {
        m.snap_dir(target, target >= state.cursor).min(ctx.len - 1)
    });
    let target = ctx.unit_start(target, state.column);
    let step = ctx.step(state.column);
    if extend {
        let a = ctx.unit_start(state.anchor.min(ctx.len - 1), state.column);
        let new_sel = Some(span_between(a, target, step, ctx.len));
        if state.sel != new_sel {
            state.sel = new_sel;
            events.selection_changed = true;
        }
    } else {
        state.anchor = target;
        if state.sel.is_some() {
            state.sel = None;
            events.selection_changed = true;
        }
    }
    if state.cursor != target {
        state.cursor = target;
        events.cursor_moved = Some(ctx.addr(target));
        if state.editing.is_some() {
            state.undo.break_coalescing();
        }
    }
    ensure_cursor_visible(ctx, state);
}

/// Прервать потерявший валидность draft до любых UI-правок и навигации.
pub(crate) fn reconcile_edit(
    source: &dyn HexSource,
    cfg: &HexConfig,
    state: &mut HexState,
    events: &mut HexEvents,
) {
    let editable = match state.column {
        Column::Data => cfg.data_editable(),
        Column::Text => cfg.text_editable(),
    };
    if let Some(draft) = state.edit_draft() {
        let reason = if draft.source_len != source.len()
            || draft.source_base != source.base()
            || draft.source_version != source.version()
        {
            Some(EditInterruptReason::SourceChanged)
        } else if draft.offset != state.cursor || state.column != Column::Data {
            Some(EditInterruptReason::TargetChanged)
        } else if !editable {
            Some(EditInterruptReason::PermissionRevoked)
        } else {
            None
        };
        if let Some(reason) = reason {
            if let Some(editing) = state.editing.as_mut() {
                editing.nibble = None;
            }
            events
                .interrupted_edits
                .push(InterruptedEdit { draft, reason });
            state.undo.break_coalescing();
        }
    }
    if !editable && state.editing.take().is_some() {
        state.undo.break_coalescing();
    }
}

/// Закоммитить одиночный верхний нибл (уход с байта), только если его
/// происхождение и текущие права всё ещё валидны.
pub(crate) fn commit_pending_nibble(
    ctx: &FrameCtx<'_>,
    state: &mut HexState,
    events: &mut HexEvents,
) {
    commit_nibble(ctx.source, ctx.cfg, ctx.len, ctx.now, state, events);
}

/// [`commit_pending_nibble`] без контекста кадра — для отложенных переходов,
/// которые исполняются до ввода.
pub(crate) fn commit_nibble(
    source: &dyn HexSource,
    cfg: &HexConfig,
    len: u64,
    now: f64,
    state: &mut HexState,
    events: &mut HexEvents,
) {
    reconcile_edit(source, cfg, state, events);
    let Some(es) = state.editing.as_mut() else {
        return;
    };
    let Some(draft) = es.nibble.take() else {
        return;
    };
    if state.cursor >= len {
        return;
    }
    let cur = state.byte_at(source, state.cursor).unwrap_or(0);
    let new = (draft.high_nibble << 4) | (cur & 0x0F);
    match state.write_bytes_kind_checked(
        source,
        state.cursor,
        &[new],
        EditKind::Hex,
        now,
        Some((draft.source_len, draft.source_base, draft.source_version)),
    ) {
        Ok(changed) => events.patches_changed |= changed,
        Err(()) => interrupt_raced_draft(state, events, draft),
    }
}

fn interrupt_raced_draft(state: &mut HexState, events: &mut HexEvents, mut draft: HexEditDraft) {
    draft.read_status = DraftReadStatus::Raced;
    draft.previous_byte = None;
    events.interrupted_edits.push(InterruptedEdit {
        draft,
        reason: EditInterruptReason::SourceChanged,
    });
    state.undo.break_coalescing();
}

fn enter_edit(ctx: &FrameCtx<'_>, state: &mut HexState) -> bool {
    let ok = match state.column {
        Column::Data => ctx.cfg.data_editable(),
        Column::Text => ctx.cfg.text_editable(),
    };
    if ok && ctx.len > 0 {
        state.editing = Some(EditState::default());
        state.last_edit_time = ctx.now;
    }
    ok
}

fn leave_edit(ctx: &FrameCtx<'_>, state: &mut HexState, events: &mut HexEvents) {
    commit_pending_nibble(ctx, state, events);
    state.editing = None;
    state.undo.break_coalescing();
}

/// Выделить регион верхнего слоя в смещении.
fn select_region_at(
    ctx: &FrameCtx<'_>,
    state: &mut HexState,
    events: &mut HexEvents,
    off: u64,
) -> bool {
    let Some(id) = ctx.regions.at(ctx.addr(off)) else {
        return false;
    };
    let Some(r) = ctx.regions.get(id) else {
        return false;
    };
    // Зажим, а не `wrapping_sub`: регион, начинающийся ниже базы, иначе
    // «заворачивался» и не выделялся.
    let Some(span) = r.offsets_in(ctx.base, ctx.len) else {
        return false;
    };
    let (lo, hi) = (span.start, span.end);
    state.sel = Some((lo, hi));
    state.anchor = lo;
    state.cursor = lo;
    events.selection_changed = true;
    events.cursor_moved = Some(ctx.addr(lo));
    true
}

/// Выделить `[lo, hi)`.
fn select_range(
    ctx: &FrameCtx<'_>,
    state: &mut HexState,
    events: &mut HexEvents,
    lo: u64,
    hi: u64,
) {
    let hi = hi.min(ctx.len);
    if hi <= lo {
        return;
    }
    state.sel = Some((lo, hi));
    state.anchor = lo;
    state.cursor = lo;
    events.selection_changed = true;
    events.cursor_moved = Some(ctx.addr(lo));
}

/// Переход по детектированному указателю под курсором.
fn follow_pointer_at(state: &HexState, events: &mut HexEvents, off: u64) -> bool {
    let Some(p) = state.pointer_at(off) else {
        return false;
    };
    events.follow = Some(p.value);
    true
}

// ─── Копирование / вставка ────────────────────────────────────────────

/// Текст копирования: выделение или байт (юнит) под курсором в формате
/// `fmt`. Единый путь для Ctrl+C, «Копировать как», `HexState::copy_as` и
/// `HexState::request_copy`. `bpr` — байт в строке для `HexDump`.
///
/// Недоступные байты (дырки источника без патча) в hex-форматах пишутся
/// как `??` (`had_holes`), остальные форматы отказывают
/// ([`CopyRejection::Holes`]) — выдуманные нули не копируются.
pub(crate) fn copy_payload(
    source: &dyn HexSource,
    cfg: &HexConfig,
    state: &HexState,
    fmt: CopyFormat,
    bpr: usize,
) -> Result<CopyOutcome, CopyRejection> {
    let len = source.len();
    if len == 0 {
        return Err(CopyRejection::Nothing);
    }
    let step = match state.column {
        Column::Data => cfg.unit.bytes() as u64,
        Column::Text => 1,
    };
    let (lo, hi) = state
        .sel
        .unwrap_or((state.cursor, state.cursor.saturating_add(step)));
    let hi = hi.min(len);
    if hi <= lo {
        return Err(CopyRejection::Nothing);
    }
    // Больше предела — копируется начало, потребителю сообщается.
    let limit = cfg.copy_limit.max(1);
    let (hi, truncated) = if hi - lo > limit {
        (lo + limit, true)
    } else {
        (hi, false)
    };
    let n = usize::try_from(hi - lo).map_err(|_| CopyRejection::Nothing)?;
    let mut buf = vec![0u8; n];
    let mut valid = vec![false; n];
    state.read_patched_valid(source, lo, &mut buf, &mut valid);
    let had_holes = valid.iter().any(|&v| !v);
    let text = format_bytes_masked(
        &buf,
        had_holes.then_some(valid.as_slice()),
        fmt,
        cfg.uppercase,
        cfg.text_encoding,
        source.base().wrapping_add(lo),
        bpr,
    )
    .ok_or(CopyRejection::Holes)?;
    Ok(CopyOutcome {
        text,
        truncated,
        had_holes,
    })
}

/// Скопировать выделение (или байт под курсором) в буфер.
pub(crate) fn copy_selection(
    ui: &Ui,
    ctx: &FrameCtx<'_>,
    state: &HexState,
    events: &mut HexEvents,
    fmt: CopyFormat,
) {
    match copy_payload(ctx.source, ctx.cfg, state, fmt, ctx.g.bpr) {
        Ok(out) => {
            events.copy_truncated |= out.truncated;
            events.copy_had_holes |= out.had_holes;
            ui.ctx().copy_text(out.text);
            events.copied = true;
        }
        Err(CopyRejection::Nothing) => {}
        Err(r) => events.copy_rejected = Some(r),
    }
}

/// Вставить поверх с курсора.
pub(crate) fn paste_text(
    ctx: &FrameCtx<'_>,
    state: &mut HexState,
    events: &mut HexEvents,
    text: &str,
) {
    if ctx.cfg.edit == EditMode::ReadOnly || ctx.len == 0 {
        return;
    }
    // Предел — до разбора: hex-текст длиннее байт максимум втрое.
    if text.len() / 3 > ctx.cfg.paste_limit {
        events.paste_rejected = true;
        return;
    }
    // Колонка решает, как понимать текст: «Cafe» в текстовой колонке —
    // символы, а не байты `CA FE`.
    let Ok(bytes) = parse_paste(text, ctx.cfg.text_encoding, state.column) else {
        events.paste_rejected = true;
        return;
    };
    if bytes.is_empty() {
        return;
    }
    if bytes.len() > ctx.cfg.paste_limit {
        events.paste_rejected = true;
        return;
    }
    // Вставка в выделение — не длиннее выделения.
    let start = state.sel.map_or(state.cursor, |(lo, _)| lo);
    let max = state
        .sel
        .map_or(bytes.len() as u64, |(lo, hi)| (hi - lo).max(1))
        .min(ctx.len - start);
    let n = (bytes.len() as u64).min(max) as usize;
    if state.write_bytes_kind(ctx.source, start, &bytes[..n], EditKind::Paste, ctx.now) {
        events.patches_changed = true;
    }
    let end = start + n as u64;
    state.sel = Some((start, end));
    state.anchor = start;
    state.cursor = (end - 1).min(ctx.len - 1);
    events.selection_changed = true;
    events.cursor_moved = Some(ctx.addr(state.cursor));
}

// ─── История ──────────────────────────────────────────────────────────

fn history_step(ctx: &FrameCtx<'_>, state: &mut HexState, events: &mut HexEvents, back: bool) {
    let cur = state.anchor_now(ctx.base, ctx.g.bpr);
    // Точка вне источника (источник сменился) пропускается, но не теряется.
    // Не подошла ни одна — история на месте, хост узнаёт адрес ближайшей.
    let (base, len) = (ctx.base, ctx.len);
    let offset_of = |a: &egui_mods_core::Anchor| {
        let off = a.address.wrapping_sub(base);
        (off < len).then_some(off)
    };
    let step = if back {
        state.history.back_resolved(cur, offset_of)
    } else {
        state.history.forward_resolved(cur, offset_of)
    };
    let Some((a, off)) = step else {
        let nearest = if back {
            state.history.peek_back()
        } else {
            state.history.peek_forward()
        };
        if let Some(a) = nearest {
            events.goto_out_of_range = Some(a.address);
        }
        return;
    };
    commit_pending_nibble(ctx, state, events);
    state.cursor = off;
    state.anchor = off;
    state.sel = None;
    state.editing = None;
    events.cursor_moved = Some(a.address);
    events.navigated = Some(a.address);
    events.selection_changed = true;
    // Восстановить сдвиг строки курсора от верха.
    let row = state.display_row(off / ctx.g.bpr as u64);
    let target =
        ScrollPos::at_row(row.saturating_sub(a.viewport_offset as u64)).min(ctx.max_scroll);
    scroll_to_row(state, ctx.cfg, target, ctx.now);
}

// ─── Мышь ─────────────────────────────────────────────────────────────

/// Цель контекстного меню по hit-test.
fn context_target(ctx: &FrameCtx<'_>, state: &HexState, hit: Hit) -> HexTarget {
    match hit {
        Hit::Cell { offset, .. } => HexTarget::Byte {
            addr: ctx.addr(offset),
            region: ctx.regions.at(ctx.addr(offset)),
        },
        Hit::Address(row_off) => HexTarget::Address(ctx.addr(row_off)),
        Hit::Overview(t) => HexTarget::Overview(ctx.addr(state.overview.offset_at(t))),
        Hit::Header => HexTarget::Header,
        Hit::Scrollbar | Hit::Empty => HexTarget::Empty,
    }
}

/// Форматировать адрес как литерал `0x…` по ширине колонки.
fn address_literal(ctx: &FrameCtx<'_>, addr: u64) -> String {
    let d = ctx.g.addr_digits;
    if ctx.cfg.uppercase {
        format!("0x{addr:0d$X}")
    } else {
        format!("0x{addr:0d$x}")
    }
}

/// Скорость автопрокрутки при выделении мышью за краем (строк/с).
const AUTOSCROLL_RPS: f64 = 30.0;

pub(crate) fn handle_pointer(
    ui: &mut Ui,
    resp: &Response,
    ctx: &FrameCtx<'_>,
    state: &mut HexState,
    events: &mut HexEvents,
) {
    let g = ctx.g;
    let hover_pos = ui.input(|i| i.pointer.hover_pos());
    let overlay = state.overlay_open();
    state.hover = match hover_pos {
        Some(p) if !overlay && ui.rect_contains_pointer(g.outer) => Some(ctx.hit(p)),
        _ => None,
    };
    if overlay {
        return;
    }
    let modifiers = ui.input(|i| i.modifiers);
    let press = ui.input(|i| i.pointer.press_origin());
    let ipos = resp.interact_pointer_pos().or(hover_pos);

    // ── Drag: начало ─────────────────────────────────────────────────
    if resp.drag_started_by(egui::PointerButton::Primary) {
        let p = press.or(ipos).unwrap_or(Pos2::ZERO);
        state.drag = match ctx.hit(p) {
            Hit::Scrollbar => {
                let grab = scrollbar_rects(g, state.scroll, ctx.max_scroll)
                    .map(|(_, thumb)| {
                        if thumb.contains(p) {
                            p.y - thumb.top()
                        } else {
                            thumb.height() * 0.5
                        }
                    })
                    .unwrap_or(0.0);
                Some(Drag::Scrollbar(grab))
            }
            Hit::Overview(_) => Some(Drag::Overview),
            Hit::Cell { offset, column, .. } => {
                commit_pending_nibble(ctx, state, events);
                if state.column != column {
                    state.editing = None;
                }
                state.column = column;
                let a = ctx.unit_start(offset, column);
                if modifiers.shift {
                    // Shift+drag — продолжаем от старого якоря.
                } else {
                    state.anchor = a;
                }
                Some(Drag::Select)
            }
            Hit::Address(row_off) => {
                commit_pending_nibble(ctx, state, events);
                state.editing = None;
                state.anchor = row_off;
                Some(Drag::Select)
            }
            _ => None,
        };
        state.scroll_anim = None;
    }

    // ── Drag: продолжение ────────────────────────────────────────────
    // Последняя позиция может прийти только вместе с release; ownership
    // подтверждён сохранённым drag, чужое отпускание не начинает выделение.
    if (resp.dragged_by(egui::PointerButton::Primary)
        || resp.drag_stopped_by(egui::PointerButton::Primary))
        && let Some(d) = state.drag
        && let Some(p) = ipos
    {
        match d {
            Drag::Scrollbar(grab) => {
                if let Some((track, thumb)) = scrollbar_rects(g, state.scroll, ctx.max_scroll) {
                    let span = (track.height() - thumb.height()).max(1.0);
                    let t = ((p.y - grab - track.top()) / span).clamp(0.0, 1.0);
                    state.scroll_anim = None;
                    state.scroll = ScrollPos::from_ratio(f64::from(t), ctx.max_scroll);
                }
            }
            Drag::Overview => {
                if let Some(ov) = g.overview {
                    let t = ((p.y - ov.top()) / ov.height().max(1.0)).clamp(0.0, 1.0);
                    let off = state.overview.offset_at(t);
                    let row = off / g.bpr as u64;
                    state.scroll_anim = None;
                    state.scroll = scroll_target(
                        state,
                        ctx.rows_fitting,
                        row,
                        ScrollAlign::Center,
                        ctx.max_scroll,
                    );
                }
            }
            Drag::Select => {
                // Зажим в body: выше/ниже — автопрокрутка.
                let mut q = p;
                let above = p.y < g.body.top();
                let below = p.y >= g.body.bottom();
                q.y = q.y.clamp(g.body.top(), g.body.bottom() - 0.01);
                q.x = q.x.clamp(
                    g.data_x,
                    g.text_x.map_or(g.data_right(), |tx| tx + g.text_w) - 0.01,
                );
                if above || below {
                    state.scroll_anim = None;
                    let rps = if above {
                        -AUTOSCROLL_RPS
                    } else {
                        AUTOSCROLL_RPS
                    };
                    let next = state
                        .scroll
                        .add_rows(egui_mods_core::scroll::autoscroll_rows(ui, rps))
                        .min(ctx.max_scroll);
                    // У предела кадры не просим: тянуть больше некуда.
                    if next != state.scroll {
                        state.scroll = next;
                        ui.ctx().request_repaint();
                    }
                }
                if let Hit::Cell { offset, column, .. } = ctx.hit(q) {
                    let step = ctx.step(column);
                    let off = ctx.unit_start(offset, column);
                    let a = state.anchor.min(ctx.len.saturating_sub(1));
                    let new_sel = Some(span_between(a, off, step, ctx.len));
                    if state.sel != new_sel {
                        state.sel = new_sel;
                        events.selection_changed = true;
                    }
                    if state.cursor != off {
                        state.cursor = off;
                        events.cursor_moved = Some(ctx.addr(off));
                    }
                }
            }
        }
    }
    if resp.drag_stopped() {
        state.drag = None;
    }

    // ── Клики ────────────────────────────────────────────────────────
    let Some(p) = ipos else { return };
    let hit = ctx.hit(p);

    if resp.secondary_clicked() {
        if let Hit::Cell { offset, column, .. } = hit
            && state.sel.is_none_or(|(lo, hi)| offset < lo || offset >= hi)
        {
            commit_pending_nibble(ctx, state, events);
            if state.column != column {
                state.editing = None;
            }
            state.column = column;
            let off = ctx.unit_start(offset, column);
            // Прежнее выделение здесь ни при чём: пункты меню («Копировать»)
            // относятся к байту под указателем.
            if state.sel.take().is_some() {
                events.selection_changed = true;
            }
            if state.cursor != off && state.editing.is_some() {
                state.undo.break_coalescing();
            }
            state.cursor = off;
            state.anchor = off;
            events.cursor_moved = Some(ctx.addr(off));
        }
        events.context = Some((context_target(ctx, state, hit), p));
        return;
    }

    if resp.clicked() {
        match hit {
            Hit::Cell { offset, column, .. } => {
                commit_pending_nibble(ctx, state, events);
                events.clicked = Some((ctx.addr(offset), column));
                if state.column != column {
                    state.editing = None;
                }
                state.column = column;
                let off = ctx.unit_start(offset, column);
                if modifiers.shift {
                    let step = ctx.step(column);
                    let a = ctx.unit_start(state.anchor.min(ctx.len - 1), column);
                    state.sel = Some(span_between(a, off, step, ctx.len));
                    events.selection_changed = true;
                } else {
                    state.anchor = off;
                    if state.sel.is_some() {
                        state.sel = None;
                        events.selection_changed = true;
                    }
                }
                if state.cursor != off {
                    if state.editing.is_some() {
                        state.undo.break_coalescing();
                    }
                    state.cursor = off;
                    events.cursor_moved = Some(ctx.addr(off));
                }
            }
            Hit::Address(row_off) => {
                commit_pending_nibble(ctx, state, events);
                state.editing = None;
                if modifiers.shift {
                    // Строка целиком: цель — последний байт строки.
                    let a = state.anchor.min(ctx.len.saturating_sub(1));
                    let t = if row_off >= a {
                        row_off.saturating_add(g.bpr as u64 - 1)
                    } else {
                        row_off
                    };
                    state.sel = Some(span_between(a, t, 1, ctx.len));
                } else {
                    state.anchor = row_off;
                    state.sel = None;
                }
                events.selection_changed = true;
                if state.cursor != row_off {
                    state.cursor = row_off;
                    events.cursor_moved = Some(ctx.addr(row_off));
                }
            }
            Hit::Scrollbar => {
                if let Some((_, thumb)) = scrollbar_rects(g, state.scroll, ctx.max_scroll)
                    && !thumb.contains(p)
                {
                    let page = f64::from(ctx.rows_fitting.floor().max(1.0));
                    let delta = if p.y < thumb.top() { -page } else { page };
                    let target = state.scroll.add_rows(delta).min(ctx.max_scroll);
                    scroll_to_row(state, ctx.cfg, target, ctx.now);
                }
            }
            Hit::Overview(t) => {
                let off = state.overview.offset_at(t);
                state.pending = Some(Pending::Scroll {
                    offset: off,
                    align: ScrollAlign::Center,
                });
            }
            Hit::Header | Hit::Empty => {}
        }
    }

    if resp.double_clicked() {
        match hit {
            Hit::Cell { offset, .. } => {
                events.double_clicked = Some((ctx.addr(offset), state.column));
                if modifiers.command {
                    select_region_at(ctx, state, events, offset);
                } else if ctx.cfg.edit == EditMode::Explicit && enter_edit(ctx, state) {
                    state.sel = None;
                } else if !select_region_at(ctx, state, events, offset) {
                    // Группа (или юнит, если групп нет).
                    let gb = u64::from(ctx.cfg.group_bytes).max(g.unit_bytes as u64);
                    let lo = offset - offset % gb;
                    select_range(ctx, state, events, lo, lo.saturating_add(gb));
                }
            }
            Hit::Address(row_off) => {
                let lit = address_literal(ctx, ctx.addr(row_off));
                ui.ctx().copy_text(lit);
                events.copied = true;
                state.flash = Some(crate::state::Flash {
                    lo: row_off,
                    hi: row_off.saturating_add(g.bpr as u64).min(ctx.len),
                    t0: ctx.now,
                });
            }
            _ => {}
        }
    }

    if resp.triple_clicked()
        && let Hit::Cell { offset, .. } = hit
    {
        let lo = offset - offset % g.bpr as u64;
        select_range(ctx, state, events, lo, lo.saturating_add(g.bpr as u64));
    }
}

// ─── Клавиатура ───────────────────────────────────────────────────────

pub(crate) fn handle_keyboard(
    ui: &mut Ui,
    ctx: &FrameCtx<'_>,
    state: &mut HexState,
    events: &mut HexEvents,
) {
    let km = ctx.keymap;
    let cfg = ctx.cfg;
    let len = ctx.len;
    let bpr = ctx.g.bpr as u64;

    // ── Esc: правка → выделение. ─────────────────────────────────────
    if pressed(ui, &km.cancel) {
        if state.editing.is_some() {
            // Esc отбрасывает незакоммиченный нибл.
            if let Some(es) = state.editing.as_mut() {
                es.nibble = None;
            }
            state.editing = None;
            state.undo.break_coalescing();
        } else if state.sel.is_some() {
            state.sel = None;
            state.anchor = state.cursor;
            events.selection_changed = true;
        }
    }

    // ── Хоткеи (специфичные раньше общих). ───────────────────────────
    if pressed(ui, &km.history_back) {
        history_step(ctx, state, events, true);
    }
    if pressed(ui, &km.history_forward) {
        history_step(ctx, state, events, false);
    }
    if pressed(ui, &km.copy_as) {
        state.copy_popup = true;
    }
    let native_copy = ui.input_mut(|input| {
        let mut found = false;
        input.events.retain(|event| {
            let consume = matches!(event, Event::Copy);
            found |= consume;
            !consume
        });
        found
    });
    // Custom KeyMap остаётся источником keyboard binding; native Copy
    // не зависит от модификаторов и объединяется с fallback в одну выдачу.
    let keyboard_copy = if km.copy == KeyMap::default().copy {
        egui_mods_core::input::take_copy_request(ui)
    } else {
        pressed(ui, &km.copy)
    };
    if native_copy || keyboard_copy {
        copy_selection(ui, ctx, state, events, cfg.copy_format);
    }
    if cfg.edit != EditMode::ReadOnly && (pressed(ui, &km.redo_alt) || pressed(ui, &km.redo)) {
        if state.redo(ctx.source) {
            events.patches_changed = true;
            events.cursor_moved = Some(ctx.addr(state.cursor));
            ensure_cursor_visible(ctx, state);
        }
    } else if cfg.edit != EditMode::ReadOnly && pressed(ui, &km.undo) {
        // Недопечатанный байт отменяется первым и сам по себе: прошлая
        // правка и режим правки остаются.
        let pending = state.editing.as_mut().and_then(|es| es.nibble.take());
        if pending.is_none() && state.undo(ctx.source) {
            events.patches_changed = true;
            events.cursor_moved = Some(ctx.addr(state.cursor));
            ensure_cursor_visible(ctx, state);
        }
    }
    if pressed(ui, &km.find_prev) {
        search_step(state, false);
    }
    if pressed(ui, &km.find_next) {
        search_step(state, true);
    }
    if pressed(ui, &km.goto) {
        state.request_goto();
    }
    if pressed(ui, &km.find) {
        state.request_search(None);
    }
    if pressed(ui, &km.select_all) && len > 0 {
        state.sel = Some((0, len));
        state.anchor = 0;
        events.selection_changed = true;
    }
    if pressed(ui, &km.bookmark_list) {
        state.bookmarks_popup = !state.bookmarks_popup;
    }
    if pressed(ui, &km.bookmark_toggle) && len > 0 {
        let addr = ctx.addr(state.cursor);
        let label = address_literal(ctx, addr);
        state.bookmarks.toggle(addr, &label);
        events.bookmarks_changed = true;
    }
    for (i, key) in SLOT_KEYS.iter().enumerate() {
        let slot = i as u8 + 1;
        if ui.input_mut(|inp| {
            egui_mods_core::input::consume_digit_exact(inp, km.bookmark_slot_set, *key)
        }) {
            if len > 0 {
                let addr = ctx.addr(state.cursor);
                let label = address_literal(ctx, addr);
                state.bookmarks.set_slot(slot, addr, &label);
                events.bookmarks_changed = true;
            }
        } else if ui.input_mut(|inp| {
            egui_mods_core::input::consume_digit_exact(inp, km.bookmark_slot_goto, *key)
        }) && let Some(addr) = state.bookmarks.slot(slot)
        {
            state.goto_offset(addr.wrapping_sub(ctx.base));
        }
    }
    if pressed(ui, &km.font_reset) {
        state.font_size = None;
    }
    if pressed(ui, &km.edit) {
        if state.editing.is_some() {
            leave_edit(ctx, state, events);
        } else if enter_edit(ctx, state) {
            state.sel = None;
        }
    }
    if pressed(ui, &km.switch_column) && cfg.text_column {
        commit_pending_nibble(ctx, state, events);
        state.column = match state.column {
            Column::Data => Column::Text,
            Column::Text => Column::Data,
        };
        if state.editing.is_some() {
            let ok = match state.column {
                Column::Data => cfg.data_editable(),
                Column::Text => cfg.text_editable(),
            };
            if !ok {
                state.editing = None;
            }
            state.undo.break_coalescing();
        }
        if len > 0 {
            state.cursor = ctx.unit_start(state.cursor, state.column);
        }
    }
    if pressed(ui, &km.activate) && len > 0 {
        events.activated = Some(ctx.addr(state.cursor));
        if cfg.enter_follows_pointer {
            follow_pointer_at(state, events, state.cursor);
        }
    }
    if (pressed(ui, &km.revert) || pressed(ui, &km.revert_alt))
        && cfg.edit != EditMode::ReadOnly
        && len > 0
    {
        let (lo, hi) = state
            .sel
            .unwrap_or((state.cursor, state.cursor.saturating_add(1)));
        if let Some(es) = state.editing.as_mut() {
            es.nibble = None;
        }
        // Одна запись undo на все патчи диапазона, обход — только по ним.
        if state.revert_range(lo, hi.min(len), ctx.now) {
            events.patches_changed = true;
        }
    }

    // ── Навигация по регионам (Alt+↑/↓ — раньше стрелок). ────────────
    if len > 0 {
        let addr = ctx.addr(state.cursor);
        if let Some(b) = region_key(ui, km, true)
            .then(|| ctx.regions.next_boundary(addr))
            .flatten()
        {
            move_cursor(
                ctx,
                state,
                events,
                b.wrapping_sub(ctx.base).min(len - 1),
                false,
            );
        }
        if let Some(b) = region_key(ui, km, false)
            .then(|| ctx.regions.prev_boundary(addr))
            .flatten()
        {
            move_cursor(
                ctx,
                state,
                events,
                b.wrapping_sub(ctx.base).min(len - 1),
                false,
            );
        }
    }

    // ── Навигация. ───────────────────────────────────────────────────
    let shift = ui.input(|i| i.modifiers.shift);
    if len > 0 {
        let step = ctx.step(state.column);
        let cur = state.cursor;
        let page = (f64::from(ctx.rows_fitting.floor().max(1.0)) as u64).saturating_mul(bpr);
        let n_right = pressed_count(ui, &km.right) as u64;
        if n_right > 0 {
            move_cursor(
                ctx,
                state,
                events,
                cur.saturating_add(step.saturating_mul(n_right)),
                shift,
            );
        }
        let n_left = pressed_count(ui, &km.left) as u64;
        if n_left > 0 {
            move_cursor(
                ctx,
                state,
                events,
                cur.saturating_sub(step.saturating_mul(n_left)),
                shift,
            );
        }
        let n_down = pressed_count(ui, &km.down) as u64;
        if n_down > 0 {
            let t = cur.saturating_add(bpr.saturating_mul(n_down));
            // Не выходить за последнюю строку: та же колонка последней строки.
            let t = if let Some(t) = ctx.vmove(cur, n_down as i64) {
                t.max(cur)
            } else if t >= len {
                let last_row = (len - 1) - (len - 1) % bpr;
                (last_row + cur % bpr).min(len - 1).max(cur)
            } else {
                t
            };
            move_cursor(ctx, state, events, t, shift);
        }
        let n_up = pressed_count(ui, &km.up) as u64;
        if n_up > 0 {
            let back = bpr.saturating_mul(n_up);
            let t = if let Some(t) = ctx.vmove(cur, -(n_up as i64)) {
                t.min(cur)
            } else if cur < back {
                cur % bpr
            } else {
                cur - back
            };
            move_cursor(ctx, state, events, t, shift);
        }
        let n_pd = pressed_count(ui, &km.page_down) as u64;
        if n_pd > 0 {
            let rows = ((page / bpr).saturating_mul(n_pd)) as i64;
            let t = ctx.vmove(cur, rows).map_or_else(
                || cur.saturating_add(page.saturating_mul(n_pd)).min(len - 1),
                |t| t.max(cur),
            );
            move_cursor(ctx, state, events, t, shift);
        }
        let n_pu = pressed_count(ui, &km.page_up) as u64;
        if n_pu > 0 {
            let rows = ((page / bpr).saturating_mul(n_pu)) as i64;
            let t = ctx.vmove(cur, -rows).map_or_else(
                || cur.saturating_sub(page.saturating_mul(n_pu)),
                |t| t.min(cur),
            );
            move_cursor(ctx, state, events, t, shift);
        }
        if pressed(ui, &km.doc_start) {
            move_cursor(ctx, state, events, 0, shift);
        } else if pressed(ui, &km.home) {
            move_cursor(ctx, state, events, cur - cur % bpr, shift);
        }
        if pressed(ui, &km.doc_end) {
            move_cursor(ctx, state, events, len - 1, shift);
        } else if pressed(ui, &km.end) {
            // saturating_add защищает от переполнения при `cur` близком к
            // `u64::MAX` (виртуальные адресные пространства).
            let row_start = cur - cur % bpr;
            let row_end = row_start.saturating_add(bpr).saturating_sub(1);
            move_cursor(ctx, state, events, row_end.min(len - 1), shift);
        }
    }

    // ── Текстовый ввод и вставка. ────────────────────────────────────
    let mut texts: Vec<String> = Vec::new();
    let mut pastes: Vec<String> = Vec::new();
    let wants_text = len > 0 && (state.editing.is_some() || cfg.edit == EditMode::Direct);
    ui.input_mut(|i| {
        i.events.retain(|e| match e {
            egui::Event::Text(t) if wants_text => {
                texts.push(t.clone());
                false
            }
            egui::Event::Paste(t) if cfg.edit != EditMode::ReadOnly => {
                pastes.push(t.clone());
                false
            }
            _ => true,
        });
    });
    // Сам шорткат вставки поглощается: данные приходят `Event::Paste`,
    // а клавиша не должна уйти соседним виджетам.
    let _ = pressed(ui, &km.paste);
    for t in pastes {
        paste_text(ctx, state, events, &t);
    }
    if !texts.is_empty() && len > 0 {
        if state.editing.is_none() && !enter_edit(ctx, state) {
            return;
        }
        for t in texts {
            for ch in t.chars() {
                type_char(ctx, state, events, ch);
            }
        }
    }
}

/// Alt+↓ / Alt+↑ — проверка без потребления соседнего.
fn region_key(ui: &mut Ui, km: &KeyMap, next: bool) -> bool {
    let s = if next {
        &km.next_region
    } else {
        &km.prev_region
    };
    // `consume_shortcut` уже потребил бы Alt+стрелку выше как обычную
    // стрелку — поэтому регионы проверяются до навигации, здесь.
    ui.input_mut(|i| i.consume_shortcut(s))
}

/// Ввод символа в активной колонке.
fn type_char(ctx: &FrameCtx<'_>, state: &mut HexState, events: &mut HexEvents, ch: char) {
    reconcile_edit(ctx.source, ctx.cfg, state, events);
    if state.cursor >= ctx.len {
        return;
    }
    match state.column {
        Column::Data => {
            if !ctx.cfg.data_editable() {
                return;
            }
            let Some(nib) = ch.to_digit(16) else { return };
            let nib = nib as u8;
            let Some(es) = state.editing.as_mut() else {
                return;
            };
            match es.nibble.take() {
                None => {
                    let mut draft = HexEditDraft {
                        offset: state.cursor,
                        source_len: ctx.len,
                        source_base: ctx.base,
                        source_version: ctx.source.version(),
                        high_nibble: nib,
                        low_nibble: None,
                        read_status: DraftReadStatus::Stable,
                        previous_byte: state.byte_at(ctx.source, state.cursor),
                    };
                    if (draft.source_len, draft.source_base, draft.source_version)
                        != (ctx.source.len(), ctx.source.base(), ctx.source.version())
                    {
                        draft.read_status = DraftReadStatus::Raced;
                        interrupt_raced_draft(state, events, draft);
                        return;
                    }
                    if let Some(es) = state.editing.as_mut() {
                        es.nibble = Some(draft);
                    }
                    state.last_edit_time = ctx.now;
                }
                Some(mut draft) => {
                    draft.low_nibble = Some(nib);
                    let byte = (draft.high_nibble << 4) | nib;
                    match state.write_bytes_kind_checked(
                        ctx.source,
                        state.cursor,
                        &[byte],
                        EditKind::Hex,
                        ctx.now,
                        Some((draft.source_len, draft.source_base, draft.source_version)),
                    ) {
                        Ok(changed) => events.patches_changed |= changed,
                        Err(()) => {
                            interrupt_raced_draft(state, events, draft);
                            return;
                        }
                    }
                    advance_after_edit(ctx, state, events);
                }
            }
        }
        Column::Text => {
            if !ctx.cfg.text_editable() || ch.is_control() {
                return;
            }
            let Ok(byte) = u8::try_from(u32::from(ch)) else {
                return;
            };
            if state.write_bytes_kind(ctx.source, state.cursor, &[byte], EditKind::Text, ctx.now) {
                events.patches_changed = true;
            }
            advance_after_edit(ctx, state, events);
        }
    }
}

/// Курсор на следующий байт после ввода (кроме последнего байта).
fn advance_after_edit(ctx: &FrameCtx<'_>, state: &mut HexState, events: &mut HexEvents) {
    if state.cursor.saturating_add(1) < ctx.len {
        state.cursor += 1;
        state.anchor = state.cursor;
        events.cursor_moved = Some(ctx.addr(state.cursor));
        ensure_cursor_visible(ctx, state);
    }
}

/// F3 / Shift+F3.
pub(crate) fn search_step(state: &mut HexState, forward: bool) {
    if state.search.results.is_empty() {
        return;
    }
    let from = state.cursor;
    let idx = if forward {
        state.search.next_from(from.saturating_add(1))
    } else {
        state.search.prev_from(from)
    };
    let Some(i) = idx else { return };
    state.search.current = Some(i);
    let off = state.search.results[i];
    state.pending = Some(Pending::Goto {
        offset: off,
        push_history: false,
        select_len: Some(state.search.pattern.len() as u64),
        flash: true,
        align: ScrollAlign::Center,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Реальный UI-путь с общей Rig; invalidation raw-окна заставляет
    /// подтверждение прочитать источник, а не использовать кеш кадра.
    fn raced_confirmation(second_nibble: bool) {
        use std::cell::Cell;
        struct Publishing {
            version: Cell<u64>,
            armed: Cell<bool>,
        }
        impl HexSource for Publishing {
            fn len(&self) -> u64 {
                128
            }
            fn version(&self) -> u64 {
                self.version.get()
            }
            fn read(&self, offset: u64, out: &mut [u8]) -> usize {
                if out.len() == 1 && self.armed.replace(false) {
                    self.version.set(self.version.get() + 1);
                }
                let n = out.len().min((128 - offset) as usize);
                out[..n].fill(if self.version.get() > 1 { 0x3F } else { 0x12 });
                n
            }
        }
        fn frame(
            rig: &egui_test_rig::Rig,
            source: &dyn HexSource,
            state: &mut HexState,
            input: Vec<Event>,
        ) -> HexEvents {
            let cfg = HexConfig {
                auto_focus: false,
                edit: crate::EditMode::Explicit,
                ..HexConfig::default()
            };
            let mut events = HexEvents::default();
            rig.frame(input, |ui| {
                events = crate::hex_view(
                    ui,
                    egui::Id::unique("raced-confirm"),
                    source,
                    &HexRegions::new(),
                    &cfg,
                    &HexTheme::dark(),
                    &KeyMap::default(),
                    state,
                    &crate::NoView,
                );
            });
            events
        }
        let source = Publishing {
            version: Cell::new(1),
            armed: Cell::new(false),
        };
        let rig = egui_test_rig::Rig::new([900.0, 400.0]);
        let mut state = HexState::new();
        assert!(state.write_byte(&source, 1, 0xEF, 0.0));
        for _ in 0..3 {
            frame(&rig, &source, &mut state, vec![]);
        }
        rig.ctx()
            .memory_mut(|m| m.request_focus(egui::Id::unique("raced-confirm")));
        frame(
            &rig,
            &source,
            &mut state,
            egui_test_rig::ev::key(egui::Key::F2, egui::Modifiers::NONE),
        );
        assert!(state.is_editing());
        frame(&rig, &source, &mut state, egui_test_rig::ev::text("A"));
        assert_eq!(state.edit_draft().unwrap().high_nibble, 0xA);
        let undo = state.undo.undo_count();
        let redo = state.undo.redo_count();
        state.window.invalidate();
        source.armed.set(true);
        let input = if second_nibble {
            egui_test_rig::ev::text("B")
        } else {
            egui_test_rig::ev::key(egui::Key::ArrowRight, egui::Modifiers::NONE)
        };
        let events = frame(&rig, &source, &mut state, input);
        assert_eq!(source.version.get(), 2, "контроль: публикация внутри read");
        assert!(!events.patches_changed);
        assert_eq!(state.patches.get(0), None);
        assert_eq!(state.patches.get(1), Some(0xEF));
        assert_eq!(state.undo.undo_count(), undo);
        assert_eq!(state.undo.redo_count(), redo);
        assert_eq!(events.interrupted_edits.len(), 1);
        let interrupted = events.interrupted_edits[0];
        assert_eq!(interrupted.reason, EditInterruptReason::SourceChanged);
        assert_eq!(interrupted.draft.read_status, DraftReadStatus::Raced);
        assert_eq!(interrupted.draft.high_nibble, 0xA);
        assert_eq!(interrupted.draft.low_nibble, second_nibble.then_some(0xB));
        assert_eq!(interrupted.draft.previous_byte, None);
        assert_eq!(interrupted.draft.offset, 0);
        assert_eq!(interrupted.draft.source_version, 1);
        assert!(state.edit_draft().is_none());
        assert!(
            frame(&rig, &source, &mut state, vec![])
                .interrupted_edits
                .is_empty()
        );
    }

    #[test]
    fn raced_second_nibble_returns_entire_input_without_mutating_overlay() {
        raced_confirmation(true);
    }

    #[test]
    fn raced_navigation_commit_returns_high_nibble_without_mutating_overlay() {
        raced_confirmation(false);
    }

    #[test]
    fn address_literal_width() {
        let cfg = HexConfig::default();
        let theme = HexTheme::dark();
        let km = KeyMap::default();
        let regions = HexRegions::new();
        let src: Vec<u8> = vec![0; 16];
        let g = crate::layout::columns(
            egui::Rect::from_min_size(Pos2::ZERO, egui::Vec2::new(600.0, 200.0)),
            &cfg,
            egui::FontId::monospace(13.0),
            7.0,
            18.0,
            9.0,
            16,
            0,
            0.0,
            false,
        );
        let ctx = FrameCtx {
            g: &g,
            cfg: &cfg,
            theme: &theme,
            keymap: &km,
            source: &src,
            regions: &regions,
            view: &crate::view::NoView,
            len: 16,
            base: 0,
            now: 0.0,
            first: 0,
            frac: 0.0,
            last: 1,
            map: None,
            max_scroll: ScrollPos::ZERO,
            rows_fitting: 10.0,
        };
        assert_eq!(address_literal(&ctx, 0x1234), "0x00001234");
    }
}
