//! Двунаправленный текст (UAX #9) для egui 0.37: из логической строки получается
//! строка, которую egui нарисует визуально верно.
//!
//! # Зачем
//!
//! epaint 0.37 не делает UAX #9. Он режет текст на прогоны **по грани шрифта** (не по
//! письму), каждый прогон шейпит `harfrust` с направлением по первой букве прогона
//! (`guess_segment_properties`: иврит/арабский — справа налево, остальное — слева
//! направо) и ставит прогоны подряд слева направо. Поэтому буквы одного RTL-слова идут
//! верно, а слова фразы, цифры, скобки и смешанные RTL+LTR строки — нет.
//!
//! # Схема (измерена, Ruling B1 в `design.md` изменения `egui-fonts-bidi-warmup`)
//!
//! 1. Уровни по UAX #9 (`unicode-bidi`, Unicode 16.0): абзацы, явные маркеры, числа,
//!    пунктуация, скобочные пары BD16.
//! 2. Правила L1/L2 (перестановка до визуального порядка) и L4 (зеркалирование скобок
//!    на нечётных уровнях, таблица `Bidi_Mirroring_Glyph`).
//! 3. Символы RTL-письма (блоки иврита, арабского и родственных) egui шейпит **сам**
//!    справа налево, и только если они образуют один прогон. Поэтому каждая
//!    непрерывная группа таких символов одного письма разворачивается обратно в
//!    логический порядок: меняется порядок прогонов, а не символов внутри RTL-слова.
//!    Группа только из символов письма Common/Inherited (`،؟`, татвиль, числа сияк)
//!    `harfrust` шейпит слева направо — она не разворачивается. Персидские цифры `۱۲۳`
//!    (класс EN, письмо Arabic) разворачиваются и в LTR-строке.
//! 4. Кластер графемы (основа с метками, `👍🏽`, `❤️`, ZWJ-последовательность) остаётся
//!    цельным и в логическом порядке на любом уровне (L3): epaint режет текст по
//!    кластерам, распавшийся кластер нарисовался бы неверно.
//! 5. Управляющие символы bidi (LRE, RLE, LRO, RLO, PDF, LRI, RLI, FSI, PDI, LRM, RLM,
//!    ALM) в результат не попадают: они ничего не рисуют (egui и так их скрывает).
//!
//! Схема верна, когда RTL-буквы лежат в **другой грани**, чем пробелы, цифры, знаки
//! препинания и латиница. Так у всех встроенных шрифтов интерфейса и егуишных
//! по умолчанию (в них нет ни иврита, ни арабского: `script-hebrew`/`script-arabic`
//! приходят запасной гранью). Если основной шрифт сам содержит иврит/арабский
//! (встроенный моноширинный `mono-cascadia`, системный Arial как `Role::Ui`), пробелы
//! становятся частью RTL-прогона, и результат в этом семействе неверен; об этом
//! предупреждает [`InstallReport::warnings`](crate::InstallReport::warnings).
//!
//! # Два пути
//!
//! * [`layout`]/[`layouter`] (уровень `Galley`, **предпочтительный**): текст раскладывается
//!   логическим, строки переставляются после переноса; верны перенос, курсор и ввод в
//!   `TextEdit`, RTL-абзац выравнивается вправо. Пределы и отказы — в модуле
//!   [`galley`] и в README.
//! * [`visual`]/[`visual_in`] (строка до раскладки): годится для неизменяемых коротких строк
//!   (таблицы, заголовки). Пределы:
//!
//! # Пределы строкового пути (`visual`)
//!
//! * **Перенос.** Строка переставляется целиком, а egui переносит уже *визуальную*
//!   строку: у RTL-абзаца, не поместившегося в ширину, верхняя строка получит хвост
//!   абзаца. Для переноса используйте [`layout`] (или вызывайте [`visual_in`] для каждой
//!   строки после вашего собственного переноса).
//! * **Курсор и выделение в `TextEdit`.** Результат — другая строка, индексы символов в
//!   ней не равны логическим; редактировать так нельзя — для редактируемого RTL есть
//!   [`layouter`].
//! * **Выравнивание.** RTL-абзац нужно прижать вправо самим ([`base_direction`] скажет,
//!   какой абзац RTL).
//! * Глифы в `Galley` у RTL-прогонов egui нумерует с дублями нулевой ширины (дефект
//!   epaint в `layout_shaped_run`; [`layout`] этот дефект исправляет в своей раскладке).
//!
//! # Безопасность
//!
//! Время и память линейны по длине (уровни вложенности ограничены алгоритмом: 125,
//! скобочный стек — 63); паник нет на любых входных данных (проверено перебором
//! случайных и враждебных строк). Чисто левонаправленная строка (нет ни одного символа
//! R/AL/AN, символа RTL-блока и явных управляющих) возвращается как [`Cow::Borrowed`]
//! без выделений.
//!
//! ```
//! use egui_fonts::bidi::{Direction, base_direction, visual};
//!
//! assert!(matches!(visual("hello"), std::borrow::Cow::Borrowed(_)));
//! // Две RTL-слова: порядок слов в строке для egui обратный логическому.
//! assert_eq!(visual("שלום עולם"), "עולם שלום");
//! assert_eq!(base_direction("שלום"), Direction::Rtl);
//! ```

use std::borrow::Cow;

use unicode_bidi::{BidiClass, Level, ParagraphBidiInfo, bidi_class};
use unicode_segmentation::UnicodeSegmentation as _;

pub mod galley;
mod mirror;

pub use galley::{
    Base, BidiOptions, Laid, Outcome, Refusal, layout, layouter, singleline_layouter,
};

#[cfg(test)]
mod tests;

/// Версия Unicode, по данным которой работают уровни и зеркалирование.
pub const UNICODE_VERSION: (u8, u8, u8) = (16, 0, 0);

/// Базовое направление абзаца.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Слева направо.
    Ltr,
    /// Справа налево.
    Rtl,
}

impl Direction {
    fn level(self) -> Level {
        match self {
            Self::Ltr => Level::ltr(),
            Self::Rtl => Level::rtl(),
        }
    }
}

/// Базовое направление первого абзаца по правилам P2–P3: первый сильный символ
/// (изоляты пропускаются); без сильных символов — [`Direction::Ltr`].
#[must_use]
pub fn base_direction(text: &str) -> Direction {
    let first = text.split(is_paragraph_end).next().unwrap_or_default();
    // Быстрый путь: нет ни одного символа выше U+0590 — всё слева направо.
    if first.chars().all(|c| c < '\u{590}') {
        return Direction::Ltr;
    }
    match unicode_bidi::get_base_direction_full(first) {
        unicode_bidi::Direction::Rtl => Direction::Rtl,
        _ => Direction::Ltr,
    }
}

/// Строка для egui из логической: направление каждого абзаца определяется по первому
/// сильному символу (P2–P3). Строка без RTL-символов возвращается без копирования.
///
/// Результат рассчитан на семейство, где основной шрифт не содержит иврита/арабского
/// (см. модуль; иначе предупреждение в `InstallReport::warnings`).
#[must_use]
pub fn visual(text: &str) -> Cow<'_, str> {
    convert(text, None)
}

/// То же, но с заданным направлением всех абзацев (например, интерфейс на иврите:
/// [`Direction::Rtl`] даже для строки «Hello!», где точка встанет слева).
#[must_use]
pub fn visual_in(text: &str, base: Direction) -> Cow<'_, str> {
    convert(text, Some(base))
}

fn convert(text: &str, base: Option<Direction>) -> Cow<'_, str> {
    // Левонаправленный абзац без RTL-символов и явных маркеров не меняется.
    if base != Some(Direction::Rtl) && !needs_bidi(text) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut scratch = Scratch::default();
    let mut start = 0;
    for (end, ch) in text.char_indices().filter(|&(_, c)| is_paragraph_end(c)) {
        paragraph(&text[start..end], base, &mut scratch, &mut out);
        // Конец абзаца остаётся на месте: иначе в RTL-абзаце он ушёл бы в начало строки.
        out.push(ch);
        start = end + ch.len_utf8();
    }
    paragraph(&text[start..], base, &mut scratch, &mut out);
    Cow::Owned(out)
}

/// Конец абзаца (класс B): `\n`, `\r`, `\x1C`–`\x1E`, `U+0085`, `U+2029`.
fn is_paragraph_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{1C}'..='\u{1E}' | '\u{85}' | '\u{2029}')
}

/// Есть ли в тексте то, что меняет порядок или удаляется: символы классов R, AL, AN,
/// явные управляющие (LRE, RLE, LRO, RLO, PDF, LRI, RLI, FSI, PDI), LRM и любые символы
/// RTL-блоков (персидские цифры `۱۲۳` — класс EN, уровень 0, но egui шейпит их справа
/// налево как письмо Arabic, и группу нужно развернуть).
fn needs_bidi(text: &str) -> bool {
    // Всё, что нужно, не ниже U+0590: ASCII и латиница — без обращения к таблице.
    text.chars().any(|c| {
        c >= '\u{590}'
            && (c == '\u{200E}'
                || rtl_kind(c).is_some()
                || matches!(
                    bidi_class(c),
                    BidiClass::R
                        | BidiClass::AL
                        | BidiClass::AN
                        | BidiClass::LRE
                        | BidiClass::RLE
                        | BidiClass::LRO
                        | BidiClass::RLO
                        | BidiClass::PDF
                        | BidiClass::LRI
                        | BidiClass::RLI
                        | BidiClass::FSI
                        | BidiClass::PDI
                ))
    })
}

/// Письмо группы: иврит и «прочие RTL» шейпятся разными гранями.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Hebrew,
    Other,
}

/// Блок RTL-письма: такие символы egui берёт из запасной грани RTL-письма и шейпит
/// справа налево. Покрывает все символы с классом R, AL и AN (тест
/// `every_rtl_class_char_is_in_an_rtl_block`).
fn rtl_kind(c: char) -> Option<Kind> {
    match c {
        '\u{590}'..='\u{5FF}' | '\u{FB1D}'..='\u{FB4F}' => Some(Kind::Hebrew),
        '\u{600}'..='\u{8FF}'
        | '\u{FB50}'..='\u{FDFF}'
        | '\u{FE70}'..='\u{FEFF}'
        | '\u{10800}'..='\u{10FFF}'
        | '\u{1E800}'..='\u{1EFFF}' => Some(Kind::Other),
        _ => None,
    }
}

/// Символы RTL-блоков с письмом Common/Inherited (Scripts-16.0.0.txt, пересечение с
/// блоками [`rtl_kind`]; `tools/gen_bidi_script.py`). `harfrust` выбирает направление
/// прогона по первому символу **не** Common/Inherited, поэтому группа только из таких
/// символов (`،؟`, татвиль, числа сияк) шейпится слева направо и не разворачивается.
const NEUTRAL_SCRIPT: [(char, char); 13] = [
    ('\u{0605}', '\u{0605}'),
    ('\u{060C}', '\u{060C}'),
    ('\u{061B}', '\u{061B}'),
    ('\u{061F}', '\u{061F}'),
    ('\u{0640}', '\u{0640}'),
    ('\u{064B}', '\u{0655}'),
    ('\u{0670}', '\u{0670}'),
    ('\u{06DD}', '\u{06DD}'),
    ('\u{08E2}', '\u{08E2}'),
    ('\u{FD3E}', '\u{FD3F}'),
    ('\u{FEFF}', '\u{FEFF}'),
    ('\u{1EC71}', '\u{1ECB4}'),
    ('\u{1ED01}', '\u{1ED3D}'),
];

/// Символ RTL-блока с собственным письмом: прогон, где он первый такой, `harfrust`
/// шейпит справа налево.
fn has_rtl_script(c: char) -> bool {
    rtl_kind(c).is_some() && !NEUTRAL_SCRIPT.iter().any(|&(a, b)| (a..=b).contains(&c))
}

/// Символ абзаца с тем, что нужно для перестановки.
#[derive(Clone, Copy)]
struct Item {
    ch: char,
    class: BidiClass,
    level: u8,
    /// Письмо, если egui шейпит символ справа налево (RTL-блок; в кластере графемы —
    /// письмо его первого символа: epaint кладёт весь кластер в грань основы).
    rtl_shaped: Option<Kind>,
    /// Номер символа в абзаце (логический порядок).
    src: usize,
    /// Номер кластера графемы в абзаце (логический порядок).
    cluster: usize,
}

/// Буферы, переиспользуемые между абзацами.
#[derive(Default)]
struct Scratch {
    items: Vec<Item>,
    visual: Vec<Item>,
}

/// Классы, которые X9 удаляет: на порядок не влияют, в результат не попадают.
fn is_removed_by_x9(class: BidiClass) -> bool {
    matches!(
        class,
        BidiClass::RLE | BidiClass::LRE | BidiClass::RLO | BidiClass::LRO | BidiClass::PDF
    )
}

/// Управляющие символы, которых в результате не должно быть: всё X9-удаляемое,
/// изоляты и метки направления (невидимы, egui их скрывает).
fn is_dropped(item: &Item) -> bool {
    is_removed_by_x9(item.class)
        || matches!(
            item.class,
            BidiClass::LRI | BidiClass::RLI | BidiClass::FSI | BidiClass::PDI
        )
        || matches!(item.ch, '\u{200E}' | '\u{200F}' | '\u{061C}')
}

/// Невидимки без собственного направления: остаются с предыдущим символом.
fn sticks_to_previous(class: BidiClass) -> bool {
    matches!(class, BidiClass::NSM | BidiClass::BN) || is_removed_by_x9(class)
}

/// Логический порядок абзаца с уровнями после L1 и порядком после L2.
///
/// `clusters`: кластер графемы получает уровень своего первого символа, чтобы при L2
/// остаться цельным (epaint режет текст по кластерам; иначе на нечётном уровне
/// `👍🏽`, `❤️` или знак с комбинируемой меткой распались бы — правило L3 UAX #9).
/// Тест соответствия `BidiCharacterTest` идёт без этого (эталон L3 не применяет).
fn analyze(text: &str, base: Option<Direction>, items: &mut Vec<Item>, clusters: bool) {
    let para_level = build_items(text, base, items, clusters);
    reset_trailing_levels(items, para_level, clusters);
    reorder(items);
}

/// Символы абзаца с уровнями X1–I2 (до L1/L2); возвращает уровень абзаца. Правила L1/L2
/// применяет вызывающий: `analyze` — ко всему абзацу (`visual`), слой `Galley` — к
/// каждой строке после переноса.
fn build_items(text: &str, base: Option<Direction>, items: &mut Vec<Item>, clusters: bool) -> u8 {
    let info = ParagraphBidiInfo::new(text, base.map(Direction::level));
    items.clear();
    let mut prev_shaped: Option<Kind> = None;
    let mut starts = text.grapheme_indices(true).map(|(i, _)| i).peekable();
    let mut cluster = 0;
    let mut cluster_level = 0;
    for (src, (i, ch)) in text.char_indices().enumerate() {
        let class = info.original_classes[i];
        let mut level = info.levels[i].number();
        let starts_cluster = starts.next_if_eq(&i).is_some();
        let shaped = if starts_cluster {
            rtl_kind(ch)
        } else if clusters {
            prev_shaped
        } else if sticks_to_previous(class) {
            rtl_kind(ch).or(prev_shaped)
        } else {
            rtl_kind(ch)
        };
        if starts_cluster {
            cluster = src;
            cluster_level = level;
        } else if clusters {
            level = cluster_level;
        }
        prev_shaped = shaped;
        items.push(Item {
            ch,
            class,
            level,
            rtl_shaped: shaped,
            src,
            cluster,
        });
    }
    info.paragraph_level.number()
}

fn paragraph(text: &str, base: Option<Direction>, s: &mut Scratch, out: &mut String) {
    if text.is_empty() {
        return;
    }
    if base != Some(Direction::Rtl) && !needs_bidi(text) {
        out.push_str(text);
        return;
    }
    analyze(text, base, &mut s.items, true);

    // Визуальный порядок: без управляющих, с зеркалированием на нечётных уровнях.
    s.visual.clear();
    s.visual
        .extend(s.items.iter().filter(|it| !is_dropped(it)).map(|it| {
            let mut it = *it;
            if it.level % 2 == 1 {
                it.ch = mirrored(it.ch);
            }
            it
        }));
    // Группы RTL-символов одного письма egui шейпит сам (справа налево) — вернуть
    // им логический порядок. Группу без символа с собственным RTL-письмом (только
    // Common/Inherited: `،؟`) `harfrust` шейпит слева направо — её не трогать.
    let mut i = 0;
    while i < s.visual.len() {
        let Some(kind) = s.visual[i].rtl_shaped else {
            i += 1;
            continue;
        };
        let mut j = i + 1;
        while j < s.visual.len() && s.visual[j].rtl_shaped == Some(kind) {
            j += 1;
        }
        if s.visual[i..j].iter().any(|it| has_rtl_script(it.ch)) {
            s.visual[i..j].reverse();
        }
        i = j;
    }
    // Символы кластера — в логическом порядке (основа, затем метки): кластер цельный
    // (уровни выровнены в `analyze`), развёрнут L2 или разворотом группы целиком.
    let mut i = 0;
    while i < s.visual.len() {
        let cluster = s.visual[i].cluster;
        let mut j = i + 1;
        while j < s.visual.len() && s.visual[j].cluster == cluster {
            j += 1;
        }
        if s.visual[i].src > s.visual[j - 1].src {
            s.visual[i..j].reverse();
        }
        i = j;
    }
    out.extend(s.visual.iter().map(|it| it.ch));
}

/// Правило L1: пробелы и изоляты перед разделителем и в конце строки — на уровень
/// абзаца (удаляемые X9 и BN прозрачны). Затем невидимки наследуют уровень
/// предыдущего символа, чтобы остаться рядом с ним при L2.
fn reset_trailing_levels(items: &mut [Item], para_level: u8, clusters: bool) {
    let mut reset = true;
    for it in items.iter_mut().rev() {
        match it.class {
            BidiClass::B | BidiClass::S => {
                reset = true;
                it.level = para_level;
            }
            BidiClass::WS
            | BidiClass::FSI
            | BidiClass::LRI
            | BidiClass::RLI
            | BidiClass::PDI
            | BidiClass::BN => {
                if reset {
                    it.level = para_level;
                }
            }
            c if is_removed_by_x9(c) => {
                if reset {
                    it.level = para_level;
                }
            }
            _ => reset = false,
        }
    }
    let mut prev = para_level;
    for it in items.iter_mut() {
        if matches!(it.class, BidiClass::BN) || is_removed_by_x9(it.class) {
            it.level = prev;
        }
        prev = it.level;
    }
    if clusters {
        // L1 мог сбросить основу кластера (пробел + метка): кластер снова одного уровня.
        // `items[k].src == k`, `cluster` — номер первого символа кластера.
        for k in 0..items.len() {
            let first = items[k].cluster;
            if first != k {
                items[k].level = items[first].level;
            }
        }
    }
}

/// Правило L2: от наибольшего уровня до наименьшего нечётного развернуть все
/// последовательности с уровнем не ниже текущего. Не более 126 проходов.
fn reorder(items: &mut [Item]) {
    let Some(max) = items.iter().map(|it| it.level).max() else {
        return;
    };
    let Some(min_odd) = items.iter().map(|it| it.level).filter(|l| l % 2 == 1).min() else {
        return;
    };
    for level in (min_odd..=max).rev() {
        let mut i = 0;
        while i < items.len() {
            if items[i].level < level {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < items.len() && items[j].level >= level {
                j += 1;
            }
            items[i..j].reverse();
            i = j;
        }
    }
}

/// Зеркальный символ (L4) или сам символ.
fn mirrored(c: char) -> char {
    mirror::MIRROR
        .binary_search_by_key(&c, |&(a, _)| a)
        .map_or(c, |i| mirror::MIRROR[i].1)
}

/// Порядок символов абзаца после L1/L2, до разворота RTL-групп: номера исходных
/// символов в визуальном порядке без удаляемых X9 и BN (формат поля 4 в
/// `BidiCharacterTest.txt`).
#[cfg(test)]
fn logical_to_visual(text: &str, base: Option<Direction>) -> Vec<usize> {
    let mut items = Vec::new();
    analyze(text, base, &mut items, false);
    items
        .iter()
        .filter(|it| !is_removed_by_x9(it.class) && it.class != BidiClass::BN)
        .map(|it| it.src)
        .collect()
}
