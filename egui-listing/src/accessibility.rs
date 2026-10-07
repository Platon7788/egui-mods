//! Ограниченное плоское readonly-дерево уже видимых логических строк.

use egui::{Context, Id, Rect};

use crate::{CodeText, Line, widget::RowFlags};

const TEXT_LIMIT: usize = 1024;
const METADATA_LIMIT: usize = 64;

/// Caller передаёт уникальный ID строки и уже отсечённый видимый rect.
/// Новые interaction/focus actions не создаются; sticky не дублируется.
pub(crate) fn publish_row(
    ctx: &Context,
    id: Id,
    rect: Rect,
    index: usize,
    line: &Line,
    code: &CodeText,
    flags: &RowFlags,
) {
    if !rect.is_finite() || !rect.is_positive() {
        return;
    }
    ctx.accesskit_node_builder(id, |node| {
        // Context удерживает write-lock: здесь только локальные данные,
        // без вызовов Context, Ui, Source или font/layout callbacks.
        // Когда AccessKit выключен, closure не вызывается и текст не строится.
        let text = row_text(index, line, code, flags);
        node.set_role(egui::accesskit::Role::Label);
        node.set_value(text);
        node.set_bounds(egui::accesskit::Rect {
            x0: rect.left().into(),
            y0: rect.top().into(),
            x1: rect.right().into(),
            y1: rect.bottom().into(),
        });
    });
}

fn row_text(index: usize, line: &Line, code: &CodeText, flags: &RowFlags) -> String {
    use std::fmt::Write as _;

    let mut text = format!("Строка {}", index.saturating_add(1));
    if let Some(address) = line.address {
        let _ = write!(text, "; адрес 0x{address:X}");
    }
    for (present, status) in [
        (flags.cursor, "; курсор"),
        (flags.selected, "; выделено"),
        (flags.bookmarked, "; закладка"),
        (flags.mark.is_some(), "; метка источника"),
    ] {
        if present {
            text.push_str(status);
        }
    }
    if let Some(mark) = &flags.user_mark {
        text.push_str("; маркер: ");
        append_bounded(&mut text, &mark.label, METADATA_LIMIT);
    }
    if let Some(tag) = &flags.tag {
        text.push_str("; тег: ");
        append_bounded(&mut text, &tag.text, METADATA_LIMIT);
    }
    text.push_str("; код: ");
    let remaining = TEXT_LIMIT.saturating_sub(text.chars().count());
    append_bounded(&mut text, &code.text, remaining);
    text
}

/// Лимит включает ellipsis; читаем не больше limit + 1 символов источника.
/// Управляющие символы не превращают одну запись в многострочное дерево.
fn append_bounded(out: &mut String, value: &str, limit: usize) {
    if limit == 0 {
        return;
    }
    let mut chars = value.chars();
    for _ in 0..limit {
        let Some(c) = chars.next() else {
            return;
        };
        out.push(if c.is_control() { ' ' } else { c });
    }
    if chars.next().is_some() {
        out.pop();
        out.push('…');
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LineTag, Mark, TagKind};

    #[test]
    fn bounded_metadata_keeps_code_and_unicode_under_total_limit() {
        let flags = RowFlags {
            cursor: true,
            selected: true,
            bookmarked: true,
            user_mark: Some(Mark {
                color: egui::Color32::RED,
                label: "😀".repeat(10_000).into(),
            }),
            tag: Some(LineTag {
                text: "界".repeat(10_000).into(),
                kind: TagKind::Warning,
            }),
            ..Default::default()
        };
        let mut code = CodeText::default();
        code.text = "CODE\n".repeat(10_000);
        let text = row_text(usize::MAX, &Line::default(), &code, &flags);
        assert_eq!(text.chars().count(), TEXT_LIMIT);
        assert!(text.contains("; код: CODE CODE"));
        assert!(text.contains("курсор; выделено; закладка"));
        assert_eq!(text.matches('…').count(), 3);
        assert!(!text.chars().any(char::is_control));
    }

    #[test]
    fn truncation_counts_characters_and_preserves_exact_short_text() {
        let mut out = String::new();
        append_bounded(&mut out, "é界😀", 3);
        assert_eq!(out, "é界😀");
        out.clear();
        append_bounded(&mut out, "é界😀!", 3);
        assert_eq!(out, "é界…");
    }
}
