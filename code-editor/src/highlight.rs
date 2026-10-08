//! Инкрементальный кеш строк, готовой раскладки и проверка внешних токенов.

use crate::{Language, LineState, SyntaxColors, lang::tokenize_line};
use egui::{Color32, FontId, Galley, TextFormat, Ui, text::LayoutJob};
use std::sync::Arc;

struct Line {
    prepared: bool,
    input: LineState,
    output: LineState,
    job: LayoutJob,
    galley: Option<Arc<Galley>>,
    invalid: usize,
}

#[derive(Default)]
pub(crate) struct HighlightCache {
    job: Arc<LayoutJob>,
    lines: Vec<Line>,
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
        // Маленький запрос сохраняется в штатном кеше egui каждый кадр.
        // Fonts::begin_pass/set_fonts очищают этот кеш при смене атласа,
        // TextOptions или определений шрифтов. Новая Arc probe означает,
        // что все сохранённые UV/метрики нужно получить заново. Старую Arc
        // держим до сравнения: повторное использование адреса исключено.
        let probe = ui.fonts_mut(|fonts| {
            fonts.layout_no_wrap("|".into(), font.clone(), Color32::PLACEHOLDER)
        });
        let fonts_changed = self
            .probe
            .as_ref()
            .is_none_or(|previous| !Arc::ptr_eq(previous, &probe));
        self.probe = Some(probe);
        let appearance_changed = self.language.as_ref() != Some(language)
            || self.colors.as_ref() != Some(colors)
            || self.font.as_ref() != Some(font);
        if appearance_changed || self.job.text != text {
            if !appearance_changed {
                self.align_lines(text);
            }
            let mut full = LayoutJob::default();
            full.text = text.to_owned();
            full.keep_trailing_whitespace = true;
            full.wrap.max_width = width;
            let mut state = LineState::Code;
            let mut count = 0;
            let mut offset = 0;
            self.invalid_tokens = 0;
            // split сохраняет последнюю пустую строку и не включает '\n'
            // в child galley. Galley::concat восстанавливает разделители.
            for (index, line) in text.split('\n').enumerate() {
                let reusable = !appearance_changed
                    && self.lines.get(index).is_some_and(|entry| {
                        entry.prepared && entry.input == state && entry.job.text == line
                    });
                if !reusable {
                    let entry = prepare_line(line, state, language, colors, font);
                    if index < self.lines.len() {
                        self.lines[index] = entry;
                    } else {
                        self.lines.push(entry);
                    }
                }
                let entry = &self.lines[index];
                state = entry.output;
                self.invalid_tokens += entry.invalid;
                for section in &entry.job.sections {
                    let mut section = section.clone();
                    section.byte_range.start += offset;
                    section.byte_range.end += offset;
                    full.sections.push(section);
                }
                if offset + line.len() < text.len() {
                    // Разделитель тоже входит в LayoutJob: его секции
                    // обязаны покрывать весь текст без промежутков.
                    full.sections.push(egui::text::LayoutSection {
                        leading_space: 0.0,
                        byte_range: (offset + line.len()).into()..(offset + line.len() + 1).into(),
                        format: TextFormat {
                            font_id: font.clone(),
                            color: colors.plain,
                            ..Default::default()
                        },
                    });
                }
                offset += line.len() + 1;
                count += 1;
            }
            self.lines.truncate(count);
            self.job = Arc::new(full);
            self.language = Some(language.clone());
            self.colors = Some(colors.clone());
            self.font = Some(font.clone());
            self.galley = None;
            self.builds = self.builds.wrapping_add(1);
        }
        let geometry_changed = self.width != width || self.ppp != ui.pixels_per_point();
        if fonts_changed || geometry_changed {
            for line in &mut self.lines {
                line.galley = None;
            }
            self.galley = None;
        }
        self.width = width;
        self.ppp = ui.pixels_per_point();
        if self.galley.is_none() {
            Arc::make_mut(&mut self.job).wrap.max_width = width;
            let children: Vec<_> = self
                .lines
                .iter_mut()
                .map(|line| {
                    line.galley
                        .get_or_insert_with(|| {
                            let mut job = line.job.clone();
                            job.wrap.max_width = width;
                            ui.fonts_mut(|fonts| fonts.layout_job(job))
                        })
                        .clone()
                })
                .collect();
            self.galley = Some(Arc::new(Galley::concat(
                self.job.clone(),
                &children,
                self.ppp,
            )));
        }
        self.galley
            .as_ref()
            .expect("раскладка подготовлена")
            .clone()
    }

    fn align_lines(&mut self, text: &str) {
        let count = text.bytes().filter(|&b| b == b'\n').count() + 1;
        if count == self.lines.len() {
            return;
        }
        let lines: Vec<_> = text.split('\n').collect();
        let mut prefix = 0;
        while prefix < count.min(self.lines.len()) && lines[prefix] == self.lines[prefix].job.text {
            prefix += 1;
        }
        let mut suffix = 0;
        while suffix < count - prefix
            && suffix < self.lines.len() - prefix
            && lines[count - 1 - suffix] == self.lines[self.lines.len() - 1 - suffix].job.text
        {
            suffix += 1;
        }
        let end = self.lines.len() - suffix;
        // Сдвигаем кеш неизменённого хвоста вместе со строками, а не теряем
        // все его токены/раскладки при Enter в начале большого документа.
        self.lines.splice(
            prefix..end,
            (0..count - prefix - suffix).map(|_| Line {
                prepared: false,
                input: LineState::Code,
                output: LineState::Code,
                job: LayoutJob::default(),
                galley: None,
                invalid: 0,
            }),
        );
    }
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
        prepared: true,
        input: state,
        output,
        job,
        galley: None,
        invalid,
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
}
