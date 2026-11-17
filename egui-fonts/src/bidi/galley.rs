//! Двунаправленный текст на уровне `Galley`: раскладка логического текста штатным
//! epaint (перенос, шейпинг, кернинг), затем перестановка по UAX #9 для **каждой строки
//! после переноса** (правила L1/L2 действуют на строки, а не на абзацы).
//!
//! # Что делает [`layout`]
//!
//! 1. `LayoutJob` кладётся в epaint как есть: `job.text` остаётся логическим, поэтому
//!    индексы курсора, выделения и буфера `TextEdit` — логические.
//! 2. Для каждой строки `Row` по `glyph.chr` восстанавливается, какому символу какие
//!    глифы принадлежат. epaint 0.37 нумерует глифы RTL-прогона **не по символам**:
//!    глифы идут в визуальном порядке, а после прогона `layout_shaped_run` дописывает
//!    нулевые «хвостовые» глифы-дубли (`glyphs.len() > chars().count()`; измерено, Ruling
//!    B8 в `design.md` изменения `egui-fonts-bidi-galley`). Разбор знает эту схему и
//!    проверяет себя: если глифы не сошлись с текстом, возвращается исходный `Galley` и
//!    причина ([`Refusal::GlyphStructure`]), а не искажённый результат.
//! 3. Для строки считаются уровни (X1–I2 — по абзацу; L1 — по строке: пробелы в конце
//!    строки получают уровень абзаца) и порядок L2. Кластеры графем и лигатуры (`لا`)
//!    остаются цельными («коробка» = символы с общими глифами).
//! 4. Квады глифов в меше строки переставляются по x (вершины переносятся целиком:
//!    курсивные, цветные emoji и глифы с метками — тоже), а в `Row::glyphs` строится ровно
//!    **один глиф на символ в логическом порядке** — как ждёт `TextEdit`, который
//!    epaint в RTL-прогонах сбивает дублями. Зеркальные скобки на нечётных уровнях
//!    берутся из пробной раскладки зеркального символа тем же форматом.
//! 5. RTL-абзацы при `align_rtl_paragraphs` прижимаются вправо (сдвиг `PlacedRow::pos.x`,
//!    пересчёт `Galley::rect`/`mesh_bounds`).
//!
//! # Курсор и выделение (что точно, что приближённо)
//!
//! `Row::x_offset(i)` = `glyphs[i].pos.x`. Слой кладёт туда границу «перед символом
//! `i`» в визуальных координатах: левый край символа на чётном уровне, правый — на
//! нечётном. Поэтому:
//!
//! * **Точно:** отрисовка курсора по логическому индексу; клавиши (стрелки влево/вправо
//!   двигают *логический* индекс; Home/End — начало/конец логической строки, для RTL —
//!   справа/слева), ввод, Backspace/Delete, IME, копирование; цвет выделенного текста (меняются вершины логических глифов);
//!   прямоугольник выделения в чисто-LTR строке и в чисто-RTL строке.
//! * **Приближённо:** в смешанной строке выделение рисуется одним прямоугольником между
//!   границами концов (egui рисует выделение одним прямоугольником), а не набором
//!   визуальных отрезков; то же для подчёркивания выделения.
//! * **Неверно в RTL:** попадание мышью и стрелки вверх/вниз (`Row::char_at` через
//!   `Galley::cursor_from_pos` и `cursor_up_one_row`/`cursor_down_one_row`) монотонны по x
//!   при любых `pos.x`/`advance_width`, а в RTL логический индекс убывает слева направо;
//!   поправить это можно только в egui (доказательство — Ruling B9). Слой подбирает центры
//!   глифов так, что щелчок в RTL-слове попадает на границу его начала (правый край), а не
//!   в случайное место. Перетаскивание выделения мышью в RTL-тексте поэтому грубое.
//! * Конец логической строки RTL-абзаца: `x_offset(len)` — `row.size.x` (правый край),
//!   а визуально конец слева; курсор в самом конце RTL-строки рисуется справа.
//!
//! # Отказы
//!
//! [`Outcome::Refused`] с причиной ([`Refusal`]) вместо молчаливой порчи, когда сдвиг
//! небезопасен: обрезка `max_rows` (elide), `justify`, выравнивание не по левому краю
//! (`halign`), фон/подчёркивание/зачёркивание секций (рисуются отдельно от глифов),
//! `leading_space`, `break_on_newline = false`, разделители абзаца кроме `\n`, слово,
//! разорванное переносом посреди RTL-прогона, основной шрифт, склеивающий слова RTL в один
//! прогон (Cascadia, Arial: направление прогона по первой букве, граница слов теряется),
//! иврит вплотную к арабскому, ZWJ внутри арабского слова, LTR-лигатура на нечётном уровне
//! (`->` у Inter — глиф-стрелка: сдвиг показал бы её в обратную сторону; `calt`-лигатуры
//! Cascadia/Fira Code/JetBrains Mono — «распорка» и глиф поверх соседней ячейки). Во всех случаях в [`Laid::galley`] лежит исходная штатная раскладка.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use super::{
    Direction, Item, build_items, has_rtl_script, mirrored, needs_bidi, reorder,
    reset_trailing_levels,
};
use egui::epaint::text::ByteRangeExt as _;
use egui::epaint::{Mesh, Vertex};
use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Color32, Context, FontId, Galley, Id, Pos2, Stroke, TextBuffer, Ui, Vec2};

/// Базовое направление абзацев.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Base {
    /// По первому сильному символу каждого абзаца (P2–P3); без сильных — слева направо.
    #[default]
    Auto,
    /// Все абзацы слева направо.
    Ltr,
    /// Все абзацы справа налево (интерфейс на иврите/арабском).
    Rtl,
}

impl Base {
    fn direction(self) -> Option<Direction> {
        match self {
            Self::Auto => None,
            Self::Ltr => Some(Direction::Ltr),
            Self::Rtl => Some(Direction::Rtl),
        }
    }
}

impl From<Direction> for Base {
    fn from(d: Direction) -> Self {
        match d {
            Direction::Ltr => Self::Ltr,
            Direction::Rtl => Self::Rtl,
        }
    }
}

/// Параметры [`layout`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BidiOptions {
    /// Базовое направление абзацев.
    pub base: Base,
    /// Прижимать строки RTL-абзацев вправо (по ширине переноса, а без переноса — по
    /// самой широкой строке). Для `TextEdit` с этим слоем `halign` задания оставляйте
    /// левым (по умолчанию).
    pub align_rtl_paragraphs: bool,
}

impl Default for BidiOptions {
    fn default() -> Self {
        Self {
            base: Base::Auto,
            align_rtl_paragraphs: true,
        }
    }
}

/// Почему слой вернул штатную раскладку без перестановки.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Текст обрезан (`TextWrapping::max_rows`): построчное соответствие символам потеряно.
    Elided,
    /// `LayoutJob::justify`: пробелы растянуты по ширине.
    Justify,
    /// `LayoutJob::halign` не левое: строки уже смещены по логическим границам.
    Halign,
    /// Секция с `leading_space` (отступ первой строки).
    LeadingSpace,
    /// Фон, подчёркивание или зачёркивание: рисуются по логическим позициям глифов.
    Decorations,
    /// `break_on_newline = false`: `\n` — обычный глиф.
    NoBreakOnNewline,
    /// Разделитель абзаца кроме `\n` (`\r`, `U+0085`, `U+2029`, `\x1C`–`\x1E`).
    ParagraphSeparator,
    /// Глифы строки не сошлись с текстом по схеме epaint 0.37 (слово разорвано переносом
    /// посреди RTL-прогона, основной шрифт склеивает слова RTL в один прогон и т. п.).
    GlyphStructure {
        /// Номер строки `Galley`.
        row: usize,
        /// Номер символа абзаца, на котором разбор остановился.
        char_in_paragraph: usize,
    },
    /// Сумма символов строк не равна длине текста или число квадов не сошлось с мешем.
    Inconsistent,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Elided => f.write_str("text is elided (max_rows)"),
            Self::Justify => f.write_str("justify is not supported"),
            Self::Halign => f.write_str("only Align::LEFT halign is supported"),
            Self::LeadingSpace => f.write_str("section leading_space is not supported"),
            Self::Decorations => {
                f.write_str("background/underline/strikethrough sections are not supported")
            }
            Self::NoBreakOnNewline => f.write_str("break_on_newline = false is not supported"),
            Self::ParagraphSeparator => {
                f.write_str("paragraph separators other than \\n are not supported")
            }
            Self::GlyphStructure {
                row,
                char_in_paragraph,
            } => write!(
                f,
                "row {row}: glyphs do not match the text at paragraph char {char_in_paragraph} \
                 (word split inside an RTL run, or a primary font that joins RTL words into one run)"
            ),
            Self::Inconsistent => f.write_str("row glyph counts are inconsistent with the text"),
        }
    }
}

impl std::error::Error for Refusal {}

/// Что сделал [`layout`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Текст не требует bidi (быстрый путь): тот же `Arc<Galley>`, что вернул epaint.
    Unchanged,
    /// Строки переставлены по UAX #9, `Row::glyphs` — по одному глифу на символ.
    Reordered,
    /// Небезопасно — штатная раскладка epaint, причина внутри.
    Refused(Refusal),
}

/// Результат [`layout`].
#[derive(Clone, Debug)]
pub struct Laid {
    /// Раскладка: исходная при [`Outcome::Unchanged`]/[`Outcome::Refused`].
    pub galley: Arc<Galley>,
    /// Что сделано.
    pub outcome: Outcome,
}

/// Раскладка с bidi после переноса. См. модуль. Результат кешируется (до 64 записей на
/// контекст, ключ — `Arc` штатной раскладки epaint и параметры): повторный вызов с тем
/// же заданием — без выделений сверх того, что делает сам egui при `layout_job`. Запись,
/// чью штатную раскладку epaint уже вытеснил (кадр без использования), удаляется при
/// следующем промахе: кеш не держит устаревшие раскладки большого документа.
pub fn layout(ctx: &Context, job: LayoutJob, options: &BidiOptions) -> Laid {
    let needs = (options.base == Base::Rtl && !job.text.is_empty()) || needs_bidi(&job.text);
    let source = ctx.fonts_mut(|f| f.layout_job(job));
    if !needs {
        return Laid {
            galley: source,
            outcome: Outcome::Unchanged,
        };
    }
    let cache = cache(ctx);
    if let Some(hit) = cache.lock().ok().and_then(|mut c| c.get(&source, options)) {
        return hit;
    }
    let laid = match reflow(ctx, &source.job, &source, options) {
        Ok(galley) => Laid {
            galley: Arc::new(galley),
            outcome: Outcome::Reordered,
        },
        Err(why) => Laid {
            galley: Arc::clone(&source),
            outcome: Outcome::Refused(why),
        },
    };
    if let Ok(mut c) = cache.lock() {
        c.put(source, *options, laid.clone());
    }
    laid
}

/// Замыкание для `TextEdit::layouter`: логический буфер раскладывается как в
/// стандартном layouter `TextEdit` (`LayoutJob::simple`, `line_height` с учётом
/// `extra_text_line_spacing`, хвостовые пробелы сохраняются), затем применяется [`layout`].
///
/// ```no_run
/// # use egui_fonts::bidi::{BidiOptions, layouter};
/// # fn ui(ui: &mut egui::Ui, text: &mut String) {
/// let mut layouter = layouter(
///     BidiOptions::default(),
///     egui::FontId::proportional(16.0),
///     ui.visuals().text_color(),
/// );
/// ui.add(egui::TextEdit::multiline(text).layouter(&mut layouter));
/// # }
/// ```
pub fn layouter(
    options: BidiOptions,
    font_id: FontId,
    color: Color32,
) -> impl FnMut(&Ui, &dyn TextBuffer, f32) -> Arc<Galley> {
    text_edit_layouter(options, font_id, color, false)
}

/// То же для `TextEdit::singleline`: без переноса (штатный layouter однострочного поля
/// не переносит, а `TextEdit` передаёт layouter конечную ширину — [`layouter`] перенёс бы
/// длинную строку на несколько строк; ревью). RTL-строка одна и потому не сдвигается
/// вправо внутри поля: для RTL-текста задайте полю `.horizontal_align(egui::Align::RIGHT)`
/// (например, по [`base_direction`](super::base_direction)).
///
/// ```no_run
/// # use egui_fonts::bidi::{BidiOptions, singleline_layouter};
/// # fn ui(ui: &mut egui::Ui, text: &mut String) {
/// let mut layouter = singleline_layouter(
///     BidiOptions::default(),
///     egui::FontId::proportional(16.0),
///     ui.visuals().text_color(),
/// );
/// ui.add(egui::TextEdit::singleline(text).layouter(&mut layouter));
/// # }
/// ```
pub fn singleline_layouter(
    options: BidiOptions,
    font_id: FontId,
    color: Color32,
) -> impl FnMut(&Ui, &dyn TextBuffer, f32) -> Arc<Galley> {
    text_edit_layouter(options, font_id, color, true)
}

fn text_edit_layouter(
    options: BidiOptions,
    font_id: FontId,
    color: Color32,
    singleline: bool,
) -> impl FnMut(&Ui, &dyn TextBuffer, f32) -> Arc<Galley> {
    move |ui: &Ui, buf: &dyn TextBuffer, wrap_width: f32| {
        // Однострочное поле: без переноса; `break_on_newline` оставлен (в отличие от
        // `LayoutJob::simple_singleline`), иначе слой отказался бы (`NoBreakOnNewline`), а
        // `\n` однострочный `TextEdit` при вводе и так не пропускает.
        let wrap_width = if singleline {
            f32::INFINITY
        } else {
            wrap_width
        };
        let mut job =
            LayoutJob::simple(buf.as_str().to_owned(), font_id.clone(), color, wrap_width);
        job.keep_trailing_whitespace = true;
        let row_height = ui.fonts_mut(|f| f.row_height(&font_id));
        let line_height = row_height + ui.spacing().extra_text_line_spacing;
        for section in &mut job.sections {
            section.format.line_height = Some(line_height);
        }
        layout(ui.ctx(), job, &options).galley
    }
}

// --- кеш ---------------------------------------------------------------------------------

const CACHE_CAPACITY: usize = 64;

struct Entry {
    /// Штатная раскладка epaint: пока она та же (`Arc::ptr_eq`), результат верен; её смена
    /// (другой ppp, атлас, текст) даёт промах.
    source: Arc<Galley>,
    options: BidiOptions,
    laid: Laid,
    used: u64,
}

impl Entry {
    /// Сколько ссылок на `source` держит сама запись (при отказе `laid.galley` — та же).
    fn own_refs(&self) -> usize {
        1 + usize::from(Arc::ptr_eq(&self.laid.galley, &self.source))
    }
}

#[derive(Default)]
struct Cache {
    entries: Vec<Entry>,
    tick: u64,
}

impl Cache {
    fn get(&mut self, source: &Arc<Galley>, options: &BidiOptions) -> Option<Laid> {
        self.tick += 1;
        let tick = self.tick;
        let e = self
            .entries
            .iter_mut()
            .find(|e| Arc::ptr_eq(&e.source, source) && e.options == *options)?;
        e.used = tick;
        Some(e.laid.clone())
    }

    fn put(&mut self, source: Arc<Galley>, options: BidiOptions, laid: Laid) {
        self.tick += 1;
        // Мёртвые записи: штатную раскладку держим только мы (epaint вытеснил её из своего
        // кеша после кадра без использования) — она больше не вернётся, попадания не будет.
        // Ревью: без этого при наборе в большом `TextEdit` кеш держал до 64 устаревших
        // раскладок всего документа (исходная + переставленная) до вытеснения по LRU.
        self.entries
            .retain(|e| Arc::strong_count(&e.source) > e.own_refs());
        let entry = Entry {
            source,
            options,
            laid,
            used: self.tick,
        };
        if self.entries.len() < CACHE_CAPACITY {
            self.entries.push(entry);
        } else if let Some(oldest) = self.entries.iter_mut().min_by_key(|e| e.used) {
            *oldest = entry;
        }
    }
}

fn cache(ctx: &Context) -> Arc<Mutex<Cache>> {
    let id = Id::unique("egui_fonts::bidi::galley_cache");
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(id, || Arc::new(Mutex::new(Cache::default())))
            .clone()
    })
}

// --- разбор строки -----------------------------------------------------------------------

type Glyph = egui::epaint::text::Glyph;

/// Символы с общими глифами: кластер графемы или лигатура. Диапазоны — номера символов
/// абзаца; глифы — диапазон в `Row::glyphs` исходной строки.
#[derive(Clone, Copy, Debug)]
struct Bx {
    lo: usize,
    hi: usize,
    g0: usize,
    g1: usize,
    /// Порядок слева направо в исходной раскладке epaint.
    rank: usize,
    /// Лигатура LTR-прогона из нескольких графем (`->` у Inter — один глиф-стрелка и
    /// нулевой дубль `>`): на нечётном уровне её нельзя ни развернуть, ни отзеркалить.
    ligature: bool,
}

/// У глифа есть квад в меше.
fn has_quad(g: &Glyph) -> bool {
    !g.uv_rect.is_nothing()
}

/// Дубль нулевой ширины, который epaint дописывает после RTL-прогона.
fn is_tail_junk(g: &Glyph) -> bool {
    g.advance_width == 0.0 && !has_quad(g)
}

/// Символы, которым epaint может не дать глиф (невидимые управляющие).
fn may_have_no_glyph(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{061C}'
    )
}

/// Слева-направо: один символ — глиф(ы) подряд (метки-дубли нулевой ширины — тоже его).
fn parse_ltr_char(g: &[Glyph], q: &mut usize, items: &[Item], i: usize) -> Option<(usize, usize)> {
    let c = items[i].ch;
    if let Some(first) = g.get(*q)
        && first.chr == c
    {
        let start = *q;
        *q += 1;
        let next_same = items.get(i + 1).is_some_and(|n| n.ch == c);
        while !next_same
            && let Some(extra) = g.get(*q)
            && extra.chr == c
            && extra.advance_width == 0.0
        {
            *q += 1;
        }
        return Some((start, *q));
    }
    may_have_no_glyph(c).then_some((*q, *q))
}

/// RTL-прогон `items[lo..hi]` (одно письмо, направление справа налево, одна грань):
/// глифы идут в визуальном порядке (с конца логического текста), затем epaint дописывает
/// хвост — символы прогона после первых `g_last` в логическом порядке. Коробки
/// добавляются в порядке слева направо; возвращается позиция после хвоста.
fn parse_rtl(
    g: &[Glyph],
    mut q: usize,
    items: &[Item],
    lo: usize,
    hi: usize,
    out: &mut Vec<Bx>,
) -> Option<usize> {
    let mut i = hi;
    while i > lo {
        let first = g.get(q)?;
        let c = items[i - 1].ch;
        // Глифы с chr == c подряд (метки нулевой ширины с квадом — того же символа).
        let run_end = |from: usize, chr: char| {
            let mut e = from;
            while let Some(x) = g.get(e)
                && x.chr == chr
                && (x.advance_width > 0.0 || has_quad(x))
            {
                e += 1;
            }
            e
        };
        if may_have_no_glyph(c) && first.chr == c && is_tail_junk(first) {
            // Невидимка посреди прогона со своим нулевым глифом без квада (ZWNJ в персидском
            // `می‌خواهم`). Ревью: раньше такая строка давала отказ. Невидимку без своего
            // глифа (ZWJ в кластере основы: глиф с `chr` основы) не трогать — её разбирает
            // ветка лигатуры (найдено оракулом на `يف` + ZWJ).
            out.push(bx(i - 1, i, q, q + 1));
            i -= 1;
            q += 1;
        } else if first.chr == c && (first.advance_width > 0.0 || has_quad(first)) {
            // Повторы одной буквы подряд (`בב`) — столько же баз с ненулевой шириной.
            let mut r = 1;
            while i > lo + r && items[i - 1 - r].ch == c {
                r += 1;
            }
            let e = run_end(q, c);
            if r == 1 {
                out.push(bx(i - 1, i, q, e));
                i -= 1;
            } else {
                let bases = g[q..e].iter().filter(|x| x.advance_width > 0.0).count();
                if bases != r {
                    return None;
                }
                // Метки нулевой ширины принадлежат базе, за которой идут.
                let (mut start, mut k) = (q, 0);
                for (n, x) in g[q..e].iter().enumerate() {
                    if x.advance_width > 0.0 {
                        out.push(bx(i - 1 - k, i - k, start, q + n + 1));
                        start = q + n + 1;
                        k += 1;
                    }
                }
                if start < e {
                    out.last_mut()?.g1 = e;
                }
                i -= r;
            }
            q = e;
        } else {
            // Лигатура: один глиф на несколько символов (`لا`) — chr первого символа.
            let k = (1..=3).find(|&k| i > lo + k && items[i - 1 - k].ch == first.chr)?;
            let e = run_end(q, first.chr);
            out.push(bx(i - 1 - k, i, q, e));
            i -= k + 1;
            q = e;
        }
    }
    // Хвост-дубли: `n - g_last` нулевых глифов с символами прогона после первых `g_last`.
    let n = hi - lo;
    let last = out.last()?;
    let from_box = last.g1 - last.g0;
    for g_last in [from_box, 1] {
        let tail = n.saturating_sub(g_last);
        let ok = (0..tail).all(|t| {
            g.get(q + t)
                .is_some_and(|x| is_tail_junk(x) && x.chr == items[lo + g_last + t].ch)
        });
        if ok {
            return Some(q + tail);
        }
    }
    None
}

fn bx(lo: usize, hi: usize, g0: usize, g1: usize) -> Bx {
    Bx {
        lo,
        hi,
        g0,
        g1,
        rank: 0,
        ligature: false,
    }
}

/// Конец группы символов одного RTL-письма (как режет прогоны эпаинт-схема B1).
fn group_end(items: &[Item], i: usize) -> usize {
    let kind = items[i].rtl_shaped;
    let mut j = i + 1;
    while j < items.len() && items[j].rtl_shaped == kind {
        j += 1;
    }
    j
}

struct Para<'a> {
    text: &'a str,
    /// Символы с уровнями; пусто у абзаца без bidi (`needs == false`).
    items: Vec<Item>,
    level: u8,
    /// Абзац требует перестановки. Абзац без RTL (при базе не `Rtl`) остаётся строками
    /// epaint как есть: в TextEdit большого документа правка не пересобирает его строки.
    needs: bool,
    chars: usize,
}

/// Строка разобрана: коробки в порядке слева направо (исходный визуальный порядок epaint).
struct ParsedRow {
    boxes: Vec<Bx>,
    chars: usize,
}

fn parse_row(
    g: &[Glyph],
    items: &[Item],
    offset: usize,
    ends_with_newline: bool,
) -> Result<ParsedRow, usize> {
    let mut boxes: Vec<Bx> = Vec::new();
    let (mut q, mut i) = (0, offset);
    let mut ltr_until = 0;
    while q < g.len() {
        if i >= items.len() {
            return Err(i);
        }
        if items[i].rtl_shaped.is_some() && i >= ltr_until {
            let hi = group_end(items, i);
            if items[i..hi].iter().any(|it| has_rtl_script(it.ch)) {
                let save = boxes.len();
                if let Some(nq) = parse_rtl(g, q, items, i, hi, &mut boxes) {
                    q = nq;
                    i = hi;
                    continue;
                }
                boxes.truncate(save);
                // RTL-буквы в LTR-прогоне (первая буква прогона — латиница): глифы идут
                // как символы. Не пробовать RTL-разбор на остатке группы.
            }
            ltr_until = hi;
        }
        let (g0, g1) = parse_ltr_char(g, &mut q, items, i).ok_or(i)?;
        match boxes.last_mut() {
            // Кластер графемы: метки и продолжения — в коробку основы.
            Some(b) if b.hi == i && items[i].cluster == b.lo && b.lo != i => {
                b.hi = i + 1;
                b.g1 = g1.max(b.g1);
            }
            // Продолжение лигатуры: у видимого символа только нулевой глиф без квада
            // (epaint дописал его за кластером из нескольких символов, `->` → `→`).
            Some(b)
                if b.hi == i
                    && g0 < g1
                    && g[g0..g1].iter().all(is_tail_junk)
                    && !may_have_no_glyph(items[i].ch)
                    && !is_ws(items[i].ch) =>
            {
                b.hi = i + 1;
                b.g1 = g1.max(b.g1);
                b.ligature = true;
            }
            _ => boxes.push(bx(i, i + 1, g0, g1)),
        }
        i += 1;
    }
    let chars = i - offset;
    if ends_with_newline && i != items.len() {
        return Err(i);
    }
    // Порядок слева направо: разбор шёл слева направо, но RTL-коробки добавлены в визуальном
    // порядке прогона, так что номер в векторе и есть исходный ранг.
    for (rank, b) in boxes.iter_mut().enumerate() {
        b.rank = rank;
    }
    Ok(ParsedRow { boxes, chars })
}

// --- перестановка ------------------------------------------------------------------------

fn round_to(v: f32, ppp: f32) -> f32 {
    (v * ppp).round() / ppp
}

fn floor_to(v: f32, ppp: f32) -> f32 {
    (v * ppp).floor() / ppp
}

/// Вершины зеркального символа относительно позиции его глифа.
struct MirrorQuad {
    rel: [Vertex; 4],
    /// Позиция глифа пробной раскладки (чтобы вершины стали относительными).
    origin: Pos2,
}

fn mirror_probe(ctx: &Context, ch: char, format: &TextFormat) -> Option<MirrorQuad> {
    let probe =
        ctx.fonts_mut(|f| f.layout_job(LayoutJob::single_section(ch.to_string(), format.clone())));
    let row = &probe.rows.first()?.row;
    let glyph = row.glyphs.first()?;
    if row.glyphs.len() != 1 || !has_quad(glyph) {
        return None;
    }
    let fv = glyph.first_vertex as usize;
    let verts = row.visuals.mesh.vertices.get(fv..fv + 4)?;
    Some(MirrorQuad {
        rel: [verts[0], verts[1], verts[2], verts[3]],
        origin: glyph.pos,
    })
}

fn is_ws(c: char) -> bool {
    c.is_whitespace()
}

#[expect(
    clippy::too_many_lines,
    reason = "один проход: разбор, порядок, сборка меша"
)]
fn reflow(
    ctx: &Context,
    job: &LayoutJob,
    source: &Galley,
    options: &BidiOptions,
) -> Result<Galley, Refusal> {
    // 1. Что сдвигать небезопасно.
    if source.elided {
        return Err(Refusal::Elided);
    }
    if job.justify {
        return Err(Refusal::Justify);
    }
    if job.halign != Align::LEFT {
        return Err(Refusal::Halign);
    }
    if !job.break_on_newline {
        return Err(Refusal::NoBreakOnNewline);
    }
    for s in &job.sections {
        if s.leading_space != 0.0 {
            return Err(Refusal::LeadingSpace);
        }
        let f = &s.format;
        if f.background != Color32::TRANSPARENT
            || f.underline != Stroke::NONE
            || f.strikethrough != Stroke::NONE
        {
            return Err(Refusal::Decorations);
        }
    }
    if job
        .text
        .chars()
        .any(|c| c != '\n' && super::is_paragraph_end(c))
    {
        return Err(Refusal::ParagraphSeparator);
    }

    // 2. Уровни по абзацам (X1–I2).
    let base = options.base.direction();
    let paras: Vec<Para> = job
        .text
        .split('\n')
        .map(|text| {
            let mut items = Vec::new();
            let needs = !text.is_empty() && (base == Some(Direction::Rtl) || needs_bidi(text));
            let level = if needs {
                build_items(text, base, &mut items, true)
            } else {
                0
            };
            let chars = if needs {
                items.len()
            } else {
                text.chars().count()
            };
            Para {
                text,
                items,
                level,
                needs,
                chars,
            }
        })
        .collect();
    let ppp = source.pixels_per_point;

    // 3. Разбор и перестановка строк.
    let mut galley = source.clone();
    let (mut pi, mut offset) = (0usize, 0usize);
    let mut global_start: Vec<usize> = Vec::with_capacity(paras.len());
    let mut acc = 0;
    for p in &paras {
        global_start.push(acc);
        acc += p.chars + 1;
    }
    let char_bytes: Vec<usize> = job.text.char_indices().map(|(b, _)| b).collect();
    let mut mirrors: HashMap<(char, usize), Option<MirrorQuad>> = HashMap::new();
    let mut aligns: Vec<(usize, bool)> = Vec::new();
    let mut para_byte = 0;
    for (ri, placed) in galley.rows.iter_mut().enumerate() {
        let para = paras.get(pi).ok_or(Refusal::Inconsistent)?;
        let src_row = &source.rows[ri];
        let g = &src_row.row.glyphs;
        if !para.needs {
            // Абзац без RTL: у epaint глиф на символ в логическом порядке — строка та же
            // (`Arc<Row>` не клонируется). Проверка дешёвая: символы глифов = текст.
            let rest = para.text.get(para_byte..).unwrap_or_default();
            let mut bytes = 0;
            let same = g.len() <= para.chars - offset
                && g.iter().zip(rest.chars()).all(|(x, c)| {
                    bytes += c.len_utf8();
                    x.chr == c
                })
                && (!src_row.ends_with_newline || offset + g.len() == para.chars);
            if !same {
                return Err(Refusal::GlyphStructure {
                    row: ri,
                    char_in_paragraph: offset,
                });
            }
            aligns.push((ri, false));
            offset += g.len();
            para_byte += bytes;
            if src_row.ends_with_newline {
                pi += 1;
                offset = 0;
                para_byte = 0;
            }
            continue;
        }
        let parsed = parse_row(g, &para.items, offset, src_row.ends_with_newline).map_err(|c| {
            Refusal::GlyphStructure {
                row: ri,
                char_in_paragraph: c,
            }
        })?;
        let n = parsed.chars;
        let rtl_para = para.level % 2 == 1;

        // Уровни строки: L1 по строке, затем L2 по коробкам.
        let mut row_items: Vec<Item> = para.items[offset..offset + n].to_vec();
        for (k, it) in row_items.iter_mut().enumerate() {
            it.src = k;
            it.cluster = it.cluster.saturating_sub(offset).min(k);
        }
        reset_trailing_levels(&mut row_items, para.level, true);
        let mut logical: Vec<Bx> = parsed.boxes.clone();
        logical.sort_by_key(|b| b.lo);
        let mut box_items: Vec<Item> = logical
            .iter()
            .enumerate()
            .map(|(k, b)| {
                let mut it = row_items[b.lo - offset];
                it.src = k;
                it
            })
            .collect();
        let levels: Vec<u8> = box_items.iter().map(|it| it.level).collect();
        // Лигатура LTR на нечётном уровне (`->` между словами иврита): правильная картинка —
        // развёрнутая и отзеркаленная пара (`<-`), а глиф лигатуры — стрелка в обратную
        // сторону. Сдвиг квадов этого не исправит — отказ (ревью, найдено оракулом).
        // То же для лигатур программистских шрифтов через `calt` (Cascadia, Fira Code,
        // JetBrains Mono: `<$`, `=>`): один символ получает пустой глиф-«распорку» с шириной,
        // соседний — глиф всей лигатуры, нарисованный поверх ячейки распорки. Развернуть пару
        // значит разорвать картинку (найдено оракулом: `<$` на нечётном уровне терял `$`).
        let spacer = |b: &Bx| {
            (b.lo..b.hi).any(|c| {
                let ch = para.items[c].ch;
                !is_ws(ch) && !may_have_no_glyph(ch)
            }) && g[b.g0..b.g1].iter().all(|x| !has_quad(x))
                && g[b.g0..b.g1].iter().any(|x| x.advance_width > 0.0)
        };
        if let Some((k, _)) = logical
            .iter()
            .enumerate()
            .find(|(k, b)| levels[*k] % 2 == 1 && (b.ligature || spacer(b)))
        {
            return Err(Refusal::GlyphStructure {
                row: ri,
                char_in_paragraph: logical[k].lo,
            });
        }
        reorder(&mut box_items);
        let visual: Vec<usize> = box_items.iter().map(|it| it.src).collect();

        // Размеры коробок в исходной раскладке.
        let width = |b: &Bx| g[b.g0..b.g1].iter().map(|x| x.advance_width).sum::<f32>();
        let src_start = |b: &Bx| {
            g[b.g0..b.g1]
                .iter()
                .map(|x| x.pos.x)
                .reduce(f32::min)
                .or_else(|| g.get(b.g0).map(|x| x.pos.x))
                .or_else(|| g.last().map(|x| x.max_x()))
                .unwrap_or(0.0)
        };
        // Новые начала: смежные в исходной раскладке коробки идут одним сдвигом, чтобы
        // сохранить расстояния epaint (кернинг, метки) между ними.
        let mut delta = vec![0.0_f32; logical.len()];
        let mut cursor = 0.0_f32;
        let mut prev_rank: Option<usize> = None;
        let mut cur_delta = 0.0;
        let mut starts = vec![0.0_f32; logical.len()];
        for &k in &visual {
            let b = &logical[k];
            let s = src_start(b);
            if prev_rank.is_none_or(|r| r + 1 != b.rank) {
                cur_delta = round_to(cursor - s, ppp);
            }
            delta[k] = cur_delta;
            starts[k] = s + cur_delta;
            // Точный курсор (без округления): ошибка не копится от коробки к коробке.
            cursor += width(b);
            prev_rank = Some(b.rank);
        }
        // Первый не-пробельный символ строки — в нуле (как `halign_and_justify_row`).
        let ch_of = |c: usize| para.items[c].ch;
        let first_ink = visual
            .iter()
            .find(|&&k| (logical[k].lo..logical[k].hi).any(|c| !is_ws(ch_of(c))));
        let shift = first_ink.map_or(0.0, |&k| round_to(starts[k], ppp));
        for d in &mut delta {
            *d -= shift;
        }
        for s in &mut starts {
            *s -= shift;
        }

        // Новая строка: по одному глифу на символ в логическом порядке.
        let old = &src_row.row;
        let mut row = (**old).clone();
        let mut glyphs: Vec<Glyph> = Vec::with_capacity(n);
        let mesh_old = &old.visuals.mesh;
        let gv = old.visuals.glyph_vertex_range.clone();
        let mut mesh = Mesh::default();
        mesh.texture_id = mesh_old.texture_id;
        mesh.vertices
            .extend_from_slice(&mesh_old.vertices[..gv.start]);
        let mut quads = 0;
        for (k, b) in logical.iter().enumerate() {
            let odd = levels[k] % 2 == 1;
            let w = width(b);
            let (left, right) = (starts[k], starts[k] + w);
            let primary = (b.g0..b.g1)
                .find(|&x| g[x].advance_width > 0.0)
                .or_else(|| (b.g0 < b.g1).then_some(b.g0))
                .and_then(|x| g.get(x).copied());
            let template = primary
                .or_else(|| g.last().copied())
                .or_else(|| old.glyphs.first().copied());
            let Some(template) = template else {
                return Err(Refusal::Inconsistent);
            };
            for c in b.lo..b.hi {
                let mut gl = template;
                gl.chr = ch_of(c);
                gl.pos.x = if (c == b.lo) == odd { right } else { left };
                gl.first_vertex = mesh.vertices.len() as u32;
                if c == b.lo {
                    gl.advance_width = w;
                    for src in &g[b.g0..b.g1] {
                        if !has_quad(src) {
                            continue;
                        }
                        let fv = src.first_vertex as usize;
                        let Some(verts) = mesh_old.vertices.get(fv..fv + 4) else {
                            return Err(Refusal::Inconsistent);
                        };
                        let mut quad = [verts[0], verts[1], verts[2], verts[3]];
                        for v in &mut quad {
                            v.pos.x += delta[k];
                        }
                        // Зеркальный символ на нечётном уровне — вершины из пробной раскладки.
                        // Только квад самой скобки: в коробке могут быть метки и ZWJ/ZWNJ
                        // её кластера (`(\u{64E}`, `[\u{200C}`) — ревью: раньше коробка из
                        // нескольких символов не зеркалилась вовсе.
                        let ch = ch_of(c);
                        let mirror = mirrored(ch);
                        if odd && mirror != ch && src.chr == ch && src.advance_width > 0.0 {
                            let byte = char_bytes[global_start[pi] + c];
                            let si = job
                                .sections
                                .partition_point(|s| s.byte_range.as_usize().end <= byte);
                            if let Some(section) = job.sections.get(si)
                                && let Some(m) = mirrors
                                    .entry((mirror, si))
                                    .or_insert_with(|| mirror_probe(ctx, mirror, &section.format))
                            {
                                for (v, r) in quad.iter_mut().zip(&m.rel) {
                                    v.pos = Pos2::new(
                                        src.pos.x + delta[k] + (r.pos.x - m.origin.x),
                                        src.pos.y + (r.pos.y - m.origin.y),
                                    );
                                    v.uv = r.uv;
                                }
                            }
                        }
                        mesh.vertices.extend_from_slice(&quad);
                        quads += 1;
                    }
                } else {
                    gl.advance_width = 0.0;
                    gl.uv_rect = Default::default();
                }
                glyphs.push(gl);
            }
        }
        if glyphs.len() != n || quads * 4 != gv.len() {
            return Err(Refusal::Inconsistent);
        }
        mesh.vertices
            .extend_from_slice(&mesh_old.vertices[gv.end..]);
        // Индексы: префикс (фон) и хвост (линии) как были, квады глифов — по порядку.
        let gi = old.visuals.glyph_index_start;
        mesh.indices.extend_from_slice(&mesh_old.indices[..gi]);
        for qd in 0..quads {
            let base = (gv.start + qd * 4) as u32;
            mesh.indices.extend_from_slice(&[
                base,
                base + 1,
                base + 2,
                base + 2,
                base + 1,
                base + 3,
            ]);
        }
        mesh.indices
            .extend_from_slice(mesh_old.indices.get(gi + quads * 6..).unwrap_or_default());
        row.glyphs = glyphs;
        row.visuals.mesh_bounds = mesh.calc_bounds();
        row.visuals.mesh = mesh;
        placed.row = Arc::new(row);
        aligns.push((ri, rtl_para));

        offset += n;
        if src_row.ends_with_newline {
            pi += 1;
            offset = 0;
            para_byte = 0;
        }
    }
    if pi + 1 != paras.len() || offset != paras[pi].chars {
        return Err(Refusal::Inconsistent);
    }

    // 4. Выравнивание RTL-абзацев вправо и пересчёт габаритов.
    if options.align_rtl_paragraphs && aligns.iter().any(|a| a.1) {
        let wrap = job.wrap.max_width;
        let target = if wrap.is_finite() {
            wrap
        } else {
            galley.rows.iter().map(|r| r.row.size.x).fold(0.0, f32::max)
        };
        for &(ri, rtl) in &aligns {
            if rtl {
                let placed = &mut galley.rows[ri];
                placed.pos.x = floor_to((target - placed.row.size.x).max(0.0), ppp);
            }
        }
    }
    let mut rect = galley.rect;
    let mut mesh_bounds = egui::Rect::NOTHING;
    for placed in &galley.rows {
        rect |= placed.rect();
        mesh_bounds |= placed
            .row
            .visuals
            .mesh_bounds
            .translate(Vec2::new(placed.pos.x, placed.pos.y));
    }
    galley.rect = rect;
    galley.mesh_bounds = mesh_bounds;
    Ok(galley)
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn refusal_has_a_readable_reason() {
        let r = Refusal::GlyphStructure {
            row: 2,
            char_in_paragraph: 7,
        };
        assert!(r.to_string().contains("row 2"));
        assert_eq!(BidiOptions::default().base, Base::Auto);
        assert!(BidiOptions::default().align_rtl_paragraphs);
    }
}
