//! Слои хоста поверх текста: фон строк и диапазонов, inline-текст в конце
//! строки, колонка меток gutter и глиф пользовательского маркера.
//!
//! Всё — только рисование: слои живут вне документа и вне галлей строк, поэтому
//! поиск, копирование, каретка и [`CodeEditor::text`] их не видят (inline-текст
//! и метки не в тексте; диктору они тоже не отдаются). Слои пусты по
//! умолчанию, и тогда кадр не делает для них ни одной операции сверх проверки
//! пустоты. Стоимость с данными — бинарный поиск по видимым строкам и
//! O(число видимых записей): диапазоны хоста индексируются блоками (максимум
//! конца блока), поэтому длинный диапазон в начале не заставляет просматривать
//! весь слой на каждый кадр.
//!
//! Порядок слоёв снизу вверх: фон → фон строк хоста → строка каретки →
//! диапазоны хоста → совпадения поиска → вхождения → выделение → текст →
//! inline-текст → подчёркивание ссылок → [`crate::EditorHooks::paint_overlay`].
//! Каретка `Virtual` рисуется под подчёркиванием и хуком, каретку `TextEdit`
//! рисует он сам — до них.

use crate::CodeEditor;
use egui::{Color32, FontId, Rect, Shape, TextFormat, Ui, text::LayoutJob};
use std::ops::Range;

/// Предел длины inline-текста, символов (дальше — `…`).
pub(crate) const INLINE_MAX_CHARS: usize = 256;
/// Предел длины метки gutter, символов (дальше — `…`).
pub(crate) const LABEL_MAX_CHARS: usize = 32;
/// Запас на поля колонки меток gutter, точки.
const LABEL_PADDING: f32 = 8.0;
/// Длина блока индекса диапазонов.
const BLOCK: usize = 64;

/// Фон логической строки (на всех визуальных рядах перенесённой строки,
/// во всю ширину текста). Данные хоста: поля открыты.
///
/// Строки за концом документа не рисуются; несколько записей одной строки
/// рисуются по порядку (полупрозрачные цвета смешиваются).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineHighlight {
    /// Номер строки от нуля.
    pub line: usize,
    /// Цвет подложки.
    pub color: Color32,
}

/// Фон диапазона документа в байтах (как [`crate::SemanticSpan::range`]).
/// Данные хоста: поля открыты. Диапазоны могут пересекаться: они рисуются по
/// порядку начала и смешиваются по альфе.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeHighlight {
    /// Байты документа; границы — на границах символов `char`.
    pub range: Range<usize>,
    /// Цвет подложки.
    pub color: Color32,
}

/// Текст в конце строки, которого нет в документе («inlay hint»). Рисуется
/// шрифтом редактора через зазор в ширину пробела после последнего ряда
/// строки; несколько записей одной строки идут через пробел. Каретка в него
/// не заходит, выделение, поиск и копирование его не видят.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineText {
    /// Номер строки от нуля.
    pub line: usize,
    /// Текст; берётся только первая строка (до `\r`/`\n`), управляющие
    /// символы заменяются `U+FFFD`, предел 256 символов (дальше — `…`).
    pub text: String,
    /// Свой цвет; `None` — [`crate::EditorTheme::inline_text`].
    pub color: Option<Color32>,
}

/// Метка строки в колонке слева от номеров. Данные хоста: поля открыты.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GutterLabel {
    /// Номер строки от нуля.
    pub line: usize,
    /// Текст; правила санации — как у [`InlineText::text`], предел 32
    /// символа.
    pub text: String,
}

/// Inline-записи одной строки.
pub(crate) struct InlineLine {
    pub line: usize,
    parts: Vec<(String, Option<Color32>)>,
}

/// Диапазоны хоста, отсортированные по началу, с максимумом конца по
/// блокам.
#[derive(Default)]
pub(crate) struct RangeLayer {
    items: Vec<RangeHighlight>,
    /// Наибольший `range.end` каждого блока из [`BLOCK`] записей.
    block_max: Vec<usize>,
}

impl RangeLayer {
    fn set(&mut self, items: Vec<RangeHighlight>) {
        self.block_max = items
            .chunks(BLOCK)
            .map(|block| block.iter().map(|r| r.range.end).max().unwrap_or(0))
            .collect();
        self.items = items;
    }

    /// Записи, пересекающие `a..b`, в порядке слоя.
    fn visit(&self, a: usize, b: usize, mut f: impl FnMut(&RangeHighlight)) {
        let hi = self.items.partition_point(|r| r.range.start < b);
        for block in 0..hi.div_ceil(BLOCK) {
            if self.block_max[block] <= a {
                continue;
            }
            for item in &self.items[block * BLOCK..((block + 1) * BLOCK).min(hi)] {
                if item.range.end > a {
                    f(item);
                }
            }
        }
    }
}

/// Слои хоста редактора.
#[derive(Default)]
pub(crate) struct Layers {
    lines: Vec<LineHighlight>,
    ranges: RangeLayer,
    inline: Vec<InlineLine>,
    labels: Vec<GutterLabel>,
    /// Самая длинная метка, символов.
    label_chars: usize,
    /// Ширина содержимого под inline-текст: (размер шрифта, правый край
    /// от начала содержимого). Растёт монотонно, пока не сменились документ,
    /// слой или шрифт.
    extent: (u32, f32),
}

impl Layers {
    /// Есть ли inline-записи.
    pub fn has_inline(&self) -> bool {
        !self.inline.is_empty()
    }

    /// Записи inline-текста строк `lines`.
    fn inline_in(&self, lines: Range<usize>) -> &[InlineLine] {
        let a = self.inline.partition_point(|e| e.line < lines.start);
        let b = self.inline.partition_point(|e| e.line < lines.end);
        &self.inline[a..b]
    }

    /// Inline-запись строки.
    pub fn inline_line(&self, line: usize) -> Option<&InlineLine> {
        let index = self.inline.binary_search_by_key(&line, |e| e.line).ok()?;
        Some(&self.inline[index])
    }

    /// Метка строки (первая из записей строки).
    pub fn label_on(&self, line: usize) -> Option<&str> {
        let index = self.labels.partition_point(|l| l.line < line);
        self.labels
            .get(index)
            .filter(|l| l.line == line)
            .map(|l| l.text.as_str())
    }

    /// Ширина колонки меток при шрифте с цифрой шириной `digit`; `min_chars`
    /// — [`crate::EditorConfig::gutter_label_min_chars`]. Не зависит от
    /// видимого окна (колонка не прыгает при прокрутке); 0 — колонки нет.
    pub fn label_width(&self, digit: f32, min_chars: usize) -> f32 {
        let chars = self.label_chars.max(min_chars.min(LABEL_MAX_CHARS));
        if chars == 0 {
            0.0
        } else {
            chars as f32 * digit + LABEL_PADDING
        }
    }

    /// Расширить содержимое до `right` (от его начала) и вернуть
    /// накопленную ширину под inline-текст; 0 — расширять нечем.
    pub fn grow_extent(&mut self, font: &FontId, right: Option<f32>) -> f32 {
        let key = font.size.to_bits();
        if self.extent.0 != key {
            self.extent = (key, 0.0);
        }
        if let Some(right) = right.filter(|r| r.is_finite()) {
            self.extent.1 = self.extent.1.max(right);
        }
        self.extent.1
    }

    /// Новый документ или правка: накопленная ширина больше не верна.
    pub fn reset_extent(&mut self) {
        self.extent.1 = 0.0;
    }

    /// Документ заменён: байтовый слой устарел, построчные — по `keep`.
    pub fn document_replaced(&mut self, keep_line_layers: bool) {
        self.ranges = RangeLayer::default();
        self.reset_extent();
        if !keep_line_layers {
            self.lines.clear();
            self.inline.clear();
            self.labels.clear();
            self.label_chars = 0;
        }
    }

    /// Текст правлен: байтовый слой устарел.
    pub fn text_edited(&mut self) {
        if !self.ranges.items.is_empty() {
            self.ranges = RangeLayer::default();
        }
        self.reset_extent();
    }
}

/// Первая строка текста без управляющих символов и не длиннее `max` символов
/// (лишнее — `…`).
fn sanitize_text(text: &str, max: usize) -> String {
    let first = text.split(['\r', '\n']).next().unwrap_or("");
    let count = first.chars().count();
    let keep = if count > max { max - 1 } else { count };
    let mut out: String = first
        .chars()
        .take(keep)
        .map(|c| if c.is_control() { '\u{FFFD}' } else { c })
        .collect();
    if count > max {
        out.push('…');
    }
    out
}

/// Задание раскладки inline-записей строки: части через пробел.
pub(crate) fn inline_job(entry: &InlineLine, font: &FontId, default: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    for (index, (text, color)) in entry.parts.iter().enumerate() {
        let format = |color| TextFormat {
            font_id: font.clone(),
            color,
            ..Default::default()
        };
        if index > 0 {
            job.append(" ", 0.0, format(default));
        }
        job.append(text, 0.0, format(color.unwrap_or(default)));
    }
    job
}

/// Зазор между концом строки и inline-текстом — ширина пробела.
pub(crate) fn inline_gap(ui: &Ui, font: &FontId) -> f32 {
    ui.fonts_mut(|f| f.glyph_width(font, ' '))
}

/// Ширина раскладки inline-записей строки.
pub(crate) fn inline_width(ui: &Ui, entry: &InlineLine, font: &FontId, default: Color32) -> f32 {
    ui.fonts_mut(|f| f.layout_job(inline_job(entry, font, default)).rect.width())
}

impl CodeEditor {
    /// Заменить фоны строк. Строки за концом документа не рисуются;
    /// сортировка по строке стабильна. После смены слоя вне события egui
    /// запросите перерисовку (`Context::request_repaint`).
    pub fn set_line_highlights(&mut self, mut highlights: Vec<LineHighlight>) {
        highlights.sort_by_key(|h| h.line);
        self.layers.lines = highlights;
    }

    /// Фоны строк (отсортированы по строке).
    #[must_use]
    pub fn line_highlights(&self) -> &[LineHighlight] {
        &self.layers.lines
    }

    /// Заменить фоны диапазонов; возвращает число отброшенных. Диапазон
    /// отбрасывается, если он пуст, выходит за документ или начинается/кончается
    /// внутри символа `char`; пересечения допустимы. Слой привязан к байтам
    /// текущего текста: правка текста, [`CodeEditor::set_text`] и
    /// [`CodeEditor::load_text`] его очищают.
    pub fn set_range_highlights(&mut self, mut highlights: Vec<RangeHighlight>) -> usize {
        highlights.sort_by_key(|h| h.range.start);
        let total = highlights.len();
        highlights.retain(|h| {
            h.range.start < h.range.end
                && h.range.end <= self.text.len()
                && self.text.is_char_boundary(h.range.start)
                && self.text.is_char_boundary(h.range.end)
        });
        let dropped = total - highlights.len();
        self.layers.ranges.set(highlights);
        dropped
    }

    /// Фоны диапазонов (отсортированы по началу).
    #[must_use]
    pub fn range_highlights(&self) -> &[RangeHighlight] {
        &self.layers.ranges.items
    }

    /// Заменить inline-текст в конце строк (текста нет в документе: он не
    /// участвует в поиске, копировании и каретке; ширина прокрутки его
    /// учитывает, кроме режима [`crate::EditorConfig::word_wrap`]). Текст
    /// санируется — см. [`InlineText::text`]; пустые записи отбрасываются.
    /// Строки за концом документа не рисуются.
    pub fn set_inline_suffix(&mut self, texts: Vec<InlineText>) {
        let mut entries: Vec<InlineLine> = Vec::new();
        let mut texts: Vec<InlineText> = texts;
        texts.sort_by_key(|t| t.line);
        for InlineText { line, text, color } in texts {
            let text = sanitize_text(&text, INLINE_MAX_CHARS);
            if text.is_empty() {
                continue;
            }
            match entries.last_mut() {
                Some(entry) if entry.line == line => entry.parts.push((text, color)),
                _ => entries.push(InlineLine {
                    line,
                    parts: vec![(text, color)],
                }),
            }
        }
        self.layers.inline = entries;
        self.layers.reset_extent();
    }

    /// Заменить метки колонки слева от номеров строк. Ширина колонки —
    /// самая длинная метка (или
    /// [`crate::EditorConfig::gutter_label_min_chars`]), поэтому текст не
    /// прыгает при прокрутке. Меток нет и минимум 0 — колонки нет. Текст
    /// санируется (предел 32 символа); при нескольких метках одной строки
    /// рисуется первая.
    pub fn set_gutter_labels(&mut self, mut labels: Vec<GutterLabel>) {
        labels.sort_by_key(|l| l.line);
        for label in &mut labels {
            label.text = sanitize_text(&label.text, LABEL_MAX_CHARS);
        }
        labels.retain(|l| !l.text.is_empty());
        self.layers.label_chars = labels
            .iter()
            .map(|l| l.text.chars().count())
            .max()
            .unwrap_or(0);
        self.layers.labels = labels;
    }

    /// Метки колонки gutter (санированные, отсортированные по строке).
    #[must_use]
    pub fn gutter_labels(&self) -> &[GutterLabel] {
        &self.layers.labels
    }

    /// Фон строк хоста видимых строк снимка.
    pub(crate) fn line_highlight_shapes(&self, out: &mut Vec<Shape>) {
        if self.layers.lines.is_empty() {
            return;
        }
        let visible = self.geometry.visible_lines();
        let from = self
            .layers
            .lines
            .partition_point(|h| h.line < visible.start);
        for highlight in self.layers.lines[from..]
            .iter()
            .take_while(|h| h.line < visible.end)
        {
            if let Some(rect) = self.geometry.line_rect(highlight.line) {
                out.push(Shape::rect_filled(rect, 0, highlight.color));
            }
        }
    }

    /// Фон диапазонов хоста, видимых в снимке.
    pub(crate) fn range_highlight_shapes(&self, out: &mut Vec<Shape>) {
        if self.layers.ranges.items.is_empty() {
            return;
        }
        let (Some(first), Some(last)) = (self.geometry.lines.first(), self.geometry.lines.last())
        else {
            return;
        };
        let mut rects: Vec<Rect> = Vec::new();
        self.layers.ranges.visit(first.start, last.end, |h| {
            self.geometry.range_rects(h.range.clone(), &mut rects);
            out.extend(rects.iter().map(|&r| Shape::rect_filled(r, 0, h.color)));
        });
    }

    /// Inline-текст видимых строк: после последнего ряда строки, с зазором.
    pub(crate) fn paint_inline(&self, ui: &Ui, font: &FontId) {
        if !self.layers.has_inline() {
            return;
        }
        let painter = ui.painter().with_clip_rect(self.geometry.text_clip());
        let gap = inline_gap(ui, font);
        let default = self.theme.inline_text;
        for entry in self.layers.inline_in(self.geometry.visible_lines()) {
            let Some(end) = self.geometry.line_end(entry.line) else {
                continue;
            };
            let galley = ui.fonts_mut(|f| f.layout_job(inline_job(entry, font, default)));
            painter.galley(end + egui::vec2(gap, 0.0), galley, default);
        }
    }

    /// Хук рисования хоста поверх текста и подчёркиваний (клип — область
    /// текста).
    pub(crate) fn paint_overlay_hook(&self, ui: &Ui, hooks: &mut dyn crate::EditorHooks) {
        if self.geometry.lines.is_empty() {
            return;
        }
        let painter = ui.painter().with_clip_rect(self.geometry.text_clip());
        hooks.paint_overlay(&painter, &self.geometry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_cuts_first_line_replaces_controls_and_truncates() {
        assert_eq!(sanitize_text("a\r\nb", 8), "a");
        assert_eq!(sanitize_text("a\tb\u{7}", 8), "a\u{FFFD}b\u{FFFD}");
        assert_eq!(sanitize_text("abcdef", 6), "abcdef");
        assert_eq!(sanitize_text("abcdefg", 6), "abcde…");
        assert_eq!(sanitize_text("", 6), "");
        assert_eq!(sanitize_text("\n", 6), "");
    }

    #[test]
    fn range_layer_visits_only_intersecting_records_in_order() {
        let mut layer = RangeLayer::default();
        let color = Color32::RED;
        let mut items: Vec<RangeHighlight> = (0..1000)
            .map(|i| RangeHighlight {
                range: i * 10..i * 10 + 5,
                color,
            })
            .collect();
        // Длинный диапазон в начале не должен прятать остальные.
        items.insert(
            0,
            RangeHighlight {
                range: 0..9_000,
                color,
            },
        );
        items.sort_by_key(|r| r.range.start);
        layer.set(items);
        let mut seen = Vec::new();
        layer.visit(5_000, 5_012, |r| seen.push(r.range.clone()));
        assert_eq!(seen, vec![0..9_000, 5_000..5_005, 5_010..5_015]);
        seen.clear();
        layer.visit(20_000, 30_000, |r| seen.push(r.range.clone()));
        assert!(seen.is_empty());
    }
}
