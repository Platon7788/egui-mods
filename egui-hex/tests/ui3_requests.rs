//! Заявки VectRE (RV-H H7 №4–6, UI-3 №1–2): `SmolStr`, `clicked`,
//! `collapse_holes`, публичное копирование, `HexLabels`.

mod common;

use std::ops::Range;

use common::*;
use egui::{Key, Modifiers, Pos2, Vec2};
use egui_hex::{
    Column, CopyFormat, CopyRejection, HexConfig, HexLabels, HexSource, HexState, ScrollAlign,
    SearchQuery, SmolStr,
};

const W: f32 = 900.0;
const H: f32 = 400.0;

fn rig() -> Rig {
    Rig::new(Vec2::new(W, H))
}

/// Разреженный источник: значение байта = младший байт смещения.
struct Sparse {
    len: u64,
    base: u64,
    ranges: Vec<Range<u64>>,
}

impl Sparse {
    fn at(&self, off: u64) -> Option<&Range<u64>> {
        let i = self.ranges.partition_point(|r| r.start <= off);
        self.ranges[..i].last().filter(|r| off < r.end)
    }
}

impl HexSource for Sparse {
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
        let i = self.ranges.partition_point(|r| r.start < offset);
        self.ranges.get(i).map(|r| r.start)
    }
    fn readable_end(&self, offset: u64) -> Option<u64> {
        self.at(offset).map(|r| r.end)
    }
}

/// Обёртка над [`Sparse`], считающая вызовы обхода
/// (`next_readable` / `readable_end`).
struct Counting<'a> {
    inner: &'a Sparse,
    calls: std::sync::atomic::AtomicUsize,
}

impl Counting<'_> {
    fn take(&self) -> usize {
        self.calls.swap(0, std::sync::atomic::Ordering::Relaxed)
    }
    fn hit(&self) {
        self.calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

impl HexSource for Counting<'_> {
    fn len(&self) -> u64 {
        self.inner.len()
    }
    fn base(&self) -> u64 {
        self.inner.base()
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> usize {
        self.inner.read(offset, out)
    }
    fn next_readable(&self, offset: u64) -> Option<u64> {
        self.hit();
        self.inner.next_readable(offset)
    }
    fn readable_end(&self, offset: u64) -> Option<u64> {
        self.hit();
        self.inner.readable_end(offset)
    }
}

/// Три отрезка по 16 строк; при `bpr = 16` дисплей: 0..16, разделитель 16,
/// 17..33, разделитель 33, 34..50 — всего 50 строк.
fn sparse() -> Sparse {
    Sparse {
        len: 0x20000,
        base: 0x7000_0000,
        ranges: vec![0..0x100, 0x10000..0x10100, 0x1F000..0x1F100],
    }
}

fn collapsing() -> Rig {
    let mut r = rig();
    r.cfg.collapse_holes = true;
    r
}

/// Центр ячейки данных для смещения при сжатых дырках (`drow` — дисплейная
/// строка смещения).
fn cell_center(st: &HexState, drow: u64, offset: u64) -> Pos2 {
    let g = st.geometry().unwrap();
    let (first, frac) = st.drawn_scroll();
    let cell = (offset % g.bpr as u64) as usize / g.unit_bytes;
    g.cell_rect(g.row_y(first, frac, drow), cell).center()
}

// ─── H7 №4: SmolStr ─────────────────────────────────────────────────────

#[test]
fn smol_str_is_reexported_at_crate_root() {
    let s: SmolStr = SmolStr::new("main");
    assert_eq!(s.as_str(), "main");
}

// ─── H7 №5: clicked ─────────────────────────────────────────────────────

#[test]
fn clicked_is_set_by_primary_click_only() {
    let src = gen_bytes(4096, 3);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    let p = data_cell_center(&st, 0x23);
    let f = rig.frame(&src, &mut st, ev::click(p, Modifiers::NONE));
    assert_eq!(f.ev.clicked, Some((0x23, Column::Data)));
    assert_eq!(f.ev.cursor_moved, Some(0x23));
    let p = text_cell_center(&st, 0x31);
    let f = rig.frame(&src, &mut st, ev::click(p, Modifiers::NONE));
    assert_eq!(f.ev.clicked, Some((0x31, Column::Text)));
    // Клавиатура двигает курсор, но кликом не является.
    let f = rig.frame(&src, &mut st, key(Key::ArrowRight, Modifiers::NONE));
    assert!(f.ev.cursor_moved.is_some());
    assert_eq!(f.ev.clicked, None);
    // Правый клик — не первичный.
    let p = data_cell_center(&st, 0x40);
    let f = rig.frame(&src, &mut st, ev::right_click(p, Modifiers::NONE));
    assert_eq!(f.ev.clicked, None);
}

// ─── UI-3 №1: копирование из кода ───────────────────────────────────────

#[test]
fn copy_as_matches_ctrl_c_and_honors_limit() {
    let src: Vec<u8> = (0..64u8).collect();
    let mut rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    // Без выделения — байт под курсором.
    st.set_cursor_offset(5);
    let o = st.copy_as(&src, &rig.cfg, CopyFormat::HexSpaced).unwrap();
    assert_eq!(
        (o.text.as_str(), o.truncated, o.had_holes),
        ("05", false, false)
    );
    // Выделение + пользовательские правки.
    st.select_offsets(2..6);
    let t = st
        .copy_as(&src, &rig.cfg, CopyFormat::HexCompact)
        .unwrap()
        .text;
    assert_eq!(t, "02030405");
    assert!(st.write_byte(&src, 3, 0xAA, 0.0));
    let t = st
        .copy_as(&src, &rig.cfg, CopyFormat::HexSpaced)
        .unwrap()
        .text;
    assert_eq!(t, "02 AA 04 05");
    // Предел.
    rig.cfg.copy_limit = 2;
    let o = st.copy_as(&src, &rig.cfg, CopyFormat::HexSpaced).unwrap();
    assert_eq!((o.text.as_str(), o.truncated), ("02 AA", true));
    // Пустой источник — нечего копировать.
    let empty: Vec<u8> = Vec::new();
    assert_eq!(
        st.copy_as(&empty, &rig.cfg, CopyFormat::Base64),
        Err(CopyRejection::Nothing)
    );
}

#[test]
fn request_copy_runs_next_frame_with_normal_events() {
    let src: Vec<u8> = (0..64u8).collect();
    let mut rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    st.select_offsets(0x10..0x14);
    st.request_copy(CopyFormat::CArray);
    let f = rig.frame(&src, &mut st, vec![]);
    assert!(f.ev.copied);
    assert!(!f.ev.copy_truncated);
    assert_eq!(
        f.copied_text().as_deref(),
        Some("{ 0x10, 0x11, 0x12, 0x13 }")
    );
    // Запрос одноразовый.
    let f = rig.frame(&src, &mut st, vec![]);
    assert!(!f.ev.copied && f.copied_text().is_none());
    // Предел: тот же `copy_truncated`, что у Ctrl+C.
    rig.cfg.copy_limit = 2;
    st.request_copy(CopyFormat::HexSpaced);
    let f = rig.frame(&src, &mut st, vec![]);
    assert!(f.ev.copied && f.ev.copy_truncated);
    assert_eq!(f.copied_text().as_deref(), Some("10 11"));
}

// ─── UI-3 №2: HexLabels ─────────────────────────────────────────────────

#[test]
fn labels_russian_default_and_english() {
    assert_eq!(HexLabels::default(), HexLabels::russian());
    assert_ne!(HexLabels::english(), HexLabels::russian());
    let (ru, en) = (HexLabels::russian(), HexLabels::english());
    for f in CopyFormat::ALL {
        assert!(!f.label_in(&ru).is_empty());
        assert!(!f.label_in(&en).is_empty());
    }
    assert_eq!(CopyFormat::Text.label_in(&en), "Text");
    assert_eq!(CopyFormat::Text.label_in(&ru), "Текст");
    assert!(HexConfig::default().texts == ru);
}

#[test]
fn english_goto_error_and_copy_menu() {
    let src = gen_bytes(4096, 5);
    let mut rig = rig();
    rig.cfg.texts = HexLabels::english();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.request_goto();
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, text("0x10000"));
    for _ in 0..3 {
        rig.frame(&src, &mut st, key(Key::Enter, Modifiers::NONE));
    }
    rig.idle(&src, &mut st, 30);
    let f = rig.frame(&src, &mut st, vec![]);
    let strs = f.texts();
    assert!(
        strs.iter()
            .any(|s| s == "address 0x10000 is outside the source"),
        "{strs:?}"
    );
    assert!(strs.iter().any(|s| s == "Go to address"), "{strs:?}");
    st.close_overlays();
    rig.idle(&src, &mut st, 5);
    rig.focus(&src, &mut st);
    // «Копировать как»: подписи форматов на английском.
    rig.frame(
        &src,
        &mut st,
        key(Key::C, Modifiers::COMMAND | Modifiers::SHIFT),
    );
    rig.idle(&src, &mut st, 30);
    let f = rig.frame(&src, &mut st, vec![]);
    let strs = f.texts();
    assert!(strs.iter().any(|s| s == "Hex dump"), "{strs:?}");
    assert!(strs.iter().any(|s| s == "Copy as"), "{strs:?}");
    assert!(!strs.iter().any(|s| s == "Hex-дамп"));
}

#[test]
fn bookmarks_hint_follows_the_keymap() {
    let src = gen_bytes(4096, 6);
    let mut rig = rig();
    rig.cfg.texts = HexLabels::english();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    rig.frame(&src, &mut st, key(Key::K, Modifiers::COMMAND));
    rig.idle(&src, &mut st, 30);
    let f = rig.frame(&src, &mut st, vec![]);
    let want = format!(
        "Empty. {} to add, {}+1…9 for a slot.",
        rig.ctx().format_shortcut(&rig.keymap.bookmark_toggle),
        rig.ctx().format_modifiers(rig.keymap.bookmark_slot_set),
    );
    assert!(f.texts().contains(&want), "{want}");
    assert!(want.contains("Alt+1…9"));
    // Другая раскладка — другая подсказка.
    st.close_overlays();
    rig.keymap.bookmark_slot_set = Modifiers::SHIFT;
    rig.frame(&src, &mut st, key(Key::K, Modifiers::COMMAND));
    rig.idle(&src, &mut st, 30);
    let f = rig.frame(&src, &mut st, vec![]);
    let hint = f
        .texts()
        .into_iter()
        .find(|s| s.starts_with("Empty."))
        .unwrap();
    assert!(hint.contains("Shift+1…9"), "{hint}");
    assert!(!hint.contains("Alt"), "{hint}");
}

// ─── H7 №6: collapse_holes ──────────────────────────────────────────────

#[test]
fn default_keeps_the_plain_grid() {
    let src = sparse();
    let rig = rig();
    let mut st = HexState::new();
    let f = rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.geometry().unwrap().total_rows, 0x20000 / 16);
    assert!(!f.texts().iter().any(|s| s.contains("пропуск")));
}

#[test]
fn collapsed_rows_gap_separator_and_real_addresses() {
    let src = sparse();
    let rig = collapsing();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.geometry().unwrap().total_rows, 50);
    // Прокрутка к хвосту первого отрезка: виден разделитель и начало второго.
    st.scroll_to_offset(0xF0, ScrollAlign::Center);
    rig.idle(&src, &mut st, 2);
    let fr = rig.frame(&src, &mut st, vec![]);
    assert!(fr.ev.shown_rows > 5);
    let strs = fr.texts();
    // Размер пропуска 0x10000 - 0x100 = 0xFF00 байт = 63.8 KiB.
    let gap = strs
        .iter()
        .find(|s| s.starts_with("пропуск"))
        .unwrap_or_else(|| panic!("нет разделителя: {strs:?}"));
    assert!(gap.contains("0xFF00"), "{gap}");
    assert!(gap.contains("0x70000100..0x70010000"), "{gap}");
    // Адреса настоящие: строка второго отрезка подписана 0x70010000.
    let digits = st.geometry().unwrap().addr_digits;
    let a = format!("{:0w$X}", 0x7001_0000u64, w = digits);
    assert!(strs.contains(&a), "нет {a} среди {strs:?}");
    // Строк между отрезками нет: подписи 0x7000_0200 (середина дыры) нет.
    let hole = format!("{:0w$X}", 0x7000_8000u64, w = digits);
    assert!(!strs.contains(&hole));
    // Первая видимая строка — не из середины дыры, вьюпорт покрывает
    // конец первого отрезка и начало второго.
    let vp = st.viewport_offsets().unwrap();
    assert!(vp.start < 0x100 && vp.end > 0x10000, "{vp:?}");
}

#[test]
fn collapsed_click_maps_display_rows_to_offsets() {
    let src = sparse();
    let rig = collapsing();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.scroll_to_offset(0xF0, ScrollAlign::Center);
    rig.idle(&src, &mut st, 3);
    // Дисплейная строка 17 — первая строка второго отрезка (смещение 0x10000).
    let p = cell_center(&st, 17, 0x10003);
    let f = rig.frame(&src, &mut st, ev::click(p, Modifiers::NONE));
    assert_eq!(f.ev.clicked, Some((0x7001_0003, Column::Data)));
    assert_eq!(st.cursor_offset(), 0x10003);
    // Клик по разделителю (строка 16) ничего не выбирает.
    let before = st.cursor_offset();
    let p = cell_center(&st, 16, 0);
    let f = rig.frame(&src, &mut st, ev::click(p, Modifiers::NONE));
    assert_eq!(f.ev.clicked, None);
    assert_eq!(st.cursor_offset(), before);
    // Последняя строка первого отрезка (дисплей 15).
    let p = cell_center(&st, 15, 0xFA);
    let f = rig.frame(&src, &mut st, ev::click(p, Modifiers::NONE));
    assert_eq!(f.ev.clicked, Some((0x7000_00FA, Column::Data)));
}

#[test]
fn collapsed_keyboard_steps_over_the_gap() {
    let src = sparse();
    let rig = collapsing();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.set_cursor_offset(0xF3);
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(
        st.cursor_offset(),
        0x10003,
        "вниз через пропуск, колонка та же"
    );
    rig.frame(&src, &mut st, key(Key::ArrowUp, Modifiers::NONE));
    assert_eq!(st.cursor_offset(), 0xF3);
    // Стрелка вправо в конце отрезка: следующий читаемый байт.
    st.set_cursor_offset(0xFF);
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, key(Key::ArrowRight, Modifiers::NONE));
    assert_eq!(st.cursor_offset(), 0x10000);
    rig.frame(&src, &mut st, key(Key::ArrowLeft, Modifiers::NONE));
    assert_eq!(st.cursor_offset(), 0xFF);
    // Ctrl+End — последний байт источника лежит в дыре: ближайший читаемый.
    rig.frame(&src, &mut st, key(Key::End, Modifiers::COMMAND));
    assert_eq!(st.cursor_offset(), 0x1F0FF);
    assert!(
        st.viewport_offsets().unwrap().contains(&0x1F0FF),
        "курсор виден"
    );
    // Ctrl+Home.
    rig.frame(&src, &mut st, key(Key::Home, Modifiers::COMMAND));
    assert_eq!(st.cursor_offset(), 0);
}

#[test]
fn collapsed_goto_into_a_hole_lands_on_nearest_readable() {
    let src = sparse();
    let rig = collapsing();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    st.goto_offset(0x8000);
    rig.idle(&src, &mut st, 2);
    assert_eq!(st.cursor_offset(), 0xFF, "ближе конец первого отрезка");
    st.goto_offset(0x1A000);
    rig.idle(&src, &mut st, 2);
    assert_eq!(st.cursor_offset(), 0x1F000, "ближе начало третьего");
    assert!(st.viewport_offsets().unwrap().contains(&0x1F000));
    // Читаемый адрес — как есть, и вьюпорт на нём.
    st.goto_offset(0x10050);
    rig.idle(&src, &mut st, 2);
    assert_eq!(st.cursor_offset(), 0x10050);
    assert!(st.viewport_offsets().unwrap().contains(&0x10050));
    // Вне источника — прежнее событие goto_out_of_range.
    st.goto_offset(0x30000);
    let f = rig.frame(&src, &mut st, vec![]);
    assert_eq!(f.ev.goto_out_of_range, Some(0x7003_0000));
}

#[test]
fn collapsed_selection_search_and_bookmarks_work_across_the_gap() {
    let src = sparse();
    let rig = collapsing();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    // Выделение через пропуск выбирается целиком (копирование дыр — в своих тестах).
    st.select_offsets(0xFE..0x10002);
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.selection_offsets(), Some(0xFE..0x10002));
    // Поиск находит в обоих отрезках, прыжок по результату.
    st.find(SearchQuery::Hex("00 01 02 03".into()), src.len, &rig.cfg);
    for _ in 0..40 {
        rig.frame(&src, &mut st, vec![]);
        if !st.search().running() {
            break;
        }
    }
    let res = st.search().results.clone();
    assert!(res.contains(&0x10000) && res.contains(&0x1F000), "{res:?}");
    // Закладка во втором отрезке: переход к ней показывает её строку.
    let addr = 0x7001_0040u64;
    assert!(st.bookmarks_mut().toggle(addr, "b"));
    st.goto_offset(0x10040);
    rig.idle(&src, &mut st, 3);
    assert_eq!(st.cursor_offset(), 0x10040);
    assert!(st.viewport_offsets().unwrap().contains(&0x10040));
}

#[test]
fn collapsed_scroll_extent_is_display_rows() {
    // Колесо до упора: нижняя строка — последняя строка последнего отрезка.
    let src = sparse();
    let rig = collapsing();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    for _ in 0..30 {
        rig.frame(
            &src,
            &mut st,
            vec![
                egui::Event::PointerMoved(Pos2::new(300.0, 200.0)),
                ev::wheel(Vec2::new(0.0, -2000.0), Modifiers::NONE),
            ],
        );
    }
    let vp = st.viewport_offsets().unwrap();
    assert_eq!(vp.end, 0x1F100, "{vp:?}");
    assert!(vp.start >= 0x1F000 || vp.start >= 0x10000, "{vp:?}");
}

#[test]
fn collapse_toggle_and_version_change_rebuild_the_map() {
    let mut src = common::Virtual::new(0x4000, 0);
    src.holes.push(1);
    src.holes.push(2); // страницы 0x1000..0x3000 — дыра; Virtual без readable_end
    let mut rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.geometry().unwrap().total_rows, 0x4000 / 16);
    // Источник без readable_end считается сплошным: ничего не меняется.
    rig.cfg.collapse_holes = true;
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.geometry().unwrap().total_rows, 0x4000 / 16);

    // Настоящий разреженный источник: включение и выключение на лету.
    let sp = sparse();
    let mut st = HexState::new();
    rig.cfg.collapse_holes = false;
    rig.frame(&sp, &mut st, vec![]);
    assert_eq!(st.geometry().unwrap().total_rows, 0x20000 / 16);
    rig.cfg.collapse_holes = true;
    rig.frame(&sp, &mut st, vec![]);
    assert_eq!(st.geometry().unwrap().total_rows, 50);
    rig.cfg.collapse_holes = false;
    rig.frame(&sp, &mut st, vec![]);
    assert_eq!(st.geometry().unwrap().total_rows, 0x20000 / 16);
}

#[test]
fn twenty_thousand_regions_collapse_stays_cheap() {
    let ranges: Vec<Range<u64>> = (0..20_000u64)
        .map(|i| i * 0x10_0000..i * 0x10_0000 + 0x400)
        .collect();
    let src = Sparse {
        len: 20_000 * 0x10_0000,
        base: 0,
        ranges,
    };
    let counted = Counting {
        inner: &src,
        calls: Default::default(),
    };
    let rig = collapsing();
    let mut st = HexState::new();
    let t = std::time::Instant::now();
    // Обход идёт порциями по бюджету кадра (≈3 вызова на отрезок): карта
    // готова не с первого кадра, но каждый кадр ограничен. Предел проверяется
    // числом вызовов источника, а не временем кадра: время плавает под
    // нагрузкой машины, число вызовов — нет.
    let mut frames = 0;
    let mut worst_calls = 0;
    while st
        .geometry()
        .is_none_or(|g| g.total_rows != 20_000 * 65 - 1)
    {
        rig.frame(&counted, &mut st, vec![]);
        worst_calls = worst_calls.max(counted.take());
        frames += 1;
        assert!(frames < 200, "карта не собралась");
    }
    let first = t.elapsed();
    assert!(frames > 1, "60 000 вызовов не влезают в один кадр");
    // `rowmap::STEP_CALLS` — 4096 вызовов обхода за кадр.
    assert!(worst_calls <= 4096, "{worst_calls} вызовов обхода за кадр");
    // Строк: 20 000 × (64 + разделитель) − 1.
    assert_eq!(st.geometry().unwrap().total_rows, 20_000 * 65 - 1);
    // Далее карта не пересобирается — кадры дёшевы.
    let t = std::time::Instant::now();
    for _ in 0..20 {
        rig.frame(&src, &mut st, vec![]);
    }
    let per_frame = t.elapsed() / 20;
    assert!(
        per_frame < std::time::Duration::from_millis(50),
        "{per_frame:?} на кадр (первый {first:?})"
    );
    // Переход в далёкий отрезок.
    st.goto_offset(15_000 * 0x10_0000 + 0x20);
    rig.idle(&src, &mut st, 2);
    assert_eq!(st.cursor_offset(), 15_000 * 0x10_0000 + 0x20);
    assert!(st.viewport_offsets().unwrap().contains(&st.cursor_offset()));
}

#[test]
fn collapsed_stable_frames_do_not_reread_or_relayout() {
    let src = sparse();
    let rig = collapsing();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    // На экране сразу два отрезка и разделитель.
    st.scroll_to_offset(0x80, ScrollAlign::Top);
    rig.idle(&src, &mut st, 4);
    let vp = st.viewport_offsets().unwrap();
    assert!(vp.start < 0x100 && vp.end > 0x10000, "{vp:?}");
    rig.idle(&src, &mut st, 60);
    let (l0, r0) = (st.glyph_layouts(), st.window_reads());
    rig.idle(&src, &mut st, 4);
    assert_eq!(st.glyph_layouts(), l0, "без новых раскладок текста");
    assert_eq!(st.window_reads(), r0, "без перечитывания окна");
}
