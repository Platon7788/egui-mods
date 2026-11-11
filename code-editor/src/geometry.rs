//! Снимок экранной геометрии видимых строк для hit-test и рисования хоста.
//!
//! Строка снимка — ряды галлеи, в которых она разложена, и экранное начало
//! этой галлеи. В пути TextEdit это ряды общей склейки (`Galley::concat`):
//! их `Row` — те же `Arc`, что у галлей строк кеша подсветки, а позиции —
//! ровно те, что нарисованы (склейка округляет их к пикселям). Путь
//! `Virtual` кладёт сюда галлею строки целиком (её текст — строка без `\n`)
//! — запросы от этого не зависят. Перевод колонки галлеи в байт идёт по
//! тексту самой галлеи (`job.text`), без обращения к документу; стоимость
//! запроса — бинарный поиск строки плюс перевод байт ↔ колонка: O(1) у
//! ASCII-строки, O(4 КиБ) у длинной строки с не-ASCII (разреженный индекс
//! [`LineChars`], строится в [`EditorGeometry::push`] раз за кадр).

use egui::{
    Galley, Pos2, Rect,
    epaint::text::{CharIndex, PlacedRow},
    pos2,
};
use std::ops::Range;
use std::sync::Arc;

/// Запас под последним рядом, в котором точка ещё относится к нему
/// (`VMARGIN` в `Galley::cursor_from_pos` egui 0.37).
const BELOW_MARGIN: f32 = 5.0;

/// Шаг разреженного индекса символов длинной не-ASCII строки, байты.
const CHAR_BLOCK: usize = 4096;

/// Перевод байт ↔ колонка (Unicode scalar) содержимого строки снимка без
/// прохода по всей строке: у ASCII байт = колонка, у длинной строки с
/// не-ASCII — отметки «(байт, символов до него)» через ~4 КиБ. Иначе
/// подложки вхождений/поиска на враждебной строке в 1 МиБ стоили бы
/// O(строка) каждая (до 2048 за кадр — квадрат).
#[derive(Clone, Debug, Default)]
pub(crate) struct LineChars {
    ascii: bool,
    /// Отметки по возрастанию; первая — `(0, 0)`. Пусто — короткая строка.
    marks: Vec<(usize, usize)>,
}

impl LineChars {
    fn new(content: &str) -> Self {
        if content.is_ascii() {
            return Self {
                ascii: true,
                marks: Vec::new(),
            };
        }
        let mut marks = Vec::new();
        if content.len() > CHAR_BLOCK {
            marks.reserve(content.len() / CHAR_BLOCK + 1);
            let (mut byte, mut chars) = (0, 0);
            marks.push((0, 0));
            while byte + CHAR_BLOCK < content.len() {
                let next = content.floor_char_boundary(byte + CHAR_BLOCK);
                let next = if next > byte {
                    next
                } else {
                    content.ceil_char_boundary(byte + 1)
                };
                chars += content[byte..next].chars().count();
                byte = next;
                marks.push((byte, chars));
            }
        }
        Self {
            ascii: false,
            marks,
        }
    }

    /// Колонка байта `at` (граница символа, `at <= content.len()`).
    fn col(&self, content: &str, at: usize) -> usize {
        if self.ascii {
            return at;
        }
        let k = self.marks.partition_point(|&(b, _)| b <= at);
        let (byte, chars) = k.checked_sub(1).map_or((0, 0), |k| self.marks[k]);
        chars + content[byte..at].chars().count()
    }

    /// Байт колонки `col`; за концом — длина содержимого.
    fn byte(&self, content: &str, col: usize) -> usize {
        if self.ascii {
            return col.min(content.len());
        }
        let k = self.marks.partition_point(|&(_, c)| c <= col);
        let (byte, chars) = k.checked_sub(1).map_or((0, 0), |k| self.marks[k]);
        content[byte..]
            .char_indices()
            .nth(col - chars)
            .map_or(content.len(), |(b, _)| byte + b)
    }
}

/// Одна видимая логическая строка снимка.
#[derive(Clone)]
pub(crate) struct GeometryLine {
    /// Номер логической строки от нуля.
    pub line: usize,
    /// Байт документа, с которого начинается строка.
    pub start: usize,
    /// Конец содержимого строки без `\n` и `\r` перед ним.
    pub content_end: usize,
    /// Начало следующей строки (или длина документа для последней).
    pub end: usize,
    /// Строка кончается `\n` (за ней есть следующая строка).
    pub newline: bool,
    /// Галлея, в рядах которой разложена строка.
    pub galley: Arc<Galley>,
    /// Байт начала строки в `galley.job.text`.
    pub text_start: usize,
    /// Ряды строки в `galley.rows`; непусты.
    pub rows: Range<usize>,
    /// Экранная позиция начала координат галлеи.
    pub origin: Pos2,
    /// Индекс символов содержимого; заполняет [`EditorGeometry::push`].
    pub chars: LineChars,
}

impl GeometryLine {
    fn rows(&self) -> &[PlacedRow] {
        &self.galley.rows[self.rows.clone()]
    }
    /// Текст содержимого строки (без `\r\n`/`\n`).
    fn content(&self) -> &str {
        let start = self.text_start;
        &self.galley.job.text[start..start + (self.content_end - self.start)]
    }
    fn top(&self) -> f32 {
        self.origin.y + self.rows().first().map_or(0.0, |r| r.min_y())
    }
    fn bottom(&self) -> f32 {
        self.origin.y + self.rows().last().map_or(0.0, |r| r.max_y())
    }
    /// Ряд и колонка в нём для колонки строки `col` (в символах). Колонка за
    /// концом ряда переходит в следующий; за концом строки — конец последнего.
    fn row_of(&self, mut col: usize) -> (&PlacedRow, usize) {
        let rows = self.rows();
        for (k, row) in rows.iter().enumerate() {
            if col < row.glyphs.len() || k + 1 == rows.len() {
                return (row, col.min(row.glyphs.len()));
            }
            col -= row.glyphs.len();
        }
        unreachable!("у строки снимка есть ряды")
    }
    /// Экранная x-координата колонки `col` ряда `row`.
    fn x(&self, row: &PlacedRow, col: usize) -> f32 {
        self.origin.x + row.pos.x + row.x_offset(CharIndex(col))
    }
}

/// Экранная геометрия видимых строк последнего кадра
/// ([`crate::CodeEditor::geometry`]).
///
/// Координаты — байты документа и экранные точки. Снимок содержит только
/// логические строки, хотя бы один ряд которых пересёк видимую область
/// текста (перенесённая строка входит целиком); о строках вне окна запросы
/// отвечают `None`. Снимок действителен до следующего `show`;
/// [`crate::CodeEditor::set_text`] и [`crate::CodeEditor::load_text`] его
/// очищают, а до первого `show` он пуст.
#[derive(Clone)]
pub struct EditorGeometry {
    pub(crate) lines: Vec<GeometryLine>,
    text_clip: Rect,
    /// Длина документа в байтах на момент снимка.
    len: usize,
}

impl Default for EditorGeometry {
    fn default() -> Self {
        Self {
            lines: Vec::new(),
            text_clip: Rect::NOTHING,
            len: 0,
        }
    }
}

impl std::fmt::Debug for EditorGeometry {
    /// Без галлей: склейка содержит весь документ.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditorGeometry")
            .field("visible_lines", &self.visible_lines())
            .field("text_clip", &self.text_clip)
            .field("len", &self.len)
            .finish_non_exhaustive()
    }
}

impl EditorGeometry {
    /// Начать новый снимок: прежние строки отбрасываются, буфер остаётся.
    pub(crate) fn begin(&mut self, text_clip: Rect, len: usize) {
        self.lines.clear();
        self.text_clip = text_clip;
        self.len = len;
    }

    /// Очистить снимок (новый документ): все запросы отвечают `None`.
    pub(crate) fn clear(&mut self, len: usize) {
        self.begin(Rect::NOTHING, len);
    }

    /// Добавить строку; строки добавляются по возрастанию номера.
    pub(crate) fn push(&mut self, mut line: GeometryLine) {
        debug_assert!(!line.rows.is_empty());
        line.chars = LineChars::new(line.content());
        debug_assert!(self.lines.last().is_none_or(|l| l.line < line.line));
        self.lines.push(line);
    }

    /// Номер последней добавленной строки.
    pub(crate) fn last_line(&self) -> Option<usize> {
        self.lines.last().map(|l| l.line)
    }

    /// Видимая область текста (без gutter и полос прокрутки), экранные точки.
    /// До первого `show` и после смены документа — [`Rect::NOTHING`].
    #[must_use]
    pub fn text_clip(&self) -> Rect {
        self.text_clip
    }

    /// Номера видимых логических строк (`start..end`); пусто до первого
    /// `show`. Пустой документ после `show` — `0..1`.
    #[must_use]
    pub fn visible_lines(&self) -> Range<usize> {
        match (self.lines.first(), self.lines.last()) {
            (Some(first), Some(last)) => first.line..last.line + 1,
            _ => 0..0,
        }
    }

    /// Байт документа под точкой экрана — туда встала бы каретка по клику.
    ///
    /// `None`: нефинитная точка или точка вне [`Self::text_clip`] (в том
    /// числе над gutter). Справа от текста строки — конец её содержимого
    /// (перед `\r\n`/`\n`; клик TextEdit ставит каретку и после `\r`);
    /// ниже последней строки документа дальше 5 точек — конец документа,
    /// как у клика. Результат всегда на границе символа.
    #[must_use]
    pub fn pos_to_offset(&self, pos: Pos2) -> Option<usize> {
        if !pos.x.is_finite() || !pos.y.is_finite() || !self.text_clip.contains(pos) {
            return None;
        }
        let index = self.lines.partition_point(|l| l.bottom() < pos.y);
        let line = self.lines.get(index).or(self.lines.last())?;
        // Как `Galley::cursor_from_pos`: ниже последнего ряда дальше запаса
        // — конец документа (его последней строки).
        if index == self.lines.len() && pos.y > line.bottom() + BELOW_MARGIN {
            return Some(line.content_end);
        }
        let rows = line.rows();
        let k = rows
            .partition_point(|r| line.origin.y + r.max_y() < pos.y)
            .min(rows.len() - 1);
        let before: usize = rows[..k].iter().map(|r| r.glyphs.len()).sum();
        let row = &rows[k];
        let col = before + row.char_at(pos.x - line.origin.x - row.pos.x).0;
        let byte = line.chars.byte(line.content(), col);
        Some(line.start + byte)
    }

    /// Начало символа, прямоугольник которого содержит точку `pos`. В отличие
    /// от [`Self::pos_to_offset`] (куда встанет каретка: правая половина
    /// символа относится к следующей позиции) — именно символ под точкой.
    /// `None`: вне видимой области текста, правее текста строки, между
    /// строками; у перенесённой строки — по ряду.
    pub(crate) fn char_at(&self, pos: Pos2) -> Option<usize> {
        let caret = self.pos_to_offset(pos)?;
        let line = self.line_of(caret)?;
        let content = line.content();
        let local = (caret - line.start).min(content.len());
        let next = (local < content.len()).then_some(caret);
        let previous = content[..local]
            .char_indices()
            .next_back()
            .map(|(byte, _)| line.start + byte);
        [next, previous].into_iter().flatten().find(|&at| {
            self.offset_to_rect(at).is_some_and(|rect| {
                rect.min.x <= pos.x && pos.x < rect.max.x && rect.y_range().contains(pos.y)
            })
        })
    }

    /// Экранный прямоугольник символа, начинающегося в байте `offset`.
    ///
    /// Смещение внутри многобайтного символа даёт прямоугольник этого
    /// символа. Конец содержимого строки (на `\r`, `\n` или конец документа)
    /// — прямоугольник нулевой ширины после последнего видимого символа.
    /// `None`: `offset` за концом документа или строка вне снимка.
    #[must_use]
    pub fn offset_to_rect(&self, offset: usize) -> Option<Rect> {
        let line = self.line_of(offset)?;
        let content = line.content();
        let local = offset - line.start;
        let (col, char_rect) = if local >= content.len() {
            (line.chars.col(content, content.len()), false)
        } else {
            let at = content.floor_char_boundary(local);
            (line.chars.col(content, at), true)
        };
        let (row, col) = line.row_of(col);
        let x0 = line.x(row, col);
        let x1 = if char_rect { line.x(row, col + 1) } else { x0 };
        let (y0, y1) = (line.origin.y + row.min_y(), line.origin.y + row.max_y());
        Some(Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)))
    }

    /// Прямоугольники диапазона байтов по одному на визуальный ряд видимых
    /// строк; `out` очищается и заполняется заново (буфер можно держать
    /// между кадрами). Начало внутри символа округляется вниз, конец — вверх
    /// до границы символа. Ряд, через конец которого диапазон продолжается
    /// (перенос или разрыв строки), закрывается до своего правого края.
    /// Прямоугольники нулевой ширины не добавляются; пустой или обратный
    /// диапазон не даёт ничего.
    pub fn range_rects(&self, range: Range<usize>, out: &mut Vec<Rect>) {
        out.clear();
        let (a, b) = (range.start, range.end.min(self.len));
        if a >= b {
            return;
        }
        let first = self.lines.partition_point(|l| l.end <= a);
        for line in self.lines[first..].iter().take_while(|l| l.start < b) {
            let content = line.content();
            let local = |at: usize| at.clamp(line.start, line.end) - line.start;
            let (la, lb) = (local(a), local(b));
            let past_end = lb > content.len();
            let col = |at: usize, up: bool| {
                let at = at.min(content.len());
                let at = if up {
                    content.ceil_char_boundary(at)
                } else {
                    content.floor_char_boundary(at)
                };
                line.chars.col(content, at)
            };
            let (ca, cb) = (col(la, false), col(lb, true));
            let rows = line.rows();
            let mut c0 = 0;
            for (k, row) in rows.iter().enumerate() {
                let n = row.glyphs.len();
                let last = k + 1 == rows.len();
                let (sa, sb) = (ca.max(c0), cb.min(c0 + n));
                let to_edge = (!last && cb > c0 + n) || (last && past_end);
                if sa <= c0 + n && (sa < sb || to_edge) {
                    let x0 = line.x(row, sa - c0);
                    let x1 = if to_edge {
                        line.origin.x + row.pos.x + row.size.x
                    } else {
                        line.x(row, sb - c0)
                    };
                    if x1 > x0 {
                        out.push(Rect::from_min_max(
                            pos2(x0, line.origin.y + row.min_y()),
                            pos2(x1, line.origin.y + row.max_y()),
                        ));
                    }
                }
                c0 += n;
            }
        }
    }

    /// Полоса строки во всю ширину [`Self::text_clip`] по всем её рядам
    /// (перенесённая строка — все визуальные ряды). `None` — строка вне
    /// снимка.
    #[must_use]
    pub fn line_rect(&self, line: usize) -> Option<Rect> {
        let index = self.lines.binary_search_by_key(&line, |l| l.line).ok()?;
        let entry = &self.lines[index];
        Some(Rect::from_min_max(
            pos2(self.text_clip.left(), entry.top()),
            pos2(self.text_clip.right(), entry.bottom()),
        ))
    }

    /// Экранная точка сразу за последним рядом строки (верх этого ряда):
    /// туда встаёт текст, которого нет в документе. `None` — строка вне
    /// снимка.
    pub(crate) fn line_end(&self, line: usize) -> Option<Pos2> {
        let index = self.lines.binary_search_by_key(&line, |l| l.line).ok()?;
        let entry = &self.lines[index];
        let row = entry.rows().last()?;
        Some(pos2(
            entry.origin.x + row.pos.x + row.size.x,
            entry.origin.y + row.min_y(),
        ))
    }

    /// Логическая строка на экранной высоте `y`. `None`: нефинитное `y`,
    /// вне высоты [`Self::text_clip`] или ниже последней строки документа.
    #[must_use]
    pub fn line_at_y(&self, y: f32) -> Option<usize> {
        if !y.is_finite() || y < self.text_clip.top() || y > self.text_clip.bottom() {
            return None;
        }
        let index = self.lines.partition_point(|l| l.bottom() < y);
        let line = self.lines.get(index)?;
        (line.top() <= y).then_some(line.line)
    }

    /// Строка снимка, содержащая байт `offset` (`start..end`; последняя
    /// строка документа содержит и его конец).
    fn line_of(&self, offset: usize) -> Option<&GeometryLine> {
        if offset > self.len {
            return None;
        }
        let index = self.lines.partition_point(|l| l.start <= offset);
        let line = &self.lines[index.checked_sub(1)?];
        // Конец документа принадлежит последней строке; строке, которая
        // кончается `\n`, он не принадлежит (за ней пустая последняя).
        let inside = offset < line.end || (offset == self.len && !line.newline);
        inside.then_some(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Оракул — прямой счёт по строке: короткие, ASCII и длинные не-ASCII
    /// строки (границы блоков попадают внутрь многобайтных символов).
    #[test]
    fn line_chars_match_direct_counting() {
        let long_mixed: String = (0..3000).map(|i| ["a", "ж", "世", "🙂"][i % 4]).collect();
        let long_tail = format!("{}é", "x".repeat(CHAR_BLOCK * 2 + 1));
        for content in ["", "abc", "жук", long_mixed.as_str(), long_tail.as_str()] {
            let index = LineChars::new(content);
            let total = content.chars().count();
            for (col, (byte, _)) in content.char_indices().enumerate() {
                assert_eq!(index.col(content, byte), col);
                assert_eq!(index.byte(content, col), byte);
            }
            assert_eq!(index.col(content, content.len()), total);
            assert_eq!(index.byte(content, total), content.len());
            assert_eq!(index.byte(content, total + 5), content.len());
            assert_eq!(index.ascii, content.is_ascii());
            if content.len() > CHAR_BLOCK && !content.is_ascii() {
                assert!(index.marks.len() > 1, "длинная строка индексирована");
            }
        }
    }
}
