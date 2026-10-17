//! Всплывающие элементы: goto (`Ctrl+G`), панель xref-ов (`X`), списки
//! закладок (`Ctrl+K`) и маркеров (`Ctrl+M`), popup маркера (`M`), меню
//! «копировать как» (`Ctrl+Shift+C`) и контекстное меню правой кнопки.
//!
//! Два класса overlay:
//! - **временные** (goto, маркер, copy-as) — с текстовым полем/выбором;
//!   закрываются Esc, кликом по листингу или действием;
//! - **панели** (xrefs, закладки, маркеры) — списки для навигации;
//!   остаются открытыми при переходах по элементам, закрываются только ×,
//!   Esc или повторным хоткеем.
//!
//! Все — `egui::Area` в `Order::Foreground` у правого верхнего угла body.

use crate::config::{CopyFormat, ListingConfig};
use crate::events::ListingEvents;
use crate::input::{copy_selection, follow, open_mark_popup, open_xrefs, refresh_xrefs};
use crate::source::ListingSource;
use crate::state::{ContextTarget, ListingState};
use crate::theme::ListingTheme;
use crate::types::{EditableRole, Xref};
use crate::widget::Geometry;
use egui::{Color32, CornerRadius, Id, Key, Order, Pos2, Response, RichText, Ui, Vec2};
use egui_mods_core::text::{elided_job, line_center_y};

const POPUP_W: f32 = 360.0;
const POPUP_MARGIN: f32 = 8.0;

/// Только presentation ограничивается по Unicode и ширине. Полный token
/// остается payload перехода/копирования; цвет наследуется от popup theme.
fn token_action_button(ui: &mut Ui, caption: &str, preview: &str, body_width: f32) -> Response {
    let width = (body_width.min(480.0) - 2.0 * ui.spacing().button_padding.x).max(0.0);
    let job = elided_job(
        format!("{caption}«{preview}»"),
        egui::TextFormat {
            font_id: egui::TextStyle::Button.resolve(ui.style()),
            color: Color32::PLACEHOLDER,
            ..Default::default()
        },
        width,
    );
    // WidgetText::LayoutJob заново получает wrapping от Button/UI. Готовая
    // galley сохраняет ограничение ширины и max_rows исходного elided_job.
    let galley = ui.painter().layout_job(job);
    ui.add(egui::Button::new(galley).wrap_mode(egui::TextWrapMode::Truncate))
}

// ─── Разбор ввода Ctrl+G ──────────────────────────────────────────────

/// `0x140001000` | `140001000h` | `140001000` | `main` | `main+0x30` |
/// `sub_1400+1C` | `loc_10-4`. Имена приоритетнее hex (`add` — это имя,
/// а не 0xADD).
pub(crate) fn parse_goto(input: &str, source: &dyn ListingSource) -> Result<u64, String> {
    let s = input.trim();
    if s.is_empty() {
        return Err("введите адрес или имя".to_owned());
    }
    // Полное имя может содержать +/-; оно приоритетнее выражения со смещением.
    if let Some(addr) = source.resolve_symbol(s) {
        return Ok(addr);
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
    let base = if split.is_some()
        && let Some(a) = source.resolve_symbol(base_s)
    {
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

// ─── Общее ────────────────────────────────────────────────────────────

fn popup_pos(g: &Geometry, y: f32) -> Pos2 {
    Pos2::new(
        (g.body.right() - POPUP_W - POPUP_MARGIN).max(g.body.left() + POPUP_MARGIN),
        y,
    )
}

/// Y для следующей панели — под уже показанной (по её фактическому
/// прямоугольнику из памяти egui).
fn next_panel_y(ui: &Ui, area_id: Id, fallback: f32) -> f32 {
    ui.memory(|m| m.area_rect(area_id))
        .map_or(fallback + 28.0, |r| r.bottom() + POPUP_MARGIN)
}

fn popup_area<R>(
    ui: &mut Ui,
    id: Id,
    g: &Geometry,
    y: f32,
    theme: &ListingTheme,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    egui::Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(popup_pos(g, y))
        .constrain_to(g.body)
        .show(ui.ctx(), |ui| {
            crate::theme::popup_style(ui.style_mut(), theme);
            egui::Frame::popup(ui.style())
                .show(ui, |ui| {
                    ui.set_width(POPUP_W - 16.0);
                    content(ui)
                })
                .inner
        })
        .inner
}

fn header(ui: &mut Ui, theme: &ListingTheme, title: &str) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let r = ui.add(
                egui::Button::new(RichText::new("×").color(theme.close).size(15.0))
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

/// Однострочное превью: управляющие символы не меняют высоту строки.
/// Полное исходное значение остается доступно в подсказке.
fn paint_list_text(ui: &Ui, rect: egui::Rect, text: &str, color: Color32) {
    let preview: String = text
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    let job = elided_job(
        preview,
        egui::TextFormat {
            font_id: egui::TextStyle::Monospace.resolve(ui.style()),
            color: Color32::PLACEHOLDER,
            ..Default::default()
        },
        (rect.width() - 8.0).max(0.0),
    );
    let galley = ui.painter().layout_job(job);
    let pos = Pos2::new(rect.left() + 4.0, rect.center().y - line_center_y(&galley));
    ui.painter()
        .with_clip_rect(rect.intersect(ui.clip_rect()))
        .galley(pos, galley, color);
}

/// Строка списка имеет точную высоту без межстрочного spacing show_rows.
fn list_row(
    ui: &mut Ui,
    theme: &ListingTheme,
    text: &str,
    current: bool,
    row_h: f32,
    width: f32,
) -> Response {
    let color = if current { theme.accent } else { theme.fg };
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width.max(0.0), row_h), egui::Sense::click());
    if current {
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, theme.selection);
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, theme.hover);
    }
    paint_list_text(ui, rect, text, color);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text));
    response.on_hover_text(text)
}

/// Заголовки секций и сообщения занимают тот же шаг, что элементы списка.
fn list_note(ui: &mut Ui, text: &str, color: Color32, row_h: f32) {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), egui::Sense::hover());
    paint_list_text(ui, rect, text, color);
    response.on_hover_text(text);
}

/// Horizontal резервирует как минимум interact_size.y. Учитываем этот
/// минимум и метрики фактического шрифта, иначе шаг show_rows расходится
/// с размещением вложенных строк. Межстрочный spacing добавляет show_rows.
fn list_row_height(ui: &Ui, g: &Geometry) -> f32 {
    g.row_h
        .max(18.0)
        .max(ui.spacing().interact_size.y)
        .max(ui.text_style_height(&egui::TextStyle::Monospace) + 4.0)
}

/// Точная высота без внутреннего padding и размера шрифта обычной Button.
fn list_delete(ui: &mut Ui, theme: &ListingTheme, row_h: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(18.0, row_h), egui::Sense::click());
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if response.hovered() {
        painter.rect_filled(rect, CornerRadius::ZERO, theme.hover);
    }
    egui_mods_core::paint::cross(&painter, rect.center(), 3.0, (1.0, theme.close));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Удалить закладку")
    });
    response.on_hover_text("Удалить закладку")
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
    // Панели — стопкой сверху вниз, каждая под предыдущей.
    let mut y = g.body.top() + POPUP_MARGIN;
    if state.xrefs_popup().is_some() {
        show_xrefs(ui, id, g, source, theme, state, events, y);
        y = next_panel_y(ui, id.with("xrefs"), y);
    }
    if state.bookmark_popup {
        show_bookmarks(ui, id, g, theme, state, y);
        y = next_panel_y(ui, id.with("bookmarks"), y);
    }
    if state.mark_list_popup {
        show_marks_list(ui, id, g, theme, state, y);
    }
    // Временные — поверх панелей, у верхнего края.
    if state.goto.is_some() {
        show_goto(ui, id, g, source, theme, state, esc);
    }
    if state.mark_popup.is_some() {
        show_mark_popup(ui, id, g, source, cfg, theme, state, events, esc);
    }
    if state.copy_as_menu {
        show_copy_as(ui, id, g, source, cfg, theme, state, events, esc);
    }
}

// ─── Goto ─────────────────────────────────────────────────────────────

fn show_goto(
    ui: &mut Ui,
    id: Id,
    g: &Geometry,
    source: &dyn ListingSource,
    theme: &ListingTheme,
    state: &mut ListingState,
    esc: bool,
) {
    let edit_id = id.with("goto_edit");
    let mut close = esc;
    let mut submit: Option<String> = None;
    popup_area(
        ui,
        id.with("goto"),
        g,
        g.body.top() + POPUP_MARGIN,
        theme,
        |ui| {
            if header(ui, theme, "Перейти к адресу") {
                close = true;
            }
            let Some(gp) = state.goto.as_mut() else {
                return;
            };
            let owned_focus = ui.memory(|m| m.has_focus(edit_id));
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
            let another_receiver =
                ui.memory(|m| m.focused().is_some_and(|focused| focused != edit_id));
            // lost_focus сохраняется два кадра; чужой Enter после handoff
            // не подтверждает этот popup. Собственный singleline Enter
            // снимает фокус, поэтому владение фиксируем до TextEdit.
            if owned_focus
                && resp.lost_focus()
                && ui.input(|i| i.key_pressed(Key::Enter))
                && !another_receiver
            {
                submit = Some(gp.buffer.clone());
            }
            if let Some(err) = &gp.error {
                ui.colored_label(theme.error, err);
            } else {
                ui.weak("Enter — перейти, Esc — закрыть");
            }
        },
    );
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

// ─── Xrefs ────────────────────────────────────────────────────────────

fn xref_row_text(x: &Xref, out: &mut String) {
    use std::fmt::Write as _;
    out.clear();
    let _ = write!(out, "{:<5} 0x{:X}  {}", x.kind.short(), x.addr, x.label);
}

#[allow(clippy::too_many_arguments)]
fn show_xrefs(
    ui: &mut Ui,
    id: Id,
    g: &Geometry,
    source: &dyn ListingSource,
    theme: &ListingTheme,
    state: &mut ListingState,
    events: &mut ListingEvents,
    y: f32,
) {
    let mut close = false;
    let mut refresh = false;
    let mut goto: Option<u64> = None;
    let status = state.xrefs_status();
    let ready = status.is_none_or(|s| matches!(s, crate::xref_status::XrefStatus::Ready));
    let Some(p) = state.xrefs_popup() else {
        return;
    };
    let cur = state.cursor_address();
    let title = if p.title.is_empty() {
        format!("Xrefs  0x{:X}", p.addr)
    } else {
        format!("Xrefs  0x{:X}  {}", p.addr, p.title)
    };
    let row_h = list_row_height(ui, g);
    let mut buf = String::new();
    let from_header = 1 + p.to.len().max(1);
    let total_rows = from_header + 1 + p.from.len().max(1);
    popup_area(ui, id.with("xrefs"), g, y, theme, |ui| {
        if header(ui, theme, &title) {
            close = true;
        }
        if let Some(status) = status {
            match status {
                crate::xref_status::XrefStatus::Loading => {
                    ui.weak("Загрузка ссылок…");
                }
                crate::xref_status::XrefStatus::Ready => {}
                crate::xref_status::XrefStatus::Error(error) => {
                    // Чужой текст не должен расширять popup или менять row geometry.
                    let (rect, response) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), row_h),
                        egui::Sense::hover(),
                    );
                    paint_list_text(ui, rect, &format!("Ошибка: {error}"), theme.error);
                    response.on_hover_text(error);
                }
                crate::xref_status::XrefStatus::Stale => {
                    ui.weak("Ссылки устарели — обновите список");
                }
            }
            refresh = ui.button("Обновить ссылки").clicked();
        }
        egui::ScrollArea::vertical()
            .id_salt("xref_rows")
            .max_height(row_h * 16.0)
            .show_rows(ui, row_h, total_rows, |ui, range| {
                for index in range {
                    if index == 0 {
                        list_note(
                            ui,
                            &format!(
                                "{} на адрес  ({})",
                                egui_icons::icons::ICON_ARROW_FORWARD.codepoint,
                                p.to.len()
                            ),
                            theme.fg_dim,
                            row_h,
                        );
                    } else if index == from_header {
                        list_note(
                            ui,
                            &format!(
                                "{} из строки  ({})",
                                egui_icons::icons::ICON_ARROW_BACK.codepoint,
                                p.from.len()
                            ),
                            theme.fg_dim,
                            row_h,
                        );
                    } else {
                        let (section, entries, offset, empty_text) = if index < from_header {
                            ("to", &p.to, index - 1, "   никто не ссылается")
                        } else {
                            (
                                "from",
                                &p.from,
                                index - from_header - 1,
                                "   строка никуда не ссылается",
                            )
                        };
                        if entries.is_empty() {
                            list_note(
                                ui,
                                if ready {
                                    empty_text
                                } else {
                                    "   результат пока недоступен"
                                },
                                theme.fg_dim,
                                row_h,
                            );
                        } else {
                            let x = &entries[offset];
                            xref_row_text(x, &mut buf);
                            ui.push_id((section, offset), |ui| {
                                let width = ui.available_width();
                                if list_row(ui, theme, &buf, cur == Some(x.addr), row_h, width)
                                    .clicked()
                                {
                                    goto = Some(x.addr);
                                }
                            });
                        }
                    }
                }
            });
        ui.separator();
        ui.weak("клик — перейти (панель остаётся), Esc / × — закрыть");
    });
    if let Some(a) = goto {
        state.goto_address(a);
        // Кнопка-строка забрала egui-фокус — вернуть листингу, иначе
        // хоткеи молчат до клика.
        ui.memory_mut(|m| m.request_focus(id));
    }
    if close {
        state.close_xrefs();
        ui.memory_mut(|m| m.request_focus(id));
    } else if refresh {
        refresh_xrefs(source, state, events);
        ui.memory_mut(|m| m.request_focus(id));
    }
}

// ─── Закладки ─────────────────────────────────────────────────────────

fn show_bookmarks(
    ui: &mut Ui,
    id: Id,
    g: &Geometry,
    theme: &ListingTheme,
    state: &mut ListingState,
    y: f32,
) {
    let mut close = false;
    let mut goto: Option<u64> = None;
    let mut remove: Option<u64> = None;
    let count = state.bookmarks.len();
    let cur = state.cursor_address();
    let row_h = list_row_height(ui, g);
    let addresses = state.bookmarks.indexed_addresses();
    popup_area(ui, id.with("bookmarks"), g, y, theme, |ui| {
        if header(ui, theme, &format!("Закладки  ({count})")) {
            close = true;
        }
        if state.bookmarks.is_empty() {
            ui.weak("нет закладок — Ctrl+B на строке");
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("bookmark_rows")
            .max_height(row_h * 12.0)
            .show_rows(ui, row_h, addresses.len(), |ui, range| {
                for index in range {
                    let addr = addresses[index];
                    let Some(e) = state.bookmarks.get(addr) else {
                        continue;
                    };
                    ui.push_id(addr, |ui| {
                        ui.horizontal(|ui| {
                            let s = e.slot.map_or("   ".to_owned(), |s| format!("[{s}]"));
                            let text = format!("{s} 0x{addr:X}  {}", e.label);
                            let width = (ui.available_width() - 18.0 - ui.spacing().item_spacing.x)
                                .max(0.0);
                            if list_row(ui, theme, &text, cur == Some(addr), row_h, width).clicked()
                            {
                                goto = Some(addr);
                            }
                            let x = list_delete(ui, theme, row_h);
                            if x.clicked() {
                                remove = Some(addr);
                            }
                        });
                    });
                }
            });
    });
    if let Some(a) = remove {
        state.bookmarks.remove(a);
        ui.memory_mut(|m| m.request_focus(id));
    }
    if let Some(a) = goto {
        state.goto_address(a);
        ui.memory_mut(|m| m.request_focus(id));
    }
    if close {
        state.bookmark_popup = false;
        ui.memory_mut(|m| m.request_focus(id));
    }
}

// ─── Маркеры ──────────────────────────────────────────────────────────

fn show_marks_list(
    ui: &mut Ui,
    id: Id,
    g: &Geometry,
    theme: &ListingTheme,
    state: &mut ListingState,
    y: f32,
) {
    let mut close = false;
    let mut goto: Option<u64> = None;
    let count = state.marks.len();
    let cur = state.cursor_address();
    let row_h = list_row_height(ui, g);
    let addresses = state.marks.indexed_addresses();
    popup_area(ui, id.with("marks"), g, y, theme, |ui| {
        if header(ui, theme, &format!("Маркеры  ({count})")) {
            close = true;
        }
        if state.marks.is_empty() {
            ui.weak("нет маркеров — M на строке или выделении");
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("mark_rows")
            .max_height(row_h * 12.0)
            .show_rows(ui, row_h, addresses.len(), |ui, range| {
                for index in range {
                    let addr = addresses[index];
                    let Some(m) = state.marks.get(addr) else {
                        continue;
                    };
                    ui.push_id(addr, |ui| {
                        ui.horizontal(|ui| {
                            let (rect, _) = ui.allocate_exact_size(
                                Vec2::new(10.0, row_h - 6.0),
                                egui::Sense::hover(),
                            );
                            ui.painter()
                                .rect_filled(rect, CornerRadius::same(2), m.color);
                            let text = format!("0x{addr:X}  {}", m.label);
                            let width = ui.available_width();
                            if list_row(ui, theme, &text, cur == Some(addr), row_h, width).clicked()
                            {
                                goto = Some(addr);
                            }
                        });
                    });
                }
            });
    });
    if let Some(a) = goto {
        state.goto_address(a);
        ui.memory_mut(|m| m.request_focus(id));
    }
    if close {
        state.mark_list_popup = false;
        ui.memory_mut(|m| m.request_focus(id));
    }
}

#[allow(clippy::too_many_arguments)]
fn show_mark_popup(
    ui: &mut Ui,
    id: Id,
    g: &Geometry,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    theme: &ListingTheme,
    state: &mut ListingState,
    events: &mut ListingEvents,
    esc: bool,
) {
    if crate::bulk::reject_oversized_popup(cfg, state, events) {
        ui.memory_mut(|m| m.request_focus(id));
        return;
    }
    if let Some(popup) = state.mark_popup.as_mut() {
        popup.color_idx = popup.color_idx.min(theme.mark_palette.len() - 1);
    }
    let edit_id = id.with("mark_edit");
    let mut close = esc;
    let mut apply = false;
    let mut remove = false;
    let n_addr = state.mark_popup.as_ref().map_or(0, |p| p.addresses.len());
    let mut original_color = state
        .mark_popup_original_color
        .filter(|_| state.mark_popup_source.is_some());
    let mut palette_chosen = false;
    let title = if n_addr > 1 {
        format!("Маркер на {n_addr} строк")
    } else {
        "Маркер".to_owned()
    };
    popup_area(
        ui,
        id.with("mark"),
        g,
        g.body.top() + POPUP_MARGIN,
        theme,
        |ui| {
            if header(ui, theme, &title) {
                close = true;
            }
            let Some(p) = state.mark_popup.as_mut() else {
                return;
            };
            p.color_idx = p.color_idx.min(theme.mark_palette.len() - 1);
            ui.horizontal(|ui| {
                if let Some(color) = original_color
                    && !theme
                        .mark_palette
                        .iter()
                        .any(|(_, palette_color)| *palette_color == color)
                {
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(rect.shrink(2.0), CornerRadius::same(4), color);
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::same(5),
                        egui::Stroke::new(2.0, theme.fg),
                        egui::StrokeKind::Inside,
                    );
                    response.on_hover_text("Сохраненный цвет: сохранится при изменении подписи");
                }
                for (i, (name, color)) in theme.mark_palette.iter().enumerate() {
                    let size = Vec2::splat(22.0);
                    let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
                    let selected = original_color.map_or(p.color_idx == i, |original| {
                        theme
                            .mark_palette
                            .iter()
                            .position(|(_, color)| *color == original)
                            == Some(i)
                    });
                    ui.painter()
                        .rect_filled(rect.shrink(2.0), CornerRadius::same(4), *color);
                    if selected {
                        ui.painter().rect_stroke(
                            rect,
                            CornerRadius::same(5),
                            egui::Stroke::new(2.0, theme.fg),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let r = r.on_hover_text(*name);
                    if r.clicked() {
                        p.color_idx = i;
                        original_color = None;
                        palette_chosen = true;
                    }
                }
            });
            let owned_focus = ui.memory(|m| m.has_focus(edit_id));
            let resp = ui.add(
                egui::TextEdit::singleline(&mut p.label)
                    .id(edit_id)
                    .hint_text("подпись (необязательно)")
                    .desired_width(f32::INFINITY),
            );
            if p.focus_pending {
                resp.request_focus();
                p.focus_pending = false;
            }
            let another_receiver =
                ui.memory(|m| m.focused().is_some_and(|focused| focused != edit_id));
            if owned_focus
                && resp.lost_focus()
                && ui.input(|i| i.key_pressed(Key::Enter))
                && !another_receiver
            {
                apply = true;
            }
            ui.horizontal(|ui| {
                let set = ui.button(format!(
                    "Поставить  {}",
                    egui_icons::icons::ICON_KEYBOARD_RETURN.codepoint
                ));
                // Имя для экранного диктора — без символа значка Enter.
                set.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, "Поставить")
                });
                if set.clicked() {
                    apply = true;
                }
                // Снятие разрешено и для публично созданного popup; отсутствие
                // маркеров — безопасный no-op, полного обхода адресов здесь нет.
                if ui
                    .button(RichText::new("Снять").color(theme.close))
                    .clicked()
                {
                    remove = true;
                }
            });
        },
    );
    if palette_chosen {
        state.mark_popup_original_color = None;
    }
    if apply || remove {
        if let Some(p) = state.mark_popup.take() {
            crate::bulk::start_change(ui, source, cfg, state, events, p, remove);
        }
        close = true;
    }
    if close {
        state.mark_popup = None;
        state.mark_popup_source = None;
        state.mark_popup_original_color = None;
        ui.memory_mut(|m| m.request_focus(id));
    }
}

// ─── Copy as ──────────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
fn show_copy_as(
    ui: &mut Ui,
    id: Id,
    g: &Geometry,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    theme: &ListingTheme,
    state: &mut ListingState,
    events: &mut ListingEvents,
    esc: bool,
) {
    let mut close = esc;
    let mut chosen: Option<CopyFormat> = None;
    popup_area(
        ui,
        id.with("copy_as"),
        g,
        g.body.top() + POPUP_MARGIN,
        theme,
        |ui| {
            if header(ui, theme, "Копировать как") {
                close = true;
            }
            for f in cfg.menu_copy_formats() {
                if ui
                    .selectable_label(f == cfg.default_copy, f.label())
                    .clicked()
                {
                    chosen = Some(f);
                }
            }
        },
    );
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
    ui: &mut Ui,
    base: &Response,
    g: &Geometry,
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    theme: &ListingTheme,
    state: &mut ListingState,
    events: &mut ListingEvents,
    mut extra: Option<&mut crate::widget::ExtraMenu<'_>>,
) {
    let n = source.line_count();
    let Some(target) = state.ctx_target else {
        return;
    };
    let info = context_info(state, target);
    let mut style = ui.style().as_ref().clone();
    egui::containers::menu::menu_style(&mut style);
    crate::theme::popup_style(&mut style, theme);
    egui::Popup::context_menu(base)
        .frame(egui::Frame::popup(&style))
        .style(style)
        .show(|ui| {
            ui.set_min_width(240.0);
            match target {
                ContextTarget::Token { line, token } => {
                    let info = state.cache.get(line).and_then(|(l, c, _, _)| {
                        c.token(l, token).map(|t| (t.text.clone(), t.link))
                    });
                    if let Some((text, link)) = info {
                        let preview = crate::annotations::preview(&text);
                        if let Some(lk) = link {
                            let label = match lk {
                                crate::types::LinkTarget::XrefList(_) => "Показать xrefs",
                                _ => "Перейти",
                            };
                            if token_action_button(
                                ui,
                                &format!("{label}  "),
                                &preview,
                                g.body.width(),
                            )
                            .clicked()
                            {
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
                                ui.close();
                            }
                        }
                        if events.edit_interrupted.is_none()
                            && crate::edit::can_begin_edit(
                                source,
                                cfg,
                                state,
                                line,
                                EditableRole::Label,
                                Some(token),
                            )
                        {
                            if ui.button("Переименовать…  N").clicked() {
                                crate::edit::begin_edit(
                                    source,
                                    cfg,
                                    state,
                                    line,
                                    EditableRole::Label,
                                    Some(token),
                                );
                                ui.close();
                            }
                        }
                        if cfg.copy_to_clipboard
                            && token_action_button(ui, "Копировать ", &preview, g.body.width())
                                .clicked()
                        {
                            crate::bulk::start_literal_copy(ui, source, cfg, state, events, &text);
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
            // Пункты хоста — после встроенных; разделитель рисуется только
            // если замыкание что-то нарисовало.
            if let Some(extra) = extra.as_mut()
                && let Some(action) = extra_section(ui, extra, &info)
            {
                events.context_action = Some((action, info.clone()));
                ui.close();
            }
        });
}

/// Секция хоста в контекстном меню: замыкание рисует в дочернем `Ui` сразу
/// под местом разделителя; если оно ничего не нарисовало, места и разделителя
/// нет, иначе настоящий `ui.separator()` встаёт над секцией и родитель
/// занимает обе части. Замыкание вызывается ровно один раз.
fn extra_section(
    ui: &mut Ui,
    extra: &mut crate::widget::ExtraMenu<'_>,
    info: &crate::state::ContextInfo,
) -> Option<u64> {
    let origin = ui.next_widget_position();
    let free = ui.available_rect_before_wrap();
    let width = free.width();
    let layout = *ui.layout();
    // Высота разделителя — из невидимого пробного `Ui` (не дублируем
    // константы egui).
    let sep_h = {
        let mut probe = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_min_size(
                    origin,
                    Vec2::new(width, free.height()),
                ))
                .layout(layout)
                .invisible(),
        );
        probe.separator();
        probe.min_rect().height()
    };
    let gap = sep_h + ui.spacing().item_spacing.y;
    let section = egui::Rect::from_min_max(origin + Vec2::new(0.0, gap), free.max);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("listing-host-menu")
            .max_rect(section)
            .layout(layout),
    );
    let action = extra(&mut child, info);
    let used = child.min_rect();
    if used.height() > 0.0 {
        let mut sep = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_min_size(origin, Vec2::new(width, sep_h)))
                .layout(layout),
        );
        sep.separator();
        ui.advance_cursor_after_rect(egui::Rect::from_min_max(
            origin,
            Pos2::new(used.right().max(origin.x + width), used.bottom()),
        ));
    }
    action
}

/// Описание цели правого клика для хоста (адрес/токен/символ).
fn context_info(state: &ListingState, target: ContextTarget) -> crate::state::ContextInfo {
    let (line, token) = match target {
        ContextTarget::Token { line, token } => (Some(line), Some(token)),
        ContextTarget::Line(line) => (Some(line), None),
        ContextTarget::Empty => (None, None),
    };
    let address = line
        .and_then(|l| state.cache.get(l))
        .and_then(|(l, ..)| l.address);
    let tok = line
        .zip(token)
        .and_then(|(l, tr)| state.cache.get(l).and_then(|(ln, c, _, _)| c.token(ln, tr)));
    crate::state::ContextInfo {
        target,
        line,
        address,
        token,
        text: tok.map(|t| t.text.clone()),
        symbol: tok.and_then(|t| t.symbol),
        link: tok.and_then(|t| t.link),
    }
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
        if ui.button("Xrefs: на адрес / из строки  X").clicked() {
            open_xrefs(a, source, state, events);
            ui.close();
        }
    }
    if events.edit_interrupted.is_none()
        && crate::edit::can_begin_edit(source, cfg, state, line, EditableRole::Comment, None)
        && ui.button("Комментарий…  ;").clicked()
    {
        crate::edit::begin_edit(source, cfg, state, line, EditableRole::Comment, None);
        ui.close();
    }
    if addr.is_some() {
        let label = if state.selection.len() > 1 {
            format!("Маркер на {} строк…  M", state.selection.len())
        } else {
            "Маркер…  M".to_owned()
        };
        if ui.button(label).clicked() {
            open_mark_popup(ui, source, cfg, state, events);
            ui.close();
        }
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
                .map(|(_, c, _, _)| c.unwrapped().trim().to_owned())
                .unwrap_or_default();
            let added = state.bookmarks.toggle(a, &text);
            events.bookmark_toggled = Some((a, added));
            ui.close();
        }
    }
    ui.separator();
    if cfg.copy_to_clipboard && cfg.menu_copy_formats().next().is_some() {
        ui.menu_button("Копировать как", |ui| {
            for f in cfg.menu_copy_formats() {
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
    if ui.button("Маркеры…  Ctrl+M").clicked() {
        state.mark_list_popup = true;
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
    use std::cell::RefCell;

    #[derive(Default)]
    struct S {
        resolved: RefCell<Vec<String>>,
    }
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
            self.resolved.borrow_mut().push(name.to_owned());
            match name {
                "main" => Some(0x1000),
                "add" => Some(0x2000),
                "Foo::operator+(int)" => Some(0x3000),
                "Foo::operator-(int)" => Some(0x4000),
                "name-with-hyphen" => Some(0x5000),
                "main+30" => Some(0x6000),
                "имя" => Some(0x7000),
                _ => None,
            }
        }
    }

    #[test]
    fn parse_hex_variants() {
        let source = S::default();
        assert_eq!(parse_goto("0x1000", &source), Ok(0x1000));
        assert_eq!(parse_goto("1000h", &source), Ok(0x1000));
        assert_eq!(parse_goto("1000", &source), Ok(0x1000));
        assert_eq!(parse_goto("  0X1000  ", &source), Ok(0x1000));
    }

    #[test]
    fn parse_symbol_and_offsets() {
        let source = S::default();
        assert_eq!(parse_goto("main", &source), Ok(0x1000));
        assert_eq!(parse_goto("main+0x30", &source), Ok(0x1030));
        assert_eq!(parse_goto("main + 30", &source), Ok(0x1030));
        assert_eq!(parse_goto("main-4", &source), Ok(0xFFC));
        assert_eq!(
            parse_goto("add", &source),
            Ok(0x2000),
            "имя приоритетнее hex"
        );
    }

    #[test]
    fn parse_errors() {
        let source = S::default();
        assert_eq!(
            parse_goto("", &source),
            Err("введите адрес или имя".to_owned())
        );
        assert_eq!(
            parse_goto(" \t ", &source),
            Err("введите адрес или имя".to_owned())
        );
        assert!(source.resolved.borrow().is_empty());
        assert!(parse_goto("nope", &source).is_err());
        assert!(parse_goto("main+zz", &source).is_err());
        assert!(parse_goto("0-1", &source).is_err(), "отрицательный адрес");
    }

    #[test]
    fn exact_symbols_win_over_offset_syntax() {
        for (input, expected) in [
            ("Foo::operator+(int)", 0x3000),
            ("Foo::operator-(int)", 0x4000),
            ("name-with-hyphen", 0x5000),
            ("main+30", 0x6000),
            ("  main+30  ", 0x6000),
        ] {
            let source = S::default();
            assert_eq!(parse_goto(input, &source), Ok(expected), "{input}");
            assert_eq!(*source.resolved.borrow(), vec![input.trim()]);
        }
    }

    #[test]
    fn simple_queries_resolve_symbols_once() {
        for (input, expected) in [
            (" main ", Ok(0x1000)),
            ("add", Ok(0x2000)),
            ("1000h", Ok(0x1000)),
            ("nope", Err("неизвестное имя или адрес «nope»".to_owned())),
        ] {
            let source = S::default();
            assert_eq!(parse_goto(input, &source), expected);
            assert_eq!(*source.resolved.borrow(), vec![input.trim()]);
        }
    }

    #[test]
    fn unicode_offset_resolves_full_name_then_base() {
        let source = S::default();
        assert_eq!(parse_goto(" имя + 4 ", &source), Ok(0x7004));
        assert_eq!(*source.resolved.borrow(), vec!["имя + 4", "имя"]);
    }

    #[test]
    fn offsets_preserve_numeric_forms_and_address_bounds() {
        let source = S::default();
        for (input, expected) in [
            ("1000+30h", 0x1030),
            ("0x1000 - 0X30", 0xFD0),
            ("Foo::operator+(int)+4", 0x3004),
            ("name-with-hyphen-4", 0x4FFC),
            ("FFFFFFFFFFFFFFFF+0", u64::MAX),
            ("FFFFFFFFFFFFFFFF-1", u64::MAX - 1),
            ("0+FFFFFFFFFFFFFFFFh", u64::MAX),
            ("FFFFFFFFFFFFFFFF-FFFFFFFFFFFFFFFF", 0),
        ] {
            assert_eq!(parse_goto(input, &source), Ok(expected), "{input}");
        }
        for input in [
            "FFFFFFFFFFFFFFFF+1",
            "0-1",
            "1-FFFFFFFFFFFFFFFF",
            "FFFFFFFFFFFFFFFF+FFFFFFFFFFFFFFFF",
        ] {
            assert_eq!(
                parse_goto(input, &source),
                Err("адрес вне диапазона".to_owned()),
                "{input}"
            );
        }
    }
}
