//! Чистый фильтр `Switcher` (без egui): какие пункты показать по запросу и в
//! каком порядке, какие символы подписи подсветить.
//!
//! **Кандидаты** — пункты с действием (контейнер результатом не бывает);
//! выключенные входят (вид рисует их приглушёнными и не выбирает).
//!
//! **Сравнение без учёта регистра** — посимвольно: символ подписи и символ
//! запроса равны, если равны их полные строчные отображения
//! (`char::to_lowercase`, до трёх символов). Длина строки при этом не
//! меняется, поэтому диапазоны подсветки — индексы **исходных** символов
//! подписи, без пересчёта (`'İ'` → `"i̇"` не сдвигает соседей). Цена: символ,
//! чьё строчное отображение длиннее одного символа, совпадает только с тем
//! же отображением (`'İ'` с `'İ'` и `'i̇'`-как-один-символ не бывает; `"i"` с
//! `'İ'` не совпадает). Составные символы (буква + комбинирующий знак)
//! сравниваются по символам `char`, без нормализации Unicode.
//!
//! **Запрос** делится по пробельным символам на слова; пункт подходит, если
//! **каждое** слово (И) нашлось в подписи или в пути (подписи предков:
//! группа, контейнеры). Пустой запрос и одни пробелы — все кандидаты в
//! исходном порядке без подсветки.
//!
//! **Порядок** детерминирован: ключ пункта — лучший по всем словам `(ранг,
//! позиция)`: ранг 0 — слово найдено в подписи с начала подписи или слова
//! (начало слова — после не буквенно-цифрового символа), ранг 1 — в подписи
//! внутри слова, ранг 2 — только в пути; позиция — индекс символа вхождения.
//! Сортировка устойчивая: при равных ключах — исходный порядок.
//!
//! **Подсветка** — вхождения слов, найденных в подписи (у слова — первое
//! вхождение с начала слова, иначе первое), слитые и упорядоченные.
//!
//! **Цена** — линейная по сумме длин подписей и путей (на слово —
//! `O(длина подписи × длина слова)`); вид кэширует результат и считает его
//! заново только при смене запроса или `Nav` (см. `switcher::list`).

use std::ops::Range;

use crate::model::FlatItem;

/// Пункт результата: индекс в плоском списке и диапазоны подсветки в
/// символах подписи (не в байтах).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Match {
    /// Индекс пункта во входном списке.
    pub index: usize,
    /// Подсвечиваемые символы подписи: возрастающие, непересекающиеся.
    pub ranges: Vec<Range<usize>>,
}

/// Символ в форме для сравнения: полное строчное отображение (у Unicode не
/// длиннее трёх символов), остаток — `'\0'`.
type Folded = [char; 3];

fn fold(c: char) -> Folded {
    let mut out = ['\0'; 3];
    for (slot, l) in out.iter_mut().zip(c.to_lowercase()) {
        *slot = l;
    }
    out
}

/// Строка в форме для сравнения: исходные символы и их свёртки (одной
/// длины — индексы общие).
struct Text {
    chars: Vec<char>,
    folded: Vec<Folded>,
}

impl Text {
    fn new(s: &str) -> Self {
        let chars: Vec<char> = s.chars().collect();
        let folded = chars.iter().map(|&c| fold(c)).collect();
        Self { chars, folded }
    }

    /// Вхождения `needle` слева направо (по индексам символов).
    fn occurrences<'a>(&'a self, needle: &'a [Folded]) -> impl Iterator<Item = usize> + 'a {
        let n = needle.len();
        let last = self.folded.len().checked_sub(n).filter(|_| n > 0);
        last.into_iter()
            .flat_map(|last| 0..=last)
            .filter(move |&i| self.folded[i..i + n] == *needle)
    }

    /// Начало слова: начало строки или после не буквенно-цифрового символа.
    fn word_start(&self, i: usize) -> bool {
        i == 0 || !self.chars[i - 1].is_alphanumeric()
    }

    /// Лучшее вхождение: первое с начала слова (ранг 0), иначе первое
    /// (ранг 1); `(ранг, позиция)`.
    fn best(&self, needle: &[Folded]) -> Option<(u8, usize)> {
        let mut first = None;
        for i in self.occurrences(needle) {
            if self.word_start(i) {
                return Some((0, i));
            }
            first.get_or_insert((1, i));
        }
        first
    }
}

/// Ключ порядка пункта: `(ранг, позиция)`, меньше — выше.
type Rank = (u8, usize);

/// Пункты `flat`, подходящие под `query`, в порядке показа (правила — в
/// документации модуля).
pub(crate) fn filter_rows<A>(flat: &[FlatItem<'_, A>], query: &str) -> Vec<Match> {
    let words: Vec<Vec<Folded>> = query
        .split_whitespace()
        .map(|w| w.chars().map(fold).collect())
        .collect();
    let candidates = flat.iter().enumerate().filter(|(_, f)| f.action.is_some());
    if words.is_empty() {
        return candidates
            .map(|(index, _)| Match {
                index,
                ranges: Vec::new(),
            })
            .collect();
    }
    let mut keyed: Vec<(Rank, Match)> = candidates
        .filter_map(|(index, f)| {
            let (label, parents) = f.path.split_last()?;
            match_item(label, parents, &words).map(|(key, ranges)| (key, Match { index, ranges }))
        })
        .collect();
    // Устойчивая сортировка: равные ключи остаются в исходном порядке.
    keyed.sort_by_key(|(key, _)| *key);
    keyed.into_iter().map(|(_, m)| m).collect()
}

/// Совпадение пункта с подписью `label` и предками `parents`: ключ порядка и
/// подсветка подписи; `None` — какое-то слово не нашлось нигде.
fn match_item(
    label: &str,
    parents: &[&str],
    words: &[Vec<Folded>],
) -> Option<(Rank, Vec<Range<usize>>)> {
    let label = Text::new(label);
    // Путь сворачивается лениво: только если слово не нашлось в подписи.
    let mut path: Option<Vec<Text>> = None;
    let mut key = (u8::MAX, usize::MAX);
    let mut ranges = Vec::new();
    for w in words {
        if let Some((rank, pos)) = label.best(w) {
            key = key.min((rank, pos));
            ranges.push(pos..pos + w.len());
            continue;
        }
        let segs = path.get_or_insert_with(|| parents.iter().map(|p| Text::new(p)).collect());
        let mut offset = 0;
        let mut found = None;
        for s in segs.iter() {
            if let Some(i) = s.occurrences(w).next() {
                found = Some(offset + i);
                break;
            }
            // Разделитель между подписями пути — один символ.
            offset += s.chars.len() + 1;
        }
        key = key.min((2, found?));
    }
    ranges.sort_by_key(|r| r.start);
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for r in ranges {
        match merged.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => merged.push(r),
        }
    }
    Some((key, merged))
}

#[cfg(test)]
// Ожидаемые диапазоны подсветки — массивы `Range`, а не диапазоны чисел.
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;
    use crate::model::NavId;

    /// Плоский пункт с путём `path` (последний элемент — подпись).
    fn item<'a>(path: &[&'a str], action: Option<&'a u32>) -> FlatItem<'a, u32> {
        FlatItem {
            id: NavId::new(path.join("/")),
            path: path.to_vec(),
            action,
            enabled: true,
        }
    }

    const A: u32 = 1;

    fn labels<'a>(flat: &[FlatItem<'a, u32>], m: &[Match]) -> Vec<&'a str> {
        m.iter()
            .map(|m| *flat[m.index].path.last().unwrap())
            .collect()
    }

    #[test]
    fn filter_is_case_insensitive_and_unicode_safe() {
        let flat = vec![
            item(&["Г", "ПРИВЕТ мир"], Some(&A)),
            item(&["Г", "İstanbul"], Some(&A)),
            item(&["Г", "Cafe\u{301} у дома"], Some(&A)),
            item(&["Г", "🚀 Запуск"], Some(&A)),
            item(&["Г", "Прочее"], Some(&A)),
        ];
        let m = filter_rows(&flat, "привет");
        assert_eq!(labels(&flat, &m), ["ПРИВЕТ мир"]);
        assert_eq!(m[0].ranges, [0..6]);
        // Многосимвольное строчное отображение не сдвигает индексы.
        let m = filter_rows(&flat, "İST");
        assert_eq!(labels(&flat, &m), ["İstanbul"]);
        assert_eq!(m[0].ranges, [0..3]);
        // Комбинирующий знак — отдельный символ `char`.
        let m = filter_rows(&flat, "E\u{301}");
        assert_eq!(labels(&flat, &m), ["Cafe\u{301} у дома"]);
        assert_eq!(m[0].ranges, [3..5]);
        // Эмодзи перед словом.
        let m = filter_rows(&flat, "ЗАП");
        assert_eq!(labels(&flat, &m), ["🚀 Запуск"]);
        assert_eq!(m[0].ranges, [2..5]);
        // Ничего не паникует на любом запросе.
        for q in [
            "\u{301}",
            "🚀",
            "İ",
            "ß",
            "\u{0}",
            " \t\n ",
            &"я".repeat(10_000),
        ] {
            let _ = filter_rows(&flat, q);
        }
    }

    #[test]
    fn filter_order_prefix_then_position_then_source() {
        let flat = vec![
            item(&["Г", "Подлоги"], Some(&A)),     // внутри слова, поз. 3
            item(&["Г", "Логи"], Some(&A)),        // с начала подписи
            item(&["Г", "Блоги"], Some(&A)),       // внутри слова, поз. 1
            item(&["Логи", "Обзор"], Some(&A)),    // только путь
            item(&["Г", "Старые логи"], Some(&A)), // с начала слова, поз. 7
            item(&["Г", "Логистика"], Some(&A)),   // с начала подписи, позже в исходном
        ];
        let m = filter_rows(&flat, "лог");
        assert_eq!(
            labels(&flat, &m),
            [
                "Логи",
                "Логистика",
                "Старые логи",
                "Блоги",
                "Подлоги",
                "Обзор"
            ]
        );
    }

    #[test]
    fn filter_matches_path_too() {
        let flat = vec![
            item(&["Анализ", "Обзор"], Some(&A)),
            item(&["Сервис", "Журнал"], Some(&A)),
            item(&["Сервис", "Архив", "Старое"], Some(&A)),
        ];
        let m = filter_rows(&flat, "серв");
        assert_eq!(labels(&flat, &m), ["Журнал", "Старое"]);
        assert!(
            m.iter().all(|m| m.ranges.is_empty()),
            "путь не подсвечивается в подписи"
        );
        let m = filter_rows(&flat, "архив");
        assert_eq!(labels(&flat, &m), ["Старое"]);
        // Контейнер (без действия) результатом не бывает.
        let flat = vec![
            item(&["Г", "Архив"], None),
            item(&["Г", "Архив", "Б"], Some(&A)),
        ];
        let m = filter_rows(&flat, "архив");
        assert_eq!(labels(&flat, &m), ["Б"]);
    }

    #[test]
    fn filter_ranges_are_char_boundaries() {
        let label = "Ёлка 🎄 и ёжик Ёж";
        let flat = vec![item(&["Г", label], Some(&A))];
        for q in ["ё", "Ё ЁЖ", "🎄", "ка 🎄", "ж"] {
            let m = filter_rows(&flat, q);
            assert_eq!(m.len(), 1, "{q}");
            let n = label.chars().count();
            let mut prev_end = 0;
            for r in &m[0].ranges {
                assert!(r.start < r.end && r.end <= n, "{q}: {r:?}");
                assert!(r.start >= prev_end, "{q}: упорядочены и не пересекаются");
                prev_end = r.end;
                let s: String = label.chars().skip(r.start).take(r.len()).collect();
                assert!(!s.is_empty());
            }
        }
        let m = filter_rows(&flat, "Ё ЁЖ");
        // «ё» — первое вхождение с начала слова («Ёлка»), «ёж» — «ёжик».
        assert_eq!(m[0].ranges, [0..1, 9..11]);
    }

    #[test]
    fn empty_query_returns_all_in_source_order() {
        let flat = vec![
            item(&["Г", "Б"], Some(&A)),
            item(&["Г", "К"], None),
            item(&["Г", "К", "А"], Some(&A)),
            FlatItem {
                enabled: false,
                ..item(&["Г", "Выкл"], Some(&A))
            },
        ];
        for q in ["", "   ", "\t\n"] {
            let m = filter_rows(&flat, q);
            assert_eq!(
                m.iter().map(|m| m.index).collect::<Vec<_>>(),
                [0, 2, 3],
                "{q:?}"
            );
            assert!(m.iter().all(|m| m.ranges.is_empty()));
        }
    }

    #[test]
    fn multi_word_query_is_and() {
        let flat = vec![
            item(&["Анализ", "Обзор"], Some(&A)),
            item(&["Анализ", "Утечки"], Some(&A)),
            item(&["Сервис", "Обзор"], Some(&A)),
        ];
        let m = filter_rows(&flat, "ана обз");
        assert_eq!(m.iter().map(|m| m.index).collect::<Vec<_>>(), [0]);
        assert_eq!(m[0].ranges, [0..3]);
        let m = filter_rows(&flat, "  обз   ");
        assert_eq!(m.iter().map(|m| m.index).collect::<Vec<_>>(), [0, 2]);
        assert!(filter_rows(&flat, "обз утеч").is_empty());
    }
}
