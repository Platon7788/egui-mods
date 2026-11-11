//! AccessKit пути `Virtual`: узел документа и плоские узлы видимых строк.
//!
//! `TextEdit` отдаёт диктору текстовые прогоны всех рядов склейки (весь
//! документ); здесь — узел редактора (роль `Document`, только чтение) и по
//! узлу `Label` на видимую строку с её текстом (не больше [`TEXT_LIMIT`]
//! символов, управляющие — пробелом), как у `egui-listing`. Каретка и
//! выделение диктору не отдаются (ограничение пути, README). Когда
//! AccessKit выключен, ничего не строится: узел документа не создаётся, и
//! строки не обходятся.

use crate::CodeEditor;
use egui::{Id, Rect, Sense, Ui, UiBuilder, accesskit::Role, pos2};

/// Предел текста узла строки в символах (с многоточием).
pub(super) const TEXT_LIMIT: usize = 1024;

impl CodeEditor {
    /// Узлы кадра: документ `text_id` и видимые строки снимка геометрии.
    pub(super) fn publish_accesskit(&self, ui: &mut Ui, text_id: Id, clip: Rect) {
        let enabled = ui
            .ctx()
            .accesskit_node_builder(text_id, |node| {
                node.set_role(Role::Document);
                node.set_read_only();
            })
            .is_some();
        if !enabled {
            return;
        }
        for line in &self.geometry.lines {
            let row = &line.galley.rows[0];
            let rect = Rect::from_min_max(
                pos2(clip.left(), line.origin.y + row.min_y()),
                pos2(clip.right(), line.origin.y + row.max_y()),
            )
            .intersect(clip);
            if !rect.is_finite() || !rect.is_positive() {
                continue;
            }
            let id = text_id.with(("line", line.line));
            // Узел строки — дочерний `Ui` с явным `Id` и родителем-документом:
            // иначе egui сделал бы его ребёнком окна. Он ничего не
            // размещает, поэтому прямоугольник его виджета пуст и ввод не
            // перехватывает.
            let _child = ui.new_child(
                UiBuilder::new()
                    .scope_id(id)
                    .max_rect(rect)
                    .sense(Sense::hover())
                    .accessibility_parent(text_id)
                    .accessibility_role(Role::Label),
            );
            let content = &self.text[line.start..line.content_end];
            ui.ctx().accesskit_node_builder(id, |node| {
                // Context держит блокировку: только локальные данные.
                node.set_value(bounded(content, TEXT_LIMIT));
                node.set_bounds(egui::accesskit::Rect {
                    x0: rect.left().into(),
                    y0: rect.top().into(),
                    x1: rect.right().into(),
                    y1: rect.bottom().into(),
                });
            });
        }
    }
}

/// Не больше `limit` символов (последний — `…`, если обрезано);
/// управляющие символы (таб, `\r`) — пробелом.
pub(super) fn bounded(text: &str, limit: usize) -> String {
    let mut out = String::with_capacity(text.len().min(limit * 4));
    let mut chars = text.chars();
    for _ in 0..limit {
        let Some(c) = chars.next() else {
            return out;
        };
        out.push(if c.is_control() { ' ' } else { c });
    }
    if chars.next().is_some() {
        out.pop();
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_text_keeps_the_limit_and_replaces_controls() {
        assert_eq!(bounded("a\tb\r", 10), "a b ");
        let long = "界".repeat(5000);
        let text = bounded(&long, TEXT_LIMIT);
        assert_eq!(text.chars().count(), TEXT_LIMIT);
        assert!(text.ends_with('…'));
        assert_eq!(
            bounded(&"x".repeat(TEXT_LIMIT), TEXT_LIMIT).chars().count(),
            TEXT_LIMIT
        );
        assert!(!bounded(&"x".repeat(TEXT_LIMIT), TEXT_LIMIT).contains('…'));
        assert_eq!(bounded("", 4), "");
    }
}
