//! Поиск с сохранением исходных UTF-8 координат.

use std::ops::Range;

/// Настройки буквального поиска; регулярные выражения не используются.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchOptions {
    /// Учитывать регистр. Без регистра используется lowercase каждого Unicode scalar,
    /// а не полная Unicode case folding или локализованное сравнение.
    pub case_sensitive: bool,
    /// Совпадение должно быть отдельным словом: соседние символы не
    /// буквы, цифры и не `_`. Отклонённое совпадение не скрывает
    /// перекрывающее его: «a-a» найдётся в «ba-a-a».
    pub whole_word: bool,
}

/// Панель поиска. Диапазоны — байты исходного текста, не нормализованной копии.
#[derive(Clone, Debug)]
pub struct SearchState {
    /// Панель поиска показана.
    pub open: bool,
    /// Показана строка замены.
    pub show_replace: bool,
    /// Искомая строка (буквально, не регулярное выражение).
    pub query: String,
    /// На что заменять.
    pub replacement: String,
    /// Регистр и границы слов.
    pub options: SearchOptions,
    /// Лимит отображаемых результатов (минимум 1). Замена всех не ограничена им.
    pub max_matches: usize,
    pub(crate) matches: Vec<Range<usize>>,
    pub(crate) char_matches: Vec<Range<usize>>,
    pub(crate) truncated: bool,
    pub(crate) current: Option<usize>,
    pub(crate) key: Option<SearchKey>,
    pub(crate) focus_input: bool,
}

/// Для чего посчитан кеш результатов. Длина текста защищает от состояния,
/// перенесённого в другой редактор с тем же `revision`.
#[derive(Clone, Debug)]
pub(crate) struct SearchKey {
    revision: u64,
    len: usize,
    query: String,
    options: SearchOptions,
    limit: usize,
}

impl Default for SearchState {
    fn default() -> Self {
        Self {
            open: false,
            show_replace: false,
            query: String::new(),
            replacement: String::new(),
            options: SearchOptions::default(),
            max_matches: 10_000,
            matches: Vec::new(),
            char_matches: Vec::new(),
            truncated: false,
            current: None,
            key: None,
            focus_input: false,
        }
    }
}

impl SearchState {
    /// Найденные диапазоны в исходном тексте, обновляются при `show`/`refresh_search`.
    #[must_use]
    pub fn matches(&self) -> &[Range<usize>] {
        &self.matches
    }
    /// Есть дополнительные результаты сверх `max_matches`.
    #[must_use]
    pub fn truncated(&self) -> bool {
        self.truncated
    }
    pub(crate) fn refresh(&mut self, text: &str, revision: u64) {
        let limit = self.max_matches.max(1);
        if self.key.as_ref().is_some_and(|key| {
            key.revision == revision
                && key.len == text.len()
                && key.query == self.query
                && key.options == self.options
                && key.limit == limit
        }) {
            return;
        }
        self.matches.clear();
        visit_matches(text, &self.query, self.options, |range| {
            self.matches.push(range);
            self.matches.len() <= limit
        });
        self.truncated = self.matches.len() > limit;
        self.matches.truncate(limit);
        self.char_matches.clear();
        let (mut byte, mut chars) = (0, 0);
        for range in &self.matches {
            chars += text[byte..range.start].chars().count();
            let start = chars;
            chars += text[range.clone()].chars().count();
            self.char_matches.push(start..chars);
            byte = range.end;
        }
        self.current = None;
        self.key = Some(SearchKey {
            revision,
            len: text.len(),
            query: self.query.clone(),
            options: self.options,
            limit,
        });
    }
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn boundaries(text: &str, range: &Range<usize>) -> bool {
    !text[..range.start].chars().next_back().is_some_and(word)
        && !text[range.end..].chars().next().is_some_and(word)
}

/// Запрос, подготовленный под способ сравнения.
enum Query<'a> {
    Exact(&'a str),
    /// ASCII-запрос в ASCII-тексте; хранится в нижнем регистре.
    Ascii(Vec<u8>),
    /// lowercase каждого Unicode scalar запроса.
    Folded(Vec<char>),
}

/// Конец совпадения без учёта регистра, начинающегося в `start` (граница
/// символа). lowercase символов текста сравнивается с `needle` без выделения
/// памяти. Конец обязан попасть на границу исходного символа, а не в середину
/// расширения вроде `İ` → `i\u{307}`.
fn folded_end(text: &str, start: usize, needle: &[char]) -> Option<usize> {
    let mut wanted = needle.iter();
    for (offset, c) in text[start..].char_indices() {
        for lower in c.to_lowercase() {
            if wanted.next() != Some(&lower) {
                return None;
            }
        }
        if wanted.as_slice().is_empty() {
            return Some(start + offset + c.len_utf8());
        }
    }
    None
}

/// Первое совпадение, начинающееся не раньше `from` (граница символа).
fn find_from(text: &str, from: usize, query: &Query) -> Option<Range<usize>> {
    match query {
        Query::Exact(query) => {
            let start = from + text[from..].find(*query)?;
            Some(start..start + query.len())
        }
        Query::Ascii(needle) => {
            let bytes = text.as_bytes();
            let len = needle.len();
            let last_start = bytes.len().checked_sub(len)?;
            (from..=last_start)
                .find(|&i| {
                    bytes[i].to_ascii_lowercase() == needle[0]
                        && bytes[i..i + len].eq_ignore_ascii_case(needle)
                })
                .map(|start| start..start + len)
        }
        Query::Folded(needle) => text[from..].char_indices().find_map(|(offset, _)| {
            let start = from + offset;
            folded_end(text, start, needle).map(|end| start..end)
        }),
    }
}

/// Обойти неперекрывающиеся совпадения. `false` от посетителя останавливает поиск.
///
/// Совпадение, отклонённое границей слова, не скрывает перекрывающее его
/// следующее: поиск возобновляется со следующего символа. Память не
/// выделяется пропорционально тексту.
pub(crate) fn visit_matches(
    text: &str,
    query: &str,
    options: SearchOptions,
    mut visit: impl FnMut(Range<usize>) -> bool,
) {
    if query.is_empty() {
        return;
    }
    let prepared = if options.case_sensitive {
        Query::Exact(query)
    } else if text.is_ascii() && query.is_ascii() {
        Query::Ascii(query.to_ascii_lowercase().into_bytes())
    } else {
        Query::Folded(query.chars().flat_map(char::to_lowercase).collect())
    };
    let mut from = 0;
    while let Some(range) = find_from(text, from, &prepared) {
        if !options.whole_word || boundaries(text, &range) {
            from = range.end;
            if !visit(range) {
                break;
            }
        } else {
            from = range.start + text[range.start..].chars().next().map_or(1, char::len_utf8);
        }
    }
}

/// Заменить все совпадения одним проходом, без списка всех диапазонов.
/// Возвращает новый текст и число замен; пустой `query` ничего не заменяет.
#[must_use]
pub fn replace_all(
    text: &str,
    query: &str,
    replacement: &str,
    options: SearchOptions,
) -> (String, usize) {
    let mut result = String::with_capacity(text.len());
    let mut end = 0;
    let mut count = 0;
    visit_matches(text, query, options, |range| {
        result.push_str(&text[end..range.start]);
        result.push_str(replacement);
        end = range.end;
        count += 1;
        true
    });
    result.push_str(&text[end..]);
    (result, count)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_expansion_preserves_original_offsets() {
        let (s, n) = replace_all(
            "İ TEST привет ПРИВЕТ",
            "привет",
            "✓",
            SearchOptions::default(),
        );
        assert_eq!((s.as_str(), n), ("İ TEST ✓ ✓", 2));
        assert_eq!(replace_all("İ", "i", "X", SearchOptions::default()).1, 0);
        assert_eq!(
            replace_all("İ", "i\u{307}", "X", SearchOptions::default()),
            ("X".into(), 1)
        );
    }
    #[test]
    fn empty_whole_word_and_non_overlapping() {
        assert_eq!(
            replace_all("aaa", "aa", "b", SearchOptions::default()),
            ("ba".into(), 1)
        );
        assert_eq!(
            replace_all("a", "", "b", SearchOptions::default()),
            ("a".into(), 0)
        );
        let o = SearchOptions {
            whole_word: true,
            case_sensitive: true,
        };
        assert_eq!(
            replace_all("a a_b ba a", "a", "z", o),
            ("z a_b ba z".into(), 2)
        );
    }
    fn collect(text: &str, query: &str, options: SearchOptions) -> Vec<Range<usize>> {
        let mut found = Vec::new();
        visit_matches(text, query, options, |range| {
            found.push(range);
            true
        });
        found
    }

    #[test]
    fn rejected_whole_word_hit_does_not_hide_an_overlapping_valid_one() {
        // "a-a" at 1..4 is glued to 'b' and rejected; 3..6 overlaps it and is valid.
        for (case_sensitive, text, query) in [
            (true, "ba-a-a ", "a-a"),
            (false, "ba-a-a ", "A-a"),
            (false, "bа-а-а ", "А-а"),
            (false, "ЯD-d-d ", "d-d"),
        ] {
            let options = SearchOptions {
                case_sensitive,
                whole_word: true,
            };
            let found = collect(text, query, options);
            assert_eq!(found.len(), 1, "{text:?} / {query:?}: {found:?}");
            let slice = &text[found[0].clone()];
            assert!(
                slice.eq_ignore_ascii_case(query) || slice.to_lowercase() == query.to_lowercase()
            );
            assert_eq!(&text[found[0].end..], " ", "{text:?}");
        }
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)] // ожидаемый список диапазонов из одного элемента
    fn case_insensitive_search_covers_ascii_unicode_and_expanding_characters() {
        let insensitive = SearchOptions::default();
        assert_eq!(
            collect("Foo fOO FOO", "foo", insensitive),
            [0..3, 4..7, 8..11]
        );
        assert_eq!(
            collect("Привет ПРИВЕТ", "привет", insensitive),
            [0..12, 13..25]
        );
        assert_eq!(collect("aaa", "AA", insensitive), [0..2]);
        // Совпадение не может заканчиваться посреди расширения символа.
        assert!(collect("İ", "i", insensitive).is_empty());
        assert_eq!(collect("xİy", "i\u{307}", insensitive), [1..3]);
    }

    #[test]
    fn refresh_ignores_a_cache_computed_for_a_different_document() {
        let mut state = SearchState {
            query: "foo".into(),
            ..Default::default()
        };
        state.refresh("foo foo foo", 7);
        assert_eq!(state.matches.len(), 3);
        // Тот же revision, другой документ (state перенесён между редакторами).
        state.refresh("bar", 7);
        assert!(state.matches.is_empty());
    }

    #[test]
    fn limit_is_explicit_and_does_not_limit_replace_all() {
        let mut state = SearchState {
            query: "x".into(),
            max_matches: 2,
            ..Default::default()
        };
        state.refresh("xxx", 0);
        assert_eq!(state.matches.len(), 2);
        assert!(state.truncated);
        assert_eq!(
            replace_all("xxx", "x", "y", state.options),
            ("yyy".into(), 3)
        );
    }
}
