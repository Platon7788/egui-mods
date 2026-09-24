//! Тело узла — «богатые строки»: одна текстовая арена, спаны с цветом,
//! шрифтом и ключом подсветки, метаданные строки (`data`, `dim`).
//!
//! Никаких `Vec<String>`: весь текст узла лежит в одном `String`, спаны и
//! строки — диапазоны в нём. Спан хранит и байтовый диапазон (для среза
//! текста), и символьный относительно начала строки (для
//! `Galley::pos_from_cursor` при подсветке ключей).
//!
//! Текст санитизируется при добавлении: `\t` раскрывается пробелами до
//! следующей табуляционной позиции (шаг [`TAB_WIDTH`]), прочие управляющие
//! символы (`\n`, `\r`, C0/C1, DEL) заменяются пробелом. Строка тела —
//! ровно одна визуальная строка, а число символов совпадает с числом
//! глифов галлеи (ширина, курсоры подсветки). Без управляющих символов —
//! ни одной лишней аллокации.

use std::hash::{BuildHasher, Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};

use egui::Color32;

/// Шаг табуляционных позиций при раскрытии `\t` в теле узла (символы).
pub const TAB_WIDTH: u32 = 4;

/// `data` строки «без полезной нагрузки» — строка, которой нечего сообщить
/// наружу (метка, разделитель, пустая строка листинга без адреса). Приходит
/// в `line_clicked`/`hovered_line` как есть: потребитель, трактующий `data`
/// как адрес, должен пропускать `NO_DATA`, а не переходить на него.
pub const NO_DATA: u64 = u64::MAX;

/// Шрифт спана. `Bold` — моноширинный жирный (заголовки, мнемоники): при
/// `GraphTheme::font_bold = Some(..)` — этим семейством, иначе моноширинным
/// с faux-bold (повторная отрисовка со сдвигом на полпикселя), как шапка.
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
    /// Число символов в строке после санитизации (раскрытые `\t`) — ровно
    /// число глифов галлеи строки: ширина mono-строк, лимит
    /// `LayoutConfig::max_line_chars`.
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
///
/// `Send + Sync`: ленивый хэш — атомик, `&Graph` можно отдать рабочему
/// потоку (экспорт, поиск) параллельно с кадром.
#[derive(Debug, Default)]
pub struct Body {
    text: String,
    spans: Vec<Span>,
    lines: Vec<LineMeta>,
    /// Кэш `hash()`; [`HASH_NONE`] — не посчитан. `Relaxed` достаточно:
    /// значение — чистая функция содержимого, гонка двух читателей даёт
    /// одно и то же число, а мутации идут через `&mut self`.
    hash: AtomicU64,
}

/// «Хэш ещё не посчитан». Настоящий хэш, совпавший с ним, сдвигается на 1.
const HASH_NONE: u64 = 0;

impl Clone for Body {
    fn clone(&self) -> Self {
        Self {
            text: self.text.clone(),
            spans: self.spans.clone(),
            lines: self.lines.clone(),
            hash: AtomicU64::new(self.hash.load(Ordering::Relaxed)),
        }
    }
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
        *self.hash.get_mut() = HASH_NONE;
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
        *self.hash.get_mut() = HASH_NONE;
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
        let cached = self.hash.load(Ordering::Relaxed);
        if cached != HASH_NONE {
            return cached;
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
        let v = match h.finish() {
            HASH_NONE => HASH_NONE.wrapping_add(1),
            v => v,
        };
        self.hash.store(v, Ordering::Relaxed);
        v
    }

    /// Максимальное число символов в строке (после санитизации) — быстрая
    /// оценка ширины моноширинного тела (`символы × advance`). Сам виджет
    /// меряет строки точнее (галлеей для не-ASCII и не-mono спанов);
    /// функция — для потребителей (`node_size_hint`, внешние раскладки).
    #[must_use]
    pub fn max_chars(&self) -> u32 {
        self.lines.iter().map(|l| l.chars).max().unwrap_or(0)
    }
}

/// Дописать `text` в арену с санитизацией (см. доку модуля): `\t` — пробелы
/// до следующей позиции, кратной [`TAB_WIDTH`] (от начала строки: `col` —
/// символов в строке до спана), прочие управляющие — пробел. Возвращает
/// число записанных символов.
fn push_sanitized(out: &mut String, text: &str, col: u32) -> u32 {
    let mut n = 0u32;
    for ch in text.chars() {
        if ch == '\t' {
            let w = TAB_WIDTH - col.wrapping_add(n) % TAB_WIDTH;
            for _ in 0..w {
                out.push(' ');
            }
            n += w;
        } else {
            out.push(if ch.is_control() { ' ' } else { ch });
            n += 1;
        }
    }
    n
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
        let c0 = line.chars;
        let n = if text.chars().any(char::is_control) {
            push_sanitized(&mut body.text, text, c0)
        } else {
            body.text.push_str(text);
            text.chars().count() as u32
        };
        let b1 = body.text.len() as u32;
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

    /// Жирный моноширинный спан (без `GraphTheme::font_bold` — faux-bold).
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

    #[test]
    fn tabs_expand_to_stops_and_controls_become_spaces() {
        let mut b = Body::new();
        b.line(0)
            .mono("ab", Color32::RED)
            .mono("\tc", Color32::RED)
            .mono("d\te\r\n\u{0}\u{7f}\u{85}f", Color32::RED);
        let l = b.line_ref(0).unwrap();
        // "ab" + 2 пробела до позиции 4 + "c"; "d" на позиции 5, `\t` с 6 →
        // 2 пробела до 8; `\r \n \0 DEL NEL` → по пробелу.
        assert_eq!(l.text, "ab  cd  e     f");
        assert_eq!(l.meta.chars, l.text.chars().count() as u32);
        assert_eq!(
            l.spans[1].chars,
            (2, 5),
            "символьные диапазоны — после раскрытия"
        );
        assert_eq!(l.spans[2].chars, (5, 15));
        assert!(!l.text.chars().any(char::is_control));
        // Спан из одного `\t` в начале строки — полная табуляция.
        b.line(1).mono("\t", Color32::RED);
        assert_eq!(b.line_ref(1).unwrap().text, "    ");
    }

    #[test]
    fn clean_text_is_stored_verbatim() {
        let mut b = Body::new();
        b.line(0)
            .mono("mov rax, [rsp+28h] ; комментарий", Color32::RED);
        assert_eq!(b.text(), "mov rax, [rsp+28h] ; комментарий");
    }

    #[test]
    fn cached_hash_survives_clone_and_resets_on_mutation() {
        let mut a = Body::new();
        a.line(1).mono("x", Color32::RED);
        let h = a.hash();
        let c = a.clone();
        assert_eq!(c.hash(), h, "клон с тем же содержимым — тот же хэш");
        a.line(2).mono("y", Color32::RED);
        assert_ne!(a.hash(), h);
        assert_eq!(c.hash(), h, "клон не делит кэш с оригиналом");
    }
}
