//! Overlays: goto (`Ctrl+G`), поиск (`Ctrl+F`), «копировать как»
//! (`Ctrl+Shift+C`), список закладок (`Ctrl+K`) и подсказка при наведении.
//!
//! Все — `egui::Area` в `Order::Foreground` у правого верхнего угла body;
//! закрываются Esc, крестиком или действием. Строки UI — русские, как в
//! листинге.

use std::fmt::Write as _;

use egui::{Color32, Id, Key, Order, Pos2, Response, RichText, Ui, Vec2};
use smallvec::SmallVec;

use crate::config::{CopyFormat, Endian, HexLabels, TextEncoding, fill};
use crate::detect::DetKind;
use crate::events::{HexEvents, HintKind};
use crate::goto::{GotoEnv, eval_goto, parse_number};
use crate::input::{FrameCtx, copy_selection, search_step};
use crate::layout::{Geometry, Hit};
use crate::search::{SearchQuery, SearchScope};
use crate::state::{HexState, Pending, ScrollAlign, SearchMode, TooltipKey};
use crate::theme::{ByteCategory, HexTheme};

/// Цвет крестика — единый по workspace.
const CLOSE_RED: Color32 = Color32::from_rgb(220, 90, 90);
const POPUP_W: f32 = 380.0;
const POPUP_MARGIN: f32 = 8.0;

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
        .enabled(ui.is_enabled() && ui.input(|i| i.focused))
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
fn header(ui: &mut Ui, title: &str, texts: &HexLabels) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let r = ui.add(
                egui::Button::new(RichText::new("×").color(CLOSE_RED).size(15.0))
                    .frame(false)
                    .min_size(Vec2::splat(18.0)),
            );
            // Подпись для скринридера: глиф «×» сам по себе ничего не говорит.
            r.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, texts.close.as_str())
            });
            if r.on_hover_text(texts.close_hover.as_str()).clicked() {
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
    let owner = if state.goto_popup.is_some() {
        id.with("goto_edit")
    } else {
        id.with("search_edit")
    };
    let allowed = ui.is_enabled()
        && ui.input(|i| i.focused)
        && ui.memory(|m| m.allows_interaction(ui.layer_id()))
        && (ui.memory(|m| m.has_focus(owner)) || !ui.ctx().text_edit_focused());
    let esc = state.overlay_open() && allowed && take_plain_key(ui, Key::Escape);
    if state.goto_popup.is_some() {
        show_goto(ui, id, ctx, state, events, esc);
    } else if state.search_popup.is_some() {
        show_search(ui, id, ctx, state, esc);
    } else if state.copy_popup {
        show_copy_as(ui, id, ctx, state, events, esc);
    } else if state.bookmarks_popup {
        show_bookmarks(ui, id, ctx, state, events, esc);
    } else {
        show_tooltip(ui, id, ctx, state);
    }
}

/// Точный fresh key: modified/repeat события принадлежат другим командам.
fn take_plain_key(ui: &Ui, key: Key) -> bool {
    ui.input_mut(|input| {
        let mut found = false;
        input.events.retain(|event| {
            let consume = matches!(event, egui::Event::Key {
                key: actual, pressed: true, repeat: false, modifiers, ..
            } if *actual == key && modifiers.is_none());
            found |= consume;
            !consume
        });
        found
    })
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
            if header(ui, ctx.cfg.texts.goto_title.as_str(), &ctx.cfg.texts) {
                close = true;
            }
            let Some(gp) = state.goto_popup.as_mut() else {
                return;
            };
            let owned_enter = ui.is_enabled()
                && ui.input(|i| i.focused)
                && ui.memory(|m| m.has_focus(edit_id))
                && ui.input(|i| {
                    i.events.iter().any(|event| {
                        matches!(event,
                    egui::Event::Key {key: Key::Enter, pressed: true, repeat: false, modifiers, ..}
                    if modifiers.is_none())
                    })
                });
            let resp = ui.add(
                egui::TextEdit::singleline(&mut gp.buf)
                    .id(edit_id)
                    .hint_text("0x401000 · +10 · main+0x30 · $end · ($+4)*2")
                    .font(egui::TextStyle::Monospace)
                    .desired_width(f32::INFINITY),
            );
            if gp.focus {
                resp.request_focus();
                gp.focus = false;
            }
            if owned_enter && resp.lost_focus() {
                take_plain_key(ui, Key::Enter);
                submit = Some(gp.buf.clone());
            }
            if let Some(err) = &gp.error {
                ui.colored_label(CLOSE_RED, err);
            } else {
                ui.weak(ctx.cfg.texts.goto_help.as_str());
            }
        },
    );
    if let Some(text) = submit {
        let resolve = |name: &str| ctx.view.resolve_symbol(name);
        let env = GotoEnv {
            cursor: ctx.addr(state.cursor),
            selection: state.sel.map(|(lo, hi)| (ctx.addr(lo), ctx.addr(hi))),
            base: ctx.base,
            resolve: &resolve,
        };
        match eval_goto(&text, &env).map_err(|e| e.message(&ctx.cfg.texts)) {
            Ok(addr) => {
                let off = addr.wrapping_sub(ctx.base);
                if off >= ctx.len && addr >= ctx.base {
                    events.goto_out_of_range = Some(addr);
                    if let Some(gp) = state.goto_popup.as_mut() {
                        gp.error = Some(fill(
                            &ctx.cfg.texts.goto_out_of_range,
                            &[("addr", &format!("{addr:X}"))],
                        ));
                        gp.focus = true;
                    }
                } else if addr < ctx.base {
                    events.goto_out_of_range = Some(addr);
                    if let Some(gp) = state.goto_popup.as_mut() {
                        gp.error = Some(fill(
                            &ctx.cfg.texts.goto_below_base,
                            &[
                                ("addr", &format!("{addr:X}")),
                                ("base", &format!("{:X}", ctx.base)),
                            ],
                        ));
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

// ─── Поиск ────────────────────────────────────────────────────────────

fn show_search(ui: &mut Ui, id: Id, ctx: &FrameCtx<'_>, state: &mut HexState, esc: bool) {
    let edit_id = id.with("search_edit");
    let texts = &ctx.cfg.texts;
    let mut close = esc;
    let mut run = false;
    let mut step: Option<bool> = None;
    let backward = state.search_popup.as_ref().is_some_and(|sp| sp.backward);
    let mut clear = false;
    let sel = state.sel;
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
            if header(ui, ctx.cfg.texts.search_title.as_str(), &ctx.cfg.texts) {
                close = true;
            }
            let Some(sp) = state.search_popup.as_mut() else {
                return;
            };
            ui.horizontal(|ui| {
                ui.selectable_value(&mut sp.mode, SearchMode::Hex, "Hex");
                ui.selectable_value(
                    &mut sp.mode,
                    SearchMode::Text,
                    texts.search_mode_text.as_str(),
                );
                ui.selectable_value(
                    &mut sp.mode,
                    SearchMode::Int,
                    texts.search_mode_int.as_str(),
                );
                match sp.mode {
                    SearchMode::Text => {
                        egui::ComboBox::from_id_salt(id.with("enc"))
                            .selected_text(sp.encoding.label())
                            .width(90.0)
                            .show_ui(ui, |ui| {
                                for e in TextEncoding::ALL {
                                    ui.selectable_value(&mut sp.encoding, e, e.label());
                                }
                            });
                        ui.checkbox(&mut sp.ignore_case, texts.search_ignore_case.as_str());
                    }
                    SearchMode::Int => {
                        egui::ComboBox::from_id_salt(id.with("width"))
                            .selected_text(fill(
                                &texts.search_width,
                                &[("n", &sp.width.to_string())],
                            ))
                            .width(70.0)
                            .show_ui(ui, |ui| {
                                for w in [1u8, 2, 4, 8] {
                                    ui.selectable_value(
                                        &mut sp.width,
                                        w,
                                        fill(&texts.search_width, &[("n", &w.to_string())]),
                                    );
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
                SearchMode::Text => texts.search_hint_text.as_str(),
                SearchMode::Int => texts.search_hint_int.as_str(),
            };
            let owned_enter = ui.is_enabled()
                && ui.input(|i| i.focused)
                && ui.memory(|m| m.has_focus(edit_id))
                && ui.input(|i| {
                    i.events.iter().any(|event| {
                        matches!(event,
                    egui::Event::Key {key: Key::Enter, pressed: true, repeat: false, modifiers, ..}
                    if modifiers.is_none())
                    })
                });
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
            let enter = owned_enter && resp.lost_focus();
            if enter {
                take_plain_key(ui, Key::Enter);
                // Search не закрывается после submit. TextEdit сдаёт фокус
                // на Enter; возвращаем его владельцу действующего overlay,
                // чтобы следующий F3 не оказался без хозяина.
                resp.request_focus();
            }
            ui.horizontal(|ui| {
                let mut in_sel = sp.in_selection.is_some();
                let can = sel.is_some() || in_sel;
                let label = match &sp.in_selection {
                    Some(r) => fill(
                        &texts.search_in_selection_range,
                        &[
                            ("lo", &format!("{:X}", r.start)),
                            ("hi", &format!("{:X}", r.end)),
                        ],
                    ),
                    None => texts.search_in_selection.to_string(),
                };
                if ui
                    .add_enabled(can, egui::Checkbox::new(&mut in_sel, label))
                    .changed()
                {
                    // Диапазон фиксируется в момент включения: дальше
                    // выделение переезжает на найденные совпадения.
                    sp.in_selection = if in_sel {
                        sel.map(|(lo, hi)| lo..hi)
                    } else {
                        None
                    };
                }
                ui.checkbox(&mut sp.backward, texts.search_backward.as_str());
            });
            let owned_focus = ui.memory(|m| m.focused()).is_some_and(|focused| {
                ui.ctx()
                    .read_response(focused)
                    .is_some_and(|response| response.layer_id == ui.layer_id())
            });
            // Focus query/editor, кнопок и checkbox принадлежит одному
            // конкретному Area. Чужой редактор/кнопка другого слоя не хозяин.
            if ui.is_enabled() && ui.input(|i| i.focused) && owned_focus {
                ui.input_mut(|input| {
                    input.events.retain(|event| {
                        if let egui::Event::Key {
                            key: Key::F3,
                            pressed: true,
                            repeat: false,
                            modifiers,
                            ..
                        } = event
                            && !modifiers.ctrl
                            && !modifiers.alt
                            && !modifiers.command
                            && !modifiers.mac_cmd
                        {
                            step = Some(!modifiers.shift);
                            false
                        } else {
                            true
                        }
                    });
                });
            }
            ui.horizontal(|ui| {
                let run_response = ui.button(texts.search_run.as_str());
                let clicked_run = run_response.clicked();
                if clicked_run {
                    // Pointer Button не получает focus автоматически. Явный
                    // хозяин chrome сохраняет F3 workflow после click-submit.
                    run_response.request_focus();
                }
                if clicked_run || enter {
                    run = true;
                }
                let has = !state.search.results.is_empty();
                for (icon, label, fwd) in [
                    (
                        egui_icons::icons::ICON_ARROW_UPWARD,
                        texts.search_prev.as_str(),
                        false,
                    ),
                    (
                        egui_icons::icons::ICON_ARROW_DOWNWARD,
                        texts.search_next.as_str(),
                        true,
                    ),
                ] {
                    let r = ui.add_enabled(has, egui::Button::new(icon.rich_text()));
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, has, label));
                    if r.on_hover_text(label).clicked() {
                        step = Some(fwd);
                    }
                }
                if ui
                    .add_enabled(
                        state.search.query.is_some(),
                        egui::Button::new(texts.search_reset.as_str()),
                    )
                    .clicked()
                {
                    clear = true;
                }
                let s = &state.search;
                if let Some(err) = s.error.as_ref().map(|e| e.message(texts)) {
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
                        let _ = write!(
                            t,
                            " {}",
                            fill(&texts.search_saved, &[("n", &s.results.len().to_string())])
                        );
                    }
                    ui.label(t);
                    if stale {
                        ui.colored_label(
                            Color32::from_rgb(240, 170, 60),
                            texts.search_stale.as_str(),
                        );
                    }
                }
            });
            ui.weak(texts.search_help.as_str());
        },
    );
    if clear {
        state.search.clear();
    }
    if run {
        let same_query = state.search.query.as_ref().is_some_and(|q| {
            state.search_popup.as_ref().is_some_and(|sp| {
                *q == build_query(sp) && state.search.scope.range == sp.in_selection
            })
        });
        if same_query && !state.search.results.is_empty() && !stale {
            step = Some(!backward);
        } else if let Some(sp) = state.search_popup.as_ref() {
            let q = build_query(sp);
            let scope = SearchScope {
                range: sp.in_selection.clone(),
                ..SearchScope::default()
            };
            state.find_scoped(q, scope, ctx.len, ctx.cfg);
            if state.search.error.is_none() {
                // Первое совпадение — после завершения задачи; чтобы не
                // ждать, перейдём к первому, как только оно появится.
                state.search.current = None;
            }
        }
    }
    if let Some(forward) = step {
        search_step(state, forward);
    }
    // Автопереход к первому совпадению после запуска.
    if state.search.current.is_none()
        && !state.search.results.is_empty()
        && state.search.query.is_some()
        && state.search.error.is_none()
    {
        let i = if backward {
            state.search.prev_from(state.cursor)
        } else {
            state.search.next_from(state.cursor)
        }
        .unwrap_or(0);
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
            if header(ui, ctx.cfg.texts.copy_as_title.as_str(), &ctx.cfg.texts) {
                close = true;
            }
            for f in CopyFormat::ALL {
                let cur = f == ctx.cfg.copy_format;
                if list_row(ui, f.label_in(&ctx.cfg.texts), ctx.theme.fg, cur).clicked() {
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
    let cursor_addr = ctx.addr(state.cursor);
    popup_area(
        ui,
        id.with("bookmarks"),
        ctx.g,
        ctx.theme,
        ctx.g.body.top() + POPUP_MARGIN,
        |ui| {
            if header(ui, ctx.cfg.texts.bookmarks_title.as_str(), &ctx.cfg.texts) {
                close = true;
            }
            if state.bookmarks.is_empty() {
                // Сочетания — из актуальной раскладки, а не зашитые.
                let add = ui.ctx().format_shortcut(&ctx.keymap.bookmark_toggle);
                let mods = ui.ctx().format_modifiers(ctx.keymap.bookmark_slot_set);
                let slot = if mods.is_empty() {
                    "1…9".to_owned()
                } else {
                    format!("{mods}+1…9")
                };
                ui.weak(fill(
                    &ctx.cfg.texts.bookmarks_empty,
                    &[("add", &add), ("slot", &slot)],
                ));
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
            ui.weak(ctx.cfg.texts.bookmarks_help.as_str());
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

/// Строки подсказки по байту: стандартные + хук потребителя.
fn build_hint(ctx: &FrameCtx<'_>, state: &HexState, offset: u64) -> crate::events::Hint {
    let t = &ctx.cfg.texts;
    let addr = ctx.addr(offset);
    let byte = state.byte_at(ctx.source, offset);
    let mut hint = crate::events::Hint::default();
    // Стандартные строки.
    let d = ctx.g.addr_digits;
    let mut title = format!("0x{addr:0d$X}");
    if ctx.base != 0 {
        title.push_str("  ");
        title.push_str(&fill(&t.tip_offset, &[("offset", &format!("{offset:X}"))]));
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
                t.category(ByteCategory::of(b))
            ));
        }
        None => {
            hint.warning(t.tip_unavailable.as_str());
        }
    }
    if let Some(orig) = state.patches.original(offset) {
        hint.text(fill(&t.tip_patch, &[("orig", &format!("{orig:02X}"))]));
    }
    let mut stack: SmallVec<[crate::regions::RegionId; 4]> = SmallVec::new();
    ctx.regions.stack_at(addr, &mut stack);
    for id in stack.iter() {
        if let Some(r) = ctx.regions.get(*id) {
            hint.text(fill(
                &t.tip_region,
                &[
                    ("kind", t.region_kind(r.kind)),
                    ("label", r.label.as_str()),
                    ("start", &format!("{:X}", r.start)),
                    ("end", &format!("{:X}", r.end)),
                ],
            ));
        }
    }
    for s in state.detected_at(offset) {
        match s.kind {
            DetKind::Ascii => hint.dim(fill(
                &t.tip_ascii_string,
                &[("n", &(s.end - s.start).to_string())],
            )),
            DetKind::Utf16 => hint.dim(fill(
                &t.tip_utf16_string,
                &[("n", &((s.end - s.start) / 2).to_string())],
            )),
            DetKind::Pointer => {
                let name = ctx
                    .view
                    .resolve_pointer(s.value)
                    .map_or(String::new(), |n| format!("  {n}"));
                hint.dim(fill(
                    &t.tip_pointer,
                    &[("value", &format!("{:X}", s.value)), ("name", &name)],
                ))
            }
        };
    }
    ctx.view.hint(addr, byte, &mut hint);
    hint
}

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
    let (window, detect) = state.piece_stamp(offset);
    let key = TooltipKey {
        offset,
        window,
        regions: ctx.regions.version(),
        view: ctx.view.version(),
        detect,
        digits: ctx.g.addr_digits,
        labels: ctx.cfg.texts.tooltip_fingerprint(),
    };
    // Строки подсказки собираются при смене ключа, а не каждый кадр
    // наведения (форматирование и хук `HexView::hint` — аллокации).
    if state.tooltip.as_ref().is_none_or(|(k, _)| *k != key) {
        let hint = build_hint(ctx, state, offset);
        state.tooltip = Some((key, hint));
    }
    let Some((_, hint)) = state.tooltip.as_ref() else {
        return;
    };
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
                    ui.colored_label(
                        theme.tooltip_warning,
                        format!("{} {}", egui_icons::icons::ICON_WARNING.codepoint, l.text),
                    );
                }
            }
        }
    });
}
