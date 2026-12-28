//! Минимальный адаптер String: отступы проходят через штатный undo TextEdit.

use crate::{UppercaseMode, casing, hex_input};
use egui::{
    TextBuffer,
    text::{CCursor, CharIndex},
};
use std::{borrow::Cow, ops::Range};

pub(crate) struct Buffer<'a> {
    pub text: &'a mut String,
    pub read_only: bool,
    pub indent_enter: usize,
    pub spaces_tab: usize,
    pub indent_spaces: bool,
    pub tab_size: usize,
    pub indent_after: &'a [char],
    pub uppercase: UppercaseMode,
    pub hex_auto_space: bool,
    /// Предел длины в байтах UTF-8 ([`crate::EditorConfig::max_len`]).
    pub max_len: Option<usize>,
    pub admission: Option<&'a dyn crate::EditAdmission>,
    /// При замене выделения проверяем итоговую вставку, не промежуточное удаление.
    pub replacing: bool,
    /// Текст до кадра ввода; задан вместе с `max_len`.
    pub frame_start: Option<&'a str>,
    /// Кадр отклонён: текст вернулся к `frame_start`, дальнейшие правки
    /// кадра не применяются.
    pub refused: bool,
    /// Однострочное поле: переводы строк вставки не попадают в текст.
    pub single_line: bool,
}

/// Вставка для однострочного поля: хвостовые переводы строк отброшены,
/// внутренние (`\r\n` — один) — пробел.
fn one_line(text: &str) -> Cow<'_, str> {
    let text = text.trim_end_matches(['\r', '\n']);
    if text.contains(['\r', '\n']) {
        Cow::Owned(text.replace("\r\n", " ").replace(['\r', '\n'], " "))
    } else {
        Cow::Borrowed(text)
    }
}

impl Buffer<'_> {
    /// Ввод с учётом режима регистра; память выделяется только при замене.
    fn cased<'t>(&self, text: &'t str) -> Cow<'t, str> {
        match self.uppercase {
            UppercaseMode::Off => Cow::Borrowed(text),
            mode => casing::convert(text, mode == UppercaseMode::HexOnly),
        }
    }

    /// Вставка клавиатурного ввода: локальное разделение пар HEX, если оно
    /// включено и применимо, иначе обычная вставка (отступы, регистр).
    fn insert_typed(&mut self, cursor: &mut CCursor, text: &str) {
        if self.hex_auto_space {
            let input = self.cased(text);
            if hex_input::insert(self.text, &input, cursor) {
                return;
            }
        }
        cursor.index += self.insert_text(text, cursor.index);
    }

    /// Перевод строки с отступом строки слева от `index` (плюс один уровень
    /// после открывающей скобки языка).
    fn newline_with_indent(&self, index: CharIndex) -> String {
        let byte = self.text.byte_index_from_char_index(index).0;
        let prefix = self.text[..byte].rsplit('\n').next().unwrap_or("");
        let leading = prefix
            .bytes()
            .take_while(|b| matches!(b, b' ' | b'\t'))
            .count();
        let mut insertion = format!("\n{}", &prefix[..leading]);
        let opens_block = prefix
            .trim_end()
            .chars()
            .next_back()
            .is_some_and(|c| self.indent_after.contains(&c));
        if opens_block {
            if self.indent_spaces {
                insertion.push_str(&" ".repeat(self.tab_size));
            } else {
                insertion.push('\t');
            }
        }
        insertion
    }
}

impl TextBuffer for Buffer<'_> {
    /// Редактор не задаёт `TextEdit::char_limit`, поэтому предел символов
    /// здесь не используется; предел байтов — `max_len`.
    fn insert_text_at(&mut self, cursor: &mut CCursor, text: &str, _char_limit: usize) {
        if self.read_only || self.refused {
            return;
        }
        let single;
        let text = if self.single_line {
            single = one_line(text);
            &*single
        } else {
            text
        };
        let byte = self.text.byte_index_from_char_index(cursor.index).0;
        let accepted = self.admission.map_or(Some(text.len()), |p| {
            p.admit(self.text, byte..byte, text, true)
        });
        let Some(n) = accepted
            .filter(|&n| n <= text.len() && text.is_char_boundary(n) && (text.is_empty() || n > 0))
        else {
            if let Some(start) = self.frame_start {
                self.text.clear();
                self.text.push_str(start);
            }
            self.refused = true;
            return;
        };
        let text = &text[..n];
        self.insert_typed(cursor, text);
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
            let insertion = self.newline_with_indent(index);
            return self.text.insert_text(&insertion, index);
        }
        if self.spaces_tab > 0 && text == "\t" {
            self.spaces_tab -= 1;
            return self.text.insert_text(&" ".repeat(self.tab_size), index);
        }
        let input = self.cased(text);
        self.text.insert_text(&input, index)
    }
    fn delete_char_range(&mut self, range: Range<CharIndex>) {
        if !self.read_only && !self.refused {
            if !self.replacing
                && let Some(policy) = self.admission
            {
                let bytes = self.text.byte_index_from_char_index(range.start).0
                    ..self.text.byte_index_from_char_index(range.end).0;
                if policy.admit(self.text, bytes, "", false).is_none() {
                    if let Some(start) = self.frame_start {
                        self.text.clear();
                        self.text.push_str(start);
                    }
                    self.refused = true;
                    return;
                }
            }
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
        let byte = self.text.byte_index_from_char_index(cursor.index).0;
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

    fn buffer(text: &mut String) -> Buffer<'_> {
        Buffer {
            text,
            read_only: false,
            indent_enter: 0,
            spaces_tab: 0,
            indent_spaces: false,
            tab_size: 4,
            indent_after: &[],
            uppercase: UppercaseMode::All,
            hex_auto_space: false,
            max_len: None,
            admission: None,
            replacing: false,
            frame_start: None,
            refused: false,
            single_line: false,
        }
    }

    #[test]
    fn uppercase_expansion_is_applied_and_read_only_refuses() {
        let mut text = "a".to_owned();
        let mut buffer = buffer(&mut text);
        let mut cursor = CCursor::new(1);
        buffer.insert_text_at(&mut cursor, "ß", usize::MAX);
        assert_eq!(buffer.as_str(), "aSS");
        assert_eq!(cursor.index.0, 3);
        buffer.uppercase = UppercaseMode::Off;
        buffer.insert_text_at(&mut cursor, "ß", usize::MAX);
        assert_eq!(buffer.as_str(), "aSSß");
        buffer.read_only = true;
        buffer.insert_text_at(&mut cursor, "FF", usize::MAX);
        assert_eq!(buffer.as_str(), "aSSß");
        assert_eq!(cursor.index.0, 4);
    }

    #[test]
    fn hex_spacing_sees_the_converted_case() {
        let mut text = String::new();
        let mut buffer = buffer(&mut text);
        buffer.uppercase = UppercaseMode::HexOnly;
        buffer.hex_auto_space = true;
        let mut cursor = CCursor::new(0);
        buffer.insert_text_at(&mut cursor, "abc", usize::MAX);
        assert_eq!(buffer.as_str(), "AB C");
    }

    #[test]
    fn newline_indent_follows_the_line_and_the_opening_bracket() {
        let mut text = "  \tfn {".to_owned();
        let mut buffer = buffer(&mut text);
        buffer.uppercase = UppercaseMode::Off;
        buffer.indent_after = &['{'];
        buffer.indent_enter = 1;
        assert_eq!(buffer.insert_text("\n", CharIndex(7)), 5);
        assert_eq!(buffer.as_str(), "  \tfn {\n  \t\t");
        buffer.indent_spaces = true;
        buffer.indent_enter = 1;
        buffer.insert_text("\n", CharIndex(0));
        assert_eq!(buffer.as_str(), "\n  \tfn {\n  \t\t");
    }
}
