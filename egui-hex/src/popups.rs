//! Overlays: goto (`Ctrl+G`), поиск (`Ctrl+F`), «копировать как»
//! (`Ctrl+Shift+C`), список закладок (`Ctrl+K`) и подсказка при наведении.
//!
//! Все — `egui::Area` в `Order::Foreground` у правого верхнего угла body;
//! закрываются Esc, крестиком или действием. Строки UI — русские, как в
//! листинге.

use std::fmt::Write as _;

use egui::{Color32, Id, Key, Order, Pos2, Response, RichText, Ui, Vec2};
use smallvec::SmallVec;

use crate::config::{CopyFormat, Endian, TextEncoding};
use crate::detect::DetKind;
use crate::events::{HexEvents, HintKind};
use crate::input::{FrameCtx, copy_selection, search_step};
use crate::layout::{Geometry, Hit};
use crate::search::SearchQuery;
use crate::state::{HexState, Pending, ScrollAlign, SearchMode};
use crate::theme::{ByteCategory, HexTheme};

/// Цвет крестика — единый по workspace.
const CLOSE_RED: Color32 = Color32::from_rgb(220, 90, 90);
const POPUP_W: f32 = 380.0;
const POPUP_MARGIN: f32 = 8.0;

// ─── Разбор goto ──────────────────────────────────────────────────────

/// Число: `0x…`/`…h` — hex, `#…`/`0n…` — dec, иначе hex (соглашение
/// hex-редакторов).
pub(crate) fn parse_number(s: &str) -> Option<u64> {
    let s = s.trim().replace('_', "");
    if s.is_empty() {
        return None;
    }
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return u64::from_str_radix(h, 16).ok();
    }
    if let Some(h) = s.strip_suffix('h').or_else(|| s.strip_suffix('H')) {
        return u64::from_str_radix(h, 16).ok();
    }
    if let Some(d) = s.strip_prefix('#').or_else(|| s.strip_prefix("0n")) {
        return d.parse().ok();
    }
    u64::from_str_radix(&s, 16).ok()
}

/// Разобрать ввод goto. Возвращает **адрес**. `+off`/`-off` — от курсора;
/// `name`, `name+0x30` — через `resolve_symbol`.
pub(crate) fn parse_goto(
    input: &str,
    cursor_addr: u64,
    resolve: &dyn Fn(&str) -> Option<u64>,
) -> Result<u64, String> {
    let s = input.trim();
    if s.is_empty() {
        return Err("введите адрес".to_owned());
    }
    // Относительный переход.
    if let Some(rest) = s.strip_prefix('+') {
        let off = parse_number(rest).ok_or_else(|| format!("не понимаю смещение «{rest}»"))?;
        return Ok(cursor_addr.wrapping_add(off));
    }
    if let Some(rest) = s.strip_prefix('-') {
        let off = parse_number(rest).ok_or_else(|| format!("не понимаю смещение «{rest}»"))?;
        return Ok(cursor_addr.wrapping_sub(off));
    }
    // `name+off` / `name-off`: последний +/- не в начале.
    let split = s
        .char_indices()
        .skip(1)
        .filter(|&(_, c)| c == '+' || c == '-')
        .map(|(i, _)| i)
        .last();
    let (base_s, delta) = match split {
        Some(i) => {
            let (b, rest) = s.split_at(i);
            let neg = rest.starts_with('-');
            let off = parse_number(rest[1..].trim())
                .ok_or_else(|| format!("не понимаю смещение «{}»", &rest[1..]))?;
            (b.trim(), if neg { off.wrapping_neg() } else { off })
        }
        None => (s, 0u64),
    };
    let base = if let Some(a) = resolve(base_s) {
        a
    } else {
        parse_number(base_s).ok_or_else(|| format!("неизвестное имя или адрес «{base_s}»"))?
    };
    Ok(base.wrapping_add(delta))
}

// ─── Общее ────────────────────────────────────────────────────────────

fn popup_pos(g: &Geometry, y: f32) -> Pos2 {
    Pos2::new(
        (g.body.right() - POPUP_W - POPUP_MARGIN).max(g.body.left() + POPUP_MARGIN),
        y,
    )
}

/// Панель overlay в цветах темы: не зависит от `egui::Visuals` потребителя
/// (`theme.overlay_bg` / `overlay_fg` / `hair` / `accent`).
fn popup_area<R>(
    ui: &mut Ui,
    id: Id,
    g: &Geometry,
    theme: &HexTheme,
    y: f32,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    egui::Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(popup_pos(g, y))
        .constrain_to(g.outer)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style())
                .fill(theme.overlay_bg)
                .stroke(egui::Stroke::new(1.0, theme.hair))
                .show(ui, |ui| {
                    ui.set_width(POPUP_W - 16.0);
                    let v = ui.visuals_mut();
                    v.override_text_color = Some(theme.overlay_fg);
                    v.widgets.inactive.fg_stroke.color = theme.overlay_fg;
                    v.widgets.hovered.fg_stroke.color = theme.overlay_fg;
                    v.widgets.active.fg_stroke.color = theme.overlay_fg;
                    v.selection.bg_fill = theme.selection;
                    v.selection.stroke.color = theme.accent;
                    content(ui)
                })
                .inner
        })
        .inner
}

/// Заголовок с крестиком. `true` — закрыть.
fn header(ui: &mut Ui, title: &str) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let r = ui.add(
                egui::Button::new(RichText::new("×").color(CLOSE_RED).size(15.0))
                    .frame(false)
                    .min_size(Vec2::splat(18.0)),
            );
            if r.clicked() {
                close = true;
            }
        });
    });
    ui.separator();
    close
}

/// Строка списка: моноширинная, на всю ширину.
fn list_row(ui: &mut Ui, text: &str, color: Color32, current: bool) -> Response {
    let r = ui.add(
        egui::Button::new(RichText::new(text).monospace().color(color))
            .frame(false)
            .fill(if current {
                Color32::from_white_alpha(12)
            } else {
                Color32::TRANSPARENT
            })
            .min_size(Vec2::new(ui.available_width(), 18.0)),
    );
    r
}

/// Все overlays кадра.
pub(crate) fn show_overlays(
    ui: &mut Ui,
    id: Id,
    ctx: &FrameCtx<'_>,
    state: &mut HexState,
    events: &mut HexEvents,
) {
    let esc = state.overlay_open() && ui.input(|i| i.key_pressed(Key::Escape));
    if state.goto_popup.is_some() {
        show_goto(ui, id, ctx, state, events, esc);
    } else if state.search_popup.is_some() {
        show_search(ui, id, ctx, state, events, esc);
    } else if state.copy_popup {
        show_copy_as(ui, id, ctx, state, events, esc);
    } else if state.bookmarks_popup {
        show_bookmarks(ui, id, ctx, state, events, esc);
    } else {
        show_tooltip(ui, id, ctx, state);
    }
}

// ─── Goto ─────────────────────────────────────────────────────────────

fn show_goto(
    ui: &mut Ui,
    id: Id,
    ctx: &FrameCtx<'_>,
    state: &mut HexState,
    events: &mut HexEvents,
    esc: bool,
) {
    let edit_id = id.with("goto_edit");
    let mut close = esc;
    let mut submit: Option<String> = None;
    popup_area(
        ui,
        id.with("goto"),
        ctx.g,
        ctx.theme,
        ctx.g.body.top() + POPUP_MARGIN,
        |ui| {
            if header(ui, "Перейти к адресу") {
                close = true;
            }
            let Some(gp) = state.goto_popup.as_mut() else {
                return;
            };
            let resp = ui.add(
                egui::TextEdit::singleline(&mut gp.buf)
                    .id(edit_id)
                    .hint_text("0x401000 · 401000 · +10 · -0x20 · main+0x30")
                    .font(egui::TextStyle::Monospace)
                    .desired_width(f32::INFINITY),
            );
            if gp.focus {
                resp.request_focus();
                gp.focus = false;
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit = Some(gp.buf.clone());
            }
            if let Some(err) = &gp.error {
                ui.colored_label(CLOSE_RED, err);
            } else {
                ui.weak("Enter — перейти, Esc — закрыть. Числа — hex; `#123` — десятичное.");
            }
        },
    );
    if let Some(text) = submit {
        let cursor_addr = ctx.addr_of(state.cursor);
        let resolve = |name: &str| ctx.view.resolve_symbol(name);
        match parse_goto(&text, cursor_addr, &resolve) {
            Ok(addr) => {
                let off = addr.wrapping_sub(ctx.base);
                if off >= ctx.len && addr >= ctx.base {
                    events.goto_out_of_range = Some(addr);
                    if let Some(gp) = state.goto_popup.as_mut() {
                        gp.error = Some(format!("адрес 0x{addr:X} вне источника"));
                        gp.focus = true;
                    }
                } else if addr < ctx.base {
                    events.goto_out_of_range = Some(addr);
                    if let Some(gp) = state.goto_popup.as_mut() {
                        gp.error = Some(format!("адрес 0x{addr:X} ниже базы 0x{:X}", ctx.base));
                        gp.focus = true;
                    }
                } else {
                    state.goto_offset(off);
                    close = true;
                }
            }
            Err(e) => {
                if let Some(gp) = state.goto_popup.as_mut() {
                    gp.error = Some(e);
                    gp.focus = true;
                }
            }
        }
    }
    if close {
        state.goto_popup = None;
        ui.memory_mut(|m| m.request_focus(id));
    }
}

impl FrameCtx<'_> {
    #[inline]
    pub(crate) fn addr_of(&self, off: u64) -> u64 {
        self.base.wrapping_add(off)
    }
}

// ─── Поиск ────────────────────────────────────────────────────────────

fn show_search(
    ui: &mut Ui,
    id: Id,
    ctx: &FrameCtx<'_>,
    state: &mut HexState,
    events: &mut HexEvents,
    esc: bool,
) {
    let edit_id = id.with("search_edit");
    let mut close = esc;
    let mut run = false;
    let mut step: Option<bool> = None;
    let mut clear = false;
    let stale = state.search.key.is_some_and(|(l, v, p)| {
        l != ctx.len || v != ctx.source.version() || p != state.patches.version()
    });
    popup_area(
        ui,
        id.with("search"),
        ctx.g,
        ctx.theme,
        ctx.g.body.top() + POPUP_MARGIN,
        |ui| {
            if header(ui, "Поиск") {
                close = true;
            }
            let Some(sp) = state.search_popup.as_mut() else {
                return;
            };
            ui.horizontal(|ui| {
                ui.selectable_value(&mut sp.mode, SearchMode::Hex, "Hex");
                ui.selectable_value(&mut sp.mode, SearchMode::Text, "Текст");
                ui.selectable_value(&mut sp.mode, SearchMode::Int, "Целое");
                match sp.mode {
                    SearchMode::Text => {
                        egui::ComboBox::from_id_salt(id.with("enc"))
                            .selected_text(sp.encoding.label())
                            .width(90.0)
                            .show_ui(ui, |ui| {
                                for e in [
                                    TextEncoding::Ascii,
                                    TextEncoding::Latin1,
                                    TextEncoding::Utf8,
                                    TextEncoding::Utf16Le,
                                ] {
                                    ui.selectable_value(&mut sp.encoding, e, e.label());
                                }
                            });
                        ui.checkbox(&mut sp.ignore_case, "без регистра");
                    }
                    SearchMode::Int => {
                        egui::ComboBox::from_id_salt(id.with("width"))
                            .selected_text(format!("{} байт", sp.width))
                            .width(70.0)
                            .show_ui(ui, |ui| {
                                for w in [1u8, 2, 4, 8] {
                                    ui.selectable_value(&mut sp.width, w, format!("{w} байт"));
                                }
                            });
                        ui.selectable_value(&mut sp.endian, Endian::Little, "LE");
                        ui.selectable_value(&mut sp.endian, Endian::Big, "BE");
                    }
                    SearchMode::Hex => {}
                }
            });
            let hint = match sp.mode {
                SearchMode::Hex => "4D 5A ?? 00 · 4? · 0x90",
                SearchMode::Text => "строка",
                SearchMode::Int => "число: 1234 · -1 · 0x1F",
            };
            let resp = ui.add(
                egui::TextEdit::singleline(&mut sp.buf)
                    .id(edit_id)
                    .hint_text(hint)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(f32::INFINITY),
            );
            if sp.focus {
                resp.request_focus();
                sp.focus = false;
            }
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if ui.input(|i| i.key_pressed(Key::F3)) {
                step = Some(!ui.input(|i| i.modifiers.shift));
            }
            ui.horizontal(|ui| {
                if ui.button("Найти").clicked() || enter {
                    run = true;
                }
                if ui
                    .add_enabled(!state.search.results.is_empty(), egui::Button::new("↑"))
                    .clicked()
                {
                    step = Some(false);
                }
                if ui
                    .add_enabled(!state.search.results.is_empty(), egui::Button::new("↓"))
                    .clicked()
                {
                    step = Some(true);
                }
                if ui
                    .add_enabled(state.search.query.is_some(), egui::Button::new("Сброс"))
                    .clicked()
                {
                    clear = true;
                }
                let s = &state.search;
                if let Some(err) = &s.error {
                    ui.colored_label(CLOSE_RED, err);
                } else if s.running() {
                    ui.add(
                        egui::ProgressBar::new(s.progress())
                            .desired_width(80.0)
                            .show_percentage(),
                    );
                    ui.weak(format!("{}", s.total));
                } else if s.query.is_some() {
                    let cur = s.current.map_or(0, |c| c + 1);
                    let mut t = format!("{cur} / {}", s.total);
                    if (s.results.len() as u64) < s.total {
                        let _ = write!(t, " (сохранено {})", s.results.len());
                    }
                    ui.label(t);
                    if stale {
                        ui.colored_label(Color32::from_rgb(240, 170, 60), "устарели");
                    }
                }
            });
            ui.weak("Enter — найти / далее, F3 · Shift+F3 — по совпадениям, Esc — закрыть");
        },
    );
    if clear {
        state.search.clear();
    }
    if run {
        let same_query = state.search.query.as_ref().is_some_and(|q| {
            state
                .search_popup
                .as_ref()
                .is_some_and(|sp| *q == build_query(sp))
        });
        if same_query && !state.search.results.is_empty() && !stale {
            step = Some(true);
        } else if let Some(sp) = state.search_popup.as_ref() {
            let q = build_query(sp);
            state.find(q, ctx.len, ctx.cfg);
            if state.search.error.is_none() {
                // Первое совпадение — после завершения задачи; чтобы не
                // ждать, перейдём к первому, как только оно появится.
                state.search.current = None;
            }
        }
    }
    if let Some(forward) = step {
        search_step(ctx, state, events, forward);
    }
    // Автопереход к первому совпадению после запуска.
    if state.search.current.is_none()
        && !state.search.results.is_empty()
        && state.search.query.is_some()
        && state.search.error.is_none()
    {
        let i = state.search.next_from(state.cursor).unwrap_or(0);
        state.search.current = Some(i);
        state.pending = Some(Pending::Goto {
            offset: state.search.results[i],
            push_history: true,
            select_len: Some(state.search.pattern.len() as u64),
            flash: true,
            align: ScrollAlign::Center,
        });
    }
    if close {
        state.search_popup = None;
        ui.memory_mut(|m| m.request_focus(id));
    }
}

fn build_query(sp: &crate::state::SearchPopup) -> SearchQuery {
    match sp.mode {
        SearchMode::Hex => SearchQuery::Hex(sp.buf.clone()),
        SearchMode::Text => SearchQuery::Text {
            text: sp.buf.clone(),
            encoding: sp.encoding,
            ignore_case: sp.ignore_case,
        },
        SearchMode::Int => {
            let t = sp.buf.trim();
            let value = if let Some(rest) = t.strip_prefix('-') {
                parse_number(rest).map_or(i128::MIN, |v| -(v as i128))
            } else {
                // Целое по умолчанию десятичное; `0x` — hex.
                let dec = t.replace('_', "").parse::<i128>().ok();
                dec.or_else(|| parse_number(t).map(i128::from))
                    .unwrap_or(i128::MIN)
            };
            SearchQuery::Integer {
                value,
                width: sp.width,
                endian: sp.endian,
            }
        }
    }
}

// ─── Копировать как ───────────────────────────────────────────────────

fn show_copy_as(
    ui: &mut Ui,
    id: Id,
    ctx: &FrameCtx<'_>,
    state: &mut HexState,
    events: &mut HexEvents,
    esc: bool,
) {
    let mut close = esc;
    let mut pick: Option<CopyFormat> = None;
    popup_area(
        ui,
        id.with("copy_as"),
        ctx.g,
        ctx.theme,
        ctx.g.body.top() + POPUP_MARGIN,
        |ui| {
            if header(ui, "Копировать как") {
                close = true;
            }
            for f in CopyFormat::ALL {
                let cur = f == ctx.cfg.copy_format;
                if list_row(ui, f.label(), ctx.theme.fg, cur).clicked() {
                    pick = Some(f);
                }
            }
        },
    );
    if let Some(f) = pick {
        copy_selection(ui, ctx, state, events, f);
        close = true;
    }
    if close {
        state.copy_popup = false;
        ui.memory_mut(|m| m.request_focus(id));
    }
}

// ─── Закладки ─────────────────────────────────────────────────────────

fn show_bookmarks(
    ui: &mut Ui,
    id: Id,
    ctx: &FrameCtx<'_>,
    state: &mut HexState,
    events: &mut HexEvents,
    esc: bool,
) {
    let mut close = esc;
    let mut go: Option<u64> = None;
    let mut remove: Option<u64> = None;
    let cursor_addr = ctx.addr_of(state.cursor);
    popup_area(
        ui,
        id.with("bookmarks"),
        ctx.g,
        ctx.theme,
        ctx.g.body.top() + POPUP_MARGIN,
        |ui| {
            if header(ui, "Закладки") {
                close = true;
            }
            if state.bookmarks.is_empty() {
                ui.weak("Пусто. Ctrl+B — добавить, Ctrl+Shift+1…9 — слот.");
                return;
            }
            let mut text = String::new();
            egui::ScrollArea::vertical()
                .max_height(240.0)
                .show(ui, |ui| {
                    for (addr, e) in state.bookmarks.iter() {
                        text.clear();
                        match e.slot {
                            Some(s) => {
                                let _ = write!(text, "[{s}] ");
                            }
                            None => text.push_str("    "),
                        }
                        let _ = write!(text, "0x{addr:X}  {}", e.label);
                        ui.horizontal(|ui| {
                            let r = list_row(ui, &text, ctx.theme.fg, addr == cursor_addr);
                            if r.clicked() {
                                go = Some(addr);
                            }
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("×").color(CLOSE_RED))
                                        .frame(false),
                                )
                                .clicked()
                            {
                                remove = Some(addr);
                            }
                        });
                    }
                });
            ui.weak("Клик — перейти, × — удалить, Esc — закрыть");
        },
    );
    if let Some(a) = remove {
        state.bookmarks.remove(a);
        events.bookmarks_changed = true;
    }
    if let Some(a) = go {
        state.goto_offset(a.wrapping_sub(ctx.base));
    }
    if close {
        state.bookmarks_popup = false;
        ui.memory_mut(|m| m.request_focus(id));
    }
}

// ─── Подсказка ────────────────────────────────────────────────────────

fn show_tooltip(ui: &mut Ui, id: Id, ctx: &FrameCtx<'_>, state: &mut HexState) {
    let any_down = ui.input(|i| i.pointer.any_down());
    if any_down || state.drag.is_some() {
        return;
    }
    let Some(Hit::Cell {
        offset,
        exact: true,
        ..
    }) = state.hover
    else {
        return;
    };
    let addr = ctx.addr_of(offset);
    let byte = state.byte_at(ctx.source, offset);
    let mut hint = crate::events::Hint::default();
    // Стандартные строки.
    let d = ctx.g.addr_digits;
    let mut title = format!("0x{addr:0d$X}");
    if ctx.base != 0 {
        let _ = write!(title, "  (смещение 0x{offset:X})");
    }
    hint.title(title);
    match byte {
        Some(b) => {
            let ch = if (0x20..=0x7E).contains(&b) {
                format!("  '{}'", char::from(b))
            } else {
                String::new()
            };
            hint.text(format!(
                "0x{b:02X}  {b}  0b{b:08b}{ch}  · {}",
                ByteCategory::of(b).label()
            ));
        }
        None => {
            hint.warning("недоступно (дырка источника)");
        }
    }
    if let Some(orig) = state.patches.original(offset) {
        hint.text(format!("патч: было 0x{orig:02X}"));
    }
    let mut stack: SmallVec<[crate::regions::RegionId; 4]> = SmallVec::new();
    ctx.regions.stack_at(addr, &mut stack);
    for id in stack.iter() {
        if let Some(r) = ctx.regions.get(*id) {
            hint.text(format!(
                "{}: {}  [0x{:X}..0x{:X})",
                r.kind.label(),
                r.label,
                r.start,
                r.end
            ));
        }
    }
    for s in state.detected.at(offset) {
        match s.kind {
            DetKind::Ascii => hint.dim(format!("строка ASCII, {} байт", s.end - s.start)),
            DetKind::Utf16 => hint.dim(format!(
                "строка UTF-16LE, {} символов",
                (s.end - s.start) / 2
            )),
            DetKind::Pointer => {
                let name = ctx
                    .view
                    .resolve_pointer(s.value)
                    .map_or(String::new(), |n| format!("  {n}"));
                hint.dim(format!("указатель → 0x{:X}{name}", s.value))
            }
        };
    }
    ctx.view.hint(addr, byte, &mut hint);
    if hint.is_empty() {
        return;
    }
    let theme = ctx.theme;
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
                    ui.label(RichText::new(&l.text).strong().monospace().color(theme.fg));
                }
                HintKind::Text => {
                    ui.label(RichText::new(&l.text).monospace());
                }
                HintKind::Dim => {
                    ui.weak(&l.text);
                }
                HintKind::Warning => {
                    ui.colored_label(theme.tooltip_warning, format!("⚠ {}", l.text));
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(parse_number("0x10"), Some(16));
        assert_eq!(parse_number("10h"), Some(16));
        assert_eq!(parse_number("10"), Some(16), "bare — hex");
        assert_eq!(parse_number("#10"), Some(10));
        assert_eq!(parse_number("0n10"), Some(10));
        assert_eq!(parse_number("1_000"), Some(0x1000));
        assert_eq!(parse_number("zz"), None);
        assert_eq!(parse_number(""), None);
    }

    #[test]
    fn goto_grammar() {
        let resolve = |n: &str| match n {
            "main" => Some(0x1000),
            _ => None,
        };
        assert_eq!(parse_goto("0x40", 0, &resolve), Ok(0x40));
        assert_eq!(parse_goto("+10", 0x100, &resolve), Ok(0x110));
        assert_eq!(parse_goto("-0x10", 0x100, &resolve), Ok(0xF0));
        assert_eq!(parse_goto("main", 0, &resolve), Ok(0x1000));
        assert_eq!(parse_goto("main+0x30", 0, &resolve), Ok(0x1030));
        assert_eq!(parse_goto("main-4", 0, &resolve), Ok(0xFFC));
        assert_eq!(parse_goto("#256", 0, &resolve), Ok(256));
        assert!(parse_goto("", 0, &resolve).is_err());
        assert!(parse_goto("nope", 0, &resolve).is_err());
        assert!(parse_goto("main+zz", 0, &resolve).is_err());
    }
}
