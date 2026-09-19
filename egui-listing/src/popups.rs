//! Всплывающие элементы: goto (`Ctrl+G`), список xref-ов (`X`), список
//! закладок (`Ctrl+K`), меню «копировать как» (`Ctrl+Shift+C`) и
//! контекстное меню правой кнопки.
//!
//! Все overlay — `egui::Area` в `Order::Foreground` в правом верхнем углу
//! body с `Frame::popup`; Esc закрывает; клик по листингу вне overlay
//! закрывает (см. `input.rs`).

use crate::config::{CopyFormat, ListingConfig};
use crate::events::ListingEvents;
use crate::input::{copy_selection, follow, open_xrefs};
use crate::source::ListingSource;
use crate::state::{ContextTarget, ListingState};
use crate::theme::ListingTheme;
use crate::types::EditableRole;
use crate::widget::Geometry;
use egui::{Color32, Id, Key, Order, Pos2, Response, RichText, Ui, Vec2};

/// Цвет крестика — единый по workspace.
const CLOSE_RED: Color32 = Color32::from_rgb(220, 90, 90);
const POPUP_W: f32 = 340.0;
const POPUP_MARGIN: f32 = 8.0;

// ─── Разбор ввода Ctrl+G ──────────────────────────────────────────────

/// `0x140001000` | `140001000h` | `140001000` | `main` | `main+0x30` |
/// `sub_1400+1C` | `loc_10-4`. Имена приоритетнее hex (`add` — это имя,
/// а не 0xADD).
pub(crate) fn parse_goto(input: &str, source: &dyn ListingSource) -> Result<u64, String> {
    let s = input.trim();
    if s.is_empty() {
        return Err("введите адрес или имя".to_owned());
    }
    // Последний +/- не в начале — разделитель смещения.
    let split = s
        .char_indices()
        .skip(1)
        .filter(|&(_, c)| c == '+' || c == '-')
        .map(|(i, _)| i)
        .last();
    let (base_s, off) = match split {
        Some(i) => {
            let (b, rest) = s.split_at(i);
            let sign = if rest.starts_with('-') { -1i128 } else { 1 };
            let off = parse_number(rest[1..].trim())
                .ok_or_else(|| format!("не понимаю смещение «{}»", &rest[1..]))?;
            (b.trim(), sign * off as i128)
        }
        None => (s, 0i128),
    };
    let base = if let Some(a) = source.resolve_symbol(base_s) {
        a
    } else {
        parse_number(base_s).ok_or_else(|| format!("неизвестное имя или адрес «{base_s}»"))?
    };
    let v = base as i128 + off;
    u64::try_from(v).map_err(|_| "адрес вне диапазона".to_owned())
}

fn parse_number(s: &str) -> Option<u64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    let hex = lower
        .strip_prefix("0x")
        .or_else(|| lower.strip_suffix('h'))
        .unwrap_or(&lower);
    u64::from_str_radix(hex, 16).ok()
}

// ─── Overlays ─────────────────────────────────────────────────────────

fn popup_pos(g: &Geometry) -> Pos2 {
    Pos2::new(
        (g.body.right() - POPUP_W - POPUP_MARGIN).max(g.body.left() + POPUP_MARGIN),
        g.body.top() + POPUP_MARGIN,
    )
}

fn popup_area<R>(ui: &mut Ui, id: Id, g: &Geometry, content: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(popup_pos(g))
        .constrain_to(g.body)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style())
                .show(ui, |ui| {
                    ui.set_width(POPUP_W - 16.0);
                    content(ui)
                })
                .inner
        })
        .inner
}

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

#[allow(clippy::too_many_arguments)]
pub(crate) fn show_popups(
    ui: &mut Ui,
    id: Id,
    g: &Geometry,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    theme: &ListingTheme,
    state: &mut ListingState,
    events: &mut ListingEvents,
) {
    let esc = ui.input(|i| i.key_pressed(Key::Escape));
    if state.goto.is_some() {
        show_goto(ui, id, g, source, state, esc);
    }
    if state.xref_popup.is_some() {
        show_xrefs(ui, id, g, theme, state, esc);
    }
    if state.bookmark_popup {
        show_bookmarks(ui, id, g, theme, state, esc);
    }
    if state.copy_as_menu {
        show_copy_as(ui, id, g, source, cfg, state, events, esc);
    }
}

fn show_goto(
    ui: &mut Ui,
    id: Id,
    g: &Geometry,
    source: &dyn ListingSource,
    state: &mut ListingState,
    esc: bool,
) {
    let edit_id = id.with("goto_edit");
    let mut close = esc;
    let mut submit: Option<String> = None;
    popup_area(ui, id.with("goto"), g, |ui| {
        if header(ui, "Перейти к адресу") {
            close = true;
        }
        let Some(gp) = state.goto.as_mut() else {
            return;
        };
        let resp = ui.add(
            egui::TextEdit::singleline(&mut gp.buffer)
                .id(edit_id)
                .hint_text("0x140001000 · sub_… · main+0x30")
                .font(egui::TextStyle::Monospace)
                .desired_width(f32::INFINITY),
        );
        if gp.focus_pending {
            resp.request_focus();
            gp.focus_pending = false;
        }
        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            submit = Some(gp.buffer.clone());
        }
        if let Some(err) = &gp.error {
            ui.colored_label(CLOSE_RED, err);
        } else {
            ui.weak("Enter — перейти, Esc — закрыть");
        }
    });
    if let Some(text) = submit {
        match parse_goto(&text, source) {
            Ok(addr) => {
                state.goto_address(addr);
                close = true;
            }
            Err(e) => {
                if let Some(gp) = state.goto.as_mut() {
                    gp.error = Some(e);
                    gp.focus_pending = true;
                }
            }
        }
    }
    if close {
        state.goto = None;
        ui.memory_mut(|m| m.request_focus(id));
    }
}

fn show_xrefs(
    ui: &mut Ui,
    id: Id,
    g: &Geometry,
    theme: &ListingTheme,
    state: &mut ListingState,
    esc: bool,
) {
    let mut close = esc;
    let mut goto: Option<u64> = None;
    let Some(p) = state.xref_popup.as_ref() else {
        return;
    };
    let title = format!("Xrefs → 0x{:X}  ({})", p.addr, p.items.len());
    popup_area(ui, id.with("xrefs"), g, |ui| {
        if header(ui, &title) {
            close = true;
        }
        if p.items.is_empty() {
            ui.weak("перекрёстных ссылок нет");
            return;
        }
        let row_h = g.row_h.max(18.0);
        egui::ScrollArea::vertical()
            .max_height(row_h * 12.0)
            .show(ui, |ui| {
                for x in &p.items {
                    let text = format!("{:<5} 0x{:X}  {}", x.kind.short(), x.from, x.label);
                    let r = ui.add(
                        egui::Button::new(RichText::new(text).monospace().color(theme.fg))
                            .frame(false)
                            .min_size(Vec2::new(POPUP_W - 32.0, row_h)),
                    );
                    if r.clicked() {
                        goto = Some(x.from);
                    }
                }
            });
    });
    if let Some(a) = goto {
        state.goto_address(a);
        close = true;
    }
    if close && let Some(p) = state.xref_popup.take() {
        // Вернуть буфер, чтобы следующий `X` не аллоцировал.
        state.xref_scratch = p.items;
        ui.memory_mut(|m| m.request_focus(id));
    }
}

fn show_bookmarks(
    ui: &mut Ui,
    id: Id,
    g: &Geometry,
    theme: &ListingTheme,
    state: &mut ListingState,
    esc: bool,
) {
    let mut close = esc;
    let mut goto: Option<u64> = None;
    let mut remove: Option<u64> = None;
    let count = state.bookmarks.len();
    popup_area(ui, id.with("bookmarks"), g, |ui| {
        if header(ui, &format!("Закладки  ({count})")) {
            close = true;
        }
        if state.bookmarks.is_empty() {
            ui.weak("нет закладок — Ctrl+B на строке");
            return;
        }
        let row_h = g.row_h.max(18.0);
        egui::ScrollArea::vertical()
            .max_height(row_h * 12.0)
            .show(ui, |ui| {
                for (addr, e) in state.bookmarks.iter() {
                    ui.horizontal(|ui| {
                        let slot = e.slot.map_or("   ".to_owned(), |s| format!("[{s}]"));
                        let text = format!("{slot} 0x{addr:X}  {}", e.label);
                        let r = ui.add(
                            egui::Button::new(RichText::new(text).monospace().color(theme.fg))
                                .frame(false)
                                .min_size(Vec2::new(POPUP_W - 60.0, row_h)),
                        );
                        if r.clicked() {
                            goto = Some(addr);
                        }
                        let x = ui.add(
                            egui::Button::new(RichText::new("×").color(CLOSE_RED))
                                .frame(false)
                                .min_size(Vec2::splat(18.0)),
                        );
                        if x.clicked() {
                            remove = Some(addr);
                        }
                    });
                }
            });
    });
    if let Some(a) = remove {
        state.bookmarks.remove(a);
    }
    if let Some(a) = goto {
        state.goto_address(a);
        close = true;
    }
    if close {
        state.bookmark_popup = false;
        ui.memory_mut(|m| m.request_focus(id));
    }
}

#[allow(clippy::too_many_arguments)]
fn show_copy_as(
    ui: &mut Ui,
    id: Id,
    g: &Geometry,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    events: &mut ListingEvents,
    esc: bool,
) {
    let mut close = esc;
    let mut chosen: Option<CopyFormat> = None;
    popup_area(ui, id.with("copy_as"), g, |ui| {
        if header(ui, "Копировать как") {
            close = true;
        }
        for f in CopyFormat::ALL {
            if ui
                .selectable_label(f == cfg.default_copy, f.label())
                .clicked()
            {
                chosen = Some(f);
            }
        }
    });
    if let Some(f) = chosen {
        copy_selection(ui, source, cfg, state, events, f);
        close = true;
    }
    if close {
        state.copy_as_menu = false;
        ui.memory_mut(|m| m.request_focus(id));
    }
}

// ─── Контекстное меню ─────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
pub(crate) fn context_menu(
    _ui: &mut Ui,
    base: &Response,
    g: &Geometry,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    _theme: &ListingTheme,
    state: &mut ListingState,
    events: &mut ListingEvents,
) {
    let n = source.line_count();
    let Some(target) = state.ctx_target else {
        return;
    };
    base.context_menu(|ui| {
        ui.set_min_width(220.0);
        match target {
            ContextTarget::Token { line, token } => {
                let info = state.cache.get(line).and_then(|(l, c, _, _)| {
                    c.token(l, token)
                        .map(|t| (t.text.clone(), t.link, t.symbol, t.editable))
                });
                if let Some((text, link, symbol, editable)) = info {
                    if let Some(lk) = link {
                        let label = match lk {
                            crate::types::LinkTarget::XrefList(_) => "Показать xrefs",
                            _ => "Перейти",
                        };
                        if ui.button(format!("{label}  «{text}»")).clicked() {
                            follow(lk, &text, source, state, events, g.rows_fitting, n);
                            ui.close();
                        }
                    }
                    if cfg.editable && symbol.is_some() && editable == EditableRole::Label {
                        if ui.button("Переименовать…  N").clicked() {
                            crate::edit::begin_edit(state, line, EditableRole::Label, Some(token));
                            ui.close();
                        }
                    }
                    if ui.button(format!("Копировать «{text}»")).clicked() {
                        ui.ctx().copy_text(text.to_string());
                        events.copied = Some(CopyFormat::Code);
                        ui.close();
                    }
                    ui.separator();
                }
                line_items(ui, line, source, cfg, state, events);
            }
            ContextTarget::Line(line) => {
                line_items(ui, line, source, cfg, state, events);
            }
            ContextTarget::Empty => {
                common_items(ui, state);
            }
        }
    });
}

fn line_items(
    ui: &mut Ui,
    line: usize,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    events: &mut ListingEvents,
) {
    let addr = state.cache.get(line).and_then(|(l, _, _, _)| l.address);
    if let Some(a) = addr {
        if ui.button("Xrefs на адрес  X").clicked() {
            open_xrefs(a, source, state, events);
            ui.close();
        }
    }
    if cfg.editable && ui.button("Комментарий…  ;").clicked() {
        crate::edit::begin_edit(state, line, EditableRole::Comment, None);
        ui.close();
    }
    if let Some(a) = addr {
        let has = state.bookmarks.contains(a);
        let label = if has {
            "Снять закладку  Ctrl+B"
        } else {
            "Закладка  Ctrl+B"
        };
        if ui.button(label).clicked() {
            let text = state
                .cache
                .get(line)
                .map(|(_, c, _, _)| c.text.trim().to_owned())
                .unwrap_or_default();
            let added = state.bookmarks.toggle(a, &text);
            events.bookmark_toggled = Some((a, added));
            ui.close();
        }
    }
    ui.separator();
    if cfg.copy_to_clipboard {
        ui.menu_button("Копировать как", |ui| {
            for f in CopyFormat::ALL {
                if ui.button(f.label()).clicked() {
                    copy_selection(ui, source, cfg, state, events, f);
                    ui.close();
                }
            }
        });
    }
    common_items(ui, state);
}

fn common_items(ui: &mut Ui, state: &mut ListingState) {
    if ui.button("Перейти к адресу…  Ctrl+G").clicked() {
        state.open_goto();
        ui.close();
    }
    if ui.button("Закладки…  Ctrl+K").clicked() {
        state.bookmark_popup = true;
        ui.close();
    }
    ui.separator();
    ui.menu_button("Колонки", |ui| {
        let mut show_addr = !state.hide_addr;
        if ui.checkbox(&mut show_addr, "Адрес").changed() {
            state.hide_addr = !show_addr;
        }
        let mut show_bytes = !state.hide_bytes;
        if ui.checkbox(&mut show_bytes, "Байты").changed() {
            state.hide_bytes = !show_bytes;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::LineBuilder;

    struct S;
    impl ListingSource for S {
        fn line_count(&self) -> usize {
            0
        }
        fn build_line(&self, _: usize, _: &mut LineBuilder<'_>) {}
        fn find_by_address(&self, _: u64) -> Option<usize> {
            None
        }
        fn version(&self) -> u64 {
            0
        }
        fn resolve_symbol(&self, name: &str) -> Option<u64> {
            match name {
                "main" => Some(0x1000),
                "add" => Some(0x2000),
                _ => None,
            }
        }
    }

    #[test]
    fn parse_hex_variants() {
        assert_eq!(parse_goto("0x1000", &S), Ok(0x1000));
        assert_eq!(parse_goto("1000h", &S), Ok(0x1000));
        assert_eq!(parse_goto("1000", &S), Ok(0x1000));
        assert_eq!(parse_goto("  0X1000  ", &S), Ok(0x1000));
    }

    #[test]
    fn parse_symbol_and_offsets() {
        assert_eq!(parse_goto("main", &S), Ok(0x1000));
        assert_eq!(parse_goto("main+0x30", &S), Ok(0x1030));
        assert_eq!(parse_goto("main + 30", &S), Ok(0x1030));
        assert_eq!(parse_goto("main-4", &S), Ok(0xFFC));
        assert_eq!(parse_goto("add", &S), Ok(0x2000), "имя приоритетнее hex");
    }

    #[test]
    fn parse_errors() {
        assert!(parse_goto("", &S).is_err());
        assert!(parse_goto("nope", &S).is_err());
        assert!(parse_goto("main+zz", &S).is_err());
        assert!(parse_goto("0-1", &S).is_err(), "отрицательный адрес");
    }
}
