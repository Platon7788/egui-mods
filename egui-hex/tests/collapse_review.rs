//! Ревью `collapse_holes`/копирования/подписей: бюджет обхода источника,
//! кэш под `holes_version`, контур выделения по кускам, `??` при копировании
//! через дырки, скроллбар по сжатому числу строк, ключ подсказки.

#![allow(unused_imports)]

mod common;

use std::cell::{Cell, RefCell};
use std::ops::Range;

use common::*;
use egui::{Color32, Event, Shape, Vec2};
use egui_hex::{
    BytesPerRow, CopyFormat, CopyRejection, FillError, HexLabels, HexSource, HexState, Pattern,
    Region, RegionKind, SearchQuery, eval_goto,
};

const W: f32 = 900.0;
const H: f32 = 400.0;

fn collapsing() -> Rig {
    let mut r = Rig::new(Vec2::new(W, H));
    r.cfg.collapse_holes = true;
    r
}

/// Разреженный источник со счётчиками обращений и изменяемыми регионами.
struct Counting {
    len: u64,
    base: u64,
    ranges: RefCell<Vec<Range<u64>>>,
    version: Cell<u64>,
    holes: Cell<u64>,
    /// Вызовов `readable_end` — их делает только обход регионов.
    walk_calls: Cell<u64>,
}

impl Counting {
    fn new(len: u64, ranges: Vec<Range<u64>>) -> Self {
        Self {
            len,
            base: 0x7000_0000,
            ranges: RefCell::new(ranges),
            version: Cell::new(0),
            holes: Cell::new(0),
            walk_calls: Cell::new(0),
        }
    }
    fn at(&self, off: u64) -> Option<Range<u64>> {
        let r = self.ranges.borrow();
        let i = r.partition_point(|x| x.start <= off);
        r[..i].last().filter(|x| off < x.end).cloned()
    }
}

impl HexSource for Counting {
    fn len(&self) -> u64 {
        self.len
    }
    fn base(&self) -> u64 {
        self.base
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> usize {
        let Some(r) = self.at(offset) else { return 0 };
        let n = (r.end - offset).min(out.len() as u64) as usize;
        for (i, b) in out[..n].iter_mut().enumerate() {
            *b = (offset + i as u64) as u8;
        }
        n
    }
    fn next_readable(&self, offset: u64) -> Option<u64> {
        let r = self.ranges.borrow();
        let i = r.partition_point(|x| x.start < offset);
        r.get(i).map(|x| x.start)
    }
    fn readable_end(&self, offset: u64) -> Option<u64> {
        self.walk_calls.set(self.walk_calls.get() + 1);
        self.at(offset).map(|r| r.end)
    }
    fn version(&self) -> u64 {
        self.version.get()
    }
    fn holes_version(&self) -> u64 {
        self.holes.get()
    }
}

fn three() -> Counting {
    Counting::new(0x20000, vec![0..0x100, 0x10000..0x10100, 0x1F000..0x1F100])
}

// ─── (1) Кэш обхода ─────────────────────────────────────────────────────

#[test]
fn data_version_bump_does_not_rewalk_the_source() {
    let src = three();
    let rig = collapsing();
    let mut st = HexState::new();
    rig.idle(&src, &mut st, 3);
    assert_eq!(st.geometry().unwrap().total_rows, 50);
    let walked = src.walk_calls.get();
    assert!(walked > 0);
    for _ in 0..5 {
        src.version.set(src.version.get() + 1);
        rig.idle(&src, &mut st, 2);
    }
    assert_eq!(
        src.walk_calls.get(),
        walked,
        "version() карту не пересобирает"
    );
    assert_eq!(st.geometry().unwrap().total_rows, 50);
}

#[test]
fn bpr_change_rebuilds_runs_without_touching_the_source() {
    let src = three();
    let mut rig = collapsing();
    let mut st = HexState::new();
    rig.idle(&src, &mut st, 3);
    let walked = src.walk_calls.get();
    assert_eq!(st.geometry().unwrap().bpr, 16);
    rig.cfg.bytes_per_row = BytesPerRow::Fixed(32);
    rig.idle(&src, &mut st, 3);
    assert_eq!(st.geometry().unwrap().bpr, 32);
    // 0x100/32 = 8 строк × 3 отрезка + 2 разделителя.
    assert_eq!(st.geometry().unwrap().total_rows, 8 * 3 + 2);
    assert_eq!(src.walk_calls.get(), walked, "смена bpr — чистый CPU");
}

/// Источник, читаемый целиком, но лгущий про конец отрезка.
struct Liar {
    len: u64,
    calls: Cell<u64>,
}

impl HexSource for Liar {
    fn len(&self) -> u64 {
        self.len
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> usize {
        self.calls.set(self.calls.get() + 1);
        if offset >= self.len {
            return 0;
        }
        out.fill(0xAA);
        out.len()
    }
    fn readable_end(&self, offset: u64) -> Option<u64> {
        self.calls.set(self.calls.get() + 1);
        Some(offset) // не больше начала — бессмыслица
    }
    fn next_readable(&self, offset: u64) -> Option<u64> {
        self.calls.set(self.calls.get() + 1);
        Some(offset)
    }
}

#[test]
fn nonsense_source_is_bounded_and_reports_incomplete() {
    // 4 ГиБ: по байту за вызов это миллиарды итераций.
    let src = Liar {
        len: 1 << 32,
        calls: Cell::new(0),
    };
    let rig = collapsing();
    let mut st = HexState::new();
    let t = std::time::Instant::now();
    let mut reports = 0;
    for _ in 0..20 {
        let f = rig.frame(&src, &mut st, vec![]);
        if f.ev.collapse_incomplete {
            reports += 1;
        }
    }
    assert_eq!(reports, 1, "о сдаче сообщается один раз");
    assert!(t.elapsed() < std::time::Duration::from_secs(5));
    // Ограничено тысячами вызовов, а не миллионами.
    assert!(src.calls.get() < 50_000, "{} вызовов", src.calls.get());
    // Показана обычная сетка.
    assert_eq!(st.geometry().unwrap().total_rows, (1u64 << 32) / 16);
}

/// «Читаемое» по `next_readable`, но `read` на странице 1 отказывает.
struct FlakyPage;

impl HexSource for FlakyPage {
    fn len(&self) -> u64 {
        0x4000
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> usize {
        if offset >= 0x4000 || (0x1000..0x2000).contains(&offset) {
            return 0;
        }
        let end = if offset < 0x1000 { 0x1000 } else { 0x4000 };
        let n = ((end - offset) as usize).min(out.len());
        out[..n].fill(7);
        n
    }
    fn readable_end(&self, offset: u64) -> Option<u64> {
        match offset {
            0..0x1000 => Some(0x1000),
            0x1000..0x2000 => None, // не знает про «плохую» страницу
            _ => Some(0x4000),
        }
    }
}

#[test]
fn failed_read_of_claimed_readable_offset_keeps_the_collapse() {
    let rig = collapsing();
    let mut st = HexState::new();
    let mut incomplete = false;
    for _ in 0..4 {
        incomplete |= rig
            .frame(&FlakyPage, &mut st, vec![])
            .ev
            .collapse_incomplete;
    }
    assert!(!incomplete, "одна плохая страница — не повод сдаваться");
    // 0x1000/16 = 256 строк + разделитель + 0x2000/16 = 512 строк.
    assert_eq!(st.geometry().unwrap().total_rows, 256 + 1 + 512);
}

// ─── (2) Регионы появились ──────────────────────────────────────────────

#[test]
fn goto_into_a_region_that_appeared_works_after_holes_version_bump() {
    let src = Counting::new(0x30000, vec![0..0x100, 0x10000..0x10100]);
    let rig = collapsing();
    let mut st = HexState::new();
    rig.idle(&src, &mut st, 3);
    // Региона 0x20000.. ещё нет: переход снапается к читаемому.
    st.goto_offset(0x20050);
    rig.idle(&src, &mut st, 3);
    assert_ne!(st.cursor_offset(), 0x20050);
    // Регион появился.
    src.ranges.borrow_mut().push(0x20000..0x20100);
    src.holes.set(1);
    rig.idle(&src, &mut st, 3);
    st.goto_offset(0x20050);
    rig.idle(&src, &mut st, 3);
    assert_eq!(st.cursor_offset(), 0x20050);
    assert!(st.viewport_offsets().unwrap().contains(&0x20050));
}

// ─── (3) Контур выделения по кускам ─────────────────────────────────────

#[test]
fn selection_outline_stays_out_of_separator_rows() {
    let src = three();
    let rig = collapsing();
    let mut st = HexState::new();
    rig.idle(&src, &mut st, 3);
    // Охватывает хвост первого отрезка, пропуск и начало второго.
    st.select_offsets(0xE0..0x10020);
    let f = rig.frame(&src, &mut st, vec![]);
    let g = st.geometry().unwrap().clone();
    let (first, frac) = st.drawn_scroll();
    // Дисплей: 0..16 данные, 16 — разделитель.
    let sep_top = g.row_y(first, frac, 16);
    let sep_bot = sep_top + g.row_h;
    let oc = rig.theme.selection_outline;
    let mut outline = 0;
    for sh in f.flat() {
        let ys: Vec<f32> = match &sh {
            Shape::LineSegment { points, stroke } if stroke.color == oc => {
                points.iter().map(|p| p.y).collect()
            }
            Shape::Path(p) if p.stroke.color == egui::epaint::ColorMode::Solid(oc) => {
                p.points.iter().map(|p| p.y).collect()
            }
            Shape::Rect(r) if r.stroke.color == oc => vec![r.rect.top(), r.rect.bottom()],
            _ => continue,
        };
        outline += 1;
        for y in ys {
            assert!(
                !(y > sep_top + 0.75 && y < sep_bot - 0.75),
                "контур внутри разделителя: y={y} в ({sep_top}, {sep_bot})"
            );
        }
    }
    assert!(outline > 0, "контур не нарисован");
}

// ─── (5) Копирование через дырки ────────────────────────────────────────

#[test]
fn copy_across_a_gap_marks_holes_and_rejects_lossy_formats() {
    let src = three();
    let rig = collapsing();
    let mut st = HexState::new();
    rig.idle(&src, &mut st, 3);
    // 0xFE..0x102: два байта отрезка, два байта дырки.
    st.select_offsets(0xFE..0x102);
    let o = st
        .copy_as(&src, &rig.cfg, CopyFormat::HexSpaced)
        .expect("hex-формат с ??");
    assert_eq!(o.text, "FE FF ?? ??");
    assert!(o.had_holes && !o.truncated);
    let o = st.copy_as(&src, &rig.cfg, CopyFormat::HexCompact).unwrap();
    assert_eq!(o.text, "FEFF????");
    let dump = st
        .copy_as(&src, &rig.cfg, CopyFormat::HexDump)
        .unwrap()
        .text;
    assert!(dump.contains("FE FF ?? ??"), "{dump}");
    for fmt in [
        CopyFormat::CArray,
        CopyFormat::RustArray,
        CopyFormat::PythonBytes,
        CopyFormat::Base64,
        CopyFormat::Text,
    ] {
        assert_eq!(
            st.copy_as(&src, &rig.cfg, fmt),
            Err(CopyRejection::Holes),
            "{fmt:?}"
        );
    }
    // Тем же путём — запрос из кода и события кадра.
    st.request_copy(CopyFormat::HexSpaced);
    let f = rig.frame(&src, &mut st, vec![]);
    assert!(f.ev.copied && f.ev.copy_had_holes);
    assert_eq!(f.copied_text().as_deref(), Some("FE FF ?? ??"));
    st.request_copy(CopyFormat::CArray);
    let f = rig.frame(&src, &mut st, vec![]);
    assert!(!f.ev.copied && f.copied_text().is_none());
    assert_eq!(f.ev.copy_rejected, Some(CopyRejection::Holes));
    // Патч закрывает дырку: байт уже известен.
    assert!(st.write_byte(&src, 0x100, 0xAB, 0.0));
    let o = st.copy_as(&src, &rig.cfg, CopyFormat::HexSpaced).unwrap();
    assert_eq!(o.text, "FE FF AB ??");
    // Без дыр — прежний результат и без флага.
    st.select_offsets(0x10..0x14);
    let o = st.copy_as(&src, &rig.cfg, CopyFormat::CArray).unwrap();
    assert!(!o.had_holes);
}

// ─── (6) Видимые куски ──────────────────────────────────────────────────

#[test]
fn visible_pieces_exclude_hidden_gaps_while_viewport_spans_them() {
    let src = three();
    // Высокое окно: все 50 дисплейных строк на экране.
    let rig = collapsing();
    rig.rig.set_size(Vec2::new(W, 1400.0));
    let mut st = HexState::new();
    assert!(st.visible_pieces().is_empty());
    rig.idle(&src, &mut st, 3);
    let pieces = st.visible_pieces().to_vec();
    assert_eq!(pieces, vec![0..0x100, 0x10000..0x10100, 0x1F000..0x1F100]);
    let vp = st.viewport_offsets().unwrap();
    assert_eq!(vp, 0..0x1F100, "viewport накрывает скрытые пропуски");
    // Без сжатия — один кусок, равный viewport.
    let plain = Rig::new(Vec2::new(W, H));
    let mut st2 = HexState::new();
    let dense: Vec<u8> = (0..4096u32).map(|i| i as u8).collect();
    plain.idle(&dense, &mut st2, 3);
    assert_eq!(st2.visible_pieces(), &[st2.viewport_offsets().unwrap()]);
}

// ─── (7) Скроллбар по сжатым строкам ────────────────────────────────────

#[test]
fn collapsed_content_that_fits_shows_no_scrollbar() {
    // Без сжатия — 65 536 строк (полоса), со сжатием — 8 строк (помещаются).
    let src = Counting::new(
        0x10_0000,
        vec![0..0x20, 0x1_0000..0x1_0020, 0x8_0000..0x8_0020],
    );
    let mut rig = collapsing();
    let mut st = HexState::new();
    rig.idle(&src, &mut st, 4);
    let g = st.geometry().unwrap();
    assert_eq!(g.total_rows, 2 * 3 + 2);
    assert!(g.scroll.is_none(), "полоса не нужна");
    rig.cfg.collapse_holes = false;
    rig.idle(&src, &mut st, 4);
    assert!(
        st.geometry().unwrap().scroll.is_some(),
        "без сжатия полоса есть"
    );
    // Включили обратно — снова без полосы.
    rig.cfg.collapse_holes = true;
    rig.idle(&src, &mut st, 4);
    assert!(st.geometry().unwrap().scroll.is_none());
}

// ─── (8) Ключ подсказки ─────────────────────────────────────────────────

#[test]
fn tooltip_follows_label_changes_without_moving_the_pointer() {
    let src: Vec<u8> = (0..4096u32).map(|i| b'a' + (i % 26) as u8).collect();
    let mut rig = Rig::new(Vec2::new(W, H));
    rig.regions
        .add(Region::new(0x20..0x30, Color32::RED, "greeting").kind(RegionKind::String));
    // Без задержки наведения: тест о ключе кэша подсказки, а не о задержке.
    rig.cfg.tooltip_delay = 0.0;
    let mut st = HexState::new();
    rig.idle(&src, &mut st, 2);
    let p = data_cell_center(&st, 0x22);
    rig.frame(&src, &mut st, vec![Event::PointerMoved(p)]);
    let f = rig.frame(&src, &mut st, vec![Event::PointerMoved(p)]);
    let s = f.texts().join("\n");
    assert!(s.contains("строка: greeting"), "{s}");
    rig.cfg.texts = HexLabels::english();
    rig.frame(&src, &mut st, vec![Event::PointerMoved(p)]);
    let f = rig.frame(&src, &mut st, vec![Event::PointerMoved(p)]);
    let s = f.texts().join("\n");
    assert!(s.contains("string: greeting"), "{s}");
    // Правка поля на месте (без revision) тоже замечается.
    rig.cfg.texts.kind_string = "STR".into();
    rig.frame(&src, &mut st, vec![Event::PointerMoved(p)]);
    let f = rig.frame(&src, &mut st, vec![Event::PointerMoved(p)]);
    let s = f.texts().join("\n");
    assert!(s.contains("STR: greeting"), "{s}");
}

// ─── (9) Подписи ошибок и категорий ─────────────────────────────────────

#[test]
fn errors_and_kinds_follow_hex_labels() {
    let en = HexLabels::english();
    let ru = HexLabels::russian();
    assert_ne!(en.revision, ru.revision);
    let env = egui_hex::GotoEnv {
        cursor: 0,
        selection: None,
        base: 0,
        resolve: &|_| None,
    };
    assert_eq!(
        eval_goto("", &env).unwrap_err().message(&en),
        "enter an address"
    );
    assert_eq!(
        eval_goto("", &env).unwrap_err().message(&ru),
        "введите адрес"
    );
    assert_eq!(
        eval_goto("$start", &env).unwrap_err().message(&en),
        "“$start”: no selection"
    );
    let e = Pattern::from_query(&SearchQuery::Hex("4".into()))
        .unwrap_err()
        .message(&en);
    assert_eq!(e, "odd number of characters in a hex token");
    let e = Pattern::from_query(&SearchQuery::Hex("4".into()))
        .unwrap_err()
        .message(&ru);
    assert_eq!(e, "нечётное число символов в hex-токене");
    assert_eq!(FillError::EmptyPattern.message(&en), "empty pattern");
    assert_eq!(
        FillError::TooLarge { len: 5, limit: 3 }.message(&en),
        "range of 5 bytes exceeds the limit 3"
    );
    assert_eq!(RegionKind::Function.label_in(&en), "function");
    assert_eq!(RegionKind::Function.label_in(&ru), "функция");
    assert_eq!(egui_hex::ByteCategory::Zero.label_in(&en), "zero");
    // Инспектор переведён.
    assert_ne!(en.inspector_empty, ru.inspector_empty);
    assert_eq!(en.inspector_leb, "{v}  ({n} bytes)");
}
