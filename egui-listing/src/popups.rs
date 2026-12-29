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
//! Все — `egui_popup::Card` в скине `ListingTheme::overlay` у правого
//! верхнего угла body, контекстное меню — `egui_popup::context_menu`.

use crate::config::{CopyFormat, ListingConfig};
use crate::events::ListingEvents;
use crate::input::{copy_selection, follow, open_mark_popup, open_xrefs, refresh_xrefs};
use crate::labels::ListingLabels;
use crate::source::ListingSource;
use crate::state::{ContextTarget, ListingState};
use crate::theme::ListingTheme;
use crate::types::{EditableRole, Xref};
use crate::widget::Geometry;
use egui::{Color32, CornerRadius, Id, Key, Pos2, Rect, Response, RichText, Ui, Vec2};
use egui_mods_core::overlay::OverlayMetrics;
use egui_mods_core::text::{elided_job, fill, line_center_y};
use egui_popup::{Card, CardStack};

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
pub(crate) fn parse_goto(
    input: &str,
    source: &dyn ListingSource,
    labels: &ListingLabels,
) -> Result<u64, String> {
    let s = input.trim();
    if s.is_empty() {
        return Err(labels.goto_err_empty.to_string());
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
                .ok_or_else(|| fill(&labels.goto_err_offset, &[("text", &rest[1..])]))?;
            (b.trim(), sign * off as i128)
        }
        None => (s, 0i128),
    };
    let base = if split.is_some()
        && let Some(a) = source.resolve_symbol(base_s)
    {
        a
    } else {
        parse_number(base_s).ok_or_else(|| fill(&labels.goto_err_unknown, &[("text", base_s)]))?
    };
    let v = base as i128 + off;
    u64::try_from(v).map_err(|_| labels.goto_err_range.to_string())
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

/// Размеры панелей листинга: ширина 360, отступ и зазор стопки 8.
fn metrics() -> OverlayMetrics {
    OverlayMetrics {
        card_width: POPUP_W,
        margin: POPUP_MARGIN,
        gap: POPUP_MARGIN,
        ..OverlayMetrics::default()
    }
}

/// Стопка панелей сверху вниз: верх первой — у верха body.
fn panel_stack(g: &Geometry) -> CardStack {
    CardStack::new(g.body.top() + POPUP_MARGIN, metrics())
}

/// Y следующей панели — под уже показанной (по её фактическому
/// прямоугольнику из памяти egui; первый кадр — оценка `fallback + 28`).
fn next_panel_y(ui: &Ui, stack: &CardStack, area_id: Id, fallback: f32) -> f32 {
    stack.next_y_in(ui, area_id, fallback + 28.0)
}

/// Карточка в правом верхнем углу body на высоте `y` в скине `theme.overlay`.
fn popup_area<R>(
    ui: &mut Ui,
    id: Id,
    g: &Geometry,
    y: f32,
    theme: &ListingTheme,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    Card::new(id, &theme.overlay)
        .metrics(metrics())
        .region(g.body)
        .top_right_at(y)
        .show_in(ui, content)
        .inner
}

fn header(ui: &mut Ui, theme: &ListingTheme, labels: &ListingLabels, title: &str) -> bool {
    egui_popup::header(ui, &theme.overlay, title, &labels.close, "")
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

/// Фокус клавиатуры: рамка 1 px акцентом внутри элемента, без заливки.
fn paint_focus(ui: &Ui, theme: &ListingTheme, rect: Rect, response: &Response) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::ZERO,
            egui::Stroke::new(1.0, theme.overlay.accent),
            egui::StrokeKind::Inside,
        );
    }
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
    let color = if current {
        theme.overlay.accent
    } else {
        theme.overlay.fg
    };
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width.max(0.0), row_h), egui::Sense::click());
    if current {
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, theme.overlay.selection_bg);
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, theme.overlay.hover_bg);
    }
    paint_list_text(ui, rect, text, color);
    paint_focus(ui, theme, rect, &response);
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
fn list_delete(ui: &mut Ui, theme: &ListingTheme, label: &str, row_h: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(18.0, row_h), egui::Sense::click());
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if response.hovered() {
        painter.rect_filled(rect, CornerRadius::ZERO, theme.overlay.hover_bg);
    }
    egui_mods_core::paint::cross(&painter, rect.center(), 3.0, (1.0, theme.overlay.close));
    paint_focus(ui, theme, rect, &response);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    response.on_hover_text(label)
}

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
    let labels = &cfg.labels;
    let esc = ui.input(|i| i.key_pressed(Key::Escape));
    // Панели — стопкой сверху вниз, каждая под предыдущей.
    let stack = panel_stack(g);
    let mut y = stack.y();
    if state.xrefs_popup().is_some() {
        show_xrefs(ui, id, g, source, theme, labels, state, events, y);
        y = next_panel_y(ui, &stack, id.with("xrefs"), y);
    }
    if state.bookmark_popup {
        show_bookmarks(ui, id, g, theme, labels, state, events, y);
        y = next_panel_y(ui, &stack, id.with("bookmarks"), y);
    }
    if state.mark_list_popup {
        show_marks_list(ui, id, g, theme, labels, state, y);
    }
    // Временные — поверх панелей, у верхнего края.
    if state.goto.is_some() {
        show_goto(ui, id, g, source, theme, labels, state, esc);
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
    labels: &ListingLabels,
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
            if header(ui, theme, labels, &labels.goto_title) {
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
                ui.colored_label(theme.overlay.danger, err);
            } else {
                ui.weak(labels.goto_hint.as_str());
            }
        },
    );
    if let Some(text) = submit {
        match parse_goto(&text, source, labels) {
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

fn show_xrefs(
    ui: &mut Ui,
    id: Id,
    g: &Geometry,
    source: &dyn ListingSource,
    theme: &ListingTheme,
    labels: &ListingLabels,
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
        if header(ui, theme, labels, &title) {
            close = true;
        }
        if let Some(status) = status {
            match status {
                crate::xref_status::XrefStatus::Loading => {
                    ui.weak(labels.xrefs_loading.as_str());
                }
                crate::xref_status::XrefStatus::Ready => {}
                crate::xref_status::XrefStatus::Error(error) => {
                    // Чужой текст не должен расширять popup или менять row geometry.
                    let (rect, response) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), row_h),
                        egui::Sense::hover(),
                    );
                    let text = fill(&labels.xrefs_error, &[("error", error)]);
                    paint_list_text(ui, rect, &text, theme.overlay.danger);
                    response.on_hover_text(error);
                }
                crate::xref_status::XrefStatus::Stale => {
                    ui.weak(labels.xrefs_stale.as_str());
                }
            }
            refresh = ui.button(labels.xrefs_refresh.as_str()).clicked();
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
                                "{} {}",
                                egui_icons::icons::ICON_ARROW_FORWARD.codepoint,
                                fill(&labels.xrefs_to, &[("n", &p.to.len().to_string())])
                            ),
                            theme.overlay.fg_dim,
                            row_h,
                        );
                    } else if index == from_header {
                        list_note(
                            ui,
                            &format!(
                                "{} {}",
                                egui_icons::icons::ICON_ARROW_BACK.codepoint,
                                fill(&labels.xrefs_from, &[("n", &p.from.len().to_string())])
                            ),
                            theme.overlay.fg_dim,
                            row_h,
                        );
                    } else {
                        let (section, entries, offset, empty_text) = if index < from_header {
                            ("to", &p.to, index - 1, &labels.xrefs_none_to)
                        } else {
                            (
                                "from",
                                &p.from,
                                index - from_header - 1,
                                &labels.xrefs_none_from,
                            )
                        };
                        if entries.is_empty() {
                            list_note(
                                ui,
                                &format!(
                                    "   {}",
                                    if ready {
                                        empty_text
                                    } else {
                                        &labels.xrefs_not_ready
                                    }
                                ),
                                theme.overlay.fg_dim,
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
        ui.weak(labels.xrefs_footer.as_str());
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
    labels: &ListingLabels,
    state: &mut ListingState,
    events: &mut ListingEvents,
    y: f32,
) {
    let mut close = false;
    let mut goto: Option<u64> = None;
    let mut remove: Option<u64> = None;
    let title = fill(
        &labels.bookmarks_title,
        &[("n", &state.bookmarks.len().to_string())],
    );
    let cur = state.cursor_address();
    let row_h = list_row_height(ui, g);
    let addresses = state.bookmarks.indexed_addresses();
    popup_area(ui, id.with("bookmarks"), g, y, theme, |ui| {
        if header(ui, theme, labels, &title) {
            close = true;
        }
        if state.bookmarks.is_empty() {
            ui.weak(labels.bookmarks_empty.as_str());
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
                            let x = list_delete(ui, theme, &labels.bookmark_delete, row_h);
                            if x.clicked() {
                                remove = Some(addr);
                            }
                        });
                    });
                }
            });
    });
    if let Some(a) = remove {
        crate::input::remove_bookmark_at(state, events, a);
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
    labels: &ListingLabels,
    state: &mut ListingState,
    y: f32,
) {
    let mut close = false;
    let mut goto: Option<u64> = None;
    let title = fill(
        &labels.marks_title,
        &[("n", &state.marks.len().to_string())],
    );
    let cur = state.cursor_address();
    let row_h = list_row_height(ui, g);
    let addresses = state.marks.indexed_addresses();
    popup_area(ui, id.with("marks"), g, y, theme, |ui| {
        if header(ui, theme, labels, &title) {
            close = true;
        }
        if state.marks.is_empty() {
            ui.weak(labels.marks_empty.as_str());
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
    let labels = &cfg.labels;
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
        fill(&labels.mark_title_many, &[("n", &n_addr.to_string())])
    } else {
        labels.mark_title.to_string()
    };
    popup_area(
        ui,
        id.with("mark"),
        g,
        g.body.top() + POPUP_MARGIN,
        theme,
        |ui| {
            if header(ui, theme, labels, &title) {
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
                        egui::Stroke::new(2.0, theme.overlay.fg),
                        egui::StrokeKind::Inside,
                    );
                    response.on_hover_text(labels.mark_original_color.as_str());
                }
                for (i, (name, color)) in theme.mark_palette.iter().enumerate() {
                    let name = labels.mark_color(name);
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
                            egui::Stroke::new(2.0, theme.overlay.fg),
                            egui::StrokeKind::Inside,
                        );
                    }
                    paint_focus(ui, theme, rect, &r);
                    r.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::RadioButton,
                            ui.is_enabled(),
                            selected,
                            name,
                        )
                    });
                    let r = r.on_hover_text(name);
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
                    .hint_text(labels.mark_label_hint.as_str())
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
                    "{}  {}",
                    labels.mark_set,
                    egui_icons::icons::ICON_KEYBOARD_RETURN.codepoint
                ));
                // Имя для экранного диктора — без символа значка Enter.
                set.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, labels.mark_set.as_str())
                });
                if set.clicked() {
                    apply = true;
                }
                // Снятие разрешено и для публично созданного popup; отсутствие
                // маркеров — безопасный no-op, полного обхода адресов здесь нет.
                if ui
                    .button(RichText::new(labels.mark_remove.as_str()).color(theme.overlay.close))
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
    let labels = &cfg.labels;
    let mut chosen: Option<CopyFormat> = None;
    popup_area(
        ui,
        id.with("copy_as"),
        g,
        g.body.top() + POPUP_MARGIN,
        theme,
        |ui| {
            if header(ui, theme, labels, &labels.copy_as) {
                close = true;
            }
            for f in cfg.menu_copy_formats() {
                if ui
                    .selectable_label(f == cfg.default_copy, labels.copy_format(f))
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

pub(crate) fn context_menu(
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
    let labels = &cfg.labels;
    let info = context_info(state, target);
    egui_popup::context_menu(base, &theme.overlay, |ui| {
        ui.set_min_width(240.0);
        match target {
            ContextTarget::Token { line, token } => {
                let info = state
                    .cache
                    .get(line)
                    .and_then(|(l, c, _, _)| c.token(l, token).map(|t| (t.text.clone(), t.link)));
                if let Some((text, link)) = info {
                    let preview = crate::annotations::preview(&text);
                    if let Some(lk) = link {
                        let label = match lk {
                            crate::types::LinkTarget::XrefList(_) => &labels.menu_show_xrefs,
                            _ => &labels.menu_follow,
                        };
                        if token_action_button(ui, &format!("{label}  "), &preview, g.body.width())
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
                        if ui.button(labels.menu_rename.as_str()).clicked() {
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
                        && token_action_button(
                            ui,
                            &format!("{} ", labels.menu_copy),
                            &preview,
                            g.body.width(),
                        )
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
                common_items(ui, labels, state);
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
    let labels = &cfg.labels;
    let addr = state.cache.get(line).and_then(|(l, _, _, _)| l.address);
    if let Some(a) = addr {
        if ui.button(labels.menu_xrefs.as_str()).clicked() {
            open_xrefs(a, source, state, events);
            ui.close();
        }
    }
    if events.edit_interrupted.is_none()
        && crate::edit::can_begin_edit(source, cfg, state, line, EditableRole::Comment, None)
        && ui.button(labels.menu_comment.as_str()).clicked()
    {
        crate::edit::begin_edit(source, cfg, state, line, EditableRole::Comment, None);
        ui.close();
    }
    if addr.is_some() {
        let label = if state.selection.len() > 1 {
            fill(
                &labels.menu_mark_many,
                &[("n", &state.selection.len().to_string())],
            )
        } else {
            labels.menu_mark.to_string()
        };
        if ui.button(label).clicked() {
            open_mark_popup(ui, source, cfg, state, events);
            ui.close();
        }
    }
    if let Some(a) = addr {
        let has = state.bookmarks.contains(a);
        let label = if has {
            &labels.menu_bookmark_remove
        } else {
            &labels.menu_bookmark_add
        };
        if ui.button(label.as_str()).clicked() {
            let text = state
                .cache
                .get(line)
                .map(|(_, c, _, _)| c.unwrapped().trim().to_owned())
                .unwrap_or_default();
            crate::input::toggle_bookmark_at(state, events, a, &text);
            ui.close();
        }
    }
    ui.separator();
    if cfg.copy_to_clipboard && cfg.menu_copy_formats().next().is_some() {
        ui.menu_button(labels.copy_as.as_str(), |ui| {
            for f in cfg.menu_copy_formats() {
                if ui.button(labels.copy_format(f)).clicked() {
                    copy_selection(ui, source, cfg, state, events, f);
                    ui.close();
                }
            }
        });
    }
    common_items(ui, labels, state);
}

fn common_items(ui: &mut Ui, labels: &ListingLabels, state: &mut ListingState) {
    if ui.button(labels.menu_goto.as_str()).clicked() {
        state.open_goto();
        ui.close();
    }
    if ui.button(labels.menu_bookmarks.as_str()).clicked() {
        state.bookmark_popup = true;
        ui.close();
    }
    if ui.button(labels.menu_marks.as_str()).clicked() {
        state.mark_list_popup = true;
        ui.close();
    }
    ui.separator();
    ui.menu_button(labels.menu_columns.as_str(), |ui| {
        let mut show_addr = !state.hide_addr;
        if ui
            .checkbox(&mut show_addr, labels.column_address.as_str())
            .changed()
        {
            state.hide_addr = !show_addr;
        }
        let mut show_bytes = !state.hide_bytes;
        if ui
            .checkbox(&mut show_bytes, labels.column_bytes.as_str())
            .changed()
        {
            state.hide_bytes = !show_bytes;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::LineBuilder;
    use std::cell::RefCell;

    fn parse_goto(input: &str, source: &dyn ListingSource) -> Result<u64, String> {
        super::parse_goto(input, source, &ListingLabels::russian())
    }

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
