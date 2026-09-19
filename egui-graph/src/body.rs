//! Тело узла — «богатые строки»: одна текстовая арена, спаны с цветом,
//! шрифтом и ключом подсветки, метаданные строки (`data`, `dim`).
//!
//! Никаких `Vec<String>`: весь текст узла лежит в одном `String`, спаны и
//! строки — диапазоны в нём. Спан хранит и байтовый диапазон (для среза
//! текста), и символьный относительно начала строки (для
//! `Galley::pos_from_cursor` при подсветке ключей).

use std::cell::Cell;
use std::hash::{BuildHasher, Hash, Hasher};

use egui::Color32;

/// Шрифт спана. `Bold` — моноширинный жирный (заголовки, мнемоники).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum FontKind {
    #[default]
    Mono,
    Ui,
    Bold,
}

/// Спан строки: диапазон текста + цвет + шрифт + ключ подсветки.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Span {
    /// Байтовый диапазон в арене тела (абсолютный).
    pub bytes: (u32, u32),
    /// Символьный диапазон относительно начала строки.
    pub chars: (u32, u32),
    pub color: Color32,
    pub font: FontKind,
    /// Ключ «одинаковых» спанов (регистр, символ). `0` — нет.
    pub key: u32,
}

/// Метаданные строки тела.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct LineMeta {
    /// Байтовый диапазон строки в арене.
    pub bytes: (u32, u32),
    /// Диапазон спанов строки в `Body::spans`.
    pub spans: (u32, u32),
    /// Число символов в строке (для измерения ширины mono-строк).
    pub chars: u32,
    /// Полезная нагрузка (адрес инструкции, id элемента) — возвращается в
    /// событиях клика/hover по строке.
    pub data: u64,
    /// Приглушённая строка.
    pub dim: bool,
}

/// Строка тела для чтения.
#[derive(Copy, Clone, Debug)]
pub struct LineRef<'a> {
    pub text: &'a str,
    pub spans: &'a [Span],
    pub meta: LineMeta,
}

/// Тело узла.
#[derive(Clone, Debug, Default)]
pub struct Body {
    text: String,
    spans: Vec<Span>,
    lines: Vec<LineMeta>,
    hash: Cell<Option<u64>>,
}

impl Body {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Очистить, сохранив ёмкость буферов.
    pub fn clear(&mut self) {
        self.text.clear();
        self.spans.clear();
        self.lines.clear();
        self.hash.set(None);
    }

    /// Начать новую строку с полезной нагрузкой `data`.
    pub fn line(&mut self, data: u64) -> LineBuilder<'_> {
        let start = self.text.len() as u32;
        let span_start = self.spans.len() as u32;
        self.lines.push(LineMeta {
            bytes: (start, start),
            spans: (span_start, span_start),
            chars: 0,
            data,
            dim: false,
        });
        self.hash.set(None);
        LineBuilder {
            body: self,
            pushed: false,
        }
    }

    #[must_use]
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Строка `i` для чтения.
    #[must_use]
    pub fn line_ref(&self, i: usize) -> Option<LineRef<'_>> {
        let meta = *self.lines.get(i)?;
        Some(LineRef {
            text: &self.text[meta.bytes.0 as usize..meta.bytes.1 as usize],
            spans: &self.spans[meta.spans.0 as usize..meta.spans.1 as usize],
            meta,
        })
    }

    /// Метаданные всех строк.
    #[must_use]
    pub fn lines(&self) -> &[LineMeta] {
        &self.lines
    }

    /// Все спаны (для обхода по `LineMeta::spans`).
    #[must_use]
    pub fn spans(&self) -> &[Span] {
        &self.spans
    }

    /// Вся арена текста.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Текст спана.
    #[must_use]
    pub fn span_text(&self, span: &Span) -> &str {
        &self.text[span.bytes.0 as usize..span.bytes.1 as usize]
    }

    /// Строки через `\n` (копирование, DOT, SVG). Не очищает `out`.
    pub fn plain_text(&self, out: &mut String) {
        for (i, l) in self.lines.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            out.push_str(&self.text[l.bytes.0 as usize..l.bytes.1 as usize]);
        }
    }

    /// Хэш содержимого (текст + спаны + метаданные) — ключ инвалидации
    /// кэша галлей. Считается лениво и кэшируется до следующей мутации.
    #[must_use]
    pub fn hash(&self) -> u64 {
        if let Some(h) = self.hash.get() {
            return h;
        }
        let mut h = foldhash::fast::FixedState::with_seed(0x6E6F6465).build_hasher();
        self.text.hash(&mut h);
        for s in &self.spans {
            s.bytes.hash(&mut h);
            s.color.to_array().hash(&mut h);
            s.font.hash(&mut h);
            s.key.hash(&mut h);
        }
        for l in &self.lines {
            l.bytes.hash(&mut h);
            l.dim.hash(&mut h);
        }
        let v = h.finish();
        self.hash.set(Some(v));
        v
    }

    /// Максимальное число символов в строке (быстрая оценка ширины).
    #[must_use]
    pub fn max_chars(&self) -> u32 {
        self.lines.iter().map(|l| l.chars).max().unwrap_or(0)
    }
}

/// Билдер строки тела. Живёт, пока идёт заполнение одной строки.
pub struct LineBuilder<'a> {
    body: &'a mut Body,
    /// Последний `push` добавил спан (пустой текст спана не создаёт —
    /// `key()` не должен пометить предыдущий).
    pushed: bool,
}

impl LineBuilder<'_> {
    fn push(&mut self, text: &str, color: Color32, font: FontKind) -> &mut Self {
        if text.is_empty() {
            self.pushed = false;
            return self;
        }
        self.pushed = true;
        let body = &mut *self.body;
        let line = body.lines.last_mut().expect("LineBuilder без строки");
        let b0 = body.text.len() as u32;
        body.text.push_str(text);
        let b1 = body.text.len() as u32;
        let c0 = line.chars;
        let n = text.chars().count() as u32;
        line.chars += n;
        line.bytes.1 = b1;
        body.spans.push(Span {
            bytes: (b0, b1),
            chars: (c0, c0 + n),
            color,
            font,
            key: 0,
        });
        line.spans.1 = body.spans.len() as u32;
        self
    }

    /// Моноширинный спан.
    pub fn mono(&mut self, text: &str, color: Color32) -> &mut Self {
        self.push(text, color, FontKind::Mono)
    }

    /// Спан UI-шрифтом (пропорциональный).
    pub fn ui(&mut self, text: &str, color: Color32) -> &mut Self {
        self.push(text, color, FontKind::Ui)
    }

    /// Жирный моноширинный спан.
    pub fn bold(&mut self, text: &str, color: Color32) -> &mut Self {
        self.push(text, color, FontKind::Bold)
    }

    /// Спан с явным шрифтом.
    pub fn span(&mut self, text: &str, color: Color32, font: FontKind) -> &mut Self {
        self.push(text, color, font)
    }

    /// Ключ подсветки для последнего добавленного спана (пустой спан не
    /// создаётся — тогда ключ игнорируется).
    pub fn key(&mut self, key: u32) -> &mut Self {
        if self.pushed
            && let Some(s) = self.body.spans.last_mut()
        {
            s.key = key;
        }
        self
    }

    /// Приглушить строку.
    pub fn dim(&mut self) -> &mut Self {
        if let Some(l) = self.body.lines.last_mut() {
            l.dim = true;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_lines_spans_plain_text() {
        let mut b = Body::new();
        b.line(0x1000)
            .mono("mov", Color32::RED)
            .mono(" ", Color32::GRAY)
            .mono("rax", Color32::BLUE)
            .key(7);
        b.line(0x1003).ui("комментарий", Color32::GRAY).dim();
        assert_eq!(b.line_count(), 2);
        assert_eq!(b.spans().len(), 4);
        let l0 = b.line_ref(0).unwrap();
        assert_eq!(l0.text, "mov rax");
        assert_eq!(l0.meta.data, 0x1000);
        assert_eq!(l0.spans[2].key, 7);
        assert_eq!(l0.spans[2].chars, (4, 7));
        let l1 = b.line_ref(1).unwrap();
        assert!(l1.meta.dim);
        assert_eq!(l1.meta.chars, 11, "кириллица считается символами");
        assert_eq!(l1.spans[0].bytes.1 - l1.spans[0].bytes.0, 22);
        let mut s = String::new();
        b.plain_text(&mut s);
        assert_eq!(s, "mov rax\nкомментарий");
        assert_eq!(b.max_chars(), 11);
    }

    #[test]
    fn key_after_empty_span_is_ignored() {
        let mut b = Body::new();
        b.line(0)
            .mono("a", Color32::RED)
            .mono("", Color32::RED)
            .key(9);
        assert_eq!(b.spans().len(), 1);
        assert_eq!(
            b.spans()[0].key,
            0,
            "пустой спан не создан — ключ не переехал"
        );
        b.line(1).mono("x", Color32::RED).key(3);
        assert_eq!(b.spans()[1].key, 3);
    }

    #[test]
    fn hash_changes_with_color_and_text() {
        let mut a = Body::new();
        a.line(1).mono("x", Color32::RED);
        let h1 = a.hash();
        assert_eq!(a.hash(), h1, "кэшированный хэш стабилен");
        let mut b = Body::new();
        b.line(1).mono("x", Color32::BLUE);
        assert_ne!(h1, b.hash());
        a.line(2).mono("y", Color32::RED);
        assert_ne!(a.hash(), h1, "мутация сбрасывает кэш хэша");
        a.clear();
        assert_eq!(a.line_count(), 0);
        assert!(a.is_empty());
    }
}
