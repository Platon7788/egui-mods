//! Минимальный адаптер String: отступы проходят через штатный undo TextEdit.

use egui::{
    TextBuffer,
    text::{CCursor, CharIndex},
};
use std::ops::Range;

pub(crate) struct Buffer<'a> {
    pub text: &'a mut String,
    pub read_only: bool,
    pub indent_enter: usize,
    pub spaces_tab: usize,
    pub indent_spaces: bool,
    pub tab_size: usize,
    pub indent_after: &'a [char],
}

impl TextBuffer for Buffer<'_> {
    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Buffer<'static>>()
    }
    fn is_mutable(&self) -> bool {
        !self.read_only
    }
    fn as_str(&self) -> &str {
        self.text
    }
    fn insert_text(&mut self, text: &str, index: CharIndex) -> usize {
        if self.read_only {
            return 0;
        }
        if self.indent_enter > 0 && text == "\n" {
            // Флаг применяется один раз: последующие вставки (например Paste
            // в том же кадре) остаются неизменными.
            self.indent_enter -= 1;
            let byte = self
                .text
                .char_indices()
                .nth(index.0)
                .map_or(self.text.len(), |(b, _)| b);
            let prefix = self.text[..byte].rsplit('\n').next().unwrap_or("");
            let leading = prefix
                .bytes()
                .take_while(|b| matches!(b, b' ' | b'\t'))
                .count();
            let mut insertion = format!("\n{}", &prefix[..leading]);
            if prefix
                .trim_end()
                .chars()
                .next_back()
                .is_some_and(|c| self.indent_after.contains(&c))
            {
                if self.indent_spaces {
                    insertion.push_str(&" ".repeat(self.tab_size));
                } else {
                    insertion.push('\t');
                }
            }
            return self.text.insert_text(&insertion, index);
        }
        if self.spaces_tab > 0 && text == "\t" {
            self.spaces_tab -= 1;
            return self.text.insert_text(&" ".repeat(self.tab_size), index);
        }
        self.text.insert_text(text, index)
    }
    fn delete_char_range(&mut self, range: Range<CharIndex>) {
        if !self.read_only {
            self.text.delete_char_range(range);
        }
    }
    fn replace_with(&mut self, text: &str) {
        // Undo/redo должны восстанавливать точный снимок, минуя отступы.
        if !self.read_only {
            self.text.clear();
            self.text.push_str(text);
        }
    }
    fn decrease_indentation(&mut self, cursor: &mut CCursor) {
        if self.read_only {
            return;
        }
        let byte = self
            .text
            .char_indices()
            .nth(cursor.index.0)
            .map_or(self.text.len(), |(b, _)| b);
        let start_byte = self.text[..byte].rfind('\n').map_or(0, |i| i + 1);
        let start_char = self.text[..start_byte].chars().count();
        let tail = &self.text[start_byte..];
        let count = if tail.starts_with('\t') {
            1
        } else {
            tail.bytes()
                .take(self.tab_size)
                .take_while(|b| *b == b' ')
                .count()
        };
        self.text
            .delete_char_range(CharIndex(start_char)..CharIndex(start_char + count));
        cursor.index = CharIndex(cursor.index.0.saturating_sub(count).max(start_char));
    }
}
