//! Поиск с сохранением исходных UTF-8 координат.

use std::ops::Range;

/// Настройки буквального поиска; регулярные выражения не используются.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchOptions {
    /// Учитывать регистр. Без регистра используется lowercase каждого Unicode scalar,
    /// а не полная Unicode case folding или локализованное сравнение.
    pub case_sensitive: bool,
    pub whole_word: bool,
}

/// Панель поиска. Диапазоны — байты исходного текста, не нормализованной копии.
#[derive(Clone, Debug)]
pub struct SearchState {
    pub open: bool,
    pub show_replace: bool,
    pub query: String,
    pub replacement: String,
    pub options: SearchOptions,
    /// Лимит отображаемых результатов (минимум 1). Замена всех не ограничена им.
    pub max_matches: usize,
    pub(crate) matches: Vec<Range<usize>>,
    pub(crate) char_matches: Vec<Range<usize>>,
    pub(crate) truncated: bool,
    pub(crate) current: Option<usize>,
    pub(crate) key: Option<(u64, String, SearchOptions, usize)>,
    pub(crate) focus_input: bool,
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
    pub fn matches(&self) -> &[Range<usize>] {
        &self.matches
    }
    /// Есть дополнительные результаты сверх `max_matches`.
    pub fn truncated(&self) -> bool {
        self.truncated
    }
    pub(crate) fn refresh(&mut self, text: &str, revision: u64) {
        let limit = self.max_matches.max(1);
        if self.key.as_ref().is_some_and(|(r, q, o, l)| {
            *r == revision && *q == self.query && *o == self.options && *l == limit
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
        self.key = Some((revision, self.query.clone(), self.options, limit));
    }
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn boundaries(text: &str, range: &Range<usize>) -> bool {
    !text[..range.start].chars().next_back().is_some_and(word)
        && !text[range.end..].chars().next().is_some_and(word)
}

fn folded(text: &str) -> (String, Vec<(usize, usize)>) {
    let mut lower = String::with_capacity(text.len());
    let mut map = Vec::with_capacity(text.chars().count() + 1);
    for (byte, c) in text.char_indices() {
        map.push((lower.len(), byte));
        lower.extend(c.to_lowercase());
    }
    map.push((lower.len(), text.len()));
    (lower, map)
}

/// Обойти неперекрывающиеся совпадения. `false` от посетителя останавливает поиск.
pub(crate) fn visit_matches(
    text: &str,
    query: &str,
    options: SearchOptions,
    mut visit: impl FnMut(Range<usize>) -> bool,
) {
    if query.is_empty() {
        return;
    }
    if options.case_sensitive {
        for (start, _) in text.match_indices(query) {
            let range = start..start + query.len();
            if (!options.whole_word || boundaries(text, &range)) && !visit(range) {
                break;
            }
        }
    } else if text.is_ascii() && query.is_ascii() {
        let needle = query.to_ascii_lowercase();
        let lower = text.to_ascii_lowercase();
        for (start, _) in lower.match_indices(&needle) {
            let range = start..start + needle.len();
            if (!options.whole_word || boundaries(text, &range)) && !visit(range) {
                break;
            }
        }
    } else {
        let (lower, map) = folded(text);
        let needle: String = query.chars().flat_map(char::to_lowercase).collect();
        for (start, _) in lower.match_indices(&needle) {
            let (Ok(a), Ok(b)) = (
                map.binary_search_by_key(&start, |p| p.0),
                map.binary_search_by_key(&(start + needle.len()), |p| p.0),
            ) else {
                continue;
            };
            let range = map[a].1..map[b].1;
            if (!options.whole_word || boundaries(text, &range)) && !visit(range) {
                break;
            }
        }
    }
}

/// Заменить все совпадения одним проходом, без списка всех диапазонов.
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
