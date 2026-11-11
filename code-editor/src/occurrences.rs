//! Подсветка вхождений ([`crate::EditorConfig::highlight_occurrences`]).
//!
//! Ключ — символ хоста ([`crate::SymbolId`]) или слово идентификатора под
//! указателем, а если там ничего нет — под кареткой (только в фокусе и без
//! выделения: ключ из выделения не берётся). Вхождения ищутся только в видимых
//! строках снимка геометрии: для символа — по слою диапазонов, для слова —
//! регистрозависимым поиском целых слов (`alnum | _`, как «слово целиком»
//! поиска) по тексту видимых строк. Слово становится ключом, если лексер не
//! закрасил его особым классом (встроенные лексеры не выдают токенов для
//! обычных идентификаторов) или закрасил идентификаторным классом (функция,
//! тип, метка и т. п.); ключевое слово, строка, комментарий, число — нет.
//! Сравнение само по тексту не различает код, комментарий и строку.
//! Результат кешируется по (ключ, ревизия документа, ревизия слоя, видимые
//! строки): прокрутка внутри тех же строк и покой над тем же словом ничего не
//! пересчитывают. Без ключа и при выключенной опции — ни одной операции.

use crate::{CodeEditor, EditorGeometry, Language, SymbolId, TokenKind, lang::tokenize_line};
use egui::{Pos2, Shape, Ui};
use std::ops::Range;

/// Предел числа вхождений, рисуемых за кадр: на враждебной длинной строке
/// каждый прямоугольник стоит O(строка).
const MAX_DRAWN: usize = 2048;

/// Слово — буквы, цифры и `_` (как «слово целиком» поиска).
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Классы токенов, у которых слово — идентификатор.
fn is_identifier_kind(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Identifier
            | TokenKind::Function
            | TokenKind::TypeName
            | TokenKind::Label
            | TokenKind::Import
            | TokenKind::Global
            | TokenKind::Local
            | TokenKind::Param
            | TokenKind::MacroCall
    )
}

/// Кандидат в ключи: символ хоста или диапазон слова в документе.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Candidate {
    Symbol(SymbolId),
    Word(Range<usize>),
}

/// Ключ вхождений, как он хранится в кеше.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Key {
    Symbol(SymbolId),
    Word(String),
}

/// Кеш подсветки между кадрами.
#[derive(Default)]
pub(crate) struct Occurrences {
    key: Option<Key>,
    revision: u64,
    spans_rev: u64,
    lines: Range<usize>,
    ranges: Vec<Range<usize>>,
    /// Проверка слова лексером: (ревизия, язык, слово, идентификатор ли).
    probe: Option<(u64, Language, Range<usize>, bool)>,
}

impl Occurrences {
    fn forget(&mut self) {
        self.key = None;
        self.ranges.clear();
    }
}

/// Слово, содержащее символ `at` (начало символа) или, если там не слово,
/// стоящее сразу до `at`; границы — по символам, `O(длина слова)`.
fn word_around(text: &str, at: usize) -> Option<Range<usize>> {
    let at = at.min(text.len());
    let on = text[at..].chars().next().filter(|&c| is_word(c));
    let before = text[..at].chars().next_back().filter(|&c| is_word(c));
    if on.is_none() && before.is_none() {
        return None;
    }
    let start = at
        - text[..at]
            .chars()
            .rev()
            .take_while(|&c| is_word(c))
            .map(char::len_utf8)
            .sum::<usize>();
    let end = at
        + text[at..]
            .chars()
            .take_while(|&c| is_word(c))
            .map(char::len_utf8)
            .sum::<usize>();
    Some(start..end)
}

/// Целые вхождения `word` в строках снимка геометрии.
fn find_words(text: &str, geometry: &EditorGeometry, word: &str, out: &mut Vec<Range<usize>>) {
    for line in &geometry.lines {
        let content = &text[line.start..line.content_end];
        for (at, _) in content.match_indices(word) {
            let end = at + word.len();
            let before = content[..at].chars().next_back();
            let after = content[end..].chars().next();
            if before.is_some_and(is_word) || after.is_some_and(is_word) {
                continue;
            }
            out.push(line.start + at..line.start + end);
            if out.len() >= MAX_DRAWN {
                return;
            }
        }
    }
}

impl CodeEditor {
    /// Подложки вхождений кадра; `focused` — редактор в фокусе (ключ по
    /// каретке — только тогда).
    pub(crate) fn occurrence_shapes(&mut self, ui: &Ui, focused: bool, out: &mut Vec<Shape>) {
        if !self.config.highlight_occurrences {
            self.occurrences.forget();
            return;
        }
        let Some(candidate) = self.occurrence_candidate(ui, focused) else {
            self.occurrences.forget();
            return;
        };
        let visible = self.geometry.visible_lines();
        if visible.is_empty() {
            return;
        }
        let same_key = match (&self.occurrences.key, &candidate) {
            (Some(Key::Symbol(a)), Candidate::Symbol(b)) => a == b,
            (Some(Key::Word(a)), Candidate::Word(range)) => *a == self.text[range.clone()],
            _ => false,
        };
        let fresh = same_key
            && self.occurrences.revision == self.revision
            && self.occurrences.spans_rev == self.spans_rev
            && self.occurrences.lines == visible;
        if !fresh {
            let mut ranges = std::mem::take(&mut self.occurrences.ranges);
            ranges.clear();
            let key = match candidate {
                Candidate::Symbol(id) => {
                    self.collect_symbol(id, &mut ranges);
                    Key::Symbol(id)
                }
                Candidate::Word(range) => {
                    let word = self.text[range].to_owned();
                    find_words(&self.text, &self.geometry, &word, &mut ranges);
                    Key::Word(word)
                }
            };
            self.occurrences = Occurrences {
                key: Some(key),
                revision: self.revision,
                spans_rev: self.spans_rev,
                lines: visible,
                ranges,
                probe: self.occurrences.probe.take(),
            };
        }
        let mut rects = Vec::new();
        for range in &self.occurrences.ranges {
            self.geometry.range_rects(range.clone(), &mut rects);
            out.extend(
                rects
                    .iter()
                    .map(|&rect| Shape::rect_filled(rect, 0, self.theme.occurrence)),
            );
        }
    }

    /// Диапазоны слоя с символом `id` в видимых строках.
    fn collect_symbol(&self, id: SymbolId, out: &mut Vec<Range<usize>>) {
        let (Some(first), Some(last)) = (self.geometry.lines.first(), self.geometry.lines.last())
        else {
            return;
        };
        let start = self.spans.partition_point(|s| s.range.end <= first.start);
        out.extend(
            self.spans[start..]
                .iter()
                .take_while(|s| s.range.start < last.end)
                .filter(|s| s.symbol == Some(id))
                .map(|s| s.range.clone())
                .take(MAX_DRAWN),
        );
    }

    /// Ключ кадра: указатель приоритетнее каретки.
    fn occurrence_candidate(&mut self, ui: &Ui, focused: bool) -> Option<Candidate> {
        if let Some(candidate) = self.pointer_candidate(ui) {
            return Some(candidate);
        }
        let [a, b] = self.cursor.sorted_cursors();
        if !focused || a.index != b.index {
            return None;
        }
        if let Some((id, _)) = self.symbol_at_cursor() {
            return Some(Candidate::Symbol(id));
        }
        let caret = self.char_byte(self.cursor.primary.index.into());
        let word = word_around(&self.text, caret)?;
        self.is_identifier(&word).then_some(Candidate::Word(word))
    }

    /// Ключ под указателем: символ хоста или слово идентификатора. Слои
    /// поверх (меню, окна) и перетаскивание ключа не дают.
    fn pointer_candidate(&mut self, ui: &Ui) -> Option<Candidate> {
        let clip = self.geometry.text_clip();
        let pos: Pos2 = ui
            .input(|i| i.pointer.latest_pos())
            .filter(|_| ui.ctx().dragged_id().is_none() && ui.rect_contains_pointer(clip))?;
        let offset = self.geometry.char_at(pos)?;
        if let Some(id) = crate::spans::symbol_at(&self.spans, offset) {
            return Some(Candidate::Symbol(id));
        }
        let word = word_around(&self.text, offset).filter(|w| w.contains(&offset))?;
        self.is_identifier(&word).then_some(Candidate::Word(word))
    }

    /// Слово — идентификатор: токена лексера в его начале нет (обычный текст)
    /// или класс токена идентификаторный. Лексер строки запускается один раз
    /// на слово (ответ запоминается).
    fn is_identifier(&mut self, word: &Range<usize>) -> bool {
        if let Some((revision, language, range, answer)) = &self.occurrences.probe
            && *revision == self.revision
            && range == word
            && *language == self.config.language
        {
            return *answer;
        }
        let answer = match self.token_kind_at(word.start) {
            Some(kind) => is_identifier_kind(kind),
            // Токена нет — обычный текст; число без токена словом не считаем.
            None => !self.text[word.start..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit()),
        };
        self.occurrences.probe = Some((
            self.revision,
            self.config.language.clone(),
            word.clone(),
            answer,
        ));
        answer
    }

    /// Класс токена лексера, покрывающего байт `offset`: входное состояние
    /// строки — из кеша подсветки (`TextEdit`) или фронта лексера
    /// (`Virtual`), сама строка лексируется заново.
    fn token_kind_at(&mut self, offset: usize) -> Option<TokenKind> {
        let line = self
            .line_bytes
            .partition_point(|&start| start <= offset)
            .checked_sub(1)?;
        let language = &self.config.language;
        let state = if self.viewer.is_active() {
            self.viewer
                .input_state(line, &self.text, &self.line_bytes, language)
        } else {
            self.cache.line_input(line)?
        };
        let start = self.line_bytes[line];
        let end = self
            .line_bytes
            .get(line + 1)
            .map_or(self.text.len(), |&next| next - 1);
        let (tokens, _) = tokenize_line(&self.text[start..end], language, state);
        let local = offset - start;
        tokens
            .iter()
            .find(|t| t.start <= local && local < t.start.saturating_add(t.len))
            .map(|t| t.kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_around_takes_the_word_on_or_just_before_the_position() {
        let text = "ab_1 + привет;";
        assert_eq!(word_around(text, 0), Some(0..4));
        assert_eq!(word_around(text, 4), Some(0..4), "сразу за словом");
        assert_eq!(word_around(text, 5), None, "пробел между операторами");
        let start = text.find('п').unwrap();
        assert_eq!(word_around(text, start + 2), Some(start..start + 12));
        assert_eq!(word_around("", 0), None);
        assert_eq!(word_around("a", 9), Some(0..1), "за концом — ограничено");
    }
}
