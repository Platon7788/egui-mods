//! Отрисовка: строки (полосы регионов, фоны, курсор, текст ячеек), контур
//! выделения, заголовок, разделители, гаттер, вспышка, скроллбар.
//!
//! Текст ячеек — из кэша галлей с `override_text_color`; фоны одной строки
//! сливаются в прогоны одинакового цвета.

use std::fmt::Write as _;

use egui::epaint::TextShape;
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

use crate::config::{HexConfig, Radix, TextEncoding, Unit};
use crate::events::Column;
use crate::glyphs::{CELL_MAX, format_unit, hex_pair, text_char};
use crate::layout::Geometry;
use crate::scroll::ScrollPos;
use crate::state::{FLASH_DUR, HexState};
use crate::style::{CellStyle, flags};
use crate::theme::HexTheme;
use crate::view::HexView;

/// Общий контекст отрисовки кадра.
pub(crate) struct RenderCtx<'a> {
    pub g: &'a Geometry,
    pub cfg: &'a HexConfig,
    pub theme: &'a HexTheme,
    /// Painter, обрезанный по `body`.
    pub painter: &'a Painter,
    /// Строки сетки куска `[first, last)`, который рисует этот контекст
    /// (без сжатия дырок — все видимые строки).
    pub first: u64,
    pub frac: f32,
    /// Эксклюзивно.
    pub last: u64,
    /// Дисплейная строка верха окна (без сжатия дырок равна `first`).
    pub disp_first: u64,
    /// Дисплейная строка, на которой стоит строка сетки `first` (без
    /// сжатия равна `first`).
    pub disp_at_first: u64,
    /// Смещение первого байта `state.styles`.
    pub rows_off: u64,
    pub len: u64,
    pub base: u64,
    pub now: f64,
    /// Мигает ли курсор правки: без фокуса он рисуется ровно.
    pub blinks: bool,
    pub view: &'a dyn HexView,
}

/// Сколько после правки курсор виден без мигания (с).
const BLINK_HOLD: f64 = 0.5;
/// Половина периода мигания (с).
const BLINK_HALF: f64 = 0.25;

/// Виден ли мигающий курсор правки в момент `now`.
fn blink_visible(now: f64, last_edit: f64) -> bool {
    now - last_edit < BLINK_HOLD || (now / BLINK_HALF).rem_euclid(2.0) < 1.0
}

/// Через сколько курсор может сменить видимость. Запас 1 мс — чтобы кадр не
/// пришёл чуть раньше границы и не потребовал ещё одного.
pub(crate) fn next_blink_edge(now: f64, last_edit: f64) -> std::time::Duration {
    let since = now - last_edit;
    let left = if since < BLINK_HOLD {
        BLINK_HOLD - since
    } else {
        BLINK_HALF - now.rem_euclid(BLINK_HALF)
    };
    std::time::Duration::from_secs_f64(left.clamp(0.0, BLINK_HOLD) + 0.001)
}

/// Радиус торцов полос регионов.
const BAND_RADIUS: u8 = 3;

impl RenderCtx<'_> {
    /// Y верха строки сетки `row` (учёт сжатия дырок: кусок стоит на своих
    /// дисплейных строках).
    #[inline]
    pub(crate) fn row_y(&self, row: u64) -> f32 {
        let disp = i128::from(row) - i128::from(self.first) + i128::from(self.disp_at_first);
        let disp = u64::try_from(disp.max(0)).unwrap_or(u64::MAX);
        self.g.row_y(self.disp_first, self.frac, disp)
    }

    /// Индекс байта в `styles`.
    #[inline]
    fn style_index(&self, off: u64) -> usize {
        (off - self.rows_off) as usize
    }

    /// Y текста в строке с верхом `y`.
    #[inline]
    fn text_y(&self, y: f32) -> f32 {
        y + self.g.row_h * 0.5 - self.g.text_dy
    }
}

/// Прогоны одинакового цвета по ячейкам `0..n`: `cell(i) -> (цвет, левый
/// торец, правый торец)`; `x(i)` — левый край, `w` — ширина ячейки.
fn paint_runs(
    painter: &Painter,
    y: f32,
    row_h: f32,
    n: usize,
    x: impl Fn(usize) -> f32,
    w: f32,
    cell: impl Fn(usize) -> (Color32, bool, bool),
) {
    let mut i = 0usize;
    while i < n {
        let (c, cap_l, _) = cell(i);
        let mut j = i + 1;
        let mut cap_r = cell(i).2;
        while j < n {
            let (c2, l2, r2) = cell(j);
            if c2 != c || l2 {
                break;
            }
            cap_r = r2;
            j += 1;
            if cap_r {
                break;
            }
        }
        if c != Color32::TRANSPARENT {
            let rect = Rect::from_min_max(Pos2::new(x(i), y), Pos2::new(x(j - 1) + w, y + row_h));
            let cr = CornerRadius {
                nw: if cap_l { BAND_RADIUS } else { 0 },
                sw: if cap_l { BAND_RADIUS } else { 0 },
                ne: if cap_r { BAND_RADIUS } else { 0 },
                se: if cap_r { BAND_RADIUS } else { 0 },
            };
            painter.rect_filled(rect, cr, c);
        }
        i = j;
    }
}

/// Символы текстовой колонки одной строки: `(индекс ячейки, символ,
/// печатный, продолжение)`.
fn text_cells(
    bytes: &[u8],
    valid: &[bool],
    enc: TextEncoding,
    mut f: impl FnMut(usize, char, bool, bool),
) {
    let n = bytes.len();
    match enc {
        TextEncoding::Ascii | TextEncoding::Latin1 => {
            for i in 0..n {
                if !valid[i] {
                    f(i, '?', false, false);
                    continue;
                }
                let (c, p) = text_char(bytes[i], enc);
                f(i, c, p, false);
            }
        }
        TextEncoding::Utf8 => {
            let mut i = 0usize;
            while i < n {
                if !valid[i] {
                    f(i, '?', false, false);
                    i += 1;
                    continue;
                }
                let b = bytes[i];
                let seq = match b {
                    0x00..=0x7F => 1,
                    0xC2..=0xDF => 2,
                    0xE0..=0xEF => 3,
                    0xF0..=0xF4 => 4,
                    _ => 0,
                };
                let ok = seq > 0
                    && i + seq <= n
                    && valid[i..i + seq].iter().all(|&v| v)
                    && std::str::from_utf8(&bytes[i..i + seq]).is_ok();
                if !ok {
                    let (c, p) = text_char(b, TextEncoding::Ascii);
                    f(i, c, p, false);
                    i += 1;
                    continue;
                }
                let s = std::str::from_utf8(&bytes[i..i + seq]).expect("проверено");
                let ch = s.chars().next().expect("непустой");
                let printable = seq > 1 || (0x20..=0x7E).contains(&b);
                f(i, if printable { ch } else { '.' }, printable, false);
                for k in 1..seq {
                    f(i + k, '·', false, true);
                }
                i += seq;
            }
        }
        TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
            let be = enc == TextEncoding::Utf16Be;
            let unit = |a: u8, b: u8| {
                if be {
                    u16::from_be_bytes([a, b])
                } else {
                    u16::from_le_bytes([a, b])
                }
            };
            let mut i = 0usize;
            while i < n {
                if i + 1 >= n || !valid[i] || !valid[i + 1] {
                    let (c, p) = if valid[i] {
                        text_char(bytes[i], TextEncoding::Ascii)
                    } else {
                        ('?', false)
                    };
                    f(i, c, p, false);
                    i += 1;
                    continue;
                }
                let u = unit(bytes[i], bytes[i + 1]);
                let (ch, seq) =
                    if (0xD800..0xDC00).contains(&u) && i + 3 < n && valid[i + 2] && valid[i + 3] {
                        let u2 = unit(bytes[i + 2], bytes[i + 3]);
                        match char::decode_utf16([u, u2]).next() {
                            Some(Ok(c)) => (Some(c), 4),
                            _ => (None, 2),
                        }
                    } else {
                        (char::from_u32(u32::from(u)), 2)
                    };
                match ch {
                    Some(c) if !c.is_control() && c != '\u{FFFD}' => {
                        f(i, c, true, false);
                        for k in 1..seq {
                            f(i + k, '·', false, true);
                        }
                    }
                    _ => {
                        f(i, '.', false, false);
                        for k in 1..seq {
                            f(i + k, '·', false, true);
                        }
                    }
                }
                i += seq;
            }
        }
    }
}

/// Отрисовать видимые строки.
pub(crate) fn paint_rows(ctx: &RenderCtx<'_>, state: &mut HexState) {
    let g = ctx.g;
    let theme = ctx.theme;
    let cfg = ctx.cfg;
    let painter = ctx.painter;
    let bpr = g.bpr;
    let ub = g.unit_bytes;
    let fast_hex = cfg.radix == Radix::Hex && cfg.unit == Unit::U8;
    let mut buf = [0u8; CELL_MAX];
    let mut unit_buf = [0u8; 8];
    let editing = state.editing;
    let cursor = state.cursor;
    let cursor_col = state.column;
    let blink_on =
        editing.is_some() && (!ctx.blinks || blink_visible(ctx.now, state.last_edit_time));

    for row in ctx.first..ctx.last {
        let y = ctx.row_y(row);
        let row_off = crate::widget::row_start(row, bpr);
        if row_off >= ctx.len {
            break;
        }
        // Минимум — в `u64`: каст `len - row_off` до `min` усекал бы на 32 битах.
        let n = (ctx.len - row_off).min(bpr as u64) as usize;
        let si = ctx.style_index(row_off);
        if si + n > state.styles.len() {
            break;
        }
        let ty = ctx.text_y(y);

        // ── Адрес ────────────────────────────────────────────────────
        if g.addr_digits > 0 {
            let addr = ctx.base.wrapping_add(row_off);
            state.fmt.clear();
            if !ctx.view.format_address(addr, &mut state.fmt) {
                state.fmt.clear();
                let d = g.addr_digits;
                if cfg.uppercase {
                    let _ = write!(state.fmt, "{addr:0d$X}");
                } else {
                    let _ = write!(state.fmt, "{addr:0d$x}");
                }
            }
            let galley = state.glyphs.get(painter, &g.font, &state.fmt);
            let color = if row_off <= cursor && cursor < row_off + n as u64 {
                theme.fg
            } else {
                theme.addr
            };
            painter.add(Shape::Text(
                TextShape::new(Pos2::new(g.addr_x, ty), galley, color)
                    .with_override_text_color(color),
            ));
        }

        let styles: &[CellStyle] = &state.styles[si..si + n];
        let cells = n.div_ceil(ub);
        let style_of_cell = |i: usize| styles[(i * ub).min(n - 1)];
        let style_end_of_cell = |i: usize| styles[((i + 1) * ub - 1).min(n - 1)];

        // ── Полосы регионов ──────────────────────────────────────────
        paint_runs(
            painter,
            y,
            g.row_h,
            cells,
            |i| g.cell_x(i),
            g.cell_w(),
            |i| {
                let s = style_of_cell(i);
                let e = style_end_of_cell(i);
                (s.band, s.has(flags::REGION_START), e.has(flags::REGION_END))
            },
        );
        if let Some(tx) = g.text_x {
            paint_runs(
                painter,
                y,
                g.row_h,
                n,
                |i| tx + i as f32 * g.char_w,
                g.char_w,
                |i| {
                    let s = styles[i];
                    (s.band, s.has(flags::REGION_START), s.has(flags::REGION_END))
                },
            );
        }

        // ── Фоны: вхождения / поиск / выделение ──────────────────────
        paint_runs(
            painter,
            y,
            g.row_h,
            cells,
            |i| g.cell_x(i),
            g.cell_w(),
            |i| (style_of_cell(i).bg, false, false),
        );
        if let Some(tx) = g.text_x {
            paint_runs(
                painter,
                y,
                g.row_h,
                n,
                |i| tx + i as f32 * g.char_w,
                g.char_w,
                |i| (styles[i].bg, false, false),
            );
        }

        // ── Hover и курсор ───────────────────────────────────────────
        for i in 0..cells {
            let s = style_of_cell(i);
            if !s.has(flags::HOVER | flags::CUR) {
                continue;
            }
            let data_rect = g.cell_rect(y, i);
            let text_rect = g.text_x.map(|tx| {
                Rect::from_min_size(
                    Pos2::new(tx + (i * ub) as f32 * g.char_w, y),
                    Vec2::new(g.char_w * ub.min(n - i * ub) as f32, g.row_h),
                )
            });
            if s.has(flags::HOVER) {
                let both = cfg.link_columns;
                let hover_data = both
                    || state.hover.is_some_and(|h| {
                        matches!(
                            h,
                            crate::layout::Hit::Cell {
                                column: Column::Data,
                                ..
                            }
                        )
                    });
                let hover_text = both || !hover_data;
                if hover_data {
                    painter.rect_filled(data_rect, CornerRadius::same(2), theme.hover);
                }
                if hover_text && let Some(r) = text_rect {
                    painter.rect_filled(r, CornerRadius::same(2), theme.hover);
                }
            }
            if s.has(flags::CUR) {
                let (active, inactive) = match cursor_col {
                    Column::Data => (Some(data_rect), text_rect),
                    Column::Text => (text_rect, Some(data_rect)),
                };
                if let Some(r) = active {
                    if editing.is_some() {
                        if blink_on {
                            // Каретка правки — рамка ячейки изнутри: не залезает в соседей.
                            painter.rect_stroke(
                                r,
                                CornerRadius::same(2),
                                Stroke::new(1.0, theme.accent),
                                StrokeKind::Inside,
                            );
                        }
                    } else {
                        painter.rect_filled(r, CornerRadius::same(2), theme.cursor);
                    }
                }
                if cfg.link_columns
                    && let Some(r) = inactive
                {
                    painter.rect_filled(r, CornerRadius::same(2), theme.cursor_inactive);
                }
            }
        }

        // ── Текст: данные ────────────────────────────────────────────
        let Some(win_i) = state.window.index(row_off) else {
            continue;
        };
        for i in 0..cells {
            let off = row_off + (i * ub) as u64;
            let s = style_of_cell(i);
            let x = g.cell_x(i);
            let hole = s.has(flags::HOLE) || !state.window.all_valid(off, ub.min(n - i * ub));
            let galley = if editing.is_some()
                && cursor_col == Column::Data
                && off == cursor
                && let Some(hi) = editing.and_then(|e| e.nibble).map(|d| d.high_nibble)
            {
                let mut pair = [0u8; 2];
                hex_pair(hi << 4, cfg.uppercase, &mut pair);
                let txt = [pair[0], b'_'];
                let txt = std::str::from_utf8(&txt).expect("ASCII");
                state.glyphs.get(painter, &g.font, txt)
            } else if hole {
                let m = g.cell_chars.min(CELL_MAX);
                buf[..m].fill(b'?');
                let txt = std::str::from_utf8(&buf[..m]).expect("ASCII");
                state.glyphs.get(painter, &g.font, txt)
            } else if fast_hex {
                state.glyphs.hex_byte(
                    painter,
                    &g.font,
                    state.window.bytes[win_i + i],
                    cfg.uppercase,
                )
            } else {
                let avail = ub.min(n - i * ub);
                unit_buf.fill(0);
                unit_buf[..avail]
                    .copy_from_slice(&state.window.bytes[win_i + i * ub..win_i + i * ub + avail]);
                let m = format_unit(
                    &unit_buf[..ub],
                    cfg.radix,
                    cfg.unit,
                    cfg.endian,
                    cfg.uppercase,
                    &mut buf,
                );
                let txt = std::str::from_utf8(&buf[..m]).expect("ASCII");
                state.glyphs.get(painter, &g.font, txt)
            };
            let color = if editing.is_some() && off == cursor && cursor_col == Column::Data {
                theme.accent
            } else if editing.is_none() && cursor_col == Column::Data && s.has(flags::CUR) {
                // Цифры под заливкой курсора: свой цвет, читаемый на ней.
                theme.cursor_text
            } else {
                s.fg
            };
            let mut shape =
                TextShape::new(Pos2::new(x, ty), galley, color).with_override_text_color(color);
            if s.has(flags::PATCH | flags::PTR) {
                shape.underline = Stroke::new(1.0, color);
            }
            painter.add(Shape::Text(shape));
        }

        // ── Текст: символы ───────────────────────────────────────────
        if let Some(tx) = g.text_x {
            let bytes = &state.window.bytes[win_i..win_i + n];
            let valid = &state.window.valid[win_i..win_i + n];
            let mut pending = std::mem::take(&mut state.text_scratch);
            pending.clear();
            text_cells(bytes, valid, cfg.text_encoding, |i, c, p, cont| {
                pending.push((i, c, p, cont));
            });
            let mut chbuf = [0u8; 4];
            let mut wide_until = 0usize;
            for &(i, c, printable, cont) in &pending {
                let s = styles[i];
                if cont && i < wide_until {
                    continue;
                }
                let x = tx + i as f32 * g.char_w;
                let txt: &str = c.encode_utf8(&mut chbuf);
                let galley = state.glyphs.get(painter, &g.font, txt);
                if !cont && galley.rect.width() > g.char_w * 1.05 {
                    // Широкий глиф занимает ячейки-продолжения — точки не рисуем.
                    wide_until = i + (galley.rect.width() / g.char_w).ceil() as usize;
                }
                let color = if editing.is_some()
                    && row_off + i as u64 == cursor
                    && cursor_col == Column::Text
                {
                    theme.accent
                } else if editing.is_none() && cursor_col == Column::Text && s.has(flags::CUR) {
                    theme.cursor_text
                } else if s.has(flags::HOLE) {
                    theme.hole
                } else if cont || !printable {
                    // Заменители — приглушённо, но патч/детект сохраняют цвет.
                    if s.has(flags::PATCH | flags::STR | flags::PTR) {
                        s.tfg
                    } else {
                        theme.text_dot
                    }
                } else {
                    s.tfg
                };
                let mut shape =
                    TextShape::new(Pos2::new(x, ty), galley, color).with_override_text_color(color);
                if s.has(flags::PATCH) {
                    shape.underline = Stroke::new(1.0, color);
                }
                painter.add(Shape::Text(shape));
            }
            state.text_scratch = pending;
        }
    }
}

/// Строка-разделитель режима `collapse_holes` на дисплейной строке `drow`:
/// приглушённая полоса через всю ширину данных и подпись по центру.
pub(crate) fn paint_gap_row(ctx: &RenderCtx<'_>, state: &mut HexState, drow: u64, text: &str) {
    let g = ctx.g;
    let y = g.row_y(ctx.disp_first, ctx.frac, drow);
    if y + g.row_h < g.body.top() || y > g.body.bottom() {
        return;
    }
    let right = g.text_x.map_or(g.data_right(), |tx| tx + g.text_w);
    let rect = Rect::from_min_max(
        Pos2::new(g.addr_x, y + 1.0),
        Pos2::new(right, y + g.row_h - 1.0),
    );
    ctx.painter.rect_filled(
        rect,
        CornerRadius::same(2),
        ctx.theme.hair.gamma_multiply(0.35),
    );
    let galley = state.glyphs.get(ctx.painter, &g.font, text);
    let x = rect.center().x - galley.rect.width() * 0.5;
    let x = x.max(rect.left());
    ctx.painter.add(Shape::Text(
        TextShape::new(Pos2::new(x, ctx.text_y(y)), galley, ctx.theme.addr)
            .with_override_text_color(ctx.theme.addr),
    ));
}

/// Знаки сдвига вершин кольца контура (см. [`paint_selection_outline`]) к
/// внутренности области: выпуклые углы и вогнутые `p3`, `p7`.
const RING_INSET: [(f32, f32); 8] = [
    (1.0, 1.0),
    (-1.0, 1.0),
    (-1.0, -1.0),
    (-1.0, -1.0),
    (-1.0, -1.0),
    (1.0, -1.0),
    (1.0, 1.0),
    (1.0, 1.0),
];

/// Прямоугольник контура; открытые (обрезанные куском) верх/низ не рисуются.
fn outline_rect(painter: &Painter, rect: Rect, stroke: Stroke, open_top: bool, open_bottom: bool) {
    if !open_top && !open_bottom {
        painter.rect_stroke(rect, CornerRadius::same(2), stroke, StrokeKind::Inside);
        return;
    }
    // `Inside` — линия внутри прямоугольника: центр на полширины ближе.
    let r = rect.shrink(stroke.width * 0.5);
    let seg = |a: Pos2, b: Pos2| {
        painter.line_segment([a, b], stroke);
    };
    seg(r.left_top(), r.left_bottom());
    seg(r.right_top(), r.right_bottom());
    if !open_top {
        seg(r.left_top(), r.right_top());
    }
    if !open_bottom {
        seg(r.left_bottom(), r.right_bottom());
    }
}

/// Контур выделения в обеих колонках — только внутри текущего куска строк
/// `[ctx.first, ctx.last)`: соседние куски и строки-разделители при сжатии
/// дырок не затрагиваются. Край, обрезанный границей куска, остаётся
/// открытым (выделение продолжается за ним).
pub(crate) fn paint_selection_outline(ctx: &RenderCtx<'_>, state: &HexState) {
    let Some((lo, hi)) = state.sel else { return };
    if hi <= lo || lo >= ctx.len {
        return;
    }
    let hi = hi.min(ctx.len);
    let g = ctx.g;
    let stroke = Stroke::new(1.0, ctx.theme.selection_outline);
    let bpr = g.bpr as u64;
    let r0 = lo / bpr;
    let r1 = (hi - 1) / bpr;
    if ctx.last <= ctx.first || r1 < ctx.first || r0 >= ctx.last {
        return;
    }
    let (ra, rb) = (r0.max(ctx.first), r1.min(ctx.last - 1));
    let open_top = r0 < ra;
    let open_bottom = r1 > rb;
    let ub = g.unit_bytes as u64;
    for column in [Column::Data, Column::Text] {
        type XFn<'a> = Box<dyn Fn(usize) -> f32 + 'a>;
        let (xl, xr, last_cell): (XFn<'_>, XFn<'_>, usize) = match column {
            Column::Data => (
                Box::new(|c| g.cell_x(c)),
                Box::new(|c| g.cell_x(c) + g.cell_w()),
                g.cells.saturating_sub(1),
            ),
            Column::Text => {
                let Some(tx) = g.text_x else { continue };
                (
                    Box::new(move |c| tx + c as f32 * g.char_w),
                    Box::new(move |c| tx + (c + 1) as f32 * g.char_w),
                    g.bpr.saturating_sub(1),
                )
            }
        };
        let cell_of = |off: u64| -> usize {
            let in_row = (off % bpr) as usize;
            match column {
                Column::Data => in_row / ub as usize,
                Column::Text => in_row,
            }
        };
        let y = |r: u64| ctx.row_y(r);
        let rh = g.row_h;
        let c0v = if open_top { 0 } else { cell_of(lo) };
        let c1v = if open_bottom {
            last_cell
        } else {
            cell_of(hi - 1)
        };
        if ra == rb {
            let rect =
                Rect::from_min_max(Pos2::new(xl(c0v), y(ra)), Pos2::new(xr(c1v), y(ra) + rh));
            outline_rect(ctx.painter, rect, stroke, open_top, open_bottom);
            continue;
        }
        if rb == ra + 1 && xr(c1v) <= xl(c0v) {
            let a = Rect::from_min_max(
                Pos2::new(xl(c0v), y(ra)),
                Pos2::new(xr(last_cell), y(ra) + rh),
            );
            let b = Rect::from_min_max(Pos2::new(xl(0), y(rb)), Pos2::new(xr(c1v), y(rb) + rh));
            outline_rect(ctx.painter, a, stroke, open_top, false);
            outline_rect(ctx.painter, b, stroke, false, open_bottom);
            continue;
        }
        let (xl0, xrr, xll) = (xl(c0v), xr(last_cell), xl(0));
        // Кольцо из восьми вершин; ребро `i` — от вершины `i` к `i + 1`.
        let mut p = [
            Pos2::new(xl0, y(ra)),
            Pos2::new(xrr, y(ra)),
            Pos2::new(xrr, y(rb)),
            Pos2::new(xr(c1v), y(rb)),
            Pos2::new(xr(c1v), y(rb) + rh),
            Pos2::new(xll, y(rb) + rh),
            Pos2::new(xll, y(ra) + rh),
            Pos2::new(xl0, y(ra) + rh),
        ];
        // Линия по контуру занимает ячейки внутри: вершины сдвинуты на
        // полширины штриха вглубь области (у вогнутых углов — тоже вглубь).
        let hw = stroke.width * 0.5;
        for (v, (sx, sy)) in p.iter_mut().zip(RING_INSET) {
            *v += Vec2::new(sx * hw, sy * hw);
        }
        match (open_top, open_bottom) {
            (false, false) => {
                ctx.painter.add(Shape::closed_line(p.to_vec(), stroke));
            }
            // Верхнее ребро 0→1 пропущено: путь 1→…→7→0.
            (true, false) => {
                let path = vec![p[1], p[2], p[3], p[4], p[5], p[6], p[7], p[0]];
                ctx.painter.add(Shape::line(path, stroke));
            }
            // Нижнее ребро 4→5 пропущено: путь 5→6→7→0→1→2→3→4.
            (false, true) => {
                let path = vec![p[5], p[6], p[7], p[0], p[1], p[2], p[3], p[4]];
                ctx.painter.add(Shape::line(path, stroke));
            }
            (true, true) => {
                ctx.painter
                    .add(Shape::line(vec![p[1], p[2], p[3], p[4]], stroke));
                ctx.painter
                    .add(Shape::line(vec![p[5], p[6], p[7], p[0]], stroke));
            }
        }
    }
}

/// Заголовок (sticky).
pub(crate) fn paint_header(ctx: &RenderCtx<'_>, painter: &Painter, state: &mut HexState) {
    let g = ctx.g;
    let Some(h) = g.header else { return };
    let theme = ctx.theme;
    painter.rect_filled(h, CornerRadius::ZERO, theme.header_bg);
    let ty = ctx.text_y(h.top());
    let label = |painter: &Painter, state: &mut HexState, text: &str, x0: f32, w: f32| {
        let galley = state.glyphs.get(painter, &g.font, text);
        let x = x0 + ((w - galley.rect.width()) * 0.5).max(0.0);
        painter.add(Shape::Text(
            TextShape::new(Pos2::new(x, ty), galley, theme.header_fg)
                .with_override_text_color(theme.header_fg),
        ));
    };
    if g.addr_digits > 0 {
        label(painter, state, &ctx.cfg.labels.address, g.addr_x, g.addr_w);
    }
    for i in 0..g.cells {
        let off = (i * g.unit_bytes) as u8;
        let galley = state
            .glyphs
            .hex_byte(painter, &g.font, off, ctx.cfg.uppercase);
        // Подпись у левого края ячейки (для широких ячеек — читается как
        // смещение первого байта).
        painter.add(Shape::Text(
            TextShape::new(Pos2::new(g.cell_x(i), ty), galley, theme.header_fg)
                .with_override_text_color(theme.header_fg),
        ));
    }
    if let Some(tx) = g.text_x {
        label(painter, state, &ctx.cfg.labels.text, tx, g.text_w);
    }
    painter.hline(
        h.left()..=h.right(),
        h.bottom() - 0.5,
        Stroke::new(1.0, theme.hair),
    );
}

/// Вертикальные разделители колонок и пунктир между группами.
pub(crate) fn paint_dividers(ctx: &RenderCtx<'_>, painter: &Painter) {
    let g = ctx.g;
    let top = g.outer.top();
    let bottom = g.body.bottom();
    let stroke = Stroke::new(1.0, ctx.theme.hair);
    if ctx.cfg.dividers {
        if g.addr_digits > 0 {
            let x = (g.data_x - g.char_w).round() + 0.5;
            painter.vline(x, top..=bottom, stroke);
        }
        if g.text_x.is_some() {
            // Разделитель привязан к правому краю данных, а не к тексту:
            // при прижатой вправо текстовой колонке зазор между ними большой,
            // и линия посреди пустоты читалась бы как отдельная колонка.
            let x = (g.data_right() + g.char_w * 0.5).round() + 0.5;
            painter.vline(x, top..=bottom, stroke);
        }
        if let Some(ov) = g.overview {
            painter.vline(ov.left().round() + 0.5, top..=bottom, stroke);
        }
    }
    if ctx.cfg.group_dividers && g.group_cells < g.cells {
        let dash = Stroke::new(1.0, ctx.theme.hair);
        let groups = g.cells.div_ceil(g.group_cells);
        for gi in 1..groups {
            let x = (g.cell_x(gi * g.group_cells) - g.char_w * 0.5).round() + 0.5;
            painter.extend(Shape::dashed_line(
                &[Pos2::new(x, g.body.top()), Pos2::new(x, bottom)],
                dash,
                4.0,
                3.0,
            ));
        }
    }
}

/// Гаттер: закладки и энтропия.
pub(crate) fn paint_gutter(ctx: &RenderCtx<'_>, state: &HexState) {
    let g = ctx.g;
    if g.gutter_w <= 0.0 {
        return;
    }
    let theme = ctx.theme;
    let painter = ctx.painter;
    let bpr = g.bpr as u64;
    let win_lo = ctx.base.wrapping_add(ctx.first.saturating_mul(bpr));
    let win_hi = ctx.base.wrapping_add(ctx.last.saturating_mul(bpr));
    let entropy = ctx.cfg.detect.entropy && !state.detected.entropy.is_empty();
    for row in ctx.first..ctx.last {
        let y = ctx.row_y(row);
        let idx = (row - ctx.first) as usize;
        if entropy && let Some(&e) = state.detected.entropy.get(idx) {
            let c = theme.entropy_color(f32::from(e) / 255.0);
            let r = Rect::from_min_size(
                Pos2::new(g.gutter_x + g.gutter_w - 3.0, y + 1.0),
                Vec2::new(3.0, g.row_h - 2.0),
            );
            painter.rect_filled(r, CornerRadius::ZERO, c);
        }
    }
    if !state.bookmarks.is_empty() {
        for (addr, _) in state.bookmarks.iter() {
            let inside = if win_hi >= win_lo {
                addr >= win_lo && addr < win_hi
            } else {
                addr >= win_lo || addr < win_hi
            };
            if !inside {
                continue;
            }
            let row = addr.wrapping_sub(ctx.base) / bpr;
            let y = ctx.row_y(row);
            let cy = y + g.row_h * 0.5;
            let x = g.gutter_x + 1.0;
            let s = (g.row_h * 0.3).clamp(3.0, 6.0);
            painter.add(Shape::convex_polygon(
                vec![
                    Pos2::new(x, cy - s),
                    Pos2::new(x + s, cy),
                    Pos2::new(x, cy + s),
                ],
                theme.bookmark,
                Stroke::NONE,
            ));
        }
    }
}

/// Вспышка цели перехода.
pub(crate) fn paint_flash(ctx: &RenderCtx<'_>, state: &mut HexState) {
    let Some(f) = state.flash else { return };
    let t = ((ctx.now - f.t0) / FLASH_DUR).clamp(0.0, 1.0) as f32;
    if t >= 1.0 {
        state.flash = None;
        return;
    }
    let alpha = (1.0 - t) * (1.0 - t);
    let c = ctx.theme.flash;
    let color =
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (f32::from(c.a()) * alpha) as u8);
    let g = ctx.g;
    let bpr = g.bpr as u64;
    let (lo, hi) = (f.lo, f.hi.min(ctx.len).max(f.lo.saturating_add(1)));
    for row in ctx.first..ctx.last {
        let rs = row.saturating_mul(bpr);
        let re = rs.saturating_add(bpr);
        if hi <= rs || lo >= re {
            continue;
        }
        let a = lo.max(rs) - rs;
        let b = hi.min(re) - rs;
        let y = ctx.row_y(row);
        let c0 = a as usize / g.unit_bytes;
        let c1 = ((b - 1) as usize / g.unit_bytes).min(g.cells.saturating_sub(1));
        let rect = Rect::from_min_max(
            Pos2::new(g.cell_x(c0), y),
            Pos2::new(g.cell_x(c1) + g.cell_w(), y + g.row_h),
        );
        ctx.painter.rect_filled(rect, CornerRadius::same(2), color);
        if let Some(tx) = g.text_x {
            let rect = Rect::from_min_max(
                Pos2::new(tx + a as f32 * g.char_w, y),
                Pos2::new(tx + b as f32 * g.char_w, y + g.row_h),
            );
            ctx.painter.rect_filled(rect, CornerRadius::same(2), color);
        }
    }
}

/// Геометрия скроллбара: `(трек, ползунок)`.
/// Доля ползунка — единственное место, где позиция переводится в `f64`
/// через всю длину источника.
pub(crate) fn scrollbar_rects(
    g: &Geometry,
    scroll: ScrollPos,
    max_scroll: ScrollPos,
) -> Option<(Rect, Rect)> {
    let sb = g.scroll?;
    let track = sb.shrink2(Vec2::new(2.0, 1.0));
    let total = max_scroll.as_f64() + f64::from(g.rows_fitting);
    let ratio = if total > 0.0 {
        (f64::from(g.rows_fitting) / total).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let thumb_h =
        (track.height() * ratio as f32).clamp(24.0_f32.min(track.height()), track.height());
    let t = scroll.ratio(max_scroll) as f32;
    let y = track.top() + (track.height() - thumb_h) * t;
    let thumb = Rect::from_min_size(
        Pos2::new(track.left(), y),
        Vec2::new(track.width(), thumb_h),
    );
    Some((track, thumb))
}

/// Нарисовать скроллбар.
pub(crate) fn paint_scrollbar(
    painter: &Painter,
    g: &Geometry,
    theme: &HexTheme,
    scroll: ScrollPos,
    max_scroll: ScrollPos,
    active: bool,
    hovered: bool,
) {
    let Some((track, thumb)) = scrollbar_rects(g, scroll, max_scroll) else {
        return;
    };
    painter.rect_filled(track, CornerRadius::same(3), theme.hair.gamma_multiply(0.5));
    let alpha = if active {
        220
    } else if hovered {
        180
    } else {
        120
    };
    let c = theme.fg_dim;
    painter.rect_filled(
        thumb,
        CornerRadius::same(3),
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(bytes: &[u8], enc: TextEncoding) -> Vec<(usize, char, bool, bool)> {
        let valid = vec![true; bytes.len()];
        let mut v = Vec::new();
        text_cells(bytes, &valid, enc, |i, c, p, k| v.push((i, c, p, k)));
        v
    }

    #[test]
    fn text_cells_ascii_latin1() {
        let v = collect(b"A\0\xE9", TextEncoding::Ascii);
        assert_eq!(
            v,
            vec![
                (0, 'A', true, false),
                (1, '.', false, false),
                (2, '.', false, false)
            ]
        );
        let v = collect(b"A\0\xE9", TextEncoding::Latin1);
        assert_eq!(v[2], (2, 'é', true, false));
    }

    #[test]
    fn text_cells_utf8_and_utf16() {
        let s = "aЖ€\u{1F600}!".as_bytes(); // 1 + 2 + 3 + 4 + 1
        let v = collect(s, TextEncoding::Utf8);
        assert_eq!(v.len(), s.len());
        assert_eq!(v[0], (0, 'a', true, false));
        assert_eq!(v[1], (1, 'Ж', true, false));
        assert_eq!(v[2], (2, '·', false, true));
        assert_eq!(v[3].1, '€');
        assert_eq!(v[6].1, '\u{1F600}');
        assert_eq!(v[10], (10, '!', true, false));
        // Обрыв последовательности — точка, продолжение — как байт.
        let v = collect(&[0xD0], TextEncoding::Utf8);
        assert_eq!(v, vec![(0, '.', false, false)]);
        let v = collect(&[0xD0, 0x41], TextEncoding::Utf8);
        assert_eq!(v[0].1, '.');
        assert_eq!(v[1], (1, 'A', true, false));
        // UTF-16LE с суррогатной парой.
        let mut u = Vec::new();
        for c in "Hi\u{1F600}".encode_utf16() {
            u.extend_from_slice(&c.to_le_bytes());
        }
        u.push(0x41);
        let v = collect(&u, TextEncoding::Utf16Le);
        assert_eq!(v[0], (0, 'H', true, false));
        assert_eq!(v[1], (1, '·', false, true));
        assert_eq!(v[4].1, '\u{1F600}');
        assert_eq!(v[5..8].iter().filter(|c| c.3).count(), 3);
        assert_eq!(v[8], (8, 'A', true, false), "нечётный хвост — как байт");
    }

    #[test]
    fn text_cells_utf16be() {
        let mut u = Vec::new();
        for c in "Hi\u{1F600}".encode_utf16() {
            u.extend_from_slice(&c.to_be_bytes());
        }
        let v = collect(&u, TextEncoding::Utf16Be);
        assert_eq!(v[0], (0, 'H', true, false));
        assert_eq!(v[2], (2, 'i', true, false));
        assert_eq!(v[4].1, '\u{1F600}');
    }

    #[test]
    fn text_cells_holes() {
        let bytes = *b"ABC";
        let valid = [true, false, true];
        let mut v = Vec::new();
        text_cells(&bytes, &valid, TextEncoding::Utf16Le, |i, c, p, k| {
            v.push((i, c, p, k))
        });
        assert_eq!(v[1].1, '?');
        assert_eq!(v[0].1, 'A');
    }

    #[test]
    fn scrollbar_thumb_bounds() {
        let mut cfg = HexConfig::default();
        cfg.bytes_per_row = crate::config::BytesPerRow::Fixed(16);
        let g = crate::layout::columns(
            Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 200.0)),
            &cfg,
            egui::FontId::monospace(13.0),
            7.0,
            18.0,
            9.0,
            1 << 30,
            0,
            0.0,
            true,
        );
        let max = ScrollPos::max_for(g.total_rows, g.rows_fitting);
        let (track, t0) = scrollbar_rects(&g, ScrollPos::ZERO, max).unwrap();
        let (_, t1) = scrollbar_rects(&g, max, max).unwrap();
        assert!(t0.height() >= 24.0);
        assert!((t0.top() - track.top()).abs() < 1e-3);
        assert!((t1.bottom() - track.bottom()).abs() < 1e-3);
        let past = max.add_rows(1e6);
        assert!(scrollbar_rects(&g, past, max).unwrap().1.bottom() <= track.bottom() + 1e-3);
    }
}
