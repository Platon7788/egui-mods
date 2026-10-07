//! Инлайн-редактор комментария / имени символа.
//!
//! `TextEdit` ставится поверх токена (или в колонку комментария, если
//! комментария ещё нет). Enter — коммит через событие, Esc / потеря
//! фокуса — отмена. Данные меняет приложение; следующий кадр покажет
//! результат из источника.
//! Конфликт, отзыв разрешений или уход строки из окна завершают сессию
//! событием с полным черновиком, без автоматического применения.

use crate::compose::TokenRef;
use crate::config::ListingConfig;
use crate::events::{
    CommentEdit, EditInterrupted, EditInterruptionReason, ListingEvents, SymbolRename,
};
use crate::source::ListingSource;
use crate::state::{EditContext, EditOrigin, ListingState};
use crate::theme::ListingTheme;
use crate::types::EditableRole;
use crate::widget::{COL_PAD, Geometry};
use egui::epaint::text::cursor::CCursor;
use egui::{CornerRadius, Id, Key, Pos2, Rect, Stroke, StrokeKind, Ui};

/// Единые разрешения начала сессии: используются хоткеями и меню.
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
    if state.editing.is_some() {
        return;
    }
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
    // Новая сессия — новый `Id` для `TextEdit` (свежее состояние курсора).
    state.edit_session = state.edit_session.wrapping_add(1);
    state.edit_origin = Some(EditOrigin {
        session: state.edit_session,
        tracked_line: ctx.line,
        role: ctx.role,
        address: ctx.address,
        symbol: ctx.symbol,
        old: ctx.old.clone(),
        kind: l.kind,
        line_id: source.line_id(line),
        had_comment: l.comment.is_some(),
    });
    state.editing = Some(ctx);
}

/// Явная пользовательская отмена также забывает исходную идентичность.
pub(crate) fn cancel_edit(state: &mut ListingState) {
    state.editing = None;
    state.edit_origin = None;
}

/// Метаданные публичного контекста не могут переопределить цель или исходный текст.
/// Проверяется до любого внутреннего переноса индекса при смене версии.
pub(crate) fn validate_edit_origin(state: &ListingState) -> Result<(), EditInterruptionReason> {
    use EditInterruptionReason::MissingOrigin;
    let ed = state.editing.as_ref().ok_or(MissingOrigin)?;
    let origin = state.edit_origin.as_ref().ok_or(MissingOrigin)?;
    if origin.session != state.edit_session
        || ed.line != origin.tracked_line
        || ed.role != origin.role
        || ed.address != origin.address
        || ed.symbol != origin.symbol
        || ed.old != origin.old
    {
        return Err(MissingOrigin);
    }
    Ok(())
}

/// Завершить сессию без применения, сохранив весь черновик в событии.
pub(crate) fn interrupt_edit(
    state: &mut ListingState,
    events: &mut ListingEvents,
    reason: EditInterruptionReason,
) {
    if let Some(draft) = state.editing.take() {
        events.edit_interrupted = Some(EditInterrupted { draft, reason });
    }
    state.edit_origin = None;
}

/// Проверить свежую строку и найти актуальный токен, независимо от старого offset.
fn validate_edit(
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &ListingState,
) -> Result<Option<TokenRef>, EditInterruptionReason> {
    use EditInterruptionReason as Reason;
    validate_edit_origin(state)?;
    let ed = state.editing.as_ref().ok_or(Reason::TargetMissing)?;
    if state.seen_version != Some(source.version()) {
        return Err(Reason::DataChanged);
    }
    if !cfg.editable {
        return Err(Reason::PermissionDenied);
    }
    let origin = state
        .edit_origin
        .as_ref()
        .filter(|origin| origin.session == state.edit_session)
        .ok_or(Reason::MissingOrigin)?;
    if ed.line >= source.line_count() {
        return Err(Reason::TargetMissing);
    }
    if source.line_id(ed.line) != origin.line_id {
        return Err(Reason::IdentityChanged);
    }
    if ed.role == EditableRole::Comment && !source.can_edit_comment(ed.line) {
        return Err(Reason::PermissionDenied);
    }
    let (line, _, _, _) = state.cache.get(ed.line).ok_or(Reason::Offscreen)?;
    if line.address != ed.address || line.kind != origin.kind {
        return Err(Reason::IdentityChanged);
    }
    let token = match ed.role {
        EditableRole::Comment => {
            if line.address.is_none()
                || line
                    .comment
                    .as_ref()
                    .is_some_and(|token| token.editable != EditableRole::Comment)
            {
                return Err(Reason::PermissionDenied);
            }
            if line.comment.is_some() != origin.had_comment
                || line
                    .comment
                    .as_ref()
                    .map_or("", |token| token.text.as_str())
                    != ed.old.as_str()
            {
                return Err(Reason::TextConflict);
            }
            line.comment.as_ref().map(|_| TokenRef::Comment)
        }
        EditableRole::Label => {
            let symbol = ed.symbol.ok_or(Reason::IdentityChanged)?;
            let mut matches = std::iter::once((TokenRef::Prefix, line.prefix.as_ref()))
                .chain(std::iter::once((
                    TokenRef::Mnemonic,
                    line.mnemonic.as_ref(),
                )))
                .chain(
                    line.operands
                        .iter()
                        .enumerate()
                        .map(|(i, token)| (TokenRef::Operand(i), Some(token))),
                )
                .chain(std::iter::once((TokenRef::Comment, line.comment.as_ref())))
                .filter_map(|(reference, token)| {
                    token
                        .filter(|token| token.symbol == Some(symbol))
                        .map(|token| (reference, token))
                });
            let (reference, token) = matches.next().ok_or(Reason::IdentityChanged)?;
            if matches.next().is_some() {
                return Err(Reason::AmbiguousTarget);
            }
            if token.editable != EditableRole::Label {
                return Err(Reason::PermissionDenied);
            }
            if token.text != ed.old {
                return Err(Reason::TextConflict);
            }
            Some(reference)
        }
        EditableRole::None => return Err(Reason::PermissionDenied),
    };
    if state.seen_version != Some(source.version()) {
        return Err(Reason::DataChanged);
    }
    Ok(token)
}

/// Коммит разрешён только после повторной проверки текущих данных/разрешений.
fn commit_edit(
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    state: &mut ListingState,
    events: &mut ListingEvents,
) -> bool {
    if let Err(reason) = validate_edit(source, cfg, state) {
        interrupt_edit(state, events, reason);
        return false;
    }
    let Some(ed) = state.editing.take() else {
        return false;
    };
    state.edit_origin = None;
    emit_validated_edit(ed, events)
}

/// Сформировать событие для уже проверенного черновика.
fn emit_validated_edit(ed: EditContext, events: &mut ListingEvents) -> bool {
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
    source: &dyn ListingSource,
    cfg: &ListingConfig,
    theme: &ListingTheme,
    state: &mut ListingState,
    events: &mut ListingEvents,
) {
    if state.editing.is_none() {
        return;
    }
    match validate_edit(source, cfg, state) {
        Ok(token) => {
            if let Some(ed) = state.editing.as_mut() {
                ed.token = token;
            }
        }
        Err(reason) => {
            interrupt_edit(state, events, reason);
            return;
        }
    }
    let Some(ed) = state.editing.as_ref() else {
        return;
    };
    let line = ed.line;
    let Some(k) = state.cache.slot(line) else {
        interrupt_edit(state, events, EditInterruptionReason::Offscreen);
        return;
    };
    // Однострочный редактор — на первой visual-строке (у перенесённого
    // комментария — там, где начинается его текст), а не на весь блок.
    let row = g.first_row_rect(scroll_y, line, &state.cache);
    let rows = g.rows_rect().intersect(ui.clip_rect());
    let editor_clip = rows.intersect(Rect::from_min_max(
        Pos2::new(g.code_x, rows.top()),
        rows.right_bottom(),
    ));
    if !row.intersect(editor_clip).is_positive() {
        interrupt_edit(state, events, EditInterruptionReason::Offscreen);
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
    // Строка может быть видна, но начало токена/нового комментария —
    // целиком вне code viewport. Такой редактор не должен скрыто держать фокус.
    if !te_rect.intersect(editor_clip).is_positive() {
        interrupt_edit(state, events, EditInterruptionReason::Offscreen);
        return;
    }
    let painter = ui.painter_at(editor_clip);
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
    // Частично видимый editor также не рисуется и не принимает pointer
    // поверх sticky/header либо соседних колонок.
    let resp = ui
        .scope(|ui| {
            ui.set_clip_rect(editor_clip);
            ui.put(te_rect, te)
        })
        .inner;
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
        commit_edit(source, cfg, state, events);
        ui.memory_mut(|m| m.request_focus(id));
    } else if escape && (editor_owned_focus || editor_had_focus) && !another_receiver {
        cancel_edit(state);
        ui.memory_mut(|m| m.request_focus(id));
    } else if resp.lost_focus() {
        cancel_edit(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose::TokenRef;
    use smol_str::SmolStr;
    use std::cell::{Cell, RefCell};

    struct Source {
        line: RefCell<crate::types::Line>,
        version: Cell<u64>,
        id: Cell<Option<crate::types::LineId>>,
        comment_allowed: Cell<bool>,
    }

    impl Source {
        fn new() -> Self {
            let mut line = crate::types::Line::default();
            crate::LineBuilder::new(&mut line)
                .address(0x1000)
                .symbol_ref("old", crate::types::SymbolId(7), Some(0x1000))
                .comment("old comment");
            Self {
                line: RefCell::new(line),
                version: Cell::new(1),
                id: Cell::new(Some(crate::types::LineId(10))),
                comment_allowed: Cell::new(true),
            }
        }
        fn refresh(&self, state: &mut ListingState, cfg: &ListingConfig) {
            state.seen_version = Some(self.version.get());
            state.cache.rebuild(self, 0..1, cfg, self.version.get(), 80);
        }
    }

    impl ListingSource for Source {
        fn line_count(&self) -> usize {
            1
        }
        fn build_line(&self, _: usize, out: &mut crate::LineBuilder<'_>) {
            *out.line_mut() = self.line.borrow().clone();
        }
        fn find_by_address(&self, addr: u64) -> Option<usize> {
            (addr == 0x1000).then_some(0)
        }
        fn version(&self) -> u64 {
            self.version.get()
        }
        fn line_id(&self, _: usize) -> Option<crate::types::LineId> {
            self.id.get()
        }
        fn can_edit_comment(&self, _: usize) -> bool {
            self.comment_allowed.get()
        }
    }

    fn session(source: &Source, role: EditableRole) -> (ListingState, ListingConfig) {
        let cfg = ListingConfig::default();
        let mut state = ListingState::new();
        source.refresh(&mut state, &cfg);
        begin_edit(
            source,
            &cfg,
            &mut state,
            0,
            role,
            (role == EditableRole::Label).then_some(TokenRef::Operand(0)),
        );
        state.editing.as_mut().unwrap().buffer = "  draft preserved  ".to_owned();
        (state, cfg)
    }

    #[test]
    fn current_symbol_relocates_and_commits() {
        let source = Source::new();
        let (mut state, cfg) = session(&source, EditableRole::Label);
        source.line.borrow_mut().operands.insert(
            0,
            crate::types::Token::new("prefix", crate::types::TokenClass::Plain),
        );
        source.version.set(2);
        source.refresh(&mut state, &cfg);
        assert_eq!(
            validate_edit(&source, &cfg, &state),
            Ok(Some(TokenRef::Operand(1)))
        );
        let mut events = ListingEvents::default();
        assert!(commit_edit(&source, &cfg, &mut state, &mut events));
        assert_eq!(events.symbol_renamed.unwrap().new, "draft preserved");
        assert!(events.edit_interrupted.is_none());
    }

    #[test]
    fn lifecycle_guard_keeps_draft_and_rejects_stale_targets() {
        use EditInterruptionReason as Reason;
        for (case, expected) in [
            (0, Reason::IdentityChanged),
            (1, Reason::TextConflict),
            (2, Reason::PermissionDenied),
            (3, Reason::AmbiguousTarget),
            (4, Reason::IdentityChanged),
            (5, Reason::IdentityChanged),
            (6, Reason::PermissionDenied),
            (7, Reason::DataChanged),
            (8, Reason::MissingOrigin),
            (9, Reason::IdentityChanged),
        ] {
            let source = Source::new();
            let (mut state, mut cfg) = session(&source, EditableRole::Label);
            match case {
                0 => source.line.borrow_mut().operands[0].symbol = Some(crate::types::SymbolId(9)),
                1 => source.line.borrow_mut().operands[0].text = SmolStr::new("external"),
                2 => source.line.borrow_mut().operands[0].editable = EditableRole::None,
                3 => {
                    let duplicate = source.line.borrow().operands[0].clone();
                    source.line.borrow_mut().operands.push(duplicate);
                }
                4 => source.id.set(Some(crate::types::LineId(11))),
                5 => source.id.set(None),
                6 => cfg.editable = false,
                7 => source.version.set(2),
                8 => state.edit_origin = None,
                9 => source.line.borrow_mut().kind = crate::types::LineKind::FunctionHeader,
                _ => unreachable!(),
            }
            if case != 7 {
                source.version.set(2);
                source.refresh(&mut state, &cfg);
            }
            let mut events = ListingEvents::default();
            assert!(
                !commit_edit(&source, &cfg, &mut state, &mut events),
                "case {case}"
            );
            assert!(events.comment_edited.is_none());
            assert!(events.symbol_renamed.is_none());
            let interrupted = events.edit_interrupted.as_ref().unwrap();
            assert_eq!(interrupted.reason, expected, "case {case}");
            assert_eq!(interrupted.draft.buffer, "  draft preserved  ");
            assert!(state.editing.is_none());
            interrupt_edit(&mut state, &mut events, Reason::Offscreen);
            assert_eq!(events.edit_interrupted.as_ref().unwrap().reason, expected);
        }
    }

    #[test]
    fn comment_hook_is_checked_without_version_bump() {
        let source = Source::new();
        let (mut state, cfg) = session(&source, EditableRole::Comment);
        source.comment_allowed.set(false);
        let mut events = ListingEvents::default();
        assert!(!commit_edit(&source, &cfg, &mut state, &mut events));
        assert_eq!(
            events.edit_interrupted.unwrap().reason,
            EditInterruptionReason::PermissionDenied
        );
        assert!(events.comment_edited.is_none());
    }

    #[test]
    fn public_target_mutations_cannot_override_session_origin() {
        for case in 0..5 {
            let source = Source::new();
            let (mut state, cfg) = session(&source, EditableRole::Label);
            let ed = state.editing.as_mut().unwrap();
            match case {
                0 => ed.old = SmolStr::new("forged"),
                1 => ed.symbol = Some(crate::types::SymbolId(99)),
                2 => ed.address = Some(0x2000),
                3 => ed.role = EditableRole::Comment,
                4 => ed.line = 1,
                _ => unreachable!(),
            }
            assert_eq!(
                validate_edit_origin(&state),
                Err(EditInterruptionReason::MissingOrigin)
            );
            let mut events = ListingEvents::default();
            assert!(!commit_edit(&source, &cfg, &mut state, &mut events));
            assert_eq!(
                events.edit_interrupted.unwrap().reason,
                EditInterruptionReason::MissingOrigin
            );
        }
    }

    #[test]
    fn cancellation_invalidates_cloned_context_and_active_begin_keeps_draft() {
        let source = Source::new();
        let (mut state, cfg) = session(&source, EditableRole::Label);
        let session = state.edit_session;
        begin_edit(&source, &cfg, &mut state, 0, EditableRole::Comment, None);
        assert_eq!(state.edit_session, session);
        assert_eq!(state.editing.as_ref().unwrap().role, EditableRole::Label);
        let cloned = state.editing.clone();
        cancel_edit(&mut state);
        assert!(state.edit_origin.is_none());
        state.editing = cloned;
        assert_eq!(
            validate_edit_origin(&state),
            Err(EditInterruptionReason::MissingOrigin)
        );
    }

    #[test]
    fn comment_conflict_and_offscreen_never_autocommit() {
        for offscreen in [false, true] {
            let source = Source::new();
            let (mut state, cfg) = session(&source, EditableRole::Comment);
            if offscreen {
                state.cache.rebuild(&source, 0..0, &cfg, 1, 80);
            } else {
                source.line.borrow_mut().comment.as_mut().unwrap().text = SmolStr::new("external");
                source.version.set(2);
                source.refresh(&mut state, &cfg);
            }
            let mut events = ListingEvents::default();
            assert!(!commit_edit(&source, &cfg, &mut state, &mut events));
            let event = events.edit_interrupted.unwrap();
            assert_eq!(event.draft.buffer, "  draft preserved  ");
            assert_eq!(
                event.reason,
                if offscreen {
                    EditInterruptionReason::Offscreen
                } else {
                    EditInterruptionReason::TextConflict
                }
            );
            assert!(events.comment_edited.is_none());
        }
    }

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
        assert!(emit_validated_edit(
            ctx(EditableRole::Comment, "new", "old"),
            &mut ev
        ));
        assert_eq!(ev.comment_edited.as_ref().unwrap().text, "new");
    }

    #[test]
    fn commit_edit_ignores_unchanged_and_empty_label() {
        let mut ev = ListingEvents::default();
        assert!(!emit_validated_edit(
            ctx(EditableRole::Comment, "same", "same"),
            &mut ev
        ));
        assert!(ev.comment_edited.is_none());
        assert!(!emit_validated_edit(
            ctx(EditableRole::Label, "", "old"),
            &mut ev
        ));
        assert!(ev.symbol_renamed.is_none());
    }

    #[test]
    fn commit_edit_trims_whitespace() {
        // Регрессия: раньше пробелы в конце пропадали и «old   » считался
        // за изменение — теперь `trim()` даёт стабильный текст.
        let mut ev = ListingEvents::default();
        assert!(!emit_validated_edit(
            ctx(EditableRole::Comment, "  old  ", "old"),
            &mut ev
        ));
    }
}
