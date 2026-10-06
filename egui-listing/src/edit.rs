//! Инлайн-редактор комментария / имени символа.
//!
//! `TextEdit` ставится поверх токена (или в колонку комментария, если
//! комментария ещё нет). Enter — коммит через событие, Esc / потеря
//! фокуса — отмена. Данные меняет приложение; следующий кадр покажет
//! результат из источника.

use crate::compose::TokenRef;
use crate::config::ListingConfig;
use crate::events::{CommentEdit, ListingEvents, SymbolRename};
use crate::source::ListingSource;
use crate::state::{EditContext, ListingState};
use crate::theme::ListingTheme;
use crate::types::EditableRole;
use crate::widget::{COL_PAD, Geometry};
use egui::epaint::text::cursor::CCursor;
use egui::{CornerRadius, Id, Key, Pos2, Rect, Stroke, StrokeKind, Ui};

/// Единые разрешения начала сессии: используются хоткеями и меню.
/// Проверка уже открытого черновика после смены данных/разрешений — задача T13.
pub(crate) fn can_begin_edit(
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &ListingState,
    line: usize,
    role: EditableRole,
    token: Option<TokenRef>,
) -> bool {
    if !cfg.editable {
        return false;
    }
    let Some((l, c, _, _)) = state.cache.get(line) else {
        return false;
    };
    match role {
        EditableRole::Comment => {
            l.address.is_some()
                && source.can_edit_comment(line)
                && l.comment
                    .as_ref()
                    .is_none_or(|t| t.editable == EditableRole::Comment)
        }
        EditableRole::Label => token
            .and_then(|tr| c.token(l, tr))
            .is_some_and(|t| t.symbol.is_some() && t.editable == EditableRole::Label),
        EditableRole::None => false,
    }
}

/// Начать редактирование, повторно проверив разрешения. Работает только
/// для строк в кэше (курсор практически всегда видим).
pub(crate) fn begin_edit(
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    line: usize,
    role: EditableRole,
    token: Option<TokenRef>,
) {
    if !can_begin_edit(source, cfg, state, line, role, token) {
        return;
    }
    let Some((l, c, _, _)) = state.cache.get(line) else {
        return;
    };
    let ctx = match role {
        EditableRole::Comment => {
            let existing = l.comment.as_ref();
            EditContext {
                line,
                address: l.address,
                role,
                symbol: None,
                token: existing.map(|_| TokenRef::Comment),
                old: existing.map(|t| t.text.clone()).unwrap_or_default(),
                buffer: existing.map(|t| t.text.to_string()).unwrap_or_default(),
                focus_pending: true,
            }
        }
        EditableRole::Label => {
            let Some(tr) = token else {
                return;
            };
            let Some(t) = c.token(l, tr) else {
                return;
            };
            let Some(sym) = t.symbol else {
                return;
            };
            EditContext {
                line,
                address: l.address,
                role,
                symbol: Some(sym),
                token: Some(tr),
                old: t.text.clone(),
                buffer: t.text.to_string(),
                focus_pending: true,
            }
        }
        EditableRole::None => return,
    };
    state.editing = Some(ctx);
    // Новая сессия — новый `Id` для `TextEdit` (свежее состояние курсора).
    state.edit_session = state.edit_session.wrapping_add(1);
}

/// Закоммитить редактирование как по Enter: положить событие
/// (`comment_edited` / `symbol_renamed`) и очистить `state.editing`.
///
/// Возвращает `true`, если событие поставлено (значение изменилось).
/// Используется и для явного Enter, и для «скрытых» коммитов — когда
/// строка ушла из окна прокруткой: без этого набранный текст пропадал бы
/// молча, потому что редактор всегда живёт только для строк в кэше.
pub(crate) fn commit_edit(ed: EditContext, events: &mut ListingEvents) -> bool {
    let new = ed.buffer.trim().to_owned();
    match ed.role {
        EditableRole::Comment => {
            if new == ed.old.as_str() {
                return false;
            }
            events.comment_edited = Some(CommentEdit {
                line: ed.line,
                address: ed.address,
                text: new,
            });
            true
        }
        EditableRole::Label => {
            if new.is_empty() || new == ed.old.as_str() {
                return false;
            }
            let Some(sym) = ed.symbol else {
                return false;
            };
            events.symbol_renamed = Some(SymbolRename {
                symbol: sym,
                address: ed.address,
                old: ed.old,
                new,
            });
            true
        }
        EditableRole::None => false,
    }
}

/// Нарисовать редактор, обработать Enter/Esc.
#[allow(clippy::too_many_arguments)]
pub(crate) fn show_editor(
    ui: &mut Ui,
    id: Id,
    g: &Geometry,
    scroll_y: f32,
    cfg: &ListingConfig,
    theme: &ListingTheme,
    state: &mut ListingState,
    events: &mut ListingEvents,
) {
    let Some(ed) = state.editing.as_ref() else {
        return;
    };
    let line = ed.line;
    let Some(k) = state.cache.slot(line) else {
        // Строка ушла из кэша (прокрутка/переанализ). Раньше здесь
        // редактор просто сбрасывался — набранный текст пропадал молча.
        // Теперь коммитим как по Enter: пользовательский ввод всегда
        // получает событие, если значение действительно изменилось.
        if let Some(ed) = state.editing.take() {
            commit_edit(ed, events);
        }
        return;
    };
    // Однострочный редактор — на первой visual-строке (у перенесённого
    // комментария — там, где начинается его текст), а не на весь блок.
    let row = g.first_row_rect(scroll_y, line, &state.cache);
    if row.bottom() <= g.body.top() || row.top() >= g.body.bottom() {
        if let Some(ed) = state.editing.take() {
            commit_edit(ed, events);
        }
        return;
    }

    // Позиция: по спану токена, либо колонка комментария.
    let code = &state.cache.codes[k];
    let galley = state.cache.galleys[k].as_ref();
    let (x0, min_w) = match ed.token.and_then(|t| code.span_of(t).copied()) {
        Some(span) => {
            let x = galley.map_or(0.0, |gl| gl.pos_from_cursor(CCursor::new(span.start)).min.x);
            let w = galley.map_or(0.0, |gl| {
                gl.pos_from_cursor(CCursor::new(span.end)).min.x - x
            });
            (g.code_origin_x() + x, w)
        }
        None => {
            // Новый комментарий: с колонки комментария или сразу после кода.
            let after_code = galley.map_or(0.0, |gl| gl.rect.width()) + g.char_w * 2.0;
            let col = cfg.comment_column as f32 * g.char_w;
            (g.code_origin_x() + after_code.max(col), 0.0)
        }
    };
    let w = (min_w + g.char_w * 8.0)
        .max(g.char_w * 16.0)
        .min((g.body.right() - x0 - COL_PAD).max(g.char_w * 8.0));
    let te_rect = Rect::from_min_max(
        Pos2::new(x0 - 2.0, row.top() + 1.0),
        Pos2::new(x0 + w, row.bottom() - 1.0),
    );
    let painter = ui.painter_at(g.body);
    painter.rect_filled(te_rect, CornerRadius::same(2), theme.bg);
    painter.rect_stroke(
        te_rect,
        CornerRadius::same(2),
        Stroke::new(1.0, theme.accent),
        StrokeKind::Outside,
    );

    let is_label = ed.role == EditableRole::Label;
    let color = if is_label {
        theme.symbol
    } else {
        theme.comment
    };
    // Id — по сессии редактора, а не по строке: при смене версии строка
    // переезжает (`ed.line`), и Id по строке терял фокус — редактор
    // оставался открытым и глушил хоткеи, а ввод уходил в никуда.
    let edit_id = id.with(("edit", state.edit_session));
    let Some(ed) = state.editing.as_mut() else {
        return;
    };
    let te = egui::TextEdit::singleline(&mut ed.buffer)
        .id(edit_id)
        .frame(egui::Frame::NONE)
        .desired_width(w - 4.0)
        .font(g.font.clone())
        .text_color(color)
        .margin(egui::Margin::symmetric(2, 0));
    let (editor_owned_focus, editor_had_focus) =
        ui.memory(|m| (m.has_focus(edit_id), m.had_focus_last_frame(edit_id)));
    let resp = ui.put(te_rect, te);
    if ed.focus_pending {
        resp.request_focus();
        ed.focus_pending = false;
        // Выделить весь текст, чтобы Enter/ввод сразу заменял.
        if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), edit_id) {
            let n = ed.buffer.chars().count();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                CCursor::new(0),
                CCursor::new(n),
            )));
            egui::TextEdit::store_state(ui.ctx(), edit_id, st);
        }
    }
    // Однострочный TextEdit на Enter сам снимает фокус. Но lost_focus()
    // egui помнит потерю два кадра: один этот сигнал вместе с чужим
    // Enter не означает подтверждение черновика. Проверяем владение
    // до TextEdit и не перехватываем нового получателя фокуса.
    // Escape может снять фокус уже в начале прохода egui, поэтому для
    // собственной отмены учитываем фокус редактора на прошлом кадре.
    let enter = ui.input(|i| i.key_pressed(Key::Enter));
    let escape = ui.input(|i| i.key_pressed(Key::Escape));
    let another_receiver = ui.memory(|m| m.focused().is_some_and(|focused| focused != edit_id));
    if editor_owned_focus && resp.lost_focus() && enter && !another_receiver {
        let ed = state.editing.take().expect("проверено выше");
        commit_edit(ed, events);
        ui.memory_mut(|m| m.request_focus(id));
    } else if escape && (editor_owned_focus || editor_had_focus) && !another_receiver {
        state.editing = None;
        ui.memory_mut(|m| m.request_focus(id));
    } else if resp.lost_focus() {
        state.editing = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose::TokenRef;
    use smol_str::SmolStr;

    fn ctx(role: EditableRole, buffer: &str, old: &str) -> EditContext {
        EditContext {
            line: 3,
            address: Some(0x1000),
            role,
            symbol: matches!(role, EditableRole::Label).then(|| crate::types::SymbolId(7)),
            token: Some(TokenRef::Comment),
            old: SmolStr::new(old),
            buffer: buffer.into(),
            focus_pending: false,
        }
    }

    #[test]
    fn commit_edit_emits_comment_event_on_change() {
        let mut ev = ListingEvents::default();
        assert!(commit_edit(
            ctx(EditableRole::Comment, "new", "old"),
            &mut ev
        ));
        assert_eq!(ev.comment_edited.as_ref().unwrap().text, "new");
    }

    #[test]
    fn commit_edit_ignores_unchanged_and_empty_label() {
        let mut ev = ListingEvents::default();
        assert!(!commit_edit(
            ctx(EditableRole::Comment, "same", "same"),
            &mut ev
        ));
        assert!(ev.comment_edited.is_none());
        assert!(!commit_edit(ctx(EditableRole::Label, "", "old"), &mut ev));
        assert!(ev.symbol_renamed.is_none());
    }

    #[test]
    fn commit_edit_trims_whitespace() {
        // Регрессия: раньше пробелы в конце пропадали и «old   » считался
        // за изменение — теперь `trim()` даёт стабильный текст.
        let mut ev = ListingEvents::default();
        assert!(!commit_edit(
            ctx(EditableRole::Comment, "  old  ", "old"),
            &mut ev
        ));
    }
}
