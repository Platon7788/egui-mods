//! Тесты слоя bidi: соответствие `BidiCharacterTest.txt` (Unicode 16.0), примеры,
//! свойства на случайных и враждебных строках.

use std::borrow::Cow;
use std::time::{Duration, Instant};

use unicode_bidi::{BidiClass, bidi_class};

use super::*;

/// Выборка `BidiCharacterTest-16.0.0.txt` (каждая 50-я строка), лежит в репозитории.
const SAMPLE: &str = include_str!("../../tests/data/bidi_character_test_sample.txt");

fn run_character_test(data: &str) -> usize {
    let mut checked = 0;
    for (n, line) in data.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split(';').collect();
        assert_eq!(fields.len(), 5, "строка {}: {line}", n + 1);
        let text: String = fields[0]
            .split_whitespace()
            .map(|h| char::from_u32(u32::from_str_radix(h, 16).unwrap()).unwrap())
            .collect();
        let base = match fields[1] {
            "0" => Some(Direction::Ltr),
            "1" => Some(Direction::Rtl),
            "2" => None,
            other => panic!("направление {other}"),
        };
        let expected: Vec<usize> = fields[4]
            .split_whitespace()
            .map(|i| i.parse().unwrap())
            .collect();
        let got = logical_to_visual(&text, base);
        assert_eq!(got, expected, "строка {}: {line}", n + 1);
        checked += 1;
    }
    checked
}

/// Порядок символов совпадает с эталоном Unicode (L1–L2, уровни, скобки, изоляты).
#[test]
fn bidi_character_test() {
    let checked = run_character_test(SAMPLE);
    assert!(checked > 1500, "выборка прочитана не вся: {checked}");
    eprintln!("BidiCharacterTest: выборка, {checked} строк");
    // Полный файл (91 707 строк) — по пути из переменной, если задана.
    if let Ok(path) = std::env::var("BIDI_CHARACTER_TEST") {
        let full = std::fs::read_to_string(&path).expect("BIDI_CHARACTER_TEST");
        let checked = run_character_test(&full);
        eprintln!("BidiCharacterTest: полный файл {path}, {checked} строк");
        assert!(checked > 90_000);
    }
}

#[test]
fn mirror_table_is_sorted_and_symmetric() {
    assert_eq!(mirror::MIRROR.len(), 428);
    assert!(mirror::MIRROR.array_windows().all(|[a, b]| a.0 < b.0));
    for &(a, b) in &mirror::MIRROR {
        assert_ne!(a, b);
        assert_eq!(mirrored(b), a, "{a:?} <-> {b:?}");
    }
    assert_eq!(mirrored('('), ')');
    assert_eq!(mirrored('«'), '»');
    assert_eq!(mirrored('a'), 'a');
}

/// Все символы R/AL/AN лежат в блоках, которые считаются RTL-письмом.
#[test]
fn every_rtl_class_char_is_in_an_rtl_block() {
    let mut count = 0;
    for c in ('\0'..=char::MAX)
        // RLM (U+200F) — управляющий, в результат не попадает (ниже исключён).
        .filter(|&c| {
            c != '\u{200F}' && matches!(bidi_class(c), BidiClass::R | BidiClass::AL | BidiClass::AN)
        })
    {
        count += 1;
        assert!(
            rtl_kind(c).is_some(),
            "U+{:04X} класса {:?} вне RTL-блоков",
            c as u32,
            bidi_class(c)
        );
    }
    assert!(count > 1500, "{count}");
}

#[test]
fn ltr_text_is_borrowed() {
    for s in [
        "",
        "hello",
        "Привет, мир! 123 (a) [b]",
        "line\nline2\r\n",
        "日本語 한국어",
    ] {
        assert!(matches!(visual(s), Cow::Borrowed(_)), "{s:?}");
        assert!(
            matches!(visual_in(s, Direction::Ltr), Cow::Borrowed(_)),
            "{s:?}"
        );
        assert_eq!(visual(s), s);
    }
    // LRM — невидимка: её убирают, значит строка уже не заимствуется.
    assert_eq!(visual("a\u{200E}b"), "ab");
}

#[test]
fn rtl_words_swap_order_not_letters() {
    assert_eq!(visual("שלום עולם"), "עולם שלום");
    assert_eq!(visual("שלום"), "שלום");
    assert_eq!(visual("abc שלום def"), "abc שלום def");
    assert_eq!(visual("abc שלום עולם def"), "abc עולם שלום def");
    // Числа внутри RTL остаются слева направо.
    assert_eq!(visual("שלום 123 עולם"), "עולם 123 שלום");
    assert_eq!(visual("مرحبا ٣٤٥"), "٥٤٣ مرحبا");
    // Сокращение с кавычкой: латинская кавычка между RTL-группами.
    assert_eq!(visual("צה\"ל"), "ל\"צה");
}

#[test]
fn brackets_and_punctuation() {
    assert_eq!(visual("(שלום)"), "(שלום)");
    assert_eq!(visual("[שלום] abc"), "abc [שלום]");
    // RTL-абзац: точка в конце уходит влево.
    assert_eq!(visual("שלום."), ".שלום");
    assert_eq!(visual("שלום, עולם!"), "!עולם ,שלום");
    assert_eq!(visual_in("abc!", Direction::Rtl), "!abc");
    assert_eq!(visual("שלום (עולם) טוב"), "טוב (עולם) שלום");
}

#[test]
fn explicit_controls_are_applied_and_dropped() {
    // RLO: «bc» принудительно справа налево, управляющие в результат не попадают.
    assert_eq!(visual("a\u{202E}bc\u{202C}d"), "acbd");
    assert_eq!(visual("a\u{2067}bc\u{2069}d"), "abcd");
    assert_eq!(visual("\u{200F}abc\u{200E}"), "abc");
    // LRE внутри RTL.
    assert_eq!(visual("שלום \u{202A}abc\u{202C} עולם"), "עולם abc שלום");
    // ZWNJ между арабскими буквами остаётся внутри слова.
    assert_eq!(visual("می\u{200C}خواهم"), "می\u{200C}خواهم");
}

#[test]
fn marks_stay_with_their_base() {
    // Огласовки иврита после буквы: порядок «буква + огласовка» сохраняется.
    assert_eq!(visual("שָׁלוֹם עוֹלָם"), "עוֹלָם שָׁלוֹם");
}

/// Ревью: кластер графемы на нечётном уровне остаётся цельным (L3). Раньше L2
/// разворачивал его посимвольно: `👍🏽` → `🏽👍`, `❤️` → `FE0F ❤`, `!́` → метка перед `!`
/// (epaint режет текст по кластерам — метка прилипала к соседу, эмодзи распадались).
#[test]
fn grapheme_clusters_stay_whole_on_odd_levels() {
    assert_eq!(visual("שלום 👍🏽 עולם"), "עולם 👍🏽 שלום");
    assert_eq!(visual("שלום ❤\u{FE0F} עולם"), "עולם ❤\u{FE0F} שלום");
    assert_eq!(visual("שלום !\u{301} עולם"), "עולם !\u{301} שלום");
    // ZWJ-последовательность (семья) — один кластер.
    let family = "👨\u{200D}👩\u{200D}👧";
    assert_eq!(
        visual(&format!("שלום {family} עולם")),
        format!("עולם {family} שלום")
    );
    // Флаги (RI, класс L) и keycap (EN после L → L по W7) — один LTR-прогон уровня 2.
    assert_eq!(
        visual("שלום 🇺🇦 1\u{FE0F}\u{20E3}"),
        "🇺🇦 1\u{FE0F}\u{20E3} שלום"
    );
    // Пробел + метка в конце RTL-абзаца: L1 сбрасывает пробел — метка с ним.
    assert_eq!(visual("שלום \u{301}"), " \u{301}שלום");
    // Латинская основа с огласовкой иврита — кластер латиницы, группа иврита её не тянет.
    assert_eq!(visual("a\u{5B8}ב"), "a\u{5B8}ב");
}

/// Ревью: персидские цифры (EN, письмо Arabic) egui шейпит справа налево даже в
/// LTR-строке без R/AL — быстрый путь не должен отдавать такую строку как есть.
#[test]
fn arabic_script_digits_in_ltr_text_are_handled() {
    assert_eq!(visual("abc ۱۲۳ def"), "abc ۳۲۱ def");
    assert!(matches!(visual("abc ۱۲۳"), Cow::Owned(_)));
}

/// Ревью: группа RTL-блока без символа с собственным письмом (только Common:
/// `،` `؟`, числа сияк) `harfrust` шейпит слева направо — не разворачивается.
#[test]
fn common_script_groups_are_not_reversed() {
    assert_eq!(visual("abc ،؟ def"), "abc ،؟ def");
    assert_eq!(visual("مرحبا ،؟ abc"), "abc ؟، مرحبا");
    // Буква в группе есть — разворот как раньше (арабская запятая входит в слово).
    assert_eq!(visual("مرحبا، عالم"), "عالم مرحبا،");
    for c in [
        '،',
        '؛',
        '؟',
        'ـ',
        '\u{64B}',
        '\u{FD3E}',
        '\u{1EC71}',
        '\u{1ED01}',
    ] {
        assert!(
            rtl_kind(c).is_some() && !has_rtl_script(c),
            "U+{:04X}",
            c as u32
        );
    }
    for c in ['א', 'م', '٣', '۱', '\u{10800}', '\u{1E900}'] {
        assert!(has_rtl_script(c), "U+{:04X}", c as u32);
    }
    assert!(NEUTRAL_SCRIPT.array_windows().all(|[a, b]| a.1 < b.0));
}

#[test]
fn paragraphs_are_independent() {
    assert_eq!(visual("שלום עולם\nabc def\nטוב"), "עולם שלום\nabc def\nטוב");
    assert_eq!(visual("שלום\r\nabc"), "שלום\r\nabc");
    assert_eq!(
        visual("abc\n\nשלום עולם\u{2029}x"),
        "abc\n\nעולם שלום\u{2029}x"
    );
    assert_eq!(visual("\n"), "\n");
    // Принудительное направление — для каждого абзаца.
    assert_eq!(visual_in("a!\nb!", Direction::Rtl), "!a\n!b");
}

#[test]
fn base_direction_follows_first_strong() {
    assert_eq!(base_direction(""), Direction::Ltr);
    assert_eq!(base_direction("123 !?"), Direction::Ltr);
    assert_eq!(base_direction("abc שלום"), Direction::Ltr);
    assert_eq!(base_direction("  שלום abc"), Direction::Rtl);
    assert_eq!(base_direction("مرحبا"), Direction::Rtl);
    // Содержимое изолята не определяет направление.
    assert_eq!(base_direction("\u{2067}שלום\u{2069} abc"), Direction::Ltr);
    // Только первый абзац.
    assert_eq!(base_direction("abc\nשלום"), Direction::Ltr);
    assert_eq!(base_direction("\nשלום"), Direction::Ltr);
}

// ---------------------------------------------------------------------------
// Свойства на случайных строках.

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Символы всех интересных классов, включая управляющие и астральные RTL.
const ALPHABET: &[char] = &[
    'a',
    'b',
    'Z',
    'я',
    '1',
    '2',
    '٣',
    '٤',
    '۱',
    ' ',
    ' ',
    '\t',
    '.',
    ',',
    ':',
    '-',
    '+',
    '%',
    '$',
    '(',
    ')',
    '[',
    ']',
    '<',
    '>',
    '«',
    '»',
    '"',
    '\'',
    '/',
    '\n',
    '\r',
    '\u{2029}',
    '\u{85}',
    'א',
    'ב',
    'ש',
    'ם',
    '\u{5BE}',
    '\u{5B8}',
    'م',
    'ر',
    'ا',
    'ل',
    '\u{64B}',
    '،',
    '٪',
    '\u{200C}',
    '\u{200D}',
    '\u{200E}',
    '\u{200F}',
    '\u{61C}',
    '\u{202A}',
    '\u{202B}',
    '\u{202C}',
    '\u{202D}',
    '\u{202E}',
    '\u{2066}',
    '\u{2067}',
    '\u{2068}',
    '\u{2069}',
    '\u{301}',
    '😀',
    '\u{10800}',
    '\u{1E900}',
    '\u{FB1D}',
    '\u{FEFB}',
    '\u{E000}',
    '\u{0}',
    '\u{FFFD}',
    '日',
];

fn random_text(rng: &mut Rng, max_len: usize) -> String {
    let len = rng.below(max_len + 1);
    (0..len)
        .map(|_| {
            if rng.below(40) == 0 {
                // Иногда — любой скалярный символ.
                char::from_u32(rng.next() as u32 % 0x11_0000).unwrap_or('\u{FFFD}')
            } else {
                ALPHABET[rng.below(ALPHABET.len())]
            }
        })
        .collect()
}

fn canonical(c: char) -> char {
    c.min(mirrored(c))
}

/// Что остаётся от символа: управляющие bidi пропадают.
fn kept(c: char) -> bool {
    !matches!(
        c,
        '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{61C}'
    )
}

fn assert_same_multiset_per_paragraph(input: &str, output: &str) {
    let split = |s: &str| -> Vec<Vec<char>> {
        s.split(is_paragraph_end)
            .map(|p| {
                let mut v: Vec<char> = p.chars().filter(|&c| kept(c)).map(canonical).collect();
                v.sort_unstable();
                v
            })
            .collect()
    };
    assert_eq!(split(input), split(output), "{input:?} -> {output:?}");
    // Разделители абзацев на своих местах.
    let ends = |s: &str| {
        s.chars()
            .filter(|&c| is_paragraph_end(c))
            .collect::<Vec<_>>()
    };
    assert_eq!(ends(input), ends(output), "{input:?} -> {output:?}");
}

/// Каждый кластер графемы входа из двух и более оставшихся символов встречается в
/// выходе подряд и в логическом порядке (с точностью до зеркал).
fn assert_clusters_whole(input: &str, output: &str) {
    use unicode_segmentation::UnicodeSegmentation as _;
    let out: Vec<char> = output.chars().map(canonical).collect();
    for cluster in input.graphemes(true) {
        let want: Vec<char> = cluster
            .chars()
            .filter(|&c| kept(c))
            .map(canonical)
            .collect();
        if want.len() < 2 || want.iter().any(|&c| is_paragraph_end(c)) {
            continue;
        }
        assert!(
            out.windows(want.len()).any(|w| w == want.as_slice()),
            "кластер {cluster:?} распался: {input:?} -> {output:?}"
        );
    }
}

#[test]
fn random_strings_never_panic_and_keep_characters() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for round in 0..30_000 {
        let text = random_text(&mut rng, if round % 50 == 0 { 600 } else { 40 });
        let out = visual(&text);
        assert_same_multiset_per_paragraph(&text, &out);
        assert_clusters_whole(&text, &out);
        for dir in [Direction::Ltr, Direction::Rtl] {
            let out = visual_in(&text, dir);
            assert_same_multiset_per_paragraph(&text, &out);
        }
        // Второй вызов с теми же данными даёт тот же ответ.
        assert_eq!(visual(&text), out);
        let _ = base_direction(&text);
    }
}

/// Без RTL-символов и управляющих результат совпадает с входом и не выделяет память.
#[test]
fn random_ltr_strings_are_borrowed() {
    let mut rng = Rng(42);
    let ltr: Vec<char> = ALPHABET
        .iter()
        .copied()
        .filter(|&c| {
            c < '\u{590}'
                && c != '\u{200E}'
                && !matches!(bidi_class(c), BidiClass::R | BidiClass::AL | BidiClass::AN)
        })
        .chain(['日', '😀'])
        .collect();
    for _ in 0..2_000 {
        let len = rng.below(60);
        let s: String = (0..len).map(|_| ltr[rng.below(ltr.len())]).collect();
        assert!(matches!(visual(&s), Cow::Borrowed(_)), "{s:?}");
    }
}

fn time(f: impl FnOnce()) -> Duration {
    let t = Instant::now();
    f();
    t.elapsed()
}

/// Враждебный ввод: глубокая вложенность, множество абзацев, чередование скобок —
/// время растёт линейно (граница — с запасом на шум debug-сборки), паник нет.
#[test]
fn hostile_input_is_linear() {
    type Make = fn(usize) -> String;
    let patterns: &[(&str, Make)] = &[
        ("RLE x n", |n| {
            "\u{202B}".repeat(n) + "ab" + &"\u{202C}".repeat(n)
        }),
        ("RLI x n", |n| {
            "\u{2067}".repeat(n) + "שלום" + &"\u{2069}".repeat(n)
        }),
        ("FSI/PDI чередование", |n| {
            "\u{2068}א\u{2069}b".repeat(n)
        }),
        ("скобки", |n| "(א".repeat(n) + &")b".repeat(n)),
        ("א1 повтор", |n| "א1".repeat(n)),
        ("абзацы", |n| "\nא".repeat(n)),
        ("только RTL слова", |n| "שלום ".repeat(n)),
        ("смесь классов", |n| {
            "a א1.،٣ (\u{200F}".repeat(n)
        }),
        // Ревью: пары скобок с RTL внутри (N0 ищет сильный символ перед парой),
        // чередование вложений, длинный кластер из меток.
        ("пары (א)", |n| "(א)".repeat(n)),
        ("a + пары [א] через нейтральные", |n| {
            "a".to_owned() + &"[א] ".repeat(n)
        }),
        ("LRE/RLE чередование", |n| {
            "\u{202A}a\u{202C}\u{202B}א\u{202C}".repeat(n)
        }),
        ("метки на одной основе", |n| {
            "א".to_owned() + &"\u{301}".repeat(n)
        }),
    ];
    for (name, make) in patterns {
        let small = make(2_000);
        let large = make(32_000);
        // Прогрев (таблицы, выделения).
        let _ = visual(&small);
        let t_small = time(|| drop(visual(&small))).max(Duration::from_millis(2));
        let t_large = time(|| drop(visual(&large)));
        eprintln!("{name}: n=2000 {t_small:?}, n=32000 {t_large:?}");
        // 16× данных: линейный рост — около 16×; квадратичный дал бы 256×.
        assert!(
            t_large < t_small * 100,
            "{name}: n×16 дал время ×{:.0} ({t_small:?} → {t_large:?})",
            t_large.as_secs_f64() / t_small.as_secs_f64()
        );
        assert!(t_large < Duration::from_secs(10), "{name}: {t_large:?}");
    }
}
