//! Инкрементальный кеш строк, готовой раскладки и проверка внешних токенов.
//!
//! Токенизация и раскладка при правке пропорциональны числу изменившихся
//! строк: новый текст сравнивается с прежним по общему префиксу и суффиксу
//! (memcmp кусками), затем перетокенизируется только окно изменённых строк и
//! хвост, пока входное состояние строки не совпадёт с кешированным; раскладка
//! (`Galley`) остальных строк переиспользуется. Остаются линейные, но дешёвые
//! проходы по документу: сравнение текста, копия текста в носитель, индекс
//! начал строк, `Vec::splice` и `Galley::concat` по строкам (клоны `Arc`).
//!
//! Объединённый `LayoutJob` — только носитель текста с одной секцией: цвета
//! живут в дочерних `Galley` строк, а `Galley::concat` читает из job лишь
//! текст и параметры переноса. Секции строк в него не копируются.

use crate::{Language, LineState, SemanticSpan, SyntaxColors, lang::tokenize_line};
use egui::{
    Color32, FontId, Galley, TextFormat, Ui,
    text::{LayoutJob, LayoutSection},
};
use std::sync::Arc;

/// Одна логическая строка (без `\n`).
struct Line {
    /// Длина в байтах без `\n`.
    len: usize,
    input: LineState,
    output: LineState,
    invalid: usize,
    /// Хэш перекрашивающих диапазонов хоста в строке (0 — их нет).
    span_hash: u64,
    /// Задание, ещё не отправленное в раскладку (свежеразобранная строка).
    pending: Option<LayoutJob>,
    /// Раскладка; её `job` — единственная копия текста строки.
    galley: Option<Arc<Galley>>,
}

#[derive(Default)]
pub(crate) struct HighlightCache {
    /// Носитель полного текста; сравнение с новым текстом — по байтам.
    job: Arc<LayoutJob>,
    lines: Vec<Line>,
    /// Смещение начала каждой строки в `job.text`.
    starts: Vec<usize>,
    language: Option<Language>,
    colors: Option<SyntaxColors>,
    font: Option<FontId>,
    galley: Option<Arc<Galley>>,
    probe: Option<Arc<Galley>>,
    width: f32,
    ppp: f32,
    /// Ревизия слоя диапазонов хоста, по которой раскрашены строки.
    spans_rev: u64,
    pub invalid_tokens: usize,
    pub builds: u64,
}

impl HighlightCache {
    /// Входное состояние лексера строки `line` по последней раскладке.
    pub fn line_input(&self, line: usize) -> Option<LineState> {
        self.lines.get(line).map(|l| l.input)
    }

    pub fn invalidate(&mut self) {
        self.language = None;
    }

    /// Освободить раскладку и копию текста (переход в путь `Virtual`);
    /// счётчик сборок сохраняется. Следующий кадр TextEdit разберёт документ
    /// заново.
    pub fn release(&mut self) {
        *self = Self {
            builds: self.builds,
            ..Self::default()
        };
    }

    pub fn layout(
        &mut self,
        ui: &Ui,
        text: &str,
        language: &Language,
        colors: &SyntaxColors,
        font: &FontId,
        width: f32,
        spans: &[SemanticSpan],
        spans_rev: u64,
    ) -> Arc<Galley> {
        let fonts_changed = self.fonts_changed(ui, font);
        let appearance_changed = self.language.as_ref() != Some(language)
            || self.colors.as_ref() != Some(colors)
            || self.font.as_ref() != Some(font);
        // Текст может измениться внутри кадра между вызовами layouter (его
        // правит сам TextEdit), поэтому ревизия документа здесь ещё не
        // обновлена. Сравнение длины и memcmp мегабайта — единицы микросекунд.
        let text_changed = appearance_changed || self.job.text != text;
        if text_changed {
            // Паника пользовательского лексера посреди обновления не должна
            // оставить рассогласованный кеш: до успеха язык «неизвестен», и
            // следующий кадр разберёт документ заново.
            self.language = None;
            if appearance_changed {
                self.rebuild(text, language, colors, font, spans);
            } else {
                self.update(text, language, colors, font, spans);
            }
            self.invalid_tokens = self.lines.iter().map(|line| line.invalid).sum();
            self.language = Some(language.clone());
            self.colors = Some(colors.clone());
            self.font = Some(font.clone());
            self.builds = self.builds.wrapping_add(1);
        }
        // Слой хоста сменился: перекрашиваются только строки, у которых
        // изменился хэш их диапазонов (лексер заново не нужен — состояние
        // строки от диапазонов не зависит).
        if self.spans_rev != spans_rev {
            self.resync_spans(text, language, colors, font, spans);
            self.spans_rev = spans_rev;
        }
        let ppp = ui.pixels_per_point();
        let relayout =
            fonts_changed || appearance_changed || self.width != width || self.ppp != ppp;
        if text_changed || relayout {
            self.galley = None;
        }
        self.width = width;
        self.ppp = ppp;
        if self.galley.is_none() {
            if text_changed {
                self.job = Arc::new(carrier(text, colors, font, width));
            } else if self.job.wrap.max_width != width {
                let mut job = (*self.job).clone();
                job.wrap.max_width = width;
                self.job = Arc::new(job);
            }
            self.layout_lines(ui, width, relayout);
            let children: Vec<_> = self
                .lines
                .iter()
                .filter_map(|line| line.galley.clone())
                .collect();
            self.galley = Some(Arc::new(Galley::concat(self.job.clone(), &children, ppp)));
        }
        self.galley
            .as_ref()
            .expect("раскладка подготовлена")
            .clone()
    }

    /// Маленький запрос сохраняется в штатном кеше egui каждый кадр.
    /// Fonts::begin_pass/set_fonts очищают этот кеш при смене атласа,
    /// TextOptions или определений шрифтов. Новая Arc probe означает,
    /// что все сохранённые UV/метрики нужно получить заново. Старую Arc
    /// держим до сравнения: повторное использование адреса исключено.
    fn fonts_changed(&mut self, ui: &Ui, font: &FontId) -> bool {
        let probe = ui.fonts_mut(|fonts| {
            fonts.layout_no_wrap("|".into(), font.clone(), Color32::PLACEHOLDER)
        });
        let changed = self
            .probe
            .as_ref()
            .is_none_or(|previous| !Arc::ptr_eq(previous, &probe));
        self.probe = Some(probe);
        changed
    }

    /// Разобрать документ целиком (первый раз, смена языка, цветов, шрифта).
    fn rebuild(
        &mut self,
        text: &str,
        language: &Language,
        colors: &SyntaxColors,
        font: &FontId,
        spans: &[SemanticSpan],
    ) {
        self.lines.clear();
        let mut state = LineState::Code;
        let mut start = 0;
        // split сохраняет последнюю пустую строку и не включает '\n'
        // в child galley. Galley::concat восстанавливает разделители.
        for line in text.split('\n') {
            let line_spans = LineSpans::new(spans, start, line.len());
            let entry = prepare_line(line, state, language, colors, font, line_spans);
            state = entry.output;
            start += line.len() + 1;
            self.lines.push(entry);
        }
        self.index_starts();
    }

    /// Применить изменение текста при неизменных языке, цветах и шрифте.
    fn update(
        &mut self,
        text: &str,
        language: &Language,
        colors: &SyntaxColors,
        font: &FontId,
        spans: &[SemanticSpan],
    ) {
        let old = self.job.clone();
        let (old, new) = (old.text.as_bytes(), text.as_bytes());
        let prefix = common_prefix(old, new);
        let suffix = common_suffix(old, new, old.len().min(new.len()) - prefix);
        // Окно изменённых строк: от начала строки с первым отличием до конца
        // строки, в которой начинается общий суффикс. Для суффикса `\n`
        // одинаков в старом и новом тексте.
        let window_start = new[..prefix]
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |i| i + 1);
        let tail = &new[new.len() - suffix..];
        let to_line_end = tail.iter().position(|&b| b == b'\n').unwrap_or(tail.len());
        let new_end = new.len() - suffix + to_line_end;
        let old_end = old.len() - suffix + to_line_end;
        let first = self.starts.partition_point(|&start| start < window_start);
        let last = self.starts.partition_point(|&start| start <= old_end) - 1;
        debug_assert_eq!(self.starts.get(first), Some(&window_start));
        // Совпадающие в конце окна строки сохраняем вместе с токенами.
        let fresh: Vec<&str> = text[window_start..new_end].split('\n').collect();
        let removed = last + 1 - first;
        let mut kept = 0;
        while kept < fresh.len().min(removed) {
            let old_index = last - kept;
            let old_line = &self.job.text[self.starts[old_index]..][..self.lines[old_index].len];
            if old_line != fresh[fresh.len() - 1 - kept] {
                break;
            }
            kept += 1;
        }
        let fresh = &fresh[..fresh.len() - kept];
        let mut state = match first {
            0 => LineState::Code,
            _ => self.lines[first - 1].output,
        };
        let mut at = window_start;
        let entries: Vec<Line> = fresh
            .iter()
            .map(|line| {
                let line_spans = LineSpans::new(spans, at, line.len());
                let entry = prepare_line(line, state, language, colors, font, line_spans);
                state = entry.output;
                at += line.len() + 1;
                entry
            })
            .collect();
        let added = entries.len();
        self.lines.splice(first..last + 1 - kept, entries);
        // Состояние могло измениться и у неизменённых строк за окном:
        // продолжаем, пока входное состояние не совпадёт с кешированным.
        let mut index = first + added;
        let mut start = window_start + fresh.iter().map(|line| line.len() + 1).sum::<usize>();
        while let Some(line) = self.lines.get(index) {
            if line.input == state {
                break;
            }
            let line_spans = LineSpans::new(spans, start, line.len);
            let entry = prepare_line(
                &text[start..][..line.len],
                state,
                language,
                colors,
                font,
                line_spans,
            );
            state = entry.output;
            start += entry.len + 1;
            self.lines[index] = entry;
            index += 1;
        }
        self.index_starts();
    }

    /// Перекрасить строки, у которых изменился хэш диапазонов хоста.
    fn resync_spans(
        &mut self,
        text: &str,
        language: &Language,
        colors: &SyntaxColors,
        font: &FontId,
        spans: &[SemanticSpan],
    ) {
        let mut changed = false;
        for (line, &start) in self.lines.iter_mut().zip(&self.starts) {
            let line_spans = LineSpans::new(spans, start, line.len);
            let hash = line_spans.recolor_hash();
            if hash == line.span_hash {
                continue;
            }
            let (job, _, _) = line_job(
                &text[start..][..line.len],
                line.input,
                language,
                colors,
                font,
                line_spans,
            );
            line.pending = Some(job);
            line.span_hash = hash;
            changed = true;
        }
        if changed {
            self.galley = None;
        }
    }

    fn index_starts(&mut self) {
        self.starts.clear();
        let mut start = 0;
        for line in &self.lines {
            self.starts.push(start);
            start += line.len + 1;
        }
    }

    /// Разложить строки без актуальной раскладки (или все при `relayout`).
    fn layout_lines(&mut self, ui: &Ui, width: f32, relayout: bool) {
        ui.fonts_mut(|fonts| {
            for line in &mut self.lines {
                if line.galley.is_some() && line.pending.is_none() && !relayout {
                    continue;
                }
                let mut job = match (line.pending.take(), &line.galley) {
                    (Some(job), _) => job,
                    (None, Some(galley)) => (*galley.job).clone(),
                    (None, None) => unreachable!("у строки есть задание или раскладка"),
                };
                job.wrap.max_width = width;
                line.galley = Some(fonts.layout_job(job));
            }
        });
    }
}

/// Общий префикс в байтах; сравнение кусками использует memcmp.
pub(crate) fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    const CHUNK: usize = 1024;
    let limit = a.len().min(b.len());
    let mut i = 0;
    while i + CHUNK <= limit && a[i..i + CHUNK] == b[i..i + CHUNK] {
        i += CHUNK;
    }
    while i < limit && a[i] == b[i] {
        i += 1;
    }
    i
}

/// Общий суффикс длиной не более `limit`.
fn common_suffix(a: &[u8], b: &[u8], limit: usize) -> usize {
    const CHUNK: usize = 1024;
    let (a, b) = (&a[a.len() - limit..], &b[b.len() - limit..]);
    let mut i = 0;
    while i + CHUNK <= limit && a[limit - i - CHUNK..limit - i] == b[limit - i - CHUNK..limit - i] {
        i += CHUNK;
    }
    while i < limit && a[limit - 1 - i] == b[limit - 1 - i] {
        i += 1;
    }
    i
}

/// Объединённый job: полный текст и одна секция обычного цвета.
fn carrier(text: &str, colors: &SyntaxColors, font: &FontId, width: f32) -> LayoutJob {
    let mut job = LayoutJob {
        text: text.to_owned(),
        keep_trailing_whitespace: true,
        ..Default::default()
    };
    job.wrap.max_width = width;
    // Даже для пустого текста нужна секция: от неё зависит высота пустой строки.
    job.sections.push(LayoutSection {
        leading_space: 0.0,
        wrap_indent: 0.0,
        byte_range: 0usize.into()..text.len().into(),
        format: TextFormat {
            font_id: font.clone(),
            color: colors.plain,
            ..Default::default()
        },
    });
    job
}

fn prepare_line(
    line: &str,
    state: LineState,
    language: &Language,
    colors: &SyntaxColors,
    font: &FontId,
    spans: LineSpans<'_>,
) -> Line {
    let (job, output, invalid) = line_job(line, state, language, colors, font, spans);
    Line {
        len: line.len(),
        input: state,
        output,
        invalid,
        span_hash: spans.recolor_hash(),
        pending: Some(job),
        galley: None,
    }
}

/// Диапазоны хоста, пересекающие одну строку: срез отсортированного слоя
/// (непересекающиеся, по возрастанию) и байт документа, с которого строка
/// начинается. Рисуются только диапазоны с `kind` — перекраска поверх
/// лексера.
#[derive(Clone, Copy)]
pub(crate) struct LineSpans<'a> {
    spans: &'a [SemanticSpan],
    start: usize,
    len: usize,
}

impl<'a> LineSpans<'a> {
    /// Строка `start..start + len` документа; `all` — весь слой.
    pub fn new(all: &'a [SemanticSpan], start: usize, len: usize) -> Self {
        if all.is_empty() {
            return Self {
                spans: all,
                start,
                len,
            };
        }
        let first = all.partition_point(|s| s.range.end <= start);
        let last = all.partition_point(|s| s.range.start < start + len);
        Self {
            spans: &all[first..last.max(first)],
            start,
            len,
        }
    }

    /// Перекрашивающие диапазоны в координатах строки, по возрастанию.
    fn recolors(&self) -> impl Iterator<Item = (std::ops::Range<usize>, crate::TokenKind)> {
        self.spans.iter().filter_map(|span| {
            let kind = span.kind?;
            let a = span.range.start.saturating_sub(self.start);
            let b = span.range.end.saturating_sub(self.start).min(self.len);
            (a < b).then_some((a..b, kind))
        })
    }

    /// Перекрашивающие диапазоны, пересекающие `from..to` строки: бинарный
    /// поиск по слою (диапазоны слоя не пересекаются, поэтому концы тоже
    /// возрастают) — токен не перебирает все диапазоны строки (иначе
    /// O(токены × диапазоны) на враждебной длинной строке).
    fn recolors_in(
        &self,
        from: usize,
        to: usize,
    ) -> impl Iterator<Item = (std::ops::Range<usize>, crate::TokenKind)> {
        let (from_abs, to_abs) = (self.start + from, self.start + to);
        let first = self.spans.partition_point(|s| s.range.end <= from_abs);
        self.spans[first..]
            .iter()
            .take_while(move |s| s.range.start < to_abs)
            .filter_map(|span| {
                let kind = span.kind?;
                let a = span.range.start.saturating_sub(self.start);
                let b = span.range.end.saturating_sub(self.start).min(self.len);
                (a < b).then_some((a..b, kind))
            })
    }

    /// Хэш перекрашивающих диапазонов строки; 0 — их нет.
    fn recolor_hash(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let mut any = false;
        for (range, kind) in self.recolors() {
            any = true;
            (range.start, range.end, kind).hash(&mut hasher);
        }
        if any { hasher.finish() | 1 } else { 0 }
    }
}

/// Задание раскладки одной логической строки (без `\n`) с цветами токенов
/// лексера, состояние для следующей строки и число отброшенных токенов.
/// Общее для пути TextEdit (кеш подсветки) и пути `Virtual` (окно строк).
/// `spans` перекрашивают токены по `kind` диапазонов хоста.
pub(crate) fn line_job(
    line: &str,
    state: LineState,
    language: &Language,
    colors: &SyntaxColors,
    font: &FontId,
    spans: LineSpans<'_>,
) -> (LayoutJob, LineState, usize) {
    let (tokens, output) = tokenize_line(line, language, state);
    let mut job = LayoutJob::default();
    let mut invalid = 0;
    let mut end = 0;
    let format = |color| TextFormat {
        font_id: font.clone(),
        color,
        ..Default::default()
    };
    // Текст `from..to` цветом `base`; диапазоны хоста с `kind` перекрашивают
    // свои части. Диапазон не на границе символа (текст успел измениться
    // внутри кадра) пропускается.
    let append = |job: &mut LayoutJob, from: usize, to: usize, base: Color32| {
        if from == to || spans.spans.is_empty() {
            job.append(&line[from..to], 0.0, format(base));
            return;
        }
        let mut at = from;
        for (range, kind) in spans.recolors_in(from, to) {
            let (a, b) = (range.start.max(from), range.end.min(to));
            if a >= b || a < at || !line.is_char_boundary(a) || !line.is_char_boundary(b) {
                continue;
            }
            if a > at {
                job.append(&line[at..a], 0.0, format(base));
            }
            job.append(&line[a..b], 0.0, format(colors.color(kind)));
            at = b;
        }
        if at < to {
            job.append(&line[at..to], 0.0, format(base));
        }
    };
    for token in tokens {
        let Some(stop) = token.start.checked_add(token.len) else {
            invalid += 1;
            continue;
        };
        if token.len == 0
            || token.start < end
            || stop > line.len()
            || !line.is_char_boundary(token.start)
            || !line.is_char_boundary(stop)
        {
            invalid += 1;
            continue;
        }
        if token.start > end {
            append(&mut job, end, token.start, colors.plain);
        }
        append(&mut job, token.start, stop, colors.color(token.kind));
        end = stop;
    }
    if end < line.len() || line.is_empty() {
        append(&mut job, end, line.len(), colors.plain);
    }
    job.keep_trailing_whitespace = true;
    (job, output, invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ревью этапа 12: выборка диапазонов окна токена бинарным поиском даёт
    /// ровно пересекающие его диапазоны (оракул — перебор всех).
    #[test]
    fn recolors_in_matches_filtering_all_recolors() {
        use crate::{SemanticSpan, SymbolId, TokenKind};
        let all = vec![
            SemanticSpan::styled(2..5, TokenKind::Global),
            SemanticSpan::symbol(6..8, SymbolId(1)),
            SemanticSpan::styled(8..9, TokenKind::Local),
            SemanticSpan::styled(12..30, TokenKind::Import),
        ];
        let line = LineSpans::new(&all, 3, 20);
        for from in 0..20 {
            for to in from..=20 {
                let expected: Vec<_> = line
                    .recolors()
                    .filter(|(r, _)| r.start < to && r.end > from)
                    .collect();
                let got: Vec<_> = line
                    .recolors_in(from, to)
                    .filter(|(r, _)| r.start < to && r.end > from)
                    .collect();
                assert_eq!(got, expected, "{from}..{to}");
            }
        }
    }
    use egui::text::CCursor;
    use egui_test_rig::Rig;

    #[test]
    fn concatenated_geometry_matches_native_layout_for_utf8_crlf_wrap_and_empty() {
        for text in [
            "",
            "\n",
            "a\n\n",
            "Привет\r\n世界\n",
            "long line ".repeat(30).as_str(),
        ] {
            for width in [90.0, f32::INFINITY] {
                let rig = Rig::new([500.0, 300.0]).warmed_up();
                let mut cache = HighlightCache::default();
                rig.frame(vec![], |ui| {
                    let actual = cache.layout(
                        ui,
                        text,
                        &Language::Rust,
                        &crate::EditorTheme::dark().syntax,
                        &FontId::monospace(14.0),
                        width,
                        &[],
                        0,
                    );
                    let expected = ui.fonts_mut(|f| f.layout_job((*actual.job).clone()));
                    assert_eq!(actual.rows.len(), expected.rows.len());
                    assert_eq!(actual.text(), text);
                    assert_eq!(actual.rect, expected.rect);
                    for i in 0..=text.chars().count() {
                        assert_eq!(
                            actual.pos_from_cursor(CCursor::new(i)),
                            expected.pos_from_cursor(CCursor::new(i)),
                            "cursor {i} in {text:?}"
                        );
                    }
                });
            }
        }
    }

    #[test]
    fn cached_geometry_invalidates_on_fonts_scale_options_and_context_switch() {
        let mut cache = HighlightCache::default();
        let rig = Rig::new([500.0, 300.0]).warmed_up();
        let colors = crate::EditorTheme::dark().syntax;
        let font = FontId::monospace(14.0);
        let mut previous = None;
        rig.frame(vec![], |ui| {
            previous = Some(cache.layout(
                ui,
                "iiiiiii\nMMM",
                &Language::Rust,
                &colors,
                &font,
                100.0,
                &[],
                0,
            ));
        });
        let original = previous.take().unwrap();
        rig.frame(vec![], |ui| {
            assert!(Arc::ptr_eq(
                &original,
                &cache.layout(
                    ui,
                    "iiiiiii\nMMM",
                    &Language::Rust,
                    &colors,
                    &font,
                    100.0,
                    &[],
                    0
                )
            ));
        });
        let mut defs = egui::FontDefinitions::default();
        let proportional = defs.families[&egui::FontFamily::Proportional].clone();
        defs.families
            .insert(egui::FontFamily::Monospace, proportional);
        rig.ctx().set_fonts(defs);
        rig.frame(vec![], |ui| {
            let actual = cache.layout(
                ui,
                "iiiiiii\nMMM",
                &Language::Rust,
                &colors,
                &font,
                100.0,
                &[],
                0,
            );
            assert!(!Arc::ptr_eq(&original, &actual));
            let expected = ui.fonts_mut(|f| f.layout_job((*actual.job).clone()));
            assert_eq!(actual.rect, expected.rect);
            previous = Some(actual);
        });
        let before_scale = previous.take().unwrap();
        rig.ctx().set_zoom_factor(1.5);
        rig.frame(vec![], |ui| {
            assert!(!Arc::ptr_eq(
                &before_scale,
                &cache.layout(
                    ui,
                    "iiiiiii\nMMM",
                    &Language::Rust,
                    &colors,
                    &font,
                    100.0,
                    &[],
                    0
                )
            ));
        });
        let before_options = cache.galley.as_ref().unwrap().clone();
        rig.ctx().all_styles_mut(|style| {
            style.visuals.text_options.font_hinting = !style.visuals.text_options.font_hinting;
        });
        rig.frame(vec![], |ui| {
            let actual = cache.layout(
                ui,
                "iiiiiii\nMMM",
                &Language::Rust,
                &colors,
                &font,
                100.0,
                &[],
                0,
            );
            assert!(!Arc::ptr_eq(&before_options, &actual));
            let expected = ui.fonts_mut(|f| f.layout_job((*actual.job).clone()));
            assert_eq!(actual.rect, expected.rect);
        });
        let other = Rig::new([500.0, 300.0]).warmed_up();
        other.frame(vec![], |ui| {
            let actual = cache.layout(
                ui,
                "iiiiiii\nMMM",
                &Language::Rust,
                &colors,
                &font,
                100.0,
                &[],
                0,
            );
            let expected = ui.fonts_mut(|f| f.layout_job((*actual.job).clone()));
            assert_eq!(actual.rect, expected.rect);
        });
    }

    fn assert_same_cache(got: &HighlightCache, want: &HighlightCache, context: &str) {
        assert_eq!(got.lines.len(), want.lines.len(), "{context}");
        assert_eq!(got.invalid_tokens, want.invalid_tokens, "{context}");
        for (index, (g, w)) in got.lines.iter().zip(&want.lines).enumerate() {
            assert_eq!(g.input, w.input, "{context}: line {index} input");
            assert_eq!(g.output, w.output, "{context}: line {index} output");
            assert_eq!(g.invalid, w.invalid, "{context}: line {index} invalid");
            let (gj, wj) = (
                &g.galley.as_ref().unwrap().job,
                &w.galley.as_ref().unwrap().job,
            );
            assert_eq!(gj.text, wj.text, "{context}: line {index} text");
            let colors = |job: &LayoutJob| {
                job.sections
                    .iter()
                    .map(|s| (s.byte_range.clone(), s.format.color))
                    .collect::<Vec<_>>()
            };
            assert_eq!(colors(gj), colors(wj), "{context}: line {index} sections");
        }
        let (g, w) = (got.galley.as_ref().unwrap(), want.galley.as_ref().unwrap());
        assert_eq!(g.text(), w.text(), "{context}");
        assert_eq!(g.rows.len(), w.rows.len(), "{context}");
        assert_eq!(g.rect, w.rect, "{context}");
    }

    #[test]
    fn incremental_updates_match_a_fresh_build_for_random_edits() {
        let rig = Rig::new([500.0, 300.0]).warmed_up();
        let colors = crate::EditorTheme::dark().syntax;
        let font = FontId::monospace(14.0);
        let mut text = String::from(
            "fn main() {\n    /* a\n b */ let s = r#\"x\ny\"#;\n// Привет\n}\n\"tail\"",
        );
        let pieces = [
            "\n", "/*", "*/", "r#\"", "\"#", "\"", "x", "Ж", "// ", " ", "}", "\r\n", "é", "",
            "ж\n\n",
        ];
        let mut seed = 0x2545_F491_4F6C_DD1D_u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut incremental = HighlightCache::default();
        for step in 0..400 {
            let boundary = |text: &str, mut at: usize| {
                while !text.is_char_boundary(at) {
                    at -= 1;
                }
                at
            };
            let start = boundary(&text, next() as usize % (text.len() + 1));
            let end = boundary(&text, (start + next() as usize % 7).min(text.len()));
            let piece = pieces[next() as usize % pieces.len()];
            text.replace_range(start..end, piece);
            let width = if step % 5 == 0 { 90.0 } else { f32::INFINITY };
            rig.frame(vec![], |ui| {
                let got =
                    incremental.layout(ui, &text, &Language::Rust, &colors, &font, width, &[], 0);
                let mut fresh = HighlightCache::default();
                fresh.layout(ui, &text, &Language::Rust, &colors, &font, width, &[], 0);
                assert_same_cache(&incremental, &fresh, &format!("step {step}: {text:?}"));
                assert_eq!(got.text(), text);
            });
        }
    }

    fn color_of(line: &Line, word: &str) -> Option<Color32> {
        let job = &line.galley.as_ref().unwrap().job;
        job.sections
            .iter()
            .find(|s| job.text[s.byte_range.start.0..s.byte_range.end.0].contains(word))
            .map(|s| s.format.color)
    }

    #[test]
    fn host_spans_recolor_only_lines_whose_span_hash_changed() {
        use crate::TokenKind;
        let rig = Rig::new([500.0, 300.0]).warmed_up();
        let colors = crate::EditorTheme::dark().syntax;
        let font = FontId::monospace(14.0);
        let text = "int a;
int b;
int c;
int d;";
        let mut cache = HighlightCache::default();
        let layout = |cache: &mut HighlightCache, spans: &[SemanticSpan], rev: u64| {
            rig.frame(vec![], |ui| {
                cache.layout(
                    ui,
                    text,
                    &Language::C,
                    &colors,
                    &font,
                    f32::INFINITY,
                    spans,
                    rev,
                );
            });
        };
        let a = text.find('a').unwrap();
        let b = text.find('b').unwrap();
        let first = [SemanticSpan::styled(a..a + 1, TokenKind::Global)];
        layout(&mut cache, &first, 1);
        assert_eq!(color_of(&cache.lines[0], "a"), Some(colors.global));
        assert_eq!(color_of(&cache.lines[1], "b"), Some(colors.plain));
        let keep: Vec<_> = (0..4)
            .map(|i| cache.lines[i].galley.clone().unwrap())
            .collect();
        // Добавлен диапазон во второй строке: перекладывается только она.
        let second = [
            first[0].clone(),
            SemanticSpan::styled(b..b + 1, TokenKind::Local),
        ];
        layout(&mut cache, &second, 2);
        assert_eq!(color_of(&cache.lines[1], "b"), Some(colors.local));
        let same = |cache: &HighlightCache, i: usize| {
            Arc::ptr_eq(&keep[i], cache.lines[i].galley.as_ref().unwrap())
        };
        assert!(same(&cache, 0) && !same(&cache, 1) && same(&cache, 2) && same(&cache, 3));
        assert_eq!(cache.builds, 1, "текст и лексер не трогались");
        // Тот же слой с новой ревизией ничего не перекладывает.
        let before = cache.galley.clone().unwrap();
        layout(&mut cache, &second, 3);
        assert!(Arc::ptr_eq(&before, cache.galley.as_ref().unwrap()));
        // Слой убран: перекрашенные строки возвращаются к лексеру.
        layout(&mut cache, &[], 4);
        assert_eq!(color_of(&cache.lines[0], "a"), Some(colors.plain));
        assert_eq!(color_of(&cache.lines[1], "b"), Some(colors.plain));
        assert!(
            same(&cache, 2) && same(&cache, 3),
            "нетронутые строки сохранены"
        );
    }

    struct Counting(std::sync::atomic::AtomicUsize);
    impl crate::SyntaxDefinition for Counting {
        fn name(&self) -> &str {
            "Counting"
        }
        fn tokenize_line(
            &self,
            line: &str,
            state: LineState,
        ) -> (Vec<crate::token::Token>, LineState) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            (
                vec![crate::token::Token {
                    start: 0,
                    len: line.len(),
                    kind: crate::token::TokenKind::Identifier,
                }],
                state,
            )
        }
    }

    #[test]
    fn single_edit_in_a_long_document_touches_one_line_and_keeps_one_merged_section() {
        let syntax = Arc::new(Counting(Default::default()));
        let language = Language::Custom(syntax.clone());
        let mut text = "let value = 1; // Привет\n".repeat(5_000);
        let rig = Rig::new([500.0, 300.0]).warmed_up();
        let colors = crate::EditorTheme::dark().syntax;
        let font = FontId::monospace(14.0);
        let mut cache = HighlightCache::default();
        let tokenized = || syntax.0.load(std::sync::atomic::Ordering::Relaxed);
        let mut first = None;
        rig.frame(vec![], |ui| {
            first = Some(cache.layout(ui, &text, &language, &colors, &font, f32::INFINITY, &[], 0));
        });
        assert_eq!(tokenized(), 5_001);
        // Объединённый job — носитель текста: секции не копируются построчно.
        assert_eq!(first.unwrap().job.sections.len(), 1);
        let untouched = cache.lines[10].galley.clone().unwrap();
        let at = text.len() / 2;
        text.insert(at, 'x');
        rig.frame(vec![], |ui| {
            let galley = cache.layout(ui, &text, &language, &colors, &font, f32::INFINITY, &[], 0);
            assert_eq!(galley.job.sections.len(), 1);
            assert_eq!(galley.text(), text);
        });
        assert_eq!(tokenized(), 5_002, "ровно одна изменённая строка");
        assert!(Arc::ptr_eq(
            &untouched,
            cache.lines[10].galley.as_ref().unwrap()
        ));
        assert_eq!(cache.builds, 2);
    }
}
