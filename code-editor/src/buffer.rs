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
    pub uppercase: crate::UppercaseMode,
    pub hex_auto_space: bool,
    /// Предел длины в байтах UTF-8 ([`crate::EditorConfig::max_len`]).
    pub max_len: Option<usize>,
    /// Текст до кадра ввода; задан вместе с `max_len`.
    pub frame_start: Option<&'a str>,
    /// Кадр отклонён: текст вернулся к `frame_start`, дальнейшие правки
    /// кадра не применяются.
    pub refused: bool,
}

impl Buffer<'_> {
    fn insert_unbounded(&mut self, cursor: &mut CCursor, text: &str, char_limit: usize) {
        if char_limit != usize::MAX {
            // В bounded TextBuffer не расширяем ввод форматированием: верхний
            // предел учитывает уже преобразованные Unicode scalar.
            let input = match self.uppercase {
                crate::UppercaseMode::Off => std::borrow::Cow::Borrowed(text),
                mode => std::borrow::Cow::Owned(crate::casing::convert(
                    text,
                    mode == crate::UppercaseMode::HexOnly,
                )),
            };
            let available = char_limit.saturating_sub(self.text.chars().count());
            let end = input
                .char_indices()
                .nth(available)
                .map_or(input.len(), |(byte, _)| byte);
            cursor.index += self.text.insert_text(&input[..end], cursor.index);
            return;
        }
        if self.hex_auto_space {
            let input = match self.uppercase {
                crate::UppercaseMode::Off => std::borrow::Cow::Borrowed(text),
                mode => std::borrow::Cow::Owned(crate::casing::convert(
                    text,
                    mode == crate::UppercaseMode::HexOnly,
                )),
            };
            if crate::hex_input::insert(self.text, &input, cursor) {
                return;
            }
        }
        cursor.index += self.insert_text(text, cursor.index);
    }
}

impl TextBuffer for Buffer<'_> {
    fn insert_text_at(&mut self, cursor: &mut CCursor, text: &str, char_limit: usize) {
        if self.read_only || self.refused {
            return;
        }
        self.insert_unbounded(cursor, text, char_limit);
        // Предел проверяется после форматирования (отступ, пробелы HEX,
        // регистр). Отказ возвращает текст кадра целиком: удалённое
        // выделение тоже, поэтому кадр не рисует ни над-лимитный, ни
        // частично изменённый документ.
        if let (Some(max), Some(start)) = (self.max_len, self.frame_start)
            && self.text.len() > max
            && self.text.len() > start.len()
        {
            self.text.clear();
            self.text.push_str(start);
            cursor.index = CharIndex(cursor.index.0.min(self.text.chars().count()));
            self.refused = true;
        }
    }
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
        match self.uppercase {
            crate::UppercaseMode::Off => self.text.insert_text(text, index),
            mode => self.text.insert_text(
                &crate::casing::convert(text, mode == crate::UppercaseMode::HexOnly),
                index,
            ),
        }
    }
    fn delete_char_range(&mut self, range: Range<CharIndex>) {
        if !self.read_only && !self.refused {
            self.text.delete_char_range(range);
        }
    }
    fn replace_with(&mut self, text: &str) {
        // Undo/redo должны восстанавливать точный снимок, минуя отступы.
        if !self.read_only && !self.refused {
            self.text.clear();
            self.text.push_str(text);
        }
    }
    fn decrease_indentation(&mut self, cursor: &mut CCursor) {
        if self.read_only || self.refused {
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finite_character_budget_counts_uppercase_expansion_and_refuses_read_only() {
        let mut text = "a".to_owned();
        let mut buffer = Buffer {
            text: &mut text,
            read_only: false,
            indent_enter: 0,
            spaces_tab: 0,
            indent_spaces: false,
            tab_size: 4,
            indent_after: &[],
            uppercase: crate::UppercaseMode::All,
            hex_auto_space: true,
            max_len: None,
            frame_start: None,
            refused: false,
        };
        let mut cursor = CCursor::new(1);
        buffer.insert_text_at(&mut cursor, "ß", 2);
        assert_eq!(buffer.as_str(), "aS");
        assert_eq!(cursor.index.0, 2);
        buffer.insert_text_at(&mut cursor, "FF", 2);
        assert_eq!(buffer.as_str(), "aS");
        buffer.read_only = true;
        buffer.insert_text_at(&mut cursor, "FF", usize::MAX);
        assert_eq!(buffer.as_str(), "aS");
        assert_eq!(cursor.index.0, 2);
    }
}
