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

use crate::{Language, LineState, SyntaxColors, lang::tokenize_line};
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
    pub invalid_tokens: usize,
    pub builds: u64,
}

impl HighlightCache {
    pub fn invalidate(&mut self) {
        self.language = None;
    }

    pub fn layout(
        &mut self,
        ui: &Ui,
        text: &str,
        language: &Language,
        colors: &SyntaxColors,
        font: &FontId,
        width: f32,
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
                self.rebuild(text, language, colors, font);
            } else {
                self.update(text, language, colors, font);
            }
            self.invalid_tokens = self.lines.iter().map(|line| line.invalid).sum();
            self.language = Some(language.clone());
            self.colors = Some(colors.clone());
            self.font = Some(font.clone());
            self.builds = self.builds.wrapping_add(1);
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
    fn rebuild(&mut self, text: &str, language: &Language, colors: &SyntaxColors, font: &FontId) {
        self.lines.clear();
        let mut state = LineState::Code;
        // split сохраняет последнюю пустую строку и не включает '\n'
        // в child galley. Galley::concat восстанавливает разделители.
        for line in text.split('\n') {
            let entry = prepare_line(line, state, language, colors, font);
            state = entry.output;
            self.lines.push(entry);
        }
        self.index_starts();
    }

    /// Применить изменение текста при неизменных языке, цветах и шрифте.
    fn update(&mut self, text: &str, language: &Language, colors: &SyntaxColors, font: &FontId) {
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
        let entries: Vec<Line> = fresh
            .iter()
            .map(|line| {
                let entry = prepare_line(line, state, language, colors, font);
                state = entry.output;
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
            let entry = prepare_line(&text[start..][..line.len], state, language, colors, font);
            state = entry.output;
            start += entry.len + 1;
            self.lines[index] = entry;
            index += 1;
        }
        self.index_starts();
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
fn common_prefix(a: &[u8], b: &[u8]) -> usize {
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
) -> Line {
    let (tokens, output) = tokenize_line(line, language, state);
    let mut job = LayoutJob::default();
    let mut invalid = 0;
    let mut end = 0;
    let format = |color| TextFormat {
        font_id: font.clone(),
        color,
        ..Default::default()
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
            job.append(&line[end..token.start], 0.0, format(colors.plain));
        }
        job.append(
            &line[token.start..stop],
            0.0,
            format(colors.color(token.kind)),
        );
        end = stop;
    }
    if end < line.len() || line.is_empty() {
        job.append(&line[end..], 0.0, format(colors.plain));
    }
    job.keep_trailing_whitespace = true;
    Line {
        len: line.len(),
        input: state,
        output,
        invalid,
        pending: Some(job),
        galley: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            previous =
                Some(cache.layout(ui, "iiiiiii\nMMM", &Language::Rust, &colors, &font, 100.0));
        });
        let original = previous.take().unwrap();
        rig.frame(vec![], |ui| {
            assert!(Arc::ptr_eq(
                &original,
                &cache.layout(ui, "iiiiiii\nMMM", &Language::Rust, &colors, &font, 100.0)
            ));
        });
        let mut defs = egui::FontDefinitions::default();
        let proportional = defs.families[&egui::FontFamily::Proportional].clone();
        defs.families
            .insert(egui::FontFamily::Monospace, proportional);
        rig.ctx().set_fonts(defs);
        rig.frame(vec![], |ui| {
            let actual = cache.layout(ui, "iiiiiii\nMMM", &Language::Rust, &colors, &font, 100.0);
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
                &cache.layout(ui, "iiiiiii\nMMM", &Language::Rust, &colors, &font, 100.0)
            ));
        });
        let before_options = cache.galley.as_ref().unwrap().clone();
        rig.ctx().all_styles_mut(|style| {
            style.visuals.text_options.font_hinting = !style.visuals.text_options.font_hinting;
        });
        rig.frame(vec![], |ui| {
            let actual = cache.layout(ui, "iiiiiii\nMMM", &Language::Rust, &colors, &font, 100.0);
            assert!(!Arc::ptr_eq(&before_options, &actual));
            let expected = ui.fonts_mut(|f| f.layout_job((*actual.job).clone()));
            assert_eq!(actual.rect, expected.rect);
        });
        let other = Rig::new([500.0, 300.0]).warmed_up();
        other.frame(vec![], |ui| {
            let actual = cache.layout(ui, "iiiiiii\nMMM", &Language::Rust, &colors, &font, 100.0);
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
                let got = incremental.layout(ui, &text, &Language::Rust, &colors, &font, width);
                let mut fresh = HighlightCache::default();
                fresh.layout(ui, &text, &Language::Rust, &colors, &font, width);
                assert_same_cache(&incremental, &fresh, &format!("step {step}: {text:?}"));
                assert_eq!(got.text(), text);
            });
        }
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
            first = Some(cache.layout(ui, &text, &language, &colors, &font, f32::INFINITY));
        });
        assert_eq!(tokenized(), 5_001);
        // Объединённый job — носитель текста: секции не копируются построчно.
        assert_eq!(first.unwrap().job.sections.len(), 1);
        let untouched = cache.lines[10].galley.clone().unwrap();
        let at = text.len() / 2;
        text.insert(at, 'x');
        rig.frame(vec![], |ui| {
            let galley = cache.layout(ui, &text, &language, &colors, &font, f32::INFINITY);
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
